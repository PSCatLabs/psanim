//! `psanim watch movie.ps` (#27): a page on this machine that shows the
//! film and follows the file. Save, and the new film is drawn where the
//! old one was; break it, and the page keeps the last good picture under
//! the error until a save mends it.
//!
//! The frames are drawn here, by the engine that renders the film, and
//! sent to the page as raw pixels: over the loopback a preview frame takes
//! 2 to 6 ms, so the engine's own time is what limits playback. The
//! browser build (`web/`) would be a second copy of the engine, 17 MB that
//! `cargo install` does not carry, which cannot read the files a movie
//! runs.
//!
//! - The main thread looks at the files ([`files`]) and at Ctrl-C.
//! - Each version of the film has a thread that loads it and then draws
//!   its frames, and a few more when frames wait ([`film`]).
//! - Each connection has a thread ([`http`]). The page hears of a change
//!   on an event stream and asks for the frames it wants, by version.
//! - The sound is made after the picture is up ([`sound`]); what the step
//!   of a simulation sounds comes with its frames ([`steps`]).

mod files;
mod film;
mod http;
mod sound;
mod steps;

use std::io::{BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use psanim::{Mode, Options, Scale};
use serde_json::{Value, json};

use crate::args::{self, Common};
use crate::{Fail, analyze, interrupt, usage};
use files::{Looker, Settle, Sig, named_files, sign};
use film::{Drawn, Film, Made, Stop};
use http::{Refusal, Request, answer, refuse, stream_head};

/// The port asked for when none is named (P S A N on a telephone), and how
/// many after it are tried when it is taken.
const PORT: u16 = 7726;
const PORTS: u16 = 10;

/// How often the files are looked at.
const LOOK: Duration = Duration::from_millis(40);

/// How long the files must have held still before an error is shown, in
/// ms: a save that pauses half way is no error.
const ERROR_WAIT: u64 = 300;

/// The most connections served at once.
const MOST_CONNECTIONS: usize = 64;

const PAGE: &str = include_str!("page.html");
const SCRIPT: &str = include_str!("page.js");
const STYLE: &str = include_str!("page.css");

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a program that did not load is reported as: for the page and
/// `--json`, and for the terminal.
struct Failure {
    json: Value,
    text: String,
}

impl Failure {
    fn new(f: &Fail) -> Failure {
        Failure {
            json: crate::failure(f).1["error"].take(),
            text: match f {
                Fail::Usage(m) | Fail::Output(m) => m.clone(),
                Fail::Program(e) => e.to_string(),
            },
        }
    }
}

/// A line for the terminal, or for whoever reads it.
enum Line {
    Out(Value),
    Err(String),
}

/// Write the lines on a thread of their own: a caller that reads the
/// address from a pipe and then no more fills it, and that must hold up
/// nothing but the lines.
fn write_lines() -> Sender<Line> {
    let (lines, from) = channel();
    std::thread::spawn(move || {
        for line in from {
            match line {
                Line::Out(v) => crate::emit(format_args!("{v}\n")),
                Line::Err(m) => {
                    let _ = writeln!(std::io::stderr(), "{m}");
                }
            }
        }
    });
    lines
}

struct Sound {
    id: u64,
    seconds: f64,
    wav: Arc<Vec<u8>>,
}

/// What the page is shown.
#[derive(Default)]
struct State {
    /// Counts the changes, for the event streams.
    version: u64,
    /// The newest version of the film there has been a try at.
    latest: u64,
    /// The stop flag of a try still loading.
    loading: Option<Arc<Stop>>,
    /// The newest film that loaded.
    film: Option<Arc<Film>>,
    /// Why the try after it did not.
    error: Option<Value>,
    /// The same, not shown yet: the files may still be changing.
    failed: Option<Failure>,
    sound: Option<Sound>,
    /// Why there is no sound, when there should be.
    sound_note: Option<String>,
    sound_key: Option<sound::Key>,
}

/// What the threads share.
struct Hub {
    c: Common,
    file: PathBuf,
    /// This run, so that a page left open knows a new server from this one.
    id: String,
    state: Mutex<State>,
    changed: Condvar,
    /// The engine options, which hold the parsed signals and the sound's
    /// analysis, and the files they were made from: once a film has loaded,
    /// the last one's own ([`Hub::keep`]).
    options: Mutex<Option<(Vec<Sig>, Arc<Options>)>>,
    /// The preview scale the last version came out at.
    guess: Mutex<Option<Scale>>,
    /// Held while a sound is made: one at a time.
    sounding: Arc<Mutex<()>>,
    /// What the films' steps have sounded.
    voices: Arc<Mutex<steps::Voices>>,
    /// Threads that may have an ffmpeg running.
    helpers: AtomicUsize,
    connections: AtomicUsize,
    lines: Sender<Line>,
}

/// One of a counter's, given back when dropped.
struct Counted<'a>(&'a AtomicUsize);

