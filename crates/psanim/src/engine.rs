//! The engine: a PostScript program loaded as a movie, and frames out of it.
//!
//! One [`Movie`] owns one interpreter. Loading runs the program's top level
//! once (*setup*) and checkpoints the interpreter's memory with PostScript's
//! own `save`. Every frame after that starts by rolling back to a
//! checkpoint, so a frame is a function of its time and nothing else: frame
//! 300 rendered cold is the same pixels as frame 300 rendered after frames
//! 0 to 299. Stateful movies advance a simulation in fixed ticks between
//! nested checkpoints instead; see [`Mode`].

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use pscat::host::{Utf8TextReport, Value};
use pscat::{Interp, Limits, Page, PsError};

use crate::ctx::{Canvas, Ctx, Running, last_step_at, mix64};
use crate::error::{Error, Phase, closest};
use crate::param::Param;
use crate::raster::Accumulator;
use crate::reads::{self, FrameReads};
use crate::signals::Signals;
use crate::silent::SilentTrack;

/// The PostScript prelude, run before every program.
pub const PRELUDE: &str = include_str!("prelude.ps");

/// How the output's pixel size is chosen from the movie's canvas size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scale {
    /// Pixels per canvas unit: 1.0 renders a 1280x720 canvas at 1280x720,
    /// 0.5 at 640x360 for a quick preview, 2.0 at 2560x1440.
    Factor(f64),
    /// Scale so the output is this many pixels wide.
    Width(u32),
    /// Scale so the output is this many pixels high.
    Height(u32),
}

/// Averaging several moments into each frame: motion blur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MotionBlur {
    /// How many moments are rendered and averaged per frame (2 or more;
    /// 8 is smooth for most motion).
    pub samples: u32,
    /// The fraction of the frame interval the shutter is open, 0..=1.
    /// 0.5 is the film-camera "180 degree shutter".
    pub shutter: f64,
}

/// Caps on the work a program may do, separately for setup and per frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Budget {
    /// For the program's top level.
    pub setup: Limits,
    /// For each frame, all its motion-blur samples together (and for each
    /// simulation tick).
    pub frame: Limits,
}

impl Budget {
    /// No caps: for programs you wrote.
    pub fn trusted() -> Budget {
        Budget::default()
    }

    /// Caps for programs from strangers: bounded steps and time for setup
    /// and for every frame. A memory cap additionally needs
    /// [`pscat::TrackingAllocator`] installed as the global allocator, so it
    /// is not part of this preset; add it with
    /// `budget.frame.with_max_memory(..)` when the allocator is installed.
    pub fn untrusted() -> Budget {
        Budget {
            setup: Limits::none()
                .with_max_steps(400_000_000)
                .with_max_time(std::time::Duration::from_secs(30)),
            frame: Limits::none()
                .with_max_steps(200_000_000)
                .with_max_time(std::time::Duration::from_secs(20)),
        }
    }
}

/// Everything a host can decide about a render. `Default` renders the movie
/// as declared, at one pixel per canvas unit, with no limits.
#[derive(Clone, Debug)]
pub struct Options {
    pub scale: Scale,
    /// Override the declared frame rate.
    pub fps: Option<f64>,
    /// Override the declared duration, in seconds.
    pub duration: Option<f64>,
    /// Override the declared seed, in the code before `animation` too: what
    /// the declaration computes from random numbers follows it.
    pub seed: Option<i64>,
    /// Values for the program's `param` lookups.
    pub params: BTreeMap<String, Param>,
    /// Signals and events for `signal`, `sinceevent` and `eventcount`.
    pub signals: Signals,
    pub budget: Budget,
    /// Override the declared motion blur. `Some(None)` turns it off.
    pub motion_blur: Option<Option<MotionBlur>>,
    /// Directories the program may read files from (`run`, `file`,
    /// images). `None` leaves reads open; `Some(vec![])` confines the
    /// program to the libraries built into the interpreter. Writes are
    /// never allowed.
    pub read_roots: Option<Vec<PathBuf>>,
    /// The directory relative paths in `loadcomponent` are read from:
    /// normally the movie file's own. `None` reads them from the current
    /// directory.
    pub base_dir: Option<PathBuf>,
    /// A flag another thread raises to stop a render in progress.
    pub interrupt: Option<Arc<AtomicBool>>,
    /// Seconds from some fixed point, for timing the code before
    /// `animation` (see [`Meta::preamble_warning`]). The engine keeps no
    /// clock of its own, so a host that wants the timing passes one; with
    /// `None` the time is not measured.
    pub clock: Option<fn() -> f64>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            scale: Scale::Factor(1.0),
            fps: None,
            duration: None,
            seed: None,
            params: BTreeMap::new(),
            signals: Signals::default(),
            budget: Budget::trusted(),
            motion_blur: None,
            read_roots: None,
            base_dir: None,
            interrupt: None,
            clock: None,
        }
    }
}

impl Options {
    /// These options with `signals` in place of their own, which are not
    /// copied on the way.
    fn reading(&self, signals: Signals) -> Options {
        Options {
            scale: self.scale,
            fps: self.fps,
            duration: self.duration,
            seed: self.seed,
            params: self.params.clone(),
            signals,
            budget: self.budget,
            motion_blur: self.motion_blur,
            read_roots: self.read_roots.clone(),
            base_dir: self.base_dir.clone(),
            interrupt: self.interrupt.clone(),
            clock: self.clock,
        }
    }
}

/// How a movie's frames depend on each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Each frame is a function of its time alone. Frames can be rendered
    /// in any order and in parallel.
    Pure,
    /// The program defines `step`: a simulation advanced in fixed ticks.
    /// A frame shows the state after all ticks up to its time. Seeking
    /// backward replays from the nearest checkpoint.
    Stateful,
    /// `/Persist true`: the canvas is not erased between frames, so each
    /// frame paints over the last. Frames exist only in order; seeking
    /// replays from the nearest checkpoint.
    Persistent,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Pure => "pure",
            Mode::Stateful => "stateful",
            Mode::Persistent => "persistent",
        }
    }
}

/// What a loaded movie is: the declaration, with the options applied.
#[derive(Clone, Debug, PartialEq)]
pub struct Meta {
    pub title: Option<String>,
    pub description: Option<String>,
    /// Canvas size in units: the coordinate space the program draws in.
    pub width: u32,
    pub height: u32,
    /// Output size in pixels: the canvas size times `scale`.
    pub pixel_width: u32,
    pub pixel_height: u32,
    pub scale: f64,
    pub fps: f64,
    /// Seconds.
    pub duration: f64,
    /// `ceil(duration * fps)`. Frame `k` shows time `k / fps`.
    pub frames: u64,
    pub seed: i64,
    /// The colour each frame starts from; `None` is transparent.
    pub background: Option<[f64; 3]>,
    /// The last frame leads back into the first.
    pub looping: bool,
    /// Moments (seconds) where the movie cuts on purpose: `check` does not
    /// report the abrupt change there.
    pub cuts: Vec<f64>,
    /// Sounds at times known in advance (`/Cues`, #194), in the order
    /// given: what `render` mixes at their own times and a live host
    /// schedules ahead.
    pub cues: Vec<crate::sound::Cue>,
    /// The smallest em (canvas units) the movie means to draw: `check`
    /// reports held type only under it, instead of under its own floor.
    /// `None` when the movie declares none, or declares it by span.
    pub type_floor: Option<f64>,
    /// Spans of time `[start, end, size]` (seconds, canvas units) where the
    /// smallest em the movie means to draw is `size` (`/TypeFloor [t0 t1
    /// size ...]`): `check` holds type drawn then to it instead.
    pub type_floor_spans: Vec<[f64; 3]>,
    /// Spans of time `[start, end]` (seconds) where text crosses the
    /// canvas's edge on purpose: `check` does not report it there.
    pub bleed: Vec<[f64; 2]>,
    /// The storyboard's beats, in order (empty without a `storyboard`).
    pub beats: Vec<Beat>,
    pub mode: Mode,
    /// Simulation ticks per second, for a stateful or persistent movie.
    pub tick_rate: f64,
    pub motion_blur: Option<MotionBlur>,
    /// The parameters the program asked for during setup, with the
    /// defaults it gave, printed as PostScript.
    pub params: BTreeMap<String, String>,
    /// psanim words the program redefined in setup (`/width 300 def`).
    /// Its own code then gets its definition instead of the engine's.
    pub shadowed: Vec<String>,
    /// Seconds the program's code before `animation` took in the probe
    /// pass, which runs it a second time. `None` when no clock was given
    /// in [`Options`] or the program does not call `animation`.
    pub preamble_seconds: Option<f64>,
    /// The code before `animation` printed something (the setup of a
    /// component made there included). It is shown once: the probe pass's
    /// copy is dropped.
    pub preamble_printed: bool,
}

/// A beat of a movie's storyboard (`storyboard`).
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub name: String,
    /// Seconds: where the beat starts and ends. A beat with a transition
    /// into it starts where the transition does.
    pub start: f64,
    pub end: f64,
    /// A transition leads into the beat; without one the picture cuts to it.
    pub transition_in: bool,
}

/// Text a frame drew ([`Movie::frame_text`]), in canvas units.
#[derive(Clone, Debug, PartialEq)]
pub struct DrawnText {
    /// The characters as PSCat read them; U+FFFD where a font that reads
    /// bytes has no glyph at the byte.
    pub text: String,
    /// The font's name.
    pub font: String,
    /// The em in canvas units (for a Type 1 or Type 3 font, the height of
    /// its glyph cell).
    pub size: f64,
    /// The string's box, `[x0, y0, x1, y1]` with y up: its glyphs'
    /// advances by the face's ascent and descent, not their ink. The clip
    /// is not applied.
    pub bbox: [f64; 4],
}

/// A preamble slower than this many seconds is worth a remark: it runs
/// twice on every load.
pub const PREAMBLE_WARN_SECONDS: f64 = 0.05;

impl Meta {
    /// A remark for a program whose code before `animation` takes more than
    /// [`PREAMBLE_WARN_SECONDS`]: the declaration is read by a first pass
    /// that runs that code, so it runs twice. `check` shows it as a note
    /// and not as a warning, since the engine cannot tell the code a
    /// computed `/Duration` needs from code that could move. Printing up
    /// there is no reason for one: it is shown once.
    pub fn preamble_warning(&self) -> Option<String> {
        let slow = self
            .preamble_seconds
            .filter(|s| *s > PREAMBLE_WARN_SECONDS)?;
        Some(format!(
            "the code before `animation` takes {:.0} ms and runs twice on every load, once to read the declaration. Keep there what the declaration is computed from (a `storyboard`, a component's instance, a `paintplan` whose /End is the length) and move the rest after `animation`",
            slow * 1e3
        ))
    }

    /// The time frame `index` shows.
    pub fn time_of(&self, index: u64) -> f64 {
        index as f64 / self.fps
    }

    /// The frame that shows time `t` (the last frame at or before it).
    pub fn frame_at(&self, t: f64) -> u64 {
        ((t * self.fps + 1e-9).floor().max(0.0) as u64).min(self.frames.saturating_sub(1))
    }

    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "title": self.title,
            "description": self.description,
            "width": self.width,
            "height": self.height,
            "pixel_width": self.pixel_width,
            "pixel_height": self.pixel_height,
            "scale": self.scale,
            "fps": self.fps,
            "duration": self.duration,
            "frames": self.frames,
            "seed": self.seed,
            "background": self.background,
            "loop": self.looping,
            "cuts": self.cuts,
            "cues": self.cues.iter().map(crate::sound::Cue::to_json).collect::<Vec<_>>(),
            "type_floor": self.type_floor,
            "type_floor_spans": self.type_floor_spans,
            "bleed": self.bleed,
            "beats": self.beats.iter().map(|b| serde_json::json!({"name": b.name, "start": b.start, "end": b.end, "transition_in": b.transition_in})).collect::<Vec<_>>(),
            "mode": self.mode.name(),
            "tick_rate": self.tick_rate,
            "motion_blur": self.motion_blur.map(|m| serde_json::json!({"samples": m.samples, "shutter": m.shutter})),
            "params": self.params,
            "shadowed": self.shadowed,
            "preamble_ms": self.preamble_seconds.map(|s| s * 1e3),
            "preamble_printed": self.preamble_printed,
        })
    }
}

/// The bytes `cachedlayer` may keep for one movie unless the host says
/// otherwise ([`Movie::set_layer_cache_bytes`]).
pub const LAYER_CACHE_BUDGET: usize = crate::layercache::DEFAULT_BUDGET;

/// What `cachedlayer` keeps for a movie and has done
/// ([`Movie::layer_cache_stats`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayerCacheStats {
    /// Bytes of pixels and keys kept now.
    pub bytes: usize,
    /// Pictures kept now.
    pub entries: usize,
    /// Lookups that found their key kept and put its pixels down.
    pub hits: u64,
    /// Lookups that drew the procedure (the first time, or not kept).
    pub misses: u64,
}

/// A rendered frame: pixels borrowed from the movie, valid until the next
/// render.
#[derive(Clone, Copy, Debug)]
pub struct Frame<'a> {
    pub index: u64,
    /// Seconds.
    pub time: f64,
    pub width: u32,
    pub height: u32,
    /// Premultiplied RGBA, rows top to bottom.
    pub premultiplied: &'a [u8],
}

impl Frame<'_> {
    /// Straight-alpha RGBA: what a PNG holds.
    pub fn to_rgba8(&self) -> Vec<u8> {
        crate::raster::to_straight(self.premultiplied)
    }

    /// The frame as a [`pscat::Page`], for PNG encoding.
    pub fn to_page(&self) -> Page {
        Page::from_premultiplied_rgba8(self.width, self.height, self.premultiplied.to_vec())
            .expect("a frame is a valid page size")
    }

    /// The frame encoded as PNG ([`encode_png`](crate::encode_png): no
    /// text chunks).
    pub fn to_png(&self) -> Vec<u8> {
        crate::encode_png(&self.to_page()).expect("encoding to memory cannot fail")
    }
}

/// A point the engine can roll the interpreter back to.
struct Checkpoint {
    /// Ticks applied when it was taken.
    tick: u64,
    /// The PostScript save object.
    save: Value,
    /// The canvas at that moment, for a persistent movie.
    canvas: Option<Vec<u8>>,
}

/// A fingerprint of every string that setup left in userdict, directly or
/// inside the dictionaries and arrays it holds, taken by
/// [`Movie::string_snapshot`].
///
/// PostScript's `restore` does not roll back the contents of a string, so a
/// scene that `put`s into a string made in setup changes it for every later
/// frame, and frames stop being functions of their time. Two snapshots of a
/// pure movie, one after setup and one after frames, tell which strings
/// changed.
#[derive(Clone, Debug, Default)]
pub struct StringSnapshot {
    /// Path (`buf`, `table/name`, `rows[3]`) to a hash of the bytes.
    strings: BTreeMap<String, u64>,
}

impl StringSnapshot {
    /// How many strings were fingerprinted.
    pub fn len(&self) -> usize {
        self.strings.len()
    }

    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    /// Paths of the strings whose bytes differ from `before`'s, in order.
    pub fn changed_since(&self, before: &StringSnapshot) -> Vec<String> {
        self.strings
            .iter()
            .filter(|(path, hash)| before.strings.get(*path).is_some_and(|h| h != *hash))
            .map(|(path, _)| path.clone())
            .collect()
    }
}

/// FNV-1a, 64 bit: deterministic and enough to tell edited bytes.
fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in bytes {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    h ^ (bytes.len() as u64)
}

/// A loaded animation program. See the [crate docs](crate).
pub struct Movie {
    interp: Interp,
    ctx: Rc<RefCell<Ctx>>,
    meta: Meta,
    scene: String,
    step: Option<String>,
    checkpoints: Vec<Checkpoint>,
    /// Ticks applied to the interpreter's current state.
    cursor: u64,
    checkpoint_every: u64,
    /// The ticks in the declared duration: checkpoints up to it are all
    /// kept, past it only the newest few ([`Movie::thin_checkpoints`]).
    duration_ticks: u64,
    /// The last tick applied promised `stepsettled`: the ticks applied
    /// then, and what that tick read (#358).
    tick_settled: Option<(u64, reads::Log)>,
    /// The frame being drawn shows a tick that promised `stepsettled`.
    frame_settled: Option<reads::Log>,
    /// The last frame drawn under a `stepsettled` promise: its ticks and a
    /// hash of its pixels. A promise is believed once two such frames at
    /// different ticks are the same picture.
    settled_seen: Option<(u64, u64)>,
    /// A sleep on a settled step since the last frame drawn.
    asleep: RefCell<Asleep>,
    accum: Accumulator,
    blurred: Vec<u8>,
    frame_limits: Limits,
    /// The heap level [`Limits::max_memory`] counts a frame's growth from:
    /// the one when the limits were last put on afresh.
    heap_base: usize,
    /// The host's stop flag, kept to put back after the engine's own
    /// save/restore plumbing ran without it ([`Movie::unbudgeted`]).
    interrupt: Option<Arc<AtomicBool>>,
    /// A tick, a rollback or a drawing's guard failed part way, so the
    /// interpreter's state is not known to be any tick's: the next seek
    /// rolls back to a checkpoint first (#276).
    stale: bool,
    /// Interpreter steps the last frame took, when a step limit is set.
    last_steps: u64,
    /// What the program printed and nobody has collected yet.
    output: String,
    /// `output` was cut at [`MAX_OUTPUT`].
    output_truncated: bool,
    /// The sounds the ticks made that nobody has taken yet (#473).
    sounds: crate::sound::Outbox,
    /// The first tick whose sound is not a catch-up: ticks before it ran
    /// already, or run only to reach the frame being drawn. `None` before
    /// the first frame of a movie with ticks.
    fresh_from: Option<u64>,
    /// The time of the last frame tried, to tell a frame that goes back.
    last_frame_time: Option<f64>,
    /// The persistent canvas, set aside while a frame's overlay is shown.
    kept: Option<Page>,
    /// The overlay procedure of a persistent movie, if it defines one.
    overlay: Option<String>,
    /// Simulation ticks the last render had to apply.
    last_ticks: u64,
    /// UTF-8 text shown in a font that reads bytes, one per font, kept
    /// across runs (PSCat forgets its findings when the next run starts).
    byte_font_text: ByteFontReport,
    /// Text recording is on ([`Movie::set_text_check`]).
    text_check: bool,
    /// The panic that stopped this movie, if one did: every later call that
    /// would run PostScript returns it instead (see [`catch_panic`]).
    poisoned: Option<Error>,
    /// The first panic PSCat contained in this movie's interpreter (it
    /// returns `PsError::Panicked` and poisons itself), kept so that the
    /// error a later run on the poisoned interpreter returns, under another
    /// phase, does not replace it. [`Movie::guarded`] takes it.
    contained: Option<Error>,
    /// The last frame drawn, if the last render succeeded: its time and
    /// what it read, for [`Movie::unchanged_at`].
    last_drawn: Option<reads::Drawn>,
    /// The source and options it was loaded from, kept to load it again
    /// with its procedures wrapped when a scene or step leaves operands
    /// ([`Movie::culprit`]); `None` in that second load.
    retrace: Option<Box<(String, Options)>>,
    /// This is that second load: [`Movie::check_stack`] names a culprit.
    tracing: bool,
    /// The `stackleft`s looked into so far (where, the message and the
    /// values left) and what each found: a live host that draws the same
    /// failing frame over and over loads the movie again once, not every
    /// time.
    culprits: Vec<Looked>,
    /// What the program's setup left on the operand stack, for
    /// [`Movie::setup_warnings`]: how many, and the top few, topmost last.
    setup_left: (usize, Vec<String>),
    setup_steps: u64,
    /// Loading read the sound: see [`Movie::setup_read_song`].
    setup_song: bool,
    /// Counts the host's changes to signals and events, so that a failure
    /// after one is looked into again.
    inputs: u64,
}

