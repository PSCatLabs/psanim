//! Built-in voices: sounds a movie can name with no asset (#474).
//!
//! One function, [`render`], makes a voice's samples: mono `f32`, the
//! sound starting at the first sample, at any rate a host asks for. The
//! command line's render, the macOS host and the browser all call it, so
//! a film and its widget make the same sound for the same name, and a
//! host only schedules and mixes the buffers it gets.
//!
//! This module decodes nothing, analyses nothing and plays nothing: it
//! computes samples as the engine computes pixels, with no audio I/O.
//!
//! **Deterministic to the bit** on every platform and in wasm. The math
//! uses only `+ - * /`, `sqrt`, `floor`, comparisons and bit operations on `f64`,
//! which IEEE 754 rounds the same everywhere; `sin`, `exp` and `ln` are
//! computed here ([`sin2pi`], [`exp`], [`ln`]), never by the platform's
//! maths library, whose last bits differ between systems. Noise comes
//! from a fixed seed, so every `thud` is the same `thud`; a `/Seed` (#569)
//! picks another noise, the same for the same seed (for `click` and
//! `pluck`, no louder than seed 0's, #625). The golden file
//! `crates/psanim/tests/voices/golden.txt` holds a hash of each case's
//! samples; `tests/voices.rs` checks it natively (Linux, macOS and
//! Windows in CI) and `scripts/wasm_smoke.mjs` in the browser build.
//!
//! The recipes are the ones the sound-out spike (#201) made with
//! ffmpeg's sources in `scripts/cue_demo.py` (thud, tick, whoosh, chime,
//! tone, glide), plus `click`, `knock` and `pluck`. Every voice is
//! scaled so its loudest sample at `/Gain 1` is its [`level`]: −1 dBFS,
//! except where the demo's own voice was quieter (`whoosh`, `chime`), so
//! the balance between voices the owner heard holds. It ends on an exact
//! 0.

use std::fmt;

/// A voice's name, the option keys it reads, and one line saying what it
/// sounds like (with its defaults). `docs/audio.md` repeats each line.
#[derive(Debug, Clone, Copy)]
pub struct VoiceInfo {
    pub name: &'static str,
    pub keys: &'static [&'static str],
    pub doc: &'static str,
}

/// Every built-in voice, in the order the docs list them.
pub const VOICES: &[VoiceInfo] = &[
    VoiceInfo {
        name: "click",
        keys: &["Gain", "Seed"],
        doc: "a dry 12 ms click: a burst of high-passed noise, for a button or a switch",
    },
    VoiceInfo {
        name: "tick",
        keys: &["Gain", "Pitch", "Seed"],
        doc: "a 50 ms ping at /Pitch (2600 Hz) with a hiss, for a card's edge or a clock",
    },
    VoiceInfo {
        name: "thud",
        keys: &["Gain", "Pitch", "Seed"],
        doc: "a sine falling from 1.8 × /Pitch to /Pitch (50 Hz) with a knock of brown noise, 0.45 s, for an impact",
    },
    VoiceInfo {
        name: "knock",
        keys: &["Gain", "Pitch", "Seed"],
        doc: "a hollow wooden knock, three damped partials over /Pitch (220 Hz), 0.18 s",
    },
    VoiceInfo {
        name: "pluck",
        keys: &["Gain", "Pitch", "Length", "Seed"],
        doc: "a plucked string at /Pitch (330 Hz), dying away over /Length (1 s); high notes die sooner, and above about 4 kHz (at 44.1 or 48 kHz) it is a burst of under 20 ms, not a note",
    },
    VoiceInfo {
        name: "chime",
        keys: &["Gain", "Pitch", "Length"],
        doc: "a bell of three partials of /Pitch (880 Hz) ringing for /Length (1.8 s), for an arrival",
    },
    VoiceInfo {
        name: "tone",
        keys: &["Gain", "Pitch", "Length"],
        doc: "a sine at /Pitch (440 Hz) held for /Length (0.4 s), for a value heard as pitch",
    },
    VoiceInfo {
        name: "glide",
        keys: &["Gain", "Pitch", "Length", "From", "Hold"],
        doc: "a sine rising evenly in pitch from /From (an octave below) to /Pitch (440 Hz) over /Length (0.9 s), then holding /Pitch for /Hold (0 s); with a hold, the rise is quieter",
    },
    VoiceInfo {
        name: "whoosh",
        keys: &["Gain", "Pitch", "Length", "Seed"],
        doc: "pink noise in two octaves around /Pitch (900 Hz) swelling for /Length (0.5 s), for something moving",
    },
];

/// The names of the built-in voices.
pub fn names() -> impl Iterator<Item = &'static str> {
    VOICES.iter().map(|v| v.name)
}

/// The voice called `name`, if there is one.
pub fn info(name: &str) -> Option<&'static VoiceInfo> {
    VOICES.iter().find(|v| v.name == name)
}

/// Every option key a voice may be given. `/Pan` is the host's (where the
/// sound sits in the mix), so a voice accepts it and ignores it; a key
/// that a voice does not read (a `/Pitch` for `click`) is ignored too. A
/// key not in this list is an error.
pub const KEYS: &[&str] = &["Gain", "Pitch", "Length", "Pan", "From", "Hold", "Seed"];

/// The largest `/Seed`: seeds are whole numbers from 0 to this, the
/// range of a PostScript integer's non-negative half, exact in every
/// host's numbers.
pub const MAX_SEED: f64 = 2_147_483_647.0;

/// The lowest and highest sample rates [`render`] makes.
pub const MIN_RATE: u32 = 8000;
pub const MAX_RATE: u32 = 192_000;

/// The longest voice, in seconds (`/Length` plus `/Hold`), so a movie
/// cannot ask a host for an unbounded buffer.
pub const MAX_SECONDS: f64 = 10.0;

/// The shortest `/Length`, in seconds.
pub const MIN_LENGTH: f64 = 0.02;

/// The loudest sample of the loudest voices at `/Gain 1`: −1 dBFS.
pub const PEAK: f64 = 0.891_250_938_133_745_6;

/// The loudest sample of the voice `name` at `/Gain 1`: the peak of the
/// demo's voice (`scripts/cue_demo.py` at gain 1, measured from ffmpeg's
/// render) where it was below [`PEAK`], so `/Gain 0.35` is as loud as the
/// demo's `gain=0.35`; else [`PEAK`]. A seeded `click` or `pluck` may
/// peak lower: one louder than seed 0 is turned down to its loudness
/// (#625).
pub fn level(name: &str) -> f64 {
    match name {
        "whoosh" => 0.2,
        "chime" => 0.82,
        _ => PEAK,
    }
}

