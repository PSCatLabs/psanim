//! A name of PostScript's or psanim's that the movie defined as its own and
//! that stands in the line that failed (#784). Said as a fact, not as the
//! cause. The interpreter says whether it is so; the movie's text says where,
//! and one that is not plain about it says nothing.

use std::collections::BTreeMap;

use pscat::Interp;
use pscat::host::{TraceFrame, Value};

use crate::Error;
use crate::engine::{MOVIE_FILE, PRELUDE_FILE};

/// A line of PostScript without its strings and comment, brackets apart.
fn bare(line: &str) -> String {
    let (mut out, mut depth, mut escaped) = (String::new(), 0_usize, false);
    for c in line.chars() {
        match c {
            _ if escaped => {}
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            '%' if depth == 0 => break,
            '{' | '}' | '[' | ']' if depth == 0 => out.extend([' ', c, ' ']),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
        escaped = c == '\\' && !escaped;
    }
    out
}

/// Whether `name`, where the interpreter stopped, is what userdict has, and
/// that is not what PostScript, psanim or a loaded library put there.
fn is_the_movies(interp: &mut Interp, name: &str) -> bool {
    // `bind` with systemdict on top: the movie's own `eq` is not used.
    let probe = format!(
        "systemdict begin systemdict userdict {{ end /{name} where {{ eq }} {{ pop false }} ifelse exch begin }} bind exec
        {{ userdict /.base get /{name} 2 copy known {{ get userdict /{name} get ne }} {{ exch pop systemdict exch known }} ifelse }} {{ false }} ifelse end"
    );
    let is = interp.run_str(&probe).is_ok() && matches!(interp.pop_value(), Ok(Value::Bool(true)));
    interp.clear_operands();
    is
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
    let text = bare(source.lines().nth(failed.checked_sub(1)?)?);
    // Each name of the line, with the lines that seem to define it.
    let mut names: BTreeMap<&str, Vec<usize>> =
        text.split_whitespace().map(|w| (w, Vec::new())).collect();
    for (k, line) in source.lines().enumerate() {
        let line = bare(line);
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
        .filter(|(name, _)| is_the_movies(interp, name))
        .map(|(name, line)| format!("`{name}` (line {line})"))
        .collect();
    (!said.is_empty()).then(|| format!("This movie redefines {}.", said.join(" and ")))
}
