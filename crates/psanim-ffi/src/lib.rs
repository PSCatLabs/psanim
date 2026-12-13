//! psanim as a native static library, for desktop hosts.
//!
//! The same operations as the browser build (`crates/psanim-wasm`) behind
//! a C ABI (`include/psanim.h`), with three differences a native host
//! needs:
//!
//! - **Handles.** A process can hold many movies: [`psanim_new`] makes a
//!   handle, and every call names one.
//! - **A thread per handle.** Each handle owns a worker thread, and its
//!   movie lives and dies there. A call sends the work to the worker and
//!   blocks for the reply, so a handle can be used from any host thread
//!   (one call at a time per handle; calls on different handles run in
//!   parallel). The threads are for that parallelism and for the
//!   budgets below (a stuck call can be abandoned with its thread), not
//!   for isolation: since PSCatLabs/pscat#1560 a panic in one interpreter
//!   leaves the per-thread state every interpreter on a thread shares
//!   (its name table) whole, so other movies are unaffected either way.
//! - **A wall-clock budget per call.** A load or a frame that runs past
//!   its `timeout_ms` returns an error instead of holding the host: the
//!   engine stops at the deadline when it can, the worker is interrupted
//!   shortly after, and if it still has not answered the handle gives up
//!   on that thread (it is left to finish on its own) and starts another.
//!
//! No panic crosses the boundary: PSCat contains a panic inside a run and
//! the engine turns it into an error of kind `panic` (and poisons that
//! movie), the engine catches one outside a run, the worker catches
//! anything else, and every exported function catches what is left. After
//! a panic the handle's worker thread is retired and the poisoned movie is
//! never touched again (it is leaked, not dropped), so the next load runs
//! on a fresh thread with nothing left over.
//!
//! Strings go in as NUL-terminated UTF-8. Strings and pixels come out as
//! pointers into the handle: the pixels and the meta stay valid until the
//! next load, render, unload or close; the error strings until the next
//! call that returns a status; the output until the next `psanim_output`
//! or close. The getters (size, pixels, copy, meta, error) invalidate
//! nothing.

use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use psanim::{Budget, Limits, Movie, Options, Param, Scale};

/// The stack each worker gets: what PSCat gives a render thread of its
/// own, since a deep PostScript recursion is a stack overflow that no
/// panic guard can catch.
const WORKER_STACK: usize = 8 << 20;

/// A load's or a frame's wall-clock budget when `timeout_ms` is 0.
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(5);

/// How long past its deadline a call waits for the engine's own time
/// limit to answer, and then again after raising the interrupt, before it
/// gives up on the worker.
const GRACE: Duration = Duration::from_millis(250);

/// How long a call that runs no PostScript (a signal, an event, close)
/// waits for a worker that should be idle.
const QUICK: Duration = Duration::from_secs(2);

/// The most worker threads, across the process, that are either running a
/// call with a deadline or abandoned past one and still running. A call
/// with a deadline reserves one before it is sent to its worker; an
/// abandoned worker keeps its reservation until its thread ends. At the
/// limit a call is refused (kind `busy`) instead of sent, so abandoned
/// threads can never pile up past it.
pub const MAX_BUSY_THREADS: usize = 64;

/// Reservations held: calls with a deadline in flight, plus abandoned
/// workers still running.
static BUSY: AtomicUsize = AtomicUsize::new(0);

/// Worker threads started, for the tests that check a refused call starts
/// none.
#[cfg(feature = "testing")]
static STARTED: AtomicUsize = AtomicUsize::new(0);

/// Abandoned worker threads still running.
static STUCK: AtomicUsize = AtomicUsize::new(0);

/// One of [`MAX_BUSY_THREADS`], released when dropped unless an abandoned
/// worker takes it over.
struct Reservation;

impl Reservation {
    fn take() -> Option<Reservation> {
        // A compare-and-swap loop, not `fetch_update`: that is deprecated for
        // `try_update`, which is newer than the workspace's `rust-version`.
        let mut n = BUSY.load(Ordering::SeqCst);
        loop {
            if n >= MAX_BUSY_THREADS {
                return None;
            }
            match BUSY.compare_exchange_weak(n, n + 1, Ordering::SeqCst, Ordering::SeqCst) {
                Ok(_) => return Some(Reservation),
                Err(seen) => n = seen,
            }
        }
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A worker's life, for the count of abandoned ones still running.
const RUNNING: u8 = 0;
const ABANDONED: u8 = 1;
const ENDED: u8 = 2;

/// How a movie is loaded: see `psanim_options` in `include/psanim.h`. All
/// zeros is the default.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PsanimOptions {
    /// Output pixels per canvas unit; 0 to size by `width` or `height`.
    pub scale: f64,
    /// Output width in pixels, when `scale` is 0.
    pub width: u32,
    /// Output height in pixels, when `scale` and `width` are 0.
    pub height: u32,
    /// Interpreter steps for setup and for each frame; 0 for no cap.
    pub max_steps: f64,
    /// Wall-clock budget in milliseconds for the load and for each later
    /// call; 0 for 5000, below 0 or infinite for none.
    pub timeout_ms: f64,
    /// 1 for premultiplied RGBA pixels, 0 for straight.
    pub premultiplied: u32,
}

/// What a handle's worker owns.
#[derive(Default)]
struct Slot {
    movie: Option<Movie>,
}

type Job = Box<dyn FnOnce(&mut Slot) + Send>;

struct Worker {
    jobs: mpsc::Sender<Job>,
    interrupt: Arc<AtomicBool>,
    state: Arc<AtomicU8>,
}

impl Worker {
    fn spawn() -> Option<Worker> {
        let (jobs, rx) = mpsc::channel::<Job>();
        let state = Arc::new(AtomicU8::new(RUNNING));
        let ends = state.clone();
        std::thread::Builder::new()
            .name("psanim-movie".into())
            .stack_size(WORKER_STACK)
            .spawn(move || {
                work(rx);
                if ends.swap(ENDED, Ordering::SeqCst) == ABANDONED {
                    // The reservation the abandoned call handed over.
                    STUCK.fetch_sub(1, Ordering::SeqCst);
                    BUSY.fetch_sub(1, Ordering::SeqCst);
                }
            })
            .ok()?;
        #[cfg(feature = "testing")]
        STARTED.fetch_add(1, Ordering::SeqCst);
        Some(Worker {
            jobs,
            interrupt: Arc::new(AtomicBool::new(false)),
            state,
        })
    }

