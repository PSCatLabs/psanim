//! Soft and ragged edges (#32): `softclip`, a motion's `/feather`, the
//! soft `spotlight` and the `/softwipe-*` transitions. Each is opt-in: the
//! hard forms are untouched (their renders are compared byte for byte by
//! the render comparison), and these tests hold what the soft ones do.

use psanim::{Movie, Options};

const HEAD: &str = "<< /Size [100 40] /Duration 2 /FPS 10 /Background [0 0 0] >> animation\n";

fn load(body: &str) -> Movie {
    Movie::load(&format!("{HEAD}{body}"), &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

/// A rendered frame, owned.
struct Px {
    width: u32,
    premultiplied: Vec<u8>,
}

fn at(m: &mut Movie, k: u64) -> Px {
    let f = m.render_frame(k).unwrap_or_else(|e| panic!("{e}"));
    Px {
        width: f.width,
        premultiplied: f.premultiplied.to_vec(),
    }
}

fn frame(body: &str, k: u64) -> Px {
    at(&mut load(body), k)
}

/// Red at (x, y), y counted down from the top as pixels are.
fn red(f: &Px, x: u32, y: u32) -> u8 {
    f.premultiplied[((y * f.width + x) * 4) as usize]
}

const WHITE: &str = "{ 1 0 0 setrgbcolor 0 0 100 40 rectfill }";

#[test]
fn a_feather_ramps_across_the_path_edge() {
    let f = frame(
        &format!(
            "/scene {{ newpath 0 0 moveto 50 0 lineto 50 40 lineto 0 40 lineto closepath 20 {WHITE} softclip }} def"
        ),
        0,
    );
    assert_eq!(red(&f, 20, 20), 255, "well inside");
    assert_eq!(red(&f, 90, 20), 0, "well outside");
    let edge = i32::from(red(&f, 49, 20)) + i32::from(red(&f, 50, 20));
    assert!((edge - 255).abs() <= 12, "about half at the edge: {edge}");
    // Monotonic across the ramp.
    let row: Vec<u8> = (35..66).map(|x| red(&f, x, 20)).collect();
    assert!(row.windows(2).all(|w| w[0] >= w[1]), "{row:?}");
    assert!(row[0] > 240 && row[30] < 15, "{row:?}");
    // The path's top and bottom lie on the canvas edge: no fade there.
    assert_eq!(red(&f, 20, 0), 255);
    assert_eq!(red(&f, 20, 39), 255);
}

#[test]
fn no_feather_is_the_hard_clip() {
    let path = "newpath 10 5 moveto 47 5 lineto 47 26 lineto 10 26 lineto closepath";
    let soft = frame(&format!("/scene {{ {path} 0 {WHITE} softclip }} def"), 0);
    let hard = frame(
        &format!("/scene {{ gsave 10 5 37 21 rectclip {WHITE} exec grestore }} def"),
        0,
    );
    assert_eq!(soft.premultiplied, hard.premultiplied);
}

#[test]
fn outside_keeps_the_rest() {
    let path = "newpath 30 10 moveto 70 10 lineto 70 30 lineto 30 30 lineto closepath";
    let f = frame(
        &format!("/scene {{ {path} << /Feather 4 /Outside true >> {WHITE} softclip }} def"),
        0,
    );
    assert_eq!(red(&f, 50, 20), 0, "inside the path is left out");
    assert_eq!(red(&f, 5, 5), 255, "outside is kept");
}

#[test]
fn a_ragged_edge_wanders_and_stays_whole_pixels_without_a_feather() {
    let path = "newpath 0 0 moveto 50 0 lineto 50 40 lineto 0 40 lineto closepath";
    let f = frame(
        &format!("/scene {{ {path} << /Ragged 6 /Seed 4 >> {WHITE} softclip }} def"),
        0,
    );
    // Every pixel is all or nothing, and the edge is not one column.
    assert!(f.premultiplied.chunks(4).all(|p| p[0] == 0 || p[0] == 255));
    let ends: Vec<u32> = (0..40)
        .map(|y| (0..100).rev().find(|x| red(&f, *x, y) == 255).unwrap())
        .collect();
    let (lo, hi) = (ends.iter().min().unwrap(), ends.iter().max().unwrap());
    assert!(*lo >= 42 && *hi <= 57 && hi - lo >= 3, "{ends:?}");
    // Another seed, another edge.
    let g = frame(
        &format!("/scene {{ {path} << /Ragged 6 /Seed 5 >> {WHITE} softclip }} def"),
        0,
    );
    assert_ne!(f.premultiplied, g.premultiplied);
}

#[test]
fn ragged_slivers_tile_like_the_whole() {
    // A translucent wash through two slivers, one after the other, is the
    // wash through their union: the moved edges meet without a seam or an
    // overlap (Heron's sweep reveals rely on this).
    let rect = |x0: u32, x1: u32| {
        format!("newpath {x0} 0 moveto {x1} 0 lineto {x1} 40 lineto {x0} 40 lineto closepath")
    };
    let wash = "{ 0 0.5 1 setrgbcolor 0.4 setalpha 0 0 100 40 rectfill }";
    let spec = "<< /Ragged 5 /Seed 9 >>";
    let two = frame(
        &format!(
            "/scene {{ {} {spec} {wash} softclip {} {spec} {wash} softclip }} def",
            rect(10, 46),
            rect(46, 80)
        ),
        0,
    );
    let one = frame(
        &format!("/scene {{ {} {spec} {wash} softclip }} def", rect(10, 80)),
        0,
    );
    assert_eq!(two.premultiplied, one.premultiplied);
}

#[test]
fn the_body_runs_with_the_callers_stacks() {
    // The spec and the procedure are taken first; no dictionary is open
    // around the body; the operand it leaves stays for the caller.
    let f = frame(
        "/scene { countdictstack 7
           newpath 0 0 moveto 100 0 lineto 100 40 lineto 0 40 lineto closepath
           3 { 7 eq { 1 } { 0 } ifelse countdictstack } softclip
           exch 1 eq 3 1 roll eq and { 0 1 0 } { 1 0 0 } ifelse setrgbcolor 0 0 100 40 rectfill } def",
        0,
    );
    assert_eq!(&f.premultiplied[..4], &[0, 255, 0, 255]);
}

#[test]
fn bad_specs_and_groups_are_refused() {
    let path = "newpath 0 0 moveto 50 0 lineto 50 40 lineto closepath";
    for (spec, kind) in [
        ("<< /Fether 3 >>", "rangecheck"),
        ("(soft)", "typecheck"),
        ("<< /Feather (x) >>", "typecheck"),
    ] {
        let mut m = load(&format!("/scene {{ {path} {spec} {{ }} softclip }} def"));
        let e = m.render_frame(0).expect_err(spec);
        assert_eq!(e.kind, kind, "{spec}: {e}");
    }
    let mut m = load(&format!(
        "/scene {{ << >> begingroup {path} 3 {{ }} softclip endgroup }} def"
    ));
    let e = m.render_frame(0).expect_err("in a group");
    assert_eq!(e.kind, "groupnesting", "{e}");
    assert!(e.to_string().contains("softclip"), "{e}");
}

#[test]
fn a_soft_spotlight_feathers_round_the_box_and_the_plain_one_is_unchanged() {
    let draw = "/pkstage use << /bg [0 0 0] /fg [1 1 1] >> usetheme
                /scene { 1 1 1 setrgbcolor 0 0 100 40 rectfill [30 5 40 30] SPEC spotlight } def";
    let soft = frame(&draw.replace("SPEC", "<< /Amount 1 /Feather 10 >>"), 0);
    let hard = frame(&draw.replace("SPEC", "1"), 0);
    // Far from the box both wash fully; at its centre both leave it bright.
    assert_eq!(red(&soft, 5, 5), red(&hard, 5, 5));
    assert_eq!(red(&soft, 50, 20), 255);
    assert_eq!(red(&hard, 50, 20), 255);
    // Just outside the box the soft one is still partly lit.
    assert_eq!(red(&hard, 72, 20), 0);
    assert!(red(&soft, 72, 20) > 20, "{}", red(&soft, 72, 20));
    // The dictionary's /Amount defaults; an empty dictionary is a plain
    // half wash with no feather.
    let half = frame(&draw.replace("SPEC", "<< >>"), 0);
    let plain = frame(&draw.replace("SPEC", "0.5"), 0);
    assert_eq!(red(&half, 5, 5), red(&plain, 5, 5));
}

#[test]
fn a_feathered_wipe_is_gone_at_the_start_and_whole_at_the_end() {
    let body = |feather: &str| {
        format!(
            "/pkmotion use
             motions /fw {{ /u exch def << /wipe [0 0 u 1] {feather} >> }} put
             /scene {{ [/fw 1 /linear] {{ 1 0 0 setrgbcolor 10 10 80 20 rectfill }} entering }} def"
        )
    };
    let mut soft = load(&body("/feather 30"));
    let mut hard = load(&body(""));
    // Early: nothing of the soft wipe has reached full strength, and it
    // shows less than the hard one.
    let s1 = at(&mut soft, 1);
    let h1 = at(&mut hard, 1);
    let sum = |f: &Px| {
        f.premultiplied
            .chunks(4)
            .map(|p| u32::from(p[0]))
            .sum::<u32>()
    };
    assert!(
        s1.premultiplied.chunks(4).all(|p| p[0] < 255),
        "a soft start"
    );
    assert!(sum(&s1) < sum(&h1));
    // Mid-way the edge is a ramp, not a step.
    let s5 = at(&mut soft, 5);
    let row: Vec<u8> = (10..90).map(|x| red(&s5, x, 20)).collect();
    let partial = row.iter().filter(|v| **v > 10 && **v < 245).count();
    assert!(partial >= 15, "{row:?}");
    assert!(row.windows(2).all(|w| w[0] >= w[1]), "{row:?}");
    // In place: identical to the hard wipe and to no motion.
    assert_eq!(
        at(&mut soft, 12).premultiplied,
        at(&mut hard, 12).premultiplied
    );
}

#[test]
fn a_body_that_fails_leaves_the_next_frame_as_a_fresh_movie_draws_it() {
    let path = "newpath 0 0 moveto 50 0 lineto 50 40 lineto 0 40 lineto closepath";
    let src = format!(
        "/scene {{ {path} 6 frame 0 eq {{ {{ 1 0 0 setrgbcolor 0 0 9 9 rectfill nosuchword }} }} {{ {WHITE} }} ifelse softclip }} def"
    );
    let mut m = load(&src);
    assert!(m.render_frame(0).is_err());
    let after = at(&mut m, 1);
    let fresh = at(&mut load(&src), 1);
    assert_eq!(after.premultiplied, fresh.premultiplied);
}

#[test]
fn in_a_component_the_feather_grows_with_its_scale() {
    // A 50x40 component placed twice its size: the path's edge at its
    // x = 25 lands at 50, and the feather of 10 spans about 20 pixels.
    let f = frame(
        &format!(
            "/c << /Size [50 20] /Scene {{
                newpath 0 0 moveto 25 0 lineto 25 20 lineto 0 20 lineto closepath
                10 {WHITE} softclip }} >> component
             /scene {{ /c << /Box [0 0 100 40] >> place }} def"
        ),
        0,
    );
    let edge = i32::from(red(&f, 49, 20)) + i32::from(red(&f, 50, 20));
    assert!((edge - 255).abs() <= 16, "{edge}");
    let partial = (30..70)
        .filter(|x| (5..250).contains(&red(&f, *x, 20)))
        .count();
    assert!(partial >= 14, "{partial}");
    assert_eq!(red(&f, 10, 20), 255);
    assert_eq!(red(&f, 95, 20), 0);
}

