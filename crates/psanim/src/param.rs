//! Values the host gives a program's `param`: from the command line
//! (`--param name=value`), the browser engine's `params` and the C library.
//!
//! A value may come from someone other than the program's author (a page's
//! URL, a form), so reading one never runs anything: the PostScript literal
//! reader here is a small scanner of its own that knows numbers, names,
//! strings, arrays, dictionaries, `true`, `false` and `null`, and refuses
//! the rest (procedures, `//name`, a name to run). Its size, nesting and
//! element count are bounded, and it does not recurse past [`MAX_DEPTH`].

use std::collections::HashMap;
use std::fmt;

use pscat::host::Value;

/// The longest value text accepted, in bytes.
pub const MAX_BYTES: usize = 1 << 20;
/// How deep arrays and dictionaries may nest.
pub const MAX_DEPTH: usize = 32;
/// How many values one parameter may hold, counting every element.
pub const MAX_VALUES: usize = 100_000;

/// A value for a program's `param`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Param {
    /// A real number (what a plain `--param n=3` gives).
    Number(f64),
    /// Text: a PostScript string.
    Text(String),
    /// An integer, as written inside a literal (`[1 2 3]`) or in JSON.
    Int(i64),
    Bool(bool),
    Null,
    /// A name, without its slash.
    Name(String),
    /// A literal array.
    Array(Vec<Param>),
    /// A dictionary whose keys are names, in the order given (a repeated
    /// key keeps its last value).
    Dict(Vec<(String, Param)>),
}

/// Why a parameter's value could not be read.
#[derive(Clone, Debug, PartialEq)]
pub struct ParamError(pub String);

impl fmt::Display for ParamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ParamError {}

fn err<T>(message: impl Into<String>) -> Result<T, ParamError> {
    Err(ParamError(message.into()))
}

impl Param {
    /// Read a value as text from a host: a number if it parses as one, else
    /// text. Never fails, and never reads a literal; this is the rule the
    /// browser's string values and the C library's `psanim_param` use.
    pub fn parse(text: &str) -> Param {
        text.parse::<f64>()
            .map_or_else(|_| Param::Text(text.to_string()), Param::Number)
    }

    /// Read a command-line value (`--param name=value`). A value that
    /// starts with `[`, `<<`, `/` or `(` is one PostScript literal, read by
    /// [`Param::literal`]; anything else is read as [`Param::parse`] reads
    /// it. Text that starts with one of those characters is written as a
    /// string: `(/tmp/a.png)`, `([SALE] today)`.
    pub fn from_command_line(text: &str) -> Result<Param, ParamError> {
        let b = text.as_bytes();
        let literal =
            matches!(b.first(), Some(b'[' | b'/' | b'(')) || (b.len() >= 2 && &b[..2] == b"<<");
        if literal {
            Param::literal(text)
        } else {
            Ok(Param::parse(text))
        }
    }

    /// Read one PostScript literal: a number, `/name`, `(string)`, `[ ... ]`,
    /// `<< /key value ... >>`, `true`, `false` or `null`. Nothing is run:
    /// a procedure, `//name`, a name to run or anything else is an error.
    /// A string must hold UTF-8 text.
    pub fn literal(text: &str) -> Result<Param, ParamError> {
        if text.len() > MAX_BYTES {
            return err(format!(
                "the value is {} bytes; at most {MAX_BYTES} are accepted",
                text.len()
            ));
        }
        let mut s = Scanner {
            src: text.as_bytes(),
            pos: 0,
            count: 0,
        };
        let v = s.value(0)?;
        s.skip_space();
        if s.pos < s.src.len() {
            return err(format!(
                "one value is expected; more follows at byte {}{}",
                s.pos, " (write text that starts with [, /, ( or << as a string: (/tmp/a.png))"
            ));
        }
        Ok(v)
    }

    /// Read a JSON value, as the browser engine's `params` give arrays and
    /// objects: an array is an array, an object a dictionary (its keys are
    /// names), a string is text (never a name), an integer is an integer and
    /// any other number a real.
    pub fn from_json(text: &str) -> Result<Param, ParamError> {
        if text.len() > MAX_BYTES {
            return err(format!(
                "the value is {} bytes; at most {MAX_BYTES} are accepted",
                text.len()
            ));
        }
        let v: serde_json::Value = serde_json::from_str(text)
            .map_err(|e| ParamError(format!("the value is not JSON: {e}")))?;
        let mut count = 0;
        from_json_value(&v, 0, &mut count)
    }

