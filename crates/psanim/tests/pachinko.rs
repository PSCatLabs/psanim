//! The pachinko widget (#311): `widgets/pachinko.ps` over its scripted
//! session (`widgets/pachinko-session.csv`: two presses, a held stream,
//! a catch, a jackpot), the menu bar's compact view, and that a session
//! replays exactly.

use std::path::{Path, PathBuf};

use psanim::{Movie, Options, Param, Signals};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn session() -> Signals {
    let csv = std::fs::read_to_string(root().join("widgets/pachinko-session.csv")).unwrap();
    Signals::from_csv(&csv).unwrap()
}

/// The widget, with `probe` appended: a scene that draws the widget's and
/// then prints what the test reads.
fn load(params: &[(&str, f64)], signals: Signals, probe: &str) -> Movie {
    let mut opts = Options {
        signals,
        ..Options::default()
    };
    for (k, v) in params {
        opts.params.insert((*k).into(), Param::Number(*v));
    }
    let mut src = std::fs::read_to_string(root().join("widgets/pachinko.ps")).unwrap();
    src.push_str(probe);
    Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"))
}

const PROBE: &str = "\n/scene0 /scene load def\n\
    /scene { scene0 (balls ) print balls =only ( spins ) print nspins =only \
    ( jackpot ) print jackJ =only ( inplay ) print board worldcount =only \
    ( tray ) print tray worldcount =only (\\n) print } def\n";

/// The probe's numbers at time t.
fn read(m: &mut Movie, t: f64) -> Vec<f64> {
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("at {t}: {e}"));
    let out = m.take_output();
    let line = out
        .lines()
        .last()
        .unwrap_or_else(|| panic!("nothing printed at {t}"));
    line.split_whitespace()
        .skip(1)
        .step_by(2)
        .map(|v| v.parse().unwrap())
        .collect()
}

#[test]
fn the_session_launches_catches_and_hits_the_jackpot() {
    let mut m = load(&[], session(), PROBE);
    let start = read(&mut m, 0.5);
    assert_eq!(
        start,
        vec![100.0, 0.0, -99.0, 0.0, 100.0],
        "the opening state"
    );
    let launched = read(&mut m, 1.2);
    assert_eq!(launched[0], 99.0, "a press spends a ball");
    assert_eq!(launched[3], 1.0, "and puts it in play");
    let end = read(&mut m, 29.5);
    assert!(end[1] >= 2.0, "the start pocket spun the reels: {end:?}");
    assert!(
        end[2] > 13.0 && end[2] < 20.0,
        "the jackpot came in the stream: {end:?}"
    );
    assert!(end[0] > 150.0, "and paid out: {end:?}");
    assert_eq!(end[3], 0.0, "the board is clear at the end");
    assert_eq!(
        end[4],
        end[0].min(180.0),
        "the tray shows the balls, up to 180"
    );
}

#[test]
fn a_session_replays_exactly_and_the_settled_board_is_still() {
    let frame = |t: f64| {
        let mut m = load(&[], session(), "");
        m.render_at(t).unwrap().premultiplied.to_vec()
    };
    assert_eq!(
        frame(16.0),
        frame(16.0),
        "the same session, the same jackpot frame"
    );
    let mut m = load(&[], session(), "");
    let a = m.render_at(30.0).unwrap().premultiplied.to_vec();
    let b = m.render_at(32.0).unwrap().premultiplied.to_vec();
    assert!(a == b, "nothing moves once play has stopped");
}

#[test]
fn the_reels_follow_the_seed() {
    let mut a = load(&[("Seed", 5.0)], session(), PROBE);
    let mut b = load(&[("Seed", 6.0)], session(), PROBE);
    assert_ne!(read(&mut a, 29.5), read(&mut b, 29.5));
}

#[test]
fn the_compact_view_is_a_still_picture_of_the_count() {
    let mut m = load(&[("Compact", 1.0)], Signals::default(), "");
    let f = m.render_at(1.0).unwrap();
    assert_eq!((f.width, f.height), (52, 20));
    assert!(f.premultiplied.chunks(4).any(|p| p[3] > 0), "it draws");
    let a = f.premultiplied.to_vec();
    assert_eq!(a, m.render_at(30.0).unwrap().premultiplied.to_vec());
}

/// Drive `host` as a live host does (drawing only the frames the engine
/// says would change) beside `every`, which draws them all, at 30 fps from
/// `from` to `to` seconds: every skipped frame must be the picture `every`
/// draws then. Returns how many frames slept.
fn drive(host: &mut Movie, every: &mut Movie, shown: &mut Vec<u8>, from: f64, to: f64) -> usize {
    let mut slept = 0;
    let mut f = (from * 30.0).round() as u64;
    while f as f64 / 30.0 <= to {
        let t = f as f64 / 30.0;
        let truth = every.render_at(t).unwrap().premultiplied.to_vec();
        if host.unchanged_at(t) {
            slept += 1;
            assert!(*shown == truth, "slept at {t:.3}s, but the picture moved");
        } else {
            *shown = host.render_at(t).unwrap().premultiplied.to_vec();
            assert!(*shown == truth, "the host drew another picture at {t:.3}s");
        }
        f += 1;
    }
    slept
}

#[test]
fn the_board_at_rest_sleeps_and_a_press_wakes_it() {
    let mut host = load(&[], session(), "");
    let mut every = load(&[], session(), "");
    let mut shown = Vec::new();
    assert_eq!(
        drive(&mut host, &mut every, &mut shown, 0.0, 2.0),
        0,
        "the tray settles, a ball flies"
    );
    drive(&mut host, &mut every, &mut shown, 2.0 + 1.0 / 30.0, 30.0);
    let rest = drive(&mut host, &mut every, &mut shown, 30.0 + 1.0 / 30.0, 35.0);
    assert_eq!(
        rest, 150,
        "every frame of 30-35 s sleeps once play has stopped"
    );
    host.push_event("click", 35.05);
    every.push_event("click", 35.05);
    assert!(!host.unchanged_at(35.1), "a press wakes it");
    let flying = drive(&mut host, &mut every, &mut shown, 35.1, 36.0);
    assert!(flying < 5, "the ball flies: {flying} frames slept");
    drive(&mut host, &mut every, &mut shown, 36.0 + 1.0 / 30.0, 45.0);
    let again = drive(&mut host, &mut every, &mut shown, 45.0 + 1.0 / 30.0, 47.0);
    assert_eq!(again, 60, "and it sleeps again");
}

#[test]
fn the_opening_board_sleeps_once_the_tray_has_settled() {
    // As a page opens it: no signals yet but the clock and the pointer.
    let mut host = load(&[], Signals::default(), "");
    let mut every = load(&[], Signals::default(), "");
    let mut shown = Vec::new();
    for m in [&mut host, &mut every] {
        m.set_signal("clock", 1000.0);
        m.set_signal("mousedown", 0.0);
    }
    drive(&mut host, &mut every, &mut shown, 0.0, 5.0);
    let rest = drive(&mut host, &mut every, &mut shown, 5.0 + 1.0 / 30.0, 8.0);
    assert_eq!(
        rest, 90,
        "the packed tray falls asleep and the board with it"
    );
}
