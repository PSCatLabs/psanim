//! `psanim check --sync NAME`: does the picture change when the sound does?
//!
//! Around each event of a track, the frames are rendered small and each is
//! compared with the one before it. The nearest peak of that change is taken
//! as the picture's answer to the event, and its distance from the event is
//! the lead or lag. It is a measurement and not a verdict: a film may mean
//! to move before a beat (an entrance that settles on it) or not to answer
//! it at all, so what it reports says so.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use psanim::{Meta, Movie, Options, audio, raster};
use serde_json::json;

use crate::{Fail, events};

/// The most events looked at, spread over the range, without `--all`.
const MAX_EVENTS: usize = 64;
/// How far from an event its answer is looked for, in seconds, and never
/// more than half way to the next event.
const REACH: f64 = 0.5;
/// How long the look may take where the check has time limits: frames this
/// slow leave the later events out.
pub const BUDGET: Duration = Duration::from_secs(20);
/// How far off a change may be before it is reported, in seconds: two frames
/// at 30 a second.
const TOLERANCE: f64 = 1.0 / 15.0;

/// One event, and what the picture did around it.
struct Look {
    t: f64,
    /// The first frame that can show the event.
    frame: u64,
    /// Frames from there to the frame that changed most: 0 is on it, above
    /// 0 is late. `None` when no change near it stands out.
    offset: Option<i64>,
    /// How much that frame differs from the one before it.
    change: f64,
}

pub struct Report {
    name: String,
    fps: f64,
    /// Offsets up to this many frames either way are not reported.
    tolerance: u64,
    /// The events in the range, but for one on the movie's first frame, which
    /// has none before it to differ from.
    events: usize,
    looks: Vec<Look>,
    /// Events left out because the time was up.
    skipped: usize,
    /// The track's usual interval.
    interval: Option<f64>,
}

/// The tolerance in frames when none is asked for: at least one, since an
/// event between two frames is already up to a frame from both.
fn default_tolerance(fps: f64) -> u64 {
    ((TOLERANCE * fps + 1e-6).floor() as u64).max(1)
}

/// Look at the events of `track` in the frames `first..end` of a movie. It
/// loads a movie of its own, so the rest of the report does not depend on it.
/// It stops after `limit`, with the events it has got to.
#[allow(clippy::too_many_arguments)]
pub fn look(
    source: &str,
    opts: &Options,
    track: (String, Vec<f64>),
    (first, end): (u64, u64),
    matte: [u8; 3],
    tolerance: Option<u64>,
    all: bool,
    limit: Option<Duration>,
) -> Result<Report, Fail> {
    let mut movie = Movie::load(source, opts)?;
    let meta = movie.meta().clone();
    let (name, times) = track;
    // The range picks the events reported. What bounds each one's window is
    // the whole track and the whole movie, so a range changes no answer.
    let mut track: Vec<(f64, u64)> = times
        .iter()
        .filter_map(|t| Some((*t, events::frame_of(*t, &meta)?)))
        .collect();
    track.dedup_by_key(|e| e.1);
    let found: Vec<usize> = (0..track.len())
        .filter(|&i| (first.max(1)..end).contains(&track[i].1))
        .collect();
    let reach = (REACH * meta.fps).round().max(1.0) as u64;
    let picked: Vec<usize> = if all {
        found.clone()
    } else {
        psanim::sheet::spread(found.len() as u64, MAX_EVENTS)
            .into_iter()
            .map(|i| found[i as usize])
            .collect()
    };
    let frames: Vec<u64> = track.iter().map(|e| e.1).collect();
    let last = meta.frames.saturating_sub(1);
    let window = |i: usize| window(&frames, i, reach, (1, last));
    // A peak needs the change either side of it, and a change the frame
    // before: in order, since a movie with history cannot go back cheaply.
    let needed: BTreeSet<u64> = picked
        .iter()
        .flat_map(|&i| {
            let (lo, hi) = window(i);
            lo.saturating_sub(2)..=(hi + 1).min(last)
        })
        .collect();
    let deadline = limit.map(|l| Instant::now() + l);
    let (changes, done) = changes(&mut movie, &needed, matte, deadline)?;
    let looks: Vec<Look> = picked
        .iter()
        .filter(|&&i| done.is_none_or(|d| (window(i).1 + 1).min(last) <= d))
        .map(|&i| {
            let (t, frame) = track[i];
            let peak = nearest_peak(&changes, window(i), frame);
            Look {
                t,
                frame,
                offset: peak.map(|p| p.0 as i64 - frame as i64),
                change: peak.map_or(0.0, |p| p.1),
            }
        })
        .collect();
    Ok(Report {
        name,
        fps: meta.fps,
        tolerance: tolerance.unwrap_or_else(|| default_tolerance(meta.fps)),
        events: found.len(),
        skipped: picked.len() - looks.len(),
        looks,
        interval: psanim::signals::beat_length(&times),
    })
}