    /// Give up on a worker that has not answered: it counts as stuck,
    /// and keeps the call's reservation, until its thread ends.
    fn abandon(self, reservation: Reservation) {
        STUCK.fetch_add(1, Ordering::SeqCst);
        if self
            .state
            .compare_exchange(RUNNING, ABANDONED, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
        {
            std::mem::forget(reservation);
        } else {
            // It ended meanwhile: the reservation is released on drop.
            STUCK.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

/// The worker's loop: run jobs until the handle lets go of it.
fn work(rx: mpsc::Receiver<Job>) {
    let mut slot = Slot::default();
    while let Ok(job) = rx.recv() {
        if catch_unwind(AssertUnwindSafe(|| job(&mut slot))).is_err() {
            // The movie may be half way through an operation: never touch
            // it again, not even to drop it. The job's reply channel was
            // dropped with it, so the caller sees the panic.
            std::mem::forget(slot.movie.take());
            return;
        }
    }
    // Drop the movie here, before the thread's own teardown: an
    // interpreter must not outlive the thread-locals it uses.
    if let Some(movie) = slot.movie.take() {
        drop_quietly(movie);
    }
}

fn drop_quietly(movie: Movie) {
    let mut movie = Some(movie);
    if catch_unwind(AssertUnwindSafe(|| drop(movie.take()))).is_err() {
        std::mem::forget(movie);
    }
}

/// Why a call to the worker did not return a value.
enum Fail {
    /// Past the deadline; the worker was abandoned.
    Timeout(Duration),
    /// Refused: [`MAX_BUSY_THREADS`] are busy or abandoned.
    Busy,
    /// The worker panicked outside the engine's own guard.
    Panic,
    /// No thread could be started.
    Spawn,
}

impl Fail {
    fn json(&self) -> (String, String) {
        match self {
            Fail::Timeout(d) => {
                let msg = format!(
                    "the call ran past its {} ms budget; the movie was dropped, load it again",
                    d.as_millis()
                );
                (err_json("timeout", &msg), msg)
            }
            Fail::Panic => {
                let msg = "the engine panicked; the movie was dropped, load it again";
                (err_json("panic", msg), msg.into())
            }
            Fail::Busy => {
                let msg = busy_message();
                (err_json("busy", &msg), msg)
            }
            Fail::Spawn => {
                let msg = "could not start a worker thread";
                (err_json("thread", msg), msg.into())
            }
        }
    }
}

fn err_json(kind: &str, message: &str) -> String {
    format!(
        "{{\"phase\":\"load\",\"kind\":{},\"message\":{}}}",
        json_str(kind),
        json_str(message)
    )
}

/// [`psanim::FrameReads`] as the JSON [`psanim_frame_reads`] returns.
fn reads_json(r: &psanim::FrameReads) -> String {
    let list = |names: &[String]| {
        let items: Vec<String> = names.iter().map(|n| json_str(n)).collect();
        format!("[{}]", items.join(","))
    };
    format!(
        "{{\"time\":{},\"signals\":{},\"events\":{},\"texts\":{},\"complete\":{}}}",
        r.time,
        list(&r.signals),
        list(&r.events),
        list(&r.texts),
        r.complete
    )
}

/// `[]`: no sounds.
fn no_sounds() -> CString {
    c"[]".to_owned()
}

fn json_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A C string from Rust text, with any NUL cut out.
fn cstring(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap_or_default()
}

/// The host side of a handle.
struct Inner {
    worker: Option<Worker>,
    /// Parameters for the next load, from [`psanim_param`].
    params: BTreeMap<String, Param>,
    /// Whether a movie is loaded on the worker.
    loaded: bool,
    /// The error every render returns after a panic, until a new load.
    poisoned: Option<(String, String)>,
    timeout: Option<Duration>,
    premultiplied: bool,
    pixels: Vec<u8>,
    size: (u32, u32),
    last_steps: u64,
    /// What the last frame drawn read, as JSON ([`reads_json`]); empty
    /// when the last render drew nothing.
    reads: CString,
    /// The sounds the last frame drawn made, as a JSON array
    /// ([`psanim::Sounds::list_json`]); `[]` when it drew nothing.
    sounds: CString,
    /// The answer of the last [`psanim_hits`], a JSON array of names.
    hits: CString,
    meta: CString,
    error: CString,
    error_text: CString,
    output: CString,
}

/// A handle: one movie (or none) and the thread it runs on. Opaque to C.
pub struct PsanimMovie {
    inner: Mutex<Inner>,
}

impl PsanimMovie {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        // A panic while the lock was held (caught at the boundary) leaves
        // plain data behind: go on with it.
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Inner {
    fn new() -> Inner {
        Inner {
            worker: None,
            params: BTreeMap::new(),
            loaded: false,
            poisoned: None,
            timeout: Some(DEFAULT_TIMEOUT),
            premultiplied: false,
            pixels: Vec::new(),
            size: (0, 0),
            last_steps: 0,
            reads: CString::default(),
            sounds: no_sounds(),
            hits: c"[]".to_owned(),
            meta: CString::default(),
            error: CString::default(),
            error_text: CString::default(),
            output: CString::default(),
        }
    }

    fn set_error(&mut self, json: &str, text: &str) {
        self.error = cstring(json);
        self.error_text = cstring(text);
    }

    fn clear_error(&mut self) {
        self.error = CString::default();
        self.error_text = CString::default();
    }

    /// Give up on the worker (and the movie on it).
    fn retire(&mut self) {
        self.worker = None;
        self.loaded = false;
    }

    /// Run `f` on the worker and wait for its answer, at most `deadline`
    /// (then the grace periods). `None` waits as long as it takes.
    fn call<R: Send + 'static>(
        &mut self,
        deadline: Option<Duration>,
        f: impl FnOnce(&mut Slot, &Arc<AtomicBool>) -> R + Send + 'static,
    ) -> Result<R, Fail> {
        // A call that can be abandoned holds a reservation while it runs.
        // It is taken before any thread is started: a call refused at the
        // bound starts nothing.
        let reservation = match deadline {
            Some(_) => Some(Reservation::take().ok_or(Fail::Busy)?),
            None => None,
        };
        if self.worker.is_none() {
            self.worker = Some(Worker::spawn().ok_or(Fail::Spawn)?);
            self.loaded = false;
        }
        let Some(worker) = self.worker.as_ref() else {
            return Err(Fail::Spawn);
        };
        let interrupt = worker.interrupt.clone();
        interrupt.store(false, Ordering::SeqCst);
        let (tx, rx) = mpsc::sync_channel::<R>(1);
        let flag = interrupt.clone();
        let job: Job = Box::new(move |slot| {
            let r = f(slot, &flag);
            let _ = tx.send(r);
        });
        if worker.jobs.send(job).is_err() {
            self.retire();
            return Err(Fail::Panic);
        }
        let Some(deadline) = deadline else {
            return rx.recv().map_err(|_| {
                self.retire();
                Fail::Panic
            });
        };
        match rx.recv_timeout(deadline + GRACE) {
            Ok(r) => return Ok(r),
            Err(RecvTimeoutError::Disconnected) => {
                self.retire();
                return Err(Fail::Panic);
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        // The engine did not stop at its own limit (native work between
        // its checks): ask it to stop, then give up on the thread.
        interrupt.store(true, Ordering::SeqCst);
        match rx.recv_timeout(GRACE) {
            Ok(r) => Ok(r),
            Err(RecvTimeoutError::Disconnected) => {
                self.retire();
                Err(Fail::Panic)
            }
            Err(RecvTimeoutError::Timeout) => {
                if let (Some(w), Some(r)) = (self.worker.take(), reservation) {
                    w.abandon(r);
                }
                self.retire();
                Err(Fail::Timeout(deadline))
            }
        }
    }

    /// A call that runs no PostScript: on a loaded movie only, and with a
    /// short deadline.
    fn quick(&mut self, f: impl FnOnce(&mut Movie) + Send + 'static) -> i32 {
        if !self.loaded {
            return 0;
        }
        match self.call(Some(QUICK), move |slot, _| {
            if let Some(m) = slot.movie.as_mut() {
                f(m);
            }
        }) {
            Ok(()) => 0,
            Err(fail) => {
                let (json, text) = fail.json();
                self.set_error(&json, &text);
                1
            }
        }
    }

    /// Whether a render at `time` would draw the picture of the last one:
    /// 1 or 0, and 0 whenever it cannot tell.
    fn unchanged(&mut self, time: f64) -> i32 {
        if self.poisoned.is_some() || !self.loaded || self.pixels.is_empty() {
            return 0;
        }
        match self.call(Some(QUICK), move |slot, _| {
            slot.movie.as_ref().is_some_and(|m| m.unchanged_at(time))
        }) {
            Ok(same) => i32::from(same),
            // Unknown is a render. Busy: nothing was sent, and the render
            // will say so. A worker that did not answer was retired, as any
            // call would retire it: the render then says no movie is loaded.
            Err(_) => 0,
        }
    }

    /// The names of the last frame's hit regions that hold (`x`, `y`), as
    /// a JSON array kept in `hits`; `[]` whenever it cannot tell.
    fn hits(&mut self, x: f64, y: f64) -> *const c_char {
        let names = if self.poisoned.is_some() || !self.loaded || self.pixels.is_empty() {
            Vec::new()
        } else {
            self.call(Some(QUICK), move |slot, _| {
                slot.movie
                    .as_ref()
                    .map(|m| m.hits_at(x, y))
                    .unwrap_or_default()
            })
            .unwrap_or_default()
        };
        let items: Vec<String> = names.iter().map(|n| json_str(n)).collect();
        self.hits = cstring(&format!("[{}]", items.join(",")));
        self.hits.as_ptr()
    }

    fn load(&mut self, source: String, opts: PsanimOptions) -> i32 {
        let timeout = timeout_of(opts.timeout_ms);
        self.timeout = timeout;
        self.premultiplied = opts.premultiplied != 0;
        self.poisoned = None;
        self.last_steps = 0;
        self.reads = CString::default();
        self.sounds = no_sounds();
        self.pixels = Vec::new();
        self.size = (0, 0);
        self.meta = CString::default();
        let params = std::mem::take(&mut self.params);
        let scale = if opts.scale > 0.0 {
            Scale::Factor(opts.scale)
        } else if opts.width > 0 {
            Scale::Width(opts.width)
        } else if opts.height > 0 {
            Scale::Height(opts.height)
        } else {
            Scale::Factor(1.0)
        };
        let mut limits = Limits::none();
        if opts.max_steps >= 1.0 {
            limits = limits.with_max_steps(opts.max_steps as u64);
        }
        if let Some(t) = timeout {
            limits = limits.with_max_time(t);
        }
        let result = self.call(timeout, move |slot, interrupt| {
            // The movie before goes first, on this thread.
            if let Some(old) = slot.movie.take() {
                drop_quietly(old);
            }
            let options = Options {
                params,
                scale,
                budget: Budget {
                    setup: limits,
                    frame: limits,
                },
                // Only the interpreter's built-in libraries, as in the
                // browser: no file on disk.
                read_roots: Some(Vec::new()),
                interrupt: Some(interrupt.clone()),
                clock: Some(clock),
                ..Options::default()
            };
            match Movie::load(&source, &options) {
                Ok(movie) => {
                    let meta = movie.meta().to_json().to_string();
                    slot.movie = Some(movie);
                    Ok(meta)
                }
                Err(e) => Err((e.to_json().to_string(), e.to_string(), e.kind == "panic")),
            }
        });
        match result {
            Ok(Ok(meta)) => {
                self.loaded = true;
                self.meta = cstring(&meta);
                self.clear_error();
                0
            }
            Ok(Err((json, text, panicked))) => {
                self.loaded = false;
                if panicked {
                    // A fresh thread for the next load.
                    self.retire();
                }
                self.set_error(&json, &text);
                1
            }
            Err(fail) => {
                // Not loaded: refused (busy), abandoned or panicked. A
                // refused load never reached the worker, so the movie
                // before is still there: retire the worker, which drops
                // it on its own thread, so no movie is left behind.
                self.retire();
                let (json, text) = fail.json();
                self.set_error(&json, &text);
                1
            }
        }
    }

    fn render(&mut self, time: f64) -> i32 {
        // Steps belong to the frame tried now, even if no answer comes (a
        // refused render, a poisoned movie, no movie).
        self.last_steps = 0;
        self.reads = CString::default();
        self.sounds = no_sounds();
        if let Some((json, text)) = self.poisoned.clone() {
            self.set_error(&json, &text);
            return 1;
        }
        if !self.loaded {
            let msg = "no movie is loaded";
            self.set_error(&err_json("nomovie", msg), msg);
            return 1;
        }
        let premultiplied = self.premultiplied;
        let result = self.call(self.timeout, move |slot, _| {
            let Some(movie) = slot.movie.as_mut() else {
                let msg = "no movie is loaded";
                return (
                    Err((err_json("nomovie", msg), msg.to_string(), false)),
                    0,
                    String::new(),
                    String::new(),
                );
            };
            let result = match movie.render_at(time) {
                Ok(frame) => {
                    let pixels = if premultiplied {
                        frame.premultiplied.to_vec()
                    } else {
                        frame.to_rgba8()
                    };
                    Ok(((frame.width, frame.height), pixels))
                }
                Err(e) => Err((e.to_json().to_string(), e.to_string(), e.kind == "panic")),
            };
            let steps = movie.last_frame_steps();
            let reads = if result.is_ok() {
                movie
                    .last_frame_reads()
                    .map(|r| reads_json(&r))
                    .unwrap_or_default()
            } else {
                String::new()
            };
            // A failed frame leaves its ticks' sounds in the movie, for the
            // next frame that draws.
            let sounds = if result.is_ok() {
                movie.take_sounds().list_json()
            } else {
                String::new()
            };
            if movie.poisoned().is_some()
                && let Some(m) = slot.movie.take()
            {
                // Never touched again, not even dropped.
                std::mem::forget(m);
            }
            (result, steps, reads, sounds)
        });
        // The steps of the frame just tried, whether or not it drew.
        if let Ok((_, steps, reads, sounds)) = &result {
            self.last_steps = *steps;
            self.reads = cstring(reads);
            if !sounds.is_empty() {
                self.sounds = cstring(sounds);
            }
        }
        match result.map(|(r, _, _, _)| r) {
            Ok(Ok((size, pixels))) => {
                self.size = size;
                self.pixels = pixels;
                self.clear_error();
                0
            }
            Ok(Err((json, text, panicked))) => {
                if panicked {
                    self.retire();
                    self.poisoned = Some((json.clone(), text.clone()));
                }
                self.set_error(&json, &text);
                1
            }
            Err(fail) => {
                let (json, text) = fail.json();
                if matches!(fail, Fail::Panic) {
                    self.poisoned = Some((json.clone(), text.clone()));
                }
                self.set_error(&json, &text);
                1
            }
        }
    }
}

/// Why a call was refused at [`MAX_BUSY_THREADS`].
fn busy_message() -> String {
    format!(
        "{MAX_BUSY_THREADS} worker threads are busy or abandoned past their budget \
         ({} abandoned and still running); this call was not run, try it again later",
        STUCK.load(Ordering::SeqCst)
    )
}

/// The budget for `timeout_ms`: 0 (or not a number) for the default,
/// below 0, infinite or past any real deadline for none.
fn timeout_of(ms: f64) -> Option<Duration> {
    if ms.is_nan() || ms == 0.0 {
        Some(DEFAULT_TIMEOUT)
    } else if ms < 0.0 {
        None
    } else {
        Duration::try_from_secs_f64(ms / 1000.0)
            .ok()
            .filter(|d| *d < Duration::from_secs(1 << 40))
    }
}

/// Seconds since the first call: the clock the engine times a program's
/// code before `animation` with.
fn clock() -> f64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// Run an exported function's body, so that no panic crosses the boundary.
fn guard<R>(fallback: R, f: impl FnOnce() -> R) -> R {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

/// Run the body of an exported function that returns a status on a
/// handle: a panic becomes status 1 with an error of kind `panic`.
fn status(m: &PsanimMovie, f: impl FnOnce(&mut Inner) -> i32) -> i32 {
    match catch_unwind(AssertUnwindSafe(|| {
        let mut inner = m.lock();
        let r = f(&mut inner);
        if r == 0 {
            inner.clear_error();
        }
        r
    })) {
        Ok(r) => r,
        Err(_) => {
            let _ = catch_unwind(AssertUnwindSafe(|| {
                let msg = "the library panicked in this call";
                m.lock().set_error(&err_json("panic", msg), msg);
            }));
            1
        }
    }
}

/// Read a NUL-terminated UTF-8 string from the host.
///
/// # Safety
/// `p` must be null or point to a NUL-terminated string.
unsafe fn arg<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        return None;
    }
    // SAFETY: the caller's contract.
    unsafe { CStr::from_ptr(p) }.to_str().ok()
}

/// The handle behind a pointer from [`psanim_new`].
///
/// # Safety
/// `h` must be null or a live handle from [`psanim_new`].
unsafe fn handle<'a>(h: *mut PsanimMovie) -> Option<&'a PsanimMovie> {
    // SAFETY: the caller's contract.
    unsafe { h.as_ref() }
}

fn bad_argument(inner: &mut Inner, what: &str) -> i32 {
    let msg = format!("{what} is null or not UTF-8");
    inner.set_error(&err_json("argument", &msg), &msg);
    1
}

/// The library's version, as a static string.
#[unsafe(no_mangle)]
pub extern "C" fn psanim_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

/// A new handle with no movie loaded, or null if no thread could be
/// started. Free it with [`psanim_close`].
#[unsafe(no_mangle)]
pub extern "C" fn psanim_new() -> *mut PsanimMovie {
    guard(std::ptr::null_mut(), || {
        let mut inner = Inner::new();
        match Worker::spawn() {
            Some(w) => inner.worker = Some(w),
            None => return std::ptr::null_mut(),
        }
        Box::into_raw(Box::new(PsanimMovie {
            inner: Mutex::new(inner),
        }))
    })
}

/// Drop the handle's movie and the handle. The worker thread ends on its
/// own; this does not wait for it past a short deadline.
///
/// # Safety
/// `h` must be null or a live handle from [`psanim_new`], not used after.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_close(h: *mut PsanimMovie) {
    if h.is_null() {
        return;
    }
    guard((), || {
        // SAFETY: the caller's contract: a handle from `psanim_new`.
        let b = unsafe { Box::from_raw(h) };
        let mut inner = b.lock();
        if inner.loaded {
            let _ = inner.call(Some(QUICK), |slot, _| {
                if let Some(m) = slot.movie.take() {
                    drop_quietly(m);
                }
            });
        }
        inner.retire();
    });
}

/// Give the next load a value for the program's `/name default param`:
/// a number if it parses as one, else text (never a PostScript literal,
/// as `--param` reads `[1 2]`). The values apply to one load.
///
/// # Safety
/// `h` must be a live handle; `name` and `value` NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_param(
    h: *mut PsanimMovie,
    name: *const c_char,
    value: *const c_char,
) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        match unsafe { (arg(name), arg(value)) } {
            (Some(n), Some(v)) => {
                inner.params.insert(n.to_string(), Param::parse(v));
                0
            }
            _ => bad_argument(inner, "a parameter's name or value"),
        }
    })
}

/// Give the next load a value for the program's `/name default param` as
/// JSON: an array is an array, an object a dictionary with name keys, a
/// string text (never a name), an integer an integer. Nothing in it is
/// run. Returns 0, or 1 with the error (kind `param`) in [`psanim_error`];
/// a failure also drops the values given so far for that load.
///
/// # Safety
/// `h` must be a live handle; `name` and `json` NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_param_json(
    h: *mut PsanimMovie,
    name: *const c_char,
    json: *const c_char,
) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        match unsafe { (arg(name), arg(json)) } {
            (Some(n), Some(v)) => match Param::from_json(v) {
                Ok(p) => {
                    inner.params.insert(n.to_string(), p);
                    0
                }
                Err(e) => {
                    inner.params.clear();
                    let msg = format!("parameter {n}: {e}");
                    inner.set_error(&err_json("param", &msg), &msg);
                    1
                }
            },
            _ => bad_argument(inner, "a parameter's name or value"),
        }
    })
}

