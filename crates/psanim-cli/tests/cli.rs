//! The `psanim` binary, run as a user would: what it prints, as JSON.

use std::path::PathBuf;
use std::process::Command;

/// Write `source` to a file of its own and run `psanim <command>` on it
/// with `--json`; return the parsed result.
fn run_json(name: &str, source: &str, command: &[&str]) -> serde_json::Value {
    run_json_as(name, source, command, "png")
}

/// [`run_json`], writing the output file with extension `ext`.
fn run_json_as(name: &str, source: &str, command: &[&str], ext: &str) -> serde_json::Value {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let ps = dir.join(format!("{name}.ps"));
    std::fs::write(&ps, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(command)
        .arg(&ps)
        .args(["--json", "-o"])
        .arg(dir.join(format!("{name}.{ext}")))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(text.lines().last().unwrap_or(""))
        .unwrap_or_else(|e| panic!("{e}: {text}\n{}", String::from_utf8_lossy(&out.stderr)))
}

const HEAD: &str = "<< /Size [64 48] /Duration 1 /FPS 10 >> animation\n";
const LINE: &str = "(0123456789012345678901234567890123456789) =";

#[test]
fn frame_json_says_when_output_was_cut() {
    let loud = run_json(
        "frame_loud",
        &format!("{HEAD}/scene {{ 1 1 3000 {{ pop {LINE} }} for }} def"),
        &["frame"],
    );
    assert_eq!(loud["ok"], true);
    assert_eq!(loud["output_truncated"], true);
    assert!(
        loud["printed"]
            .as_str()
            .unwrap()
            .ends_with("[output truncated at 64 KB]\n")
    );
    let quiet = run_json(
        "frame_quiet",
        &format!("{HEAD}/scene {{ (hi) = }} def"),
        &["frame"],
    );
    assert_eq!(quiet["output_truncated"], false);
    assert_eq!(quiet["printed"], "hi\n");
}

/// The catalog's terminal types at its seed's pace, and its length is the
/// session's: every command gives it the length of the seed asked for (#781).
#[test]
fn a_length_that_follows_the_seed_is_the_same_in_every_command() {
    let terminal = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../psanim/catalog/terminal.ps"),
    )
    .unwrap();
    let mut lengths = Vec::new();
    for seed in ["1", "7"] {
        let name = format!("terminal_seed_{seed}");
        let of = |command: &[&str], ext: &str| {
            let args = [command, &["--seed", seed]].concat();
            run_json_as(&name, &terminal, &args, ext)
        };
        let info = of(&["info"], "png");
        let check = of(&["check", "--count", "2", "--sweep", "1"], "png");
        let render = of(&["render", "--width", "32", "--fps", "5"], "gif");
        let movie = &info["movie"];
        assert_eq!(movie["seed"].to_string(), seed);
        assert_eq!(movie["duration"], check["movie"]["duration"], "{seed}");
        assert_eq!(movie["frames"], check["movie"]["frames"], "{seed}");
        let duration = movie["duration"].as_f64().unwrap();
        assert_eq!(
            render["frames"].as_u64().unwrap(),
            (duration * 5.0 - 1e-9).ceil() as u64,
            "{seed}: {render}"
        );
        lengths.push(movie["frames"].as_u64().unwrap());
    }
    assert_ne!(lengths[0], lengths[1]);
}

/// `check` says when a declared `/Seed` left the length behind (#781).
#[test]
fn check_notes_a_random_length_under_a_declared_seed() {
    let src = "/len [3] hash01 1 add def
        << /Size [64 48] /FPS 10 /Seed 7 /Duration len >> animation
        /scene { 1 setgray now 10 mul 10 20 20 rectfill } def";
    let noted = |args: &[&str]| {
        let args = [&["check", "--sweep", "1"], args].concat();
        let json = run_json("seeded_length", src, &args);
        assert_eq!(json["ok"], true, "{json}");
        json["notes"]
            .to_string()
            .contains("read at the default seed")
    };
    assert!(noted(&[]));
    assert!(!noted(&["--seed", "7"]));
    assert!(!noted(&["--seed", "8"]));
}

#[test]
fn sheet_and_render_json_report_what_was_printed_and_when_it_was_cut() {
    // Setup's output once, then each frame's, in frame order: the same on any
    // number of threads.
    let src = format!("{HEAD}(setup) =\n/scene {{ frame == }} def");
    let sheet = run_json("sheet_prints", &src, &["sheet", "--frame", "0,1,2"]);
    let render = run_json_as("render_prints", &src, &["render"], "gif");
    for r in [sheet, render] {
        let want: String = std::iter::once("setup".to_string())
            .chain((0..3).map(|k| k.to_string()))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        let printed = r["printed"].as_str().unwrap();
        assert!(printed.starts_with(&want), "{printed}");
        assert_eq!(r["output_truncated"], false);
    }
    let loud = format!("{HEAD}/scene {{ 1 1 3000 {{ pop {LINE} }} for }} def");
    for r in [
        run_json("sheet_loud", &loud, &["sheet", "--count", "2"]),
        run_json_as("render_loud", &loud, &["render"], "gif"),
    ] {
        assert_eq!(r["output_truncated"], true);
        let printed = r["printed"].as_str().unwrap();
        assert!(printed.ends_with("[output truncated at 64 KB]\n"));
        assert!(printed.len() < 70_000);
    }
}

#[test]
fn check_finds_a_write_into_a_literal_string_in_a_procedure() {
    // `(abcd)` in a procedure body is one string for every call: writing into it
    // changes it for every later frame, so check names the procedure.
    let r = run_json(
        "literal_write",
        &format!("{HEAD}/stamp {{ (abcd) dup 0 frame 65 add put pop }} def /scene {{ stamp }} def"),
        &["check", "--count", "3"],
    );
    let w = warnings(&r);
    assert!(
        w.iter()
            .any(|w| w.contains("wrote into") && w.contains("`stamp{0}`")),
        "{w:?}"
    );
}

#[test]
fn check_json_says_when_output_was_cut() {
    let loud = run_json(
        "check_loud",
        &format!("{HEAD}/scene {{ 1 1 3000 {{ pop {LINE} }} for }} def"),
        &["check", "--count", "2"],
    );
    assert_eq!(loud["output_truncated"], true);
    assert!(
        loud["printed"]
            .as_str()
            .unwrap()
            .ends_with("[output truncated at 64 KB]\n")
    );
    let quiet = run_json(
        "check_quiet",
        &format!("{HEAD}/scene {{ 0.5 setgray 0 0 64 48 rectfill }} def"),
        &["check", "--count", "2"],
    );
    assert_eq!(quiet["output_truncated"], false);
}

#[test]
fn check_counts_the_sounds_a_step_made() {
    // 4 s at 30 ticks a second; the sampled run reaches frame 119, so ticks
    // 0 to 118 run: n is 1 to 119.
    let src = "<< /Size [64 48] /Duration 4 /FPS 30 >> animation /n 0 def
        /step { /n n 1 add def n 15 mod 0 eq { /tick sound } if
                n 60 mod 0 eq { /thud << /Gain 0.8 >> sound } if } def
        /scene { 0.5 setgray n 0 8 8 rectfill } def";
    let all = run_json("check_sounds", src, &["check"]);
    assert_eq!(all["sounds"], serde_json::json!({"thud": 1, "tick": 7}));
    // From 2 s on, the ticks before its first frame's own only catch up:
    // not counted. That frame's own (tick 59, n = 60) is, as in play.
    let late = run_json("check_sounds_from", src, &["check", "--from", "2"]);
    assert_eq!(late["sounds"], serde_json::json!({"thud": 1, "tick": 4}));
    let quiet = run_json(
        "check_no_sounds",
        &format!("{HEAD}/scene {{ 0.5 setgray 0 0 64 48 rectfill }} def"),
        &["check", "--count", "2"],
    );
    assert_eq!(quiet["sounds"], serde_json::json!({}));
}

