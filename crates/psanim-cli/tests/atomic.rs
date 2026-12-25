//! Outputs are written atomically (#441): to a temporary file beside the
//! target, renamed into place. A reader, or a parallel run with the same
//! `-o`, sees a whole old file or a whole new one; an error leaves the old
//! file alone; no temporary file is left behind.
//!
//! These need ffmpeg, as the CI jobs on every platform have (they fail if it
//! is missing, so a test cannot pass by skipping).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicBool, Ordering};

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

/// A directory of the test's own, empty.
fn scratch(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("atomic-{name}"));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

/// A movie that fills the frame with one colour, `Duration` 1 s at 10 fps.
/// `fail_from`: from that frame on the scene raises an error.
fn movie(dir: &Path, name: &str, rgb: &str, fail_from: Option<u32>) -> PathBuf {
    let boom = fail_from.map_or(String::new(), |k| {
        format!("frame {k} ge {{ nosuchoperator }} if ")
    });
    let src = format!(
        "<< /Size [64 48] /Duration 1 /FPS 10 >> animation\n/scene {{ {boom}{rgb} setrgbcolor 0 0 64 48 rectfill }} def\n"
    );
    let path = dir.join(name);
    fs::write(&path, src).unwrap();
    path
}

fn psanim(args: &[&dyn AsRef<std::ffi::OsStr>]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_psanim"));
    for a in args {
        c.arg(a.as_ref());
    }
    c.arg("-q").output().unwrap()
}

