//! `psanim mcp`, driven as an MCP client would: the handshake, each tool,
//! render jobs, and the sandbox's refusals.

#[path = "../../psanim/tests/audio_fixture/mod.rs"]
mod audio_fixture;

use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

use audio_fixture as fx;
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
    /// `psanim mcp ARGS` in `cwd`, initialized; analyses are kept in
    /// `cwd`'s `cache`, never in the user's own cache folder.
    fn start(cwd: &Path, args: &[&str]) -> Client {
        Client::start_with(cwd, args, &[])
    }

    /// [`Client::start`] with more environment variables.
    fn start_with(cwd: &Path, args: &[&str], env: &[(&str, &OsStr)]) -> Client {
        let mut child = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg("mcp")
            .args(args)
            .current_dir(cwd)
            .env("PSANIM_CACHE_DIR", cwd.join("cache"))
            .envs(env.iter().copied())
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
    assert_eq!(f["warnings"], json!([]));
    let (_, r) = c.call_ok("frame", json!({"source": MOVIE, "frame": 9}));
    assert!(image_bytes(&r).starts_with(PNG));
    // What setup left on the stack comes with the picture (#447).
    let (t, r) = c.call_ok("frame", json!({"source": format!("{MOVIE}\n7 8")}));
    assert!(image_bytes(&r).starts_with(PNG));
    let w = facts(&t)["warnings"][0].to_string();
    assert!(w.contains("setup left 2 operands"), "{t}");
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

/// Every tool that loads a movie, with arguments that make its call small.
/// `start_render` answers with a job, so it is asked apart where a test
/// needs what the movie printed.
const STILLS: [(&str, &str); 3] = [
    ("check", r#"{"count": 2, "from": 0.4, "to": 0.7}"#),
    ("frame", r#"{"t": 0.5}"#),
    ("sheet", r#"{"at": [0.5], "thumb": 32}"#),
];

/// `extra` (a JSON object's text) with `more`'s keys over it.
fn with(extra: &str, more: Value) -> Value {
    let mut args: Value = serde_json::from_str(extra).unwrap();
    args.as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    args
}

/// Prints the soundtrack's level each frame, as `[0.123]`.
const LEVEL: &str = "<< /Size [64 48] /Duration 1 /FPS 10 >> animation
/scene { ([) print /audio.level signal 20 string cvs print (]) print } def";

/// The levels [`LEVEL`] printed in a tool's text.
fn levels(text: &str) -> Vec<f64> {
    facts(text)["printed"]
        .as_str()
        .unwrap_or("")
        .split(['[', ']'])
        .filter_map(|v| v.parse().ok())
        .collect()
}

/// A second of a tone at half of full scale, whose level reads 0.9.
fn write_tone(file: &Path) {
    let tone = fx::tone(fx::RATE, 1000.0, fx::AMPLITUDE, 1.0);
    std::fs::write(file, fx::wav(&tone, fx::RATE)).unwrap();
}

/// An analysis with every level but the empty ones made `to`: a file that
/// is still current by its header, and that shows when it was read.
fn relevel(csv: &Path, to: &str) {
    let text = std::fs::read_to_string(csv).unwrap();
    let edited: Vec<String> = text
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let mut cells: Vec<&str> = l.split(',').collect();
            if i > 1 && !cells[1].is_empty() {
                cells[1] = to;
            }
            cells.join(",")
        })
        .collect();
    std::fs::write(csv, edited.join("\n") + "\n").unwrap();
}

/// `audio` on `check`, `frame` and `sheet` is the command line's `--audio`
/// (#723): the movie reads the sound, moved by `audio_offset`, and the
/// analysis is kept in the cache, or read from beside the sound.
#[test]
fn stills_read_the_soundtrack() {
    let ws = fresh_dir("audio");
    write_tone(&ws.join("tone.wav"));
    for (tool, extra) in STILLS {
        // A cache of its own, so each tool makes the analysis itself.
        let cache = ws.join(format!("cache-{tool}"));
        let mut c = Client::start_with(&ws, &[], &[("PSANIM_CACHE_DIR", cache.as_os_str())]);
        let mut level = |more: Value| {
            let (t, _) = c.call_ok(tool, with(extra, more));
            let l = levels(&t);
            assert!(!l.is_empty(), "{tool}: {t}");
            l
        };
        let near = |l: &[f64], want: f64| l.iter().all(|v| (v - want).abs() < 0.03);

        let l = level(json!({"source": LEVEL}));
        assert!(near(&l, 0.0), "{tool}, no audio: {l:?}");
        let l = level(json!({"source": LEVEL, "audio": "tone.wav"}));
        assert!(near(&l, 0.9), "{tool}: {l:?}");
        // The sound starts after the frames looked at, then before them.
        let l = level(json!({"source": LEVEL, "audio": "tone.wav", "audio_offset": 0.9}));
        assert!(near(&l, 0.0), "{tool}, late: {l:?}");
        let l = level(json!({"source": LEVEL, "audio": "tone.wav", "audio_offset": -0.2}));
        assert!(near(&l, 0.9), "{tool}, early: {l:?}");

        // Kept in the cache, one file, and read from there.
        let kept: Vec<PathBuf> = std::fs::read_dir(cache.join("analysis"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(kept.len(), 1, "{tool}: {kept:?}");
        relevel(&kept[0], "0.25");
        let l = level(json!({"source": LEVEL, "audio": "tone.wav"}));
        assert!(near(&l, 0.25), "{tool}, cached: {l:?}");
        // `signals` that give `audio.*` win.
        std::fs::write(ws.join("own.csv"), "t,audio.level\n0,0.5\n1,0.5\n").unwrap();
        let l = level(json!({"source": LEVEL, "audio": "tone.wav", "signals": ["own.csv"]}));
        assert!(near(&l, 0.5), "{tool}, signals: {l:?}");
    }
    // The analysis `psanim analyze` writes beside the sound comes first.
    let made = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(["analyze", "tone.wav"])
        .current_dir(&ws)
        .output()
        .unwrap();
    assert!(made.status.success(), "{made:?}");
    relevel(&ws.join("tone.csv"), "0.75");
    let mut c = Client::start(&ws, &[]);
    for (tool, extra) in STILLS {
        let args = with(extra, json!({"source": LEVEL, "audio": "tone.wav"}));
        let (t, _) = c.call_ok(tool, args);
        let l = levels(&t);
        assert!(
            !l.is_empty() && l.iter().all(|v| (v - 0.75).abs() < 0.001),
            "{tool}: {l:?}"
        );
    }
    assert!(!ws.join("cache").exists(), "nothing to keep");
}

/// `sheet`'s `events` and `check`'s `sync` are the command line's (#196),
/// on the soundtrack `audio` gives.
#[test]
fn events_and_sync_read_the_soundtrack() {
    let ws = fresh_dir("events");
    let mut sound = vec![0.0; fx::RATE as usize / 2];
    sound.extend(fx::tone(fx::RATE, 1000.0, fx::AMPLITUDE, 0.5));
    std::fs::write(ws.join("late.wav"), fx::wav(&sound, fx::RATE)).unwrap();
    let cache = ws.join("cache");
    let mut c = Client::start_with(&ws, &[], &[("PSANIM_CACHE_DIR", cache.as_os_str())]);
    let film = "<< /Size [64 48] /Duration 1 /FPS 30 >> animation
/scene { now 0.599 gt { 1 } { 0 } ifelse setgray 0 0 64 48 rectfill } def";
    let on = |more: Value| with(r#"{"audio": "late.wav"}"#, more);
    let (t, r) = c.call_ok(
        "sheet",
        on(json!({"source": film, "events": "audio.onset"})),
    );
    assert!(image_bytes(&r).starts_with(PNG));
    assert_eq!(facts(&t)["frames"], json!([14, 15]), "{t}");
    let (t, _) = c.call_ok("check", on(json!({"source": film, "sync": "audio.onset"})));
    let report = facts(&t);
    assert_eq!(report["sync"]["typical_frames"], 3, "{t}");
    assert!(
        report["warnings"].to_string().contains("may be late"),
        "{t}"
    );
    let (t, _) = c.call_ok(
        "check",
        on(json!({"source": film, "sync": "audio.onset", "sync_frames": 4})),
    );
    assert!(
        !facts(&t)["warnings"].to_string().contains("may be late"),
        "{t}"
    );
    for (tool, args, says) in [
        (
            "sheet",
            json!({"source": film, "events": "nope"}),
            "audio.onset (1)",
        ),
        (
            "sheet",
            json!({"source": film, "events": ""}),
            "name of an event track",
        ),
        (
            "sheet",
            json!({"source": film, "events": "audio.onset", "count": 40}),
            "with events",
        ),
        (
            "sheet",
            json!({"source": film, "events": "audio.onset", "seam": 2}),
            "--events and --seam",
        ),
        (
            "check",
            json!({"source": film, "sync_frames": 2}),
            "needs sync",
        ),
    ] {
        let e = c.call_err(tool, on(args));
        assert!(e.contains(says), "{tool}: {e}");
    }
}

/// The files `audio` may name are the same for every tool: inside the
/// read roots, and a sound that holds all it plays.
#[test]
fn audio_is_confined_on_every_tool() {
    let base = fresh_dir("audio_roots");
    let (ws, other) = (base.join("ws"), base.join("other"));
    std::fs::create_dir_all(&ws).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    write_tone(&other.join("tone.wav"));
    write_tone(&ws.join("tone.wav"));
    let list = format!("#EXTM3U\n#EXTINF:1,\nfile://{}\n", other.display());
    std::fs::write(ws.join("list.m3u8"), &list).unwrap();
    // Named as a sound, still a playlist.
    std::fs::write(ws.join("list.wav"), &list).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(other.join("tone.wav"), ws.join("link.wav")).unwrap();
        write_tone(&ws.join("beside.wav"));
        std::fs::write(other.join("beside.csv"), "t,x\n0,1\n").unwrap();
        symlink(other.join("beside.csv"), ws.join("beside.csv")).unwrap();
    }
    let outside = other.join("tone.wav").to_string_lossy().into_owned();
    let mut refused = vec![
        (json!({"audio": "../other/tone.wav"}), "outside the read"),
        (json!({"audio": outside}), "outside the read roots"),
        (json!({"audio": "list.m3u8"}), "playlists"),
        (json!({"audio": "list.wav"}), "playlists"),
        (json!({"audio": "none.wav"}), "audio none.wav"),
        (json!({"audio": ""}), "audio is empty"),
        (json!({"audio": 3}), "audio must be a string"),
        (json!({"audio_offset": 1}), "audio_offset needs audio"),
        (
            json!({"audio": "tone.wav", "audio_offset": "1"}),
            "audio_offset must be a number",
        ),
    ];
    if cfg!(unix) {
        refused.push((json!({"audio": "link.wav"}), "outside the read roots"));
        refused.push((json!({"audio": "beside.wav"}), "beside.csv beside it"));
    }
    let mut c = Client::start(&ws, &[]);
    let render = ("start_render", r#"{"out_path": "a.mp4"}"#);
    for (tool, extra) in STILLS.into_iter().chain([render]) {
        for (audio, why) in &refused {
            let args = with(extra, with(&audio.to_string(), json!({"source": LEVEL})));
            let msg = c.call_err(tool, args);
            assert!(msg.contains(why), "{tool} {audio}: {msg}");
        }
    }
    // The stills have no level to set.
    let msg = c.call_err(
        "frame",
        json!({"source": LEVEL, "audio": "tone.wav", "audio_gain": -3}),
    );
    assert!(msg.contains("unknown argument 'audio_gain'"), "{msg}");
}

/// A sound that cannot be analysed is the call's error, never a silent
/// still: no ffmpeg for a file that needs it (a WAV does not), a file that
/// is broken, one with no sound in it.
#[test]
fn a_sound_that_cannot_be_analysed_is_an_error() {
    let ws = fresh_dir("audio_bad");
    write_tone(&ws.join("tone.wav"));
    std::fs::write(ws.join("tone.ogg"), b"OggS and nothing else").unwrap();
    std::fs::write(ws.join("cut.wav"), b"RIFF\0\0\0\0WAVEfmt ").unwrap();
    let nothing = ws.join("nothing");
    std::fs::create_dir_all(&nothing).unwrap();
    let mut c = Client::start_with(&ws, &[], &[("PATH", nothing.as_os_str())]);
    for (tool, extra) in STILLS {
        let call = |file: &str| with(extra, json!({"source": LEVEL, "audio": file}));
        let msg = c.call_err(tool, call("tone.ogg"));
        assert!(
            msg.contains("ffprobe (installed with ffmpeg) cannot run"),
            "{tool}: {msg}"
        );
        let msg = c.call_err(tool, call("cut.wav"));
        assert!(msg.contains("no data chunk"), "{tool}: {msg}");
        let (t, _) = c.call_ok(tool, call("tone.wav"));
        assert!(levels(&t).iter().all(|l| *l > 0.8), "{tool}: {t}");
    }
    drop(c);
    if !have_ffmpeg() {
        eprintln!("skipped the rest: needs ffmpeg");
        return;
    }
    let mut c = Client::start(&ws, &[]);
    for (tool, extra) in STILLS {
        let args = with(extra, json!({"source": LEVEL, "audio": "tone.ogg"}));
        let msg = c.call_err(tool, args);
        assert!(msg.contains("holds no audio"), "{tool}: {msg}");
    }
}

/// Setup may read the sound, so a movie's size can come from it: the size
/// checked against `--max-pixels` is the one drawn, for every tool that
/// checks one.
#[test]
fn a_size_read_from_the_sound_is_held_to_the_pixel_limit() {
    let ws = fresh_dir("audio_size");
    write_tone(&ws.join("tone.wav"));
    let movie = "<< /Size [ 64 /audio.level 0.5 signalat 0.5 gt { 6400 } { 48 } ifelse ]
/Duration 1 /FPS 10 >> animation /scene { 0 0 64 48 rectfill } def";
    let mut c = Client::start(&ws, &["--max-pixels", "20000"]);
    for (tool, extra) in [
        ("frame", r#"{"t": 0.5}"#),
        ("sheet", r#"{"count": 2, "thumb": 32}"#),
    ] {
        c.call_ok(tool, with(extra, json!({"source": movie})));
        let args = with(extra, json!({"source": movie, "audio": "tone.wav"}));
        let msg = c.call_err(tool, args);
        assert!(msg.contains("over this server's limit"), "{tool}: {msg}");
    }
    let (t, _) = c.call_ok(
        "start_render",
        json!({"source": movie, "audio": "tone.wav", "out_path": "a.mp4"}),
    );
    let job = facts(&t)["job_id"].as_str().unwrap().to_string();
    wait_for(&mut c, &job, "failed");
    let msg = c.call_err("render_result", json!({"job_id": job}));
    assert!(msg.contains("over this server's limit"), "{msg}");
}

/// `audio_gain` still finds the `audio` it needs, and the render still
/// muxes it: into an MP4, for this sound, a mono tone after a quarter
/// second of silence, is one ffmpeg 9.1 could encode for ever (#733).
#[test]
fn a_render_job_takes_a_soundtrack_and_its_level() {
    if !have_ffmpeg() {
        eprintln!("skipped: needs ffmpeg");
        return;
    }
    let ws = fresh_dir("audio_render");
    write_tone(&ws.join("tone.wav"));
    let mut c = Client::start(&ws, &[]);
    let msg = c.call_err(
        "start_render",
        json!({"source": LEVEL, "out_path": "a.mp4", "audio_gain": -3}),
    );
    assert!(msg.contains("audio_gain needs audio"), "{msg}");
    let (t, _) = c.call_ok(
        "start_render",
        json!({"source": LEVEL, "out_path": "a.mp4", "audio": "tone.wav",
               "audio_offset": 0.25, "audio_gain": -3}),
    );
    let job = facts(&t)["job_id"].as_str().unwrap().to_string();
    wait_for(&mut c, &job, "done");
    let (t, _) = c.call_ok("render_result", json!({"job_id": job}));
    assert_eq!(facts(&t)["audio"]["codec"], "aac", "{t}");
    // What the render says of the lengths comes along (#738).
    let note = facts(&t)["notes"][0].as_str().unwrap_or("").to_string();
    assert!(note.contains("cuts the song's last 0.25 s"), "{t}");
    let l = levels(&t);
    assert!(l[0] < 0.03 && (l[5] - 0.9).abs() < 0.03, "{l:?}");
}

/// A cancelled render leaves none of its temporary files, the mix that
/// `loudness` measures among them (#818).
#[test]
fn a_cancelled_render_leaves_no_temporary_files() {
    if !have_ffmpeg() {
        eprintln!("skipped: needs ffmpeg");
        return;
    }
    let ws = fresh_dir("cancel_leaves_nothing");
    let tmp = ws.join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let env = ["TMPDIR", "TMP", "TEMP"].map(|k| (k, tmp.as_os_str()));
    let mut c = Client::start_with(&ws, &[], &env);
    /// Every file under `d`.
    fn files(d: &Path) -> Vec<PathBuf> {
        let mut all = Vec::new();
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                all.extend(files(&p));
            } else {
                all.push(p);
            }
        }
        all
    }
    let until = |what: &str, done: &dyn Fn(&[PathBuf]) -> bool| {
        let started = Instant::now();
        loop {
            let now = files(&tmp);
            if done(&now) {
                return;
            }
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "{what}: {now:?}"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    // Long, so that the mix takes a while: its file is seen being made.
    let (t, _) = c.call_ok(
        "start_render",
        json!({"source": "<< /Size [16 16] /Duration 1200 /FPS 1 /Cues [[0 /tone]] >> animation /scene {} def",
               "out_path": "a.mp4", "loudness": -14}),
    );
    let job = facts(&t)["job_id"].as_str().unwrap().to_string();
    until("the mix was never written", &|now| {
        now.iter()
            .any(|f| f.to_string_lossy().contains("psanim-loudness"))
    });
    c.call_ok("cancel_render", json!({"job_id": job}));
    until("left behind", &|now| now.is_empty());
}

/// A cancel, and the time limit, while ffmpeg reads the sound stop ffmpeg
/// too. A stand-in ffmpeg that never ends says when it runs, and which
/// process it is.
#[cfg(unix)]
#[test]
fn stopping_a_still_stops_the_ffmpeg_that_reads_its_sound() {
    use std::os::unix::fs::PermissionsExt;
    let ws = fresh_dir("audio_stop");
    std::fs::write(ws.join("song.ogg"), b"OggS and nothing else").unwrap();
    let bin = ws.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let pid_file = ws.join("ffmpeg.pid");
    let script = |name: &str, body: String| {
        let f = bin.join(name);
        std::fs::write(&f, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    script("ffprobe", "echo 48000,1".to_string());
    script(
        "ffmpeg",
        format!(
            "echo $$ > '{0}.new' && /bin/mv '{0}.new' '{0}' && exec /bin/sleep 300",
            pid_file.display()
        ),
    );
    // The stand-ins alone: the server's PATH has no `kill` program (#734).
    let path = [("PATH", bin.as_os_str())];
    let alive = |pid: &str| {
        Command::new("/bin/kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    for (tool, extra) in STILLS {
        let args = with(extra, json!({"source": LEVEL, "audio": "song.ogg"}));
        // Cancelled once ffmpeg runs.
        let _ = std::fs::remove_file(&pid_file);
        let mut c = Client::start_with(&ws, &[], &path);
        c.next += 1;
        let id = c.next;
        c.send(&json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                       "params": {"name": tool, "arguments": args}}));
        wait("ffmpeg never ran", &|| pid_file.exists());
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        let pid = pid.trim();
        assert!(alive(pid), "{tool}: ffmpeg {pid} ended by itself");
        c.send(
            &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                       "params": {"requestId": id, "reason": "test"}}),
        );
        wait("ffmpeg outlived the cancel", &|| !alive(pid));
        // The cancelled call never answers; the next one does.
        c.call_ok("api", json!({"word": "now"}));
    }
    // Over the time limit: long enough for a loaded machine to start the
    // stand-in within it, and tried longer when it was not.
    for limit in ["3", "15", "60"] {
        let _ = std::fs::remove_file(&pid_file);
        let mut c = Client::start_with(&ws, &["--timeout", limit], &path);
        let msg = c.call_err("frame", json!({"source": LEVEL, "audio": "song.ogg"}));
        assert!(msg.contains(&format!("{limit}s limit")), "{msg}");
        assert!(msg.contains("psanim analyze FILE"), "{msg}");
        if let Ok(pid) = std::fs::read_to_string(&pid_file) {
            wait("ffmpeg outlived the limit", &|| !alive(pid.trim()));
            return;
        }
    }
    panic!("every time limit came before ffmpeg ran");
}

/// The same on Windows, where the Job Object is what reaches ffmpeg: a
/// cancel while it reads the sound leaves no ffmpeg (#734). The stand-in
/// is a program built here, since only an `.exe` is found on `PATH`.
#[cfg(windows)]
#[test]
fn stopping_a_still_stops_the_ffmpeg_that_reads_its_sound_on_windows() {
    let ws = fresh_dir("audio_stop_windows");
    std::fs::write(ws.join("song.ogg"), b"OggS and nothing else").unwrap();
    let bin = ws.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let pid_file = ws.join("ffmpeg.pid");
    let source = ws.join("standin.rs");
    std::fs::write(
        &source,
        format!(
            "fn main() {{
                let me = std::env::current_exe().unwrap();
                if me.file_stem().unwrap() == \"ffprobe\" {{
                    println!(\"48000,1\");
                    return;
                }}
                let new = {new:?};
                std::fs::write(new, std::process::id().to_string()).unwrap();
                std::fs::rename(new, {pid:?}).unwrap();
                std::thread::sleep(std::time::Duration::from_secs(300));
            }}",
            new = pid_file.with_extension("new"),
            pid = pid_file
        ),
    )
    .unwrap();
    let ffmpeg = bin.join("ffmpeg.exe");
    let built = Command::new("rustc")
        .arg("-o")
        .arg(&ffmpeg)
        .arg(&source)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    std::fs::copy(&ffmpeg, bin.join("ffprobe.exe")).unwrap();
    let running = |pid: &str| {
        let out = Command::new("powershell.exe")
            .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "if (Get-Process -Id {pid} -ErrorAction SilentlyContinue) {{ 'yes' }} else {{ 'no' }}"
            ))
            .output()
            .unwrap();
        match String::from_utf8_lossy(&out.stdout).trim() {
            "yes" => true,
            "no" => false,
            other => panic!("PowerShell said '{other}'"),
        }
    };
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let started = Instant::now();
        while !done() {
            assert!(started.elapsed() < Duration::from_secs(60), "{what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let mut c = Client::start_with(&ws, &[], &[("PATH", bin.as_os_str())]);
    c.next += 1;
    let id = c.next;
    c.send(&json!({"jsonrpc": "2.0", "id": id, "method": "tools/call",
                   "params": {"name": "frame",
                              "arguments": {"source": LEVEL, "audio": "song.ogg"}}}));
    wait("ffmpeg never ran", &|| pid_file.exists());
    let pid = std::fs::read_to_string(&pid_file).unwrap();
    assert!(running(&pid), "ffmpeg {pid} ended by itself");
    c.send(
        &json!({"jsonrpc": "2.0", "method": "notifications/cancelled",
                   "params": {"requestId": id, "reason": "test"}}),
    );
    wait("ffmpeg outlived the cancel", &|| !running(&pid));
    c.call_ok("api", json!({"word": "now"}));
}
