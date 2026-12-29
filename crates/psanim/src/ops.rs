//! The native operators psanim adds to the interpreter.
//!
//! Each is a closure registered with [`pscat::Interp::register_operator`]
//! that shares the engine's [`Ctx`]. Operators whose names start with a dot
//! are the native halves of combinators the prelude (`prelude.ps`) finishes
//! in PostScript: a native operator cannot call a procedure, so `.during`
//! decides and pushes the time scope, and the prelude's `during` runs the
//! body and pops the scope.

use std::cell::RefCell;
use std::rc::Rc;

use pscat::host::{ClockSource, PathSegment, Value};
use pscat::{Interp, Page, PsError};

use crate::contours;
use crate::ctx::{
    ClipMask, Ctx, FadeGroup, LayerEnd, MAX_LAYERS, MAX_SCOPES, ReelEnd, Running, TimeScope,
    hash01, wiggle,
};
use crate::ease;
use crate::groups::{groups_open, innermost_group};
use crate::pace::BeatOf;
use crate::pathmath;
use crate::plane::{self, Plane};
use crate::raster::{self, Blend};
use crate::reads::{Answer, Probe};

pub(crate) type Shared = Rc<RefCell<Ctx>>;
pub(crate) type OpResult = Result<(), PsError>;

/// Fail with `err`, leaving `hint` for the engine's error report.
pub(crate) fn fail<T>(ctx: &Shared, err: PsError, hint: impl Into<String>) -> Result<T, PsError> {
    ctx.borrow_mut().hint = Some(hint.into());
    Err(err)
}

/// Fail as psanim's `groupnesting`: a layer and a transparency group were
/// nested in a way that would draw the wrong picture.
pub(crate) fn group_fail<T>(
    ctx: &Shared,
    message: impl Into<String>,
    hint: impl Into<String>,
) -> Result<T, PsError> {
    ctx.borrow_mut().failure = Some(("groupnesting", message.into()));
    fail(ctx, PsError::Rangecheck, hint)
}

/// Note the file named on top of the stack, if one is, as run by the movie.
fn note_file(i: &Interp, c: &mut Ctx) {
    if let Some(pscat::object::Value::String(s)) = i.operand_stack().last().map(|o| &o.value) {
        let path = String::from_utf8_lossy(&s.borrow_bytes()).into_owned();
        c.options_given.file(path.into());
    }
}

/// Refuse to open a layer, or to work on the canvas's pixels, while a
/// transparency group is open: the program is painting on the group's
/// layer, and a canvas swap would exchange the page below it, so the
/// effect would be lost and the group would composite onto the wrong page.
/// (Whether one is open is `crate::groups`'s to say.)
pub(crate) fn refuse_in_group(i: &Interp, ctx: &Shared, who: &str, example: &str) -> OpResult {
    if groups_open(i) == 0 {
        return Ok(());
    }
    group_fail(
        ctx,
        format!("{who} cannot run inside begingroup ... endgroup"),
        format!(
            "psanim draws this on a layer of its own, and inside a transparency group the program paints on the group's layer, which psanim cannot reach: the effect would be lost. Write it with the group inside the effect, or closed before it: {example}. For opacity alone, `faded` works inside a group (it becomes a group itself)."
        ),
    )
}

/// Fail when a group opened inside `who`'s body is still open as it ends.
/// A psanim layer only ever opens with no group open, so any group open
/// now was opened inside it.
pub(crate) fn refuse_unclosed_inside(i: &Interp, ctx: &Shared, who: &str) -> OpResult {
    if groups_open(i) == 0 {
        return Ok(());
    }
    unclosed_inside(ctx, who)
}

fn unclosed_inside(ctx: &Shared, who: &str) -> OpResult {
    group_fail(
        ctx,
        format!("a transparency group opened inside {who} was not closed inside it"),
        "end each begingroup with endgroup inside the same body: a group left open escapes the effect and composites onto the page below it",
    )
}

/// `faded` or `blended` while a transparency group is open: run the body as
/// a group of its own, which composites where the program is painting
/// (the open group's layer). Leaves the group's dictionary and `true` for
/// the prelude's `.groupfaded`.
fn begin_as_group(i: &mut Interp, ctx: &Shared, end: &LayerEnd) -> OpResult {
    let mut entries = vec![("Alpha".to_string(), Value::Real(end.opacity))];
    match end.blend {
        Blend::Normal => {}
        Blend::Multiply => entries.push(("Blend".to_string(), Value::Name("Multiply".into()))),
        Blend::Add | Blend::Screen => {
            return group_fail(
                ctx,
                "`blended` with /add or /screen cannot run inside begingroup ... endgroup",
                "a transparency group blends only /normal and /multiply, and psanim's own blend modes need a layer of their own, which a group's marks never reach. Put the group inside it instead (`1 /add { << >> begingroup ... endgroup } blended`), or close the group first.",
            );
        }
    }
    i.push_value(&Value::Dict(entries))?;
    i.push_bool(true);
    ctx.borrow_mut().fades.push(FadeGroup {
        who: end.who,
        opened: None,
        depth: 0,
        done: false,
    });
    Ok(())
}

/// A panic on demand inside a native operator, for testing the engine's
/// panic guard through the interpreter the way a real one would come:
/// PSCat contains it at the run (`PsError::Panicked`, pscat#1560) and the
/// engine maps that to kind `panic` (`run` and `Movie::guarded` in
/// `engine.rs`). Compiled only into this crate's tests and
/// the hidden `test-panic` feature, which only test builds turn on (the
/// command-line tool's dev-dependency): a normal build without
/// `test-panic` has none of it. Only Rust code reaches it
/// ([`crate::test_panic_in`]); nothing in PostScript does.
#[cfg(any(test, feature = "test-panic"))]
pub(crate) mod test_panic {
    use std::cell::RefCell;

    thread_local! {
        /// The operator that panics when called on this thread.
        static IN: RefCell<Option<String>> = const { RefCell::new(None) };
    }

    /// Make operator `name` panic when called on this thread (`None`: none).
    pub(crate) fn set(name: Option<&str>) {
        IN.with(|n| *n.borrow_mut() = name.map(str::to_string));
    }

    pub(crate) fn check(op: &str) {
        if IN.with(|n| n.borrow().as_deref() == Some(op)) {
            panic!("test panic in `{op}`");
        }
    }
}

pub(crate) fn reg<F>(interp: &mut Interp, ctx: &Shared, name: &str, f: F)
where
    F: Fn(&mut Interp, &Shared) -> OpResult + 'static,
{
    let op: Rc<str> = name.into();
    ctx.borrow_mut().natives.push(op.clone());
    let ctx = ctx.clone();
    interp
        .register_operator(name, move |i| {
            #[cfg(any(test, feature = "test-panic"))]
            test_panic::check(&op);
            // A hint or failure describes the error this call raises, and
            // nothing later: one a `stopped` caught must not be read as the
            // diagnosis of the error that finally escapes.
            {
                let mut c = ctx.borrow_mut();
                if c.hint_op.is_some() || c.hint.is_some() || c.failure.is_some() {
                    c.hint = None;
                    c.failure = None;
                    c.hint_op = None;
                }
            }
            let r = f(i, &ctx);
            if let Err(e) = &r {
                let mut c = ctx.borrow_mut();
                if c.hint.is_some() || c.failure.is_some() {
                    // The command the interpreter will name for this error:
                    // the operator, or for `undefined` the missing name.
                    c.hint_op = Some(match e {
                        PsError::Undefined(n) => n.as_str().into(),
                        _ => op.clone(),
                    });
                }
            }
            r
        })
        .expect("psanim's operator names are valid and few");
}

/// An array of numbers as PostScript writes it, for `info`.
fn v_numbers(v: &Value) -> String {
    // Numbers, names and strings print as written; anything deeper as "...".
    fn one(v: &Value) -> Option<String> {
        match v {
            Value::Name(n) => Some(format!("/{n}")),
            Value::String(s) => Some(format!("({})", String::from_utf8_lossy(s))),
            v => v.as_f64().map(|x| x.to_string()),
        }
    }
    match v {
        Value::Array(a) if a.len() <= 12 => a
            .iter()
            .map(one)
            .collect::<Option<Vec<_>>>()
            .map_or_else(|| "[...]".to_string(), |p| format!("[{}]", p.join(" "))),
        _ => "[...]".to_string(),
    }
}

/// Pop a procedure, kept opaque so it can be pushed back for the prelude
/// to `exec`.
fn pop_proc(i: &mut Interp, ctx: &Shared, who: &str) -> Result<Value, PsError> {
    match i.pop_value()? {
        Value::Other(o) if o.is_procedure() => Ok(Value::Other(o)),
        // A name is accepted where a procedure is: `/intro` runs `intro`.
        Value::Name(n) => match i.lookup(&n) {
            Some(Value::Other(o)) if o.is_procedure() => Ok(Value::Other(o)),
            _ => fail(
                ctx,
                PsError::Typecheck,
                format!("{who}: /{n} is not a procedure"),
            ),
        },
        _ => fail(
            ctx,
            PsError::Typecheck,
            format!("{who} needs a procedure {{ ... }} as its last operand"),
        ),
    }
}

/// Pop a noise key: a number, or an array of numbers folded to one number
/// that differs for different arrays. Every word that takes a key takes
/// both forms.
fn pop_key(i: &mut Interp, ctx: &Shared, usage: &str) -> Result<f64, PsError> {
    let key = match i.pop_value()? {
        Value::Array(a) => a
            .iter()
            .map(Value::as_f64)
            .collect::<Option<Vec<f64>>>()
            .map(|k| hash01(0, &k) * 1.0e6),
        v => v.as_f64(),
    };
    match key {
        Some(k) => Ok(k),
        None => fail(
            ctx,
            PsError::Typecheck,
            format!("{usage}, where key is a number or an array of numbers"),
        ),
    }
}

/// Give the program what a read of its inputs answered.
/// The most signals one `signalbank` reads.
const MAX_BANK: i64 = 1024;

pub(crate) fn push_answer(i: &mut Interp, answer: Answer) -> OpResult {
    match answer {
        Answer::Real(v) => i.push_real(v),
        Answer::Int(n) => i.push_int(n),
        Answer::Bool(b) => i.push_bool(b),
        Answer::Reals(vs) => i.push_numbers(&vs),
        // `textsignal` pushes its own answer, or its default.
        Answer::Text(t) => i.push_string(t.unwrap_or_default().as_bytes()),
    }
    Ok(())
}

fn push_scope(ctx: &Shared, scope: TimeScope) -> OpResult {
    let mut c = ctx.borrow_mut();
    if !c.push_scope(scope, MAX_SCOPES) {
        c.hint = Some("time scopes nested too deeply (a combinator calling itself?)".into());
        return Err(PsError::Limitcheck);
    }
    Ok(())
}

/// Linear interpolation of numbers or of equal-length number arrays.
pub(crate) fn lerp_value(a: &Value, b: &Value, u: f64) -> Option<Value> {
    match (a, b) {
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .map(|(p, q)| lerp_value(p, q, u))
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        _ => {
            let (x, y) = (a.as_f64()?, b.as_f64()?);
            Some(Value::Real(x + (y - x) * u))
        }
    }
}

pub(crate) fn ease_named(ctx: &Shared, name: &str, x: f64) -> Result<f64, PsError> {
    match ease::ease(name, x) {
        Some(v) => Ok(v),
        None => fail(
            ctx,
            PsError::Rangecheck,
            format!(
                "unknown easing /{name}. Known: {}",
                ease::NAMES
                    .iter()
                    .map(|n| format!("/{n}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ),
        ),
    }
}

/// One keyframe: time, value, the easing of the segment arriving at it,
/// and whether a stop there is meant (`/stop`, which `psanim check` then
/// does not report: `crate::keystops`).
pub(crate) struct Key<'a> {
    pub t: f64,
    pub v: &'a Value,
    pub ease: Option<&'a str>,
    pub stop: bool,
}

/// Parse `[t v /ease /stop t v ...]`: a time, a value, optionally the name
/// of the easing used to arrive at that value, and optionally `/stop`,
/// which marks a stop at the key as meant. It changes nothing drawn.
pub(crate) fn parse_keys<'a>(ctx: &Shared, items: &'a [Value]) -> Result<Vec<Key<'a>>, PsError> {
    let mut keys = Vec::new();
    let mut k = 0;
    while k < items.len() {
        let (Some(t), Some(v)) = (items[k].as_f64(), items.get(k + 1)) else {
            return fail(
                ctx,
                PsError::Typecheck,
                "keyframes: expected [time value /easing? /stop? time value ...]",
            );
        };
        k += 2;
        let ease = match items.get(k) {
            Some(Value::Name(n)) if n.as_str() != "stop" => {
                k += 1;
                Some(n.as_str())
            }
            _ => None,
        };
        let stop = matches!(items.get(k), Some(Value::Name(n)) if n.as_str() == "stop");
        if stop {
            k += 1;
        }
        if keys.last().is_some_and(|p: &Key| p.t > t) {
            return fail(
                ctx,
                PsError::Rangecheck,
                "keyframes: times must not decrease",
            );
        }
        keys.push(Key { t, v, ease, stop });
    }
    if keys.is_empty() {
        return fail(ctx, PsError::Rangecheck, "keyframes: the array is empty");
    }
    Ok(keys)
}

/// While `psanim check` looks for them ([`crate::Movie::set_key_check`]),
/// note the keys of a track the motion stops dead at. Called after the
/// track was evaluated, so it parses.
fn note_key_stops(ctx: &Shared, word: &'static str, items: &[Value], now: f64) {
    if !ctx.borrow().record_stops {
        return;
    }
    let Ok(keys) = parse_keys(ctx, items) else {
        return;
    };
    let found = crate::keystops::find(word, items, &keys, now);
    let mut c = ctx.borrow_mut();
    for s in found {
        c.note_key_stop(s);
    }
}

pub(crate) fn eval_keys(ctx: &Shared, items: &[Value], t: f64) -> Result<Value, PsError> {
    let keys = parse_keys(ctx, items)?;
    if t <= keys[0].t {
        return Ok(keys[0].v.clone());
    }
    let Some(j) = keys.iter().position(|k| k.t > t) else {
        return Ok(keys[keys.len() - 1].v.clone());
    };
    let (a, b) = (&keys[j - 1], &keys[j]);
    let u = (t - a.t) / (b.t - a.t);
    let u = match b.ease {
        Some(name) => ease_named(ctx, name, u)?,
        None => u,
    };
    match lerp_value(a.v, b.v, u) {
        Some(v) => Ok(v),
        None => fail(
            ctx,
            PsError::Typecheck,
            "keyframes: values must be numbers, or arrays of numbers of one length",
        ),
    }
}

