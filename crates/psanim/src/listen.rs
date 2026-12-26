//! What pkaudio reads of the audio contract (`docs/audio.md`) that
//! PostScript cannot: the live beat rule and the silence rule (#288, #315).
//!
//! Both are pure functions of the recorded signals and the movie time, so
//! they are asked through [`crate::reads::Probe`] like any other read and
//! keep a live host's sleep working.
//!
//! **The live beat rule** (#315). A live feed has onsets, not beats, and on
//! a piano rag nearly every note is an onset. Where the producer gives
//! beats itself (`audio.beat`, from an analyzed file) those are the beats.
//! Their tempo is the median of their last four intervals. Otherwise the
//! beats follow the music's tempo, found from the recorded bands
//! (`audio.band.0` ...):
//!
//! - **Flux.** Every 10 ms on the movie's clock, the mean over the bands of
//!   how much each band's level rose in those 10 ms; and the bass's rise,
//!   in amplitude, of the bands below 180 Hz.
//! - **Tempo.** The autocorrelation of the last 8 s of flux, at periods of
//!   0.3 to 1 s (200 to 60 beats a minute): the period whose lag and twice
//!   that lag correlate best, weighed towards 120 beats a minute (and,
//!   once following, towards the period it had). Its correlation is the
//!   confidence.
//! - **Following.** Once the confidence is at least 0.1 (checked every
//!   0.25 s), the first beat is placed where the flux of the last 4 s,
//!   the bass's weighed three times, lines up best with the period. Each
//!   beat after is a period after the last, moved by 0.3 of how far the
//!   strongest flux within 0.15 of a period of the last beat was from it,
//!   with the tempo found again there. A beat placed up to 10 ms (a flux
//!   step, the tempo's own grain) after an onset counts at the onset: that
//!   is the beat, heard (#682). A confidence below 0.05 (speech, a
//!   rubato passage), a last half second whose flux is below a quarter of
//!   the window's (the music stopped), or four beats in a row with no
//!   flux near them stop the following until the tempo is found again.
//!   A beat with no `audio.level` reading above the rule's quiet level
//!   (pkaudio's /QuietLevel) in the 0.15 of a period up to it is not
//!   counted (#330): the music stopped, and the tempo, which needs half a
//!   second to notice, would place one in the silence. The following goes
//!   on from it as from a beat counted.
//! - **Between.** While not following, an onset (`audio.onset`) is a beat
//!   when the level within 30 ms of it reaches the rule's level and is at
//!   least 0.05 above its mean over the second before (an accent, not
//!   every note; before the level's first reading counts as silence, as
//!   before the sound does for the producers' onsets, so a sound that
//!   starts at the first reading is an accent, #519), and it comes at
//!   least the rule's gap after the last beat. Without recorded bands this is the only rule; without a
//!   recorded level every onset passes the level tests (with no level at
//!   all, once 0.15 s have passed, for a live feed's first readings to
//!   arrive).
//!
//! A beat is decided only from readings at or before the movie's time and
//! already recorded: a beat while following is placed from the readings
//! up to 0.15 of a period after the beat before, and counted once the
//! clock reaches it (or the onset it counts at) and a level reading heard
//! it (left out once the level readings reach it unheard); an onset's beat
//! counts from the first of the readings at it and 10, 20 and 30 ms after
//! it that shows the accent, so a loud one at once and a slower one up to
//! 30 ms later (#682). Live, an onset that arrives after the moment its
//! beat was placed for leaves the beat there, up to 10 ms after it. A host
//! that records in time order never changes a reading once given, so a
//! beat once counted stays counted, live as offline. The scan remembers
//! where it stopped and the beats it found, so each frame costs only what
//! is new, and an earlier time (a blur sample, a loop's new round) is
//! answered from the beats found. What it remembers survives readings
//! being let go ([`Signals::MAX_RECORDED`], the bank's cap): it needs only
//! the last 10 s. A copy of the signals (`clone`) starts again from the
//! readings it holds; after readings were let go, that can place beats
//! differently from the original.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;

use crate::audio;
use crate::signals::{Interpolation, Signals, Track, bank_name};

/// The live beat rule's two numbers, for the beats between following.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BeatRule {
    /// The least `audio.level` near an onset for it to be a beat.
    pub level: f64,
    /// The fewest seconds between two beats.
    pub gap: f64,
    /// A beat placed by the tempo with no `audio.level` reading above
    /// this near it (the music stopped) is not counted.
    pub quiet: f64,
}

/// The beats up to a moment: how many, the time of the last, and the
/// tempo's period the last was placed with (none for a beat from an
/// onset, or from the producer).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Beats {
    pub count: usize,
    pub last: Option<f64>,
    pub period: Option<f64>,
}

/// The flux's step, on the movie's clock.
const STEP: f64 = 0.01;
/// The tempo's window, and the least of it there must be, in steps.
const TEMPO_STEPS: usize = 800;
const TEMPO_LEAST: usize = 300;
/// The periods tried, in steps (0.3 to 1 s), and the one the weight
/// favours (0.5 s, 120 a minute), with its spread in octaves.
const LAG_MIN: usize = 30;
const LAG_MAX: usize = 100;
const LAG_FAVOURED: f64 = 50.0;
const PRIOR_OCTAVES: f64 = 1.0;
/// Once following, how near (in octaves) the period it had is favoured.
const KEEP_OCTAVES: f64 = 0.15;
/// The tempo is none when the flux of the last half second is below this
/// share of the window's mean.
const RECENT_STEPS: usize = 50;
const RECENT_SHARE: f64 = 0.25;
/// The confidence to start following, and the least to go on.
const START_CONFIDENCE: f64 = 0.1;
const KEEP_CONFIDENCE: f64 = 0.05;
/// How often the tempo is looked for while not following, in seconds.
const SEARCH_EVERY: f64 = 0.25;
/// The span the first beat is placed from, in steps, and the bass's weight.
const PHASE_STEPS: usize = 400;
const BASS_WEIGHT: f64 = 3.0;
/// The bass's rise in a step (in amplitude, 1 a full-scale sine) that
/// weighs as much as the mean flux: a fixed scale, so a steady bass under
/// music with no beat in it (a pad) adds nearly nothing.
const BASS_SCALE: f64 = 0.002;
/// The bands below this are the bass.
const BASS_HZ: f64 = 180.0;
/// How far from a beat (a share of the period) the flux moves the next,
/// and how much of the way.
const NUDGE_SPAN: f64 = 0.15;
const NUDGE: f64 = 0.3;
/// How long after an onset its flux is looked for.
const NUDGE_LOOK: f64 = 0.1;
/// A first beat comes at least this share of a period after the last beat.
const FIRST_GAP: f64 = 0.6;
/// A beat with no flux near it above the mean of the span is a miss; this
/// many in a row (the music stopped) stop the following.
const MISSES: u32 = 4;
/// An onset between following: how long after it the level is looked at,
/// and how far above the second before it must be. The wait stays though
/// a centred reading at the onset already hears some 43 ms past it
/// (#519): the window has only half the attack in it then, so on Maple
/// Leaf Rag the onsets an accent needs 30 ms to show rise a median 0.038
/// at the onset itself and 0.059 within the 30 ms, and with no wait the
/// accents found fall from 115 to 70 (75 to 37 at 24 dB down). It is the
/// most an accent waits (#682): one that the reading at its onset already
/// shows counts there, and the accents found are the same.
const ACCENT_WITHIN: f64 = 0.03;
const ACCENT_RISE: f64 = 0.05;
/// How long an onset waits for a level when there is none at all.
const NO_LEVEL_WAIT: f64 = 0.15;
/// The flux steps kept.
const KEEP_STEPS: usize = 1000;
/// The most beats remembered; older ones are counted.
const MAX_BEATS: usize = 100_000;

/// The recorded bands, if any: each member a reading over time.
struct Bands<'a> {
    tracks: Vec<&'a Track>,
    /// How many of the lowest are the bass.
    bass: usize,
    first: f64,
    newest: f64,
}

fn recorded(t: &Track) -> bool {
    t.interpolation == Interpolation::Linear && !t.samples.is_empty()
}

fn bands(s: &Signals) -> Option<Bands<'_>> {
    let tracks: Vec<&Track> = (0..audio::MAX_BANDS)
        .map_while(|k| {
            s.data()
                .tracks
                .get(&bank_name(audio::BAND, k))
                .filter(|t| recorded(t))
        })
        .collect();
    let first = tracks.first()?;
    let edges = audio::band_edges(tracks.len());
    let bass = (0..tracks.len())
        .take_while(|&k| edges[k + 1] <= BASS_HZ + 1e-9)
        .count()
        .max(1);
    Some(Bands {
        first: first.samples[0].0,
        newest: first.samples[first.samples.len() - 1].0,
        bass,
        tracks,
    })
}

/// A level's amplitude (the scale's inverse; 0 for 0).
fn amplitude(v: f64) -> f64 {
    if v > 0.0 {
        10f64.powf((v - 1.0) * -audio::FLOOR_DB / 20.0)
    } else {
        0.0
    }
}

/// The flux at step `j` (time `j * STEP`): the mean rise of the bands, and
/// the bass's rise in amplitude.
fn flux_at(b: &Bands, j: i64) -> (f64, f64) {
    let (t1, t0) = (j as f64 * STEP, (j - 1) as f64 * STEP);
    let (mut all, mut bass) = (0.0, 0.0);
    for (k, tr) in b.tracks.iter().enumerate() {
        let (v1, v0) = (tr.at(t1), tr.at(t0));
        all += (v1 - v0).max(0.0);
        if k < b.bass {
            bass += (amplitude(v1) - amplitude(v0)).max(0.0);
        }
    }
    (all / b.tracks.len() as f64, bass)
}

/// Where the following is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// Not following: the tempo was last looked for at `at`; `was` is the
    /// period last followed, favoured when the tempo is found again.
    Search { at: f64, was: Option<f64> },
    /// Following: the next beat is at `next`; `misses` beats in a row had
    /// no flux near them.
    Follow { period: f64, next: f64, misses: u32 },
    /// A beat at `last` was counted; the next is placed once the readings
    /// to `last + NUDGE_SPAN * period + NUDGE_LOOK` are in.
    Placing { period: f64, last: f64, misses: u32 },
}

/// The beat scan: where it stopped, the beats it found, and the flux it
/// still needs.
#[derive(Clone, Debug)]
struct Scan {
    rule: BeatRule,
    bands: usize,
    mode: Mode,
    /// The latest movie time scanned to.
    at: f64,
    /// Every beat found: its time, the period it was placed with (0 from
    /// an onset), and the movie time from which it counts (an onset's
    /// waits for the level after it); and how many older ones were let go.
    beats: Vec<(f64, f64, f64)>,
    let_go: usize,
    /// The last onset decided (between following).
    onsets_to: f64,
    /// Flux and bass at steps `flux_from` on.
    flux: VecDeque<(f64, f64)>,
    flux_from: i64,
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
    s.data().tracks.get(audio::LEVEL).filter(|t| recorded(t))
}

/// Whether there was sound at a beat placed at `t`: an `audio.level`
/// reading above `quiet` in the `w` seconds up to it (the one in force when
/// they begin included, so a coarse grid of readings is not taken for
/// silence). Only readings at or before `t`, so a beat is decided as early
/// live as offline: heard once one such reading is in, not heard once the
/// readings reach `t` with none, and `None` (wait) before. With no recorded
/// level, or none yet at `t`, there is no telling, so the beat is heard.
fn heard(level: Option<&Track>, t: f64, w: f64, quiet: f64) -> Option<bool> {
    let Some(track) = level else {
        return Some(true);
    };
    let r = &track.samples;
    let from = r.partition_point(|x| x.0 <= t - w).saturating_sub(1);
    let to = r.partition_point(|x| x.0 <= t);
    // Before the level's first reading there is no telling either.
    if to == 0 || r[from..to].iter().any(|x| x.1 > quiet) {
        return Some(true);
    }
    (r[r.len() - 1].0 >= t).then_some(false)
}

