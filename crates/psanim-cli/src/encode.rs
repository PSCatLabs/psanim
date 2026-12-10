//! Turning a stream of frames into a file. This is the one part of psanim
//! that depends on the platform: video is encoded by an `ffmpeg` process
//! that reads raw frames on its standard input. PNG sequences need nothing
//! but the interpreter's own encoder.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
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
            None => Ok(Format::PngSequence),
            Some(other) => Err(format!(
                "cannot tell the output format from '.{other}': use .mp4, .webm, .gif, a directory name for a PNG sequence, or --format"
            )),
        }
    }

    /// The format `--format` names (#539).
    pub fn from_name(name: &str) -> Result<Format, String> {
        match name.to_ascii_lowercase().as_str() {
            "mp4" => Ok(Format::Mp4),
            "webm" => Ok(Format::WebM),
            "gif" => Ok(Format::Gif),
            "png" => Ok(Format::PngSequence),
            _ => Err(format!(
                "--format: '{name}' is not a format: use mp4, webm, gif or png (a PNG sequence)"
            )),
        }
    }

    /// The name ffmpeg's `-f` takes for it.
    fn muxer(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4",
            Format::WebM => "webm",
            Format::Gif => "gif",
            Format::PngSequence => unreachable!("psanim writes a PNG sequence itself"),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::Mp4 => "mp4 (H.264, yuv420p)",
            Format::WebM => "webm (VP9, yuv420p)",
            Format::Gif => "gif",
            Format::PngSequence => "png sequence",
        }
    }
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
}

/// How long a cut soundtrack takes to fade out.
const FADE: f64 = 0.05;

impl Soundtrack {
    /// The file's length in seconds, from `ffprobe`. `Err(Ok(..))` when the
    /// file holds no audio it can read (the caller's mistake);
    /// `Err(Err(..))` when ffprobe itself cannot run (the machine's).
    pub fn probe(path: &Path) -> Result<f64, Result<String, String>> {
        let out = Command::new("ffprobe")
            .args(["-v", "error", "-select_streams", "a:0"])
            .args([
                "-show_entries",
                "stream=codec_type,start_time:format=duration",
            ])
            .args(["-of", "default=noprint_wrappers=1"])
            .arg(path)
            .output()
            .map_err(|e| {
                Err(format!(
                    "--audio needs ffprobe (installed with ffmpeg): {e}"
                ))
            })?;
        let text = String::from_utf8_lossy(&out.stdout);
        if !out.status.success() || !text.contains("codec_type=audio") {
            return Err(Ok(format!(
                "--audio: {} holds no audio ffmpeg can read{}",
                path.display(),
                match String::from_utf8_lossy(&out.stderr).trim() {
                    "" => String::new(),
                    e => format!(" ({e})"),
                }
            )));
        }
        let field = |name: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(name))
                .and_then(|d| d.trim().parse::<f64>().ok())
                .filter(|d| d.is_finite())
        };
        // The container's length counts from its own zero; the sound starts
        // at the audio stream's start time.
        let start = field("start_time=").unwrap_or(0.0).max(0.0);
        field("duration=")
            .filter(|d| *d >= 0.0)
            .map(|d| (d - start).max(0.0))
            .ok_or_else(|| {
                Ok(format!(
                    "--audio: cannot tell how long {} is",
                    path.display()
                ))
            })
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
        let skip = (self.start - self.offset).max(0.0);
        let delay_ms = ((self.offset - self.start).max(0.0) * 1000.0).max(0.0);
        // Time from the file's first sample, whatever timestamp its container
        // starts the audio at; then skip into it.
        let mut f = format!("[1:a]asetpts=PTS-STARTPTS,atrim=start={skip:.6},asetpts=PTS-STARTPTS");
        if delay_ms > 0.0 {
            f += &format!(",adelay=delays={delay_ms:.3}:all=1");
        }
        f += &format!(",apad,atrim=end={:.6}", self.seconds);
        if self.is_cut() {
            let d = FADE.min(self.seconds / 2.0);
            f += &format!(",afade=t=out:st={:.6}:d={d:.6}", self.seconds - d);
        }
        f + "[a]"
    }
}

