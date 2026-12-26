//! `psanim watch` (#27), driven as a browser drives it: over HTTP, while
//! its files change. Every wait is for something to become so, with a
//! minute for a slow machine; what is judged by time alone (how long a
//! half-written file is given) is tested on a clock of its own, in
//! `src/watch/files.rs`.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

const PATIENCE: Duration = Duration::from_secs(60);

/// An empty directory of the test's own.
fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("watch")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn until<T>(what: &str, mut look: impl FnMut() -> Option<T>) -> T {
    let started = Instant::now();
    loop {
        if let Some(v) = look() {
            return v;
        }
        assert!(started.elapsed() < PATIENCE, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A film of one colour, `ink`, after whatever `setup` does.
fn film(ink: &str, setup: &str) -> String {
    format!(
        "<< /Size [64 48] /Duration 2 /FPS 10 >> animation\n{setup}\n\
         /scene {{ {ink} setrgbcolor 0 0 64 48 rectfill }} def\n"
    )
}

/// `psanim watch` in `dir`, killed when the test ends however it ends.
struct Watch {
    child: Child,
    port: u16,
    /// Its `--json` lines so far.
    said: Arc<Mutex<Vec<Value>>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Answer {
    status: u16,
    head: String,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("{e}: {}", String::from_utf8_lossy(&self.body)))
    }

    /// A frame's facts and its first pixel.
    fn picture(&self) -> (Value, [u8; 4]) {
        assert!(
            self.head.contains("application/octet-stream"),
            "no picture: {}",
            String::from_utf8_lossy(&self.body)
        );
        let n = u32::from_le_bytes(self.body[..4].try_into().unwrap()) as usize;
        let facts: Value = serde_json::from_slice(&self.body[4..4 + n]).unwrap();
        let px = &self.body[4 + n..];
        assert_eq!(
            px.len() as u64,
            facts["w"].as_u64().unwrap() * facts["h"].as_u64().unwrap() * 4
        );
        (facts, px[..4].try_into().unwrap())
    }
}

impl Watch {
    fn start(dir: &Path, args: &[&str]) -> Watch {
        Watch::spawn(Watch::command(dir, args))
    }

    fn command(dir: &Path, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_psanim"));
        c.current_dir(dir)
            // `--audio`'s analyses are kept here, not in the user's cache.
            .env("PSANIM_CACHE_DIR", dir.join("cache"))
            .arg("watch")
            .args(args)
            .args(["--port", "0", "--json"]);
        c
    }

    fn spawn(mut c: Command) -> Watch {
        let mut child = c
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut watch = Watch {
            child,
            port: 0,
            said: Arc::default(),
        };
        let first = lines.next().expect("no line on stdout").unwrap();
        let first: Value = serde_json::from_str(&first).unwrap();
        assert_eq!(first["event"], "serving", "{first}");
        watch.port = first["port"].as_u64().unwrap() as u16;
        assert_eq!(first["url"], format!("http://127.0.0.1:{}/", watch.port));
        let said = watch.said.clone();
        std::thread::spawn(move || {
            for l in lines.map_while(Result::ok) {
                let v = serde_json::from_str(&l).unwrap_or_else(|e| panic!("{e}: {l}"));
                said.lock().unwrap().push(v);
            }
        });
        watch
    }

    fn connect(&self) -> TcpStream {
        let s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        s.set_read_timeout(Some(PATIENCE)).unwrap();
        s
    }

    /// Send `text` as it is and read the whole answer.
    fn raw(&self, text: &str) -> Answer {
        let mut s = self.connect();
        s.write_all(text.as_bytes()).unwrap();
        let mut all = Vec::new();
        s.read_to_end(&mut all).unwrap();
        let cut = all
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .unwrap_or_else(|| panic!("no answer: {}", String::from_utf8_lossy(&all)));
        let head = String::from_utf8(all[..cut].to_vec()).unwrap();
        Answer {
            status: head.split(' ').nth(1).unwrap().parse().unwrap(),
            head,
            body: all[cut + 4..].to_vec(),
        }
    }

    fn get_with(&self, path: &str, headers: &str) -> Answer {
        self.raw(&format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n{headers}\r\n",
            self.port
        ))
    }

    fn get(&self, path: &str) -> Answer {
        self.get_with(path, "")
    }

    /// The state an event stream opened now starts with.
    fn state(&self) -> Value {
        let mut s = self.connect();
        write!(
            s,
            "GET /events HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
            self.port
        )
        .unwrap();
        for l in BufReader::new(s).lines() {
            if let Some(data) = l.unwrap().strip_prefix("data: ") {
                return serde_json::from_str(data).unwrap();
            }
        }
        panic!("the event stream ended");
    }

    /// The state once `is` holds of it.
    fn state_when(&self, what: &str, is: impl Fn(&Value) -> bool) -> Value {
        until(what, || Some(self.state()).filter(&is))
    }

    /// Frame `k` of the film shown now, once a film is.
    fn frame(&self, k: u64) -> Answer {
        until("a frame of the newest film", || {
            let gen_ = self.state()["film"]["gen"].as_u64()?;
            let a = self.get(&format!("/frame?gen={gen_}&k={k}"));
            assert_eq!(a.status, 200);
            (!a.body.starts_with(b"{\"stale\"")).then_some(a)
        })
    }

    /// Wait until the film's first pixel is `rgb`.
    fn shows(&self, what: &str, rgb: [u8; 3]) {
        until(what, || {
            let a = self.frame(0);
            (a.head.contains("octet-stream") && a.picture().1[..3] == rgb).then_some(())
        });
    }
}

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 255, 0];
const BLUE: [u8; 3] = [0, 0, 255];