/// A voice's options. `None` is the voice's default (`docs/audio.md`,
/// "Built-in voices", and [`VoiceInfo::doc`]).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VoiceOptions {
    /// 0 to 1; 1 when not given.
    pub gain: Option<f64>,
    /// Hz, 20 up to just under half the sample rate.
    pub pitch: Option<f64>,
    /// Seconds, [`MIN_LENGTH`] to [`MAX_SECONDS`].
    pub length: Option<f64>,
    /// `glide`'s starting pitch, Hz.
    pub from: Option<f64>,
    /// `glide`'s time on its last pitch, seconds.
    pub hold: Option<f64>,
    /// The noise voices' noise, a whole number 0 to [`MAX_SEED`]: 0 (the
    /// default) is the voice's own fixed noise, another seed another
    /// noise, the same every time for the same seed.
    pub seed: Option<f64>,
}

impl VoiceOptions {
    /// Read options from a JSON object with the keys in [`KEYS`], each a
    /// number (`{"Gain": 0.5, "Pitch": 660}`); an empty string or `null`
    /// is no options. The values are checked by [`render`].
    pub fn from_json(json: &str) -> Result<VoiceOptions, VoiceError> {
        let json = json.trim();
        if json.is_empty() {
            return Ok(VoiceOptions::default());
        }
        let value: serde_json::Value = serde_json::from_str(json)
            .map_err(|e| VoiceError::new(format!("voice options are not JSON: {e}")))?;
        let map = match value {
            serde_json::Value::Null => return Ok(VoiceOptions::default()),
            serde_json::Value::Object(map) => map,
            _ => return Err(VoiceError::new("voice options must be a JSON object")),
        };
        let mut o = VoiceOptions::default();
        for (key, v) in &map {
            let n = v
                .as_f64()
                .ok_or_else(|| VoiceError::new(format!("voice option {key} must be a number")))?;
            match key.as_str() {
                "Gain" => o.gain = Some(n),
                "Pitch" => o.pitch = Some(n),
                "Length" => o.length = Some(n),
                "From" => o.from = Some(n),
                "Hold" => o.hold = Some(n),
                "Seed" => o.seed = Some(n),
                "Pan" => {}
                _ => {
                    return Err(VoiceError::new(format!(
                        "unknown voice option {key} (the keys are {})",
                        KEYS.join(", ")
                    )));
                }
            }
        }
        Ok(o)
    }
}

/// Why a voice could not be made: an unknown name, a bad option or rate.
#[derive(Debug, Clone, PartialEq)]
pub struct VoiceError {
    pub message: String,
}

impl VoiceError {
    fn new(message: impl Into<String>) -> VoiceError {
        VoiceError {
            message: message.into(),
        }
    }
}

impl fmt::Display for VoiceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for VoiceError {}

/// The samples of the voice `name` with options `opts` at `rate` samples a
/// second: mono, from −1 to 1 (at most [`level`] × `/Gain`), the sound
/// starting at the first sample and the last sample 0. The same name,
/// options and rate give the same samples to the bit everywhere.
pub fn render(name: &str, opts: &VoiceOptions, rate: u32) -> Result<Vec<f32>, VoiceError> {
    let Some(voice) = info(name) else {
        return Err(VoiceError::new(format!(
            "no built-in voice {name} (the voices are {})",
            names().collect::<Vec<_>>().join(", ")
        )));
    };
    if !(MIN_RATE..=MAX_RATE).contains(&rate) {
        return Err(VoiceError::new(format!(
            "sample rate {rate} is outside {MIN_RATE} to {MAX_RATE}"
        )));
    }
    let sr = f64::from(rate);
    // Only the keys the voice reads are checked: a host may pass on the
    // options a movie gave (a /Pitch for a click) as they are.
    let reads = |k: &str| voice.keys.contains(&k);
    let checked = |key: &str, v: Option<f64>, default: f64, lo: f64, hi: f64| {
        if reads(key) {
            checked(key, v, default, lo, hi)
        } else {
            Ok(default)
        }
    };
    let gain = checked("Gain", opts.gain, 1.0, 0.0, 1.0)?;
    let nyquist = sr * 0.45;
    let pitch_default = match voice.name {
        "tick" => 2600.0,
        "thud" => 50.0,
        "knock" => 220.0,
        "pluck" => 330.0,
        "chime" => 880.0,
        "whoosh" => 900.0,
        _ => 440.0,
    };
    let pitch = checked("Pitch", opts.pitch, pitch_default, 20.0, 20000.0)?;
    let length_default = match voice.name {
        "pluck" => 1.0,
        "chime" => 1.8,
        "tone" => 0.4,
        "glide" => 0.9,
        _ => 0.5,
    };
    let length = checked(
        "Length",
        opts.length,
        length_default,
        MIN_LENGTH,
        MAX_SECONDS,
    )?;
    let from = checked("From", opts.from, pitch * 0.5, 20.0, 20000.0)?;
    let hold = checked("Hold", opts.hold, 0.0, 0.0, MAX_SECONDS)?;
    let seed = checked("Seed", opts.seed, 0.0, 0.0, MAX_SEED)?;
    if seed.fract() != 0.0 {
        return Err(VoiceError::new(format!(
            "/Seed {seed} is not a whole number"
        )));
    }
    // 0 hashes to 0, so no seed and /Seed 0 are the voice's own noise.
    let seed = mix64(seed as u64);
    if reads("Pitch") && pitch >= nyquist {
        return Err(VoiceError::new(format!(
            "/Pitch {pitch} Hz is too high for {rate} samples a second (below {nyquist})"
        )));
    }
    if voice.name == "thud" && 1.8 * pitch >= nyquist {
        return Err(VoiceError::new(format!(
            "/Pitch {pitch} Hz is too high for a thud at {rate} samples a second: it starts at 1.8 × /Pitch, which must be below {nyquist}"
        )));
    }
    if reads("From") && from >= nyquist {
        return Err(VoiceError::new(format!(
            "/From {from} Hz is too high for {rate} samples a second (below {nyquist})"
        )));
    }
    if reads("Hold") && length + hold > MAX_SECONDS {
        return Err(VoiceError::new(format!(
            "/Length plus /Hold is {} s, over {MAX_SECONDS}",
            length + hold
        )));
    }
    let make = |seed: u64| {
        let mut x = match voice.name {
            "click" => click(sr, seed),
            "tick" => tick(sr, pitch, seed),
            "thud" => thud(sr, pitch, seed),
            "knock" => knock(sr, pitch, seed),
            "pluck" => pluck(sr, pitch, length, seed),
            "chime" => chime(sr, pitch, length),
            "tone" => tone(sr, pitch, length),
            "glide" => glide(sr, from, pitch, length, hold),
            "whoosh" => whoosh(sr, pitch, length, seed),
            _ => unreachable!("every name in VOICES has a recipe"),
        };
        end_on_zero(&mut x, sr);
        x
    };
    let x = make(seed);
    let mut top = level(voice.name) * gain;
    // Even loudness across seeds (#625). Scaled to the same peak, the
    // noise of `click` and `pluck` makes some seeds up to 4 dB louder
    // (RMS) than the voice's own noise, seed 0 (`pluck` more at high
    // notes): a seed louder than seed 0, at the same options and rate, is
    // turned down to its loudness. A quieter seed stays as it is, since
    // raising it would take its peak past the voice's level. Seed 0 is
    // never touched (mix64 maps only 0 to 0).
    if seed != 0 && matches!(voice.name, "click" | "pluck") {
        let k = loudness(&make(0)) / loudness(&x);
        if k < 1.0 {
            top *= k;
        }
    }
    Ok(scaled(&x, top))
}

