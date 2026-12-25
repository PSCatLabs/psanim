//! The sounds a simulation's step makes (`sound`), for the page to play as
//! it shows the frames. They cannot be in the film's one sound
//! ([`super::sound`]): they are known only once the ticks have run, which
//! for a whole film can take longer than the film.
//!
//! So each frame's answer says what sounds when it is shown: which voice,
//! how long after the frame, and how loud. The page asks for each voice's
//! samples once, by the number given to it here.
//!
//! A sound belongs to the first frame that shows what its tick did, as in
//! `render`, whichever frames were asked for before and in whatever order:
//! it is filed by its tick, not by the frame whose drawing ran the tick.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use psanim::sound::{Sound, SoundOpts, Sounds};
use psanim::{Meta, Mode};
use serde_json::{Value, json};

use super::files::{Sig, sign};
use super::{lock, sound};
use crate::args::Common;
use crate::mix::{self, MapEntry, SoundMap};

/// A frame's answer has the sounds of the frames this long before it too,
/// in seconds: a page whose simulation cannot keep up passes frames over,
/// and their sounds go with the next one shown (`LATE` in page.js).
const LATE: f64 = 0.5;

/// The most sounds kept of one film: past it those before are forgotten,
/// and come again when their ticks do.
const MOST_SOUNDS: usize = 100_000;

/// The most voices with a number: past it the oldest is forgotten. A film
/// may make a pitch that never comes again in every tick.
const MOST_VOICES: usize = 1 << 16;

/// What tells two voices apart: the name and the options its samples
/// depend on, and for a file of the `--sounds` map which file, as it is.
type Key = (mix::Key, Option<(PathBuf, Sig)>, u64);

/// A voice: what its samples are made from.
#[derive(Clone)]
pub struct Voice {
    name: String,
    opts: SoundOpts,
    /// Its entry in the `--sounds` map.
    file: Option<MapEntry>,
}

/// The voices the films have named, each by a number that stays its own
/// from one version of the film to the next.
#[derive(Default)]
pub struct Voices {
    ids: HashMap<Key, u64>,
    list: BTreeMap<u64, (Key, Voice)>,
    next: u64,
}

impl Voices {
    fn id(&mut self, key: Key, voice: impl FnOnce() -> Voice) -> u64 {
        if let Some(id) = self.ids.get(&key) {
            return *id;
        }
        if self.list.len() >= MOST_VOICES
            && let Some((_, (old, _))) = self.list.pop_first()
        {
            self.ids.remove(&old);
        }
        self.next += 1;
        self.ids.insert(key.clone(), self.next);
        self.list.insert(self.next, (key, voice()));
        self.next
    }

    /// Voice `id`, to be made ([`Voice::wav`]) once the lock is let go.
    pub fn get(&self, id: u64) -> Option<Voice> {
        self.list.get(&id).map(|(_, v)| v.clone())
    }
}

impl Voice {
    /// Its samples at `/Gain 1`, as a WAV file: for a file of the map, by
    /// an ffmpeg. Polls `stopped` (Ctrl-C).
    pub fn wav(&self, stopped: &dyn Fn() -> bool) -> Result<Vec<u8>, String> {
        let samples = match &self.file {
            Some(entry) => mix::read_entry(&self.name, entry, stopped)?,
            None => mix::synthesize(&self.name, &self.opts, mix::RATE)?,
        };
        Ok(sound::wav16(&samples, 1, mix::RATE))
    }
}

/// What a film's sounds are made with; `None` in [`super::film::Made`] is
/// a film that makes none.
#[derive(Clone)]
pub struct Making {
    map: SoundMap,
    sigs: HashMap<String, Sig>,
    voices: Arc<Mutex<Voices>>,
}

