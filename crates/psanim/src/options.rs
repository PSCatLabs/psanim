//! The keys the component words take, and the errors for one they do not: a
//! misspelt `/at` left the part at its defaults and said nothing (#788).

use pscat::host::Value;
use pscat::{Interp, PsError};

use crate::error::closest;
use crate::ops::{Shared, fail, reg};

/// The options `place` takes, and `componentvalue` with it.
pub(crate) const PLACE_KEYS: &[&str] = &["At", "Speed", "Box", "Before", "After"];

/// The options `instance` takes.
const INSTANCE_KEYS: &[&str] = &["Seed", "Params"];

/// Declaration keys only a movie of its own may have: known in a
/// component's file, which is a movie too, but not offered.
const MOVIE_ONLY: &[&str] = &["Step", "StepRate", "Persist"];

/// The first key of `opts`, in order of spelling, that is not in `keys`.
fn unknown<'a>(opts: &'a Value, keys: &[&str]) -> Option<&'a str> {
    let Value::Dict(d) = opts else { return None };
    d.iter()
        .map(|(k, _)| k.as_str())
        .filter(|k| !keys.contains(k))
        .min()
}

/// What to say after naming a key: `: did you mean /At?` when one is close,
/// then every key there is.
fn suggest(key: &str, noun: &str, keys: &[&str]) -> String {
    let near = closest(key, keys.iter().copied())
        .map_or_else(|| ".".into(), |near| format!(": did you mean /{near}?"));
    format!("{near} The {noun} are /{}", keys.join(" /"))
}

/// Fail as `word`, the name the movie wrote, not the helper that found out.
pub(crate) fn fail_as<T>(
    ctx: &Shared,
    word: &str,
    err: PsError,
    hint: String,
) -> Result<T, PsError> {
    let kind = match err {
        PsError::Typecheck => "typecheck",
        _ => "rangecheck",
    };
    ctx.borrow_mut().failure = Some((kind, format!("{kind} in `{word}`")));
    fail(ctx, err, hint)
}

/// Refuse options for `word` that hold a key it does not take.
pub(crate) fn check(ctx: &Shared, word: &str, opts: &Value, keys: &[&str]) -> Result<(), PsError> {
    let Some(key) = unknown(opts, keys) else {
        return Ok(());
    };
    let aside = if word == "instance" {
        ". A value the component reads with `param` goes inside /Params: << /Params << /Style /finale >> >>"
    } else {
        ""
    };
    fail_as(
        ctx,
        word,
        PsError::Rangecheck,
        format!(
            "unknown option /{key}{}{aside}",
            suggest(key, "options", keys)
        ),
    )
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    // opts /word .optcheck -   refuse options `place` or `instance` does
    //                          not take. `place` runs in every frame: one
    //                          look at the dictionary, natively.
    reg(interp, ctx, ".optcheck", |i, ctx| {
        let word = i.pop_name()?;
        let opts = i.pop_value()?;
        let (keys, usage) = if word == "place" {
            (PLACE_KEYS, "/name << /At 2 >> place, or /name << >> place")
        } else {
            (INSTANCE_KEYS, "/new /name << /Seed 2 >> instance")
        };
        if !matches!(opts, Value::Dict(_)) {
            return fail_as(
                ctx,
                &word,
                PsError::Typecheck,
                format!("the options come last, as a dictionary: {usage}"),
            );
        }
        check(ctx, &word, &opts, keys)
    });
    // decl /who inline .declcheck -   refuse a component's declaration with
    //                          a key there is none of, as a movie's own is.
    //                          Inline, the dictionary holds /Setup too.
    reg(interp, ctx, ".declcheck", |i, ctx| {
        let inline = i.pop_bool()?;
        let who = crate::engine::short_repr(&i.pop_value()?);
        let decl = i.pop_value()?;
        let mut keys = crate::engine::DECLARATION_KEYS.to_vec();
        if inline {
            keys.push("Setup");
        }
        let Some(key) = unknown(&decl, &keys) else {
            return Ok(());
        };
        keys.retain(|k| !MOVIE_ONLY.contains(k));
        let what = if inline {
            "dictionary"
        } else {
            "animation dictionary"
        };
        ctx.borrow_mut().failure = Some((
            "declaration",
            format!("the {what} of component {who} has an unknown key /{key}"),
        ));
        fail(
            ctx,
            PsError::Rangecheck,
            format!("unknown key /{key}{}", suggest(key, "keys", &keys)),
        )
    });
    // /name|dict /word .nameonly -    refuse a word that reads what an
    //                          instance declared the options of a placement
    reg(interp, ctx, ".nameonly", |i, ctx| {
        let word = i.pop_name()?;
        if !matches!(i.pop_value()?, Value::Dict(_)) {
            return Ok(());
        }
        let hint = if word == "componentduration" {
            "it takes only a name, /name componentduration, and gives the length the component declared. Placed with /At and /Speed it ends at /At + duration / /Speed: with << /At 5 >>, at 5 /name componentduration add"
        } else {
            "it takes only a name, /name componentsize, and gives the /Size the component declared, whatever /Box it is placed in"
        };
        fail_as(ctx, &word, PsError::Typecheck, hint.into())
    });
}