/// The current path, flattened, with a tolerance of about a device pixel.
pub(crate) fn flat_path(i: &mut Interp, ctx: &Shared) -> Result<Vec<pathmath::Poly>, PsError> {
    let path = i.current_path()?;
    let px = ctx.borrow().px_scale.max(1e-6);
    pathmath::flatten_metered(&path, 1.5 / px, &mut path_meter(i))
}

/// Chords, edges or points of a path the native words walk for one
/// interpreter step.
const PATH_ITEMS_PER_STEP: u64 = 16;

/// Counts a walk over a path against the program's limits (#674).
pub(crate) fn path_meter(i: &mut Interp) -> pathmath::Meter<impl FnMut(u64) -> OpResult> {
    pathmath::Meter::new(|items| i.check_limits(items / PATH_ITEMS_PER_STEP))
}

/// For work whose size is known before it starts: charges `steps`, then
/// stops the program if `bytes` more of heap would pass its memory limit
/// (#883). The interpreter looks only at what is held already, so the room
/// is taken, never written to, looked at and given back.
pub(crate) fn room(i: &mut Interp, steps: u64, bytes: usize) -> OpResult {
    i.check_limits(steps)?;
    let limits = i.limits();
    if limits.max_memory.is_none() && limits.max_interp_memory.is_none() {
        return Ok(());
    }
    let mut taken: Vec<u8> = Vec::new();
    if taken.try_reserve_exact(bytes).is_err() {
        return Err(PsError::MemoryExceeded);
    }
    // Or the compiler may leave out an allocation nothing uses.
    std::hint::black_box(&taken);
    i.check_limits(0)
}

/// [`room`] for `items` things a walk makes, `bytes` of heap each.
pub(crate) fn room_for(i: &mut Interp, items: usize, bytes: usize) -> OpResult {
    room(
        i,
        items as u64 / PATH_ITEMS_PER_STEP,
        items.saturating_mul(bytes),
    )
}

/// A plane's dictionary as `onplane`, `projectpath` and `planepoint` take
/// it.
fn parse_plane(ctx: &Shared, v: &Value, who: &str) -> Result<Plane, PsError> {
    if !matches!(v, Value::Dict(_)) {
        return fail(
            ctx,
            PsError::Typecheck,
            format!(
                "{who} takes a plane dictionary, << /Tilt 60 >> for one; << >> is the flat plane"
            ),
        );
    }
    let view_w = {
        let c = ctx.borrow();
        c.views.last().map_or(c.width, |v| v.0)
    };
    let num = |key: &str, default: f64| -> Result<f64, PsError> {
        match v.get(key) {
            None => Ok(default),
            Some(x) => match x.as_f64() {
                Some(n) if n.is_finite() => Ok(n),
                _ => fail(
                    ctx,
                    PsError::Typecheck,
                    format!("{who}: /{key} must be a number"),
                ),
            },
        }
    };
    let pair = |key: &str| -> Result<Option<(f64, f64)>, PsError> {
        match v.get(key) {
            None => Ok(None),
            Some(x) => match x.as_numbers().as_deref() {
                Some([a, b]) if a.is_finite() && b.is_finite() => Ok(Some((*a, *b))),
                _ => fail(
                    ctx,
                    PsError::Typecheck,
                    format!("{who}: /{key} must be [a b], two numbers"),
                ),
            },
        }
    };
    let distance = num("Distance", view_w)?;
    if distance <= 0.0 {
        return fail(
            ctx,
            PsError::Rangecheck,
            format!("{who}: /Distance (how far the eye is from the screen) must be more than 0"),
        );
    }
    Ok(Plane {
        tilt: num("Tilt", 0.0)?,
        turn: num("Turn", 0.0)?,
        depth: num("Depth", 0.0)?,
        eye: pair("Eye")?.unwrap_or((0.0, 0.0)),
        distance,
        fade: pair("Fade")?,
    })
}

/// Device pixels per unit of a matrix's user space: the square root of its
/// determinant's size.
fn matrix_scale(m: &[f64; 6]) -> f64 {
    (m[0] * m[3] - m[1] * m[2]).abs().sqrt().max(1e-9)
}

/// Take the canvas out of the interpreter, run `f` on its pixels, put it
/// back.
/// Clear every pixel of `area` outside `r` (both x0, y0, x1, y1), on a
/// layer that is transparent outside `area`: what a blur or glow spread
/// past a component's box. Returns the part of `area` left: the layer is
/// transparent outside it.
fn clear_outside(px: &mut [u8], w: usize, area: [usize; 4], r: [usize; 4]) -> [usize; 4] {
    let keep = raster::intersect(area, r);
    if keep == area {
        return area;
    }
    let [x0, y0, x1, y1] = area;
    for y in y0..y1 {
        let row = &mut px[y * w * 4..(y + 1) * w * 4];
        if y < keep[1] || y >= keep[3] || keep[2] <= keep[0] {
            row[x0 * 4..x1 * 4].fill(0);
        } else {
            row[x0 * 4..keep[0] * 4].fill(0);
            row[keep[2] * 4..x1 * 4].fill(0);
        }
    }
    keep
}

/// Put back the pixels outside `r` from `orig`: a blur or glow applied in
/// place to a canvas that also holds other drawing (blurlayer, glowlayer
/// inside a component) must leave that drawing as it was.
fn keep_outside(px: &mut [u8], orig: &[u8], w: usize, h: usize, r: [usize; 4]) {
    if r == [0, 0, w, h] {
        return;
    }
    for y in 0..h {
        let row = y * w * 4..(y + 1) * w * 4;
        if y < r[1] || y >= r[3] {
            px[row.clone()].copy_from_slice(&orig[row]);
        } else {
            let (a, b) = (y * w * 4, r[0].min(w) * 4);
            px[a..a + b].copy_from_slice(&orig[a..a + b]);
            let (c, d) = (y * w * 4 + r[2].min(w) * 4, (y + 1) * w * 4);
            px[c..d].copy_from_slice(&orig[c..d]);
        }
    }
}

/// The most points `alignpath` compares (its work grows as the square).
const ALIGN_MAX_POINTS: usize = 2048;

/// The most contours `alignpath` pairs in one shape (the pairing's work grows
/// as the cube).
const ALIGN_MAX_CONTOURS: usize = 256;

/// The most points `resampleeach` gives, all subpaths together.
const EACH_MAX_POINTS: usize = 200_000;

/// A shape as `morphpath` and `alignpath` take it: one outline as a flat
/// `[x y x y ...]`, or a list of contours, each one of those (from
/// `resampleeach`).
enum Shape {
    Flat(Vec<f64>),
    Contours(Vec<Vec<f64>>),
}

impl Shape {
    /// As a list of contours: a flat outline is a list of one (none, if it
    /// is empty), held to the rule `pop_shape` holds a list's contours to.
    fn contours(self, ctx: &Shared, who: &str) -> Result<Vec<Vec<f64>>, PsError> {
        match self {
            Shape::Contours(c) => Ok(c),
            Shape::Flat(f) if f.is_empty() => Ok(Vec::new()),
            Shape::Flat(f) if f.len() % 2 != 0 || f.len() == 2 => fail(
                ctx,
                PsError::Rangecheck,
                format!("{who}: an outline must hold x y pairs, two at least"),
            ),
            Shape::Flat(f) => Ok(vec![f]),
        }
    }
}

/// Pop a [`Shape`]. A list of contours must hold arrays of x y pairs, each
/// empty or of two points at least.
fn pop_shape(i: &mut Interp, ctx: &Shared, who: &str) -> Result<Shape, PsError> {
    match i.pop_numbers() {
        Ok(flat) => return Ok(Shape::Flat(flat)),
        Err(PsError::Typecheck) => {}
        Err(e) => return Err(e),
    }
    let v = i.pop_value()?;
    let parsed = match &v {
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Array(c) => c.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>(),
                _ => None,
            })
            .collect::<Option<Vec<Vec<f64>>>>(),
        _ => None,
    };
    // On an error the operand goes back where it was.
    let Some(out) = parsed else {
        i.push_value(&v)?;
        return fail(
            ctx,
            PsError::Typecheck,
            format!(
                "{who} takes an array of x y pairs (from resamplepath) or an array of such arrays, one a contour (from resampleeach)"
            ),
        );
    };
    if out.iter().any(|c| c.len() % 2 != 0 || c.len() == 2) {
        i.push_value(&v)?;
        return fail(
            ctx,
            PsError::Rangecheck,
            format!("{who}: a contour must hold x y pairs, two at least (or none)"),
        );
    }
    Ok(Shape::Contours(out))
}

/// `alignpath`'s limits on lists of contours: the pairing and turning are
/// native work outside the interpreter's budgets.
fn check_contours_to_align(ctx: &Shared, a: &[Vec<f64>], b: &[Vec<f64>]) -> Result<(), PsError> {
    if a.len().max(b.len()) > ALIGN_MAX_CONTOURS {
        return fail(
            ctx,
            PsError::Limitcheck,
            format!("alignpath: at most {ALIGN_MAX_CONTOURS} contours per shape"),
        );
    }
    let n = a.iter().chain(b).map(|c| c.len() / 2).max().unwrap_or(0);
    if n > ALIGN_MAX_POINTS {
        return fail(
            ctx,
            PsError::Limitcheck,
            format!("alignpath: at most {ALIGN_MAX_POINTS} points per contour (resample to fewer)"),
        );
    }
    let sizes: std::collections::BTreeSet<usize> = a
        .iter()
        .chain(b)
        .filter(|c| !c.is_empty())
        .map(|c| c.len())
        .collect();
    if sizes.len() > 1 {
        return fail(
            ctx,
            PsError::Rangecheck,
            "alignpath: every contour of the two shapes must hold the same number of points (resampleeach both with the same count)",
        );
    }
    // The turning compares every pair of points of each pair of contours.
    let work: usize = a.iter().map(|c| (c.len() / 2).pow(2)).sum();
    if work > ALIGN_MAX_POINTS * ALIGN_MAX_POINTS {
        return fail(
            ctx,
            PsError::Limitcheck,
            format!(
                "alignpath: too many points to compare ({} contours of {n}; resample to fewer)",
                a.len()
            ),
        );
    }
    Ok(())
}

/// A list of contours as a PostScript array of arrays.
fn contour_value(cs: &[Vec<f64>]) -> Value {
    Value::Array(
        cs.iter()
            .map(|c| Value::Array(c.iter().map(|x| Value::Real(*x)).collect()))
            .collect(),
    )
}

pub(crate) fn with_canvas_pixels(
    i: &mut Interp,
    ctx: &Shared,
    f: impl FnOnce(&mut [u8], usize, usize, &mut Vec<u8>),
) -> OpResult {
    refuse_in_group(
        i,
        ctx,
        "`blurlayer`, `glowlayer`, `vignette` or `filmgrain`",
        "`<< /Alpha 0.5 >> begingroup ... endgroup 4 blurlayer`",
    )?;
    let (w, h) = i.canvas_size();
    // A spare stands in as the canvas while `f` runs; nothing paints on
    // it, so it goes back with what it held.
    let (spare, dirty) = take_spare(ctx, w, h)?;
    let mut canvas = i.swap_canvas(spare).map_err(|_| PsError::Rangecheck)?;
    let mut scratch = std::mem::take(&mut ctx.borrow_mut().scratch);
    f(
        canvas.premultiplied_rgba8_mut(),
        w as usize,
        h as usize,
        &mut scratch,
    );
    let spare = i.swap_canvas(canvas).map_err(|_| PsError::Rangecheck)?;
    ctx.borrow_mut().scratch = scratch;
    put_spare(ctx, spare, dirty);
    Ok(())
}

/// The most spare pages kept: enough for the layers a frame usually has
/// open at once (a `glowing` inside a `faded` holds two, and its clip
/// mask a third), so a frame allocates none.
const MAX_SPARES: usize = 3;

/// A canvas-sized page `w` by `h` from the spares, with the rectangle
/// outside which it is transparent, or a new transparent one.
pub(crate) fn take_spare(ctx: &Shared, w: u32, h: u32) -> Result<(Page, [usize; 4]), PsError> {
    let mut c = ctx.borrow_mut();
    while let Some((p, dirty)) = c.spares.pop() {
        if (p.width(), p.height()) == (w, h) {
            return Ok((p, dirty));
        }
    }
    drop(c);
    let p = Page::transparent(w, h).ok_or(PsError::Limitcheck)?;
    Ok((p, [0, 0, 0, 0]))
}

/// Keep `page` as a spare; `dirty` holds every pixel of it that is not
/// transparent black.
pub(crate) fn put_spare(ctx: &Shared, page: Page, dirty: [usize; 4]) {
    let mut c = ctx.borrow_mut();
    if c.spares.len() < MAX_SPARES {
        c.spares.push((page, dirty));
    }
}

/// Open a layer for `who` (a phrase naming the word, for an error) and
/// `example` (how to write it with the group inside).
pub(crate) fn begin_layer(i: &mut Interp, ctx: &Shared, who: &str, example: &str) -> OpResult {
    refuse_in_group(i, ctx, who, example)?;
    if ctx.borrow().layers.len() >= MAX_LAYERS {
        return fail(
            ctx,
            PsError::Limitcheck,
            format!("more than {MAX_LAYERS} nested layers"),
        );
    }
    let (w, h) = i.canvas_size();
    // A spare is transparent but for its dirty rectangle: clear only that.
    let (mut layer, dirty) = take_spare(ctx, w, h)?;
    raster::clear_area(layer.premultiplied_rgba8_mut(), w as usize, dirty);
    let below = i.swap_canvas(layer).map_err(|_| PsError::Rangecheck)?;
    let shown = i.shown_text_count();
    let mut c = ctx.borrow_mut();
    let n = c.layers.len();
    c.layer_text.truncate(n);
    c.layer_text.push(shown);
    c.layers.push(below);
    Ok(())
}

