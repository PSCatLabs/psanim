//! `psanim check`'s judgements, run through the real command: a small pop
//! in a busy frame is flagged and steady fast motion is not; a scene that
//! writes into a string made in setup is reported and a clean one is not.

use std::path::PathBuf;
use std::process::Command;

/// Run `psanim check --json` on `source`; return the result.
fn run(name: &str, source: &str, extra: &[&str]) -> serde_json::Value {
    let dir = std::env::temp_dir().join(format!("psanim-check-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path: PathBuf = dir.join(format!("{name}.ps"));
    std::fs::write(&path, source).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .arg("check")
        .arg(&path)
        .args(extra)
        .arg("--json")
        .output()
        .expect("psanim runs");
    let text = String::from_utf8_lossy(&out.stdout);
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| {
        panic!(
            "not JSON ({e}): {text}\n{}",
            String::from_utf8_lossy(&out.stderr)
        )
    });
    assert_eq!(json["ok"], true, "{json}");
    json
}

fn strings(json: &serde_json::Value, key: &str) -> Vec<String> {
    json[key]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_string())
        .collect()
}

/// `check`'s warnings.
fn warned(json: &serde_json::Value) -> Vec<String> {
    strings(json, "warnings")
}

/// Run `psanim check --json` on `source`; return its warnings (`warned`).
fn check(name: &str, source: &str, extra: &[&str]) -> Vec<String> {
    warned(&run(name, source, extra))
}

/// Forty bars drifting steadily, so every tile of the frame changes a
/// little between any two frames.
const BUSY: &str = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [0.05 0.05 0.1] >> animation
/bars {
  0 1 39 { /i exch def
    i 40 div 0.6 1 sethsbcolor
    i 15 mul now 150 mul add   i 8 mul 10 add   22 14 rectfill
  } for
} def
";

/// The entries of `key` that mention an abrupt change.
fn abrupt(json: &serde_json::Value, key: &str) -> Vec<String> {
    strings(json, key)
        .into_iter()
        .filter(|w| w.contains("abrupt change"))
        .collect()
}

#[test]
fn a_small_pop_in_a_busy_frame_is_a_note_and_under_all_a_warning() {
    let source = format!(
        "{BUSY}/scene {{ bars  now 1 ge {{ 1 1 1 setrgbcolor 300 172 12 12 rectfill }} if }} def"
    );
    // By default: a note, since films change things on purpose.
    let json = run("pop", &source, &[]);
    assert!(abrupt(&json, "warnings").is_empty(), "{json}");
    let notes = abrupt(&json, "notes");
    assert_eq!(notes.len(), 1, "{notes:?}");
    // The square appears between frames 29 and 30, near (300, 300).
    assert!(notes[0].contains("after frame 29"), "{}", notes[0]);
    assert!(notes[0].contains("x 288..320"), "{}", notes[0]);
    assert!(notes[0].contains("`check --all`"), "{}", notes[0]);
    // Under --all: a warning.
    let json = run("pop_all", &source, &["--all"]);
    let warnings = abrupt(&json, "warnings");
    assert_eq!(warnings.len(), 1, "{json}");
    assert!(warnings[0].contains("after frame 29"), "{}", warnings[0]);
    assert!(abrupt(&json, "notes").is_empty(), "{json}");
}

#[test]
fn a_pop_is_found_where_no_sampled_frame_is() {
    // Ten seconds, 300 frames: sixteen sampled frames land nowhere near
    // frame 209, so only the scan of consecutive frames can see it.
    let source = format!(
        "{}/scene {{ bars  now 6.99 ge {{ 1 1 1 setrgbcolor 300 172 12 12 rectfill }} if }} def",
        BUSY.replace("/Duration 2", "/Duration 10")
    );
    let json = run("pop_late", &source, &[]);
    let notes = abrupt(&json, "notes");
    assert!(
        notes.iter().any(|w| w.contains("after frame 209")),
        "{notes:?}"
    );
    // ... and it is reported once: no sample saw it.
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert!(abrupt(&json, "warnings").is_empty(), "{json}");
}

#[test]
fn a_cut_over_half_the_frame_is_a_warning_by_default() {
    let source = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [0.05 0.05 0.1] >> animation
/scene { now 1 ge { 0.9 0.8 0.2 setrgbcolor 0 0 640 360 rectfill } if
         1 1 1 setrgbcolor now 100 mul 20 add 100 30 30 rectfill } def";
    let warnings = check("cut", source, &[]);
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("abrupt change after frame 29")),
        "{warnings:?}"
    );
}

#[test]
fn a_declared_cut_is_not_reported() {
    let cut = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [0.05 0.05 0.1] CUTS >> animation
/scene { now 1 ge { 0.9 0.8 0.2 setrgbcolor 0 0 640 360 rectfill } if
         1 1 1 setrgbcolor now 100 mul 20 add 100 30 30 rectfill
         now 1 ge { 0 0 0 setrgbcolor 300 172 12 12 rectfill } if } def";
    // Unmarked, under --all, the cut is a warning ...
    let json = run("nocut", &cut.replace("CUTS", ""), &["--all"]);
    assert!(!abrupt(&json, "warnings").is_empty(), "{json}");
    // ... and marked at the second where it happens it is not, whatever
    // the options; a note says so.
    for extra in [&[][..], &["--all"][..]] {
        let json = run("cut_marked", &cut.replace("CUTS", "/Cuts [1.0]"), extra);
        assert!(abrupt(&json, "warnings").is_empty(), "{json}");
        let notes = strings(&json, "notes");
        assert!(
            notes.iter().any(|n| n.contains("declared /Cuts")),
            "{notes:?}"
        );
    }
    // A cut declared somewhere else does not excuse this one.
    let json = run(
        "cut_elsewhere",
        &cut.replace("CUTS", "/Cuts [0.5]"),
        &["--all"],
    );
    assert!(!abrupt(&json, "warnings").is_empty(), "{json}");
}

/// Three beats; /b draws nothing on its first frame (t = 1.1 s, frame
/// 33, which no default sample is), so one blank frame sits between two
/// that draw.
const HOLE: &str = "
[ /a 1.1 /b 1 /c 0.9 ] storyboard
<< /Size [640 360] /Duration storylength /FPS 30 /Background [1 1 1] CUTS >> animation
/scene {
  /a { 1 0 0 setrgbcolor 100 100 200 100 rectfill } inbeat
  /b { now 0.02 lt not { 0 1 0 setrgbcolor 100 100 200 100 rectfill } if } inbeat
  /c { 0 0 1 setrgbcolor 100 100 200 100 rectfill now 50 mul 300 add 100 20 20 rectfill } inbeat
} def";

#[test]
fn a_blank_frame_at_a_beat_start_is_found_without_all() {
    let json = run("hole", &HOLE.replace("CUTS", ""), &[]);
    // No sample is the blank frame ...
    assert!(
        json["samples"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["frame"] != 33),
        "{json}"
    );
    // ... but the frames around the beat start are looked at.
    let warnings = warned(&json);
    assert!(
        warnings
            .iter()
            .any(|w| w.starts_with("blank frame [33] (t=1.10s) where storyboard beat /b starts")),
        "{warnings:?}"
    );
    // The cut into /c, a beat with no transition, is the storyboard's own.
    let json = run("hole_all", &HOLE.replace("CUTS", ""), &["--all"]);
    assert!(abrupt(&json, "warnings").is_empty(), "{json}");
    assert!(
        strings(&json, "notes")
            .iter()
            .any(|n| n.contains("where a storyboard beat starts with no transition")),
        "{json}"
    );
    // A dip declared in /Cuts is not reported.
    let json = run("hole_cut", &HOLE.replace("CUTS", "/Cuts [1.1]"), &[]);
    let warnings = warned(&json);
    assert!(
        !warnings.iter().any(|w| w.contains("blank frame")),
        "{warnings:?}"
    );
}

#[test]
fn a_beat_window_does_not_cost_a_stateful_sample_its_pop() {
    // A stateful movie can only go forward. Frame 24 is sampled and its
    // window starts at 22; a beat starts at 25 and its window at 23. Taken
    // in the order of their first frames, the sample still has frame 22,
    // and the pop after frame 24 is judged either way.
    let body = "<< /Size [640 360] /Duration 4.1 /FPS 30 /Background [0.05 0.05 0.1] /Step /step >> animation
/step { } def
/scene {
  0 1 39 { /i exch def i 40 div 0.6 1 sethsbcolor i 15 mul now 150 mul add i 8 mul 10 add 22 14 rectfill } for
  now 0.83 ge { 1 1 1 setrgbcolor 300 172 12 12 rectfill } if } def";
    let board = "[ /a 0.9 [0.06666666666666667 /dissolve] /b 3.2666666666666666 ] storyboard\n";
    let flags = ["--count", "6", "--sweep", "0"];
    let plain = run("stateful_pop", body, &flags);
    let boarded = run("stateful_pop_beats", &format!("{board}{body}"), &flags);
    for json in [&plain, &boarded] {
        let notes = abrupt(json, "notes");
        assert!(notes.iter().any(|n| n.contains("after frame 24")), "{json}");
    }
}

#[test]
fn a_declared_dip_is_clean_however_many_frames_are_sampled() {
    for extra in [&[][..], &["--all"][..], &["--count", "90"][..]] {
        let json = run("dip", &HOLE.replace("CUTS", "/Cuts [1.1]"), extra);
        let warnings = warned(&json);
        assert!(
            !warnings.iter().any(|w| w.contains("blank")),
            "{extra:?}: {warnings:?}"
        );
    }
}

#[test]
fn a_beat_whose_drawing_meets_the_next_is_clean() {
    let json = run(
        "nohole",
        &HOLE.replace("now 0.02 lt not", "true").replace("CUTS", ""),
        &[],
    );
    assert!(warned(&json).is_empty(), "{json}");
}

#[test]
fn a_byte_with_no_glyph_is_reported_with_its_frame() {
    // 0357 is .notdef in StandardEncoding: it draws nothing.
    let source = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
/scene { 0 setgray /Helvetica findfont 40 scalefont setfont
  40 180 moveto (na\\357ve) show  now 100 mul 40 add 60 moveto (ok) show } def";
    let warnings = check("noglyph", source, &[]);
    assert!(
        warnings.iter().any(|w| w.starts_with(
            "frame 0 (t=0.00s): (na?ve) in /Helvetica has a character the font has no glyph for"
        )),
        "{warnings:?}"
    );
    // UTF-8 in a byte font is reported once, by the older warning.
    let source = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
/scene { 0 setgray /Helvetica findfont 40 scalefont setfont
  now 1 ge { 40 180 moveto (2\u{3c0}r) show } if  now 100 mul 40 add 60 moveto (ok) show } def";
    let warnings = check("utf8", source, &[]);
    assert_eq!(
        warnings.iter().filter(|w| w.contains("/Helvetica")).count(),
        1,
        "{warnings:?}"
    );
    // ... with the frame a sample first drew it in.
    assert!(
        warnings
            .iter()
            .any(|w| w.ends_with("(first drawn in a sampled frame at frame 31, t=1.03s)")),
        "{warnings:?}"
    );
    // A byte with no glyph in the same font is still its own warning.
    let both = source.replace("(ok) show", "(ok) show 40 120 moveto (na\\357ve) show");
    let warnings = check("utf8_and_byte", &both, &[]);
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("(na?ve) in /Helvetica has a character")),
        "{warnings:?}"
    );
}

#[test]
fn text_held_past_an_edge_is_reported_and_text_on_its_way_is_not() {
    let source = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont
  560 300 moveto (Axis label) show
  now 300 mul 100 sub 100 moveto (sliding) show
  -500 50 moveto (parked) show
  20 200 moveto (inside) show } def";
    let warnings = check("edge", source, &[]);
    let edge: Vec<&String> = warnings
        .iter()
        .filter(|w| w.contains("runs past"))
        .collect();
    assert_eq!(edge.len(), 1, "{warnings:?}");
    assert!(
        edge[0]
            .starts_with("frame 0 (t=0.00s): the text (Axis label) runs past the right edge by 48"),
        "{edge:?}"
    );
}

#[test]
fn type_too_small_to_read_is_reported_and_growing_type_is_not() {
    let source = "
<< /Size [1280 720] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
/scene { 0 setgray
  /Helvetica findfont 8 scalefont setfont 100 300 moveto (tiny footnote) show
  /Helvetica findfont 30 scalefont setfont 100 400 moveto (Big enough) show
  /Helvetica findfont now 40 mul 1 add scalefont setfont 100 500 moveto (growing) show } def";
    let warnings = check("small", source, &[]);
    let small: Vec<&String> = warnings
        .iter()
        .filter(|w| w.starts_with("type too small"))
        .collect();
    assert_eq!(small.len(), 1, "{warnings:?}");
    assert!(
        small[0].contains("(tiny footnote) at 8.0 from t=0.00s"),
        "{small:?}"
    );
    assert!(
        !small[0].contains("growing") && !small[0].contains("Big"),
        "{small:?}"
    );
}