/// Load a program, replacing the handle's movie. `opts` may be null for
/// the defaults. Returns 0, or 1 with the error in [`psanim_error`].
///
/// # Safety
/// `h` must be a live handle; `source` a NUL-terminated string; `opts`
/// null or a valid `psanim_options`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_load(
    h: *mut PsanimMovie,
    source: *const c_char,
    opts: *const PsanimOptions,
) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        let opts = unsafe { opts.as_ref() }.copied().unwrap_or_default();
        // SAFETY: the caller's contract.
        match unsafe { arg(source) } {
            Some(src) => inner.load(src.to_string(), opts),
            None => bad_argument(inner, "the source"),
        }
    })
}

/// Load the catalog entry `name` (`clock-digital`, `spinner`, ...) as the
/// handle's movie, as [`psanim_load`] loads a source.
///
/// # Safety
/// As [`psanim_load`], with `name` a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_load_entry(
    h: *mut PsanimMovie,
    name: *const c_char,
    opts: *const PsanimOptions,
) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        let opts = unsafe { opts.as_ref() }.copied().unwrap_or_default();
        // SAFETY: the caller's contract.
        let Some(name) = (unsafe { arg(name) }) else {
            return bad_argument(inner, "the entry name");
        };
        match psanim::catalog::source(name) {
            Some(src) => inner.load(src.to_string(), opts),
            None => {
                inner.params.clear();
                let msg = format!("no catalog entry is named {name}");
                inner.set_error(&err_json("nocatalog", &msg), &msg);
                1
            }
        }
    })
}

