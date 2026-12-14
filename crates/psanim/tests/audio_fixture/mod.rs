//! The audio contract's fixture (#190, `docs/audio.md`): two sounds every
//! producer of audio signals is held to, the tolerances it is held to,
//! and a reference producer that shows the tolerances can be met.
//!
//! - [`sweep`]: a sine gliding from 40 Hz to 16 kHz at an even pace in
//!   log frequency, so it crosses the bands one by one at an even pace.
//! - [`clicks`]: a 120 bpm click, a short decaying 1 kHz burst on each beat.
//! - [`notes`]: sustained notes, a new one every 0.3 s over the ringing of
//!   the ones before, at a steady level.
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

/// The click and the notes: one onset per click or note, within this many
/// seconds of it, and no other.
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

/// When the first note sounds, how far apart the notes are, and their
/// pitches in semitones above 220 Hz: arpeggios over four chords, the
/// last climbing two octaves.
pub const FIRST_NOTE: f64 = 0.255;
pub const NOTE_GAP: f64 = 0.3;
pub const NOTE_PITCHES: [i32; 32] = [
    0, 4, 7, 12, 16, 12, 7, 4, 2, 5, 9, 14, 17, 14, 9, 5, -1, 2, 7, 11, 14, 11, 7, 2, 0, 4, 7, 12,
    16, 19, 24, 12,
];

/// The times of the notes.
pub fn note_times() -> Vec<f64> {
    (0..NOTE_PITCHES.len())
        .map(|k| FIRST_NOTE + k as f64 * NOTE_GAP)
        .collect()
}

/// Sustained notes (#315), the sound a piano with its pedal down makes:
/// a note every 0.3 s, each a 2 ms attack and six harmonics ringing for
/// 2.4 s under the notes after it, so the level hardly moves (about 0.7
/// throughout) while each note starts. The level rule the producers used
/// before #315 found one onset in it; the onset rule finds every note.
pub fn notes(rate: u32) -> Vec<f32> {
    let n = (12.0 * rate as f64) as usize;
    let mut out = vec![0f64; n];
    let ring = (2.4 * rate as f64) as usize;
    for (t0, p) in note_times().into_iter().zip(NOTE_PITCHES) {
        let f = 220.0 * 2f64.powf(p as f64 / 12.0);
        let start = (t0 * rate as f64).round() as usize;
        for j in 0..ring.min(n - start) {
            let t = j as f64 / rate as f64;
            let env = (t / 0.002).min(1.0) * (-t / 0.8).exp();
            let s: f64 = (1..=6)
                .map(|k| {
                    let k = k as f64;
                    (std::f64::consts::TAU * f * k * t).sin() / k.powf(1.5) * (-t * k * 0.5).exp()
                })
                .sum();
            out[start + j] += 0.12 * env * s;
        }
    }
    out.into_iter().map(|x| x as f32).collect()
}

/// A steady sine of `hz` at `amplitude`, `seconds` long.
pub fn tone(rate: u32, hz: f64, amplitude: f64, seconds: f64) -> Vec<f32> {
    (0..(seconds * rate as f64) as usize)
        .map(|i| (amplitude * (std::f64::consts::TAU * hz * i as f64 / rate as f64).sin()) as f32)
        .collect()
}

// --- Music, for visualizers (#288) ---

/// Where the music's sections start and end, in seconds: music, the same
/// music 24 dB down, digital silence, then the music again (so a
/// visualizer is seen waking from silence).
pub const MUSIC_SECTIONS: [(&str, f64, f64); 4] = [
    ("music", 0.0, 22.0),
    ("quiet", 22.0, 28.0),
    ("silence", 28.0, 34.0),
    ("music", 34.0, 38.0),
];

/// The music's silent lead-in, in seconds: its first beat (a kick at 0, a
/// hat at 0.25 s) is left out, so the first sound is the kick at 0.5 s
/// and frame 0 hears nothing (#485). Before it the first reading was a
/// kick, so frame 0 drew a full spectrum and that kick was no beat (no
/// rise over the second before). A whole beat, so every kick stays on the
/// half-second grid and the sections keep their times.
pub const MUSIC_LEAD_IN: f64 = 0.5;

