//! `psanim`: preview, check and render PostScript animations.

// Stdout goes through `out!`/`outln!`, which end the run quietly when the
// reader has gone away (#243); a bare `print!` would panic there.
#![deny(clippy::print_stdout)]

mod analyze;
mod args;
mod atomic;
mod beats;
mod cache;
mod credit;
mod encode;
mod events;
mod group;
mod interrupt;
mod length;
mod loudness;
mod mcp;
mod mix;
mod moving;
mod overlap;
mod scan;
mod strip;
mod sync;
mod text;
mod watch;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use args::{Common, number_list};
use encode::{Dither, Encoder, Format, FrameShape, GIF_COLORS, GifStyle, Soundtrack};
use psanim::render::{Rendered, effective_threads, render_frames, render_frames_from};
use psanim::sheet::{self, Still};
use psanim::{Error, Meta, Movie, Options, Scale, Signals, raster};
use serde_json::json;

/// Write to stdout. A reader that has gone away (`psanim help | head`)
/// ends the run quietly with 141, as a shell reports a SIGPIPE death, so
/// a pipeline under `pipefail` does not read a cut-off run as success.
/// SIGPIPE itself stays ignored: `render` writes frames into ffmpeg's
/// stdin, and an encoder that dies there is an error to report.
fn emit(args: std::fmt::Arguments) {
    if let Err(e) = std::io::stdout().lock().write_fmt(args) {
        if e.kind() == std::io::ErrorKind::BrokenPipe {
            std::process::exit(141);
        }
        eprintln!("psanim: cannot write to stdout: {e}");
        std::process::exit(3);
    }
}

/// `print!` through [`emit`].
macro_rules! out {
    ($($arg:tt)*) => { emit(format_args!($($arg)*)) };
}

/// `println!` through [`emit`].
macro_rules! outln {
    () => { emit(format_args!("\n")) };
    ($($arg:tt)*) => { emit(format_args!("{}\n", format_args!($($arg)*))) };
}

// Counts heap bytes so `--max-memory-mb` and `--untrusted` can cap them.
#[global_allocator]
static ALLOC: pscat::TrackingAllocator = pscat::TrackingAllocator;

const HELP: &str = "\
psanim: programmable animation in PostScript

USAGE
  psanim <command> <program.ps> [options]
  (the program `-` is read from stdin)

