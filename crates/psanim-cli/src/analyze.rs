//! `psanim analyze` (#192): a sound file into the audio contract's signals
//! (`docs/audio.md`), written as a `--signals` CSV; and `--audio FILE` on
//! `frame`, `sheet`, `check` and `render`, which loads that analysis when
//! `--signals` gives no `audio.*` (decision D3 of #189).
//!
//! The analysis is the contract's reference producer
//! (`crates/psanim/tests/audio_fixture/mod.rs`), as the macOS host and the
//! browser port it: rows of `audio.level` and the `audio.band` bank every
//! 10 ms, each from a Hann window centred on the row (4096 samples at 44.1
//! and 48 kHz, each FFT bin's power shared between the bands by how much
//! of its width falls in each), and `audio.onset` by the spectral-flux
//! rule; then `audio.beat`, the beats of the music, from the onset rule's
//! frames ([`crate::beats`], #193). The engine only reads the numbers;
//! nothing here is in it.
//!
//! **Decoding** (decision D2). A WAV file of integer PCM (8, 16, 24 or 32
//! bits) or floats (32 or 64 bits) is read here, with or without ffmpeg,
//! so its analysis does not depend on ffmpeg. Anything else is decoded
//! by ffmpeg, to 32-bit floats on a pipe at the file's own rate. Several
//! channels are analysed as one, their mean.
//!
//! **The file.** One `#` line first ([`Header`]): the analyzer's version
//! ([`VERSION`]), the options, the SHA-256 of the sound file's bytes and
//! what was decoded. Then the columns, addressed by name: `t`,
//! `audio.level`, `audio.bands` (on the first row only), `audio.band.0`
//! ... `audio.band.N-1`, then the event tracks, `audio.onset!` and
//! `audio.beat!`, and after them any the analyzer adds later
//! ([`Analysis::events`]). An event on a row's
//! time marks that row; one between rows has a row of its own, its other
//! cells empty.
//!
//! **The cache.** `--audio song.ogg` uses `song.csv` beside it when that
//! file's header names this analyzer's version and the sound's hash (the
//! committed sidecar), else an analysis kept in the user's cache folder
//! under the same key ([`crate::cache`]), else analyses the file and keeps
//! it there.
//!
//! **Memory** (#734). The sound is hashed, decoded and analysed a part at a
//! time ([`Analyzer`]); what grows with its length is the analysis, which
//! must fit in `--max-memory-mb` ([`Room`]).

use std::fmt::Write as _;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::cache;
use crate::encode::{Answer, QUIET, is_stuck, tool};
use psanim::Signals;
use psanim::audio;
use sha2::{Digest, Sha256};

/// The analyzer's version, in the header of every file it writes. Raise it
/// whenever the same sound and options would give different numbers (a
/// rule changed, a column added), so a cached or committed analysis made
/// by an older one is made again. Not the program's version: a release
/// that leaves the analysis alone keeps every committed sidecar good.
pub const VERSION: u32 = 2;

/// The sample rates the analyzer takes.
const MIN_RATE: u32 = 1000;
const MAX_RATE: u32 = 768_000;

/// The most rows a second `--rate` may ask for.
pub const MAX_ROWS_PER_SECOND: u32 = 1000;

/// What the analysis is asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// How many bands: 1 to [`audio::MAX_BANDS`].
    pub bands: usize,
    /// Rows a second: 1 to [`MAX_ROWS_PER_SECOND`].
    pub rows: u32,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            bands: audio::DEFAULT_BANDS,
            rows: audio::ROWS_PER_SECOND as u32,
        }
    }
}

impl Options {
    pub fn check(&self) -> Result<(), String> {
        if !(1..=audio::MAX_BANDS).contains(&self.bands) {
            return Err(format!(
                "--bands: {} is not 1 to {}",
                self.bands,
                audio::MAX_BANDS
            ));
        }
        if !(1..=MAX_ROWS_PER_SECOND).contains(&self.rows) {
            return Err(format!(
                "--rate: {} is not 1 to {MAX_ROWS_PER_SECOND} rows a second",
                self.rows
            ));
        }
        Ok(())
    }
}

/// Why there is no analysis: the file's fault (a usage error, exit 2) or
/// the machine's (no ffmpeg, Ctrl-C: exit 3, as `render` reports them).
#[derive(Debug)]
pub enum Failure {
    File(String),
    Machine(String),
}

impl Failure {
    fn map(self, f: impl FnOnce(String) -> String) -> Failure {
        match self {
            Failure::File(m) => Failure::File(f(m)),
            Failure::Machine(m) => Failure::Machine(f(m)),
        }
    }
}

fn interrupted() -> Failure {
    Failure::Machine("interrupted while the sound was analysed".into())
}

/// The heap an analysis may add to the process, for `--max-memory-mb`
/// (#734). The sound itself is read a part at a time; what grows with its
/// length is the analysis: its rows, its frames and its text.
pub struct Room {
    base: usize,
    /// None: no limit.
    max: Option<usize>,
}

impl Room {
    /// Room for `max` more bytes than the process has now.
    pub fn new(max: Option<usize>) -> Room {
        Room {
            base: pscat::memtrack::live_bytes(),
            max,
        }
    }

    /// Whether `more` bytes still fit (0: whether what there is does);
    /// `path` is the sound the refusal names.
    fn fits(&self, more: usize, path: &Path) -> Result<(), Failure> {
        let used = pscat::memtrack::live_bytes().saturating_sub(self.base);
        match self.max {
            Some(max) if used.saturating_add(more) > max => Err(Failure::File(format!(
                "{0} is too long: its analysis does not fit in the memory limit, {1} MiB (--max-memory-mb; `psanim mcp` has --max-memory). Raise the limit, or run `psanim analyze {0} --rate 10` once without one: it writes a smaller analysis beside the sound, which is read first",
                path.display(),
                max >> 20
            ))),
            _ => Ok(()),
        }
    }
}

// --- Decoding ---

trait ReadSeek: Read + Seek {}
impl<T: Read + Seek> ReadSeek for T {}

/// A sound file open for its analysis, read a part at a time: once whole
/// for its hash, then for its samples.
pub struct SoundFile {
    path: PathBuf,
    from: BufReader<Box<dyn ReadSeek>>,
    len: u64,
    /// The SHA-256 of its bytes, in hex.
    pub sha256: String,
    /// The file's size and time when it was opened: none for one that is
    /// no regular file, whose bytes are all in memory.
    stamp: Option<(u64, Option<SystemTime>)>,
}

/// A file's size and when it was last written.
fn stamp(path: &Path) -> io::Result<(u64, Option<SystemTime>)> {
    std::fs::metadata(path).map(|m| (m.len(), m.modified().ok()))
}

