//! The user's folder of analyses that `--audio` keeps (#192), so that a
//! sound is analysed once: `analysis/` in psanim's cache folder, a file for
//! each sound and options ([`file`]).
//!
//! **Its size is bounded** (#734). A new analysis that takes the folder
//! over [`LIMIT`] removes the ones not used for longest. A file's time says
//! when it was last used: reading one sets it ([`read`]), since the
//! system's own access times are often off or a day coarse. A removed
//! analysis is made again when its sound is next used.
//!
//! **Processes share it** with no lock. A file appears whole
//! ([`crate::atomic`]) and only whole files are removed, so a reader has
//! all of one or none; two that trim at once find some files gone, which
//! is what they wanted. Nothing but psanim's own names is touched: the
//! plugin's launcher keeps its download in the same cache folder, and
//! `$PSANIM_CACHE_DIR` may be any folder.

use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The most the folder holds, in bytes: about 5 hours of sound at the
/// default 100 rows a second (0.8 MB a minute).
pub const LIMIT: u64 = 256 << 20;

/// A temporary file this old was left by a process that was killed.
const STALE: Duration = Duration::from_secs(3600);

/// The user's cache folder: `$PSANIM_CACHE_DIR`, else the platform's cache
/// folder's `psanim`; none when there is no home.
pub fn dir() -> Option<PathBuf> {
    let var = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if let Some(d) = var("PSANIM_CACHE_DIR") {
        return Some(d);
    }
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library").join("Caches"))
    } else {
        var("XDG_CACHE_HOME").or_else(|| var("HOME").map(|h| h.join(".cache")))
    };
    base.map(|b| b.join("psanim"))
}

/// Where the cache folder `dir` keeps the analysis, by the analyzer's
/// `version`, of the sound with hash `sha`, at `rows` rows a second of
/// `bands` bands.
pub fn file(dir: &Path, sha: &str, version: u32, bands: usize, rows: u32) -> PathBuf {
    dir.join("analysis")
        .join(format!("{sha}-v{version}-b{bands}-r{rows}.csv"))
}

/// Whether `name` is one [`file`] gives.
fn is_analysis(name: &str) -> bool {
    name.len() > 64
        && name.as_bytes()[..64].iter().all(u8::is_ascii_hexdigit)
        && name.is_char_boundary(64)
        && name[64..].starts_with("-v")
        && name.ends_with(".csv")
}

/// The text of the analysis `file`, now the last used.
pub fn read(file: &Path) -> io::Result<String> {
    let text = std::fs::read_to_string(file)?;
    // One that cannot be marked (a read-only folder) is still read.
    let _ = std::fs::OpenOptions::new()
        .write(true)
        .open(file)
        .and_then(|f| f.set_modified(SystemTime::now()));
    Ok(text)
}

/// Keep `text` as the analysis `file`, and the folder within `limit`
/// bytes: a text that is more by itself is an error.
pub fn keep(file: &Path, text: &str, limit: u64) -> io::Result<()> {
    if text.len() as u64 > limit {
        return Err(io::Error::other(format!(
            "it is over the {} MiB the folder holds; `psanim analyze` writes it beside the sound",
            limit >> 20
        )));
    }
    let folder = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder)?;
    crate::atomic::write(file, text.as_bytes())?;
    trim(folder, file, limit);
    Ok(())
}

