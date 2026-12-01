//! Typing and terminal sessions: the plan words, and the `terminal` and
//! status entries of the catalog.

use psanim::{Movie, Options};

/// The name pkpixel's table gives the face in PSCat's `lib/fonts/{file}.ps`
/// (the first, if the file defines several), without the slash.
fn face(file: &str) -> &'static str {
    let path = format!("lib/fonts/{file}.ps");
    psanim::pixel_faces()
        .into_iter()
        .find(|(_, f)| *f == path)
        .map(|(n, _)| n)
        .unwrap_or_else(|| panic!("no face for {path} in pkpixel's table"))
}

/// A rendered frame's pixels, kept after its movie is gone.
struct Frame {
    premultiplied: Vec<u8>,
}

const HEAD: &str = "<< /Size [200 120] /Duration 4 /FPS 10 >> animation\n";

fn load(body: &str) -> Movie {
    Movie::load(&format!("{HEAD}{body}"), &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

/// What `expr` prints (with `==`) in the scene at time `t`.
fn eval_at(setup: &str, expr: &str, t: f64) -> String {
    let mut m = load(&format!("{setup}\n/scene {{ {expr} }} def"));
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    m.take_output().trim().to_string()
}

#[test]
fn typing_is_a_pure_function_of_time_and_seed() {
    let setup = "/p (cargo build --release) 5 << /Typos 0.3 >> typingplan def";
    let end = eval_at(setup, "p p planlength 1 add typedat ==", 0.0);
    assert_eq!(end, "(cargo build --release)");
    // The same time asked in any order gives the same text.
    let a = eval_at(setup, "p 0.9 typedat ==", 0.0);
    let b = eval_at(setup, "p 0.9 typedat ==", 3.0);
    assert_eq!(a, b);
    let mid: String = a.trim_matches(|c| c == '(' || c == ')').to_string();
    assert!(!mid.is_empty() && mid.len() < 22, "{mid}");
    // Another seed types differently, so the length differs or the text does.
    let other = eval_at(
        "/p (cargo build --release) 6 << /Typos 0.3 >> typingplan def",
        "p planlength ==",
        0.0,
    );
    let first = eval_at(setup, "p planlength ==", 0.0);
    assert_ne!(other, first);
}

#[test]
fn a_slip_puts_wrong_text_on_screen_that_is_then_corrected() {
    // Ask for a slip at the third letter and look at every moment.
    let out = eval_at(
        "/p (hello world) 2 << /Typos 0 /Slips [2] >> typingplan def",
        "0 0.02 p planlength { dup p exch typedat == pop } for p p planlength typedat ==",
        0.0,
    );
    let states: Vec<&str> = out.lines().collect();
    assert!(
        states.iter().any(|s| !s.contains("(hello world)")
            && s.len() > 3
            && !"(hello world)".starts_with(s)),
        "no wrong state seen: {states:?}"
    );
    assert_eq!(*states.last().unwrap(), "(hello world)");
}

#[test]
fn a_session_gives_the_screen_at_any_time_and_marks_its_moments() {
    let setup = "/s [ [/type (ls)] [/lines (a\\nb\\nc) 0.1] [/mark /listed] [/wait 1] [/type (pwd)] [/out (/home)] ]
         9 << /Prompt (> ) >> sessionplan def";
    let end = eval_at(setup, "s s planlength 1 add 8 40 screenat pop pop ==", 0.0);
    assert!(
        end.contains("(> ls)") && end.contains("(a)") && end.contains("(/home)"),
        "{end}"
    );
    assert!(end.ends_with("(> )]"), "ends at a fresh prompt: {end}");
    // Scrolling: the screen holds only the last rows.
    let tail = eval_at(setup, "s s planlength 1 add 3 40 screenat pop pop ==", 0.0);
    assert!(
        !tail.contains("(> ls)") && tail.contains("(/home)"),
        "{tail}"
    );
    // The mark is a time inside the session, and a name it lacks is -1.
    let m: f64 = eval_at(setup, "s /listed planmark ==", 0.0)
        .parse()
        .unwrap();
    let len: f64 = eval_at(setup, "s planlength ==", 0.0).parse().unwrap();
    assert!(m > 0.5 && m < len, "{m} {len}");
    assert_eq!(eval_at(setup, "s /nope planmark ==", 0.0), "-1.0");
    // The cursor is solid while keys arrive: `last` is the time of the latest event.
    let last: f64 = eval_at(setup, "s 0.3 8 40 screenat exch pop exch pop ==", 0.0)
        .parse()
        .unwrap();
    assert!((0.0..=0.3).contains(&last), "{last}");
}

#[test]
fn a_bad_session_says_what_is_wrong() {
    let err = match Movie::load(
        &format!("{HEAD}/s [ [/dance (x)] ] 1 << >> sessionplan def /scene {{ }} def"),
        &Options::default(),
    ) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("a bad session loaded"),
    };
    assert!(err.contains("unknown kind /dance"), "{err}");
    let mut m = Movie::load(
        &format!("{HEAD}/scene {{ (not a plan) planlength }} def"),
        &Options::default(),
    )
    .unwrap();
    let err = match m.render_at(0.0) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("a string was taken for a plan"),
    };
    assert!(err.contains("plan"), "{err}");
}

