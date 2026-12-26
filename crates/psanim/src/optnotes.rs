//! What `psanim check` says of an option a library word does not know:
//! `<< /Colour (red) >> bars` draws the bars and passes over /Colour (#840).
//!
//! Each library word that takes a dictionary of options starts with
//! `.optnote`, which gives the keys here. Which keys a word knows is read
//! from the library's own source, so there is no second list to keep: every
//! capitalised literal name in the word's definition and in the ones it
//! calls. That is a few names too many (`/FontMatrix`), never one too few.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use pscat::host::Value;

use crate::api;
use crate::error::closest;

/// The most calls told apart, keys kept of one and remarks made.
const MOST_CALLS: usize = 256;
const MOST_KEYS: usize = 64;
const MOST_NOTES: usize = 8;

/// The options library words were given: each word with each set of keys,
/// once, in the order they came.
#[derive(Debug, Default)]
pub(crate) struct Given {
    calls: Vec<(String, BTreeSet<String>)>,
    /// Values outside a fixed list: the key, the value, and what to say.
    values: BTreeMap<(String, String), String>,
}

impl Given {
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
    /// when the movie's own text, `movie`, reads it.
    pub fn warnings(&self, movie: &str) -> Vec<String> {
        let mut out: Vec<String> = self.values.values().cloned().collect();
        if self.calls.is_empty() {
            return out;
        }
        let source = Source::read();
        let mut known: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for (word, _) in &self.calls {
            known.entry(word).or_insert_with(|| source.known(word));
        }
        let own = read_in(movie);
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

/// The names a movie's text reads from a dictionary: `/Tint get`, `/Tint
/// known`, or `Tint` with the dictionary open.
fn read_in(movie: &str) -> BTreeSet<&str> {
    let mut read = BTreeSet::new();
    let mut last = "";
    for t in tokens(movie) {
        match last.strip_prefix('/') {
            Some(key) if matches!(t, "get" | "known") => read.insert(key),
            _ => read.insert(t),
        };
        last = t;
    }
    read
}

/// The libraries' definitions: each name with its body, comments and
/// strings left out.
struct Source(HashMap<&'static str, Vec<&'static str>>);

impl Source {
    fn read() -> Source {
        let mut defs = HashMap::new();
        for (_, text, _) in crate::vocab::LIBRARIES {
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
                        defs.entry(name).or_insert(body);
                    }
                } else if t == "{"
                    && let Some(name) = last.strip_prefix('/')
                {
                    open = Some((name, 1, Vec::new()));
                }
                last = t;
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

    /// The keys worth offering: the ones it reads that its entry names or,
    /// when that names none, the entries it refers to.
    fn offered(&self, word: &str) -> BTreeSet<&'static str> {
        let known = self.known(word);
        let named = |e: &'static api::ApiEntry| {
            let known = &known;
            keys_in(e.summary).filter(move |k| known.contains(k))
        };
        let own: BTreeSet<&str> = api::lookup(word).into_iter().flat_map(named).collect();
        if own.is_empty() {
            return self.referred(word).into_iter().flat_map(named).collect();
        }
        own
    }
}

/// Whether a definition starts with a note of its options.
fn notes(body: &[&str]) -> bool {
    body.iter().any(|t| matches!(*t, ".optnote" | ".tlnote"))
}

/// The names, numbers and braces of PostScript text.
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
                b'{' | b'}' => return Some(&text[from..i]),
                c if c.is_ascii_whitespace() || b"[]<>)".contains(&c) => {}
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

    /// Names an entry mentions that are another word's.
    const ELSEWHERE: &[(&str, &str)] = &[("barcues", "Cues"), ("hbars", "YLabelAt")];

    #[test]
    fn the_libraries_are_read_as_postscript() {
        let t: Vec<&str> = tokens("/a { 1 (b } \\) c) % } /D\n [/E exch] <</F 2>> } def").collect();
        assert_eq!(t, ["/a", "{", "1", "/E", "exch", "/F", "2", "}", "def"]);
        let bars = Source::read().keys("bars");
        assert!(
            bars.contains("Role") && !bars.contains("Colour"),
            "{bars:?}"
        );
    }

    #[test]
    fn one_dictionary_for_several_words_is_no_mistake() {
        let set = |keys: &[&str]| keys.iter().map(|k| k.to_string()).collect::<Vec<_>>();
        let mut g = Given::default();
        g.note("dial", set(&["Thresholds", "Shape"]).into_iter());
        g.note("node", set(&["Thresholds", "Shape"]).into_iter());
        assert_eq!(g.warnings(""), [""; 0]);
        g.note("node", set(&["Shape", "Shpae"]).into_iter());
        g.note("node", set(&["Shape", "Shpae"]).into_iter());
        assert_eq!(
            g.warnings(""),
            ["`node` was given /Shpae, an option it does not know: did you mean /Shape?"]
        );
        // The movie reads it itself.
        for own in ["/card { dup /Shpae get pop node } def", "o begin Shpae end"] {
            assert_eq!(g.warnings(own), [""; 0], "{own}");
        }
        assert_eq!(g.warnings("<< /Shpae /box >> node").len(), 1);
    }
}
