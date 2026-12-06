//! What pkaudio reads of the audio contract (`docs/audio.md`) that
//! PostScript cannot: the live beat rule and the silence rule (#288).
//!
//! Both are pure functions of the recorded signals and the movie time, so
//! they are asked through [`crate::reads::Probe`] like any other read and
//! keep a live host's sleep working.
//!
//! **The live beat rule.** A live feed has onsets, not beats, and on a
//! piano rag every note is an onset. A beat is an onset (`audio.onset`)
//! whose level (`audio.level` at the onset's time) is at least a threshold
//! and that comes at least a gap after the last beat. Where the producer
//! gives beats itself (`audio.beat`, from an analyzed file) those are the
//! beats instead.
//!
//! An onset is decided once the level is known at its time: once a reading
//! at or after it has been recorded, and the movie's clock has reached that
//! reading. Until then it, and every onset after it, waits. A decision
//! uses only the readings either side of the onset's time, which a host
//! that records in time order never changes, so a beat once counted stays
//! counted, live as offline, from the feed's first level reading on: an
//! onset heard before any level has arrived passes the threshold for now,
//! and is judged again if a reading at or before its time then lands.
//! Two cases where readings go:
//!
//! - **Readings let go** (a feed longer than [`Signals::MAX_RECORDED`]
//!   readings): an onset older than the oldest reading kept is counted as
//!   passing the threshold. The candidates only grow, and the rule takes
//!   the earliest candidate a gap after the last beat, which picks as many
//!   beats as any choice could; so the count never goes down.
//! - **Onsets let go** (past [`Signals::MAX_EVENTS`]): each one is counted
//!   as a beat, which again can only add.
//!
//! A level that is not recorded (a host that sets it, or none at all)
//! says nothing about loudness: then every onset passes the threshold.

use std::sync::Mutex;

use crate::audio;
use crate::signals::{Interpolation, Signals, Track};

/// The live beat rule's two numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BeatRule {
    /// The least `audio.level` at an onset for it to be a beat.
    pub level: f64,
    /// The fewest seconds between two beats.
    pub gap: f64,
}

/// The beats up to a moment: how many, and the time of the last.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Beats {
    pub count: usize,
    pub last: Option<f64>,
}

/// Where a scan of the onsets stopped, to go on from there next time
/// instead of from the first onset.
#[derive(Clone, Copy, Debug)]
struct Scan {
    rule: BeatRule,
    /// The movie time it was made at: it holds for this time and later.
    at: f64,
    /// The first onset kept and how many were let go, and the oldest
    /// level reading: a change to any of them means a cut or a new track.
    first_onset: Option<f64>,
    dropped: usize,
    first_reading: Option<f64>,
    /// How many onsets were decided, and the time of the last of them.
    decided: usize,
    last_decided: f64,
    beats: Beats,
}

/// A remembered [`Scan`]. Copies of a [`Signals`] start without one, and
/// two sets of signals compare equal whatever they remember.
#[derive(Debug, Default)]
pub struct ScanMemo(Mutex<Option<Scan>>);

impl Clone for ScanMemo {
    fn clone(&self) -> Self {
        ScanMemo::default()
    }
}

impl PartialEq for ScanMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// The level track, if it is recorded (readings over time, not one value
/// a host sets).
fn recorded_level(s: &Signals) -> Option<&Track> {
    s.tracks
        .get(audio::LEVEL)
        .filter(|t| t.interpolation == Interpolation::Linear && !t.samples.is_empty())
}

