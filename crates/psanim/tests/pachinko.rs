//! The pachinko widget (#311, on pkpachinko since #363): `widgets/pachinko.ps` over its scripted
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
    /scene { scene0 (balls ) print m /Hand get =only ( spins ) print nspins =only \
    ( jackpot ) print jackJ =only ( inplay ) print m /World get worldcount =only \
    ( tray ) print m /Tray get worldcount =only (\\n) print } def\n";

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

// ---------------------------------------------------------------- pkpachinko
// The library itself (#363), on small machines of its own.

fn movie(src: &str) -> Movie {
    Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn printed(m: &mut Movie, t: f64) -> String {
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("at {t}: {e}"));
    m.take_output()
}

/// Every hook and skin procedure runs at the caller's dictionary depth (no
/// dictionary open around it), and one that defines common names (`i`, `k`,
/// `x_`, `m_`) in the movie's dictionary breaks nothing in the library.
#[test]
fn hooks_and_skin_procedures_run_with_no_dictionary_open() {
    let src = "%!PS
<< /Size [300 420] /Duration 20 /FPS 30 /StepRate 60 >> animation
/pkpachinko use
/bad false def /calls 0 def /d0 0 def /seen 16 dict def
% name note -    count a call by name, in userdict whatever is open, and flag another depth
/note { countdictstack d0 ne { userdict /bad true put } if
        userdict /calls calls 1 add put seen exch true put
        /i 7 def /k (k) def /x_ /x def /y_ 0 def /m_ null def /n_ 3 def /p_ 1 def } def
/m << /Auto true /Seed 3
      /Pockets [ << /Cup [150 198] /Role /start /Pay 3 >> << /Cup [66 170] /Pay 10 >> << /Cup [234 170] /Pay 10 >> ]
      /Pins [[268 250 2] [262 225 2] [270 200 2] [264 175 2]] /Spinners [[62 250 6 540]] /Bumpers [[112 196 5 140]]
      /OnLaunch { pop pop /launch note } /OnPin { pop pop /pin note } /OnPocket { pop pop /pocket note }
      /OnTick { pop /tick note } /Busy { pop /busy note false }
      /Skin << /decor { pop /decor note } /nail { pop pop pop /nail note } /spinner { pop pop pop pop /spinner note }
               /bumper { pop pop pop pop /bumper note } /ball { pop pop /ball note } /feature { pop /feature note }
               /overlay { pop /overlay note } >>
   >> pachinkonew def
/step { /d0 countdictstack def m pachinkostep } def
/scene { /d0 countdictstack def m pachinkoscene
         (calls ) print seen length =only ( bad ) print bad =only ( shots ) print m /Shots get =only
         ( pocketed ) print 0 0 1 4 { m /World get exch worldpocketcount add } for = } def
";
    let mut m = movie(src);
    let out = printed(&mut m, 12.0);
    let line = out.lines().last().unwrap();
    let v: Vec<&str> = line.split_whitespace().collect();
    assert_eq!(
        v[3], "false",
        "a hook or skin procedure saw another depth: {line}"
    );
    assert_eq!(v[1], "12", "every hook and slot ran: {line}");
    assert!(
        v[5].parse::<u32>().unwrap() >= 30,
        "the knob fired a stream: {line}"
    );
    assert!(
        v[7].parse::<u32>().unwrap() >= 1,
        "and balls went into pockets (the drain too): {line}"
    );
}

/// A hook that fails leaves the dictionary stack as the caller had it.
#[test]
fn a_failing_hook_leaves_the_dictionary_stack_as_it_was() {
    let src = "%!PS
<< /Size [300 420] /Duration 4 /FPS 30 /StepRate 60 >> animation
/pkpachinko use
/m << /OnTick { pop nosuchword } >> pachinkonew def
/leak 0 def
/step { countdictstack /d0 exch def count /c0 exch def
        { m pachinkostep } stopped pop
        count c0 sub { pop } repeat
        countdictstack d0 ne { /leak leak 1 add def } if } def
/scene { m pachinkoscene (leak ) print leak = } def
";
    let mut m = movie(src);
    assert_eq!(printed(&mut m, 1.0).trim(), "leak 0");
}