#[test]
fn a_motions_feather_grows_with_a_components_scale() {
    // The same component at its own size and at twice it: the wipe's
    // ramp is twice as wide in pixels, the same in the component's units.
    let ramp = |bx: &str| {
        let f = frame(
            &format!(
                "/c << /Size [50 20] /Setup {{ /pkmotion use
                   motions /fw {{ /u exch def << /wipe [0 0 u 1] /feather 10 >> }} put }}
                   /Scene {{ 0.5 /fw {{ 1 0 0 setrgbcolor 0 0 50 20 rectfill }} motion }} >> component
                 /scene {{ /c << /Box {bx} >> place }} def"
            ),
            0,
        );
        (0..100)
            .filter(|x| (5..250).contains(&red(&f, *x, 5)))
            .count()
    };
    let (one, two) = (ramp("[0 20 50 20]"), ramp("[0 0 100 40]"));
    assert!(one >= 4, "{one}");
    assert!((two as f64 / one as f64 - 2.0).abs() < 0.5, "{one} {two}");
}

#[test]
fn a_soft_wipe_enters_and_leaves_the_canvas_without_a_jump() {
    // Black to white at 200 fps: no pixel changes by more than the moving
    // ramp allows between two frames, at the canvas's edges included,
    // where the edge comes on and goes off it.
    for side in ["right", "left", "up", "down"] {
        let mut m = Movie::load(
            &format!(
                "<< /Size [100 40] /Duration 3 /FPS 200 >> animation
                 /scene {{ [ [2 {{ 0 0 0 backdrop }}] [1 /softwipe-{side}] [2 {{ 1 1 1 backdrop }}] ] reel }} def"
            ),
            &Options::default(),
        )
        .unwrap();
        let mut prev = at(&mut m, 195).premultiplied;
        for k in 196..406 {
            let f = at(&mut m, k).premultiplied;
            let jump = f
                .iter()
                .zip(&prev)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap();
            assert!(jump <= 60, "{side}: frame {k} jumps by {jump}");
            prev = f;
        }
        assert!(prev.iter().all(|v| *v == 255), "{side}: ends on white");
    }
}

