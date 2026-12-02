//! The clock entries of the catalog: the time comes from the host (a start
//! and the movie's own time, or a signal), never from the wall clock.

use psanim::{Movie, Options, Param};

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

const CLOCKS: &[&str] = &[
    "clock-analog",
    "clock-digital",
    "clock-ledsign",
    "clock-morph",
];

fn load(name: &str, start: Option<Param>) -> Movie {
    let src = psanim::catalog::source(name).unwrap();
    let mut opts = Options::default();
    // The sign scrolls with the movie's time, which these tests move.
    opts.params.insert("Scroll".into(), Param::Number(0.0));
    if let Some(p) = start {
        opts.params.insert("Start".into(), p);
    }
    Movie::load(src, &opts).unwrap_or_else(|e| panic!("/{name}: {e}"))
}

fn at(m: &mut Movie, t: f64) -> Vec<u8> {
    m.render_at(t).unwrap().premultiplied.to_vec()
}

#[test]
fn a_clock_is_a_pure_function_of_start_and_movie_time() {
    for name in CLOCKS {
        let mut m = load(name, Some(Param::parse("12:34:56")));
        let t0 = at(&mut m, 0.0);
        // The same moment twice is the same picture (nothing reads a clock).
        assert_eq!(t0, at(&mut m, 0.0), "/{name} is not repeatable");
        // Time passes: ten seconds on, the picture is different.
        assert_ne!(t0, at(&mut m, 10.0), "/{name} does not show time passing");
        // A start ten seconds later at movie time 0 is the clock ten seconds on.
        let mut later = load(name, Some(Param::parse("12:35:06")));
        assert_eq!(
            at(&mut later, 0.0),
            at(&mut m, 10.0),
            "/{name}: start + time"
        );
        // The start as seconds is the start as text.
        let mut secs = load(name, Some(Param::Number(45_296.0)));
        assert_eq!(at(&mut secs, 0.0), t0, "/{name}: seconds and text agree");
    }
}

#[test]
fn a_signal_drives_a_clock_the_way_a_start_does() {
    for name in CLOCKS {
        let src = psanim::catalog::source(name).unwrap();
        let mut opts = Options::default();
        opts.params.insert("Scroll".into(), Param::Number(0.0));
        opts.params.insert("Signal".into(), Param::parse("clock"));
        let mut live = Movie::load(src, &opts).unwrap();
        live.set_signal("clock", 45_296.0);
        let mut started = load(name, Some(Param::parse("12:34:56")));
        // The movie time does not matter in signal mode: the page sets the time.
        assert_eq!(at(&mut live, 7.0), at(&mut started, 0.0), "/{name}");
        live.set_signal("clock", 45_300.5);
        let mut later = load(name, Some(Param::Number(45_300.5)));
        assert_eq!(at(&mut live, 7.0), at(&mut later, 0.0), "/{name}");
    }
}

#[test]
fn the_morphing_clock_melts_into_the_next_digit_and_is_whole_on_the_second() {
    let mut m = load("clock-morph", Some(Param::parse("00:00:07")));
    let whole = at(&mut m, 0.0);
    // Inside the melt, before the second ends, the last digit is between 7 and 8.
    let melting = at(&mut m, 0.8);
    assert_ne!(melting, whole);
    let mut eight = load("clock-morph", Some(Param::parse("00:00:08")));
    let next = at(&mut eight, 0.0);
    assert_ne!(melting, next);
    // On the stroke of the second the new digit is whole (the polygon drawn
    // at u = 1 is the outline, which differs from the pen stroke only at the
    // edge pixels), so it is closer to the 8 than the melting frame was.
    let diff = |a: &[u8], b: &[u8]| {
        a.iter()
            .zip(b)
            .map(|(x, y)| x.abs_diff(*y) as u64)
            .sum::<u64>()
    };
    let almost = at(&mut m, 0.999);
    assert!(diff(&almost, &next) < diff(&melting, &next) / 4);
}

#[test]
fn every_theme_draws_every_clock() {
    for name in CLOCKS {
        let src = psanim::catalog::source(name).unwrap();
        let mut seen = Vec::new();
        for theme in ["midnight", "amber", "paper", "phosphor"] {
            let mut opts = Options::default();
            opts.params.insert("Theme".into(), Param::parse(theme));
            let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("/{name} {theme}: {e}"));
            let px = at(&mut m, 1.0);
            assert!(
                px.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
                "/{name} {theme} is empty"
            );
            assert!(
                !seen.contains(&px),
                "/{name}: {theme} looks like another theme"
            );
            seen.push(px);
        }
    }
}

