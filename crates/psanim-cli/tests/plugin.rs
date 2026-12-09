//! The Claude Code / Codex plugin in `plugin/`: its skill is a copy of
//! `skills/psanim/`, its manifests agree, its version pins a release that
//! has the MCP server, and its launcher finds, downloads (checking
//! `SHA256SUMS`) and starts `psanim mcp`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The first release with `psanim mcp`: the pin may never name an older one.
const FIRST_MCP_RELEASE: (u64, u64, u64) = (0, 3, 0);

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn json(rel: &str) -> Value {
    let p = repo().join(rel);
    let text = std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{rel}: {e}"));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// Every file under `dir`, by path relative to it, with its bytes.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.insert(
                    p.strip_prefix(dir).unwrap().to_path_buf(),
                    std::fs::read(&p).unwrap(),
                );
            }
        }
    }
    out
}

#[test]
fn plugin_skill_is_a_copy_of_the_skill() {
    let src = files(&repo().join("skills/psanim"));
    let dst = files(&repo().join("plugin/skills/psanim"));
    let fix = "skills/psanim/ is the source: run scripts/sync_plugin_skill.sh and commit plugin/skills/psanim/";
    for (p, bytes) in &src {
        match dst.get(p) {
            None => panic!("plugin/skills/psanim/{} is missing; {fix}", p.display()),
            Some(b) if b != bytes => {
                panic!(
                    "plugin/skills/psanim/{} differs from skills/psanim/; {fix}",
                    p.display()
                )
            }
            _ => {}
        }
    }
    for p in dst.keys() {
        assert!(
            src.contains_key(p),
            "plugin/skills/psanim/{} is not in skills/psanim/; {fix}",
            p.display()
        );
    }
}

#[test]
fn the_plugin_holds_no_symlinks_and_no_bin() {
    // Codex skips symlinks when it installs a plugin, and claude.ai refuses
    // a plugin with a top-level bin/.
    let mut stack = vec![repo().join("plugin")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap() {
            let p = e.unwrap().path();
            let meta = std::fs::symlink_metadata(&p).unwrap();
            assert!(
                !meta.file_type().is_symlink(),
                "{} is a symlink",
                p.display()
            );
            if meta.is_dir() {
                stack.push(p);
            }
        }
    }
    assert!(!repo().join("plugin/bin").exists());
}

/// X.Y.Z of a version, any pre-release suffix dropped.
fn base(v: &str) -> (u64, u64, u64) {
    let core = v.split(['-', '+']).next().unwrap();
    let n: Vec<u64> = core.split('.').map(|p| p.parse().unwrap()).collect();
    assert_eq!(n.len(), 3, "{v} is not X.Y.Z");
    (n[0], n[1], n[2])
}

fn pinned_tag() -> String {
    let text = std::fs::read_to_string(repo().join("plugin/psanim-release")).unwrap();
    let tags: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    assert_eq!(
        tags.len(),
        1,
        "plugin/psanim-release holds one tag: {tags:?}"
    );
    assert!(tags[0].starts_with('v'), "{}", tags[0]);
    tags[0].to_string()
}

#[test]
fn the_versions_agree_and_pin_a_release_with_the_mcp_server() {
    let claude = json("plugin/.claude-plugin/plugin.json");
    let codex = json("plugin/plugin.json");
    let tag = pinned_tag();
    let version = claude["version"].as_str().unwrap();
    assert_eq!(
        codex["version"], version,
        "the two plugin.json versions differ"
    );
    assert_eq!(
        format!("v{version}"),
        tag,
        "plugin/psanim-release must name the plugin's own version (scripts/release.sh sets both)"
    );
    // The workspace may trail the pin on main (it says the last X.Y.0 while
    // a patch is the newest release), never lead it.
    assert!(
        base(version) >= base(env!("CARGO_PKG_VERSION")),
        "the plugin's {version} is older than the workspace's {}",
        env!("CARGO_PKG_VERSION")
    );
    assert!(
        base(version) >= FIRST_MCP_RELEASE,
        "the pin {tag} predates psanim mcp; its binary cannot serve"
    );
    for (m, name) in [(&claude, "Claude Code"), (&codex, "Codex")] {
        assert_eq!(m["name"], "psanim", "{name}");
    }
    assert!(
        codex["extensions"]["com.openai"]["interface"]["displayName"].is_string(),
        "Codex's interface block"
    );
}

