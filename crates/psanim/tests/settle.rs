//! A settled simulation sleeps, and run mode's checkpoints are bounded
//! (#358).
//!
//! A stateful movie's step can promise with `stepsettled` that the ticks
//! after it change nothing shown while what it read answers the same.
//! These check it on a pkphysics world: a live host that skips every frame
//! the engine calls unchanged shows, at every moment, exactly the pixels
//! a movie rendering every frame shows; it sleeps once every ball rests,
//! wakes on a click the step reads, and sleeps again. A step that changes
//! every tick never sleeps, whether it promises or not. And a long `run`
//! session keeps a bounded number of checkpoints, with seeks back past the
//! duration still drawing the same frame.

use psanim::{Movie, Options};

fn load(src: &str) -> Movie {
    Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn pixels(m: &mut Movie, t: f64) -> Vec<u8> {
    m.render_at(t)
        .unwrap_or_else(|e| panic!("{e}"))
        .premultiplied
        .to_vec()
}

/// Three balls dropped into a box with a pin, one more for each click (the
/// step reads `/click eventcount` every tick, so a click wakes it). The
/// step promises once every ball has been added and rests.
const BOX: &str = "%!PS
<< /Size [120 160] /Duration 4 /FPS 30 /StepRate 60 /Background [0.1 0.1 0.12] >> animation
/pkphysics use
/board << /Pins [ [60 90 6] ] /Walls [ [5 155 5 5 115 5 115 155] ] /Radius 5 >> worldnew def
/added 0 def
/step {
  /wanted /click eventcount 3 add def
  added wanted lt frame 20 mod 0 eq and {
    board 35 added 7 mul 40 mod add 140 0 0 worldadd pop
    /added added 1 add def
  } if
  board dt worldstep
  added wanted ge board worldmoving 0 eq and { stepsettled } if
} def
/scene { 1 0.8 0.3 setrgbcolor board { pop 5 0 360 arc fill } worldballs } def
";

/// Drive `host` like a live host (render only when the engine says the
/// frame would change) and `every` rendering every frame, from `from` to
/// `to` seconds at 30 fps. Each skipped frame must show what `every`
/// draws then. Returns how many frames were skipped.
fn drive(host: &mut Movie, every: &mut Movie, shown: &mut Vec<u8>, from: f64, to: f64) -> usize {
    let mut slept = 0;
    let mut f = (from * 30.0).round() as u64;
    loop {
        let t = f as f64 / 30.0;
        if t > to {
            return slept;
        }
        let truth = pixels(every, t);
        if host.unchanged_at(t) {
            slept += 1;
            assert!(*shown == truth, "slept at {t:.3}s, but the picture moved");
        } else {
            *shown = pixels(host, t);
            assert!(*shown == truth, "the host drew another picture at {t:.3}s");
        }
        f += 1;
    }
}

#[test]
fn a_physics_world_sleeps_once_every_ball_rests_and_wakes_on_a_click() {
    let mut host = load(BOX);
    let mut every = load(BOX);
    let mut shown = Vec::new();

    // Falling: the first second is all motion.
    assert_eq!(drive(&mut host, &mut every, &mut shown, 0.0, 1.0), 0);
    // Settling, then at rest, well past the declared duration (`run`).
    drive(&mut host, &mut every, &mut shown, 1.0 / 30.0 + 1.0, 8.0);
    let rest = drive(&mut host, &mut every, &mut shown, 8.0 + 1.0 / 30.0, 12.0);
    assert_eq!(
        rest, 120,
        "every frame of 8-12 s sleeps once the balls rest"
    );

    // A click adds a ball: the frame after it draws, and the ball falls.
    host.push_event("click", 12.05);
    every.push_event("click", 12.05);
    assert!(!host.unchanged_at(12.1), "a click the step reads wakes it");
    let falling = drive(&mut host, &mut every, &mut shown, 12.1, 13.0);
    assert!(falling < 10, "the new ball falls: {falling} frames slept");
    drive(&mut host, &mut every, &mut shown, 13.0 + 1.0 / 30.0, 20.0);
    let again = drive(&mut host, &mut every, &mut shown, 20.0 + 1.0 / 30.0, 22.0);
    assert_eq!(again, 60, "it sleeps again once the new ball rests");
}

#[test]
fn a_step_that_changes_every_tick_never_sleeps() {
    // Without a promise, and with one it does not keep: the engine sees
    // the picture move and does not believe it.
    for promise in ["", "stepsettled"] {
        let src = format!(
            "<< /Size [64 16] /Duration 2 /FPS 30 /StepRate 30 >> animation
             /x 0 def
             /step {{ /x x 1 add 64 mod def {promise} }} def
             /scene {{ 1 setgray x 0 4 16 rectfill }} def"
        );
        let mut host = load(&src);
        let mut every = load(&src);
        let mut shown = Vec::new();
        let slept = drive(&mut host, &mut every, &mut shown, 0.0, 6.0);
        assert_eq!(slept, 0, "{promise:?}: slept {slept} frames");
    }
}

#[test]
fn a_settled_step_that_reads_a_signal_wakes_when_it_changes() {
    let src = "<< /Size [32 16] /Duration 2 /FPS 30 /StepRate 30 >> animation
               /x 0 def
               /step { /target /goal signal def
                       x target lt { /x x 1 add def } if
                       x target ge { stepsettled } if } def
               /scene { 1 setgray 0 0 x 16 rectfill } def";
    let mut host = load(src);
    let mut every = load(src);
    host.set_signal("goal", 10.0);
    every.set_signal("goal", 10.0);
    let mut shown = Vec::new();
    assert!(drive(&mut host, &mut every, &mut shown, 0.0, 0.3) == 0);
    let rest = drive(&mut host, &mut every, &mut shown, 1.0, 3.0);
    assert!(rest >= 58, "at rest it sleeps: {rest} of 61");
    host.set_signal("goal", 20.0);
    every.set_signal("goal", 20.0);
    assert!(!host.unchanged_at(3.0 + 1.0 / 30.0), "a new goal wakes it");
    drive(&mut host, &mut every, &mut shown, 3.0 + 1.0 / 30.0, 6.0);
}

#[test]
fn a_long_run_keeps_its_checkpoints_bounded_and_seeks_back_the_same() {
    let persistent = "<< /Size [240 240] /Duration 6 /FPS 30 /Persist true >> animation
                      /scene { rand 240 mod rand 240 mod 3 0 360 arc fill } def";
    let stateful = "<< /Size [64 64] /Duration 6 /FPS 30 /StepRate 60 >> animation
                    /x 0 def
                    /step { /x x 7 add 6400 mod def } def
                    /scene { 1 setgray x 100 idiv 0 4 64 rectfill } def";
    for src in [persistent, stateful] {
        let mut m = load(src);
        m.render_at(6.0).unwrap_or_else(|e| panic!("{e}"));
        let (in_duration, _) = m.checkpoint_memory();
        let mut most = 0;
        // An hour of a live clock, a frame a second.
        for s in 6..=3600 {
            m.render_at(f64::from(s)).unwrap_or_else(|e| panic!("{e}"));
            most = most.max(m.checkpoint_memory().0);
        }
        assert!(
            most <= in_duration + 5,
            "{most} checkpoints after an hour ({in_duration} in the duration)"
        );
        let (count, canvas) = m.checkpoint_memory();
        if src == persistent {
            assert!(canvas <= count * 240 * 240 * 4, "{canvas} canvas bytes");
        }
        // Back to a moment whose checkpoint is gone: the same frame as a
        // movie that played straight to it.
        for t in [1200.5, 3599.0, 10.0] {
            let back = pixels(&mut m, t);
            let straight = pixels(&mut load(src), t);
            assert!(back == straight, "seeking back to {t}s drew another frame");
        }
    }
}

#[test]
fn a_wake_cut_short_runs_the_slept_ticks_on_the_slept_inputs_when_tried_again() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let src = "<< /Size [64 16] /Duration 2 /FPS 30 /StepRate 30 >> animation
               /x 0 def
               /step { /target /goal signal def
                       x target lt { /x x 1 add def } if
                       x target ge { stepsettled } if } def
               /scene { 1 setgray 0 0 x 16 rectfill } def";
    let stop = Arc::new(AtomicBool::new(false));
    let options = Options {
        interrupt: Some(stop.clone()),
        ..Options::default()
    };
    let mut host = Movie::load(src, &options).unwrap_or_else(|e| panic!("{e}"));
    let mut every = load(src);
    host.set_signal("goal", 10.0);
    every.set_signal("goal", 10.0);
    let mut shown = Vec::new();
    let rest = drive(&mut host, &mut every, &mut shown, 0.0, 60.0);
    assert!(rest > 1700, "a minute mostly asleep: {rest}");
    host.set_signal("goal", 40.0);
    every.set_signal("goal", 40.0);
    let t = 60.0 + 1.0 / 30.0;
    assert!(!host.unchanged_at(t));
    stop.store(true, Ordering::Relaxed);
    assert!(
        host.render_at(t).is_err(),
        "the stop flag cuts the wake short"
    );
    stop.store(false, Ordering::Relaxed);
    shown = pixels(&mut host, t);
    assert!(shown == pixels(&mut every, t), "the retried wake");
    drive(&mut host, &mut every, &mut shown, t + 1.0 / 30.0, 63.0);
}

#[test]
fn an_input_that_moves_and_comes_back_between_two_frames_is_seen() {
    // 60 ticks a second, 30 frames: a recorded pulse at one tick between
    // two frames latches the light. Asking only the last tick before a
    // frame would miss it.
    let src = "<< /Size [16 16] /Duration 2 /FPS 30 /StepRate 60 >> animation
               /lit 0 def
               /step { /trigger signal 0 gt { /lit 1 def } if stepsettled } def
               /scene { lit setgray 0 0 16 16 rectfill } def";
    let mut host = load(src);
    let mut every = load(src);
    let tick = 200.0 * (1.0 / 60.0);
    for m in [&mut host, &mut every] {
        m.record_signal("trigger", 0.0, 0.0);
        m.record_signal("trigger", tick - 0.005, 0.0);
        m.record_signal("trigger", tick, 1.0);
        m.record_signal("trigger", tick + 0.005, 0.0);
    }
    let mut shown = Vec::new();
    let slept = drive(&mut host, &mut every, &mut shown, 0.0, 6.0);
    assert!(slept > 150, "it sleeps before and after the pulse: {slept}");
}
