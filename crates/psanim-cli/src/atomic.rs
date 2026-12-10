//! Outputs that appear whole. Every file the CLI writes is made under a
//! temporary name beside its target, then renamed over it, so a reader (or a
//! parallel run writing the same name) sees the old file or the new one and
//! never a truncated or mixed one (#441). A failed write removes its
//! temporary file and leaves the target as it was.
//!
//! A target that exists and is not a regular file (`/dev/null`, a FIFO, a
//! directory, which fails as it always did) is written in place, as it
//! always was: a rename would replace the device node. A symlink is
//! followed: the file it points to is replaced and the link stays. The
//! file's mode and hard links are not kept (it is a new file).
//!
//! The finished temporary file is flushed to the disk before the rename
//! ([`std::fs::File::sync_all`]), so the name never points at a file whose
//! bytes were still in a cache; the rename itself is not synced. A PNG
//! sequence is made in a hidden directory inside its target directory and
//! moved into place frame by frame when every frame is made
//! ([`StagedDir`]); its frames are not synced one by one (a full sync costs
//! 4 to 50 ms a file on macOS). After Ctrl-C nothing is committed
//! ([`crate::interrupt`]).

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// A file being made: write to [`Staged::path`], then [`Staged::commit`].
/// Dropped without a commit it removes what it made.
pub struct Staged {
    /// Where the finished file goes (a symlink resolved).
    target: PathBuf,
    /// The temporary file, when there is one; `None` for an in-place target.
    tmp: Option<PathBuf>,
}