#[test]
fn the_page_and_the_frames_are_served() {
    let d = scratch("serves");
    std::fs::write(d.join("a.ps"), film("1 0 0", "(set up) =")).unwrap();
    let w = Watch::start(&d, &["a.ps", "--width", "32"]);
    let page = w.get("/");
    assert_eq!(page.status, 200);
    let html = String::from_utf8(page.body).unwrap();
    for f in ["page.js", "page.css"] {
        assert!(html.contains(f), "the page asks for {f}");
        assert_eq!(w.get(&format!("/{f}")).status, 200);
    }
    let s = w.state_when("loaded", |s| s["film"].is_object());
    assert_eq!(s["file"], "a.ps");
    assert_eq!(s["film"]["printed"], "set up\n");
    assert_eq!(s["film"]["movie"]["frames"], 20);
    assert!(s["error"].is_null() && s["sound"].is_null());
    let (facts, px) = w.frame(7).picture();
    assert_eq!(
        (&facts["k"], &facts["w"], &facts["h"]),
        (&7.into(), &32.into(), &24.into())
    );
    assert_eq!(px, [255, 0, 0, 255]);
    // Past the end is the last frame; a version not shown is no picture.
    assert_eq!(w.frame(999).picture().0["k"], 19);
    assert_eq!(w.get("/frame?gen=99&k=0").json()["stale"], true);
    // One connection serves many requests.
    let mut c = w.connect();
    let ask = format!(
        "GET /page.css HTTP/1.1\r\nHost: localhost:{}\r\n\r\n",
        w.port
    );
    for _ in 0..3 {
        c.write_all(ask.as_bytes()).unwrap();
        let mut r = BufReader::new(c.try_clone().unwrap());
        let mut len = 0;
        loop {
            let mut l = String::new();
            r.read_line(&mut l).unwrap();
            if let Some(n) = l.strip_prefix("Content-Length: ") {
                len = n.trim().parse().unwrap();
            }
            if l == "\r\n" {
                break;
            }
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body).unwrap();
        assert!(body.starts_with(b":root"));
    }
}

#[test]
fn a_save_of_any_kind_shows_the_new_film() {
    let d = scratch("saves");
    let f = d.join("a.ps");
    std::fs::write(&f, film("1 0 0", "")).unwrap();
    let w = Watch::start(&d, &["a.ps"]);
    w.shows("the first film", RED);
    // Written over.
    std::fs::write(&f, film("0 1 0", "")).unwrap();
    w.shows("a file written over", GREEN);
    // Another file moved into its place, as many editors save.
    std::fs::write(d.join("a.ps.tmp"), film("0 0 1", "")).unwrap();
    std::fs::rename(d.join("a.ps.tmp"), &f).unwrap();
    w.shows("a file renamed over", BLUE);
    // Moved away, then written anew.
    std::fs::rename(&f, d.join("a.ps~")).unwrap();
    std::fs::write(&f, film("1 0 0", "")).unwrap();
    w.shows("a file made anew", RED);
    // The same length and, on a coarse clock, the same time.
    std::fs::write(&f, film("0 1 0", "")).unwrap();
    w.shows("a save of the same length", GREEN);
    let said = w.said.lock().unwrap();
    assert!(
        said.iter()
            .all(|e| e["event"] == "loaded" && e["ok"] == true),
        "{said:?}"
    );
}

#[test]
fn an_error_keeps_the_last_good_film_until_it_is_mended() {
    let d = scratch("errors");
    let f = d.join("a.ps");
    std::fs::write(&f, film("1 0 0", "")).unwrap();
    let w = Watch::start(&d, &["a.ps"]);
    w.shows("the first film", RED);
    std::fs::write(&f, film("0 1 0", "\nnosuchword")).unwrap();
    let s = w.state_when("the error", |s| s["error"].is_object());
    assert_eq!(s["error"]["kind"], "undefined");
    assert_eq!(s["error"]["phase"], "setup");
    assert_eq!(s["error"]["line"], 3);
    assert_eq!(s["loading"], false);
    assert_eq!(w.frame(0).picture().1[..3], RED, "the last good film");
    until("the error on stdout", || {
        let said = w.said.lock().unwrap();
        said.iter()
            .any(|e| e["event"] == "error" && e["ok"] == false && e["error"]["line"] == 3)
            .then_some(())
    });
    std::fs::write(&f, film("0 0 1", "")).unwrap();
    w.shows("the mended film", BLUE);
    assert!(w.state()["error"].is_null());
    // The file gone, and back.
    std::fs::remove_file(&f).unwrap();
    w.state_when("a file gone", |s| {
        s["error"]["message"]
            .as_str()
            .is_some_and(|m| m.contains("cannot read"))
    });
    std::fs::write(&f, film("0 1 0", "")).unwrap();
    w.shows("the file back", GREEN);
    // An error in a frame: the film loads, and the frame says why.
    std::fs::write(
        &f,
        "<< /Size [64 48] /Duration 2 /FPS 10 >> animation\n\
         /scene {\n  frame 5 ge { nosuchword } if 1 0 0 setrgbcolor 0 0 64 48 rectfill } def\n",
    )
    .unwrap();
    w.shows("a film with a bad frame", RED);
    let e = w.frame(5).json();
    assert_eq!(e["k"], 5);
    assert_eq!(e["error"]["phase"], "frame");
    assert_eq!(e["error"]["backtrace"][0]["line"], 3, "{e}");
    assert_eq!(w.frame(4).picture().1[..3], RED);
}

/// The last good film stays the last good film: the threads added to draw
/// it do not take in a file saved since.
#[test]
fn the_last_good_film_is_of_one_version() {
    let d = scratch("one-version");
    let f = d.join("a.ps");
    std::fs::write(d.join("part.ps"), "/ink { 1 0 0 } def\n").unwrap();
    std::fs::write(&f, film("ink", "(part.ps) run")).unwrap();
    let w = Watch::start(&d, &["a.ps"]);
    w.shows("the first film", RED);
    std::fs::write(d.join("part.ps"), "/ink { 0 1 0 } def\n").unwrap();
    std::fs::write(&f, film("ink", "(part.ps) run nosuchword")).unwrap();
    w.state_when("the error", |s| s["error"].is_object());
    // Several frames at once are what brings more threads.
    std::thread::scope(|t| {
        for n in 0..4 {
            let w = &w;
            t.spawn(move || {
                for k in 0..10 {
                    let (_, px) = w.frame((n * 5 + k) % 20).picture();
                    assert_eq!(px[..3], RED);
                }
            });
        }
    });
}

