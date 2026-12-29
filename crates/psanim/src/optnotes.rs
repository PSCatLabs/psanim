//! What `psanim check` says of an option a library word does not know:
//! `<< /Colour (red) >> bars` draws the bars and passes over /Colour (#840).
//!
//! Each library word that takes a dictionary of options starts with
//! `.optnote`, which gives the keys here. Which keys a word knows is read
//! from the library's own source, so there is no second list to keep: every
//! capitalised literal name in the word's definition and in the ones it
//! calls. That is a few names too many (`/FontMatrix`), never one too few.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use pscat::host::Value;

use crate::api;
use crate::error::closest;

/// The most calls told apart, keys kept of one and remarks made.
const MOST_CALLS: usize = 256;
const MOST_KEYS: usize = 64;
const MOST_NOTES: usize = 8;
/// The longest file looked through for the keys it reads.
const MOST_BYTES: u64 = 4 << 20;

/// The options library words were given: each word with each set of keys,
/// once, in the order they came.
#[derive(Debug, Default)]
pub(crate) struct Given {
    calls: Vec<(String, BTreeSet<String>)>,
    /// Values outside a fixed list: the key, the value, and what to say.
    values: BTreeMap<(String, String), String>,
    /// The files run and the catalog entries used: their text may read keys
    /// of its own, as the movie's may.
    files: BTreeSet<PathBuf>,
    entries: BTreeSet<&'static str>,
}

impl Given {
    pub fn file(&mut self, path: PathBuf) {
        if self.files.len() < MOST_CALLS {
            self.files.insert(path);
        }
    }

    pub fn entry(&mut self, text: &'static str) {
        self.entries.insert(text);
    }

    pub fn note(&mut self, word: &str, keys: impl Iterator<Item = String>) {
        let keys: BTreeSet<String> = keys.take(MOST_KEYS).collect();
        let new = |g: &(String, BTreeSet<String>)| g.0 != word || g.1 != keys;
        if self.calls.len() < MOST_CALLS && self.calls.iter().all(new) {
            self.calls.push((word.to_string(), keys));
        }
    }

    /// `word`'s option `key` was given `v`, and takes one of `names`. A
    /// string of the same text counts, as `eq` has it.
    pub fn value(&mut self, word: &str, key: &str, v: &Value, names: &[Value]) {
        let text = match v {
            Value::Name(n) => n.as_str(),
            Value::String(s) => std::str::from_utf8(s).unwrap_or_default(),
            _ => "",
        };
        let names: Vec<&str> = (names.iter())
            .filter_map(|n| match n {
                Value::Name(n) => Some(n.as_str()),
                _ => None,
            })
            .collect();
        if names.contains(&text) || self.values.len() >= MOST_NOTES {
            return;
        }
        let shown = crate::engine::short_repr(v);
        let near = nearest(text, names.iter().copied())
            .map_or_else(|| ".".into(), |near| format!(": did you mean /{near}?"));
        let line = format!(
            "`{word}` was given {shown} for /{key}, a value it does not know{near} /{key} takes /{}",
            names.join(" /")
        );
        self.values.entry((key.to_string(), shown)).or_insert(line);
    }

    /// One line for each value outside its list, and for each key a word was
    /// given and does not know. A dictionary may be for several readers: a
    /// key is left out when another word given the same keys knows it, or
    /// when the movie's own text reads it: `movie`, or a file it ran. `roots`
    /// are the folders the movie may read from (canonical), if it is confined.
    pub fn warnings(&self, movie: &str, roots: Option<&[PathBuf]>) -> Vec<String> {
        let mut out: Vec<String> = self.values.values().cloned().collect();
        if self.calls.is_empty() {
            return out;
        }
        let source = Source::read();
        let mut known: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (word, _) in &self.calls {
            known.entry(word).or_insert_with(|| source.known(word));
        }
        let files: Vec<String> = self
            .files
            .iter()
            .filter_map(|p| text_of(p, roots))
            .collect();
        let texts = || {
            std::iter::once(movie)
                .chain(files.iter().map(String::as_str))
                .chain(self.entries.iter().copied())
        };
        let testers: BTreeSet<&str> = texts().flat_map(testers_in).collect();
        let own: BTreeSet<&str> = texts().flat_map(|t| read_in(t, &testers)).collect();
        let mut said = BTreeSet::new();
        for (word, keys) in &self.calls {
            for key in keys {
                let taken = own.contains(key.as_str())
                    || (self.calls.iter())
                        .any(|(w, k)| k == keys && known[w.as_str()].contains(key.as_str()));
                if !taken && said.insert((keys, key)) && out.len() < MOST_NOTES {
                    out.push(say(word, key, &source.offered(word)));
                }
            }
        }
        out
    }
}