impl<'a> Counted<'a> {
    /// `None` when `most` are out already.
    fn take(n: &'a AtomicUsize, most: usize) -> Option<Counted<'a>> {
        if n.fetch_add(1, Ordering::SeqCst) >= most {
            n.fetch_sub(1, Ordering::SeqCst);
            return None;
        }
        Some(Counted(n))
    }
}

impl Drop for Counted<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// `psanim watch`.
pub fn run(rest: &[String]) -> Result<(), Fail> {
    let c = crate::parse(
        rest,
        &[
            "audio",
            "audio-offset",
            "audio-gain",
            "sounds",
            "no-sounds",
            "port",
            "open",
        ],
    )?;
    let file = c
        .file
        .clone()
        .ok_or_else(|| usage("no program file given"))?;
    if file == Path::new("-") {
        return Err(usage(
            "watch needs a file: a program on stdin cannot change",
        ));
    }
    if c.output.is_some() {
        return Err(usage("watch writes no file: there is no -o"));
    }
    // A file named wrongly is said now; one that goes away later is an
    // error in the page.
    std::fs::File::open(&file)
        .map_err(|e| usage(format!("cannot read {}: {e}", file.display())))?;
    for (flag, f) in (c.signal_files.iter().map(|f| ("signals", f.clone())))
        .chain(c.extra.get("audio").map(|f| ("audio", f.into())))
        .chain(c.extra.get("sounds").map(|f| ("sounds", f.into())))
    {
        if !f.is_file() {
            return Err(usage(format!("--{flag}: no such file {}", f.display())));
        }
    }
    analyze::offset(&c).map_err(crate::analysis_failure)?;
    crate::audio_gain(&c)?;
    let port: Option<u16> = c.extra_num("port").map_err(usage)?;
    let listener = match port {
        Some(p) => TcpListener::bind((Ipv4Addr::LOCALHOST, p))
            .map_err(|e| Fail::Output(format!("cannot serve on port {p}: {e}")))?,
        None => first_free(PORT, PORTS)
            .map_err(|e| Fail::Output(format!("cannot serve on this machine: {e}")))?,
    };
    let port = listener
        .local_addr()
        .map_err(|e| Fail::Output(format!("cannot serve on this machine: {e}")))?
        .port();
    interrupt::install();
    let url = format!("http://127.0.0.1:{port}/");
    if c.json {
        let line = json!({"ok": true, "event": "serving", "url": url, "port": port, "file": file});
        crate::emit(format_args!("{line}\n"));
    } else {
        crate::emit(format_args!("{url}\n"));
        if !c.quiet {
            eprintln!(
                "watching {}: open the address above in a browser; Ctrl-C ends it",
                file.display()
            );
        }
    }
    let open = c.has("open");
    let started = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let hub = Arc::new(Hub {
        c,
        file,
        id: format!("{:x}-{started:x}", std::process::id()),
        state: Mutex::default(),
        changed: Condvar::new(),
        options: Mutex::default(),
        guess: Mutex::default(),
        sounding: Arc::default(),
        voices: Arc::default(),
        helpers: AtomicUsize::new(0),
        connections: AtomicUsize::new(0),
        lines: write_lines(),
    });
    {
        let hub = hub.clone();
        std::thread::spawn(move || serve(&hub, &listener, port));
    }
    if open {
        open_browser(&url);
    }
    follow(&hub);
    Ok(())
}

/// The first of `n` ports from `first` on that is free, else any that is.
fn first_free(first: u16, n: u16) -> std::io::Result<TcpListener> {
    (first..first.saturating_add(n))
        .find_map(|p| TcpListener::bind((Ipv4Addr::LOCALHOST, p)).ok())
        .map_or_else(|| TcpListener::bind((Ipv4Addr::LOCALHOST, 0)), Ok)
}

/// Show `url` in the user's browser.
fn open_browser(url: &str) {
    use std::process::{Command, Stdio};
    let mut cmd = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("xdg-open")
    };
    // Ctrl-C here is not for the browser, which this may become.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0000_0200); // CREATE_NEW_PROCESS_GROUP
    cmd.arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match cmd.spawn() {
        // Waited for, so that it is no zombie while the film is watched.
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => eprintln!("warning: --open: cannot start a browser: {e}"),
    }
}

