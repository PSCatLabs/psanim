//! The tempo words on an event track, and `eventtime` (#193): `/audio.beat
//! tempo` has `countnow`, `kick` and `counts` follow the track's beats;
//! `120 tempo` is what it always was. The tracks here are written by hand;
//! what finds the beats of a sound is the command line's
//! (`crates/psanim-cli/tests/analyze.rs`).

use psanim::{Movie, Options, Signals};

const DECL: &str = "<< /Size [16 8] /Duration 20 /FPS 100 >> animation\n";

fn signals(times: &[f64]) -> Signals {
    let mut csv = String::from("t,beat!\n");
    for t in times {
        csv.push_str(&format!("{t},x\n"));
    }
    Signals::from_csv(&csv).unwrap()
}

fn load(src: &str, signals: Signals) -> Movie {
    let options = Options {
        signals,
        ..Options::default()
    };
    Movie::load(&format!("{DECL}{src}"), &options).unwrap_or_else(|e| panic!("{e}"))
}

/// The numbers the scene prints at `t`.
fn read(m: &mut Movie, t: f64) -> Vec<f64> {
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    let text = m.take_output();
    text.split_whitespace()
        .map(|w| w.parse().unwrap_or_else(|_| panic!("{text}")))
        .collect()
}

/// What `expr` leaves, printed, at `t`, in a scene after `setup`.
fn eval(setup: &str, expr: &str, times: &[f64], t: f64) -> Vec<f64> {
    let mut m = load(&format!("{setup}\n/scene {{ {expr} }} def"), signals(times));
    read(&mut m, t)
}

fn close(got: &[f64], want: &[f64]) {
    assert_eq!(got.len(), want.len(), "{got:?}, want {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() < 1e-9, "{got:?}, want {want:?}");
    }
}

/// Six beats, 90 a minute and then 140.
fn two_tempos() -> Vec<f64> {
    let mut t = vec![0.5];
    for d in [2.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0, 3.0 / 7.0, 3.0 / 7.0] {
        t.push(t[t.len() - 1] + d);
    }
    t
}

/// `120 tempo` computes what the four prelude lines always computed, with
/// or without a track of events in the signals: written out here as they
/// were, and compared bit for bit.
#[test]
fn a_tempo_in_beats_a_minute_is_what_it_was() {
    let was = "/ocounts { 60 mul obpm div } def
        /ocountnow { globaltime obpm mul 60 div } def
        /okick { ocountnow dup floor sub 1 exch sub dup mul dup mul } def";
    for (set, bpm) in [
        ("", "120"),
        ("120 tempo", "120"),
        ("97.3 tempo", "97.3"),
        // A track, then a number again: the number.
        ("/beat tempo 97.3 tempo", "97.3"),
    ] {
        let mut m = load(
            &format!(
                "{set} /obpm {bpm} def {was}
                 /scene {{ countnow ocountnow eq == kick okick eq ==
                          3 counts 3 ocounts eq == 0.75 counts 0.75 ocounts eq ==
                          1 counts type /realtype eq == }} def"
            ),
            signals(&two_tempos()),
        );
        for k in 0..200 {
            let t = k as f64 * 0.0371;
            m.take_output();
            m.render_at(t).unwrap();
            assert_eq!(
                m.take_output().trim(),
                "true\ntrue\ntrue\ntrue\ntrue",
                "{set} at {t}"
            );
        }
    }
}

#[test]
fn a_track_sets_the_count_and_the_kick() {
    let beats = two_tempos();
    let mut m = load(
        "/beat tempo /scene { countnow = kick = } def",
        signals(&beats),
    );
    for (k, t) in beats.iter().enumerate() {
        let got = read(&mut m, *t);
        assert!(
            (got[0] - k as f64).abs() < 1e-5 && got[1] > 0.999,
            "{got:?}"
        );
    }
    // Half way between two beats, whatever the tempo there.
    for k in 0..5 {
        let got = read(&mut m, 0.5 * (beats[k] + beats[k + 1]));
        assert!((got[0] - (k as f64 + 0.5)).abs() < 1e-5, "{got:?}");
        assert!((got[1] - 0.0625).abs() < 1e-5, "{got:?}");
    }
    // Before the first the count is below 0 and nothing kicks; after the
    // last it goes on, and nothing kicks once its beat is over.
    let got = read(&mut m, 0.0);
    assert!(got[0] < -0.7 && got[0] > -0.8 && got[1] == 0.0, "{got:?}");
    let got = read(&mut m, 10.0);
    assert!(got[0] > 15.0 && got[1] == 0.0, "{got:?}");
}