/// The frames, within `ends`, that event `i`'s answer may be on: up to half
/// way to the events beside it, and no further than `reach`. The frame half
/// way belongs to the earlier event alone, so one change answers one event.
fn window(events: &[u64], i: usize, reach: u64, ends: (u64, u64)) -> (u64, u64) {
    let f = events[i];
    let back = i.checked_sub(1).map_or(reach, |j| {
        ((f - events[j]).saturating_sub(1) / 2).min(reach)
    });
    let on = events
        .get(i + 1)
        .map_or(reach, |next| ((next - f) / 2).min(reach));
    (f.saturating_sub(back).max(ends.0), (f + on).min(ends.1))
}

/// How much each of `frames` differs from the frame before it, for those
/// whose frame before is among them too; and where the `deadline` cut it
/// short, the last frame measured.
#[allow(clippy::type_complexity)]
fn changes(
    movie: &mut Movie,
    frames: &BTreeSet<u64>,
    matte: [u8; 3],
    deadline: Option<Instant>,
) -> Result<(BTreeMap<u64, f64>, Option<u64>), Fail> {
    let mut out = BTreeMap::new();
    let (mut last, mut before, mut flat) = (None, Vec::new(), Vec::new());
    for &k in frames {
        if deadline.is_some_and(|d| Instant::now() >= d) {
            return Ok((out, Some(last.unwrap_or(0))));
        }
        let frame = movie.render_frame(k)?;
        raster::flatten_onto(frame.premultiplied, matte, &mut flat);
        if last.is_some_and(|l: u64| l + 1 == k) {
            out.insert(k, raster::difference(&before, &flat));
        }
        last = Some(k);
        std::mem::swap(&mut before, &mut flat);
    }
    Ok((out, None))
}

/// The frame in `lo..=hi` nearest to `at` where the change peaks, and the
/// change. A peak is no smaller than the changes beside it, and at least
/// half way up from the window's usual change to its largest; none where
/// the largest does not stand out (a steady move, a still).
fn nearest_peak(changes: &BTreeMap<u64, f64>, (lo, hi): (u64, u64), at: u64) -> Option<(u64, f64)> {
    if lo > hi {
        return None;
    }
    let near: Vec<(u64, f64)> = changes.range(lo..=hi).map(|(k, v)| (*k, *v)).collect();
    let mut sorted: Vec<f64> = near.iter().map(|c| c.1).collect();
    sorted.sort_by(f64::total_cmp);
    let (usual, most) = (*sorted.get(sorted.len() / 2)?, *sorted.last()?);
    // In a window of one or two frames the usual change is the largest one:
    // the least is what it stands out from.
    let usual = if sorted.len() < 3 { 0.0 } else { usual };
    if most < usual * 1.5 + 1e-4 {
        return None;
    }
    let beside = |k: Option<u64>| k.and_then(|k| changes.get(&k)).copied().unwrap_or(0.0);
    near.into_iter()
        .filter(|(k, v)| {
            *v >= usual + (most - usual) / 2.0
                && *v >= beside(k.checked_sub(1))
                && *v >= beside(Some(k + 1))
        })
        .min_by(|a, b| {
            (a.0.abs_diff(at))
                .cmp(&b.0.abs_diff(at))
                .then(b.1.total_cmp(&a.1))
        })
}

fn frames_text(n: u64) -> String {
    format!("{n} frame{}", if n == 1 { "" } else { "s" })
}

/// The offset most events share, one frame either way counted half: what a
/// film cut late has at most events, whatever else moves near the others
/// (their middle one is pulled aside by those). `None` when fewer than a
/// third are within a frame of any one offset.
fn typical(offsets: &[i64]) -> Option<i64> {
    let near = |o: i64, by: u64| offsets.iter().filter(|p| p.abs_diff(o) <= by).count();
    let best = offsets
        .iter()
        .copied()
        .max_by_key(|&o| (near(o, 0) + near(o, 1), std::cmp::Reverse(o.abs()), o))?;
    (near(best, 1) * 3 >= offsets.len()).then_some(best)
}

impl Report {
    /// The offsets of the events the picture answers.
    fn offsets(&self) -> Vec<i64> {
        self.looks.iter().filter_map(|l| l.offset).collect()
    }