impl SoundFile {
    pub fn open(path: &Path) -> io::Result<SoundFile> {
        // A pipe (`<(...)`) can be read only once.
        let (from, stamp): (Box<dyn ReadSeek>, _) = if std::fs::metadata(path)?.is_file() {
            let stamp = stamp(path)?;
            (Box::new(std::fs::File::open(path)?), Some(stamp))
        } else {
            (Box::new(io::Cursor::new(std::fs::read(path)?)), None)
        };
        let mut from = BufReader::with_capacity(64 << 10, from);
        let mut hash = Sha256::new();
        let mut len = 0;
        let mut block = vec![0; 64 << 10];
        loop {
            match from.read(&mut block) {
                Ok(0) => break,
                Ok(n) => {
                    hash.update(&block[..n]);
                    len += n as u64;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(SoundFile {
            path: path.to_path_buf(),
            from,
            len,
            sha256: hex(&hash.finalize()),
            stamp,
        })
    }

    /// Whether the file was written to since it was opened, so that its
    /// samples may not be those of its hash.
    fn changed(&self) -> bool {
        self.stamp.is_some() && stamp(&self.path).ok() != self.stamp
    }
}

/// What a file's samples are, before they are read.
struct Sound {
    rate: u32,
    channels: u32,
    /// Where they are in a WAV file read here; none: ffmpeg reads them.
    wav: Option<Wav>,
}

impl Sound {
    /// `wav` (read here) or `ffmpeg`.
    fn decoder(&self) -> &'static str {
        if self.wav.is_some() { "wav" } else { "ffmpeg" }
    }
}

/// The samples of a WAV file: where they are, and how one is read.
#[derive(Clone, Debug)]
pub struct Wav {
    pub rate: u32,
    pub channels: u32,
    /// Whole frames only, in bytes from the file's start.
    data: Range<u64>,
    /// Bytes a sample.
    width: usize,
    read: fn(&[u8]) -> f64,
}

impl Wav {
    /// How many samples each channel has.
    pub fn samples(&self) -> usize {
        ((self.data.end - self.data.start) / self.frame() as u64) as usize
    }

    fn frame(&self) -> usize {
        self.width * self.channels as usize
    }

    /// The samples in blocks, one channel (the mean of the file's), given
    /// to `take` until it says no (false).
    fn blocks(
        &self,
        from: &mut (impl Read + Seek),
        take: &mut dyn FnMut(&[f32]) -> bool,
    ) -> io::Result<()> {
        from.seek(SeekFrom::Start(self.data.start))?;
        let frame = self.frame();
        let mut bytes = vec![0; frame * (64 << 10)];
        let mut left = self.data.end - self.data.start;
        while left > 0 {
            let n = left.min(bytes.len() as u64) as usize;
            from.read_exact(&mut bytes[..n])?;
            left -= n as u64;
            let block: Vec<f32> = bytes[..n]
                .chunks_exact(frame)
                .map(|f| {
                    let sum: f64 = f.chunks_exact(self.width).map(self.read).sum();
                    (sum / f64::from(self.channels)) as f32
                })
                .collect();
            if !take(&block) {
                break;
            }
        }
        Ok(())
    }
}

fn u16le(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32le(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// Where a WAV file's samples are, if `from`, `len` bytes long, is a RIFF
/// WAVE file this reads: `Ok(None)` when it is not one (or holds a codec
/// this does not read, which ffmpeg may), an error when it is one but
/// broken.
pub fn read_wav(from: &mut (impl Read + Seek), len: u64) -> Result<Option<Wav>, String> {
    let cannot = |e: io::Error| format!("cannot read the WAV file: {e}");
    from.seek(SeekFrom::Start(0)).map_err(cannot)?;
    // The bytes `skip` after the last ones read; the caller has checked
    // that the file has them.
    let mut next = |skip: u64, b: &mut [u8]| -> Result<(), String> {
        io::copy(&mut from.by_ref().take(skip), &mut io::sink()).map_err(cannot)?;
        from.read_exact(b).map_err(cannot)
    };
    let mut head = [0; 12];
    if len < 12 {
        return Ok(None);
    }
    next(0, &mut head)?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return Ok(None);
    }
    let mut at: u64 = 12;
    let mut fmt: Option<(u16, u32, u32, u16)> = None; // format, channels, rate, bits
    let mut skip = 0;
    while at + 8 <= len {
        let mut chunk = [0; 8];
        next(skip, &mut chunk)?;
        let id = &chunk[..4];
        let size = u64::from(u32le(&chunk, 4));
        let body = at + 8;
        let mut read = 0;
        if id == b"fmt " {
            if size < 16 || body + 16 > len {
                return Err("the WAV file's fmt chunk is cut short".into());
            }
            let mut f = [0; 26];
            next(0, &mut f[..16])?;
            read = 16;
            let mut format = u16le(&f, 0);
            let channels = u32::from(u16le(&f, 2));
            let rate = u32le(&f, 4);
            let bits = u16le(&f, 14);
            // WAVE_FORMAT_EXTENSIBLE: the real format is the sub-format
            // GUID's first two bytes.
            if format == 0xFFFE {
                if size < 40 || body + 26 > len {
                    return Err("the WAV file's extensible fmt chunk is cut short".into());
                }
                next(0, &mut f[16..])?;
                read = 26;
                format = u16le(&f, 24);
            }
            fmt = Some((format, channels, rate, bits));
        } else if id == b"data" {
            let Some((format, channels, rate, bits)) = fmt else {
                return Err("the WAV file's data comes before its fmt chunk".into());
            };
            let read: fn(&[u8]) -> f64 = match (format, bits) {
                (1, 8) => |s| (f64::from(s[0]) - 128.0) / 128.0,
                (1, 16) => |s| f64::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0,
                (1, 24) => {
                    |s| f64::from(i32::from_le_bytes([0, s[0], s[1], s[2]]) >> 8) / 8_388_608.0
                }
                (1, 32) => {
                    |s| f64::from(i32::from_le_bytes([s[0], s[1], s[2], s[3]])) / 2_147_483_648.0
                }
                (3, 32) => |s| f64::from(f32::from_le_bytes([s[0], s[1], s[2], s[3]])),
                (3, 64) => |s| f64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]),
                // ADPCM, mu-law and the rest: ffmpeg's to read.
                _ => return Ok(None),
            };
            if channels == 0 || channels > 64 {
                return Err(format!("the WAV file has {channels} channels"));
            }
            if !(MIN_RATE..=MAX_RATE).contains(&rate) {
                return Err(format!(
                    "the WAV file's rate, {rate} Hz, is not {MIN_RATE} to {MAX_RATE}"
                ));
            }
            // A WAV written to a pipe cannot go back to give its data's
            // size: 0xFFFFFFFF (ffmpeg's) or 0 with data after it means
            // "to the end". Any other size past the end (a file cut short)
            // is ffmpeg's to read as well as it can.
            let end = if size == 0xFFFF_FFFF || (size == 0 && body < len) {
                len
            } else if body + size > len {
                return Ok(None);
            } else {
                body + size
            };
            let width = usize::from(bits / 8);
            let frame = width as u64 * u64::from(channels);
            return Ok(Some(Wav {
                rate,
                channels,
                data: body..end - (end - body) % frame,
                width,
                read,
            }));
        }
        // Chunks are padded to an even length.
        at = body + size + (size & 1);
        skip = size + (size & 1) - read;
    }
    Err("the WAV file has no data chunk".into())
}

/// The sample rate and channels of a file's first audio stream, from
/// ffprobe.
fn probe(path: &Path) -> Result<(u32, u32), Failure> {
    let out = tool("ffprobe")
        .args(["-v", "error", "-select_streams", "a:0"])
        .args(["-show_entries", "stream=sample_rate,channels", "-of", "csv=p=0"])
        .arg(path)
        .answer(QUIET, &crate::interrupt::caught)
        .map_err(|e| {
            let e = e.to_string();
            Failure::Machine(if is_stuck(&e) {
                e
            } else {
                format!(
                    "{} is not a WAV file psanim reads itself, and ffprobe (installed with ffmpeg) cannot run: {e}",
                    path.display()
                )
            })
        })?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut it = crate::encode::first_record(&text)
        .split(',')
        .map(|v| v.trim().parse::<u32>().ok());
    match (it.next().flatten(), it.next().flatten()) {
        (Some(rate), Some(channels))
            if (MIN_RATE..=MAX_RATE).contains(&rate) && (1..=64).contains(&channels) =>
        {
            Ok((rate, channels))
        }
        _ => Err(Failure::File(format!(
            "{} holds no audio ffmpeg can read",
            path.display()
        ))),
    }
}

impl SoundFile {
    /// What the file holds: read here if it is a WAV file of PCM or floats,
    /// else by ffmpeg at the file's own rate.
    fn sound(&mut self) -> Result<Sound, Failure> {
        let wav = read_wav(&mut self.from, self.len)
            .map_err(|e| Failure::File(format!("{}: {e}", self.path.display())))?;
        let (rate, channels) = match &wav {
            Some(w) => (w.rate, w.channels),
            None => probe(&self.path)?,
        };
        Ok(Sound {
            rate,
            channels,
            wav,
        })
    }