// --- The files ---

/// Look at the files until Ctrl-C, and load the film at each change.
fn follow(hub: &Arc<Hub>) {
    let clock = Instant::now();
    let now = || clock.elapsed().as_millis() as u64;
    let mut looker = Looker::default();
    let (mut watched, mut settle) = hub.load(&mut looker, now());
    while !interrupt::caught() {
        std::thread::sleep(LOOK);
        if settle.look(looker.look(&watched), now()) {
            (watched, settle) = hub.load(&mut looker, now());
        } else if settle.is_loaded() && settle.quiet(now()) >= ERROR_WAIT {
            hub.show_failure();
        }
    }
    hub.end();
}

impl Hub {
    /// Read the program and start to load it; returns the files to look at
    /// now, as they were before any of them was read, so that a change
    /// during the load is a change.
    fn load(self: &Arc<Hub>, looker: &mut Looker, now: u64) -> (Vec<PathBuf>, Settle) {
        let before = Sig::of(&self.file);
        let read = std::fs::read(&self.file);
        let mut watched = vec![self.file.clone()];
        let c = &self.c;
        watched.extend(self.option_files());
        watched.extend(sound::inputs(c));
        let options = watched.len();
        let roots = c.may_read().unwrap_or_default();
        if let (Ok(source), false) = (&read, roots.is_empty()) {
            let here = match self.file.parent() {
                Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
                _ => PathBuf::from("."),
            };
            let mut dirs = vec![here, PathBuf::from(".")];
            dirs.extend(c.read_roots.iter().cloned());
            dirs.dedup();
            watched.extend(named_files(source, &dirs, &roots));
        }
        // By the same eyes as the looks that follow, which must agree on a
        // file that did not change; and all read anew, as the movie does.
        *looker = Looker::default();
        let mut sigs = looker.look(&watched);
        sigs[0] = before;
        let made = Made {
            files: (watched[options..].iter().cloned())
                .zip(sigs[options..].iter().cloned())
                .collect(),
            sounding: self.sounding.clone(),
            steps: None,
        };
        let stop = Arc::new(Stop::default());
        let gen_ = {
            let mut s = lock(&self.state);
            if let Some(old) = s.loading.replace(stop.clone()) {
                old.retire();
            }
            s.latest += 1;
            s.failed = None;
            self.tell(&mut s);
            s.latest
        };
        let hub = self.clone();
        std::thread::spawn(move || {
            let read = read.map_err(|e| usage(format!("cannot read {}: {e}", hub.file.display())));
            if let Err(f) = read.and_then(|b| hub.try_film(gen_, b, made, &stop)) {
                hub.fail(gen_, Failure::new(&f));
            }
        });
        (watched, Settle::new(sigs, now))
    }

    /// Load the film and, if it is still the newest, show it and draw its
    /// frames until it is retired.
    fn try_film(
        self: &Arc<Hub>,
        gen_: u64,
        source: Vec<u8>,
        mut made: Made,
        stop: &Arc<Stop>,
    ) -> Result<(), Fail> {
        let started = Instant::now();
        let source: Arc<str> = args::program_text(source).into();
        let sized = self.c.scale.is_some();
        let load = |options| film::load(&source, options, sized, &self.guess, stop);
        let (mut sigs, mut options) = self.engine_options()?;
        let (mut movie, options) = match load(options) {
            // As for a frame: the last version's sound may be on the way.
            Err(Fail::Program(e)) if e.limit == Some("memory") => {
                drop(lock(&self.sounding));
                (sigs, options) = self.engine_options()?;
                load(options)?
            }
            loaded => loaded?,
        };
        let options = Arc::new(options);
        self.keep(&sigs, &options);
        let ms = started.elapsed().as_secs_f64() * 1e3;
        let threads = self.c.threads;
        // Only a simulation's step says `sound`.
        let mut no_sounds = None;
        if movie.meta().mode != Mode::Pure {
            match steps::Making::new(&self.c, &self.voices) {
                Ok(steps) => made.steps = steps,
                Err(m) => no_sounds = Some(m),
            }
        }
        let mut film = Film::new(
            gen_,
            &mut movie,
            source,
            options,
            made,
            stop.clone(),
            threads,
        );
        film.load_ms = ms;
        film.warnings.extend(no_sounds);
        let film = Arc::new(film);
        if self.show(&film) {
            let (hub, of) = (self.clone(), film.clone());
            std::thread::spawn(move || hub.sound(&of));
            film.serve(movie);
        }
        Ok(())
    }

