//! True sleep (#78): the engine records what a frame read of the clock,
//! the signals and the events, and `Movie::unchanged_at` says whether a
//! frame now would draw the same picture. Whenever it says so, rendering
//! anyway must give the same pixels: that is checked here on small movies
//! that read each kind of input, on the macOS host's build light, and on
//! every catalog entry.

use psanim::{FrameReads, Movie, Options, Param};

fn load(src: &str) -> Movie {
    Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn pixels(m: &mut Movie, t: f64) -> Vec<u8> {
    m.render_at(t).unwrap().premultiplied.to_vec()
}

/// Render at `t0`, then ask about `t1` and check the answer against a real
/// render at `t1`: a yes must mean the same pixels. Returns the answer.
fn check(m: &mut Movie, t0: f64, t1: f64, between: impl FnOnce(&mut Movie)) -> bool {
    let before = pixels(m, t0);
    between(m);
    let same = m.unchanged_at(t1);
    let after = pixels(m, t1);
    if same {
        assert_eq!(
            before, after,
            "said unchanged from {t0} to {t1}, but the pixels differ"
        );
    }
    same
}

fn reads(m: &Movie) -> FrameReads {
    m.last_frame_reads().expect("a frame was drawn")
}

#[test]
fn a_still_scene_sleeps_and_one_that_reads_the_clock_does_not() {
    let mut m = load(
        "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
         /scene { 1 0 0 setrgbcolor 0 0 8 8 rectfill } def",
    );
    assert!(!m.unchanged_at(0.0), "nothing drawn yet: unknown is a no");
    assert!(check(&mut m, 0.0, 1.5, |_| {}));
    let r = reads(&m);
    assert!(
        !r.time && r.signals.is_empty() && r.events.is_empty() && r.complete,
        "{r:?}"
    );

    for word in [
        "now",
        "progress",
        "globaltime",
        "frame",
        "stepnow",
        "signaltime",
        "realtime",
    ] {
        let mut m = load(&format!(
            "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
             /scene {{ {word} pop 0 0 8 8 rectfill }} def"
        ));
        assert!(!check(&mut m, 0.0, 0.5, |_| {}), "{word} reads the clock");
        assert!(reads(&m).time, "{word}");
        // The same moment again is the same picture.
        pixels(&mut m, 0.5);
        assert!(m.unchanged_at(0.5), "{word} at the same time");
    }
}

#[test]
fn span_and_duration_are_not_reads_of_the_clock() {
    let mut m = load(
        "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
         /scene { span duration add pop 0 0 8 8 rectfill } def",
    );
    assert!(check(&mut m, 0.0, 1.0, |_| {}));
}

fn scoped(scene: &str) -> Movie {
    load(&format!(
        "<< /Size [16 8] /Duration 4 /FPS 10 >> animation
         /scene {{ {scene} }} def"
    ))
}

/// #181: opening a time scope that only shifts or bends the clock is not
/// a read of it; reading the time inside is.
#[test]
fn a_scope_that_only_shifts_the_clock_is_not_a_read_of_it() {
    for scope in [
        "1 { X } delayed",
        "2 { X } timescaled",
        "0.7 { X } looped",
        "0.7 { X } pingpong",
        "{ X } reversed",
        "{ X } globally",
        "1 { span pop X } delayed",
        "1 { 0.5 { X } delayed } delayed",
    ] {
        let still = scope.replace('X', "0 0 8 8 rectfill");
        let mut m = scoped(&still);
        for (t0, t1) in [(0.0, 1.5), (1.5, 3.9), (3.9, 0.2)] {
            assert!(check(&mut m, t0, t1, |_| {}), "{still} {t0} -> {t1}");
        }
        assert!(!reads(&m).time, "{still}");
        let moving = scope.replace('X', "now 3 mul 0 4 4 rectfill");
        let mut m = scoped(&moving);
        assert!(!check(&mut m, 0.0, 1.5, |_| {}), "{moving}");
        assert!(reads(&m).time, "{moving}");
    }
}

/// #181: `attime` and `timewindow` give their time: reading it inside is
/// not a read of the clock, unless the time given came from the clock.
#[test]
fn a_given_time_is_not_a_read_of_the_clock() {
    for scope in [
        "1.25 { X } attime",
        "0.5 2 { X } timewindow",
        "1.25 { 0.25 { X } delayed } attime",
        "1.25 { 0.5 { X } looped } attime",
        "1.25 { 1 2 { X } during } attime",
        "1.25 { 1 { X } after } attime",
        "1.25 { [ 1 { 0 0 2 2 rectfill } 1 { X } ] sequence } attime",
    ] {
        let s = scope.replace('X', "now 3 mul 0 4 4 rectfill progress pop");
        let mut m = scoped(&s);
        for (t0, t1) in [(0.0, 1.5), (1.5, 3.9), (3.9, 0.2)] {
            assert!(check(&mut m, t0, t1, |_| {}), "{s} {t0} -> {t1}");
        }
        assert!(!reads(&m).time, "{s}");
    }
    // A time taken from the clock moves.
    for s in [
        "now { now 3 mul 0 4 4 rectfill } attime",
        "1 { globaltime 3 mul 0 4 4 rectfill } attime",
        "1 { { now 3 mul 0 4 4 rectfill } globally } attime",
        "1 { frame 0 4 4 rectfill } attime",
    ] {
        let mut m = scoped(s);
        assert!(!check(&mut m, 0.0, 1.5, |_| {}), "{s}");
        assert!(reads(&m).time, "{s}");
    }
    // A component placed at a given time still reads its own clock.
    let mut m = load(
        "<< /Size [32 16] /Duration 4 /FPS 10 >> animation
         /ticker << /Size [10 10] /Duration 2 /Scene { now 5 mul 0 5 5 rectfill } >> component
         /scene { 1 { /ticker << /Box [0 0 16 16] >> place } attime } def",
    );
    for (t0, t1) in [(0.0, 1.5), (1.5, 3.9)] {
        check(&mut m, t0, t1, |_| {});
    }
}

/// #181: `during`, `after` and `before` in the movie's own scene keep only
/// whether their window is open, so a still body sleeps until the window
/// opens or closes; a body that reads its clock does not.
#[test]
fn a_window_in_the_scene_sleeps_until_it_opens_or_closes() {
    for (scope, edges) in [
        ("1 2.5 { X } during", &[1.0, 2.5][..]),
        ("1 { X } after", &[1.0][..]),
        ("2.5 { X } before", &[2.5][..]),
    ] {
        let still = scope.replace('X', "0 0 8 8 rectfill span pop");
        let mut m = scoped(&still);
        // Within one side of every edge: asleep. Across one: awake.
        let times = [0.0, 0.5, 0.95, 1.0, 1.05, 2.0, 2.45, 2.5, 2.55, 3.5];
        for w in times.windows(2) {
            let (t0, t1) = (w[0], w[1]);
            let crosses = edges.iter().any(|&e| (t0 < e) != (t1 < e));
            assert_eq!(
                check(&mut m, t0, t1, |_| {}),
                !crosses,
                "{still} {t0} -> {t1}"
            );
        }
        assert!(!reads(&m).time, "{still}");
        let moving = scope.replace('X', "now 3 mul 0 4 4 rectfill");
        let mut m = scoped(&moving);
        assert!(!check(&mut m, 1.2, 1.3, |_| {}), "{moving}");
    }
    // Nested, or inside another scope: a read of the clock.
    for s in [
        "1 3 { 0.5 1 { 0 0 8 8 rectfill } during } during",
        "0.5 { 1 3 { 0 0 8 8 rectfill } during } delayed",
    ] {
        let mut m = scoped(s);
        for w in [0.0, 3.6, 2.0, 1.2, 1.4, 1.6].windows(2) {
            check(&mut m, w[0], w[1], |_| {});
        }
        assert!(reads(&m).time, "{s}");
    }
}

/// #181: under motion blur each sample asks its window at its own time, so
/// a frame whose shutter straddles an edge is drawn.
#[test]
fn a_blurred_window_wakes_when_a_sample_crosses_its_edge() {
    let mut m = load(
        "<< /Size [16 8] /Duration 4 /FPS 10 /MotionBlur 4 /Shutter 0.5 >> animation
         /scene { 1 2 { 0 0 8 8 rectfill } during } def",
    );
    for w in [0.5, 0.9, 0.98, 1.02, 1.5, 1.97, 2.1].windows(2) {
        check(&mut m, w[0], w[1], |_| {});
    }
    // Wholly inside: asleep.
    assert!(check(&mut m, 1.2, 1.6, |_| {}));
}

#[test]
fn a_signal_wakes_the_frame_only_when_its_value_changes() {
    let mut m = load(
        "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
         /scene { /level signal 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    m.set_signal("level", 0.5);
    m.set_signal("other", 1.0);
    // Set again to the same value, and another signal changed: asleep.
    assert!(check(&mut m, 0.0, 1.0, |m| {
        m.set_signal("level", 0.5);
        m.set_signal("other", 2.0);
    }));
    assert_eq!(reads(&m).signals, vec!["level".to_string()]);
    assert!(!reads(&m).time);
    // A new value wakes it.
    assert!(!check(&mut m, 1.0, 1.0, |m| m.set_signal("level", 0.75)));
    // A signal that appears where there was none (it read 0) wakes it too.
    let mut m = load(
        "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
         /scene { /level signal 0 0 setrgbcolor 0 0 16 8 rectfill
                  /late hassignal { 0 0 4 4 rectfill } if } def",
    );
    m.set_signal("level", 1.0);
    assert!(check(&mut m, 0.0, 0.5, |_| {}));
    assert!(!check(&mut m, 0.5, 0.5, |m| m.set_signal("late", 0.0)));
}

#[test]
fn a_recorded_signal_is_read_at_the_time_so_it_wakes_as_time_moves() {
    let mut m = load(
        "<< /Size [16 8] /Duration 4 /FPS 10 >> animation
         /scene { /cpu 0.5 signalago 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    m.record_signal("cpu", 0.0, 0.0);
    m.record_signal("cpu", 2.0, 1.0);
    assert!(
        !check(&mut m, 1.0, 1.5, |_| {}),
        "between two readings the value moves"
    );
    // Past the last reading it holds.
    assert!(check(&mut m, 3.0, 3.5, |_| {}));
    // A new reading wakes it.
    assert!(!check(&mut m, 3.5, 3.5, |m| m.record_signal("cpu", 3.0, 0.0)));
    // A window of readings.
    let mut m = load(
        "<< /Size [16 8] /Duration 4 /FPS 10 >> animation
         /scene { 0 /cpu 1 4 signalseries { add } forall 4 div 0 0 setrgbcolor 0 0 16 8 rectfill
                  /cpu 0 1 3 signalbetween pop } def",
    );
    m.record_signal("cpu", 0.0, 0.0);
    m.record_signal("cpu", 1.0, 1.0);
    assert!(!check(&mut m, 0.5, 0.75, |_| {}));
    assert!(check(&mut m, 2.5, 3.0, |_| {}));
}

/// #340: `signalat` reads a fixed movie time, one input: the frame sleeps
/// as the clock moves, and wakes when the track changes at that time.
#[test]
fn a_signal_read_at_a_fixed_time_sleeps_until_the_track_changes_there() {
    let mut m = load(
        "<< /Size [16 8] /Duration 4 /FPS 10 >> animation
         /scene { /cpu 1 signalat 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    m.record_signal("cpu", 0.0, 0.0);
    m.record_signal("cpu", 2.0, 1.0);
    assert!(
        check(&mut m, 0.0, 3.0, |_| {}),
        "a fixed time does not move"
    );
    let r = reads(&m);
    assert_eq!(r.signals, vec!["cpu".to_string()]);
    assert!(!r.time);
    // A new reading past that time leaves it be; one that moves it wakes it.
    assert!(check(&mut m, 3.0, 3.5, |m| m.record_signal("cpu", 3.0, 0.5)));
    assert!(!check(&mut m, 3.5, 3.5, |m| m.record_signal("cpu", 0.5, 1.0)));
}

#[test]
fn events_wake_the_frame_when_they_change_what_it_reads() {
    // A toggle: the count of clicks so far.
    let mut m = load(
        "<< /Size [16 8] /Duration 10 /FPS 10 >> animation
         /scene { /click eventcount 2 mod 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    assert!(check(&mut m, 0.0, 1.0, |_| {}));
    assert_eq!(reads(&m).events, vec!["click".to_string()]);
    assert!(!check(&mut m, 1.0, 2.0, |m| m.push_event("click", 1.5)));
    assert!(check(&mut m, 2.0, 3.0, |_| {}));
    assert!(!check(&mut m, 3.0, 3.0, |m| m.clear_events("click")));
    // A flash that fades after a click: asleep until a click, awake while
    // it fades (time since the click moves), and the fade is drawn exactly.
    let mut m = load(
        "<< /Size [16 8] /Duration 10 /FPS 10 >> animation
         /scene { /click sinceevent 1 min 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    assert!(check(&mut m, 0.0, 1.0, |_| {}));
    assert!(!check(&mut m, 1.0, 2.0, |m| m.push_event("click", 1.5)));
    assert!(!check(&mut m, 2.0, 2.1, |_| {}));
}

/// #215: `steadyfor` promises the picture holds for a while though the
/// frame read the clock: a blink every 2 s that is still in between.
#[test]
fn a_steady_promise_sleeps_through_the_clock_until_it_ends() {
    let blinker = "<< /Size [16 8] /Duration 10 /FPS 10 >> animation
         /scene {
           now 2 fmod /p exch def
           p 1.8 ge { 0 0 16 8 rectfill } { 1.8 p sub steadyfor 0 0 8 8 rectfill } ifelse
         } def";
    let mut m = load(blinker);
    assert!(check(&mut m, 0.0, 1.0, |_| {}), "inside the promise");
    assert!(check(&mut m, 1.0, 1.7, |_| {}));
    assert!(!check(&mut m, 1.7, 1.85, |_| {}), "past it: the blink");
    assert!(
        !check(&mut m, 1.85, 1.9, |_| {}),
        "no promise while it blinks"
    );
    assert!(
        !check(&mut m, 2.5, 2.0, |_| {}),
        "earlier: a loop's new round"
    );
    // A promise inside a time scope is no promise, and cancels the frame's.
    for scoped in [
        "0 10 { 5 steadyfor } during",
        "5 steadyfor 0 10 { 5 steadyfor } during",
    ] {
        let mut m = load(&format!(
            "<< /Size [16 8] /Duration 10 /FPS 10 >> animation
             /scene {{ {scoped} now 0 8 8 rectfill }} def"
        ));
        assert!(!check(&mut m, 0.0, 1.0, |_| {}), "{scoped}");
    }
    // The shortest promise counts; nonsense is none.
    let mut m = load(
        "<< /Size [16 8] /Duration 10 /FPS 10 >> animation
         /scene { 5 steadyfor 0.5 steadyfor now 0 8 8 rectfill } def",
    );
    assert!(check(&mut m, 0.0, 0.4, |_| {}));
    assert!(!check(&mut m, 0.4, 1.0, |_| {}));
    let mut m = load(
        "<< /Size [16 8] /Duration 10 /FPS 10 >> animation
         /scene { -1 steadyfor now 0 8 8 rectfill } def",
    );
    assert!(!check(&mut m, 0.0, 0.1, |_| {}));
}

/// Within a promise the seconds since an event do not wake the frame; a
/// new event does, and so does a signal the frame read.
#[test]
fn a_steady_promise_still_wakes_for_inputs() {
    let mut m = load(
        "<< /Size [16 8] /Duration 10 /FPS 10 >> animation
         /scene {
           /s /click sinceevent def
           s 0.5 lt { s 16 mul 0 8 8 rectfill } { 5 steadyfor } ifelse
           /x signal 0 4 4 rectfill
         } def",
    );
    m.set_signal("x", 1.0);
    assert!(check(&mut m, 0.0, 1.0, |_| {}));
    assert!(!check(&mut m, 1.0, 1.2, |m| m.push_event("click", 1.1)));
    assert!(!check(&mut m, 1.2, 1.3, |_| {}), "the click still plays");
    assert!(check(&mut m, 2.0, 3.0, |_| {}), "played out: asleep again");
    assert!(!check(&mut m, 3.0, 3.1, |m| m.push_event("click", 3.05)));
    assert!(!check(&mut m, 4.0, 4.1, |m| m.set_signal("x", 2.0)));
    assert!(check(&mut m, 4.1, 4.2, |_| {}));
}

/// Codex on #250: with motion blur, every sample must promise, or the frame
/// keeps none: one sample still moving draws again.
#[test]
fn a_blurred_frame_keeps_a_promise_only_when_every_sample_made_one() {
    let mut m = load(
        "<< /Size [16 8] /Duration 10 /FPS 10 /MotionBlur 2 /Shutter 1 >> animation
         /scene { now 1.05 lt { now 10 mul 0 4 4 rectfill } { 5 steadyfor 10 0 4 4 rectfill } ifelse } def",
    );
    assert!(!check(&mut m, 1.0, 1.1, |_| {}), "one sample still moves");
    assert!(check(&mut m, 1.1, 1.5, |_| {}), "both samples promise");
}

/// Codex on #250: a host that replaces an event track keeps the count but
/// changes the last event: the promise does not cover it.
#[test]
fn a_steady_promise_wakes_when_the_last_event_is_replaced() {
    let mut m = load(
        "<< /Size [16 8] /Duration 10 /FPS 10 >> animation
         /scene { /s /click sinceevent def
           s 0.5 lt { s 16 mul 0 8 8 rectfill } { 5 steadyfor } ifelse } def",
    );
    m.push_event("click", 0.1);
    assert!(check(&mut m, 1.0, 1.5, |_| {}));
    assert!(!check(&mut m, 1.5, 1.6, |m| {
        m.clear_events("click");
        m.push_event("click", 1.55);
    }));
}

#[test]
fn a_component_reads_its_own_clock() {
    // A still component: placing it is checked against the pixels, whatever
    // the engine answers.
    let mut m = load(
        "<< /Size [32 16] /Duration 4 /FPS 10 >> animation
         /dot << /Size [10 10] /Duration 2 /Scene { 0 0 10 10 rectfill } >> component
         /scene { /dot << /Box [0 0 16 16] >> place } def",
    );
    check(&mut m, 0.0, 1.0, |_| {});
    let mut m = load(
        "<< /Size [32 16] /Duration 4 /FPS 10 >> animation
         /ticker << /Size [10 10] /Duration 2 /Scene { now 5 mul 0 5 5 rectfill } >> component
         /scene { /ticker << /Box [0 0 16 16] >> place } def",
    );
    assert!(
        !check(&mut m, 0.0, 1.0, |_| {}),
        "the component reads its clock"
    );
    assert!(reads(&m).time);
}

/// #319: placing a still instance in the movie's own scene is not a read
/// of the clock: it sleeps, looped or held, and wakes only when it appears
/// or goes (its /At, its end).
#[test]
fn a_still_instance_sleeps_until_it_appears_or_goes() {
    let movie = |opts: &str| {
        load(&format!(
            "<< /Size [32 16] /Duration 8 /FPS 10 >> animation
             /dot << /Size [10 10] /Duration 2 {opts} /Scene {{ 0 0 10 10 rectfill }} >> component
             /scene {{ /dot << /Box [0 0 16 16] >> place }} def"
        ))
    };
    // Looped, or held past its end: still at any time.
    for opts in ["/Loop true", ""] {
        let mut m = movie(opts);
        if opts.is_empty() {
            m = load(
                "<< /Size [32 16] /Duration 8 /FPS 10 >> animation
                 /dot << /Size [10 10] /Duration 2 /Scene { 0 0 10 10 rectfill } >> component
                 /scene { /dot << /Box [0 0 16 16] /After /hold >> place } def",
            );
        }
        for (t0, t1) in [(0.5, 1.5), (1.5, 2.5), (0.5, 7.5), (7.5, 0.1)] {
            assert!(check(&mut m, t0, t1, |_| {}), "{opts}: {t0} to {t1}");
        }
        let r = reads(&m);
        assert!(!r.time && r.complete, "{opts}: {r:?}");
    }
    // Hidden after its end (the default): asleep within it and after it,
    // awake across it, either way.
    let mut m = movie("");
    assert!(check(&mut m, 0.5, 1.5, |_| {}));
    assert!(!check(&mut m, 1.5, 2.5, |_| {}), "it goes at its end");
    assert!(check(&mut m, 2.5, 7.0, |_| {}));
    assert!(!check(&mut m, 7.0, 0.5, |_| {}), "back at the start");
    // Starting later: hidden until /At, unless held at its first frame.
    let mut m = load(
        "<< /Size [32 16] /Duration 8 /FPS 10 >> animation
         /dot << /Size [10 10] /Duration 2 /Scene { 0 0 10 10 rectfill } >> component
         /scene { /dot << /Box [0 0 16 16] /At 3 >> place } def",
    );
    assert!(check(&mut m, 0.5, 2.5, |_| {}));
    assert!(!check(&mut m, 2.5, 3.5, |_| {}), "it appears at /At");
    assert!(!check(&mut m, 4.5, 5.5, |_| {}), "and goes at its end");
    let mut m = load(
        "<< /Size [32 16] /Duration 8 /FPS 10 >> animation
         /dot << /Size [10 10] /Duration 2 /Scene { 0 0 10 10 rectfill } >> component
         /scene { /dot << /Box [0 0 16 16] /At 3 /Before /hold /Speed 2 >> place } def",
    );
    assert!(check(&mut m, 0.5, 3.5, |_| {}));
    assert!(
        !check(&mut m, 3.5, 4.5, |_| {}),
        "it goes at its end, twice as fast"
    );
    // Options given as strings (from `param`) count as the names.
    let mut m = load(
        "<< /Size [32 16] /Duration 8 /FPS 10 >> animation
         /dot << /Size [10 10] /Duration 2 /Scene { 0 0 10 10 rectfill } >> component
         /scene { /dot << /Box [0 0 16 16] /At 3 /Before (hold) /After (hold) >> place } def",
    );
    assert!(check(&mut m, 0.5, 7.5, |_| {}), "held before and after");
    assert!(!reads(&m).time);
}

/// #319: an instance whose drawing depends on its own time never sleeps
/// wrongly, whichever clock word it reads, looped or not, with motion blur,
/// placed inside a time scope or inside another component.
#[test]
fn an_animated_instance_never_sleeps_wrongly() {
    for word in [
        "now",
        "progress",
        "globaltime",
        "frame",
        "stepnow",
        "0 0.5 1.5 { pop 5 } during",
    ] {
        for (decl, place) in [
            ("/FPS 10", "/a << /Box [0 0 16 16] >> place"),
            (
                "/FPS 10",
                "/a << /Box [0 0 16 16] /At 0.2 /Before /hold /After /hold >> place",
            ),
            (
                "/FPS 10 /MotionBlur 3 /Shutter 0.5",
                "/a << /Box [0 0 16 16] >> place",
            ),
            ("/FPS 10", "0 10 { /a << /Box [0 0 16 16] >> place } during"),
            ("/FPS 10", "/outer << /Box [0 0 16 16] >> place"),
        ] {
            let src = format!(
                "<< /Size [32 16] /Duration 8 {decl} >> animation
                 /a << /Size [10 10] /Duration 2 /Loop true
                       /Scene {{ {word} 7 mul 10 fmod 0 3 3 rectfill }} >> component
                 /outer << /Size [16 16] /Duration 8
                       /Setup {{ /a << /Size [10 10] /Duration 2 /Loop true
                         /Scene {{ {word} 7 mul 10 fmod 0 3 3 rectfill }} >> component }}
                       /Scene {{ /a << >> place }} >> component
                 /scene {{ {place} }} def"
            );
            let mut m = load(&src);
            for (t0, t1) in [(0.3, 0.7), (0.7, 1.1), (1.1, 2.9), (2.9, 0.3)] {
                assert!(
                    !check(&mut m, t0, t1, |_| {}),
                    "{word} / {decl} / {place}: slept from {t0} to {t1}"
                );
            }
            assert!(reads(&m).time, "{word} / {place}");
        }
    }
}

/// #319: a still instance placed inside another component, or inside a
/// time scope, is judged as reading the clock (only the movie's own scene
/// knows its clock), but never wrongly.
#[test]
fn a_nested_placement_reads_the_clock() {
    for scene in [
        "/outer << /Box [0 0 16 16] >> place",
        "0 10 { /dot << /Box [0 0 16 16] >> place } during",
    ] {
        let mut m = load(&format!(
            "<< /Size [32 16] /Duration 8 /FPS 10 >> animation
             /dot << /Size [10 10] /Duration 2 /Loop true /Scene {{ 0 0 10 10 rectfill }} >> component
             /outer << /Size [16 16] /Duration 8 /Loop true
                   /Setup {{ /dot << /Size [10 10] /Duration 2 /Loop true /Scene {{ 0 0 10 10 rectfill }} >> component }}
                   /Scene {{ /dot << >> place }} >> component
             /scene {{ {scene} }} def"
        ));
        assert!(!check(&mut m, 0.5, 1.5, |_| {}), "{scene}");
        assert!(reads(&m).time, "{scene}");
    }
}

/// #319: every catalog entry, placed in a movie (not loaded as one), its
/// times straddling its length and its /At: whenever the engine says a
/// frame is unchanged, it is.
#[test]
fn every_catalog_entry_placed_is_drawn_whenever_it_would_change() {
    for (name, _) in psanim::CATALOG {
        for opts in ["", "/At 1 /After /hold", "/Speed 3"] {
            let src = format!(
                "<< /Size [160 90] /Duration 40 /FPS 10 >> animation
                 /e /{name} component
                 /scene {{ /e << {opts} >> place }} def"
            );
            let mut m = Movie::load(
                &src,
                &Options {
                    scale: psanim::Scale::Factor(0.5),
                    ..Options::default()
                },
            )
            .unwrap_or_else(|e| panic!("{name}: {e}"));
            let mut t = 0.0;
            for k in 0..10 {
                let t1 = 0.4 + f64::from(k) * 3.7;
                check(&mut m, t, t1, |m| m.set_signal("clock", 3600.0 + t1));
                t = t1;
            }
        }
    }
}

/// #230: a held widget past its end is asked at its fps, at the same movie
/// time, with a new `clock` signal each time. One that does not read the
/// clock sleeps through it; a clock on the signal draws.
#[test]
fn a_held_frame_sleeps_through_the_clock_signal_unless_it_reads_it() {
    let held = 2.0 - 1e-6;
    let mut still = load(
        "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
         /scene { /level signal 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    still.set_signal("clock", 100.0);
    assert!(check(&mut still, held, held, |m| m.set_signal("clock", 100.5)));
    let mut clock = load(
        "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
         /scene { /clock signal 200 div 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    clock.set_signal("clock", 100.0);
    assert!(!check(&mut clock, held, held, |m| m.set_signal("clock", 130.0)));
}

#[test]
fn a_stateful_movie_sleeps_only_within_one_tick() {
    let mut m = load(
        "<< /Size [16 8] /Duration 4 /FPS 10 >> animation
         /n 0 def /step { /n n 1 add def } def
         /scene { n 40 div 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    assert!(check(&mut m, 1.0, 1.04, |_| {}), "the same tick");
    assert!(!check(&mut m, 1.04, 1.2, |_| {}), "a later tick");
}

/// #211: the ticks a frame seeks to run at their own times and their result
/// is kept, so what they read is not the frame's. Kept, a step's read hid
/// the scene's read of the same signal (and the host slept through a frame
/// whose pixels changed), and was asked again at the frame's time.
#[test]
fn a_step_read_does_not_hide_the_scene_read_of_the_same_signal() {
    let mut m = load(
        "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
         /step { /cpu signal pop } def
         /scene { /cpu signal 0 0 setrgbcolor 0 0 8 8 rectfill } def",
    );
    m.record_signal("cpu", 0.0, 0.0);
    m.record_signal("cpu", 0.1, 1.0);
    assert!(!check(&mut m, 0.1, 0.1, |m| m.set_signal("cpu", 0.0)));
    assert_eq!(reads(&m).signals, ["cpu"]);
}

#[test]
fn a_persistent_painting_read_does_not_hide_the_overlay_read() {
    let mut m = load(
        "<< /Size [16 8] /Duration 2 /FPS 20 /Persist true >> animation
         /scene { /cpu signal pop } def
         /overlay { /cpu signal 0 0 setrgbcolor 0 0 8 8 rectfill } def",
    );
    m.record_signal("cpu", 0.0, 0.0);
    m.record_signal("cpu", 0.05, 1.0);
    assert!(!check(&mut m, 0.05, 0.05, |m| m.set_signal("cpu", 0.0)));
}

#[test]
fn what_a_step_reads_does_not_wake_a_frame_at_the_same_tick() {
    // The step reads a moving track and the clock; the scene only draws
    // what the step left. Within one tick nothing is run again.
    for step in ["/x /cpu signal def", "/x now def", "/x stepnow pop 0.5 def"] {
        let mut m = load(&format!(
            "<< /Size [16 8] /Duration 4 /FPS 10 >> animation
             /x 0 def /step {{ {step} }} def
             /scene {{ x 0 0 setrgbcolor 0 0 16 8 rectfill }} def"
        ));
        m.record_signal("cpu", 0.0, 0.0);
        m.record_signal("cpu", 4.0, 1.0);
        assert!(check(&mut m, 1.0, 1.04, |_| {}), "{step}: the same tick");
        let r = reads(&m);
        assert!(!r.time && r.signals.is_empty(), "{step}: {r:?}");
        assert!(!check(&mut m, 1.04, 1.2, |_| {}), "{step}: a later tick");
    }
}

#[test]
fn motion_blur_reads_each_sample_on_its_own_clock() {
    let mut m = load(
        "<< /Size [16 8] /Duration 4 /FPS 10 /MotionBlur 4 /Shutter 0.5 >> animation
         /scene { /cpu signal 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    m.record_signal("cpu", 0.0, 0.0);
    m.record_signal("cpu", 2.0, 1.0);
    assert!(!check(&mut m, 0.5, 0.6, |_| {}));
    assert!(check(&mut m, 3.0, 3.5, |_| {}));
}

#[test]
fn a_failed_frame_is_never_unchanged() {
    let mut m = load(
        "<< /Size [16 8] /Duration 4 /FPS 10 >> animation
         /scene { /bad signal 0 gt { nosuchword } if 0 0 4 4 rectfill } def",
    );
    pixels(&mut m, 0.0);
    assert!(m.unchanged_at(1.0));
    m.set_signal("bad", 1.0);
    assert!(m.render_at(1.0).is_err());
    assert!(m.last_frame_reads().is_none());
    m.set_signal("bad", 0.0);
    assert!(
        !m.unchanged_at(1.0),
        "after a failure the next frame is drawn"
    );
}

/// #181: a read already kept is not kept again, wherever it came, so a
/// loop going round two signals sleeps instead of reaching the cap.
#[test]
fn a_loop_over_signals_keeps_each_read_once() {
    let mut m = load(
        "<< /Size [16 8] /Duration 4 /FPS 10 >> animation
         /scene { 0 1 5000 { pop /level signal pop /other signal pop } for
                  /level signal 0 0 setrgbcolor 0 0 4 4 rectfill } def",
    );
    m.set_signal("level", 0.5);
    assert!(check(&mut m, 0.0, 1.0, |_| {}));
    assert!(reads(&m).complete);
    assert!(!check(&mut m, 1.0, 1.0, |m| m.set_signal("other", 1.0)));
    assert!(!check(&mut m, 1.0, 1.0, |m| m.set_signal("level", 0.75)));
}

#[test]
fn a_frame_that_reads_too_much_is_always_drawn() {
    let mut m = load(
        "<< /Size [16 8] /Duration 4 /FPS 10 >> animation
         /scene { 0 1 5000 { /level exch 1000 div signalago pop } for 0 0 4 4 rectfill } def",
    );
    pixels(&mut m, 0.0);
    assert!(!reads(&m).complete);
    assert!(!m.unchanged_at(0.0));
}

/// The macOS host's build light, the case #78 was measured on: green and
/// amber hold still, red pulses.
#[test]
fn the_build_light_sleeps_unless_it_is_red() {
    let src = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../hosts/macos/widgets/build-light.ps"
    ))
    .unwrap();
    for compact in [1.0, 0.0] {
        let mut opts = Options::default();
        opts.params.insert("Compact".into(), Param::Number(compact));
        let mut m = Movie::load(&src, &opts).unwrap();
        for (build, sleeps) in [(0.0, true), (80.0, true), (100.0, false)] {
            m.set_signal("build", build);
            m.set_signal("clock", 100.0);
            let mut t = 0.0;
            pixels(&mut m, t);
            for _ in 0..5 {
                let next = t + 1.0 / 15.0;
                let same = check(&mut m, t, next, |m| m.set_signal("clock", 100.0 + next));
                assert_eq!(
                    same,
                    sleeps,
                    "Compact {compact}, build {build}: {:?}",
                    reads(&m)
                );
                t = next;
            }
        }
    }
}

/// Every catalog entry, as a host runs it: on its own clock, and driven by
/// a signal (`/Signal`, which the clocks, the pipeline and the gauges take)
/// held still on some steps and moved on others. Whenever the engine says a
/// frame is unchanged, it is; and the signal-driven entries do sleep.
#[test]
fn every_catalog_entry_is_drawn_whenever_it_would_change() {
    let mut slept = Vec::new();
    for (name, _) in psanim::CATALOG {
        for driven in [false, true] {
            let src = psanim::catalog::source(name).unwrap();
            let mut opts = Options {
                scale: psanim::Scale::Factor(0.25),
                ..Options::default()
            };
            if driven {
                opts.params
                    .insert("Signal".into(), Param::Text("sig".into()));
            }
            let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("{name}: {e}"));
            let d = m.meta().duration;
            let fps = m.meta().fps;
            let mut asleep = 0;
            let mut value = 1.0;
            for k in 0..8 {
                let t0 = d * f64::from(k) / 9.0;
                let t1 = t0 + 1.0 / fps;
                let same = check(&mut m, t0, t1, |m| {
                    // Moved on every third step, held on the others.
                    if k % 3 == 2 {
                        value += 1.0;
                    }
                    m.set_signal("sig", value);
                    m.set_signal("clock", 3600.0 + value);
                    m.set_signal("build", value);
                    if k == 4 {
                        m.push_event("click", t1);
                    }
                });
                asleep += usize::from(same);
            }
            if asleep > 0 {
                slept.push(format!(
                    "{name}{} {asleep}/8",
                    if driven { " (Signal)" } else { "" }
                ));
            }
        }
    }
    eprintln!("asleep: {}", slept.join(", "));
    for want in ["pipeline (Signal)", "clock-digital (Signal)"] {
        assert!(
            slept.iter().any(|s| s.starts_with(want)),
            "{want} should sleep on a held signal: {slept:?}"
        );
    }
}

/// #215: the catalog's eyes as a live host runs them, with the pointer
/// recorded as `pointerx` / `pointery` (the hosts record a reading only
/// when it moves, with the old value again just before). With the pointer
/// still, outside the widget or resting on it, they sleep between blinks; a
/// move wakes them, and so do a click, each blink and each glance. Whenever the engine says a frame is unchanged, it is.
#[test]
fn the_eyes_sleep_between_blinks_while_the_pointer_rests() {
    for style in [
        "normal", "sexy", "creepy", "scary", "cartoon", "robot", "sleepy", "googly",
    ] {
        let mut opts = Options {
            scale: psanim::Scale::Factor(0.25),
            ..Options::default()
        };
        opts.params
            .insert("Style".into(), Param::Text(style.into()));
        let src = psanim::catalog::source("eyes").unwrap();
        let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("{style}: {e}"));
        m.set_signal("mousex", 0.0);
        m.record_signal("pointerx", 0.0, 400.0);
        m.record_signal("pointery", 0.0, -50.0);
        let (mut asleep, mut total) = (0, 0);
        let dt = 1.0 / 15.0;
        // The pointer moves twice (out to the left and up, then onto the
        // widget, where it rests: the hover), and a click lands.
        let moves = [(100, -300.0, 200.0), (180, 120.0, 60.0)];
        let mut at = (400.0, -50.0);
        for k in 0..400 {
            let t0 = f64::from(k) * dt;
            let t1 = t0 + dt;
            let step = moves.iter().find(|m| m.0 == k).copied();
            let same = check(&mut m, t0, t1, |m| {
                if let Some((_, x, y)) = step {
                    m.record_signal("pointerx", t0, at.0);
                    m.record_signal("pointery", t0, at.1);
                    m.record_signal("pointerx", t1, x);
                    m.record_signal("pointery", t1, y);
                    at = (x, y);
                }
                if k == 300 {
                    m.push_event("click", t1);
                }
            });
            if step.is_some() || k == 300 {
                assert!(
                    !same,
                    "{style}: the pointer moved or a click landed at frame {k}"
                );
            }
            asleep += usize::from(same);
            total += 1;
        }
        eprintln!("eyes {style}: asleep {asleep} of {total}");
        // Measured 0.43 to 0.70 of the frames (the sleepy eyes blink slowly and nod off).
        assert!(
            asleep * 5 > total * 2,
            "{style} should sleep much of the time: {asleep} of {total}"
        );
    }
}

/// An audio visualizer: 64 bars from one `signalbank` (#190). A frame
/// sleeps when no band changed, set or recorded, and draws when one did.
#[test]
fn a_frame_reading_64_bands_sleeps_when_none_changed() {
    let src = "<< /Size [64 16] /Duration 4 /FPS 10 >> animation
               /scene { /audio.band 64 signalbank { 16 mul 0 0 1 4 -1 roll rectfill 1 0 translate } forall } def";
    let bands = |v: f64| -> Vec<f64> { (0..64).map(|k| v * k as f64 / 63.0).collect() };

    // Set: held values answer the same at any time.
    let mut m = load(src);
    m.set_signal_bank("audio.band", &bands(0.5));
    assert!(check(&mut m, 0.5, 1.5, |m| m
        .set_signal_bank("audio.band", &bands(0.5))));
    let r = reads(&m);
    assert!(!r.time, "the bars read no clock");
    assert_eq!(
        r.signals,
        vec!["audio.band".to_string()],
        "listed by prefix"
    );
    let mut changed = bands(0.5);
    changed[40] += 0.25;
    assert!(!check(&mut m, 1.5, 1.5, |m| m
        .set_signal_bank("audio.band", &changed)));

    // Record: a new reading equal to the last, read at its own time, is no
    // change; one band moving is.
    let mut m = load(src);
    m.record_signal_bank("audio.band", 1.0, &bands(0.5));
    assert!(check(&mut m, 1.0, 1.1, |m| m.record_signal_bank(
        "audio.band",
        1.1,
        &bands(0.5)
    )));
    assert!(!check(&mut m, 1.1, 1.2, |m| m.record_signal_bank(
        "audio.band",
        1.2,
        &changed
    )));
    assert!(check(&mut m, 1.2, 1.2, |_| {}));
}

/// #181: the catalog's still clocks read the `clock` signal only as finely
/// as they show it (`signalfloor`), so a host that sets it every frame
/// gets one drawn frame per visible change. #420: the analog clock's tick
/// and the morphing clock's melt read it exactly only while they move
/// (`signalclamp`) and sleep for the rest of the second.
#[test]
fn a_clock_on_the_signal_sleeps_until_its_picture_changes() {
    // (entry, params, clock values each frame, whether each is unchanged
    // from the one before)
    type Case = (
        &'static str,
        &'static [(&'static str, &'static str)],
        &'static [(f64, bool)],
    );
    let cases: &[Case] = &[
        (
            "clock-digital",
            &[],
            &[
                (3600.1, false),
                (3600.3, true),
                (3600.49, true),
                (3600.5, false),
                (3600.9, true),
                (3601.0, false),
            ],
        ),
        (
            "clock-digital",
            &[("Blink", "0")],
            &[
                (3600.1, false),
                (3600.6, true),
                (3600.99, true),
                (3601.0, false),
            ],
        ),
        (
            "clock-digital",
            &[("Blink", "0"), ("Seconds", "0")],
            &[
                (3600.0, false),
                (3601.0, true),
                (3659.9, true),
                (3660.0, false),
            ],
        ),
        (
            "clock-ledsign",
            &[("Scroll", "0")],
            &[(3600.1, false), (3600.8, true), (3601.0, false)],
        ),
        // Scrolling moves on the movie's clock: never asleep.
        ("clock-ledsign", &[], &[(3600.1, false), (3600.2, false)]),
        // The tick: exact for its first 0.12 s, then held to the next second.
        (
            "clock-analog",
            &[],
            &[
                (3600.05, false),
                (3600.1, false),
                (3600.2, false),
                (3600.5, true),
                (3600.99, true),
                (3601.03, false),
                (3601.5, false),
                (3601.9, true),
            ],
        ),
        // No second hand: the hands step once a second.
        (
            "clock-analog",
            &[("Second", "none")],
            &[(3600.1, false), (3600.9, true), (3601.0, false)],
        ),
        // A sweep moves all the time: never asleep.
        (
            "clock-analog",
            &[("Second", "sweep")],
            &[(3600.1, false), (3600.2, false)],
        ),
        // The melt: the last 0.6 s of each second.
        (
            "clock-morph",
            &[],
            &[
                (3600.1, false),
                (3600.3, true),
                (3600.39, true),
                (3600.5, false),
                (3600.6, false),
                (3601.0, false),
                (3601.2, true),
            ],
        ),
        // Without the seconds, the last 0.6 s of each minute.
        (
            "clock-morph",
            &[("Seconds", "0")],
            &[
                (3600.5, false),
                (3601.5, true),
                (3659.3, true),
                (3659.5, false),
                (3659.7, false),
                (3660.1, false),
                (3661.0, true),
            ],
        ),
        // Blinking colons dim at the half second, before a short melt.
        (
            "clock-morph",
            &[("Blink", "1"), ("Melt", "0.3")],
            &[
                (3600.1, false),
                (3600.4, true),
                (3600.5, false),
                (3600.6, true),
                (3600.75, false),
                (3601.1, false),
                (3601.3, true),
            ],
        ),
    ];
    for (name, params, steps) in cases {
        let mut opts = Options {
            scale: psanim::Scale::Factor(0.25),
            ..Options::default()
        };
        opts.params
            .insert("Signal".into(), Param::Text("clock".into()));
        for (k, v) in *params {
            opts.params.insert((*k).into(), Param::parse(v));
        }
        let mut m = Movie::load(psanim::catalog::source(name).unwrap(), &opts).unwrap();
        let mut t = 1.0;
        for (i, &(clock, want)) in steps.iter().enumerate() {
            let t0 = t;
            t += 0.1;
            let same = if i == 0 {
                m.set_signal("clock", clock);
                pixels(&mut m, t);
                false
            } else {
                check(&mut m, t0, t, |m| m.set_signal("clock", clock))
            };
            assert_eq!(same, want, "{name} {params:?} at clock {clock}");
        }
    }
}

/// #427: a text signal is read with its default, given to the program as
/// a new string of data, and a frame that read it sleeps until it changes.
#[test]
fn a_text_signal_is_data_with_a_default_and_wakes_its_frame() {
    let mut m = load(
        "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
         /scene { % the string is the program's own: changing it changes no signal
                  /title (none) textsignal dup 0 65 put print
                  /title (none) textsignal print
                  /title (none) textsignal length 16 div 0 0 setrgbcolor 0 0 16 8 rectfill } def",
    );
    pixels(&mut m, 0.0);
    assert_eq!(
        m.take_output(),
        "Aonenone",
        "the default, a fresh copy each read"
    );
    let r = reads(&m);
    assert_eq!(r.texts, vec!["title".to_string()], "{r:?}");
    assert!(r.signals.is_empty() && !r.time, "{r:?}");
    // Offline nothing changes it: the frame sleeps at any time.
    assert!(check(&mut m, 0.0, 1.5, |_| {}));
    // A text is shown as it is, never run.
    assert!(!check(&mut m, 1.5, 1.5, |m| m.set_text("title", Some("} quit ("))));
    m.take_output();
    pixels(&mut m, 1.5);
    assert_eq!(m.take_output(), "A quit (} quit (");
    assert!(check(&mut m, 1.5, 0.5, |m| m.set_text("title", Some("} quit ("))));
    // A number of the same name is another signal.
    assert!(check(&mut m, 0.5, 0.5, |m| m.set_signal("title", 3.0)));
    // Forgotten: the default again.
    assert!(!check(&mut m, 0.5, 0.5, |m| m.set_text("title", None)));
    m.take_output();
    pixels(&mut m, 0.5);
    assert_eq!(m.take_output(), "Aonenone");
}

/// #564: a text column of a signal file holds each text until the next;
/// a frame that read it sleeps while it holds and wakes when it changes.
#[test]
fn a_text_track_from_a_file_sleeps_while_it_holds() {
    let opts = Options {
        signals: psanim::Signals::from_csv("t,title$\n0.5,Intro\n1.5,\"Act one, scene two\"\n")
            .unwrap(),
        ..Options::default()
    };
    let mut m = Movie::load(
        "<< /Size [16 8] /Duration 2 /FPS 10 >> animation
         /scene { /title (none) textsignal dup print
                  length 32 div 0 0 setrgbcolor 0 0 16 8 rectfill } def",
        &opts,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    pixels(&mut m, 0.0);
    assert_eq!(
        m.take_output(),
        "none",
        "before the first text, the default"
    );
    assert!(!reads(&m).time);
    assert!(check(&mut m, 0.0, 0.4, |_| {}));
    assert!(!check(&mut m, 0.4, 0.5, |_| {}), "the first text wakes it");
    assert!(check(&mut m, 0.5, 1.4, |_| {}), "held");
    assert!(!check(&mut m, 1.4, 1.6, |_| {}));
    m.take_output();
    pixels(&mut m, 1.9);
    assert_eq!(m.take_output(), "Act one, scene two");
    // A host's text replaces the track: it holds at every time.
    m.set_text("title", Some("Live"));
    assert!(check(&mut m, 0.0, 1.9, |_| {}));
}

#[test]
fn textsignal_wants_a_name_and_a_default_string() {
    for scene in [
        "(title) () textsignal pop",
        "/title 0 textsignal pop",
        "/title /none textsignal pop",
    ] {
        let mut m = load(&format!(
            "<< /Size [8 8] >> animation /scene {{ {scene} }} def"
        ));
        let Err(e) = m.render_at(0.0) else {
            panic!("{scene} drew")
        };
        assert_eq!(e.kind, "typecheck", "{scene}: {e}");
        assert!(e.to_string().contains("textsignal wants"), "{scene}: {e}");
    }
}
