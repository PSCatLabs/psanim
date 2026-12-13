//! Hit regions (#78): `hitregion` names a shape of the frame, and
//! `Movie::hits_at` says which names hold a point of the last frame drawn,
//! in canvas units with y up (the `mousex` and `mousey` space).

use psanim::{Movie, Options, Scale};

fn load(src: &str) -> Movie {
    Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn load_scaled(src: &str, scale: f64) -> Movie {
    let options = Options {
        scale: Scale::Factor(scale),
        ..Options::default()
    };
    Movie::load(src, &options).unwrap_or_else(|e| panic!("{e}"))
}

/// Two buttons, `ok` under `top` where they overlap, on a 100 by 50 canvas.
const BUTTONS: &str = "<< /Size [100 50] /Duration 2 /FPS 10 >> animation /rp { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
/scene {
  0.2 setgray 10 10 40 20 rp /ok hitregion fill
  0.8 setgray 40 15 30 20 rp /top hitregion fill
} def";

#[test]
fn a_point_names_the_regions_that_hold_it_topmost_first() {
    let mut m = load(BUTTONS);
    assert!(m.hits_at(20.0, 20.0).is_empty(), "nothing before a frame");
    m.render_at(0.0).unwrap();
    assert_eq!(m.hits_at(20.0, 20.0), ["ok"]);
    assert_eq!(m.hits_at(45.0, 20.0), ["top", "ok"]);
    assert_eq!(m.hits_at(65.0, 30.0), ["top"]);
    assert!(m.hits_at(90.0, 45.0).is_empty());
    // y is up: (20, 40) is above `ok`, not inside it.
    assert!(m.hits_at(20.0, 40.0).is_empty());
    // Off the canvas, and not a number: nothing.
    assert!(m.hits_at(-5.0, 20.0).is_empty());
    assert!(m.hits_at(20.0, 60.0).is_empty());
    assert!(m.hits_at(f64::NAN, 20.0).is_empty());
}

#[test]
fn the_point_is_in_canvas_units_at_any_scale() {
    let mut m = load_scaled(BUTTONS, 2.5);
    m.render_at(0.0).unwrap();
    assert_eq!(m.hits_at(20.0, 20.0), ["ok"]);
    assert_eq!(m.hits_at(45.0, 20.0), ["top", "ok"]);
    assert!(m.hits_at(20.0, 40.0).is_empty());
}

#[test]
fn a_frame_has_only_the_regions_it_tagged() {
    // `go` only in the first second.
    let mut m = load(
        "<< /Size [100 50] /Duration 2 /FPS 10 >> animation /rp { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
         /scene { 10 10 40 20 rp now 1 lt { /go } { /stop } ifelse hitregion fill } def",
    );
    m.render_at(0.5).unwrap();
    assert_eq!(m.hits_at(20.0, 20.0), ["go"]);
    m.render_at(1.5).unwrap();
    assert_eq!(m.hits_at(20.0, 20.0), ["stop"]);
}

#[test]
fn a_failed_frame_has_no_regions() {
    let mut m = load(
        "<< /Size [100 50] /Duration 2 /FPS 10 >> animation /rp { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
         /scene { 10 10 40 20 rp /ok hitregion fill now 1 ge { nosuchword } if } def",
    );
    m.render_at(0.5).unwrap();
    assert_eq!(m.hits_at(20.0, 20.0), ["ok"]);
    assert!(m.render_at(1.5).is_err());
    assert!(m.hits_at(20.0, 20.0).is_empty());
}

#[test]
fn the_region_leaves_the_path_and_paints_nothing() {
    // eohitregion: the hole of a ring is not in it.
    let mut m = load(
        "<< /Size [100 100] /Duration 1 /FPS 10 >> animation /rp { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
         /scene {
           50 50 40 0 360 arc closepath 50 50 20 0 360 arc closepath
           /ring eohitregion
           currentpoint pop 0 gt { } { /lost-the-path missing } ifelse newpath
         } def",
    );
    let frame = m.render_at(0.0).unwrap().to_rgba8();
    assert!(
        frame.chunks(4).all(|p| p == frame[..4].as_ref()),
        "it painted"
    );
    assert_eq!(m.hits_at(50.0, 80.0), ["ring"]);
    assert!(m.hits_at(50.0, 50.0).is_empty());
}

#[test]
fn a_cached_layer_that_tags_a_region_has_it_on_every_frame() {
    let mut m = load(
        "<< /Size [100 50] /Duration 2 /FPS 10 >> animation /rp { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
         /scene { (chrome) { 0.4 setgray 10 10 40 20 rp /ok hitregion fill } cachedlayer } def",
    );
    for k in 0..4 {
        m.render_frame(k).unwrap();
        assert_eq!(m.hits_at(20.0, 20.0), ["ok"], "frame {k}");
    }
}

#[test]
fn a_moving_motion_tags_nothing_and_one_at_rest_tags_as_usual() {
    let mut m = load(
        "<< /Size [100 50] /Duration 3 /FPS 10 >> animation /rp { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
         /pkmotion use
         /scene { 0.5 [/rise 0.8] { 10 10 40 20 rp /ok hitregion fill } enters } def",
    );
    // Arriving: the body is drawn on a layer placed elsewhere.
    m.render_at(0.8).unwrap();
    assert!(m.hits_at(20.0, 20.0).is_empty());
    // At rest: where it shows.
    m.render_at(2.5).unwrap();
    assert_eq!(m.hits_at(20.0, 20.0), ["ok"]);
}

#[test]
fn a_persistent_movie_has_its_overlay_regions_of_this_frame_only() {
    // The canvas is not erased between frames, but the regions are: the
    // overlay tags again each time, and last frame's name is gone.
    let mut m = load(
        "<< /Size [100 50] /Duration 2 /FPS 10 /Persist true >> animation /rp { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
         /scene { 0.2 setgray frame 10 mod 5 5 5 rectfill } def
         /overlay { 10 10 40 20 rp frame 2 mod 0 eq { /even } { /odd } ifelse hitregion newpath } def",
    );
    for k in [0, 1, 2, 2, 7] {
        m.render_frame(k).unwrap();
        let want = if k % 2 == 0 { "even" } else { "odd" };
        assert_eq!(m.hits_at(20.0, 20.0), [want], "frame {k}");
    }
}

#[test]
fn a_stateful_movie_has_its_scenes_regions() {
    let mut m = load(
        "<< /Size [100 50] /Duration 2 /FPS 10 >> animation /rp { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
         /x 0 def
         /setup { } def
         /step { /x x 1 add def } def
         /scene { x 10 add 10 20 20 rp /ball hitregion fill } def",
    );
    m.render_frame(0).unwrap();
    let first = m.hits_at(15.0, 15.0);
    m.render_frame(10).unwrap();
    assert_eq!(first, ["ball"]);
    assert!(m.hits_at(15.0, 15.0).is_empty(), "it moved right");
    assert_eq!(m.hits_at(30.0, 15.0), ["ball"]);
}