/// Start a layer whose ending is decided now and applied by `.layerend`.
fn begin_pending(
    i: &mut Interp,
    ctx: &Shared,
    end: LayerEnd,
    who: &str,
    example: &str,
) -> OpResult {
    begin_layer(i, ctx, who, example)?;
    ctx.borrow_mut().pending.push(end);
    Ok(())
}

const PLAIN: LayerEnd = LayerEnd {
    opacity: 1.0,
    blend: Blend::Normal,
    blur: 0.0,
    glow: (0.0, 0.0),
    clip: None,
    who: "`faded`",
};

/// The clip `.clipmask` captured for the effect about to begin, or none.
fn take_clip(ctx: &Shared) -> Option<ClipMask> {
    ctx.borrow_mut().clip_taken.take().flatten()
}

/// `.maskbegin`, with the clip as the current path in device space (see
/// `.clipmask` in the prelude): the rectangle to paint through the clip,
/// on a fresh layer, and true; or false when the clip is empty and there
/// is nothing to paint.
fn mask_begin(i: &mut Interp, ctx: &Shared) -> OpResult {
    if groups_open(i) > 0 {
        // The effect asking for the mask refuses to run here, naming
        // itself; painting the mask would mark the group's layer.
        ctx.borrow_mut().clip_taken = Some(None);
        i.push_bool(false);
        return Ok(());
    }
    let (w, h) = i.canvas_size();
    let path = i.current_path()?;
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut grow = |x: f64, y: f64| {
        b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
    };
    for s in &path {
        match *s {
            PathSegment::MoveTo(x, y) | PathSegment::LineTo(x, y) => grow(x, y),
            PathSegment::CurveTo(x1, y1, x2, y2, x3, y3) => {
                grow(x1, y1);
                grow(x2, y2);
                grow(x3, y3);
            }
            PathSegment::Close => {}
        }
    }
    // The newest clip's box, a pixel wider all round, on the canvas: the
    // older clips it was intersected with lie inside it, and painting
    // through the clip itself gives the exact coverage.
    let x0 = (b[0].floor() - 1.0).max(0.0);
    let y0 = (b[1].floor() - 1.0).max(0.0);
    let x1 = (b[2].ceil() + 1.0).min(f64::from(w));
    let y1 = (b[3].ceil() + 1.0).min(f64::from(h));
    if !(x1 > x0 && y1 > y0) {
        // Everything is clipped away: the effect may show nothing.
        let mut c = ctx.borrow_mut();
        let mut alpha = c.mask_pool.pop().unwrap_or_default();
        alpha.clear();
        alpha.resize((w * h) as usize, 0);
        c.clip_taken = Some(Some(ClipMask {
            alpha,
            support: [0, 0, 0, 0],
        }));
        drop(c);
        i.push_bool(false);
        return Ok(());
    }
    begin_layer(
        i,
        ctx,
        "`blurred`, `glowing`, `blurlayer`, `glowlayer`, `vignette` or `filmgrain`",
        "`4 { << /Alpha 0.5 >> begingroup ... endgroup } blurred`",
    )?;
    i.push_numbers(&[x0, y0, x1 - x0, y1 - y0]);
    i.push_bool(true);
    Ok(())
}

/// `.maskend`: close the layer `.maskbegin` opened and keep its coverage
/// as the clip; none at all when it covers the whole canvas.
fn mask_end(i: &mut Interp, ctx: &Shared) -> OpResult {
    let Some(below) = ctx.borrow_mut().layers.pop() else {
        return fail(ctx, PsError::Rangecheck, ".maskend without .maskbegin");
    };
    let page = i.swap_canvas(below).map_err(|_| PsError::Rangecheck)?;
    let (w, h) = (page.width() as usize, page.height() as usize);
    let px = page.premultiplied_rgba8();
    // Only the painted box is read: outside it the mask is transparent.
    let ink = raster::ink_area(px, w, h);
    let mut c = ctx.borrow_mut();
    let full = ink == Some([0, 0, w, h]) && px.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let clip = if full {
        None
    } else {
        let mut alpha = c.mask_pool.pop().unwrap_or_default();
        alpha.clear();
        alpha.resize(w * h, 0);
        let [x0, y0, x1, y1] = ink.unwrap_or([0, 0, 0, 0]);
        for y in y0..y1 {
            let src = &px[(y * w + x0) * 4..(y * w + x1) * 4];
            for (a, p) in alpha[y * w + x0..y * w + x1]
                .iter_mut()
                .zip(src.as_chunks::<4>().0)
            {
                *a = p[3];
            }
        }
        let mut s = [w, h, 0, 0];
        for y in y0..y1 {
            let row = &alpha[y * w..(y + 1) * w];
            if let (Some(a), Some(b)) = (
                row.iter().position(|v| *v != 0),
                row.iter().rposition(|v| *v != 0),
            ) {
                s = [s[0].min(a), s[1].min(y), s[2].max(b + 1), s[3].max(y + 1)];
            }
        }
        if s[2] <= s[0] {
            s = [0, 0, 0, 0];
        }
        Some(ClipMask { alpha, support: s })
    };
    c.clip_taken = Some(clip);
    drop(c);
    put_spare(ctx, page, ink.unwrap_or([0, 0, 0, 0]));
    Ok(())
}

/// Confine an effect's spread to the clip it began under: zero what lies
/// outside the clip (a layer, whose own drawing was clipped already), or
/// with `orig`, put back what was there (the canvas, or a layer drawn on
/// before the clip was set). Without `orig` only `within` is visited: the
/// layer is transparent outside it.
fn apply_clip(px: &mut [u8], w: usize, clip: &ClipMask, orig: Option<&[u8]>, within: [usize; 4]) {
    match orig {
        None => raster::mask_multiply(px, w, &clip.alpha, clip.support, within),
        Some(o) => raster::mask_mix(px, o, &clip.alpha),
    }
}

fn blend_named(ctx: &Shared, name: &str) -> Result<Blend, PsError> {
    match Blend::from_name(name) {
        Some(b) => Ok(b),
        None => fail(
            ctx,
            PsError::Rangecheck,
            format!("unknown blend mode /{name}. Known: /normal /add /screen /multiply"),
        ),
    }
}

/// Close the innermost layer and composite it onto the page below. `area`
/// is a rectangle outside which the layer is known to be transparent; none
/// has it found.
fn end_layer(
    i: &mut Interp,
    ctx: &Shared,
    opacity: f64,
    blend: Blend,
    who: &str,
    area: Option<[usize; 4]>,
) -> OpResult {
    if ctx.borrow().layers.is_empty() {
        return fail(
            ctx,
            PsError::Rangecheck,
            "endlayer without a matching beginlayer",
        );
    }
    refuse_unclosed_inside(i, ctx, who)?;
    let Some(mut below) = ctx.borrow_mut().layers.pop() else {
        return fail(ctx, PsError::Rangecheck, "a layer is missing");
    };
    let (w, h) = i.canvas_size();
    let (w, h) = (w as usize, h as usize);
    let area = area.unwrap_or_else(|| {
        raster::ink_area(i.canvas_premultiplied_rgba8(), w, h).unwrap_or([0, 0, 0, 0])
    });
    // Transparent pixels change nothing in any blend: only the layer's
    // painted area is composited.
    raster::composite_area(
        below.premultiplied_rgba8_mut(),
        i.canvas_premultiplied_rgba8(),
        w,
        area,
        opacity,
        blend,
    );
    let layer = i.swap_canvas(below).map_err(|_| PsError::Rangecheck)?;
    // The finished layer is the right size to be the next spare.
    put_spare(ctx, layer, area);
    Ok(())
}

/// `blurlayer` (no strength) or `glowlayer`: spread what is on the canvas,
/// within the component's box and the clip in force.
fn spread_layer(i: &mut Interp, ctx: &Shared, radius: f64, strength: Option<f64>) -> OpResult {
    let clip = take_clip(ctx);
    let sigma = radius * ctx.borrow().px_scale * ctx.borrow().unit_scale();
    let (cw, ch) = i.canvas_size();
    let rect = ctx.borrow().effect_rect(cw as usize, ch as usize);
    with_canvas_pixels(i, ctx, |px, w, h, scratch| {
        // These work in place on a canvas that may hold other drawing (the
        // movie's, around a component): what lies outside the component's
        // box or the clip keeps its earlier pixels.
        let orig = (clip.is_some() || rect != [0, 0, w, h]).then(|| px.to_vec());
        match strength {
            None => raster::blur(px, w, h, sigma, scratch),
            Some(k) => raster::glow(px, w, h, sigma, k.clamp(0.0, 2.0), scratch),
        }
        if let Some(o) = &orig {
            keep_outside(px, o, w, h, rect);
        }
        if let (Some(c), Some(o)) = (&clip, &orig) {
            apply_clip(px, w, c, Some(o), [0, 0, w, h]);
        }
    })?;
    if let Some(c) = clip {
        ctx.borrow_mut().recycle_mask(c);
    }
    Ok(())
}

