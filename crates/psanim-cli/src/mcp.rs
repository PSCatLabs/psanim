//! `psanim mcp`: the psanim commands as MCP tools, over stdin and stdout.
//!
//! An MCP server (newline-delimited JSON-RPC 2.0 on stdio) for agents:
//! `check`, `sheet`, `frame` and `api`, and render jobs (`start_render`,
//! `render_status`, `render_result`, `cancel_render`) for films too long
//! for one tool call. The plugin in `plugin/` starts it through its
//! launcher; `claude mcp add psanim -- psanim mcp` registers it by hand.
//!
//! **A subcommand, not a second binary.** The server runs each tool as a
//! child process of its own executable (`psanim check --json ...`), so the
//! server and the commands it runs are always the same version, the
//! release archives need nothing new, and the plugin's launcher has one
//! binary to find or download. PSCat's `pscat-mcp` is shaped the same way
//! (it shells out to `pscat`) and, like it, this is written on
//! `serde_json` alone: no MCP crate.
//!
//! **Why children.** A movie runs arbitrary PostScript. In a child it
//! cannot write to the JSON-RPC channel, a hang or a crash costs one call,
//! and a timeout or a cancel is a kill. Every child gets `--untrusted`
//! (bounded steps, time per frame and memory) and the server's read roots
//! as `--read-root`.
//!
//! **The sandbox**, fixed by whoever started the server; no tool argument
//! changes it:
//! - Programs read files only inside the read roots: the output root and
//!   each `--allow-read DIR`. A `path`, `audio` or `signals` argument
//!   (files the command line opens itself) is resolved, symlinks
//!   included, and refused outside them.
//! - Files are written only where a call names an `out_path`: inside the
//!   output root, with the tool's extension, never into a dot-directory,
//!   and by rename from a temporary file beside it, so a symlink at the
//!   destination is replaced, not followed. The one file written
//!   unasked is the analysis of an `audio` file, kept in the user's cache
//!   folder as the command line keeps it (`analyze.rs`, "The cache"):
//!   numbers made from the sound, under its hash, so the next still does
//!   not analyse it again.
//! - Each call has a wall-clock limit (`--timeout`), each render job its
//!   own (`--job-timeout`); frames and sheets are bounded in pixels
//!   (`--max-pixels`, found by loading the movie with `info` first), and
//!   sources, captured output and inline images in bytes.
//!
//! **Concurrency.** The main thread reads stdin and answers what never
//! blocks (`initialize`, `ping`, `tools/list`, the job tools,
//! `notifications/cancelled`). Each other tool call runs on a thread of
//! its own, registered under its request id, so a cancel finds its child.
//! Replies are written whole under one lock. When stdin closes, jobs are
//! cancelled and every thread is joined before the server exits.

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::group;

/// Protocol revisions this server speaks, newest first: the ones real
/// clients were seen to ask for (Claude Code 2.1.337 asks for 2025-11-25,
/// Codex 0.170 for 2025-06-18). A client asking for another well-formed
/// revision is offered the newest, as the specification's negotiation says.
const SUPPORTED_VERSIONS: [&str; 2] = ["2025-11-25", "2025-06-18"];

/// Tool calls running at once (render jobs are counted apart). A call past
/// this is refused as busy, not queued.
const MAX_CALLS: usize = 4;

/// Render jobs held at once: running, and finished ones whose result has
/// not expired. A new job evicts the oldest finished one past this.
const MAX_HELD_JOBS: usize = 16;

/// Cap on one child stream (stdout or stderr).
const MAX_CHILD_OUTPUT: usize = 8 << 20;

/// The longest side of a frame, whatever `--max-pixels` allows.
const MAX_SIDE: u64 = 8000;

/// Bounds on a contact sheet's shape.
const MAX_SHEET_FRAMES: u64 = 48;
const MAX_SHEET_COLS: u64 = 12;
const MAX_THUMB: u64 = 1024;

/// The output formats `start_render` writes, by extension (`.mov` is
/// H.264, as for `psanim render`; `.mkv` only with `format` ffv1).
const RENDER_EXTS: [&str; 7] = ["mp4", "webm", "gif", "apng", "webp", "mov", "mkv"];

/// The formats `start_render`'s `format` names, each with the extension
/// its out_path must have (#24).
const RENDER_FORMATS: [(&str, &str); 4] = [
    ("webm-alpha", "webm"),
    ("prores", "mov"),
    ("prores4444", "mov"),
    ("ffv1", "mkv"),
];

const USAGE: &str = "usage: psanim mcp [options]

An MCP server on stdin/stdout, started by an MCP client (Claude Code,
Codex, ...), not by hand. Register it with:  claude mcp add psanim -- psanim mcp

  --out-root DIR         the only directory out_path may write into, and a
                         directory programs may read (default: the working
                         directory; out_path is off when that is /)
  --allow-read DIR       also let programs (and path, audio, signals) read
                         files inside DIR (repeatable)
  --timeout SECS         wall-clock limit per tool call (default 60)
  --job-timeout SECS     wall-clock limit per render job (default 3600)
  --max-jobs N           render jobs running at once (default 2)
  --job-ttl SECS         how long a finished job's result is kept (default 3600)
  --max-pixels N         largest frame in pixels, and largest total of a
                         contact sheet's frames (default 40000000; 8000 a side)
  --max-input-bytes N    largest program source accepted (default 1048576)
  --max-image-bytes N    largest PNG returned inline (default 3750000)
  --max-steps N          interpreter steps for setup and for each frame
                         (default: the --untrusted budget)
  --max-memory MIB       heap growth allowed per program, and for the
                         analysis of its audio (default 1024)
  --threads N            render threads per call or job (default: up to 4)
  -h, --help             this text
  -V, --version          print the version

Each numeric option also reads PSANIM_MCP_ plus its name in capitals with
underscores (PSANIM_MCP_TIMEOUT, PSANIM_MCP_MAX_PIXELS, ...); the option wins,
and a bad value stops the server. --out-root and --allow-read have no variable.";

/// The limits and roots, fixed for the server's lifetime.
#[derive(Clone)]
struct Config {
    /// This executable: the `psanim` every tool runs.
    exe: PathBuf,
    /// Canonical output root, or why `out_path` is off.
    out_root: Result<PathBuf, String>,
    /// Canonical directories programs may read.
    read_roots: Vec<PathBuf>,
    timeout: Duration,
    job_timeout: Duration,
    max_jobs: usize,
    job_ttl: Duration,
    max_pixels: u64,
    max_input: usize,
    max_image: usize,
    max_steps: Option<u64>,
    max_memory_mib: u64,
    threads: usize,
}

/// A numeric option: its flag, environment variable, default and bounds.
struct NumOpt {
    flag: &'static str,
    default: u64,
    lo: u64,
    hi: u64,
}

const NUM_OPTS: &[NumOpt] = &[
    NumOpt {
        flag: "timeout",
        default: 60,
        lo: 1,
        hi: 86_400,
    },
    NumOpt {
        flag: "job-timeout",
        default: 3600,
        lo: 1,
        hi: 86_400,
    },
    NumOpt {
        flag: "max-jobs",
        default: 2,
        lo: 1,
        hi: 16,
    },
    NumOpt {
        flag: "job-ttl",
        default: 3600,
        lo: 1,
        hi: 604_800,
    },
    NumOpt {
        flag: "max-pixels",
        default: 40_000_000,
        lo: 1,
        hi: 64_000_000,
    },
    NumOpt {
        flag: "max-input-bytes",
        default: 1 << 20,
        lo: 1,
        hi: 16 << 20,
    },
    NumOpt {
        flag: "max-image-bytes",
        default: 3_750_000,
        lo: 0,
        hi: 32 << 20,
    },
    NumOpt {
        flag: "max-steps",
        default: 0,
        lo: 0,
        hi: u64::MAX,
    },
    NumOpt {
        flag: "max-memory",
        default: 1024,
        lo: 16,
        hi: 65_536,
    },
    NumOpt {
        flag: "threads",
        default: 0,
        lo: 0,
        hi: 64,
    },
];

fn env_name(flag: &str) -> String {
    format!("PSANIM_MCP_{}", flag.to_uppercase().replace('-', "_"))
}

fn parse_num(o: &NumOpt, from: &str, v: &str) -> Result<u64, String> {
    let n: u64 = v
        .trim()
        .parse()
        .map_err(|_| format!("{from}: '{v}' is not a whole number"))?;
    if n < o.lo || n > o.hi {
        return Err(format!("{from}: {n} is outside {}..={}", o.lo, o.hi));
    }
    Ok(n)
}

/// `std::fs::canonicalize`, without Windows' verbatim prefix on a drive
/// path (`\\?\C:\x` is `C:\x`): psanim started in a verbatim directory
/// could not read a file there by a relative name (#2). Every root and path
/// the server compares comes from here, so a root and a path inside it are
/// spelled alike whatever their length; Rust's file calls add the prefix
/// back where a long path needs it. UNC paths keep theirs.
fn canonicalize(p: impl AsRef<Path>) -> std::io::Result<PathBuf> {
    let c = std::fs::canonicalize(p)?;
    #[cfg(windows)]
    if let Some(rest) = c.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        let b = rest.as_bytes();
        if b.len() >= 3 && b[0].is_ascii_alphabetic() && &b[1..3] == b":\\" {
            return Ok(PathBuf::from(rest));
        }
    }
    Ok(c)
}

/// A canonical directory, or why it cannot be one.
fn canonical_dir(raw: &str, what: &str) -> Result<PathBuf, String> {
    let p = canonicalize(raw).map_err(|e| format!("{what} {raw}: {e}"))?;
    if !p.is_dir() {
        return Err(format!("{what} {raw}: not a directory"));
    }
    Ok(p)
}

