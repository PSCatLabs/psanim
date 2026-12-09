//! The audio contract: the signal names, bands and ranges every producer
//! of audio signals gives a movie (`docs/audio.md`).
//!
//! Sound reaches a movie only as signals and event tracks. Three
//! producers write them: the command line's analyzer (from a file, to a
//! `--signals` CSV), the macOS host's microphone feed and the browser's.
//! They agree on what is here, so one movie runs unchanged on any of them.
//! Nothing here decodes or analyses sound: the engine only reads the
//! numbers.
//!
//! Every value is on one scale, [`scale`]: the amplitude of a sine with
//! the same power, in decibels below full scale, mapped linearly so that
//! [`FLOOR_DB`] and anything quieter is 0 and a full-scale sine is 1.

/// The loudness of the whole signal: `/audio.level signal`, 0 to 1.
pub const LEVEL: &str = "audio.level";

/// The bank of band levels: `/audio.band 16 signalbank`, each 0 to 1;
/// member `k` is the signal `audio.band.k`, lowest band first.
pub const BAND: &str = "audio.band";

/// How many bands the producer gives (a constant signal), so a movie can
/// check that it reads the bank it expects.
pub const BANDS: &str = "audio.bands";

/// An event track: a sound starts (a hit, a note, a click). Every producer
/// gives it; `/audio.onset sinceevent`.
pub const ONSET: &str = "audio.onset";

/// An event track: the beats of the music's tempo, onsets or not. Only the
/// analyzer gives it (it needs the whole file); `/audio.beat sinceevent`.
pub const BEAT: &str = "audio.beat";

/// The left channel's waveform, an optional bank: `/audio.wave.l 128
/// signalbank`, [`WAVE_POINTS`] samples from -1 to 1, oldest first. A
/// producer sets it (it does not record it) before each frame.
pub const WAVE_LEFT: &str = "audio.wave.l";

/// The right channel's waveform, as [`WAVE_LEFT`]; the same as the left
/// from a mono source.
pub const WAVE_RIGHT: &str = "audio.wave.r";

/// The points in each waveform bank.
pub const WAVE_POINTS: usize = 128;

/// The samples a producer at `rate` averages into each waveform point:
/// 8 at 48 kHz, 7 at 44.1 kHz, so the bank spans about 21 ms whatever the
/// rate. The window is `WAVE_POINTS * wave_step(rate)` samples.
///
/// ```
/// use psanim::audio::wave_step;
/// assert_eq!((wave_step(48_000.0), wave_step(44_100.0), wave_step(96_000.0)), (8, 7, 16));
/// ```
pub fn wave_step(rate: f64) -> usize {
    ((rate / 6000.0).round() as usize).max(1)
}

/// A waveform window whose loudest sample, on either channel, is below
/// this (the floor, -60 dB) is silence: the banks read exactly 0.
pub const WAVE_FLOOR: f64 = 0.001;

/// The quietest sound above silence, in decibels relative to a full-scale
/// sine: anything at or below it reads 0.
pub const FLOOR_DB: f64 = -60.0;

/// The lower edge of the lowest band, in hertz.
pub const BAND_LOW_HZ: f64 = 40.0;

/// The upper edge of the highest band, in hertz.
pub const BAND_HIGH_HZ: f64 = 16_000.0;

/// How many bands a producer gives unless it is asked for another number.
pub const DEFAULT_BANDS: usize = 16;

/// The most bands a producer may be asked for.
pub const MAX_BANDS: usize = 64;

/// The analyzer's rows per second: one every 10 ms. Live producers record
/// as often as their audio arrives; `signal` interpolates either way.
pub const ROWS_PER_SECOND: f64 = 100.0;

/// The fewest seconds between two onsets: a producer reports at most one
/// onset in any 50 ms, so an onset track grows by at most 20 events a
/// second. The rule that finds them is in `docs/audio.md`, "Onsets":
/// spectral flux, [`ONSET_BANDS`] bands from a window of [`onset_window`]
/// samples every 10 ms, over an adaptive threshold ([`ONSET_FLOOR`],
/// [`ONSET_RATIO`], [`ONSET_MEAN_FRAMES`], [`ONSET_HOLD_FRAMES`]).
pub const MIN_ONSET_GAP: f64 = 0.05;