/// The step rate (and its step's length) as the program sees it now. In a
/// simulation's setup it is the /StepRate once the step procedure is
/// defined, as in its scene; otherwise the moment's. (`dt` in a
/// simulation's setup stays a frame's, as in its scene.)
fn step_clock(i: &Interp, ctx: &Shared) -> (f64, f64) {
    let c = ctx.borrow();
    if c.running == Running::Setup
        && let Some((name, rate)) = &c.setup_sim
        && matches!(i.lookup(name), Some(Value::Other(o)) if o.is_procedure())
    {
        return (*rate, 1.0 / *rate);
    }
    (c.step_rate, c.dt)
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    crate::vocab::install(interp, ctx);
    crate::catalog::install(interp, ctx);
    crate::terminal::install(interp, ctx);
    crate::particles::install(interp, ctx);
    crate::playlist::install(interp, ctx);
    crate::options::install(interp, ctx);
    crate::publish::install(interp, ctx);
    crate::ca::install(interp, ctx);
    crate::physics::install(interp, ctx);
    crate::sound::install(interp, ctx);
    crate::layercache::install(interp, ctx);
    crate::soft::install(interp, ctx);
    // --- declaration ----------------------------------------------------
    reg(interp, ctx, ".animation", |i, ctx| {
        let decl = i.pop_value()?;
        if !matches!(decl, Value::Dict(_)) {
            return fail(
                ctx,
                PsError::Typecheck,
                "animation takes a dictionary: << /Size [1280 720] /Duration 6 /FPS 30 >> animation",
            );
        }
        let mut c = ctx.borrow_mut();
        if c.running != Running::Probe && c.running != Running::Setup {
            c.hint = Some(
                "animation declares the movie; call it once, at the top of the program".into(),
            );
            return Err(PsError::Rangecheck);
        }
        c.decl = Some(decl);
        let stop = c.probing;
        drop(c);
        i.push_bool(stop);
        Ok(())
    });

    // --- the clock ------------------------------------------------------
    reg(interp, ctx, "now", |i, ctx| {
        i.push_real(ctx.borrow().scope().t);
        Ok(())
    });
    reg(interp, ctx, "progress", |i, ctx| {
        let s = ctx.borrow().scope();
        let u = if s.dur > 0.0 && s.dur.is_finite() {
            (s.t / s.dur).clamp(0.0, 1.0)
        } else {
            0.0
        };
        i.push_real(u);
        Ok(())
    });
    reg(interp, ctx, "span", |i, ctx| {
        i.push_real(ctx.borrow().scope_span());
        Ok(())
    });
    reg(interp, ctx, "globaltime", |i, ctx| {
        i.push_real(ctx.borrow().movie_clock().t);
        Ok(())
    });
    reg(interp, ctx, "frame", |i, ctx| {
        i.push_int(ctx.borrow().frame());
        Ok(())
    });
    reg(interp, ctx, "fps", |i, ctx| {
        i.push_real(ctx.borrow().fps);
        Ok(())
    });
    reg(interp, ctx, "dt", |i, ctx| {
        i.push_real(ctx.borrow().dt);
        Ok(())
    });
    reg(interp, ctx, "steprate", |i, ctx| {
        let (rate, _) = step_clock(i, ctx);
        i.push_real(rate);
        Ok(())
    });
    reg(interp, ctx, "stepnow", |i, ctx| {
        i.push_int(ctx.borrow().step_view().2);
        Ok(())
    });
    reg(interp, ctx, "stepat", |i, ctx| {
        let t = i.pop_f64()?;
        if !t.is_finite() {
            return fail(ctx, PsError::Rangecheck, "stepat takes a time in seconds");
        }
        let (rate, _) = step_clock(i, ctx);
        let k = crate::ctx::step_reaching(t, rate).clamp(0, i64::from(i32::MAX));
        i.push_int(k);
        Ok(())
    });
    reg(interp, ctx, "duration", |i, ctx| {
        i.push_real(ctx.borrow().movie_length());
        Ok(())
    });
    reg(interp, ctx, "width", |i, ctx| {
        let c = ctx.borrow();
        i.push_real(c.views.last().map_or(c.width, |v| v.0));
        Ok(())
    });
    reg(interp, ctx, "height", |i, ctx| {
        let c = ctx.borrow();
        i.push_real(c.views.last().map_or(c.height, |v| v.1));
        Ok(())
    });
    reg(interp, ctx, "movieseed", |i, ctx| {
        i.push_int(ctx.borrow().seed());
        Ok(())
    });

    // --- time scopes (native halves; see prelude.ps) -----------------------
    // Each leaves `proc true` to run the body in the scope it pushed, or
    // `false` when the body is not live now.
    reg(interp, ctx, ".during", |i, ctx| {
        let body = pop_proc(i, ctx, "during")?;
        let (b, a) = (i.pop_f64()?, i.pop_f64()?);
        let (s, within) = ctx.borrow().scope_within(a, b);
        if within {
            push_scope(
                ctx,
                TimeScope {
                    live: s.live,
                    ..TimeScope::window(s.t - a, b - a)
                },
            )?;
            i.push_value(&body)?;
            i.push_bool(true);
        } else {
            i.push_bool(false);
        }
        Ok(())
    });
    reg(interp, ctx, ".after", |i, ctx| {
        let body = pop_proc(i, ctx, "after")?;
        let a = i.pop_f64()?;
        let (s, within) = ctx.borrow().scope_within(a, f64::INFINITY);
        if within {
            push_scope(
                ctx,
                TimeScope {
                    live: s.live,
                    ..TimeScope::window(s.t - a, (s.dur - a).max(0.0))
                },
            )?;
            i.push_value(&body)?;
            i.push_bool(true);
        } else {
            i.push_bool(false);
        }
        Ok(())
    });
    reg(interp, ctx, ".before", |i, ctx| {
        let body = pop_proc(i, ctx, "before")?;
        let b = i.pop_f64()?;
        let (s, within) = ctx.borrow().scope_within(f64::NEG_INFINITY, b);
        if within {
            push_scope(
                ctx,
                TimeScope {
                    live: s.live,
                    ..TimeScope::window(s.t, b)
                },
            )?;
            i.push_value(&body)?;
            i.push_bool(true);
        } else {
            i.push_bool(false);
        }
        Ok(())
    });
    reg(interp, ctx, ".delayed", |i, ctx| {
        let body = pop_proc(i, ctx, "delayed")?;
        let d = i.pop_f64()?;
        ctx.borrow().note_times(&[d]);
        let s = ctx.borrow().scope_unread();
        push_scope(
            ctx,
            // A pure shift of the clock: the window shortens (so `progress`
            // and `span` are as they always were) but the period that
            // `turns` and `loopnoise` close over does not.
            TimeScope {
                t: s.t - d,
                dur: s.dur - d,
                cycle: s.cycle,
                live: s.live,
            },
        )?;
        i.push_value(&body)?;
        Ok(())
    });
    reg(interp, ctx, ".timescaled", |i, ctx| {
        let body = pop_proc(i, ctx, "timescaled")?;
        let k = i.pop_f64()?;
        let s = ctx.borrow().scope_unread();
        push_scope(
            ctx,
            TimeScope {
                t: s.t * k,
                dur: s.dur * k.abs(),
                cycle: s.cycle * k.abs(),
                live: s.live,
            },
        )?;
        i.push_value(&body)?;
        Ok(())
    });
    reg(interp, ctx, ".looped", |i, ctx| {
        let body = pop_proc(i, ctx, "looped")?;
        let p = i.pop_f64()?;
        if p.is_nan() || p <= 0.0 {
            return fail(
                ctx,
                PsError::Rangecheck,
                "looped: the period must be positive",
            );
        }
        let s = ctx.borrow().scope_unread();
        push_scope(
            ctx,
            TimeScope {
                live: s.live,
                ..TimeScope::window(s.t.rem_euclid(p), p)
            },
        )?;
        i.push_value(&body)?;
        Ok(())
    });
    reg(interp, ctx, ".pingpong", |i, ctx| {
        let body = pop_proc(i, ctx, "pingpong")?;
        let p = i.pop_f64()?;
        if p.is_nan() || p <= 0.0 {
            return fail(
                ctx,
                PsError::Rangecheck,
                "pingpong: the period must be positive",
            );
        }
        let s = ctx.borrow().scope_unread();
        let phase = s.t.rem_euclid(2.0 * p);
        let t = if phase < p { phase } else { 2.0 * p - phase };
        push_scope(
            ctx,
            TimeScope {
                live: s.live,
                ..TimeScope::window(t, p)
            },
        )?;
        i.push_value(&body)?;
        Ok(())
    });
    reg(interp, ctx, ".attime", |i, ctx| {
        let body = pop_proc(i, ctx, "attime")?;
        let t = i.pop_f64()?;
        // Its time is given, not the clock's: only its window is the
        // outer scope's, and that is not a read.
        let s = ctx.borrow().scope_unread();
        push_scope(
            ctx,
            TimeScope {
                t,
                dur: s.dur,
                cycle: s.cycle,
                live: false,
            },
        )?;
        i.push_value(&body)?;
        Ok(())
    });
    reg(interp, ctx, ".timewindow", |i, ctx| {
        let body = pop_proc(i, ctx, "timewindow")?;
        let (dur, t) = (i.pop_f64()?, i.pop_f64()?);
        push_scope(
            ctx,
            TimeScope {
                live: false,
                ..TimeScope::window(t, dur)
            },
        )?;
        i.push_value(&body)?;
        Ok(())
    });
    reg(interp, ctx, ".globally", |i, ctx| {
        let body = pop_proc(i, ctx, "globally")?;
        let clock = ctx.borrow().movie_scope();
        push_scope(ctx, clock)?;
        i.push_value(&body)?;
        Ok(())
    });
    reg(interp, ctx, ".reversed", |i, ctx| {
        let body = pop_proc(i, ctx, "reversed")?;
        let s = ctx.borrow().scope_unread();
        push_scope(
            ctx,
            TimeScope {
                t: s.dur - s.t,
                dur: s.dur,
                cycle: s.cycle,
                live: s.live,
            },
        )?;
        i.push_value(&body)?;
        Ok(())
    });
    reg(interp, ctx, ".timepop", |_, ctx| {
        ctx.borrow_mut().pop_scope();
        Ok(())
    });
    // --- files loaded with `run` (see the prelude's `run` and `bind`) ----
    // - .libenter -   a `run` begins loading a file, named on the stack
    reg(interp, ctx, ".libenter", |i, ctx| {
        let mut c = ctx.borrow_mut();
        note_file(i, &mut c);
        c.lib_runs = c.lib_runs.saturating_add(1);
        Ok(())
    });
    // - .libleave -   that file has loaded
    reg(interp, ctx, ".libleave", |_, ctx| {
        let mut c = ctx.borrow_mut();
        c.lib_runs = c.lib_runs.saturating_sub(1);
        Ok(())
    });
    // - .inlib bool   a file is loading: `bind` leaves psanim's names alone
    reg(interp, ctx, ".inlib", |i, ctx| {
        i.push_bool(ctx.borrow().lib_runs > 0);
        Ok(())
    });
    // [ dur proc dur proc ... ] .sequence -> proc true | false
    reg(interp, ctx, ".sequence", |i, ctx| {
        let Value::Array(items) = i.pop_value()? else {
            return fail(
                ctx,
                PsError::Typecheck,
                "sequence takes an array: [ dur {..} dur {..} ]",
            );
        };
        if items.len() % 2 != 0 {
            return fail(
                ctx,
                PsError::Rangecheck,
                "sequence: the array must be dur/procedure pairs",
            );
        }
        let s = ctx.borrow().scope();
        let mut start = 0.0;
        for pair in items.chunks(2) {
            let Some(dur) = pair[0].as_f64() else {
                return fail(
                    ctx,
                    PsError::Typecheck,
                    "sequence: each pair starts with a duration in seconds",
                );
            };
            if s.t >= start && s.t < start + dur {
                if matches!(pair[1], Value::Null) {
                    break; // a gap: nothing plays
                }
                i.push_value(&pair[1])?;
                let body = pop_proc(i, ctx, "sequence")?;
                push_scope(
                    ctx,
                    TimeScope {
                        live: s.live,
                        ..TimeScope::window(s.t - start, dur)
                    },
                )?;
                i.push_value(&body)?;
                i.push_bool(true);
                return Ok(());
            }
            start += dur;
        }
        i.push_bool(false);
        Ok(())
    });
    // [ [dur proc] [dur /transition] [dur proc] ... ] .reel
    //   -> 0                                   nothing live
    //    | proc 1                              one clip, its scope pushed
    //    | kind u tB dB procB tA dA procA 2    a transition from A to B
    reg(interp, ctx, ".reel", |i, ctx| {
        let Value::Array(items) = i.pop_value()? else {
            return fail(
                ctx,
                PsError::Typecheck,
                "reel takes an array of [dur proc] and [dur /transition]",
            );
        };
        let s = ctx.borrow().scope();
        let t = s.t;
        let plan = match plan_reel(i, &items, true) {
            Ok(p) => p,
            Err(msg) => return fail(ctx, PsError::Rangecheck, msg),
        };
        for clip in &plan {
            let end = clip.start + clip.dur;
            ctx.borrow().note_times(&[clip.start, end]);
        }
        // For `psanim check` alone: a render leaves this off.
        if s.live && ctx.borrow().record_joins {
            let starts = plan.iter().skip(1).map(|c| c.start).collect();
            let ends = reel_ends(&plan, s.dur);
            ctx.borrow_mut().note_reel_joins(t, starts, ends);
        }
        for (k, clip) in plan.iter().enumerate() {
            // A transition into this clip covers [start, start + lead).
            if let Some((kind, lead)) = &clip.lead
                && k > 0
                && t >= clip.start
                && t < clip.start + lead
            {
                let prev = &plan[k - 1];
                i.push_name(kind);
                i.push_real((t - clip.start) / lead);
                i.push_real(t - clip.start);
                i.push_real(clip.dur);
                i.push_value(clip.body)?;
                i.push_real(t - prev.start);
                i.push_real(prev.dur);
                i.push_value(prev.body)?;
                i.push_int(2);
                return Ok(());
            }
            if t >= clip.start && t < clip.start + clip.dur {
                // Not in this clip's lead-in, and the next clip's lead-in
                // (which overlaps this one's end) is tested on its turn.
                let next_lead = plan
                    .get(k + 1)
                    .is_some_and(|n| n.lead.is_some() && t >= n.start);
                if !next_lead {
                    i.push_value(clip.body)?;
                    let body = pop_proc(i, ctx, "reel")?;
                    push_scope(
                        ctx,
                        TimeScope {
                            live: s.live,
                            ..TimeScope::window(t - clip.start, clip.dur)
                        },
                    )?;
                    i.push_value(&body)?;
                    i.push_int(1);
                    return Ok(());
                }
            }
        }
        i.push_int(0);
        Ok(())
    });
    reg(interp, ctx, "reelduration", |i, ctx| {
        let Value::Array(items) = i.pop_value()? else {
            return fail(ctx, PsError::Typecheck, "reelduration takes a reel array");
        };
        match plan_reel(i, &items, false) {
            Ok(plan) => {
                let total = plan.last().map_or(0.0, |c| c.start + c.dur);
                // Remember what was reported, so the load can check it once
                // the program has defined its clips and transitions. Only the
                // program's top level counts: a frame may measure freely.
                let mut c = ctx.borrow_mut();
                if c.running == Running::Setup && c.measured_reels.len() < 64 {
                    c.measured_reels.push((items.to_vec(), total));
                }
                drop(c);
                i.push_real(total);
                Ok(())
            }
            Err(msg) => fail(ctx, PsError::Rangecheck, msg),
        }
    });

    // --- values over time ---------------------------------------------------
    reg(interp, ctx, "ease", |i, ctx| {
        let name = i.pop_name()?;
        let x = i.pop_f64()?;
        let v = ease_named(ctx, &name, x)?;
        i.push_real(v);
        Ok(())
    });
    reg(interp, ctx, "tween", |i, ctx| {
        let name = i.pop_name()?;
        let (b, a) = (i.pop_f64()?, i.pop_f64()?);
        ctx.borrow().note_times(&[a, b]);
        let t = ctx.borrow().scope().t;
        let u = if b > a {
            (t - a) / (b - a)
        } else if t >= b {
            1.0
        } else {
            0.0
        };
        let v = ease_named(ctx, &name, u)?;
        i.push_real(v);
        Ok(())
    });
    reg(interp, ctx, "ramp", |i, ctx| {
        let (b, a) = (i.pop_f64()?, i.pop_f64()?);
        ctx.borrow().note_times(&[a, b]);
        let t = ctx.borrow().scope().t;
        let u = if b > a {
            ((t - a) / (b - a)).clamp(0.0, 1.0)
        } else if t >= b {
            1.0
        } else {
            0.0
        };
        i.push_real(u);
        Ok(())
    });
    reg(interp, ctx, "between", |i, ctx| {
        let (b, a) = (i.pop_value()?, i.pop_value()?);
        let u = i.pop_f64()?;
        match lerp_value(&a, &b, u) {
            Some(v) => {
                i.push_value(&v)?;
                Ok(())
            }
            None => fail(
                ctx,
                PsError::Typecheck,
                "between: u a b, where a and b are numbers or arrays of numbers of one length",
            ),
        }
    });
    reg(interp, ctx, "clamp", |i, _| {
        let (hi, lo, x) = (i.pop_f64()?, i.pop_f64()?, i.pop_f64()?);
        i.push_real(x.max(lo).min(hi));
        Ok(())
    });
    reg(interp, ctx, "fmod", |i, ctx| {
        let (m, x) = (i.pop_f64()?, i.pop_f64()?);
        if m == 0.0 {
            return fail(ctx, PsError::UndefinedResult, "fmod: the modulus is 0");
        }
        // Always in 0..m for a positive m, unlike a remainder: -0.25 1 fmod is 0.75.
        i.push_real(x.rem_euclid(m));
        Ok(())
    });
    reg(interp, ctx, "smoothstep", |i, _| {
        let (x, e1, e0) = (i.pop_f64()?, i.pop_f64()?, i.pop_f64()?);
        let u = if e1 != e0 {
            ((x - e0) / (e1 - e0)).clamp(0.0, 1.0)
        } else if x >= e1 {
            1.0
        } else {
            0.0
        };
        i.push_real(u * u * (3.0 - 2.0 * u));
        Ok(())
    });
    reg(interp, ctx, "remap", |i, _| {
        let (d, c, b, a, x) = (
            i.pop_f64()?,
            i.pop_f64()?,
            i.pop_f64()?,
            i.pop_f64()?,
            i.pop_f64()?,
        );
        let u = if b != a { (x - a) / (b - a) } else { 0.0 };
        i.push_real(c + (d - c) * u);
        Ok(())
    });
    reg(interp, ctx, "keyframes", |i, ctx| {
        let Value::Array(items) = i.pop_value()? else {
            return fail(
                ctx,
                PsError::Typecheck,
                "keyframes takes an array: [ t v /easing t v ... ]",
            );
        };
        let t = ctx.borrow().scope().t;
        let v = eval_keys(ctx, &items, t)?;
        note_key_stops(ctx, "keyframes", &items, t);
        i.push_value(&v)?;
        Ok(())
    });
    reg(interp, ctx, "keyat", |i, ctx| {
        let Value::Array(items) = i.pop_value()? else {
            return fail(ctx, PsError::Typecheck, "keyat: t [ t v /easing t v ... ]");
        };
        let t = i.pop_f64()?;
        let v = eval_keys(ctx, &items, t)?;
        note_key_stops(ctx, "keyat", &items, t);
        i.push_value(&v)?;
        Ok(())
    });
    reg(interp, ctx, "wiggle", |i, ctx| {
        let (amp, freq) = (i.pop_f64()?, i.pop_f64()?);
        let key = pop_key(i, ctx, "wiggle: key freq amp")?;
        let c = ctx.borrow();
        i.push_real(wiggle(c.seed(), key, c.scope().t * freq) * amp);
        Ok(())
    });
    reg(interp, ctx, "turns", |i, ctx| {
        let k = i.pop_f64()?;
        let s = ctx.borrow().scope();
        i.push_real(k * 360.0 * s.cycle_fraction());
        Ok(())
    });
    reg(interp, ctx, "loopnoise", |i, ctx| {
        let radius = i.pop_f64()?;
        let key = pop_key(i, ctx, "loopnoise: key radius")?;
        let c = ctx.borrow();
        let s = c.scope();
        let a = s.cycle_fraction() * std::f64::consts::TAU;
        i.push_real(crate::ctx::noise2(
            c.seed(),
            key,
            radius * a.cos(),
            radius * a.sin(),
        ));
        Ok(())
    });
    reg(interp, ctx, "sincelast", |i, ctx| {
        if i.operand_count() == 0 {
            return Err(PsError::StackUnderflow);
        }
        let Ok(times) = i.pop_numbers() else {
            return fail(
                ctx,
                PsError::Typecheck,
                "sincelast takes an array of times: [1.2 2.5 4] sincelast",
            );
        };
        ctx.borrow().note_times(&times);
        let t = ctx.borrow().scope().t;
        // "Long ago" when none has passed, as `sinceevent` says it.
        let last = times
            .iter()
            .copied()
            .filter(|x| *x <= t)
            .fold(f64::NAN, f64::max);
        i.push_real(if last.is_nan() { 1.0e6 } else { t - last });
        Ok(())
    });
    reg(interp, ctx, "hash01", |i, ctx| {
        let keys = match i.pop_value()? {
            Value::Array(a) => a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>(),
            v => v.as_f64().map(|x| vec![x]),
        };
        let Some(keys) = keys else {
            return fail(
                ctx,
                PsError::Typecheck,
                "hash01 takes a number or an array of numbers as its key",
            );
        };
        i.push_real(hash01(ctx.borrow().seed(), &keys));
        Ok(())
    });

    // --- paths ----------------------------------------------------------------
    reg(interp, ctx, "pathlength", |i, ctx| {
        let polys = flat_path(i, ctx)?;
        i.push_real(pathmath::total_length(&polys));
        Ok(())
    });
    reg(interp, ctx, "pathpoint", |i, ctx| {
        let u = i.pop_f64()?;
        let polys = flat_path(i, ctx)?;
        let total = pathmath::total_length(&polys);
        let Some((x, y, a)) = pathmath::point_at(&polys, u.clamp(0.0, 1.0) * total) else {
            return fail(
                ctx,
                PsError::NoCurrentPoint,
                "pathpoint: there is no current path to walk along",
            );
        };
        i.push_real(x);
        i.push_real(y);
        i.push_real(a);
        Ok(())
    });
    reg(interp, ctx, "trimpath", |i, ctx| {
        let (u1, u0) = (i.pop_f64()?, i.pop_f64()?);
        if u0 <= 0.0 && u1 >= 1.0 {
            return Ok(()); // the whole path, curves intact
        }
        let polys = flat_path(i, ctx)?;
        i.set_current_path(&pathmath::trim(&polys, u0, u1))
    });
    reg(interp, ctx, "trimeach", |i, ctx| {
        let (u1, u0) = (i.pop_f64()?, i.pop_f64()?);
        if u0 <= 0.0 && u1 >= 1.0 {
            return Ok(());
        }
        let polys = flat_path(i, ctx)?;
        i.set_current_path(&pathmath::trim_each(&polys, u0, u1))
    });
    reg(interp, ctx, "resamplepath", |i, ctx| {
        let n = i.pop_int()?;
        if !(2..=20_000).contains(&n) {
            return fail(
                ctx,
                PsError::Rangecheck,
                "resamplepath: the point count must be between 2 and 20000",
            );
        }
        let polys = flat_path(i, ctx)?;
        if polys.is_empty() {
            return fail(
                ctx,
                PsError::NoCurrentPoint,
                "resamplepath: there is no current path",
            );
        }
        let out = pathmath::resample_metered(&polys, n as usize, &mut path_meter(i))?;
        i.push_numbers(&out);
        Ok(())
    });
    reg(interp, ctx, "resampleeach", |i, ctx| {
        let n = i.pop_int()?;
        if !(2..=20_000).contains(&n) {
            return fail(
                ctx,
                PsError::Rangecheck,
                "resampleeach: the point count must be between 2 and 20000",
            );
        }
        let polys = flat_path(i, ctx)?;
        if polys.is_empty() {
            return fail(
                ctx,
                PsError::NoCurrentPoint,
                "resampleeach: there is no current path",
            );
        }
        if polys.len().saturating_mul(n as usize) > EACH_MAX_POINTS {
            return fail(
                ctx,
                PsError::Limitcheck,
                format!(
                    "resampleeach: at most {EACH_MAX_POINTS} points in all ({} subpaths of {n}: resample to fewer)",
                    polys.len()
                ),
            );
        }
        let each = contours::resample_each(&polys, n as usize, &mut path_meter(i))?;
        i.push_value(&contour_value(&each))
    });
    reg(interp, ctx, "morphpath", |i, ctx| {
        let u = i.pop_f64()?;
        let (b, a) = (
            pop_shape(i, ctx, "morphpath")?,
            pop_shape(i, ctx, "morphpath")?,
        );
        let (a, b) = match (a, b) {
            (Shape::Flat(a), Shape::Flat(b)) => (a, b),
            (a, b) => {
                let (a, b) = (a.contours(ctx, "morphpath")?, b.contours(ctx, "morphpath")?);
                return match contours::morph_contours(&a, &b, u) {
                    Ok(path) => i.set_current_path(&path),
                    Err(k) => fail(
                        ctx,
                        PsError::Rangecheck,
                        format!(
                            "morphpath: contour {k} of the two shapes holds a different number of points (resample both with the same count)"
                        ),
                    ),
                };
            }
        };
        if a.len() != b.len() || a.len() < 4 || a.len() % 2 != 0 {
            return fail(
                ctx,
                PsError::Rangecheck,
                "morphpath: both arrays must hold the same number of x y pairs (use the same count with resamplepath)",
            );
        }
        let mut path = Vec::with_capacity(a.len() / 2 + 1);
        for (k, (p, q)) in a.chunks(2).zip(b.chunks(2)).enumerate() {
            let (x, y) = (p[0] + (q[0] - p[0]) * u, p[1] + (q[1] - p[1]) * u);
            path.push(if k == 0 {
                PathSegment::MoveTo(x, y)
            } else {
                PathSegment::LineTo(x, y)
            });
        }
        path.push(PathSegment::Close);
        i.set_current_path(&path)
    });

    reg(interp, ctx, "alignpath", |i, ctx| {
        let (b, a) = (
            pop_shape(i, ctx, "alignpath")?,
            pop_shape(i, ctx, "alignpath")?,
        );
        let (a, b) = match (a, b) {
            (Shape::Flat(a), Shape::Flat(b)) => (a, b),
            (a, b) => {
                let (a, b) = (a.contours(ctx, "alignpath")?, b.contours(ctx, "alignpath")?);
                check_contours_to_align(ctx, &a, &b)?;
                return i.push_value(&contour_value(&contours::align_contours(&a, &b)));
            }
        };
        if a.len() != b.len() || a.len() < 4 || a.len() % 2 != 0 {
            return fail(
                ctx,
                PsError::Rangecheck,
                "alignpath: both arrays must hold the same number of x y pairs (use the same count with resamplepath)",
            );
        }
        // Quadratic native work outside the interpreter's budgets: cap it.
        if a.len() / 2 > ALIGN_MAX_POINTS {
            return fail(
                ctx,
                PsError::Limitcheck,
                format!(
                    "alignpath: at most {ALIGN_MAX_POINTS} points per outline (resample to fewer)"
                ),
            );
        }
        i.push_numbers(&pathmath::align_outline(&a, &b));
        Ok(())
    });
    // --- perspective ------------------------------------------------------
    reg(interp, ctx, ".planebegin", |i, ctx| {
        let m = i.pop_numbers()?;
        let v = i.pop_value()?;
        let p = parse_plane(ctx, &v, "onplane")?;
        let Ok(m) = <[f64; 6]>::try_from(m.as_slice()) else {
            return Err(PsError::Rangecheck);
        };
        let mut c = ctx.borrow_mut();
        if c.planes.len() >= MAX_SCOPES {
            drop(c);
            return fail(
                ctx,
                PsError::Limitcheck,
                "onplane: too many planes open at once",
            );
        }
        c.planes.push((p, m));
        Ok(())
    });
    reg(interp, ctx, ".planeend", |_i, ctx| {
        ctx.borrow_mut().planes.pop();
        Ok(())
    });
    reg(interp, ctx, ".planedepth", |i, ctx| {
        i.push_int(ctx.borrow().planes.len() as i64);
        Ok(())
    });
    reg(interp, ctx, ".planectm", |i, ctx| {
        let m = ctx.borrow().planes.last().map(|p| p.1);
        i.push_numbers(&m.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        Ok(())
    });
    // The innermost plane, with the path in its coordinates (the prelude has
    // set its matrix): replace the path by its projection, every subpath
    // closed as fill sees it, and leave the opacity the fade gives it.
    reg(interp, ctx, ".planeproject", |i, ctx| {
        let Some((p, m)) = ctx.borrow().planes.last().copied() else {
            i.push_real(1.0);
            return Ok(());
        };
        let path = i.current_path()?;
        let out = plane::project_path(&p, &path, 1.0 / matrix_scale(&m), true);
        i.set_current_path(&out.path)?;
        i.push_real(out.opacity(&p));
        Ok(())
    });
    reg(interp, ctx, ".projectpath", |i, ctx| {
        let m = i.pop_numbers()?;
        let v = i.pop_value()?;
        let p = parse_plane(ctx, &v, "projectpath")?;
        let Ok(m) = <[f64; 6]>::try_from(m.as_slice()) else {
            return Err(PsError::Rangecheck);
        };
        let path = i.current_path()?;
        let out = plane::project_path(&p, &path, 1.0 / matrix_scale(&m), false);
        i.set_current_path(&out.path)
    });
    reg(interp, ctx, "planepoint", |i, ctx| {
        let v = i.pop_value()?;
        let y = i.pop_f64()?;
        let x = i.pop_f64()?;
        let p = parse_plane(ctx, &v, "planepoint")?;
        let Some((sx, sy)) = p.project(x, y) else {
            return fail(
                ctx,
                PsError::UndefinedResult,
                "planepoint: the point is behind the eye (or too close to it) and has no place on the screen",
            );
        };
        i.push_real(sx);
        i.push_real(sy);
        i.push_real(p.opacity(p.place(x, y)[2]));
        Ok(())
    });

    reg(interp, ctx, "polypath", |i, ctx| {
        let pts = i.pop_numbers()?;
        if pts.len() < 4 || pts.len() % 2 != 0 {
            return fail(
                ctx,
                PsError::Rangecheck,
                "polypath takes [x0 y0 x1 y1 ...] with at least two points",
            );
        }
        let path: Vec<PathSegment> = pts
            .chunks(2)
            .enumerate()
            .map(|(k, p)| {
                if k == 0 {
                    PathSegment::MoveTo(p[0], p[1])
                } else {
                    PathSegment::LineTo(p[0], p[1])
                }
            })
            .collect();
        i.set_current_path(&path)
    });

    // --- layers -----------------------------------------------------------------
    reg(interp, ctx, "beginlayer", |i, ctx| {
        begin_layer(
            i,
            ctx,
            "`beginlayer`",
            "`beginlayer << /Alpha 0.5 >> begingroup ... endgroup 1 endlayer`",
        )
    });
    // The native halves of faded / blended / blurred / glowing: take the
    // operands now, so the body runs with the caller's stack on top. Each
    // leaves a boolean: true when the body is to run as a transparency
    // group (faded and blended inside one), with the group's dictionary
    // under it.
    reg(interp, ctx, ".fadebegin", |i, ctx| {
        let opacity = i.pop_f64()?;
        let end = LayerEnd { opacity, ..PLAIN };
        if groups_open(i) > 0 {
            return begin_as_group(i, ctx, &end);
        }
        begin_pending(i, ctx, end, "`faded`", "")?;
        i.push_bool(false);
        Ok(())
    });
    reg(interp, ctx, ".blendbegin", |i, ctx| {
        let name = i.pop_name()?;
        let opacity = i.pop_f64()?;
        let blend = blend_named(ctx, &name)?;
        let end = LayerEnd {
            opacity,
            blend,
            who: "`blended`",
            ..PLAIN
        };
        if groups_open(i) > 0 {
            return begin_as_group(i, ctx, &end);
        }
        begin_pending(i, ctx, end, "`blended`", "")?;
        i.push_bool(false);
        Ok(())
    });
    reg(interp, ctx, ".blurbegin", |i, ctx| {
        let blur = i.pop_f64()? * ctx.borrow().unit_scale();
        let clip = take_clip(ctx);
        begin_pending(
            i,
            ctx,
            LayerEnd {
                blur,
                clip,
                who: "`blurred`",
                ..PLAIN
            },
            "`blurred`",
            "`4 { << /Alpha 0.5 >> begingroup ... endgroup } blurred`",
        )?;
        i.push_bool(false);
        Ok(())
    });
    reg(interp, ctx, ".glowbegin", |i, ctx| {
        let (strength, radius) = (i.pop_f64()?, i.pop_f64()?);
        let radius = radius * ctx.borrow().unit_scale();
        let clip = take_clip(ctx);
        begin_pending(
            i,
            ctx,
            LayerEnd {
                glow: (radius, strength),
                clip,
                who: "`glowing`",
                ..PLAIN
            },
            "`glowing`",
            "`8 1 { << /Alpha 0.5 >> begingroup ... endgroup } glowing`",
        )?;
        i.push_bool(false);
        Ok(())
    });
    reg(interp, ctx, ".maskbegin", mask_begin);
    reg(interp, ctx, ".maskend", mask_end);
    reg(interp, ctx, ".layerend", |i, ctx| {
        let Some(end) = ctx.borrow_mut().pending.pop() else {
            return fail(
                ctx,
                PsError::Rangecheck,
                "a layer combinator ended without having begun",
            );
        };
        let who = end.who;
        refuse_unclosed_inside(i, ctx, who)?;
        let px = ctx.borrow().px_scale;
        let (cw, ch) = i.canvas_size();
        let rect = ctx.borrow().effect_rect(cw as usize, ch as usize);
        let spread = end.blur > 0.0 || end.glow.1 > 0.0;
        // Every step below works on `area`, a rectangle outside which the
        // layer is transparent: first the box of what was painted on it,
        // then that grown by the spread, cut to the component's box and the
        // clip. The page itself stays canvas-sized.
        let mut area = None;
        if spread {
            with_canvas_pixels(i, ctx, |p, w, h, scratch| {
                let Some(mut a) = raster::ink_area(p, w, h) else {
                    area = Some([0, 0, 0, 0]);
                    return;
                };
                if end.blur > 0.0 {
                    a = raster::blur_within(p, w, h, end.blur * px, scratch, a);
                    a = clear_outside(p, w, a, rect);
                }
                if end.glow.1 > 0.0 && a[2] > a[0] {
                    let (sigma, k) = (end.glow.0 * px, end.glow.1.clamp(0.0, 2.0));
                    a = raster::glow_within(p, w, h, sigma, k, scratch, a);
                    a = clear_outside(p, w, a, rect);
                }
                if let Some(clip) = &end.clip {
                    apply_clip(p, w, clip, None, a);
                    a = raster::intersect(a, clip.support);
                }
                area = Some(a);
            })?;
        }
        if let Some(clip) = end.clip {
            ctx.borrow_mut().recycle_mask(clip);
        }
        end_layer(i, ctx, end.opacity, end.blend, who, area)
    });
    reg(interp, ctx, "endlayer", |i, ctx| {
        let opacity = i.pop_f64()?;
        end_layer(
            i,
            ctx,
            opacity,
            Blend::Normal,
            "`beginlayer` ... `endlayer`",
            None,
        )
    });
    reg(interp, ctx, "endlayerblend", |i, ctx| {
        let name = i.pop_name()?;
        let opacity = i.pop_f64()?;
        let blend = blend_named(ctx, &name)?;
        end_layer(
            i,
            ctx,
            opacity,
            blend,
            "`beginlayer` ... `endlayerblend`",
            None,
        )
    });
    // `.groupfaded` (the prelude) runs a `faded` or `blended` body as a
    // transparency group. `.groupopened` notes the group it opened and the
    // graphics-state depth the body starts at, and leaves the record's
    // index for `.groupbodydone`, which the prelude carries on the
    // execution stack, out of the body's reach. `.groupbodydone` drops any
    // records above its own (fades a caught error abandoned), checks that
    // the body left its group the innermost one, neither closing it (an
    // `endgroup` in the body) nor leaving one of its own open, and leaves
    // twice the number of gsave levels the body left open, for the prelude
    // to carry across `endgroup`.
    reg(interp, ctx, ".groupopened", |i, ctx| {
        let now = (groups_open(i), innermost_group(i));
        let depth = crate::groups::gsave_depth(i);
        let index = {
            let mut c = ctx.borrow_mut();
            match c.fades.last_mut() {
                Some(f) if f.opened.is_none() => {
                    f.opened = Some(now);
                    f.depth = depth;
                }
                // `.groupfaded` called on its own (the tests do): a fade.
                _ => c.fades.push(FadeGroup {
                    who: "`faded`",
                    opened: Some(now),
                    depth,
                    done: false,
                }),
            }
            c.fades.len() - 1
        };
        i.push_int(index as i64);
        Ok(())
    });
    reg(interp, ctx, ".groupbodydone", |i, ctx| {
        let index = i.pop_f64()? as usize;
        let f = {
            let mut c = ctx.borrow_mut();
            c.fades.truncate(index + 1);
            c.fades.get(index).cloned()
        };
        let Some(f) = f else {
            return fail(
                ctx,
                PsError::Rangecheck,
                ".groupbodydone outside .groupfaded",
            );
        };
        let (count, id) = f.opened.unwrap_or((0, None));
        let (now, now_id) = (groups_open(i), innermost_group(i));
        if now > count {
            return unclosed_inside(ctx, f.who);
        }
        if now < count || now_id != id {
            return group_fail(
                ctx,
                format!(
                    "the body of {} closed a transparency group it did not open",
                    f.who
                ),
                "an endgroup belongs in the same procedure as its begingroup: inside a group, `faded` runs its body as a group of its own, and an endgroup in the body closes that one instead",
            );
        }
        let depth = crate::groups::gsave_depth(i);
        if depth < f.depth {
            // The body ran `grestore` past the graphics state it began
            // with (it popped the guard level the prelude pushed). A body
            // that pops it and pushes a level again is not detected: the
            // depth is the same.
            return group_fail(
                ctx,
                format!(
                    "the body of {} ran grestore past the graphics state it began with",
                    f.who
                ),
                "inside a transparency group, `faded` and `blended` run as a group of their own, and the start of a group is a floor `grestore` cannot pass. Pair every grestore in the body with a gsave in the body.",
            );
        }
        if let Some(f) = ctx.borrow_mut().fades.get_mut(index) {
            f.done = true;
        }
        let left = (depth - f.depth) as i64;
        i.push_int(left);
        i.push_int(left);
        Ok(())
    });
    // After the body's procedure: its end must have been recorded. It is
    // not when the body ran `restore` on a save made outside it, which
    // closes the fade's group and erases the procedure that carried the
    // record's index (it was made after that save).
    reg(interp, ctx, ".groupcheck", |_, ctx| {
        let (done, who) = {
            let c = ctx.borrow();
            c.fades
                .last()
                .map_or((false, "`faded`"), |f| (f.done, f.who))
        };
        if done {
            return Ok(());
        }
        group_fail(
            ctx,
            format!("the body of {who} ran restore on a save made outside it"),
            "inside a transparency group, `faded` and `blended` run as a group of their own, and a restore of an earlier save closes that group. Pair a restore in the body with a save in the body, or close the group before the fade.",
        )
    });
    // The end of a frame's scene (or overlay), inside its run: a group
    // still open there is a misplaced `endgroup`. (PSCat would close it at
    // the end of the run, with its marks; the check must come before.)
    reg(interp, ctx, ".framedone", |i, ctx| {
        let open = groups_open(i);
        if open == 0 {
            return Ok(());
        }
        ctx.borrow_mut().failure = Some((
            "unclosedgroup",
            format!("{open} transparency group(s) opened with begingroup were never closed"),
        ));
        fail(
            ctx,
            PsError::Rangecheck,
            "every begingroup needs an endgroup in the same frame, in the same procedure",
        )
    });
    reg(interp, ctx, ".groupfadedone", |_, ctx| {
        ctx.borrow_mut().fades.pop();
        Ok(())
    });
    // - .radiusunit d    the device length of the unit blur and glow radii
    //                     are in: the output scale times the component's.
    reg(interp, ctx, ".radiusunit", |i, ctx| {
        let c = ctx.borrow();
        let d = c.px_scale * c.unit_scale();
        drop(c);
        i.push_real(if d.is_finite() && d > 0.0 { d } else { 1.0 });
        Ok(())
    });
    // The native halves of blurlayer and glowlayer, after `.clipmask`.
    reg(interp, ctx, ".blurlayer", |i, ctx| {
        refuse_in_group(
            i,
            ctx,
            "`blurlayer`",
            "`<< >> begingroup ... endgroup 4 blurlayer`",
        )?;
        let radius = i.pop_f64()?;
        spread_layer(i, ctx, radius, None)
    });
    reg(interp, ctx, ".glowlayer", |i, ctx| {
        refuse_in_group(
            i,
            ctx,
            "`glowlayer`",
            "`<< >> begingroup ... endgroup 8 1 glowlayer`",
        )?;
        let (strength, radius) = (i.pop_f64()?, i.pop_f64()?);
        spread_layer(i, ctx, radius, Some(strength))
    });
    // The native halves of vignette and filmgrain, after `.clipmask`: they
    // work within the component's box and hand back what the clip in force
    // (a rotated box's own outline) leaves outside it.
    reg(interp, ctx, ".vignette", |i, ctx| {
        refuse_in_group(
            i,
            ctx,
            "`vignette`",
            "`<< >> begingroup ... endgroup 0.5 vignette`",
        )?;
        let amount = i.pop_f64()?.clamp(0.0, 1.0);
        let clip = take_clip(ctx);
        let (cw, ch) = i.canvas_size();
        let r = ctx.borrow().effect_rect(cw as usize, ch as usize);
        with_canvas_pixels(i, ctx, |px, w, h, _| {
            let orig = clip.as_ref().map(|_| px.to_vec());
            // Centred on the component's box when inside one.
            let (hw, hh) = ((r[2] - r[0]) as f64 / 2.0, (r[3] - r[1]) as f64 / 2.0);
            let (cx, cy) = (r[0] as f64 + hw, r[1] as f64 + hh);
            let rmax2 = (hw * hw + hh * hh).max(1.0);
            for y in r[1]..r[3] {
                for x in r[0]..r[2] {
                    let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                    let r2 = (dx * dx + dy * dy) / rmax2;
                    // Untouched in the middle, darkest in the corners.
                    let k = 1.0 - amount * r2 * r2.sqrt();
                    let p = &mut px[(y * w + x) * 4..(y * w + x) * 4 + 3];
                    for c in p {
                        *c = (f64::from(*c) * k).round() as u8;
                    }
                }
            }
            if let (Some(c), Some(o)) = (&clip, &orig) {
                apply_clip(px, w, c, Some(o), [0, 0, w, h]);
            }
        })?;
        if let Some(c) = clip {
            ctx.borrow_mut().recycle_mask(c);
        }
        Ok(())
    });
    reg(interp, ctx, ".filmgrain", |i, ctx| {
        refuse_in_group(
            i,
            ctx,
            "`filmgrain`",
            "`<< >> begingroup ... endgroup 0.2 filmgrain`",
        )?;
        let amount = i.pop_f64()?.clamp(0.0, 1.0);
        let clip = take_clip(ctx);
        let (seed, frame) = {
            let c = ctx.borrow();
            (c.seed(), c.frame())
        };
        let (cw, ch) = i.canvas_size();
        let r = ctx.borrow().effect_rect(cw as usize, ch as usize);
        with_canvas_pixels(i, ctx, |px, w, h, _| {
            let orig = clip.as_ref().map(|_| px.to_vec());
            // One cheap xorshift stream per frame: grain that moves.
            let mut s =
                crate::ctx::mix64(seed as u64 ^ (frame as u64).wrapping_mul(0x9E37_79B9)) | 1;
            let amp = amount * 64.0;
            let inside = |k: usize| {
                let (x, y) = (k % w, k / w);
                x >= r[0] && x < r[2] && y >= r[1] && y < r[3]
            };
            for (k, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                if !inside(k) {
                    continue;
                }
                s ^= s << 13;
                s ^= s >> 7;
                s ^= s << 17;
                let n = ((s >> 40) as f64 / (1u64 << 24) as f64 - 0.5) * amp;
                let a = p[3];
                for c in &mut p[..3] {
                    *c = ((f64::from(*c) + n).clamp(0.0, 255.0) as u8).min(a);
                }
            }
            if let (Some(c), Some(o)) = (&clip, &orig) {
                apply_clip(px, w, c, Some(o), [0, 0, w, h]);
            }
        })?;
        if let Some(c) = clip {
            ctx.borrow_mut().recycle_mask(c);
        }
        Ok(())
    });

    // --- inputs -------------------------------------------------------------------
    // (message) raise -    stop with the program's own message
    reg(interp, ctx, "raise", |i, ctx| {
        let text = String::from_utf8_lossy(&i.pop_string()?).into_owned();
        ctx.borrow_mut().raised = Some(text);
        Err(PsError::Rangecheck)
    });
    reg(interp, ctx, "param", |i, ctx| {
        let default = i.pop_value()?;
        let name = i.pop_name()?;
        let mut c = ctx.borrow_mut();
        // Inside a component, its own parameters and nothing of the host's.
        if let Some(comp) = c.comps.last() {
            let given = comp.params.iter().find(|(k, _)| *k == name);
            let read = given.is_some();
            let v = given.map_or(default, |(_, v)| v.clone());
            crate::options::note_param(&mut c, &name, read);
            drop(c);
            i.push_value(&v)?;
            return Ok(());
        }
        let shown = match &default {
            Value::String(s) => format!("({})", String::from_utf8_lossy(s)),
            Value::Name(n) => format!("/{n}"),
            Value::Array(_) => v_numbers(&default),
            Value::Null => "null".to_string(),
            Value::Bool(b) => b.to_string(),
            v => v
                .as_f64()
                .map_or_else(|| "?".to_string(), |x| x.to_string()),
        };
        c.params_seen.entry(name.clone()).or_insert(shown);
        let v = c.params.get(&name).cloned().unwrap_or(default);
        drop(c);
        i.push_value(&v)?;
        Ok(())
    });
    // --- components (native halves; see prelude.ps) ----------------------
    // t dur seed params unit rect .comppush -    open a component's clock:
    //                                  its movie time t of dur, its seed,
    //                                  the values its `param` lookups get
    //                                  (a dictionary, or null for none),
    //                                  the device length of its unit, and
    //                                  its box in device pixels [x0 y0 x1
    //                                  y1] (or null).
    reg(interp, ctx, ".comppush", |i, ctx| {
        let rect = match i.pop_value()? {
            Value::Null => None,
            v => v.as_numbers().filter(|n| n.len() == 4).map(|n| {
                let px = |x: f64| x.max(0.0).round() as usize;
                [px(n[0]), px(n[1]), px(n[2]), px(n[3])]
            }),
        };
        let unit = i.pop_f64()?;
        let params = match i.pop_value()? {
            Value::Dict(entries) => entries,
            Value::Null => Vec::new(),
            _ => {
                return fail(
                    ctx,
                    PsError::Typecheck,
                    "a component's /Params must be a dictionary: << /Height 0.8 >>",
                );
            }
        };
        let seed = i.pop_int()?;
        let dur = i.pop_f64()?;
        let t = i.pop_f64()?;
        let mut c = ctx.borrow_mut();
        if c.comps.len() >= crate::ctx::MAX_COMPS {
            c.hint = Some(format!(
                "components are nested more than {} deep: is a component placing itself?",
                crate::ctx::MAX_COMPS
            ));
            return Err(PsError::Limitcheck);
        }
        let scale = if c.px_scale > 0.0 && unit.is_finite() && unit > 0.0 {
            unit / c.px_scale
        } else {
            1.0
        };
        c.comps.push(crate::ctx::Comp {
            t,
            dur,
            seed,
            params,
            asked: Default::default(),
            scale,
            rect,
        });
        drop(c);
        push_scope(ctx, TimeScope::window(t, dur))
    });
    // at speed dur before after .placephase t phase
    //                          `place`'s rule: the instance's time on the
    //                          innermost clock (held at 0 before its start
    //                          under /Before /hold) and /hide, /live,
    //                          /loop (past its end, to wrap) or /hold (past
    //                          its end, held); /After /run stays /live past
    //                          its end. Kept as a read (see
    //                          `Ctx::place_phase`).
    reg(interp, ctx, ".placephase", |i, ctx| {
        use crate::reads::{PlaceEnd, PlacePhase, Placing};
        // A string with the same text counts, as `eq` has it: /After (hold).
        let is = |v: &Value, n: &str| match v {
            Value::Name(x) => x == n,
            Value::String(x) => x == n.as_bytes(),
            _ => false,
        };
        let after = i.pop_value()?;
        let before = i.pop_value()?;
        let dur = i.pop_f64()?;
        let speed = i.pop_f64()?;
        let at = i.pop_f64()?;
        ctx.borrow().note_times(&[at]);
        crate::options::one_of(ctx, "place", "Before", &before, &["hide", "hold"])?;
        crate::options::one_of(
            ctx,
            "place",
            "After",
            &after,
            &["hide", "hold", "loop", "run"],
        )?;
        let placing = Placing {
            at,
            speed,
            dur,
            hold_before: is(&before, "hold"),
            after: if is(&after, "loop") {
                PlaceEnd::Loop
            } else if is(&after, "hold") {
                PlaceEnd::Hold
            } else if is(&after, "run") {
                PlaceEnd::Run
            } else {
                PlaceEnd::Hide
            },
        };
        let (t, phase) = ctx.borrow().place_phase(placing);
        i.push_real(t);
        i.push_name(match phase {
            PlacePhase::Hidden => "hide",
            PlacePhase::Live => "live",
            PlacePhase::Looped => "loop",
            PlacePhase::Held => "hold",
        });
        Ok(())
    });
    // dur seed .compset -     the component's declaration has been read:
    //                         set its length and seed.
    reg(interp, ctx, ".compset", |i, ctx| {
        let seed = i.pop_int()?;
        let dur = i.pop_f64()?;
        let mut c = ctx.borrow_mut();
        let Some(comp) = c.comps.last_mut() else {
            return Err(PsError::Rangecheck);
        };
        comp.dur = dur;
        comp.seed = seed;
        let t = comp.t;
        c.replace_scope(TimeScope::window(t, dur));
        Ok(())
    });
    reg(interp, ctx, ".comppop", |_, ctx| {
        let mut c = ctx.borrow_mut();
        if c.comps.pop().is_some() {
            c.pop_scope();
        }
        Ok(())
    });
    // (why) .comperror -     fail with a rangecheck that explains why.
    reg(interp, ctx, ".comperror", |i, ctx| {
        let why = i.pop_string()?;
        fail(ctx, PsError::Rangecheck, String::from_utf8_lossy(&why))
    });
    // who sp .compstack bool   whether a component's setup left the stack
    //                          as it found it, sp operands deep. If not,
    //                          `.compfail` (no operands, so the error's
    //                          stack shows only what the setup left) fails
    //                          naming the component.
    reg(interp, ctx, ".compstack", |i, ctx| {
        let sp = i.pop_int()?;
        let who = crate::engine::short_repr(&i.pop_value()?);
        let n = i.operand_count() as i64;
        let s = |k: i64| if k == 1 { "" } else { "s" };
        ctx.borrow_mut().comp_stack = match n.cmp(&sp) {
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some((
                format!(
                    "the setup of component {who} left {} operand{} on the stack",
                    n - sp,
                    s(n - sp)
                ),
                "A component's setup must leave the stack as it found it. Something pushed a value nothing used: look for the values shown above.",
            )),
            std::cmp::Ordering::Less => Some((
                format!(
                    "the setup of component {who} took {} operand{} it did not push",
                    sp - n,
                    s(sp - n)
                ),
                "A component's setup must leave the stack as it found it. An operator found too few operands and took the caller's: count what each line pushes and takes.",
            )),
        };
        let ok = ctx.borrow().comp_stack.is_none();
        i.push_bool(ok);
        Ok(())
    });
    reg(interp, ctx, ".compfail", |_, ctx| {
        let (message, hint) = ctx.borrow_mut().comp_stack.take().unwrap_or_default();
        ctx.borrow_mut().failure = Some(("stackleft", message));
        fail(ctx, PsError::Rangecheck, hint)
    });
    // The second pass after a `stackleft` (engine.rs `Movie::culprit`)
    // wraps each of the movie's own procedures in
    // `/name .procin proc exec /name .procout .pknotes`, so these see the
    // operand height at every call and return of one.
    // /name .procin -          a call starts
    reg(interp, ctx, ".procin", |i, ctx| {
        let name = i.pop_name()?;
        let height = i.operand_count();
        ctx.borrow_mut().procs.call(name, height);
        Ok(())
    });
    // /name .procout n         it returns; n of the values it returned
    //                          (top first) are for `.procnote`
    reg(interp, ctx, ".procout", |i, ctx| {
        let name = i.pop_name()?;
        let height = i.operand_count();
        let n = ctx.borrow_mut().procs.ret(&name, height);
        i.push_int(n as i64);
        Ok(())
    });
    // v .procnote -            the next of those values, a composite one
    //                          already turned into its type name
    reg(interp, ctx, ".procnote", |i, ctx| {
        let v = i.pop_value()?;
        ctx.borrow_mut().procs.note(crate::ctx::fingerprint(&v));
        Ok(())
    });
    // /name .pkdotname bool    is it one of the engine's own (`.`) names
    reg(interp, ctx, ".pkdotname", |i, _| {
        let dot = match i.pop_value()? {
            Value::Name(n) => n.starts_with('.'),
            _ => true,
        };
        i.push_bool(dot);
        Ok(())
    });
    reg(interp, ctx, ".compdepth", |i, ctx| {
        let n = ctx.borrow().comps.len();
        i.push_int(n as i64);
        Ok(())
    });
    // (path) .comppath (path)  a relative path read from the movie's own
    //                          directory, when the host said what it is,
    //                          with `.` and `dir/..` folded out (`fold_dots`).
    reg(interp, ctx, ".comppath", |i, ctx| {
        let path = match i.pop_value()? {
            Value::String(s) => String::from_utf8_lossy(&s).into_owned(),
            Value::Name(n) => n,
            _ => {
                return fail(
                    ctx,
                    PsError::Typecheck,
                    "a component's file is named by a string: /fire (fire.ps) component",
                );
            }
        };
        let p = std::path::Path::new(&path);
        let full = match &ctx.borrow().base_dir {
            Some(dir) if p.is_relative() => dir.join(p),
            _ => p.to_path_buf(),
        };
        let full = fold_dots(&full);
        i.push_string(full.to_string_lossy().as_bytes());
        Ok(())
    });
    // (path) .optfile (path)   the file is about to be run: `check` looks
    //                          there too for the option keys a movie reads
    reg(interp, ctx, ".optfile", |i, ctx| {
        note_file(i, &mut ctx.borrow_mut());
        Ok(())
    });

    // v .readtextfail -     `readtext` was handed v, not a file name: fail
    //                       naming `readtext` and what it wanted, with v
    //                       left on the stack for the report.
    reg(interp, ctx, ".readtextfail", |i, ctx| {
        let v = i.pop_value()?;
        let got = match &v {
            Value::Int(_) => "an integer",
            Value::Real(_) => "a real number",
            Value::Name(_) => "a name",
            Value::Array(_) => "an array",
            Value::Dict(_) => "a dictionary",
            Value::Bool(_) => "a boolean",
            Value::Null => "null",
            _ => "another kind of object",
        };
        i.push_value(&v)?;
        ctx.borrow_mut().failure = Some(("typecheck", "typecheck in `readtext`".to_string()));
        fail(
            ctx,
            PsError::Typecheck,
            format!("`readtext` takes a file name as a string, not {got}: (film.ps) readtext"),
        )
    });

    reg(interp, ctx, "signal", |i, ctx| {
        let name = i.pop_name()?;
        let v = ctx.borrow().ask(Probe::Signal(name));
        push_answer(i, v)
    });
    // /name step signalfloor -> v     the signal now, rounded down to a
    // multiple of step: a read that changes only when that does (#181).
    reg(interp, ctx, "signalfloor", |i, ctx| {
        let step = i.pop_f64()?;
        let name = i.pop_name()?;
        if !(step.is_finite() && step > 0.0) {
            return fail(
                ctx,
                PsError::Rangecheck,
                "signalfloor wants a positive step: /clock 1 signalfloor",
            );
        }
        let v = ctx.borrow().ask(Probe::Floor(name, step));
        push_answer(i, v)
    });
    // /name step lo hi signalclamp -> v     the signal now, its part past
    // the last multiple of step held between lo and hi: exact inside that
    // window of each step, still outside it (#420).
    reg(interp, ctx, "signalclamp", |i, ctx| {
        let hi = i.pop_f64()?;
        let lo = i.pop_f64()?;
        let step = i.pop_f64()?;
        let name = i.pop_name()?;
        if !(step.is_finite() && step > 0.0 && lo >= 0.0 && lo <= hi && hi <= step) {
            return fail(
                ctx,
                PsError::Rangecheck,
                "signalclamp wants a positive step and 0 <= lo <= hi <= step: /clock 1 0 0.12 signalclamp",
            );
        }
        let v = ctx.borrow().ask(Probe::Clamp(name, step, lo, hi));
        push_answer(i, v)
    });
    // /name dt signalago -> v     the signal dt seconds before now.
    reg(interp, ctx, "signalago", |i, ctx| {
        let dt = i.pop_f64()?;
        let name = i.pop_name()?;
        let v = ctx.borrow().ask(Probe::Ago(name, dt));
        push_answer(i, v)
    });
    // /name t signalat -> v     the signal at movie time t: one fixed time,
    // what `/name t t 2 signalbetween 0 get` reads.
    reg(interp, ctx, "signalat", |i, ctx| {
        let t = i.pop_f64()?;
        let name = i.pop_name()?;
        let v = ctx.borrow().ask(Probe::At(name, t));
        push_answer(i, v)
    });
    // /name span n signalseries -> [v ...]   n readings over the last span
    // seconds, oldest first, the last one now.
    reg(interp, ctx, "signalseries", |i, ctx| {
        let n = i.pop_int()?;
        let span = i.pop_f64()?;
        let name = i.pop_name()?;
        if !(2..=100_000).contains(&n) {
            return fail(
                ctx,
                PsError::Rangecheck,
                "signalseries wants 2 to 100000 readings: /cpu 3600 240 signalseries",
            );
        }
        let v = ctx.borrow().ask(Probe::Series(name, span, n as usize));
        push_answer(i, v)
    });
    // /name t0 t1 n signalbetween -> [v ...]   n readings from signal time
    // t0 to t1: a fixed grid, for a window that does not slide. One reading
    // is the one at t1.
    reg(interp, ctx, "signalbetween", |i, ctx| {
        let n = i.pop_int()?;
        let t1 = i.pop_f64()?;
        let t0 = i.pop_f64()?;
        let name = i.pop_name()?;
        if !(1..=100_000).contains(&n) {
            return fail(
                ctx,
                PsError::Rangecheck,
                "signalbetween wants 1 to 100000 readings: /cpu 0 60 240 signalbetween",
            );
        }
        let v = ctx.borrow().ask(Probe::Between(name, t0, t1, n as usize));
        push_answer(i, v)
    });
    // /prefix n signalbank -> [v ...]   prefix.0 to prefix.(n-1) now: a
    // bank of signals a host sets in one call (the audio bands).
    reg(interp, ctx, "signalbank", |i, ctx| {
        let n = i.pop_int()?;
        let prefix = i.pop_name()?;
        if !(1..=MAX_BANK).contains(&n) {
            return fail(
                ctx,
                PsError::Rangecheck,
                "signalbank wants 1 to 1024 signals: /audio.band 16 signalbank",
            );
        }
        let v = ctx.borrow().ask(Probe::Bank(prefix, n as usize));
        push_answer(i, v)
    });
    // The movie time signals are read at: the movie's own, inside a component too.
    reg(interp, ctx, "signaltime", |i, ctx| {
        i.push_real(ctx.borrow().global_time());
        Ok(())
    });
    // /name default textsignal -> string   the host's text signal name, a
    // new string each time; default (a string) when the host set none.
    reg(interp, ctx, "textsignal", |i, ctx| {
        let hint = "textsignal wants a name and a default string: /now.playing () textsignal";
        let default = match i.pop_string() {
            Err(PsError::Typecheck) => return fail(ctx, PsError::Typecheck, hint),
            r => r?,
        };
        let name = match i.pop_name() {
            Err(PsError::Typecheck) => return fail(ctx, PsError::Typecheck, hint),
            r => r?,
        };
        match ctx.borrow().ask(Probe::Text(name)) {
            Answer::Text(Some(t)) => i.push_string(t.as_bytes()),
            _ => i.push_string(&default),
        }
        Ok(())
    });
    reg(interp, ctx, "hassignal", |i, ctx| {
        let name = i.pop_name()?;
        let v = ctx.borrow().ask(Probe::Has(name));
        push_answer(i, v)
    });
    reg(interp, ctx, "sinceevent", |i, ctx| {
        let name = i.pop_name()?;
        // "Long ago" (1e6) when there has been none: see `Probe::ask`.
        let v = ctx.borrow().ask(Probe::Since(name));
        push_answer(i, v)
    });
    // d steadyfor -> -   the picture holds for d more seconds (sleep).
    reg(interp, ctx, "steadyfor", |i, ctx| {
        let d = i.pop_f64()?;
        ctx.borrow().promise_steady(d);
        Ok(())
    });
    // - stepsettled -   in step: later ticks change nothing shown (sleep).
    reg(interp, ctx, "stepsettled", |_, ctx| {
        let mut c = ctx.borrow_mut();
        if c.running == Running::Step {
            c.step_settled = true;
            c.silent.note_host();
        }
        Ok(())
    });
    reg(interp, ctx, "eventcount", |i, ctx| {
        let name = i.pop_name()?;
        let v = ctx.borrow().ask(Probe::Count(name));
        push_answer(i, v)
    });
    // /name k eventtime -> t   when event k (from 0) of the track is, on the
    // movie's clock: one to come too. A million when there is none.
    reg(interp, ctx, "eventtime", |i, ctx| {
        let k = i.pop_f64()?;
        let name = i.pop_name()?;
        if k.fract() != 0.0 {
            return fail(
                ctx,
                PsError::Rangecheck,
                "eventtime wants an event's number, whole, from 0: /audio.beat 16 eventtime",
            );
        }
        let probe = Probe::EventTime(name, k as i64);
        let c = ctx.borrow();
        c.silent.note(&probe, &c.signals, false);
        push_answer(i, c.ask(probe))
    });
    // - .optnotes? bool        whether anyone asks what options were given
    reg(interp, ctx, ".optnotes?", |i, ctx| {
        let on = ctx.borrow().note_options;
        i.push_value(&Value::Bool(on))
    });
    // /word /Key v [names] .optval -     a value that is one of a few names
    reg(interp, ctx, ".optval", |i, ctx| {
        let names = i.pop_value()?;
        let (v, key, word) = (i.pop_value()?, i.pop_value()?, i.pop_value()?);
        if let (Value::Name(word), Value::Name(key), Value::Array(names)) = (word, key, names) {
            ctx.borrow_mut()
                .options_given
                .value(&word, &key, &v, &names);
        }
        Ok(())
    });
    // (text) asked fits used .shrank -     the size a line of a `textflow`
    //              asked for, the one its box is wide enough for, the one it got
    reg(interp, ctx, ".shrank", |i, ctx| {
        let (used, fits, asked) = (i.pop_f64()?, i.pop_f64()?, i.pop_f64()?);
        let text = crate::engine::short_repr(&i.pop_value()?);
        ctx.borrow_mut().shrunk.line(text, asked, fits, used);
        Ok(())
    });
    // /word [keys] .optkeys -  the keys of the options a library word got
    reg(interp, ctx, ".optkeys", |i, ctx| {
        let keys = i.pop_value()?;
        let word = i.pop_value()?;
        if let (Value::Name(word), Value::Array(keys)) = (word, keys) {
            let names = keys.iter().filter_map(|k| match k {
                Value::Name(n) => Some(n.to_string()),
                _ => None,
            });
            ctx.borrow_mut().options_given.note(&word, names);
        }
        Ok(())
    });
    // bpm who .temponote -   the tempo in force in the component who, or in
    //                        the movie (null), when setup ends: kept for
    //                        `check` if it is none
    reg(interp, ctx, ".temponote", |i, ctx| {
        let who = match i.pop_value()? {
            Value::Null => String::new(),
            v => crate::engine::short_repr(&v),
        };
        let v = i.pop_value()?;
        ctx.borrow_mut().tempos.note(who, &v);
        Ok(())
    });
    // bpm .tempook bpm       the tempo about to be used, if it is a number
    reg(interp, ctx, ".tempook", |i, ctx| {
        let v = i.pop_value()?;
        i.push_value(&v)?;
        if v.as_f64().is_some() {
            return Ok(());
        }
        crate::options::fail_as(ctx, "tempo", PsError::Typecheck, crate::pace::no_tempo(&v))
    });
    // /name bpm .trackcount -> n    countnow, kick and one counts on an event
    // track (/name tempo); bpm is the tempo where the track does not say.
    for (word, read) in [
        (".trackcount", BeatOf::Count),
        (".trackkick", BeatOf::Kick),
        (".trackbeat", BeatOf::Length),
    ] {
        reg(interp, ctx, word, move |i, ctx| {
            // The tempo no one set is the prelude's own integer 120; `tempo`
            // keeps a number given as a real.
            let bpm = i.pop_value()?;
            let own = !matches!(bpm, Value::Int(_));
            i.push_value(&bpm)?;
            let bpm = i.pop_f64()?;
            let name = i.pop_name()?;
            let beat = if bpm.is_finite() && bpm > 0.0 {
                60.0 / bpm
            } else {
                0.5
            };
            let probe = Probe::Tempo(name, beat, read);
            let c = ctx.borrow();
            c.silent.note(&probe, &c.signals, own);
            push_answer(i, c.ask(probe))
        });
    }

    // A movie has no pages: `showpage` inside a scene would otherwise copy
    // the canvas aside and arm an erase.
    reg(interp, ctx, "showpage", |_, _| Ok(()));
    reg(interp, ctx, "copypage", |_, _| Ok(()));
    // Wall-clock time would make a render irreproducible: `realtime` and
    // `usertime` both read the movie's clock instead, in milliseconds as
    // the originals do, through PSCat's host clock (pscat#1566).
    let clock = ctx.clone();
    interp.set_clock_source(ClockSource::host(move |_| {
        (clock.borrow().global_time() * 1000.0) as i64
    }));
}

/// One clip of a reel, placed on the timeline.
pub(crate) struct ReelClip<'a> {
    pub start: f64,
    pub dur: f64,
    pub body: &'a Value,
    /// The transition that leads into this clip and how long it lasts; it
    /// overlaps the end of the previous clip.
    pub lead: Option<(String, f64)>,
}

