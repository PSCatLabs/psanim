//! What `check` and `render` say when the film and its `--audio` differ in
//! length (#738). A note: a film may well use a part of a song, or go on
//! after it.

use std::time::{Duration, Instant};

use psanim::signals::{Track, beat_length};
use psanim::{Meta, Movie, Options, audio};

/// The least difference worth saying, in seconds (and in frames, below):
/// an encoder may pad a file by a few hundredths.
const LEAST: f64 = 0.1;
const LEAST_FRAMES: f64 = 1.5;
/// A level or band no higher is silence: noise at the floor of 0 may touch it.
const FLOOR: f64 = 0.01;
/// What loading the movie with another song may take, all in all.
const STEPS: u64 = 200_000_000;
const TIME: Duration = Duration::from_secs(10);

/// The note on a song of `seconds` whose first sample plays at `offset`,
/// under the frames `first..end` of the movie (`source` and `opts`, which
/// loaded as `meta`). None where they end together, where only silence is
/// cut, where a range (`--to`) is what cuts the song, and where the song
/// gave the movie its length.
pub fn note(
    source: &str,
    opts: &Options,
    meta: &Meta,
    (first, end): (u64, u64),
    (offset, seconds): (f64, f64),
) -> Option<String> {
    let whole = end == meta.frames;
    let stop = if whole {
        meta.duration
    } else {
        end as f64 / meta.fps
    };
    let start = first as f64 / meta.fps;
    let over = offset + seconds;
    let least = least(meta);
    let outruns = over < stop - least;
    let said = if outruns {
        if over <= start {
            format!(
                "none of the song plays under these frames: it is over at {over:.2} s, and they start at {start:.2} s"
            )
        } else {
            format!(
                "the {} at {stop:.2} s and the song at {over:.2} s: the last {:.2} s have no sound from it. To end with the song, set /Duration to {over:.2}",
                if whole { "film ends" } else { "frames end" },
                stop - over
            )
        }
    } else if offset >= stop {
        // Whatever the length was worked out from.
        return Some(format!(
            "none of the song plays under these frames: it starts at {offset:.2} s, and they end at {stop:.2} s"
        ));
    } else if whole && over.min(silent_from(opts)) > stop + least {
        format!(
            "the film ends at {stop:.2} s and the song at {over:.2} s: `render` cuts the song's last {:.2} s, with a fade of 0.05 s. That is right for a part of a song",
            over - stop
        )
    } else {
        return None;
    };
    (!from_the_song(source, opts, meta, outruns, over)).then_some(said)
}

/// When the song has gone silent for good, on the film's clock: every band
/// is 0 from there on, as `analyze` has it (the level, where signals that
/// were given have no bands). Never, for one that ends above 0 or is not
/// there.
fn silent_from(opts: &Options) -> f64 {
    let tracks = &opts.signals.tracks;
    let band = format!("{}.", audio::BAND);
    let bands = || tracks.iter().filter(|(name, _)| name.starts_with(&band));
    let silent = |t: &Track| {
        let sounds = t.samples.iter().rposition(|(_, v)| *v > FLOOR);
        let after = sounds.map_or(0, |i| i + 1);
        t.samples.get(after).map_or(f64::INFINITY, |(t, _)| *t)
    };
    bands()
        .map(|(_, t)| silent(t))
        .reduce(f64::max)
        .or_else(|| tracks.get(audio::LEVEL).map(silent))
        .unwrap_or(f64::INFINITY)
}

/// The song as another one.
#[derive(Clone, Copy)]
enum Other {
    /// Played at this many times its times, and so many seconds later.
    Moved(f64, f64),
    /// Over this many seconds sooner, without the last event of each track,
    /// and at the tempo it had: beats are never quite even.
    Cut(f64),
}

impl Other {
    fn change(self, opts: &mut Options, over: f64) {
        let over = over.min(silent_from(opts)).max(0.0);
        let of_song = |name: &str| name.starts_with("audio.");
        let signals = &mut opts.signals;
        let tracks = signals.tracks.iter_mut().filter(|(n, _)| of_song(n));
        let events = signals.events.iter_mut().filter(|(n, _)| of_song(n));
        match self {
            Other::Moved(by, later) => {
                let moved = |t: &mut f64| *t = *t * by + later;
                tracks.for_each(|(_, l)| l.samples.iter_mut().for_each(|(t, _)| moved(t)));
                events.for_each(|(_, times)| times.iter_mut().for_each(moved));
            }
            Other::Cut(sooner) => {
                let end = over - sooner.min(over / 2.0);
                // One sample is a constant: how many bands there are.
                for (_, l) in tracks.filter(|(_, l)| l.samples.len() > 1) {
                    l.samples.retain(|(t, _)| *t < end);
                    l.samples.push((end, 0.0));
                }
                for (_, times) in events {
                    let tempo = beat_length(times);
                    times.pop();
                    if let (Some(was), Some(is)) = (tempo, beat_length(times)) {
                        times.iter_mut().for_each(|t| *t *= was / is);
                    }
                }
            }
        }
    }
}

/// Whether the movie works its length out from the song, or may: it is
/// loaded with other songs, and the length is its own only if none of them
/// changes it.
///
/// (What the movie *read* of the song would not tell: a film of a length of
/// its own is cut on the song's beats as well.)
///
/// One that ends before the song may rest on any beat, or on the tempo: the
/// song is played slower, and faster. One that outruns it, by `28 beatat` in
/// a song of 20 beats, is as long as the tempo makes it, and that is no
/// reason to say nothing. So all of the song comes later, which leaves every
/// gap as it was; and then it is over sooner, for a movie that counts the
/// beats or looks for the last sound no further than the song goes. (All of
/// it is never taken away: the tempo of a movie with no beats, 120 a minute,
/// may well be the song's.) The moves are uneven or long, so that a length
/// rounded to a second, or a bar, changes too.
///
/// A movie may not load with another song: the last part of a storyboard,
/// `film 16 beatat sub`, may come out below 0. One a hair from its own song
/// is tried then, and where that fails too there is no telling: yes, since a
/// wrong note is worse than none.
fn from_the_song(source: &str, opts: &Options, meta: &Meta, outruns: bool, over: f64) -> bool {
    use Other::{Cut, Moved};
    // Each with a nearer one, for a movie that does not load with it.
    let songs = if outruns {
        [[Moved(1.0, 2.5), Moved(1.0, 0.01)], [Cut(2.5), Cut(0.4)]]
    } else {
        [
            [Moved(1.1, 1.0), Moved(1.001, 0.0)],
            [Moved(0.9, 0.0), Moved(0.999, 0.0)],
        ]
    };
    let began = Instant::now();
    let changes_the_length = |song: &Other| {
        let mut opts = opts.clone();
        song.change(&mut opts, over);
        // A movie may wait in setup for a sound that does not come now.
        let left = TIME.checked_sub(began.elapsed())?;
        let setup = &mut opts.budget.setup;
        setup.max_steps = Some(setup.max_steps.map_or(STEPS, |n| n.min(STEPS)));
        setup.max_time = Some(setup.max_time.map_or(left, |t| t.min(left)));
        let m = Movie::load(source, &opts).ok()?;
        // As declared, not a whole number of frames: the same is the same.
        Some((m.meta().duration - meta.duration).abs() > 1e-6)
    };
    songs
        .iter()
        .any(|s| s.iter().find_map(changes_the_length).unwrap_or(true))
}

fn least(meta: &Meta) -> f64 {
    LEAST.max(LEAST_FRAMES / meta.fps)
}