    /// The samples of `sound`, the file's, in blocks, given to `take`
    /// until it says no (false; from ffmpeg that is an error too). Polls
    /// `stopped` (Ctrl-C) while ffmpeg decodes.
    fn blocks(
        &mut self,
        sound: &Sound,
        stopped: &dyn Fn() -> bool,
        take: &mut dyn FnMut(&[f32]) -> bool,
    ) -> Result<(), Failure> {
        let path = &self.path;
        if let Some(wav) = &sound.wav {
            return wav
                .blocks(&mut self.from, take)
                .map_err(|e| Failure::File(format!("cannot read {}: {e}", path.display())));
        }
        // No cut: 10 million seconds is longer than any file.
        crate::encode::decode_blocks(path, sound.channels, sound.rate, 1e7, stopped, take).map_err(
            |m| {
                if m.starts_with("cannot start") || m.starts_with("interrupted") || is_stuck(&m) {
                    Failure::Machine(m)
                } else {
                    Failure::File(m)
                }
            },
        )
    }
}

// --- The analysis ---

/// An FFT of one size, its twiddles computed once.
struct Fft {
    n: usize,
    cos: Vec<f64>,
    sin: Vec<f64>,
}

impl Fft {
    fn new(n: usize) -> Fft {
        let (sin, cos) = (0..n / 2)
            .map(|k| (-std::f64::consts::TAU * k as f64 / n as f64).sin_cos())
            .unzip();
        Fft { n, cos, sin }
    }

    /// In place, radix 2, unscaled.
    fn forward(&self, re: &mut [f64], im: &mut [f64]) {
        let n = self.n;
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
            let step = n / len;
            for start in (0..n).step_by(len) {
                for k in 0..len / 2 {
                    let (c, s) = (self.cos[k * step], self.sin[k * step]);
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
}

fn hann(n: usize) -> Vec<f64> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos())
        .collect()
}

/// The rows' window at `rate`: the smallest power of two whose bins are no
/// wider than a 4096-sample window's at 48 kHz (4096 at 44.1 and 48 kHz,
/// 8192 at 96 kHz), as the macOS host and the browser choose it.
pub fn window_size(rate: u32) -> usize {
    let widest = 48_000.0 / 4096.0;
    let mut n = 256;
    while f64::from(rate) / n as f64 > widest + 1e-9 {
        n *= 2;
    }
    n
}

/// Which FFT bins each band sums, and with what weight: bin b covers
/// (b - 1/2) to (b + 1/2) bin widths, its power shared between the bands
/// by how much of that width falls in each.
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

/// Each band's amplitude (that of a sine of the band's power) from an FFT.
fn band_amplitudes(bins: &[Vec<(usize, f64)>], re: &[f64], im: &[f64], norm: f64) -> Vec<f64> {
    bins.iter()
        .map(|bs| {
            let p: f64 = bs
                .iter()
                .map(|&(b, w)| w * (re[b] * re[b] + im[b] * im[b]))
                .sum();
            2.0 * (p / norm).sqrt()
        })
        .collect()
}

/// `f(i, re, im)` for each `i` in `range`, in order, on every core, `re`
/// and `im` scratch of `size` for an FFT. Each item is computed alone from
/// the samples, so the result is the same on any number of threads.
/// Stops early, leaving the result short, once `stopped` (Ctrl-C) is up.
fn par_map<T: Send>(
    range: Range<usize>,
    size: usize,
    stopped: &(dyn Fn() -> bool + Sync),
    f: impl Fn(usize, &mut [f64], &mut [f64]) -> T + Sync,
) -> Vec<T> {
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
    let chunk = range.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let parts: Vec<_> = range
            .clone()
            .step_by(chunk)
            .map(|from| {
                let f = &f;
                s.spawn(move || {
                    // Else what it allocates last is never counted, and
                    // [`Room`] misses more with every round.
                    pscat::memtrack::fold_at_thread_exit();
                    let (mut re, mut im) = (vec![0.0; size], vec![0.0; size]);
                    (from..(from + chunk).min(range.end))
                        .take_while(|i| i % 256 != 0 || !stopped())
                        .map(|i| f(i, &mut re, &mut im))
                        .collect::<Vec<T>>()
                })
            })
            .collect();
        parts
            .into_iter()
            .flat_map(|p| p.join().expect("an analysis thread panicked"))
            .collect()
    })
}

/// One row of signals, at the centre of its window.
pub struct Row {
    pub t: f64,
    pub level: f64,
    pub bands: Vec<f64>,
}

/// An analysis: its rows and its event tracks.
pub struct Analysis {
    pub rows: Vec<Row>,
    /// As in [`Made`].
    pub sound_end: Option<f64>,
    pub rests: Vec<(f64, f64)>,
    /// The event tracks, each a name (without the `!`) and its times in
    /// seconds, written as columns in this order after the bands:
    /// `audio.onset`, `audio.beat`. A new track is pushed after them, so a
    /// reader that finds columns by name reads every file alike.
    pub events: Vec<(&'static str, Vec<f64>)>,
}

/// A stretch of a sound: its samples from `from` on. Outside the sound
/// they read 0; the caller has kept every other one it reads.
struct Stretch {
    samples: Vec<f32>,
    from: usize,
}

impl Stretch {
    fn end(&self) -> usize {
        self.from + self.samples.len()
    }

    fn at(&self, i: i64) -> f64 {
        if i < 0 || i as usize >= self.end() {
            0.0
        } else {
            f64::from(self.samples[i as usize - self.from])
        }
    }

    /// Forget the samples before `keep`.
    fn drop_before(&mut self, keep: usize) {
        let n = keep.saturating_sub(self.from).min(self.samples.len());
        self.samples.drain(..n);
        self.from += n;
    }
}

/// How bands are taken from a window of `size` samples at `rate`.
struct Spectrum {
    size: usize,
    window: Vec<f64>,
    bins: Vec<Vec<(usize, f64)>>,
    fft: Fft,
    norm: f64,
}

impl Spectrum {
    fn new(size: usize, rate: u32, bands: usize) -> Spectrum {
        let window = hann(size);
        let sum_w2: f64 = window.iter().map(|x| x * x).sum();
        let bin_hz = f64::from(rate) / size as f64;
        Spectrum {
            size,
            bins: band_bins(&audio::band_edges(bands), bin_hz, size),
            window,
            fft: Fft::new(size),
            norm: size as f64 * sum_w2,
        }
    }