impl Making {
    /// For the options given: `None` for `--no-sounds`, and what is wrong
    /// with the `--sounds` map if something is.
    pub fn new(c: &Common, voices: &Arc<Mutex<Voices>>) -> Result<Option<Making>, String> {
        if c.has("no-sounds") {
            return Ok(None);
        }
        let map = crate::sound_map(c).map_err(sound::words)?;
        let sigs = (map.entries.iter())
            .map(|(n, e)| (n.clone(), sign(std::slice::from_ref(&e.file)).remove(0)))
            .collect();
        Ok(Some(Making {
            map,
            sigs,
            voices: voices.clone(),
        }))
    }
}

/// The sounds of one film, on the thread that draws it.
pub struct Steps {
    making: Making,
    fps: f64,
    tick_rate: f64,
    persistent: bool,
    /// Each tick's sounds, with their place in all the tick made.
    by_tick: BTreeMap<u64, Vec<(usize, Sound)>>,
    held: usize,
    /// What `render` would stop at: a name nothing is called, by name.
    unknown: BTreeMap<String, String>,
}

impl Steps {
    pub fn new(making: Making, meta: &Meta) -> Steps {
        Steps {
            making,
            fps: meta.fps,
            tick_rate: meta.tick_rate,
            persistent: meta.mode == Mode::Persistent,
            by_tick: BTreeMap::new(),
            held: 0,
            unknown: BTreeMap::new(),
        }
    }

    /// File what the movie's ticks said since the last call. A tick that
    /// ran again says the same again, which is not twice.
    pub fn take(&mut self, sounds: Sounds) {
        if self.held + sounds.list.len() > MOST_SOUNDS {
            self.by_tick.clear();
            self.held = 0;
        }
        let (mut last, mut place) = (None, 0);
        for s in sounds.list {
            let tick = (s.t * self.tick_rate).round() as u64;
            if last != Some(tick) {
                self.held -= self.by_tick.remove(&tick).map_or(0, |of| of.len());
                place = 0;
            }
            last = Some(tick);
            place += 1;
            if let Err(e) = mix::resolve(&s.name, &self.making.map) {
                if self.unknown.len() < 8 && !self.unknown.contains_key(&s.name) {
                    let said = format!("sound at {} s: {e}; `render` stops there", s.t);
                    self.unknown.insert(s.name, said);
                }
                continue;
            }
            self.held += 1;
            self.by_tick.entry(tick).or_default().push((place - 1, s));
        }
    }