/// Drop the handle's movie and its pixels. The handle stays usable.
///
/// # Safety
/// `h` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_unload(h: *mut PsanimMovie) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        inner.pixels = Vec::new();
        inner.size = (0, 0);
        inner.poisoned = None;
        inner.last_steps = 0;
        inner.reads = CString::default();
        inner.sounds = no_sounds();
        inner.meta = CString::default();
        if !inner.loaded {
            return 0;
        }
        match inner.call(Some(QUICK), |slot, _| {
            if let Some(m) = slot.movie.take() {
                drop_quietly(m);
            }
        }) {
            Ok(()) => {
                inner.loaded = false;
                0
            }
            Err(Fail::Busy) => {
                // Not sent: retire the idle worker instead, which drops
                // the movie on its own thread as it ends.
                inner.retire();
                0
            }
            Err(fail) => {
                // Abandoned or panicked: the worker is already retired.
                inner.retire();
                let (json, text) = fail.json();
                inner.set_error(&json, &text);
                1
            }
        }
    })
}

/// Render the moment `time` seconds in. Returns 0, after which
/// [`psanim_pixels`] holds `width * height * 4` bytes of RGBA; or 1 with
/// the error in [`psanim_error`].
///
/// # Safety
/// `h` must be a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_render(h: *mut PsanimMovie, time: f64) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| inner.render(time))
}