/// The server's options as given: the numbers, `--out-root` and each
/// `--allow-read`, the directories not looked at yet.
type Flags = (HashMap<&'static str, u64>, Option<String>, Vec<String>);

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut nums = HashMap::new();
    for o in NUM_OPTS {
        let var = env_name(o.flag);
        let v = match std::env::var(&var) {
            Ok(v) => parse_num(o, &var, &v)?,
            Err(_) => o.default,
        };
        nums.insert(o.flag, v);
    }
    let mut out_root_arg = None;
    let mut allow = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let Some(flag) = a.strip_prefix("--") else {
            return Err(format!("unexpected argument '{a}'"));
        };
        let (flag, inline) = match flag.split_once('=') {
            Some((f, v)) => (f, Some(v.to_string())),
            None => (flag, None),
        };
        let mut value = || {
            inline
                .clone()
                .or_else(|| it.next().cloned())
                .ok_or(format!("--{flag} needs a value"))
        };
        match flag {
            "out-root" => out_root_arg = Some(value()?),
            "allow-read" => allow.push(value()?),
            f => match NUM_OPTS.iter().find(|o| o.flag == f) {
                Some(o) => {
                    let v = value()?;
                    nums.insert(o.flag, parse_num(o, &format!("--{f}"), &v)?);
                }
                None => return Err(format!("unknown option --{f} (see psanim mcp --help)")),
            },
        }
    }
    Ok((nums, out_root_arg, allow))
}

fn parse_config(args: &[String]) -> Result<Config, String> {
    let (nums, out_root_arg, allow) = parse_flags(args)?;
    let out_root = match out_root_arg {
        Some(raw) => Ok(canonical_dir(&raw, "--out-root")?),
        None => match std::env::current_dir().and_then(canonicalize) {
            Ok(d) if d.parent().is_none() => Err(
                "out_path is off: the server was started in / and given no --out-root".to_string(),
            ),
            Ok(d) => Ok(d),
            Err(e) => Err(format!("out_path is off: no working directory ({e})")),
        },
    };
    let mut read_roots: Vec<PathBuf> = out_root.iter().cloned().collect();
    for raw in &allow {
        let d = canonical_dir(raw, "--allow-read")?;
        if d.parent().is_none() {
            return Err("--allow-read /: the whole filesystem is not a read root".to_string());
        }
        if !read_roots.contains(&d) {
            read_roots.push(d);
        }
    }
    let exe = std::env::current_exe().map_err(|e| format!("cannot find this executable: {e}"))?;
    let secs = |k: &str| Duration::from_secs(nums[k]);
    let threads = match nums["threads"] {
        0 => std::thread::available_parallelism().map_or(2, |n| n.get().min(4)),
        n => n as usize,
    };
    Ok(Config {
        exe,
        out_root,
        read_roots,
        timeout: secs("timeout"),
        job_timeout: secs("job-timeout"),
        max_jobs: nums["max-jobs"] as usize,
        job_ttl: secs("job-ttl"),
        max_pixels: nums["max-pixels"],
        max_input: nums["max-input-bytes"] as usize,
        max_image: nums["max-image-bytes"] as usize,
        max_steps: Some(nums["max-steps"]).filter(|&n| n > 0),
        max_memory_mib: nums["max-memory"],
        threads,
    })
}

/// Write to stdout outside the protocol (`--help`, `--version`).
fn print(text: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{text}");
}

/// What `--help` or `--version` among `args` prints, in place of serving.
fn told(args: &[String]) -> Option<String> {
    let has = |short, long| args.iter().any(|a| a == short || a == long);
    if has("-h", "--help") {
        Some(USAGE.to_string())
    } else if has("-V", "--version") {
        Some(format!("psanim-mcp {}", env!("CARGO_PKG_VERSION")))
    } else {
        None
    }
}

/// Whether the server takes `args`, for the test of the docs' commands.
#[cfg(test)]
pub fn takes(args: &[String]) -> Result<(), String> {
    match told(args) {
        Some(_) => Ok(()),
        None => parse_flags(args).map(|_| ()),
    }
}

/// `psanim mcp [options]`.
pub fn run(args: &[String]) -> ExitCode {
    if let Some(text) = told(args) {
        print(&text);
        return ExitCode::SUCCESS;
    }
    let cfg = match parse_config(args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("psanim mcp: {e}");
            return ExitCode::from(2);
        }
    };
    if let Err(why) = &cfg.out_root {
        eprintln!("psanim mcp: {why}");
    }
    let server = Arc::new(Server {
        cfg,
        out: Mutex::new(()),
        calls: Mutex::new(HashMap::new()),
        running: AtomicUsize::new(0),
        threads: Mutex::new(Vec::new()),
        jobs: Mutex::new(HashMap::new()),
        next_job: AtomicU64::new(1),
    });
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    // Room for the largest source, JSON-escaped, and the envelope.
    let max_line = server.cfg.max_input * 6 + (64 << 10);
    loop {
        match read_line_bounded(&mut reader, max_line) {
            Ok(Line::Eof) => break,
            Ok(Line::TooLong) => server.send(&error(
                Value::Null,
                -32600,
                &format!("message longer than {max_line} bytes"),
            )),
            Ok(Line::Text(line)) => {
                if line.iter().all(u8::is_ascii_whitespace) {
                    continue;
                }
                if let Some(reply) = handle_message(&server, &line) {
                    server.send(&reply);
                }
            }
            Err(e) => {
                eprintln!("psanim mcp: reading stdin: {e}");
                break;
            }
        }
    }
    server.shutdown();
    ExitCode::SUCCESS
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Server {
    cfg: Config,
    /// Held while one reply is written, so lines never interleave.
    out: Mutex<()>,
    /// Running tool calls by request id (as JSON text), with their cancel flags.
    calls: Mutex<HashMap<String, Arc<AtomicBool>>>,
    running: AtomicUsize,
    threads: Mutex<Vec<JoinHandle<()>>>,
    jobs: Mutex<HashMap<String, Job>>,
    next_job: AtomicU64,
}

impl Server {
    fn send(&self, msg: &Value) {
        let mut line = msg.to_string();
        line.push('\n');
        let _guard = lock(&self.out);
        let mut out = std::io::stdout().lock();
        if out
            .write_all(line.as_bytes())
            .and_then(|()| out.flush())
            .is_err()
        {
            // The client has gone; stdin will close too.
        }
    }

    fn spawn(&self, f: impl FnOnce() + Send + 'static) {
        let handle = std::thread::spawn(f);
        let mut threads = lock(&self.threads);
        threads.retain(|h| !h.is_finished());
        threads.push(handle);
    }

    /// Cancel every job, let the calls already asked for finish, and join
    /// every thread, so no child outlives a clean shutdown.
    fn shutdown(&self) {
        for job in lock(&self.jobs).values() {
            job.cancel.store(true, Ordering::SeqCst);
        }
        let threads: Vec<_> = lock(&self.threads).drain(..).collect();
        for t in threads {
            let _ = t.join();
        }
    }
}

enum Line {
    Text(Vec<u8>),
    TooLong,
    Eof,
}

/// One line of at most `max` bytes. A longer one is read to its end and
/// dropped, so the next message is still found.
fn read_line_bounded(r: &mut impl BufRead, max: usize) -> std::io::Result<Line> {
    let mut buf = Vec::new();
    let mut too_long = false;
    loop {
        let chunk = r.fill_buf()?;
        if chunk.is_empty() {
            return Ok(if too_long {
                Line::TooLong
            } else if buf.is_empty() {
                Line::Eof
            } else {
                Line::Text(buf)
            });
        }
        let (part, done) = match chunk.iter().position(|&b| b == b'\n') {
            Some(i) => (&chunk[..i], Some(i + 1)),
            None => (chunk, None),
        };
        if !too_long {
            if buf.len() + part.len() > max {
                too_long = true;
                buf = Vec::new();
            } else {
                buf.extend_from_slice(part);
            }
        }
        let used = done.unwrap_or(chunk.len());
        r.consume(used);
        if done.is_some() {
            return Ok(if too_long {
                Line::TooLong
            } else {
                Line::Text(buf)
            });
        }
    }
}