    /// The sounds that would stop a render, as warnings.
    pub fn warnings(&self) -> impl Iterator<Item = String> + '_ {
        self.unknown.values().cloned()
    }

    /// How many ticks have run once frame `k` is drawn: the engine's own
    /// count (`Movie::render_frame`).
    fn ticks_by(&self, k: u64) -> u64 {
        let last = (k as f64 / self.fps * self.tick_rate + 1e-9).floor() as u64;
        last + u64::from(self.persistent)
    }

    /// The sounds of frame `k` and of the frames up to [`LATE`] before it:
    /// `from`, the first of those, and a list of `[frame, voice, seconds
    /// after the frame, gain, pan, its tick's time, its place in the tick]`.
    /// The last two are the sound's own whatever the frame rate, by which a
    /// page knows it again in another version of the film.
    pub fn with(&self, k: u64) -> Value {
        let from = k.saturating_sub((LATE * self.fps).ceil() as u64);
        let mut list = Vec::new();
        let mut ran = if from == 0 {
            0
        } else {
            self.ticks_by(from - 1)
        };
        for f in from..=k {
            let by = self.ticks_by(f);
            for (place, s) in self.by_tick.range(ran..by).flat_map(|(_, of)| of) {
                let shown = f as f64 / self.fps;
                let (fps, rate) = (self.fps, self.tick_rate);
                let after = mix::place(s.t, shown, shown, fps, rate, self.persistent);
                let (gain, pan) = (s.opts.gain.unwrap_or(1.0), s.opts.pan.unwrap_or(0.0));
                list.push(json!([f, self.voice(s), after, gain, pan, s.t, place]));
            }
            ran = by;
        }
        json!({"from": from, "list": list})
    }

    fn voice(&self, s: &Sound) -> u64 {
        let entry = self.making.map.entries.get(&s.name);
        let file = entry.map(|e| (e.file.clone(), self.making.sigs[&s.name].clone()));
        let gain = entry.map_or(0, |e| e.gain.to_bits());
        // A file is played as it is, whatever the options.
        let opts = if entry.is_some() {
            SoundOpts::default()
        } else {
            s.opts
        };
        let key = (mix::key(&s.name, &opts), file, gain);
        lock(&self.making.voices).id(key, || Voice {
            name: s.name.clone(),
            opts,
            file: entry.cloned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use psanim::{Movie, Options};

    /// Two balls' worth of sounds: every third tick, and one in tick 0.
    fn movie(fps: f64, rate: f64, persistent: bool) -> (Movie, Steps) {
        let body =
            "/n 0 def /tock { n 3 mod 0 eq { /tick << /Gain 0.5 >> sound } if /n n 1 add def } def";
        let words = if persistent {
            format!("/Persist true >> animation {body} /scene {{ tock }} def")
        } else {
            format!("/StepRate {rate} >> animation {body} /step {{ tock }} def /scene {{ }} def")
        };
        let text = format!("<< /Size [8 8] /Duration 4 /FPS {fps} {words}");
        let movie = Movie::load(&text, &Options::default()).unwrap();
        let making = Making {
            map: SoundMap::default(),
            sigs: HashMap::new(),
            voices: Arc::default(),
        };
        let steps = Steps::new(making, movie.meta());
        (movie, steps)
    }

    /// Draw frame `k`, and what sounds with it alone.
    fn draw(m: &mut Movie, s: &mut Steps, k: u64) -> Vec<Value> {
        m.render_frame(k).unwrap();
        s.take(m.take_sounds());
        let with = s.with(k);
        let list = with["list"].as_array().unwrap();
        assert!(list.iter().all(|x| x[0].as_u64() >= with["from"].as_u64()));
        (list.iter().filter(|x| x[0] == k).cloned()).collect()
    }

    #[test]
    fn a_frame_has_the_sounds_of_its_own_ticks() {
        for (fps, rate) in [
            (30.0, 60.0),
            (30.0, 10.0),
            (24.0, 60.0),
            (29.97, 120.0),
            (50.0, 50.0),
        ] {
            for persistent in [false, true] {
                let (mut m, mut s) = movie(fps, rate, persistent);
                let rate = m.meta().tick_rate;
                for k in 0..m.meta().frames {
                    // The engine runs the ticks of each frame in turn, as a
                    // render does.
                    m.render_frame(k).unwrap();
                    let said = m.take_sounds();
                    let shown = k as f64 / fps;
                    let want: Vec<f64> = (said.list.iter())
                        .map(|x| mix::place(x.t, shown, shown, fps, rate, persistent))
                        .collect();
                    s.take(said);
                    let with = s.with(k);
                    let got: Vec<f64> = (with["list"].as_array().unwrap().iter())
                        .filter(|x| x[0] == k)
                        .map(|x| x[2].as_f64().unwrap())
                        .collect();
                    assert_eq!(
                        got, want,
                        "frame {k} at {fps} fps, {rate} ticks, {persistent}"
                    );
                }
            }
        }
    }

    #[test]
    fn the_order_frames_are_asked_in_makes_no_difference() {
        for persistent in [false, true] {
            let (mut m, mut s) = movie(30.0, 60.0, persistent);
            let all: Vec<_> = (0..m.meta().frames)
                .map(|k| draw(&mut m, &mut s, k))
                .collect();
            assert!(all.iter().flatten().count() > 30);
            // Again, far ahead at once, back, on, and from another start.
            let (mut m, mut s) = movie(30.0, 60.0, persistent);
            for k in [100, 100, 7, 8, 9, 60, 0, 1, 119, 100, 60] {
                assert_eq!(draw(&mut m, &mut s, k).len(), all[k as usize].len(), "{k}");
            }
        }
    }

    /// What a page knows a sound by is the same at any frame rate, also of
    /// a persistent movie, whose ticks are its frames; and a name nothing
    /// is called keeps its place.
    #[test]
    fn a_sound_is_known_by_its_tick_at_any_frame_rate() {
        for persistent in [false, true] {
            for fps in [10, 15, 30, 60] {
                let body = "now 1 eq now 2 eq or { /tick sound /nosuch sound /thud sound } if";
                let words = if persistent {
                    format!("/Persist true >> animation /scene {{ {body} }} def")
                } else {
                    format!("/StepRate 30 >> animation /step {{ {body} }} def /scene {{ }} def")
                };
                let text = format!("<< /Size [8 8] /Duration 4 /FPS {fps} {words}");
                let mut m = Movie::load(&text, &Options::default()).unwrap();
                let (_, mut s) = movie(1.0, 1.0, false);
                s = Steps::new(s.making.clone(), m.meta());
                let said: Vec<_> = (0..m.meta().frames)
                    .flat_map(|k| draw(&mut m, &mut s, k))
                    .map(|x| (x[5].as_f64().unwrap(), x[6].as_u64().unwrap()))
                    .collect();
                let want = [(1.0, 0), (1.0, 2), (2.0, 0), (2.0, 2)];
                assert_eq!(said, want, "{fps} fps, {persistent}");
            }
        }
    }

    #[test]
    fn frames_passed_over_leave_their_sounds_to_the_next() {
        let (mut m, mut s) = movie(30.0, 60.0, false);
        m.render_frame(10).unwrap();
        s.take(m.take_sounds());
        m.render_frame(19).unwrap();
        s.take(m.take_sounds());
        let with = s.with(19);
        assert_eq!(with["from"], 4);
        let frames: Vec<_> = (with["list"].as_array().unwrap().iter())
            .map(|x| x[0].as_u64().unwrap())
            .collect();
        // Ticks 6, 9, ... 36, each two ticks a frame after it ran.
        assert_eq!(frames, [4, 5, 7, 8, 10, 11, 13, 14, 16, 17, 19]);
    }

    /// Each tick sounds under a name nothing is called: nothing is kept
    /// but the warning, however long the film is.
    #[test]
    fn a_name_nothing_is_called_is_said_once_and_not_kept() {
        let (_, mut s) = movie(30.0, 60.0, false);
        let sound = |tick: u64, name: &str| Sound {
            t: tick as f64 / 60.0,
            name: name.into(),
            opts: SoundOpts::default(),
            catchup: false,
        };
        for tick in 0..500 {
            s.take(Sounds {
                list: vec![sound(tick, "nosuch"), sound(tick, "nosuch")],
                dropped: 0,
            });
        }
        assert!(s.by_tick.is_empty());
        assert_eq!((s.held, s.warnings().count()), (0, 1));
        // And what is kept is bounded.
        for tick in 0..MOST_SOUNDS as u64 + 10 {
            s.take(Sounds {
                list: vec![sound(tick, "tick")],
                dropped: 0,
            });
            assert!(s.held <= MOST_SOUNDS && s.by_tick.len() == s.held);
        }
    }

    #[test]
    fn a_voice_keeps_its_number_and_the_oldest_gives_way() {
        let mut v = Voices::default();
        let opts = SoundOpts::default();
        let voice = |name: &str| Voice {
            name: name.into(),
            opts,
            file: None,
        };
        let key = |n: u64| (mix::key("tick", &opts), None, n);
        let one = v.id(key(1), || voice("tick"));
        assert_eq!(v.id(key(1), || unreachable!()), one);
        let wav = v.get(one).unwrap().wav(&|| false).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        for n in 2..=MOST_VOICES as u64 + 1 {
            v.id(key(n), || voice("tick"));
        }
        assert!(v.get(one).is_none());
        assert_eq!((v.ids.len(), v.list.len()), (MOST_VOICES, MOST_VOICES));
        let other = v.id(key(0), || voice("nosuchvoice"));
        assert!(v.get(other).unwrap().wav(&|| false).is_err());
    }
}