/// UTF-8 text a program showed in a font that reads one character per byte.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ByteFontText {
    font: String,
    characters: Vec<char>,
    more: bool,
    line: Option<usize>,
    /// A Type 3 font with no glyph at those bytes (a pixel face such as
    /// `/Phosphor`): they draw as its `.notdef`, and a Unicode copy of the
    /// font would not help.
    no_glyph: bool,
}

/// The most keys [`Movie::key_warnings`] names one by one.
const MAX_KEY_WARNINGS: usize = 5;

/// The most fonts [`Movie::text_warnings`] names for UTF-8 shown in a byte font.
const MAX_BYTE_FONTS: usize = 5;

/// The most further fonts counted by name past [`MAX_BYTE_FONTS`].
const MAX_BYTE_FONTS_COUNTED: usize = 1024;

/// UTF-8 text shown in byte fonts over a movie's life: the first fonts by
/// name, and how many more there were.
#[derive(Clone, Debug, Default)]
struct ByteFontReport {
    fonts: Vec<ByteFontText>,
    /// Fonts past the first [`MAX_BYTE_FONTS`], by name.
    more: std::collections::BTreeSet<String>,
    /// The most fonts one run had that PSCat itself did not name.
    unnamed: usize,
}

impl ByteFontReport {
    /// How many fonts past the named ones showed UTF-8 text: at least this many.
    fn more_fonts(&self) -> usize {
        self.more.len().max(self.unnamed)
    }
}

/// Add what the interpreter's last run found of UTF-8 text in byte fonts.
/// `lines`: the run was the program's own text, so a line number means
/// something (a frame runs the engine's one-line driver).
fn collect_byte_font_text(report: Utf8TextReport, into: &mut ByteFontReport, lines: bool) {
    into.unnamed = into.unnamed.max(report.more_fonts);
    for f in report.fonts {
        if into.fonts.iter().any(|k| k.font == f.font) {
            continue;
        }
        if into.fonts.len() >= MAX_BYTE_FONTS {
            if into.more.len() < MAX_BYTE_FONTS_COUNTED {
                into.more.insert(f.font);
            }
            continue;
        }
        into.fonts.push(ByteFontText {
            font: f.font,
            characters: f.characters,
            more: f.more_characters,
            line: f.line.filter(|_| lines),
            no_glyph: f.no_glyph,
        });
    }
}

/// The storyboard's beats, from the prelude's `.pk` after setup: each
/// beat's span (`/beats`) and whether a transition leads into it
/// (`/beatx`), in the order they start.
fn storyboard_beats(interp: &Interp) -> Vec<Beat> {
    let Some(Value::Dict(pk)) = interp.lookup(".pk") else {
        return Vec::new();
    };
    let get = |key: &str| {
        pk.iter()
            .find(|(k, _)| k == key)
            .and_then(|(_, v)| match v {
                Value::Dict(d) => Some(d.clone()),
                _ => None,
            })
    };
    let (Some(spans), beatx) = (get("beats"), get("beatx").unwrap_or_default()) else {
        return Vec::new();
    };
    let mut beats: Vec<Beat> = spans
        .iter()
        .filter_map(|(name, span)| {
            let span = span.as_numbers()?;
            let (&start, &end) = (span.first()?, span.get(1)?);
            let transition_in = beatx.iter().any(|(k, v)| {
                k == name && matches!(v, Value::Dict(d) if d.iter().any(|(k, _)| k == "in"))
            });
            Some(Beat {
                name: name.clone(),
                start,
                end,
                transition_in,
            })
        })
        .collect();
    beats.sort_by(|a, b| a.start.total_cmp(&b.start));
    beats
}

/// The vocabulary's native operators that a program is likely to shadow
/// by accident: short, ordinary words.
const NATIVE_WORDS: &[&str] = &[
    "now", "progress", "span", "frame", "fps", "dt", "steprate", "stepnow", "stepat", "duration",
    "width", "height", "turns", "ease", "tween", "ramp", "between", "clamp", "remap", "signal",
    "param", "grain", "vignette", "wiggle", "fmod", "sound",
];

/// The most printed text a movie keeps between calls of `take_output`.
const MAX_OUTPUT: usize = 64 * 1024;

/// The line that ends printed text cut at [`MAX_OUTPUT`].
const TRUNCATION_MARK: &str = "[output truncated at 64 KB]\n";

/// What a program printed since the last collection.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Printed {
    /// The text. When it was cut at 64 KB it ends with a line saying so.
    pub text: String,
    /// More was printed than `text` holds.
    pub truncated: bool,
}

impl Printed {
    /// Add `more` after this text, keeping the whole within the 64 KB a
    /// movie keeps: what a render of many frames collects, frame by frame.
    pub fn append(&mut self, more: &Printed) {
        push_output(&mut self.text, &mut self.truncated, more.text.as_bytes());
        self.truncated |= more.truncated;
    }
}

/// Add `bytes` to `out`, keeping at most [`MAX_OUTPUT`] bytes and ending
/// with a line that says so when anything was dropped.
fn push_output(out: &mut String, truncated: &mut bool, bytes: &[u8]) {
    if *truncated || bytes.is_empty() {
        return;
    }
    let text = String::from_utf8_lossy(bytes);
    let room = MAX_OUTPUT.saturating_sub(out.len());
    if text.len() <= room {
        out.push_str(&text);
        return;
    }
    let mut cut = room;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    out.push_str(&text[..cut]);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(TRUNCATION_MARK);
    *truncated = true;
}

pub(crate) fn short_repr(v: &Value) -> String {
    let s = match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Real(r) => format!("{r}"),
        Value::Name(n) => format!("/{n}"),
        Value::String(s) => format!("({})", String::from_utf8_lossy(s)),
        Value::Array(a) => format!(
            "[{}]",
            a.iter().map(short_repr).collect::<Vec<_>>().join(" ")
        ),
        Value::Dict(d) => format!("<<{} entries>>", d.len()),
        Value::Other(o) if o.is_procedure() => "{...}".to_string(),
        Value::Other(o) => format!("-{}-", o.type_name().trim_end_matches("type")),
        _ => "?".to_string(),
    };
    if s.chars().count() > 40 {
        format!("{}...", s.chars().take(37).collect::<String>())
    } else {
        s
    }
}

/// The top operands, at most six, topmost last, taken off the stack.
fn top_operands(interp: &mut Interp) -> Vec<String> {
    let mut top: Vec<String> = std::iter::from_fn(|| interp.pop_value().ok())
        .take(6)
        .map(|v| short_repr(&v))
        .collect();
    top.reverse();
    top
}

/// A `stackleft` [`Movie::culprit`] looked into: where, after how many
/// changes to the inputs, its message and values, and what it found.
struct Looked {
    phase: Phase,
    inputs: u64,
    message: String,
    stack: Vec<String>,
    found: Option<String>,
}

/// How many different `stackleft`s one movie looks for a culprit for
/// ([`Movie::culprit`]).
const MAX_CULPRIT_LOOKS: usize = 4;

/// The names a mistyped psanim word is compared against.
fn vocabulary() -> impl Iterator<Item = &'static str> {
    crate::api::API.iter().map(|e| e.name)
}

/// Whether an error's "command" is a message someone wrote, not a name.
fn is_sentence(command: &str) -> bool {
    command.trim().contains(' ')
}

/// The hint for `countnow 4 mod`: two numbers, of which one is a real (one
/// the stack shows as `0` too). `top`: the operands, the top one first.
fn mod_of_a_real(kind: &str, command: Option<&str>, top: &[Value]) -> Option<String> {
    let number = |v: &Value| matches!(v, Value::Int(_) | Value::Real(_));
    if (kind, command) != ("typecheck", Some("mod")) || top.len() < 2 || !top.iter().all(number) {
        return None;
    }
    let real = top.iter().rev().find_map(|v| match v {
        Value::Real(r) => Some(r),
        _ => None,
    })?;
    Some(format!(
        "`mod` takes two integers, and {real:?} here is a real, as `now`, `countnow` and most of what is worked out from them are. `fmod` is the remainder of reals (`countnow 4 fmod`); `floor cvi` before `mod` makes an integer, for `get` (`countnow floor cvi 4 mod`, below 0 before the first beat)."
    ))
}

fn explain(kind: &str, command: Option<&str>) -> Option<String> {
    if let Some(c) = command.filter(|c| is_sentence(c)) {
        // PSCat's libraries: `X needs (lib/Y.ps) run first`.
        let needs = c.split_once(" needs ").and_then(|(lib, rest)| {
            let file = rest.strip_suffix(" run first")?;
            Some(format!(
                "Load PSCat's libraries in the order they need: put `{file} run` before the line that loads {lib}, in setup."
            ))
        });
        return needs;
    }
    Some(match (kind, command) {
        (
            "rangecheck" | "invalidfont" | "typecheck",
            Some(c @ ("pixelface" | "pixelfont" | "pixelvariant")),
        ) => {
            let faces: Vec<String> = crate::vocab::pixel_faces()
                .iter()
                .map(|(n, _)| format!("/{n}"))
                .collect();
            let other = match c {
                "pixelfont" => "5, 7 or 9 for psanim's own fonts, or ",
                "pixelface" => "a font that exists (/Courier-Bold), or ",
                _ => "",
            };
            format!(
                "`{c}` takes {other}one of PSCat's pixel faces: {}. Check the spelling: an unknown name is an error here, not a substitute font.",
                faces.join(" ")
            )
        }
        ("undefined", Some(name))
            if crate::api::lookup(name)
                .and_then(|e| crate::api::library_of(e.category))
                .is_some() =>
        {
            let lib = crate::api::lookup(name)
                .and_then(|e| crate::api::library_of(e.category))
                .unwrap_or_default();
            format!(
                "`{name}` is in the {lib} library, which is not loaded. Add `/{lib} use` in setup, after `animation`."
            )
        }
        ("undefined", Some(name)) => match closest(name, vocabulary()) {
            Some(near) => format!("`{name}` is not defined. Did you mean `{near}`?"),
            None => format!(
                "`{name}` is not defined. Check the spelling, and that the library defining it was loaded in setup: `/pkmotion use` for psanim's, `(lib/artkit.ps) run` for PSCat's."
            ),
        },
        ("stackunderflow", Some(c)) => format!(
            "`{c}` found too few operands. Count what the previous lines leave on the stack; a combinator like `during` or `eachglyph` takes its procedure last."
        ),
        ("typecheck", Some(c)) => format!(
            "`{c}` got an operand of the wrong type. The operand stack above shows what it was handed."
        ),
        ("limitexceeded", _) => {
            "The frame did more work than its budget allows. Precompute in setup what does not change from frame to frame, lower the detail, or raise the budget."
                .to_string()
        }
        ("invalidrestore", _) => {
            "A `restore` in the program rolled back past psanim's own checkpoint. Use `gsave`/`grestore` to scope graphics state; leave `save`/`restore` to the engine."
                .to_string()
        }
        ("invalidfont", _) => {
            "No usable font is selected. Every frame starts from a clean graphics state, so select the font inside the scene: /Helvetica-Bold findfont 48 scalefont setfont."
                .to_string()
        }
        ("nocurrentpoint", Some(c)) => format!(
            "`{c}` needs a current point. Every frame starts with an empty path: `x y moveto` first."
        ),
        ("invalidfileaccess", _) => {
            "The program tried to read a file outside the allowed directories, or to write one. Movies cannot write files.".to_string()
        }
        _ => return None,
    })
}

impl Movie {
    /// Load `source` as a movie: find its `animation` declaration, build an
    /// interpreter of the right size, run the program's top level, and take
    /// the first checkpoint.
    ///
    /// A panic inside the interpreter while loading is returned as an error
    /// of kind `panic` (native builds): PSCat contains one inside a run and
    /// [`run`] maps it, and [`catch_panic`] catches one anywhere else.
    pub fn load(source: &str, options: &Options) -> Result<Movie, Error> {
        // Nothing outlives a panic here: the interpreters and the context
        // built so far are dropped, as the error returns or as the panic
        // unwinds (PSCat supports dropping a poisoned interpreter).
        catch_panic(Phase::Load, || {
            Movie::load_unguarded(source, options, false)
        })?
    }

    /// `trace`: wrap the movie's own procedures after setup, so that a
    /// `stackleft` names the one that returned what was left (see
    /// [`Movie::culprit`]). Only that second pass does.
    fn load_unguarded(source: &str, options: &Options, trace: bool) -> Result<Movie, Error> {
        // The movie reads the copy of the signals that every movie of these
        // options shares (#775). Here, before a memory limit starts to
        // count: a movie is not charged for making it.
        let signals = options.signals.view();
        // Pass 1, the probe: run just far enough to read the declaration,
        // which decides the canvas the real interpreter is built with.
        let probed = probe(source, options, options.seed, signals.clone())?;
        let mut decl = Declaration::read(probed.decl.as_ref())?;
        if let Some(fps) = options.fps {
            decl.fps = fps;
        }
        if let Some(d) = options.duration {
            decl.duration = d;
        }
        if let Some(s) = options.seed {
            decl.seed = s;
        }
        if let Some(mb) = options.motion_blur {
            decl.motion_blur = mb;
        }
        if !(decl.fps.is_finite() && decl.fps > 0.0 && decl.fps <= 1000.0) {
            return Err(Error::new(
                Phase::Load,
                "options",
                format!("frame rate {} is not usable", decl.fps),
            )
            .hint("FPS must be above 0 and at most 1000"));
        }
        if !(decl.duration.is_finite() && decl.duration > 0.0) {
            return Err(Error::new(
                Phase::Load,
                "options",
                format!("duration {} is not usable", decl.duration),
            )
            .hint("Duration is in seconds and must be positive"));
        }
        if let Some(mb) = decl.motion_blur
            && !((2..=64).contains(&mb.samples) && mb.shutter > 0.0 && mb.shutter <= 1.0)
        {
            return Err(Error::new(
                Phase::Load,
                "options",
                "motion blur needs 2 to 64 samples and a shutter in (0, 1]",
            ));
        }
        let scale = match options.scale {
            Scale::Factor(f) => f,
            Scale::Width(w) => f64::from(w) / f64::from(decl.width),
            Scale::Height(h) => f64::from(h) / f64::from(decl.height),
        };
        let mut interp = (scale.is_finite() && scale > 0.0)
            .then(|| Interp::with_page_scaled(decl.width, decl.height, scale as f32))
            .flatten()
            .ok_or_else(|| {
                Error::new(
                    Phase::Load,
                    "options",
                    format!(
                        "a {}x{} canvas at scale {scale} is not a usable size",
                        decl.width, decl.height
                    ),
                )
                .hint("the output must be between 1 and 8000 pixels on each side")
            })?;
        let (pixel_width, pixel_height) = interp.canvas_size();

        let ctx = Rc::new(RefCell::new(Ctx::new()));
        {
            let mut c = ctx.borrow_mut();
            c.width = f64::from(decl.width);
            c.height = f64::from(decl.height);
            c.fps = decl.fps;
            c.duration = decl.duration;
            c.seed = decl.seed;
            c.px_scale = scale;
            c.signals = signals.clone();
            c.params = host_params(&options.params);
            c.base_dir = options.base_dir.clone();
            c.running = Running::Setup;
            c.begin_moment(0, 0.0, 1.0 / decl.fps);
            // Known before the program runs, so setup can count steps too.
            c.step_rate = if decl.persist {
                decl.declared_fps
            } else {
                decl.fps
            };
            // A persistent movie's setup is before its first step, which is
            // a step of the declared rate: `dt` there is that step's.
            c.dt = 1.0 / c.step_rate;
            // A simulation's setup steps at its /StepRate, once its step
            // procedure is defined.
            c.setup_sim = match (&decl.step, decl.persist) {
                (Some(name), false) => Some((name.clone(), decl.step_rate)),
                _ => None,
            };
        }
        configure(&mut interp, &ctx, options)?;
        let heap_base = pscat::memtrack::live_bytes();
        interp
            .set_limits(options.budget.setup)
            .map_err(|e| Error::new(Phase::Load, "options", e.to_string()))?;
        // The page starts transparent; each frame paints its own ground.
        interp.set_transparent_background();
        seed_random(&mut interp, &ctx, decl.seed)?;
        load_prelude(&mut interp, &ctx)?;
        let watch = stopwatch(options.budget.setup);
        load_movie(&mut interp, &ctx, source)?;
        let setup_steps = interp.steps_used();
        let setup_time = read(watch);
        // Dropped below, before the first frame: noted here for `check`,
        // while only the program's own operands can be on the stack.
        let setup_left = (interp.operand_count(), top_operands(&mut interp));
        // What a movie that places this one could read (`componentvalue`):
        // nobody reads it here, but a mistake in it is this file's, so it is
        // made as it would be there, and dropped. From the program's own
        // object, not `decl`'s copy: setup may have filled it since. It is
        // setup's work, so it gets what setup left of its budget (#868).
        let publishes = (ctx.borrow().decl.as_ref()).is_some_and(|d| d.get("Publish").is_some());
        if publishes {
            let setup = options.budget.setup;
            let capped = setup.max_steps.is_some() || setup.max_time.is_some();
            let put = |interp: &mut Interp, mut limits: Limits| {
                // PSCat begins its count of the interpreter's own memory
                // again, so what is held already comes off that cap.
                let held = interp.interp_memory_used().unwrap_or(0);
                limits.max_interp_memory =
                    (interp.limits().max_interp_memory).map(|max| max.saturating_sub(held));
                relimit(interp, limits, heap_base)
                    .map_err(|e| Error::new(Phase::Setup, "internal", e))
            };
            if capped {
                put(&mut interp, left_of(setup, setup_steps, setup_time))?;
            }
            run(
                &mut interp,
                &ctx,
                Phase::Setup,
                ".selfpub 0 get .pubsnap pop",
            )?;
            if capped {
                put(&mut interp, setup)?;
            }
        }
        if trace {
            let roots: String = std::iter::once(decl.scene.as_str())
                .chain(decl.step.as_deref())
                .chain(["overlay"])
                .map(|n| format!("/{n} "))
                .collect();
            run(
                &mut interp,
                &ctx,
                Phase::Setup,
                &format!("[ {roots}] .pktrace"),
            )?;
        }
        let mut byte_font_text = ByteFontReport::default();
        collect_byte_font_text(interp.utf8_text_findings(), &mut byte_font_text, true);
        run(&mut interp, &ctx, Phase::Setup, "userdict null .tempos")?;
        let beats = storyboard_beats(&interp);
        // `reelduration` guessed which names were transitions; everything is
        // defined now, so a wrong guess is an error, not a longer film.
        crate::ops::check_measured_reels(&interp, &ctx).map_err(|msg| {
            Error::new(Phase::Setup, "reelduration", msg).hint(
                "reelduration runs before the reel's clips and transitions are defined, so it takes only the built-in transitions and names starting t- for transitions",
            )
        })?;

        let is_proc = |interp: &Interp, name: &str| matches!(interp.lookup(name), Some(Value::Other(o)) if o.is_procedure());
        if !is_proc(&interp, &decl.scene) {
            return Err(Error::new(
                Phase::Setup,
                "declaration",
                format!("the program does not define a procedure named `{}`", decl.scene),
            )
            .hint(format!(
                "define the drawing procedure: /{} {{ ... }} def. It is called once per frame; read the time with `now`.",
                decl.scene
            )));
        }
        let step = match &decl.step {
            Some(name) if is_proc(&interp, name) => Some(name.clone()),
            Some(name) if decl.step_declared => {
                return Err(Error::new(
                    Phase::Setup,
                    "declaration",
                    format!("/Step names `{name}`, which is not a procedure"),
                ));
            }
            _ => None,
        };
        let mode = if decl.persist {
            Mode::Persistent
        } else if step.is_some() {
            Mode::Stateful
        } else {
            Mode::Pure
        };
        if mode != Mode::Pure && decl.motion_blur.is_some() {
            return Err(Error::new(
                Phase::Load,
                "options",
                format!("motion blur needs a pure movie; this one is {}", mode.name()),
            )
            .hint("motion blur renders several moments per frame, which a simulation or a persistent canvas cannot rewind for"));
        }
        let tick_rate = if mode == Mode::Persistent {
            decl.declared_fps
        } else {
            decl.step_rate
        };
        ctx.borrow_mut().setup_sim = None;
        // From here on only if asked for (`set_option_check`).
        ctx.borrow_mut().note_options = false;
        ctx.borrow_mut().step_rate = if mode == Mode::Pure {
            decl.fps
        } else {
            tick_rate
        };
        // A persistent movie may define `overlay`: drawn over each frame
        // shown, never kept.
        let overlay = (mode == Mode::Persistent && is_proc(&interp, "overlay"))
            .then(|| "overlay".to_string());
        // Native words the program has redefined: its own code gets its
        // definition, which is rarely what was meant.
        let shadowed: Vec<String> = crate::api::API
            .iter()
            .filter(|e| NATIVE_WORDS.contains(&e.name))
            .filter(|e| {
                !matches!(interp.lookup(e.name), Some(Value::Other(o)) if o.type_name() == "operatortype")
                    && !is_prelude_word(&mut interp, e.name)
            })
            .map(|e| e.name.to_string())
            .collect();

        interp.clear_operands();
        let heap_base = pscat::memtrack::live_bytes();
        interp
            .set_limits(options.budget.frame)
            .map_err(|e| Error::new(Phase::Load, "options", e.to_string()))?;
        run(
            &mut interp,
            &ctx,
            Phase::Setup,
            "cleardictstack grestoreall save",
        )?;
        let save = interp
            .pop_value()
            .map_err(|_| Error::new(Phase::Setup, "internal", "no checkpoint was taken"))?;

        // Only this pass's printing is kept: the probe's interpreter is
        // gone, so what the code before `animation` prints is shown once.
        let mut setup_output = String::new();
        let mut setup_truncated = false;
        push_output(
            &mut setup_output,
            &mut setup_truncated,
            interp.captured_stdout(),
        );
        interp.capture_stdout();
        let frames = ((decl.duration * decl.fps - 1e-9).ceil().max(1.0)) as u64;
        // Checkpoints about every two seconds, and never more than 64 deep.
        let total_ticks = (decl.duration * tick_rate).ceil().max(1.0);
        let checkpoint_every = ((tick_rate * 2.0).max(total_ticks / 64.0).ceil() as u64).max(1);
        let duration_ticks = total_ticks as u64;
        let params = ctx.borrow().params_seen.clone();
        let setup_song = probed.song || ctx.borrow().reads.song();
        let mut movie = Movie {
            interp,
            ctx,
            meta: Meta {
                title: decl.title,
                description: decl.description,
                width: decl.width,
                height: decl.height,
                pixel_width,
                pixel_height,
                scale,
                fps: decl.fps,
                duration: decl.duration,
                frames,
                seed: decl.seed,
                background: decl.background,
                looping: decl.looping,
                cuts: decl.cuts,
                cues: decl.cues,
                type_floor: decl.type_floor,
                type_floor_spans: decl.type_floor_spans,
                bleed: decl.bleed,
                beats,
                mode,
                tick_rate,
                motion_blur: decl.motion_blur,
                params,
                shadowed,
                preamble_seconds: probed.seconds,
                preamble_printed: probed.printed,
            },
            scene: decl.scene,
            step,
            checkpoints: vec![Checkpoint {
                tick: 0,
                save,
                canvas: None,
            }],
            cursor: 0,
            checkpoint_every,
            duration_ticks,
            tick_settled: None,
            frame_settled: None,
            settled_seen: None,
            asleep: RefCell::new(Asleep::default()),
            accum: Accumulator::default(),
            blurred: Vec::new(),
            frame_limits: options.budget.frame,
            heap_base,
            interrupt: options.interrupt.clone(),
            stale: false,
            last_steps: 0,
            output: setup_output,
            output_truncated: setup_truncated,
            sounds: crate::sound::Outbox::default(),
            fresh_from: None,
            last_frame_time: None,
            byte_font_text,
            text_check: false,
            kept: None,
            overlay,
            last_ticks: 0,
            poisoned: None,
            contained: None,
            last_drawn: None,
            retrace: (!trace).then(|| Box::new((source.to_string(), options.reading(signals)))),
            tracing: trace,
            culprits: Vec::new(),
            setup_left,
            setup_steps,
            setup_song,
            inputs: 0,
        };
        if mode == Mode::Persistent {
            movie.reset_canvas()?;
        }
        Ok(movie)
    }

