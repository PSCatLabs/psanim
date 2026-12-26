//! Turning a stream of frames into a file. This is the one part of psanim
//! that depends on the platform: video is encoded by an `ffmpeg` process
//! that reads raw frames on its standard input. PNG sequences need nothing
//! but the interpreter's own encoder.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use crate::atomic::{Staged, StagedDir};

/// The container/codec an output path asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Mp4,
    WebM,
    Gif,
    /// A directory of `frame_00000.png`.
    PngSequence,
    /// VP9 with an alpha channel (yuva420p) in a WebM (#24).
    WebMAlpha,
    /// ProRes 422 HQ in a QuickTime file, opaque (#24).
    ProRes,
    /// ProRes 4444 with an alpha channel in a QuickTime file (#24).
    ProRes4444,
    /// Animated PNG: lossless, with alpha (#24).
    Apng,
    /// Animated WebP, with alpha (#24). Needs an ffmpeg built with libwebp.
    WebP,
    /// FFV1 in a Matroska file: lossless, with alpha (#24).
    Ffv1,
}

impl Format {
    /// Decide from the output path: its extension, or a directory for PNGs.
    pub fn from_path(path: &Path) -> Result<Format, String> {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("mp4") | Some("m4v") | Some("mov") => Ok(Format::Mp4),
            Some("webm") => Ok(Format::WebM),
            Some("gif") => Ok(Format::Gif),
            Some("apng") => Ok(Format::Apng),
            Some("webp") => Ok(Format::WebP),
            None => Ok(Format::PngSequence),
            Some(other) => Err(format!(
                "cannot tell the output format from '.{other}': use .mp4, .webm, .gif, .apng, .webp, a directory name for a PNG sequence, or --format (ffv1 for an .mkv)"
            )),
        }
    }

    /// The format `--format` names (#539, #24).
    pub fn from_name(name: &str) -> Result<Format, String> {
        match name.to_ascii_lowercase().as_str() {
            "mp4" => Ok(Format::Mp4),
            "webm" => Ok(Format::WebM),
            "gif" => Ok(Format::Gif),
            "png" => Ok(Format::PngSequence),
            "webm-alpha" => Ok(Format::WebMAlpha),
            "prores" => Ok(Format::ProRes),
            "prores4444" => Ok(Format::ProRes4444),
            "apng" => Ok(Format::Apng),
            "webp" => Ok(Format::WebP),
            "ffv1" => Ok(Format::Ffv1),
            _ => Err(format!(
                "--format: '{name}' is not a format: use mp4, webm, gif, png (a PNG sequence), webm-alpha, prores, prores4444, apng, webp or ffv1"
            )),
        }
    }

    /// The name ffmpeg's `-f` takes for it.
    pub(crate) fn muxer(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::WebM | Format::WebMAlpha => "webm",
            Format::Gif => "gif",
            Format::ProRes | Format::ProRes4444 => "mov",
            Format::Apng => "apng",
            Format::WebP => "webp",
            Format::Ffv1 => "matroska",
            Format::PngSequence => unreachable!("psanim writes a PNG sequence itself"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4 (H.264, yuv420p)",
            Format::WebM => "webm (VP9, yuv420p)",
            Format::Gif => "gif",
            Format::PngSequence => "png sequence",
            Format::WebMAlpha => "webm (VP9 with alpha, yuva420p)",
            Format::ProRes => "mov (ProRes 422 HQ, yuv422p10le)",
            Format::ProRes4444 => "mov (ProRes 4444 with alpha, yuva444p10le)",
            Format::Apng => "apng (animated PNG, rgba)",
            Format::WebP => "webp (animated WebP with alpha)",
            Format::Ffv1 => "mkv (FFV1 lossless, bgra)",
        }
    }

    /// Whether the frames keep their transparency: these take straight
    /// (not premultiplied) RGBA, the others frames flattened onto the
    /// background colour.
    pub fn keeps_alpha(self) -> bool {
        matches!(
            self,
            Format::PngSequence
                | Format::WebMAlpha
                | Format::ProRes4444
                | Format::Apng
                | Format::WebP
                | Format::Ffv1
        )
    }

    /// The audio codec a soundtrack is muxed with, if the format has sound.
    pub fn audio_codec(self) -> Option<&'static str> {
        match self {
            Format::Mp4 => Some("aac"),
            Format::WebM | Format::WebMAlpha => Some("opus"),
            // QuickTime's usual sound beside ProRes: 16-bit PCM.
            Format::ProRes | Format::ProRes4444 => Some("pcm_s16le"),
            // Lossless beside lossless.
            Format::Ffv1 => Some("flac"),
            _ => None,
        }
    }

    /// The ffmpeg encoder a format added by #24 needs, asked for before
    /// the render so a build without it fails at once (Homebrew's ffmpeg
    /// has no libwebp). The older formats are not asked about: their
    /// ffmpeg calls stay as they were.
    fn needs_encoder(self) -> Option<&'static str> {
        match self {
            Format::WebMAlpha => Some("libvpx-vp9"),
            Format::ProRes | Format::ProRes4444 => Some("prores_ks"),
            Format::Apng => Some("apng"),
            Format::WebP => Some("libwebp_anim"),
            Format::Ffv1 => Some("ffv1"),
            _ => None,
        }
    }

    /// Whether ffmpeg is always told the muxer with `-f`: the formats added
    /// by #24 are, so the temporary file's name does not matter; the older
    /// ones only with `--format`, as before.
    fn always_named(self) -> bool {
        self.needs_encoder().is_some()
    }
}

/// How a GIF's palette is made and its frames dithered onto it
/// (`--gif-colors`, `--gif-dither`, #24). The default is the filter GIFs
/// have always had, word for word.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GifStyle {
    /// Colours in the palette, 2 to 256; `None` leaves ffmpeg's 256.
    pub colors: Option<u32>,
    /// `None` leaves sierra2_4a.
    pub dither: Option<Dither>,
}

/// The fewest and most colours a GIF's palette takes (ffmpeg's palettegen).
pub const GIF_COLORS: std::ops::RangeInclusive<u32> = 2..=256;

/// A way to dither a GIF's frames onto its palette: ffmpeg's paletteuse
/// modes but atkinson, which older ffmpegs lack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dither {
    None,
    /// An ordered 8x8 pattern; its scale (0 to 5, ffmpeg's default 2) is
    /// how strong the crosshatch is, 0 the strongest.
    Bayer(Option<u8>),
    Heckbert,
    FloydSteinberg,
    Sierra2,
    Sierra2_4a,
    Sierra3,
    Burkes,
}

impl Dither {
    pub const NAMES: &'static str = "none, bayer, bayer:0 to bayer:5, heckbert, floyd_steinberg, sierra2, sierra2_4a, sierra3 or burkes";

    pub fn from_name(name: &str) -> Result<Dither, String> {
        let bad = || {
            format!(
                "--gif-dither: '{name}' is not a dither: use {}",
                Self::NAMES
            )
        };
        Ok(match name.to_ascii_lowercase().as_str() {
            "none" => Dither::None,
            "bayer" => Dither::Bayer(None),
            "heckbert" => Dither::Heckbert,
            "floyd_steinberg" => Dither::FloydSteinberg,
            "sierra2" => Dither::Sierra2,
            "sierra2_4a" => Dither::Sierra2_4a,
            "sierra3" => Dither::Sierra3,
            "burkes" => Dither::Burkes,
            other => match other.strip_prefix("bayer:").map(str::parse::<u8>) {
                Some(Ok(n)) if n <= 5 => Dither::Bayer(Some(n)),
                _ => return Err(bad()),
            },
        })
    }

    /// paletteuse's options for it.
    fn options(self) -> String {
        match self {
            Dither::None => "dither=none".into(),
            Dither::Bayer(None) => "dither=bayer".into(),
            Dither::Bayer(Some(n)) => format!("dither=bayer:bayer_scale={n}"),
            Dither::Heckbert => "dither=heckbert".into(),
            Dither::FloydSteinberg => "dither=floyd_steinberg".into(),
            Dither::Sierra2 => "dither=sierra2".into(),
            Dither::Sierra2_4a => "dither=sierra2_4a".into(),
            Dither::Sierra3 => "dither=sierra3".into(),
            Dither::Burkes => "dither=burkes".into(),
        }
    }
}

impl GifStyle {
    /// The `-vf` filter: one palette for the whole film from what changes
    /// between frames, then every frame dithered onto it.
    fn filter(&self) -> String {
        let colors = self
            .colors
            .map(|n| format!(":max_colors={n}"))
            .unwrap_or_default();
        let dither = self.dither.unwrap_or(Dither::Sierra2_4a).options();
        format!("split[a][b];[a]palettegen=stats_mode=diff{colors}[p];[b][p]paletteuse={dither}")
    }
}

/// Straight RGBA from premultiplied, for the formats that keep alpha
/// (ffmpeg's `rgba` input is straight). A clear pixel is all zero.
pub fn unpremultiply_into(premul: &[u8], out: &mut Vec<u8>) {
    out.clear();
    out.reserve(premul.len());
    for p in premul.as_chunks::<4>().0 {
        match p[3] {
            255 => out.extend_from_slice(p),
            0 => out.extend_from_slice(&[0, 0, 0, 0]),
            a => {
                let a = u32::from(a);
                let un = |c: u8| ((u32::from(c) * 255 + a / 2) / a).min(255) as u8;
                out.extend_from_slice(&[un(p[0]), un(p[1]), un(p[2]), a as u8]);
            }
        }
    }
}

/// Whether this ffmpeg has the encoder `name`.
fn has_encoder(name: &str) -> bool {
    tool("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .answer(QUIET, &crate::interrupt::caught)
        .is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .any(|l| l.split_whitespace().nth(1) == Some(name))
        })
}

/// How ffmpeg's AAC encoder is asked for an MP4's sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AacCoder {
    /// `twoloop`, the default before ffmpeg 9.1, and what psanim has
    /// always used there.
    TwoLoop,
    /// 9.1's own default coder, at an average rate (`-aac_rc abr`). 9.1
    /// encodes a frame of sound again and again while it is over the
    /// decoder's buffer (6144 bits a channel), with no limit, so a frame
    /// that never fits is a render that never ends (ffmpeg's issue 26844).
    /// `twoloop` makes such frames of a sound that starts after silence
    /// (#733), and so does this coder at 9.1's default constant rate (#2).
    /// At an average rate it drops a frame's highest bands to meet a limit
    /// that shrinks each time the frame is encoded again, so the frame
    /// comes to fit.
    NmrAbr,
}

impl AacCoder {
    /// The one for the ffmpeg on PATH: `-aac_rc` came with 9.1's coder.
    /// ffmpeg is asked only for a film with `sound` in AAC.
    fn of_ffmpeg(format: Format, sound: bool) -> AacCoder {
        if !sound || format.audio_codec() != Some("aac") {
            return AacCoder::TwoLoop;
        }
        let help = tool("ffmpeg")
            .args(["-hide_banner", "-h", "encoder=aac"])
            .answer(QUIET, &crate::interrupt::caught);
        match help {
            Ok(o) => AacCoder::from_help(&String::from_utf8_lossy(&o.stdout)),
            Err(_) => AacCoder::TwoLoop,
        }
    }

    /// From what `ffmpeg -h encoder=aac` prints.
    fn from_help(help: &str) -> AacCoder {
        let has = |option| {
            help.lines()
                .any(|l| l.split_whitespace().next() == Some(option))
        };
        if has("-aac_rc") {
            AacCoder::NmrAbr
        } else {
            AacCoder::TwoLoop
        }
    }
}

/// The version ffmpeg gives itself (`9.1`, `N-125000-g...`), for a message.
fn ffmpeg_version() -> String {
    // For a message, which an ffmpeg that hangs does not hold up for long.
    tool("ffmpeg")
        .arg("-version")
        .answer(Duration::from_secs(10), &|| false)
        .ok()
        .and_then(|o| {
            let said = String::from_utf8_lossy(&o.stdout).into_owned();
            let version = said.strip_prefix("ffmpeg version ")?;
            version.split_whitespace().next().map(str::to_string)
        })
        .unwrap_or_else(|| "of unknown version".into())
}

