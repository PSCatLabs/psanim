//! New Year's Eve (#850): one program, a film by its own clock and a widget
//! by the host's. The widget crosses midnight on the 31st of December here,
//! and plays the film's sounds.

use std::path::Path;

use psanim::{Movie, Options, Param, Scale, Signals};

const DAY: f64 = 86400.0;
/// Where `weektime` stands (seconds since Monday 00:00) as 2027 begins, a Friday.
const NEW_YEAR_2027: f64 = 4.0 * DAY;

fn load(params: &[(&str, Param)], signals: Signals, probe: &str) -> Movie {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut src =
        std::fs::read_to_string(root.join("gallery/new-years-eve/new-years-eve.ps")).unwrap();
    src.push_str(probe);
    let mut opts = Options {
        scale: Scale::Factor(0.1),
        signals,
        ..Options::default()
    };
    for (k, v) in params {
        opts.params.insert((*k).into(), v.clone());
    }
    Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"))
}

/// A host's clock for `secs` seconds from `from` seconds after a midnight,
/// a row a frame, each a few milliseconds off as a real one is.
fn clock(from: f64, secs: f64, midnight: f64) -> Signals {
    let mut csv = String::from("t,clock,weektime\n");
    for k in 0..=(secs * 30.0) as u32 {
        let t = f64::from(k) / 30.0;
        let at = from + t + f64::from(k * 7 % 5) * 0.001;
        csv += &format!(
            "{t},{},{}\n",
            at.rem_euclid(DAY),
            (midnight + at).rem_euclid(7.0 * DAY)
        );
    }
    Signals::from_csv(&csv).unwrap()
}

fn live() -> (&'static str, Param) {
    ("Signal", Param::Text("clock".into()))
}

#[test]
fn the_widget_crosses_midnight_with_the_films_sounds() {
    // The film: its cues, in seconds after midnight (it opens 15 s before).
    let film = load(&[], Signals::default(), "");
    let mut want: Vec<(f64, String)> = film
        .meta()
        .cues
        .iter()
        .map(|c| (c.t - 15.0, c.name.clone()))
        .filter(|(t, _)| (-3.9..5.6).contains(t))
        .collect();
    let mut m = load(&[live()], clock(-4.0, 10.0, NEW_YEAR_2027), "");
    let mut got = Vec::new();
    for f in 0..300 {
        m.render_frame(f).unwrap_or_else(|e| panic!("{e}"));
        for s in m.take_sounds().list {
            assert!(!s.catchup, "{s:?}");
            got.push((s.t - 4.0, s.name.clone()));
        }
    }
    got.retain(|(t, _)| (-3.9..5.6).contains(t));
    assert_eq!(got.len(), want.len(), "{got:?}\n{want:?}");
    let key = |a: &(f64, String), b: &(f64, String)| (&a.1, a.0).partial_cmp(&(&b.1, b.0)).unwrap();
    want.sort_by(key);
    got.sort_by(key);
    for (g, w) in got.iter().zip(&want) {
        assert!(g.1 == w.1 && (g.0 - w.0).abs() < 0.05, "{g:?} for {w:?}");
    }
}

/// What the widget takes the time to be, `at` seconds after a midnight.
fn takes(params: &[(&str, Param)], at: f64, midnight: f64) -> f64 {
    let mut m = load(
        params,
        clock(at, 0.0, midnight),
        "\n/scene { livetime =only (\\n) print } def /step { } def\n",
    );
    m.take_output();
    m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
    m.take_output().trim().parse().unwrap()
}

#[test]
fn the_time_is_counted_to_the_years_first_midnight() {
    let near = |params: &[(&str, Param)], at: f64, midnight: f64, want: f64| {
        let got = takes(params, at, midnight);
        assert!((got - want).abs() < 0.01, "{at} from {midnight}: {got}");
    };
    // Awake from 21 s before to the end; before that, once a second.
    near(&[live()], -12.5, NEW_YEAR_2027, -12.5);
    near(&[live()], 30.25, NEW_YEAR_2027, 30.25);
    near(&[live()], -100.5, NEW_YEAR_2027, -101.0);
    // The 28th of December is three days and more away; the 1st is after it.
    near(
        &[live()],
        -3.0 * DAY - 100.0,
        NEW_YEAR_2027,
        -3.0 * DAY - 100.0,
    );
    near(&[live()], 9.0 * 3600.0, NEW_YEAR_2027, 3600.0);
    // A day after that midnight it counts to the next, from the first minute.
    near(&[live()], DAY - 10.0, NEW_YEAR_2027, 82800.0);
    near(&[live()], DAY + 600.0, NEW_YEAR_2027, 600.0 - 6.0 * DAY);
    // Other years begin on other days: 2028 on a Saturday, 2029 on a Monday
    // (its midnight is the week's own turn).
    let year = |y: f64| [live(), ("Year", Param::Number(y))];
    near(&year(2028.0), -12.5, 5.0 * DAY, -12.5);
    near(&year(2029.0), -12.5, 0.0, -12.5);
    near(&year(2029.0), 12.5, 0.0, 12.5);
    // A rehearsal counts to every midnight, whatever the day.
    near(&year(0.0), -12.5, 2.0 * DAY, -12.5);
}