/// The beats at movie time `g` under `rule`: `audio.beat` where the
/// producer gives it, else the live rule over `audio.onset`.
pub(crate) fn beats(s: &Signals, rule: BeatRule, g: f64) -> Beats {
    if s.events.contains_key(audio::BEAT) || s.dropped.contains_key(audio::BEAT) {
        let (last, count) = s.last_event_at(audio::BEAT, g);
        return Beats { count, last };
    }
    let empty = Vec::new();
    let onsets = s.events.get(audio::ONSET).unwrap_or(&empty);
    let dropped = s.dropped.get(audio::ONSET).map_or(0, |d| d.count);
    let level = recorded_level(s);
    let first_reading = level.map(|t| t.samples[0].0);
    // The newest reading the clock has reached: onsets up to it are decided.
    let known = level.and_then(|t| {
        let i = t.samples.partition_point(|r| r.0 <= g);
        i.checked_sub(1).map(|i| t.samples[i].0)
    });
    let first_onset = onsets.first().copied();
    let mut memo = s.scan_memo.0.lock().unwrap_or_else(|e| e.into_inner());
    // Go on from the remembered scan if nothing it decided has changed.
    let holds = memo.filter(|m| {
        m.rule == rule
            && m.first_onset == first_onset
            && m.dropped == dropped
            && m.first_reading == first_reading
            && m.decided <= onsets.len()
            && (m.decided == 0 || onsets.partition_point(|t| *t <= m.last_decided) == m.decided)
    });
    let resume = holds.filter(|m| m.at <= g);
    let (mut i, mut beats) = match resume {
        Some(m) => (m.decided, m.beats),
        None => (
            0,
            Beats {
                count: dropped,
                last: s.dropped.get(audio::ONSET).map(|d| d.last),
            },
        ),
    };
    while let Some(&t) = onsets.get(i) {
        if t > g {
            break;
        }
        let loud = match (level, first_reading, known) {
            (None, _, _) => true,
            (Some(_), Some(first), _) if t < first => true,
            (Some(track), _, Some(k)) if k >= t => track.at(t) >= rule.level,
            _ => break, // not decided yet, nor anything after it
        };
        if loud && beats.last.is_none_or(|b| t - b >= rule.gap) {
            beats.count += 1;
            beats.last = Some(t);
        }
        i += 1;
    }
    // An earlier time (a loop's new round, a blur sample before the
    // frame) does not replace a later scan that still holds.
    if holds.is_some_and(|m| m.at > g) {
        return beats;
    }
    *memo = Some(Scan {
        rule,
        at: g,
        first_onset,
        dropped,
        first_reading,
        decided: i,
        last_decided: if i == 0 {
            f64::NEG_INFINITY
        } else {
            onsets[i - 1]
        },
        beats,
    });
    beats
}

/// Whether the sound is quiet at movie time `g`: no `audio.level` reading
/// above `gate` in the last `hold` seconds (the level read at `g` included).
/// True with no level at all: nothing is heard.
pub(crate) fn quiet(s: &Signals, gate: f64, hold: f64, g: f64) -> bool {
    let Some(track) = s.tracks.get(audio::LEVEL) else {
        return true;
    };
    if track.at(g) > gate {
        return false;
    }
    let r = &track.samples;
    let to = r.partition_point(|x| x.0 <= g);
    let from = r.partition_point(|x| x.0 < g - hold.max(0.0)).min(to);
    r[from..to].iter().all(|x| x.1 <= gate)
}

