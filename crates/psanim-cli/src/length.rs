//! What `check` and `render` say when the film and its `--audio` differ in
//! length (#738). A note: a film may well use a part of a song, or go on
//! after it.

use std::time::{Duration, Instant};

use psanim::{Meta, Movie, Options, audio};

/// The least difference worth saying, in seconds (and in frames, below):
/// an encoder may pad a file by a few hundredths.
const LEAST: f64 = 0.1;
const LEAST_FRAMES: f64 = 1.5;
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

/// When the song has gone silent for good, on the film's clock: its level is
/// 0 from there on. Never, for a level that ends above 0 or is not there.
fn silent_from(opts: &Options) -> f64 {
    let level = opts.signals.tracks.get(audio::LEVEL);
    let samples = level.map_or(&[][..], |t| &t.samples);
    let sounds = samples.iter().rposition(|(_, v)| *v > 0.0);
    let after = sounds.map_or(0, |i| i + 1);
    samples.get(after).map_or(f64::INFINITY, |(t, _)| *t)
}

/// Whether the movie works its length out from the song: with a song of other
/// times it has another length. One that ends before the song may be cut on
/// any beat, so the song is played slower. One that outruns it must follow
/// the song's end, as four seconds after the last beat does and `28 beatat`
/// in a song of 20 beats does not: only the last event of each track is
/// moved. (Moved, not taken away: a movie's fallback for a missing beat, 120
/// a minute, may well be the song's own tempo.)
///
/// A movie may not load with the other song: the last part of a storyboard,
/// `film 16 beatat sub`, may come out below 0. That says nothing about the
/// length, so a second song is tried, and where that fails too the answer is
/// yes: no note rather than a wrong one.
fn from_the_song(source: &str, opts: &Options, meta: &Meta, outruns: bool, over: f64) -> bool {
    let began = Instant::now();
    // The tempo is the beats' median, which one beat may move a little.
    let (moves, same) = if outruns {
        ([1.0, 0.4], least(meta))
    } else {
        ([1.1, 0.9], 1e-6)
    };
    moves
        .into_iter()
        .find_map(|by| {
            let mut opts = opts.clone();
            if outruns {
                stretch(&mut opts, 1.0 + by / over.max(1.0), |times| {
                    times.last_mut().into_iter().for_each(|t| *t += by);
                });
            } else {
                stretch(&mut opts, by, |times| {
                    times.iter_mut().for_each(|t| *t *= by);
                });
            }
            // A movie may wait in setup for a sound that does not come now.
            let left = TIME.checked_sub(began.elapsed())?;
            let setup = &mut opts.budget.setup;
            setup.max_steps = Some(setup.max_steps.map_or(STEPS, |n| n.min(STEPS)));
            setup.max_time = Some(setup.max_time.map_or(left, |t| t.min(left)));
            Movie::load(source, &opts).ok()
        })
        .is_none_or(|m| (m.meta().duration - meta.duration).abs() > same)
}

/// The song's levels at `by` times their times, and its events as `events`
/// moves them.
fn stretch(opts: &mut Options, by: f64, events: impl Fn(&mut [f64])) {
    let of_song = |name: &str| name.starts_with("audio.");
    let signals = &mut opts.signals;
    for (_, track) in signals.tracks.iter_mut().filter(|(name, _)| of_song(name)) {
        track.samples.iter_mut().for_each(|(t, _)| *t *= by);
    }
    for (_, times) in signals.events.iter_mut().filter(|(name, _)| of_song(name)) {
        events(times);
    }
}

fn least(meta: &Meta) -> f64 {
    LEAST.max(LEAST_FRAMES / meta.fps)
}