/// A tracked line is one string to `check`, at its tracked width: judged for
/// its size and its place once it holds, not while it tracks out (#34).
#[test]
fn a_tracked_line_is_judged_as_one_string() {
    let src = |size: f64, x: f64, track: &str| {
        format!(
            "<< /Size [320 180] /Duration 3 /FPS 30 /Background [0 0 0] >> animation /pktype use
             /l [ (SPACED) ] [ {x} 80 300 40 ] << /Size {size} >> textflow 0 get def
             /scene {{ 1 1 1 setrgbcolor l /whole 0 << /Motion /fade /Track {track} >> kinetic }} def"
        )
    };
    let text = |w: Vec<String>| -> Vec<String> {
        w.into_iter().filter(|w| w.contains("(SPACED)")).collect()
    };
    let small = text(check("tracked-small", &src(2.0, 20.0, "0.4"), &[]));
    assert_eq!(small.len(), 1, "{small:?}");
    assert!(small[0].starts_with("type too small"), "{small:?}");
    // 24 units a letter, some 105 wide as it is: only the tracking takes it
    // past the right edge.
    let cut = text(check("tracked-cut", &src(24.0, 180.0, "1.2"), &[]));
    assert_eq!(cut.len(), 1, "{cut:?}");
    assert!(cut[0].contains("the right edge"), "{cut:?}");
    let fits = text(check("tracked-fits", &src(24.0, 180.0, "0"), &[]));
    assert!(fits.is_empty(), "{fits:?}");
    let moving = text(check(
        "tracked-moving",
        &src(24.0, 180.0, "now 0.6 mul"),
        &[],
    ));
    assert!(moving.is_empty(), "{moving:?}");
}

/// Outlined type is text to `check` though its inside is empty, and a line
/// turned to run up the page is judged where it stands (#34).
#[test]
fn outlined_and_turned_lines_are_judged_as_text() {
    let src = |size: f64, y: f64, opts: &str| {
        format!(
            "<< /Size [320 180] /Duration 3 /FPS 30 /Background [0 0 0] >> animation /pktype use
             /l [ (OUTLINED) ] [ 100 {y} 60 300 ] << /Size {size} /Turn 90 {opts} >> textflow 0 get def
             /scene {{ 1 1 1 setrgbcolor l showline }} def"
        )
    };
    for opts in ["", "/Outline 0.04"] {
        let text = |size: f64, y: f64| -> Vec<String> {
            check("outlined", &src(size, y, opts), &[])
                .into_iter()
                .filter(|w| w.contains("(OUTLINED)"))
                .collect()
        };
        let small = text(2.0, 20.0);
        assert_eq!(small.len(), 1, "{opts}: {small:?}");
        assert!(small[0].starts_with("type too small"), "{opts}: {small:?}");
        let cut = text(24.0, 100.0);
        assert_eq!(cut.len(), 1, "{opts}: {cut:?}");
        assert!(cut[0].contains("the top edge"), "{opts}: {cut:?}");
        let fits = text(24.0, 20.0);
        assert!(fits.is_empty(), "{opts}: {fits:?}");
    }
}

#[test]
fn text_clipped_away_is_not_judged() {
    // Drawn half off the right edge, but clipped to a band it is not in:
    // nothing of it shows.
    let source = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
/scene { 0 setgray gsave 0 50 640 100 rectclip
  /Helvetica findfont 30 scalefont setfont 600 20 moveto (hidden) show
  /Helvetica findfont 4 scalefont setfont 20 20 moveto (tiny hidden) show grestore
  now 100 mul 100 add 200 50 50 rectfill } def";
    let warnings = check("clipped", source, &[]);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn text_cut_at_each_edge_is_reported() {
    // Held past each edge by more than a quarter of its em. On the right,
    // the edge falls in the gap between the last two letters (at the
    // preview's two units a pixel), so the strip has to look past it.
    let source = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont
  -20 200 moveto (Left) show
  (MMMMMWWW) dup stringwidth pop 640 exch sub 30 add 150 moveto show
  250 -5 moveto (Bottom) show
  250 345 moveto (Top) show
  now 100 mul 100 add 100 20 20 rectfill } def";
    let warnings = check("edges", source, &[]);
    for (text, edge) in [
        ("Left", "left"),
        ("MMMMMWWW", "right"),
        ("Bottom", "bottom"),
        ("Top", "top"),
    ] {
        assert!(
            warnings
                .iter()
                .any(|w| w.contains(&format!("the text ({text}) runs past the {edge} edge"))),
            "{text}: {warnings:?}"
        );
    }
}

#[test]
fn text_a_window_cuts_short_of_the_edge_is_not_cut_off() {
    // An odometer's wheel: the digits above and below the one in front are
    // clipped to the window, but their boxes (which PSCat records without
    // the clip) run past the canvas's top and bottom.
    let wheel = "
<< /Size [120 88] /Duration 2 /FPS 30 /Background [0.2 0.2 0.22] >> animation
/scene { 0 setgray 0 87 120 1 rectfill
  gsave 40 14 40 60 rectclip 0.06 setgray 40 14 40 60 rectfill
  0.96 setgray /Helvetica-Bold findfont 47 scalefont setfont
  50 70 moveto (9) show 50 27 moveto (0) show 50 -16 moveto (1) show grestore
  now 10 mul 2 4 4 rectfill } def";
    let warnings = check("wheel", wheel, &[]);
    assert!(
        !warnings.iter().any(|w| w.contains("runs past")),
        "{warnings:?}"
    );
    // The same digits unclipped are cut off at the canvas's edges.
    let warnings = check(
        "wheel_open",
        &wheel.replace("40 14 40 60 rectclip", ""),
        &[],
    );
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("the text (9) runs past the top edge")),
        "{warnings:?}"
    );
}

/// A reel of two clips, the second of which draws nothing for its first
/// two frames: GAP is when it starts drawing, WRAP wraps the reel.
const REEL: &str = "
/first-clip { 0.9 0.3 0.2 setrgbcolor 100 100 400 300 rectfill } def
/second-clip { GAP 9 { 0.2 0.6 0.9 setrgbcolor 300 200 400 300 rectfill } during } def
/film [ [3.1 /first-clip] [2.9 /second-clip] ] def
<< /Size [800 600] /Duration film reelduration 1 add /FPS 30 STEP >> animation
/step { } def
/scene { 1 100 { film reel } WRAP } def";

#[test]
fn a_blank_frame_at_a_reel_clip_start_is_found_without_all() {
    let src = REEL.replace("WRAP", "during");
    for (name, step) in [("reel_gap", ""), ("reel_gap_stateful", "/Step /step")] {
        let src = src.replace("GAP", "0.05").replace("STEP", step);
        for flags in [&[][..], &["--sweep", "0"][..]] {
            let json = run(name, &src, flags);
            // The reel starts at 1 s, its second clip 3.1 s later.
            assert_eq!(json["reel_scan"]["clip_starts"], 1, "{json}");
            let warnings = warned(&json);
            assert!(
                warnings
                    .iter()
                    .any(|w| w.contains("where a reel's clip starts at 4.10s")),
                "{name} {flags:?}: {warnings:?}"
            );
        }
    }
    // A clip that draws from its first frame is clean.
    let json = run(
        "reel_nogap",
        &src.replace("GAP", "0").replace("STEP", ""),
        &["--sweep", "0"],
    );
    assert!(warned(&json).is_empty(), "{json}");
    // A dip declared in /Cuts is not reported.
    let json = run(
        "reel_dip",
        &src.replace("GAP", "0.05").replace("STEP", "/Cuts [4.1]"),
        &["--sweep", "0"],
    );
    assert!(warned(&json).is_empty(), "{json}");
}

/// Ten seconds at 10 frames a second. A reel of two clips, the first CLIP
/// seconds long and drawing until CUT, the second drawing from GAP; and a
/// storyboard of BEATS, whose starts `check` also looks around.
const EDGES: &str = "
[ BEATS ] storyboard
<< /Size [320 240] /Duration 10 /FPS 10 /Background [1 1 1] STEP >> animation
/step { } def
/first-clip { 0 CUT { 0.9 0.3 0.2 setrgbcolor 50 50 200 100 rectfill } during } def
/second-clip { GAP 99 { 0.2 0.6 0.9 setrgbcolor 60 60 200 100 rectfill } during } def
/film [ [CLIP /first-clip] [99 /second-clip] ] def
/scene { film reel } def";

/// Two beats, /a lasting LEN seconds and drawing until CUT, /b drawing from
/// GAP.
const BEAT_EDGES: &str = "
[ /a LEN /b 99 ] storyboard
<< /Size [320 240] /Duration 10 /FPS 10 /Background [1 1 1] STEP >> animation
/step { } def
/scene {
  /a { 0 CUT { 1 0 0 setrgbcolor 50 50 200 100 rectfill } during } inbeat
  /b { GAP 99 { 0 1 0 setrgbcolor 60 60 200 100 rectfill } during } inbeat
} def";

/// The `blank frame` warnings `check --sweep 0` gives for `src`, as a pure
/// and as a stateful movie, after making sure no sample is `frame` (so only
/// the look around a start can find it).
fn blank_warnings(name: &str, src: &str, frame: u64) -> Vec<Vec<String>> {
    ["", "/Step /step"]
        .iter()
        .map(|step| {
            let json = run(name, &src.replace("STEP", step), &["--sweep", "0"]);
            assert!(
                json["samples"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|s| s["frame"] != frame),
                "{name}: {json}"
            );
            warned(&json)
                .into_iter()
                .filter(|w| w.starts_with("blank frame"))
                .collect()
        })
        .collect()
}

#[test]
fn a_blank_frame_at_a_clip_start_near_a_beat_start_is_found() {
    // (beats, clip length, blank frame, the clip start the warning names):
    // a clip starting two frames after a beat start, whose look the beat's
    // does not cover, and two frames before one.
    for (beats, clip, frame, at) in [
        ("/a 1 /b 9", "1.2", 12, "1.20s"),
        ("/a 1.2 /b 8.8", "1", 10, "1.00s"),
    ] {
        let src = EDGES
            .replace("BEATS", beats)
            .replace("CLIP", clip)
            .replace("CUT", "99")
            .replace("GAP", "0.05");
        for warnings in blank_warnings("near_beat", &src, frame) {
            assert!(
                warnings.len() == 1
                    && warnings[0].starts_with(&format!("blank frame [{frame}]"))
                    && warnings[0].contains(&format!("where a reel's clip starts at {at}")),
                "{beats} {clip}: {warnings:?}"
            );
        }
    }
    // A clip starting one frame after a beat start, both looks finding the
    // same blank frame: it is reported once.
    let src = EDGES
        .replace("BEATS", "/a 1 /b 9")
        .replace("CLIP", "1.1")
        .replace("CUT", "99")
        .replace("GAP", "0.05");
    for warnings in blank_warnings("one_frame_from_beat", &src, 11) {
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].starts_with("blank frame [11]"), "{warnings:?}");
    }
}

#[test]
fn a_blank_frame_at_a_start_near_the_movie_s_ends_is_found() {
    // (start, cut, gap, blank frame): a start on the second frame; on the
    // third from last; and on the last, after a span cut short.
    let cases = [
        ("0.1", "99", "0.05", 1, "0.10s"),
        ("9.8", "99", "0.05", 98, "9.80s"),
        ("9.9", "9.75", "0", 98, "9.90s"),
    ];
    for (start, cut, gap, frame, at) in cases {
        let src = EDGES
            .replace("BEATS", "/a 99")
            .replace("CLIP", start)
            .replace("CUT", cut)
            .replace("GAP", gap);
        for warnings in blank_warnings("clip_edge", &src, frame) {
            assert!(
                warnings.len() == 1
                    && warnings[0].starts_with(&format!("blank frame [{frame}]"))
                    && warnings[0].contains(&format!("where a reel's clip starts at {at}")),
                "clip at {start}: {warnings:?}"
            );
        }
        let src = BEAT_EDGES
            .replace("LEN", start)
            .replace("CUT", cut)
            .replace("GAP", gap);
        for warnings in blank_warnings("beat_edge", &src, frame) {
            assert!(
                warnings.len() == 1
                    && warnings[0].starts_with(&format!("blank frame [{frame}]"))
                    && warnings[0].contains(&format!("where storyboard beat /b starts at {at}")),
                "beat at {start}: {warnings:?}"
            );
        }
    }
}

#[test]
fn a_held_component_s_reel_is_found_once() {
    // Held after its run, the component's clock stops while the movie's
    // goes on: the frames that hold it must not each report a clip start.
    let src = "<< /Size [640 360] /Duration 10 /FPS 30 /Background [1 1 1] >> animation
/sub << /Size [100 100] /Duration 2
  /Setup { /a { 0.9 0.2 0.2 setrgbcolor 0 0 100 100 rectfill } def
           /b { 0.2 0.2 0.9 setrgbcolor 0 0 100 100 rectfill } def
           /film [ [1 /a] [1 /b] ] def }
  /Scene { film reel } >> component
/scene { 0 setgray 300 300 20 20 rectfill
  /sub << /Box [100 100 200 200] /At 1 /After /hold >> place } def";
    for step in ["", "/Step /step "] {
        let src = src.replace(
            "/Background [1 1 1]",
            &format!("/Background [1 1 1] {step}"),
        ) + if step.is_empty() {
            ""
        } else {
            "\n/step { } def"
        };
        let json = run("held_reel", &src, &["--sweep", "0"]);
        assert_eq!(json["reel_scan"]["clip_starts"], 1, "{step}: {json}");
        assert!(
            !strings(&json, "notes")
                .iter()
                .any(|n| n.contains("reel clip start")),
            "{step}: {json}"
        );
    }
}

#[test]
fn a_declared_type_floor_and_bleed_quiet_the_text_checks() {
    let source = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] KEYS >> animation
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont 560 300 moveto (Axis label) show
  /Helvetica findfont 3 scalefont setfont 100 100 moveto (miniature) show
  now 100 mul 100 add 200 50 50 rectfill } def";
    let warnings = check("undeclared", &source.replace("KEYS", ""), &[]);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    // The floor is the movie's own: type under it still warns.
    let warnings = check(
        "floor",
        &source.replace("KEYS", "/TypeFloor 3 /Bleed [0 2]"),
        &[],
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    let warnings = check(
        "floor4",
        &source.replace("KEYS", "/TypeFloor 4 /Bleed [0 2]"),
        &[],
    );
    assert!(
        warnings.len() == 1 && warnings[0].contains("its /TypeFloor"),
        "{warnings:?}"
    );
    // A declared floor may be a room's, well over 3%: the advice is the floor.
    assert!(
        warnings[0].contains("to the floor or over") && !warnings[0].contains("3%"),
        "{warnings:?}"
    );
    // A bleed elsewhere in the film does not excuse this one.
    let warnings = check(
        "bleed_elsewhere",
        &source.replace("KEYS", "/TypeFloor 3 /Bleed [5 6]"),
        &[],
    );
    assert!(
        warnings.len() == 1 && warnings[0].contains("runs past the right edge"),
        "{warnings:?}"
    );
}