fn ok(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// A request id must be a string or a number.
fn valid_id(obj: &Map<String, Value>) -> Option<Value> {
    obj.get("id")
        .filter(|v| v.is_string() || v.is_number())
        .cloned()
}

fn handle_message(server: &Arc<Server>, line: &[u8]) -> Option<Value> {
    let msg: Value = match serde_json::from_slice(line) {
        Ok(v) => v,
        Err(e) => return Some(error(Value::Null, -32700, &format!("parse error: {e}"))),
    };
    let Some(obj) = msg.as_object() else {
        return Some(error(
            Value::Null,
            -32600,
            "a message is one JSON object (no batches)",
        ));
    };
    let method = obj.get("method").and_then(Value::as_str);
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    let Some(id) = valid_id(obj) else {
        // A notification (or a response, which this server never asks for).
        if method == Some("notifications/cancelled")
            && let Some(rid) = params.get("requestId")
            && let Some(flag) = lock(&server.calls).get(&rid.to_string())
        {
            flag.store(true, Ordering::SeqCst);
        }
        return None;
    };
    let Some(method) = method else {
        return Some(error(id, -32600, "no method"));
    };
    match method {
        "initialize" => Some(match initialize_result(&server.cfg, &params) {
            Ok(r) => ok(id, r),
            Err(m) => error(id, -32602, &m),
        }),
        "ping" => Some(ok(id, json!({}))),
        "tools/list" => Some(ok(id, json!({"tools": tool_list(&server.cfg)}))),
        "tools/call" => tools_call(server, id, &params),
        _ => Some(error(id, -32601, &format!("method not found: {method}"))),
    }
}

fn is_revision(v: &str) -> bool {
    let b = v.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

fn initialize_result(cfg: &Config, params: &Value) -> Result<Value, String> {
    let asked = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .filter(|v| is_revision(v))
        .ok_or_else(|| {
            format!(
                "initialize needs a protocolVersion; this server speaks {}",
                SUPPORTED_VERSIONS.join(", ")
            )
        })?;
    let version = SUPPORTED_VERSIONS
        .iter()
        .find(|v| **v == asked)
        .unwrap_or(&SUPPORTED_VERSIONS[0]);
    // For the host's log: which client, and the revision it asked for.
    let client = &params["clientInfo"];
    eprintln!(
        "psanim mcp: {} {} asked for revision {asked}; speaking {version}",
        client["name"].as_str().unwrap_or("a client"),
        client["version"].as_str().unwrap_or("")
    );
    Ok(json!({
        "protocolVersion": version,
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "psanim", "title": "psanim", "version": env!("CARGO_PKG_VERSION")},
        "instructions": instructions(cfg),
    }))
}

fn roots_note(cfg: &Config) -> String {
    let roots: Vec<String> = cfg
        .read_roots
        .iter()
        .map(|p| p.display().to_string())
        .collect();
    let reads = if roots.is_empty() {
        "Programs read no files but the built-in libraries.".to_string()
    } else {
        format!(
            "Programs (and `path`, `audio`, `signals`) read files only inside: {}. \
             Relative names resolve against {}.",
            roots.join(", "),
            roots[0]
        )
    };
    let writes = match &cfg.out_root {
        Ok(root) => format!(
            "out_path writes only inside {} (relative paths start there), never into a \
             dot-directory, and only with the tool's extension.",
            root.display()
        ),
        Err(why) => format!("{why}."),
    };
    format!("{reads} {writes}")
}

fn instructions(cfg: &Config) -> String {
    format!(
        "psanim makes animations from PostScript programs (a movie is a .ps file that \
         declares `animation` and draws each frame). The loop: write the movie, run `check` \
         (errors, blank or static frames, pops; fix what it reports), look at a `sheet` \
         (a contact sheet of frames: judge motion and layout from it), look closer with \
         `frame` at a time t, then `start_render` to an .mp4, .webm, .gif, .apng or .webp and poll \
         `render_status` / `render_result`. A film with a soundtrack: pass `audio` to every one of \
         them, so the stills are the film's. `api` lists the vocabulary or explains one word. \
         Pass the program as `source` (its text) or `path` (a file). Each call is limited to \
         {}s; a render job to {}s. The image you get back is seen by you, not necessarily the \
         user: to show them, pass out_path and name the file in the `wrote <path>` line. {}",
        cfg.timeout.as_secs(),
        cfg.job_timeout.as_secs(),
        roots_note(cfg)
    )
}

// --- tools ----------------------------------------------------------------

/// A tool's failure: text for the agent, `isError: true`.
struct ToolError(String);

impl From<String> for ToolError {
    fn from(s: String) -> ToolError {
        ToolError(s)
    }
}

impl From<&str> for ToolError {
    fn from(s: &str) -> ToolError {
        ToolError(s.to_string())
    }
}

fn text(t: &str) -> Value {
    json!({"type": "text", "text": t})
}

fn tool_ok(content: Vec<Value>) -> Value {
    json!({"content": content})
}

fn tool_err(e: ToolError) -> Value {
    json!({"content": [text(&e.0)], "isError": true})
}

/// Tools that never block, answered on the main thread.
const QUICK: [&str; 4] = [
    "start_render",
    "render_status",
    "render_result",
    "cancel_render",
];

fn tools_call(server: &Arc<Server>, id: Value, params: &Value) -> Option<Value> {
    let Some(name) = params.get("name").and_then(Value::as_str) else {
        return Some(error(id, -32602, "tools/call needs a tool name"));
    };
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    if !args.is_object() {
        return Some(error(id, -32602, "arguments must be an object"));
    }
    let known = ["check", "sheet", "frame", "api"];
    if QUICK.contains(&name) {
        let r = match name {
            "start_render" => start_render(server, &args),
            "render_status" => render_status(server, &args),
            "render_result" => render_result(server, &args),
            _ => cancel_render(server, &args),
        };
        return Some(ok(id, r.unwrap_or_else(tool_err)));
    }
    if !known.contains(&name) {
        return Some(error(id, -32602, &format!("unknown tool: {name}")));
    }
    if server.running.fetch_add(1, Ordering::SeqCst) >= MAX_CALLS {
        server.running.fetch_sub(1, Ordering::SeqCst);
        return Some(ok(
            id,
            tool_err(ToolError(format!(
                "busy: {MAX_CALLS} calls are already running; try again when one finishes"
            ))),
        ));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    let key = id.to_string();
    lock(&server.calls).insert(key.clone(), cancel.clone());
    let server2 = server.clone();
    let name = name.to_string();
    server.spawn(move || {
        let cfg = &server2.cfg;
        let r = match name.as_str() {
            "check" => check(cfg, &args, &cancel),
            "sheet" => sheet(cfg, &args, &cancel),
            "frame" => frame(cfg, &args, &cancel),
            _ => api(cfg, &args, &cancel),
        };
        lock(&server2.calls).remove(&key);
        server2.running.fetch_sub(1, Ordering::SeqCst);
        // A cancelled request gets no reply (the client has stopped waiting).
        if !cancel.load(Ordering::SeqCst) {
            server2.send(&ok(id, r.unwrap_or_else(tool_err)));
        }
    });
    None
}

fn program_schema() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert(
        "source".into(),
        json!({"type": "string", "description": "The movie's PostScript text. Give this or path. Relative file names in it resolve against the first read root."}),
    );
    m.insert(
        "path".into(),
        json!({"type": "string", "description": "A movie file inside the read roots (relative paths start at the first). Give this or source. As on the command line, the components it loads by a relative name are found beside it; its other relative file names start at the first read root."}),
    );
    m.insert(
        "params".into(),
        json!({"type": "object", "description": "Values for the movie's `param` lookups, by name: a number, or text in the command line's --param syntax.", "additionalProperties": {"type": ["string", "number", "boolean"]}}),
    );
    m.insert(
        "seed".into(),
        json!({"type": "integer", "description": "Override the declared seed."}),
    );
    m.insert(
        "signals".into(),
        json!({"type": "array", "items": {"type": "string"}, "maxItems": 8, "description": "CSV files of signals and events (`signal`, `sinceevent`), inside the read roots."}),
    );
    m.insert(
        "texts".into(),
        json!({"type": "object", "maxProperties": MAX_TEXTS, "description": "Text signals for `textsignal`, by name: the command line's --text NAME=VALUE, set for the whole movie over a signals CSV's text column of the same name. A name is 1 to 128 bytes with no `=` or NUL; a text at most 512 bytes of UTF-8 with no NUL, of which the engine keeps 256; all of them together at most about 12 KB.", "additionalProperties": {"type": "string"}}),
    );
    m.insert(
        "audio".into(),
        json!({"type": "string", "description": "The film's soundtrack, inside the read roots. The movie reads its analysis as the `audio.*` signals, unless `signals` gives them; start_render also muxes it into an .mp4, a .webm, ProRes or FFV1."}),
    );
    m.insert(
        "audio_offset".into(),
        json!({"type": "number", "description": "Movie time at which the soundtrack's first sample plays."}),
    );
    m
}

fn schema(extra: Value, required: &[&str], with_program: bool) -> Value {
    let mut props = if with_program {
        program_schema()
    } else {
        Map::new()
    };
    if let Value::Object(e) = extra {
        props.extend(e);
    }
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

fn annotations(title: &str, read_only: bool) -> Value {
    json!({"title": title, "readOnlyHint": read_only, "destructiveHint": false,
           "idempotentHint": true, "openWorldHint": false})
}

fn tool_list(cfg: &Config) -> Value {
    let out_path = |ext: &str| {
        json!({"type": "string", "description": format!(
            "Also save the result here: inside the output root, ending in {ext}. Optional.")})
    };
    let roots = roots_note(cfg);
    let job_id =
        json!({"job_id": {"type": "string", "description": "The id start_render returned."}});
    json!([
        {
            "name": "check",
            "title": "Check a movie",
            "description": format!("Load a psanim movie and render a sample of its frames small. Returns the report as JSON: the movie's facts (size, duration, frames, mode), errors with a PostScript backtrace, blank frames (around each storyboard beat start and reel clip start too), a movie that never moves, abrupt jumps (pops), a loop's seam, text cut off at an edge, too small to read or with no glyph, two texts that show through each other, the heaviest frame's cost, what the program printed, and the sounds a simulation's ticks made (`sound`, counted by name). Run it first on every new or edited movie. {roots}"),
            "inputSchema": schema(json!({
                "count": {"type": "integer", "minimum": 1, "maximum": 64, "description": "Frames to sample (default 16)."},
                "from": {"type": "number", "minimum": 0, "description": "Start of the time range, seconds."},
                "to": {"type": "number", "minimum": 0, "description": "End of the time range, seconds."},
                "sweep": {"type": "integer", "minimum": 1, "maximum": 64, "description": "Scan exactly N runs of frames for pops, and look around every storyboard beat start and reel clip start, with no time limit: the same findings on any machine."},
                "sync": {"type": "string", "maxLength": MAX_TRACK, "description": "Compare the picture with the sound: how many frames early or late the picture's nearest peak of change is at each event of this track (at most 64 of them), with a warning when it is off as a rule. An event track of `audio` or `signals` (audio.beat, audio.onset, or a CSV's own), `cues` for the movie's /Cues, or one cue's name."},
                "sync_frames": {"type": "integer", "minimum": 0, "maximum": 1000, "description": "How many frames off is still in time, for sync (default 1/15 s, at least 1)."}
            }), &[], true),
            "annotations": annotations("Check a movie", true)
        },
        {
            "name": "sheet",
            "title": "Contact sheet",
            "description": format!("Render several frames of a movie onto one labelled contact sheet and return it as a PNG you can look at, with the facts as JSON. The way to judge motion and layout from stills: look at it after every check. With `audio` (or signals that hold a sound's) a strip under each row shows the sound's loudness, a tick at each frame shown, and marks at the beats, onsets and /Cues. {roots}"),
            "inputSchema": schema(json!({
                "count": {"type": "integer", "minimum": 1, "maximum": MAX_SHEET_FRAMES, "description": "Frames spread evenly over the range (default 12)."},
                "at": {"type": "array", "items": {"type": "number", "minimum": 0}, "maxItems": MAX_SHEET_FRAMES, "description": "Exact times in seconds, instead of count."},
                "from": {"type": "number", "minimum": 0, "description": "Start of the range, seconds."},
                "to": {"type": "number", "minimum": 0, "description": "End of the range, seconds."},
                "seam": {"type": "integer", "minimum": 1, "maximum": 24, "description": "The last N frames then the first N: a loop's join."},
                "events": {"type": "string", "maxLength": MAX_TRACK, "description": format!("Show the frame at each event of this track and the one before it, instead of at or seam: audio.beat, audio.onset, a signals CSV's own track, `cues` for the movie's /Cues, or one cue's name. count is then how many events (default 8, at most {}), the first ones from `from` on.", MAX_SHEET_FRAMES / 2)},
                "cols": {"type": "integer", "minimum": 1, "maximum": MAX_SHEET_COLS, "description": "Columns (default 4)."},
                "thumb": {"type": "integer", "minimum": 32, "maximum": MAX_THUMB, "description": "Width of each frame in pixels (default 320)."},
                "out_path": out_path(".png")
            }), &[], true),
            "annotations": annotations("Contact sheet", false)
        },
        {
            "name": "frame",
            "title": "One frame",
            "description": format!("Render one frame of a movie at time t (or frame index) and return it as a PNG, with its facts (coverage, bounding box, luma, what was printed) as JSON. {roots}"),
            "inputSchema": schema(json!({
                "t": {"type": "number", "minimum": 0, "description": "Time in seconds (default 0)."},
                "frame": {"type": "integer", "minimum": 0, "description": "Frame index, instead of t."},
                "width": {"type": "integer", "minimum": 16, "maximum": MAX_SIDE, "description": "Output width in pixels (default: the declared size)."},
                "scale": {"type": "number", "exclusiveMinimum": 0, "maximum": 16, "description": "Pixels per canvas unit, instead of width."},
                "out_path": out_path(".png")
            }), &[], true),
            "annotations": annotations("One frame", false)
        },
        {
            "name": "api",
            "title": "Vocabulary",
            "description": "The psanim vocabulary. With no word: every word of the core by topic, and the libraries (`/pkmotion use` and so on). With a word: its stack effect and what it does, as JSON; a library's name lists its words. With libs: the libraries.",
            "inputSchema": schema(json!({
                "word": {"type": "string", "maxLength": 64, "description": "A word (tween, during, pose...) or a library (pkmotion...)."},
                "libs": {"type": "boolean", "description": "List the libraries."}
            }), &[], false),
            "annotations": annotations("Vocabulary", true)
        },
        {
            "name": "start_render",
            "title": "Start a render",
            "description": format!("Start rendering a movie to a video file (.mp4, .webm, .gif, .apng or .webp, by out_path's extension, or the `format` named) in the background, and return a job_id at once. The sounds a simulation's step makes (`sound`) and the declaration's `/Cues` are mixed into the sound of an .mp4, a .webm, ProRes or FFV1, from the `sounds` map or the built-in voices. Poll render_status, then render_result; cancel_render stops it. Needs ffmpeg on the server's PATH. A job may run {}s. {roots}", cfg.job_timeout.as_secs()),
            "inputSchema": schema(json!({
                "out_path": {"type": "string", "description": "Where to write: inside the output root, ending in .mp4, .webm, .gif, .apng, .webp, .mov (H.264, or ProRes with `format`) or .mkv (with `format` ffv1)."},
                "format": {"type": "string", "enum": RENDER_FORMATS.map(|(f, _)| f), "description": "A format out_path's extension does not name: webm-alpha (.webm, VP9 with alpha), prores (.mov, ProRes 422 HQ), prores4444 (.mov, with alpha), ffv1 (.mkv, lossless with alpha)."},
                "gif_colors": {"type": "integer", "minimum": 2, "maximum": 256, "description": "A GIF's palette size (default 256)."},
                "gif_dither": {"type": "string", "description": "A GIF's dither: sierra2_4a (default), none, bayer, bayer:0 to bayer:5, floyd_steinberg, sierra2, sierra3, burkes, heckbert."},
                "from": {"type": "number", "minimum": 0, "description": "Start of the range, seconds."},
                "to": {"type": "number", "minimum": 0, "description": "End of the range, seconds."},
                "width": {"type": "integer", "minimum": 16, "maximum": MAX_SIDE, "description": "Output width in pixels (default: the declared size)."},
                "scale": {"type": "number", "exclusiveMinimum": 0, "maximum": 16, "description": "Pixels per canvas unit, instead of width."},
                "fps": {"type": "number", "minimum": 1, "maximum": 120, "description": "Override the frame rate."},
                "crf": {"type": "integer", "minimum": 0, "maximum": 51, "description": "Video quality, lower is better."},
                "audio_gain": {"type": "number", "description": "The soundtrack's level in dB, -60 to 60, before the movie's sounds are mixed over it (the command line's --audio-gain)."},
                "loudness": {"type": "number", "description": "Bring the film's whole sound to this integrated loudness in LUFS, -70 to -5 (-14 is usual for streaming), with ffmpeg's loudnorm (the command line's --loudness). The result's `loudness` says what the film measures."},
                "no_sounds": {"type": "boolean", "description": "Leave out the sounds the movie makes (`sound` and `/Cues`): they are counted, never made or mixed (the command line's --no-sounds)."},
                "sounds": {"type": "string", "description": "A sound map inside the read roots (the command line's --sounds): a JSON object of sound names, each a file's path or {\"file\": path, \"gain\": 0 to 1}, paths relative to the map's folder, each file inside the read roots too. Its names are looked up before the built-in voices, for `sound` and `/Cues`."}
            }), &["out_path"], true),
            "annotations": {"title": "Start a render", "readOnlyHint": false, "destructiveHint": false, "idempotentHint": false, "openWorldHint": false}
        },
        {
            "name": "render_status",
            "title": "Render status",
            "description": "The state of a render job (running, done, failed, cancelled) and how long it has run.",
            "inputSchema": schema(job_id.clone(), &["job_id"], false),
            "annotations": annotations("Render status", true)
        },
        {
            "name": "render_result",
            "title": "Render result",
            "description": "A finished render job's result: the file written and the render's facts as JSON, or its error.",
            "inputSchema": schema(job_id.clone(), &["job_id"], false),
            "annotations": annotations("Render result", true)
        },
        {
            "name": "cancel_render",
            "title": "Cancel a render",
            "description": "Stop a render job. Nothing is written to its out_path.",
            "inputSchema": schema(job_id, &["job_id"], false),
            "annotations": {"title": "Cancel a render", "readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false}
        }
    ])
}

// --- arguments --------------------------------------------------------------

fn opt_num(args: &Value, key: &str, lo: f64, hi: f64) -> Result<Option<f64>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_f64() {
            Some(n) if n.is_finite() && n >= lo && n <= hi => Ok(Some(n)),
            _ => Err(format!("{key} must be a number from {lo} to {hi}").into()),
        },
    }
}

fn opt_int(args: &Value, key: &str, lo: i64, hi: i64) -> Result<Option<i64>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_i64() {
            Some(n) if n >= lo && n <= hi => Ok(Some(n)),
            _ => Err(format!("{key} must be a whole number from {lo} to {hi}").into()),
        },
    }
}