COMMANDS
  info     Show what the program declares: size, duration, frames, mode, parameters;
           with --audio FILE, the soundtrack's credit.
  check    Load the program and render a sample of frames small. Reports errors,
           blank frames (around each storyboard beat start and reel clip start
           too), a movie that never moves, abrupt jumps, text cut off, too small
           or with no glyph, two texts that show through each other, and the cost
           of the heaviest frame. The first thing to run on a new or edited
           program.
  frame    Render one frame to a PNG:  psanim frame a.ps --at 2.5 -o still.png
  watch    Show the movie in a page on this machine that follows the file: save, and
           the new version is drawn where the old one was; an error is shown over
           the last good picture. With --audio it plays the soundtrack in step.
           psanim watch a.ps [--port N] [--open]
  sheet    Render several frames onto one labelled contact sheet PNG. With --audio (or
           --signals of a sound) a strip under each row shows the sound: its loudness,
           a tick at each frame, and marks at the beats, onsets and /Cues.
  render   Render the movie to .mp4, .webm, .gif, or a directory of PNGs; with
           --poster and --contact-sheet, write a still and a sheet in the same run.
           The sounds a simulation's step makes (`sound`) and the declaration's
           /Cues are mixed into the film, from the built-in voices or a --sounds
           map of files (--no-sounds leaves them out).
  bench    Time loading and rendering, per frame and on all cores.
  api      Print the animation vocabulary. `psanim api tween` shows one word;
           --libs lists the libraries; --markdown, as catalog's, is the reference.
  catalog  List the ready-made elements a movie can place as components.
           `psanim catalog spinner` prints one's source; --sheet -o a.png
           draws them all on one contact sheet.
  analyze  Analyse a sound file into the audio signals a movie reads (level, bands,
           onsets, beats) as a --signals CSV:  psanim analyze song.ogg -o song.csv
           [--bands N] [--rate ROWS]. --audio FILE on frame, sheet, check and
           render loads it (docs/cli.md, \"psanim analyze\").
  voice    Write a built-in voice, the sound `sound` makes, to a WAV file:
           psanim voice thud --opts '{\"Pitch\": 60}' -o thud.wav. With no
           name, list the voices.
  mcp      Serve check, sheet, frame, render and api as MCP tools on stdin and
           stdout, for agents (`psanim mcp --help`).
  help     This text.

SELECTING FRAMES
  --at T[,T...]       times in seconds          (frame, sheet)
  --frame K[,K...]    frame indices             (frame, sheet)
  --count N           N frames spread evenly    (sheet, render --contact-sheet; default 12)
  --from T --to T     a time range       (sheet, render, check, bench)
  --seam N            the last N frames then the first N: a loop's join   (sheet)
  --events NAME       the frame at each event of a track and the one before it: audio.beat,
                      audio.onset, a CSV's own, `cues` for the /Cues, or one cue's name;
                      --count is then how many events (default 8)         (sheet)
  --all               scan every frame for pops, not a sample: the check before a
                      film ships                                        (check)
  --sweep N           scan exactly N runs of frames for pops, and every beat start
                      and reel clip start, on any machine (check)
  --sync NAME         how many frames early or late the picture's nearest peak of change
                      is at each event of a track (names as for --events)  (check)
  --sync-frames N     how far off is still in time (default 1/15 s, at least 1 frame) (check)

SIZE AND TIMING
  --scale F           pixels per canvas unit (0.5 for a half-size preview)
  --width PX          scale to this output width (or --height PX)
  --fps N             override the declared frame rate
  --duration S        override the declared duration
  --seed N            override the declared seed
  --motion-blur N     average N moments per frame (0 turns declared blur off)
  --shutter F         with --motion-blur: fraction of the frame the shutter is
                      open (default 0.5)

INPUTS
  --param NAME=VALUE  a value for the program's `param` (repeatable): a number,
                      text, or a literal [1 2 3], /name, << /K v >>, (text)
  --signals FILE.csv  signals and events for `signal` / `sinceevent` (repeatable);
                      a column headed `name$` is text for `textsignal`
  --text NAME=VALUE   a text signal for `textsignal` (repeatable; wins over a CSV's)
  --audio FILE        a soundtrack to mux into an .mp4 (AAC), .webm (Opus),
                      ProRes (PCM) or FFV1 (FLAC) (render); and its analysis
                      (audio.level, audio.band.*, audio.onset, audio.beat) as signals,
                      unless --signals gives audio.*: FILE.csv beside it when it is
                      current, else a cached one, else made now
                                        (info, frame, sheet, check, watch, render)
  --audio-offset S    the movie time at which the soundtrack's first sample plays
                      (default 0; negative skips into the file)
                                        (info, frame, sheet, check, watch, render)
  --audio-gain DB     the soundtrack's level under the movie's sounds (render, watch)
  --audio-title T, --audio-artist A, --audio-licence L, --audio-source S
                      the soundtrack's credit, written into the film; each one
                      left out comes from the file's tags          (render, info)
  --loudness LUFS     bring the film's sound to this loudness (e.g. -14) with
                      ffmpeg's loudnorm; --json measures it either way    (render)
  --no-sounds         leave out the sounds the movie makes (`sound`, /Cues): the
                      film has only --audio, if any                  (render, watch)
  --sounds MAP.json   sound files by name, looked up before the built-in voices:
                      {\"c4\": \"c4.wav\", \"thud\": {\"file\": \"t.wav\", \"gain\": 0.8}}
                                                             (render, check, watch)

THE PAGE OF watch
  --port N            the port on 127.0.0.1 to serve the page on (default 7726, or
                      the next one free; 0 for any)                         (watch)
  --open              open the page in the browser                          (watch)

OUTPUT
  -o, --output PATH   where to write
  --json              machine-readable result on stdout; errors as JSON too
  -q, --quiet         no progress on stderr
  -j, --threads N     render threads (default: one per core)
  --crf N             video quality, lower is better (default 16 for mp4, 28 for webm)
  --format F          mp4, webm, gif or png (a PNG sequence), whatever -o's name says;
                      for an -o with no extension, as /dev/null; also webm-alpha,
                      prores, prores4444, apng, webp, ffv1 (docs/cli.md)    (render)
  --gif-colors N      a GIF's palette size, 2 to 256 (default 256)          (render)
  --gif-dither D      a GIF's dither: sierra2_4a (default), none, bayer, bayer:0
                      to bayer:5, floyd_steinberg, sierra2, sierra3, burkes,
                      heckbert                                              (render)
  --cols N            contact sheet columns (default 4)
  --thumb PX          contact sheet thumbnail width (default 320)
  --poster FILE.png   also write one of the render's frames, as `frame` would  (render)
  --poster-at T       the poster's time in seconds (default 0)                  (render)
  --contact-sheet FILE.png  also write the sheet `sheet` would of the same frames,
                      drawn at thumbnail size on a thread beside the video  (render)

SAFETY
  --untrusted         for programs you did not write: bounded steps, time and
                      memory, and no file reads outside the built-in libraries
  --max-steps N       cap interpreter steps for setup and for each frame
  --max-seconds S     cap wall-clock time for setup and for each frame
  --max-memory-mb N   cap heap growth, and the size of an --audio analysis
  --read-root DIR     let the program read files under DIR (default: its own directory)

A program never writes files, whatever the options.

EXIT STATUS
  0 success   1 the program has an error   2 bad usage   3 output failed
  141 stdout was closed early (as `psanim help | head`)
";

/// A failure with its exit status and, for program errors, the full error.
enum Fail {
    Usage(String),
    Program(Box<Error>),
    Output(String),
}

impl From<Error> for Fail {
    fn from(e: Error) -> Fail {
        if e.kind == "output" {
            Fail::Output(e.message)
        } else {
            Fail::Program(Box::new(e))
        }
    }
}

fn usage(msg: impl Into<String>) -> Fail {
    Fail::Usage(msg.into())
}

/// Called by each command when its arguments have been read, before it does
/// anything. It is `Ok` in the program. The test of the commands in the
/// docs (`tests/unit/doc_commands.rs`) stops the command here.
fn parsed() -> Result<(), Fail> {
    #[cfg(test)]
    if tests::doc_commands::parse_only() {
        return Err(usage(tests::doc_commands::PARSED));
    }
    Ok(())
}

/// Run `command` with the arguments after its name; `mcp` has its own exit
/// status and is not one of these.
fn dispatch(command: &str, rest: &[String]) -> Result<(), Fail> {
    match command {
        "help" | "--help" | "-h" => {
            parsed()?;
            out!("{HELP}");
            Ok(())
        }
        "--version" | "version" => {
            parsed()?;
            outln!("psanim {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "info" => cmd_info(rest),
        "check" => cmd_check(rest),
        "frame" => cmd_frame(rest),
        "sheet" => cmd_sheet(rest),
        "render" => cmd_render(rest),
        "bench" => cmd_bench(rest),
        "api" => cmd_api(rest),
        "catalog" => cmd_catalog(rest),
        "voice" => cmd_voice(rest),
        "analyze" => cmd_analyze(rest),
        "watch" => watch::run(rest),
        other => Err(usage(format!(
            "unknown command '{other}' (see `psanim help`)"
        ))),
    }
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let json_errors = argv.iter().any(|a| a == "--json");
    let Some(command) = argv.first() else {
        out!("{HELP}");
        return ExitCode::from(2);
    };
    let rest = &argv[1..];
    if command == "mcp" {
        return mcp::run(rest);
    }
    // The commands that write outputs stop cleanly on Ctrl-C: no temporary
    // file is left and no target is touched (#449). `frame`, `sheet` and
    // `render` catch it once their program is read ([`program`]).
    if command == "catalog" && rest.iter().any(|a| a == "--sheet") {
        interrupt::install();
    }
    match dispatch(command, rest) {
        Ok(()) => {
            interrupt::exit_if_caught();
            // Which compiled-in libraries, catalog entries and visualizers
            // the run read, for the gallery's film cache (#506). Written
            // only after a run that succeeded, so a missing file means the
            // record cannot be trusted.
            if let Some(path) = std::env::var_os("PSANIM_RECORD_READS")
                && let Err(e) = std::fs::write(&path, psanim::embedded::reads_text())
            {
                eprintln!(
                    "psanim: cannot write the read record {}: {e}",
                    Path::new(&path).display()
                );
                return ExitCode::from(3);
            }
            ExitCode::SUCCESS
        }
        Err(fail) => {
            let (code, mut body) = failure(&fail);
            // Ctrl-C stopped a PNG sequence part way into place: say how far.
            if let Some(p) = atomic::partly_moved().filter(|_| interrupt::caught()) {
                body["error"]["partly_moved"] =
                    json!({"dir": p.dir, "moved": p.moved, "total": p.total});
            }
            if json_errors {
                outln!("{body}");
            } else if interrupt::caught() {
                // Where the movie was when Ctrl-C came is no error of its own.
                match atomic::partly_moved() {
                    Some(p) => eprintln!(
                        "psanim: interrupted while moving the PNG sequence into {}: its first {} of {} frames are new, the rest of the directory is as it was",
                        p.dir.display(),
                        p.moved,
                        p.total
                    ),
                    None => {
                        eprintln!("psanim: interrupted; an output not finished was left as it was")
                    }
                }
            } else {
                match &fail {
                    Fail::Usage(m) => eprintln!("psanim: {m}"),
                    Fail::Program(e) => {
                        // What the failing frame printed, as `frame` shows output.
                        report_printed(&e.printed, false);
                        eprintln!("psanim: {e}");
                    }
                    Fail::Output(m) => eprintln!("psanim: {m}"),
                }
            }
            interrupt::exit_if_caught();
            ExitCode::from(code)
        }
    }
}

/// A failure's exit status and its `--json` report.
fn failure(fail: &Fail) -> (u8, serde_json::Value) {
    match fail {
        Fail::Usage(m) => (
            2,
            json!({"ok": false, "error": {"phase": "usage", "kind": "usage", "message": m}}),
        ),
        Fail::Program(e) => (1, json!({"ok": false, "error": e.to_json()})),
        Fail::Output(m) => (
            3,
            json!({"ok": false, "error": {"phase": "output", "kind": "output", "message": m}}),
        ),
    }
}

fn parse(rest: &[String], known: &[&str]) -> Result<Common, Fail> {
    let c = Common::parse(rest, known).map_err(usage)?;
    parsed()?;
    Ok(c)
}

fn name_of(path: &Path) -> String {
    if path == Path::new("-") {
        return "movie".to_string();
    }
    path.file_stem()
        .map_or_else(|| "movie".to_string(), |s| s.to_string_lossy().into_owned())
}

/// The colour transparent frames are shown over in video and thumbnails.
fn matte(meta: &Meta) -> [u8; 3] {
    meta.background
        .map_or([0, 0, 0], |c| c.map(|v| (v * 255.0).round() as u8))
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), Fail> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)
            .map_err(|e| Fail::Output(format!("cannot create {}: {e}", parent.display())))?;
    }
    atomic::write(path, bytes)
        .map_err(|e| Fail::Output(format!("cannot write {}: {e}", path.display())))
}

/// The frames `--at`, `--frame`, `--count`, `--from`/`--to` select.
fn select_frames(c: &Common, meta: &Meta, default_count: usize) -> Result<Vec<u64>, Fail> {
    let last = meta.frames.saturating_sub(1);
    if let Some(list) = c.extra.get("frame") {
        return Ok(number_list(list, "--frame")
            .map_err(usage)?
            .iter()
            .map(|k| (*k as u64).min(last))
            .collect());
    }
    if let Some(n) = c.extra_num::<u64>("seam").map_err(usage)? {
        // The last n frames, then the first n: the join of a loop.
        // A one-frame movie's join is that frame, twice.
        let n = n.min(meta.frames / 2).max(1).min(meta.frames);
        return Ok((meta.frames - n..meta.frames).chain(0..n).collect());
    }
    if let Some(list) = c.extra.get("at") {
        return Ok(number_list(list, "--at")
            .map_err(usage)?
            .iter()
            .map(|t| meta.frame_at(*t))
            .collect());
    }
    let (first, end) = range(c, meta)?;
    let count: usize = c
        .extra_num("count")
        .map_err(usage)?
        .unwrap_or(default_count);
    Ok(sheet::spread(end - first, count)
        .into_iter()
        .map(|k| k + first)
        .collect())
}

/// `--from`/`--to` as a half-open frame range.
fn range(c: &Common, meta: &Meta) -> Result<(u64, u64), Fail> {
    let from: f64 = c.extra_num("from").map_err(usage)?.unwrap_or(0.0);
    let to: f64 = c.extra_num("to").map_err(usage)?.unwrap_or(meta.duration);
    let first = ((from * meta.fps - 1e-9).ceil().max(0.0) as u64).min(meta.frames);
    let end = ((to * meta.fps - 1e-9).ceil().max(0.0) as u64).clamp(first, meta.frames);
    if first >= end {
        return Err(usage(format!(
            "--from {} --to {} selects no frames of a {}s movie",
            seconds(from),
            seconds(to),
            seconds(meta.duration)
        )));
    }
    Ok((first, end))
}

/// The engine options `c` asks for, with the analysis of `--audio FILE`
/// among the signals when `--signals` gives no `audio.*` (#192).
fn movie_options(c: &Common, default_scale: Scale) -> Result<Options, Fail> {
    let mut opts = c.options(default_scale).map_err(usage)?;
    analyze::attach(c, &mut opts.signals).map_err(analysis_failure)?;
    Ok(opts)
}

/// An analysis that could not be made: the file's fault is a usage error
/// (exit 2), the machine's (no ffmpeg) an output one (exit 3).
fn analysis_failure(f: analyze::Failure) -> Fail {
    match f {
        analyze::Failure::File(m) => usage(m),
        analyze::Failure::Machine(m) => Fail::Output(m),
    }
}

/// The program of a command that writes outputs, and from here on Ctrl-C
/// stops the run cleanly (#449). Not before: a program read from stdin
/// (`-`) is waited for in a read that a caught signal does not end, and
/// until it is read there is nothing to clean up, so Ctrl-C ends the
/// process at once there, as it always did (#510).
fn program(c: &Common) -> Result<(PathBuf, String), Fail> {
    let read = c.source().map_err(usage)?;
    interrupt::install();
    Ok(read)
}

fn cmd_info(rest: &[String]) -> Result<(), Fail> {
    let mut known = vec!["audio", "audio-offset"];
    known.extend(credit::FLAGS);
    let c = parse(rest, &known)?;
    // The soundtrack's credit (#195): the flags over the file's own tags.
    let flags = credit_flags(&c)?;
    let soundtrack = match c.extra.get("audio").map(PathBuf::from) {
        Some(f) if !f.is_file() => {
            return Err(usage(format!("--audio: no such file {}", f.display())));
        }
        Some(f) => Some((flags.over(credit::Credit::from_tags(&f)), f)),
        None => None,
    };
    let (path, source) = c.source().map_err(usage)?;
    let mut opts = c.options(Scale::Factor(1.0)).map_err(usage)?;
    analyze::offset(&c).map_err(analysis_failure)?;
    // The movie `frame` and `render` load: setup may read the sound, for a
    // length or a size. A sound that cannot be analysed still has a credit
    // to print, so here that is a warning.
    if let Err(analyze::Failure::File(m) | analyze::Failure::Machine(m)) =
        analyze::attach(&c, &mut opts.signals)
        && !c.quiet
    {
        eprintln!("warning: {m}; these are the facts of the movie without its sound's signals");
    }
    let movie = Movie::load(&source, &opts)?;
    let m = movie.meta();
    if c.json {
        let mut j = json!({"ok": true, "file": path, "movie": m.to_json()});
        if let Some((credit, f)) = &soundtrack {
            j["soundtrack"] = json!({"file": f, "credit": credit.json()});
        }
        outln!("{j}");
        return Ok(());
    }
    outln!("{}", m.title.as_deref().unwrap_or(&name_of(&path)));
    if let Some(d) = &m.description {
        outln!("  {d}");
    }
    outln!("  canvas      {} x {} units", m.width, m.height);
    outln!(
        "  output      {} x {} px (scale {})",
        m.pixel_width,
        m.pixel_height,
        m.scale
    );
    outln!(
        "  duration    {} s at {} fps = {} frames",
        seconds(m.duration),
        m.fps,
        m.frames
    );
    outln!(
        "  mode        {}{}",
        m.mode.name(),
        match m.mode {
            psanim::Mode::Pure => " (any frame, any order, in parallel)".to_string(),
            _ => format!(" ({} ticks/s, frames in order)", m.tick_rate),
        }
    );
    outln!("  seed        {}", m.seed);
    outln!(
        "  background  {}",
        m.background.map_or("transparent".to_string(), |c| format!(
            "{} {} {}",
            c[0], c[1], c[2]
        ))
    );
    outln!("  loop        {}", m.looping);
    if let Some(mb) = m.motion_blur {
        outln!(
            "  motion blur {} samples, shutter {}",
            mb.samples,
            mb.shutter
        );
    }
    for (k, v) in &m.params {
        outln!("  param       {k} (default {v})");
    }
    if let Some((credit, f)) = &soundtrack {
        outln!("  soundtrack  {}", f.display());
        outln!(
            "  credit      {}",
            if credit.is_empty() {
                "none: no title, artist, licence or source in the file's tags or the flags"
                    .to_string()
            } else {
                credit.line()
            }
        );
    }
    Ok(())
}

/// What `--at` and `--frame` asked for past the film's end, where
/// [`select_frames`] takes the last frame: a still of the wrong moment
/// looks like any other. The end itself (`--at` the duration) is the last
/// frame by any reading, and goes unremarked. `used`: how many of the
/// listed moments the command shows (`frame` takes the first).
fn past_the_end(c: &Common, meta: &Meta, used: usize) -> Result<Vec<String>, Fail> {
    let last = meta.frames.saturating_sub(1);
    let shown = format!("frame {last}, at {:.3} s", meta.time_of(last));
    let listed = |flag: &str| match c.extra.get(flag) {
        Some(list) => number_list(list, &format!("--{flag}")).map_err(usage),
        None => Ok(Vec::new()),
    };
    // As `select_frames` does: `--frame` before `--seam` before `--at`.
    let frames = listed("frame")?;
    let times = if frames.is_empty() && !c.has("seam") {
        listed("at")?
    } else {
        Vec::new()
    };
    let notes = frames
        .iter()
        .take(used)
        .filter(|k| **k as u64 > last)
        .map(|k| {
            format!(
                "--frame {k} is past the end (the film has {} frames): shown is the last, {shown}",
                meta.frames
            )
        })
        .chain(times.iter().take(used).filter(|t| **t > meta.duration + 1e-3).map(|t| {
            format!(
                "--at {t} is past the end (the film is {:.3} s long): shown is the last, {shown}",
                meta.duration
            )
        }))
        .collect();
    Ok(notes)
}

fn cmd_frame(rest: &[String]) -> Result<(), Fail> {
    let c = parse(rest, &["at", "frame", "audio", "audio-offset"])?;
    let (path, source) = program(&c)?;
    let mut movie = Movie::load(&source, &movie_options(&c, Scale::Factor(1.0))?)?;
    let meta = movie.meta().clone();
    let frames = select_frames(&c, &meta, 1)?;
    let index = *frames.first().ok_or_else(|| usage("no frame selected"))?;
    let out = c
        .output
        .clone()
        .unwrap_or_else(|| format!("{}_{index:05}.png", name_of(&path)).into());
    let started = Instant::now();
    // What a failing frame printed travels with the error, which shows it
    // (and puts it in --json).
    let (png, premultiplied, w, h, time) = movie.render_frame(index).map(|f| {
        (
            f.to_png(),
            f.premultiplied.to_vec(),
            f.width,
            f.height,
            f.time,
        )
    })?;
    let elapsed = started.elapsed().as_secs_f64();
    let mut flat = Vec::new();
    raster::flatten_onto(&premultiplied, matte(&meta), &mut flat);
    let stats = raster::stats(&flat, w as usize, h as usize);
    write_file(&out, &png)?;
    // What the program printed (`==`, `print`, `pstack`): the debugger.
    let printed = movie.take_printed();
    if !c.json && !printed.text.is_empty() {
        eprint!("{}", printed.text);
        if !printed.text.ends_with('\n') {
            eprintln!();
        }
    }
    let mut warnings = movie.text_warnings();
    warnings.extend(movie.setup_warnings());
    let notes = past_the_end(&c, &meta, 1)?;
    if !c.json {
        for w in &warnings {
            eprintln!("warning: {w}");
        }
        for n in &notes {
            eprintln!("note: {n}");
        }
    }
    if c.json {
        outln!(
            "{}",
            json!({"ok": true, "output": out, "frame": index, "time": time, "width": w, "height": h,
                   "render_seconds": elapsed, "stats": stats_json(&stats), "printed": printed.text,
                   "output_truncated": printed.truncated, "warnings": warnings, "notes": notes})
        );
    } else if !c.quiet {
        eprintln!(
            "wrote {} (frame {index}, t={time:.3}s, {w}x{h}, {:.1} ms)",
            out.display(),
            elapsed * 1e3
        );
    }
    Ok(())
}

fn stats_json(s: &raster::Stats) -> serde_json::Value {
    let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
    json!({"luma": r3(s.luma), "coverage": r3(s.coverage), "bbox": s.bbox,
           "mean_rgb": [r3(s.mean_rgb[0]), r3(s.mean_rgb[1]), r3(s.mean_rgb[2])]})
}

fn cmd_sheet(rest: &[String]) -> Result<(), Fail> {
    let c = parse(
        rest,
        &[
            "at",
            "frame",
            "count",
            "from",
            "to",
            "cols",
            "thumb",
            "seam",
            "events",
            "audio",
            "audio-offset",
        ],
    )?;
    if let (true, Some(other)) = (
        c.has("events"),
        ["at", "frame", "seam"].iter().find(|f| c.has(f)),
    ) {
        return Err(usage(format!(
            "--events and --{other} both choose the frames: give one"
        )));
    }
    let (path, source) = program(&c)?;
    let thumb: u32 = c.extra_num("thumb").map_err(usage)?.unwrap_or(320);
    // Render at thumbnail size directly unless a size was asked for: a
    // sheet is a preview, and small frames are fast.
    let opts = movie_options(&c, Scale::Width(thumb))?;
    // Loaded once: its metadata chooses the frames, and it renders them.
    let mut first = Movie::load(&source, &opts)?;
    let meta = first.meta().clone();
    let mut printed = first.take_printed();
    let picked = match c.extra.get("events") {
        Some(name) => Some(EventFrames::pick(&c, name, &opts.signals, &meta)?),
        None => None,
    };
    let frames = match &picked {
        Some(p) => p.frames.clone(),
        None => select_frames(&c, &meta, 12)?,
    };
    let cols: usize = c.extra_num("cols").map_err(usage)?.unwrap_or(4);
    let out = c
        .output
        .clone()
        .unwrap_or_else(|| format!("{}_sheet.png", name_of(&path)).into());
    let started = Instant::now();
    let made = contact_sheet(
        first,
        &source,
        &opts,
        &frames,
        c.threads,
        cols,
        thumb,
        &name_of(&path),
        picked.as_ref(),
        &mut printed,
    );
    // What was printed is the best clue to a frame that failed, too.
    report_printed(&printed, c.json);
    let made = made?;
    write_file(&out, &made.png)?;
    let elapsed = started.elapsed().as_secs_f64();
    let notes = match &picked {
        Some(_) => Vec::new(),
        None => past_the_end(&c, &meta, usize::MAX)?,
    };
    if !c.json {
        for n in &notes {
            eprintln!("note: {n}");
        }
    }
    if c.json {
        let mut facts = json!({"ok": true, "output": out, "frames": frames, "notes": notes, "width": made.width, "height": made.height,
                   "seconds": elapsed, "printed": printed.text, "output_truncated": printed.truncated});
        if let Some(p) = &picked {
            facts["events"] = json!({"name": p.track.0, "shown": p.shown, "in_range": p.in_range});
        }
        outln!("{facts}");
    } else if !c.quiet {
        eprintln!(
            "wrote {} ({} frames, {}x{}, {:.2} s)",
            out.display(),
            frames.len(),
            made.width,
            made.height,
            elapsed
        );
        if let Some(note) = picked.as_ref().and_then(EventFrames::left_out) {
            eprintln!("note: {note}: --count N shows more, --from T starts later");
        }
    }
    Ok(())
}

/// The frames `sheet --events NAME` shows: at each event the first frame
/// that can show it, and the one before.
struct EventFrames {
    /// The track's name, and all its events' times.
    track: (String, Vec<f64>),
    frames: Vec<u64>,
    /// How many events the frames are of, and how many the range has.
    shown: usize,
    in_range: usize,
}

impl EventFrames {
    fn pick(c: &Common, name: &str, signals: &Signals, meta: &Meta) -> Result<Self, Fail> {
        let track =
            events::find(name, signals, meta).map_err(|e| usage(format!("--events: {e}")))?;
        let (first, end) = range(c, meta)?;
        let count: usize = c.extra_num("count").map_err(usage)?.unwrap_or(8);
        let at: Vec<u64> = track
            .1
            .iter()
            .filter_map(|t| events::frame_of(*t, meta))
            .filter(|f| (first..end).contains(f))
            .collect();
        if at.is_empty() || count == 0 {
            return Err(usage(format!(
                "--events {}: no events in the frames asked for ({:.2} to {:.2} s)",
                track.0,
                meta.time_of(first),
                meta.time_of(end)
            )));
        }
        let shown = count.min(at.len());
        let mut frames: Vec<u64> = at[..shown]
            .iter()
            .flat_map(|&f| [f.saturating_sub(1), f])
            .collect();
        frames.sort_unstable();
        frames.dedup();
        Ok(EventFrames {
            track,
            frames,
            shown,
            in_range: at.len(),
        })
    }

    /// What the sheet leaves out, if anything.
    fn left_out(&self) -> Option<String> {
        (self.shown < self.in_range).then(|| {
            format!(
                "the first {} of {} {} events",
                self.shown, self.in_range, self.track.0
            )
        })
    }
}

/// A contact sheet, encoded.
struct SheetPng {
    png: Vec<u8>,
    width: u32,
    height: u32,
}

/// The contact sheet of `frames` of the movie `first` (loaded from
/// `source` with `opts`, at thumbnail size), composed and encoded: what
/// `psanim sheet` writes, and `render --contact-sheet` too, so the two are
/// the same bytes. A movie with sound among its signals gets a strip of it
/// under each row (`strip.rs`). What the frames print is appended to
/// `printed`, also when one fails.
#[allow(clippy::too_many_arguments)]
fn contact_sheet(
    first: Movie,
    source: &str,
    opts: &Options,
    frames: &[u64],
    threads: usize,
    cols: usize,
    thumb: u32,
    name: &str,
    events: Option<&EventFrames>,
    printed: &mut psanim::Printed,
) -> Result<SheetPng, Fail> {
    let meta = first.meta().clone();
    let mut stills = Vec::new();
    render_frames_from(first, source, opts, frames, threads, |f: Rendered| {
        stills.push(Still {
            index: f.index,
            time: f.time,
            width: f.width,
            height: f.height,
            premultiplied: f.premultiplied,
        });
        printed.append(&f.printed);
        Ok(())
    })?;
    let title = sheet::default_title(&meta, name);
    let page = match strip::Sound::of(&opts.signals, &meta, events.map(|e| &e.track)) {
        None => sheet::compose(&stills, cols, thumb, Some(&title), matte(&meta)),
        Some(sound) => sound.sheet(
            &stills,
            cols,
            thumb,
            &title,
            events.and_then(EventFrames::left_out).as_deref(),
            matte(&meta),
        ),
    }
    .map_err(Fail::Output)?;
    let png = psanim::encode_png(&page).map_err(|e| Fail::Output(e.to_string()))?;
    Ok(SheetPng {
        png,
        width: page.width(),
        height: page.height(),
    })
}

/// What a render says of a sound's name that nothing makes.
const CUE_HINT: &str = "a film's sounds are the files of the --sounds map, then the built-in voices; `psanim voice` lists the voices";

/// `--sounds MAP.json`, read and its files checked (#194); none, an empty
/// map.
fn sound_map(c: &Common) -> Result<mix::SoundMap, Fail> {
    match c.extra.get("sounds") {
        Some(f) => mix::SoundMap::read(Path::new(f)).map_err(|e| usage(format!("--sounds: {e}"))),
        None => Ok(mix::SoundMap::default()),
    }
}

/// The soundtrack's credit the `--audio-title`, `--audio-artist`,
/// `--audio-licence` and `--audio-source` flags give (#195); each needs
/// `--audio`.
fn credit_flags(c: &Common) -> Result<credit::Credit, Fail> {
    let mut got = credit::FLAGS.iter().map(|f| {
        c.extra
            .get(*f)
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    });
    let mut next = || got.next().flatten();
    let credit = credit::Credit {
        title: next(),
        artist: next(),
        licence: next(),
        source: next(),
    };
    if let Some(f) = credit::FLAGS.iter().find(|f| c.has(f))
        && !c.has("audio")
    {
        return Err(usage(format!("--{f} needs --audio FILE")));
    }
    Ok(credit)
}

/// `--audio-gain DB`: the soundtrack's level under the movie's sounds.
fn audio_gain(c: &Common) -> Result<Option<f64>, Fail> {
    let gain: Option<f64> = c.extra_num("audio-gain").map_err(usage)?;
    if let Some(g) = gain {
        if !g.is_finite() || g.abs() > 60.0 {
            return Err(usage(format!(
                "--audio-gain: '{g}' is not a level in dB from -60 to 60"
            )));
        }
        if !c.has("audio") {
            return Err(usage("--audio-gain needs --audio FILE"));
        }
    }
    Ok(gain)
}

fn cmd_render(rest: &[String]) -> Result<(), Fail> {
    let c = parse(
        rest,
        &[
            "from",
            "to",
            "crf",
            "format",
            "gif-colors",
            "gif-dither",
            "audio",
            "audio-offset",
            "audio-gain",
            "audio-title",
            "audio-artist",
            "audio-licence",
            "audio-source",
            "loudness",
            "poster",
            "poster-at",
            "contact-sheet",
            "count",
            "cols",
            "thumb",
            "no-sounds",
            "sounds",
        ],
    )?;
    let (path, source) = program(&c)?;
    let opts = movie_options(&c, Scale::Factor(1.0))?;
    // The sounds the movie makes are counted, not made or mixed (#576).
    let no_sounds = c.has("no-sounds");
    // The sound map (#194): names to files, looked up before the voices.
    let sound_map = sound_map(&c)?;
    if c.has("poster-at") && !c.has("poster") {
        return Err(usage("--poster-at needs --poster FILE.png"));
    }
    for flag in ["count", "cols", "thumb"] {
        if c.has(flag) && !c.has("contact-sheet") {
            return Err(usage(format!("--{flag} needs --contact-sheet FILE.png")));
        }
    }
    let poster_at: f64 = c.extra_num("poster-at").map_err(usage)?.unwrap_or(0.0);
    let thumb: u32 = c.extra_num("thumb").map_err(usage)?.unwrap_or(320);
    let cols: usize = c.extra_num("cols").map_err(usage)?.unwrap_or(4);
    let count: usize = c.extra_num("count").map_err(usage)?.unwrap_or(12);
    let out = c
        .output
        .clone()
        .unwrap_or_else(|| format!("{}.mp4", name_of(&path)).into());
    let named = c.extra.get("format");
    let format = match named {
        Some(name) => Format::from_name(name),
        None => Format::from_path(&out),
    }
    .map_err(usage)?;
    // A PNG sequence is a directory. A name with no extension that is
    // already something else (`/dev/null`, a FIFO, a file) is not made
    // into one: a video goes into it if `--format` names one (#539).
    if format == Format::PngSequence && std::fs::metadata(&out).is_ok_and(|m| !m.is_dir()) {
        return Err(usage(match named {
            Some(_) => format!(
                "{} is not a directory, so it cannot hold a PNG sequence",
                out.display()
            ),
            None => format!(
                "{} is not a directory, so it cannot hold a PNG sequence, and has no extension to name a video format: pass --format mp4, webm or gif to write a video into it",
                out.display()
            ),
        }));
    }
    let gif = GifStyle {
        colors: c.extra_num("gif-colors").map_err(usage)?,
        dither: c
            .extra
            .get("gif-dither")
            .map(|d| Dither::from_name(d))
            .transpose()
            .map_err(usage)?,
    };
    if let Some(n) = gif.colors.filter(|n| !GIF_COLORS.contains(n)) {
        return Err(usage(format!(
            "--gif-colors: {n} is outside {}..={}",
            GIF_COLORS.start(),
            GIF_COLORS.end()
        )));
    }
    if gif != GifStyle::default() && format != Format::Gif {
        let flag = if gif.colors.is_some() {
            "--gif-colors"
        } else {
            "--gif-dither"
        };
        return Err(usage(format!(
            "{flag} is for a GIF, and this render writes {}",
            format.name()
        )));
    }
    let audio_offset: f64 = c.extra_num("audio-offset").map_err(usage)?.unwrap_or(0.0);
    if !audio_offset.is_finite() {
        return Err(usage(format!(
            "--audio-offset: '{audio_offset}' is not a number of seconds"
        )));
    }
    if c.has("audio-offset") && !c.has("audio") {
        return Err(usage("--audio-offset needs --audio FILE"));
    }
    // The soundtrack's level under the sounds, and the final mix's
    // loudness (#195).
    let audio_gain = audio_gain(&c)?;
    let loudness: Option<f64> = c.extra_num("loudness").map_err(usage)?;
    if let Some(l) = loudness.filter(|l| !loudness::TARGETS.contains(l)) {
        return Err(usage(format!(
            "--loudness: '{l}' is not a loudness in LUFS from {} to {}",
            loudness::TARGETS.start(),
            loudness::TARGETS.end()
        )));
    }
    let credit_flags = credit_flags(&c)?;
    let audio_file = c.extra.get("audio").map(std::path::PathBuf::from);
    let with_sound = format.audio_codec().is_some();
    if loudness.is_some() && !with_sound {
        eprintln!(
            "warning: --loudness is ignored: a {} has no sound",
            format.name()
        );
    }
    if let Some(f) = &audio_file {
        if !f.is_file() {
            return Err(usage(format!("--audio: no such file {}", f.display())));
        }
        if !with_sound {
            // GIFs and PNG sequences have no sound; the frames are still worth having.
            eprintln!(
                "warning: --audio is not muxed (its analysis is still read as signals): a {} has no sound (use .mp4, .webm, or --format webm-alpha, prores, prores4444 or ffv1)",
                format.name()
            );
        }
    }
    // The file's length, known before rendering: a file ffmpeg cannot read
    // fails now, not after the last frame.
    let source_seconds = match &audio_file {
        Some(f) if with_sound => Some(Soundtrack::probe(f, &interrupt::caught).map_err(
            |e| match e {
                Ok(bad_file) => usage(bad_file),
                Err(no_tool) => Fail::Output(no_tool),
            },
        )?),
        _ => None,
    };
    let mut movie = Movie::load(&source, &opts)?;
    let meta = movie.meta().clone();
    if format.keeps_alpha()
        && format != Format::PngSequence
        && meta.background.is_some()
        && !c.quiet
    {
        // Not an error: the file is still right, only every pixel is opaque.
        eprintln!(
            "note: the movie's /Background is a colour, so every frame of this {} is opaque; /Background /transparent leaves the background clear",
            format.name()
        );
    }
    let mut printed = movie.take_printed();
    let (first, end) = range(&c, &meta)?;
    // Said before the work, which it may save.
    let length_note = audio_file
        .as_ref()
        .zip(source_seconds)
        .and_then(|(f, probed)| {
            // The length `check` goes by, so the two agree.
            let seconds = analyze::seconds_of(f).unwrap_or(probed);
            length::note(
                &source,
                &opts,
                &movie,
                (first, end),
                (audio_offset, seconds),
            )
        });
    if let Some(n) = &length_note
        && !c.quiet
    {
        eprintln!("note: {n}");
    }
    let frames: Vec<u64> = (first..end).collect();
    let threads = effective_threads(&meta, c.threads, frames.len());
    // The poster: one of the frames this render draws, kept as `frame`
    // would write it, so a film that cannot seek is not played again.
    let poster = match c.extra.get("poster") {
        Some(file) => {
            let index = meta.frame_at(poster_at);
            if !(first..end).contains(&index) {
                return Err(usage(format!(
                    "--poster-at {poster_at} is frame {index}, outside the frames rendered ({first} to {})",
                    end - 1
                )));
            }
            Some((PathBuf::from(file), index))
        }
        None => None,
    };
    let mut poster_png: Option<(Vec<u8>, f64)> = None;
    let crf: Option<u32> = c.extra_num("crf").map_err(usage)?;
    // The soundtrack covers the same span as the frames: it starts at the
    // first frame's time and lasts as long as the frames do.
    let soundtrack = audio_file
        .zip(source_seconds)
        .map(|(path, source_seconds)| Soundtrack {
            credit: credit_flags.clone().over(credit::Credit::from_tags(&path)),
            path,
            offset: audio_offset,
            start: first as f64 / meta.fps,
            seconds: frames.len() as f64 / meta.fps,
            source_seconds,
            gain_db: audio_gain.unwrap_or(0.0),
        });
    let mut encoder = Encoder::start(
        format,
        named.is_some(),
        &out,
        FrameShape {
            width: meta.pixel_width,
            height: meta.pixel_height,
            fps: meta.fps,
        },
        crf,
        &gif,
        meta.looping,
        soundtrack.as_ref(),
    )
    .map_err(Fail::Output)?;
    let matte = matte(&meta);
    // A format that keeps alpha takes the frames as they are, straight;
    // the others take them flattened onto the background colour.
    let keeps_alpha = format.keeps_alpha();
    let started = Instant::now();
    let total = frames.len();
    let mut done = 0usize;
    let mut flat = Vec::new();
    let mut last_report = Instant::now();
    // A progress line is for a person at a terminal; in a pipe or a log it
    // is noise, so only the final summary is printed there.
    let show = !c.quiet && !c.json && std::io::IsTerminal::is_terminal(&std::io::stderr());
    // The contact sheet renders at thumbnail size, on a thread of its own
    // beside the video: a movie that renders on one thread leaves the other
    // cores idle, so on an idle machine the sheet adds little wall time
    // (it is still a pass through the movie, at the small size).
    let sheet_job = c
        .extra
        .get("contact-sheet")
        .map(|file| SheetJob::start(&c, &path, &source, &opts, file, &meta, thumb, cols, count))
        .transpose()?;
    // The sounds the movie's ticks make, placed where they play in the film
    // (#475). Only a simulation or a persistent movie sounds; either renders
    // on this thread, in order.
    let mut sounds = mix::Mix::default();
    sounds.muted = no_sounds;
    sounds.map = sound_map;
    // The cues (`/Cues`, #194) in the span, at their own times; a name
    // nothing makes stops the render before its first frame.
    sounds
        .add_cues(
            &meta.cues,
            first as f64 / meta.fps,
            // Never past the movie's end, which `check` calls unheard,
            // though the last frame may run over it.
            ((first + total as u64) as f64 / meta.fps).min(meta.duration),
        )
        .map_err(|e| {
            let mut e = Error::new(psanim::Phase::Load, "sound", e);
            e.hint = Some(CUE_HINT.into());
            Fail::Program(Box::new(e))
        })?;
    // The files the cues name are read now, so one ffmpeg cannot read
    // fails before the first frame, as a soundtrack does; those a step
    // names are read once the frames are done, and probed now, so one
    // ffmpeg cannot read fails before the first frame too. A pure movie
    // has no step to name them.
    if with_sound && !no_sounds {
        // An ffmpeg that hangs is the machine's fault, not the map's (#826).
        let unread = |e: String| {
            if encode::is_stuck(&e) {
                Fail::Output(e)
            } else {
                usage(e)
            }
        };
        sounds.load_files(&interrupt::caught).map_err(unread)?;
        if meta.mode != psanim::Mode::Pure {
            sounds.probe_files(&interrupt::caught).map_err(unread)?;
        }
    }
    let place = {
        let (start, fps, tick_rate) = (first as f64 / meta.fps, meta.fps, meta.tick_rate);
        let persistent = meta.mode == psanim::Mode::Persistent;
        move |t: f64, shown: f64| mix::place(t, shown, start, fps, tick_rate, persistent)
    };
    // A sound no voice makes is the program's error, at the frame that made it.
    let mut unsounded: Option<Error> = None;
    let rendered = render_frames_from(movie, &source, &opts, &frames, threads, |f: Rendered| {
        let mut said = f.sounds;
        if f.index == first && said.list.first().is_some_and(|s| s.catchup) {
            // The outbox drops the oldest first, and the first frame's
            // catch-up ticks run before its own: with a catch-up sound
            // still kept, every sound dropped was catch-up, left out anyway.
            said.dropped = 0;
        }
        if let Err(e) = sounds.take(said, |t| place(t, f.time)) {
            let phase = psanim::Phase::Frame {
                index: f.index,
                time: f.time,
            };
            let mut e = Error::new(phase, "sound", e);
            e.hint = Some(CUE_HINT.into());
            unsounded = Some(e);
            return Err("a sound no voice makes".into());
        }
        if poster.as_ref().is_some_and(|(_, k)| *k == f.index) {
            let page =
                psanim::Page::from_premultiplied_rgba8(f.width, f.height, f.premultiplied.clone())
                    .ok_or("the poster frame is not a valid page size")?;
            let png = psanim::encode_png(&page).map_err(|e| e.to_string())?;
            poster_png = Some((png, f.time));
        }
        if keeps_alpha {
            encode::unpremultiply_into(&f.premultiplied, &mut flat);
        } else {
            raster::flatten_onto(&f.premultiplied, matte, &mut flat);
        }
        encoder.write(&flat, || {
            psanim::Page::from_premultiplied_rgba8(f.width, f.height, f.premultiplied.clone())
                .and_then(|p| psanim::encode_png(&p).ok())
                .unwrap_or_default()
        })?;
        printed.append(&f.printed);
        done += 1;
        if show && (last_report.elapsed().as_millis() > 200 || done == total) {
            last_report = Instant::now();
            let secs = started.elapsed().as_secs_f64();
            let rate = done as f64 / secs.max(1e-6);
            eprint!(
                "\r  frame {done}/{total} ({:.0}%)  {rate:.1} fps  eta {:.0}s   ",
                100.0 * done as f64 / total as f64,
                (total - done) as f64 / rate.max(1e-6)
            );
            let _ = std::io::stderr().flush();
        }
        Ok(())
    })
    .inspect_err(|_| {
        if show {
            eprintln!();
        }
        report_printed(&printed, c.json);
    });
    if let Some(e) = unsounded {
        return Err(Fail::Program(Box::new(e)));
    }
    rendered?;
    let render_secs = started.elapsed().as_secs_f64();
    if show {
        eprintln!();
    }
    // With sounds, the film's sound is their mix over the soundtrack;
    // without, the video is finished as it was started, so a render with
    // no `sound` is the file it always was. A soundtrack given a level or
    // a loudness (#195) goes through the mix too, so it is limited as the
    // sounds are and normalized as a whole.
    let with_sounds = !sounds.is_empty() && !no_sounds;
    let adjusted = soundtrack.is_some() && (loudness.is_some() || audio_gain.is_some());
    let mut mixed = false;
    let mut normalized: Option<loudness::Normalized> = None;
    if !with_sound || !(with_sounds || adjusted) {
        if loudness.is_some() && with_sound && soundtrack.is_none() && !c.quiet {
            eprintln!("warning: --loudness is ignored: the film has no sound to normalize");
        }
        encoder.finish().map_err(Fail::Output)?;
    } else {
        // Ctrl-C stops the decode and the mix too (#576).
        if with_sounds {
            sounds
                .load_files(&interrupt::caught)
                .map_err(Fail::Output)?;
        }
        let none = mix::Mix::default();
        let heard = if with_sounds { &sounds } else { &none };
        let seconds = total as f64 / meta.fps;
        let mut feed = |sink: &mut mix::Sink| {
            heard.stream(seconds, soundtrack.as_ref(), &interrupt::caught, sink)
        };
        // A loudness is the whole mix's, so it is made once to be measured
        // and changed, and the film takes what came of it.
        let track = match loudness {
            Some(target) => {
                let (t, n) = loudness::normalize(
                    mix::frames(seconds),
                    &mut feed,
                    target,
                    &interrupt::caught,
                )
                .map_err(Fail::Output)?;
                normalized = Some(n);
                Some(t)
            }
            None => None,
        };
        let mut feed = |sink: &mut mix::Sink| match &track {
            Some(t) => t.stream(sink),
            None => feed(sink),
        };
        let none = credit::Credit::default();
        let credit = soundtrack.as_ref().map_or(&none, |s| &s.credit);
        mixed = encoder
            .finish_with_mix(format, named.is_some(), &out, &mut feed, mix::RATE, credit)
            .map_err(Fail::Output)?;
        if !mixed {
            // A sound that cannot be made is an error all the same.
            feed(&mut |_| Ok(())).map_err(Fail::Output)?;
        }
        if !mixed && (adjusted || loudness.is_some()) && !c.quiet {
            eprintln!(
                "warning: the film was written in place, with no file to add its sound to: it has {}",
                if soundtrack.is_some() {
                    "the soundtrack, not normalized (--loudness) and not limited"
                } else {
                    "no sound"
                }
            );
        }
    }
    // How loud the film is, measured from the file written (#195).
    let has_sound = with_sound && (mixed || (soundtrack.is_some() && !adjusted));
    let measured = if has_sound
        && (c.json || loudness.is_some())
        && std::fs::metadata(&out).is_ok_and(|m| m.is_file())
    {
        // The film is in place by now, and right: a measure that fails
        // (or Ctrl-C during it) leaves it there, its loudness untold.
        match loudness::measure_file(&out, &interrupt::caught) {
            Ok(m) => Some(m),
            Err(e) => {
                if !c.quiet {
                    eprintln!("warning: the film's loudness was not measured: {e}");
                }
                None
            }
        }
    } else {
        None
    };
    // A target the peaks do not allow is missed, not met by clipping:
    // said, as is a peak the encoder pushed over full scale.
    if let (Some(m), Some(target)) = (&measured, loudness)
        && !c.quiet
    {
        // Left as it was: nothing to measure, whatever its peaks.
        let untold = normalized.as_ref().is_some_and(|n| n.mode.is_none());
        if untold {
            eprintln!(
                "warning: --loudness {target}: the film's sound is left as it is: silent, or too quiet or too short to have a loudness"
            );
        } else if let Some(i) = m.integrated.filter(|i| (i - target).abs() > 1.0) {
            eprintln!(
                "warning: --loudness {target}: the film measures {i:.1} LUFS; its peaks leave loudnorm no more room"
            );
        }
        if let Some(p) = m.true_peak.filter(|p| *p > 0.0) {
            eprintln!(
                "warning: --loudness {target}: the film's true peak is {p:.1} dBTP, over full scale after encoding; a lower target leaves room"
            );
        }
    }
    if !sounds.is_empty() && !mixed && !no_sounds && !c.quiet {
        // Not an error: the pictures are still right.
        eprintln!(
            "warning: the movie made {} sound{} ({}), not in this {}: {}",
            sounds.len(),
            if sounds.len() == 1 { "" } else { "s" },
            sounds.names(),
            format.name(),
            if with_sound {
                "it was written in place, with no file to add them to"
            } else {
                "it has no sound (use .mp4, .webm, or --format webm-alpha, prores, prores4444 or ffv1)"
            }
        );
    }
    if sounds.dropped > 0 && !no_sounds && !c.quiet {
        eprintln!(
            "warning: {} sounds were lost: the movie's ticks made more than {} between two frames",
            sounds.dropped,
            psanim::sound::MAX_SOUNDS
        );
    }
    report_printed(&printed, c.json);
    let poster_json = match (&poster, poster_png) {
        (Some((file, index)), Some((png, time))) => {
            write_file(file, &png)?;
            Some(json!({"output": file, "frame": index, "time": time}))
        }
        _ => None,
    };
    let sheet_json = match sheet_job {
        Some(job) => Some(job.finish()?),
        None => None,
    };
    // Every output written, the sheet's wait included.
    let total_secs = started.elapsed().as_secs_f64();
    let bytes = if format == Format::PngSequence {
        0
    } else {
        std::fs::metadata(&out).map_or(0, |m| m.len())
    };
    let audio_json = soundtrack.as_ref().map(|a| {
        json!({"file": a.path, "codec": format.audio_codec(),
               "offset": a.offset, "start": a.start, "seconds": a.seconds,
               "source_seconds": a.source_seconds, "cut": a.is_cut(),
               "gain_db": a.gain_db, "credit": a.credit.json()})
    });
    let loudness_json = measured.map(|m| {
        let mut j = m.json();
        j["target_lufs"] = json!(loudness);
        if let Some(n) = &normalized {
            j["before"] = n.before.json();
            j["mode"] = json!(n.mode);
            j["passes"] = json!(n.passes);
        }
        j
    });
    if c.json {
        outln!(
            "{}",
            json!({"ok": true, "output": out, "format": format.name(), "frames": total, "audio": audio_json,
                   "loudness": loudness_json,
                   "sounds": (!sounds.is_empty() || sounds.dropped > 0).then(|| sounds.json(mixed && with_sounds)),
                   "width": meta.pixel_width, "height": meta.pixel_height, "fps": meta.fps,
                   "seconds_of_video": total as f64 / meta.fps, "threads": threads,
                   "render_seconds": render_secs, "total_seconds": total_secs,
                   "frames_per_second": total as f64 / render_secs.max(1e-9), "bytes": bytes,
                   "printed": printed.text, "output_truncated": printed.truncated,
                   "poster": poster_json, "contact_sheet": sheet_json,
                   "notes": length_note.iter().collect::<Vec<_>>()})
        );
    } else if !c.quiet {
        eprintln!(
            "wrote {} ({}{}, {total} frames, {}x{}, {:.1} s on {threads} thread{}, {:.1} fps{})",
            out.display(),
            format.name(),
            match (soundtrack.is_some() || mixed)
                .then_some(format.audio_codec())
                .flatten()
            {
                Some("aac") => " + AAC audio",
                Some("pcm_s16le") => " + PCM audio",
                Some("flac") => " + FLAC audio",
                Some(_) => " + Opus audio",
                None => "",
            },
            meta.pixel_width,
            meta.pixel_height,
            total_secs,
            if threads == 1 { "" } else { "s" },
            total as f64 / render_secs.max(1e-9),
            if bytes > 0 {
                format!(", {:.1} MB", bytes as f64 / 1e6)
            } else {
                String::new()
            }
        );
        if mixed && with_sounds {
            eprintln!(
                "  with {} sounds mixed in: {}",
                sounds.len(),
                sounds.names()
            );
        }
        if let (Some(m), Some(target)) = (&measured, loudness) {
            let db = |v: Option<f64>| v.map_or("-inf".to_string(), |v| format!("{v:.1}"));
            eprintln!(
                "  loudness {} LUFS (asked for {target}), true peak {} dBTP{}",
                db(m.integrated),
                db(m.true_peak),
                match normalized.as_ref().and_then(|n| n.mode.as_deref()) {
                    Some(mode) => format!(", loudnorm {mode}"),
                    None => ", silent: left as it was".to_string(),
                }
            );
        }
        if let Some(p) = &poster_json {
            eprintln!(
                "wrote {} (poster, frame {})",
                p["output"].as_str().unwrap_or_default(),
                p["frame"]
            );
        }
        if let Some(s) = &sheet_json {
            eprintln!(
                "wrote {} (contact sheet, {} frames, {}x{})",
                s["output"].as_str().unwrap_or_default(),
                s["frames"].as_array().map_or(0, Vec::len),
                s["width"],
                s["height"]
            );
        }
    }
    Ok(())
}

/// `psanim voice NAME [-o FILE.wav] [--rate R] [--opts JSON]`: a built-in
/// voice's samples (`psanim::voice`), as `sound` makes it in a film, in a
/// mono 32-bit float WAV, so a voice can be heard with no movie and no
/// host. With no name, the voices and their options.
/// `psanim analyze FILE [-o OUT.csv] [--bands N] [--rate ROWS]` (#192):
/// the sound file's audio signals as a `--signals` CSV.
fn cmd_analyze(rest: &[String]) -> Result<(), Fail> {
    let c = parse(rest, &["bands", "rate"])?;
    let file = c
        .file
        .clone()
        .ok_or_else(|| usage("analyze needs a sound file: psanim analyze song.ogg -o song.csv"))?;
    let o = analyze::Options {
        bands: c
            .extra_num("bands")
            .map_err(usage)?
            .unwrap_or(psanim::audio::DEFAULT_BANDS),
        rows: c
            .extra_num("rate")
            .map_err(usage)?
            .unwrap_or(psanim::audio::ROWS_PER_SECOND as u32),
    };
    o.check().map_err(usage)?;
    let room = analyze::Room::new(c.max_memory());
    let mut sound = analyze::SoundFile::open(&file)
        .map_err(|e| usage(format!("cannot read {}: {e}", file.display())))?;
    let out = c.output.clone().unwrap_or_else(|| analyze::sidecar(&file));
    if analyze::same_file(&file, &out) {
        return Err(usage(format!(
            "-o {} would write over the sound file",
            out.display()
        )));
    }
    interrupt::install();
    let started = Instant::now();
    let made = analyze::analyze_file(&mut sound, o, &room, &interrupt::caught)
        .map_err(analysis_failure)?;
    let elapsed = started.elapsed().as_secs_f64();
    write_file(&out, made.csv.as_bytes())?;
    let h = &made.header;
    let seconds = h.samples as f64 / f64::from(h.sample_rate);
    // The tempo as `counts` reads it from the track, to a hundredth.
    let bpm = psanim::signals::beat_length(&made.beats).map(|d| (6000.0 / d).round() / 100.0);
    let first = made.beats.first();
    if c.json {
        outln!(
            "{}",
            json!({"ok": true, "output": out, "version": h.version, "bands": o.bands,
                   "rate": o.rows, "rows": made.rows, "onsets": made.onsets,
                   "beats": made.beats.len(), "bpm": bpm, "first_beat": first,
                   "sound_end": made.sound_end.map(hundredths),
                   "rests": made.rests.iter().map(|(a, b)| json!({"from": hundredths(*a), "to": hundredths(*b)})).collect::<Vec<_>>(),
                   "seconds": seconds, "sample_rate": h.sample_rate,
                   "decoder": h.decoder, "sha256": h.sha256,
                   "elapsed": (elapsed * 1000.0).round() / 1000.0})
        );
    } else {
        let beats = match (bpm, first) {
            (Some(bpm), Some(first)) => format!(
                "{} beats at {bpm:.1} bpm, the first at {first:.2} s",
                made.beats.len()
            ),
            _ => "no beat found".to_string(),
        };
        outln!(
            "wrote {} ({} rows at {} a second, {} bands, {} onsets; {beats}; {seconds:.2} s at {} Hz, read by {}, in {elapsed:.2} s)",
            out.display(),
            made.rows,
            o.rows,
            o.bands,
            made.onsets,
            h.sample_rate,
            h.decoder
        );
        const SHOWN: usize = 8;
        let mut rests: Vec<String> = made
            .rests
            .iter()
            .take(SHOWN)
            .map(|(a, b)| format!("{a:.2} to {b:.2} s"))
            .collect();
        if made.rests.len() > SHOWN {
            rests.push(format!(
                "{} more (--json has them all)",
                made.rests.len() - SHOWN
            ));
        }
        match made.sound_end {
            Some(end) => outln!(
                "  the sound ends at {end:.2} s; {}",
                if rests.is_empty() {
                    "no rest of 2 s or more before it".to_string()
                } else {
                    format!("rests of 2 s or more: {}", rests.join(", "))
                }
            ),
            None => outln!("  silence throughout"),
        }
    }
    Ok(())
}

/// A length of time as people read it: to a thousandth, so that `4.8 3 mul`
/// is 14.4 and not 14.399999999999999. The JSON has the number itself.
fn seconds(t: f64) -> f64 {
    let r = (t * 1e3).round() / 1e3;
    if r == 0.0 || !r.is_finite() { t } else { r }
}

/// To a hundredth, as the plain text has a time.
fn hundredths(t: f64) -> f64 {
    (t * 100.0).round() / 100.0
}

fn cmd_voice(rest: &[String]) -> Result<(), Fail> {
    let (mut name, mut output, mut rate, mut opts) = (None, None, None, None);
    let (mut json_out, mut quiet) = (false, false);
    let mut args = rest.iter();
    while let Some(a) = args.next() {
        let (flag, inline) = match a.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        let mut value = |flag: &str| {
            inline
                .clone()
                .or_else(|| args.next().cloned())
                .ok_or_else(|| usage(format!("{flag} needs a value")))
        };
        match flag {
            "--json" => json_out = true,
            "-q" | "--quiet" => quiet = true,
            "-o" | "--output" => output = Some(PathBuf::from(value(flag)?)),
            "--rate" => {
                let v = value(flag)?;
                rate = Some(v.parse::<u32>().map_err(|_| {
                    usage(format!(
                        "--rate: '{v}' is not a whole number of samples a second"
                    ))
                })?);
            }
            "--opts" => opts = Some(value(flag)?),
            f if f.starts_with('-') && f != "-" => {
                return Err(usage(format!(
                    "voice takes NAME, -o FILE.wav, --rate R, --opts JSON, --json and -q, not {f}"
                )));
            }
            n if name.is_none() => name = Some(n.trim_start_matches('/').to_string()),
            n => return Err(usage(format!("voice takes one name, not also '{n}'"))),
        }
    }
    parsed()?;
    // Ctrl-C leaves no temporary file behind (#449).
    interrupt::install();
    let Some(name) = name else {
        if json_out {
            let list: Vec<_> = psanim::voice::VOICES
                .iter()
                .map(|v| json!({"name": v.name, "keys": v.keys, "doc": v.doc}))
                .collect();
            outln!("{}", json!({"ok": true, "voices": list}));
        } else {
            for v in psanim::voice::VOICES {
                outln!(
                    "{:<7} {:<34} {}",
                    v.name,
                    v.keys
                        .iter()
                        .map(|k| format!("/{k}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                    v.doc
                );
            }
        }
        return Ok(());
    };
    let rate = rate.unwrap_or(mix::RATE);
    let samples = psanim::voice::render_json(&name, opts.as_deref().unwrap_or(""), rate)
        .map_err(|e| usage(format!("voice {name}: {e}")))?;
    let out = output.unwrap_or_else(|| PathBuf::from(format!("{name}.wav")));
    write_file(&out, &mix::wav_f32(&samples, 1, rate))?;
    let seconds = samples.len() as f64 / f64::from(rate);
    let peak = samples.iter().fold(0f32, |m, v| m.max(v.abs()));
    if json_out {
        outln!(
            "{}",
            json!({"ok": true, "output": out, "voice": name, "rate": rate,
                   "samples": samples.len(), "seconds": seconds, "peak": peak})
        );
    } else if !quiet {
        eprintln!(
            "wrote {} ({name}, {seconds:.3} s at {rate} Hz, peak {peak:.3})",
            out.display()
        );
    }
    Ok(())
}

/// `render --contact-sheet`: the sheet `psanim sheet` would make of the
/// same frames, rendered on a thread beside the video from a movie of its
/// own at thumbnail size (a frame's pixels depend on the size it is drawn
/// at, so the video's frames, scaled down, would not be the same sheet).
struct SheetJob {
    handle: Option<std::thread::JoinHandle<Result<(SheetPng, f64), Fail>>>,
    /// Raised when the job is dropped unfinished (the video failed), so the
    /// sheet's render stops too.
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    output: PathBuf,
    frames: Vec<u64>,
}

impl SheetJob {
    #[allow(clippy::too_many_arguments)]
    fn start(
        c: &Common,
        path: &Path,
        source: &str,
        opts: &Options,
        file: &str,
        meta: &Meta,
        thumb: u32,
        cols: usize,
        count: usize,
    ) -> Result<SheetJob, Fail> {
        // The frames `psanim sheet --count N` picks over the same range.
        let (first, end) = range(c, meta)?;
        let frames: Vec<u64> = sheet::spread(end - first, count)
            .into_iter()
            .map(|k| k + first)
            .collect();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        // The video's options at the sheet's size: `--scale`, `--width` and
        // `--height` size the video, so the sheet is what `psanim sheet`
        // makes without them.
        let mut opts = opts.clone();
        opts.scale = Scale::Width(thumb);
        opts.interrupt = Some(stop.clone());
        let (source, name, threads, picks) =
            (source.to_string(), name_of(path), c.threads, frames.clone());
        // A deep PostScript recursion overflows the stack, which no guard
        // catches: the sheet gets the main thread's 8 MiB, as `psanim sheet`
        // has, not a spawned thread's default.
        let spawned = std::thread::Builder::new()
            .name("psanim-sheet".into())
            .stack_size(8 << 20)
            .spawn(move || {
                let started = Instant::now();
                let mut first = Movie::load(&source, &opts)?;
                // What the program prints, the video's render reports already.
                let _ = first.take_printed();
                let mut printed = psanim::Printed::default();
                let made = contact_sheet(
                    first,
                    &source,
                    &opts,
                    &picks,
                    threads,
                    cols,
                    thumb,
                    &name,
                    None,
                    &mut printed,
                )?;
                Ok((made, started.elapsed().as_secs_f64()))
            });
        let handle = spawned
            .map_err(|e| Fail::Output(format!("cannot start the contact sheet's thread: {e}")))?;
        Ok(SheetJob {
            handle: Some(handle),
            stop,
            output: PathBuf::from(file),
            frames,
        })
    }

    /// Wait for the sheet, write it, and say what was written.
    fn finish(mut self) -> Result<serde_json::Value, Fail> {
        let handle = self.handle.take().expect("a sheet job is finished once");
        // The sheet renders under its own stop flag: pass Ctrl-C on to it.
        while !handle.is_finished() {
            if interrupt::caught() {
                self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let (made, seconds) = match handle.join() {
            Ok(result) => result?,
            Err(panic) => std::panic::resume_unwind(panic),
        };
        write_file(&self.output, &made.png)?;
        Ok(
            json!({"output": self.output, "frames": self.frames, "width": made.width,
                  "height": made.height, "seconds": seconds}),
        )
    }
}

impl Drop for SheetJob {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// What the program printed while a render ran (`==`, `print`), on stderr as
/// `frame` shows it; the text says so itself when it was cut at 64 KB. In
/// `--json` it is in the result instead.
fn report_printed(printed: &psanim::Printed, json: bool) {
    if json || printed.text.is_empty() {
        return;
    }
    eprint!("{}", printed.text);
    if !printed.text.ends_with('\n') {
        eprintln!();
    }
}

/// One sampled moment of `check`.
struct Sample {
    index: u64,
    time: f64,
    millis: f64,
    stats: raster::Stats,
    /// Difference from the next frame: how much moves here.
    motion: f64,
}

/// A frame with less than this fraction of its pixels away from its most
/// common colour shows nothing.
const BLANK_COVERAGE: f64 = 0.002;
/// The most storyboard beat starts `check` looks around, and the most ends
/// of the transitions between them.
const MAX_BEATS: usize = 64;
/// How long looking around the beat starts and the transitions' ends may
/// take together, in milliseconds.
const BEAT_BUDGET_MS: f64 = 2000.0;

/// What `check` renders, in the order of the frames: a sampled frame, the
/// frames around a storyboard beat start, around the end of a transition
/// between two beats, or around a reel's clip start (by index into their
/// lists).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Job {
    Sample,
    Beat(usize),
    End(usize),
    Join(usize),
}

/// What a transition leads into, and when: a storyboard's beat, a clip of a
/// reel (its name, or its place in the reel), or a beat of a placed
/// component's own storyboard (and the component).
enum Leads {
    Beat(String),
    Clip(String),
    Part(String, String),
}

/// The end of a transition, in a storyboard or in a reel, where what it leads
/// into draws alone for the first time: its frame, its time, what that is,
/// how long after its start that comes, and the frames around it (index,
/// time, blank).
struct End {
    frame: u64,
    time: f64,
    into: Leads,
    after: f64,
    frames: Vec<(u64, f64, bool)>,
}

/// The warning for an end with `blank` frames around it, `blank[0]` the
/// first and its time.
fn end_warning(e: &End, blank: &[(u64, f64)], hint: &str) -> String {
    let list: Vec<u64> = blank.iter().map(|b| b.0).collect();
    let t0 = blank[0].1;
    let (into, name, body, own) = match &e.into {
        Leads::Beat(n) => (
            format!("storyboard beat /{n}"),
            format!("/{n}"),
            "its `inbeat` body",
            "the beat's",
        ),
        Leads::Part(n, part) => (
            format!("storyboard beat /{n} of component /{part}"),
            format!("/{n}"),
            "its `inbeat` body",
            "the beat's",
        ),
        Leads::Clip(n) => (
            format!("a reel's clip {n}"),
            if n.starts_with('/') {
                n.clone()
            } else {
                format!("clip {n}")
            },
            "its procedure",
            "the clip's",
        ),
    };
    format!(
        "blank frame{} {list:?} (t={t0:.2}s) where the transition into {into} ends, at {}s: the frames either side draw, this draws nothing. From there {name} draws alone: check that {body} has no gap at {} s of {own} own clock, which starts where the transition does (a `during` that stops there, or an `after` that starts a frame late), or declare an intended dip with `/Cuts [{t0:.2}]` ({hint})",
        if list.len() == 1 { "" } else { "s" },
        seconds(e.time),
        seconds(e.after),
    )
}

/// A reel's clip start `check` looks around: its first frame, the time it
/// starts, and the frames around it (index, time, blank).
struct Join {
    frame: u64,
    time: f64,
    frames: Vec<(u64, f64, bool)>,
}

/// What is wrong with a movie that redefines words of psanim's.
fn shadowed_warning(meta: &Meta) -> String {
    format!(
        "the program redefines psanim's own word{} {}: its code now gets its definition, not the engine's. Rename (for example /{}-x)",
        if meta.shadowed.len() == 1 { "" } else { "s" },
        meta.shadowed
            .iter()
            .map(|w| format!("`{w}`"))
            .collect::<Vec<_>>()
            .join(", "),
        meta.shadowed[0]
    )
}

fn cmd_check(rest: &[String]) -> Result<(), Fail> {
    let c = parse(
        rest,
        &[
            "count",
            "from",
            "to",
            "all",
            "sweep",
            "sounds",
            "sync",
            "sync-frames",
            "audio",
            "audio-offset",
        ],
    )?;
    let sync_frames: Option<u64> = c.extra_num("sync-frames").map_err(usage)?;
    if sync_frames.is_some() && !c.has("sync") {
        return Err(usage("--sync-frames needs --sync NAME"));
    }
    let (path, source) = c.source().map_err(usage)?;
    // The sound map a render would get, so its names are not reported.
    let sound_map = sound_map(&c)?;
    let offset = analyze::offset(&c).map_err(analysis_failure)?;
    // Small frames: a check is about whether the movie works, not how it looks.
    let opts = movie_options(&c, Scale::Width(320))?;
    let load_started = Instant::now();
    let mut movie = Movie::load(&source, &opts)?;
    let load_ms = load_started.elapsed().as_secs_f64() * 1e3;
    // A `cachedlayer` whose key does not name its whole picture is found
    // here: its procedure is drawn again on every use and compared.
    movie.set_layer_cache_verify(true);
    // The text each frame draws, for the text checks: off-canvas, too
    // small, a character with no glyph.
    movie.set_text_check(true);
    // Keys where a `keyframes` track stops dead (#227).
    movie.set_key_check(true);
    // Options a library word passes over (#840).
    movie.set_option_check(true);
    let meta = movie.meta().clone();
    let (first, end) = range(&c, &meta)?;
    // The events to compare the picture with: a name nothing has stops the
    // check before it renders anything.
    let sync_track = match c.extra.get("sync") {
        Some(name) => Some(
            events::find(name, &opts.signals, &meta).map_err(|e| usage(format!("--sync: {e}")))?,
        ),
        None => None,
    };
    let count = if c.has("all") {
        (end - first) as usize
    } else {
        c.extra_num("count").map_err(usage)?.unwrap_or(16)
    };
    let picks: Vec<u64> = sheet::spread(end - first, count)
        .into_iter()
        .map(|k| k + first)
        .collect();
    let matte = matte(&meta);
    let (w, h) = (meta.pixel_width as usize, meta.pixel_height as usize);
    let mut samples: Vec<Sample> = Vec::new();
    let mut last_sample: Option<Vec<u8>> = None;
    let mut steps = false;
    let mut drawn_text: Vec<text::Drawn> = Vec::new();
    let mut flat = Vec::new();
    let mut next = Vec::new();
    // A pure movie's strings after setup, to compare with after its frames.
    let strings_before = movie.string_snapshot()?;
    // Each sampled frame is rendered with the frames around it: its motion
    // is the change to the next, and the pairs either side say whether that
    // change is a pop. (A movie whose frames depend on the ones before pays
    // for every frame since the last sample: render_ms divides that out, so
    // the figure is the cost of one frame.)
    let last = end - 1;
    // The frames looked at around a beat or clip start `f`: two either side,
    // cut to the range. A start on the range's first frame has no boundary
    // in it; one after that is looked at, since a blank frame with a
    // drawing frame on both sides can still be in the range.
    let looked_around = |f: u64| f > first && f < end;
    let window_from = |f: u64| f.saturating_sub(2).max(first);
    let mut scan = scan::Scanner::new(&movie, matte, last);
    // The frames around each storyboard beat start, where one beat ends and
    // the next begins: a frame that neither draws is found there without
    // `--all` (which looks at every frame anyway). The first beat starts
    // the film, so it has no boundary. A start near either end of the range
    // is looked at in the frames of the range around it.
    let beat_starts: Vec<(u64, &psanim::Beat)> = if c.has("all") {
        Vec::new()
    } else {
        meta.beats
            .iter()
            .filter_map(|b| {
                let f = (b.start * meta.fps - 1e-6).ceil().max(0.0) as u64;
                looked_around(f).then_some((f, b))
            })
            .take(MAX_BEATS)
            .collect()
    };
    // Where a transition into a beat ends, the beat draws alone for the
    // first time: a body timed from there can miss that frame, and no beat
    // starts near it (#756). One on a beat start's frame is looked at there.
    // The ends of a reel's transitions join the list as they are found.
    let mut ends: Vec<End> = if c.has("all") {
        Vec::new()
    } else {
        // A transition as long as the beat before it starts where that beat
        // does (to a rounding): the one that ends first is the earlier.
        let start = |b: &psanim::Beat| (b.start * 1e6).round();
        let mut beats: Vec<&psanim::Beat> = meta.beats.iter().collect();
        beats.sort_by(|a, b| start(a).total_cmp(&start(b)).then(a.end.total_cmp(&b.end)));
        beats
            .windows(2)
            .filter(|pair| pair[1].transition_in)
            .map(|pair| End {
                frame: (pair[0].end * meta.fps - 1e-6).ceil().max(0.0) as u64,
                time: pair[0].end,
                into: Leads::Beat(pair[1].name.clone()),
                after: pair[0].end - pair[1].start,
                frames: Vec::new(),
            })
            .filter(|e| looked_around(e.frame) && !beat_starts.iter().any(|(f, _)| *f == e.frame))
            .take(MAX_BEATS)
            .collect()
    };
    // Samples, beat windows and reel windows in the order of their frames:
    // a movie whose frames depend on the ones before cannot go back.
    // Each job is keyed by the first frame its window renders, so a
    // later job never asks for a frame an earlier one has gone past.
    let sample_from = |p: u64| {
        if meta.mode == psanim::Mode::Pure && !c.has("all") {
            p
        } else {
            p.saturating_sub(2).max(first)
        }
    };
    let mut jobs: BinaryHeap<Reverse<(u64, Job, u64)>> = picks
        .iter()
        .map(|&p| Reverse((sample_from(p), Job::Sample, p)))
        .collect();
    jobs.extend(
        beat_starts
            .iter()
            .enumerate()
            .map(|(i, (f, _))| Reverse((window_from(*f), Job::Beat(i), window_from(*f)))),
    );
    jobs.extend(ends.iter().enumerate().map(|(i, e)| {
        let from = window_from(e.frame);
        Reverse((from, Job::End(i), from))
    }));
    // `--sweep N`: exactly N stretches, with no time limit, so a scan the
    // report names can be repeated on any machine. The looks around the beat
    // starts and the reels' clip starts then have no time limit either.
    let fixed: Option<u64> = c.extra_num("sweep").map_err(usage)?;
    let mut beat_frames: Vec<Vec<(u64, f64, bool)>> = vec![Vec::new(); beat_starts.len()];
    let mut beat_ms = 0.0;
    let mut beats_skipped = 0;
    let mut beats_looked = 0;
    let mut ends_looked = 0;
    // The frames looked at so far (time, blank): a reel's end found late,
    // near a frame already drawn, does not draw it again.
    let mut seen: BTreeMap<u64, (f64, bool)> = BTreeMap::new();
    // `see` adds those of a window, and says how many were new.
    let see = |seen: &mut BTreeMap<u64, (f64, bool)>, scan: &scan::Scanner, lo: u64, hi: u64| {
        let before = seen.len();
        for k in lo..=hi {
            if let (false, Some(f)) = (seen.contains_key(&k), scan.get(k)) {
                let blank = raster::stats(&f.flat, w, h).coverage < BLANK_COVERAGE;
                seen.insert(k, (f.time, blank));
            }
        }
        seen.len() - before
    };
    // The new frames the looks timed by `beat_ms` drew.
    let mut look_frames = 0;
    // Of a reel's ends and of a component's: how many were found so far,
    // how many had passed, and how many were over the most looked at.
    let mut ends_seen = [0; 2];
    let mut ends_passed = [0; 2];
    let mut ends_over = [0; 2];
    // Where a reel starts a clip, found as the frames that draw it are
    // rendered (`Movie::reel_joins`): the frame, the time it starts, and the
    // frames around it. A clip start on a beat start's frame is looked at
    // there; a clip start near one has frames of its own the beat's look
    // does not reach, and a blank frame both looks find is reported once.
    if !c.has("all") {
        movie.set_join_check(true);
    }
    let mut joins: Vec<Join> = Vec::new();
    let mut joins_seen = 0;
    let mut joins_skipped = 0;
    let mut joins_passed = 0;
    let mut joins_over = 0;
    let mut join_ms = 0.0;
    let mut at = 0;
    // The sounds the run's ticks made (`sound`), by name: those of ticks run
    // only to catch up (to reach the first frame checked) are not counted.
    let mut sounds: BTreeMap<String, u64> = BTreeMap::new();
    let mut sounds_dropped = 0;
    let mut count_sounds = |movie: &mut Movie| {
        let taken = movie.take_sounds();
        sounds_dropped += taken.dropped;
        for s in taken.list.into_iter().filter(|s| !s.catchup) {
            *sounds.entry(s.name).or_insert(0) += 1;
        }
    };
    while let Some(Reverse((key, job, index))) = jobs.pop() {
        match job {
            Job::Beat(i) => {
                // Bounded like the sweep: frames this slow look at fewer beats.
                if fixed.is_none() && beat_ms > BEAT_BUDGET_MS {
                    beats_skipped += 1;
                    continue;
                }
                at = at.max(key);
                let started = Instant::now();
                let f = beat_starts[i].0;
                scan.window(&mut movie, key, f + 2, None)?;
                look_frames += see(&mut seen, &scan, key, f + 2);
                for k in key..=f + 2 {
                    if let (Some(_), Some(&(t, blank))) = (scan.get(k), seen.get(&k)) {
                        beat_frames[i].push((k, t, blank));
                    }
                }
                beat_ms += started.elapsed().as_secs_f64() * 1e3;
                beats_looked += 1;
            }
            Job::End(i) => {
                // The beat starts still to come go first: a transition's end
                // takes only what they leave, at what five frames of a look
                // cost so far, or of the samples before the first look.
                let look = if look_frames > 0 {
                    5.0 * beat_ms / look_frames as f64
                } else {
                    let slowest = samples.iter().map(|s| s.millis).max_by(f64::total_cmp);
                    5.0 * slowest.unwrap_or(BEAT_BUDGET_MS)
                };
                let to_come = beat_starts.len() - beats_looked as usize - beats_skipped;
                let need = look * (to_come + 1) as f64;
                // With no start to come, it is bounded as a start is.
                let by_then = if to_come > 0 { beat_ms + need } else { beat_ms };
                let f = ends[i].frame;
                let window = key..=(f + 2).min(last);
                let drawn = window.clone().all(|k| seen.contains_key(&k));
                if !drawn && fixed.is_none() && by_then > BEAT_BUDGET_MS {
                    continue;
                }
                at = at.max(key);
                let started = Instant::now();
                // The runs of frames not drawn before, with those still kept.
                let wanted: Vec<u64> = window
                    .clone()
                    .filter(|k| !seen.contains_key(k) || scan.get(*k).is_some())
                    .collect();
                for run in wanted.chunk_by(|a, b| a + 1 == *b) {
                    scan.window(&mut movie, run[0], run[run.len() - 1], None)?;
                }
                look_frames += see(&mut seen, &scan, key, f + 2);
                ends[i].frames = window
                    .filter_map(|k| seen.get(&k).map(|&(t, blank)| (k, t, blank)))
                    .collect();
                beat_ms += started.elapsed().as_secs_f64() * 1e3;
                ends_looked += 1;
            }
            Job::Join(i) => {
                if fixed.is_none() && join_ms > BEAT_BUDGET_MS {
                    joins_skipped += 1;
                    continue;
                }
                at = at.max(key);
                let started = Instant::now();
                let f = joins[i].frame;
                scan.window(&mut movie, key, f + 2, None)?;
                see(&mut seen, &scan, key, f + 2);
                for k in key..=f + 2 {
                    if let (Some(_), Some(&(t, blank))) = (scan.get(k), seen.get(&k)) {
                        joins[i].frames.push((k, t, blank));
                    }
                }
                join_ms += started.elapsed().as_secs_f64() * 1e3;
            }
            Job::Sample => {
                at = at.max(key);
                // A pure movie's pops are looked for by the sweep below; its
                // samples need only the next frame. Another movie is looked
                // at around each sample, which costs little beside reaching it.
                if meta.mode == psanim::Mode::Pure && !c.has("all") {
                    scan.window(&mut movie, index, index + 1, None)?;
                } else {
                    scan.window(
                        &mut movie,
                        index.saturating_sub(2).max(first),
                        index + 3,
                        None,
                    )?;
                }
                if !c.has("all") {
                    see(&mut seen, &scan, index.saturating_sub(2), index + 3);
                }
                if let Some(f) = scan.get(index) {
                    // The text it drew, and whether the next frame drew it in
                    // the same place: text checks judge text that holds still.
                    let next = scan.get(index + 1).map(|n| n.text.clone());
                    drawn_text.push(text::Drawn {
                        index,
                        time: f.time,
                        shows: f
                            .text
                            .iter()
                            .map(|t| text::shows(&f.flat, w, h, &meta, t))
                            .collect(),
                        reaches: f
                            .text
                            .iter()
                            .map(|t| text::reaches(&f.flat, w, h, &meta, t))
                            .collect(),
                        text: f.text.clone(),
                        next,
                    });
                    samples.push(Sample {
                        index,
                        time: f.time,
                        millis: f.millis,
                        stats: raster::stats(&f.flat, w, h),
                        motion: scan.motion(index).unwrap_or(0.0),
                    });
                    // A picture that changes in steps (typing, a readout) can
                    // equal the next frame at every sample and still change
                    // between samples.
                    steps |= last_sample
                        .as_deref()
                        .is_some_and(|p| raster::difference(p, &f.flat) > 1e-5);
                    last_sample = Some(f.flat.clone());
                }
            }
        }
        count_sounds(&mut movie);
        // The reels these frames drew, and where they start their clips.
        let found = movie.reel_joins();
        for &t in found.iter().skip(joins_seen) {
            let f = (t * meta.fps - 1e-6).ceil().max(0.0) as u64;
            let new = looked_around(f)
                && !beat_starts.iter().any(|(b, _)| *b == f)
                && !joins.iter().any(|j| j.frame == f);
            if !new {
                continue;
            }
            if joins.len() >= MAX_BEATS {
                joins_over += 1;
                continue;
            }
            // A movie with history cannot go back to a clip start it has
            // passed before a frame drew the reel.
            if meta.mode != psanim::Mode::Pure && window_from(f) < at {
                joins_passed += 1;
                continue;
            }
            joins.push(Join {
                frame: f,
                time: t,
                frames: Vec::new(),
            });
            let from = window_from(f);
            jobs.push(Reverse((from, Job::Join(joins.len() - 1), from)));
        }
        joins_seen = found.len();
        // And where their transitions end, as a storyboard's do, and those
        // of the storyboards inside placed components.
        let (reels, parts) = (movie.reel_transitions(), movie.component_transitions());
        let counts = [reels.len(), parts.len()];
        let found = reels
            .into_iter()
            .skip(ends_seen[0])
            .map(|(t, length, clip)| (0, t, length, Leads::Clip(clip)))
            .chain(
                parts
                    .into_iter()
                    .skip(ends_seen[1])
                    .map(|(t, length, beat, part)| (1, t, length, Leads::Part(beat, part))),
            );
        for (of, t, length, into) in found {
            let f = (t * meta.fps - 1e-6).ceil().max(0.0) as u64;
            let new = looked_around(f)
                && !beat_starts.iter().any(|(b, _)| *b == f)
                && !ends.iter().any(|e| e.frame == f);
            if !new {
                continue;
            }
            if ends.len() >= MAX_BEATS {
                ends_over[of] += 1;
                continue;
            }
            let from = window_from(f);
            if meta.mode != psanim::Mode::Pure && from < at {
                ends_passed[of] += 1;
                continue;
            }
            jobs.push(Reverse((from, Job::End(ends.len()), from)));
            ends.push(End {
                frame: f,
                time: t,
                into,
                after: length,
                frames: Vec::new(),
            });
        }
        ends_seen = counts;
    }
    // Pops anywhere else: a pure movie renders in any order, so a fixed
    // set of stretches of consecutive frames spread over it is scanned
    // (every frame with --all). A movie that depends on its history is only
    // scanned around the samples.
    let sweep_started = Instant::now();
    let mut cut_short = false;
    let mut chunks = scan::MAX_CHUNKS;
    if let (Some(n), false) = (fixed, c.has("all")) {
        chunks = n;
        if meta.mode == psanim::Mode::Pure && n > 0 {
            scan.sweep(&mut movie, first, n, std::time::Duration::from_secs(86_400))?;
        }
    } else if !c.has("all") && meta.mode == psanim::Mode::Pure {
        // As many stretches as fit the time budget at what a frame costs
        // (the median of the sampled ones: the first is slow to warm up).
        let mut costs: Vec<f64> = samples.iter().map(|s| s.millis).collect();
        costs.sort_by(f64::total_cmp);
        chunks = scan::sweep_chunks(costs.get(costs.len() / 2).copied().unwrap_or(0.0));
        if chunks > 0 {
            cut_short = scan.sweep(&mut movie, first, chunks, scan::SWEEP_CEILING)?;
        }
    }
    let sweep_ms = sweep_started.elapsed().as_secs_f64() * 1e3;
    count_sounds(&mut movie);
    let possible = (end - first).saturating_sub(5) as usize;
    // Judgements an agent would otherwise have to look at pixels to make.
    let mut warnings: Vec<String> = Vec::new();
    // A run of blank frames at the very start or end is a fade from or to
    // the ground, which is how films open and close: a note. Blank frames
    // in the middle, or nothing but blank frames, are a warning.
    let is_blank = |s: &Sample| s.stats.coverage < BLANK_COVERAGE;
    // A cut the movie declares (`/Cuts [t ...]`): the pair whose later
    // frame is within a frame of it. A blank frame next to one is a dip
    // to the background on purpose.
    let slack = 1.0 / meta.fps + 1e-6;
    let declared = |frame: u64| {
        let t = meta.time_of(frame + 1);
        meta.cuts.iter().any(|c| (c - t).abs() <= slack)
    };
    let dip = |k: u64| declared(k.saturating_sub(1)) || declared(k);
    let mut intended_blanks = 0;
    let lead = samples.iter().take_while(|s| is_blank(s)).count();
    let trail = samples.iter().rev().take_while(|s| is_blank(s)).count();
    let mut notes: Vec<String> = Vec::new();
    if lead == samples.len() {
        warnings.push("every sampled frame is blank: the scene draws nothing visible (check colours against the background, and coordinates against the canvas size)".into());
    } else {
        let middle: Vec<u64> = samples[lead..samples.len() - trail]
            .iter()
            .filter(|s| is_blank(s))
            .map(|s| s.index)
            .collect();
        let before = middle.len();
        let middle: Vec<u64> = middle.into_iter().filter(|k| !dip(*k)).collect();
        intended_blanks += before - middle.len();
        if !middle.is_empty() {
            warnings.push(format!(
                "blank frames in the middle of the movie at {middle:?}: nothing is visible there"
            ));
        }
        let long = |n: usize| n > 1 && samples.len() >= 8 && n * 4 > samples.len();
        if long(lead) {
            warnings.push(format!("the first {lead} sampled frames are blank: the movie is slow to show anything (until about t={:.1}s)", samples[lead].time));
        } else if lead > 0 {
            notes.push("opens from the background".into());
        }
        if long(trail) {
            warnings.push(format!("the last {trail} sampled frames are blank: the movie ends early (after about t={:.1}s)", samples[samples.len() - trail - 1].time));
        } else if trail > 0 {
            notes.push("closes to the background".into());
        }
    }
    notes.extend(meta.preamble_warning());
    notes.extend(movie.seed_note());
    notes.extend(movie.param_notes());
    if !meta.shadowed.is_empty() {
        warnings.push(shadowed_warning(&meta));
    }
    let moving = samples.iter().filter(|s| s.motion > 1e-5).count()
        + scan.pair_motions().iter().filter(|m| **m > 1e-5).count();
    if samples.len() > 1 && moving == 0 && !steps {
        warnings.push("nothing moves: every sampled frame equals the one after it, they are all the same picture, and the scan for pops saw no change (does the scene read `now`?)".into());
    }
    let mut motions: Vec<f64> = samples
        .iter()
        .map(|s| s.motion)
        .filter(|m| *m > 0.0)
        .collect();
    motions.sort_by(f64::total_cmp);
    let median = motions.get(motions.len() / 2).copied().unwrap_or(0.0);
    let found = scan.findings();
    if cut_short {
        notes.push(format!("the scan for pops hit its {} s time limit with frames this slow, so which pairs it covered, and what it found, depend on the machine's speed", scan::SWEEP_CEILING.as_secs()));
    } else if chunks == 0 && fixed.is_none() {
        notes.push("frames are too slow for the default scan for pops (it takes about 3 s): only the sampled frames were looked at. `--all` scans every frame".into());
    } else if fixed.is_none()
        && !c.has("all")
        && meta.mode == psanim::Mode::Pure
        && chunks < scan::MAX_CHUNKS
    {
        notes.push(format!("the scan for pops covered {chunks} stretches of frames, as many as fit about 3 s on this machine; `--sweep {chunks}` repeats this scan anywhere, and `--all` scans every frame"));
    }
    // A cut the movie declares (`/Cuts [t ...]`) is not reported: the pair
    // whose later frame is within a frame of it. Nor is the start of a
    // storyboard beat with no transition into it, where the storyboard
    // cuts by design.
    let marked = |frame: u64| {
        let t = meta.time_of(frame + 1);
        declared(frame)
            || meta
                .beats
                .iter()
                .skip(1)
                .any(|b| !b.transition_in && (b.start - t).abs() <= slack)
    };
    // A blank frame or two where one beat ends and the next begins, or one
    // clip of a reel and the next, with pictures on both sides of it: the
    // spans do not meet.
    let reported = |k: u64| samples.iter().any(|s| s.index == k && is_blank(s));
    let gap = |frames: &[(u64, f64, bool)]| -> Vec<(u64, f64)> {
        frames
            .iter()
            .filter(|(k, _, b)| {
                *b && frames.iter().any(|(j, _, b)| j < k && !b)
                    && frames.iter().any(|(j, _, b)| j > k && !b)
            })
            // A sampled frame already reported as blank is not reported again.
            .filter(|(k, _, _)| !reported(*k))
            .map(|(k, t, _)| (*k, *t))
            .collect()
    };
    let sheet_hint = |list: &[(u64, f64)]| {
        let k0 = list[0].0;
        format!(
            "`psanim sheet --frame {},{},{}` to see it",
            k0.saturating_sub(1),
            k0,
            list.last().map_or(k0, |b| b.0) + 1
        )
    };
    // Blank frames a beat start's look found, which the look around a
    // transition's end or a clip start near it does not report again.
    let mut beat_blanks: Vec<u64> = Vec::new();
    for (i, frames) in beat_frames.iter().enumerate() {
        let blank = gap(frames);
        beat_blanks.extend(blank.iter().map(|b| b.0));
        let Some(&(_, t0)) = blank.first() else {
            continue;
        };
        if blank.iter().any(|(k, _)| dip(*k)) {
            intended_blanks += 1;
            continue;
        }
        let (_, beat) = beat_starts[i];
        let list: Vec<u64> = blank.iter().map(|b| b.0).collect();
        warnings.push(format!(
            "blank frame{} {list:?} (t={t0:.2}s) where storyboard beat /{} starts at {:.2}s: the frames either side draw, this draws nothing. The beat before ends before /{} draws: check that the two `inbeat` bodies cover their whole spans (a body that waits for its first frame, or a `during` cut short, leaves a gap). Where one fades out and the next fades in, join them with a transition (`[0.5 /dissolve]` between the two beats in the storyboard, each then painting its own `ground`) or draw something across the cut. Declare an intended dip with `/Cuts [{t0:.2}]` ({})",
            if list.len() == 1 { "" } else { "s" },
            beat.name,
            beat.start,
            beat.name,
            sheet_hint(&blank)
        ));
    }
    // Those at a storyboard's transitions' ends, the clip starts', then those
    // at the ends of the transitions of a reel or a component's storyboard.
    let (story, reel): (Vec<&End>, Vec<&End>) =
        ends.iter().partition(|e| matches!(e.into, Leads::Beat(_)));
    let report_ends = |list: Vec<&End>, warnings: &mut Vec<String>, known: &mut Vec<u64>| {
        let mut dips = 0;
        for e in list {
            let mut blank = gap(&e.frames);
            blank.retain(|(k, _)| !known.contains(k));
            known.extend(blank.iter().map(|b| b.0));
            if blank.iter().any(|(k, _)| dip(*k)) {
                dips += 1;
            } else if !blank.is_empty() {
                warnings.push(end_warning(e, &blank, &sheet_hint(&blank)));
            }
        }
        dips
    };
    intended_blanks += report_ends(story, &mut warnings, &mut beat_blanks);
    for j in &joins {
        let mut blank = gap(&j.frames);
        blank.retain(|(k, _)| !beat_blanks.contains(k));
        beat_blanks.extend(blank.iter().map(|b| b.0));
        let Some(&(_, t0)) = blank.first() else {
            continue;
        };
        if blank.iter().any(|(k, _)| dip(*k)) {
            intended_blanks += 1;
            continue;
        }
        let list: Vec<u64> = blank.iter().map(|b| b.0).collect();
        warnings.push(format!(
            "blank frame{} {list:?} (t={t0:.2}s) where a reel's clip starts at {:.2}s: the frames either side draw, this draws nothing. A clip's procedure draws for its whole span: check that the clip ending there and the one starting draw from their first frame to their last (a body that waits for its first frame, or a `during` cut short, leaves a gap), or declare an intended dip with `/Cuts [{t0:.2}]` ({})",
            if list.len() == 1 { "" } else { "s" },
            j.time,
            sheet_hint(&blank)
        ));
    }
    intended_blanks += report_ends(reel, &mut warnings, &mut beat_blanks);
    let mut intended = 0;
    // Whole-frame cuts among the samples: the mean difference is enough for
    // a change that fills the frame.
    for s in &samples {
        if s.motion > 0.08 && s.motion > 8.0 * median.max(1e-4) {
            if s.index + 1 >= meta.frames || found.pops.iter().any(|p| p.frame == s.index) {
                continue; // the loop's join is judged below; a pop is reported once
            }
            if scan.amid_motion(s.index, s.motion) {
                continue;
            }
            if marked(s.index) {
                intended += 1;
                continue;
            }
            warnings.push(format!("abrupt change after frame {} (t={:.2}s): difference {:.3} against a typical {median:.4}. A hard cut is fine if intended; otherwise something pops", s.index, s.time, s.motion));
        }
    }
    // Local pops, found tile by tile. A place that changes in steps again
    // and again is a readout or typing, and changes this frequent anywhere
    // are a style (sparkle, particles): notes, not a warning each.
    let covered = found.covered;
    for (area, frames) in &found.repeated {
        notes.push(format!(
            "the area x {:.0}..{:.0}, y {:.0}..{:.0} changes in steps, {} times in the scanned frames (after frames {:?}{}): taken as a readout or typing, not a pop",
            area[0], area[2], area[1], area[3], frames.len(),
            &frames[..frames.len().min(5)],
            if frames.len() > 5 { "..." } else { "" }
        ));
    }
    // Tile pops at a declared cut are intended; the rest are judged below.
    let (found_pops, at_cuts): (Vec<_>, Vec<_>) = found.pops.iter().partition(|p| !marked(p.frame));
    intended += at_cuts.len();
    let found_pops: Vec<&scan::Pop> = if meta.mode == psanim::Mode::Persistent {
        // Marks appearing are what a painting does: small ones are not
        // reported one by one.
        let (marks, rest): (Vec<_>, Vec<_>) = found_pops.into_iter().partition(|p| p.tiles <= 8);
        if !marks.is_empty() {
            notes.push(format!(
                "{} local change{} in the scanned frames (marks appearing on the canvas, after frames {:?}): expected in a persistent movie, not reported one by one",
                marks.len(),
                if marks.len() == 1 { "" } else { "s" },
                marks.iter().map(|p| p.frame).take(6).collect::<Vec<_>>()
            ));
        }
        rest
    } else {
        found_pops
    };
    if found_pops.len() > 3
        && found_pops.len() * 20 > covered
        && meta.mode != psanim::Mode::Persistent
    {
        let at: Vec<u64> = found_pops.iter().map(|p| p.frame).take(6).collect();
        notes.push(format!(
            "{} of {covered} scanned frame pairs have a small element appearing or vanishing (after frames {at:?}...): taken as an effect, not reported one by one",
            found_pops.len()
        ));
    } else {
        // A change over half the frame is a cut: always a warning. A local
        // one (something appears, vanishes or jumps) is a note, because
        // films change things on purpose; `--all` makes it a warning.
        let (cuts, local): (Vec<_>, Vec<_>) = found_pops
            .into_iter()
            .partition(|p| p.tiles * 2 > p.total_tiles);
        let strict = c.has("all");
        let mut report = |p: &scan::Pop, is_warning: bool| {
            let text = format!(
                "abrupt change after frame {} (t={:.2}s): {} of {} tiles near x {:.0}..{:.0}, y {:.0}..{:.0} (canvas units) change by {:.3} between this frame and the next, against {:.3} in the pairs either side. Something appears, vanishes or jumps there. {} (`psanim sheet --frame {},{}` to see it)",
                p.frame,
                meta.time_of(p.frame),
                p.tiles,
                p.total_tiles,
                p.area[0],
                p.area[2],
                p.area[1],
                p.area[3],
                p.change,
                p.around,
                if is_warning {
                    "A hard cut is fine if intended (declare it with `/Cuts [t]`); otherwise something pops"
                } else {
                    "Fine if intended (`/Cuts [t]` declares it); `check --all` reports these as warnings"
                },
                p.frame,
                p.frame + 1
            );
            if is_warning {
                warnings.push(text);
            } else {
                notes.push(text);
            }
        };
        for p in &cuts {
            report(p, true);
        }
        for p in local.iter().take(5) {
            report(p, strict);
        }
        if local.len() > 5 {
            let text = format!(
                "and {} more abrupt changes, after frames {:?}",
                local.len() - 5,
                local
                    .iter()
                    .skip(5)
                    .take(10)
                    .map(|p| p.frame)
                    .collect::<Vec<_>>()
            );
            if strict {
                warnings.push(text);
            } else {
                notes.push(text);
            }
        }
    }
    if intended > 0 {
        notes.push(format!(
            "{intended} abrupt change{} at the declared /Cuts{} not reported",
            if intended == 1 { "" } else { "s" },
            if meta.beats.len() > 1 {
                " or where a storyboard beat starts with no transition"
            } else {
                ""
            }
        ));
    }
    if intended_blanks > 0 {
        notes.push(format!(
            "{intended_blanks} blank frame{} at the declared /Cuts not reported",
            if intended_blanks == 1 { "" } else { "s" }
        ));
    }
    let beats_over = meta.beats.len().saturating_sub(1).saturating_sub(MAX_BEATS);
    if beats_over > 0 && !c.has("all") {
        notes.push(format!(
            "the storyboard has more than {MAX_BEATS} beats: the frames around the last {beats_over} beat starts, and the ends of the transitions into them, were not looked at; `--all` checks every frame"
        ));
    }
    if beats_skipped > 0 {
        notes.push(format!(
            "frames this slow left the frames around {beats_skipped} of {} storyboard beat starts unchecked (the look takes about {:.0} s); `--all` checks every frame",
            beat_starts.len(),
            BEAT_BUDGET_MS / 1e3
        ));
    }
    let ends_skipped = ends.len() - ends_looked as usize;
    let ends_found =
        ends.len() + ends_passed.iter().sum::<usize>() + ends_over.iter().sum::<usize>();
    if ends_skipped > 0 {
        notes.push(format!(
            "frames this slow left the frames around {ends_skipped} of {} transition ends unchecked (they take what the beat starts leave of about {:.0} s); `--all` checks every frame",
            ends.len(),
            BEAT_BUDGET_MS / 1e3
        ));
    }
    for (of, whose, one, many) in [
        (0, "reels", "its reel", "their reels"),
        (1, "components", "its component", "their components"),
    ] {
        if ends_over[of] > 0 {
            notes.push(format!(
                "there are more than {MAX_BEATS} transitions: the frames around the ends of {} more in the {whose} were not looked at; `--all` checks every frame",
                ends_over[of]
            ));
        }
        if ends_passed[of] > 0 {
            notes.push(format!(
                "{} of the {whose}' transitions ended before the first sampled frame that drew {}, and a movie with history cannot go back: not looked at; `--all` checks every frame",
                ends_passed[of],
                if ends_passed[of] == 1 { one } else { many }
            ));
        }
    }
    if joins_over > 0 {
        notes.push(format!(
            "the reels start more than {MAX_BEATS} clips: the frames around {joins_over} more clip starts were not looked at; `--all` checks every frame"
        ));
    }
    if joins_skipped > 0 {
        notes.push(format!(
            "frames this slow left the frames around {joins_skipped} of {} reel clip starts unchecked (the look takes about {:.0} s); `--all` checks every frame",
            joins.len(),
            BEAT_BUDGET_MS / 1e3
        ));
    }
    if joins_passed > 0 {
        notes.push(format!(
            "{joins_passed} reel clip start{} came before the first sampled frame that drew {}, and a movie with history cannot go back: not looked at; `--all` checks every frame",
            if joins_passed == 1 { "" } else { "s" },
            if joins_passed == 1 { "its reel" } else { "their reels" }
        ));
    }
    // The names of the step's sounds and the cues that neither the map
    // (`--sounds`) nor a built-in voice makes.
    let unknown: Vec<String> = sounds
        .keys()
        .chain(meta.cues.iter().map(|c| &c.name))
        .filter(|n| psanim::voice::info(n).is_none() && !sound_map.entries.contains_key(*n))
        .map(|n| format!("/{n}"))
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if !unknown.is_empty() {
        warnings.push(format!(
            "the movie sounds {}, which no built-in voice is{}, so `render` stops there unless its --sounds map names {}: the voices are {}",
            unknown.join(" "),
            if sound_map.entries.is_empty() {
                ""
            } else {
                " and the --sounds map does not name"
            },
            if unknown.len() == 1 { "it" } else { "them" },
            psanim::voice::names()
                .map(|n| format!("/{n}"))
                .collect::<Vec<_>>()
                .join(" ")
        ));
    }
    let late: Vec<String> = meta
        .cues
        .iter()
        .filter(|c| c.t >= meta.duration)
        .map(|c| format!("/{} at {} s", c.name, seconds(c.t)))
        .collect();
    if !late.is_empty() {
        warnings.push(format!(
            "{} at or after the end ({} s), so never heard: {}",
            if late.len() == 1 {
                "a cue is"
            } else {
                "cues are"
            },
            seconds(meta.duration),
            late.join(", ")
        ));
    }
    if sounds_dropped > 0 {
        notes.push(format!(
            "{sounds_dropped} sounds were dropped uncounted: more than {} between two looks, so the counts are low",
            psanim::sound::MAX_SOUNDS
        ));
    }
    // A loop's join, measured directly whatever was sampled: the step from
    // the last frame to the first against the steps on either side of it.
    let mut seam = None;
    if meta.looping && meta.frames >= 4 {
        let mut step = |a: u64, b: u64| -> Result<f64, Fail> {
            let fa = movie.render_frame(a)?;
            raster::flatten_onto(fa.premultiplied, matte, &mut flat);
            let fb = movie.render_frame(b)?;
            raster::flatten_onto(fb.premultiplied, matte, &mut next);
            Ok(raster::difference(&flat, &next))
        };
        let last = meta.frames - 1;
        let join = step(last, 0)?;
        let before = step(last - 1, last)?;
        let after = step(0, 1)?;
        let typical = (before + after) / 2.0;
        seam = Some((join, typical));
        // A step like the join's elsewhere in the film (a beat, a cut)
        // shows that this size of change is part of it, not a seam: the
        // join is judged against the 95th percentile of the steps measured.
        let mut steps = scan.pair_motions();
        steps.sort_by(f64::total_cmp);
        let ordinary = (steps.len() >= 20).then(|| steps[steps.len() * 95 / 100]);
        let excused = ordinary.is_some_and(|o| join <= o * 1.25 + 2e-4);
        if join > typical * 1.25 + 2e-4 && excused {
            notes.push(format!(
                "the step from the last frame to the first ({join:.4}) is larger than the steps beside it ({typical:.4}) but no larger than the biggest steps elsewhere in the movie ({:.4} or less in 95% of {} pairs), as at a beat or a change of scene: not taken as a seam",
                ordinary.unwrap_or(0.0), steps.len()
            ));
        } else if join > typical * 1.25 + 2e-4 {
            let how = if typical < 1e-5 {
                "while the frames beside it do not change at all".to_string()
            } else {
                format!("{:.1}x the steps beside it ({typical:.4})", join / typical)
            };
            warnings.push(format!(
                "the loop does not close cleanly: the step from the last frame to the first is {join:.4}, {how}. Something does not return to where it started: check that every angle is a whole number of turns over the loop (`k turns`), allowing for each part's symmetry. `psanim sheet --seam 6` shows the join"
            ));
        }
    }
    // The seam's frames run the film again from the start: not counted.
    let _ = movie.take_sounds();
    // A scene that writes into a string made in setup: `restore` does not
    // roll string contents back, so the write outlives the frame.
    if let Some(before) = &strings_before
        && let Some(after) = movie.string_snapshot()?
    {
        let changed = after.changed_since(before);
        if let Some(first_path) = changed.first() {
            let name = first_path
                .split(['/', '[', '{'])
                .next()
                .unwrap_or(first_path.as_str());
            let list = changed
                .iter()
                .take(5)
                .map(|p| format!("`{p}`"))
                .collect::<Vec<_>>()
                .join(", ");
            let more = if changed.len() > 5 { ", and more" } else { "" };
            // `name{3}` is a literal string in a procedure's body: one string
            // shared by every call, not something a name can be copied over.
            let literal = if changed.iter().any(|p| p.contains('{')) {
                " A string written in a procedure's body (`name{n}` above), like `(abcd) dup 0 65 put`, is one string for every call: make a fresh one inside the procedure (`4 string`), or copy the literal with `dup length string copy` first."
            } else {
                ""
            };
            warnings.push(format!(
                "a frame wrote into {} made in setup: {list}{more}. PostScript's `restore` does not roll back the contents of a string, so the change stays for every later frame: a frame is no longer a function of its time, and a parallel render differs from a serial one. Copy the string inside the scene before writing to it (`/{name} {name} dup length string copy def`), or build it there.{literal}",
                if changed.len() == 1 { "a string" } else { "strings" }
            ));
        }
    }
    let slowest = samples.iter().max_by(|a, b| a.millis.total_cmp(&b.millis));
    let mean_ms = samples.iter().map(|s| s.millis).sum::<f64>() / samples.len().max(1) as f64;
    // Text that did not draw as written: a character no font has, UTF-8 in
    // a font that reads bytes. Said once each, whichever frames drew it.
    // Each names its font (`shown in /Font,`): say where a sampled frame
    // first drew text in it, so a scene's text has a frame and a time.
    warnings.extend(movie.text_warnings().into_iter().map(|w| {
        let first = drawn_text.iter().find(|d| {
            d.text.iter().any(|t| {
                // Misread UTF-8: its lead bytes draw as non-ASCII glyphs.
                w.contains(&format!(" shown in /{}, ", t.font))
                    && t.text.chars().any(|c| !c.is_ascii() && c != '\u{FFFD}')
            })
        });
        match first {
            Some(d) => format!(
                "{w} (first drawn in a sampled frame at frame {}, t={:.2}s)",
                d.index, d.time
            ),
            None => w,
        }
    }));
    // Text the sampled frames drew: a character with no glyph, a string
    // cut off at an edge, type too small to read.
    warnings.extend(text::judge(&meta, &drawn_text, &movie.byte_text_fonts()));
    // Two texts that show through each other. A suspicious frame is drawn
    // again, for half a second at most and in what the scan for pops left of its
    // time (as long as that scan may take with `--all`; `--sweep N` has no
    // limit).
    let overlap_started = Instant::now();
    let overlap_until = if c.has("all") {
        overlap_started + scan::SWEEP_CEILING
    } else {
        (sweep_started + scan::SWEEP_CEILING).min(overlap_started + overlap::BUDGET)
    };
    let overlaps = overlap::look(
        &source,
        &opts,
        &scan.suspects,
        (first, last),
        matte,
        fixed.is_none().then_some(overlap_until),
    );
    notes.extend(overlaps.notes(&meta));
    let overlap_ms = overlap_started.elapsed().as_secs_f64() * 1e3;
    warnings.extend(movie.key_warnings());
    warnings.extend(movie.option_warnings(&source));
    notes.extend(movie.size_notes());
    warnings.extend(movie.setup_warnings());
    events::silent(&movie, &opts.signals, &mut warnings, &mut notes);
    let song = c.extra.get("audio");
    if let Some(seconds) = song.and_then(|f| analyze::seconds_of(Path::new(f))) {
        notes.extend(length::note(
            &source,
            &opts,
            &movie,
            (first, end),
            (offset, seconds),
        ));
    }
    let synced = match sync_track {
        Some(track) => {
            let all = c.has("all");
            let limit = (!all && fixed.is_none()).then_some(sync::BUDGET);
            let r = sync::look(
                &source,
                &opts,
                track,
                (first, end),
                matte,
                sync_frames,
                all,
                limit,
            )?;
            r.judge(&meta, &mut warnings, &mut notes);
            Some(r)
        }
        None => None,
    };
    let printed = movie.take_printed();
    if c.json {
        let mut report = json!({
                "ok": true, "file": path, "movie": meta.to_json(), "load_ms": load_ms,
                "mean_frame_ms": mean_ms,
                "slowest_frame": slowest.map(|s| json!({"frame": s.index, "ms": s.millis})),
                "loop_seam": seam.map(|(join, typical)| json!({"step": join, "typical_step": typical})),
                "pop_scan": {"pairs_judged": covered, "pairs_possible": possible, "stretches": if c.has("all") || meta.mode != psanim::Mode::Pure { serde_json::Value::Null } else { chunks.into() }, "sized_by": if c.has("all") { "all" } else if fixed.is_some() { "flag" } else { "time" }, "ms": (sweep_ms * 10.0).round() / 10.0},
                "beat_scan": {"beats": beat_starts.len(), "skipped": beats_skipped, "transition_ends": ends_found, "ends_skipped": ends_found - ends_looked as usize, "ms": (beat_ms * 10.0).round() / 10.0},
                "reel_scan": {"clip_starts": joins.len() + joins_passed + joins_over, "looked_at": joins.iter().filter(|j| !j.frames.is_empty()).count(), "ms": (join_ms * 10.0).round() / 10.0},
                "overlap_scan": {"pairs": overlaps.pairs, "looked_at": overlaps.looked_at, "ms": (overlap_ms * 10.0).round() / 10.0},
                "warnings": warnings, "notes": notes, "printed": printed.text,
                "sounds": sounds,
                "output_truncated": printed.truncated,
                "samples": samples.iter().map(|s| json!({
                    "frame": s.index, "time": s.time, "ms": (s.millis * 100.0).round() / 100.0,
                    "motion": (s.motion * 1e5).round() / 1e5, "stats": stats_json(&s.stats)})).collect::<Vec<_>>(),
        });
        if let Some(r) = &synced {
            report["sync"] = r.to_json();
        }
        outln!("{report}");
        return Ok(());
    }
    outln!(
        "{}: {}x{} units, {}s at {} fps = {} frames, {}",
        meta.title.as_deref().unwrap_or(&name_of(&path)),
        meta.width,
        meta.height,
        seconds(meta.duration),
        meta.fps,
        meta.frames,
        meta.mode.name()
    );
    outln!(
        "  loaded in {load_ms:.1} ms; {} frames sampled at {}x{}",
        samples.len(),
        meta.pixel_width,
        meta.pixel_height
    );
    outln!(
        "  frame    time    ms   luma  cover  motion   (motion: difference from the next frame)"
    );
    for s in &samples {
        outln!(
            "  {:5} {:6.2}s {:5.1}  {:5.3}  {:5.3}  {:6.4}",
            s.index,
            s.time,
            s.millis,
            s.stats.luma,
            s.stats.coverage,
            s.motion
        );
    }
    if let Some(s) = slowest {
        outln!(
            "  mean {mean_ms:.1} ms/frame; slowest frame {} at {:.1} ms (at preview size)",
            s.index,
            s.millis
        );
    }
    outln!(
        "  scanned {covered} of {possible} frame pairs for pops, tile by tile{}",
        if c.has("all") {
            String::new()
        } else if meta.mode != psanim::Mode::Pure {
            " (around the sampled frames only; `--all` scans every frame)".to_string()
        } else if covered < possible {
            format!(" ({sweep_ms:.0} ms; `--all` scans every frame)")
        } else {
            format!(" ({sweep_ms:.0} ms)")
        }
    );
    if !beat_starts.is_empty() || !ends.is_empty() {
        let count = |n: i32, what: &str| match n {
            0 => None,
            1 => Some(format!("1 {what}")),
            n => Some(format!("{n} {what}s")),
        };
        let looks: Vec<String> = [
            count(beats_looked, "storyboard beat start"),
            count(ends_looked, "transition end"),
        ]
        .into_iter()
        .flatten()
        .collect();
        if !looks.is_empty() {
            outln!(
                "  looked at the frames around {} ({beat_ms:.0} ms)",
                looks.join(" and ")
            );
        }
    }
    let looked = joins.iter().filter(|j| !j.frames.is_empty()).count();
    if looked > 0 {
        outln!(
            "  looked at the frames around {looked} reel clip start{} ({join_ms:.0} ms)",
            if looked == 1 { "" } else { "s" }
        );
    }
    if let Some(r) = &synced {
        for (i, line) in r.lines().iter().enumerate() {
            outln!("  {}{line}", if i == 0 { "" } else { "  " });
        }
    }
    if let Some((join, typical)) = seam {
        outln!("  loop join: step {join:.4} against {typical:.4} beside it");
    }
    for n in &notes {
        outln!("  note: {n}");
    }
    if !meta.cues.is_empty() {
        let mut by_name: BTreeMap<&str, u64> = BTreeMap::new();
        for c in &meta.cues {
            *by_name.entry(c.name.as_str()).or_insert(0) += 1;
        }
        outln!(
            "  cues: {}",
            by_name
                .iter()
                .map(|(name, n)| format!("/{name} {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if !sounds.is_empty() {
        outln!(
            "  sounds the ticks made: {}",
            sounds
                .iter()
                .map(|(name, n)| format!("/{name} {n}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    if !printed.text.is_empty() {
        outln!("  printed by the program:");
        let lines: Vec<&str> = printed.text.lines().collect();
        // The line saying the output was cut is the last one: keep it.
        let shown = lines.len() - usize::from(printed.truncated);
        for line in lines.iter().take(shown.min(40)) {
            outln!("    {line}");
        }
        if shown > 40 {
            outln!("    ... ({} more lines)", shown - 40);
        }
        if printed.truncated {
            outln!("    {}", lines[lines.len() - 1]);
        }
    }
    if warnings.is_empty() {
        outln!("  ok: no problems found");
    }
    for w in &warnings {
        outln!("  warning: {w}");
    }
    Ok(())
}

fn cmd_bench(rest: &[String]) -> Result<(), Fail> {
    let c = parse(rest, &["count", "from", "to"])?;
    let (path, source) = c.source().map_err(usage)?;
    let opts = c.options(Scale::Factor(1.0)).map_err(usage)?;
    let started = Instant::now();
    let mut movie = Movie::load(&source, &opts)?;
    let load_ms = started.elapsed().as_secs_f64() * 1e3;
    let meta = movie.meta().clone();
    let count: usize = c.extra_num("count").map_err(usage)?.unwrap_or(48);
    if count == 0 {
        return Err(usage("--count: bench needs at least 1 frame to time"));
    }
    let ranged = c.extra.contains_key("from") || c.extra.contains_key("to");
    let (first, end) = range(&c, &meta)?;
    let pure = meta.mode == psanim::Mode::Pure;
    // A pure movie is timed at frames spread over the range. One whose
    // frames depend on the ones before is timed over the range's first
    // frames in order, since reaching a later frame costs every frame
    // before it; reaching the range is done first and timed apart.
    let picks: Vec<u64> = if pure {
        sheet::spread(end - first, count)
            .into_iter()
            .map(|k| k + first)
            .collect()
    } else {
        (first..end.min(first + count as u64)).collect()
    };
    let catch_up_ms = if !pure && first > 0 {
        let t = Instant::now();
        movie.render_frame(first - 1)?;
        Some(t.elapsed().as_secs_f64() * 1e3)
    } else {
        None
    };
    let mut times = Vec::new();
    for &k in &picks {
        let t = Instant::now();
        movie.render_frame(k)?;
        times.push(t.elapsed().as_secs_f64() * 1e3);
    }
    drop(movie);
    let serial_total: f64 = times.iter().sum();
    let mut sorted = times.clone();
    sorted.sort_by(f64::total_cmp);
    let pct = |p: f64| sorted[((sorted.len() - 1) as f64 * p).round() as usize];
    let threads = effective_threads(&meta, c.threads, picks.len());
    let serial_fps = 1000.0 * times.len() as f64 / serial_total;
    // The pass on all threads loads the movie again and renders the picks;
    // a movie that is not pure would replay everything before the range
    // too, on one thread, so past frame 0 it is not run.
    let parallel_fps = if catch_up_ms.is_none() {
        let t = Instant::now();
        render_frames(&source, &opts, &picks, threads, |_| Ok(()))?;
        Some(picks.len() as f64 / t.elapsed().as_secs_f64())
    } else {
        None
    };
    let result = json!({
        "ok": true, "file": path, "width": meta.pixel_width, "height": meta.pixel_height,
        "mode": meta.mode.name(), "frames_timed": picks.len(), "load_ms": load_ms,
        "first_frame": picks.first(), "last_frame": picks.last(),
        "from": meta.time_of(first), "to": meta.time_of(end), "catch_up_ms": catch_up_ms,
        "frame_ms": {"mean": serial_total / times.len() as f64, "median": pct(0.5), "p95": pct(0.95), "max": pct(1.0)},
        "serial_fps": serial_fps,
        "threads": threads,
        "parallel_fps": parallel_fps,
        "speedup": parallel_fps.map(|p| p / serial_fps),
    });
    if c.json {
        outln!("{result}");
    } else {
        outln!(
            "{} at {}x{} ({}), {} frames timed{}",
            name_of(&path),
            meta.pixel_width,
            meta.pixel_height,
            meta.mode.name(),
            picks.len(),
            if let (true, Some(a), Some(b)) = (ranged, picks.first(), picks.last()) {
                format!(
                    " (frames {a} to {b}, {:.2}s to {:.2}s)",
                    meta.time_of(*a),
                    meta.time_of(*b)
                )
            } else {
                String::new()
            }
        );
        outln!("  load           {load_ms:8.1} ms");
        if let Some(ms) = catch_up_ms {
            outln!("  reach frame {first}  {ms:8.1} ms   (untimed below: every frame before it)");
        }
        outln!(
            "  frame median   {:8.2} ms   mean {:.2}   p95 {:.2}   max {:.2}",
            pct(0.5),
            serial_total / times.len() as f64,
            pct(0.95),
            pct(1.0)
        );
        // More than one thread means a pure movie, which always has the pass.
        if threads > 1 {
            outln!(
                "  {threads} thread{}      {:8.1} frames/s  ({:.1}x, load included)",
                if threads == 1 { " " } else { "s" },
                result["parallel_fps"].as_f64().unwrap_or(0.0),
                result["speedup"].as_f64().unwrap_or(0.0)
            );
        }
    }
    Ok(())
}

/// One catalog entry, loaded on its own to read what it declares.
fn catalog_meta(name: &str, source: &str) -> Result<psanim::Meta, Fail> {
    let m = Movie::load(source, &Options::default())
        .map_err(|e| Fail::Output(format!("catalog entry /{name} does not load: {e}")))?;
    Ok(m.meta().clone())
}

fn cmd_catalog(rest: &[String]) -> Result<(), Fail> {
    let c = parse(rest, &["markdown", "sheet", "thumb", "cols"])?;
    let named = c
        .file
        .as_ref()
        .map(|w| w.to_string_lossy().trim_start_matches('/').to_string());
    if let Some(name) = named {
        let src = psanim::catalog::source(&name).ok_or_else(|| {
            usage(format!(
                "the catalog has no entry '{name}' (`psanim catalog` lists them)"
            ))
        })?;
        if c.json {
            outln!("{}", json!({"ok": true, "name": name, "source": src}));
        } else {
            out!("{src}");
        }
        return Ok(());
    }
    if c.has("sheet") {
        let thumb: u32 = c.extra_num("thumb").map_err(usage)?.unwrap_or(240);
        let cols: usize = c.extra_num("cols").map_err(usage)?.unwrap_or(4);
        let out = c
            .output
            .clone()
            .unwrap_or_else(|| PathBuf::from("catalog_sheet.png"));
        let opts = Options {
            scale: Scale::Width(thumb),
            interrupt: Some(interrupt::flag()),
            ..Options::default()
        };
        let mut stills = Vec::new();
        let mut captions = Vec::new();
        // Each entry is loaded once, at thumbnail size: its duration is in its metadata.
        for (name, _) in psanim::CATALOG {
            // Through `source`, which records the read (#506).
            let src = psanim::catalog::source(name).expect("a listed entry");
            let mut m = Movie::load(src, &opts)
                .map_err(|e| Fail::Output(format!("catalog entry /{name} does not load: {e}")))?;
            let t = m.meta().duration * 0.5;
            let f = m.render_at(t)?;
            stills.push(Still {
                index: 0,
                time: t,
                width: f.width,
                height: f.height,
                premultiplied: f.premultiplied.to_vec(),
            });
            captions.push(format!("/{name}"));
        }
        let page = sheet::compose_captioned(
            &stills,
            &captions,
            cols,
            thumb,
            Some("psanim catalog"),
            [40, 42, 48],
        )
        .map_err(Fail::Output)?;
        let png = psanim::encode_png(&page).map_err(|e| Fail::Output(e.to_string()))?;
        write_file(&out, &png)?;
        if !c.quiet {
            eprintln!("wrote {} ({} entries)", out.display(), stills.len());
        }
        return Ok(());
    }
    let mut entries = Vec::new();
    for (name, _) in psanim::CATALOG {
        // Through `source`, which records the read (#506).
        let src = psanim::catalog::source(name).expect("a listed entry");
        entries.push((*name, src, catalog_meta(name, src)?));
    }
    let params = |m: &psanim::Meta| {
        m.params
            .iter()
            .map(|(k, v)| format!("/{k} {v}"))
            .collect::<Vec<_>>()
    };
    if c.json {
        let list: Vec<_> = entries
            .iter()
            .map(|(name, src, m)| {
                json!({"name": name, "title": m.title, "description": m.description,
                       "size": [m.width, m.height], "duration": m.duration, "loop": m.looping,
                       "params": m.params, "publishes": psanim::catalog::publish_notes(src)})
            })
            .collect();
        outln!("{}", json!(list));
        return Ok(());
    }
    if c.has("markdown") {
        for (name, src, m) in &entries {
            let notes = psanim::catalog::param_notes(src);
            outln!("## `/{name}`: {}\n", m.title.as_deref().unwrap_or(name));
            if let Some(d) = &m.description {
                outln!("{d}\n");
            }
            outln!(
                "{}x{}, {:.1} s{}. `/x /{name} component`, then `/x << /Box [..] >> place`.\n",
                m.width,
                m.height,
                (m.duration * 100.0).round() / 100.0,
                if m.looping { ", loops" } else { "" }
            );
            if !m.params.is_empty() {
                outln!("| Param | Default | Meaning |\n|---|---|---|");
                for (k, v) in &m.params {
                    let note = notes.get(k).map_or("", String::as_str);
                    outln!("| /{k} | `{v}` | {note} |");
                }
                outln!();
            }
            let published = psanim::catalog::publish_notes(src);
            if !published.is_empty() {
                outln!(
                    "| Published | What a movie reads with `/x /Name componentvalue` |\n|---|---|"
                );
                for (k, note) in &published {
                    outln!("| /{k} | {note} |");
                }
                outln!();
            }
        }
        return Ok(());
    }
    outln!("Catalog (place with  /x /name component  then  /x << /Box [x y w h] >> place):\n");
    for (name, src, m) in &entries {
        outln!(
            "  /{name:<12} {}x{} {}s{}  {}",
            m.width,
            m.height,
            seconds(m.duration),
            if m.looping { " loop" } else { "" },
            m.description.as_deref().unwrap_or("")
        );
        let p = params(m);
        if !p.is_empty() {
            outln!("  {:<13} params: {}", "", p.join("  "));
        }
        let published = psanim::catalog::publish_notes(src);
        if !published.is_empty() {
            let names: Vec<_> = published.keys().map(|k| format!("/{k}")).collect();
            outln!("  {:<13} publishes: {}", "", names.join("  "));
        }
    }
    outln!("\n`psanim catalog NAME` prints an entry's source.");
    Ok(())
}

/// The names a program defines for the engine to call: name, stack
/// effect, how it is defined, what it does.
const DEFINED: [(&str, &str, &str, &str); 3] = [
    (
        "scene",
        "-  scene  -",
        "you define it; the engine calls it",
        "Draws one frame. Called once per frame on an empty operand stack, which it must leave empty, with a clean graphics state (no font, no path) and the interpreter's memory as setup left it. Read the time with `now`. Rename it with /Scene in the animation dictionary.",
    ),
    (
        "step",
        "-  step  -",
        "optional; you define it; the engine calls it",
        "Advances a simulation by one tick. Defining it makes the movie stateful: it is called at /StepRate ticks per second (default: the FPS), in order, on an empty operand stack, and what it changes persists. Inside it `dt` is the tick length, `now` the tick's start, `frame` the tick index. Frame 0 is drawn before any tick. See the skill's modes.md.",
    ),
    (
        "overlay",
        "-  overlay  -",
        "optional, persistent movies; you define it",
        "Drawn over each frame of a /Persist true movie as shown, then discarded: a brush, a caption, a vignette. It cannot change the painting.",
    ),
];

fn motion_kind(kind: psanim::motion::Kind) -> &'static str {
    if kind == psanim::motion::Kind::Emphasis {
        "emphasis"
    } else {
        "entrance"
    }
}

/// `psanim api [NAME] --json`: the entries the text output would show, in
/// the shape of the full vocabulary (`name`, `stack`, `summary`,
/// `category`, `library`), always as an array; `--libs` lists the
/// libraries as `name` and `summary`. Names resolve in the text output's
/// order: library, a name the program defines, motion, word.
fn api_json(named: Option<&str>, libs: bool) -> Result<serde_json::Value, Fail> {
    let all = psanim::api::to_json();
    let entries = all.as_array().expect("the vocabulary is an array");
    let keep = |field: &str, value: &str| -> serde_json::Value {
        entries
            .iter()
            .filter(|e| e[field] == value)
            .cloned()
            .collect()
    };
    if libs {
        return Ok(psanim::LIBRARIES
            .iter()
            .map(|(name, _, what)| json!({"name": name, "summary": what}))
            .collect());
    }
    let Some(word) = named else {
        return Ok(all);
    };
    if psanim::api::library_of(word).is_some() {
        return Ok(keep("category", word));
    }
    if let Some((name, stack, note, summary)) = DEFINED.iter().find(|d| d.0 == word) {
        return Ok(
            json!([{"name": name, "stack": stack, "summary": summary, "note": note,
                          "category": "program", "library": null}]),
        );
    }
    if let Some(m) = psanim::motion::find(word) {
        return Ok(json!([{"name": m.name, "stack": null, "summary": m.what,
                          "category": "motion", "library": "pkmotion", "kind": motion_kind(m.kind),
                          "duration": m.dur, "easing": m.ease}]));
    }
    let found = keep("name", word);
    if found.as_array().is_some_and(|f| !f.is_empty()) {
        return Ok(found);
    }
    Err(no_such_word(word))
}

/// The usage error for a name that is in no table, with near names.
fn no_such_word(word: &str) -> Fail {
    let near: Vec<&str> = psanim::api::API
        .iter()
        .map(|e| e.name)
        .filter(|n| n.contains(word))
        .collect();
    usage(format!(
        "no word '{word}' in the vocabulary{}",
        if near.is_empty() {
            String::new()
        } else {
            format!(" (related: {})", near.join(" "))
        }
    ))
}

fn cmd_api(rest: &[String]) -> Result<(), Fail> {
    let c = parse(rest, &["markdown", "libs"])?;
    let named = c
        .file
        .as_ref()
        .map(|w| w.to_string_lossy().trim_start_matches('/').to_string());
    if c.json {
        outln!("{}", api_json(named.as_deref(), c.has("libs"))?);
        return Ok(());
    }
    let libraries = || {
        for (name, _, what) in psanim::LIBRARIES {
            outln!("  /{name} use    {what}");
        }
    };
    if c.has("libs") {
        outln!("Libraries (load in setup, after `animation`):");
        libraries();
        outln!("\n`psanim api pkmotion` lists one library's words.");
        return Ok(());
    }
    if let Some(lib) = named
        .as_deref()
        .filter(|w| psanim::api::library_of(w).is_some())
    {
        if c.has("markdown") {
            out!("{}", psanim::api::library_markdown(lib).unwrap_or_default());
            return Ok(());
        }
        let (_, title) = psanim::api::CATEGORIES
            .iter()
            .find(|c| c.0 == lib)
            .expect("a library has a category");
        outln!("{title}\n  load with: /{lib} use\n");
        for e in psanim::api::API.iter().filter(|e| e.category == lib) {
            outln!("  {}", e.stack);
        }
        if lib == "pkmotion" {
            let of = |kind| {
                psanim::motion::MOTIONS
                    .iter()
                    .filter(|m| m.kind == kind)
                    .map(|m| format!("/{}", m.name))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            outln!("\nEntrances: {}", of(psanim::motion::Kind::Entrance));
            outln!("Emphases: {}", of(psanim::motion::Kind::Emphasis));
        }
        outln!("\n`psanim api NAME` explains one word.");
        return Ok(());
    }
    if c.has("markdown") {
        out!("{}", psanim::api::to_markdown());
        return Ok(());
    }
    if let Some(word) = &named {
        let word = word.as_str();
        if let Some((_, stack, note, summary)) = DEFINED.iter().find(|d| d.0 == word) {
            outln!("{:<16}({note})\n\n  {summary}\n", stack);
            return Ok(());
        }
        if let Some(m) = psanim::motion::find(word) {
            let kind = if m.kind == psanim::motion::Kind::Emphasis {
                "an emphasis"
            } else {
                "an entrance"
            };
            outln!(
                "/{}  is a motion ({kind}), not a word: {}.\n\n  Use it where a motion goes: {}.\n  Default {} s, easing /{}. In the pkmotion library (`/pkmotion use`); `psanim api pkmotion` lists them all.\n",
                m.name,
                m.what,
                if m.kind == psanim::motion::Kind::Emphasis {
                    format!("`2 /{} {{ ... }} emphasized`", m.name)
                } else {
                    format!(
                        "`2 /{0} {{ ... }} enters`, `[/{0} {1} /{2}] {{ ... }} entering`",
                        m.name, m.dur, m.ease
                    )
                },
                m.dur,
                m.ease
            );
            return Ok(());
        }
        let Some(e) = psanim::api::lookup(word) else {
            return Err(no_such_word(word));
        };
        outln!("{}\n\n  {}\n", e.stack, e.summary);
        if let Some(lib) = psanim::api::library_of(e.category) {
            outln!("  In the {lib} library: load it with `/{lib} use`.\n");
        }
        return Ok(());
    }
    for (key, title) in psanim::api::CATEGORIES {
        if psanim::api::library_of(key).is_some() {
            continue;
        }
        outln!("{title}");
        for e in psanim::api::API.iter().filter(|e| e.category == *key) {
            outln!("  {}", e.stack);
        }
        outln!();
    }
    outln!("Easings: {}", psanim::ease::NAMES.join(" "));
    outln!("Transitions: {}", psanim::TRANSITIONS.join(" "));
    outln!("\nLibraries (`psanim api pkmotion` lists one's words):");
    libraries();
    outln!(
        "\n`psanim api NAME` explains one word; `psanim api --markdown` prints the full reference."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The commands in the docs, against this program's parsing (#710).
    pub mod doc_commands {
        include!("../tests/unit/doc_commands.rs");
    }

    /// `psanim help` names every flag a command takes (#830): `--all` was
    /// missing. The flags are read from the source: what the common parser
    /// matches, and the list each command gives it.
    #[test]
    fn help_names_every_flag() {
        let quoted = |s: &str| -> Vec<String> {
            s.split('"')
                .skip(1)
                .step_by(2)
                .map(str::to_string)
                .collect()
        };
        let mut flags = Vec::new();
        let args = include_str!("args.rs");
        let arms = &args[args.find("match flag {\n                \"json\"").unwrap()..];
        let arms = &arms[..arms.find("known.contains").unwrap()];
        for line in arms.lines().filter(|l| l.contains("\" =>")) {
            flags.extend(quoted(&line[..line.find("=>").unwrap()]));
        }
        let main = include_str!("main.rs");
        let main = &main[..main.find("#[cfg(test)]\nmod tests").unwrap()];
        for call in main.split(" = parse(").skip(1) {
            let list = &call[call.find("&[").unwrap()..];
            flags.extend(quoted(&list[..list.find(']').unwrap()]));
        }
        flags.sort();
        flags.dedup();
        assert!(
            flags.len() > 45,
            "only {} flags read: {flags:?}",
            flags.len()
        );
        let named = |flag: &str| {
            HELP.match_indices(&format!("--{flag}")).any(|(at, m)| {
                !HELP[at + m.len()..].starts_with(|c: char| c == '-' || c.is_alphanumeric())
            })
        };
        let missing: Vec<_> = flags.iter().filter(|f| !named(f)).collect();
        assert!(
            missing.is_empty(),
            "`psanim help` does not name {missing:?}"
        );
    }

    /// A panic inside the engine is a normal failure: exit status 1 and a
    /// JSON error naming it, not an abort. Run in process, on this thread,
    /// rather than through `CARGO_BIN_EXE_psanim`: that path is the shared
    /// `target/release/psanim`, which a plain `cargo build --release` in the
    /// same target directory replaces with a binary that has no test hook
    /// (#165). This test's own build always has the `test-panic` feature,
    /// from the dev-dependency.
    #[test]
    fn a_panic_in_the_engine_is_an_error_not_an_abort() {
        struct Unset;
        impl Drop for Unset {
            fn drop(&mut self) {
                psanim::test_panic_in(None);
            }
        }
        let _unset = Unset;
        let dir = std::env::temp_dir().join(format!("psanim-cli-panic-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ps = dir.join("panics.ps");
        std::fs::write(
            &ps,
            "<< /Size [64 48] /Duration 1 /FPS 10 >> animation\n/scene { now pop } def\n",
        )
        .unwrap();
        let ps = ps.to_string_lossy().to_string();
        let png = dir.join("panics.png").to_string_lossy().to_string();
        psanim::test_panic_in(Some("now"));
        let runs: [(&str, Result<(), Fail>); 2] = [
            ("check", cmd_check(&[ps.clone(), "--json".into()])),
            (
                "frame",
                cmd_frame(&[ps.clone(), "--json".into(), "-o".into(), png]),
            ),
        ];
        psanim::test_panic_in(None);
        let _ = std::fs::remove_dir_all(&dir);
        for (command, result) in runs {
            let Err(fail) = result else {
                panic!("{command}: the movie ran through a panic")
            };
            let (code, j) = failure(&fail);
            assert_eq!(code, 1, "{command}: {j}");
            assert_eq!(j["ok"], false, "{command}: {j}");
            assert_eq!(j["error"]["kind"], "panic", "{command}: {j}");
            assert_eq!(j["error"]["phase"], "frame", "{command}: {j}");
            let message = j["error"]["message"].as_str().unwrap_or("");
            assert!(message.contains("test panic in `now`"), "{command}: {j}");
        }
    }
}