fn warnings(result: &serde_json::Value) -> Vec<String> {
    result["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_string())
        .collect()
}

/// What `check` says about the code before `animation`: a note. It is
/// never a warning, since a computed declaration needs that code (#79).
fn preamble_note(result: &serde_json::Value) -> Option<String> {
    let about = |w: &String| w.contains("before `animation`");
    assert!(!warnings(result).iter().any(about), "{result}");
    result["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n.as_str().unwrap().to_string())
        .find(about)
}

const SCENE: &str = "/scene { 0.5 setgray 0 0 64 48 rectfill } def";

#[test]
fn check_notes_a_slow_preamble() {
    // Two million iterations: well over the 50 ms threshold.
    let r = run_json(
        "preamble_slow",
        &format!("1 1 2000000 {{ 3 mul pop 1 }} for\n{HEAD}{SCENE}"),
        &["check", "--count", "2"],
    );
    let w = preamble_note(&r).expect("a note about the preamble");
    assert!(
        w.contains("runs twice") && w.contains("the rest after `animation`"),
        "{w}"
    );
    assert!(w.contains("takes "), "{w}");
    assert!(r["movie"]["preamble_ms"].as_f64().unwrap() > 50.0);
}

#[test]
fn check_shows_what_a_preamble_prints_once_and_says_nothing_of_it() {
    let r = run_json(
        "preamble_prints",
        &format!("(hello) =\n{HEAD}{SCENE}"),
        &["check", "--count", "2"],
    );
    assert_eq!(preamble_note(&r), None);
    assert_eq!(r["movie"]["preamble_printed"], true);
    assert_eq!(r["printed"], "hello\n");
}

#[test]
fn check_does_not_note_definitions_before_animation() {
    let r = run_json(
        "preamble_clean",
        &format!("/dot {{ 2 2 rectfill }} def\n/pi2 {{ 6.2832 }} def\n{HEAD}{SCENE}"),
        &["check", "--count", "2"],
    );
    assert_eq!(preamble_note(&r), None);
    // Slow or printing code after `animation` is not the preamble.
    let r = run_json(
        "preamble_after",
        &format!("{HEAD}(hello) =\n1 1 2000000 {{ 3 mul pop 1 }} for\n{SCENE}"),
        &["check", "--count", "2"],
    );
    assert_eq!(preamble_note(&r), None);
}

/// `--at` and `--frame` past the end show the last frame, and say so.
#[test]
fn frame_and_sheet_say_when_they_were_asked_for_a_moment_past_the_end() {
    // 10 frames in 1 s.
    let src = format!("{HEAD}{SCENE}");
    let notes = |r: &serde_json::Value| -> Vec<String> {
        r["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap().to_string())
            .collect()
    };
    for (cmd, args, frame, said) in [
        (
            "frame",
            ["--at", "7.5"],
            9,
            "--at 7.5 is past the end (the film is 1.000 s long)",
        ),
        (
            "frame",
            ["--frame", "10"],
            9,
            "--frame 10 is past the end (the film has 10 frames)",
        ),
        ("sheet", ["--at", "0,7.5"], 9, "--at 7.5 is past the end"),
        // `frame` shows the first of a list, and speaks of that one only.
        ("frame", ["--at", "0,7.5"], 0, ""),
        ("frame", ["--frame", "0,10"], 0, ""),
        // The end itself is the last frame by any reading.
        ("frame", ["--at", "1"], 9, ""),
        ("frame", ["--at", "0.95"], 9, ""),
        ("frame", ["--frame", "9"], 9, ""),
        ("sheet", ["--count", "3"], 9, ""),
    ] {
        let r = run_json("past_the_end", &src, &[cmd, args[0], args[1]]);
        let shown = match cmd {
            "frame" => r["frame"].as_u64(),
            _ => r["frames"].as_array().unwrap().last().unwrap().as_u64(),
        };
        assert_eq!(shown, Some(frame), "{cmd} {args:?}");
        let n = notes(&r);
        if said.is_empty() {
            assert!(n.is_empty(), "{cmd} {args:?}: {n:?}");
        } else {
            assert_eq!(n.len(), 1, "{cmd} {args:?}: {n:?}");
            assert!(
                n[0].contains(said) && n[0].contains("frame 9, at 0.900 s"),
                "{n:?}"
            );
        }
    }
}

/// Run `psanim <args...>` with `--json` and return the exit code, the last
/// line of stdout parsed, and stderr (which must hold no panic).
fn run_raw(args: &[&std::ffi::OsStr]) -> (i32, serde_json::Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(args)
        .arg("--json")
        // `--audio`'s analyses (#192) are kept here, not in the user's cache.
        .env(
            "PSANIM_CACHE_DIR",
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cache"),
        )
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(!stderr.contains("panicked"), "{stderr}");
    let value = serde_json::from_str(stdout.lines().last().unwrap_or(""))
        .unwrap_or_else(|e| panic!("{e}: {stdout}\n{stderr}"));
    (out.status.code().unwrap_or(-1), value, stderr)
}

/// Write `source` to `<name>.ps` in the test directory.
fn movie(name: &str, source: &str) -> PathBuf {
    let ps = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}.ps"));
    std::fs::write(&ps, source).unwrap();
    ps
}

#[test]
fn bad_numbers_are_usage_errors_not_panics() {
    let ps = movie("bad_numbers", &format!("{HEAD}{SCENE}"));
    let usage = |args: &[&str]| {
        let mut all: Vec<&std::ffi::OsStr> = vec![args[0].as_ref(), ps.as_os_str()];
        all.extend(args[1..].iter().map(|a| std::ffi::OsStr::new(*a)));
        let (code, r, _) = run_raw(&all);
        assert_eq!(code, 2, "{args:?}: {r}");
        assert_eq!(r["ok"], false, "{args:?}: {r}");
        assert_eq!(r["error"]["kind"], "usage", "{args:?}: {r}");
    };
    for v in ["-1", "NaN", "inf", "1e300"] {
        usage(&["info", &format!("--max-seconds={v}")]);
    }
    usage(&["bench", "--count", "0"]);
    // A sensible value still works.
    let (code, r, _) = run_raw(&[
        "info".as_ref(),
        ps.as_os_str(),
        "--max-seconds=0.5".as_ref(),
    ]);
    assert_eq!((code, &r["ok"]), (0, &serde_json::json!(true)), "{r}");
}

/// `--param` reads a literal as a value, runs none of it, and calls a
/// malformed one a usage error (#75).
#[test]
fn param_literals_are_values_and_bad_ones_usage_errors() {
    let ps = movie(
        "param_literals",
        &format!(
            "/V null param type /arraytype ne {{ (V is not an array) raise }} if
             /S null param /sym ne {{ (S is not /sym) raise }} if
             /T null param (/tmp/a.png) ne {{ (T is not text) raise }} if
             {HEAD}{SCENE}"
        ),
    );
    let info = |params: &[&str]| {
        let mut all: Vec<&std::ffi::OsStr> = vec!["info".as_ref(), ps.as_os_str()];
        for p in params {
            all.push("--param".as_ref());
            all.push(p.as_ref());
        }
        run_raw(&all)
    };
    let good = ["V=[1 2 (x) /y]", "S=/sym", "T=(/tmp/a.png)"];
    let (code, r, _) = info(&good);
    assert_eq!((code, &r["ok"]), (0, &serde_json::json!(true)), "{r}");
    for bad in ["V=[1 {2}]", "V=[1 2", "V=[1] 2", "V=//x", "V=[ quit ]"] {
        let (code, r, _) = info(&[bad, good[1], good[2]]);
        assert_eq!(code, 2, "{bad}: {r}");
        assert_eq!(r["error"]["kind"], "usage", "{bad}: {r}");
        assert!(
            r["error"]["message"]
                .as_str()
                .unwrap()
                .starts_with("--param V: "),
            "{bad}: {r}"
        );
    }
}

/// `--text NAME=VALUE` sets a text signal for render, check and sheet,
/// over a `--signals` file's text column of the same name (#564).
#[test]
fn text_flag_and_csv_text_columns_reach_textsignal() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let ps = movie(
        "text_flag",
        &format!(
            "{HEAD}/scene {{ /title (none) textsignal print (|) print
                             /caption (none) textsignal print (;) print }} def"
        ),
    );
    let csv = dir.join("text_flag.csv");
    std::fs::write(
        &csv,
        "t,title$,caption$\n0,from the file,\"one, two\"\n0.5,,\"\"\n",
    )
    .unwrap();
    for (command, frames) in [
        ("render", &["--fps", "4"][..]),
        ("sheet", &["--fps", "4", "--frame", "0,1,2,3"][..]),
        ("check", &["--fps", "4"][..]),
    ] {
        let ext = if command == "render" { "gif" } else { "png" };
        let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg(command)
            .arg(&ps)
            .args(frames)
            .arg("--signals")
            .arg(&csv)
            .args(["--text", "title=Hello, world=1", "--json", "-o"])
            .arg(dir.join(format!("text_flag_{command}.{ext}")))
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout);
        let r: serde_json::Value = serde_json::from_str(text.lines().last().unwrap_or(""))
            .unwrap_or_else(|e| panic!("{command}: {e}: {text}"));
        assert_eq!(r["ok"], true, "{command}: {r}");
        let printed = r["printed"].as_str().unwrap();
        // The flag wins over the file's column; the file's other column
        // changes at 0.5 s to the empty text.
        assert!(
            printed.contains("Hello, world=1|one, two;Hello, world=1|one, two;")
                && printed.contains("Hello, world=1|;"),
            "{command}: {printed}"
        );
        assert!(!printed.contains("from the file"), "{command}: {printed}");
    }
    // Without a name, or without `=`, it is a usage error.
    for bad in ["=x", "title"] {
        let (code, r, _) = run_raw(&[
            "info".as_ref(),
            ps.as_os_str(),
            "--text".as_ref(),
            bad.as_ref(),
        ]);
        assert_eq!(
            (code, &r["error"]["kind"]),
            (2, &serde_json::json!("usage")),
            "{bad}: {r}"
        );
    }
}

#[test]
fn a_seam_of_a_one_frame_movie_shows_that_frame() {
    let ps = movie(
        "seam_one",
        &format!("<< /Size [64 48] /Duration 1 /FPS 1 >> animation\n{SCENE}"),
    );
    let png = ps.with_extension("png");
    let (code, r, _) = run_raw(&[
        "sheet".as_ref(),
        ps.as_os_str(),
        "--seam".as_ref(),
        "1".as_ref(),
        "-o".as_ref(),
        png.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["ok"], true, "{r}");
}

#[test]
fn a_shorter_render_into_a_png_directory_leaves_no_stale_frames() {
    let ps = movie("stale_frames", &format!("{HEAD}{SCENE}"));
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("stale_frames_out");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("notes.txt"), "kept").unwrap();
    let frames = |dir: &PathBuf| {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("frame_"))
            .collect();
        names.sort();
        names
    };
    for (duration, want) in [("2", 20), ("1", 10)] {
        let (code, r, _) = run_raw(&[
            "render".as_ref(),
            ps.as_os_str(),
            "--duration".as_ref(),
            duration.as_ref(),
            "-o".as_ref(),
            dir.as_os_str(),
        ]);
        assert_eq!(code, 0, "{r}");
        let names = frames(&dir);
        assert_eq!(names.len(), want, "{names:?}");
        assert_eq!(names.last().unwrap(), &format!("frame_{:05}.png", want - 1));
    }
    assert!(dir.join("notes.txt").exists(), "other files are left alone");
}

#[test]
fn catalog_entry_source_is_json_with_json() {
    let (code, r, _) = run_raw(&["catalog".as_ref(), "spinner".as_ref()]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["ok"], true);
    assert_eq!(r["name"], "spinner");
    assert!(r["source"].as_str().unwrap().starts_with("%!PS"), "{r}");
}