    pub fn meta(&self) -> &Meta {
        &self.meta
    }

    /// Names a component was given in /Params and never read, each close to
    /// one it reads (`/Stile` for `/Style`), one line each, for `check` (#793).
    /// Names close to nothing are left out: a movie may give several
    /// components one set, each reading what it knows. Ask after some frames
    /// are drawn: a component may read a parameter as late as its scene.
    pub fn param_notes(&self) -> Vec<String> {
        crate::options::param_notes(&self.ctx.borrow())
    }

    /// A remark for a movie that declares a `/Seed` and computes its
    /// declaration from random numbers: the declaration was read at the default
    /// seed, before that `/Seed` was known, and comes out otherwise at the seed the
    /// frames use. `None` when it is the same, or when [`Options::seed`] was
    /// given, which both take. Reads the declaration again to find out.
    pub fn seed_note(&self) -> Option<String> {
        let (source, options) = self.retrace.as_deref()?;
        let seed = self.meta.seed;
        if options.seed.is_some() || seed == 1 {
            return None;
        }
        let there = catch_panic(Phase::Load, || {
            let probed = probe(source, options, Some(seed), options.signals.view())?;
            Declaration::read(probed.decl.as_ref())
        });
        let there = there.ok()?.ok()?;
        let here = &self.meta;
        let mut moved = Vec::new();
        if options.duration.is_none() && there.duration != here.duration {
            moved.push(format!(
                "/Duration ({:.3} s, and {:.3} s at seed {seed})",
                here.duration, there.duration
            ));
        }
        for (key, same) in [
            ("/Cuts", there.cuts == here.cuts),
            ("/Cues", there.cues == here.cues),
            ("/Bleed", there.bleed == here.bleed),
            (
                "/TypeFloor",
                there.type_floor == here.type_floor
                    && there.type_floor_spans == here.type_floor_spans,
            ),
        ] {
            if !same {
                moved.push(key.to_string());
            }
        }
        (!moved.is_empty()).then(|| {
            format!(
                "the declaration depends on random numbers and was read at the default seed, before its /Seed {seed} was known, while the frames use seed {seed}. Different there: {}. `--seed {seed}` gives both the same seed; so does computing them from a seed written in the code, not from `movieseed` or `rand`",
                moved.join(", ")
            )
        })
    }

    /// Interpreter steps the most recent frame took. Counted only when the
    /// budget sets a step limit (otherwise 0); a cheap measure of how heavy
    /// a frame is.
    pub fn last_frame_steps(&self) -> u64 {
        self.last_steps
    }

    /// Simulation ticks (or, for a persistent movie, painted frames) the
    /// most recent render had to apply to reach its moment: 0 for a pure
    /// movie. Rendering frames in order applies a frame's worth each time;
    /// jumping ahead or back applies everything in between.
    pub fn last_frame_ticks(&self) -> u64 {
        self.last_ticks
    }

    /// Record the strings inside `value`, which sits at `path`: those in
    /// arrays and dictionaries, and the literal strings in the bodies of
    /// procedures, which are one string object shared by every call (a
    /// frame that writes into `(    )` in a procedure changes it for good).
    /// A procedure's elements are written `path{i}`.
    fn collect_strings(
        &mut self,
        path: &str,
        value: &Value,
        depth: usize,
        out: &mut BTreeMap<String, u64>,
    ) {
        match value {
            Value::String(bytes) => {
                out.insert(path.to_string(), hash_bytes(bytes));
            }
            Value::Array(items) if depth < 8 => {
                for (i, v) in items.iter().enumerate() {
                    self.collect_strings(&format!("{path}[{i}]"), v, depth + 1, out);
                }
            }
            Value::Dict(entries) if depth < 8 => {
                for (k, v) in entries {
                    self.collect_strings(&format!("{path}/{k}"), v, depth + 1, out);
                }
            }
            Value::Other(_) if depth < 8 => {
                // An operator, a file or the like has no body: only an array
                // object (a procedure) does, and `aload` opens it.
                if self.interp.push_value(value).is_err() {
                    return;
                }
                let body = self.exec(
                    Phase::Setup,
                    "dup type dup /arraytype eq exch /packedarraytype eq or \
                     { [ exch aload pop ] } { pop null } ifelse",
                );
                let items = match (body, self.interp.pop_value()) {
                    (Ok(()), Ok(Value::Array(items))) => items,
                    _ => {
                        self.interp.clear_operands();
                        return;
                    }
                };
                for (i, v) in items.iter().enumerate() {
                    self.collect_strings(&format!("{path}{{{i}}}"), v, depth + 1, out);
                }
            }
            _ => {}
        }
    }

    /// Fingerprint the strings reachable from userdict, after rolling a
    /// pure movie back to its setup checkpoint (so what a frame defined is
    /// gone and what it wrote into a string is not). `None` for a stateful
    /// or persistent movie, which keeps state on purpose.
    ///
    /// Taken right after [`Movie::load`] and again after some frames, the
    /// two differ exactly in the strings a scene wrote into: see
    /// [`StringSnapshot::changed_since`].
    pub fn string_snapshot(&mut self) -> Result<Option<StringSnapshot>, Error> {
        self.guarded(Phase::Setup, Movie::string_snapshot_unguarded)
    }

    fn string_snapshot_unguarded(&mut self) -> Result<Option<StringSnapshot>, Error> {
        if self.meta.mode != Mode::Pure {
            return Ok(None);
        }
        let phase = Phase::Setup;
        self.rollback(0, phase)?;
        self.interp.clear_operands();
        self.exec(phase, "[ userdict { pop } forall ]")?;
        let keys = self
            .interp
            .pop_value()
            .map_err(|_| Error::new(phase, "internal", "userdict's names could not be read"))?;
        let mut snap = StringSnapshot::default();
        for key in keys.as_array().unwrap_or(&[]) {
            let Some(name) = key.as_text() else { continue };
            if let Some(v) = self.interp.lookup(name) {
                self.collect_strings(name, &v, 0, &mut snap.strings);
            }
        }
        Ok(Some(snap))
    }

    /// Run `f`, which drives the interpreter, unless the movie is poisoned,
    /// in which case return the panic that poisoned it. A panic in `f`
    /// poisons the movie and is returned as an error of kind `panic`.
    ///
    /// A panic comes one of two ways. Inside a PSCat run (its own code or
    /// one of psanim's operators) PSCat contains it: the run returns
    /// `PsError::Panicked` and the interpreter is poisoned
    /// (`Interp::poisoned`), which [`Movie::exec`] records. Anywhere else in
    /// `f` it unwinds to [`catch_panic`], the second line of defence. Either
    /// way the movie is poisoned the same way, with the first panic.
    fn guarded<T>(
        &mut self,
        start: Phase,
        f: impl FnOnce(&mut Movie) -> Result<T, Error>,
    ) -> Result<T, Error> {
        if let Some(e) = &self.poisoned {
            return Err(e.clone());
        }
        let outcome = catch_panic(start, || f(self));
        let contained = self.contained.take().or_else(|| {
            // Poisoned by a run whose error was not passed on.
            self.interp
                .poisoned()
                .map(|message| panic_error(RUNNING.with(Cell::get), message))
        });
        let mut e = match (outcome, contained) {
            (Ok(result), None) => return result,
            // The panic PSCat contained came first: anything after it (an
            // unwind from cleanup on the poisoned interpreter) is its echo.
            (_, Some(e)) => e,
            (Err(e), None) => e,
        };
        // The movie's own record of what was printed is plain Rust state,
        // not the interpreter's, so it is still sound to read. It holds what
        // earlier runs printed: the panicking run's output was still in the
        // interpreter, and stays there.
        e.printed = Printed {
            text: self.output.clone(),
            truncated: self.output_truncated,
        };
        self.poisoned = Some(e.clone());
        Err(e)
    }

    /// The panic that stopped this movie, if one did. A poisoned movie
    /// renders nothing more: each call that would run PostScript returns
    /// this error. Load the movie again to go on.
    pub fn poisoned(&self) -> Option<&Error> {
        self.poisoned.as_ref()
    }

    /// How many bytes of pixels `cachedlayer` may keep for this movie
    /// (default [`LAYER_CACHE_BUDGET`], 64 MiB); the least recently used go
    /// first. 0 keeps nothing: every `cachedlayer` draws its procedure. A
    /// frame comes out the same at any budget, so this trades memory for
    /// speed only. Each movie has its own: a render on n threads loads n
    /// movies and may keep n budgets.
    pub fn set_layer_cache_bytes(&mut self, bytes: usize) {
        self.ctx.borrow_mut().layer_cache.set_budget(bytes);
    }

    /// Draw `cachedlayer`'s procedure even when its key's pixels are kept,
    /// and fail the frame if they differ: a check that each key names
    /// everything its procedure draws from. Slower; `psanim check` turns it
    /// on.
    pub fn set_layer_cache_verify(&mut self, on: bool) {
        self.ctx.borrow_mut().layer_cache.verify = on;
    }

    /// The generations `cellsteps` has kept, to hand to another movie of
    /// the same source with [`Movie::share_cell_states`].
    pub(crate) fn cell_states(&self) -> crate::ca::States {
        self.ctx.borrow().cells.states()
    }

    /// Keep `cellsteps`' generations in `states`, shared with the movies
    /// that hold them: a render's workers compute each generation once
    /// between them, not once each (#94). The answers are the same.
    pub(crate) fn share_cell_states(&mut self, states: crate::ca::States) {
        self.ctx.borrow_mut().cells.share(states);
    }

    /// What `cachedlayer` keeps now and has done so far.
    pub fn layer_cache_stats(&self) -> LayerCacheStats {
        let c = self.ctx.borrow();
        let (hits, misses) = c.layer_cache.counts();
        LayerCacheStats {
            bytes: c.layer_cache.bytes(),
            entries: c.layer_cache.len(),
            hits,
            misses,
        }
    }

    /// Replace the value of signal `name` from now on: what a live host
    /// calls before each frame with the mouse position or an audio level.
    ///
    /// This and the other signal and event calls run no PostScript (they
    /// record a value for the next frame to read), so they cannot panic in
    /// the interpreter; on a poisoned movie they are harmless and the next
    /// render returns the panic.
    pub fn set_signal(&mut self, name: &str, value: f64) {
        self.ctx.borrow_mut().signals.set(name, value);
        self.inputs += 1;
    }

    /// Set the text signal `name` from now on, read with `textsignal`: a
    /// name to show, a title now playing. `None` forgets it, so the word
    /// gives its default. A text longer than [`crate::Signals::MAX_TEXT`]
    /// bytes is cut, at a character's boundary. The text is data: the
    /// program gets it as a string and nothing in it is run.
    pub fn set_text(&mut self, name: &str, text: Option<&str>) {
        self.ctx.borrow_mut().signals.set_text(name, text);
        self.inputs += 1;
    }

    /// Add an event at movie time `t` to the track `name`, for
    /// `sinceevent` and `eventcount`: what a live host calls when the viewer
    /// clicks or presses a key. See [`Signals::push_event`].
    pub fn push_event(&mut self, name: &str, t: f64) {
        self.ctx.borrow_mut().signals.push_event(name, t);
        self.inputs += 1;
    }

    /// Forget the events of the track `name`.
    pub fn clear_events(&mut self, name: &str) {
        self.ctx.borrow_mut().signals.clear_events(name);
        self.inputs += 1;
    }

    /// Add a reading of signal `name` taken at movie time `t`, keeping the
    /// earlier ones: what a live dashboard host calls with each new value,
    /// so `signalago` and `signalseries` can read the recent past and the
    /// movie can draw smoothly between readings (`/name 1 signalago` is the
    /// value a second ago, interpolated).
    pub fn record_signal(&mut self, name: &str, t: f64, value: f64) {
        self.ctx.borrow_mut().signals.record(name, t, value);
        self.inputs += 1;
    }

    /// Set a bank of signals in one call: `values[k]` becomes the signal
    /// `prefix.k`, read with `/prefix n signalbank` (the audio bands:
    /// `audio.band`, [`crate::audio`]). It is [`Movie::set_signal`] for
    /// each member.
    pub fn set_signal_bank(&mut self, prefix: &str, values: &[f64]) {
        self.ctx.borrow_mut().signals.set_bank(prefix, values);
        self.inputs += 1;
    }

    /// Record a reading of a bank of signals taken at movie time `t`:
    /// [`Movie::record_signal`] for each member `prefix.k`, except that the
    /// bank keeps [`crate::Signals::bank_cap`] samples per member (a million in
    /// all) instead of [`crate::Signals::MAX_RECORDED`] each.
    pub fn record_signal_bank(&mut self, prefix: &str, t: f64, values: &[f64]) {
        self.ctx.borrow_mut().signals.record_bank(prefix, t, values);
        self.inputs += 1;
    }

    /// Whether rendering the moment `time` now, with the signals and events
    /// as they are, would draw exactly the picture the last render drew. A
    /// live host asks before each frame and keeps the picture it has when
    /// the answer is yes: a status light whose signal held still sleeps.
    ///
    /// Yes only when the last render succeeded and that frame read no clock
    /// (`now`, `progress`, `frame`, a time scope, a component's clock...),
    /// or `time` is the same time, or `time` falls in the while after it that
    /// the frame promised would look the same (`steadyfor`); every signal and event it read answers as
    /// it did then, at `time`; and a stateful or persistent movie is at the
    /// same tick, or (a stateful movie) at a later one when the tick the
    /// frame shows promised `stepsettled`, the engine believes it, and what
    /// that tick read answers the same at the last tick's time. Anything
    /// unknown is a no. It runs no PostScript.
    ///
    /// It relies on the frame being a function of its time and inputs, which
    /// a pure movie's is: a frame that reads a file, or keeps state in
    /// global VM between frames, is assumed unchanged when they change.
    pub fn unchanged_at(&self, time: f64) -> bool {
        if self.poisoned.is_some() {
            return false;
        }
        let Some(drawn) = &self.last_drawn else {
            return false;
        };
        let ctx = self.ctx.borrow();
        let signals = &ctx.signals;
        let mut asleep = self.asleep.borrow_mut();
        let same = drawn.unchanged_at(&self.meta, signals, time, |log, then, now| {
            // Ticks already asked, on the same inputs, are not asked again.
            let from = match asleep.verified {
                Some((v, inputs)) if inputs == self.inputs && v >= then => v,
                _ => then,
            };
            let asks = now
                .saturating_sub(from)
                .saturating_mul(log.len().max(1) as u64);
            if asks > SETTLED_ASKS {
                return false;
            }
            let same = (from..now)
                .all(|k| log.answers_same(signals, reads::tick_time(&self.meta, k), true));
            if same {
                asleep.verified = Some((now.max(from), self.inputs));
            }
            same
        });
        if same && drawn.settled.is_some() {
            asleep.through = Some(asleep.through.map_or(time, |t| t.max(time)));
            if asleep
                .inputs
                .as_ref()
                .is_none_or(|(_, n)| *n != self.inputs)
            {
                asleep.inputs = Some((signals.clone(), self.inputs));
            }
        }
        drop(asleep);
        drop(ctx);
        if same {
            // Asleep: the spare pages kept for layers wait for the next
            // drawn frame. Above a few megabytes (a canvas the size of a
            // screen) they go now, so that many widgets resting in one
            // process do not each hold their layers' worth (#181); smaller
            // ones stay, so a clock that wakes once a second allocates none.
            let mut c = self.ctx.borrow_mut();
            let bytes: usize = c
                .spares
                .iter()
                .map(|(p, _)| p.width() as usize * p.height() as usize * 4)
                .sum();
            if bytes > SPARE_IDLE_BYTES {
                c.spares = Vec::new();
            }
        }
        same
    }