/// A payout from a hook reaches the hand ball by ball (no tray: straight to
/// hand), and a timed mode runs for its seconds and keeps the board awake.
#[test]
fn a_payout_reaches_the_hand_and_a_mode_runs_its_time() {
    let src = "%!PS
<< /Size [300 420] /Duration 6 /FPS 30 /StepRate 60 >> animation
/pkpachinko use
/m << /Start 10 /Tray false >> pachinkonew def
/step { frame 6 eq { m 5 150 198 pachinkopay m /fever 1 pachinkomode } if m pachinkostep } def
/scene { m pachinkoscene (hand ) print m /Hand get =only ( fever ) print m /fever pachinkomodetime 100 mul round cvi = } def
";
    let mut m = movie(src);
    assert_eq!(printed(&mut m, 0.5).trim(), "hand 10 fever 40");
    assert_eq!(printed(&mut m, 2.0).trim(), "hand 15 fever -100");
}

/// A palette entry recolours the default skin; a skin entry replaces its
/// part; the default board with the default skin draws.
#[test]
fn a_palette_and_a_skin_entry_change_what_is_drawn() {
    let frame = |spec: &str| {
        let src = format!(
            "%!PS\n<< /Size [300 420] /Duration 2 /FPS 30 /StepRate 60 >> animation\n/pkpachinko use\n/m {spec} pachinkonew def\n/step {{ m pachinkostep }} def /scene {{ m pachinkoscene }} def\n"
        );
        let mut mv = movie(&src);
        let f = mv.render_at(1.0).unwrap();
        let px = |x: usize, y: usize| {
            let i = ((420 - y) * f.width as usize + x) * 4;
            f.premultiplied[i..i + 3].to_vec()
        };
        (px(6, 210), px(150, 60))
    };
    let (body, _) = frame("<< >>");
    assert!(body[2] > body[0], "the default body is navy: {body:?}");
    let (red, _) = frame("<< /Palette << /body [1 0 0] >> >>");
    assert_eq!(red, vec![255, 0, 0], "the palette recolours it");
    let (_, plain) = frame("<< >>");
    let (_, swapped) =
        frame("<< /Skin << /tray { pop 0 1 0 setrgbcolor 100 40 100 40 rectfill } >> >>");
    assert_ne!(plain, swapped);
    assert_eq!(swapped, vec![0, 255, 0], "the skin entry draws the tray");
}

// ---------------------------------------------------------------- abyss
// The second game on pkpachinko (#363): a boss with health, not a slot.

fn abyss(params: &[(&str, f64)], probe: &str) -> Movie {
    let csv = std::fs::read_to_string(root().join("widgets/abyss-session.csv")).unwrap();
    let mut opts = Options {
        signals: Signals::from_csv(&csv).unwrap(),
        ..Options::default()
    };
    for (k, v) in params {
        opts.params.insert((*k).into(), Param::Number(*v));
    }
    let mut src = std::fs::read_to_string(root().join("widgets/abyss.ps")).unwrap();
    src.push_str(probe);
    Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"))
}

const ABYSS_PROBE: &str = "\n/scene0 /scene load def\n\
    /scene { scene0 (balls ) print m /Hand get =only ( level ) print level =only \
    ( hp ) print hp =only ( hits ) print hits =only ( inplay ) print m /World get worldcount =only \
    ( beaten ) print beatenT =only (\\n) print } def\n";