#[test]
fn counts_is_one_length_wherever_it_is_asked() {
    let t = two_tempos();
    // The longer held of the two tempos, not a mean that is neither.
    let want = 2.0 / 3.0;
    for at in [0.0, 1.0, 9.0] {
        let got = eval("/beat tempo", "1 counts = 8 counts = -2 counts =", &t, at);
        for (g, n) in got.iter().zip([1.0, 8.0, -2.0]) {
            assert!((g - n * want).abs() < 1e-5, "{got:?}");
        }
    }
    // In setup too, before `animation` in a film's own order.
    let options = Options {
        signals: signals(&[0.0, 0.5, 1.0]),
        ..Options::default()
    };
    let m = Movie::load(
        "/beat tempo [ /a 4 counts /b 8 counts ] storyboard
         << /Size [16 8] /Duration storylength /FPS 10 >> animation /scene { } def",
        &options,
    )
    .unwrap();
    assert_eq!(m.meta().duration, 6.0);
}

/// No track, an empty one, or one beat: no error, no beat that is not
/// there, and lengths from the last tempo given as a number.
#[test]
fn a_track_with_no_beats_or_one() {
    let words = "countnow = kick = 2 counts =";
    close(&eval("/beat tempo", words, &[], 3.0), &[0.0, 0.0, 1.0]);
    close(
        &eval("60 tempo /beat tempo", words, &[], 3.0),
        &[0.0, 0.0, 2.0],
    );
    close(
        &eval("60 tempo /beat tempo", words, &[2.0], 3.5),
        &[1.5, 0.0, 2.0],
    );
    close(
        &eval("60 tempo /beat tempo", words, &[2.0], 1.0),
        &[-1.0, 0.0, 2.0],
    );
    // A tempo of 0 is no length: 120.
    close(
        &eval("0 tempo /beat tempo", words, &[], 3.0),
        &[0.0, 0.0, 1.0],
    );
    // A name in a string, as a parameter gives it.
    close(
        &eval("(beat) tempo", "countnow =", &[0.0, 0.5], 1.0),
        &[2.0],
    );
}

#[test]
fn eventtime_is_the_same_at_every_time_and_in_every_scope() {
    let beats = [1.0, 1.5, 2.25];
    let ask = "/beat 0 eventtime = /beat 2 eventtime = /beat 3 eventtime = /beat -1 eventtime =";
    let want = [1.0, 2.25, 1e6, -1e6];
    for t in [0.0, 1.2, 9.0] {
        close(&eval("", ask, &beats, t), &want);
    }
    for scope in [
        "0.7 { SELF } delayed",
        "0 9 { SELF } during",
        "2 { 0.3 { SELF } looped } after",
        "4 { SELF } attime",
    ] {
        close(&eval("", &scope.replace("SELF", ask), &beats, 5.0), &want);
    }
    // A whole number as a real is one; half an event is not.
    close(&eval("", "/beat 1.0 eventtime =", &beats, 0.0), &[1.5]);
    for bad in ["/beat 0.5 eventtime", "/beat (x) eventtime", "3 eventtime"] {
        let mut m = load(&format!("/scene {{ {bad} }} def"), signals(&beats));
        assert!(m.render_at(0.0).is_err(), "{bad}");
    }
    // The event to come, and in setup.
    close(
        &eval("", "/beat dup eventcount eventtime =", &beats, 1.6),
        &[2.25],
    );
    close(
        &eval("/x /beat 1 eventtime def", "x =", &beats, 0.0),
        &[1.5],
    );
}

/// An entrance that arrives on beat 2: from the movie's clock directly, and
/// from inside another scope, where `globally` gives the movie's clock back
/// and `signaltime sub now add` gives the time on the scope's own.
#[test]
fn an_event_to_come_can_be_led_into() {
    let beats = [1.0, 1.5, 2.25];
    let lead = "/beat 2 eventtime 0.5 sub { now = } after";
    close(&eval("", lead, &beats, 2.0), &[0.25]);
    close(&eval("", lead, &beats, 1.5), &[]);
    close(
        &eval(
            "",
            &format!("0.6 {{ {{ {lead} }} globally }} delayed"),
            &beats,
            2.0,
        ),
        &[0.25],
    );
    close(
        &eval(
            "",
            "0.6 { /beat 2 eventtime signaltime sub now add 0.5 sub { now = } after } delayed",
            &beats,
            2.0,
        ),
        &[0.25],
    );
}