/// Whether ffmpeg, ffprobe and the two audio encoders `--audio` uses are
/// here. A test that needs them says so and passes without them.
fn have_audio_tools() -> bool {
    let ok = |tool: &str| {
        Command::new(tool)
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !ok("ffmpeg") || !ok("ffprobe") {
        return false;
    }
    let encoders = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    encoders.contains(" aac ") && encoders.contains("libopus")
}

/// A mono 48 kHz 16-bit WAV, `seconds` long, with a 10 ms 1 kHz click at
/// the start of every second.
fn click_wav(path: &std::path::Path, seconds: f64) {
    let rate = 48_000u32;
    let n = (seconds * rate as f64).round() as u32;
    let mut b = Vec::with_capacity(44 + 2 * n as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + 2 * n).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(2 * rate).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(2 * n).to_le_bytes());
    for i in 0..n {
        let in_second = i % rate;
        let v = if in_second < rate / 100 {
            let t = in_second as f64 / rate as f64;
            (20_000.0 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin()) as i16
        } else {
            0
        };
        b.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// The length of the file's video or audio stream, from ffprobe (WebM has
/// no stream duration, only a DURATION tag).
fn stream_seconds(file: &std::path::Path, kind: &str) -> f64 {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", kind])
        .args(["-show_entries", "stream=duration:stream_tags=DURATION"])
        .args(["-of", "default=noprint_wrappers=1"])
        .arg(file)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines() {
        if let Some(d) = line.strip_prefix("duration=")
            && let Ok(s) = d.parse::<f64>()
        {
            return s;
        }
        if let Some(d) = line.strip_prefix("TAG:DURATION=") {
            let p: Vec<f64> = d.split(':').map(|x| x.parse().unwrap()).collect();
            return p[0] * 3600.0 + p[1] * 60.0 + p[2];
        }
    }
    panic!("no {kind} stream duration in {}: {text}", file.display());
}

/// The times, in seconds, at which the file's audio goes from silence to a click.
fn click_onsets(file: &std::path::Path) -> Vec<f64> {
    click_onsets_apart(file, 0.5)
}

/// [`click_onsets`], counting a click only `apart` seconds after the last.
fn click_onsets_apart(file: &std::path::Path, apart: f64) -> Vec<f64> {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-map", "0:a", "-ac", "1", "-ar", "48000", "-f", "s16le", "-",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut onsets = Vec::new();
    let mut last_loud: Option<usize> = None;
    for (i, s) in out.stdout.as_chunks::<2>().0.iter().enumerate() {
        let v = i16::from_le_bytes(*s).unsigned_abs();
        if v > 3000 {
            if last_loud.is_none_or(|l| i - l > (apart * 48_000.0) as usize) {
                onsets.push(i as f64 / 48_000.0);
            }
            last_loud = Some(i);
        }
    }
    onsets
}

#[test]
fn render_audio_muxes_a_soundtrack_in_sync_with_the_frames() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let click = dir.join("click_5s.wav");
    click_wav(&click, 5.3);
    // A frame of white on every whole second, black otherwise.
    let ps = movie(
        "flash",
        "<< /Size [64 48] /Duration 3 /FPS 30 >> animation\n\
         /scene { globaltime 30 mul round cvi 30 mod 0 eq { 1 } { 0 } ifelse setgray 0 0 64 48 rectfill } def",
    );
    let frame = 1.0 / 30.0;
    let render = |out: &str, extra: &[&str]| {
        let out = dir.join(out);
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "render".as_ref(),
            ps.as_os_str(),
            "--audio".as_ref(),
            click.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ];
        args.extend(extra.iter().map(std::ffi::OsStr::new));
        let (code, r, _) = run_raw(&args);
        assert_eq!(code, 0, "{r}");
        (out, r)
    };
    // The whole movie: the 5.3 s track is cut to 3 s; clicks at 0, 1, 2.
    // A range that starts off the second: the track starts at 0.4 s too, so
    // the clicks of seconds 1 and 2 land 0.6 s and 1.6 s into the file.
    for (name, extra, seconds, want) in [
        ("flash.mp4", &[][..], 3.0, &[0.0, 1.0, 2.0][..]),
        ("flash.webm", &[][..], 3.0, &[0.0, 1.0, 2.0][..]),
        (
            "flash_range.mp4",
            &["--from", "0.4", "--to", "2.5"][..],
            2.1,
            &[0.6, 1.6][..],
        ),
        (
            "flash_range.webm",
            &["--from", "0.4", "--to", "2.5"][..],
            2.1,
            &[0.6, 1.6][..],
        ),
        // ProRes with PCM, FFV1 with FLAC (#24).
        (
            "flash.mov",
            &["--format", "prores"][..],
            3.0,
            &[0.0, 1.0, 2.0][..],
        ),
        (
            "flash.mkv",
            &["--format", "ffv1"][..],
            3.0,
            &[0.0, 1.0, 2.0][..],
        ),
    ] {
        let (out, r) = render(name, extra);
        assert_eq!(r["audio"]["cut"], true, "{r}");
        let codec = match name.rsplit('.').next() {
            Some("mp4") => "aac",
            Some("webm") => "opus",
            Some("mov") => "pcm_s16le",
            _ => "flac",
        };
        assert_eq!(r["audio"]["codec"], codec);
        let (v, a) = (stream_seconds(&out, "v:0"), stream_seconds(&out, "a:0"));
        assert!((v - seconds).abs() < frame, "{name}: video {v}");
        assert!((a - v).abs() < frame, "{name}: audio {a} vs video {v}");
        let got = click_onsets(&out);
        assert_eq!(got.len(), want.len(), "{name}: clicks at {got:?}");
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < frame, "{name}: click at {g}, want {w}");
        }
    }
    // A short track is padded with silence to the movie's length; an
    // offset delays it.
    let short = dir.join("click_1s.wav");
    click_wav(&short, 1.5);
    let out = dir.join("flash_short.mp4");
    let (code, r, _) = run_raw(&[
        "render".as_ref(),
        ps.as_os_str(),
        "--audio".as_ref(),
        short.as_os_str(),
        "--audio-offset".as_ref(),
        "1".as_ref(),
        "-o".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["audio"]["cut"], false, "{r}");
    assert!((stream_seconds(&out, "a:0") - 3.0).abs() < frame);
    // A range that starts after the track has ended: all silence, still
    // as long as the video (and ffmpeg still finishes).
    let late = dir.join("flash_late.webm");
    let (code, r, _) = run_raw(&[
        "render".as_ref(),
        ps.as_os_str(),
        "--audio".as_ref(),
        short.as_os_str(),
        "--from".as_ref(),
        "2".as_ref(),
        "--to".as_ref(),
        "3".as_ref(),
        "-o".as_ref(),
        late.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    assert!((stream_seconds(&late, "a:0") - 1.0).abs() < frame, "{r}");
    assert!(click_onsets(&late).is_empty());
    // A container whose audio starts at 2 s on its own clock: times count
    // from the first sample, so --from 1.4 skips 1.4 s of sound.
    let shifted = dir.join("click_at_2.mka");
    let made = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-itsoffset", "2", "-i"])
        .arg(&click)
        .args(["-c:a", "pcm_s16le"])
        .arg(&shifted)
        .status()
        .unwrap();
    assert!(made.success());
    let shifted_out = dir.join("flash_shifted.mp4");
    let (code, r, _) = run_raw(&[
        "render".as_ref(),
        ps.as_os_str(),
        "--audio".as_ref(),
        shifted.as_os_str(),
        "--from".as_ref(),
        "1.4".as_ref(),
        "-o".as_ref(),
        shifted_out.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    assert!(
        (r["audio"]["source_seconds"].as_f64().unwrap() - 5.3).abs() < 0.01,
        "{r}"
    );
    let got = click_onsets(&shifted_out);
    assert!(got.len() == 1 && (got[0] - 0.6).abs() < frame, "{got:?}");
    let got = click_onsets(&out);
    assert!(
        got.len() == 2 && (got[0] - 1.0).abs() < frame && (got[1] - 2.0).abs() < frame,
        "{got:?}"
    );
}

/// An MP4 with sound ends, with its sound as it was, for sounds that kept
/// ffmpeg 9.1's AAC encoder busy for ever (#733): each starts after
/// silence. With the `twoloop` coder the two tones hung, and the sound
/// that differs side to side; with 9.1's default coder and rate, the
/// tones and the noise. CI's macOS and Windows jobs have 9.1.
#[test]
fn an_mp4_ends_for_sounds_that_start_after_silence() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let ps = movie(
        "after_silence",
        "<< /Size [64 48] /Duration 1.5 /FPS 30 >> animation /scene { } def",
    );
    let sine = |hz: f64, i: usize| (std::f64::consts::TAU * hz * i as f64 / 48_000.0).sin();
    // Noise, the same on every run (xorshift64).
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let noise: Vec<f64> = (0..48_000)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed as f64 / u64::MAX as f64 * 2.0 - 1.0
        })
        .collect();
    let both = |i: usize| vec![0.95 * sine(1000.0, i), 0.95 * sine(220.0, i).signum()];
    type Sound<'a> = &'a dyn Fn(usize) -> Vec<f64>;
    for (name, offset, sound) in [
        ("tone", 0.25, &(|i| vec![0.12 * sine(1000.0, i)]) as Sound),
        ("low", 0.25, &|i| vec![0.9 * sine(220.0, i)]),
        ("sides", 0.4, &both),
        ("noise", 0.25, &|i| vec![0.5 * noise[i]]),
    ] {
        let channels = sound(0).len();
        let mut raw = Vec::new();
        for i in 0..48_000 {
            for v in sound(i) {
                raw.extend_from_slice(&((v * 32767.0).round() as i16).to_le_bytes());
            }
        }
        // A WAV of `raw`: 16-bit PCM at 48 kHz.
        let mut wav = b"RIFF".to_vec();
        wav.extend_from_slice(&(36 + raw.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0");
        wav.extend_from_slice(&(channels as u16).to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&(96_000 * channels as u32).to_le_bytes());
        wav.extend_from_slice(&(2 * channels as u16).to_le_bytes());
        wav.extend_from_slice(b"\x10\0data");
        wav.extend_from_slice(&(raw.len() as u32).to_le_bytes());
        wav.extend_from_slice(&raw);
        let track = dir.join(format!("after_silence_{name}.wav"));
        std::fs::write(&track, wav).unwrap();
        let out = dir.join(format!("after_silence_{name}.mp4"));
        let offset_arg = offset.to_string();
        let (code, r, _) = run_raw(&[
            "render".as_ref(),
            ps.as_os_str(),
            "--audio".as_ref(),
            track.as_os_str(),
            "--audio-offset".as_ref(),
            offset_arg.as_ref(),
            "-o".as_ref(),
            out.as_os_str(),
        ]);
        assert_eq!(code, 0, "{name}: {r}");
        assert_eq!(r["audio"]["codec"], "aac", "{name}: {r}");
        // The film's sound, with the channels the file had.
        let decoded = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args(["-map", "0:a", "-f", "s16le", "-"])
            .output()
            .unwrap();
        assert!(decoded.status.success(), "{name}");
        let got: Vec<f64> = (decoded.stdout.as_chunks::<2>().0.iter())
            .map(|s| f64::from(i16::from_le_bytes(*s)) / 32767.0)
            .collect();
        let seconds = got.len() as f64 / channels as f64 / 48_000.0;
        assert!((seconds - 1.5).abs() < 0.05, "{name}: {seconds} s");
        let start = (offset * 48_000.0) as usize;
        for c in 0..channels {
            // The level of what plays, away from its ends, and the silence.
            let rms = |from: usize, to: usize, at: &dyn Fn(usize) -> f64| {
                let sum: f64 = (from..to).map(|i| at(i) * at(i)).sum();
                (sum / (to - from) as f64).sqrt()
            };
            let played = |i: usize| got[i * channels + c];
            let level = rms(start + 9_600, start + 38_400, &played);
            let want = rms(9_600, 38_400, &|i| sound(i)[c]);
            let db = 20.0 * (level / want).log10();
            assert!(db.abs() < 0.5, "{name}, channel {c}: {db} dB off");
            let before = rms(0, start - 4_800, &played);
            assert!(before < 0.01, "{name}, channel {c}: {before} in silence");
        }
    }
}

/// A simulation at 60 ticks a second, filmed at 30, that clicks every
/// 0.75 s (ticks 0, 45, 90, 135), each panned as `pan` says.
fn clicking(name: &str, extra: &str) -> PathBuf {
    movie(
        name,
        &format!(
            "<< /Size [64 48] /Duration 3 /FPS 30 /StepRate 60 >> animation\n\
             /n 0 def\n\
             /step {{ n 45 mod 0 eq {{ {extra} }} if /n n 1 add def }} def\n\
             /scene {{ 0 0 64 48 rectfill }} def"
        ),
    )
}

#[test]
fn render_mixes_the_sounds_a_step_makes_once_each_where_they_play() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let ps = clicking("clicks", "/click sound");
    let render = |out: &str, extra: &[&str]| {
        let out = dir.join(out);
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "render".as_ref(),
            ps.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ];
        args.extend(extra.iter().map(std::ffi::OsStr::new));
        let (code, r, _) = run_raw(&args);
        assert_eq!(code, 0, "{r}");
        (out, r)
    };
    // Tick k is first shown by the frame at or after (k + 1) / 60; each
    // click plays a frame interval after its tick (never before that
    // frame): 1/30 s after 0, 0.75, 1.5 and 2.25. From 1.0 s the tick at
    // 0.75 runs only to catch up and is left out; the rest play where they
    // play in the whole film.
    let tol = 0.008;
    for (name, extra, want, catchup) in [
        ("clicks.mp4", &[][..], &[0.0, 0.75, 1.5, 2.25][..], 0),
        ("clicks.webm", &[][..], &[0.0, 0.75, 1.5, 2.25][..], 0),
        // ProRes takes the mix as PCM, FFV1 as FLAC (#24).
        (
            "clicks.mov",
            &["--format", "prores"][..],
            &[0.0, 0.75, 1.5, 2.25][..],
            0,
        ),
        (
            "clicks.4444.mov",
            &["--format", "prores4444"][..],
            &[0.0, 0.75, 1.5, 2.25][..],
            0,
        ),
        (
            "clicks.mkv",
            &["--format", "ffv1"][..],
            &[0.0, 0.75, 1.5, 2.25][..],
            0,
        ),
        ("clicks_from.mp4", &["--from", "1"][..], &[0.5, 1.25][..], 2),
    ] {
        let (out, r) = render(name, extra);
        assert_eq!(r["audio"], serde_json::Value::Null, "{r}");
        assert_eq!(r["sounds"]["mixed"], true, "{r}");
        assert_eq!(r["sounds"]["count"], want.len(), "{r}");
        assert_eq!(r["sounds"]["names"]["click"], want.len(), "{r}");
        assert_eq!(r["sounds"]["catchup"], catchup, "{r}");
        let (v, a) = (stream_seconds(&out, "v:0"), stream_seconds(&out, "a:0"));
        assert!((a - v).abs() < 1.0 / 30.0, "{name}: audio {a} vs video {v}");
        let got = click_onsets(&out);
        assert_eq!(got.len(), want.len(), "{name}: clicks at {got:?}");
        for (g, w) in got.iter().zip(want) {
            let w = w + 1.0 / 30.0;
            assert!((g - w).abs() < tol, "{name}: click at {g}, want {w}");
        }
    }
    // A persistent movie's tick paints the frame at its own time: the
    // sound plays on that frame.
    let persist = movie(
        "clicks_persist",
        "<< /Size [64 48] /Duration 3 /FPS 30 /Persist true >> animation\n\
         /scene { stepnow 45 mod 20 eq { /click sound } if 0 0 64 48 rectfill } def",
    );
    let out = dir.join("clicks_persist.mp4");
    let (code, r, _) = run_raw(&[
        "render".as_ref(),
        persist.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    let got = click_onsets(&out);
    let want = [20.0 / 30.0, 65.0 / 30.0];
    assert_eq!(got.len(), 2, "{got:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < tol, "persistent: click at {g}, want {w}");
    }
    // Over a soundtrack: the clicks of both, in one track.
    let track = dir.join("click_mix.wav");
    click_wav(&track, 3.0);
    let ps = clicking("clicks_late", "n 0 gt { /click sound } if");
    let out = dir.join("clicks_over.mp4");
    let (code, r, _) = run_raw(&[
        "render".as_ref(),
        ps.as_os_str(),
        "--audio".as_ref(),
        track.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["audio"]["codec"], "aac", "{r}");
    assert_eq!(r["sounds"]["count"], 3, "{r}");
    // The mono soundtrack is on both sides at its own level (its clicks
    // peak at 20000 / 32768), not 3 dB down as ffmpeg's upmix would have it.
    let pcm = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&out)
        .args(["-t", "0.1", "-f", "f32le", "-ac", "2", "-"])
        .output()
        .unwrap()
        .stdout;
    let peak = pcm
        .as_chunks::<4>()
        .0
        .iter()
        .fold(0f32, |m, b| m.max(f32::from_le_bytes(*b).abs()));
    assert!(
        (peak - 0.61).abs() < 0.06,
        "the soundtrack's click peaks at {peak}"
    );
    let got = click_onsets_apart(&out, 0.1);
    let want = [
        0.0,
        0.75 + 1.0 / 30.0,
        1.0,
        1.5 + 1.0 / 30.0,
        2.0,
        2.25 + 1.0 / 30.0,
    ];
    assert_eq!(got.len(), want.len(), "over the soundtrack: {got:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < tol, "over the soundtrack: {g}, want {w}");
    }
}

/// A video's colour tags, as ffprobe says them: space, primaries,
/// transfer.
fn colour_tags(out: &std::path::Path) -> String {
    let o = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries"])
        .args([
            "stream=color_space,color_primaries,color_transfer",
            "-of",
            "compact=p=0:nk=1",
        ])
        .arg(out)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// An MP4 and a ProRes say BT.709 for the primaries and the transfer too,
/// not only the colour space (#576), also after the sounds are added to
/// the finished video by a copy. A WebM says the same primaries and
/// transfer, and the BT.601 matrix its pixels are made with (#629).
#[test]
fn videos_are_colour_tagged() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let silent = movie("tagged", &format!("{HEAD}{SCENE}"));
    let sounding = clicking("tagged_clicks", "/click sound");
    let webm = "smpte170m|bt709|bt709";
    for (ps, name, extra, mixed, want) in [
        (&silent, "tagged.mp4", &[][..], false, "bt709|bt709|bt709"),
        (
            &sounding,
            "tagged_mixed.mp4",
            &[][..],
            true,
            "bt709|bt709|bt709",
        ),
        (
            &silent,
            "tagged.mov",
            &["--format", "prores"][..],
            false,
            "bt709|bt709|bt709",
        ),
        (
            &sounding,
            "tagged_mixed.mov",
            &["--format", "prores4444"][..],
            true,
            "bt709|bt709|bt709",
        ),
        (&silent, "tagged.webm", &[][..], false, webm),
        (&sounding, "tagged_mixed.webm", &[][..], true, webm),
        (
            &silent,
            "tagged_alpha.webm",
            &["--format", "webm-alpha"][..],
            false,
            webm,
        ),
    ] {
        let out = dir.join(name);
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "render".as_ref(),
            ps.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ];
        args.extend(extra.iter().map(std::ffi::OsStr::new));
        let (code, r, _) = run_raw(&args);
        assert_eq!(code, 0, "{r}");
        assert_eq!(
            r["sounds"]["mixed"].as_bool().unwrap_or(false),
            mixed,
            "{r}"
        );
        assert_eq!(colour_tags(&out), want, "{name}");
    }
}

/// A WebM's pixels are what its tags say (#629): pure red comes out of the
/// encoder as BT.601's luma (81 in limited range), not BT.709's (63).
#[test]
fn webm_pixels_are_bt601() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let ps = movie(
        "red_webm",
        "<< /Size [64 48] /Duration 0.2 /FPS 10 /Background [1 0 0] >> animation\n\
         /scene { } def",
    );
    let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("red.webm");
    let (code, r, _) = run_raw(&[
        "render".as_ref(),
        ps.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    let o = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&out)
        .args([
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "yuv420p",
            "-",
        ])
        .output()
        .unwrap();
    let luma = o.stdout.first().copied().unwrap_or(0);
    assert!((79..=83).contains(&luma), "red's luma is {luma}");
}

/// Whether ffmpeg is here with the encoders an MP4 and ProRes need. On CI
/// they must be: a test that skipped there would pin nothing.
fn have_video_tools() -> bool {
    let encoders = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let have = encoders.contains(" libx264 ") && encoders.contains(" prores_ks ");
    assert!(
        have || std::env::var_os("CI").is_none(),
        "CI has no ffmpeg with libx264 and prores_ks"
    );
    have
}

/// An MP4's and a ProRes's pixels are BT.709's, as tagged (#631): pure red
/// and pure green decode to BT.709's limited-range Y, U and V, not
/// BT.601's (red: Y 63 U 102 V 240, not 81 90 240; green: 173 42 26, not
/// 145 54 34). The conversion is said in the filter chain, so an ffmpeg
/// whose own would be BT.601 is caught here rather than in a film.
#[test]
fn mp4_and_prores_pixels_are_bt709() {
    if !have_video_tools() {
        eprintln!("skipped: needs ffmpeg with libx264 and prores_ks");
        return;
    }
    // Left half red, right half green.
    let ps = movie(
        "red_green",
        "<< /Size [64 48] /Duration 0.2 /FPS 10 /Background [1 0 0] >> animation\n\
         /scene { 0 1 0 setrgbcolor 32 0 32 48 rectfill } def",
    );
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    for (name, extra) in [
        ("red_green.mp4", &[][..]),
        ("red_green.mov", &["--format", "prores"][..]),
        ("red_green_4444.mov", &["--format", "prores4444"][..]),
    ] {
        let out = dir.join(name);
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "render".as_ref(),
            ps.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ];
        args.extend(extra.iter().map(std::ffi::OsStr::new));
        let (code, r, _) = run_raw(&args);
        assert_eq!(code, 0, "{r}");
        // The first frame as 8-bit planar 4:4:4: a change of layout and
        // depth only, which keeps the file's matrix.
        let o = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&out)
            .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "yuv444p"])
            .arg("-")
            .output()
            .unwrap();
        let (w, h) = (64, 48);
        assert_eq!(o.stdout.len(), 3 * w * h, "{name}");
        let at =
            |x: usize, y: usize| [0, 1, 2].map(|plane| o.stdout[plane * w * h + y * w + x] as i32);
        for (what, x, want) in [("red", 8, [63, 102, 240]), ("green", 56, [173, 42, 26])] {
            let got = at(x, h / 2);
            assert!(
                got.iter().zip(want).all(|(g, w)| (g - w).abs() <= 3),
                "{name}: {what} decodes to Y U V {got:?}, not BT.709's {want:?}"
            );
        }
    }
}

