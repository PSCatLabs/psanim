//! A film's loudness (#195): `render --loudness LUFS` brings the final
//! mix to an integrated loudness with ffmpeg's `loudnorm` (D6), and
//! `render --json` says how loud the written film measures, by ffmpeg's
//! `ebur128` over its sound.
//!
//! `loudnorm` runs twice, as its documentation asks: once to measure the
//! mix, once with those measurements to change it. It changes the level
//! alone (its "linear" mode) when that keeps the true peak under
//! [`TRUE_PEAK`]; otherwise it limits the peaks as it goes (its "dynamic"
//! mode), which reaches less than the target on a track with loud
//! transients (measured: a beat at -18.3 LUFS with 0 dBTP kicks, asked
//! for -14, came out at -15.4). So the result is measured and, while it
//! is more than [`TOLERANCE`] off, the mix is normalized again from the
//! original with the aim moved by the miss, at most [`PASSES`] times.
//! That closes a small miss; a large one stays (the same beat, asked
//! for -9, reached -12.0: aiming higher gains little once the peaks are
//! held), and `render` warns about it. The true peak is at most
//! [`TRUE_PEAK`] here; a lossy encoder adds to it (measured: -0.9 dBTP
//! in FLAC, -0.1 in AAC, for the same mix).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::encode::{Ending, Reports, quiet, run_streaming, stuck_error, tool};
use crate::mix::{Feed, RATE, Sink, f32le, wav_f32_head};

/// The highest true peak a normalized film may have, in dBTP: the
/// voices' and the mix's own ceiling.
pub const TRUE_PEAK: f64 = -1.0;

/// The loudness range `loudnorm` is told to keep: its widest, so it never
/// falls back to its dynamic mode to narrow a film's range.
const RANGE: f64 = 50.0;

/// The targets `loudnorm` takes, in LUFS.
pub const TARGETS: std::ops::RangeInclusive<f64> = -70.0..=-5.0;

/// How far from the target, in LU, a normalized film may land.
pub const TOLERANCE: f64 = 0.5;

/// How many times the mix is normalized at most.
const PASSES: usize = 3;

/// What ffmpeg measured of a sound: integrated loudness (LUFS), true peak
/// (dBTP) and loudness range (LU). Silence measures `-inf`, `None` here.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Measured {
    pub integrated: Option<f64>,
    pub true_peak: Option<f64>,
    pub range: Option<f64>,
}

impl Measured {
    pub fn json(&self) -> Value {
        json!({"integrated_lufs": self.integrated, "true_peak_dbtp": self.true_peak,
               "range_lu": self.range})
    }
}

/// What normalizing did.
#[derive(Clone, Debug, PartialEq)]
pub struct Normalized {
    pub target: f64,
    /// The mix before, as `loudnorm` measured it.
    pub before: Measured,
    /// `loudnorm`'s mode in its last pass, "linear" or "dynamic"; `None`
    /// when the mix was silent and left as it was.
    pub mode: Option<String>,
    /// How many times the mix was normalized.
    pub passes: usize,
}

/// A temporary file, removed when dropped.
struct Temp(PathBuf);