/// A file that changed though its size and time did not (a tool that keeps
/// times put another there) is read by the next load, once.
#[test]
fn one_save_is_loaded_once() {
    let d = scratch("once");
    let old = std::time::SystemTime::now() - Duration::from_secs(3600);
    let part = |ink: &str| {
        let f = d.join("part.ps");
        std::fs::write(&f, format!("/ink {{ {ink} }} def\n")).unwrap();
        let f = std::fs::File::options().write(true).open(f).unwrap();
        f.set_modified(old).unwrap();
    };
    part("1 0 0");
    std::fs::write(d.join("a.ps"), film("ink", "(part.ps) run")).unwrap();
    let w = Watch::start(&d, &["a.ps"]);
    w.shows("the first film", RED);
    std::thread::sleep(Duration::from_millis(500));
    part("0 1 0");
    std::fs::write(d.join("a.ps"), film("ink", "(part.ps) run ")).unwrap();
    w.shows("the film saved", GREEN);
    std::thread::sleep(Duration::from_secs(1));
    // One at the start, one a file at most; a loop makes ten a second.
    let loads = w.said.lock().unwrap().len();
    assert!(loads <= 3, "{loads} loads");
}

#[test]
fn a_film_that_does_not_load_at_first_is_waited_for() {
    let d = scratch("bad-first");
    let f = d.join("a.ps");
    std::fs::write(&f, "(part.ps) run\n").unwrap();
    let w = Watch::start(&d, &["a.ps"]);
    let s = w.state_when("the error", |s| s["error"].is_object());
    assert!(s["film"].is_null());
    // The file it names appears: that is a change, too.
    std::fs::write(d.join("part.ps"), film("0 1 0", "")).unwrap();
    w.shows("the film", GREEN);
}

#[test]
fn the_files_a_film_reads_are_watched() {
    let d = scratch("inputs");
    std::fs::create_dir_all(d.join("lib")).unwrap();
    std::fs::write(d.join("lib/ink.ps"), "/ink { 1 0 0 } def\n").unwrap();
    std::fs::write(d.join("lib/all.ps"), "(lib/ink.ps) run\n").unwrap();
    std::fs::write(d.join("s.csv"), "t,green\n0,0\n").unwrap();
    std::fs::write(
        d.join("a.ps"),
        // Red from the file, green from the signal.
        film("ink exch pop /green signal exch", "(lib/all.ps) run"),
    )
    .unwrap();
    let w = Watch::start(&d, &["a.ps", "--signals", "s.csv"]);
    w.shows("the first film", RED);
    std::fs::write(d.join("s.csv"), "t,green\n0,1\n").unwrap();
    w.shows("new signals", [255, 255, 0]);
    // Two files down.
    std::fs::write(d.join("lib/ink.ps"), "/ink { 0 0 0 } def\n").unwrap();
    w.shows("a file run by a file", GREEN);
    // Signals that cannot be read are an error like any other.
    std::fs::write(d.join("s.csv"), "t,green\n0,x\n").unwrap();
    let s = w.state_when("bad signals", |s| s["error"].is_object());
    assert!(s["error"]["message"].as_str().unwrap().contains("s.csv"));
    std::fs::write(d.join("s.csv"), "t,green\n0,0\n").unwrap();
    w.shows("signals mended", [0, 0, 0]);
}

/// An event column with no marked cell is the same as no column, in `watch`
/// and in `render` (#827): pkaudio's beats are then its own, from the
/// onsets, and with no onsets there are none.
#[test]
fn an_event_column_with_no_events_reads_as_no_column() {
    let d = scratch("no_events");
    // Four hits; red the beats, green the onsets, blue the file's own beats.
    let csv = |onset: Option<bool>, beat: Option<&[u32]>| {
        let mut out = "t,audio.level".to_string();
        out += onset.map_or("", |_| ",audio.onset!");
        out += beat.map_or("", |_| ",audio.beat!");
        for k in 0..=40_u32 {
            let level = if k < 5 {
                0.0
            } else {
                0.9 - 0.15 * f64::from(k % 5)
            };
            out += &format!("\n{},{level}", f64::from(k) / 20.0);
            let hit = |on: bool| if on { ",x" } else { "," };
            out += onset.map_or("", |any| hit(any && [5, 15, 25, 35].contains(&k)));
            out += beat.map_or("", |b| hit(b.contains(&k)));
        }
        out + "\n"
    };
    std::fs::write(
        d.join("a.ps"),
        film(
            "audiobeats 20 mul 255 div /audio.onset eventcount 20 mul 255 div
             /audio.beat eventcount 20 mul 255 div",
            "/pkaudio use",
        ),
    )
    .unwrap();
    std::fs::write(d.join("s.csv"), csv(None, None)).unwrap();
    let w = Watch::start(&d, &["a.ps", "--signals", "s.csv"]);
    let loaded = w.state_when("the first film", |s| s["film"]["gen"].is_u64());
    let mut shown = loaded["film"]["gen"].as_u64().unwrap();
    let mut drawn = |name: &str, csv: String| -> ([u8; 4], Vec<u8>) {
        std::fs::write(d.join("s.csv"), &csv).unwrap();
        // The film read from this file: a version not shown before.
        let s = w.state_when(name, |s| {
            s["film"]["gen"].as_u64().is_some_and(|g| g > shown)
        });
        shown = s["film"]["gen"].as_u64().unwrap();
        let r = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .current_dir(&d)
            .args(["render", "a.ps", "--signals", "s.csv", "-q", "-o", name])
            .output()
            .unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        let mut frames: Vec<PathBuf> = std::fs::read_dir(d.join(name))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        frames.sort();
        assert_eq!(frames.len(), 20);
        (w.frame(19).picture().1, std::fs::read(&frames[19]).unwrap())
    };
    let missing = drawn("beat_missing", csv(Some(true), None));
    assert_eq!(missing.0, [80, 80, 0, 255], "four accents");
    let empty = drawn("beat_empty", csv(Some(true), Some(&[])));
    assert!(empty == missing, "{:?}", empty.0);
    let one = drawn("beat_one", csv(Some(true), Some(&[15])));
    assert_eq!(one.0, [20, 80, 20, 255], "the file's own");
    assert!(one.1 != missing.1);
    let missing = drawn("onset_missing", csv(None, None));
    assert_eq!(missing.0, [0, 0, 0, 255]);
    let empty = drawn("onset_empty", csv(Some(false), None));
    assert!(empty == missing, "{:?}", empty.0);
}

