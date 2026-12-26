//! A name of PostScript's or psanim's that the movie defined as its own and
//! that stands in the line that failed (#784). Said as a fact, not as the
//! cause. The interpreter says whether it is so; the movie's text says where,
//! and one that is not plain about it says nothing.

use std::collections::BTreeMap;

use pscat::Interp;
use pscat::host::{TraceFrame, Value};

use crate::Error;
use crate::engine::{MOVIE_FILE, PRELUDE_FILE};

/// PostScript text without its comments and what its strings hold, brackets
/// apart, on the same lines.
fn bare(source: &str) -> String {
    let (mut out, mut depth) = (String::new(), 0_usize);
    let (mut escaped, mut comment) = (false, false);
    for c in source.chars() {
        match c {
            '\n' => {
                comment = false;
                out.push(c);
            }
            _ if escaped || comment => {}
            // (A string's `(` stays, as the value it is.)
            '(' => {
                out.push_str([" ( ", ""][depth.min(1)]);
                depth += 1;
            }
            ')' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            '%' => comment = true,
            '{' | '}' | '[' | ']' => out.extend([' ', c, ' ']),
            _ => out.push(c),
        }
        escaped = depth > 0 && c == '\\' && !escaped;
    }
    out
}

/// What to say of the names in the line of the movie's text `source` that
/// failed. It runs PostScript only when the text defines one of them.
pub(crate) fn fact(
    interp: &mut Interp,
    source: &str,
    trace: &[TraceFrame],
    e: &Error,
) -> Option<String> {
    // The innermost code with a file, if that is the movie's text and not a
    // file it ran.
    let frame = (trace.iter()).find(|f| f.file.as_deref().is_some_and(|n| n != PRELUDE_FILE));
    let (file, line) = frame.map_or((&e.file, e.line), |f| (&f.file, f.line));
    let failed = line.filter(|_| file.as_deref().is_none_or(|n| n == MOVIE_FILE))?;
    let text = bare(source);
    // Each name of the line, with the lines that seem to define it.
    let line = text.lines().nth(failed.checked_sub(1)?)?;
    let mut names: BTreeMap<&str, Vec<usize>> =
        line.split_whitespace().map(|w| (w, Vec::new())).collect();
    for (k, line) in text.lines().enumerate() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let last = words.iter().rposition(|w| *w == "def").unwrap_or(0);
        for (at, pair) in words.windows(2).enumerate() {
            let defines = matches!(pair[1], "{" | "[") || at + 1 < last && pair[1] != "load";
            let name = pair[0].strip_prefix('/').filter(|_| defines);
            if let Some(lines) = name.and_then(|n| names.get_mut(n)) {
                lines.push(k + 1);
            }
        }
    }
    let said: Vec<String> = (names.iter())
        .filter_map(|(name, lines)| Some((name, lines.first().filter(|_| lines.len() == 1)?)))
        .take(20)
        .filter(|(name, _)| {
            let asked = interp.run_str(&format!("/{name} .ismovies"));
            let is = asked.is_ok() && matches!(interp.pop_value(), Ok(Value::Bool(true)));
            interp.clear_operands();
            is
        })
        .map(|(name, line)| format!("`{name}` (line {line})"))
        .collect();
    (!said.is_empty()).then(|| format!("This movie redefines {}.", said.join(" and ")))
}
