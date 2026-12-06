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
    ("turing", include_str!("../catalog/turing.ps")),
    ("twiddle", include_str!("../catalog/twiddle.ps")),
];

/// The audio visualizers of `widgets/visualizers/`, compiled in so that a
/// movie can place one as a component by name in every host, the browser
/// and the Mac's included, which read no files: `/neon /viz-neon component`.
/// They are not catalog entries (`psanim catalog` does not list them); the
/// showcase, which places the others, is not among them.
pub const VISUALIZERS: &[(&str, &str)] = &[
    ("bars", include_str!("../../../widgets/visualizers/bars.ps")),
    ("fire", include_str!("../../../widgets/visualizers/fire.ps")),
    (
        "fractal",
        include_str!("../../../widgets/visualizers/fractal.ps"),
    ),
    (
        "goniometer",
        include_str!("../../../widgets/visualizers/goniometer.ps"),
    ),
    (
        "harmonograph",
        include_str!("../../../widgets/visualizers/harmonograph.ps"),
    ),
    ("ink", include_str!("../../../widgets/visualizers/ink.ps")),
    (
        "lasers",
        include_str!("../../../widgets/visualizers/lasers.ps"),
    ),
    (
        "murmuration",
        include_str!("../../../widgets/visualizers/murmuration.ps"),
    ),
    ("neon", include_str!("../../../widgets/visualizers/neon.ps")),
    (
        "orrery",
        include_str!("../../../widgets/visualizers/orrery.ps"),
    ),
    ("pets", include_str!("../../../widgets/visualizers/pets.ps")),
    (
        "ridgelines",
        include_str!("../../../widgets/visualizers/ridgelines.ps"),
    ),
    (
        "scope",
        include_str!("../../../widgets/visualizers/scope.ps"),
    ),
    (
        "spectrum",
        include_str!("../../../widgets/visualizers/spectrum.ps"),
    ),
    (
        "starfield",
        include_str!("../../../widgets/visualizers/starfield.ps"),
    ),
    (
        "synthwave",
        include_str!("../../../widgets/visualizers/synthwave.ps"),
    ),
    (
        "tunnel",
        include_str!("../../../widgets/visualizers/tunnel.ps"),
    ),
    (
        "twiddle",
        include_str!("../../../widgets/visualizers/twiddle.ps"),
    ),
    (
        "waterfall",
        include_str!("../../../widgets/visualizers/waterfall.ps"),
    ),
];

/// The source of a catalog entry, by name, or of a visualizer, by its name
/// after `viz-`.
pub fn source(name: &str) -> Option<&'static str> {
    if let Some(v) = name.strip_prefix("viz-") {
        return VISUALIZERS.iter().find(|e| e.0 == v).map(|e| e.1);
    }
    CATALOG.iter().find(|e| e.0 == name).map(|e| e.1)
}

/// What an entry says about each of its parameters: the comment at the
/// end of the line that reads it (`/Style /ring param /style exch def  % /ring /dots`).
pub fn param_notes(source: &str) -> std::collections::BTreeMap<String, String> {
    let mut notes = std::collections::BTreeMap::new();
    for line in source.lines() {
        let line = line.trim_start();
        // The comment starts at the first % outside a (string), so `(%)` is code.
        let mut depth = 0i32;
        let Some(at) = line.char_indices().find_map(|(k, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                '%' if depth <= 0 => return Some(k),
                _ => {}
            }
            None
        }) else {
            continue;
        };
        let (code, note) = (&line[..at], &line[at + 1..]);
        if !code.split_whitespace().any(|w| w == "param") {
            continue;
        }
        if let Some(name) = code
            .strip_prefix('/')
            .and_then(|r| r.split_whitespace().next())
        {
            notes.insert(name.to_string(), note.trim().to_string());
        }
    }
    notes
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