/// 1 when rendering the moment `time` now, with the signals and events as
/// they are, would draw exactly the picture [`psanim_pixels`] holds from
/// the last render, so a host can keep it and skip the frame; 0 when it
/// would not or the library cannot tell (nothing rendered yet, the last
/// render failed, a poisoned movie, a busy worker); -1 for a null handle.
/// It runs no PostScript and leaves the error strings alone. See
/// `psanim::Movie::unchanged_at`: the engine records which time words,
/// signals and events each frame read.
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_unchanged(h: *mut PsanimMovie, time: f64) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    guard(0, || m.lock().unchanged(time))
}

/// The names of the hit regions (`hitregion` in the movie) of the frame
/// [`psanim_pixels`] holds that contain the point (`x`, `y`), as a JSON
/// array of strings, topmost (last tagged) first, each once: `["ok"]`.
/// The point is in canvas units with y up, the space of the `mousex` and
/// `mousey` signals (a host turns its click into it as it does its
/// pointer). `[]` when none holds it, before the first render, after a
/// failed one, for a poisoned movie or a busy worker, and for a null
/// handle. It runs no PostScript and leaves the error strings alone. See
/// `psanim::Movie::hits_at`. Valid until the next call to this function
/// on the handle, or its close.
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_hits(h: *mut PsanimMovie, x: f64, y: f64) -> *const c_char {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(c"[]".as_ptr(), |m| {
        guard(c"[]".as_ptr(), || m.lock().hits(x, y))
    })
}