/// The lines `textflow` set smaller than the /Size they asked for (#756).
#[derive(Debug, Default)]
pub(crate) struct Shrunk(Vec<Small>);

/// The smallest of the lines with one text or one /Size: a size that is
/// animated, or a text that counts, is said once.
#[derive(Debug)]
struct Small {
    text: String,
    asked: f64,
    used: f64,
    /// The line is too wide for its box, not the stack too tall.
    wide: bool,
    others: BTreeSet<String>,
}

impl Shrunk {
    /// A line with `text` asked for size `asked`, fits its box's width at
    /// `fits` and came out at `used`. Less than a hundredth is not seen.
    pub fn line(&mut self, text: String, asked: f64, fits: f64, used: f64) {
        if used >= 0.99 * asked {
            return;
        }
        let wide = fits <= used;
        let same = |s: &&mut Small| s.wide == wide && (s.text == text || s.asked == asked);
        let Some(s) = self.0.iter_mut().find(same) else {
            if self.0.len() < MOST_NOTES {
                let others = BTreeSet::new();
                self.0.push(Small {
                    text,
                    asked,
                    used,
                    wide,
                    others,
                });
            }
            return;
        };
        let smaller = used * s.asked < s.used * asked;
        let other = if smaller {
            (s.asked, s.used) = (asked, used);
            std::mem::replace(&mut s.text, text)
        } else {
            text
        };
        if s.others.len() < MOST_KEYS {
            s.others.insert(other);
        }
    }

    pub fn notes(&self) -> Vec<String> {
        let size = |v: f64| (v * 10.0).round() / 10.0;
        let line = |s: &Small| {
            let why = if s.wide {
                "the line is too wide for its box"
            } else {
                "the stack is too tall for its box"
            };
            let more = match s.others.iter().filter(|t| **t != s.text).count() {
                0 => String::new(),
                1 => " (another line as well)".into(),
                n => format!(" ({n} other lines as well)"),
            };
            let (asked, used) = (size(s.asked), size(s.used));
            format!(
                "`textflow` set {} at size {used}, not at its /Size {asked}: {why}{more}",
                s.text
            )
        };
        self.0.iter().map(line).collect()
    }
}

/// The one of `names` that `text` was meant for: a capital apart, two letters
/// changed over, or [`closest`].
fn nearest<'a>(text: &str, names: impl Iterator<Item = &'a str> + Clone) -> Option<&'a str> {
    let letters = |k: &str| {
        let mut l: Vec<u8> = k.bytes().map(|b| b.to_ascii_lowercase()).collect();
        l.sort_unstable();
        l
    };
    names
        .clone()
        .find(|k| letters(k) == letters(text))
        .or_else(|| closest(text, names))
}

fn say(word: &str, key: &str, offer: &BTreeSet<&str>) -> String {
    let near = nearest(key, offer.iter().copied());
    match near {
        Some(near) => {
            format!("`{word}` was given /{key}, an option it does not know: did you mean /{near}?")
        }
        None => format!(
            "`{word}` was given /{key}, an option it does not know. It takes /{}",
            offer.iter().copied().collect::<Vec<_>>().join(" /")
        ),
    }
}

