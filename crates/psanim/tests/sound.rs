//! Sound out (#473): `sound` in a simulation's `step` and a persistent
//! movie's scene, stamped with the tick's time and drained by the host;
//! an error anywhere else; catch-up ticks marked.

use psanim::{Movie, Options, Sound};

fn load(src: &str) -> Movie {
    Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

/// A simulation at 10 ticks a second that sounds every fifth tick.
const EVERY_HALF_SECOND: &str = "<< /Size [8 8] /Duration 2 /FPS 10 /Loop true >> animation
    /n 0 def
    /step { /n n 1 add def n 5 mod 1 eq { /tick sound } if } def
    /scene { } def";

/// Render frames `from..=to` (at 10 fps), taking the sounds after each.
fn play(m: &mut Movie, from: u64, to: u64) -> Vec<Sound> {
    let mut out = Vec::new();
    for f in from..=to {
        m.render_frame(f).unwrap_or_else(|e| panic!("{e}"));
        out.extend(m.take_sounds().list);
    }
    out
}

fn fresh(list: &[Sound]) -> Vec<f64> {
    list.iter().filter(|s| !s.catchup).map(|s| s.t).collect()
}

fn catchup(list: &[Sound]) -> Vec<f64> {
    list.iter().filter(|s| s.catchup).map(|s| s.t).collect()
}

fn close(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9)
}

#[test]
fn a_step_sounds_at_its_ticks_time() {
    let mut m = load(EVERY_HALF_SECOND);
    let got = play(&mut m, 0, 20);
    assert!(close(&fresh(&got), &[0.0, 0.5, 1.0, 1.5]), "{got:?}");
    assert!(catchup(&got).is_empty(), "{got:?}");
    assert!(
        got.iter()
            .all(|s| s.name == "tick" && s.opts == Default::default())
    );
    assert!(m.take_sounds().list.is_empty(), "taken once");
}

#[test]
fn a_loop_sounds_again_and_a_seek_back_replays_as_catchup() {
    let mut m = load(EVERY_HALF_SECOND);
    let first = play(&mut m, 0, 20);
    // The loop wraps to 0: the same sounds again, none of them catch-up.
    let again = play(&mut m, 0, 20);
    assert_eq!(fresh(&first), fresh(&again), "{again:?}");
    assert!(catchup(&again).is_empty(), "{again:?}");

    // Back to t = 1: the ticks before it run again to reach it, as
    // catch-up; from there on they are fresh.
    let back = play(&mut m, 10, 20);
    assert!(close(&catchup(&back), &[0.0, 0.5]), "{back:?}");
    assert!(close(&fresh(&back), &[1.0, 1.5]), "{back:?}");
}

#[test]
fn the_ticks_before_the_first_frame_are_catchup() {
    // As `render --from 1`, or a host that starts late.
    let mut m = load(EVERY_HALF_SECOND);
    let got = play(&mut m, 10, 20);
    assert!(close(&catchup(&got), &[0.0, 0.5]), "{got:?}");
    assert!(close(&fresh(&got), &[1.0, 1.5]), "{got:?}");
}

#[test]
fn a_frame_between_ticks_keeps_the_next_tick_fresh() {
    // Sounds on tick 0 only.
    let sim = "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
        /step { stepnow 0 eq { /tick sound } if } def /scene { } def";
    let mut m = load(sim);
    m.render_at(0.05).unwrap();
    m.render_at(0.15).unwrap();
    let got = m.take_sounds().list;
    assert!(close(&fresh(&got), &[0.0]), "{got:?}");
    // A persistent movie paints tick 0 on the frame at 0.05 itself.
    let mut m = load(
        "<< /Size [8 8] /Duration 2 /FPS 10 /Persist true >> animation
         /scene { stepnow 0 eq { /tick sound } if } def",
    );
    m.render_at(0.05).unwrap();
    assert!(close(&fresh(&m.take_sounds().list), &[0.0]));
    // 100 ticks a second shown at 30 fps, from frame 2 (t = 2/30): ticks
    // 0 to 2 reach frame 1 and catch up; frame 2's own (3 to 5) are fresh,
    // as they would be in play.
    let mut m = load(
        "<< /Size [8 8] /Duration 1 /FPS 30 /StepRate 100 >> animation
         /step { stepnow 5 lt { /tick sound } if } def /scene { } def",
    );
    m.render_frame(2).unwrap();
    m.render_frame(3).unwrap();
    let got = m.take_sounds().list;
    assert!(close(&catchup(&got), &[0.0, 0.01, 0.02]), "{got:?}");
    assert!(close(&fresh(&got), &[0.03, 0.04]), "{got:?}");
    // A loop that wraps to a time past its first tick (t = 0.015 at 100
    // ticks a second): the wrap's own ticks sound again.
    let mut m = load(
        "<< /Size [8 8] /Duration 1 /FPS 30 /StepRate 100 /Loop true >> animation
         /step { stepnow 0 eq { /tick sound } if } def /scene { } def",
    );
    let mut got = Vec::new();
    for t in [0.0, 0.015, 0.5, 0.98, 0.015] {
        m.render_at(t).unwrap();
        got.extend(m.take_sounds().list);
    }
    assert!(close(&fresh(&got), &[0.0, 0.0]), "{got:?}");
    // Back to a frame before tick 1 (a loop, a seek): tick 0 runs after
    // it, in play, so it sounds again.
    let mut m = load(sim);
    play(&mut m, 0, 5);
    m.render_at(0.05).unwrap();
    m.render_at(0.15).unwrap();
    let got = m.take_sounds().list;
    assert!(close(&fresh(&got), &[0.0]), "{got:?}");
}