#[test]
fn abyss_beats_the_king_in_its_session_and_replays_exactly() {
    let mut m = abyss(&[], ABYSS_PROBE);
    let start = read(&mut m, 0.5);
    assert_eq!(
        start,
        vec![100.0, 1.0, 12.0, 0.0, 0.0, -99.0],
        "the opening state"
    );
    let end = read(&mut m, 29.5);
    assert!(
        end[1] >= 2.0,
        "the king was beaten and came back stronger: {end:?}"
    );
    assert!(end[3] >= 3.0, "balls struck him: {end:?}");
    assert!(end[0] > 100.0, "his bounty paid out: {end:?}");
    assert_eq!(end[4], 0.0, "the board is clear at the end");
    let mut other = abyss(&[("Health", 40.0)], ABYSS_PROBE);
    assert_eq!(read(&mut other, 29.5)[1], 1.0, "a stronger king holds out");
    let frame = |t: f64| abyss(&[], "").render_at(t).unwrap().premultiplied.to_vec();
    assert_eq!(
        frame(11.4),
        frame(11.4),
        "the same session, the same victory"
    );
}

#[test]
fn abyss_brings_the_next_king_back_soon_after_a_win() {
    // #391: the water was empty for about 5 s after the king was beaten. Now
    // the next level's king rises 1.5 s after the win and can be struck from
    // 3 s, so the session's win (about 9.75 s) is followed by level 2, live,
    // well inside 4 s.
    let mut m = abyss(&[], ABYSS_PROBE);
    let mut beaten = None;
    let mut back = None;
    for i in 0..=80 {
        let t = 8.0 + i as f64 * 0.1;
        let v = read(&mut m, t);
        match (beaten, v[5] >= 0.0) {
            (None, true) => beaten = Some(v[5]),
            (Some(_), false) if v[1] == 2.0 => {
                back = Some(t);
                break;
            }
            _ => {}
        }
    }
    let beaten = beaten.expect("the king is beaten in the session");
    let back = back.expect("the next king comes back");
    assert!(
        back - beaten <= 3.2,
        "beaten at {beaten}, back at {back}: the water is empty too long"
    );
}

#[test]
fn abyss_level_two_is_a_different_boss() {
    // #391: the level-2 boss used to be drawn as level 1's. Drawing the
    // Kraken as the angler changes nothing at level 1 and changes level 2.
    let frame = |t: f64, probe: &str| {
        abyss(&[], probe)
            .render_at(t)
            .unwrap()
            .premultiplied
            .to_vec()
    };
    let angler = "\n/kraken { angler } def\n";
    assert_eq!(frame(5.0, ""), frame(5.0, angler), "level 1 is the angler");
    assert_ne!(frame(18.0, ""), frame(18.0, angler), "level 2 is not");
}

#[test]
fn abyss_a_beaten_kraken_hands_over_to_level_three() {
    // The session never beats the Kraken; start it at level 2 nearly beaten so
    // its flush, its sinking and level 3's rise all run.
    let probe = format!("\n/level 2 def /hp 2 def\n{ABYSS_PROBE}");
    let mut m = abyss(&[], &probe);
    assert_eq!(read(&mut m, 0.5)[1], 2.0, "the Kraken's level");
    let end = read(&mut m, 9.5);
    assert_eq!(end[1], 3.0, "he was beaten and the next king rose: {end:?}");
    assert_eq!(end[5], -99.0, "and can be struck: {end:?}");
}

#[test]
fn abyss_at_rest_sleeps_and_a_press_wakes_it() {
    let mut host = abyss(&[], "");
    let mut every = abyss(&[], "");
    let mut shown = Vec::new();
    drive(&mut host, &mut every, &mut shown, 0.0, 30.0);
    let rest = drive(&mut host, &mut every, &mut shown, 30.0 + 1.0 / 30.0, 33.0);
    assert_eq!(
        rest, 90,
        "every frame of 30-33 s sleeps once play has stopped"
    );
    host.push_event("click", 33.05);
    every.push_event("click", 33.05);
    assert!(!host.unchanged_at(33.1), "a press wakes it");
}

/// Play `m` frame by frame (30 fps) up to `to` seconds, taking every sound
/// the ticks made.
fn sounds(m: &mut Movie, to: f64) -> Vec<psanim::Sound> {
    let mut out = Vec::new();
    for f in 0..=(to * 30.0) as u64 {
        m.render_frame(f).unwrap_or_else(|e| panic!("{e}"));
        out.extend(m.take_sounds().list);
    }
    out
}