/// `render --no-sounds` leaves the movie's sounds out (#576): the file is
/// the one a movie that makes no sound gives, with only `--audio` if
/// any, and a name no voice has is no error; `"sounds"` still counts them.
#[test]
fn no_sounds_leaves_the_sounds_out() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let boing = clicking("no_sounds_boing", "/boing sound");
    let silent = clicking("no_sounds_silent", "");
    let track = dir.join("no_sounds.wav");
    click_wav(&track, 3.0);
    for (case, extra) in [("plain", &[][..]), ("audio", &["--audio", ""][..])] {
        let render = |ps: &std::path::Path, out: &str, flags: &[&str]| {
            let out = dir.join(out);
            let mut args: Vec<&std::ffi::OsStr> = vec![
                "render".as_ref(),
                ps.as_os_str(),
                "-o".as_ref(),
                out.as_os_str(),
            ];
            for f in extra.iter().chain(flags) {
                args.push(if f.is_empty() {
                    track.as_os_str()
                } else {
                    std::ffi::OsStr::new(*f)
                });
            }
            let (code, r, stderr) = run_raw(&args);
            assert_eq!(code, 0, "{case}: {r}");
            assert!(!stderr.contains("warning"), "{case}: {stderr}");
            (std::fs::read(&out).unwrap(), r)
        };
        let (muted, r) = render(&boing, &format!("no_sounds_{case}.mp4"), &["--no-sounds"]);
        assert_eq!(r["sounds"]["count"], 4, "{case}: {r}");
        assert_eq!(r["sounds"]["names"]["boing"], 4, "{case}: {r}");
        assert_eq!(r["sounds"]["mixed"], false, "{case}: {r}");
        let (quiet, q) = render(&silent, &format!("no_sounds_{case}_silent.mp4"), &[]);
        assert_eq!(q["sounds"], serde_json::Value::Null, "{case}: {q}");
        assert_eq!(r["audio"], q["audio"], "{case}");
        assert!(muted == quiet, "{case}: the files differ");
    }
}

