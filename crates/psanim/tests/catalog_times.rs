//! The times the status and machine entries of the catalog publish (#789):
//! something visible happens at each of them, with the parameters changed and
//! wherever the entry is placed.

use psanim::{Movie, Options};

/// How each entry is placed: as it is, and started later and run faster.
const PLACES: [(&str, f64); 2] = [("/At 0", 1.0), ("/At 0.7 /Speed 1.6", 1.6)];

/// A film the size of one entry, so a unit of the entry is a pixel.
struct Film {
    m: Movie,
    printed: Vec<String>,
}

/// One entry in a film, and what the film reads with `keys`, each on the
/// film's own clock.
fn film(entry: &str, params: &str, on: &str, keys: &[&str]) -> Film {
    let reads: String = keys
        .iter()
        .map(|k| format!("/x /{k} on componentvalue ==\n"))
        .collect();
    let src = format!(
        "/x /{entry} << /Seed 2 /Params << {params} >> >> instance
         /on << {on} /Before /hold /After /hold >> def
         << /Size /x componentsize 2 array astore /Duration 60 /FPS 30 /Background [0 0 0] >> animation
         {reads}
         /scene {{ /x on place }} def"
    );
    let mut m = Movie::load(&src, &Options::default())
        .unwrap_or_else(|e| panic!("{entry} {params}: {e}\n{src}"));
    let printed = m.take_output().lines().map(str::to_string).collect();
    Film { m, printed }
}

/// Every number in a printed value, in order.
fn nums(printed: &str) -> Vec<f64> {
    printed
        .split(['[', ']', ' '])
        .filter_map(|w| w.parse().ok())
        .collect()
}

impl Film {
    fn times(&self, key: usize) -> Vec<f64> {
        nums(&self.printed[key])
    }

    fn frame(&mut self, t: f64) -> (usize, Vec<[u8; 3]>) {
        let f = self.m.render_at(t).unwrap();
        let px = f.premultiplied.as_chunks::<4>().0;
        (
            f.width as usize,
            px.iter().map(|p| [p[0], p[1], p[2]]).collect(),
        )
    }

    /// The colour at a point of the entry's canvas, y from the bottom.
    fn at(&mut self, t: f64, x: f64, y: f64) -> [u8; 3] {
        let (w, px) = self.frame(t);
        let row = px.len() / w - 1 - y as usize;
        px[row * w + x as usize]
    }

    /// How many pixels in the columns x0..x1 are of a colour.
    fn count(&mut self, t: f64, x0: usize, x1: usize, is: fn([u8; 3]) -> bool) -> usize {
        let (w, px) = self.frame(t);
        px.iter()
            .enumerate()
            .filter(|(i, p)| (x0..x1).contains(&(i % w)) && is(**p))
            .count()
    }
}

fn green(p: [u8; 3]) -> bool {
    let [r, g, b] = p.map(i32::from);
    g > 100 && g > r + 50 && g > b + 40
}
fn red(p: [u8; 3]) -> bool {
    let [r, g, b] = p.map(i32::from);
    r > 120 && r > g + 70 && r > b + 70
}
fn blue(p: [u8; 3]) -> bool {
    let [r, g, b] = p.map(i32::from);
    b > 100 && b > r + 50 && b >= g
}

