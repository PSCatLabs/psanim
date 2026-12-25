//! What `psanim watch` looks at for changes, and when a change is done.
//!
//! The files are polled: no crate for file events is needed, a rename over
//! the file, a truncate and rewrite, and a save in several writes all look
//! alike, and so does a folder on a network or in a container. Small files
//! are compared by what they hold, not by their time, so two saves within
//! one tick of the file system's clock are two changes.
//!
//! PSCat does not say which files a program opened, so the files it reads
//! are found by name: every string in the program that names a file, and in
//! the files it names. A name put together while the program runs is not
//! seen (`docs/cli.md`, "`watch`, in detail").

use std::collections::{BTreeSet, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Files up to this many bytes are compared by their bytes; a longer one
/// (a soundtrack, its analysis) by its size and time.
const COMPARED: u64 = 1 << 20;

/// The most files watched, so that a program full of file names costs a
/// bounded look.
const MAX_FILES: usize = 256;

/// How long the files must hold still before they are read, in ms: an
/// editor's truncate and write, or its several writes, are one save.
const SETTLED: u64 = 40;

/// How long when a file that was there is gone, empty or cannot be read:
/// an editor part way through a save, most likely.
const SETTLED_IF_GONE: u64 = 1000;

/// What a file is, as far as a change goes.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Sig {
    /// Not there, or not a file.
    Missing,
    /// There, and not to be read now (on Windows another program may hold
    /// it while it writes).
    Unreadable,
    Bytes {
        len: u64,
        hash: u64,
    },
    Big {
        len: u64,
        modified: Option<SystemTime>,
    },
}

impl Sig {
    pub fn of(path: &Path) -> Sig {
        let meta = match std::fs::metadata(path) {
            Ok(m) if m.is_file() => m,
            Ok(_) => return Sig::Missing,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Sig::Unreadable,
            Err(_) => return Sig::Missing,
        };
        if meta.len() > COMPARED {
            return Sig::Big {
                len: meta.len(),
                modified: meta.modified().ok(),
            };
        }
        match std::fs::read(path) {
            Ok(b) => Sig::of_bytes(&b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Sig::Missing,
            Err(_) => Sig::Unreadable,
        }
    }

    fn of_bytes(b: &[u8]) -> Sig {
        let mut h = DefaultHasher::new();
        b.hash(&mut h);
        Sig::Bytes {
            len: b.len() as u64,
            hash: h.finish(),
        }
    }

    /// Nothing to read: what a file is for a moment while it is saved.
    fn is_gone(&self) -> bool {
        matches!(
            self,
            Sig::Missing | Sig::Unreadable | Sig::Bytes { len: 0, .. }
        )
    }
}

/// The signature of each of `files`.
pub fn sign(files: &[PathBuf]) -> Vec<Sig> {
    files.iter().map(|f| Sig::of(f)).collect()
}

/// A file whose time is older than this is read again only once its size or
/// its time changes. A younger one may be written again within one tick of
/// a coarse clock (2 s on FAT).
const FRESH: Duration = Duration::from_secs(3);

/// [`sign`], many times a second: what has not changed for a while is not
/// read again.
#[derive(Default)]
pub struct Looker {
    old: HashMap<PathBuf, (u64, SystemTime, Sig)>,
}

impl Looker {
    pub fn look(&mut self, files: &[PathBuf]) -> Vec<Sig> {
        files.iter().map(|f| self.of(f)).collect()
    }

    fn of(&mut self, path: &Path) -> Sig {
        let stat = std::fs::metadata(path)
            .ok()
            .filter(|m| m.is_file())
            .and_then(|m| Some((m.len(), m.modified().ok()?)));
        if let (Some((len, time)), Some((was, then, sig))) = (stat, self.old.get(path))
            && (len, time) == (*was, *then)
        {
            return sig.clone();
        }
        let sig = Sig::of(path);
        self.old.remove(path);
        if let Some((len, time)) = stat
            && !sig.is_gone()
            && time.elapsed().is_ok_and(|age| age > FRESH)
        {
            self.old
                .insert(path.to_path_buf(), (len, time, sig.clone()));
        }
        sig
    }
}

/// When a change has settled: a machine with no clock of its own, `now` in
/// ms from any fixed start.
pub struct Settle {
    /// The files as they were last read by the movie.
    loaded: Vec<Sig>,
    seen: Vec<Sig>,
    /// When `seen` was first seen.
    since: u64,
}

impl Settle {
    pub fn new(loaded: Vec<Sig>, now: u64) -> Settle {
        Settle {
            seen: loaded.clone(),
            loaded,
            since: now,
        }
    }