/// Where the transitions of a reel end, on its clock, for `psanim check`:
/// from there the clip each leads into draws alone. Not one that ends where
/// the next clip starts (that clip never does), nor past the reel's scope,
/// `within` seconds long.
fn reel_ends(plan: &[ReelClip], within: f64) -> Vec<ReelEnd> {
    plan.iter()
        .enumerate()
        .filter_map(|(k, clip)| {
            let length = clip.lead.as_ref()?.1;
            let end = clip.start + length;
            let next = plan.get(k + 1).map_or(clip.start + clip.dur, |c| c.start);
            (end + 1e-9 < within.min(next)).then(|| ReelEnd {
                end,
                length,
                clip: match clip.body {
                    Value::Name(n) => format!("/{n}"),
                    _ => (k + 1).to_string(),
                },
            })
        })
        .collect()
}

/// A path with `.` and `name/..` folded out, by its text alone (the file
/// system is not asked): `gallery/trailer/../neon/neon.ps` is
/// `gallery/neon/neon.ps`. PSCat refuses any path with `..` in it, so this
/// is what lets a film name a sibling directory's file when the read roots
/// include both. It never widens what can be read: the folded path is the
/// one read, the read roots still decide, and a `..` with nothing before
/// it to fold (`../x`, `a/../../x`) is kept, so PSCat still refuses it.
fn fold_dots(p: &std::path::Path) -> std::path::PathBuf {
    use std::path::Component;
    let mut out: Vec<Component> = Vec::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir if matches!(out.last(), Some(Component::Normal(_))) => {
                out.pop();
            }
            _ => out.push(c),
        }
    }
    if out.is_empty() {
        return std::path::PathBuf::from(".");
    }
    out.iter().collect()
}

