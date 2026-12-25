//! The analyzer's beat track, `audio.beat` (#193): where the beats of the
//! music's tempo fall, found from the onset rule's frames
//! ([`crate::analyze`], `docs/audio.md`, "Beats").
//!
//! - **Envelope.** For each 10 ms frame, how much the sound rose: the
//!   onset rule's flux above its mean over the second around it, plus the
//!   bass's rise in amplitude, each against its own mean over the 8 s
//!   around it. The bass is what tells the beat from the off-beat: a hat
//!   rises in more bands than a kick, so on flux alone the beats of a
//!   four-on-the-floor track fall on its hats.
//! - **Tempo.** Every quarter second, the autocorrelation of the 6 s of
//!   envelope around it, at periods of 60 to 200 beats a minute (and at
//!   two and four times each), weighed towards 120: the live beat rule's
//!   range and favourite (`psanim`'s `listen.rs`). The path through those
//!   that scores best in all, where a small change of tempo costs a
//!   little, a jump more, a jump to twice or half the tempo most, and "no
//!   beat" is a state of its own. Where nothing rises, in a held chord,
//!   the window sees only the edge of the music beside it, too short for
//!   the long periods, so it is given little say.
//! - **Beats.** Over each stretch with a tempo, the beats that score best
//!   in all (dynamic programming, after Ellis 2007): each on a strong
//!   frame, each a period after the last. A beat a frame from an onset is
//!   put on it, so a film sees one moment, not two.
//!
//! Two seconds of silence, or the ends of the sound, hold no beats; a
//! shorter rest keeps them, as music counts through its rests. No random
//! numbers, no threads, ties to the earlier choice: the same sound gives
//! the same beats.

use std::ops::Range;

use psanim::audio;

/// The tempos tried, in beats a minute, and the one favoured, with the
/// favour's spread in octaves.
const SLOWEST: f64 = 60.0;
const FASTEST: f64 = 200.0;
const FAVOURED: f64 = 120.0;
const FAVOUR_OCTAVES: f64 = 1.0;
/// How many, evenly in log tempo: 1% apart.
const TEMPOS: usize = 121;

/// The tempo's window and how often it is looked for, in seconds.
const WINDOW: f64 = 6.0;
const EVERY: f64 = 0.25;
/// What "no beat" scores each time. A clear beat scores 0.4 to 0.9, Maple
/// Leaf Rag's piano 0.12 to 0.45, noise and speech under it on the whole.
const NO_BEAT: f64 = 0.1;
/// What a change of tempo costs: this for each step of [`TEMPOS`], up to
/// [`NEAR`] of them, else (and to or from no beat) a jump.
const STEP_COST: f64 = 0.02;
const NEAR: usize = 6;
const JUMP_COST: f64 = 1.5;
/// What a jump to twice or half the tempo costs: music seldom does that,
/// and the two are easily taken for each other. As much as stopping and
/// starting again, the dearest a jump can be.
const OCTAVE_COST: f64 = 2.0 * JUMP_COST;
/// A window counts in full when the envelope this many seconds around its
/// middle is at least half its mean, and in proportion below that.
const HERE: f64 = 1.0;

/// The bands below this are the bass, and its rise's weight beside the
/// flux's.
const BASS_HZ: f64 = 180.0;
const BASS_WEIGHT: f64 = 1.0;
/// The least the flux must rise above its mean, and the bass (as a share
/// of its level) above the frame before: under these is a steady sound's
/// ripple. A third of the onset rule's floor; about 1 dB.
const FLUX_RIPPLE: f64 = audio::ONSET_FLOOR / 3.0;
const BASS_RIPPLE: f64 = 0.1;
/// The least mean the bass's rise is held against, in amplitude.
const BASS_FLOOR: f64 = 0.002;