/// A soundtrack to mux beside the frames: the file, where its first sample
/// plays in movie time, and the span of the movie this render covers.
#[derive(Clone, Debug)]
pub struct Soundtrack {
    pub path: PathBuf,
    /// The movie time, in seconds, at which the file's first sample plays.
    /// Negative skips into the file.
    pub offset: f64,
    /// The movie time of the render's first frame (`first / fps`).
    pub start: f64,
    /// The length of the render (`frames / fps`).
    pub seconds: f64,
    /// The file's own length, from `ffprobe`.
    pub source_seconds: f64,
    /// Its level in the film, in dB (`--audio-gain`, #195): 0 leaves it
    /// as it is.
    pub gain_db: f64,
    /// What it is and whose (#195), written into the film's container.
    pub credit: crate::credit::Credit,
}

/// How long a cut soundtrack takes to fade out.
const FADE: f64 = 0.05;

impl Soundtrack {
    /// The file's length in seconds, from `ffprobe`, or counted where its
    /// header has none (polling `stopped`, Ctrl-C). `Err(Ok(..))` when the
    /// file holds no audio it can read (the caller's mistake);
    /// `Err(Err(..))` when ffprobe itself cannot run (the machine's).
    pub fn probe(path: &Path, stopped: &dyn Fn() -> bool) -> Result<f64, Result<String, String>> {
        let out = tool("ffprobe")
            .args(["-v", "error", "-select_streams", "a:0"])
            .args([
                "-show_entries",
                "stream=codec_type,start_time,duration:format=duration,format_name,nb_streams",
            ])
            .args(["-of", "json"])
            .arg(path)
            .answer(QUIET, stopped)
            .map_err(|e| {
                Err(format!(
                    "--audio needs ffprobe (installed with ffmpeg): {e}"
                ))
            })?;
        let said: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
        let (stream, file) = (&said["streams"][0], &said["format"]);
        if !out.status.success() || stream["codec_type"] != "audio" {
            return Err(Ok(format!(
                "--audio: {} holds no audio ffmpeg can read{}",
                path.display(),
                match String::from_utf8_lossy(&out.stderr).trim() {
                    "" => String::new(),
                    e => format!(" ({e})"),
                }
            )));
        }
        let number = |v: &serde_json::Value| {
            v.as_str()
                .and_then(|d| d.parse::<f64>().ok())
                .filter(|d| d.is_finite())
        };
        // Matroska gives the length of the file, not of each stream; of a
        // sound that starts some seconds in, ffprobe says that it starts at
        // 0 and is as long as the file. Beside a picture it may be shorter.
        let of_the_file = file["format_name"]
            .as_str()
            .is_some_and(|f| f.starts_with("matroska"))
            && file["nb_streams"].as_u64() != Some(1);
        // The container's length counts from its own zero; the sound starts
        // at the audio stream's start time.
        let start = number(&stream["start_time"]).unwrap_or(0.0).max(0.0);
        if let Some(d) = number(&file["duration"]).filter(|d| *d >= 0.0 && !of_the_file) {
            let own = number(&stream["duration"]).filter(|d| *d > 0.0);
            return Ok((d - start).max(0.0).min(own.unwrap_or(f64::INFINITY)));
        }
        // A file written as it was made (a browser's recording, a pipe)
        // does not say either: the samples are counted (#818).
        const RATE: u32 = 48_000;
        let mut samples = 0usize;
        decode_blocks(path, 1, RATE, 1e7, stopped, &mut |block| {
            samples += block.len();
            true
        })
        .map_err(|e| {
            if stopped() || is_stuck(&e) {
                Err(e)
            } else {
                Ok(format!(
                    "--audio: cannot tell how long {} is: {e}",
                    path.display()
                ))
            }
        })?;
        Ok(samples as f64 / f64::from(RATE))
    }

    /// Whether the file runs past the end of the render, so it is cut there
    /// (with a short fade) rather than padded with silence.
    pub fn is_cut(&self) -> bool {
        self.offset + self.source_seconds > self.start + self.seconds + 1e-6
    }

    /// The audio filter chain for the file as input 1: skip into the file
    /// or delay it so it lines up with the render's first frame, pad with
    /// silence, and cut to exactly the render's length.
    fn filter(&self) -> String {
        self.filter_on(1)
    }

    /// [`Soundtrack::filter`] for the file as input `input`.
    fn filter_on(&self, input: usize) -> String {
        let skip = (self.start - self.offset).max(0.0);
        let delay_ms = ((self.offset - self.start).max(0.0) * 1000.0).max(0.0);
        // Time from the file's first sample, whatever timestamp its container
        // starts the audio at; then skip into it.
        let mut f =
            format!("[{input}:a]asetpts=PTS-STARTPTS,atrim=start={skip:.6},asetpts=PTS-STARTPTS");
        if delay_ms > 0.0 {
            f += &format!(",adelay=delays={delay_ms:.3}:all=1");
        }
        if self.gain_db != 0.0 {
            f += &format!(",volume={:.4}dB", self.gain_db);
        }
        f += &format!(",apad,atrim=end={:.6}", self.seconds);
        if self.is_cut() {
            let d = FADE.min(self.seconds / 2.0);
            f += &format!(",afade=t=out:st={:.6}:d={d:.6}", self.seconds - d);
        }
        f + "[a]"
    }

    /// The soundtrack as it is muxed (lined up, padded, cut and faded as
    /// [`Soundtrack::filter`] has it), decoded to interleaved stereo at
    /// `rate`: what `render` mixes a movie's sounds over (#475). It is
    /// given to `take` as ffmpeg writes it, in blocks of any length, so it
    /// is never all in memory (#704); an error of `take`'s stops ffmpeg
    /// and is this one's, and so is an ffmpeg that fails after some of the
    /// blocks. Polls `stopped` (Ctrl-C) while ffmpeg decodes, and once it
    /// is up kills ffmpeg and stops (#576): a long soundtrack takes
    /// seconds.
    pub fn stream(
        &self,
        rate: u32,
        stopped: &dyn Fn() -> bool,
        take: &mut crate::mix::Sink,
    ) -> Result<(), String> {
        let mut chain = self.filter_on(0);
        if channels_of(&self.path, stopped)? == Some(1) {
            // A mono file on both sides at its own level, as a player plays
            // the mono track muxed without sounds: ffmpeg's own upmix would
            // put it 3 dB down on each.
            chain.truncate(chain.len() - "[a]".len());
            chain += ",pan=stereo|c0=c0|c1=c0[a]";
        }
        // Nothing comes while ffmpeg skips into the file, so the skipped
        // sound's own length is allowed for it: no machine that can play
        // the file is as slow as that.
        let skipped = (self.start - self.offset).clamp(0.0, 1e7);
        let limit = quiet() + Duration::from_secs_f64(skipped);
        let mut cmd = tool("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-i"])
            .arg(&self.path)
            .args(["-filter_complex", &chain, "-map", "[a]"])
            .args(["-f", "f32le", "-ac", "2", "-ar", &rate.to_string(), "-"]);
        let interrupted = || "interrupted while ffmpeg read the soundtrack".to_string();
        let mut refused = None;
        let (mut held, mut block) = (Vec::new(), Vec::new());
        let ran = run_streaming(&mut cmd, limit, stopped, &mut |bytes| {
            // A pipe is read in any lengths: a part of a sample waits.
            held.extend_from_slice(bytes);
            let whole = held.as_chunks::<4>().0;
            let used = 4 * whole.len();
            block.clear();
            block.extend(whole.iter().map(|b| f32::from_le_bytes(*b)));
            held.drain(..used);
            refused = take(&block).err();
            if refused.is_none() {
                Heard::New
            } else {
                Heard::Enough
            }
        })
        .map_err(|e| format!("cannot start ffmpeg to read {}: {e}", self.path.display()))?;
        if let Some(e) = refused {
            return Err(e);
        }
        let (status, said) = match ran {
            Ending::Exited(status, said) => (status, said),
            Ending::Stopped => return Err(interrupted()),
            Ending::Stuck => return Err(stuck_reading(&self.path)),
        };
        // An ffmpeg the terminal's Ctrl-C reached too may have ended early
        // with what it had: never mixed as the whole soundtrack.
        if stopped() {
            return Err(interrupted());
        }
        if !status.success() {
            return Err(format!(
                "ffmpeg could not read the soundtrack {} to mix sounds over it: {}",
                self.path.display(),
                String::from_utf8_lossy(&said).trim()
            ));
        }
        Ok(())
    }
}