/// Every `/Name` with a capital in `text`.
fn keys_in(text: &str) -> impl Iterator<Item = &str> {
    text.split('/').skip(1).filter_map(|rest| {
        let end = rest
            .find(|c: char| !c.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        rest[..end]
            .starts_with(|c: char| c.is_ascii_uppercase())
            .then_some(&rest[..end])
    })
}

/// A file's text, if it is a plain file of a movie's size and inside
/// `roots`: a movie may name a file it is refused, and what is in that one
/// must not show in what `check` says.
fn text_of(path: &Path, roots: Option<&[PathBuf]>) -> Option<String> {
    let path = std::fs::canonicalize(path).ok()?;
    if roots.is_some_and(|dirs| !dirs.iter().any(|d| path.starts_with(d))) {
        return None;
    }
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MOST_BYTES {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The procedures of a text that look for a key they are handed: `/opt { 3
/// 1 roll 2 copy known { get exch pop } { pop pop } ifelse } def`.
fn testers_in(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (name, body) in definitions(text) {
        if body.contains(&"known") {
            found.push(name);
        }
    }
    found
}

/// The names a movie's text reads from a dictionary. A bare `Tint` may be
/// one, with the dictionary open. `/Tint` is one when what follows looks for
/// it (`/Tint get`, `/Tint 2 copy known`, `o /Tint .5 opt`, `opt` being one
/// of `testers`), and anywhere but in a `<< >>` unless `put` or `def` gives
/// it a value there. A key too many keeps a remark back; one too few makes a
/// false one.
fn read_in<'a>(movie: &'a str, testers: &BTreeSet<&str>) -> BTreeSet<&'a str> {
    let tokens: Vec<&str> = tokens(movie).collect();
    let ends = ends(&tokens);
    let mut read = BTreeSet::new();
    let mut open: Vec<&str> = Vec::new();
    for (k, t) in tokens.iter().enumerate() {
        match *t {
            "{" | "<<" => open.push(t),
            "}" | ">>" => {
                open.pop();
            }
            _ => {}
        }
        let Some(key) = t.strip_prefix('/') else {
            read.insert(*t);
            continue;
        };
        let mut after = outline(&tokens, &ends, k + 1);
        // `/Tint { get } stopped { ... } if def`: a procedure that is run,
        // not the value, may be what reads it.
        let runs = after.contains(&"{") && !matches!(after[..], ["{", "put" | "def", ..]);
        after.retain(|t| *t != "{");
        let looked_for = matches!(after.first(), Some(&("get" | "eq" | "ne" | "load")))
            || after.windows(2).any(|w| w == ["exch", "get"])
            || (after.iter()).any(|t| matches!(*t, "known" | "where") || testers.contains(t));
        let given = !runs && after.iter().any(|t| matches!(*t, "put" | "def"));
        if looked_for || (open.last() != Some(&"<<") && !given) {
            read.insert(key);
        }
    }
    read
}

/// For each token that opens an array, a procedure or a dictionary, where the
/// one that closes it is (the end, if none does); for any other, itself.
fn ends(tokens: &[&str]) -> Vec<usize> {
    let mut ends: Vec<usize> = (0..tokens.len()).collect();
    let mut open = Vec::new();
    for (k, t) in tokens.iter().enumerate() {
        match *t {
            "{" | "[" | "<<" => {
                ends[k] = tokens.len();
                open.push(k);
            }
            "}" | "]" | ">>" => {
                if let Some(from) = open.pop() {
                    ends[from] = k;
                }
            }
            _ => {}
        }
    }
    ends
}

/// What follows a name, from token `from` up to the next name or the end of
/// what encloses it: the first object may be a name, being its value. An array
/// or a dictionary is left out whole and a procedure is its `{`, stepped over
/// by `ends` so that a text nested deep takes no longer than a flat one.
fn outline<'a>(tokens: &[&'a str], ends: &[usize], from: usize) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut k = from;
    while let Some(t) = tokens.get(k) {
        match *t {
            "}" | "]" | ">>" => break,
            "[" | "<<" => {}
            t if t.starts_with('/') && k > from => break,
            t => out.push(t),
        }
        k = ends[k] + 1;
    }
    out
}

/// Each procedure a text defines, with the tokens of its body.
fn definitions(text: &str) -> Vec<(&str, Vec<&str>)> {
    let mut defs = Vec::new();
    let mut open: Option<(&str, i32, Vec<&str>)> = None;
    let mut last = "";
    for t in tokens(text) {
        if let Some((_, depth, body)) = &mut open {
            match t {
                "{" => *depth += 1,
                "}" => *depth -= 1,
                _ => body.push(t),
            }
            if *depth == 0
                && let Some((name, _, body)) = open.take()
            {
                defs.push((name, body));
            }
        } else if t == "{"
            && let Some(name) = last.strip_prefix('/')
        {
            open = Some((name, 1, Vec::new()));
        }
        // `/table [ { ... } ] def` is read as well.
        if t != "[" {
            last = t;
        }
    }
    defs
}

/// The libraries' definitions: each name with its body, comments and
/// strings left out.
struct Source(HashMap<&'static str, Vec<&'static str>>);

impl Source {
    fn read() -> Source {
        let mut defs = HashMap::new();
        for (_, text, _) in crate::vocab::LIBRARIES {
            for (name, body) in definitions(text) {
                defs.entry(name).or_insert(body);
            }
        }
        Source(defs)
    }

