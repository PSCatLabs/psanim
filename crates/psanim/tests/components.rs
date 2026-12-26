//! Components: movies defined on their own and placed inside a movie.

use psanim::{Movie, Options};

const HEAD: &str = "<< /Size [200 100] /Duration 4 /FPS 10 /Background [0 0 0] >> animation\n";

fn load(body: &str) -> Movie {
    Movie::load(&format!("{HEAD}{body}"), &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn load_err(body: &str) -> String {
    match Movie::load(&format!("{HEAD}{body}"), &Options::default()) {
        Ok(_) => panic!("expected an error"),
        Err(e) => format!("{e}"),
    }
}

/// What the scene prints (with `==`) at time `t`.
fn printed(m: &mut Movie, t: f64) -> String {
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    m.take_output().trim().to_string()
}

/// A component that prints what it sees: its clock, size and parameters.
const PROBE: &str = "/probe << /Size [50 40] /Duration 2
    /Setup { /Label (default) param /Label exch def /secret 42 def }
    /Scene { [ now globaltime duration width height Label movieseed ] == } >> component\n";

#[test]
fn a_component_runs_on_its_own_clock_size_and_seed() {
    let mut m = load(&format!(
        "{PROBE}/scene {{ /probe << /At 1 /Box [0 0 100 80] >> place }} def"
    ));
    assert_eq!(printed(&mut m, 0.5), "");
    assert_eq!(printed(&mut m, 1.5), "[0.5 0.5 2.0 50.0 40.0 (default) 1]");
    // After its two seconds it is gone: it does not loop unless it says so.
    assert_eq!(printed(&mut m, 3.5), "");
}

#[test]
fn speed_hold_and_loop() {
    let mut m = load(&format!(
        "{PROBE}/scene {{ /probe << /Speed 2 /After /hold >> place }} def"
    ));
    assert!(printed(&mut m, 0.5).starts_with("[1.0 1.0 "));
    // Held inside its last frame, just before its end.
    let held = printed(&mut m, 3.0);
    let t: f64 = held[1..]
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(t < 2.0 && t > 1.9999, "{held}");
    let mut m = load(&format!(
        "{PROBE}/scene {{ /probe << /After /loop /At 1 /Before /hold >> place }} def"
    ));
    assert!(printed(&mut m, 0.5).starts_with("[0.0 0.0 "));
    assert!(printed(&mut m, 3.5).starts_with("[0.5 0.5 "));
}

#[test]
fn after_run_keeps_an_instance_drawn_past_its_end_on_a_clock_that_runs_on() {
    let mut m = load(&format!(
        "{PROBE}/scene {{ /probe << /At 1 /After /run >> place }} def"
    ));
    assert_eq!(printed(&mut m, 0.5), "");
    assert!(printed(&mut m, 1.5).starts_with("[0.5 0.5 2.0 "));
    // Past its two seconds it is still drawn, and its time is not wrapped
    // or held: it keeps counting, past the movie's own end too.
    assert!(printed(&mut m, 3.5).starts_with("[2.5 2.5 2.0 "));
    assert!(printed(&mut m, 10.0).starts_with("[9.0 9.0 2.0 "));
    // /run wins over a component's own /Loop.
    let mut m = load(
        "/lp << /Size [50 40] /Duration 2 /Loop true /Scene { [ now ] == } >> component
         /scene { /lp << /After /run >> place } def",
    );
    assert_eq!(printed(&mut m, 3.5), "[3.5]");
}

#[test]
fn instances_have_their_own_params_and_seed_and_ignore_the_hosts() {
    let mut opts = Options::default();
    opts.params
        .insert("Label".into(), psanim::Param::Text("host".into()));
    let src = format!(
        "{HEAD}{PROBE}/other /probe << /Seed 7 /Params << /Label (mine) >> >> instance
         /Label (default) param ==
         /scene {{ /probe << >> place /other << >> place }} def"
    );
    let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.take_output().trim(), "(host)");
    let out = printed(&mut m, 0.0);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "[0.0 0.0 2.0 50.0 40.0 (default) 1]");
    assert_eq!(lines[1], "[0.0 0.0 2.0 50.0 40.0 (mine) 7]");
}

#[test]
fn a_components_names_stay_its_own() {
    let mut m = load(&format!(
        "/secret 1 def {PROBE}/scene {{ secret == /probe << >> place }} def"
    ));
    let out = printed(&mut m, 0.0);
    assert!(out.starts_with("1\n"), "{out}");
    // The host never sees the component's names.
    let e = load_err(&format!("{PROBE}Label =="));
    assert!(e.contains("Label"), "{e}");
}

#[test]
fn a_component_changing_the_theme_keeps_it_to_itself() {
    let mut m = load(
        "/pkstage use /midnight usetheme
         /lit << /Setup { /pkstage use /paper usetheme } /Scene { /bg rgbof 3 array astore == } >> component
         /scene { /bg rgbof 3 array astore == /lit << >> place /bg rgbof 3 array astore == } def",
    );
    let out = printed(&mut m, 0.0);
    let l: Vec<&str> = out.lines().collect();
    assert_eq!(l[0], l[2], "{out}");
    assert_ne!(l[0], l[1], "{out}");
}

#[test]
fn randomness_follows_the_instance_seed() {
    let mut m = load(
        "/r << /Seed 3 /Scene { 0.5 hash01 == 1 0.7 0.5 wiggle == } >> component
         /r2 /r << /Seed 4 >> instance /r3 /r << /Seed 3 >> instance
         /scene { /r << >> place /r2 << >> place /r3 << >> place } def",
    );
    let out = printed(&mut m, 0.3);
    let l: Vec<&str> = out.lines().collect();
    assert_eq!(l.len(), 6);
    assert_eq!(l[0..2], l[4..6]);
    assert_ne!(l[0], l[2]);
}