    /// What the last frame drawn read of the clock, the signals and the
    /// events; `None` when the last render failed or there has been none.
    /// The reads of a stateful or persistent movie's ticks are not listed:
    /// only the drawing decides whether a frame at the same tick changes.
    pub fn last_frame_reads(&self) -> Option<FrameReads> {
        self.last_drawn.as_ref().map(reads::Drawn::summary)
    }

    /// The names of the hit regions of the last frame drawn that hold the
    /// point (`x`, `y`), topmost (last tagged) first, each name once. The
    /// point is in canvas units with y up, as the `mousex` and `mousey`
    /// signals are: a host converts its pointer once, the same way for
    /// both. A frame's regions are the ones its drawing tagged with
    /// `hitregion` or `eohitregion` (the current path, in device space,
    /// where it was painted), so a host that slept through frames
    /// ([`Movie::unchanged_at`]) still asks the picture it shows. Empty
    /// before the first frame, after a frame that failed, and for a point
    /// off the canvas. Runs no PostScript.
    pub fn hits_at(&self, x: f64, y: f64) -> Vec<String> {
        if self.poisoned.is_some()
            || self.interp.poisoned().is_some()
            || self.last_drawn.is_none()
            || !x.is_finite()
            || !y.is_finite()
        {
            return Vec::new();
        }
        let (w, h) = self.interp.canvas_size();
        // PSCat's own base transform: the scale asked for, y flipped at the
        // canvas's pixel height (the rounded size would miss by a pixel).
        let scale = self.ctx.borrow().px_scale;
        let px = x * scale;
        let py = f64::from(h) - y * scale;
        if px < 0.0 || py < 0.0 || px >= f64::from(w) || py >= f64::from(h) {
            return Vec::new();
        }
        self.interp.hit_regions_at(px, py).unwrap_or_default()
    }

