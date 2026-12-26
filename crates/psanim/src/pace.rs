//! The beat of an event track (#193): what `countnow`, `kick` and
//! `counts` answer once `/audio.beat tempo` has the tempo words follow a
//! track, and the time of an event by its number, `eventtime`.
//!
//! Events are numbered from 0 in time order, the ones a live track let go
//! ([`Signals::MAX_EVENTS`]) included, so event k is the one that makes
//! `eventcount` k + 1. All of it is a function of the track and the time
//! asked about, so the words go through [`crate::reads::Probe`] like any
//! other read and answer alike in any frame order.

use std::collections::BTreeMap;

use pscat::host::Value;

use crate::signals::Signals;

/// The time of an event that has not come, or never will: long after any
/// movie, as `sinceevent` says "a million" when there has been none.
pub(crate) const NEVER: f64 = 1.0e6;

/// How many beats a length is measured over ([`beat_length`]).
const SPAN: usize = 8;

/// The most lengths [`beat_length`] takes the median of; a longer track (a
/// live one) is sampled evenly.
const MOST: usize = 512;

/// How many gaps before and after a beat say how long a beat is there.
const NEAR: usize = 4;

/// A gap past this many of the beats near it is a silence, not a beat.
const GAP: f64 = 1.5;

/// Of eight gaps in a row, how many are beats for certain, and of fewer in
/// proportion: a silence is rare, so it is longer than these ([`length_of`]).
const BEATS: usize = 6;

/// The length of a beat of the track whose event times are `times`
/// (ascending), in seconds: the median, over the track, of the mean length
/// of eight beats in a row (of all of them, when there are fewer), a
/// silence among them left out. The mean over eight takes out the 10 ms
/// the times are found to; the median, of a track with two tempos, gives
/// the longer held. `60 / beat_length` is the tempo `psanim analyze`
/// prints, and `n counts` is `n` of these. `None` with fewer than two
/// events, or all at one time.
///
/// ```
/// use psanim::signals::beat_length;
/// assert_eq!(beat_length(&[1.0, 1.5, 2.0]), Some(0.5));
/// assert_eq!(beat_length(&[1.0]), None);
/// ```
pub fn beat_length(times: &[f64]) -> Option<f64> {
    let m = SPAN.min(times.len().saturating_sub(1));
    if m == 0 {
        return None;
    }
    let step = (times.len() - m).div_ceil(MOST);
    let mut spans: Vec<f64> = (0..times.len() - m)
        .step_by(step)
        .filter_map(|i| length_of(&times[i..=i + m]))
        .collect();
    median(&mut spans)
}

/// The median; the mean of the middle two of an even number.
fn median(v: &mut [f64]) -> Option<f64> {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    match n {
        0 => None,
        n if n % 2 == 1 => Some(v[n / 2]),
        n => Some(0.5 * (v[n / 2 - 1] + v[n / 2])),
    }
}

/// The length of a beat of a few in a row: the mean of the gaps between
/// `times`, a silence left out, which is a gap over [`GAP`] times as long
/// as the longest of the [`BEATS`] shortest. So up to two in eight are
/// silences, or skipped beats; long and short in turn, a rhythm written by
/// hand, are neither (#730). Fewer than four gaps do not show which they
/// are, and all count. `None` when there is no gap.
fn length_of(times: &[f64]) -> Option<f64> {
    let mut gaps = gaps(times);
    gaps.sort_by(f64::total_cmp);
    let n = gaps.len();
    let beats = if n < 4 {
        n
    } else {
        let sure = gaps[(n * BEATS).div_ceil(SPAN) - 1];
        gaps.partition_point(|d| *d <= GAP * sure)
    };
    (n > 0).then(|| gaps[..beats].iter().sum::<f64>() / beats as f64)
}

/// The length of a beat around event `i` of `times`: the mean of the gaps
/// within [`NEAR`] of it that are about their median, so neither a silence
/// among them nor, beside a change of tempo, the other tempo shows. `beat`
/// when there is no gap.
fn length_near(times: &[f64], i: usize, beat: f64) -> f64 {
    let mut gaps = gaps(&times[i.saturating_sub(NEAR)..(i + NEAR + 1).min(times.len())]);
    let Some(mid) = median(&mut gaps) else {
        return beat;
    };
    let alike = |d: &&f64| **d > mid / GAP && **d < mid * GAP;
    let (sum, n) = gaps
        .iter()
        .filter(alike)
        .fold((0.0, 0.0), |(s, n), d| (s + d, n + 1.0));
    if n > 0.0 { sum / n } else { mid }
}

/// The gaps between `times`; two events at one moment have none.
fn gaps(times: &[f64]) -> Vec<f64> {
    times
        .windows(2)
        .map(|w| w[1] - w[0])
        .filter(|d| *d > 0.0)
        .collect()
}

