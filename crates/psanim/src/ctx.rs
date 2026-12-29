//! The state the host operators share with the engine: the clock, the time
//! scope stack, open layers, parameters and signals.

use std::collections::{BTreeMap, BTreeSet};

use pscat::Page;
use pscat::host::Value;

use crate::signals::Signals;

/// One entry of the time scope stack: the local time in seconds, and the
/// length of the window that time runs through (what `progress` divides by).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TimeScope {
    pub t: f64,
    pub dur: f64,
    /// The period that `turns` and `loopnoise` close over. It is the window
    /// except under `delayed`, which only shifts the clock: there the
    /// window shortens but the loop stays the loop it was.
    pub cycle: f64,
    /// Its time follows the movie's clock, so reading it is a read of the
    /// clock. False under `attime` and `timewindow`, whose time is given,
    /// and in every scope opened inside them (#181).
    pub live: bool,
}

/// The end of a transition in a reel: when, how long it is, and the clip it
/// leads into (`/name`, or its place in the reel, from 1).
#[derive(Clone, Debug)]
pub(crate) struct ReelEnd {
    pub end: f64,
    pub length: f64,
    pub clip: String,
}

/// The end of a transition in the storyboard of a placed component, at `end`
/// on the movie's clock: how long it is, the beat it leads into, and the
/// component's name (`/film`).
#[derive(Clone, Debug)]
pub(crate) struct PartEnd {
    pub end: f64,
    pub length: f64,
    pub beat: String,
    pub part: String,
}

/// What a placement of a component last gave for a beat of it: the end, the
/// first frame that gave it, and the last moment that drew the placement.
struct PartClock {
    last: PartEnd,
    frame: i64,
    moment: u64,
}

impl TimeScope {
    /// A scope whose loop is its window, on the movie's clock.
    pub fn window(t: f64, dur: f64) -> Self {
        TimeScope {
            t,
            dur,
            cycle: dur,
            live: true,
        }
    }

    /// Local time as a fraction of the loop: 1 is one whole period.
    pub fn cycle_fraction(&self) -> f64 {
        if self.cycle > 0.0 && self.cycle.is_finite() {
            self.t / self.cycle
        } else {
            0.0
        }
    }
}

/// What the drawing of a moment lands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Canvas {
    /// Nothing is kept: a pure or stateful movie's frame, or setup.
    Fresh,
    /// A persistent movie's scene: what it paints stays.
    Kept,
    /// A persistent movie's overlay: shown over the kept canvas, never kept.
    Overlay,
}

/// The last step run at movie time `t` for steps at `rate`: the engine's
/// own rule, so the words that report it and the seek agree.
pub(crate) fn last_step_at(t: f64, rate: f64) -> i64 {
    (t * rate + 1e-9).floor() as i64
}

/// The step on which movie time `t` is reached: the first whose time is
/// at or after `t`, a `t` within a millionth of a step after a step's time
/// counting as that step's.
pub(crate) fn step_reaching(t: f64, rate: f64) -> i64 {
    (t * rate - 1e-6).ceil() as i64
}

/// What the engine is running, for error reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Running {
    Probe,
    Setup,
    Frame,
    Step,
}

/// How a motion moved the text its body drew: see [`Ctx::text_moves`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextMove {
    pub from: usize,
    pub to: usize,
    /// `x' = m[0] x + m[2] y + m[4]`, `y' = m[1] x + m[3] y + m[5]`, in
    /// canvas pixels, y down.
    pub m: [f64; 6],
    /// The range was drawn on a layer that was thrown away (a motion's
    /// body that failed inside a `stopped`, #37): not on the frame.
    pub gone: bool,
}

/// The most motions [`Ctx::text_moves`] keeps between two erases; text
/// that later ones moved is listed where it was drawn.
pub(crate) const MAX_TEXT_MOVES: usize = 4096;

pub(crate) struct Ctx {
    pub running: Running,
    /// True while the program is run only to find its `animation`
    /// declaration: `animation` then stops it.
    pub probing: bool,
    /// The dictionary given to `animation`, once it has run.
    pub decl: Option<Value>,

    // Movie-level facts the operators report.
    pub width: f64,
    pub height: f64,
    pub fps: f64,
    pub duration: f64,
    pub seed: i64,
    /// Device pixels per canvas unit.
    pub px_scale: f64,

    // The moment being rendered. The clock is private: every read goes
    // through an accessor below that notes it in `reads`, so a live host
    // can tell a frame that read no clock (see `reads.rs`).
    frame: i64,
    global_t: f64,
    pub dt: f64,
    scopes: Vec<TimeScope>,
    /// The rate the movie steps at: for a persistent movie the declared
    /// FPS (its canvas is painted a step a frame of that rate whatever
    /// rate it is shown at), for a simulation its step rate, otherwise the
    /// frame rate.
    pub step_rate: f64,
    /// While a movie that is not persistent runs its setup: the name of
    /// its simulation procedure and the rate it would step at. Whether it
    /// is a simulation is known only once that procedure is defined, so
    /// `steprate`, `stepat` and `dt` in setup ask then.
    pub setup_sim: Option<(String, f64)>,
    /// The last step run at this moment (-1 before the first): in a
    /// persistent movie's scene the step being painted, in its overlay the
    /// last step the kept canvas holds; in a pure movie the frame.
    step: i64,
    /// What the moment draws on: a canvas that is not kept, a persistent
    /// movie's kept canvas (its scene) or its overlay.
    pub canvas: Canvas,