/// Every name in `dir`, dotfiles included.
fn listing(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

fn ok(o: &Output) {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn frame_and_sheet_replace_the_old_file_and_leave_no_temporary_file() {
    let d = scratch("replace");
    let red = movie(&d, "red.ps", "1 0 0", None);
    let (frame, sheet) = (d.join("f.png"), d.join("s.png"));
    fs::write(&frame, b"old frame").unwrap();
    fs::write(&sheet, b"old sheet").unwrap();
    ok(&psanim(&[&"frame", &red, &"-o", &frame]));
    ok(&psanim(&[&"sheet", &red, &"--count", &"2", &"-o", &sheet]));
    for f in [&frame, &sheet] {
        assert!(fs::read(f).unwrap().starts_with(PNG_MAGIC), "{f:?}");
    }
    assert_eq!(listing(&d), ["f.png", "red.ps", "s.png"]);
}

#[test]
fn a_failed_frame_or_sheet_leaves_the_old_file_and_no_temporary_file() {
    let d = scratch("fail-png");
    let bad = movie(&d, "bad.ps", "1 0 0", Some(0));
    let (frame, sheet) = (d.join("f.png"), d.join("s.png"));
    fs::write(&frame, b"old frame").unwrap();
    fs::write(&sheet, b"old sheet").unwrap();
    let before = listing(&d);
    assert!(!psanim(&[&"frame", &bad, &"-o", &frame]).status.success());
    assert!(!psanim(&[&"sheet", &bad, &"-o", &sheet]).status.success());
    assert_eq!(fs::read(&frame).unwrap(), b"old frame");
    assert_eq!(fs::read(&sheet).unwrap(), b"old sheet");
    assert_eq!(listing(&d), before);
}

#[test]
fn a_target_that_cannot_be_replaced_fails_cleanly() {
    let d = scratch("not-a-file");
    let red = movie(&d, "red.ps", "1 0 0", None);
    // A directory with something in it: nothing can be written there.
    let target = d.join("out.png");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep"), b"x").unwrap();
    let before = listing(&d);
    let o = psanim(&[&"frame", &red, &"-o", &target]);
    assert!(!o.status.success());
    assert_eq!(listing(&d), before);
    assert_eq!(listing(&target), ["keep"]);
}

#[test]
fn a_video_that_fails_part_way_leaves_the_old_file_and_no_temporary_file() {
    let d = scratch("fail-video");
    let bad = movie(&d, "bad.ps", "0 0 1", Some(6));
    // The formats #24 added (named with --format) go the same way.
    for (ext, format) in &VIDEO_FORMATS {
        let out = d.join(format!("v.{ext}"));
        fs::write(&out, b"old video").unwrap();
        let before = listing(&d);
        // One thread: frames 0 to 5 are in ffmpeg's hands when frame 6 fails.
        let o = psanim(&render_args(
            &[&"render", &bad, &"-j", &"1", &"-o", &out],
            format,
        ));
        assert!(!o.status.success(), "{ext}: it should fail");
        assert_eq!(fs::read(&out).unwrap(), b"old video", "{ext}");
        assert_eq!(listing(&d), before, "{ext}");
        // And with no old file: no partial video appears.
        fs::remove_file(&out).unwrap();
        let o = psanim(&render_args(
            &[&"render", &bad, &"-j", &"1", &"-o", &out],
            format,
        ));
        assert!(!o.status.success(), "{ext}: it should fail");
        assert!(!out.exists(), "{ext}: a partial video was left");
        assert_eq!(listing(&d), ["bad.ps"], "{ext}");
    }
}

#[test]
fn a_video_replaces_the_old_file_and_leaves_no_temporary_file() {
    let d = scratch("video");
    let red = movie(&d, "red.ps", "1 0 0", None);
    for (ext, format) in &VIDEO_FORMATS {
        let out = d.join(format!("v.{ext}"));
        fs::write(&out, b"old video").unwrap();
        ok(&psanim(&render_args(
            &[&"render", &red, &"-o", &out],
            format,
        )));
        let bytes = fs::read(&out).unwrap();
        assert!(bytes.len() > 100 && bytes != b"old video", "{ext}");
    }
    assert_eq!(
        listing(&d),
        [
            "red.ps",
            "v.4444.mov",
            "v.alpha.webm",
            "v.apng",
            "v.gif",
            "v.mkv",
            "v.mov",
            "v.mp4",
            "v.webm"
        ]
    );
}

/// The video formats, as an extension and the `--format` that names it
/// when the extension does not; WebP is left out, since Homebrew's ffmpeg
/// cannot write it.
const VIDEO_FORMATS: [(&str, Option<&str>); 8] = [
    ("mp4", None),
    ("gif", None),
    ("webm", None),
    ("alpha.webm", Some("webm-alpha")),
    ("mov", Some("prores")),
    ("4444.mov", Some("prores4444")),
    ("apng", None),
    ("mkv", Some("ffv1")),
];

/// `args`, with `--format F` after them when there is one.
fn render_args<'a>(
    args: &[&'a dyn AsRef<std::ffi::OsStr>],
    format: &'a Option<&'a str>,
) -> Vec<&'a dyn AsRef<std::ffi::OsStr>> {
    let mut v = args.to_vec();
    if let Some(f) = format {
        v.push(&"--format");
        v.push(f);
    }
    v
}

#[test]
fn poster_contact_sheet_and_png_sequence_are_written_atomically() {
    let d = scratch("extras");
    let red = movie(&d, "red.ps", "1 0 0", None);
    let (poster, cs, seq) = (d.join("p.png"), d.join("c.png"), d.join("seq"));
    fs::write(&poster, b"old poster").unwrap();
    fs::write(&cs, b"old sheet").unwrap();
    ok(&psanim(&[
        &"render",
        &red,
        &"--poster",
        &poster,
        &"--contact-sheet",
        &cs,
        &"--count",
        &"3",
        &"-o",
        &d.join("v.gif"),
    ]));
    ok(&psanim(&[&"render", &red, &"-o", &seq]));
    for f in [&poster, &cs, &seq.join("frame_00000.png")] {
        assert!(fs::read(f).unwrap().starts_with(PNG_MAGIC), "{f:?}");
    }
    assert_eq!(listing(&d), ["c.png", "p.png", "red.ps", "seq", "v.gif"]);
    let frames: Vec<_> = (0..10).map(|k| format!("frame_{k:05}.png")).collect();
    assert_eq!(listing(&seq), frames);
    // A shorter render into the same directory: the stale frames go, and
    // nothing else is left.
    ok(&psanim(&[&"render", &red, &"--to", &"0.3", &"-o", &seq]));
    assert_eq!(listing(&seq), &frames[..3]);
}

/// A sequence is made in a hidden directory and moved into place when it
/// is whole (#449): a render that fails part way leaves the old sequence,
/// every frame of it, and nothing else.
#[test]
fn a_failed_png_sequence_leaves_the_old_sequence_and_no_temporary_file() {
    let d = scratch("fail-seq");
    let red = movie(&d, "red.ps", "1 0 0", None);
    let bad = movie(&d, "bad.ps", "0 0 1", Some(6));
    let seq = d.join("seq");
    ok(&psanim(&[&"render", &red, &"-o", &seq]));
    fs::write(seq.join("notes.txt"), b"mine").unwrap();
    let before: Vec<_> = listing(&seq)
        .into_iter()
        .map(|n| (fs::read(seq.join(&n)).unwrap(), n))
        .collect();
    let o = psanim(&[&"render", &bad, &"-j", &"1", &"-o", &seq]);
    assert!(!o.status.success());
    let after: Vec<_> = listing(&seq)
        .into_iter()
        .map(|n| (fs::read(seq.join(&n)).unwrap(), n))
        .collect();
    assert!(
        before == after,
        "the old sequence changed: {:?}",
        listing(&seq)
    );
    // Into a new directory: no frame appears.
    let fresh = d.join("fresh");
    let o = psanim(&[&"render", &bad, &"-j", &"1", &"-o", &fresh]);
    assert!(!o.status.success());
    assert!(listing(&fresh).is_empty(), "{:?}", listing(&fresh));
}

/// Ctrl-C (SIGINT, as a terminal sends it) or SIGTERM part way through a
/// render: the process ends by that signal, the old output is as it was,
/// and no `.psanim-*` file or directory is left (#449).
#[cfg(unix)]
#[test]
fn an_interrupted_render_leaves_the_old_output_and_no_temporary_file() {
    use std::os::unix::process::ExitStatusExt;
    use std::time::{Duration, Instant};
    let d = scratch("interrupt");
    // Long enough that it is still rendering when the signal comes.
    let slow = d.join("slow.ps");
    fs::write(
        &slow,
        "<< /Size [64 48] /Duration 600 /FPS 10 >> animation\n\
         /scene { 0 1 2000000 { pop } for 1 0 0 setrgbcolor 0 0 64 48 rectfill } def\n",
    )
    .unwrap();
    let red = movie(&d, "red.ps", "1 0 0", None);
    // SIGHUP is 1, SIGINT 2 and SIGTERM 15 on every Unix the CI runs. A
    // program read from stdin is caught too, once it has been read (#510).
    for (out, signal, name, stdin) in [
        (d.join("v.gif"), 2, "INT", false),
        (d.join("v.mp4"), 15, "TERM", false),
        (d.join("seq"), 2, "INT", false),
        (d.join("w.gif"), 2, "INT", true),
        (d.join("h.gif"), 1, "HUP", false),
        // A format that keeps alpha (#24) goes the same way.
        (d.join("v.apng"), 2, "INT", false),
    ] {
        ok(&psanim(&[&"render", &red, &"--to", &"0.3", &"-o", &out]));
        let snapshot = |p: &Path| -> Vec<(String, Vec<u8>)> {
            if p.is_dir() {
                listing(p)
                    .into_iter()
                    .map(|n| (n.clone(), fs::read(p.join(n)).unwrap()))
                    .collect()
            } else {
                vec![(String::new(), fs::read(p).unwrap())]
            }
        };
        let before = (listing(&d), snapshot(&out));
        // Killed if an assert fails, so no render is left running.
        struct Reaped(std::process::Child);
        impl Drop for Reaped {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut reaped = Reaped(
            default_signals(
                Command::new(env!("CARGO_BIN_EXE_psanim"))
                    .arg("render")
                    .arg(if stdin { Path::new("-") } else { &slow })
                    .args(["-q", "-j", "1", "-o"])
                    .arg(&out)
                    .stdin(if stdin {
                        std::process::Stdio::piped()
                    } else {
                        std::process::Stdio::inherit()
                    }),
            )
            .spawn()
            .unwrap(),
        );
        let child = &mut reaped.0;
        if let Some(mut pipe) = child.stdin.take() {
            std::io::Write::write_all(&mut pipe, &fs::read(&slow).unwrap()).unwrap();
        }
        // Wait until it has begun writing: its temporary file is there.
        let in_dir = if out.is_dir() { out.clone() } else { d.clone() };
        let started = Instant::now();
        while !listing(&in_dir).iter().any(|n| n.starts_with(".psanim-")) {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "{name}: no temporary file appeared"
            );
            assert!(
                child.try_wait().unwrap().is_none(),
                "{name}: it ended early"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        let killed = Command::new("kill")
            .arg(format!("-{name}"))
            .arg(child.id().to_string())
            .status()
            .unwrap();
        assert!(killed.success());
        let started = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "{name}: the render did not stop"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(status.signal(), Some(signal), "{name}: {status:?}");
        assert_eq!((listing(&d), snapshot(&out)), before, "{name}: {out:?}");
    }
}

/// Windows: a console Ctrl-Break part way through a render ends the
/// process with STATUS_CONTROL_C_EXIT, leaves the old output and no
/// `.psanim-*` file (#495). Ctrl-Break, not Ctrl-C: a console sends Ctrl-C
/// to a whole console or to nobody, and the render runs in a process group
/// of its own so the test is not sent it too. psanim's handler takes both.
#[cfg(windows)]
#[test]
fn ctrl_break_part_way_through_a_render_leaves_the_old_output() {
    use std::os::windows::process::CommandExt;
    use std::time::{Duration, Instant};
    use windows_sys::Win32::System::Console::{
        AllocConsole, CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent,
    };
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const STATUS_CONTROL_C_EXIT: i32 = 0xC000_013Au32 as i32;
    let d = scratch("ctrl-break");
    let slow = d.join("slow.ps");
    fs::write(
        &slow,
        "<< /Size [64 48] /Duration 600 /FPS 10 >> animation\n\
         /scene { 0 1 2000000 { pop } for 1 0 0 setrgbcolor 0 0 64 48 rectfill } def\n",
    )
    .unwrap();
    let red = movie(&d, "red.ps", "1 0 0", None);
    // A console to send the event through, when the test has none (one it
    // has already makes this fail, harmlessly). The render shares it.
    // SAFETY: no arguments; it only attaches a console to this process.
    unsafe { AllocConsole() };
    for out in [d.join("v.gif"), d.join("seq"), d.join("w.gif")] {
        ok(&psanim(&[&"render", &red, &"--to", &"0.3", &"-o", &out]));
        let snapshot = |p: &Path| -> Vec<(String, Vec<u8>)> {
            if p.is_dir() {
                listing(p)
                    .into_iter()
                    .map(|n| (n.clone(), fs::read(p.join(n)).unwrap()))
                    .collect()
            } else {
                vec![(String::new(), fs::read(p).unwrap())]
            }
        };
        let before = (listing(&d), snapshot(&out));
        // Killed if an assert fails, so no render is left running.
        struct Reaped(std::process::Child);
        impl Drop for Reaped {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut reaped = Reaped(
            Command::new(env!("CARGO_BIN_EXE_psanim"))
                .arg("render")
                .arg(&slow)
                .args(["-q", "-j", "1", "-o"])
                .arg(&out)
                .creation_flags(CREATE_NEW_PROCESS_GROUP)
                .spawn()
                .unwrap(),
        );
        let child = &mut reaped.0;
        let in_dir = if out.is_dir() { out.clone() } else { d.clone() };
        let started = Instant::now();
        while !listing(&in_dir).iter().any(|n| n.starts_with(".psanim-")) {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "{out:?}: no temporary file appeared"
            );
            assert!(
                child.try_wait().unwrap().is_none(),
                "{out:?}: it ended early"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        // The group's id is its first process's.
        // SAFETY: sends a console event to the render's group alone.
        let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, child.id()) };
        assert!(
            sent != 0,
            "GenerateConsoleCtrlEvent: {}",
            std::io::Error::last_os_error()
        );
        let started = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait().unwrap() {
                break s;
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "{out:?}: the render did not stop"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        assert_eq!(
            status.code(),
            Some(STATUS_CONTROL_C_EXIT),
            "{out:?}: {status:?}"
        );
        // ffmpeg, which had the event too, may hold its file a moment longer.
        let started = Instant::now();
        while (listing(&d), snapshot(&out)) != before && started.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!((listing(&d), snapshot(&out)), before, "{out:?}");
    }
}

/// The child starts with SIGHUP, SIGINT and SIGTERM at their default
/// action: a test run under `nohup` or as a background job would otherwise
/// pass on an ignored one, which psanim leaves ignored, and wait for ever.
#[cfg(unix)]
fn default_signals(c: &mut Command) -> &mut Command {
    signals(c, libc::SIG_DFL)
}

/// The child starts with `action` for SIGHUP, SIGINT and SIGTERM.
#[cfg(unix)]
fn signals(c: &mut Command, action: libc::sighandler_t) -> &mut Command {
    use std::os::unix::process::CommandExt;
    // SAFETY: only `signal`, which is async-signal-safe, runs between fork
    // and exec.
    unsafe {
        c.pre_exec(move || {
            for s in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
                libc::signal(s, action);
            }
            Ok(())
        })
    }
}

/// Make a FIFO at `path`.
#[cfg(unix)]
fn mkfifo(path: &Path) {
    let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: mkfifo on a NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o644) }, 0);
}