fn opt_str<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, ToolError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("{key} must be a string").into()),
    }
}

fn reject_unknown(args: &Value, schema_props: &[&str]) -> Result<(), ToolError> {
    if let Some(obj) = args.as_object() {
        for k in obj.keys() {
            if !schema_props.contains(&k.as_str()) {
                return Err(format!("unknown argument '{k}'").into());
            }
        }
    }
    Ok(())
}

const PROGRAM_KEYS: [&str; 8] = [
    "source",
    "path",
    "params",
    "seed",
    "signals",
    "texts",
    "audio",
    "audio_offset",
];

/// At most this many `texts`, each at most this many bytes: the engine
/// keeps 256 bytes of a text, and the rest only lengthens the child's
/// command line (about 32 K characters on Windows).
const MAX_TEXTS: usize = 32;
const MAX_TEXT_LEN: usize = 512;
/// All the texts together, as the child's command line holds them (a `"`
/// or `\` counted twice).
const MAX_TEXTS_WRITTEN: usize = 12 * 1024;

/// The longest name of an event track (`sync`, `events`), in bytes.
const MAX_TRACK: usize = 128;

/// An argument that names an event track.
fn opt_track<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, ToolError> {
    match opt_str(args, key)? {
        Some(n) if n.is_empty() || n.len() > MAX_TRACK || n.contains('\0') => {
            Err(format!("{key} must be the name of an event track, 1 to {MAX_TRACK} bytes").into())
        }
        n => Ok(n),
    }
}

