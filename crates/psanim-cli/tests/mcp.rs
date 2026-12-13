//! `psanim mcp`, driven as an MCP client would: the handshake, each tool,
//! render jobs, and the sandbox's refusals.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const MOVIE: &str = "<< /Size [64 48] /Duration 1 /FPS 10 /Background [0 0 0] >> animation
/scene { 1 0.5 0 setrgbcolor 0 1 /linear tween 48 mul 8 add 24 8 0 360 arc fill } def
";

/// A fresh directory under the test target's scratch space.
fn fresh_dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("mcp-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    // Canonical as the server makes its roots: on Windows that is the plain
    // path, which is already absolute, not the verbatim one
    // `canonicalize` gives (`\\?\D:\...`).
    if cfg!(windows) {
        d
    } else {
        std::fs::canonicalize(&d).unwrap()
    }
}

struct Client {
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next: u64,
}

impl Client {
    /// `psanim mcp ARGS` in `cwd`, initialized.
    fn start(cwd: &Path, args: &[&str]) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg("mcp")
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        let mut c = Client {
            child,
            stdin,
            stdout,
            next: 0,
        };
        let r = c.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "capabilities": {},
                   "clientInfo": {"name": "test", "version": "0"}}),
        );
        assert_eq!(r["result"]["protocolVersion"], "2025-06-18", "{r}");
        c.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        c
    }

    fn send(&mut self, msg: &Value) {
        let s = self.stdin.as_mut().unwrap();
        writeln!(s, "{msg}").unwrap();
        s.flush().unwrap();
    }

    fn send_raw(&mut self, line: &str) -> Value {
        let s = self.stdin.as_mut().unwrap();
        writeln!(s, "{line}").unwrap();
        s.flush().unwrap();
        self.read()
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.stdout.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"))
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let id = self.next;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        let r = self.read();
        assert_eq!(r["id"], id, "{r}");
        r
    }

    /// A tool call's result object.
    fn call(&mut self, name: &str, args: Value) -> Value {
        let r = self.request("tools/call", json!({"name": name, "arguments": args}));
        r["result"].clone()
    }

    /// A tool call that must succeed: its text content.
    fn call_ok(&mut self, name: &str, args: Value) -> (String, Value) {
        let r = self.call(name, args.clone());
        assert_ne!(r["isError"], true, "{name} {args}: {r}");
        (all_text(&r), r)
    }

    /// A tool call that must fail: its message.
    fn call_err(&mut self, name: &str, args: Value) -> String {
        let r = self.call(name, args.clone());
        assert_eq!(r["isError"], true, "{name} {args} should fail: {r}");
        all_text(&r)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}

