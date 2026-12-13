//! Keys where a `keyframes` track stops dead (#227), for `psanim check`.
//!
//! The speed into a key comes from the incoming segment's easing, the speed
//! out of it from the outgoing one's. Arriving with an easing still moving
//! at its end (linear, an `-in`) and leaving with one at rest at its start
//! (an `-in`, an `-inout`) halts the motion at the key and starts it again,
//! which on a camera move or anything travelling reads as a hitch. A key
//! marked `/stop` (`1 100 /quad-in /stop`) is a stop the author meant.
//!
//! Only judged while [`crate::Movie::set_key_check`] is on; nothing drawn
//! changes.

use pscat::host::Value;

use crate::ease;
use crate::ops::Key;

/// An easing end whose slope is under this is at rest.
const AT_REST: f64 = 0.2;
/// An easing end whose slope is at least this is moving.
const MOVING: f64 = 0.5;
/// The arriving speed must be at least this share of the leaving
/// segment's average speed for the stop to be seen.
const SEEN: f64 = 0.25;
/// The width of the finite difference that measures an end's slope.
const STEP: f64 = 0.02;
/// The most stops kept for one run.
pub(crate) const MAX_STOPS: usize = 64;

/// The slope of a named easing (or linear, `None`) at its start and its
/// end, in progress per unit of the segment's time. `None` for `/hold`,
/// which jumps, and for a name that is not an easing.
pub(crate) fn end_slopes(name: Option<&str>) -> Option<(f64, f64)> {
    let Some(name) = name else {
        return Some((1.0, 1.0));
    };
    if name == "hold" {
        return None;
    }
    let f = ease::by_name(name)?;
    Some(((f(STEP) - f(0.0)) / STEP, (f(1.0) - f(1.0 - STEP)) / STEP))
}

/// A key the motion stops dead at.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct KeyStop {
    /// `keyframes` or `keyat`.
    pub word: &'static str,
    /// The track as written, shortened.
    pub track: String,
    /// The key's time on the track's own clock, and its value.
    pub t: f64,
    pub value: String,
    /// The easings arriving at the key and leaving it (`None`: linear).
    pub ease_in: Option<String>,
    pub ease_out: Option<String>,
    /// What tells this stop from another: the keys' times and easings and
    /// which key stops. Values are left out: a track built each frame from
    /// moving values is the same track.
    pub signature: String,
    /// How far the track's clock was from the key when it was evaluated,
    /// and the movie's time then: of the evaluations seen, the one
    /// nearest the key says when in the movie the stop happens.
    pub near: f64,
    pub at: f64,
}

fn numbers(v: &Value) -> Option<Vec<f64>> {
    v.as_f64().map(|n| vec![n]).or_else(|| v.as_numbers())
}