#[test]
fn the_session_sounds_its_pins_pockets_jackpot_and_payout() {
    let mut m = load(&[], session(), PROBE);
    let got = sounds(&mut m, 29.5);
    let jack = read(&mut m, 29.5)[2];
    assert!(
        got.iter().all(|s| !s.catchup),
        "played in order, none catch-up"
    );
    let named = |n: &str| got.iter().filter(|s| s.name == n).collect::<Vec<_>>();
    // A pin's tick: its row's pitch, panned to where it is, at most 8 a tick.
    let ticks = named("tick");
    assert!(ticks.len() > 100, "the nails tick: {}", ticks.len());
    for s in &ticks {
        let p = s.opts.pitch.unwrap();
        assert!((900.0..=2960.0).contains(&p), "a row's pitch: {p}");
        assert!(s.opts.pan.unwrap().abs() <= 0.8, "panned on the board");
    }
    let mut per = std::collections::BTreeMap::<u64, usize>::new();
    for s in got.iter().filter(|s| s.name == "tick" || s.name == "knock") {
        *per.entry((s.t * 60.0).round() as u64).or_default() += 1;
    }
    assert!(per.values().all(|&n| n <= 8), "at most 8 pin sounds a tick");
    let distinct = ticks
        .iter()
        .map(|s| s.opts.pitch.unwrap().round() as i64)
        .collect::<std::collections::BTreeSet<_>>();
    assert!(
        distinct.len() >= 5,
        "rows have their own notes: {distinct:?}"
    );
    // The jackpot's fanfare: four chimes rising, from the tick it began.
    let fanfare: Vec<(f64, f64)> = named("chime")
        .iter()
        .filter(|s| s.t >= jack - 1e-9 && s.t < jack + 0.4)
        .map(|s| (s.t - jack, s.opts.pitch.unwrap()))
        .collect();
    let want = [(0.0, 784.0), (0.11, 988.0), (0.22, 1175.0), (0.33, 1568.0)];
    assert_eq!(fanfare.len(), 4, "four notes: {fanfare:?}");
    for ((t, p), (wt, wp)) in fanfare.iter().zip(want) {
        assert!(
            (t - wt).abs() <= 1.0 / 120.0,
            "note at {t}, not {wt}: {fanfare:?}"
        );
        assert_eq!(*p, wp);
    }
    // A paying pocket's chime, outside the fanfare.
    assert!(named("chime").len() > 4, "the pockets chime");
    // Each ball paid lands in the tray with a click, after the jackpot.
    let clicks = named("click");
    assert!(clicks.len() > 30, "the payout clicks: {}", clicks.len());
    assert!(clicks.iter().filter(|s| s.t > jack).count() > 30);
}

/// The fanfare's four notes, as (seconds after `from`, Hz), among `got`.
fn fanfare(got: &[psanim::Sound], from: f64) -> Vec<(f64, f64)> {
    got.iter()
        // (a pocket's chime rings 1.2 s; the fanfare's notes do not)
        .filter(|s| s.name == "chime" && s.opts.length != Some(1.2))
        .filter(|s| s.t >= from - 1e-9 && s.t < from + 0.45)
        .map(|s| (s.t - from, s.opts.pitch.unwrap()))
        .collect()
}