fn all_text(result: &Value) -> String {
    result["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The last line of a tool's text that is JSON.
fn facts(text: &str) -> Value {
    text.lines()
        .rev()
        .find_map(|l| serde_json::from_str::<Value>(l).ok())
        .unwrap_or_else(|| panic!("no JSON in {text}"))
}

fn image_bytes(result: &Value) -> Vec<u8> {
    let data = result["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["type"] == "image")
        .unwrap_or_else(|| panic!("no image in {result}"))["data"]
        .as_str()
        .unwrap()
        .to_string();
    decode64(&data)
}

fn decode64(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let mut out = Vec::new();
    for chunk in s.as_bytes().chunks(4) {
        let pad = chunk.iter().filter(|&&c| c == b'=').count();
        let n = chunk
            .iter()
            .map(|&c| if c == b'=' { 0 } else { u32::from(val(c)) })
            .fold(0u32, |a, v| (a << 6) | v);
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..3 - pad]);
    }
    out
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

#[test]
fn the_handshake_negotiates_and_lists_the_tools() {
    let ws = fresh_dir("handshake");
    let mut c = Client::start(&ws, &[]);
    let r = c.request("tools/list", json!({}));
    let names: Vec<&str> = r["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "check",
            "sheet",
            "frame",
            "api",
            "start_render",
            "render_status",
            "render_result",
            "cancel_render"
        ]
    );
    assert_eq!(c.request("ping", json!({}))["result"], json!({}));
    assert_eq!(c.request("nope", json!({}))["error"]["code"], -32601);
    assert_eq!(c.send_raw("{not json")["error"]["code"], -32700);
    assert_eq!(c.send_raw("[1, 2]")["error"]["code"], -32600);
    // A revision this server does not know: it offers its newest.
    let r = c.request(
        "initialize",
        json!({"protocolVersion": "2099-01-01", "capabilities": {}}),
    );
    assert_eq!(r["result"]["protocolVersion"], "2025-11-25");
    assert_eq!(r["result"]["serverInfo"]["name"], "psanim");
    let instructions = r["result"]["instructions"].as_str().unwrap();
    assert!(
        instructions.contains(&ws.display().to_string()),
        "{instructions}"
    );
    // No revision at all is refused.
    let r = c.request("initialize", json!({"capabilities": {}}));
    assert_eq!(r["error"]["code"], -32602);
    // An unknown tool is a protocol error; a bad argument a tool error.
    let r = c.request("tools/call", json!({"name": "nope", "arguments": {}}));
    assert_eq!(r["error"]["code"], -32602);
    let msg = c.call_err("check", json!({"source": MOVIE, "bogus": 1}));
    assert!(msg.contains("unknown argument 'bogus'"), "{msg}");
}

#[test]
fn version_and_help_print_without_serving() {
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(["mcp", "--version"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        format!("psanim-mcp {}", env!("CARGO_PKG_VERSION"))
    );
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(["mcp", "--timeout", "0"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2), "a bad limit stops the server");
}

#[test]
fn check_reports_as_json_from_source_and_from_path() {
    let ws = fresh_dir("check");
    std::fs::write(ws.join("movie.ps"), MOVIE).unwrap();
    let mut c = Client::start(&ws, &[]);
    let (t, _) = c.call_ok("check", json!({"source": MOVIE, "count": 4}));
    let report = facts(&t);
    assert_eq!(report["ok"], true);
    assert_eq!(report["movie"]["frames"], 10);
    assert_eq!(report["file"], "(source)");
    let (t, _) = c.call_ok("check", json!({"path": "movie.ps"}));
    assert_eq!(facts(&t)["movie"]["width"], 64);
    // A program error comes back as the error report, backtrace and all.
    let msg = c.call_err(
        "check",
        json!({"source": "<< /Size [64 48] /Duration 1 >> animation /scene { nosuchword } def"}),
    );
    assert!(msg.contains("nosuchword"), "{msg}");
    assert!(msg.contains("undefined"), "{msg}");
    let msg = c.call_err("check", json!({}));
    assert!(msg.contains("source"), "{msg}");
    let msg = c.call_err("check", json!({"source": MOVIE, "path": "movie.ps"}));
    assert!(msg.contains("not both"), "{msg}");
}

#[test]
fn sheet_and_frame_return_pngs_and_save_them_inside_the_root() {
    let ws = fresh_dir("images");
    let mut c = Client::start(&ws, &[]);
    let (t, r) = c.call_ok(
        "sheet",
        json!({"source": MOVIE, "count": 4, "cols": 2, "thumb": 64, "out_path": "out/sheet.png"}),
    );
    assert!(image_bytes(&r).starts_with(PNG));
    let saved = ws.join("out").join("sheet.png");
    assert!(t.contains(&format!("wrote {}", saved.display())), "{t}");
    assert_eq!(std::fs::read(&saved).unwrap(), image_bytes(&r));
    assert_eq!(facts(&t)["frames"], json!([0, 3, 6, 9]));

    let (t, r) = c.call_ok(
        "frame",
        json!({"source": MOVIE, "t": 0.5, "width": 128, "params": {"unused": 3}, "seed": 7}),
    );
    assert!(image_bytes(&r).starts_with(PNG));
    let f = facts(&t);
    assert_eq!(f["width"], 128);
    assert_eq!(f["frame"], 5);
    assert!(!t.contains("wrote"), "no out_path, no file: {t}");
    let (_, r) = c.call_ok("frame", json!({"source": MOVIE, "frame": 9}));
    assert!(image_bytes(&r).starts_with(PNG));
}

/// `texts` is the command line's `--text NAME=VALUE` (#643), for every
/// tool that loads a movie, over a signals CSV's text column.
#[test]
fn texts_reach_textsignal_in_every_movie_tool() {
    let ws = fresh_dir("texts");
    std::fs::write(
        ws.join("titles.csv"),
        "t,title$,caption$\n0,from the file,kept\n",
    )
    .unwrap();
    let movie = "<< /Size [64 48] /Duration 1 /FPS 4 >> animation
/scene { /title (none) textsignal print (|) print /caption (none) textsignal print (;) print /empty (unset) textsignal print (.) print } def";
    let texts = json!({"title": "Hello, w\u{f6}rld=1", "empty": ""});
    let mut c = Client::start(&ws, &[]);
    for (tool, extra) in [
        ("check", json!({"count": 2})),
        ("frame", json!({"t": 0})),
        ("sheet", json!({"count": 2, "thumb": 32})),
    ] {
        let mut args = json!({"source": movie, "texts": texts, "signals": ["titles.csv"]});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let (t, _) = c.call_ok(tool, args);
        let printed = facts(&t)["printed"].as_str().unwrap_or("").to_string();
        assert!(
            printed.contains("Hello, w\u{f6}rld=1|kept;."),
            "{tool}: the text wins over the file's column: {t}"
        );
    }
    for (texts, want) in [
        (json!(["title=x"]), "texts must be an object"),
        (json!({"title": 3}), "texts.title must be a string"),
        (json!({"": "x"}), "'' is not a text signal name"),
        (json!({"a=b": "c"}), "'a=b' is not a text signal name"),
        (json!({"title": "a\u{0}b"}), "no NUL"),
        (json!({"title": "x".repeat(513)}), "at most 512 bytes"),
    ] {
        let msg = c.call_err("check", json!({"source": movie, "texts": texts}));
        assert!(msg.contains(want), "{want}: {msg}");
    }
    let many: serde_json::Map<String, Value> =
        (0..33).map(|i| (format!("t{i}"), json!("x"))).collect();
    let msg = c.call_err("frame", json!({"source": movie, "texts": many}));
    assert!(msg.contains("at most 32"), "{msg}");
    // Within each limit, but too long for a Windows command line once its
    // quotes are escaped.
    let quotes: serde_json::Map<String, Value> = (0..32)
        .map(|i| (format!("{i:0>128}"), json!("\"".repeat(512))))
        .collect();
    let msg = c.call_err("check", json!({"source": movie, "texts": quotes}));
    assert!(msg.contains("on the command line"), "{msg}");
    // A render job refuses bad texts before it starts.
    let msg = c.call_err(
        "start_render",
        json!({"source": movie, "out_path": "a.gif", "texts": {"": "x"}}),
    );
    assert!(msg.contains("not a text signal name"), "{msg}");
    assert!(!ws.join("a.gif").exists());
}

#[test]
fn api_lists_the_vocabulary_and_explains_a_word() {
    let ws = fresh_dir("api");
    let mut c = Client::start(&ws, &[]);
    let (t, _) = c.call_ok("api", json!({}));
    assert!(t.contains("tween"), "{t}");
    let (t, _) = c.call_ok("api", json!({"word": "tween"}));
    let v: Value = serde_json::from_str(&t).unwrap();
    assert_eq!(v[0]["name"], "tween");
    let (t, _) = c.call_ok("api", json!({"libs": true}));
    assert!(t.contains("pkmotion"), "{t}");
    let msg = c.call_err("api", json!({"word": "--json"}));
    assert!(msg.contains("not a word"), "{msg}");
}

#[test]
fn out_path_stays_inside_the_output_root() {
    let base = fresh_dir("outpath");
    let ws = base.join("ws");
    let other = base.join("other");
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, ws.join("link")).unwrap();
    let mut c = Client::start(&ws, &[]);
    let sheet = |p: &str| json!({"source": MOVIE, "count": 2, "thumb": 32, "out_path": p});
    for (path, why) in [
        ("../escape.png", "no .."),
        (
            &*other.join("abs.png").to_string_lossy(),
            "outside the output root",
        ),
        ("a.jpg", "must end in .png"),
        (".hidden/a.png", "dot-"),
        ("sub/.a.png", "dot-"),
        ("", "empty"),
    ] {
        let msg = c.call_err("sheet", sheet(path));
        assert!(msg.contains(why), "{path}: {msg}");
    }
    #[cfg(unix)]
    {
        let msg = c.call_err("sheet", sheet("link/a.png"));
        assert!(msg.contains("symlink"), "{msg}");
        // Nothing is created through the link before the refusal.
        let msg = c.call_err("sheet", sheet("link/sub/deeper/a.png"));
        assert!(msg.contains("symlink"), "{msg}");
        assert!(
            !other.join("sub").exists(),
            "a directory was made outside the root"
        );
        // A symlink at the destination is replaced, not followed.
        let target = other.join("target.png");
        std::fs::write(&target, b"keep").unwrap();
        std::os::unix::fs::symlink(&target, ws.join("dest.png")).unwrap();
        c.call_ok("sheet", sheet("dest.png"));
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");
        assert!(
            !std::fs::symlink_metadata(ws.join("dest.png"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }
    // An absolute path spelled inside the root is fine.
    c.call_ok("sheet", sheet(&ws.join("inside.png").to_string_lossy()));
    assert!(ws.join("inside.png").is_file());
    // The one file there is the symlink test's target (Unix only).
    assert_eq!(
        std::fs::read_dir(&other).unwrap().count(),
        usize::from(cfg!(unix)),
        "nothing written outside"
    );
    // Started in / with no --out-root, out_path is off.
    let mut c = Client::start(Path::new("/"), &[]);
    let msg = c.call_err("sheet", sheet("a.png"));
    assert!(msg.contains("out_path is off"), "{msg}");
}

#[test]
fn programs_and_the_files_named_read_only_inside_the_read_roots() {
    let base = fresh_dir("reads");
    let ws = base.join("ws");
    let other = base.join("other");
    let extra = base.join("extra");
    for d in [&ws, &other, &extra] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(other.join("secret.ps"), "/secret 42 def").unwrap();
    std::fs::write(other.join("movie.ps"), MOVIE).unwrap();
    std::fs::write(extra.join("movie.ps"), MOVIE).unwrap();
    std::fs::write(ws.join("sibling.ps"), "/sibling 7 def").unwrap();
    let reads = |file: &str| {
        format!("<< /Size [64 48] /Duration 1 >> animation\n({file}) run\n/scene {{ }} def")
    };
    let mut c = Client::start(&ws, &["--allow-read", &extra.to_string_lossy()]);
    // A sibling file resolves against the workspace, from source and from path.
    c.call_ok("check", json!({"source": reads("sibling.ps")}));
    std::fs::write(ws.join("reader.ps"), reads("sibling.ps")).unwrap();
    c.call_ok("check", json!({"path": "reader.ps"}));
    // Outside the roots, the program is refused by the interpreter...
    let msg = c.call_err(
        "check",
        json!({"source": reads(&other.join("secret.ps").to_string_lossy())}),
    );
    assert!(msg.contains("invalidfileaccess"), "{msg}");
    let msg = c.call_err("check", json!({"source": reads("../other/secret.ps")}));
    assert!(msg.contains("invalidfileaccess"), "{msg}");
    // ...and path, signals and audio by the server.
    let msg = c.call_err(
        "check",
        json!({"path": other.join("movie.ps").to_string_lossy()}),
    );
    assert!(msg.contains("outside the read roots"), "{msg}");
    let msg = c.call_err("check", json!({"path": "../other/movie.ps"}));
    assert!(msg.contains("outside the read roots"), "{msg}");
    let msg = c.call_err(
        "check",
        json!({"source": MOVIE, "signals": [other.join("movie.ps").to_string_lossy()]}),
    );
    assert!(msg.contains("outside the read roots"), "{msg}");
    let msg = c.call_err(
        "start_render",
        json!({"source": MOVIE, "out_path": "a.gif", "audio": "../other/movie.ps"}),
    );
    assert!(msg.contains("outside the read roots"), "{msg}");
    // A soundtrack that would make ffmpeg read further files (a playlist)
    // is refused even inside the roots.
    std::fs::write(
        ws.join("list.m3u8"),
        format!(
            "#EXTM3U\n#EXTINF:1,\nfile://{}\n",
            other.join("secret.ps").display()
        ),
    )
    .unwrap();
    let msg = c.call_err(
        "start_render",
        json!({"source": MOVIE, "out_path": "a.mp4", "audio": "list.m3u8"}),
    );
    assert!(msg.contains("playlists"), "{msg}");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(other.join("movie.ps"), ws.join("link.ps")).unwrap();
        let msg = c.call_err("check", json!({"path": "link.ps"}));
        assert!(msg.contains("outside the read roots"), "{msg}");
    }
    // --allow-read adds a root.
    c.call_ok(
        "check",
        json!({"path": extra.join("movie.ps").to_string_lossy()}),
    );
}

#[test]
fn limits_bound_pixels_bytes_and_time() {
    let ws = fresh_dir("limits");
    let mut c = Client::start(
        &ws,
        &[
            "--max-pixels",
            "20000",
            "--max-input-bytes",
            "400",
            "--timeout",
            "3",
        ],
    );
    let msg = c.call_err("frame", json!({"source": MOVIE, "width": 640}));
    assert!(msg.contains("over this server's limit"), "{msg}");
    c.call_ok("frame", json!({"source": MOVIE, "width": 128}));
    let msg = c.call_err("sheet", json!({"source": MOVIE, "thumb": 320, "count": 12}));
    assert!(msg.contains("over this server's limit"), "{msg}");
    let msg = c.call_err(
        "check",
        json!({"source": format!("{MOVIE}{}", "%".repeat(500))}),
    );
    assert!(msg.contains("at most 400"), "{msg}");
    let msg = c.call_err("sheet", json!({"source": MOVIE, "count": 49}));
    assert!(msg.contains("count"), "{msg}");
    let msg = c.call_err("sheet", json!({"source": MOVIE, "thumb": 5000}));
    assert!(msg.contains("thumb"), "{msg}");
    // A movie that never finishes a frame is killed at the limit.
    let started = Instant::now();
    let msg = c.call_err(
        "check",
        json!({"source": "<< /Size [64 48] /Duration 1 >> animation /scene { { } loop } def"}),
    );
    assert!(msg.contains("3s limit") || msg.contains("time"), "{msg}");
    assert!(
        started.elapsed() < Duration::from_secs(25),
        "{:?}",
        started.elapsed()
    );
}

/// Whether ffmpeg is on PATH (renders need it).
fn have_ffmpeg() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// The processes a render job started under the server `server` (psanim and
/// ffmpeg, which write into the server's scratch directory, named for its
/// pid), as `pid name` lines. None on a platform with no way to list them.
/// `Err` when the listing itself failed, to start or to run (a loaded
/// machine can fail one): never an empty list, which is what proves
/// nothing is left.
fn job_processes(server: u32) -> Option<Result<Vec<String>, String>> {
    let pattern = format!("psanim-mcp-{server}-");
    #[cfg(unix)]
    let out = Command::new("pgrep").args(["-fl", &pattern]).output();
    #[cfg(windows)]
    let out = Command::new("powershell.exe")
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!(
            r#"$ErrorActionPreference = 'Stop'; Get-CimInstance Win32_Process -Filter "Name='ffmpeg.exe' or Name='psanim.exe'" | Where-Object {{ $_.CommandLine -like '*{pattern}*' }} | ForEach-Object {{ "$($_.ProcessId) $($_.Name)" }}"#
        ))
        .output();
    #[cfg(not(any(unix, windows)))]
    return None;
    #[cfg(any(unix, windows))]
    {
        let out = match out {
            Ok(out) => out,
            Err(e) => return Some(Err(format!("cannot list processes: {e}"))),
        };
        // pgrep exits 1 for no match; PowerShell exits 0 with no output.
        let listed = if cfg!(unix) {
            matches!(out.status.code(), Some(0 | 1))
        } else {
            out.status.success()
        };
        if !listed {
            return Some(Err(format!(
                "listing processes failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            )));
        }
        Some(Ok(String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty())
            .collect()))
    }
}

/// Wait until the render job `job`'s ffmpeg is running under `server` (a
/// cancel or a time limit that lands before ffmpeg has started proves
/// nothing): `Ok` once it is seen, or when this platform cannot list
/// processes. `Err` with the job's error when the job ended first, which a
/// time limit shorter than a slow machine takes to start ffmpeg does (#572).
fn wait_for_ffmpeg(c: &mut Client, job: &str, server: u32) -> Result<(), String> {
    let started = Instant::now();
    loop {
        // A listing that failed has not seen ffmpeg yet; the job's state
        // still ends the wait.
        let seen = match job_processes(server) {
            None => return Ok(()),
            Some(Ok(p)) if p.iter().any(|l| l.to_lowercase().contains("ffmpeg")) => return Ok(()),
            Some(p) => p,
        };
        // Asked after the listing: a job still running now was running
        // while the listing looked, so ffmpeg can still appear.
        let (t, _) = c.call_ok("render_status", json!({"job_id": job}));
        let f = facts(&t);
        if f["state"] != "running" {
            let r = c.call("render_result", json!({"job_id": job}));
            return Err(format!(
                "job {job} ended {f} after {:?} with no ffmpeg seen: {}",
                started.elapsed(),
                all_text(&r)
            ));
        }
        // The job's own limit ends the wait; this bounds a job that hangs.
        assert!(
            started.elapsed() < Duration::from_secs(300),
            "job {job} still running after {:?} and the render started no ffmpeg: {seen:?}",
            started.elapsed()
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Wait until nothing a render job started is left under `server`: a
/// listing that succeeded and found nothing. A failed listing proves
/// nothing either way, so it is asked again.
fn wait_until_none(server: u32) {
    let started = Instant::now();
    loop {
        let last = match job_processes(server) {
            None => return,
            Some(Ok(left)) if left.is_empty() => return,
            Some(last) => last,
        };
        assert!(
            started.elapsed() < Duration::from_secs(60),
            "still running after the job was stopped, or not listed: {last:?}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn wait_for(c: &mut Client, job: &str, state: &str) -> Value {
    let started = Instant::now();
    loop {
        let (t, _) = c.call_ok("render_status", json!({"job_id": job}));
        let f = facts(&t);
        if f["state"] == state {
            return f;
        }
        assert!(f["state"] == "running", "job {job}: {f}");
        assert!(started.elapsed() < Duration::from_secs(120), "{f}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn a_render_job_writes_the_file_and_a_cancelled_one_writes_nothing() {
    if !have_ffmpeg() {
        eprintln!("skipped: needs ffmpeg");
        return;
    }
    let ws = fresh_dir("render");
    let mut c = Client::start(&ws, &["--max-jobs", "1"]);
    let msg = c.call_err("start_render", json!({"source": MOVIE}));
    assert!(msg.contains("out_path"), "{msg}");
    let msg = c.call_err(
        "start_render",
        json!({"source": MOVIE, "out_path": "a.png"}),
    );
    assert!(msg.contains(".mp4"), "{msg}");
    // `format` names what the extension does not, and must match it (#24).
    for (args, says) in [
        (json!({"out_path": "a.mkv"}), "needs format ffv1"),
        (
            json!({"out_path": "a.mp4", "format": "ffv1"}),
            "writes a .mkv",
        ),
        (
            json!({"out_path": "a.mov", "format": "h264"}),
            "format must be one of",
        ),
        (
            json!({"out_path": "a.gif", "gif_dither": "--json"}),
            "gif_dither: '--json' is not a dither",
        ),
        (json!({"out_path": "a.gif", "gif_colors": 1}), "gif_colors"),
    ] {
        let mut args = args;
        args["source"] = json!(MOVIE);
        let msg = c.call_err("start_render", args);
        assert!(msg.contains(says), "{msg}");
    }
    let (t, _) = c.call_ok(
        "start_render",
        json!({"source": MOVIE, "out_path": "films/a.mkv", "format": "ffv1"}),
    );
    let job = facts(&t)["job_id"].as_str().unwrap().to_string();
    wait_for(&mut c, &job, "done");
    let mkv = std::fs::read(ws.join("films").join("a.mkv")).unwrap();
    assert_eq!(&mkv[..4], &[0x1a, 0x45, 0xdf, 0xa3], "not Matroska");
    let (t, _) = c.call_ok(
        "start_render",
        json!({"source": MOVIE, "out_path": "films/a.gif", "gif_colors": 16, "gif_dither": "bayer:2"}),
    );
    let job = facts(&t)["job_id"].as_str().unwrap().to_string();
    wait_for(&mut c, &job, "done");
    let (t, _) = c.call_ok("render_result", json!({"job_id": job}));
    let gif = ws.join("films").join("a.gif");
    assert!(t.contains(&format!("wrote {}", gif.display())), "{t}");
    assert_eq!(&std::fs::read(&gif).unwrap()[..6], b"GIF89a");
    assert_eq!(facts(&t)["frames"], 10);

    // A long one, cancelled: nothing at its out_path.
    let long = "<< /Size [320 240] /Duration 600 /FPS 30 >> animation
/scene { 0 1 200 { pop 1 0 0 setrgbcolor 0 0 320 240 rectfill } for } def";
    let (t, _) = c.call_ok(
        "start_render",
        json!({"source": long, "out_path": "long.mp4"}),
    );
    let job = facts(&t)["job_id"].as_str().unwrap().to_string();
    // One job at a time on this server.
    let msg = c.call_err(
        "start_render",
        json!({"source": MOVIE, "out_path": "b.gif"}),
    );
    assert!(msg.contains("busy"), "{msg}");
    let server = c.child.id();
    wait_for_ffmpeg(&mut c, &job, server).unwrap_or_else(|e| panic!("{e}"));
    let (t, _) = c.call_ok("cancel_render", json!({"job_id": job}));
    assert_eq!(facts(&t)["state"], "cancelled");
    let msg = c.call_err("render_result", json!({"job_id": job}));
    assert!(msg.contains("cancelled"), "{msg}");
    std::thread::sleep(Duration::from_millis(500));
    assert!(!ws.join("long.mp4").exists());
    // Nothing the job started (ffmpeg writes into the server's scratch
    // directory, named for its pid) outlives the cancel.
    wait_until_none(server);
    let leftovers: Vec<_> = std::fs::read_dir(&ws)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".psanim-mcp"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
    let msg = c.call_err("render_status", json!({"job_id": "r999"}));
    assert!(msg.contains("no render job"), "{msg}");
}

#[test]
fn the_command_line_reads_a_program_from_stdin() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(["check", "-", "--json"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(MOVIE.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["ok"], true);
    assert_eq!(v["movie"]["frames"], 10);
}

#[test]
fn a_cancelled_call_is_killed_and_gets_no_reply() {
    let ws = fresh_dir("cancel");
    let mut c = Client::start(&ws, &["--timeout", "60"]);
    let looping = "<< /Size [64 48] /Duration 1 >> animation /scene { { } loop } def";
    c.next += 1;
    let id = c.next;
    c.send(&json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                   "params": {"name": "check", "arguments": {"source": looping}}}));
    std::thread::sleep(Duration::from_millis(300));
    c.send(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                   "params": {"requestId": id, "reason": "test"}}),
    );
    // The next reply is the next request's: the cancelled one never answers.
    let started = Instant::now();
    let (t, _) = c.call_ok("check", json!({"source": MOVIE}));
    assert_eq!(facts(&t)["ok"], true);
    assert!(started.elapsed() < Duration::from_secs(20));
    // And it no longer counts against the calls running at once.
    for _ in 0..4 {
        c.call_ok("api", json!({"word": "now"}));
    }
}

/// `no_sounds` is the command line's `--no-sounds` (#629): the movie's
/// sounds are counted, never mixed.
#[test]
fn a_render_job_can_leave_the_sounds_out() {
    if !have_ffmpeg() {
        eprintln!("skipped: needs ffmpeg");
        return;
    }
    let ws = fresh_dir("no_sounds");
    let mut c = Client::start(&ws, &[]);
    let clicks = "<< /Size [64 48] /Duration 1 /FPS 10 /StepRate 60 >> animation
/n 0 def
/step { n 30 mod 0 eq { /click sound } if /n n 1 add def } def
/scene { 0 0 64 48 rectfill } def";
    let msg = c.call_err(
        "start_render",
        json!({"source": clicks, "out_path": "a.mp4", "no_sounds": "yes"}),
    );
    assert!(msg.contains("no_sounds must be true or false"), "{msg}");
    let (t, _) = c.call_ok(
        "start_render",
        json!({"source": clicks, "out_path": "a.mp4", "no_sounds": true}),
    );
    let job = facts(&t)["job_id"].as_str().unwrap().to_string();
    wait_for(&mut c, &job, "done");
    let (t, _) = c.call_ok("render_result", json!({"job_id": job}));
    let f = facts(&t);
    assert_eq!(f["sounds"]["mixed"], false, "{f}");
    assert_eq!(f["sounds"]["count"], 2, "{f}");
    assert!(ws.join("a.mp4").exists());
}

/// `sounds` is the command line's `--sounds` (#194): a map inside the
/// read roots whose files are inside them too, each a sound file; its
/// names are mixed for the movie's `/Cues`.
#[test]
fn a_render_job_takes_a_sound_map_inside_the_roots() {
    if !have_ffmpeg() {
        eprintln!("skipped: needs ffmpeg");
        return;
    }
    let ws = fresh_dir("sound_map");
    let other = fresh_dir("sound_map_other");
    let mut c = Client::start(&ws, &[]);
    let sample = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/sound/marimba.wav"
    );
    std::fs::create_dir_all(ws.join("samples")).unwrap();
    std::fs::copy(sample, ws.join("samples/marimba.wav")).unwrap();
    std::fs::copy(sample, other.join("marimba.wav")).unwrap();
    std::fs::write(
        ws.join("samples/map.json"),
        r#"{"marimba": {"file": "marimba.wav", "gain": 0.5}}"#,
    )
    .unwrap();
    let movie =
        "<< /Size [64 48] /Duration 1 /FPS 10 /Cues [ [0.2 /marimba] [0.5 /tick] ] >> animation
/scene { 0 0 64 48 rectfill } def";
    // A map's file outside the roots, a map that is not one, a file that
    // would make ffmpeg read others: refused before the job starts.
    let outside = json!({"marimba": other.join("marimba.wav")});
    std::fs::write(ws.join("out.json"), outside.to_string()).unwrap();
    let msg = c.call_err(
        "start_render",
        json!({"source": movie, "out_path": "a.mp4", "sounds": "out.json"}),
    );
    assert!(msg.contains("outside the read roots"), "{msg}");
    std::fs::write(ws.join("list.json"), r#"["marimba"]"#).unwrap();
    let msg = c.call_err(
        "start_render",
        json!({"source": movie, "out_path": "a.mp4", "sounds": "list.json"}),
    );
    assert!(msg.contains("a JSON object of names"), "{msg}");
    std::fs::write(ws.join("list.m3u8"), "#EXTM3U\n").unwrap();
    std::fs::write(ws.join("m3u.json"), r#"{"marimba": "list.m3u8"}"#).unwrap();
    let msg = c.call_err(
        "start_render",
        json!({"source": movie, "out_path": "a.mp4", "sounds": "m3u.json"}),
    );
    assert!(msg.contains("playlists"), "{msg}");
    let (t, _) = c.call_ok(
        "start_render",
        json!({"source": movie, "out_path": "a.mp4", "sounds": "samples/map.json"}),
    );
    let job = facts(&t)["job_id"].as_str().unwrap().to_string();
    wait_for(&mut c, &job, "done");
    let (t, _) = c.call_ok("render_result", json!({"job_id": job}));
    let f = facts(&t);
    assert_eq!(f["sounds"]["mixed"], true, "{f}");
    assert_eq!(f["sounds"]["cues"], 2, "{f}");
    assert_eq!(f["sounds"]["names"]["marimba"], 1, "{f}");
    assert!(ws.join("a.mp4").exists());
}

/// `texts` reaches a render job's movie too (#643).
#[test]
fn a_render_job_takes_texts() {
    if !have_ffmpeg() {
        eprintln!("skipped: needs ffmpeg");
        return;
    }
    let ws = fresh_dir("render_texts");
    let mut c = Client::start(&ws, &[]);
    let movie = "<< /Size [64 48] /Duration 0.5 /FPS 4 >> animation
/scene { /title (none) textsignal print (;) print } def";
    let (t, _) = c.call_ok(
        "start_render",
        json!({"source": movie, "out_path": "a.gif", "texts": {"title": "Now playing"}}),
    );
    let job = facts(&t)["job_id"].as_str().unwrap().to_string();
    wait_for(&mut c, &job, "done");
    let (t, _) = c.call_ok("render_result", json!({"job_id": job}));
    let printed = facts(&t)["printed"].as_str().unwrap_or("").to_string();
    assert!(printed.contains("Now playing;"), "{t}");
    assert!(ws.join("a.gif").exists());
}

#[test]
fn closing_stdin_stops_a_render_and_the_server() {
    if !have_ffmpeg() {
        eprintln!("skipped: needs ffmpeg");
        return;
    }
    let ws = fresh_dir("shutdown");
    let mut c = Client::start(&ws, &[]);
    let long = "<< /Size [320 240] /Duration 600 /FPS 30 >> animation
/scene { 0 1 200 { pop 1 0 0 setrgbcolor 0 0 320 240 rectfill } for } def";
    c.call_ok(
        "start_render",
        json!({"source": long, "out_path": "long.mp4"}),
    );
    std::thread::sleep(Duration::from_millis(500));
    let started = Instant::now();
    drop(c.stdin.take());
    let status = c.child.wait().unwrap();
    assert!(status.success());
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert!(!ws.join("long.mp4").exists());
}

/// The render job's time limit stops ffmpeg too, not psanim alone.
///
/// The limit counts from the job's start, and a loaded runner can take
/// longer than it to start ffmpeg and list it (#572). A limit that fires
/// before ffmpeg was seen proves nothing, so the test tries again on a fresh
/// server with a longer one; it passes only once ffmpeg was seen running
/// and then nothing the job started outlived the limit.
#[test]
fn a_render_job_over_its_time_limit_leaves_no_ffmpeg() {
    if !have_ffmpeg() {
        eprintln!("skipped: needs ffmpeg");
        return;
    }
    let long = "<< /Size [320 240] /Duration 6000 /FPS 30 >> animation
/scene { 0 1 200 { pop 1 0 0 setrgbcolor 0 0 320 240 rectfill } for } def";
    let mut missed = Vec::new();
    for limit in [15u64, 60, 240] {
        let ws = fresh_dir(&format!("jobtimeout-{limit}"));
        let mut c = Client::start(&ws, &["--job-timeout", &limit.to_string()]);
        let (t, _) = c.call_ok(
            "start_render",
            json!({"source": long, "out_path": "long.mp4"}),
        );
        let job = facts(&t)["job_id"].as_str().unwrap().to_string();
        let server = c.child.id();
        if let Err(e) = wait_for_ffmpeg(&mut c, &job, server) {
            // Only the time limit may end the job early; anything else is
            // a failure on any rung.
            assert!(e.contains("--job-timeout"), "{e}");
            eprintln!("the {limit}s limit came before ffmpeg was seen; trying a longer one: {e}");
            missed.push(e);
            continue;
        }
        let started = Instant::now();
        loop {
            let (t, _) = c.call_ok("render_status", json!({"job_id": job}));
            let f = facts(&t);
            if f["state"] != "running" {
                assert_eq!(f["state"], "failed", "{f}");
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(limit + 60), "{f}");
            std::thread::sleep(Duration::from_millis(200));
        }
        let msg = c.call_err("render_result", json!({"job_id": job}));
        assert!(msg.contains("--job-timeout"), "{msg}");
        wait_until_none(server);
        assert!(!ws.join("long.mp4").exists());
        return;
    }
    panic!("every time limit came before ffmpeg was seen: {missed:#?}");
}