/// Plan a reel against the interpreter's current definitions: a name is a
/// transition if the prelude's `transitions` dictionary has it (so one a
/// program adds is recognised), else it must be a procedure.
///
/// `strict` is for playing, when everything is defined: every clip named
/// must be a procedure and a transition must really be in the dictionary.
/// Measuring a reel (`reelduration`, usually in the declaration, before the
/// clips are defined) is not strict, and must guess: a name starting `t-` is
/// taken for a transition even if it is not defined yet. Load checks the
/// guess afterwards (`check_measured_reels`).
fn plan_reel<'a>(
    i: &Interp,
    items: &'a [Value],
    strict: bool,
) -> Result<Vec<ReelClip<'a>>, String> {
    let known: Vec<String> = match i.lookup("transitions") {
        Some(Value::Dict(entries)) => entries.into_iter().map(|(k, _)| k).collect(),
        _ => TRANSITIONS.iter().map(|t| t.to_string()).collect(),
    };
    reel_plan(
        items,
        &|n| known.iter().any(|k| k == n) || (!strict && n.starts_with("t-")),
        &|n| !strict || matches!(i.lookup(n), Some(Value::Other(o)) if o.is_procedure()),
    )
}

/// Once the program's top level has run, compare each reel `reelduration`
/// measured with the reel as it now plays. The measurement had to guess
/// which names were transitions; a custom transition with another name than
/// `t-...`, defined after the measurement, was counted as a clip and made
/// the film longer. That is an error, naming the entry, rather than a film
/// that is quietly the wrong length.
pub(crate) fn check_measured_reels(i: &Interp, ctx: &Shared) -> Result<(), String> {
    let measured = std::mem::take(&mut ctx.borrow_mut().measured_reels);
    for (items, reported) in measured {
        // A reel that does not plan now is reported when it plays, with the
        // reason; only a reel that plans differently is the guess's fault.
        let Ok(plan) = plan_reel(i, &items, true) else {
            continue;
        };
        let now = plan.last().map_or(0.0, |c| c.start + c.dur);
        if (now - reported).abs() < 1e-9 {
            continue;
        }
        // The culprits: custom transitions that were not defined (and not
        // named `t-...`) when the reel was measured.
        let mut culprits: Vec<&str> = Vec::new();
        for item in &items {
            if let Some([_, Value::Name(n)]) = item.as_array()
                && !n.starts_with("t-")
                && !TRANSITIONS.contains(&n.as_str())
                && plan
                    .iter()
                    .all(|c| !matches!(c.body, Value::Name(b) if b == n))
                && !culprits.contains(&n.as_str())
            {
                culprits.push(n);
            }
        }
        let fix = |n: &str| {
            format!(
                "define the transition before `reelduration` is called (`transitions /{n} {{ ... }} put`, above the declaration), or name it t-{n}"
            )
        };
        return Err(match culprits.as_slice() {
            [] => format!(
                "reelduration measured a reel as {reported} s, but it plays for {now} s: the definitions it depends on changed after it was measured"
            ),
            [n, rest @ ..] => {
                let more = if rest.is_empty() {
                    String::new()
                } else {
                    format!(" (and {} more)", rest.len())
                };
                format!(
                    "reelduration measured a reel as {reported} s, but it plays for {now} s: /{n}{more} was not yet a transition when the reel was measured, so it was counted as a clip. To fix it, {}",
                    fix(n)
                )
            }
        });
    }
    Ok(())
}

