//! One version of the film `psanim watch` shows: loaded on a thread of its
//! own, then drawn a frame at a time as the page asks. A save makes a new
//! one, and retires this one whatever it is doing.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use psanim::{Meta, Mode, Movie, Options, Scale, raster};
use serde_json::{Value, json};

use super::files::{Sig, sign};
use super::lock;
use super::steps::{Making, Steps};
use crate::Fail;

/// The preview's longest side, in pixels, when no size is asked for: a
/// frame of it is at most 3.7 MB, which a page takes in 2 to 3 ms.
const LONGEST: f64 = 960.0;

/// The most threads drawing one film: a browser opens six connections to a
/// server, and the event stream and the sound take one each.
pub const MOST_WORKERS: usize = 4;

/// The most frames waiting to be drawn.
const MOST_WAITING: usize = 64;

/// The stop flag of a film, from before it is loaded: the engine polls
/// `interrupt`, so a program that never ends is stopped too.
#[derive(Default)]
pub struct Stop {
    interrupt: Arc<AtomicBool>,
    retired: AtomicBool,
}

impl Stop {
    /// End the film, whatever its threads are doing.
    pub fn retire(&self) {
        self.retired.store(true, Ordering::SeqCst);
        self.interrupt.store(true, Ordering::SeqCst);
    }

    pub fn is_retired(&self) -> bool {
        self.retired.load(Ordering::SeqCst)
    }

    /// Stop the frame being drawn, and go on.
    fn interrupt_frame(&self) {
        self.interrupt.store(true, Ordering::SeqCst);
    }

    /// Take the frame's interrupt back, unless the film is retired. The
    /// order matters: a retirement in between is seen by the check.
    fn go_on(&self) -> bool {
        self.interrupt.store(false, Ordering::SeqCst);
        if self.is_retired() {
            // Raised again: another thread may be in a frame that never ends.
            self.interrupt.store(true, Ordering::SeqCst);
        }
        !self.is_retired()
    }
}

/// What a frame came out as.
pub enum Drawn {
    /// Its facts, and its pixels: opaque RGBA, rows top to bottom.
    Picture(Value, Vec<u8>),
    /// The program failed in it.
    Failed(Value),
    /// None: another frame is wanted more, or a newer version is shown.
    Stale,
}

/// What a film was made from besides its text, and shares with the sound.
pub struct Made {
    /// The files the program names, as they were when it was loaded.
    pub files: Vec<(PathBuf, Sig)>,
    /// Held while a sound is made.
    pub sounding: Arc<Mutex<()>>,
    /// What the step's sounds are made with, if they are to be.
    pub steps: Option<Making>,
}

struct Job {
    index: u64,
    reply: Sender<Drawn>,
}

#[derive(Default)]
struct Queue {
    waiting: VecDeque<Job>,
    /// The frame being drawn, of a film with one thread.
    drawing: Option<u64>,
    /// Threads started besides the one that loaded the film.
    helpers: usize,
}

pub struct Film {
    pub gen_: u64,
    pub meta: Meta,
    /// What `check` would say of the program that costs nothing to know.
    pub warnings: Vec<String>,
    /// What setup printed.
    pub printed: String,
    pub load_ms: f64,
    source: Arc<str>,
    options: Options,
    made: Made,
    pub stop: Arc<Stop>,
    queue: Mutex<Queue>,
    wake: Condvar,
    most_workers: usize,
}

/// `options` at the size the preview is drawn: as asked, else the film's
/// own size made to fit [`LONGEST`].
fn fit(meta: &Meta) -> Scale {
    let longest = f64::from(meta.width.max(meta.height));
    Scale::Factor((LONGEST / longest).min(1.0))
}

/// Load the program. `sized` says a size was asked for; without one the
/// film's canvas decides, which only its first load has to find out:
/// `guess` is the scale the last version came out at.
pub fn load(
    source: &str,
    mut options: Options,
    sized: bool,
    guess: &Mutex<Option<Scale>>,
    stop: &Stop,
) -> Result<(Movie, Options), Fail> {
    options.interrupt = Some(stop.interrupt.clone());
    if sized {
        let movie = Movie::load(source, &options)?;
        return Ok((movie, options));
    }
    options.scale = lock(guess).unwrap_or(Scale::Factor(1.0));
    let mut movie = Movie::load(source, &options)?;
    let want = fit(movie.meta());
    if want != options.scale {
        options.scale = want;
        movie = Movie::load(source, &options)?;
        *lock(guess) = Some(want);
    }
    Ok((movie, options))
}