impl Temp {
    /// A new, empty one, whose name ends in `.ext`.
    fn new(ext: &str) -> Result<(Temp, File), String> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        loop {
            let p = std::env::temp_dir().join(format!(
                "psanim-loudness-{}-{}.{ext}",
                std::process::id(),
                N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            ));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&p)
            {
                Ok(f) => return Ok((Temp(p), f)),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("cannot write {}: {e}", p.display())),
            }
        }
    }

    fn arg(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// A normalized mix, in a temporary file: an hour of it is 1.4 GB (#704).
pub struct Track {
    file: Temp,
    /// Where its samples start in the file, in bytes.
    skip: u64,
    /// How many it has, both sides counted: what the file has less is
    /// silence, and what it has more is left out.
    samples: usize,
}

impl Track {
    /// Give the mix to `sink`, a part at a time.
    pub fn stream(&self, sink: &mut Sink) -> Result<(), String> {
        let failed = |e| format!("cannot read {}: {e}", self.file.0.display());
        let mut f = File::open(&self.file.0).map_err(failed)?;
        f.seek(SeekFrom::Start(self.skip)).map_err(failed)?;
        let (mut left, mut bytes) = (self.samples, Vec::new());
        while left > 0 {
            let want = left.min(PART);
            bytes.clear();
            Read::by_ref(&mut f)
                .take(4 * want as u64)
                .read_to_end(&mut bytes)
                .map_err(failed)?;
            bytes.resize(4 * want, 0);
            let part: Vec<f32> = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect();
            sink(&part)?;
            left -= want;
        }
        Ok(())
    }
}

/// How many samples are written or read at a time.
const PART: usize = 1 << 16;

const INTERRUPTED: &str = "interrupted while the sound's loudness was measured";

/// Run ffmpeg with `args` for the pass `pass` (`it measured ...`), at the
/// log level its filters' reports need: what it said. It is followed by its
/// progress reports, and stopped when they show none for minutes (#826).
fn ffmpeg(pass: &str, args: &[&str], stopped: &dyn Fn() -> bool) -> Result<String, String> {
    let mut cmd = tool("ffmpeg");
    cmd.args(["-hide_banner", "-nostats", "-loglevel", "info"])
        .args(["-progress", "pipe:1"])
        .args(args);
    let mut reports = Reports::default();
    let ran = run_streaming(&mut cmd, quiet(), stopped, &mut |b| reports.read(b))
        .map_err(|e| format!("cannot start ffmpeg to measure loudness: {e}"))?;
    let (status, err) = match ran {
        Ending::Exited(status, err) => (status, err),
        Ending::Stopped => return Err(INTERRUPTED.into()),
        Ending::Stuck => return Err(stuck_error(pass)),
    };
    if stopped() {
        return Err(INTERRUPTED.into());
    }
    let err = String::from_utf8_lossy(&err).into_owned();
    if !status.success() {
        let tail: Vec<&str> = err.lines().rev().take(5).collect();
        return Err(format!(
            "ffmpeg could not measure the loudness: {}",
            tail.into_iter().rev().collect::<Vec<_>>().join(" ")
        ));
    }
    Ok(err)
}

/// The last JSON object `loudnorm` printed (`print_format=json`).
fn loudnorm_report(said: &str) -> Result<Value, String> {
    let start = said
        .rfind('{')
        .ok_or("ffmpeg's loudnorm printed no measurement")?;
    let end = said[start..]
        .find('}')
        .ok_or("ffmpeg's loudnorm printed no measurement")?;
    serde_json::from_str(&said[start..=start + end])
        .map_err(|e| format!("ffmpeg's loudnorm printed what psanim cannot read: {e}"))
}

/// A number `loudnorm` printed as text; `-inf` (silence) is `None`.
fn number(v: &Value, key: &str) -> Option<f64> {
    v[key]
        .as_str()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|x| x.is_finite())
}

/// The `loudnorm` filter aiming at `aim`, given what a first pass measured
/// (`m`, `None` for the first pass itself).
fn filter(aim: f64, m: Option<&Value>) -> String {
    let mut f = format!("loudnorm=I={aim:.2}:TP={TRUE_PEAK}:LRA={RANGE}");
    if let Some(m) = m {
        let get = |k: &str| m[k].as_str().unwrap_or("0").trim().to_string();
        // loudnorm takes a measured range of 0 for "not measured" and will
        // not go linear on it; a steady tone measures 0.00 (measured,
        // ffmpeg 9.0.2), so it is given as the least range it prints.
        let range = number(m, "input_lra")
            .filter(|r| *r > 0.0)
            .map_or("0.01".to_string(), |_| get("input_lra"));
        f += &format!(
            ":measured_I={}:measured_TP={}:measured_LRA={}:measured_thresh={}:offset={}:linear=true",
            get("input_i"),
            get("input_tp"),
            range,
            get("input_thresh"),
            get("target_offset")
        );
    }
    f + ":print_format=json"
}