    /// The bands' amplitudes in the Hann window that starts at sample
    /// `first`, and the sum of the samples' squares there.
    fn bands(&self, s: &Stretch, first: i64, re: &mut [f64], im: &mut [f64]) -> (Vec<f64>, f64) {
        let mut sum2 = 0.0;
        for i in 0..self.size {
            let x = s.at(first + i as i64);
            sum2 += x * x;
            re[i] = x * self.window[i];
            im[i] = 0.0;
        }
        self.fft.forward(re, im);
        (band_amplitudes(&self.bins, re, im, self.norm), sum2)
    }
}

/// How many samples come in between two rounds of the analysis: about 20
/// seconds, enough work for every core.
const ROUND: usize = 1 << 20;

/// An analysis being made while the sound comes in, a block at a time: only
/// the last few seconds of samples are kept. Each row and each frame is
/// computed alone from the samples of its window, once they are all here,
/// so the numbers are those of the whole sound at once.
struct Analyzer<'a> {
    rate: u32,
    o: Options,
    /// Asked before each round, since one of a slow or a dense sound may be
    /// hundreds of megabytes.
    room: &'a Room,
    /// The sound's file, for a refusal.
    path: &'a Path,
    round: usize,
    stopped: &'a (dyn Fn() -> bool + Sync),
    sound: Stretch,
    /// The sound's length at the last round.
    seen: usize,
    /// The rows: level and bands every `1 / rows` seconds, each from a Hann
    /// window of [`window_size`] samples centred on the row's time (zeros
    /// outside the sound).
    of_rows: Spectrum,
    rows: Vec<Row>,
    /// The onset rule's bands for each frame of `hop` samples: the
    /// amplitude of each of [`audio::ONSET_BANDS`] bands from a Hann window
    /// of [`audio::onset_window`] samples ending at the frame's end.
    of_frames: Spectrum,
    /// `rate / 100` samples (rounded down, as the live producers cut them).
    hop: usize,
    frames: Vec<Vec<f64>>,
}

impl<'a> Analyzer<'a> {
    fn new(
        rate: u32,
        o: Options,
        room: &'a Room,
        path: &'a Path,
        stopped: &'a (dyn Fn() -> bool + Sync),
    ) -> Analyzer<'a> {
        Analyzer {
            rate,
            o,
            room,
            path,
            round: ROUND,
            stopped,
            sound: Stretch {
                samples: Vec::new(),
                from: 0,
            },
            seen: 0,
            of_rows: Spectrum::new(window_size(rate), rate, o.bands),
            rows: Vec::new(),
            of_frames: Spectrum::new(
                audio::onset_window(f64::from(rate)),
                rate,
                audio::ONSET_BANDS,
            ),
            hop: ((rate as usize) / audio::ROWS_PER_SECOND as usize).max(1),
            frames: Vec::new(),
        }
    }

    /// The next samples. An error when the analysis does not fit, or
    /// `stopped` (Ctrl-C) came up.
    fn push(&mut self, block: &[f32]) -> Result<(), Failure> {
        self.sound.samples.extend_from_slice(block);
        if self.sound.end() - self.seen >= self.round {
            self.advance(false)?;
        }
        Ok(())
    }

    /// Row `r`'s time, and the first sample of its window.
    fn row_window(&self, r: usize) -> (f64, i64) {
        let t = r as f64 / f64::from(self.o.rows);
        let middle = (t * f64::from(self.rate)).round() as i64;
        (t, middle - self.of_rows.size as i64 / 2)
    }

    /// Compute the rows and frames whose windows the sound now fills, or
    /// all that are left when it has ended, and forget the samples no later
    /// one reads.
    fn advance(&mut self, ended: bool) -> Result<(), Failure> {
        let end = self.sound.end();
        self.seen = end;
        let (rows, frames) = if ended {
            let seconds = end as f64 / f64::from(self.rate);
            (
                (seconds * f64::from(self.o.rows)).floor() as usize + 1,
                end.div_ceil(self.hop),
            )
        } else {
            let filled = |r: usize| self.row_window(r).1 + self.of_rows.size as i64 <= end as i64;
            let mut rows = self.rows.len();
            while filled(rows) {
                rows += 1;
            }
            (rows, end / self.hop)
        };
        // What the round adds: its numbers, and the lists that hold them,
        // which are there twice while they are joined and may double.
        let size = |n: usize, item: usize, bands: usize| n * (3 * item + 8 * bands);
        self.room.fits(
            size(
                rows.saturating_sub(self.rows.len()),
                size_of::<Row>(),
                self.o.bands,
            ) + size(
                frames.saturating_sub(self.frames.len()),
                size_of::<Vec<f64>>(),
                audio::ONSET_BANDS,
            ),
            self.path,
        )?;
        let of = &self.of_rows;
        let more = par_map(self.rows.len()..rows, of.size, self.stopped, |r, re, im| {
            let (t, first) = self.row_window(r);
            let (bands, sum2) = of.bands(&self.sound, first, re, im);
            Row {
                t,
                level: audio::scale((2.0 * sum2 / of.size as f64).sqrt()),
                bands: bands.into_iter().map(audio::scale).collect(),
            }
        });
        self.rows.extend(more);
        let of = &self.of_frames;
        let first = |i: usize| ((i + 1) * self.hop) as i64 - of.size as i64;
        let more = par_map(
            self.frames.len()..frames,
            of.size,
            self.stopped,
            |i, re, im| of.bands(&self.sound, first(i), re, im).0,
        );
        self.frames.extend(more);
        let next = self
            .row_window(self.rows.len())
            .1
            .min(first(self.frames.len()));
        self.sound.drop_before(next.max(0) as usize);
        // Stopped, the round is short of rows.
        if (self.stopped)() {
            return Err(interrupted());
        }
        Ok(())
    }

    /// The analysis, the sound having ended, and how many samples it had.
    fn finish(mut self) -> Result<(Analysis, usize), Failure> {
        self.advance(true)?;
        // The onsets and the beats take about a dozen numbers a frame.
        self.room.fits(self.frames.len() * 12 * 8, self.path)?;
        let samples = self.sound.end();
        let bands = self.frames;
        let flux = (0..bands.len()).map(|j| rise(&bands, j, 1.0)).collect();
        let f = Frames {
            hop: self.hop,
            bands,
            flux,
        };
        let onsets = onsets(&f, self.rate);
        let beats = crate::beats::beats(&f.bands, &f.flux, &onsets, f.hop, self.rate, self.stopped);
        let (sound_end, rests) = sounding(&f, samples, self.rate);
        let a = Analysis {
            sound_end,
            rests,
            rows: self.rows,
            events: vec![(audio::ONSET, onsets), (audio::BEAT, beats)],
        };
        if (self.stopped)() {
            return Err(interrupted());
        }
        Ok((a, samples))
    }
}

/// How much frame `j` of `bands` rose since the frame before (silence
/// before the first): the mean over the bands of each one's rise, a fall
/// counting 0, each amplitude divided by `by` before [`audio::scale`].
fn rise(bands: &[Vec<f64>], j: usize, by: f64) -> f64 {
    const QUIET: [f64; audio::ONSET_BANDS] = [0.0; audio::ONSET_BANDS];
    let before: &[f64] = if j == 0 { &QUIET } else { &bands[j - 1] };
    bands[j]
        .iter()
        .zip(before)
        .map(|(&a, &b)| (audio::scale(a / by) - audio::scale(b / by)).max(0.0))
        .sum::<f64>()
        / audio::ONSET_BANDS as f64
}