impl Scan {
    fn new(rule: BeatRule, bands: usize) -> Scan {
        Scan {
            rule,
            bands,
            mode: Mode::Search {
                at: f64::NEG_INFINITY,
                was: None,
            },
            at: f64::NEG_INFINITY,
            beats: Vec::new(),
            let_go: 0,
            onsets_to: f64::NEG_INFINITY,
            flux: VecDeque::new(),
            flux_from: 0,
        }
    }

    /// The flux at step `j`, from what is kept or worked out.
    fn flux(&mut self, b: &Bands, j: i64) -> (f64, f64) {
        if self.flux.is_empty() || j < self.flux_from {
            self.flux.clear();
            self.flux_from = j;
        }
        while self.flux_from + (self.flux.len() as i64) <= j {
            let k = self.flux_from + self.flux.len() as i64;
            self.flux.push_back(flux_at(b, k));
            if self.flux.len() > KEEP_STEPS {
                self.flux.pop_front();
                self.flux_from += 1;
            }
        }
        self.flux[(j - self.flux_from) as usize]
    }

    /// The flux and bass at steps `from..=to`.
    fn span(&mut self, b: &Bands, from: i64, to: i64) -> (Vec<f64>, Vec<f64>) {
        (from..=to).map(|j| self.flux(b, j)).unzip()
    }

    /// The first step with readings at or after it.
    fn first_step(b: &Bands) -> i64 {
        (b.first / STEP).ceil() as i64
    }

    /// The tempo at step `j`: its period in seconds and its confidence.
    fn tempo(&mut self, b: &Bands, j: i64, keep: Option<f64>) -> Option<(f64, f64)> {
        let from = (j - TEMPO_STEPS as i64 + 1).max(Self::first_step(b));
        if j - from + 1 < TEMPO_LEAST as i64 {
            return None;
        }
        let (f, _) = self.span(b, from, j);
        let mean = f.iter().sum::<f64>() / f.len() as f64;
        // Music that stopped has no tempo, whatever the window remembers.
        let recent = &f[f.len() - RECENT_STEPS..];
        if recent.iter().sum::<f64>() / (RECENT_STEPS as f64) < RECENT_SHARE * mean {
            return None;
        }
        let d: Vec<f64> = f.iter().map(|x| x - mean).collect();
        let energy: f64 = d.iter().map(|x| x * x).sum();
        if energy <= 1e-12 {
            return None;
        }
        let corr = |lag: usize| -> f64 {
            if lag >= d.len() {
                return 0.0;
            }
            d[lag..].iter().zip(&d).map(|(a, b)| a * b).sum::<f64>() / energy
        };
        let lags: Vec<usize> = (LAG_MIN..=LAG_MAX).collect();
        let one: Vec<f64> = lags.iter().map(|&l| corr(l)).collect();
        let score: Vec<f64> = lags
            .iter()
            .zip(&one)
            .map(|(&l, &c1)| {
                let c2 = corr(2 * l);
                let mut w =
                    (-0.5 * ((l as f64 / LAG_FAVOURED).log2() / PRIOR_OCTAVES).powi(2)).exp();
                if let Some(p) = keep {
                    let near = (l as f64 * STEP / p).log2() / KEEP_OCTAVES;
                    w *= 0.5 + 0.5 * (-0.5 * near * near).exp();
                }
                (c1.max(0.0) + 0.5 * c2.max(0.0)) * w
            })
            .collect();
        let k = (0..score.len()).max_by(|&a, &b| score[a].total_cmp(&score[b]))?;
        // Between steps: the peak of the parabola through it and its neighbours.
        let mut lag = lags[k] as f64;
        if k > 0 && k + 1 < score.len() {
            let (y0, y1, y2) = (score[k - 1], score[k], score[k + 1]);
            let den = y0 - 2.0 * y1 + y2;
            if den < 0.0 {
                lag += 0.5 * (y0 - y2) / den;
            }
        }
        Some((lag * STEP, one[k]))
    }

    /// The flux of steps `from..=to` over its mean, with the bass's rise
    /// weighed in.
    fn weighed(&mut self, b: &Bands, from: i64, to: i64) -> Vec<f64> {
        let (f, bs) = self.span(b, from, to);
        let n = f.len() as f64;
        let mf = f.iter().sum::<f64>() / n;
        f.iter()
            .zip(&bs)
            .map(|(&x, &y)| (if mf > 0.0 { x / mf } else { 0.0 }) + BASS_WEIGHT * y / BASS_SCALE)
            .collect()
    }

    /// Where a beat of `period` lines up best with the flux of the steps up
    /// to `j`: the time of the latest such beat at or before step `j`.
    fn phase(&mut self, b: &Bands, j: i64, period: f64) -> f64 {
        let from = (j - PHASE_STEPS as i64 + 1).max(Self::first_step(b));
        let g = self.weighed(b, from, j);
        let n = g.len();
        let lag = period / STEP;
        let at = |x: f64| {
            let i = x.floor() as usize;
            let f = x - i as f64;
            g[i] * (1.0 - f) + g[(i + 1).min(n - 1)] * f
        };
        let mut best = (f64::NEG_INFINITY, 0.0);
        for tenth in 0..(lag * 10.0) as usize {
            let p = tenth as f64 / 10.0;
            let mut x = (n - 1) as f64 - p;
            let mut sum = 0.0;
            while x >= 0.0 {
                sum += at(x);
                x -= lag;
            }
            if sum > best.0 {
                best = (sum, p);
            }
        }
        (j as f64 - best.1) * STEP
    }

    /// How far from `beat` the strongest onset within the nudge span is
    /// (the one with the most flux in the tenth of a second after it), or
    /// with no onset there the strongest flux; `None` when no flux in the
    /// span is above the mean of the flux before it (a miss).
    fn nudge(&mut self, b: &Bands, onsets: &[f64], beat: f64, period: f64) -> Option<f64> {
        let w = NUDGE_SPAN * period;
        let (lo, hi) = (
            ((beat - w) / STEP).ceil() as i64,
            ((beat + w) / STEP).floor() as i64,
        );
        let end = ((beat + w + NUDGE_LOOK) / STEP).floor() as i64;
        let from = (hi - PHASE_STEPS as i64 + 1).max(Self::first_step(b));
        if lo < from {
            return Some(0.0);
        }
        let g = self.weighed(b, from, end);
        let at = |j: i64| g[(j - from) as usize];
        let strongest = (lo..=hi).max_by(|&x, &y| at(x).total_cmp(&at(y)))?;
        if at(strongest) < 1.0 {
            return None;
        }
        let first = onsets.partition_point(|&t| t < beat - w);
        let onset = onsets[first..]
            .iter()
            .take_while(|&&t| t <= beat + w)
            .map(|&t| {
                let j = (t / STEP).ceil() as i64;
                let k = ((t + NUDGE_LOOK) / STEP).floor() as i64;
                let peak = (j..=k).map(at).fold(0.0, f64::max);
                (t, peak)
            })
            .max_by(|x, y| x.1.total_cmp(&y.1));
        Some(onset.map_or(strongest as f64 * STEP, |o| o.0) - beat)
    }

    fn count(&mut self, t: f64, period: f64, from: f64) {
        // A beat never counts before the one before it: an accent's wait
        // varies (#682), and `upto` needs the times it counts from in order.
        let from = self.beats.last().map_or(from, |b| from.max(b.2));
        self.beats.push((t, period, from));
        if self.beats.len() > MAX_BEATS + MAX_BEATS / 16 {
            let cut = self.beats.len() - MAX_BEATS;
            self.beats.drain(..cut);
            self.let_go += cut;
        }
    }

    /// Whether the onset at `t` is a beat between following: `Some(Some(from))`
    /// for a beat that counts from movie time `from`, `Some(None)` for no
    /// beat, or `None` when the level after it is not in yet.
    ///
    /// The level is looked at the onset and every third of `ACCENT_WITHIN`
    /// after it, and the beat counts from the first of those times by
    /// which the readings show the accent (once the newest reading and the
    /// clock reach it): an accent the onset's own reading shows counts at
    /// the onset, one that needs the whole wait counts at its end. A look
    /// between two readings counts from the later reading's time, since it
    /// reads that reading too. The beats found are those of the whole wait
    /// either way.
    fn accent(&self, level: Option<&Track>, t: f64, g: f64) -> Option<Option<f64>> {
        let gap = self.beats.last().is_none_or(|b| t - b.0 >= self.rule.gap);
        let Some(track) = level else {
            // No level at all: a live feed's first readings may still be on
            // their way, so wait a while before saying nothing will come.
            let from = t + NO_LEVEL_WAIT;
            return (g >= from).then_some(gap.then_some(from));
        };
        let first = track.samples[0].0;
        let newest = track.samples[track.samples.len() - 1].0;
        if t < first {
            let from = t + ACCENT_WITHIN;
            return (g >= from).then_some(gap.then_some(from));
        }
        if !gap {
            return Some(None);
        }
        // Before the first reading is silence: a read there would return
        // the first reading, and a sound that starts with it would not rise.
        let before = (1..=100)
            .map(|k| t - k as f64 * STEP)
            .map(|u| if u < first - 1e-9 { 0.0 } else { track.at(u) })
            .sum::<f64>()
            / 100.0;
        let mut peak = 0.0f64;
        for k in 0..=3 {
            let u = t + k as f64 * ACCENT_WITHIN / 3.0;
            if newest < u {
                return None;
            }
            // A time between two readings reads the one after it too, so
            // what it shows is known only from that reading's time: the
            // beat counts from there, not from `u` (#682). (A nanosecond
            // of slack, so a reading at `u` that sums a hair off is `u`'s.)
            let r = &track.samples;
            let from = r[r.partition_point(|x| x.0 < u - 1e-9)].0.max(u);
            if g < from {
                return None;
            }
            peak = peak.max(track.at(u));
            if peak >= self.rule.level && peak - before >= ACCENT_RISE {
                return Some(Some(from));
            }
        }
        Some(None)
    }

    /// Scan on to movie time `g`, as far as the readings allow.
    fn run(&mut self, b: Option<&Bands>, level: Option<&Track>, onsets: &[f64], g: f64) {
        self.at = self.at.max(g);
        loop {
            match self.mode {
                Mode::Search { at, was } => {
                    let to = if at.is_finite() {
                        at + SEARCH_EVERY
                    } else {
                        b.map_or(g, |b| b.first + SEARCH_EVERY)
                    };
                    // The onsets up to the next look, or up to now without bands.
                    let upto = if b.is_some() { to.min(g) } else { g };
                    let mut i = onsets.partition_point(|&t| t <= self.onsets_to);
                    while let Some(&t) = onsets.get(i) {
                        if t > upto {
                            break;
                        }
                        match self.accent(level, t, g) {
                            None => return,
                            Some(Some(from)) => self.count(t, 0.0, from),
                            Some(None) => {}
                        }
                        self.onsets_to = t;
                        i += 1;
                    }
                    let Some(b) = b else { return };
                    if to > g || b.newest < to {
                        return;
                    }
                    let j = (to / STEP).floor() as i64;
                    self.mode = match self.tempo(b, j, was) {
                        Some((period, c)) if c >= START_CONFIDENCE => {
                            let mut next = self.phase(b, j, period);
                            while next <= to {
                                next += period;
                            }
                            if let Some(&(last, _, _)) = self.beats.last() {
                                while next - last < FIRST_GAP * period {
                                    next += period;
                                }
                            }
                            Mode::Follow {
                                period,
                                next,
                                misses: 0,
                            }
                        }
                        _ => Mode::Search { at: to, was },
                    };
                }
                Mode::Follow {
                    period,
                    next,
                    misses,
                } => {
                    // An onset up to a step before the beat is the beat,
                    // heard: it counts there.
                    let near = onsets.partition_point(|&t| t < next - STEP);
                    let at = onsets
                        .get(near)
                        .copied()
                        .filter(|&t| t <= next && t <= g)
                        // Only an onset heard there: one the level does not
                        // hear yet leaves the beat where the tempo placed it.
                        .filter(|&t| {
                            heard(level, t, NUDGE_SPAN * period, self.rule.quiet) == Some(true)
                        })
                        .unwrap_or(next);
                    if at > g {
                        return;
                    }
                    match heard(level, at, NUDGE_SPAN * period, self.rule.quiet) {
                        None => return,
                        Some(true) => self.count(at, period, at),
                        // The music stopped: the tempo goes on, uncounted.
                        Some(false) => {}
                    }
                    self.mode = Mode::Placing {
                        period,
                        last: next,
                        misses,
                    };
                }
                Mode::Placing {
                    period,
                    last,
                    misses,
                } => {
                    let Some(b) = b else { return };
                    let need = last + NUDGE_SPAN * period + NUDGE_LOOK;
                    if need > g || b.newest < need {
                        return;
                    }
                    let nudge = self.nudge(b, onsets, last, period);
                    let misses = if nudge.is_some() { 0 } else { misses + 1 };
                    // Onsets while following make no beats.
                    self.onsets_to = self.onsets_to.max(last);
                    self.mode = match self.tempo(b, (last / STEP).floor() as i64, Some(period)) {
                        Some((p, c)) if c >= KEEP_CONFIDENCE && misses < MISSES => Mode::Follow {
                            period: p,
                            next: last + p + NUDGE * nudge.unwrap_or(0.0),
                            misses,
                        },
                        _ => Mode::Search {
                            at: last,
                            was: Some(period),
                        },
                    };
                }
            }
        }
    }

