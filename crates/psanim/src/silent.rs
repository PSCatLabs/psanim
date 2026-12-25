//! Event tracks a movie follows that have no events (#447): `/audio.beat
//! tempo` with `--audio` forgotten. Every word has an answer for a track
//! that is not there, so nothing fails and nothing moves; what the movie
//! asked is noted here for `psanim check` to say.
//!
//! Only the words that *follow* a track count. `sinceevent` and
//! `eventcount` look back, and a click that has not come is their ordinary
//! answer.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use crate::engine::{Meta, Movie, Options};
use crate::pace::{BeatOf, NEVER};
use crate::reads::Probe;
use crate::signals::Signals;

/// The most tracks noted: a program can make up names without end.
const MAX_TRACKS: usize = 64;

/// An event track with no events that the movie follows
/// ([`Movie::silent_tracks`](crate::Movie::silent_tracks)), and what became
/// of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SilentTrack {
    pub name: String,
    /// `countnow` or `kick` was read on it (`/name tempo`): both are 0
    /// throughout.
    pub beats: bool,
    /// `counts` was read on it with no tempo of the movie's own to fall
    /// back on (`90 tempo` before `/name tempo`), so it went by 120.
    pub counts: bool,
    /// The movie gave a tempo of its own for when the track has no beat.
    pub own_tempo: bool,
    /// `eventtime` was asked for one of its events, and said a million.
    pub asked: bool,
    /// The movie's length, a storyboard beat, a cut or a cue rests on that
    /// million.
    pub timeline: bool,
    /// A frame drawn so far used it as a time, in `after`, `during`,
    /// `before`, `enters`, `delayed`, `tween`, `ramp`, `reel`, `sincelast`
    /// or a component's `/At`: what waits for it never comes. A time word
    /// not in this list is not seen.
    pub waited: bool,
    /// The movie speaks to a live host (`steadyfor` at the top of its scene,
    /// `stepsettled`, `hitregion`): the track's events are the host's to
    /// send, though it has sent none when setup runs.
    pub hosted: bool,
}

/// A time from here on may rest on the million `eventtime` answers.
const LATE: f64 = 0.9 * NEVER;
/// What a replay answers instead: past every guard a million is past
/// (`1e5 gt`, `1e6 ge`).
const STAND_IN: f64 = 2_718_281.0;
/// The most tracks replayed for.
const MAX_REPLAYS: usize = 8;
/// The most moments a replay draws.
const MAX_MOMENTS: usize = 16;
/// The most late times that differ a replay keeps count of.
const MAX_USED: usize = 1 << 16;
/// How many interpreter steps a replay may take: this many times what the
/// movie took as it is, and some. One that takes more waits for the million
/// itself (`{ /name k eventtime 1000000 eq { exit } if ... } loop`).
const PACE: u64 = 4;
const SLACK: u64 = 1_000_000;
/// The most steps any replay may take, the one of the movie as it is too:
/// it draws fewer frames than the movie did, which one that keeps state may
/// not end on.
const MOST_STEPS: u64 = 1_000_000_000;

/// Late times, by their bits, and how often each came.
pub(crate) type Counts = BTreeMap<u64, u64>;

fn count(counts: &mut Counts, times: impl Iterator<Item = f64>) {
    for t in times.filter(|t| is_late(*t)) {
        *counts.entry(t.to_bits()).or_default() += 1;
    }
}

fn is_late(t: f64) -> bool {
    t.is_finite() && t >= LATE
}

/// What the movie asked of tracks with no events. Kept apart from the reads
/// a frame is judged unchanged by ([`crate::reads`]), which it does not
/// touch.
#[derive(Debug, Default)]
pub(crate) struct Silent {
    tracks: RefCell<BTreeMap<String, SilentTrack>>,
    /// The movie does something only a live host reads (`steadyfor`,
    /// `stepsettled`, `hitregion`): its events are the host's to send.
    hosted: Cell<bool>,
    /// The time of the frame being drawn.
    frame: Cell<f64>,
    /// The times of frames that used a late time, or whose steps did: the
    /// movie's own (`0 1e6 { } during`), or a missing event's. Spread over
    /// the frames drawn: of those seen, every `stride`-th is kept.
    moments: RefCell<Vec<f64>>,
    stride: Cell<usize>,
    seen: Cell<usize>,
    last: Cell<Option<f64>>,
    /// In a replay, the late times used.
    used: RefCell<Counts>,
}

impl Silent {
    /// `probe` is about to be asked of `signals`. `own_tempo`: for the tempo
    /// words, whether the movie gave a tempo itself.
    pub fn note(&self, probe: &Probe, signals: &Signals, own_tempo: bool) {
        let (Probe::Tempo(name, ..) | Probe::EventTime(name, 0..)) = probe else {
            return;
        };
        if signals.last_event(name, f64::MAX).1 > 0 {
            return;
        }
        let mut tracks = self.tracks.borrow_mut();
        if tracks.len() >= MAX_TRACKS && !tracks.contains_key(name) {
            return;
        }
        let track = tracks.entry(name.clone()).or_default();
        track.name.clone_from(name);
        match probe {
            Probe::Tempo(_, _, read) => {
                track.own_tempo |= own_tempo;
                match read {
                    BeatOf::Length => track.counts |= !own_tempo,
                    BeatOf::Count | BeatOf::Kick => track.beats = true,
                }
            }
            _ => track.asked = true,
        }
    }