    /// The keys `word` may read, itself or in what it calls.
    fn keys(&self, word: &str) -> BTreeSet<&'static str> {
        let mut keys = BTreeSet::new();
        let mut seen = BTreeSet::new();
        let mut todo: Vec<&str> = vec![word];
        while let Some(w) = todo.pop() {
            let Some(body) = self.0.get(w) else { continue };
            if !seen.insert(w.to_string()) {
                continue;
            }
            for t in body {
                match t.strip_prefix('/') {
                    Some(k) if k.starts_with(|c: char| c.is_ascii_uppercase()) => {
                        keys.insert(k);
                    }
                    Some(_) => {}
                    None => todo.push(t),
                }
            }
        }
        keys
    }

    /// The keys that are no mistake in `word`'s options: the ones it reads,
    /// and those of the words with options that its entry in the vocabulary
    /// table refers to ("opts as for `credits`"), which one dictionary is
    /// often given to.
    fn known(&self, word: &str) -> BTreeSet<&'static str> {
        let mut keys = self.keys(word);
        for other in self.referred(word) {
            keys.extend(self.keys(other.name));
        }
        keys
    }

    /// The words with options of their own that `word`'s entry names.
    fn referred(&self, word: &str) -> Vec<&'static api::ApiEntry> {
        let summary = api::lookup(word).map_or("", |e| e.summary);
        (summary.split('`').skip(1).step_by(2))
            .filter(|w| self.0.get(w).is_some_and(|b| notes(b)))
            .filter_map(api::lookup)
            .collect()
    }

    /// The keys worth offering: the ones it knows that its entry names, or
    /// the entries that refers to (`/Speed`, for `creditsduration`).
    fn offered(&self, word: &str) -> BTreeSet<&'static str> {
        let known = self.known(word);
        (api::lookup(word).into_iter())
            .chain(self.referred(word))
            .flat_map(|e| keys_in(e.summary))
            .filter(|k| known.contains(k))
            .collect()
    }
}

/// Whether a definition starts with a note of its options.
fn notes(body: &[&str]) -> bool {
    body.iter().any(|t| matches!(*t, ".optnote" | ".tlnote"))
}