#[test]
fn both_manifests_start_the_same_launcher() {
    let claude = json("plugin/.claude-plugin/plugin.json");
    let codex = json("plugin/mcp.json");
    assert_eq!(
        claude["mcpServers"]["psanim"]["command"],
        "${CLAUDE_PLUGIN_ROOT}/scripts/psanim-mcp"
    );
    assert_eq!(
        codex["mcpServers"]["psanim"]["command"],
        "./scripts/psanim-mcp"
    );
    assert_eq!(codex["mcpServers"]["psanim"]["type"], "stdio");
    let hooks = std::fs::read_to_string(repo().join("plugin/hooks/hooks.json")).unwrap();
    assert!(hooks.contains("./psanim-mcp --hook"), "{hooks}");
    let scripts = repo().join("plugin/scripts");
    for f in [
        "psanim-mcp",
        "psanim-mcp.sh",
        "psanim-mcp.cmd",
        "psanim-mcp.ps1",
    ] {
        assert!(scripts.join(f).is_file(), "plugin/scripts/{f}");
    }
    #[cfg(unix)]
    for f in ["psanim-mcp", "psanim-mcp.sh"] {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(scripts.join(f))
            .unwrap()
            .permissions()
            .mode();
        assert!(mode & 0o111 != 0, "plugin/scripts/{f} must be executable");
    }
    for f in [".claude-plugin/plugin.json", "plugin.json"] {
        let icon = json(&format!("plugin/{f}"));
        let icon = icon["icon"]
            .as_str()
            .or(icon["extensions"]["com.openai"]["interface"]["logo"].as_str())
            .unwrap();
        assert!(repo().join("plugin").join(icon).is_file(), "{f}: {icon}");
    }
}

#[test]
fn the_marketplaces_list_the_plugin() {
    let claude = json(".claude-plugin/marketplace.json");
    assert_eq!(claude["name"], "psanim");
    assert_eq!(claude["plugins"][0]["name"], "psanim");
    assert_eq!(claude["plugins"][0]["source"], "./plugin");
    assert!(
        claude["plugins"][0].get("version").is_none(),
        "plugin.json carries the version"
    );
    let codex = json(".agents/plugins/marketplace.json");
    assert_eq!(codex["plugins"][0]["name"], "psanim");
    assert_eq!(codex["plugins"][0]["source"]["source"], "local");
    assert_eq!(codex["plugins"][0]["source"]["path"], "./plugin");
    for k in ["installation", "authentication"] {
        assert!(codex["plugins"][0]["policy"][k].is_string(), "policy.{k}");
    }
}

// --- the launcher (macOS and Linux) ---------------------------------------------

// A POSIX shell script: Windows runs psanim-mcp.cmd / .ps1, which the
// module after this one drives.
#[cfg(unix)]
mod launcher {
    use super::*;
    use std::io::Write;
    use std::process::{Command, Stdio};

