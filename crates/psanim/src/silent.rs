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
    /// Such a million was then used as a time in the movie's scene, by
    /// `after`, `during`, `before`, `enters`, `delayed`, `tween`, `ramp` or
    /// a component's `/At`: the movie did not look for it. A time word not
    /// in this list is not seen.
    pub waited: bool,
    /// The movie itself speaks to a live host (`steadyfor`, `stepsettled`,
    /// `hitregion`; a component's do not count): the track's events are the
    /// host's to send, though it has sent none when setup runs.
    pub hosted: bool,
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

    /// `a` and `b` bound a stretch of time the movie uses: near a million,
    /// one is the time of an event that is not there, give or take what was
    /// added to it.
    pub fn note_window(&self, a: f64, b: f64) {
        let never = |t: f64| (t - NEVER).abs() < NEVER / 10.0;
        if never(a) || never(b) {
            for track in self.tracks.borrow_mut().values_mut() {
                track.waited |= track.asked;
            }
        }
    }

    /// The movie itself, not a component it places, spoke to a live host.
    pub fn note_host(&self) {
        self.hosted.set(true);
    }

    /// The tracks, by name.
    pub fn tracks(&self) -> Vec<SilentTrack> {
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