#[test]
fn a_type_floor_span_holds_only_in_its_seconds() {
    // The miniature shows from 0 to 2 s, a second label from 1 s.
    let source = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] KEYS >> animation
/scene { 0 setgray /Helvetica findfont 3 scalefont setfont 100 100 moveto (miniature) show
  now 1 ge { /Helvetica findfont 3.5 scalefont setfont 100 150 moveto (later) show } if
  now 100 mul 100 add 200 50 50 rectfill } def";
    let warnings = check(
        "span_all",
        &source.replace("KEYS", "/TypeFloor [0 2 3]"),
        &[],
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    // A span elsewhere leaves the canvas's own floor.
    let warnings = check(
        "span_elsewhere",
        &source.replace("KEYS", "/TypeFloor [5 6 3]"),
        &[],
    );
    assert!(
        warnings.len() == 1
            && warnings[0].contains("(miniature) at 3.0")
            && warnings[0].contains("1.2% of the canvas"),
        "{warnings:?}"
    );
    // Two spans, two floors: each string is named with the floor it missed.
    let warnings = check(
        "span_two",
        &source.replace("KEYS", "/TypeFloor [0 0.9 3.5 0.9 2 4]"),
        &[],
    );
    assert!(
        warnings.len() == 1
            && warnings[0].contains("(miniature) at 3.0 from t=0.00s (under 3.5)")
            && warnings[0].contains("(later) at 3.5 from t=1.")
            && warnings[0].contains("(under 4.0)")
            && warnings[0].contains("the floor in force"),
        "{warnings:?}"
    );
    // Where spans overlap, the smallest floor holds.
    let warnings = check(
        "span_overlap",
        &source.replace("KEYS", "/TypeFloor [0 2 3 0 2 8]"),
        &[],
    );
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn text_a_motion_moves_is_judged_where_it_is_placed() {
    // One label drawn inside the canvas and pushed past its right edge,
    // one drawn past the edge and pulled in, both held there.
    let source = "
/pkmotion use
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] MODE >> animation
motions /push { pop << /dx 50 >> } put
motions /pull { pop << /dx -300 >> } put
/scene { SETUP 0 setgray /Helvetica findfont 30 scalefont setfont
  0.5 /push { 470 300 moveto (Pushed off) show } motion
  0.5 /pull { 700 100 moveto (Pulled in) show } motion
  now 100 mul 100 add 200 50 50 rectfill } def";
    for (name, mode, setup) in [
        ("moved_pure", "", ""),
        ("moved_stateful", "/Step /step", ""),
        // A persistent movie paints over its last tick: erase it here.
        (
            "moved_persistent",
            "/Persist true",
            "1 setgray 0 0 640 360 rectfill",
        ),
    ] {
        let mut text = source.replace("MODE", mode).replace("SETUP", setup);
        if mode == "/Step /step" {
            text.push_str("\n/step { } def");
        }
        let warnings = check(name, &text, &[]);
        assert!(
            warnings.len() == 1 && warnings[0].contains("(Pushed off) runs past the right edge"),
            "{name}: {warnings:?}"
        );
    }
}

#[test]
fn a_motion_s_rise_nesting_and_scale_move_its_text() {
    // Raised: pushed up past the top. Twice: two nested pushes of 30
    // reach past the right edge, one alone does not. Shrunk: a tenth of
    // its size, too small to read.
    let source = "
/pkmotion use
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
motions /up { pop << /dy 15 >> } put
motions /half { pop << /dx 30 >> } put
motions /tiny { pop << /scale 0.1 >> } put
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont
  0.5 /up { 100 330 moveto (Raised) show } motion
  0.5 /half { 0.5 /half { 540 100 moveto (Twice) show } motion } motion
  0.5 /tiny { 300 200 moveto (Shrunk) show } motion
  now 100 mul 100 add 200 50 50 rectfill } def";
    let warnings = check("moved_more", source, &[]);
    assert!(
        warnings.len() == 3
            && warnings[0].contains("(Raised) runs past the top edge")
            && warnings[1].contains("(Twice) runs past the right edge")
            && warnings[2].contains("(Shrunk) at 3.0"),
        "{warnings:?}"
    );
}

#[test]
fn an_erase_forgets_where_motions_moved_text() {
    // A motion's text is erased; the label drawn after it, past the right
    // edge, is not moved by that motion. In a persistent movie the erase
    // runs each tick, after the last tick's motion.
    let source = "
/pkmotion use
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] MODE >> animation
motions /pull { pop << /dx -200 >> } put
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont
  BEFORE erasepage 1 setgray 0 0 640 360 rectfill 0 setgray AFTER
  560 300 moveto (Stays put) show
  now 100 mul 100 add 200 50 50 rectfill } def";
    let motion = "0.5 /pull { 100 100 moveto (Gone) show } motion";
    for (name, mode, before, after) in [
        ("erased_pure", "", motion, ""),
        ("erased_persistent", "/Persist true", "", motion),
    ] {
        let text = source
            .replace("MODE", mode)
            .replace("BEFORE", before)
            .replace("AFTER", after);
        let warnings = check(name, &text, &[]);
        assert!(
            warnings.len() == 1 && warnings[0].contains("(Stays put) runs past the right edge"),
            "{name}: {warnings:?}"
        );
    }
    // An erase inside an open motion: its body's text after the erase is
    // still the motion's.
    let inside = "
/pkmotion use
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
motions /push { pop << /dx 50 >> } put
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont
  100 100 moveto (First) show
  0.5 /push { erasepage 470 300 moveto (Pushed off) show } motion
  now 100 mul 100 add 200 50 50 rectfill } def";
    let warnings = check("erased_inside", inside, &[]);
    assert!(
        warnings.len() == 1 && warnings[0].contains("(Pushed off) runs past the right edge"),
        "{warnings:?}"
    );
}

#[test]
fn a_turn_undone_by_an_outer_motion_leaves_the_box_as_it_was() {
    // A label turned 45 degrees and back: its box is where it was drawn,
    // well under the top edge, not the upright box of the upright box of
    // the turned one, which reached past it to the mark there (#596).
    let source = "
/pkmotion use
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
motions /cw { pop << /rotate 45 >> } put
motions /ccw { pop << /rotate -45 >> } put
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont
  0.5 /ccw { 0.5 /cw { 220 282 moveto (Turn back) show } motion } motion
  290 345 20 15 rectfill
  now 100 mul 100 add 100 50 50 rectfill } def";
    let warnings = check("turned_back", source, &[]);
    assert!(warnings.is_empty(), "{warnings:?}");
}

#[test]
fn a_new_page_device_forgets_where_motions_moved_text() {
    // As `erasepage` does (#596): the label drawn after it, past the right
    // edge, is not moved by the motion before it, whether the device stays
    // or a `grestore` puts the old one back.
    let source = "
/pkmotion use
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
motions /pull { pop << /dx -200 >> } put
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont
  0.5 /pull { 100 100 moveto (Gone) show } motion
  DEVICE 1 setgray 0 0 640 360 rectfill
  0 setgray /Helvetica findfont 30 scalefont setfont
  560 300 moveto (Stays put) show
  now 100 mul 100 add 200 50 50 rectfill } def";
    for (name, device) in [
        ("device_set", "<< >> setpagedevice"),
        ("device_restored", "gsave << >> setpagedevice grestore"),
    ] {
        let warnings = check(name, &source.replace("DEVICE", device), &[]);
        assert!(
            warnings.len() == 1 && warnings[0].contains("(Stays put) runs past the right edge"),
            "{name}: {warnings:?}"
        );
    }
    // A motion under a device that `grestore` then takes back: the record
    // it moved is gone (the prelude cannot see the restore), and its range
    // runs past the shorter record now, so it moves nothing.
    let restored_after = "
/pkmotion use
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
motions /pull { pop << /dx -200 >> } put
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont
  gsave << >> setpagedevice 1 setgray 0 0 640 360 rectfill
  0 setgray /Helvetica findfont 30 scalefont setfont
  0.5 /pull { 100 100 moveto (Gone) show 100 150 moveto (Also gone) show } motion
  grestore 1 setgray 0 0 640 360 rectfill
  0 setgray /Helvetica findfont 30 scalefont setfont
  560 300 moveto (Stays put) show
  now 100 mul 100 add 200 50 50 rectfill } def";
    let warnings = check("device_restored_after", restored_after, &[]);
    assert!(
        warnings.len() == 1 && warnings[0].contains("(Stays put) runs past the right edge"),
        "{warnings:?}"
    );
    // A new device inside an open motion: its body's text after it is
    // still the motion's.
    let inside = "
/pkmotion use
<< /Size [640 360] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
motions /push { pop << /dx 50 >> } put
/scene { 0 setgray /Helvetica findfont 30 scalefont setfont
  100 100 moveto (First) show
  0.5 /push { << >> setpagedevice 0 setgray /Helvetica findfont 30 scalefont setfont
    470 300 moveto (Pushed off) show } motion
  now 100 mul 100 add 200 50 50 rectfill } def";
    let warnings = check("device_inside", inside, &[]);
    assert!(
        warnings.len() == 1 && warnings[0].contains("(Pushed off) runs past the right edge"),
        "{warnings:?}"
    );
}

#[test]
fn bad_type_floor_or_bleed_is_an_error() {
    let dir = std::env::temp_dir().join(format!("psanim-check-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (key, value) in [
        ("TypeFloor", "-1"),
        ("TypeFloor", "(big)"),
        ("TypeFloor", "[1 2]"),
        ("TypeFloor", "[2 1 3]"),
        ("TypeFloor", "[0 1 -3]"),
        ("Bleed", "[1]"),
        ("Bleed", "[3 2]"),
    ] {
        let path = dir.join(format!("bad{key}.ps"));
        std::fs::write(
            &path,
            format!("<< /Size [64 64] /Duration 1 /{key} {value} >> animation /scene {{ }} def"),
        )
        .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg("check")
            .arg(&path)
            .output()
            .expect("psanim runs");
        assert!(!out.status.success(), "{key} {value}");
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(&format!("/{key}")),
            "{key} {value}"
        );
    }
}

