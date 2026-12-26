//! `render`'s sound mix (#475): the sounds a movie's ticks make (`sound`),
//! made by the built-in voices, placed on the film's time line and mixed,
//! with the soundtrack when there is one, into one stereo track.
//!
//! Only a simulation or a persistent movie sounds, and either renders on
//! one thread, in order: each tick runs once, and its sounds come with the
//! one frame whose ticks ran it. The first frame drawn runs the ticks
//! before it again only to catch up (`render --from`); those sounds are
//! marked [`catchup`](psanim::Sound::catchup) and left out, so every tick's
//! sound is mixed exactly once (`docs/cli.md`, "Sounds a movie makes").
//!
//! The declaration's `/Cues` (#194) are mixed too, at their own times, and
//! a sound map (`render --sounds map.json`) gives names files of samples,
//! looked up before the voices.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};

use psanim::sound::{Cue, Sound, SoundOpts, Sounds};
use psanim::voice::{self, VoiceOptions};
use serde_json::json;

use crate::encode::Soundtrack;

/// The mix's sample rate: Opus's own, and AAC's usual one.
pub const RATE: u32 = 48_000;

/// The loudest sample the mix may have: −1 dBFS, the voices' own peak,
/// headroom for the AAC and Opus encoders' overshoot.
pub const CEILING: f32 = voice::PEAK as f32;

/// What the mix says when Ctrl-C stops it (#576).
const INTERRUPTED: &str = "interrupted while the sounds were mixed";

/// How many frames are mixed at a time: about five and a half seconds,
/// 2 MB. A sound lasts at most ten ([`voice::MAX_SECONDS`],
/// [`FILE_SECONDS`]), so one the full cache lost ([`CACHE_SAMPLES`]) is
/// made again at most twice.
const BLOCK: usize = 1 << 18;

/// How fast the limiter turns down before a peak, in seconds.
const ATTACK: f64 = 0.005;

/// How fast it comes back up after one: the gain's time constant.
const RELEASE: f64 = 0.05;

/// How long a sound still playing at the render's end takes to fade out,
/// as a cut soundtrack does.
const FADE: f64 = 0.05;

/// Where in the render a sound plays, in seconds from its first frame
/// (`start`, the first frame's time). `t` is its tick's time and `shown`
/// the time of the frame whose ticks made it, the first that shows what
/// the tick did.
///
/// The rule a live host follows (`docs/audio.md`, "Live"): one frame
/// interval after the tick, and never before the frame that shows it. So
/// a sound is never ahead of its picture and at most a frame behind it,
/// and the spacing of sounds a frame apart is kept. A persistent movie's
/// tick paints the frame at its own time, so it plays one tick sooner:
/// with the tick rate the frame rate, on the frame itself.
pub fn place(t: f64, shown: f64, start: f64, fps: f64, tick_rate: f64, persistent: bool) -> f64 {
    let lag = 1.0 / fps - if persistent { 1.0 / tick_rate } else { 0.0 };
    ((t + lag).max(shown) - start).max(0.0)
}

/// The longest part of a sound file the mix plays, in seconds: a sound
/// effect's or a note's, as the macOS host reads one.
pub const FILE_SECONDS: f64 = 10.0;

/// One name of a sound map: a file and the gain to play it at.
#[derive(Clone, Debug, PartialEq)]
pub struct MapEntry {
    pub file: PathBuf,
    /// 0 to 1, times the sound's own `/Gain`.
    pub gain: f64,
}

/// A host's sound map (#194, `render --sounds map.json`): a sound's name
/// to a file of samples, looked up before the built-in voices. The JSON is
/// an object of names, each a file's path or `{"file": path, "gain": g}`,
/// the shape the macOS host's `"sounds"` and the page's `sounds` take. A
/// relative path is from the map's folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SoundMap {
    pub entries: BTreeMap<String, MapEntry>,
}

impl SoundMap {
    /// Read a map from its JSON text; `base` is the folder relative paths
    /// start from. The files are not looked at.
    pub fn parse(text: &str, base: &Path) -> Result<SoundMap, String> {
        let v: serde_json::Value =
            serde_json::from_str(text).map_err(|e| format!("not JSON: {e}"))?;
        let serde_json::Value::Object(names) = v else {
            return Err(
                r#"a sound map is a JSON object of names: {"thud": "thud.wav", "c4": {"file": "piano/c4.wav", "gain": 0.8}}"#
                    .into(),
            );
        };
        let mut entries = BTreeMap::new();
        for (name, v) in names {
            if name.is_empty() || name.len() > psanim::sound::MAX_NAME {
                return Err(format!(
                    "the name {name:?} is not 1 to {} bytes",
                    psanim::sound::MAX_NAME
                ));
            }
            let (file, gain) = match &v {
                serde_json::Value::String(f) => (f.as_str(), 1.0),
                serde_json::Value::Object(o) => {
                    if let Some(k) = o.keys().find(|k| *k != "file" && *k != "gain") {
                        return Err(format!(
                            "{name}: no key {k:?}; an entry has \"file\" and, if you like, \"gain\""
                        ));
                    }
                    let Some(f) = o.get("file").and_then(|f| f.as_str()) else {
                        return Err(format!("{name}: \"file\" must be a file's path"));
                    };
                    let g = match o.get("gain") {
                        None => 1.0,
                        Some(g) => g
                            .as_f64()
                            .filter(|g| (0.0..=1.0).contains(g))
                            .ok_or_else(|| format!("{name}: \"gain\" is 0 to 1"))?,
                    };
                    (f, g)
                }
                _ => {
                    return Err(format!(
                        r#"{name}: an entry is a file's path or {{"file": path, "gain": 0.8}}"#
                    ));
                }
            };
            if file.is_empty() || file.contains('\0') {
                return Err(format!("{name}: the file's path is empty"));
            }
            entries.insert(
                name,
                MapEntry {
                    file: resolve_path(file, base),
                    gain,
                },
            );
        }
        Ok(SoundMap { entries })
    }

    /// Read a map's file. The files it names are not looked at.
    pub fn read_names(path: &Path) -> Result<SoundMap, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let base = path.parent().unwrap_or(Path::new(""));
        SoundMap::parse(&text, base).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Read a map's file, and check that each file it names is one.
    pub fn read(path: &Path) -> Result<SoundMap, String> {
        let map = SoundMap::read_names(path)?;
        for (name, e) in &map.entries {
            if !e.file.is_file() {
                return Err(format!(
                    "{}: {name}: no such file {}",
                    path.display(),
                    e.file.display()
                ));
            }
        }
        Ok(map)
    }

    /// The map as JSON, every path as it was resolved.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::Value::Object(
            self.entries
                .iter()
                .map(|(n, e)| (n.clone(), json!({"file": e.file, "gain": e.gain})))
                .collect(),
        )
    }
}

/// A map's path, with `~/` for the home folder as the macOS host takes
/// it, and a relative one from `base`.
fn resolve_path(file: &str, base: &Path) -> PathBuf {
    if let Some(rest) = file.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    let p = Path::new(file);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p)
    }
}