    /// Canvases set aside by `beginlayer`, outermost first.
    pub layers: Vec<Page>,
    /// How many strings PSCat's text record held when each layer in
    /// `layers` began (entry k for the layer drawn on over `layers[k]`):
    /// kept in step by [`crate::ops::begin_layer`], which cuts it to
    /// `layers`' length before it adds one. A failed motion body's thrown
    /// away layers drew the text from there on (#37).
    pub layer_text: Vec<usize>,
    /// What each open `faded`/`blended`/`blurred`/`glowing` will do when
    /// its body is done. Kept here, not on the operand stack, so the body
    /// runs with the caller's operands on top.
    pub pending: Vec<LayerEnd>,
    /// Each open `softclip`, innermost last (#32).
    pub soft: Vec<SoftClip>,
    /// Each `faded` / `blended` running its body as a transparency group
    /// (because one was open around it), innermost last.
    pub fades: Vec<FadeGroup>,
    /// The pose each open motion will place its layer under, and the box
    /// (x0, y0, x1, y1, canvas pixels) of the clip it began under when that
    /// clip is an upright box on whole pixels: the placed layer stays in it;
    /// and how many strings PSCat's text record held when the motion began.
    pub poses: Vec<(crate::motion::Pose, Option<[usize; 4]>, usize)>,
    /// Where motions placed the text drawn in their layers, for
    /// [`crate::Movie::frame_text`]: each the range of PSCat's text record
    /// (`from..to`) the motion's body drew and the placement's forward map
    /// of canvas pixels, innermost motion first. It lives as that record
    /// does: cleared with it at a frame's start, by every `erasepage`
    /// (the prelude's, the engine's own included) and by `setpagedevice`
    /// (#596), not by [`Ctx::begin`], since a persistent movie's ticks add
    /// to one record. A `grestore` or `restore` that puts back another page
    /// device clears the record but not this: a range then past the
    /// record's end is skipped, one inside it is not caught. At most
    /// [`MAX_TEXT_MOVES`].
    pub text_moves: Vec<TextMove>,
    /// The box whose rim `.motionclipbegin` is painting through the clip.
    pub rim: Option<[usize; 4]>,
    /// Hit regions `hitregion` has tagged since the movie loaded (#78),
    /// never reset: a `cachedlayer` body that tags one is drawn every time
    /// rather than kept, since a kept picture runs nothing and so tags
    /// nothing.
    pub hit_tags: u64,
    /// Viewports opened by `within` and `fitted`: the width and height the
    /// program is told, innermost last.
    pub views: Vec<(f64, f64)>,
    /// Canvas-sized pages kept for layers and for operations that need the
    /// canvas out of the interpreter for a moment, each with the rectangle
    /// (x0, y0, x1, y1) outside which it is known to be transparent black:
    /// a layer reusing one clears only that.
    pub spares: Vec<(Page, [usize; 4])>,
    pub scratch: Vec<u8>,
    /// The clip `.clipmask` just captured, for the effect that asked for
    /// it: `Some(None)` when nothing is clipped away.
    pub clip_taken: Option<Option<ClipMask>>,
    /// Alpha buffers of finished clip masks, kept to be reused.
    pub mask_pool: Vec<Vec<u8>>,

    pub params: BTreeMap<String, Value>,
    /// The host's inputs. Read only through [`Ctx::ask`], which notes the
    /// read in `reads`.
    pub signals: Signals,
    /// What the moment being drawn has read of the clock and the inputs.
    pub reads: crate::reads::Reads,
    /// The event tracks with no events the movie follows, for `check`.
    pub silent: crate::silent::Silent,
    /// The sounds the tick running has said (`sound`, #473): `Some` only
    /// while the engine runs a tick's `step` or a persistent movie's
    /// scene, the places a sound is said once for its moment.
    pub sounding: Option<Vec<crate::sound::Said>>,
    /// The step running promised `stepsettled` (#358). The engine clears
    /// it before each tick.
    pub step_settled: bool,
    /// Names `param` was asked for and the defaults given, for `info`.
    pub params_seen: BTreeMap<String, String>,
    /// Reels `reelduration` measured while the program's top level ran, with
    /// the length it reported. Checked once the program is fully defined: a
    /// custom transition defined after the measurement was counted as a clip.
    pub measured_reels: Vec<(Vec<Value>, f64)>,
    /// Where the reels drawn so far start their clips, in seconds of the
    /// movie's clock, when [`Ctx::record_joins`] is on (`psanim check`).
    pub reel_joins: Vec<f64>,
    /// Where the transitions in those reels end, on the same clock and
    /// under the same condition.
    pub reel_ends: Vec<ReelEnd>,
    /// Where the transitions of a placed component's own storyboard end, in
    /// the same way, and the clocks they were read on.
    pub part_ends: Vec<PartEnd>,
    part_clocks: Vec<PartClock>,
    /// Counts the moments drawn, for [`PartClock::moment`].
    part_moment: u64,
    pub record_joins: bool,
    /// Keys where a `keyframes` track stops dead, when
    /// [`Ctx::record_stops`] is on (`psanim check`), each once.
    pub key_stops: Vec<crate::keystops::KeyStop>,
    /// Names given in a component's /Params that its setup did not read,
    /// each close to one it did, and the given names some component read,
    /// in setup or later (#793).
    pub near_params: Vec<crate::options::NearMiss>,
    /// The options library words were given, noted while `note_options` is
    /// on: in setup, and in the frames `psanim check` draws (#840).
    pub options_given: crate::optnotes::Given,
    pub note_options: bool,
    /// The lines a `textflow` set smaller than their /Size, noted while
    /// `note_options` is on (#756).
    pub shrunk: crate::optnotes::Shrunk,
    /// Names the movie had defined when a library it loaded put its own words
    /// in their place, each with that library (#820).
    pub replaced: std::collections::BTreeMap<String, String>,
    pub params_read: BTreeSet<String>,
    /// The movie's text, for the report of an error.
    pub source: std::rc::Rc<str>,
    /// What the interpreter said of the run that failed (its text in byte
    /// fonts, its steps), taken before an error's report ran code of its own.
    pub after_run: Option<(pscat::host::Utf8TextReport, u64)>,
    /// The tempos set that are none, for `check` (#841).
    pub tempos: crate::pace::Tempos,
    /// Pairs of names compared for it so far (`options::MOST_PAIRS`).
    pub near_pairs: usize,
    pub record_stops: bool,
    /// Reels drawn but not yet confirmed: the offset of each one's clock
    /// from the movie's, its clip starts, its transitions' ends, and the
    /// frame that drew it.
    pub reel_offsets: Vec<(f64, Vec<f64>, Vec<ReelEnd>, i64)>,

