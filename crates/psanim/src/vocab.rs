//! The native operators behind the expressive libraries (`lib/pk*.ps`) and
//! the parts of the core vocabulary added with them: motions, viewports,
//! library loading, and the text, code, chart and path helpers that are
//! clumsy or slow in PostScript.
//!
//! As in [`crate::ops`], a dot-name is the native half of a word the
//! PostScript side finishes.

use pscat::host::{PathSegment, Value};
use pscat::{Interp, PsError};

use crate::ctx::{MAX_TEXT_MOVES, TextMove};
use crate::listen::{BeatRule, PeakRule, PhaseRule};
use crate::motion::{self, Kind, Pose, Spec};
use crate::ops::{
    OpResult, Shared, begin_layer, ease_named, fail, flat_path, push_answer, put_spare,
    refuse_unclosed_inside, reg, with_canvas_pixels,
};
use crate::raster::{self, Placement};
use crate::reads::{BeatRead, Probe};
use crate::{code, pathmath};

/// The libraries `use` can load: name, source, one line on what it is for.
pub const LIBRARIES: &[(&str, &str, &str)] = &[
    (
        "pkstage",
        include_str!("../lib/pkstage.ps"),
        "boxes and layout, themes (colour and type by role), framing the camera on a box, spotlight",
    ),
    (
        "pkmotion",
        include_str!("../lib/pkmotion.ps"),
        "entrances, exits and emphasis for any drawing, measured not anchored; cascade orders; echoes and trails",
    ),
    (
        "pktype",
        include_str!("../lib/pktype.ps"),
        "text in boxes, wrapping and fitting, kinetic type by glyph, word and line, counters, captions",
    ),
    (
        "pkdiagram",
        include_str!("../lib/pkdiagram.ps"),
        "nodes, connectors, arrows, flowing pulses, groups, callouts and hand-drawn marks",
    ),
    (
        "pkcode",
        include_str!("../lib/pkcode.ps"),
        "syntax-highlighted code: typing, line focus, scrolling, animated diffs",
    ),
    (
        "pkchart",
        include_str!("../lib/pkchart.ps"),
        "plot frames, axes, bars, lines, dots, donuts and rankings that animate between data",
    ),
    (
        "pkink",
        include_str!("../lib/pkink.ps"),
        "tapered strokes, strokes that draw themselves in any medium, gradients, radial repetition",
    ),
    (
        "pkfigure",
        include_str!("../lib/pkfigure.ps"),
        "a rig for cartoon characters: bounce, limbs, eyes, mouths, springs, and a dance step from the beat",
    ),
    (
        "pkpixel",
        include_str!("../lib/pkpixel.ps"),
        "a pixel font for LED signs and dot-matrix printers: 5, 7 and 9 rows, characters and lines as dot columns",
    ),
    (
        "pkaudio",
        include_str!("../lib/pkaudio.ps"),
        "what audio visualizers share: bands that rise at once and fall in time, the live beat rule, silence, patterns of beats",
    ),
    (
        "pkphysics",
        include_str!("../lib/pkphysics.ps"),
        "balls that fall, bounce off pins and walls, rest and drop into pockets: a native step, worlds kept in `step` state",
    ),
    (
        "pkpachinko",
        include_str!("../lib/pkpachinko.ps"),
        "pachinko games: a board described as data, a game loop with hooks, skins of procedures, reels, modes, bursts and lamps",
    ),
];

/// A library's source, by name. The read is recorded
/// ([`crate::embedded`]): this is the only place a source leaves the table.
pub(crate) fn library_source(name: &str) -> Option<&'static str> {
    let lib = LIBRARIES.iter().find(|l| l.0 == name)?;
    crate::embedded::record(&format!("lib:{}", lib.0), lib.1);
    Some(lib.1)
}

/// PSCat's pixel faces as pkpixel names them, with the file that defines
/// each: read from the `.pxfaces` table in `lib/pkpixel.ps`, the one place
/// the names are kept.
pub fn pixel_faces() -> Vec<(&'static str, &'static str)> {
    let src = library_source("pkpixel").unwrap_or_default();
    let Some(start) = src.find("/.pxfaces <<") else {
        return Vec::new();
    };
    src[start..]
        .lines()
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with(">>"))
        .filter_map(|l| {
            let l = l.trim_start().strip_prefix('/')?;
            let (name, rest) = l.split_once(char::is_whitespace)?;
            let file = rest.trim_start().strip_prefix('(')?.split_once(')')?.0;
            Some((name, file))
        })
        .collect()
}

fn spec_from(i: &mut Interp, ctx: &Shared) -> Result<Spec, PsError> {
    let v = i.pop_value()?;
    match Spec::parse(&v) {
        Ok(s) => Ok(s),
        Err(e) => fail(ctx, PsError::Typecheck, e),
    }
}

/// Push `u /name` for the PostScript half of a motion word.
fn push_motion(i: &mut Interp, ctx: &Shared, spec: &Spec, linear: f64) -> OpResult {
    let x = linear.clamp(0.0, 1.0);
    let u = match &spec.ease {
        Some(e) => ease_named(ctx, e, x)?,
        None => x,
    };
    i.push_real(u);
    i.push_name(&spec.name);
    push_box(i, spec)
}

/// The spec's `/Box` (#37); `true` for `/Vector true` without one (a pose
/// that is only an offset is then a change of coordinates); or null: the
/// motion is placed as a layer.
fn push_box(i: &mut Interp, spec: &Spec) -> OpResult {
    i.push_value(&match spec.bbox {
        Some(b) => Value::Array(b.iter().map(|v| Value::Real(*v)).collect()),
        None if spec.vector => Value::Bool(true),
        None => Value::Null,
    })
}

/// How many stacks `.motiondepth` measures.
const DEPTHS: usize = 13;

/// `.motiondepth`'s array, popped.
fn depths(i: &mut Interp) -> Result<Option<[usize; DEPTHS]>, PsError> {
    Ok(match i.pop_value()? {
        Value::Array(a) if a.len() == DEPTHS => {
            let mut d = [0; DEPTHS];
            for (k, v) in a.iter().enumerate() {
                let Some(n) = v.as_f64() else { return Ok(None) };
                d[k] = n.max(0.0) as usize;
            }
            Some(d)
        }
        _ => None,
    })
}