/// The music's tempo: a kick on every beat.
pub const MUSIC_BPM: f64 = 120.0;

/// The quiet passage's gain: 24 dB down.
pub const QUIET_GAIN: f64 = 0.063;

/// The chords, one every two bars (4 s at 120 bpm), in hertz.
const CHORDS: [[f64; 3]; 4] = [
    [110.0, 138.6, 164.8],
    [98.0, 123.5, 146.8],
    [87.3, 110.0, 130.8],
    [82.4, 103.8, 123.5],
];

/// Something with a pulse, at `rate`, [`MUSIC_SECTIONS`] long: a port of
/// twiddle's `viz/signals.py` `Music` (its left channel): a kick on every
/// beat at 120 bpm (after a silent lead-in, [`MUSIC_LEAD_IN`]), a three-note pad that changes chord every two bars, a
/// lead two octaves above the chord's top note swelling every four
/// seconds, and a hat of noise on each off-beat. The noise comes from a
/// fixed generator, so the sound is the same on every run.
///
/// Not twiddle's mix: the pad (0.08 a note there) is 0.01 here, the lead
/// 0.012 (0.1 there), and the hat louder and longer (0.5, decaying at 40
/// a beat, against 0.15 at 60). The mix was made for the producers' first
/// onset rule (a frame 18 dB above the quietest of the 50 ms before it),
/// which over twiddle's sustained pad and lead found 4 onsets in 38 s. It
/// stays, so the fixture's levels and bands did not move when the rule
/// became spectral flux (#315), which finds each kick and each hat in it.
/// The kick moved once (#467): its sweep had been timed from the start of
/// the piece, not the beat, so it was a click with no bass, and 24 dB down
/// the quiet passage kept the hat's treble and lost every bass band.
pub fn music(rate: u32) -> Vec<f32> {
    music_stereo(rate).0
}

/// The music in stereo, left and right: the left is [`music`]; the right
/// is twiddle's (the same kick and pad, the lead at half the left's, the
/// hat inverted at half), so the two differ where a goniometer can see it.
pub fn music_stereo(rate: u32) -> (Vec<f32>, Vec<f32>) {
    let end = MUSIC_SECTIONS[MUSIC_SECTIONS.len() - 1].2;
    let n = (end * rate as f64) as usize;
    let tau = std::f64::consts::TAU;
    let mut seed: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut noise = move || {
        // xorshift64*, mapped to -1..1.
        seed ^= seed >> 12;
        seed ^= seed << 25;
        seed ^= seed >> 27;
        let x = seed.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 11;
        x as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    };
    (0..n)
        .map(|i| {
            let t = i as f64 / rate as f64;
            let h = noise();
            if t < MUSIC_LEAD_IN {
                return (0.0, 0.0);
            }
            let gain = match MUSIC_SECTIONS.iter().find(|s| t >= s.1 && t < s.2) {
                Some(("quiet", _, _)) => QUIET_GAIN,
                Some(("silence", _, _)) => return (0.0, 0.0),
                _ => 1.0,
            };
            let beat = (t * MUSIC_BPM / 60.0).fract();
            // The kick falls from 140 Hz to 50 Hz: its phase is the sum of
            // that frequency since the beat (#467). Multiplying it by the
            // whole time `t` instead swept each kick far above 140 Hz a
            // few seconds in, a click in the treble with no bass.
            let since = beat * 60.0 / MUSIC_BPM;
            let fall = 30.0 * MUSIC_BPM / 60.0;
            let phase = 50.0 * since + 90.0 * (1.0 - (-fall * since).exp()) / fall;
            let kick = (-beat * 18.0).exp() * (tau * phase).sin();
            let chord = CHORDS[(t / 4.0) as usize % CHORDS.len()];
            let pad: f64 = chord.iter().map(|f| (tau * f * t).sin()).sum::<f64>() * 0.01;
            let lead =
                0.012 * (tau * chord[2] * 4.0 * t).sin() * (0.5 + 0.5 * (tau * 0.25 * t).sin());
            let off = (t * MUSIC_BPM / 60.0 + 0.5).fract();
            let hat = (-off * 40.0).exp() * h * 0.5;
            let left = 0.6 * kick + pad + lead * 1.2 + hat;
            let right = 0.6 * kick + pad + lead * 0.6 - hat * 0.5;
            (
                (gain * left).clamp(-1.0, 1.0) as f32,
                (gain * right).clamp(-1.0, 1.0) as f32,
            )
        })
        .unzip()
}

