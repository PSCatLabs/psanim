//! Rendering many frames, on as many threads as the movie allows.
//!
//! An interpreter cannot cross threads, so each worker loads its own
//! [`Movie`] from the source and renders the frames it is handed. That is
//! sound because a pure movie's frames depend on nothing but their time:
//! any worker gives the same pixels for the same frame. A stateful or
//! persistent movie's frames depend on the ones before, so it renders on
//! one thread, in order.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

use crate::engine::{Meta, Mode, Movie, Options, Printed};
use crate::error::{Error, Phase};
use crate::sound::Sounds;

/// A frame handed to a sink: owned pixels.
pub struct Rendered {
    pub index: u64,
    /// Seconds.
    pub time: f64,
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA, rows top to bottom.
    pub premultiplied: Vec<u8>,
    /// Interpreter steps the frame took, when a step budget is set.
    pub steps: u64,
    /// What the program printed while rendering this frame (`==`, `print`),
    /// cut at 64 KB. What setup printed is not here: it is what the movie
    /// handed to [`render_frames_from`] holds.
    pub printed: Printed,
    /// The sounds the ticks run for this frame made (`sound`), taken from
    /// the movie as the frame is: those of a tick run only to catch up are
    /// marked [`catchup`](crate::Sound::catchup). Only a simulation or a
    /// persistent movie sounds, and either renders on one thread, in
    /// order, so each tick's sound is in exactly one frame's list.
    pub sounds: Sounds,
}

/// How many threads a render of `meta` on `requested` threads will use
/// (0 asks for one per core): one for a movie whose frames depend on each
/// other, never more than there are frames.
pub fn effective_threads(meta: &Meta, requested: usize, frames: usize) -> usize {
    if meta.mode != Mode::Pure {
        return 1;
    }
    let n = if requested == 0 {
        std::thread::available_parallelism().map_or(1, |n| n.get())
    } else {
        requested
    };
    n.clamp(1, frames.max(1))
}

/// Render the frames `indices` of the movie in `source` and hand each to
/// `sink`, in the order given, on up to `threads` threads (0 for one per
/// core). `sink` returning an error stops the render, as does the
/// interrupt flag in `options`.
///
/// Returns the movie's metadata.
pub fn render_frames<F>(
    source: &str,
    options: &Options,
    indices: &[u64],
    threads: usize,
    sink: F,
) -> Result<Meta, Error>
where
    F: FnMut(Rendered) -> Result<(), String>,
{
    // One movie here, on the calling thread: it reports load errors once,
    // and it is the only renderer when the movie cannot be parallel.
    // What setup printed is dropped (see `render_frames_from`); a caller
    // that wants it loads the movie itself.
    let first = Movie::load(source, options)?;
    render_frames_from(first, source, options, indices, threads, sink)
}