/// A number as the command line reads it.
fn num_arg(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// Whether `real`, a canonical path, is inside one of the read roots.
fn in_read_roots(cfg: &Config, real: &Path) -> bool {
    cfg.read_roots.iter().any(|r| real.starts_with(r))
}

/// `p` inside one of the read roots, resolved: symlinks followed, `..`
/// folded. Relative paths start at the first root.
fn confine_read(cfg: &Config, raw: &str, what: &str) -> Result<PathBuf, ToolError> {
    if raw.is_empty() || raw.contains('\0') {
        return Err(format!("{what} is empty or not a file name").into());
    }
    let p = Path::new(raw);
    let full = if p.is_absolute() {
        p.to_path_buf()
    } else {
        match cfg.read_roots.first() {
            Some(r) => r.join(p),
            None => return Err(format!("{what} {raw}: this server has no read roots").into()),
        }
    };
    let real = canonicalize(&full).map_err(|e| ToolError(format!("{what} {raw}: {e}")))?;
    if !in_read_roots(cfg, &real) {
        return Err(format!(
            "{what} {raw} is outside the read roots ({}); the server's --allow-read adds one",
            cfg.read_roots
                .iter()
                .map(|r| r.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        )
        .into());
    }
    if !real.is_file() {
        return Err(format!("{what} {raw} is not a file").into());
    }
    Ok(real)
}

/// The program and the flags every movie command shares.
struct Prog {
    /// The program argument: a file, or `-` with `stdin` holding the text.
    arg: String,
    stdin: Option<Vec<u8>>,
    /// `--json --untrusted ...`, read roots, limits, params, seed, signals,
    /// texts, audio: on every command that loads the movie, `info` too, so
    /// the size checked against `--max-pixels` is the size drawn.
    flags: Vec<String>,
}

fn program(cfg: &Config, args: &Value) -> Result<Prog, ToolError> {
    let source = opt_str(args, "source")?;
    let path = opt_str(args, "path")?;
    let (arg, stdin) = match (source, path) {
        (Some(_), Some(_)) => return Err("give source or path, not both".into()),
        (None, None) => return Err("give the movie as source (its text) or path (a file)".into()),
        (Some(s), None) => {
            if s.len() > cfg.max_input {
                return Err(format!(
                    "source is {} bytes; this server takes at most {} (save it to a file and pass path)",
                    s.len(),
                    cfg.max_input
                )
                .into());
            }
            ("-".to_string(), Some(s.as_bytes().to_vec()))
        }
        (None, Some(p)) => (
            confine_read(cfg, p, "path")?.to_string_lossy().into_owned(),
            None,
        ),
    };
    let mut flags: Vec<String> = vec!["--json".into(), "--quiet".into(), "--untrusted".into()];
    for r in &cfg.read_roots {
        flags.push("--read-root".into());
        flags.push(r.to_string_lossy().into_owned());
    }
    flags.push("--max-memory-mb".into());
    flags.push(cfg.max_memory_mib.to_string());
    if let Some(s) = cfg.max_steps {
        flags.push("--max-steps".into());
        flags.push(s.to_string());
    }
    if let Some(p) = args.get("params").filter(|v| !v.is_null()) {
        let obj = p.as_object().ok_or("params must be an object")?;
        for (k, v) in obj {
            if k.is_empty() || k.contains('=') || k.len() > 128 {
                return Err(format!("params: '{k}' is not a parameter name").into());
            }
            let v = match v {
                Value::String(s) => s.clone(),
                Value::Number(n) => n.to_string(),
                Value::Bool(b) => b.to_string(),
                _ => return Err(format!("params.{k} must be text, a number or a boolean").into()),
            };
            flags.push("--param".into());
            flags.push(format!("{k}={v}"));
        }
    }
    if let Some(s) = opt_int(args, "seed", i64::MIN, i64::MAX)? {
        flags.push("--seed".into());
        flags.push(s.to_string());
    }
    if let Some(list) = args.get("signals").filter(|v| !v.is_null()) {
        let list = list
            .as_array()
            .ok_or("signals must be a list of file names")?;
        if list.len() > 8 {
            return Err("signals: at most 8 files".into());
        }
        for f in list {
            let f = f.as_str().ok_or("signals must be a list of file names")?;
            flags.push("--signals".into());
            flags.push(
                confine_read(cfg, f, "signals")?
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }
    if let Some(t) = args.get("texts").filter(|v| !v.is_null()) {
        let obj = t
            .as_object()
            .ok_or("texts must be an object of name to text")?;
        if obj.len() > MAX_TEXTS {
            return Err(format!("texts: at most {MAX_TEXTS}").into());
        }
        for (k, v) in obj {
            // The command line splits NAME=VALUE at the first `=`.
            if k.is_empty() || k.contains('=') || k.contains('\0') || k.len() > 128 {
                return Err(format!("texts: '{k}' is not a text signal name").into());
            }
            let v = v
                .as_str()
                .ok_or_else(|| ToolError(format!("texts.{k} must be a string")))?;
            if v.contains('\0') || v.len() > MAX_TEXT_LEN {
                return Err(
                    format!("texts.{k} must have no NUL and at most {MAX_TEXT_LEN} bytes").into(),
                );
            }
            flags.push("--text".into());
            flags.push(format!("{k}={v}"));
        }
        // Windows quotes each argument and escapes `"` and `\`, and caps a
        // command line near 32 K: bound the texts as they would be written.
        let written: usize = flags
            .iter()
            .skip_while(|f| *f != "--text")
            .map(|f| f.len() + 3 + f.matches(['"', '\\']).count())
            .sum();
        if written > MAX_TEXTS_WRITTEN {
            return Err(format!(
                "texts: {written} bytes on the command line, at most {MAX_TEXTS_WRITTEN}"
            )
            .into());
        }
    }
    let audio = opt_str(args, "audio")?;
    if let Some(a) = audio {
        let file = confine_read(cfg, a, "audio")?;
        self_contained_audio(&file, a)?;
        // The command reads the analysis kept beside the sound itself.
        let beside = crate::analyze::sidecar(&file);
        if canonicalize(&beside).is_ok_and(|real| !in_read_roots(cfg, &real)) {
            return Err(format!(
                "audio {a}: {} beside it leads outside the read roots (through a symlink)",
                beside.file_name().unwrap_or_default().to_string_lossy()
            )
            .into());
        }
        flags.extend(["--audio".to_string(), file.to_string_lossy().into_owned()]);
    }
    if let Some(o) = opt_num(args, "audio_offset", -1e6, 1e6)? {
        if audio.is_none() {
            return Err("audio_offset needs audio".into());
        }
        flags.extend(["--audio-offset".to_string(), num_arg(o)]);
    }
    Ok(Prog { arg, stdin, flags })
}

/// `--width W` or `--scale F` from the arguments.
fn size_flags(args: &Value) -> Result<Vec<String>, ToolError> {
    let width = opt_int(args, "width", 16, MAX_SIDE as i64)?;
    let scale = opt_num(args, "scale", 1e-6, 16.0)?;
    Ok(match (width, scale) {
        (Some(_), Some(_)) => return Err("give width or scale, not both".into()),
        (Some(w), None) => vec!["--width".into(), w.to_string()],
        (None, Some(s)) => vec!["--scale".into(), num_arg(s)],
        (None, None) => vec![],
    })
}

// --- children ---------------------------------------------------------------

struct ChildOut {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

/// Read a stream to its end, keeping at most `MAX_CHILD_OUTPUT` bytes.
fn capture(mut r: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0u8; 16 << 10];
        loop {
            match r.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = MAX_CHILD_OUTPUT.saturating_sub(kept.len());
                    kept.extend_from_slice(&buf[..n.min(room)]);
                }
            }
        }
        kept
    })
}

/// Run `psanim <args>` in `cwd`, feeding `stdin`, until it exits, the
/// deadline passes or `cancel` is raised (both kill it). Its temporary
/// files are in `scratch`, so those of one killed go with that (#818).
fn run_child(
    cfg: &Config,
    args: &[String],
    stdin: Option<&[u8]>,
    cwd: &Path,
    scratch: &Path,
    cancel: &AtomicBool,
    limit: Duration,
) -> Result<ChildOut, ToolError> {
    let mut cmd = Command::new(&cfg.exe);
    // A group of its own, so a kill reaches what it started too (ffprobe
    // and ffmpeg for a render), not psanim alone.
    group::prepare(&mut cmd);
    let mut child = cmd
        .args(args)
        .current_dir(cwd)
        .env("TMPDIR", scratch)
        .env("TMP", scratch)
        .env("TEMP", scratch)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ToolError(format!("cannot run {}: {e}", cfg.exe.display())))?;
    let group = group::attach(&mut child).map_err(ToolError)?;
    let feeder = match (stdin, child.stdin.take()) {
        (Some(bytes), Some(mut pipe)) => {
            let bytes = bytes.to_vec();
            Some(std::thread::spawn(move || {
                let _ = pipe.write_all(&bytes);
            }))
        }
        _ => None,
    };
    let out = capture(child.stdout.take().expect("piped stdout"));
    let err = capture(child.stderr.take().expect("piped stderr"));
    let started = Instant::now();
    let stopped = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(e) => break Err(ToolError(format!("waiting for psanim: {e}"))),
        }
        if cancel.load(Ordering::SeqCst) {
            group.kill(&mut child);
            break Err("cancelled".into());
        }
        if started.elapsed() > limit {
            group.kill(&mut child);
            break Err(ToolError(format!(
                "stopped after the server's {}s limit (--timeout, --job-timeout); render less (fewer frames, a smaller size, a shorter range) or ask whoever started the server for more{}",
                limit.as_secs(),
                if args.iter().any(|a| a == "--audio") {
                    "; the first analysis of an audio file counts too, unless `psanim analyze FILE` has written one beside it"
                } else {
                    ""
                }
            )));
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    if let Some(f) = feeder {
        let _ = f.join();
    }
    let stdout = out.join().unwrap_or_default();
    let stderr = err.join().unwrap_or_default();
    let status = stopped?;
    Ok(ChildOut {
        code: status.code(),
        stdout,
        stderr,
    })
}

/// The JSON a `--json` command printed, if it succeeded; its error report
/// as the tool's error otherwise.
fn json_result(out: ChildOut) -> Result<Value, ToolError> {
    let text = String::from_utf8_lossy(&out.stdout);
    let last = text
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    let parsed: Option<Value> = serde_json::from_str(last).ok();
    match (out.code, parsed) {
        (Some(0), Some(v)) if v["ok"] != json!(false) => Ok(v),
        (_, Some(v)) => Err(ToolError(
            serde_json::to_string_pretty(&v).unwrap_or_else(|_| v.to_string()),
        )),
        (code, None) => {
            let stderr = String::from_utf8_lossy(&out.stderr);
            Err(ToolError(format!(
                "psanim failed ({}): {}",
                code.map_or("killed by a signal".to_string(), |c| format!("exit {c}")),
                stderr.trim()
            )))
        }
    }
}

/// The directory a child runs in: the first read root (relative names in a
/// program resolve there), else the scratch directory.
fn child_cwd<'a>(cfg: &'a Config, scratch: &'a Path) -> &'a Path {
    cfg.read_roots.first().map_or(scratch, PathBuf::as_path)
}

fn run_json(
    cfg: &Config,
    command: &str,
    prog: &Prog,
    more: &[String],
    scratch: &Path,
    cancel: &AtomicBool,
    limit: Duration,
) -> Result<Value, ToolError> {
    let mut args = vec![command.to_string(), prog.arg.clone()];
    args.extend(prog.flags.iter().cloned());
    args.extend(more.iter().cloned());
    json_result(run_child(
        cfg,
        &args,
        prog.stdin.as_deref(),
        child_cwd(cfg, scratch),
        scratch,
        cancel,
        limit,
    )?)
}