    /// The beats at or before `g` that count by then, from those found.
    fn upto(&self, g: f64) -> Beats {
        let mut i = self.beats.partition_point(|b| b.0 <= g);
        while i > 0 && self.beats[i - 1].2 > g {
            i -= 1;
        }
        let last = i.checked_sub(1).map(|i| self.beats[i]);
        Beats {
            count: self.let_go + i,
            last: last.map(|b| b.0),
            period: last.and_then(|b| (b.1 > 0.0).then_some(b.1)),
        }
    }

    /// The time of the `n`th most recent beat that counts by `g`, if kept.
    fn time_back(&self, g: f64, n: usize) -> Option<f64> {
        let mut i = self.beats.partition_point(|b| b.0 <= g);
        while i > 0 && self.beats[i - 1].2 > g {
            i -= 1;
        }
        i.checked_sub(n + 1).map(|i| self.beats[i].0)
    }
}

/// The beats at movie time `g` under `rule`: `audio.beat` where the
/// producer gives it, else the live rule.
pub(crate) fn beats(s: &Signals, rule: BeatRule, g: f64) -> Beats {
    scanned(
        s,
        rule,
        g,
        |scan| scan.upto(g),
        |count, last| Beats {
            count,
            last,
            period: producer_period(s, g),
        },
    )
}

/// How many of the producer's latest beat intervals its tempo is the
/// median of, and the fewest it needs.
const PRODUCER_INTERVALS: usize = 4;
const PRODUCER_LEAST: usize = 2;

/// The tempo's period of the producer's beats (`audio.beat`) at `g`: the
/// median of the last four intervals between them (from at least two),
/// so one beat early or late does not move it.
fn producer_period(s: &Signals, g: f64) -> Option<f64> {
    let times = s.data().events.get(audio::BEAT)?;
    let to = times.partition_point(|e| *e <= g);
    let from = to.saturating_sub(PRODUCER_INTERVALS + 1);
    let mut gaps: Vec<f64> = times[from..to].windows(2).map(|w| w[1] - w[0]).collect();
    if gaps.len() < PRODUCER_LEAST {
        return None;
    }
    gaps.sort_by(f64::total_cmp);
    let n = gaps.len();
    let p = if n % 2 == 1 {
        gaps[n / 2]
    } else {
        0.5 * (gaps[n / 2 - 1] + gaps[n / 2])
    };
    (p > 0.0).then_some(p)
}

/// The time of the `n`th most recent beat counted by movie time `g` (0
/// the newest), if it is still known: beats let go (the producer's past
/// [`Signals::MAX_EVENTS`], the scan's past its own cap) are not.
pub(crate) fn beat_time(s: &Signals, rule: BeatRule, g: f64, n: usize) -> Option<f64> {
    if s.data().events.contains_key(audio::BEAT) || s.data().dropped.contains_key(audio::BEAT) {
        let times = s.data().events.get(audio::BEAT)?;
        let kept = times.partition_point(|e| *e <= g);
        return kept.checked_sub(n + 1).map(|i| times[i]);
    }
    scanned(s, rule, g, |scan| scan.time_back(g, n), |_, _| None)
}

/// The tempo at `g` in beats a minute, and how far through the beat it
/// is (0 at a beat, 1 when the next is due): while the beats follow a
/// tempo and the last came within two periods; none otherwise.
pub(crate) fn tempo(b: &Beats, g: f64) -> Option<(f64, f64)> {
    let (last, p) = (b.last?, b.period?);
    let x = (g - last).max(0.0) / p;
    (x < 2.0).then(|| (60.0 / p, x.min(1.0)))
}

/// Run the remembered scan to `g` under `rule` and read it with `f`; or,
/// where the producer gives beats (`audio.beat`), give `producer` their
/// count and the last one's time.
fn scanned<R>(
    s: &Signals,
    rule: BeatRule,
    g: f64,
    f: impl FnOnce(&Scan) -> R,
    producer: impl FnOnce(usize, Option<f64>) -> R,
) -> R {
    if s.data().events.contains_key(audio::BEAT) || s.data().dropped.contains_key(audio::BEAT) {
        let (last, count) = s.last_event_at(audio::BEAT, g);
        return producer(count, last);
    }
    let empty = Vec::new();
    let onsets = s.data().events.get(audio::ONSET).unwrap_or(&empty);
    let b = bands(s);
    let n = b.as_ref().map_or(0, |b| b.tracks.len());
    let mut memo = s.scan_memo.0.lock().unwrap_or_else(|e| e.into_inner());
    // Go on from the remembered scan if it was made under the same rule
    // and bands. (A reading or onset that changes what it decided on makes
    // the signals forget it: `Signals::record`, `push_event`.)
    let keep = memo
        .as_ref()
        .is_some_and(|m| m.rule == rule && m.bands == n);
    if !keep {
        *memo = Some(Scan::new(rule, n));
    }
    let scan = memo.as_mut().expect("a scan");
    if g >= scan.at {
        scan.run(b.as_ref(), recorded_level(s), onsets, g);
    }
    f(scan)
}

/// What `audiophase` integrates: `base + k * v` for each reading `v` of
/// the signal, while the sound is not quiet (a reading above `gate` in the
/// last `hold` seconds, `audioquiet`'s rule). A reading above the gate is
/// heard until the next one, however short the hold (#701).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PhaseRule {
    pub base: f64,
    pub k: f64,
    pub gate: f64,
    pub hold: f64,
}

impl PhaseRule {
    fn key(&self, name: &str) -> (String, [u64; 4]) {
        let bits = [self.base, self.k, self.gate, self.hold].map(f64::to_bits);
        (name.to_string(), bits)
    }
}

/// Where an integral has got to: just after the reading at `at` (none
/// yet: before the first), the sum up to it, the speed it set, until when
/// the sound counts as heard, whether that reading was above the gate
/// (`loud`: heard until the next, even past `heard_until`), the smallest
/// gap between two readings so far (infinite before the second), and
/// whether the signal is one a host sets (`held`: its one value stands
/// until it is set again).
#[derive(Clone, Copy, Debug)]
struct Phase {
    at: f64,
    sum: f64,
    speed: f64,
    heard_until: f64,
    loud: bool,
    gap: f64,
    held: bool,
}

impl Phase {
    fn start(recorded: bool) -> Phase {
        Phase {
            at: f64::NEG_INFINITY,
            sum: 0.0,
            speed: 0.0,
            heard_until: f64::NEG_INFINITY,
            loud: false,
            gap: f64::INFINITY,
            held: !recorded,
        }
    }

    /// How much of the time from the reading at `at` to `t` (no reading
    /// between) is heard: its end.
    fn heard(&self, t: f64) -> f64 {
        if self.loud {
            t
        } else {
            t.min(self.heard_until)
        }
    }

    /// The integral from the reading at `at` to `t` (no reading between).
    /// For a recorded signal, at most the smallest gap past it: the next
    /// reading of a feed on a steady grid (the audio contract's 10 ms rows)
    /// comes no sooner, so readings not yet in can only add to it and the
    /// phase never steps back. Nothing past the first reading, before a
    /// gap is known; a held value, all the way.
    fn tail(&self, t: f64) -> f64 {
        if self.at == f64::NEG_INFINITY {
            return self.sum;
        }
        let reach = if self.held {
            f64::INFINITY
        } else if self.gap.is_finite() {
            self.gap
        } else {
            0.0
        };
        let end = self.heard(t).min(self.at + reach).max(self.at);
        self.sum + self.speed * (end - self.at)
    }

    /// Go on through the reading `(t, v)`.
    fn through(&mut self, t: f64, v: f64, rule: &PhaseRule) {
        if self.at > f64::NEG_INFINITY {
            let end = self.heard(t).max(self.at);
            self.sum += self.speed * (end - self.at);
            self.gap = self.gap.min(t - self.at);
        }
        self.at = t;
        self.speed = rule.base + rule.k * v;
        self.loud = v > rule.gate;
        if self.loud {
            // A held value above the gate is heard for as long as it stands.
            self.heard_until = if self.held {
                f64::INFINITY
            } else {
                t + rule.hold.max(0.0)
            };
        }
    }
}

/// One remembered integral: where it got to, and a checkpoint about every
/// second for an earlier time.
#[derive(Clone, Debug)]
struct PhaseRun {
    now: Phase,
    marks: Vec<Phase>,
}

/// How often a [`PhaseRun`] keeps a checkpoint, in movie seconds, and how
/// many it keeps (the oldest half go past it).
const PHASE_MARK: f64 = 1.0;
const PHASE_MARKS: usize = 4096;
/// The most integrals remembered at once; past it they start again.
const PHASE_RUNS: usize = 32;

/// The remembered `audiophase` integrals, by signal and rule. Copies of a
/// [`Signals`] start without them, and two sets of signals compare equal
/// whatever they remember.
#[derive(Debug, Default)]
pub struct PhaseMemo(Mutex<HashMap<(String, [u64; 4]), PhaseRun>>);

impl Clone for PhaseMemo {
    fn clone(&self) -> Self {
        PhaseMemo::default()
    }
}

impl PartialEq for PhaseMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl PhaseMemo {
    /// Forget the integrals of `name` (its readings changed).
    pub(crate) fn forget(&mut self, name: &str) {
        let m = self.0.get_mut().unwrap_or_else(|e| e.into_inner());
        if !m.is_empty() {
            m.retain(|k, _| k.0 != name);
        }
    }
}

/// `audiophase`: the integral of `base + k * v` over the readings of
/// `name` up to movie time `g`, each reading holding until the next, and
/// nothing while the sound is quiet. A function of the readings at or
/// before `g` only, whatever was asked before; it goes on across readings
/// let go. 0 with no readings.
pub(crate) fn phase(s: &Signals, name: &str, rule: PhaseRule, g: f64) -> f64 {
    let Some(track) = s.data().tracks.get(name) else {
        return 0.0;
    };
    let r = &track.samples;
    let start = Phase::start(recorded(track));
    let mut memo = s.phase_memo.0.lock().unwrap_or_else(|e| e.into_inner());
    if memo.len() >= PHASE_RUNS && !memo.contains_key(&rule.key(name)) {
        memo.clear();
    }
    let run = memo.entry(rule.key(name)).or_insert_with(|| PhaseRun {
        now: start,
        marks: Vec::new(),
    });
    // The readings at or before g. (An earlier time starts from the
    // checkpoint before it, or the first reading kept.)
    let upto = r.partition_point(|x| x.0 <= g);
    if g >= run.now.at {
        let mut i = r.partition_point(|x| x.0 <= run.now.at);
        while i < upto {
            let (t, v) = r[i];
            run.now.through(t, v, &rule);
            let due = run.marks.last().is_none_or(|m| t >= m.at + PHASE_MARK);
            if due {
                if run.marks.len() >= PHASE_MARKS {
                    run.marks.drain(..PHASE_MARKS / 2);
                }
                run.marks.push(run.now);
            }
            i += 1;
        }
        return run.now.tail(g);
    }
    let k = run.marks.partition_point(|m| m.at <= g);
    let mut p = k.checked_sub(1).map_or(start, |k| run.marks[k]);
    for &(t, v) in &r[r.partition_point(|x| x.0 <= p.at)..upto] {
        p.through(t, v, &rule);
    }
    p.tail(g)
}