/// The pose a motion's `.motionbegin` or `.motionpose` was given: a
/// built-in's name at u, or the dictionary a program's own motion returned.
fn pose_of(ctx: &Shared, what: &Value, u: f64) -> Result<Pose, PsError> {
    let unit = {
        let c = ctx.borrow();
        c.width.min(c.height) / 100.0
    };
    match what {
        Value::Name(n) => match motion::pose(n, u, unit) {
            Some(p) => Ok(p),
            None => fail(
                ctx,
                PsError::Rangecheck,
                format!(
                    "unknown motion /{n}. Known: {}. Define your own with `motions /{n} {{ ... }} put`.",
                    motion::MOTIONS
                        .iter()
                        .map(|m| format!("/{}", m.name))
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            ),
        },
        Value::Dict(entries) => match Pose::from_dict(entries) {
            Ok(p) => Ok(p),
            Err(e) => fail(ctx, PsError::Rangecheck, e),
        },
        _ => fail(
            ctx,
            PsError::Typecheck,
            "a motion in the `motions` dictionary takes u and returns a dictionary: { 1 exch sub -40 mul /dy exch << 3 1 roll >> }",
        ),
    }
}

fn split_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `value` with `decimals` places, optionally grouped in thousands.
/// Where each character of a string starts, as byte offsets, with the
/// string's length last (so character `k` is `offsets[k]..offsets[k + 1]`).
///
/// `utf8`: the string is read as UTF-8, as a Unicode-mode font draws it.
/// Then a character is what a reader counts as one, an extended grapheme
/// cluster (UAX #29): an accent stays on its letter, and a flag, a skin
/// tone, a keycap or a ZWJ family stays whole. A byte that is not part of a
/// well-formed sequence is a character of its own, as PSCat draws it (one
/// replacement glyph), so one stray byte never changes how the rest of the
/// string is cut. Otherwise (a byte font) every byte is a character.
pub fn char_offsets(s: &[u8], utf8: bool) -> Vec<usize> {
    if !utf8 || s.is_ascii() {
        return (0..=s.len()).collect();
    }
    use unicode_segmentation::UnicodeSegmentation;
    let mut v = Vec::new();
    let mut at = 0;
    for chunk in s.utf8_chunks() {
        let valid = chunk.valid();
        v.extend(valid.grapheme_indices(true).map(|(k, _)| at + k));
        at += valid.len();
        for _ in chunk.invalid() {
            v.push(at);
            at += 1;
        }
    }
    v.push(s.len());
    v
}

pub fn format_number(value: f64, decimals: i64, grouped: bool) -> String {
    let d = decimals.clamp(0, 9) as usize;
    let s = format!("{:.*}", d, value.abs());
    let (int, frac) = match s.split_once('.') {
        Some((a, b)) => (a.to_string(), Some(b.to_string())),
        None => (s, None),
    };
    let int = if grouped {
        let mut out = String::new();
        for (k, ch) in int.chars().enumerate() {
            if k > 0 && (int.len() - k) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        out
    } else {
        int
    };
    let zero = int.chars().all(|c| c == '0' || c == ',')
        && frac.as_deref().is_none_or(|f| f.chars().all(|c| c == '0'));
    let sign = if value < 0.0 && !zero { "-" } else { "" };
    match frac {
        Some(f) => format!("{sign}{int}.{f}"),
        None => format!("{sign}{int}"),
    }
}

/// `value` in a short form for a dashboard: 950, 12.4k, 3.2M, 1.1B, 4.0T,
/// with `decimals` places once it is scaled (below a thousand, `decimals`
/// places too, so a tween does not change width). A value that rounds up to
/// the next unit takes it: 999.96 with one place is 1.0k.
pub fn format_short(value: f64, decimals: i64) -> String {
    let d = decimals.clamp(0, 9);
    let units = ["", "k", "M", "B", "T"];
    let mut scaled = value.abs();
    let mut u = 0;
    while u + 1 < units.len() {
        let shown: f64 = format_number(scaled, d, false).parse().unwrap_or(scaled);
        if shown < 1000.0 {
            break;
        }
        scaled /= 1000.0;
        u += 1;
    }
    let signed = if value < 0.0 { -scaled } else { scaled };
    format!("{}{}", format_number(signed, d, false), units[u])
}

/// Ticks for an axis whose range is moving: about `n` round numbers over
/// `lo..hi`, from the two nice steps either side of the ideal one, each
/// with an opacity. A tick both steps share stays at 1; the others fade as
/// the range moves from one step to the next, so labels cross-fade instead
/// of jumping.
pub fn fade_ticks(lo: f64, hi: f64, n: f64) -> Vec<(f64, f64)> {
    let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    let range = hi - lo;
    if !(range.is_finite() && range > 0.0) {
        return vec![(lo, 1.0)];
    }
    // About n ticks, and never more than a few hundred: the loops below
    // are native and do not see the interpreter's budgets.
    let raw = range / n.clamp(1.0, 200.0);
    let mag = 10f64.powf(raw.log10().floor());
    // The nice steps 1, 2, 5 (x 10^k) below and above the ideal step.
    let ladder = [0.5, 1.0, 2.0, 5.0, 10.0, 20.0];
    let mut fine = mag;
    let mut coarse = 2.0 * mag;
    for w in ladder.windows(2) {
        if w[0] * mag <= raw && raw < w[1] * mag {
            fine = w[0] * mag;
            coarse = w[1] * mag;
            break;
        }
    }
    // Where the ideal step sits between them, on a log scale, eased so each
    // set is fully shown for most of the way.
    let f = ((raw / fine).ln() / (coarse / fine).ln()).clamp(0.0, 1.0);
    let s = ((f - 0.3) / 0.4).clamp(0.0, 1.0);
    let s = s * s * (3.0 - 2.0 * s);
    let on = |v: f64, step: f64| ((v / step).round() * step - v).abs() < step * 1e-6;
    let mut out = Vec::new();
    // Tick indices are counted in floating point: far from zero, adding
    // one stops moving, so such a range gets a single tick instead.
    if (lo / fine).abs() > 1.0e15 || (hi / fine).abs() > 1.0e15 {
        return vec![(lo, 1.0)];
    }
    const MAX_TICK_STEPS: u32 = 1000;
    let k0 = (lo / fine - 1e-9).ceil();
    for i in 0..MAX_TICK_STEPS {
        let k = k0 + f64::from(i);
        if k * fine > hi + fine * 1e-9 {
            break;
        }
        let v = (k * fine / fine).round() * fine;
        let a = if on(v, coarse) { 1.0 } else { 1.0 - s };
        if a > 0.0 {
            out.push((v, a));
        }
    }
    // Coarse ticks that are not on the fine grid (5 when fine is 2); none
    // at all while the coarse set is invisible.
    if s > 0.0 {
        let k0 = (lo / coarse - 1e-9).ceil();
        for i in 0..MAX_TICK_STEPS {
            let k = k0 + f64::from(i);
            if k * coarse > hi + coarse * 1e-9 {
                break;
            }
            let v = (k * coarse / coarse).round() * coarse;
            if !on(v, fine) {
                out.push((v, s));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// The points of a series drawn evenly across a box: `values[k]` at
/// `x + w k/(n-1)`, `lo` at the box's bottom and `hi` at its top, clamped
/// to the box. Flat `[x0 y0 x1 y1 ...]`, for `polypath`.
pub fn series_points(values: &[f64], bx: [f64; 4], lo: f64, hi: f64) -> Vec<f64> {
    let [x, y, w, h] = bx;
    let n = values.len();
    let span = if hi == lo { 1.0 } else { hi - lo };
    let mut out = Vec::with_capacity(n * 2);
    for (k, v) in values.iter().enumerate() {
        let fx = if n > 1 {
            k as f64 / (n - 1) as f64
        } else {
            0.5
        };
        let fy = ((v - lo) / span).clamp(0.0, 1.0);
        let fy = if fy.is_finite() { fy } else { 0.0 };
        out.push(x + w * fx);
        out.push(y + h * fy);
    }
    out
}

/// Round tick positions covering `lo..hi`, about `n` of them.
pub fn nice_ticks(lo: f64, hi: f64, n: f64) -> Vec<f64> {
    let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    let range = hi - lo;
    if !(range.is_finite() && range > 0.0) {
        return vec![lo];
    }
    // About n ticks, and never more than a few hundred: the loops below
    // are native and do not see the interpreter's budgets.
    let raw = range / n.clamp(1.0, 200.0);
    let mag = 10f64.powf(raw.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0]
        .iter()
        .map(|k| k * mag)
        .find(|s| *s >= raw * 0.999)
        .unwrap_or(10.0 * mag);
    let mut out = Vec::new();
    let mut k = (lo / step - 1e-9).ceil();
    while k * step <= hi + step * 1e-9 && out.len() < 200 {
        // Snap away the float dust so a label prints as 0.3, not 0.30000000000000004.
        let v = k * step;
        out.push((v / step).round() * step);
        k += 1.0;
    }
    out
}

/// The heap a word or a line of a text taken apart takes, two copies of it
/// at once: 172 and 155 bytes measured, for one of a byte.
const TEXT_ITEM: usize = 172;
/// And where a character starts, as a number (measured too).
const CHAR_START: usize = 100;

/// A subpath as `taperpath` cuts it: every edge into pieces short against
/// the whole, since a long straight run has no points along it for the
/// width to change at.
struct Cut {
    pts: Vec<(f64, f64)>,
    step: f64,
    /// The points it is cut into.
    len: usize,
}

impl Cut {
    fn pieces(a: (f64, f64), b: (f64, f64), step: f64) -> usize {
        ((b.0 - a.0).hypot(b.1 - a.1) / step).ceil().max(1.0) as usize
    }
}

/// How `polys` are cut for so many widths: only counted, for the pieces to
/// be charged before they are made.
fn cuts(polys: Vec<pathmath::Poly>, widths: usize) -> Vec<Cut> {
    let cut = |poly: pathmath::Poly| {
        let mut pts = poly.points;
        if poly.closed && pts.len() > 1 {
            pts.push(pts[0]);
        }
        pts.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 1e-9);
        if pts.len() < 2 {
            return None;
        }
        let total: f64 = pts
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
            .sum();
        let step = total / (widths as f64 * 12.0).max(24.0);
        let len = pts.windows(2).fold(1usize, |n, w| {
            n.saturating_add(Cut::pieces(w[0], w[1], step))
        });
        Some(Cut { pts, step, len })
    };
    polys.into_iter().filter_map(cut).collect()
}

/// The heap a point of a [`Cut`] takes while its outline is made: two
/// segments of the outline, and as much for the path the interpreter makes
/// of them (one path of 720,000 points: 204 bytes a point, measured).
const TAPER_POINT: usize = 4 * std::mem::size_of::<PathSegment>();

/// The outline of a stroke along `runs` whose width follows `widths`,
/// spread evenly along each subpath's length.
fn taper(runs: &[Cut], widths: &[f64]) -> Vec<PathSegment> {
    let width_at = |u: f64| -> f64 {
        if widths.len() == 1 {
            return widths[0];
        }
        let x = u.clamp(0.0, 1.0) * (widths.len() - 1) as f64;
        let k = (x.floor() as usize).min(widths.len() - 2);
        widths[k] + (widths[k + 1] - widths[k]) * (x - k as f64)
    };
    let mut out = Vec::with_capacity(runs.iter().map(|r| 2 * r.len + 1).sum());
    for run in runs {
        let mut pts = Vec::with_capacity(run.len);
        pts.push(run.pts[0]);
        for w in run.pts.windows(2) {
            let n = Cut::pieces(w[0], w[1], run.step);
            for k in 1..=n {
                let u = k as f64 / n as f64;
                pts.push((
                    w[0].0 + (w[1].0 - w[0].0) * u,
                    w[0].1 + (w[1].1 - w[0].1) * u,
                ));
            }
        }
        let mut acc = Vec::with_capacity(pts.len());
        acc.push(0.0);
        for w in pts.windows(2) {
            let d = (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1);
            acc.push(acc.last().unwrap() + d);
        }
        let total = *acc.last().unwrap();
        let n = pts.len();
        let mut left = Vec::with_capacity(n);
        let mut right = Vec::with_capacity(n);
        for k in 0..n {
            let a = pts[k.saturating_sub(1)];
            let b = pts[(k + 1).min(n - 1)];
            let (tx, ty) = (b.0 - a.0, b.1 - a.1);
            let len = tx.hypot(ty).max(1e-12);
            let (nx, ny) = (-ty / len, tx / len);
            let half = width_at(acc[k] / total).max(0.0) / 2.0;
            left.push((pts[k].0 + nx * half, pts[k].1 + ny * half));
            right.push((pts[k].0 - nx * half, pts[k].1 - ny * half));
        }
        out.push(PathSegment::MoveTo(left[0].0, left[0].1));
        out.extend(left[1..].iter().map(|p| PathSegment::LineTo(p.0, p.1)));
        out.extend(right.iter().rev().map(|p| PathSegment::LineTo(p.0, p.1)));
        out.push(PathSegment::Close);
    }
    out
}

/// A smooth track through `[t v t v ...]`: cubic Hermite with tangents
/// from the neighbouring keys, at rest at both ends.
fn smooth_keys(items: &[Value], t: f64) -> Result<Value, String> {
    let usage = "smoothkeys: expected [time value time value ...], values all numbers or all arrays of one length";
    if items.len() < 2 || !items.len().is_multiple_of(2) {
        return Err(usage.into());
    }
    let mut times = Vec::new();
    let mut vals: Vec<Vec<f64>> = Vec::new();
    let mut scalar = false;
    for pair in items.chunks(2) {
        times.push(pair[0].as_f64().ok_or(usage)?);
        match &pair[1] {
            Value::Array(_) => vals.push(pair[1].as_numbers().ok_or(usage)?),
            v => {
                scalar = true;
                vals.push(vec![v.as_f64().ok_or(usage)?]);
            }
        }
    }
    if vals.iter().any(|v| v.len() != vals[0].len()) || times.windows(2).any(|w| w[1] <= w[0]) {
        return Err(format!("{usage}; times must increase"));
    }
    let n = times.len();
    let wrap = |v: Vec<f64>| {
        if scalar {
            Value::Real(v[0])
        } else {
            Value::Array(v.into_iter().map(Value::Real).collect())
        }
    };
    if t <= times[0] || n == 1 {
        return Ok(wrap(vals[0].clone()));
    }
    if t >= times[n - 1] {
        return Ok(wrap(vals[n - 1].clone()));
    }
    let j = times.iter().position(|x| *x > t).unwrap();
    let (a, b) = (j - 1, j);
    let h = times[b] - times[a];
    let u = (t - times[a]) / h;
    let tangent = |k: usize, c: usize| -> f64 {
        if k == 0 || k == n - 1 {
            0.0
        } else {
            (vals[k + 1][c] - vals[k - 1][c]) / (times[k + 1] - times[k - 1])
        }
    };
    let (u2, u3) = (u * u, u * u * u);
    let out = (0..vals[0].len())
        .map(|c| {
            (2.0 * u3 - 3.0 * u2 + 1.0) * vals[a][c]
                + (u3 - 2.0 * u2 + u) * h * tangent(a, c)
                + (-2.0 * u3 + 3.0 * u2) * vals[b][c]
                + (u3 - u2) * h * tangent(b, c)
        })
        .collect();
    Ok(wrap(out))
}

/// Straighten `poly` by `u` (0 unchanged, 1 a straight line), keeping
/// every edge's length: each turn is scaled by `1 - u`. The point `anchor`
/// (0..1 of the way along) stays where it is, with its direction.
fn straighten(poly: &pathmath::Poly, u: f64, anchor: f64) -> Vec<(f64, f64)> {
    let mut pts = poly.points.clone();
    if poly.closed && pts.len() > 1 {
        pts.push(pts[0]);
    }
    if pts.len() < 2 {
        return pts;
    }
    let lens: Vec<f64> = pts
        .windows(2)
        .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
        .collect();
    let heads: Vec<f64> = pts
        .windows(2)
        .map(|w| (w[1].1 - w[0].1).atan2(w[1].0 - w[0].0))
        .collect();
    let total: f64 = lens.iter().sum();
    // The edge the anchor lies on, and how far along it.
    let target = anchor.clamp(0.0, 1.0) * total;
    let (mut k, mut run) = (0, 0.0);
    while k + 1 < lens.len() && run + lens[k] < target {
        run += lens[k];
        k += 1;
    }
    let f = if lens[k] > 0.0 {
        (target - run) / lens[k]
    } else {
        0.0
    };
    let pin = (
        pts[k].0 + (pts[k + 1].0 - pts[k].0) * f,
        pts[k].1 + (pts[k + 1].1 - pts[k].1) * f,
    );
    // New headings: the anchor edge keeps its own; turns away from it shrink.
    let keep = 1.0 - u;
    let turn = |a: f64, b: f64| {
        let mut d = b - a;
        while d > std::f64::consts::PI {
            d -= 2.0 * std::f64::consts::PI;
        }
        while d < -std::f64::consts::PI {
            d += 2.0 * std::f64::consts::PI;
        }
        d
    };
    // The direction at the anchor itself: between the edge's own and its
    // neighbour's, by how near the anchor is to that end of the edge.
    let tangent = if f >= 0.5 && k + 1 < heads.len() {
        heads[k] + turn(heads[k], heads[k + 1]) * (f - 0.5)
    } else if f < 0.5 && k > 0 {
        heads[k] - turn(heads[k - 1], heads[k]) * (0.5 - f)
    } else {
        heads[k]
    };
    let mut new_heads = heads.clone();
    new_heads[k] = tangent + (heads[k] - tangent) * keep;
    for j in k + 1..heads.len() {
        new_heads[j] = new_heads[j - 1] + turn(heads[j - 1], heads[j]) * keep;
    }
    for j in (0..k).rev() {
        new_heads[j] = new_heads[j + 1] - turn(heads[j], heads[j + 1]) * keep;
    }
    let mut out = vec![(0.0, 0.0); pts.len()];
    out[k] = (
        pin.0 - new_heads[k].cos() * lens[k] * f,
        pin.1 - new_heads[k].sin() * lens[k] * f,
    );
    for j in k..lens.len() {
        out[j + 1] = (
            out[j].0 + new_heads[j].cos() * lens[j],
            out[j].1 + new_heads[j].sin() * lens[j],
        );
    }
    for j in (0..k).rev() {
        out[j] = (
            out[j + 1].0 - new_heads[j].cos() * lens[j],
            out[j + 1].1 - new_heads[j].sin() * lens[j],
        );
    }
    out
}

/// A storyboard is `/name seconds` pairs, with `[seconds /transition]`
/// between two of them. A transition overlaps the beats beside it, as in a
/// reel, so it is no longer than either, and a beat is no shorter than the
/// transitions into and out of it together (only two beats are ever on
/// screen at once).
/// `a > b` beyond rounding: durations written in decimals (0.1 + 0.2 and
/// 0.3) are compared as the author meant them.
pub(crate) fn exceeds(a: f64, b: f64) -> bool {
    a > b + 1e-9 * a.abs().max(b.abs()).max(1.0)
}

pub(crate) fn check_storyboard(
    items: &[Value],
    is_transition: &dyn Fn(&str) -> bool,
) -> Result<(), String> {
    const SHAPE: &str =
        "storyboard: the entries are /name seconds, with [seconds /transition] between two beats";
    let mut seen: Vec<&str> = Vec::new();
    // The beat before (name, seconds, the transition into it), and a
    // transition waiting for the beat after it.
    let mut prev: Option<(&str, f64, f64)> = None;
    let mut pending: Option<f64> = None;
    let mut k = 0;
    while k < items.len() {
        match &items[k] {
            Value::Name(n) => {
                let Some(secs) = items
                    .get(k + 1)
                    .and_then(|v| v.as_f64())
                    .filter(|s| *s >= 0.0)
                else {
                    return Err(format!(
                        "storyboard: /{n} needs its length after it, in seconds (0 or more): [ ... /{n} 2 ... ]"
                    ));
                };
                if seen.contains(&n.as_str()) {
                    return Err(format!(
                        "storyboard: there are two beats named /{n}: give each beat its own name"
                    ));
                }
                seen.push(n);
                let lead = pending.take().unwrap_or(0.0);
                if let Some((p, psecs, pin)) = prev
                    && lead > 0.0
                {
                    if exceeds(lead, psecs) || exceeds(lead, secs) {
                        return Err(format!(
                            "storyboard: the transition between /{p} and /{n} is longer than one of them"
                        ));
                    }
                    if exceeds(pin + lead, psecs) {
                        return Err(format!(
                            "storyboard: /{p} is shorter than the transitions into and out of it together"
                        ));
                    }
                }
                prev = Some((n, secs, lead));
                k += 2;
            }
            Value::Array(a) => {
                let [d, Value::Name(t)] = a.as_slice() else {
                    return Err(SHAPE.into());
                };
                let Some(d) = d.as_f64().filter(|d| *d > 0.0) else {
                    return Err(format!(
                        "storyboard: a transition [seconds /{t}] lasts more than 0 seconds"
                    ));
                };
                if !is_transition(t) {
                    return Err(format!(
                        "storyboard: /{t} is not a transition (a key of `transitions`; define your own before the storyboard)"
                    ));
                }
                if prev.is_none() || pending.is_some() {
                    return Err(format!(
                        "storyboard: the transition [{d} /{t}] must come between two beats"
                    ));
                }
                pending = Some(d);
                k += 1;
            }
            _ => return Err(SHAPE.into()),
        }
    }
    if pending.is_some() {
        return Err("storyboard: the last entry is a transition with no beat after it".into());
    }
    Ok(())
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    crate::paint::install(interp, ctx);
    // --- libraries ----------------------------------------------------------
    reg(interp, ctx, ".libsource", |i, ctx| {
        let name = match i.pop_value()? {
            Value::Name(n) => n,
            Value::String(s) => split_text(&s),
            _ => {
                return fail(
                    ctx,
                    PsError::Typecheck,
                    "use takes a library name: /pkmotion use",
                );
            }
        };
        match library_source(&name) {
            Some(src) => {
                i.push_string(src.as_bytes());
                Ok(())
            }
            None => fail(
                ctx,
                PsError::Undefined(name.clone()),
                format!(
                    "there is no library /{name}. Libraries: {}. PSCat's own load with (lib/artkit.ps) run.",
                    LIBRARIES
                        .iter()
                        .map(|l| format!("/{}", l.0))
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            ),
        }
    });

    reg(interp, ctx, ".nobeat", |i, ctx| {
        let name = i.pop_name().unwrap_or_default();
        fail(
            ctx,
            PsError::Undefined(name.clone()),
            format!(
                "the storyboard has no beat /{name}. Declare beats with [ /name seconds ... ] storyboard, before `animation`."
            ),
        )
    });

    // array .storycheck -    the checks `storyboard` makes before it opens a
    // dictionary, so a malformed storyboard leaves none open.
    reg(interp, ctx, ".storycheck", |i, ctx| {
        let Value::Array(items) = i.pop_value()? else {
            return fail(
                ctx,
                PsError::Typecheck,
                "storyboard takes an array: [ /name seconds [seconds /transition] /name seconds ... ]",
            );
        };
        let known: Vec<String> = match i.lookup("transitions") {
            Some(Value::Dict(entries)) => entries.into_iter().map(|(k, _)| k).collect(),
            _ => crate::ops::TRANSITIONS
                .iter()
                .map(|t| t.to_string())
                .collect(),
        };
        match check_storyboard(&items, &|n| known.iter().any(|k| k == n)) {
            Ok(()) => Ok(()),
            Err(msg) => fail(ctx, PsError::Rangecheck, msg),
        }
    });

    // - .storyid id    a new id for a transition between storyboard beats
    reg(interp, ctx, ".storyid", |i, ctx| {
        let mut c = ctx.borrow_mut();
        c.story_ids += 1;
        i.push_int(c.story_ids);
        Ok(())
    });
    // - .beatnote -    in `.beatplay`: keep where the transition into the beat
    //                  bp-n ends, for `psanim check`, when a placed component's
    //                  storyboard has it. A render leaves this off.
    reg(interp, ctx, ".beatnote", |i, ctx| {
        if !ctx.borrow().notes_parts() {
            return Ok(());
        }
        let name = |v: Option<Value>| match v {
            Some(Value::Name(n)) => Some(n),
            _ => None,
        };
        // bp-x's /in: [start end length /kind id /from /to].
        let into = i.lookup("bp-x").and_then(|x| x.get("in").cloned());
        let Some(Value::Array(into)) = into else {
            return Ok(());
        };
        let at = |k: usize| into.get(k).and_then(Value::as_f64);
        if let (Some(start), Some(end), Some(beat), Some(part)) = (
            at(0),
            at(1),
            name(i.lookup("bp-n")),
            name(i.lookup(".instwho")),
        ) {
            ctx.borrow_mut().note_part_end(crate::ctx::PartEnd {
                end,
                length: end - start,
                beat,
                part,
            });
        }
        Ok(())
    });
    // /from /to /kind id outgoing? .beatside -    a side of a transition
    // between beats is about to be drawn. The incoming side must be drawn
    // over the outgoing one, so drawing the outgoing side when this frame
    // has drawn more incoming sides than outgoing is an error.
    reg(interp, ctx, ".beatside", |i, ctx| {
        let out = i.pop_bool()?;
        let id = i.pop_f64()? as i64;
        let kind = i.pop_name()?;
        let to = i.pop_name()?;
        let from = i.pop_name()?;
        let mut c = ctx.borrow_mut();
        let k = match c.beat_sides.iter().position(|s| s.0 == id) {
            Some(k) => k,
            None => {
                c.beat_sides.push((id, 0, 0));
                c.beat_sides.len() - 1
            }
        };
        let side = &mut c.beat_sides[k];
        if out && side.2 > side.1 {
            drop(c);
            return fail(
                ctx,
                PsError::Rangecheck,
                format!(
                    "draw /{from} before /{to}: the storyboard goes from /{from} to /{to} with /{kind}, and /{to} must be drawn over /{from}. Put /{from}'s inbeat before /{to}'s (and /{to}'s frombeat after both)"
                ),
            );
        }
        if out {
            side.1 += 1;
        } else {
            side.2 += 1;
        }
        Ok(())
    });

    // --- pkaudio: the beat and silence rules (src/listen.rs) ---------------
    // level gap quiet .audiobeats n | level gap quiet .sinceaudiobeat s |
    // level gap quiet d .beatpulse u | d .onsetpulse u | gate hold .audioquiet bool
    fn rule(i: &mut Interp) -> Result<BeatRule, PsError> {
        let quiet = i.pop_f64()?;
        let gap = i.pop_f64()?;
        let level = i.pop_f64()?;
        Ok(BeatRule { level, gap, quiet })
    }
    reg(interp, ctx, ".audiobeats", |i, ctx| {
        let r = rule(i)?;
        let v = ctx.borrow().ask(Probe::Beat(r, BeatRead::Count));
        push_answer(i, v)
    });
    reg(interp, ctx, ".sinceaudiobeat", |i, ctx| {
        let r = rule(i)?;
        let v = ctx.borrow().ask(Probe::Beat(r, BeatRead::Since));
        push_answer(i, v)
    });
    reg(interp, ctx, ".beatpulse", |i, ctx| {
        let d = i.pop_f64()?;
        let r = rule(i)?;
        let v = ctx.borrow().ask(Probe::Beat(r, BeatRead::Pulse(d)));
        push_answer(i, v)
    });
    reg(interp, ctx, ".onsetpulse", |i, ctx| {
        let d = i.pop_f64()?;
        let v = ctx.borrow().ask(Probe::OnsetPulse(d));
        push_answer(i, v)
    });
    // level gap quiet .audiotempo bpm | level gap quiet .audiobeatphase u |
    // n level gap quiet .audiobeattime t
    reg(interp, ctx, ".audiotempo", |i, ctx| {
        let r = rule(i)?;
        let v = ctx.borrow().ask(Probe::Beat(r, BeatRead::Tempo));
        push_answer(i, v)
    });
    reg(interp, ctx, ".audiobeatphase", |i, ctx| {
        let r = rule(i)?;
        let v = ctx.borrow().ask(Probe::Beat(r, BeatRead::Through));
        push_answer(i, v)
    });
    reg(interp, ctx, ".audiobeattime", |i, ctx| {
        let r = rule(i)?;
        let n = i.pop_int()?;
        if n < 0 {
            ctx.borrow_mut().hint = Some("audiobeattime takes 0 or more: 0 audiobeattime".into());
            return Err(PsError::Rangecheck);
        }
        let v = ctx.borrow().ask(Probe::Beat(r, BeatRead::Time(n as usize)));
        push_answer(i, v)
    });
    // /name base k gate hold .audiophase phase |
    // /name base k t gate hold .audiophaseat phase | gate .quietsince t |
    // gate hold .quietstop t |
    // gate hold d .audiorise u
    fn phase_rule(i: &mut Interp) -> Result<PhaseRule, PsError> {
        let hold = i.pop_f64()?;
        let gate = i.pop_f64()?;
        let k = i.pop_f64()?;
        let base = i.pop_f64()?;
        Ok(PhaseRule {
            base,
            k,
            gate,
            hold,
        })
    }
    reg(interp, ctx, ".audiophase", |i, ctx| {
        let rule = phase_rule(i)?;
        let name = i.pop_name()?;
        let v = ctx.borrow().ask(Probe::Phase(name, rule, None));
        push_answer(i, v)
    });
    reg(interp, ctx, ".audiophaseat", |i, ctx| {
        let (hold, gate) = (i.pop_f64()?, i.pop_f64()?);
        let t = i.pop_f64()?;
        let (k, base) = (i.pop_f64()?, i.pop_f64()?);
        let name = i.pop_name()?;
        let rule = PhaseRule {
            base,
            k,
            gate,
            hold,
        };
        let v = ctx.borrow().ask(Probe::Phase(name, rule, Some(t)));
        push_answer(i, v)
    });
    reg(interp, ctx, ".quietsince", |i, ctx| {
        let gate = i.pop_f64()?;
        let v = ctx.borrow().ask(Probe::QuietSince(gate));
        push_answer(i, v)
    });
    reg(interp, ctx, ".quietstop", |i, ctx| {
        let (hold, gate) = (i.pop_f64()?, i.pop_f64()?);
        let v = ctx.borrow().ask(Probe::QuietStop(gate, hold));
        push_answer(i, v)
    });
    // n fall lift even gate hold .bandgains [g ...] |
    // n t fall lift even gate hold .bandgainsat [g ...]
    fn gains_rule(i: &mut Interp) -> Result<(PeakRule, f64, f64), PsError> {
        let hold = i.pop_f64()?;
        let gate = i.pop_f64()?;
        let even = i.pop_f64()?;
        let lift = i.pop_f64()?;
        let fall = i.pop_f64()?;
        Ok((PeakRule { fall, gate, hold }, lift, even))
    }
    fn gains_count(i: &mut Interp, ctx: &Shared) -> Result<usize, PsError> {
        let n = i.pop_int()?;
        if !(1..=64).contains(&n) {
            ctx.borrow_mut().hint = Some("bandgains takes 1 to 64 bands: 16 bandgains".into());
            return Err(PsError::Rangecheck);
        }
        Ok(n as usize)
    }
    reg(interp, ctx, ".bandgains", |i, ctx| {
        let (rule, lift, even) = gains_rule(i)?;
        let n = gains_count(i, ctx)?;
        let v = ctx.borrow().ask(Probe::Gains(n, rule, lift, even, None));
        push_answer(i, v)
    });
    reg(interp, ctx, ".bandgainsat", |i, ctx| {
        let (rule, lift, even) = gains_rule(i)?;
        let t = i.pop_f64()?;
        let n = gains_count(i, ctx)?;
        let v = ctx.borrow().ask(Probe::Gains(n, rule, lift, even, Some(t)));
        push_answer(i, v)
    });
    reg(interp, ctx, ".audiorise", |i, ctx| {
        let d = i.pop_f64()?;
        let hold = i.pop_f64()?;
        let gate = i.pop_f64()?;
        if d.is_nan() || d <= 0.0 {
            ctx.borrow_mut().hint = Some("audiorise takes seconds above 0: 0.3 audiorise".into());
            return Err(PsError::Rangecheck);
        }
        let v = ctx.borrow().ask(Probe::Rise(gate, hold, d));
        push_answer(i, v)
    });
    reg(interp, ctx, ".audioquiet", |i, ctx| {
        let hold = i.pop_f64()?;
        let gate = i.pop_f64()?;
        let v = ctx.borrow().ask(Probe::Quiet(gate, hold));
        push_answer(i, v)
    });

    // --- viewports ----------------------------------------------------------
    reg(interp, ctx, ".viewpush", |i, ctx| {
        let (h, w) = (i.pop_f64()?, i.pop_f64()?);
        let mut c = ctx.borrow_mut();
        if c.views.len() >= 64 {
            c.hint = Some("viewports nested too deeply".into());
            return Err(PsError::Limitcheck);
        }
        c.views.push((w, h));
        Ok(())
    });
    reg(interp, ctx, ".viewpop", |_, ctx| {
        ctx.borrow_mut().views.pop();
        Ok(())
    });

    // --- motions ------------------------------------------------------------
    // spec .enterspec -> u /name      eased progress through the first
    // `dur` seconds of the current time scope.
    reg(interp, ctx, ".enterspec", |i, ctx| {
        let spec = spec_from(i, ctx)?;
        let t = ctx.borrow().scope().t;
        push_motion(i, ctx, &spec, t / spec.dur)
    });
    // spec .leavespec -> u /name      the same curve run backward through
    // the last `dur` seconds of the scope.
    reg(interp, ctx, ".leavespec", |i, ctx| {
        let spec = spec_from(i, ctx)?;
        let s = ctx.borrow().scope();
        push_motion(i, ctx, &spec, (s.dur - s.t) / spec.dur)
    });
    // t spec .emphspec -> u /name     progress through `dur` seconds from t.
    reg(interp, ctx, ".emphspec", |i, ctx| {
        let spec = spec_from(i, ctx)?;
        let t0 = i.pop_f64()?;
        let t = ctx.borrow().scope().t;
        push_motion(i, ctx, &spec, (t - t0) / spec.dur)
    });
    // u spec .motionspec -> u /name box|null   u is used as given.
    reg(interp, ctx, ".motionspec", |i, ctx| {
        let spec = spec_from(i, ctx)?;
        i.push_name(&spec.name);
        push_box(i, &spec)
    });
    // u /name|dict .motionbegin -> code    0: draw nothing; 1: draw as it
    // is; 2: a layer is open and `.motionend` will place it.
    reg(interp, ctx, ".motionbegin", |i, ctx| {
        let what = i.pop_value()?;
        let u = i.pop_f64()?;
        let pose = pose_of(ctx, &what, u)?;
        let code = if pose.absent() {
            0
        } else if pose.at_rest() {
            1
        } else {
            begin_layer(i, ctx, MOVING, MOVING_EXAMPLE)?;
            let shown = i.shown_text_count();
            ctx.borrow_mut().poses.push((pose, None, shown));
            2
        };
        i.push_int(code);
        Ok(())
    });
    // u /name|dict box unitscale .motionpose -> 0 | 1 |
    //     matrix mask|null wipe|null feather alpha blur 2
    // A motion given its resting box (#37): 0 draws nothing, 1 draws it as
    // it is, 2 moves it by a change of coordinates. `matrix` is the pose in
    // the box's own space (offsets, pivot and the box-relative ones in its
    // units, along its axes), `mask` the box to clip to before it, `wipe`
    // the part of the box shown after it (widened by a feather, given in
    // canvas units and turned into the box's by `unitscale`). `alpha` and
    // `blur` are what still needs a layer; at 1 and 0 none is opened.
    reg(interp, ctx, ".motionpose", |i, ctx| {
        let us = i.pop_f64()?;
        let b = match i.pop_value()? {
            Value::Array(a) if a.len() == 4 => {
                a.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>()
            }
            _ => None,
        };
        let Some(&[x, y, w, h]) = b.as_deref() else {
            return fail(ctx, PsError::Typecheck, "a motion's box is [x y w h]");
        };
        let what = i.pop_value()?;
        let u = i.pop_f64()?;
        let pose = pose_of(ctx, &what, u)?;
        if pose.absent() {
            i.push_int(0);
            return Ok(());
        }
        if pose.at_rest() {
            i.push_int(1);
            return Ok(());
        }
        let bx = [x, y, w, h];
        let nums = |v: &[f64]| Value::Array(v.iter().map(|n| Value::Real(*n)).collect());
        // The feather as a layer's wipe takes it, in canvas units; the
        // widening is in the box's own units.
        let wiped = pose.wipe != [0.0, 0.0, 1.0, 1.0];
        let feather = if wiped { pose.feather } else { 0.0 };
        // The rectangle is drawn under the pose, which scales it; the
        // feather stays in canvas units, so the padding grows as it shrinks.
        let pad = |s: f64| {
            let k = us * s.abs().max(1e-3);
            if k.is_finite() && k > 1e-9 {
                feather / k
            } else {
                0.0
            }
        };
        let fu = [pad(pose.sx), pad(pose.sy)];
        i.push_value(&nums(&pose.user_matrix(bx)))?;
        i.push_value(&if pose.mask { nums(&bx) } else { Value::Null })?;
        i.push_value(&pose.wipe_rect(bx, fu).map_or(Value::Null, |r| nums(&r)))?;
        i.push_real(feather);
        i.push_real(pose.alpha);
        i.push_real(pose.blur);
        i.push_int(2);
        Ok(())
    });
    // u /name|dict .motionvector -> 0 | 1 | u /name|dict 3 |
    //     dx dy alpha blur 2
    // A `/Vector` motion without a box (#37): 0 draws nothing, 1 draws it
    // as it is, 3 is a pose that needs the drawing's box (a scale, a turn,
    // a relative offset, a mask or a wipe), placed as a layer as always;
    // 2 is an offset only, in device pixels (canvas units along the
    // canvas's axes, as a placed layer moves), for `idtransform` and a
    // change of coordinates, with the opacity and blur that still need a
    // layer at rest.
    reg(interp, ctx, ".motionvector", |i, ctx| {
        let what = i.pop_value()?;
        let u = i.pop_f64()?;
        let pose = pose_of(ctx, &what, u)?;
        if pose.absent() {
            i.push_int(0);
        } else if pose.at_rest() {
            i.push_int(1);
        } else if !pose.offset_only() {
            i.push_real(u);
            i.push_value(&what)?;
            i.push_int(3);
        } else {
            let px = ctx.borrow().px_scale;
            i.push_real(pose.dx * px);
            i.push_real(-pose.dy * px);
            i.push_real(pose.alpha);
            i.push_real(pose.blur);
            i.push_int(2);
        }
        Ok(())
    });
    // .motiondepth -> [layers soft pending poses text gsaves groups fades
    //                 scopes views drawings comps runs]   how deep the stacks a body
    // can leave open are, taken before it begins: `.motionunwind` goes back
    // to it when the body fails inside a `stopped` (#37), in a motion, a
    // time word or a layer word (#692), or a component word (#839: `comps`,
    // the components open, and `runs`, the files loading). `drawings`
    // (cachedlayer's) is for `.cacheabort`.
    reg(interp, ctx, ".motiondepth", |i, ctx| {
        let d = {
            let c = ctx.borrow();
            [
                c.layers.len(),
                c.soft.len(),
                c.pending.len(),
                c.poses.len(),
                i.shown_text_count(),
                i.gsave_depth(),
                crate::groups::groups_open(i),
                c.fades.len(),
                c.scopes_open(),
                c.views.len(),
                c.layer_cache.drawing.len(),
                c.comps.len(),
                c.lib_runs as usize,
            ]
        };
        i.push_value(&Value::Array(
            d.iter().map(|n| Value::Int(*n as i64)).collect(),
        ))
    });
    // [depths] .motionunwind -> n   end what the failed body and the
    // motion left open since `.motiondepth`: the poses, the soft clips and
    // the pending effects with their masks, the time scopes, views and
    // components, and the layers, thrown away (the canvas under them is current again,
    // and the text drawn on them is not on the frame). After
    // `.motiongroups`, before `.motiongsaves`.
    reg(interp, ctx, ".motionunwind", |i, ctx| {
        let Some(
            [
                layers,
                soft,
                pending,
                poses,
                text,
                _,
                _,
                fades,
                scopes,
                views,
                _,
                comps,
                runs,
            ],
        ) = depths(i)?
        else {
            return fail(
                ctx,
                PsError::Typecheck,
                ".motionunwind takes .motiondepth's array",
            );
        };
        {
            let mut c = ctx.borrow_mut();
            c.poses.truncate(poses);
            c.fades.truncate(fades);
            c.truncate_scopes(scopes);
            c.views.truncate(views);
            c.comps.truncate(comps);
            c.lib_runs = c.lib_runs.min(runs as u32);
            c.rim = None;
            while c.soft.len() > soft {
                if let Some(m) = c.soft.pop().and_then(|s| s.mask) {
                    c.recycle_mask(m);
                }
            }
            while c.pending.len() > pending {
                if let Some(m) = c.pending.pop().and_then(|e| e.clip) {
                    c.recycle_mask(m);
                }
            }
        }
        let (w, h) = i.canvas_size();
        let mut dropped = false;
        while ctx.borrow().layers.len() > layers {
            let Some(below) = ctx.borrow_mut().layers.pop() else {
                break;
            };
            let layer = i.swap_canvas(below).map_err(|_| PsError::Rangecheck)?;
            put_spare(ctx, layer, [0, 0, w as usize, h as usize]);
            dropped = true;
        }
        // The text drawn since the outermost layer thrown away began; what
        // the body drew on the page before it stays.
        let from = ctx
            .borrow()
            .layer_text
            .get(layers)
            .copied()
            .unwrap_or(text)
            .max(text);
        let to = i.shown_text_count();
        if dropped && to > from {
            let moves = &mut ctx.borrow_mut().text_moves;
            if moves.len() < MAX_TEXT_MOVES {
                moves.push(TextMove {
                    from,
                    to,
                    m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
                    gone: true,
                });
            }
        }
        Ok(())
    });
    // [depths] .motiongroups -> n   how many transparency groups the body
    // left open, for `endgroup`: first, while the layer they composite
    // onto is still current, so their painting goes with it.
    reg(interp, ctx, ".motiongroups", |i, ctx| {
        let Some(d) = depths(i)? else {
            return fail(
                ctx,
                PsError::Typecheck,
                ".motiongroups takes .motiondepth's array",
            );
        };
        i.push_int(crate::groups::groups_open(i).saturating_sub(d[6]) as i64);
        Ok(())
    });
    // [depths] .motiongsaves -> n   how many `grestore`s take the graphics
    // state back to where the motion began.
    reg(interp, ctx, ".motiongsaves", |i, ctx| {
        let Some(d) = depths(i)? else {
            return fail(
                ctx,
                PsError::Typecheck,
                ".motiongsaves takes .motiondepth's array",
            );
        };
        i.push_int(i.gsave_depth().saturating_sub(d[5]) as i64);
        Ok(())
    });
    // .motionclipbegin -> bool, with the clip as the current path in
    // device space (`.motionclip` in pkmotion), when a clip is set. A clip
    // that reads as an upright box on whole pixels may be the placed
    // layer's bounds (#233): a layer is open to paint pixels on its rim
    // through (its corners and the middle of each edge, eight 1x1 boxes in
    // one array, four numbers each, for `rectfill` one by one), and true;
    // `.motionrimend` decides. Any other clip: false, and the
    // layer is placed as it always was. PSCat reports a clip that is not
    // all rectangles as the outline of its coverage, which can be a box on
    // whole pixels with a soft rim: only a fully covered rim is a hard box.
    reg(interp, ctx, ".motionclipbegin", |i, ctx| {
        let (w, h) = i.canvas_size();
        let path = i.current_path()?;
        let whole = |v: f64| (v - v.round()).abs() < 1e-6;
        let Some(r) = upright_rect(&path).filter(|r| r.iter().all(|v| whole(*v))) else {
            i.push_bool(false);
            return Ok(());
        };
        let r = r.map(f64::round);
        let r = [
            r[0].max(0.0),
            r[1].max(0.0),
            r[2].min(f64::from(w)),
            r[3].min(f64::from(h)),
        ];
        if r[2] <= r[0] || r[3] <= r[1] || r == [0.0, 0.0, f64::from(w), f64::from(h)] {
            // Nothing shows, or nothing is clipped away: as it was.
            i.push_bool(false);
            return Ok(());
        }
        if ctx.borrow().poses.is_empty() {
            return fail(ctx, PsError::Rangecheck, "a motion's clip without a motion");
        }
        begin_layer(i, ctx, MOVING, MOVING_EXAMPLE)?;
        // Its corners and the middle of each edge: a fractional edge is
        // partly covered all along, a hard one nowhere.
        let [x0, y0, x1, y1] = r;
        let (mx, my) = (((x0 + x1) / 2.0).floor(), ((y0 + y1) / 2.0).floor());
        let probes: Vec<f64> = [
            (x0, y0),
            (x1 - 1.0, y0),
            (x0, y1 - 1.0),
            (x1 - 1.0, y1 - 1.0),
            (mx, y0),
            (mx, y1 - 1.0),
            (x0, my),
            (x1 - 1.0, my),
        ]
        .iter()
        .flat_map(|&(x, y)| [x, y, 1.0, 1.0])
        .collect();
        i.push_numbers(&probes);
        ctx.borrow_mut().rim = Some(r.map(|v| v as usize));
        i.push_bool(true);
        Ok(())
    });
    // .motionrimend: close the layer `.motionclipbegin` opened for a box's
    // rim; when every probed pixel is fully covered, the box holds the open
    // motion's placed layer.
    reg(interp, ctx, ".motionrimend", |i, ctx| {
        let rim = ctx.borrow_mut().rim.take();
        let (Some(below), Some([x0, y0, x1, y1])) = (ctx.borrow_mut().layers.pop(), rim) else {
            return fail(ctx, PsError::Rangecheck, ".motionrimend without a rim");
        };
        let mut page = i.swap_canvas(below).map_err(|_| PsError::Rangecheck)?;
        let w = page.width() as usize;
        let px = page.premultiplied_rgba8_mut();
        let (mx, my) = ((x0 + x1) / 2, (y0 + y1) / 2);
        let probes = [
            (x0, y0),
            (x1 - 1, y0),
            (x0, y1 - 1),
            (x1 - 1, y1 - 1),
            (mx, y0),
            (mx, y1 - 1),
            (x0, my),
            (x1 - 1, my),
        ];
        let covered = probes.iter().all(|&(x, y)| px[(y * w + x) * 4 + 3] == 255);
        // Only the probes were painted: clear them, so the spare needs no
        // clearing when it is next used.
        for &(x, y) in &probes {
            px[(y * w + x) * 4..(y * w + x) * 4 + 4].fill(0);
        }
        put_spare(ctx, page, [0, 0, 0, 0]);
        if covered && let Some(top) = ctx.borrow_mut().poses.last_mut() {
            top.1 = Some([x0, y0, x1, y1]);
        }
        Ok(())
    });
    // .textmovesforget: PSCat's text record is about to be erased
    // (`erasepage` in the prelude), or was by a new page device
    // (`setpagedevice`, #596): forget where motions moved it.
    // An open motion's body draws from the record's start again.
    reg(interp, ctx, ".textmovesforget", |_, ctx| {
        let mut c = ctx.borrow_mut();
        c.text_moves.clear();
        c.poses.iter_mut().for_each(|p| p.2 = 0);
        Ok(())
    });
    // .hittag -> bool: whether `hitregion` (the prelude's, over PSCat's)
    // may tag the current path now (#78). PSCat keeps a region where the
    // path is in device space; while a motion moves its body's layer, or a
    // plane projects the painting, the picture shows elsewhere, so nothing
    // is tagged (a motion at rest opens no layer, and tags as usual). Nor
    // in a persistent movie's scene, which runs once a tick, not once a
    // frame: its regions would pile up over the ticks a frame catches up
    // on, and be gone from a second frame at the same tick (its overlay,
    // run each frame, tags). Every try is counted, so a `cachedlayer` body
    // that tries is not kept.
    reg(interp, ctx, ".hittag", |i, ctx| {
        let mut c = ctx.borrow_mut();
        let placed = c.poses.is_empty()
            && c.planes.is_empty()
            && !matches!(c.canvas, crate::ctx::Canvas::Kept);
        // Counted even when refused: a `cachedlayer` first drawn inside a
        // moving motion must not be kept, or at rest it would tag nothing.
        c.hit_tags += 1;
        // A component's too: a button is there to be pressed.
        c.silent.note_host();
        drop(c);
        i.push_bool(placed);
        Ok(())
    });
    reg(interp, ctx, ".motionend", |i, ctx| {
        let Some((pose, held, shown)) = ctx.borrow_mut().poses.pop() else {
            return fail(
                ctx,
                PsError::Rangecheck,
                "a motion ended without having begun",
            );
        };
        refuse_unclosed_inside(i, ctx, "a motion's body")?;
        let px = ctx.borrow().px_scale;
        let (w, h) = i.canvas_size();
        let (w, h) = (w as usize, h as usize);
        // What was painted, before any blur spreads it: the motion's box.
        let rest = raster::painted_box(i.canvas_premultiplied_rgba8(), w, h);
        // Outside this the layer is transparent: what was painted, and as
        // far as the blur spread it.
        let mut dirty = rest.map_or([0, 0, 0, 0], |(x0, y0, x1, y1)| [x0, y0, x1, y1]);
        if pose.blur > 0.0 && rest.is_some() {
            with_canvas_pixels(i, ctx, |p, w, h, scratch| {
                dirty = raster::blur_within(p, w, h, pose.blur * px, scratch, dirty);
            })?;
        }
        let Some(mut below) = ctx.borrow_mut().layers.pop() else {
            return fail(ctx, PsError::Rangecheck, "a motion's layer is missing");
        };
        if let Some((x0, y0, x1, y1)) = rest {
            let (x0, y0, x1, y1) = (x0 as f64, y0 as f64, x1 as f64, y1 as f64);
            let (bw, bh) = (x1 - x0, y1 - y0);
            // Pixels run y down; poses are y up.
            let (pvx, pvy) = (x0 + pose.pivot.0 * bw, y1 - pose.pivot.1 * bh);
            let (ox, oy) = (
                pose.dx * px + pose.dxrel * bw,
                -(pose.dy * px) - pose.dyrel * bh,
            );
            let (sin, cos) = pose.rot.to_radians().sin_cos();
            let m = [cos * pose.sx, -sin * pose.sx, sin * pose.sy, cos * pose.sy];
            // Room for the blur's fringe around the box (#418).
            let reach = raster::motion_reach(pose.blur * px, w, h);
            let wiped = pose.wipe != [0.0, 0.0, 1.0, 1.0];
            // A feathered wipe (#32) spreads its edges over the box widened
            // by the feather, so the fade is wholly outside the drawing at
            // 0 and at 1: the drawing is gone at the start and whole at
            // the end, as at rest.
            // Canvas units, scaled with a placed component as `softclip`'s.
            let feather = if wiped {
                pose.feather * px * ctx.borrow().unit_scale()
            } else {
                0.0
            };
            let src = if wiped && feather > 0.0 {
                let g = feather / 2.0;
                let (fw, fh) = (bw + feather, bh + feather);
                (
                    x0 - g + pose.wipe[0] * fw,
                    y1 + g - pose.wipe[3] * fh,
                    x0 - g + pose.wipe[2] * fw,
                    y1 + g - pose.wipe[1] * fh,
                )
            } else if wiped {
                (
                    x0 + pose.wipe[0] * bw,
                    y1 - pose.wipe[3] * bh,
                    x0 + pose.wipe[2] * bw,
                    y1 - pose.wipe[1] * bh,
                )
            } else {
                (x0 - reach, y0 - reach, x1 + reach, y1 + reach)
            };
            let mut clip = if pose.mask {
                (x0, y0, x1, y1)
            } else {
                (0.0, 0.0, w as f64, h as f64)
            };
            // The box the motion began in holds the placed layer (#233).
            if let Some(b) = held {
                let b = b.map(|v| v as f64);
                clip = (
                    clip.0.max(b[0]),
                    clip.1.max(b[1]),
                    clip.2.min(b[2]),
                    clip.3.min(b[3]),
                );
            }
            let m = [
                m[0],
                m[1],
                m[2],
                m[3],
                pvx + ox - (m[0] * pvx + m[2] * pvy),
                pvy + oy - (m[1] * pvx + m[3] * pvy),
            ];
            raster::composite_placed(
                below.premultiplied_rgba8_mut(),
                i.canvas_premultiplied_rgba8(),
                w,
                h,
                &Placement {
                    m,
                    opacity: pose.alpha,
                    src,
                    clip,
                    feather,
                },
            );
            // The text the body drew is where the layer put it (#447).
            let to = i.shown_text_count();
            let moves = &mut ctx.borrow_mut().text_moves;
            if to > shown && moves.len() < MAX_TEXT_MOVES {
                moves.push(TextMove {
                    from: shown,
                    to,
                    m,
                    gone: false,
                });
            }
        }
        let layer = i.swap_canvas(below).map_err(|_| PsError::Rangecheck)?;
        put_spare(ctx, layer, dirty);
        Ok(())
    });
    // -  motionnames  array     the built-in motions, for a catalogue.
    reg(interp, ctx, "motionnames", |i, _| {
        i.push_value(&Value::Array(
            motion::MOTIONS
                .iter()
                .map(|m| Value::Name(m.name.into()))
                .collect(),
        ))?;
        Ok(())
    });
    // /name .motionkind -> bool   true for an emphasis.
    reg(interp, ctx, ".motionemphasis", |i, _| {
        let n = i.pop_name()?;
        i.push_bool(motion::find(&n).is_some_and(|m| m.kind == Kind::Emphasis));
        Ok(())
    });

    // --- values -------------------------------------------------------------
    reg(interp, ctx, "smoothkeys", |i, ctx| {
        let Value::Array(items) = i.pop_value()? else {
            return fail(ctx, PsError::Typecheck, "smoothkeys takes [t v t v ...]");
        };
        let t = ctx.borrow().scope().t;
        match smooth_keys(&items, t) {
            Ok(v) => {
                i.push_value(&v)?;
                Ok(())
            }
            Err(e) => fail(ctx, PsError::Rangecheck, e),
        }
    });

    // array x valueat -> v    the array read at a fractional index.
    reg(interp, ctx, "valueat", |i, ctx| {
        let x = i.pop_f64()?;
        let Value::Array(a) = i.pop_value()? else {
            return fail(
                ctx,
                PsError::Typecheck,
                "valueat takes an array and an index: table 22.4 valueat",
            );
        };
        if a.is_empty() {
            return fail(ctx, PsError::Rangecheck, "valueat: the array is empty");
        }
        let x = x.clamp(0.0, (a.len() - 1) as f64);
        let k = (x.floor() as usize).min(a.len().saturating_sub(2));
        let v = if a.len() == 1 {
            Some(a[0].clone())
        } else {
            crate::ops::lerp_value(&a[k], &a[k + 1], x - k as f64)
        };
        match v {
            Some(v) => {
                i.push_value(&v)?;
                Ok(())
            }
            None => fail(
                ctx,
                PsError::Typecheck,
                "valueat: elements must be numbers, or arrays of numbers of one length",
            ),
        }
    });

    // --- text ---------------------------------------------------------------
    reg(interp, ctx, "strcat", |i, _| {
        let b = i.pop_string()?;
        let mut a = i.pop_string()?;
        a.extend_from_slice(&b);
        i.push_string(&a);
        Ok(())
    });
    // (str) charcount -> n          characters of UTF-8 text (see `char_offsets`)
    reg(interp, ctx, "charcount", |i, _| {
        let s = i.pop_string()?;
        i.push_int(char_offsets(&s, true).len() as i64 - 1);
        Ok(())
    });
    // (str) utf8 .charoffsets -> [0 ... length]   where each character starts,
    // read as UTF-8 or as bytes
    reg(interp, ctx, ".charoffsets", |i, _| {
        let utf8 = i.pop_bool()?;
        let s = i.pop_string()?;
        let starts = char_offsets(&s, utf8);
        crate::ops::room(i, 0, starts.len().saturating_mul(CHAR_START))?;
        i.push_value(&Value::Array(
            starts.into_iter().map(|k| Value::Int(k as i64)).collect(),
        ))?;
        Ok(())
    });
    reg(interp, ctx, "fmtnum", |i, _| {
        let d = i.pop_int()?;
        let v = i.pop_f64()?;
        i.push_string(format_number(v, d, true).as_bytes());
        Ok(())
    });
    reg(interp, ctx, "fmtshort", |i, _| {
        let d = i.pop_int()?;
        let v = i.pop_f64()?;
        i.push_string(format_short(v, d).as_bytes());
        Ok(())
    });
    reg(interp, ctx, "fmtfixed", |i, _| {
        let d = i.pop_int()?;
        let v = i.pop_f64()?;
        i.push_string(format_number(v, d, false).as_bytes());
        Ok(())
    });
    reg(interp, ctx, "splitwords", |i, _| {
        let s = i.pop_string()?;
        let words = || {
            s.split(|b| *b == b' ' || *b == b'\t' || *b == b'\n')
                .filter(|w| !w.is_empty())
        };
        crate::ops::room(i, 0, words().count().saturating_mul(TEXT_ITEM))?;
        i.push_value(&Value::Array(
            words().map(|w| Value::String(w.to_vec())).collect(),
        ))?;
        Ok(())
    });
    reg(interp, ctx, "splitlines", |i, _| {
        let s = i.pop_string()?;
        let ends = s.iter().filter(|b| **b == b'\n').count();
        crate::ops::room(i, 0, (ends + 1).saturating_mul(TEXT_ITEM))?;
        let mut lines: Vec<&[u8]> = s.split(|b| *b == b'\n').collect();
        if lines.last().is_some_and(|l| l.is_empty()) && lines.len() > 1 {
            lines.pop();
        }
        i.push_value(&Value::Array(
            lines
                .into_iter()
                .map(|l| Value::String(l.to_vec()))
                .collect(),
        ))?;
        Ok(())
    });

    // --- code ---------------------------------------------------------------
    // (source) /lang codetokens -> [ [ (text) /kind ... ] per line ]
    reg(interp, ctx, "codetokens", |i, ctx| {
        let lang = i.pop_name()?;
        let src = split_text(&i.pop_string()?);
        let Some(lang) = code::Lang::from_name(&lang) else {
            return fail(
                ctx,
                PsError::Rangecheck,
                format!("unknown language /{lang}. Known: {}", code::LANG_NAMES),
            );
        };
        let lines = code::tokenize(&src, lang)
            .into_iter()
            .map(|line| {
                Value::Array(
                    line.into_iter()
                        .flat_map(|(text, kind)| {
                            [Value::String(text.into_bytes()), Value::Name(kind.into())]
                        })
                        .collect(),
                )
            })
            .collect();
        i.push_value(&Value::Array(lines))?;
        Ok(())
    });
    // (old) (new) difflines -> [ [ /same|/del|/add (line) oldindex newindex ] ... ]
    reg(interp, ctx, "difflines", |i, ctx| {
        let new = split_text(&i.pop_string()?);
        let old = split_text(&i.pop_string()?);
        // The comparison's work, against the step and time budgets, before
        // it is done.
        let cells = (old.lines().count() as u64).saturating_mul(new.lines().count() as u64);
        i.check_limits(cells.min(code::MAX_DIFF_CELLS) / 64 + 1)?;
        let rows = match code::diff_lines(&old, &new) {
            Ok(rows) => rows,
            Err(e) => return fail(ctx, PsError::Limitcheck, e.to_string()),
        };
        let rows = rows
            .into_iter()
            .map(|r| {
                Value::Array(vec![
                    Value::Name(r.kind.into()),
                    Value::String(r.text.into_bytes()),
                    Value::Int(r.old),
                    Value::Int(r.new),
                ])
            })
            .collect();
        i.push_value(&Value::Array(rows))?;
        Ok(())
    });

    // --- charts -------------------------------------------------------------
    reg(interp, ctx, "niceticks", |i, _| {
        let (n, hi, lo) = (i.pop_f64()?, i.pop_f64()?, i.pop_f64()?);
        i.push_numbers(&nice_ticks(lo, hi, n));
        Ok(())
    });
    // lo hi n fadeticks -> [ v alpha v alpha ... ]
    reg(interp, ctx, "fadeticks", |i, _| {
        let (n, hi, lo) = (i.pop_f64()?, i.pop_f64()?, i.pop_f64()?);
        let flat: Vec<f64> = fade_ticks(lo, hi, n)
            .into_iter()
            .flat_map(|(v, a)| [v, a])
            .collect();
        i.push_numbers(&flat);
        Ok(())
    });
    // [v ...] box [lo hi] seriespoints -> [x0 y0 x1 y1 ...]
    reg(interp, ctx, "seriespoints", |i, ctx| {
        let range = i.pop_numbers()?;
        let bx = i.pop_numbers()?;
        let values = i.pop_numbers()?;
        if range.len() != 2 || bx.len() != 4 || values.is_empty() {
            return fail(
                ctx,
                PsError::Rangecheck,
                "seriespoints takes values, a box and a range: [3 1 4] [0 0 200 50] [0 5] seriespoints",
            );
        }
        let pts = series_points(&values, [bx[0], bx[1], bx[2], bx[3]], range[0], range[1]);
        i.push_numbers(&pts);
        Ok(())
    });
    // [v ...] ranks -> [rank ...]   0 for the largest; ties in input order.
    reg(interp, ctx, "ranks", |i, _| {
        let v = i.pop_numbers()?;
        let mut order: Vec<usize> = (0..v.len()).collect();
        order.sort_by(|a, b| {
            v[*b]
                .partial_cmp(&v[*a])
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let mut rank = vec![0.0; v.len()];
        for (r, k) in order.into_iter().enumerate() {
            rank[k] = r as f64;
        }
        i.push_numbers(&rank);
        Ok(())
    });

    reg(interp, ctx, "zeropad", |i, _| {
        let width = i.pop_int()?.clamp(0, 32) as usize;
        let v = i.pop_f64()?.round() as i64;
        i.push_string(format!("{v:0width$}").as_bytes());
        Ok(())
    });
    // seconds | (H:MM[:SS[.fff]]) parseclock -> seconds
    reg(interp, ctx, "parseclock", |i, ctx| {
        match i.pop_value()? {
            Value::String(s) => match parse_clock(&String::from_utf8_lossy(&s)) {
                Some(secs) => i.push_real(secs),
                None => {
                    return fail(
                        ctx,
                        PsError::Rangecheck,
                        format!(
                            "parseclock: ({}) is not a time of day. Write (HH:MM), (HH:MM:SS) or (HH:MM:SS.fff), or give seconds since midnight",
                            String::from_utf8_lossy(&s)
                        ),
                    );
                }
            },
            v => match v.as_f64() {
                Some(x) => i.push_real(x),
                None => return Err(PsError::Typecheck),
            },
        }
        Ok(())
    });
    // seconds clockparts -> hours minutes seconds fraction
    reg(interp, ctx, "clockparts", |i, _| {
        let t = i.pop_f64()?.rem_euclid(86400.0);
        let whole = t.floor();
        let n = whole as i64;
        i.push_int(n / 3600);
        i.push_int(n / 60 % 60);
        i.push_int(n % 60);
        i.push_real(t - whole);
        Ok(())
    });
    // seconds fmtday -> (HH:MM:SS), the time of day on the 24 hour clock
    reg(interp, ctx, "fmtday", |i, _| {
        let n = i.pop_f64()?.rem_euclid(86400.0).floor() as i64;
        let text = format!("{:02}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60);
        i.push_string(text.as_bytes());
        Ok(())
    });
    reg(interp, ctx, "fmtclock", |i, _| {
        let secs = i.pop_f64()?.max(0.0).floor() as i64;
        let text = if secs >= 3600 {
            format!("{}:{:02}:{:02}", secs / 3600, secs / 60 % 60, secs % 60)
        } else {
            format!("{:02}:{:02}", secs / 60, secs % 60)
        };
        i.push_string(text.as_bytes());
        Ok(())
    });

    // --- paths --------------------------------------------------------------
    // u anchor straightenpath: unbend the current path, keeping its length.
    reg(interp, ctx, "straightenpath", |i, ctx| {
        let (anchor, u) = (i.pop_f64()?, i.pop_f64()?);
        let polys = flat_path(i, ctx)?;
        let mut out = Vec::new();
        for poly in &polys {
            let pts = straighten(poly, u, anchor);
            for (k, p) in pts.iter().enumerate() {
                out.push(if k == 0 {
                    PathSegment::MoveTo(p.0, p.1)
                } else {
                    PathSegment::LineTo(p.0, p.1)
                });
            }
        }
        i.set_current_path(&out)
    });
    reg(interp, ctx, "taperpath", |i, ctx| {
        let widths = i.pop_numbers()?;
        if widths.is_empty() {
            return fail(
                ctx,
                PsError::Rangecheck,
                "taperpath takes the widths along the stroke: [0 8 0] taperpath fill",
            );
        }
        let runs = cuts(flat_path(i, ctx)?, widths.len());
        let points = runs.iter().fold(0usize, |n, r| n.saturating_add(r.len));
        crate::ops::room_for(i, points, TAPER_POINT)?;
        i.set_current_path(&taper(&runs, &widths))
    });
}

/// A time of day as seconds since midnight: `H:MM`, `H:MM:SS` or
/// `H:MM:SS.fff`. Hours 0..=24 (24:00:00 is allowed), minutes and seconds
/// below 60.
fn parse_clock(text: &str) -> Option<f64> {
    let mut parts = text.trim().split(':');
    let h: u32 = parts.next()?.trim().parse().ok()?;
    let m: u32 = parts.next()?.trim().parse().ok()?;
    let s: f64 = match parts.next() {
        Some(s) => s.trim().parse().ok()?,
        None => 0.0,
    };
    if parts.next().is_some() || h > 24 || m > 59 || !(0.0..60.0).contains(&s) {
        return None;
    }
    Some(f64::from(h) * 3600.0 + f64::from(m) * 60.0 + s)
}

/// Who opens a layer for a moving motion, and an example, for an error.
const MOVING: &str = "a motion while it moves (`enters`, `entering`, `leaving`, `emphasized`, ...)";
const MOVING_EXAMPLE: &str = "`t /rise { << /Alpha 0.5 >> begingroup ... endgroup } enters`";

/// The box (x0, y0, x1, y1) of `path` when it is one upright rectangle,
/// with zero area for an empty clip (a lone moveto, a flat box); `None`
/// for any other shape (rotated, curved, several subpaths).
fn upright_rect(path: &[PathSegment]) -> Option<[f64; 4]> {
    let mut pts: Vec<(f64, f64)> = Vec::with_capacity(5);
    let mut moves = 0;
    for s in path {
        match *s {
            PathSegment::MoveTo(x, y) => {
                moves += 1;
                pts.push((x, y));
            }
            PathSegment::LineTo(x, y) => pts.push((x, y)),
            PathSegment::CurveTo(..) => return None,
            PathSegment::Close => {}
        }
    }
    if moves != 1 || !matches!(path.first(), Some(PathSegment::MoveTo(..))) {
        return None;
    }
    let b = pts.iter().fold(
        [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ],
        |b, &(x, y)| [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)],
    );
    if b[2] <= b[0] || b[3] <= b[1] {
        // A lone point or a flat box: nothing is inside.
        return Some([b[0], b[1], b[0], b[1]]);
    }
    if pts.len() == 5 && pts[4] == pts[0] {
        pts.pop();
    }
    let near = |a: f64, v: f64| (a - v).abs() < 1e-6;
    let corner =
        |&(x, y): &(f64, f64)| (near(x, b[0]) || near(x, b[2])) && (near(y, b[1]) || near(y, b[3]));
    let upright = (0..pts.len()).all(|k| {
        let (p, q) = (pts[k], pts[(k + 1) % pts.len()]);
        near(p.0, q.0) != near(p.1, q.1)
    });
    (pts.len() == 4 && pts.iter().all(corner) && upright).then_some(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fade_ticks_is_bounded_whatever_it_is_asked() {
        // A trillion ticks asked for, or a range far from zero: a few
        // hundred at most, at once.
        assert!(fade_ticks(0.0, 100.0, 1.0e12).len() <= 800);
        assert!(!fade_ticks(1.0e300, 1.0e300 + 1.0e290, 5.0).is_empty());
        assert_eq!(fade_ticks(1.0e18, 1.0e18 + 10.0, 5.0).len(), 1);
    }

    #[test]
    fn times_of_day_parse() {
        assert_eq!(parse_clock("12:34:56"), Some(45296.0));
        assert_eq!(parse_clock("7:05"), Some(25500.0));
        assert_eq!(parse_clock("23:59:59.5"), Some(86399.5));
        assert_eq!(parse_clock("25:00"), None);
        assert_eq!(parse_clock("12:60"), None);
        assert_eq!(parse_clock("noon"), None);
        assert_eq!(parse_clock("1:2:3:4"), None);
    }

    #[test]
    fn straightening_keeps_length_and_the_anchor() {
        // A quarter circle of radius 10, from (10, 0) up to (0, 10).
        let pts: Vec<(f64, f64)> = (0..=90)
            .map(|d| {
                let a = f64::from(d).to_radians();
                (10.0 * a.cos(), 10.0 * a.sin())
            })
            .collect();
        let poly = pathmath::Poly {
            points: pts.clone(),
            closed: false,
        };
        let len = |p: &[(f64, f64)]| -> f64 {
            p.windows(2)
                .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
                .sum()
        };
        assert_eq!(straighten(&poly, 0.0, 0.0).len(), pts.len());
        for (a, b) in straighten(&poly, 0.0, 0.3).iter().zip(&pts) {
            assert!((a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9);
        }
        let flat = straighten(&poly, 1.0, 0.0);
        assert!((len(&flat) - len(&pts)).abs() < 1e-9);
        // Anchored at its start, heading up: a vertical line from (10, 0).
        let end = flat[flat.len() - 1];
        assert!(
            (end.0 - 10.0).abs() < 0.2 && (end.1 - len(&pts)).abs() < 0.1,
            "{end:?}"
        );
        let half = straighten(&poly, 0.5, 0.5);
        assert!((len(&half) - len(&pts)).abs() < 1e-9);
        let mid = half[45];
        assert!((mid.0 - pts[45].0).abs() < 1e-6 && (mid.1 - pts[45].1).abs() < 1e-6);
    }

    #[test]
    fn numbers_format() {
        assert_eq!(format_number(1234567.891, 1, true), "1,234,567.9");
        assert_eq!(format_number(1234567.891, 0, false), "1234568");
        assert_eq!(format_number(-0.004, 2, true), "0.00");
        assert_eq!(format_number(-12.5, 1, true), "-12.5");
        assert_eq!(format_number(999.0, 0, true), "999");
        assert_eq!(format_number(1000.0, 0, true), "1,000");
    }

    #[test]
    fn short_numbers_scale_and_carry() {
        assert_eq!(format_short(950.0, 0), "950");
        assert_eq!(format_short(12_400.0, 1), "12.4k");
        assert_eq!(format_short(999.96, 1), "1.0k");
        assert_eq!(format_short(999_960.0, 1), "1.0M");
        assert_eq!(format_short(3_210_000.0, 2), "3.21M");
        assert_eq!(format_short(-4_500.0, 1), "-4.5k");
        assert_eq!(format_short(2.5e12, 1), "2.5T");
        assert_eq!(format_short(0.42, 2), "0.42");
    }

    #[test]
    fn fading_ticks_keep_shared_ticks_and_swap_the_rest_smoothly() {
        // Exactly on a step: one set, fully shown.
        let t = fade_ticks(0.0, 100.0, 5.0);
        assert!(t.iter().all(|(_, a)| *a == 1.0), "{t:?}");
        assert_eq!(
            t.iter().map(|p| p.0).collect::<Vec<_>>(),
            nice_ticks(0.0, 100.0, 5.0)
        );
        // Half way (on a log scale) between steps 20 and 50: 40 fades, 50 fades in, 0 and 100 stay.
        let raw = (20.0f64 * 50.0).sqrt();
        let t = fade_ticks(0.0, raw * 5.0, 5.0);
        let a = |v: f64| {
            t.iter()
                .find(|p| (p.0 - v).abs() < 1e-9)
                .map_or(0.0, |p| p.1)
        };
        assert_eq!(a(0.0), 1.0);
        assert_eq!(a(100.0), 1.0);
        assert!(
            (a(40.0) - 0.5).abs() < 1e-9 && (a(50.0) - 0.5).abs() < 1e-9,
            "{t:?}"
        );
        // Small moves of the range change the opacities a little (a tick
        // entering at the edge aside), never a tick's place.
        let mut last = fade_ticks(0.0, 60.0, 5.0);
        for k in 1..200 {
            let hi = 60.0 + k as f64 * 0.5;
            let now = fade_ticks(0.0, hi, 5.0);
            for (v, a) in now.iter().filter(|p| p.0 <= hi - 0.5) {
                let before = last
                    .iter()
                    .find(|p| (p.0 - v).abs() < 1e-9)
                    .map_or(0.0, |p| p.1);
                assert!(
                    (a - before).abs() < 0.2,
                    "tick {v} jumped {before} -> {a} at hi {hi}"
                );
            }
            last = now;
        }
    }

    #[test]
    fn series_points_span_the_box_and_clamp() {
        let p = series_points(&[0.0, 5.0, 20.0], [10.0, 0.0, 100.0, 50.0], 0.0, 10.0);
        assert_eq!(p, vec![10.0, 0.0, 60.0, 25.0, 110.0, 50.0]);
    }

    #[test]
    fn ticks_are_round() {
        assert_eq!(
            nice_ticks(0.0, 100.0, 5.0),
            vec![0.0, 20.0, 40.0, 60.0, 80.0, 100.0]
        );
        assert_eq!(nice_ticks(0.0, 1.0, 4.0), vec![0.0, 0.25, 0.5, 0.75, 1.0]);
        let t = nice_ticks(3.0, 47.0, 5.0);
        assert_eq!(t, vec![10.0, 20.0, 30.0, 40.0]);
        assert_eq!(nice_ticks(5.0, 5.0, 4.0), vec![5.0]);
    }

    #[test]
    fn smooth_keys_pass_through_their_keys_and_rest_at_the_ends() {
        let keys = [
            Value::Int(0),
            Value::Int(0),
            Value::Int(1),
            Value::Int(10),
            Value::Int(3),
            Value::Int(4),
        ];
        let at = |t: f64| smooth_keys(&keys, t).unwrap().as_f64().unwrap();
        assert_eq!(at(-1.0), 0.0);
        assert!((at(1.0) - 10.0).abs() < 1e-9);
        assert_eq!(at(9.0), 4.0);
        // At rest at the start: barely moved after a small step.
        assert!(at(0.01) < 0.01);
        // Velocity is continuous through the middle key.
        let (a, b) = (at(1.0) - at(0.999), at(1.001) - at(1.0));
        assert!((a - b).abs() < 1e-3, "{a} {b}");
    }

    #[test]
    fn a_taper_is_one_closed_outline_per_subpath() {
        let polys = vec![pathmath::Poly {
            points: vec![(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)],
            closed: false,
        }];
        let out = taper(&cuts(polys, 3), &[0.0, 4.0, 0.0]);
        // One closed outline, widest in the middle, pointed at the ends.
        assert!(matches!(out[0], PathSegment::MoveTo(x, y) if x == 0.0 && y == 0.0));
        assert!(matches!(out.last(), Some(PathSegment::Close)));
        assert_eq!(
            out.iter()
                .filter(|s| matches!(s, PathSegment::MoveTo(..)))
                .count(),
            1
        );
        let top = out
            .iter()
            .filter_map(|s| match s {
                PathSegment::LineTo(x, y) => Some((*x, *y)),
                _ => None,
            })
            .fold((0.0, 0.0), |a, p| if p.1 > a.1 { p } else { a });
        assert!(
            (top.0 - 10.0).abs() < 1.0 && (top.1 - 2.0).abs() < 0.2,
            "{top:?}"
        );
        // A straight line of two points still tapers.
        let line = vec![pathmath::Poly {
            points: vec![(0.0, 0.0), (20.0, 0.0)],
            closed: false,
        }];
        assert!(taper(&cuts(line, 3), &[0.0, 4.0, 0.0]).len() > 20);
    }
}
