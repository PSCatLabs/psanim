//! The catalog: ready-made animated elements, compiled in.
//!
//! Each entry is a movie file (`crates/psanim/catalog/NAME.ps`) with its
//! own declaration, parameters and scene. It runs on its own (`psanim
//! check`, `psanim sheet`), and a movie places it as a component:
//! `/busy /spinner component`, then `/busy << /Box [..] >> place`.

use pscat::Interp;
use pscat::PsError;
use pscat::host::Value;

use crate::ops::{Shared, fail, reg};

/// Every catalog entry: its name and its source.
pub const CATALOG: &[(&str, &str)] = &[
    ("automaton", include_str!("../catalog/automaton.ps")),
    ("chat", include_str!("../catalog/chat.ps")),
    ("clock-analog", include_str!("../catalog/clock-analog.ps")),
    ("clock-digital", include_str!("../catalog/clock-digital.ps")),
    ("clock-ledsign", include_str!("../catalog/clock-ledsign.ps")),
    ("clock-morph", include_str!("../catalog/clock-morph.ps")),
    ("confetti", include_str!("../catalog/confetti.ps")),
    ("counter", include_str!("../catalog/counter.ps")),
    ("crawl", include_str!("../catalog/crawl.ps")),
    ("credits", include_str!("../catalog/credits.ps")),
    ("dancers", include_str!("../catalog/dancers.ps")),
    ("dashboard", include_str!("../catalog/dashboard.ps")),
    ("dotmatrix", include_str!("../catalog/dotmatrix.ps")),
    ("eyes", include_str!("../catalog/eyes.ps")),
    ("fire", include_str!("../catalog/fire.ps")),
    ("fireworks", include_str!("../catalog/fireworks.ps")),
    ("gauge", include_str!("../catalog/gauge.ps")),
    ("horizon", include_str!("../catalog/horizon.ps")),
    ("ledmatrix", include_str!("../catalog/ledmatrix.ps")),
    ("odometer", include_str!("../catalog/odometer.ps")),
    ("pipeline", include_str!("../catalog/pipeline.ps")),
    ("progress", include_str!("../catalog/progress.ps")),
    ("spinner", include_str!("../catalog/spinner.ps")),
    ("splitflap", include_str!("../catalog/splitflap.ps")),
    ("stat", include_str!("../catalog/stat.ps")),
    ("status", include_str!("../catalog/status.ps")),
    ("terminal", include_str!("../catalog/terminal.ps")),
    ("testdots", include_str!("../catalog/testdots.ps")),
    ("timeseries", include_str!("../catalog/timeseries.ps")),
    ("titlecard", include_str!("../catalog/titlecard.ps")),
    ("turing", include_str!("../catalog/turing.ps")),
    ("twiddle", include_str!("../catalog/twiddle.ps")),
];

/// One visualizer: its name and its source, read from the directory
/// `build.rs` found (`catalog/visualizers`, through the symlink, or
/// `widgets/visualizers` where a checkout has no symlinks).
macro_rules! viz {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!(env!("PSANIM_VISUALIZERS_DIR"), "/", $name, ".ps")),
        )
    };
}

/// The audio visualizers of `widgets/visualizers/`, compiled in so that a
/// movie can place one as a component by name in every host, the browser
/// and the Mac's included, which read no files: `/neon /viz-neon component`.
/// They are not catalog entries (`psanim catalog` does not list them); the
/// showcase, which places the others, is not among them.
pub const VISUALIZERS: &[(&str, &str)] = &[
    viz!("bars"),
    viz!("fire"),
    viz!("fractal"),
    viz!("goniometer"),
    viz!("harmonograph"),
    viz!("ink"),
    viz!("lasers"),
    viz!("murmuration"),
    viz!("neon"),
    viz!("orrery"),
    viz!("pets"),
    viz!("ridgelines"),
    viz!("scope"),
    viz!("spectrum"),
    viz!("starfield"),
    viz!("synthwave"),
    viz!("tunnel"),
    viz!("twiddle"),
    viz!("waterfall"),
];