    /// The files the engine options are made from.
    fn option_files(&self) -> Vec<PathBuf> {
        let mut files = self.c.signal_files.clone();
        if let Some(a) = self.c.extra.get("audio").map(PathBuf::from) {
            files.push(analyze::sidecar(&a));
            files.push(a);
        }
        files
    }

    /// The options every version is loaded with, made again only when a
    /// file they come from has changed: a soundtrack's analysis can take
    /// longer than the film. With the files they were made from.
    fn engine_options(&self) -> Result<(Vec<Sig>, Options), Fail> {
        let _helper = Counted::take(&self.helpers, usize::MAX);
        let mut kept = lock(&self.options);
        let sigs = sign(&self.option_files());
        if let Some((of, o)) = &*kept
            && *of == sigs
        {
            return Ok((sigs, Options::clone(o)));
        }
        let o = crate::movie_options(&self.c, Scale::Factor(1.0))?;
        *kept = Some((sigs.clone(), Arc::new(o.clone())));
        Ok((sigs, o))
    }

    /// Keep the options a film has loaded with in place of those they were
    /// copied from, if the files are still `sigs`: one copy for the two of
    /// them (#787). An hour of sound's signals are 100 MB, and the next
    /// version's movies share what these do.
    fn keep(&self, sigs: &[Sig], options: &Arc<Options>) {
        if let Some((of, o)) = &mut *lock(&self.options)
            && of == sigs
        {
            *o = options.clone();
        }
    }

    // --- What is shown ---

    fn say(&self, line: Line) {
        // The writer lasts as long as the process.
        let _ = self.lines.send(line);
    }

    fn tell(&self, s: &mut State) {
        s.version += 1;
        self.changed.notify_all();
    }

    /// Show `film`, unless a newer version is on its way.
    fn show(&self, film: &Arc<Film>) -> bool {
        let mut s = lock(&self.state);
        if s.latest != film.gen_ || film.stop.is_retired() {
            return false;
        }
        if let Some(old) = s.film.replace(film.clone()) {
            old.retire();
        }
        s.loading = None;
        s.error = None;
        self.tell(&mut s);
        let m = &film.meta;
        if self.c.json {
            self.say(Line::Out(json!({
                "ok": true, "event": "loaded", "gen": film.gen_, "load_ms": film.load_ms,
                "warnings": film.warnings, "movie": m.to_json(),
            })));
        } else if !self.c.quiet {
            self.say(Line::Err(format!(
                "loaded in {:.0} ms: {} frames at {} fps, {}x{} px",
                film.load_ms, m.frames, m.fps, m.pixel_width, m.pixel_height
            )));
        }
        true
    }

    /// Keep why version `gen_` did not load, for [`Hub::show_failure`].
    fn fail(&self, gen_: u64, f: Failure) {
        let mut s = lock(&self.state);
        if s.latest == gen_ {
            s.failed = Some(f);
        }
    }

    /// Show the failure kept: the files have held still.
    fn show_failure(&self) {
        let mut s = lock(&self.state);
        let Some(f) = s.failed.take() else {
            return;
        };
        if self.c.json {
            let line = json!({"ok": false, "event": "error", "gen": s.latest, "error": f.json});
            self.say(Line::Out(line));
        } else {
            self.say(Line::Err(format!("psanim: {}", f.text)));
        }
        s.loading = None;
        s.error = Some(f.json);
        self.tell(&mut s);
    }

    /// Make the film's sound, unless the one there is still right.
    fn sound(&self, film: &Film) {
        let _helper = Counted::take(&self.helpers, usize::MAX);
        let _one = lock(&self.sounding);
        let stopped = || interrupt::caught() || film.stop.is_retired();
        let key = sound::key(&self.c, &film.meta);
        if stopped() || lock(&self.state).sound_key.as_ref() == Some(&key) {
            return;
        }
        let made = if key.is_silent(&self.c) {
            Ok(None)
        } else {
            sound::make(&self.c, &film.meta, &key, &stopped).map(Some)
        };
        if stopped() {
            return;
        }
        let mut s = lock(&self.state);
        let (wav, note) = match made {
            Ok(wav) => (wav, None),
            Err(m) => {
                self.say(Line::Err(format!("warning: no sound: {m}")));
                (None, Some(m))
            }
        };
        let id = film.gen_;
        s.sound = wav.map(|w| Sound {
            id,
            seconds: key.seconds,
            wav: Arc::new(w),
        });
        s.sound_note = note;
        s.sound_key = Some(key);
        self.tell(&mut s);
    }