/// `quietsince`: `g` while the level at `g` is above `gate`, else the time
/// of the last reading above it; none if there is none.
pub(crate) fn quiet_since(s: &Signals, gate: f64, g: f64) -> Option<f64> {
    let track = s.data().tracks.get(audio::LEVEL)?;
    if track.at(g) > gate {
        return Some(g);
    }
    let r = &track.samples;
    let to = r.partition_point(|x| x.0 <= g);
    r[..to].iter().rev().find(|x| x.1 > gate).map(|x| x.0)
}

/// When `audiophase` stops in a quiet at `g`: `hold` after `quietsince`, but
/// no sooner than the reading after it, until which the last reading above
/// `gate` is heard (#701). `windphase` stops there too.
pub(crate) fn quiet_stop(s: &Signals, gate: f64, hold: f64, g: f64) -> Option<f64> {
    let since = quiet_since(s, gate, g)?;
    let r = &s.data().tracks.get(audio::LEVEL)?.samples;
    let next = r.get(r.partition_point(|x| x.0 <= since));
    Some(next.map_or(since + hold, |x| x.0.max(since + hold)))
}

/// Whether the sound is quiet at movie time `g`: no `audio.level` reading
/// above `gate` in the last `hold` seconds (the level read at `g` included).
/// True with no level at all: nothing is heard.
pub(crate) fn quiet(s: &Signals, gate: f64, hold: f64, g: f64) -> bool {
    let Some(track) = s.data().tracks.get(audio::LEVEL) else {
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

/// `audiorise` (#383): how far `d` seconds have gone since the sound came
/// back, 0 to 1. The sound came back at the first `audio.level` reading
/// above `gate` after a quiet: more than `hold` since the last reading
/// above it, with a reading at or below it between them (where
/// `audiophase`'s clock goes on again), so the rise is 0 at that reading,
/// whatever `d` and however short the quiet was. A reading above the gate
/// is heard until the next one, however short the hold (#802), as in
/// `audiophase`: in between the rise goes on, though `quiet` may be true
/// there already (the level it reads leans toward a quiet reading to come).
/// 0 once the sound is quiet, and before the reading that ends the quiet is
/// in (a track read between its readings can pass the gate a step early); 1
/// once `d` seconds have passed. A signal a host sets (not records) stands
/// heard, so 1. It looks only at the readings of the last `d + hold`
/// seconds and the one before them, so a frame costs the same however long
/// the feed.
pub(crate) fn rise(s: &Signals, gate: f64, hold: f64, d: f64, g: f64) -> f64 {
    let Some(track) = s.data().tracks.get(audio::LEVEL) else {
        return 0.0;
    };
    let r = &track.samples;
    let to = r.partition_point(|x| x.0 <= g);
    // Whether the newest reading in is above the gate: heard until the next.
    let loud = recorded(track) && to > 0 && r[to - 1].1 > gate;
    if !loud && quiet(s, gate, hold, g) {
        return 0.0;
    }
    if !recorded(track) {
        return 1.0;
    }
    let hold = hold.max(0.0);
    // The span, and the reading before it: the sound of one above the gate
    // reaches into the span. (Nothing further back can matter: a run that
    // gets that far is over d old.)
    let from = r.partition_point(|x| x.0 < g - d - hold).saturating_sub(1);
    // The start of the run of readings above the gate that reaches g: walk
    // back while each is the one just before, or within the hold of, the
    // one after it.
    let mut start: Option<usize> = None;
    for j in (from..to).rev().filter(|&j| r[j].1 > gate) {
        match start {
            Some(n) if n - j > 1 && r[n].0 - r[j].0 > hold => break,
            // Over a hold ago with a quiet reading since: heard only by a
            // look ahead to a reading not yet in.
            None if !loud && g - r[j].0 > hold && to < r.len() => return 0.0,
            _ => start = Some(j),
        }
    }
    start.map_or(0.0, |j| ((g - r[j].0) / d).clamp(0.0, 1.0))
}

/// What `bandgains` follows each band with (#328): a peak that rises at
/// once to each reading and falls `fall` a second while the sound is heard
/// (an `audio.level` reading above `gate` in the last `hold` seconds,
/// `audioquiet`'s rule, and until the next reading, however short the hold,
/// as in `audiophase`), and stands still while it is quiet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PeakRule {
    pub fall: f64,
    pub gate: f64,
    pub hold: f64,
}

impl PeakRule {
    fn key(&self) -> [u64; 3] {
        [self.fall, self.gate, self.hold].map(f64::to_bits)
    }
}

/// A band's peak just after its reading at `at` (none yet: before the
/// first), and until when the sound counts as heard, from the `audio.level`
/// readings at or before `at`.
#[derive(Clone, Copy, Debug)]
struct Peak {
    at: f64,
    peak: f64,
    heard_until: f64,
}

impl Peak {
    const START: Peak = Peak {
        at: f64::NEG_INFINITY,
        peak: 0.0,
        heard_until: f64::NEG_INFINITY,
    };

    /// Until when, at most `t` (the band's next reading), the sound heard at
    /// `at` goes on: for the hold, and, when the level standing at `at` is
    /// above the gate, until its first reading that is not (each is heard
    /// until the next, however short the hold: #802).
    fn heard(&self, t: f64, level: Level, rule: &PeakRule) -> f64 {
        let mut until = self.heard_until;
        if let (true, Level::Recorded(r)) = (until < t, level) {
            let from = r.partition_point(|x| x.0 <= self.at);
            let to = r.partition_point(|x| x.0 <= t);
            if from > 0 && r[from - 1].1 > rule.gate {
                let quiet = (from..to).find(|&j| r[j].1 <= rule.gate);
                until = quiet.map_or(t, |j| r[j].0.max(r[j - 1].0 + rule.hold));
            }
        }
        until.min(t)
    }

    /// Go on through the band's reading `(t, v)`: fall over the heard part
    /// of the time since the last reading, rise to `v`, then take in the
    /// level readings up to `t`, each above the gate heard for the hold
    /// after it.
    fn through(&mut self, t: f64, v: f64, level: Level, rule: &PeakRule) {
        if self.at > f64::NEG_INFINITY {
            let heard = self.heard(t, level, rule);
            let fall = rule.fall.max(0.0) * (heard - self.at).max(0.0);
            self.peak = (self.peak - fall).max(0.0);
        }
        self.peak = self.peak.max(v);
        match level {
            Level::Recorded(r) => {
                let to = r.partition_point(|x| x.0 <= t);
                let from = r.partition_point(|x| x.0 <= self.at).min(to);
                if let Some(x) = r[from..to].iter().rev().find(|x| x.1 > rule.gate) {
                    self.heard_until = x.0 + rule.hold.max(0.0);
                }
            }
            Level::Held(true) => self.heard_until = f64::INFINITY,
            Level::Held(false) | Level::Absent => {}
        }
        self.at = t;
    }
}

/// The level a peak listens to: recorded readings, a value a host set
/// (heard or not, for as long as it stands), or none (never heard, so no
/// peak falls: `audioquiet` is true with no level).
#[derive(Clone, Copy)]
enum Level<'a> {
    Recorded(&'a [(f64, f64)]),
    Held(bool),
    Absent,
}

/// One remembered band peak: where it got to, and the peak after each of
/// its recent readings, for an earlier time.
#[derive(Clone, Debug)]
struct PeakRun {
    now: Peak,
    past: VecDeque<(f64, f64)>,
}

/// How many past peaks a [`PeakRun`] keeps (about 20 s of 10 ms rows; the
/// oldest half go past it), and the most rules remembered at once; past it
/// they start again.
const PEAK_PAST: usize = 2048;
const PEAK_RULES: usize = 8;

/// The remembered band peaks: for each rule, a run for each band. Copies of
/// a [`Signals`] start without them, and two sets of signals compare equal
/// whatever they remember.
#[derive(Debug, Default)]
pub struct PeakMemo(Mutex<HashMap<[u64; 3], Vec<Option<PeakRun>>>>);

impl Clone for PeakMemo {
    fn clone(&self) -> Self {
        PeakMemo::default()
    }
}

impl PartialEq for PeakMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl PeakMemo {
    /// Forget the peaks of `name` if it is a band (its readings changed),
    /// or every peak when it is the level.
    pub(crate) fn forget(&mut self, name: &str) {
        let m = self.0.get_mut().unwrap_or_else(|e| e.into_inner());
        if m.is_empty() {
            return;
        }
        if name == audio::LEVEL {
            m.clear();
        } else if let Some(k) = name
            .strip_prefix("audio.band.")
            .and_then(|k| k.parse::<usize>().ok())
        {
            for runs in m.values_mut() {
                if let Some(run) = runs.get_mut(k) {
                    *run = None;
                }
            }
        }
    }
}

/// The names of the bands `bandgains` reads, made once.
fn band_names() -> &'static [String] {
    static NAMES: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    NAMES.get_or_init(|| (0..64).map(|k| bank_name(audio::BAND, k)).collect())
}

/// The peak of a band, whose readings are `r`, at movie time `g` under
/// `rule`, going on from `run`: a function of the band's and the level's
/// readings at or before `g` only. The run goes on only through band
/// readings the level has caught up with (`caught`, the time of its newest
/// reading), so a live host recording a row's bands just before its level
/// is answered as a file is. 0 with no readings.
fn band_peak(
    r: &[(f64, f64)],
    run: &mut PeakRun,
    level: Level,
    caught: f64,
    rule: &PeakRule,
    g: f64,
) -> f64 {
    let upto = r.partition_point(|x| x.0 <= g);
    if g >= run.now.at {
        let commit = upto.min(r.partition_point(|x| x.0 <= caught));
        let mut i = r.partition_point(|x| x.0 <= run.now.at);
        while i < commit {
            let (t, v) = r[i];
            run.now.through(t, v, level, rule);
            if run.past.len() >= PEAK_PAST {
                run.past.drain(..PEAK_PAST / 2);
            }
            run.past.push_back((t, run.now.peak));
            i += 1;
        }
        let mut p = run.now;
        for &(t, v) in &r[i.min(upto)..upto] {
            p.through(t, v, level, rule);
        }
        return p.peak;
    }
    let k = run.past.partition_point(|x| x.0 <= g);
    if k > 0 {
        return run.past[k - 1].1;
    }
    // Earlier than any peak remembered: from the first reading kept.
    let mut p = Peak::START;
    for &(t, v) in &r[..upto] {
        p.through(t, v, level, rule);
    }
    p.peak
}

/// The peaks of bands 0 to n-1 (at most 64) at movie time `g` under `rule`.
fn band_peaks(s: &Signals, n: usize, rule: PeakRule, g: f64) -> Vec<f64> {
    let (level, caught) = match s.data().tracks.get(audio::LEVEL) {
        Some(l) if recorded(l) => (
            Level::Recorded(&l.samples),
            l.samples.last().map_or(f64::NEG_INFINITY, |x| x.0),
        ),
        Some(l) => (Level::Held(l.at(g) > rule.gate), f64::INFINITY),
        None => (Level::Absent, f64::INFINITY),
    };
    let mut memo = s.peak_memo.0.lock().unwrap_or_else(|e| e.into_inner());
    if memo.len() >= PEAK_RULES && !memo.contains_key(&rule.key()) {
        memo.clear();
    }
    let runs = memo.entry(rule.key()).or_default();
    if runs.len() < n {
        runs.resize_with(n, || None);
    }
    band_names()[..n.min(64)]
        .iter()
        .zip(runs.iter_mut())
        .map(|(name, run)| {
            let Some(track) = s.data().tracks.get(name) else {
                return 0.0;
            };
            let run = run.get_or_insert_with(|| PeakRun {
                now: Peak::START,
                past: VecDeque::new(),
            });
            band_peak(&track.samples, run, level, caught, &rule, g)
        })
        .collect()
}

