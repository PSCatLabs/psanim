//! The native half of pkink's stroke scheduler (`paintplan`, `paintkept`,
//! `paintlive`, `painttip`, `paintpen`, `paintall`) and of `capture`, in `lib/pkink.ps`).
//!
//! A plan is a list of strokes, each painted over a stretch of movie time.
//! On a persistent canvas a stroke is kept once, whole, on the step that
//! reaches its end, and until then is drawn in the overlay as far as it has
//! got; a soak is a number of passes, each kept on its own step. These
//! operators only choose: which units are due on this step, which strokes
//! are in progress and how far, where the tip is. The PostScript half runs
//! the strokes' procedures (a native operator cannot call one).

use pscat::host::{PathSegment, Value};
use pscat::{Interp, PsError};

use crate::ctx::{Canvas, step_reaching};
use crate::ops::{OpResult, Shared, fail, reg};
use crate::pathmath;

/// The most strokes a plan may hold, and the most units (a whole stroke,
/// or one pass of a soak) over all of them: the per-frame work is bounded
/// by these.
pub(crate) const MAX_STROKES: usize = 10_000;
pub(crate) const MAX_UNITS: usize = 100_000;
pub(crate) const MAX_PASSES: i64 = 1_000;

const KINDS: &[&str] = &["along", "sweep", "soak"];
const KEYS: &[&str] = &[
    "Kind", "At", "For", "Until", "Seed", "Paint", "Path", "Reveal", "Across", "Axis", "Passes",
    "Ease", "Cache", "Write", "Speed", "Lift", "Least",
];

/// Seconds the pen is off the page between two strokes of a /Write, unless
/// its /Lift says otherwise.
const LIFT: f64 = 0.05;
/// The least time a stroke of a /Write takes, unless its /Least says
/// otherwise: a frame at 25 a second, so a pen is seen to touch every dot.
const LEAST: f64 = 0.04;
/// And the least a /Least may be: a stroke takes some time.
const MOMENT: f64 = 1e-4;
/// Values of a /Write's strokes copied for one interpreter step.
const VALUES_PER_STEP: u64 = 16;
/// How long before a stroke starts `paintpen` leaves for it, at most: the
/// pen rests through a pause and then moves.
const TRAVEL: f64 = 0.35;

const ALONG: i64 = 0;
const SWEEP: i64 = 1;
const SOAK: i64 = 2;

fn is_proc(v: &Value) -> bool {
    matches!(v, Value::Other(o) if o.is_procedure())
}

/// One stroke checked and filled in: the dictionary the PostScript half
/// reads, and its times.
#[derive(Clone)]
struct Checked {
    dict: Vec<(String, Value)>,
    kind: i64,
    t0: f64,
    t1: f64,
    passes: i64,
}

/// One stroke of a /Write, as `capture` gives it.
struct Written {
    path: Value,
    length: f64,
    from: Value,
    to: Value,
    own: Vec<(String, Value)>,
}

/// The strokes of a /Write.
fn written(v: &Value) -> Result<Vec<Written>, String> {
    const HOW: &str = "it takes what `capture` leaves: newpath 0 0 moveto 90 0 lineto capture";
    let Some(items) = v.as_array() else {
        return Err(format!("is {}: {HOW}", show(v)));
    };
    if items.is_empty() {
        return Err("has no strokes: the current path was empty when `capture` took it".into());
    }
    let point = |s: &Value, key: &str| match s.get(key).and_then(Value::as_numbers) {
        Some(p) if p.len() == 2 && p.iter().all(|x| x.is_finite()) => {
            Value::Array(p.into_iter().map(Value::Real).collect())
        }
        _ => Value::Null,
    };
    items
        .iter()
        .enumerate()
        .map(|(j, s)| {
            let Value::Dict(entries) = s else {
                return Err(format!("holds {} at {j}: {HOW}", show(s)));
            };
            let path = s.get("Path").filter(|p| is_proc(p)).cloned();
            let length = s
                .get("Length")
                .and_then(Value::as_f64)
                .filter(|l| l.is_finite() && *l >= 0.0);
            let (Some(path), Some(length)) = (path, length) else {
                return Err(format!(
                    "holds a dictionary at {j} without a /Path procedure and a /Length of 0 or more: {HOW}"
                ));
            };
            Ok(Written {
                path,
                length,
                from: point(s, "First"),
                to: point(s, "Last"),
                own: entries
                    .iter()
                    .filter(|(k, _)| k.chars().next().is_some_and(char::is_lowercase))
                    .cloned()
                    .collect(),
            })
        })
        .collect()
}

/// How long the pen is up between two strokes: `s` seconds, and with `v`
/// the time the way between them takes at that speed.
#[derive(Clone, Copy)]
struct Lift {
    s: f64,
    v: Option<f64>,
}

impl Lift {
    fn read(v: Option<&Value>) -> Result<Lift, String> {
        let Some(x) = v else {
            return Ok(Lift { s: LIFT, v: None });
        };
        let ok = |s: f64| s.is_finite() && s >= 0.0;
        match (x.as_f64(), x.as_numbers().as_deref()) {
            (Some(s), _) if ok(s) => Ok(Lift { s, v: None }),
            (_, Some(&[s, v])) if ok(s) && v.is_finite() && v > 0.0 => Ok(Lift { s, v: Some(v) }),
            _ => Err(format!(
                "is {}: the seconds the pen is up between two strokes, 0 or more, or [seconds speed], which adds the time the way takes at that many units a second",
                show(x)
            )),
        }
    }

    /// From where one stroke ends to where the next starts, if both are known.
    fn between(self, from: &Value, to: &Value) -> f64 {
        let way = match (from.as_numbers().as_deref(), to.as_numbers().as_deref()) {
            (Some(&[x0, y0]), Some(&[x1, y1])) => (x1 - x0).hypot(y1 - y0),
            _ => 0.0,
        };
        self.s + self.v.map_or(0.0, |v| way / v)
    }
}

/// The time each stroke of a /Write takes at a speed.
fn at_speed(lengths: &[f64], speed: f64, least: f64) -> Vec<f64> {
    lengths.iter().map(|l| (l / speed).max(least)).collect()
}