/// Whether a sound's name can be made: a name in the sound map (#194),
/// else a built-in voice (`psanim::voice`).
pub fn resolve(name: &str, map: &SoundMap) -> Result<(), String> {
    if map.entries.contains_key(name) || voice::info(name).is_some() {
        return Ok(());
    }
    let mapped = if map.entries.is_empty() {
        "no --sounds map was given".to_string()
    } else {
        format!(
            "the --sounds map names {}",
            map.entries
                .keys()
                .map(|n| format!("/{n}"))
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    Err(format!(
        "nothing is called /{name}: {mapped}, and the built-in voices are {}",
        voice::names()
            .map(|n| format!("/{n}"))
            .collect::<Vec<_>>()
            .join(" ")
    ))
}

/// A sound's samples at `/Gain 1` (the mix applies its gain, a plain
/// scale, so one waveform serves every gain).
pub fn synthesize(name: &str, opts: &SoundOpts, rate: u32) -> Result<Vec<f32>, String> {
    let o = VoiceOptions {
        gain: None,
        pitch: opts.pitch,
        length: opts.length,
        from: opts.from,
        hold: opts.hold,
        seed: opts.seed,
    };
    voice::render(name, &o, rate).map_err(|e| format!("/{name}: {e}"))
}

/// The file of map entry `name`, as [`Mix::load_files`] says.
pub fn read_entry(
    name: &str,
    e: &MapEntry,
    stopped: &dyn Fn() -> bool,
) -> Result<Vec<f32>, String> {
    // A little over the cut, so that `cut_file` sees a file cut.
    let mut x = crate::encode::decode_mono(&e.file, RATE, FILE_SECONDS + 0.1, stopped)
        .map_err(|m| format!("--sounds /{name}: {m}"))?;
    cut_file(&mut x, e.gain);
    Ok(x)
}

/// Scale a file's samples by its entry's gain, and fade them out if
/// [`FILE_SECONDS`] cut them.
fn cut_file(x: &mut Vec<f32>, gain: f64) {
    let full = (FILE_SECONDS * f64::from(RATE)) as usize;
    let cut = x.len() > full;
    x.truncate(full);
    let fade = (FADE * f64::from(RATE)).round() as usize;
    let n = x.len();
    for (i, v) in x.iter_mut().enumerate() {
        let mut g = gain;
        if cut && i + fade >= n {
            g *= (n - i) as f64 / fade as f64;
        }
        *v = (f64::from(*v) * g) as f32;
    }
}

/// The most samples the waveform cache keeps (64 MB): past it the cache
/// starts again, so a step whose pitch never repeats costs time, not
/// memory.
const CACHE_SAMPLES: usize = 16 << 20;

/// A sound's name and the options its samples depend on (not `/Gain` or
/// `/Pan`, which the mix applies), as a key for samples made once.
pub type Key = (String, [u64; 5]);

pub fn key(name: &str, o: &SoundOpts) -> Key {
    let bits = |v: Option<f64>| v.map_or(u64::MAX, f64::to_bits);
    (
        name.to_string(),
        [
            bits(o.pitch),
            bits(o.length),
            bits(o.from),
            bits(o.hold),
            bits(o.seed),
        ],
    )
}

/// One sound placed on the render's time line.
#[derive(Clone, Debug, PartialEq)]
struct Placed {
    /// Seconds from the render's first frame.
    at: f64,
    name: String,
    opts: SoundOpts,
}

/// The sounds a render collects, frame by frame, and their mix.
#[derive(Default)]
pub struct Mix {
    placed: Vec<Placed>,
    by_name: BTreeMap<String, u64>,
    /// Sounds of ticks run only to catch up: left out.
    catchup: u64,
    /// Of `placed`, the cues (`/Cues`).
    cues: u64,
    /// The sound map (`--sounds`): names looked up before the voices.
    pub map: SoundMap,
    /// The map's files that were placed, decoded (mono, [`RATE`]), each at
    /// its entry's gain ([`Mix::load_files`]).
    files: HashMap<String, Vec<f32>>,
    /// Sounds the movie dropped before they were taken.
    pub dropped: usize,
    /// `render --no-sounds` (#576): the sounds are counted, never made or
    /// mixed, so a name no voice has is no error.
    pub muted: bool,
}

impl Mix {
    /// Take one frame's sounds: each not of a catch-up tick is placed at
    /// `at(t)` (see [`place`]). A name no voice has is an error, at the
    /// frame that made it.
    pub fn take(&mut self, sounds: Sounds, at: impl Fn(f64) -> f64) -> Result<(), String> {
        self.dropped += sounds.dropped;
        for Sound {
            t,
            name,
            opts,
            catchup,
        } in sounds.list
        {
            if catchup {
                self.catchup += 1;
                continue;
            }
            if !self.muted {
                resolve(&name, &self.map)
                    .map_err(|e| format!("sound at {} s: {e}", crate::seconds(t)))?;
            }
            *self.by_name.entry(name.clone()).or_insert(0) += 1;
            self.placed.push(Placed {
                at: at(t),
                name,
                opts,
            });
        }
        Ok(())
    }

    /// Place the cues (`/Cues`) that fall in the render's span, `start`
    /// up to `end` seconds of movie time, each at its own time less the
    /// start: a cue is known in advance, so it plays as the frame showing
    /// its time goes up, with no frame's lag. A cue before the span is
    /// left out, as a step's sound before `--from` is. A name in neither
    /// the map nor the voices is an error naming the cue.
    pub fn add_cues(&mut self, cues: &[Cue], start: f64, end: f64) -> Result<(), String> {
        for (i, c) in cues.iter().enumerate() {
            if !self.muted {
                resolve(&c.name, &self.map).map_err(|e| format!("cue {i} at {} s: {e}", c.t))?;
            }
            if !(start..end).contains(&c.t) {
                continue;
            }
            *self.by_name.entry(c.name.clone()).or_insert(0) += 1;
            self.cues += 1;
            self.placed.push(Placed {
                at: c.t - start,
                name: c.name.clone(),
                opts: c.opts,
            });
        }
        Ok(())
    }

    /// Decode the map's files that a placed sound names, once each: mono
    /// (the channels' mean, as the macOS host plays a file), at [`RATE`],
    /// their first [`FILE_SECONDS`] (a file cut there fades out over its
    /// last 50 ms), at the entry's gain. Polls `stopped` (Ctrl-C).
    pub fn load_files(&mut self, stopped: &dyn Fn() -> bool) -> Result<(), String> {
        let wanted: Vec<(String, MapEntry)> = self
            .map
            .entries
            .iter()
            .filter(|(n, _)| !self.files.contains_key(*n) && self.by_name.contains_key(*n))
            .map(|(n, e)| (n.clone(), e.clone()))
            .collect();
        for (name, e) in wanted {
            let x = read_entry(&name, &e, stopped)?;
            self.files.insert(name, x);
        }
        Ok(())
    }

    /// Check with ffprobe that ffmpeg can read each of the map's files not
    /// decoded yet (those only a step's `sound` may name: [`Mix::load_files`]
    /// decodes them once the frames are done), so a file it cannot read
    /// stops the render before its first frame. Polls `stopped` (Ctrl-C).
    pub fn probe_files(&self, stopped: &dyn Fn() -> bool) -> Result<(), String> {
        for (name, e) in &self.map.entries {
            if self.files.contains_key(name) {
                continue;
            }
            if stopped() {
                return Err("interrupted while ffprobe read the --sounds map's files".into());
            }
            crate::encode::probe_mono(&e.file, stopped)
                .map_err(|m| format!("--sounds /{name}: {m}"))?;
        }
        Ok(())
    }

    /// How many sounds were placed.
    pub fn len(&self) -> usize {
        self.placed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.placed.is_empty()
    }

    /// What `render --json` says: the sounds mixed, by name, and those
    /// left out.
    pub fn json(&self, mixed: bool) -> serde_json::Value {
        json!({"count": self.placed.len(), "names": self.by_name, "catchup": self.catchup,
               "cues": self.cues, "dropped": self.dropped, "mixed": mixed, "rate": RATE})
    }

    /// The names and counts, for the summary line: `/thud 3, /tick 12`.
    pub fn names(&self) -> String {
        self.by_name
            .iter()
            .map(|(n, k)| format!("/{n} {k}"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// The mix, `seconds` long, given to `sink` a part at a time:
    /// interleaved stereo at [`RATE`], the sounds over `bed` (the
    /// soundtrack, padded or cut to the length), then limited to
    /// [`CEILING`]. A sound still playing at the end fades out over its
    /// last 50 ms. Neither the soundtrack nor the mix is ever all in
    /// memory (#704). Polls `stopped` (Ctrl-C) as it goes, and stops once
    /// it is up (#576), or once `sink` says no.
    pub fn stream(
        &self,
        seconds: f64,
        bed: Option<&Soundtrack>,
        stopped: &dyn Fn() -> bool,
        sink: &mut Sink,
    ) -> Result<(), String> {
        let mut mixer = Mixer::new(self, frames(seconds), BLOCK);
        if let Some(bed) = bed {
            bed.stream(RATE, stopped, &mut |x| mixer.bed(x, stopped, sink))?;
        }
        mixer.finish(stopped, sink)
    }
}

/// Where a mix goes, a part at a time: interleaved stereo at [`RATE`].
pub type Sink<'a> = dyn FnMut(&[f32]) -> Result<(), String> + 'a;

/// What gives a whole mix to a [`Sink`].
pub type Feed<'a> = dyn FnMut(&mut Sink) -> Result<(), String> + 'a;

/// How many frames (one sample a side) a mix `seconds` long has.
pub fn frames(seconds: f64) -> usize {
    (seconds * f64::from(RATE)).round().max(0.0) as usize
}

/// [`Mix::stream`]'s state: the block being filled, and what the next
/// ones need of the past.
///
/// The samples do not depend on where the blocks end. A float sum does
/// depend on its order, so in each block every sample is the bed's, then
/// each sound's in the order they were placed, and the limiter carries
/// its state from block to block.
struct Mixer<'a> {
    mix: &'a Mix,
    /// The mix's length, and a block's, in frames.
    frames: usize,
    block: usize,
    fade: usize,
    /// The sounds not reached yet, last first: the frame each starts at
    /// and its place in `mix.placed`.
    coming: Vec<(usize, usize)>,
    /// The sounds reached and not over: place in `mix.placed`, first frame.
    sounding: Vec<(usize, usize)>,
    /// Waveforms made once for each name and options, made as they are
    /// needed, the cache bounded ([`CACHE_SAMPLES`]).
    made: HashMap<Key, Vec<f32>>,
    held: usize,
    /// Frames mixed so far: where `buf` starts.
    at: usize,
    /// The block being filled, the bed's samples in it so far.
    buf: Vec<f32>,
    limiter: Limiter,
    /// What the limiter let go of the last block.
    out: Vec<f32>,
}

impl<'a> Mixer<'a> {
    fn new(mix: &'a Mix, frames: usize, block: usize) -> Mixer<'a> {
        let mut coming: Vec<(usize, usize)> = mix
            .placed
            .iter()
            .enumerate()
            .map(|(k, p)| ((p.at * f64::from(RATE)).round() as usize, k))
            .filter(|(first, _)| *first < frames)
            .collect();
        coming.sort_unstable_by(|a, b| b.cmp(a));
        Mixer {
            mix,
            frames,
            block,
            fade: ((FADE * f64::from(RATE)).round() as usize).clamp(1, frames.max(1)),
            coming,
            sounding: Vec::new(),
            made: HashMap::new(),
            held: 0,
            at: 0,
            buf: Vec::new(),
            limiter: Limiter::new(CEILING, RATE),
            out: Vec::new(),
        }
    }

    /// How many samples the block being filled has when it is full: none
    /// once the mix is as long as it should be.
    fn full(&self) -> usize {
        2 * self.block.min(self.frames - self.at)
    }

    /// The bed's next samples. Those past the mix's end are left out.
    fn bed(
        &mut self,
        mut samples: &[f32],
        stopped: &dyn Fn() -> bool,
        sink: &mut Sink,
    ) -> Result<(), String> {
        while !samples.is_empty() && self.full() > 0 {
            let room = self.full() - self.buf.len();
            let (now, later) = samples.split_at(room.min(samples.len()));
            self.buf.extend_from_slice(now);
            samples = later;
            if now.len() == room {
                self.flush(stopped, sink)?;
            }
        }
        Ok(())
    }

    /// The rest of the mix, once the bed has ended.
    fn finish(mut self, stopped: &dyn Fn() -> bool, sink: &mut Sink) -> Result<(), String> {
        while self.full() > 0 {
            self.buf.resize(self.full(), 0.0);
            self.flush(stopped, sink)?;
        }
        self.limiter.finish(&mut self.out);
        sink(&self.out)
    }

    /// Add the sounds to the full block, limit it, and give it on.
    fn flush(&mut self, stopped: &dyn Fn() -> bool, sink: &mut Sink) -> Result<(), String> {
        if stopped() {
            return Err(INTERRUPTED.into());
        }
        let (mix, n, fade) = (self.mix, self.frames, self.fade);
        let (start, end) = (self.at, self.at + self.buf.len() / 2);
        while let Some((first, k)) = self.coming.pop_if(|(first, _)| *first < end) {
            self.sounding.push((k, first));
        }
        // In the order they were placed, whenever each began.
        self.sounding.sort_unstable();
        for (k, first) in std::mem::take(&mut self.sounding) {
            if stopped() {
                return Err(INTERRUPTED.into());
            }
            let p = &mix.placed[k];
            let file = mix.files.get(&p.name);
            if file.is_none() && mix.map.entries.contains_key(&p.name) {
                return Err(format!("/{}: its file was not read", p.name));
            }
            let key = key(&p.name, &p.opts);
            if file.is_none() && !self.made.contains_key(&key) {
                let samples = synthesize(&p.name, &p.opts, RATE)?;
                if self.held + samples.len() > CACHE_SAMPLES {
                    self.made.clear();
                    self.held = 0;
                }
                self.held += samples.len();
                self.made.insert(key.clone(), samples);
            }
            let s = file.unwrap_or_else(|| &self.made[&key]);
            let over = first + s.len();
            let cut = over > n;
            let gain = p.opts.gain.unwrap_or(1.0);
            let (left, right) = pan_gains(p.opts.pan.unwrap_or(0.0));
            let (left, right) = (left * gain, right * gain);
            for at in first.max(start)..over.min(end) {
                let mut v = f64::from(s[at - first]);
                if cut && at >= n - fade {
                    v *= (n - at) as f64 / fade as f64;
                }
                self.buf[2 * (at - start)] += (v * left) as f32;
                self.buf[2 * (at - start) + 1] += (v * right) as f32;
            }
            if over > end {
                self.sounding.push((k, first));
            }
        }
        self.out.clear();
        self.limiter.push(&self.buf, &mut self.out);
        self.buf.clear();
        self.at = end;
        sink(&self.out)
    }
}

/// The left and right gains for `pan`, −1 to 1: equal power, as the
/// browser's `StereoPannerNode` pans a mono source, so the centre is
/// 1/√2 on each side.
fn pan_gains(pan: f64) -> (f64, f64) {
    let x = (pan.clamp(-1.0, 1.0) + 1.0) / 8.0; // a quarter turn, in turns
    (voice::cos2pi(x), voice::sin2pi(x))
}

/// Turns interleaved stereo down where it would pass its ceiling, both
/// channels by the same gain, and leaves it alone elsewhere. It holds back
/// [`ATTACK`] of sound to look ahead: the gain falls over `ATTACK` before
/// a peak (the lowest gain any sample in the next `ATTACK` needs, averaged
/// over the last `ATTACK`) and recovers over [`RELEASE`], never above what
/// each sample needs, so no sample passes the ceiling. What comes out does
/// not depend on how the sound was cut up going in.
struct Limiter {
    ceiling: f32,
    /// [`ATTACK`] in frames.
    ahead: usize,
    /// The part of the way back to 1 the gain goes in a frame.
    release: f64,
    /// Whether any sample yet was over the ceiling. Until one is, the gain
    /// is 1 and the sound goes through as it is.
    on: bool,
    /// The sound held back while not `on`: at most `ahead` frames.
    quiet: Vec<f32>,
    /// The same once `on`, each frame with the gain it needs.
    waiting: VecDeque<([f32; 2], f64)>,
    /// Of the frames waiting, each that needs less than all after it: its
    /// number and need, rising. The first is the lowest need ahead.
    lowest: VecDeque<(usize, f64)>,
    /// The lowest need ahead of each of the last `ahead + 1` frames given,
    /// and their sum.
    past: VecDeque<f64>,
    sum: f64,
    gain: f64,
    /// Frames given out so far.
    given: usize,
}

impl Limiter {
    fn new(ceiling: f32, rate: u32) -> Limiter {
        Limiter {
            ceiling,
            ahead: ((ATTACK * f64::from(rate)).round() as usize).max(1),
            release: 1.0 / (RELEASE * f64::from(rate)),
            on: false,
            quiet: Vec::new(),
            waiting: VecDeque::new(),
            lowest: VecDeque::new(),
            past: VecDeque::new(),
            sum: 0.0,
            gain: 1.0,
            given: 0,
        }
    }

    /// Take the sound's next frames, and put those that are ready on `out`.
    fn push(&mut self, x: &[f32], out: &mut Vec<f32>) {
        if !self.on {
            if x.iter().all(|v| v.abs() <= self.ceiling) {
                self.quiet.extend_from_slice(x);
                let ready = self.quiet.len().saturating_sub(2 * self.ahead);
                out.extend(self.quiet.drain(..ready));
                self.given += ready / 2;
                return;
            }
            // As if it had been on all along: nothing given needed less
            // than 1, nor did anything it looked ahead to.
            self.on = true;
            let past = self.given.min(self.ahead + 1);
            self.past.extend(std::iter::repeat_n(1.0, past));
            self.sum = past as f64;
            for f in std::mem::take(&mut self.quiet).as_chunks::<2>().0 {
                self.take(*f, out);
            }
        }
        for f in x.as_chunks::<2>().0 {
            self.take(*f, out);
        }
    }

    /// The frames held back, at the sound's end.
    fn finish(&mut self, out: &mut Vec<f32>) {
        out.clear();
        out.append(&mut self.quiet);
        while !self.waiting.is_empty() {
            self.give(out);
        }
    }

    fn take(&mut self, f: [f32; 2], out: &mut Vec<f32>) {
        let p = f64::from(f[0].abs().max(f[1].abs()));
        let ceiling = f64::from(self.ceiling);
        let need = if p > ceiling { ceiling / p } else { 1.0 };
        while self.lowest.back().is_some_and(|(_, n)| *n >= need) {
            self.lowest.pop_back();
        }
        self.lowest
            .push_back((self.given + self.waiting.len(), need));
        self.waiting.push_back((f, need));
        if self.waiting.len() > self.ahead {
            self.give(out);
        }
    }

    /// Give out the first frame waiting: all it looks ahead to is there.
    fn give(&mut self, out: &mut Vec<f32>) {
        let Some((f, need)) = self.waiting.pop_front() else {
            return;
        };
        let (i, a) = (self.given, self.ahead);
        self.given += 1;
        let (at, lowest) = self.lowest[0];
        if at == i {
            self.lowest.pop_front();
        }
        // Averaged over [i − a, i]: each term looks as far as i, so it is
        // at most this frame's need, and so is their mean.
        self.sum += lowest;
        self.past.push_back(lowest);
        if i > a {
            self.sum -= self.past.pop_front().unwrap_or(0.0);
        }
        // Near the start the window reaches before the track: those terms
        // count as 1 (nothing to turn down there).
        let terms = (i + 1).min(a + 1);
        let mean = (self.sum + (a + 1 - terms) as f64) / (a + 1) as f64;
        // A short window's padding with 1 could lift the mean over a need
        // seen in it: never go above the sample's own need.
        let attack = mean.min(need);
        self.gain = attack.min(self.gain + (1.0 - self.gain) * self.release);
        out.extend(f.map(|v| {
            if self.gain < 1.0 {
                (f64::from(v) * self.gain) as f32
            } else {
                v
            }
        }));
    }
}

/// A WAV file of 32-bit float samples: `channels` interleaved at `rate`.
pub fn wav_f32(samples: &[f32], channels: u16, rate: u32) -> Vec<u8> {
    let mut b = wav_f32_head(samples.len(), channels, rate);
    b.reserve(samples.len() * 4);
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

/// [`wav_f32`]'s bytes before its `samples` samples. A size over 4 GB
/// (three hours of stereo) does not fit its 32 bits and is given as the
/// most they hold, which ffmpeg reads as "to the end of the file".
pub fn wav_f32_head(samples: usize, channels: u16, rate: u32) -> Vec<u8> {
    let data = samples as u64 * 4;
    let size = |n: u64| u32::try_from(n).unwrap_or(u32::MAX).to_le_bytes();
    let mut b = Vec::with_capacity(58);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&size(50 + data));
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&18u32.to_le_bytes());
    b.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 4 * u32::from(channels)).to_le_bytes());
    b.extend_from_slice(&(4 * channels).to_le_bytes());
    b.extend_from_slice(&32u16.to_le_bytes());
    b.extend_from_slice(&0u16.to_le_bytes()); // no extension
    b.extend_from_slice(b"fact");
    b.extend_from_slice(&4u32.to_le_bytes());
    b.extend_from_slice(&size(samples as u64 / u64::from(channels.max(1))));
    b.extend_from_slice(b"data");
    b.extend_from_slice(&size(data));
    b
}

/// Interleaved samples as raw little-endian 32-bit floats, as ffmpeg's
/// `-f f32le` reads them.
pub fn f32le(samples: &[f32]) -> Vec<u8> {
    samples.iter().flat_map(|s| s.to_le_bytes()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(t: f64, name: &str, opts: SoundOpts, catchup: bool) -> Sound {
        Sound {
            t,
            name: name.into(),
            opts,
            catchup,
        }
    }

    #[test]
    fn a_sound_is_never_before_its_frame_and_at_most_a_frame_after() {
        // A simulation at 60 ticks a second, filmed at 30: the frame at
        // 1.0 s ran ticks 59 and 58 (their state is first shown there).
        let (fps, rate) = (30.0, 60.0);
        for k in [58.0, 59.0] {
            let at = place(k / rate, 1.0, 0.0, fps, rate, false);
            assert!((1.0..1.0 + 1.0 / fps).contains(&at), "tick {k}: {at}");
        }
        // Two ticks a frame apart keep their spacing.
        let a = place(58.0 / rate, 1.0, 0.0, fps, rate, false);
        let b = place(59.0 / rate, 1.0, 0.0, fps, rate, false);
        assert!((b - a - 1.0 / rate).abs() < 1e-12);
        // Ticks as fast as frames: on the frame that shows the tick.
        assert!((place(29.0 / 30.0, 1.0, 0.0, 30.0, 30.0, false) - 1.0).abs() < 1e-12);
        // Frames faster than ticks: on the frame.
        assert!((place(29.0 / 30.0, 1.0, 0.0, 60.0, 30.0, false) - 1.0).abs() < 1e-12);
        // A persistent movie's tick paints its own frame: on it.
        assert!((place(1.0, 1.0, 0.0, 30.0, 30.0, true) - 1.0).abs() < 1e-12);
        // From a later start, the same moment less the start; never before 0.
        assert!((place(58.0 / rate, 1.0, 0.5, fps, rate, false) - (a - 0.5)).abs() < 1e-12);
        assert_eq!(place(0.0, 0.0, 0.0, fps, rate, false), 1.0 / fps);
        assert_eq!(place(0.4, 0.5, 0.5, fps, rate, false), 0.0);
    }

    #[test]
    fn catchup_sounds_are_left_out_and_unknown_names_refused() {
        let mut m = Mix::default();
        let opts = SoundOpts {
            pitch: Some(440.0),
            ..SoundOpts::default()
        };
        m.take(
            Sounds {
                list: vec![
                    sound(0.1, "tick", opts, true),
                    sound(0.2, "tick", opts, false),
                    sound(0.3, "tick", opts, false),
                    sound(0.3, "thud", SoundOpts::default(), false),
                ],
                dropped: 0,
            },
            |t| t,
        )
        .unwrap();
        assert_eq!(m.len(), 3);
        assert_eq!(m.names(), "/thud 1, /tick 2");
        assert_eq!(m.json(true)["catchup"], 1);
        let e = m
            .take(
                Sounds {
                    list: vec![sound(1.0, "boing", SoundOpts::default(), false)],
                    dropped: 0,
                },
                |t| t,
            )
            .unwrap_err();
        assert!(e.contains("/boing") && e.contains("/thud"), "{e}");
    }

    #[test]
    fn a_sound_map_is_read_and_checked() {
        let base = Path::new("/maps");
        let m = SoundMap::parse(
            r#"{"thud": "thud.wav", "c4": {"file": "piano/c4.wav", "gain": 0.8},
                "abs": {"file": "/s/a.wav"}}"#,
            base,
        )
        .unwrap();
        assert_eq!(
            m.entries["thud"],
            MapEntry {
                file: "/maps/thud.wav".into(),
                gain: 1.0
            }
        );
        assert_eq!(m.entries["c4"].file, PathBuf::from("/maps/piano/c4.wav"));
        assert_eq!(m.entries["c4"].gain, 0.8);
        assert_eq!(m.entries["abs"].file, PathBuf::from("/s/a.wav"));
        assert_eq!(m.to_json()["c4"]["gain"], 0.8);
        for (bad, says) in [
            ("[]", "a JSON object of names"),
            ("{", "not JSON"),
            (r#"{"": "a.wav"}"#, "1 to 64 bytes"),
            (r#"{"a": ""}"#, "empty"),
            (r#"{"a": 3}"#, "a file's path or"),
            (r#"{"a": {"gain": 0.5}}"#, "\"file\" must be"),
            (r#"{"a": {"file": "a.wav", "gain": 2}}"#, "0 to 1"),
            (r#"{"a": {"file": "a.wav", "Gain": 1}}"#, "no key \"Gain\""),
        ] {
            let e = SoundMap::parse(bad, base).unwrap_err();
            assert!(e.contains(says), "{bad}: {e}");
        }
    }

    #[test]
    fn the_map_comes_before_the_voices_and_cues_play_at_their_times() {
        let mut m = Mix {
            map: SoundMap::parse(
                r#"{"thud": "x.wav", "bell": {"file": "b.wav", "gain": 0.5}}"#,
                Path::new("/"),
            )
            .unwrap(),
            ..Mix::default()
        };
        assert!(resolve("thud", &m.map).is_ok());
        assert!(resolve("tick", &m.map).is_ok());
        let e = resolve("boing", &m.map).unwrap_err();
        assert!(e.contains("/bell /thud") && e.contains("/chime"), "{e}");
        let e = resolve("boing", &SoundMap::default()).unwrap_err();
        assert!(e.contains("no --sounds map"), "{e}");
        let cue = |t: f64, name: &str| Cue {
            t,
            name: name.into(),
            opts: SoundOpts::default(),
        };
        // From 1 s to 2 s: the cue at 0.5 and the one at 2 are left out.
        m.add_cues(
            &[
                cue(0.5, "bell"),
                cue(1.0, "bell"),
                cue(1.25, "tick"),
                cue(2.0, "bell"),
            ],
            1.0,
            2.0,
        )
        .unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m.json(true)["cues"], 2);
        let e = m.add_cues(&[cue(5.0, "boing")], 1.0, 2.0).unwrap_err();
        assert!(e.starts_with("cue 0 at 5 s") && e.contains("/boing"), "{e}");
        // A muted mix counts any name.
        let mut muted = Mix {
            muted: true,
            ..Mix::default()
        };
        muted.add_cues(&[cue(0.0, "boing")], 0.0, 1.0).unwrap();
        assert_eq!(muted.names(), "/boing 1");
        // Its file not read: an error, not a voice in its place.
        assert!(mixed(&m, 1.0, None, &|| false).is_err());
        // The file's samples, at the map's gain, from the cue's time less
        // the start, centred.
        let mut x = vec![0.5f32; 100];
        cut_file(&mut x, 0.5);
        m.files.insert("bell".into(), x);
        let out = mixed(&m, 1.0, None, &|| false).unwrap();
        let c = std::f64::consts::FRAC_1_SQRT_2;
        assert_eq!(out[1], out[0]);
        assert!((f64::from(out[0]) - 0.25 * c).abs() < 1e-6, "{}", out[0]);
        assert!((f64::from(out[2 * 99]) - 0.25 * c).abs() < 1e-6);
        assert_eq!(out[2 * 100], 0.0);
        // The tick at 1.25 is the voice's.
        let tick = psanim::voice::render("tick", &VoiceOptions::default(), RATE).unwrap();
        let i = 12_000 + 3;
        assert!((f64::from(out[2 * i]) - f64::from(tick[3]) * c).abs() < 1e-6);
    }

    #[test]
    fn a_file_cut_at_ten_seconds_fades_out() {
        let mut m = Mix::default();
        let n = (FILE_SECONDS * f64::from(RATE)) as usize;
        let mut long = vec![1.0f32; n + 500];
        cut_file(&mut long, 1.0);
        m.files.insert("long".into(), long);
        let x = &m.files["long"];
        assert_eq!(x.len(), n);
        assert_eq!(x[0], 1.0);
        assert!(x[n - 1] < 0.001 && x[n - 1200] < 0.51 && x[n - 1200] > 0.49);
        // A shorter one is kept as it is, at its gain.
        let mut short = vec![1.0f32; 10];
        cut_file(&mut short, 0.25);
        m.files.insert("short".into(), short);
        assert_eq!(m.files["short"], vec![0.25f32; 10]);
    }

    #[test]
    fn a_muted_mix_counts_any_name() {
        let mut m = Mix {
            muted: true,
            ..Mix::default()
        };
        m.take(
            Sounds {
                list: vec![sound(1.0, "boing", SoundOpts::default(), false)],
                dropped: 0,
            },
            |t| t,
        )
        .unwrap();
        assert_eq!(m.names(), "/boing 1");
        assert_eq!(m.json(false)["mixed"], false);
    }

    #[test]
    fn the_mix_places_pans_and_cuts() {
        let mut m = Mix::default();
        let left = SoundOpts {
            pan: Some(-1.0),
            gain: Some(0.4),
            ..SoundOpts::default()
        };
        let quiet = SoundOpts {
            gain: Some(0.4),
            ..SoundOpts::default()
        };
        m.take(
            Sounds {
                list: vec![
                    sound(0.0, "click", left, false),
                    sound(0.0, "tone", quiet, false),
                ],
                dropped: 0,
            },
            |t| t + 0.25,
        )
        .unwrap();
        let out = mixed(&m, 0.5, None, &|| false).unwrap();
        assert_eq!(out.len(), 2 * 24_000);
        // Silence before 0.25 s, sound after.
        assert!(out[..2 * 12_000].iter().all(|&v| v == 0.0));
        let made = |name: &str, gain: f64| -> Vec<f32> {
            psanim::voice::render(
                name,
                &VoiceOptions {
                    gain: Some(gain),
                    ..VoiceOptions::default()
                },
                RATE,
            )
            .unwrap()
        };
        let (click, tone) = (made("click", 0.4), made("tone", 0.4));
        let c = std::f64::consts::FRAC_1_SQRT_2;
        // The click is hard left; the tone is in the middle, 1/√2 each side.
        let i = 12_000 + 5;
        // (/Gain applied by the mix, not the voice: equal to a float's rounding.)
        let want_r = (f64::from(tone[5]) * c) as f32;
        assert!((out[2 * i + 1] - want_r).abs() < 1e-5);
        assert!((out[2 * i] - (click[5] + want_r)).abs() < 1e-5);
        // The 0.4 s tone runs past the end: faded to nothing by the last sample.
        assert!(out[2 * 23_999].abs() < 1e-3 && out[2 * 23_999 + 1].abs() < 1e-3);
        // Under the ceiling the mix is the plain sum, untouched.
        assert!(out.iter().all(|v| v.abs() <= CEILING));
    }

    #[test]
    fn each_seed_is_its_own_noise_in_the_mix() {
        // Two clicks with other seeds, at other times: each is made with
        // its own seed (the cache keys on it), so neither is the other.
        let seeded = |k: f64| SoundOpts {
            seed: Some(k),
            pan: Some(-1.0),
            ..SoundOpts::default()
        };
        let mut m = Mix::default();
        m.take(
            Sounds {
                list: vec![
                    sound(0.0, "click", seeded(1.0), false),
                    sound(0.1, "click", seeded(2.0), false),
                ],
                dropped: 0,
            },
            |t| t,
        )
        .unwrap();
        let out = mixed(&m, 0.2, None, &|| false).unwrap();
        let made = |k: f64| -> Vec<f32> {
            let o = VoiceOptions {
                seed: Some(k),
                ..VoiceOptions::default()
            };
            psanim::voice::render("click", &o, RATE).unwrap()
        };
        let (one, two) = (made(1.0), made(2.0));
        assert_ne!(one, two);
        let left =
            |at: usize, len: usize| -> Vec<f32> { (at..at + len).map(|i| out[2 * i]).collect() };
        assert_eq!(left(0, one.len()), one);
        assert_eq!(left(4_800, two.len()), two);
    }

    #[test]
    fn a_bed_is_kept_as_it_is_under_the_ceiling() {
        let m = Mix::default();
        let bed: Vec<f32> = (0..2000).map(|i| ((i % 7) as f32 - 3.0) / 10.0).collect();
        let out = mixed(&m, 1000.0 / f64::from(RATE), Some(&bed), &|| false).unwrap();
        assert_eq!(out, bed);
        // Padded to the length.
        let out = mixed(&m, 2000.0 / f64::from(RATE), Some(&bed), &|| false).unwrap();
        assert_eq!(&out[..2000], &bed[..]);
        assert!(out[2000..].iter().all(|&v| v == 0.0));
    }

    #[test]
    fn the_limiter_never_lets_a_sample_past_the_ceiling() {
        // Hostile input: full-scale spikes, a loud square, isolated
        // samples far over, silences between, the first and last samples
        // loud.
        let mut x = vec![0f32; 2 * 20_000];
        let mut seed = 12345u64;
        for (i, v) in x.iter_mut().enumerate() {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let r = ((seed >> 33) as f64 / f64::from(1u32 << 31)) as f32 - 0.5;
            let f = i / 2;
            *v = match f {
                0..1000 => r * 0.2,
                1000..3000 => {
                    if f % 40 < 20 {
                        2.5
                    } else {
                        -2.5
                    }
                }
                3000..3005 => 9.0,
                3005..12_000 => r * 4.0,
                12_000..19_999 => 0.0,
                _ => -5.0,
            };
        }
        x[2 * 15_000 + 1] = 7.0; // one sample, right only
        let y = limited(&x, 4096);
        assert!(
            y.iter().all(|v| v.abs() <= CEILING),
            "{:?}",
            y.iter().fold(0f32, |m, v| m.max(v.abs()))
        );
        // Both channels share a gain: their ratio is kept.
        for i in (0..x.len()).step_by(2) {
            if x[i] != 0.0 && x[i + 1] != 0.0 {
                let (a, b) = (y[i] / x[i], y[i + 1] / x[i + 1]);
                assert!((a - b).abs() < 1e-4, "{i}: {a} vs {b}");
            }
        }
        // Far from any peak it leaves the signal alone; just before a peak
        // it is already down; it recovers after.
        assert_eq!(y[2 * 500], x[2 * 500]);
        assert!(y[2 * 990].abs() < x[2 * 990].abs() || x[2 * 990] == 0.0);
        assert!(x[2 * 14_000] == 0.0 && y[2 * 14_000] == 0.0);
        // A track that starts over the ceiling.
        let start = limited(&[3.0, -3.0, 0.5, 0.5, 0.1, 0.1], 2);
        assert!(start.iter().all(|v| v.abs() <= CEILING), "{start:?}");
        // Quiet input is the identity.
        let quiet: Vec<f32> = x.iter().map(|v| v.clamp(-0.5, 0.5)).collect();
        assert_eq!(limited(&quiet, 4096), quiet);
    }

    /// Ctrl-C stops the mix part way (#576): a stop that comes after a
    /// number of looks ends it with the interrupt's error, between sounds
    /// and between blocks, whatever the bed.
    #[test]
    fn ctrl_c_stops_the_mix() {
        use std::cell::Cell;
        // Up after `n` looks: the first `n` say go on.
        let after = |n: usize| {
            let looks = Cell::new(0usize);
            move || {
                looks.set(looks.get() + 1);
                looks.get() > n
            }
        };
        let mut m = Mix::default();
        let list = (0..10)
            .map(|k| sound(f64::from(k) * 0.1, "click", SoundOpts::default(), false))
            .collect();
        m.take(Sounds { list, dropped: 0 }, |t| t).unwrap();
        assert_eq!(mixed(&m, 2.0, None, &after(0)), Err(INTERRUPTED.into()));
        // Stopped between sounds.
        assert_eq!(mixed(&m, 2.0, None, &after(5)), Err(INTERRUPTED.into()));
        // A long loud bed: one look a block, and a stop at any ends it.
        let loud = vec![2.0f32; 2 * 20 * RATE as usize];
        let none = Mix::default();
        let looks = (loud.len() / 2).div_ceil(BLOCK);
        assert_eq!(looks, 4);
        for n in 0..looks {
            assert_eq!(
                mixed(&none, 20.0, Some(&loud), &after(n)),
                Err(INTERRUPTED.into()),
                "{n}"
            );
        }
        // With no stop, all of it.
        let out = mixed(&none, 20.0, Some(&loud), &after(looks)).unwrap();
        assert_eq!(out.len(), loud.len());
        assert!(out.iter().all(|v| v.abs() <= CEILING));
    }

    /// The mix as `render` makes it, gathered; `bed` comes in uneven parts.
    fn mixed(
        m: &Mix,
        seconds: f64,
        bed: Option<&[f32]>,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Vec<f32>, String> {
        mixed_by(m, frames(seconds), bed, BLOCK, 9999, stopped)
    }

    fn mixed_by(
        m: &Mix,
        frames: usize,
        bed: Option<&[f32]>,
        block: usize,
        part: usize,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Vec<f32>, String> {
        let mut out = Vec::new();
        let mut sink = |x: &[f32]| {
            out.extend_from_slice(x);
            Ok(())
        };
        let mut mixer = Mixer::new(m, frames, block);
        for x in bed.unwrap_or_default().chunks(part) {
            mixer.bed(x, stopped, &mut sink)?;
        }
        mixer.finish(stopped, &mut sink)?;
        Ok(out)
    }

    fn limited(x: &[f32], part: usize) -> Vec<f32> {
        let (mut l, mut out) = (Limiter::new(CEILING, RATE), Vec::new());
        for x in x.chunks(2 * part) {
            l.push(x, &mut out);
        }
        let mut end = Vec::new();
        l.finish(&mut end);
        out.extend(end);
        out
    }

    /// The mix as it was made before #704, the whole of it in memory: what
    /// the one made in blocks must equal, bit for bit.
    fn whole_mix(m: &Mix, n: usize, bed: Option<&[f32]>) -> Vec<f32> {
        let mut out = bed.unwrap_or_default().to_vec();
        out.resize(2 * n, 0.0);
        let fade = ((FADE * f64::from(RATE)).round() as usize).clamp(1, n.max(1));
        for p in &m.placed {
            let first = (p.at * f64::from(RATE)).round() as usize;
            if first >= n {
                continue;
            }
            let s = match m.files.get(&p.name) {
                Some(s) => s.clone(),
                None => synthesize(&p.name, &p.opts, RATE).unwrap(),
            };
            let cut = first + s.len() > n;
            let gain = p.opts.gain.unwrap_or(1.0);
            let (left, right) = pan_gains(p.opts.pan.unwrap_or(0.0));
            let (left, right) = (left * gain, right * gain);
            for (i, &v) in s.iter().take(n - first).enumerate() {
                let at = first + i;
                let mut v = f64::from(v);
                if cut && at >= n - fade {
                    v *= (n - at) as f64 / fade as f64;
                }
                out[2 * at] += (v * left) as f32;
                out[2 * at + 1] += (v * right) as f32;
            }
        }
        whole_limit(&mut out);
        out
    }

    /// The limiter as it was before #704, over the whole of `buf`.
    fn whole_limit(buf: &mut [f32]) {
        let (ceiling, rate) = (CEILING, RATE);
        let frames = buf.len() / 2;
        let peak = |i: usize| buf[2 * i].abs().max(buf[2 * i + 1].abs());
        if (0..frames).all(|i| peak(i) <= ceiling) {
            return;
        }
        let need: Vec<f64> = (0..frames)
            .map(|i| {
                let p = f64::from(peak(i));
                if p > f64::from(ceiling) {
                    f64::from(ceiling) / p
                } else {
                    1.0
                }
            })
            .collect();
        let a = ((ATTACK * f64::from(rate)).round() as usize).max(1);
        let mut ahead = vec![1.0; frames];
        let mut q: VecDeque<usize> = VecDeque::new();
        for j in (0..frames).rev() {
            while q.back().is_some_and(|&k| need[k] >= need[j]) {
                q.pop_back();
            }
            q.push_back(j);
            while q.front().is_some_and(|&k| k > j + a) {
                q.pop_front();
            }
            ahead[j] = need[q[0]];
        }
        let release = 1.0 / (RELEASE * f64::from(rate));
        let mut sum = 0.0;
        let mut gain: f64 = 1.0;
        for i in 0..frames {
            sum += ahead[i];
            if i > a {
                sum -= ahead[i - a - 1];
            }
            let terms = (i + 1).min(a + 1);
            let mean = (sum + (a + 1 - terms) as f64) / (a + 1) as f64;
            let attack = mean.min(need[i]);
            gain = attack.min(gain + (1.0 - gain) * release);
            if gain < 1.0 {
                buf[2 * i] = (f64::from(buf[2 * i]) * gain) as f32;
                buf[2 * i + 1] = (f64::from(buf[2 * i + 1]) * gain) as f32;
            }
        }
    }

    fn same(a: &[f32], b: &[f32], what: &str) {
        assert_eq!(a.len(), b.len(), "{what}");
        let off = a
            .iter()
            .zip(b)
            .position(|(a, b)| a.to_bits() != b.to_bits());
        assert_eq!(off, None, "{what}: the first sample that differs");
    }

    /// Numbers 0 up to 1, the same each run.
    fn dice(mut seed: u64) -> impl FnMut() -> f64 {
        move || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / f64::from(1u32 << 31)
        }
    }

    /// The mix made in blocks is the one made whole, to the bit (#704):
    /// sounds in no order of time, several at one sample, over the edges
    /// of blocks shorter and longer than they are and than the limiter
    /// looks ahead, cut at the end, from files and voices, with a bed that
    /// is short, long or none.
    #[test]
    fn a_mix_made_in_blocks_is_the_whole_mix_to_the_bit() {
        let mut roll = dice(704);
        let mut m = Mix {
            map: SoundMap::parse(r#"{"bell": "b.wav"}"#, Path::new("/")).unwrap(),
            ..Mix::default()
        };
        let bell = (0..7000).map(|i| ((i * i % 997) as f32 - 498.0) / 500.0);
        m.files.insert("bell".into(), bell.collect());
        let names = ["tick", "thud", "click", "tone", "knock", "bell"];
        let list = (0..60)
            .map(|k| {
                let opts = SoundOpts {
                    pan: Some(roll() * 2.0 - 1.0),
                    gain: Some(roll()),
                    ..SoundOpts::default()
                };
                // Half of them ten to a moment, the rest anywhere.
                let t = if k % 2 == 0 {
                    f64::from(k % 3) * 0.25
                } else {
                    roll() * 1.3
                };
                sound(t, names[k as usize % names.len()], opts, false)
            })
            .collect();
        m.take(Sounds { list, dropped: 0 }, |t| t).unwrap();
        let n = 57_600;
        let bed: Vec<f32> = (0..2 * n + 500).map(|_| (roll() - 0.5) as f32).collect();
        let beds = [None, Some(&bed[..]), Some(&bed[..n + 1]), Some(&[])];
        for (b, bed) in beds.into_iter().enumerate() {
            for n in [n, 1000, 240, 1, 0] {
                let want = whole_mix(&m, n, bed);
                if n > 1000 {
                    let plain: usize = want.iter().filter(|v| v.abs() > 0.8).count();
                    assert!(plain > 10, "the limiter has work: {plain}");
                }
                for (block, part) in [(BLOCK, 16_384), (4096, 9999), (241, 7), (240, 481), (7, 3)] {
                    let got = mixed_by(&m, n, bed, block, part, &|| false).unwrap();
                    same(&got, &want, &format!("bed {b}, {n} frames by {block}"));
                }
            }
        }
        // The order they were placed in is not the order they start in,
        // and it matters: a mix that added them by time would differ.
        let mut by_time = Mix {
            map: m.map.clone(),
            files: m.files.clone(),
            placed: m.placed.clone(),
            ..Mix::default()
        };
        by_time.placed.sort_by(|a, b| a.at.total_cmp(&b.at));
        assert_ne!(whole_mix(&by_time, n, None), whole_mix(&m, n, None));
    }

    /// The limiter over a sound cut up any way is the limiter over the
    /// whole of it, to the bit (#704): peaks at the first and last sample,
    /// around the ends of the parts and of its look-ahead, after a long
    /// quiet start, and samples that are not numbers.
    #[test]
    fn a_limiter_fed_in_parts_is_the_whole_one_to_the_bit() {
        let mut roll = dice(5);
        let quiet = |n: usize, roll: &mut dyn FnMut() -> f64| -> Vec<f32> {
            (0..2 * n).map(|_| (roll() - 0.5) as f32).collect()
        };
        let mut sounds: Vec<Vec<f32>> = Vec::new();
        for n in [1, 2, 239, 240, 241, 242, 481, 482, 3000] {
            for at in [0, 1, 239, 240, 241, 242, 480, 481, 2000, n - 1] {
                if at < n {
                    let mut x = quiet(n, &mut roll);
                    x[2 * at + at % 2] = 3.0;
                    sounds.push(x);
                }
            }
        }
        // Peaks here and there, some of them near each other.
        let mut x = quiet(20_000, &mut roll);
        for _ in 0..150 {
            let at = (roll() * roll() * 40_000.0) as usize;
            x[at] = (roll() * 8.0 - 4.0) as f32;
        }
        x[30_000] = f32::NAN;
        x[33_000] = f32::INFINITY;
        sounds.push(x);
        for (k, x) in sounds.iter().enumerate() {
            let mut want = x.clone();
            whole_limit(&mut want);
            for part in [1, 7, 239, 240, 241, 1000, 1 << 20] {
                same(&limited(x, part), &want, &format!("sound {k} by {part}"));
            }
        }
    }

    #[test]
    fn a_float_wav_has_the_right_header() {
        let w = wav_f32(&[0.0, 0.5, -0.5], 1, 48_000);
        assert_eq!(&w[..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(w[4..8].try_into().unwrap()) as usize,
            w.len() - 8
        );
        assert_eq!(&w[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([w[20], w[21]]), 3);
        assert_eq!(&w[38..42], b"fact");
        assert_eq!(&w[50..54], b"data");
        assert_eq!(u32::from_le_bytes(w[54..58].try_into().unwrap()), 12);
        assert_eq!(f32::from_le_bytes(w[62..66].try_into().unwrap()), 0.5);
    }
    /// A size its 32 bits do not hold is given as the most they do.
    #[test]
    fn a_float_wav_over_four_gigabytes_says_to_the_end() {
        let four_hours = 2 * frames(4.0 * 3600.0);
        let h = wav_f32_head(four_hours, 2, RATE);
        let at = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
        assert_eq!((at(4), at(54)), (u32::MAX, u32::MAX));
        assert_eq!(at(46) as usize, four_hours / 2);
    }
}