#[test]
fn a_persistent_scene_sounds_once_a_step_with_its_options() {
    let mut m = load(
        "<< /Size [8 8] /Duration 1 /FPS 10 /Persist true >> animation
         /scene { stepnow 3 mod 0 eq { /thud << /Gain 0.5 /Pitch 90 /Length 0.2 /Pan -0.5 >> sound } if } def",
    );
    let got = play(&mut m, 0, 9);
    assert!(close(&fresh(&got), &[0.0, 0.3, 0.6, 0.9]), "{got:?}");
    let o = got[0].opts;
    assert_eq!(
        (o.gain, o.pitch, o.length, o.pan),
        (Some(0.5), Some(90.0), Some(0.2), Some(-0.5))
    );
    assert_eq!(
        got[0].to_json().to_string(),
        r#"{"catchup":false,"name":"thud","opts":{"Gain":0.5,"Length":0.2,"Pan":-0.5,"Pitch":90.0},"t":0.0}"#
    );
}

#[test]
fn a_step_inside_a_time_scope_is_stamped_with_the_movies_tick() {
    let mut m = load(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation
         /step { stepnow 4 eq { 0.5 { (hit) sound } delayed } if } def /scene { } def",
    );
    let got = play(&mut m, 0, 9);
    assert!(close(&fresh(&got), &[0.4]), "{got:?}");
    assert_eq!(got[0].name, "hit");
}

fn render_error(src: &str, t: f64) -> psanim::Error {
    let mut m = load(src);
    match m.render_at(t) {
        Ok(_) => panic!("rendered: {src}"),
        Err(e) => e,
    }
}

#[test]
fn sound_anywhere_else_is_an_error_that_names_cues() {
    let pure = render_error(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation /scene { /thud sound } def",
        0.5,
    );
    let simulation_scene = render_error(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation /step { } def /scene { /thud sound } def",
        0.5,
    );
    let overlay = render_error(
        "<< /Size [8 8] /Duration 1 /FPS 10 /Persist true >> animation /scene { } def /overlay { /thud sound } def",
        0.5,
    );
    for e in [&pure, &simulation_scene, &overlay] {
        assert_eq!(e.kind, "soundplace", "{e}");
        let hint = e.hint.as_deref().unwrap_or_default();
        assert!(hint.contains("/Cues"), "{hint}");
    }
    let setup = Movie::load(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation /step { } def /thud sound /scene { } def",
        &Options::default(),
    )
    .err()
    .expect("setup cannot sound");
    assert_eq!(setup.kind, "soundplace", "{setup}");
}

#[test]
fn bad_names_options_and_too_many_sounds_are_errors() {
    let step = |body: &str| {
        render_error(
            &format!(
                "<< /Size [8 8] /Duration 1 /FPS 10 >> animation /step {{ {body} }} def /scene {{ }} def"
            ),
            0.5,
        )
    };
    let e = step("/thud << /Volume 1 >> sound");
    assert!(
        e.hint
            .as_deref()
            .unwrap_or_default()
            .contains("/Gain /Pitch /Length /Pan /From /Hold"),
        "{e}"
    );
    let e = step("/thud << /Gain 2 >> sound");
    assert!(
        e.hint.as_deref().unwrap_or_default().contains("0 to 1"),
        "{e}"
    );
    let e = step("42 sound");
    assert_eq!(e.kind, "typecheck", "{e}");
    let e = step("() sound");
    assert_eq!(e.kind, "typecheck", "{e}");
    let e = step("65 { /tick sound } repeat");
    assert_eq!(e.kind, "limitcheck", "{e}");
    // 64 is allowed.
    let mut m = load(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation /step { stepnow 0 eq { 64 { /tick sound } repeat } if } def /scene { } def",
    );
    assert_eq!(play(&mut m, 0, 3).len(), 64);
}