/// The names, numbers, braces, brackets and `<<` `>>` of PostScript text.
fn tokens(text: &str) -> impl Iterator<Item = &str> {
    let b = text.as_bytes();
    let mut i = 0;
    std::iter::from_fn(move || {
        while i < b.len() {
            let from = i;
            i += 1;
            match b[from] {
                b'%' => {
                    while i < b.len() && b[i] != b'\n' {
                        i += 1;
                    }
                }
                b'(' => {
                    let mut depth = 1;
                    while i < b.len() && depth > 0 {
                        match b[i] {
                            b'\\' => i += 1,
                            b'(' => depth += 1,
                            b')' => depth -= 1,
                            _ => {}
                        }
                        i += 1;
                    }
                }
                b'{' | b'}' | b'[' | b']' => return Some(&text[from..i]),
                c @ (b'<' | b'>') if b.get(i) == Some(&c) => {
                    i += 1;
                    return Some(&text[from..i]);
                }
                c if c.is_ascii_whitespace() || b"<>)".contains(&c) => {}
                _ => {
                    while i < b.len()
                        && !b[i].is_ascii_whitespace()
                        && !b"[]<>(){}/%".contains(&b[i])
                    {
                        i += 1;
                    }
                    return Some(&text[from..i]);
                }
            }
        }
        None
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words that start with a note, by their definitions.
    fn noted(source: &Source) -> Vec<&'static str> {
        (source.0.iter())
            .filter(|(name, body)| !name.starts_with('.') && notes(body))
            .map(|(name, _)| *name)
            .collect()
    }

    /// Library words that take options and need no note: they refuse what
    /// they do not know, or take whatever they are given on purpose.
    const OTHERS: &[(&str, &str)] = &[
        ("kinetic", "its spec is a motion's, which is refused"),
        ("textflow", "refuses a key or value it does not know"),
    ];

    #[test]
    fn every_library_word_with_options_notes_them() {
        let source = Source::read();
        let noted = noted(&source);
        assert!(noted.len() > 30, "{noted:?}");
        for e in api::API {
            let takes = (e.stack.split_whitespace())
                .take_while(|w| *w != e.name)
                .any(|w| w.contains("opts") || w.contains("dict"));
            if api::library_of(e.category).is_none() || !takes {
                continue;
            }
            let other = OTHERS.iter().any(|(w, _)| *w == e.name);
            let refuses = (source.0.get(e.name)).is_some_and(|b| b.contains(&"raise"));
            assert!(
                noted.contains(&e.name) || other || refuses || e.name == "worldnew",
                "`{}` ({}) takes options: start it with `.optnote`",
                e.name,
                e.stack
            );
        }
    }

    /// What the vocabulary table offers for a word, the word reads: a key
    /// documented and not found in the source would be a false alarm.
    #[test]
    fn a_documented_key_is_one_the_library_reads() {
        let source = Source::read();
        let mut wrong = Vec::new();
        for word in noted(&source) {
            let known = source.known(word);
            let entry = api::lookup(word).unwrap();
            for key in keys_in(entry.summary) {
                if !known.contains(key) && !ELSEWHERE.contains(&(word, key)) {
                    wrong.push((word, key));
                }
            }
            if source.offered(word).is_empty() {
                wrong.push((word, "offers nothing"));
            }
        }
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// Names an entry mentions that are another word's, or another operand's.
    const ELSEWHERE: &[(&str, &str)] = &[
        ("barcues", "Cues"),
        ("hbars", "YLabelAt"),
        // In its spec, not in its options.
        ("kineticparagraph", "Track"),
        ("kineticparagraph", "Outline"),
        ("kineticparagraph", "Fill"),
    ];

    #[test]
    fn the_libraries_are_read_as_postscript() {
        let t: Vec<&str> = tokens("/a { 1 (b } \\) c) % } /D\n [/E exch] <</F 2>> } def").collect();
        assert_eq!(
            t,
            [
                "/a", "{", "1", "[", "/E", "exch", "]", "<<", "/F", "2", ">>", "}", "def"
            ]
        );
        let bars = Source::read().keys("bars");
        assert!(
            bars.contains("Role") && !bars.contains("Colour"),
            "{bars:?}"
        );
    }

    /// Work grows with the text, not with its square: `check --untrusted` has
    /// a time limit, and this is outside it (a square would take minutes).
    #[test]
    fn a_text_nested_deep_is_read_once() {
        let deep = format!("/never {{ {} }} def /Tint get", "[ /A ".repeat(200_000));
        let started = std::time::Instant::now();
        assert!(read_in(&deep, &BTreeSet::new()).contains("Tint"));
        assert!(started.elapsed().as_secs() < 10);
    }

    #[test]
    fn one_dictionary_for_several_words_is_no_mistake() {
        let set = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let mut g = Given::default();
        g.note("dial", set(&["Thresholds", "Shape"]).into_iter());
        g.note("node", set(&["Thresholds", "Shape"]).into_iter());
        assert_eq!(g.warnings("", None), [""; 0]);
        g.note("node", set(&["Shape", "Shpae"]).into_iter());
        g.note("node", set(&["Shape", "Shpae"]).into_iter());
        assert_eq!(
            g.warnings("", None),
            ["`node` was given /Shpae, an option it does not know: did you mean /Shape?"]
        );
        // The movie reads it itself.
        for own in [
            "/card { dup /Shpae get pop node } def",
            "o begin Shpae end",
            "/card { dup /Shpae 2 copy known { get } { pop pop () } ifelse node } def",
            "/card { dup /Shpae known { dup /Shpae get } { () } ifelse node } def",
            "/card { /o exch def /Shpae o exch get o node } def",
            "/opt { 3 1 roll 2 copy known { get exch pop } { pop pop } ifelse } def
             /card { /o exch def << /Fill o /Shpae (x) opt >> node } def",
            "/card { { exch /Shpae eq { show } { pop } ifelse } forall } def",
            "[/Shpae /Tag] { o exch get } forall",
            "/card { /o exch def /tag o /Shpae { get } stopped { pop pop () } if def o node } def",
            "<< /Draw { dup /Shpae (x) lookup } >>",
        ] {
            assert_eq!(g.warnings(own, None), [""; 0], "{own}");
        }
        for given in [
            "<< /Fill (a) /Shpae /box >> node",
            "<< /Shpae pal 0 get /Fill (a) >> node",
            "/o 3 dict def o /Shpae /box put o node",
            "3 dict dup begin /Shpae 1 def end node",
            "1 dict dup /Shpae [/accent /accent2] put node",
            "3 dict dup begin /Shpae { /a 1 } def end node",
        ] {
            assert_eq!(g.warnings(given, None).len(), 1, "{given}");
        }
    }
}