/// The source of a catalog entry, by name, or of a visualizer, by its name
/// after `viz-`. The read is recorded ([`crate::embedded`]): this is the
/// only place a source leaves the two tables.
pub fn source(name: &str) -> Option<&'static str> {
    let (key, src) = if let Some(v) = name.strip_prefix("viz-") {
        let e = VISUALIZERS.iter().find(|e| e.0 == v)?;
        (format!("viz:{}", e.0), e.1)
    } else {
        let e = CATALOG.iter().find(|e| e.0 == name)?;
        (format!("catalog:{}", e.0), e.1)
    };
    crate::embedded::record(&key, src);
    Some(src)
}

/// A line's code and the comment at its end. The comment starts at the
/// first % outside a (string), so `(%)` is code.
fn code_and_note(line: &str) -> Option<(&str, &str)> {
    let mut depth = 0i32;
    let at = line.char_indices().find_map(|(k, c)| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '%' if depth <= 0 => return Some(k),
            _ => {}
        }
        None
    })?;
    Some((&line[..at], line[at + 1..].trim()))
}

/// The name a line of code starts with, without its slash.
fn first_name(code: &str) -> Option<&str> {
    code.strip_prefix('/')?.split_whitespace().next()
}

/// Whether an entry's source has a line that reads the parameter `name`:
/// `/Style /ring param /style exch def`.
pub(crate) fn reads_param(source: &str, name: &str) -> bool {
    source.lines().any(|line| {
        let line = line.trim_start();
        first_name(line) == Some(name) && line.split_whitespace().any(|w| w == "param")
    })
}

/// What an entry says about each of its parameters: the comment at the
/// end of the line that reads it (`/Style /ring param /style exch def  % /ring /dots`).
pub fn param_notes(source: &str) -> std::collections::BTreeMap<String, String> {
    let mut notes = std::collections::BTreeMap::new();
    for line in source.lines() {
        let Some((code, note)) = code_and_note(line.trim_start()) else {
            continue;
        };
        if !code.split_whitespace().any(|w| w == "param") {
            continue;
        }
        if let Some(name) = first_name(code) {
            notes.insert(name.to_string(), note.to_string());
        }
    }
    notes
}

/// What an entry says about each value it publishes: the comment at the end
/// of its line in the declaration's `/Publish <<`, or `/Publish { <<` for
/// values worked out later in setup, one value a line, closed by a line that
/// starts with `>>`.
pub fn publish_notes(source: &str) -> std::collections::BTreeMap<String, String> {
    source
        .lines()
        .map(str::trim_start)
        .skip_while(|l| !l.starts_with("/Publish <<") && !l.starts_with("/Publish { <<"))
        .skip(1)
        .take_while(|l| !l.starts_with(">>"))
        .filter_map(|l| {
            let (code, note) = code_and_note(l)?;
            Some((first_name(code)?.to_string(), note.to_string()))
        })
        .collect()
}

pub(crate) fn install(interp: &mut Interp, ctx: &Shared) {
    // /name .catknown bool
    reg(interp, ctx, ".catknown", |i, _| {
        let known = matches!(i.pop_value()?, Value::Name(n) if source(&n).is_some());
        i.push_bool(known);
        Ok(())
    });
    // /name .catsource (source)
    reg(interp, ctx, ".catsource", |i, ctx| {
        let name = match i.pop_value()? {
            Value::Name(n) => n,
            _ => return Err(PsError::Typecheck),
        };
        match source(&name) {
            Some(src) => {
                ctx.borrow_mut().options_given.entry(src);
                i.push_string(src.as_bytes());
                Ok(())
            }
            None => fail(
                ctx,
                PsError::Undefined(name.clone()),
                format!(
                    "the catalog has no entry /{name}. Entries: {}. `psanim catalog` lists them.",
                    CATALOG
                        .iter()
                        .map(|e| format!("/{}", e.0))
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            ),
        }
    });
}