impl Film {
    pub fn new(
        gen_: u64,
        movie: &mut Movie,
        source: Arc<str>,
        options: Options,
        made: Made,
        stop: Arc<Stop>,
        threads: usize,
    ) -> Film {
        let meta = movie.meta().clone();
        let mut warnings = movie.setup_warnings();
        warnings.extend(meta.preamble_warning());
        if !meta.shadowed.is_empty() {
            warnings.push(crate::shadowed_warning(&meta));
        }
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let most_workers = match (meta.mode, threads) {
            (Mode::Pure, 0) => cores.saturating_sub(1).clamp(1, MOST_WORKERS),
            (Mode::Pure, n) => n.min(MOST_WORKERS),
            // Each frame follows from the one before: one thread, in order.
            _ => 1,
        };
        Film {
            gen_,
            warnings,
            printed: movie.take_printed().text,
            load_ms: 0.0,
            source,
            options,
            made,
            stop,
            queue: Mutex::default(),
            wake: Condvar::new(),
            most_workers,
            meta,
        }
    }

    pub fn to_json(&self) -> Value {
        json!({
            "gen": self.gen_,
            "movie": self.meta.to_json(),
            "warnings": self.warnings,
            "printed": self.printed,
            "load_ms": self.load_ms,
            "workers": self.most_workers,
        })
    }

    pub fn retire(&self) {
        self.stop.retire();
        // Under the lock, so that no worker is between its look at the
        // flag and its wait. What waits is dropped, which its reader sees.
        lock(&self.queue).waiting.clear();
        self.wake.notify_all();
    }

    /// Ask for a frame; its answer comes on the receiver, which is closed
    /// without one when the film is retired. `None` when too many wait.
    ///
    /// `seek`: the page has let go of what it asked for before. A film
    /// that must run its simulation to a late frame is stopped on the way
    /// if an earlier one is wanted now.
    pub fn ask(self: &Arc<Film>, index: u64, seek: bool) -> Option<Receiver<Drawn>> {
        let (reply, answer) = channel();
        let index = index.min(self.meta.frames.saturating_sub(1));
        let mut q = lock(&self.queue);
        if self.stop.is_retired() {
            return Some(answer);
        }
        if seek && self.meta.mode != Mode::Pure {
            while let Some(old) = q.waiting.pop_front() {
                let _ = old.reply.send(Drawn::Stale);
            }
            if q.drawing.is_some_and(|k| index < k) {
                self.stop.interrupt_frame();
            }
        }
        if q.waiting.len() >= MOST_WAITING {
            return None;
        }
        q.waiting.push_back(Job { index, reply });
        // Another thread once frames wait for one: a film that is only
        // being edited, one frame a save, is set up once.
        let backlog = q.waiting.len() > 1 || q.drawing.is_some();
        let more = backlog && q.helpers + 1 < self.most_workers;
        q.helpers += usize::from(more);
        drop(q);
        self.wake.notify_one();
        if more {
            self.add_worker();
        }
        Some(answer)
    }

    fn add_worker(self: &Arc<Film>) {
        let film = self.clone();
        std::thread::spawn(move || {
            // The first thread's movie has loaded and serves. One that
            // cannot load again is left, and so is one that may have read a
            // file saved since: its frames would be of another version.
            let (files, sigs): (Vec<_>, Vec<_>) = film.made.files.iter().cloned().unzip();
            if let Ok(movie) = Movie::load(&film.source, &film.options)
                && sign(&files) == sigs
            {
                film.serve(movie);
            }
        });
    }

    /// Draw what is asked for until the film is retired.
    pub fn serve(&self, mut movie: Movie) {
        let matte = crate::matte(&self.meta);
        let mut steps = (self.made.steps.clone()).map(|m| Steps::new(m, &self.meta));
        loop {
            let job = {
                let mut q = lock(&self.queue);
                loop {
                    if self.stop.is_retired() {
                        return;
                    }
                    if let Some(job) = q.waiting.pop_front() {
                        // A stop meant for the frame before is over.
                        if !self.stop.go_on() {
                            return;
                        }
                        q.drawing = Some(job.index);
                        break job;
                    }
                    q = self.wake.wait(q).unwrap_or_else(|e| e.into_inner());
                }
            };
            let mut drawn = draw(&mut movie, job.index, matte);
            // A memory limit counts the whole process, a sound being made
            // too: a frame it stops is drawn again once that is done.
            if drawn.as_ref().is_err_and(|e| e.limit == Some("memory")) {
                drop(lock(&self.made.sounding));
                let _ = movie.take_printed();
                drawn = draw(&mut movie, job.index, matte);
            }
            // Of a frame that failed too: its ticks may have run.
            let sounds = movie.take_sounds();
            if let Some(s) = &mut steps {
                s.take(sounds);
            }
            let drawn = match drawn {
                Ok((mut facts, pixels)) => {
                    facts["printed"] = json!(movie.take_printed().text);
                    let mut warnings = movie.text_warnings();
                    if let Some(s) = &steps {
                        warnings.extend(s.warnings());
                        facts["sounds"] = s.with(job.index);
                    }
                    facts["warnings"] = json!(warnings);
                    Drawn::Picture(facts, pixels)
                }
                Err(_) if self.stop.is_retired() => return,
                Err(e) if e.kind == "interrupt" => Drawn::Stale,
                Err(e) => {
                    let _ = movie.take_printed();
                    Drawn::Failed(json!({"k": job.index, "error": e.to_json()}))
                }
            };
            lock(&self.queue).drawing = None;
            let _ = job.reply.send(drawn);
        }
    }
}