/// The movie's pixel size at the size flags given, by loading it (`info`).
fn pixel_size(
    cfg: &Config,
    prog: &Prog,
    size: &[String],
    scratch: &Path,
    cancel: &AtomicBool,
    limit: Duration,
) -> Result<(u64, u64, Value), ToolError> {
    let info = run_json(cfg, "info", prog, size, scratch, cancel, limit)?;
    let m = info["movie"].clone();
    let w = m["pixel_width"].as_u64().unwrap_or(0);
    let h = m["pixel_height"].as_u64().unwrap_or(0);
    Ok((w, h, m))
}

fn too_many_pixels(cfg: &Config, what: &str, w: u64, h: u64, n: u64) -> Option<ToolError> {
    let total = w.saturating_mul(h).saturating_mul(n);
    if w > MAX_SIDE || h > MAX_SIDE || total > cfg.max_pixels {
        Some(ToolError(format!(
            "{what} would be {w}x{h} pixels{}, over this server's limit ({} pixels, {MAX_SIDE} a side; --max-pixels); ask for a smaller width or scale",
            if n > 1 {
                format!(" x {n} frames")
            } else {
                String::new()
            },
            cfg.max_pixels
        )))
    } else {
        None
    }
}

/// A temporary directory, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Scratch, ToolError> {
        static N: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "psanim-mcp-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir)
            .map_err(|e| ToolError(format!("cannot make a scratch directory: {e}")))?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // What a killed child had open may be held a moment longer (Windows).
        for _ in 0..20 {
            match std::fs::remove_dir_all(&self.0) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    std::thread::sleep(Duration::from_millis(50));
                }
                _ => break,
            }
        }
    }
}

// --- out_path -----------------------------------------------------------------

/// Where `out_path` may write: checked before any work is done.
struct Dest {
    path: PathBuf,
    dir: PathBuf,
    ext: String,
}

fn confine_write(cfg: &Config, raw: &str, exts: &[&str]) -> Result<Dest, ToolError> {
    let root = cfg
        .out_root
        .as_ref()
        .map_err(|why| ToolError(why.clone()))?;
    if raw.is_empty() || raw.contains('\0') {
        return Err("out_path is empty or not a file name".into());
    }
    let p = Path::new(raw);
    let rel = if p.is_absolute() {
        // An absolute path is accepted when it is spelled inside the root;
        // canonicalising the parent below catches a symlink out.
        p.strip_prefix(root)
            .map(Path::to_path_buf)
            .or_else(|_| {
                canonicalize(p.parent().unwrap_or(p))
                    .ok()
                    .and_then(|d| {
                        d.strip_prefix(root)
                            .ok()
                            .map(|r| r.join(p.file_name().unwrap_or_default()))
                    })
                    .ok_or(())
            })
            .map_err(|()| {
                ToolError(format!(
                    "out_path {raw} is outside the output root {}",
                    root.display()
                ))
            })?
    } else {
        p.to_path_buf()
    };
    let mut parts = Vec::new();
    for c in rel.components() {
        match c {
            Component::Normal(s) => {
                let s = s.to_string_lossy();
                if s.starts_with('.') {
                    return Err(
                        format!("out_path {raw}: no dot-files or dot-directories ({s})").into(),
                    );
                }
                parts.push(s.into_owned());
            }
            Component::CurDir => {}
            _ => {
                return Err(format!(
                    "out_path {raw} leaves the output root {} (no ..)",
                    root.display()
                )
                .into());
            }
        }
    }
    let Some(name) = parts.pop() else {
        return Err("out_path names no file".into());
    };
    let ext = Path::new(&name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if !exts.contains(&ext.as_str()) {
        return Err(format!(
            "out_path {raw} must end in {}",
            exts.iter()
                .map(|e| format!(".{e}"))
                .collect::<Vec<_>>()
                .join(", ")
        )
        .into());
    }
    let mut dir = root.clone();
    for part in &parts {
        dir.push(part);
    }
    // The deepest directory that exists already must be inside the root
    // (a symlink there could lead out) before anything is created under it.
    let mut existing = dir.as_path();
    while !existing.exists() {
        existing = existing.parent().unwrap_or(root);
    }
    let real_existing =
        canonicalize(existing).map_err(|e| ToolError(format!("out_path {raw}: {e}")))?;
    if !real_existing.starts_with(root) {
        return Err(format!(
            "out_path {raw} leads outside the output root {} (through a symlink)",
            root.display()
        )
        .into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| ToolError(format!("out_path {raw}: {e}")))?;
    let real = canonicalize(&dir).map_err(|e| ToolError(format!("out_path {raw}: {e}")))?;
    if !real.starts_with(root) {
        return Err(format!(
            "out_path {raw} leads outside the output root {} (through a symlink)",
            root.display()
        )
        .into());
    }
    let path = real.join(&name);
    if path.is_dir() {
        return Err(format!("out_path {raw} is a directory").into());
    }
    Ok(Dest {
        path,
        dir: real,
        ext,
    })
}

impl Dest {
    /// Write `from` (a file or bytes) to a temporary file beside the
    /// destination, then rename it into place.
    fn write(&self, bytes: Option<&[u8]>, from: Option<&Path>) -> Result<(), ToolError> {
        static N: AtomicU64 = AtomicU64::new(0);
        let tmp = self.dir.join(format!(
            ".psanim-mcp-{}-{}.{}.tmp",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst),
            self.ext
        ));
        let result = (|| -> std::io::Result<()> {
            let mut f = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp)?;
            if let Some(b) = bytes {
                f.write_all(b)?;
            }
            if let Some(src) = from {
                std::io::copy(&mut std::fs::File::open(src)?, &mut f)?;
            }
            f.sync_all()?;
            drop(f);
            crate::atomic::replace(&tmp, &self.path)
        })();
        if let Err(e) = result {
            let _ = std::fs::remove_file(&tmp);
            return Err(format!("cannot write {}: {e}", self.path.display()).into());
        }
        Ok(())
    }
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        s.push(T[(n >> 18) as usize & 63] as char);
        s.push(T[(n >> 12) as usize & 63] as char);
        s.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        s.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    s
}

/// The PNG a command wrote, as the reply: the image (when it fits), the
/// facts, and the file saved at `out_path`.
fn image_reply(
    cfg: &Config,
    png_file: &Path,
    mut facts: Value,
    dest: Option<&Dest>,
) -> Result<Value, ToolError> {
    let png = std::fs::read(png_file).map_err(|e| ToolError(format!("reading the PNG: {e}")))?;
    let mut content = Vec::new();
    if let Some(obj) = facts.as_object_mut() {
        obj.remove("output");
        obj.remove("ok");
    }
    let mut lines = Vec::new();
    if let Some(d) = dest {
        d.write(Some(&png), None)?;
        lines.push(format!("wrote {}", d.path.display()));
    }
    if png.len() <= cfg.max_image {
        content.push(json!({"type": "image", "data": base64(&png), "mimeType": "image/png"}));
    } else {
        lines.push(format!(
            "The PNG is {} bytes, over this server's {} for an inline image (--max-image-bytes); {}",
            png.len(),
            cfg.max_image,
            if dest.is_some() { "open the file instead" } else { "ask for a smaller size, or pass out_path" }
        ));
    }
    lines.push(facts.to_string());
    content.push(text(&lines.join("\n")));
    Ok(tool_ok(content))
}

// --- the tools ----------------------------------------------------------------

fn check(cfg: &Config, args: &Value, cancel: &AtomicBool) -> Result<Value, ToolError> {
    reject_unknown(
        args,
        &[
            &PROGRAM_KEYS[..],
            &["count", "from", "to", "sweep", "sync", "sync_frames"],
        ]
        .concat(),
    )?;
    let prog = program(cfg, args)?;
    let mut more = Vec::new();
    if let Some(n) = opt_int(args, "count", 1, 64)? {
        more.extend(["--count".to_string(), n.to_string()]);
    }
    if let Some(n) = opt_int(args, "sweep", 1, 64)? {
        more.extend(["--sweep".to_string(), n.to_string()]);
    }
    if let Some(name) = opt_track(args, "sync")? {
        more.extend(["--sync".to_string(), name.to_string()]);
    }
    if let Some(n) = opt_int(args, "sync_frames", 0, 1000)? {
        if !more.iter().any(|a| a == "--sync") {
            return Err("sync_frames needs sync".into());
        }
        more.extend(["--sync-frames".to_string(), n.to_string()]);
    }
    for k in ["from", "to"] {
        if let Some(t) = opt_num(args, k, 0.0, 1e7)? {
            more.extend([format!("--{k}"), num_arg(t)]);
        }
    }
    let scratch = Scratch::new()?;
    let mut report = run_json(cfg, "check", &prog, &more, &scratch.0, cancel, cfg.timeout)?;
    if let Some(obj) = report.as_object_mut()
        && obj.get("file").and_then(Value::as_str) == Some("-")
    {
        obj.insert("file".into(), json!("(source)"));
    }
    Ok(tool_ok(vec![text(&report.to_string())]))
}

