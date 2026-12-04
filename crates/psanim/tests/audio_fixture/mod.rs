//! The audio contract's fixture (#190, `docs/audio.md`): two sounds every
//! producer of audio signals is held to, the tolerances it is held to,
//! and a reference producer that shows the tolerances can be met.
//!
//! - [`sweep`]: a sine gliding from 40 Hz to 16 kHz at an even pace in
//!   log frequency, so it crosses the bands one by one at an even pace.
//! - [`clicks`]: a 120 bpm click, a short decaying 1 kHz burst on each beat.
//!
//! The command line's analyzer (#192) uses this module from its own tests
//! (`#[path]`); [`wav`] writes either sound as a WAV file for producers in
//! other languages (the macOS host, the browser).
//!
//! The reference producer is in test code on purpose: the engine reads
//! numbers and never analyses sound.

#![allow(dead_code)]

use psanim::audio;

/// The fixture's sample rate.
pub const RATE: u32 = 48_000;

/// The sweep's length in seconds: one second per default band.
pub const SWEEP_SECONDS: f64 = 16.0;

/// The fixtures' amplitude: half of full scale, -6 dB, which reads
/// `audio::scale(0.5)`, 0.9.
pub const AMPLITUDE: f64 = 0.5;

/// The click's tempo.
pub const BPM: f64 = 120.0;

/// When the first click sounds, and how many there are.
pub const FIRST_CLICK: f64 = 0.25;
pub const CLICKS: usize = 16;

// --- Tolerances: what every producer is held to ---

/// Silence reads exactly 0 everywhere and gives no onset.
pub const SILENCE: f64 = 0.0;

/// A steady sine: `audio.level` within this of `scale(amplitude)`.
pub const LEVEL_TOLERANCE: f64 = 0.03;

/// A steady sine at a band's centre: that band within this of
/// `scale(amplitude)`, and the loudest band.
pub const BAND_TOLERANCE: f64 = 0.05;

/// A steady sine at a band's centre: bands two or more away read at least
/// this much lower (12 dB on the 60 dB scale).
pub const BAND_SEPARATION: f64 = 0.2;

/// The sweep: the loudest band at each row is the band of the frequency
/// sounding at the row's time, or a neighbour; it never goes back; it
/// visits every band; and each band is the loudest for
/// `SWEEP_SECONDS / bands` seconds, within this fraction.
pub const SWEEP_DWELL_TOLERANCE: f64 = 0.25;

/// The click: one onset per click, within this many seconds of it, and no
/// other.
pub const ONSET_TOLERANCE: f64 = 0.02;

// --- The sounds ---

/// The frequency the sweep sounds at time `t`.
pub fn sweep_hz(t: f64) -> f64 {
    let ratio = audio::BAND_HIGH_HZ / audio::BAND_LOW_HZ;
    audio::BAND_LOW_HZ * ratio.powf(t / SWEEP_SECONDS)
}

/// The sweep at `rate`: an exponential (log-even) chirp, 40 Hz at 0 to
/// 16 kHz at [`SWEEP_SECONDS`].
pub fn sweep(rate: u32) -> Vec<f32> {
    let k = (audio::BAND_HIGH_HZ / audio::BAND_LOW_HZ).ln() / SWEEP_SECONDS;
    let n = (SWEEP_SECONDS * rate as f64) as usize;
    (0..n)
        .map(|i| {
            let t = i as f64 / rate as f64;
            // The phase is the integral of the frequency.
            let phase = std::f64::consts::TAU * audio::BAND_LOW_HZ * ((k * t).exp() - 1.0) / k;
            (AMPLITUDE * phase.sin()) as f32
        })
        .collect()
}

/// The times of the clicks.
pub fn click_times() -> Vec<f64> {
    (0..CLICKS)
        .map(|k| FIRST_CLICK + k as f64 * 60.0 / BPM)
        .collect()
}

/// The click at `rate`: on each beat a 1 kHz burst whose envelope decays
/// by 60 dB in 30 ms, silence between; it lasts one beat past the last.
pub fn clicks(rate: u32) -> Vec<f32> {
    let seconds = FIRST_CLICK + CLICKS as f64 * 60.0 / BPM;
    let mut out = vec![0f32; (seconds * rate as f64) as usize];
    for c in click_times() {
        let start = (c * rate as f64).round() as usize;
        for j in 0..(0.03 * rate as f64) as usize {
            let t = j as f64 / rate as f64;
            let env = (-t / 0.03 * (1000f64).ln()).exp();
            out[start + j] = (AMPLITUDE * env * (std::f64::consts::TAU * 1000.0 * t).sin()) as f32;
        }
    }
    out
}