/// The time each takes when all of them, without their lifts, fill `room`
/// seconds: at one speed, but for those too short to take a moment at it.
/// `None` when there is no room for a moment each.
fn fitted(lengths: &[f64], room: f64, least: f64) -> Option<Vec<f64>> {
    if room < least * lengths.len() as f64 {
        return None;
    }
    let mut dots = vec![false; lengths.len()];
    loop {
        let long: f64 = lengths
            .iter()
            .zip(&dots)
            .filter(|(_, d)| !**d)
            .map(|(l, _)| l)
            .sum();
        let left = room - least * dots.iter().filter(|d| **d).count() as f64;
        if long <= 0.0 {
            // Nothing but dots: an even share each.
            return Some(vec![room / lengths.len() as f64; lengths.len()]);
        }
        let speed = long / left;
        let mut more = false;
        for (d, l) in dots.iter_mut().zip(lengths) {
            if !*d && l / speed < least {
                *d = true;
                more = true;
            }
        }
        if !more {
            return Some(
                lengths
                    .iter()
                    .zip(&dots)
                    .map(|(l, d)| if *d { least } else { l / speed })
                    .collect(),
            );
        }
    }
}

/// Why a plan was not made: a mistake in it, or a limit of the program's.
#[derive(Debug)]
pub(crate) enum Stop {
    Mistake(String),
    Limit(PsError),
}

impl From<String> for Stop {
    fn from(e: String) -> Stop {
        Stop::Mistake(e)
    }
}

/// The values in `v`, itself one, and roughly the heap a copy of it takes.
fn weigh(v: &Value) -> (usize, usize) {
    let own = std::mem::size_of::<Value>();
    let all = |(n, bytes), (m, more)| (n + m, bytes + more);
    match v {
        Value::String(s) => (1, own + s.len()),
        Value::Array(items) => items.iter().map(weigh).fold((1, own), all),
        Value::Dict(entries) => entries
            .iter()
            .map(|(key, v)| {
                let (n, bytes) = weigh(v);
                (n, bytes + std::mem::size_of::<String>() + key.len())
            })
            .fold((1, own), all),
        _ => (1, own),
    }
}

/// An entry of the list, checked: one stroke, or those of a /Write, which
/// differ from the first only in what `Copies` holds.
struct Entry {
    model: Checked,
    copies: Option<Copies>,
}

struct Copies {
    strokes: Vec<Written>,
    times: Vec<f64>,
    gaps: Vec<f64>,
    /// The first one's.
    t0: f64,
    seed: i64,
}

impl Entry {
    /// Its strokes. Each of a /Write's is a copy of the whole entry, what
    /// the author keeps in it too, so `room` is asked for all of them first
    /// (#883): how many values, and the bytes they take.
    fn strokes(self, room: &mut dyn FnMut(usize, usize) -> OpResult) -> Result<Vec<Checked>, Stop> {
        let model = self.model;
        let Some(copies) = self.copies else {
            return Ok(vec![model]);
        };
        let (values, bytes) = model
            .dict
            .iter()
            .map(|(_, v)| weigh(v))
            .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let n = copies.strokes.len();
        room(values.saturating_mul(n), bytes.saturating_mul(n)).map_err(Stop::Limit)?;
        let mut t = copies.t0;
        Ok(copies
            .strokes
            .into_iter()
            .zip(copies.times)
            .enumerate()
            .map(|(j, (s, d))| {
                let mut c = model.clone();
                (c.t0, c.t1) = (t, t + d);
                t = c.t1 + copies.gaps.get(j).copied().unwrap_or(0.0);
                let mut set = |key: &str, v: Value| {
                    c.dict.retain(|(k, _)| k != key);
                    c.dict.push((key.to_string(), v));
                };
                for (key, v) in s.own {
                    set(&key, v);
                }
                set("At", Value::Real(c.t0));
                set("For", Value::Real(d));
                set("Until", Value::Real(c.t1));
                set("Seed", Value::Int(copies.seed.saturating_add(j as i64)));
                set("Path", s.path);
                set("Length", Value::Real(s.length));
                set("First", s.from);
                set("Last", s.to);
                c
            })
            .collect())
    }
}

/// Where an entry that gives no /At starts: the end of the one before it,
/// or the end of the pause between them.
struct Clock {
    t: f64,
    /// Where the pen ended the entry before, if `capture` found it.
    pen: Value,
    /// An entry, not a pause (or the start of the plan), came last: a /Write
    /// lifts the pen first.
    lift: bool,
}