    /// Render frame `index` (time `index / fps`).
    pub fn render_frame(&mut self, index: u64) -> Result<Frame<'_>, Error> {
        let time = self.meta.time_of(index);
        self.render(index, time)
    }

    /// Render the moment `time` seconds in, which need not fall on a frame
    /// boundary. A live host calls this with its own clock.
    pub fn render_at(&mut self, time: f64) -> Result<Frame<'_>, Error> {
        let index = (time * self.meta.fps + 1e-9).floor().max(0.0) as u64;
        self.render(index, time)
    }

    fn render(&mut self, index: u64, time: f64) -> Result<Frame<'_>, Error> {
        let from_accum = self.guarded(Phase::Frame { index, time }, |m| {
            m.draw_reporting(index, time)
        })?;
        let (width, height) = self.interp.canvas_size();
        Ok(Frame {
            index,
            time,
            width,
            height,
            premultiplied: if from_accum {
                &self.blurred
            } else {
                self.interp.canvas_premultiplied_rgba8()
            },
        })
    }

    /// The frame about to be drawn ends a sleep on a settled step: run the
    /// ticks the host slept through on the inputs it slept on (a held
    /// signal set since then is not read by a tick before it changed).
    ///
    /// The sleep's inputs are dropped only once a frame is drawn: a wake
    /// cut short (by the host's stop flag, say) leaves the ticks in doubt,
    /// and the next try rolls back and runs them on those inputs again.
    fn wake(&mut self, time: f64) -> Result<(), Error> {
        let (slept, inputs) = {
            let asleep = self.asleep.borrow();
            let (Some(through), Some((inputs, _))) = (asleep.through, &asleep.inputs) else {
                return Ok(());
            };
            let slept = last_step_at(through.min(time), self.meta.tick_rate).max(0) as u64;
            if slept <= self.cursor && !self.stale {
                return Ok(());
            }
            (slept, inputs.clone())
        };
        let now = std::mem::replace(&mut self.ctx.borrow_mut().signals, inputs);
        let sought = self.seek(slept);
        self.ctx.borrow_mut().signals = now;
        sought
    }

    /// Whether the frame just drawn, at `ticks`, may sleep through the
    /// ticks after it: the tick it shows promised `stepsettled`, and the
    /// last frame drawn under such a promise, at another tick, is this
    /// picture exactly. A step that promises while it still moves keeps
    /// drawing (#358).
    fn believe_settled(&mut self, ticks: Option<u64>, drawn: &reads::Log) -> Option<reads::Log> {
        let (Some(ticks), Some(log)) = (ticks, self.frame_settled.take()) else {
            self.settled_seen = None;
            return None;
        };
        // A drawing that cannot hold at another time anyway is not hashed.
        if !drawn.may_hold() {
            self.settled_seen = None;
            return None;
        }
        let hash = hash_bytes(self.interp.canvas_premultiplied_rgba8());
        let seen = self.settled_seen.replace((ticks, hash));
        seen.is_some_and(|(t, h)| t != ticks && h == hash)
            .then_some(log)
    }

    /// [`Movie::draw`], with what the frame printed attached to its error,
    /// and what it read kept for [`Movie::unchanged_at`].
    fn draw_reporting(&mut self, index: u64, time: f64) -> Result<bool, Error> {
        if self.text_check {
            self.interp.clear_shown_text();
        }
        // A frame's hit regions are the ones its own drawing tagged: a
        // persistent movie's canvas is not erased between frames, and its
        // overlay tags again each time (#78).
        self.interp.clear_hit_regions();
        self.ctx.borrow_mut().text_moves.clear();
        self.last_drawn = None;
        self.frame_settled = None;
        self.ctx.borrow().reads.reset();
        let drawn = self.draw(index, time);
        if drawn.is_ok() {
            let ticks = reads::ticks_at(&self.meta, time);
            let log = self.ctx.borrow().reads.take();
            let settled = self.believe_settled(ticks, &log);
            *self.asleep.borrow_mut() = Asleep::default();
            self.last_drawn = Some(reads::Drawn {
                time,
                ticks,
                log,
                settled,
            });
        } else {
            // A sleep's inputs stay for the next try (#358).
            self.settled_seen = None;
        }
        match drawn {
            Err(mut e) => {
                if e.kind == "stackleft"
                    && let Some(message) = self.culprit(index, time, &e)
                {
                    e.message = message;
                }
                // What the frame printed before it failed is often the
                // clue: the error carries a copy (the movie keeps it too).
                e.printed = Printed {
                    text: self.output.clone(),
                    truncated: self.output_truncated,
                };
                e.text_warnings = self.text_warnings();
                Err(e)
            }
            ok => ok,
        }
    }

    /// Draw frame `index` at `time` onto the canvas; true when the frame
    /// is the motion-blur accumulation rather than the canvas.
    fn draw(&mut self, index: u64, time: f64) -> Result<bool, Error> {
        let phase = Phase::Frame { index, time };
        self.ctx.borrow().silent.note_frame(time);
        self.last_steps = 0;
        self.last_ticks = 0;
        // The frame shown last time may have been the painting plus an
        // overlay: put the painting itself back before anything else.
        if let Some(kept) = self.kept.take() {
            let _ = self.interp.swap_canvas(kept);
        }
        let mut from_accum = false;
        match self.meta.mode {
            Mode::Pure => match self.meta.motion_blur {
                None => self.draw_pure(index, time, phase)?,
                Some(mb) => {
                    let len = self.interp.canvas_premultiplied_rgba8().len();
                    self.accum.clear(len);
                    let drawn = self.draw_samples(index, time, phase, mb);
                    // The next frame has a budget of its own.
                    let (now, full) = (self.interp.limits(), self.frame_limits);
                    if now != full {
                        self.put_limits(phase, full)?;
                    }
                    drawn?;
                    self.accum.resolve(&mut self.blurred);
                    from_accum = true;
                }
            },
            Mode::Stateful => {
                let ticks = last_step_at(time, self.meta.tick_rate).max(0) as u64;
                self.mark_fresh(time, ticks);
                self.wake(time)?;
                self.seek(ticks)?;
                self.frame_settled = self
                    .tick_settled
                    .as_ref()
                    .filter(|(at, _)| *at == ticks)
                    .map(|(_, log)| log.clone());
                self.forget_tick_reads();
                // The drawing runs between a save and a restore of its own,
                // so it cannot change the simulation's state.
                let guard = self.take_save(phase, "save")?;
                self.begin(Running::Frame, index as i64, time, 1.0 / self.meta.fps);
                self.ctx.borrow_mut().set_step(ticks as i64 - 1);
                let drawn = self
                    .exec(phase, &self.draw_program(true))
                    .and_then(|()| self.check_stack(phase, &self.scene.clone()));
                self.give_back(phase, &guard)?;
                drawn?;
                self.check_layers(phase)?;
            }
            Mode::Persistent => {
                // Frame j of the declared rate is painted by tick j.
                let ticks = last_step_at(time, self.meta.tick_rate).max(0) as u64 + 1;
                self.mark_fresh(time, ticks);
                self.seek(ticks)?;
                self.forget_tick_reads();
                if let Some(overlay) = self.overlay.clone() {
                    // Draw the overlay on a copy; the painting is set aside.
                    let (w, h) = self.interp.canvas_size();
                    let copy = Page::from_premultiplied_rgba8(
                        w,
                        h,
                        self.interp.canvas_premultiplied_rgba8().to_vec(),
                    )
                    .ok_or_else(|| {
                        Error::new(phase, "internal", "the canvas could not be copied")
                    })?;
                    self.kept = self.interp.swap_canvas(copy).ok();
                    let guard = self.take_save(phase, "cleardictstack save")?;
                    self.begin(Running::Frame, index as i64, time, 1.0 / self.meta.fps);
                    {
                        let mut c = self.ctx.borrow_mut();
                        c.set_step(ticks as i64 - 1);
                        c.canvas = Canvas::Overlay;
                    }
                    let program = format!(
                        "clear cleardictstack grestoreall initgraphics {} srand {overlay} .framedone",
                        self.meta.seed
                    );
                    let drawn = self
                        .exec(phase, &program)
                        .and_then(|()| self.check_stack(phase, &overlay));
                    self.give_back(phase, &guard)?;
                    drawn?;
                    self.check_layers(phase)?;
                }
            }
        }
        Ok(from_accum)
    }

    /// Draw the moments of a motion-blurred frame and add them up. They are
    /// one frame's work: from the second on, each gets the steps and the
    /// time the ones before it left (#868).
    fn draw_samples(
        &mut self,
        index: u64,
        time: f64,
        phase: Phase,
        mb: MotionBlur,
    ) -> Result<(), Error> {
        let watch = stopwatch(self.frame_limits);
        for s in 0..mb.samples {
            if s > 0 {
                self.go_on_with_frame(phase, watch)?;
            }
            let offset = (f64::from(s) + 0.5) / f64::from(mb.samples) * mb.shutter / self.meta.fps;
            self.ctx.borrow().reads.set_offset(offset);
            self.draw_pure(index, time + offset, phase).map_err(|mut e| {
                if matches!(e.limit, Some("steps" | "time")) {
                    e.hint = Some(format!(
                        "All {} samples of a motion-blurred frame share its budget. Lower /MotionBlur or the detail, precompute in setup what does not change from frame to frame, or raise the budget.",
                        mb.samples
                    ));
                }
                e
            })?;
            self.accum.add(self.interp.canvas_premultiplied_rgba8());
        }
        Ok(())
    }

    /// Leave the interpreter what this frame, `watch` old, has not used of
    /// its steps and its time.
    fn go_on_with_frame(&mut self, phase: Phase, watch: Option<Instant>) -> Result<(), Error> {
        let full = self.frame_limits;
        if full.max_steps.is_none() && full.max_time.is_none() {
            return Ok(());
        }
        let left = left_of(full, self.last_steps, read(watch));
        let spent = left.max_steps == Some(0)
            || left.max_time.is_some_and(|t| t < Duration::from_millis(1));
        // PSCat cannot carry this count over a change of limits, and begun
        // again for each sample it would bound nothing: then the samples
        // keep the full caps, and stop once they have used them up.
        if full.max_interp_memory.is_some() && !spent {
            return Ok(());
        }
        self.put_limits(phase, left)
    }

    /// Change the limits part way through a frame's work.
    fn put_limits(&mut self, phase: Phase, limits: Limits) -> Result<(), Error> {
        relimit(&mut self.interp, limits, self.heap_base).map_err(|e| {
            // Never left running without the host's caps.
            let e = Error::new(phase, "internal", format!("the frame budget: {e}"));
            self.poisoned = Some(e.clone());
            e
        })
    }

    /// Drop what the ticks a frame just sought to read (#211). They ran at
    /// their own times, not the frame's, and their result is kept: a later
    /// frame at the same tick runs none of them again (and `unchanged_at`
    /// says no to any other tick), so only the drawing's reads decide
    /// whether it would change. Kept, a step's read was asked again at the
    /// frame's time, and could hide the drawing's read of the same input.
    fn forget_tick_reads(&self) {
        self.ctx.borrow().reads.reset();
    }

    fn begin(&mut self, running: Running, frame: i64, t: f64, dt: f64) {
        let mut c = self.ctx.borrow_mut();
        c.running = running;
        c.begin_moment(frame, t, dt);
        // Layers left by a frame that failed are dropped; the frame about
        // to be drawn erases whatever canvas is current.
        c.layers.clear();
        c.procs.clear();
    }

    fn exec(&mut self, phase: Phase, program: &str) -> Result<(), Error> {
        self.exec_keeping(phase, program, false).map_err(|(e, _)| e)
    }

    /// One of the engine's own save/restore programs, run on a stack that
    /// holds at most the save it takes or gives: [`Movie::exec`], and when
    /// a cap or the host's stop flag cuts the run short, the save still on
    /// the stack (the error's description would pop it to report it).
    fn plumb(&mut self, phase: Phase, program: &str) -> Result<(), (Error, Option<Value>)> {
        self.exec_keeping(phase, program, true)
    }

    fn exec_keeping(
        &mut self,
        phase: Phase,
        program: &str,
        keep: bool,
    ) -> Result<(), (Error, Option<Value>)> {
        let r = run_keeping(&mut self.interp, &self.ctx, phase, program, keep);
        if let Some(message) = self.interp.poisoned() {
            // PSCat contained a panic (this run's or an earlier one's):
            // read nothing more from the interpreter, and keep the first.
            let first = self
                .contained
                .get_or_insert_with(|| match &r {
                    Err((e, _)) => e.clone(),
                    Ok(()) => panic_error(phase, message),
                })
                .clone();
            return Err((first, None));
        }
        let noted = self.ctx.borrow_mut().after_run.take();
        let (text, steps) =
            noted.unwrap_or_else(|| (self.interp.utf8_text_findings(), self.interp.steps_used()));
        collect_byte_font_text(text, &mut self.byte_font_text, false);
        let printed = self.interp.captured_stdout();
        if !printed.is_empty() {
            push_output(&mut self.output, &mut self.output_truncated, printed);
            self.interp.capture_stdout();
        }
        if self.frame_limits.max_steps.is_some() {
            self.last_steps += steps;
        }
        r
    }

    /// A scene or step is called on an empty operand stack and must leave
    /// it empty. Anything left is a bug in the program more often than not
    /// (an operand a later operator was meant to take), and it would
    /// otherwise pass unseen.
    fn check_stack(&mut self, phase: Phase, who: &str) -> Result<(), Error> {
        let left = self.interp.operand_count();
        if left == 0 {
            return Ok(());
        }
        let s = |n: usize| if n == 1 { "" } else { "s" };
        let mut message = format!("`{who}` left {left} operand{} on the stack", s(left));
        let mut stack = Vec::new();
        let mut prints = Vec::new();
        while self.tracing || stack.len() < 6 {
            let Ok(v) = self.interp.pop_value() else {
                break;
            };
            if stack.len() < 6 {
                stack.push(short_repr(&v));
            }
            if self.tracing {
                // Slot `left - 1 - i` of the stack, 0 at the bottom.
                prints.push((left - 1 - prints.len(), crate::ctx::fingerprint(&v)));
            }
        }
        stack.reverse();
        self.interp.clear_operands();
        // The lowest value one of the movie's procedures returned and the
        // caller left there (see `ProcTrace`).
        if let Some(f) = prints
            .iter()
            .rev()
            .find_map(|(k, p)| self.ctx.borrow().procs.filled(*k, p).cloned())
        {
            message.push_str(&format!(
                "; `{}` returned with {} more operand{} than it was called with",
                f.inner,
                f.surplus,
                s(f.surplus)
            ));
            if f.outer != f.inner {
                message.push_str(&format!(" (called from `{}`)", f.outer));
            }
        }
        let mut e = Error::new(phase, "stackleft", message);
        let hint = format!(
            "`{who}` is called on an empty stack and must leave it empty. Something pushed a value nothing used: look for the values shown above. (The time is not passed as an operand; read it with `now`.)"
        );
        e.hint = crate::options::with_replaced(&self.ctx, Some(hint));
        e.stack = stack;
        Err(e)
    }

    /// The message of `e`, a `stackleft` from drawing frame `index` at
    /// `time`, naming the procedure that returned what was left, if one of
    /// the movie's own did. PSCat says nothing about where an operand came
    /// from, so the movie is loaded again with each procedure it defined
    /// wrapped to note the operand height as it is called and returns, and
    /// the frame is drawn again (`.pktrace`, `ProcTrace`). The answer is
    /// used only if that pass fails the same way, with the same values left.
    ///
    /// The same failure (phase, message and values, with no signal or event
    /// changed since) gets the same answer
    /// without looking again, and after [`MAX_CULPRIT_LOOKS`] different ones
    /// none is looked for: each look runs the movie's setup again.
    fn culprit(&mut self, index: u64, time: f64, e: &Error) -> Option<String> {
        if let Some(l) = self.culprits.iter().find(|l| {
            l.phase == e.phase
                && l.inputs == self.inputs
                && l.message == e.message
                && l.stack == e.stack
        }) {
            return l.found.clone();
        }
        if self.culprits.len() >= MAX_CULPRIT_LOOKS {
            return None;
        }
        let found = self.look_for_culprit(index, time, e);
        self.culprits.push(Looked {
            phase: e.phase,
            inputs: self.inputs,
            message: e.message.clone(),
            stack: e.stack.clone(),
            found: found.clone(),
        });
        found
    }

    fn look_for_culprit(&self, index: u64, time: f64, e: &Error) -> Option<String> {
        let (source, options) = self.retrace.as_deref()?;
        // A live host's signals, as they are now.
        let options = options.reading(self.ctx.borrow().signals.clone());
        let mut traced = catch_panic(Phase::Load, || {
            Movie::load_unguarded(source, &options, true)
        })
        .ok()?
        .ok()?;
        let t = traced.render(index, time).err()?;
        (t.kind == e.kind
            && t.phase == e.phase
            && t.stack == e.stack
            && t.message.len() > e.message.len()
            && t.message.starts_with(&e.message))
        .then_some(t.message)
    }

    /// What the program has printed (`print`, `=`, `==`, `pstack`) since
    /// the last call, as text. Printing is how a program is debugged:
    /// `psanim frame` shows it.
    ///
    /// Output is kept to 64 KB between calls; past that it is dropped and
    /// the text ends with `[output truncated at 64 KB]`. [`take_printed`]
    /// reports that as a flag too.
    ///
    /// [`take_printed`]: Movie::take_printed
    pub fn take_output(&mut self) -> String {
        self.take_printed().text
    }

    /// Like [`take_output`](Movie::take_output), saying whether the text
    /// was cut at 64 KB.
    /// What went wrong with text so far, one line each, for `check` and
    /// `frame` to report: a character no font had (PSCat drew its `.notdef`
    /// box), a font PSCat stood in for, and UTF-8 text shown in a font that
    /// reads bytes (stray accents or blanks). Each is said once for the
    /// movie's life, however many frames drew it; empty when all is well.
    pub fn text_warnings(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .interp
            .font_warnings()
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.strip_prefix("pscat: warning: ").unwrap_or(l).to_string())
            .collect();
        for f in &self.byte_font_text.fonts {
            let chars: Vec<String> = f.characters.iter().map(char::to_string).collect();
            if f.no_glyph {
                out.push(format!(
                    "UTF-8 text ({}{}) shown in /{}, a font with no glyph for those characters, so they draw as its .notdef{}. Show them in a face that reads UTF-8 (with `/pkstage use`: `/body 20 face`; `face` and `unicodefont` leave a pixel face reading bytes), or keep to the font's characters",
                    chars.join(" "),
                    if f.more { " ..." } else { "" },
                    f.font,
                    f.line.map(|l| format!(" (line {l})")).unwrap_or_default(),
                ));
                continue;
            }
            out.push(format!(
                "UTF-8 text ({}{}) shown in /{}, a font that reads one byte per character, so it draws stray accents or blanks{}. Select the font with `face`, or make it read UTF-8: /{} findfont unicodefont 24 scalefont setfont",
                chars.join(" "),
                if f.more { " ..." } else { "" },
                f.font,
                f.line.map(|l| format!(" (line {l})")).unwrap_or_default(),
                f.font
            ));
        }
        let more = self.byte_font_text.more_fonts();
        if more > 0 {
            out.push(format!(
                "UTF-8 text was also shown in at least {more} more font{} that read{} one byte per character (not named here)",
                if more == 1 { "" } else { "s" },
                if more == 1 { "s" } else { "" }
            ));
        }
        out
    }

    /// Record the text each frame draws, for [`Movie::frame_text`]; off by
    /// default. Recording changes no pixels.
    pub fn set_text_check(&mut self, on: bool) {
        self.interp.set_text_recording(on);
        self.text_check = on;
    }

    /// Record where each reel drawn starts its clips, for
    /// [`Movie::reel_joins`]; off by default. Recording changes no pixels.
    pub fn set_join_check(&mut self, on: bool) {
        self.ctx.borrow_mut().record_joins = on;
    }

    /// Look for keys where a `keyframes` or `keyat` track stops dead, for
    /// [`Movie::key_warnings`]; off by default. Looking changes no pixels.
    pub fn set_key_check(&mut self, on: bool) {
        self.ctx.borrow_mut().record_stops = on;
    }

    /// Note the options library words are given in the frames drawn, for
    /// [`Movie::option_warnings`]; off by default. Noting changes no pixels.
    pub fn set_option_check(&mut self, on: bool) {
        self.ctx.borrow_mut().note_options = on;
    }

    /// Options a library word was given and passed over, such as `/Colour`
    /// for `bars`, one line each: in setup, and in the frames drawn since
    /// [`Movie::set_option_check`] (#840). One that another word given the
    /// same keys does take is left out, and so is one that `source`, the
    /// movie's text, reads itself: one dictionary may serve several.
    pub fn option_warnings(&self, source: &str) -> Vec<String> {
        (self.ctx.borrow().options_given).warnings(source, self.interp.read_roots())
    }

    /// Lines a `textflow` set smaller than the /Size they were given, one
    /// remark each with both sizes, for `check` (#756): in setup, and in the
    /// frames drawn since [`Movie::set_option_check`]. A line without a /Size
    /// is as large as its box lets it be, and none is made of it.
    pub fn size_notes(&self) -> Vec<String> {
        self.ctx.borrow().shrunk.notes()
    }

    /// The keys where a track evaluated since [`Movie::set_key_check`] was
    /// turned on stops dead (#227): reached still moving and left from
    /// rest, the motion going on the same way, and not marked `/stop`. One
    /// line each, said once however many frames evaluated the track.
    pub fn key_warnings(&self) -> Vec<String> {
        let c = self.ctx.borrow();
        let mut out: Vec<String> = c
            .key_stops
            .iter()
            .take(MAX_KEY_WARNINGS)
            .map(crate::keystops::warning)
            .collect();
        if c.key_stops.len() > MAX_KEY_WARNINGS {
            out.push(format!(
                "and {} more keys where a track stops dead",
                c.key_stops.len() - MAX_KEY_WARNINGS
            ));
        }
        out
    }

    /// What went wrong in setup without failing, one line each, for `check`
    /// to report: operands the program's top level left on the stack (#721).
    /// A scene or step that leaves one is a `stackleft` error, but what
    /// setup leaves is dropped before the first frame. And names it had
    /// defined that a library loaded after them took over (#820). And a
    /// `tempo` set there that is none (#841). Empty when all is well.
    pub fn setup_warnings(&self) -> Vec<String> {
        let replaced = crate::options::replaced(&self.ctx.borrow());
        let mut warnings: Vec<String> = replaced.into_iter().collect();
        warnings.extend(self.ctx.borrow().tempos.warnings());
        let (left, top) = &self.setup_left;
        if *left == 0 {
            return warnings;
        }
        let (s, them) = if *left == 1 {
            ("", "it")
        } else {
            ("s", "them")
        };
        let shown = if top.is_empty() {
            String::new()
        } else {
            let more = if *left > top.len() { "... " } else { "" };
            format!(" (top last: {more}{})", top.join(" "))
        };
        warnings.push(format!(
            "setup left {left} operand{s} on the stack{shown}, and nothing used {them}: a value pushed by mistake, or an operator given one operand too many (`arc` takes 5, artkit's `ellipsearc` 6). The frames do not see {them}. To find the line, put `count =` between the lines of setup and run `psanim frame`"
        ));
        warnings
    }

    /// The event tracks the movie follows (`/name tempo`, `/name k
    /// eventtime`), in setup or in the frames rendered so far, that had no
    /// events when it asked: a soundtrack's beats without the soundtrack.
    /// `sinceevent` and `eventcount` do not count, since no event yet is
    /// their ordinary answer.
    ///
    /// Where a time of a million may be a missing event's, the movie is
    /// loaded again, with the signals it was first loaded with, and up to
    /// sixteen of its frames drawn: once as it is, and once for each track
    /// asked (eight at most), in at most a few times the steps.
    pub fn silent_tracks(&self) -> Vec<SilentTrack> {
        let again = self.retrace.as_deref();
        let c = self.ctx.borrow();
        crate::silent::look(self, &c.silent, again.map(|(s, o)| (s.as_str(), o)))
    }

    /// In a replay (`crate::silent::look`), the late times used so far.
    pub(crate) fn late_times(&self) -> crate::silent::Counts {
        self.ctx.borrow().silent.used()
    }

    /// For `psanim check`: whether loading the movie, the code before
    /// `animation` or its setup, read any `audio.*` signal or event track.
    /// If not, with another song it would have loaded the same.
    #[doc(hidden)]
    pub fn setup_read_song(&self) -> bool {
        self.setup_song
    }

    /// The steps the program's top level took, counted as
    /// [`Movie::last_frame_steps`] are.
    #[doc(hidden)]
    pub fn setup_steps(&self) -> u64 {
        self.setup_steps
    }

    /// The film times, in seconds, at which a reel drawn by the frames
    /// rendered since [`Movie::set_join_check`] was turned on starts a clip
    /// after its first (where a transition into it begins), in the order
    /// found. A reel counts once two different frames have drawn it with
    /// its clock at the same offset from the movie's: a reel in a held,
    /// sped-up or reversed scope is not listed.
    pub fn reel_joins(&self) -> Vec<f64> {
        self.ctx.borrow().reel_joins.clone()
    }

    /// For `psanim check`: where the transitions of those reels end, each
    /// with its length and the clip it leads into (`/name`, or its place in
    /// the reel), all in seconds, found as [`Movie::reel_joins`] are.
    #[doc(hidden)]
    pub fn reel_transitions(&self) -> Vec<(f64, f64, String)> {
        let c = self.ctx.borrow();
        c.reel_ends
            .iter()
            .map(|e| (e.end, e.length, e.clip.clone()))
            .collect()
    }

    /// For `psanim check`: where the transitions in the storyboards of placed
    /// components end, in the movie's time, each with its length, the beat it
    /// leads into and the component's name, found as [`Movie::reel_joins`]
    /// are. A component on a clock of another speed is not listed.
    #[doc(hidden)]
    pub fn component_transitions(&self) -> Vec<(f64, f64, String, String)> {
        let c = self.ctx.borrow();
        c.part_ends
            .iter()
            .map(|e| (e.end, e.length, e.beat.clone(), e.part.clone()))
            .collect()
    }

    /// The text the last frame drew, in drawing order, when
    /// [`Movie::set_text_check`] is on (empty otherwise): each string with
    /// its font, size and box in canvas units. For a stateful or persistent
    /// movie it includes what the ticks run to reach the frame drew. Text
    /// drawn in a motion's layer is where the motion placed it (the upright
    /// box around its box moved by every motion that placed it, nested ones
    /// composed, its size scaled with it; a wipe or a mask does not narrow
    /// it); text a
    /// `cachedlayer` put down from its keep is not listed.
    pub fn frame_text(&self) -> Vec<DrawnText> {
        // PSCat's device y runs down from the raster's own (rounded) height.
        let s = self.meta.scale;
        let ph = f64::from(self.meta.pixel_height);
        let mut shown = self.interp.shown_text().unwrap_or_default();
        // Each moved string's four corners, carried through every motion
        // that placed it, innermost first (as they ended); the upright box
        // is taken once, after the last, so an inner turn undone by an
        // outer one does not leave the box enlarged (#596).
        let mut corners: Vec<Option<[(f64, f64); 4]>> = vec![None; shown.len()];
        let mut gone = vec![false; shown.len()];
        for mv in &self.ctx.borrow().text_moves {
            // A range past the record's end was drawn before something
            // cleared the record (a page device that `grestore` put
            // back): stale, so it moves nothing.
            if mv.from >= mv.to || mv.to > shown.len() {
                continue;
            }
            if mv.gone {
                gone[mv.from..mv.to].fill(true);
                continue;
            }
            let m = mv.m;
            let det = (m[0] * m[3] - m[1] * m[2]).abs();
            for (t, c) in shown[mv.from..mv.to]
                .iter_mut()
                .zip(&mut corners[mv.from..mv.to])
            {
                let [x0, y0, x1, y1] = t.bbox;
                let at = c.get_or_insert([(x0, y0), (x1, y0), (x0, y1), (x1, y1)]);
                *at = at.map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
                t.size *= det.sqrt();
            }
        }
        for (t, c) in shown.iter_mut().zip(corners) {
            if let Some(c) = c {
                let lo = |f: fn(&(f64, f64)) -> f64| c.iter().map(f).fold(f64::INFINITY, f64::min);
                let hi =
                    |f: fn(&(f64, f64)) -> f64| c.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
                t.bbox = [lo(|c| c.0), lo(|c| c.1), hi(|c| c.0), hi(|c| c.1)];
            }
        }
        shown
            .into_iter()
            .zip(gone)
            .filter(|(_, g)| !g)
            .map(|(t, _)| DrawnText {
                size: t.size / s,
                bbox: [
                    t.bbox[0] / s,
                    (ph - t.bbox[3]) / s,
                    t.bbox[2] / s,
                    (ph - t.bbox[1]) / s,
                ],
                text: t.text,
                font: t.font,
            })
            .collect()
    }

    /// The fonts [`Movie::text_warnings`] already names for UTF-8 text
    /// shown in a font that reads bytes.
    pub fn byte_text_fonts(&self) -> Vec<String> {
        self.byte_font_text
            .fonts
            .iter()
            .map(|f| f.font.clone())
            .chain(self.byte_font_text.more.iter().cloned())
            .collect()
    }

    /// The sounds the movie's ticks made (`sound`, in a simulation's
    /// `step` or a persistent movie's scene) since the last call, oldest
    /// first, each stamped with its tick's time. A live host takes them
    /// after each render and plays the ones not marked
    /// [`catchup`](crate::Sound::catchup); see `docs/audio.md`, "Sound
    /// out". At most [`MAX_SOUNDS`](crate::sound::MAX_SOUNDS) are kept
    /// between calls; past that the oldest are dropped and counted.
    pub fn take_sounds(&mut self) -> crate::sound::Sounds {
        self.sounds.take()
    }

    pub fn take_printed(&mut self) -> Printed {
        Printed {
            text: std::mem::take(&mut self.output),
            truncated: std::mem::take(&mut self.output_truncated),
        }
    }

    fn pop_save(&mut self, phase: Phase) -> Result<Value, Error> {
        self.interp
            .pop_value()
            .map_err(|_| Error::new(phase, "internal", "the checkpoint was lost"))
    }

    fn push_save(&mut self, phase: Phase, save: &Value) -> Result<(), Error> {
        self.interp
            .push_value(save)
            .map_err(|_| Error::new(phase, "internal", "the checkpoint could not be restored"))
    }

    fn check_layers(&mut self, phase: Phase) -> Result<(), Error> {
        let open = self.ctx.borrow().layers.len();
        if open == 0 {
            return Ok(());
        }
        // Put the frame's own canvas back so the next frame starts sound.
        let base = self.ctx.borrow_mut().layers.drain(..).next();
        if let Some(base) = base {
            let _ = self.interp.swap_canvas(base);
        }
        Err(Error::new(
            phase,
            "unclosedlayer",
            format!("{open} layer(s) opened with beginlayer were never closed"),
        )
        .hint(
            "every beginlayer needs an `alpha endlayer`; `alpha { ... } faded` pairs them for you",
        ))
    }

    /// The PostScript that draws one frame: a clean graphics state, the
    /// seed, optionally a fresh canvas, then the scene, on an empty operand
    /// stack. The scene reads the time with `now`.
    fn draw_program(&self, fresh_canvas: bool) -> String {
        let mut p = String::from("clear cleardictstack grestoreall initgraphics ");
        if fresh_canvas {
            p.push_str(&self.ground());
        }
        p.push_str(&format!(
            "{} srand {} .framedone",
            self.meta.seed, self.scene
        ));
        p
    }

    /// Erase to the declared background.
    fn ground(&self) -> String {
        match self.meta.background {
            Some([r, g, b]) => format!(
                "erasepage {r:?} {g:?} {b:?} setrgbcolor 0 0 {} {} rectfill 0 setgray ",
                self.meta.width, self.meta.height
            ),
            None => "erasepage ".to_string(),
        }
    }

    fn reset_canvas(&mut self) -> Result<(), Error> {
        let ground = format!("grestoreall initgraphics {}", self.ground());
        self.exec(Phase::Setup, &ground)
    }

    fn draw_pure(&mut self, index: u64, time: f64, phase: Phase) -> Result<(), Error> {
        self.begin(Running::Frame, index as i64, time, 1.0 / self.meta.fps);
        self.rollback(0, phase)?;
        let program = self.draw_program(true);
        self.exec(phase, &program)?;
        self.check_stack(phase, &self.scene.clone())?;
        self.check_layers(phase)
    }

    /// Roll the interpreter back to checkpoint `k`, discarding the ones
    /// after it, and take that checkpoint again (a save object is spent by
    /// its restore).
    fn rollback(&mut self, k: usize, phase: Phase) -> Result<(), Error> {
        self.checkpoints.truncate(k + 1);
        self.interp.clear_operands();
        let save = self.checkpoints[k].save.clone();
        self.push_save(phase, &save)?;
        if let Err((e, left)) = self.plumb(phase, "cleardictstack restore save") {
            // A cap or the stop flag, read at the end of the run, can stop
            // it after `restore` spent the checkpoint's save (#276). A save
            // left on the stack is the old one (nothing ran) or the new one
            // (all of it ran); either way restoring to it and saving again
            // lands on the checkpoint. None left: `restore` ran, `save` did
            // not.
            if !cut_short(&e) {
                return Err(e);
            }
            match left {
                Some(save) => {
                    self.push_save(phase, &save)?;
                    self.unbudgeted(phase, "cleardictstack restore save")?;
                }
                None => self.unbudgeted(phase, "cleardictstack save")?,
            }
        }
        self.checkpoints[k].save = self.pop_save(phase)?;
        self.cursor = self.checkpoints[k].tick;
        self.stale = false;
        // The tick that reached it ran before: what it read is not known.
        self.tick_settled = None;
        Ok(())
    }

    /// Take a save with `program` (which ends in `save`) and return it. A
    /// cap or the stop flag that cuts the run short does not cut the
    /// engine's bookkeeping short (#276): the save is taken without them.
    fn take_save(&mut self, phase: Phase, program: &str) -> Result<Value, Error> {
        self.interp.clear_operands();
        match self.plumb(phase, program) {
            Ok(()) => self.pop_save(phase),
            // It ran to the end, and the cap was read after.
            Err((e, Some(save))) if cut_short(&e) => Ok(save),
            Err((e, None)) if cut_short(&e) => {
                self.unbudgeted(phase, program)?;
                self.pop_save(phase)
            }
            Err((e, _)) => Err(e),
        }
    }

    /// Restore `guard`, the save [`Movie::take_save`] took before a frame's
    /// drawing, whatever the drawing left on the stacks, and even when the
    /// host's stop flag is still up or the frame's time has run out.
    fn give_back(&mut self, phase: Phase, guard: &Value) -> Result<(), Error> {
        self.interp.clear_operands();
        let given = self.push_save(phase, guard).and_then(|()| {
            match self.plumb(phase, "cleardictstack restore") {
                Ok(()) => Ok(()),
                // Stopped before `restore` took the save.
                Err((e, Some(save))) if cut_short(&e) => {
                    self.push_save(phase, &save)?;
                    self.unbudgeted(phase, "cleardictstack restore")
                }
                // It ran, and the cap was read after.
                Err((e, None)) if cut_short(&e) => Ok(()),
                Err((e, _)) => Err(e),
            }
        });
        if given.is_err() {
            // What the drawing changed may still be in place.
            self.stale = true;
        }
        given
    }

    /// Run one of the engine's own save/restore programs again, after the
    /// same program was cut short, with no time cap and no stop flag (the
    /// two that are read after a run that already did its work), then put
    /// the frame's caps and the flag back. A step cap stays: the program's
    /// names are looked up like any other, so a movie that redefined
    /// `restore` would otherwise run its own code without a bound. The
    /// frame's memory cap stays too, its count started again from here.
    fn unbudgeted(&mut self, phase: Phase, program: &str) -> Result<(), Error> {
        let mut limits = Limits::none().with_max_steps(PLUMBING_STEPS);
        if let Some(max) = self.frame_limits.max_memory {
            limits = limits.with_max_memory(max);
        }
        // What they are now: a motion-blurred frame may be part way through.
        let now = self.interp.limits();
        self.interp
            .set_limits(limits)
            .map_err(|e| Error::new(phase, "internal", e.to_string()))?;
        self.interp.set_interrupt(None);
        let ran = self.exec(phase, program);
        self.interp.set_interrupt(self.interrupt.clone());
        self.heap_base = pscat::memtrack::live_bytes();
        self.put_limits(phase, now)?;
        ran
    }

    /// Bring the simulation to exactly `target` ticks applied. A tick
    /// stopped part way (by its budget, say) leaves the simulation, or a
    /// persistent movie's painting, between two ticks: then the next seek
    /// starts from a checkpoint.
    fn seek(&mut self, target: u64) -> Result<(), Error> {
        let sought = self.seek_unmarked(target);
        if sought.is_err() {
            self.stale = true;
        }
        sought
    }

    fn seek_unmarked(&mut self, target: u64) -> Result<(), Error> {
        if target < self.cursor || self.stale {
            let k = self
                .checkpoints
                .iter()
                .rposition(|c| c.tick <= target)
                .unwrap_or(0);
            let phase = Phase::Step {
                tick: self.checkpoints[k].tick,
                time: 0.0,
            };
            self.rollback(k, phase)?;
            // What the ticks from the checkpoint on said and no host took
            // yet is said again (or not, on new inputs) as they run again.
            if let Some(m) = self.sounds.retract_from(self.checkpoints[k].tick) {
                self.fresh_from = Some(self.fresh_from.map_or(m, |f| f.min(m)));
            }
            if self.meta.mode == Mode::Persistent {
                match self.checkpoints[k].canvas.clone() {
                    Some(pixels) => {
                        let (w, h) = self.interp.canvas_size();
                        let page =
                            Page::from_premultiplied_rgba8(w, h, pixels).ok_or_else(|| {
                                Error::new(
                                    phase,
                                    "internal",
                                    "a canvas checkpoint has the wrong size",
                                )
                            })?;
                        let _ = self.interp.swap_canvas(page);
                    }
                    None => self.reset_canvas()?,
                }
            }
        }
        while self.cursor < target {
            self.tick()?;
            self.last_ticks += 1;
        }
        Ok(())
    }

    /// Start a step of a persistent movie from the canvas's 8-bit pixels
    /// alone. PSCat keeps a 16-bit shadow of the pixels translucent fills
    /// composite into, and drops it whenever the canvas is swapped: for
    /// the overlay (each frame shown) and for a checkpoint (each seek). Left
    /// to that, a step's translucent fill came out a level apart depending
    /// on whether the frames before it were shown, so a movie played and
    /// the same movie sought to a frame differed. So the shadow is dropped
    /// wherever one of those paths might: before every step of a movie with
    /// an overlay, and before each step a checkpoint starts from in one
    /// without. A movie without an overlay keeps it between checkpoints,
    /// so a faint veil laid every step still fades all the way (8 bits
    /// alone stall it once a step would move a pixel under half a level).
    ///
    /// The shadow is dropped with PSCat's `Interp::drop_fill_shadow`
    /// (PSCatLabs/pscat#1506), which touches no pixel. (It used to be done
    /// by swapping a spare page in and straight back out, since a swap
    /// clears the shadow.)
    fn settle_canvas(&mut self) {
        self.interp.drop_fill_shadow();
    }

    /// Apply one tick: advance the simulation, and for a persistent movie
    /// paint that tick's frame over the canvas. The sounds the tick said
    /// are kept only if it finished: one cut short runs again.
    fn tick(&mut self) -> Result<(), Error> {
        let tick = self.cursor;
        let dt = 1.0 / self.meta.tick_rate;
        let time = tick as f64 * dt;
        let phase = Phase::Step { tick, time };
        self.ctx.borrow_mut().sounding = Some(Vec::new());
        let ran = self.run_tick(tick, time, dt);
        let said = self.ctx.borrow_mut().sounding.take().unwrap_or_default();
        ran?;
        self.cursor += 1;
        // `tick / rate`, not `tick * dt`: 3 / 10 is 0.3, 3 * 0.1 is not.
        self.keep_sounds(tick, tick as f64 / self.meta.tick_rate, said);
        if self.cursor.is_multiple_of(self.checkpoint_every) {
            let save = self.take_save(phase, "cleardictstack grestoreall save")?;
            let canvas = (self.meta.mode == Mode::Persistent)
                .then(|| self.interp.canvas_premultiplied_rgba8().to_vec());
            self.checkpoints.push(Checkpoint {
                tick: self.cursor,
                save,
                canvas,
            });
            self.thin_checkpoints();
        }
        Ok(())
    }

    /// Stamp the sounds tick `tick` said with its time and keep them for
    /// [`Movie::take_sounds`], marking those of a tick run only to catch up.
    fn keep_sounds(&mut self, tick: u64, time: f64, said: Vec<crate::sound::Said>) {
        let catchup = self.fresh_from.is_some_and(|f| tick < f);
        if !catchup {
            self.fresh_from = Some(tick + 1);
        }
        for s in said {
            self.sounds.push(
                tick,
                crate::sound::Sound {
                    t: time,
                    name: s.name,
                    opts: s.opts,
                    catchup,
                },
            );
        }
    }

    /// Before the ticks for a frame at `time` run (up to `target` applied):
    /// on the first frame, or one earlier than the last (a loop, a seek
    /// back), the ticks it runs to reach the step a frame one interval (at
    /// the movie's FPS) before it would show are catch-up; the rest are
    /// fresh, as in play. Otherwise a tick that runs again stays catch-up.
    fn mark_fresh(&mut self, time: f64, target: u64) {
        // The ticks a frame one frame interval before would have reached:
        // the ones after it are this frame's own, as in play.
        let before = time - 1.0 / self.meta.fps;
        let first = if before < 0.0 {
            0
        } else {
            let k = last_step_at(before, self.meta.tick_rate).max(0) as u64;
            k + u64::from(self.meta.mode == Mode::Persistent)
        };
        let back = self.last_frame_time.is_some_and(|l| time < l - 1e-9);
        self.last_frame_time = Some(time);
        self.fresh_from = match self.fresh_from {
            None => Some(first),
            // Gone back (a loop, a seek, a retry from earlier): fresh from
            // the frame's own ticks. Ticks already run stay catch-up unless
            // a rollback runs them again.
            Some(f) if back => Some(f.min(if target < self.cursor {
                first
            } else {
                first.max(self.cursor)
            })),
            keep => keep,
        };
    }

    /// Run tick `tick`'s `step`, and a persistent movie's scene for it.
    fn run_tick(&mut self, tick: u64, time: f64, dt: f64) -> Result<(), Error> {
        let phase = Phase::Step { tick, time };
        // Each tick gets its own seed: `rand` inside `step` is repeatable
        // on replay, and differs from tick to tick.
        let seed =
            (mix64(self.meta.seed as u64 ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15)) >> 33) as i64;
        self.tick_settled = None;
        if let Some(step) = self.step.clone() {
            self.begin(Running::Step, tick as i64, time, dt);
            {
                let mut c = self.ctx.borrow_mut();
                c.step_settled = false;
                c.reads.reset();
            }
            self.exec(
                phase,
                &format!("clear cleardictstack grestoreall initgraphics {seed} srand {step}"),
            )?;
            self.check_stack(phase, &step)?;
            if self.meta.mode == Mode::Stateful {
                let c = self.ctx.borrow();
                if c.step_settled {
                    self.tick_settled = Some((tick + 1, c.reads.take()));
                }
            }
        }
        if self.meta.mode == Mode::Persistent {
            let phase = Phase::Frame { index: tick, time };
            if self.overlay.is_some() || tick.is_multiple_of(self.checkpoint_every) {
                self.settle_canvas();
            }
            let guard = self.take_save(phase, "cleardictstack save")?;
            self.begin(Running::Frame, tick as i64, time, dt);
            self.ctx.borrow_mut().canvas = Canvas::Kept;
            let drawn = self
                .exec(phase, &self.draw_program(false))
                .and_then(|()| self.check_stack(phase, &self.scene.clone()));
            self.give_back(phase, &guard)?;
            drawn?;
            self.check_layers(phase)?;
        }
        Ok(())
    }

    /// A live host in `run` mode ticks past the declared duration for as
    /// long as it stays open, and a checkpoint every two seconds of that
    /// added up (a persistent movie's holds its whole canvas: 230 KB at
    /// 240 by 240, #358). Every checkpoint within the duration is kept, so
    /// a seek in it is as quick as before; past it only the newest few,
    /// which is all a live clock moving forward needs (and a tick cut
    /// short while catching up still resumes from a recent one). A seek
    /// back past the duration replays from an older one: slower, the same
    /// frame.
    fn thin_checkpoints(&mut self) {
        let past = |c: &Checkpoint| c.tick > self.duration_ticks;
        if self.checkpoints.iter().filter(|c| past(c)).count() > CHECKPOINTS_PAST_DURATION
            && let Some(k) = self.checkpoints.iter().position(past)
        {
            self.checkpoints.remove(k);
        }
    }

    /// The checkpoints a stateful or persistent movie holds and the canvas
    /// bytes they keep, for the tests that bound them (#358).
    #[doc(hidden)]
    pub fn checkpoint_memory(&self) -> (usize, usize) {
        let canvas = self
            .checkpoints
            .iter()
            .map(|c| c.canvas.as_ref().map_or(0, Vec::len))
            .sum();
        (self.checkpoints.len(), canvas)
    }
}