/// Remove the analyses in `folder` not used for longest until it holds at
/// most `limit` bytes, never `newest`, which was just written; and what
/// killed processes left half made. A file that cannot be removed stays.
fn trim(folder: &Path, newest: &Path, limit: u64) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut kept: Vec<(SystemTime, u64, PathBuf)> = Vec::new();
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        // Of a link, the link's own: never what it leads to.
        let Ok(m) = e.metadata() else { continue };
        let Ok(used) = m.modified() else { continue };
        if !m.is_file() {
            continue;
        }
        if is_analysis(&name) {
            kept.push((used, m.len(), e.path()));
        } else if name.starts_with(".psanim-")
            && name.ends_with(".tmp.csv")
            && used.elapsed().is_ok_and(|age| age > STALE)
        {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let mut total: u64 = kept.iter().map(|(_, size, _)| size).sum();
    kept.sort();
    for (used, size, path) in kept {
        if total <= limit {
            break;
        }
        if path == newest {
            continue;
        }
        // Another process may have used it, or removed it, since.
        match std::fs::metadata(&path).and_then(|m| m.modified()) {
            Ok(now) if now != used => continue,
            _ => {}
        }
        match std::fs::remove_file(&path) {
            Ok(()) => total -= size,
            Err(e) if e.kind() == io::ErrorKind::NotFound => total -= size,
            Err(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of the test's own, empty.
    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psanim-cache-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("analysis")).unwrap();
        d
    }

    /// The analysis of a sound whose hash is all `c`.
    fn of(dir: &Path, c: char) -> PathBuf {
        file(dir, &c.to_string().repeat(64), 2, 16, 100)
    }

    /// Set when `f` was last used, `ago` seconds back.
    fn used(f: &Path, ago: u64) {
        let f = std::fs::OpenOptions::new().write(true).open(f).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(ago))
            .unwrap();
    }

    #[test]
    fn the_least_recently_used_go_first_and_other_files_stay() {
        let d = folder("lru");
        let text = "x".repeat(100);
        for (c, ago) in [('a', 400), ('b', 300), ('c', 200)] {
            keep(&of(&d, c), &text, 1000).unwrap();
            used(&of(&d, c), ago);
        }
        // Not analyses: the plugin's download, a note, a name like ours, and
        // half-made files, one of them still being written.
        let folder = d.join("analysis");
        let others = [
            d.join("plugin.tar.gz"),
            folder.join("notes.csv"),
            folder.join(format!("{}.csv", "a".repeat(64))),
            folder.join(".psanim-1-0.tmp.csv"),
        ];
        for f in &others {
            std::fs::write(f, "y".repeat(5000)).unwrap();
            if !f.ends_with(".psanim-1-0.tmp.csv") {
                used(f, 9999);
            }
        }
        let left = folder.join(".psanim-1-1.tmp.csv");
        std::fs::write(&left, "z").unwrap();
        used(&left, 7200);
        // Reading `a` makes it the last used: `b` goes, though older.
        assert_eq!(read(&of(&d, 'a')).unwrap(), text);
        keep(&of(&d, 'd'), &text, 300).unwrap();
        let there = |c| of(&d, c).exists();
        assert_eq!(['a', 'b', 'c', 'd'].map(there), [true, false, true, true]);
        assert!(others.iter().all(|f| f.exists()));
        assert!(!left.exists(), "left by a killed process");
        // One that fills the folder leaves only itself, though a clock set
        // back has dated the others later.
        used(&of(&d, 'a'), 0);
        keep(&of(&d, 'e'), &"x".repeat(300), 300).unwrap();
        assert_eq!(['a', 'c', 'd', 'e'].map(there), [false, false, false, true]);
        // One larger than the folder is not kept, and costs no other.
        let e = keep(&of(&d, 'f'), &"x".repeat(301), 300).unwrap_err();
        assert!(e.to_string().contains("analyze"), "{e}");
        assert_eq!(['e', 'f'].map(there), [true, false]);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Several at once, each reading and keeping: never a half file, and
    /// the folder ends within its limit. On Windows a file another has open
    /// may refuse a read or a write, which `--audio` takes as "not kept".
    #[test]
    fn many_at_once_share_a_folder() {
        let d = folder("shared");
        std::thread::scope(|s| {
            for k in 0..8 {
                let d = &d;
                s.spawn(move || {
                    for i in 0..60 {
                        let c = char::from_digit((k * 5 + i) % 16, 16).unwrap();
                        let want = c.to_string().repeat(1000);
                        match read(&of(d, c)) {
                            Ok(text) => assert_eq!(text, want),
                            Err(e) => {
                                let gone = e.kind() == io::ErrorKind::NotFound;
                                assert!(gone || cfg!(windows), "{e}");
                                let kept = keep(&of(d, c), &want, 5000);
                                assert!(kept.is_ok() || cfg!(windows), "{kept:?}");
                            }
                        }
                    }
                });
            }
        });
        keep(&of(&d, '0'), &"0".repeat(1000), 5000).unwrap();
        let total: u64 = std::fs::read_dir(d.join("analysis"))
            .unwrap()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .sum();
        assert!((1000..=5000).contains(&total), "{total}");
        std::fs::remove_dir_all(d).unwrap();
    }
}