/// Lay a reel's clips out in time: each clip follows the last, pulled
/// earlier by the length of the transition between them.
pub(crate) fn reel_plan<'a>(
    items: &'a [Value],
    is_transition: &dyn Fn(&str) -> bool,
    is_procedure: &dyn Fn(&str) -> bool,
) -> Result<Vec<ReelClip<'a>>, String> {
    let mut plan: Vec<ReelClip> = Vec::new();
    let mut pending: Option<(String, f64)> = None;
    let mut cursor = 0.0;
    for item in items {
        let Some([d, what]) = item
            .as_array()
            .and_then(|a| <&[Value; 2]>::try_from(a).ok())
        else {
            return Err("reel: each entry is [dur {clip}] or [dur /transition]".into());
        };
        let Some(dur) = d.as_f64().filter(|d| *d > 0.0) else {
            return Err("reel: each entry starts with a positive duration in seconds".into());
        };
        // A transition is named by one of the names in the prelude's
        // `transitions` dictionary; anything else names a clip procedure.
        match what {
            Value::Name(n) if is_transition(n) => {
                if plan.is_empty() || pending.is_some() {
                    return Err("reel: a transition must come between two clips".into());
                }
                pending = Some((n.clone(), dur));
            }
            _ => {
                match what {
                    Value::Name(n) if !is_procedure(n) => {
                        return Err(format!(
                            "reel: /{n} is neither a transition (a key of the `transitions` dictionary) nor a procedure"
                        ));
                    }
                    Value::Name(_) => {}
                    Value::Other(o) if o.is_procedure() => {}
                    _ => return Err("reel: the second element of an entry is a clip procedure or a transition's name".into()),
                }
                let lead = pending.take();
                let overlap = lead.as_ref().map_or(0.0, |(_, d)| *d);
                if let Some(prev) = plan.last()
                    && (overlap > prev.dur || overlap > dur)
                {
                    return Err("reel: a transition is longer than a clip beside it".into());
                }
                // The clip before plays its incoming transition and then
                // this outgoing one: overlapping, the incoming one would be
                // cut short and this clip would cut in. As for a storyboard's
                // beats, a clip lasts at least both together.
                if let Some(prev) = plan.last()
                    && let Some((_, into)) = &prev.lead
                    && crate::vocab::exceeds(into + overlap, prev.dur)
                {
                    return Err(format!(
                        "reel: a {} s clip is shorter than the transitions into and out of it together ({into} s and {overlap} s): lengthen the clip or shorten a transition",
                        prev.dur
                    ));
                }
                let start = cursor - overlap;
                plan.push(ReelClip {
                    start,
                    dur,
                    body: what,
                    lead,
                });
                cursor = start + dur;
            }
        }
    }
    if pending.is_some() {
        return Err("reel: the last entry is a transition with no clip after it".into());
    }
    Ok(plan)
}

/// The transitions the prelude defines. A program adds its own by putting
/// a procedure in the `transitions` dictionary under any name.
pub const TRANSITIONS: &[&str] = &[
    "cut",
    "dissolve",
    "dip",
    "wipe-left",
    "wipe-right",
    "wipe-up",
    "wipe-down",
    "softwipe-left",
    "softwipe-right",
    "softwipe-up",
    "softwipe-down",
    "iris",
    "push-left",
    "push-right",
    "zoom",
];

#[cfg(test)]
mod tests {
    use super::fold_dots;
    use std::path::Path;

    #[test]
    fn fold_dots_folds_only_what_has_a_parent_to_fold() {
        // Compared as paths, by component: on Windows the folded path is
        // joined with `\`.
        let f = |s: &str, want: &str| assert_eq!(fold_dots(Path::new(s)), Path::new(want), "{s}");
        f("gallery/trailer/../neon/neon.ps", "gallery/neon/neon.ps");
        f("./a/./b.ps", "a/b.ps");
        f("/r/a/../b.ps", "/r/b.ps");
        // Nothing to fold: the `..` stays, and PSCat refuses the read.
        f("../x.ps", "../x.ps");
        f("a/../../x.ps", "../x.ps");
        f("a/..", ".");
    }
}
