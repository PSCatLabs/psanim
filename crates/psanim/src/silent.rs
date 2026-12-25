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

use crate::engine::{Meta, Mode, Movie, Options};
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
/// What a second look answers instead: past every guard a million is past
/// (`1e5 gt`, `1e6 ge`), and no number a movie has of its own.
const STAND_IN: f64 = 2_718_281.0;
/// How far from it a time that rests on it may be.
const NEAR: f64 = 1e5;
/// The most moments, and the most tracks, a second look is taken at.
const MAX_LOOKS: usize = 8;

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
    /// The late times the movie used, and the moment of the movie's clock
    /// it first used each: its own (`0 1e6 { } during`), or a missing
    /// event's.
    late: RefCell<Vec<(f64, f64)>>,
    /// On a second look: the movie used the stand-in as a time.
    pub rests: Cell<bool>,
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

    /// The movie uses `times` as moments, at `now` on its own clock.
    pub fn note_times(&self, times: &[f64], now: f64) {
        for &t in times.iter().filter(|t| is_late(**t)) {
            let mut late = self.late.borrow_mut();
            if late.len() < MAX_LOOKS && !late.iter().any(|(x, _)| *x == t) {
                late.push((t, now));
            }
        }
    }

    /// On a second look: whether one of `times` rests on the stand-in `t`.
    pub fn note_stand_in(&self, times: &[f64], t: f64) {
        if times.iter().any(|x| (x - t).abs() < NEAR) {
            self.rests.set(true);
        }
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

/// The tracks `movie` follows that have no events. A late time may be the
/// movie's own, and the track may be another's, so where there is one the
/// movie is loaded again (`source`, `options`) for each track it asked
/// `eventtime` of, with another answer than a million on that track alone:
/// the times that move rest on it.
pub(crate) fn look(
    movie: &Movie,
    silent: &Silent,
    again: Option<(&str, &Options)>,
) -> Vec<SilentTrack> {
    let mut tracks = silent.tracks();
    let times = declared(movie.meta());
    let on_timeline = times.iter().any(|t| is_late(*t));
    let mut moments: Vec<f64> = silent.late.borrow().iter().map(|(_, now)| *now).collect();
    moments.sort_by(f64::total_cmp);
    moments.dedup();
    let Some((source, options)) = again.filter(|_| on_timeline || !moments.is_empty()) else {
        return tracks;
    };
    for track in tracks.iter_mut().filter(|t| t.asked).take(MAX_LOOKS) {
        let mut options = options.clone();
        options.signals.stand_in = Some((track.name.clone(), STAND_IN));
        // A movie that fails with another time in it rests on it too.
        let Ok(mut other) = Movie::load(source, &options) else {
            track.timeline = on_timeline;
            track.waited = !on_timeline;
            continue;
        };
        track.timeline = on_timeline && declared(other.meta()) != times;
        // A simulation's tick at a moment shows in the frame after it.
        let tick = match other.meta().mode {
            Mode::Pure => 0.0,
            _ => 1.0 / other.meta().tick_rate,
        };
        let drawn = moments.iter().all(|t| other.render_at(t + tick).is_ok());
        track.waited = !moments.is_empty() && (!drawn || other.rests_on_stand_in());
    }
    tracks
}