#[test]
fn bad_cuts_are_an_error() {
    let dir = std::env::temp_dir().join(format!("psanim-check-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("badcuts.ps");
    std::fs::write(
        &path,
        "<< /Size [64 64] /Duration 1 /Cuts (soon) >> animation /scene { } def",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .arg("check")
        .arg(&path)
        .output()
        .expect("psanim runs");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("/Cuts"));
}

#[test]
fn a_wipe_is_motion_not_a_pop() {
    // An edge crossing the frame at 160 units a frame changes each tile
    // for one pair only, tile after tile.
    let source = "
<< /Size [640 360] /Duration 1 /FPS 30 /Background [0.05 0.05 0.1] >> animation
/scene { 1 1 1 setrgbcolor 0 0 now 4800 mul 360 rectfill } def";
    let warnings = check("wipe", source, &[]);
    assert!(
        !warnings.iter().any(|w| w.contains("abrupt")),
        "{warnings:?}"
    );
}

#[test]
fn a_readout_that_changes_in_steps_is_a_note() {
    // A marker that hops 20 units every ten frames, always in the same
    // place: a counter, not an accident.
    let source = format!(
        "{BUSY}/scene {{ bars 1 1 1 setrgbcolor frame 10 idiv 20 mul 300 add 172 12 12 rectfill }} def"
    );
    let json = run("readout", &source, &["--all"]);
    let warnings = warned(&json);
    assert!(
        !warnings.iter().any(|w| w.contains("abrupt")),
        "{warnings:?}"
    );
    let notes = strings(&json, "notes");
    assert!(
        notes.iter().any(|n| n.contains("changes in steps")),
        "{notes:?}"
    );
}

#[test]
fn typing_moves_and_a_still_picture_does_not() {
    // type.md's typing example (#458): the line changes in steps, and every
    // sampled frame happens to equal the one after it, but the sampled
    // frames differ. `--sweep 0` leaves only the samples to judge by.
    let typing = "
<< /Size [640 360] /Duration 6 /FPS 30 /Background [0.03 0.05 0.04] >> animation
/pktype use
/line (git push origin main) 11 << /Think 0.4 /Slips [5] >> typingplan def
/scene { /mono 28 face /good ink 40 200 moveto (> ) show line now typedat show } def
";
    let json = run("typing", typing, &["--sweep", "0"]);
    assert!(
        json["samples"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["motion"].as_f64() == Some(0.0)),
        "the test needs samples that equal their next frame: {json}"
    );
    let warnings = warned(&json);
    assert!(
        !warnings.iter().any(|w| w.contains("nothing moves")),
        "{warnings:?}"
    );
    let still = "<< /Size [320 180] /Duration 2 >> animation
/scene { 1 0 0 setrgbcolor 10 10 100 100 rectfill } def";
    let warnings = check("still", still, &[]);
    assert!(
        warnings.iter().any(|w| w.contains("nothing moves")),
        "{warnings:?}"
    );
}

#[test]
fn steady_fast_motion_is_not_flagged() {
    // Twenty units a frame, a third of the way across a tile at preview
    // size: fast, and the same in every pair.
    let source = "
<< /Size [640 360] /Duration 1 /FPS 30 /Background [0.05 0.05 0.1] >> animation
/scene {
  0 1 11 { /i exch def
    i 12 div 0.6 1 sethsbcolor
    i 20 mul now 500 mul add  i 28 mul 10 add  30 20 rectfill
  } for
  1 1 1 setrgbcolor  now 600 mul 20 add 300 20 20 rectfill
} def";
    let warnings = check("steady", source, &[]);
    assert!(
        !warnings.iter().any(|w| w.contains("abrupt change")),
        "{warnings:?}"
    );
}

#[test]
fn a_fade_is_not_flagged() {
    let source = "
<< /Size [640 360] /Duration 2 /FPS 30 /Background [0 0 0] >> animation
/scene { 1 1 1 setrgbcolor 0.5 { 200 100 120 90 rectfill } faded } def";
    let warnings = check("fade", source, &[]);
    assert!(
        !warnings.iter().any(|w| w.contains("abrupt")),
        "{warnings:?}"
    );
}

const LEAK: &str = "
<< /Size [200 100] /Duration 2 /FPS 10 >> animation
/buf 4 string def
buf 0 65 put
/scene {
  1 1 1 setrgbcolor 20 20 100 40 rectfill
  buf 0 buf 0 get 1 add put
  buf 0 get 255 div 0 0 setrgbcolor 130 20 40 40 rectfill
} def";

#[test]
fn a_write_into_a_setup_string_is_reported() {
    let warnings = check("leak", LEAK, &[]);
    let leak: Vec<_> = warnings.iter().filter(|w| w.contains("string")).collect();
    assert_eq!(leak.len(), 1, "{warnings:?}");
    assert!(leak[0].contains("`buf`"), "{}", leak[0]);
    assert!(leak[0].contains("dup length string copy"), "{}", leak[0]);
}

#[test]
fn a_string_inside_a_dictionary_is_found_too() {
    let source = LEAK
        .replace(
            "/buf 4 string def\nbuf 0 65 put",
            "/state << /buf 4 string >> def\nstate /buf get 0 65 put",
        )
        .replace(
            "buf 0 buf 0 get 1 add put",
            "state /buf get 0 state /buf get 0 get 1 add put",
        )
        .replace("buf 0 get 255", "state /buf get 0 get 255");
    let warnings = check("leakdict", &source, &[]);
    assert!(
        warnings.iter().any(|w| w.contains("`state/buf`")),
        "{warnings:?}"
    );
}

#[test]
fn a_scene_that_copies_the_string_first_is_clean() {
    let source = LEAK.replace(
        "/scene {\n",
        "/scene {\n  /buf buf dup length string copy def\n",
    );
    let warnings = check("noleak", &source, &[]);
    assert!(
        !warnings.iter().any(|w| w.contains("string")),
        "{warnings:?}"
    );
}

#[test]
fn a_string_only_read_is_clean() {
    let source = "
<< /Size [200 100] /Duration 1 /FPS 10 >> animation
/label (hello) def
/scene { 1 1 1 setrgbcolor /Helvetica findfont 20 scalefont setfont 10 40 moveto label show } def";
    let warnings = check("readonly", source, &[]);
    assert!(
        !warnings.iter().any(|w| w.contains("string")),
        "{warnings:?}"
    );
}

#[test]
fn a_stateful_movie_may_keep_state_in_a_string() {
    // Strings are exempt from rollback, which a stateful movie knows about
    // (modes.md says not to keep state in them); `check` does not second-guess.
    let source = "
<< /Size [200 100] /Duration 1 /FPS 10 >> animation
/buf 4 string def
/step { buf 0 buf 0 get 1 add put } def
/scene { 1 1 1 setrgbcolor 20 20 100 40 rectfill } def";
    let warnings = check("stateful", source, &[]);
    assert!(
        !warnings.iter().any(|w| w.contains("string")),
        "{warnings:?}"
    );
}

/// A looping movie whose picture steps (a beat) every 0.25 s while a
/// disc goes round: every step is as big as the join.
const BEAT_LOOP: &str = "
<< /Size [320 180] /Duration 8 /FPS 30 /Loop true /Background [0.05 0.05 0.1] >> animation
/scene {
  1 1 1 setrgbcolor
  now 4 mul floor cvi 2 mod 0 eq { 40 40 100 100 rectfill } { 180 40 100 100 rectfill } ifelse
  0.3 0.6 1 setrgbcolor 160 90 translate now 45 mul rotate 60 0 6 0 360 arc fill
} def";

#[test]
fn a_join_like_the_beats_elsewhere_is_not_a_seam() {
    let json = run("beat_loop", BEAT_LOOP, &[]);
    let warnings = warned(&json);
    assert!(!warnings.iter().any(|w| w.contains("loop")), "{warnings:?}");
    // Eight seconds of 0.25 s steps: the join is one of them, and a note
    // says it was weighed against them.
    let notes = strings(&json, "notes");
    assert!(
        notes.iter().any(|n| n.contains("not taken as a seam")),
        "{notes:?}"
    );
}

#[test]
fn a_join_unlike_anything_else_is_a_seam() {
    // A disc going steadily round, 45 degrees a second over eight
    // seconds: it ends 360 degrees on, a whole turn. Change that to 50 and
    // it does not close, and nothing else in the film steps.
    let closing = "
<< /Size [320 180] /Duration 8 /FPS 30 /Loop true /Background [0.05 0.05 0.1] >> animation
/scene { 0.3 0.6 1 setrgbcolor 160 90 translate now RATE mul rotate 60 0 20 0 360 arc fill
         1 1 1 setrgbcolor 90 0 12 0 360 arc fill } def";
    let warnings = check("seam_ok", &closing.replace("RATE", "45"), &[]);
    assert!(!warnings.iter().any(|w| w.contains("loop")), "{warnings:?}");
    let warnings = check("seam_bad", &closing.replace("RATE", "50"), &[]);
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("the loop does not close")),
        "{warnings:?}"
    );
}

#[test]
fn a_fixed_sweep_covers_the_same_pairs_every_run() {
    let src = "<< /Size [64 48] /Duration 20 /FPS 24 >> animation
        /scene { 0 0 0 setrgbcolor 0 0 64 48 rectfill
                 1 setgray now 3 mul 64 fmod 20 4 0 360 arc fill } def";
    let a = run("sweep_fixed", src, &["--sweep", "2"]);
    let b = run("sweep_fixed", src, &["--sweep", "2"]);
    assert_eq!(a["pop_scan"]["stretches"], 2, "{a}");
    assert_eq!(a["pop_scan"]["sized_by"], "flag");
    assert_eq!(a["pop_scan"]["pairs_judged"], b["pop_scan"]["pairs_judged"]);
    assert_eq!(warned(&a), warned(&b));
    // None at all is no "too slow" note: it was asked for.
    let z = run("sweep_none", src, &["--sweep", "0"]);
    assert!(
        !strings(&z, "notes").iter().any(|n| n.contains("too slow")),
        "{z}"
    );
    // Sized by time, it says so.
    assert_eq!(run("sweep_time", src, &[])["pop_scan"]["sized_by"], "time");
}

/// `--sweep N` looks around every beat start however slow the frames are,
/// so the gallery's check, run beside a render (#417), sees the same frames
/// on a busy machine as on an idle one.
#[test]
fn a_fixed_sweep_looks_around_every_beat_start() {
    // Six beat starts, five frames each, at about 200 ms a frame on an M4:
    // six seconds, three times the 2 s the look is given by default.
    let src = "[ /a 1 /b 1 /c 1 /d 1 /e 1 /f 1 /g 1 ] storyboard
        << /Size [64 48] /Duration storylength /FPS 10 /Background [1 1 1] >> animation
        /scene { 0 1 8000000 { pop } for
                 0 setgray now 8 mul 40 fmod 10 8 8 rectfill } def";
    let timed = run("beats_timed", src, &["--count", "2"]);
    assert_eq!(timed["beat_scan"]["beats"], 6, "{timed}");
    assert!(
        timed["beat_scan"]["skipped"].as_u64().unwrap() > 0,
        "the premise: the default look runs out of time here: {timed}"
    );
    let fixed = run("beats_fixed", src, &["--count", "2", "--sweep", "0"]);
    assert_eq!(fixed["beat_scan"]["skipped"], 0, "{fixed}");
    assert!(
        !strings(&fixed, "notes")
            .iter()
            .any(|n| n.contains("storyboard beat starts unchecked")),
        "{fixed}"
    );
}

/// Two beats with a transition between them; the second draws nothing for
/// the frame the transition ends on, 90. `lead` is the transition's length.
fn after_a_transition(lead: &str, fps: u32) -> String {
    let gap = 3.0 + 1.0 / f64::from(fps);
    format!(
        "[ /a 3 [{lead} /dissolve] /b 4.37 /c 1 ] storyboard
        << /Size [640 360] /Duration storylength /FPS {fps} >> animation
        /paper {{ 0.05 0.05 0.1 setrgbcolor 0 0 640 360 rectfill 1 setgray }} def
        /scene {{
          /a {{ paper 40 40 now 40 mul 60 add 100 rectfill }} inbeat
          /b {{ paper 0 {lead} 0.001 sub {{ 40 200 100 100 rectfill }} during
               {gap} 3 sub {lead} add 0.001 sub {{ 100 100 now 60 mul 60 add 100 rectfill }} after }} inbeat
          /c {{ paper 200 100 now 60 mul 60 add 100 rectfill }} inbeat
        }} def"
    )
}

/// A transition into a beat ends where the beat before it does, away from
/// any beat's start: a blank frame there is found without `--all` (#756).
#[test]
fn a_blank_frame_where_a_transition_ends_is_found_without_all() {
    let src = after_a_transition("0.5", 30);
    let json = run("transition_end", &src, &[]);
    let blank: Vec<String> = warned(&json)
        .into_iter()
        .filter(|w| w.contains("blank"))
        .collect();
    assert_eq!(blank.len(), 1, "{json}");
    assert!(
        blank[0].starts_with(
            "blank frame [90] (t=3.00s) where the transition into storyboard beat /b ends, at 3s:"
        ),
        "{blank:?}"
    );
    assert_eq!(json["beat_scan"]["beats"], 2, "{json}");
    assert_eq!(json["beat_scan"]["transition_ends"], 1, "{json}");
    assert_eq!(json["beat_scan"]["ends_skipped"], 0, "{json}");
    // Declared, it is a dip.
    let dip = src.replace("/FPS 30", "/FPS 30 /Cuts [3]");
    let json = run("transition_end_dip", &dip, &[]);
    assert_eq!(warned(&json), Vec::<String>::new(), "{json}");
    // A movie with history goes through its frames in order.
    let steps = format!("{src} /step {{ }} def");
    let json = run("transition_end_step", &steps, &[]);
    assert!(
        warned(&json)
            .iter()
            .any(|w| w.contains("into storyboard beat /b ends")),
        "{json}"
    );
}

/// A transition of a frame or two: the looks around its start and its end
/// both see the blank frame, which is said once.
#[test]
fn a_blank_frame_after_a_short_transition_is_reported_once() {
    for lead in ["0.034", "0.067", "0.1"] {
        let src = after_a_transition(lead, 30);
        // One sample, on the first frame: the looks alone find it.
        let json = run("short_transition", &src, &["--count", "1", "--sweep", "0"]);
        let blank: Vec<String> = warned(&json)
            .into_iter()
            .filter(|w| w.contains("blank"))
            .collect();
        assert_eq!(blank.len(), 1, "{lead}: {json}");
        assert!(blank[0].contains("[90]"), "{lead}: {blank:?}");
    }
}

/// A film whose `/b` draws nothing for one frame, `gap` seconds into it.
/// `rest` is the scene, after the storyboard and a `|` if there is one.
fn gap_in_b(gap: &str, seconds: &str, step: bool, rest: &str) -> String {
    let (key, word) = if step {
        ("/Step /step", "/step { } def")
    } else {
        ("", "")
    };
    let (story, scene) = rest.split_once('|').unwrap_or(("", rest));
    format!(
        "{story} << /Size [640 360] /Duration {seconds} /FPS 30 {key} >> animation {word}
        /paper {{ 0.05 0.05 0.1 setrgbcolor 0 0 640 360 rectfill 1 setgray }} def
        /a {{ paper 40 40 now 40 mul 60 add 100 rectfill }} def
        /c {{ paper 200 100 now 60 mul 60 add 100 rectfill }} def
        /b {{ paper 0 {gap} 0.001 sub {{ 40 200 100 100 rectfill }} during
             {gap} 0.03 add {{ 100 100 now 60 mul 60 add 100 rectfill }} after }} def
        {scene}"
    )
}