/// The film shown and the options kept for the next version are one copy of
/// the signals, beside the one the movies share (#787): 32 MB each here. A
/// save used to add two more to the four there were.
#[cfg(unix)]
#[test]
#[allow(clippy::zombie_processes)] // `wait4` reaps it.
fn the_signals_are_held_once_however_often_the_film_is_saved() {
    let d = scratch("signals");
    let mut rows = String::from("t,a,b,c,d,e,f,g,h,i,j\n");
    for k in 0..200_000 {
        rows += &format!("{k},1,2,3,4,5,6,7,8,9,1\n");
    }
    std::fs::write(d.join("s.csv"), rows).unwrap();
    let ps = d.join("a.ps");
    std::fs::write(&ps, film("/j signal 0 0", "")).unwrap();
    let mut w = Watch::start(&d, &["a.ps", "--signals", "s.csv"]);
    w.shows("the first version", RED);
    for (ink, rgb) in [
        ("0 /j signal 0", GREEN),
        ("0 0 /j signal", BLUE),
        ("/j signal 0 0", RED),
    ] {
        std::fs::write(&ps, film(ink, "")).unwrap();
        w.shows(ink, rgb);
    }
    w.child.kill().unwrap();
    let pid = w.child.id() as libc::pid_t;
    // It is reaped here, so its number may be another's by the time `w`
    // would kill it.
    std::mem::forget(w);
    // SAFETY: plain system calls on our own child, reaped only here.
    let most = unsafe {
        let mut used: libc::rusage = std::mem::zeroed();
        assert_eq!(libc::wait4(pid, std::ptr::null_mut(), 0, &mut used), pid);
        used.ru_maxrss as u64 * if cfg!(target_os = "macos") { 1 } else { 1024 }
    };
    // 130 MiB on a Mac, and 252 before.
    assert!(most < 190 << 20, "{} MiB at most", most >> 20);
}

#[test]
fn a_program_that_never_ends_is_stopped_by_the_next_save() {
    let d = scratch("endless");
    let f = d.join("a.ps");
    std::fs::write(&f, film("1 0 0", "")).unwrap();
    let w = Watch::start(&d, &["a.ps"]);
    w.shows("the first film", RED);
    // In setup: the old film stays.
    std::fs::write(&f, film("1 0 0", "{ } loop")).unwrap();
    w.state_when("a load under way", |s| s["loading"] == true);
    assert_eq!(w.frame(3).picture().1[..3], RED);
    std::fs::write(&f, film("0 1 0", "")).unwrap();
    w.shows("setup mended", GREEN);
    // In a frame: whoever waits for it is told that it will not come.
    std::fs::write(&f, film("{ } loop", "(endless) =")).unwrap();
    let s = w.state_when("the endless film", |s| s["film"]["printed"] == "endless\n");
    let gen_ = s["film"]["gen"].as_u64().unwrap();
    std::thread::scope(|t| {
        let waits = t.spawn(|| w.get(&format!("/frame?gen={gen_}&k=0")).json());
        // Time for the frame to be begun, so that it is what the save stops.
        std::thread::sleep(Duration::from_millis(500));
        assert!(!waits.is_finished(), "an endless frame was answered");
        std::fs::write(&f, film("0 0 1", "")).unwrap();
        assert_eq!(waits.join().unwrap()["stale"], true);
    });
    w.shows("the frame mended", BLUE);
}