    /// The prebuilt archive's target for this machine, as the launcher picks it.
    fn release_triple() -> Option<&'static str> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => Some("aarch64-apple-darwin"),
            ("linux", "x86_64") if !Path::new("/lib/ld-musl-x86_64.so.1").exists() => {
                Some("x86_64-unknown-linux-gnu")
            }
            _ => None,
        }
    }

    /// A directory for one launcher run, and the environment that keeps the
    /// launcher from finding a psanim anywhere but where the test says.
    struct Sandbox {
        dir: PathBuf,
    }

    impl Sandbox {
        fn new(name: &str) -> Sandbox {
            let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("plugin-{name}"));
            let _ = std::fs::remove_dir_all(&dir);
            for d in ["home", "cache", "ws", "release"] {
                std::fs::create_dir_all(dir.join(d)).unwrap();
            }
            Sandbox {
                dir: dir.canonicalize().unwrap(),
            }
        }

        fn launcher(&self, args: &[&str]) -> Command {
            let mut c = Command::new("sh");
            c.arg(repo().join("plugin/scripts/psanim-mcp"))
                .args(args)
                .current_dir(self.dir.join("ws"))
                .env_clear()
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("HOME", self.dir.join("home"))
                .env("XDG_CONFIG_HOME", self.dir.join("home/.config"))
                .env("PSANIM_CACHE_DIR", self.dir.join("cache"))
                .env(
                    "PSANIM_RELEASE_BASE_URL",
                    format!("file://{}", self.dir.join("release").display()),
                );
            c
        }

        /// A release of this build for `triple` at `release/<tag>/`, as
        /// `release.yml` packs it, with its SHA256SUMS.
        fn publish(&self, triple: &str) -> PathBuf {
            let tag = pinned_tag();
            let name = format!("psanim-{}-{triple}", tag.trim_start_matches('v'));
            let stage = self.dir.join("stage").join(&name);
            std::fs::create_dir_all(&stage).unwrap();
            std::fs::copy(env!("CARGO_BIN_EXE_psanim"), stage.join("psanim")).unwrap();
            let rel = self.dir.join("release").join(&tag);
            std::fs::create_dir_all(&rel).unwrap();
            let archive = rel.join(format!("{name}.tar.gz"));
            let ok = Command::new("tar")
                .arg("-C")
                .arg(self.dir.join("stage"))
                .arg("-czf")
                .arg(&archive)
                .arg(&name)
                .status()
                .unwrap();
            assert!(ok.success());
            let sum = Command::new("sh")
                .arg("-c")
                .arg("(sha256sum \"$1\" 2>/dev/null || shasum -a 256 \"$1\") | awk '{print $1}'")
                .arg("sh")
                .arg(&archive)
                .output()
                .unwrap();
            let sum = String::from_utf8(sum.stdout).unwrap().trim().to_string();
            assert_eq!(sum.len(), 64, "{sum}");
            std::fs::write(
                rel.join("SHA256SUMS"),
                format!("{sum}  {name}.tar.gz\n0000  psanim-web-x.zip\n"),
            )
            .unwrap();
            rel
        }
    }

    /// Whether a psanim with `mcp` sits where the launcher always looks; a
    /// machine with one installed cannot test the download.
    fn system_psanim() -> bool {
        ["/opt/homebrew/bin/psanim", "/usr/local/bin/psanim"]
            .iter()
            .any(|p| {
                Command::new(p)
                    .args(["mcp", "--version"])
                    .output()
                    .is_ok_and(|o| o.status.success())
            })
    }

    #[test]
    fn the_launcher_uses_psanim_mcp_bin_and_the_hook_stays_quiet() {
        let sb = Sandbox::new("bin");
        let out = sb
            .launcher(&["--locate"])
            .env("PSANIM_MCP_BIN", env!("CARGO_BIN_EXE_psanim"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            env!("CARGO_BIN_EXE_psanim")
        );
        let out = sb
            .launcher(&["--hook"])
            .env("PSANIM_MCP_BIN", env!("CARGO_BIN_EXE_psanim"))
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(out.stdout.is_empty(), "found: nothing to say");
        if system_psanim() {
            return;
        }
        // Nothing installed: the hook says what will happen, as JSON.
        let out = sb.launcher(&["--hook"]).output().unwrap();
        let v: Value = serde_json::from_slice(&out.stdout).unwrap();
        let msg = v["systemMessage"].as_str().unwrap();
        assert!(msg.contains("psanim"), "{msg}");
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
        // A binary without `mcp` (any program at all, here) is not accepted.
        let out = sb
            .launcher(&["--locate"])
            .env("PSANIM_MCP_BIN", "/bin/echo")
            .env("PSANIM_RELEASE_BASE_URL", "file:///nonexistent")
            .output()
            .unwrap();
        assert!(!out.status.success());
        // A pinned release that is not published (the sandbox's release/ is
        // empty): said as such, not as being offline.
        if release_triple().is_some() {
            let out = sb.launcher(&["--locate"]).output().unwrap();
            let err = String::from_utf8_lossy(&out.stderr);
            assert!(!out.status.success());
            assert!(err.contains("not published yet"), "{err}");
            assert!(!err.contains("offline"), "{err}");
        }
    }

    #[test]
    fn the_launcher_downloads_checks_and_starts_the_pinned_release() {
        let Some(triple) = release_triple() else {
            eprintln!("skipped: no prebuilt psanim for this platform");
            return;
        };
        if system_psanim() {
            eprintln!("skipped: a psanim is installed where the launcher looks first");
            return;
        }
        let sb = Sandbox::new("download");
        let rel = sb.publish(triple);
        let tag = pinned_tag();

        // A checksum that does not match: nothing is installed.
        let sums = std::fs::read_to_string(rel.join("SHA256SUMS")).unwrap();
        let bad = format!("{}{}", "f".repeat(64), &sums[64..]);
        std::fs::write(rel.join("SHA256SUMS"), &bad).unwrap();
        let out = sb.launcher(&["--locate"]).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{err}");
        assert!(err.contains("checksum mismatch"), "{err}");
        assert!(!sb.dir.join("cache").join(&tag).join(triple).exists());

        // The real sums: downloaded, unpacked and found.
        std::fs::write(rel.join("SHA256SUMS"), &sums).unwrap();
        let out = sb.launcher(&["--locate"]).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{err}");
        assert!(err.contains("downloading"), "{err}");
        let found = String::from_utf8_lossy(&out.stdout).trim().to_string();
        assert_eq!(
            found,
            sb.dir
                .join("cache")
                .join(&tag)
                .join(triple)
                .join("psanim")
                .display()
                .to_string()
        );

        // Served through the launcher as a host starts it: the cached copy,
        // the project as the output root.
        let ws = sb.dir.join("ws");
        let mut child = sb
            .launcher(&[&format!("--plugin-project-dir={}", ws.display())])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        writeln!(
        stdin,
        r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","capabilities":{{}}}}}}"#
    )
    .unwrap();
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            !err.contains("downloading"),
            "the second start uses the cache: {err}"
        );
        let line = String::from_utf8_lossy(&out.stdout);
        let v: Value = serde_json::from_str(line.lines().next().unwrap_or(""))
            .unwrap_or_else(|e| panic!("{e}: {line} / {err}"));
        assert_eq!(v["result"]["serverInfo"]["name"], "psanim");
        let instructions = v["result"]["instructions"].as_str().unwrap();
        assert!(
            instructions.contains(&ws.display().to_string()),
            "{instructions}"
        );
    }
}