/// Where a reel's own transition ends, its next clip draws alone: a blank
/// frame there is found without `--all`, as for a storyboard's (#764).
#[test]
fn a_blank_frame_where_a_reel_s_transition_ends_is_found_without_all() {
    let plain = "/scene { [ [3 /a] [0.5 /dissolve] [4 /b] [2 /c] ] reel } def";
    // (name, the gap in /b, length, scene, blank frame, clip named, ends)
    let films = [
        ("plain", "0.5", "8.5", plain, 90, "/b", 1),
        // A clip written in place has no name: its place in the reel.
        (
            "in_place",
            "0.5",
            "8.5",
            "/scene { [ [3 /a] [0.5 /dissolve] [4 { b }] [2 /c] ] reel } def",
            90,
            "2",
            1,
        ),
        // A reel that is a clip of another, 0.8 s into the film.
        (
            "nested",
            "0.5",
            "8.8",
            "/in { [ [2 /a] [0.5 /dissolve] [4 /b] ] reel } def
             /scene { [ [1.2 /c] [0.4 /dissolve] [5 /in] [3 /c] ] reel } def",
            84,
            "/b",
            2,
        ),
        // As long as the clip before it: both start together.
        (
            "whole_before",
            "3",
            "5",
            "/scene { [ [3 /a] [3 /dissolve] [4 /b] [1 /c] ] reel } def",
            90,
            "/b",
            1,
        ),
    ];
    for (name, gap, seconds, scene, frame, clip, ends) in films {
        for step in [false, true] {
            let src = gap_in_b(gap, seconds, step, scene);
            let json = run(&format!("reel_end_{name}_{step}"), &src, &[]);
            let warnings = warned(&json);
            assert_eq!(warnings.len(), 1, "{name} {step}: {json}");
            let start = format!("blank frame [{frame}] ");
            let at = format!("where the transition into a reel's clip {clip} ends, at ");
            assert!(
                warnings[0].starts_with(&start) && warnings[0].contains(&at),
                "{name} {step}: {warnings:?}"
            );
            assert_eq!(
                json["beat_scan"]["transition_ends"], ends,
                "{name} {step}: {json}"
            );
        }
    }
    // A range that starts in the middle of the transition.
    let src = gap_in_b("0.5", "8.5", false, plain);
    let json = run("reel_end_from", &src, &["--from", "2.8", "--count", "3"]);
    assert_eq!(json["beat_scan"]["transition_ends"], 1, "{json}");
    assert_eq!(warned(&json).len(), 1, "{json}");
    // Declared, it is a dip.
    let src = gap_in_b("0.5", "8.5", false, plain).replace("/FPS 30", "/FPS 30 /Cuts [3]");
    assert_eq!(check("reel_end_dip", &src, &[]), Vec::<String>::new());
}

/// A transition as long as the clip it leads into ends where the next clip
/// starts, which is looked at as that clip's start; and one that ends on a
/// beat's start or on the end of a storyboard's transition is looked at there.
#[test]
fn a_reel_s_transition_end_seen_elsewhere_is_looked_at_once() {
    let src = gap_in_b(
        "0",
        "6",
        false,
        "/scene { [ [3 /a] [1 /dissolve] [1 /c] [3 /b] ] reel } def",
    );
    let json = run("reel_end_next_clip", &src, &[]);
    let warnings = warned(&json);
    assert_eq!(warnings.len(), 1, "{json}");
    assert!(
        warnings[0].contains("a reel's clip starts at 3.00s"),
        "{warnings:?}"
    );
    assert_eq!(json["beat_scan"]["transition_ends"], 0, "{json}");
    // The reel's transition ends at 3 s, and so does the story's, or a beat
    // starts there.
    for (name, story, ends) in [
        ("end", "[ /p 3 [0.5 /dissolve] /q 4.5 ] storyboard|", 1),
        ("start", "[ /p 3 /q 4 ] storyboard|", 0),
    ] {
        let rest =
            format!("{story}/scene {{ [ [3 /a] [0.5 /dissolve] [4 /b] [0.5 /c] ] reel }} def");
        let src = gap_in_b("0.5", "7", false, &rest);
        let json = run(&format!("reel_end_story_{name}"), &src, &[]);
        assert_eq!(warned(&json).len(), 1, "{name}: {json}");
        assert_eq!(json["beat_scan"]["transition_ends"], ends, "{name}: {json}");
    }
}

/// A reel first drawn by a sampled frame after its transition has ended: a
/// pure movie goes back to the end, one with history cannot and says so.
#[test]
fn a_reel_s_transition_end_before_the_first_frame_that_draws_it() {
    for step in [false, true] {
        let scene = "/scene { [ [3 /a] [0.5 /dissolve] [4 /b] [2 /c] ] reel } def";
        let src = gap_in_b("0.5", "8.5", step, scene);
        // Samples at the start, where there is no reel, the middle and the end.
        let src = src
            .replace("/scene {", "/scene { now 0.2 lt { a } {")
            .replace("reel } def", "reel } ifelse } def");
        let json = run(
            &format!("reel_end_late_{step}"),
            &src,
            &["--count", "3", "--sweep", "0"],
        );
        assert_eq!(json["beat_scan"]["transition_ends"], 1, "{json}");
        assert_eq!(json["beat_scan"]["ends_skipped"], u64::from(step), "{json}");
        assert_eq!(warned(&json).len(), usize::from(!step), "{json}");
        assert_eq!(
            strings(&json, "notes").iter().any(|n| n.starts_with(
                "1 of the reels' transitions ended before the first sampled frame that drew its reel"
            )),
            step,
            "{json}"
        );
    }
}

/// `/part`, 5.5 s long, whose own storyboard ends a transition into `/b`
/// at 3 s, where `/b` draws nothing for one frame; and the film's `scene`.
fn gap_in_a_part(seconds: &str, step: bool, scene: &str) -> String {
    let (key, word) = if step {
        ("/Step /step", "/step { } def")
    } else {
        ("", "")
    };
    format!(
        "<< /Size [640 360] /Duration {seconds} /FPS 30 {key} >> animation {word}
        /part << /Size [640 360] /Duration 5.5
          /Setup {{
            [ /a 3 [0.5 /dissolve] /b 2 /c 1 ] storyboard
            /paper {{ 0.05 0.05 0.1 setrgbcolor 0 0 640 360 rectfill 1 setgray }} def }}
          /Scene {{
            /a {{ paper 40 40 now 40 mul 60 add 100 rectfill }} inbeat
            /b {{ paper 0 0.499 {{ 40 200 100 100 rectfill }} during
                 0.53 {{ 100 100 now 60 mul 60 add 100 rectfill }} after }} inbeat
            /c {{ paper 200 100 now 60 mul 60 add 100 rectfill }} inbeat }} >> component
        /still {{ 0.05 0.05 0.1 setrgbcolor 0 0 640 360 rectfill
                 1 setgray 200 100 now 60 mul 60 add 100 rectfill }} def
        {scene}"
    )
}

/// The same gap inside a placed component's own storyboard, in the film's
/// time (#771).
#[test]
fn a_blank_frame_where_a_component_s_transition_ends_is_found_without_all() {
    // (name, length, scene, the blank frames, transition ends)
    let films: [(&str, &str, &str, &[u64], u64); 6] = [
        (
            "placed",
            "5.5",
            "/scene { /part << >> place } def",
            &[90],
            1,
        ),
        // Later, in a scope of its own, and held at its end.
        (
            "later",
            "9",
            "/scene { now 2 lt { still } if 1 { /part << /At 1 /After /hold >> place } after } def",
            &[150],
            1,
        ),
        (
            "reel_clip",
            "9",
            "/scene { [ [2 /still] [0.5 /dissolve] [5.5 { /part << >> place }] [2 /still] ] reel } def",
            &[135],
            2,
        ),
        // Twice, and each time counts.
        (
            "twice",
            "11",
            "/scene { /part << >> place /part << /At 5.5 >> place } def",
            &[90, 255],
            2,
        ),
        (
            "loops",
            "11",
            "/scene { /part << /After /loop >> place } def",
            &[90, 255],
            2,
        ),
        // A component of a component.
        (
            "nested",
            "7",
            "/outer << /Size [640 360] /Duration 7 /Setup { }
               /Scene { /part << /At 1 /Before /hold /After /hold >> place } >> component
             /scene { /outer << >> place } def",
            &[120],
            1,
        ),
    ];
    for (name, seconds, scene, frames, ends) in films {
        // A component defined by the film is not known inside another.
        let nested = name == "nested";
        for step in [false, true] {
            let mut src = gap_in_a_part(seconds, step, scene);
            if nested {
                let (from, to) = (src.find("/part <<").unwrap(), src.find("/still").unwrap());
                let part = src[from..to].to_string();
                src = src
                    .replacen(&part, "", 1)
                    .replace("/Setup { }", &format!("/Setup {{ {part} }}"));
            }
            let json = run(&format!("part_end_{name}_{step}"), &src, &[]);
            let warnings = warned(&json);
            assert_eq!(warnings.len(), frames.len(), "{name} {step}: {json}");
            for (w, k) in warnings.iter().zip(frames) {
                assert!(
                    w.starts_with(&format!("blank frame [{k}] "))
                        && w.contains(
                            "where the transition into storyboard beat /b of component /part ends, at "
                        ),
                    "{name} {step}: {warnings:?}"
                );
            }
            assert_eq!(
                json["beat_scan"]["transition_ends"], ends,
                "{name} {step}: {json}"
            );
        }
    }
    // Over before its transition ends: past the film's end there is no look,
    // and where the film goes on without it nothing is said.
    let shown = "/scene { 0 2 { /part << >> place } during now 2 ge { still } if } def";
    for (name, seconds, scene, ends) in [
        ("short", "2.9", "/scene { /part << >> place } def", 0),
        ("gone", "6", shown, 1),
    ] {
        let src = gap_in_a_part(seconds, false, scene);
        let json = run(&format!("part_end_{name}"), &src, &[]);
        assert_eq!(warned(&json), Vec::<String>::new(), "{name}: {json}");
        assert_eq!(json["beat_scan"]["transition_ends"], ends, "{name}: {json}");
    }
    // Held for more frames than are kept, in a film that draws them all, and
    // drawn past the component's own length.
    let run_on = "/scene { /part << /After /run >> place } def";
    let waits = "/scene { /part << /At 40 /Before /hold >> place } def";
    for (name, seconds, scene, length, frame) in [
        ("run", "5.5", run_on, "/Duration 2.5", 90),
        ("waits", "45.5", waits, "/Duration 5.5", 1290),
    ] {
        let src = gap_in_a_part(seconds, false, scene)
            .replace(
                "/part << /Size [640 360] /Duration 5.5",
                &format!("/part << /Size [640 360] {length}"),
            )
            .replace("/FPS 30", "/FPS 30 /Persist true");
        let json = run(&format!("part_end_{name}"), &src, &["--sweep", "0"]);
        let warnings = warned(&json);
        assert_eq!(warnings.len(), 1, "{name}: {json}");
        assert!(
            warnings[0].starts_with(&format!("blank frame [{frame}] ")),
            "{name}: {warnings:?}"
        );
    }
    // First drawn after its transition has ended: a pure movie goes back to
    // the end, one with history cannot and says so.
    for step in [false, true] {
        let scene = "/scene { now 2.6 lt { still } { /part << >> place } ifelse } def";
        // Samples every 1.1 s: 3.3 s is the first that draws it.
        let src = gap_in_a_part("5.5", step, scene);
        let json = run(
            &format!("part_end_late_{step}"),
            &src,
            &["--count", "6", "--sweep", "0"],
        );
        assert_eq!(json["beat_scan"]["transition_ends"], 1, "{json}");
        assert_eq!(json["beat_scan"]["ends_skipped"], u64::from(step), "{json}");
        assert_eq!(warned(&json).len(), usize::from(!step), "{json}");
        assert_eq!(
            strings(&json, "notes").iter().any(|n| n.starts_with(
                "1 of the components' transitions ended before the first sampled frame that drew its component"
            )),
            step,
            "{json}"
        );
    }
    // Declared, it is a dip.
    let src = gap_in_a_part("5.5", false, "/scene { /part << >> place } def")
        .replace("/FPS 30", "/FPS 30 /Cuts [3]");
    assert_eq!(check("part_end_dip", &src, &[]), Vec::<String>::new());
}

/// Slow frames: the ends of a storyboard's transitions and of a reel's take
/// what the beat starts leave of one limit, and one note counts them.
#[test]
fn slow_frames_leave_out_a_reel_s_transition_ends_too() {
    // Six starts at about 200 ms a frame, five frames each, on an M4: they
    // alone are three times the 2 s.
    // One of the reel's six ends is on a beat's start, and is that look's.
    let src = format!(
        "[ /a 2 /b 2 /c 2 /d 2 /e 2 [0.5 /dissolve] /f 2 /g 2 ] storyboard
        << /Size [64 48] /Duration storylength /FPS 10 /Background [1 1 1] >> animation
        /x {{ 0 setgray now 8 mul 40 fmod 10 8 8 rectfill }} def
        /scene {{ 0 1 8000000 {{ pop }} for [ {} [2 /x] ] reel }} def",
        "[2 /x] [0.3 /dissolve] ".repeat(6)
    );
    let timed = run("reel_ends_slow", &src, &["--count", "2"]);
    assert_eq!(timed["beat_scan"]["transition_ends"], 6, "{timed}");
    assert_eq!(timed["beat_scan"]["ends_skipped"], 6, "{timed}");
    assert!(
        strings(&timed, "notes")
            .iter()
            .any(|n| n.contains("around 6 of 6 transition ends unchecked")),
        "{timed}"
    );
    let fixed = run("reel_ends_fixed", &src, &["--count", "2", "--sweep", "0"]);
    assert_eq!(fixed["beat_scan"]["transition_ends"], 6, "{fixed}");
    assert_eq!(fixed["beat_scan"]["ends_skipped"], 0, "{fixed}");
}

/// A transition as long as the beat before it: the two beats start together,
/// and their names do not say which comes first.
#[test]
fn a_transition_over_a_whole_beat_ends_where_that_beat_does() {
    for (first, second) in [("a", "b"), ("z", "a")] {
        let src = format!(
            "[ /{first} 3 [3 /dissolve] /{second} 4.37 /c 1 ] storyboard
            << /Size [640 360] /Duration storylength /FPS 30 >> animation
            /paper {{ 0.05 0.05 0.1 setrgbcolor 0 0 640 360 rectfill 1 setgray }} def
            /scene {{
              /{first} {{ paper 40 40 now 40 mul 60 add 100 rectfill }} inbeat
              /{second} {{ paper 0 2.999 {{ 40 200 100 100 rectfill }} during
                   3.03 {{ 100 100 now 60 mul 60 add 100 rectfill }} after }} inbeat
              /c {{ paper 200 100 now 60 mul 60 add 100 rectfill }} inbeat
            }} def"
        );
        let json = run(
            &format!("whole_{first}"),
            &src,
            &["--count", "1", "--sweep", "0"],
        );
        let want = format!(
            "blank frame [90] (t=3.00s) where the transition into storyboard beat /{second} ends"
        );
        assert!(warned(&json).iter().any(|w| w.starts_with(&want)), "{json}");
    }
}