/// Every how many of the analysis's rows (10 ms apart) the music's CSV
/// gives the waveform banks: every 0.27 s, about 4 a second, to keep the
/// file small. Between two such rows `signal` blends the two windows.
/// Not 0.25 or 0.3 s: those meet the beat (0.5 s) at two or five places,
/// all of them between hits, where the music is quiet; 0.27 s meets it at
/// fifty, some just after a kick.
pub const MUSIC_WAVE_EVERY: usize = 27;

/// The music's signals as a `--signals` CSV in the contract's names, kept
/// small for the repository: the reference producer's analysis (a Hann
/// window of 4096 samples at 48 kHz, 16 bands) of the left channel at
/// every row, 100 a second as the analyzer and the hosts give them
/// (#485: at every third row, 30 ms apart, the beat follower's tempo came
/// out 0.505 s and its beats about 20 ms after the kicks), values to
/// three places, and
/// each onset on a row of its own at its own time (its other cells empty,
/// so it is not rounded to a row). The waveform banks of both channels
/// ([`wave_bank`]) come after the onset column, on every
/// [`MUSIC_WAVE_EVERY`]th row, so the other rows end at the onset cell;
/// their samples are written to five places (#485): at three, the quiet
/// passage's (about ±0.002, 24 dB down) took only five values, a
/// staircase on the scope even at its most gain.
/// `widgets/visualizers/fixture/music.csv` is this, written by
/// `scripts/gen_music_fixture.sh`.
pub fn music_csv() -> String {
    let (left, right) = music_stereo(RATE);
    let a = analyze(&left, RATE, audio::DEFAULT_BANDS, Window::Hann, 4096);
    let n = audio::DEFAULT_BANDS;
    let mut out = String::from(
        "# psanim visualizer fixture (#288): synthetic music, 0-0.5 s silence, 0.5-22 s music, 22-28 s 24 dB down, 28-34 s silence, 34-38 s music.\n\
         # Level and bands are the left channel's, 100 rows a second; the waveform banks (#289) are both channels', every 0.27 s.\n\
         # Written by scripts/gen_music_fixture.sh from crates/psanim/tests/audio_fixture/mod.rs; do not edit.\n",
    );
    out.push_str("t,audio.level,audio.bands");
    for k in 0..n {
        out.push_str(&format!(",audio.band.{k}"));
    }
    out.push_str(",audio.onset!");
    for prefix in [audio::WAVE_LEFT, audio::WAVE_RIGHT] {
        for k in 0..audio::WAVE_POINTS {
            out.push_str(&format!(",{prefix}.{k}"));
        }
    }
    out.push('\n');
    // Five places, and 0 for anything that rounds to it.
    let place = |v: f64| match format!("{v:.5}") {
        z if z == "0.00000" || z == "-0.00000" => "0".to_string(),
        s => s,
    };
    let mut onsets = a.onsets.iter().peekable();
    let blanks = ",".repeat(n + 2);
    for (i, r) in a.rows.iter().enumerate() {
        while let Some(&o) = onsets.next_if(|&&o| o < r.t - 1e-9) {
            out.push_str(&format!("{o:.2}{blanks},x\n"));
        }
        out.push_str(&format!("{:.2},{:.3}", r.t, r.level));
        out.push_str(&if i == 0 { format!(",{n}") } else { ",".into() });
        for b in &r.bands {
            out.push_str(&format!(",{b:.3}"));
        }
        let hit = onsets.next_if(|&&o| (o - r.t).abs() < 1e-9).is_some();
        out.push_str(if hit { ",x" } else { "," });
        if i % MUSIC_WAVE_EVERY == 0 {
            let end = (r.t * RATE as f64).round() as usize;
            let (l, rr) = wave_bank(&left, &right, RATE, end);
            for v in l.iter().chain(&rr) {
                out.push(',');
                out.push_str(&place(*v));
            }
        }
        out.push('\n');
    }
    for o in onsets {
        out.push_str(&format!("{o:.2}{blanks},x\n"));
    }
    out
}

