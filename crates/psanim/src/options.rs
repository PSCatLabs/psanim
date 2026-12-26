//! The keys the component words take, and the errors for one they do not: a
//! misspelt `/at` left the part at its defaults and said nothing (#788). The
//! same for a value that is one of a few names (`/After /hlod`), and, as a
//! remark only, for a name in /Params (#793).

use pscat::host::Value;
use pscat::{Interp, PsError};

use crate::ctx::Ctx;
use crate::error::closest;
use crate::ops::{Shared, fail, reg};

/// The options `place` takes, and `componentvalue` with it.
pub(crate) const PLACE_KEYS: &[&str] = &["At", "Speed", "Box", "Before", "After"];

/// The options `instance` takes.
const INSTANCE_KEYS: &[&str] = &["Seed", "Params"];

/// The options `playlist` takes.
const PLAYLIST_KEYS: &[&str] = &[
    "Size",
    "Safe",
    "Background",
    "Transition",
    "Guides",
    "Day",
    "Time",
    "Clock",
    "Duration",
    "Seed",
];

/// The options of one scene on a playlist.
const SCENE_KEYS: &[&str] = &[
    "Params",
    "Seed",
    "Fill",
    "Background",
    "Days",
    "From",
    "To",
    "Orientation",
    "Continue",
];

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
    let (word, of) = match word {
        "scene" => ("playlist", " of a scene"),
        w => (w, ""),
    };
    fail_as(
        ctx,
        word,
        PsError::Rangecheck,
        format!(
            "unknown option /{key}{of}{}{aside}",
            suggest(key, "options", keys)
        ),
    )
}

/// Refuse a value of `word`'s option `key` that is none of the names it
/// takes. A string with the same text counts, as `eq` has it.
pub(crate) fn one_of(
    ctx: &Shared,
    word: &str,
    key: &str,
    v: &Value,
    names: &[&str],
) -> Result<(), PsError> {
    let text = match v {
        Value::Name(n) => n.as_str(),
        Value::String(s) => std::str::from_utf8(s).unwrap_or_default(),
        _ => "",
    };
    if names.contains(&text) {
        return Ok(());
    }
    let near = closest(text, names.iter().copied())
        .map_or_else(|| ".".into(), |near| format!(": did you mean /{near}?"));
    fail_as(
        ctx,
        word,
        PsError::Rangecheck,
        format!(
            "unknown value {} for /{key}{near} /{key} takes /{}",
            crate::engine::short_repr(v),
            names.join(" /")
        ),
    )
}

/// A name in a component's /Params that its setup never read, close to one
/// it did.
pub(crate) struct NearMiss {
    /// The component, `/finale`, and the catalog entry it is made from.
    who: String,
    given: String,
    near: String,
}

/// The most names kept for one component, and pairs compared and remarks kept
/// for one movie: the search is outside the interpreter's budgets, so it is
/// kept small.
const MOST_NAMES: usize = 200;
const MOST_PAIRS: usize = 20_000;
const MOST_NOTES: usize = 8;
const LONGEST_NAME: usize = 40;

/// The innermost component asked for `name`, which it was given or was not.
pub(crate) fn note_param(c: &mut Ctx, name: &str, given: bool) {
    if given && !c.params_read.contains(name) {
        c.params_read.insert(name.to_string());
    }
    if let Some(comp) = c.comps.last_mut()
        && !comp.params.is_empty()
        && comp.asked.len() < MOST_NAMES
        && !comp.asked.contains(name)
    {
        comp.asked.insert(name.to_string());
    }
}

/// When a component's setup ends: the names it was given and did not read
/// that are close to one it read and was not given.
fn near_misses(c: &mut Ctx, who: &str, source: Option<&str>) {
    let Some(comp) = c.comps.last() else { return };
    let asked: Vec<&str> = comp
        .asked
        .iter()
        .map(String::as_str)
        .filter(|a| a.len() <= LONGEST_NAME && !comp.params.iter().any(|(k, _)| k == a))
        .collect();
    let folded: Vec<String> = asked.iter().map(|a| a.to_ascii_lowercase()).collect();
    let mut pairs = c.near_pairs;
    let mut found = Vec::new();
    for (given, _) in comp.params.iter().take(MOST_NAMES) {
        if given.len() > LONGEST_NAME || comp.asked.contains(given) {
            continue;
        }
        pairs += asked.len();
        if pairs > MOST_PAIRS {
            break;
        }
        // A capital apart is the same name; one letter apart says little of a
        // name of two or three.
        let small = given.to_ascii_lowercase();
        let at = folded.iter().position(|a| *a == small).or_else(|| {
            let near = closest(&small, folded.iter().map(String::as_str))?;
            (given.len() > 3).then(|| folded.iter().position(|a| a == near))?
        });
        let Some(near) = at.map(|k| asked[k]) else {
            continue;
        };
        // A catalog entry may read a name only for some other parameter's
        // value: a name its source looks up is one of its own.
        if !source.is_some_and(|s| crate::catalog::reads_param(s, given)) {
            found.push(NearMiss {
                who: who.to_string(),
                given: given.clone(),
                near: near.to_string(),
            });
        }
    }
    c.near_pairs = pairs;
    let room = MOST_NOTES.saturating_sub(c.near_params.len());
    c.near_params.extend(found.into_iter().take(room));
}