#[test]
fn a_test_dot_turns_at_its_result_and_red_at_a_failure() {
    let cases = [
        ("/Fails [1 4]", 6, 2),
        ("/Fails [] /FailRate 0.5 /Seconds 1.5", 6, 0),
        // The last two never come in, and one of them would have failed.
        ("/Fails [2 5] /Times [0.4 0.5 1.2 3]", 4, 1),
    ];
    for (params, results, failures) in cases {
        for (on, _) in PLACES {
            let p = format!("{params} /Count 6 /Cols 3 /Label false");
            let mut f = film("testdots", &p, on, &["Results", "Failures"]);
            let (all, bad) = (f.times(0), f.times(1));
            assert_eq!(all.len(), results, "{p}: {all:?}");
            assert!(failures == 0 || bad.len() == failures, "{p}: {bad:?}");
            assert!(!bad.is_empty(), "{p}");
            for (i, &t) in all.iter().enumerate() {
                let (x, y) = (42.0 + 40.0 * (i % 3) as f64, 82.0 - 40.0 * (i / 3) as f64);
                let (before, after) = (f.at(t - 0.005, x, y), f.at(t + 0.005, x, y));
                assert!(
                    !green(before) && !red(before),
                    "{p} {on}: {i} {t} {before:?}"
                );
                let fails = bad.contains(&t);
                assert_eq!((green(after), red(after)), (!fails, fails), "{p} {on}: {i}");
            }
        }
    }
    for params in ["/Mode /value /Value 0.5", "/Signal (done)"] {
        let f = film("testdots", params, "", &["Results", "Failures"]);
        assert_eq!(f.printed, ["[]", "[]"], "{params}");
    }
}

#[test]
fn a_pipeline_stage_runs_from_its_start_and_is_settled_at_its_end() {
    let cases = [
        ("", 3),
        ("/Seconds 3 /Fail 2", 3),
        ("/Times [0.3 1 1.8 2.5] /Fail 1", 2),
        ("/Times [[0.3 1] [1.4 1.8] [2 2.5]] /Fail 0", 1),
        ("/Times [[0.3 1] [1.4 1.8] [2 2.5]]", 3),
    ];
    for (params, stages) in cases {
        for (on, _) in PLACES {
            let mut f = film("pipeline", params, on, &["Runs"]);
            let runs: Vec<(f64, f64)> = f.times(0).chunks(2).map(|p| (p[0], p[1])).collect();
            assert_eq!(runs.len(), stages, "{params}: {runs:?}");
            for (i, &(start, end)) in runs.iter().enumerate() {
                let x = 20 + 206 * i;
                let mut sees = |t: f64, is| f.count(t, x, x + 150, is) > 40;
                assert!(!sees(start - 0.005, blue), "{params} {on}: {i} is idle");
                assert!(sees(start + 0.005, blue), "{params} {on}: {i} runs");
                assert!(sees(end - 0.005, blue), "{params} {on}: {i} still runs");
                assert!(!sees(end + 0.005, blue), "{params} {on}: {i} has ended");
                let fails = params.contains(&format!("/Fail {i}"));
                assert_eq!(
                    (sees(end + 0.005, green), sees(end + 0.005, red)),
                    (!fails, fails),
                    "{params} {on}: {i}"
                );
            }
            // Those left out never run.
            for i in stages..3 {
                let x = 20 + 206 * i;
                let ran = (0..60).any(|k| f.count(k as f64 * 0.1, x, x + 150, blue) > 40);
                assert!(!ran, "{params}: {i} never runs");
            }
        }
    }
    for params in ["/Value 1.5", "/Signal (stage)"] {
        assert_eq!(film("pipeline", params, "", &["Runs"]).printed, ["[]"]);
    }
}

