//! What `check` and `render` say when the film and its `--audio` differ in
//! length (#738). A note: a film may well use a part of a song, or go on
//! after it.

use std::time::Duration;

use psanim::{Meta, Movie, Options};

/// The least difference worth saying, in seconds (and in frames, below):
/// an encoder may pad a file by a few hundredths.
const LEAST: f64 = 0.1;
const LEAST_FRAMES: f64 = 1.5;
/// What loading the movie with another song may take.
const STEPS: u64 = 200_000_000;
const TIME: Duration = Duration::from_secs(10);

/// The note on a song of `seconds` whose first sample plays at `offset`,
/// under the frames `first..end` of the movie (`source` and `opts`, which
/// loaded as `meta`). None where they end together, where a range (`--to`)
/// is what cuts the song, and where the song gave the movie its length.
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
        format!(
            "none of the song plays under these frames: it starts at {offset:.2} s, and they end at {stop:.2} s"
        )
    } else if whole && over > stop + least {
        format!(
            "the film ends at {stop:.2} s and the song at {over:.2} s: `render` cuts the song's last {:.2} s, with a fade of 0.05 s. That is right for a part of a song",
            over - stop
        )
    } else {
        return None;
    };
    (!from_the_song(source, opts, meta, outruns)).then_some(said)
}

/// Whether the movie works its length out from the song: with a song of other
/// times it has another length, or does not load. One that ends before the
/// song may be cut on any beat, so they are all moved. One that outruns it
/// must follow the song's end, as four seconds after the last beat does and
/// `28 beatat` in a song of 20 beats does not: only the last event of each
/// track is moved. (Moved, not taken away: a movie's fallback for a missing
/// beat, 120 a minute, may well be the song's own tempo.) The levels go.
fn from_the_song(source: &str, opts: &Options, meta: &Meta, outruns: bool) -> bool {
    let of_song = |name: &str| name.starts_with("audio.");
    let mut opts = opts.clone();
    let signals = &mut opts.signals;
    signals.tracks.retain(|name, _| !of_song(name));
    for (_, times) in signals.events.iter_mut().filter(|(name, _)| of_song(name)) {
        if outruns {
            times.last_mut().into_iter().for_each(|t| *t += 1.0);
        } else {
            times.iter_mut().for_each(|t| *t *= 1.1);
        }
    }
    // A movie may wait in setup for a sound that does not come now.
    let setup = &mut opts.budget.setup;
    setup.max_steps = Some(setup.max_steps.map_or(STEPS, |n| n.min(STEPS)));
    setup.max_time = Some(setup.max_time.map_or(TIME, |t| t.min(TIME)));
    // The tempo is the beats' median, which one beat may move a little.
    Movie::load(source, &opts).map_or(true, |m| {
        (m.meta().duration - meta.duration).abs() > least(meta)
    })
}

fn least(meta: &Meta) -> f64 {
    LEAST.max(LEAST_FRAMES / meta.fps)
}