    /// Components being set up or drawn, innermost last. Inside one, the
    /// movie-level facts (`globaltime`, `duration`, `movieseed`, `param`)
    /// are the component's own.
    pub comps: Vec<Comp>,
    /// Gust cells integrated so far this moment, across every particle and
    /// trail: native work the interpreter's budgets cannot see, so it is
    /// capped here (see `particles::charge_gust`).
    pub gust_work: f64,
    /// Cell updates the cellular automaton words did this moment (see
    /// `ca::MAX_WORK`).
    pub cell_work: f64,
    /// Cell updates the `cellsteps` calls of this moment would cost from
    /// their grids (see `ca::MAX_HISTORY`).
    pub cell_history: f64,
    /// States `cellsteps` has computed, kept across frames: the answer is
    /// a function of the operands alone, the cache only saves the work.
    pub cells: crate::ca::Cache,
    /// The layers `cachedlayer` drew, kept across frames: each a function
    /// of its key alone, so the cache only saves the drawing.
    pub layer_cache: crate::layercache::LayerCache,
    /// The fixed parts of the worlds `worldnew` made, found again by their
    /// contents; they never change, so a rollback cannot leave one stale.
    /// A world's moving state is the program's (`crate::physics`).
    pub worlds: Vec<std::rc::Rc<crate::physics::Statics>>,
    /// The particles of each open `particles` call, innermost last.
    pub particles: Vec<crate::particles::ParticleSet>,
    /// Planes opened by `onplane`, innermost last: where the plane is, and
    /// the CTM (as `currentmatrix` gives it) the plane's coordinates are in.
    pub planes: Vec<(crate::plane::Plane, [f64; 6])>,
    /// The next id `storyboard` gives a transition between beats.
    pub story_ids: i64,
    /// For each storyboard transition drawn in this moment: its id, and how
    /// many times its outgoing and its incoming side were drawn, so a
    /// side drawn out of order is an error rather than a wrong picture.
    pub beat_sides: Vec<(i64, u32, u32)>,
    /// The directory relative component paths are read from: the movie
    /// file's own, when the host knows it.
    pub base_dir: Option<std::path::PathBuf>,