/// How much a beat off its time costs: this times the square of how far,
/// in octaves of the period.
const TIGHT: f64 = 100.0;
/// A beat's period is the tempo at it, or this many seconds before or
/// after: the tempo's window cannot say to the beat where a tempo changed.
const REACH: f64 = 1.5;
/// A beat this near an onset is put on it, in seconds: a frame away, as
/// an onset may be timed from the frame before its own.
const SNAP: f64 = 0.015;
/// Silence this long holds no beats, in seconds.
pub const REST: f64 = 2.0;
/// The first and last beats of a stretch must rise at least this share of
/// what its beats do, and a stretch must have this many.
const EDGE_SHARE: f64 = 0.4;
const FEWEST: usize = 4;

/// The mean of `x` over `half` frames either side of each.
fn mean_around(x: &[f64], half: usize) -> Vec<f64> {
    let mut sum = Vec::with_capacity(x.len() + 1);
    let mut s = 0.0;
    sum.push(s);
    for v in x {
        s += v;
        sum.push(s);
    }
    (0..x.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(x.len()));
            (sum[b] - sum[a]) / (b - a) as f64
        })
        .collect()
}

/// How much the sound rose in each frame, about 1 to 5 where it did.
fn envelope(bands: &[Vec<f64>], flux: &[f64], per_second: f64) -> Vec<f64> {
    let edges = audio::band_edges(audio::ONSET_BANDS);
    let low = (0..audio::ONSET_BANDS)
        .take_while(|&k| edges[k + 1] <= BASS_HZ)
        .count();
    let near = mean_around(flux, (0.5 * per_second) as usize);
    let all: Vec<f64> = flux
        .iter()
        .zip(&near)
        .map(|(f, m)| (f - m - FLUX_RIPPLE).max(0.0))
        .collect();
    let mut before = 0.0;
    let bass: Vec<f64> = bands
        .iter()
        .map(|b| {
            let now: f64 = b[..low].iter().sum();
            let rise = ((1.0 - BASS_RIPPLE) * now - before).max(0.0);
            before = now;
            rise
        })
        .collect();
    let far = (4.0 * per_second) as usize;
    let (of_all, of_bass) = (mean_around(&all, far), mean_around(&bass, far));
    let raw: Vec<f64> = (0..flux.len())
        .map(|i| {
            let v = all[i] / of_all[i].max(FLUX_RIPPLE)
                + BASS_WEIGHT * bass[i] / of_bass[i].max(BASS_FLOOR);
            v.min(30.0).sqrt()
        })
        .collect();
    // Two frames either side, so a beat played a little early or late still
    // counts towards the tempo.
    const BLUR: [f64; 5] = [0.25, 0.7, 1.0, 0.7, 0.25];
    (0..raw.len())
        .map(|i| {
            BLUR.iter()
                .enumerate()
                .filter_map(|(k, w)| Some(w * raw.get((i + k).checked_sub(2)?)?))
                .sum()
        })
        .collect()
}

/// The runs of silent frames (every band under the floor) that hold no
/// beats: [`REST`] or longer, and those at either end.
pub fn silences(bands: &[Vec<f64>], per_second: f64) -> Vec<Range<usize>> {
    let n = bands.len();
    let quiet = |i: usize| bands[i].iter().all(|&a| audio::scale(a) <= 0.0);
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let from = i;
        while i < n && quiet(i) {
            i += 1;
        }
        let ends = from == 0 || i == n;
        if i > from && (ends || (i - from) as f64 >= REST * per_second) {
            out.push(from..i);
        }
        i += 1;
    }
    out
}

/// Whether each frame is in one of the [`silences`].
fn rests(bands: &[Vec<f64>], per_second: f64) -> Vec<bool> {
    let mut out = vec![false; bands.len()];
    for s in silences(bands, per_second) {
        out[s].fill(true);
    }
    out
}