/// The notes land on ticks 0, 7, 13 and 20 of a jackpot at 60 ticks a
/// second (0, 0.11, 0.22 and 0.33 s), each once; one started by the
/// movie's own step after `pachinkostep` has run still gets its first
/// note, a tick late. `/Sound false` in the spec silences the machine.
#[test]
fn every_jackpot_gets_its_whole_fanfare_once() {
    let src = |spec: &str| {
        format!(
            "%!PS\n<< /Size [300 420] /Duration 3 /FPS 30 /StepRate 60 >> animation\n/pkpachinko use\n\
             /m {spec} pachinkonew def\n\
             /step {{ frame 60 eq {{ m /jackpot 1 pachinkomode }} if m pachinkostep \
             frame 30 eq {{ m /jackpot 1 pachinkomode }} if }} def /scene {{ m pachinkoscene }} def\n"
        )
    };
    let mut m = movie(&src("<< /Start 10 >>"));
    let got = sounds(&mut m, 2.9);
    let notes = [784.0, 988.0, 1175.0, 1568.0];
    let after = fanfare(&got, 0.5);
    let ticks: Vec<i64> = after
        .iter()
        .map(|(t, _)| (t * 60.0).round() as i64)
        .collect();
    assert_eq!(
        ticks,
        vec![1, 7, 13, 20],
        "started after the step: {after:?}"
    );
    assert_eq!(after.iter().map(|n| n.1).collect::<Vec<_>>(), notes);
    let before = fanfare(&got, 1.0);
    let ticks: Vec<i64> = before
        .iter()
        .map(|(t, _)| (t * 60.0).round() as i64)
        .collect();
    assert_eq!(ticks, vec![0, 7, 13, 20], "started before it: {before:?}");
    assert_eq!(
        got.iter().filter(|s| s.name == "chime").count(),
        8,
        "each once"
    );
    let mut q = movie(&src("<< /Start 10 /Sound false >>"));
    assert!(sounds(&mut q, 2.9).is_empty(), "/Sound false in the spec");
}

#[test]
fn abyss_sounds_its_fanfare_when_the_king_is_beaten() {
    let mut m = abyss(&[], ABYSS_PROBE);
    // The session beats the first king (beatenT is reset once the next rises).
    let mut beaten = None;
    let mut got = Vec::new();
    for f in 0..=750u64 {
        m.render_frame(f).unwrap_or_else(|e| panic!("{e}"));
        got.extend(m.take_sounds().list);
        let v = read(&mut m, f as f64 / 30.0);
        if beaten.is_none() && v[5] >= 0.0 {
            beaten = Some(v[5]);
        }
    }
    let beaten = beaten.expect("the king is beaten in the session");
    let notes: Vec<f64> = fanfare(&got, beaten).iter().map(|n| n.1).collect();
    assert_eq!(notes, vec![784.0, 988.0, 1175.0, 1568.0]);
    assert!(got.iter().any(|s| s.name == "tick") && got.iter().any(|s| s.name == "click"));
}

#[test]
fn sound_false_keeps_the_machine_quiet_and_the_game_the_same() {
    let quiet = format!("\nm /Sound false put\n{PROBE}");
    let mut q = load(&[], session(), &quiet);
    assert!(sounds(&mut q, 29.5).is_empty(), "no sound at all");
    let mut loud = load(&[], session(), PROBE);
    sounds(&mut loud, 29.5);
    assert_eq!(read(&mut q, 29.5), read(&mut loud, 29.5), "the same game");
}

/// A flood into one paying pocket (more balls than `sound` allows a tick)
/// does not stop the machine: it sounds at most 16 a tick.
#[test]
fn a_flood_into_a_paying_pocket_stays_within_the_sound_limit() {
    let src = "%!PS
<< /Size [300 420] /Duration 1 /FPS 30 /StepRate 60 >> animation
/pkpachinko use
/m << /Start 0 /Tray false /Pockets [ << /Box [100 200 100 60] /Pay 1 >> ] >> pachinkonew def
0 1 79 { /i exch def m /World get 105 i 10 mod 9 mul add 205 i 10 idiv 6 mul add 0 -50 worldadd pop } for
/step { m pachinkostep } def /scene { m pachinkoscene } def
";
    let mut m = movie(src);
    let got = sounds(&mut m, 0.9);
    let mut per = std::collections::BTreeMap::<u64, usize>::new();
    for s in &got {
        *per.entry((s.t * 60.0).round() as u64).or_default() += 1;
    }
    assert!(got.iter().any(|s| s.name == "chime"), "it chimed: {got:?}");
    assert!(per.values().all(|&n| n <= 16), "{per:?}");
}
