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
//! ([`StagedDir`]; a frame that is a symlink is first copied beside the
//! file it points to, and renamed there); its frames are not synced one by
//! one (a full sync costs 4 to 50 ms a file on macOS). After Ctrl-C nothing is committed
//! ([`crate::interrupt`]): no rename is tried again, and no further frame
//! of a sequence is moved.
//!
//! A FIFO written in place is opened and written without blocking (Unix),
//! so Ctrl-C stops a write that waits for a reader to open it or to read
//! more (#495); its reader keeps what it was sent.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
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
    refuse_if(crate::interrupt::caught())
}

fn refuse_if(stopped: bool) -> io::Result<()> {
    if stopped {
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
    /// A frame that is a symlink there is followed, as [`Staged`] does, to
    /// another volume too (#705); one that exists and is not a regular file
    /// (`/dev/null`, a FIFO) is written in place, as [`Staged`] does, since a rename would replace
    /// it (#510). After Ctrl-C no further frame is moved: those moved
    /// already stay, and [`partly_moved`] says how many (#495). Any other
    /// failure after a frame has moved says so in its message.
    pub fn commit(self) -> io::Result<()> {
        let dir = self.target.clone();
        self.commit_with(crate::interrupt::caught)
            .map_err(|(e, moved, total)| {
                if moved == 0 {
                    e
                } else if e.kind() == io::ErrorKind::Interrupted {
                    *PARTLY_MOVED.lock().unwrap_or_else(|p| p.into_inner()) =
                        Some(PartlyMoved { dir, moved, total });
                    e
                } else {
                    io::Error::new(
                        e.kind(),
                        format!(
                            "{e} (its first {moved} of {total} frames had been moved in; the rest of the directory is as it was)"
                        ),
                    )
                }
            })
    }

    /// [`StagedDir::commit`], asking `stopped` before each frame (a test's
    /// hook for Ctrl-C). A failure comes with how many frames had moved
    /// and how many there are.
    fn commit_with(self, stopped: impl Fn() -> bool) -> Result<(), (io::Error, usize, usize)> {
        let mut moved = 0;
        let mut total = 0;
        self.move_frames(&stopped, &mut moved, &mut total)
            .map_err(|e| (e, moved, total))
    }

    fn move_frames(
        &self,
        stopped: &dyn Fn() -> bool,
        moved: &mut usize,
        total: &mut usize,
    ) -> io::Result<()> {
        refuse_if(stopped())?;
        let mut names = fs::read_dir(&self.tmp)?
            .map(|e| e.map(|e| e.file_name()))
            .collect::<io::Result<Vec<_>>>()?;
        // In frame order: `frame_100000.png` after `frame_99999.png`. Every
        // name has the same prefix and suffix, so a shorter one is earlier.
        names.sort_by(|a, b| a.len().cmp(&b.len()).then_with(|| a.cmp(b)));
        *total = names.len();
        let plain: Vec<_> = names.iter().map(|n| self.target.join(n)).collect();
        let targets = plain
            .iter()
            .map(|p| resolve(p))
            .collect::<io::Result<Vec<_>>>()?;
        // Whether each frame is written in place. A directory fails, and a
        // frame the user may not write is refused, as [`Staged`] does,
        // before any frame is moved. A target written in place is not
        // opened here: a FIFO would wait for its reader twice.
        let mut in_place = Vec::with_capacity(targets.len());
        for to in &targets {
            let existing = fs::metadata(to);
            if existing.as_ref().is_ok_and(|m| m.is_dir()) {
                return Err(io::Error::other(format!("{} is a directory", to.display())));
            }
            let special = existing.as_ref().is_ok_and(|m| !m.is_file());
            #[cfg(unix)]
            if existing.is_ok() && !special {
                OpenOptions::new().write(true).open(to)?;
            }
            in_place.push(special);
        }
        // A frame that is a symlink may lead to another volume, which no
        // rename reaches: it is copied beside the file it points to first,
        // before any frame is moved, so a copy that fails (a full disk, a
        // folder that is not there) leaves the old sequence whole (#705).
        let mut beside = Vec::with_capacity(targets.len());
        for (((name, plain), to), special) in names.iter().zip(&plain).zip(&targets).zip(&in_place)
        {
            beside.push(if *special || plain == to {
                None
            } else {
                refuse_if(stopped())?;
                let staged = Staged::create(to)?;
                let mut out = OpenOptions::new().write(true).open(staged.path())?;
                io::copy(&mut fs::File::open(self.tmp.join(name))?, &mut out)?;
                Some(staged)
            });
        }
        for (((name, to), special), beside) in names.iter().zip(&targets).zip(in_place).zip(beside)
        {
            refuse_if(stopped())?;
            let from = self.tmp.join(name);
            if special {
                write_in_place(to, &mut fs::File::open(&from)?, stopped)?;
            } else if let Some(mut staged) = beside {
                replace_with(staged.path(), to, stopped, || {})?;
                staged.tmp = None;
            } else {
                replace_with(&from, to, stopped, || {})?;
            }
            *moved += 1;
        }
        Ok(())
    }
}

/// A PNG sequence that Ctrl-C stopped part way through its move into
/// place: its first `moved` frames of `total` are the new ones.
#[derive(Clone, Debug, PartialEq)]
pub struct PartlyMoved {
    pub dir: PathBuf,
    pub moved: usize,
    pub total: usize,
}

static PARTLY_MOVED: Mutex<Option<PartlyMoved>> = Mutex::new(None);

/// The PNG sequence Ctrl-C stopped after some of its frames had moved in,
/// if one did: the CLI says so in place of "nothing was touched".
pub fn partly_moved() -> Option<PartlyMoved> {
    PARTLY_MOVED
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone()
}

/// Write `src` into `to`, a target that exists and is not a regular file
/// (`/dev/null`, a FIFO), as it is. A FIFO is opened and written without
/// blocking, asking `stopped` while it waits for a reader to open it or to
/// read more, so Ctrl-C ends the wait (#495); its reader keeps what it was
/// sent. Anything else is written as it always was.
fn write_in_place(to: &Path, src: &mut dyn Read, stopped: &dyn Fn() -> bool) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        if fs::metadata(to).is_ok_and(|m| m.file_type().is_fifo()) {
            return write_fifo(to, src, stopped);
        }
    }
    // Anything else is written as it always was.
    let _ = stopped;
    let mut out = OpenOptions::new().write(true).truncate(true).open(to)?;
    io::copy(src, &mut out)?;
    Ok(())
}