/// The beat's period in frames at every `every`th frame, or none.
fn tempos(
    envelope: &[f64],
    rest: &[bool],
    per_second: f64,
    every: usize,
    stopped: &dyn Fn() -> bool,
) -> Vec<Option<f64>> {
    let periods: Vec<f64> = (0..TEMPOS)
        .map(|k| {
            let bpm = SLOWEST * (FASTEST / SLOWEST).powf(k as f64 / (TEMPOS - 1) as f64);
            60.0 * per_second / bpm
        })
        .collect();
    let favour: Vec<f64> = periods
        .iter()
        .map(|p| {
            let octaves = (60.0 * per_second / p / FAVOURED).log2() / FAVOUR_OCTAVES;
            (-0.5 * octaves * octaves).exp()
        })
        .collect();
    let octave = ((TEMPOS - 1) as f64 / (FASTEST / SLOWEST).log2()).round() as usize;
    let half = (WINDOW / 2.0 * per_second).round() as usize;
    let here = mean_around(envelope, (HERE * per_second) as usize);
    let lags = (4.0 * periods[0]).ceil() as usize + 2;
    // A lag needs a second of sound to compare.
    let least = per_second as usize;
    let score = |at: usize| -> Vec<f64> {
        if rest[at] {
            // Says nothing either way: the tempo goes on through it.
            return vec![NO_BEAT; TEMPOS];
        }
        let x = &envelope[at.saturating_sub(half)..(at + half).min(envelope.len())];
        let n = x.len();
        let mean = x.iter().sum::<f64>() / n as f64;
        let say = (2.0 * here[at] / (mean + f64::EPSILON)).min(1.0);
        let x: Vec<f64> = x.iter().map(|v| v - mean).collect();
        let variance = x.iter().map(|v| v * v).sum::<f64>() / n as f64 + f64::EPSILON;
        let alike: Vec<f64> = (0..lags)
            .map(|lag| {
                if lag + least >= n {
                    return 0.0;
                }
                let s: f64 = x[lag..].iter().zip(&x).map(|(a, b)| a * b).sum();
                s / (n - lag) as f64 / variance
            })
            .collect();
        let at = |lag: f64| {
            let (i, f) = (lag as usize, lag.fract());
            alike[i] * (1.0 - f) + alike[i + 1] * f
        };
        periods
            .iter()
            .zip(&favour)
            .map(|(p, w)| say * w * (0.5 * at(*p) + 0.25 * at(2.0 * p) + 0.25 * at(4.0 * p)))
            .collect()
    };
    // The best path (Viterbi); state TEMPOS is no beat.
    let mut best = score(0);
    best.push(NO_BEAT);
    let mut from: Vec<Vec<u8>> = Vec::new();
    for at in (every..envelope.len()).step_by(every) {
        if stopped() {
            break;
        }
        let top = highest(&best);
        let jump = best[top] - JUMP_COST;
        let (mut next, mut came) = (Vec::new(), Vec::new());
        for (k, s) in score(at).into_iter().enumerate() {
            let (mut v, mut j) = (best[k], k);
            let low = k.saturating_sub(NEAR);
            for (i, b) in (low..).zip(&best[low..(k + NEAR + 1).min(TEMPOS)]) {
                let w = b - STEP_COST * i.abs_diff(k) as f64;
                if w > v {
                    (v, j) = (w, i);
                }
            }
            // Twice or half the tempo, to 4% or so.
            let twice = top < TEMPOS && k.abs_diff(top).abs_diff(octave) <= 4;
            let jump = if twice { best[top] - OCTAVE_COST } else { jump };
            if jump > v {
                (v, j) = (jump, top);
            }
            next.push(v + s);
            came.push(j as u8);
        }
        let stay = best[TEMPOS];
        next.push(stay.max(jump) + NO_BEAT);
        came.push(if jump > stay { top } else { TEMPOS } as u8);
        best = next;
        from.push(came);
    }
    let mut k = highest(&best);
    let mut path = vec![k];
    for came in from.iter().rev() {
        k = usize::from(came[k]);
        path.push(k);
    }
    path.reverse();
    path.into_iter().map(|k| periods.get(k).copied()).collect()
}

/// The index of the highest, the first of equals.
fn highest(v: &[f64]) -> usize {
    (0..v.len()).fold(0, |b, i| if v[i] > v[b] { i } else { b })
}

