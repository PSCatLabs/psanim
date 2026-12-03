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

fn warnings(result: &serde_json::Value) -> Vec<String> {
    result["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_string())
        .collect()
}

fn preamble_warning(result: &serde_json::Value) -> Option<String> {
    warnings(result)
        .into_iter()
        .find(|w| w.contains("before `animation`"))
}

const SCENE: &str = "/scene { 0.5 setgray 0 0 64 48 rectfill } def";

#[test]
fn check_warns_about_a_slow_preamble() {
    // Two million iterations: well over the 50 ms threshold.
    let r = run_json(
        "preamble_slow",
        &format!("1 1 2000000 {{ 3 mul pop 1 }} for\n{HEAD}{SCENE}"),
        &["check", "--count", "2"],
    );
    let w = preamble_warning(&r).expect("a warning about the preamble");
    assert!(
        w.contains("runs twice") && w.contains("after `animation`"),
        "{w}"
    );
    assert!(w.contains("takes "), "{w}");
    assert!(r["movie"]["preamble_ms"].as_f64().unwrap() > 50.0);
}

#[test]
fn check_warns_about_a_printing_preamble_and_shows_the_print_once() {
    let r = run_json(
        "preamble_prints",
        &format!("(hello) =\n{HEAD}{SCENE}"),
        &["check", "--count", "2"],
    );
    let w = preamble_warning(&r).expect("a warning about the preamble");
    assert!(w.contains("prints") && w.contains("runs twice"), "{w}");
    assert_eq!(r["printed"], "hello\n");
}

#[test]
fn check_does_not_warn_about_definitions_before_animation() {
    let r = run_json(
        "preamble_clean",
        &format!("/dot {{ 2 2 rectfill }} def\n/pi2 {{ 6.2832 }} def\n{HEAD}{SCENE}"),
        &["check", "--count", "2"],
    );
    assert_eq!(preamble_warning(&r), None);
    // Slow or printing code after `animation` is not the preamble.
    let r = run_json(
        "preamble_after",
        &format!("{HEAD}(hello) =\n1 1 2000000 {{ 3 mul pop 1 }} for\n{SCENE}"),
        &["check", "--count", "2"],
    );
    assert_eq!(preamble_warning(&r), None);
}

/// Run `psanim <args...>` with `--json` and return the exit code, the last
/// line of stdout parsed, and stderr (which must hold no panic).
fn run_raw(args: &[&std::ffi::OsStr]) -> (i32, serde_json::Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(args)
        .arg("--json")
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
