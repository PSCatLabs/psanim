//! What `check` and `render` say when the film and its `--audio` differ in
//! length (#738). A note: a film may well use a part of a song, or go on
//! after it.

use std::time::{Duration, Instant};

use psanim::signals::Track;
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

/// Whether the movie works its length out from the song: with a song of other
/// times it has another length. One that ends before the song may be cut on
/// any beat, so the song is played slower, and faster (a length may be
/// rounded). One that outruns it must follow the song's end, as four seconds
/// after the last beat does and `28 beatat` in a song of 20 beats does not:
/// only the last event of each track is moved. Its levels end later, and
/// earlier, since a movie may look for the last sound no further than the
/// song goes. (Moved, not taken away: a movie's fallback for a missing beat,
/// 120 a minute, may well be the song's own tempo.)
///
/// A movie may not load with the other song: the last part of a storyboard,
/// `film 16 beatat sub`, may come out below 0. That says nothing about the
/// length. Where neither song loads, one nearer the film's own is tried, and
/// where that fails too the answer is yes: no note rather than a wrong one.
fn from_the_song(source: &str, opts: &Options, meta: &Meta, outruns: bool, over: f64) -> bool {
    let began = Instant::now();
    // The levels' times by a factor, the events' too or the last one later.
    let end = |by: f64| 1.0 + by / over.max(4.0);
    let (songs, near, same) = if outruns {
        // The tempo is the beats' median, which one beat may move a little.
        let songs = [(end(1.0), 1.0), (end(-1.0), 0.0)];
        (songs, (end(0.4), 0.4), least(meta))
    } else {
        ([(1.1, 1.1), (0.9, 0.9)], (1.01, 1.01), 1e-6)
    };
    let another_length = |(levels, events): (f64, f64)| {
        let mut opts = opts.clone();
        let of_song = |name: &str| name.starts_with("audio.");
        let signals = &mut opts.signals;
        for (_, track) in signals.tracks.iter_mut().filter(|(n, _)| of_song(n)) {
            track.samples.iter_mut().for_each(|(t, _)| *t *= levels);
        }
        for (_, times) in signals.events.iter_mut().filter(|(n, _)| of_song(n)) {
            if outruns {
                times.last_mut().into_iter().for_each(|t| *t += events);
            } else {
                times.iter_mut().for_each(|t| *t *= events);
            }
        }
        // A movie may wait in setup for a sound that does not come now.
        let left = TIME.checked_sub(began.elapsed())?;
        let setup = &mut opts.budget.setup;
        setup.max_steps = Some(setup.max_steps.map_or(STEPS, |n| n.min(STEPS)));
        setup.max_time = Some(setup.max_time.map_or(left, |t| t.min(left)));
        let m = Movie::load(source, &opts).ok()?;
        Some((m.meta().duration - meta.duration).abs() > same)
    };
    // Any song that changes the length settles it.
    let mut own = false;
    for song in songs {
        match another_length(song) {
            Some(true) => return true,
            Some(false) => own = true,
            None => {}
        }
    }
    !own && another_length(near).unwrap_or(true)
}

fn least(meta: &Meta) -> f64 {
    LEAST.max(LEAST_FRAMES / meta.fps)
}