/// The mix `feed` gives (`frames` frames of interleaved stereo at
/// [`RATE`]) brought to `target` LUFS, its true peak at most
/// [`TRUE_PEAK`], and what was done. The same length as the mix. A silent
/// mix is left as it is. The mix and what `loudnorm` makes of it are in
/// temporary files, never in memory: at most three at once, the mix, the
/// best of the passes before and the one being made. Polls `stopped`
/// (Ctrl-C).
pub fn normalize(
    frames: usize,
    feed: &mut Feed,
    target: f64,
    stopped: &dyn Fn() -> bool,
) -> Result<(Track, Normalized), String> {
    let samples = 2 * frames;
    let (wav, mut f) = Temp::new("wav")?;
    let failed = |e| format!("cannot write {}: {e}", wav.0.display());
    let head = wav_f32_head(samples, 2, RATE);
    f.write_all(&head).map_err(failed)?;
    feed(&mut |part| {
        for piece in part.chunks(PART) {
            f.write_all(&f32le(piece)).map_err(failed)?;
        }
        Ok(())
    })?;
    drop(f);
    let input = wav.arg();
    let measure = |aim: f64| -> Result<Value, String> {
        let said = ffmpeg(
            "it measured the loudness of the mix",
            &["-i", &input, "-af", &filter(aim, None), "-f", "null", "-"],
            stopped,
        )?;
        loudnorm_report(&said)
    };
    let first = measure(target)?;
    let before = Measured {
        integrated: number(&first, "input_i"),
        true_peak: number(&first, "input_tp"),
        range: number(&first, "input_lra"),
    };
    let mut done = Normalized {
        target,
        before,
        mode: None,
        passes: 0,
    };
    // Silence (or near it, under loudnorm's gate) has no loudness to move.
    if before.integrated.is_none_or(|i| i <= *TARGETS.start()) {
        let track = Track {
            file: wav,
            skip: head.len() as u64,
            samples,
        };
        return Ok((track, done));
    }
    let mut aim = target;
    let mut m = first;
    let mut best: Option<(f64, Temp, String)> = None;
    while done.passes < PASSES {
        if done.passes > 0 {
            m = measure(aim)?;
        }
        let chain = format!("{},aresample={RATE}", filter(aim, Some(&m)));
        let (out, made) = Temp::new("f32le")?;
        drop(made);
        let said = ffmpeg(
            "it brought the mix to the loudness asked for",
            &[
                "-y",
                "-i",
                &input,
                "-af",
                &chain,
                "-f",
                "f32le",
                "-ac",
                "2",
                "-ar",
                &RATE.to_string(),
                &out.arg(),
            ],
            stopped,
        )?;
        done.passes += 1;
        let report = loudnorm_report(&said)?;
        let mode = report["normalization_type"]
            .as_str()
            .unwrap_or("unknown")
            .to_lowercase();
        let reached = number(&report, "output_i").unwrap_or(f64::NEG_INFINITY);
        let miss = target - reached;
        // Resampled from loudnorm's 192 kHz: a few samples either way,
        // never more than a millisecond's worth, or the sound has moved.
        let slack = 2 * (RATE as usize / 1000);
        let made = std::fs::metadata(&out.0)
            .map_err(|e| format!("cannot read {}: {e}", out.0.display()))?
            .len() as usize
            / 4;
        if made.abs_diff(samples) > slack {
            return Err(format!(
                "ffmpeg's loudnorm gave {} samples for {frames}: the sound would move against the frames",
                made / 2
            ));
        }
        if best.as_ref().is_none_or(|(b, _, _)| miss.abs() < b.abs()) {
            best = Some((miss, out, mode));
        }
        if miss.abs() <= TOLERANCE || !miss.is_finite() {
            break;
        }
        let next = (aim + miss).clamp(*TARGETS.start(), *TARGETS.end());
        if (next - aim).abs() < 0.01 {
            break;
        }
        aim = next;
    }
    let (_, file, mode) = best.expect("at least one pass ran");
    done.mode = Some(mode);
    let track = Track {
        file,
        skip: 0,
        samples,
    };
    Ok((track, done))
}