#[test]
fn a_failed_tick_keeps_no_sound_and_sounds_once_when_it_runs_again() {
    let mut m = load(
        "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
         /step { /tick sound stepnow 7 eq /boom signal 0 gt and { nosuchword } if } def
         /scene { } def",
    );
    m.render_frame(0).unwrap();
    m.set_signal("boom", 1.0);
    assert!(m.render_frame(10).is_err());
    let before = m.take_sounds().list;
    // Ticks 0 to 6 sounded; tick 7 failed after its `sound`.
    assert!(
        close(&fresh(&before), &[0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6]),
        "{before:?}"
    );
    m.set_signal("boom", 0.0);
    let after = play(&mut m, 10, 10);
    // Ticks 0 to 6 ran again from the checkpoint: catch-up. 7 to 9 are new.
    assert!(close(&fresh(&after), &[0.7, 0.8, 0.9]), "{after:?}");
    assert_eq!(catchup(&after).len(), 7, "{after:?}");
}

#[test]
fn a_failed_frame_then_an_earlier_one_says_nothing_twice_or_stale() {
    let src = "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
         /step { /tick sound stepnow 7 eq /boom signal 0 gt and { nosuchword } if } def
         /scene { } def";
    // The first frame fails at tick 7; the host never took ticks 0 to 6's
    // sounds. Back to 0 and play: each tick sounds once, fresh.
    let mut m = load(src);
    m.set_signal("boom", 1.0);
    assert!(m.render_at(1.0).is_err());
    m.set_signal("boom", 0.0);
    let got = play(&mut m, 0, 10);
    let want: Vec<f64> = (0..10).map(|k| k as f64 / 10.0).collect();
    assert!(close(&fresh(&got), &want), "{got:?}");
    assert!(catchup(&got).is_empty(), "{got:?}");
    // The same failure retried at the same time: ticks 0 to 6 run again on
    // the inputs as they are now, and their sounds are said once, fresh.
    let mut m = load(src);
    m.render_at(0.0).unwrap();
    m.set_signal("boom", 1.0);
    assert!(m.render_at(1.0).is_err());
    m.set_signal("boom", 0.0);
    m.render_at(1.0).unwrap();
    let got = m.take_sounds().list;
    assert!(close(&fresh(&got), &want), "{got:?}");
    assert!(catchup(&got).is_empty(), "{got:?}");
}

#[test]
fn a_failure_retried_twice_does_not_sound_what_was_taken_again() {
    // Codex round 2: sounds 0 to 4 taken; then the frame at 1.0 fails at
    // tick 7 twice (each try runs 0 to 6 again) and the third try draws.
    let mut m = load(
        "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
         /step { /tick sound stepnow 7 eq /boom signal 0 gt and { nosuchword } if } def
         /scene { } def",
    );
    let mut got = play(&mut m, 0, 5);
    m.set_signal("boom", 1.0);
    assert!(m.render_at(1.0).is_err());
    assert!(m.render_at(1.0).is_err());
    m.set_signal("boom", 0.0);
    m.render_at(1.0).unwrap();
    got.extend(m.take_sounds().list);
    let want: Vec<f64> = (0..10).map(|k| k as f64 / 10.0).collect();
    assert!(close(&fresh(&got), &want), "{got:?}");
}

#[test]
fn a_step_can_seed_a_noise_voice() {
    // /Seed (#569) reaches the sound, its JSON and the voice: two thuds a
    // tick apart with other seeds are two noises.
    let mut m = load(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation
         /step { stepnow 1 ge stepnow 2 le and { /thud << /Seed stepnow >> sound } if } def
         /scene { } def",
    );
    let got = play(&mut m, 0, 5);
    assert_eq!(got.len(), 2, "{got:?}");
    assert_eq!((got[0].opts.seed, got[1].opts.seed), (Some(1.0), Some(2.0)));
    let made = |o: &psanim::SoundOpts| {
        let v = psanim::voice::VoiceOptions::from_json(&o.to_json().to_string()).unwrap();
        psanim::voice::render("thud", &v, 48_000).unwrap()
    };
    assert_ne!(made(&got[0].opts), made(&got[1].opts));
}

#[test]
fn a_step_can_say_a_whole_glide() {
    // /From and /Hold, as the glide voice takes them (#474).
    let mut m = load(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation
         /step { stepnow 2 eq { /glide << /From 220 /Pitch 440 /Length 0.5 /Hold 0.25 >> sound } if } def
         /scene { } def",
    );
    let got = play(&mut m, 0, 5);
    assert_eq!(got.len(), 1, "{got:?}");
    let o = got[0].opts;
    assert_eq!(
        (o.from, o.pitch, o.length, o.hold),
        (Some(220.0), Some(440.0), Some(0.5), Some(0.25))
    );
    // And the voice makes it from those options as they are.
    let v = psanim::voice::VoiceOptions::from_json(&o.to_json().to_string()).unwrap();
    assert!(
        !psanim::voice::render("glide", &v, 48_000)
            .unwrap()
            .is_empty()
    );
}
