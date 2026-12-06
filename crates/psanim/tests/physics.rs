//! pkphysics: worlds of balls, pins, walls and pockets kept in `step`
//! state. What these check: the step is deterministic to the bit (the
//! golden file is also what `scripts/wasm_smoke.mjs` compares the browser
//! engine with), a seek replays to the same state as playing forward, a
//! widget's clicks and held button reach `step` from a CSV, and the words
//! report hits, pockets and rest as they say.

use std::path::Path;

use psanim::{Movie, Options, Signals};

fn fixture(name: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/physics")
        .join(name);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn load_with(src: &str, options: &Options) -> Movie {
    Movie::load(src, options).unwrap_or_else(|e| panic!("{e}"))
}

fn load(src: &str) -> Movie {
    load_with(src, &Options::default())
}

/// What the scene prints at `t`.
fn printed(m: &mut Movie, t: f64) -> String {
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    m.take_output()
}

/// Set `PSANIM_UPDATE_GOLDEN=1` to write the golden file again, after a
/// change to the step that is meant to change its results.
#[test]
fn the_step_prints_the_golden_bits() {
    let src = fixture("determinism.ps");
    let got = printed(&mut load(&src), 4.0);
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/physics/determinism.txt");
    if std::env::var_os("PSANIM_UPDATE_GOLDEN").is_some() {
        std::fs::write(&golden, &got).unwrap();
    }
    let want = std::fs::read_to_string(&golden).unwrap();
    assert!(got.lines().count() == 8 && got.len() > 2000, "{got}");
    assert_eq!(
        got, want,
        "the step's results changed; if that was meant, run with PSANIM_UPDATE_GOLDEN=1 and say why in the commit"
    );
}

#[test]
fn a_seek_replays_to_the_state_playing_forward_reached() {
    let src = fixture("determinism.ps");
    let mut forward = load(&src);
    let mut want = String::new();
    for k in 0..=150 {
        want = printed(&mut forward, k as f64 / 30.0);
    }
    let mut jumpy = load(&src);
    for t in [4.9, 0.3, 5.0, 2.2] {
        printed(&mut jumpy, t);
    }
    assert_eq!(printed(&mut jumpy, 5.0), want);
    // And the same frame's pixels.
    let px = forward.render_at(5.0).unwrap().premultiplied.to_vec();
    jumpy.render_at(1.0).unwrap();
    assert_eq!(jumpy.render_at(5.0).unwrap().premultiplied, &px[..]);
}

/// A widget's launcher: a click fires one ball, and holding the button
/// fires one every 0.1 s while it is held. Inputs come from a CSV as a
/// live host would send them.
const LAUNCHER: &str = "%!PS
<< /Size [200 200] /Duration 4 /FPS 30 /StepRate 60 >> animation
/pkphysics use
/w << /Walls [[0 0 200 0]] /MaxBalls 100 >> worldnew def
/clicks 0 def /lastshot -99 def /fired [] def
/fire { w 100 150 0 0 worldadd /id exch def /fired [ fired aload pop now ] def } def
/step {
  /click eventcount dup clicks gt { /clicks exch def fire } { pop } ifelse
  /mousedown signal 0.5 gt { frame lastshot sub 6 ge { /lastshot frame def fire } if } if
  w dt worldstep
} def
/scene { fired == w worldcount == } def
";

#[test]
fn clicks_and_a_held_button_reach_step_from_a_csv() {
    // A CSV signal is read straight between its rows, so a press is a row
    // either side of each edge.
    let csv =
        "t,mousedown,click!\n0,0,\n0.5,0,x\n1.0,0,x\n1.99,0,\n2.0,1,\n2.44,1,\n2.45,0,\n3.0,0,x\n";
    let opts = Options {
        signals: Signals::from_csv(csv).unwrap(),
        ..Options::default()
    };
    let mut m = load_with(LAUNCHER, &opts);
    let out = printed(&mut m, 3.9);
    let mut lines = out.lines();
    let fired: Vec<f64> = lines
        .next()
        .unwrap()
        .trim_matches(['[', ']'])
        .split_whitespace()
        .map(|s| s.parse().unwrap())
        .collect();
    // One ball at each click (the tick at or after it) and five while the
    // button is held from 2.0 to 2.45 s.
    let want = [0.5, 1.0, 2.0, 2.1, 2.2, 2.3, 2.4, 3.0];
    assert_eq!(fired.len(), want.len(), "{fired:?}");
    for (got, want) in fired.iter().zip(want) {
        assert!((got - want).abs() < 0.02, "{fired:?}");
    }
    assert_eq!(lines.next(), Some("8"));
    // Seeking back and forth gives the same launches.
    printed(&mut m, 1.2);
    assert_eq!(printed(&mut m, 3.9), out);
}

#[test]
fn pins_report_hits_pockets_count_and_balls_come_to_rest() {
    let src = "%!PS
<< /Size [200 200] /Duration 4 /FPS 30 /StepRate 60 >> animation
/pkphysics use
/w << /Pins [[100 120 4] [60 120 4]] /Walls [[0 0 200 0]] /Pockets [[30 0 60 30]] >> worldnew def
/hits 0 def /pocketed 0 def /lost 0 def
/step {
  frame 0 eq { w 101 190 0 0 worldadd pop w 61 190 0 0 worldadd pop } if
  w dt worldstep
  w { pop exch dup /pin eq { pop pop /hits hits 1 add def } {
        /pocket eq { pop /pocketed pocketed 1 add def } { pop } ifelse } ifelse } worldevents
} def
/scene { hits == pocketed == w worldcount == w worldmoving ==
         w 0 worldpinage == w 0 worldpocketcount == w 0 worldpocketage == } def
";
    let mut m = load(src);
    let out = printed(&mut m, 3.0);
    let v: Vec<f64> = out.lines().map(|l| l.parse().unwrap()).collect();
    assert!(v[0] >= 2.0, "both pins hit: {out}");
    assert_eq!(v[1], 1.0, "one ball pocketed: {out}");
    assert_eq!(v[2], 1.0, "one left: {out}");
    assert_eq!(v[3], 0.0, "and it is asleep on the floor: {out}");
    assert!(v[4] > 1.5 && v[4] < 3.0, "pin 0 was hit early on: {out}");
    assert_eq!(v[5], 1.0);
    assert!(v[6] > 1.0 && v[6] < 3.0, "{out}");
}

#[test]
fn a_tray_of_balls_settles_without_overlap_and_wakes_when_struck() {
    let src = "%!PS
<< /Size [200 200] /Duration 6 /FPS 30 /StepRate 60 >> animation
/pkphysics use
/w << /Walls [[40 120 40 20 160 20 160 120]] /Radius 5 >> worldnew def
/step {
  frame 3 mod 0 eq frame 60 lt and { w 100 frame 7 mul 11 mod 5 sub add 110 0 0 worldadd pop } if
  frame 240 eq { w 70 150 150 -400 worldadd pop } if
  w dt worldstep
} def
/scene { w worldmoving == w /Balls get == } def
";
    let mut m = load(src);
    let settled = printed(&mut m, 3.9);
    let mut lines = settled.lines();
    assert_eq!(lines.next(), Some("0"), "all asleep: {settled}");
    let balls: Vec<Vec<f64>> = lines
        .next()
        .unwrap()
        .trim_start_matches("[[")
        .trim_end_matches("]]")
        .split("] [")
        .map(|b| b.split_whitespace().map(|s| s.parse().unwrap()).collect())
        .collect();
    assert_eq!(balls.len(), 20);
    for (i, a) in balls.iter().enumerate() {
        assert!(
            a[1] >= 24.9 && a[0] >= 44.9 && a[0] <= 155.1,
            "inside the tray: {a:?}"
        );
        for b in &balls[i + 1..] {
            let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
            assert!(d > 9.5, "overlap {d}: {a:?} {b:?}");
        }
    }
    // A ball thrown in at 4 s wakes some.
    let struck = printed(&mut m, 4.4);
    let moving: usize = struck.lines().next().unwrap().parse().unwrap();
    assert!(
        moving >= 2,
        "{moving} moving after the strike: the ball and one it woke"
    );
}

#[test]
fn a_full_world_refuses_a_ball_and_ids_are_never_reused() {
    let src = "%!PS
<< /Size [100 100] /Duration 1 >> animation /pkphysics use
/w << /MaxBalls 2 /Pockets [[0 -100 100 50]] >> worldnew def
[ w 50 50 0 0 worldadd w 50 60 0 0 worldadd w 50 70 0 0 worldadd ] ==
w 2 worldstep w worldcount ==
[ w 50 50 0 0 worldadd ] ==
/scene { } def
";
    let mut m = load(src);
    let out = m.take_output();
    assert_eq!(out, "[0 1 -1]\n0\n[2]\n");
}

#[test]
fn worldarc_gives_the_points_of_an_arc() {
    let src = "%!PS
<< /Size [100 100] /Duration 1 >> animation /pkphysics use
0 0 10 0 90 2 worldarc { 1000 mul round 1000 div } forall 6 array astore ==
/scene { } def
";
    let mut m = load(src);
    assert_eq!(m.take_output(), "[10.0 0.0 7.071 7.071 0.0 10.0]\n");
}

/// Long diagonal walls index only the cells near their lines, so many of
/// them are well within the grid's limit (Codex, PR #354).
#[test]
fn many_long_diagonal_walls_make_a_world() {
    let src = "%!PS
<< /Size [100 100] /Duration 1 >> animation /pkphysics use
/w << /Walls [ 0 1 99 { 10 mul dup 0 exch 2000 exch 2000 add 4 array astore } for ] /Radius 2 >> worldnew def
w worldcount ==
/scene { } def
";
    let mut m = load(src);
    assert_eq!(m.take_output(), "0\n");
}

#[test]
fn a_bad_world_is_refused_with_a_reason() {
    for (spec, says) in [
        ("<< /Pins [[1 2]] >>", "/Pins entry 0 is [x y r]"),
        ("<< /Walls [[1 2 3]] >>", "/Walls entry 0"),
        ("<< /Gravity 3 >>", "/Gravity"),
        ("<< /Restitution 2 >>", "kick"),
        ("<< /Pinz [] >>", "worldnew has no /Pinz"),
        (
            "<< /Pins [ 0 1 4095 { pop [0 0 10000] } for ] >>",
            "overlap too much",
        ),
    ] {
        let src = format!(
            "%!PS\n<< /Size [100 100] /Duration 1 >> animation /pkphysics use {spec} worldnew pop /scene {{ }} def"
        );
        let err = Movie::load(&src, &Options::default())
            .err()
            .unwrap_or_else(|| panic!("{spec} was accepted"));
        assert!(err.to_string().contains(says), "{spec}: {err}");
    }
}