    /// The value as the interpreter's plain data.
    pub(crate) fn to_value(&self) -> Value {
        match self {
            Param::Number(n) => Value::Real(*n),
            Param::Text(s) => Value::String(s.clone().into_bytes()),
            Param::Int(i) => Value::Int(*i),
            Param::Bool(b) => Value::Bool(*b),
            Param::Null => Value::Null,
            Param::Name(n) => Value::Name(n.clone()),
            Param::Array(items) => Value::Array(items.iter().map(Param::to_value).collect()),
            Param::Dict(entries) => Value::Dict(
                entries
                    .iter()
                    .map(|(k, v)| (k.clone(), v.to_value()))
                    .collect(),
            ),
        }
    }
}

fn count_one(count: &mut usize) -> Result<(), ParamError> {
    *count += 1;
    if *count > MAX_VALUES {
        return err(format!("the value holds more than {MAX_VALUES} values"));
    }
    Ok(())
}

fn too_deep<T>() -> Result<T, ParamError> {
    err(format!(
        "arrays and dictionaries nest more than {MAX_DEPTH} deep"
    ))
}

/// A dictionary's entries in the order given, with an index so that a
/// repeated key replaces the earlier value (as `>>` and `put` do) in
/// constant time: a dictionary of many keys is not quadratic.
#[derive(Default)]
struct Entries {
    list: Vec<(String, Param)>,
    index: HashMap<String, usize>,
}

impl Entries {
    fn put(&mut self, key: String, value: Param) {
        match self.index.get(&key) {
            Some(&i) => self.list[i].1 = value,
            None => {
                self.index.insert(key.clone(), self.list.len());
                self.list.push((key, value));
            }
        }
    }
}

fn from_json_value(
    v: &serde_json::Value,
    depth: usize,
    count: &mut usize,
) -> Result<Param, ParamError> {
    use serde_json::Value as J;
    count_one(count)?;
    Ok(match v {
        J::Null => Param::Null,
        J::Bool(b) => Param::Bool(*b),
        J::Number(n) => match n.as_i64() {
            Some(i) => Param::Int(i),
            None => Param::Number(n.as_f64().unwrap_or(f64::NAN)),
        },
        J::String(s) => Param::Text(s.clone()),
        J::Array(items) => {
            if depth >= MAX_DEPTH {
                return too_deep();
            }
            Param::Array(
                items
                    .iter()
                    .map(|x| from_json_value(x, depth + 1, count))
                    .collect::<Result<_, _>>()?,
            )
        }
        J::Object(map) => {
            if depth >= MAX_DEPTH {
                return too_deep();
            }
            let mut entries = Vec::with_capacity(map.len());
            for (k, x) in map {
                if k.len() > 127 {
                    return err("a key is longer than 127 bytes, too long for a name");
                }
                // A JSON object's keys are already distinct.
                entries.push((k.clone(), from_json_value(x, depth + 1, count)?));
            }
            Param::Dict(entries)
        }
    })
}

struct Scanner<'a> {
    src: &'a [u8],
    pos: usize,
    count: usize,
}

fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\r' | b'\n' | b'\x0c' | b'\0')
}