/// Inside a component the track is still the movie's: `countnow` on a track
/// reads the movie's clock, where a number's reads the component's. Its
/// `tempo` is its own.
#[test]
fn a_component_follows_the_track_on_the_movies_clock() {
    let src = "120 tempo
        /track << /Size [16 8] /Duration 20 /Setup { /beat tempo }
                  /Scene { countnow = /beat 1 eventtime = } >> component
        /plain << /Size [16 8] /Duration 20 /Setup { 120 tempo }
                  /Scene { countnow = } >> component
        /scene { /track << /At 1 >> place /plain << /At 1 >> place countnow = } def";
    let mut m = load(src, signals(&[0.5, 1.5, 2.5, 3.5]));
    close(&read(&mut m, 3.0), &[2.5, 1.5, 4.0, 6.0]);
}

/// A live host sleeps through what the words answer alike, and wakes when
/// the track changes.
#[test]
fn reads_of_the_track_let_a_host_sleep_until_it_changes() {
    let mut m = load(
        "/scene { /beat 2 eventtime 100 lt { 1 } { 0.5 } ifelse setgray
                  /beat tempo 2 counts 0 lt { 0 setgray } if 0 0 8 8 rectfill } def",
        signals(&[1.0, 1.5]),
    );
    let a = m.render_at(0.0).unwrap().premultiplied.to_vec();
    let r = m.last_frame_reads().unwrap();
    assert!(!r.time && r.signals.is_empty(), "{r:?}");
    assert_eq!(r.events, ["beat"]);
    // Beats pass; the answers do not change.
    for t in [0.5, 1.2, 7.0] {
        assert!(m.unchanged_at(t), "{t}");
    }
    // The third lands: eventtime's answer is another.
    m.push_event("beat", 2.0);
    assert!(!m.unchanged_at(7.0));
    assert_ne!(a, m.render_at(7.0).unwrap().premultiplied.to_vec());

    // The kick moves within a beat and rests after the last.
    let mut m = load(
        "/beat tempo /scene { kick setgray 0 0 8 8 rectfill } def",
        signals(&[1.0, 1.5]),
    );
    m.render_at(0.2).unwrap();
    assert!(m.unchanged_at(0.9), "no beat yet");
    assert!(!m.unchanged_at(1.1));
    m.render_at(1.1).unwrap();
    assert!(!m.unchanged_at(1.2));
    m.render_at(3.0).unwrap();
    assert!(m.unchanged_at(9.0), "the last beat is over");

    // With no beats at all nothing moves.
    let mut m = load(
        "/beat tempo /scene { countnow kick add setgray 0 0 8 8 rectfill } def",
        Signals::default(),
    );
    m.render_at(0.0).unwrap();
    assert!(m.unchanged_at(5.0));

    // Within a promise the seconds do not matter, a new event does.
    let mut m = load(
        "/beat tempo /scene { countnow pop 5 steadyfor 0 0 8 8 rectfill } def",
        signals(&[1.0, 1.5, 9.0]),
    );
    m.render_at(2.0).unwrap();
    assert!(m.unchanged_at(4.0));
    m.push_event("beat", 3.0);
    assert!(!m.unchanged_at(4.0));

    // `counts` depends on every event, one still to come too.
    let mut m = load(
        "/beat tempo /scene { 0 0 1 counts 10 mul 8 rectfill 5 steadyfor } def",
        signals(&[1.0, 1.5]),
    );
    m.render_at(2.0).unwrap();
    assert!(m.unchanged_at(2.5));
    m.push_event("beat", 2.2);
    m.render_at(2.3).unwrap();
    m.push_event("beat", 2.9);
    assert!(!m.unchanged_at(2.5));

    // So do the count and the kick, by the next beat: one sent ahead of the
    // clock moves them at once. The seconds alone do not.
    for scene in ["countnow floor 4 div setgray", "kick 0.5 mul setgray"] {
        let scene = format!("/beat tempo /scene {{ {scene} 0 0 8 8 rectfill 1 steadyfor }} def");
        let mut m = load(&scene, signals(&[1.0, 1.5]));
        let a = m.render_at(1.6).unwrap().premultiplied.to_vec();
        assert!(m.unchanged_at(1.65), "{scene}");
        m.push_event("beat", 1.7);
        assert!(!m.unchanged_at(1.65), "{scene}");
        if scene.contains("kick") {
            assert_ne!(a, m.render_at(1.6).unwrap().premultiplied.to_vec());
        }
    }
    // The count of the review of #727: 2.6 is beat 3 until the next beat is
    // known to be at 3.
    let scene =
        "/beat tempo /scene { countnow floor 4 div setgray 0 0 8 8 rectfill 0.1 steadyfor } def";
    let mut m = load(scene, signals(&[1.0, 1.5]));
    let a = m.render_at(2.6).unwrap().premultiplied.to_vec();
    assert!(m.unchanged_at(2.65));
    m.push_event("beat", 3.0);
    assert!(!m.unchanged_at(2.65));
    assert_ne!(a, m.render_at(2.65).unwrap().premultiplied.to_vec());
}