fn sheet(cfg: &Config, args: &Value, cancel: &AtomicBool) -> Result<Value, ToolError> {
    reject_unknown(
        args,
        &[
            &PROGRAM_KEYS[..],
            &[
                "count", "at", "from", "to", "seam", "events", "cols", "thumb", "out_path",
            ],
        ]
        .concat(),
    )?;
    let prog = program(cfg, args)?;
    let dest = opt_str(args, "out_path")?
        .map(|p| confine_write(cfg, p, &["png"]))
        .transpose()?;
    let thumb = opt_int(args, "thumb", 32, MAX_THUMB as i64)?.unwrap_or(320) as u64;
    let mut more = vec!["--thumb".to_string(), thumb.to_string()];
    let count = opt_int(args, "count", 1, MAX_SHEET_FRAMES as i64)?;
    let mut frames = count.unwrap_or(12) as u64;
    if let Some(n) = count {
        more.extend(["--count".to_string(), n.to_string()]);
    }
    if let Some(at) = args.get("at").filter(|v| !v.is_null()) {
        let at = at.as_array().ok_or("at must be a list of times")?;
        if at.is_empty() || at.len() as u64 > MAX_SHEET_FRAMES {
            return Err(format!("at: 1 to {MAX_SHEET_FRAMES} times").into());
        }
        let mut list = Vec::new();
        for t in at {
            match t.as_f64() {
                Some(t) if t.is_finite() && t >= 0.0 => list.push(num_arg(t)),
                _ => return Err("at must be a list of times in seconds".into()),
            }
        }
        frames = list.len() as u64;
        more.extend(["--at".to_string(), list.join(",")]);
    }
    if let Some(n) = opt_int(args, "seam", 1, 24)? {
        frames = 2 * n as u64;
        more.extend(["--seam".to_string(), n.to_string()]);
    }
    if let Some(name) = opt_track(args, "events")? {
        // Two frames an event.
        frames = 2 * count.unwrap_or(8) as u64;
        if frames > MAX_SHEET_FRAMES {
            return Err(format!("count: 1 to {} with events", MAX_SHEET_FRAMES / 2).into());
        }
        more.extend(["--events".to_string(), name.to_string()]);
    }
    if let Some(n) = opt_int(args, "cols", 1, MAX_SHEET_COLS as i64)? {
        more.extend(["--cols".to_string(), n.to_string()]);
    }
    for k in ["from", "to"] {
        if let Some(t) = opt_num(args, k, 0.0, 1e7)? {
            more.extend([format!("--{k}"), num_arg(t)]);
        }
    }
    let scratch = Scratch::new()?;
    let started = Instant::now();
    let size = vec!["--width".to_string(), thumb.to_string()];
    let (w, h, _) = pixel_size(cfg, &prog, &size, &scratch.0, cancel, cfg.timeout)?;
    if let Some(e) = too_many_pixels(cfg, "the sheet's frames", w, h, frames) {
        return Err(e);
    }
    let png = scratch.0.join("sheet.png");
    more.extend([
        "-o".to_string(),
        png.to_string_lossy().into_owned(),
        "-j".to_string(),
        cfg.threads.to_string(),
    ]);
    let left = cfg.timeout.saturating_sub(started.elapsed());
    let facts = run_json(cfg, "sheet", &prog, &more, &scratch.0, cancel, left)?;
    image_reply(cfg, &png, facts, dest.as_ref())
}

fn frame(cfg: &Config, args: &Value, cancel: &AtomicBool) -> Result<Value, ToolError> {
    reject_unknown(
        args,
        &[
            &PROGRAM_KEYS[..],
            &["t", "frame", "width", "scale", "out_path"],
        ]
        .concat(),
    )?;
    let prog = program(cfg, args)?;
    let dest = opt_str(args, "out_path")?
        .map(|p| confine_write(cfg, p, &["png"]))
        .transpose()?;
    let size = size_flags(args)?;
    let mut more = size.clone();
    match (
        opt_num(args, "t", 0.0, 1e7)?,
        opt_int(args, "frame", 0, i64::MAX)?,
    ) {
        (Some(_), Some(_)) => return Err("give t or frame, not both".into()),
        (Some(t), None) => more.extend(["--at".to_string(), num_arg(t)]),
        (None, Some(k)) => more.extend(["--frame".to_string(), k.to_string()]),
        (None, None) => more.extend(["--at".to_string(), "0".to_string()]),
    }
    let scratch = Scratch::new()?;
    let started = Instant::now();
    let (w, h, _) = pixel_size(cfg, &prog, &size, &scratch.0, cancel, cfg.timeout)?;
    if let Some(e) = too_many_pixels(cfg, "the frame", w, h, 1) {
        return Err(e);
    }
    let png = scratch.0.join("frame.png");
    more.extend(["-o".to_string(), png.to_string_lossy().into_owned()]);
    let left = cfg.timeout.saturating_sub(started.elapsed());
    let facts = run_json(cfg, "frame", &prog, &more, &scratch.0, cancel, left)?;
    image_reply(cfg, &png, facts, dest.as_ref())
}

fn api(cfg: &Config, args: &Value, cancel: &AtomicBool) -> Result<Value, ToolError> {
    reject_unknown(args, &["word", "libs"])?;
    let word = opt_str(args, "word")?;
    let libs = matches!(args.get("libs"), Some(Value::Bool(true)));
    if let Some(w) = word
        && (w.is_empty()
            || w.len() > 64
            || w.starts_with('-')
            || w.chars().any(char::is_whitespace))
    {
        return Err(format!("'{w}' is not a word").into());
    }
    let mut cli = vec!["api".to_string()];
    if let Some(w) = word {
        cli.push(w.to_string());
    }
    if libs {
        cli.push("--libs".into());
    }
    if word.is_some() || libs {
        cli.push("--json".into());
    }
    let scratch = Scratch::new()?;
    let out = run_child(cfg, &cli, None, &scratch.0, &scratch.0, cancel, cfg.timeout)?;
    let body = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.code != Some(0) {
        let msg = if body.trim().is_empty() {
            String::from_utf8_lossy(&out.stderr).trim().to_string()
        } else {
            body
        };
        return Err(msg.into());
    }
    Ok(tool_ok(vec![text(&body)]))
}

// --- render jobs ------------------------------------------------------------------

enum JobState {
    Running,
    Done(Value),
    Failed(String),
    Cancelled,
}

impl JobState {
    fn name(&self) -> &'static str {
        match self {
            JobState::Running => "running",
            JobState::Done(_) => "done",
            JobState::Failed(_) => "failed",
            JobState::Cancelled => "cancelled",
        }
    }
}

struct Job {
    state: JobState,
    started: Instant,
    finished: Option<Instant>,
    cancel: Arc<AtomicBool>,
    out_path: PathBuf,
    frames: Option<u64>,
}

impl Job {
    fn facts(&self, id: &str) -> Value {
        let end = self.finished.unwrap_or_else(Instant::now);
        let secs = (end - self.started).as_secs_f64();
        json!({"job_id": id, "state": self.state.name(), "seconds": (secs * 10.0).round() / 10.0,
               "out_path": self.out_path, "movie_frames": self.frames})
    }
}

/// Drop finished jobs past their time to live.
fn expire(jobs: &mut HashMap<String, Job>, ttl: Duration) {
    jobs.retain(|_, j| j.finished.is_none_or(|f| f.elapsed() < ttl));
}

fn start_render(server: &Arc<Server>, args: &Value) -> Result<Value, ToolError> {
    let cfg = &server.cfg;
    reject_unknown(
        args,
        &[
            &PROGRAM_KEYS[..],
            &[
                "out_path",
                "from",
                "to",
                "width",
                "scale",
                "fps",
                "crf",
                "format",
                "gif_colors",
                "gif_dither",
                "audio_gain",
                "loudness",
                "no_sounds",
                "sounds",
            ],
        ]
        .concat(),
    )?;
    let raw = opt_str(args, "out_path")?
        .ok_or("start_render needs an out_path (.mp4, .webm, .gif, .apng, .webp, .mov or .mkv)")?;
    let dest = confine_write(cfg, raw, &RENDER_EXTS)?;
    let format = opt_str(args, "format")?;
    match format {
        Some(f) => {
            let Some((_, ext)) = RENDER_FORMATS.iter().find(|(n, _)| *n == f) else {
                let names = RENDER_FORMATS.map(|(n, _)| n).join(", ");
                return Err(format!("format must be one of {names}").into());
            };
            if dest.ext != *ext {
                return Err(format!("format {f} writes a .{ext}, not a .{}", dest.ext).into());
            }
        }
        None if dest.ext == "mkv" => return Err("an .mkv needs format ffv1".into()),
        None => {}
    }
    let prog = program(cfg, args)?;
    let size = size_flags(args)?;
    let mut more = size.clone();
    for k in ["from", "to"] {
        if let Some(t) = opt_num(args, k, 0.0, 1e7)? {
            more.extend([format!("--{k}"), num_arg(t)]);
        }
    }
    if let Some(f) = opt_num(args, "fps", 1.0, 120.0)? {
        more.extend(["--fps".to_string(), num_arg(f)]);
    }
    if let Some(c) = opt_int(args, "crf", 0, 51)? {
        more.extend(["--crf".to_string(), c.to_string()]);
    }
    if let Some(f) = format {
        more.extend(["--format".to_string(), f.to_string()]);
    }
    if let Some(n) = opt_int(args, "gif_colors", 2, 256)? {
        more.extend(["--gif-colors".to_string(), n.to_string()]);
    }
    if let Some(d) = opt_str(args, "gif_dither")? {
        crate::encode::Dither::from_name(d)
            .map_err(|e| ToolError(e.replace("--gif-dither", "gif_dither")))?;
        more.extend(["--gif-dither".to_string(), d.to_string()]);
    }
    if let Some(g) = opt_num(args, "audio_gain", -60.0, 60.0)? {
        if opt_str(args, "audio")?.is_none() {
            return Err("audio_gain needs audio".into());
        }
        more.extend(["--audio-gain".to_string(), num_arg(g)]);
    }
    if let Some(l) = opt_num(args, "loudness", -70.0, -5.0)? {
        more.extend(["--loudness".to_string(), num_arg(l)]);
    }
    match args.get("no_sounds") {
        None | Some(Value::Null) | Some(Value::Bool(false)) => {}
        Some(Value::Bool(true)) => more.push("--no-sounds".to_string()),
        Some(_) => return Err("no_sounds must be true or false".into()),
    }
    let sounds = match opt_str(args, "sounds")? {
        Some(raw) => Some(sound_map(cfg, raw)?),
        None => None,
    };
    more.extend(["-j".to_string(), cfg.threads.to_string()]);

    let id = format!("r{}", server.next_job.fetch_add(1, Ordering::SeqCst));
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut jobs = lock(&server.jobs);
        expire(&mut jobs, cfg.job_ttl);
        let running = jobs
            .values()
            .filter(|j| matches!(j.state, JobState::Running))
            .count();
        if running >= cfg.max_jobs {
            return Err(format!(
                "busy: {running} render jobs are running (this server runs {} at once); wait for one or cancel it",
                cfg.max_jobs
            )
            .into());
        }
        while jobs.len() >= MAX_HELD_JOBS {
            let oldest = jobs
                .iter()
                .filter_map(|(k, j)| j.finished.map(|f| (f, k.clone())))
                .min();
            match oldest {
                Some((_, k)) => {
                    jobs.remove(&k);
                }
                None => return Err("busy: too many render jobs are held".into()),
            }
        }
        jobs.insert(
            id.clone(),
            Job {
                state: JobState::Running,
                started: Instant::now(),
                finished: None,
                cancel: cancel.clone(),
                out_path: dest.path.clone(),
                frames: None,
            },
        );
    }
    let server2 = server.clone();
    let id2 = id.clone();
    server.spawn(move || {
        let state = match render_job(
            &server2,
            &id2,
            &prog,
            &size,
            more,
            sounds.as_ref(),
            &dest,
            &cancel,
        ) {
            Ok(v) => JobState::Done(v),
            Err(_) if cancel.load(Ordering::SeqCst) => JobState::Cancelled,
            Err(e) => JobState::Failed(e.0),
        };
        if let Some(job) = lock(&server2.jobs).get_mut(&id2) {
            if !matches!(job.state, JobState::Cancelled) {
                job.state = state;
            }
            job.finished.get_or_insert_with(Instant::now);
        }
    });
    let jobs = lock(&server.jobs);
    Ok(tool_ok(vec![text(&jobs[&id].facts(&id).to_string())]))
}

