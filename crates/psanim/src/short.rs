//! Which word of psanim's an error of too few operands is about (#841).
//!
//! `waffle` with nothing on the stack fails in the `astore` of its own first
//! line, a name the author never wrote. The interpreter's trace says what was
//! running, so the word is found after the fact: a word that is called right
//! costs nothing, and none needs a check of its own.

use pscat::host::TraceFrame;

use crate::api::{self, ApiEntry};
use crate::engine::{PRELUDE, PRELUDE_FILE};

/// The element of a procedure that was running: `>>> like this <<<`, a bound
/// operator (`--pop--`) by its name.
fn running(f: &TraceFrame) -> &str {
    let from = f.excerpt.split_once(">>> ").map_or("", |(_, rest)| rest);
    let element = from.split_once(" <<<").map_or(from, |(element, _)| element);
    operator(element).unwrap_or(element)
}

/// The operator an element is, when its procedure was bound: `--pop--`.
fn operator(element: &str) -> Option<&str> {
    element.strip_prefix("--")?.strip_suffix("--")
}

/// Whether the frame is of psanim's own code. The prelude's procedures say
/// which file they are from. A library's say none, and neither do a movie's
/// when made at run time (`[ /pop cvx ] cvx`), but a library's are bound:
/// what runs in them is an operator, a private name or a word.
fn ours(f: &TraceFrame) -> bool {
    match f.file.as_deref() {
        Some(file) => file == PRELUDE_FILE,
        None => {
            let element = running(f);
            f.excerpt.contains(">>> --")
                || element.starts_with('.')
                || api::lookup(element).is_some()
        }
    }
}

/// Whether what runs in the frame is a body it was given, which may be the
/// movie's.
fn runs_a_body(f: &TraceFrame) -> bool {
    matches!(running(f), "exec" | "run" | ".sysrun" | ".mguard") || named(f) == Some(".mkinst")
}

fn named(f: &TraceFrame) -> Option<&str> {
    f.procedure.as_deref()
}

/// The word whose definition the frame is in: by its name or, for a
/// procedure of the prelude's with none (a branch, a guarded body), by its
/// line. `.place` is what `place` guards.
fn word_of(f: &TraceFrame) -> Option<&'static ApiEntry> {
    if let Some(word) = named(f).and_then(api::lookup) {
        return Some(word);
    }
    let line = f.line.filter(|_| f.file.as_deref() == Some(PRELUDE_FILE))?;
    let above = PRELUDE.lines().take(line);
    let name = above
        .filter_map(|l| l.strip_prefix('/')?.split_whitespace().next())
        .last()?;
    api::lookup(name.strip_prefix('.').unwrap_or(name))
}

/// The word of psanim's that ran out of operands in `trace` (innermost
/// first), if the code that did is psanim's: the word the movie called, not
/// the operator or helper inside it. `None` when it is the movie's own code,
/// a body it gave to a word included. `command` is what failed.
///
/// A procedure is not in the trace once it runs its last element, so a word
/// that ends in a helper may be missing: then the movie's own line, if it is
/// there, has the call.
pub(crate) fn word(trace: &[TraceFrame], command: &str) -> Option<Short> {
    let only = |word: Option<&'static ApiEntry>| word.map(|word| Short { word, called: None });
    // The movie's own code, or a body the trace has no line for (the top
    // level of a component's file, `/exch load`): the command is an operator
    // of psanim's or PostScript's.
    if (trace.first()).is_none_or(|f| !ours(f) || running(f) != command) {
        return only(api::lookup(command));
    }
    let mut found: Option<(usize, &'static ApiEntry)> = None;
    let mut called = None;
    for (k, f) in trace.iter().enumerate() {
        if let Some((at, word)) = found {
            // A word that is another's first helper: `ink` calls `rgbof`.
            let direct = k == at + 1 && ours(f) && running(f) == word.name;
            if let Some(outer) = word_of(f).filter(|_| direct) {
                found = Some((k, outer));
                continue;
            }
            // The movie's line calls another word, which ran this one last.
            if k == at + 1 && !ours(f) {
                called = api::lookup(running(f)).filter(|w| w.name != word.name);
            }
            break;
        } else if !ours(f) {
            return only(api::lookup(running(f)));
        } else if k > 0 && runs_a_body(f) && command != "exec" {
            // (An `exec` with nothing to run had no body.)
            return None;
        } else {
            found = word_of(f).map(|word| (k, word));
        }
    }
    found.map(|(_, word)| Short { word, called })
}

/// A word that found too few operands.
#[derive(Clone, Copy)]
pub(crate) struct Short {
    pub word: &'static ApiEntry,
    /// The word on the movie's own line, when that is another: `word` is
    /// the last thing it did, itself or in a body it was given.
    called: Option<&'static ApiEntry>,
}

impl Short {
    /// The words it goes by.
    pub fn names(&self) -> impl Iterator<Item = &'static str> {
        [Some(self.word), self.called]
            .into_iter()
            .flatten()
            .map(|w| w.name)
    }
}

/// What to say of it.
pub(crate) fn hint(short: Short) -> String {
    let word = short.word;
    if let Some(by) = short.called {
        return format!(
            "`{}` ran `{}`, which found too few operands. Check what `{}` was given: it is called as `{}`, and `{}` as `{}`.",
            by.name, word.name, by.name, by.stack, word.name, word.stack
        );
    }
    let body = if word.stack.contains("proc") {
        ", and what the procedure given to it takes"
    } else {
        ""
    };
    format!(
        "`{}` found too few operands. It is called as `{}`: count what the lines before it leave on the stack{body}.",
        word.name, word.stack
    )
}