#[test]
fn a_soft_wipe_fades_in_while_its_edge_is_still_off_the_canvas() {
    // The first column brightens over the half feather the edge travels
    // before it reaches the canvas (5 units here), not in the one unit
    // after it does, as it would if only the mask on the canvas counted.
    let mut m = Movie::load(
        "<< /Size [100 40] /Duration 3 /FPS 200 >> animation
         /scene { [ [2 { 0 0 0 backdrop }] [1 /softwipe-right] [2 { 1 1 1 backdrop }] ] reel } def",
        &Options::default(),
    )
    .unwrap();
    let rising = (200..300)
        .map(|k| red(&at(&mut m, k), 0, 20))
        .filter(|v| (1..120).contains(v))
        .count();
    assert!(rising >= 6, "the first column rises in {rising} frames");
}

#[test]
fn a_soft_wipe_puts_a_translucent_clip_down_once() {
    // A half-strong incoming clip never shows stronger than half, at the
    // end of the wipe included, where it is raised to whole.
    let mut m = Movie::load(
        "<< /Size [100 40] /Duration 3 /FPS 100 >> animation
         /scene { [ [2 { 0 0 0 backdrop }] [1 /softwipe-right]
                    [2 { 1 1 1 setrgbcolor 0.5 setalpha 0 0 100 40 rectfill }] ] reel } def",
        &Options::default(),
    )
    .unwrap();
    let after = red(&at(&mut m, 250), 50, 20);
    for k in 100..201 {
        let f = at(&mut m, k);
        for x in [0, 50, 99] {
            assert!(
                red(&f, x, 20) <= after + 1,
                "frame {k} x {x}: {} over {after}",
                red(&f, x, 20)
            );
        }
    }
    assert_eq!(red(&at(&mut m, 200), 99, 20), after);
}