/// What an entry of the list stands for: one stroke, or one for each stroke
/// of its /Write. `item` is its place in the list, `k` the index of its
/// first stroke.
fn check_entry(item: usize, k: usize, v: &Value, clock: &Clock) -> Result<Entry, String> {
    let at = |field: &str, what: &str| format!("paintplan: stroke {item}: /{field} {what}");
    let Some(write) = v.get("Write") else {
        for key in ["Speed", "Lift", "Least"] {
            if v.get(key).is_some() {
                return Err(at(
                    key,
                    "is for /Write, which has the strokes' lengths from `capture`; a /Path takes /For or /Until",
                ));
            }
        }
        return Ok(Entry {
            model: check_stroke(item, k, v, clock.t)?,
            copies: None,
        });
    };
    if let Some(Value::Name(n)) = v.get("Kind")
        && n != "along"
    {
        return Err(at(
            "Write",
            &format!("has no meaning for a /{n}: it is for an /along"),
        ));
    }
    if v.get("Path").is_some() {
        return Err(at(
            "Write",
            "and /Path are both given: give one, `capture`'s strokes or one path",
        ));
    }
    let strokes = written(write).map_err(|e| at("Write", &e))?;
    let n = strokes.len();
    if n > MAX_STROKES {
        return Err(at(
            "Write",
            &format!("has {n} strokes, more than {MAX_STROKES}"),
        ));
    }
    let lift = Lift::read(v.get("Lift")).map_err(|e| at("Lift", &e))?;
    let least = match v.get("Least") {
        None => LEAST,
        Some(x) => x
            .as_f64()
            .filter(|l| l.is_finite() && *l >= 0.0)
            .ok_or_else(|| {
                at(
                    "Least",
                    &format!(
                        "is {}: the least time a stroke takes, a dot too, in seconds, 0 or more",
                        show(x)
                    ),
                )
            })?
            .max(MOMENT),
    };
    let t0 = match v.get("At") {
        // check_stroke says what is wrong with one that is no number.
        Some(x) => x.as_f64().unwrap_or(0.0),
        None if clock.lift => clock.t + lift.between(&clock.pen, &strokes[0].from),
        None => clock.t,
    };
    let lengths: Vec<f64> = strokes.iter().map(|s| s.length).collect();
    // The lift after each stroke; the last has none.
    let gaps: Vec<f64> = strokes
        .windows(2)
        .map(|w| lift.between(&w[0].to, &w[1].from))
        .collect();
    let lifts: f64 = gaps.iter().sum();
    let span = |key: &str, d: f64| {
        fitted(&lengths, d - lifts, least).ok_or_else(|| {
            at(
                key,
                &format!(
                    "is {}: its {} lift{} ({lifts:.2} s) leave no time to draw {n} stroke{}, at {least} s each or more",
                    show(v.get(key).unwrap_or(&Value::Null)),
                    n - 1,
                    if n == 2 { "" } else { "s" },
                    if n == 1 { "" } else { "s" },
                ),
            )
        })
    };
    let times = match (v.get("Speed"), v.get("For"), v.get("Until")) {
        (Some(_), Some(_), _) => {
            return Err(at(
                "Speed",
                "and /For are both given: give one, how fast or how long",
            ));
        }
        (Some(_), _, Some(_)) => {
            return Err(at(
                "Speed",
                "and /Until are both given: give one, how fast or when it ends",
            ));
        }
        (Some(s), None, None) => match s.as_f64().filter(|s| s.is_finite() && *s > 0.0) {
            Some(speed) => at_speed(&lengths, speed, least),
            None => {
                return Err(at(
                    "Speed",
                    &format!(
                        "is {}: how far the pen goes in a second, in the path's units, more than 0",
                        show(s)
                    ),
                ));
            }
        },
        (None, None, None) => {
            return Err(at(
                "Speed",
                "is missing: how far the pen goes in a second, in the path's units (or /For or /Until, which set the speed that fits)",
            ));
        }
        // Wrong ones (both, or no time at all) are for check_stroke to say.
        (None, Some(d), None) if d.as_f64().is_some_and(|d| d.is_finite() && d > 0.0) => {
            span("For", d.as_f64().unwrap_or(1.0))?
        }
        (None, None, Some(e)) if e.as_f64().is_some_and(|e| e.is_finite() && e > t0) => {
            span("Until", e.as_f64().unwrap_or(t0 + 1.0) - t0)?
        }
        _ => vec![least; n],
    };
    // Everything the strokes share is checked once, on the entry with its
    // first stroke's path; each stroke is then a copy with its own.
    let Value::Dict(entries) = v else {
        return Err(at("Write", "is not in a dictionary"));
    };
    let mut entries: Vec<(String, Value)> = entries
        .iter()
        .filter(|(key, _)| !["Write", "Speed", "Lift", "Least"].contains(&key.as_str()))
        .cloned()
        .collect();
    entries.push(("Path".into(), strokes[0].path.clone()));
    if v.get("Speed").is_some() {
        entries.push(("For".into(), Value::Real(times[0])));
    }
    let model = check_stroke(item, k, &Value::Dict(entries), t0)?;
    let seed = match model.dict.iter().find(|(key, _)| key == "Seed") {
        Some((_, Value::Int(s))) => *s,
        _ => k as i64 + 1,
    };
    Ok(Entry {
        model,
        copies: Some(Copies {
            strokes,
            times,
            gaps,
            t0,
            seed,
        }),
    })
}