impl Staged {
    /// Reserve a temporary name beside `target`, which keeps its extension
    /// (ffmpeg picks the container by it). The directory exists already.
    pub fn create(requested: &Path) -> io::Result<Staged> {
        let target = resolve(requested)?;
        let existing = fs::metadata(&target);
        if existing.as_ref().is_ok_and(|m| !m.is_file()) {
            return Ok(Staged { target, tmp: None });
        }
        // A file the user may not write is not replaced either (a rename
        // would not ask the file, only its directory). Windows says so
        // itself: its rename refuses a read-only file.
        #[cfg(unix)]
        if existing.is_ok() {
            OpenOptions::new().write(true).open(&target)?;
        }
        let dir = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        // The extension asked for, not the referent's: it names the format.
        // A very long one is left off, to keep the name within the
        // filesystem's limit (no format has one).
        let ext = requested
            .extension()
            .filter(|e| e.len() <= 16)
            .map(|e| format!(".{}", e.to_string_lossy()))
            .unwrap_or_default();
        loop {
            let tmp = dir.join(temp_name(&ext));
            // create_new reserves the name: a stale file of a dead process
            // with the same pid is never written into.
            match OpenOptions::new().write(true).create_new(true).open(&tmp) {
                Ok(_) => {
                    return Ok(Staged {
                        target,
                        tmp: Some(tmp),
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Where to write: the temporary file, or the target itself when it is
    /// written in place.
    pub fn path(&self) -> &Path {
        self.tmp.as_deref().unwrap_or(&self.target)
    }

    /// The file this makes, once committed.
    pub fn target(&self) -> &Path {
        &self.target
    }

    /// Flush the finished file to the disk and move it into place. Refused
    /// once Ctrl-C has been pressed: the run is stopping, and what it made
    /// may be cut short (ffmpeg finishes a file on its own Ctrl-C).
    pub fn commit(mut self) -> io::Result<()> {
        refuse_if_interrupted()?;
        if let Some(tmp) = &self.tmp {
            sync(tmp)?;
            replace(tmp, &self.target)?;
            self.tmp = None;
        }
        Ok(())
    }
}

/// A hidden name of this process's own: `.psanim-PID-N.tmp` and `ext`.
fn temp_name(ext: &str) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    format!(
        ".psanim-{}-{}.tmp{ext}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

fn refuse_if_interrupted() -> io::Result<()> {
    if crate::interrupt::caught() {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "interrupted"));
    }
    Ok(())
}

/// Flush a file's bytes to the disk. A filesystem that cannot (some network
/// and FUSE mounts say so) does not fail the write.
fn sync(path: &Path) -> io::Result<()> {
    // Windows flushes only through a handle that may write.
    match OpenOptions::new()
        .write(true)
        .open(path)
        .and_then(|f| f.sync_all())
    {
        Err(e)
            if matches!(
                e.kind(),
                io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
            ) =>
        {
            Ok(())
        }
        other => other,
    }
}

/// A PNG sequence being made: its frames are written into
/// [`StagedDir::path`], a hidden directory inside the target directory, and
/// [`StagedDir::commit`] moves them into the target, each replacing its old
/// frame whole. Until then the old sequence is untouched, so a render that
/// fails or is stopped part way leaves it as it was. Dropped, it removes
/// the hidden directory and whatever is left in it.
pub struct StagedDir {
    target: PathBuf,
    tmp: PathBuf,
}

impl StagedDir {
    /// Reserve a hidden directory inside `dir`, which exists already.
    pub fn create(dir: &Path) -> io::Result<StagedDir> {
        loop {
            let tmp = dir.join(temp_name(""));
            match fs::create_dir(&tmp) {
                Ok(()) => {
                    return Ok(StagedDir {
                        target: dir.to_path_buf(),
                        tmp,
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Where to write the files.
    pub fn path(&self) -> &Path {
        &self.tmp
    }

    /// Move every file written into the target directory, in name order.
    /// A frame that is a symlink there is followed, as [`Staged`] does.
    pub fn commit(self) -> io::Result<()> {
        refuse_if_interrupted()?;
        let mut names = fs::read_dir(&self.tmp)?
            .map(|e| e.map(|e| e.file_name()))
            .collect::<io::Result<Vec<_>>>()?;
        names.sort();
        let targets = names
            .iter()
            .map(|n| resolve(&self.target.join(n)))
            .collect::<io::Result<Vec<_>>>()?;
        // A frame the user may not write is refused, as [`Staged`] does,
        // before any frame is moved.
        #[cfg(unix)]
        for to in &targets {
            if fs::metadata(to).is_ok() {
                OpenOptions::new().write(true).open(to)?;
            }
        }
        for (name, to) in names.iter().zip(&targets) {
            replace(&self.tmp.join(name), to)?;
        }
        Ok(())
    }
}

impl Drop for StagedDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.tmp);
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if let Some(tmp) = self.tmp.take() {
            // On Windows a process that is still closing the file (ffmpeg
            // behind a launcher shim) can hold it a moment longer.
            for _ in 0..if cfg!(windows) { 40 } else { 1 } {
                if fs::remove_file(&tmp).is_ok() || !tmp.exists() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }
}

/// Write `bytes` to `target`, whole or not at all.
pub fn write(target: &Path, bytes: &[u8]) -> io::Result<()> {
    refuse_if_interrupted()?;
    let staged = Staged::create(target)?;
    let mut f = OpenOptions::new()
        .write(true)
        .truncate(true)
        .create(true)
        .open(staged.path())?;
    f.write_all(bytes)?;
    drop(f);
    staged.commit()
}

/// Where a symlink leads, however many links deep, also when the last one
/// points at nothing yet; a path that is not a link as it is. A cycle of
/// links is an error, as writing through one always was.
fn resolve(path: &Path) -> io::Result<PathBuf> {
    let mut path = path.to_path_buf();
    for _ in 0..40 {
        match fs::symlink_metadata(&path) {
            Ok(m) if m.file_type().is_symlink() => {
                let to = fs::read_link(&path)?;
                path = match path.parent() {
                    Some(dir) => dir.join(to),
                    None => to,
                };
            }
            _ => return Ok(path),
        }
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

/// Rename `from` over `to`. On Windows the rename can fail for a moment
/// when another process holds `to` open (without sharing delete) or is
/// replacing it too, so it is tried again for a few seconds before it is
/// called an error.
pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    replace_with(from, to, || {})
}

/// [`replace`], calling `on_retry` before each wait (a test's hook).
fn replace_with(from: &Path, to: &Path, mut on_retry: impl FnMut()) -> io::Result<()> {
    let mut tries = 0u64;
    loop {
        match fs::rename(from, to) {
            Err(e) if cfg!(windows) && tries < 100 && retryable(&e) && !refused(to) => {
                tries += 1;
                on_retry();
                std::thread::sleep(std::time::Duration::from_millis((5 * tries).min(50)));
            }
            other => return other,
        }
    }
}

/// A target no wait will make writable: a directory or a read-only file.
fn refused(to: &Path) -> bool {
    fs::metadata(to).is_ok_and(|m| m.is_dir() || m.permissions().readonly())
}

/// An error a Windows rename returns while the target is busy.
fn retryable(e: &io::Error) -> bool {
    // ERROR_ACCESS_DENIED (5), ERROR_SHARING_VIOLATION (32), ERROR_LOCK_VIOLATION (33)
    e.kind() == io::ErrorKind::PermissionDenied || matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("psanim-atomic-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn names(d: &Path) -> Vec<String> {
        let mut v: Vec<_> = fs::read_dir(d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    #[test]
    fn write_replaces_and_leaves_nothing_behind() {
        let d = dir("write");
        let f = d.join("a.png");
        write(&f, b"one").unwrap();
        write(&f, b"two!").unwrap();
        assert_eq!(fs::read(&f).unwrap(), b"two!");
        assert_eq!(names(&d), ["a.png"]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_staged_file_that_is_dropped_leaves_the_target_alone() {
        let d = dir("drop");
        let f = d.join("a.mp4");
        fs::write(&f, b"old").unwrap();
        let s = Staged::create(&f).unwrap();
        let tmp = s.path().to_path_buf();
        assert_ne!(tmp, f);
        assert!(tmp.to_string_lossy().ends_with(".mp4"), "{tmp:?}");
        fs::write(&tmp, b"half").unwrap();
        drop(s);
        assert_eq!(fs::read(&f).unwrap(), b"old");
        assert_eq!(names(&d), ["a.mp4"]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_failed_commit_removes_the_temporary_file() {
        let d = dir("commit");
        // A directory with a file in it cannot be renamed over.
        let f = d.join("a.png");
        let s = Staged::create(&f).unwrap();
        fs::write(s.path(), b"new").unwrap();
        fs::create_dir(&f).unwrap();
        fs::write(f.join("x"), b"x").unwrap();
        assert!(s.commit().is_err());
        assert_eq!(names(&d), ["a.png"]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_staged_directory_moves_its_files_in_and_leaves_the_rest() {
        let d = dir("stagedir");
        fs::write(d.join("frame_00000.png"), b"old0").unwrap();
        fs::write(d.join("notes.txt"), b"mine").unwrap();
        // Dropped unfinished: the old frames and the other file stay.
        let s = StagedDir::create(&d).unwrap();
        fs::write(s.path().join("frame_00000.png"), b"half").unwrap();
        drop(s);
        assert_eq!(names(&d), ["frame_00000.png", "notes.txt"]);
        assert_eq!(fs::read(d.join("frame_00000.png")).unwrap(), b"old0");
        // Committed: the new frames replace the old, the hidden directory goes.
        let s = StagedDir::create(&d).unwrap();
        assert!(s.path().starts_with(&d));
        fs::write(s.path().join("frame_00000.png"), b"new0").unwrap();
        fs::write(s.path().join("frame_00001.png"), b"new1").unwrap();
        s.commit().unwrap();
        assert_eq!(
            names(&d),
            ["frame_00000.png", "frame_00001.png", "notes.txt"]
        );
        assert_eq!(fs::read(d.join("frame_00000.png")).unwrap(), b"new0");
        fs::remove_dir_all(&d).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_staged_directory_refuses_a_read_only_frame_before_moving_any() {
        let d = dir("stagedir-ro");
        fs::write(d.join("frame_00001.png"), b"old1").unwrap();
        let mut ro = fs::metadata(d.join("frame_00001.png"))
            .unwrap()
            .permissions();
        ro.set_readonly(true);
        fs::set_permissions(d.join("frame_00001.png"), ro).unwrap();
        let s = StagedDir::create(&d).unwrap();
        fs::write(s.path().join("frame_00000.png"), b"new0").unwrap();
        fs::write(s.path().join("frame_00001.png"), b"new1").unwrap();
        assert!(s.commit().is_err());
        assert_eq!(names(&d), ["frame_00001.png"]);
        assert_eq!(fs::read(d.join("frame_00001.png")).unwrap(), b"old1");
        fs::remove_dir_all(&d).unwrap();
    }

    /// A reader holding the target without delete sharing blocks the
    /// rename until it lets go: the first retry releases it, so the test
    /// waits on nothing but the retry itself.
    #[cfg(windows)]
    #[test]
    fn a_rename_blocked_by_a_holder_is_retried_until_it_lets_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = dir("held");
        let (from, to) = (d.join("new.png"), d.join("a.png"));
        fs::write(&from, b"new").unwrap();
        fs::write(&to, b"old").unwrap();
        // FILE_SHARE_READ only.
        let mut held = Some(
            OpenOptions::new()
                .read(true)
                .share_mode(1)
                .open(&to)
                .unwrap(),
        );
        assert!(fs::rename(&from, &to).is_err(), "the hold does not block");
        let mut retries = 0;
        replace_with(&from, &to, || {
            retries += 1;
            drop(held.take());
        })
        .unwrap();
        assert!(retries >= 1);
        assert_eq!(fs::read(&to).unwrap(), b"new");
        assert_eq!(names(&d), ["a.png"]);
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_target_that_is_not_a_file_is_written_in_place() {
        let d = dir("inplace");
        // A directory fails as `fs::write` did, and nothing is left.
        assert!(write(&d, b"x").is_err());
        assert!(names(&d).is_empty());
        fs::remove_dir_all(&d).unwrap();
    }
}