/// The onset rule's bands: [`band_edges`] of this many, 40 Hz to 16 kHz.
/// More than the default 16, so a new note inside a sustained chord rises
/// in a band of its own.
pub const ONSET_BANDS: usize = 24;

/// The onset rule's window at `rate`: the smallest power of two at least
/// `rate / 24` samples (about 43 ms; 2048 at 44.1 and 48 kHz, 4096 at
/// 96 kHz, 1024 at 16 kHz). Long enough to tell a bass note from the next
/// band, short enough to see a note start within a frame or two.
///
/// ```
/// use psanim::audio::onset_window;
/// assert_eq!((onset_window(48_000.0), onset_window(44_100.0), onset_window(96_000.0)), (2048, 2048, 4096));
/// ```
pub fn onset_window(rate: f64) -> usize {
    let want = (rate / 24.0).ceil().max(1.0) as usize;
    want.next_power_of_two()
}

/// The onset rule's floor: a frame's flux must be at least this (on the
/// level scale, the mean rise per band) ...
pub const ONSET_FLOOR: f64 = 0.012;

/// ... plus this many times the mean flux of the frames before it ...
pub const ONSET_RATIO: f64 = 0.7;

/// ... over this many frames (0.5 s).
pub const ONSET_MEAN_FRAMES: usize = 50;

/// A frame is an onset only if its flux is at least that of each of this
/// many frames before it (60 ms) and more than the next frame's: so a
/// kick's falling pitch, which keeps the flux up for a while after the
/// hit, is one onset, not two.
pub const ONSET_HOLD_FRAMES: usize = 6;

/// A level from an amplitude: `amplitude` is that of a sine with the same
/// power (√2 × RMS; 1 is full scale). 0 at [`FLOOR_DB`] and below, 1 at
/// full scale, linear in decibels between, clamped to 0..1.
///
/// ```
/// use psanim::audio::scale;
/// assert_eq!(scale(1.0), 1.0);
/// assert!((scale(0.5) - 0.9).abs() < 0.001); // -6 dB
/// assert!(scale(0.001) < 1e-12); // -60 dB
/// assert_eq!(scale(0.0), 0.0);
/// ```
pub fn scale(amplitude: f64) -> f64 {
    if amplitude.is_nan() || amplitude <= 0.0 {
        return 0.0;
    }
    (1.0 + 20.0 * amplitude.log10() / -FLOOR_DB).clamp(0.0, 1.0)
}

/// The `n + 1` edges of `n` bands in hertz, spaced evenly in log frequency
/// from [`BAND_LOW_HZ`] to [`BAND_HIGH_HZ`]: band `k` is
/// `edges[k] <= f < edges[k + 1]`.
///
/// ```
/// let e = psanim::audio::band_edges(16);
/// assert_eq!((e.len(), e[0], e[16]), (17, 40.0, 16_000.0));
/// assert!((e[8] - 800.0).abs() < 1e-9); // the geometric middle
/// ```
pub fn band_edges(n: usize) -> Vec<f64> {
    let n = n.max(1);
    let ratio = BAND_HIGH_HZ / BAND_LOW_HZ;
    (0..=n)
        .map(|k| match k {
            0 => BAND_LOW_HZ,
            k if k == n => BAND_HIGH_HZ,
            k => BAND_LOW_HZ * ratio.powf(k as f64 / n as f64),
        })
        .collect()
}

/// The band of `n` that frequency `hz` falls in, if any.
pub fn band_of(hz: f64, n: usize) -> Option<usize> {
    if !(BAND_LOW_HZ..BAND_HIGH_HZ).contains(&hz) {
        return None;
    }
    let n = n.max(1);
    let k = ((hz / BAND_LOW_HZ).ln() / (BAND_HIGH_HZ / BAND_LOW_HZ).ln() * n as f64) as usize;
    Some(k.min(n - 1))
}