/// `item` is the entry's place in the list, which the errors name; `k` the
/// stroke's index in the plan, which its default /Seed comes from; `after`
/// where it starts if it does not say.
fn check_stroke(item: usize, k: usize, v: &Value, after: f64) -> Result<Checked, String> {
    let at = |field: &str, what: &str| format!("paintplan: stroke {item}: /{field} {what}");
    let Value::Dict(entries) = v else {
        return Err(format!(
            "paintplan: stroke {item} is a {}, not a dictionary: << /Kind /along /At 1 /For 2 /Path {{ ... }} /Paint {{ ... }} >>",
            type_word(v)
        ));
    };
    for (key, _) in entries {
        let capital = key.chars().next().is_some_and(|c| c.is_ascii_uppercase());
        if capital && !KEYS.contains(&key.as_str()) {
            let hint = match crate::error::closest(key, KEYS.iter().copied()) {
                Some(near) => format!(" (did you mean /{near}?)"),
                None => String::new(),
            };
            return Err(format!(
                "paintplan: stroke {item}: /{key} is not a key paintplan knows{hint}. Its keys are {}; keys that start with a small letter are yours, and kept",
                KEYS.iter()
                    .map(|k| format!("/{k}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
        }
    }
    let get = |key: &str| v.get(key);
    let kind_name = match get("Kind") {
        None => "along",
        Some(Value::Name(n)) if KINDS.contains(&n.as_str()) => n.as_str(),
        Some(other) => {
            return Err(at(
                "Kind",
                &format!(
                    "is {}: it is /along (a stroke along /Path), /sweep (a front moving /Across) or /soak (/Passes laid one over another)",
                    show(other)
                ),
            ));
        }
    };
    let kind = match kind_name {
        "along" => ALONG,
        "sweep" => SWEEP,
        _ => SOAK,
    };
    let t0 = match get("At") {
        Some(x) if x.as_f64().is_some_and(f64::is_finite) => x.as_f64().unwrap_or(0.0),
        Some(other) => {
            return Err(at(
                "At",
                &format!("is {}: when the stroke starts, in seconds", show(other)),
            ));
        }
        None => after,
    };
    // The end: /For seconds after /At, or /Until a time (kept exactly, so a
    // plan computed in end times keeps them).
    let t1 = match (get("For"), get("Until")) {
        (Some(_), Some(_)) => {
            return Err(at(
                "Until",
                "and /For are both given: give one, the end time or the length",
            ));
        }
        (Some(x), None) if x.as_f64().is_some_and(|d| d.is_finite() && d > 0.0) => {
            t0 + x.as_f64().unwrap_or(1.0)
        }
        (Some(other), None) => {
            return Err(at(
                "For",
                &format!(
                    "is {}: how long the stroke takes, in seconds, more than 0",
                    show(other)
                ),
            ));
        }
        (None, Some(x)) if x.as_f64().is_some_and(|e| e.is_finite() && e > t0) => {
            x.as_f64().unwrap_or(t0 + 1.0)
        }
        (None, Some(other)) => {
            return Err(at(
                "Until",
                &format!(
                    "is {}: when the stroke ends, in seconds, after its /At ({t0})",
                    show(other)
                ),
            ));
        }
        (None, None) => {
            return Err(at(
                "For",
                "is missing: how long the stroke takes, in seconds (or /Until, when it ends)",
            ));
        }
    };
    let dur = t1 - t0;
    match get("Paint") {
        Some(p) if is_proc(p) => {}
        Some(other) => {
            return Err(at(
                "Paint",
                &format!(
                    "is {}: a procedure, u -> -, that draws the stroke as far as u (0..1)",
                    show(other)
                ),
            ));
        }
        None => {
            return Err(at(
                "Paint",
                "is missing: a procedure, u -> -, that draws the stroke as far as u (0..1)",
            ));
        }
    }
    let seed = match get("Seed") {
        None => k as i64 + 1,
        Some(Value::Int(s)) => *s,
        Some(Value::Real(r)) if r.fract() == 0.0 && r.abs() < 2e9 => *r as i64,
        Some(other) => {
            return Err(at(
                "Seed",
                &format!(
                    "is {}: an integer, given to srand before the stroke is drawn",
                    show(other)
                ),
            ));
        }
    };
    let only = |key: &str, kinds: &str| -> Result<(), String> {
        if get(key).is_some() {
            Err(at(
                key,
                &format!("has no meaning for a /{kind_name}: it is for {kinds}"),
            ))
        } else {
            Ok(())
        }
    };
    let mut reveal = 0.0;
    let mut across = Value::Null;
    let mut axis = "x";
    let mut passes = 1;
    match kind {
        ALONG => {
            match get("Path") {
                Some(p) if is_proc(p) => {}
                Some(other) => {
                    return Err(at(
                        "Path",
                        &format!(
                            "is {}: a procedure that builds the stroke's path",
                            show(other)
                        ),
                    ));
                }
                None => {
                    return Err(at(
                        "Path",
                        "is missing: an /along stroke needs a procedure that builds its path (or /Write, the strokes `capture` made of one)",
                    ));
                }
            }
            if let Some(r) = get("Reveal") {
                reveal = r.as_f64().filter(|w| w.is_finite() && *w > 0.0).ok_or_else(|| {
                    at("Reveal", &format!("is {}: the width of the band the stroke is revealed through, more than 0", show(r)))
                })?;
            }
            only("Across", "a /sweep")?;
            only("Axis", "a /sweep")?;
            only("Passes", "a /soak")?;
        }
        SWEEP => {
            match get("Across").and_then(Value::as_numbers) {
                Some(ab) if ab.len() == 2 && ab.iter().all(|x| x.is_finite()) && ab[0] != ab[1] => {
                    across = Value::Array(vec![Value::Real(ab[0]), Value::Real(ab[1])]);
                }
                _ => {
                    return Err(at(
                        "Across",
                        &format!(
                            "is {}: [a b], where the front starts and where it stops, two different numbers",
                            get("Across").map_or("missing".into(), show)
                        ),
                    ));
                }
            }
            match get("Axis") {
                None => {}
                Some(Value::Name(n)) if n == "x" || n == "y" => {
                    axis = if n == "x" { "x" } else { "y" };
                }
                Some(other) => {
                    return Err(at(
                        "Axis",
                        &format!(
                            "is {}: /x (the front moves across) or /y (it moves up or down)",
                            show(other)
                        ),
                    ));
                }
            }
            only("Path", "an /along")?;
            only("Reveal", "an /along")?;
            only("Passes", "a /soak")?;
        }
        _ => {
            passes = match get("Passes") {
                Some(Value::Int(n)) if (1..=MAX_PASSES).contains(n) => *n,
                other => {
                    return Err(at(
                        "Passes",
                        &format!(
                            "is {}: how many passes the soak lays, an integer from 1 to {MAX_PASSES}",
                            other.map_or("missing".into(), show)
                        ),
                    ));
                }
            };
            only("Path", "an /along")?;
            only("Reveal", "an /along")?;
            only("Across", "a /sweep")?;
            only("Axis", "a /sweep")?;
            only(
                "Ease",
                "an /along or a /sweep (a soak's passes are evenly spaced)",
            )?;
        }
    }
    // /Cache: the stroke's whole picture (/Paint given 1) kept as pixels by
    // `cachedlayer`, keyed [Cache k]. Only where /Paint is given 1 whatever
    // the stroke's progress: an /along with /Reveal, and a /sweep.
    let cache = match get("Cache") {
        None | Some(Value::Null) => Value::Null,
        Some(c) => {
            let kept = match kind {
                ALONG => reveal > 0.0,
                SWEEP => true,
                _ => false,
            };
            if !kept {
                return Err(at(
                    "Cache",
                    "is for an /along with /Reveal or a /sweep, whose /Paint draws the whole stroke (given 1): a stroke that grows with u, or a soak's passes, has no one picture to keep",
                ));
            }
            if !cache_key(c) {
                return Err(at(
                    "Cache",
                    &format!(
                        "is {}: a name, string or number (or an array of them, under about 1000 bytes in all) that names this plan; the stroke's index is added to it, and the two are `cachedlayer`'s key",
                        show(c)
                    ),
                ));
            }
            c.clone()
        }
    };
    let ease = match get("Ease") {
        None => Value::Null,
        Some(Value::Name(n)) if crate::ease::ease(n, 0.5).is_some() => Value::Name(n.clone()),
        Some(p) if is_proc(p) => p.clone(),
        Some(other) => {
            return Err(at(
                "Ease",
                &format!(
                    "is {}: an easing name (/sine-inout, /cubic-out ...) or a procedure u -> u",
                    show(other)
                ),
            ));
        }
    };
    let mut dict: Vec<(String, Value)> = entries
        .iter()
        .filter(|(key, _)| !KEYS.contains(&key.as_str()))
        .cloned()
        .collect();
    let mut put = |key: &str, v: Value| dict.push((key.to_string(), v));
    put("Kind", Value::Name(kind_name.into()));
    put("At", Value::Real(t0));
    put("For", Value::Real(dur));
    put("Until", Value::Real(t1));
    put("Seed", Value::Int(seed));
    put("Paint", get("Paint").cloned().unwrap_or(Value::Null));
    put("Path", get("Path").cloned().unwrap_or(Value::Null));
    put("Reveal", Value::Real(reveal));
    put("Across", across);
    put("Axis", Value::Name(axis.into()));
    put("Passes", Value::Int(passes));
    put("Ease", ease);
    put("Cache", cache);
    put("Item", Value::Int(item as i64));
    // What `capture` measured, for a stroke of a /Write.
    put("Length", Value::Null);
    put("First", Value::Null);
    put("Last", Value::Null);
    Ok(Checked {
        dict,
        kind,
        t0,
        t1,
        passes,
    })
}

/// What `cachedlayer` takes as (part of) a key: a number, name, string
/// or boolean, or an array of them, short enough that `[c k]` stays well
/// inside cachedlayer's key limit.
fn cache_key(v: &Value) -> bool {
    fn size(v: &Value) -> Option<usize> {
        match v {
            Value::Int(_) | Value::Real(_) | Value::Bool(_) => Some(16),
            Value::Name(n) => Some(16 + n.len()),
            Value::String(t) => Some(16 + t.len()),
            Value::Array(a) => a.iter().try_fold(16, |n, x| Some(n + size(x)?)),
            _ => None,
        }
    }
    size(v).is_some_and(|n| n <= MAX_CACHE_KEY)
}

/// The longest /Cache, roughly in bytes: a name for a plan, well inside
/// `cachedlayer`'s own limit once the stroke's index is added.
const MAX_CACHE_KEY: usize = 1024;

fn type_word(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Int(_) | Value::Real(_) => "number",
        Value::Name(_) => "name",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Dict(_) => "dictionary",
        Value::Other(o) if o.is_procedure() => "procedure",
        _ => "object",
    }
}

fn show(v: &Value) -> String {
    match v {
        Value::Int(i) => i.to_string(),
        Value::Real(r) => r.to_string(),
        Value::Name(n) => format!("/{n}"),
        Value::Bool(b) => b.to_string(),
        Value::Array(_) => "an array".into(),
        other => format!("a {}", type_word(other)),
    }
}

/// The plan as the PostScript half keeps it, from the list of strokes.
/// `room` is asked before the strokes of a /Write are made: see
/// [`Entry::strokes`].
pub(crate) fn compile(
    items: &[Value],
    room: &mut dyn FnMut(usize, usize) -> OpResult,
) -> Result<Value, Stop> {
    if items.is_empty() {
        return Err("paintplan: the plan has no strokes".to_string().into());
    }
    if items.len() > MAX_STROKES {
        return Err(format!(
            "paintplan: {} strokes is more than {MAX_STROKES}",
            items.len()
        )
        .into());
    }
    let mut checked: Vec<Checked> = Vec::new();
    let mut clock = Clock {
        t: 0.0,
        pen: Value::Null,
        lift: false,
    };
    let mut end = 0.0f64;
    for (item, v) in items.iter().enumerate() {
        if let Some(p) = v.as_f64() {
            if !(p.is_finite() && p >= 0.0) {
                return Err(format!(
                    "paintplan: item {item} is {}: a number in the list is a pause, in seconds, 0 or more",
                    show(v)
                )
                .into());
            }
            clock = Clock {
                t: clock.t + p,
                pen: Value::Null,
                lift: false,
            };
        } else {
            let strokes = check_entry(item, checked.len(), v, &clock)?.strokes(room)?;
            clock = Clock {
                t: strokes.last().map_or(clock.t, |c| c.t1),
                pen: strokes
                    .last()
                    .and_then(|c| c.dict.iter().find(|(k, _)| k == "Last"))
                    .map_or(Value::Null, |(_, v)| v.clone()),
                lift: true,
            };
            checked.extend(strokes);
            if checked.len() > MAX_STROKES {
                return Err(format!(
                    "paintplan: {} strokes is more than {MAX_STROKES}",
                    checked.len()
                )
                .into());
            }
        }
        end = end.max(clock.t);
    }
    if checked.is_empty() {
        return Err("paintplan: the plan has no strokes, only pauses"
            .to_string()
            .into());
    }
    // The units in the order they are kept: by time, then stroke, then pass.
    let mut units: Vec<(f64, usize, i64)> = Vec::new();
    for (k, c) in checked.iter().enumerate() {
        for p in 0..c.passes {
            let t = if c.kind == SOAK && p + 1 < c.passes {
                c.t0 + (c.t1 - c.t0) * (p + 1) as f64 / c.passes as f64
            } else {
                c.t1
            };
            units.push((t, k, p));
            if units.len() > MAX_UNITS {
                return Err(format!(
                    "paintplan: the plan lays more than {MAX_UNITS} units (strokes and soak passes)"
                )
                .into());
            }
        }
    }
    units.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let reals = |xs: Vec<f64>| Value::Array(xs.into_iter().map(Value::Real).collect());
    let ints = |xs: Vec<i64>| Value::Array(xs.into_iter().map(Value::Int).collect());
    let mut plan = vec![
        (
            "Kinds".into(),
            ints(checked.iter().map(|c| c.kind).collect()),
        ),
        ("End".into(), Value::Real(end)),
        ("T0".into(), reals(checked.iter().map(|c| c.t0).collect())),
        ("T1".into(), reals(checked.iter().map(|c| c.t1).collect())),
        ("UT".into(), reals(units.iter().map(|u| u.0).collect())),
        (
            "US".into(),
            ints(units.iter().map(|u| u.1 as i64).collect()),
        ),
        ("UP".into(), ints(units.iter().map(|u| u.2).collect())),
        (
            "UU".into(),
            reals(
                units
                    .iter()
                    .map(|u| (u.2 + 1) as f64 / checked[u.1].passes as f64)
                    .collect(),
            ),
        ),
    ];
    let strokes = checked.into_iter().map(|c| Value::Dict(c.dict)).collect();
    plan.insert(0, ("Strokes".into(), Value::Array(strokes)));
    Ok(Value::Dict(plan))
}

/// The units due: `[i, j)` of the units sorted by time. On a kept canvas
/// those its step reaches; on a canvas that is not kept, every one reached
/// by now; with `all`, every one.
pub(crate) fn due(
    times: &[f64],
    rate: f64,
    step: i64,
    canvas: Canvas,
    all: bool,
) -> (usize, usize) {
    if all {
        return (0, times.len());
    }
    let reach = |t: f64| step_reaching(t, rate).max(0);
    let j = times.partition_point(|t| reach(*t) <= step);
    let i = match canvas {
        Canvas::Kept => times.partition_point(|t| reach(*t) < step),
        _ => 0,
    };
    (i.min(j), j)
}

/// The strokes in progress at `now`, as (stroke, linear u), in the order
/// they will be kept: started, and not yet on the kept canvas (on a canvas
/// that is not kept, not yet reached). Soaks have none.
pub(crate) fn live(
    kinds: &[i64],
    t0: &[f64],
    t1: &[f64],
    now: f64,
    rate: f64,
    step: i64,
) -> Vec<(usize, f64)> {
    let mut out: Vec<(usize, f64)> = (0..kinds.len().min(t0.len()).min(t1.len()))
        .filter(|&k| kinds[k] != SOAK && now > t0[k] && step_reaching(t1[k], rate).max(0) > step)
        .map(|k| (k, ((now - t0[k]) / (t1[k] - t0[k])).clamp(0.0, 1.0)))
        .collect();
    out.sort_by(|a, b| t1[a.0].total_cmp(&t1[b.0]).then(a.0.cmp(&b.0)));
    out
}

/// The stroke whose tip is moving at `now`, and how far it has got: of
/// those being drawn (started, not ended, not yet kept), the one that
/// started last.
pub(crate) fn tip(
    kinds: &[i64],
    t0: &[f64],
    t1: &[f64],
    now: f64,
    rate: f64,
    step: i64,
) -> Option<(usize, f64)> {
    (0..kinds.len().min(t0.len()).min(t1.len()))
        .filter(|&k| {
            kinds[k] != SOAK
                && now > t0[k]
                && now <= t1[k]
                && step_reaching(t1[k], rate).max(0) > step
        })
        .max_by(|&a, &b| t0[a].total_cmp(&t0[b]).then(a.cmp(&b)))
        .map(|k| (k, ((now - t0[k]) / (t1[k] - t0[k])).clamp(0.0, 1.0)))
}

/// A point and its heading in degrees, given in the coordinates of the
/// matrix `from`, in those of `to`: a stroke's /Path may move the
/// coordinates, and its tip is wanted in the caller's (#883). As it is if
/// they are the same, or if `to` has been squashed flat.
fn tip_back(tip: (f64, f64, f64), from: &[f64; 6], to: &[f64; 6]) -> [f64; 3] {
    let (x, y, a) = tip;
    let det = to[0] * to[3] - to[1] * to[2];
    if from == to || det == 0.0 || !det.is_finite() {
        return [x, y, a];
    }
    // Through the page's coordinates, `w` 1 for a point and 0 for a direction.
    let across = |x: f64, y: f64, w: f64| {
        let u = from[0] * x + from[2] * y + (from[4] - to[4]) * w;
        let v = from[1] * x + from[3] * y + (from[5] - to[5]) * w;
        ((to[3] * u - to[2] * v) / det, (to[0] * v - to[1] * u) / det)
    };
    let (px, py) = across(x, y, 1.0);
    if from[..4] == to[..4] {
        return [px, py, a];
    }
    let (sin, cos) = a.to_radians().sin_cos();
    let (dx, dy) = across(cos, sin, 0.0);
    let turned = if dx == 0.0 && dy == 0.0 {
        a
    } else {
        dy.atan2(dx).to_degrees()
    };
    [px, py, turned]
}

/// Where the pen is at `now`, over the /along strokes of a plan.
#[derive(Debug, PartialEq)]
pub(crate) enum Pen {
    /// On stroke k, at linear u.
    Down(usize, f64),
    /// Between the end of one stroke and the start of the next, that far
    /// along its way.
    Up(usize, usize, f64),
}

/// On the stroke in progress that started last; between strokes, resting at
/// the end of the one that ended last and then on its way to the one that
/// starts next, to be there when it starts. Before the first stroke and
/// after the last, nowhere.
pub(crate) fn pen(kinds: &[i64], t0: &[f64], t1: &[f64], now: f64) -> Option<Pen> {
    let along = || (0..kinds.len().min(t0.len()).min(t1.len())).filter(|&k| kinds[k] == ALONG);
    if let Some(k) = along()
        .filter(|&k| t0[k] <= now && now < t1[k])
        .max_by(|&a, &b| t0[a].total_cmp(&t0[b]).then(a.cmp(&b)))
    {
        return Some(Pen::Down(k, (now - t0[k]) / (t1[k] - t0[k])));
    }
    let a = along()
        .filter(|&k| t1[k] <= now)
        .max_by(|&a, &b| t1[a].total_cmp(&t1[b]).then(a.cmp(&b)))?;
    let b = along()
        .filter(|&k| t0[k] > now)
        .min_by(|&a, &b| t0[a].total_cmp(&t0[b]).then(a.cmp(&b)))?;
    let way = (t0[b] - t1[a]).min(TRAVEL);
    let u = (1.0 - (t0[b] - now) / way).clamp(0.0, 1.0);
    Some(Pen::Up(a, b, u * u * (3.0 - 2.0 * u)))
}

/// A plan inside a component drawn into a persistent movie's kept canvas:
/// a component has no kept canvas of its own, so the plan would be drawn
/// whole on every step and pile up.
fn in_kept_component(ctx: &Shared, word: &str) -> OpResult {
    fail(
        ctx,
        PsError::Rangecheck,
        format!(
            "{word} inside a component that is drawn into a persistent movie's scene: a component has no kept canvas of its own, so its plan is drawn whole every frame and would pile up on the movie's. Place the component in the movie's `overlay`, or in a movie that is not persistent"
        ),
    )
}

fn pop_reals(i: &mut Interp, ctx: &Shared, word: &str) -> Result<Vec<f64>, PsError> {
    match i.pop_value()?.as_numbers() {
        Some(v) => Ok(v),
        None => fail(
            ctx,
            PsError::Typecheck,
            format!("{word} takes a plan made by paintplan"),
        ),
    }
}

fn pop_kinds(i: &mut Interp, ctx: &Shared, word: &str) -> Result<Vec<i64>, PsError> {
    let v = pop_reals(i, ctx, word)?;
    Ok(v.into_iter().map(|x| x as i64).collect())
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    // strokes .paintplan plan
    reg(interp, ctx, ".paintplan", |i, ctx| {
        let v = i.pop_value()?;
        let Some(items) = v.as_array() else {
            return fail(
                ctx,
                PsError::Typecheck,
                "paintplan takes an array of strokes: [ << /Kind /along /At 1 /For 2 /Path { ... } /Paint { ... } >> ... ] paintplan",
            );
        };
        // The plan is made here and then again in the interpreter: room for
        // this entry's strokes twice, and once for those that wait.
        let mut waiting = 0usize;
        let made = compile(items, &mut |values, bytes| {
            waiting = waiting.saturating_add(bytes);
            let steps = values as u64 / VALUES_PER_STEP;
            crate::ops::room(i, steps, waiting.saturating_add(bytes))
        });
        match made {
            Ok(plan) => i.push_value(&plan),
            Err(Stop::Mistake(msg)) => fail(ctx, PsError::Rangecheck, msg),
            Err(Stop::Limit(e)) => Err(e),
        }
    });
    // x y a m1 m0 .tipback x y a
    reg(interp, ctx, ".tipback", |i, _| {
        let matrix = |i: &mut Interp| -> Result<[f64; 6], PsError> {
            <[f64; 6]>::try_from(i.pop_numbers()?).map_err(|_| PsError::Rangecheck)
        };
        let (to, from) = (matrix(i)?, matrix(i)?);
        let (a, y, x) = (i.pop_f64()?, i.pop_f64()?, i.pop_f64()?);
        for v in tip_back((x, y, a), &from, &to) {
            i.push_real(v);
        }
        Ok(())
    });
    // UT all .paintdue i j
    reg(interp, ctx, ".paintdue", |i, ctx| {
        let all = i.pop_bool()?;
        let times = pop_reals(i, ctx, "paintkept")?;
        let (_, rate, step, canvas, in_comp) = ctx.borrow().step_view();
        if !all && canvas == Canvas::Overlay {
            return fail(
                ctx,
                PsError::Undefined("paintkept".into()),
                "paintkept lays strokes on the kept canvas: call it in `scene`. In `overlay` call paintlive, which shows the strokes in progress",
            );
        }
        if !all && in_comp && canvas == Canvas::Kept {
            return in_kept_component(ctx, "paintkept");
        }
        let (a, b) = due(&times, rate, step, canvas, all);
        i.push_int(a as i64);
        i.push_int(b as i64);
        Ok(())
    });
    // Kinds T0 T1 .paintlive [ s u s u ... ]
    reg(interp, ctx, ".paintlive", |i, ctx| {
        let t1 = pop_reals(i, ctx, "paintlive")?;
        let t0 = pop_reals(i, ctx, "paintlive")?;
        let kinds = pop_kinds(i, ctx, "paintlive")?;
        let (now, rate, step, canvas, in_comp) = ctx.borrow().step_view();
        if in_comp && canvas == Canvas::Kept {
            return in_kept_component(ctx, "paintlive");
        }
        if canvas == Canvas::Kept {
            return fail(
                ctx,
                PsError::Undefined("paintlive".into()),
                "paintlive shows the strokes in progress, which must not be kept: call it in `overlay`. In `scene` call paintkept",
            );
        }
        let out = live(&kinds, &t0, &t1, now, rate, step);
        let flat: Vec<Value> = out
            .into_iter()
            .flat_map(|(k, u)| [Value::Int(k as i64), Value::Real(u)])
            .collect();
        i.push_value(&Value::Array(flat))
    });
    // Kinds T0 T1 .painttip s u | -1
    reg(interp, ctx, ".painttip", |i, ctx| {
        let t1 = pop_reals(i, ctx, "painttip")?;
        let t0 = pop_reals(i, ctx, "painttip")?;
        let kinds = pop_kinds(i, ctx, "painttip")?;
        let (now, rate, step, _, _) = ctx.borrow().step_view();
        let found = tip(&kinds, &t0, &t1, now, rate, step);
        match found {
            Some((k, u)) => {
                i.push_int(k as i64);
                i.push_real(u);
            }
            None => i.push_int(-1),
        }
        Ok(())
    });
    // Kinds T0 T1 .paintpen k u 1 | a b w 0 | -1
    reg(interp, ctx, ".paintpen", |i, ctx| {
        let t1 = pop_reals(i, ctx, "paintpen")?;
        let t0 = pop_reals(i, ctx, "paintpen")?;
        let kinds = pop_kinds(i, ctx, "paintpen")?;
        let now = ctx.borrow().step_view().0;
        match pen(&kinds, &t0, &t1, now) {
            Some(Pen::Down(k, u)) => {
                i.push_int(k as i64);
                i.push_real(u);
                i.push_int(1);
            }
            Some(Pen::Up(a, b, w)) => {
                i.push_int(a as i64);
                i.push_int(b as i64);
                i.push_real(w);
                i.push_int(0);
            }
            None => i.push_int(-1),
        }
        Ok(())
    });
    // - .strokemeasure length x0 y0 x1 y1    the current path, one stroke of
    // it: how long it is, and where a pen that draws it starts and stops.
    // Every curve is cut into the same number of chords (the most `flatten`
    // makes) whatever the output's scale, so a schedule made from the length
    // is the same film at every size.
    reg(interp, ctx, ".strokemeasure", |i, _ctx| {
        let path = i.current_path()?;
        let polys = pathmath::flatten_metered(&path, 1e-9, &mut crate::ops::path_meter(i))?;
        let start = path.iter().find_map(|s| match *s {
            PathSegment::MoveTo(x, y) => Some((x, y)),
            _ => None,
        });
        let end = path.iter().rev().find_map(|s| match *s {
            PathSegment::MoveTo(x, y) | PathSegment::LineTo(x, y) => Some((x, y)),
            PathSegment::CurveTo(_, _, _, _, x, y) => Some((x, y)),
            PathSegment::Close => start,
        });
        let ((x0, y0), (x1, y1)) = (start.unwrap_or_default(), end.unwrap_or_default());
        // `+ 0.0`: an empty sum is -0.
        for v in [pathmath::total_length(&polys) + 0.0, x0, y0, x1, y1] {
            i.push_real(v);
        }
        Ok(())
    });
    // - .paintsettle -    drop PSCat's 16-bit shadow of the canvas before a
    // unit is laid, so each unit composites onto the 8-bit pixels alone:
    // laid on its own step, or with the whole board in one go, or shown in
    // the overlay, it then gives the same pixels (`Interp::drop_fill_shadow`,
    // PSCatLabs/pscat#1506). Not inside a transparency group: the call
    // reaches the page below the group, never the group's own layer, so
    // units laid there would composite on an unsettled shadow, and a movie
    // played and the same movie sought to could differ.
    reg(interp, ctx, ".paintsettle", |i, ctx| {
        refuse_plan_in_group(i, ctx)?;
        if !i.drop_fill_shadow() {
            // Inside a pattern's PaintProc the canvas is the tile, which
            // PSCat does not let a host settle (nor swap: this failed
            // there before, too).
            return fail(
                ctx,
                PsError::Rangecheck,
                "a paint plan cannot be laid inside a pattern's PaintProc: lay it on the canvas, or paint the pattern inside a stroke's /Paint procedure",
            );
        }
        Ok(())
    });
    // - .paintgroupcheck -    the same refusal at the start of `paintkept`,
    // `paintall` and `paintlive`, so a plan inside a group fails on the
    // first frame, not on the first frame that has something to lay.
    reg(interp, ctx, ".paintgroupcheck", |i, ctx| {
        refuse_plan_in_group(i, ctx)
    });
    // k got want .paintbad -    a stroke's procedure left the stack wrong
    reg(interp, ctx, ".paintbad", |i, ctx| {
        let field = i.pop_name()?;
        let n = i.pop_f64()? as i64;
        let k = i.pop_f64()? as i64;
        let what = if n > 0 {
            format!(
                "left {n} more operand{} than it was given",
                if n == 1 { "" } else { "s" }
            )
        } else {
            format!(
                "took {} operand{} more than it was given",
                -n,
                if n == -1 { "" } else { "s" }
            )
        };
        let given = if field == "Paint" {
            " (it is given u, and must take it)"
        } else {
            " (it is given none)"
        };
        fail(
            ctx,
            PsError::Rangecheck,
            format!("paintplan: stroke {k}: /{field} {what}{given}"),
        )
    });
}

/// A paint plan paints each unit onto the canvas's own pixels, with its
/// 16-bit shadow dropped first. Inside a transparency group the program
/// paints on the group's layer, which that drop does not reach.
fn refuse_plan_in_group(i: &Interp, ctx: &Shared) -> OpResult {
    if crate::groups::groups_open(i) == 0 {
        return Ok(());
    }
    crate::ops::group_fail(
        ctx,
        "a paint plan cannot be laid inside begingroup ... endgroup",
        "`paintkept`, `paintall` and `paintlive` paint each unit onto the canvas's own pixels so that a frame played and the same frame sought to agree, and inside a transparency group the program paints on the group's layer instead. Close the group before the plan, or put a group inside a stroke's /Paint procedure.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Room for the copies a /Write's strokes are is asked for before any is
    /// made: for every value of the entry, once a stroke.
    #[test]
    fn a_write_asks_for_room_first() {
        let mut interp = Interp::new();
        interp
            .run_str(
                "[ << /Write [ 8 { << /Path { } /Length 5 >> } repeat ]
                      /Speed 100 /data 1000 array /Paint { } >> ]",
            )
            .unwrap();
        let list = interp.pop_value().unwrap();
        let items = list.as_array().unwrap();
        let mut asked = Vec::new();
        let refused = compile(items, &mut |values, bytes| {
            asked.push((values, bytes));
            Err(PsError::MemoryExceeded)
        });
        assert!(matches!(refused, Err(Stop::Limit(PsError::MemoryExceeded))));
        let least = 8 * 1000;
        assert_eq!(asked.len(), 1);
        let (values, bytes) = asked[0];
        assert!((least..least + 8 * 20).contains(&values), "{values}");
        assert!(bytes >= least * std::mem::size_of::<Value>(), "{bytes}");
        // With room, they are made.
        let plan = compile(items, &mut |_, _| Ok(())).unwrap();
        assert_eq!(plan.get("Strokes").unwrap().as_array().unwrap().len(), 8);
    }

    #[test]
    fn a_tip_is_told_in_the_callers_coordinates() {
        let same = [2.0, 0.0, 0.0, 2.0, 5.0, 6.0];
        // To the bit, where nothing moved.
        assert_eq!(tip_back((0.1, 0.2, 0.3), &same, &same), [0.1, 0.2, 0.3]);
        // Moved by (100, 50) in units of 2.
        let moved = [2.0, 0.0, 0.0, 2.0, 205.0, 106.0];
        assert_eq!(
            tip_back((60.0, 20.0, 0.0), &moved, &same),
            [160.0, 70.0, 0.0]
        );
        // A quarter turn: a heading along x is one along y.
        let turned = [0.0, 2.0, -2.0, 0.0, 5.0, 6.0];
        let [x, y, a] = tip_back((3.0, 1.0, 0.0), &turned, &same);
        assert!((x + 1.0).abs() < 1e-12 && (y - 3.0).abs() < 1e-12 && (a - 90.0).abs() < 1e-12);
        // Coordinates squashed flat have no way back.
        let flat = [0.0, 0.0, 0.0, 2.0, 0.0, 0.0];
        assert_eq!(tip_back((1.0, 2.0, 3.0), &same, &flat), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn due_keeps_each_unit_on_one_step() {
        let times = [0.5, 1.8, 1.8, 2.0, 3.01];
        let mut seen = vec![0; times.len()];
        for step in 0..120 {
            let (a, b) = due(&times, 30.0, step, Canvas::Kept, false);
            for s in &mut seen[a..b] {
                *s += 1;
            }
        }
        assert_eq!(seen, [1, 1, 1, 1, 1]);
        assert_eq!(due(&times, 30.0, 54, Canvas::Kept, false), (1, 3));
        assert_eq!(due(&times, 30.0, 54, Canvas::Fresh, false), (0, 3));
    }

    #[test]
    fn live_strokes_are_in_keeping_order() {
        // Stroke 0 starts first but ends last.
        let live = live(&[0, 0], &[0.0, 0.2], &[2.0, 1.0], 0.5, 30.0, 15);
        assert_eq!(live.iter().map(|l| l.0).collect::<Vec<_>>(), [1, 0]);
        assert!(tip(&[0, 0], &[0.0, 0.2], &[2.0, 1.0], 0.5, 30.0, 15).is_some_and(|t| t.0 == 1));
        // Ended exactly on a step, and kept on it: no tip.
        assert!(tip(&[0], &[0.0], &[1.0], 1.0, 30.0, 30).is_none());
    }
}