/// The checkpoints past the declared duration a movie keeps (the newest),
/// about two seconds apart.
const CHECKPOINTS_PAST_DURATION: usize = 4;

/// The most input reads [`Movie::unchanged_at`] asks again in one call to
/// prove the ticks since a settled frame read the same; past it the frame
/// is drawn (which runs those ticks anyway) and the sleep starts over.
const SETTLED_ASKS: u64 = 65_536;

/// The most bytes of spare layer pages a movie keeps while it sleeps
/// ([`Movie::unchanged_at`]): 8 MiB, a 1920 by 1080 page.
const SPARE_IDLE_BYTES: usize = 8 << 20;

/// A live host sleeping on a settled step (#358), since the last frame
/// drawn.
#[derive(Default)]
struct Asleep {
    /// Every tick before this many ticks applied was asked again and read
    /// what the settled tick read, on the inputs as they were at that
    /// count of the host's input changes.
    verified: Option<(u64, u64)>,
    /// The latest time [`Movie::unchanged_at`] slept through.
    through: Option<f64>,
    /// The inputs then, and that count. The frame that wakes runs the ticks
    /// up to `through` on them, as a host drawing every frame would have,
    /// and only the ones after it on the inputs as they are now.
    inputs: Option<(crate::signals::Signals, u64)>,
}

/// A clock for the time cap of `limits`, if there is one; none on wasm32,
/// where reading it panics and PSCat enforces no time cap.
fn stopwatch(limits: Limits) -> Option<Instant> {
    (limits.max_time.is_some() && !cfg!(target_arch = "wasm32")).then(Instant::now)
}

fn read(watch: Option<Instant>) -> Duration {
    watch.map_or(Duration::ZERO, |began| began.elapsed())
}

/// What is left of `limits` after `steps` and `time`.
fn left_of(mut limits: Limits, steps: u64, time: Duration) -> Limits {
    limits.max_steps = limits.max_steps.map(|max| max.saturating_sub(steps));
    limits.max_time = limits.max_time.map(|max| max.saturating_sub(time));
    limits
}

/// Put `limits` on for work already begun: the heap's growth is still
/// counted from `heap_base`, where `set_limits` alone would count it from
/// now.
fn relimit(interp: &mut Interp, limits: Limits, heap_base: usize) -> Result<(), String> {
    interp.set_limits(limits).map_err(|e| e.to_string())?;
    if limits.max_memory.is_some() {
        interp.set_memory_base(heap_base);
    }
    Ok(())
}

/// Register the operators and apply the host's policy to a new interpreter.
fn configure(interp: &mut Interp, ctx: &Rc<RefCell<Ctx>>, options: &Options) -> Result<(), Error> {
    crate::ops::install(interp, ctx);
    interp.quiet_stderr();
    interp.capture_stdout();
    // UTF-8 shown in a byte font draws stray accents; say so (it changes
    // nothing drawn and no step count).
    interp.set_utf8_text_check(true);
    interp.set_interrupt(options.interrupt.clone());
    if let Some(roots) = &options.read_roots {
        interp
            .set_read_roots(roots)
            .map_err(|e| Error::new(Phase::Load, "options", format!("read root: {e}")))?;
    }
    Ok(())
}

/// Start `rand` and the noise operators from `seed`, before the program runs.
fn seed_random(interp: &mut Interp, ctx: &Rc<RefCell<Ctx>>, seed: i64) -> Result<(), Error> {
    run(
        interp,
        ctx,
        Phase::Setup,
        &format!("{seed} srand {seed} noiseseed"),
    )
}

fn host_params(params: &BTreeMap<String, Param>) -> BTreeMap<String, Value> {
    params
        .iter()
        .map(|(k, v)| (k.clone(), v.to_value()))
        .collect()
}

/// The step cap on a rerun of the engine's own save/restore plumbing
/// ([`Movie::unbudgeted`]): far above the three steps it takes.
const PLUMBING_STEPS: u64 = 10_000;

/// The run was stopped from outside the program, by a cap on its steps,
/// time or memory or by the host's stop flag, rather than by an error of
/// its own.
fn cut_short(e: &Error) -> bool {
    matches!(e.kind.as_str(), "limitexceeded" | "interrupt")
}

/// Run `program`, turning a PostScript error into an [`Error`] that says
/// where in the movie it happened.
/// The word is still the prelude's own procedure (saved by the prelude as
/// `.prelude-<name>`), not one the program put in its place.
fn is_prelude_word(interp: &mut Interp, name: &str) -> bool {
    let saved = format!(".prelude-{name}");
    if interp.lookup(&saved).is_none() {
        return false;
    }
    // systemdict on top, so the program's own `load` or `eq` are not used.
    let probe = format!("systemdict begin /{name} load /{saved} load eq end");
    let same =
        interp.run_str(&probe).is_ok() && matches!(interp.pop_value(), Ok(Value::Bool(true)));
    interp.clear_operands();
    same
}

thread_local! {
    /// The phase this thread's interpreter was last asked to run, so that a
    /// caught panic can say where in the movie it happened: [`run`] sets
    /// it, [`catch_panic`] resets it.
    static RUNNING: Cell<Phase> = const { Cell::new(Phase::Load) };
}

/// Run `f`, turning a panic inside it into an error of kind `panic` that
/// names the panic's message and the phase (frame and time, step, setup)
/// the interpreter was running. `Ok` is what `f` returned; `Err` is the
/// panic. `start` is the phase reported if it panics before running any
/// PostScript.
///
/// This is the engine's only `catch_unwind`, and it sits only at the public
/// entries that run PostScript ([`Movie::load`], and through
/// [`Movie::guarded`] the renders and [`Movie::string_snapshot`]). It
/// catches only in a build that unwinds: the browser build (`[profile.wasm]`)
/// has `panic = "abort"`, where a panic still ends the process.
///
/// `AssertUnwindSafe` is sound here because nothing `f` may have left
/// half-updated is relied on again. In [`Movie::load`] everything `f` built
/// is dropped as it unwinds. In [`Movie::guarded`] the movie is poisoned:
/// no later call runs its interpreter or reads its canvas. What a poisoned
/// movie still touches is plain data with no invariant spanning it: the
/// setters write the signal table in the context (a `RefCell` whose borrow
/// the unwinding released), and [`Movie::text_warnings`] reads the
/// interpreter's font-warning text. Neither drives the interpreter.
fn catch_panic<T>(start: Phase, f: impl FnOnce() -> T) -> Result<T, Error> {
    RUNNING.with(|r| r.set(start));
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|payload| {
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "no message".to_string());
        panic_error(RUNNING.with(Cell::get), &message)
    })
}

/// The error of kind `panic` for a panic with `message` in `phase`, the
/// same whether PSCat contained it (`PsError::Panicked`) or
/// [`catch_panic`] caught it.
fn panic_error(phase: Phase, message: &str) -> Error {
    Error::new(phase, "panic", format!("the engine panicked: {message}"))
        .hint("this is a bug in psanim or PSCat, not in the movie: please report it with the movie. Load the movie again to go on (a movie that panicked renders nothing more)")
}

fn run(
    interp: &mut Interp,
    ctx: &Rc<RefCell<Ctx>>,
    phase: Phase,
    program: &str,
) -> Result<(), Error> {
    run_keeping(interp, ctx, phase, program, false).map_err(|(e, _)| e)
}

/// [`run`]; with `keep`, a run stopped by a cap or the host's stop flag
/// that left one operand hands it back, taken off the stack before the
/// error is described.
fn run_keeping(
    interp: &mut Interp,
    ctx: &Rc<RefCell<Ctx>>,
    phase: Phase,
    program: &str,
    keep: bool,
) -> Result<(), (Error, Option<Value>)> {
    RUNNING.with(|r| r.set(phase));
    ctx.borrow_mut().after_run = None;
    let Err(err) = interp.run_str(program) else {
        return Ok(());
    };
    let stopped = err.limit().is_some() || matches!(err, PsError::Interrupted);
    let left = if keep && stopped && interp.operand_count() == 1 {
        interp.pop_value().ok()
    } else {
        None
    };
    let e = match err {
        // PSCat contained a panic and poisoned the interpreter: ask it
        // nothing more (`describe` would read its error details).
        PsError::Panicked(message) => panic_error(phase, &message),
        // `PsError` is `#[non_exhaustive]`: every other error, today's and
        // tomorrow's, is described from the interpreter's error details.
        err => describe(interp, ctx, phase, &err),
    };
    Err((e, left))
}

/// Load psanim's prelude under a name of its own, so that a line PSCat
/// reports for one of its procedures is not read as a line of the movie.
fn load_prelude(interp: &mut Interp, ctx: &Rc<RefCell<Ctx>>) -> Result<(), Error> {
    let shield = lib_shield(&ctx.borrow());
    interp.set_main_file_name(Some(PRELUDE_FILE));
    let r = run(interp, ctx, Phase::Setup, &shield)
        .and_then(|()| run(interp, ctx, Phase::Setup, PRELUDE));
    interp.set_main_file_name(None);
    r
}

/// The program that defines `.libshield`: every operator psanim registered,
/// under its own name, as a procedure that calls it. The prelude's `bind`
/// looks names up through it while a file loads with `run`, so a PSCat
/// library's own local named like a psanim word (mathkit's /span) is not
/// bound to psanim's operator (#283).
fn lib_shield(ctx: &Ctx) -> String {
    let mut s = String::from("/.libshield <<\n");
    for name in &ctx.natives {
        s.push_str(&format!("/{name} {{//{name}}}\n"));
    }
    s.push_str(">> readonly def\n");
    s
}

/// The name the movie's own text is read under. PSCat records where a
/// procedure was written only for a text that has a name (every `run_str`
/// is a text whose line 1 is its own, and a frame runs a different one), so
/// the movie is given this one while it loads; a backtrace line that
/// carries it is a line of the movie, and is shown without a file.
pub(crate) const MOVIE_FILE: &str = "<movie>";

/// The name the prelude is read under: a frame that carries it is the
/// engine's own plumbing, and is left out of a backtrace.
pub(crate) const PRELUDE_FILE: &str = "<psanim prelude>";

/// Run the movie's source (its setup), named so that its procedures know
/// their lines.
fn load_movie(interp: &mut Interp, ctx: &Rc<RefCell<Ctx>>, source: &str) -> Result<(), Error> {
    interp.set_main_file_name(Some(MOVIE_FILE));
    ctx.borrow_mut().source = source.into();
    let r = run(interp, ctx, Phase::Setup, source);
    interp.set_main_file_name(None);
    r
}

/// Whether `name`, to the code that failed, is still the prelude's or a
/// library's (`.base` in the prelude holds them), not the movie's own.
fn is_psanims(interp: &mut Interp, name: &str) -> bool {
    // An operator is what it is; a native word's name may have another.
    if matches!(interp.lookup(name), Some(Value::Other(o)) if o.type_name() == "operatortype") {
        return true;
    }
    // systemdict on top, so the movie's own `load` or `eq` are not used.
    let probe = format!(
        "systemdict begin userdict /.base get dup /{name} known {{ /{name} get /{name} load eq }} {{ pop false }} ifelse end"
    );
    let same =
        interp.run_str(&probe).is_ok() && matches!(interp.pop_value(), Ok(Value::Bool(true)));
    interp.clear_operands();
    same
}