fn is_delim(c: u8) -> bool {
    matches!(
        c,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

const TEXT_HINT: &str = "write /name for a name or (text) for text";

impl Scanner<'_> {
    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    /// Skip white space and `%` comments.
    fn skip_space(&mut self) {
        while let Some(c) = self.peek() {
            if is_space(c) {
                self.pos += 1;
            } else if c == b'%' {
                while let Some(c) = self.peek() {
                    if c == b'\n' || c == b'\r' {
                        break;
                    }
                    self.pos += 1;
                }
            } else {
                break;
            }
        }
    }

    /// The regular characters from here to the next space or delimiter.
    fn word(&mut self) -> &[u8] {
        let start = self.pos;
        while let Some(c) = self.peek() {
            if is_space(c) || is_delim(c) {
                break;
            }
            self.pos += 1;
        }
        &self.src[start..self.pos]
    }

    /// One value. `depth` is how many arrays and dictionaries enclose it.
    fn value(&mut self, depth: usize) -> Result<Param, ParamError> {
        self.skip_space();
        let at = self.pos;
        let Some(c) = self.peek() else {
            return err("a value is expected; there is none");
        };
        count_one(&mut self.count)?;
        match c {
            b'[' => {
                if depth >= MAX_DEPTH {
                    return too_deep();
                }
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.skip_space();
                    match self.peek() {
                        None => return err(format!("the array at byte {at} has no closing ]")),
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(Param::Array(items));
                        }
                        Some(_) => items.push(self.value(depth + 1)?),
                    }
                }
            }
            b'<' if self.src.get(self.pos + 1) == Some(&b'<') => {
                if depth >= MAX_DEPTH {
                    return too_deep();
                }
                self.pos += 2;
                let mut entries = Entries::default();
                loop {
                    self.skip_space();
                    let kat = self.pos;
                    match self.peek() {
                        None => {
                            return err(format!("the dictionary at byte {at} has no closing >>"));
                        }
                        Some(b'>') if self.src.get(self.pos + 1) == Some(&b'>') => {
                            self.pos += 2;
                            return Ok(Param::Dict(entries.list));
                        }
                        Some(_) => {
                            let Param::Name(key) = self.value(depth + 1)? else {
                                return err(format!(
                                    "a dictionary key must be a /name (byte {kat})"
                                ));
                            };
                            self.skip_space();
                            if self.src.get(self.pos..self.pos + 2) == Some(b">>")
                                || self.peek().is_none()
                            {
                                return err(format!("the key /{key} has no value (byte {kat})"));
                            }
                            let v = self.value(depth + 1)?;
                            entries.put(key, v);
                        }
                    }
                }
            }
            b'(' => self.string(),
            b'/' => {
                self.pos += 1;
                if self.peek() == Some(b'/') {
                    return err(format!(
                        "//name (byte {at}) looks a name up; only literal values are accepted"
                    ));
                }
                let w = self.word();
                if w.len() > 127 {
                    return err(format!("the name at byte {at} is longer than 127 bytes"));
                }
                // Delimiters are ASCII, so a run of UTF-8 between them is whole.
                let name = std::str::from_utf8(w)
                    .map_err(|_| ParamError(format!("the name at byte {at} is not UTF-8")))?;
                Ok(Param::Name(name.to_string()))
            }
            b'{' | b'}' => err(format!(
                "a procedure (byte {at}) is not accepted as a parameter; only literal values are"
            )),
            b'<' => err(format!(
                "a hex or base-85 string (byte {at}) is not accepted; write the text as (text)"
            )),
            b']' | b'>' | b')' => err(format!("'{}' at byte {at} closes nothing", c as char)),
            _ => {
                let w = self.word();
                let w = std::str::from_utf8(w).unwrap_or("?").to_string();
                match w.as_str() {
                    "true" => Ok(Param::Bool(true)),
                    "false" => Ok(Param::Bool(false)),
                    "null" => Ok(Param::Null),
                    _ => number(&w).ok_or_else(|| {
                        let shown: String = w.chars().take(40).collect();
                        ParamError(format!("'{shown}' (byte {at}) is not a value: {TEXT_HINT}"))
                    }),
                }
            }
        }
    }

    /// A `(...)` string, escapes read as PostScript reads them.
    fn string(&mut self) -> Result<Param, ParamError> {
        let at = self.pos;
        self.pos += 1;
        let mut out = Vec::new();
        let mut depth = 1usize;
        loop {
            let Some(c) = self.peek() else {
                return err(format!("the string at byte {at} has no closing )"));
            };
            self.pos += 1;
            match c {
                b'(' => {
                    depth += 1;
                    out.push(c);
                }
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(c);
                }
                b'\r' => {
                    // An end of line in a string is a newline, however written.
                    if self.peek() == Some(b'\n') {
                        self.pos += 1;
                    }
                    out.push(b'\n');
                }
                b'\\' => {
                    let Some(e) = self.peek() else {
                        return err(format!("the string at byte {at} has no closing )"));
                    };
                    self.pos += 1;
                    match e {
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut v = u32::from(e - b'0');
                            for _ in 0..2 {
                                match self.peek() {
                                    Some(d @ b'0'..=b'7') => {
                                        v = v * 8 + u32::from(d - b'0');
                                        self.pos += 1;
                                    }
                                    _ => break,
                                }
                            }
                            out.push((v & 0xff) as u8);
                        }
                        // A backslash ending a line joins the lines.
                        b'\n' => {}
                        b'\r' => {
                            if self.peek() == Some(b'\n') {
                                self.pos += 1;
                            }
                        }
                        other => out.push(other),
                    }
                }
                _ => out.push(c),
            }
        }
        String::from_utf8(out)
            .map(Param::Text)
            .map_err(|_| ParamError(format!("the string at byte {at} is not UTF-8 text")))
    }
}