#[test]
fn progress_changes_colour_at_its_finish_or_its_failure() {
    let cases = [
        ("", false),
        ("/Seconds 1.5 /Ease /linear", false),
        ("/Times [0.5 1 2.2]", false),
        ("/FailAt 0.7", true),
        ("/FailAt 1 /Seconds 2", true),
        ("/FailAt 0.6 /Times [0.5 1 2.2] /Ease /linear", true),
        // More than it ever reaches: its lower edge.
        ("/FailAt 1.5", false),
    ];
    for (params, fails) in cases {
        for (on, _) in PLACES {
            let p = format!("{params} /Style /ring /Label false");
            let mut f = film("progress", &p, on, &["Finish", "Failure"]);
            let (yes, no) = if fails { (1, 0) } else { (0, 1) };
            assert_eq!(f.printed[no], "null", "{p}");
            let t = f.times(yes)[0];
            // The ring's right side, which is full from a quarter on.
            let mut side = |t: f64| f.at(t, 136.0, 80.0);
            let running = side(t - 0.1);
            assert!(blue(running), "{p} {on}: {running:?}");
            assert_eq!(side(t - 0.001), running, "{p} {on}: not before");
            assert_ne!(side(t + 0.03), running, "{p} {on}: from then on");
            let after = side(t + 0.3);
            assert_eq!((green(after), red(after)), (!fails, fails), "{p} {on}");
        }
    }
    for params in [
        "/Mode /indeterminate",
        "/Mode /value /Value 1",
        "/Signal (x) /FailAt 0.5",
    ] {
        let f = film("progress", params, "", &["Finish", "Failure"]);
        assert_eq!(f.printed, ["null", "null"], "{params}");
    }
}

#[test]
fn an_odometer_comes_to_rest_at_its_finish() {
    let cases = [
        "/Ease /linear",
        "/From 90 /To 20 /Start 1 /Over 0.8 /Ease /linear /Digits 3",
        // It stops at 50, goes on, and holds its last number to the end.
        "/Track [0 5 1 50 /quad-out 1.5 50 2.5 90 /linear /stop 4 90]",
        // Of the keys at one time the ones between are never seen; a jump is.
        "/Track [0 0 1 100 /linear 2 100 2 200 2 100 3 100]",
        "/Track [0 0 1 100 /linear 2 100 2 200 2 150 3 150]",
    ];
    for params in cases {
        for (on, speed) in PLACES {
            let mut f = film("odometer", params, on, &["Finish"]);
            let t = f.times(0)[0];
            // The frame at the finish still holds the turn since the one before.
            let rest = f.frame(t + 0.04).1;
            assert!(rest == f.frame(t + 1.0 / speed).1, "{params} {on}: at rest");
            assert!(
                rest != f.frame(t - 0.02).1,
                "{params} {on}: until then it turns"
            );
        }
    }
    // A key's /stop is not taken for the next key.
    let mut m = Movie::load(
        "/x /odometer << /Params << /Track [0 5 1 50 /cubic-in /stop 3 90] >> >> instance
         /x componentduration == << /Size [64 64] >> animation /scene { } def",
        &Options::default(),
    )
    .unwrap();
    assert_eq!(m.take_output().trim(), "4.5");
    for params in ["/From 7 /To 7", "/Track [0 7 2 7]"] {
        assert_eq!(film("odometer", params, "", &["Finish"]).printed, ["null"]);
    }
}

#[test]
fn a_board_flips_from_the_start_of_a_change_to_its_end() {
    let cases = [
        ("", 2),
        ("/Rate 20 /Scatter 0", 2),
        // There from the start, a state that changes nothing, and two changes
        // of which the first is cut short by the second.
        (
            "/States [ [0 [(AB)]] [1 [(AB)]] [2 [(ZB)]] [2.6 [(DB)]] ]",
            2,
        ),
        // The second change is due before the first, and waits for it.
        ("/States [ [0 [(A)]] [1 [(Z)]] [1.01 [(E)]] ]", 1),
        // The same, and its one flap has had its time by then: a jump.
        ("/States [ [0 [(A)]] [1 [(B)]] [1.01 [(C)]] ]", 1),
    ];
    for (params, changes) in cases {
        for (on, speed) in PLACES {
            let mut f = film("splitflap", params, on, &["Changes"]);
            let spans: Vec<(f64, f64)> = f.times(0).chunks(2).map(|p| (p[0], p[1])).collect();
            assert_eq!(spans.len(), changes, "{params}: {spans:?}");
            let mut last = 0.0;
            for (i, &(start, end)) in spans.iter().enumerate() {
                let next = spans.get(i + 1).map_or(end + 1.0, |s| s.0);
                if start > last {
                    // Still from the last landing (its bounce over) to the start.
                    let still = f.frame(start - 0.002).1;
                    if start - last > 0.35 {
                        assert!(still == f.frame(last + 0.31).1, "{params} {on}: {i} rests");
                    }
                    assert!(still != f.frame(start + 0.02).1, "{params} {on}: {i} falls");
                }
                if next > end + 0.35 {
                    let (rest, turning) = (f.frame(end + 0.31 / speed).1, f.frame(end - 0.02).1);
                    let landed = f.frame(end + 0.001).1;
                    let off = |a: &[[u8; 3]]| a.iter().zip(&rest).filter(|(a, b)| a != b).count();
                    assert!(rest == f.frame(next - 0.002).1, "{params} {on}: {i} rests");
                    assert!(off(&turning) > off(&landed), "{params} {on}: {i} lands");
                }
                last = end;
            }
        }
    }
    let f = film("splitflap", "/States [ [0 [(AB)]] ]", "", &["Changes"]);
    assert_eq!(f.printed, ["[]"]);
}