fn describe(interp: &mut Interp, ctx: &Rc<RefCell<Ctx>>, phase: Phase, err: &PsError) -> Error {
    let d = interp.error_details(err);
    let mut e = Error::new(phase, d.name, "");
    e.command = d.command.clone();
    e.limit = d.limit.map(|l| l.name());
    // Only setup runs program text directly; a frame's "line" would be a
    // line of the engine's own one-line driver.
    if phase == Phase::Setup {
        e.line = d.line;
        e.file = d.file;
    }
    e.message = match (&d.command, d.limit, &d.detail) {
        (_, Some(limit), _) => format!("the {} budget ran out ({limit})", phase.name()),
        (_, _, Some(detail)) => format!("syntax error: {detail}"),
        // A command with spaces in it is no name: it is a sentence, raised
        // as an error for want of a better way (PSCat's libraries do it for
        // a missing prerequisite: `drykit needs (lib/paintkit.ps) run
        // first`). Say it as it is.
        (Some(c), _, _) if is_sentence(c) => c.clone(),
        (Some(c), _, _) if d.name == "undefined" => format!("undefined name `{c}`"),
        (Some(c), _, _) => format!("{} in `{c}`", d.name),
        (None, _, _) => d.name.to_string(),
    };
    // An operator that knew better than the PostScript error's name, if
    // the error is the one it raised (a `stopped` may have caught that one
    // and a different error escaped since).
    let (failure, hint) = {
        let mut c = ctx.borrow_mut();
        let ours = c
            .hint_op
            .take()
            .is_some_and(|op| d.command.as_deref() == Some(&*op));
        let (f, h) = (c.failure.take(), c.hint.take());
        if ours { (f, h) } else { (None, None) }
    };
    if let Some((kind, message)) = failure {
        e.kind = kind.to_string();
        e.message = message;
    }
    // A `raise`: the error is its rangecheck, whether it escaped at once or
    // was caught, cleaned up after and stopped again. (A `raise` given the
    // wrong operand fails as something else, and is reported as that.)
    let raised = (d.name == "rangecheck" && d.command.as_deref() == Some("raise"))
        .then(|| ctx.borrow().raised.clone())
        .flatten();
    let is_raised = raised.is_some();
    if let Some(message) = raised {
        e.kind = "raised".to_string();
        e.message = message;
    }
    // The program's own procedures; the prelude's plumbing (a combinator's
    // `{ exec .timepop }`) would only be noise between them.
    e.backtrace = d
        .backtrace
        .iter()
        .filter(|f| f.file.as_deref() != Some(PRELUDE_FILE))
        // A library's private procedure: it has no file, a movie's has.
        .filter(|f| f.file.is_some() || !f.procedure.as_deref().is_some_and(|n| n.starts_with('.')))
        .filter(|f| {
            !f.excerpt.split_whitespace().any(|w| {
                let w = w.trim_start_matches(['{', '>', '-']);
                w.starts_with('.') && w[1..].starts_with(|c: char| c.is_ascii_alphabetic())
            }) && f
                .procedure
                .as_deref()
                .is_none_or(|n| crate::api::lookup(n).is_none())
        })
        .map(|f| crate::error::TraceLine {
            procedure: f.procedure.clone(),
            excerpt: f.excerpt.clone(),
            line: f.line,
            file: f.file.clone().filter(|n| n != MOVIE_FILE),
        })
        .collect();
    // What the failing operator was looking at.
    let mut stack = Vec::new();
    let mut top = Vec::new();
    while stack.len() < 6 {
        match interp.pop_value() {
            Ok(v) => {
                stack.push(short_repr(&v));
                if top.len() < 2 {
                    top.push(v);
                }
            }
            Err(_) => break,
        }
    }
    stack.reverse();
    e.stack = stack;
    interp.clear_operands();
    // A word of psanim's that found too few operands, not the operator it
    // found that out in.
    let short = (d.command.as_deref())
        .filter(|_| e.kind == "stackunderflow")
        .and_then(|c| crate::short::word(&d.backtrace, c))
        .filter(|s| {
            let after = (interp.utf8_text_findings(), interp.steps_used());
            ctx.borrow_mut().after_run = Some(after);
            // (The operator that failed is what it is, whatever its name
            // means now.)
            s.names()
                .all(|name| d.command.as_deref() == Some(name) || is_psanims(interp, name))
        });
    if let Some(s) = short {
        e.message = format!("stackunderflow in `{}`", s.word.name);
    }
    // The program's own message needs no gloss.
    e.hint = if is_raised {
        None
    } else {
        hint.or_else(|| short.map(crate::short::hint))
            .or_else(|| mod_of_a_real(d.name, d.command.as_deref(), &top))
            .or_else(|| explain(d.name, d.command.as_deref()))
    };
    if e.limit.is_none() && !is_raised {
        let after = (interp.utf8_text_findings(), interp.steps_used());
        ctx.borrow_mut().after_run.get_or_insert(after);
        let source = ctx.borrow().source.clone();
        let fact = crate::redefined::fact(interp, &source, &d.backtrace, &e);
        e.hint = match (fact, e.hint) {
            (Some(fact), Some(hint)) => Some(format!("{fact} {hint}")),
            (fact, hint) => fact.or(hint),
        };
    }
    if e.limit.is_none() {
        e.hint = crate::options::with_replaced(ctx, e.hint);
    }
    e
}

/// What the probe pass found out.
struct Probed {
    /// The dictionary `animation` was given, if it was called.
    decl: Option<Value>,
    /// Seconds the program's code before `animation` took, when a clock
    /// was given and `animation` was called.
    seconds: Option<f64>,
    /// That code printed something. (The text is dropped with the probe's
    /// interpreter: the real pass prints it again, once.)
    printed: bool,
    /// That code read the sound (`audio.*`).
    song: bool,
}

/// Run the program in a throwaway interpreter until `animation` is called,
/// and return the dictionary it was given. A program that never calls it
/// runs to its end here and gets the defaults.
///
/// `seed` is the one asked for ([`Options::seed`]), so what the declaration
/// computes from random numbers is what the film will draw (#781). With
/// `None` the pass runs on a new interpreter's own state, whatever `/Seed`
/// the program declares: it is not known until the pass has read it
/// ([`Movie::seed_note`] says when that shows). That state is seed 1, but 0
/// for PSCat's noise operators (`gnoise2`), whose frames then use 1; seeding
/// them here would change the length of films rendered with no seed asked for.
fn probe(
    source: &str,
    options: &Options,
    seed: Option<i64>,
    signals: Signals,
) -> Result<Probed, Error> {
    let mut interp = Interp::with_page(64, 64).expect("a small page");
    let ctx = Rc::new(RefCell::new(Ctx::new()));
    {
        let mut c = ctx.borrow_mut();
        c.probing = true;
        c.running = Running::Probe;
        c.params = host_params(&options.params);
        c.signals = signals;
        c.base_dir = options.base_dir.clone();
        c.begin_moment(0, 0.0, 1.0 / 30.0);
    }
    configure(&mut interp, &ctx, options)?;
    interp
        .set_limits(options.budget.setup)
        .map_err(|e| Error::new(Phase::Load, "options", e.to_string()))?;
    if let Some(seed) = seed {
        ctx.borrow_mut().seed = seed;
        seed_random(&mut interp, &ctx, seed)?;
    }
    load_prelude(&mut interp, &ctx)?;
    let started = options.clock.map(|clock| clock());
    load_movie(&mut interp, &ctx, source)?;
    let seconds = options
        .clock
        .zip(started)
        .map(|(clock, started)| clock() - started);
    let decl = ctx.borrow_mut().decl.take();
    let called = decl.is_some();
    let song = ctx.borrow().reads.song();
    Ok(Probed {
        song,
        seconds: seconds.filter(|_| called),
        printed: called && !interp.captured_stdout().is_empty(),
        decl,
    })
}

/// The `animation` dictionary, read and checked.
struct Declaration {
    title: Option<String>,
    description: Option<String>,
    width: u32,
    height: u32,
    fps: f64,
    /// The rate the program declared, before any override: a persistent
    /// movie paints at this rate whatever the output rate is.
    declared_fps: f64,
    duration: f64,
    seed: i64,
    background: Option<[f64; 3]>,
    looping: bool,
    cuts: Vec<f64>,
    cues: Vec<crate::sound::Cue>,
    type_floor: Option<f64>,
    type_floor_spans: Vec<[f64; 3]>,
    bleed: Vec<[f64; 2]>,
    scene: String,
    step: Option<String>,
    step_declared: bool,
    step_rate: f64,
    persist: bool,
    motion_blur: Option<MotionBlur>,
}

pub(crate) const DECLARATION_KEYS: &[&str] = &[
    "Size",
    "Duration",
    "FPS",
    "Seed",
    "Background",
    "Title",
    "Description",
    "Loop",
    "Cuts",
    "Cues",
    "TypeFloor",
    "Bleed",
    "Scene",
    "Step",
    "StepRate",
    "Persist",
    "MotionBlur",
    "Shutter",
    "Publish",
];