/// A range that starts inside a transition has that transition's end before
/// any beat start: it still leaves the starts their time.
#[test]
fn a_transition_end_first_in_the_range_costs_no_beat_start() {
    // About 200 ms a frame on an M4: one look is 1 s of the 2 s.
    let src = "[ /a 2 [0.5 /dissolve] /b 2 /c 2 /d 2 ] storyboard
        << /Size [64 48] /Duration storylength /FPS 10 /Background [1 1 1] >> animation
        /scene { 0 1 8000000 { pop } for
                 0 setgray now 8 mul 40 fmod 10 8 8 rectfill } def";
    let json = run("end_first", src, &["--from", "1.6", "--count", "1"]);
    assert_eq!(json["beat_scan"]["transition_ends"], 1, "{json}");
    assert_eq!(json["beat_scan"]["ends_skipped"], 1, "{json}");
}

/// The looks around the transitions' ends share the beat starts' 2 s, and
/// take only what the starts leave.
#[test]
fn slow_frames_leave_out_transition_ends_before_beat_starts() {
    // Six starts at about 200 ms a frame, five frames each, on an M4: they
    // alone are three times the 2 s.
    let film = |lead: &str| {
        format!(
            "[ /a 2 {lead} /b 2 {lead} /c 2 {lead} /d 2 {lead} /e 2 {lead} /f 2 {lead} /g 2 ] storyboard
            << /Size [64 48] /Duration storylength /FPS 10 /Background [1 1 1] >> animation
            /scene {{ 0 1 8000000 {{ pop }} for
                     0 setgray now 8 mul 40 fmod 10 8 8 rectfill }} def"
        )
    };
    let with = film("[0.5 /dissolve]");
    let timed = run("ends_timed", &with, &["--count", "2"]);
    assert_eq!(timed["beat_scan"]["transition_ends"], 6, "{timed}");
    assert!(
        timed["beat_scan"]["ends_skipped"].as_u64().unwrap() >= 5,
        "the starts to come take the time: {timed}"
    );
    assert!(
        strings(&timed, "notes")
            .iter()
            .any(|n| n.contains("of 6 transition ends unchecked")),
        "{timed}"
    );
    let fixed = run("ends_fixed", &with, &["--count", "2", "--sweep", "0"]);
    assert_eq!(fixed["beat_scan"]["skipped"], 0, "{fixed}");
    assert_eq!(fixed["beat_scan"]["ends_skipped"], 0, "{fixed}");
}

/// A large accented line that rises out of its mask, `/mask-up`: one tile
/// between the accent and the letter changes in one pair of frames, which is
/// the letters on their way and no pop (#756). `extra` draws beside it.
fn masked_line(face: &str, text: &str, how: &str, fps: u32, extra: &str) -> String {
    format!(
        "<< /Size [1920 1080] /Duration 2 /FPS {fps} >> animation /pktype use
        /l [ [ ({text}) << /Role /{face} >> ] ] canvasbox 7 vmin inset
          << /VAlign /middle >> textflow def
        /bx l 0 get /Box get def
        /line {{ /fg ink l 0 get showline }} def
        /scene {{ ground {how} {extra} }} def"
    )
}

#[test]
fn a_large_accented_line_that_rises_into_place_is_no_pop() {
    // AvantGarde's accents stand above the box its ascent gives, and its
    // letters stand close enough to share a tile with the next.
    let (sans, geometric) = ("display", "AvantGarde-Demi");
    let films = [
        (sans, "ÉTÉ", "/glyphs 0.05", 30),
        // Four pairs in a row change the whole frame by about 0.1: no cut.
        (sans, "ÉTÉ", "/whole 0", 60),
        (sans, "À Ö", "/glyphs 0.05", 30),
        (sans, "À Ö", "/whole 0", 30),
        (sans, "ÇÀ ÊTRE", "/glyphs 0.05", 30),
        (sans, "NAÏVE É", "/whole 0", 30),
        (geometric, "ÇÀ ÊTRE", "/glyphs 0.05", 60),
        (geometric, "NAÏVE É", "/glyphs 0.05", 30),
        (geometric, "ŽÅR", "/whole 0", 30),
    ];
    for (k, (face, text, unit, fps)) in films.into_iter().enumerate() {
        let how = format!("/fg ink 0.3 {{ l 0 get {unit} [/mask-up 0.45] kinetic }} after");
        let src = masked_line(face, text, &how, fps, "");
        let json = run(&format!("mask_up_{k}"), &src, &["--all"]);
        assert_eq!(
            abrupt(&json, "warnings"),
            Vec::<String>::new(),
            "{face} {text} {unit} at {fps}"
        );
    }
}

/// What does pop at that size is still reported: the line itself, at once,
/// also when it moves on from there; a line that jumps; and a mark beside a
/// line at rest or on its way.
#[test]
fn a_pop_as_large_as_a_rising_line_is_reported() {
    let rise = "/fg ink 0.3 { l 0 get /whole 0 [/mask-up 0.45] kinetic } after";
    let mark = "0.41 { /accent ink bx 0 get bx 1 get 200 sub 160 160 rectfill } after";
    let half = "bx 3 get 0.5 mul";
    let films = [
        ("appears", "0.5 { line } after".to_string(), ""),
        (
            "drifts",
            "0.5 { gsave 0 now 0.5 sub 40 mul translate line grestore } after".into(),
            "",
        ),
        (
            "rushes",
            "0.5 { gsave 0 now 0.5 sub bx 3 get 2 mul mul translate line grestore } after".into(),
            "",
        ),
        (
            "jumps",
            format!("gsave now 0.5 ge {{ 0 {half} translate }} if line grestore"),
            "",
        ),
        ("beside_rest", "line".into(), mark),
        ("beside_rise", rise.into(), mark),
    ];
    for (name, how, extra) in films {
        let src = masked_line("display", "ÇÀ ÊTRE", &how, 30, extra);
        let json = run(&format!("large_pop_{name}"), &src, &["--all"]);
        assert!(!abrupt(&json, "warnings").is_empty(), "{name}: {json}");
    }
}

/// Text that is there at once and then moves is a pop, whatever part of its
/// box its ink takes, and though something moves behind it.
#[test]
fn text_that_appears_and_then_moves_is_reported() {
    let moving = "0.1 0.1 0.2 setrgbcolor now 200 mul 200 900 700 rectfill";
    let (faint, bright) = ("0.3 0.3 0.36", "0.95 0.95 0.9");
    let side = "now 0.5 sub 400 mul 0";
    let eased = "0 1 now 0.5 sub 3 mul sub dup mul 1 exch sub 60 mul";
    let films = [
        ("faint", "BIG", faint, side, ""),
        ("faint_moving", "BIG", faint, side, moving),
        ("dot", "i", faint, "0 now 0.5 sub 300 mul", ""),
        ("eased", "BIG", bright, eased, moving),
    ];
    for (name, text, ink, by, behind) in films {
        let src = format!(
            "<< /Size [1920 1080] /Duration 0.8 /FPS 30 >> animation
            /scene {{ 0.05 0.05 0.1 setrgbcolor 0 0 1920 1080 rectfill {behind}
              0.5 {{ {ink} setrgbcolor {by} translate
                /Helvetica-Bold 300 selectfont 300 300 moveto ({text}) show }} after }} def"
        );
        let json = run(&format!("text_pop_{name}"), &src, &["--all"]);
        assert!(!abrupt(&json, "warnings").is_empty(), "{name}: {json}");
    }
}

/// A jump of the whole frame in a picture that moves more than half as
/// much anyway is a cut all the same.
#[test]
fn a_whole_frame_jump_amid_motion_is_reported() {
    // A mark drifts; the ground brightens by 0.08 a frame from 2 s to 2.3 s,
    // and by 0.06 more after frame 63.
    let src = "<< /Size [640 360] /Duration 3 /FPS 30 >> animation
        /scene { now 2 sub 0 0.3 clamp 2.4 mul 0.1 add now 2.12 gt { 0.06 add } if
          setgray 0 0 640 360 rectfill
          1 setgray now 60 mul 100 40 40 rectfill } def";
    let json = run("jump_amid", src, &["--all"]);
    assert!(
        abrupt(&json, "warnings")
            .iter()
            .any(|w| w.contains("after frame 63 ")),
        "{json}"
    );
}

/// A flash is two whole-frame changes, each with a still pair beside it.
#[test]
fn a_flash_is_still_reported_under_all() {
    for frames in [1, 2] {
        let src = format!(
            "<< /Size [640 360] /Duration 2 /FPS 30 >> animation
            /scene {{ 0.05 setgray 0 0 640 360 rectfill 0.9 setgray
              40 40 now 20 mul 40 add 20 rectfill
              0.5 {} {{ 0 0 640 360 rectfill }} during }} def",
            0.5 + f64::from(frames) / 30.0
        );
        let json = run(&format!("flash_{frames}"), &src, &["--all"]);
        assert!(!abrupt(&json, "warnings").is_empty(), "{frames}: {json}");
    }
}

/// The explainer templates and their test contents (skills/psanim/templates)
/// pass the real `check` with no warnings: no blank frames, no pops in the
/// stretches scanned, no redefined words. (`check --all` on each was run by
/// hand; it takes too long for the suite.)
#[test]
fn the_explainer_templates_check_clean() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../skills/psanim/templates")
        .canonicalize()
        .unwrap();
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "ps"))
        .collect();
    files.sort();
    assert!(files.len() >= 10, "{files:?}");
    for path in files {
        let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
            .arg("check")
            .arg(&path)
            .args(["--sweep", "6", "--json"])
            .output()
            .expect("psanim runs");
        let text = String::from_utf8_lossy(&out.stdout);
        let json: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{}: not JSON ({e}): {text}", path.display()));
        assert_eq!(json["ok"], true, "{}: {json}", path.display());
        // A slow preamble is a note, by a wall-clock limit (50 ms) that a
        // shared CI runner crosses on one that takes 17 ms on a laptop
        // (poem-basho, 99 ms on macos-latest, #2); held here to ten times
        // the limit.
        let warnings = warned(&json);
        assert!(warnings.is_empty(), "{}: {warnings:?}", path.display());
        let preamble = json["movie"]["preamble_ms"]
            .as_f64()
            .unwrap_or_else(|| panic!("{}: no preamble_ms: {json}", path.display()));
        assert!(
            preamble < 500.0,
            "{}: preamble {preamble} ms",
            path.display()
        );
    }
}

/// An option a library word passes over is a warning of `check` (#840), the
/// one of a word called only in setup too; the film still renders.
#[test]
fn an_option_a_library_word_does_not_know_is_warned_about() {
    let film = "<< /Size [320 180] /Duration 2 /FPS 10 >> animation
        /pkchart use /pktype use
        [ [ /name (A) ] ] << /Spede 9 >> creditsspeed pop
        /scene { [1 2 3] << /Rol /accent >> bars now 90 mul 0 20 20 rectfill } def";
    let w = check("unknown_option", film, &[]);
    let said = |what: &str| w.iter().filter(|w| w.contains(what)).count();
    assert_eq!(said("`bars` was given /Rol, an option"), 1, "{w:?}");
    assert_eq!(said("did you mean /Speed?"), 1, "{w:?}");
    let good = film.replace("/Rol ", "/Role ").replace("/Spede", "/Speed");
    let w = check("known_option", &good, &[]);
    assert!(w.iter().all(|w| !w.contains("was given")), "{w:?}");
}

/// A square moved by keyframes, KEYS standing for the track.
const KEYED: &str = "
<< /Size [320 180] /Duration 2 /FPS 30 >> animation
/scene { 1 setgray KEYS 40 20 20 rectfill } def
";

/// The warnings that say a key stops a motion dead.
fn stops(name: &str, keys: &str) -> Vec<String> {
    check(name, &KEYED.replace("KEYS", keys), &[])
        .into_iter()
        .filter(|w| w.contains("stops dead"))
        .collect()
}

/// #227: a key reached still moving and left from rest, the motion going
/// on the same way, is a warning naming the track, the key and both
/// easings; `/stop` after the key marks it as meant.
#[test]
fn a_key_that_stops_a_motion_dead_is_warned_about_unless_marked() {
    let hit = stops(
        "stop_dead",
        "[0 0  1 100 /quad-in  2 200 /sine-inout] keyframes",
    );
    assert_eq!(hit.len(), 1, "{hit:?}");
    let w = &hit[0];
    for part in [
        "keyframes [0 0 1 100 /quad-in 2 200 /sine-inout]",
        "the key at t=1 ",
        "/quad-in, still moving",
        "/sine-inout, from rest",
        "near t=1.00s",
        "`1 100 /quad-in /stop`",
    ] {
        assert!(w.contains(part), "{part}: {w}");
    }
    // Marked, the same track is not reported, and draws the same.
    assert!(
        stops(
            "stop_marked",
            "[0 0  1 100 /quad-in /stop  2 200 /sine-inout] keyframes"
        )
        .is_empty()
    );
    // A key with no easing takes the mark straight after its value.
    assert!(
        stops(
            "stop_marked_linear",
            "[0 0  1 100 /stop  2 200 /sine-inout] keyframes"
        )
        .is_empty()
    );
    // keyat is judged too.
    let hit = stops("stop_keyat", "now [0 0  1 100  2 200 /cubic-inout] keyat");
    assert_eq!(hit.len(), 1, "{hit:?}");
    assert!(hit[0].starts_with("keyat ["), "{}", hit[0]);
}

