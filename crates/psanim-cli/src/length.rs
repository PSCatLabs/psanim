//! What `check` and `render` say when the film and its `--audio` differ in
//! length (#738). A note: a film may well use a part of a song, or go on
//! after it.

use std::time::Duration;

use psanim::{Meta, Movie, Options, Signals};

/// The least difference worth saying, in seconds (and in frames, below):
/// an encoder may pad a file by a few hundredths.
const LEAST: f64 = 0.1;
const LEAST_FRAMES: f64 = 1.5;
/// What loading the movie without its song may take.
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
    let least = LEAST.max(LEAST_FRAMES / meta.fps);
    let said = if over < stop - least {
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
    } else if whole && over > stop + least {
        if offset >= stop {
            format!("the song starts at {offset:.2} s, and the film ends at {stop:.2} s")
        } else {
            format!(
                "the film ends at {stop:.2} s and the song at {over:.2} s: `render` cuts the song's last {:.2} s, with a fade of 0.05 s. That is right for a part of a song",
                over - stop
            )
        }
    } else {
        return None;
    };
    (!from_the_song(source, opts, meta)).then_some(said)
}

/// Whether the movie takes its length from the song, as one that ends some
/// time after the last beat does: loaded without the signals, it has another
/// length, or does not load. It may wait for a sound in vain, so the load is
/// bounded.
fn from_the_song(source: &str, opts: &Options, meta: &Meta) -> bool {
    let mut opts = opts.clone();
    opts.signals = Signals::default();
    let setup = &mut opts.budget.setup;
    setup.max_steps = Some(setup.max_steps.map_or(STEPS, |n| n.min(STEPS)));
    setup.max_time = Some(setup.max_time.map_or(TIME, |t| t.min(TIME)));
    Movie::load(source, &opts).map_or(true, |m| m.meta().duration != meta.duration)
}