#[test]
fn a_component_draws_scaled_into_its_box() {
    let mut m = load(
        "/sq << /Size [10 10] /Scene { 1 0 0 setrgbcolor 0 0 10 10 rectfill } >> component
         /scene { /sq << /Box [100 0 100 50] >> place } def",
    );
    let f = m.render_at(0.0).unwrap();
    let red = |x: u32, y: u32| f.premultiplied[((y * f.width + x) * 4) as usize];
    // Fitted, centred: a 50x50 square from x = 125 to 175, at the bottom
    // of the canvas (rows 50..100 from the top).
    assert_eq!(red(150, 75), 255);
    assert_eq!(red(120, 75), 0);
    assert_eq!(red(150, 25), 0);
}

#[test]
fn a_movie_file_is_a_component_read_beside_the_movie() {
    let dir = std::env::temp_dir().join(format!("psanim-comp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("blink.ps"),
        "<< /Size [20 20] /Duration 1 /Loop true >> animation
         /Hue 0.5 param /hue exch def
         /scene { [ hue progress ] == } def",
    )
    .unwrap();
    let opts = Options {
        base_dir: Some(dir.clone()),
        ..Options::default()
    };
    let src = format!(
        "{HEAD}/b (blink.ps) component /b2 /b << /Params << /Hue 0.9 >> >> instance
         /scene {{ /b << >> place /b2 << /At 0.5 >> place }} def"
    );
    let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"));
    // Loops because the file declared /Loop true.
    assert_eq!(printed(&mut m, 2.25), "[0.5 0.25]\n[0.9 0.75]");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_file_component_may_name_a_sibling_directory_inside_the_read_roots() {
    // gallery/trailer/trailer.ps instances gallery/neon/neon.ps as
    // `(../neon/neon.ps) component`, with the read root at gallery/.
    let dir = std::env::temp_dir().join(format!("psanim-sib-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("host")).unwrap();
    std::fs::create_dir_all(dir.join("film")).unwrap();
    std::fs::write(
        dir.join("film/film.ps"),
        "<< /Size [20 20] /Duration 1 >> animation /scene { (film) == } def",
    )
    .unwrap();
    let src = format!("{HEAD}/f (../film/film.ps) component /scene {{ /f << >> place }} def");
    let opts = |root: &str| Options {
        base_dir: Some(dir.join("host")),
        read_roots: Some(vec![dir.join(root)]),
        ..Options::default()
    };
    let mut m = Movie::load(&src, &opts("")).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(printed(&mut m, 0.5), "(film)");
    // With only its own directory readable, the sibling stays out of reach.
    let e = Movie::load(&src, &opts("host"))
        .err()
        .expect("read outside the root");
    assert!(format!("{e}").contains("invalidfileaccess"), "{e}");
    // Folded or not, a path that climbs out of the read roots is refused.
    let src = format!("{HEAD}/f (../../film/film.ps) component /scene {{ }} def");
    let e = Movie::load(&src, &opts(""))
        .err()
        .expect("read above the root");
    assert!(format!("{e}").contains("invalidfileaccess"), "{e}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn readtext_reads_a_file_beside_the_movie_whole_inside_the_read_roots() {
    // gallery/trailer/trailer.ps shows wash.ps's source with
    // `(wash.ps) readtext`, so what is on screen is the file.
    let dir = std::env::temp_dir().join(format!("psanim-text-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("host")).unwrap();
    // Longer than one 65535-byte read, with balanced and unbalanced
    // parentheses and backslashes, ending in a newline.
    let mut text = String::new();
    for i in 0..3000 {
        text.push_str(&format!("line {i} (paren) ) \\ %{i}\n"));
    }
    std::fs::write(dir.join("host/src.txt"), &text).unwrap();
    std::fs::write(dir.join("outside.txt"), "no").unwrap();
    let opts = Options {
        base_dir: Some(dir.join("host")),
        read_roots: Some(vec![dir.join("host")]),
        ..Options::default()
    };
    let src = format!(
        "{HEAD}/t (src.txt) readtext def /scene {{ t length == t 0 22 getinterval print }} def"
    );
    let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"));
    let out = printed(&mut m, 0.0);
    let mut lines = out.lines();
    assert_eq!(lines.next().unwrap(), text.len().to_string());
    assert_eq!(lines.next().unwrap(), "line 0 (paren) ) \\ %0");
    let src = format!("{HEAD}(../outside.txt) readtext pop /scene {{ }} def");
    let e = Movie::load(&src, &opts)
        .err()
        .expect("read outside the root");
    assert!(format!("{e}").contains("invalidfileaccess"), "{e}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn readtext_given_no_file_name_says_so() {
    // Not a message about loading components: it names readtext, what it
    // takes, and leaves what it was handed on the stack.
    let e = load_err("1 readtext pop");
    assert!(e.contains("typecheck in `readtext`"), "{e}");
    assert!(
        e.contains("takes a file name as a string, not an integer"),
        "{e}"
    );
    assert!(e.contains("operand stack (top last): 1"), "{e}");
    assert!(!e.contains("component"), "{e}");
}

#[test]
fn mistakes_are_explained() {
    let mut m = load("/scene { /nope << >> place } def");
    let e = m.render_at(0.0).unwrap_err().to_string();
    assert!(e.contains("no component named /nope"), "{e}");
    let e = load_err("/p << /Persist true /Scene { } >> component");
    assert!(e.contains("cannot /Persist"), "{e}");
    let e = load_err("/p << /Setup { /x 1 def } >> component");
    assert!(e.contains("must define its scene"), "{e}");
}

#[test]
fn a_setup_that_leaves_or_takes_an_operand_is_reported_where_it_happens() {
    let e = load_err("/p << /Setup { 1 (two) } /Scene { } >> component");
    assert!(e.contains("setup of component /p left 2 operands"), "{e}");
    assert!(e.contains("(two)"), "{e}");
    assert!(!e.contains("no component named"), "{e}");
    let e = load_err("/p << /Setup { pop } /Scene { } >> component");
    assert!(e.contains("setup of component /p took 1 operand"), "{e}");
    // Operands under the component's name are the caller's, not the setup's.
    let mut m = load(
        "7 /p << /Setup { /x 1 def } /Scene { } >> component pop
         7 /q /p << >> instance pop
         /scene { /p << >> place /q << >> place } def",
    );
    m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn blur_inside_a_component_scales_with_its_box() {
    // A 10-unit square blurred by 2 units, drawn at 1:1 and at 4x: the
    // soft edge is four times as wide at 4x.
    let mut m = load(
        "/b << /Size [20 20] /Scene { 2 { 1 1 1 setrgbcolor 5 5 10 10 rectfill } blurred } >> component
         /scene { /b << /Box [0 0 20 20] >> place /b << /Box [100 0 80 80] >> place } def",
    );
    let f = m.render_at(0.0).unwrap();
    let alpha = |x: u32, y: u32| f.premultiplied[((y * f.width + x) * 4) as usize];
    // Width of the ramp along a row through each square's middle.
    let ramp = |y: u32, x0: u32, x1: u32| {
        (x0..x1)
            .filter(|&x| (8..248).contains(&alpha(x, y)))
            .count()
    };
    let small = ramp(100 - 10, 0, 20);
    let big = ramp(100 - 40, 100, 180);
    assert!(small >= 1, "small ramp {small}");
    assert!(big >= 3 * small, "small {small}, big {big}");
}

#[test]
fn blur_glow_and_grain_inside_a_component_stay_in_its_box() {
    let mut m = load(
        "/g << /Size [40 40] /Scene { 6 1.5 { 1 1 1 setrgbcolor 0 0 40 40 rectfill } glowing
                                      8 { 1 0 0 setrgbcolor 30 30 10 10 rectfill } blurred
                                      0.5 filmgrain 0.8 vignette } >> component
         /scene { 0 0 0.3 setrgbcolor 0 0 200 100 rectfill /g << /Box [80 30 40 40] >> place } def",
    );
    let f = m.render_at(0.0).unwrap();
    let w = f.width as usize;
    for (k, p) in f.premultiplied.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (k % w, k / w);
        let inside = (80..120).contains(&x) && (30..70).contains(&y);
        if !inside {
            assert_eq!(
                &p[..3],
                &[0, 0, 77],
                "pixel {x},{y} touched outside the box"
            );
        }
    }
}

#[test]
fn a_glow_inside_a_within_inside_a_component_stays_in_the_within_box() {
    // The component's box is x 80..120, rows 30..70; the within box inside
    // it is x 90..110, rows 40..60.
    let mut m = load(
        "/g << /Size [40 40] /Scene { [10 10 20 20] { 6 1.5 { 1 setgray 0 0 20 20 rectfill } glowing } within } >> component
         /scene { 0 0 0.3 setrgbcolor 0 0 200 100 rectfill /g << /Box [80 30 40 40] >> place } def",
    );
    let f = m.render_at(0.0).unwrap();
    let w = f.width as usize;
    for (k, p) in f.premultiplied.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (k % w, k / w);
        if !((90..110).contains(&x) && (40..60).contains(&y)) {
            assert_eq!(
                &p[..3],
                &[0, 0, 77],
                "pixel {x},{y} touched outside the within box"
            );
        }
    }
    assert_eq!(f.premultiplied[(50 * w + 100) * 4], 255);
}

#[test]
fn a_movie_redefining_a_word_does_not_change_it_inside_a_component() {
    // The movie defines scale, between and rgbof for itself; the component
    // still means PostScript's scale, the prelude's between and pkstage's rgbof.
    let mut m = load(
        "/pkstage use
         /scale { pop pop (movie) == } def
         /between { pop pop pop 99 } def
         /rgbof { pop 1 2 3 } def
         /c << /Size [10 10] /Scene { 2 2 scale 0.5 0 10 between == /accent rgbof pop pop == } >> component
         /scene { /c << >> place } def",
    );
    let out = printed(&mut m, 0.0);
    let l: Vec<&str> = out.lines().collect();
    assert_eq!(l[0], "5.0", "{out}");
    // pkstage's midnight accent, not the movie's 1 2 3.
    assert_eq!(l[1], "1.0", "{out}");
    assert!(!out.contains("movie"), "{out}");
}

#[test]
fn components_defined_inside_two_components_do_not_collide() {
    let mut m = load(
        "/a << /Setup { /child << /Scene { (A) == } >> component } /Scene { /child << >> place } >> component
         /b << /Setup { /child << /Scene { (B) == } >> component } /Scene { /child << >> place } >> component
         /scene { /a << >> place /b << >> place } def",
    );
    assert_eq!(printed(&mut m, 0.0), "(A)\n(B)");
}

#[test]
fn onplane_projects_inside_a_component() {
    // The component's namespace has its own copies of the built-ins; the
    // projecting operators must stand in front of those too.
    let mut m = load(
        "/c << /Size [10 10] /Scene { { /fill load type == } << /Tilt 60 >> onplane /fill load type == } >> component
         /scene { /c << >> place } def",
    );
    assert_eq!(printed(&mut m, 0.0), "arraytype\noperatortype");
}

#[test]
fn a_rotated_component_keeps_its_blurred_drawing() {
    let mut m = load(
        "/sq << /Size [20 20] /Scene { 2 { 1 0 0 setrgbcolor 4 4 12 12 rectfill } blurred } >> component
         /scene { gsave 100 30 translate 45 rotate /sq << /Box [0 0 40 40] >> place grestore } def",
    );
    let f = m.render_at(0.0).unwrap();
    let red = f
        .premultiplied
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[0] > 128)
        .count();
    assert!(
        red > 200,
        "only {red} red pixels: the rotated component was erased"
    );
}

#[test]
fn playlists_defined_inside_two_components_do_not_collide() {
    let mut m = load(
        "/a << /Setup { /list [ [1 { (A) == }] ] << >> playlist } /Scene { /list << >> place } >> component
         /b << /Setup { /list [ [1 { (B) == }] ] << >> playlist } /Scene { /list << >> place } >> component
         /scene { /a << >> place /b << >> place } def",
    );
    assert_eq!(printed(&mut m, 0.2), "(A)\n(B)");
}

#[test]
fn blurlayer_inside_a_component_keeps_the_movie_drawing_around_it() {
    let mut m = load(
        "/c << /Size [20 20] /Scene { 0 blurlayer 2 1 glowlayer } >> component
         /scene { 0 1 0 setrgbcolor 0 0 200 100 rectfill /c << /Box [0 0 20 20] >> place } def",
    );
    let f = m.render_at(0.0).unwrap();
    let green = f
        .premultiplied
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[1] > 200)
        .count();
    assert!(green > 200 * 100 * 9 / 10, "{green} green pixels left");
}

#[test]
fn a_library_a_component_loads_itself_is_safe_from_the_movies_later_names() {
    let mut m = Movie::load(
        "<< /Size [200 100] /Duration 4 /FPS 10 >> animation
         /c << /Size [10 10] /Setup { /pkstage use } /Scene { /accent rgbof pop pop == } >> component
         /rgbof { pop 1 2 3 } def
         /scene { /c << >> place } def",
        &Options::default(),
    )
    .unwrap();
    assert_eq!(printed(&mut m, 0.0), "1.0");
}

#[test]
fn a_component_loading_a_library_leaves_the_movies_own_words_alone() {
    let mut m = load(
        "/face { (host) == } def
         /c << /Size [10 10] /Setup { /pkstage use } /Scene { /title 12 face (ok) == } >> component
         /scene { face /c << >> place } def",
    );
    assert_eq!(printed(&mut m, 0.0), "(host)\n(ok)");
}

#[test]
fn film_grain_follows_the_instance_seed() {
    let grain = |seed: u32| {
        let mut m = load(&format!(
            "/g << /Size [40 40] /Seed {seed} /Scene {{ 0.5 setgray 0 0 40 40 rectfill 0.6 filmgrain }} >> component
             /scene {{ /g << /Box [0 0 40 40] >> place }} def"
        ));
        m.render_at(0.0).unwrap().premultiplied.to_vec()
    };
    assert_eq!(grain(3), grain(3));
    assert_ne!(grain(3), grain(4));
}

#[test]
fn holding_keeps_a_drawing_made_in_a_half_open_window() {
    let mut m = load(
        "/c << /Size [10 10] /Duration 1 /Scene { 0 1 { (shown) == } during } >> component
         /scene { /c << /After /hold >> place } def",
    );
    assert_eq!(printed(&mut m, 3.0), "(shown)");
}

#[test]
fn a_rotated_components_blur_stays_inside_its_rotated_box() {
    // A component turned 45 degrees and blurred: the corners of its
    // axis-aligned bounds, outside the turned box, keep the movie's ground.
    let mut m = load(
        "/b << /Size [40 40] /Scene { 6 { 1 1 1 setrgbcolor 0 0 40 40 rectfill } blurred } >> component
         /scene { 0 0 1 setrgbcolor 0 0 200 100 rectfill
                  gsave 100 50 translate 45 rotate -20 -20 translate /b << /Box [0 0 40 40] >> place grestore } def",
    );
    let f = m.render_at(0.0).unwrap();
    let px = |x: u32, y: u32| {
        let o = ((y * f.width + x) * 4) as usize;
        [
            f.premultiplied[o],
            f.premultiplied[o + 1],
            f.premultiplied[o + 2],
        ]
    };
    // The turned box spans about 28 units each way from (100, 50); its
    // bounding corners (e.g. 76, 26 in canvas units, rows from the top) lie
    // outside the box itself.
    for (x, y) in [(75, 25), (125, 25), (75, 75), (125, 75)] {
        assert_eq!(px(x, y), [0, 0, 255], "corner {x},{y} was touched");
    }
    // And the middle is white.
    assert!(px(100, 50)[0] > 200);
}

#[test]
fn a_component_using_a_library_its_child_loaded_still_owns_its_words() {
    let mut m = load(
        "/outer << /Size [10 10]
             /Setup { /child << /Setup { /pkstage use } /Scene { } >> component /pkstage use }
             /Scene { /accent rgbof pop pop == } >> component
         /rgbof { pop 9 8 7 } def
         /scene { /outer << >> place } def",
    );
    assert_eq!(printed(&mut m, 0.0), "1.0");
}

#[test]
fn a_rotated_components_vignette_and_grain_stay_inside_its_rotated_box() {
    // An empty component turned 45 degrees: vignette and filmgrain darken
    // and speckle only its turned box, not the corners of its bounds.
    for fx in ["0.8 vignette", "1 filmgrain"] {
        let mut m = load(&format!(
            "/b << /Size [40 40] /Scene {{ {fx} }} >> component
             /scene {{ 0.5 setgray 0 0 200 100 rectfill
                      gsave 100 50 translate 45 rotate -20 -20 translate /b << /Box [0 0 40 40] >> place grestore }} def"
        ));
        let f = m.render_at(0.0).unwrap();
        let px = |x: u32, y: u32| {
            let o = ((y * f.width + x) * 4) as usize;
            [
                f.premultiplied[o],
                f.premultiplied[o + 1],
                f.premultiplied[o + 2],
            ]
        };
        let ground = px(5, 5);
        for (x, y) in [(75, 25), (125, 25), (75, 75), (125, 75)] {
            assert_eq!(px(x, y), ground, "{fx}: corner {x},{y} was touched");
        }
    }
}

#[test]
fn a_playlist_made_in_a_components_setup_plays_its_scenes() {
    let mut m = load(
        "/outer << /Size [40 40]
             /Setup { /show [ [1 /spinner] ] << >> playlist }
             /Scene { /show << >> place } >> component
         /scene { /outer << >> place } def",
    );
    m.render_at(0.5).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_playlist_forwards_its_seed() {
    let mut m = load(
        "/show [ [1 { movieseed == }] ] << /Seed 7 >> playlist
         /scene { /show << >> place } def",
    );
    assert_eq!(printed(&mut m, 0.5), "7");
}

/// What `unitscale` gives in the scene and in a placed component, rounded
/// to 3 decimals, at render scale `scale`.
fn unitscales(scale: f64) -> String {
    let body = "/r { unitscale 1000 mul round 1000 div } def
        /u << /Size [50 40] /Scene { [ r gsave 2 2 scale r grestore ] == } >> component
        /scene { [ r gsave 100 50 3 0 camera r grestore gsave 30 rotate 0.5 0.5 scale r grestore ] ==
                 /u << /Box [0 0 100 80] >> place /u << /Box [0 0 25 20] >> place } def";
    let options = Options {
        scale: psanim::Scale::Factor(scale),
        ..Options::default()
    };
    let mut m = Movie::load(&format!("{HEAD}{body}"), &options).unwrap_or_else(|e| panic!("{e}"));
    printed(&mut m, 0.0).replace('\n', " ")
}

#[test]
fn unitscale_is_the_current_unit_in_radius_units() {
    // 1 at the top, the zoom under a camera, the scale after `scale` (a
    // rotation changes nothing); 1 at a component's top whatever its box,
    // since radii there are in its own units; the same at any render scale.
    let want = "[1.0 3.0 0.5] [1.0 2.0] [1.0 2.0]";
    assert_eq!(unitscales(1.0), want);
    assert_eq!(unitscales(2.0), want);
}

#[test]
fn a_radius_times_unitscale_blurs_with_the_picture() {
    // A square blurred under a zoom of 2 with `unitscale` is the square
    // twice the size blurred twice as much at the top.
    let frame = |scene: &str| {
        let mut m = load(&format!("/scene {{ {scene} }} def"));
        m.render_at(0.0).unwrap().premultiplied.to_vec()
    };
    let zoomed = frame(
        "gsave 100 50 2 0 camera 3 unitscale mul { 1 1 1 setrgbcolor 90 45 20 10 rectfill } blurred grestore",
    );
    let plain = frame("6 { 1 1 1 setrgbcolor 80 40 40 20 rectfill } blurred");
    assert!(plain.iter().any(|&v| v > 0 && v < 255), "no soft edge");
    assert_eq!(zoomed, plain);
}

/// A component that publishes a track, a dictionary, parts and some text,
/// and prints its own copies of the first two when it is drawn.
const PUBLISHER: &str = "/pub << /Size [50 40] /Duration 4
    /Setup { /Gap 1 param /gap exch def
             /hits [ 1 1 3 { gap mul } for ] def /marks << /go 0.5 >> def }
    /Publish { << /Hits hits /Marks marks /Parts [ [0 1] [1 2.5] ]
                  /Note (hi) /Wide width /None null >> }
    /Scene { [ hits aload pop marks /go get ] == } >> component\n";

#[test]
fn a_movie_reads_what_each_instance_publishes_as_soon_as_it_is_made() {
    // Before the movie's own `animation`, so /Duration can come from it.
    let m = Movie::load(
        &format!(
            "{PUBLISHER}/slow /pub << /Params << /Gap 2 >> >> instance
             << /Size [200 100] /Duration /slow /Hits componentvalue 2 get >> animation
             /scene {{ }} def"
        ),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.meta().duration, 6.0);
    // In setup, and in a scene inside a time scope, where the answer is the
    // same. /Publish saw the component's own canvas, not the movie's.
    let mut m = load(&format!(
        "{PUBLISHER}/slow /pub << /Params << /Gap 2 >> >> instance
         /early /pub /Hits componentvalue def
         /scene {{ 1 {{ [ early /slow /Hits componentvalue /pub /Wide componentvalue
                       /pub /Note componentvalue /pub /None componentvalue ] == }} delayed }} def"
    ));
    assert_eq!(printed(&mut m, 1.5), "[[1 2 3] [2 4 6] 50.0 (hi) null]");
}

#[test]
fn published_times_come_back_on_the_clock_the_instance_is_placed_on() {
    let mut m = load(&format!(
        "{PUBLISHER}/on << /At 3 /Speed 2 /Box [0 0 50 40] >> def
         /scene {{ [ /pub /Hits on componentvalue /pub /Parts on componentvalue
                   /pub /Marks on componentvalue /go get /pub /None on componentvalue
                   /pub /Hits << >> componentvalue ] == }} def"
    ));
    assert_eq!(
        printed(&mut m, 0.0),
        "[[3.5 4.0 4.5] [[3.0 3.5] [3.5 4.25]] 3.25 null [1.0 2.0 3.0]]"
    );
    // It is what `place` does with the same options: at each time given
    // back, the instance's own clock reads the time it published.
    let mut m = load(
        "/c << /Duration 4 /Publish << /T [0.5 1.25 3] >> /Scene { now == } >> component
         /on << /At 0.75 /Speed 1.6 >> def
         /scene { /c on place } def",
    );
    for t in [0.5, 1.25, 3.0] {
        let own: f64 = printed(&mut m, 0.75 + t / 1.6).parse().unwrap();
        assert!((own - t).abs() < 1e-9, "{own} at {t}");
    }
}

#[test]
fn changing_what_was_read_changes_nothing_in_the_component() {
    let mut m = load(&format!(
        "{PUBLISHER}/h /pub /Hits componentvalue def h 0 99 put
         /pub /Marks componentvalue /go 99 put
         /pub /Parts componentvalue 0 get 0 99 put
         /pub /Note componentvalue 0 65 put
         /scene {{ /pub << >> place
                  [ /pub /Hits componentvalue /pub /Marks componentvalue /go get
                    /pub /Parts componentvalue /pub /Note componentvalue ] == }} def"
    ));
    assert_eq!(
        printed(&mut m, 0.0),
        "[1 2 3 0.5]\n[[1 2 3] 0.5 [[0 1] [1 2.5]] (hi)]"
    );
    // Nor the other way: what the component does to its own later.
    let mut m = load(
        "/c << /Setup { /a [1 2] def } /Publish { << /A a >> } /Scene { a 0 7 put } >> component
         /scene { /c << >> place /c /A componentvalue == } def",
    );
    assert_eq!(printed(&mut m, 0.0), "[1 2]");
}

#[test]
fn a_component_publishes_what_its_own_component_does() {
    let mut m = load(
        "/outer << /Duration 5
           /Setup { /inner << /Publish << /T [1 2] >> /Scene { } >> component /in << /At 0.5 >> def }
           /Publish { << /T /inner /T in componentvalue >> }
           /Scene { /inner in place } >> component
         /scene { /outer /T << /At 10 >> componentvalue == } def",
    );
    assert_eq!(printed(&mut m, 0.0), "[11.5 12.5]");
    // The movie does not see into it.
    let e = load_err(
        "/outer << /Setup { /inner << /Publish << /T 1 >> /Scene { } >> component } /Scene { } >> component
         /inner /T componentvalue /scene { } def",
    );
    assert!(e.contains("no component named /inner"), "{e}");
}

#[test]
fn reading_what_is_not_published_names_the_instance_and_what_is() {
    let e = load_err(&format!(
        "{PUBLISHER}/two /pub << >> instance /two /hits componentvalue /scene {{ }} def"
    ));
    assert!(
        e.contains("/two publishes no /hits: it publishes /Hits /Marks /None /Note /Parts /Wide"),
        "{e}"
    );
    assert!(e.contains("in `componentvalue`"), "{e}");
    let e = load_err(
        "/x << /Setup { /n 1 def } /Scene { } >> component /x /n componentvalue /scene { } def",
    );
    assert!(
        e.contains("/x publishes no /n: it publishes nothing"),
        "{e}"
    );
    // A playlist is a component that publishes nothing.
    let e = load_err(
        "/a << /Scene { } >> component /pl [ [1 /a] ] << >> playlist
         /pl /T componentvalue /scene { } def",
    );
    assert!(e.contains("/pl publishes no /T"), "{e}");
}

#[test]
fn only_times_move_to_another_clock() {
    let e = load_err(&format!(
        "{PUBLISHER}/pub /Note << /At 1 >> componentvalue /scene {{ }} def"
    ));
    assert!(e.contains("/pub /Note holds text"), "{e}");
    // `place`'s options, all of them, and no others: a misspelt /At would
    // leave the times where they were.
    load(&format!(
        "{PUBLISHER}/pub /Hits << /At 1 /Speed 2 /Box [0 0 9 9] /Before /hold /After /hold >> componentvalue pop
         /scene {{ }} def"
    ));
    let e = load_err(&format!(
        "{PUBLISHER}/pub /Hits << /at 1 >> componentvalue /scene {{ }} def"
    ));
    assert!(e.contains("in `componentvalue`"), "{e}");
    assert!(e.contains("unknown option /at: did you mean /At?"), "{e}");
    for opts in ["/Speed 0", "/Speed -1", "/Speed (2)", "/At /x"] {
        let e = load_err(&format!(
            "{PUBLISHER}/pub /Hits << {opts} >> componentvalue /scene {{ }} def"
        ));
        assert!(e.contains("/Speed above 0"), "{opts}: {e}");
    }
}

/// The error of the frame at time 0, when setup went well.
fn frame_err(body: &str) -> String {
    match load(body).render_at(0.0) {
        Ok(_) => panic!("expected an error"),
        Err(e) => format!("{e}"),
    }
}

/// #788: `/at 5` started the part at 0 and said nothing.
#[test]
fn an_option_place_does_not_take_is_named() {
    let finale = "/finale /fireworks << /Params << /Style /finale >> >> instance";
    let e = frame_err(&format!(
        "{finale} /scene {{ /finale << /at 5 >> place }} def"
    ));
    assert!(e.contains("in `place`"), "{e}");
    assert!(
        e.contains(
            "unknown option /at: did you mean /At? The options are /At /Speed /Box /Before /After"
        ),
        "{e}"
    );
    // Nothing close: the list alone. Of several, always the same one.
    let e = frame_err(&format!(
        "{finale} /scene {{ /finale << /At 1 /Zoom 2 /Start 5 >> place }} def"
    ));
    assert!(
        e.contains("unknown option /Start. The options are /At"),
        "{e}"
    );
    // No options, or the operands the wrong way round.
    for scene in ["/finale place", "<< /At 5 >> /finale place"] {
        let e = frame_err(&format!("{finale} /scene {{ {scene} }} def"));
        assert!(e.contains("typecheck in `place`"), "{scene}: {e}");
        assert!(e.contains("/name << /At 2 >> place"), "{scene}: {e}");
    }
    // Every option it has.
    load(&format!(
        "{finale} /scene {{ /finale << /At 0 /Speed 2 /Box [0 0 9 9] /Before /hold /After /run >> place }} def"
    ))
    .render_at(0.0)
    .unwrap();
}

/// #793: `/After /hlod` was taken for /hide.
#[test]
fn a_value_place_does_not_know_is_named() {
    for (opts, why) in [
        (
            "/After /hlod",
            "unknown value /hlod for /After. /After takes /hide /hold /loop /run",
        ),
        ("/After /Hold", "did you mean /hold?"),
        ("/After true", "unknown value true for /After"),
        (
            "/Before /loop",
            "unknown value /loop for /Before. /Before takes /hide /hold",
        ),
    ] {
        let e = frame_err(&format!(
            "/a << /Scene {{ }} >> component /scene {{ /a << {opts} >> place }} def"
        ));
        assert!(e.contains("in `place`"), "{opts}: {e}");
        assert!(e.contains(why), "{opts}: {e}");
    }
    // Every value there is, and text for a name.
    for after in ["/hide", "/hold", "/loop", "/run", "(hold)"] {
        for before in ["/hide", "/hold", "(hide)"] {
            load(&format!(
                "/a << /Scene {{ }} >> component
                 /scene {{ /a << /Before {before} /After {after} >> place }} def"
            ))
            .render_at(0.0)
            .unwrap();
        }
    }
}

/// The remarks once the frame at time 0 is drawn.
fn param_notes(body: &str) -> Vec<String> {
    let mut m = load(body);
    m.render_at(0.0).unwrap();
    m.param_notes()
}

#[test]
fn a_misspelt_parameter_is_a_remark() {
    for given in ["/Stile", "/style", "/stile", "/STYLE"] {
        assert_eq!(
            param_notes(&format!(
                "/g /fireworks << /Params << {given} /finale >> >> instance
                 /scene {{ /g << >> place }} def"
            )),
            [format!(
                "/g (the catalog's /fireworks) was given {given} in /Params and did not read it: did you mean /Style?"
            )]
        );
    }
    let part = "/a << /Setup { /Speed 1 param pop /Low 0 param pop } /Scene { } >> component";
    assert_eq!(
        param_notes(&format!(
            "{part} /b /a << /Params << /Sped 2 >> >> instance /scene {{ }} def"
        )),
        ["/b was given /Sped in /Params and did not read it: did you mean /Speed?"]
    );
}

#[test]
fn a_parameter_that_may_be_meant_is_no_remark() {
    let part = "/a << /Setup { /Speed 1 param pop /Low 0 param pop } /Scene { } >> component";
    let quiet = |body: &str| assert_eq!(param_notes(body), Vec::<String>::new(), "{body}");
    // Close to nothing, too short to tell, or beside the name it resembles.
    for given in ["/Text (x)", "/Row 1", "/Speeds 2 /Speed 1"] {
        quiet(&format!(
            "{part} /b /a << /Params << {given} >> >> instance /scene {{ }} def"
        ));
    }
    // Read as late as the scene.
    quiet(
        "/a << /Setup { /Speed 1 param pop } /Scene { /Speeds 1 param pop } >> component
         /b /a << /Params << /Speeds 2 >> >> instance /scene { /b << >> place } def",
    );
    // One set given to two components, and the other reads it.
    quiet(&format!(
        "{part} /c << /Setup {{ /Speeds 1 param pop }} /Scene {{ }} >> component
         /all << /Speeds 2 >> def
         /b /a << /Params all >> instance /d /c << /Params all >> instance /scene {{ }} def"
    ));
}

#[test]
fn an_option_instance_does_not_take_is_named() {
    let e = load_err("/g /fireworks << /Style /finale >> instance /scene { } def");
    assert!(e.contains("in `instance`"), "{e}");
    assert!(
        e.contains("unknown option /Style. The options are /Seed /Params"),
        "{e}"
    );
    assert!(e.contains("inside /Params"), "{e}");
    let e = load_err("/g /fireworks << /seed 2 >> instance /scene { } def");
    assert!(e.contains("did you mean /Seed?"), "{e}");
    let e = load_err("/g /fireworks instance /scene { } def");
    assert!(e.contains("typecheck in `instance`"), "{e}");
}

#[test]
fn a_components_declaration_is_checked_as_a_movies_is() {
    let e = load_err("/g << /Duraton 4 /Scene { } >> component /scene { } def");
    assert!(
        e.contains("the dictionary of component /g has an unknown key /Duraton"),
        "{e}"
    );
    assert!(e.contains("did you mean /Duration?"), "{e}");
    assert!(e.contains("/Setup"), "{e}");
    // A key that only a movie may have is refused for that, not as unknown.
    let e = load_err("/g << /Step { } /Scene { } >> component /scene { } def");
    assert!(e.contains("a component cannot have a /Step"), "{e}");
    assert!(!e.contains("unknown"), "{e}");
    // Every key a movie's declaration may have and a component's does not
    // use: a component's file is a movie too.
    load(
        "/g << /Size [9 9] /Duration 2 /FPS 30 /Seed 3 /Background [0 0 0] /Title (t)
               /Description (d) /Loop true /Cuts [1] /Cues [] /TypeFloor 9 /Bleed 0
               /StepRate 30 /MotionBlur 2 /Shutter 0.5 /Publish << >> /Setup { } /Scene { } >> component
         /scene { /g << >> place } def",
    )
    .render_at(0.0)
    .unwrap();
}

/// A dictionary was taken for the instance itself: ``undefined name `dur` ``.
#[test]
fn a_components_length_and_size_take_only_its_name() {
    let finale = "/finale /fireworks << >> instance /scene { } def";
    let e = load_err(&format!("{finale} /finale << /At 5 >> componentduration"));
    assert!(e.contains("typecheck in `componentduration`"), "{e}");
    assert!(e.contains("it takes only a name"), "{e}");
    assert!(e.contains("/At + duration / /Speed"), "{e}");
    let e = load_err(&format!(
        "{finale} /finale << /Box [0 0 9 9] >> componentsize"
    ));
    assert!(e.contains("typecheck in `componentsize`"), "{e}");
    assert!(e.contains("it takes only a name"), "{e}");
}

#[test]
fn what_cannot_be_published_is_refused_where_it_is_published() {
    for (publish, why) in [
        ("<< /P { 1 } >>", "/P holds a procedure"),
        ("<< /P [ 1 [ { } ] ] >>", "/P holds a procedure"),
        ("<< /P 1 dict dup dup /me exch put >>", "inside itself"),
        ("[ 1 2 ]", "/Publish is a dictionary"),
        ("{ 3 }", "/Publish is a dictionary"),
        ("{ }", "leaves one dictionary"),
        ("{ 1 << >> }", "leaves one dictionary"),
    ] {
        let e = load_err(&format!(
            "/x << /Publish {publish} /Scene {{ }} >> component /scene {{ }} def"
        ));
        assert!(e.contains(why), "{publish}: {e}");
        // The same file on its own says so too, so `check` on it is enough.
        let alone = format!("<< /Publish {publish} >> animation /scene {{ }} def");
        let e = match Movie::load(&alone, &Options::default()) {
            Ok(_) => panic!("{publish}: expected an error"),
            Err(e) => format!("{e}"),
        };
        assert!(e.contains(why), "alone, {publish}: {e}");
    }
    // What counts is what it holds when setup ends, on its own as in a movie.
    let filled = |first: &str, then: &str| {
        let file = format!(
            "/m << /a {first} >> def << /Publish << /M m >> >> animation m /a {then} put /scene {{ }} def"
        );
        let alone = Movie::load(&file, &Options::default())
            .map(|_| ())
            .map_err(|e| e.to_string());
        let dir = std::env::temp_dir().join(format!("psanim-publish-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("part.ps"), &file).unwrap();
        let placed = Movie::load(
            "/x (part.ps) component << /Size [9 9] >> animation /scene { } def",
            &Options {
                base_dir: Some(dir.clone()),
                ..Options::default()
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string());
        std::fs::remove_dir_all(&dir).unwrap();
        (alone, placed)
    };
    let (alone, placed) = filled("{ 1 }", "2");
    assert!(alone.is_ok() && placed.is_ok(), "{alone:?} {placed:?}");
    for e in <[_; 2]>::from(filled("2", "{ 1 }")) {
        let e = e.unwrap_err();
        assert!(e.contains("/M holds a procedure"), "{e}");
    }
    // A dictionary's keys come back as names, whatever they were.
    let mut m = load(
        "/x << /Publish << /P << 1 (a) /2 (b) >> >> /Scene { } >> component
         /scene { /x /P componentvalue dup /1 get == /2 get == } def",
    );
    assert_eq!(printed(&mut m, 0.0), "(a)\n(b)");
}

/// Two overlapping rectangles, each at the opacity it sets.
const TWO: &str = "/two << /Size [200 100] /Duration 4 /Scene {
    1 setalpha 1 0 0 setrgbcolor 20 20 100 60 rectfill
    0 1 0 setrgbcolor 80 20 100 60 rectfill } >> component\n";

/// The colours at x = 50, 100 and 150 half-way up, on a blue ground.
fn row(body: &str, scene: &str) -> [[u8; 3]; 3] {
    let mut m = load(&format!(
        "{body}/scene {{ 0 0 1 setrgbcolor 0 0 200 100 rectfill {scene} }} def"
    ));
    let f = m.render_at(1.0).unwrap_or_else(|e| panic!("{scene}: {e}"));
    let (w, h) = (f.width as usize, f.height as usize);
    [50, 100, 150].map(|x| {
        let at = 4 * (h / 2 * w + x * w / 200);
        [0, 1, 2].map(|c| f.premultiplied[at + c])
    })
}

#[test]
fn a_placement_below_full_opacity_is_one_picture() {
    let place = "/two << >> place";
    let half = row(TWO, &format!("0.5 setalpha {place}"));
    // The red does not show through the green, though both are at 0.5.
    let green = half[2];
    assert_eq!(half[1], green);
    assert!(green[0] == 0 && green[1].abs_diff(128) < 2 && green[2].abs_diff(128) < 2);
    assert_eq!(half, row(TWO, &format!("0.5 {{ {place} }} faded")));
    assert_eq!(row(TWO, &format!("0 setalpha {place}")), [[0, 0, 255]; 3]);
    // Its own ground fades with it, and so does a component inside it, once.
    let nested = format!(
        "{TWO}/out << /Size [200 100] /Duration 4 /Background [1 0 0]
           /Scene {{ {place} }} >> component\n"
    );
    let half_out = row(&nested, "0.5 setalpha /out << >> place");
    assert_eq!(half_out, half);
    // In a transparency group too, and whatever the movie calls `faded`.
    let group = format!("<< >> begingroup 0.5 setalpha {place} endgroup");
    for (a, b) in row(TWO, &group).iter().zip(&half) {
        assert!(
            a.iter().zip(b).all(|(a, b)| a.abs_diff(*b) < 2),
            "{a:?} {b:?}"
        );
    }
    let own = format!("{TWO}/faded {{ pop pop }} def\n");
    assert_eq!(row(&own, &format!("0.5 setalpha {place}")), half);
    // The caller's opacity and layers are as they were, after an error too.
    let mut m = load(&format!(
        "{TWO}/bad << /Size [9 9] /Duration 4 /Scene {{ 0.2 setalpha nosuchword }} >> component
         /scene {{ 0.5 setalpha {place} currentalpha ==
           {{ /bad << >> place }} stopped == clear currentalpha == }} def"
    ));
    assert_eq!(printed(&mut m, 1.0).replace('\n', " "), "0.5 true 0.5");
}

#[test]
fn a_placement_blends_with_the_page_as_the_caller_has_it() {
    // At full opacity there is no layer: what a component adds to the page
    // is added to the page.
    let glow = "/glow << /Size [200 100] /Duration 4 /Scene {
        1 /add { 0.4 0 0 setrgbcolor 20 20 160 60 rectfill } blended } >> component\n";
    assert_eq!(row(glow, "/glow << >> place"), [[102, 0, 255]; 3]);
    // Marks that multiply still do below it, from the whole to nothing.
    let cyan = "/cyan << /Size [200 100] /Duration 4 /Scene {
        0 1 1 setrgbcolor 20 20 160 60 rectfill } >> component\n";
    let on = |alpha: &str| {
        let scene = format!(
            "1 0 1 setrgbcolor 0 0 200 100 rectfill
             /Multiply setblendmode {alpha} setalpha /cyan << >> place"
        );
        row(cyan, &scene)[1]
    };
    assert_eq!(on("1"), [0, 0, 255]);
    assert_eq!(on("0"), [255, 0, 255]);
    let half = on("0.5");
    assert!(
        half[0].abs_diff(128) < 2 && half[1..] == [0, 255],
        "{half:?}"
    );
}