/// The RMS of `x` scaled to a peak of 1, so two sounds that [`scaled`]
/// gives the same peak compare as they will be heard; 0 for silence.
/// Only `+ * /` and `sqrt`, which IEEE 754 rounds alike everywhere.
fn loudness(x: &[f64]) -> f64 {
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak == 0.0 || x.is_empty() {
        return 0.0;
    }
    let sum: f64 = x.iter().map(|v| (v / peak) * (v / peak)).sum();
    (sum / x.len() as f64).sqrt()
}

/// [`render`] with the options as JSON ([`VoiceOptions::from_json`]).
pub fn render_json(name: &str, opts_json: &str, rate: u32) -> Result<Vec<f32>, VoiceError> {
    render(name, &VoiceOptions::from_json(opts_json)?, rate)
}

fn checked(key: &str, v: Option<f64>, default: f64, lo: f64, hi: f64) -> Result<f64, VoiceError> {
    match v {
        None => Ok(default),
        Some(v) if v.is_finite() && v >= lo && v <= hi => Ok(v),
        Some(v) => Err(VoiceError::new(format!(
            "/{key} {v} is outside {lo} to {hi}"
        ))),
    }
}

// ---- the voices: each returns its samples before scaling ----

fn samples(sr: f64, seconds: f64) -> usize {
    ((seconds * sr) + 0.5).floor() as usize
}

/// min(1, t / rise): a linear attack, from the first sample (`i + 1`, so
/// the first sample already sounds).
fn attack(i: usize, sr: f64, rise: f64) -> f64 {
    let a = (i as f64 + 1.0) / (rise * sr);
    if a < 1.0 { a } else { 1.0 }
}

fn click(sr: f64, seed: u64) -> Vec<f64> {
    let n = samples(sr, 0.012);
    let mut noise = Noise::new(0x636c_6963_6b00 ^ seed);
    let mut hp = Biquad::highpass(sr, 1500.0);
    let decay = exp(-1.0 / (0.0015 * sr));
    let mut env = 1.0;
    (0..n)
        .map(|_| {
            let v = hp.run(noise.white()) * env;
            env *= decay;
            v
        })
        .collect()
}

fn tick(sr: f64, pitch: f64, seed: u64) -> Vec<f64> {
    // cue_demo.py: g*sin(2πft)·e^(−90t)·min(1, 2000t) for 50 ms, and
    // white noise at 0.3 g for 12 ms through a high-pass at 3 kHz.
    let n = samples(sr, 0.05);
    let hiss = samples(sr, 0.012);
    let mut noise = Noise::new(0x0074_6963_6b00 ^ seed);
    let mut hp = Biquad::highpass(sr, 3000.0);
    (0..n)
        .map(|i| {
            let t = i as f64 / sr;
            let ping = sin2pi(pitch * t) * exp(-90.0 * t) * attack(i, sr, 0.0005);
            let h = if i < hiss {
                0.3 * hp.run(noise.white()) * fade_out(i, hiss, samples(sr, 0.002))
            } else {
                0.0
            };
            ping + h
        })
        .collect()
}

fn thud(sr: f64, pitch: f64, seed: u64) -> Vec<f64> {
    // cue_demo.py: a sine whose pitch falls from 90 to 50 Hz,
    // f(t) = 50 + 40·e^(−28t), so its phase is 50t + 40(1 − e^(−28t))/28;
    // decaying e^(−11t) over 0.45 s; with brown noise at half the level
    // for 90 ms through a low-pass at 320 Hz, fading out.
    let n = samples(sr, 0.45);
    let knock = samples(sr, 0.09);
    let drop = 0.8 * pitch;
    let mut noise = Noise::new(0x0074_6875_6400 ^ seed);
    let mut brown = Brown::default();
    let mut lp = Biquad::lowpass(sr, 320.0);
    (0..n)
        .map(|i| {
            let t = i as f64 / sr;
            let phase = pitch * t + drop * (1.0 - exp(-28.0 * t)) / 28.0;
            let body = sin2pi(phase) * exp(-11.0 * t) * attack(i, sr, 1.0 / 600.0);
            let k = if i < knock {
                0.5 * lp.run(brown.run(noise.white())) * fade_out(i, knock, knock)
            } else {
                0.0
            };
            body + k
        })
        .collect()
}

fn knock(sr: f64, pitch: f64, seed: u64) -> Vec<f64> {
    // Three modes of a struck wooden bar (ratios 1, 2.76, 5.4, the free
    // bar's), each dying fast, and a few ms of low-passed noise for the
    // strike itself.
    let n = samples(sr, 0.18);
    let strike = samples(sr, 0.006);
    let modes = [(1.0, 1.0, 38.0), (0.5, 2.76, 70.0), (0.25, 5.4, 120.0)];
    let mut noise = Noise::new(0x6b6e_6f63_6b00 ^ seed);
    let mut lp = Biquad::lowpass(sr, 2000.0);
    (0..n)
        .map(|i| {
            let t = i as f64 / sr;
            let mut v = 0.0;
            for (a, ratio, d) in modes {
                let f = pitch * ratio;
                if f < sr * 0.45 {
                    v += a * sin2pi(f * t) * exp(-d * t);
                }
            }
            v *= attack(i, sr, 0.0008);
            if i < strike {
                v += 0.4 * lp.run(noise.white()) * fade_out(i, strike, strike);
            }
            v
        })
        .collect()
}