    /// One look at the files; true when there is a change to read now.
    pub fn look(&mut self, sigs: Vec<Sig>, now: u64) -> bool {
        if sigs != self.seen {
            self.seen = sigs;
            self.since = now;
        }
        if self.seen == self.loaded {
            return false;
        }
        let gone = self
            .seen
            .iter()
            .zip(&self.loaded)
            .any(|(now, was)| now.is_gone() && !was.is_gone());
        self.quiet(now) >= if gone { SETTLED_IF_GONE } else { SETTLED }
    }

    /// How long the files have been as they are, in ms.
    pub fn quiet(&self, now: u64) -> u64 {
        now.saturating_sub(self.since)
    }

    /// Whether the files are still what the movie read.
    pub fn is_loaded(&self) -> bool {
        self.seen == self.loaded
    }
}

/// The files a program names: each string literal in `source` that could
/// be a file's name, looked for from every one of `dirs` (the program's
/// folder, which `loadcomponent` reads from, and the working directory,
/// which `run` does), and those the files found name in turn. A name with
/// an extension is watched though no file is there yet, so that the film
/// recovers when it appears. A file outside `roots`, the folders the program
/// may read from, is left alone.
pub fn named_files(source: &[u8], dirs: &[PathBuf], roots: &[PathBuf]) -> Vec<PathBuf> {
    let roots: Vec<PathBuf> = roots.iter().filter_map(|r| r.canonicalize().ok()).collect();
    let mut found: BTreeSet<PathBuf> = BTreeSet::new();
    let mut missing: BTreeSet<PathBuf> = BTreeSet::new();
    let mut todo: Vec<Vec<u8>> = vec![source.to_vec()];
    while let Some(text) = todo.pop() {
        for name in strings(&text).into_iter().filter(|n| is_local(n)) {
            for path in dirs.iter().map(|d| d.join(&name)) {
                if found.len() >= MAX_FILES {
                    return found.into_iter().collect();
                }
                let meta = std::fs::metadata(&path).ok();
                match meta {
                    Some(_) if !is_inside(&path, &roots) => {}
                    Some(m) if m.is_file() => {
                        if found.insert(path.clone())
                            && m.len() <= COMPARED
                            && let Ok(b) = std::fs::read(&path)
                            && !b.iter().take(1024).any(|c| *c == 0)
                        {
                            todo.push(b);
                        }
                    }
                    Some(_) => {}
                    None if looks_like_a_file(&name) && is_inside(&path, &roots) => {
                        missing.insert(path);
                    }
                    None => {}
                }
            }
        }
    }
    let room = MAX_FILES - found.len();
    found.extend(missing.into_iter().take(room));
    found.into_iter().collect()
}

/// Whether a name may be looked for at all: not one of another machine. To
/// look for `\\host\share\a.ps`, Windows would call on the host.
fn is_local(name: &str) -> bool {
    let slash = |c: &char| matches!(c, '/' | '\\');
    // The last is Windows' other way to write `\\?\`.
    name.chars().take_while(slash).count() < 2
        && !name.trim_start_matches(['/', '\\']).starts_with("??")
}

/// Whether `path`, links followed, is in one of `roots`, or would be if it
/// were there.
fn is_inside(path: &Path, roots: &[PathBuf]) -> bool {
    path.ancestors()
        .find_map(|p| p.canonicalize().ok())
        .is_some_and(|real| roots.iter().any(|r| real.starts_with(r)))
}

/// `scenes/intro.ps`, not `Hello, world.`: an extension of up to five
/// letters or digits, and no spaces.
fn looks_like_a_file(name: &str) -> bool {
    !name.contains(char::is_whitespace)
        && Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| {
                (1..=5).contains(&e.len())
                    && e.chars().all(|c| c.is_ascii_alphanumeric())
                    && e.chars().any(|c| c.is_ascii_alphabetic())
            })
}