/// What is not a stop: an -out departure carries the speed on, an -inout
/// arrival is a pause, a turn back is a bounce, a hold is a jump, and an
/// arrival too slow beside the departure cannot be seen.
#[test]
fn keys_that_carry_the_motion_or_pause_on_purpose_are_not_warned_about() {
    for (name, keys) in [
        ("carry", "[0 0  1 100 /quad-in  2 200 /quad-out] keyframes"),
        (
            "pause",
            "[0 0  1 100 /sine-inout  2 200 /sine-inout] keyframes",
        ),
        ("turn", "[0 0  1 100  2 0 /sine-inout] keyframes"),
        ("hold", "[0 0  1 100  2 200 /hold] keyframes"),
        ("slow", "[0 0  1 10  2 200 /sine-inout] keyframes"),
        (
            "bounce",
            "[0 0  1 100 /bounce-out  2 200 /cubic-inout] keyframes",
        ),
        (
            "points",
            "[0 [0 0]  1 [100 0] /cubic-in  2 [100 100] /cubic-inout] keyframes 0 get",
        ),
    ] {
        let hit = stops(name, keys);
        assert!(hit.is_empty(), "{name}: {hit:?}");
    }
}

/// `/stop` before the easing is not a key's mark: it is an error that
/// names the form.
#[test]
fn a_stop_mark_goes_after_the_easing() {
    let dir = std::env::temp_dir().join(format!("psanim-check-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("stop_misplaced.ps");
    std::fs::write(
        &path,
        KEYED.replace("KEYS", "[0 0  1 100 /stop /quad-in  2 200] keyframes"),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .arg("check")
        .arg(&path)
        .arg("--json")
        .output()
        .expect("psanim runs");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(!out.status.success(), "{text}");
    assert!(text.contains("/easing? /stop? time value"), "{text}");
}

/// The warnings about operands setup left.
fn setup_left(name: &str, setup: &str) -> Vec<String> {
    let source = format!(
        "<< /Size [64 48] /Duration 1 /FPS 10 >> animation\n{setup}\n/scene {{ 1 setgray now 30 mul 10 10 10 rectfill }} def"
    );
    check(name, &source, &[])
        .into_iter()
        .filter(|w| w.starts_with("setup left"))
        .collect()
}

/// #721: `arc` handed `ellipsearc`'s six operands leaves one. In setup
/// nothing fails, so `check` says so, with the count and the top values.
#[test]
fn operands_left_by_setup_are_warned_about() {
    let arc = "/gs { newpath 58 52 24 24 60 200 arc } def";
    let hit = setup_left("setup_arc", &format!("{arc} gs"));
    assert_eq!(hit.len(), 1, "{hit:?}");
    assert!(
        hit[0].starts_with("setup left 1 operand on the stack (top last: 58), "),
        "{}",
        hit[0]
    );
    let hit = setup_left("setup_arcs", &format!("{arc} (a) 7 {{ gs }} repeat"));
    assert_eq!(hit.len(), 1, "{hit:?}");
    assert!(
        hit[0]
            .starts_with("setup left 8 operands on the stack (top last: ... 58 58 58 58 58 58), "),
        "{}",
        hit[0]
    );
    // Balanced setup, libraries included, and one that discards on purpose.
    for (name, setup) in [
        ("setup_clean", "/gs { newpath 58 52 24 60 200 arc } def gs"),
        ("setup_libs", "/pkstage use /pkink use (lib/artkit.ps) run"),
        ("setup_clear", "1 2 3 clear"),
    ] {
        assert!(setup_left(name, setup).is_empty(), "{name}");
    }
}

/// What `check` says of event tracks with no events: its warnings, its notes.
fn silent(name: &str, source: &str, extra: &[&str]) -> (Vec<String>, Vec<String>) {
    let json = run(name, source, extra);
    let about = |key: &str| -> Vec<String> {
        strings(&json, key)
            .into_iter()
            .filter(|w| w.contains("event track"))
            .collect()
    };
    (about("warnings"), about("notes"))
}

const SHORT: &str = "<< /Size [64 48] /Duration 2 /FPS 10 >> animation\n";
/// Something that moves without the track, and something that kicks.
const DOT: &str = "1 setgray now 10 mul 10 10 10 rectfill 0 0 10 kick mul 5 rectfill";

/// The one warning, which names `track`, and no note.
fn only_warning(name: &str, source: &str, extra: &[&str], track: &str) -> String {
    let (w, n) = silent(name, source, extra);
    assert_eq!((w.len(), n.len()), (1, 0), "{name}: {w:?} {n:?}");
    let named = format!("the movie follows the event track `/{track}`, which has no events here: ");
    assert!(w[0].starts_with(&named), "{name}: {}", w[0]);
    w[0].clone()
}

/// #447: `/audio.beat tempo` with `--audio` forgotten. Nothing fails, and
/// nothing kicks, so `check` names the track and what to pass.
#[test]
fn a_track_with_no_events_is_warned_about() {
    let kick = format!("{SHORT}/audio.beat tempo /scene {{ {DOT} }} def");
    let w = only_warning("silent_kick", &kick, &[], "audio.beat");
    assert!(w.contains("`countnow` and `kick` are 0"), "{w}");
    assert!(w.contains("--audio FILE"), "{w}");

    // `counts` with no tempo given goes by 120, in setup too.
    let counts = format!(
        "{SHORT}/audio.beat tempo /d 1 counts def /scene {{ 1 setgray now d mul 9 mul 9 9 9 rectfill }} def"
    );
    let w = only_warning("silent_counts", &counts, &[], "audio.beat");
    assert!(w.contains("120 beats a minute"), "{w}");

    // A cut on a missing beat: the film's length says so.
    let cut = format!(
        "[ /intro /audio.beat 16 eventtime /drop 4 ] storyboard
         << /Size [64 48] /Duration storylength /FPS 10 >> animation /scene {{ {DOT} }} def"
    );
    let w = only_warning("silent_cut", &cut, &[], "audio.beat");
    assert!(w.contains("it is 1000004 s long"), "{w}");
    assert!(w.contains("dup 1e5 gt { pop 16 counts } if"), "{w}");
    // Under a length given by hand the storyboard is as wrong.
    only_warning("silent_cut_short", &cut, &["--duration", "2"], "audio.beat");

    // An entrance that waits for one, whatever the tempo falls back on.
    let waits = format!(
        "{SHORT}90 tempo /audio.beat tempo /scene {{ {DOT} /audio.beat 1 eventtime 0.3 sub {{ 9 9 9 9 rectfill }} after }} def"
    );
    let w = only_warning("silent_waits", &waits, &[], "audio.beat");
    assert!(w.contains("never comes"), "{w}");

    for (name, waits) in [
        (
            "silent_tween",
            "/T dup 0.4 add /linear tween 9 mul 9 9 9 rectfill",
        ),
        ("silent_delayed", "/T { 9 9 now 9 rectfill } delayed"),
        (
            "silent_reel",
            "[ [ /T { } ] [ 2 { 9 9 9 9 rectfill } ] ] reel",
        ),
        ("silent_place", "/dot << /At /T >> place"),
    ] {
        let src = format!(
            "{SHORT}/dot << /Size [9 9] /Scene {{ 9 9 9 9 rectfill }} >> component
             /scene {{ {DOT} {} }} def",
            waits.replace("/T", "/audio.beat 1 eventtime")
        );
        let w = only_warning(name, &src, &[], "audio.beat");
        assert!(w.contains("never comes"), "{w}");
    }
    // A sound of the film's own on a beat that is not there.
    let cue = format!(
        "<< /Size [64 48] /Duration 2 /FPS 10 /Cues [ [ /audio.beat 1 eventtime /tick ] ] >> animation /scene {{ {DOT} }} def"
    );
    let w = only_warning("silent_cue", &cue, &[], "audio.beat");
    assert!(w.contains("/Cues rest on it"), "{w}");

    // Any other track is a CSV's, whose own tracks are named if it has some.
    let custom = format!("{SHORT}/hit tempo /scene {{ {DOT} }} def");
    let w = only_warning("silent_custom", &custom, &[], "hit");
    assert!(w.contains("`hit!`") && !w.contains("--audio"), "{w}");
    let dir = std::env::temp_dir().join(format!("psanim-check-silent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("hits.csv");
    std::fs::write(&csv, "t,hits!\n0.5,x\n1,x\n").unwrap();
    let csv = csv.to_str().unwrap();
    let w = only_warning("silent_misspelt", &custom, &["--signals", csv], "hit");
    assert!(w.contains("The signals given have hits (2)"), "{w}");
    // And with its events there, nothing is said.
    let right = custom.replace("/hit ", "/hits ");
    let said = silent("silent_right", &right, &["--signals", csv]);
    assert_eq!(said, (vec![], vec![]));
    // A sound that was given and has no beat is not a sound forgotten.
    let flat = dir.join("flat.csv");
    std::fs::write(&flat, "t,audio.level\n0,0.5\n2,0.5\n").unwrap();
    let flat = flat.to_str().unwrap();
    let w = only_warning("silent_flat", &kick, &["--signals", flat], "audio.beat");
    assert!(w.contains("Set a tempo in place of the track"), "{w}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// A movie that provides for a missing track is not warned about; a note
/// says what it ran without.
#[test]
fn a_guard_for_a_missing_track_is_a_note() {
    let beatat = "/beatat { /audio.beat 1 index eventtime dup 1e5 gt { pop counts } { exch pop } ifelse } def";
    for (name, src, still) in [
        (
            "guard_tempo",
            format!("{SHORT}120 tempo /audio.beat tempo /d 1 counts def /scene {{ {DOT} }} def"),
            true,
        ),
        // The skill's `beatat`, in setup and in the scene (audio.md).
        (
            "guard_beatat",
            format!(
                "/audio.beat tempo {beatat} [ /a 2 beatat /b 2 ] storyboard
                 << /Size [64 48] /Duration storylength /FPS 10 >> animation
                 /scene {{ {DOT} 1 beatat {{ 9 9 9 9 rectfill }} after }} def"
            ),
            true,
        ),
        (
            "guard_switch",
            format!(
                "{SHORT}/audio.beat 0 eventtime 1e5 lt {{ /audio.beat tempo }} {{ 120 tempo }} ifelse /scene {{ {DOT} }} def"
            ),
            false,
        ),
    ] {
        let (w, n) = silent(name, &src, &[]);
        assert!(w.is_empty(), "{name}: {w:?}");
        assert_eq!(n.len(), 1, "{name}: {n:?}");
        assert!(
            n[0].contains("`/audio.beat`") && n[0].contains("--audio FILE"),
            "{}",
            n[0]
        );
        assert_eq!(n[0].contains("`kick` are 0"), still, "{}", n[0]);
    }
}

/// Words that look back at a track, and a widget that speaks to a live host,
/// are nothing to warn about: the event has not come yet.
#[test]
fn a_track_a_live_host_feeds_is_left_alone() {
    for (name, body) in [
        (
            "live_click",
            "/click sinceevent 1 lt /click eventcount 0 gt and { 0 0 5 5 rectfill } if",
        ),
        (
            "live_steady",
            "/click tempo 0 0 9 kick mul 5 rectfill 2 steadyfor",
        ),
        (
            "live_region",
            "/click tempo 0 0 9 kick mul 5 rectfill 0 0 9 9 rectpath /ok hitregion newpath",
        ),
        (
            "live_audio",
            "0 0 0.2 beatpulse 0.2 onsetpulse add 9 mul 5 rectfill",
        ),
    ] {
        let src = format!(
            "{SHORT}/pkaudio use /rectpath {{ 4 2 roll moveto pop 0 rlineto 0 9 rlineto closepath }} def
             /scene {{ 1 setgray now 10 mul 10 10 10 rectfill {body} }} def"
        );
        assert_eq!(silent(name, &src, &[]), (vec![], vec![]), "{name}");
    }
    // But a storyboard cut on an event the host cannot have sent yet is a
    // million seconds long there too.
    let src = format!(
        "[ /intro /click 2 eventtime /drop 4 ] storyboard
         << /Size [64 48] /Duration storylength /FPS 10 >> animation /scene {{ {DOT} 1 steadyfor }} def"
    );
    only_warning("live_cut", &src, &[], "click");
    // A component's promise is its own: the movie placing it still follows
    // a track that is not there.
    let src = format!(
        "{SHORT}/eye << /Size [9 9] /Scene {{ 1 steadyfor }} >> component
         /audio.beat tempo /scene {{ {DOT} /eye << >> place }} def"
    );
    only_warning("live_component", &src, &[], "audio.beat");
}

/// A long movie, and a number near a million of the movie's own, are not a
/// missing event's.
#[test]
fn a_million_of_the_movies_own_is_not_a_missing_event() {
    let guard = "/T /audio.beat 4 eventtime dup 1e5 gt { pop 1 } if def";
    for (name, src, extra) in [
        (
            "own_forever",
            format!("{SHORT}{guard} /scene {{ {DOT} 0.5 1e6 {{ 9 9 9 9 rectfill }} during }} def"),
            &[][..],
        ),
        (
            "own_month",
            format!(
                "<< /Size [64 48] /Duration 2592000 /FPS 1 >> animation {guard} /scene {{ {DOT} }} def"
            ),
            &[],
        ),
        (
            "own_length",
            format!("{SHORT}{guard} /scene {{ {DOT} }} def"),
            &["--duration", "1000000", "--fps", "1"],
        ),
    ] {
        let (w, n) = silent(name, &src, extra);
        assert_eq!((w.len(), n.len()), (0, 1), "{name}: {w:?} {n:?}");
    }
    // A movie that looks for the million itself: a loop that ends on it (in
    // setup, or in a frame), a guard.
    let count = "/n 0 def { /audio.beat n eventtime 1000000 eq { exit } if /n n 1 add def } loop";
    for (name, setup, scene) in [
        ("own_loop", count, "0 1e6 { } during"),
        (
            "own_loop_scene",
            "",
            &*format!("{count} 0 1e6 {{ }} during"),
        ),
        (
            "own_equal",
            "/T /audio.beat 4 eventtime dup 1000000 eq { pop 1 } if def",
            "0 1e6 { } during T { } after",
        ),
    ] {
        let src = format!("{SHORT}{setup} /scene {{ {DOT} {scene} }} def");
        let (w, n) = silent(name, &src, &[]);
        assert_eq!((w.len(), n.len()), (0, 1), "{name}: {w:?} {n:?}");
    }
    // Nor does such a number hide one that is.
    let src = format!(
        "[ /intro /audio.beat 16 eventtime /drop 4 ] storyboard
         << /Size [64 48] /Duration storylength /FPS 10 >> animation
         /scene {{ {DOT} 2500000 1e6 div pop 0 1e6 {{ }} during }} def"
    );
    let w = only_warning("own_beside", &src, &[], "audio.beat");
    assert!(w.contains("/Cues rest on it"), "{w}");
    let src = format!(
        "{SHORT}/scene {{ {DOT} 0 1e6 {{ }} during now 1 gt {{ /audio.beat 1 eventtime 0.3 sub {{ }} after }} if }} def"
    );
    let w = only_warning("own_beside_wait", &src, &[], "audio.beat");
    assert!(w.contains("never comes"), "{w}");
    // The same number, first used later than the movie's own; and beside
    // one that is another each frame.
    for (name, own) in [
        ("own_same", "0 1e6 { } during"),
        ("own_sliding", "0 now 1e6 add { } during"),
    ] {
        let src = format!(
            "{SHORT}/scene {{ {DOT} {own} now 1 gt {{ /audio.beat 1 eventtime {{ }} after }} if }} def"
        );
        only_warning(name, &src, &[], "audio.beat");
    }
    // In a movie with a step: a frame the film never draws (at its end) is
    // not drawn to find this out, whether it would fail or never end. And a
    // time only the step uses.
    let step = "<< /Size [64 48] /Duration 1 /FPS 10 /Step /step >> animation ";
    let after = "/audio.beat 0 eventtime { } after";
    for (name, body, scene) in [
        (
            "step_fails",
            "/k 1 def",
            &*format!("1 1 now sub div pop {after}"),
        ),
        (
            "step_hangs",
            "/k 1 def",
            &*format!("now 1 ge {{ {{ }} loop }} if {after}"),
        ),
        ("step_only", after, ""),
    ] {
        let src = format!("{step}/step {{ {body} }} def /scene {{ {DOT} {scene} }} def");
        only_warning(name, &src, &["--all"], "audio.beat");
    }
    // Used a great many times in one frame.
    let src = format!(
        "{SHORT}/T /audio.beat 4 eventtime def /scene {{ {DOT} 9000 {{ T {{ }} after }} repeat }} def"
    );
    only_warning("often", &src, &[], "audio.beat");
    // Of two tracks, the one that is not provided for is warned about.
    let src =
        format!("{SHORT}{guard} /scene {{ {DOT} T {{ }} after /hit 1 eventtime {{ }} after }} def");
    let (w, n) = silent("own_two", &src, &[]);
    assert_eq!((w.len(), n.len()), (1, 1), "{w:?} {n:?}");
    assert!(w[0].contains("`/hit`") && n[0].contains("`/audio.beat`"));
    // In a simulation's step too.
    let src = format!(
        "{SHORT}/step {{ now 1 gt {{ /hit 1 eventtime {{ }} after }} if }} def /scene {{ {DOT} }} def"
    );
    only_warning("own_step", &src, &[], "hit");
    // A live widget with a long clock is still left alone.
    let src = format!(
        "<< /Size [64 48] /Duration 2592000 /FPS 1 >> animation /T /click 0 eventtime 1 min def /scene {{ {DOT} 1 steadyfor }} def"
    );
    assert_eq!(silent("own_live", &src, &[]), (vec![], vec![]));
}

/// A program can ask for tracks of any name, and any number of them: what is
/// said of them stays short.
#[test]
fn what_is_said_of_made_up_tracks_is_bounded() {
    let src = format!(
        "{SHORT}0 1 80 {{ /k exch def 60000 string dup 0 k 33 add put cvn 0 eventtime pop }} for /scene {{ {DOT} }} def"
    );
    let (w, n) = silent("made_up", &src, &[]);
    assert!(w.is_empty() && n.len() == 9, "{} {}", w.len(), n.len());
    let size: usize = n.iter().map(String::len).sum();
    assert!(size < 10_000, "{size}");
    assert!(!n.concat().contains(char::is_control));
    // A warning is not among those left out.
    let src = format!(
        "{SHORT}/s 1 string def 97 1 110 {{ s exch 0 exch put s cvn 0 eventtime pop }} for /snare tempo /scene {{ {DOT} }} def"
    );
    let (w, n) = silent("made_up_snare", &src, &[]);
    assert!(w.len() == 1 && w[0].contains("`/snare`"), "{w:?}");
    assert_eq!(n.len(), 8, "{n:?}");
}

/// `check`'s notes of two texts that show through each other (#745), in a
/// movie of 6 s whose `head` is a font set and whose scene is `scene`.
fn through(name: &str, fps: u32, defs: &str, scene: &str, extra: &[&str]) -> Vec<String> {
    let source = format!(
        "<< /Size [640 360] /Duration 6 /FPS {fps} /Background [0 0 0] >> animation
/head {{ /Helvetica-Bold 44 selectfont 1 setgray }} def
{defs}
/scene {{ head {scene} }} def"
    );
    let json = run(name, &source, extra);
    // (Some of these scenes stand still, which `check` says too.)
    assert!(
        warned(&json).iter().all(|w| w.starts_with("nothing moves")),
        "{name}: {json}"
    );
    strings(&json, "notes")
        .into_iter()
        .filter(|n| n.contains("show through each other"))
        .collect()
}

#[test]
fn other_strings_over_each_other_in_every_frame_do_not_fill_the_memory() {
    // 3,160 pairs a frame, none seen twice: all of them kept took 110 MB,
    // and the movie was stopped for it (#824).
    let source = "<< /Size [320 180] /Duration 2 /FPS 60 >> animation
/scene { frame 1 add srand /Helvetica 12 selectfont 1 setgray
  80 { 20 80 moveto rand 20 string cvs show } repeat } def";
    let json = run("overlap_noise", source, &["--all", "--max-memory-mb", "32"]);
    assert_eq!(json["ok"], true, "{json}");
    assert_eq!(json["overlap_scan"]["pairs"], 1000, "{json}");
}

/// Two headings in one place, the second coming as the first goes, over
/// `secs` seconds from 2 s.
fn cross_fade(secs: f64) -> String {
    format!(
        "/u now 2 sub {secs} div 0 max 1 min def
  1 u sub {{ 60 160 moveto (Rain falls) show }} faded
  u {{ 60 160 moveto (Sand filters) show }} faded"
    )
}

#[test]
fn two_headings_that_cross_fade_are_noted_and_a_fade_of_a_few_frames_is_not() {
    for fps in [24, 30, 60] {
        for extra in [&[][..], &["--all"]] {
            let slow = through("fade_slow", fps, "", &cross_fade(0.5), extra);
            assert_eq!(slow.len(), 1, "{fps} fps {extra:?}: {slow:?}");
            assert!(
                slow[0].contains("(Rain falls) and (Sand filters)"),
                "{slow:?}"
            );
            assert!(slow[0].contains("psanim sheet --frame"), "{slow:?}");
            let quick = through("fade_quick", fps, "", &cross_fade(0.3), extra);
            assert!(quick.is_empty(), "{fps} fps {extra:?}: {quick:?}");
        }
    }
    // The span is where both read, about the middle of the fade.
    let slow = through("fade_span", 30, "", &cross_fade(1.0), &[]);
    assert!(
        slow[0].contains("frames 69 to 81 (t=2.30s to 2.70s)"),
        "{slow:?}"
    );
}

#[test]
fn texts_left_over_each_other_are_noted_however_they_are_drawn() {
    let cases = [
        (
            "show",
            "",
            "60 160 moveto (Rain falls) show 90 170 moveto (Sand filters) show",
        ),
        (
            "centred and spaced",
            "",
            "320 160 moveto (Rain falls) showcenter 170 165 moveto 2 0 (Sand filters) ashow",
        ),
        // A placed component draws with words of its own.
        (
            "component",
            "/part << /Size [640 360] /Duration 6 /Scene { /Helvetica-Bold 44 selectfont 1 setgray
               60 160 moveto (Rain falls) show } >> component",
            "/part << >> place 90 170 moveto (Sand filters) show",
        ),
        (
            "library",
            "/pktype use /in << /Motion /rise /Seconds 1 >> def
             /line { /title 40 face /fg ink [40 120 560 80] /w showin } def",
            "0 6 in << /Motion /fade /Seconds 1 >> { (Rain falls) line } onstage
             0 6 in << /Motion /fade /Seconds 1 >> { (Sand filters) line } onstage",
        ),
    ];
    for (name, defs, scene) in cases {
        let notes = through("left", 30, defs, scene, &[]);
        assert_eq!(notes.len(), 1, "{name}: {notes:?}");
    }
}

#[test]
fn texts_that_read_are_not_noted_as_showing_through() {
    let cases = [
        // One string twice: a shadow, a glow, an outline; in parts too.
        (
            "shadow",
            "0.5 setgray 63 157 moveto (Rain falls) show 1 setgray 60 160 moveto (Rain falls) show",
        ),
        (
            "glow",
            "1 1 5 { /i exch def 0.3 { 60 i add 160 moveto (Rain falls) show } faded } for 60 160 moveto (Rain) show",
        ),
        (
            "shadow of a line set in words",
            "0.6 setgray 62 158 moveto (Rain falls) show 1 setgray 60 160 moveto (Rain ) show (falls) show",
        ),
        // A plate covers the text under it, whole or nearly.
        (
            "plate",
            "60 160 moveto (Rain falls) show 0.2 setgray 40 140 400 70 rectfill 1 setgray 60 160 moveto (Sand filters) show",
        ),
        (
            "dimming plate",
            "60 160 moveto (Rain falls) show 0.85 { 0 setgray 40 140 400 70 rectfill } faded 1 setgray 60 160 moveto (Sand filters) show",
        ),
        // Only a sliver of it is left: its feet, its first letters.
        (
            "feet",
            "60 160 moveto (Rain falls) show 0 setgray 40 161 400 100 rectfill 1 setgray 90 160 moveto (Sand filters) show",
        ),
        (
            "a letter",
            "60 160 moveto (Rain falls) show 0 setgray 90 140 400 100 rectfill 1 setgray 60 160 moveto (Sand filters) show",
        ),
        // It comes and goes, and is never there for long.
        (
            "flicker",
            "60 160 moveto (Rain falls) show frame 3 mod 0 eq { 90 160 moveto (Sand filters) show } if",
        ),
        // Boxes that meet where no glyphs do.
        (
            "close lines",
            "60 160 moveto (Rain falls) show 60 126 moveto (Sand filters) show",
        ),
        (
            "in a gap",
            "60 160 moveto (Rain                  falls) show 190 160 moveto (Sand) show",
        ),
        // A faint text behind: a watermark; and a word many times larger.
        (
            "watermark",
            "0.15 setgray 60 160 moveto (CONFIDENTIAL) show 1 setgray 70 165 moveto (Sand filters) show",
        ),
        (
            "display word",
            "0.5 setgray /Helvetica-Bold 190 selectfont 40 110 moveto (Rain) show head 1 0.6 0 setrgbcolor 70 165 moveto (Sand filters) show",
        ),
        // A glyph at a time, and text that changes in place.
        (
            "letters",
            "/x 60 def [ (R) (A) (I) (N) (F) (A) (L) (L) ] { x 160 moveto dup show stringwidth pop 0.5 mul /x exch x add def } forall",
        ),
        (
            "counter",
            "60 160 moveto (10:41:07) show 0.8 { 60 160 moveto (10:41:28) show } faded",
        ),
        (
            "clipped away",
            "60 160 moveto (Rain falls) show gsave 0 0 640 100 rectclip 60 160 moveto (Sand filters) show grestore",
        ),
    ];
    for (name, scene) in cases {
        let notes = through("reads", 30, "", scene, &["--all"]);
        assert!(notes.is_empty(), "{name}: {notes:?}");
    }
    // The controls of the two that hang on one number: a plate and a word
    // behind that do let the other text be read.
    for (name, scene) in [
        (
            "thin plate",
            "60 160 moveto (Rain falls) show 0.3 { 0 setgray 40 140 400 70 rectfill } faded 1 setgray 60 160 moveto (Sand filters) show",
        ),
        (
            "word behind",
            "0.6 setgray 60 160 moveto (CONFIDENTIAL) show 1 setgray 70 165 moveto (Sand filters) show",
        ),
    ] {
        let notes = through("controls", 30, "", scene, &[]);
        assert_eq!(notes.len(), 1, "{name}: {notes:?}");
    }
}

#[test]
fn a_movie_that_keeps_state_says_nothing_of_texts_over_each_other() {
    let scene = "60 160 moveto (Rain falls) show 90 170 moveto (Sand filters) show";
    let notes = through("stateful", 30, "/step { } def", scene, &["--count", "4"]);
    assert!(notes.is_empty(), "{notes:?}");
}