    /// The offset most events share.
    fn typical(&self) -> Option<i64> {
        typical(&self.offsets())
    }

    fn off(&self, frames: i64) -> bool {
        frames.unsigned_abs() > self.tolerance
    }

    fn seconds(&self, frames: i64) -> f64 {
        frames as f64 / self.fps
    }

    /// `3 frames (0.10 s) late`.
    fn describe(&self, frames: i64) -> String {
        if frames == 0 {
            return "on it".into();
        }
        let n = frames.unsigned_abs();
        format!(
            "{} ({:.2} s) {}",
            frames_text(n),
            self.seconds(frames).abs(),
            if frames > 0 { "late" } else { "early" }
        )
    }

    /// Whether the events were found in the sound, not written by the author.
    fn analysed(&self) -> bool {
        self.name == audio::BEAT || self.name == audio::ONSET
    }

    /// Put what is off into the report's `warnings` and `notes`: at most one
    /// line of it. A film that is off as a rule is a warning. One that misses
    /// an event here and there is a warning on the author's own events, and a
    /// note on beats or onsets, which no film answers one and all.
    pub fn judge(&self, meta: &Meta, warnings: &mut Vec<String>, notes: &mut Vec<String>) {
        if self.events == 0 {
            notes.push(format!(
                "no {} events in the frames checked: nothing to compare the picture with",
                self.name
            ));
            return;
        }
        if self.skipped > 0 {
            notes.push(format!(
                "frames this slow left {} of the {} {} events unlooked at (the look takes about {} s): give a range with --from and --to, or `--all` for every one",
                self.skipped,
                self.skipped + self.looks.len(),
                self.name,
                BUDGET.as_secs()
            ));
        }
        let (name, answered) = (&self.name, self.offsets().len());
        let silent = self.looks.len() - answered;
        if silent > 0 {
            notes.push(format!(
                "no change of the picture stands out near {silent} of the {} {name} events looked at",
                self.looks.len()
            ));
        }
        let off: Vec<&Look> = self
            .looks
            .iter()
            .filter(|l| l.offset.is_some_and(|o| self.off(o)))
            .collect();
        let Some(first) = off.first() else { return };
        let typical = self.typical();
        let late = typical.filter(|t| self.off(*t));
        let (what, shown) = if let Some(t) = late {
            (
                format!(
                    "the picture may be {} against {name}: its nearest peak of change is typically {}",
                    if t > 0 { "late" } else { "early" },
                    self.describe(t),
                ),
                off.iter().find(|l| l.offset == Some(t)).unwrap_or(first),
            )
        } else {
            let list: Vec<String> = off
                .iter()
                .take(5)
                .map(|l| format!("{:.2} s: {}", l.t, self.describe(l.offset.unwrap_or(0))))
                .collect();
            (
                format!(
                    "the picture's nearest peak of change is more than {} from {} of the {answered} {name} events it changes near ({}{})",
                    frames_text(self.tolerance),
                    off.len(),
                    list.join(", "),
                    if off.len() > 5 { ", ..." } else { "" },
                ),
                first,
            )
        };
        let mut why = "Not a certain fault: a move that settles on an event changes most before it, and one that eases in from it changes most after".to_string();
        if self.analysed() {
            why.push_str("; and the events are found by analysis, which can be wrong");
        }
        if let (Some(t), Some(gap)) = (late, self.interval)
            && name == audio::BEAT
            && self.seconds(t).abs() > 0.35 * gap
        {
            why.push_str(" (this is near half a beat, so the beats found may be the off-beats)");
        }
        // From before the event and its peak to after both.
        let peak = shown.frame.saturating_add_signed(shown.offset.unwrap_or(0));
        let from = shown.frame.min(peak).saturating_sub(4);
        let to = (shown.frame + 8).max(peak + 4).min(meta.frames);
        let line = format!(
            "{what}. {why}. Look at `psanim sheet --from {:.3} --to {:.3} --count {}` with the same --audio or --signals: its strip marks the sound under the frames",
            meta.time_of(from),
            meta.time_of(to).min(meta.duration),
            (to - from).min(24),
        );
        if late.is_some() || !self.analysed() {
            warnings.push(line);
        } else {
            notes.push(line);
        }
    }