    /// The frame at `time` is about to be drawn, with the steps up to it.
    pub fn note_frame(&self, time: f64) {
        self.frame.set(time);
    }

    /// The movie uses `times` as moments; `replay` when this is one.
    pub fn note_times(&self, times: &[f64], replay: bool) {
        if !times.iter().any(|t| is_late(*t)) {
            return;
        }
        if replay {
            let mut used = self.used.borrow_mut();
            if used.len() < MAX_USED {
                count(&mut used, times.iter().copied());
            }
            return;
        }
        let now = self.frame.get();
        if self.last.replace(Some(now)) == Some(now) {
            return;
        }
        let (seen, stride) = (self.seen.get(), self.stride.get().max(1));
        self.seen.set(seen + 1);
        if seen.is_multiple_of(stride) {
            let mut moments = self.moments.borrow_mut();
            if moments.len() == MAX_MOMENTS {
                let mut k = 0;
                moments.retain(|_| {
                    k += 1;
                    k % 2 == 1
                });
                self.stride.set(stride * 2);
            }
            moments.push(now);
        }
    }

    /// In a replay, the late times used so far.
    pub fn used(&self) -> Counts {
        self.used.borrow().clone()
    }

    /// The movie spoke to a live host.
    pub fn note_host(&self) {
        self.hosted.set(true);
    }

    /// The tracks, by name, but for what became of their times.
    fn tracks(&self) -> Vec<SilentTrack> {
        let hosted = self.hosted.get();
        let tracks = self.tracks.borrow();
        tracks
            .values()
            .map(|t| SilentTrack {
                hosted,
                ..t.clone()
            })
            .collect()
    }
}

/// The times a movie declares: its length, its storyboard's, its cuts and
/// its cues.
fn declared(meta: &Meta) -> Vec<f64> {
    let beats = meta.beats.iter().flat_map(|b| [b.start, b.end]);
    std::iter::once(meta.duration)
        .chain(beats)
        .chain(meta.cuts.iter().copied())
        .chain(meta.cues.iter().map(|c| c.t))
        .collect()
}

/// What a movie did in a replay: the late times it declares and used, and
/// the steps it took.
struct Replay {
    declared: Counts,
    used: Counts,
    steps: u64,
}

/// Load the movie again with `answer` for the events `track` does not have,
/// and draw it at `moments`. `None` when it fails or takes more than `steps`.
fn replay(
    (source, options): (&str, &Options),
    track: &str,
    answer: f64,
    moments: &[f64],
    steps: u64,
) -> Option<Replay> {
    let mut options = options.clone();
    options.signals.stand_in = Some((track.to_string(), answer));
    for limits in [&mut options.budget.setup, &mut options.budget.frame] {
        // Steps are counted only under a limit.
        limits.max_steps = Some(limits.max_steps.map_or(steps, |n| n.min(steps)));
    }
    let mut movie = Movie::load(source, &options).ok()?;
    let mut taken = movie.setup_steps();
    for t in moments {
        movie.render_at(*t).ok()?;
        taken = taken.saturating_add(movie.last_frame_steps());
        if taken > steps {
            return None;
        }
    }
    let used = movie.late_times();
    let mut lengths = Counts::new();
    count(&mut lengths, declared(movie.meta()).into_iter());
    (used.len() < MAX_USED).then_some(Replay {
        declared: lengths,
        used,
        steps: taken,
    })
}

/// Whether some late time in `was` is not in `is`, as often. One that is
/// new in `is` says nothing: a guard that looks for the million itself
/// (`1000000 eq`) lets another number through.
fn moved(was: &Counts, is: &Counts) -> bool {
    was.iter()
        .any(|(t, n)| is.get(t).is_none_or(|left| left < n))
}

/// The tracks `movie` follows that have no events. A late time may be the
/// movie's own, or rest on another track, so where there is one the movie
/// is replayed (`again`: its source and options): once as it is, and once
/// for each track it asked `eventtime` of, with another answer than a
/// million on that track alone. The late times that are gone rested on it.
/// A replay that fails, or is stopped, says nothing of its track.
pub(crate) fn look(
    movie: &Movie,
    silent: &Silent,
    again: Option<(&str, &Options)>,
) -> Vec<SilentTrack> {
    let mut tracks = silent.tracks();
    let mut moments = silent.moments.borrow().clone();
    if moments.is_empty() && !declared(movie.meta()).iter().any(|t| is_late(*t)) {
        return tracks;
    }
    moments.sort_by(f64::total_cmp);
    let mut asked = tracks.iter_mut().filter(|t| t.asked).peekable();
    let (Some(again), Some(first)) = (again, asked.peek()) else {
        return tracks;
    };
    let Some(was) = replay(again, &first.name, NEVER, &moments, MOST_STEPS) else {
        return tracks;
    };
    let steps = was.steps.saturating_mul(PACE).saturating_add(SLACK);
    let steps = steps.min(MOST_STEPS);
    for track in asked.take(MAX_REPLAYS) {
        if let Some(is) = replay(again, &track.name, STAND_IN, &moments, steps) {
            track.timeline = moved(&was.declared, &is.declared);
            track.waited = moved(&was.used, &is.used);
        }
    }
    tracks
}