    /// The state as the page reads it, once it is past `version`; `None`
    /// when nothing changed for `wait`.
    fn state_after(&self, version: Option<u64>, wait: Duration) -> Option<(u64, String)> {
        let s = lock(&self.state);
        let (s, _) = self
            .changed
            .wait_timeout_while(s, wait, |s| Some(s.version) == version)
            .unwrap_or_else(|e| e.into_inner());
        if Some(s.version) == version {
            return None;
        }
        let name = self.file.file_name().unwrap_or(self.file.as_os_str());
        let state = json!({
            "server": self.id,
            "file": name.to_string_lossy(),
            "loading": s.loading.is_some(),
            "film": s.film.as_ref().map(|f| f.to_json()),
            "error": s.error,
            "sound": s.sound.as_ref().map(|a| json!({"id": a.id, "seconds": a.seconds})),
            "sound_note": s.sound_note,
        });
        Some((s.version, state.to_string()))
    }

    /// Stop every thread that works, and wait for those with an ffmpeg:
    /// each stops its own.
    fn end(&self) {
        {
            let s = lock(&self.state);
            if let Some(l) = &s.loading {
                l.retire();
            }
            if let Some(f) = &s.film {
                f.retire();
            }
        }
        let started = Instant::now();
        while self.helpers.load(Ordering::SeqCst) > 0 && started.elapsed().as_secs() < 5 {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

// --- The page ---

fn serve(hub: &Arc<Hub>, listener: &TcpListener, port: u16) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // Out of file handles, say: not a loop that burns a core.
            std::thread::sleep(Duration::from_millis(50));
            continue;
        };
        let hub = hub.clone();
        std::thread::spawn(move || {
            // A client that goes away in the middle is no one's error.
            let _ = match Counted::take(&hub.connections, MOST_CONNECTIONS) {
                Some(_one) => hub.converse(&stream, port),
                None => {
                    let full = Refusal(503, "too many connections");
                    refuse(&mut &stream, &Request::default(), &full)
                        .and_then(|()| hang_up(&stream, &stream))
                }
            };
        });
    }
}

/// End a conversation whose request was not all read: read what else was
/// sent, so that closing the connection does not take the answer with it.
fn hang_up(stream: &TcpStream, from: impl Read) -> std::io::Result<()> {
    stream.shutdown(Shutdown::Write)?;
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    std::io::copy(&mut from.take(1 << 16), &mut std::io::sink())?;
    Ok(())
}

/// Whether the client has closed its end; it takes a millisecond to see
/// that it has not.
fn has_left(stream: &TcpStream) -> bool {
    use std::io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
    match stream.peek(&mut [0]) {
        Ok(n) => n == 0,
        Err(e) => !matches!(e.kind(), WouldBlock | TimedOut | Interrupted),
    }
}