/// A PostScript number in decimal: an integer (a real if it is too large
/// for one) or a real. Radix numbers (`16#FF`) are not read.
fn number(w: &str) -> Option<Param> {
    let b = w.as_bytes();
    let body = match b.first() {
        Some(b'+' | b'-') => &b[1..],
        _ => b,
    };
    if body.is_empty() {
        return None;
    }
    if body.iter().all(u8::is_ascii_digit) {
        return Some(match w.parse::<i64>() {
            Ok(i) => Param::Int(i),
            Err(_) => Param::Number(w.parse::<f64>().ok()?),
        });
    }
    // digits [. digits] or . digits, then an optional exponent.
    let mut i = 0;
    let digits = |i: &mut usize| {
        let s = *i;
        while *i < body.len() && body[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s
    };
    let whole = digits(&mut i);
    let mut frac = 0;
    if i < body.len() && body[i] == b'.' {
        i += 1;
        frac = digits(&mut i);
    }
    if whole + frac == 0 {
        return None;
    }
    if i < body.len() && (body[i] == b'e' || body[i] == b'E') {
        i += 1;
        if i < body.len() && (body[i] == b'+' || body[i] == b'-') {
            i += 1;
        }
        if digits(&mut i) == 0 {
            return None;
        }
    }
    if i != body.len() {
        return None;
    }
    let r = w.parse::<f64>().ok()?;
    r.is_finite().then_some(Param::Number(r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(s: &str) -> Param {
        Param::literal(s).unwrap_or_else(|e| panic!("{s}: {e}"))
    }

    fn bad(s: &str) -> String {
        match Param::literal(s) {
            Ok(v) => panic!("{s} read as {v:?}"),
            Err(e) => e.0,
        }
    }

    #[test]
    fn plain_values_read_as_before() {
        for (text, want) in [
            ("3", Param::Number(3.0)),
            ("0.5", Param::Number(0.5)),
            ("-1e3", Param::Number(-1000.0)),
            ("hello", Param::Text("hello".into())),
            ("", Param::Text(String::new())),
            ("12:34:56", Param::Text("12:34:56".into())),
            (" [1 2]", Param::Text(" [1 2]".into())),
            ("<x>", Param::Text("<x>".into())),
            ("{ evil }", Param::Text("{ evil }".into())),
            ("true", Param::Text("true".into())),
        ] {
            assert_eq!(Param::from_command_line(text), Ok(want.clone()), "{text}");
            assert_eq!(Param::parse(text), want, "{text}");
        }
    }

    #[test]
    fn literals() {
        assert_eq!(
            Param::from_command_line("[1 2.5 -3]").unwrap(),
            Param::Array(vec![Param::Int(1), Param::Number(2.5), Param::Int(-3)])
        );
        assert_eq!(lit("/sym"), Param::Name("sym".into()));
        assert_eq!(lit("/"), Param::Name(String::new()));
        assert_eq!(lit("/café"), Param::Name("café".into()));
        assert_eq!(lit("(/tmp/a.png)"), Param::Text("/tmp/a.png".into()));
        assert_eq!(lit("(a (b) c)"), Param::Text("a (b) c".into()));
        assert_eq!(lit(r"(\(\)\\\n\101\7)"), Param::Text("()\\\nA\u{7}".into()));
        assert_eq!(lit("(a\r\nb\rc)"), Param::Text("a\nb\nc".into()));
        assert_eq!(lit("(a\\\nb)"), Param::Text("ab".into()));
        assert_eq!(lit("(\\q)"), Param::Text("q".into()));
        assert_eq!(lit("(naïve ✓)"), Param::Text("naïve ✓".into()));
        assert_eq!(
            lit("[ [1 0 0] /amber (x) true false null ]"),
            Param::Array(vec![
                Param::Array(vec![Param::Int(1), Param::Int(0), Param::Int(0)]),
                Param::Name("amber".into()),
                Param::Text("x".into()),
                Param::Bool(true),
                Param::Bool(false),
                Param::Null,
            ])
        );
        assert_eq!(
            lit("<< /A 1 /B [2] /A 3 >>"),
            Param::Dict(vec![
                ("A".into(), Param::Int(3)),
                ("B".into(), Param::Array(vec![Param::Int(2)])),
            ])
        );
        assert_eq!(lit("[]"), Param::Array(vec![]));
        assert_eq!(lit("<<>>"), Param::Dict(vec![]));
        assert_eq!(
            lit("[1 % a comment ]\n 2]"),
            Param::Array(vec![Param::Int(1), Param::Int(2)])
        );
        assert_eq!(
            lit("[.5 5. +2 1E2]"),
            Param::Array(vec![
                Param::Number(0.5),
                Param::Number(5.0),
                Param::Int(2),
                Param::Number(100.0),
            ])
        );
        assert_eq!(
            lit("[99999999999999999999]"),
            Param::Array(vec![Param::Number(1e20)])
        );
        assert_eq!(
            lit("[1/a(b)[]]"),
            Param::Array(vec![
                Param::Int(1),
                Param::Name("a".into()),
                Param::Text("b".into()),
                Param::Array(vec![]),
            ])
        );
    }

    #[test]
    fn nothing_runs() {
        for s in [
            "[{ (x) print }]",
            "[1 2] { }",
            "[ 1 add ]",
            "[ //foo ]",
            "//foo",
            "/a /b",
            "[1 2] exec",
            "[ quit ]",
            "<< /A { } >>",
            "[ 16#FF ]",
            "[ <414243> ]",
            "[ <~abc~> ]",
            "[ 1e ]",
            "[ . ]",
            "[ - ]",
            "[ 1e999 ]",
            "[ inf nan ]",
        ] {
            bad(s);
        }
        assert!(bad("[{ }]").contains("procedure"));
        assert!(bad("[ run ]").contains("/name for a name"));
    }

    #[test]
    fn malformed() {
        for (s, says) in [
            ("[1 2", "no closing ]"),
            ("[1 2]]", "more follows"),
            ("(abc", "no closing )"),
            ("(abc\\", "no closing )"),
            ("<< /A 1", "no closing >>"),
            ("<< /A >>", "no value"),
            ("<< /A", "no value"),
            ("<< 1 2 >>", "key must be a /name"),
            ("<< (a) 2 >>", "key must be a /name"),
            ("[ ) ]", "closes nothing"),
            ("[ > ]", "closes nothing"),
            ("[ <41> ]", "hex"),
            ("( \\377 )", "UTF-8"),
            ("/a]", "more follows"),
            ("(/tmp) x", "more follows"),
        ] {
            let e = bad(s);
            assert!(e.contains(says), "{s}: {e}");
        }
        assert!(bad(&format!("/{}", "n".repeat(128))).contains("127"));
    }

    #[test]
    fn hostile_sizes_are_bounded() {
        let deep = "[".repeat(100_000);
        assert!(bad(&deep).contains("nest"));
        let deep = format!("{}{}", "[".repeat(MAX_DEPTH), "]".repeat(MAX_DEPTH));
        lit(&deep);
        let deeper = format!("{}{}", "[".repeat(MAX_DEPTH + 1), "]".repeat(MAX_DEPTH + 1));
        assert!(bad(&deeper).contains("nest"));
        let dicts = "<< /a ".repeat(MAX_DEPTH + 1);
        assert!(bad(&dicts).contains("nest"));
        let many = format!("[{}]", "0 ".repeat(MAX_VALUES));
        assert!(bad(&many).contains("more than"));
        let big = format!("({})", "x".repeat(MAX_BYTES));
        assert!(bad(&big).contains("at most"));
        // Many distinct keys, inside every bound: not quadratic.
        let started = std::time::Instant::now();
        let keys: String = (0..45_000).map(|i| format!("/k{i} 0 ")).collect();
        let Param::Dict(d) = lit(&format!("<<{keys}>>")) else {
            panic!("a dictionary")
        };
        assert_eq!(d.len(), 45_000);
        let keys: String = (0..45_000).map(|i| format!("\"k{i}\":0,")).collect();
        let Param::Dict(d) =
            Param::from_json(&format!("{{{}}}", keys.trim_end_matches(','))).unwrap()
        else {
            panic!("a dictionary")
        };
        assert_eq!(d.len(), 45_000);
        assert!(
            started.elapsed().as_secs_f64() < 5.0,
            "{:?}",
            started.elapsed()
        );
        let parens = format!("{}{}", "(".repeat(50_000), ")".repeat(50_000));
        assert_eq!(
            lit(&parens),
            Param::Text(format!("{}{}", "(".repeat(49_999), ")".repeat(49_999)))
        );
        assert!(bad(&"(".repeat(50_000)).contains("no closing )"));
    }

    /// A value as text with dictionaries in key order, to compare the
    /// reader's result with the interpreter's.
    fn canon(v: &Value) -> String {
        match v {
            Value::Array(items) => {
                format!(
                    "[{}]",
                    items.iter().map(canon).collect::<Vec<_>>().join(" ")
                )
            }
            Value::Dict(entries) => {
                let mut e: Vec<String> = entries
                    .iter()
                    .map(|(k, v)| format!("/{k} {}", canon(v)))
                    .collect();
                e.sort();
                format!("<<{}>>", e.join(" "))
            }
            Value::Real(r) => format!("{:?}", *r as f32),
            v => format!("{v:?}"),
        }
    }

    /// Everything the reader accepts, it reads as the interpreter's own
    /// scanner does: the same numbers, escapes, names and nesting.
    #[test]
    fn reads_as_the_interpreter_does() {
        let mut interp = pscat::Interp::new();
        for s in [
            "[1 2.5 -3 +4 .5 5. 1e2 1E-2 -0.0 99999999999999999999]",
            "[2147483647 2147483648 -2147483648 -2147483649]",
            "[9223372036854775807 -9223372036854775808 9223372036854775808]",
            "/sym",
            "/",
            "/café",
            "(a (b) c)",
            r"(\(\)\\\n\r\t\b\f\101\7\0123\q)",
            "(a\r\nb\rc\nd)",
            "(a\\\nb\\\r\nc)",
            "(naïve ✓)",
            "[ [1 0 0] /amber (x) true false null ]",
            "<< /A 1 /B [2 <</C (d)>>] /A 3 >>",
            "[]",
            "<<>>",
            "[1 % a comment ]\n 2]",
            "[1/a(b)[]<</k/v>>]",
            "\t[ 1\x0c2 ]\n",
        ] {
            let ours = Param::literal(s).unwrap_or_else(|e| panic!("{s}: {e}"));
            interp.clear_operands();
            interp.run_str(s).unwrap_or_else(|e| panic!("{s}: {e:?}"));
            let theirs = interp.pop_value().expect("a value");
            assert_eq!(canon(&ours.to_value()), canon(&theirs), "{s}");
        }
    }

    #[test]
    fn json() {
        assert_eq!(
            Param::from_json(r#"[1, 2.5, "dusk", true, null, {"Grid": [3, 4]}]"#).unwrap(),
            Param::Array(vec![
                Param::Int(1),
                Param::Number(2.5),
                Param::Text("dusk".into()),
                Param::Bool(true),
                Param::Null,
                Param::Dict(vec![(
                    "Grid".into(),
                    Param::Array(vec![Param::Int(3), Param::Int(4)])
                )]),
            ])
        );
        assert_eq!(
            Param::from_json(r#"{"a": 1, "a": 2}"#).unwrap(),
            Param::Dict(vec![("a".into(), Param::Int(2))])
        );
        for s in ["[1, 2", "{", "", "[1,]", "{1: 2}", "NaN", "[1e999]"] {
            assert!(Param::from_json(s).is_err(), "{s}");
        }
        let deep = format!("{}{}", "[".repeat(MAX_DEPTH + 1), "]".repeat(MAX_DEPTH + 1));
        assert!(Param::from_json(&deep).unwrap_err().0.contains("nest"));
        assert!(Param::from_json(&"[".repeat(100_000)).is_err());
        let many = format!("[{}0]", "0,".repeat(MAX_VALUES));
        assert!(Param::from_json(&many).unwrap_err().0.contains("more than"));
        let long_key = format!(r#"{{"{}": 1}}"#, "k".repeat(128));
        assert!(Param::from_json(&long_key).is_err());
    }
}