/// Draw frame `index`: its facts and its pixels.
fn draw(
    movie: &mut Movie,
    index: u64,
    matte: [u8; 3],
) -> Result<(Value, Vec<u8>), Box<psanim::Error>> {
    let started = Instant::now();
    let f = movie.render_frame(index)?;
    let mut pixels = Vec::new();
    raster::flatten_onto(f.premultiplied, matte, &mut pixels);
    let facts = json!({
        "k": index, "t": f.time, "w": f.width, "h": f.height,
        "ms": started.elapsed().as_secs_f64() * 1e3,
    });
    Ok((facts, pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIM: &str = "<< /Size [64 48] /Duration 60 /FPS 10 >> animation\n\
        /s << /n 0 >> def /step { s /n s /n get 1 add put } def\n\
        /scene { 1 0 0 setrgbcolor 0 0 9 9 rectfill } def\n";

    fn film(source: &str) -> (Arc<Film>, std::thread::JoinHandle<()>) {
        let stop = Arc::new(Stop::default());
        let source: Arc<str> = source.into();
        let (tx, rx) = channel();
        let t = std::thread::spawn(move || {
            let (mut m, o) = load(&source, Options::default(), false, &Mutex::new(None), &stop)
                .unwrap_or_else(|f| panic!("{}", crate::failure(&f).1));
            let made = Made {
                files: Vec::new(),
                sounding: Arc::default(),
                steps: None,
            };
            let f = Arc::new(Film::new(1, &mut m, source, o, made, stop, 0));
            tx.send(f.clone()).unwrap();
            f.serve(m);
        });
        (rx.recv().unwrap(), t)
    }

    fn index(d: Drawn) -> u64 {
        match d {
            Drawn::Picture(f, px) => {
                assert_eq!(
                    px.len() as u64,
                    f["w"].as_u64().unwrap() * f["h"].as_u64().unwrap() * 4
                );
                f["k"].as_u64().unwrap()
            }
            Drawn::Failed(e) => panic!("{e}"),
            Drawn::Stale => panic!("stale"),
        }
    }

    #[test]
    fn frames_come_as_asked_and_a_retired_film_ends() {
        let (f, t) = film(SIM);
        let a = f.ask(3, false).unwrap();
        let b = f.ask(4000, false).unwrap();
        assert_eq!(index(a.recv().unwrap()), 3);
        assert_eq!(index(b.recv().unwrap()), 599, "clamped to the last frame");
        f.retire();
        t.join().unwrap();
        assert!(f.ask(0, false).unwrap().recv().is_err(), "retired");
    }

    #[test]
    fn an_earlier_frame_stops_the_run_to_a_late_one() {
        // Each step takes long enough that frame 599 is minutes away.
        let slow = SIM.replace("/step {", "/step { 0 1 3000000 { pop } for");
        let (f, t) = film(&slow);
        let late = f.ask(599, true).unwrap();
        while lock(&f.queue).drawing.is_none() {
            std::thread::yield_now();
        }
        let waiting = f.ask(598, false).unwrap();
        let first = f.ask(0, true).unwrap();
        assert!(matches!(late.recv(), Ok(Drawn::Stale)));
        assert!(matches!(waiting.recv(), Ok(Drawn::Stale)));
        assert_eq!(index(first.recv().unwrap()), 0);
        f.retire();
        t.join().unwrap();
    }

    #[test]
    fn the_preview_fits_its_box_and_is_never_enlarged() {
        for (size, want) in [
            ("1920 1080", (960, 540)),
            ("1080 1920", (540, 960)),
            ("65 5", (65, 5)),
        ] {
            let src = format!("<< /Size [{size}] /Duration 1 >> animation /scene {{ }} def");
            let guess = Mutex::new(None);
            let stop = Stop::default();
            for _ in 0..2 {
                let (m, _) = load(&src, Options::default(), false, &guess, &stop)
                    .unwrap_or_else(|f| panic!("{}", crate::failure(&f).1));
                assert_eq!((m.meta().pixel_width, m.meta().pixel_height), want);
            }
        }
    }
}