fn num(x: f64) -> String {
    let s = format!("{:.2}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn show(v: &Value) -> String {
    match v {
        Value::Name(n) => format!("/{}", n.as_str()),
        Value::Array(items) => {
            format!("[{}]", items.iter().map(show).collect::<Vec<_>>().join(" "))
        }
        _ => v.as_f64().map_or_else(|| "?".into(), num),
    }
}

/// The track as written, shortened to about 100 characters.
fn track_text(items: &[Value]) -> String {
    let mut s = String::from("[");
    for (k, v) in items.iter().enumerate() {
        let part = show(v);
        if s.len() + part.len() > 100 {
            s.push_str(" ...");
            break;
        }
        if k > 0 {
            s.push(' ');
        }
        s.push_str(&part);
    }
    s.push(']');
    s
}

/// The keys of a parsed track where the motion stops dead and was not
/// marked `/stop`: an inner key the motion goes on through in the same
/// direction, arrived at still moving and left from rest, with the
/// arriving speed large enough beside the leaving segment's to be seen.
/// `now` is the time on the track's clock it was evaluated at.
pub(crate) fn find(word: &'static str, items: &[Value], keys: &[Key], now: f64) -> Vec<KeyStop> {
    let mut out = Vec::new();
    for k in 1..keys.len().saturating_sub(1) {
        let (a, b, c) = (&keys[k - 1], &keys[k], &keys[k + 1]);
        // A bounce lands: its end is a contact, not a motion cut short.
        if b.stop || b.ease.is_some_and(|e| e.starts_with("bounce")) {
            continue;
        }
        let (dt_in, dt_out) = (b.t - a.t, c.t - b.t);
        if dt_in <= 0.0 || dt_out <= 0.0 {
            continue;
        }
        let (Some(va), Some(vb), Some(vc)) = (numbers(a.v), numbers(b.v), numbers(c.v)) else {
            continue;
        };
        let finite = |v: &[f64]| v.iter().all(|x| x.is_finite());
        if va.len() != vb.len()
            || vb.len() != vc.len()
            || !(finite(&va)
                && finite(&vb)
                && finite(&vc)
                && dt_in.is_finite()
                && dt_out.is_finite())
        {
            continue;
        }
        let d_in: Vec<f64> = vb.iter().zip(&va).map(|(q, p)| q - p).collect();
        let d_out: Vec<f64> = vc.iter().zip(&vb).map(|(q, p)| q - p).collect();
        let dot: f64 = d_in.iter().zip(&d_out).map(|(p, q)| p * q).sum();
        let len = |d: &[f64]| d.iter().map(|x| x * x).sum::<f64>().sqrt();
        let (l_in, l_out) = (len(&d_in), len(&d_out));
        // The motion goes on through the key, the same way.
        if l_in == 0.0 || l_out == 0.0 || dot <= 0.0 {
            continue;
        }
        let (Some((_, end_in)), Some((start_out, _))) = (end_slopes(b.ease), end_slopes(c.ease))
        else {
            continue;
        };
        if end_in < MOVING || start_out >= AT_REST {
            continue;
        }
        let arriving = l_in * end_in / dt_in;
        let leaving = l_out / dt_out;
        if arriving < SEEN * leaving {
            continue;
        }
        let signature = format!(
            "{word} {} @{k}",
            keys.iter()
                .map(|key| format!("{}{}", num(key.t), key.ease.unwrap_or("")))
                .collect::<Vec<_>>()
                .join(",")
        );
        out.push(KeyStop {
            word,
            track: track_text(items),
            t: b.t,
            value: show(b.v),
            ease_in: b.ease.map(str::to_string),
            ease_out: c.ease.map(str::to_string),
            signature,
            near: (now - b.t).abs(),
            at: 0.0,
        });
    }
    out
}

/// The warning `check` gives for a stop.
pub(crate) fn warning(s: &KeyStop) -> String {
    let ease_in = s
        .ease_in
        .as_deref()
        .map_or("no easing (linear)".to_string(), |e| format!("/{e}"));
    let ease_out = s.ease_out.as_deref().unwrap_or("linear");
    let mark = match &s.ease_in {
        Some(e) => format!("{} {} /{e} /stop", num(s.t), s.value),
        None => format!("{} {} /stop", num(s.t), s.value),
    };
    format!(
        "{} {}: the key at t={} is reached with {ease_in}, still moving, and left with /{ease_out}, from rest, so the motion stops dead there and starts again (near t={:.2}s of the movie). To go on through the key, leave with an -out easing or use `smoothkeys`; for a pause, arrive at rest too (an -out or -inout easing). If the stop is meant, or cannot be seen (an amplitude, a level), mark the key `/stop`: `{mark}`",
        s.word,
        s.track,
        num(s.t),
        s.at
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every easing's ends fall where the rule says, measured, not listed:
    /// the `-in` starts, `-out` ends, both ends of `-inout` and `spring`'s
    /// end are at rest; linear and the fast ends are moving.
    #[test]
    fn easing_ends_are_classified_by_their_measured_slope() {
        for name in ease::NAMES {
            let Some((start, end)) = end_slopes(Some(name)) else {
                assert_eq!(*name, "hold");
                continue;
            };
            let at_rest = |s: f64| s < AT_REST;
            let moving = |s: f64| s >= MOVING;
            let family = |p: &str| {
                ["quad", "cubic", "quart", "quint", "sine", "expo", "circ"]
                    .iter()
                    .any(|f| *name == format!("{f}-{p}"))
            };
            if family("in") {
                assert!(at_rest(start) && moving(end), "{name} {start} {end}");
            }
            if family("out") {
                assert!(moving(start) && at_rest(end), "{name} {start} {end}");
            }
            if family("inout") {
                assert!(at_rest(start) && at_rest(end), "{name} {start} {end}");
            }
            if *name == "linear" {
                assert!(moving(start) && moving(end), "{name}");
            }
            if *name == "spring" {
                assert!(at_rest(end), "{name} {end}");
            }
        }
        assert_eq!(end_slopes(None), Some((1.0, 1.0)));
        assert_eq!(end_slopes(Some("nope")), None);
    }
}