/// The remarks for `check`. A name that some component given it has read, in
/// setup or in a frame drawn since, is a name after all.
pub(crate) fn param_notes(c: &Ctx) -> Vec<String> {
    c.near_params
        .iter()
        .filter(|n| !c.params_read.contains(&n.given))
        .map(|n| {
            format!(
                "{} was given /{} in /Params and did not read it: did you mean /{}?",
                n.who, n.given, n.near
            )
        })
        .collect()
}

/// What became of names the movie had defined when `use` ran and the library
/// defined them too: a fact, for `check`'s warnings and under any error,
/// which may well be of something else (#820). `None` when there are none.
pub(crate) fn replaced(c: &Ctx) -> Option<String> {
    const MOST: usize = 4;
    let (first, lib) = c.replaced.first_key_value()?;
    let (what, them) = if c.replaced.len() == 1 {
        let what = format!(
            "`{first}` was already defined when `/{lib} use` ran, and the library's word of that name took its place"
        );
        (what, "it")
    } else {
        let named = (c.replaced.iter().take(MOST))
            .map(|(name, lib)| format!("`{name}` ({lib})"))
            .collect::<Vec<_>>()
            .join(", ");
        let more = match c.replaced.len().saturating_sub(MOST) {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        let what = format!(
            "names already defined when `use` loaded a library now have the library's words in their place: {named}{more}"
        );
        (what, "them")
    };
    Some(format!(
        "{what}. To keep your own, define {them} after `use`, or under another name (/{first}-x)"
    ))
}

/// `hint` with [`replaced`] after it.
pub(crate) fn with_replaced(ctx: &Shared, hint: Option<String>) -> Option<String> {
    match (hint, replaced(&ctx.borrow())) {
        (Some(h), Some(r)) => {
            let stop = if h.ends_with(['.', ')', '?']) {
                ""
            } else {
                "."
            };
            Some(format!("{h}{stop} Also: {r}"))
        }
        (h, r) => h.or(r),
    }
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    // /name /library .replaced -   a library's word took the place of one the
    //                          movie had defined. A name with a dot is private.
    reg(interp, ctx, ".replaced", |i, ctx| {
        let lib = i.pop_name()?.to_string();
        let name = i.pop_name()?.to_string();
        if !name.starts_with('.') {
            ctx.borrow_mut().replaced.insert(name, lib);
        }
        Ok(())
    });
    // opts /word .optcheck -   refuse options `place`, `instance`, `playlist`
    //                          or a playlist's /scene does not take. `place`
    //                          runs in every frame: one look at the
    //                          dictionary, natively.
    reg(interp, ctx, ".optcheck", |i, ctx| {
        let word = i.pop_name()?;
        let opts = i.pop_value()?;
        let (keys, usage) = match word.as_str() {
            "place" => (PLACE_KEYS, "/name << /At 2 >> place, or /name << >> place"),
            "instance" => (INSTANCE_KEYS, "/new /name << /Seed 2 >> instance"),
            "playlist" => (PLAYLIST_KEYS, "/name [ ... ] << >> playlist"),
            _ => (SCENE_KEYS, "[8 /name << /Seed 2 >>]"),
        };
        if !matches!(opts, Value::Dict(_)) {
            return fail_as(
                ctx,
                &word,
                PsError::Typecheck,
                format!("the options come last, as a dictionary: {usage}"),
            );
        }
        check(ctx, &word, &opts, keys)?;
        match (word.as_str(), opts.get("Clock"), opts.get("Orientation")) {
            ("playlist", Some(v), _) => {
                one_of(ctx, "playlist", "Clock", v, &["playlist", "signal"])
            }
            ("scene", _, Some(v)) if !matches!(v, Value::Null) => one_of(
                ctx,
                "playlist",
                "Orientation",
                v,
                &["landscape", "portrait"],
            ),
            _ => Ok(()),
        }
    });
    // /who src .nearparams -   a component's setup has ended: keep the names
    //                          in its /Params that look misspelt
    reg(interp, ctx, ".nearparams", |i, ctx| {
        let src = i.pop_value()?;
        let who = crate::engine::short_repr(&i.pop_value()?);
        let mut c = ctx.borrow_mut();
        match &src {
            Value::Name(entry) => {
                let who = format!("{who} (the catalog's /{entry})");
                near_misses(&mut c, &who, crate::catalog::source(entry));
            }
            _ => near_misses(&mut c, &who, None),
        }
        Ok(())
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
