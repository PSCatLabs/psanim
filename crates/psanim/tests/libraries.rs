//! The expressive libraries, end to end: what their words promise, and
//! how they compose with each other and with the engine's time model.

use psanim::{Frame, Movie, Options};

const HEAD: &str = "<< /Size [200 120] /Duration 4 /FPS 10 /Background [0 0 0] >> animation
/pkstage use /pkmotion use /pktype use /pkdiagram use /pkcode use /pkchart use /pkink use /pkfigure use /pkpixel use /pkaudio use /pkphysics use /pkpachinko use\n";

fn load(body: &str) -> Movie {
    Movie::load(&format!("{HEAD}{body}"), &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

/// What `expr` prints (with `==`) when run in the scene at time `t`.
fn eval_at(setup: &str, expr: &str, t: f64) -> String {
    let mut m = load(&format!("{setup}\n/scene {{ {expr} }} def"));
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    m.take_output().trim().to_string()
}

fn nums(text: &str) -> Vec<f64> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e'))
        .filter_map(|s| s.parse().ok())
        .collect()
}

fn pixels(m: &mut Movie, t: f64) -> Vec<u8> {
    m.render_at(t)
        .unwrap_or_else(|e| panic!("{e}"))
        .premultiplied
        .to_vec()
}

/// The box of pixels that are not black, as (x0, y0, x1, y1), and how many.
fn ink(f: &Frame) -> Option<(u32, u32, u32, u32, usize)> {
    let mut b: Option<(u32, u32, u32, u32, usize)> = None;
    for y in 0..f.height {
        for x in 0..f.width {
            let o = ((y * f.width + x) * 4) as usize;
            if f.premultiplied[o..o + 3].iter().any(|c| *c > 8) {
                b = Some(match b {
                    None => (x, y, x + 1, y + 1, 1),
                    Some((x0, y0, x1, y1, n)) => {
                        (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1), n + 1)
                    }
                });
            }
        }
    }
    b
}

fn ink_at(m: &mut Movie, t: f64) -> Option<(u32, u32, u32, u32, usize)> {
    ink(&m.render_at(t).unwrap_or_else(|e| panic!("{e}")))
}

const BLOCK: &str = "/blk { 1 1 1 setrgbcolor 60 40 80 40 rectfill } def";

// --- motions ---------------------------------------------------------------

#[test]
fn an_entrance_is_absent_before_moving_during_and_exactly_the_drawing_after() {
    let mut plain = load(&format!("{BLOCK} /scene {{ blk }} def"));
    let rest = pixels(&mut plain, 0.0);
    for name in [
        "fade",
        "rise",
        "fall",
        "slide-left",
        "slide-right",
        "pop",
        "grow",
        "zoom",
        "drop",
        "focus",
        "spin",
        "flip",
        "unfold",
        "unroll",
        "wipe-right",
        "wipe-left",
        "wipe-up",
        "wipe-down",
        "mask-up",
        "mask-down",
        "mask-right",
    ] {
        let mut m = load(&format!(
            "{BLOCK} /scene {{ 1 [/{name} 1] {{ blk }} enters }} def"
        ));
        assert!(
            ink_at(&mut m, 0.5).is_none(),
            "{name}: visible before its time"
        );
        assert!(ink_at(&mut m, 1.0).is_none(), "{name}: visible at u = 0");
        let mid = pixels(&mut m, 1.4);
        assert!(mid != rest, "{name}: already at rest part-way");
        assert!(mid.iter().any(|b| *b > 8), "{name}: nothing drawn part-way");
        assert_eq!(
            pixels(&mut m, 2.1),
            rest,
            "{name}: not the plain drawing once done"
        );
    }
}

#[test]
fn an_emphasis_rests_before_and_after_and_moves_between() {
    let mut plain = load(&format!("{BLOCK} /scene {{ blk }} def"));
    let rest = pixels(&mut plain, 0.0);
    for name in [
        "pulse", "shake", "wobble", "jump", "squash", "blink", "tada", "dim",
    ] {
        let mut m = load(&format!(
            "{BLOCK} /scene {{ 1 [/{name} 1] {{ blk }} emphasized }} def"
        ));
        assert_eq!(pixels(&mut m, 0.5), rest, "{name}: moves before its time");
        assert!(pixels(&mut m, 1.4) != rest, "{name}: does nothing");
        assert_eq!(pixels(&mut m, 2.2), rest, "{name}: does not come back");
    }
}

#[test]
fn a_motion_measures_the_drawing_so_scale_is_about_its_own_centre() {
    // The block's centre is (100, 60) in canvas units; pixels are y down.
    let mut m = load(&format!(
        "{BLOCK} /scene {{ 0.5 [/grow 1 /linear] {{ blk }} motion }} def"
    ));
    let (x0, y0, x1, y1, _) = ink_at(&mut m, 0.0).unwrap();
    assert!((f64::from(x0 + x1) / 2.0 - 100.0).abs() <= 1.0, "{x0} {x1}");
    assert!((f64::from(y0 + y1) / 2.0 - 60.0).abs() <= 1.0, "{y0} {y1}");
    assert!(
        (38..=42).contains(&(x1 - x0)),
        "half of 80 wide: {}",
        x1 - x0
    );
    // /unfold grows from the bottom edge: the bottom stays put.
    let mut m = load(&format!(
        "{BLOCK} /scene {{ 0.5 /unfold {{ blk }} motion }} def"
    ));
    let (_, y0, _, y1, _) = ink_at(&mut m, 0.0).unwrap();
    assert_eq!(y1, 80, "the bottom edge (canvas y = 40) must not move");
    assert!((18..=22).contains(&(y1 - y0)));
}

#[test]
fn a_masked_motion_never_leaves_the_drawings_box_and_a_wipe_shows_part_of_it() {
    let mut m = load(&format!(
        "{BLOCK} /scene {{ 0 [/mask-up 2 /linear] {{ blk }} enters }} def"
    ));
    for t in [0.3, 0.8, 1.4] {
        let (x0, y0, x1, y1, _) = ink_at(&mut m, t).unwrap();
        assert!(
            x0 >= 60 && x1 <= 140 && y0 >= 40 && y1 <= 80,
            "t={t}: {x0} {y0} {x1} {y1}"
        );
    }
    let mut m = load(&format!(
        "{BLOCK} /scene {{ 0.25 /wipe-right {{ blk }} motion }} def"
    ));
    let (x0, _, x1, _, _) = ink_at(&mut m, 0.0).unwrap();
    assert_eq!((x0, x1), (60, 80));
}

#[test]
fn a_moving_layer_stays_inside_the_box_it_began_in() {
    // #233: the body is drawn under the clip and then moved; under an
    // upright box on whole pixels the placed layer stays inside the box.
    // The box [20 10 100 60] is pixels x 20..120, y 50..110.
    for motion in [
        "/rise",
        "/drop",
        "/slide-left",
        "/slide-right",
        "/pop",
        "/focus",
    ] {
        for u in [0.1, 0.4, 0.8] {
            let mut m = load(&format!(
                "/scene {{ [20 10 100 60] {{ {u} {motion} {{ 1 1 1 setrgbcolor 0 0 100 30 rectfill }} motion }} within }} def"
            ));
            if let Some((x0, y0, x1, y1, _)) = ink_at(&mut m, 0.0) {
                assert!(
                    x0 >= 20 && x1 <= 120 && y0 >= 50 && y1 <= 110,
                    "{motion} at {u}: {x0} {y0} {x1} {y1}"
                );
            }
        }
    }
    // Before, a rise inside the box showed below it.
    let mut m = load(
        "/scene { [20 10 100 60] { 0.5 /rise { 1 1 1 setrgbcolor 0 0 100 30 rectfill } motion } within } def",
    );
    assert_eq!(ink_at(&mut m, 0.0).map(|b| b.3), Some(110));
    // Nested boxes: confined to the outer box.
    let mut m = load(
        "/scene { [20 10 100 60] { [10 10 200 30] { 0.3 /slide-left { 1 1 1 setrgbcolor 0 0 90 20 rectfill } motion } within } within } def",
    );
    let (_, _, x1, _, _) = ink_at(&mut m, 0.0).unwrap();
    assert!(x1 <= 120, "{x1}");
    // A component's box holds its motions.
    let mut m = load(
        "/c << /Size [100 60] /Duration 4 /Scene { 0.5 /rise { 1 1 1 setrgbcolor 0 0 100 30 rectfill } motion } >> component
         /scene { /c << /Box [20 10 100 60] >> place } def",
    );
    let (x0, y0, x1, y1, _) = ink_at(&mut m, 0.0).unwrap();
    assert!(
        x0 >= 20 && x1 <= 120 && y0 >= 50 && y1 <= 110,
        "{x0} {y0} {x1} {y1}"
    );
    // A drawing larger than the box moves as the part that shows.
    let pop = |w: u32| {
        let mut m = load(&format!(
            "/scene {{ [20 10 100 60] {{ 0.5 /pop {{ 1 1 1 setrgbcolor 0 0 {w} 60 rectfill }} motion }} within }} def"
        ));
        ink_at(&mut m, 0.0).map(|b| (b.0, b.2))
    };
    assert_eq!(pop(100), pop(300));
}

#[test]
fn a_clip_that_is_not_a_whole_pixel_box_is_left_as_it_was() {
    // Curved, turned and fractional clips are not confined yet (#271):
    // the motion renders exactly as before #233, which is the same scene
    // with pkmotion's `.motionclip` taken out.
    let as_before = "/.motionclip { } def";
    let body = |clip: &str| {
        format!(
            "/scene {{ gsave {clip} 0.4 /rise {{ 1 0.5 0.25 setrgbcolor 30 10 80 30 rectfill }} motion
               0.6 /slide-right {{ 0.25 0.5 1 setrgbcolor 60 50 60 30 rectfill }} motion grestore }} def"
        )
    };
    for clip in [
        "newpath 100 60 40 0 360 arc clip newpath",
        "100 60 translate 30 rotate newpath -40 -30 80 60 rectclip",
        "newpath 20.4 10.6 100.3 60.5 rectclip",
        "newpath 100 60 300 0 360 arc clip newpath 20.4 10.6 100.3 60.5 rectclip",
        "newpath 20 10 moveto 70 10 lineto 120 10 lineto 120 70 lineto 20 70 lineto closepath clip newpath",
    ] {
        let now = pixels(&mut load(&body(clip)), 0.0);
        let before = pixels(&mut load(&format!("{as_before}\n{}", body(clip))), 0.0);
        assert!(now == before, "{clip}: differs from before #233");
    }
    // The control: under a box on whole pixels the two differ.
    let clip = "newpath 20 10 100 60 rectclip";
    let now = pixels(&mut load(&body(clip)), 0.0);
    let before = pixels(&mut load(&format!("{as_before}\n{}", body(clip))), 0.0);
    assert!(now != before, "a box's motion is not confined");
    // With no clip at all, nothing changes either.
    let now = pixels(&mut load(&body("")), 0.0);
    let before = pixels(&mut load(&format!("{as_before}\n{}", body(""))), 0.0);
    assert!(now == before, "an unclipped motion changed");
}

/// A 60 by 60 movie whose scene is `scene`, with a motion `/soft` that
/// only blurs, by `blur` units (one unit is one pixel here).
fn soft_movie(blur: f64, scene: &str) -> Movie {
    Movie::load(
        &format!(
            "<< /Size [60 60] /Duration 1 /FPS 10 /Background [0 0 0] >> animation /pkmotion use
             motions /soft {{ pop << /blur {blur} >> }} put /scene {{ {scene} }} def"
        ),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_blurred_motion_keeps_its_whole_fringe_at_any_blur() {
    // #418: a blur under a third of a pixel still spreads three pixels
    // (the kernel's radius is at least 1), and its outermost fringe pixel
    // was cut. A motion's blur is the same as the plain blur's, at every
    // size, small or large.
    let square = "1 1 1 setrgbcolor 20 20 20 20 rectfill";
    for blur in [
        0.06,
        0.1,
        0.2,
        0.3,
        1.0 / 3.0,
        0.34,
        0.5,
        1.0,
        2.0,
        4.0,
        8.0,
    ] {
        let moved = pixels(
            &mut soft_movie(blur, &format!("0.5 /soft {{ {square} }} motion")),
            0.0,
        );
        let plain = pixels(
            &mut soft_movie(blur, &format!("{blur} {{ {square} }} blurred")),
            0.0,
        );
        assert!(moved == plain, "blur {blur}: the motion's fringe differs");
    }
    // The small end by value, on all four sides of the square (pixels
    // 20..40 each way), from four pixels out to two in: nothing, then 1/27
    // of the edge's light three pixels out.
    let mut m = soft_movie(0.2, &format!("0.5 /soft {{ {square} }} motion"));
    let f = m.render_at(0.0).unwrap();
    let red = |x: u32, y: u32| f.premultiplied[((y * 60 + x) * 4) as usize];
    let ramp = [0, 9, 38, 94, 161, 217];
    let left: Vec<u8> = (16..22).map(|x| red(x, 30)).collect();
    let right: Vec<u8> = (38..44).rev().map(|x| red(x, 30)).collect();
    let top: Vec<u8> = (16..22).map(|y| red(30, y)).collect();
    let bottom: Vec<u8> = (38..44).rev().map(|y| red(30, y)).collect();
    for side in [left, right, top, bottom] {
        assert_eq!(side, ramp);
    }
}

#[test]
fn a_large_motion_blur_is_unchanged() {
    // #418 widened the source box only where the old rule was short; a
    // blur of 4 pixels renders as it did before (values from main at
    // 238be3e).
    let mut m = soft_movie(
        4.0,
        "0.5 /soft { 1 1 1 setrgbcolor 20 20 20 20 rectfill } motion",
    );
    let f = m.render_at(0.0).unwrap();
    let row: Vec<u8> = (12..22)
        .map(|x| f.premultiplied[((30 * 60 + x) * 4) as usize])
        .collect();
    assert_eq!(row, [12, 19, 29, 41, 57, 74, 94, 115, 135, 156]);
    let light: u64 = f.premultiplied.chunks(4).map(|p| u64::from(p[0])).sum();
    assert_eq!(light, 101_924);
}

#[test]
fn a_box_clip_settles_into_place_with_no_jump() {
    // The body is drawn under the box, so its edge is the clip's own while
    // it moves and at rest: the last moving moment and the first at rest
    // match at the edge.
    let mut m = load(
        "/scene { [20 10 100 60] { [/rise 1] { 1 0.6 0.2 setrgbcolor -5 -5 110 30 rectfill } entering } within } def",
    );
    let (a, b) = (pixels(&mut m, 0.999), pixels(&mut m, 1.0));
    let worst = a.iter().zip(&b).map(|(p, q)| p.abs_diff(*q)).max().unwrap();
    assert!(worst <= 2, "the edge jumps by {worst}");
}

#[test]
fn leaving_is_entering_run_backward() {
    let mut a = load(&format!(
        "{BLOCK} /scene {{ 0 2 {{ [/rise 1] {{ blk }} entering }} during }} def"
    ));
    let mut b = load(&format!(
        "{BLOCK} /scene {{ 0 2 {{ [/rise 1] {{ blk }} leaving }} during }} def"
    ));
    assert_eq!(pixels(&mut a, 0.3), pixels(&mut b, 1.7));
    assert_eq!(pixels(&mut a, 0.6), pixels(&mut b, 1.4));
    // onstage and staged: there in the middle, gone at both ends.
    for body in [
        "1 3 /pop /fade { blk } onstage",
        "1 3 { /pop /fade { blk } staged } during",
    ] {
        let mut m = load(&format!("{BLOCK} /scene {{ {body} }} def"));
        assert!(ink_at(&mut m, 0.5).is_none(), "{body}");
        assert_eq!(ink_at(&mut m, 2.0).map(|b| b.4), Some(80 * 40), "{body}");
        assert!(ink_at(&mut m, 3.2).is_none(), "{body}");
    }
}

#[test]
fn a_programs_own_motion_is_a_dictionary_from_u_and_bad_ones_are_explained() {
    let mut m = load(&format!(
        "{BLOCK} motions /sideways {{ 1 exch sub 30 mul /dx exch 2 array astore aload pop 2 dict begin def currentdict end }} put
         /scene {{ 0 [/sideways 2 /linear] {{ blk }} enters }} def"
    ));
    let (x0, _, _, _, _) = ink_at(&mut m, 1.0).unwrap();
    assert_eq!(x0, 75, "half-way: 15 units right of rest");
    let mut m = load(&format!(
        "{BLOCK} /scene {{ 0 /nosuch {{ blk }} enters }} def"
    ));
    let e = m.render_at(0.2).map(|_| ()).expect_err("unknown motion");
    assert!(
        e.to_string().contains("/fade") && e.to_string().contains("motions"),
        "{e}"
    );
    let mut m = load(&format!(
        "{BLOCK} motions /typo {{ pop << /scael 2 >> }} put /scene {{ 0 /typo {{ blk }} enters }} def"
    ));
    let e = m.render_at(0.2).map(|_| ()).expect_err("bad key");
    assert!(e.to_string().contains("/scael"), "{e}");
}

// --- motions given their box: a change of coordinates (#37) ------------------

const NAMES: [&str; 29] = [
    "fade",
    "rise",
    "fall",
    "slide-left",
    "slide-right",
    "pop",
    "grow",
    "zoom",
    "drop",
    "focus",
    "spin",
    "flip",
    "unfold",
    "unroll",
    "wipe-right",
    "wipe-left",
    "wipe-up",
    "wipe-down",
    "mask-up",
    "mask-down",
    "mask-right",
    "pulse",
    "shake",
    "wobble",
    "jump",
    "squash",
    "blink",
    "tada",
    "dim",
];

/// `/name` as the dictionary form, with the block's box when `boxed`.
fn spec(name: &str, boxed: bool) -> String {
    let b = if boxed { " /Box [60 40 80 40]" } else { "" };
    format!("<< /Motion /{name} /Seconds 1{b} >>")
}

#[test]
fn a_motion_given_its_box_is_absent_moves_and_rests_exactly_like_the_drawing() {
    let mut plain = load(&format!("{BLOCK} /scene {{ blk }} def"));
    let rest = pixels(&mut plain, 0.0);
    for (k, name) in NAMES.iter().enumerate() {
        let entrance = k < 21;
        let word = if entrance { "enters" } else { "emphasized" };
        let mut m = load(&format!(
            "{BLOCK} /scene {{ 1 {} {{ blk }} {word} count 0 ne {{ (left) print }} if }} def",
            spec(name, true)
        ));
        m.take_output();
        if entrance {
            assert!(ink_at(&mut m, 0.5).is_none(), "{name}: before its time");
            assert!(ink_at(&mut m, 1.0).is_none(), "{name}: visible at u = 0");
        } else {
            assert_eq!(pixels(&mut m, 0.5), rest, "{name}: moves before its time");
        }
        let mid = pixels(&mut m, 1.4);
        assert!(mid != rest, "{name}: already at rest part-way");
        assert!(mid.iter().any(|b| *b > 8), "{name}: nothing drawn part-way");
        assert_eq!(
            pixels(&mut m, 2.2),
            rest,
            "{name}: not the drawing once done"
        );
        assert_eq!(m.take_output(), "", "{name}: left something on the stack");
    }
}

#[test]
fn a_motion_given_its_box_lands_where_the_placed_layer_does() {
    // Unturned, at 1 and at 2 pixels a unit: the same pose, drawn as vector.
    for scale in [1.0, 2.0] {
        for name in NAMES {
            let opts = Options {
                scale: psanim::Scale::Factor(scale),
                ..Options::default()
            };
            let at = |boxed: bool| {
                let mut m = Movie::load(
                    &format!(
                        "{HEAD}{BLOCK} /scene {{ 1 {} {{ blk }} {} }} def",
                        spec(name, boxed),
                        if NAMES.iter().position(|n| *n == name).unwrap() < 21 {
                            "enters"
                        } else {
                            "emphasized"
                        }
                    ),
                    &opts,
                )
                .unwrap_or_else(|e| panic!("{e}"));
                ink_at(&mut m, 1.35).unwrap_or_else(|| panic!("{name}: nothing drawn"))
            };
            let (a, b) = (at(false), at(true));
            let near = |p: u32, q: u32| p.abs_diff(q) as f64 <= 2.0 * scale;
            assert!(
                near(a.0, b.0) && near(a.1, b.1) && near(a.2, b.2) && near(a.3, b.3),
                "{name} at {scale}x: layer {a:?}, vector {b:?}"
            );
        }
    }
    // Inside a viewport the box is in the viewport's coordinates.
    for name in ["rise", "pop", "spin", "mask-up", "wipe-right", "jump"] {
        let at = |boxed: bool| {
            let b = if boxed { " /Box [20 20 60 30]" } else { "" };
            let mut m = load(&format!(
                "/scene {{ [30 10 150 100] {{ 1 1 1 setrgbcolor
                   0.6 << /Motion /{name}{b} >> {{ 20 20 60 30 rectfill }} motion }} within }} def"
            ));
            ink_at(&mut m, 0.0).unwrap()
        };
        let (a, b) = (at(false), at(true));
        let near = |p: u32, q: u32| p.abs_diff(q) <= 2;
        assert!(
            near(a.0, b.0) && near(a.1, b.1) && near(a.2, b.2) && near(a.3, b.3),
            "{name} within: layer {a:?}, vector {b:?}"
        );
    }
    // Text shown at a current point set before the motion moves with it.
    for name in ["rise", "slide-left", "pop"] {
        let at = |boxed: bool| {
            let b = if boxed { " /Box [40 50 60 30]" } else { "" };
            let mut m = load(&format!(
                "/scene {{ /Helvetica-Bold findfont 40 scalefont setfont 1 1 1 setrgbcolor 40 50 moveto
                   0.5 << /Motion /{name}{b} >> {{ (Ab) show }} motion }} def"
            ));
            ink_at(&mut m, 0.0).unwrap()
        };
        let mut rest = load(
            "/scene { /Helvetica-Bold findfont 40 scalefont setfont 1 1 1 setrgbcolor 40 50 moveto (Ab) show } def",
        );
        let (r, a, b) = (ink_at(&mut rest, 0.0).unwrap(), at(false), at(true));
        assert!(b != r, "{name}: the text did not move");
        if name != "pop" {
            let near = |p: u32, q: u32| p.abs_diff(q) <= 2;
            assert!(
                near(a.0, b.0) && near(a.1, b.1) && near(a.2, b.2) && near(a.3, b.3),
                "{name}: layer {a:?}, vector {b:?}"
            );
        }
    }
}

#[test]
fn a_motion_given_its_box_moves_in_the_drawings_own_axes() {
    // Turned a quarter: the block's "up" is the canvas's left. Its box is
    // given in the turned coordinates.
    let body = |s: &str| {
        format!(
            "/scene {{ 100 60 translate 90 rotate 1 1 1 setrgbcolor
               0 {s} {{ -20 -30 40 20 rectfill }} motion }} def"
        )
    };
    let mut rest = load(&body("<< /Motion /rise >>").replace("0 <<", "1 <<"));
    let r = ink_at(&mut rest, 0.0).unwrap();
    let u = "0.5";
    let mut own =
        load(&body("<< /Motion /rise /Box [-20 -30 40 20] >>").replace("0 <<", &format!("{u} <<")));
    let o = ink_at(&mut own, 0.0).unwrap();
    let mut screen = load(&body("<< /Motion /rise >>").replace("0 <<", &format!("{u} <<")));
    let s = ink_at(&mut screen, 0.0).unwrap();
    // /rise comes up from below: in its own axes from its right on the
    // canvas, along x; in the canvas's from below, along y.
    assert!(
        o.0 > r.0 + 2 && o.1 == r.1 && o.3 == r.3,
        "own axes: rest {r:?}, moving {o:?}"
    );
    assert!(
        s.1 > r.1 + 2 && s.0 == r.0,
        "canvas axes: rest {r:?}, moving {s:?}"
    );
    // Under a scale the offset is in the drawing's units: twice as far.
    let d = |sc: &str| {
        let mut m = load(&format!(
            "/scene {{ 20 20 translate {sc} {sc} scale 1 1 1 setrgbcolor
               0.5 << /Motion /slide-right /Box [0 0 20 10] >> {{ 0 0 20 10 rectfill }} motion }} def"
        ));
        let mut at_rest = load(&format!(
            "/scene {{ 20 20 translate {sc} {sc} scale 1 1 1 setrgbcolor 0 0 20 10 rectfill }} def"
        ));
        ink_at(&mut at_rest, 0.0).unwrap().0 as i64 - ink_at(&mut m, 0.0).unwrap().0 as i64
    };
    let (one, two) = (d("1"), d("2"));
    assert!(one > 2 && (two - 2 * one).abs() <= 1, "1x {one}, 2x {two}");
}

#[test]
fn a_turned_drawing_moves_in_its_own_axes_with_any_box_a_textbox_or_a_box_per_glyph() {
    // stage.md, "In the drawing's own directions". An offset reads the
    // box's axes, not its place or size: a box that is not the drawing's
    // gives the same frame.
    for name in ["rise", "fall", "slide-left", "slide-right", "drop", "shake"] {
        let frame = |form: &str| {
            let mut m = load(&format!(
                "/scene {{ 100 50 translate 30 rotate 1 1 1 setrgbcolor
                   0.7 {form} {{ -20 -10 40 20 rectfill }} motion }} def"
            ));
            pixels(&mut m, 0.0)
        };
        let any = frame(&format!("<< /Motion /{name} /Box [0 0 1 1] >>"));
        let own = frame(&format!("<< /Motion /{name} /Box [-20 -10 40 20] >>"));
        assert!(any == own, "{name}: the box's place or size moved it");
        assert!(
            any != frame(&format!("/{name}")),
            "{name}: the canvas's axes"
        );
    }
    // Text rising into its own box, upright and turned a quarter: turned, it
    // is the upright frame turned. (x, y) from the origin, y up, becomes
    // (-y, x).
    let text = |turn: &str, form: &str| {
        let mut m = load(&format!(
            "/scene {{ 100 20 translate {turn} rotate 1 1 1 setrgbcolor
               /Helvetica-Bold findfont 30 scalefont setfont 0 0 moveto {form} }} def"
        ));
        let (x0, y0, x1, y1, _) = ink_at(&mut m, 0.2).unwrap();
        [
            x0 as i64 - 100,
            100 - y1 as i64,
            x1 as i64 - 100,
            100 - y0 as i64,
        ]
    };
    for (what, own, form) in [
        (
            "textbox",
            true,
            "0 << /Motion /mask-up /Seconds 1 /Box (HI) textbox >> { 0 0 moveto (HI) show } enters",
        ),
        (
            "kinetic",
            true,
            "(HI) /glyphs 0 << /Motion /mask-up /Seconds 1 /Vector true >> kinetic",
        ),
        (
            "kinetic, measured",
            false,
            "(HI) /glyphs 0 [/mask-up 1] kinetic",
        ),
    ] {
        let [x0, y0, x1, y1] = text("0", form);
        let (want, got) = ([-y1, x0, -y0, x1], text("90", form));
        let near = want.iter().zip(got).all(|(a, b)| (a - b).abs() <= 1);
        assert_eq!(near, own, "{what}: wanted {want:?}, got {got:?}");
    }
}

#[test]
fn a_clip_a_motions_body_leaves_is_as_documented() {
    // stage.md, "A clip the body sets". What a fill of the whole canvas
    // after the motion reaches, y up.
    let after = |u: &str, form: &str| {
        let mut m = load(&format!(
            "/scene {{ {u} {form} {{ 0 setgray 60 40 80 40 rectfill 80 50 20 20 rectclip }} motion
               1 setgray 0 0 200 120 rectfill }} def"
        ));
        let (x0, y0, x1, y1, _) = ink_at(&mut m, 0.0).unwrap();
        [x0, 120 - y1, x1, 120 - y0]
    };
    let (all, rest) = ([0, 0, 200, 120], [80, 50, 100, 70]);
    let boxed = |name: &str| spec(name, true);
    for name in ["drop", "pop", "mask-up", "wipe-right"] {
        for form in [format!("/{name}"), boxed(name)] {
            assert_eq!(after("0", &form), all, "{form}: absent, nothing is clipped");
            assert_eq!(after("1", &form), rest, "{form}: at rest");
        }
        assert_eq!(after("0.5", &format!("/{name}")), rest, "{name}: a layer");
    }
    // A change of coordinates leaves it where the drawing is; a wipe's or a
    // mask's clip ends it.
    for form in [boxed("drop"), "<< /Motion /drop /Vector true >>".into()] {
        let moved = after("0.9", &form);
        assert!(
            moved[0] == 80 && moved[2] == 100 && moved[1] > 50,
            "{form}: {moved:?}"
        );
    }
    for name in ["mask-up", "wipe-right"] {
        assert_eq!(
            after("0.5", &boxed(name)),
            all,
            "{name}: ended with its own"
        );
    }
}

#[test]
fn a_motion_given_its_box_leaves_the_graphics_state_as_it_would_at_rest() {
    // Colour, the body's own change of coordinates and the current point
    // after it are as at rest, moving or not, with a clip (mask-up) or not.
    let soft = "motions /soft { << exch /u exch >> begin << /wipe [0 0 u 1] /feather 6 /dy 1 u sub 9 mul >> end } put";
    for name in ["rise", "pop", "mask-up", "wipe-right", "fade", "soft"] {
        let probe = |u: &str| {
            eval_at(
                soft,
                &format!(
                    "/Helvetica findfont 10 scalefont setfont 20 30 moveto
                     {u} << /Motion /{name} /Box [20 28 20 12] >> {{ 1 0 0 setrgbcolor (Ab) show 5 0 translate }} motion
                     [ currentrgbcolor currentpoint matrix currentmatrix aload pop count ] ==
                     clippath pathbbox 4 array astore =="
                ),
                0.0,
            )
        };
        assert_eq!(probe("0.5"), probe("1"), "{name}");
    }
}

#[test]
fn a_motion_dictionary_without_a_box_is_the_array_form_and_bad_ones_are_explained() {
    let mut a = load(&format!(
        "{BLOCK} /scene {{ 0 [/pop 1] {{ blk }} enters }} def"
    ));
    let mut d = load(&format!(
        "{BLOCK} /scene {{ 0 << /Motion /pop /Seconds 1 >> {{ blk }} enters }} def"
    ));
    assert_eq!(pixels(&mut a, 0.4), pixels(&mut d, 0.4));
    // Every word that takes a spec takes the dictionary, and a program's
    // own motion with a feathered wipe draws a soft edge, not a hard one.
    let b = "<< /Motion /rise /Seconds 1 /Box [60 40 80 40] >>";
    for scene in [
        format!("0 2 {b} {b} {{ blk }} onstage"),
        format!("0 2 {{ {b} {b} {{ blk }} staged }} during"),
        format!("1 {b} {{ blk }} {{ blk }} swapped"),
        format!(
            "/Helvetica findfont 20 scalefont setfont 60 40 moveto (Ab) /glyphs 0.1 {b} kinetic"
        ),
    ] {
        let mut m = load(&format!(
            "{BLOCK} /scene {{ 1 1 1 setrgbcolor {scene} }} def"
        ));
        assert!(ink_at(&mut m, 0.5).is_some(), "{scene}");
    }
    let mut m = load(&format!(
        "{BLOCK} motions /soft {{ << exch /u exch >> begin << /wipe [0 0 u 1] /feather 20 >> end }} put
         /scene {{ 0.5 << /Motion /soft /Box [60 40 80 40] >> {{ blk }} motion }} def"
    ));
    let f = m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
    let row: Vec<u8> = (60..140)
        .map(|x| f.premultiplied[((60 * f.width + x) * 4) as usize])
        .collect();
    assert!(
        row.iter().any(|v| *v > 20 && *v < 235),
        "no soft edge: {row:?}"
    );
    assert!(row[0] >= 252, "the still edge is not whole: {row:?}");
    // Shrunk to a fifth, the still edges stay whole: the padding is in the
    // posed coordinates, the feather in canvas units.
    let mut m = load(&format!(
        "{BLOCK} motions /soft2 {{ pop << /scale 0.2 /wipe [0 0 0.999 1] /feather 20 >> }} put
         /scene {{ 0.5 << /Motion /soft2 /Box [60 40 80 40] >> {{ blk }} motion }} def"
    ));
    let f = m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
    let px = |x: u32, y: u32| f.premultiplied[((y * f.width + x) * 4) as usize];
    // The shrunk block spans 92..108 by 56..64 (y down): its middle row's
    // left end and its middle column's ends are whole.
    assert!(
        px(93, 60) >= 250 && px(100, 57) >= 250 && px(100, 63) >= 250,
        "{} {} {}",
        px(93, 60),
        px(100, 57),
        px(100, 63)
    );
    assert_eq!(row[79], 0, "{row:?}");
    for (bad, says) in [
        ("<< /Motion /pop /Bx [0 0 1 1] >>", "/Bx"),
        ("<< /Seconds 1 >>", "/Motion"),
        ("<< /Motion /pop /Box [0 0 0 1] >>", "/Box"),
        ("<< /Motion /pop /Box [0 0 1] >>", "/Box"),
        ("<< /Motion (pop) >>", "/Motion"),
        ("<< /Motion /pop /Vector 1 >>", "/Vector"),
    ] {
        let mut m = load(&format!(
            "{BLOCK} /scene {{ 0 {bad} {{ blk }} enters }} def"
        ));
        let e = m.render_at(0.2).map(|_| ()).expect_err(bad);
        assert!(e.to_string().contains(says), "{bad}: {e}");
    }
}

#[test]
fn swapped_and_echoed_and_rank() {
    let mut m = load(
        "/scene { 2 [/fade 0.5] { 1 0 0 setrgbcolor 0 0 100 120 rectfill } { 0 1 0 setrgbcolor 100 0 100 120 rectfill } swapped } def",
    );
    let (_, _, x1, _, _) = ink_at(&mut m, 1.0).unwrap();
    assert_eq!(x1, 100, "A alone before t");
    let (x0, _, _, _, _) = ink_at(&mut m, 3.0).unwrap();
    assert_eq!(x0, 100, "B alone after t");
    // echoed: the moving dot leaves fainter copies behind it.
    let mut m =
        load("/scene { 3 0.2 { 1 1 1 setrgbcolor now 40 mul 20 add 60 5 disc } echoed } def");
    let (x0, _, x1, _, _) = ink_at(&mut m, 2.0).unwrap();
    assert!(x1 - x0 > 30, "a trail, not one dot: {x0}..{x1}");
    assert_eq!(
        nums(&eval_at("", "[ 0 1 4 { 5 /center rank } for ] ==", 0.0)),
        [2.0, 1.0, 0.0, 1.0, 2.0]
    );
    assert_eq!(
        nums(&eval_at("", "[ 0 1 3 { 4 /reverse rank } for ] ==", 0.0)),
        [3.0, 2.0, 1.0, 0.0]
    );
}

/// The built-ins whose every pose is an offset only (`motion.rs` pins the
/// list): a `/Vector` motion moves them without a layer.
const OFFSET_ONLY: [&str; 10] = [
    "fade",
    "rise",
    "fall",
    "slide-left",
    "slide-right",
    "drop",
    "focus",
    "shake",
    "blink",
    "dim",
];

#[test]
fn a_vector_motion_without_a_box_moves_offsets_where_the_layer_does_and_places_the_rest() {
    let mut plain = load(&format!("{BLOCK} /scene {{ blk }} def"));
    let rest = pixels(&mut plain, 0.0);
    for (k, name) in NAMES.iter().enumerate() {
        let word = if k < 21 { "enters" } else { "emphasized" };
        let at = |vector: bool, t: f64| {
            let v = if vector { " /Vector true" } else { "" };
            let mut m = load(&format!(
                "{BLOCK} /scene {{ 1 << /Motion /{name} /Seconds 1{v} >> {{ blk }} {word} count 0 ne {{ (left) print }} if }} def"
            ));
            m.take_output();
            let got = {
                let f = m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
                (f.premultiplied.to_vec(), ink(&f))
            };
            assert_eq!(m.take_output(), "", "{name}: left something on the stack");
            got
        };
        // At rest, the drawing; absent, nothing.
        assert_eq!(at(true, 2.2).0, rest, "{name}: not the drawing once done");
        if k < 21 {
            assert!(at(true, 1.0).1.is_none(), "{name}: visible at u = 0");
        }
        for t in [1.2, 1.35, 1.6] {
            let (l, v) = (at(false, t), at(true, t));
            if OFFSET_ONLY.contains(name) {
                let (a, b) = (l.1, v.1);
                let near = |p: u32, q: u32| p.abs_diff(q) <= 1;
                match (a, b) {
                    (Some(a), Some(b)) => assert!(
                        near(a.0, b.0) && near(a.1, b.1) && near(a.2, b.2) && near(a.3, b.3),
                        "{name} at {t}: layer {a:?}, vector {b:?}"
                    ),
                    (a, b) => assert_eq!(a.is_some(), b.is_some(), "{name} at {t}"),
                }
            } else {
                // Any pose that needs the drawing's box is placed as a
                // layer, as without /Vector.
                assert_eq!(l.0, v.0, "{name} at {t}");
            }
        }
    }
    // A program's own motion that is only an offset, under a scale: the
    // offset is in canvas units along the canvas's axes, as a layer's.
    let at = |v: &str| {
        let mut m = load(&format!(
            "motions /nudge {{ 1 exch sub 30 mul /dx exch << 3 1 roll >> }} put
             /scene {{ 20 20 translate 2 2 scale 90 rotate 1 1 1 setrgbcolor
               0.5 << /Motion /nudge{v} >> {{ 0 -30 20 10 rectfill }} motion }} def"
        ));
        ink_at(&mut m, 0.0).unwrap()
    };
    assert_eq!(at(""), at(" /Vector true"));
}

#[test]
fn a_vector_motion_without_a_box_stays_sharp_and_carries_the_current_point() {
    // Text at a current point set before the motion moves with it, and is
    // drawn as type: every glyph edge pixel of the moved text is a pixel
    // of the same text drawn at the moved place.
    let src = |motion: &str| {
        format!(
            "/scene {{ /Helvetica-Bold findfont 40 scalefont setfont 1 1 1 setrgbcolor 40 50 moveto
               {motion} }} def"
        )
    };
    let mut v = load(&src(
        "motions /up { 1 exch sub -10 mul /dy exch << 3 1 roll >> } put
         0.5 << /Motion /up /Vector true >> { (Ab) show } motion",
    ));
    let mut moved = load(&src("0 -5 rmoveto (Ab) show"));
    assert_eq!(pixels(&mut v, 0.0), pixels(&mut moved, 0.0));
}

#[test]
fn kinetic_with_vector_gives_each_glyph_its_box() {
    let src = |spec: &str| {
        format!(
            "/scene {{ /Helvetica-Bold findfont 30 scalefont setfont 1 1 1 setrgbcolor 20 50 moveto
               (Kin) /glyphs 0.1 {spec} kinetic count 0 ne {{ (left) print }} if }} def"
        )
    };
    let mut plain = load(
        "/scene { /Helvetica-Bold findfont 30 scalefont setfont 1 1 1 setrgbcolor 20 50 moveto (Kin) show } def",
    );
    let rest = pixels(&mut plain, 0.0);
    for name in ["pop", "spin", "rise", "wipe-right", "mask-up"] {
        let mut l = load(&src(&format!("<< /Motion /{name} >>")));
        let mut v = load(&src(&format!("<< /Motion /{name} /Vector true >>")));
        v.take_output();
        assert!(ink_at(&mut v, 0.0).is_none(), "{name}: drawn before");
        assert_eq!(pixels(&mut v, 3.0), rest, "{name}: not the text once done");
        // Part-way, each glyph about its own box: where the layers put it.
        let (a, b) = (ink_at(&mut l, 0.25).unwrap(), ink_at(&mut v, 0.25).unwrap());
        let near = |p: u32, q: u32| p.abs_diff(q) <= 2;
        assert!(
            near(a.0, b.0) && near(a.1, b.1) && near(a.2, b.2) && near(a.3, b.3),
            "{name}: layers {a:?}, boxes {b:?}"
        );
        assert_eq!(v.take_output(), "", "{name}: left something on the stack");
    }
}

#[test]
fn an_error_a_stopped_catches_in_a_moving_body_leaves_nothing_open() {
    let probe = "[ currentrgbcolor currentpoint matrix currentmatrix aload pop count ] ==
                 clippath pathbbox 4 array astore == newpath";
    let soft = "motions /soft { << exch /u exch >> begin << /wipe [0 0 u 1] /feather 6 /dy 1 u sub 9 mul >> end } put
                motions /dn { pop << /dy 10 >> } put";
    // Inside an outer gsave, clip and layer of the caller's, which an
    // unwinding that went too far would end.
    let outer = |inner: &str| {
        format!(
            "gsave 3 4 translate 10 10 150 90 rectclip 0.9 {{ 20 30 moveto {inner} {probe} }} faded grestore"
        )
    };
    let start = eval_at(soft, &outer(""), 0.0);
    for spec in [
        "/dn",
        "/pop",
        "/fade",
        "<< /Motion /mask-up /Box [20 20 40 20] >>",
        "<< /Motion /pop /Box [20 20 40 20] >>",
        "<< /Motion /fade /Box [20 20 40 20] >>",
        "<< /Motion /soft /Box [20 20 40 20] >>",
        "<< /Motion /rise /Vector true >>",
        "<< /Motion /pop /Vector true >>",
    ] {
        for body in [
            "nonexistent",
            "1 0 0 setrgbcolor 5 0 translate 1 0 div",
            "gsave 9 9 translate 0 0 1 1 rectclip 1 0 div",
            "0.5 /rise { 0.5 /pop { 1 0 div } motion } motion",
            "0.5 { 0.5 { 1 0 div } blurred } faded",
            "0 0 10 10 rectpath 4 { 1 0 div } softclip",
            "<< >> begingroup 1 0 div",
            "stop",
        ] {
            let run = |u: &str| {
                eval_at(
                    soft,
                    &outer(&format!(
                        "mark {{ {u} {spec} {{ {body} }} motion }} stopped pop cleartomark"
                    )),
                    0.0,
                )
            };
            // The body's own changes stay, as at rest (only one body makes
            // any); a gsave or group it left open is closed, and so are the
            // layers of `faded`, `blurred` and `softclip` inside it, moving
            // and at rest (#692).
            let expected = if body.starts_with("1 0 0") {
                eval_at(
                    soft,
                    &outer(&format!(
                        "1 {spec} {{ {} }} motion",
                        body.replace(" 1 0 div", "")
                    )),
                    0.0,
                )
            } else {
                start.clone()
            };
            assert_eq!(run("0.5"), expected, "{spec} {{ {body} }}");
            assert_eq!(run("1"), expected, "at rest: {spec} {{ {body} }}");
        }
    }
    // An `exit` in the body leaves the loop around, at rest and moving.
    for u in ["1", "0.5"] {
        assert_eq!(
            eval_at(
                "",
                &format!(
                    "{{ 3 {{ {u} /rise {{ exit }} motion }} repeat (DONE) print }} stopped =="
                ),
                0.0
            ),
            "DONEfalse"
        );
    }
    // On the scope's clock too, and through the words that shift it (#692).
    let now = eval_at("", "now ==", 0.3);
    for scene in [
        "/rise { 1 0 div } entering",
        "/rise { 1 0 div } leaving",
        "0.1 /rise { 1 0 div } enters",
        "3 /rise { 1 0 div } leaves",
        "0.1 3 /rise /fade { 1 0 div } onstage",
    ] {
        let got = eval_at(
            "",
            &format!("mark {{ {scene} }} stopped pop cleartomark now =="),
            0.3,
        );
        assert_eq!(got, now, "{scene}");
    }
    // What is drawn after it lands on the page, and the frame is whole.
    let mut m = load(&format!(
        "{BLOCK} /scene {{ mark {{ 0.5 /pop {{ 1 1 1 setrgbcolor 0 0 50 50 rectfill 1 0 div }} motion }} stopped pop cleartomark blk }} def"
    ));
    let mut plain = load(&format!("{BLOCK} /scene {{ blk }} def"));
    assert_eq!(pixels(&mut m, 0.0), pixels(&mut plain, 0.0));
    // A group the body left open ends on the layer thrown away, not on
    // the page.
    let mut m = load(&format!(
        "{BLOCK} /scene {{ mark {{ 0.5 /pop {{ << >> begingroup 1 1 1 setrgbcolor 0 0 50 50 rectfill 1 0 div }} motion }} stopped pop cleartomark blk }} def"
    ));
    assert_eq!(pixels(&mut m, 0.0), pixels(&mut plain, 0.0));
    // Text the body drew on the page before an effect inside it failed is
    // still the frame's.
    let mut m = load(
        "/scene { /Helvetica findfont 20 scalefont setfont 1 1 1 setrgbcolor 20 20 moveto
           mark { 0.8 << /Motion /rise /Vector true >> { (Shown) show 0.5 { (Gone) show 1 0 div } faded } motion } stopped pop cleartomark } def",
    );
    m.set_text_check(true);
    m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
    let text: Vec<String> = m.frame_text().into_iter().map(|t| t.text).collect();
    assert_eq!(text, ["Shown"]);
    // Text drawn on the layer thrown away is not the frame's.
    let mut m = load(
        "/scene { /Helvetica findfont 20 scalefont setfont 1 1 1 setrgbcolor 20 20 moveto
           mark { 0.5 /rise { (Gone) show 1 0 div } motion } stopped pop cleartomark
           20 60 moveto (Kept) show } def",
    );
    m.set_text_check(true);
    m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
    let text: Vec<String> = m.frame_text().into_iter().map(|t| t.text).collect();
    assert_eq!(text, ["Kept"]);
}

/// The time, layer and scope words, each with `BODY` for its body, and
/// set to run it at t = 0.5 (#692).
const GUARDED_WORDS: [&str; 30] = [
    "0 4 { BODY } during",
    "0 { BODY } after",
    "9 { BODY } before",
    "0.2 { BODY } delayed",
    "1 0.1 { BODY } staggered",
    "2 { BODY } timescaled",
    "1 { BODY } looped",
    "1 { BODY } pingpong",
    "0.1 { BODY } attime",
    "0.1 1 { BODY } timewindow",
    "{ BODY } reversed",
    "{ BODY } globally",
    "[ 9 { BODY } ] sequence",
    "[ [9 { BODY }] ] reel",
    "0.5 { BODY } faded",
    "0.5 /multiply { BODY } blended",
    "3 { BODY } blurred",
    "3 1 { BODY } glowing",
    "0 0 moveto 50 0 lineto 50 50 lineto closepath 4 { BODY } softclip",
    "/k { BODY } cachedlayer",
    "[10 10 80 60] { BODY } within",
    "[10 10 80 60] 100 100 { BODY } fitted",
    "1 /rise { BODY } motion",
    "1 << /Motion /pop /Box [20 20 40 20] >> { BODY } motion",
    "1 << /Motion /rise /Vector true >> { BODY } motion",
    "0 /rise { BODY } enters",
    "9 /rise { BODY } leaves",
    "0 9 /rise /fade { BODY } onstage",
    "/rise { BODY } entering",
    "1 0.1 { 0 /rise { BODY } enters } staggered",
];

#[test]
fn an_error_a_stopped_catches_in_a_time_or_layer_word_leaves_nothing_open() {
    // The clock, the view, the colour, alpha, matrix and clip, and the
    // depth of every stack a body can leave open: layers, soft clips,
    // pending effects, poses, text, gsaves, groups, fades, time scopes,
    // views and cachedlayer drawings.
    let probe =
        "[ now width height currentrgbcolor currentalpha matrix currentmatrix aload pop count ] ==
                 .motiondepth == clippath pathbbox 4 array astore == newpath";
    // Inside an outer gsave, clip and layer of the caller's, which an
    // unwinding that went too far would end.
    let outer = |inner: &str| {
        format!(
            "gsave 3 4 translate 10 10 150 90 rectclip 0.9 {{ {inner} {probe} }} faded grestore"
        )
    };
    let start = eval_at("", &outer(""), 0.5);
    for word in GUARDED_WORDS {
        for (body, error) in [
            ("nonexistent", "/undefined"),
            (
                "gsave 9 9 translate 0 0 1 1 rectclip 1 0 div",
                "/undefinedresult",
            ),
            ("0.5 { 0.5 { 1 0 div } blurred } faded", "/undefinedresult"),
            ("0 9 { 0 { 1 0 div } after } during", "/undefinedresult"),
            ("/k2 { 1 0 div } cachedlayer", "/undefinedresult"),
            ("[0 0 5 5] { 1 0 div } within", "/undefinedresult"),
            ("<< >> begingroup 1 0 div", "/undefinedresult"),
            (
                "1 0 0 setrgbcolor 5 0 translate 1 0 div",
                "/undefinedresult",
            ),
            ("stop", ""),
        ] {
            let w = word.replace("BODY", body);
            let got = eval_at(
                "",
                &outer(&format!(
                    "mark {{ {w} }} stopped == cleartomark $error /errorname known {{ $error /errorname get }} {{ null }} ifelse =="
                )),
                0.5,
            );
            let (caught, rest) = got.split_once('\n').unwrap_or((&got, ""));
            assert_eq!(caught, "true", "{w}");
            let (name, state) = rest.split_once('\n').unwrap_or((rest, ""));
            if !error.is_empty() {
                assert_eq!(name, error, "{w}: the `stopped` saw another error");
            }
            // The body's own changes stay, as when it runs to its end;
            // anything it or the word left open is closed.
            let expected = if body.starts_with("1 0 0") {
                let clean = word.replace("BODY", "1 0 0 setrgbcolor 5 0 translate");
                eval_at("", &outer(&clean), 0.5)
            } else {
                start.clone()
            };
            assert_eq!(state, expected, "{w}");
        }
        // An `exit` in the body still leaves the loop around the word when
        // a `stopped` is running, and what the word opened is closed.
        let w = word.replace("BODY", "exit");
        assert_eq!(
            eval_at(
                "",
                &format!("{{ 3 {{ {w} }} repeat (DONE) print }} stopped =="),
                0.5
            ),
            "DONEfalse",
            "{w}"
        );
        let got = eval_at(
            "",
            &outer(&format!(
                "mark {{ 3 {{ {w} }} repeat }} stopped pop cleartomark"
            )),
            0.5,
        );
        assert_eq!(got, start, "{w}: after an exit");
    }
    // `faded` on its group path (inside a transparency group): the
    // caller's alpha and blend mode, which it sets around `begingroup`,
    // are put back.
    let group = |inner: &str| {
        eval_at(
            "",
            &format!(
                "<< >> begingroup 0.7 setalpha /Multiply setblendmode {inner}
                 [ currentalpha currentblendmode ] == .motiondepth == endgroup"
            ),
            0.5,
        )
    };
    let before = group("");
    for scene in [
        "mark { 0.5 { 1 0 div } faded } stopped pop cleartomark",
        "mark { 0.5 /screen { 1 0 div } blended } stopped pop cleartomark",
        "mark { 0.5 { << >> begingroup gsave 1 0 div } faded } stopped pop cleartomark",
    ] {
        assert_eq!(group(scene), before, "{scene}");
    }
    // What is drawn after a failed layer word lands on the page, and the
    // frame is whole; text drawn on its layer is not the frame's.
    let mut plain = load(&format!("{BLOCK} /scene {{ blk }} def"));
    for word in [
        "0.5 { BODY } faded",
        "3 { BODY } blurred",
        "/k { BODY } cachedlayer",
    ] {
        let w = word.replace("BODY", "1 1 1 setrgbcolor 0 0 50 50 rectfill 1 0 div");
        let mut m = load(&format!(
            "{BLOCK} /scene {{ mark {{ {w} }} stopped pop cleartomark blk }} def"
        ));
        assert_eq!(pixels(&mut m, 0.0), pixels(&mut plain, 0.0), "{w}");
        let w = word.replace("BODY", "(Gone) show 1 0 div");
        let mut m = load(&format!(
            "/scene {{ /Helvetica findfont 20 scalefont setfont 1 1 1 setrgbcolor 20 20 moveto
               mark {{ {w} }} stopped pop cleartomark 20 60 moveto (Kept) show }} def"
        ));
        m.set_text_check(true);
        m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
        let text: Vec<String> = m.frame_text().into_iter().map(|t| t.text).collect();
        assert_eq!(text, ["Kept"], "{w}");
    }
    // A body that is not a procedure runs as `exec` runs it, under a
    // guard too.
    for scene in [
        "/b { 1 1 1 setrgbcolor 0 0 9 9 rectfill } def 7 0.5 /b cvx faded ==",
        "/b { 1 1 1 setrgbcolor 0 0 9 9 rectfill } def 7 { 0.5 /b cvx faded } stopped == ==",
        "7 { 3 /newpath load blurred } stopped == ==",
    ] {
        let got = eval_at("", scene, 0.5);
        assert!(
            got.ends_with('7') && !got.contains("true"),
            "{scene}: {got}"
        );
    }
    // A cachedlayer body that breaks its contract (it leaves an operand)
    // under a `stopped`: nothing of it is left open either.
    let got = eval_at(
        "",
        &outer("mark { /k3 { 1 } cachedlayer } stopped == cleartomark"),
        0.5,
    );
    assert_eq!(got, format!("true\n{start}"));
    // A cachedlayer that failed keeps nothing: the same key draws again,
    // and rand goes on as if the body had not run.
    let seq = eval_at(
        "",
        "5 srand mark { /k { rand pop 1 0 div } cachedlayer } stopped pop cleartomark rand ==
         /k { 1 1 1 setrgbcolor 0 0 9 9 rectfill } cachedlayer (drawn) print",
        0.0,
    );
    let plain = eval_at("", "5 srand rand ==", 0.0);
    assert_eq!(seq, format!("{plain}\ndrawn"));
}

/// The library words that run a caller's procedure and are not time,
/// layer or motion words (those are `GUARDED_WORDS`): each with its setup,
/// `BODY` for the caller's procedure, and whether the word runs it inside
/// a gsave or clip of its own; run at t = 0.5 (#700). A procedure carried
/// in a dictionary (a skin slot, a paint stroke, a credits record) counts
/// too, though the API's stack effects do not show it.
const PROC_WORDS: [(&str, &str, bool); 26] = [
    ("", "{ BODY } inplot", true),
    ("", "0 0 moveto 90 50 lineto 1 4 { BODY } revealalong", true),
    (
        "",
        "0 0 moveto 90 50 lineto 0 1 4 { BODY } revealband",
        true,
    ),
    ("", "3 { pop BODY } around", true),
    ("", "0 0.8 0.2 { BODY } squashed", true),
    (
        "",
        "[ [/proc { BODY } 20] ] << /Box [0 0 200 120] /Speed 1 >> 60 creditsat",
        true,
    ),
    (
        "/plan [ << /At 0 /For 2 /Path { 10 20 moveto 150 50 lineto } /Paint { pop BODY } >> ] paintplan def",
        "plan paintlive",
        true,
    ),
    (
        "/plan [ << /At 0 /For 2 /Path { 10 20 moveto 150 50 lineto } /Reveal 9 /Paint { pop BODY } >> ] paintplan def",
        "plan paintlive",
        true,
    ),
    (
        "/plan [ << /Kind /sweep /At 0 /For 2 /Across [6 154] /Paint { pop BODY } >> ] paintplan def",
        "plan paintlive",
        true,
    ),
    (
        "/plan [ << /At 0 /For 0.2 /Path { 10 20 moveto 150 50 lineto BODY } /Paint { pop } >> ] paintplan def",
        "plan paintall",
        true,
    ),
    (
        "/plan [ << /At 0 /For 2 /Path { 10 20 moveto 150 50 lineto BODY } /Paint { pop } >> ] paintplan def",
        "plan painttip",
        true,
    ),
    (
        "/plan [ << /At 0 /For 2 /Path { 10 20 moveto 150 50 lineto } /Paint { pop } /Ease { BODY } >> ] paintplan def",
        "plan paintlive",
        true,
    ),
    (
        "/plan [ << /At 0 /For 2 /Path { 10 20 moveto 150 50 lineto } /Paint { pop } /Ease { BODY } >> ] paintplan def",
        "plan painttip",
        true,
    ),
    (
        "/plan [ << /At 0 /For 2 /Path { 10 20 moveto 150 50 lineto } /Paint { pop } /Ease { BODY } >> ] paintplan def",
        "plan paintpen",
        true,
    ),
    // A soak is laid pass by pass, never shown live.
    (
        "/plan [ << /Kind /soak /At 0 /For 0.2 /Passes 4 /Paint { pop BODY } >> ] paintplan def",
        "plan paintall",
        true,
    ),
    // Laid on the step that reaches its end: 0.5 is the frame's time.
    (
        "/plan [ << /At 0 /For 0.5 /Path { 10 20 moveto 150 50 lineto } /Paint { pop BODY } >> ] paintplan def",
        "plan paintkept",
        true,
    ),
    (
        "/plan [ << /Cache /c /At 0 /For 2 /Path { 10 20 moveto 150 50 lineto } /Reveal 9 /Paint { pop BODY } >> ] paintplan def",
        "plan paintlive",
        true,
    ),
    (
        "/plan [ << /Cache /c /Kind /sweep /At 0 /For 2 /Across [6 154] /Paint { pop BODY } >> ] paintplan def",
        "plan paintlive",
        true,
    ),
    (
        "",
        "0 10 [10 10 20 20] 8 { pop pop pop BODY } pachinkoreel",
        true,
    ),
    (
        "/m << /Skin << /lamps { pop BODY } >> >> pachinkonew def",
        "m pachinkoscene",
        true,
    ),
    (
        "/m << /Skin << /overlay { pop BODY } >> >> pachinkonew def",
        "m pachinkoscene",
        true,
    ),
    (
        "/m << /Skin << /ball { pop pop BODY } >> >> pachinkonew def",
        "m pachinkoscene",
        true,
    ),
    (
        "/m << /Pins [[150 200 2]] /Skin << /nail { pop pop pop BODY } >> >> pachinkonew def",
        "m pachinkoscene",
        true,
    ),
    (
        "",
        "/Helvetica findfont 9 scalefont setfont 0 0 moveto (a b) { pop pop BODY } eachword",
        false,
    ),
    (
        "/w << >> worldnew def w 50 50 0 0 worldadd pop",
        "w { pop pop BODY } worldballs",
        false,
    ),
    (
        "/w << /Pins [[50 40 4]] >> worldnew def w 51 60 0 0 worldadd pop w 0.5 worldstep",
        "w { pop pop pop BODY } worldevents",
        false,
    ),
];

/// An error a `stopped` catches in a caller's procedure that a library word
/// runs leaves none of the word's gsaves or clips in force (#700): the
/// clip, the matrix, the colour and the depth of every stack a body can
/// leave open are the caller's afterwards. Every pk library word whose
/// stack effect takes a procedure is in this table or in `GUARDED_WORDS`.
#[test]
fn an_error_a_stopped_catches_in_a_library_words_procedure_leaves_no_gsave_or_clip() {
    let probe =
        "[ now currentrgbcolor currentalpha matrix currentmatrix aload pop count countdictstack ] ==
                 .motiondepth == clippath pathbbox 4 array astore == newpath";
    let outer =
        |inner: &str| format!("gsave 3 4 translate 10 10 150 90 rectclip {inner} {probe} grestore");
    for (setup, word, own) in PROC_WORDS {
        let start = eval_at(setup, &outer(""), 0.5);
        // A word with no gsave or clip of its own leaves what the
        // procedure opened before it failed, as the procedure alone
        // would: those bodies are for the words that open their own.
        let bodies: &[&str] = if own {
            &[
                "nonexistent",
                "gsave 9 9 translate 0 0 1 1 rectclip 1 0 div",
                "<< >> begingroup 2 2 scale 1 0 div",
                "stop",
            ]
        } else {
            &["nonexistent", "stop"]
        };
        for body in bodies {
            // The procedure says that it ran: an error elsewhere in the
            // word would be caught just the same.
            let body = format!("(ran ) print {body}");
            let (setup, w) = (setup.replace("BODY", &body), word.replace("BODY", &body));
            let got = eval_at(
                &setup,
                &outer(&format!("mark {{ {w} }} stopped == cleartomark")),
                0.5,
            );
            let (caught, state) = got.split_once('\n').unwrap_or((&got, ""));
            assert_eq!(
                caught, "ran true",
                "{setup} {w}: the procedure ran and failed"
            );
            assert_eq!(state, start, "{w}");
        }
    }
    // The issue's case: the reel's clip is gone after a caught error.
    let got = eval_at(
        "",
        "mark { 0 10 [10 10 20 20] 8 { 1 0 div } pachinkoreel } stopped pop cleartomark
         clippath pathbbox 4 array astore ==",
        0.5,
    );
    assert_eq!(got, eval_at("", "clippath pathbbox 4 array astore ==", 0.5));
    // Every library word that takes a procedure is covered.
    for e in psanim::api::API {
        if psanim::api::library_of(e.category).is_some() && e.stack.contains("proc") {
            let covered = PROC_WORDS
                .iter()
                .any(|(_, w, _)| w.split_whitespace().any(|t| t == e.name))
                || GUARDED_WORDS
                    .iter()
                    .any(|w| w.split_whitespace().any(|t| t == e.name))
                // Built only of guarded words (`enters`, `leaves`,
                // `faded`, `delayed`, `motion`), which are tested above.
                || ["swapped", "echoed", "emphasized", "leaving", "staged"].contains(&e.name);
            assert!(
                covered,
                "{} takes a procedure: add it to PROC_WORDS",
                e.name
            );
        }
    }
}

/// A paint plan inside another plan's procedure that ends early, by an
/// error a `stopped` caught or an `exit`, leaves the outer stroke's check of
/// the stack its own (#708): a right procedure passes, and a wrong one is
/// reported by its own place and count.
#[test]
fn a_nested_paint_plan_that_ends_early_leaves_the_outer_check_alone() {
    let path = "/Path { 0 0 moveto 9 9 lineto }";
    let failed = "/Path { 0 0 moveto 9 9 lineto 1 0 div }";
    // Each inner plan ends early at t = 0.5 in every word that paints it,
    // but the first two, which end as they should.
    let inners = [
        (format!("{path} /Paint {{ pop newpath }}"), false),
        (format!("{path} /Reveal 3 /Paint {{ pop newpath }}"), false),
        (format!("{path} /Paint {{ pop 1 0 div }}"), true),
        (format!("{failed} /Paint {{ pop }}"), true),
        (format!("{path} /Reveal 3 /Paint {{ pop 1 0 div }}"), true),
        (
            format!("/Cache /c {path} /Reveal 3 /Paint {{ pop 1 0 div }}"),
            true,
        ),
        (
            "/Kind /sweep /Across [0 90] /Paint { pop 1 0 div }".into(),
            true,
        ),
        ("/Kind /soak /Passes 2 /Paint { pop 1 0 div }".into(), true),
        (format!("{path} /Paint {{ pop exit }}"), false),
        (format!("{path} /Paint {{ pop 1 2 3 stop }}"), true),
    ];
    let mut runs = Vec::new();
    for (inner, fails) in &inners {
        for word in ["paintlive", "paintall"] {
            if word == "paintlive" && inner.contains("/soak") {
                continue; // laid pass by pass, never shown live
            }
            let body = format!("inner {word}");
            runs.push(if *fails {
                (
                    inner.clone(),
                    format!("mark {{ {body} }} stopped not {{ (no error) print }} if cleartomark"),
                )
            } else {
                (
                    inner.clone(),
                    format!("mark 1 {{ {body} }} repeat cleartomark"),
                )
            });
        }
    }
    for word in ["painttip", "paintpen"] {
        runs.push((
            format!("{failed} /Paint {{ pop }}"),
            format!("mark {{ inner {word} }} stopped not {{ (no error) print }} if cleartomark"),
        ));
    }
    for (inner, body) in &runs {
        // paintall takes what is over by 0.5, the others what is under way.
        let span = if body.contains("paintall") { 0.2 } else { 1.0 };
        let setup = |outer: &str| {
            format!(
                "/inner [ << /At 0 /For {span} {inner} >> ] paintplan def
                 /outer [ << /At 0 /For 0.1 {path} /Paint {{ pop }} >> << /At 0 /For 1 {outer} >> ] paintplan def"
            )
        };
        for outer in [
            format!("{path} /Paint {{ pop {body} newpath }}"),
            format!("/Path {{ {body} newpath 0 0 moveto 9 9 lineto }} /Paint {{ pop newpath }}"),
        ] {
            let got = eval_at(&setup(&outer), "7 outer paintlive (ok) print ==", 0.5);
            assert_eq!(got, "ok7", "{inner}: {outer}");
        }
        for (outer, field) in [
            (
                format!("{path} /Paint {{ pop {body} newpath 7 8 }}"),
                "Paint",
            ),
            (
                format!("/Path {{ {body} newpath 0 0 moveto 9 9 lineto 7 8 }} /Paint {{ pop }}"),
                "Path",
            ),
        ] {
            let mut m = load(&format!(
                "{} /scene {{ outer paintlive }} def",
                setup(&outer)
            ));
            let e = m.render_at(0.5).map(|_| ()).expect_err(&outer).to_string();
            let want = format!("stroke 1: /{field} left 2 more operands");
            assert!(e.contains(&want), "{inner}: {outer}: {e}");
            assert!(!e.contains(".paintpa") && !e.contains(".paintcheck"), "{e}");
        }
    }
}

#[test]
fn an_error_nothing_catches_in_a_time_or_layer_word_is_reported_from_the_body() {
    for word in GUARDED_WORDS {
        let w = word.replace("BODY", "10 10 40 40 rectfill oops");
        let mut m = load(&format!("/oops {{ 1 0 div }} def /scene {{ {w} }} def"));
        let e = m.render_at(0.5).map(|_| ()).expect_err(word);
        assert_eq!(e.kind, "undefinedresult", "{w}: {e}");
        assert_eq!(
            e.backtrace[0].procedure.as_deref(),
            Some("oops"),
            "{w}: {e}"
        );
        let names: Vec<_> = e
            .backtrace
            .iter()
            .filter_map(|l| l.procedure.as_deref())
            .collect();
        assert!(!names.iter().any(|n| n.starts_with(".m")), "{w}: {names:?}");
    }
}

#[test]
fn an_error_nothing_catches_in_a_moving_body_is_reported_from_the_body() {
    for spec in [
        "/rise",
        "<< /Motion /pop /Box [10 10 40 40] >>",
        "<< /Motion /rise /Vector true >>",
    ] {
        let mut m = load(&format!(
            "/oops {{ 1 0 div }} def /scene {{ 0.5 {spec} {{ 10 10 40 40 rectfill oops }} motion }} def"
        ));
        let e = m.render_at(0.0).map(|_| ()).expect_err(spec);
        assert_eq!(e.kind, "undefinedresult", "{spec}: {e}");
        assert_eq!(
            e.backtrace[0].procedure.as_deref(),
            Some("oops"),
            "{spec}: {e}"
        );
    }
}

#[test]
fn a_motion_sees_a_stopped_around_it_and_no_other_plumbing() {
    // `.motiondepth?` reads PSCat's execution stack for a `stopped`: a
    // PSCat move that shows it differently fails here, not in a film.
    let none = "(-) print";
    let seen = |scene: &str| {
        let mut m = load(&format!(
            "/c << /Size [100 60] /Duration 4 /Scene {{ .motiondepth? null eq {{ {none} }} {{ (+) print }} ifelse }} >> component
             /probe {{ .motiondepth? null eq {{ {none} }} {{ (+) print }} ifelse }} def
             /scene {{ {scene} }} def"
        ));
        m.take_output();
        m.render_at(0.5).unwrap_or_else(|e| panic!("{e}"));
        m.take_output()
    };
    assert_eq!(seen("probe"), "-");
    assert_eq!(seen("{ probe } stopped pop"), "+");
    assert_eq!(seen("0 2 { probe } during"), "-");
    assert_eq!(seen("0 1 2 { 0.1 { probe } staggered } for"), "---");
    assert_eq!(seen("[10 10 100 50] { probe } within"), "-");
    assert_eq!(seen("/c << /Box [20 10 100 60] >> place"), "-");
    assert_eq!(
        seen("[ [2 { probe }] [0.2 /wipe-right] [2 { probe }] ] reel"),
        "-"
    );
    assert_eq!(seen("0.5 /pop { probe } motion"), "-");
    for word in GUARDED_WORDS {
        let w = word.replace("BODY", "probe");
        assert_eq!(seen(&w), "-", "{w}");
        assert_eq!(seen(&format!("{{ {w} }} stopped pop")), "+", "{w}");
    }
    // The probe's kept copy of the stack holds nothing from an earlier
    // probe: once a `stopped` has ended, it is not seen.
    assert_eq!(
        seen("{ probe } stopped pop probe { probe } stopped pop probe"),
        "+-+-"
    );
    // Deeper than the kept copy holds (a new array then).
    let deep = "/deep { 1 sub dup 0 gt { deep } { pop probe } ifelse 0 pop } def";
    assert_eq!(seen(&format!("{deep} 300 deep")), "-");
    assert_eq!(
        seen(&format!("{deep} {{ 300 deep }} stopped pop 300 deep")),
        "+-"
    );
    // From frame to frame of one movie.
    let mut m = load(
        "/probe { .motiondepth? null eq { (-) print } { (+) print } ifelse } def
                      /scene { { probe } stopped pop probe } def",
    );
    m.take_output();
    for t in [0.0, 0.1, 0.2] {
        m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(m.take_output(), "+-");
    }
    // The guard is built from operators, whatever a movie names them.
    assert_eq!(
        eval_at(
            "",
            "true /.mgops load { type /operatortype eq and } forall ==",
            0.0
        ),
        "true"
    );
    // And through all of them, a `stopped` around them.
    for scene in [
        "0 2 { probe } during",
        "[10 10 100 50] { probe } within",
        "/c << /Box [20 10 100 60] >> place",
        "[ [2 { probe }] [0.2 /wipe-right] [2 { probe }] ] reel",
        "0.5 /pop { probe } motion",
    ] {
        assert_eq!(seen(&format!("{{ {scene} }} stopped pop")), "+", "{scene}");
    }
}

// --- time: scripts, storyboards, cascades -----------------------------------

#[test]
fn a_script_runs_steps_one_after_another_and_nests() {
    let body = "{ 1 { (a) print now == } then  0.5 wait  1 { (b) print now == } thenfor
                  { 2 { (c) print now == } then } script
                  cursor == } script cursor ==";
    // t = 0.4: step a is live, and c (its script starts its own cursor at
    // 0); the cursors are 2.5 inside, 0 outside.
    let out = eval_at("", body, 0.4);
    assert!(out.starts_with('a') && !out.contains('b'), "{out}");
    assert_eq!(
        nums(&out.replace(['a', 'b', 'c'], " ")),
        [0.4, 0.4, 2.5, 0.0]
    );
    // t = 2.0: a (clock 2.0), b in its window (1.5..2.5: clock 0.5), c (nested, from 0).
    let out = eval_at("", body, 2.0);
    assert_eq!(
        nums(&out.replace(['a', 'b', 'c'], " ")),
        [2.0, 0.5, 2.0, 2.5, 0.0]
    );
    // t = 3: b is over.
    assert!(!eval_at("", body, 3.0).contains('b'));
}

#[test]
fn a_storyboard_names_beats_and_places_bodies_in_them() {
    let src = "[ /one 1 /two 2 /three 1 ] storyboard
        << /Size [20 20] /Duration storylength /FPS 10 >> animation
        /scene { /two beat == /two beatspan == == storylength ==
                 /two { (in) print now == span == } inbeat
                 0 1 { /three { (from) print now == } frombeat } during } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.meta().duration, 4.0);
    m.take_output();
    m.render_at(1.5).unwrap();
    let out = m.take_output();
    assert_eq!(
        nums(&out.replace("in", " ")),
        [1.0, 3.0, 1.0, 4.0, 0.5, 2.0],
        "{out}"
    );
    // frombeat ignores the enclosing scope: at t = 3.5 the `during` is closed.
    m.render_at(0.5).unwrap();
    assert!(!m.take_output().contains("from"));
    let mut m = Movie::load(
        "[ /a 1 ] storyboard << /Size [20 20] /Duration 1 >> animation /scene { /b beat pop } def",
        &Options::default(),
    )
    .unwrap();
    let e = m.render_at(0.0).map(|_| ()).expect_err("no such beat");
    assert!(e.to_string().contains("no beat /b"), "{e}");
}

/// A storyboard movie (40x20, 10 fps) with two beats that draw a picture of
/// their own over a backdrop, joined by `entry` (empty for a plain cut).
fn story_movie(entry: &str, scene: &str) -> Movie {
    Movie::load(
        &format!(
            "[ /a 2 {entry} /b 2 ] storyboard
             << /Size [40 20] /Duration storylength /FPS 10 >> animation
             /pa {{ 1 0 0 backdrop 1 1 1 setrgbcolor 4 4 now 4 mul add 8 8 rectfill }} def
             /pb {{ 0 0 1 backdrop 1 1 0 setrgbcolor 30 10 3 now add 0 360 arc fill }} def
             /scene {{ {scene} }} def"
        ),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_storyboard_without_transitions_plays_as_during_and_after() {
    // The plain storyboard draws exactly what the same beats written as
    // `during` and `after` on the movie's clock draw.
    let mut sb = story_movie(
        "",
        "/a { pa } inbeat /b { pb } inbeat /b { 0 setgray 0 0 3 3 rectfill } frombeat",
    );
    let mut hand = story_movie(
        "",
        "0 2 { pa } during 2 4 { pb } during 2 { 0 setgray 0 0 3 3 rectfill } after",
    );
    for t in [0.0, 0.7, 1.9, 2.0, 3.3] {
        assert_eq!(pixels(&mut sb, t), pixels(&mut hand, t), "t = {t}");
    }
}

#[test]
fn a_transition_overlaps_the_beats_beside_it_as_in_a_reel() {
    // b starts 1 s before a ends: a 0..2, b 1..3, and the film is 3 s.
    let mut m = story_movie(
        "[1 /dissolve]",
        "/a beatspan == == /b beatspan == == storylength ==
         /a { (A) print now == span == } inbeat
         /b { (B) print now == span == } inbeat",
    );
    assert_eq!(m.meta().duration, 3.0);
    m.take_output();
    // In the transition both bodies run, each on its own beat's clock.
    m.render_at(1.5).unwrap();
    let out = m.take_output();
    assert!(out.contains('A') && out.contains('B'), "{out}");
    assert_eq!(
        nums(&out.replace(['A', 'B'], " ")),
        [2.0, 0.0, 3.0, 1.0, 3.0, 1.5, 2.0, 0.5, 2.0],
        "{out}"
    );
    // Outside it, one.
    m.render_at(0.5).unwrap();
    let out = m.take_output();
    assert!(out.contains('A') && !out.contains('B'), "{out}");
    m.render_at(2.5).unwrap();
    let out = m.take_output();
    assert!(!out.contains('A') && out.contains('B'), "{out}");
}

#[test]
fn every_transition_between_beats_is_the_reels() {
    for name in psanim::TRANSITIONS {
        let entry = format!("[1 /{name}]");
        let mut sb = story_movie(&entry, "/a { pa } inbeat /b { pb } inbeat");
        let mut reel = story_movie(
            &entry,
            &format!("[ [2 {{ pa }}] [1 /{name}] [2 {{ pb }}] ] reel"),
        );
        for t in [0.0, 1.0, 1.2, 1.5, 1.8, 2.0, 2.6] {
            assert!(
                pixels(&mut sb, t) == pixels(&mut reel, t),
                "{name} at t = {t}"
            );
        }
        // The transition's ends are the plain frames, its middle neither.
        let mut a = story_movie("", "0 2 { pa } during");
        let mut b = story_movie("", "1 3 { pb } during");
        let start = pixels(&mut sb, 1.0);
        let mid = pixels(&mut sb, 1.5);
        let end = pixels(&mut sb, 2.0);
        assert!(start == pixels(&mut a, 1.0), "{name}: u = 0 is beat a");
        assert!(end == pixels(&mut b, 2.0), "{name}: u = 1 is beat b");
        // (a cut is a at u < 0.5 and b from 0.5)
        if *name != "cut" {
            assert!(mid != pixels(&mut a, 1.5), "{name}: the middle is not a");
            assert!(mid != pixels(&mut b, 1.5), "{name}: the middle is not b");
        }
    }
}

#[test]
fn a_transition_of_ones_own_joins_beats_when_defined_before_the_storyboard() {
    let src = |scene: &str| {
        format!(
            "transitions /halves {{ pop exch gsave 0 0 20 20 rectclip exec grestore gsave 20 0 20 20 rectclip exec grestore }} put
             [ /a 2 [1 /halves] /b 2 ] storyboard
             << /Size [40 20] /Duration storylength /FPS 10 >> animation
             /scene {{ {scene} }} def"
        )
    };
    let mut sb = Movie::load(
        &src("/a { 1 0 0 backdrop } inbeat /b { 0 0 1 backdrop } inbeat"),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut reel = Movie::load(
        &src("[ [2 { 1 0 0 backdrop }] [1 /halves] [2 { 0 0 1 backdrop }] ] reel"),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mid = pixels(&mut sb, 1.5);
    assert!(mid == pixels(&mut reel, 1.5));
    // the left half is a, the right half b
    assert_eq!(&mid[(10 * 40 + 5) * 4..][..4], [255, 0, 0, 255]);
    assert_eq!(&mid[(10 * 40 + 35) * 4..][..4], [0, 0, 255, 255]);
}

#[test]
fn frombeat_comes_in_with_its_beat_and_is_not_taken_away() {
    // /b's frombeat dissolves in with b (from 1 s), and stays through the
    // wipe from b to c.
    let src = "[ /a 2 [1 /dissolve] /b 2 [1 /wipe-right] /c 2 ] storyboard
        << /Size [40 20] /Duration storylength /FPS 10 >> animation
        /scene { /b { 1 1 1 setrgbcolor 0 0 40 20 rectfill (F) print now == } frombeat } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.meta().duration, 4.0);
    m.take_output();
    let half = pixels(&mut m, 1.5);
    assert!(
        half[0] > 100 && half[0] < 160,
        "half way in: {:?}",
        &half[..4]
    );
    assert_eq!(nums(&m.take_output()), [0.5]);
    for t in [2.0, 2.5, 3.5] {
        assert!(pixels(&mut m, t).iter().all(|c| *c == 255), "t = {t}");
    }
    assert!(pixels(&mut m, 0.5).chunks(4).all(|p| p[..3] == [0, 0, 0]));
}

#[test]
fn a_bad_storyboard_or_beat_body_leaves_no_dictionary_open() {
    // An error leaves its operands, as an operator's does: `cleartomark` takes them.
    for (bad, says) in [
        ("[ /a 1 [0.5 /nosuch] /b 1 ]", "not a transition"),
        ("[ [0.5 /dissolve] /a 1 ]", "between two beats"),
        ("[ /a 1 [0.5 /dissolve] ]", "no beat after it"),
        ("[ /a 1 [2 /dissolve] /b 3 ]", "longer than one of them"),
        (
            "[ /a 1 [0.5 /dissolve] [0.5 /dip] /b 1 ]",
            "between two beats",
        ),
        (
            "[ /a 2 [1 /dissolve] /b 1.5 [1 /dip] /c 2 ]",
            "shorter than the transitions",
        ),
        ("[ /a 1 /a 2 ]", "two beats named /a"),
        ("[ /a 1 /b ]", "/b needs its length"),
        ("[ /a 1 [0 /dissolve] /b 1 ]", "more than 0 seconds"),
        ("[ /a 1 (b) 2 ]", "the entries are"),
    ] {
        let mut m = Movie::load(
            &format!("<< /Size [20 20] /Duration 1 >> animation /scene {{ {bad} storyboard }} def"),
            &Options::default(),
        )
        .unwrap();
        let e = m.render_at(0.0).map(|_| ()).expect_err(bad);
        assert!(e.to_string().contains(says), "{bad}: {e}");
        let mut m = Movie::load(
            &format!(
                "<< /Size [20 20] /Duration 1 >> animation
                 /scene {{ countdictstack == mark {{ {bad} storyboard }} stopped == cleartomark countdictstack == }} def"
            ),
            &Options::default(),
        )
        .unwrap();
        m.take_output();
        m.render_at(0.0).unwrap();
        let out = m.take_output();
        let n = nums(&out);
        assert!(out.contains("true") && n[0] == n[1], "{bad}: {out}");
    }
    // A beat's body that fails in the transition leaves none open either.
    // (Inside a transition that draws it in a layer, the layer stays open,
    // as it does for a failing body in a reel or in `faded`: a cut has none.)
    let mut m = story_movie(
        "[1 /cut]",
        "countdictstack == mark { /a { nosuchword } inbeat } stopped == cleartomark countdictstack ==
         mark { /b { nosuchword } inbeat } stopped == cleartomark countdictstack ==",
    );
    m.take_output();
    for t in [1.2, 1.7] {
        m.render_at(t).unwrap();
        let out = m.take_output();
        let n = nums(&out);
        assert_eq!(out.matches("true").count(), 1, "{out}");
        assert!(n[0] == n[1] && n[1] == n[2], "{out}");
    }
    // In a dissolve the outgoing side is drawn outside any layer: a body
    // failing there leaves nothing open.
    let mut m = story_movie(
        "[1 /dissolve]",
        "countdictstack == mark { /a { nosuchword } inbeat } stopped == cleartomark countdictstack ==",
    );
    m.take_output();
    m.render_at(1.5).unwrap();
    let out = m.take_output();
    let n = nums(&out);
    assert!(out.contains("true") && n[0] == n[1], "{out}");
    // Uncaught, the incoming side's failure inside the dissolve's layer is
    // reported as itself, not as the layer left open.
    let mut m = story_movie("[1 /dissolve]", "/a { pa } inbeat /b { nosuchword } inbeat");
    let e = m.render_at(1.5).map(|_| ()).expect_err("fails");
    assert!(e.to_string().contains("nosuchword"), "{e}");
}

/// Which of the bodies `/a`, `/b`, `/c`, ... print at each frame of `m`.
fn bodies_at(m: &mut Movie, t: f64) -> String {
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("t = {t}: {e}"));
    m.take_output().split_whitespace().collect()
}

#[test]
fn transitions_written_in_decimals_fit_the_beats_they_fill() {
    // 0.1 + 0.2 is more than 0.3 in floating point; the author meant them to fit.
    let src = |scene: &str| {
        format!(
            "[ /a 1 [0.1 /dissolve] /b 0.3 [0.2 /dissolve] /c 1 ] storyboard
             << /Size [40 20] /Duration storylength /FPS 30 >> animation
             /scene {{ {scene} }} def"
        )
    };
    let mut m = Movie::load(
        &src("/a { (a) = } inbeat /b { (b) = } inbeat /c { (c) = } inbeat"),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert!((m.meta().duration - 2.0).abs() < 1e-9);
    // Never three beats at once, at any frame (b's transitions in and out
    // meet at 1.0), and two only inside a transition.
    for k in 0..60 {
        let t = f64::from(k) / 30.0;
        let on = bodies_at(&mut m, t);
        let two = (0.9 - 1e-9..1.0).contains(&t) || (1.0 - 1e-9..1.2 - 1e-9).contains(&t);
        assert_eq!(on.len(), if two { 2 } else { 1 }, "t = {t}: {on}");
    }
    // And it is the reel of the same clips, frame for frame.
    let draw = "/pa { 1 0 0 backdrop } def /pb { 0 1 0 backdrop } def /pc { 0 0 1 backdrop } def ";
    let mut sb = Movie::load(
        &src(&format!(
            "{draw} /a {{ pa }} inbeat /b {{ pb }} inbeat /c {{ pc }} inbeat"
        )),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut reel = Movie::load(
        &src(&format!(
            "{draw} [ [1 {{ pa }}] [0.1 /dissolve] [0.3 {{ pb }}] [0.2 /dissolve] [1 {{ pc }}] ] reel"
        )),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    for k in 0..60 {
        let t = f64::from(k) / 30.0;
        assert!(pixels(&mut sb, t) == pixels(&mut reel, t), "t = {t}");
    }
}

#[test]
fn consecutive_transitions_over_many_beats_are_the_reels() {
    let beats = "[ /a 1.5 [0.5 /dissolve] /b 1 [0.5 /wipe-left] /c 1.2 [0.4 /push-right] /d 1 [0.3 /zoom] /e 1 ]";
    let draw =
        "/p { setrgbcolor 0 0 40 20 rectfill 1 1 1 setrgbcolor now 10 mul 5 8 8 rectfill } def";
    let load = |scene: &str| {
        Movie::load(
            &format!(
                "{beats} storyboard
                 << /Size [40 20] /Duration storylength /FPS 30 >> animation
                 {draw} /scene {{ {scene} }} def"
            ),
            &Options::default(),
        )
        .unwrap_or_else(|e| panic!("{e}"))
    };
    let mut sb = load(
        "/a { 1 0 0 p } inbeat /b { 0 1 0 p } inbeat /c { 0 0 1 p } inbeat
         /d { 1 1 0 p } inbeat /e { 0 1 1 p } inbeat",
    );
    let mut reel = load(
        "[ [1.5 { 1 0 0 p }] [0.5 /dissolve] [1 { 0 1 0 p }] [0.5 /wipe-left] [1.2 { 0 0 1 p }]
           [0.4 /push-right] [1 { 1 1 0 p }] [0.3 /zoom] [1 { 0 1 1 p }] ] reel",
    );
    let len = sb.meta().duration;
    assert!((len - (5.7 - 1.7)).abs() < 1e-9, "{len}");
    let mut k = 0;
    while f64::from(k) / 30.0 < len {
        let t = f64::from(k) / 30.0;
        assert!(pixels(&mut sb, t) == pixels(&mut reel, t), "t = {t}");
        k += 1;
    }
}

#[test]
fn transitions_between_beats_are_the_reels_with_blur_a_kept_canvas_and_steps() {
    let load = |keys: &str, scene: &str| {
        Movie::load(
            &format!(
                "[ /a 1 [0.4 /dissolve] /b 1 [0.4 /push-left] /c 1 ] storyboard
                 << /Size [40 20] /Duration storylength /FPS 10 {keys} >> animation
                 /x 0 def
                 /pa {{ 1 0 0 backdrop 1 setgray now 30 mul x add 5 8 8 rectfill }} def
                 /pb {{ 0 0 1 backdrop 1 1 0 setrgbcolor 20 10 now 8 mul x add 0 360 arc fill }} def
                 /pc {{ 0 1 0 backdrop 0 setgray 5 now 10 mul x add 8 8 rectfill }} def
                 {scene} def"
            ),
            &Options::default(),
        )
        .unwrap_or_else(|e| panic!("{keys}: {e}"))
    };
    let beats = "/scene { /a { pa } inbeat /b { pb } inbeat /c { pc } inbeat }";
    let reel =
        "/scene { [ [1 { pa }] [0.4 /dissolve] [1 { pb }] [0.4 /push-left] [1 { pc }] ] reel }";
    let step = "/step { /x x 0.1 add def } def";
    for (keys, step) in [
        ("/MotionBlur 8 /Shutter 1", ""),
        ("/Persist true", ""),
        ("/StepRate 40", step),
    ] {
        let mut sb = load(keys, &format!("{step} {beats}"));
        let mut hand = load(keys, &format!("{step} {reel}"));
        // Every frame, in order: a kept canvas and a simulation need it.
        for k in 0..22 {
            let t = f64::from(k) / 10.0;
            assert!(
                pixels(&mut sb, t) == pixels(&mut hand, t),
                "{keys} at t = {t}"
            );
        }
    }
}

#[test]
fn beats_drawn_out_of_order_in_a_transition_are_an_error() {
    let mut m = story_movie("[1 /dissolve]", "/b { pb } inbeat /a { pa } inbeat");
    let e = m.render_at(1.5).map(|_| ()).expect_err("out of order");
    assert!(e.to_string().contains("draw /a before /b"), "{e}");
    // Outside the transition the order does not matter.
    m.render_at(0.5).unwrap();
    m.render_at(2.5).unwrap();
    // A frombeat of the incoming beat drawn first is out of order too.
    let mut m = story_movie(
        "[1 /dissolve]",
        "/b { 0 setgray 0 0 3 3 rectfill } frombeat /a { pa } inbeat /b { pb } inbeat",
    );
    assert!(m.render_at(1.5).is_err());
    // Not an error: a plain storyboard in any order; the beats drawn twice
    // in order (two viewports, a nested scope); a component instance's own
    // storyboard with the same beat names.
    let mut m = story_movie("", "/b { pb } inbeat /a { pa } inbeat");
    m.render_at(1.9).unwrap();
    let mut m = story_movie(
        "[1 /dissolve]",
        "[0 0 20 20] { /a { pa } inbeat /b { pb } inbeat } within
         [20 0 20 20] { 0 5 { /a { pa } inbeat /b { pb } inbeat } during } within",
    );
    m.render_at(1.5).unwrap();
    let mut m = Movie::load(
        "[ /a 2 [1 /dissolve] /b 2 ] storyboard
         << /Size [40 20] /Duration storylength /FPS 10 >> animation
         /inner << /Size [20 20] /Duration 3
           /Setup { [ /a 2 [1 /dissolve] /b 2 ] storyboard }
           /Scene { /a { 1 0 0 backdrop } inbeat /b { 0 0 1 backdrop } inbeat } >> component
         /one /inner << >> instance
         /scene { /a { 0 1 0 backdrop } inbeat /one << /Box [0 0 20 20] >> place
                  /b { 1 1 0 backdrop } inbeat } def",
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    m.render_at(1.5).unwrap();
}

#[test]
fn a_plain_storyboard_in_a_component_or_set_again_is_unchanged() {
    // In a component instance: its beats on its own clock, as `during`.
    let comp = |scene: &str| {
        Movie::load(
            &format!(
                "<< /Size [40 20] /Duration 4 /FPS 10 >> animation
                 /inner << /Size [40 20] /Duration 4
                   /Setup {{ [ /x 1.5 /y 2.5 ] storyboard }}
                   /Scene {{ {scene} }} >> component
                 /one /inner << >> instance
                 /scene {{ /one << /Box [0 0 40 20] >> place }} def"
            ),
            &Options::default(),
        )
        .unwrap_or_else(|e| panic!("{e}"))
    };
    let mut sb =
        comp("/x { 1 0 0 backdrop now 10 mul 0 4 4 rectfill } inbeat /y { 0 0 1 backdrop } inbeat");
    let mut hand = comp(
        "0 1.5 { 1 0 0 backdrop now 10 mul 0 4 4 rectfill } during 1.5 4 { 0 0 1 backdrop } during",
    );
    for t in [0.2, 1.4, 1.5, 3.0] {
        assert!(pixels(&mut sb, t) == pixels(&mut hand, t), "t = {t}");
    }
    // A storyboard set again replaces the first, transitions and all.
    let mut m = Movie::load(
        "[ /a 2 [1 /dissolve] /b 2 ] storyboard
         [ /a 2 /b 2 ] storyboard
         << /Size [40 20] /Duration storylength /FPS 10 >> animation
         /scene { /b beat == storylength == /a { (A) print } inbeat /b { (B) print } inbeat } def",
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.meta().duration, 4.0);
    m.take_output();
    m.render_at(1.5).unwrap();
    let out = m.take_output();
    assert!(out.contains('A') && !out.contains('B'), "{out}");
    assert_eq!(nums(&out.replace(['A', 'B'], " ")), [2.0, 4.0], "{out}");
}

#[test]
fn cascade_hands_each_item_its_index_and_a_later_clock() {
    let out = eval_at("", "[ 10 20 30 ] 0.5 { exch == == now == } cascade", 2.0);
    assert_eq!(nums(&out), [10.0, 0.0, 2.0, 20.0, 1.0, 1.5, 30.0, 2.0, 1.0]);
    // The body sees its caller's operands.
    assert_eq!(
        nums(&eval_at(
            "",
            "7 [ 1 2 ] 0 { pop pop dup == } cascade pop",
            0.0
        )),
        [7.0, 7.0]
    );
}

// --- space: boxes, viewports, the camera -------------------------------------

#[test]
fn boxes_cut_up_cover_their_parent_and_interpolate() {
    let b = "[ 10 20 180 90 ]";
    let out = eval_at(
        "",
        &format!("{b} 3 6 cols == {b} 2 10 rows == {b} 3 2 0 cells length =="),
        0.0,
    );
    let n = nums(&out);
    assert_eq!(n[..4], [10.0, 20.0, 56.0, 90.0]);
    assert_eq!(n[8..12], [134.0, 20.0, 56.0, 90.0]);
    assert_eq!(
        n[12..16],
        [10.0, 70.0, 180.0, 40.0],
        "rows run top to bottom"
    );
    assert_eq!(n[16..20], [10.0, 20.0, 180.0, 40.0]);
    assert_eq!(n[20], 6.0);
    let n = nums(&eval_at(
        "",
        &format!("{b} 2 2 [ 20 10 ] cells 3 get =="),
        0.0,
    ));
    assert_eq!(n, [110.0, 20.0, 80.0, 40.0], "a gap across and a gap down");
    let out = eval_at(
        "",
        &format!(
            "{b} 5 inset == {b} /ne boxpoint == == {b} 40 20 /c placed == 100 60 40 20 /c boxat == {b} 0.25 splitx == == {b} 0.25 splity == =="
        ),
        0.0,
    );
    assert_eq!(
        nums(&out),
        [
            15.0, 25.0, 170.0, 80.0, 110.0, 190.0, 80.0, 55.0, 40.0, 20.0, 80.0, 50.0, 40.0, 20.0,
            55.0, 20.0, 135.0, 90.0, 10.0, 20.0, 45.0, 90.0, 10.0, 20.0, 180.0, 67.5, 10.0, 87.5,
            180.0, 22.5
        ]
    );
    // A box is numbers: tweens and keyframes work on it.
    let out = eval_at("", "[ 0 [0 0 10 10]  2 [100 50 30 20] ] keyframes ==", 1.0);
    assert_eq!(nums(&out), [50.0, 25.0, 20.0, 15.0]);
}

#[test]
fn within_rebases_the_canvas_and_clips_and_nests() {
    let body = "[ 20 10 100 60 ] { width == height == canvasbox ==
                  [ 10 10 50 20 ] { width == } within  width ==
                  1 1 1 setrgbcolor -50 -50 500 500 rectfill } within width ==";
    let mut m = load(&format!("/scene {{ {body} }} def"));
    m.take_output();
    let f = m.render_at(0.0).unwrap();
    assert_eq!(
        ink(&f).map(|b| (b.0, b.1, b.2, b.3)),
        Some((20, 50, 120, 110)),
        "clipped to the box"
    );
    let out = m.take_output();
    assert_eq!(
        nums(&out),
        [100.0, 60.0, 0.0, 0.0, 100.0, 60.0, 50.0, 100.0, 200.0]
    );
    // fitted: a 400x400 scene in a 100x60 box is scaled to 60x60 and centred.
    let mut m = load(
        "/scene { [ 20 10 100 60 ] 400 400 { 1 1 1 setrgbcolor 0 0 width height rectfill } fitted } def",
    );
    assert_eq!(
        ink_at(&mut m, 0.0).map(|b| (b.0, b.1, b.2, b.3)),
        Some((40, 50, 100, 110))
    );
}

#[test]
fn lookat_fills_the_frame_with_a_box_and_visiblebox_reports_it() {
    let mut m = load(
        "/scene { gsave [ 50 30 20 12 ] lookat visiblebox == 1 1 1 setrgbcolor 50 30 20 12 rectfill grestore } def",
    );
    m.take_output();
    let f = m.render_at(0.0).unwrap();
    assert_eq!(ink(&f).map(|b| b.4), Some(200 * 120));
    let v = nums(&m.take_output());
    for (got, want) in v.iter().zip([50.0, 30.0, 20.0, 12.0]) {
        assert!((got - want).abs() < 1e-6, "{v:?}");
    }
    // spotlight washes everything outside the box toward the ground.
    let mut m =
        load("/scene { 1 1 1 setrgbcolor 0 0 200 120 rectfill [ 80 40 40 40 ] 1 spotlight } def");
    let f = m.render_at(0.0).unwrap();
    let at = |x: u32, y: u32| f.premultiplied[((y * f.width + x) * 4) as usize];
    assert_eq!(at(100, 60), 255);
    assert!(
        at(10, 10) < 20,
        "midnight's ground is near black: {}",
        at(10, 10)
    );
}

#[test]
fn parallax_layers_follow_a_share_of_the_camera() {
    // On a 200x120 canvas the camera at rest looks at (100, 60) at zoom 1.
    // At (300, 60) zoom 2, a layer at 0.5 sees from (200, 60) at zoom
    // sqrt 2; at 1 it is the world; at 0 the frame itself.
    let v = nums(&eval_at(
        "",
        "gsave 300 60 2 0 camera
           0.5 { visiblebox == } parallax  1 { visiblebox == } parallax  0 { visiblebox == } parallax
           visiblebox ==
         grestore",
        0.0,
    ));
    let h = 100.0 / 2f64.sqrt();
    let want = [
        200.0 - h,
        60.0 - 0.6 * h,
        2.0 * h,
        1.2 * h,
        250.0,
        30.0,
        100.0,
        60.0,
        0.0,
        0.0,
        200.0,
        120.0,
        250.0,
        30.0,
        100.0,
        60.0,
    ];
    assert_eq!(v.len(), want.len(), "{v:?}");
    for (got, want) in v.iter().zip(want) {
        assert!((got - want).abs() < 1e-4, "{v:?}");
    }
    // A layer at 1 draws exactly what the world draws, through lookat too.
    let draw = "1 1 1 setrgbcolor 230 40 30 20 rectfill 0.5 setgray 260 70 10 10 rectfill";
    let world = pixels(
        &mut load(&format!(
            "/scene {{ gsave [ 200 20 100 60 ] lookat {draw} grestore }} def"
        )),
        0.0,
    );
    let layer = pixels(
        &mut load(&format!(
            "/scene {{ gsave [ 200 20 100 60 ] lookat 1 {{ {draw} }} parallax grestore }} def"
        )),
        0.0,
    );
    assert!(world == layer, "1 is the world");
    // The camera's frame is wherever it was set up: in a `within` region,
    // a layer at 0 fills that region, not the canvas.
    let mut m = load(
        "/scene { [ 20 10 100 60 ] { gsave 150 30 2 0 camera
           0 { 1 1 1 setrgbcolor 0 0 width height rectfill } parallax grestore } within } def",
    );
    assert_eq!(
        ink_at(&mut m, 0.0).map(|b| (b.0, b.1, b.2, b.3)),
        Some((20, 50, 120, 110))
    );
    // No dictionary is open around the body, it sees its caller's operands,
    // and the transformation comes back.
    let out = eval_at(
        "",
        "gsave 300 60 2 0 camera matrix currentmatrix
           7 countdictstack 0.5 { countdictstack /pdef 1 def } parallax
           == == == pdef == matrix currentmatrix .mateq ==
         grestore",
        0.0,
    );
    let words: Vec<&str> = out.split_whitespace().collect();
    assert_eq!(words[0], words[1], "{out}");
    assert_eq!(words[2..], ["7", "1", "true"], "{out}");
    // A camera of its own in a layer, or a scoped one beside the layers,
    // leaves the outer camera's layers working.
    let v = nums(&eval_at(
        "",
        "gsave 300 60 2 0 camera
           0.5 { gsave 100 60 1 0 camera grestore } parallax
           gsave [ 0 0 50 30 ] lookat grestore
           0 { visiblebox == } parallax
         grestore",
        0.0,
    ));
    assert_eq!(v, [0.0, 0.0, 200.0, 120.0]);
    // A camera at rest nested under it leaves the matrix as it was, so it
    // cannot be the camera a layer means; however many scoped cameras came
    // between, the outer one is still found.
    let v = nums(&eval_at(
        "",
        "gsave 300 60 2 0 camera
           gsave 100 60 1 0 camera grestore
           40 { gsave 10 10 1 0 camera grestore } repeat
           0 { visiblebox == } parallax
         grestore
         gsave 100 60 1 0 camera 0 { visiblebox == } parallax grestore",
        0.0,
    ));
    assert_eq!(v, [0.0, 0.0, 200.0, 120.0, 0.0, 0.0, 200.0, 120.0]);
    // Anywhere but right under a camera it says so.
    for scene in [
        "0.5 { } parallax",
        "gsave 300 60 2 0 camera 10 0 translate 0.5 { } parallax grestore",
    ] {
        let e = load(&format!("/scene {{ {scene} }} def"))
            .render_at(0.5)
            .map(|_| ())
            .expect_err(scene);
        assert!(
            e.to_string().contains("right under a camera"),
            "{scene}: {e}"
        );
    }
}

#[test]
fn themes_set_colour_and_type_by_role() {
    let out = eval_at(
        "/paper usetheme << /accent [0.5 0.25 1] >> usetheme",
        "/accent ink currentrgbcolor == == ==  /bg rgbof == == ==  [0.1 0.2 0.3] rgbof == == ==
         /mono 20 face fontsize ==  /accent /bg 0.5 mixink length ==",
        0.0,
    );
    let n = nums(&out);
    assert_eq!(n[..3], [1.0, 0.25, 0.5]);
    assert_eq!(n[3..6], [0.92, 0.95, 0.965], "paper's ground");
    assert!((n[9] - 20.0).abs() < 1e-3 && n[10] == 3.0, "{n:?}");
    let e = Movie::load(
        &format!("{HEAD} /nosuch usetheme /scene {{ }} def"),
        &Options::default(),
    )
    .map(|_| ())
    .expect_err("unknown theme");
    assert!(e.to_string().contains("rangecheck"), "{e}");
}

// --- type ---------------------------------------------------------------------

#[test]
fn text_is_measured_wrapped_and_fitted() {
    let setup = "/t (the quick brown fox jumps over the lazy dog again and again) def";
    let out = eval_at(
        setup,
        "/Helvetica 10 face t 90 wraplines dup length == { stringwidth pop 90 le == } forall",
        0.0,
    );
    assert!(out.starts_with('4') || out.starts_with('5'), "{out}");
    assert!(
        !out.contains("false"),
        "a line is wider than the measure: {out}"
    );
    // Words survive wrapping in order.
    let out = eval_at(
        setup,
        "/Helvetica 10 face t 90 wraplines { print ( ) print } forall",
        0.0,
    );
    assert_eq!(
        out,
        "the quick brown fox jumps over the lazy dog again and again"
    );
    // fitface fills the width (or the height, whichever binds).
    let out = eval_at(
        "",
        "(WIDE WORDS) [ 0 0 150 100 ] /Helvetica-Bold fitface (WIDE WORDS) stringwidth pop ==",
        0.0,
    );
    assert!((nums(&out)[0] - 150.0).abs() < 0.5, "{out}");
    let out = eval_at(
        "",
        "(I) [ 0 0 150 36 ] /Helvetica-Bold fitface fontsize ==",
        0.0,
    );
    assert!((nums(&out)[0] - 50.0).abs() < 0.01, "{out}");
    let out = eval_at(
        "",
        "/Helvetica 10 face 20 30 moveto (alpha beta) (beta) partbox == currentpoint == ==
         (a\\nb) [ 0 0 100 100 ] /center textlayout length ==",
        0.0,
    );
    let n = nums(&out);
    assert!(
        (n[0] - 47.25).abs() < 0.2,
        "the box starts after `alpha `: {n:?}"
    );
    assert_eq!(
        n[4..],
        [30.0, 20.0, 2.0],
        "the current point is kept; \\n breaks"
    );
}

#[test]
fn kinetic_text_ends_as_plain_text_and_starts_empty() {
    let font = "/Helvetica-Bold 24 face 1 1 1 setrgbcolor 20 50 moveto";
    let mut plain = load(&format!("/scene {{ {font} (many words here) show }} def"));
    let rest = pixels(&mut plain, 0.0);
    for unit in ["glyphs", "words", "whole"] {
        let mut m = load(&format!(
            "/scene {{ {font} (many words here) /{unit} 0.05 [/mask-up 0.4] kinetic }} def"
        ));
        assert!(ink_at(&mut m, 0.0).is_none(), "{unit}");
        let part = ink_at(&mut m, 0.3).map_or(0, |b| b.4);
        let all = ink_at(&mut m, 3.0).map_or(0, |b| b.4);
        assert!(part > 0 && all > 0, "{unit}: {part} of {all}");
        assert_eq!(pixels(&mut m, 3.0), rest, "{unit}");
    }
    let mut m = load(
        "/scene { /Helvetica 9 face 1 1 1 setrgbcolor
           (one two three four five six seven eight nine ten) [ 10 10 100 100 ] /left /lines 0.5 /fade kineticparagraph } def",
    );
    let (a, b) = (ink_at(&mut m, 0.3).unwrap(), ink_at(&mut m, 3.9).unwrap());
    assert!(a.3 < b.3, "later lines are lower on the page: {a:?} {b:?}");
}

#[test]
fn numbers_and_strings_format() {
    assert_eq!(
        eval_at("", "1234567.891 1 fmtnum print", 0.0),
        "1,234,567.9"
    );
    assert_eq!(
        eval_at("", "2026 0 fmtfixed print (a) (bc) strcat print", 0.0),
        "2026abc"
    );
    assert_eq!(
        eval_at(
            "",
            "(a  b\\nc) splitwords length == (a\\n\\nb) splitlines length ==",
            0.0
        ),
        "3\n3"
    );
    assert_eq!(
        nums(&eval_at("", "0 100 5 niceticks == [ 3 9 5 ] ranks ==", 0.0)),
        [0.0, 20.0, 40.0, 60.0, 80.0, 100.0, 2.0, 0.0, 1.0]
    );
}

#[test]
fn captions_show_in_their_time_only() {
    let mut m = load("/scene { [ [1 2 (hello there)] ] canvasbox << /Size 12 >> captions } def");
    assert!(ink_at(&mut m, 0.5).is_none());
    assert!(ink_at(&mut m, 1.5).is_some());
    assert!(ink_at(&mut m, 2.5).is_none());
}

// --- credits ---------------------------------------------------------------------

/// The columns (x) that hold ink in a frame.
fn ink_columns(f: &Frame) -> Vec<u32> {
    (0..f.width)
        .filter(|&x| {
            (0..f.height).any(|y| {
                let o = ((y * f.width + x) * 4) as usize;
                f.premultiplied[o..o + 3].iter().any(|c| *c > 8)
            })
        })
        .collect()
}

#[test]
fn credits_set_roles_and_names_on_either_side_of_a_gutter() {
    let mut m = load(
        "/scene { [ [/pair (Role) (Name)] ] << /Size 12 /Gutter 40 /Fade 0 >> 73 creditsat } def",
    );
    let cols = ink_columns(&m.render_at(0.0).unwrap());
    let left: Vec<u32> = cols.iter().copied().filter(|x| *x < 100).collect();
    let right: Vec<u32> = cols.iter().copied().filter(|x| *x >= 100).collect();
    assert!(!left.is_empty() && !right.is_empty(), "{cols:?}");
    assert!(
        *left.last().unwrap() <= 80,
        "role ends at the gutter: {left:?}"
    );
    assert!(
        *left.last().unwrap() >= 76,
        "role is right-aligned: {left:?}"
    );
    assert!(
        *right.first().unwrap() >= 119,
        "name starts after it: {right:?}"
    );
    assert!(
        *right.first().unwrap() <= 123,
        "name is left-aligned: {right:?}"
    );
}

#[test]
fn credits_timing_comes_from_the_duration_or_the_speed_and_ends_on_the_final_card() {
    let setup = "/body [ [/heading (Cast)] [/pair (Role) (Name)] [/space 2] [/name (Someone)] ] def
        /opts << /Duration 6 /Cards [ [[/name (Hello)]] ] /CardTime 2
                 /Final [ [/heading (END)] ] >> def";
    // cards, then the roll's own duration
    assert_eq!(
        nums(&eval_at(setup, "body opts creditsduration ==", 0.0)),
        [8.0]
    );
    // the speed follows: the distance covered in the roll's time
    let v = nums(&eval_at(setup, "body opts creditsspeed ==", 0.0))[0];
    let h = nums(&eval_at(setup, "body opts creditsheight ==", 0.0))[0];
    assert!(v > 0.0 && v * 6.0 > h / 2.0, "{v} {h}");
    // a given speed gives its own duration
    let d = nums(&eval_at(
        setup,
        "body << /Speed 20 /Box [0 0 200 120] /Final [ [/heading (END)] ] >> creditsduration ==",
        0.0,
    ))[0];
    assert!(
        (d * 20.0 - v * 6.0).abs() < 1e-6,
        "{d} at 20 covers what {v} does in 6 s"
    );
    let mut m = load(&format!("{setup} /scene {{ body opts credits }} def"));
    assert!(ink_at(&mut m, 0.0).is_none(), "the card fades in");
    assert!(ink_at(&mut m, 1.0).is_some(), "a card holds");
    assert!(
        ink_at(&mut m, 2.0).is_none(),
        "the roll starts below the box"
    );
    assert!(ink_at(&mut m, 5.0).is_some());
    // the final card stops where it is centred, and stays
    let end = pixels(&mut m, 8.0);
    assert_eq!(end, pixels(&mut m, 8.5));
    assert_ne!(end, pixels(&mut m, 7.0));
    let b = ink_at(&mut m, 8.0).unwrap();
    let cy = f64::from(b.1 + b.3) / 2.0;
    assert!((cy - 60.0).abs() < 3.0, "centred in the box: {b:?}");
}

#[test]
fn credits_roll_whole_pixels_so_type_does_not_shimmer() {
    // 73 units a second at 10 frames a second is 7.3 pixels a frame.
    let scene = |snap: &str| {
        load(&format!(
            "/scene {{ [ [/heading (Cast)] [/pair (Role) (Name)] [/pair (Other) (Person)] [/pair (More) (Folk)] [/name (Someone)] ]
               << /Size 9 /Fade 0 /Speed 73 /Snap {snap} >> credits }} def"
        ))
    };
    let shifted = |a: &[u8], b: &[u8], dy: usize| {
        // frame b is frame a moved up by dy rows, everywhere but the edges
        let row = 200 * 4;
        (50..88).all(|y| a[(y + dy) * row..(y + dy + 1) * row] == b[y * row..(y + 1) * row])
    };
    let mut snapped = scene("true");
    let mut loose = scene("false");
    let mut loose_exact = 0;
    for k in 10..14 {
        let t = f64::from(k) / 10.0;
        let (a, b) = (pixels(&mut snapped, t), pixels(&mut snapped, t + 0.1));
        assert!(
            (5..=9).any(|dy| shifted(&a, &b, dy)),
            "frame {k} is not the one before moved a whole number of pixels"
        );
        let (a, b) = (pixels(&mut loose, t), pixels(&mut loose, t + 0.1));
        if (5..=9).any(|dy| shifted(&a, &b, dy)) {
            loose_exact += 1;
        }
    }
    assert!(
        loose_exact < 4,
        "without snapping the type changes shape: {loose_exact}"
    );
}

#[test]
fn credits_glide_in_the_settle_tail_instead_of_hopping_a_pixel() {
    // 73 units a second slowing over 300 units: the last second or so is below a
    // pixel a frame, where snapping to whole pixels made the roll hold and hop.
    let names: String = (0..30).map(|i| format!("[/name (Person {i})] ")).collect();
    let opts = |snap: &str| {
        format!(
            "<< /Size 9 /Fade 0 /Speed 73 /Settle 300 /Snap {snap} /Final [ [/heading (END)] ] >>"
        )
    };
    let src = format!(
        "{}\n/scene {{ [ {names} ] {} credits }} def",
        HEAD.replace("/Duration 4", "/Duration 20"),
        opts("true")
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    let end = nums(&eval_at(
        "",
        &format!("[ {names} ] {} creditsduration ==", opts("true")),
        0.0,
    ))[0];
    // The tail's last stretch, where it moves less than a pixel a frame, up to the rest.
    let frames: Vec<Vec<u8>> = (0..8)
        .map(|k| pixels(&mut m, end - 0.8 + f64::from(k) / 10.0))
        .collect();
    let held = frames.windows(2).filter(|w| w[0] == w[1]).count();
    assert_eq!(held, 0, "the roll held still for {held} frames in its tail");
}

#[test]
fn a_credits_procedure_runs_at_its_slot_with_no_dictionary_left_open() {
    let mut m = load(
        "/scene { countdictstack ==
           [ [/proc { countdictstack == 1 1 1 setrgbcolor -5 -5 10 10 rectfill } 20] ] << /Fade 0 >> 70 creditsat } def",
    );
    m.take_output();
    let b = ink_at(&mut m, 0.0).unwrap();
    let out = nums(&m.take_output());
    assert_eq!(out[0], out[1], "dictionaries open: {out:?}");
    assert_eq!(
        (b.0 + b.2, b.1 + b.3),
        (200, 120),
        "the origin is the slot's centre, over the column's: {b:?}"
    );
}

#[test]
fn an_unknown_credits_entry_is_an_error() {
    let mut m = load("/scene { [ [/bogus (x)] ] << >> 0 creditsat } def");
    assert!(m.render_at(0.0).is_err());
}

// --- diagrams -------------------------------------------------------------------

#[test]
fn connectors_run_from_edge_to_edge_and_draw_on() {
    let boxes = "/a [ 10 40 40 30 ] def /b [ 150 40 40 30 ] def /c [ 150 90 40 20 ] def";
    for route in ["straight", "elbow", "arc", "arc-right", "hv", "vh"] {
        let out = eval_at(
            boxes,
            &format!("a c /{route} connect 0 pathpoint pop == == 1 pathpoint pop == == newpath"),
            0.0,
        );
        let n = nums(&out);
        // Starts just outside A and ends just outside C (the gap is 6).
        assert!(
            (0.0..=60.0).contains(&n[1]) && (30.0..=80.0).contains(&n[0]),
            "{route} start {n:?}"
        );
        assert!(
            (100.0..=196.0).contains(&n[3]) && (70.0..=116.0).contains(&n[2]),
            "{route} end {n:?}"
        );
    }
    let mut m = load(&format!(
        "{boxes} /scene {{ a b << /Draw 0 2 ramp /Role [1 1 1] /Label (x) /Pulse 2 3.9 ramp >> edge }} def"
    ));
    assert!(ink_at(&mut m, 0.0).is_none(), "undrawn");
    let (x0, _, x1, _, _) = ink_at(&mut m, 1.0).unwrap();
    assert!(
        x0 >= 50 && x1 < 115,
        "half drawn, between the boxes: {x0}..{x1}"
    );
    let (_, _, x1, _, _) = ink_at(&mut m, 3.0).unwrap();
    assert!((140..=150).contains(&x1), "drawn to B's edge: {x1}");
    let mut m = load(&format!(
        "{boxes} /scene {{ 1 1 1 setrgbcolor (A) a /surface node (g) a b boxunion -4 inset /muted group a circled 0 1 trimpath stroke a /n bracepath stroke a struck stroke /body 8 face (n) b /n 1 note }} def"
    ));
    assert!(ink_at(&mut m, 0.0).is_some());
}

#[test]
fn node_shapes_fill_their_boxes() {
    for shape in ["box", "pill", "circle", "diamond", "cylinder"] {
        let mut m = load(&format!(
            "/scene {{ (n) [ 40 30 120 60 ] << /Shape /{shape} /Fill [1 1 1] /Stroke [1 1 1] /Ink [1 1 1] >> node }} def"
        ));
        let (x0, y0, x1, y1, n) = ink_at(&mut m, 0.0).unwrap();
        assert!(
            x0 >= 37 && x1 <= 163 && y0 >= 27 && y1 <= 93,
            "{shape}: {x0} {y0} {x1} {y1}"
        );
        assert!(
            x1 - x0 >= 118 && y1 - y0 >= 58,
            "{shape} does not reach its box's edges"
        );
        assert!(n > 120 * 60 / 2 - 200, "{shape} is hollow: {n}");
    }
}

// --- code -----------------------------------------------------------------------

#[test]
fn code_types_on_focuses_and_diffs() {
    let setup = "/src (fn main() {\\n    let x = 1;\\n}\\n) /rust codetokens def
                 /rows (a = 1\\nb = 2\\nc = 3\\n) (a = 1\\nc = 3\\nd = 4\\n) /python diffrows def
                 /p [ 10 10 180 100 ] def";
    assert_eq!(
        nums(&eval_at(
            setup,
            "src length == rows length == [ rows { 0 get } forall ] ==",
            0.0
        ))[..2],
        [3.0, 4.0]
    );
    assert!(eval_at(setup, "[ rows { 0 get } forall ] ==", 0.0).contains("/same /del /same /add"));
    let mut m = load(&format!(
        "{setup} /scene {{ src p << /Plate false /Reveal 0 2 ramp >> codeblock }} def"
    ));
    let counts: Vec<usize> = [0.0, 1.0, 2.0]
        .iter()
        .map(|t| ink_at(&mut m, *t).map_or(0, |b| b.4))
        .collect();
    assert!(
        counts[0] == 0 && counts[1] > 0 && counts[2] > counts[1],
        "{counts:?}"
    );
    // The box of a line lies inside the panel, below the line before it.
    let n = nums(&eval_at(
        setup,
        "src p << >> 0 codelinebox == src p << >> 1 codelinebox ==",
        0.0,
    ));
    assert!(
        n[1] > n[5] && n[4] > n[0],
        "line 1 is lower and indented: {n:?}"
    );
    assert!(
        n[0] >= 10.0 && n[5] >= 10.0 && n[1] + n[3] <= 110.0,
        "{n:?}"
    );
    // Focus dims the other lines.
    let mut a = load(&format!(
        "{setup} /scene {{ src p << /Plate false >> codeblock }} def"
    ));
    let mut b = load(&format!(
        "{setup} /scene {{ src p << /Plate false /Focus [1] >> codeblock }} def"
    ));
    assert!(pixels(&mut a, 0.0) != pixels(&mut b, 0.0));
    // The diff's two ends differ and it moves between them.
    let mut m = load(&format!(
        "{setup} /scene {{ rows p << >> 0 4 ramp codediff }} def"
    ));
    let (start, mid, end) = (
        pixels(&mut m, 0.0),
        pixels(&mut m, 2.0),
        pixels(&mut m, 3.99),
    );
    assert!(start != mid && mid != end && start != end);
    let e = Movie::load(
        &format!("{HEAD} (x) /cobol codetokens pop /scene {{ }} def"),
        &Options::default(),
    )
    .map(|_| ())
    .expect_err("unknown language");
    assert!(e.to_string().contains("/rust"), "{e}");
}

// --- charts ---------------------------------------------------------------------

#[test]
fn charts_map_data_and_grow() {
    let frame = "[ 20 20 160 80 ] [ 0 10 ] [ 0 50 ] plotframe";
    assert_eq!(
        nums(&eval_at(
            "",
            &format!("{frame} 5 25 plotpoint == == plotbox =="),
            0.0
        )),
        [60.0, 100.0, 20.0, 20.0, 160.0, 80.0]
    );
    let mut m = load(&format!(
        "/scene {{ {frame} [ 10 50 25 ] << /Grow 0 2 ramp /Values false /Role [1 1 1] /Stagger 0 /Gap 0 >> bars }} def"
    ));
    assert!(ink_at(&mut m, 0.0).is_none());
    let (x0, y0, x1, y1, n) = ink_at(&mut m, 3.0).unwrap();
    assert_eq!(
        (x0, x1, y0, y1),
        (20, 180, 20, 100),
        "the tallest bar reaches the top of the frame"
    );
    // Areas are in proportion to the values: (10 + 50 + 25) / 50 of one column.
    let column = 160.0 / 3.0 * 80.0;
    assert!((n as f64 - column * 85.0 / 50.0).abs() < 200.0, "{n}");
    let part = ink_at(&mut m, 0.5).unwrap().4;
    assert!(part > 0 && part < n);
    // A race: the bar that becomes largest moves to the top row.
    let mut m = load(&format!(
        "/A [ 10 40 ] def /B [ 45 20 ] def
         /scene {{ {frame} /u 0 4 ramp def [ u A B between 0 get 0 ] << /Values false /Role [1 1 1] /Gap 0
                  /Ranks u A ranks B ranks between >> hbars }} def"
    ));
    let (top0, top1) = (
        ink_at(&mut m, 0.0).unwrap().1,
        ink_at(&mut m, 3.99).unwrap().1,
    );
    assert!(
        top0 > top1 + 30,
        "from the second row to the first: {top0} -> {top1}"
    );
    let mut m = load(&format!(
        "/scene {{ {frame} 1 1 1 setrgbcolor << /Draw 0 1 ramp >> plotaxes
           [ [0 0] [5 40] [10 20] ] plotline 0 0 2 ramp trimpath stroke [ [5 40] ] 1 2 ramp 3 dots
           [ 1 2 3 ] [ 20 20 60 60 ] << /Grow 0 2 ramp /Center (x) >> donut
           [ 1 5 3 ] seriesline plotarea fill }} def"
    ));
    assert!(ink_at(&mut m, 1.5).is_some());
}

#[test]
fn dashboard_words_colour_by_threshold_fold_bands_and_format() {
    let th = "[ /good 70 /warn 90 /bad ] thresholdrole ==";
    assert_eq!(
        eval_at("", &format!("10 {th} 70 {th} 95 {th}"), 0.0),
        "/good\n/warn\n/bad"
    );
    assert_eq!(
        eval_at(
            "",
            "12431 1 fmtshort == 999.96 1 fmtshort == 3.2e6 0 fmtshort ==",
            0.0
        ),
        "(12.4k)\n(1.0k)\n(3M)"
    );
    // A horizon chart folds a ramp into bands: one row, every band touched,
    // nothing outside its box; /Draw reveals it from the left.
    let ramp = "/rp [ 0 1 50 { 2 mul } for ] def";
    let mut m = load(&format!(
        "{ramp} /scene {{ rp [ 20 40 160 20 ] << /Extent 100 /Bands 4 /Role [1 1 1] /Ground [0 0 0] /Draw 0 4 ramp >> horizon }} def"
    ));
    assert!(ink_at(&mut m, 0.0).is_none());
    let (x0, y0, x1, y1, _) = ink_at(&mut m, 4.0).unwrap();
    assert!(
        x0 >= 20 && x1 <= 180 && y0 >= 60 && y1 <= 80,
        "{x0} {y0} {x1} {y1}"
    );
    let half = ink_at(&mut m, 2.0).unwrap();
    assert!(half.2 <= 101, "half drawn reaches the middle: {half:?}");
    // The highest band is the brightest: the right end is white, the left end dark.
    let f = m.render_at(4.0).unwrap();
    let at = |x: u32, y: u32| f.premultiplied[((y * f.width + x) * 4) as usize];
    assert!(
        at(178, 70) > 240 && at(178, 70) > at(60, 79),
        "{} {}",
        at(178, 70),
        at(60, 79)
    );
    // Negative values hang from the top in the other role.
    let mut m = load(
        "/scene { [ 0 -50 -100 ] [ 20 40 160 20 ] << /Extent 100 /Bands 1 /NegRole [1 0 0] /Ground [0 0 0] >> horizon } def",
    );
    let f = m.render_at(0.0).unwrap();
    let px = |x: u32, y: u32| {
        let o = ((y * f.width + x) * 4) as usize;
        [f.premultiplied[o], f.premultiplied[o + 1]]
    };
    assert_eq!(px(175, 61), [255, 0], "red at the top right");
    assert_eq!(px(30, 78), [0, 0], "nothing near zero");
    // Every panel word draws inside its box, on any theme.
    for theme in ["midnight", "paper"] {
        let mut m = load(&format!(
            "/{theme} usetheme /s [ 3 1 4 1 5 9 2 6 ] def
             /scene {{ 0 0 0 setrgbcolor 0 0 200 120 rectfill
               80 [ 10 10 90 50 ] << /Title (CPU) /Unit (%) /Thresholds [/good 70 /warn 90 /bad] /Delta -2 /Spark s >> stattile
               62 [ 110 10 80 50 ] << /Unit (%) /Label (disk) >> dial
               s [ 10 70 50 40 ] << >> sparkline
               [ s s ] [ 70 70 50 40 ] << /Roles [ /surface /accent /bad ] >> heatmap
               170 90 6 /good statuslight
               [ 130 70 30 40 ] << /Title (x) /Status /bad >> panel pop }} def"
        ));
        assert!(ink_at(&mut m, 0.0).is_some());
    }
}

#[test]
fn ticks_fade_while_a_range_moves() {
    // Half way between the steps 20 and 50 the in-between ticks are half shown.
    let out = eval_at("", "0 31.62 5 mul 5 fadeticks ==", 0.0);
    let v = nums(&out);
    let pairs: Vec<(f64, f64)> = v.chunks(2).map(|p| (p[0], p[1])).collect();
    assert!(
        pairs.contains(&(0.0, 1.0)) && pairs.contains(&(100.0, 1.0)),
        "{out}"
    );
    assert!(
        pairs.iter().any(|p| p.0 == 40.0 && p.1 > 0.3 && p.1 < 0.7),
        "{out}"
    );
    // plotaxes takes them with /Fade.
    let mut m = load(
        "/scene { 1 1 1 setrgbcolor [ 40 20 140 80 ] [ 0 1 ] [ 0 0 4 ramp 100 mul 60 add ] plotframe
                  << /Fade true /YTicks 5 >> plotaxes } def",
    );
    for t in [0.0, 1.3, 2.7, 4.0] {
        assert!(ink_at(&mut m, t).is_some());
    }
    assert_eq!(
        nums(&eval_at(
            "",
            "[ 0 10 ] [ 0 0 100 50 ] [ 0 10 ] seriespoints ==",
            0.0
        )),
        [0.0, 0.0, 100.0, 50.0]
    );
}

// --- ink ------------------------------------------------------------------------

#[test]
fn marks_taper_reveal_and_repeat() {
    let line = "newpath 20 60 moveto 180 60 lineto";
    let mut m = load(&format!(
        "/scene {{ 1 1 1 setrgbcolor {line} [ 0 20 0 ] brushstroke }} def"
    ));
    let (x0, y0, x1, y1, n) = ink_at(&mut m, 0.0).unwrap();
    assert!(
        x0 >= 20 && x1 <= 180 && (18..=21).contains(&(y1 - y0)),
        "{x0} {y0} {x1} {y1}"
    );
    assert!(
        (n as f64 - 160.0 * 10.0).abs() < 250.0,
        "a diamond of area 1600: {n}"
    );
    let mut m = load(&format!(
        "/scene {{ {line} 0 4 ramp 30 {{ 1 1 1 setrgbcolor 0 0 200 120 rectfill }} revealalong }} def"
    ));
    assert!(ink_at(&mut m, 0.0).is_none());
    let (x0, y0, x1, y1, _) = ink_at(&mut m, 2.0).unwrap();
    assert!(
        x0 <= 20 && (95..=118).contains(&x1) && y0 == 45 && y1 == 75,
        "{x0} {y0} {x1} {y1}"
    );
    assert_eq!(
        eval_at("", "100 60 translate 4 { == } around", 0.0),
        "0\n1\n2\n3"
    );
    let mut m = load("/scene { [ 0 0 200 120 ] [1 0 0] [0 0 1] 0 boxgradient } def");
    let f = m.render_at(0.0).unwrap();
    let px = |x: u32| f.premultiplied[((60 * f.width + x) * 4) as usize..][..3].to_vec();
    assert!(px(5)[0] > 200 && px(195)[2] > 200 && px(100)[0] > 90 && px(100)[2] > 90);
    let n = nums(&eval_at("", "7 5 jitter == == 7 5 jitter == ==", 0.0));
    assert!(
        n[0] == n[2] && n[1] == n[3] && n.iter().all(|v| v.abs() <= 5.0),
        "{n:?}"
    );
}

// --- composition ------------------------------------------------------------------

const EVERYTHING: &str = "
  /src (let x = 1;\\n) /rust codetokens def
  /g canvasbox 4 inset 2 2 4 cells def
  /scene {
    ground
    g 0 get { ground 0 /pop { (node) canvasbox 6 inset /accent node } enters } within
    {
      0.5 { /rise { /title 10 face /fg ink 104 100 moveto (kinetic) /glyphs 0.05 /mask-up kinetic } entering } then
      0.5 { g 0 get g 3 get << /Route /elbow /Draw 0 1 ramp /Pulse 1 2 pulsetrain >> edge } then
    } script
    g 2 get [0 3] [0 10] plotframe [ 3 9 6 ] << /Grow 0.5 2 ramp /Size 5 >> bars
    src g 3 get << /Reveal 0 2 ramp >> codeblock
    2 0.1 { /accent2 ink 100 now 20 mul add 60 3 disc } echoed
    gsave 100 60 translate 6 { pop /accent3 ink newpath 10 0 moveto 20 0 lineto [ 0 3 0 ] brushstroke } around grestore
    g 1 get 1 3 ramp 0.4 mul spotlight
  } def";

#[test]
fn the_libraries_compose_and_a_frame_still_depends_on_its_time_alone() {
    let mut a = load(EVERYTHING);
    let want: Vec<Vec<u8>> = [0.0, 0.7, 1.3, 2.6, 3.9]
        .iter()
        .map(|t| pixels(&mut a, *t))
        .collect();
    // The same frames in another order, from another interpreter.
    let mut b = load(EVERYTHING);
    for (k, t) in [3.9, 1.3, 0.0, 2.6, 0.7].iter().enumerate() {
        let i = [4, 2, 0, 3, 1][k];
        assert_eq!(
            pixels(&mut b, *t),
            want[i],
            "frame at t={t} depends on what came before it"
        );
    }
    assert!(want.windows(2).all(|w| w[0] != w[1]), "it should be moving");
}

#[test]
fn a_scene_is_a_function_of_its_viewport_as_well_as_its_time() {
    // The same scene full-frame and in a half-size box: every library
    // measures from width, height and vmin, so the small one is the large
    // one scaled (compared by where the ink falls, to a pixel or two).
    let scene = "/demo { canvasbox 10 vmin inset 2 4 vmin cols
        { 1 1 1 setrgbcolor 3 vmin roundpath fill } forall } def";
    let mut full = load(&format!("{scene} /scene {{ demo }} def"));
    let mut half = load(&format!(
        "{scene} /scene {{ [ 0 0 100 60 ] {{ demo }} within }} def"
    ));
    let (a, b) = (
        ink_at(&mut full, 0.0).unwrap(),
        ink_at(&mut half, 0.0).unwrap(),
    );
    // Full: inset 12 on a 200x120 canvas. Half: inset 6 on 100x60, at the bottom left (pixel rows 60..120).
    assert_eq!((a.0, a.2), (12, 188));
    assert_eq!((b.0, b.2, b.1, b.3), (6, 94, 66, 114));
}

// --- added after the first productions' friction reports ----------------------------

#[test]
fn equations_are_runs_that_can_be_shown_whole_or_term_by_term() {
    let eq = "/eq [ (A = ) /pi [/it (r)] [/sup (2)] ( + ) [/frac (1) (2)] ] def";
    let font = "/Times-Roman 30 face 1 1 1 setrgbcolor 20 50 moveto";
    let mut whole = load(&format!("{eq} /scene {{ {font} eq showruns }} def"));
    let mut terms = load(&format!(
        "{eq} /scene {{ /Times-Roman 30 face 1 1 1 setrgbcolor 0 1 eq length 1 sub {{ 20 50 moveto eq exch showrun }} for }} def"
    ));
    assert_eq!(
        pixels(&mut whole, 0.0),
        pixels(&mut terms, 0.0),
        "the terms land where the line puts them"
    );
    let n = nums(&eval_at(
        eq,
        &format!("{font} eq runwidth == eq 2 runbox == currentpoint == =="),
        0.0,
    ));
    assert!(n[0] > 100.0 && n[0] < 180.0, "{n:?}");
    assert!(
        n[1] > 60.0 && n[3] > 5.0 && n[3] < 20.0,
        "the box of the italic r: {n:?}"
    );
    assert_eq!(n[5..], [50.0, 20.0], "runbox keeps the current point");
    // A sign shows ink where a non-ASCII character would show none.
    let mut m = load(
        "/scene { /Helvetica 30 face 1 1 1 setrgbcolor 20 50 moveto /neq sym /arrow sym } def",
    );
    assert!(ink_at(&mut m, 0.0).unwrap().4 > 100);
}

// --- one equation becoming the next (morphruns) -------------------------------------

const EQ_FONT: &str = "/Times-Roman 20 face 1 1 1 setrgbcolor";

/// A movie whose scene sets the font, moves to (x, 60) and runs `body`.
fn eq_movie(setup: &str, x: u32, body: &str) -> Movie {
    load(&format!(
        "{setup} /scene {{ {EQ_FONT} {x} 60 moveto {body} }} def"
    ))
}

#[test]
fn morphruns_is_exactly_the_first_line_at_0_and_the_second_at_1() {
    let lines = "/A [ (2) [/it (x)] ( + ) [/as /n (6)] ( = ) (10) ] def
                 /A0 [ (2) [/it (x)] ( + ) (6) ( = ) (10) ] def
                 /B [ (2) [/it (x)] ( = ) (10) ( ) [/as /n [/sub (6)]] ] def";
    let at = |body: &str| pixels(&mut eq_movie(lines, 20, body), 0.0);
    let a = at("A showruns");
    let b = at("B showruns");
    assert_ne!(a, b);
    assert_eq!(
        a,
        at("A0 showruns"),
        "a tag does not change how a term looks"
    );
    assert_eq!(
        at("[ (1) [ ( ) /minus [/it (x)] ] ] showruns"),
        at("[ (1) ( ) /minus [/it (x)] ] showruns"),
        "a group is set as its runs"
    );
    assert_eq!(
        at("[ (1) ( ) /minus [/it (x)] ] showruns"),
        at("[ [ (1) [ ( ) /minus [/it (x)] ] ] [ (2) ] ] 0 morphruns"),
        "and morphruns sets a group as its runs"
    );
    assert_eq!(a, at("[A B] 0 morphruns"), "at 0, the first line");
    assert_eq!(b, at("[A B] 1 morphruns"), "at 1, the second line");
    assert_ne!(a, at("[A B] 0.5 morphruns"));
    // Centred on the current point, and clamped outside 0..1.
    let centred = |body: &str| pixels(&mut eq_movie(lines, 100, body), 0.0);
    assert_eq!(
        centred("A dup runwidth 2 div neg 0 rmoveto showruns"),
        centred("[A B] -0.5 /center morphruns")
    );
    assert_eq!(
        centred("B dup runwidth 2 div neg 0 rmoveto showruns"),
        centred("[A B] 1.5 << /Align /center >> morphruns")
    );
    // The current point is kept.
    let n = nums(&eval_at(
        lines,
        &format!("{EQ_FONT} 20 60 moveto [A B] 0.3 /center morphruns currentpoint == =="),
        0.0,
    ));
    assert_eq!(n, [60.0, 20.0]);
}

#[test]
fn morphruns_is_showruns_at_its_ends_for_every_run_form_and_alignment() {
    // Superscripts, subscripts, fractions (with a sign in them), a group, a
    // tag around a group, a tag inside a group, and a tag both lines share.
    let lines = "/F1 [ [/as /eq (=)] [ /minus [/frac (1) /pi] ] [/sup (2)] ] def
                 /F2 [ [/it (x)] [/sup (2)] [/sub (k)] [/frac (1) (2)] [/as /eq ( = )]
                       [/as /g [ [/as /h [/it (y)]] [/sup /pi] ]] ] def";
    // Each line, and where `/eq` alignment puts its start: the anchor less
    // the runs before the tag and half the tag.
    let cases = [
        ("F1", "[ (=) ] runwidth 2 div"),
        (
            "F2",
            "[ [/it (x)] [/sup (2)] [/sub (k)] [/frac (1) (2)] ] runwidth ( = ) stringwidth pop 2 div add",
        ),
    ];
    for (l, before) in cases {
        let m = if l == "F1" { "F2" } else { "F1" };
        let at = |x: u32, body: &str| pixels(&mut eq_movie(lines, x, body), 0.0);
        // Left: the current point is the start.
        let plain = at(20, &format!("{l} showruns"));
        assert!(plain.iter().any(|c| *c > 8), "{l} shows");
        assert_eq!(
            plain,
            at(20, &format!("[{l} {m}] 0 morphruns")),
            "{l} left, at 0"
        );
        assert_eq!(
            plain,
            at(20, &format!("[{m} {l}] 1 morphruns")),
            "{l} left, at 1"
        );
        assert_eq!(
            plain,
            at(20, &format!("[{l} {l}] 0.5 /l morphruns")),
            "{l} to itself"
        );
        // Right: the current point is the end.
        let right = at(190, &format!("{l} dup runwidth neg 0 rmoveto showruns"));
        assert_eq!(
            right,
            at(190, &format!("[{l} {m}] 0 /right morphruns")),
            "{l} right, at 0"
        );
        assert_eq!(
            right,
            at(190, &format!("[{m} {l}] 1 /r morphruns")),
            "{l} right, at 1"
        );
        // Centre.
        let centre = at(
            100,
            &format!("{l} dup runwidth 2 div neg 0 rmoveto showruns"),
        );
        assert_eq!(
            centre,
            at(100, &format!("[{l} {m}] 0 /center morphruns")),
            "{l} centre"
        );
        assert_eq!(
            centre,
            at(100, &format!("[{m} {l}] 1 /c morphruns")),
            "{l} centre, at 1"
        );
        // A tag: its centre on the current point.
        let pinned = at(100, &format!("{before} neg 0 rmoveto {l} showruns"));
        assert_ne!(pinned, centre, "{l}: the pin is not the centre");
        for body in [
            format!("[{l} {l}] 0 /eq morphruns"),
            format!("[{l} {l}] 1 /eq morphruns"),
            format!("[{l} {m}] 0 /eq morphruns"),
            format!("[{m} {l}] 1 << /Align /eq >> morphruns"),
        ] {
            assert_eq!(pinned, at(100, &body), "{body}");
        }
    }
}

#[test]
fn the_run_words_check_their_operands_and_leave_no_dictionary_open() {
    // Each call fails; afterwards the dictionary stack is as it was and the
    // operand stack holds what it held plus the word's own operands.
    let cases = [
        ("[ [(a)] [(b)] ] 0.5 /eq morphruns", 3, "a tag no line has"),
        (
            "[ [(a) [/as /eq (=)]] [(b)] ] 1 << /Align /eq >> morphruns",
            3,
            "a tag one line lacks",
        ),
        (
            "[ [(a)] ] (x) morphruns",
            2,
            "a progress that is not a number",
        ),
        (
            "[ [(a)] ] 0 << /Arc (x) >> morphruns",
            3,
            "an option that is not a number",
        ),
        (
            "[ [(a)] ] 0 3 morphruns",
            3,
            "an alignment that is not a name",
        ),
        ("[ (a) ] 0 morphruns", 2, "a line that is not a run list"),
        ("[ [ [/as /k] ] ] 0 morphruns", 2, "a tag with no run"),
        ("[ [/as /k] ] showruns", 1, "a tag with no run"),
        (
            "[ [ (a) /nosuch ] ] showruns",
            1,
            "an unknown sign in a group",
        ),
        (
            "[ [/frac (1)] ] runwidth",
            1,
            "a fraction with no denominator",
        ),
        ("[ [/sup] ] showruns", 1, "a superscript with nothing in it"),
        ("[ (a) ] 3 showrun", 2, "an index past the end"),
        ("[ (a) ] -1 runbox", 2, "a negative index"),
        (
            "[ (a) ] 0 showrun newpath [ (a) ] showruns",
            1,
            "no current point",
        ),
        (
            "newpath [ [(a)] [(b)] ] 0.5 morphruns",
            2,
            "no current point",
        ),
    ];
    for (call, operands, why) in cases {
        let out = eval_at(
            "",
            &format!(
                "{EQ_FONT} 20 60 moveto countdictstack == mark (S) {{ {call} }} stopped == counttomark == countdictstack == cleartomark"
            ),
            0.0,
        );
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 4, "{why}: {out}");
        assert_eq!(lines[1], "true", "{why}: `{call}` fails");
        assert_eq!(
            lines[0], lines[3],
            "{why}: the dictionary stack is as it was"
        );
        assert_eq!(
            lines[2],
            (1 + operands).to_string(),
            "{why}: only the operands of `{call}` are left"
        );
    }
}

#[test]
fn a_matched_term_slides_between_its_two_places() {
    let lines = "/L [ [ (a) (        ) ] [ (        ) (a) ] ] def";
    let m = |u: f64| eq_ink(lines, &format!("L {u} morphruns")).unwrap();
    let (a0, a5, a1) = (m(0.0), m(0.5), m(1.0));
    assert!(a1.0 > a0.0 + 20, "{a0:?} {a1:?}");
    assert!(
        a5.0 > a0.0 + 5 && a5.0 + 5 < a1.0,
        "half way: {a0:?} {a5:?} {a1:?}"
    );
    // It is the same term moving, at full strength, not two fading.
    assert!(a5.4 * 10 > a0.4 * 8, "{a0:?} {a5:?}");
}

/// Where the ink of `body` falls, the line starting at (20, 60).
fn eq_ink(setup: &str, body: &str) -> Option<(u32, u32, u32, u32, usize)> {
    ink_at(&mut eq_movie(setup, 20, body), 0.0)
}

#[test]
fn a_term_with_no_partner_leaves_and_a_new_one_arrives() {
    let lines = "/L [ [ (a) ] [ (            ) (b) ] ] def";
    let at = |u: f64| eq_ink(lines, &format!("L {u} morphruns"));
    let (a, b) = (at(0.0).unwrap(), at(1.0).unwrap());
    assert!(a.2 < b.0, "{a:?} {b:?}");
    let early = at(0.05).unwrap();
    assert!(early.2 <= a.2 + 1, "b has not begun to arrive: {early:?}");
    let late = at(0.95).unwrap();
    assert!(late.0 + 1 >= b.0, "a has gone: {late:?}");
    // Half way, a is fading out and b fading in.
    let mid = at(0.5).unwrap();
    assert!(mid.0 <= a.0 + 1 && mid.2 + 1 >= b.2, "{mid:?}");
}

#[test]
fn the_kth_copy_of_a_term_is_the_kth_copy_unless_a_tag_says_otherwise() {
    // x + x becomes x. Untagged, the first x stays and the rest leave; with
    // a tag, the second x is the one that stays, and slides into place.
    let plain = "/L [ [ [/it (x)] ( + ) [/it (x)] ] [ [/it (x)] ] ] def";
    let tagged = "/L [ [ [/it (x)] ( + ) [/as /k [/it (x)]] ] [ [/as /k [/it (x)]] ] ] def";
    let p = eq_ink(plain, "L 0.7 morphruns").unwrap();
    let t = eq_ink(tagged, "L 0.7 morphruns").unwrap();
    let home = eq_ink(plain, "L 1 morphruns").unwrap();
    assert_eq!(
        (p.0, p.2),
        (home.0, home.2),
        "the first x held still: {p:?}"
    );
    assert!(
        t.0 > home.0 + 3,
        "the second x is on its way: {t:?} {home:?}"
    );
}

#[test]
fn a_chain_of_lines_is_one_progress_number() {
    let lines = "/L1 [ (2) [/it (x)] ( + ) (6) ( = ) (10) ] def
                 /L2 [ (2) [/it (x)] ( = ) (10) ( ) /minus ( 6) ] def
                 /L3 [ [/it (x)] ( = ) (2) ] def
                 /L [ L1 L2 L3 ] def";
    let at = |body: &str| pixels(&mut eq_movie(lines, 20, body), 0.0);
    let shown: Vec<_> = ["L1", "L2", "L3"]
        .iter()
        .map(|l| at(&format!("{l} showruns")))
        .collect();
    for (k, want) in shown.iter().enumerate() {
        assert_eq!(&at(&format!("L {k} morphruns")), want, "line {k}");
    }
    assert_eq!(at("L 7 morphruns"), shown[2], "held at the last line");
    for s in ["0.5", "1.5"] {
        let mid = at(&format!("L {s} morphruns"));
        assert!(shown.iter().all(|l| *l != mid), "{s} is in between");
    }
}

#[test]
fn a_path_straightens_without_changing_length() {
    let out = eval_at(
        "",
        "newpath 100 60 40 0 180 arc pathlength == 1 0 straightenpath pathlength == pathbbox == == == == newpath",
        0.0,
    );
    let n = nums(&out);
    assert!((n[0] - n[1]).abs() < 0.01, "{n:?}");
    // Anchored at its start (140, 60) heading up: a vertical line. The
    // box prints as top, right, bottom, left.
    assert!(
        (n[3] - 140.0).abs() < 0.5 && (n[5] - 140.0).abs() < 3.0,
        "{n:?}"
    );
    assert!(
        (n[4] - 60.0).abs() < 0.5 && (n[2] - 60.0 - n[0]).abs() < 0.5,
        "{n:?}"
    );
}

#[test]
fn tempo_counts_and_kicks() {
    assert_eq!(
        nums(&eval_at("90 tempo", "3 counts == countnow == kick ==", 2.0)),
        [2.0, 3.0, 1.0]
    );
    let k = nums(&eval_at("60 tempo", "kick ==", 1.5))[0];
    assert!(k > 0.0 && k < 0.2, "{k}");
    assert_eq!(
        eval_at(
            "",
            "7 3 zeropad print ( ) print 65 fmtclock print ( ) print 3725 fmtclock print",
            0.0
        ),
        "007 01:05 1:02:05"
    );
    assert_eq!(
        nums(&eval_at(
            "",
            "[ 0 10 40 ] 1.5 valueat == [ [0 0] [2 4] ] 0.5 valueat ==",
            0.0
        )),
        [25.0, 1.0, 2.0]
    );
}

#[test]
fn time_of_day_from_a_start_and_the_movie_clock_or_a_signal() {
    // clockparts splits and wraps; fmtday writes the 24 hour clock.
    assert_eq!(
        nums(&eval_at("", "45296.25 clockparts == == == ==", 0.0)),
        [0.25, 56.0, 34.0, 12.0]
    );
    assert_eq!(
        nums(&eval_at("", "-1 clockparts == == == ==", 0.0)),
        [0.0, 59.0, 59.0, 23.0]
    );
    assert_eq!(eval_at("", "3725 fmtday ==", 0.0), "(01:02:05)");
    // parseclock takes text or seconds, and says what it accepts.
    assert_eq!(
        nums(&eval_at(
            "",
            "(7:05) parseclock == 100 parseclock == (0:00:01.5) parseclock ==",
            0.0
        )),
        [25500.0, 100.0, 1.5]
    );
    let mut m = load("/scene { (nonsense) parseclock } def");
    let e = m
        .render_at(0.0)
        .map(|_| ())
        .expect_err("a bad time is an error")
        .to_string();
    assert!(e.contains("HH:MM:SS"), "{e}");
    // daytime: the start plus the movie time, across midnight.
    assert_eq!(
        eval_at("", "(23:59:50) null daytime fmtday ==", 15.0),
        "(00:00:05)"
    );
    assert_eq!(nums(&eval_at("", "36000 null daytime ==", 2.5)), [36002.5]);
    // With a signal name the host's value is the time and the start is ignored.
    let mut m = load("/scene { (01:00:00) /clock daytime fmtday == } def");
    m.set_signal("clock", 83_000.0);
    m.take_output();
    m.render_at(3.0).unwrap();
    assert_eq!(m.take_output().trim(), "(23:03:20)");
    // A signal named by text, as --param gives it, works too.
    let mut m = load("/scene { 0 (clock) daytime == } def");
    m.set_signal("clock", 61.5);
    m.take_output();
    m.render_at(0.0).unwrap();
    assert_eq!(m.take_output().trim(), "61.5");
}

#[test]
fn more_box_words_and_text_placed_for_kinetic() {
    let n = nums(&eval_at(
        "",
        "[ 0 0 100 50 ] 10 5 insetxy == [ 0 0 100 50 ] 0.5 0 0.5 0.2 subbox == aspect ==",
        0.0,
    ));
    assert_eq!(n[..8], [10.0, 5.0, 80.0, 40.0, 50.0, 0.0, 50.0, 10.0]);
    assert!((n[8] - 200.0 / 120.0).abs() < 1e-9);
    let font = "/Helvetica-Bold 20 face 1 1 1 setrgbcolor";
    let mut a = load(&format!(
        "/scene {{ {font} (HI) [ 20 20 160 80 ] /c showin }} def"
    ));
    let mut b = load(&format!(
        "/scene {{ {font} (HI) [ 20 20 160 80 ] /c placetext (HI) show }} def"
    ));
    assert_eq!(pixels(&mut a, 0.0), pixels(&mut b, 0.0));
}

#[test]
fn edges_take_sides_and_waypoints_and_charts_take_marks() {
    let boxes = "/a [ 10 80 40 30 ] def /b [ 150 10 40 30 ] def";
    let n = nums(&eval_at(
        boxes,
        "a b [/s /n] connect 0 pathpoint pop == == 1 pathpoint pop == == newpath",
        0.0,
    ));
    for (got, want) in n.iter().zip([74.0, 30.0, 46.0, 170.0]) {
        assert!(
            (got - want).abs() < 1e-6,
            "out of A's bottom, into B's top, 6 clear of each: {n:?}"
        );
    }
    let n = nums(&eval_at(
        boxes,
        "a b [ 100 110 ] connect 0.5 pathpoint pop == == newpath",
        0.0,
    ));
    assert!(n[0] > 90.0, "the route climbs to its waypoint: {n:?}");
    let frame = "[ 30 30 150 70 ] [ 0 10 ] [ 0 100 ] plotframe";
    let mut m = load(&format!(
        "/scene {{ {frame} << /Y 50 /Label (half) /Draw 0 1 ramp >> plotrule
           5 50 << /Label (here) /Draw 1 2 ramp >> plotmark
           {{ 1 1 1 setrgbcolor 8 setlinewidth [ [0 0] [20 400] ] plotline stroke }} inplot }} def"
    ));
    let (x0, y0, x1, y1, _) = ink_at(&mut m, 0.0).unwrap();
    assert!(
        x0 >= 30 && x1 <= 180 && y0 >= 20 && y1 <= 90,
        "clipped to the frame: {x0} {y0} {x1} {y1}"
    );
    assert!(ink_at(&mut m, 3.0).unwrap().4 > ink_at(&mut m, 0.0).unwrap().4);
    // Bar labels say the data, not a count on its way there, unless asked.
    let mut m = load(&format!(
        "/scene {{ {frame} [ 80 ] << /Grow 0.5 /Stagger 0 >> bars }} def"
    ));
    let mut n = load(&format!(
        "/scene {{ {frame} [ 80 ] << /Grow 0.5 /Stagger 0 /Count true >> bars }} def"
    ));
    assert!(pixels(&mut m, 0.0) != pixels(&mut n, 0.0));
}

/// The box of pixels in one colour channel only (that channel above 100,
/// the others below 60), as (x0, y0, x1, y1), rows from the top.
fn channel_box(f: &Frame, ch: usize) -> Option<(u32, u32, u32, u32)> {
    let mut b: Option<(u32, u32, u32, u32)> = None;
    for y in 0..f.height {
        for x in 0..f.width {
            let o = ((y * f.width + x) * 4) as usize;
            let px = &f.premultiplied[o..o + 3];
            if px[ch] > 100 && (0..3).all(|c| c == ch || px[c] < 60) {
                b = Some(match b {
                    None => (x, y, x + 1, y + 1),
                    Some((x0, y0, x1, y1)) => (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)),
                });
            }
        }
    }
    b
}

const PLOT: &str = "[ 20 20 120 80 ] [ 0 10 ] [ 0 100 ] plotframe";

#[test]
fn a_line_is_read_between_its_points_and_a_tracer_sits_on_it() {
    let pts = "/pts [ [0 10] [4 50] [10 20] ] def";
    let at = |x: &str| nums(&eval_at(pts, &format!("{PLOT} pts {x} lineat =="), 0.0))[0];
    assert_eq!(at("0"), 10.0, "at a data point, the data");
    assert_eq!(at("4"), 50.0);
    assert_eq!(at("10"), 20.0);
    assert!((at("2") - 30.0).abs() < 1e-9, "half-way, half-way");
    assert!((at("7") - 35.0).abs() < 1e-9);
    assert_eq!(at("-3"), 10.0, "beyond the ends, the end values");
    assert_eq!(at("12"), 20.0);
    // Values spread across the frame, as seriesline takes them.
    let v = nums(&eval_at(
        "",
        &format!("{PLOT} [ 0 40 100 ] 2.5 lineat =="),
        0.0,
    ))[0];
    assert!((v - 20.0).abs() < 1e-9, "{v}");
    // The tracer's dot is where plotpoint puts the data, at a point and between.
    for (x, y) in [(4.0, 50.0), (2.0, 30.0), (7.0, 35.0)] {
        let mut m = load(&format!(
            "<< /bg [0 0 0] >> usetheme {pts}
             /scene {{ {PLOT} pts {x} << /Role [1 1 1] /Radius 4 /Drop false /Readout false >> tracer }} def"
        ));
        let (x0, y0, x1, y1, _) = ink_at(&mut m, 0.0).unwrap();
        let want = (20.0 + x / 10.0 * 120.0, 120.0 - (20.0 + y / 100.0 * 80.0));
        let got = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
        assert!(
            (got.0 - want.0).abs() <= 1.0 && (got.1 - want.1).abs() <= 1.0,
            "tracer at {x}: {got:?}, plotpoint says {want:?}"
        );
    }
    // Along the drawing, it is at the drawn end of `0 u trimpath`.
    let n = nums(&eval_at(
        pts,
        &format!(
            "{PLOT} pts plotline 0 0.37 trimpath currentpoint == == newpath
             pts 0.37 .lineend pop aload pop == =="
        ),
        0.0,
    ));
    assert!(
        (n[0] - n[2]).abs() < 1e-6 && (n[1] - n[3]).abs() < 1e-6,
        "{n:?}"
    );
    // With a readout, more is drawn.
    let mut a = load(&format!(
        "{pts} /scene {{ {PLOT} pts 2 << /Readout false >> tracer }} def"
    ));
    let mut b = load(&format!(
        "{pts} /scene {{ {PLOT} pts 2 << /XDecimals 0 /Suffix (%) >> tracer }} def"
    ));
    assert!(ink_at(&mut b, 0.0).unwrap().4 > ink_at(&mut a, 0.0).unwrap().4);
}

#[test]
fn names_at_line_ends_are_kept_apart_in_order() {
    // Values moved apart: in order, at least the gap, the least they can be.
    let n = nums(&eval_at("", "[ 50.4 50 90 ] 10 0 100 .spread ==", 0.0));
    assert!(
        (n[0] - 55.2).abs() < 1e-9 && (n[1] - 45.2).abs() < 1e-9,
        "the close pair is centred on its mean: {n:?}"
    );
    assert_eq!(n[2], 90.0, "one that was clear does not move");
    let n = nums(&eval_at("", "[ 99 98 ] 10 0 100 .spread ==", 0.0));
    assert!(
        (n[0] - 100.0).abs() < 1e-9 && (n[1] - 90.0).abs() < 1e-9,
        "kept inside: {n:?}"
    );
    // Continuous while the order holds: a small change in the values, the
    // same way round, moves the labels a little.
    let a = nums(&eval_at("", "[ 50 50.01 ] 10 0 100 .spread ==", 0.0));
    let b = nums(&eval_at("", "[ 50 50.02 ] 10 0 100 .spread ==", 0.0));
    assert!((a[0] - b[0]).abs() < 0.02 && (a[1] - b[1]).abs() < 0.02);

    // Two lines that end one unit apart: two names, right of the frame,
    // in the lines' order, not overlapping.
    let series = "/s [ [ [0 0] [10 50] ] [ [0 100] [10 51] ] ] def
                  /o << /Roles [ [1 0 0] [0 1 0] ] /Size 12 /Leader false >> def";
    let mut m = load(&format!(
        "{series} /scene {{ {PLOT} s [ (ab) (cd) ] o dup /Draw 0 1 ramp put serieslabels }} def"
    ));
    let f = m.render_at(0.4).unwrap();
    assert!(
        channel_box(&f, 0).is_none() && channel_box(&f, 1).is_none(),
        "not yet: the lines are not finished"
    );
    let f = m.render_at(2.0).unwrap();
    let (r, g) = (channel_box(&f, 0).unwrap(), channel_box(&f, 1).unwrap());
    assert!(r.0 >= 140 && g.0 >= 140, "right of the frame: {r:?} {g:?}");
    assert!(
        g.3 <= r.1,
        "the higher line's name above the lower's, clear of it: {g:?} {r:?}"
    );
    let end = 120.0 - (20.0 + 0.505 * 80.0);
    let mid = (g.1 + r.3) as f64 / 2.0;
    assert!((mid - end).abs() < 3.0, "centred on the ends: {mid} {end}");
    // Riding: the name travels with the drawn end.
    let mut m = load(&format!(
        "{series} /scene {{ {PLOT} s [ (ab) (cd) ] o dup /Draw 0.5 put dup /Ride true put serieslabels }} def"
    ));
    let f = m.render_at(0.0).unwrap();
    let r = channel_box(&f, 0).unwrap();
    assert!(r.0 > 80 && r.2 < 144, "half-way along: {r:?}");
}

#[test]
fn a_line_of_no_length_drawn_in_part_is_its_start() {
    // A line of one point, or of repeated points, has no length: a part of
    // it drawn is its start, not an error.
    for expr in [
        "[[[4 50]]] [(a)] << /Draw 0.5 >> serieslabels",
        "[[[4 50] [4 50] [4 50]]] [(a)] << /Draw 0.5 /Ride true >> serieslabels",
        "[[4 50]] 0.5 << /Along true /Draw 0 >> tracer",
        "[[4 50]] 0.5 << /Along true >> tracer",
        "[[4 50] [4 50]] 0.5 << /Along true >> tracer",
    ] {
        assert_eq!(
            eval_at("", &format!("{PLOT} {expr} (ok) ="), 0.0),
            "ok",
            "{expr}"
        );
    }
}

#[test]
fn empty_lines_are_skipped() {
    for expr in [
        "[[]] [(a)] << /Draw 0 >> serieslabels",
        "[[] [[0 0] [10 50]]] [(a) (b)] << >> serieslabels",
        "[] 0 << /Draw 0 >> tracer",
        "[] 3 << >> tracer",
    ] {
        assert_eq!(
            eval_at("", &format!("{PLOT} {expr} (ok) ="), 0.0),
            "ok",
            "{expr}"
        );
    }
}

#[test]
fn a_chart_word_that_fails_leaves_no_dictionary_open_and_the_graphics_state_alone() {
    // A word that fails ends the dictionaries it began and leaves the
    // graphics state as it was, so a caller that stops the error can go on.
    for expr in [
        "[[[0 0] [10 50]]] [] << >> serieslabels",
        "[[[0 0] [10 50]]] [ 7 ] << >> serieslabels",
        "[[[0 0] [10 50]]] [(a)] << /Roles /nosuch >> serieslabels",
        "[[0 0] [10 50]] 5 << /Role /nosuch >> tracer",
        "[[0 0] [10 50]] 5 << /XDecimals (x) >> tracer",
        "[] 2 lineat",
        "[[0 0] [5 10] [3 4]] 4 lineat",
    ] {
        let n = nums(&eval_at(
            "",
            &format!(
                "{PLOT} 0.2 setalpha countdictstack == {{ {expr} }} stopped == countdictstack == currentalpha == clear"
            ),
            0.0,
        ));
        assert_eq!(n[0], n[1], "{expr}: dictionaries left open: {n:?}");
        assert!((n[2] - 0.2).abs() < 1e-6, "{expr}: alpha changed: {n:?}");
    }
}

#[test]
fn lineat_reads_tiny_intervals_and_refuses_what_it_cannot_read() {
    // lineat's contract: no points, or x going back, is a rangecheck.
    for pts in ["[]", "[[0 0] [5 10] [3 4]]"] {
        assert_eq!(
            eval_at(
                "",
                &format!("{{ {pts} 2 lineat }} stopped pop $error /errorname get == clear"),
                0.0
            ),
            "/rangecheck"
        );
    }
    // A tiny interval is still an interval.
    let v = nums(&eval_at(
        "",
        "[[0 0] [0.0000000000001 10]] 0.00000000000005 lineat ==",
        0.0,
    ))[0];
    assert!((v - 5.0).abs() < 1e-6, "{v}");
}

/// `eval_at`'s printed arrays of numbers, one a line.
fn arrays(out: &str) -> Vec<Vec<f64>> {
    out.lines().map(nums).collect()
}

#[test]
fn a_stack_adds_up_in_every_frame() {
    // Two datasets, the second with parts below zero and at zero: as the
    // values move and the bar grows, the parts lie end to end from zero and
    // the ends are the sums of the parts on each side.
    let data = "/A [ [12 20 8] [5 0 7] ] def /B [ [3 -10 18] [-4 -6 0] ] def";
    for step in 0..=20 {
        let u = step as f64 / 20.0;
        for grow in [0.15, 0.6, 1.0] {
            let out = arrays(&eval_at(
                data,
                &format!("{u} A B between {{ dup == {grow} .stacked == }} forall"),
                0.0,
            ));
            for pair in out.chunks(2) {
                let (vals, ends) = (&pair[0], &pair[1]);
                let (mut up, mut down) = (0.0, 0.0);
                for (j, v) in vals.iter().enumerate() {
                    let side = if *v >= 0.0 { &mut up } else { &mut down };
                    assert!((ends[2 * j] - *side).abs() < 1e-9, "{vals:?} {ends:?}");
                    *side += v * grow;
                    assert!((ends[2 * j + 1] - *side).abs() < 1e-9, "{vals:?} {ends:?}");
                }
                let sum: f64 = vals.iter().sum();
                let far = |f: fn(f64, f64) -> f64| ends.iter().copied().fold(0.0, f);
                let net = far(f64::max) + far(f64::min);
                assert!((net - sum * grow).abs() < 1e-9, "{vals:?} {ends:?}");
            }
        }
    }
}

#[test]
fn bars_of_parts_are_where_the_data_says() {
    let load = |body: &str| {
        load(&format!(
            "<< /accent [1 0 0] /accent2 [0 1 0] /accent3 [0 0 1] >> usetheme /scene {{ {body} }} def"
        ))
    };
    let frame = "[ 20 20 160 80 ] [ 0 2 ] [ 0 50 ] plotframe";
    let opts = "/Values false /Gap 0 /Stagger 0 /Ease /linear";
    // A stack: red from 0 to 10, green to 30, blue to 40 of 50; rows from the
    // top, so value v is at row 100 - 80 v / 50. The gap comes off the inner
    // end of a part, so the outer one is true.
    let row = |v: f64| (100.0 - 80.0 * v / 50.0).round() as u32;
    let mut m = load(&format!(
        "{frame} [ [10 20 10] [0 40 0] ] << {opts} /Stack true /Grow 0 1 ramp >> bars"
    ));
    let f = m.render_at(1.0).unwrap();
    assert_eq!(channel_box(&f, 0), Some((20, row(10.0), 100, 100)));
    assert_eq!(channel_box(&f, 1), Some((20, row(40.0), 180, 100)));
    assert_eq!(channel_box(&f, 2).unwrap().1, row(40.0));
    // Half grown it is the same stack at half the height.
    let f = m.render_at(0.5).unwrap();
    assert_eq!(channel_box(&f, 0), Some((20, row(5.0), 100, 100)));
    assert_eq!(channel_box(&f, 2).unwrap().1, row(20.0));
    assert!(ink_at(&mut m, 0.0).is_none());
    // Side by side: each from the bottom to its own value, left to right.
    let mut m = load(&format!("{frame} [ [10 20 40] ] << {opts} >> bars"));
    let f = m.render_at(0.0).unwrap();
    let b: Vec<_> = (0..3).map(|c| channel_box(&f, c).unwrap()).collect();
    assert_eq!(
        b.iter().map(|b| (b.1, b.3)).collect::<Vec<_>>(),
        [(row(10.0), 100), (row(20.0), 100), (row(40.0), 100)]
    );
    assert!(b[0].2 <= b[1].0 && b[1].2 <= b[2].0, "{b:?}");
    // Below zero: from the zero line down, and rows the same way across it.
    let frame = "[ 20 20 160 80 ] [ -20 20 ] [ -20 20 ] plotframe";
    let mut m = load(&format!(
        "{frame} [ [10 -5 -10] ] << {opts} /Stack true >> bars"
    ));
    let f = m.render_at(0.0).unwrap();
    assert_eq!(channel_box(&f, 0), Some((20, 40, 180, 60)));
    assert_eq!(channel_box(&f, 1), Some((20, 60, 180, 70)));
    assert_eq!(channel_box(&f, 2).unwrap().3, 90);
    let mut m = load(&format!(
        "{frame} [ [10 -5 -10] ] << {opts} /Stack true >> hbars"
    ));
    let f = m.render_at(0.0).unwrap();
    assert_eq!(channel_box(&f, 0), Some((100, 20, 140, 100)));
    assert_eq!(channel_box(&f, 1), Some((80, 20, 100, 100)));
    assert_eq!(channel_box(&f, 2).unwrap().0, 40);
    // An axis that starts above zero cuts the stack; it does not move it.
    let frame = "[ 20 20 160 80 ] [ 0 1 ] [ 5 45 ] plotframe";
    let mut m = load(&format!(
        "{frame} [ [3 12 10] ] << {opts} /Stack true >> bars"
    ));
    let f = m.render_at(0.0).unwrap();
    assert_eq!(channel_box(&f, 0), None, "all of it is below the axis");
    assert_eq!(channel_box(&f, 1), Some((20, 80, 180, 100)));
    assert_eq!(channel_box(&f, 2).unwrap().1, 60);
}

#[test]
fn a_stacks_total_is_past_the_end_on_the_side_of_its_sign() {
    // Only the total is in the text colour; zero is at x = 100.
    let total = |parts: &str| {
        let mut m = load(&format!(
            "<< /fg [1 0 0] /accent [0 1 0] /accent2 [0 0 1] >> usetheme
             /scene {{ [ 20 20 160 80 ] [ -40 40 ] [ 0 1 ] plotframe
               [ {parts} ] << /Stack true /Values false /Total true /Size 12 >> hbars }} def"
        ));
        let f = m.render_at(0.0).unwrap();
        channel_box(&f, 0).unwrap()
    };
    let (up, down, net) = (total("[8 7]"), total("[-21 -6]"), total("[-8 15]"));
    assert!(up.0 >= 130, "past 15: {up:?}");
    assert!(down.2 <= 46, "past -27: {down:?}");
    // 7 is not where the bar ends, at 15: it is written as a sum, `= 7`.
    assert!(net.0 >= 130, "on the side above zero: {net:?}");
    assert!(
        net.2 - net.0 > total("[7]").2 - total("[7]").0 + 5,
        "{net:?}"
    );
    assert!(total("[-15 8]").2 <= 70, "a net below zero is on the left");
}

#[test]
fn a_parts_number_is_all_there_or_not_there() {
    // Red numbers on a black part, through every height near where they
    // start to fit: full strength, or none.
    let mut seen = [false; 2];
    for v in 10..60 {
        let mut m = load(&format!(
            "<< /bg [0 0 0] /fg [1 0 0] /accent [0 0 0] >> usetheme
             /scene {{ [ 20 20 160 80 ] [ 0 1 ] [ 0 200 ] plotframe
               [ [ {v} ] ] << /Stack true /Total false /Size 12 >> bars }} def"
        ));
        let f = m.render_at(0.0).unwrap();
        let red = f.premultiplied.chunks(4).map(|p| p[0]).max().unwrap();
        assert!(red == 0 || red > 230, "{v}: {red}");
        seen[(red > 0) as usize] = true;
    }
    assert_eq!(seen, [true; 2], "left out when small, drawn when large");
}

#[test]
fn numbers_stand_past_the_end_of_a_bar_whichever_way_the_axis_runs() {
    // The numbers are red, the parts green and blue. On a reversed axis the
    // bars run left (or down), and their numbers are still clear of them.
    for (frame, word) in [
        ("[ 60 20 120 80 ] [ 50 0 ] [ 0 1 ] plotframe", "hbars"),
        ("[ 60 20 120 80 ] [ 0 50 ] [ 0 1 ] plotframe", "hbars"),
        ("[ 60 20 120 80 ] [ 0 1 ] [ 50 0 ] plotframe", "bars"),
        ("[ 60 20 120 80 ] [ 0 1 ] [ 0 50 ] plotframe", "bars"),
    ] {
        let mut m = load(&format!(
            "<< /fg [1 0 0] /accent [0 1 0] /accent2 [0 0 1] >> usetheme
             /scene {{ {frame} [ [ 10 20 ] ] << /Stack true /Values false /Total true /Size 10 >> {word} }} def"
        ));
        let f = m.render_at(0.0).unwrap();
        let (n, a, b) = (
            channel_box(&f, 0).unwrap(),
            channel_box(&f, 1).unwrap(),
            channel_box(&f, 2).unwrap(),
        );
        for bar in [a, b] {
            assert!(
                n.2 <= bar.0 || n.0 >= bar.2 || n.3 <= bar.1 || n.1 >= bar.3,
                "{frame} {word}: number {n:?} on bar {bar:?}"
            );
        }
    }
    // A part on the far side of zero is not drawn where the axis has no zero.
    let mut m = load(
        "<< /accent2 [0 0 1] >> usetheme /scene { [ 20 60 160 50 ] [ 0 1 ] [ 5 45 ] plotframe
           [ [ 10 -4 ] ] << /Stack true /Values false >> bars } def",
    );
    assert_eq!(channel_box(&m.render_at(0.0).unwrap(), 2), None);
}

#[test]
fn names_of_parts_keep_their_order_when_parts_are_zero() {
    // Red, green, blue: top down in a waffle and in a stack below zero,
    // bottom up in a stack above it.
    let roles = "/Roles [ [1 0 0] [0 1 0] [0 0 1] ] /Parts [ (a) (b) (c) ] /Size 10";
    let tops = |body: &str| {
        let mut m = load(&format!(
            "<< /fg [0.2 0.2 0.2] >> usetheme /scene {{ [ 10 10 80 100 ] [ 0 1 ] [ -10 10 ] plotframe {body} }} def"
        ));
        let f = m.render_at(0.0).unwrap();
        [0, 1, 2].map(|c| channel_box(&f, c).unwrap().1)
    };
    let t = tops(&format!("[ 0 0 0 ] plotbox << {roles} >> waffle"));
    assert!(t[0] < t[1] && t[1] < t[2], "waffle: {t:?}");
    let t = tops(&format!("[ [ 0 0 0 ] ] << /Stack true {roles} >> bars"));
    assert!(t[0] > t[1] && t[1] > t[2], "above zero: {t:?}");
    let down = format!(
        "<< /fg [0.2 0.2 0.2] >> usetheme /scene {{ [ 10 10 80 100 ] [ 0 1 ] [ -10 0 ] plotframe
           [ [ 0 0 0 ] ] << /Stack true {roles} >> bars }} def"
    );
    let mut m = load(&down);
    let f = m.render_at(0.0).unwrap();
    let t = [0, 1, 2].map(|c| channel_box(&f, c).unwrap().1);
    assert!(
        t[0] < t[1] && t[1] < t[2],
        "zeros on an axis below zero: {t:?}"
    );
    let y = nums(&eval_at("", "[ 0 0 5 ] 2 -10 10 .spreaddown ==", 0.0));
    assert!(y[2] > y[0] && y[0] > y[1], "ties go downwards: {y:?}");
}

#[test]
fn numbers_side_by_side_change_smoothly_as_the_range_moves() {
    // The low end passing zero, and the top passing 99 and growing until the
    // numbers have gone: at no step does much of their ink come or go.
    for (range, gone) in [
        ("[ 0 1 /linear tween 10 -10 between 0 min 100 ]", false),
        ("[ 0 10 0 1 /linear tween 1.6 7 between exp ]", true),
    ] {
        let mut m = load(&format!(
            "/scene {{ [ 10 10 180 90 ] [ 0 8 ] {range} plotframe
               [ 8 {{ [ 0 0 0 0 ] }} repeat ] << >> bars }} def"
        ));
        let ink: Vec<f64> = (0..=100)
            .map(|i| {
                let f = m.render_at(f64::from(i) * 0.01).unwrap();
                f.premultiplied.iter().map(|&b| f64::from(b)).sum()
            })
            .collect();
        let empty = {
            let mut e = load("/scene { } def");
            let f = e.render_at(0.0).unwrap();
            f.premultiplied.iter().map(|&b| f64::from(b)).sum::<f64>()
        };
        let most = (ink[0] - empty).abs();
        assert!(most > 0.0, "{range}: numbers at the start");
        for w in ink.windows(2) {
            assert!(
                (w[1] - w[0]).abs() < most * 0.25,
                "{range}: {w:?} of {most}"
            );
        }
        assert_eq!((ink[100] - empty).abs() < 1.0, gone, "{range}");
    }
}

#[test]
fn a_fading_rulers_labels_keep_their_decimals() {
    // At 4.02 the ticks at the halves are still there, too faint to see; at
    // 4.11 they are gone. The whole numbers are written 0 1 2 3 4 at both.
    let most = |hi: f64, a: &str, b: &str| {
        let m = |options: &str| {
            pixels(
                &mut load(&format!(
                    "/scene {{ [ 20 40 160 40 ] [ 0 {hi} ] << /Fade true {options} >> ruler }} def"
                )),
                0.0,
            )
        };
        let (a, b) = (m(a), m(b));
        a.iter().zip(&b).map(|(x, y)| x.abs_diff(*y)).max().unwrap()
    };
    for hi in [4.02, 4.11] {
        assert!(most(hi, "", "/Decimals 0") < 8, "{hi}: no decimals");
        assert!(most(hi, "", "/Decimals 1") > 40, "{hi}: not one decimal");
    }
    // A tick that has a decimal is written with it.
    assert!(most(1.0, "", "/Decimals 0") > 40);
}

#[test]
fn a_waffles_names_leave_room_for_its_cells() {
    let mut m = load(
        "/scene { [ 100 ] [ 0 0 60 60 ] << /Roles [ [1 0 0] ] /Parts [ (every single day) ] >> waffle } def",
    );
    let f = m.render_at(0.0).unwrap();
    let b = channel_box(&f, 0).unwrap();
    assert!(b.0 == 0 && b.2 - b.0 >= 28, "half the box is cells: {b:?}");
}

#[test]
fn a_ruler_writes_the_decimals_its_ticks_have() {
    // 0 to 1 by 0.2 is not 0 0 0 1 1 1: the same picture as one decimal asked for.
    let mut a = load("/scene { [ 20 40 160 40 ] [ 0 1 ] << >> ruler } def");
    let mut b = load("/scene { [ 20 40 160 40 ] [ 0 1 ] << /Decimals 1 >> ruler } def");
    let mut c = load("/scene { [ 20 40 160 40 ] [ 0 1 ] << /Decimals 0 >> ruler } def");
    assert!(pixels(&mut a, 0.0) == pixels(&mut b, 0.0));
    assert!(pixels(&mut a, 0.0) != pixels(&mut c, 0.0));
}

#[test]
fn a_rulers_ticks_do_not_read_the_same_however_small_the_range() {
    let read = |range: &str, opts: &str| {
        let mut m = load(&format!(
            "/scene {{ [ 20 40 160 40 ] {range} << {opts} >> ruler }} def"
        ));
        m.set_text_check(true);
        m.render_at(0.0).unwrap();
        let text: Vec<String> = m.frame_text().into_iter().map(|t| t.text).collect();
        text.join(" ")
    };
    let tiny = "0 2e-8 4e-8 6e-8 8e-8 1e-7";
    assert_eq!(read("[0 1e-7]", ""), tiny);
    assert_eq!(read("[1e-7 0]", ""), tiny);
    assert_eq!(read("[0 1e-7]", "/Fade true"), tiny);
    assert_eq!(read("[0 1e-7]", "/Values [0 3e-8 1e-7]"), "0 3e-8 1e-7");
    assert_eq!(
        read("[1 1.0000001]", "/Ticks 2"),
        "1.00000000 1.00000005 1.00000010"
    );
    // Six decimals that are enough, or decimals that are given, stay.
    assert_eq!(read("[0 2e-6]", "/Ticks 2"), "0.000000 0.000001 0.000002");
    assert_eq!(read("[0 1e-7]", "/Ticks 1 /Decimals 2"), "0.00 0.00");
    assert_eq!(read("[3 4]", "/Values [3.14159265]"), "3.141593");
    // One value that needs more takes nothing from the others.
    let mixed = "/Values [1e-7 1.000003 1.000008 2]";
    assert_eq!(
        read("[0 2]", &format!("/Fade true {mixed}")),
        "1e-7 1.000003 1.000008 2"
    );
    assert_eq!(read("[0 2]", mixed), "1e-7 1.0000030 1.0000080 2.0000000");
    // Values that are given are written as they were, whatever the range.
    for hi in ["1.00000999", "1.00001001"] {
        let held = read(
            &format!("[1 {hi}]"),
            "/Fade true /Values [1.0000005 1.0000025]",
        );
        assert_eq!(
            held,
            read("[1 2]", "/Fade true /Values [1.0000005 1.0000025]"),
            "{hi}"
        );
    }
}

#[test]
fn a_rulers_ticks_cross_fade_while_its_range_moves() {
    // With /Fade each tick is as strong as `fadeticks` says for the range of
    // the moment, so one step of ticks gives way to the next.
    let mut partial = 0;
    for hi in [100, 130, 160, 190, 220] {
        let ticks = nums(&eval_at("", &format!("0 {hi} 5 fadeticks =="), 0.0));
        let mut m = load(&format!(
            "<< /line [1 0 0] /muted [0 0 1] /stroke 5 >> usetheme
             /scene {{ [ 20 40 160 40 ] [ 0 {hi} ] << /Fade true /Size 10 >> ruler }} def"
        ));
        let f = m.render_at(0.0).unwrap();
        for tick in ticks.chunks(2).filter(|t| t[0] > 0.0 && t[0] < hi as f64) {
            // The tick's middle, 5 below the line, which is 3 thick.
            let x = (20.0 + 160.0 * tick[0] / hi as f64) as u32;
            let red = (x - 1..=x + 1)
                .map(|x| f.premultiplied[((45 * f.width + x) * 4) as usize])
                .max()
                .unwrap();
            assert!(
                (red as f64 - 255.0 * tick[1]).abs() <= 3.0,
                "0..{hi}: tick {tick:?} drawn at {red}"
            );
            partial += (tick[1] > 0.1 && tick[1] < 0.9) as usize;
        }
    }
    assert!(partial > 0, "some tick is on its way in or out");
}

#[test]
fn bars_keep_the_callers_opacity_from_the_first_to_the_last() {
    let up = "[ 20 20 160 80 ] [ 0 4 ] [ 0 40 ] plotframe";
    let across = "[ 20 20 160 80 ] [ 0 40 ] [ 0 4 ] plotframe";
    let flat = "[ 30 30 30 30 ] <<";
    let parts = "[ [ 30 15 ] [ 30 15 ] [ 30 15 ] [ 30 15 ] ] <<";
    let stacked = "[ [ 15 15 ] [ 15 15 ] [ 15 15 ] [ 15 15 ] ] << /Stack true";
    // A pixel in the first bar and one in the last, clear of the numbers.
    let (columns, rows) = ([(28, 94), (148, 94)], [(22, 34), (22, 94)]);
    for (frame, data, word, spots) in [
        (up, flat, "bars", columns),
        (across, flat, "hbars", rows),
        (up, stacked, "bars", columns),
        (across, stacked, "hbars", rows),
        (up, parts, "bars", columns),
        (across, parts, "hbars", rows),
    ] {
        let at = |alpha: &str| {
            let mut m = load(&format!(
                "/scene {{ {alpha} setalpha {frame} {data} /Values true >> {word} }} def"
            ));
            pixels(&mut m, 0.0)
        };
        let (full, faded) = (at("1"), at("0.3"));
        let like = |i: usize| (f64::from(faded[i]) - 0.3 * f64::from(full[i])).abs() <= 5.0;
        for (x, y) in spots {
            let i = 4 * (y * 200 + x);
            assert!(
                full[i..i + 3].iter().any(|&c| c > 40),
                "{data} {word}: a bar at {x} {y}"
            );
            assert!(
                (i..i + 3).all(like),
                "{data} {word}: the bar at {x} {y} is {:?} of {:?}",
                &faded[i..i + 3],
                &full[i..i + 3]
            );
        }
        // A stack's numbers lie on its parts; the others' stand clear, so the
        // whole picture is the opaque one at 0.3 (a few levels off where two
        // digits touch).
        if data != stacked {
            let off = (0..full.len()).filter(|i| i % 4 != 3 && !like(*i)).count();
            assert_eq!(off, 0, "{data} {word}: the numbers keep it too");
        }
    }
}

#[test]
fn library_words_draw_at_the_callers_opacity_and_leave_it_alone() {
    // (setup, words): each paints something at 1, nothing at 0, and the
    // opacity after it is the one before it.
    const FRAME: &str = "[ 40 30 120 60 ] [ 0 4 ] [ 0 40 ] plotframe";
    const LINE: &str = "[ [ 0 5 ] [ 1 20 ] [ 4 33 ] ]";
    const CODE: &str = "/code (let a = 1;\nlet b = 2;) /rust codetokens def
        /rows (let a = 1;) (let c = 1;) /rust diffrows def";
    let mut rows: Vec<(String, String)> = [
        ("", "FRAME << /XLabel (x) /YLabel (y) >> plotaxes"),
        ("", "FRAME << /XNames [ (a) (b) ] /YLabel (y) /YLabelAt /top /Fade true >> plotaxes"),
        ("", "FRAME [ 10 20 30 ] << >> bars"),
        ("", "FRAME [ 10 20 30 ] << /Grow 0.5 >> bars"),
        ("", "[ 40 30 120 60 ] [ 0 40 ] [ 0 3 ] plotframe [ 10 20 30 ] << /Names [ (a) (b) (c) ] >> hbars"),
        ("", "FRAME [ [ 5 10 ] [ 10 5 ] ] << /Stack true /Parts [ (a) (b) ] >> bars"),
        ("", "[ 30 20 ] [ 20 20 160 80 ] << /Parts [ (a) (b) ] >> waffle"),
        ("", "[ 20 40 160 40 ] [ 0 10 ] << /Minor 2 >> ruler"),
        ("", "[ 3 2 1 ] [ 20 20 160 80 ] << /Center (a) >> donut"),
        ("", "FRAME << /Y 20 /Label (x) >> plotrule"),
        ("", "FRAME << /X 2 /Label (x) >> plotrule"),
        ("", "FRAME 2 20 << /Label (x) >> plotmark"),
        ("", "FRAME [ LINE [ [ 0 5 ] [ 4 32 ] ] ] [ (one) (two) ] << >> serieslabels"),
        ("", "FRAME LINE 2 << /XDecimals 0 >> tracer"),
        ("", "[ 1 4 2 5 ] [ 20 20 160 80 ] << >> sparkline"),
        ("", "[ 1 4 2 -5 3 ] [ 20 20 160 80 ] << >> horizon"),
        ("", "[ [ 1 2 ] [ 3 4 ] ] [ 20 20 160 80 ] << >> heatmap"),
        ("", "[ [ 1 2 ] [ 3 4 ] ] [ 20 20 160 80 ] << /Draw 0.5 >> heatmap"),
        ("", "60 [ 20 20 160 80 ] << /Unit (%) /Label (x) >> dial"),
        ("", "100 60 20 /good statuslight"),
        ("", "0.9 setgray [ (HO) ] [ 20 20 160 80 ] << /Outline 0.05 >> textflow 0 get showline"),
        (
            "",
            "0.9 setgray [ (HO) ] [ 20 20 160 80 ] << /Fill 0.4 /Turn 90 /Track 0.1 >> textflow 0 get showline",
        ),
        ("", "[ 20 20 160 80 ] << /Title (x) /Status /good >> panel pop"),
        ("", "60 [ 20 20 160 80 ] << /Title (x) /Delta 3 /Spark [ 1 2 3 2 ] >> stattile"),
        ("CODE", "code [ 20 20 160 80 ] << /Title (a.rs) /Numbers true /Focus [ 1 ] /Reveal 0.8 >> codeblock"),
        ("CODE", "rows [ 20 20 160 80 ] << /Title (a.rs) >> 0.5 codediff"),
        ("", "[ 60 40 40 30 ] 0.6 spotlight"),
        ("", "[ 60 40 40 30 ] << /Amount 0.6 /Feather 8 >> spotlight"),
        ("", "[ [ -1 2 (hello) ] ] [ 20 20 160 80 ] << >> captions"),
        ("", "[ [/pair (Role) (Name)] ] << /Size 12 /Gutter 40 /Fade 0 >> 73 creditsat"),
        ("", "[ [/proc { 1 0 0 setrgbcolor -5 -5 10 10 rectfill } 20] ] << /Fade 0 >> 70 creditsat"),
        ("/m << >> pachinkonew def", "100 60 0 m /Skin get /nail get exec"),
        (
            "/m << /Pockets [ << /Cup [ 100 60 ] /Role /win /Pay 1 >> ] >> pachinkonew def",
            "m m /Skin get /pockets get exec",
        ),
        (
            "/m << >> pachinkonew def m /World << /Balls [ [ 100 60 500 0 1 false ] ] >> put m /Flights [ [ 60 60 0 ] ] put",
            "m m /Skin get /balls get exec",
        ),
    ]
    .iter()
    .map(|(setup, words)| {
        let words = words.replace("FRAME", FRAME).replace("LINE", LINE);
        (setup.replace("CODE", CODE), words)
    })
    .collect();
    let names = eval_at("", "emojinames { =only ( ) print } forall", 0.0);
    assert!(names.split_whitespace().count() >= 12, "{names}");
    for name in names.split_whitespace() {
        rows.push((
            String::new(),
            format!("/title 40 face 60 40 moveto /{name} emoji"),
        ));
    }
    let mut wrong = Vec::new();
    for (setup, words) in rows {
        let at = |before: &str, words: &str, after: &str| {
            let mut m = load(&format!(
                "{setup} /scene {{ 0.35 0.5 0.2 setrgbcolor 0 0 width height rectfill
                   {before} {words} {after} }} def"
            ));
            m.take_output();
            let f = m
                .render_at(0.0)
                .unwrap_or_else(|e| panic!("{words}: {e}"))
                .premultiplied
                .to_vec();
            (f, m.take_output())
        };
        let (bare, _) = at("", "", "");
        let differs = |f: &[u8]| f.iter().zip(&bare).any(|(a, b)| a.abs_diff(*b) > 1);
        assert!(
            differs(&at("", &words, "").0),
            "{words} draws nothing at all"
        );
        let (none, left) = at("0 setalpha", &words, "currentalpha 0 eq ==");
        if differs(&none) {
            wrong.push(format!("paints at 0: {words}"));
        }
        let (_, left_part) = at(
            "0.3 setalpha",
            &words,
            "currentalpha 0.3 sub abs 1e-6 lt ==",
        );
        if left.trim() != "true" || left_part.trim() != "true" {
            wrong.push(format!("changes the opacity: {words}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_waffle_fades_as_one_picture_and_no_cell_jumps_when_it_is_full() {
    // One cell, 20 to 80, its backing red and its fill blue.
    let frame = |before: &str, options: &str| {
        let mut m = load(&format!(
            "/scene {{ {before} [ 1 ] [ 20 20 60 60 ] << /Cells 1 /Gap 0 /Role [0 0 1]
               /Empty [1 0 0] /Stagger 0 /Ease /linear {options} >> waffle }} def"
        ));
        pixels(&mut m, 0.0)
    };
    let middle = |f: &[u8]| {
        let at = 4 * (50 * 200 + 50);
        f[at..at + 4].to_vec()
    };
    let ground = pixels(&mut load("/scene { } def"), 0.0);
    let half = "0.5 setalpha";
    let multiply = "0.6 0.8 0.7 setrgbcolor 0 0 100 100 rectfill /Multiply setblendmode";
    for shape in ["/square", "/disc"] {
        // The middle is the fill's colour alone, as the cell fills and once it has.
        for before in [half, multiply] {
            let [a, b] = ["0.999", "1"]
                .map(|u| middle(&frame(before, &format!("/Shape {shape} /Grow {u}"))));
            assert_eq!(a, b, "{shape} {before}: just before full, and full");
        }
        // Half there, the whole frame is halfway from the ground to the frame
        // drawn in full; /back-out passes its full size and comes back.
        for grow in [
            "/Grow 0.1",
            "/Grow 0.5",
            "/Grow 0.999",
            "/Grow 1",
            "/Ease /back-out /Grow 0.4",
            "/Ease /back-out /Grow 0.7",
        ] {
            let options = format!("/Shape {shape} {grow}");
            let (full, faded) = (frame("", &options), frame(half, &options));
            for (i, (&f, &g)) in full.iter().zip(&ground).enumerate() {
                let want = (f64::from(f) + f64::from(g)) / 2.0;
                let got = f64::from(faded[i]);
                assert!(
                    (got - want).abs() <= 2.0,
                    "{options}: byte {i} is {got}, not {want}"
                );
            }
        }
    }
    // Nor at the edges, where a box off the pixels' grid leaves a trace of the
    // backing: the last step is like the one before it, over the whole frame.
    for shape in ["/square", "/disc"] {
        for alpha in ["0.5", "1"] {
            let [a, b, c] = ["0.998", "0.999", "1"].map(|u| {
                let mut m = load(&format!(
                    "/scene {{ {alpha} setalpha [ 1 ] [ 20.3 20.6 79.5 79.5 ] << /Cells 1 /Gap 0
                       /Shape {shape} /Role [0 0 1] /Empty [1 0 0] /Stagger 0 /Ease /linear
                       /Grow {u} >> waffle }} def"
                ));
                pixels(&mut m, 0.0)
            });
            let step = |x: &[u8], y: &[u8]| x.iter().zip(y).map(|(p, q)| p.abs_diff(*q)).max();
            let (before, last) = (step(&a, &b).unwrap(), step(&b, &c).unwrap());
            assert!(
                last <= before + 4,
                "{shape} at {alpha}: the last step is {last}, the one before it {before}"
            );
        }
    }
    // Cells under two pixels wide have their whole backing until they grow.
    let tiny = |options: &str| {
        let mut m = load(&format!(
            "/scene {{ [ 0 ] [ 20 20 20 20 ] << /Cells 400 /Cols 20 /Gap 0 /Empty [1 0 0] {options} >> waffle }} def"
        ));
        pixels(&mut m, 0.0)[4 * (90 * 200 + 30)]
    };
    assert_eq!(tiny(""), 255);
    // The caller's opacity and blend mode are as they were.
    let after = eval_at(
        "",
        "0.5 setalpha /Multiply setblendmode [ 1 ] [ 20 20 60 60 ] << >> waffle currentalpha == currentblendmode ==",
        0.0,
    );
    assert_eq!(after.trim(), "0.5\n/Multiply");
}

#[test]
fn a_waffle_has_the_right_cells_at_every_moment() {
    // Shares of a moving dataset: always all the cells, each value within
    // one of its exact share.
    let data = "/A [ 48 27 0 25 ] def /B [ 10.4 33.3 41 15.3 ] def";
    for step in 0..=60 {
        let u = step as f64 / 60.0;
        let out = arrays(&eval_at(
            data,
            &format!(
                "{u} A B between dup == dup 0 exch {{ add }} forall 60 div 60 exch .cellcounts =="
            ),
            0.0,
        ));
        let sum: f64 = out[0].iter().sum();
        assert_eq!(out[1][3], 60.0, "all of them: {out:?}");
        let mut last = 0.0;
        for (v, c) in out[0].iter().zip(&out[1]) {
            assert!(((c - last) - v / sum * 60.0).abs() < 1.0, "{out:?}");
            last = *c;
        }
    }
    // One cell to a value of 1, and to /Each; whole numbers are exact.
    let cells = |e: &str| eval_at("", e, 0.0);
    assert_eq!(cells("[ 3 0 4 ] 12 1 .cellcounts =="), "[3 3 7]");
    assert_eq!(cells("[ 150 50 ] 12 50 .cellcounts =="), "[3 4]");
    assert_eq!(cells("[ 0 0 ] 12 0 .cellcounts =="), "[0 0]");
    // As drawn: 5 of 20 cells red, the rest the empty colour, and as many
    // cells in all while they are filled in.
    let mut m = load(
        "/scene { [ 5 ] [ 0 0 100 80 ] << /Cells 20 /Cols 5 /Gap 0 /Roles [ [1 0 0] ] /Empty [0 0 1]
           /Grow 0 1 ramp >> waffle } def",
    );
    let count = |f: &Frame, ch: usize| {
        f.premultiplied
            .chunks(4)
            .filter(|p| p[ch] > 200 && (0..3).all(|c| c == ch || p[c] < 40))
            .count()
    };
    let f = m.render_at(1.0).unwrap();
    assert_eq!((count(&f, 0), count(&f, 2)), (2000, 6000));
    assert_eq!(channel_box(&f, 0), Some((0, 40, 100, 60)), "the first row");
    let f = m.render_at(0.5).unwrap();
    let (r, b) = (count(&f, 0), count(&f, 2));
    assert!(r > 0 && r < 2000 && b > 6000, "{r} {b}");
    // Flags: a cell each, in their order.
    let mut m = load(
        "/scene { [ false true true false ] [ 0 0 80 20 ] << /Gap 0 /Roles [ [1 0 0] ] /Empty [0 0 1] >> waffle } def",
    );
    let f = m.render_at(0.0).unwrap();
    assert_eq!((count(&f, 0), count(&f, 2)), (800, 800));
    assert_eq!(channel_box(&f, 0), Some((20, 100, 60, 120)));
}

#[test]
fn a_ruler_puts_its_ticks_at_its_values_and_leaves_the_plot_frame_alone() {
    let mut m = load(
        "<< /line [1 0 0] /muted [0 0 1] /stroke 2 >> usetheme
         /scene { [ 20 40 160 40 ] [ 0 10 ] << /Values [ 5 ] /Decimals 0 /Size 10 >> ruler } def",
    );
    let f = m.render_at(0.0).unwrap();
    let (x0, y0, x1, _) = channel_box(&f, 0).unwrap();
    assert_eq!(
        (x0, y0, x1),
        (20, 40, 180),
        "the line is the box's top edge"
    );
    let n = channel_box(&f, 2).unwrap();
    assert!(
        ((n.0 + n.2) as f64 / 2.0 - 100.0).abs() <= 1.0,
        "5 is half-way: {n:?}"
    );
    assert!(n.3 <= 80, "in the box: {n:?}");
    let before = "[ 20 20 160 80 ] [ 0 10 ] [ 0 50 ] plotframe";
    assert_eq!(
        eval_at(
            "",
            &format!(
                "{before} [ 0 0 90 9 ] [ 3 4 ] << /Vertical true /Minor 2 >> ruler 5 25 plotpoint == =="
            ),
            0.0
        ),
        "60.0\n100.0"
    );
    // The box of a range of the data, whichever way round it is given.
    for ranges in ["[2 5] [25 50]", "[5 2] [50 25]"] {
        assert_eq!(
            nums(&eval_at(
                "",
                &format!("{before} {ranges} plotregion =="),
                0.0
            )),
            [52.0, 60.0, 48.0, 40.0]
        );
    }
}

#[test]
fn charts_of_parts_and_cells_take_what_is_empty_and_refuse_what_is_wrong() {
    let ok = [
        "[[]] << >> bars",
        "[[] []] << /Stack true /Parts [(a)] >> bars",
        "[[] [1 2]] << /Stack true /Parts [(a) (b) (c)] >> bars",
        "[[0 0]] << /Stack true >> hbars",
        "[[5]] << /Stack true /Names [(a)] >> hbars",
        "[[1 2] [3]] << /Parts [(a) (b)] >> hbars",
        "[[-1 -2]] << /Stack true /Count true /Grow 0.4 >> bars",
        "[] plotbox << >> waffle",
        "[0 0] plotbox << /Share true /Parts [(a) (b) (rest)] >> waffle",
        "[1] plotbox << /Share true /Shape /disc /Grow 0.3 >> waffle",
        "[true] plotbox << >> waffle",
        "plotbox [10 0] << /Minor 4 >> ruler",
        "plotbox [0 1] << /Values [] /Minor 4 >> ruler",
        "plotbox [0 137] << /Fade true /Minor 4 >> ruler",
        "[] << /Stack true /Parts [(a)] >> bars",
        "[1 2] << /Stack false /Parts [] >> hbars",
        "plotbox [0 1] << /Values [ 0.5 0.5 ] /Minor 4 >> ruler",
    ];
    for expr in ok {
        let mut m = load(&format!("/scene {{ {PLOT} {expr} }} def"));
        m.render_at(0.0).unwrap_or_else(|e| panic!("{expr}: {e}"));
    }
    let wrong = [
        ("[[1 2] 3] << >> bars", "/typecheck"),
        ("[[1 (a)]] << /Stack true >> hbars", "/typecheck"),
        ("[1 2] << /Stack true >> bars", "/typecheck"),
        ("[1 2] << /Parts [(a) (b)] >> hbars", "/typecheck"),
        ("[[1 2]] << /Parts [ 7 ] >> bars", "/typecheck"),
        ("[[1 2]] << /Names [ 7 ] >> hbars", "/typecheck"),
        ("[60 50] plotbox << >> waffle", "/rangecheck"),
        ("[3 -1] plotbox << >> waffle", "/rangecheck"),
        ("[3] plotbox << /Each 0 >> waffle", "/rangecheck"),
        ("[3] plotbox << /Cells 0 >> waffle", "/rangecheck"),
        (
            "[3] plotbox << /Parts [(a) (b) (c)] >> waffle",
            "/rangecheck",
        ),
        ("[true 3] plotbox << >> waffle", "/typecheck"),
        ("plotbox [4 4] << >> ruler", "/rangecheck"),
        ("[0 0 50] [0 1] << >> ruler", "/rangecheck"),
        ("plotbox [0] << >> ruler", "/rangecheck"),
        ("plotbox 7 << >> ruler", "/typecheck"),
        ("[37] [0 0 50] << >> waffle", "/rangecheck"),
        ("plotbox [37] << >> waffle", "/rangecheck"),
        ("[37] plotbox << /Shape /circle >> waffle", "/rangecheck"),
        ("[0] [0 1] plotregion", "/rangecheck"),
        ("[0 (a)] [0 1] plotregion", "/typecheck"),
        ("plotbox [0 1] << /Prefix 7 >> ruler", "/typecheck"),
        // Found only as the marks are drawn, inside the word's gsave (#824).
        ("[1] plotbox << /Roles [[0 1 (a)]] >> waffle", "/typecheck"),
        ("[[1 2]] << /Roles [[0 1 (a)]] >> bars", "/typecheck"),
    ];
    for (expr, error) in wrong {
        let out = eval_at(
            "",
            &format!(
                "{PLOT} 0.2 setalpha /open {{ countdictstack =only ( ) print .motiondepth == }} def
                 open {{ {expr} }} stopped == open currentalpha == $error /errorname get == clear"
            ),
            0.0,
        );
        let l: Vec<&str> = out.lines().collect();
        assert_eq!(l[1], "true", "{expr}: {out}");
        assert_eq!(
            l[0], l[2],
            "{expr}: dictionaries or gsaves left open: {out}"
        );
        assert!(
            (l[3].parse::<f64>().unwrap() - 0.2).abs() < 1e-6,
            "{expr}: {out}"
        );
        assert_eq!(l[4], error, "{expr}");
    }
}

#[test]
fn a_y_title_can_stand_level_above_the_axis() {
    let at = |opt: &str| {
        let mut m = load(&format!(
            "<< /muted [1 0 0] >> usetheme /scene {{ [ 60 20 120 60 ] [0 1] [0 1] plotframe
               << /YTicks 0 /XTicks 0 /YValues [] /YLabel (wide) /Size 8 {opt} >> plotaxes }} def"
        ));
        let f = m.render_at(0.0).unwrap();
        channel_box(&f, 0).unwrap()
    };
    let (side, top) = (at(""), at("/YLabelAt /top"));
    assert!(side.2 < 60 && side.3 - side.1 > side.2 - side.0, "{side:?}");
    assert!(top.0 >= 59 && top.3 <= 40, "above the frame: {top:?}");
    assert!(top.2 - top.0 > top.3 - top.1, "level: {top:?}");
}

#[test]
fn too_many_names_for_the_range_close_up_inside_it() {
    // Too many names for the range: the gap shrinks evenly, inside it.
    let n = nums(&eval_at("", "[ 0 1 2 3 ] 10 0 20 .spread ==", 0.0));
    for (got, want) in n.iter().zip([0.0, 20.0 / 3.0, 40.0 / 3.0, 20.0]) {
        assert!((got - want).abs() < 1e-9, "{n:?}");
    }
}

#[test]
fn a_line_of_one_point_drawn_up_to_x_is_complete_once_x_reaches_it() {
    let p = |x: &str| {
        nums(&eval_at(
            "",
            &format!("{PLOT} [[4 50]] << /X {x} >> .lineend == pop"),
            0.0,
        ))[0]
    };
    assert_eq!((p("3"), p("4"), p("10")), (0.0, 1.0, 1.0));
    let mut m = load(&format!(
        "/scene {{ {PLOT} [[[4 50]]] [(a)] << /X 10 /Roles [[1 0 0]] /Size 12 >> serieslabels }} def"
    ));
    let f = m.render_at(0.0).unwrap();
    assert!(channel_box(&f, 0).is_some(), "its name is shown");
}

#[test]
fn a_band_of_a_stroke_is_revealed_for_persistent_painting() {
    let mut m = load(
        "/scene { newpath 20 60 moveto 180 60 lineto 0.25 0.5 30 { 1 1 1 setrgbcolor 0 0 200 120 rectfill } revealband } def",
    );
    assert_eq!(
        ink_at(&mut m, 0.0).map(|b| (b.0, b.1, b.2, b.3)),
        Some((60, 45, 100, 75))
    );
}

// --- pkfigure ------------------------------------------------------------

#[test]
fn a_dance_step_hops_higher_when_louder_and_grins_on_a_big_kick() {
    let pose = |loud: f64, since: f64| {
        eval_at(
            "",
            &format!(
                "<< /Beat 4 /Since {since} /Length 0.5 /Loud {loud} >> dancepose \
                 dup /Hop get == /Eyes get =="
            ),
            0.0,
        )
    };
    let quiet = pose(0.2, 0.19);
    let loud = pose(1.0, 0.19);
    assert!(nums(&loud)[0] > nums(&quiet)[0] * 1.5, "{quiet} / {loud}");
    assert!(loud.contains("grin"), "{loud}");
    assert!(quiet.contains("open"), "{quiet}");
    // On the beat itself and once landed, the feet are on the ground.
    assert_eq!(nums(&pose(1.0, 0.0))[0], 0.0);
    assert_eq!(nums(&pose(1.0, 0.49))[0], 0.0);
}

#[test]
fn a_spring_starts_at_one_and_dies_away_and_poses_blend() {
    let v = nums(&eval_at(
        "",
        "0 1.7 4.5 spring == -1 1.7 4.5 spring == 3 1.7 4.5 spring abs 0.01 lt ==",
        0.0,
    ));
    assert_eq!(&v[..2], &[1.0, 0.0]);
    let out = eval_at(
        "",
        "restpose << /Beat 0 /Since 0.1 /Length 0.5 /Loud 0.2 >> dancepose 0.5 blendpose \
         dup /ArmR get == /Eyes get ==",
        0.0,
    );
    // Halfway: arms between hanging (14) and the first move's (up), the eyes the dance's.
    assert!(nums(&out)[0] > 14.0 && nums(&out)[0] < 149.0, "{out}");
    assert!(out.contains("open"), "{out}");
}

#[test]
fn squashed_keeps_the_feet_on_the_ground_and_leaves_no_dictionary_open() {
    // A point on the ground stays put under any squash; the proc sees the caller's dictionaries.
    let out = eval_at(
        "/mine 7 def",
        "0 0.7 0.2 { 0 0 transform exch round cvi == round cvi == mine == } squashed \
         0 0 transform exch round cvi == round cvi ==",
        0.0,
    );
    let v = nums(&out);
    assert_eq!(v[2], 7.0, "{out}");
    assert_eq!((v[0], v[1]), (v[3], v[4]), "{out}");
}

// --- emoji -----------------------------------------------------------------

#[test]
fn emoji_text_measures_the_emoji_as_one_letter_wide() {
    let font = "/Helvetica findfont 20 scalefont setfont";
    let out = eval_at(
        "",
        &format!(
            "{font} (a:heart:b) emojitextwidth (a) stringwidth pop emojiwidth add (b) stringwidth pop add sub abs ="
        ),
        0.0,
    );
    assert!(out.parse::<f64>().unwrap() < 1e-6, "{out}");
    // A clock time and an unknown name are plain text.
    let out = eval_at(
        "",
        &format!(
            "{font} (9:41 :nope: x:) emojitextwidth (9:41 :nope: x:) stringwidth pop sub abs ="
        ),
        0.0,
    );
    assert!(out.parse::<f64>().unwrap() < 1e-6, "{out}");
    // An emoji is 1.2 times the font's size.
    let out = eval_at("", &format!("{font} emojiwidth ="), 0.0);
    assert!((out.parse::<f64>().unwrap() - 24.0).abs() < 1e-6, "{out}");
}

#[test]
fn emojilines_wrap_with_emoji_counted_at_their_width() {
    // Plain text wraps as wraplines does; a token counts as the emoji, not as its seven letters.
    let out = eval_at(
        "",
        "/Helvetica findfont 20 scalefont setfont
         (one two three four five) 120 emojilines length =
         (one two three four five) 120 wraplines length =
         (:laugh::laugh::laugh::laugh:) 100 emojilines length =
         (:laugh::laugh::laugh::laugh:) 100 wraplines length =",
        0.0,
    );
    let n: Vec<&str> = out.lines().collect();
    assert_eq!(n[0], n[1], "{out}");
    // 4 emoji of 24 units fit a 100-unit width as one unbroken word
    assert_eq!(n[2], "1", "{out}");
    assert_eq!(n[3], "1", "{out}");
}

const EMOJI_NAMES: [&str; 12] = [
    "smile", "laugh", "wink", "sad", "cool", "heart", "thumbsup", "party", "fire", "check",
    "rocket", "eyes",
];

#[test]
fn every_emoji_is_drawn_inside_its_square() {
    // emojinames lists what is drawn, in this order.
    let listed = eval_at("", "emojinames { == } forall", 0.0);
    assert_eq!(
        listed.split_whitespace().collect::<Vec<_>>(),
        EMOJI_NAMES
            .iter()
            .map(|n| format!("/{n}"))
            .collect::<Vec<_>>()
    );
    for name in EMOJI_NAMES {
        let mut m = load(&format!("/scene {{ /{name} 100 60 40 emojiat }} def"));
        let (x0, y0, x1, y1, n) =
            ink_at(&mut m, 0.0).unwrap_or_else(|| panic!("/{name} drew nothing"));
        // 40 across, centred on 100,60 (pixel rows count from the top of a 120 high canvas)
        assert!(
            x0 >= 79 && x1 <= 121 && y0 >= 39 && y1 <= 81,
            "/{name} left its square: {x0},{y0}..{x1},{y1}"
        );
        assert!(n > 150, "/{name} is nearly empty ({n} pixels)");
    }
}

#[test]
fn an_inline_emoji_sits_on_the_baseline_and_moves_the_point_on() {
    // 40 point font, baseline at y = 40: the emoji spans from just under it to the cap line
    let mut m = load(
        "/scene { /Helvetica findfont 40 scalefont setfont 20 40 moveto /heart emoji
                 currentpoint 40 sub exch 20 sub emojiwidth sub abs exch abs add = }
         def",
    );
    let out = {
        m.take_output();
        m.render_at(0.0).unwrap();
        m.take_output()
    };
    assert!(out.trim().parse::<f64>().unwrap() < 1e-6, "{out}");
    let (x0, y0, x1, y1, _) = ink_at(&mut m, 0.0).expect("it drew");
    // pixel rows from the top of the 120 high canvas: y = 40 is row 80
    assert!(x0 >= 20 && x1 <= 20 + 48, "x {x0}..{x1}");
    assert!(y1 <= 80 + 10 && y0 >= 80 - 40 - 6, "y {y0}..{y1}");
}

#[test]
fn an_unknown_emoji_is_a_range_error_not_a_blank() {
    let mut m = load("/scene { /nosuch 10 10 20 emojiat } def");
    let e = m.render_at(0.0).expect_err("an error").to_string();
    assert!(e.contains("rangecheck") || e.contains("emojiat"), "{e}");
}

// --- pkpixel -------------------------------------------------------------

#[test]
fn a_pixel_font_gives_the_columns_of_a_character_and_a_line() {
    // 'I' in the 7-row font is a top bar, a stem and a bottom bar, three columns wide;
    // bit r of a column is the dot in row r, counting from the top.
    let out = eval_at("", "7 pixelfont 73 pixelcols { == } forall", 0.0);
    assert_eq!(nums(&out), vec![65.0, 127.0, 65.0], "{out}");
    // A line is its characters side by side with one blank column between, none after.
    let out = eval_at(
        "",
        "7 pixelfont (II) pixeltext dup length == { == } forall",
        0.0,
    );
    assert_eq!(
        nums(&out),
        vec![7.0, 65.0, 127.0, 65.0, 0.0, 65.0, 127.0, 65.0],
        "{out}"
    );
    let out = eval_at("", "7 pixelfont () pixeltext length ==", 0.0);
    assert_eq!(nums(&out), vec![0.0], "{out}");
}

#[test]
fn a_pixel_font_falls_back_and_the_nine_row_font_has_descenders() {
    let widths = |font: &str, code: u32| {
        let out = eval_at(
            "",
            &format!("{font} pixelfont {code} pixelcols {{ == }} forall"),
            0.0,
        );
        nums(&out)
    };
    // The 5-row font has no lower case: 'a' is 'A', and an unknown character is '?'.
    assert_eq!(widths("5", 97), widths("5", 65));
    assert_eq!(widths("7", 1), widths("7", 63));
    assert_ne!(widths("7", 97), widths("7", 65));
    // The 9-row 'g' hangs below the baseline: a dot in row 7 or 8 (a bit of 128 or 256).
    let low = |v: Vec<f64>| v.iter().any(|m| (*m as u32) & 0x180 != 0);
    assert!(!low(widths("7", 103)));
    assert!(low(widths("9", 103)));
}

/// The name pkpixel gives the face that PSCat's `lib/fonts/{file}.ps` defines
/// first: the tests read names from pkpixel's table, so a rename is one line.
fn face(file: &str) -> String {
    let path = format!("lib/fonts/{file}.ps");
    psanim::pixel_faces()
        .into_iter()
        .find(|(_, f)| *f == path)
        .map(|(n, _)| format!("/{n}"))
        .unwrap_or_else(|| panic!("no face for {path} in pkpixel's table"))
}

/// The columns a glyph's rows (top first, '#' lit) make, padded to `width`.
fn columns_of(rows: &[String], width: usize) -> Vec<u64> {
    (0..width)
        .map(|c| {
            rows.iter()
                .enumerate()
                .filter(|(_, r)| r.as_bytes().get(c) == Some(&b'#'))
                .map(|(i, _)| 1u64 << i)
                .sum()
        })
        .collect()
}

#[test]
fn every_glyph_of_every_pixel_face_converts_to_its_bitmap() {
    let faces = psanim::pixel_faces();
    assert_eq!(faces.len(), 7, "pkpixel's table: {faces:?}");
    for (name, _) in &faces {
        // For each printable code: the face's rows (through its Encoding), then
        // the columns pixelfont made; the face's cell when it is monospaced.
        let out = eval_at(
            &format!("/F /{name} pixelface def /P /{name} pixelfont def"),
            "F /Proportional known { F /Proportional get } { false } ifelse
             { (cell 0\n) print } { (cell ) print F /Cell get 1 sub == } ifelse
             32 1 126 { /cd exch def
               (R) print F /Bitmaps get F /Encoding get cd get get { (|) print print } forall (\n) print
               (C) print P cd pixelcols { ( ) print 20 string cvs print } forall (\n) print
             } for",
            0.0,
        );
        let mut lines = out.lines();
        let cell: usize = lines
            .next()
            .and_then(|l| l.strip_prefix("cell "))
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or_else(|| panic!("/{name}: {out}"));
        let mut code = 32;
        while let (Some(r), Some(c)) = (lines.next(), lines.next()) {
            let rows: Vec<String> = r
                .strip_prefix('R')
                .unwrap()
                .split('|')
                .skip(1)
                .map(String::from)
                .collect();
            let got: Vec<u64> = c
                .strip_prefix('C')
                .unwrap()
                .split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect();
            let natural = rows.first().map_or(1, |r| r.len().max(1));
            let width = if cell > 0 { natural.max(cell) } else { natural };
            assert_eq!(
                got,
                columns_of(&rows, width),
                "/{name} code {code}: rows {rows:?}"
            );
            if code == 32 {
                // the space: blank, and as wide as the face says
                assert!(
                    got.iter().all(|m| *m == 0) && !got.is_empty(),
                    "/{name} space {got:?}"
                );
                if cell > 0 {
                    assert_eq!(
                        got.len(),
                        cell,
                        "/{name}: a monospaced space fills the cell"
                    );
                }
            }
            code += 1;
        }
        assert_eq!(code, 127, "/{name}: every printable code");
    }
}

#[test]
fn a_pscat_pixel_face_gives_its_bitmaps_as_columns() {
    let (diode7, diode5) = (face("diode7"), face("diode5"));
    let (phosphor, pinpoint) = (face("phosphor"), face("pinpoint"));
    // Diode7's A: a crossbar on row 4 (pkpixel's is on row 3), five lamps wide.
    let out = eval_at(
        "",
        &format!("{diode7} pixelfont 65 pixelcols {{ == }} forall"),
        0.0,
    );
    assert_eq!(nums(&out), vec![126.0, 17.0, 17.0, 17.0, 126.0], "{out}");
    let out = eval_at("", "7 pixelfont 65 pixelcols { == } forall", 0.0);
    assert_eq!(nums(&out), vec![126.0, 9.0, 9.0, 9.0, 126.0], "{out}");
    // Heights by /Rows.
    let out = eval_at(
        "",
        &format!(
            "[{phosphor} {pinpoint} {diode7} {diode5}] {{ pixelfont /Rows get == }} forall 9 pixelfont /Rows get =="
        ),
        0.0,
    );
    assert_eq!(nums(&out), vec![13.0, 9.0, 8.0, 5.0, 9.0], "{out}");
    let out = eval_at(
        "",
        &format!("{phosphor} pixelfont (Hi) pixeltext length =="),
        0.0,
    );
    assert_eq!(nums(&out), vec![15.0], "{out}");
    // Diode5 has no lower case: 'a' is 'A'. The faces borrow psanim's degree sign.
    let cols = |e: &str| eval_at("", &format!("{e} {{ == }} forall"), 0.0);
    assert_eq!(
        cols(&format!("{diode5} pixelfont 97 pixelcols")),
        cols(&format!("{diode5} pixelfont 65 pixelcols"))
    );
    let degree = cols(&format!("{diode7} pixelfont 176 pixelcols"));
    assert!(!degree.is_empty());
    assert_ne!(degree, cols(&format!("{diode7} pixelfont 63 pixelcols")));
    // pixelface loads the face's file; any other font that exists is findfont.
    let out = eval_at("", &format!("{phosphor} pixelface /Bitmaps known =="), 0.0);
    assert_eq!(out, "true");
    let out = eval_at("", "/Courier pixelface /FontName get ==", 0.0);
    assert_eq!(out, "/Courier");
}

/// The face in PSCat's pinpoint.ps whose cell is psanim's own (6 dot columns),
/// found by that property, so the tests name no face but through the table.
fn sparse_pinpoint() -> String {
    let path = "lib/fonts/pinpoint.ps";
    let cell6: Vec<String> = psanim::pixel_faces()
        .into_iter()
        .filter(|(_, f)| *f == path)
        .map(|(n, _)| format!("/{n}"))
        .filter(|n| eval_at("", &format!("{n} pixelface /Cell get =="), 0.0) == "6")
        .collect();
    assert_eq!(
        cell6.len(),
        1,
        "one Pinpoint face with a 6-column cell: {cell6:?}"
    );
    cell6[0].clone()
}

#[test]
fn the_sparse_pinpoint_face_has_psanims_cell_and_a_one_dot_period() {
    let sparse = sparse_pinpoint();
    let cols = |e: &str| nums(&eval_at("", &format!("{e} {{ == }} forall"), 0.0));
    // five dots and the dark sixth, as psanim's own 9-row font
    assert_eq!(cols(&format!("{sparse} pixelfont 77 pixelcols")).len(), 5);
    assert_eq!(cols("9 pixelfont 77 pixelcols").len(), 5);
    let out = eval_at(
        "",
        &format!("{sparse} pixelfont /Rows get == 9 pixelfont /Rows get =="),
        0.0,
    );
    assert_eq!(nums(&out), vec![9.0, 9.0], "{out}");
    // every printable glyph exactly five columns wide
    let out = eval_at(
        "",
        &format!(
            "/P {sparse} pixelfont def 32 1 126 {{ P exch pixelcols length 5 ne {{ (wide) print }} if }} for"
        ),
        0.0,
    );
    assert!(out.is_empty(), "{out}");
    // the period is one dot, on the baseline row (Draft's is two by two)
    assert_eq!(
        cols(&format!("{sparse} pixelfont 46 pixelcols")),
        vec![0.0, 0.0, 64.0, 0.0, 0.0]
    );
    // its dials, through pixelvariant
    let out = eval_at(
        &format!("/SparseSq {sparse} << /DotShape /square >> pixelvariant"),
        "/SparseSq findfont dup /DotShape get == /Cell get ==",
        0.0,
    );
    assert_eq!(
        out.split_whitespace().collect::<Vec<_>>(),
        ["/square", "6"],
        "{out}"
    );
}

#[test]
fn a_substitute_cached_by_findfont_does_not_stop_the_face_loading() {
    // findfont on a face never loaded caches a substitute under its name.
    let phosphor = face("phosphor");
    let out = eval_at(
        "",
        &format!("{phosphor} findfont pop {phosphor} pixelface /Bitmaps known =="),
        0.0,
    );
    assert_eq!(out, "true");
}

#[test]
fn a_bad_face_is_an_error_that_names_the_faces_and_leaves_no_dictionary_open() {
    for bad in [
        "/NoSuchFace pixelfont",
        "/Courier pixelfont",
        "/Courrier pixelface",
        "/Courier /Courier << >> pixelvariant",
    ] {
        let out = eval_at(
            "",
            &format!(
                "countdictstack /c0 exch def mark {{ {bad} }} stopped /ok exch def cleartomark ok == countdictstack c0 sub =="
            ),
            0.0,
        );
        assert_eq!(nums(&out), vec![0.0], "{bad}: {out}");
        assert!(out.starts_with("true"), "{bad} must fail: {out}");
    }
    // Uncaught, the error says which names it takes.
    let mut m = load("/scene { /Phosfor pixelface pop } def");
    let e = m.render_at(0.0).expect_err("an error").to_string();
    for (name, _) in psanim::pixel_faces() {
        assert!(e.contains(&format!("/{name}")), "{e}");
    }
}

#[test]
fn loading_a_face_defines_nothing_in_the_movies_dictionaries() {
    // The font files define pf-variant and a ...Dict; pkpixel runs them privately.
    let all: String = psanim::pixel_faces()
        .iter()
        .map(|(n, _)| format!("/{n} pixelface pop "))
        .collect();
    let out = eval_at(
        "/pf-variant 123 def /PhosphorDict 7 def /Diode5Dict (mine) def",
        &format!("{all} /pf-variant load == PhosphorDict == Diode5Dict == /PinpointDict where =="),
        0.0,
    );
    assert_eq!(
        out.split_whitespace().collect::<Vec<_>>(),
        ["123", "7", "(mine)", "false"],
        "{out}"
    );
    // The dials are still there, through pixelvariant.
    let out = eval_at(
        &format!(
            "/Round {} << /DotShape /round >> pixelvariant",
            face("phosphor")
        ),
        "/Round findfont dup /DotShape get == /Bitmaps known ==",
        0.0,
    );
    assert_eq!(
        out.split_whitespace().collect::<Vec<_>>(),
        ["/round", "true"],
        "{out}"
    );
}

#[test]
fn a_pixel_picture_is_its_columns_and_a_bad_font_size_is_an_error() {
    let out = eval_at("", "[ (#.) (.#) (##) ] pixelpicture { == } forall", 0.0);
    assert_eq!(nums(&out), vec![5.0, 6.0], "{out}");
    let mut m = load("/scene { 6 pixelfont pop } def");
    let e = m.render_at(0.0).expect_err("an error").to_string();
    assert!(e.contains("rangecheck") || e.contains("pixelfont"), "{e}");
}

// --- UTF-8 text ---------------------------------------------------------------

/// Characters of five kinds, each one character to a reader: an accented
/// letter, a skin-toned emoji, a flag, a ZWJ family, and ASCII.
const MIXED: &str = "é👋🏽🇫🇷👨‍👩‍👧x";

#[test]
fn a_face_font_reads_utf8_measures_it_and_draws_colour_emoji() {
    // Measured in a face font, `é` is one glyph; in a byte font it is two
    // codes (stray accents), so the widths differ.
    let w = nums(&eval_at(
        "",
        "/body 20 face (é) stringwidth pop == /Helvetica findfont 20 scalefont setfont (é) stringwidth pop ==",
        0.0,
    ));
    assert_eq!(w.len(), 2);
    assert!(w[0] > 5.0 && (w[0] - w[1]).abs() > 0.5, "{w:?}");
    // A flag draws in colour (red and blue), where text is white.
    let mut m = load("/scene { /body 40 face 20 40 moveto (🇫🇷) show } def");
    let f = m.render_at(0.0).unwrap();
    let (mut red, mut blue) = (false, false);
    for p in f.premultiplied.chunks(4) {
        red |= p[0] > 150 && p[1] < 80 && p[2] < 80;
        blue |= p[2] > 100 && p[0] < 60;
    }
    assert!(red && blue, "the flag is not drawn in colour");
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
    // showin centres by what is drawn: the ink sits in the middle of the box.
    let mut m = load("/scene { 1 setgray /body 30 face (Grüße 👋🏽) [0 0 200 120] /c showin } def");
    let (x0, _, x1, _, _) = ink_at(&mut m, 0.0).unwrap();
    assert!((x0 as i32 - (200 - x1) as i32).abs() <= 3, "{x0} {x1}");
}

/// `expr` run at t = 0, each result printed: true / false lines.
fn truths(setup: &str, expr: &str) -> Vec<String> {
    eval_at(setup, expr, 0.0)
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn a_face_font_steps_by_whole_characters_at_every_boundary() {
    let src = format!("/s ({MIXED}) def");
    // Every cut `typed` makes ends on a character, and eachglyph hands over
    // the characters themselves.
    let out = truths(
        &src,
        "/body 20 face 10 10 moveto
         s charcount ==
         s 0.2 typed (é) eq ==  s 0.4 typed (é👋🏽) eq ==  s 0.6 typed (é👋🏽🇫🇷) eq ==
         s 0.8 typed (é👋🏽🇫🇷👨‍👩‍👧) eq ==  s 1 typed s eq ==
         [ s { pop } eachglyph ] dup length == dup 1 get (👋🏽) eq == dup 2 get (🇫🇷) eq ==
           3 get (👨‍👩‍👧) eq ==
         0 s 3 { pop pop 1 add } eachspaced ==
         s 3 spacedwidth s stringwidth pop sub ==
         (hello) 0.5 typed ==",
    );
    assert_eq!(
        out,
        [
            "5", "true", "true", "true", "true", "true", "5", "true", "true", "true", "5", "12.0",
            "(hel)"
        ],
    );
    // A decomposed accent (e + U+0301) stays on its letter.
    let out = truths(
        "",
        "/body 20 face (e\u{301}x) charcount == (e\u{301}x) 0.5 typed (e\u{301}) eq ==",
    );
    assert_eq!(out, ["2", "true"]);
    // One malformed byte is one character of its own; the rest is still
    // read as UTF-8, so é is never cut.
    let out = truths(
        "",
        "/body 20 face (é\\377x) charcount == (é\\377x) 0.34 typed (é) eq == (é\\377x) 0.67 typed (é\\377) eq ==",
    );
    assert_eq!(out, ["3", "true", "true"]);
    // The byte helpers are safe: a multi-byte character holds no space or
    // newline byte, so splitting and joining keep it whole.
    let out = truths(
        "",
        "(añb 👋🏽\nc) splitwords dup length == {} forall strcat strcat (añb👋🏽c) eq ==",
    );
    assert_eq!(out, ["3", "true"]);
}

#[test]
fn a_byte_font_steps_by_byte_as_it_draws() {
    // A font chosen with findfont reads bytes: é is two codes, so the words
    // that draw or measure step by byte, as they always did.
    let out = truths(
        "",
        "/Helvetica findfont 20 scalefont setfont 10 10 moveto
         (éx) 1 3 div typed (\\303) eq ==
         0 (éx) { pop pop 1 add } eachglyph ==
         (éx) 5 spacedwidth (éx) stringwidth pop sub ==
         (éx) charcount ==",
    );
    // charcount is about the text, not a font: two characters.
    assert_eq!(out, ["true", "3", "10.0", "2"]);
    // Symbol codes through `sym` and Latin-1 through a byte font are untouched.
    assert_eq!(eval_at("", "(\\271a\\351) charcount ==", 0.0), "3");
}

#[test]
fn a_code_token_never_starts_inside_a_character() {
    // A combining accent after a letter is one character, though the
    // highlighter would call the accent punctuation.
    let out = truths(
        "",
        "(a\u{301}) /rust codetokens 0 get dup length == 0 get (a\u{301}) eq ==
         0 (x = \"🇫🇷\";) /rust codetokens 0 get { dup type /stringtype eq { charcount add } { pop } ifelse } forall ==",
    );
    assert_eq!(out[0], "2", "{out:?}");
    assert_eq!(out[1], "true", "{out:?}");
    // x, space, =, space, quote, flag, quote, ; : eight characters however
    // the tokens fall
    assert_eq!(out[2], "8", "{out:?}");
    // Half of a line that is one accented letter shows the whole letter:
    // the same picture as revealing nearly all of it, never the bare `a`.
    let reveal = |u: f64| {
        let mut m = load(&format!(
            "/scene {{ 1 setgray /src (a\u{301}) /rust codetokens def
                      src [0 0 200 120] << /Reveal {u} /Size 40 /Plate false >> codeblock }} def"
        ));
        let px = pixels(&mut m, 0.0);
        assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
        px
    };
    assert!(
        reveal(0.55) == reveal(0.95),
        "half a line shows less than its one character"
    );
    let m = load("/scene { } def");
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
}

#[test]
fn kinetic_typewrite_and_a_code_reveal_take_utf8_whole() {
    let mut m = load(&format!(
        "/scene {{ ground /title 24 face
           ({MIXED} ok) [0 70 200 40] /c placetext ({MIXED} ok) /glyphs 0.2 /pop kinetic
           /body 14 face 10 40 moveto ({MIXED}) now 4 div typewrite
           /src (let s = \"{MIXED}\";) /rust codetokens def
           src [0 0 200 30] << /Reveal now 4 div >> codeblock }} def"
    ));
    for k in 0..40 {
        m.render_at(k as f64 * 0.1)
            .unwrap_or_else(|e| panic!("{e}"));
    }
    // A half character would be malformed UTF-8, which PSCat draws as
    // .notdef and reports (the next test shows that it does).
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
    let mut cut = load("/scene { /body 20 face 10 10 moveto (é) 0 1 getinterval show } def");
    cut.render_at(0.0).unwrap();
    assert!(
        cut.text_warnings().iter().any(|w| w.contains("U+FFFD")),
        "{:?}",
        cut.text_warnings()
    );
}

#[test]
fn an_uncovered_character_or_utf8_in_a_byte_font_is_reported_once() {
    let mut m = load(
        "/scene { /body 20 face 10 60 moveto (안녕 ok) show
                  /Helvetica findfont 20 scalefont setfont 10 20 moveto (café) show } def",
    );
    for t in [0.0, 1.0, 2.0] {
        m.render_at(t).unwrap();
    }
    let w = m.text_warnings();
    assert_eq!(w.len(), 3, "{w:?}");
    assert!(w[0].contains("U+C548") && w[0].contains(".notdef"), "{w:?}");
    assert!(w[1].contains("U+B155"), "{w:?}");
    assert!(
        w[2].contains("/Helvetica") && w[2].contains("é") && w[2].contains("unicodefont"),
        "{w:?}"
    );
    // Past five byte fonts the rest are counted, not dropped.
    let fonts = [
        "/Helvetica",
        "/Times-Roman",
        "/Courier",
        "/Palatino-Roman",
        "/Bookman-Light",
        "/AvantGarde-Book",
        "/NewCenturySchlbk-Roman",
    ];
    let shows: String = fonts
        .iter()
        .map(|f| format!("{f} findfont 10 scalefont setfont 5 5 moveto (é) show\n"))
        .collect();
    let mut m = load(&format!("/scene {{ {shows} }} def"));
    m.render_at(0.0).unwrap();
    m.render_at(1.0).unwrap();
    let w = m.text_warnings();
    assert_eq!(w.len(), 6, "{w:?}");
    assert!(w[5].contains("at least 2 more fonts"), "{w:?}");
    // A frame that fails carries what had gone wrong with text before it.
    let mut m = load("/scene { /body 20 face 10 10 moveto (안) show nosuchword } def");
    let Err(e) = m.render_at(0.0) else {
        panic!("the frame should fail")
    };
    assert!(e.text_warnings.iter().any(|w| w.contains("U+C548")), "{e}");
    assert!(
        e.to_string().contains("text warning: no glyph for U+C548"),
        "{e}"
    );
    // `unicodefont` fixes the second.
    let mut m = load(
        "/scene { /Helvetica findfont unicodefont 20 scalefont setfont 10 20 moveto (café) show } def",
    );
    m.render_at(0.0).unwrap();
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
}

#[test]
fn ascii_in_a_face_font_draws_as_it_did_and_symbol_keeps_its_codes() {
    // Every printable ASCII character but ' and ` (whose standard-encoding
    // glyphs are the curly quotes) draws the same through `face` as through
    // a plain findfont, which reads bytes.
    let text: String = (32u8..127)
        .map(char::from)
        .filter(|c| !"'`".contains(*c))
        .map(|c| match c {
            '(' | ')' | '\\' => format!("\\{c}"),
            c => c.to_string(),
        })
        .collect();
    for font in [
        "/Helvetica-Bold",
        "/Palatino-Roman",
        "/Courier",
        "/Bookman-Demi",
    ] {
        let mut m = Movie::load(
            &format!(
                "<< /Size [1400 60] /Duration 2 /FPS 1 /Background [0 0 0] >> animation /pkstage use
                 /scene {{ 1 setgray now 1 lt {{ {font} 14 face }} {{ {font} findfont 14 scalefont setfont }} ifelse
                   4 20 moveto ({text}) show }} def"
            ),
            &Options::default(),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let a = pixels(&mut m, 0.0);
        let b = pixels(&mut m, 1.0);
        assert!(a == b, "{font}: ASCII through face differs from bytes");
    }
    // Symbol through face keeps its codes: (p) is pi, at pi's width.
    let out = eval_at(
        "",
        "/Symbol 20 face (p) stringwidth pop
         /Symbol findfont 20 scalefont setfont (p) stringwidth pop eq ==",
        0.0,
    );
    assert_eq!(out, "true", "{out}");
}

#[test]
fn a_text_heavy_frame_stays_far_inside_the_step_limit() {
    // charpath and show are charged per glyph; a frame of 24 lines of mixed
    // UTF-8 and emoji, shown and outlined, against the untrusted budget.
    let opts = Options {
        budget: psanim::Budget::untrusted(),
        ..Options::default()
    };
    let mut m = Movie::load(
        &format!(
            "{HEAD}/scene {{ /body 8 face 0 1 23 {{ 2 exch 5 mul moveto
               (Grüße Привет Γειά 👋🏽🇫🇷 {MIXED}) dup show 0 -2 rmoveto true charpath stroke }} for }} def"
        ),
        &opts,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
    let steps = m.last_frame_steps();
    eprintln!("text-heavy frame: {steps} steps");
    assert!(steps > 0 && steps < 100_000, "{steps}");
}

#[test]
fn chart_names_and_readouts_read_utf8_like_face() {
    // serieslabels and tracer choose their fonts the way `face` does, so a
    // UTF-8 name or suffix is read as UTF-8, not as stray byte codes.
    let mut m = load(
        "/scene { [0 0 120 100] [0 4] [0 10] plotframe
           /s [ [0 2] [4 8] ] def
           [ s [ [0 5] [4 3] ] ] [ (Zürich) (Γενεύη) ] << /Size 8 >> serieslabels
           s 2 << /Suffix (°C) /Size 8 >> tracer
           s 3 << /Prefix (€) /Size 8 >> tracer } def",
    );
    m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
}

#[test]
fn morphruns_pairs_and_measures_utf8_terms() {
    // A UTF-8 term measures what it draws and pairs with its equal: the
    // same `π` in both lines slides instead of fading out and in.
    let out = truths(
        "",
        "/body 20 face [ (π) ] runwidth (π) stringwidth pop eq ==
         [ (π) ] runwidth /Helvetica findfont 20 scalefont setfont (π) stringwidth pop eq ==",
    );
    assert_eq!(out, ["true", "false"]);
    let lines = "[ [ (2πr ≈ ) [/it (x)] ] [ [/it (x)] ( ≈ 2πr) ] ]";
    let mut m = load(&format!(
        "/scene {{ 1 setgray /body 14 face 100 60 moveto {lines} now 4 div morphruns }} def"
    ));
    for k in 0..=8 {
        m.render_at(k as f64 * 0.5)
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
}

#[test]
fn pixel_faces_stay_byte_fonts() {
    // The pixel faces draw from their own tables: `unicodefont` and `face`
    // leave them as they are, so their text is unchanged and steps by byte.
    let mut a = load(
        "/scene { 1 setgray /Phosphor pixelface 16 scalefont setfont 4 40 moveto (READY.) show } def",
    );
    let mut b = load(
        "/scene { 1 setgray /Phosphor pixelface pop /Phosphor 16 face 4 40 moveto (READY.) show } def",
    );
    let mut c = load(
        "/scene { 1 setgray /Phosphor pixelface unicodefont 16 scalefont setfont 4 40 moveto (READY.) show } def",
    );
    let pa = pixels(&mut a, 0.0);
    assert!(pa.iter().any(|v| *v > 0));
    assert!(pixels(&mut b, 0.0) == pa && pixels(&mut c, 0.0) == pa);
    let out = truths(
        "",
        "/Phosphor pixelface pop /Phosphor 16 face 4 4 moveto
         currentfont /FontType get == (é) 0.5 typed length ==",
    );
    assert_eq!(out, ["3", "1"]);
}

#[test]
fn utf8_in_a_pixel_face_is_a_check_warning() {
    // A pixel face has no glyph past ASCII (PSCat 0.8.0's `no_glyph`, #1556):
    // the warning says to change face, since `unicodefont` cannot help.
    let mut m = load(
        "/scene { 1 setgray /Phosphor pixelface 16 scalefont setfont 4 40 moveto (CAFÉ) show } def",
    );
    m.render_at(0.0).unwrap();
    m.render_at(1.0).unwrap();
    let w = m.text_warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].contains("/Phosphor")
            && w[0].contains('É')
            && w[0].contains("no glyph")
            && w[0].contains("reads UTF-8")
            && !w[0].contains("findfont unicodefont"),
        "{w:?}"
    );
    // An outline face still gets the `unicodefont` advice.
    let mut m =
        load("/scene { /Helvetica findfont 20 scalefont setfont 10 20 moveto (café) show } def");
    m.render_at(0.0).unwrap();
    let w = m.text_warnings();
    assert!(
        w.len() == 1 && w[0].contains("unicodefont") && !w[0].contains("no glyph"),
        "{w:?}"
    );
    // ASCII in the pixel face is fine.
    let mut m = load(
        "/scene { 1 setgray /Phosphor pixelface 16 scalefont setfont 4 40 moveto (READY.) show } def",
    );
    m.render_at(0.0).unwrap();
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
}

// --- edge cases from the pre-release review (#231) ---------------------------

#[test]
fn visiblebox_is_in_canvas_units_at_any_output_scale() {
    let src = format!(
        "{HEAD}/scene {{ visiblebox == gsave 50 20 translate 2 2 scale visiblebox == grestore }} def"
    );
    for scale in [0.5, 1.0, 2.0] {
        let opts = Options {
            scale: psanim::Scale::Factor(scale),
            ..Options::default()
        };
        let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"));
        m.take_output();
        m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
        let got = nums(&m.take_output());
        assert_eq!(
            got,
            [0.0, 0.0, 200.0, 120.0, -25.0, -10.0, 100.0, 60.0],
            "scale {scale}"
        );
    }
}

#[test]
fn a_scrolled_codeblock_types_the_lines_scrolled_off_first() {
    // A third of the characters typed is the first line, which /Scroll 2
    // has taken out of view: nothing of the third line may show.
    let code = |reveal: &str| {
        let mut m = load(&format!(
            "/src (AAAAA\\nBBBBB\\nCCCCC) /plain codetokens def
             /scene {{ src [0 0 100 50] << /Size 10 /Plate false /Reveal {reveal} /Scroll 2 >> codeblock }} def"
        ));
        ink_at(&mut m, 0.0)
    };
    assert_eq!(code("0.333333"), None);
    assert!(
        code("1").is_some_and(|b| b.4 > 20),
        "all typed shows the third line"
    );
}

#[test]
fn kinetic_runs_a_programs_own_motion_with_no_library_dictionary_open() {
    // The motion records the dictionary depth it ran at and defines a name;
    // both must be the scene's own, for every unit and for paragraphs too.
    let setup = "motions /mine { pop /depth countdictstack def /escaped 42 def << >> } put";
    for call in [
        "10 50 moveto (ab cd) /glyphs 0.1 /mine kinetic",
        "10 50 moveto (ab cd) /words 0.1 /mine kinetic",
        "10 50 moveto (ab cd) /whole 0 /mine kinetic",
        "(ab cd ef gh) [10 10 60 100] << >> /lines 0.1 /mine kineticparagraph",
        "(ab cd ef gh) [10 10 60 100] << >> /words 0.1 /mine kineticparagraph",
        "(ab cd ef gh) [10 10 60 100] << >> /glyphs 0.1 /mine kineticparagraph",
    ] {
        let out = eval_at(
            setup,
            &format!(
                "/Helvetica 14 selectfont /depth -1 def countdictstack {call} depth eq == escaped =="
            ),
            3.0,
        );
        assert_eq!(out, "true\n42", "{call}");
    }
}

#[test]
fn an_empty_codediff_draws_an_empty_panel() {
    let mut m = load(
        "/rows () () /plain diffrows def /scene { rows [0 0 100 100] << >> 0.5 codediff } def",
    );
    assert!(ink_at(&mut m, 0.0).is_some(), "the plate is drawn");
}

#[test]
fn a_sparkline_with_a_flat_range_puts_its_dot_on_the_line() {
    // seriespoints draws a range of [5 5] at the bottom of the box; the
    // endpoint dot sits there too instead of failing.
    let mut m =
        load("/scene { [5 5 5] [10 10 80 40] << /Range [5 5] /Fill 0 /Width 2 >> sparkline } def");
    let (_, y0, _, y1, _) = ink_at(&mut m, 0.0).expect("drawn");
    // The box's bottom edge is y = 10, which is row 110 of 120.
    assert!(y0 >= 105 && y1 <= 115, "rows {y0}..{y1}");
}

#[test]
fn empty_charts_draw_nothing_rather_than_fail() {
    for chart in [
        "[] << >> bars",
        "[] << >> hbars",
        "[[] [1 2]] [0 0 100 100] << >> heatmap",
        "[[]] [0 0 100 100] << >> heatmap",
        "[[] []] [0 0 100 100] << >> heatmap",
    ] {
        let mut m = load(&format!("/scene {{ {chart} }} def"));
        m.render_at(0.0).unwrap_or_else(|e| panic!("{chart}: {e}"));
    }
    // A heatmap's empty row leaves its place empty; the others are drawn.
    let mut m = load("/scene { [[] [1 2]] [0 0 100 100] << /Gap 0 >> heatmap } def");
    let (_, y0, _, _, _) = ink_at(&mut m, 0.0).expect("the second row");
    assert!(y0 >= 69, "first painted row {y0}");
}

#[test]
fn difflines_refuses_a_diff_too_large_to_compare() {
    // 5000 lines against 5000: 25 million pairs, over the cap.
    let make = "/big { 5000 2 mul string 0 1 4999 { 1 index exch 2 mul 2 copy 120 put 1 add 10 put } for } def";
    let e = Movie::load(
        &format!("{HEAD}{make} /rows big big difflines def /scene {{ }} def"),
        &Options::default(),
    )
    .map(|_| ())
    .expect_err("too large");
    let text = e.to_string();
    assert!(
        text.contains("limitcheck") && text.contains("shorter excerpt"),
        "{text}"
    );
}

// --- formulas from mathkit as run terms ([/tex ...]), and run lists in boxes ---------

const MATHKIT: &str = "(lib/handscript.ps) run (lib/strokeglyphs.ps) run (lib/mathkit.ps) run";
/// The options a `[/tex]` term gives mathkit at the test font's size.
const TEX_OPTS: &str = "<< /Size 20 /Irregular 0 /Jitter 0 /Seed 1 >>";

#[test]
fn a_tex_term_is_mathkits_formula_measured_and_drawn_where_the_line_puts_it() {
    // Its width is mathkit's, and the line goes on after it.
    let out = nums(&eval_at(
        MATHKIT,
        &format!(
            "{EQ_FONT} [ [/tex (\\\\frac{{a}}{{b}})] ] runwidth ==
             (\\\\frac{{a}}{{b}}) {TEX_OPTS} mkmetrics /Width get ==
             20 60 moveto [ [/tex (x^2)] ] showruns currentpoint pop 20 sub ==
             (x^2) {TEX_OPTS} mkmetrics /Width get =="
        ),
        0.0,
    ));
    assert_eq!(out.len(), 4, "{out:?}");
    assert!(out[0] > 5.0 && (out[0] - out[1]).abs() < 1e-6, "{out:?}");
    assert!((out[2] - out[3]).abs() < 1e-3, "{out:?}");
    // It draws exactly mathkit's clean path, stroked at /Weight (0.06 of the
    // size by default), in the current colour.
    let at = |body: &str| pixels(&mut eq_movie(MATHKIT, 20, body), 0.0);
    let plain = at(&format!(
        "newpath (x^2) 20 60 {TEX_OPTS} mkpath 1.2 setlinewidth 1 setlinecap 1 setlinejoin stroke"
    ));
    assert_eq!(plain, at("[ [/tex (x^2)] ] showruns"));
    assert_eq!(plain, at("[ [/as /k [/tex (x^2)]] ] showruns"), "tagged");
    assert_eq!(plain, at("[ [/tex (x^2) << /Weight 0.06 >>] ] showruns"));
    assert_ne!(plain, at("[ [/tex (x^2) << /Weight 0.12 >>] ] showruns"));
    assert_ne!(
        plain,
        at("[ [/tex (x^2) << /Irregular 1 >>] ] showruns"),
        "the options go to mathkit"
    );
    // The term after it starts where it ends.
    let w = "(x^2) << /Size 20 /Irregular 0 /Jitter 0 /Seed 1 >> mkmetrics /Width get";
    assert_eq!(
        at("[ [/tex (x^2)] (a) ] showruns"),
        at(&format!(
            "[ [/tex (x^2)] ] showruns 20 {w} add 60 moveto (a) show"
        ))
    );
}

#[test]
fn a_tex_term_is_measured_by_its_options_values_not_their_dictionary() {
    // One options dictionary, changed between two measurements: the second
    // is mathkit's width for the new options, not the first one remembered.
    let out = nums(&eval_at(
        &format!("{MATHKIT} /o << /Spacing 1 >> def"),
        &format!(
            "{EQ_FONT} [ [/tex (x+x) o] ] runwidth ==
             o /Spacing 2 put [ [/tex (x+x) o] ] runwidth ==
             (x+x) << /Size 20 /Irregular 0 /Jitter 0 /Seed 1 /Spacing 2 >> mkmetrics /Width get =="
        ),
        0.0,
    ));
    assert_eq!(out.len(), 3, "{out:?}");
    assert!(out[1] > out[0] + 1.0, "{out:?}");
    assert!((out[1] - out[2]).abs() < 1e-6, "{out:?}");
}

#[test]
fn a_tex_term_is_always_set_at_the_fonts_size() {
    // A /Size among the options does not take the term away from the font,
    // so a run list fitted to a box fits it.
    let out = nums(&eval_at(
        MATHKIT,
        &format!(
            "{EQ_FONT} [ [/tex (x) << /Size 400 >>] ] runwidth == [ [/tex (x)] ] runwidth ==
             [ [/tex (x) << /Size 400 >>] ] [0 0 100 100] /title fitface
             [ [/tex (x) << /Size 400 >>] ] runwidth =="
        ),
        0.0,
    ));
    assert_eq!(out.len(), 3, "{out:?}");
    assert!((out[0] - out[1]).abs() < 1e-6, "{out:?}");
    assert!(out[2] <= 100.001, "{out:?}");
}

#[test]
fn tex_terms_morph_like_any_term() {
    let lines = "/A [ [/tex (x^2)] [/as /eq [/tex ({}={})]] [/tex (\\\\frac{1}{2})] ] def
                 /B [ [/tex (\\\\frac{1}{2})] [/as /eq [/tex ({}={})]] [/tex (x^2)] ] def";
    let setup = format!("{MATHKIT} {lines}");
    let at = |body: &str| pixels(&mut eq_movie(&setup, 100, body), 0.0);
    assert_eq!(at("A showruns"), at("[A B] 0 morphruns"));
    assert_eq!(at("B showruns"), at("[A B] 1 morphruns"));
    // A held equals sign: the same picture as showruns started where it puts it.
    let held = "A dup 0 runbox 2 get neg 1 index 1 runbox 2 get 2 div sub 0 rmoveto showruns";
    assert_eq!(at(held), at("[A B] 0 /eq morphruns"));
    // Half way, the two terms are on their way past each other: neither end.
    let mid = at("[A B] 0.5 /eq morphruns");
    assert_ne!(mid, at("[A B] 0 /eq morphruns"));
    assert_ne!(mid, at("[A B] 1 /eq morphruns"));
    // Frames stay the same however often they are drawn (the metrics a frame
    // keeps are its own).
    let mut m = eq_movie(&setup, 100, "[A B] 0.5 /eq morphruns");
    let first = pixels(&mut m, 0.0);
    assert_eq!(first, pixels(&mut m, 0.0));
}

#[test]
fn a_tex_terms_box_reaches_as_far_as_the_formula() {
    let out = nums(&eval_at(
        MATHKIT,
        &format!(
            "{EQ_FONT} 20 60 moveto
             [ (a) [/tex (\\\\dfrac{{1}}{{2}})] ] 0 runbox aload pop == == == ==
             [ (a) [/tex (\\\\dfrac{{1}}{{2}})] ] 1 runbox aload pop == == == ==
             (\\\\dfrac{{1}}{{2}}) {TEX_OPTS} mkmetrics dup /Height get == /Depth get =="
        ),
        0.0,
    ));
    // printed h w y x for each box, then the formula's height and depth
    let (h0, y0) = (out[0], out[2]);
    let (h1, y1) = (out[4], out[6]);
    let (fh, fd) = (out[8], out[9]);
    assert!(
        (h0 - 19.6).abs() < 1e-6 && (y0 - 55.6).abs() < 1e-6,
        "{out:?}"
    );
    assert!(fh > 15.2 && fd > 4.4, "a tall formula: {out:?}");
    assert!((y1 - (60.0 - fd)).abs() < 1e-6, "{out:?}");
    assert!((h1 - (fh + fd)).abs() < 1e-6, "{out:?}");
}

#[test]
fn a_run_list_in_a_box_sits_where_the_string_would() {
    // A run list of text is set in a box exactly as the string is, by every
    // word that takes one.
    let at = |body: &str| pixels(&mut eq_movie("", 20, body), 0.0);
    for anchor in ["/c", "/nw", "/se", "/w"] {
        assert_eq!(
            at(&format!("(Hello) [10 10 180 100] {anchor} showin")),
            at(&format!("[ (Hel) (lo) ] [10 10 180 100] {anchor} showin")),
            "{anchor}"
        );
        assert_eq!(
            at(&format!(
                "(Hello) [10 10 180 100] {anchor} placetext currentpoint 4 4 rectfill"
            )),
            at(&format!(
                "[ (Hello) ] [10 10 180 100] {anchor} placetext currentpoint 4 4 rectfill"
            )),
            "{anchor}"
        );
    }
    let size = |label: &str| {
        eval_at(
            "",
            &format!("{label} [0 0 150 40] /title fitface fontsize =="),
            0.0,
        )
    };
    assert_eq!(size("(Hello)"), size("[ (Hello) ]"));
    assert_eq!(
        at("(Hello) [20 20 160 80] /surface node"),
        at("[ (Hel) (lo) ] [20 20 160 80] /surface node")
    );
    assert_eq!(
        at("(Hello) [20 20 160 80] << /Sub (world) >> node"),
        at("[ (Hello) ] [20 20 160 80] << /Sub (world) >> node")
    );
}

#[test]
fn a_formula_in_a_box_is_centred_as_a_whole() {
    let mut m = eq_movie(
        MATHKIT,
        20,
        "[ [/tex (\\\\dfrac{a+b}{2})] ] [0 0 200 120] /c showin",
    );
    let (x0, y0, x1, y1, _) = ink_at(&mut m, 0.0).unwrap();
    let (cx, cy) = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
    assert!((cx - 100.0).abs() < 3.0, "{x0} {x1}");
    assert!((cy - 60.0).abs() < 3.0, "{y0} {y1}");
    // A formula fills a node's box by its height as well as its width.
    let mut n = eq_movie(
        MATHKIT,
        20,
        "[ [/tex (\\\\dfrac{a}{b})] ] [40 10 120 100] << /Shape /plain /Size 200 >> node",
    );
    let (_, ny0, _, ny1, _) = ink_at(&mut n, 0.0).unwrap();
    assert!(ny1 - ny0 > 40, "{ny0} {ny1}");
}

#[test]
fn tex_terms_check_themselves_before_any_dictionary_opens() {
    // As the run words' check above: each call fails, the dictionary stack is
    // as it was, and only the word's operands are left. A formula mathkit
    // cannot set raises mathkit's own error.
    let cases = [
        ("[ [/tex (x)] ] showruns", 1, "", "mathkit not loaded"),
        (
            "[ [/tex (\\\\frac{a)] ] showruns",
            1,
            MATHKIT,
            "malformed TeX",
        ),
        ("[ [/tex (\\\\aleph)] ] runwidth", 1, MATHKIT, "unsupported"),
        (
            "[ (a) [/tex (\\\\aleph)] ] 0 showrun",
            2,
            MATHKIT,
            "showrun",
        ),
        ("[ (a) [/tex (\\\\aleph)] ] 0 runbox", 2, MATHKIT, "runbox"),
        (
            "[ [ [/tex (\\\\aleph)] ] [ (a) ] ] 0.5 morphruns",
            2,
            MATHKIT,
            "morphruns",
        ),
        (
            "[ [ (a) ] [ [/as /q [/tex (\\\\aleph)]] ] ] 0.5 << /Arc 0 >> morphruns",
            3,
            MATHKIT,
            "morphruns, a tagged term in the second line",
        ),
        (
            "[ [/tex (\\\\aleph)] ] [0 0 100 100] /c showin",
            3,
            MATHKIT,
            "showin",
        ),
        (
            "[ [/tex (\\\\aleph)] ] [0 0 100 100] /c placetext",
            3,
            MATHKIT,
            "placetext",
        ),
        (
            "[ [/tex (\\\\aleph)] ] [0 0 100 100] /title fitface",
            3,
            MATHKIT,
            "fitface",
        ),
        (
            "[ [/tex (\\\\aleph)] ] [0 0 100 100] /surface node",
            3,
            MATHKIT,
            "node",
        ),
        (
            "[ [/tex (x) << /Irregular -1 >>] ] showruns",
            1,
            MATHKIT,
            "a bad mathkit option",
        ),
        (
            "[ [/tex (x) << /Weight 0 >>] ] showruns",
            1,
            MATHKIT,
            "/Weight 0",
        ),
        (
            "[ [/tex 5] ] showruns",
            1,
            MATHKIT,
            "a formula that is not a string",
        ),
        (
            "[ [/tex (x) 5] ] showruns",
            1,
            MATHKIT,
            "options that are not a dictionary",
        ),
        (
            "[ (a) /nosuch ] [0 0 100 100] /c showin",
            3,
            "",
            "showin, an unknown sign",
        ),
        (
            "[ [/sup] ] [0 0 100 100] /surface node",
            3,
            "",
            "node, a bad run",
        ),
    ];
    for (call, operands, setup, why) in cases {
        let out = eval_at(
            setup,
            &format!(
                "{EQ_FONT} 20 60 moveto countdictstack == mark (S) {{ {call} }} stopped == counttomark == countdictstack == cleartomark"
            ),
            0.0,
        );
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 4, "{why}: {out}");
        assert_eq!(lines[1], "true", "{why}: `{call}` fails");
        assert_eq!(
            lines[0], lines[3],
            "{why}: the dictionary stack is as it was"
        );
        assert_eq!(
            lines[2],
            (1 + operands).to_string(),
            "{why}: only the operands of `{call}` are left"
        );
    }
    // The error names what went wrong.
    let named = |setup: &str, call: &str| {
        eval_at(
            setup,
            &format!(
                "{EQ_FONT} 20 60 moveto mark {{ {call} }} stopped pop cleartomark $error /command get =="
            ),
            0.0,
        )
    };
    assert!(named("", "[ [/tex (x)] ] showruns").contains("needs mathkit"));
    assert!(named(MATHKIT, "[ [/tex (\\\\aleph)] ] showruns").contains("aleph"));
}

// --- barcues (#479) ------------------------------------------------------------

/// Three bars that rise one at a time over 0.5..3.5 s, sounded from `step`.
const HEARD: &str = "<< /Size [200 120] /Duration 5 /FPS 30 /Background [0 0 0] >> animation
/pkchart use
/A [ 25 100 50 ] def
[20 10 160 100] [0 3] [0 100] plotframe
/cues A << /Time [0.5 3.5] /Stagger 4 /Range [0 100] >> barcues def
/step { cues { aload pop 3 -1 roll steprate mul 1e-6 sub ceiling cvi frame eq { sound } { pop pop } ifelse } forall } def
/scene { [20 10 160 100] [0 3] [0 100] plotframe
  A << /Grow 0.5 3.5 ramp /Stagger 4 /Values false >> bars } def\n";

#[test]
fn barcues_starts_each_bar_s_glide_as_it_rises_at_its_height_s_pitch() {
    let mut m = Movie::load(HEARD, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let mut heard = Vec::new();
    for f in 0..150 {
        m.render_frame(f).unwrap_or_else(|e| panic!("{e}"));
        heard.extend(m.take_sounds().list);
    }
    // bars gives bar i of 3 the window [4i/2, 1 + 4i/2] / 5 of the grow: a
    // 0.6 s rise, starting 0.5, 1.7 and 2.9 s.
    assert_eq!(heard.len(), 3, "{heard:?}");
    for (i, s) in heard.iter().enumerate() {
        let start = 0.5 + 1.2 * i as f64;
        assert!(
            (s.t - start).abs() < 1.0 / 30.0 + 1e-9,
            "bar {i} at {}",
            s.t
        );
        assert_eq!(s.name, "glide");
        let want = 220.0 * 2f64.powf(2.0 * [25.0, 100.0, 50.0][i] / 100.0);
        assert!((s.opts.pitch.unwrap() - want).abs() < 1e-6);
        assert!((s.opts.from.unwrap() - 220.0).abs() < 1e-9);
        assert!((s.opts.length.unwrap() - 0.6).abs() < 1e-9);
        assert!((s.opts.hold.unwrap() - 0.45).abs() < 1e-9);
        // Its bar has not shown before the cue's tick and has by the next frame.
        let col = |m: &mut Movie, t: f64| {
            let f = m.render_at(t).unwrap();
            let x = 20 + 160 * i as u32 / 3 + 26;
            (100..109).any(|y| {
                let o = ((y * f.width + x) * 4) as usize;
                f.premultiplied[o..o + 3].iter().any(|c| *c > 8)
            })
        };
        let mut fresh = Movie::load(HEARD, &Options::default()).unwrap();
        assert!(
            !col(&mut fresh, s.t - 1.0 / 30.0),
            "bar {i} up before its cue"
        );
        assert!(
            col(&mut fresh, s.t + 2.0 / 30.0),
            "bar {i} not up after its cue"
        );
    }
}

#[test]
fn barcues_lands_another_voice_and_needs_its_time() {
    let out = eval_at(
        "",
        "[0 10] << /Time [1 2] /Stagger 0 /Range [0 10] /Voice /pluck /Low 110 /Octaves 1 >> barcues
         { dup 0 get =only ( ) print dup 1 get =only ( ) print 2 get /Pitch get == } forall",
        0.0,
    );
    assert_eq!(nums(&out), vec![2.0, 110.0, 2.0, 220.0], "{out}");
    assert_eq!(out.matches("pluck").count(), 2, "{out}");
    let mut m = load("/scene { [1 2] << >> barcues pop } def");
    let err = m.render_at(0.0).unwrap_err().to_string();
    assert!(err.contains("barcues"), "{err}");
}

#[test]
fn barcues_lands_a_long_rise_on_time_and_takes_at_most_64_bars() {
    let out = eval_at(
        "",
        "[50] << /Time [0 20] /Stagger 0 /Range [0 100] /Voice /pluck >> barcues 0 get 0 get ==
         [50] << /Time [0 20] /Stagger 0 /Range [0 100] >> barcues 0 get dup 0 get =only ( ) print 2 get /Length get ==",
        0.0,
    );
    assert_eq!(nums(&out), vec![20.0, 10.0, 10.0], "{out}");
    let mut m = load("/scene { [ 65 { 1 } repeat ] << /Time [0 1] >> barcues pop } def");
    let err = m.render_at(0.0).unwrap_err().to_string();
    assert!(err.contains("limitcheck"), "{err}");
}

/// The top of bar `i` in `HEARD`'s frame (1 pixel a unit), as a value: the
/// highest lit row of its column, counted up from the base at row 110.
fn bar_top(f: &Frame, i: u32) -> f64 {
    let x = 20 + 160 * i / 3 + 26;
    (0..f.height)
        .find(|&y| {
            let o = ((y * f.width + x) * 4) as usize;
            f.premultiplied[o..o + 3].iter().any(|c| *c > 8)
        })
        .map_or(0.0, |y| 110.0 - y as f64)
}

#[test]
fn bars_ease_linear_rise_in_step_with_their_glides() {
    // #583: `/Ease /linear` grows each bar evenly, as its glide rises evenly
    // in pitch, so mid-rise the bar's top is the value of the pitch then
    // sounding. The default (cubic-out) runs ahead of it.
    let linear = HEARD.replace(
        "/Values false >> bars",
        "/Values false /Ease /linear >> bars",
    );
    let mut m = Movie::load(&linear, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let mut heard = Vec::new();
    for f in 0..150 {
        m.render_frame(f).unwrap_or_else(|e| panic!("{e}"));
        heard.extend(m.take_sounds().list);
    }
    assert_eq!(heard.len(), 3, "{heard:?}");
    let mut eased = Movie::load(HEARD, &Options::default()).unwrap();
    for (i, s) in heard.iter().enumerate() {
        let (from, to, len) = (
            s.opts.from.unwrap(),
            s.opts.pitch.unwrap(),
            s.opts.length.unwrap(),
        );
        for k in 1..4 {
            let dt = len * k as f64 / 4.0;
            // the glide's pitch at dt (voice.rs: from·(to/from)^(dt/len)),
            // heard as a value: 220 Hz is 0, two octaves up is 100
            let f = from * (to / from).powf(dt / len);
            let heard_value = (f / 220.0).log2() / 2.0 * 100.0;
            let m = &mut Movie::load(&linear, &Options::default()).unwrap();
            let top = bar_top(&m.render_at(s.t + dt).unwrap(), i as u32);
            assert!(
                (top - heard_value).abs() <= 1.5,
                "bar {i} at {dt:.3} s into its glide: top {top}, the glide sounds {heard_value:.2}"
            );
            if k == 2 {
                let ahead = bar_top(&eased.render_at(s.t + dt).unwrap(), i as u32);
                let value = (to / 220.0).log2() / 2.0 * 100.0;
                assert!(
                    ahead > heard_value + 0.3 * value,
                    "cubic-out bar {i}: {ahead}, the glide {heard_value:.2}"
                );
            }
        }
    }
}

#[test]
fn barcues_never_cues_a_short_rise_before_its_bar_starts() {
    // #583: a rise under the shortest glide (0.02 s) used to start its glide
    // that much before the bar, so a bar rising at 0 was cued before 0 and,
    // at 60 steps a second, never sounded.
    let mut m = Movie::load(
        "<< /Size [80 60] /Duration 1 /FPS 60 /Background [0 0 0] >> animation
/pkchart use
[10 10 60 40] [0 1] [0 100] plotframe
/cues [50] << /Time [0 0.001] /Stagger 0 /Range [0 100] >> barcues def
/step { cues { aload pop 3 -1 roll steprate mul 1e-6 sub ceiling cvi frame eq { sound } { pop pop } ifelse } forall } def
/scene { ground } def\n",
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut heard = Vec::new();
    for f in 0..30 {
        m.render_frame(f).unwrap_or_else(|e| panic!("{e}"));
        heard.extend(m.take_sounds().list);
    }
    assert_eq!(heard.len(), 1, "{heard:?}");
    assert_eq!(heard[0].name, "glide");
    assert!(heard[0].t.abs() < 1e-9, "{}", heard[0].t);
    assert!((heard[0].opts.length.unwrap() - 0.02).abs() < 1e-9);
    // A rise of 0.02 s or more still lands as its bar does.
    let out = eval_at(
        "",
        "[50] << /Time [1 1.001] /Stagger 0 /Range [0 100] >> barcues 0 get 0 get ==
         [50] << /Time [1 1.5] /Stagger 0 /Range [0 100] >> barcues 0 get 0 get ==",
        0.0,
    );
    assert_eq!(nums(&out), vec![1.0, 1.0], "{out}");
}

/// The boxes `rectfill` is given, and the colour of each, in the chart
/// words `chart` over `[-10 10]` across 40..140.
fn filled(chart: &str) -> Vec<Vec<f64>> {
    let said = "/.rf /rectfill load def
        /rectfill { 4 copy currentrgbcolor 7 array astore == .rf } bind def
        /pkstage use";
    let src = format!(
        "{}<< /accent [1 0 0] /line [0 0 1] >> usetheme
         /scene {{ [40 0 100 40] [-10 10] [0 1] plotframe {chart} }} def",
        HEAD.replacen("/pkstage use", said, 1)
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    m.take_output();
    m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
    m.take_output()
        .lines()
        .map(nums)
        .filter(|n| n.len() == 7 && n[2] < 150.0)
        .collect()
}

#[test]
fn hbars_stand_on_zero_and_dim_as_bars_do() {
    // From zero, at 90, right for 5 and left for -5; as one-part bars do.
    let rows = filled("[5 -5] << /Values false >> hbars");
    let x = |r: &Vec<f64>| (r[0].round(), r[2].round());
    assert_eq!(
        rows.iter().map(x).collect::<Vec<_>>(),
        [(90.0, 25.0), (65.0, 25.0)]
    );
    let parts = filled("[[5] [-5]] << /Values false >> hbars");
    assert_eq!(
        parts.iter().map(x).collect::<Vec<_>>(),
        [(90.0, 25.0), (65.0, 25.0)]
    );
    // /Dim draws those muted, /Accent all but those.
    for word in ["bars", "hbars"] {
        let red = |opts: &str| -> Vec<bool> {
            let rows = filled(&format!("[5 5 5] << /Values false {opts} >> {word}"));
            rows.iter().map(|r| r[4] == 1.0).collect()
        };
        assert_eq!(red(""), [true, true, true], "{word}");
        assert_eq!(red("/Dim [0 2]"), [false, true, false], "{word}");
        assert_eq!(red("/Accent [1]"), [false, true, false], "{word}");
        assert_eq!(
            red("/Accent [0 1] /Dim [1]"),
            [true, false, false],
            "{word}"
        );
        assert_eq!(red("/Accent []"), [false, false, false], "{word}");
    }
}

#[test]
fn bars_stay_on_an_axis_that_stops_short_of_zero_or_runs_backward() {
    // Where the one bar of value `v` is while it rises, along the value
    // axis (100 long from 40), as bars of one part have it.
    let at = |word: &str, range: &str, v: &str, u: f64| -> Vec<(f64, f64)> {
        let (frame, i) = match word {
            "bars" => (format!("[0 40 40 100] [0 1] [{range}] plotframe"), 1),
            _ => (format!("[40 0 100 40] [{range}] [0 1] plotframe"), 0),
        };
        let run = |value: &str| {
            let rows = filled(&format!(
                "{frame} [{value}] << /Values false /Grow {u} /Ease /linear /Stagger 0 >> {word}"
            ));
            let ends = rows.iter().map(|r| {
                let (a, b) = (r[i], r[i] + r[i + 2]);
                (a.min(b).round(), a.max(b).round())
            });
            ends.filter(|(a, b)| a != b).collect::<Vec<_>>()
        };
        let flat = run(v);
        assert_eq!(flat, run(&format!("[{v}]")), "{word} {range} {v} at {u}");
        flat
    };
    for word in ["bars", "hbars"] {
        assert_eq!(at(word, "10 20", "15", 0.5), [], "{word}");
        assert_eq!(at(word, "10 20", "15", 1.0), [(40.0, 90.0)], "{word}");
        assert_eq!(at(word, "-10 -2", "-6", 1.0), [(90.0, 140.0)], "{word}");
        assert_eq!(at(word, "-10 -2", "-6", 0.2), [], "{word}");
        assert_eq!(at(word, "-10 10", "-5", 1.0), [(65.0, 90.0)], "{word}");
        assert_eq!(at(word, "50 0", "20", 1.0), [(100.0, 140.0)], "{word}");
    }
}

#[test]
fn the_number_of_a_row_that_runs_left_keeps_clear_of_its_name() {
    for value in ["-10", "[-10]"] {
        let mut m = load(&format!(
            "/scene {{ [60 20 120 60] [-10 10] [0 1] plotframe
               [{value}] << /Names [(Rent)] /Size 10 >> hbars }} def"
        ));
        m.set_text_check(true);
        m.render_at(0.0).unwrap();
        let text = m.frame_text();
        let of = |s: &str| text.iter().find(|t| t.text == s).unwrap().bbox;
        // The name ends at the frame's left edge, the number starts right of
        // zero, half-way across.
        assert!(of("Rent")[2] <= 60.0, "{value}: {text:?}");
        assert!(of("-10")[0] > 120.0, "{value}: {text:?}");
    }
}

#[test]
fn a_heatmaps_range_may_run_backward() {
    for (values, up, down) in [
        ("1 10 100", "1 100 /log", "100 1 /log"),
        ("0 5 10", "0 10", "10 0"),
    ] {
        let grey = |range: &str| -> Vec<f64> {
            let cells = filled(&format!(
                "[[{values}]] [40 0 90 30] << /Range [{range}] /Gap 0 /Roles [[0 0 0] [1 1 1]] >> heatmap"
            ));
            cells.iter().map(|c| (c[4] * 100.0).round()).collect()
        };
        assert_eq!(grey(up)[0], 0.0);
        assert_eq!(grey(up)[2], 100.0);
        let mut back = grey(down);
        back.reverse();
        assert_eq!(back, grey(up));
    }
}

#[test]
fn a_turned_pixel_face_has_the_size_any_turned_face_has() {
    // It failed with an undefinedresult (#824): the face's own matrix has a
    // zero where its unit is read.
    let turned = "/Turned /Phosphor pixelface dup length dict copy
        dup /FontName /Turned put dup /FontMatrix [0 0.0625 -0.0625 0 0 0] put definefont pop";
    let size = |face: &str| eval_at(turned, &format!("{face} setfont fontsize =="), 0.0);
    assert_eq!(
        nums(&size("/Turned findfont 40 scalefont")),
        nums(&size("/Helvetica findfont [0 40 -40 0 0 0] makefont"))
    );
    assert_eq!(nums(&size("/Phosphor pixelface 40 scalefont")), [40.0]);
    eval_at(turned, "/Turned 40 face (AB) [50 20 90 90] /c showin", 0.0);
}

#[test]
fn hbars_take_the_same_ease_and_any_curve_draws() {
    // `hbars` takes `bars`' /Ease: half-way through a linear rise a row is
    // half its length (cubic-out: seven eighths).
    let right = |ease: &str| {
        let mut m = load(&format!(
            "/scene {{ [20 10 160 100] [0 100] [0 1] plotframe
               [100] << /Grow 0.5 /Stagger 0 /Values false {ease} >> hbars }} def"
        ));
        let f = m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
        let y = 60;
        (0..f.width)
            .rev()
            .find(|&x| {
                let o = ((y * f.width + x) * 4) as usize;
                f.premultiplied[o..o + 3].iter().any(|c| *c > 8)
            })
            .map_or(0, |x| x + 1)
    };
    assert!(
        (right("/Ease /linear") as i32 - 100).abs() <= 1,
        "{}",
        right("/Ease /linear")
    );
    assert!((right("") as i32 - 160).abs() <= 1, "{}", right(""));
    // Overshooting and undershooting curves, labels counting, draw at every
    // moment of the rise (a bar below its base is not drawn).
    for ease in ["/elastic-out", "/back-in", "/bounce-out", "/hold"] {
        for word in ["bars", "hbars"] {
            let mut m = load(&format!(
                "/scene {{ [20 10 160 100] [0 100] [0 100] plotframe
                   [40 90] << /Grow 0 2 ramp /Ease {ease} /Count true >> {word} }} def"
            ));
            for k in 0..=20 {
                m.render_at(k as f64 * 0.1)
                    .unwrap_or_else(|e| panic!("{word} {ease} at {k}: {e}"));
            }
        }
    }
}

// --- tracking, the height of capitals, and lines stacked by textflow (#34) ---

/// A movie of `w` by `h` that draws in white.
fn sized(w: u32, h: u32, body: &str) -> Movie {
    Movie::load(
        &format!(
            "<< /Size [{w} {h}] /Duration 4 /FPS 30 /Background [0 0 0] >> animation /pktype use\n{}",
            body.replace("/scene {", "/scene { 1 1 1 setrgbcolor")
        ),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// What `expr` prints in setup, on a canvas of `w` by `h`.
fn printed(w: u32, h: u32, expr: &str) -> String {
    sized(w, h, &format!("{expr}\n/scene {{ }} def")).take_output()
}

/// The ink of a frame in canvas units, y up: left, bottom, right, top.
fn ink_box(m: &mut Movie, t: f64) -> [f64; 4] {
    let f = m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    let h = f64::from(f.height);
    let (x0, y0, x1, y1, _) = ink(&f).expect("something is drawn");
    [
        f64::from(x0),
        h - f64::from(y1),
        f64::from(x1),
        h - f64::from(y0),
    ]
}

#[test]
fn capheight_is_the_height_the_capitals_are_drawn_at() {
    for face in [
        "Helvetica-Bold",
        "Times-Roman",
        "Courier-Bold",
        "Bookman-Demi",
        "AvantGarde-Demi",
    ] {
        let set = format!("/{face} 200 face");
        let cap = nums(&printed(400, 300, &format!("{set} capheight ==")))[0];
        let mut m = sized(
            400,
            300,
            &format!("/scene {{ {set} 50 50 moveto (H) show }} def"),
        );
        let b = ink_box(&mut m, 0.0);
        assert!((b[3] - 50.0 - cap).abs() <= 1.0, "{face}: {cap} but {b:?}");
    }
    // Whatever the coordinates are turned or scaled by, and it leaves the
    // font, the current point and the path as they were.
    let out = printed(
        400,
        300,
        "/Helvetica 50 face capheight 30 rotate 3 1 scale capheight sub abs 0.001 lt ==
         7 8 moveto capheight pop currentpoint == == fontsize 50 sub abs 0.001 lt ==",
    );
    let v: Vec<&str> = out.split_whitespace().collect();
    assert_eq!((v[0], v[3]), ("true", "true"), "{out}");
    assert!((v[1].parse::<f64>().unwrap() - 8.0).abs() < 0.01, "{out}");
    // A face without outlines: the 0.72 the boxed words use, also when it
    // says how far it ascends, which is not how tall its capitals are.
    let out = eval_at(
        "/bits << /FontType 3 /Ascent 1000 /FontMatrix [0.001 0 0 0.001 0 0] /FontBBox [0 0 0 0]
           /Encoding 256 array 0 1 255 { 1 index exch /.notdef put } for
           /BuildChar { pop pop 500 0 0 0 500 500 setcachedevice 0 0 500 500 rectfill } >> def
         /Bits bits definefont pop",
        "/Bits findfont 50 scalefont setfont capheight ==",
        0.0,
    );
    assert!((nums(&out)[0] - 36.0).abs() < 0.01, "{out}");
}

/// Every face there is: PSCat's own (as it lists them), the seven drawn faces
/// of `lib/fonts`, and the pixel faces of `pixelface`, with a variant of one.
const ALL_FACES: &str = "/pkpixel use
  [ (circuitry) (confetti) (constellation) (lapidary) (marquee) (neon) (stitchwork) ]
    { (lib/fonts/) exch strcat (.ps) strcat 60 dict begin run end } forall
  .pxfaces { pop pixelface pop } forall
  /Phosphor-Round /Phosphor << /DotShape /round >> pixelvariant
  /faces 200 dict def
  (*) { cvn faces exch true put } 100 string /Font resourceforall
  FontDirectory { pop faces exch true put } forall";

#[test]
fn fontsize_is_the_size_that_was_set_in_every_face() {
    // Each way a size is set: `face`, `scalefont`, and scaled twice.
    let out = printed(
        100,
        100,
        &format!(
            "{ALL_FACES} faces {{ pop /f exch def
               [ 7 12.3 40 133.7 ] {{ /s exch def
                 f s face fontsize
                 f findfont s scalefont setfont fontsize
                 f findfont 4 scalefont s 4 div scalefont setfont fontsize
                 3 {{ s div 1 sub abs 1e-6 gt {{ f = s = }} if }} repeat
               }} forall }} forall
             faces length = [ /Phosphor /Phosphor-Round /Diode5 /Neon /Helvetica ] {{ faces exch known = }} forall"
        ),
    );
    let v: Vec<&str> = out.lines().collect();
    let (count, known) = (v[v.len() - 6], &v[v.len() - 5..]);
    assert_eq!(known, ["true"; 5], "{out}");
    assert!(count.parse::<usize>().unwrap() > 70, "{out}");
    assert_eq!(v.len(), 6, "wrong in: {out}");
}

#[test]
fn fontsize_of_an_outline_face_is_the_same_number_as_ever() {
    // To the last bit, at sizes no one would type: positions come from it.
    let out = printed(
        640,
        360,
        &format!(
            "{ALL_FACES} /n 0 def faces {{ pop dup .pxfaces exch known 1 index /Phosphor-Round eq or {{ pop }} {{
               /f exch def [ 0.1 7 3 div 41.7 1000 7 div ] {{ f exch face
                 fontsize currentfont /FontMatrix get 0 get 1000 mul eq {{ /n n 1 add def }} {{ f = }} ifelse }} forall
               (Hello) [0 0 317 91] f fitface
               fontsize currentfont /FontMatrix get 0 get 1000 mul eq not {{ f = }} if
             }} ifelse }} forall n 250 gt ="
        ),
    );
    assert_eq!(out, "true\n");
}

#[test]
fn a_type_3_font_that_is_not_registered_is_taken_as_1000_to_the_em() {
    let out = printed(
        100,
        100,
        "/pkpixel use /Phosphor pixelface pop
         /bits << /FontType 3 /FontMatrix [0.001 0 0 0.001 0 0] /FontBBox [0 0 0 0]
           /Encoding 256 array 0 1 255 { 1 index exch /.notdef put } for
           /BuildChar { pop pop 500 0 0 0 500 500 setcachedevice } >> def
         /Bits bits definefont pop /Bits 30 face fontsize =
         /Other bits dup length 1 add dict copy dup /FontName /Nowhere put definefont pop
         /Other 30 face fontsize = FontDirectory /Nowhere known =",
    );
    assert_eq!(out, "30.0\n30.0\nfalse\n");
}

#[test]
fn type_in_a_pixel_face_is_placed_as_in_any_other() {
    // `body` at 32 units (16 to the em, so capitals 20 tall) in a 400x300 page.
    let ink = |body: &str| {
        let mut m = sized(
            400,
            300,
            &format!(
                "/pkpixel use /Phosphor pixelface pop /scene {{ 1 setgray /Phosphor 32 face {body} }} def"
            ),
        );
        assert!(ink_at(&mut m, 3.0).is_some(), "nothing on the page: {body}");
        ink_box(&mut m, 3.0)
    };
    // Lines 1.3 sizes apart, the first at the top of the box.
    let two = ink("(HH\\nHH) [ 40 40 320 220 ] /left paragraph");
    let one = ink("(HH) [ 40 40 320 220 ] /left paragraph");
    assert!((one[3] - 260.0).abs() <= 4.0, "{one:?}");
    assert!(
        (one[1] - two[1] - 32.0 * 1.3).abs() <= 1.0,
        "{one:?} {two:?}"
    );
    // In the middle of a box, whichever word puts it there.
    for put in ["showin", "placetext (HH) show"] {
        let b = ink(&format!("(HH) [ 40 40 320 220 ] /c {put}"));
        assert!(((b[1] + b[3]) / 2.0 - 150.0).abs() <= 2.0, "{put}: {b:?}");
    }
    // The box of a string holds it, and its rule is just below.
    let b = nums(&printed(
        400,
        300,
        "/pkpixel use /Phosphor pixelface pop /Phosphor 32 face 40 100 moveto (Hg) textbox ==",
    ));
    let i = ink("40 100 moveto (Hg) show");
    assert!(b[1] <= i[1] + 1.0 && b[1] + b[3] >= i[3], "{b:?} {i:?}");
    assert!((b[3] - 32.0 * 0.98).abs() < 0.01, "{b:?}");
    let u = ink("40 100 moveto (HH) textbox 1 underline");
    assert!(u[1] > 88.0 && u[3] < 96.0, "{u:?}");
    // The caret of `typewrite`, an emoji and a sign are as tall as the type.
    for draw in ["(H) 0.99 typewrite", "/heart emoji", "/times sym"] {
        let b = ink(&format!("40 100 moveto {draw}"));
        assert!(b[1] > 88.0 && b[3] < 136.0, "{draw}: {b:?}");
    }
}

#[test]
fn a_lines_box_is_what_its_capitals_cover_whatever_its_side_and_tracking() {
    // Round letters at the ends, whose bearings differ from the straight ones.
    for align in ["left", "center", "right"] {
        for (text, size, track) in [
            ("OTTO", "", 0.0),
            ("OTTO", "", 0.3),
            ("HO", "/Size 60", 0.0),
            ("JAZZ", "/Size 40", 0.5),
            ("  OTTO ", "/Size 60", 0.25),
            ("TIGHT", "", -0.06),
        ] {
            let flow = format!(
                "/l [ ({text}) ] [ 40 30 320 240 ] << /Align /{align} /Track {track} {size} >> textflow 0 get def"
            );
            let b = nums(&printed(400, 300, &format!("{flow} l /Box get ==")));
            let mut m = sized(400, 300, &format!("{flow} /scene {{ l showline }} def"));
            let i = ink_box(&mut m, 0.0);
            let why = format!("({text}) {align} {track}: box {b:?}, ink {i:?}");
            assert!((b[0] - i[0]).abs() <= 1.0, "{why}");
            assert!((b[0] + b[2] - i[2]).abs() <= 1.0, "{why}");
            // The bowl of an O or a J goes a little past the line and the capitals.
            let over = 0.02 * b[3] + 1.0;
            assert!((b[1] - i[1]).abs() <= over, "{why}");
            assert!((b[1] + b[3] - i[3]).abs() <= over, "{why}");
            let side = match align {
                "left" => b[0] - 40.0,
                "right" => b[0] + b[2] - 360.0,
                _ => b[0] + b[2] / 2.0 - 200.0,
            };
            assert!(side.abs() < 0.01, "{why}");
        }
    }
}

#[test]
fn a_lines_box_holds_overhanging_and_pixel_letters() {
    // Tight tracking: the last letter is not the one that reaches furthest.
    // A pixel face has no outlines, and an emoji is a picture.
    for (font, text, track) in [
        ("Palatino-Italic", "off.", "-0.06"),
        ("Palatino-Italic", "off.", "0.2"),
        ("Palatino-Italic", ".joy", "-0.08"),
        ("Times-Italic", "Wolf!", "-0.1"),
        ("Phosphor", "READY", "0"),
        ("Phosphor", "READY", "0.2"),
        ("Helvetica", "OTTO\u{a0}", "0"),
        ("Helvetica", "\u{a0}OTTO \u{2003}", "0.1"),
        ("Helvetica-Bold", "GO \u{1F389}", "0"),
        ("Helvetica-Bold", "GO \u{1F389}", "0.1"),
    ] {
        for align in ["left", "right"] {
            let flow = format!(
                "/pkpixel use /Phosphor pixelface pop /l [ ({text}) ] [ 100 50 300 700 ] << /Role /{font} /Track {track} /Align /{align} >> textflow 0 get def"
            );
            let b = nums(&printed(500, 800, &format!("{flow} l /Box get ==")));
            let mut m = sized(500, 800, &format!("{flow} /scene {{ l showline }} def"));
            let i = ink_box(&mut m, 0.0);
            let why = format!("{font} ({text}) {track} {align}: box {b:?}, ink {i:?}");
            // A pixel's advance has a clear column in it.
            let near = if font == "Phosphor" {
                0.2 * b[3] + 1.0
            } else {
                2.0
            };
            assert!((b[2] - 300.0).abs() < 0.01, "{why}");
            assert!(i[0] >= 98.0 && i[0] <= 100.0 + near, "{why}");
            assert!(i[2] <= 402.0 && i[2] >= 400.0 - near, "{why}");
        }
    }
}

#[test]
fn a_line_tracked_anew_keeps_its_side_whichever_letter_ends_it() {
    // At -0.06 the second f is the furthest right; from about 0 the full stop.
    for align in ["left", "right", "center"] {
        let mut m = sized(
            1100,
            800,
            &format!(
                "/l [ (off.) ] [ 400 50 300 700 ] << /Role /Palatino-Italic /Track -0.06 /Align /{align} >> textflow 0 get def
                 /scene {{ l /whole 0 << /Motion /fade /Track 0 5 ramp 0.3 mul 0.1 sub >> kinetic }} def"
            ),
        );
        for t in [1.0, 2.0, 3.0, 4.0] {
            let i = ink_box(&mut m, t);
            let off = match align {
                "left" => i[0] - 400.0,
                "right" => i[2] - 700.0,
                _ => (i[0] + i[2]) / 2.0 - 550.0,
            };
            assert!(off.abs() <= 2.0, "{align} at {t}: {i:?}");
        }
    }
}

/// The boxes of a flow, one per line.
fn flow_boxes(w: u32, h: u32, flow: &str) -> Vec<Vec<f64>> {
    printed(w, h, &format!("{flow} {{ /Box get == }} forall"))
        .lines()
        .map(nums)
        .collect()
}

#[test]
fn a_flow_stacks_lines_by_the_gap_and_fits_any_box() {
    for (w, h) in [(1280, 720), (1080, 1080), (1080, 1920), (300, 1200)] {
        let page = [30.0, 20.0, f64::from(w) - 60.0, f64::from(h) - 40.0];
        let b = flow_boxes(
            w,
            h,
            "[ (WE MAKE) (THINGS) (THAT MOVE) ] canvasbox 30 20 insetxy << /Gap 24 >> textflow",
        );
        assert_eq!(b.len(), 3);
        for (k, l) in b.iter().enumerate() {
            // Fitted lines are one block: the same edges, all the way down.
            assert!((l[0] - page[0]).abs() < 0.01, "{w}x{h}: {b:?}");
            assert!((l[2] - b[0][2]).abs() < 0.01, "{w}x{h}: {b:?}");
            assert!(l[2] <= page[2] + 0.01, "{w}x{h}: {b:?}");
            if k > 0 {
                let gap = b[k - 1][1] - (l[1] + l[3]);
                assert!((gap - 24.0).abs() < 0.01, "{w}x{h}: gap {gap}");
            }
        }
        assert!((b[0][1] + b[0][3] - page[1] - page[3]).abs() < 0.01);
        assert!(b[2][1] >= page[1] - 0.01, "{w}x{h}: {b:?}");
        // It fills one way or the other.
        let full = (b[0][2] - page[2]).abs() < 0.01 || (b[2][1] - page[1]).abs() < 0.01;
        assert!(full, "{w}x{h}: {b:?}");
    }
}

#[test]
fn a_flow_in_a_pixel_face_is_drawn_where_its_boxes_are() {
    // The pixels painted, against each line's /Box (#863).
    for (face, rows) in [
        ("Phosphor", 10.0),
        ("Phosphor-Scan", 10.0),
        ("Pinpoint-Draft", 7.0),
        ("Pinpoint-NLQ", 7.0),
        ("Pinpoint-Sparse", 7.0),
        ("Diode7", 7.0),
        ("Diode5", 5.0),
    ] {
        let page = [20.0, 30.0, 520.0, 330.0];
        let flow = |items: &str| {
            format!(
                "/pkpixel use /{face} pixelface pop
                 /f [ {items} ] [ 20 30 520 330 ] << /Role /{face} /Gap 12 >> textflow def"
            )
        };
        let lines = |items: &str, n: usize| -> Vec<([f64; 4], Vec<f64>)> {
            let boxes = printed(600, 400, &(flow(items) + " f { /Box get == } forall"));
            let line = |k: usize| {
                let scene = format!("{} /scene {{ f {k} get showline }} def", flow(items));
                let ink = ink_box(&mut sized(600, 400, &scene), 0.0);
                (ink, nums(boxes.lines().nth(k).unwrap()))
            };
            (0..n).map(line).collect()
        };
        for (ink, b) in lines("(NIGHT) (BUS)", 2) {
            // Within the part of a row that a round dot leaves dark.
            let near = 1.5 + 0.2 * b[3] / rows;
            assert!((ink[1] - b[1]).abs() < near, "{face}: {ink:?} {b:?}");
            assert!((ink[3] - b[1] - b[3]).abs() < near, "{face}: {ink:?} {b:?}");
        }
        // Descenders hang in the gap, which opens for them, and the last
        // line's stay in the box.
        let l = lines("(gypsy) (HAT) (jumpy,)", 3);
        for k in 0..2 {
            assert!(l[k].0[1] > l[k + 1].0[3], "{face}: {k} {l:?}");
        }
        for (ink, _) in &l {
            assert!(ink[1] > page[1] - 1.5, "{face}: {l:?}");
            assert!(ink[3] < page[1] + page[3] + 1.5, "{face}: {l:?}");
        }
        // `capheight` is that height, and turned coordinates change nothing.
        let set = format!("/pkpixel use /{face} pixelface 90 scalefont setfont");
        let v = nums(&printed(
            9,
            9,
            &format!("{set} capheight == 30 rotate 2 1 scale capheight =="),
        ));
        let mut m = sized(
            400,
            300,
            &format!("{set} /scene {{ {set} 50 50 moveto (H) show }} def"),
        );
        let h = ink_box(&mut m, 0.0)[3] - 50.0;
        assert!(
            (h - v[0]).abs() < 1.5 + 0.2 * v[0] / rows,
            "{face}: {v:?} {h}"
        );
        assert!((v[0] - v[1]).abs() < 1e-6, "{face}: {v:?}");
    }
    // Drawn taller than wide: its own height. Upside down there is none to
    // tell, and the 0.72 of the boxed words stands.
    for (matrix, cap) in [("[50 0 0 80 0 0]", 80.0), ("[50 0 0 -50 0 0]", 36.0)] {
        let set = format!("/pkpixel use /Diode5 pixelface {matrix} makefont setfont");
        let v = nums(&printed(9, 9, &format!("{set} capheight ==")));
        assert!((v[0] - cap).abs() < 1e-6, "{matrix}: {v:?}");
    }
}

#[test]
fn fitted_lines_share_their_edges_in_a_wide_box_too() {
    // Where a short line alone would be held by the box's height.
    for (items, w, h) in [
        ("(IT) (MOVES)", 1760, 920),
        ("(IT) (MOVES)", 920, 920),
        ("(WE MAKE) (THINGS)", 760, 120),
        ("(IT) (HAPPENED)", 760, 360),
        ("(IT) (HAPPENED)", 360, 760),
    ] {
        let b = flow_boxes(
            w,
            h,
            &format!("[ {items} ] [ 0 0 {w} {h} ] << /Gap 10 >> textflow"),
        );
        assert!((b[0][2] - b[1][2]).abs() < 0.01, "{items} {w}x{h}: {b:?}");
        assert!(b[1][1] > -0.01, "{items} {w}x{h}: {b:?}");
    }
    // One line alone still fills the lower box.
    let b = flow_boxes(900, 90, "[ (IT) ] [ 0 0 900 90 ] /display textflow");
    assert!((b[0][3] - 90.0).abs() < 0.01, "{b:?}");
}

#[test]
fn tracking_keeps_a_combining_accent_on_its_letter() {
    // The same word with its accents composed and as marks of their own.
    let ink = |text: &str, draw: &str| {
        let mut m = sized(
            800,
            400,
            &format!(
                "/l [ ({text}) ] [ 20 20 700 300 ] << /Size 60 /Track 0.5 >> textflow 0 get def
                 /scene {{ l {draw} }} def"
            ),
        );
        ink_box(&mut m, 1.0)
    };
    for draw in [
        "showline",
        "/whole 0 /fade kinetic",
        "/glyphs 0 /fade kinetic",
    ] {
        let one = ink("\u{c9}T\u{c9}", draw);
        let two = ink("E\u{301}TE\u{301}", draw);
        for k in [0, 2] {
            assert!((one[k] - two[k]).abs() <= 4.0, "{draw}: {one:?} {two:?}");
        }
    }
}

#[test]
fn a_flows_options_are_the_stacks_or_a_lines_own() {
    // A slot keeps its height, a line with a /Size its size, while fitted
    // lines give way; a line's own option beats the stack's.
    let b = flow_boxes(
        600,
        300,
        "[ (BIG) [ (small print) << /Role /body /Size 20 /Gap 5 /Align /right >> ] 6 (WORDS) ]
         [ 0 0 600 300 ] << /Gap 12 >> textflow",
    );
    let cap = nums(&printed(600, 300, "/body 20 face capheight =="))[0];
    assert!((b[1][3] - cap).abs() < 0.01, "{b:?}");
    assert!((b[1][0] + b[1][2] - 600.0).abs() < 0.01, "{b:?}");
    assert!((b[0][1] - b[1][1] - b[1][3] - 5.0).abs() < 0.01, "{b:?}");
    // As wide as the lines together: from the left one's edge to the right one's.
    assert!(
        b[2][0].abs() < 0.01 && (b[2][2] - 600.0).abs() < 0.01,
        "{b:?}"
    );
    let c = flow_boxes(
        600,
        300,
        "[ (BIG) 6 ] [ 0 0 600 300 ] << /Size 50 /Align /center >> textflow",
    );
    assert_eq!((c[1][0], c[1][2]), (c[0][0], c[0][2]), "{c:?}");
    assert!((b[2][3] - 6.0).abs() < 0.01, "{b:?}");
    assert!(b[3][1].abs() < 0.01, "{b:?}");
    // A slot with a gap of its own.
    let c = flow_boxes(
        600,
        300,
        "[ (A) [ 6 << /Gap 40 >> ] ] [ 0 0 600 300 ] << /Size 50 >> textflow",
    );
    assert!((c[0][1] - c[1][1] - 46.0).abs() < 0.01, "{c:?}");
    // Down the box: /VAlign.
    let at = |v: &str| {
        let b = flow_boxes(
            600,
            300,
            &format!("[ (A) (B) ] [ 0 0 600 300 ] << /Size 40 /Gap 10 /VAlign /{v} >> textflow"),
        );
        (300.0 - b[0][1] - b[0][3], b[1][1])
    };
    let (top, middle, bottom) = (at("top"), at("middle"), at("bottom"));
    assert!(top.0.abs() < 0.01 && bottom.1.abs() < 0.01);
    assert!((middle.0 - middle.1).abs() < 0.01, "{middle:?}");
    // One size for all the fitted lines: that of the widest.
    let s = nums(&printed(
        600,
        300,
        "[ (NO) (YESTERDAY) ] [ 0 0 600 300 ] << /OneSize true >> textflow { /Size get == } forall
         [ (YESTERDAY) ] [ 0 0 600 300 ] /display textflow 0 get /Size get ==",
    ));
    assert!(
        (s[0] - s[1]).abs() < 1e-6 && (s[1] - s[2]).abs() < 1e-6,
        "{s:?}"
    );
}

#[test]
fn a_flow_copes_with_empty_long_and_crowded_lines() {
    // An empty line keeps its place in the list and takes no room.
    let full = flow_boxes(
        600,
        600,
        "[ (ONE) (TWO) ] [ 0 0 600 600 ] /display textflow",
    );
    let gone = flow_boxes(
        600,
        600,
        "[ () (ONE) (  ) (TWO) () ] [ 0 0 600 600 ] /display textflow",
    );
    assert_eq!((&gone[1], &gone[3]), (&full[0], &full[1]));
    assert_eq!((gone[0][2], gone[2][3]), (0.0, 0.0));
    let mut m = sized(
        600,
        600,
        "/f [ () 20 ( ) ] [ 0 0 600 600 ] /display textflow def
         /scene { f { showline } forall f { /glyphs 0.1 /pop kinetic } forall f { placeline show } forall } def",
    );
    assert!(ink_at(&mut m, 1.0).is_none());
    assert_eq!(
        printed(9, 9, "[ ] canvasbox /display textflow length =="),
        "0\n"
    );
    // A box closed to nothing (one that opens, on its first frame).
    for b in ["[ 0 0 0 0 ]", "[ 0 0 100 0 ]", "[ 0 0 0 100 ]"] {
        let mut m = sized(
            60,
            60,
            &format!(
                "/scene {{ [ (A) [ (B) << /Size 9 >> ] 4 ] {b} /display textflow {{ showline }} forall }} def"
            ),
        );
        m.render_at(0.0).unwrap_or_else(|e| panic!("{b}: {e}"));
    }
    // Lines that would overlap: a gap below 0 is taken as it is given.
    let b = flow_boxes(
        800,
        400,
        "[ (AAA) (BBB) ] [ 0 0 760 360 ] << /Size 50 /Gap -10 >> textflow",
    );
    assert!((b[0][1] - b[1][1] - b[1][3] + 10.0).abs() < 0.01, "{b:?}");
    // A line with a /Size that is too long for the box is made to fit it.
    let b = flow_boxes(
        200,
        600,
        "[ (a line much too long at this size) ] [ 10 0 180 600 ] << /Size 40 >> textflow",
    );
    assert!((b[0][2] - 180.0).abs() < 0.01, "{b:?}");
    // One letter does not take the whole stack's height from the rest.
    let b = flow_boxes(
        600,
        300,
        "[ (I) (REMEMBER) ] [ 0 0 600 300 ] /display textflow",
    );
    assert!(b[1][3] > 30.0 && b[0][2] < b[1][2], "{b:?}");
    // More than fits at any proportion: everything gives way together, inside.
    let s = "[ (A) (B) (C) (D) (E) ] [ 0 0 600 100 ] << /Size 60 /Gap 20 >> textflow";
    let b = flow_boxes(600, 100, s);
    assert!(b[4][1].abs() < 0.01 && b[4][3] > 5.0, "{b:?}");
}

#[test]
fn a_fitted_line_changes_smoothly_as_its_box_and_neighbours_do() {
    // The three ways a stack is made to fit meet without a jump.
    let out = printed(
        600,
        600,
        "0 1 200 { /i exch def
           [ (HEAD) [ (label) << /Size 30 >> ] (MORE) ] [ 0 0 600 600 i 2.9 mul sub ] << /Gap 10 >> textflow
           { /Size get == } forall } for",
    );
    let v = nums(&out);
    for w in v.windows(6) {
        assert!(w[3] <= w[0] + 1e-6, "never larger in a lower box: {w:?}");
        assert!((w[3] - w[0]).abs() < 9.0, "a jump: {w:?}");
    }
    assert!(v[v.len() - 1] > 0.0);
}

#[test]
fn accents_and_descenders_hang_in_the_gap_until_it_is_half_full() {
    // Those of the first and the last line stay inside the box.
    for valign in ["top", "middle", "bottom"] {
        let mut m = sized(
            600,
            300,
            &format!(
                "/f [ (ÉTÉ) (gyp) ] [ 40 40 520 220 ] << /VAlign /{valign} >> textflow def /scene {{ f {{ showline }} forall }} def"
            ),
        );
        let b = ink_box(&mut m, 0.0);
        assert!(
            b[1] >= 38.0 && b[3] <= 262.0 && b[3] - b[1] > 210.0,
            "{valign}: {b:?}"
        );
    }
    let gap = |a: &str, b: &str, g: f64| {
        let b = flow_boxes(
            800,
            2000,
            &format!("[ ({a}) ({b}) ] [ 0 0 800 2000 ] << /Size 100 /Gap {g} >> textflow"),
        );
        b[0][1] - b[1][1] - b[1][3]
    };
    assert!((gap("HAND", "HOT", 10.0) - 10.0).abs() < 0.01);
    // A round letter's overshoot, and a descender in a wide gap, move nothing.
    assert!((gap("OOO", "OOO", 10.0) - 10.0).abs() < 0.01);
    assert!((gap("gyp", "HOT", 60.0) - 60.0).abs() < 0.01);
    // A descender over an accent in a narrow one: kept half the gap apart.
    let g = gap("gyp", "ÉTÉ", 10.0);
    assert!(g > 30.0, "{g}");
    let mut m = sized(
        800,
        400,
        "/f [ (gyp) (ÉTÉ) ] [ 20 20 760 360 ] << /Size 100 /Gap 10 >> textflow def /scene { f { showline } forall } def",
    );
    let f = m.render_at(0.0).unwrap();
    let rows: Vec<bool> = (0..f.height)
        .map(|y| (0..f.width).any(|x| f.premultiplied[((y * f.width + x) * 4) as usize] > 8))
        .collect();
    let first = rows.iter().position(|r| *r).unwrap();
    // The first clear rows below the descenders: the next are the accent's own.
    let below = &rows[first..];
    let down = below.iter().position(|r| !*r).unwrap();
    let clear = below[down..].iter().position(|r| *r).unwrap();
    assert!((4..=6).contains(&clear), "{clear} clear rows");
}

#[test]
fn tracked_kinetic_text_ends_as_the_line_and_starts_empty() {
    let flow = "/l [ (MANY O WORDS) ] [ 20 20 360 200 ] << /Track 0.18 /Align /center >> textflow 0 get def";
    let mut plain = sized(400, 240, &format!("{flow} /scene {{ l showline }} def"));
    let rest = pixels(&mut plain, 0.0);
    for unit in ["glyphs", "words", "whole"] {
        for spec in [
            "[/mask-up 0.4]",
            "/pop",
            "<< /Motion /pop /Vector true >>",
            "<< /Motion /spin /Vector true /Track 0.18 >>",
        ] {
            let mut m = sized(
                400,
                240,
                &format!(
                    "{flow} /scene {{ l /{unit} 0.05 {spec} kinetic count 0 ne {{ (left) print }} if }} def"
                ),
            );
            assert!(ink_at(&mut m, 0.0).is_none(), "{unit} {spec}");
            assert!(ink_at(&mut m, 0.2).is_some(), "{unit} {spec}");
            let f = m.render_at(3.0).unwrap();
            let far = f
                .premultiplied
                .iter()
                .zip(&rest)
                .map(|(a, b)| a.abs_diff(*b))
                .max();
            assert!(far <= Some(1), "{unit} {spec}: {far:?}");
            assert_eq!(m.take_output(), "", "{unit} {spec}");
        }
    }
    // `placeline` leaves the text for words that do not track it, and places
    // it for that: still about the line's middle.
    let mut m = sized(
        400,
        240,
        &format!("{flow} /scene {{ l placeline show }} def"),
    );
    let (b, i) = (ink_box(&mut plain, 0.0), ink_box(&mut m, 0.0));
    assert!(
        (b[0] + b[2] - i[0] - i[2]).abs() <= 2.0 && i[2] - i[0] < b[2] - b[0],
        "{b:?} {i:?}"
    );
    // Without tracking it is what it was: the same as the plain string.
    for unit in ["glyphs", "words", "whole"] {
        let scene = |spec: &str| {
            format!(
                "/scene {{ /Helvetica 30 face 20 50 moveto (plain and simple) /{unit} 0.05 {spec} kinetic }} def"
            )
        };
        let mut a = sized(400, 240, &scene("/rise"));
        let mut b = sized(400, 240, &scene("<< /Motion /rise /Track 0 >>"));
        assert!(pixels(&mut a, 0.4) == pixels(&mut b, 0.4), "{unit}");
    }
}

#[test]
fn a_tracked_paragraph_is_wrapped_and_aligned_with_its_tracking() {
    for (align, side) in [("left", 0), ("right", 2)] {
        let mut m = sized(
            400,
            400,
            &format!(
                "/scene {{ /Helvetica-Bold 20 face
                   (HHHH HHH HHHHH HH HHHH HHHHH HHH HH HHHH HHHHH) [ 50 20 300 360 ] /{align}
                   /lines 0.1 << /Motion /fade /Track 0.4 >> kineticparagraph }} def"
            ),
        );
        let b = ink_box(&mut m, 3.0);
        assert!(b[0] >= 49.0 && b[2] <= 351.0, "{align}: {b:?}");
        let edge = [50.0, 0.0, 350.0][side];
        assert!((b[side] - edge).abs() <= 3.0, "{align}: {b:?}");
    }
}

#[test]
fn a_line_that_tracks_out_keeps_its_size_and_its_middle_and_never_steps_back() {
    let scene = |align: &str| {
        format!(
            "/l [ (HORIZON) ] [ 40 40 560 100 ] << /Size 36 /Align /{align} >> textflow 0 get def
             /scene {{ l /whole 0 << /Motion /fade /Track 0 3 /cubic-inout tween 0.02 0.5 between >> kinetic }} def"
        )
    };
    // The left and right edges of the ink to a fraction of a pixel, by how
    // much of the outermost columns is covered.
    let edges = |f: &Frame| {
        let col = |x: u32| -> f64 {
            (0..f.height)
                .map(|y| f64::from(f.premultiplied[((y * f.width + x) * 4) as usize]))
                .sum()
        };
        let cols: Vec<f64> = (0..f.width).map(col).collect();
        // H and N end in full-height stems: a covered column is the maximum.
        let peak = cols.iter().copied().fold(0.0, f64::max);
        let l = cols.iter().position(|c| *c > 0.5).unwrap();
        let r = cols.iter().rposition(|c| *c > 0.5).unwrap();
        (
            l as f64 + 1.0 - (cols[l] / peak).min(1.0),
            r as f64 + (cols[r] / peak).min(1.0),
        )
    };
    for align in ["left", "center", "right"] {
        let mut m = sized(640, 200, &scene(align));
        let mut last: Option<(f64, f64)> = None;
        for k in 20..90 {
            let f = m.render_at(f64::from(k) / 30.0).unwrap();
            let (_, y0, _, y1, _) = ink(&f).unwrap();
            assert!((26..=28).contains(&(y1 - y0)), "{align}: {} tall", y1 - y0);
            let (l, r) = edges(&f);
            match align {
                "left" => assert!((l - 40.0).abs() < 0.3, "{l}"),
                "right" => assert!((r - 600.0).abs() < 0.3, "{r}"),
                _ => assert!(((l + r) / 2.0 - 320.0).abs() < 0.3, "{l} {r}"),
            }
            if let Some((l0, r0)) = last {
                assert!(r - l >= r0 - l0 - 0.1, "{align}: narrower at frame {k}");
            }
            last = Some((l, r));
        }
    }
}

#[test]
fn the_flow_words_check_their_operands_and_leave_no_dictionary_open() {
    let line = "[ (A) ] canvasbox /display textflow 0 get";
    let cases = [
        ("[ /name ] canvasbox /display textflow".to_string(), 3),
        ("[ -3 ] canvasbox /display textflow".into(), 3),
        ("[ [ (A) ] ] canvasbox /display textflow".into(), 3),
        (
            "[ [ (A) << /Size (x) >> ] ] canvasbox /display textflow".into(),
            3,
        ),
        ("(A) canvasbox /display textflow".into(), 3),
        ("[ (A) ] [ 0 0 9 ] /display textflow".into(), 3),
        ("[ (A) ] canvasbox 3 textflow".into(), 3),
        ("[ (A) ] canvasbox << /Size 0 >> textflow".into(), 3),
        ("[ (A) ] canvasbox << /Align /centre >> textflow".into(), 3),
        ("[ (A) ] canvasbox << /Trak 0.1 >> textflow".into(), 3),
        (
            "[ [ (A) << /OneSize true >> ] ] canvasbox /display textflow".into(),
            3,
        ),
        (
            "[ [ (A) << /Turn 90 >> ] ] canvasbox /display textflow".into(),
            3,
        ),
        ("[ (A) ] canvasbox << /Turn 45 >> textflow".into(), 3),
        ("[ (A) ] canvasbox << /Turn /up >> textflow".into(), 3),
        ("[ (A) ] canvasbox << /Outline true >> textflow".into(), 3),
        ("[ (A) ] canvasbox << /Fill (x) >> textflow".into(), 3),
        (
            "(A) /glyphs 0.1 << /Motion /rise /Outline true >> kinetic".into(),
            4,
        ),
        (
            format!("{line} /glyphs 0.1 << /Motion /rise /Fill (x) >> kinetic"),
            4,
        ),
        (
            "(A) canvasbox /left /lines 0.1 << /Motion /rise /Fill (x) >> kineticparagraph".into(),
            6,
        ),
        ("(A) showline".into(), 1),
        ("1 dict showline".into(), 1),
        ("1 dict placeline".into(), 1),
        ("1 dict /glyphs 0.1 /rise kinetic".into(), 4),
        (
            "(A) /glyphs 0.1 << /Motion /rise /Track (x) >> kinetic".into(),
            4,
        ),
        (
            format!("{line} /glyphs 0.1 << /Motion /rise /Track (x) >> kinetic"),
            4,
        ),
        (
            "(A) canvasbox /left /lines 0.1 << /Motion /rise /Track (x) >> kineticparagraph".into(),
            6,
        ),
    ];
    for (call, operands) in cases {
        let out = eval_at(
            "",
            &format!(
                "/Helvetica 20 face 20 60 moveto countdictstack == mark (S) {{ {call} }} stopped == counttomark == countdictstack == cleartomark $error /errorname get =="
            ),
            0.0,
        );
        let v: Vec<&str> = out.lines().collect();
        assert_eq!(v[1], "true", "`{call}` fails");
        assert_eq!(v[0], v[3], "`{call}` leaves a dictionary open");
        assert_eq!(v[2], (1 + operands).to_string(), "`{call}`: operands");
        assert_eq!(v[4], "/typecheck", "`{call}`");
    }
}

#[test]
fn a_flow_is_pure_and_leaves_the_graphics_state_alone() {
    let flow = "[ (ONE) [ (two) << /Size 9 /Track 0.1 >> ] 4 ] canvasbox /display textflow";
    let out = printed(
        300,
        200,
        &format!(
            "/Courier 17 face 30 rotate 3 4 moveto {flow} fontsize == currentpoint exch == == count ==
             {{ /Box get == }} forall initmatrix {flow} {{ /Box get == }} forall"
        ),
    );
    let v: Vec<Vec<f64>> = out.lines().map(nums).collect();
    let near = |a: &[f64], b: &[f64]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
    assert!(
        near(&v[0], &[17.0]) && near(&v[1], &[3.0]) && near(&v[2], &[4.0]),
        "{out}"
    );
    assert_eq!(v[3], [1.0], "{out}");
    assert_eq!(v.len(), 10, "{out}");
    for k in 4..7 {
        assert!(near(&v[k], &v[k + 3]), "{out}");
    }
}

// --- a stack turned to read up or down its box, and outline type (#34) ---

#[test]
fn a_turned_lines_box_is_the_ink_on_the_page() {
    // The box is 200 by 640 on the page; the lines run along its height.
    for (font, text, track) in [
        ("Helvetica-Bold", "OTTO", "0"),
        ("Palatino-Italic", "off.", "-0.06"),
        ("Times-Italic", "Wolf!", "0.2"),
        ("Phosphor", "READY", "0.1"),
    ] {
        for turn in [90, -90] {
            for align in ["left", "center", "right"] {
                for size in ["", "/Size 60"] {
                    let flow = format!(
                        "/pkpixel use /Phosphor pixelface pop
                         /f [ ({text}) 10 (HH) ] [ 100 50 200 640 ] << /Role /{font} /Track {track} /Align /{align} /Turn {turn} {size} >> textflow def"
                    );
                    let b = nums(&printed(
                        500,
                        800,
                        &format!("{flow} f {{ /Box get == }} forall"),
                    ));
                    let (l, slot, second) = (&b[0..4], &b[4..8], &b[8..12]);
                    let mut m = sized(
                        500,
                        800,
                        &format!("{flow} /scene {{ f 0 get showline }} def"),
                    );
                    let i = ink_box(&mut m, 0.0);
                    let why = format!("{font} {turn} {align} {size}: {b:?}, ink {i:?}");
                    let near = if font == "Phosphor" {
                        0.2 * l[2] + 1.0
                    } else {
                        2.0
                    };
                    assert!((l[1] - i[1]).abs() <= near, "{why}");
                    assert!((l[1] + l[3] - i[3]).abs() <= near, "{why}");
                    // The capitals stand on the side away from the turn.
                    if font == "Helvetica-Bold" {
                        assert!((l[0] - i[0]).abs() <= 3.0, "{why}");
                        assert!((l[0] + l[2] - i[2]).abs() <= 3.0, "{why}");
                    }
                    // Where a line starts: the bottom reading up, the top down.
                    let (low, high) = (l[1] - 50.0, 690.0 - l[1] - l[3]);
                    let (start, end) = if turn == 90 { (low, high) } else { (high, low) };
                    match align {
                        "left" => assert!(start.abs() < 0.01, "{why}"),
                        "right" => assert!(end.abs() < 0.01, "{why}"),
                        _ => assert!((start - end).abs() < 0.01, "{why}"),
                    }
                    // The first line is the left one reading up, the right one down.
                    let order = [l[0], slot[0], second[0]];
                    assert!(
                        if turn == 90 {
                            order[0] < order[1] && order[1] < order[2]
                        } else {
                            order[0] > order[1] && order[1] > order[2]
                        },
                        "{why}"
                    );
                    assert!((slot[2] - 10.0).abs() < 0.01, "{why}");
                    for c in [l, slot, second] {
                        assert!(c[0] > 99.99 && c[0] + c[2] < 300.01, "{why}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_turned_stack_is_the_same_stack_on_a_turned_page() {
    // What an author wrote by hand: turn the page, and set the stack in the
    // box as it lies there.
    let items = "[ (Joy) 6 [ (of type) << /Track 0.1 /Outline 0.03 >> ] ]";
    for (turn, by_hand) in [
        (90, "250 40 translate 90 rotate"),
        (-90, "50 340 translate -90 rotate"),
    ] {
        for show in [
            "{ showline } forall",
            "0.2 { pop /glyphs 0.1 << /Motion /rise /Vector true /Fill 0 2 ramp >> kinetic } cascade",
            "{ /words 0.1 /pop kinetic } forall",
        ] {
            let mut a = sized(
                300,
                400,
                &format!(
                    "/f {items} [ 50 40 200 300 ] << /VAlign /middle /Align /center /Turn {turn} >> textflow def /scene {{ f {show} }} def"
                ),
            );
            let mut b = sized(
                300,
                400,
                &format!(
                    "/f {items} [ 0 0 300 200 ] << /VAlign /middle /Align /center >> textflow def /scene {{ {by_hand} f {show} }} def"
                ),
            );
            for t in [0.3, 0.6, 3.0] {
                let (a, b) = (pixels(&mut a, t), pixels(&mut b, t));
                assert!(a.iter().any(|v| *v > 0), "{turn} {show} {t}");
                let far = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max();
                // A stroke's edge has 16 levels, and a few ties fall either way.
                assert!(far <= Some(64), "{turn} {show} {t}: {far:?}");
                let off = a.iter().zip(&b).filter(|(a, b)| a.abs_diff(**b) > 16);
                assert!(off.count() < 40 * 4, "{turn} {show} {t}");
            }
        }
    }
}

#[test]
fn a_turned_line_turns_the_coordinates_back() {
    let flow = "/l [ (AB) ] [ 20 20 60 100 ] << /Turn 90 >> textflow 0 get def
        /m1 matrix currentmatrix def
        /same { true matrix currentmatrix m1 2 copy length exch length eq pop
          0 1 5 { dup 3 index exch get exch 2 index exch get sub abs 1e-6 lt 4 -1 roll and 3 1 roll } for pop pop } def
        motions /broken { pop /oops load } put";
    for call in [
        "l showline",
        "l /glyphs 0.1 /rise kinetic",
        "l /whole 0 << /Motion /pop /Vector true >> kinetic",
        "{ l /glyphs 0.1 /broken kinetic } stopped not { (no error) = } if clear",
    ] {
        let out = eval_at(
            flow,
            &format!(
                "/m1 matrix currentmatrix def /open countdictstack def /Courier 9 face
                 {call} same == countdictstack open sub == fontsize 20 gt =="
            ),
            0.05,
        );
        // The line's own font stays selected, as for one that is not turned.
        assert_eq!(out, "true\n0\ntrue", "{call}");
    }
    // `placeline` leaves them turned, for what is drawn with the text.
    let out = eval_at(
        flow,
        "/m1 matrix currentmatrix def gsave l placeline = same == 0 0 transform grestore
         [ 3 1 roll ] == l /Box get aload pop pop 3 -1 roll add exch transform [ 3 1 roll ] ==",
        0.0,
    );
    let v: Vec<&str> = out.lines().collect();
    assert_eq!(v[..2], ["AB", "false"]);
    let (a, b) = (nums(v[2]), nums(v[3]));
    assert!(
        (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01,
        "{out}"
    );
    // The current point ends where the text does, on the page.
    let p = nums(&eval_at(
        flow,
        "l showline currentpoint exch == == l /Box get aload pop == == == ==",
        0.0,
    ));
    let (x, y, bh, bw, by, bx) = (p[0], p[1], p[2], p[3], p[4], p[5]);
    assert!((x - bx - bw).abs() < 0.01, "{p:?}");
    assert!((y - by - bh).abs() < 0.1 * bh, "{p:?}");
}

#[test]
fn letters_stacked_upright_are_a_flow_of_letters() {
    for (w, h) in [(1280, 720), (720, 720), (720, 1280)] {
        for list in [
            "[ (T) (I) (M) (E) ]",
            "/Courier 9 face [ 0 0 moveto (TIME) { pop } eachglyph ]",
        ] {
            let b: Vec<Vec<f64>> = flow_boxes(
                w,
                h,
                &format!(
                    "{list} canvasbox 40 40 insetxy << /Align /center /OneSize true /Gap 12 >> textflow"
                ),
            );
            assert_eq!(b.len(), 4);
            let mid = f64::from(w) / 2.0;
            for c in &b {
                assert!((c[0] + c[2] / 2.0 - mid).abs() < 0.01, "{b:?}");
                assert!((c[3] - b[0][3]).abs() < 0.01, "one size: {b:?}");
            }
            for p in b.windows(2) {
                assert!((p[0][1] - p[1][1] - p[1][3] - 12.0).abs() < 0.01, "{b:?}");
            }
        }
    }
}

/// A line in white, from its options, drawn by `draw`, at time `t`.
fn set_line(face: &str, opts: &str, draw: &str, t: f64) -> Vec<u8> {
    let mut m = sized(
        420,
        200,
        &format!(
            "/pkpixel use /Phosphor pixelface pop
             /l [ (Roga 8&) ] [ 20 40 380 130 ] << /Role /{face} {opts} >> textflow 0 get def /scene {{ l {draw} }} def"
        ),
    );
    pixels(&mut m, t)
}

#[test]
fn outline_type_has_the_filled_types_edge_and_becomes_it() {
    for face in ["Helvetica-Bold", "Palatino-Italic", "Times-Roman"] {
        for track in ["", "/Track -0.04", "/Track 0.1"] {
            let at = |o: &str| set_line(face, &format!("{track} {o}"), "showline", 0.0);
            let plain = at("");
            // Plain type, to the byte, at either end of the numbers.
            for o in [
                "/Outline 0",
                "/Fill 1",
                "/Outline 0.03 /Fill 1",
                "/Outline 0.03 /Fill 1.2",
                "/Outline 0 /Fill 0.3",
            ] {
                assert!(at(o) == plain, "{face} {track} {o}");
            }
            let sum = |f: &[u8]| f.chunks(4).map(|p| u64::from(p[0])).sum::<u64>();
            let hollow = at("/Outline 0.02");
            assert!(at("/Fill 0") == hollow, "0.02 is the outline by default");
            assert!(at("/Outline 0.02 /Fill -0.3") == hollow, "{face}");
            // Half the outline lies outside the letter, and goes as it fills.
            let far_out = |f: &[u8]| {
                let lit = |i: usize| f[i * 4] > 40;
                let near = |i: usize| {
                    let (x, y) = ((i % 420) as i32, (i / 420) as i32);
                    (-1..=1).any(|dy| {
                        (-1..=1).any(|dx| {
                            let (x, y) = (x + dx, y + dy);
                            (0..420).contains(&x)
                                && (0..200).contains(&y)
                                && plain[(y * 420 + x) as usize * 4] > 0
                        })
                    })
                };
                (0..420 * 200).filter(|&i| lit(i) && !near(i)).count()
            };
            assert!(far_out(&at("/Outline 0.08")) > 50, "{face} {track}");
            assert_eq!(far_out(&at("/Outline 0.08 /Fill 0.9")), 0, "{face} {track}");
            assert!(sum(&hollow) * 10 < sum(&plain) * 9, "{face} {track}");
            assert!(sum(&hollow) * 20 > sum(&plain), "{face} {track}");
            // It fills steadily, and is not a step away from plain at the end.
            let mut last = sum(&hollow);
            for u in ["0.25", "0.5", "0.75", "0.95"] {
                let s = sum(&at(&format!("/Outline 0.02 /Fill {u}")));
                assert!(s > last, "{face} {track} {u}");
                last = s;
            }
            let end = at("/Outline 0.02 /Fill 0.995");
            let far = end.iter().zip(&plain).map(|(a, b)| a.abs_diff(*b)).max();
            assert!(far <= Some(24), "{face} {track}: {far:?}");
        }
    }
}

#[test]
fn the_corners_of_an_outline_come_to_a_point() {
    // Up the middle of a W: how far the outline runs from the counter's
    // corner into the letter, in thicknesses. A cut join stops well before 1.
    let frame = |look: &str| {
        let mut m = sized(
            700,
            600,
            &format!(
                "/l [ (W) ] [ 20 20 660 560 ] << /Role /AvantGarde-Demi {look} >> textflow 0 get def /scene {{ l showline }} def"
            ),
        );
        let b = ink_box(&mut m, 0.0);
        let f = m.render_at(0.0).unwrap();
        let mid = ((b[0] + b[2]) / 2.0) as u32;
        // The shortest way down from the top of the letter to a change.
        let runs = |from_ink: bool| {
            (mid - 12..mid + 12)
                .filter_map(|x| {
                    let lit = |y: &u32| f.premultiplied[((*y * f.width + x) * 4) as usize] > 128;
                    let top = (0..f.height).find(lit)?;
                    let gap = (top..f.height).find(|y| !lit(y))?;
                    if from_ink {
                        Some(gap)
                    } else {
                        (gap..f.height).find(lit)
                    }
                })
                .min()
        };
        (runs(true), runs(false))
    };
    let corner = frame("").0.unwrap();
    let tip = frame("/Outline 0.022").1.unwrap();
    let em = nums(&printed(
        700,
        600,
        "[ (W) ] [ 20 20 660 560 ] /AvantGarde-Demi textflow 0 get /Size get ==",
    ))[0];
    let long = (f64::from(corner) - f64::from(tip)) / (0.022 * em);
    assert!(long > 1.6, "{long} thicknesses");
}

#[test]
fn an_outlined_line_in_kinetic_ends_as_showline_and_takes_its_own_numbers() {
    let far = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
    let line = "/Outline 0.03 /Track 0.05";
    let rest = set_line("Helvetica-Bold", line, "showline", 0.0);
    for unit in ["glyphs", "words", "whole"] {
        for spec in ["/pop", "<< /Motion /rise /Vector true >>"] {
            let k = set_line(
                "Helvetica-Bold",
                line,
                &format!("/{unit} 0.05 {spec} kinetic"),
                3.0,
            );
            assert!(far(&k, &rest) <= Some(1), "{unit} {spec}");
        }
    }
    // The spec's numbers win over the line's, each on its own.
    for (own, spec, same) in [
        ("", "/Outline 0.03", "/Outline 0.03"),
        ("/Outline 0.03", "/Fill 0.5", "/Outline 0.03 /Fill 0.5"),
        ("/Fill 0.5", "/Outline 0.04", "/Outline 0.04 /Fill 0.5"),
        ("/Outline 0.03", "/Outline 0", ""),
        ("/Outline 0.03 /Track 0.05", "/Fill 1", "/Track 0.05"),
    ] {
        let k = set_line(
            "Palatino-Italic",
            own,
            &format!("/whole 0 << /Motion /fade {spec} >> kinetic"),
            3.0,
        );
        let s = set_line("Palatino-Italic", same, "showline", 0.0);
        assert!(far(&k, &s) <= Some(1), "{own} with {spec}");
    }
    // So too see-through, where the outlines of tight letters cross.
    for look in ["/Outline 0.05", "/Outline 0.05 /Fill 0.5"] {
        let at = |draw: &str| {
            let mut m = sized(
                300,
                160,
                &format!(
                    "/l [ (OOMO) ] [ 20 20 260 120 ] << /Track -0.09 {look} >> textflow 0 get def /scene {{ 0.5 setalpha l {draw} }} def"
                ),
            );
            pixels(&mut m, 3.0)
        };
        let k = at("/glyphs 0.05 << /Motion /rise /Vector true >> kinetic");
        assert!(far(&k, &at("showline")) <= Some(1), "{look}");
    }
    // A motion that clips to a unit's own box leaves its outline whole: just
    // before it is over, the mask has the edges it has after.
    for motion in ["mask-up", "wipe-right", "wipe-down"] {
        let at = |t: f64| {
            let mut m = sized(
                400,
                200,
                &format!(
                    "/l [ (AWMO) ] [ 30 30 340 140 ] << /Outline 0.05 >> textflow 0 get def /scene {{ l /glyphs 0 << /Motion /{motion} /Vector true /Seconds 1 /Ease /linear >> kinetic }} def"
                ),
            );
            ink_box(&mut m, t)
        };
        let (before, after) = (at(0.9999), at(2.0));
        assert!(
            before.iter().zip(&after).all(|(a, b)| (a - b).abs() < 0.6),
            "{motion}: {before:?} {after:?}"
        );
    }
    // Strings and paragraphs too, and a paragraph keeps its lines.
    let para = |spec: &str| {
        let mut m = sized(
            400,
            240,
            &format!(
                "/scene {{ /Helvetica-Bold 40 face (type in an outline) [ 20 20 360 200 ] /left /lines 0.1 {spec} kineticparagraph }} def"
            ),
        );
        ink_box(&mut m, 3.0)
    };
    let (a, b) = (para("/fade"), para("<< /Motion /fade /Outline 0.03 >>"));
    assert!(
        a.iter().zip(&b).all(|(a, b)| (a - b).abs() <= 1.0),
        "{a:?} {b:?}"
    );
}

#[test]
fn a_face_with_no_outlines_is_shown_as_it_is_and_the_state_is_kept() {
    // A pixel face is made of dots, not outlines.
    let plain = set_line("Phosphor", "", "showline", 0.0);
    assert!(set_line("Phosphor", "/Outline 0.05", "showline", 0.0) == plain);
    let line = |opts: &str| {
        eval_at(
            &format!("/l [ (ab ) ] [ 10 10 80 60 ] << {opts} >> textflow 0 get def"),
            "0.2 0.4 0.6 setrgbcolor 0.5 setalpha 7 setlinewidth 1 setlinejoin [ 3 ] 1 setdash
             l showline currentpoint exch == == fontsize ==
             currentrgbcolor == == == currentalpha == currentlinewidth == currentlinejoin == currentdash == == count ==",
            0.0,
        )
    };
    let was = line("");
    for look in ["/Outline 0.05", "/Outline 0.05 /Fill 0.5"] {
        let (is, was) = (nums(&line(look)), nums(&was));
        assert_eq!(is.len(), was.len(), "{look}");
        let same = is.iter().zip(&was).all(|(a, b)| (a - b).abs() < 1e-3);
        assert!(same, "{look}: {is:?} {was:?}");
    }
    // An emoji is hollow too, and its outline is gone by the time it is full.
    for sign in ["\u{1F389}", "⌚", "▶", "❤\u{FE0F}", "✓"] {
        let at = |fill: &str| {
            let mut m = sized(
                160,
                160,
                &format!(
                    "/l [ ({sign}) ] [ 20 20 120 120 ] << /Outline 0.05 /Fill {fill} >> textflow 0 get def /scene {{ 0 setgray 0 0 160 160 rectfill 1 setgray l showline }} def"
                ),
            );
            pixels(&mut m, 0.0)
        };
        let (hollow, end, full) = (at("0"), at("0.99"), at("1"));
        let far = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max();
        assert!(far(&hollow, &full) > Some(100), "{sign}");
        assert!(
            far(&end, &full) <= Some(24),
            "{sign}: {:?}",
            far(&end, &full)
        );
    }
    // At the caller's opacity all through: outline and inside do not add up.
    for fill in ["0", "0.5", "0.9"] {
        let mut m = sized(
            300,
            160,
            &format!(
                "/l [ (HOM) ] [ 20 20 260 120 ] << /Track 0.1 /Outline 0.05 /Fill {fill} >> textflow 0 get def /scene {{ 0.5 setalpha l showline }} def"
            ),
        );
        let f = m.render_at(0.0).unwrap();
        let top = f.premultiplied.chunks(4).map(|p| p[0]).max().unwrap();
        assert!((120..=130).contains(&top), "{fill}: {top}");
    }
}

// --- log scales (#35) --------------------------------------------------------

/// A frame whose x runs over two decades and y over three.
const LOG: &str = "[ 20 20 120 90 ] [ 1 100 /log ] [ 1 1000 /log ] plotframe";

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6 * b.abs().max(1.0)
}

#[test]
fn a_log_range_places_even_ratios_at_even_steps() {
    let at = |frame: &str, x: &str, y: &str| {
        let n = nums(&eval_at(
            "",
            &format!("{frame} {x} {y} plotpoint exch == =="),
            0.0,
        ));
        (n[0], n[1])
    };
    for (x, y, want) in [
        ("1", "1", (20.0, 20.0)),
        ("10", "10", (80.0, 50.0)),
        ("100", "1000", (140.0, 110.0)),
        ("1000", "0.1", (200.0, -10.0)),
    ] {
        let got = at(LOG, x, y);
        assert!(
            close(got.0, want.0) && close(got.1, want.1),
            "{x} {y}: {got:?}"
        );
    }
    // One axis alone, and a range that runs down.
    let got = at(
        "[ 20 20 120 90 ] [ 0 10 ] [ 1000 1 /log ] plotframe",
        "5",
        "100",
    );
    assert!(close(got.0, 80.0) && close(got.1, 50.0), "{got:?}");
    // A plain range after a log one is linear again.
    let got = at(
        &format!("{LOG} [ 20 20 120 90 ] [ 0 10 ] [ 0 100 ] plotframe"),
        "0",
        "50",
    );
    assert!(close(got.0, 20.0) && close(got.1, 65.0), "{got:?}");
    // The box of a range of the data.
    let b = nums(&eval_at(
        "",
        &format!("{LOG} [ 1 10 ] [ 10 100 ] plotregion =="),
        0.0,
    ));
    for (got, want) in b.iter().zip([20.0, 50.0, 60.0, 30.0]) {
        assert!(close(*got, want), "{b:?}");
    }
}

#[test]
fn on_a_log_axis_the_line_its_dot_and_its_reading_agree() {
    let pts = "/pts [ [1 10] [10 1000] [100 1] ] def";
    let at = |x: &str| nums(&eval_at(pts, &format!("{LOG} pts {x} lineat =="), 0.0))[0];
    assert!(close(at("1"), 10.0) && close(at("10"), 1000.0));
    // Half-way along the first step is x = 10^0.5, and 10 to 1000 is then 100.
    assert!(close(at("10 0.5 exp"), 100.0), "{}", at("10 0.5 exp"));
    for u in ["0.13", "0.5", "0.8"] {
        // The point u along the drawn segment, in data coordinates.
        let n = nums(&eval_at(
            pts,
            &format!(
                "{LOG} [ pts 0 get pts 1 get ] plotline 0 {u} trimpath currentpoint newpath
                 .plotdata /y exch def /x exch def y == pts x lineat =="
            ),
            0.0,
        ));
        assert!(close(n[0], n[1]), "{u}: {n:?}");
    }
    // The tracer's dot is there, half-way along the first segment.
    let mut m = load(&format!(
        "<< /bg [0 0 0] >> usetheme {pts}
         /scene {{ {LOG} pts 10 0.5 exp
           << /Role [1 1 1] /Radius 4 /Drop false /Readout false >> tracer }} def"
    ));
    let (x0, y0, x1, y1, _) = ink_at(&mut m, 0.0).unwrap();
    let got = ((x0 + x1) as f64 / 2.0, (y0 + y1) as f64 / 2.0);
    assert!(
        (got.0 - 50.0).abs() <= 1.0 && (got.1 - 40.0).abs() <= 1.0,
        "{got:?}"
    );
    // The end of a line drawn in part, by its length and up to an x: 0.37 of
    // the way across the frame is x = 100^0.37.
    let n = nums(&eval_at(
        pts,
        &format!(
            "{LOG} pts plotline 0 0.37 trimpath currentpoint exch == == newpath
             pts 0.37 .lineend pop aload pop exch == ==
             pts << /X 100 0.37 exp >> .lineend == aload pop exch == =="
        ),
        0.0,
    ));
    assert!(close(n[0], n[2]) && close(n[1], n[3]), "{n:?}");
    assert!(
        close(n[4], 0.37) && close(n[5], 20.0 + 0.37 * 120.0),
        "{n:?}"
    );
    // 0.74 of the first segment, which climbs from 50 to 110.
    assert!(close(n[6], 50.0 + 0.74 * 60.0), "{n:?}");
    // Values alone are spread evenly across the frame, log or not.
    let v = nums(&eval_at(
        "",
        &format!(
            "{LOG} [ 1 100 10 ] 10 0.5 exp lineat == [ 1 100 10 ] seriesline 0 0.0001 trimpath newpath"
        ),
        0.0,
    ))[0];
    assert!(close(v, 10.0), "{v}");
    // With no plot frame at all lineat still reads plain numbers.
    assert_eq!(
        nums(&eval_at("", "[[0 0] [10 100]] 5 lineat ==", 0.0)),
        [50.0]
    );
}

#[test]
fn log_ticks_are_the_decades_with_2_and_5_where_there_is_room() {
    let ticks = |lo: &str, hi: &str| {
        let n = nums(&eval_at(
            "",
            &format!("{lo} {hi} 5 false .logticks =="),
            0.0,
        ));
        let mut v: Vec<f64> = n
            .chunks(2)
            .inspect(|t| assert_eq!(t[1], 1.0))
            .map(|t| t[0])
            .collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let same = |lo: &str, hi: &str, want: &[f64]| {
        let got = ticks(lo, hi);
        assert!(
            got.len() == want.len()
                && got
                    .iter()
                    .zip(want)
                    .all(|(a, b)| (a / b - 1.0).abs() < 1e-9),
            "{lo}..{hi}: {got:?}"
        );
    };
    same("1", "1000", &[1.0, 10.0, 100.0, 1000.0]);
    same("1000", "1", &[1.0, 10.0, 100.0, 1000.0]);
    same("1", "100", &[1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0]);
    same("0.001", "1", &[0.001, 0.01, 0.1, 1.0]);
    same("30", "240", &[50.0, 100.0, 200.0]);
    same("200", "900", &[200.0, 400.0, 600.0, 800.0]);
    same("1", "1e8", &[1.0, 1e2, 1e4, 1e6, 1e8]);
    // Each number has the decimals it needs; /Short shortens the long ones.
    for (v, short, want) in [
        ("0.01", "false", "0.01"),
        ("0.00005", "true", "0.00005"),
        ("0.000001", "false", "0.000001"),
        ("0.0000001", "false", "1e-7"),
        ("1e-12", "false", "1e-12"),
        ("5e-10", "true", "5e-10"),
        ("5.2e-9", "false", "5.2e-9"),
        ("0", "true", "0"),
        ("1", "false", "1"),
        ("1000", "false", "1,000"),
        ("1500", "true", "1.5k"),
        ("2000000", "true", "2M"),
        ("0.02", "true", "0.02"),
        ("999", "true", "999"),
    ] {
        assert_eq!(
            eval_at("", &format!("{v} 0 {short} false .ticktext ="), 0.0),
            want
        );
    }
    // A computed value the caller gives is not written to twelve places.
    assert_eq!(
        eval_at("", "10 0.5 exp 0 false true .ticktext =", 0.0),
        "3.16"
    );
    assert_eq!(eval_at("", "1.125 0 false true .ticktext =", 0.0), "1.125");
}

#[test]
fn log_ticks_fade_smoothly_while_the_range_crosses_decades() {
    // The end moves from under half a decade to ten, a two-hundredth of a
    // decade a step: no tick that is inside the range changes by much.
    // In parts, since a movie's printed text is cut at 64 KB.
    let frames: Vec<Vec<f64>> = (80..2000)
        .step_by(192)
        .flat_map(|k| {
            arrays(&eval_at(
                "",
                &format!(
                    "{k} 1 {} {{ 200 div 10 exch exp 1 exch 5 true .logticks == }} for",
                    k + 191
                ),
                0.0,
            ))
        })
        .collect();
    assert_eq!(frames.len(), 1920);
    let find = |f: &[f64], v: f64| {
        f.chunks(2)
            .find(|t| (t[0] / v - 1.0).abs() < 1e-6)
            .map_or(0.0, |t| t[1])
    };
    let mut partial = 0;
    for (k, w) in frames.windows(2).enumerate() {
        let hi = 10f64.powf((80 + k) as f64 / 200.0);
        for t in w[0].chunks(2).chain(w[1].chunks(2)) {
            if t[0] < hi * 0.9999 {
                let (a, b) = (find(&w[0], t[0]), find(&w[1], t[0]));
                assert!((a - b).abs() < 0.1, "1..{hi}: tick {} {a} -> {b}", t[0]);
                partial += (a > 0.1 && a < 0.9) as usize;
            }
        }
        let full = w[0].chunks(2).filter(|t| t[1] > 0.99).count();
        assert!(full >= 2, "1..{hi}: only {full} ticks at full strength");
        // 1 is a tick of every set from here on, so it never dims.
        if hi > 6.0 {
            assert!(find(&w[0], 1.0) > 0.999, "1..{hi}: {:?}", w[0]);
        }
    }
    assert!(partial > 50, "ticks fade, and do not jump: {partial}");
}

#[test]
fn a_value_with_no_place_on_a_log_axis_is_named_and_leaves_nothing_behind() {
    let own = "[ 20 20 120 90 ]";
    for (call, says) in [
        ("5 0 plotpoint", "plotpoint: 0 has no place"),
        ("[ [1 5] [2 0] ] 1 3 dots", "dots: 0 has no place"),
        ("[ [1 5] [2 -3] ] plotline", "plotline: -3 has no place"),
        ("[ 1 2 0 ] seriesline", "seriesline: 0 has no place"),
        ("<< /Y 0 >> plotrule", "plotrule: 0 has no place"),
        ("<< /X -1 >> plotrule", "plotrule: -1 has no place"),
        ("0 5 << >> plotmark", "plotmark: 0 has no place"),
        ("[ 0 2 ] [ 1 10 ] plotregion", "plotregion: 0 has no place"),
        (
            "<< /YValues [ 0 10 ] >> plotaxes",
            "plotaxes: 0 has no place",
        ),
        ("[ [1 5] [2 0] ] 1.5 lineat", "lineat: 0 has no place"),
        ("[ [1 5] [2 0] ] 1.5 << >> tracer", "tracer: 0 has no place"),
        (
            "[ [ [1 5] [2 0] ] ] [ (a) ] << >> serieslabels",
            "serieslabels: 0 has no place",
        ),
        (
            "[ 0 3 ] << /Time [ 0 1 ] >> barcues",
            "barcues: 0 has no place",
        ),
        ("[ 3 4 ] << >> bars", "bars: a log axis has no zero"),
        (
            "[ [1 2] ] << /Stack true >> bars",
            "bars: a log axis has no zero",
        ),
        ("[ 3 4 ] << >> hbars", "hbars: a log axis has no zero"),
        (
            &format!("{own} [ 0 1 /log ] [ 0 1 ] plotframe"),
            "plotframe: 0 has no place",
        ),
        (
            &format!("{own} [ 0 1 /ln ] [ 0 1 ] plotframe"),
            "plotframe: a range is [lo hi], or [lo hi /log]",
        ),
        (
            &format!("{own} [ 0 10 /log ] << >> ruler"),
            "ruler: 0 has no place",
        ),
        (
            &format!("{own} [ 1 10 /log ] << /Values [ 0 ] >> ruler"),
            "ruler: 0 has no place",
        ),
        (
            &format!("[ [ 1 0 ] ] {own} << /Range [ 1 10 /log ] >> heatmap"),
            "heatmap: 0 has no place",
        ),
        (
            &format!("[ 1 2 ] {own} << /Range [ 1 10 /log ] >> sparkline"),
            "sparkline: no log scale here",
        ),
        (
            "(a) 5 [ 20 20 120 90 ] << /Spark [ 1 2 ] /SparkRange [ 1 10 /log ] >> stattile",
            "stattile: no log scale here",
        ),
        (
            &format!("5 {own} << /Range [ 1 10 /log ] >> dial"),
            "dial: no log scale here",
        ),
    ] {
        let mut m = load(&format!("/scene {{ {LOG} {call} }} def"));
        let e = m.render_at(0.0).unwrap_err().to_string();
        assert!(e.contains(says), "`{call}` says: {e}");
        // Caught, it leaves the dictionaries and the graphics state as they
        // were, and has drawn nothing.
        let mut m = load(&format!(
            "/scene {{ {LOG} /open countdictstack def
               0.2 0.4 0.6 setrgbcolor 0.5 setalpha 7 setlinewidth
               {{ {call} }} stopped ==
               countdictstack open sub ==
               currentrgbcolor 3 array astore == currentalpha == currentlinewidth == clear }} def"
        ));
        m.take_output();
        let drawn = ink_at(&mut m, 0.0);
        let out = m.take_output();
        assert_eq!(
            out.split_whitespace().collect::<Vec<_>>(),
            ["true", "0", "[0.2", "0.4", "0.6]", "0.5", "7.0"],
            "`{call}`"
        );
        assert!(drawn.is_none(), "`{call}` drew {drawn:?}");
    }
}

#[test]
fn bars_stand_on_the_axis_that_is_not_log() {
    // Upright bars over a log x, and level ones beside a log y, have a zero.
    let mut m = load(
        "/scene { [ 20 20 120 90 ] [ 1 100 /log ] [ 0 10 ] plotframe
           [ 5 ] << /Values false >> bars } def",
    );
    assert!(ink_at(&mut m, 0.0).is_some());
    let mut m = load(
        "/scene { [ 20 20 120 90 ] [ 0 10 ] [ 1 100 /log ] plotframe
           [ 5 ] << /Values false >> hbars } def",
    );
    assert!(ink_at(&mut m, 0.0).is_some());
}

#[test]
fn log_axes_a_ruler_a_heatmap_and_cues_follow_the_scale() {
    // The upright grid line of 10 is half-way along 1..100.
    let mut m = load(
        "<< /line [1 0 0] /muted [0 0 0] /grid [1 0 0] >> usetheme
         /scene { [ 20 30 160 80 ] [ 1 100 /log ] << /Size 10 >> ruler } def",
    );
    let f = m.render_at(0.0).unwrap();
    let red = |x: u32, y: u32| f.premultiplied[((y * f.width + x) * 4) as usize];
    let (_, y0, _, y1) = channel_box(&f, 0).unwrap();
    let low = (y0..y1).rev().find(|y| (90..110).any(|x| red(x, *y) > 100));
    let row = low.expect("a tick near the middle");
    assert!(
        (99..=101).any(|x| red(x, row) > 100),
        "10 is half-way from 1 to 100"
    );
    // Equal ratios, equal steps of pitch, by /Range and by the plot frame.
    for call in [
        "[ 1 10 100 ] << /Time [ 0 1 ] /Range [ 1 100 /log ] /Low 100 /Octaves 2 >> barcues",
        "[ 20 20 120 90 ] [ 0 3 ] [ 1 100 /log ] plotframe
         [ 1 10 100 ] << /Time [ 0 1 ] /Low 100 /Octaves 2 >> barcues",
    ] {
        let p = nums(&eval_at(
            "",
            &format!("{call} {{ 2 get /Pitch get == }} forall"),
            0.0,
        ));
        for (got, want) in p.iter().zip([100.0, 200.0, 400.0]) {
            assert!(close(*got, want), "{p:?}");
        }
    }
    // A cell of 10 in 1..100 is the colour of 0.5 in 0..1.
    let cell = |v: &str, range: &str| {
        let mut m = load(&format!(
            "/scene {{ [ [ {v} ] ] [ 20 20 100 80 ] << /Range [ {range} ] >> heatmap }} def"
        ));
        pixels(&mut m, 0.0)
    };
    assert!(cell("10", "1 100 /log") == cell("0.5", "0 1"));
    assert!(cell("10", "1 100 /log") != cell("10", "1 100"));
}

// --- the numbers on a linear axis (#777) ---------------------------------------

/// `plotaxes` with `opts` in a frame over the given ranges.
fn axes_pixels(x: &str, y: &str, opts: &str) -> Vec<u8> {
    let mut m = load(&format!(
        "/scene {{ [ 50 30 120 75 ] {x} {y} plotframe << /Size 9 {opts} >> plotaxes }} def"
    ));
    assert!(ink_at(&mut m, 0.0).is_some());
    pixels(&mut m, 0.0)
}

#[test]
fn an_axis_has_the_decimals_its_ticks_need_unless_told() {
    let base = axes_pixels("[0 1]", "[0 1]", "/XTicks 2");
    assert!(base == axes_pixels("[0 1]", "[0 1]", "/XTicks 2 /Decimals 1 /XDecimals 1"));
    assert!(base != axes_pixels("[0 1]", "[0 1]", "/XTicks 2 /XDecimals 1 /Decimals 0"));
    assert!(base != axes_pixels("[0 1]", "[0 1]", "/XTicks 2 /Decimals 1 /XDecimals 0"));
    // Decimals that are given are kept, few or many.
    let given = |n: &str| {
        eval_at(
            "",
            &format!(
                "[ 0 1 0.0000005 1 ] 0 1e-6 null << /Decimals {n} >> /Decimals .axisdecs
                 {{ 0.0000005 exch /fmtfixed load .ticklabel = }} forall"
            ),
            0.0,
        )
    };
    assert_eq!(given("0"), "0\n0");
    assert_eq!(given("8"), "0.00000050\n0.00000050");
    // Whole numbers stay whole, and a step of 2.5 is not written 3, 5, 8.
    for (x, y, opts, same) in [
        (
            "[2017 2023]",
            "[0 5000]",
            "/XTicks 3",
            "/Decimals 0 /XDecimals 0",
        ),
        ("[0 5]", "[0 12]", "/XTicks 3", "/Decimals 1 /XDecimals 0"),
        (
            "[0 1]",
            "[0 100]",
            "/YValues [0 100 3 div 100] /XValues [0 0.25 1]",
            "/Decimals 1 /XDecimals 2",
        ),
        (
            "[1 0]",
            "[-1 1]",
            "/XTicks 2 /YTicks 4",
            "/Decimals 1 /XDecimals 1",
        ),
    ] {
        assert!(
            axes_pixels(x, y, opts) == axes_pixels(x, y, &format!("{opts} {same}")),
            "{x} {y} {opts}"
        );
    }
}

/// The labels of a linear axis: each tick's value and what is written.
fn axis_labels(lo: f64, hi: f64, ticks: &str, opts: &str) -> Vec<(f64, String)> {
    let out = eval_at(
        "",
        &format!(
            "/t {lo} {hi} 5 {ticks} def
             /d t {lo} {hi} null << {opts} >> /Decimals .axisdecs def
             0 1 d length 1 sub {{ /i exch def
               t i 2 mul get dup == d i get /fmtfixed load .ticklabel = }} for"
        ),
        0.0,
    );
    let lines: Vec<&str> = out.lines().collect();
    lines
        .chunks(2)
        .map(|p| (p[0].parse().unwrap(), p[1].to_string()))
        .collect()
}

#[test]
fn no_two_ticks_of_an_axis_read_the_same_and_each_reads_what_it_is() {
    let nice = "niceticks [ exch { 1 } forall ]";
    for (lo, hi) in [
        (0.0, 1.0),
        (0.0, 12.0),
        (1.0, 3.0),
        (-0.3, 0.3),
        (0.0, 0.004),
        (0.0, 3e-6),
        (0.0, 1e-7),
        (0.0, 1e-11),
        (1000.0, 1000.5),
        (1e6, 1e6 + 1.0),
        (0.0, 5e9),
        (7.0, 2.0),
    ] {
        for (ticks, opts) in [(nice, ""), ("fadeticks", "/Fade true")] {
            let labels = axis_labels(lo, hi, ticks, opts);
            assert!(labels.len() > 2, "{lo}..{hi}: {labels:?}");
            for (v, text) in &labels {
                let read: f64 = text.parse().unwrap();
                assert!(
                    (read - v).abs() <= 2e-6 * (hi - lo).abs(),
                    "{lo}..{hi}: {v} reads {text}"
                );
            }
        }
    }
}

#[test]
fn a_tick_keeps_its_label_while_a_fading_range_moves() {
    let mut seen: std::collections::HashMap<i64, String> = Default::default();
    let (mut steps, mut fractions) = (0, 0);
    for k in 0..240 {
        // 0.5 to 20, through the steps 0.1, 0.2, 0.5, 1, 2 and 5.
        let hi = 0.5 * 40f64.powf(k as f64 / 239.0);
        for (v, text) in axis_labels(0.0, hi, "fadeticks", "/Fade true") {
            fractions += text.contains('.') as usize;
            steps += 1;
            let was = seen.entry((v * 1e4).round() as i64).or_insert(text.clone());
            assert_eq!(*was, text, "{v} at 0..{hi}");
        }
    }
    // Computed values that the caller gives, too, however wide the range.
    for (values, want) in [
        ("0 100 3 div 200 3 div 100", "0 33.3 66.7 100"),
        ("100 3 div", "33.33"),
        ("1000.04 1000.08", "1000.04 1000.08"),
    ] {
        for hi in [50, 100, 2000, 1_000_000] {
            let out = eval_at(
                "",
                &format!(
                    "/v [ {values} ] def /t [ v {{ 1 }} forall ] def
                     /d t 0 {hi} v << /Fade true >> /Decimals .axisdecs def
                     0 1 d length 1 sub {{ dup v exch get d 3 -1 roll get /fmtfixed load .ticklabel = }} for"
                ),
                0.0,
            );
            let got: Vec<&str> = out.split_whitespace().collect();
            assert_eq!(got.join(" "), want, "0..{hi}");
        }
    }
    assert_eq!(seen[&10_000], "1");
    assert_eq!(seen[&5_000], "0.5");
    assert!(fractions > 0 && fractions < steps);
}

#[test]
fn ticks_given_outside_the_range_are_left_out() {
    let all = "[-1 0 1 2 3 4 5 6 7 8]";
    for (x, y, inside) in [
        ("[1 6]", "[2 5]", ["[1 2 3 4 5 6]", "[2 3 4 5]"]),
        ("[6 1]", "[5 2]", ["[1 2 3 4 5 6]", "[2 3 4 5]"]),
    ] {
        assert!(
            axes_pixels(x, y, &format!("/XValues {all} /YValues {all}"))
                == axes_pixels(
                    x,
                    y,
                    &format!("/XValues {} /YValues {}", inside[0], inside[1])
                ),
            "{x} {y}"
        );
    }
    let all = "[0.5 1 2 3 4 5 6 7 8 100]";
    assert!(
        axes_pixels(
            "[1 6 /log]",
            "[2 5 /log]",
            &format!("/XValues {all} /YValues {all}")
        ) == axes_pixels(
            "[1 6 /log]",
            "[2 5 /log]",
            "/XValues [1 2 3 4 5 6] /YValues [2 3 4 5]"
        )
    );
    // A plot that has no height yet is no error.
    let mut m = load(
        "/scene { [ 50 30 120 0 ] [0 5] [0 1] plotframe
           << /YValues [0 1] /XValues [0 5] >> plotaxes } def",
    );
    m.render_at(0.0).unwrap();
    // An end that a computation missed by a hair is still an end.
    assert!(
        axes_pixels("[0 0.3]", "[0 1]", "/XValues [0 0.1 3 mul 0.00000001 add]")
            == axes_pixels("[0 0.3]", "[0 1]", "/XValues [0 0.3]")
    );
}

/// #820: a name defined above `use` is the library's after it. `check` and
/// any error in such a movie say so; a movie in another order hears nothing.
#[test]
fn a_word_that_use_took_from_the_movie_is_named() {
    let movie = |above: &str, setup: &str, scene: &str| {
        let head = "<< /Size [40 40] /Duration 1 /FPS 4 >> animation";
        let source = format!("{above} {head} {setup} /scene {{ {scene} }} def");
        Movie::load(&source, &Options::default()).map_err(Box::new)
    };
    let took = |name: &str, lib: &str| {
        format!(
            "`{name}` was already defined when `/{lib} use` ran, and the library's word of that name took its place. To keep your own, define it after `use`, or under another name (/{name}-x)"
        )
    };
    // The library the movie loads is named, not one that one loads (`ink`).
    for (name, lib) in [
        ("ruler", "pkchart"),
        ("ink", "pkchart"),
        ("capture", "pkink"),
    ] {
        let mut m = movie(
            &format!("/{name} {{ 0 0 9 9 rectfill }} def"),
            &format!("/{lib} use"),
            name,
        )
        .unwrap();
        assert_eq!(m.setup_warnings(), [took(name, lib)]);
        let e = m.render_frame(0).unwrap_err();
        let hint = e.hint.unwrap();
        assert!(
            hint.ends_with(&format!(" Also: {}", took(name, lib))),
            "{hint}"
        );
        // In setup there is no movie to ask.
        let e = movie(
            &format!("/{name} {{ }} def"),
            &format!("/{lib} use {name} pop pop"),
            "",
        );
        let hint = e.err().unwrap().hint.unwrap();
        assert!(hint.ends_with(&took(name, lib)), "{hint}");
    }
    let m = movie(
        "/ruler 1 def /ink 2 def /bars 3 def /dots 4 def /note 5 def",
        "/pkchart use",
        "",
    )
    .unwrap();
    assert_eq!(
        m.setup_warnings(),
        [
            "names already defined when `use` loaded a library now have the library's words in their place: `bars` (pkchart), `dots` (pkchart), `ink` (pkchart), `note` (pkchart) and 1 more. To keep your own, define them after `use`, or under another name (/bars-x)"
        ]
    );
    // Every library after every other, names defined after `use`, and a
    // component that loads one, whose own words win.
    let all: String = psanim::LIBRARIES
        .iter()
        .map(|l| format!("/{} use ", l.0))
        .collect();
    let back: String = psanim::LIBRARIES
        .iter()
        .rev()
        .map(|l| format!("/{} use ", l.0))
        .collect();
    let part = "/c << /Setup { /ruler 1 def /pkchart use } /Scene { ruler pop } >> component";
    for (above, setup, scene) in [
        ("", &*all, ""),
        ("", &*back, ""),
        (
            "/mine 1 def",
            "/pkchart use /ruler { } def /pktype use",
            "ruler",
        ),
        ("/ruler { } def", part, "ruler /c << >> place"),
        ("/ruler { } def", &format!("{part} /pkchart use"), "ruler"),
    ] {
        let mut m = movie(above, setup, scene).unwrap();
        assert_eq!(m.setup_warnings(), Vec::<String>::new(), "{above} {setup}");
        m.render_frame(0).unwrap();
    }
}