/// A light that is 1 at an event and fades to 0 over `d` seconds:
/// `1 - since / d`, at least 0. None (no event yet) is 0.
pub(crate) fn pulse(since: Option<f64>, d: f64) -> f64 {
    match since {
        Some(s) if d > 0.0 => (1.0 - s / d).max(0.0),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULE: BeatRule = BeatRule {
        level: 0.3,
        gap: 0.28,
    };

    /// Kicks every 0.5 s, loud, with hats a quarter-beat after each.
    fn kicks_and_hats(s: &mut Signals, upto: f64) {
        let mut t = 0.0;
        while t < upto {
            s.push_event(audio::ONSET, t);
            s.push_event(audio::ONSET, t + 0.25);
            t += 0.5;
        }
    }

    #[test]
    fn the_gap_keeps_the_kicks_and_drops_the_hats() {
        let mut s = Signals::default();
        kicks_and_hats(&mut s, 4.0);
        // No level: only the gap decides.
        let b = beats(&s, RULE, 3.9);
        assert_eq!(b.count, 8);
        assert_eq!(b.last, Some(3.5));
        assert_eq!(beats(&s, RULE, 0.1).count, 1);
        assert_eq!(beats(&s, RULE, -1.0).count, 0);
    }

    #[test]
    fn a_quiet_onset_is_not_a_beat_and_waits_for_its_reading() {
        let mut s = Signals::default();
        for k in 0..=40 {
            let t = k as f64 * 0.1;
            // Loud until 2 s, quiet after.
            s.record(audio::LEVEL, t, if t < 2.0 { 0.8 } else { 0.1 });
        }
        s.push_event(audio::ONSET, 1.0);
        s.push_event(audio::ONSET, 3.0);
        assert_eq!(beats(&s, RULE, 4.0).count, 1);
        // An onset past the last reading is not decided: it waits.
        let mut live = Signals::default();
        live.record(audio::LEVEL, 0.0, 0.8);
        live.push_event(audio::ONSET, 0.5);
        assert_eq!(beats(&live, RULE, 0.6).count, 0);
        live.record(audio::LEVEL, 0.55, 0.8);
        assert_eq!(beats(&live, RULE, 0.6).count, 1);
    }

    #[test]
    fn analyzed_beats_win() {
        let mut s = Signals::default();
        kicks_and_hats(&mut s, 4.0);
        s.push_event(audio::BEAT, 1.0);
        s.push_event(audio::BEAT, 2.0);
        assert_eq!(beats(&s, RULE, 2.5).count, 2);
        assert_eq!(beats(&s, RULE, 2.5).last, Some(2.0));
    }

    #[test]
    fn the_remembered_scan_answers_as_a_fresh_one() {
        let mut s = Signals::default();
        kicks_and_hats(&mut s, 20.0);
        let mut times: Vec<f64> = (0..400).map(|k| k as f64 * 0.05).collect();
        // Forwards, backwards and repeated, against a set with no memory.
        times.extend((0..400).rev().map(|k| k as f64 * 0.05));
        for &g in &times {
            let fresh = s.clone();
            assert_eq!(beats(&s, RULE, g), beats(&fresh, RULE, g), "at {g}");
        }
        // A rule change is a new scan.
        let other = BeatRule {
            level: 0.3,
            gap: 0.2,
        };
        assert_eq!(beats(&s, other, 19.9).count, 80);
    }

    #[test]
    fn a_reading_recorded_again_is_judged_again() {
        let mut s = Signals::default();
        s.record(audio::LEVEL, 0.0, 0.8);
        s.record(audio::LEVEL, 1.0, 0.8);
        s.push_event(audio::ONSET, 1.0);
        assert_eq!(beats(&s, RULE, 1.0).count, 1);
        // The same moment recorded again, quiet: the onset is not a beat.
        s.record(audio::LEVEL, 1.0, 0.0);
        assert_eq!(beats(&s, RULE, 1.0).count, 0);
        let mut other = Signals::default();
        other.record(audio::LEVEL, 0.0, 0.8);
        other.record(audio::LEVEL, 1.0, 0.8);
        s.extend(other);
        assert_eq!(beats(&s, RULE, 1.0).count, 1);
    }

    #[test]
    fn quiet_means_nothing_above_the_gate_for_the_hold() {
        let mut s = Signals::default();
        assert!(quiet(&s, 0.1, 1.5, 0.0), "no feed is quiet");
        for k in 0..=50 {
            let t = k as f64 * 0.1;
            s.record(audio::LEVEL, t, if t < 2.0 { 0.6 } else { 0.0 });
        }
        assert!(!quiet(&s, 0.1, 1.5, 1.0));
        assert!(!quiet(&s, 0.1, 1.5, 3.0));
        assert!(quiet(&s, 0.1, 1.5, 3.6));
        // A negative hold is no hold, not a panic.
        assert!(quiet(&s, 0.1, -1.0, 3.6));
        assert_eq!(pulse(None, 0.2), 0.0);
        assert_eq!(pulse(Some(0.1), 0.2), 0.5);
        assert_eq!(pulse(Some(1.0), 0.2), 0.0);
    }
}