fn pluck(sr: f64, pitch: f64, length: f64, seed: u64) -> Vec<f64> {
    // Karplus-Strong: a delay line filled with noise, fed back through
    // the average of two neighbours. The loop's delay is sr / pitch: an
    // integer delay m, the average's half sample, and a first-order
    // all-pass for the fraction left, so the note is in tune. The loop
    // loses enough each pass to fall 40 dB over /Length.
    let n = samples(sr, length);
    let period = sr / pitch;
    let m = (period - 0.6).floor();
    let frac = period - 0.5 - m; // in [0.1, 1.1)
    // The all-pass's phase delay is `frac` at the note itself, not only
    // at low frequencies: c = sin((1 − d)ω/2) / sin((1 + d)ω/2).
    let half = pitch / (2.0 * sr); // ω/2, in cycles
    let c = sin2pi((1.0 - frac) * half) / sin2pi((1.0 + frac) * half);
    let m = m as usize;
    let loss = exp(ln(0.01) * period / (length * sr));
    let mut noise = Noise::new(0x706c_7563_6b00 ^ seed);
    // The pluck: noise, softened a little so it is not all scrape.
    let mut soft = 0.0;
    let mut line: Vec<f64> = (0..m)
        .map(|_| {
            soft = 0.5 * soft + 0.5 * noise.white();
            soft
        })
        .collect();
    let mut at = 0;
    let (mut prev, mut ap_x, mut ap_y) = (0.0, 0.0, 0.0);
    // The loop keeps a constant almost unchanged, which would sound as an
    // offset and a step at the end: a DC blocker (a zero at 0 Hz, a pole
    // just inside it, about 20 Hz) takes it out of what is heard.
    let r = 1.0 - std::f64::consts::TAU * 20.0 / sr;
    let (mut dc_x, mut dc_y) = (0.0, 0.0);
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        let y = line[at];
        let avg = 0.5 * (y + prev);
        prev = y;
        let ap = c * avg + ap_x - c * ap_y;
        ap_x = avg;
        ap_y = ap;
        line[at] = loss * ap;
        at += 1;
        if at == m {
            at = 0;
        }
        dc_y = y - dc_x + r * dc_y;
        dc_x = y;
        out.push(dc_y);
    }
    out
}

fn chime(sr: f64, pitch: f64, length: f64) -> Vec<f64> {
    // cue_demo.py: (0.6 sin(2πft)e^(−2.5t) + 0.3 sin(2π2ft)e^(−4t)
    // + 0.15 sin(2π3ft)e^(−6t))·min(1, 400t), the last 0.4 s fading out,
    // but the 2.5 ms attack turns on a smootherstep, as `tone`'s does
    // (#637): the straight one's corners were the chime's loudest tick.
    let n = samples(sr, length);
    let release = samples(sr, (length * 0.22).min(0.4));
    let partials = [(0.6, 1.0, 2.5), (0.3, 2.0, 4.0), (0.15, 3.0, 6.0)];
    (0..n)
        .map(|i| {
            let t = i as f64 / sr;
            let mut v = 0.0;
            for (a, k, d) in partials {
                let f = pitch * k;
                if f < sr * 0.45 {
                    v += a * sin2pi(f * t) * exp(-d * t);
                }
            }
            v * smoother(attack(i, sr, 1.0 / 400.0)) * fade_out(i, n, release)
        })
        .collect()
}

fn tone(sr: f64, pitch: f64, length: f64) -> Vec<f64> {
    // cue_demo.py: sin(2πft)·min(1, t/0.01)·min(1, (len − t)/0.04), but
    // the attack and the release turn on a smootherstep, as `glide`'s do
    // (#628): a straight ramp's corner is a faint broadband tick.
    let n = samples(sr, length);
    let rise = (length * 0.25).min(0.01);
    let release = samples(sr, (length * 0.25).min(0.04));
    (0..n)
        .map(|i| {
            let t = i as f64 / sr;
            sin2pi(pitch * t) * smoother(attack(i, sr, rise)) * smoother(fade_out(i, n, release))
        })
        .collect()
}

fn glide(sr: f64, from: f64, to: f64, length: f64, hold: f64) -> Vec<f64> {
    // cue_demo.py: pitch even in time, f(t) = from·r^(t/len) with
    // r = to/from, so the phase is from·len·(r^(t/len) − 1)/ln r; then
    // `to` held for /Hold, the phase running on with no jump (a jump
    // clicks). Quieter (0.4) while it rises when it holds after.
    // Unlike the demo's straight ramps, the attack, the swell to full
    // and the release each turn on a smootherstep (#622): a straight
    // ramp's corner is a faint broadband tick, at each of its ends.
    let total = length + hold;
    let n = samples(sr, total);
    let r = to / from;
    let flat = (r - 1.0).abs() <= 1e-6;
    let lnr = if flat { 0.0 } else { ln(r) };
    let at_end = if flat {
        from * length
    } else {
        from * length * (r - 1.0) / lnr
    };
    let rise = (total * 0.25).min(0.02);
    let release = samples(sr, (total * 0.25).min(0.04));
    (0..n)
        .map(|i| {
            let t = i as f64 / sr;
            let phase = if t >= length {
                at_end + to * (t - length)
            } else if flat {
                from * t
            } else {
                from * length * (exp(lnr * t / length) - 1.0) / lnr
            };
            let amp = if hold > 0.0 {
                0.4 + 0.6 * smoother((t - length + 0.03) / 0.03)
            } else {
                1.0
            };
            amp * sin2pi(phase) * smoother(attack(i, sr, rise)) * smoother(fade_out(i, n, release))
        })
        .collect()
}