/// Set the signal `name` for the frames rendered from now on.
///
/// # Safety
/// `h` must be a live handle; `name` a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_set_signal(
    h: *mut PsanimMovie,
    name: *const c_char,
    value: f64,
) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        let Some(name) = (unsafe { arg(name) }).map(str::to_string) else {
            return bad_argument(inner, "the signal name");
        };
        inner.quick(move |movie| movie.set_signal(&name, value))
    })
}

/// Set the text signal `name`, read by the program with
/// `/name (default) textsignal`, for the frames rendered from now on:
/// UTF-8, cut to at most 256 bytes at a character's boundary, and only
/// ever data to the program. A null `text` forgets it, so the word gives
/// its default (`psanim::Movie::set_text`).
///
/// # Safety
/// `h` must be a live handle; `name` a NUL-terminated string; `text` null
/// or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_set_text(
    h: *mut PsanimMovie,
    name: *const c_char,
    text: *const c_char,
) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        let Some(name) = (unsafe { arg(name) }).map(str::to_string) else {
            return bad_argument(inner, "the text signal's name");
        };
        let text = if text.is_null() {
            None
        } else {
            // SAFETY: the caller's contract.
            let Some(t) = (unsafe { arg(text) }) else {
                return bad_argument(inner, "the text");
            };
            Some(psanim::Signals::cut_text(t).to_string())
        };
        inner.quick(move |movie| movie.set_text(&name, text.as_deref()))
    })
}

/// Add a reading of signal `name` taken at movie time `t`, keeping the
/// earlier ones (`signalago`, `signalseries`).
///
/// # Safety
/// `h` must be a live handle; `name` a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_record_signal(
    h: *mut PsanimMovie,
    name: *const c_char,
    t: f64,
    value: f64,
) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        let Some(name) = (unsafe { arg(name) }).map(str::to_string) else {
            return bad_argument(inner, "the signal name");
        };
        inner.quick(move |movie| movie.record_signal(&name, t, value))
    })
}

/// The most members one bank call sets: what `signalbank` reads at most.
const MAX_BANK: usize = 1024;

/// Copy a bank's values, or say why they cannot be read.
///
/// # Safety
/// `values` must be null or point to `n` readable doubles.
unsafe fn bank_values(values: *const f64, n: usize) -> Result<Vec<f64>, String> {
    if n > MAX_BANK {
        return Err(format!("a bank has at most {MAX_BANK} values, not {n}"));
    }
    if n == 0 {
        return Ok(Vec::new());
    }
    if values.is_null() {
        return Err("the bank's values are null".into());
    }
    // SAFETY: the caller's contract: `n` readable doubles.
    Ok(unsafe { std::slice::from_raw_parts(values, n) }.to_vec())
}

/// Set a bank of signals in one call: `values[k]` becomes the signal
/// `prefix.k` (`psanim::Movie::set_signal_bank`), read by the program with
/// `/prefix n signalbank`: the audio bands are the bank `audio.band`.
/// `n` is at most 1024.
///
/// # Safety
/// `h` must be a live handle; `prefix` a NUL-terminated string; `values`
/// null with `n` 0, or `n` readable doubles.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_set_signal_bank(
    h: *mut PsanimMovie,
    prefix: *const c_char,
    values: *const f64,
    n: usize,
) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        let Some(prefix) = (unsafe { arg(prefix) }).map(str::to_string) else {
            return bad_argument(inner, "the bank's prefix");
        };
        // SAFETY: the caller's contract.
        let values = match unsafe { bank_values(values, n) } {
            Ok(v) => v,
            Err(msg) => {
                inner.set_error(&err_json("argument", &msg), &msg);
                return 1;
            }
        };
        inner.quick(move |movie| movie.set_signal_bank(&prefix, &values))
    })
}

/// Record a reading of a bank of signals taken at movie time `t`:
/// `values[k]` is added to the signal `prefix.k`, keeping the earlier
/// readings (`psanim::Movie::record_signal_bank`). `n` is at most 1024.
///
/// # Safety
/// `h` must be a live handle; `prefix` a NUL-terminated string; `values`
/// null with `n` 0, or `n` readable doubles.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_record_signal_bank(
    h: *mut PsanimMovie,
    prefix: *const c_char,
    t: f64,
    values: *const f64,
    n: usize,
) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        let Some(prefix) = (unsafe { arg(prefix) }).map(str::to_string) else {
            return bad_argument(inner, "the bank's prefix");
        };
        // SAFETY: the caller's contract.
        let values = match unsafe { bank_values(values, n) } {
            Ok(v) => v,
            Err(msg) => {
                inner.set_error(&err_json("argument", &msg), &msg);
                return 1;
            }
        };
        inner.quick(move |movie| movie.record_signal_bank(&prefix, t, &values))
    })
}

/// Add an event at movie time `t` to the track `name`, for the program's
/// `sinceevent` and `eventcount`: a click, a key.
///
/// # Safety
/// `h` must be a live handle; `name` a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_event(h: *mut PsanimMovie, name: *const c_char, t: f64) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        let Some(name) = (unsafe { arg(name) }).map(str::to_string) else {
            return bad_argument(inner, "the event name");
        };
        inner.quick(move |movie| movie.push_event(&name, t))
    })
}

/// Forget the events of the track `name` (a looping host's clock wrapped).
///
/// # Safety
/// `h` must be a live handle; `name` a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_clear_events(h: *mut PsanimMovie, name: *const c_char) -> i32 {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return -1;
    };
    status(m, |inner| {
        // SAFETY: the caller's contract.
        let Some(name) = (unsafe { arg(name) }).map(str::to_string) else {
            return bad_argument(inner, "the event name");
        };
        inner.quick(move |movie| movie.clear_events(&name))
    })
}