#[test]
fn a_turing_machine_stamps_at_its_stamps_and_halts_at_its_finish() {
    let add = "/Tape [1 0 1] /Table [ [/A 1 1 /R /A] [/A 0 1 /R /B] [/B 1 1 /R /B]
               [/B 0 0 /L /C] [/C 1 0 /L /H] ]";
    let cases = [
        (add.to_string(), 5),
        (format!("{add} /Slow 0.6 /Fast 0.4 /Lead 0.3"), 5),
    ];
    for (params, steps) in cases {
        for (on, _) in PLACES {
            let mut f = film("turing", &params, on, &["Stamps", "Finish"]);
            let (stamps, end) = (f.times(0), f.times(1)[0]);
            assert_eq!(stamps.len(), steps, "{stamps:?}");
            // How far down the picture the stamp (dark red) or the eraser (grey)
            // reaches: the last row with a bar of it, 76 pixels wide,
            // above the panel.
            let mut low = |t: f64| {
                let (w, px) = f.frame(t);
                let is = |p: &[u8; 3], c: [u8; 3]| (0..3).all(|k| p[k].abs_diff(c[k]) < 4);
                let bar = |row: &[[u8; 3]], c| {
                    row.chunks(8).filter(|b| b.iter().all(|p| is(p, c))).count() >= 7
                };
                px[..300 * w]
                    .chunks(w)
                    .rposition(|row| bar(row, [97, 26, 23]) || bar(row, [158, 153, 140]))
                    .unwrap_or(0)
            };
            for &t in &stamps {
                let (before, down) = (low(t - 0.02), low(t));
                assert!(before + 15 < down, "{on}: {t} {before} {down}");
                assert_eq!(down, 227, "{on}: {t}, on the paper");
            }
            // The HALT lamp, which comes on around the halt.
            let mut lamp = |t: f64| f.at(t, 480.0, 262.0)[0];
            let (off, on_) = (lamp(end - 0.07), lamp(end + 0.07));
            assert_eq!(off, lamp(end - 0.3), "{on}: {end}");
            assert!(on_ > off + 80, "{on}: {end} {off} {on_}");
        }
    }
    let f = film(
        "turing",
        "/Table [ [/A 0 1 /R /A] ] /MaxSteps 3",
        "",
        &["Stamps", "Finish"],
    );
    assert_eq!((f.times(0).len(), f.printed[1].as_str()), (3, "null"));
}