impl Hub {
    fn converse(&self, stream: &TcpStream, port: u16) -> std::io::Result<()> {
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(Duration::from_secs(120)))?;
        let mut from = BufReader::new(stream);
        let mut to = stream;
        while let Some(read) = Request::read(&mut from)? {
            let admitted = match read {
                Ok(q) => match q.admit(port) {
                    Ok(()) => Ok(q),
                    Err(r) => Err((q, r)),
                },
                Err(r) => Err((Request::default(), r)),
            };
            match admitted {
                Ok(q) => {
                    if q.path == "/events" && q.method == "GET" {
                        return self.events(stream);
                    }
                    self.reply(&mut to, &q)?;
                    if !q.keep {
                        return Ok(());
                    }
                }
                Err((mut q, r)) => {
                    q.keep = false;
                    refuse(&mut to, &q, &r)?;
                    return hang_up(stream, from);
                }
            }
        }
        Ok(())
    }

    fn reply(&self, to: &mut impl Write, q: &Request) -> std::io::Result<()> {
        let mut text = |kind: &str, body: &str| {
            let kind = format!("{kind}; charset=utf-8");
            answer(&mut *to, q, 200, &kind, "", &[body.as_bytes()])
        };
        let refused = match q.path.as_str() {
            "/" => return text("text/html", PAGE),
            "/page.js" => return text("text/javascript", SCRIPT),
            "/page.css" => return text("text/css", STYLE),
            "/frame" => match self.frame(q) {
                Ok(Drawn::Picture(facts, pixels)) => {
                    // The facts' length, the facts, the pixels.
                    let facts = facts.to_string();
                    let len = (facts.len() as u32).to_le_bytes();
                    let parts: [&[u8]; 3] = [&len, facts.as_bytes(), &pixels];
                    return answer(to, q, 200, "application/octet-stream", "", &parts);
                }
                // Nothing wrong with the request, which a browser would
                // say of any other status: the program's error, or that
                // the page has been told of a newer version by now or
                // asked for another frame.
                Ok(other) => {
                    let facts = match other {
                        Drawn::Failed(e) => e,
                        _ => json!({"stale": true}),
                    };
                    let facts = facts.to_string();
                    return answer(to, q, 200, "application/json", "", &[facts.as_bytes()]);
                }
                Err(r) => r,
            },
            "/sound" => {
                let wav = lock(&self.state)
                    .sound
                    .as_ref()
                    .filter(|s| q.number("id") == Some(s.id))
                    .map(|s| s.wav.clone());
                match wav {
                    Some(wav) => match q.range(wav.len() as u64) {
                        Ok(None) => {
                            let extra = "Accept-Ranges: bytes\r\n";
                            return answer(to, q, 200, "audio/wav", extra, &[&wav]);
                        }
                        Ok(Some((a, b))) => {
                            let extra = format!(
                                "Accept-Ranges: bytes\r\nContent-Range: bytes {a}-{}/{}\r\n",
                                b - 1,
                                wav.len()
                            );
                            let part = &wav[a as usize..b as usize];
                            return answer(to, q, 206, "audio/wav", &extra, &[part]);
                        }
                        Err(r) => r,
                    },
                    None => Refusal(410, "that sound is not the film's any more"),
                }
            }
            "/voice" => {
                let voice = q.number("id").and_then(|id| lock(&self.voices).get(id));
                match voice {
                    Some(voice) => {
                        let _helper = Counted::take(&self.helpers, usize::MAX);
                        return match voice.wav(&interrupt::caught) {
                            Ok(wav) => answer(to, q, 200, "audio/wav", "", &[&wav]),
                            Err(m) => {
                                let m = json!({"error": m}).to_string();
                                answer(to, q, 200, "application/json", "", &[m.as_bytes()])
                            }
                        };
                    }
                    None => Refusal(410, "no film has that voice any more"),
                }
            }
            _ => Refusal(404, "no such page"),
        };
        refuse(to, q, &refused)
    }

    fn frame(&self, q: &Request) -> Result<Drawn, Refusal> {
        let (Some(gen_), Some(k)) = (q.number("gen"), q.number("k")) else {
            return Err(Refusal(400, "a frame is asked for as /frame?gen=G&k=K"));
        };
        let film = lock(&self.state).film.clone();
        let Some(film) = film.filter(|f| f.gen_ == gen_) else {
            return Ok(Drawn::Stale);
        };
        let answer = film
            .ask(k, q.number("seek") == Some(1))
            .ok_or(Refusal(503, "too many frames are waiting"))?;
        Ok(answer.recv().unwrap_or(Drawn::Stale))
    }

    /// Send the state, and again at each change, until the page goes away.
    fn events(&self, stream: &TcpStream) -> std::io::Result<()> {
        let mut to = stream;
        stream.set_read_timeout(Some(Duration::from_millis(1)))?;
        stream_head(&mut to)?;
        write!(to, "retry: 500\n\n")?;
        let mut version = None;
        while !has_left(stream) {
            if let Some((v, state)) = self.state_after(version, Duration::from_millis(250)) {
                version = Some(v);
                to.write_all(format!("data: {state}\n\n").as_bytes())?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taken_port_gives_the_next_and_none_free_gives_any() {
        // A free pair, found by asking: two ports in a row may be taken.
        let (held, port) = (0..50)
            .find_map(|_| {
                let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
                let p = l.local_addr().unwrap().port();
                (p < u16::MAX && TcpListener::bind((Ipv4Addr::LOCALHOST, p + 1)).is_ok())
                    .then_some((l, p))
            })
            .expect("two free ports in a row");
        let any = first_free(port, 1).unwrap();
        assert_ne!(any.local_addr().unwrap().port(), port);
        assert!(any.local_addr().unwrap().ip().is_loopback());
        let next = first_free(port, 200).unwrap();
        assert_ne!(next.local_addr().unwrap().port(), port);
        drop(held);
    }
}