/// The last rendered frame's width in pixels (0 before one).
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_width(h: *mut PsanimMovie) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(0, |m| guard(0, || m.lock().size.0))
}

/// The last rendered frame's height in pixels (0 before one).
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_height(h: *mut PsanimMovie) -> u32 {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(0, |m| guard(0, || m.lock().size.1))
}

/// The last rendered frame's pixels, `width * height * 4` bytes of RGBA
/// (straight unless the load asked for premultiplied), rows top to
/// bottom; null before the first frame. `len` (if not null) gets the byte
/// count. A failed render keeps the last good frame. Valid until the next
/// load, render, unload or close.
///
/// # Safety
/// `h` must be null or a live handle; `len` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_pixels(h: *mut PsanimMovie, len: *mut usize) -> *const u8 {
    // SAFETY: the caller's contract.
    let (ptr, n) = unsafe { handle(h) }.map_or((std::ptr::null(), 0), |m| {
        guard((std::ptr::null(), 0), || {
            let inner = m.lock();
            match inner.pixels.len() {
                0 => (std::ptr::null(), 0),
                n => (inner.pixels.as_ptr(), n),
            }
        })
    });
    if !len.is_null() {
        // SAFETY: the caller's contract.
        unsafe { *len = n };
    }
    ptr
}

/// Copy the last rendered frame's pixels into `buf` if `cap` bytes hold
/// them. Returns the frame's byte count either way.
///
/// # Safety
/// `h` must be null or a live handle; `buf` null or `cap` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_copy_pixels(
    h: *mut PsanimMovie,
    buf: *mut u8,
    cap: usize,
) -> usize {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return 0;
    };
    guard(0, || {
        let inner = m.lock();
        let n = inner.pixels.len();
        if !buf.is_null() && cap >= n {
            // SAFETY: the caller's contract: `cap >= n` writable bytes.
            unsafe { std::ptr::copy_nonoverlapping(inner.pixels.as_ptr(), buf, n) };
        }
        n
    })
}

/// The loaded movie's metadata as JSON (`psanim info --json`'s `movie`);
/// empty when none is loaded. Valid until the next load, unload or close.
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_meta(h: *mut PsanimMovie) -> *const c_char {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(c"".as_ptr(), |m| {
        guard(c"".as_ptr(), || m.lock().meta.as_ptr())
    })
}

/// The last error as JSON (`phase`, `kind`, `message`, ...); empty after a
/// success. Valid until the next call that returns a status.
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_error(h: *mut PsanimMovie) -> *const c_char {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(c"".as_ptr(), |m| {
        guard(c"".as_ptr(), || m.lock().error.as_ptr())
    })
}

/// The last error as the text the command-line tool prints.
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_error_text(h: *mut PsanimMovie) -> *const c_char {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(c"".as_ptr(), |m| {
        guard(c"".as_ptr(), || m.lock().error_text.as_ptr())
    })
}