// --- the launcher (Windows) -------------------------------------------------------

// What a host does on Windows: Claude Code and Codex find psanim-mcp.cmd
// beside the extensionless name and start it; psanim-mcp.cmd asks
// psanim-mcp.ps1 which psanim.exe to run and where to write, then runs
// `psanim.exe mcp` itself. Git Bash runs the extensionless script, which
// asks psanim-mcp.ps1 the same way. There is no prebuilt psanim for Windows,
// so the launcher only finds one: PSANIM_MCP_BIN, PATH, %USERPROFILE%\.cargo\bin.
#[cfg(windows)]
mod launcher_windows {
    use super::*;
    use std::io::Write;
    use std::process::{Command, Stdio};

    /// A directory for one launcher run, and the environment that keeps the
    /// launcher from finding a psanim anywhere but where the test says. The
    /// environment is otherwise the machine's: PowerShell needs SystemRoot
    /// and the rest.
    struct Sandbox {
        dir: PathBuf,
    }

    impl Sandbox {
        fn new(name: &str) -> Sandbox {
            let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("plugin-win-{name}"));
            let _ = std::fs::remove_dir_all(&dir);
            for d in ["home", "appdata", "ws", "other"] {
                std::fs::create_dir_all(dir.join(d)).unwrap();
            }
            Sandbox { dir }
        }