// --- the catalog entries --------------------------------------------------

fn place(entry: &str, params: &str, at: f64) -> Frame {
    let src = format!(
        "<< /Size [400 300] /Duration 6 /FPS 10 /Background [0 0 0] >> animation
         /x /{entry} << /Params << {params} >> >> instance
         /scene {{ /x << /Box [0 0 400 300] /After /hold >> place }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{entry}: {e}"));
    let f = m.render_at(at).unwrap_or_else(|e| panic!("{entry}: {e}"));
    Frame {
        premultiplied: f.premultiplied.to_vec(),
    }
}

fn lit(f: &Frame, pred: impl Fn(u8, u8, u8) -> bool) -> usize {
    f.premultiplied
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| pred(p[0], p[1], p[2]))
        .count()
}

fn mean(f: &Frame) -> f64 {
    f.premultiplied
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| f64::from(p[0]) + f64::from(p[1]) + f64::from(p[2]))
        .sum::<f64>()
        / f.premultiplied.len() as f64
}

#[test]
fn the_terminal_shows_the_session_as_it_unfolds_and_is_pure() {
    let params = "/Session [ [/type (ls)] [/out (one\\ntwo)] ] /Glow 0 /Grain 0";
    let early = place("terminal", params, 0.0);
    let late = place("terminal", params, 20.0);
    let (l, e) = (
        lit(&late, |_, g, _| g > 120),
        lit(&early, |_, g, _| g > 120),
    );
    assert!(l > e + 100, "more text late than early: {l} {e}");
    // The same time twice is the same picture.
    assert_eq!(
        place("terminal", params, 2.0).premultiplied,
        place("terminal", params, 2.0).premultiplied
    );
    // Phosphors differ in colour: green dominates one, red the amber.
    let green = place("terminal", &format!("{params} /Phosphor /green"), 20.0);
    let amber = place("terminal", &format!("{params} /Phosphor /amber"), 20.0);
    let g = lit(&green, |r, g, _| g > 150 && g > r);
    let a = lit(&amber, |r, g, _| r > 150 && r > g);
    assert!(g > 20 && a > 20, "{g} {a}");
    assert_eq!(lit(&green, |r, g, _| r > 150 && r > g + 40), 0);
    // The glass is dark where there is no text.
    assert!(mean(&late) < 60.0);
}

#[test]
fn the_terminal_can_be_set_in_the_phosphor_face() {
    let params = "/Session [ [/type (ls)] [/out (one\\ntwo)] ] /Glow 0 /Grain 0";
    let courier = place("terminal", params, 20.0);
    let early = place(
        "terminal",
        &format!("{params} /Font /{}", face("phosphor")),
        0.0,
    );
    let late = place(
        "terminal",
        &format!("{params} /Font /{}", face("phosphor")),
        20.0,
    );
    let (l, e) = (
        lit(&late, |_, g, _| g > 120),
        lit(&early, |_, g, _| g > 120),
    );
    assert!(l > e + 100, "the face shows the session: {l} {e}");
    assert_ne!(late.premultiplied, courier.premultiplied);
}