/// How loud the sound of the film at `path` is, by ffmpeg's `ebur128`
/// (true peak on). A mono track counts as the same sound on both sides,
/// as it plays and as the mix makes it (`dualmono`): without that it
/// measures 3 LU under the stereo mix of the same file. `framelog=verbose`
/// keeps its line for every 0.1 s out of the `info` log; `quiet` says it
/// more plainly, but ffmpeg 5.1 (Debian 12) refuses it (#847). Polls
/// `stopped` (Ctrl-C).
pub fn measure_file(path: &Path, stopped: &dyn Fn() -> bool) -> Result<Measured, String> {
    let file = path.to_string_lossy().into_owned();
    let said = ffmpeg(
        "it measured the loudness of the film",
        &[
            "-i",
            &file,
            "-vn",
            "-map",
            "0:a:0",
            "-af",
            "ebur128=peak=true:dualmono=true:framelog=verbose",
            "-f",
            "null",
            "-",
        ],
        stopped,
    )?;
    Ok(parse_ebur128(&said))
}

/// The summary `ebur128` prints at the end.
fn parse_ebur128(said: &str) -> Measured {
    let summary = said.rsplit("Summary:").next().unwrap_or("");
    let field = |name: &str| {
        summary
            .lines()
            .find_map(|l| l.trim().strip_prefix(name))
            .and_then(|rest| rest.split_whitespace().next())
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|v| v.is_finite())
    };
    Measured {
        integrated: field("I:"),
        true_peak: field("Peak:"),
        range: field("LRA:"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_ebur128_summary() {
        let said = "[Parsed_ebur128_0 @ 0x1] t: 0.1 M: -120.7 S:-120.7 I: -70.0 LUFS\n\
            [Parsed_ebur128_0 @ 0x1] Summary:\n\n  Integrated loudness:\n    I:         -18.2 LUFS\n\
            \x20   Threshold: -28.2 LUFS\n\n  Loudness range:\n    LRA:         0.5 LU\n\
            \x20   Threshold: -38.2 LUFS\n\n  True peak:\n    Peak:        0.0 dBFS\n";
        assert_eq!(
            parse_ebur128(said),
            Measured {
                integrated: Some(-18.2),
                true_peak: Some(0.0),
                range: Some(0.5)
            }
        );
        // Silence: ebur128 says -inf, or -70.0 at its gate.
        let quiet = "Summary:\n    I:         -inf LUFS\n    LRA: 0.0 LU\n    Peak: -inf dBFS\n";
        assert_eq!(parse_ebur128(quiet).integrated, None);
    }

    #[test]
    fn reads_loudnorms_report() {
        let said = "[Parsed_loudnorm_0 @ 0x1] \n{\n\t\"input_i\" : \"-18.28\",\n\t\"input_tp\" : \"0.02\",\n\
            \t\"input_lra\" : \"0.60\",\n\t\"input_thresh\" : \"-28.28\",\n\t\"output_i\" : \"-15.87\",\n\
            \t\"normalization_type\" : \"dynamic\",\n\t\"target_offset\" : \"1.87\"\n}\n[out#0/null] size=N/A\n";
        let r = loudnorm_report(said).unwrap();
        assert_eq!(number(&r, "input_i"), Some(-18.28));
        assert_eq!(number(&json!({"input_i": "-inf"}), "input_i"), None);
        assert_eq!(
            filter(-14.0, Some(&r)),
            "loudnorm=I=-14.00:TP=-1:LRA=50:measured_I=-18.28:measured_TP=0.02:measured_LRA=0.60:\
             measured_thresh=-28.28:offset=1.87:linear=true:print_format=json"
        );
        assert_eq!(
            filter(-14.0, None),
            "loudnorm=I=-14.00:TP=-1:LRA=50:print_format=json"
        );
    }
}