/// What the words read of a track's beat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum BeatOf {
    /// `countnow`.
    Count,
    /// `kick`.
    Kick,
    /// One `counts`.
    Length,
}

impl Signals {
    /// `eventtime`: the time of event `k` (from 0) of the track `name`. A
    /// million when there is no such event (yet); a million before 0 for a
    /// negative `k`, and for an event a live track let go, long past (the
    /// latest of those is still known).
    pub fn event_time(&self, name: &str, k: i64) -> f64 {
        if k < 0 {
            return -NEVER;
        }
        // Past what a 32-bit browser can index is past the end too.
        let Ok(k) = usize::try_from(k) else {
            return NEVER;
        };
        let dropped = self.data().dropped.get(name);
        let gone = dropped.map_or(0, |d| d.count);
        if k < gone {
            return match dropped {
                Some(d) if k + 1 == gone => d.last,
                _ => -NEVER,
            };
        }
        self.data()
            .events
            .get(name)
            .and_then(|times| times.get(k - gone))
            .copied()
            .unwrap_or_else(|| match &self.stand_in {
                Some((track, t)) if track == name => *t,
                _ => NEVER,
            })
    }

    /// What `read` says of the beat of the track `name` at time `g`, `beat`
    /// seconds long where the track itself does not say (fewer than two
    /// events).
    pub(crate) fn beat_of(&self, name: &str, beat: f64, g: f64, read: BeatOf) -> f64 {
        match read {
            BeatOf::Length => {
                let times = self.data().events.get(name).map_or(&[][..], Vec::as_slice);
                beat_length(times).unwrap_or(beat)
            }
            // With no beat nothing is counted and nothing kicks.
            _ => self
                .beat_at(name, beat, g, read)
                .map_or(0.0, |b| b.read(g, read)),
        }
    }

    /// The beat `g` is in, as `read` (the count or the kick) sees it; `None`
    /// on a track with no events.
    pub(crate) fn beat_at(&self, name: &str, beat: f64, g: f64, read: BeatOf) -> Option<Beat> {
        let times = self.data().events.get(name).filter(|t| !t.is_empty())?;
        let dropped = self.data().dropped.get(name).filter(|d| d.count > 0);
        // The event at or before g (its place among the kept, 1 the first;
        // 0 the latest let go) and the one after it.
        let at = times.partition_point(|e| *e <= g);
        let last = match at.checked_sub(1) {
            Some(i) => Some(times[i]),
            None => dropped.map(|d| d.last),
        };
        let near = length_near(times, at.saturating_sub(1), beat);
        let long = match (last, times.get(at)) {
            // Before the first, and after the last so far.
            (None, _) | (_, None) => near,
            // The kick does not stretch over a silence; the count does.
            (Some(e), Some(n)) if read == BeatOf::Kick && n - e > GAP * near => near,
            (Some(e), Some(n)) => n - e,
        };
        Some(Beat {
            count: last.map(|_| dropped.map_or(0, |d| d.count) + at - 1),
            from: last.unwrap_or(times[0]),
            long,
        })
    }
}

/// One beat of a track, as the count or the kick sees it: all they answer
/// until the next event lands follows from it and the time. So a host may
/// keep a picture that rests on them while it is the same
/// ([`crate::reads`]): on the beat itself the count is whole and the kick 1
/// however long the beat, so their answers there do not show that (#730).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Beat {
    /// The number of the event it starts on; `None` before the first.
    count: Option<usize>,
    /// When that event was; before the first, when the first will be.
    from: f64,
    /// How many seconds it is taken to last.
    long: f64,
}

impl Beat {
    /// The count or the kick at `g`, a time in this beat.
    fn read(self, g: f64, read: BeatOf) -> f64 {
        let part = (g - self.from) / self.long;
        match (read, self.count) {
            (BeatOf::Kick, None) => 0.0,
            (BeatOf::Kick, Some(_)) => {
                let left = 1.0 - part.clamp(0.0, 1.0);
                // Two squares, as the prelude has it: `powi` may differ
                // between platforms.
                let square = left * left;
                square * square
            }
            (_, None) => part,
            (_, Some(k)) => k as f64 + part.max(0.0),
        }
    }
}

/// What `tempo` was last given, in the movie and in each of its components,
/// where that is no tempo (#841). Kept for [`crate::Movie::setup_warnings`]:
/// `-5 tempo` and `0 tempo` draw, and have since 0.3.0.
#[derive(Debug, Default)]
pub(crate) struct Tempos(BTreeMap<String, Value>);

impl Tempos {
    /// The most components kept.
    const MOST: usize = 8;