/// A prompt with characters of more than one byte: ï is two, 👍🏽 eight.
const WIDE_PROMPT: &str = "naïve 👍🏽 > ";

/// Where the terminal draws `WIDE_PROMPT` in `font`, cell by cell, against
/// the cursor `screenat` puts after it (#145). On a 400 x 300 screen with no
/// bezel the text area is 372 wide; 6 rows of 30 columns make the width
/// decide the cell, 372 / 30 = 12.4, with the grid's left edge at 14.
fn check_cells(font: &str) {
    const CW: f64 = 12.4;
    const GX: f64 = 14.0;
    let src = format!(
        "<< /Size [400 300] /Duration 30 /FPS 10 /Background [0 0 0] >> animation
         /x /terminal << /Params << /Session [ [/out (ok)] ] /Prompt ({WIDE_PROMPT}) /Font /{font}
            /Rows 6 /Cols 30 /Typos 0 /Bezel false /Curve 0 /Glow 0 /Grain 0 /Scanlines 0
            /Persistence 0 /Hold 20 >> >> instance
         /scene {{ /x << /Box [0 0 400 300] >> place }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{font}: {e}"));
    let lit = |p: &[u8]| p[0].max(p[1]).max(p[2]) > 90;
    // The cursor blinks once the session is over: frames a tenth of a
    // second apart over two blinks hold it both on and off.
    let frames: Vec<Vec<u8>> = (0..24)
        .map(|k| {
            let f = m
                .render_at(10.0 + 0.1 * f64::from(k))
                .unwrap_or_else(|e| panic!("{font}: {e}"));
            assert_eq!((f.width, f.height), (400, 300));
            f.premultiplied.to_vec()
        })
        .collect();
    let count = |f: &Vec<u8>| f.as_chunks::<4>().0.iter().filter(|p| lit(*p)).count();
    let on = frames.iter().max_by_key(|f| count(f)).unwrap();
    let off = frames.iter().min_by_key(|f| count(f)).unwrap();
    // The cursor: a block lit when it is on and not when it is off, so the
    // columns where many pixels differ (the text shivers by a hair, which
    // changes a few).
    let newly = |x: usize, y: usize| {
        let i = (y * 400 + x) * 4;
        lit(&on[i..i + 4]) && !lit(&off[i..i + 4])
    };
    let tall: Vec<usize> = (0..400)
        .map(|x| (0..300).filter(|&y| newly(x, y)).count())
        .collect();
    let x0 = (0..396)
        .find(|&x| tall[x..x + 4].iter().all(|&n| n >= 15))
        .unwrap_or_else(|| panic!("{font}: no cursor found"));
    let ys: Vec<usize> = (0..300).filter(|&y| newly(x0 + 3, y)).collect();
    let (y0, y1) = (ys[0], ys[ys.len() - 1]);
    // The cursor sits at the prompt's length in characters, as screenat counts.
    let col = eval_at("", &format!("({WIDE_PROMPT}) charcount =="), 0.0);
    let col: f64 = col.parse().unwrap();
    assert_eq!(col, 10.0);
    let want = GX + col * CW;
    assert!(
        (x0 as f64 - want).abs() <= 1.5,
        "{font}: the cursor is at x {x0}, not at column {col} (x {want})"
    );
    // The text in the cursor's row, with the cursor off: x by x, lit or not.
    let row: Vec<bool> = (0..400)
        .map(|x| (y0..=y1).any(|y| lit(&off[(y * 400 + x) * 4..][..4])))
        .collect();
    let last = row.iter().rposition(|&l| l).expect("the prompt is drawn");
    assert!(
        (last as f64) < x0 as f64,
        "{font}: text drawn at x {last}, past the cursor at {x0}: wider than screenat counts"
    );
    // Every character that is not a space lights its own cell, ï and 👍🏽 included.
    let chars = ["n", "a", "ï", "v", "e", " ", "👍🏽", " ", ">", " "];
    for (i, c) in chars.iter().enumerate() {
        let (a, b) = (GX + i as f64 * CW, GX + (i + 1) as f64 * CW);
        let lit_in = (a.ceil() as usize + 1..b.floor() as usize - 1)
            .filter(|&x| row[x])
            .count();
        if *c == " " {
            assert_eq!(lit_in, 0, "{font}: cell {i} should be empty");
        } else {
            assert!(lit_in > 0, "{font}: cell {i} ({c}) is blank");
        }
    }
    assert!(
        m.text_warnings().is_empty(),
        "{font}: {:?}",
        m.text_warnings()
    );
}

#[test]
fn the_terminal_draws_one_cell_per_character_as_screenat_counts() {
    check_cells("Courier-Bold");
}

#[test]
fn the_terminal_draws_non_ascii_in_a_pixel_face_from_an_outline_face() {
    check_cells(face("phosphor"));
}

#[test]
fn a_misspelt_font_is_an_error_not_a_substitute() {
    let src = "<< /Size [400 300] /Duration 2 >> animation
         /x /terminal << /Params << /Font /Phosfor >> >> instance
         /scene { /x << >> place } def";
    let e = match Movie::load(src, &Options::default()) {
        Ok(mut m) => m.render_at(1.0).map(|_| ()).expect_err("a typo must fail"),
        Err(e) => e,
    }
    .to_string();
    assert!(
        e.contains("pixelface") && e.contains(&format!("/{}", face("phosphor"))),
        "{e}"
    );
}

#[test]
fn persistence_leaves_a_fading_trace_when_the_screen_clears() {
    // Clear at about 1 s: with persistence the old text is still faintly there just after.
    let session = "/Session [ [/out (WWWWWWWWWWWWWWWWWWWW\\nWWWWWWWWWWWWWWWWWWWW)] [/wait 1] [/clear] [/wait 3] ] /Glow 0 /Grain 0 /Scanlines 0 /Typos 0";
    let probe = |persist: &str, t: f64| {
        mean(&place(
            "terminal",
            &format!("{session} /Persistence {persist}"),
            t,
        ))
    };
    // Find the moment of the clear from the plan.
    let setup = "/s [ [/out (W)] [/wait 1] [/clear] ] 1 << >> sessionplan def";
    let clear_at: f64 = eval_at(setup, "s planlength ==", 0.0).parse().unwrap();
    let t = clear_at + 0.06;
    let with = probe("1", t);
    let without = probe("0", t);
    assert!(
        with > without + 0.05,
        "persistence {with} vs none {without}"
    );
    // And it has gone a second later.
    let later = probe("1", clear_at + 1.5);
    assert!(later < with);
}

#[test]
fn the_font_is_one_parameter() {
    let a = place(
        "terminal",
        "/Session [ [/out (Hello)] ] /Font /Courier /Glow 0",
        5.0,
    );
    let b = place(
        "terminal",
        "/Session [ [/out (Hello)] ] /Font /Helvetica /Glow 0",
        5.0,
    );
    assert_ne!(a.premultiplied, b.premultiplied);
}

#[test]
fn a_plan_made_in_the_movie_drives_the_terminal_and_the_typist_follows_the_instance_seed() {
    let setup = "/p [ [/type (ls -la)] [/mark /m] [/out (x)] ] 4 << /Prompt (> ) /Tail 0.4 >> sessionplan def
        /a /terminal << /Params << /Plan p /Hold 2 >> >> instance
        /cmd [ [/type (git commit -m wip && git push origin main)] ] def
        /b /terminal << /Seed 1 /Params << /Session cmd >> >> instance
        /c /terminal << /Seed 2 /Params << /Session cmd >> >> instance";
    // The terminal lasts as long as the plan, plus its hold.
    let out = eval_at(setup, "/a componentduration == p planlength ==", 0.0);
    let v: Vec<f64> = out.lines().map(|l| l.parse().unwrap()).collect();
    assert!((v[0] - (v[1] + 2.0)).abs() < 1e-6, "{v:?}");
    // Two instances with other seeds type the same command at another pace.
    let out = eval_at(
        setup,
        "/b componentduration == /c componentduration ==",
        0.0,
    );
    let d: Vec<f64> = out.lines().map(|l| l.parse().unwrap()).collect();
    assert!((d[0] - d[1]).abs() > 1e-6, "{d:?}");
}