#[test]
fn the_led_sign_clock_can_be_set_in_the_diode7_face() {
    let src = psanim::catalog::source("clock-ledsign").unwrap();
    let mut opts = Options::default();
    opts.params.insert("Scroll".into(), Param::Number(0.0));
    opts.params.insert("Start".into(), Param::parse("10:00:00"));
    let mut own = Movie::load(src, &opts).unwrap();
    opts.params
        .insert("Font".into(), Param::Text(face("diode7").into()));
    let mut face = Movie::load(src, &opts).unwrap();
    // Diode7's zero is slashed and pkpixel's is not: the same time, other dots.
    assert_ne!(at(&mut own, 0.0), at(&mut face, 0.0));
    assert_eq!(at(&mut face, 0.0), at(&mut face, 0.0));
}

/// One frame of a catalog entry with these parameters, premultiplied RGBA.
fn frame_with(name: &str, params: &[(&str, &str)], t: f64) -> Vec<u8> {
    let src = psanim::catalog::source(name).unwrap();
    let mut opts = Options::default();
    for (k, v) in params {
        opts.params.insert((*k).into(), Param::parse(v));
    }
    let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("/{name}: {e}"));
    at(&mut m, t)
}

/// An entry, its parameters, and the moment to look at.
type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], f64);

#[test]
fn unlit_elements_take_their_own_opacity_over_whatever_is_behind() {
    // Each entry with no panel or ground under it, so every pixel is the
    // entry's own: lit elements, unlit ones, and transparency.
    // The blinking clock at 0.75 s is in its dim half: unlit colons too.
    let cases: &[Case] = &[
        ("clock-digital", &[("Panel", "0"), ("Blink", "0")], 1.0),
        ("clock-digital", &[("Panel", "0"), ("Blink", "1")], 0.75),
        ("clock-ledsign", &[("Panel", "0"), ("Scroll", "0")], 1.0),
        ("automaton", &[("Look", "led"), ("Ground", "none")], 1.0),
    ];
    for (name, base, t) in cases {
        let with = |unlit: Option<&str>| {
            let mut p = base.to_vec();
            if let Some(u) = unlit {
                p.push(("Unlit", u));
            }
            frame_with(name, &p, *t)
        };
        let (dflt, none, faint) = (with(None), with(Some("0")), with(Some("0.12")));
        let px = |v: &[u8]| v.as_chunks::<4>().0.to_vec();
        let (dflt, none, faint) = (px(&dflt), px(&none), px(&faint));
        // The pixels an unlit element makes opaque by default and that are
        // (nearly) clear without it; the automaton's glow tints them all a
        // little.
        let unlit: Vec<usize> = (0..dflt.len())
            .filter(|&i| dflt[i][3] == 255 && none[i][3] < 128)
            .collect();
        assert!(!unlit.is_empty(), "/{name}: Unlit 0 hides nothing");
        // At 0.12 they are faint: at most 12 per cent more covered than
        // without them, and drawn.
        let more = |i: usize| i32::from(faint[i][3]) - i32::from(none[i][3]);
        assert!(
            unlit.iter().all(|&i| more(i) <= 32),
            "/{name}: Unlit 0.12 is not faint"
        );
        assert!(
            unlit.iter().any(|&i| more(i) >= 25),
            "/{name}: Unlit 0.12 draws nothing"
        );
        // The lit elements do not change with the unlit ones' opacity.
        let lit: Vec<usize> = (0..none.len()).filter(|&i| none[i][3] == 255).collect();
        assert!(!lit.is_empty(), "/{name}: nothing lit");
        assert!(
            lit.iter().all(|&i| faint[i] == none[i]),
            "/{name}: the unlit opacity leaks into the lit elements"
        );
    }
}

#[test]
fn the_morphing_clock_dims_its_blinking_colons_to_the_unlit_opacity() {
    let base = [("Blink", "1"), ("Panel", "0")];
    // In the dim half of a second, the default is 0.3; 0 hides the colons.
    let dflt = frame_with("clock-morph", &base, 0.75);
    let same = frame_with("clock-morph", &[base[0], base[1], ("Unlit", "0.3")], 0.75);
    let none = frame_with("clock-morph", &[base[0], base[1], ("Unlit", "0")], 0.75);
    assert_eq!(dflt, same);
    assert_ne!(dflt, none);
    // In the lit half the colons are whole whatever /Unlit says.
    assert_eq!(
        frame_with("clock-morph", &base, 0.25),
        frame_with("clock-morph", &[base[0], base[1], ("Unlit", "0")], 0.25)
    );
}