/// A steady sine of `hz` at `amplitude`, `seconds` long.
pub fn tone(rate: u32, hz: f64, amplitude: f64, seconds: f64) -> Vec<f32> {
    (0..(seconds * rate as f64) as usize)
        .map(|i| (amplitude * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32)
        .collect()
}

/// A mono 16-bit PCM WAV file of `samples`.
pub fn wav(samples: &[f32], rate: u32) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(44 + data as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

// --- A reference producer ---

/// The analysis window a producer chose: the contract fixes what a sound
/// reads, not how a producer windows it.
#[derive(Clone, Copy, Debug)]
pub enum Window {
    Hann,
    Blackman,
}

impl Window {
    fn weights(self, n: usize) -> Vec<f64> {
        let tau = std::f64::consts::TAU;
        (0..n)
            .map(|i| {
                let x = i as f64 / n as f64;
                match self {
                    Window::Hann => 0.5 - 0.5 * (tau * x).cos(),
                    Window::Blackman => 0.42 - 0.5 * (tau * x).cos() + 0.08 * (2.0 * tau * x).cos(),
                }
            })
            .collect()
    }
}

/// One row of signals, at the centre of its window.
#[derive(Clone, Debug)]
pub struct Row {
    pub t: f64,
    pub level: f64,
    pub bands: Vec<f64>,
}

/// What a producer gives for a sound: rows at [`audio::ROWS_PER_SECOND`],
/// and the onset times.
#[derive(Clone, Debug)]
pub struct Analysis {
    pub rows: Vec<Row>,
    pub onsets: Vec<f64>,
}

/// In-place radix-2 FFT of `re`/`im` (length a power of two).
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (ang * k as f64).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let tr = re[b] * c - im[b] * s;
                let ti = re[b] * s + im[b] * c;
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// The reference producer: rows every 10 ms, each from a window of
/// `size` samples centred on the row's time (zeros outside the sound);
/// `audio.level` from the window's RMS, each band from the power of the
/// FFT bins it covers (a bin straddling an edge shared by the width on
/// each side), both as the amplitude of a sine of that power, on
/// [`audio::scale`].
/// Onsets: 10 ms frames, an onset where a frame's level rises 0.3 above
/// the quietest of the five before, at least [`audio::MIN_ONSET_GAP`]
/// apart, at the frame's start.
pub fn analyze(
    samples: &[f32],
    rate: u32,
    n_bands: usize,
    window: Window,
    size: usize,
) -> Analysis {
    let w = window.weights(size);
    let sum_w2: f64 = w.iter().map(|x| x * x).sum();
    let edges = audio::band_edges(n_bands);
    let bin_hz = rate as f64 / size as f64;
    // Which bins each band sums, and with what weight: bin b covers
    // (b - 1/2) to (b + 1/2) bin widths, and its power is shared between
    // the bands by how much of that width falls in each.
    let bins: Vec<Vec<(usize, f64)>> = (0..n_bands)
        .map(|k| {
            let (lo, hi) = (edges[k] / bin_hz, edges[k + 1] / bin_hz);
            let first = (lo - 0.5).floor().max(1.0) as usize;
            let last = ((hi + 0.5).ceil() as usize).min(size / 2 - 1);
            (first..=last)
                .filter_map(|b| {
                    let (a, z) = (b as f64 - 0.5, b as f64 + 0.5);
                    let overlap = z.min(hi) - a.max(lo);
                    (overlap > 0.0).then_some((b, overlap))
                })
                .collect()
        })
        .collect();
    let at = |i: i64| -> f64 {
        if i < 0 || i as usize >= samples.len() {
            0.0
        } else {
            samples[i as usize] as f64
        }
    };
    let seconds = samples.len() as f64 / rate as f64;
    let n_rows = (seconds * audio::ROWS_PER_SECOND).floor() as usize + 1;
    let mut rows = Vec::with_capacity(n_rows);
    let (mut re, mut im) = (vec![0.0; size], vec![0.0; size]);
    for r in 0..n_rows {
        let t = r as f64 / audio::ROWS_PER_SECOND;
        let first = (t * rate as f64).round() as i64 - size as i64 / 2;
        let mut sum2 = 0.0;
        for i in 0..size {
            let x = at(first + i as i64);
            sum2 += x * x;
            re[i] = x * w[i];
            im[i] = 0.0;
        }
        let level = audio::scale((2.0 * sum2 / size as f64).sqrt());
        fft(&mut re, &mut im);
        let bands = bins
            .iter()
            .map(|bs| {
                let p: f64 = bs
                    .iter()
                    .map(|&(b, w)| w * (re[b] * re[b] + im[b] * im[b]))
                    .sum();
                audio::scale(2.0 * (p / (size as f64 * sum_w2)).sqrt())
            })
            .collect();
        rows.push(Row { t, level, bands });
    }
    // Onsets from 10 ms frames.
    let frame = (rate as f64 / audio::ROWS_PER_SECOND) as usize;
    let levels: Vec<f64> = samples
        .chunks(frame)
        .map(|c| {
            let ms = c.iter().map(|&x| (x as f64) * (x as f64)).sum::<f64>() / c.len() as f64;
            audio::scale((2.0 * ms).sqrt())
        })
        .collect();
    let mut onsets: Vec<f64> = Vec::new();
    for (i, &l) in levels.iter().enumerate() {
        let before = levels[i.saturating_sub(5)..i]
            .iter()
            .copied()
            .fold(if i < 5 { 0.0 } else { 1.0 }, f64::min);
        let t = i as f64 / audio::ROWS_PER_SECOND;
        if l - before > 0.3 && onsets.last().is_none_or(|&o| t - o >= audio::MIN_ONSET_GAP) {
            onsets.push(t);
        }
    }
    Analysis { rows, onsets }
}

impl Analysis {
    /// The analysis as a `--signals` CSV in the contract's names.
    pub fn csv(&self) -> String {
        let n = self.rows.first().map_or(0, |r| r.bands.len());
        let mut out = String::from("t,audio.level,audio.bands");
        for k in 0..n {
            out.push_str(&format!(",audio.band.{k}"));
        }
        out.push_str(",audio.onset!\n");
        let mut onsets = self.onsets.iter().peekable();
        for (i, r) in self.rows.iter().enumerate() {
            out.push_str(&format!("{:.2},{:.4}", r.t, r.level));
            if i == 0 {
                out.push_str(&format!(",{n}"));
            } else {
                out.push(',');
            }
            for b in &r.bands {
                out.push_str(&format!(",{b:.4}"));
            }
            // An onset lands on the row at or after it.
            let hit = onsets.next_if(|&&o| o <= r.t + 1e-9).is_some();
            out.push_str(if hit { ",x\n" } else { ",\n" });
        }
        out
    }
}