    /// A plain-language explanation an operator leaves before it fails,
    /// picked up by the engine for the error report.
    pub hint: Option<String>,
    /// psanim's own kind and message for the error an operator is about
    /// to raise, in place of the PostScript error's name (`groupnesting`
    /// says more than `rangecheck`).
    pub failure: Option<(&'static str, String)>,
    /// The message of the last `raise`. Unlike `failure` it outlasts later
    /// operator calls: a program may catch the error, clean up and `stop`
    /// again, and the error that escapes is still that `raise`.
    pub raised: Option<String>,
    /// A component setup's unbalanced stack, as `.compstack` found it
    /// (message, hint): `.compfail`, which takes no operands, raises it,
    /// so the error's stack shows what the setup left and nothing else.
    pub comp_stack: Option<(String, &'static str)>,
    /// The operand heights the movie's own procedures were called and
    /// returned at, when a second pass after a `stackleft` wraps them
    /// (`.procin`, `.procout`): which one returned what was left.
    pub procs: ProcTrace,
    /// The command the error that left `hint` / `failure` names (the
    /// operator, or the missing name of an `undefined`): they describe an
    /// error only if it is the one that escapes (a `stopped` may have
    /// caught theirs).
    pub hint_op: Option<std::rc::Rc<str>>,
    /// Every operator psanim registers, by name, in the order registered:
    /// the names `.libshield` hides from `bind` while a file loads.
    pub natives: Vec<std::rc::Rc<str>>,
    /// How many `run`s are loading a file now (see the prelude's `run`).
    /// An error inside one can leave it counting, unless a word that
    /// unwinds is around it (`.motionunwind`); the only effect is that a later
    /// `bind` hides psanim's operators too, as a library's does.
    pub lib_runs: u32,
}

/// One open component: its own clock, length, seed and parameters.
#[derive(Clone, Debug)]
pub(crate) struct Comp {
    /// The component's own movie time, seconds from its start.
    pub t: f64,
    pub dur: f64,
    pub seed: i64,
    /// The values its `param` lookups get; a name not here gets the default.
    pub params: Vec<(String, Value)>,
    /// The names its `param` lookups asked for, kept while it was given any
    /// (see `options::near_misses`).
    pub asked: BTreeSet<String>,
    /// How many of the movie's units one of its units is where it is
    /// drawn: blur and glow radii, given in its units, are scaled by this.
    pub scale: f64,
    /// Its box on the canvas, in pixels (x0, y0, x1, y1), when it is placed:
    /// blur, glow, grain and vignette inside it stay inside it.
    pub rect: Option<[usize; 4]>,
}

pub(crate) const MAX_COMPS: usize = 16;

/// The clip in force when a blur or glow began, as coverage: what the
/// spread of the effect is confined to. Captured by painting through the
/// interpreter's own clip, so a rotated, curved or nested clip and its
/// anti-aliased edge are honoured exactly.
#[derive(Clone, Debug)]
pub(crate) struct ClipMask {
    /// One byte of coverage per canvas pixel, 0 (clipped away) to 255.
    pub alpha: Vec<u8>,
    /// The pixels with any coverage (x0, y0, x1, y1); outside it, nothing.
    pub support: [usize; 4],
}

/// How a layer combinator finishes its layer.
#[derive(Clone, Debug)]
pub(crate) struct LayerEnd {
    pub opacity: f64,
    pub blend: crate::raster::Blend,
    /// Blur radius in canvas units, 0 for none.
    pub blur: f64,
    /// Glow radius and strength, strength 0 for none.
    pub glow: (f64, f64),
    /// For a blur or glow, the clip in force when it began, if it clips.
    pub clip: Option<ClipMask>,
    /// The word that began it, for an error: `faded`, `blurred`, ...
    pub who: &'static str,
}

/// An open `softclip`: how to soften the mask its path paints, and the
/// mask once painted.
#[derive(Clone, Debug)]
pub(crate) struct SoftClip {
    pub edge: crate::raster::SoftEdge,
    /// Keep what lies outside the path rather than inside.
    pub outside: bool,
    pub mask: Option<ClipMask>,
}

/// A `faded` or `blended` run as a transparency group: who it is, and the
/// group it opened, to check at its end that the body left that group the
/// innermost one (see `crate::groups`).
#[derive(Clone, Debug)]
pub(crate) struct FadeGroup {
    pub who: &'static str,
    /// Groups open, and the innermost, once its own group was open.
    pub opened: Option<(usize, Option<crate::groups::GroupId>)>,
    /// The graphics-state depth the body began at.
    pub depth: usize,
    /// Whether the body's end was recorded (`.groupbodydone` ran).
    pub done: bool,
}

pub(crate) const MAX_SCOPES: usize = 256;
pub(crate) const MAX_LAYERS: usize = 16;

impl Ctx {
    pub fn new() -> Ctx {
        Ctx {
            running: Running::Setup,
            probing: false,
            decl: None,
            width: 1280.0,
            height: 720.0,
            fps: 30.0,
            duration: 5.0,
            seed: 1,
            px_scale: 1.0,
            frame: 0,
            global_t: 0.0,
            dt: 1.0 / 30.0,
            scopes: Vec::new(),
            step_rate: 30.0,
            setup_sim: None,
            step: 0,
            canvas: Canvas::Fresh,
            layers: Vec::new(),
            pending: Vec::new(),
            soft: Vec::new(),
            fades: Vec::new(),
            poses: Vec::new(),
            layer_text: Vec::new(),
            text_moves: Vec::new(),
            rim: None,
            hit_tags: 0,
            views: Vec::new(),
            spares: Vec::new(),
            scratch: Vec::new(),
            clip_taken: None,
            mask_pool: Vec::new(),
            params: BTreeMap::new(),
            signals: Signals::default(),
            reads: crate::reads::Reads::default(),
            silent: crate::silent::Silent::default(),
            sounding: None,
            step_settled: false,
            params_seen: BTreeMap::new(),
            source: "".into(),
            after_run: None,
            tempos: Default::default(),
            comps: Vec::new(),
            particles: Vec::new(),
            gust_work: 0.0,
            cell_work: 0.0,
            cell_history: 0.0,
            cells: crate::ca::Cache::default(),
            layer_cache: crate::layercache::LayerCache::default(),
            worlds: Vec::new(),
            planes: Vec::new(),
            story_ids: 0,
            beat_sides: Vec::new(),
            base_dir: None,
            measured_reels: Vec::new(),
            reel_joins: Vec::new(),
            reel_ends: Vec::new(),
            part_ends: Vec::new(),
            part_clocks: Vec::new(),
            part_moment: 0,
            record_joins: false,
            key_stops: Vec::new(),
            near_params: Vec::new(),
            options_given: Default::default(),
            shrunk: Default::default(),
            note_options: true,
            replaced: Default::default(),
            params_read: BTreeSet::new(),
            near_pairs: 0,
            record_stops: false,
            reel_offsets: Vec::new(),
            hint: None,
            failure: None,
            raised: None,
            comp_stack: None,
            procs: ProcTrace::default(),
            hint_op: None,
            natives: Vec::new(),
            lib_runs: 0,
        }
    }

    /// The seed randomness draws from: the innermost component's, or the
    /// movie's.
    pub fn seed(&self) -> i64 {
        self.comps.last().map_or(self.seed, |c| c.seed)
    }

    /// The size of the running program's unit in the movie's units: 1,
    /// or inside a component, its placed scale.
    pub fn unit_scale(&self) -> f64 {
        self.comps.last().map_or(1.0, |c| c.scale)
    }

    /// The pixels effects may touch: the innermost component's box, or
    /// the whole canvas.
    pub fn effect_rect(&self, w: usize, h: usize) -> [usize; 4] {
        let mut r = [0, 0, w, h];
        for c in &self.comps {
            if let Some(b) = c.rect {
                r = [
                    r[0].max(b[0]),
                    r[1].max(b[1]),
                    r[2].min(b[2]),
                    r[3].min(b[3]),
                ];
            }
        }
        if r[2] < r[0] {
            r[2] = r[0];
        }
        if r[3] < r[1] {
            r[3] = r[1];
        }
        r
    }

    /// What a `cachedlayer` key takes from the clock without reading the
    /// time: the innermost scope's window and loop, and the step's length.
    pub fn scope_shape(&self) -> [f64; 3] {
        let s = self.scopes.last();
        [
            s.map_or(0.0, |s| s.dur),
            s.map_or(0.0, |s| s.cycle),
            self.dt,
        ]
    }

    /// Keep a finished mask's buffer for the next one (a few at most).
    pub fn recycle_mask(&mut self, m: ClipMask) {
        if self.mask_pool.len() <= MAX_LAYERS {
            self.mask_pool.push(m.alpha);
        }
    }

    /// Movie time and length as the running program sees them: inside a
    /// component, its own. A read of the clock.
    pub fn movie_clock(&self) -> TimeScope {
        self.reads.note_time();
        self.movie_window()
    }

    /// The movie's (or the component's) clock as a scope to open
    /// (`globally`): not a read itself; reading the scope is.
    pub fn movie_scope(&self) -> TimeScope {
        self.movie_window()
    }

    /// The movie's (or the component's) clock, unnoted: for its length,
    /// which does not change with time.
    fn movie_window(&self) -> TimeScope {
        self.comps
            .last()
            .map_or(TimeScope::window(self.global_t, self.duration), |c| {
                TimeScope::window(c.t, c.dur)
            })
    }

    /// The clock steps are counted on, as the running program sees it:
    /// (movie time, step rate, last step reached, canvas, inside a
    /// component). A read of the clock. Inside a component the time is the component's own and
    /// the step is reached on it at the movie's step rate (a component has
    /// no kept canvas: its frames are drawn whole), so a delayed, sped-up
    /// or looping instance counts its own steps; its canvas is `Fresh`,
    /// unless it is being drawn into a persistent movie's kept canvas.
    pub fn step_view(&self) -> (f64, f64, i64, Canvas, bool) {
        self.reads.note_time();
        match self.comps.last() {
            Some(c) => (
                c.t,
                self.step_rate,
                last_step_at(c.t, self.step_rate),
                if self.canvas == Canvas::Kept {
                    Canvas::Kept
                } else {
                    Canvas::Fresh
                },
                true,
            ),
            None => (self.global_t, self.step_rate, self.step, self.canvas, false),
        }
    }

    /// The innermost time scope: local time and window. A read of the
    /// clock, unless the scope's time is given (`attime`, `timewindow`):
    /// then only a read that `cachedlayer` must see.
    pub fn scope(&self) -> TimeScope {
        let s = self.top_scope();
        if s.live {
            self.reads.note_time();
        } else {
            self.reads.note_fixed_time();
        }
        s
    }

    /// The innermost scope, for opening one inside it whose time follows
    /// from it (`delayed`, `looped`, ...): not a read, since the new scope
    /// inherits whether its time is the clock's, and reading it is.
    pub fn scope_unread(&self) -> TimeScope {
        self.top_scope()
    }

    /// `during`, `after`, `before`: the innermost scope, and whether its
    /// time is in `[a, b)`. At the top of the movie's own scene what is
    /// kept is only that answer (a probe, as `place` keeps), so a scene
    /// whose window holds still sleeps until it opens or closes; the body's
    /// own reads of its clock count. Anywhere else it is a read of the
    /// innermost clock.
    pub fn scope_within(&self, a: f64, b: f64) -> (TimeScope, bool) {
        self.note_times(&[a, b]);
        if self.scopes.len() <= 1 && self.comps.is_empty() {
            let s = self.top_scope();
            let within = self.reads.ask(
                crate::reads::Probe::Window(a.to_bits(), b.to_bits()),
                &self.signals,
                s.t,
            ) == crate::reads::Answer::Bool(true);
            (s, within)
        } else {
            let s = self.scope();
            (s, s.t >= a && s.t < b)
        }
    }

    fn top_scope(&self) -> TimeScope {
        self.scopes
            .last()
            .copied()
            .unwrap_or(TimeScope::window(self.global_t, self.duration))
    }

    /// The innermost scope's window (`span`): its length, not a read of
    /// the clock. Which scope is open may depend on the time, but opening
    /// it read the clock.
    pub fn scope_span(&self) -> f64 {
        self.top_scope().dur
    }

    /// The movie's (or the component's) length (`duration`): not a read of
    /// the clock.
    pub fn movie_length(&self) -> f64 {
        self.movie_window().dur
    }

    /// The frame number being drawn. A read of the clock.
    pub fn frame(&self) -> i64 {
        self.reads.note_time();
        self.frame
    }

    /// The movie's own time, inside a component too. A read of the clock.
    pub fn global_time(&self) -> f64 {
        self.reads.note_time();
        self.global_t
    }

    /// The movie uses `times` as moments of its own, for `check` to tell
    /// one that was a missing event's (`Movie::silent_tracks`).
    pub fn note_times(&self, times: &[f64]) {
        let replay = self.signals.stand_in.is_some();
        self.silent.note_times(times, replay);
    }

    /// `steadyfor`: the frame promises its picture holds for `d` more
    /// seconds of the movie's clock, given the same inputs. Kept only at
    /// the top of the movie's own scene: inside a time scope or a component
    /// the clock is not the movie's, so the promise there is that none can
    /// be kept (the frame is then judged as if it made none).
    pub fn promise_steady(&self, d: f64) {
        let top = self.scopes.len() <= 1 && self.comps.is_empty();
        self.reads.promise_steady(if top { d } else { 0.0 });
        if top && d > 0.0 {
            self.silent.note_host();
        }
    }

    /// `place`: the instance's time and phase as the innermost clock gives
    /// them. At the top of the movie's own scene that clock is the movie's,
    /// so what is kept is only whether the instance is drawn (a probe): its
    /// time is the component's own clock, and the component's reads of it
    /// count. Anywhere else (inside a time scope or another component) it
    /// is a read of the clock.
    pub fn place_phase(&self, placing: crate::reads::Placing) -> (f64, crate::reads::PlacePhase) {
        if self.scopes.len() <= 1 && self.comps.is_empty() {
            let now = self.top_scope().t;
            self.reads
                .ask(crate::reads::Probe::Place(placing), &self.signals, now);
            placing.phase(now)
        } else {
            placing.phase(self.scope().t)
        }
    }

    /// What the program reads of the host's inputs: `probe`'s answer at
    /// the moment, kept so a later frame can tell whether it would read
    /// the same. Signals are read on the movie's own clock.
    pub fn ask(&self, probe: crate::reads::Probe) -> crate::reads::Answer {
        self.reads.ask(probe, &self.signals, self.global_t)
    }

    /// Set the last step reached at this moment (see `step`).
    pub fn set_step(&mut self, step: i64) {
        self.step = step;
    }

    /// Open a time scope; false (and nothing opened) at the limit.
    pub fn push_scope(&mut self, scope: TimeScope, limit: usize) -> bool {
        if self.scopes.len() >= limit {
            return false;
        }
        self.scopes.push(scope);
        true
    }

    /// Close the innermost time scope; the movie's own is never closed.
    pub fn pop_scope(&mut self) {
        if self.scopes.len() > 1 {
            self.scopes.pop();
        }
    }

    /// How many time scopes are open, the movie's own included.
    pub fn scopes_open(&self) -> usize {
        self.scopes.len()
    }

    /// Close the time scopes opened past `n` (an error unwinding, #692);
    /// the movie's own is never closed.
    pub fn truncate_scopes(&mut self, n: usize) {
        self.scopes.truncate(n.max(1));
    }

    /// Replace the innermost time scope (a component's, once its length is known).
    pub fn replace_scope(&mut self, scope: TimeScope) {
        if let Some(s) = self.scopes.last_mut() {
            *s = scope;
        }
    }

    /// Note where a reel drawn now starts its clips (`starts`, in the reel's
    /// own time, of which `t` is now), in the movie's time. A reel's clock
    /// is taken at the movie's pace, offset by `global time - t`; a clip
    /// start is kept only once two different frames have drawn the reel at
    /// the same offset. A scope that only shifts the clock (`during`,
    /// `delayed`, `inbeat`) keeps it the same from frame to frame; while a
    /// scope holds it (a component placed with /After /hold), speeds it or
    /// runs it backwards (`timescaled`, `reversed`, `pingpong`) it moves,
    /// and what those frames report is not kept. Only while a
    /// frame draws, and without noting a read of the clock: recording
    /// changes nothing drawn.
    /// Keep a key where a track stops dead, once, with the movie's time
    /// of the evaluation nearest the key (not a read of the clock:
    /// recording changes nothing drawn).
    pub fn note_key_stop(&mut self, mut stop: crate::keystops::KeyStop) {
        stop.at = self.global_t;
        let full = self.key_stops.len() >= crate::keystops::MAX_STOPS;
        match self
            .key_stops
            .iter_mut()
            .find(|s| s.signature == stop.signature)
        {
            Some(seen) if stop.near < seen.near => {
                seen.near = stop.near;
                seen.at = stop.at;
            }
            Some(_) => {}
            None if !full => self.key_stops.push(stop),
            None => {}
        }
    }

    /// A reel drawn at `t` of its own clock, with the times on that clock
    /// at which its clips after the first start and its transitions end.
    /// Called only when [`Ctx::record_joins`] is on.
    pub fn note_reel_joins(&mut self, t: f64, starts: Vec<f64>, ends: Vec<ReelEnd>) {
        if !self.record_joins || self.running != Running::Frame {
            return;
        }
        let offset = self.global_t - t;
        if !offset.is_finite() {
            return;
        }
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        let same = |o: &(f64, Vec<f64>, Vec<ReelEnd>, i64)| {
            (o.0 - offset).abs() < 1e-6
                && o.1.len() == starts.len()
                && o.1.iter().zip(&starts).all(|(a, b)| near(*a, *b))
                && o.2.len() == ends.len()
                && o.2.iter().zip(&ends).all(|(a, b)| near(a.end, b.end))
        };
        match self.reel_offsets.iter().position(same) {
            // Seen at this offset in another frame: its clip starts are real.
            Some(k) if self.reel_offsets[k].3 != self.frame => {
                for s in &starts {
                    let at = offset + s;
                    if self.reel_joins.len() < 256
                        && !self.reel_joins.iter().any(|j| (j - at).abs() < 1e-6)
                    {
                        self.reel_joins.push(at);
                    }
                }
                for e in ends {
                    let end = offset + e.end;
                    if self.reel_ends.len() < 256
                        && !self.reel_ends.iter().any(|j| (j.end - end).abs() < 1e-6)
                    {
                        self.reel_ends.push(ReelEnd { end, ..e });
                    }
                }
            }
            Some(_) => {}
            None if self.reel_offsets.len() < 256 => {
                self.reel_offsets.push((offset, starts, ends, self.frame));
            }
            None => {}
        }
    }

    /// Whether a component's beats are to be noted ([`Ctx::note_part_end`]):
    /// only for `psanim check`, and only in a frame.
    pub fn notes_parts(&self) -> bool {
        self.record_joins && self.running == Running::Frame && !self.comps.is_empty()
    }

    /// The innermost component drew a beat its storyboard leads into with a
    /// transition: `e`, its end on the component's own clock. It counts once
    /// a placement's clock is at the same offset from the movie's in two
    /// frames running that draw it. A placement is told by its turn among
    /// those of the frame, so that two whose clocks run at another speed do
    /// not vouch for each other, and a held clock takes no more room than
    /// its last offset.
    pub fn note_part_end(&mut self, e: PartEnd) {
        let Some(comp) = self.comps.last() else {
            return;
        };
        let end = self.global_t - comp.t + e.end;
        if !end.is_finite() {
            return;
        }
        let e = PartEnd { end, ..e };
        let (frame, moment) = (self.frame, self.part_moment);
        let near = |a: &PartEnd| (a.end - end).abs() < 1e-6;
        let slot = self
            .part_clocks
            .iter_mut()
            .find(|c| c.moment != moment && c.last.beat == e.beat && c.last.part == e.part);
        let Some(c) = slot else {
            if self.part_clocks.len() < 512 {
                self.part_clocks.push(PartClock {
                    last: e,
                    frame,
                    moment,
                });
            }
            return;
        };
        c.moment = moment;
        if !near(&c.last) {
            (c.last, c.frame) = (e, frame);
        } else if c.frame != frame
            && self.part_ends.len() < 256
            && !self
                .part_ends
                .iter()
                .any(|a| near(a) && a.beat == e.beat && a.part == e.part)
        {
            self.part_ends.push(e);
        }
    }

    /// Start a moment: global time `t`, the scope stack holding just the
    /// movie's own window.
    pub fn begin_moment(&mut self, frame: i64, t: f64, dt: f64) {
        self.frame = frame;
        self.part_moment += 1;
        self.global_t = t;
        self.dt = dt;
        self.step = frame;
        self.canvas = Canvas::Fresh;
        self.scopes.clear();
        self.scopes.push(TimeScope::window(t, self.duration));
        if let Some(m) = self.clip_taken.take().flatten() {
            self.recycle_mask(m);
        }
        let ends: Vec<LayerEnd> = std::mem::take(&mut self.pending);
        for m in ends.into_iter().filter_map(|e| e.clip) {
            self.recycle_mask(m);
        }
        let soft: Vec<SoftClip> = std::mem::take(&mut self.soft);
        for m in soft.into_iter().filter_map(|s| s.mask) {
            self.recycle_mask(m);
        }
        self.poses.clear();
        self.rim = None;
        self.fades.clear();
        self.views.clear();
        self.comps.clear();
        self.particles.clear();
        self.gust_work = 0.0;
        self.cell_work = 0.0;
        self.cell_history = 0.0;
        self.planes.clear();
        self.layer_cache.begin_moment();
        self.beat_sides.clear();
        self.hint = None;
        self.failure = None;
        self.hint_op = None;
    }
}

/// A 64-bit mix (splitmix64's finalizer): the one source of the engine's
/// stateless randomness.
pub(crate) fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A uniform value in `[0, 1)` determined by `seed` and `keys` alone.
pub(crate) fn hash01(seed: i64, keys: &[f64]) -> f64 {
    let mut h = mix64(seed as u64);
    for k in keys {
        // -0.0 and 0.0 are the same key.
        let k = if *k == 0.0 { 0.0 } else { *k };
        h = mix64(h ^ k.to_bits());
    }
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Smooth one-dimensional value noise in `[-1, 1]`: two octaves.
pub(crate) fn wiggle(seed: i64, key: f64, x: f64) -> f64 {
    let octave = |x: f64, salt: f64| {
        let i = x.floor();
        let f = x - i;
        let a = hash01(seed, &[key, salt, i]) * 2.0 - 1.0;
        let b = hash01(seed, &[key, salt, i + 1.0]) * 2.0 - 1.0;
        let s = f * f * (3.0 - 2.0 * f);
        a + (b - a) * s
    };
    (octave(x, 0.0) + 0.5 * octave(x * 2.03 + 17.0, 1.0)) / 1.5
}

/// Smooth two-dimensional value noise in `[-1, 1]`: two octaves. Sampled
/// on a circle it gives a wandering value that returns to its start.
pub(crate) fn noise2(seed: i64, key: f64, x: f64, y: f64) -> f64 {
    let octave = |x: f64, y: f64, salt: f64| {
        let (ix, iy) = (x.floor(), y.floor());
        let (fx, fy) = (x - ix, y - iy);
        let at = |dx: f64, dy: f64| hash01(seed, &[key, salt, ix + dx, iy + dy]) * 2.0 - 1.0;
        let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
        let top = at(0.0, 0.0) + (at(1.0, 0.0) - at(0.0, 0.0)) * sx;
        let bottom = at(0.0, 1.0) + (at(1.0, 1.0) - at(0.0, 1.0)) * sx;
        top + (bottom - top) * sy
    };
    (octave(x, y, 0.0) + 0.5 * octave(x * 2.03 + 17.0, y * 2.03 - 5.0, 1.0)) / 1.5
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash01_is_uniform_enough_and_stable() {
        let n = 20_000;
        let mut sum = 0.0;
        let mut buckets = [0u32; 10];
        for i in 0..n {
            let v = hash01(7, &[f64::from(i)]);
            assert!((0.0..1.0).contains(&v));
            sum += v;
            buckets[(v * 10.0) as usize] += 1;
        }
        assert!((sum / f64::from(n) - 0.5).abs() < 0.01);
        assert!(
            buckets.iter().all(|b| (1800..2200).contains(b)),
            "{buckets:?}"
        );
        // Pinned: renders depend on these exact values staying put.
        assert_eq!(hash01(1, &[0.0]), hash01(1, &[-0.0]));
        assert_ne!(hash01(1, &[1.0]), hash01(2, &[1.0]));
        assert_ne!(hash01(1, &[1.0, 2.0]), hash01(1, &[2.0, 1.0]));
        assert_eq!(format!("{:.12}", hash01(1, &[42.0])), "0.032946017316");
    }

    #[test]
    fn wiggle_is_bounded_and_continuous() {
        let mut last = wiggle(3, 0.0, 0.0);
        for i in 1..5000 {
            let v = wiggle(3, 0.0, f64::from(i) * 0.01);
            assert!((-1.0..=1.0).contains(&v));
            assert!((v - last).abs() < 0.08, "jump at {i}: {last} -> {v}");
            last = v;
        }
        assert_ne!(wiggle(3, 0.0, 0.37), wiggle(3, 1.0, 0.37));
    }
}

/// Which of the movie's own procedures returned each operand still on the
/// stack, as far as their calls and returns show (`.procin`, `.procout`,
/// `.procnote`). Only the second pass after a `stackleft` wraps procedures,
/// so in a normal run this stays empty.
#[derive(Debug, Default)]
pub(crate) struct ProcTrace {
    /// Calls not yet returned: name, operand height at the call, serial.
    calls: Vec<(String, usize, u64)>,
    /// One per operand slot (0 is the bottom), the procedure that returned
    /// the value now there, if one did.
    slots: Vec<Option<SlotFill>>,
    serial: u64,
    /// A return whose values `.procnote` is reading, top first: name,
    /// serial of its call, height at the call, height at the return, and
    /// how many it has read.
    notes: Option<(String, u64, usize, usize, usize)>,
}

/// A value a procedure returned with more than it was called with.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct SlotFill {
    /// The innermost procedure that returned it.
    pub inner: String,
    /// How many more operands `inner` returned with than it was called with.
    pub surplus: usize,
    /// The outermost procedure it came back out of.
    pub outer: String,
    /// The serial of `inner`'s call: a later return covers this value only
    /// if its call came first.
    serial: u64,
    /// The value's fingerprint (`fingerprint`), to tell it from one the
    /// caller pushed after taking it.
    pub print: String,
}

/// How a value is told apart on the operand stack, the same whether it was
/// read by `.procnote` (where PostScript turned an array, dictionary or
/// other composite object into its type name, so none is copied out) or at
/// the end: the value for a number, boolean, name, string or null, the type
/// for anything else. So an array the caller pushed in place of one a
/// procedure returned, or an equal number, is taken for it.
pub(crate) fn fingerprint(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::Real(r) => format!("{r}"),
        Value::Name(n) => format!("/{n}"),
        Value::String(b) => format!("({})", String::from_utf8_lossy(b)),
        Value::Array(_) => "/arraytype".into(),
        Value::Dict(_) => "/dicttype".into(),
        Value::Other(o) => format!("/{}", o.type_name()),
        _ => "?".into(),
    }
}

/// At most this many returned values are read per return.
const MAX_NOTES: usize = 64;

impl ProcTrace {
    /// Forget everything: a step or a scene starts.
    pub fn clear(&mut self) {
        *self = ProcTrace::default();
    }