#[test]
fn only_the_page_on_this_machine_is_answered() {
    let d = scratch("doors");
    std::fs::write(d.join("a.ps"), film("1 0 0", "")).unwrap();
    std::fs::write(d.join("secret.txt"), "secret").unwrap();
    let w = Watch::start(&d, &["a.ps"]);
    w.shows("the film", RED);
    let gen_ = w.state()["film"]["gen"].as_u64().unwrap();
    let frame = format!("/frame?gen={gen_}&k=0");
    // Another name for this address (DNS rebinding), and no name.
    for path in [
        "/",
        "/page.js",
        "/events",
        &frame,
        "/sound?id=1",
        "/voice?id=1",
    ] {
        for host in ["Host: evil.example\r\n", "Host: 127.0.0.1:1\r\n", ""] {
            let a = w.raw(&format!("GET {path} HTTP/1.1\r\n{host}\r\n"));
            assert_eq!(a.status, 403, "{path} {host}");
            assert!(!String::from_utf8_lossy(&a.body).contains("a.ps"));
        }
    }
    // Another site's page, and what a browser would let it read.
    for from in [
        "Origin: http://evil.example\r\n",
        "Origin: null\r\n",
        "Sec-Fetch-Site: cross-site\r\n",
        "Sec-Fetch-Site: same-site\r\n",
    ] {
        assert_eq!(w.get_with(&frame, from).status, 403, "{from}");
        assert_eq!(w.get_with("/events", from).status, 403, "{from}");
    }
    let own = format!("Origin: http://127.0.0.1:{}\r\n", w.port);
    let a = w.get_with(&frame, &own);
    assert_eq!(a.status, 200);
    let head = a.head.to_ascii_lowercase();
    assert!(!head.contains("access-control"), "{head}");
    for h in [
        "cross-origin-resource-policy: same-origin",
        "x-content-type-options: nosniff",
        "frame-ancestors 'none'",
        "cache-control: no-store",
    ] {
        assert!(head.contains(h), "{h}: {head}");
    }
    // Nothing of a path reaches the file system.
    for path in [
        "/a.ps",
        "/secret.txt",
        "/../secret.txt",
        "/%2e%2e/secret.txt",
        "/page.js/../secret.txt",
        "//secret.txt",
        "/page.js%00",
    ] {
        assert_eq!(w.get(path).status, 404, "{path}");
    }
    for path in [
        "/frame",
        "/frame?gen=1",
        "/frame?gen=../a&k=0",
        "/frame?gen=1&k=-1",
    ] {
        assert_eq!(w.get(path).status, 400, "{path}");
    }
    let post = format!(
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Length: 5\r\n\r\nhello",
        w.port
    );
    assert_eq!(w.raw(&post).status, 405);
    assert_eq!(w.raw("nonsense\r\n\r\n").status, 400);
    // More pages than it has room for are told so, and once they are gone
    // there is room again.
    let mut open: Vec<TcpStream> = Vec::new();
    for _ in 0..80 {
        let mut s = w.connect();
        write!(
            s,
            "GET /events HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
            w.port
        )
        .unwrap();
        open.push(s);
    }
    let refused = open
        .iter()
        .filter(|s| {
            let mut line = String::new();
            BufReader::new(*s).read_line(&mut line).unwrap();
            line.starts_with("HTTP/1.1 503 ")
        })
        .count();
    assert!((16..80).contains(&refused), "{refused}");
    drop(open);
    until("room again", || (w.get("/").status == 200).then_some(()));
    // None of that stopped it.
    w.shows("the film, still", RED);
}

/// The WAV file's length and its samples' largest size.
fn wav(bytes: &[u8]) -> (usize, i32) {
    assert_eq!(&bytes[..4], b"RIFF");
    let loudest = bytes[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|s| i32::from(i16::from_le_bytes(*s)).abs());
    ((bytes.len() - 44) / 4, loudest.max().unwrap_or(0))
}

#[test]
fn the_cues_are_heard_and_a_new_picture_leaves_the_sound_alone() {
    let d = scratch("cues");
    let f = d.join("a.ps");
    let with = |ink: &str, cues: &str| {
        film(ink, "").replace("/FPS 10", &format!("/FPS 10 /Cues [{cues}]"))
    };
    std::fs::write(&f, with("1 0 0", "[0.5 /thud]")).unwrap();
    let w = Watch::start(&d, &["a.ps"]);
    let s = w.state_when("the sound", |s| s["sound"].is_object());
    let id = s["sound"]["id"].as_u64().unwrap();
    assert_eq!(s["sound"]["seconds"], 2.0);
    let path = format!("/sound?id={id}");
    let all = w.get(&path);
    assert_eq!(all.status, 200);
    let (frames, loudest) = wav(&all.body);
    assert_eq!(frames, 96_000, "as long as the film");
    assert!(loudest > 1000);
    // Silent up to the cue, which starts on its time.
    assert_eq!(wav(&all.body[..44 + 4 * 23_990]).1, 0);
    let part = w.get_with(&path, "Range: bytes=44-143\r\n");
    assert_eq!((part.status, part.body.len()), (206, 100));
    assert!(
        part.head
            .contains(&format!("bytes 44-143/{}", all.body.len()))
    );
    assert_eq!(part.body, all.body[44..144]);
    assert_eq!(w.get_with(&path, "Range: bytes=9999999-\r\n").status, 416);
    // A new picture: the sound the page plays is not touched.
    std::fs::write(&f, with("0 1 0", "[0.5 /thud]")).unwrap();
    w.shows("a new picture", GREEN);
    assert_eq!(w.state()["sound"]["id"], id);
    // New cues: a new sound, and the old one is gone.
    std::fs::write(&f, with("0 1 0", "[1 /tick]")).unwrap();
    w.state_when("new cues", |s| {
        s["sound"]["id"].as_u64().is_some_and(|i| i != id)
    });
    assert_eq!(w.get(&path).status, 410);
    // One nothing makes: the picture is there, and the page says why there
    // is no sound.
    std::fs::write(&f, with("0 0 1", "[1 /nosuchvoice]")).unwrap();
    w.shows("the picture without its sound", BLUE);
    w.state_when("why it is silent", |s| {
        s["sound"].is_null()
            && s["sound_note"]
                .as_str()
                .is_some_and(|n| n.contains("nosuchvoice"))
    });
    // A day of film: no day of sound is made.
    let day = with("0 0 1", "[1 /tick]").replace("/Duration 2 ", "/Duration 86400 ");
    std::fs::write(&f, day).unwrap();
    w.state_when("a film too long to hear", |s| {
        s["sound_note"]
            .as_str()
            .is_some_and(|n| n.contains("86400 s long"))
    });
    std::fs::write(&f, with("0 0 1", "")).unwrap();
    w.state_when("no cues", |s| {
        s["sound"].is_null() && s["sound_note"].is_null()
    });
}