/// The string literals of a PostScript text that fit a file name: one line,
/// at most 512 bytes, no control characters. `%` outside a string starts a
/// comment; inside, parentheses nest and `\` escapes the next character.
fn strings(text: &[u8]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < text.len() {
        match text[i] {
            b'%' => {
                while i < text.len() && text[i] != b'\n' && text[i] != b'\r' {
                    i += 1;
                }
            }
            b'(' => {
                let mut depth = 1;
                let mut s = Vec::new();
                i += 1;
                while i < text.len() {
                    let c = text[i];
                    match c {
                        b'\\' if i + 1 < text.len() => {
                            i += 1;
                            s.push(text[i]);
                            i += 1;
                            continue;
                        }
                        b'(' => depth += 1,
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    s.push(c);
                    i += 1;
                }
                if (1..=512).contains(&s.len())
                    && let Ok(s) = String::from_utf8(s)
                    && !s.contains(char::is_control)
                {
                    out.insert(s);
                }
                i += 1;
            }
            _ => i += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(s: &str) -> Sig {
        Sig::of_bytes(s.as_bytes())
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psanim-watch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_change_is_read_once_it_holds_still() {
        let mut s = Settle::new(vec![bytes("one")], 0);
        assert!(!s.look(vec![bytes("one")], 50));
        // Three writes of one save, each within the wait of the last.
        assert!(!s.look(vec![bytes("t")], 100));
        assert!(!s.look(vec![bytes("tw")], 130));
        assert!(!s.look(vec![bytes("two")], 160));
        assert!(!s.look(vec![bytes("two")], 190));
        assert!(s.look(vec![bytes("two")], 200));
        // Put back before it settled: nothing to do.
        let mut s = Settle::new(vec![bytes("one")], 0);
        assert!(!s.look(vec![bytes("two")], 50));
        assert!(!s.look(vec![bytes("one")], 80));
        assert!(!s.look(vec![bytes("one")], 5000));
        assert!(s.is_loaded());
    }

    #[test]
    fn a_file_gone_or_empty_in_a_save_gets_longer() {
        for half in [Sig::Missing, Sig::Unreadable, bytes("")] {
            let mut s = Settle::new(vec![bytes("one"), Sig::Missing], 0);
            assert!(!s.look(vec![half.clone(), Sig::Missing], 100));
            assert!(!s.look(vec![half.clone(), Sig::Missing], 900));
            // The save ends: the usual short wait, from its last write.
            assert!(!s.look(vec![bytes("two"), Sig::Missing], 950));
            assert!(s.look(vec![bytes("two"), Sig::Missing], 1000));
            // It never ends: the file really is gone.
            let mut s = Settle::new(vec![bytes("one"), Sig::Missing], 0);
            assert!(!s.look(vec![half.clone(), Sig::Missing], 100));
            assert!(s.look(vec![half, Sig::Missing], 1100));
        }
        // One that was never there does not slow the others.
        let mut s = Settle::new(vec![bytes("one"), Sig::Missing], 0);
        assert!(!s.look(vec![bytes("two"), Sig::Missing], 100));
        assert!(s.look(vec![bytes("two"), Sig::Missing], 150));
    }

    #[test]
    fn two_saves_of_one_length_are_two_changes() {
        let d = dir("same-length");
        let f = d.join("a.ps");
        std::fs::write(&f, "1 0 0").unwrap();
        let a = Sig::of(&f);
        std::fs::write(&f, "0 1 0").unwrap();
        assert_ne!(a, Sig::of(&f));
        assert_eq!(Sig::of(&d), Sig::Missing, "a folder is no file");
        assert_eq!(Sig::of(&d.join("none")), Sig::Missing);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_file_that_rests_is_not_read_again_until_its_time_changes() {
        let d = dir("looker");
        let f = d.join("a.ps");
        let files = [f.clone()];
        let write = |text: &str, time: SystemTime| {
            std::fs::write(&f, text).unwrap();
            let o = std::fs::File::options().write(true).open(&f).unwrap();
            o.set_modified(time).unwrap();
        };
        let old = SystemTime::now() - Duration::from_secs(3600);
        let mut l = Looker::default();
        // Young: read at every look, so a save within a tick is seen.
        let now = SystemTime::now();
        write("1 0 0", now);
        assert_eq!(l.look(&files), [bytes("1 0 0")]);
        write("0 1 0", now);
        assert_eq!(l.look(&files), [bytes("0 1 0")]);
        // Old: read once. (What it holds now is not seen, which shows it.)
        write("1 0 0", old);
        assert_eq!(l.look(&files), [bytes("1 0 0")]);
        write("0 1 0", old);
        assert_eq!(l.look(&files), [bytes("1 0 0")]);
        write("0 0 1", old + Duration::from_secs(5));
        assert_eq!(l.look(&files), [bytes("0 0 1")]);
        std::fs::remove_file(&f).unwrap();
        assert_eq!(l.look(&files), [Sig::Missing]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn files_the_program_may_not_read_are_left_alone() {
        let d = dir("roots");
        std::fs::create_dir_all(d.join("in")).unwrap();
        for f in ["out.ps", "in/a.ps"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        let root = d.join("in");
        let src = format!(
            r"({0}/out.ps) ({0}/soon.ps) (../out.ps) (//host/share/a.ps) (\\??\\UNC\\host\\share\\a.ps) (\\\\host\\share\\a.ps) ({0}/in/a.ps) (new/b.ps)",
            d.display().to_string().replace('\\', "/")
        );
        let got = named_files(
            src.as_bytes(),
            std::slice::from_ref(&root),
            std::slice::from_ref(&root),
        );
        let got: BTreeSet<_> = got.iter().map(|p| p.strip_prefix(&root).unwrap()).collect();
        assert_eq!(
            got,
            BTreeSet::from([Path::new("a.ps"), Path::new("new/b.ps")])
        );
        assert!(named_files(src.as_bytes(), std::slice::from_ref(&root), &[]).is_empty());
        // `component` reads `../neon/neon.ps` from the film's folder, when
        // that is inside a root.
        let up = named_files(b"(../out.ps) component", &[root], std::slice::from_ref(&d));
        assert_eq!(up, [d.join("in/../out.ps")]);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_strings_of_a_program_are_found() {
        let text = br"%!PS (not.ps) in a comment
            (a.ps) run /x (say \(hi\) (nested) there) def (line
break) (C:\\films\\b.ps) () <48> (50% off.ps) show";
        let got: Vec<String> = strings(text).into_iter().collect();
        assert_eq!(
            got,
            [
                "50% off.ps",
                r"C:\films\b.ps",
                "a.ps",
                "say (hi) (nested) there"
            ]
        );
        assert!(strings(b"(never closed").contains("never closed"));
        assert!(strings(b"(ends in a backslash \\").len() == 1);
    }

    #[test]
    fn the_files_a_program_names_are_followed() {
        let d = dir("named");
        std::fs::create_dir_all(d.join("lib")).unwrap();
        std::fs::write(d.join("lib/part.ps"), "(lib/deep.ps) run (film.ps) pop").unwrap();
        std::fs::write(d.join("lib/deep.ps"), "(lib/part.ps) pop").unwrap();
        std::fs::write(d.join("film.ps"), "").unwrap();
        std::fs::write(d.join("photo"), [0u8, 1, 2]).unwrap();
        let src = b"(lib/part.ps) run (photo) pop (lib) pop (Hello, world.) (Fin.) \
                    (3.14) (soon.ps) run (no-extension) pop";
        let got = named_files(src, std::slice::from_ref(&d), std::slice::from_ref(&d));
        let mut want = vec![
            d.join("film.ps"),
            d.join("lib/deep.ps"),
            d.join("lib/part.ps"),
            d.join("photo"),
            d.join("soon.ps"),
        ];
        want.sort();
        assert_eq!(got, want);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