// --- Waveforms (#289) ---

/// A waveform bank of a steady sine: successive banks agree within this
/// (the trigger may move by a sample).
pub const WAVE_STEADY_TOLERANCE: f64 = 0.03;

/// The reference producer's waveform banks, left and right, of the sound
/// before sample `end` (`docs/audio.md`, "Waveforms"): the newest two
/// windows of `WAVE_POINTS * wave_step(rate)` samples (zeros before the
/// sound) are searched for the latest rising zero crossing of the mid
/// signal, `l + r` (a sample below 0, then one at or above it) that leaves
/// a whole window after it; the window starts there, or is the newest
/// window when there is none. Each point is the mean of `wave_step`
/// samples. A window whose loudest sample on either channel is below
/// [`audio::WAVE_FLOOR`] reads exactly 0.
pub fn wave_bank(left: &[f32], right: &[f32], rate: u32, end: usize) -> (Vec<f64>, Vec<f64>) {
    let step = audio::wave_step(rate as f64);
    let n = audio::WAVE_POINTS * step;
    let first = end as i64 - 2 * n as i64;
    let at = |x: &[f32], i: usize| -> f64 {
        let j = first + i as i64;
        if j < 0 || j as usize >= x.len() {
            0.0
        } else {
            x[j as usize] as f64
        }
    };
    let mid = |i: usize| at(left, i) + at(right, i);
    let start = (1..=n)
        .rev()
        .find(|&i| mid(i - 1) < 0.0 && mid(i) >= 0.0)
        .unwrap_or(n);
    let peak = (start..start + n)
        .map(|i| at(left, i).abs().max(at(right, i).abs()))
        .fold(0.0, f64::max);
    let bank = |x: &[f32]| -> Vec<f64> {
        (0..audio::WAVE_POINTS)
            .map(|k| {
                if peak < audio::WAVE_FLOOR {
                    return 0.0;
                }
                let i = start + k * step;
                (i..i + step).map(|j| at(x, j)).sum::<f64>() / step as f64
            })
            .collect()
    };
    (bank(left), bank(right))
}

/// `samples` as a 16-bit WAV holds them: rounded to the nearest of 32767
/// steps a side.
pub fn quantized(samples: &[f32]) -> Vec<f32> {
    samples
        .iter()
        .map(|s| (s.clamp(-1.0, 1.0) * 32767.0).round() / 32767.0)
        .collect()
}