    pub fn to_json(&self) -> serde_json::Value {
        let ms = |v: f64| (v * 1e4).round() / 1e4;
        json!({
            "name": self.name,
            "tolerance_frames": self.tolerance,
            "events": self.events,
            "looked_at": self.looks.len(),
            "skipped": self.skipped,
            "typical_frames": self.typical(),
            "typical_seconds": self.typical().map(|o| ms(self.seconds(o))),
            "looks": self.looks.iter().map(|l| json!({
                "t": ms(l.t), "frame": l.frame, "offset_frames": l.offset,
                "offset_seconds": l.offset.map(|o| ms(self.seconds(o))),
                "change": (l.change * 1e5).round() / 1e5,
            })).collect::<Vec<_>>(),
        })
    }

    /// The lines of the plain report.
    pub fn lines(&self) -> Vec<String> {
        // Of this many at either end: drift shows in the last ones.
        const ENDS: usize = 12;
        let mut out = vec![format!(
            "sync with {}: {} of {} event{} looked at; where the picture changes most near each",
            self.name,
            self.looks.len(),
            self.events,
            if self.events == 1 { "" } else { "s" }
        )];
        let n = self.looks.len();
        let left_out = n.saturating_sub(2 * ENDS);
        for (i, l) in self.looks.iter().enumerate() {
            if left_out > 0 && i == ENDS {
                out.push(format!(
                    "... {left_out} more between these (--json has them all)"
                ));
            }
            if left_out > 0 && (ENDS..n - ENDS).contains(&i) {
                continue;
            }
            out.push(format!(
                "{:8.3}s  frame {:5}  {}",
                l.t,
                l.frame,
                l.offset
                    .map_or("no clear change".to_string(), |o| self.describe(o))
            ));
        }
        if let Some(t) = self.typical() {
            out.push(format!("typically {}", self.describe(t)));
        } else if !self.offsets().is_empty() {
            out.push("no usual distance: it differs from event to event".into());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(changes: &[f64], window: (u64, u64), at: u64) -> Option<u64> {
        let map = changes
            .iter()
            .enumerate()
            .map(|(k, v)| (k as u64, *v))
            .collect();
        nearest_peak(&map, window, at).map(|p| p.0)
    }

    #[test]
    fn the_nearest_peak_is_one_that_stands_out() {
        // One cut, three frames after the event.
        let mut cut = [0.0; 20];
        cut[13] = 0.3;
        assert_eq!(peak(&cut, (5, 15), 10), Some(13));
        // Outside the window it is another event's.
        assert_eq!(peak(&cut, (5, 12), 10), None);
        // A hit that dies away peaks where it starts.
        let hit = [0.0, 0.0, 0.0, 0.2, 0.1, 0.05, 0.02, 0.0, 0.0];
        assert_eq!(peak(&hit, (1, 7), 4), Some(3));
        // Ripples nearer the event are not the peak.
        let mut busy = [0.010, 0.012].repeat(10);
        busy[13] = 0.3;
        assert_eq!(peak(&busy, (5, 15), 10), Some(13));
        // A steady move, a still, and an empty window have none.
        assert_eq!(peak(&[0.02; 20], (5, 15), 10), None);
        assert_eq!(peak(&[0.0; 20], (5, 15), 10), None);
        assert_eq!(peak(&cut, (30, 40), 35), None);
        // Of two as near, the larger.
        let mut two = [0.0; 20];
        (two[8], two[12]) = (0.2, 0.3);
        assert_eq!(peak(&two, (5, 15), 10), Some(12));
        // A window of one frame.
        assert_eq!(peak(&cut, (13, 13), 13), Some(13));
    }

    #[test]
    fn a_change_half_way_between_two_events_is_one_events() {
        let w = |i| window(&[10, 20, 25, 26], i, 15, (1, 60));
        assert_eq!(
            [w(0), w(1), w(2), w(3)],
            [(1, 15), (16, 22), (23, 25), (26, 41)]
        );
        assert_eq!(window(&[10], 0, 15, (5, 20)), (5, 20));
        let mut one = [0.0; 40];
        one[15] = 0.3;
        assert_eq!(
            (peak(&one, w(0), 10), peak(&one, w(1), 20)),
            (Some(15), None)
        );
    }

    /// Codex's cases on #732: a range that leaves out the event a change
    /// answers, or the change itself, does not hand it to another event.
    #[test]
    fn a_range_changes_which_events_are_reported_and_no_answer() {
        let film = "<< /Size [64 48] /Duration 4 /FPS 30 >> animation
            /scene { now 1.099 gt { 1 } { 0 } ifelse setgray 0 0 64 48 rectfill } def";
        let opts = Options::default();
        let at = |times: &[f64], range| {
            let track = ("key".to_string(), times.to_vec());
            match look(film, &opts, track, range, [0; 3], None, false, None) {
                Ok(r) => r,
                Err(_) => panic!("the film loads"),
            }
        };
        let answers =
            |r: &Report| -> Vec<_> { r.looks.iter().map(|l| (l.frame, l.offset)).collect() };
        let cues = [1.0, 1.5];
        assert_eq!(answers(&at(&cues, (0, 120))), [(30, Some(3)), (45, None)]);
        assert_eq!(answers(&at(&cues, (31, 120))), [(45, None)]);
        assert_eq!(answers(&at(&cues, (30, 32))), [(30, Some(3))]);

        // The sheet a warning asks for shows the event and the change.
        let meta = Movie::load(film, &opts).unwrap().meta().clone();
        for (cue, range) in [
            (0.7, "--from 0.567 --to 1.233 --count 20"),
            (1.0, "--from 0.867 --to 1.267 --count 12"),
            (1.5, "--from 0.967 --to 1.767 --count 24"),
        ] {
            let mut warnings = Vec::new();
            at(&[cue], (0, 120)).judge(&meta, &mut warnings, &mut Vec::new());
            assert!(warnings[0].contains(range), "{cue}: {warnings:?}");
        }
    }

    #[test]
    fn a_look_out_of_time_says_what_it_left_out() {
        let film = "<< /Size [64 48] /Duration 4 /FPS 10 >> animation
            /scene { now floor cvi 2 mod setgray 0 0 64 48 rectfill } def";
        let opts = Options::default();
        let at = |limit| {
            let track = ("key".to_string(), vec![1.0, 2.0, 3.0]);
            match look(film, &opts, track, (0, 40), [0; 3], None, false, limit) {
                Ok(r) => r,
                Err(_) => panic!("the film loads"),
            }
        };
        let meta = Movie::load(film, &opts).unwrap().meta().clone();
        let judged = |r: &Report| {
            let (mut warnings, mut notes) = (Vec::new(), Vec::new());
            r.judge(&meta, &mut warnings, &mut notes);
            assert!(warnings.is_empty(), "{warnings:?}");
            notes
        };
        let all = at(None);
        assert_eq!((all.offsets(), all.skipped), (vec![0, 0, 0], 0));
        assert!(judged(&all).is_empty());
        let none = at(Some(Duration::ZERO));
        assert_eq!((none.looks.len(), none.skipped), (0, 3));
        assert!(judged(&none)[0].contains("left 3 of the 3 key events"));
    }

    #[test]
    fn the_typical_offset_is_the_one_most_events_share() {
        // Most are 3 late; the rest answer something else.
        assert_eq!(typical(&[3, 3, 3, 3, -7, -7, -1, -6]), Some(3));
        assert_eq!(typical(&[-3, -3, -3, -2, 2, 2, -1, 0]), Some(-3));
        assert_eq!(typical(&[0, 1, 0, 1, 1]), Some(1));
        assert_eq!(typical(&[4]), Some(4));
        assert_eq!(typical(&[]), None);
        assert_eq!(typical(&[-7, -4, -1, 2, 5, 8]), None);
    }

    /// #738: drift shows at the end, so a long list is cut in its middle.
    #[test]
    fn a_long_list_shows_both_ends() {
        let report = |n: u64| Report {
            name: "key".into(),
            fps: 10.0,
            tolerance: 1,
            events: n as usize,
            looks: (0..n)
                .map(|k| Look {
                    t: k as f64,
                    frame: 10 * k,
                    offset: None,
                    change: 0.0,
                })
                .collect(),
            skipped: 0,
            interval: None,
        };
        let frames = |n| -> Vec<String> {
            let lines = report(n).lines();
            lines[1..]
                .iter()
                .map(|l| l.split_whitespace().take(3).collect::<Vec<_>>().join(" "))
                .collect()
        };
        let all = frames(24);
        assert_eq!((all.len(), &*all[23]), (24, "23.000s frame 230"));
        let long = frames(40);
        assert_eq!(long.len(), 25);
        assert_eq!(long[0], "0.000s frame 0");
        assert_eq!(
            long[11..14],
            ["11.000s frame 110", "... 16 more", "28.000s frame 280"]
        );
        assert_eq!(long[24], "39.000s frame 390");
        assert_eq!(frames(25)[12], "... 1 more");
    }

    #[test]
    fn the_tolerance_is_a_fifteenth_of_a_second_and_at_least_a_frame() {
        let t: Vec<u64> = [10.0, 24.0, 25.0, 30.0, 60.0]
            .map(default_tolerance)
            .to_vec();
        assert_eq!(t, [1, 1, 1, 2, 4]);
    }
}