/// Send `signal` (`INT`, ...) to `child` and wait up to 20 s for it to
/// end; a child still running then is killed and the test fails.
#[cfg(unix)]
fn signal_and_wait(
    child: &mut std::process::Child,
    signal: &str,
    what: &str,
) -> std::process::ExitStatus {
    use std::time::{Duration, Instant};
    let killed = Command::new("kill")
        .arg(format!("-{signal}"))
        .arg(child.id().to_string())
        .status()
        .unwrap();
    assert!(killed.success());
    let started = Instant::now();
    loop {
        if let Some(s) = child.try_wait().unwrap() {
            return s;
        }
        if started.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{what}: one SIG{signal} did not end the run");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Read a child's output on a thread as it comes, for the text once the
/// pipe closes: a child's last write must not wait for a reader that waits
/// for it to exit (a Mac's pipe can hold as little as 512 bytes, #629).
#[cfg(unix)]
fn drain(mut r: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = r.read_to_string(&mut s);
        s
    })
}

/// The pids of `parent`'s children, those whose command line matches
/// `pattern` (a regex) when given. A listing that fails panics: it is
/// never read as no children.
#[cfg(unix)]
fn children_of(parent: u32, pattern: Option<&str>) -> Vec<String> {
    let mut pgrep = Command::new("pgrep");
    pgrep.arg("-P").arg(parent.to_string());
    if let Some(p) = pattern {
        pgrep.arg("-f").arg(p);
    }
    let out = pgrep.output().unwrap();
    // pgrep exits 1 when nothing matches.
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "pgrep failed ({}): {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// `-o` a FIFO nobody reads: the write waits for a reader, and one Ctrl-C
/// ends the wait and the run (#495). Before, the open blocked and only a
/// second Ctrl-C ended it.
#[cfg(unix)]
#[test]
fn ctrl_c_ends_a_write_into_a_fifo_nobody_reads() {
    use std::os::unix::fs::FileTypeExt;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;
    use std::time::Duration;
    let d = scratch("fifo-interrupt");
    let red = movie(&d, "red.ps", "1 0 0", None);
    let fifo = d.join("f.png");
    mkfifo(&fifo);
    // Killed if an assert fails, so no run is left waiting on the FIFO.
    struct Reaped(std::process::Child);
    impl Drop for Reaped {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
    // Nothing shows that the run has reached the wait before Ctrl-C: the
    // open that waits for a reader fails and is tried again, and holds
    // nothing. `--json` says afterwards where the Ctrl-C landed: in the
    // write, an output error "interrupted"; while the frame was drawn, the
    // engine's interrupt; before psanim caught Ctrl-C, nothing, as the
    // default action also ends the run by signal 2 (#617). Only the first
    // tests the wait, so a Ctrl-C that came too early is sent again to a
    // new run, after a longer settle.
    let wrote = format!("cannot write {}: interrupted", fifo.display());
    for settle in [1500, 6000, 24000] {
        let mut reaped = Reaped(
            default_signals(
                Command::new(env!("CARGO_BIN_EXE_psanim"))
                    .args(["frame", "-q", "--json", "-o"])
                    .arg(&fifo)
                    .arg(&red)
                    .stdout(Stdio::piped()),
            )
            .spawn()
            .unwrap(),
        );
        let child = &mut reaped.0;
        let out = drain(child.stdout.take().unwrap());
        // The frame is drawn in well under this; the run then waits on the
        // FIFO.
        std::thread::sleep(Duration::from_millis(settle));
        assert!(child.try_wait().unwrap().is_none(), "it ended early");
        let status = signal_and_wait(child, "INT", "frame -o FIFO");
        let out = out.join().unwrap();
        assert_eq!(status.signal(), Some(2), "{status:?}: {out}");
        assert!(fs::symlink_metadata(&fifo).unwrap().file_type().is_fifo());
        assert_eq!(listing(&d), ["f.png", "red.ps"]);
        if out.trim().is_empty() {
            continue; // before psanim caught Ctrl-C
        }
        let v: serde_json::Value = serde_json::from_str(out.trim()).expect(&out);
        if v["error"]["kind"] == "interrupt" {
            continue; // while the frame was drawn
        }
        assert_eq!(
            (&v["error"]["phase"], &v["error"]["message"]),
            (&"output".into(), &wrote.as_str().into()),
            "{out}"
        );
        return;
    }
    panic!("frame -o FIFO: every Ctrl-C came before the run reached the wait");
}

/// `render -o` a FIFO nobody reads: ffmpeg, which writes the video into
/// it, waits for a reader, and one Ctrl-C ends the run and ffmpeg (#539).
/// Large frames fill the pipe to ffmpeg, so psanim's write of a frame
/// waits; one small frame fits in it, so psanim waits for ffmpeg to exit.
/// Before, the write and the wait went on after the first Ctrl-C, and only
/// a second one ended psanim, leaving ffmpeg waiting on the FIFO.
#[cfg(unix)]
#[test]
fn ctrl_c_ends_a_video_render_whose_ffmpeg_waits_on_a_fifo() {
    use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    for (size, to, case) in [("640 480", "1", "write"), ("64 48", "0.1", "finish")] {
        let d = scratch(&format!("ffmpeg-fifo-{case}"));
        let src = d.join("m.ps");
        fs::write(
            &src,
            format!(
                "<< /Size [{size}] /Duration 1 /FPS 10 >> animation\n/scene {{ 1 0 0 setrgbcolor 0 0 640 480 rectfill }} def\n"
            ),
        )
        .unwrap();
        let fifo = d.join("v.gif");
        mkfifo(&fifo);
        // Kills a render left running, then opens the FIFO and closes it,
        // so an ffmpeg left waiting for a reader gets one and ends.
        struct Reaped(std::process::Child, PathBuf);
        impl Drop for Reaped {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
                // Held a moment: a writer still in its open may miss a
                // reader that comes and goes at once.
                let reader = fs::OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_NONBLOCK)
                    .open(&self.1);
                std::thread::sleep(std::time::Duration::from_millis(300));
                drop(reader);
            }
        }
        let mut reaped = Reaped(
            default_signals(
                Command::new(env!("CARGO_BIN_EXE_psanim"))
                    .args(["render", "-q", "-j", "1", "--to", to, "-o"])
                    .arg(&fifo)
                    .arg(&src)
                    .stderr(Stdio::piped()),
            )
            .spawn()
            .unwrap(),
            fifo.clone(),
        );
        let child = &mut reaped.0;
        // ffmpeg's own stderr is a log file, so only psanim holds this.
        let said = drain(child.stderr.take().unwrap());
        // The encoder: psanim's one child, and the one that writes the
        // FIFO (`ffmpeg -version`, an earlier child, is also the only one
        // while it runs). Waited for, not slept for: a loaded machine has
        // taken over 1.5 s to start psanim and get it there (#614).
        let writes_fifo = format!("atomic-ffmpeg-fifo-{case}/v\\.gif");
        let started = Instant::now();
        let ffmpeg = loop {
            assert!(
                child.try_wait().unwrap().is_none(),
                "{case}: it ended early"
            );
            let children = children_of(child.id(), None);
            if children.len() == 1 && children_of(child.id(), Some(&writes_fifo)) == children {
                break children[0].clone();
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "{case}: no encoder after 60 s; psanim's children: {children:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        // ffmpeg waits on the FIFO from the start; psanim's frames are
        // drawn in well under this, and it then waits too.
        std::thread::sleep(Duration::from_millis(1500));
        assert!(
            child.try_wait().unwrap().is_none(),
            "{case}: it ended early"
        );
        let children = children_of(child.id(), None);
        assert_eq!(
            children,
            std::slice::from_ref(&ffmpeg),
            "{case}: psanim's children"
        );
        let status = signal_and_wait(child, "INT", &format!("render -o FIFO ({case})"));
        let said = said.join().unwrap();
        assert_eq!(status.signal(), Some(2), "{case}: {status:?}: {said}");
        assert!(said.contains("interrupted"), "{case}: {said}");
        // ffmpeg is gone too, not left waiting for a reader.
        let started = Instant::now();
        while Command::new("kill")
            .args(["-0", &ffmpeg])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
        {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "{case}: ffmpeg {ffmpeg} is still running"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(fs::symlink_metadata(&fifo).unwrap().file_type().is_fifo());
        assert_eq!(listing(&d), ["m.ps", "v.gif"], "{case}");
    }
}

/// Ctrl-C after the last frame, while a movie's sounds are mixed (#576):
/// while ffmpeg reads the soundtrack to mix them over, and while the
/// second ffmpeg adds the mix to the finished video. A stand-in `ffmpeg`
/// on PATH runs the real one, but for the one call it stalls in (a
/// `sleep`, which never reads its stdin or ends by itself), and says its
/// pid when it is there, so the Ctrl-C lands where the test means it to.
/// One Ctrl-C ends the run by the signal, the stand-in is killed, the old
/// output is as it was and no `.psanim-*` file is left. Before, the decode
/// went on to its end, and the mix and limiter loops did not look.
#[cfg(unix)]
#[test]
fn ctrl_c_while_the_sounds_are_mixed_ends_the_run() {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    let real = Command::new("sh")
        .args(["-c", "command -v ffmpeg"])
        .output()
        .unwrap();
    let real = String::from_utf8_lossy(&real.stdout).trim().to_string();
    assert!(!real.is_empty(), "no ffmpeg on PATH");
    for stall in ["decode", "mux"] {
        let d = scratch(&format!("mix-interrupt-{stall}"));
        let bin = d.join("bin");
        fs::create_dir(&bin).unwrap();
        let mark = d.join("stalled");
        // The decode is the call that writes f32le to stdout (`-` last);
        // the mux, the one that copies the video.
        let pattern = if stall == "decode" {
            "*\" -f f32le \"*\" - \""
        } else {
            "*\" -c:v copy \"*"
        };
        let standin = bin.join("ffmpeg");
        fs::write(
            &standin,
            format!(
                "#!/bin/sh\ncase \" $* \" in {pattern}) echo $$ > '{}.tmp' && mv '{0}.tmp' '{0}'; exec sleep 60;; esac\nexec '{real}' \"$@\"\n",
                mark.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&standin, fs::Permissions::from_mode(0o755)).unwrap();
        // A mono tone to mix over, three seconds.
        let tone = d.join("tone.wav");
        ok(&Command::new(&real)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=f=440:d=3",
                "-ac",
                "1",
            ])
            .arg(&tone)
            .output()
            .unwrap());
        let src = d.join("m.ps");
        fs::write(
            &src,
            "<< /Size [64 48] /Duration 3 /FPS 30 /StepRate 60 >> animation\n\
             /n 0 def\n\
             /step { n 45 mod 0 eq { /click sound } if /n n 1 add def } def\n\
             /scene { 0 0 64 48 rectfill } def\n",
        )
        .unwrap();
        let out = d.join("v.mp4");
        fs::write(&out, b"before").unwrap();
        let before = listing(&d);
        struct Reaped(std::process::Child);
        impl Drop for Reaped {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let path = format!(
            "{}:{}",
            bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let mut reaped = Reaped(
            default_signals(
                Command::new(env!("CARGO_BIN_EXE_psanim"))
                    .args(["render", "-q", "--json", "-j", "1", "--audio"])
                    .arg(&tone)
                    .arg("-o")
                    .arg(&out)
                    .arg(&src)
                    .env("PATH", path)
                    .env("PSANIM_CACHE_DIR", d.with_extension("cache"))
                    .stdout(Stdio::piped()),
            )
            .spawn()
            .unwrap(),
        );
        let child = &mut reaped.0;
        // Read as it comes: a run that is not stalled is not held up by a
        // full pipe.
        let mut stdout = child.stdout.take().unwrap();
        let said = std::thread::spawn(move || {
            let mut said = String::new();
            let _ = std::io::Read::read_to_string(&mut stdout, &mut said);
            said
        });
        let started = Instant::now();
        let pid = loop {
            if let Ok(pid) = fs::read_to_string(&mark) {
                break pid.trim().to_string();
            }
            if let Some(s) = child.try_wait().unwrap() {
                let said = said.join().unwrap();
                panic!("{stall}: it ended before the stall ({s:?}): {said}");
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "{stall}: the stand-in never stalled"
            );
            std::thread::sleep(Duration::from_millis(20));
        };
        let status = signal_and_wait(child, "INT", &format!("Ctrl-C in the {stall}"));
        let said = said.join().unwrap();
        assert_eq!(status.signal(), Some(2), "{stall}: {status:?}: {said}");
        if stall == "decode" {
            // Where it landed: the decode's own error.
            assert!(
                said.contains("interrupted while ffmpeg read the soundtrack"),
                "{stall}: {said}"
            );
        }
        // The stand-in is gone, not left sleeping.
        let started = Instant::now();
        while Command::new("kill")
            .args(["-0", &pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
        {
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "{stall}: the stand-in {pid} is still running"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(fs::read(&out).unwrap(), b"before", "{stall}");
        let mut after = listing(&d);
        after.retain(|n| n != "stalled");
        assert_eq!(after, before, "{stall}");
    }
}

/// `-o` an existing name with no extension that is not a directory
/// (`/dev/null`, a file) is not made a PNG sequence: the run says to pass
/// `--format`, and with it writes the video in place (#539).
#[test]
fn an_output_with_no_extension_that_is_not_a_directory_needs_format() {
    let d = scratch("no-extension");
    let red = movie(&d, "red.ps", "1 0 0", None);
    let file = d.join("out");
    fs::write(&file, b"old").unwrap();
    let o = psanim(&[&"render", &red, &"-o", &file]);
    assert_eq!(o.status.code(), Some(2), "{o:?}");
    let said = String::from_utf8_lossy(&o.stderr);
    assert!(
        said.contains("is not a directory") && said.contains("--format"),
        "{said}"
    );
    assert_eq!(fs::read(&file).unwrap(), b"old");
    // --format png still wants a directory.
    let o = psanim(&[&"render", &red, &"--format", &"png", &"-o", &file]);
    assert_eq!(o.status.code(), Some(2), "{o:?}");
    assert_eq!(fs::read(&file).unwrap(), b"old");
    // --format names the video, whatever the name says; a file is
    // replaced whole, as usual.
    ok(&psanim(&[
        &"render",
        &red,
        &"--format",
        &"gif",
        &"-o",
        &file,
    ]));
    assert!(fs::read(&file).unwrap().starts_with(b"GIF8"));
    let mp4 = d.join("v.mp4");
    ok(&psanim(&[
        &"render",
        &red,
        &"--format",
        &"gif",
        &"-o",
        &mp4,
    ]));
    assert!(fs::read(&mp4).unwrap().starts_with(b"GIF8"));
    assert_eq!(listing(&d), ["out", "red.ps", "v.mp4"]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileTypeExt;
        let null = Path::new("/dev/null");
        let o = psanim(&[&"render", &red, &"-o", &null]);
        assert_eq!(o.status.code(), Some(2), "{o:?}");
        for f in ["mp4", "webm", "gif"] {
            ok(&psanim(&[&"render", &red, &"--format", &f, &"-o", &null]));
        }
        assert!(fs::metadata(null).unwrap().file_type().is_char_device());
    }
}

/// Ctrl-C part way through moving a PNG sequence into place: the run says
/// how many frames moved, not that the output was left as it was (#495).
/// The third frame name is a FIFO nobody reads, so the move waits there
/// with two new frames in, for as long as the test likes. `--json` gives
/// the counts too.
#[cfg(unix)]
#[test]
fn ctrl_c_part_way_through_moving_a_sequence_says_what_moved() {
    use std::os::unix::fs::FileTypeExt;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};
    for json in [false, true] {
        let d = scratch(if json {
            "partly-moved-json"
        } else {
            "partly-moved"
        });
        let red = movie(&d, "red.ps", "1 0 0", None);
        let blue = movie(&d, "blue.ps", "0 0 1", None);
        let seq = d.join("seq");
        ok(&psanim(&[&"render", &red, &"-j", &"1", &"-o", &seq]));
        let frame = |n: usize| fs::read(seq.join(format!("frame_{n:05}.png"))).unwrap();
        let (old0, old1, old3) = (frame(0), frame(1), frame(3));
        let total = listing(&seq).len();
        assert_eq!(total, 10, "{:?}", listing(&seq));
        fs::remove_file(seq.join("frame_00002.png")).unwrap();
        mkfifo(&seq.join("frame_00002.png"));
        // Killed if an assert fails, so no render is left waiting on the FIFO.
        struct Reaped(std::process::Child);
        impl Drop for Reaped {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let mut reaped = Reaped(
            default_signals(
                Command::new(env!("CARGO_BIN_EXE_psanim"))
                    .args(["render", "-q", "-j", "1", "-o"])
                    .arg(&seq)
                    .arg(&blue)
                    .args(if json { &["--json"][..] } else { &[] })
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped()),
            )
            .spawn()
            .unwrap(),
        );
        let child = &mut reaped.0;
        let out = drain(child.stdout.take().unwrap());
        let err = drain(child.stderr.take().unwrap());
        // Wait until the second frame has moved in: the move is at the FIFO.
        let started = Instant::now();
        while frame(1) == old1 {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "the move did not start"
            );
            assert!(child.try_wait().unwrap().is_none(), "it ended early");
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(300));
        let status = signal_and_wait(child, "INT", "a sequence's move");
        let said = err.join().unwrap();
        let out = out.join().unwrap();
        assert_eq!(status.signal(), Some(2), "{status:?}: {said}");
        if json {
            let v: serde_json::Value = serde_json::from_str(out.trim()).expect(&out);
            let p = &v["error"]["partly_moved"];
            assert_eq!(
                (&p["moved"], &p["total"]),
                (&2.into(), &total.into()),
                "{out}"
            );
        } else {
            assert!(
                said.contains(&format!("its first 2 of {total} frames are new")),
                "{said}"
            );
            assert!(!said.contains("left as it was"), "{said}");
        }
        assert_ne!(frame(0), old0);
        assert_eq!(frame(3), old3);
        assert!(
            fs::symlink_metadata(seq.join("frame_00002.png"))
                .unwrap()
                .file_type()
                .is_fifo()
        );
        assert!(
            !listing(&seq).iter().any(|n| n.starts_with(".psanim-")),
            "{:?}",
            listing(&seq)
        );
    }
}

/// Ctrl-C while `frame -` waits for its program on stdin ends the process
/// at once, as it did before Ctrl-C was caught (#510): nothing is being
/// written yet, so there is nothing to clean up.
#[cfg(unix)]
#[test]
fn ctrl_c_while_the_program_is_read_from_stdin_ends_the_run() {
    use std::io::Write;
    use std::os::unix::process::ExitStatusExt;
    use std::process::Stdio;
    use std::time::Duration;
    let d = scratch("stdin-interrupt");
    let mut child = default_signals(
        Command::new(env!("CARGO_BIN_EXE_psanim"))
            .args(["frame", "-", "-q", "-o"])
            .arg(d.join("f.png"))
            .stdin(Stdio::piped()),
    )
    .spawn()
    .unwrap();
    // More than a pipe holds (1 MiB at most): once it is written, the run
    // is reading. The pipe stays open, so it goes on waiting for the rest.
    let mut stdin = child.stdin.take().unwrap();
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let wrote = stdin.write_all(&b"% a comment\n".repeat(400_000));
        let _ = tell.send((wrote, stdin));
    });
    let Ok((wrote, stdin)) = told.recv_timeout(Duration::from_secs(60)) else {
        let _ = child.kill();
        let _ = child.wait();
        panic!("it does not read its program");
    };
    wrote.expect("it ended early");
    let status = signal_and_wait(&mut child, "INT", "frame - reading stdin");
    drop(stdin);
    assert_eq!(status.signal(), Some(2), "{status:?}");
    assert!(listing(&d).is_empty(), "{:?}", listing(&d));
}

/// A signal the run was started with ignored stays ignored, as `nohup` and
/// a script's background job (`&`) ask: the run goes on and its output is
/// whole.
#[cfg(unix)]
#[test]
fn a_signal_ignored_at_the_start_does_not_end_the_run() {
    use std::io::Read;
    let d = scratch("ignored-signals");
    // Noise, so that the picture is more than a pipe holds.
    let noise = d.join("noise.ps");
    fs::write(
        &noise,
        "<< /Size [800 800] /Duration 1 /FPS 10 >> animation\n\
         /scene { 0 2 798 { /y exch def 0 2 798 { rand 255 mod 255 div\n\
         rand 255 mod 255 div rand 255 mod 255 div setrgbcolor\n\
         y 2 2 rectfill } for } for } def\n",
    )
    .unwrap();
    let plain = d.join("plain.png");
    ok(&psanim(&[&"frame", &noise, &"-o", &plain]));
    let plain = fs::read(&plain).unwrap();
    assert!(plain.len() > 300_000, "{} bytes", plain.len());
    let fifo = d.join("f.png");
    mkfifo(&fifo);
    let mut child = signals(
        Command::new(env!("CARGO_BIN_EXE_psanim"))
            .args(["frame", "-q", "-o"])
            .arg(&fifo)
            .arg(&noise),
        libc::SIG_IGN,
    )
    .spawn()
    .unwrap();
    // With a byte of the picture here the run is in its write, long after
    // it would have caught the signals, and waits for the rest to be read.
    let mut reader = fs::File::open(&fifo).unwrap();
    let mut got = vec![0];
    reader.read_exact(&mut got).unwrap();
    for signal in ["HUP", "INT", "TERM"] {
        let sent = Command::new("kill")
            .arg(format!("-{signal}"))
            .arg(child.id().to_string())
            .status()
            .unwrap();
        assert!(sent.success());
    }
    reader.read_to_end(&mut got).unwrap();
    let status = child.wait().unwrap();
    assert!(status.success(), "{status:?}");
    assert!(got == plain, "{} of {} bytes", got.len(), plain.len());
}

/// The old file is held open for reading while a new one replaces it, as a
/// viewer might hold it: on Windows a rename over an open file can fail.
#[test]
fn an_output_a_reader_holds_open_is_replaced() {
    let d = scratch("held");
    let red = movie(&d, "red.ps", "1 0 0", None);
    let out = d.join("f.png");
    ok(&psanim(&[&"frame", &red, &"-o", &out]));
    let old = fs::read(&out).unwrap();
    let held = fs::File::open(&out).unwrap();
    let blue = movie(&d, "blue.ps", "0 0 1", None);
    ok(&psanim(&[&"frame", &blue, &"-o", &out]));
    drop(held);
    let new = fs::read(&out).unwrap();
    assert_ne!(old, new);
    assert!(new.starts_with(PNG_MAGIC));
    assert_eq!(listing(&d), ["blue.ps", "f.png", "red.ps"]);
}

/// Several programs write one name at once while a reader polls it: every
/// read is a whole picture from one of the writers, every writer succeeds.
fn collide(kind: &str, ext: &str, rounds: usize, writers: usize) {
    let d = scratch(&format!("collide-{kind}"));
    let programs = [
        movie(&d, "red.ps", "1 0 0", None),
        movie(&d, "blue.ps", "0 0 1", None),
    ];
    let out = d.join(format!("out.{ext}"));
    let args = |ps: &Path, to: &Path| -> Vec<std::ffi::OsString> {
        let mut a: Vec<std::ffi::OsString> = vec![kind.into(), ps.into(), "-o".into(), to.into()];
        match kind {
            "sheet" => a.extend(["--count".into(), "3".into()]),
            "render" => a.extend(["-j".into(), "1".into()]),
            _ => {}
        }
        a
    };
    // What each program makes alone, to compare with.
    let solo: Vec<Vec<u8>> = programs
        .iter()
        .enumerate()
        .map(|(i, ps)| {
            let to = d.join(format!("solo{i}.{ext}"));
            let o = Command::new(env!("CARGO_BIN_EXE_psanim"))
                .args(args(ps, &to))
                .arg("-q")
                .output()
                .unwrap();
            ok(&o);
            fs::read(&to).unwrap()
        })
        .collect();
    assert_ne!(solo[0], solo[1]);
    let names_before = listing(&d);
    let done = AtomicBool::new(false);
    let mut bad = Vec::new();
    let mut seen = 0usize;
    std::thread::scope(|s| {
        // Whole pictures only: each read is compared as it is made.
        let reader = s.spawn(|| {
            let (mut seen, mut bad) = (0usize, Vec::new());
            let mut read = || match fs::read(&out) {
                Ok(b) if solo.contains(&b) => seen += 1,
                Ok(b) => bad.push(format!(
                    "a read of {} bytes is neither writer's file",
                    b.len()
                )),
                // Not there yet, or mid-replace on a platform that says so.
                Err(_) => {}
            };
            while !done.load(Ordering::SeqCst) {
                read();
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
            read();
            (seen, bad)
        });
        for _ in 0..rounds {
            let kids: Vec<_> = (0..writers)
                .map(|i| {
                    Command::new(env!("CARGO_BIN_EXE_psanim"))
                        .args(args(&programs[i % 2], &out))
                        .arg("-q")
                        .stderr(std::process::Stdio::piped())
                        .spawn()
                        .unwrap()
                })
                .collect();
            for k in kids {
                let o = k.wait_with_output().unwrap();
                if !o.status.success() {
                    bad.push(String::from_utf8_lossy(&o.stderr).into_owned());
                }
            }
        }
        done.store(true, Ordering::SeqCst);
        let (n, more) = reader.join().unwrap();
        seen = n;
        bad.extend(more);
    });
    assert!(bad.is_empty(), "{kind}: {bad:?}");
    assert!(
        solo.contains(&fs::read(&out).unwrap()),
        "{kind}: the final file"
    );
    assert!(seen > 0, "{kind}: the reader saw no file");
    // The solo files stay; the writers and their temporary files are gone.
    let mut expected = names_before;
    expected.push(format!("out.{ext}"));
    expected.sort();
    assert_eq!(listing(&d), expected, "{kind}");
}

#[test]
fn parallel_frames_writing_one_name_each_leave_a_whole_picture() {
    collide("frame", "png", 12, 6);
}

#[test]
fn parallel_sheets_writing_one_name_each_leave_a_whole_picture() {
    collide("sheet", "png", 8, 6);
}

#[test]
fn parallel_videos_writing_one_name_each_leave_a_whole_video() {
    collide("render", "gif", 4, 4);
}

/// `-o /dev/null` and a symlinked output keep working: written in place.
#[cfg(unix)]
#[test]
fn a_device_and_a_symlink_are_written_as_before() {
    use std::os::unix::fs::FileTypeExt;
    let d = scratch("special");
    let red = movie(&d, "red.ps", "1 0 0", None);
    ok(&psanim(&[&"frame", &red, &"-o", &"/dev/null"]));
    assert!(
        fs::metadata("/dev/null")
            .unwrap()
            .file_type()
            .is_char_device()
    );
    let real = d.join("real.png");
    let link = d.join("link.png");
    fs::write(&real, b"old").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    ok(&psanim(&[&"frame", &red, &"-o", &link]));
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(fs::read(&real).unwrap().starts_with(PNG_MAGIC));
    assert_eq!(listing(&d), ["link.png", "real.png", "red.ps"]);

    // A link to a file that is not there yet creates it, and stays a link.
    let (dangling, later) = (d.join("dangling.png"), d.join("later.png"));
    std::os::unix::fs::symlink("later.png", &dangling).unwrap();
    ok(&psanim(&[&"frame", &red, &"-o", &dangling]));
    assert!(
        fs::symlink_metadata(&dangling)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(fs::read(&later).unwrap().starts_with(PNG_MAGIC));

    // A cycle of links is an error, and the links are left alone.
    let (a, b) = (d.join("a.png"), d.join("b.png"));
    std::os::unix::fs::symlink("b.png", &a).unwrap();
    std::os::unix::fs::symlink("a.png", &b).unwrap();
    assert!(!psanim(&[&"frame", &red, &"-o", &a]).status.success());
    assert!(fs::symlink_metadata(&a).unwrap().file_type().is_symlink());
    fs::remove_file(&a).unwrap();
    fs::remove_file(&b).unwrap();

    // A video through a link whose referent has another name still takes
    // its container from the name asked for.
    let (vlink, store) = (d.join("v.mp4"), d.join("store.bin"));
    std::os::unix::fs::symlink("store.bin", &vlink).unwrap();
    ok(&psanim(&[&"render", &red, &"-o", &vlink]));
    assert!(
        fs::symlink_metadata(&vlink)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(&fs::read(&store).unwrap()[4..8], b"ftyp");
    assert_eq!(
        listing(&d),
        [
            "dangling.png",
            "later.png",
            "link.png",
            "real.png",
            "red.ps",
            "store.bin",
            "v.mp4"
        ]
    );
}

/// A Unix file the user cannot write is not replaced by a rename either.
#[cfg(unix)]
#[test]
fn a_read_only_output_is_refused_as_it_was() {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch("readonly");
    let red = movie(&d, "red.ps", "1 0 0", None);
    let out = d.join("f.png");
    fs::write(&out, b"old").unwrap();
    fs::set_permissions(&out, fs::Permissions::from_mode(0o444)).unwrap();
    // Root writes anything: then there is nothing to refuse.
    if fs::OpenOptions::new().write(true).open(&out).is_err() {
        assert!(!psanim(&[&"frame", &red, &"-o", &out]).status.success());
        assert_eq!(fs::read(&out).unwrap(), b"old");
        assert_eq!(listing(&d), ["f.png", "red.ps"]);
    }
}

/// A reader that holds the file without sharing delete, as some viewers do,
/// blocks a rename on Windows until it lets go: the CLI waits for it.
#[cfg(windows)]
#[test]
fn an_output_held_without_delete_sharing_is_replaced_once_released() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = scratch("held-no-delete");
    let red = movie(&d, "red.ps", "1 0 0", None);
    let out = d.join("f.png");
    ok(&psanim(&[&"frame", &red, &"-o", &out]));
    let old = fs::read(&out).unwrap();
    // FILE_SHARE_READ only.
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(&out)
        .unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        drop(held);
    });
    let blue = movie(&d, "blue.ps", "0 0 1", None);
    ok(&psanim(&[&"frame", &blue, &"-o", &out]));
    release.join().unwrap();
    let new = fs::read(&out).unwrap();
    assert_ne!(old, new);
    assert!(new.starts_with(PNG_MAGIC));
    assert_eq!(listing(&d), ["blue.ps", "f.png", "red.ps"]);
}