/// A stereo 16-bit PCM WAV file of `left` and `right` (the same length).
pub fn wav_stereo(left: &[f32], right: &[f32], rate: u32) -> Vec<u8> {
    let frames: Vec<f32> = left.iter().zip(right).flat_map(|(l, r)| [*l, *r]).collect();
    let mut out = wav(&frames, rate);
    // The header as for stereo: two channels, twice the bytes a second.
    out[22..24].copy_from_slice(&2u16.to_le_bytes());
    out[28..32].copy_from_slice(&(rate * 4).to_le_bytes());
    out[32..34].copy_from_slice(&4u16.to_le_bytes());
    out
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

/// Which FFT bins each band sums, and with what weight: bin b covers
/// (b - 1/2) to (b + 1/2) bin widths, and its power is shared between the
/// bands by how much of that width falls in each.
fn band_bins(edges: &[f64], bin_hz: f64, size: usize) -> Vec<Vec<(usize, f64)>> {
    (0..edges.len() - 1)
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
        .collect()
}

/// The onset rule's bands (`docs/audio.md`, "Onsets") for each 10 ms
/// frame: the amplitude of each of [`audio::ONSET_BANDS`] bands, from a
/// Hann window of [`audio::onset_window`] samples ending at the frame's
/// end (zeros before the sound).
pub fn onset_bands(samples: &[f32], rate: u32) -> Vec<[f64; audio::ONSET_BANDS]> {
    let hop = (rate as f64 / audio::ROWS_PER_SECOND) as usize;
    let size = audio::onset_window(rate as f64);
    let w = Window::Hann.weights(size);
    let sum_w2: f64 = w.iter().map(|x| x * x).sum();
    let edges = audio::band_edges(audio::ONSET_BANDS);
    let bins = band_bins(&edges, rate as f64 / size as f64, size);
    let frames = samples.len().div_ceil(hop);
    let (mut re, mut im) = (vec![0.0; size], vec![0.0; size]);
    let mut out = Vec::with_capacity(frames);
    for i in 0..frames {
        let end = ((i + 1) * hop) as i64;
        for j in 0..size {
            let k = end - size as i64 + j as i64;
            let x = if k < 0 || k as usize >= samples.len() {
                0.0
            } else {
                samples[k as usize] as f64
            };
            re[j] = x * w[j];
            im[j] = 0.0;
        }
        fft(&mut re, &mut im);
        let mut a = [0.0; audio::ONSET_BANDS];
        for (k, bs) in bins.iter().enumerate() {
            let p: f64 = bs
                .iter()
                .map(|&(b, w)| w * (re[b] * re[b] + im[b] * im[b]))
                .sum();
            a[k] = 2.0 * (p / (size as f64 * sum_w2)).sqrt();
        }
        out.push(a);
    }
    out
}

/// The rise of frame `j` of `bands` ([`onset_bands`]) since the frame
/// before (silence before the first): the mean over the bands of how much
/// each band's level rose, a fall counting 0, each amplitude divided by
/// `by` before [`audio::scale`].
pub fn rise(bands: &[[f64; audio::ONSET_BANDS]], j: usize, by: f64) -> f64 {
    let quiet = [0.0; audio::ONSET_BANDS];
    let before = if j == 0 { &quiet } else { &bands[j - 1] };
    bands[j]
        .iter()
        .zip(before)
        .map(|(&a, &b)| (audio::scale(a / by) - audio::scale(b / by)).max(0.0))
        .sum::<f64>()
        / audio::ONSET_BANDS as f64
}

/// The flux of each frame of `bands`: its rise on the one scale.
pub fn flux_of_bands(bands: &[[f64; audio::ONSET_BANDS]]) -> Vec<f64> {
    (0..bands.len()).map(|j| rise(bands, j, 1.0)).collect()
}

/// The onset rule's flux of each 10 ms frame of a sound:
/// [`flux_of_bands`] of its [`onset_bands`].
pub fn onset_flux(samples: &[f32], rate: u32) -> Vec<f64> {
    flux_of_bands(&onset_bands(samples, rate))
}

/// The frames that are onsets, by their flux ([`onset_flux`]), at their
/// start (`i` × 10 ms): frame `i` is one when its flux is at least
/// [`audio::ONSET_FLOOR`] plus [`audio::ONSET_RATIO`] times the mean of
/// the [`audio::ONSET_MEAN_FRAMES`] frames before it (zeros before the
/// first), at least that of each of the [`audio::ONSET_HOLD_FRAMES`]
/// frames before it, more than the next frame's (none after the last),
/// and at least [`audio::MIN_ONSET_GAP`] after the last such frame.
pub fn onsets_of_flux(flux: &[f64]) -> Vec<f64> {
    let mut onsets: Vec<f64> = Vec::new();
    for (i, &f) in flux.iter().enumerate() {
        let from = i.saturating_sub(audio::ONSET_MEAN_FRAMES);
        let mean = flux[from..i].iter().sum::<f64>() / audio::ONSET_MEAN_FRAMES as f64;
        let held = flux[i.saturating_sub(audio::ONSET_HOLD_FRAMES)..i]
            .iter()
            .all(|&b| f >= b);
        let next = flux.get(i + 1).copied().unwrap_or(0.0);
        let t = i as f64 / audio::ROWS_PER_SECOND;
        if f >= audio::ONSET_FLOOR + audio::ONSET_RATIO * mean
            && held
            && f > next
            && onsets
                .last()
                .is_none_or(|&o| t - o >= audio::MIN_ONSET_GAP - 1e-9)
        {
            onsets.push(t);
        }
    }
    onsets
}

/// When each onset frame's sound started (#682): the frame before it when
/// that frame rose more than the onset frame itself, both read 60 dB down
/// from the onset frame's loudest band (each amplitude divided by it before
/// [`audio::scale`]), and it stays [`audio::MIN_ONSET_GAP`] after the
/// onset before; else the onset frame. Read on the one scale, the first
/// frame of a quiet sound's rise is cut off at the floor, so its peak
/// comes a frame late; read from its own loudest band, it does not, at any
/// level.
pub fn onset_times(bands: &[[f64; audio::ONSET_BANDS]], frames: &[f64]) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::with_capacity(frames.len());
    for &t in frames {
        let i = (t * audio::ROWS_PER_SECOND).round() as usize;
        let loudest = bands[i].iter().copied().fold(0.0, f64::max);
        let e = (i as f64 - 1.0) / audio::ROWS_PER_SECOND;
        let walk = i >= 1
            && loudest > 0.0
            && out
                .last()
                .is_none_or(|&o| e - o >= audio::MIN_ONSET_GAP - 1e-9)
            && rise(bands, i - 1, loudest) > rise(bands, i, loudest);
        out.push(if walk { e } else { t });
    }
    out
}