    /// Values above `height` are gone.
    fn drop_above(&mut self, height: usize) {
        self.slots.truncate(height);
        self.notes = None;
    }

    /// `name` is called with `height` operands on the stack.
    pub fn call(&mut self, name: String, height: usize) {
        self.drop_above(height);
        self.serial += 1;
        self.calls.push((name, height, self.serial));
    }

    /// `name` returns with `height` operands on the stack; how many of the
    /// values it returned the caller should hand to `note`, top first.
    pub fn ret(&mut self, name: &str, height: usize) -> usize {
        self.drop_above(height);
        // A call that never returned (an `exit` or `stop` through it) is
        // dropped with the one it was inside.
        let Some(at) = self.calls.iter().rposition(|c| c.0 == name) else {
            return 0;
        };
        let (name, called, serial) = self.calls[at].clone();
        self.calls.truncate(at);
        if height <= called {
            return 0;
        }
        if self.slots.len() < height {
            self.slots.resize(height, None);
        }
        self.notes = Some((name, serial, called, height, 0));
        (height - called).min(MAX_NOTES)
    }

    /// The next value (top first) of the return `ret` announced, as its
    /// fingerprint.
    pub fn note(&mut self, print: String) {
        let Some((name, serial, called, height, read)) = self.notes.as_mut() else {
            return;
        };
        let k = *height - 1 - *read;
        *read += 1;
        let slot = &mut self.slots[k];
        match slot {
            // Returned by a procedure inside this one, and still there.
            Some(f) if f.serial >= *serial && f.print == print => f.outer = name.clone(),
            _ => {
                *slot = Some(SlotFill {
                    inner: name.clone(),
                    surplus: *height - *called,
                    outer: name.clone(),
                    serial: *serial,
                    print,
                })
            }
        }
    }

    /// The procedure that returned the value at slot `k`, if its
    /// fingerprint is still `print`.
    pub fn filled(&self, k: usize, print: &str) -> Option<&SlotFill> {
        self.slots
            .get(k)
            .and_then(Option::as_ref)
            .filter(|f| f.print == print)
    }
}