#[cfg(unix)]
fn write_fifo(to: &Path, src: &mut dyn Read, stopped: &dyn Fn() -> bool) -> io::Result<()> {
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    // With no reader yet the open fails at once (ENXIO) instead of waiting.
    let out = loop {
        match OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(to)
        {
            Ok(f) => break f,
            Err(e) if e.raw_os_error() == Some(libc::ENXIO) => {
                refuse_if(stopped())?;
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(e) => return Err(e),
        }
    };
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = match src.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        let mut rest = &buf[..n];
        while !rest.is_empty() {
            match (&out).write(rest) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(k) => rest = &rest[k..],
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    refuse_if(stopped())?;
                    // Wait for room, or a signal, a gone reader (the next
                    // write says EPIPE) or a tenth of a second.
                    let mut p = libc::pollfd {
                        fd: out.as_raw_fd(),
                        events: libc::POLLOUT,
                        revents: 0,
                    };
                    // SAFETY: one pollfd for a descriptor `out` holds open.
                    unsafe { libc::poll(&mut p, 1, 100) };
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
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
    if staged.tmp.is_none() {
        write_in_place(staged.path(), &mut &bytes[..], &crate::interrupt::caught)?;
    } else {
        let mut f = OpenOptions::new()
            .write(true)
            .truncate(true)
            .create(true)
            .open(staged.path())?;
        f.write_all(bytes)?;
    }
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
/// called an error. Ctrl-C during those seconds stops the tries: nothing
/// is moved after it (#510).
pub fn replace(from: &Path, to: &Path) -> io::Result<()> {
    replace_with(from, to, crate::interrupt::caught, || {})
}

/// [`replace`], asking `stopped` before each try after the first, and
/// calling `on_retry` before each wait (a test's hooks).
fn replace_with(
    from: &Path,
    to: &Path,
    stopped: impl Fn() -> bool,
    mut on_retry: impl FnMut(),
) -> io::Result<()> {
    let mut tries = 0u64;
    loop {
        match fs::rename(from, to) {
            Err(e) if cfg!(windows) && tries < 100 && retryable(&e) && !refused(to) => {
                tries += 1;
                on_retry();
                std::thread::sleep(std::time::Duration::from_millis((5 * tries).min(50)));
                refuse_if(stopped())?;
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
        replace_with(
            &from,
            &to,
            || false,
            || {
                retries += 1;
                drop(held.take());
            },
        )
        .unwrap();
        assert!(retries >= 1);
        assert_eq!(fs::read(&to).unwrap(), b"new");
        assert_eq!(names(&d), ["a.png"]);
        fs::remove_dir_all(&d).unwrap();
    }

    /// Ctrl-C while a rename waits for a holder: the holder lets go and
    /// the stop comes in the same wait, and the rename is not tried again,
    /// so the target stays as it was (#510). Nothing but the retry hook
    /// sets either, so the test waits on nothing.
    #[cfg(windows)]
    #[test]
    fn a_rename_being_retried_stops_on_ctrl_c() {
        use std::cell::Cell;
        use std::os::windows::fs::OpenOptionsExt;
        let d = dir("held-stop");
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
        let stop = Cell::new(false);
        let err = replace_with(
            &from,
            &to,
            || stop.get(),
            || {
                drop(held.take());
                stop.set(true);
            },
        )
        .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!(fs::read(&to).unwrap(), b"old");
        assert_eq!(fs::read(&from).unwrap(), b"new");
        fs::remove_dir_all(&d).unwrap();
    }

    /// Ctrl-C part way through a sequence's commit: the frames moved stay,
    /// the rest of the old sequence is left alone (#510).
    #[test]
    fn a_staged_directory_stops_moving_frames_on_ctrl_c() {
        use std::cell::Cell;
        let d = dir("stagedir-stop");
        fs::write(d.join("frame_00000.png"), b"old0").unwrap();
        fs::write(d.join("frame_00001.png"), b"old1").unwrap();
        let s = StagedDir::create(&d).unwrap();
        fs::write(s.path().join("frame_00000.png"), b"new0").unwrap();
        fs::write(s.path().join("frame_00001.png"), b"new1").unwrap();
        // Asked once before the commit and once before each frame: the
        // stop comes after the first frame has moved.
        let asked = Cell::new(0);
        let (err, moved, total) = s
            .commit_with(|| {
                asked.set(asked.get() + 1);
                asked.get() > 2
            })
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert_eq!((moved, total), (1, 2));
        assert_eq!(names(&d), ["frame_00000.png", "frame_00001.png"]);
        assert_eq!(fs::read(d.join("frame_00000.png")).unwrap(), b"new0");
        assert_eq!(fs::read(d.join("frame_00001.png")).unwrap(), b"old1");
        fs::remove_dir_all(&d).unwrap();
    }

    /// A frame name that is a FIFO is written in place, as a single output
    /// is: it stays a FIFO and its reader gets the frame; the frame after it
    /// is moved in as usual (#510). The reader is opened without blocking
    /// before the commit, so the commit's open for writing never waits.
    #[cfg(unix)]
    #[test]
    fn a_staged_directory_writes_a_fifo_in_place() {
        use std::io::Read;
        use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
        let d = dir("stagedir-fifo");
        let fifo = d.join("frame_00000.png");
        let c = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: mkfifo on a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o644) }, 0);
        let mut reader = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&fifo)
            .unwrap();
        let s = StagedDir::create(&d).unwrap();
        fs::write(s.path().join("frame_00000.png"), b"new0").unwrap();
        fs::write(s.path().join("frame_00001.png"), b"new1").unwrap();
        let committed = s.commit();
        let mut got = Vec::new();
        let _ = reader.read_to_end(&mut got);
        committed.unwrap();
        assert!(fs::symlink_metadata(&fifo).unwrap().file_type().is_fifo());
        assert_eq!(got, b"new0");
        assert_eq!(fs::read(d.join("frame_00001.png")).unwrap(), b"new1");
        assert_eq!(names(&d), ["frame_00000.png", "frame_00001.png"]);
        fs::remove_dir_all(&d).unwrap();
    }

    /// A frame name that is a symlink to `/dev/null` (another filesystem, a
    /// device) is written through in place: the link stays, and the
    /// commit does not fail part way after earlier frames moved (#510).
    #[cfg(unix)]
    #[test]
    fn a_staged_directory_writes_through_a_link_to_a_device() {
        let d = dir("stagedir-devnull");
        fs::write(d.join("frame_00000.png"), b"old0").unwrap();
        std::os::unix::fs::symlink("/dev/null", d.join("frame_00001.png")).unwrap();
        let s = StagedDir::create(&d).unwrap();
        fs::write(s.path().join("frame_00000.png"), b"new0").unwrap();
        fs::write(s.path().join("frame_00001.png"), b"new1").unwrap();
        fs::write(s.path().join("frame_00002.png"), b"new2").unwrap();
        s.commit().unwrap();
        let link = fs::symlink_metadata(d.join("frame_00001.png")).unwrap();
        assert!(link.file_type().is_symlink());
        assert_eq!(fs::read(d.join("frame_00000.png")).unwrap(), b"new0");
        assert_eq!(fs::read(d.join("frame_00002.png")).unwrap(), b"new2");
        assert_eq!(
            names(&d),
            ["frame_00000.png", "frame_00001.png", "frame_00002.png"]
        );
        fs::remove_dir_all(&d).unwrap();
    }

    /// Frames that are symlinks into another folder (another volume, where
    /// a rename from here would fail, looks the same to this code): each is
    /// copied beside its file before any frame moves, the links stay, one
    /// that points at nothing yet makes its file, and no temporary file is
    /// left in either folder (#705).
    #[cfg(unix)]
    #[test]
    fn a_staged_directory_follows_frame_links_into_another_folder() {
        use std::cell::Cell;
        use std::os::unix::fs::symlink;
        let (d, far) = (dir("stagedir-link"), dir("stagedir-link-far"));
        fs::write(d.join("frame_00000.png"), b"old0").unwrap();
        fs::write(far.join("one.png"), b"old1").unwrap();
        symlink(far.join("one.png"), d.join("frame_00001.png")).unwrap();
        symlink(far.join("two.png"), d.join("frame_00002.png")).unwrap();
        fs::write(d.join("frame_00003.png"), b"old3").unwrap();
        let stage = || {
            let s = StagedDir::create(&d).unwrap();
            for k in 0..4 {
                let name = format!("frame_0000{k}.png");
                fs::write(s.path().join(name), format!("new{k}")).unwrap();
            }
            s
        };
        // Stopped at the last ask before the first move: both copies are
        // beside their files by then, and go with nothing moved.
        let (asked, seen) = (Cell::new(0), Cell::new(0));
        let (_, moved, total) = stage()
            .commit_with(|| {
                asked.set(asked.get() + 1);
                seen.set(names(&far).len());
                asked.get() == 4
            })
            .unwrap_err();
        assert_eq!((moved, total, seen.get()), (0, 4, 3));
        assert_eq!(names(&far), ["one.png"]);
        assert_eq!(fs::read(d.join("frame_00000.png")).unwrap(), b"old0");
        assert_eq!(fs::read(far.join("one.png")).unwrap(), b"old1");
        stage().commit().unwrap();
        for k in 0..4 {
            let f = d.join(format!("frame_0000{k}.png"));
            assert_eq!(fs::read(&f).unwrap(), format!("new{k}").as_bytes());
            let link = fs::symlink_metadata(&f).unwrap().file_type().is_symlink();
            assert_eq!(link, k == 1 || k == 2, "{k}");
        }
        assert_eq!(names(&far), ["one.png", "two.png"]);
        assert_eq!(names(&d).len(), 4);
        fs::remove_dir_all(&d).unwrap();
        fs::remove_dir_all(&far).unwrap();
    }

    /// The same across two volumes, where a rename fails (#705): the
    /// temporary folder and the one this test was built into, when they are
    /// on different ones; where they are not, nothing to test, and it says
    /// so.
    #[cfg(unix)]
    #[test]
    fn a_staged_directory_follows_a_frame_link_to_another_volume() {
        use std::os::unix::fs::MetadataExt;
        let d = dir("stagedir-xdev");
        let exe = std::env::current_exe().unwrap();
        let far = exe.with_file_name(format!("psanim-atomic-{}-xdev", std::process::id()));
        fs::create_dir_all(&far).unwrap();
        if fs::metadata(&d).unwrap().dev() == fs::metadata(&far).unwrap().dev() {
            eprintln!(
                "skipped: {} and {} are on one volume",
                d.display(),
                far.display()
            );
        } else {
            fs::write(far.join("one.png"), b"old1").unwrap();
            fs::write(d.join("probe"), b"").unwrap();
            let err = fs::rename(d.join("probe"), far.join("probe")).unwrap_err();
            assert_eq!(err.kind(), io::ErrorKind::CrossesDevices);
            fs::remove_file(d.join("probe")).unwrap();
            std::os::unix::fs::symlink(far.join("one.png"), d.join("frame_00001.png")).unwrap();
            let s = StagedDir::create(&d).unwrap();
            fs::write(s.path().join("frame_00000.png"), b"new0").unwrap();
            fs::write(s.path().join("frame_00001.png"), b"new1").unwrap();
            s.commit().unwrap();
            assert_eq!(fs::read(d.join("frame_00000.png")).unwrap(), b"new0");
            assert_eq!(fs::read(far.join("one.png")).unwrap(), b"new1");
            assert_eq!(names(&d), ["frame_00000.png", "frame_00001.png"]);
            assert_eq!(names(&far), ["one.png"]);
        }
        fs::remove_dir_all(&d).unwrap();
        fs::remove_dir_all(&far).unwrap();
    }

    /// A frame linked into a folder that is not there cannot be written:
    /// that is found before any frame moves, so the old sequence is whole
    /// (#705).
    #[cfg(unix)]
    #[test]
    fn a_frame_link_that_cannot_be_written_moves_nothing() {
        let d = dir("stagedir-link-gone");
        fs::write(d.join("frame_00000.png"), b"old0").unwrap();
        std::os::unix::fs::symlink(d.join("gone/one.png"), d.join("frame_00001.png")).unwrap();
        let s = StagedDir::create(&d).unwrap();
        fs::write(s.path().join("frame_00000.png"), b"new0").unwrap();
        fs::write(s.path().join("frame_00001.png"), b"new1").unwrap();
        let (err, moved, total) = s.commit_with(|| false).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert_eq!((moved, total), (0, 2));
        assert_eq!(fs::read(d.join("frame_00000.png")).unwrap(), b"old0");
        assert_eq!(names(&d), ["frame_00000.png", "frame_00001.png"]);
        fs::remove_dir_all(&d).unwrap();
    }

    /// Make a FIFO at `path`.
    #[cfg(unix)]
    fn mkfifo(path: &Path) {
        let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: mkfifo on a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o644) }, 0);
    }

    /// A stop that comes `ms` milliseconds from now.
    #[cfg(unix)]
    fn stop_after(ms: u64) -> impl Fn() -> bool {
        let at = std::time::Instant::now() + std::time::Duration::from_millis(ms);
        move || std::time::Instant::now() >= at
    }

    /// A FIFO nobody opens, and one whose reader stops reading with more to
    /// come: each write waits, and the stop ends the wait (#495). A blocking
    /// open or write would wait for ever.
    #[cfg(unix)]
    #[test]
    fn a_write_into_a_fifo_that_waits_stops_on_ctrl_c() {
        use std::os::unix::fs::OpenOptionsExt;
        let d = dir("fifo-stop");
        let fifo = d.join("out.png");
        mkfifo(&fifo);
        let err = write_in_place(&fifo, &mut &b"never read"[..], &stop_after(200)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        // A reader that never reads: 4 MB is more than any pipe holds.
        let _reader = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&fifo)
            .unwrap();
        let big = vec![7u8; 4 << 20];
        let err = write_in_place(&fifo, &mut &big[..], &stop_after(200)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        fs::remove_dir_all(&d).unwrap();
    }

    /// A FIFO whose reader reads it all gets every byte, more than the pipe
    /// holds at once, through the non-blocking writes.
    #[cfg(unix)]
    #[test]
    fn a_fifo_written_in_place_gets_every_byte() {
        let d = dir("fifo-all");
        let fifo = d.join("out.png");
        mkfifo(&fifo);
        let big: Vec<u8> = (0..(3u32 << 20)).map(|i| (i % 251) as u8).collect();
        let reader = {
            let fifo = fifo.clone();
            std::thread::spawn(move || fs::read(&fifo).unwrap())
        };
        write_in_place(&fifo, &mut &big[..], &|| false).unwrap();
        assert!(reader.join().unwrap() == big);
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