/// Whether the tools `--audio` needs are here.
fn has_ffmpeg() -> bool {
    ["ffmpeg", "ffprobe"].iter().all(|t| {
        Command::new(t)
            .arg("-version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// A mono WAV file: a click at every whole second.
fn clicks(seconds: usize) -> Vec<u8> {
    let rate = 48_000usize;
    let data: Vec<u8> = (0..seconds * rate)
        .flat_map(|i| (if i % rate < 480 { 16_000i16 } else { 0 }).to_le_bytes())
        .collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + data.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    b.extend((rate as u32).to_le_bytes());
    b.extend((2 * rate as u32).to_le_bytes());
    b.extend(b"\x02\0\x10\0data");
    b.extend((data.len() as u32).to_le_bytes());
    b.extend(data);
    b
}

#[test]
fn the_soundtrack_is_served_as_the_render_would_mix_it() {
    if !has_ffmpeg() {
        eprintln!("skipped: needs ffmpeg and ffprobe");
        return;
    }
    let d = scratch("soundtrack");
    std::fs::write(
        d.join("a.ps"),
        film("/audio.level signal 0 gt { 0 1 0 } { 1 0 0 } ifelse", ""),
    )
    .unwrap();
    std::fs::write(d.join("song.wav"), clicks(5)).unwrap();
    let w = Watch::start(
        &d,
        &["a.ps", "--audio", "song.wav", "--audio-offset", "0.25"],
    );
    let s = w.state_when("the sound", |s| s["sound"].is_object());
    let a = w.get(&format!("/sound?id={}", s["sound"]["id"]));
    // Cut to the film, and a quarter of a second late, on both sides.
    assert_eq!(wav(&a.body).0, 96_000);
    let first = a.body[44..]
        .as_chunks::<4>()
        .0
        .iter()
        .position(|f| f.iter().any(|b| *b != 0))
        .unwrap();
    assert!((11_990..12_010).contains(&first), "{first}");
    // The film hears its analysis, at the same offset.
    let ink = |k| w.frame(k).picture().1;
    assert_eq!(ink(3)[..3], GREEN);
    assert_eq!(ink(8)[..3], RED);
}

/// The ball of `docs/cli.md`, "Sounds a movie makes": it lands with a
/// `voice`, louder or softer.
fn bounce(voice: &str) -> String {
    format!(
        "<< /Size [160 90] /Duration 3 /FPS 30 /StepRate 60 >> animation\n\
         /x 20 def /y 80 def /vx 50 def /vy 0 def\n\
         /step {{ /vy vy -900 dt mul add def /x x vx dt mul add def /y y vy dt mul add def\n\
         y 6 lt vy 0 lt and {{ /y 6 def /vy vy neg 0.8 mul def\n\
         vy 40 gt {{ {voice} << /Gain vy 400 div 1 min /Pan x 80 sub 80 div >> sound }} if }} if }} def\n\
         /scene {{ newpath x y 6 0 360 arc fill }} def\n"
    )
}

/// What sounds with frame `k` alone: `[frame, voice, after, gain, pan, tick time, place in it]`.
fn sounds_of(w: &Watch, k: u64) -> Vec<Value> {
    let facts = w.frame(k).picture().0;
    let list = facts["sounds"]["list"]
        .as_array()
        .unwrap_or_else(|| panic!("{facts}"));
    list.iter().filter(|s| s[0] == k).cloned().collect()
}

#[test]
fn what_the_step_sounds_comes_with_its_frames_as_in_a_render() {
    let d = scratch("steps");
    let f = d.join("a.ps");
    std::fs::write(&f, bounce("/thud")).unwrap();
    // Into pictures, which needs no ffmpeg; it counts them all the same.
    let render = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .current_dir(&d)
        .args([
            "render", "a.ps", "-o", "frames", "--format", "png", "--json",
        ])
        .output()
        .unwrap();
    let render: Value = serde_json::from_slice(&render.stdout).unwrap();
    let count = render["sounds"]["count"].as_u64().unwrap() as usize;
    assert!(count > 3, "{render}");

    let w = Watch::start(&d, &["a.ps"]);
    // The last frame first: the order asked in is no matter.
    let last = sounds_of(&w, 89);
    let all: Vec<_> = (0..90).map(|k| sounds_of(&w, k)).collect();
    assert_eq!(all[89], last);
    let all: Vec<Value> = all.into_iter().flatten().collect();
    assert_eq!(all.len(), count);
    for s in &all {
        let (after, gain, pan) = (s[2].as_f64(), s[3].as_f64(), s[4].as_f64());
        assert!((0.0..1.0 / 30.0).contains(&after.unwrap()), "{s}");
        assert!((0.1..=1.0).contains(&gain.unwrap()), "{s}");
        assert!((-1.0..=1.0).contains(&pan.unwrap()), "{s}");
        assert_eq!(s[1], all[0][1], "one voice, whatever its gain and pan");
    }
    assert!(all[0][3].as_f64() > all[count - 1][3].as_f64(), "softer");
    // Its samples, which a new version of the film shares.
    let voice = format!("/voice?id={}", all[0][1]);
    let a = w.get(&voice);
    assert!(
        a.status == 200 && a.head.contains("audio/wav"),
        "{}",
        a.head
    );
    assert!(a.body.starts_with(b"RIFF") && a.body.len() > 5000);
    assert_eq!(w.get("/voice?id=99").status, 410);
    assert_eq!(w.get("/voice").status, 410);
    std::fs::write(&f, bounce("/thud").replace("80 def /vx", "40 def /vx")).unwrap();
    let frame = |s: &Value| s[0].as_u64().unwrap();
    let new = until("the new film", || {
        let new: Vec<Value> = (0..40).flat_map(|k| sounds_of(&w, k)).collect();
        (frame(&new[0]) != frame(&all[0])).then_some(new)
    });
    assert_eq!(new[0][1], all[0][1]);
    // A name nothing is called: the picture is there, and says why.
    std::fs::write(&f, bounce("/nosuchvoice")).unwrap();
    until("why it is silent", || {
        let (facts, _) = w.frame(89).picture();
        let said = facts["warnings"].to_string();
        (said.contains("nosuchvoice") && facts["sounds"]["list"] == Value::Array(vec![]))
            .then_some(())
    });
    // And none at all when none are wanted, or none can be made.
    let quiet = Watch::start(&d, &["a.ps", "--no-sounds"]);
    let (facts, _) = quiet.frame(89).picture();
    assert!(
        facts["sounds"].is_null() && facts["warnings"] == Value::Array(vec![]),
        "{facts}"
    );
}

#[test]
fn a_step_can_sound_a_file_of_the_map() {
    if !has_ffmpeg() {
        eprintln!("skipped: needs ffmpeg and ffprobe");
        return;
    }
    let d = scratch("step-files");
    std::fs::write(d.join("a.ps"), bounce("/mine")).unwrap();
    std::fs::write(d.join("mine.wav"), clicks(1)).unwrap();
    std::fs::write(
        d.join("map.json"),
        r#"{"mine": {"file": "mine.wav", "gain": 0.5}}"#,
    )
    .unwrap();
    let w = Watch::start(&d, &["a.ps", "--sounds", "map.json"]);
    let voice = || {
        let facts = w.frame(89).picture().0;
        facts["sounds"]["list"][0][1].as_u64()
    };
    let first = until("a sound", voice);
    let made = w.get(&format!("/voice?id={first}"));
    let level = |a: &Answer| {
        (a.body[44..].as_chunks::<2>().0.iter())
            .map(|b| i16::from_le_bytes(*b).unsigned_abs())
            .max()
            .unwrap()
    };
    // One second, at half its level.
    assert_eq!(made.body.len(), 44 + 2 * 48_000);
    assert!((7_990..8_010).contains(&level(&made)), "{}", level(&made));
    // Another recording under the same name is another voice.
    std::fs::write(d.join("mine.wav"), clicks(2)).unwrap();
    let second = until("the new file", || voice().filter(|v| *v != first));
    let made = w.get(&format!("/voice?id={second}"));
    assert_eq!(made.body.len(), 44 + 2 * 96_000);
    // One ffmpeg cannot read: said, not refused.
    std::fs::write(d.join("mine.wav"), "no sound").unwrap();
    let third = until("the broken file", || {
        voice().filter(|v| *v != first && *v != second)
    });
    let a = w.get(&format!("/voice?id={third}"));
    assert_eq!(a.status, 200);
    assert!(a.json()["error"].as_str().unwrap().contains("/mine"));
}

/// A sample that is missing is waited for: the map, which names it, is as
/// it was.
#[test]
fn a_missing_file_of_the_map_is_followed() {
    if !has_ffmpeg() {
        eprintln!("skipped: needs ffmpeg and ffprobe");
        return;
    }
    let d = scratch("missing-sample");
    let cued = film("1 0 0", "").replace("/FPS 10", "/FPS 10 /Cues [ [1 /mine] ]");
    std::fs::write(d.join("a.ps"), cued).unwrap();
    std::fs::write(d.join("b.ps"), bounce("/mine")).unwrap();
    std::fs::write(d.join("map.json"), r#"{"mine": "mine.wav"}"#).unwrap();
    let cue = Watch::start(&d, &["a.ps", "--sounds", "map.json"]);
    let step = Watch::start(&d, &["b.ps", "--sounds", "map.json"]);
    let said = |s: &Value| s.to_string().contains("no such file");
    let gone = || {
        cue.state_when("why the cue is silent", |s| said(&s["sound_note"]));
        step.state_when("why the step is silent", |s| said(&s["film"]["warnings"]));
    };
    let there = || {
        cue.state_when("the cue's sound", |s| s["sound"].is_object());
        until("the step's sound", || {
            let facts = step.frame(89).picture().0;
            facts["sounds"]["list"][0][1].as_u64()
        });
        assert!(!said(&step.state()["film"]["warnings"]));
    };
    gone();
    std::fs::write(d.join("mine.wav"), clicks(1)).unwrap();
    there();
    std::fs::remove_file(d.join("mine.wav")).unwrap();
    gone();
    std::fs::write(d.join("mine.wav"), clicks(1)).unwrap();
    there();
}

/// A script that wants the address reads one line and no more: the pipe
/// fills, and the page must not notice.
#[test]
fn a_reader_that_stops_reading_holds_up_nothing() {
    let d = scratch("unread");
    let f = d.join("a.ps");
    let long = |ink: &str| {
        let title = "x".repeat(60_000);
        film(ink, "").replace("/FPS 10", &format!("/FPS 10 /Title ({title})"))
    };
    std::fs::write(&f, long("1 0 0")).unwrap();
    let mut child = Watch::command(&d, &["a.ps"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    // A byte at a time: a buffered reader would read ahead.
    let mut first = Vec::new();
    let out = child.stdout.as_mut().unwrap();
    let mut b = [0];
    while out.read(&mut b).unwrap() == 1 && b[0] != b'\n' {
        first.push(b[0]);
    }
    let first: Value = serde_json::from_slice(&first).unwrap();
    let w = Watch {
        child,
        port: first["port"].as_u64().unwrap() as u16,
        said: Arc::default(),
    };
    for (ink, rgb) in [
        ("0 1 0", GREEN),
        ("0 0 1", BLUE),
        ("1 0 0", RED),
        ("0 1 0", GREEN),
    ] {
        std::fs::write(&f, long(ink)).unwrap();
        w.shows("a film whose lines nobody reads", rgb);
    }
}

#[test]
fn what_cannot_be_watched_is_refused() {
    let d = scratch("usage");
    std::fs::write(d.join("a.ps"), film("1 0 0", "")).unwrap();
    let taken = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port().to_string();
    for (args, code, says) in [
        (&["-"][..], 2, "stdin"),
        (&[], 2, "no program file"),
        (&["none.ps"], 2, "none.ps"),
        (&["a.ps", "-o", "b.mp4"], 2, "-o"),
        (&["a.ps", "--signals", "none.csv"], 2, "none.csv"),
        (&["a.ps", "--audio", "none.wav"], 2, "none.wav"),
        (&["a.ps", "--port", "70000"], 2, "--port"),
        (&["a.ps", "--at", "3"], 2, "--at"),
        // A port asked for by name is that port or none.
        (&["a.ps", "--port", &port], 3, &port),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .current_dir(&d)
            .arg("watch")
            .args(args)
            .arg("--json")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}");
        let e: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(e["ok"], false, "{args:?}");
        let m = e["error"]["message"].as_str().unwrap();
        assert!(m.contains(says), "{args:?}: {m}");
    }
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::{CommandExt, ExitStatusExt};

    /// A script named `name` in `dir`, to stand in for a program.
    fn script(dir: &Path, name: &str, body: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let f = dir.join(name);
        std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn with_path(c: &mut Command, bin: &Path) {
        let old = std::env::var("PATH").unwrap_or_default();
        c.env("PATH", format!("{}:{old}", bin.display()));
        // Signals at their defaults, whatever the test was started under.
        // SAFETY: only `signal`, which is async-signal-safe, runs between
        // fork and exec.
        unsafe {
            c.pre_exec(|| {
                for s in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
                    libc::signal(s, libc::SIG_DFL);
                }
                Ok(())
            });
        }
    }

    #[test]
    fn a_signal_ends_it_and_the_ffmpeg_it_started() {
        let d = scratch("signal");
        std::fs::write(d.join("song.wav"), clicks(1)).unwrap();
        // An ffmpeg that never ends, and says who it is.
        let bin = d.join("bin");
        script(
            &bin,
            "ffmpeg",
            "echo $$ > ffmpeg.pid.tmp; mv ffmpeg.pid.tmp ffmpeg.pid; exec sleep 600",
        );
        script(
            &bin,
            "ffprobe",
            r#"echo '{"streams":[{"codec_type":"audio"}],"format":{"duration":"1"}}'"#,
        );
        std::fs::write(d.join("a.ps"), film("1 0 0", "")).unwrap();
        for signal in [libc::SIGINT, libc::SIGTERM] {
            let _ = std::fs::remove_file(d.join("ffmpeg.pid"));
            let mut c = Watch::command(&d, &["a.ps", "--audio", "song.wav"]);
            with_path(&mut c, &bin);
            let mut w = Watch::spawn(c);
            let pid: i32 = until("ffmpeg started", || {
                std::fs::read_to_string(d.join("ffmpeg.pid")).ok()
            })
            .trim()
            .parse()
            .unwrap();
            // The picture does not wait for the sound.
            w.shows("the film", RED);
            // SAFETY: signals this test's own child.
            assert_eq!(unsafe { libc::kill(w.child.id() as i32, signal) }, 0);
            let status = until("it ended", || w.child.try_wait().unwrap());
            assert_eq!(status.signal(), Some(signal), "{status:?}");
            // SAFETY: signal 0 only asks whether the process is there.
            until("ffmpeg ended", || {
                (unsafe { libc::kill(pid, 0) } != 0).then_some(())
            });
        }
    }

    #[test]
    fn an_endless_program_does_not_keep_it_from_ending() {
        let d = scratch("signal-endless");
        std::fs::write(d.join("a.ps"), film("1 0 0", "{ } loop")).unwrap();
        let mut c = Watch::command(&d, &["a.ps"]);
        with_path(&mut c, &d);
        let mut w = Watch::spawn(c);
        w.state_when("a load under way", |s| s["loading"] == true);
        // SAFETY: signals this test's own child.
        assert_eq!(unsafe { libc::kill(w.child.id() as i32, libc::SIGINT) }, 0);
        let status = until("it ended", || w.child.try_wait().unwrap());
        assert_eq!(status.signal(), Some(libc::SIGINT));
    }

    #[test]
    fn a_browser_is_opened_only_when_asked() {
        let d = scratch("open");
        std::fs::write(d.join("a.ps"), film("1 0 0", "")).unwrap();
        let bin = d.join("bin");
        for name in ["open", "xdg-open"] {
            script(
                &bin,
                name,
                "echo \"$@\" > opened.tmp; ps -o pgid= -p $$ > group; mv opened.tmp opened",
            );
        }
        let mut c = Watch::command(&d, &["a.ps"]);
        with_path(&mut c, &bin);
        let w = Watch::spawn(c);
        w.shows("the film", RED);
        assert!(!d.join("opened").exists());
        // The flag takes no value: the program may follow it.
        let mut c = Watch::command(&d, &["--open", "a.ps"]);
        with_path(&mut c, &bin);
        let w = Watch::spawn(c);
        let url = until("a browser", || {
            std::fs::read_to_string(d.join("opened")).ok()
        });
        assert_eq!(url.trim(), format!("http://127.0.0.1:{}/", w.port));
        // Ctrl-C in the terminal goes to psanim's group: not to a browser.
        let group = std::fs::read_to_string(d.join("group")).unwrap();
        let group: i32 = group.trim().parse().unwrap();
        // SAFETY: only asks for the group of this test's own child.
        assert_ne!(group, unsafe { libc::getpgid(w.child.id() as i32) });
    }
}

#[cfg(windows)]
#[test]
fn ctrl_break_ends_it() {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::System::Console::{
        AllocConsole, CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent,
    };
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const STATUS_CONTROL_C_EXIT: i32 = 0xC000_013Au32 as i32;
    let d = scratch("ctrl-break");
    std::fs::write(d.join("a.ps"), film("1 0 0", "")).unwrap();
    // SAFETY: only attaches a console to this process, for the event to go
    // through; it fails harmlessly when there is one.
    unsafe { AllocConsole() };
    let mut c = Watch::command(&d, &["a.ps"]);
    c.creation_flags(CREATE_NEW_PROCESS_GROUP);
    let mut w = Watch::spawn(c);
    w.shows("the film", RED);
    // SAFETY: sends a console event to the child's group alone.
    let sent = unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, w.child.id()) };
    assert!(sent != 0, "{}", std::io::Error::last_os_error());
    let status = until("it ended", || w.child.try_wait().unwrap());
    assert_eq!(status.code(), Some(STATUS_CONTROL_C_EXIT), "{status:?}");
}