fn whoosh(sr: f64, pitch: f64, length: f64, seed: u64) -> Vec<f64> {
    // cue_demo.py: pink noise through a band-pass at 900 Hz two octaves
    // wide, swelling in on ffmpeg's `exp` fade curve, e^(−11.51(1 − x)),
    // over 92% of its length, then out over the last 40 ms.
    let n = samples(sr, length);
    let swell = samples(sr, length * 0.92).max(1);
    let release = samples(sr, (length * 0.25).min(0.04));
    let mut noise = Noise::new(0x7768_6f6f_7368 ^ seed);
    let mut pink = Pink::default();
    let mut bp = Biquad::bandpass_octaves(sr, pitch, 2.0);
    (0..n)
        .map(|i| {
            let x = (i as f64 / swell as f64).min(1.0);
            let env = exp(-11.512_925_464_970_229 * (1.0 - x));
            bp.run(pink.run(noise.white())) * env * fade_out(i, n, release)
        })
        .collect()
}

/// Perlin's smootherstep: 0 to 1 as `u` goes 0 to 1 (clamped), with no
/// corner at either end, in slope or in curvature. Only multiplies and
/// adds, so every platform makes the same bits.
fn smoother(u: f64) -> f64 {
    let u = u.clamp(0.0, 1.0);
    u * u * u * (10.0 + u * (6.0 * u - 15.0))
}

/// 1 until the last `len` of `n` samples, then falling linearly to 0 at
/// the last sample.
fn fade_out(i: usize, n: usize, len: usize) -> f64 {
    let left = n - 1 - i; // samples after this one
    if len == 0 || left >= len {
        1.0
    } else {
        left as f64 / len as f64
    }
}

/// Every voice ends on an exact 0 over its last 2 ms, so a host can stop
/// it at its end without a click. The ramp turns on a smootherstep (#628):
/// a straight one's corners are a faint broadband tick, loudest in a
/// voice still sounding at its end.
fn end_on_zero(x: &mut [f64], sr: f64) {
    let n = x.len();
    let len = samples(sr, 0.002).min(n / 4).max(1);
    for (i, v) in x.iter_mut().enumerate().skip(n.saturating_sub(len)) {
        *v *= smoother(fade_out(i, n, len));
    }
}

/// The samples as `f32`, the loudest at `top`.
fn scaled(x: &[f64], top: f64) -> Vec<f32> {
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if peak == 0.0 || top == 0.0 {
        return vec![0.0; x.len()];
    }
    let k = top / peak;
    x.iter().map(|v| (v * k) as f32).collect()
}

// ---- noise and filters ----

/// White noise from splitmix64: the same numbers on every platform.
struct Noise(u64);

impl Noise {
    fn new(seed: u64) -> Noise {
        Noise(seed)
    }

    /// Uniform in [−1, 1).
    fn white(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        (mix64(self.0) >> 11) as f64 * (2.0 / 9_007_199_254_740_992.0) - 1.0
    }
}

/// splitmix64's finaliser: a seed spread over all 64 bits, so seeds 1
/// and 2 start noises far apart (added to the state as they are, they
/// would give one noise shifted a sample), and 0 stays 0.
fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Brown noise as ffmpeg's `anoisesrc` makes it: white noise integrated
/// with a leak.
#[derive(Default)]
struct Brown(f64);

impl Brown {
    fn run(&mut self, white: f64) -> f64 {
        self.0 = (0.02 * white + self.0) / 1.02;
        self.0 * 3.5
    }
}

/// Pink noise as ffmpeg's `anoisesrc` makes it: Paul Kellet's filter of
/// white noise.
#[derive(Default)]
struct Pink([f64; 7]);

impl Pink {
    fn run(&mut self, white: f64) -> f64 {
        let b = &mut self.0;
        b[0] = 0.99886 * b[0] + white * 0.0555179;
        b[1] = 0.99332 * b[1] + white * 0.0750759;
        b[2] = 0.96900 * b[2] + white * 0.1538520;
        b[3] = 0.86650 * b[3] + white * 0.3104856;
        b[4] = 0.55000 * b[4] + white * 0.5329522;
        b[5] = -0.7616 * b[5] - white * 0.0168980;
        let pink = b[0] + b[1] + b[2] + b[3] + b[4] + b[5] + b[6] + white * 0.5362;
        b[6] = white * 0.115926;
        pink * 0.11
    }
}

/// A biquad filter with the coefficients of the Audio EQ Cookbook (as
/// ffmpeg's `lowpass`, `highpass` and `bandpass` filters use them).
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    x: [f64; 2],
    y: [f64; 2],
}

impl Biquad {
    fn new(b: [f64; 3], a0: f64, a: [f64; 2]) -> Biquad {
        Biquad {
            b: [b[0] / a0, b[1] / a0, b[2] / a0],
            a: [a[0] / a0, a[1] / a0],
            x: [0.0; 2],
            y: [0.0; 2],
        }
    }