    /// `tempo` was given `v` in the component `who` (`/part`), or in the
    /// movie (empty). A tempo, or a track's name, settles what came before:
    /// `0 tempo /audio.beat tempo` counts by the track.
    pub fn note(&mut self, who: String, v: &Value) {
        let fine = matches!(v, Value::Name(_))
            || v.as_f64().is_some_and(|bpm| bpm.is_finite() && bpm > 0.0);
        if fine {
            self.0.remove(&who);
        } else if self.0.len() < Self::MOST || self.0.contains_key(&who) {
            self.0.insert(who, v.clone());
        }
    }

    pub fn warnings(&self) -> impl Iterator<Item = String> + '_ {
        self.0.iter().map(|(who, v)| {
            let place = if who.is_empty() {
                String::new()
            } else {
                format!("in the component {who}, ")
            };
            let shown = crate::engine::short_repr(v);
            let what = match v.as_f64() {
                None => format!(
                    "{}. `counts`, `countnow` and `kick` fail where they are read",
                    no_tempo(v)
                ),
                Some(0.0) => format!(
                    "`tempo` was given {shown}, and a tempo is a number of beats a minute above 0: `countnow` stands still at 0, and `counts` fails"
                ),
                Some(_) => format!(
                    "`tempo` was given {shown}, and a tempo is a number of beats a minute above 0: `countnow` runs backward, and `counts` gives times below 0"
                ),
            };
            format!("{place}{what}")
        })
    }
}