#[allow(clippy::too_many_arguments)]
fn render_job(
    server: &Arc<Server>,
    id: &str,
    prog: &Prog,
    size: &[String],
    mut more: Vec<String>,
    sounds: Option<&Value>,
    dest: &Dest,
    cancel: &AtomicBool,
) -> Result<Value, ToolError> {
    let cfg = &server.cfg;
    let scratch = Scratch::new()?;
    // The sound map as it was checked: every file's real path, so the
    // render opens what was confined, not what a relative path finds.
    if let Some(map) = sounds {
        let file = scratch.0.join("sounds.json");
        std::fs::write(&file, map.to_string())
            .map_err(|e| ToolError(format!("cannot write the sound map: {e}")))?;
        more.extend(["--sounds".to_string(), file.to_string_lossy().into_owned()]);
    }
    let started = Instant::now();
    let (w, h, meta) = pixel_size(cfg, prog, size, &scratch.0, cancel, cfg.job_timeout)?;
    if let Some(e) = too_many_pixels(cfg, "each frame", w, h, 1) {
        return Err(e);
    }
    if let Some(job) = lock(&server.jobs).get_mut(id) {
        job.frames = meta["frames"].as_u64();
    }
    // Into scratch, keeping the extension (ffmpeg reads it), and then into
    // place: a killed render leaves nothing at out_path.
    let tmp = scratch.0.join(format!("movie.{}", dest.ext));
    more.extend(["-o".to_string(), tmp.to_string_lossy().into_owned()]);
    let left = cfg.job_timeout.saturating_sub(started.elapsed());
    let mut facts = run_json(cfg, "render", prog, &more, &scratch.0, cancel, left)?;
    if let Some(obj) = facts.as_object_mut() {
        obj.insert("output".into(), json!(dest.path));
        obj.remove("ok");
    }
    // Under the jobs lock, and marked done in it, so cancel_render either
    // lands first (nothing is written) or finds the job done.
    let mut jobs = lock(&server.jobs);
    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".into());
    }
    dest.write(None, Some(&tmp))?;
    if let Some(job) = jobs.get_mut(id) {
        job.state = JobState::Done(facts.clone());
        job.finished = Some(Instant::now());
    }
    Ok(facts)
}

/// The biggest sound map read, in bytes: a map names files, it does not
/// hold them.
const MAX_SOUND_MAP: u64 = 1 << 20;

/// `sounds`: a sound map inside the read roots, read with the command
/// line's parser, each file it names confined to the read roots and a
/// self-contained sound file. Returns the map with each path real.
fn sound_map(cfg: &Config, raw: &str) -> Result<Value, ToolError> {
    let file = confine_read(cfg, raw, "sounds")?;
    let size = std::fs::metadata(&file)
        .map_err(|e| ToolError(format!("sounds {raw}: {e}")))?
        .len();
    if size > MAX_SOUND_MAP {
        return Err(format!("sounds {raw} is over {MAX_SOUND_MAP} bytes").into());
    }
    let text =
        std::fs::read_to_string(&file).map_err(|e| ToolError(format!("sounds {raw}: {e}")))?;
    let base = file.parent().unwrap_or(Path::new(""));
    let mut map = crate::mix::SoundMap::parse(&text, base)
        .map_err(|e| ToolError(format!("sounds {raw}: {e}")))?;
    for (name, e) in map.entries.iter_mut() {
        let path = e.file.to_string_lossy().into_owned();
        let what = format!("sounds {raw}: /{name}:");
        let real = confine_read(cfg, &path, &what)?;
        self_contained_audio(&real, &path)?;
        e.file = real;
    }
    Ok(map.to_json())
}

/// ffmpeg chooses a demuxer by a file's content, and some (HLS and DASH
/// playlists, concat lists, image sequences) read other files or URLs that
/// the read roots never see. So a soundtrack must be one of the
/// self-contained formats, known by its first bytes: WAV, AIFF, FLAC, Ogg,
/// MP3, AAC (ADTS), MP4/M4A/MOV, or Matroska/WebM.
fn self_contained_audio(file: &Path, raw: &str) -> Result<(), ToolError> {
    let mut head = [0u8; 12];
    let n = std::fs::File::open(file)
        .and_then(|mut f| f.read(&mut head))
        .map_err(|e| ToolError(format!("audio {raw}: {e}")))?;
    let h = &head[..n];
    let ok = (h.len() >= 12 && &h[..4] == b"RIFF" && &h[8..12] == b"WAVE")
        || (h.len() >= 12 && &h[..4] == b"FORM" && (&h[8..12] == b"AIFF" || &h[8..12] == b"AIFC"))
        || h.starts_with(b"fLaC")
        || h.starts_with(b"OggS")
        || h.starts_with(b"ID3")
        || (h.len() >= 2 && h[0] == 0xFF && h[1] & 0xE0 == 0xE0)
        || (h.len() >= 8 && &h[4..8] == b"ftyp")
        || h.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]);
    if ok {
        Ok(())
    } else {
        Err(format!(
            "audio {raw} is not a WAV, AIFF, FLAC, Ogg, MP3, AAC, MP4/M4A or WebM file; playlists and other formats that read further files are refused"
        )
        .into())
    }
}

fn job_id(args: &Value) -> Result<&str, ToolError> {
    opt_str(args, "job_id")?.ok_or_else(|| "job_id is required".into())
}

fn unknown_job(id: &str) -> ToolError {
    ToolError(format!(
        "no render job {id} (finished jobs are kept for the server's --job-ttl)"
    ))
}

fn render_status(server: &Arc<Server>, args: &Value) -> Result<Value, ToolError> {
    reject_unknown(args, &["job_id"])?;
    let id = job_id(args)?;
    let mut jobs = lock(&server.jobs);
    expire(&mut jobs, server.cfg.job_ttl);
    let job = jobs.get(id).ok_or_else(|| unknown_job(id))?;
    Ok(tool_ok(vec![text(&job.facts(id).to_string())]))
}

fn render_result(server: &Arc<Server>, args: &Value) -> Result<Value, ToolError> {
    reject_unknown(args, &["job_id"])?;
    let id = job_id(args)?;
    let mut jobs = lock(&server.jobs);
    expire(&mut jobs, server.cfg.job_ttl);
    let job = jobs.get(id).ok_or_else(|| unknown_job(id))?;
    match &job.state {
        JobState::Running => Err(format!(
            "job {id} is still running ({}); poll render_status",
            job.facts(id)
        )
        .into()),
        JobState::Done(v) => Ok(tool_ok(vec![text(&format!(
            "wrote {}\n{}",
            job.out_path.display(),
            v
        ))])),
        JobState::Failed(e) => Err(format!("job {id} failed: {e}").into()),
        JobState::Cancelled => Err(format!("job {id} was cancelled; nothing was written").into()),
    }
}

fn cancel_render(server: &Arc<Server>, args: &Value) -> Result<Value, ToolError> {
    reject_unknown(args, &["job_id"])?;
    let id = job_id(args)?;
    let mut jobs = lock(&server.jobs);
    let job = jobs.get_mut(id).ok_or_else(|| unknown_job(id))?;
    if matches!(job.state, JobState::Running) {
        job.cancel.store(true, Ordering::SeqCst);
        job.state = JobState::Cancelled;
        job.finished = Some(Instant::now());
    }
    Ok(tool_ok(vec![text(&job.facts(id).to_string())]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_alphabet() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn a_long_line_is_skipped_and_the_next_one_read() {
        let mut r = std::io::BufReader::with_capacity(4, &b"0123456789\nok\n"[..]);
        assert!(matches!(
            read_line_bounded(&mut r, 5).unwrap(),
            Line::TooLong
        ));
        assert!(matches!(read_line_bounded(&mut r, 5).unwrap(), Line::Text(t) if t == b"ok"));
        assert!(matches!(read_line_bounded(&mut r, 5).unwrap(), Line::Eof));
    }

    #[test]
    fn only_self_contained_soundtracks_pass() {
        let dir = std::env::temp_dir().join(format!("psanim-mcp-audio-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let check = |name: &str, bytes: &[u8]| {
            let f = dir.join(name);
            std::fs::write(&f, bytes).unwrap();
            self_contained_audio(&f, name).is_ok()
        };
        assert!(check("a.wav", b"RIFF\0\0\0\0WAVEfmt "));
        assert!(check("a.flac", b"fLaC\0\0\0\0"));
        assert!(check("a.mp3", b"ID3\x04\0\0"));
        assert!(check("a.m4a", b"\0\0\0\x20ftypM4A "));
        assert!(check("a.webm", &[0x1A, 0x45, 0xDF, 0xA3, 0, 0]));
        assert!(!check("a.m3u8", b"#EXTM3U\n"));
        assert!(!check("a.txt", b"ffconcat version 1.0\n"));
        assert!(!check("empty", b""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn revisions_are_dates() {
        assert!(is_revision("2025-06-18"));
        assert!(!is_revision("2025-6-18"));
        assert!(!is_revision("latest"));
    }
}