/// [`render_frames`] for a caller that has loaded the movie already (to
/// read its metadata and choose the frames): `first` is the movie from
/// `source` and `options`, and renders on the calling thread unless the
/// render is parallel, so it is not loaded twice. Collect what setup
/// printed from `first` (`take_printed`) before handing it over: anything
/// left in it is dropped, as each worker drops its own copy, so a frame's
/// `printed` is that frame's alone whatever the thread count.
pub fn render_frames_from<F>(
    mut first: Movie,
    source: &str,
    options: &Options,
    indices: &[u64],
    threads: usize,
    mut sink: F,
) -> Result<Meta, Error>
where
    F: FnMut(Rendered) -> Result<(), String>,
{
    let meta = first.meta().clone();
    let _ = first.take_printed();
    let threads = effective_threads(&meta, threads, indices.len());
    let sink_error = |msg: String| Error::new(Phase::Load, "output", msg);
    if threads <= 1 {
        for &index in indices {
            let frame = first.render_frame(index)?;
            let rendered = Rendered {
                index,
                time: frame.time,
                width: frame.width,
                height: frame.height,
                premultiplied: frame.premultiplied.to_vec(),
                steps: 0,
                printed: Printed::default(),
                sounds: Sounds::default(),
            };
            let steps = first.last_frame_steps();
            let printed = first.take_printed();
            let sounds = first.take_sounds();
            sink(Rendered {
                steps,
                printed,
                sounds,
                ..rendered
            })
            .map_err(sink_error)?;
        }
        return Ok(meta);
    }
    // The workers share `cellsteps`' generations, so a grid's history is
    // computed once, not on every thread's first frame (#94).
    let cells = first.cell_states();
    drop(first);

    // Workers pull positions from a shared counter and send frames back;
    // this thread puts them in order for the sink. `ahead` bounds how far
    // the workers may run past the frame the sink is waiting for, so a slow
    // frame cannot make the reorder buffer grow without limit.
    let next = Arc::new(AtomicUsize::new(0));
    let delivered = Arc::new(AtomicUsize::new(0));
    let stop = Arc::new(AtomicBool::new(false));
    let ahead = threads * 3;
    let (tx, rx) = mpsc::sync_channel::<(usize, Result<Rendered, Error>)>(threads);
    let result = std::thread::scope(|scope| {
        for _ in 0..threads {
            let (tx, next, delivered, stop, cells) = (
                tx.clone(),
                next.clone(),
                delivered.clone(),
                stop.clone(),
                cells.clone(),
            );
            scope.spawn(move || {
                let mut movie = match Movie::load(source, options) {
                    Ok(mut m) => {
                        m.share_cell_states(cells);
                        m
                    }
                    Err(e) => {
                        let _ = tx.send((usize::MAX, Err(e)));
                        return;
                    }
                };
                // Setup's output is the first movie's to report, not each worker's.
                let _ = movie.take_printed();
                loop {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let pos = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&index) = indices.get(pos) else {
                        return;
                    };
                    while pos > delivered.load(Ordering::Relaxed) + ahead {
                        if stop.load(Ordering::Relaxed) {
                            return;
                        }
                        std::thread::yield_now();
                        std::thread::sleep(std::time::Duration::from_micros(200));
                    }
                    let out = movie.render_frame(index).map(|f| Rendered {
                        index,
                        time: f.time,
                        width: f.width,
                        height: f.height,
                        premultiplied: f.premultiplied.to_vec(),
                        steps: 0,
                        printed: Printed::default(),
                        sounds: Sounds::default(),
                    });
                    let steps = movie.last_frame_steps();
                    let printed = movie.take_printed();
                    // Always empty: a pure movie cannot sound.
                    let sounds = movie.take_sounds();
                    if tx
                        .send((
                            pos,
                            out.map(|r| Rendered {
                                steps,
                                printed,
                                sounds,
                                ..r
                            }),
                        ))
                        .is_err()
                    {
                        return;
                    }
                }
            });
        }
        drop(tx);
        let mut waiting: BTreeMap<usize, Rendered> = BTreeMap::new();
        let mut want = 0usize;
        let mut outcome = Ok(());
        for (pos, frame) in rx {
            match frame {
                Err(e) => {
                    outcome = Err(e);
                    break;
                }
                Ok(f) => {
                    waiting.insert(pos, f);
                }
            }
            while let Some(f) = waiting.remove(&want) {
                if let Err(msg) = sink(f) {
                    outcome = Err(sink_error(msg));
                    break;
                }
                want += 1;
                delivered.store(want, Ordering::Relaxed);
            }
            if outcome.is_err() {
                break;
            }
        }
        // Stops the workers, and unblocks any that is waiting to send.
        stop.store(true, Ordering::Relaxed);
        outcome
    });
    result.map(|()| meta)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "<< /Size [48 32] /Duration 2 /FPS 12 >> animation
        /scene { 24 16 translate now 200 mul rotate 1 setgray -18 -3 36 6 rectfill } def";

    fn collect(threads: usize, indices: &[u64]) -> Vec<(u64, Vec<u8>)> {
        let mut out = Vec::new();
        render_frames(SRC, &Options::default(), indices, threads, |f| {
            out.push((f.index, f.premultiplied));
            Ok(())
        })
        .unwrap();
        out
    }

    #[test]
    fn parallel_render_matches_serial_and_keeps_order() {
        let all: Vec<u64> = (0..24).collect();
        let serial = collect(1, &all);
        let parallel = collect(4, &all);
        assert_eq!(serial.len(), 24);
        assert!(serial.iter().map(|f| f.0).eq(0..24));
        assert_eq!(serial, parallel);
        // An arbitrary selection, in the order asked for.
        let picked = collect(3, &[20, 2, 11, 2]);
        assert_eq!(
            picked.iter().map(|f| f.0).collect::<Vec<_>>(),
            [20, 2, 11, 2]
        );
        assert_eq!(picked[1].1, serial[2].1);
    }

    #[test]
    fn a_frame_error_stops_the_render_and_is_reported() {
        let src = "<< /Size [8 8] /Duration 2 /FPS 10 >> animation /scene { frame 7 eq { nosuchword } if } def";
        let all: Vec<u64> = (0..20).collect();
        for threads in [1, 4] {
            let mut got = Vec::new();
            let e = render_frames(src, &Options::default(), &all, threads, |f| {
                got.push(f.index);
                Ok(())
            })
            .unwrap_err();
            assert_eq!(
                e.phase,
                Phase::Frame {
                    index: 7,
                    time: 0.7
                }
            );
            assert!(got.iter().all(|k| *k < 7), "{got:?}");
        }
    }

    #[test]
    fn a_sink_error_stops_the_render() {
        let all: Vec<u64> = (0..24).collect();
        let mut n = 0;
        let e = render_frames(SRC, &Options::default(), &all, 4, |_| {
            n += 1;
            if n == 3 {
                Err("disk full".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(
            (e.kind.as_str(), e.message.as_str()),
            ("output", "disk full")
        );
        assert_eq!(n, 3);
    }

    #[test]
    fn stateful_movies_render_on_one_thread() {
        let src = "<< /Size [8 8] /Duration 1 /FPS 10 >> animation /x 0 def
                   /step { /x x 1 add def } def /scene { x 10 div setgray 0 0 8 8 rectfill } def";
        let movie = Movie::load(src, &Options::default()).unwrap();
        assert_eq!(effective_threads(movie.meta(), 8, 10), 1);
        let mut shades = Vec::new();
        render_frames(
            src,
            &Options::default(),
            &(0..10).collect::<Vec<_>>(),
            8,
            |f| {
                shades.push(f.premultiplied[0]);
                Ok(())
            },
        )
        .unwrap();
        assert!(shades.windows(2).all(|w| w[0] < w[1]), "{shades:?}");
    }
    #[test]
    fn each_frame_carries_the_sounds_its_ticks_made() {
        // A tick every 0.1 s, a sound every fifth: at 0, 0.5, 1.0, 1.5.
        let src = "<< /Size [8 8] /Duration 2 /FPS 10 >> animation /n 0 def
                   /step { n 5 mod 0 eq { /tick sound } if /n n 1 add def } def /scene { } def";
        let take = |indices: &[u64]| {
            let mut got = Vec::new();
            render_frames(src, &Options::default(), indices, 4, |f| {
                for s in f.sounds.list {
                    got.push((f.index, s.t, s.catchup));
                }
                Ok(())
            })
            .unwrap();
            got
        };
        // Tick k is first shown by frame k + 1, which carries its sound.
        let all = take(&(0..20).collect::<Vec<_>>());
        assert_eq!(
            all,
            [
                (1, 0.0, false),
                (6, 0.5, false),
                (11, 1.0, false),
                (16, 1.5, false)
            ]
        );
        // From frame 8: the ticks before frame 7's are run to catch up, so
        // 0.5 is marked; each later tick is in one frame, as in the whole run.
        let from = take(&(8..20).collect::<Vec<_>>());
        assert_eq!(
            from,
            [
                (8, 0.0, true),
                (8, 0.5, true),
                (11, 1.0, false),
                (16, 1.5, false)
            ]
        );
    }

    /// Cell updates `cellsteps` does rendering `indices` on `threads`,
    /// and the frames.
    fn cell_work(src: &str, indices: &[u64], threads: usize) -> (u64, Vec<Vec<u8>>) {
        let first = Movie::load(src, &Options::default()).unwrap();
        let states = first.cell_states();
        let before = states.work();
        let mut frames = Vec::new();
        render_frames_from(first, src, &Options::default(), indices, threads, |f| {
            frames.push(f.premultiplied);
            Ok(())
        })
        .unwrap();
        (states.work() - before, frames)
    }

    #[test]
    fn workers_share_cellsteps_generations() {
        // A 256 x 256 soup at generation 8k on frame k: a checkpoint every
        // 256 generations (2^24 cell updates, `ca::CHECKPOINT_WORK`).
        let src = "<< /Size [64 64] /Duration 20 /FPS 10 >> animation
            /g0 256 256 << /Seed 3 >> cellgrid def
            /pal << /Alive [1 1 1] /Ground [0 0 0] >> def
            /scene { 64 64 scale
              256 256 8 [256 0 0 -256 0 256] g0 256 /life frame 8 mul cellsteps pal 0 cellcolors
              false 3 colorimage } def";
        let interval = 1u64 << 24;
        // A sheet's frames, far apart: each worker's first is a cold seek.
        let picks: Vec<u64> = (0..12).map(|k| 199 - k * 3).rev().collect();
        let (serial, a) = cell_work(src, &picks, 1);
        let (parallel, b) = cell_work(src, &picks, 4);
        assert_eq!(a, b);
        assert_eq!(serial, 8 * 199 * 256 * 256);
        // Every worker counts into the states the first movie shares, so at
        // least the serial work shows. The other three start from the
        // checkpoints the first left, so each pays at most its own span
        // and an interval more; before #94 each paid for its first
        // frame's whole history (about 3.9x serial in all).
        assert!(
            parallel >= serial && parallel < 2 * serial,
            "{parallel} vs {serial} (interval {interval})"
        );
    }
}