/// Why `v` is no operand for `tempo`.
pub(crate) fn no_tempo(v: &Value) -> String {
    format!(
        "`tempo` was given {}, which is neither beats a minute (`120 tempo`) nor an event track's name (`/audio.beat tempo`)",
        crate::engine::short_repr(v)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(times: &[f64]) -> Signals {
        let mut s = Signals::default();
        s.events.insert("b".into(), times.to_vec());
        s
    }

    fn at(s: &Signals, g: f64) -> (f64, f64) {
        (
            s.beat_of("b", 0.5, g, BeatOf::Count),
            s.beat_of("b", 0.5, g, BeatOf::Kick),
        )
    }

    #[test]
    fn the_count_is_k_at_event_k_and_runs_on_past_both_ends() {
        // Three beats at 0.5 s, then four at 0.25.
        let s = track(&[1.0, 1.5, 2.0, 2.5, 2.75, 3.0, 3.25, 3.5]);
        for (k, t) in s.events["b"].iter().enumerate() {
            assert_eq!(at(&s, *t), (k as f64, 1.0), "at beat {k}");
        }
        assert_eq!(at(&s, 1.25), (0.5, 0.0625));
        assert_eq!(at(&s, 2.625), (3.5, 0.0625));
        // Before the first beat: the count runs up to 0 at the tempo there,
        // and nothing kicks.
        assert_eq!(at(&s, 0.0), (-2.0, 0.0));
        // After the last: on at the tempo there; its kick falls over one
        // beat of it, and no other comes.
        assert_eq!(at(&s, 3.625), (7.5, 0.0625));
        assert_eq!(at(&s, 3.75), (8.0, 0.0));
        assert_eq!(at(&s, 5.0), (13.0, 0.0));
    }

    #[test]
    fn a_silence_is_one_count_long_and_its_kick_falls_in_one_beat() {
        let s = track(&[0.0, 0.5, 1.0, 1.5, 7.5, 8.0, 8.5, 9.0]);
        assert_eq!(at(&s, 1.75), (3.0 + 0.25 / 6.0, 0.0625));
        assert_eq!(at(&s, 4.5), (3.5, 0.0));
        assert_eq!(at(&s, 7.5), (4.0, 1.0));
        assert_eq!(beat_length(&s.events["b"][..4]), Some(0.5));
    }

    #[test]
    fn no_beats_and_one_beat() {
        for s in [Signals::default(), track(&[])] {
            assert_eq!(at(&s, 3.0), (0.0, 0.0));
            assert_eq!(s.beat_of("b", 0.5, 3.0, BeatOf::Length), 0.5);
            assert_eq!(s.event_time("b", 0), 1e6);
        }
        // One beat: the length is the one given.
        let s = track(&[2.0]);
        assert_eq!(at(&s, 1.0), (-2.0, 0.0));
        assert_eq!(at(&s, 2.0), (0.0, 1.0));
        assert_eq!(at(&s, 2.25), (0.5, 0.0625));
        assert_eq!(at(&s, 4.0), (4.0, 0.0));
        assert_eq!(s.beat_of("b", 0.5, 3.0, BeatOf::Length), 0.5);
        // Two at one time: no length to be had from them.
        let s = track(&[2.0, 2.0]);
        assert_eq!(at(&s, 2.0), (1.0, 1.0));
        assert_eq!(s.beat_of("b", 0.5, 3.0, BeatOf::Length), 0.5);
    }

    #[test]
    fn a_length_is_the_median_of_eight_beats_means() {
        // 140 a minute found to 10 ms, a silence among them.
        let mut t: Vec<f64> = (0..40)
            .map(|k| (k as f64 * 0.4286 * 100.0).round() / 100.0)
            .collect();
        t.extend((0..40).map(|k| 30.0 + (k as f64 * 0.4286 * 100.0).round() / 100.0));
        let d = beat_length(&t).unwrap();
        assert!((d - 0.4286).abs() < 0.001, "{d}");
        // A long live track is sampled, not sorted whole.
        let t: Vec<f64> = (0..100_000).map(|k| k as f64 * 0.5).collect();
        assert_eq!(beat_length(&t), Some(0.5));
        // A silence does not count, in a short track either.
        assert_eq!(beat_length(&[1.0, 1.5, 2.0, 9.0, 9.5]), Some(0.5));
        let t: Vec<f64> = (0..20)
            .map(|k| f64::from(k) * 0.5 + if k < 10 { 0.0 } else { 10.0 })
            .collect();
        assert_eq!(beat_length(&t), Some(0.5));
    }

    /// A rhythm written by hand (#730): n counts last as long as n of its
    /// events, and a rare long gap is still a silence.
    #[test]
    fn a_length_of_uneven_events_is_their_mean() {
        let track = |gaps: &[f64], n: usize| -> Vec<f64> {
            let mut t = vec![0.25];
            for k in 0..n {
                t.push(t[k] + gaps[k % gaps.len()]);
            }
            t
        };
        for gaps in [[0.7, 0.3], [0.8, 0.2], [0.9, 0.1], [2.0 / 3.0, 1.0 / 3.0]] {
            for n in [2, 4, 6, 8, 40] {
                let d = beat_length(&track(&gaps, n)).unwrap();
                assert!((d - 0.5).abs() < 1e-9, "{gaps:?} {n}: {d}");
            }
            // With one more long gap than short, a little over.
            for n in [3, 5, 7] {
                let d = beat_length(&track(&gaps, n)).unwrap();
                let mean = (gaps[0] * (n / 2 + 1) as f64 + gaps[1] * (n / 2) as f64) / n as f64;
                assert!((d - mean).abs() < 1e-9, "{gaps:?} {n}: {d}");
            }
        }
        let mut t = track(&[0.7, 0.3], 20);
        t.extend(track(&[0.7, 0.3], 20).iter().map(|e| e + 30.0));
        let d = beat_length(&t).unwrap();
        assert!((d - 0.5).abs() < 0.03, "{d}");
        // One long gap in four is a skipped beat, not a longer one.
        let d = beat_length(&track(&[0.4, 0.2, 0.2, 0.2], 40)).unwrap();
        assert!((d - 0.2).abs() < 1e-9, "{d}");
    }

    /// A host may hand in a record of events let go that holds none.
    #[test]
    fn nothing_let_go_is_no_beat_before_the_first() {
        let mut s = Signals::default();
        s.push_event("b", 1.0);
        s.push_event("b", 1.5);
        s.dropped.insert("b".into(), Default::default());
        assert_eq!(s.beat_of("b", 0.5, 0.5, BeatOf::Count), -1.0);
        assert_eq!(s.beat_of("b", 0.5, 0.5, BeatOf::Kick), 0.0);
    }

    #[test]
    fn an_events_number_counts_the_ones_let_go() {
        let mut s = Signals::default();
        let n = Signals::MAX_EVENTS + Signals::MAX_EVENTS / 16 + 1;
        for k in 0..n {
            s.push_event("b", k as f64 * 0.5);
        }
        let gone = s.dropped["b"].count;
        assert!(gone > 0);
        // Known from the latest let go on, by the number they always had.
        for k in [gone - 1, gone, n - 1] {
            assert_eq!(s.event_time("b", k as i64), k as f64 * 0.5);
        }
        assert_eq!(s.event_time("b", gone as i64 - 2), -1e6);
        assert_eq!(s.event_time("b", 0), -1e6);
        assert_eq!(s.event_time("b", -1), -1e6);
        assert_eq!(s.event_time("b", n as i64), 1e6);
        // The next to come is the count so far; it lands.
        s.push_event("b", n as f64 * 0.5 + 0.1);
        assert_eq!(s.event_time("b", n as i64), n as f64 * 0.5 + 0.1);
        // The count agrees with eventcount across the cut.
        for k in [gone - 1, gone, gone + 7] {
            let g = k as f64 * 0.5;
            assert_eq!(s.last_event("b", g).1, k + 1);
            assert_eq!(at(&s, g), (k as f64, 1.0));
            assert_eq!(at(&s, g + 0.25), (k as f64 + 0.5, 0.0625));
        }
    }
}