        fn environ<'a>(&self, c: &'a mut Command) -> &'a mut Command {
            c.current_dir(self.dir.join("ws"))
                .env("USERPROFILE", self.dir.join("home"))
                .env("APPDATA", self.dir.join("appdata"))
                .env_remove("PSANIM_MCP_BIN")
        }

        /// `psanim-mcp.cmd ARGS`, as a host starts it.
        fn cmd(&self, args: &[&str]) -> Command {
            let mut c = Command::new(script("psanim-mcp.cmd"));
            c.args(args);
            self.environ(&mut c);
            c
        }

        /// `psanim-mcp.ps1 ARGS` in PowerShell, as the .cmd runs it.
        fn ps1(&self, args: &[&str]) -> Command {
            let mut c = Command::new("powershell.exe");
            c.args([
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(script("psanim-mcp.ps1"))
            .args(args)
            .stdin(Stdio::null());
            self.environ(&mut c);
            c
        }

        /// `sh psanim-mcp ARGS`: the extensionless entry, in Git Bash.
        fn sh(&self, args: &[&str]) -> Command {
            let mut c = Command::new("sh");
            // With `/`, which sh's dirname and cd read (a host starting the
            // hook command from sh has it so).
            let entry = script("psanim-mcp");
            c.arg(entry.to_str().unwrap().replace('\\', "/"))
                .args(args);
            self.environ(&mut c);
            c
        }
    }

    /// A path as the tests compare them: Windows ignores case and the
    /// direction of the slashes, and a canonical path may carry `\\?\`.
    fn norm(p: &str) -> String {
        p.trim()
            .trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    }

    /// A launcher file, by a plain path: cmd.exe cannot start a script from
    /// a `\\?\` path, which `canonicalize` gives on Windows.
    fn script(name: &str) -> PathBuf {
        let root = repo();
        let root = root.to_str().unwrap();
        PathBuf::from(root.strip_prefix(r"\\?\").unwrap_or(root))
            .join("plugin/scripts")
            .join(name)
    }

    fn bin() -> &'static str {
        env!("CARGO_BIN_EXE_psanim")
    }

    /// Whether a psanim with `mcp` is on PATH, where the launcher looks too:
    /// a machine with one cannot test the launcher's not finding any.
    fn psanim_on_path() -> bool {
        Command::new("psanim.exe")
            .args(["mcp", "--version"])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    fn out(mut c: Command) -> (bool, String, String) {
        let o = c.stdin(Stdio::null()).output().unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        )
    }

    #[test]
    fn the_cmd_and_the_ps1_locate_psanim_and_the_hook_stays_quiet() {
        let sb = Sandbox::new("locate");
        let launchers: [(&str, Command, Command); 3] = [
            (
                "psanim-mcp.cmd",
                {
                    let mut c = sb.cmd(&["--locate"]);
                    c.env("PSANIM_MCP_BIN", bin());
                    c
                },
                {
                    let mut c = sb.cmd(&["--hook"]);
                    c.env("PSANIM_MCP_BIN", bin());
                    c
                },
            ),
            (
                "psanim-mcp.ps1",
                {
                    let mut c = sb.ps1(&["--locate"]);
                    c.env("PSANIM_MCP_BIN", bin());
                    c
                },
                {
                    let mut c = sb.ps1(&["--hook"]);
                    c.env("PSANIM_MCP_BIN", bin());
                    c
                },
            ),
            (
                "psanim-mcp (sh)",
                {
                    let mut c = sb.sh(&["--locate"]);
                    c.env("PSANIM_MCP_BIN", bin());
                    c
                },
                {
                    let mut c = sb.sh(&["--hook"]);
                    c.env("PSANIM_MCP_BIN", bin());
                    c
                },
            ),
        ];
        for (name, locate, hook) in launchers {
            let (ok, stdout, stderr) = out(locate);
            assert!(ok, "{name} --locate: {stderr}");
            assert_eq!(norm(&stdout), norm(bin()), "{name} --locate: {stderr}");
            let (ok, stdout, stderr) = out(hook);
            assert!(ok, "{name} --hook: {stderr}");
            assert!(
                stdout.trim().is_empty(),
                "{name} --hook found psanim: {stdout}"
            );
        }
    }

    #[test]
    fn the_launchers_say_so_when_psanim_is_missing() {
        if psanim_on_path() {
            eprintln!("skipped: a psanim is on PATH, where the launcher looks");
            return;
        }
        let sb = Sandbox::new("missing");
        let nothing = sb.dir.join("home").join("nothing.exe");
        let nothing = nothing.to_str().unwrap();
        for (name, mk) in [
            ("cmd", Sandbox::cmd as fn(&Sandbox, &[&str]) -> Command),
            ("ps1", Sandbox::ps1),
            ("sh", Sandbox::sh),
        ] {
            // The hook tells the user and the agent, as JSON on stdout.
            let mut c = mk(&sb, &["--hook"]);
            c.env("PSANIM_MCP_BIN", nothing);
            let (ok, stdout, stderr) = out(c);
            assert!(ok, "{name} --hook: {stderr}");
            let v: Value = serde_json::from_str(stdout.trim())
                .unwrap_or_else(|e| panic!("{name} --hook: {e}: {stdout} / {stderr}"));
            let msg = v["systemMessage"].as_str().unwrap();
            assert!(msg.contains("psanim"), "{name}: {msg}");
            assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
            // Locating fails, and says what to do on stderr.
            let mut c = mk(&sb, &["--locate"]);
            c.env("PSANIM_MCP_BIN", nothing);
            let (ok, stdout, stderr) = out(c);
            assert!(!ok, "{name} --locate found {stdout}");
            assert!(stderr.contains("psanim not found"), "{name}: {stderr}");
            assert!(stdout.trim().is_empty(), "{name}: {stdout}");
            // A program that is not psanim is not accepted as it.
            let mut c = mk(&sb, &["--locate"]);
            c.env("PSANIM_MCP_BIN", r"C:\Windows\System32\whoami.exe");
            let (ok, _, _) = out(c);
            assert!(!ok, "{name}: whoami.exe taken for psanim");
        }
    }

    /// The server a launcher starts answers `initialize`; its instructions
    /// name the output root it was given.
    fn instructions_from(mut c: Command, who: &str) -> String {
        let mut child = c
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        writeln!(
            stdin,
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"2025-06-18","capabilities":{{}}}}}}"#
        )
        .unwrap();
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        let text = String::from_utf8_lossy(&out.stdout);
        let v: Value = serde_json::from_str(text.lines().next().unwrap_or(""))
            .unwrap_or_else(|e| panic!("{who}: {e}: {text} / {err}"));
        assert_eq!(v["result"]["serverInfo"]["name"], "psanim", "{who}: {text}");
        v["result"]["instructions"].as_str().unwrap().to_string()
    }

    fn says(instructions: &str, dir: &Path) -> bool {
        let want = norm(dir.to_str().unwrap());
        instructions
            .split_whitespace()
            .any(|w| norm(w.trim_matches(|c| c == ',' || c == '.')).starts_with(&want))
    }

    #[test]
    fn the_launchers_start_the_server_in_the_output_root_they_choose() {
        let sb = Sandbox::new("serve");
        let ws = sb.dir.join("ws");
        let other = sb.dir.join("other");
        let project = format!("--plugin-project-dir={}", ws.display());
        let outroot = format!("--plugin-out-root={}", other.display());
        for (name, mk) in [
            ("cmd", Sandbox::cmd as fn(&Sandbox, &[&str]) -> Command),
            ("sh", Sandbox::sh),
        ] {
            // The project, as a host passes it.
            let mut c = mk(&sb, &[&project]);
            c.env("PSANIM_MCP_BIN", bin());
            let said = instructions_from(c, name);
            assert!(says(&said, &ws), "{name}: no {} in {said}", ws.display());

            // The plugin's own option beats the project; a conf file sits between.
            let mut c = mk(&sb, &[&project, &outroot]);
            c.env("PSANIM_MCP_BIN", bin());
            let said = instructions_from(c, name);
            assert!(
                says(&said, &other),
                "{name}: no {} in {said}",
                other.display()
            );

            // No option: the working directory (ws), here with a conf file
            // naming another.
            let conf = sb.dir.join("appdata").join("psanim");
            std::fs::create_dir_all(&conf).unwrap();
            std::fs::write(
                conf.join("plugin.conf"),
                format!("out-root = {}\n", other.display()),
            )
            .unwrap();
            let mut c = mk(&sb, &[&project]);
            c.env("PSANIM_MCP_BIN", bin());
            let said = instructions_from(c, name);
            assert!(
                says(&said, &other),
                "{name} conf: no {} in {said}",
                other.display()
            );
            std::fs::remove_file(conf.join("plugin.conf")).unwrap();
            let mut c = mk(&sb, &[]);
            c.env("PSANIM_MCP_BIN", bin());
            let said = instructions_from(c, name);
            assert!(
                says(&said, &ws),
                "{name} cwd: no {} in {said}",
                ws.display()
            );
        }
    }
}
