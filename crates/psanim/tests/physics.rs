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
    assert!(got.lines().count() == 9 && got.len() > 2000, "{got}");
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

#[test]
fn worldcountin_counts_the_balls_whose_centre_is_in_a_box() {
    let src = "%!PS
<< /Size [100 100] /Duration 1 >> animation /pkphysics use
/w << /Walls [[0 0 100 0]] >> worldnew def
[[10 10] [50 50] [50 5] [60 20]] { w exch aload pop 0 0 worldadd pop } forall
w [0 0 60 20] worldcountin =only ( ) print w [40 40 20 20] worldcountin =only ( ) print
w [0 0 100 100] worldcountin =only ( ) print w [70 70 5 5] worldcountin =
/scene { } def
";
    let mut m = load(src);
    // The box takes its left and bottom edges, not its right and top: [60 20] is out of the first.
    assert_eq!(m.take_output(), "2 1 4 0\n");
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

/// What a movie of a world prints at `t`: `setup` is PostScript after
/// `/pkphysics use`, which must make `w` and `step`, and `scene` prints.
fn world_movie(setup: &str, scene: &str, t: f64) -> Vec<String> {
    let src = format!(
        "%!PS\n<< /Size [200 200] /Duration 6 /FPS 30 /StepRate 60 >> animation\n/pkphysics use\n{setup}\n/scene {{ {scene} }} def\n"
    );
    printed(&mut load(&src), t)
        .lines()
        .map(str::to_string)
        .collect()
}

/// Codex's case on #354: a pocket 1 unit deep and a ball fast enough to
/// step over it in one piece. The move is tested, not only where it ends.
#[test]
fn a_fast_ball_does_not_step_over_a_thin_pocket() {
    let out = world_movie(
        "/w << /Gravity [0 0] /Pockets [[0 49 100 1]] >> worldnew def
         w 50 51 0 -1000 worldadd pop
         /step { w dt worldstep } def",
        "w worldcount == w 0 worldpocketcount ==",
        0.5,
    );
    assert_eq!(out, ["0", "1"]);
}

/// A sensor crossed inside one piece (a start pocket at launch speed)
/// still counts the ball, and the ball goes on.
#[test]
fn a_fast_ball_through_a_thin_sensor_is_counted_once() {
    let out = world_movie(
        "/w << /Gravity [0 0] /Pockets [[0 49 100 1 /pass]] >> worldnew def
         w 50 51 0 -1000 worldadd pop
         /step { w dt worldstep } def",
        "w worldcount == w 0 worldpocketcount ==",
        0.2,
    );
    assert_eq!(out, ["1", "1"]);
}

/// Pockets are met in the order the move reaches them (Codex, #359): a
/// drain above a sensor takes the ball before the sensor can count it,
/// and of two drains crossed in one piece the first reached takes it.
#[test]
fn pockets_crossed_in_one_piece_are_met_in_order() {
    let out = world_movie(
        "/w << /Gravity [0 0] /Pockets [[0 50.3 100 0.2] [0 49.5 100 0.2 /pass]] >> worldnew def
         w 50 51 0 -1000 worldadd pop
         /v << /Gravity [0 0] /Pockets [[0 49.2 100 0.1] [0 49.8 100 0.1]] >> worldnew def
         v 50 51 0 -1000 worldadd pop
         /u << /Gravity [0 0] /Pockets [[0 49.2 100 0.1] [0 49.8 100 0.1 /pass]] >> worldnew def
         u 50 51 0 -1000 worldadd pop
         /step { w dt worldstep v dt worldstep u dt worldstep } def",
        "w 0 worldpocketcount == w 1 worldpocketcount ==
         v 0 worldpocketcount == v 1 worldpocketcount ==
         u 0 worldpocketcount == u 1 worldpocketcount ==",
        0.2,
    );
    assert_eq!(out, ["1", "0", "0", "1", "1", "1"]);
}

/// A sensor counts a ball that falls through it and lets it go on; a ball
/// that comes to rest inside one is counted once, not every step.
#[test]
fn a_sensor_counts_each_entry_and_lets_the_ball_go_on() {
    let out = world_movie(
        "/w << /Walls [[0 0 200 0]] /Pockets [[40 100 40 10 /pass] [120 0 40 30 /pass]] >> worldnew def
         w 60 190 0 0 worldadd pop  w 140 60 0 0 worldadd pop
         /events 0 def
         /step { w dt worldstep  w { pop pop pop /events events 1 add def } worldevents } def",
        "w worldcount == w worldmoving == w 0 worldpocketcount == w 1 worldpocketcount == events ==
         w /Balls get { 1 get 5.5 lt } forall and ==",
        3.0,
    );
    assert_eq!(
        out,
        ["2", "0", "1", "1", "2", "true"],
        "both balls on the floor"
    );
}

#[test]
fn a_removed_ball_is_gone_its_neighbours_wake_and_its_id_is_not_reused() {
    let out = world_movie(
        "/w << /Walls [[90 100 90 0 110 0 110 100]] /Radius 5 /MaxBalls 3 >> worldnew def
         [ w 100 10 0 0 worldadd w 100 25 0 0 worldadd w 100 40 0 0 worldadd w 100 60 0 0 worldadd ] /ids exch def
         /out [] def
         /step {
           frame 120 eq {                                     % all asleep, stacked: take the bottom one
             /out [ w worldmoving  w 0 worldremove  w 0 worldremove  w worldcount
                    w 100 80 0 0 worldadd ] def
           } if
           frame 121 eq { /out [ out aload pop w worldmoving ] def } if
           w dt worldstep
         } def",
        "ids == out == w worldcount == w worldmoving ==",
        3.5,
    );
    // Ids 0 1 2 then -1 (full); at 2 s: 0 moving, removed, not again, 2
    // left, a new ball gets id 3; the next tick all three are awake; by
    // 3.5 s they have fallen and slept again.
    assert_eq!(out, ["[0 1 2 -1]", "[0 true false 2 3 3]", "3", "0"]);
}

#[test]
fn a_tray_is_emptied_through_its_sensor() {
    let out = world_movie(
        "/w << /Walls [[40 60 40 0 160 0 160 60]] /Pockets [[40 0 120 40 /pass]] >> worldnew def
         /cleared -1 def
         /step {
           frame 3 mod 0 eq frame 60 lt and { w 100 frame 7 mul 11 mod 5 sub add 55 0 0 worldadd pop } if
           frame 180 eq { /cleared w 0 worldpocketclear def } if
           w dt worldstep
         } def",
        "w 0 worldpocketcount == cleared == w worldcount ==",
        3.5,
    );
    assert_eq!(out[0], "20", "each ball entered the sensor once: {out:?}");
    assert_eq!(out[1..], ["20", "0"], "{out:?}");
}

/// Two worlds that differ only in /pass are two worlds, not one cached.
#[test]
fn a_sensor_and_a_pocket_are_different_worlds() {
    let out = world_movie(
        "/a << /Gravity [0 0] /Pockets [[0 40 100 20]] >> worldnew def
         /b << /Gravity [0 0] /Pockets [[0 40 100 20 /pass]] >> worldnew def
         a 50 70 0 -200 worldadd pop  b 50 70 0 -200 worldadd pop
         /step { a dt worldstep b dt worldstep } def",
        "a worldcount == b worldcount == a /Id get b /Id get ne ==",
        1.0,
    );
    assert_eq!(out, ["0", "1", "true"]);
}

#[test]
fn removing_from_a_pocket_that_is_not_there_is_refused() {
    let src = "%!PS\n<< /Size [100 100] /Duration 1 >> animation /pkphysics use
/w << /Pockets [[0 0 10 10]] >> worldnew def w 1 worldpocketclear pop /scene { } def";
    let err = Movie::load(src, &Options::default())
        .err()
        .expect("accepted");
    assert!(err.to_string().contains("no pocket 1"), "{err}");
    let src = "%!PS\n<< /Size [100 100] /Duration 1 >> animation /pkphysics use
<< /Pockets [[0 0 10 10 /through]] >> worldnew pop /scene { } def";
    let err = Movie::load(src, &Options::default())
        .err()
        .expect("accepted");
    assert!(err.to_string().contains("/pass"), "{err}");
}