impl Declaration {
    fn read(decl: Option<&Value>) -> Result<Declaration, Error> {
        let bad = |key: &str, want: &str| {
            Error::new(
                Phase::Load,
                "declaration",
                format!("/{key} in the animation dictionary must be {want}"),
            )
        };
        let mut d = Declaration {
            title: None,
            description: None,
            width: 1280,
            height: 720,
            fps: 30.0,
            declared_fps: 30.0,
            duration: 5.0,
            seed: 1,
            background: Some([0.0, 0.0, 0.0]),
            looping: false,
            cuts: Vec::new(),
            cues: Vec::new(),
            type_floor: None,
            type_floor_spans: Vec::new(),
            bleed: Vec::new(),
            scene: "scene".into(),
            step: Some("step".into()),
            step_declared: false,
            step_rate: 0.0,
            persist: false,
            motion_blur: None,
        };
        let entries: &[(String, Value)] = match decl {
            Some(Value::Dict(e)) => e,
            _ => &[],
        };
        let mut samples = None;
        let mut shutter = 0.5;
        for (key, v) in entries {
            match key.as_str() {
                "Size" => {
                    let size = v.as_numbers().filter(|s| s.len() == 2);
                    let ok = size.as_ref().is_some_and(|s| {
                        s.iter()
                            .all(|x| x.fract() == 0.0 && (1.0..=8000.0).contains(x))
                    });
                    let Some(s) = size.filter(|_| ok) else {
                        return Err(bad("Size", "[width height], whole numbers from 1 to 8000"));
                    };
                    (d.width, d.height) = (s[0] as u32, s[1] as u32);
                }
                "Duration" => {
                    d.duration = v
                        .as_f64()
                        .ok_or_else(|| bad("Duration", "a number of seconds"))?
                }
                "FPS" => d.fps = v.as_f64().ok_or_else(|| bad("FPS", "a number"))?,
                "Seed" => d.seed = v.as_i64().ok_or_else(|| bad("Seed", "an integer"))?,
                "Background" => {
                    d.background = match v {
                        Value::Null => None,
                        Value::Name(n) if n == "transparent" => None,
                        _ => {
                            let c = v.as_numbers().filter(|c| c.len() == 3).ok_or_else(|| {
                                bad(
                                    "Background",
                                    "[r g b] with components 0..1, or /transparent",
                                )
                            })?;
                            Some([
                                c[0].clamp(0.0, 1.0),
                                c[1].clamp(0.0, 1.0),
                                c[2].clamp(0.0, 1.0),
                            ])
                        }
                    }
                }
                "Title" => {
                    d.title = Some(
                        v.as_text()
                            .ok_or_else(|| bad("Title", "a string"))?
                            .to_string(),
                    )
                }
                "Description" => {
                    d.description = Some(
                        v.as_text()
                            .ok_or_else(|| bad("Description", "a string"))?
                            .to_string(),
                    );
                }
                "Loop" => d.looping = v.as_bool().ok_or_else(|| bad("Loop", "true or false"))?,
                "Cuts" => {
                    d.cuts = v
                        .as_numbers()
                        .filter(|c| c.iter().all(|t| t.is_finite() && *t >= 0.0))
                        .ok_or_else(|| {
                            bad("Cuts", "an array of times in seconds, like [4 12.5]")
                        })?;
                }
                "Cues" => {
                    d.cues = crate::sound::cues_of(v).map_err(|e| {
                        Error::new(
                            Phase::Load,
                            "declaration",
                            format!("/Cues in the animation dictionary{e}"),
                        )
                    })?;
                }
                "TypeFloor" => {
                    let ok = |f: &f64| f.is_finite() && *f >= 0.0;
                    let bad_floor = || {
                        bad(
                            "TypeFloor",
                            "a size in canvas units, 0 or more, like 8, or an array of spans in seconds each followed by its size, start then end then size, like [12 20 4]",
                        )
                    };
                    if let Some(f) = v.as_f64() {
                        d.type_floor = Some(Some(f).filter(ok).ok_or_else(bad_floor)?);
                        d.type_floor_spans.clear();
                    } else {
                        d.type_floor_spans = v
                            .as_numbers()
                            .filter(|b| {
                                b.len() % 3 == 0
                                    && b.iter().all(ok)
                                    && b.chunks(3).all(|p| p[0] <= p[1])
                            })
                            .map(|b| b.chunks(3).map(|p| [p[0], p[1], p[2]]).collect())
                            .ok_or_else(bad_floor)?;
                        d.type_floor = None;
                    }
                }
                "Bleed" => {
                    d.bleed = v
                        .as_numbers()
                        .filter(|b| {
                            b.len() % 2 == 0
                                && b.iter().all(|t| t.is_finite() && *t >= 0.0)
                                && b.chunks(2).all(|p| p[0] <= p[1])
                        })
                        .map(|b| b.chunks(2).map(|p| [p[0], p[1]]).collect())
                        .ok_or_else(|| {
                            bad(
                                "Bleed",
                                "an array of time spans in seconds, start then end, like [51 55]",
                            )
                        })?;
                }
                "Persist" => {
                    d.persist = v.as_bool().ok_or_else(|| bad("Persist", "true or false"))?
                }
                "Scene" => match v {
                    Value::Name(n) => d.scene = n.clone(),
                    _ => {
                        return Err(bad(
                            "Scene",
                            "the name of the drawing procedure, like /scene",
                        ));
                    }
                },
                "Step" => match v {
                    Value::Name(n) => {
                        d.step = Some(n.clone());
                        d.step_declared = true;
                    }
                    Value::Null => d.step = None,
                    _ => {
                        return Err(bad(
                            "Step",
                            "the name of the simulation procedure, like /step",
                        ));
                    }
                },
                "StepRate" => {
                    d.step_rate = v
                        .as_f64()
                        .ok_or_else(|| bad("StepRate", "ticks per second"))?
                }
                "MotionBlur" => {
                    samples = Some(v.as_i64().filter(|n| (0..=64).contains(n)).ok_or_else(|| {
                        bad(
                            "MotionBlur",
                            "the number of samples per frame, 2 to 64 (0 for none)",
                        )
                    })? as u32);
                }
                "Shutter" => {
                    shutter = v
                        .as_f64()
                        .ok_or_else(|| bad("Shutter", "a fraction of the frame, 0..1"))?
                }
                // Read by a movie that places this one (`componentvalue`);
                // checked when setup ends.
                "Publish" => {}
                other => {
                    let mut e = Error::new(
                        Phase::Load,
                        "declaration",
                        format!("the animation dictionary has an unknown key /{other}"),
                    );
                    e.hint = Some(match closest(other, DECLARATION_KEYS.iter().copied()) {
                        Some(near) => format!("did you mean /{near}?"),
                        None => format!(
                            "the keys are {}",
                            DECLARATION_KEYS
                                .iter()
                                .map(|k| format!("/{k}"))
                                .collect::<Vec<_>>()
                                .join(" ")
                        ),
                    });
                    return Err(e);
                }
            }
        }
        d.declared_fps = d.fps;
        let own_rate = d.step_rate != 0.0;
        if !own_rate {
            d.step_rate = d.fps;
        }
        if !(d.step_rate.is_finite() && d.step_rate > 0.0 && d.step_rate <= 10_000.0) {
            return Err(if own_rate {
                bad("StepRate", "above 0 and at most 10000")
            } else {
                bad("FPS", "above 0 and at most 1000")
            });
        }
        if let Some(n) = samples.filter(|n| *n >= 2) {
            d.motion_blur = Some(MotionBlur {
                samples: n,
                shutter,
            });
        }
        Ok(d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::test_panic;

    /// #181: a sleeping movie gives back its spare layer pages above
    /// [`SPARE_IDLE_BYTES`], and keeps smaller ones; either way the next
    /// frame is drawn the same.
    #[test]
    fn a_sleeping_movie_drops_large_spare_pages() {
        let scene = |w: u32, h: u32| {
            format!(
                "<< /Size [{w} {h}] /Duration 2 /FPS 10 >> animation
                 /scene {{ 0.5 {{ 1 0 0 setrgbcolor 0 0 20 20 rectfill }} faded }} def"
            )
        };
        for ((w, h), dropped) in [((2000, 1200), true), ((200, 100), false)] {
            let mut m = Movie::load(&scene(w, h), &Options::default()).unwrap();
            let first = m.render_at(0.0).unwrap().premultiplied.to_vec();
            assert!(!m.ctx.borrow().spares.is_empty());
            assert!(m.unchanged_at(1.0));
            assert_eq!(m.ctx.borrow().spares.is_empty(), dropped, "{w}x{h}");
            assert_eq!(m.render_at(1.0).unwrap().premultiplied, &first[..]);
        }
    }

    /// `/Cues` (#194) is read at `animation` into the meta, and a bad one
    /// is the declaration's error.
    #[test]
    fn cues_are_declared() {
        let m = Movie::load(
            "[ /a 1 /b 1 ] storyboard
             << /Size [64 48] /Duration storylength /Cues [ [ /b beat /thud 0.5 ] [ 0.25 (c4) ] ] >> animation
             /scene { } def",
            &Options::default(),
        )
        .unwrap();
        let cues = &m.meta().cues;
        assert_eq!(cues.len(), 2);
        assert_eq!(
            (cues[0].t, cues[0].name.as_str(), cues[0].opts.gain),
            (1.0, "thud", Some(0.5))
        );
        assert_eq!(cues[1].name, "c4");
        assert_eq!(m.meta().to_json()["cues"][0]["opts"]["Gain"], 0.5);
        let e = Movie::load(
            "<< /Cues [ [ 1 /thud 2 ] ] >> animation /scene { } def",
            &Options::default(),
        )
        .err()
        .unwrap();
        assert_eq!(e.kind, "declaration");
        assert!(
            e.message.contains("/Cues") && e.message.contains("gain from 0 to 1"),
            "{}",
            e.message
        );
    }

    const SPIN: &str = "<< /Size [64 48] /Duration 1 /FPS 10 >> animation
        /scene { 32 24 translate now 90 mul rotate 0.9 0.3 0.1 setrgbcolor -10 -10 20 20 rectfill } def";

    /// Unset the hook even when an assertion fails, so another test on
    /// this thread is not hit by it.
    struct Unset;
    impl Drop for Unset {
        fn drop(&mut self) {
            test_panic::set(None);
        }
    }

    #[test]
    fn a_panic_in_a_frame_poisons_that_movie_only() {
        let _unset = Unset;
        let mut bystander = Movie::load(SPIN, &Options::default()).unwrap();
        let mut movie = Movie::load(SPIN, &Options::default()).unwrap();
        let before = movie.render_frame(5).unwrap().premultiplied.to_vec();

        test_panic::set(Some("now"));
        let e = match movie.render_frame(5) {
            Err(e) => e,
            Ok(_) => panic!("the frame rendered through a panic"),
        };
        test_panic::set(None);
        assert_eq!(e.kind, "panic");
        assert_eq!(
            e.phase,
            Phase::Frame {
                index: 5,
                time: 0.5
            }
        );
        assert!(e.message.contains("test panic in `now`"), "{e}");
        let text = e.to_string();
        assert!(text.contains("frame 5 (t=0.500s)"), "{text}");
        assert_eq!(movie.poisoned(), Some(&e));
        // PSCat contained it (pscat#1560): the run returned an error and
        // the interpreter is poisoned, nothing unwound into the engine.
        assert_eq!(movie.interp.poisoned(), Some("test panic in `now`"));

        // Poisoned: every later call that runs PostScript says the same,
        // whatever it asks for, and the calls that run none still work.
        assert_eq!(movie.render_frame(0).err().as_ref(), Some(&e));
        assert_eq!(movie.render_at(0.25).err().as_ref(), Some(&e));
        assert_eq!(movie.string_snapshot().err().as_ref(), Some(&e));
        movie.set_signal("x", 1.0);
        movie.push_event("click", 0.1);
        let _ = movie.text_warnings();
        let _ = movie.take_printed();
        assert_eq!(movie.render_frame(5).err().as_ref(), Some(&e));
        drop(movie);

        // Another movie on the same thread, loaded before and after, still
        // renders, and draws what an untouched movie draws.
        assert_eq!(
            bystander.render_frame(5).unwrap().premultiplied,
            &before[..]
        );
        let mut fresh = Movie::load(SPIN, &Options::default()).unwrap();
        assert_eq!(fresh.render_frame(5).unwrap().premultiplied, &before[..]);
    }

    #[test]
    fn a_panic_in_setup_is_a_load_error() {
        let _unset = Unset;
        let src = format!("{SPIN}\n/t0 now def");
        test_panic::set(Some("now"));
        let e = match Movie::load(&src, &Options::default()) {
            Err(e) => e,
            Ok(_) => panic!("the movie loaded through a panic"),
        };
        test_panic::set(None);
        assert_eq!(e.kind, "panic");
        assert_eq!(e.phase, Phase::Setup);
        assert!(e.message.contains("test panic in `now`"), "{e}");
        assert!(
            e.hint
                .as_deref()
                .unwrap_or("")
                .contains("Load the movie again")
        );
        Movie::load(&src, &Options::default())
            .unwrap()
            .render_frame(3)
            .unwrap();
    }

    #[test]
    fn a_panic_in_a_step_names_the_step() {
        let _unset = Unset;
        let src = "<< /Size [32 32] /Duration 2 /FPS 10 /Step /advance >> animation
            /n 0 def
            /advance { /n n now add def } def
            /scene { n 0.01 mul setgray clippath fill } def";
        let mut movie = Movie::load(src, &Options::default()).unwrap();
        movie.render_frame(2).unwrap();
        test_panic::set(Some("now"));
        let Err(e) = movie.render_frame(9) else {
            panic!("the step ran through a panic")
        };
        test_panic::set(None);
        assert_eq!(e.kind, "panic");
        assert!(matches!(e.phase, Phase::Step { .. }), "{:?}", e.phase);
        assert_eq!(movie.render_frame(2).err().as_ref(), Some(&e));
    }

    /// A stateful frame cleans up after its scene fails (it puts the
    /// operand stack and the save back, then restores). After a contained
    /// panic that cleanup meets a poisoned interpreter; the error is still
    /// the scene's panic, and the movie is poisoned with it.
    #[test]
    fn a_panic_in_a_stateful_scene_is_reported_once() {
        let _unset = Unset;
        let src = "<< /Size [32 32] /Duration 2 /FPS 10 /Step /advance >> animation
            /n 0 def
            /advance { /n n 1 add def } def
            /scene { now pop n 0.01 mul setgray clippath fill } def";
        let mut movie = Movie::load(src, &Options::default()).unwrap();
        movie.render_frame(2).unwrap();
        test_panic::set(Some("now"));
        let Err(e) = movie.render_frame(4) else {
            panic!("the scene ran through a panic")
        };
        test_panic::set(None);
        assert_eq!(e.kind, "panic");
        assert_eq!(
            e.phase,
            Phase::Frame {
                index: 4,
                time: 0.4
            }
        );
        assert!(e.message.contains("test panic in `now`"), "{e}");
        assert_eq!(movie.poisoned(), Some(&e));
        assert_eq!(movie.render_frame(2).err().as_ref(), Some(&e));
    }

    /// psanim's own `catch_unwind` stays as the second line of defence, for
    /// a panic outside any PSCat run: it is the same error PSCat's
    /// containment gives.
    #[test]
    fn a_panic_outside_a_run_is_caught_too() {
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let caught = catch_panic(Phase::Setup, || -> () { panic!("not in a run") });
        std::panic::set_hook(hook);
        let e = caught.unwrap_err();
        assert_eq!(e, panic_error(Phase::Setup, "not in a run"));
        assert_eq!(e.kind, "panic");
        assert_eq!(e.message, "the engine panicked: not in a run");
    }

    // --- a frame stopped by its budget (#276) -------------------------------

    /// A scene with the engine's save/restore plumbing, a `save` and a
    /// `gsave` of its own, a pkmotion layer and an open `beginlayer`, in
    /// each mode. The stateful one saves and restores in its step too.
    fn stop_sources() -> Vec<(&'static str, String)> {
        let draw = "save gsave 0.3 0.5 0.2 setrgbcolor 0 0 32 24 rectfill grestore \
            0.5 [/rise 0.8] { 0.9 0.3 0.1 setrgbcolor 4 4 12 12 rectfill } enters \
            beginlayer 0 0 1 setrgbcolor now 20 mul 8 10 10 rectfill 0.5 endlayer restore";
        vec![
            (
                "pure",
                format!(
                    "<< /Size [32 24] /Duration 3 /FPS 10 >> animation /pkmotion use
                     /scene {{ {draw} }} def"
                ),
            ),
            (
                "motion-blurred",
                format!(
                    "<< /Size [32 24] /Duration 3 /FPS 10 /MotionBlur 3 >> animation /pkmotion use
                     /scene {{ {draw} }} def"
                ),
            ),
            (
                "stateful",
                format!(
                    "<< /Size [32 24] /Duration 3 /FPS 10 >> animation /pkmotion use
                     /n 0 def
                     /step {{ save 40 array pop restore /n n 1 add def }} def
                     /scene {{ {draw} n 0.04 mul setgray 0 0 4 4 rectfill }} def"
                ),
            ),
            (
                "persistent",
                format!(
                    "<< /Size [32 24] /Duration 3 /FPS 10 /Persist true >> animation /pkmotion use
                     /scene {{ save frame 8 mod 4 mul 20 4 4 rectfill
                       frame 2 mod 0 eq {{ {draw} }} if restore }} def"
                ),
            ),
        ]
    }

    fn pixels(m: &mut Movie, k: u64) -> Vec<u8> {
        match m.render_frame(k) {
            Ok(f) => f.premultiplied.to_vec(),
            Err(e) => panic!("frame {k}: {e}"),
        }
    }

    /// Put `limits` on the frames of `m` from now on, as loading with them
    /// would.
    fn cap(m: &mut Movie, limits: Limits) {
        m.interp.set_limits(limits).unwrap();
        m.frame_limits = limits;
    }

    /// Stop one frame with `limitexceeded` at every step it takes (the
    /// engine's own rollback, guards and checkpoints included): the frames
    /// after it render as a fresh handle renders them. Frame 4 to 9 stays
    /// inside the first checkpoint's span; frame 18 to 23 takes the
    /// checkpoint at tick 20, and frame 21 after it rolls back to it.
    #[test]
    fn a_frame_stopped_by_its_step_budget_leaves_later_frames_whole() {
        for (mode, src) in stop_sources() {
            for (from, stop) in [(4, 9), (18, 23)] {
                let after = [stop, stop + 1, stop - 2, 3];
                let mut fresh = Movie::load(&src, &Options::default()).unwrap();
                let want: Vec<Vec<u8>> = after.iter().map(|&k| pixels(&mut fresh, k)).collect();
                // How many steps the frame takes, after `from`, in all.
                let mut m = Movie::load(&src, &Options::default()).unwrap();
                pixels(&mut m, from);
                cap(&mut m, Limits::none().with_max_steps(u64::MAX));
                pixels(&mut m, stop);
                let total = m.last_frame_steps();
                let mut caps: Vec<u64> = (1..=48).collect();
                while *caps.last().unwrap() <= total {
                    let next = caps.last().unwrap() * 23 / 20;
                    caps.push(next);
                }
                let mut stopped = 0;
                for n in caps {
                    let mut m = Movie::load(&src, &Options::default()).unwrap();
                    pixels(&mut m, from);
                    cap(&mut m, Limits::none().with_max_steps(n));
                    if let Err(e) = m.render_frame(stop) {
                        assert_eq!(e.kind, "limitexceeded", "{mode}, cap {n}: {e}");
                        stopped += 1;
                    }
                    cap(&mut m, Limits::none());
                    for (k, want) in after.iter().zip(&want) {
                        assert!(
                            pixels(&mut m, *k) == *want,
                            "{mode}: frame {k} after frame {stop} stopped at {n} steps differs from a fresh handle's"
                        );
                    }
                }
                assert!(
                    stopped > 40,
                    "{mode}: only {stopped} caps stopped frame {stop}"
                );
            }
        }
    }

    /// The samples of a motion-blurred frame share its step budget (#868):
    /// a cap one sample is well inside stops the frame, one the whole frame
    /// is inside draws what no cap does, and the next frame has it all.
    #[test]
    fn the_samples_of_a_blurred_frame_share_its_steps() {
        let src = "<< /Size [16 8] /Duration 2 /FPS 10 /MotionBlur 8 >> animation
            /scene { 5000 { } repeat now 0.4 mul setgray now 8 mul 0 8 8 rectfill } def";
        let mut free = Movie::load(src, &Options::default()).unwrap();
        let mut m = Movie::load(src, &Options::default()).unwrap();
        cap(&mut m, Limits::none().with_max_steps(u64::MAX));
        pixels(&mut m, 3);
        let total = m.last_frame_steps();
        assert!(total > 8 * 5000, "{total}");
        for k in [4, 5] {
            cap(&mut m, Limits::none().with_max_steps(total + 100));
            assert!(pixels(&mut m, k) == pixels(&mut free, k), "frame {k}");
            assert!(pixels(&mut m, k + 1) == pixels(&mut free, k + 1));
            cap(&mut m, Limits::none().with_max_steps(total / 2));
            let Err(e) = m.render_frame(k) else {
                panic!("the samples of frame {k} took {total} steps on half of them")
            };
            assert_eq!((&*e.kind, e.limit), ("limitexceeded", Some("steps")), "{e}");
            assert!(e.hint.unwrap().contains("All 8 samples"));
            assert_eq!(m.interp.limits(), m.frame_limits);
        }
    }

    /// And its time: a cap of four samples' worth stops a frame of 16.
    #[test]
    fn the_samples_of_a_blurred_frame_share_its_time() {
        let src = "<< /Size [8 8] /Duration 2 /FPS 10 /MotionBlur 16 >> animation
            /scene { 300000 { 1 pop } repeat } def";
        let mut m = Movie::load(src, &Options::default()).unwrap();
        // Under a cap it never meets, which looks at the clock as often; the
        // quickest of three, as a machine that stalls makes one look long.
        cap(
            &mut m,
            Limits::none().with_max_time(Duration::from_secs(1000)),
        );
        let whole = (0..3)
            .map(|_| {
                let began = Instant::now();
                pixels(&mut m, 3);
                began.elapsed()
            })
            .min()
            .unwrap();
        cap(&mut m, Limits::none().with_max_time(whole / 4));
        let Err(e) = m.render_frame(3) else {
            panic!("a frame of {whole:?} passed a cap of a quarter of it")
        };
        assert_eq!((&*e.kind, e.limit), ("limitexceeded", Some("time")), "{e}");
        assert_eq!(m.interp.limits(), m.frame_limits);
    }

    /// The recovery of a guard cut short runs `restore` by name again, so a
    /// movie that redefined it gets a bounded run there too, not a hang.
    #[test]
    fn a_redefined_restore_is_bounded_in_the_recovery() {
        let src = "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
            /n 0 def /step { /n n 1 add def } def
            /restore { { } loop } def
            /scene { 0 0 8 8 rectfill } def";
        let opts = Options {
            budget: Budget {
                setup: Limits::none(),
                frame: Limits::none().with_max_time(std::time::Duration::from_millis(100)),
            },
            ..Options::default()
        };
        let mut m = Movie::load(src, &opts).unwrap();
        let t0 = std::time::Instant::now();
        let Err(e) = m.render_frame(3) else {
            panic!("the redefined restore ran to the end")
        };
        assert_eq!(e.kind, "limitexceeded", "{e}");
        assert!(
            t0.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            t0.elapsed()
        );
    }

    /// The stop flag already up when a frame starts: the rollback stops
    /// before it runs, and the frames after are a fresh handle's (the
    /// scene changes `n`, so a frame drawn without the rollback shows).
    #[test]
    fn a_frame_started_with_the_flag_up_leaves_later_frames_whole() {
        use std::sync::atomic::Ordering;
        for step in ["", "/step { } def"] {
            let src = format!(
                "<< /Size [32 24] /Duration 2 /FPS 10 >> animation
                 /n 0 def {step}
                 /scene {{ /n n 3 add def n 0.05 mul setgray 0 0 32 24 rectfill }} def"
            );
            let mut fresh = Movie::load(&src, &Options::default()).unwrap();
            let want = pixels(&mut fresh, 3);
            let stop = Arc::new(AtomicBool::new(false));
            let opts = Options {
                interrupt: Some(stop.clone()),
                ..Options::default()
            };
            let mut m = Movie::load(&src, &opts).unwrap();
            pixels(&mut m, 1);
            stop.store(true, Ordering::SeqCst);
            let Err(e) = m.render_frame(2) else {
                panic!("{step}: the frame ran with the flag up")
            };
            assert_eq!(e.kind, "interrupt", "{e}");
            stop.store(false, Ordering::SeqCst);
            assert!(pixels(&mut m, 3) == want, "{step}");
        }
    }

    /// The case seen in the macOS host (#276): the time cap runs out while
    /// the rollback's `restore` runs (a paused process; here, a restore of
    /// a large frame's work), and is read only after it. The next frames
    /// are a fresh handle's, not `invalidrestore`.
    #[test]
    fn a_frame_stopped_by_its_time_budget_in_the_rollback_leaves_later_frames_whole() {
        let src = "<< /Size [32 24] /Duration 2 /FPS 10 >> animation
            /keep 300000 array def
            /scene { 0 1 299999 { keep exch 4 array put } for
                     now 0.4 mul setgray 0 0 32 24 rectfill } def";
        let mut fresh = Movie::load(src, &Options::default()).unwrap();
        let want = [pixels(&mut fresh, 3), pixels(&mut fresh, 4)];
        let mut m = Movie::load(src, &Options::default()).unwrap();
        pixels(&mut m, 1);
        cap(
            &mut m,
            Limits::none().with_max_time(std::time::Duration::from_millis(1)),
        );
        let stopped = m.render_frame(2).err();
        if let Some(e) = &stopped {
            assert_eq!(e.kind, "limitexceeded", "{e}");
        }
        cap(&mut m, Limits::none());
        assert!(pixels(&mut m, 3) == want[0]);
        assert!(pixels(&mut m, 4) == want[1]);
    }

    /// The stop flag raised while a stateful scene runs, after the scene
    /// changed the simulation: the guard's restore still runs (the flag is
    /// still up when it starts), so the next frames are a fresh handle's.
    #[test]
    fn an_interrupted_stateful_scene_does_not_change_the_simulation() {
        use std::sync::atomic::Ordering;
        let src = "<< /Size [32 24] /Duration 2 /FPS 10 >> animation
            /n 0 def
            /step { /n n 1 add def } def
            /scene { n 0.05 mul setgray 0 0 32 24 rectfill
                     frame 5 eq { /n n 10 add def { } loop } if } def";
        let mut fresh = Movie::load(src, &Options::default()).unwrap();
        let want = [pixels(&mut fresh, 6), pixels(&mut fresh, 9)];
        let stop = Arc::new(AtomicBool::new(false));
        let opts = Options {
            interrupt: Some(stop.clone()),
            ..Options::default()
        };
        let mut m = Movie::load(src, &opts).unwrap();
        pixels(&mut m, 4);
        let raise = stop.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            raise.store(true, Ordering::SeqCst);
        });
        let Err(e) = m.render_frame(5) else {
            panic!("the loop was not stopped")
        };
        t.join().unwrap();
        assert_eq!(e.kind, "interrupt", "{e}");
        stop.store(false, Ordering::SeqCst);
        assert!(pixels(&mut m, 6) == want[0]);
        assert!(pixels(&mut m, 9) == want[1]);
    }

    /// #775: the movies of one render, each on its own thread, read one copy
    /// of the signals, and so does the load that would find a movie's
    /// `stackleft` or replay it for its silent tracks. A live host's write
    /// is its movie's alone.
    #[test]
    fn movies_loaded_from_the_same_options_share_the_signals() {
        const READS: &str = "<< /Size [8 8] /Duration 4 /FPS 2 >> animation
            /scene { /level signal setgray 0 0 8 8 rectfill } def";
        let options = Options {
            signals: Signals::from_csv("t,level\n0,0\n4,1\n").unwrap(),
            ..Options::default()
        };
        let base = |m: &Movie| m.ctx.borrow().signals.base().cloned();
        // At once, so that they meet at making it.
        let shared: Vec<_> = std::thread::scope(|s| {
            let loads: Vec<_> = (0..4)
                .map(|_| s.spawn(|| base(&Movie::load(READS, &options).unwrap()).unwrap()))
                .collect();
            loads.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let same = |s: &Arc<Signals>| Arc::ptr_eq(s, &shared[0]);
        assert!(shared.iter().all(same));

        let mut live = Movie::load(READS, &options).unwrap();
        let mut other = Movie::load(READS, &options.clone()).unwrap();
        assert!(same(&base(&live).unwrap()) && same(&base(&other).unwrap()));
        let (_, again) = live.retrace.as_deref().unwrap();
        assert!(same(again.signals.view().base().unwrap()));
        let grey = |m: &mut Movie| m.render_at(2.0).unwrap().premultiplied[0];
        let half = grey(&mut other);
        assert_eq!(grey(&mut live), half);
        live.record_signal("level", 1.0, 0.0);
        live.set_signal("level", 1.0);
        assert_eq!(grey(&mut live), 255);
        assert!(base(&live).is_none());
        assert_eq!(grey(&mut other), half);
        assert!((100..160).contains(&half));
        assert_eq!(options.signals.value("level", 2.0), Some(0.5));
    }

    /// #809: a movie whose loading read nothing of the song is not loaded
    /// again to ask whether its length comes from it.
    #[test]
    fn a_movie_says_whether_loading_it_read_the_song() {
        let options = Options {
            signals: Signals::from_csv(
                "t,audio.level,audio.band.0,audio.beat!,own,own!\n0,0,0,1,1,1\n4,1,1,1,1,1\n",
            )
            .unwrap(),
            ..Options::default()
        };
        let read = |before: &str, after: &str, scene: &str| {
            let src = format!(
                "{before} << /Size [8 8] /Duration 4 /FPS 2 >> animation {after}
                 /scene {{ {scene} }} def"
            );
            let mut m = Movie::load(&src, &options).unwrap_or_else(|e| panic!("{src}: {e}"));
            m.render_at(1.0).unwrap_or_else(|e| panic!("{src}: {e}"));
            m.setup_read_song()
        };
        for reads in [
            "/audio.level signal pop",
            "/audio.level hassignal pop",
            "1 { /audio.level 1 signalat pop } attime",
            "/audio.band 4 signalbank pop",
            "/audio.beat 1 eventtime pop",
            "/audio.beat tempo 4 counts pop",
            "/audio.beat eventcount pop",
            "/pkaudio use audiobeats pop",
            "/pkaudio use audioquiet pop",
            "/pkaudio use 4 bandgains pop",
            "/pkaudio use /own 0 1 audiophase pop",
            "/c << /Duration /audio.beat 1 eventtime /Scene { } >> component",
            "/c << /Duration 2 /Setup { /audio.level signal pop } /Scene { } >> component",
        ] {
            assert!(read(reads, "", ""), "before `animation`: {reads}");
            assert!(read("", reads, ""), "in setup: {reads}");
        }
        for not in [
            "",
            "/own signal pop /own 1 eventtime pop /own hassignal pop",
            "/own tempo 4 counts pop",
            "/pkaudio use",
        ] {
            assert!(!read(not, not, ""), "{not}");
        }
        // The song in the scene is the picture's, not the length's.
        assert!(!read("", "", "/audio.level signal pop"));
        assert!(!read("", "/pkaudio use", "audiobeats pop"));
    }
}