/// How many channels a file's first audio stream has, from `ffprobe`: none
/// when it does not say. An error when ffprobe hangs, or `stopped` is up.
fn channels_of(path: &Path, stopped: &dyn Fn() -> bool) -> Result<Option<u32>, String> {
    let out = tool("ffprobe")
        .args(["-v", "error", "-select_streams", "a:0"])
        .args(["-show_entries", "stream=channels", "-of", "csv=p=0"])
        .arg(path)
        .answer(QUIET, stopped);
    match out {
        Ok(out) => Ok(first_record(&String::from_utf8_lossy(&out.stdout))
            .parse()
            .ok()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// [`channels_of`] a file ffmpeg can read as a sound: 1 to 64.
fn sound_channels(path: &Path, stopped: &dyn Fn() -> bool) -> Result<u32, String> {
    channels_of(path, stopped)?
        .filter(|c| (1..=64).contains(c))
        .ok_or_else(|| format!("{} holds no audio ffmpeg can read", path.display()))
}

/// The first stream's record in ffprobe's `-of csv=p=0` output. A
/// container with programs (MPEG-TS) lists its stream twice, once under
/// its program and once by itself, with blank lines between.
pub fn first_record(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
}

/// Whether ffmpeg can read a sound map's file (#194): ffprobe finds an
/// audio stream of 1 to 64 channels in it, what [`decode_mono`] needs
/// first. Checked before a render's first frame for the files only a
/// step's `sound` may name, which are decoded once the frames are done.
pub fn probe_mono(path: &Path, stopped: &dyn Fn() -> bool) -> Result<(), String> {
    sound_channels(path, stopped).map(|_| ())
}

/// A sound file of a sound map (#194) decoded to mono at `rate`: the mean
/// of its channels, as the macOS host plays one, at most `max_seconds`
/// long. Polls `stopped` (Ctrl-C) while ffmpeg decodes.
pub fn decode_mono(
    path: &Path,
    rate: u32,
    max_seconds: f64,
    stopped: &dyn Fn() -> bool,
) -> Result<Vec<f32>, String> {
    let channels = sound_channels(path, stopped)?;
    let mut samples = Vec::new();
    decode_blocks(path, channels, rate, max_seconds, stopped, &mut |block| {
        samples.extend_from_slice(block);
        true
    })?;
    Ok(samples)
}

/// [`decode_mono`] of a file with `channels` channels, given to `take` as
/// ffmpeg writes it, in blocks of any length: the sound is never all in
/// memory. Once `take` says no (false), ffmpeg is stopped and this is an
/// error; so is an ffmpeg that fails after some of the blocks. Time counts
/// from the file's first sample, whatever its container starts it at (as
/// in [`Soundtrack::filter_on`]): `max_seconds` of sound are read (#818).
pub fn decode_blocks(
    path: &Path,
    channels: u32,
    rate: u32,
    max_seconds: f64,
    stopped: &dyn Fn() -> bool,
    take: &mut dyn FnMut(&[f32]) -> bool,
) -> Result<(), String> {
    let mut cmd = tool("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-af", "asetpts=PTS-STARTPTS"])
        .args(["-t", &max_seconds.to_string()])
        .args(["-f", "f32le", "-ac", &channels.to_string()])
        .args(["-ar", &rate.to_string(), "-"]);
    let interrupted = || format!("interrupted while ffmpeg read {}", path.display());
    let frame = 4 * channels as usize;
    // A pipe is read in any lengths: what it has of the next frame waits.
    let (mut held, mut block) = (Vec::new(), Vec::new());
    let ran = run_streaming(&mut cmd, quiet(), stopped, &mut |bytes| {
        held.extend_from_slice(bytes);
        let whole = held.len() - held.len() % frame;
        block.clear();
        block.extend(held[..whole].chunks_exact(frame).map(|f| {
            let of = f.as_chunks::<4>().0;
            let sum: f64 = of.iter().map(|b| f64::from(f32::from_le_bytes(*b))).sum();
            (sum / f64::from(channels)) as f32
        }));
        held.drain(..whole);
        if take(&block) {
            Heard::New
        } else {
            Heard::Enough
        }
    })
    .map_err(|e| format!("cannot start ffmpeg to read {}: {e}", path.display()))?;
    let (status, said) = match ran {
        Ending::Exited(status, said) => (status, said),
        Ending::Stopped => return Err(interrupted()),
        Ending::Stuck => return Err(stuck_reading(path)),
    };
    if stopped() {
        return Err(interrupted());
    }
    if !status.success() {
        return Err(format!(
            "ffmpeg could not read {}: {}",
            path.display(),
            String::from_utf8_lossy(&said).trim()
        ));
    }
    Ok(())
}

/// How long an ffmpeg or ffprobe that psanim waits for may give no sign of
/// getting on before it is stopped (#826): five minutes, as an encoder has
/// ([`STALLED`]).
pub(crate) const QUIET: Duration = Duration::from_secs(300);

/// The most one look at a process adds to how long it has been quiet:
/// psanim suspended, or kept from running by a busy machine, is not a
/// process that hangs.
const LOOK: Duration = Duration::from_secs(1);

/// How long psanim has waited for a process with nothing new from it. Only
/// the waiting counts, not what psanim does with what came.
struct Quiet {
    waited: Duration,
    since: Instant,
}

impl Quiet {
    fn new() -> Quiet {
        Quiet {
            waited: Duration::ZERO,
            since: Instant::now(),
        }
    }

    /// The wait up to `now` counts, up to [`LOOK`] of it.
    fn wait(&mut self, now: Instant) {
        self.waited += now.saturating_duration_since(self.since).min(LOOK);
        self.since = now;
    }
}

/// `ffmpeg` or `ffprobe` as found on PATH; in a test that says so
/// (`tests::StandIn`), a stand-in's.
pub(crate) fn tool(name: &str) -> Command {
    #[cfg(test)]
    if let Some(cmd) = tests::StandIn::tool(name) {
        return cmd;
    }
    Command::new(name)
}

/// [`QUIET`]; in a test with a stand-in, its shorter one.
pub(crate) fn quiet() -> Duration {
    #[cfg(test)]
    if let Some(limit) = tests::StandIn::limit() {
        return limit;
    }
    QUIET
}

/// What came of a part of a process's output.
pub(crate) enum Heard {
    /// It got on.
    New,
    /// It says what it said before.
    Same,
    /// No more is wanted: stop it.
    Enough,
}

/// How a process that was waited for ended.
pub(crate) enum Ending {
    /// By itself: its status, and the last it wrote to stderr.
    Exited(ExitStatus, Vec<u8>),
    /// Killed: `stopped` came up, or what it gave was refused.
    Stopped,
    /// Killed: nothing new came of it for as long as it is given.
    Stuck,
}

/// What ffmpeg's `-progress pipe:1` reports say of how far it is: the
/// sound's time and the bytes written. The speed and the rate change in a
/// stuck ffmpeg's reports too.
#[derive(Default)]
pub(crate) struct Reports {
    line: Vec<u8>,
    at: [Vec<u8>; 2],
}

impl Reports {
    /// Read more of them.
    pub(crate) fn read(&mut self, bytes: &[u8]) -> Heard {
        let mut heard = Heard::Same;
        for &b in bytes {
            if b != b'\n' {
                self.line.push(b);
                continue;
            }
            let line = std::mem::take(&mut self.line);
            for (key, at) in [&b"out_time_us="[..], b"total_size="]
                .iter()
                .zip(&mut self.at)
            {
                if line.starts_with(key) && *at != line {
                    at.clone_from(&line);
                    heard = Heard::New;
                }
            }
        }
        heard
    }
}

const STUCK_WORDS: &str = "stopped making progress";

/// What is said of an ffmpeg stopped while `it` did something, such as
/// `it measured the loudness of the film`.
pub(crate) fn stuck_error(it: &str) -> String {
    format!(
        "ffmpeg {} {STUCK_WORDS} while {it}, and was stopped: it went on running for minutes \
         with nothing to show for it. Try another version of ffmpeg",
        ffmpeg_version()
    )
}

fn stuck_reading(path: &Path) -> String {
    stuck_error(&format!("it read {}", path.display())) + ", or convert the file"
}

/// Whether an error is one of an ffmpeg or ffprobe that was stopped for
/// hanging: the machine's fault, not the file's.
pub(crate) fn is_stuck(e: &str) -> bool {
    e.contains(STUCK_WORDS)
}

/// A question to ffmpeg or ffprobe.
pub(crate) trait Answer {
    /// What `Command::output` gives; an error, and the process gone, when it
    /// has not ended after `limit`, or `stopped` comes up. The last argument is
    /// what the question is about.
    fn answer(
        &mut self,
        limit: Duration,
        stopped: &dyn Fn() -> bool,
    ) -> std::io::Result<std::process::Output>;
}

impl Answer for Command {
    fn answer(
        &mut self,
        limit: Duration,
        stopped: &dyn Fn() -> bool,
    ) -> std::io::Result<std::process::Output> {
        let mut stdout = Vec::new();
        #[cfg(test)]
        let limit = tests::StandIn::answers().map_or(limit, |l| l.min(limit));
        let ran = run_streaming(self, limit, stopped, &mut |bytes| {
            stdout.extend_from_slice(bytes);
            // The limit is for the whole answer: one that never ends is none.
            Heard::Same
        })?;
        let program = Path::new(self.get_program())
            .file_name()
            .unwrap_or_default()
            .display();
        let about = self.get_args().last().unwrap_or_default().display();
        match ran {
            Ending::Exited(status, stderr) => Ok(std::process::Output {
                status,
                stdout,
                stderr,
            }),
            Ending::Stopped => Err(std::io::Error::other(format!(
                "interrupted while {program} was asked about {about}"
            ))),
            Ending::Stuck => Err(std::io::Error::other(format!(
                "{program} {STUCK_WORDS} while it was asked about {about}, and was stopped: \
                 no answer came for minutes"
            ))),
        }
    }
}

/// Run `cmd` with no stdin, giving what it writes to stdout to `take` as
/// it comes, and poll `stopped` while it runs: once that is up, `take` has
/// enough, or `limit` was waited with nothing new from it, kill it (on
/// Windows with what it started, through its Job Object). A `cmd` faster
/// than `take` waits for it, so little is held here.
pub(crate) fn run_streaming(
    cmd: &mut Command,
    limit: Duration,
    stopped: &dyn Fn() -> bool,
    take: &mut dyn FnMut(&[u8]) -> Heard,
) -> std::io::Result<Ending> {
    #[cfg(windows)]
    crate::group::prepare_job(cmd);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    #[cfg(windows)]
    let job = crate::group::job_or_none(&child);
    let mut stdout = child.stdout.take().expect("piped stdout");
    let mut stderr = child.stderr.take().expect("piped stderr");
    let (blocks, block) = std::sync::mpsc::sync_channel::<Vec<u8>>(4);
    std::thread::spawn(move || {
        let mut b = vec![0; 64 << 10];
        while let Ok(n @ 1..) = read(&mut stdout, &mut b) {
            if blocks.send(b[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let err = std::thread::spawn(move || {
        let (mut kept, mut b) = (Vec::new(), vec![0; 16 << 10]);
        while let Ok(n @ 1..) = read(&mut stderr, &mut b) {
            kept.extend_from_slice(&b[..n]);
            if kept.len() > 2 * MAX_SAID {
                kept.drain(..kept.len() - MAX_SAID);
            }
        }
        kept
    });
    let mut open = true;
    let mut quiet = Quiet::new();
    loop {
        let mut end = stopped().then_some(Ending::Stopped);
        if end.is_none() && open {
            let got = block.recv_timeout(TICK);
            quiet.wait(Instant::now());
            match got {
                Ok(bytes) => match take(&bytes) {
                    Heard::New => quiet = Quiet::new(),
                    Heard::Same => quiet.since = Instant::now(),
                    Heard::Enough => end = Some(Ending::Stopped),
                },
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    open = false;
                    quiet = Quiet::new();
                }
            }
        }
        if end.is_none() && quiet.waited >= limit {
            end = Some(Ending::Stuck);
        }
        if let Some(end) = end {
            #[cfg(windows)]
            if let Some(job) = &job {
                job.terminate();
            }
            let _ = child.kill();
            let _ = child.wait();
            // The readers end when the pipes close; not waited for, in case
            // something ffmpeg started still holds one.
            return Ok(end);
        }
        if !open {
            if let Some(status) = child.try_wait()? {
                return Ok(Ending::Exited(status, err.join().unwrap_or_default()));
            }
            std::thread::sleep(TICK);
            quiet.wait(Instant::now());
        }
    }
}

/// How much of the end of what a command says on stderr is kept.
const MAX_SAID: usize = 1 << 20;

/// `r.read`, again when a signal cut it short.
fn read(r: &mut impl std::io::Read, b: &mut [u8]) -> std::io::Result<usize> {
    loop {
        match r.read(b) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            other => return other,
        }
    }
}

/// Why ffmpeg cannot write a video here, if it cannot.
fn ffmpeg_missing() -> Option<String> {
    let version = tool("ffmpeg")
        .arg("-version")
        .answer(QUIET, &crate::interrupt::caught);
    match version {
        Ok(o) if o.status.success() => None,
        Err(e) if is_stuck(&e.to_string()) => Some(e.to_string()),
        _ => Some(
            "ffmpeg was not found on PATH; install it to write video, or give a directory name to write a PNG sequence"
                .into(),
        ),
    }
}

/// The frames an encoder takes: opaque RGBA of this size, at this rate.
#[derive(Clone, Copy, Debug)]
pub struct FrameShape {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

/// Where frames go.
pub enum Encoder {
    Ffmpeg(FfmpegJob),
    /// A PNG sequence: frames are made in `stage`, inside `dir`, and moved
    /// into `dir` when the render has finished.
    Pngs {
        dir: PathBuf,
        stage: StagedDir,
        count: u64,
    },
}

/// An ffmpeg process writing a video to a temporary file beside the
/// target: [`Encoder::finish`] moves the file into place once ffmpeg has
/// exited cleanly. Dropped before that (a frame failed, a later step
/// failed) it stops ffmpeg and removes the file, so the target is never a
/// half-written video.
///
/// One Ctrl-C ends a run that waits on ffmpeg (#539), as when ffmpeg
/// itself waits for a FIFO's reader: a frame's write that ffmpeg does not
/// take is ended by a watcher thread that kills ffmpeg, and
/// [`Encoder::finish`] stops waiting for ffmpeg to exit.
pub struct FfmpegJob {
    shared: Arc<Shared>,
    watcher: Option<std::thread::JoinHandle<()>>,
    stdin: Option<ChildStdin>,
    log: PathBuf,
    /// The temporary file ffmpeg writes. Declared last: removed after
    /// ffmpeg is gone (`Drop` runs first), as Windows cannot remove a file
    /// a process still holds.
    staged: Option<Staged>,
    exited: bool,
}

/// What an [`FfmpegJob`] shares with its watcher.
struct Shared {
    /// Locked for one `try_wait` or `kill` at a time, never across a wait:
    /// std's `Child` knows when it has been reaped, so a kill after that
    /// signals nothing (never a reused pid).
    child: Mutex<Child>,
    /// The starts and ends of frame writes, counted: odd while one is
    /// under way.
    writes: AtomicU64,
    /// Whether the run is stopping (Ctrl-C, or a test's own stop).
    stopped: Box<dyn Fn() -> bool + Send + Sync>,
    /// Set when the job is finished with: the watcher ends.
    done: AtomicBool,
    /// Set once ffmpeg's input is closed: all that is left is its work.
    fed: AtomicBool,
    /// Set when ffmpeg was killed for making no progress ([`follow`]).
    stalled: AtomicBool,
    /// The Job Object ffmpeg runs in (Windows), when the system made one:
    /// what ffmpeg starts is in it too, so a kill reaches the real ffmpeg
    /// when the one on PATH is a launcher that runs it (#495). Closing it
    /// kills what is left.
    #[cfg(windows)]
    job: Option<crate::group::windows::Job>,
}

impl Shared {
    fn child(&self) -> std::sync::MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Kill ffmpeg, and on Windows what it started. Does not reap it.
    fn kill(&self) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.terminate();
        }
        let _ = self.child().kill();
    }
}

/// How often the watcher and [`Encoder::finish`] look.
const TICK: Duration = Duration::from_millis(20);
/// How long a frame's write may go on after the stop before the watcher
/// calls it stuck. A write that ends sooner ends the run the usual way:
/// the pipe closed, and ffmpeg given time to exit by itself.
const STUCK: Duration = Duration::from_millis(100);

/// How many of ffmpeg's progress reports in a row, half a second apart, may
/// say the same before it is stuck: five minutes of work with nothing done.
const STALLED: u32 = 600;

/// Read the reports ffmpeg prints with `-progress pipe:1`, and kill it when
/// `patience` of them in a row show no progress (#733): the same frames,
/// sound time and bytes written, while ffmpeg had work to do. The reports
/// are counted, not the time, so nothing slow is taken for stuck:
///
/// - a slow encoder's reports change with each frame, and a frame it takes
///   from the pipe counts as well;
/// - while ffmpeg waits for psanim's next frame, no report counts;
/// - ffmpeg prints none while it skips into a long soundtrack, writes the
///   end of a large file or is suspended.
fn follow(reports: impl std::io::Read, shared: &Weak<Shared>, patience: u32) {
    let mut report = Vec::new();
    let mut last = None;
    let mut same = 0;
    for line in std::io::BufReader::new(reports).split(b'\n') {
        let Ok(line) = line else { return };
        let key = line.split(|b| *b == b'=').next().unwrap_or_default();
        match key {
            b"frame" | b"out_time_us" | b"total_size" => report.push(line),
            // The last line of each report.
            b"progress" => {
                let Some(shared) = shared.upgrade() else {
                    return;
                };
                let writes = shared.writes.load(Ordering::SeqCst);
                let busy = !writes.is_multiple_of(2) || shared.fed.load(Ordering::SeqCst);
                let now = Some((writes, std::mem::take(&mut report)));
                if !busy || now != last {
                    last = now;
                    same = 0;
                    continue;
                }
                same += 1;
                if same >= patience {
                    shared.stalled.store(true, Ordering::SeqCst);
                    shared.kill();
                    return;
                }
            }
            _ => {}
        }
    }
}

/// What a render says when [`follow`] killed its ffmpeg.
fn stalled_error() -> String {
    format!(
        "ffmpeg {} stopped making progress and was stopped: it went on running for minutes \
         without encoding any more of the video or its sound. Its encoder is stuck on this \
         input; try another version of ffmpeg, or another format (--format webm)",
        ffmpeg_version()
    )
}

/// Kill ffmpeg once the run is stopping and one frame's write has gone on
/// for [`STUCK`] after it: ffmpeg is not reading, and the write would wait
/// for ever. The killed ffmpeg's end of the pipe closes, so the write
/// fails at once.
fn watch(shared: &Shared) {
    let mut seen: Option<(u64, Instant)> = None;
    while !shared.done.load(Ordering::SeqCst) {
        std::thread::sleep(TICK);
        let write = shared.writes.load(Ordering::SeqCst);
        if write.is_multiple_of(2) || !(shared.stopped)() {
            seen = None;
            continue;
        }
        match seen {
            Some((w, since)) if w == write => {
                if since.elapsed() >= STUCK {
                    shared.kill();
                    return;
                }
            }
            _ => seen = Some((write, Instant::now())),
        }
    }
}

impl FfmpegJob {
    /// Start `cmd` (ffmpeg, or a test's stand-in) with frames on its stdin
    /// and what it says in a log, and a watcher for `stopped`. With
    /// `patience`, `cmd` prints progress reports on its stdout, and
    /// [`follow`] kills it after that many with no progress.
    fn spawn(
        cmd: &mut Command,
        staged: Option<Staged>,
        stopped: Box<dyn Fn() -> bool + Send + Sync>,
        patience: Option<u32>,
    ) -> Result<FfmpegJob, String> {
        let (log, log_file) = ffmpeg_log()?;
        // Created suspended, and let run once it is in its job.
        #[cfg(windows)]
        crate::group::prepare_job(cmd);
        let mut child = match cmd
            .stdin(Stdio::piped())
            .stdout(if patience.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stderr(log_file)
            .spawn()
        {
            Ok(child) => child,
            Err(e) => {
                let _ = std::fs::remove_file(&log);
                return Err(format!("cannot start ffmpeg: {e}"));
            }
        };
        #[cfg(windows)]
        let job = crate::group::job_or_none(&child);
        let stdin = child.stdin.take();
        let reports = child.stdout.take();
        let shared = Arc::new(Shared {
            child: Mutex::new(child),
            writes: AtomicU64::new(0),
            stopped,
            done: AtomicBool::new(false),
            fed: AtomicBool::new(false),
            stalled: AtomicBool::new(false),
            #[cfg(windows)]
            job,
        });
        let mut job = FfmpegJob {
            shared: shared.clone(),
            watcher: None,
            stdin,
            log,
            staged,
            exited: false,
        };
        // On an error the job is dropped, which stops ffmpeg.
        if let (Some(reports), Some(patience)) = (reports, patience) {
            // Not joined: it ends with the pipe. It does not keep `Shared`
            // alive, whose drop closes ffmpeg's Job Object on Windows.
            let shared = Arc::downgrade(&shared);
            std::thread::Builder::new()
                .name("ffmpeg-progress".into())
                .spawn(move || follow(reports, &shared, patience))
                .map_err(|e| format!("cannot start a thread to follow ffmpeg: {e}"))?;
        }
        job.watcher = Some(
            std::thread::Builder::new()
                .name("ffmpeg-watcher".into())
                .spawn(move || watch(&shared))
                .map_err(|e| format!("cannot start a thread to watch ffmpeg: {e}"))?,
        );
        Ok(job)
    }

    /// End the watcher; it may have killed ffmpeg already.
    fn stop_watching(&mut self) {
        self.shared.done.store(true, Ordering::SeqCst);
        if let Some(w) = self.watcher.take() {
            let _ = w.join();
        }
    }
}

impl Drop for FfmpegJob {
    fn drop(&mut self) {
        self.stop_watching();
        if !self.exited {
            // Closing the pipe ends ffmpeg by itself; kill it only if it
            // does not. On Windows the kill takes ffmpeg's job, so a
            // launcher that runs the real ffmpeg, as some installs have,
            // does not leave it holding the file (#495).
            drop(self.stdin.take());
            // The watcher is gone: nothing else locks the child now.
            let patience = Instant::now();
            while patience.elapsed() < Duration::from_secs(3) {
                if self.shared.child().try_wait().map_or(true, |s| s.is_some()) {
                    break;
                }
                std::thread::sleep(TICK);
            }
            self.shared.kill();
            let _ = self.shared.child().wait();
            let _ = std::fs::remove_file(&self.log);
        }
    }
}

impl Encoder {
    /// Start an encoder for frames of `shape`.
    /// `quality` is the codec's constant-quality setting (CRF): lower is
    /// better and larger; `None` picks a visually lossless default.
    /// `named`: the format was given with `--format`, so ffmpeg is told it
    /// rather than going by the file's name (`/dev/null` has no extension).
    #[allow(clippy::too_many_arguments)]
    pub fn start(
        format: Format,
        named: bool,
        out: &Path,
        shape: FrameShape,
        quality: Option<u32>,
        gif: &GifStyle,
        looping: bool,
        audio: Option<&Soundtrack>,
    ) -> Result<Encoder, String> {
        if format == Format::PngSequence {
            std::fs::create_dir_all(out)
                .map_err(|e| format!("cannot create {}: {e}", out.display()))?;
            let stage = StagedDir::create(out)
                .map_err(|e| format!("cannot write {}: {e}", out.display()))?;
            return Ok(Encoder::Pngs {
                dir: out.to_path_buf(),
                stage,
                count: 0,
            });
        }
        if let Some(why) = ffmpeg_missing() {
            return Err(why);
        }
        if let Some(encoder) = format.needs_encoder()
            && !has_encoder(encoder)
        {
            return Err(format!(
                "this ffmpeg has no {encoder} encoder, which {} needs{}",
                format.name(),
                if format == Format::WebP {
                    " (ffmpeg built with libwebp has it; Homebrew's does not)"
                } else {
                    ""
                }
            ));
        }
        if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        // ffmpeg writes beside the target under a name of its own, which is
        // renamed into place when it has finished (`-y` overwrites the empty
        // file that holds the name).
        let staged =
            Staged::create(out).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
        let sound = audio.is_some() && format.audio_codec().is_some();
        let mut cmd = Command::new("ffmpeg");
        let patience = patience(&mut cmd, sound, &staged);
        cmd.args(ffmpeg_args(
            format,
            AacCoder::of_ffmpeg(format, sound),
            named,
            shape,
            quality,
            gif,
            looping,
            audio,
            staged.path(),
        ));
        Ok(Encoder::Ffmpeg(FfmpegJob::spawn(
            &mut cmd,
            Some(staged),
            Box::new(crate::interrupt::caught),
            patience,
        )?))
    }

    /// Add one frame. `rgba` is opaque RGBA for video; for a PNG sequence
    /// `png` is called to get the encoded file (which keeps transparency).
    pub fn write(&mut self, rgba: &[u8], png: impl FnOnce() -> Vec<u8>) -> Result<(), String> {
        match self {
            Encoder::Ffmpeg(job) => {
                let log = &job.log;
                let pipe = job
                    .stdin
                    .as_mut()
                    .ok_or("the encoder has already been closed")?;
                // Odd while the write is under way: the watcher kills an
                // ffmpeg that does not take it once Ctrl-C has come.
                job.shared.writes.fetch_add(1, Ordering::SeqCst);
                let written = pipe.write_all(rgba);
                job.shared.writes.fetch_add(1, Ordering::SeqCst);
                written.map_err(|e| {
                    if job.shared.stalled.load(Ordering::SeqCst) {
                        return stalled_error();
                    }
                    let said = std::fs::read_to_string(log).unwrap_or_default();
                    format!("ffmpeg stopped accepting frames ({e}): {}", said.trim())
                })
            }
            Encoder::Pngs { dir, stage, count } => {
                let name = format!("frame_{:05}.png", *count);
                *count += 1;
                std::fs::write(stage.path().join(&name), png())
                    .map_err(|e| format!("cannot write {}: {e}", dir.join(&name).display()))
            }
        }
    }

    /// Finish the file. For video this waits for ffmpeg to exit.
    pub fn finish(self) -> Result<(), String> {
        match self {
            Encoder::Ffmpeg(job) => match job.wait()? {
                Some(staged) => {
                    let target = staged.target().to_path_buf();
                    staged
                        .commit()
                        .map_err(|e| format!("cannot write {}: {e}", target.display()))
                }
                None => Ok(()),
            },
            Encoder::Pngs { dir, stage, count } => {
                stage
                    .commit()
                    .map_err(|e| format!("cannot write {}: {e}", dir.display()))?;
                remove_stale_frames(&dir, count)
            }
        }
    }

    /// Finish the video at `out` (the path [`Encoder::start`] was given)
    /// with what `mix` gives as its sound in place of any soundtrack it was
    /// started with: interleaved stereo at `rate` (#475). ffmpeg
    /// has finished the pictures by then; a second ffmpeg copies them as
    /// they are and encodes the sound beside them, as `mix` makes it, into
    /// a file of its own, which then takes the target's place, so the
    /// target is the video with its sound or untouched. `Ok(false)` when
    /// the video was written in place (a FIFO, `/dev/null`): it went out
    /// without the mix, and `mix` was not called.
    pub fn finish_with_mix(
        self,
        format: Format,
        named: bool,
        out: &Path,
        mix: &mut crate::mix::Feed,
        rate: u32,
        credit: &crate::credit::Credit,
    ) -> Result<bool, String> {
        let Encoder::Ffmpeg(job) = self else {
            self.finish()?;
            return Ok(false);
        };
        let Some(video) = job.wait()? else {
            return Ok(false);
        };
        if video.path() == video.target() {
            return Ok(false);
        }
        // Named as the first was, from the path asked for: its extension
        // names the container when `--format` does not.
        let staged =
            Staged::create(out).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
        let mut cmd = Command::new("ffmpeg");
        let patience = patience(&mut cmd, true, &staged);
        cmd.args(mux_args(
            format,
            AacCoder::of_ffmpeg(format, true),
            named,
            video.path(),
            rate,
            credit,
            staged.path(),
        ));
        let mut second = Encoder::Ffmpeg(FfmpegJob::spawn(
            &mut cmd,
            Some(staged),
            Box::new(crate::interrupt::caught),
            patience,
        )?);
        mix(&mut |samples| {
            for piece in samples.chunks(1 << 16) {
                if crate::interrupt::caught() {
                    // The job, dropped, stops ffmpeg and removes its file.
                    return Err("interrupted while ffmpeg added the sounds to the video".into());
                }
                second.write(&crate::mix::f32le(piece), Vec::new)?;
            }
            Ok(())
        })?;
        second.finish()?;
        // The video without the mix, a temporary file, goes.
        drop(video);
        Ok(true)
    }
}

/// Whether to follow ffmpeg's progress, for a film with sound: ask `cmd`
/// for the reports, before its other arguments, and say how many may show
/// no progress. Not for a video written in place: a FIFO's reader, or its
/// writer's disk, may keep a healthy ffmpeg waiting as long as it likes.
fn patience(cmd: &mut Command, sound: bool, staged: &Staged) -> Option<u32> {
    if !sound || staged.path() == staged.target() {
        return None;
    }
    cmd.args(["-progress", "pipe:1"]);
    Some(STALLED)
}

impl FfmpegJob {
    /// Close ffmpeg's input and wait for it to exit: the file it made,
    /// not yet in place, or `None` for a job with no file of its own.
    fn wait(mut self) -> Result<Option<Staged>, String> {
        drop(self.stdin.take());
        self.shared.fed.store(true, Ordering::SeqCst);
        // Polled, so Ctrl-C ends the wait: an ffmpeg that waits for a
        // FIFO's reader never exits by itself. The job, dropped, gives
        // ffmpeg its time to exit, then kills it.
        let status = loop {
            let exited = self
                .shared
                .child()
                .try_wait()
                .map_err(|e| format!("waiting for ffmpeg: {e}"))?;
            if let Some(status) = exited {
                break status;
            }
            if (self.shared.stopped)() {
                return Err("interrupted while ffmpeg finished the video".into());
            }
            std::thread::sleep(TICK);
        };
        self.stop_watching();
        self.exited = true;
        let said = std::fs::read_to_string(&self.log).unwrap_or_default();
        let _ = std::fs::remove_file(&self.log);
        if !status.success() {
            if self.shared.stalled.load(Ordering::SeqCst) {
                return Err(stalled_error());
            }
            return Err(format!("ffmpeg failed ({status}): {}", said.trim()));
        }
        Ok(self.staged.take())
    }
}

/// ffmpeg's audio encoder arguments for a format with sound.
fn audio_encoder(format: Format, aac: AacCoder) -> &'static [&'static str] {
    match format {
        Format::Mp4 => match aac {
            AacCoder::TwoLoop => &["-c:a", "aac", "-aac_coder", "twoloop", "-b:a", "192k"],
            AacCoder::NmrAbr => &[
                "-c:a",
                "aac",
                "-aac_coder",
                "nmr",
                "-aac_rc",
                "abr",
                "-b:a",
                "192k",
            ],
        },
        // Uncompressed beside ProRes, lossless beside FFV1 (#24).
        Format::ProRes | Format::ProRes4444 => &["-c:a", "pcm_s16le"],
        Format::Ffv1 => &["-c:a", "flac"],
        _ => &["-c:a", "libopus", "-b:a", "128k"],
    }
}

/// ffmpeg's arguments to put the sound `-f f32le` stereo at `rate` on its
/// stdin beside the pictures of `video`, copied as they are, into `dest`:
/// the audio codec and container settings [`ffmpeg_args`] gives `format`.
fn mux_args(
    format: Format,
    aac: AacCoder,
    named: bool,
    video: &Path,
    rate: u32,
    credit: &crate::credit::Credit,
    dest: &Path,
) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    fn add(args: &mut Vec<std::ffi::OsString>, words: &[&str]) {
        args.extend(words.iter().map(Into::into));
    }
    add(
        &mut args,
        &["-hide_banner", "-loglevel", "error", "-y", "-i"],
    );
    args.push(video.into());
    add(
        &mut args,
        &[
            "-f",
            "f32le",
            "-ar",
            &rate.to_string(),
            "-ac",
            "2",
            "-i",
            "-",
        ],
    );
    add(&mut args, &["-map", "0:v", "-map", "1:a", "-c:v", "copy"]);
    // As `ffmpeg_args` encodes a soundtrack.
    add(&mut args, audio_encoder(format, aac));
    if !credit.is_empty() {
        // The credit as given, not the first file's tags over again.
        add(&mut args, &["-map_metadata", "-1"]);
    }
    args.extend(credit.metadata_args(format).into_iter().map(Into::into));
    if format == Format::Mp4 || credit.needs_metadata_tags(format) {
        add(&mut args, &["-movflags", movflags(format, credit)]);
    }
    if named || format.always_named() {
        add(&mut args, &["-f", format.muxer()]);
    }
    args.push(dest.into());
    args
}

/// ffmpeg's arguments for a video of `format` written to `dest`. The
/// formats before #24 keep the arguments they had, word for word (a test
/// holds them), so their files do not change; the MP4's frames have been
/// tagged BT.709 since (#576), which changes its colour tags, not its
/// pixels.
#[allow(clippy::too_many_arguments)]
fn ffmpeg_args(
    format: Format,
    aac: AacCoder,
    named: bool,
    shape: FrameShape,
    quality: Option<u32>,
    gif: &GifStyle,
    looping: bool,
    audio: Option<&Soundtrack>,
    dest: &Path,
) -> Vec<std::ffi::OsString> {
    let mut args: Vec<std::ffi::OsString> = Vec::new();
    fn add(args: &mut Vec<std::ffi::OsString>, words: &[&str]) {
        args.extend(words.iter().map(Into::into));
    }
    let FrameShape { width, height, fps } = shape;
    // The soundtrack's credit (#195), for a film that has its sound.
    let none = crate::credit::Credit::default();
    let credit = audio
        .filter(|_| format.audio_codec().is_some())
        .map_or(&none, |a| &a.credit);
    add(&mut args, &["-hide_banner", "-loglevel", "error", "-y"]);
    add(&mut args, &["-f", "rawvideo", "-pix_fmt", "rgba"]);
    add(&mut args, &["-s", &format!("{width}x{height}")]);
    add(&mut args, &["-r", &format!("{fps}")]);
    add(&mut args, &["-i", "-"]);
    // GIF, APNG and WebP carry no sound; the caller has said so already.
    match audio.filter(|_| format.audio_codec().is_some()) {
        Some(a) => {
            add(&mut args, &["-i"]);
            args.push(a.path.clone().into());
            add(&mut args, &["-filter_complex", &a.filter()]);
            add(&mut args, &["-map", "0:v", "-map", "[a]"]);
            add(&mut args, audio_encoder(format, aac));
        }
        None => add(&mut args, &["-an"]),
    }
    // yuv420p needs even dimensions; pad by a pixel when they are odd.
    let even = "pad=ceil(iw/2)*2:ceil(ih/2)*2";
    // The same, with a clear pad for a format that keeps alpha.
    let even_clear = "pad=ceil(iw/2)*2:ceil(ih/2)*2:color=black@0";
    // RGB to BT.709 YUV, limited range, then the pixel format named after
    // it: the matrix the MP4 and ProRes are tagged with, said outright
    // (#631). ffmpeg 9.0.2 converts with it for the encoder's
    // `-colorspace bt709` unasked (measured: the frames decode the same
    // with and without this), but an ffmpeg whose own conversion is BT.601
    // would make BT.601 pixels under a BT.709 tag.
    let to_bt709 = "scale=out_color_matrix=bt709:out_range=tv,format=";
    // BT.709 primaries and transfer on the frames themselves. ffmpeg
    // (9.0.2, where it was measured) takes an encoder's primaries and
    // transfer from its frames, over `-color_primaries` and `-color_trc`,
    // and frames made from RGB carry none: without this the file says
    // `unknown` for both, and only the colour space is tagged (#576). A
    // tag on each frame: no pixel changes.
    let tag_bt709 = "setparams=color_primaries=bt709:color_trc=bt709";
    // BT.709 tags so players do not guess.
    let bt709 = [
        "-colorspace",
        "bt709",
        "-color_primaries",
        "bt709",
        "-color_trc",
        "bt709",
    ];
    match format {
        Format::Mp4 => {
            add(
                &mut args,
                &["-vf", &format!("{even},{to_bt709}yuv420p,{tag_bt709}")],
            );
            add(&mut args, &["-c:v", "libx264", "-preset", "medium"]);
            add(&mut args, &["-crf", &quality.unwrap_or(16).to_string()]);
            add(&mut args, &["-pix_fmt", "yuv420p"]);
            add(&mut args, &bt709);
            // faststart so a browser can begin playing before the whole
            // file arrives.
            add(&mut args, &["-movflags", movflags(format, credit)]);
        }
        Format::WebM | Format::WebMAlpha => {
            // The tags say what the pixels are (#629): ffmpeg converts the
            // RGB frames with the BT.601 matrix here (measured, 9.0.2: red
            // is Y 81, not BT.709's 63), so the matrix is tagged smpte170m,
            // with BT.709 primaries and transfer as the MP4's, on the
            // frames as the MP4's are. The matrix tag leaves the
            // conversion as it was: decoded frames are identical.
            let alpha = format == Format::WebMAlpha;
            let pad = if alpha { even_clear } else { even };
            add(&mut args, &["-vf", &format!("{pad},{tag_bt709}")]);
            add(&mut args, &["-c:v", "libvpx-vp9", "-b:v", "0"]);
            add(&mut args, &["-crf", &quality.unwrap_or(28).to_string()]);
            add(
                &mut args,
                &["-row-mt", "1", "-deadline", "good", "-cpu-used", "2"],
            );
            add(
                &mut args,
                &["-pix_fmt", if alpha { "yuva420p" } else { "yuv420p" }],
            );
            add(
                &mut args,
                &[
                    "-colorspace",
                    "smpte170m",
                    "-color_primaries",
                    "bt709",
                    "-color_trc",
                    "bt709",
                ],
            );
        }
        Format::Gif => {
            add(&mut args, &["-vf", &gif.filter()]);
            add(&mut args, &["-loop", if looping { "0" } else { "-1" }]);
        }
        Format::ProRes => {
            // 4:2:2 halves the width's chroma: an odd width is padded. The
            // matrix is BT.709, as tagged, said outright as the MP4's.
            add(
                &mut args,
                &["-vf", &format!("{even},{to_bt709}yuv422p10le,{tag_bt709}")],
            );
            add(
                &mut args,
                &["-c:v", "prores_ks", "-profile:v", "3", "-vendor", "apl0"],
            );
            add(&mut args, &["-pix_fmt", "yuv422p10le"]);
            add(&mut args, &bt709);
        }
        Format::ProRes4444 => {
            add(
                &mut args,
                &["-vf", &format!("{to_bt709}yuva444p10le,{tag_bt709}")],
            );
            add(
                &mut args,
                &["-c:v", "prores_ks", "-profile:v", "4", "-vendor", "apl0"],
            );
            add(
                &mut args,
                &["-pix_fmt", "yuva444p10le", "-alpha_bits", "16"],
            );
            add(&mut args, &bt709);
        }
        Format::Apng => {
            add(
                &mut args,
                &["-c:v", "apng", "-pred", "mixed", "-pix_fmt", "rgba"],
            );
            add(&mut args, &["-plays", if looping { "0" } else { "1" }]);
        }
        Format::WebP => {
            add(
                &mut args,
                &["-c:v", "libwebp_anim", "-lossless", "0", "-quality", "90"],
            );
            add(&mut args, &["-pix_fmt", "yuva420p"]);
            add(&mut args, &["-loop", if looping { "0" } else { "1" }]);
        }
        Format::Ffv1 => {
            // Level 3, every frame a keyframe: the archival setting. bgra
            // is the input's bytes reordered, so nothing is lost.
            add(
                &mut args,
                &["-c:v", "ffv1", "-level", "3", "-g", "1", "-pix_fmt", "bgra"],
            );
        }
        Format::PngSequence => unreachable!("psanim writes a PNG sequence itself"),
    }
    args.extend(credit.metadata_args(format).into_iter().map(Into::into));
    if format != Format::Mp4 && credit.needs_metadata_tags(format) {
        add(&mut args, &["-movflags", movflags(format, credit)]);
    }
    if named || format.always_named() {
        add(&mut args, &["-f", format.muxer()]);
    }
    args.push(dest.into());
    args
}

/// The `-movflags` of an MP4 (faststart, so a browser can begin playing
/// before the whole file arrives) or of a QuickTime film, with
/// `use_metadata_tags` when the soundtrack's credit needs it (#195).
fn movflags(format: Format, credit: &crate::credit::Credit) -> &'static str {
    match (format == Format::Mp4, credit.needs_metadata_tags(format)) {
        (true, true) => "+faststart+use_metadata_tags",
        (true, false) => "+faststart",
        _ => "+use_metadata_tags",
    }
}

/// A new file in the system's temporary directory for what ffmpeg says,
/// named for this process and this encoder.
fn ffmpeg_log() -> Result<(PathBuf, std::fs::File), String> {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        let log = std::env::temp_dir().join(format!(
            "psanim-ffmpeg-{}-{}.log",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&log)
        {
            Ok(f) => return Ok((log, f)),
            // A dead process's log under the same name: take the next.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("cannot create a log file: {e}")),
        }
    }
}

/// Remove the `frame_NNNNN.png` files numbered `count` or later, left by an
/// earlier, longer render into the same directory, so the sequence holds
/// this render's frames and no others. Other files are left alone.
fn remove_stale_frames(dir: &Path, count: u64) -> Result<(), String> {
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(index) = name
            .to_str()
            .and_then(|n| n.strip_prefix("frame_"))
            .and_then(|n| n.strip_suffix(".png"))
            .filter(|d| d.len() >= 5 && d.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|d| d.parse::<u64>().ok())
        else {
            continue;
        };
        if index >= count {
            let path = entry.path();
            std::fs::remove_file(&path)
                .map_err(|e| format!("cannot remove the stale frame {}: {e}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in for an ffmpeg that waits on something else (a FIFO's
    /// reader) and never reads its stdin.
    fn deaf_encoder() -> Command {
        if cfg!(windows) {
            let mut c = Command::new("ping");
            c.args(["-n", "60", "127.0.0.1"]);
            c
        } else {
            let mut c = Command::new("sleep");
            c.arg("60");
            c
        }
    }

    /// Whether the stand-in has exited, within a few seconds.
    fn exits(shared: &Shared) -> bool {
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(5) {
            if shared.child().try_wait().unwrap().is_some() {
                return true;
            }
            std::thread::sleep(TICK);
        }
        false
    }

    /// A stop that comes `ms` milliseconds from now.
    fn stop_after(ms: u64) -> Box<dyn Fn() -> bool + Send + Sync> {
        let at = Instant::now() + Duration::from_millis(ms);
        Box::new(move || Instant::now() >= at)
    }

    /// A decode that does not end by itself (the soundtrack's ffmpeg) ends
    /// soon after the stop, and the process is gone (#576); one that ends
    /// gives back what it wrote.
    #[test]
    fn a_decode_ends_on_ctrl_c() {
        let started = Instant::now();
        let got = run_streaming(&mut deaf_encoder(), QUIET, &*stop_after(300), &mut |_| {
            Heard::New
        });
        assert!(matches!(got.unwrap(), Ending::Stopped));
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        let mut echo = if cfg!(windows) {
            let mut c = Command::new("cmd");
            c.args(["/C", "echo", "said"]);
            c
        } else {
            let mut c = Command::new("echo");
            c.arg("said");
            c
        };
        let said = echo.answer(QUIET, &|| false).unwrap();
        assert!(said.status.success());
        assert_eq!(String::from_utf8_lossy(&said.stdout).trim(), "said");
    }

    /// The same process with nobody to stop it is stopped once it was quiet
    /// for as long as it is given (#826), though it says the same again and
    /// again.
    #[test]
    fn a_process_that_hangs_is_stopped() {
        let limit = Duration::from_millis(300);
        for mut cmd in [deaf_encoder(), stuck_encoder()] {
            let started = Instant::now();
            let mut reports = Reports::default();
            let got = run_streaming(&mut cmd, limit, &|| false, &mut |b| reports.read(b)).unwrap();
            assert!(matches!(got, Ending::Stuck));
            let took = started.elapsed();
            assert!(took >= limit && took < Duration::from_secs(20), "{took:?}");
        }
    }

    /// Only waiting counts, and no look at the process for more than a
    /// second: a psanim suspended for an hour, or held up by a busy
    /// machine, does not take ffmpeg for stuck.
    #[test]
    fn a_suspended_psanim_does_not_count_the_time() {
        let mut quiet = Quiet::new();
        let mut now = quiet.since;
        for _ in 0..100 {
            now += TICK;
            quiet.wait(now);
        }
        assert_eq!(quiet.waited, 100 * TICK);
        now += Duration::from_secs(3600);
        quiet.wait(now);
        assert_eq!(quiet.waited, 100 * TICK + LOOK);
    }

    /// Reports in any pieces; only the sound's time and the bytes count.
    #[test]
    fn progress_reports_that_say_the_same_are_no_progress() {
        let mut r = Reports::default();
        let mut new = |text: &str| matches!(r.read(text.as_bytes()), Heard::New);
        assert!(new("out_time_us=N/A\ntotal_size=N/A\nprogress=continue\n"));
        assert!(!new("speed=2x\nout_time_us=N/A\ntotal_size=N/A\nout_ti"));
        assert!(new("me_us=5\n"));
        assert!(!new("out_time_us=5\nspeed=1x\nprogress=continue\n"));
        assert!(new("total_size=8\n"));
    }

    thread_local! {
        static STAND_IN: std::cell::RefCell<Option<(PathBuf, [Duration; 2])>> =
            const { std::cell::RefCell::new(None) };
    }

    /// Shell scripts in place of ffmpeg and ffprobe, and a limit shorter
    /// than [`QUIET`], for what this thread runs until it is dropped.
    pub(super) struct StandIn(PathBuf);

    impl StandIn {
        /// `ffprobe` answers that a file has one channel, and a short
        /// question has a minute, for a busy machine; unless `ffmpeg`, the
        /// script, is for both, and `limit` with it.
        #[cfg(unix)]
        fn new(name: &str, limit: f64, ffmpeg: &str, both: bool) -> StandIn {
            let dir =
                std::env::temp_dir().join(format!("psanim-standin-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            // The error of a run that hangs asks for the version.
            let version = if both {
                ""
            } else {
                "[ \"$*\" = -version ] && exit\n"
            };
            std::fs::write(dir.join("ffmpeg"), format!("{version}{ffmpeg}")).unwrap();
            let probe = if both { ffmpeg } else { "echo 1\n" };
            std::fs::write(dir.join("ffprobe"), probe).unwrap();
            let answers = if both { limit } else { 60.0 };
            let limits = [limit, answers].map(Duration::from_secs_f64);
            STAND_IN.set(Some((dir.clone(), limits)));
            StandIn(dir)
        }

        pub(super) fn tool(name: &str) -> Option<Command> {
            STAND_IN.with_borrow(|s| {
                s.as_ref().map(|(dir, _)| {
                    // Run by `sh`, not by itself: Linux runs no file that
                    // another thread's new process still holds open.
                    let mut c = Command::new("sh");
                    c.arg(dir.join(name));
                    c
                })
            })
        }

        pub(super) fn limit() -> Option<Duration> {
            STAND_IN.with_borrow(|s| s.as_ref().map(|s| s.1[0]))
        }

        /// The limit for a short question.
        pub(super) fn answers() -> Option<Duration> {
            STAND_IN.with_borrow(|s| s.as_ref().map(|s| s.1[1]))
        }
    }

    impl Drop for StandIn {
        fn drop(&mut self) {
            STAND_IN.set(None);
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The soundtrack `song.mp3`, ten seconds of it under a film of two,
    /// `skip` seconds in.
    #[cfg(unix)]
    fn song(skip: f64) -> Soundtrack {
        Soundtrack {
            path: "song.mp3".into(),
            offset: -skip,
            start: 0.0,
            seconds: 2.0,
            source_seconds: 10.0,
            gain_db: 0.0,
            credit: Default::default(),
        }
    }

    /// Every ffmpeg a render waits for is stopped when it hangs, and the
    /// error names the file or the pass (#826).
    #[cfg(unix)]
    #[test]
    fn each_ffmpeg_that_hangs_is_stopped_and_named() {
        use crate::loudness::{measure_file, normalize};
        let never = || false;
        let file = Path::new("hit.wav");
        let hang = "exec sleep 60\n";
        // It gave some of the sound, then no more.
        let half = "printf 'abcdefgh'; exec sleep 60\n";
        // The main loop goes on reporting; the work does not.
        let same = "while :; do echo out_time_us=8; echo speed=1x; echo progress=continue; sleep 0.05; done\n";
        type Run<'a> = &'a dyn Fn() -> Option<String>;
        let decode: Run = &|| decode_mono(file, 48_000, 10.0, &never).err();
        let sound: Run = &|| song(0.0).stream(48_000, &never, &mut |_| Ok(())).err();
        let film: Run = &|| measure_file(file, &never).err();
        let mix: Run = &|| normalize(4, &mut |sink| sink(&[0.5; 8]), -14.0, &never).err();
        for (name, script, run, says) in [
            ("decode", hang, decode, "it read hit.wav"),
            ("decode-half", half, decode, "it read hit.wav"),
            ("sound", hang, sound, "it read song.mp3"),
            ("film", hang, film, "it measured the loudness of the film"),
            (
                "film-same",
                same,
                film,
                "it measured the loudness of the film",
            ),
            ("mix", hang, mix, "it measured the loudness of the mix"),
        ] {
            let _in = StandIn::new(name, 0.4, script, false);
            let started = Instant::now();
            let e = run().unwrap_or_else(|| panic!("{name}: no error"));
            assert!(e.contains(says) && is_stuck(&e), "{name}: {e}");
            assert!(started.elapsed() < Duration::from_secs(30), "{name}");
        }
        // The pass after the measurement, and an ffprobe that hangs.
        let measured = "case \"$*\" in *measured_I*) exec sleep 60;; esac\n\
            echo '{\"input_i\":\"-20\",\"input_tp\":\"-3\",\"input_lra\":\"1\",\"input_thresh\":\"-30\",\"target_offset\":\"0\"}' >&2\n";
        let standin = StandIn::new("pass", 3.0, measured, false);
        let e = mix().unwrap();
        assert!(
            e.contains("it brought the mix to the loudness asked for"),
            "{e}"
        );
        drop(standin);
        let _in = StandIn::new("probe", 0.4, hang, true);
        for e in [
            decode().unwrap(),
            probe_mono(file, &never).unwrap_err(),
            Soundtrack::probe(file, &never).unwrap_err().unwrap_err(),
            ffmpeg_missing().unwrap().replace("-version", "hit.wav"),
        ] {
            assert!(e.contains("asked about hit.wav") && is_stuck(&e), "{e}");
        }
    }

    /// Such an end is the machine's fault (exit 3), not that of the sound map
    /// or the movie, and no video is left (#826).
    #[cfg(unix)]
    #[test]
    fn a_render_whose_ffmpeg_hangs_fails_as_the_machines_fault() {
        let dir = std::env::temp_dir().join(format!("psanim-hangs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, text: &str| {
            let p = dir.join(name);
            std::fs::write(&p, text).unwrap();
            p.to_string_lossy().into_owned()
        };
        file("hit.wav", "");
        let map = file("map.json", r#"{"hit": "hit.wav"}"#);
        let cued = file(
            "cued.ps",
            "<< /Size [64 48] /Duration 1 /FPS 10 /Cues [ [ 0.5 /hit ] ] >> animation\n/scene { } def\n",
        );
        // Only a step may name the file: it is probed, not read.
        let stepped = file(
            "stepped.ps",
            "<< /Size [64 48] /Duration 1 /FPS 10 >> animation\n/setup { } def /step { } def /scene { } def\n",
        );
        let out = dir.join("film.mp4").to_string_lossy().into_owned();
        // It says its version and its encoders, and hangs when it is to read.
        let reads = "case \"$*\" in *f32le*) exec sleep 60;; esac; echo ' V libx264 '\n";
        for (movie, script, both, says) in [
            (&cued, reads, false, "it read"),
            (
                &stepped,
                "case \"$*\" in *-select_streams*) exec sleep 60;; esac; echo ' V libx264 '\n",
                true,
                "asked about",
            ),
        ] {
            // Long enough for the questions that are answered.
            let limit = if both { 5.0 } else { 0.5 };
            let _in = StandIn::new("render", limit, script, both);
            let args = [movie.as_str(), "--sounds", &map, "-q", "-o", &out].map(String::from);
            let fail = crate::cmd_render(&args).expect_err("it fails");
            let (code, body) = crate::failure(&fail);
            let e = body["error"]["message"].as_str().unwrap();
            assert!(e.contains(says) && is_stuck(e), "{movie}: {e}");
            assert_eq!(code, 3, "{movie}: {e}");
            assert!(!Path::new(&out).exists());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An ffmpeg that is slow is left to finish, however long it takes in
    /// all: sound that comes a little at a time, reports that move, and a
    /// silence while it skips into the file.
    #[cfg(unix)]
    #[test]
    fn a_slow_ffmpeg_is_waited_for() {
        let never = || false;
        std::thread::scope(|s| {
            s.spawn(|| {
                let bit = "for i in 1 2 3 4 5 6 7 8 9; do printf 'abcdefgh'; sleep 0.5; done\n";
                let _in = StandIn::new("slow", 3.0, bit, false);
                let started = Instant::now();
                let x = decode_mono(Path::new("hit.wav"), 48_000, 10.0, &never).unwrap();
                assert_eq!(x.len(), 18);
                assert!(started.elapsed() > Duration::from_secs(3));
            });
            s.spawn(|| {
                let bit = "for i in 1 2 3 4 5 6 7 8 9; do echo out_time_us=$i; echo progress=continue; sleep 0.5; done\n\
                    echo 'Summary: ' >&2; echo '    I: -18.2 LUFS' >&2\n";
                let _in = StandIn::new("slow-reports", 3.0, bit, false);
                let m = crate::loudness::measure_file(Path::new("film.mp4"), &never).unwrap();
                assert_eq!(m.integrated, Some(-18.2));
            });
            s.spawn(|| {
                let bit = "sleep 3; printf 'abcdefgh'\n";
                let _in = StandIn::new("slow-skip", 1.5, bit, false);
                let mut n = 0;
                let count = &mut |x: &[f32]| {
                    n += x.len();
                    Ok(())
                };
                song(8.0).stream(48_000, &never, count).unwrap();
                assert_eq!(n, 2);
                // With nothing to skip, that is too long.
                let e = song(0.0).stream(48_000, &never, &mut |_| Ok(()));
                assert!(is_stuck(&e.unwrap_err()));
            });
        });
    }

    /// A frame's write that the encoder never takes ends soon after the
    /// stop, and the encoder is killed (#539). Before, the write waited for
    /// ever, and only a second Ctrl-C ended the run.
    #[test]
    fn a_write_the_encoder_never_takes_ends_on_ctrl_c() {
        let job = FfmpegJob::spawn(&mut deaf_encoder(), None, stop_after(300), None).unwrap();
        let shared = job.shared.clone();
        let mut enc = Encoder::Ffmpeg(job);
        let started = Instant::now();
        // More than any pipe holds.
        let frame = vec![0u8; 8 << 20];
        let err = enc.write(&frame, Vec::new).unwrap_err();
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        assert!(err.contains("ffmpeg stopped accepting frames"), "{err}");
        // Killed by the watcher, not by the job's drop.
        assert!(exits(&shared), "the encoder is still running");
        drop(enc);
    }

    /// The same with every frame taken and the encoder not exiting:
    /// [`Encoder::finish`] stops waiting on the stop, and the job, dropped,
    /// kills the encoder (#539).
    #[test]
    fn finish_stops_waiting_for_an_encoder_that_never_exits_on_ctrl_c() {
        let job = FfmpegJob::spawn(&mut deaf_encoder(), None, stop_after(300), None).unwrap();
        let shared = job.shared.clone();
        let started = Instant::now();
        let err = Encoder::Ffmpeg(job).finish().unwrap_err();
        assert!(err.contains("interrupted"), "{err}");
        // The pipe closed does not end it: 3 s, then the kill.
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
        assert!(exits(&shared));
    }

    /// Without a stop, a write the encoder takes slowly is waited for, not
    /// killed: the watcher acts only after Ctrl-C.
    #[test]
    fn without_a_stop_the_watcher_leaves_the_encoder_alone() {
        let job = FfmpegJob::spawn(&mut deaf_encoder(), None, Box::new(|| false), None).unwrap();
        let shared = job.shared.clone();
        std::thread::sleep(Duration::from_millis(300));
        assert!(shared.child().try_wait().unwrap().is_none());
        drop(Encoder::Ffmpeg(job));
        assert!(exits(&shared));
    }

    /// A stand-in for an ffmpeg whose encoder is stuck: it takes no frames
    /// and prints the same progress report again and again.
    fn stuck_encoder() -> Command {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let mut c = Command::new("cmd.exe");
            c.raw_arg("/d /c for /l %i in (0,0,1) do @(echo frame=8& echo progress=continue)");
            c
        }
        #[cfg(not(windows))]
        {
            let mut c = Command::new("sh");
            c.args([
                "-c",
                "while :; do echo frame=8; echo progress=continue; done",
            ]);
            c
        }
    }

    /// An encoder that stops making progress is killed, and the render
    /// ends with an error that names ffmpeg and leaves the file that was
    /// there (#733), whether a frame's write waits on it or all are
    /// written. Before, both waited for ever.
    #[test]
    fn a_stuck_encoder_ends_the_render() {
        let dir = std::env::temp_dir().join(format!("psanim-stuck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("film.mp4");
        for write in [true, false] {
            std::fs::write(&out, "the old film").unwrap();
            let staged = Staged::create(&out).unwrap();
            let job = FfmpegJob::spawn(
                &mut stuck_encoder(),
                Some(staged),
                Box::new(|| false),
                Some(50),
            )
            .unwrap();
            let shared = job.shared.clone();
            let mut enc = Encoder::Ffmpeg(job);
            let err = if write {
                // More than any pipe holds.
                enc.write(&vec![0u8; 8 << 20], Vec::new).unwrap_err()
            } else {
                enc.finish().unwrap_err()
            };
            assert!(err.starts_with("ffmpeg "), "{err}");
            assert!(err.contains("stopped making progress"), "{err}");
            assert!(exits(&shared), "the encoder is still running");
            assert_eq!(std::fs::read_to_string(&out).unwrap(), "the old film");
        }
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["film.mp4"], "a temporary file was left");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Nothing slow is taken for stuck: not an encoder whose reports move
    /// by one frame at a time, one that has not moved for less than its
    /// patience, one that waits for psanim's next frame, or one that takes
    /// frames without giving any back yet.
    #[test]
    fn a_slow_encoder_is_left_alone() {
        let job = FfmpegJob::spawn(&mut deaf_encoder(), None, Box::new(|| false), None).unwrap();
        let shared = job.shared.clone();
        let stalled = || shared.stalled.load(Ordering::SeqCst);
        let weak = Arc::downgrade(&shared);
        let same = |n: usize| "frame=1\nfps=0.1\nprogress=continue\n".repeat(n);
        // Waiting for the next frame: no write under way, the pipe open.
        follow(same(1000).as_bytes(), &weak, 10);
        assert!(!stalled());
        shared.fed.store(true, Ordering::SeqCst);
        // The first of the ten sets what the others are compared with.
        follow(same(10).as_bytes(), &weak, 10);
        assert!(!stalled());
        // `fps` and `speed` change in a stuck encoder's reports, so they
        // say nothing; the frames, the sound's time and the size do.
        for key in ["frame", "out_time_us", "total_size"] {
            let slow: String = (0..100)
                .map(|n| format!("{key}={n}\n{}", "progress=continue\n"))
                .flat_map(|report| std::iter::repeat_n(report, 10))
                .collect();
            follow(slow.as_bytes(), &weak, 10);
            assert!(!stalled(), "{key}");
        }
        // Frames taken from the pipe, none out yet: a look-ahead filling.
        struct Taking<'a>(&'a Shared, usize);
        impl std::io::Read for Taking<'_> {
            fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
                if self.1 == 0 {
                    return Ok(0);
                }
                self.1 -= 1;
                self.0.writes.fetch_add(2, Ordering::SeqCst);
                let report = b"frame=0\nprogress=continue\n";
                buf[..report.len()].copy_from_slice(report);
                Ok(report.len())
            }
        }
        shared.writes.store(1, Ordering::SeqCst);
        follow(Taking(&shared, 100), &weak, 10);
        assert!(!stalled());
        assert!(shared.child().try_wait().unwrap().is_none());
        // The same encoder, one report past its patience.
        let moving = "speed=1\nframe=1\nprogress=continue\nspeed=2\nframe=1\nprogress=continue\n";
        follow(moving.repeat(6).as_bytes(), &weak, 10);
        assert!(stalled());
        assert!(exits(&shared));
        drop(job);
    }

    /// 9.1's coder is asked for only where ffmpeg has it, at an average
    /// rate (#733).
    #[test]
    fn the_aac_coder_goes_by_what_ffmpeg_has() {
        let older = "  -aac_coder         <int>        E...A...... Coding algorithm (from 0 to 1) (default twoloop)\n";
        let newer = "  -aac_coder         <int>        E...A...... Coding algorithm (from 0 to 2) (default nmr)\n  -aac_rc            <int>        E...A...... Rate-control mode (NMR coder) (from 0 to 1) (default cbr)\n";
        assert_eq!(AacCoder::from_help(older), AacCoder::TwoLoop);
        assert_eq!(AacCoder::from_help(newer), AacCoder::NmrAbr);
        assert_eq!(AacCoder::from_help(""), AacCoder::TwoLoop);
        assert_eq!(
            audio_encoder(Format::Mp4, AacCoder::NmrAbr).join(" "),
            "-c:a aac -aac_coder nmr -aac_rc abr -b:a 192k"
        );
    }

    /// An ffmpeg on PATH that is a launcher (#495): cmd.exe stands in for
    /// it, and the ping.exe it starts for the real ffmpeg, which outlives
    /// a kill of cmd.exe alone (`group.rs` tests that) and never reads
    /// its stdin.
    #[cfg(windows)]
    fn launcher() -> Command {
        use std::os::windows::process::CommandExt;
        let mut c = Command::new("cmd.exe");
        c.raw_arg("/d /c ping -n 120 127.0.0.1");
        c
    }

    /// Wait, a bounded time, for process `pid` to be gone.
    #[cfg(windows)]
    fn gone(pid: &str) {
        let started = Instant::now();
        while crate::group::tests::running(pid) {
            assert!(
                started.elapsed() < Duration::from_secs(15),
                "ping.exe {pid}, the launcher's child, outlived the kill"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// A job dropped before ffmpeg finished (a frame failed) kills what
    /// the launcher started, not the launcher alone (#495).
    #[cfg(windows)]
    #[test]
    fn dropping_the_job_kills_what_a_launcher_started() {
        let job = FfmpegJob::spawn(&mut launcher(), None, Box::new(|| false), None).unwrap();
        let ping = crate::group::tests::ping_of(job.shared.child().id());
        drop(Encoder::Ffmpeg(job));
        gone(&ping);
    }

    /// The watcher's kill of a write that is not taken after Ctrl-C
    /// reaches what the launcher started too (#495): the write ends, and
    /// the real ffmpeg is gone before the job is dropped.
    #[cfg(windows)]
    #[test]
    fn the_watchers_kill_reaches_what_a_launcher_started() {
        let job = FfmpegJob::spawn(&mut launcher(), None, stop_after(2000), None).unwrap();
        let ping = crate::group::tests::ping_of(job.shared.child().id());
        let mut enc = Encoder::Ffmpeg(job);
        let frame = vec![0u8; 8 << 20];
        let err = enc.write(&frame, Vec::new).unwrap_err();
        assert!(err.contains("ffmpeg stopped accepting frames"), "{err}");
        gone(&ping);
        drop(enc);
    }

    #[test]
    fn format_names() {
        assert_eq!(Format::from_name("MP4"), Ok(Format::Mp4));
        assert_eq!(Format::from_name("png"), Ok(Format::PngSequence));
        assert!(Format::from_name("mov").is_err());
        assert_eq!(Format::from_name("webm-alpha"), Ok(Format::WebMAlpha));
        assert_eq!(Format::from_name("ProRes"), Ok(Format::ProRes));
        assert_eq!(Format::from_name("prores4444"), Ok(Format::ProRes4444));
        assert_eq!(Format::from_name("apng"), Ok(Format::Apng));
        assert_eq!(Format::from_name("webp"), Ok(Format::WebP));
        let by_ext = |p: &str| Format::from_path(Path::new(p));
        // .mov stays H.264 (#24 adds ProRes only by name).
        assert_eq!(by_ext("a.mov"), Ok(Format::Mp4));
        assert_eq!(by_ext("a.APNG"), Ok(Format::Apng));
        assert_eq!(by_ext("a.webp"), Ok(Format::WebP));
        assert!(by_ext("a.png").is_err());
    }

    /// The arguments the formats before #24 gave ffmpeg, copied from the
    /// log of a shim ffmpeg run by the binary built from main before #24,
    /// with the temporary name as `OUT`: they must not change, or every
    /// existing film would (but for the MP4's BT.709 frame tags, #576,
    /// which change its tags and no pixel, and its BT.709 conversion said
    /// outright, #631, the one ffmpeg 9.0.2 made unasked: no pixel).
    #[test]
    fn the_older_formats_keep_their_ffmpeg_arguments() {
        let shape = |w, h| FrameShape {
            width: w,
            height: h,
            fps: 10.0,
        };
        let audio = |offset| Soundtrack {
            path: PathBuf::from("./tone.wav"),
            offset,
            start: 0.0,
            seconds: 0.3,
            source_seconds: 1.0,
            gain_db: 0.0,
            credit: Default::default(),
        };
        let head = "-hide_banner -loglevel error -y -f rawvideo -pix_fmt rgba -s 64x48 -r 10 -i -";
        // The changes since: the MP4's frames are tagged BT.709 (#576),
        // which tags the file and changes no pixel, and its conversion to
        // BT.709 is said outright (#631), which ffmpeg 9.0.2 did unasked.
        let mp4 = "-vf pad=ceil(iw/2)*2:ceil(ih/2)*2,scale=out_color_matrix=bt709:out_range=tv,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709 -c:v libx264 -preset medium -crf 16 -pix_fmt yuv420p -colorspace bt709 -color_primaries bt709 -color_trc bt709 -movflags +faststart";
        let webm = "-vf pad=ceil(iw/2)*2:ceil(ih/2)*2,setparams=color_primaries=bt709:color_trc=bt709 -c:v libvpx-vp9 -b:v 0 -crf 28 -row-mt 1 -deadline good -cpu-used 2 -pix_fmt yuv420p -colorspace smpte170m -color_primaries bt709 -color_trc bt709";
        let gif =
            "-vf split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a";
        let a0 = audio(0.0);
        let a1 = audio(0.1);
        // (format, named, shape, crf, looping, soundtrack, the arguments)
        type Case<'a> = (
            Format,
            bool,
            FrameShape,
            Option<u32>,
            bool,
            Option<&'a Soundtrack>,
            String,
        );
        let cases: Vec<Case> = vec![
            (
                Format::Mp4,
                false,
                shape(64, 48),
                None,
                false,
                None,
                format!("{head} -an {mp4} OUT"),
            ),
            (
                Format::WebM,
                false,
                shape(64, 48),
                None,
                false,
                None,
                format!("{head} -an {webm} OUT"),
            ),
            (
                Format::Gif,
                false,
                shape(64, 48),
                None,
                false,
                None,
                format!("{head} -an {gif} -loop -1 OUT"),
            ),
            (
                Format::Gif,
                false,
                shape(63, 47),
                None,
                true,
                None,
                format!("{} -an {gif} -loop 0 OUT", head.replace("64x48", "63x47")),
            ),
            (
                Format::Mp4,
                false,
                shape(64, 48),
                Some(20),
                false,
                None,
                format!("{head} -an {} OUT", mp4.replace("-crf 16", "-crf 20")),
            ),
            (
                Format::WebM,
                false,
                shape(64, 48),
                Some(33),
                false,
                None,
                format!("{head} -an {} OUT", webm.replace("-crf 28", "-crf 33")),
            ),
            (
                Format::Mp4,
                false,
                shape(64, 48),
                None,
                false,
                Some(&a0),
                format!(
                    "{head} -i ./tone.wav -filter_complex [1:a]asetpts=PTS-STARTPTS,atrim=start=0.000000,asetpts=PTS-STARTPTS,apad,atrim=end=0.300000,afade=t=out:st=0.250000:d=0.050000[a] -map 0:v -map [a] -c:a aac -aac_coder twoloop -b:a 192k {mp4} OUT"
                ),
            ),
            (
                Format::WebM,
                false,
                shape(64, 48),
                None,
                false,
                Some(&a1),
                format!(
                    "{head} -i ./tone.wav -filter_complex [1:a]asetpts=PTS-STARTPTS,atrim=start=0.000000,asetpts=PTS-STARTPTS,adelay=delays=100.000:all=1,apad,atrim=end=0.300000,afade=t=out:st=0.250000:d=0.050000[a] -map 0:v -map [a] -c:a libopus -b:a 128k {webm} OUT"
                ),
            ),
            (
                Format::Mp4,
                true,
                shape(64, 48),
                None,
                false,
                None,
                format!("{head} -an {mp4} -f mp4 OUT"),
            ),
            (
                Format::WebM,
                true,
                shape(64, 48),
                None,
                false,
                None,
                format!("{head} -an {webm} -f webm OUT"),
            ),
            (
                Format::Gif,
                true,
                shape(64, 48),
                None,
                false,
                None,
                format!("{head} -an {gif} -loop -1 -f gif OUT"),
            ),
            // A GIF takes no sound, so a soundtrack changes nothing.
            (
                Format::Gif,
                false,
                shape(64, 48),
                None,
                false,
                Some(&a0),
                format!("{head} -an {gif} -loop -1 OUT"),
            ),
        ];
        for (format, named, shape, quality, looping, audio, want) in cases {
            let got = ffmpeg_args(
                format,
                AacCoder::TwoLoop,
                named,
                shape,
                quality,
                &GifStyle::default(),
                looping,
                audio,
                Path::new("OUT"),
            )
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ");
            assert_eq!(got, want, "{format:?} named={named}");
        }
    }

    /// The formats added by #24 always name their muxer, and the ones that
    /// keep alpha ask for a pixel format with alpha.
    #[test]
    fn the_new_formats_name_their_muxer_and_keep_alpha() {
        for (format, muxer, pix, alpha) in [
            (Format::WebMAlpha, "webm", "yuva420p", true),
            (Format::ProRes, "mov", "yuv422p10le", false),
            (Format::ProRes4444, "mov", "yuva444p10le", true),
            (Format::Apng, "apng", "rgba", true),
            (Format::WebP, "webp", "yuva420p", true),
            (Format::Ffv1, "matroska", "bgra", true),
        ] {
            let got = args_of(format, None, &GifStyle::default(), None);
            assert!(got.ends_with(&format!(" -f {muxer} OUT")), "{got}");
            assert!(got.contains(&format!(" -pix_fmt {pix} ")), "{got}");
            assert_eq!(format.keeps_alpha(), alpha);
            // A pad for odd sizes is clear where the format keeps alpha.
            if got.contains("pad=") {
                assert_eq!(got.contains("color=black@0"), alpha, "{got}");
            }
        }
    }

    /// ffmpeg's arguments as one string, `OUT` for the file.
    fn args_of(
        format: Format,
        quality: Option<u32>,
        gif: &GifStyle,
        audio: Option<&Soundtrack>,
    ) -> String {
        let shape = FrameShape {
            width: 64,
            height: 48,
            fps: 10.0,
        };
        ffmpeg_args(
            format,
            AacCoder::TwoLoop,
            false,
            shape,
            quality,
            gif,
            false,
            audio,
            Path::new("OUT"),
        )
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ")
    }

    /// `--gif-colors` and `--gif-dither` change only the palette's size
    /// and the dither; with neither, or with sierra2_4a named, the filter
    /// is the one GIFs have always had (#24).
    #[test]
    fn gif_palette_and_dither() {
        let vf = |colors, dither: Option<&str>| {
            let style = GifStyle {
                colors,
                dither: dither.map(|d| Dither::from_name(d).unwrap()),
            };
            let got = args_of(Format::Gif, None, &style, None);
            let at = got.find("-vf ").unwrap() + 4;
            got[at..].split(' ').next().unwrap().to_string()
        };
        let old = "split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a";
        assert_eq!(vf(None, None), old);
        assert_eq!(vf(None, Some("sierra2_4a")), old);
        assert_eq!(
            vf(Some(64), Some("bayer:3")),
            "split[a][b];[a]palettegen=stats_mode=diff:max_colors=64[p];[b][p]paletteuse=dither=bayer:bayer_scale=3"
        );
        assert_eq!(
            vf(Some(16), None),
            "split[a][b];[a]palettegen=stats_mode=diff:max_colors=16[p];[b][p]paletteuse=dither=sierra2_4a"
        );
        assert!(vf(None, Some("NONE")).ends_with("paletteuse=dither=none"));
        assert!(vf(None, Some("bayer")).ends_with("paletteuse=dither=bayer"));
        for bad in ["bayer:6", "bayer:", "bayer:x", "atkinson", "none:1", ""] {
            assert!(Dither::from_name(bad).is_err(), "{bad}");
        }
    }

    /// ProRes takes 16-bit PCM, FFV1 FLAC, as a soundtrack and as a
    /// movie's own sounds (#24).
    #[test]
    fn prores_and_ffv1_carry_sound() {
        let a = Soundtrack {
            path: PathBuf::from("./tone.wav"),
            offset: 0.0,
            start: 0.0,
            seconds: 0.3,
            source_seconds: 1.0,
            gain_db: 0.0,
            credit: Default::default(),
        };
        for (format, codec) in [
            (Format::ProRes, "pcm_s16le"),
            (Format::ProRes4444, "pcm_s16le"),
            (Format::Ffv1, "flac"),
        ] {
            assert_eq!(format.audio_codec(), Some(codec));
            let got = args_of(format, None, &GifStyle::default(), Some(&a));
            assert!(got.contains(&format!(" -map [a] -c:a {codec} ")), "{got}");
            assert!(!got.contains(" -an "), "{got}");
            let mux = mux_args(
                format,
                AacCoder::TwoLoop,
                false,
                Path::new("V"),
                48000,
                &Default::default(),
                Path::new("OUT"),
            )
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join(" ");
            assert!(mux.contains(&format!(" -c:v copy -c:a {codec} ")), "{mux}");
        }
    }

    /// A soundtrack's level (#195) is a `volume` in its own chain, before
    /// the padding, which keeps ending `[a]`; its credit goes in as
    /// metadata, an MP4's with `use_metadata_tags` beside faststart.
    #[test]
    fn a_soundtracks_level_and_credit() {
        let mut a = Soundtrack {
            path: PathBuf::from("./tone.wav"),
            offset: 0.0,
            start: 0.0,
            seconds: 0.3,
            source_seconds: 1.0,
            gain_db: -6.0,
            credit: crate::credit::Credit {
                licence: Some("CC0 1.0".into()),
                ..Default::default()
            },
        };
        let f = a.filter();
        assert!(f.contains(",volume=-6.0000dB,apad,"), "{f}");
        assert!(f.ends_with("[a]"), "{f}");
        let got = args_of(Format::Mp4, None, &GifStyle::default(), Some(&a));
        assert!(
            got.contains(" -movflags +faststart+use_metadata_tags "),
            "{got}"
        );
        assert!(
            got.contains(" -metadata soundtrack_licence=CC0 1.0 "),
            "{got}"
        );
        let got = args_of(Format::ProRes, None, &GifStyle::default(), Some(&a));
        assert!(got.contains(" -movflags +use_metadata_tags "), "{got}");
        // No credit, no level: the arguments as they were.
        a.gain_db = 0.0;
        a.credit = Default::default();
        assert!(!a.filter().contains("volume"));
        let got = args_of(Format::Mp4, None, &GifStyle::default(), Some(&a));
        assert!(!got.contains("metadata"), "{got}");
        // A GIF has no sound, so no credit either.
        let got = args_of(Format::Gif, None, &GifStyle::default(), Some(&a));
        assert!(!got.contains("metadata"), "{got}");
    }

    #[test]
    fn unpremultiply_gives_straight_rgba() {
        let mut out = Vec::new();
        unpremultiply_into(
            &[10, 20, 30, 255, 0, 0, 0, 0, 0, 0, 128, 128, 64, 32, 0, 128],
            &mut out,
        );
        assert_eq!(
            out,
            [10, 20, 30, 255, 0, 0, 0, 0, 0, 0, 255, 128, 128, 64, 0, 128]
        );
    }
}