pub fn ffmpeg_available() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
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
}

impl Shared {
    fn child(&self) -> std::sync::MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// How often the watcher and [`Encoder::finish`] look.
const TICK: Duration = Duration::from_millis(20);
/// How long a frame's write may go on after the stop before the watcher
/// calls it stuck. A write that ends sooner ends the run the usual way:
/// the pipe closed, and ffmpeg given time to exit by itself.
const STUCK: Duration = Duration::from_millis(100);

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
                    let _ = shared.child().kill();
                    return;
                }
            }
            _ => seen = Some((write, Instant::now())),
        }
    }
}

impl FfmpegJob {
    /// Start `cmd` (ffmpeg, or a test's stand-in) with frames on its stdin
    /// and what it says in a log, and a watcher for `stopped`.
    fn spawn(
        cmd: &mut Command,
        staged: Option<Staged>,
        stopped: Box<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<FfmpegJob, String> {
        let (log, log_file) = ffmpeg_log()?;
        let mut child = match cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(log_file)
            .spawn()
        {
            Ok(child) => child,
            Err(e) => {
                let _ = std::fs::remove_file(&log);
                return Err(format!("cannot start ffmpeg: {e}"));
            }
        };
        let stdin = child.stdin.take();
        let shared = Arc::new(Shared {
            child: Mutex::new(child),
            writes: AtomicU64::new(0),
            stopped,
            done: AtomicBool::new(false),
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
            // does not (and a launcher that runs the real ffmpeg, as some
            // Windows installs have, is not left holding the file).
            drop(self.stdin.take());
            // The watcher is gone: nothing else locks the child now.
            let mut child = self.shared.child();
            let patience = Instant::now();
            while patience.elapsed() < Duration::from_secs(3) {
                if child.try_wait().map_or(true, |s| s.is_some()) {
                    break;
                }
                std::thread::sleep(TICK);
            }
            let _ = child.kill();
            let _ = child.wait();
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
    pub fn start(
        format: Format,
        named: bool,
        out: &Path,
        shape: FrameShape,
        quality: Option<u32>,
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
        if !ffmpeg_available() {
            return Err(
                "ffmpeg was not found on PATH; install it to write video, or give a directory name to write a PNG sequence"
                    .into(),
            );
        }
        if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        let FrameShape { width, height, fps } = shape;
        let mut cmd = Command::new("ffmpeg");
        cmd.args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(["-f", "rawvideo", "-pix_fmt", "rgba"])
            .args(["-s", &format!("{width}x{height}")])
            .args(["-r", &format!("{fps}")])
            .args(["-i", "-"]);
        // GIF carries no sound; the caller has said so already.
        let audio = audio.filter(|_| matches!(format, Format::Mp4 | Format::WebM));
        match audio {
            Some(a) => {
                cmd.arg("-i")
                    .arg(&a.path)
                    .args(["-filter_complex", &a.filter()])
                    .args(["-map", "0:v", "-map", "[a]"]);
                match format {
                    // twoloop, the default AAC coder of recent ffmpeg before 9.1: 9.1's
                    // new default (nmr) never finishes some sounds (the
                    // tests' 192k mono clicks, cut 0.4 s in, spin forever),
                    // so the render would hang (#2).
                    Format::Mp4 => {
                        cmd.args(["-c:a", "aac", "-aac_coder", "twoloop", "-b:a", "192k"])
                    }
                    _ => cmd.args(["-c:a", "libopus", "-b:a", "128k"]),
                };
            }
            None => {
                cmd.arg("-an");
            }
        }
        // yuv420p needs even dimensions; pad by a pixel when they are odd.
        let even = "pad=ceil(iw/2)*2:ceil(ih/2)*2";
        match format {
            Format::Mp4 => {
                cmd.args(["-vf", even])
                    .args(["-c:v", "libx264", "-preset", "medium"])
                    .args(["-crf", &quality.unwrap_or(16).to_string()])
                    .args(["-pix_fmt", "yuv420p"])
                    // BT.709 tags so players do not guess; faststart so a
                    // browser can begin playing before the whole file arrives.
                    .args([
                        "-colorspace",
                        "bt709",
                        "-color_primaries",
                        "bt709",
                        "-color_trc",
                        "bt709",
                    ])
                    .args(["-movflags", "+faststart"]);
            }
            Format::WebM => {
                cmd.args(["-vf", even])
                    .args(["-c:v", "libvpx-vp9", "-b:v", "0"])
                    .args(["-crf", &quality.unwrap_or(28).to_string()])
                    .args(["-row-mt", "1", "-deadline", "good", "-cpu-used", "2"])
                    .args(["-pix_fmt", "yuv420p"]);
            }
            Format::Gif => {
                cmd.args([
                    "-vf",
                    "split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=sierra2_4a",
                ])
                .args(["-loop", if looping { "0" } else { "-1" }]);
            }
            Format::PngSequence => unreachable!("handled above"),
        }
        // ffmpeg writes beside the target under a name of its own, which is
        // renamed into place when it has finished (`-y` overwrites the empty
        // file that holds the name).
        let staged =
            Staged::create(out).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
        if named {
            cmd.args(["-f", format.muxer()]);
        }
        cmd.arg(staged.path());
        Ok(Encoder::Ffmpeg(FfmpegJob::spawn(
            &mut cmd,
            Some(staged),
            Box::new(crate::interrupt::caught),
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
            Encoder::Ffmpeg(mut job) => {
                drop(job.stdin.take());
                // Polled, so Ctrl-C ends the wait: an ffmpeg that waits
                // for a FIFO's reader never exits by itself. The job,
                // dropped, gives ffmpeg its time to exit, then kills it.
                let status = loop {
                    let exited = job
                        .shared
                        .child()
                        .try_wait()
                        .map_err(|e| format!("waiting for ffmpeg: {e}"))?;
                    if let Some(status) = exited {
                        break status;
                    }
                    if (job.shared.stopped)() {
                        return Err("interrupted while ffmpeg finished the video".into());
                    }
                    std::thread::sleep(TICK);
                };
                job.stop_watching();
                job.exited = true;
                let said = std::fs::read_to_string(&job.log).unwrap_or_default();
                let _ = std::fs::remove_file(&job.log);
                if !status.success() {
                    return Err(format!("ffmpeg failed ({status}): {}", said.trim()));
                }
                match job.staged.take() {
                    Some(staged) => {
                        let target = staged.target().to_path_buf();
                        staged
                            .commit()
                            .map_err(|e| format!("cannot write {}: {e}", target.display()))
                    }
                    None => Ok(()),
                }
            }
            Encoder::Pngs { dir, stage, count } => {
                stage
                    .commit()
                    .map_err(|e| format!("cannot write {}: {e}", dir.display()))?;
                remove_stale_frames(&dir, count)
            }
        }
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

    /// A frame's write that the encoder never takes ends soon after the
    /// stop, and the encoder is killed (#539). Before, the write waited for
    /// ever, and only a second Ctrl-C ended the run.
    #[test]
    fn a_write_the_encoder_never_takes_ends_on_ctrl_c() {
        let job = FfmpegJob::spawn(&mut deaf_encoder(), None, stop_after(300)).unwrap();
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
        let job = FfmpegJob::spawn(&mut deaf_encoder(), None, stop_after(300)).unwrap();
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
        let job = FfmpegJob::spawn(&mut deaf_encoder(), None, Box::new(|| false)).unwrap();
        let shared = job.shared.clone();
        std::thread::sleep(Duration::from_millis(300));
        assert!(shared.child().try_wait().unwrap().is_none());
        drop(Encoder::Ffmpeg(job));
        assert!(exits(&shared));
    }

    #[test]
    fn format_names() {
        assert_eq!(Format::from_name("MP4"), Ok(Format::Mp4));
        assert_eq!(Format::from_name("png"), Ok(Format::PngSequence));
        assert!(Format::from_name("mov").is_err());
    }
}
