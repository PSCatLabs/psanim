//! What a component publishes: the values of its `/Publish`, copied when its
//! setup ends, and read by the movie around it with `componentvalue` (#74).
//!
//! A copy is taken both ways, so nothing a movie does to a value it read
//! reaches the component, and nothing the component does later reaches the
//! movie. The copy is PSCat's [`Value`], which is plain data: a procedure or
//! a file has no such form, and is refused where it is published. A
//! dictionary's keys come back as names: a [`Value`] keeps their text, so a
//! key that was the number 1 cannot be told from the name `/1` (a
//! terminal's mark may well be called that) and is not refused.

use pscat::host::Value;
use pscat::{Interp, PsError};

use crate::ops::{Shared, fail, reg};

/// The options `place` takes.
const PLACE_KEYS: [&str; 5] = ["At", "Speed", "Box", "Before", "After"];

/// Why `v` cannot be published, or `None` if it is plain data.
fn unfit(v: &Value) -> Option<&'static str> {
    match v {
        Value::Array(a) => a.iter().find_map(unfit),
        Value::Dict(d) => d.iter().find_map(|(_, v)| unfit(v)),
        Value::Other(o) if o.is_procedure() => Some("a procedure"),
        Value::Other(o) => Some(match o.type_name() {
            "arraytype" | "packedarraytype" | "dicttype" => {
                "an array or dictionary nested too deep, or inside itself"
            }
            "stringtype" | "nametype" => "an executable name or string",
            _ => "a file, a mark or another object that is not data",
        }),
        _ => None,
    }
}

/// `v` with every number in it, a time on a component's clock, moved to the
/// clock it is placed on. `Err` says what else `v` holds.
fn placed(v: &Value, at: f64, speed: f64) -> Result<Value, &'static str> {
    Ok(match v {
        Value::Null => Value::Null,
        Value::Int(_) | Value::Real(_) => Value::Real(at + v.as_f64().unwrap_or_default() / speed),
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|v| placed(v, at, speed))
                .collect::<Result<_, _>>()?,
        ),
        Value::Dict(d) => Value::Dict(
            d.iter()
                .map(|(k, v)| Ok((k.clone(), placed(v, at, speed)?)))
                .collect::<Result<_, _>>()?,
        ),
        Value::String(_) => return Err("text"),
        Value::Name(_) => return Err("a name"),
        _ => return Err("something that is not a number"),
    })
}

/// How a component is named in a message: `/finale`.
fn shown(v: &Value) -> String {
    crate::engine::short_repr(v)
}

/// Fail as `word`, the name the movie wrote, not the helper that found out.
fn fail_as<T>(ctx: &Shared, word: &str, err: PsError, hint: String) -> Result<T, PsError> {
    let kind = match err {
        PsError::Typecheck => "typecheck",
        _ => "rangecheck",
    };
    ctx.borrow_mut().failure = Some((kind, format!("{kind} in `{word}`")));
    fail(ctx, err, hint)
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    // v .pubcopy dict|null     a /Publish as it stands now, copied: null, or
    //                          a dictionary of plain data
    reg(interp, ctx, ".pubcopy", |i, ctx| {
        let v = i.pop_value()?;
        let entries = match &v {
            Value::Null => &[][..],
            Value::Dict(d) => d,
            _ => {
                return fail_as(
                    ctx,
                    "/Publish",
                    PsError::Typecheck,
                    "/Publish is a dictionary, or a procedure that leaves one: /Publish << /Bursts bursts >>".into(),
                );
            }
        };
        for (k, v) in entries {
            if let Some(what) = unfit(v) {
                return fail_as(
                    ctx,
                    "/Publish",
                    PsError::Typecheck,
                    format!(
                        "/{k} holds {what}. Publish data: numbers, text, names, true or false, and arrays and dictionaries of them"
                    ),
                );
            }
        }
        i.push_value(&v)
    });
    // /name /Key v opts|null .pubread v'   a published value for the movie:
    //                          a copy, or with `place`'s options its times
    //                          moved to the clock the instance is placed on
    reg(interp, ctx, ".pubread", |i, ctx| {
        let opts = i.pop_value()?;
        let v = i.pop_value()?;
        let key = shown(&i.pop_value()?);
        let who = shown(&i.pop_value()?);
        if matches!(opts, Value::Null) {
            return i.push_value(&v);
        }
        // A misspelt /At would give back times that were never moved.
        if let Value::Dict(d) = &opts
            && let Some((k, _)) = d.iter().find(|(k, _)| !PLACE_KEYS.contains(&k.as_str()))
        {
            return fail_as(
                ctx,
                "componentvalue",
                PsError::Rangecheck,
                format!(
                    "unknown option /{k}: the options are those `place` takes, /{}",
                    PLACE_KEYS.join(" /")
                ),
            );
        }
        let num = |k: &str, default: f64| match opts.get(k) {
            None => Some(default),
            Some(x) => x.as_f64().filter(|x| x.is_finite()),
        };
        let (Some(at), Some(speed)) = (num("At", 0.0), num("Speed", 1.0).filter(|s| *s > 0.0))
        else {
            return fail_as(
                ctx,
                "componentvalue",
                PsError::Rangecheck,
                "the options are those `place` is given, /At a time in seconds and /Speed above 0"
                    .into(),
            );
        };
        match placed(&v, at, speed) {
            Ok(v) => i.push_value(&v),
            Err(what) => fail_as(
                ctx,
                "componentvalue",
                PsError::Typecheck,
                format!(
                    "{who} {key} holds {what}, so it is not times to move to another clock: read it without options, {who} {key} componentvalue"
                ),
            ),
        }
    });
    // /name dict /Key .pubmissing -    fail: the instance does not publish it
    reg(interp, ctx, ".pubmissing", |i, ctx| {
        let key = shown(&i.pop_value()?);
        let published = i.pop_value()?;
        let who = shown(&i.pop_value()?);
        let mut names: Vec<String> = match &published {
            Value::Dict(d) => d.iter().map(|(k, _)| format!("/{k}")).collect(),
            _ => Vec::new(),
        };
        names.sort();
        let has = if names.is_empty() {
            format!(
                "{who} publishes no {key}: it publishes nothing (a component lists what a movie may read under /Publish in its `animation` dictionary)"
            )
        } else {
            format!("{who} publishes no {key}: it publishes {}", names.join(" "))
        };
        fail_as(ctx, "componentvalue", PsError::Rangecheck, has)
    });
}