/// The onset rule's frames: `hop` samples each, their bands and their
/// flux. What the onsets are found from, and the beats.
struct Frames {
    hop: usize,
    bands: Vec<Vec<f64>>,
    flux: Vec<f64>,
}

/// The onsets, in seconds (`docs/audio.md`, "Onsets"): spectral flux over
/// an adaptive threshold, each onset at the start of its frame or of the
/// frame before (#682).
fn onsets(frames: &Frames, rate: u32) -> Vec<f64> {
    let Frames { hop, bands, flux } = frames;
    let time = |i: usize| (i * hop) as f64 / f64::from(rate);
    let mut last_frame: Option<f64> = None;
    let mut out: Vec<f64> = Vec::new();
    for (i, &f) in flux.iter().enumerate() {
        let from = i.saturating_sub(audio::ONSET_MEAN_FRAMES);
        let mean = flux[from..i].iter().sum::<f64>() / audio::ONSET_MEAN_FRAMES as f64;
        let held = flux[i.saturating_sub(audio::ONSET_HOLD_FRAMES)..i]
            .iter()
            .all(|&b| f >= b);
        let next = flux.get(i + 1).copied().unwrap_or(0.0);
        let t = time(i);
        if !(f >= audio::ONSET_FLOOR + audio::ONSET_RATIO * mean
            && held
            && f > next
            && last_frame.is_none_or(|o| t - o >= audio::MIN_ONSET_GAP - 1e-9))
        {
            continue;
        }
        last_frame = Some(t);
        // Timed from the onset frame's loudest band (#682).
        let loudest = bands[i].iter().copied().fold(0.0, f64::max);
        let e = if i >= 1 { time(i - 1) } else { 0.0 };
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

/// Where the sound ends (none in silence), and its rests before that, those
/// that hold no beats by the beats' own rule. A frame is silent when the
/// whole window behind it is, so a silence starts half a window before the
/// first such frame's: within a frame or two of where the ear puts it.
fn sounding(f: &Frames, samples: usize, rate: u32) -> (Option<f64>, Vec<(f64, f64)>) {
    let rate = f64::from(rate);
    let half = audio::onset_window(rate) as f64 / 2.0;
    let from = |i: usize| (((i * f.hop) as f64 - half) / rate).max(0.0);
    let to = |i: usize| (i * f.hop) as f64 / rate;
    let n = f.bands.len();
    let mut end = Some(samples as f64 / rate);
    let mut rests = Vec::new();
    for s in crate::beats::silences(&f.bands, rate / f.hop as f64) {
        if s.end == n {
            end = (s.start > 0).then(|| from(s.start));
        } else if s.start > 0 {
            rests.push((from(s.start), to(s.end)));
        } else if to(s.end) >= crate::beats::REST {
            rests.push((0.0, to(s.end)));
        }
    }
    (end, rests)
}

// --- The file ---

/// The `#` line at the top of an analysis: what made it, and from what.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub version: u32,
    pub options: Options,
    /// The SHA-256 of the sound file's bytes, in hex.
    pub sha256: String,
    pub sample_rate: u32,
    /// The file's channels (0 when ffmpeg decoded it and did not say).
    pub channels: u32,
    pub samples: usize,
    pub decoder: String,
}

const MARK: &str = "# psanim analyze ";

impl Header {
    fn line(&self) -> String {
        format!(
            "{MARK}{}: bands={} rate={} sha256={} sample_rate={} channels={} samples={} decoder={}",
            self.version,
            self.options.bands,
            self.options.rows,
            self.sha256,
            self.sample_rate,
            self.channels,
            self.samples,
            self.decoder
        )
    }

    /// The header of an analysis file, if its first line is one.
    pub fn parse(text: &str) -> Option<Header> {
        let line = text.lines().next()?.strip_prefix(MARK)?;
        let (version, rest) = line.split_once(':')?;
        let mut h = Header {
            version: version.trim().parse().ok()?,
            options: Options::default(),
            sha256: String::new(),
            sample_rate: 0,
            channels: 0,
            samples: 0,
            decoder: String::new(),
        };
        for kv in rest.split_whitespace() {
            let (k, v) = kv.split_once('=')?;
            match k {
                "bands" => h.options.bands = v.parse().ok()?,
                "rate" => h.options.rows = v.parse().ok()?,
                "sha256" => h.sha256 = v.to_string(),
                "sample_rate" => h.sample_rate = v.parse().ok()?,
                "channels" => h.channels = v.parse().ok()?,
                "samples" => h.samples = v.parse().ok()?,
                "decoder" => h.decoder = v.to_string(),
                _ => {}
            }
        }
        Some(h)
    }
}

/// A time as the file writes it: to the microsecond, without trailing
/// zeros past the hundredths (`0.25`, `1.00`, `0.333333`).
fn time_text(t: f64) -> String {
    let mut s = format!("{t:.6}");
    while s.ends_with('0') && s.len() - s.find('.').unwrap_or(0) > 3 {
        s.pop();
    }
    s
}

/// A time's key, the microseconds its text says: an event and a row
/// whose texts agree share a row.
fn key(t: f64) -> i64 {
    (t * 1e6).round() as i64
}

impl Analysis {
    /// The times of the event track `name`.
    pub fn track(&self, name: &str) -> &[f64] {
        self.events
            .iter()
            .find(|(n, _)| *n == name)
            .map_or(&[], |(_, times)| times)
    }

    /// The analysis as a `--signals` CSV, `header` its first line.
    pub fn csv(&self, header: &Header) -> String {
        let n = self.rows.first().map_or(0, |r| r.bands.len());
        let mut out = header.line();
        out.push_str("\nt,");
        out.push_str(audio::LEVEL);
        out.push(',');
        out.push_str(audio::BANDS);
        for k in 0..n {
            let _ = write!(out, ",{}.{k}", audio::BAND);
        }
        for (name, _) in &self.events {
            let _ = write!(out, ",{name}!");
        }
        out.push('\n');
        // Every event's time, in order, with the tracks that have one there.
        let mut marks: std::collections::BTreeMap<i64, Vec<bool>> = Default::default();
        for (k, (_, times)) in self.events.iter().enumerate() {
            for &t in times {
                marks
                    .entry(key(t))
                    .or_insert_with(|| vec![false; self.events.len()])[k] = true;
            }
        }
        let mut marks = marks.into_iter().peekable();
        let cells = |out: &mut String, hit: &[bool]| {
            for &h in hit {
                out.push_str(if h { ",x" } else { "," });
            }
            out.push('\n');
        };
        let empty_row = ",".repeat(2 + n);
        let none = vec![false; self.events.len()];
        for (i, r) in self.rows.iter().enumerate() {
            let k = key(r.t);
            // Events before this row, on rows of their own.
            while let Some((at, hit)) = marks.next_if(|(at, _)| *at < k) {
                out.push_str(&time_text(at as f64 / 1e6));
                out.push_str(&empty_row);
                cells(&mut out, &hit);
            }
            out.push_str(&time_text(r.t));
            let _ = write!(out, ",{:.4}", r.level);
            if i == 0 {
                let _ = write!(out, ",{n}");
            } else {
                out.push(',');
            }
            for b in &r.bands {
                let _ = write!(out, ",{b:.4}");
            }
            match marks.next_if(|(at, _)| *at == k) {
                Some((_, hit)) => cells(&mut out, &hit),
                None => cells(&mut out, &none),
            }
        }
        for (at, hit) in marks {
            out.push_str(&time_text(at as f64 / 1e6));
            out.push_str(&empty_row);
            cells(&mut out, &hit);
        }
        out
    }
}

/// `bytes` in hex.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// What `analyze_file` made.
pub struct Made {
    pub csv: String,
    pub header: Header,
    pub rows: usize,
    pub onsets: usize,
    /// The beats' times, in seconds.
    pub beats: Vec<f64>,
    /// Where the sound ends, in seconds, and its rests of two seconds or
    /// more before that. Not in the CSV, whose levels say as much.
    pub sound_end: Option<f64>,
    pub rests: Vec<(f64, f64)>,
}

/// Analyse a sound file, in no more memory than `room` has.
pub fn analyze_file(
    file: &mut SoundFile,
    o: Options,
    room: &Room,
    stopped: &(dyn Fn() -> bool + Sync),
) -> Result<Made, Failure> {
    let path = file.path.clone();
    let sound = file.sound()?;
    let mut a = Analyzer::new(sound.rate, o, room, &path, stopped);
    // What ended the reading early, if that was not the file's end.
    let mut ended = Ok(());
    let read = file.blocks(&sound, stopped, &mut |block| {
        ended = a.push(block);
        ended.is_ok()
    });
    ended.and(read)?;
    if a.sound.end() == 0 {
        return Err(Failure::File(format!(
            "{} holds no samples",
            path.display()
        )));
    }
    let (a, samples) = a.finish()?;
    if file.changed() {
        return Err(Failure::File(format!(
            "{} was written to while it was read; try again",
            path.display()
        )));
    }
    let header = Header {
        version: VERSION,
        options: o,
        sha256: file.sha256.clone(),
        sample_rate: sound.rate,
        channels: sound.channels,
        samples,
        decoder: sound.decoder().to_string(),
    };
    // A row's text is under 8 bytes a cell.
    room.fits(a.rows.len() * 8 * (o.bands + 4), &path)?;
    Ok(Made {
        csv: a.csv(&header),
        rows: a.rows.len(),
        onsets: a.track(audio::ONSET).len(),
        beats: a.track(audio::BEAT).to_vec(),
        sound_end: a.sound_end,
        rests: a.rests,
        header,
    })
}

// --- `--audio`: the cached analysis ---

/// Whether `a` and `b` name the same file, through links and `..` too:
/// `b` need not exist yet (then its folder is resolved).
pub fn same_file(a: &Path, b: &Path) -> bool {
    let resolve = |p: &Path| -> Option<PathBuf> {
        if let Ok(r) = std::fs::canonicalize(p) {
            return Some(r);
        }
        let parent = p
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        Some(std::fs::canonicalize(parent).ok()?.join(p.file_name()?))
    };
    a == b || matches!((resolve(a), resolve(b)), (Some(x), Some(y)) if x == y)
}

/// The committed sidecar `--audio` looks for, and `analyze` writes by
/// default: the sound file's name with `.csv` for its extension.
pub fn sidecar(audio: &Path) -> PathBuf {
    audio.with_extension("csv")
}

/// Where the cache folder `dir` keeps the analysis of a sound with hash
/// `sha` made with options `o`.
fn cache_file(dir: &Path, sha: &str, o: Options) -> PathBuf {
    cache::file(dir, sha, VERSION, o.bands, o.rows)
}

/// Whether `text` is an analysis of the sound with hash `sha` by this
/// analyzer: its header and its options, `None` if not.
fn current(text: &str, sha: &str) -> Option<Header> {
    Header::parse(text)
        .filter(|h| h.version == VERSION && h.sha256 == sha && h.options.check().is_ok())
}

/// How long the sound file `audio` is, in seconds: by its analysis, beside
/// it or in the cache (where `--audio` has just put it), else as a WAV file,
/// else by ffprobe. None when none of them can say.
pub fn seconds_of(audio: &Path) -> Option<f64> {
    let mut file = SoundFile::open(audio).ok()?;
    let sha = &file.sha256;
    let cached = cache::dir().map(|d| cache_file(&d, sha, Options::default()));
    [Some(sidecar(audio)).filter(|s| s != audio), cached]
        .into_iter()
        .flatten()
        .filter_map(|f| first_line(&f).ok())
        .filter_map(|text| current(&text, sha))
        .find(|h| h.sample_rate > 0)
        .map(|h| (h.samples, h.sample_rate))
        .or_else(|| {
            let w = read_wav(&mut file.from, file.len).ok()??;
            Some((w.samples(), w.rate))
        })
        .map(|(samples, rate)| samples as f64 / f64::from(rate))
        .or_else(|| crate::encode::Soundtrack::probe(audio, &crate::interrupt::caught).ok())
}

/// The first line of a text file (the first 4 KB of it), all of an
/// analysis that says what it is of.
fn first_line(file: &Path) -> io::Result<String> {
    let mut head = Vec::new();
    std::fs::File::open(file)?
        .take(4096)
        .read_to_end(&mut head)?;
    let line = head.split(|b| *b == b'\n').next().unwrap_or(&[]);
    String::from_utf8(line.to_vec()).map_err(io::Error::other)
}

/// The analysis of the sound file `audio` as CSV text, for `--audio`:
/// the sidecar when it is current, else the cache's, else made now (and
/// kept in the cache). `note` tells the user what was done when it was
/// not the sidecar. An analysis that does not fit in `room` is refused.
fn for_audio(audio: &Path, room: &Room, note: &dyn Fn(&str)) -> Result<String, Failure> {
    let mut file = SoundFile::open(audio)
        .map_err(|e| Failure::File(format!("cannot read {}: {e}", audio.display())))?;
    let sha = file.sha256.clone();
    let side = sidecar(audio);
    // Reading `file` takes as much again as its size.
    let fits = |file: &Path| {
        let size = std::fs::metadata(file).map_or(0, |m| m.len());
        room.fits(usize::try_from(size).unwrap_or(usize::MAX), audio)
    };
    let mut options = Options::default();
    if side != audio
        && let Ok(head) = first_line(&side)
    {
        match (current(&head, &sha), Header::parse(&head)) {
            (Some(_), _) => {
                fits(&side)?;
                if let Ok(text) = std::fs::read_to_string(&side) {
                    return Ok(text);
                }
            }
            (None, Some(old)) => {
                if old.options.check().is_ok() {
                    options = old.options;
                }
                note(&format!(
                    "{} is an analysis of another version of {} (or by an older analyzer); analysing it again. `psanim analyze {}` brings it up to date",
                    side.display(),
                    audio.display(),
                    audio.display()
                ));
            }
            // Some other CSV of the same name: not ours to judge.
            (None, None) => {}
        }
    }
    let kept = cache::dir().map(|d| cache_file(&d, &sha, options));
    if let Some(kept) = &kept
        && first_line(kept).is_ok_and(|head| current(&head, &sha).is_some())
    {
        fits(kept)?;
        // Another process may have removed it since.
        if let Ok(text) = cache::read(kept) {
            return Ok(text);
        }
    }
    note(&format!("analysing {}", audio.display()));
    let made = analyze_file(&mut file, options, room, &crate::interrupt::caught)?;
    if let Some(kept) = &kept
        && let Err(e) = cache::keep(kept, &made.csv, cache::LIMIT)
    {
        note(&format!(
            "cannot keep the analysis in {}: {e}",
            kept.display()
        ));
    }
    Ok(made.csv)
}

/// `csv` (an analysis) with every row's time moved by `offset` seconds:
/// the soundtrack's first sample plays at movie time `offset`.
pub fn shifted(csv: String, offset: f64) -> String {
    if offset == 0.0 {
        return csv;
    }
    let mut out = String::with_capacity(csv.len());
    for (i, line) in csv.lines().enumerate() {
        match line.split_once(',') {
            Some((t, rest)) if !line.starts_with('#') && i > 0 => match t.parse::<f64>() {
                Ok(t) => {
                    out.push_str(&time_text(t + offset));
                    out.push(',');
                    out.push_str(rest);
                }
                // The column names.
                Err(_) => out.push_str(line),
            },
            _ => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

/// `csv` (an analysis) with a row of silence (every level and band 0) half
/// a window before the sound and half a window after it, where the
/// analysis would read 0: so a movie reads silence before a soundtrack
/// that starts late (`--audio-offset`) and after one that ends, not the
/// first or the last row held. Not in the file, which stays the
/// producers' contract; added as `--audio` reads it.
pub fn with_silence(csv: String) -> String {
    let (Some(h), Some(columns)) = (Header::parse(&csv), csv.lines().nth(1)) else {
        return csv;
    };
    if h.sample_rate == 0 {
        return csv;
    }
    let columns = columns.to_string();
    let rate = f64::from(h.sample_rate);
    let half = window_size(h.sample_rate) as f64 / 2.0 / rate;
    let mut out = csv;
    if !out.ends_with('\n') {
        out.push('\n');
    }
    for t in [-half, h.samples as f64 / rate + half] {
        out.push_str(&time_text(t));
        for name in columns.split(',').skip(1) {
            out.push(',');
            if name == audio::LEVEL || name.starts_with("audio.band.") {
                out.push('0');
            }
        }
        out.push('\n');
    }
    out
}

/// Whether `signals` already has any of the contract's names, from
/// `--signals`: then `--audio` leaves them alone and analyses nothing.
pub fn has_audio(signals: &Signals) -> bool {
    [audio::LEVEL, audio::BANDS]
        .iter()
        .any(|n| signals.value(n, 0.0).is_some())
        // Any member of the bank, not only the first: a bank has at most
        // `Signals::bank_cap` members.
        || [audio::BAND, audio::WAVE_LEFT, audio::WAVE_RIGHT].iter().any(|bank| {
            (0..1024).any(|k| {
                let name = psanim::signals::bank_name(bank, k);
                signals.value(&name, 0.0).is_some()
            })
        })
        || [audio::ONSET, audio::BEAT]
            .iter()
            .any(|n| signals.last_event(n, f64::MAX).1 > 0)
}

/// `--audio-offset S`: 0 when not given, an error without `--audio`.
pub fn offset(c: &crate::args::Common) -> Result<f64, Failure> {
    let offset: f64 = c
        .extra_num("audio-offset")
        .map_err(Failure::File)?
        .unwrap_or(0.0);
    if !offset.is_finite() {
        return Err(Failure::File(format!(
            "--audio-offset: '{offset}' is not a number of seconds"
        )));
    }
    if c.has("audio-offset") && !c.has("audio") {
        return Err(Failure::File("--audio-offset needs --audio FILE".into()));
    }
    Ok(offset)
}

/// `--audio FILE` and `--audio-offset S` on a command that loads a movie:
/// put the file's analysis into `signals` unless they have `audio.*`.
pub fn attach(c: &crate::args::Common, signals: &mut Signals) -> Result<(), Failure> {
    let offset = offset(c)?;
    let Some(file) = c.extra.get("audio") else {
        return Ok(());
    };
    let file = Path::new(file);
    if !file.is_file() {
        return Err(Failure::File(format!(
            "--audio: no such file {}",
            file.display()
        )));
    }
    if has_audio(signals) {
        return Ok(());
    }
    let quiet = c.quiet || c.json;
    let note = |m: &str| {
        if !quiet {
            eprintln!("note: --audio: {m}");
        }
    };
    let room = Room::new(c.max_memory());
    let signals_of = || {
        let csv = with_silence(for_audio(file, &room, &note)?);
        // Moved, its text is there twice; read, a cell of 7 bytes takes 16,
        // and up to twice that as its track grows.
        room.fits(csv.len().saturating_mul(4), file)?;
        let s = Signals::from_csv(&shifted(csv, offset))
            .map_err(|e| Failure::File(format!("the analysis of {}: {e}", file.display())))?;
        room.fits(0, file)?;
        Ok(s)
    };
    let s = signals_of().map_err(|e: Failure| e.map(|m| format!("--audio: {m}")))?;
    signals.extend(s);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav16(samples: &[f32], rate: u32, channels: u16) -> Vec<u8> {
        let data: Vec<u8> = samples
            .iter()
            .flat_map(|s| ((s.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes())
            .collect();
        let mut b = b"RIFF".to_vec();
        b.extend((36 + data.len() as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend(16u32.to_le_bytes());
        b.extend(1u16.to_le_bytes());
        b.extend(channels.to_le_bytes());
        b.extend(rate.to_le_bytes());
        b.extend((rate * 2 * u32::from(channels)).to_le_bytes());
        b.extend((2 * channels).to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        b
    }

    fn read_wav(bytes: &[u8]) -> Result<Option<Wav>, String> {
        super::read_wav(&mut io::Cursor::new(bytes), bytes.len() as u64)
    }

    /// The analysis of `samples`, which come in blocks of these lengths, in
    /// turn, looked at every `round` samples.
    fn analysis(samples: &[f32], rate: u32, o: Options, blocks: &[usize], round: usize) -> String {
        let room = Room::new(None);
        let mut a = Analyzer::new(rate, o, &room, Path::new(""), &|| false);
        a.round = round;
        let (mut left, mut turn) = (samples, blocks.iter().cycle());
        while !left.is_empty() {
            let (block, rest) = left.split_at((*turn.next().unwrap()).min(left.len()));
            a.push(block).unwrap();
            left = rest;
        }
        let (a, n) = a.finish().unwrap();
        assert_eq!(n, samples.len());
        let ends = format!("{:?} {:?}", a.sound_end, a.rests);
        a.csv(&Header {
            version: VERSION,
            options: o,
            sha256: String::new(),
            sample_rate: rate,
            channels: 1,
            samples: n,
            decoder: ends,
        })
    }

    /// What the workers allocate is counted, though each lives shorter than
    /// the count's 64 KiB step (#734): else [`Room`] sees too little.
    #[test]
    fn what_the_workers_allocate_is_counted() {
        let before = pscat::memtrack::live_bytes();
        let kept: Vec<Vec<Vec<u8>>> = (0..200)
            .map(|_| par_map(0..8, 1, &|| false, |_, _, _| vec![1u8; 60_000]))
            .collect();
        let counted = pscat::memtrack::live_bytes().saturating_sub(before);
        let made: usize = kept.iter().flatten().map(Vec::len).sum();
        // Other tests allocate at the same time, far less than this.
        assert!(counted > made / 2, "{counted} of {made} bytes");
    }

    /// The sound comes in blocks of any length and only its last seconds
    /// are kept (#734): the analysis is that of the whole sound at once.
    #[test]
    fn the_analysis_is_the_same_however_the_sound_comes_in() {
        let sound = |rate: u32, seconds: f64| -> Vec<f32> {
            (0..(seconds * f64::from(rate)) as u32)
                .map(|i| {
                    let t = f64::from(i) / f64::from(rate);
                    // A kick every half second, a rest, and a tone.
                    let kick = (300.0 * t).sin() * (-18.0 * (t % 0.5)).exp();
                    let on = if (4.0..6.5).contains(&t) { 0.0 } else { 0.7 };
                    ((on * kick) + 0.05 * on * (2765.0 * t).sin()) as f32
                })
                .collect()
        };
        let few = Options { bands: 5, rows: 1 };
        let many = Options {
            bands: 64,
            rows: 1000,
        };
        for (rate, seconds, o) in [
            (48_000, 9.317, Options::default()),
            (22_050, 9.0, Options::default()),
            (1000, 30.0, many),
            // Rows further apart than their windows are long.
            (8000, 12.3, few),
            // Shorter than a window, a frame, and one sample.
            (48_000, 0.02, Options::default()),
            (48_000, 0.001, Options::default()),
            (48_000, 0.000_03, many),
        ] {
            let x = sound(rate, seconds);
            let whole = analysis(&x, rate, o, &[x.len()], usize::MAX);
            for (blocks, round) in [
                (&[1, 4096, 333, 7, 20_000][..], 1),
                (&[1021][..], 5000),
                (&[x.len()][..], 1),
                (&[100_000, 3][..], 100_001),
            ] {
                assert!(
                    analysis(&x, rate, o, blocks, round) == whole,
                    "{rate} Hz, {seconds} s, {o:?}: blocks of {blocks:?}, rounds of {round}"
                );
            }
        }
    }

    #[test]
    fn a_wav_file_is_read_as_the_mean_of_its_channels() {
        let b = wav16(&[0.5, -0.5, 0.25, 0.25], 8000, 2);
        let s = read_wav(&b).unwrap().unwrap();
        assert_eq!((s.rate, s.channels, s.samples()), (8000, 2, 2));
        let mut samples = Vec::new();
        s.blocks(&mut io::Cursor::new(&b), &mut |block| {
            samples.extend_from_slice(block);
            true
        })
        .unwrap();
        assert_eq!(samples.len(), 2);
        assert!(samples[0].abs() < 1e-4);
        assert!((samples[1] - 0.25).abs() < 1e-4);
    }

    #[test]
    fn a_broken_wav_file_is_an_error_and_another_file_is_ffmpegs() {
        let b = wav16(&[0.5; 100], 8000, 1);
        // Cut short: the data chunk says more than there is, so ffmpeg's.
        assert!(read_wav(&b[..b.len() - 10]).unwrap().is_none());
        // Written to a pipe: the size unknown, the data to the end.
        for unknown in [0xFFFF_FFFFu32, 0] {
            let mut p = b.clone();
            p[40..44].copy_from_slice(&unknown.to_le_bytes());
            assert_eq!(read_wav(&p).unwrap().unwrap().samples(), 100);
        }
        // No data chunk.
        assert!(read_wav(&b[..36]).unwrap_err().contains("no data"));
        // A fmt chunk cut short.
        assert!(read_wav(&b[..20]).is_err());
        // Not a WAV file at all: ffmpeg's.
        assert!(read_wav(b"OggS\0\0\0\0\0\0\0\0\0\0").unwrap().is_none());
        // A codec this does not read (mu-law): ffmpeg's.
        let mut mu = b.clone();
        mu[20] = 7;
        assert!(read_wav(&mu).unwrap().is_none());
        // Zero channels, a rate out of range.
        let mut z = b.clone();
        z[22] = 0;
        assert!(read_wav(&z).is_err());
        let mut r = b.clone();
        r[24..28].copy_from_slice(&10u32.to_le_bytes());
        assert!(read_wav(&r).is_err());
        // Odd sizes everywhere, and junk: no panic.
        for n in 0..b.len() {
            let _ = read_wav(&b[..n]);
        }
    }

    #[test]
    fn the_fft_matches_a_plain_dft() {
        let n = 64;
        let x: Vec<f64> = (0..n).map(|i| ((i * 7 % 13) as f64 - 6.0) / 6.0).collect();
        let (mut re, mut im) = (x.clone(), vec![0.0; n]);
        Fft::new(n).forward(&mut re, &mut im);
        for k in 0..n {
            let (mut r, mut i) = (0.0, 0.0);
            for (j, v) in x.iter().enumerate() {
                let a = -std::f64::consts::TAU * (j * k) as f64 / n as f64;
                r += v * a.cos();
                i += v * a.sin();
            }
            assert!((re[k] - r).abs() < 1e-9 && (im[k] - i).abs() < 1e-9);
        }
    }

    /// A steady tone in floats, with no 16-bit rounding to hide it, ripples
    /// evenly from frame to frame: that is no beat (#193).
    #[test]
    fn a_tones_ripple_is_no_beat() {
        let at = |i: u32| f64::from(i) / 48_000.0 * std::f64::consts::TAU;
        let tone: Vec<f32> = (0..480_000)
            .map(|i| (0.5 * (440.0 * at(i)).sin()) as f32)
            .collect();
        let swell: Vec<f32> = (0..480_000)
            .map(|i| (0.15 * (330.0 * at(i)).sin() * (1.0 + (0.23 * at(i)).sin())) as f32)
            .collect();
        for sound in [tone, swell] {
            let room = Room::new(None);
            let none = Path::new("");
            let mut a = Analyzer::new(48_000, Options::default(), &room, none, &|| false);
            a.push(&sound).unwrap();
            let (a, _) = a.finish().unwrap();
            assert_eq!(a.track(audio::BEAT), [0.0; 0]);
        }
    }

    #[test]
    fn times_are_written_to_the_microsecond_and_events_find_their_rows() {
        assert_eq!(time_text(0.0), "0.00");
        assert_eq!(time_text(0.25), "0.25");
        assert_eq!(time_text(1.0 / 3.0), "0.333333");
        assert_eq!(time_text(0.123), "0.123");
        let a = Analysis {
            sound_end: None,
            rests: Vec::new(),
            rows: vec![
                Row {
                    t: 0.0,
                    level: 0.0,
                    bands: vec![0.0],
                },
                Row {
                    t: 0.5,
                    level: 0.5,
                    bands: vec![0.25],
                },
            ],
            events: vec![
                ("audio.onset", vec![0.25, 0.5, 0.75]),
                ("audio.beat", vec![0.5]),
            ],
        };
        let h = Header {
            version: VERSION,
            options: Options { bands: 1, rows: 2 },
            sha256: "ab".into(),
            sample_rate: 8000,
            channels: 1,
            samples: 4000,
            decoder: "wav".into(),
        };
        let csv = a.csv(&h);
        assert_eq!(
            csv.lines().skip(1).collect::<Vec<_>>(),
            [
                "t,audio.level,audio.bands,audio.band.0,audio.onset!,audio.beat!",
                "0.00,0.0000,1,0.0000,,",
                "0.25,,,,x,",
                "0.50,0.5000,,0.2500,x,x",
                "0.75,,,,x,",
            ]
        );
        assert_eq!(Header::parse(&csv), Some(h));
        let s = Signals::from_csv(&csv).unwrap();
        assert_eq!(s.last_event("audio.onset", 1.0).1, 3);
        assert_eq!(s.last_event("audio.beat", 1.0), (Some(0.5), 1));
        // Moved by an offset, events and rows alike; the header stays.
        let moved = shifted(csv, 1.5);
        assert!(moved.starts_with(MARK));
        assert!(moved.contains("\n1.75,,,,x,\n2.00,0.5000,,0.2500,x,x\n"));
    }
}