/// The beats of one stretch of `envelope`, as frames in it: `period(i)` is
/// the beat's length at frame `i`, in frames.
fn follow(envelope: &[f64], per_second: f64, period: impl Fn(usize) -> f64) -> Vec<usize> {
    let n = envelope.len();
    let mean = envelope.iter().sum::<f64>() / n as f64;
    let spread = envelope.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64;
    let spread = spread.sqrt().max(1e-9);
    let reach = (REACH * per_second) as usize;
    let mut total = vec![0.0; n];
    let mut from: Vec<Option<usize>> = vec![None; n];
    for i in 0..n {
        let p = period(i);
        let around = [
            p,
            period(i.saturating_sub(reach)),
            period((i + reach).min(n - 1)),
        ];
        let (mut best, mut at) = (0.0, None);
        for gap in ((0.5 * p) as usize).max(1)..=((2.0 * p) as usize).min(i) {
            let off = around
                .iter()
                .map(|p| (gap as f64 / p).log2().abs())
                .fold(f64::MAX, f64::min);
            let v = total[i - gap] - TIGHT * off * off;
            if v > best {
                (best, at) = (v, Some(i - gap));
            }
        }
        total[i] = best + envelope[i] / spread;
        from[i] = at;
    }
    // The last beat: the best end in the last period.
    let tail = n.saturating_sub(period(n - 1) as usize + 1);
    let mut beats: Vec<usize> =
        std::iter::successors(Some(tail + highest(&total[tail..])), |&i| from[i]).collect();
    beats.reverse();
    // No beats before the music starts or after it stops.
    let rise = |i: usize| {
        envelope[i.saturating_sub(3)..(i + 4).min(n)]
            .iter()
            .copied()
            .fold(0.0, f64::max)
    };
    let least = EDGE_SHARE * beats.iter().map(|&i| rise(i)).sum::<f64>() / beats.len() as f64;
    let first = beats.iter().position(|&i| rise(i) >= least);
    let last = beats.iter().rposition(|&i| rise(i) >= least);
    match (first, last) {
        (Some(a), Some(b)) if b + 1 - a >= FEWEST => beats[a..=b].to_vec(),
        _ => Vec::new(),
    }
}

/// The beats, in seconds: from the onset rule's `bands` and `flux`, one a
/// frame of `hop` samples at `rate`, and its `onsets`. None where there is
/// no clear beat. Cut short once `stopped` (Ctrl-C) is up.
pub fn beats(
    bands: &[Vec<f64>],
    flux: &[f64],
    onsets: &[f64],
    hop: usize,
    rate: u32,
    stopped: &dyn Fn() -> bool,
) -> Vec<f64> {
    let n = flux.len();
    if n == 0 {
        return Vec::new();
    }
    let per_second = f64::from(rate) / hop as f64;
    let every = (EVERY * per_second).round() as usize;
    let envelope = envelope(bands, flux, per_second);
    let rest = rests(bands, per_second);
    let tempo = tempos(&envelope, &rest, per_second, every, stopped);
    let period = |i: usize| {
        let k = ((i + every / 2) / every).min(tempo.len() - 1);
        tempo[k].filter(|_| !rest[i])
    };
    let mut out: Vec<f64> = Vec::new();
    let mut i = 0;
    while i < n {
        let from = i;
        while i < n && period(i).is_some() {
            i += 1;
        }
        if i > from && !stopped() {
            let found = follow(&envelope[from..i], per_second, |j| {
                period(from + j).expect("a tempo all through the stretch")
            });
            for f in found {
                let t = ((from + f) * hop) as f64 / f64::from(rate);
                let on = onsets.partition_point(|&o| o < t);
                let near = onsets[on.saturating_sub(1)..(on + 1).min(onsets.len())]
                    .iter()
                    .copied()
                    .filter(|o| (o - t).abs() <= SNAP)
                    .min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs()));
                out.push(near.unwrap_or(t));
            }
        }
        i += 1;
    }
    out
}