/// `bandgains`: for each of bands 0 to n-1 at movie time `g`, how much to
/// lift its readings toward its peak meeting the loudest band's peak: the
/// ratio of the two, at most `lift` (taken as at least 1), raised to `even`
/// (0 to 1: 1 the whole way, 0.5 half of it in decibels' terms, 0 none).
/// Every gain is 1 before any band sounds.
pub(crate) fn band_gains(
    s: &Signals,
    n: usize,
    rule: PeakRule,
    lift: f64,
    even: f64,
    g: f64,
) -> Vec<f64> {
    let peaks = band_peaks(s, n, rule, g);
    let top = peaks.iter().copied().fold(0.0, f64::max);
    let (lift, even) = (lift.max(1.0), even.clamp(0.0, 1.0));
    peaks
        .iter()
        .map(|&p| {
            if top <= 0.0 {
                1.0
            } else if p * lift <= top {
                lift.powf(even)
            } else {
                (top / p).powf(even)
            }
        })
        .collect()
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
        quiet: 0.1,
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
        // With no level at all, an onset counts 0.15 s after it.
        assert_eq!(beats(&s, RULE, 0.1).count, 0);
        assert_eq!(beats(&s, RULE, 0.15).count, 1);
        assert_eq!(beats(&s, RULE, -1.0).count, 0);
    }

    /// A level of 0.1 with a hit to 0.8 for a tenth of a second at `hit`.
    fn quiet_with_a_hit(s: &mut Signals, hit: f64, upto: f64) {
        for k in 0..=(upto * 100.0) as usize {
            let t = k as f64 * 0.01;
            let v = if (hit..hit + 0.1).contains(&t) {
                0.8
            } else {
                0.1
            };
            s.record(audio::LEVEL, t, v);
        }
    }

    #[test]
    fn an_onset_is_a_beat_only_on_an_accent_and_waits_for_its_reading() {
        let mut s = Signals::default();
        quiet_with_a_hit(&mut s, 1.0, 4.0);
        s.push_event(audio::ONSET, 1.0);
        s.push_event(audio::ONSET, 3.0);
        assert_eq!(beats(&s, RULE, 4.0).count, 1);
        // Loud all along: no accent, so no beat.
        let mut flat = Signals::default();
        for k in 0..=400 {
            flat.record(audio::LEVEL, k as f64 * 0.01, 0.8);
        }
        flat.push_event(audio::ONSET, 1.0);
        assert_eq!(beats(&flat, RULE, 4.0).count, 0);
        // Before the first reading is silence (#519): a sound that starts
        // at the first reading rises from it, and one half a second in
        // rises over a second half silent; a second in, no longer.
        let mut late = Signals::default();
        for k in 0..=400 {
            late.record(audio::LEVEL, 2.0 + k as f64 * 0.01, 0.8);
        }
        late.push_event(audio::ONSET, 2.0);
        assert_eq!(beats(&late, RULE, 2.03).last, Some(2.0));
        late.push_event(audio::ONSET, 2.5);
        late.push_event(audio::ONSET, 3.0);
        assert_eq!(beats(&late, RULE, 6.0).count, 2);
        assert_eq!(beats(&late, RULE, 6.0).last, Some(2.5));
        // An onset whose level 30 ms on is not in yet waits.
        let mut live = Signals::default();
        live.record(audio::LEVEL, 0.0, 0.1);
        live.push_event(audio::ONSET, 0.5);
        assert_eq!(beats(&live, RULE, 0.6).count, 0);
        live.record(audio::LEVEL, 0.55, 0.8);
        assert_eq!(beats(&live, RULE, 0.6).count, 1);
        // An accent its own reading shows counts at the onset (#682).
        let mut early = Signals::default();
        quiet_with_a_hit(&mut early, 1.0, 2.0);
        early.push_event(audio::ONSET, 1.0);
        assert_eq!(beats(&early, RULE, 0.99).count, 0);
        assert_eq!(beats(&early, RULE, 1.0).count, 1);
        assert_eq!(beats(&early, RULE, 1.0).last, Some(1.0));
    }

    /// An accent that the reading at its onset does not show yet waits for
    /// the readings after it, up to 30 ms, and counts from the first that
    /// shows it; the beats found are the same however the clock asks.
    #[test]
    fn an_accent_counts_from_the_first_reading_that_shows_it() {
        // The level rises 0.02 at the onset, 0.04 by 10 ms and 0.7 by
        // 20 ms: an accent from 20 ms on.
        let mut s = Signals::default();
        for k in 0..=200 {
            let t = k as f64 * 0.01;
            let v = match k {
                ..100 => 0.1,
                100 => 0.12,
                101 => 0.14,
                _ => 0.8,
            };
            s.record(audio::LEVEL, t, v);
        }
        s.push_event(audio::ONSET, 1.0);
        assert_eq!(beats(&s, RULE, 1.015).count, 0);
        assert_eq!(beats(&s, RULE, 1.02).count, 1);
        assert_eq!(beats(&s, RULE, 1.02).last, Some(1.0));
        // Asked only once, late, the same beat counts from the same time.
        let mut once = s.clone();
        assert_eq!(beats(&once, RULE, 2.0).count, 1);
        assert_eq!(beats(&once, RULE, 1.015).count, 0);
        assert_eq!(beats(&once, RULE, 1.02).count, 1);
        // One that never rises enough in the 30 ms is no beat.
        once = Signals::default();
        for k in 0..=200 {
            once.record(
                audio::LEVEL,
                k as f64 * 0.01,
                if k < 100 { 0.1 } else { 0.14 },
            );
        }
        once.push_event(audio::ONSET, 1.0);
        assert_eq!(beats(&once, RULE, 2.0).count, 0);
    }

    /// An onset between two readings: the look at it reads the reading
    /// after it, so its beat counts from that reading's time (#682), live
    /// and offline alike.
    #[test]
    fn an_accent_between_readings_counts_from_the_reading_it_reads() {
        // Readings every 30 ms: 0.1 up to 0.99, 0.9 from 1.02. The onset
        // at 1.0 reads 0.37 there, an accent, but only from 1.02.
        let mut s = Signals::default();
        for k in 0..=70 {
            let t = k as f64 * 0.03;
            s.record(audio::LEVEL, t, if t < 1.0 { 0.1 } else { 0.9 });
        }
        s.push_event(audio::ONSET, 1.0);
        assert_eq!(beats(&s, RULE, 1.01).count, 0);
        assert_eq!(beats(&s, RULE, 1.02).count, 1);
        assert_eq!(beats(&s, RULE, 1.02).last, Some(1.0));
        let once = s.clone();
        assert_eq!(beats(&once, RULE, 2.0).count, 1);
        assert_eq!(beats(&once, RULE, 1.01).count, 0);
        // Live: the reading at 1.02 not in yet, nothing counts.
        let mut live = Signals::default();
        for k in 0..=33 {
            live.record(audio::LEVEL, k as f64 * 0.03, 0.1);
        }
        live.push_event(audio::ONSET, 1.0);
        assert_eq!(beats(&live, RULE, 1.01).count, 0);
    }

    #[test]
    fn analyzed_beats_win() {
        let mut s = Signals::default();
        kicks_and_hats(&mut s, 4.0);
        s.push_event(audio::BEAT, 1.0);
        s.push_event(audio::BEAT, 2.0);
        assert_eq!(beats(&s, RULE, 2.5).count, 2);
        assert_eq!(beats(&s, RULE, 2.5).last, Some(2.0));
        // Two beats give one interval: no tempo yet.
        assert_eq!(tempo(&beats(&s, RULE, 2.5), 2.5), None);
    }

    /// #330: the producer's beats have a tempo, the median of their last
    /// four intervals, while the last came within two periods.
    #[test]
    fn analyzed_beats_have_a_tempo() {
        let mut s = Signals::default();
        for t in [1.0, 1.5, 2.0, 2.52, 3.0, 3.5] {
            s.push_event(audio::BEAT, t);
        }
        let (bpm, through) = tempo(&beats(&s, RULE, 3.75), 3.75).unwrap();
        assert!((bpm - 120.0).abs() < 1e-9, "{bpm}");
        assert!((through - 0.5).abs() < 1e-9, "{through}");
        // Read at an earlier time, from the beats up to it.
        assert!(tempo(&beats(&s, RULE, 2.1), 2.1).is_some());
        assert_eq!(tempo(&beats(&s, RULE, 1.6), 1.6), None);
        // Two periods with no beat: none followed.
        assert_eq!(tempo(&beats(&s, RULE, 4.6), 4.6), None);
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
            quiet: 0.1,
        };
        assert_eq!(beats(&s, other, 19.9).count, 80);
    }

    #[test]
    fn a_reading_recorded_again_is_judged_again() {
        let mut s = Signals::default();
        quiet_with_a_hit(&mut s, 1.0, 1.05);
        s.push_event(audio::ONSET, 1.0);
        assert_eq!(beats(&s, RULE, 1.05).count, 1);
        // The same moment recorded again, quiet: the onset is not a beat.
        s.record(audio::LEVEL, 1.05, 0.1);
        let mut quiet = s.clone();
        for t in [1.0, 1.01, 1.02, 1.03, 1.04] {
            quiet.record(audio::LEVEL, t, 0.1);
        }
        assert_eq!(beats(&quiet, RULE, 1.05).count, 0);
        let mut other = Signals::default();
        quiet_with_a_hit(&mut other, 1.0, 1.05);
        quiet.extend(other);
        assert_eq!(beats(&quiet, RULE, 1.05).count, 1);
    }

    /// Bands that jump on each beat of `bpm` from `from` to `to` (seconds)
    /// and fall back over 0.2 s, with a softer jump between beats; level
    /// alike; recorded every 10 ms up to `upto`, as a live feed would.
    fn pulse_bands(s: &mut Signals, bpm: f64, from: f64, to: f64, upto: f64) {
        let p = 60.0 / bpm;
        let mut k = 0;
        while k as f64 * 0.01 <= upto + 1e-9 {
            let t = k as f64 * 0.01;
            let (mut v, mut bass) = (0.0, 0.0);
            if (from..to).contains(&t) {
                let ph = ((t - from) / p).fract() * p;
                let off = (((t - from) / p) + 0.5).fract() * p;
                bass = 0.8 * (1.0 - ph / 0.2).max(0.0);
                v = (0.5 + 0.3 * (1.0 - ph / 0.2).max(0.0))
                    .max(0.5 + 0.15 * (1.0 - off / 0.2).max(0.0));
            }
            let bands: Vec<f64> = (0..16)
                .map(|b| if b < 4 { bass.max(v * 0.5) } else { v })
                .collect();
            s.record_bank(audio::BAND, t, &bands);
            s.record(audio::LEVEL, t, v);
            k += 1;
        }
    }

    /// With a gap shorter than the accent's wait, a later accent that shows
    /// at once still counts no sooner than the one before it, so a scan
    /// asked ahead answers an earlier time as a fresh one does.
    #[test]
    fn close_accents_count_in_order() {
        let rule = BeatRule { gap: 0.0, ..RULE };
        let mut s = Signals::default();
        for k in 0..=150 {
            s.record(audio::LEVEL, k as f64 * 0.005, 0.1);
        }
        s.record(audio::LEVEL, 0.75, 0.1);
        for (t, v) in [
            (1.0, 0.1),
            (1.005, 0.8),
            (1.01, 0.1),
            (1.02, 0.8),
            (1.03, 0.8),
            (1.1, 0.8),
        ] {
            s.record(audio::LEVEL, t, v);
        }
        s.push_event(audio::ONSET, 1.0);
        s.push_event(audio::ONSET, 1.005);
        let fresh = s.clone();
        assert_eq!(beats(&s, rule, 1.1).count, 2);
        for g in [1.0, 1.005, 1.01, 1.02, 1.03] {
            assert_eq!(beats(&s, rule, g), beats(&fresh.clone(), rule, g), "at {g}");
        }
    }

    /// A beat the tempo places up to a step after an onset counts at the
    /// onset (#682); one further after, or before the onset, at its place.
    #[test]
    fn a_followed_beat_just_after_an_onset_is_the_onset() {
        let follow = |next: f64| {
            let mut scan = Scan::new(RULE, 16);
            scan.mode = Mode::Follow {
                period: 0.5,
                next,
                misses: 0,
            };
            scan
        };
        let mut scan = follow(1.000012);
        scan.run(None, None, &[1.0], 0.999);
        assert!(scan.beats.is_empty());
        scan.run(None, None, &[1.0], 1.0);
        assert_eq!(scan.beats, vec![(1.0, 0.5, 1.0)]);
        // The next is placed from where the tempo had the beat.
        assert!(matches!(scan.mode, Mode::Placing { last, .. } if last == 1.000012));
        let mut far = follow(1.02);
        far.run(None, None, &[1.0], 1.01);
        assert!(far.beats.is_empty());
        far.run(None, None, &[1.0], 1.02);
        assert_eq!(far.beats, vec![(1.02, 0.5, 1.02)]);
        // An onset the level does not hear yet (its attack a few ms on)
        // leaves the beat at its place, heard there.
        let mut level = Signals::default();
        for k in 0..=100 {
            level.record(audio::LEVEL, k as f64 * 0.01, 0.0);
        }
        level.record(audio::LEVEL, 1.005, 0.8);
        let track = recorded_level(&level);
        let mut attack = follow(1.006);
        attack.run(None, track, &[1.0], 1.0);
        assert!(attack.beats.is_empty());
        attack.run(None, track, &[1.0], 1.006);
        assert_eq!(attack.beats, vec![(1.006, 0.5, 1.006)]);
        let mut before = follow(1.0);
        before.run(None, None, &[1.005], 1.0);
        assert_eq!(before.beats, vec![(1.0, 0.5, 1.0)]);
    }

    #[test]
    fn the_beats_follow_the_tempo_of_the_bands() {
        let mut s = Signals::default();
        pulse_bands(&mut s, 120.0, 0.5, 20.0, 30.0);
        let b = beats(&s, RULE, 20.0);
        // Following within about 3.5 s, then a beat each half second.
        assert!((30..=36).contains(&b.count), "{b:?}");
        assert!((b.period.unwrap() - 0.5).abs() < 0.01, "{b:?}");
        let scan = s.scan_memo.0.lock().unwrap().clone().unwrap();
        let on: Vec<f64> = scan
            .beats
            .iter()
            .map(|b| b.0)
            .filter(|&t| t > 8.0 && t < 20.0)
            .collect();
        for t in &on {
            let off = ((t - 0.5) / 0.5).fract() * 0.5;
            assert!(
                off.min(0.5 - off) < 0.05,
                "a beat at {t} is {off} off the pulse"
            );
        }
        // In the silence after, the beats stop: none is counted where
        // nothing sounds, though the tempo is followed a while longer.
        let later = beats(&s, RULE, 30.0);
        assert_eq!(later.count, b.count, "{later:?}");
    }

    /// #330: the tempo goes on a little after the music stops, and the
    /// beat it would place in the silence is not counted.
    #[test]
    fn no_beat_is_counted_where_nothing_sounds() {
        let mut s = Signals::default();
        pulse_bands(&mut s, 120.0, 0.5, 10.03, 16.0);
        beats(&s, RULE, 16.0);
        let found: Vec<f64> = {
            let m = s.scan_memo.0.lock().unwrap();
            m.as_ref().unwrap().beats.iter().map(|b| b.0).collect()
        };
        assert!(found.len() > 10, "{found:?}");
        let level = s.tracks.get(audio::LEVEL).unwrap();
        for t in &found {
            assert!(level.at(*t) > 0.1, "a beat at {t} in the silence");
        }
        // Every beat the tempo places is judged: a /QuietLevel above
        // anything the music reaches leaves none.
        let deaf = BeatRule { quiet: 0.9, ..RULE };
        let fresh = s.clone();
        assert_eq!(beats(&fresh, deaf, 16.0).count, 0);
        // With no level recorded there is no telling: the beats count.
        let mut bands_only = Signals::default();
        pulse_bands(&mut bands_only, 120.0, 0.5, 10.03, 16.0);
        bands_only.tracks.remove(audio::LEVEL);
        assert!(beats(&bands_only, RULE, 16.0).count >= found.len());
    }

    #[test]
    fn the_beats_live_are_the_beats_offline() {
        let mut whole = Signals::default();
        pulse_bands(&mut whole, 100.0, 0.3, 14.0, 16.0);
        let offline: Vec<f64> = {
            beats(&whole, RULE, 16.0);
            let m = whole.scan_memo.0.lock().unwrap();
            m.as_ref().unwrap().beats.iter().map(|b| b.0).collect()
        };
        // Live: the readings arrive 50 ms late, and a frame every 1/30 s
        // asks.
        let mut live = Signals::default();
        let (mut f, mut counted) = (0, 0);
        loop {
            let g = f as f64 / 30.0;
            if g > 16.0 {
                break;
            }
            let mut part = Signals::default();
            pulse_bands(&mut part, 100.0, 0.3, 14.0, (g - 0.05).max(0.0));
            for (name, track) in part.tracks {
                for &(t, v) in &track.samples {
                    if live
                        .tracks
                        .get(&name)
                        .is_none_or(|tr| tr.samples.last().unwrap().0 < t)
                    {
                        live.record(&name, t, v);
                    }
                }
            }
            let n = beats(&live, RULE, g).count;
            assert!(n >= counted, "the count went down at {g}");
            counted = n;
            f += 1;
        }
        let m = live.scan_memo.0.lock().unwrap();
        let got: Vec<f64> = m.as_ref().unwrap().beats.iter().map(|b| b.0).collect();
        assert_eq!(got, offline);
    }

    /// Live with onsets that arrive late (#682): a beat placed just after an
    /// onset that is not in yet stays where the tempo placed it, so live
    /// and offline beats differ by at most a step, the count never goes
    /// down, and a scan asked again later agrees with a fresh one.
    #[test]
    fn late_onsets_move_a_live_beat_by_at_most_a_step() {
        let (bpm, from, to, end) = (100.0, 0.3, 14.0, 16.0);
        let onset_times: Vec<f64> = (0..)
            .map(|k| from + k as f64 * 60.0 / bpm)
            .take_while(|&t| t < to)
            .collect();
        let mut whole = Signals::default();
        pulse_bands(&mut whole, bpm, from, to, end);
        for &t in &onset_times {
            whole.push_event(audio::ONSET, t);
        }
        beats(&whole, RULE, end);
        let offline: Vec<f64> = {
            let m = whole.scan_memo.0.lock().unwrap();
            m.as_ref().unwrap().beats.iter().map(|b| b.0).collect()
        };
        let mut live = Signals::default();
        let (mut f, mut counted, mut sent) = (0, 0, 0);
        loop {
            let g = f as f64 / 30.0;
            if g > end {
                break;
            }
            let mut part = Signals::default();
            pulse_bands(&mut part, bpm, from, to, (g - 0.05).max(0.0));
            for (name, track) in part.tracks {
                for &(t, v) in &track.samples {
                    if live
                        .tracks
                        .get(&name)
                        .is_none_or(|tr| tr.samples.last().unwrap().0 < t)
                    {
                        live.record(&name, t, v);
                    }
                }
            }
            while sent < onset_times.len() && onset_times[sent] <= g - 0.05 {
                live.push_event(audio::ONSET, onset_times[sent]);
                sent += 1;
            }
            let n = beats(&live, RULE, g).count;
            assert!(n >= counted, "the count went down at {g}");
            counted = n;
            f += 1;
        }
        let got: Vec<f64> = {
            let m = live.scan_memo.0.lock().unwrap();
            m.as_ref().unwrap().beats.iter().map(|b| b.0).collect()
        };
        assert_eq!(got.len(), offline.len());
        for (a, b) in got.iter().zip(&offline) {
            assert!(a >= b && a - b <= STEP + 1e-9, "live {a} offline {b}");
        }
        // Everything in, a fresh scan is the offline one.
        let fresh = live.clone();
        assert_eq!(beats(&fresh, RULE, end).count, offline.len());
        assert_eq!(beats(&fresh, RULE, end).last, offline.last().copied());
    }

    /// A live feed longer than a recorded bank keeps: once the oldest band
    /// readings are let go, the scan goes on from what it remembers, the
    /// count never goes down and the beats stay on the pulse.
    #[test]
    fn the_beats_go_on_when_band_readings_are_let_go() {
        let mut s = Signals::default();
        let cap = Signals::bank_cap(16);
        let rows = cap + cap / 8;
        let p = 0.5;
        let mut last = 0;
        for k in 0..rows {
            let t = k as f64 * 0.01;
            let ph = (t / p).fract() * p;
            let v = 0.5 + 0.4 * (1.0 - ph / 0.2).max(0.0);
            s.record_bank(audio::BAND, t, &[v; 16]);
            s.record(audio::LEVEL, t, v);
            if k % 100 == 99 {
                let b = beats(&s, RULE, t);
                assert!(b.count >= last, "{} after {last} at {t}", b.count);
                last = b.count;
            }
        }
        let first = s.tracks[&bank_name(audio::BAND, 0)].samples[0].0;
        assert!(first > 0.0, "the readings were let go");
        let end = (rows - 1) as f64 * 0.01;
        // About two beats a second all along, the last on the pulse.
        assert!(
            (last as f64 - end * 2.0).abs() < 12.0,
            "{last} beats in {end} s"
        );
        let b = beats(&s, RULE, end);
        let off = (b.last.unwrap() / p).fract() * p;
        assert!(
            off.min(p - off) < 0.03,
            "the last beat is {off} off the pulse"
        );
    }

    /// While following, the tempo is the music's, the phase runs 0 to 1
    /// between beats, and the beat times back are the beats counted.
    #[test]
    fn the_tempo_the_phase_and_the_beats_before() {
        let mut s = Signals::default();
        pulse_bands(&mut s, 120.0, 0.0, 20.0, 20.0);
        let g = 15.25;
        let b = beats(&s, RULE, g);
        let (bpm, u) = tempo(&b, g).expect("a tempo at 15 s");
        assert!((bpm - 120.0).abs() < 2.0, "{bpm}");
        let last = b.last.unwrap();
        assert_eq!(beat_time(&s, RULE, g, 0), Some(last));
        assert!((u - (g - last) * bpm / 60.0).abs() < 1e-9, "{u}");
        let before = beat_time(&s, RULE, g, 1).unwrap();
        assert!((last - before - 0.5).abs() < 0.03, "{before} {last}");
        // The count back matches the count at an earlier time.
        assert_eq!(beats(&s, RULE, before).last, Some(before));
        assert_eq!(beat_time(&s, RULE, g, b.count), None);
        // Well after the music: no tempo.
        assert_eq!(tempo(&beats(&s, RULE, 25.0), 25.0), None);
    }

    #[test]
    fn the_beat_times_back_of_a_producer_are_its_beats() {
        let mut s = Signals::default();
        for t in [1.0, 1.5, 2.0] {
            s.push_event(audio::BEAT, t);
        }
        assert_eq!(beat_time(&s, RULE, 1.7, 0), Some(1.5));
        assert_eq!(beat_time(&s, RULE, 1.7, 1), Some(1.0));
        assert_eq!(beat_time(&s, RULE, 1.7, 2), None);
        assert_eq!(tempo(&beats(&s, RULE, 1.7), 1.7), None);
    }

    const PH: PhaseRule = PhaseRule {
        base: 0.2,
        k: 1.5,
        gate: 0.1,
        hold: 1.5,
    };

    fn level_at(t: f64) -> f64 {
        if (20.0..30.0).contains(&t) {
            0.0
        } else {
            0.5 + 0.3 * (t * 2.1).sin()
        }
    }

    /// Asked frame by frame as the readings arrive, asked once at the end,
    /// asked out of order: the same bits.
    #[test]
    fn the_phase_is_the_same_however_it_is_asked() {
        let mut whole = Signals::default();
        for k in 0..4000 {
            let t = k as f64 * 0.01;
            whole.record(audio::LEVEL, t, level_at(t));
        }
        let mut live = Signals::default();
        let mut frames = Vec::new();
        for k in 0..4000 {
            let t = k as f64 * 0.01;
            live.record(audio::LEVEL, t, level_at(t));
            if k % 3 == 0 {
                let g = t + 0.004;
                frames.push((g, phase(&live, audio::LEVEL, PH, g)));
            }
        }
        for &(g, v) in &frames {
            let fresh = whole.clone();
            assert_eq!(
                phase(&fresh, audio::LEVEL, PH, g).to_bits(),
                v.to_bits(),
                "{g}"
            );
        }
        // Later, then earlier, from the same memo.
        let late = phase(&whole, audio::LEVEL, PH, 39.0);
        for &(g, v) in frames.iter().rev().step_by(37) {
            assert_eq!(
                phase(&whole, audio::LEVEL, PH, g).to_bits(),
                v.to_bits(),
                "{g}"
            );
        }
        assert_eq!(phase(&whole, audio::LEVEL, PH, 39.0), late);
        // It rises, and stops in the quiet: 1.5 s after the last reading
        // above the gate, until the sound is back.
        let at = |g| phase(&whole, audio::LEVEL, PH, g);
        assert!(at(10.0) > at(5.0));
        let stop = at(21.6);
        assert!(stop > at(21.0));
        assert_eq!(at(25.0), stop);
        assert_eq!(at(29.99), stop);
        assert!(at(31.0) > stop);
        // Never backwards.
        assert!(frames.windows(2).all(|w| w[1].1 >= w[0].1));
    }

    /// A live feed whose readings arrive 50 ms late: the phase never steps
    /// back, and lands where the whole file's does once they are in.
    #[test]
    fn a_late_feed_never_steps_the_phase_back() {
        let csv = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../widgets/visualizers/fixture/music.csv"
        ))
        .unwrap();
        let whole = Signals::from_csv(&csv).unwrap();
        let rows = whole.tracks[audio::LEVEL].samples.clone();
        let mut live = Signals::default();
        let (mut next, mut last) = (0, 0.0);
        for f in 0..(45.0 * 30.0) as usize {
            let g = f as f64 / 30.0;
            while next < rows.len() && rows[next].0 <= g - 0.05 {
                live.record(audio::LEVEL, rows[next].0, rows[next].1);
                next += 1;
            }
            let v = phase(&live, audio::LEVEL, PH, g);
            assert!(v >= last, "back from {last} to {v} at {g}");
            last = v;
        }
        let g = rows[next - 1].0;
        assert_eq!(
            phase(&live, audio::LEVEL, PH, g).to_bits(),
            phase(&whole, audio::LEVEL, PH, g).to_bits()
        );
    }

    /// Past the readings a track keeps, the phase goes on from where it
    /// was, as the sum of base + k * v over the readings.
    #[test]
    fn the_phase_goes_on_when_readings_are_let_go() {
        let mut s = Signals::default();
        let n = Signals::MAX_RECORDED + Signals::MAX_RECORDED / 8;
        let mut want = 0.0;
        for k in 0..n {
            let t = k as f64 * 0.01;
            let v = 0.4 + 0.2 * ((k % 7) as f64 / 7.0);
            if k > 0 {
                want += (PH.base + PH.k * (0.4 + 0.2 * (((k - 1) % 7) as f64 / 7.0))) * 0.01;
            }
            s.record(audio::LEVEL, t, v);
            if k % 500 == 0 {
                phase(&s, audio::LEVEL, PH, t);
            }
        }
        let g = (n - 1) as f64 * 0.01;
        assert!(
            s.tracks[audio::LEVEL].samples[0].0 > 0.0,
            "readings were let go"
        );
        let got = phase(&s, audio::LEVEL, PH, g);
        assert!((got - want).abs() < 1e-6 * want, "{got} against {want}");
    }

    /// Readings on a steady grid that arrive in bursts, late by anything
    /// from 0 to 80 ms (Codex, #327): the phase never steps back. And a
    /// value a host sets above the gate keeps it going.
    #[test]
    fn the_phase_holds_its_ground_on_odd_feeds() {
        let r = PhaseRule {
            base: 0.2,
            k: 1.5,
            gate: 0.1,
            hold: 1.5,
        };
        let mut s = Signals::default();
        let (mut next, mut last) = (0usize, 0.0);
        for f in 0..900 {
            let g = f as f64 / 30.0;
            let lag = 0.08 * ((f * 7919 % 13) as f64 / 12.0);
            while (next as f64) * 0.01 <= g - lag {
                let t = next as f64 * 0.01;
                s.record(audio::LEVEL, t, level_at(t));
                next += 1;
            }
            let v = phase(&s, audio::LEVEL, r, g);
            assert!(v >= last, "back from {last} to {v} at {g}");
            last = v;
        }
        let r = PhaseRule {
            base: 1.0,
            k: 0.0,
            ..r
        };
        let mut s = Signals::default();
        s.set("x", 0.5);
        assert!((phase(&s, "x", r, 10.0) - 10.0).abs() < 1e-9);
    }

    /// A hold shorter than the time between readings (#701): each reading
    /// above the gate counts until the next, so steady sound counts whole
    /// under any hold, between readings too, on any grid; the phase never
    /// steps back, live or late, and is the same however it is asked; and
    /// it stops at `quiet_stop`.
    #[test]
    fn a_hold_shorter_than_the_readings_loses_none_of_the_sound() {
        let unit = |hold| PhaseRule {
            base: 0.0,
            k: 1.0,
            gate: 0.1,
            hold,
        };
        let feed = |times: &[f64], v: &dyn Fn(f64) -> f64| {
            let mut s = Signals::default();
            for &t in times {
                s.record(audio::LEVEL, t, v(t));
            }
            s
        };
        let grid: Vec<f64> = (0..=200).map(|k| k as f64 * 0.01).collect();
        // Readings 5 to 15 ms apart, and one every 2 s (longer than the
        // default hold).
        let uneven: Vec<f64> = (0..=200)
            .map(|k| k as f64 * 0.01 + 0.0025 * f64::from(k % 3 - 1))
            .collect();
        let sparse: Vec<f64> = (0..=5).map(|k| f64::from(k) * 2.0).collect();
        for hold in [0.0, 0.005, 0.05, 1.5] {
            for times in [&grid, &uneven, &sparse] {
                let s = feed(times, &|_| 0.8);
                for &g in times {
                    let got = phase(&s, audio::LEVEL, unit(hold), g);
                    let want = 0.8 * (g - times[0]);
                    assert!((got - want).abs() < 1e-9, "hold {hold} at {g}: {got}");
                }
            }
            // Between readings, not a step behind.
            let s = feed(&grid, &|_| 0.8);
            let got = phase(&s, audio::LEVEL, unit(hold), 0.9667);
            assert!((got - 0.8 * 0.9667).abs() < 1e-9, "hold {hold}: {got}");
            // Sound to 1 s, then silence: asked every millisecond while the
            // readings come in 0 to 80 ms late, against the whole feed.
            let v = |t: f64| if t < 0.995 { 0.8 } else { 0.0 };
            let whole = feed(&grid, &v);
            let mut live = Signals::default();
            let (mut next, mut last) = (0, 0.0);
            for f in 0..2000 {
                let g = f64::from(f) * 0.001;
                let lag = 0.08 * f64::from(f * 7919 % 13) / 12.0;
                while next < grid.len() && grid[next] <= g - lag {
                    live.record(audio::LEVEL, grid[next], v(grid[next]));
                    next += 1;
                }
                let got = phase(&live, audio::LEVEL, unit(hold), g);
                assert!(got >= last, "hold {hold}: back from {last} to {got} at {g}");
                last = got;
                let (a, b) = (whole.clone(), phase(&whole, audio::LEVEL, unit(hold), g));
                assert_eq!(
                    b.to_bits(),
                    phase(&a, audio::LEVEL, unit(hold), g).to_bits()
                );
            }
            // It stops a hold after the last sound (0.99), or at the next
            // reading if that is later, and stays there.
            let stop = quiet_stop(&whole, 0.1, hold, 1.9).unwrap();
            assert!((stop - (0.99 + hold.max(0.01))).abs() < 1e-9, "{stop}");
            assert_eq!(
                phase(&whole, audio::LEVEL, unit(hold), 1.9).to_bits(),
                phase(&whole, audio::LEVEL, unit(hold), 2.0).to_bits()
            );
        }
        assert_eq!(quiet_stop(&Signals::default(), 0.1, 1.5, 1.0), None);
    }

    #[test]
    fn quiet_since_is_the_last_reading_above_the_gate() {
        let mut s = Signals::default();
        assert_eq!(quiet_since(&s, 0.1, 1.0), None);
        for k in 0..400 {
            let t = k as f64 * 0.01;
            s.record(audio::LEVEL, t, if t < 2.0 { 0.5 } else { 0.0 });
        }
        assert_eq!(quiet_since(&s, 0.1, 1.0), Some(1.0));
        assert_eq!(quiet_since(&s, 0.1, 3.0), Some(1.99));
        assert_eq!(quiet_since(&s, 0.1, 3.9), Some(1.99));
    }

    /// Level 0.5 in the given spans, 0 elsewhere, read every 10 ms to `to`.
    fn level_spans(spans: &[(f64, f64)], to: f64) -> Signals {
        let mut s = Signals::default();
        let mut k = 0;
        while k as f64 * 0.01 <= to + 1e-9 {
            let t = k as f64 * 0.01;
            let on = spans.iter().any(|&(a, b)| t >= a - 1e-9 && t < b - 1e-9);
            s.record(audio::LEVEL, t, if on { 0.5 } else { 0.0 });
            k += 1;
        }
        s
    }

    #[test]
    fn the_rise_starts_at_the_restart_for_any_d() {
        // Sound to 5 s, quiet from 5.0 (audioquiet from 6.5), back at 6.7:
        // a quiet over by the time the clock had been stopped for 0.2 s.
        let s = level_spans(&[(0.0, 5.0), (6.7, 12.0)], 12.0);
        for d in [0.3, 1.0, 3.0] {
            assert_eq!(rise(&s, 0.1, 1.5, d, 6.6), 0.0, "quiet");
            assert_eq!(
                rise(&s, 0.1, 1.5, d, 6.69),
                0.0,
                "d {d}: the last quiet frame"
            );
            assert_eq!(rise(&s, 0.1, 1.5, d, 6.7), 0.0, "d {d}: at the restart");
            let u = rise(&s, 0.1, 1.5, d, 6.7 + d / 2.0);
            assert!((u - 0.5).abs() < 1e-9, "d {d}: half way {u}");
            assert!(rise(&s, 0.1, 1.5, d, 6.7 + d) > 1.0 - 1e-9, "d {d}");
            assert_eq!(rise(&s, 0.1, 1.5, d, 6.7 + d + 0.5), 1.0);
        }
    }

    #[test]
    fn the_rise_is_1_through_a_dip_shorter_than_the_hold() {
        // Sound with a 1 s dip at 5 to 6 (less than the 1.5 s hold).
        let s = level_spans(&[(0.0, 5.0), (6.0, 20.0)], 20.0);
        for g in [4.9, 5.5, 5.99, 6.0, 6.1, 7.0] {
            assert_eq!(rise(&s, 0.1, 1.5, 3.0, g), 1.0, "at {g}");
        }
        // A gap just over the hold is a quiet: the clock stops too.
        let q = level_spans(&[(0.0, 5.0), (6.52, 20.0)], 20.0);
        assert_eq!(rise(&q, 0.1, 1.5, 3.0, 6.52), 0.0);
        assert!((rise(&q, 0.1, 1.5, 3.0, 7.52) - 1.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn the_rise_starts_with_the_feed_and_waits_for_the_reading() {
        // The sound begins with the feed at 0: 0 there, up to 1 over d.
        let s = level_spans(&[(0.0, 9.0)], 9.0);
        assert_eq!(rise(&s, 0.1, 1.5, 2.0, 0.0), 0.0);
        assert!((rise(&s, 0.1, 1.5, 2.0, 0.5) - 0.25).abs() < 1e-9);
        assert_eq!(rise(&s, 0.1, 1.5, 2.0, 5.0), 1.0);
        // Read between readings the level interpolates toward the next, so
        // it can pass the gate before the reading that does: not yet risen.
        let mut l = Signals::default();
        l.record(audio::LEVEL, 0.0, 0.5);
        l.record(audio::LEVEL, 1.0, 0.0);
        l.record(audio::LEVEL, 4.0, 0.0);
        l.record(audio::LEVEL, 4.1, 0.5);
        l.record(audio::LEVEL, 4.2, 0.5);
        assert!(!quiet(&l, 0.1, 1.5, 4.09), "it reads above the gate early");
        assert_eq!(rise(&l, 0.1, 1.5, 1.0, 4.09), 0.0);
        assert!((rise(&l, 0.1, 1.5, 1.0, 4.2) - 0.1).abs() < 1e-9);
        // A feed that ends on sound: its last level stands, and so does the
        // rise (it does not fall to 0 once the hold has passed).
        let e = level_spans(&[(0.0, 10.01)], 10.0);
        for g in [5.0, 10.0, 11.4, 11.51, 12.0, 30.0] {
            assert_eq!(rise(&e, 0.1, 1.5, 0.3, g), 1.0, "at {g}");
        }
        // A level a host sets stands heard.
        let mut h = Signals::default();
        h.set(audio::LEVEL, 0.5);
        assert_eq!(rise(&h, 0.1, 1.5, 1.0, 3.0), 1.0);
        h.set(audio::LEVEL, 0.0);
        assert_eq!(rise(&h, 0.1, 1.5, 1.0, 3.0), 0.0);
        assert_eq!(rise(&Signals::default(), 0.1, 1.5, 1.0, 3.0), 0.0);
    }

    /// Feeds of `n` readings, 0.8 or 0 in runs of 1 to 6, on an even, an
    /// uneven and a sparse grid.
    fn on_and_off(n: usize) -> Vec<Vec<(f64, f64)>> {
        let mut seed = 7_u32;
        let mut next = |m: u32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 16) % m
        };
        [[0.01, 0.01, 0.01], [0.01, 0.003, 0.025], [2.0, 2.0, 2.0]]
            .iter()
            .map(|gaps| {
                let (mut t, mut on, mut left) = (0.0, true, 6);
                (0..n)
                    .map(|k| {
                        if left == 0 {
                            (on, left) = (!on, 1 + next(6));
                        }
                        left -= 1;
                        t += gaps[k % 3];
                        (t, if on { 0.8 } else { 0.0 })
                    })
                    .collect()
            })
            .collect()
    }

    /// `audiorise` under any hold (#802), against the plain rule: each
    /// reading above the gate is heard for the hold and until the next
    /// reading, and the rise counts from where the heard stretch began, at
    /// readings and between them. It is above 0 just where `audiophase`
    /// moves.
    #[test]
    fn the_rise_counts_from_the_start_of_the_heard_stretch_under_any_hold() {
        for feed in on_and_off(300) {
            let mut s = Signals::default();
            for &(t, v) in &feed {
                s.record(audio::LEVEL, t, v);
            }
            // (Holds that end at no time asked for, so rounding decides nothing.)
            for hold in [0.0, 0.0047, 0.0523, 1.5003] {
                // The heard stretches.
                let mut heard: Vec<(f64, f64)> = Vec::new();
                for (j, &(t, _)) in feed.iter().enumerate().filter(|(_, x)| x.1 > 0.1) {
                    let next = feed.get(j + 1).map_or(f64::INFINITY, |x| x.0);
                    let end = next.max(t + hold);
                    match heard.last_mut() {
                        Some(h) if t <= h.1 + 1e-9 => h.1 = h.1.max(end),
                        _ => heard.push((t, end)),
                    }
                }
                let clock = PhaseRule {
                    base: 1.0,
                    k: 0.0,
                    gate: 0.1,
                    hold,
                };
                for w in feed.windows(2) {
                    for share in [0.0, 0.3, 0.9, 0.97] {
                        let g = w[0].0 + share * (w[1].0 - w[0].0);
                        for d in [0.004, 0.3, 5.0] {
                            let want = heard
                                .iter()
                                .find(|h| h.0 <= g && g < h.1)
                                .map_or(0.0, |h| ((g - h.0) / d).min(1.0));
                            let got = rise(&s, 0.1, hold, d, g);
                            assert!(
                                (got - want).abs() < 1e-6,
                                "hold {hold}, d {d}, at {g}: {got}, not {want}"
                            );
                        }
                    }
                    let moved = phase(&s, audio::LEVEL, clock, w[1].0)
                        - phase(&s, audio::LEVEL, clock, w[0].0);
                    let after = w[0].0 + 1e-5;
                    assert_eq!(
                        moved > 1e-5,
                        rise(&s, 0.1, hold, 0.3, after) > 0.0,
                        "hold {hold}, at {after}"
                    );
                }
            }
        }
    }

    #[test]
    fn steady_sound_is_risen_between_readings_that_lean_to_a_quiet_one() {
        let mut s = Signals::default();
        for k in 0..=20 {
            s.record(
                audio::LEVEL,
                k as f64 * 0.1,
                if k <= 10 { 0.8 } else { 0.0 },
            );
        }
        // The level read at 1.09 is under the gate: quiet, with no hold,
        // but the reading at 1.0 is heard until 1.1.
        assert!(quiet(&s, 0.1, 0.0, 1.09));
        assert_eq!(rise(&s, 0.1, 0.0, 0.3, 1.09), 1.0);
        assert_eq!(rise(&s, 0.1, 0.0, 0.3, 1.1), 0.0);
    }

    #[test]
    fn an_earlier_time_is_answered_from_the_beats_found() {
        let mut s = Signals::default();
        pulse_bands(&mut s, 120.0, 0.5, 12.0, 12.0);
        let late = beats(&s, RULE, 12.0);
        for k in 0..120 {
            let g = k as f64 * 0.1;
            let fresh = s.clone();
            assert_eq!(beats(&s, RULE, g), beats(&fresh, RULE, g), "at {g}");
        }
        assert_eq!(beats(&s, RULE, 12.0), late);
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

    const PEAKS: PeakRule = PeakRule {
        fall: 0.1,
        gate: 0.1,
        hold: 1.5,
    };

    /// Band 0 loud (0.8) up to 1 s, band 1 at 0.2 throughout, band 2
    /// silent, and the level 0.6 up to `heard` then 0: rows every 10 ms to
    /// `upto`, recorded a row at a time, bands then level, as a live host.
    fn two_bands(s: &mut Signals, heard: f64, upto: f64) {
        for k in 0..=(upto * 100.0).round() as usize {
            let t = k as f64 * 0.01;
            s.record_bank(
                audio::BAND,
                t,
                &[if t <= 1.0 { 0.8 } else { 0.0 }, 0.2, 0.0],
            );
            s.record(audio::LEVEL, t, if t <= heard { 0.6 } else { 0.0 });
        }
    }

    #[test]
    fn a_peak_rises_at_once_and_falls_only_while_heard() {
        let mut s = Signals::default();
        two_bands(&mut s, 5.0, 10.0);
        let peak = |g: f64| band_peaks(&s, 1, PEAKS, g)[0];
        assert_eq!(peak(-1.0), 0.0);
        assert_eq!(peak(0.0), 0.8);
        assert!((peak(3.0) - 0.6).abs() < 1e-9, "{}", peak(3.0));
        // Heard to 5 s and for the 1.5 s hold after: falls to 6.5 s, then stands.
        assert!((peak(6.5) - 0.25).abs() < 0.011, "{}", peak(6.5));
        assert_eq!(peak(7.0), peak(10.0));
        // The gains: band 0 is the loudest; band 2 never sounded.
        let g = band_gains(&s, 3, PEAKS, 4.0, 1.0, 0.5);
        assert_eq!(g[0], 1.0);
        assert!((g[1] - 4.0).abs() < 1e-9, "{g:?}");
        assert_eq!(g[2], 4.0);
        let g = band_gains(&s, 3, PEAKS, 4.0, 1.0, 9.0);
        assert_eq!(g[0], 1.0);
        assert!((g[1] - peak(9.0) / 0.2).abs() < 1e-9, "{g:?}");
        assert!(
            band_gains(&Signals::default(), 3, PEAKS, 4.0, 1.0, 1.0)
                .iter()
                .all(|g| *g == 1.0)
        );
        // A hold of 0 still hears steady sound: each loud reading until the next.
        let no_hold = PeakRule { hold: 0.0, ..PEAKS };
        let p = band_peaks(&s, 1, no_hold, 3.0)[0];
        assert!((p - 0.6).abs() < 1e-9, "{p}");
        assert!((band_peaks(&s, 1, no_hold, 9.0)[0] - (0.8 - 0.1 * 4.01)).abs() < 0.011);
        // No level at all: nothing is heard, so a peak never falls.
        let mut none = Signals::default();
        none.record(&bank_name(audio::BAND, 0), 0.0, 0.5);
        none.record(&bank_name(audio::BAND, 0), 9.0, 0.1);
        assert_eq!(band_peaks(&none, 1, PEAKS, 9.0), vec![0.5]);
    }

    /// A peak falls through all the sound that is heard whatever the hold,
    /// with the bands read as often as the level or less often, on an even
    /// grid or not (#802), live or not.
    #[test]
    fn a_peak_falls_through_steady_sound_under_any_hold() {
        for gaps in [[0.01, 0.01, 0.01], [0.01, 0.003, 0.025]] {
            for (every, hold) in [1, 5]
                .into_iter()
                .flat_map(|e| [0.0, 0.005, 0.05, 1.5].map(|h| (e, h)))
            {
                let rule = PeakRule { hold, ..PEAKS };
                let mut s = Signals::default();
                // Loud for 100 readings, then quiet.
                let (mut t, mut last, mut end) = (0.0, 0.0, f64::INFINITY);
                for k in 0..400 {
                    if k % every == 0 {
                        let v = if k == 0 { 0.8 } else { 0.0 };
                        s.record(&bank_name(audio::BAND, 0), t, v);
                    }
                    s.record(audio::LEVEL, t, if k < 100 { 0.6 } else { 0.0 });
                    if k < 100 {
                        last = t;
                    } else if k == 100 {
                        end = t.max(last + hold);
                    }
                    if k % every == 0 {
                        let want = 0.8 - 0.1 * t.min(end);
                        let got = band_peaks(&s, 1, rule, t)[0];
                        assert!(
                            (got - want).abs() < 1e-9,
                            "every {every}, hold {hold}, at {t}: {got}, not {want}"
                        );
                        assert_eq!(got, band_peaks(&s.clone(), 1, rule, t)[0]);
                    }
                    t += gaps[k % 3];
                }
            }
        }
    }

    #[test]
    fn the_remembered_peak_answers_as_a_fresh_one_live_or_not() {
        for hold in [0.0, 0.005, 1.5] {
            let rule = PeakRule { hold, ..PEAKS };
            let mut whole = Signals::default();
            two_bands(&mut whole, 4.0, 8.0);
            let mut times: Vec<f64> = (0..160).map(|k| k as f64 * 0.05 + 0.003).collect();
            times.extend((0..160).rev().map(|k| k as f64 * 0.05));
            for &g in &times {
                let fresh = whole.clone();
                let a = band_gains(&whole, 3, rule, 4.0, 1.0, g);
                assert_eq!(a, band_gains(&fresh, 3, rule, 4.0, 1.0, g), "at {g}");
            }
            // Live: rows arrive 50 ms late, and a frame may land between a
            // row's bands and its level. Each frame answers as the whole file.
            let mut live = Signals::default();
            let mut row = 0;
            for f in 0..240 {
                let g = f as f64 / 30.0;
                while (row as f64) * 0.01 <= g - 0.05 {
                    let t = row as f64 * 0.01;
                    live.record_bank(
                        audio::BAND,
                        t,
                        &[if t <= 1.0 { 0.8 } else { 0.0 }, 0.2, 0.0],
                    );
                    if f % 3 != 0 || (row as f64 + 1.0) * 0.01 <= g - 0.05 {
                        live.record(audio::LEVEL, t, if t <= 4.0 { 0.6 } else { 0.0 });
                    } else {
                        // A frame between this row's bands and its level.
                        let want = band_gains(&whole.clone(), 3, rule, 4.0, 1.0, t);
                        assert_eq!(
                            band_gains(&live, 3, rule, 4.0, 1.0, g),
                            want,
                            "frame {f}, row {t}"
                        );
                        live.record(audio::LEVEL, t, if t <= 4.0 { 0.6 } else { 0.0 });
                    }
                    row += 1;
                }
                let last = (row as f64 - 1.0) * 0.01;
                let want = band_gains(&whole.clone(), 3, rule, 4.0, 1.0, last);
                assert_eq!(band_gains(&live, 3, rule, 4.0, 1.0, g), want, "frame {f}");
            }
        }
    }
}