/// What the setup of these entries works their times out of may be empty or
/// have one element: each such list draws, or is refused with what is wrong
/// and the parameter's name (#834).
#[test]
fn a_short_list_draws_or_says_what_is_wrong() {
    let load = |entry: &str, params: &str| {
        let src = format!(
            "<< /Size [320 180] /Duration 4 /FPS 10 >> animation
             /x /{entry} << /Params << {params} >> >> instance
             /scene {{ /x << >> place }} def"
        );
        let mut m = Movie::load(&src, &Options::default()).map_err(Box::new)?;
        for t in [0.0, 1.05, 3.9] {
            m.render_at(t).map_err(Box::new)?;
        }
        Ok::<_, Box<psanim::Error>>(())
    };
    for (entry, params) in [
        ("odometer", "/Track [0 5]"),
        ("odometer", "/Track [0 5 /linear]"),
        ("testdots", "/Times []"),
        ("testdots", "/Times [1]"),
        ("testdots", "/Times [1] /Count 1"),
        ("testdots", "/Fails []"),
        ("testdots", "/Fails [3]"),
        ("testdots", "/Count 0"),
        ("pipeline", "/Stages [(a)]"),
        ("pipeline", "/Stages [(a)] /Times [1 2]"),
        ("pipeline", "/Stages [(a)] /Times [[1 2]]"),
        ("pipeline", "/Stages [] /Times [1]"),
        ("pipeline", "/Times []"),
        ("pipeline", "/Times [1]"),
        ("progress", "/Times []"),
        ("progress", "/Times [1]"),
        ("progress", "/Times [1] /FailAt 0.5"),
        ("splitflap", "/States []"),
        ("splitflap", "/States [] /Cols 5 /Drum ()"),
        ("splitflap", "/States [[1 []]]"),
        ("splitflap", "/States [[1 [(AB)]]]"),
        ("splitflap", "/Drum [( ABC)]"),
        ("splitflap", "/States [[1 [(A)]]] /Drum [( ABC) ()]"),
        ("turing", "/Table [[/A 0 1 /R /H]]"),
        ("turing", "/Tape []"),
        ("turing", "/Tape [1]"),
        ("chat", "/Script []"),
        ("chat", "/Script [[/me (hi)]]"),
        ("chat", "/Script [[/me (hi) << /React [] >>]]"),
        ("chat", "/Script [[/me (hi) << /React [/heart] >>]]"),
        ("confetti", "/Bursts []"),
        ("confetti", "/Bursts [1]"),
        ("fireworks", "/Bursts []"),
        ("fireworks", "/Bursts [1]"),
        ("dotmatrix", "/Text []"),
        ("dotmatrix", "/Text [(a)]"),
        ("terminal", "/Session []"),
        ("terminal", "/Session [[/type (ls)]]"),
    ] {
        if let Err(e) = load(entry, params) {
            panic!("{entry} {params}: {e}");
        }
    }
    for (entry, params, says) in [
        ("odometer", "/Track []", "/Track is empty"),
        (
            "odometer",
            "/Track [2]",
            "/Track is short of its last value",
        ),
        (
            "odometer",
            "/Track [0 5 1]",
            "/Track is short of its last value",
        ),
        ("odometer", "/Track (0 5)", "/Track is not a list"),
        ("pipeline", "/Stages []", "/Stages is empty"),
        (
            "pipeline",
            "/Stages [(a)] /Times [[]]",
            "each of /Times is [start end]",
        ),
        (
            "pipeline",
            "/Stages [(a)] /Times [[1]]",
            "each of /Times is [start end]",
        ),
        (
            "pipeline",
            "/Stages [(a) (b)] /Times [[1 2] 3]",
            "each of /Times is [start end]",
        ),
        ("splitflap", "/Drum []", "/Drum is empty"),
        ("splitflap", "/Drum ()", "/Drum is empty"),
        ("splitflap", "/States [[]]", "each of /States is [ time"),
        ("splitflap", "/States [[1]]", "each of /States is [ time"),
        ("turing", "/Table []", "/Table is empty"),
        ("turing", "/Table [[/A]]", "each row of /Table is [state"),
        (
            "chat",
            "/Script [[/me]]",
            "each message of /Script is [ sender",
        ),
    ] {
        let e = load(entry, params).expect_err(params).to_string();
        assert!(
            e.contains(says) && e.contains(entry),
            "{entry} {params}: {e}"
        );
    }
}