/// The onsets of a sound at `rate`, in seconds: the frames
/// [`onsets_of_flux`] finds, at [`onset_times`].
pub fn onsets(samples: &[f32], rate: u32) -> Vec<f64> {
    let bands = onset_bands(samples, rate);
    onset_times(&bands, &onsets_of_flux(&flux_of_bands(&bands)))
}

/// The reference producer: rows every 10 ms, each from a window of
/// `size` samples centred on the row's time (zeros outside the sound);
/// `audio.level` from the window's RMS, each band from the power of the
/// FFT bins it covers (a bin straddling an edge shared by the width on
/// each side), both as the amplitude of a sine of that power, on
/// [`audio::scale`].
/// Onsets: [`onsets`].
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
    let bins = band_bins(&edges, bin_hz, size);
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
    let onsets = onsets(samples, rate);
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

// --- The files for producers in other languages ---

/// The waveform fixture for other producers: the music's first 4 s in
/// stereo, as its 16-bit WAV holds it (so a producer decoding the file
/// finds the reference's zero crossings, not ones a rounding moved).
pub fn wave_sound() -> (Vec<f32>, Vec<f32>) {
    let (l, r) = music_stereo(RATE);
    let n = 4 * RATE as usize;
    (quantized(&l[..n]), quantized(&r[..n]))
}

/// The reference banks of [`wave_sound`] every 0.09 s (not a fraction of
/// the beat, so some land just after a kick): `end` (the sample the
/// history ends before), then the left bank and the right.
pub fn wave_csv(l: &[f32], r: &[f32]) -> String {
    let mut out = String::from("end");
    for p in ["l", "r"] {
        for k in 0..audio::WAVE_POINTS {
            out.push_str(&format!(",{p}{k}"));
        }
    }
    out.push('\n');
    for i in 0..=44 {
        let end = i * RATE as usize * 9 / 100;
        let (bl, br) = wave_bank(l, r, RATE, end);
        out.push_str(&end.to_string());
        for v in bl.iter().chain(&br) {
            out.push_str(&format!(",{v:.6}"));
        }
        out.push('\n');
    }
    out
}

/// Write the fixture's files into `dir` for producers in other languages
/// (`docs/audio.md`, "The fixture"): `sweep`, `clicks` and `notes` as WAV
/// files with the reference producer's CSVs, and `wave.wav` with
/// `wave.csv`. The macOS host's tests and the browser's
/// (`web/test/audio.test.mjs`, run by `tests/web.rs`) read them.
pub fn write_files(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap();
    for (name, samples) in [
        ("sweep", sweep(RATE)),
        ("clicks", clicks(RATE)),
        ("notes", notes(RATE)),
    ] {
        std::fs::write(dir.join(format!("{name}.wav")), wav(&samples, RATE)).unwrap();
        let a = analyze(&samples, RATE, 16, Window::Hann, 4096);
        std::fs::write(dir.join(format!("{name}.csv")), a.csv()).unwrap();
    }
    let (l, r) = wave_sound();
    std::fs::write(dir.join("wave.wav"), wav_stereo(&l, &r, RATE)).unwrap();
    std::fs::write(dir.join("wave.csv"), wave_csv(&l, &r)).unwrap();
}
