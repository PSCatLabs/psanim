//! Seeing sound in stills (#196), run as a user would: the strip under a
//! sheet's rows, `sheet --events` and `check --sync`.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

/// A folder of the test's own, empty.
fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("sync")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Run `psanim` in `d`: exit status, stdout, stderr.
fn run(d: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(args)
        .current_dir(d)
        .env("PSANIM_CACHE_DIR", d.join("cache"))
        .output()
        .unwrap();
    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    let stderr = text(&out.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    (out.status.code().unwrap_or(-1), text(&out.stdout), stderr)
}

/// [`run`] with `--json`, which must succeed.
fn facts(d: &Path, args: &[&str]) -> Value {
    let (code, out, err) = run(d, &[args, &["--json"]].concat());
    assert_eq!(code, 0, "{args:?}: {out}{err}");
    serde_json::from_str(&out).unwrap()
}

fn usage(d: &Path, args: &[&str]) -> String {
    let (code, out, err) = run(d, args);
    assert_eq!(code, 2, "{args:?}: {out}{err}");
    err
}

/// A film whose shots change every half second, `late` seconds after they
/// should: at times written here, so a sound cannot move them.
const CUTS: &str =
    "<< /Size [160 90] /Duration 4 /FPS 30 /Cues [ [1 /thud] [2 /tick] [3 /thud] ] >> animation
/late /late 0 param def
/scene {
  now late sub 1e-6 add 2 mul floor cvi 2 mod 0 eq { 0.9 } { 0.2 } ifelse setgray
  0 0 160 90 rectfill
} def";

/// Beats and onsets each half second but the first, over a level.
fn beats() -> String {
    let mut csv = "t,audio.level,audio.onset!,audio.beat!\n0,0.2,,\n".to_string();
    for k in 1..8 {
        csv += &format!("{:.1},0.9,x,x\n", f64::from(k) / 2.0);
    }
    csv
}

fn film(name: &str) -> PathBuf {
    let d = dir(name);
    std::fs::write(d.join("cuts.ps"), CUTS).unwrap();
    std::fs::write(d.join("beats.csv"), beats()).unwrap();
    d
}

#[test]
fn a_sheet_without_sound_is_the_sheet_it_was() {
    let d = film("silent");
    // Signals that are no sound's: a widget's numbers and its clicks.
    std::fs::write(d.join("other.csv"), "t,cpu,click!\n0,0.5,\n1,0.7,x\n").unwrap();
    let read = |f: &str| std::fs::read(d.join(f)).unwrap();
    let a = facts(&d, &["sheet", "cuts.ps", "-o", "a.png"]);
    let b = facts(
        &d,
        &["sheet", "cuts.ps", "--signals", "other.csv", "-o", "b.png"],
    );
    assert!(read("a.png") == read("b.png"));
    assert!(b.get("events").is_none());
    // A sound's strip takes room under each of the three rows, and changes
    // neither the frames nor the width.
    let c = facts(
        &d,
        &["sheet", "cuts.ps", "--signals", "beats.csv", "-o", "c.png"],
    );
    let size = |v: &Value, k: &str| v[k].as_u64().unwrap();
    assert_eq!(size(&a, "width"), size(&c, "width"));
    assert!(size(&c, "height") > size(&a, "height") + 3 * 60, "{a} {c}");
    assert_eq!(a["frames"], c["frames"]);
    // `render --contact-sheet` makes the same one.
    facts(
        &d,
        &[
            "render",
            "cuts.ps",
            "--signals",
            "beats.csv",
            "-o",
            "frames",
            "--contact-sheet",
            "d.png",
        ],
    );
    assert!(read("c.png") == read("d.png"));
}

#[test]
fn events_picks_each_events_frame_and_the_one_before() {
    let d = film("events");
    let sheet = |args: &[&str]| {
        let base = ["sheet", "cuts.ps", "--signals", "beats.csv", "-o", "s.png"];
        facts(&d, &[&base[..], args].concat())
    };
    let r = sheet(&["--events", "audio.beat", "--count", "2"]);
    assert_eq!(r["frames"], json!([14, 15, 29, 30]));
    assert_eq!(
        r["events"],
        json!({"name": "audio.beat", "shown": 2, "in_range": 7})
    );
    // The CSV's spelling, and a range: the frame before may be outside it.
    let r = sheet(&["--events", "audio.beat!", "--from", "3"]);
    assert_eq!(r["frames"], json!([89, 90, 104, 105]));
    // The movie's own cues, and one sound of them.
    let r = sheet(&["--events", "/cues"]);
    assert_eq!(r["frames"], json!([29, 30, 59, 60, 89, 90]));
    let r = sheet(&["--events", "tick"]);
    assert_eq!(r["frames"], json!([59, 60]));
    // An event between two frames is seen in the later one; one on the first
    // frame has none before it; two on neighbouring frames share one; those
    // before the movie or past its end are left out.
    std::fs::write(
        d.join("odd.csv"),
        "t,key!\n-1,x\n0,x\n1.01,x\n1.04,x\n4,x\n9,x\n",
    )
    .unwrap();
    let r = facts(
        &d,
        &[
            "sheet",
            "cuts.ps",
            "--signals",
            "odd.csv",
            "--events",
            "key",
            "-o",
            "s.png",
        ],
    );
    assert_eq!(r["frames"], json!([0, 30, 31, 32]));
}

#[test]
fn an_events_name_nothing_has_is_an_error_that_lists_what_there_is() {
    let d = film("names");
    for flags in [["sheet", "--events"], ["check", "--sync"]] {
        let e = usage(
            &d,
            &[
                flags[0],
                "cuts.ps",
                "--signals",
                "beats.csv",
                flags[1],
                "beat",
            ],
        );
        assert!(
            e.contains("audio.beat (7), audio.onset (7), cues (3)"),
            "{e}"
        );
    }
    std::fs::write(
        d.join("plain.ps"),
        CUTS.replace("/Cues [ [1 /thud] [2 /tick] [3 /thud] ]", ""),
    )
    .unwrap();
    let e = usage(&d, &["sheet", "plain.ps", "--events", "audio.beat"]);
    assert!(e.contains("--audio FILE"), "{e}");
    let e = usage(
        &d,
        &[
            "sheet", "cuts.ps", "--events", "cues", "--at", "1", "-o", "s.png",
        ],
    );
    assert!(e.contains("--events and --at"), "{e}");
    let e = usage(
        &d,
        &["sheet", "cuts.ps", "--events", "cues", "--from", "3.5"],
    );
    assert!(e.contains("no events in the frames"), "{e}");
    let e = usage(&d, &["check", "cuts.ps", "--sync-frames", "1"]);
    assert!(e.contains("needs --sync"), "{e}");
    // A sound with no beat found is no mistake: a note.
    std::fs::write(d.join("flat.csv"), "t,audio.level\n0,0.5\n4,0.5\n").unwrap();
    let r = facts(
        &d,
        &[
            "check",
            "cuts.ps",
            "--signals",
            "flat.csv",
            "--sync",
            "audio.beat",
        ],
    );
    assert_eq!(r["sync"]["events"], 0);
    assert!(
        r["notes"].to_string().contains("no audio.beat events"),
        "{r}"
    );
}

/// The offsets `check --sync` gives, and its warnings about them.
fn sync(d: &Path, film: &str, args: &[&str]) -> (Value, Vec<String>) {
    let base = ["check", film, "--signals", "beats.csv"];
    let r = facts(d, &[&base[..], args].concat());
    let warnings = r["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_string())
        .filter(|w| w.contains("nearest peak of change"))
        .collect();
    (r["sync"].clone(), warnings)
}

#[test]
fn sync_measures_a_late_an_early_and_a_true_film() {
    let d = film("sync");
    let on = ["--sync", "audio.beat"];
    // A cut on the beat is on it: 0, not the frame before.
    let (s, w) = sync(&d, "cuts.ps", &on);
    assert_eq!(s["typical_frames"], 0, "{s}");
    assert!(
        s["looks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|l| l["offset_frames"] == 0),
        "{s}"
    );
    assert_eq!((s["events"].as_u64(), w.len()), (Some(7), 0), "{w:?}");
    for (late, frames, says) in [
        ("late=0.1", 3, "may be late against audio.beat"),
        ("late=-0.1", -3, "may be early against audio.beat"),
    ] {
        let (s, w) = sync(&d, "cuts.ps", &[&on[..], &["--param", late]].concat());
        assert_eq!(s["typical_frames"], frames, "{late}: {s}");
        assert_eq!(s["typical_seconds"], f64::from(frames) / 30.0);
        assert_eq!(w.len(), 1, "{late}: {w:?}");
        assert!(w[0].contains(says), "{w:?}");
        assert!(w[0].contains("3 frames (0.10 s)"), "{w:?}");
        assert!(w[0].contains("Not a certain fault"), "{w:?}");
        // In time, for one who says so.
        let more = ["--param", late, "--sync-frames", "3"];
        let (_, w) = sync(&d, "cuts.ps", &[&on[..], &more].concat());
        assert!(w.is_empty(), "{w:?}");
    }
    // The author's own cues, one of three missed: named, though the film is
    // on the others.
    std::fs::write(d.join("miss.ps"), CUTS.replace("[2 /tick]", "[1.9 /tick]")).unwrap();
    let (s, w) = sync(&d, "miss.ps", &["--sync", "cues"]);
    assert_eq!(s["typical_frames"], 0, "{s}");
    assert!(w.len() == 1 && w[0].contains("1.90 s: 3 frames"), "{w:?}");
    // Nothing moves: nothing to say, but that.
    std::fs::write(
        d.join("still.ps"),
        "<< /Size [160 90] /Duration 4 /FPS 30 >> animation /scene { 0 0 50 50 rectfill } def",
    )
    .unwrap();
    let (s, w) = sync(&d, "still.ps", &on);
    assert!(s["typical_frames"].is_null() && w.is_empty(), "{s} {w:?}");
    // A movie with history is measured too.
    std::fs::write(
        d.join("history.ps"),
        "<< /Size [160 90] /Duration 4 /FPS 30 >> animation
/n 0 def /step { /n n 1 add def } def
/scene { n 3 sub 15 idiv 2 mod 0 eq { 0.9 } { 0.2 } ifelse setgray 0 0 160 90 rectfill } def",
    )
    .unwrap();
    let (s, _) = sync(&d, "history.ps", &on);
    let t = s["typical_frames"].as_i64().unwrap();
    assert!((2..=4).contains(&t), "{s}");
}

/// `--sync` renders frames of its own: the rest of the report is the one
/// without it.
#[test]
fn sync_leaves_the_rest_of_the_report_alone() {
    let d = film("apart");
    // It prints, makes sounds, writes into a string and pops.
    std::fs::write(
        d.join("busy.ps"),
        "<< /Size [160 90] /Duration 4 /FPS 30 >> animation
/s (abc) def /n 0 def
/step { /n n 1 add def n 20 mod 0 eq { /thud sound } if } def
/scene { (.) print s 0 n 60 mod 65 add put
  n 45 gt { 0.9 } { 0.2 } ifelse setgray 0 0 160 90 rectfill
  1 0 0 setrgbcolor n 10 20 20 rectfill } def",
    )
    .unwrap();
    let report = |extra: &[&str]| {
        let base = ["check", "busy.ps", "--signals", "beats.csv", "--sweep", "2"];
        let mut r = facts(&d, &[&base[..], extra].concat());
        let o = r.as_object_mut().unwrap();
        // What is timed differs from run to run.
        for k in ["load_ms", "mean_frame_ms", "slowest_frame"] {
            o.remove(k);
        }
        for k in ["pop_scan", "beat_scan", "reel_scan", "overlap_scan"] {
            o[k].as_object_mut().unwrap().remove("ms");
        }
        o["movie"].as_object_mut().unwrap().remove("preamble_ms");
        // A note made by the clock: a loaded machine crosses its 50 ms.
        o["notes"]
            .as_array_mut()
            .unwrap()
            .retain(|n| !n.as_str().unwrap().contains("before `animation`"));
        for s in o["samples"].as_array_mut().unwrap() {
            s.as_object_mut().unwrap().remove("ms");
        }
        r
    };
    let plain = report(&[]);
    let mut synced = report(&["--sync", "audio.onset", "--sync-frames", "1000"]);
    let sync = synced.as_object_mut().unwrap().remove("sync").unwrap();
    assert_eq!(sync["looked_at"], 7);
    let notes = synced["notes"].as_array_mut().unwrap();
    notes.retain(|n| !n.as_str().unwrap().contains("audio.onset"));
    assert_eq!(plain, synced);
}