/// What the program printed (`=`, `==`, `print`, `pstack`) since the last
/// call, at most 64 KB. Valid until the next `psanim_output` or close.
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_output(h: *mut PsanimMovie) -> *const c_char {
    // SAFETY: the caller's contract.
    let Some(m) = (unsafe { handle(h) }) else {
        return c"".as_ptr();
    };
    guard(c"".as_ptr(), || {
        let mut inner = m.lock();
        let text = if inner.loaded {
            inner
                .call(Some(QUICK), |slot, _| {
                    slot.movie
                        .as_mut()
                        .map(|m| m.take_output())
                        .unwrap_or_default()
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        inner.output = cstring(&text);
        inner.output.as_ptr()
    })
}

/// Interpreter steps the last frame took (when a step cap is set).
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_last_steps(h: *mut PsanimMovie) -> f64 {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(0.0, |m| guard(0.0, || m.lock().last_steps as f64))
}

/// What the last frame drawn read of its inputs, as JSON:
/// `{"time":bool,"signals":[names],"events":[names],"complete":bool}`
/// (`Movie::last_frame_reads`). Empty when the last render drew nothing
/// (none yet, a failed or refused one, after a load or unload). Valid
/// until the next render, load, unload or close.
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_frame_reads(h: *mut PsanimMovie) -> *const c_char {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(c"".as_ptr(), |m| {
        guard(c"".as_ptr(), || m.lock().reads.as_ptr())
    })
}

/// The sounds the last frame drawn made (`sound` in a simulation's `step`
/// or a persistent movie's scene), oldest first, as a JSON array:
/// `[{"t":0.5,"name":"thud","opts":{"Gain":0.5},"catchup":false}]`
/// (`Movie::take_sounds`). `[]` when the last render drew nothing (none
/// yet, a failed or refused one, after a load or unload): a failed frame
/// leaves its ticks' sounds for the next frame that draws. Valid until the
/// next render, load, unload or close.
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_sounds(h: *mut PsanimMovie) -> *const c_char {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(c"[]".as_ptr(), |m| {
        guard(c"[]".as_ptr(), || m.lock().sounds.as_ptr())
    })
}

/// 1 if the handle's movie was stopped by a panic in the engine (every
/// render returns that error until the next load), else 0.
///
/// # Safety
/// `h` must be null or a live handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_poisoned(h: *mut PsanimMovie) -> i32 {
    // SAFETY: the caller's contract.
    unsafe { handle(h) }.map_or(0, |m| guard(0, || i32::from(m.lock().poisoned.is_some())))
}

/// Abandoned worker threads still running: calls that ran past their
/// budget in work nothing could stop. They count towards
/// [`MAX_BUSY_THREADS`] until they end.
#[unsafe(no_mangle)]
pub extern "C" fn psanim_stuck_threads() -> usize {
    STUCK.load(Ordering::SeqCst)
}

/// The catalog's entry names, one per line. A static string.
#[unsafe(no_mangle)]
pub extern "C" fn psanim_catalog_names() -> *const c_char {
    static NAMES: OnceLock<CString> = OnceLock::new();
    guard(c"".as_ptr(), || {
        NAMES
            .get_or_init(|| {
                cstring(
                    &psanim::CATALOG
                        .iter()
                        .map(|e| e.0)
                        .collect::<Vec<_>>()
                        .join("\n"),
                )
            })
            .as_ptr()
    })
}

/// The source of the catalog entry `name`, a static string; null when
/// there is no such entry.
///
/// # Safety
/// `name` must be null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_catalog_source(name: *const c_char) -> *const c_char {
    static SOURCES: OnceLock<Vec<(&'static str, CString)>> = OnceLock::new();
    guard(std::ptr::null(), || {
        // SAFETY: the caller's contract.
        let Some(name) = (unsafe { arg(name) }) else {
            return std::ptr::null();
        };
        SOURCES
            .get_or_init(|| {
                psanim::CATALOG
                    .iter()
                    .map(|e| (e.0, cstring(e.1)))
                    .collect()
            })
            .iter()
            .find(|e| e.0 == name)
            .map_or(std::ptr::null(), |e| e.1.as_ptr())
    })
}

/// The built-in voices' names, one per line. A static string.
#[unsafe(no_mangle)]
pub extern "C" fn psanim_voice_names() -> *const c_char {
    static NAMES: OnceLock<CString> = OnceLock::new();
    guard(c"".as_ptr(), || {
        NAMES
            .get_or_init(|| cstring(&psanim::voice::names().collect::<Vec<_>>().join("\n")))
            .as_ptr()
    })
}

thread_local! {
    /// Why the last [`psanim_voice`] on this thread failed; empty after a
    /// success.
    static VOICE_ERROR: std::cell::RefCell<CString> = std::cell::RefCell::new(CString::default());
}

fn set_voice_error(message: &str) {
    VOICE_ERROR.with(|e| *e.borrow_mut() = cstring(message));
}

/// The samples of the built-in voice `name` (`psanim::voice::render`):
/// mono `float`s from -1 to 1 at `rate` samples a second, the sound
/// starting at the first sample, the same to the bit on every platform
/// and in the browser build. `opts_json` is null, empty, or a JSON object
/// (`{"Gain":0.5,"Pitch":660}`; keys `Gain`, `Pitch`, `Length`, `Pan`,
/// `From`, `Hold`, `Seed`). Writes the sample count to `len` and returns a buffer
/// to free with [`psanim_voice_free`]; null on an error (an unknown name, a
/// bad option or rate), with `len` 0 and the reason in
/// [`psanim_voice_error`]. Needs no handle and runs no PostScript.
///
/// # Safety
/// `name` and `opts_json` must be null or NUL-terminated strings; `len`
/// null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_voice(
    name: *const c_char,
    opts_json: *const c_char,
    rate: u32,
    len: *mut usize,
) -> *mut f32 {
    // SAFETY: the caller's contract.
    if let Some(len) = unsafe { len.as_mut() } {
        *len = 0;
    }
    let made = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the caller's contract.
        let Some(name) = (unsafe { arg(name) }) else {
            return Err("the voice name is null or not UTF-8".to_string());
        };
        let opts = if opts_json.is_null() {
            ""
        } else {
            // SAFETY: the caller's contract.
            unsafe { arg(opts_json) }.ok_or("the voice options are not UTF-8")?
        };
        psanim::voice::render_json(name, opts, rate).map_err(|e| e.message)
    }));
    match made {
        Ok(Ok(samples)) => {
            set_voice_error("");
            let samples = samples.into_boxed_slice();
            // SAFETY: the caller's contract.
            if let Some(len) = unsafe { len.as_mut() } {
                *len = samples.len();
            }
            Box::into_raw(samples).cast()
        }
        Ok(Err(message)) => {
            set_voice_error(&message);
            std::ptr::null_mut()
        }
        Err(_) => {
            set_voice_error("panic while making the voice");
            std::ptr::null_mut()
        }
    }
}

/// Free a buffer from [`psanim_voice`]; `len` is the count it wrote. Null
/// is ignored.
///
/// # Safety
/// `samples` must be null or a buffer from [`psanim_voice`] with its
/// `len`, not freed before.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn psanim_voice_free(samples: *mut f32, len: usize) {
    if !samples.is_null() {
        // SAFETY: the caller's contract: the boxed slice psanim_voice made.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(samples, len)) });
    }
}

/// Why the last [`psanim_voice`] on this thread returned null; empty after
/// one that succeeded. Valid until the next `psanim_voice` on this thread.
#[unsafe(no_mangle)]
pub extern "C" fn psanim_voice_error() -> *const c_char {
    guard(c"".as_ptr(), || VOICE_ERROR.with(|e| e.borrow().as_ptr()))
}

/// For this crate's tests in a process of their own (`tests/busy.rs`).
/// Compiled only with the `testing` feature, which the crate's own tests
/// turn on (a dev-dependency on itself): a normal build has none of it.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub mod testing {
    use super::*;

    /// A gate stuck jobs wait at until the test opens it.
    #[derive(Default)]
    pub struct Gate {
        open: Mutex<bool>,
        cv: std::sync::Condvar,
    }

    impl Gate {
        pub fn open(&self) {
            *self.open.lock().unwrap() = true;
            self.cv.notify_all();
        }

        fn wait(&self) {
            let mut open = self.open.lock().unwrap();
            while !*open {
                open = self.cv.wait(open).unwrap();
            }
        }
    }

    /// Worker threads started in this process so far.
    pub fn workers_started() -> usize {
        super::STARTED.load(Ordering::SeqCst)
    }

    /// Run on the worker of `h` a job that waits at `gate`, under
    /// `deadline`: `"ok"`, `"timeout"` (abandoned), `"busy"` (refused) or
    /// `"other"`.
    ///
    /// # Safety
    /// `h` must be a live handle.
    pub unsafe fn stall(h: *mut PsanimMovie, deadline: Duration, gate: Arc<Gate>) -> &'static str {
        // SAFETY: the caller's contract.
        let m = unsafe { handle(h) }.expect("a live handle");
        match m.lock().call(Some(deadline), move |_, _| gate.wait()) {
            Ok(()) => "ok",
            Err(Fail::Timeout(_)) => "timeout",
            Err(Fail::Busy) => "busy",
            Err(_) => "other",
        }
    }
}

#[cfg(test)]
mod tests;