#[test]
fn a_sound_no_voice_makes_fails_the_render_and_writes_nothing() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let ps = clicking("boing", "/boing sound");
    // `check` says so first.
    let (code, r, _) = run_raw(&["check".as_ref(), ps.as_os_str()]);
    assert_eq!(code, 0, "{r}");
    let warned = r["warnings"].to_string();
    assert!(warned.contains("/boing") && warned.contains("/thud"), "{r}");
    if !have_audio_tools() {
        eprintln!("skipped the render: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let out = dir.join("boing.mp4");
    std::fs::write(&out, b"before").unwrap();
    let (code, r, _) = run_raw(&[
        "render".as_ref(),
        ps.as_os_str(),
        "-o".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(code, 1, "{r}");
    assert_eq!(
        (&r["error"]["kind"], &r["error"]["frame"]),
        (&"sound".into(), &1.into()),
        "{r}"
    );
    assert!(r["error"]["message"].to_string().contains("/boing"), "{r}");
    assert_eq!(std::fs::read(&out).unwrap(), b"before");
    // A GIF has no sound: the frames are written, with a warning.
    let gif = dir.join("clicks.gif");
    let ps = clicking("clicks_gif", "/click sound");
    let (code, r, stderr) = run_raw(&[
        "render".as_ref(),
        ps.as_os_str(),
        "-o".as_ref(),
        gif.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["sounds"]["mixed"], false, "{r}");
    assert!(
        stderr.contains("4 sounds") && stderr.contains("no sound"),
        "{stderr}"
    );
}

#[test]
fn voice_writes_a_voice_to_a_wav() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let out = dir.join("voice_tone.wav");
    let (code, r, _) = run_raw(&[
        "voice".as_ref(),
        "tone".as_ref(),
        "--opts".as_ref(),
        r#"{"Pitch": 330, "Length": 0.25}"#.as_ref(),
        "--rate".as_ref(),
        "44100".as_ref(),
        "-o".as_ref(),
        out.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["rate"], 44_100);
    let want =
        psanim::voice::render_json("tone", r#"{"Pitch": 330, "Length": 0.25}"#, 44_100).unwrap();
    assert_eq!(r["samples"], want.len());
    let wav = std::fs::read(&out).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    let data: Vec<f32> = wav[58..]
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    assert_eq!(data, want);
    // No name: the voices.
    let (code, r, _) = run_raw(&["voice".as_ref()]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(
        r["voices"].as_array().unwrap().len(),
        psanim::voice::VOICES.len()
    );
    // A name no voice has, or a bad option, is a usage error.
    for args in [
        &["voice", "boing"][..],
        &["voice", "tone", "--opts", r#"{"Pitch": 5}"#],
    ] {
        let a: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
        let (code, r, _) = run_raw(&a);
        assert_eq!(code, 2, "{args:?}: {r}");
    }
}

/// #738: a note, on stderr and in `--json`, and the film all the same.
#[test]
fn render_notes_a_song_of_another_length() {
    if !have_audio_tools() {
        eprintln!("skipped: no ffmpeg with aac and libopus");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let track = dir.join("click_of_length.wav");
    click_wav(&track, 3.0);
    for (duration, says) in [
        ("5", Some("the last 2.00 s")),
        // Shorter than the last click, at 2 s: only silence is cut by "2.5".
        ("1.5", Some("cuts the song's last 1.50 s")),
        ("2.5", None),
        ("3", None),
    ] {
        let ps = movie(
            &format!("length_{duration}"),
            &format!("<< /Size [64 48] /Duration {duration} /FPS 10 >> animation {SCENE}"),
        );
        let out = dir.join(format!("length_{duration}.mp4"));
        let (code, r, stderr) = run_raw(&[
            "render".as_ref(),
            ps.as_os_str(),
            "--audio".as_ref(),
            track.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ]);
        assert_eq!(code, 0, "{r}{stderr}");
        let notes = r["notes"].as_array().unwrap();
        assert_eq!(notes.len(), usize::from(says.is_some()), "{r}");
        if let Some(says) = says {
            assert!(notes[0].as_str().unwrap().contains(says), "{r}");
            assert!(stderr.contains(says), "{stderr}");
        }
    }
    // A length is suggested only if a film can have it (#828).
    let short = dir.join("click_of_no_length.wav");
    let ps = movie(
        "length_of_a_sample",
        &format!("<< /Size [64 48] /Duration 2 /FPS 10 >> animation {SCENE}"),
    );
    for (seconds, suggested) in [(0.0001, false), (0.5, true)] {
        click_wav(&short, seconds);
        let out = dir.join("length_of_a_sample.mp4");
        let (code, r, _) = run_raw(&[
            "render".as_ref(),
            ps.as_os_str(),
            "--audio".as_ref(),
            short.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ]);
        assert_eq!(code, 0, "{r}");
        let note = r["notes"][0].as_str().unwrap();
        assert!(note.contains("have no sound from it"), "{note}");
        assert_eq!(note.contains("/Duration to 0.50"), suggested, "{note}");
        assert_eq!(note.contains("/Duration"), suggested, "{note}");
    }
}

#[test]
fn render_audio_warns_for_png_frames_and_rejects_bad_flags() {
    let ps = movie("audio_flags", &format!("{HEAD}{SCENE}"));
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let missing = dir.join("no_such_track.wav");
    let png_dir = dir.join("audio_flags_frames");
    let (code, r, _) = run_raw(&[
        "render".as_ref(),
        ps.as_os_str(),
        "--audio".as_ref(),
        missing.as_os_str(),
        "-o".as_ref(),
        png_dir.as_os_str(),
    ]);
    assert_eq!(
        (code, &r["error"]["kind"]),
        (2, &serde_json::json!("usage")),
        "{r}"
    );
    for bad in ["NaN", "inf"] {
        let (code, r, _) = run_raw(&[
            "render".as_ref(),
            ps.as_os_str(),
            "--audio".as_ref(),
            ps.as_os_str(),
            "--audio-offset".as_ref(),
            bad.as_ref(),
            "-o".as_ref(),
            png_dir.as_os_str(),
        ]);
        assert_eq!(code, 2, "{bad}: {r}");
    }
    // A PNG sequence has no sound: a warning, and the frames anyway.
    let track = dir.join("click_for_png.wav");
    click_wav(&track, 1.0);
    let (code, r, stderr) = run_raw(&[
        "render".as_ref(),
        ps.as_os_str(),
        "--audio".as_ref(),
        track.as_os_str(),
        "-o".as_ref(),
        png_dir.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    assert!(r["audio"].is_null(), "{r}");
    assert!(stderr.contains("--audio is not muxed"), "{stderr}");
}

/// Every command that prints to stdout stops quietly when its reader has
/// gone away (#243): no panic, nothing on stderr, status 141. The read end
/// is closed before the run starts, so every write meets EPIPE.
///
/// The pipe is made in the child, between fork and exec, and its read end
/// closed there (#594). Made here, in a test process whose other tests
/// spawn children on other threads, the read end can leak into one of
/// those children (on macOS `std::io::pipe` sets close-on-exec only after
/// `pipe`), which then holds the pipe open: `--help` fits the pipe's
/// buffer, so the write succeeds and the run exits 0.
#[cfg(unix)]
#[test]
fn a_closed_stdout_ends_the_run_quietly() {
    use std::os::unix::process::CommandExt;
    let ps = movie("closed_stdout", &format!("{HEAD}{SCENE}"));
    let ps = ps.to_str().unwrap();
    let runs: [&[&str]; 10] = [
        &["--help"],
        &["--version"],
        &["api"],
        &["api", "--json"],
        &["api", "pkmotion"],
        &["catalog"],
        &["info", ps],
        &["info", ps, "--json"],
        &["check", ps, "--count", "2"],
        &["check", ps, "--count", "2", "--json"],
    ];
    for args in runs {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_psanim"));
        cmd.args(args).stdout(std::process::Stdio::null());
        // SAFETY: between fork and exec the closure calls only `pipe`,
        // `close` and `dup2`, which are async-signal-safe, and allocates
        // nothing. Stdout (fd 1) is already set up, so `pipe` returns two
        // other descriptors.
        unsafe {
            cmd.pre_exec(|| {
                let mut fds = [0; 2];
                if libc::pipe(fds.as_mut_ptr()) != 0
                    || libc::close(fds[0]) != 0
                    || libc::dup2(fds[1], 1) != 1
                    || libc::close(fds[1]) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let out = cmd.output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(stderr, "", "psanim {args:?}");
        assert_eq!(out.status.code(), Some(141), "psanim {args:?}");
    }
}

/// `psanim --help | head -1` prints the first line and nothing on stderr.
#[cfg(unix)]
#[test]
fn help_piped_into_head_is_quiet() {
    let out = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "'{}' --help | head -1",
            env!("CARGO_BIN_EXE_psanim")
        ))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stderr), "");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "psanim: programmable animation in PostScript\n"
    );
}

/// `psanim api NAME --json` prints what `psanim api NAME` explains, not the
/// whole vocabulary (#239), in the full listing's shape: an array.
#[test]
fn api_json_filters_to_the_named_word() {
    let api = |args: &[&str]| {
        let args: Vec<&std::ffi::OsStr> = std::iter::once("api")
            .chain(args.iter().copied())
            .map(std::ffi::OsStr::new)
            .collect();
        run_raw(&args)
    };
    let (code, all, _) = api(&[]);
    assert_eq!(code, 0);
    let all = all.as_array().unwrap().clone();
    assert!(all.len() > 100, "the whole vocabulary: {}", all.len());

    for word in ["tween", "/tween"] {
        let (code, one, _) = api(&[word]);
        assert_eq!(code, 0, "{one}");
        let want: Vec<_> = all.iter().filter(|e| e["name"] == "tween").collect();
        assert_eq!(one.as_array().unwrap().iter().collect::<Vec<_>>(), want);
    }

    let (code, lib, _) = api(&["pkmotion"]);
    assert_eq!(code, 0, "{lib}");
    let want: Vec<_> = all.iter().filter(|e| e["category"] == "pkmotion").collect();
    assert!(!want.is_empty());
    assert_eq!(lib.as_array().unwrap().iter().collect::<Vec<_>>(), want);

    let (code, scene, _) = api(&["scene"]);
    assert_eq!(code, 0, "{scene}");
    assert_eq!(scene[0]["name"], "scene", "{scene}");
    assert_eq!(scene[0]["category"], "program", "{scene}");
    assert_eq!(scene.as_array().unwrap().len(), 1);

    let (code, motion, _) = api(&["fade"]);
    assert_eq!(code, 0, "{motion}");
    assert_eq!(motion[0]["category"], "motion", "{motion}");
    assert_eq!(motion[0]["kind"], "entrance", "{motion}");
    assert_eq!(motion.as_array().unwrap().len(), 1);

    let (code, libs, _) = api(&["--libs"]);
    assert_eq!(code, 0, "{libs}");
    assert!(
        libs.as_array()
            .unwrap()
            .iter()
            .any(|l| l["name"] == "pkmotion"),
        "{libs}"
    );

    let (code, err, _) = api(&["nosuchword"]);
    assert_eq!(code, 2, "{err}");
    assert_eq!(err["ok"], false, "{err}");
}

/// `bench --from/--to` times only frames in the range (#84). A movie that
/// is not pure reaches the range first, timed apart, and skips the pass on
/// all threads, which would replay everything before it.
#[test]
fn bench_times_only_the_range() {
    let bench = |name: &str, source: String, args: &[&str]| {
        let ps = movie(name, &source);
        let mut all: Vec<&std::ffi::OsStr> = vec!["bench".as_ref(), ps.as_os_str()];
        all.extend(args.iter().map(|a| std::ffi::OsStr::new(*a)));
        run_raw(&all)
    };
    // 1 s at 10 fps: frames 0 to 9; 0.3 s to 0.7 s is frames 3 to 6.
    let pure = format!("{HEAD}{SCENE}");
    let (code, r, _) = bench("bench_whole", pure.clone(), &[]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(
        (r["first_frame"].as_u64(), r["last_frame"].as_u64()),
        (Some(0), Some(9)),
        "{r}"
    );
    assert_eq!(r["frames_timed"], 10, "{r}");
    let (code, r, _) = bench(
        "bench_pure",
        pure.clone(),
        &["--from", "0.3", "--to", "0.7"],
    );
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["mode"], "pure", "{r}");
    assert_eq!(
        (r["first_frame"].as_u64(), r["last_frame"].as_u64()),
        (Some(3), Some(6)),
        "{r}"
    );
    assert_eq!(r["frames_timed"], 4, "{r}");
    assert!(r["catch_up_ms"].is_null(), "{r}");
    assert!(r["parallel_fps"].is_number(), "{r}");

    let stateful = format!("{HEAD}/step {{ }} def\n{SCENE}");
    let (code, r, _) = bench(
        "bench_stateful",
        stateful.clone(),
        &["--from", "0.5", "--count", "3"],
    );
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["mode"], "stateful", "{r}");
    assert_eq!(
        (r["first_frame"].as_u64(), r["last_frame"].as_u64()),
        (Some(5), Some(7)),
        "{r}"
    );
    assert!(r["catch_up_ms"].is_number(), "{r}");
    assert!(r["parallel_fps"].is_null() && r["speedup"].is_null(), "{r}");

    // From frame 0 nothing changes: no catch-up, and the pass still runs.
    let (code, r, _) = bench("bench_stateful_0", stateful, &["--count", "3"]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(
        (r["first_frame"].as_u64(), r["last_frame"].as_u64()),
        (Some(0), Some(2)),
        "{r}"
    );
    assert!(
        r["catch_up_ms"].is_null() && r["parallel_fps"].is_number(),
        "{r}"
    );

    let (code, r, _) = bench("bench_empty", pure, &["--from", "5"]);
    assert_eq!(code, 2, "{r}");
    assert_eq!(r["ok"], false, "{r}");
}

#[test]
fn check_names_the_procedure_that_left_an_operand() {
    let result = run_json(
        "check_stackleft",
        &format!("{HEAD}/label {{ 7 }} def /drawall {{ label }} def /scene {{ drawall }} def"),
        &["check", "--count", "2"],
    );
    assert_eq!(result["error"]["kind"], "stackleft");
    assert_eq!(
        result["error"]["message"],
        "`scene` left 1 operand on the stack; `label` returned with 1 more operand than it was called with (called from `drawall`)"
    );
    assert_eq!(result["error"]["stack"], serde_json::json!(["7"]));
}

/// `render --poster` and `--contact-sheet` write the bytes `frame` and
/// `sheet` would, for a movie of each mode (#403).
#[test]
fn render_writes_the_poster_and_sheet_frame_and_sheet_would() {
    let movies = [
        (
            "still_pure",
            "<< /Size [64 48] /Duration 2 /FPS 10 >> animation
/scene { 1 0 0 setrgbcolor now 20 mul 10 20 20 rectfill } def"
                .to_string(),
        ),
        (
            "still_stateful",
            "<< /Size [64 48] /Duration 2 /FPS 10 >> animation
/x 0 def /v 1 def
/step { /x x v add def x 50 gt x 0 lt or { /v v neg def } if } def
/scene { 0 0 1 setrgbcolor x 14 20 20 rectfill } def"
                .to_string(),
        ),
        (
            "still_persistent",
            "<< /Size [64 48] /Duration 2 /FPS 10 /Persist true /Background [1 1 1] >> animation
/scene { 0 setgray 0.1 setalpha now 30 mul 10 8 30 rectfill } def"
                .to_string(),
        ),
    ];
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let run = |args: &[&std::ffi::OsStr]| {
        let (code, r, stderr) = run_raw(args);
        assert_eq!(code, 0, "{args:?}: {r} {stderr}");
        r
    };
    for (name, source) in &movies {
        let ps = movie(name, source);
        let file = |what: &str| dir.join(format!("{name}_{what}"));
        let (frames, poster, sheet) = (file("frames"), file("poster.png"), file("sheet.png"));
        let _ = std::fs::remove_dir_all(&frames);
        let r = run(&[
            "render".as_ref(),
            ps.as_os_str(),
            "-o".as_ref(),
            frames.as_os_str(),
            "--poster".as_ref(),
            poster.as_os_str(),
            "--poster-at".as_ref(),
            "1.25".as_ref(),
            "--contact-sheet".as_ref(),
            sheet.as_os_str(),
            "--count".as_ref(),
            "5".as_ref(),
            "--thumb".as_ref(),
            "40".as_ref(),
            "--cols".as_ref(),
            "3".as_ref(),
        ]);
        assert_eq!(r["poster"]["frame"], 12, "{name}: {r}");
        assert_eq!(
            r["contact_sheet"]["frames"],
            serde_json::json!([0, 5, 10, 14, 19]),
            "{r}"
        );
        let (want_poster, want_sheet) = (file("want_poster.png"), file("want_sheet.png"));
        run(&[
            "frame".as_ref(),
            ps.as_os_str(),
            "--at".as_ref(),
            "1.25".as_ref(),
            "-o".as_ref(),
            want_poster.as_os_str(),
        ]);
        run(&[
            "sheet".as_ref(),
            ps.as_os_str(),
            "--count".as_ref(),
            "5".as_ref(),
            "--thumb".as_ref(),
            "40".as_ref(),
            "--cols".as_ref(),
            "3".as_ref(),
            "-o".as_ref(),
            want_sheet.as_os_str(),
        ]);
        let read = |p: &PathBuf| std::fs::read(p).unwrap();
        assert!(
            read(&poster) == read(&want_poster),
            "{name}: the poster differs from `frame`'s"
        );
        assert!(
            read(&sheet) == read(&want_sheet),
            "{name}: the sheet differs from `sheet`'s"
        );
        assert!(
            read(&poster) == read(&frames.join("frame_00012.png")),
            "{name}"
        );
    }
    // Flags that need another flag, and a poster outside the frames rendered.
    let ps = movie("still_usage", &format!("{HEAD}{SCENE}"));
    let out = dir.join("still_usage_frames");
    for extra in [
        &["--poster-at", "0.5"][..],
        &["--count", "4"][..],
        &["--poster", "p.png", "--poster-at", "0.9", "--to", "0.5"][..],
    ] {
        let mut all: Vec<&std::ffi::OsStr> = vec![
            "render".as_ref(),
            ps.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ];
        all.extend(extra.iter().map(|a| std::ffi::OsStr::new(*a)));
        let (code, r, _) = run_raw(&all);
        assert_eq!(code, 2, "{extra:?}: {r}");
        assert_eq!(r["error"]["kind"], "usage", "{extra:?}: {r}");
    }
}

/// Whether this ffmpeg has the encoder `name`.
fn has_encoder(name: &str) -> bool {
    Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .is_ok_and(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .any(|l| l.split_whitespace().nth(1) == Some(name))
        })
}

/// A transparent movie: an opaque green left half, a half-clear blue
/// square, and clear elsewhere.
const CLEAR: &str = "<< /Size [64 48] /Duration 0.3 /FPS 10 /Background /transparent >> animation
/scene {
  0 0.8 0.2 setrgbcolor 0 0 32 48 rectfill
  0.5 { 0 0 1 setrgbcolor 40 16 16 16 rectfill } faded
} def";

/// The first frame of `file` decoded to straight RGBA, 64x48; VP9's alpha
/// needs the libvpx decoder (ffmpeg's own drops it).
fn first_frame_rgba(file: &std::path::Path, vp9: bool) -> Vec<u8> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "error"]);
    if vp9 {
        cmd.args(["-c:v", "libvpx-vp9"]);
    }
    let out = cmd
        .arg("-i")
        .arg(file)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}: {}",
        file.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.stdout.len(), 64 * 48 * 4, "{}", file.display());
    out.stdout
}

fn pixel(rgba: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * 64 + x) * 4;
    [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
}

/// `codec_name`, `pix_fmt` and `profile` of the file's video stream, and
/// its tags, as ffprobe says them.
fn probe_video(file: &std::path::Path) -> String {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "v:0"])
        .args([
            "-show_entries",
            "stream=codec_name,pix_fmt,profile:stream_tags",
        ])
        .args(["-of", "default=noprint_wrappers=1"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).to_lowercase()
}

/// WebM with alpha, ProRes 4444 and APNG keep a transparent movie's alpha
/// through ffmpeg: decoded, a clear pixel is clear, a half-clear one half,
/// an opaque one opaque and the right colour. ProRes 422 HQ is opaque
/// (#24).
#[test]
fn render_alpha_formats_keep_transparency_after_decoding() {
    let tools = ["ffmpeg", "ffprobe"].iter().all(|t| {
        Command::new(t)
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    });
    if !tools {
        eprintln!("skipped: needs ffmpeg and ffprobe");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("alpha_formats");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ps = dir.join("clear.ps");
    std::fs::write(&ps, CLEAR).unwrap();
    let render = |format: &str, out: &std::path::Path| {
        let o = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg("render")
            .arg(&ps)
            .args(["-q", "--format", format, "-o"])
            .arg(out)
            .output()
            .unwrap();
        assert!(o.status.success(), "{format}: {o:?}");
    };
    let near = |got: [u8; 4], want: [u8; 4], tol: u8| {
        got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= tol)
    };
    // (format, file, what ffprobe says, whether it keeps alpha)
    for (format, name, probe, alpha) in [
        (
            "webm-alpha",
            "a.webm",
            &["codec_name=vp9", "alpha_mode=1"][..],
            true,
        ),
        (
            "prores4444",
            "a4.mov",
            &["codec_name=prores", "profile=4444", "pix_fmt=yuva444p"],
            true,
        ),
        (
            "prores",
            "a.mov",
            &["codec_name=prores", "profile=hq", "pix_fmt=yuv422p10le"],
            false,
        ),
        ("apng", "a.apng", &["codec_name=apng", "pix_fmt=rgba"], true),
        ("ffv1", "a.mkv", &["codec_name=ffv1", "pix_fmt=bgra"], true),
    ] {
        let out = dir.join(name);
        render(format, &out);
        let p = probe_video(&out);
        for want in probe {
            assert!(p.contains(want), "{format}: no {want} in {p}");
        }
        let rgba = first_frame_rgba(&out, format == "webm-alpha");
        let (green, half, clear) = (
            pixel(&rgba, 10, 10),
            pixel(&rgba, 48, 24),
            pixel(&rgba, 60, 4),
        );
        assert!(
            near(green, [0, 204, 51, 255], 8),
            "{format}: green {green:?}"
        );
        if alpha {
            assert_eq!(clear[3], 0, "{format}: the clear pixel is {clear:?}");
            assert!(
                near(half, [0, 0, 255, 128], 8),
                "{format}: half-clear blue {half:?}"
            );
        } else {
            // Flattened onto black, as the other video formats are.
            assert!(near(clear, [0, 0, 0, 255], 8), "{format}: {clear:?}");
            assert!(near(half, [0, 0, 128, 255], 8), "{format}: {half:?}");
        }
    }
    // An APNG plays once, or for ever for a /Loop true movie.
    let plays = |file: &std::path::Path| {
        let b = std::fs::read(file).unwrap();
        let i = b.windows(4).position(|w| w == b"acTL").unwrap();
        u32::from_be_bytes(b[i + 8..i + 12].try_into().unwrap())
    };
    assert_eq!(plays(&dir.join("a.apng")), 1);
    let looped = dir.join("loop.ps");
    std::fs::write(
        &looped,
        CLEAR.replace("/Background", "/Loop true /Background"),
    )
    .unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .arg("render")
        .arg(&looped)
        .args(["-q", "-o"])
        .arg(dir.join("loop.apng"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    assert_eq!(plays(&dir.join("loop.apng")), 0);
    // A movie with a background colour still renders, with a note.
    let opaque = dir.join("opaque.ps");
    std::fs::write(
        &opaque,
        CLEAR.replace("/Background /transparent", "/Background [1 1 1]"),
    )
    .unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .arg("render")
        .arg(&opaque)
        .args(["--format", "apng", "-o"])
        .arg(dir.join("opaque.apng"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    assert!(
        String::from_utf8_lossy(&o.stderr).contains("every frame of this apng"),
        "{o:?}"
    );
    let white = pixel(&first_frame_rgba(&dir.join("opaque.apng"), false), 60, 4);
    assert_eq!(white, [255, 255, 255, 255]);
}

/// FFV1 is lossless: every frame decodes to the bytes of the PNG
/// sequence's, alpha included (#24).
#[test]
fn render_ffv1_is_lossless() {
    if !has_encoder("ffv1") {
        eprintln!("skipped: needs ffmpeg with ffv1");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ffv1_format");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ps = dir.join("moving.ps");
    std::fs::write(
        &ps,
        CLEAR.replace("40 16 16 16", "frame 4 mul 30 add 16 16 16"),
    )
    .unwrap();
    let render = |args: &[&str], out: &std::path::Path| {
        let o = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg("render")
            .arg(&ps)
            .arg("-q")
            .args(args)
            .arg("-o")
            .arg(out)
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
    };
    let decode = |input: &std::path::Path| {
        let o = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(input)
            .args(["-f", "rawvideo", "-pix_fmt", "rgba", "-"])
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        o.stdout
    };
    render(&["--format", "ffv1"], &dir.join("a.mkv"));
    render(&[], &dir.join("frames"));
    let video = decode(&dir.join("a.mkv"));
    let pngs = decode(&dir.join("frames").join("frame_%05d.png"));
    assert_eq!(video.len(), 3 * 64 * 48 * 4);
    assert!(video == pngs, "the FFV1 frames differ from the PNGs");
}

/// `--gif-colors` caps the palette; `--gif-dither` takes ffmpeg's dithers;
/// either on a format that is not a GIF is a usage error (#24).
#[test]
fn render_gif_palette_and_dither_options() {
    if !has_encoder("gif") {
        eprintln!("skipped: needs ffmpeg");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gif_options");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ps = dir.join("ramp.ps");
    // A grey ramp: many colours, so a small palette shows.
    std::fs::write(
        &ps,
        "<< /Size [64 48] /Duration 0.3 /FPS 10 >> animation
/scene { 0 1 63 { dup 63 div frame 0.1 mul add setgray 0 1 48 rectfill } for } def",
    )
    .unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg("render")
            .arg(&ps)
            .arg("-q")
            .args(args)
            .output()
            .unwrap()
    };
    let colours = |file: &std::path::Path| {
        let o = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(file)
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
            .output()
            .unwrap();
        assert!(o.status.success(), "{o:?}");
        o.stdout
            .as_chunks::<3>()
            .0
            .iter()
            .collect::<std::collections::HashSet<_>>()
            .len()
    };
    let full = dir.join("full.gif");
    let o = run(&["-o", full.to_str().unwrap()]);
    assert!(o.status.success(), "{o:?}");
    assert!(colours(&full) > 16, "{}", colours(&full));
    for dither in [
        "bayer:3",
        "none",
        "floyd_steinberg",
        "sierra2",
        "sierra3",
        "burkes",
        "heckbert",
    ] {
        let small = dir.join(format!("small-{}.gif", dither.replace(':', "")));
        let o = run(&[
            "--gif-colors",
            "8",
            "--gif-dither",
            dither,
            "-o",
            small.to_str().unwrap(),
        ]);
        assert!(o.status.success(), "{dither}: {o:?}");
        assert!(colours(&small) <= 8, "{dither}: {}", colours(&small));
    }
    for (args, says) in [
        (
            &["--gif-colors", "8", "-o", "x.mp4"][..],
            "--gif-colors is for a GIF",
        ),
        (
            &["--gif-dither", "none", "-o", "x.webm"][..],
            "--gif-dither is for a GIF",
        ),
        (&["--gif-colors", "1", "-o", "x.gif"][..], "outside 2..=256"),
        (
            &["--gif-dither", "bayer:9", "-o", "x.gif"][..],
            "is not a dither",
        ),
    ] {
        let o = run(args);
        assert_eq!(o.status.code(), Some(2), "{args:?}: {o:?}");
        assert!(
            String::from_utf8_lossy(&o.stderr).contains(says),
            "{args:?}: {o:?}"
        );
    }
}

/// An animated WebP keeps alpha (#24). It needs ffmpeg built with libwebp:
/// Homebrew's is not, so elsewhere the test says it skipped, but on Linux CI
/// (apt's ffmpeg has it) a missing encoder fails, so the format is run
/// somewhere. ffmpeg before 8 cannot decode an animated WebP, so the file
/// is read as a RIFF container: the alpha and animation flags, the loop
/// count, a frame per movie frame, and alpha data in them.
#[test]
fn render_webp_is_an_animated_webp_with_alpha() {
    if !has_encoder("libwebp_anim") {
        assert!(
            !(cfg!(target_os = "linux") && std::env::var_os("CI").is_some()),
            "CI's ffmpeg has no libwebp_anim encoder: the WebP output would go untested"
        );
        eprintln!("skipped: needs ffmpeg with libwebp_anim");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("webp_format");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // The blue square moves: libwebp merges identical frames, and a WebP
    // left with one frame is a still image, not an animation.
    let ps = dir.join("moving.ps");
    std::fs::write(
        &ps,
        CLEAR.replace("40 16 16 16", "frame 4 mul 30 add 16 16 16"),
    )
    .unwrap();
    let out = dir.join("a.webp");
    let o = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .arg("render")
        .arg(&ps)
        .args(["-q", "-o"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(o.status.success(), "{o:?}");
    let b = std::fs::read(&out).unwrap();
    assert_eq!(&b[0..4], b"RIFF");
    assert_eq!(&b[8..16], b"WEBPVP8X");
    let flags = b[20];
    assert_ne!(flags & 0x10, 0, "no alpha flag: {flags:#x}");
    assert_ne!(flags & 0x02, 0, "no animation flag: {flags:#x}");
    // Walk the chunks.
    let (mut at, mut frames, mut alph, mut loops) = (12usize, 0, 0, None);
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let size = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = &b[at + 8..(at + 8 + size).min(b.len())];
        match id {
            b"ANIM" => loops = Some(u16::from_le_bytes([body[4], body[5]])),
            b"ANMF" => {
                frames += 1;
                // A frame's own chunks follow its 16-byte header.
                alph += body.windows(4).skip(16).filter(|w| *w == b"ALPH").count();
            }
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    assert_eq!(loops, Some(1), "plays once without /Loop true");
    assert!(frames >= 2, "{frames} frames");
    assert!(alph >= 1, "no frame carries alpha");
    // Where this ffmpeg can decode an animated WebP (8 and later), the
    // pixels too.
    let dec = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(&out)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .output()
        .unwrap();
    if dec.status.success() && dec.stdout.len() == 64 * 48 * 4 {
        assert_eq!(pixel(&dec.stdout, 60, 4)[3], 0, "the clear pixel");
        assert_eq!(pixel(&dec.stdout, 10, 10)[3], 255, "the opaque pixel");
    } else {
        eprintln!("note: this ffmpeg cannot decode an animated WebP; read as a container only");
    }
}

/// The example of `/Cues` and a sound map (#194).
fn cue_example(file: &str) -> PathBuf {
    PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/sound")).join(file)
}

/// `render` with `args` (OsStr or str), and `--json`.
fn render_with(args: &[&dyn AsRef<std::ffi::OsStr>]) -> (i32, serde_json::Value, String) {
    let mut all: Vec<&std::ffi::OsStr> = vec!["render".as_ref()];
    all.extend(args.iter().map(|a| a.as_ref()));
    run_raw(&all)
}

/// #194's acceptance check: three cards land on storyboard beats, each
/// with a thud as it stops, and a marimba note from the sound map rings as
/// the last beat starts. Lengthen a beat and every sound moves with its
/// card, the cue list untouched. A cue plays at its own time (no frame's
/// lag), a map's name is looked up before the voices, `--from` keeps the
/// cues in the span at their offsets, and a name nothing makes stops the
/// render before its first frame.
#[test]
fn render_mixes_cues_at_their_own_times_from_a_sound_map() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    let ps = cue_example("cues.ps");
    let map = cue_example("sounds.json");
    // `check` names the cue no voice makes, unless the map names it.
    let (code, r, _) = run_raw(&["check".as_ref(), ps.as_os_str()]);
    assert_eq!(code, 0, "{r}");
    let warned = r["warnings"].to_string();
    assert!(
        warned.contains("sounds /marimba, which") && warned.contains("--sounds"),
        "{r}"
    );
    assert_eq!(r["movie"]["cues"].as_array().unwrap().len(), 4, "{r}");
    assert_eq!(r["movie"]["cues"][3]["name"], "marimba", "{r}");
    assert_eq!(r["movie"]["cues"][0]["opts"]["Gain"], 0.8, "{r}");
    let (code, r, _) = run_raw(&[
        "check".as_ref(),
        ps.as_os_str(),
        "--sounds".as_ref(),
        map.as_os_str(),
    ]);
    assert_eq!(code, 0, "{r}");
    assert!(!r["warnings"].to_string().contains("/marimba"), "{r}");
    if !have_audio_tools() {
        eprintln!("skipped the renders: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    // A cue's sound starts on its own time, to the onset finder's grain
    // on an AAC track (a frame is 33 ms).
    let tol = 0.008;
    for (beat, want) in [("1.0", [1.0, 2.0, 3.0, 3.5]), ("1.6", [1.0, 2.6, 4.2, 5.3])] {
        let out = dir.join(format!("cues_{beat}.mp4"));
        let param = format!("Beat={beat}");
        let (code, r, _) = render_with(&[&ps, &"--sounds", &map, &"--param", &param, &"-o", &out]);
        assert_eq!(code, 0, "{r}");
        assert_eq!(r["sounds"]["cues"], 4, "{r}");
        assert_eq!(r["sounds"]["names"]["thud"], 3, "{r}");
        assert_eq!(r["sounds"]["names"]["marimba"], 1, "{r}");
        assert_eq!(r["sounds"]["mixed"], true, "{r}");
        let got = click_onsets_apart(&out, 0.2);
        assert_eq!(got.len(), want.len(), "Beat {beat}: onsets at {got:?}");
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < tol, "Beat {beat}: onset at {g}, want {w}");
        }
    }
    // From 1.5 s: the cue at 1.0 is left out, the rest come 1.5 s sooner.
    let out = dir.join("cues_from.mp4");
    let (code, r, _) = render_with(&[
        &ps,
        &"--sounds",
        &map,
        &"--from",
        &"1.5",
        &"--to",
        &"3.2",
        &"-o",
        &out,
    ]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["sounds"]["cues"], 2, "{r}");
    let got = click_onsets_apart(&out, 0.2);
    assert_eq!(got.len(), 2, "{got:?}");
    for (g, w) in got.iter().zip([0.5, 1.5]) {
        assert!((g - w).abs() < tol, "--from 1.5: onset at {g}, want {w}");
    }
    // The map's file, not a voice: a name the map gives to a voice's name
    // plays the file.
    let knock = movie(
        "cue_knock",
        "<< /Size [64 48] /Duration 1 /FPS 10 /Cues [ [0.2 /knock] ] >> animation\n\
         /scene { 0 0 64 48 rectfill } def",
    );
    let pcm = |out: &std::path::Path| -> Vec<f32> {
        let o = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(out)
            .args(["-f", "f32le", "-ac", "2", "-ar", "48000", "-"])
            .output()
            .unwrap();
        // The left side.
        o.stdout
            .as_chunks::<4>()
            .0
            .iter()
            .step_by(2)
            .map(|b| f32::from_le_bytes(*b))
            .collect()
    };
    let as_voice = dir.join("cue_knock_voice.wav");
    let as_file = dir.join("cue_knock_file.wav");
    let knock_map = dir.join("knock_map.json");
    std::fs::copy(cue_example("marimba.wav"), dir.join("marimba.wav")).unwrap();
    std::fs::write(
        &knock_map,
        r#"{"knock": {"file": "marimba.wav", "gain": 0.5}}"#,
    )
    .unwrap();
    // Lossless (FFV1 takes the mix as FLAC), and no limiter at work (the
    // sounds are quiet), so the samples are the mix's own...
    let (code, r, _) = render_with(&[
        &knock,
        &"--format",
        &"ffv1",
        &"-o",
        &as_voice.with_extension("mkv"),
    ]);
    assert_eq!(code, 0, "{r}");
    let (code, r, _) = render_with(&[
        &knock,
        &"--sounds",
        &knock_map,
        &"--format",
        &"ffv1",
        &"-o",
        &as_file.with_extension("mkv"),
    ]);
    assert_eq!(code, 0, "{r}");
    let (v, f) = (
        pcm(&as_voice.with_extension("mkv")),
        pcm(&as_file.with_extension("mkv")),
    );
    assert_eq!(v.len(), f.len());
    assert_ne!(v, f, "the map's knock is the voice's");
    // ... the file's samples, at the map's gain, from 0.2 s: its peak is
    // the sample's (-3.5 dBFS, 0.67) times 0.5, times 1/√2 on each side.
    let peak = f.iter().fold(0f32, |m, v| m.max(v.abs()));
    assert!(
        (peak - 0.668 * 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01,
        "{peak}"
    );
    let first = f.iter().position(|v| v.abs() > 1e-4).unwrap();
    assert!((first as f64 / 48_000.0 - 0.2).abs() < 0.001, "{first}");
    // A cue nothing makes: the render stops before its first frame, naming
    // it, and writes nothing.
    let out = dir.join("cues_unmapped.mp4");
    std::fs::write(&out, b"before").unwrap();
    let (code, r, _) = render_with(&[&ps, &"-o", &out]);
    assert_eq!(code, 1, "{r}");
    assert_eq!(r["error"]["kind"], "sound", "{r}");
    assert_eq!(r["error"]["frame"], serde_json::Value::Null, "{r}");
    let said = r["error"]["message"].to_string();
    assert!(said.contains("cue 3") && said.contains("/marimba"), "{r}");
    assert_eq!(std::fs::read(&out).unwrap(), b"before");
    // A map that names a file that is not there is a usage error.
    let bad = dir.join("missing_map.json");
    std::fs::write(&bad, r#"{"marimba": "nowhere.wav"}"#).unwrap();
    let (code, r, _) = render_with(&[&ps, &"--sounds", &bad, &"-o", &out]);
    assert_eq!(code, 2, "{r}");
    assert!(
        r["error"]["message"].to_string().contains("nowhere.wav"),
        "{r}"
    );
    // So is a cue's file ffmpeg cannot read, before the first frame.
    std::fs::write(dir.join("not_sound.wav"), b"this is not a sound").unwrap();
    std::fs::write(&bad, r#"{"marimba": "not_sound.wav"}"#).unwrap();
    let (code, r, _) = render_with(&[&ps, &"--sounds", &bad, &"-o", &out]);
    assert_eq!(code, 2, "{r}");
    assert!(
        r["error"]["message"].to_string().contains("/marimba"),
        "{r}"
    );
    assert_eq!(std::fs::read(&out).unwrap(), b"before");
    // A file is played for its first 10 s: of a 12 s file of a click a
    // second, the clicks at 0 to 9 s.
    let long = dir.join("long_clicks.wav");
    click_wav(&long, 12.0);
    let long_map = dir.join("long_map.json");
    std::fs::write(&long_map, r#"{"clicks": "long_clicks.wav"}"#).unwrap();
    let long_ps = movie(
        "cue_long",
        "<< /Size [64 48] /Duration 12 /FPS 10 /Cues [ [0 /clicks] ] >> animation\n\
         /scene { 0 0 64 48 rectfill } def",
    );
    let out_long = dir.join("cue_long.mkv");
    let (code, r, _) = render_with(&[
        &long_ps,
        &"--sounds",
        &long_map,
        &"--format",
        &"ffv1",
        &"-o",
        &out_long,
    ]);
    assert_eq!(code, 0, "{r}");
    let got = click_onsets(&out_long);
    assert_eq!(got.len(), 10, "{got:?}");
    assert!((got[9] - 9.0).abs() < 0.002, "{got:?}");
    // --no-sounds leaves the cues out: the film is the one the movie
    // without them makes, to the byte.
    let source = std::fs::read_to_string(&ps).unwrap();
    let start = source.find("   /Cues [").unwrap();
    let end = source[start..].find("   ]\n").unwrap() + start + "   ]\n".len();
    let bare = movie(
        "cues_bare",
        &format!("{}{}", &source[..start], &source[end..]),
    );
    let muted = dir.join("cues_muted.mp4");
    let plain = dir.join("cues_plain.mp4");
    let (code, r, _) = render_with(&[&ps, &"--no-sounds", &"-o", &muted]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["sounds"]["cues"], 4, "{r}");
    assert_eq!(r["sounds"]["mixed"], false, "{r}");
    let (code, r, _) = render_with(&[&bare, &"-o", &plain]);
    assert_eq!(code, 0, "{r}");
    assert_eq!(r["sounds"], serde_json::Value::Null, "{r}");
    assert!(
        std::fs::read(&muted).unwrap() == std::fs::read(&plain).unwrap(),
        "--no-sounds differs from the movie with no cues"
    );
}

/// A map's file that only a step's `sound` may name is checked before the
/// first frame too (#194): one ffmpeg cannot read stops a simulation's
/// render with a usage error and leaves the target alone. A pure movie has
/// no step to name it, so it is not looked at there.
#[test]
fn a_sound_maps_file_only_a_step_names_is_checked_before_the_first_frame() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(dir.join("step_not_sound.wav"), b"this is not a sound").unwrap();
    let map = dir.join("step_only_map.json");
    std::fs::write(&map, r#"{"pin": "step_not_sound.wav"}"#).unwrap();
    let sim = movie(
        "step_only_file",
        "<< /Size [64 48] /Duration 2 /FPS 10 >> animation\n\
         /n 0 def\n\
         /step { /n n 1 add def n 15 eq { /pin sound } if } def\n\
         /scene { 0 0 64 48 rectfill } def",
    );
    let out = dir.join("step_only_file.mp4");
    std::fs::write(&out, b"before").unwrap();
    let (code, r, _) = render_with(&[&sim, &"--sounds", &map, &"-o", &out]);
    assert_eq!(code, 2, "{r}");
    let said = r["error"]["message"].to_string();
    assert!(
        said.contains("/pin") && said.contains("step_not_sound.wav"),
        "{r}"
    );
    assert_eq!(std::fs::read(&out).unwrap(), b"before");
    // A pure movie never sounds a step: the same map renders.
    let pure = movie(
        "step_only_file_pure",
        "<< /Size [64 48] /Duration 1 /FPS 10 >> animation\n/scene { 0 0 64 48 rectfill } def",
    );
    let (code, r, _) = render_with(&[&pure, &"--sounds", &map, &"-o", &out]);
    assert_eq!(code, 0, "{r}");
}

/// pkchart's `barcues` builds a list `/Cues` takes as it is (#194, #479).
#[test]
fn barcues_go_into_cues_as_they_are() {
    let ps = movie(
        "barcues_cues",
        "/pkchart use\n\
         /cues [ 42 67 35 ] << /Time [0.5 2] /Range [0 100] >> barcues def\n\
         << /Size [64 48] /Duration 3 /FPS 10 /Cues cues >> animation\n\
         /scene { 0 0 64 48 rectfill } def",
    );
    let (code, r, _) = run_raw(&["info".as_ref(), ps.as_os_str()]);
    assert_eq!(code, 0, "{r}");
    let cues = r["movie"]["cues"].as_array().unwrap();
    assert_eq!(cues.len(), 3, "{r}");
    assert!(cues.iter().all(|c| c["name"] == "glide"), "{r}");
    assert!(cues[0]["opts"]["Pitch"].as_f64().unwrap() > 220.0, "{r}");
}

/// `frame` says what setup left on the stack, as `check` does (#447): on
/// stderr, or among the warnings its `--json` already has. The picture and
/// the exit code are what they were.
#[test]
fn frame_warns_about_what_setup_left() {
    let dir = std::env::temp_dir().join(format!("psanim-frame-setup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let frame = |name: &str, setup: &str, json: bool| {
        let ps = dir.join(format!("{name}.ps"));
        let png = dir.join(format!("{name}.png"));
        std::fs::write(
            &ps,
            format!("{HEAD}{setup} /scene {{ 0.5 setgray 9 9 9 9 rectfill }} def"),
        )
        .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg("frame")
            .arg(&ps)
            .args(["--at", "0", "-o"])
            .arg(&png)
            .args(json.then_some("--json"))
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0));
        (
            String::from_utf8(out.stdout).unwrap(),
            String::from_utf8(out.stderr).unwrap(),
            std::fs::read(&png).unwrap(),
        )
    };
    let (out, err, clean) = frame("clean", "", false);
    assert_eq!(out, "");
    assert!(!err.contains("warning"), "{err}");
    let (out, err, left) = frame("left", "58 (a)", false);
    assert_eq!(out, "");
    assert!(
        err.contains("warning: setup left 2 operands on the stack (top last: 58 (a))"),
        "{err}"
    );
    assert_eq!(clean, left);
    let (out, err, left) = frame("left", "58 (a)", true);
    assert_eq!(err, "");
    assert_eq!(clean, left);
    let w = warnings(&serde_json::from_str(&out).unwrap());
    assert!(
        w.len() == 1 && w[0].starts_with("setup left 2 operands"),
        "{w:?}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// A length that arithmetic made prints rounded for people, and is the
/// number itself in the JSON (#756).
#[test]
fn a_computed_duration_prints_rounded() {
    let dir = std::env::temp_dir().join(format!("psanim-seconds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let film = dir.join("film.ps");
    let say = |duration: &str, args: &[&str]| {
        std::fs::write(
            &film,
            format!("<< /Size [64 48] /Duration {duration} /FPS 10 >> animation /scene {{ now 4 mul 10 10 10 rectfill }} def"),
        )
        .unwrap();
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg(args[0])
            .arg(&film)
            .args(&args[1..])
            .output()
            .unwrap();
        format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        )
    };
    let long = "4.8 3 mul";
    assert!(say(long, &["check"]).contains(" units, 14.4s at 10 fps = 144 frames"));
    assert!(say(long, &["info"]).contains("duration    14.4 s at 10 fps"));
    assert!(
        say(long, &["check", "--from", "40"])
            .contains("--from 40 --to 14.4 selects no frames of a 14.4s movie")
    );
    assert!(say(long, &["check", "--json"]).contains("\"duration\":14.399999999999999"));
    // What needs no rounding prints as it did.
    assert!(say("6.87", &["check"]).contains(" units, 6.87s at"));
    assert!(say("3", &["check"]).contains(" units, 3s at"));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every command that decodes a sound file takes the same ones and counts
/// from the same sample (#818): one whose header has no length, and one
/// whose sound starts late in its container, as the soundtrack and in a
/// sound map.
#[test]
fn an_odd_sound_file_is_the_same_to_every_command() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("odd_sounds");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("clicks.wav");
    click_wav(&wav, 3.0);
    let ffmpeg = |args: &[&dyn AsRef<std::ffi::OsStr>]| -> Vec<u8> {
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "error", "-y"]);
        for a in args {
            c.arg(a.as_ref());
        }
        let o = c.output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        o.stdout
    };
    // To a pipe, so ffmpeg cannot go back to write the length.
    let endless = dir.join("endless.flac");
    let bytes = ffmpeg(&[&"-i", &wav, &"-f", &"flac", &"-"]);
    std::fs::write(&endless, bytes).unwrap();
    // Later than the ten seconds a map's file may last.
    let late = dir.join("late.mkv");
    ffmpeg(&[
        &"-f",
        &"lavfi",
        &"-i",
        &"color=s=16x16:r=1:d=14",
        &"-itsoffset",
        &"11",
        &"-i",
        &wav,
        &"-c:v",
        &"ffv1",
        &"-c:a",
        &"pcm_s16le",
        &late,
    ]);
    let ps = movie(
        "odd_song",
        "<< /Size [16 16] /Duration 4 /FPS 10 >> animation /scene {} def",
    );
    let cue = movie(
        "odd_cue",
        "<< /Size [16 16] /Duration 4 /FPS 10 /Cues [[0.5 /song]] >> animation /scene {} def",
    );
    let out = dir.join("film.mkv");
    for file in [&endless, &late] {
        let name = file.file_name().unwrap().to_str().unwrap();
        let (code, r, said) = run_raw(&[
            "check".as_ref(),
            ps.as_ref(),
            "--audio".as_ref(),
            file.as_ref(),
        ]);
        assert_eq!(code, 0, "{name}: {r}\n{said}");
        let (code, r, said) = render_with(&[
            &ps,
            &"--audio",
            file,
            &"--audio-offset",
            &"0.5",
            &"--format",
            &"ffv1",
            &"-o",
            &out,
        ]);
        assert_eq!(code, 0, "{name}: {r}\n{said}");
        // Of a sound that starts this late ffprobe gives the container's
        // length (#828).
        let length = r["audio"]["source_seconds"].as_f64().unwrap();
        assert!((length - 3.0).abs() < 0.01, "{name}: {length} s long");
        assert_eq!(r["audio"]["cut"], false, "{name}: {r}");
        let as_song = click_onsets(&out);
        let map = dir.join("map.json");
        std::fs::write(&map, format!(r#"{{"song": "{name}"}}"#)).unwrap();
        let (code, r, said) =
            render_with(&[&cue, &"--sounds", &map, &"--format", &"ffv1", &"-o", &out]);
        assert_eq!(code, 0, "{name}: {r}\n{said}");
        let as_cue = click_onsets(&out);
        for got in [&as_song, &as_cue] {
            assert_eq!(got.len(), 3, "{name}: {as_song:?} {as_cue:?}");
            for (g, w) in got.iter().zip([0.5, 1.5, 2.5]) {
                assert!((g - w).abs() < 0.005, "{name}: {as_song:?} {as_cue:?}");
            }
        }
    }
}