    /// Two poles, Q = 0.707.
    fn lowpass(sr: f64, f: f64) -> Biquad {
        let w = f / sr;
        let (s, c) = (sin2pi(w), cos2pi(w));
        let alpha = s / (2.0 * 0.707);
        Biquad::new(
            [(1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0],
            1.0 + alpha,
            [-2.0 * c, 1.0 - alpha],
        )
    }

    fn highpass(sr: f64, f: f64) -> Biquad {
        let w = f / sr;
        let (s, c) = (sin2pi(w), cos2pi(w));
        let alpha = s / (2.0 * 0.707);
        Biquad::new(
            [(1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0],
            1.0 + alpha,
            [-2.0 * c, 1.0 - alpha],
        )
    }

    /// Constant 0 dB peak gain, `octaves` wide.
    fn bandpass_octaves(sr: f64, f: f64, octaves: f64) -> Biquad {
        let w = f / sr;
        let (s, c) = (sin2pi(w), cos2pi(w));
        let w0 = std::f64::consts::TAU * w;
        let u = std::f64::consts::LN_2 / 2.0 * octaves * w0 / s;
        let sinh = (exp(u) - exp(-u)) / 2.0;
        let alpha = s * sinh;
        Biquad::new([alpha, 0.0, -alpha], 1.0 + alpha, [-2.0 * c, 1.0 - alpha])
    }

    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

// ---- the maths, with no platform library ----

/// ln 2 in two parts (fdlibm's), so k·ln 2 is exact in the high part.
const LN2_HI: f64 = 6.931_471_803_691_238e-1;
const LN2_LO: f64 = 1.908_214_929_270_587_7e-10;

/// sin(2πx), for x in cycles. Reduced to a quarter turn, then a Taylor
/// series to x¹⁷ (error under 1e-13).
pub fn sin2pi(x: f64) -> f64 {
    let mut r = x - (x + 0.5).floor(); // [−0.5, 0.5)
    if r > 0.25 {
        r = 0.5 - r;
    } else if r < -0.25 {
        r = -0.5 - r;
    }
    let t = r * std::f64::consts::TAU; // [−π/2, π/2]
    let t2 = t * t;
    let mut p = 1.0 / 355_687_428_096_000.0; // 1/17!
    p = p * -t2 + 1.0 / 1_307_674_368_000.0; // 1/15!
    p = p * -t2 + 1.0 / 6_227_020_800.0; // 1/13!
    p = p * -t2 + 1.0 / 39_916_800.0; // 1/11!
    p = p * -t2 + 1.0 / 362_880.0; // 1/9!
    p = p * -t2 + 1.0 / 5040.0;
    p = p * -t2 + 1.0 / 120.0;
    p = p * -t2 + 1.0 / 6.0;
    p = p * -t2 + 1.0;
    (t * p).clamp(-1.0, 1.0)
}

/// cos(2πx), for x in cycles.
pub fn cos2pi(x: f64) -> f64 {
    sin2pi(x + 0.25)
}

/// eˣ: x = k ln 2 + r with |r| ≤ ln 2 / 2, a Taylor series in r to r¹³,
/// times 2ᵏ made from its bits. 0 below −708.
pub fn exp(x: f64) -> f64 {
    if x < -708.0 {
        return 0.0;
    }
    let x = x.min(709.0);
    let k = (x * std::f64::consts::LOG2_E + 0.5).floor();
    let r = (x - k * LN2_HI) - k * LN2_LO;
    let mut p = 1.0 / 6_227_020_800.0; // 1/13!
    for d in [
        479_001_600.0,
        39_916_800.0,
        3_628_800.0,
        362_880.0,
        40_320.0,
        5040.0,
        720.0,
        120.0,
        24.0,
        6.0,
        2.0,
        1.0,
        1.0,
    ] {
        p = p * r + 1.0 / d;
    }
    p * f64::from_bits(((k as i64 + 1023) as u64) << 52)
}

/// ln x for a finite x > 0 that is not subnormal: x = m·2ᵉ with m in
/// [√½, √2), ln m = 2 atanh((m − 1)/(m + 1)) by its series to s²¹.
pub fn ln(x: f64) -> f64 {
    let bits = x.to_bits();
    let mut e = ((bits >> 52) & 0x7ff) as i64 - 1023;
    let mut m = f64::from_bits((bits & 0x000f_ffff_ffff_ffff) | 0x3ff0_0000_0000_0000);
    if m > std::f64::consts::SQRT_2 {
        m *= 0.5;
        e += 1;
    }
    let s = (m - 1.0) / (m + 1.0);
    let s2 = s * s;
    let mut p = 2.0 / 21.0;
    for k in [19.0, 17.0, 15.0, 13.0, 11.0, 9.0, 7.0, 5.0, 3.0, 1.0] {
        p = p * s2 + 2.0 / k;
    }
    let e = e as f64;
    e * LN2_HI + (e * LN2_LO + s * p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_maths_agrees_with_the_platform_library() {
        let mut worst: f64 = 0.0;
        for k in -20000..=20000 {
            let x = k as f64 * 0.000_731;
            worst = worst.max((sin2pi(x) - (x * std::f64::consts::TAU).sin()).abs());
            worst = worst.max((cos2pi(x) - (x * std::f64::consts::TAU).cos()).abs());
        }
        // A phase of thousands of cycles, as a long tone reaches.
        for k in 0..2000 {
            let x = 12345.0 + k as f64 * 0.377;
            worst = worst.max((sin2pi(x) - (x * std::f64::consts::TAU).sin()).abs() / 1e3);
        }
        assert!(worst < 1e-12, "sin2pi off by {worst}");
        for k in -6900..=6900 {
            let x = k as f64 * 0.1013;
            let (a, b) = (exp(x), x.exp());
            assert!((a - b).abs() <= 4e-15 * b, "exp({x}) = {a}, not {b}");
        }
        assert_eq!(exp(-800.0), 0.0);
        for k in 1..20000 {
            let x = k as f64 * 0.0137 + 1e-6;
            let (a, b) = (ln(x), x.ln());
            assert!(
                (a - b).abs() <= 1e-14 * b.abs().max(1.0),
                "ln({x}) = {a}, not {b}"
            );
        }
    }

    #[test]
    fn every_voice_is_bounded_starts_at_once_and_ends_on_zero() {
        for v in VOICES {
            for rate in [8000, 22050, 44100, 48000, 96000, 192_000] {
                let x = render(v.name, &VoiceOptions::default(), rate).unwrap();
                let peak = x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(
                    peak <= 1.0 && (f64::from(peak) - level(v.name)).abs() < 1e-6,
                    "{} at {rate}: peak {peak}",
                    v.name
                );
                assert!(
                    x[0] != 0.0 || x[1] != 0.0,
                    "{} at {rate} starts late",
                    v.name
                );
                assert_eq!(*x.last().unwrap(), 0.0, "{} at {rate}", v.name);
                assert!(x.iter().all(|s| s.is_finite()));
            }
        }
    }

    #[test]
    fn every_voice_sounds_at_its_highest_pitch() {
        for rate in [8000u32, 44100, 48000] {
            let top = (f64::from(rate) * 0.45 * 0.999).min(20000.0);
            for v in VOICES {
                let pitch = if v.name == "thud" { top / 1.8 } else { top };
                let o = VoiceOptions {
                    pitch: Some(pitch),
                    from: Some(pitch * 0.5),
                    ..Default::default()
                };
                let x = render(v.name, &o, rate).unwrap();
                let peak = x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
                assert!(
                    (f64::from(peak) - level(v.name)).abs() < 1e-6,
                    "{} at {pitch} Hz, {rate}: peak {peak}",
                    v.name
                );
            }
        }
    }

    #[test]
    fn gain_scales_and_the_shortest_voices_still_work() {
        let full = render("thud", &VoiceOptions::default(), 48000).unwrap();
        let half = render_json("thud", r#"{"Gain": 0.5, "Pan": -1}"#, 48000).unwrap();
        let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!((peak(&half) / peak(&full) - 0.5).abs() < 1e-6);
        let silent = render_json("tick", r#"{"Gain": 0}"#, 48000).unwrap();
        assert!(silent.iter().all(|s| *s == 0.0));
        for v in VOICES {
            let o = VoiceOptions {
                length: Some(MIN_LENGTH),
                pitch: Some(1000.0),
                from: Some(500.0),
                ..Default::default()
            };
            let x = render(v.name, &o, MIN_RATE).unwrap();
            assert!(
                x.iter().all(|s| s.is_finite() && s.abs() <= 1.0),
                "{}",
                v.name
            );
        }
    }

    #[test]
    fn bad_names_options_and_rates_are_errors() {
        let e = |name: &str, json: &str, rate| render_json(name, json, rate).unwrap_err().message;
        assert!(e("boing", "", 48000).contains("no built-in voice boing"));
        assert!(e("tone", "", 4000).contains("sample rate"));
        assert!(e("tone", r#"{"Gain": 2}"#, 48000).contains("/Gain 2"));
        assert!(e("tone", r#"{"Pitch": 30000}"#, 48000).contains("/Pitch"));
        assert!(e("tone", r#"{"Pitch": 5000}"#, 8000).contains("too high"));
        assert!(e("thud", r#"{"Pitch": 3000}"#, 8000).contains("1.8 × /Pitch"));
        assert!(e("tone", r#"{"Length": 60}"#, 48000).contains("/Length"));
        assert!(e("glide", r#"{"Length": 6, "Hold": 6}"#, 48000).contains("over 10"));
        assert!(e("tone", r#"{"Volume": 1}"#, 48000).contains("unknown voice option Volume"));
        assert!(e("tone", r#"{"Pitch": "high"}"#, 48000).contains("must be a number"));
        assert!(e("tone", "[1]", 48000).contains("JSON object"));
        assert!(e("tone", "{", 48000).contains("not JSON"));
        let nan = VoiceOptions {
            gain: Some(f64::NAN),
            ..Default::default()
        };
        assert!(render("tone", &nan, 48000).is_err());
        // A key the voice does not read is ignored, even out of range, as
        // /Pan always is.
        assert!(
            render_json(
                "click",
                r#"{"Pitch": 30000, "Length": 0.001, "Pan": 9}"#,
                48000
            )
            .is_ok()
        );
        assert!(render_json("tone", r#"{"From": 1e9, "Hold": -1}"#, 48000).is_ok());
        assert!(render_json("tone", "null", 48000).is_ok());
    }

    /// The fundamental of `x` near `guess` Hz, by autocorrelation over a
    /// window, refined with a parabola through the peak.
    fn pitch_of(x: &[f32], rate: f64, guess: f64) -> f64 {
        let lo = (rate / (guess * 1.1)).floor() as usize;
        let hi = (rate / (guess / 1.1)).ceil() as usize;
        let w = 4096.min(x.len() - hi - 1);
        let ac = |lag: usize| (0..w).map(|i| x[i] as f64 * x[i + lag] as f64).sum::<f64>();
        let (best, _) = (lo..=hi)
            .map(|l| (l, ac(l)))
            .fold((lo, f64::MIN), |b, c| if c.1 > b.1 { c } else { b });
        let (a, b, c) = (ac(best - 1), ac(best), ac(best + 1));
        let shift = 0.5 * (a - c) / (a - 2.0 * b + c);
        rate / (best as f64 + shift)
    }

    fn cents(a: f64, b: f64) -> f64 {
        1200.0 * (a / b).log2()
    }

    #[test]
    fn the_pitched_voices_are_in_tune() {
        for rate in [44100u32, 48000] {
            let sr = f64::from(rate);
            for (name, hz, skip) in [
                ("tone", 440.0, 0.05),
                ("tone", 659.25, 0.05),
                ("pluck", 330.0, 0.05),
                ("pluck", 196.0, 0.05),
                ("pluck", 1046.5, 0.02),
                ("pluck", 2093.0, 0.02),
                ("chime", 880.0, 0.05),
            ] {
                let o = VoiceOptions {
                    pitch: Some(hz),
                    ..Default::default()
                };
                let x = render(name, &o, rate).unwrap();
                let got = pitch_of(&x[(skip * sr) as usize..], sr, hz);
                assert!(
                    cents(got, hz).abs() < 3.0,
                    "{name} {hz} Hz at {rate}: {got}"
                );
            }
            // A glide lands on its pitch and holds it.
            let o = VoiceOptions {
                from: Some(220.0),
                pitch: Some(745.1),
                length: Some(0.9),
                hold: Some(0.45),
                ..Default::default()
            };
            let x = render("glide", &o, rate).unwrap();
            let got = pitch_of(&x[(1.0 * sr) as usize..], sr, 745.1);
            assert!(cents(got, 745.1).abs() < 3.0, "glide at {rate}: {got}");
        }
    }

    #[test]
    fn a_seed_picks_another_noise_and_0_is_the_default() {
        let with = |name: &str, seed: Option<f64>| {
            let o = VoiceOptions {
                seed,
                ..Default::default()
            };
            render(name, &o, 48000).unwrap()
        };
        for v in VOICES {
            let own = with(v.name, None);
            assert_eq!(with(v.name, Some(0.0)), own, "{}", v.name);
            if !v.keys.contains(&"Seed") {
                // A voice with no noise ignores a seed.
                assert_eq!(with(v.name, Some(5.0)), own, "{}", v.name);
                continue;
            }
            let mut seen = vec![own.clone()];
            for seed in [1.0, 2.0, 3.0, 1000.0, MAX_SEED] {
                let x = with(v.name, Some(seed));
                assert_eq!(x, with(v.name, Some(seed)), "{} {seed}", v.name);
                assert_eq!(x.len(), own.len());
                let peak = f64::from(x.iter().fold(0.0f32, |m, s| m.max(s.abs())));
                if matches!(v.name, "click" | "pluck") {
                    // #625: no louder than seed 0, and never past the level.
                    assert!(
                        peak <= level(v.name) + 1e-6,
                        "{} {seed}: peak {peak}",
                        v.name
                    );
                    let rms = |x: &[f32]| {
                        let e: f64 = x.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
                        (e / x.len() as f64).sqrt()
                    };
                    let (r, r0) = (rms(&x), rms(&own));
                    assert!(
                        r <= r0 * (1.0 + 1e-6),
                        "{} {seed}: rms {r} over seed 0's {r0}",
                        v.name
                    );
                    // Turned down to seed 0's loudness, or left at the level.
                    assert!(
                        (r / r0 - 1.0).abs() < 1e-6 || (peak - level(v.name)).abs() < 1e-6,
                        "{} {seed}: rms {r} vs {r0}, peak {peak}",
                        v.name
                    );
                } else {
                    assert!(
                        (peak - level(v.name)).abs() < 1e-6,
                        "{} {seed}: peak {peak}",
                        v.name
                    );
                }
                assert!(x[0] != 0.0 || x[1] != 0.0, "{} {seed} starts late", v.name);
                assert_eq!(*x.last().unwrap(), 0.0, "{} {seed}", v.name);
                assert!(!seen.contains(&x), "{} {seed} repeats a noise", v.name);
                seen.push(x);
            }
        }
        let e = |json: &str| render_json("thud", json, 48000).unwrap_err().message;
        assert!(e(r#"{"Seed": 1.5}"#).contains("whole number"));
        assert!(e(r#"{"Seed": -1}"#).contains("/Seed -1"));
        assert!(e(r#"{"Seed": 2147483648}"#).contains("/Seed"));
        // A seed for a voice with no noise is ignored, as /Pan is.
        assert!(render_json("tone", r#"{"Seed": -1}"#, 48000).is_ok());
    }

    /// The largest fourth difference of `x`, as a multiple of a steady
    /// sine's at `top` Hz and `x`'s peak. The fourth difference of a sine
    /// at f peaks at (2 sin(πf/sr))^4 of its amplitude; a ramp's corner
    /// (a straight ramp's end, #622) is many times that, a smooth turn's
    /// not.
    fn corner(x: &[f64], top: f64, rate: u32) -> f64 {
        let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let bound = peak * (2.0 * (std::f64::consts::PI * top / f64::from(rate)).sin()).powi(4);
        let worst = x
            .windows(5)
            .map(|w| (w[0] - 4.0 * w[1] + 6.0 * w[2] - 4.0 * w[3] + w[4]).abs())
            .fold(0.0f64, f64::max);
        worst / bound
    }

    fn rendered(name: &str, o: &VoiceOptions, rate: u32) -> Vec<f64> {
        render(name, o, rate)
            .unwrap()
            .iter()
            .map(|&v| f64::from(v))
            .collect()
    }

    #[test]
    fn a_glide_has_no_corner_to_tick_at() {
        // #622: the attack's end, the swell to full and the release.
        for (rate, from, to, length, hold) in [
            (48000, 220.0, 600.0, 0.9, 0.45),
            (48000, 220.0, 440.0, 0.9, 0.0),
            (44100, 880.0, 220.0, 0.5, 0.0),
            (48000, 300.0, 1200.0, 0.05, 0.02),
        ] {
            let o = VoiceOptions {
                from: Some(from),
                pitch: Some(to),
                length: Some(length),
                hold: Some(hold),
                ..Default::default()
            };
            let k = corner(&rendered("glide", &o, rate), from.max(to), rate);
            assert!(
                k < 4.0,
                "glide {from} to {to} Hz at {rate}: fourth difference {k:.1} times a sine's"
            );
        }
    }

    #[test]
    fn a_tone_has_no_corner_to_tick_at() {
        // #628: the attack's end and the release's start, as the glide's.
        for (rate, pitch, length) in [
            (48000, 440.0, 0.4),
            (48000, 330.0, 0.25),
            (44100, 220.0, 1.0),
            (48000, 1000.0, 0.03),
        ] {
            let o = VoiceOptions {
                pitch: Some(pitch),
                length: Some(length),
                ..Default::default()
            };
            let k = corner(&rendered("tone", &o, rate), pitch, rate);
            assert!(
                k < 4.0,
                "tone {pitch} Hz for {length} s at {rate}: fourth difference {k:.1} times a sine's"
            );
        }
    }

    #[test]
    fn a_chime_has_no_corner_to_tick_at() {
        // #637: the 2.5 ms attack's two ends. The chime's own ringing has
        // a large fourth difference (its third partial), so the attack's
        // first 6 ms are measured against the next 44 ms of the note: a
        // smooth attack is no sharper than the ringing (1.0 to 1.07), the
        // straight one's corner was 1.5 to 14 times it.
        for (rate, pitch, length) in [
            (48000, 880.0, 1.8),
            (44100, 880.0, 1.8),
            (48000, 660.0, 2.5),
            (48000, 1175.0, 1.2),
            (48000, 1568.0, 1.2),
            (48000, 523.25, 0.6),
        ] {
            let o = VoiceOptions {
                pitch: Some(pitch),
                length: Some(length),
                ..Default::default()
            };
            let x = rendered("chime", &o, rate);
            let d4 = |w: &[f64]| (w[0] - 4.0 * w[1] + 6.0 * w[2] - 4.0 * w[3] + w[4]).abs();
            let sr = f64::from(rate);
            let (a, b) = (samples(sr, 0.006), samples(sr, 0.05));
            let attack = x[..a + 4].windows(5).map(d4).fold(0.0f64, f64::max);
            let ringing = x[a..b].windows(5).map(d4).fold(0.0f64, f64::max);
            let k = attack / ringing;
            assert!(
                k < 1.2,
                "chime {pitch} Hz for {length} s at {rate}: the attack's fourth difference is {k:.2} times the ringing's"
            );
        }
    }

    #[test]
    fn the_end_ramp_has_no_corner_to_tick_at() {
        // #628: every voice's last 2 ms, the ramp to an exact 0, turns
        // smoothly. A voice that is still loud at its end (a short pluck,
        // a thud) has this ramp's corners at nearly full level, so it is
        // tried on a steady sine at full level.
        for rate in [44100u32, 48000] {
            for phase in [0.0, 0.125, 0.25, 0.375] {
                let sr = f64::from(rate);
                let mut x: Vec<f64> = (0..samples(sr, 0.1))
                    .map(|i| sin2pi(1000.0 * i as f64 / sr + phase))
                    .collect();
                end_on_zero(&mut x, sr);
                assert_eq!(*x.last().unwrap(), 0.0);
                let k = corner(&x, 1000.0, rate);
                assert!(
                    k < 2.0,
                    "a sine's end at {rate}, phase {phase}: fourth difference {k:.1} times a sine's"
                );
            }
        }
    }

    #[test]
    fn every_voice_has_a_doc_line_and_known_keys() {
        for v in VOICES {
            assert!(!v.doc.is_empty() && !v.doc.contains('\n'), "{}", v.name);
            assert!(v.keys.iter().all(|k| KEYS.contains(k)), "{}", v.name);
            assert!(v.keys.contains(&"Gain"));
        }
    }
}
