//! The catalog: every entry is a movie on its own and a component in another.

use psanim::{CATALOG, Movie, Options, Param, Scale, catalog};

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

fn has_ink(px: &[u8]) -> bool {
    px.as_chunks::<4>().0.iter().any(|p| p[3] > 0)
}

#[test]
fn every_entry_runs_on_its_own_and_says_what_it_is() {
    assert!(!CATALOG.is_empty());
    for (name, src) in CATALOG {
        let mut m = Movie::load(src, &Options::default())
            .unwrap_or_else(|e| panic!("/{name} does not load: {e}"));
        assert_eq!(m.setup_warnings(), Vec::<String>::new(), "/{name}");
        m.set_option_check(true);
        let meta = m.meta().clone();
        assert!(meta.title.is_some(), "/{name} declares no /Title");
        assert!(
            meta.description.is_some(),
            "/{name} declares no /Description"
        );
        let notes = catalog::param_notes(src);
        for p in meta.params.keys() {
            assert!(
                notes.get(p).is_some_and(|n| !n.is_empty()),
                "/{name}: parameter /{p} has no comment saying what it is"
            );
        }
        for k in psanim::sheet::spread(meta.frames, 5) {
            let f = m
                .render_frame(k)
                .unwrap_or_else(|e| panic!("/{name} frame {k}: {e}"));
            // A film may open from nothing: only the later frames must show something.
            assert!(
                k == 0 || has_ink(f.premultiplied),
                "/{name} frame {k} is empty"
            );
        }
        assert_eq!(m.option_warnings(src), [""; 0], "/{name}");
    }
}

#[test]
fn every_entry_places_as_a_component_inside_its_box() {
    for (name, _) in CATALOG {
        let src = format!(
            "<< /Size [400 200] /Duration 2 /FPS 10 /Background /transparent >> animation
             /x /{name} component
             /scene {{ /x << /Box [200 0 200 200] /After /hold >> place }} def"
        );
        let mut m = Movie::load(&src, &Options::default())
            .unwrap_or_else(|e| panic!("/{name} as a component: {e}"));
        let f = m.render_at(1.0).unwrap_or_else(|e| panic!("/{name}: {e}"));
        let w = f.width as usize;
        let left_empty = f
            .premultiplied
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .all(|(i, p)| i % w >= w / 2 || p[3] == 0);
        assert!(left_empty, "/{name} drew outside its box");
        assert!(has_ink(f.premultiplied), "/{name} drew nothing in its box");
    }
}

/// `setalpha` sets, so an entry written as a film of its own used to lose the
/// opacity it was placed at: parts of 23 stayed solid (#766). Placed below
/// full opacity it is one picture at that opacity, whatever it sets inside:
/// nothing at 0, and halfway between the ground and the whole at 0.5, so no
/// part shows through another.
#[test]
fn every_entry_and_visualizer_fades_as_one_picture_at_the_callers_opacity() {
    let visualizers = catalog::VISUALIZERS;
    let names = (CATALOG.iter().map(|e| e.0.to_string()))
        .chain(visualizers.iter().map(|e| format!("viz-{}", e.0)));
    let mut wrong = Vec::new();
    for name in names {
        let load = |scene: &str| {
            let src = format!(
                "<< /Size [320 200] /Duration 600 /FPS 10 >> animation
                 /x /{name} component /d /x componentduration def
                 /put {{ /x << /After /hold >> place }} def
                 /scene {{ 0.35 0.5 0.2 setrgbcolor 0 0 width height rectfill {scene} }} def
                 d =="
            );
            let mut m =
                Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("/{name}: {e}"));
            let d: f64 = m.take_output().trim().parse().unwrap();
            (m, d.min(600.0))
        };
        let mut movies = [
            "",
            "put",
            "0 setalpha put currentalpha 0 eq ==",
            "0.5 setalpha put currentalpha 0.5 eq ==",
            "0.5 { put } faded",
        ]
        .map(load);
        let mut painted = false;
        for part in [0.15, 0.5, 0.85] {
            let [bare, whole, none, half, faded] = movies.each_mut().map(|(m, d)| {
                let t = (*d * part * 10.0).round() / 10.0;
                let f = m.render_at(t).unwrap_or_else(|e| panic!("/{name}: {e}"));
                (f.premultiplied.to_vec(), m.take_output())
            });
            let off = |f: &[u8], want: &dyn Fn(usize) -> f64| {
                let apart = |(i, v): (usize, &u8)| (f64::from(*v) - want(i)).abs();
                f.iter().enumerate().map(apart).fold(0.0, f64::max)
            };
            let ground = |i: usize| f64::from(bare.0[i]);
            painted |= off(&whole.0, &ground) > 8.0;
            let solid = off(&none.0, &ground);
            if solid > 0.0 {
                wrong.push(format!("/{name} at {part}: paints at 0, by {solid}"));
            }
            let through = off(&half.0, &|i| (ground(i) + f64::from(whole.0[i])) / 2.0);
            if through > 2.0 {
                wrong.push(format!(
                    "/{name} at {part}: not halfway at 0.5, by {through}"
                ));
            }
            if half.0 != faded.0 {
                wrong.push(format!("/{name} at {part}: not as `faded` has it"));
            }
            if (none.1.trim(), half.1.trim()) != ("true", "true") {
                wrong.push(format!("/{name} at {part}: changes the opacity"));
            }
        }
        assert!(painted, "/{name} draws nothing at all");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_reference_lists_every_entry() {
    let md = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../skills/psanim/references/catalog.md"),
    )
    .unwrap();
    for (name, _) in CATALOG {
        assert!(
            md.contains(&format!("## `/{name}`")),
            "catalog.md does not list /{name}: run scripts/gen_reference.sh"
        );
    }
}

#[test]
fn an_unknown_entry_names_the_ones_there_are() {
    let e = Movie::load(
        "<< /Size [10 10] >> animation /x /nosuch component /scene { } def",
        &Options::default(),
    )
    .err()
    .expect("an error")
    .to_string();
    assert!(e.contains("/spinner"), "{e}");
}

/// An entry with one parameter given from outside, at a quarter of its size.
fn with_param(src: &str, key: &str, value: Param) -> Result<Movie, String> {
    let mut o = Options {
        scale: Scale::Factor(0.25),
        ..Options::default()
    };
    o.params.insert(key.to_string(), value);
    Movie::load(src, &o).map_err(|e| e.to_string())
}

/// Its frame count and middle picture, or its error.
fn middle(src: &str, key: &str, value: Param) -> Result<(u64, Vec<u8>), String> {
    let mut m = with_param(src, key, value)?;
    let n = m.meta().frames;
    let f = m.render_frame(n / 2).map_err(|e| e.to_string())?;
    Ok((n, f.premultiplied.to_vec()))
}

/// A plain number from `--param`, or from a page, is a real (`3.0`), and an
/// index, a count or a number of decimals takes only an integer: such a
/// parameter needs `cvi` in its entry (#867). Each number is tried one above
/// its default too, since a 0 or a -1 often switches the parameter off.
#[test]
fn every_numeric_parameter_takes_the_real_that_param_gives() {
    let mut bad = Vec::new();
    let mut tried = 0;
    for (name, src) in CATALOG {
        let params = Movie::load(src, &Options::default())
            .unwrap_or_else(|e| panic!("/{name}: {e}"))
            .meta()
            .params
            .clone();
        for (key, default) in &params {
            let Ok(d) = default.parse::<f64>() else {
                continue;
            };
            tried += 1;
            if d.fract() != 0.0 {
                if let Err(e) = middle(src, key, Param::parse(default)) {
                    bad.push(format!("/{name} {key}={d}: {e}"));
                }
                continue;
            }
            for v in [d as i64, d as i64 + 1] {
                let real = middle(src, key, Param::parse(&v.to_string()));
                let whole = middle(src, key, Param::Int(v));
                if real != whole || (v == d as i64 && real.is_err()) {
                    let real = real.err().unwrap_or_else(|| "another picture".to_string());
                    bad.push(format!("/{name} {key}={v}: {real}"));
                }
            }
        }
    }
    // Numbers whose default is null, or a name.
    for (name, key, v) in [
        ("automaton", "Rule", 30),
        ("eyes", "Lag", 1),
        ("horizon", "Extent", 50),
        ("horizon", "To", 6),
        ("timeseries", "Decimals", 2),
    ] {
        let (_, src) = CATALOG.iter().find(|(n, _)| *n == name).unwrap();
        let real = middle(src, key, Param::parse(&v.to_string()));
        if real.is_err() || real != middle(src, key, Param::Int(v)) {
            bad.push(format!("/{name} {key}={v}"));
        }
    }
    assert!(tried > 100, "only {tried} numeric parameters found");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn a_fraction_still_counts_where_it_means_something() {
    let src = |name| CATALOG.iter().find(|(n, _)| *n == name).unwrap().1;
    let pipeline = |key, v| middle(src("pipeline"), key, Param::Number(v)).unwrap();
    assert_ne!(pipeline("Value", 1.5), pipeline("Value", 1.0));
    assert_ne!(pipeline("Seconds", 2.5).0, pipeline("Seconds", 2.0).0);
}

// ---- /fire ------------------------------------------------------------------

/// A movie that places one fire instance, over `fill` seconds of it.
fn fire_movie(style: &str, seed: u32, params: &str, duration: u32) -> Movie {
    let src = format!(
        "<< /Size [300 400] /Duration {duration} /FPS 10 /Background [0 0 0] >> animation
         /fire /fire component
         /f /fire << /Seed {seed} /Params << /Style /{style} {params} >> >> instance
         /scene {{ /f << /Box [0 0 300 400] >> place }} def"
    );
    Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("fire {style}: {e}"))
}

fn mean_diff(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(x, y)| f64::from(x.abs_diff(*y)))
        .sum::<f64>()
        / a.len() as f64
}

#[test]
fn fire_loops_exactly_in_both_styles() {
    for style in ["realistic", "stylized"] {
        let mut m = fire_movie(style, 3, "", 9);
        // The entry's period is 4 s: the same moment one loop later is the same picture.
        for t in [0.0, 1.3, 2.9] {
            let a = m.render_at(t).unwrap().premultiplied.to_vec();
            let b = m.render_at(t + 4.0).unwrap().premultiplied.to_vec();
            assert!(
                mean_diff(&a, &b) < 0.05,
                "{style}: t={t} differs from t={} by {}",
                t + 4.0,
                mean_diff(&a, &b)
            );
        }
        // And it moves: half a second apart is not the same picture.
        let a = m.render_at(1.0).unwrap().premultiplied.to_vec();
        let b = m.render_at(1.5).unwrap().premultiplied.to_vec();
        assert!(mean_diff(&a, &b) > 0.3, "{style} does not move");
    }
}

#[test]
fn fire_seeds_flicker_differently() {
    for style in ["realistic", "stylized"] {
        let a = fire_movie(style, 1, "", 4)
            .render_at(1.2)
            .unwrap()
            .premultiplied
            .to_vec();
        let b = fire_movie(style, 2, "", 4)
            .render_at(1.2)
            .unwrap()
            .premultiplied
            .to_vec();
        assert!(mean_diff(&a, &b) > 0.5, "{style}: two seeds look the same");
    }
}

#[test]
fn fire_stays_inside_its_box_at_the_extremes() {
    // Tallest, widest, windiest, in both directions, in the right half of a wide movie;
    // the stylized one also with a thick outline, which adds width.
    for style in ["realistic", "stylized", "stylized /Outline 0.02"] {
        for wind in ["1", "-1"] {
            let src = format!(
                "<< /Size [600 400] /Duration 4 /FPS 10 /Background /transparent >> animation
                 /fire /fire component
                 /f /fire << /Params << /Style /{style} /Height 0.8 /Width 0.8 /Wind {wind}
                    /Intensity 2 /Embers 3 /Smoke 1 >> >> instance
                 /scene {{ /f << /Box [300 0 300 400] >> place }} def"
            );
            let mut m = Movie::load(&src, &Options::default()).unwrap();
            for t in [0.4, 1.7, 3.1] {
                let f = m.render_at(t).unwrap();
                let w = f.width as usize;
                // The glow is light: its faint tail may reach past the box, but nothing solid does.
                assert!(
                    f.premultiplied
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .enumerate()
                        .all(|(i, p)| i % w + 40 >= w / 2 || p[3] < 12),
                    "{style} wind {wind} t={t}: drew outside its box"
                );
                assert!(has_ink(f.premultiplied));
            }
        }
    }
}

#[test]
fn fire_takes_a_colour_of_its_own_and_an_outline() {
    let at = |style: &str, params: &str, t: f64| {
        fire_movie(style, 3, params, 9)
            .render_at(t)
            .unwrap()
            .premultiplied
            .to_vec()
    };
    // /Color makes the ramp: a blue flame is mostly blue.
    let px = at("realistic", "/Color [0.2 0.5 1]", 1.2);
    let (mut blue, mut lit) = (0, 0);
    for p in px.as_chunks::<4>().0 {
        if p[0].max(p[1]).max(p[2]) > 60 {
            lit += 1;
            if p[2] >= p[0] {
                blue += 1;
            }
        }
    }
    assert!(
        lit > 500 && blue * 10 > lit * 9,
        "{blue} of {lit} lit pixels blue"
    );
    // /Outline draws on the stylized look only, and still loops exactly.
    let plain = at("stylized", "", 1.3);
    let outlined = at("stylized", "/Outline 0.012", 1.3);
    assert!(
        mean_diff(&plain, &outlined) > 0.1,
        "the outline drew nothing"
    );
    assert!(
        outlined == at("stylized", "/Outline 0.012", 5.3),
        "the outline does not loop"
    );
    assert!(
        at("realistic", "/Outline 0.012", 1.3) == at("realistic", "", 1.3),
        "the realistic look took an outline"
    );
}

#[test]
fn fire_reaches_a_candle_a_campfire_and_a_torch() {
    let extremes = [
        "/Height 0.26 /Width 0.07 /Intensity 0.45 /Embers 0 /Smoke 0.1",
        "/Height 0.5 /Width 0.8 /Intensity 1.3 /Embers 1.5 /Smoke 0.5",
        "/Height 0.6 /Width 0.3 /Wind 0.55 /Embers 0.8 /Smoke 0.2",
    ];
    let mut lit = Vec::new();
    for params in extremes {
        let mut m = fire_movie("realistic", 5, params, 4);
        let f = m.render_at(1.0).unwrap();
        let n = f
            .premultiplied
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[0] > 128)
            .count();
        assert!(n > 100, "{params}: nearly nothing drawn");
        lit.push(n);
    }
    // A candle is much smaller than a campfire.
    assert!(lit[0] * 3 < lit[1], "{lit:?}");
}

#[test]
fn a_celebrations_bursts_follow_its_bursts_param() {
    // A single shell bursting at 2 s: nothing before it rises, stars after.
    let src = "<< /Size [320 180] /Duration 4 /Background [0 0 0] >> animation
        /fw /fireworks << /Params << /Style /single /Bursts [2] /Message () /Detail () /Sky false >> >> instance
        /scene { /fw << >> place } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let ink = |m: &mut Movie, t: f64| {
        let f = m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
        f.premultiplied
            .chunks(4)
            .filter(|p| p[0] > 40 || p[1] > 40 || p[2] > 40)
            .count()
    };
    let before = ink(&mut m, 0.3);
    let after = ink(&mut m, 2.3);
    assert_eq!(before, 0);
    assert!(after > 200, "{after} lit pixels after the burst");
    // Confetti blasts on its own track too.
    let src = "<< /Size [320 180] /Duration 4 /Background [0 0 0] >> animation
        /cf /confetti << /Params << /Style /burst /Bursts [1.5] /Message () /Detail () /Backdrop /none >> >> instance
        /scene { /cf << >> place } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(ink(&mut m, 1.4), 0);
    assert!(ink(&mut m, 1.8) > 200);
}

/// A movie with one Twiddle placed with these params, and its signals.
fn twiddle(params: &str, csv: Option<&str>) -> Movie {
    let src = format!(
        "<< /Size [200 200] /Duration 12 /FPS 10 /Background [0 0 0] >> animation
         /tw /twiddle << /Params << {params} >> >> instance
         /scene {{ /tw << /After /hold >> place }} def"
    );
    let mut opts = Options::default();
    if let Some(csv) = csv {
        opts.signals = psanim::Signals::from_csv(csv).unwrap();
    }
    Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"))
}

fn frame_at(m: &mut Movie, t: f64) -> Vec<u8> {
    m.render_at(t)
        .unwrap_or_else(|e| panic!("{e}"))
        .premultiplied
        .to_vec()
}

#[test]
fn twiddle_dances_only_to_music_and_sleeps_still_without_it() {
    // To a tempo he moves.
    let mut m = twiddle("", None);
    assert_ne!(frame_at(&mut m, 1.1), frame_at(&mut m, 1.3));
    // With no music he sleeps, and the picture is still.
    for p in ["/Tempo 0", "/State /sleep", "/Beat /beat"] {
        let mut m = twiddle(p, None);
        let a = frame_at(&mut m, 1.0);
        assert_eq!(a, frame_at(&mut m, 2.7), "{p}: asleep should be still");
        assert_eq!(a, frame_at(&mut m, 9.0), "{p}: asleep should be still");
    }
    // When the music stops he settles, then is asleep and still.
    let mut m = twiddle("/Until 4", None);
    assert_ne!(frame_at(&mut m, 3.1), frame_at(&mut m, 3.3));
    assert_eq!(frame_at(&mut m, 6.0), frame_at(&mut m, 9.0));
    // An event track from --signals is a beat too; when it stops, so does he.
    let csv = "t,level,beat!\n0,0.9,x\n0.5,0.5,x\n1,0.9,x\n1.5,0.5,x\n2,0.9,x\n2.5,0.5,x\n";
    let mut m = twiddle("/Beat /beat /Level /level", Some(csv));
    assert_ne!(frame_at(&mut m, 1.1), frame_at(&mut m, 1.3));
    assert_eq!(frame_at(&mut m, 6.0), frame_at(&mut m, 9.0));
}

/// How high Twiddle gets, as the highest painted row (0 is the top) over the
/// frames from `from` to `to` seconds.
fn highest(m: &mut Movie, from: f64, to: f64) -> usize {
    let mut top = 200;
    let mut t = from;
    while t < to {
        let px = frame_at(m, t);
        let row = (0..200)
            .find(|y| (0..200).any(|x| px[(y * 200 + x) * 4 + 1] > 60))
            .unwrap();
        top = top.min(row);
        t += 0.1;
    }
    top
}

#[test]
fn twiddle_range_spreads_a_songs_narrow_level_over_his_steps() {
    // A song's level keeps to a part of the scale: here 0.55 for four
    // seconds, then 0.7. The level falls away between the beats, as music's
    // does.
    let mut csv = String::from("t,level,beat!\n");
    for k in 0..80 {
        let loud = if k < 40 { 0.55 } else { 0.7 };
        let level = if k % 5 < 3 { loud } else { loud - 0.2 };
        let beat = if k % 5 == 0 { "x" } else { "" };
        csv += &format!("{:.1},{level},{beat}\n", k as f64 * 0.1);
    }
    let climb = |params: &str| {
        let mut m = twiddle(
            &format!("/Beat /beat /Level /level {params}"),
            Some(csv.as_str()),
        );
        let quiet = highest(&mut m, 2.0, 3.5);
        let loud = highest(&mut m, 6.0, 7.5);
        (quiet as i64, loud as i64)
    };
    let (quiet, loud) = climb("");
    let (quiet_ranged, loud_ranged) = climb("/Range [0.5 0.7]");
    assert!(loud_ranged < quiet_ranged, "the loud beats hop higher");
    assert!(
        quiet_ranged - loud_ranged > quiet - loud,
        "with /Range the difference is larger: {quiet_ranged} to {loud_ranged}, \
         against {quiet} to {loud}"
    );
    // A /Range he cannot use is an error that says what it should be.
    for bad in ["[0.7 0.5]", "[0.5 0.5]", "[0.5]", "0.5", "[/a 1]"] {
        let mut m = twiddle(
            &format!("/Beat /beat /Level /level /Range {bad}"),
            Some(csv.as_str()),
        );
        let e = m.render_at(0.5).map(|_| ()).expect_err(bad).to_string();
        assert!(e.contains("/Range is [low high]"), "{bad}: {e}");
    }
    // A step keeps the loudness its beat had: what the level does later in
    // the beat changes nothing.
    let dips =
        "t,level,beat!\n0,0.9,x\n0.2,0.9,\n0.3,0.1,\n0.5,0.9,x\n0.7,0.9,\n0.8,0.1,\n1,0.9,x\n";
    let flat = dips.replace(",0.1,", ",0.9,");
    let mut a = twiddle("/Beat /beat /Level /level", Some(dips));
    let mut b = twiddle("/Beat /beat /Level /level", Some(&flat));
    assert_eq!(frame_at(&mut a, 0.9), frame_at(&mut b, 0.9));
}

#[test]
fn twiddle_listening_to_the_audio_feed_dances_while_there_is_sound() {
    // The visualizers' fixture: music to 22 s, 24 dB down to 28 s, silence
    // to 34 s, then music again.
    let csv = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../widgets/visualizers/fixture/music.csv"
    ))
    .unwrap();
    let src = "<< /Size [200 200] /Duration 38 /FPS 10 /Background [0 0 0] >> animation
         /tw /twiddle << /Params << /Beat /audio /Level /audio.level >> >> instance
         /scene { /tw << >> place } def";
    let opts = Options {
        signals: psanim::Signals::from_csv(&csv).unwrap(),
        ..Options::default()
    };
    let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(frame_at(&mut m, 10.0), frame_at(&mut m, 10.2));
    // Softly, below the beat level, he still dances.
    assert_ne!(frame_at(&mut m, 25.0), frame_at(&mut m, 25.3));
    // In the silence he is asleep, and the picture is still.
    let asleep = frame_at(&mut m, 30.5);
    assert_eq!(asleep, frame_at(&mut m, 33.5));
    assert_ne!(asleep, frame_at(&mut m, 25.0));
    // And the music wakes him.
    assert_ne!(frame_at(&mut m, 36.0), frame_at(&mut m, 36.2));
}

#[test]
fn twiddle_listening_keeps_dancing_to_sound_that_has_no_beat() {
    // A steady sound and no onset at all: he steps on his own, never frozen.
    let mut csv = String::from("t,audio.level\n");
    for k in 0..=120 {
        csv += &format!("{:.2},0.5\n", k as f64 * 0.05);
    }
    let src = "<< /Size [200 200] /Duration 6 /FPS 10 /Background [0 0 0] >> animation
         /tw /twiddle << /Params << /Beat /audio /Level /audio.level >> >> instance
         /scene { /tw << >> place } def";
    let opts = Options {
        signals: psanim::Signals::from_csv(&csv).unwrap(),
        ..Options::default()
    };
    let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("{e}"));
    for t in [2.0, 4.0, 5.0] {
        assert_ne!(
            frame_at(&mut m, t),
            frame_at(&mut m, t + 0.3),
            "frozen at {t}"
        );
    }
}

#[test]
fn twiddle_on_a_splash_waves_but_never_hops() {
    let mut m = twiddle("/State /wave", None);
    // His feet stay on the ground: the lowest painted row never changes.
    let lowest = |px: &[u8]| {
        (0..200)
            .rev()
            .find(|y| (0..200).any(|x| px[(y * 200 + x) * 4 + 1] > 20))
            .unwrap()
    };
    let first = frame_at(&mut m, 0.0);
    let mut moved = false;
    for k in 1..20 {
        let f = frame_at(&mut m, k as f64 * 0.23);
        assert_eq!(lowest(&f), lowest(&first), "he hopped on a splash");
        moved |= f != first;
    }
    assert!(moved, "on a splash he still waves and blinks");
}

#[test]
fn there_is_only_one_twiddle() {
    let src = "<< /Size [200 100] /Duration 1 >> animation
        /a /twiddle component
        /scene { /a << /Box [0 0 100 100] >> place /a << /Box [100 0 100 100] >> place } def";
    let mut m = Movie::load(src, &Options::default()).unwrap();
    let e = m
        .render_at(0.5)
        .map(|_| ())
        .expect_err("two Twiddles")
        .to_string();
    assert!(e.contains("only one Twiddle"), "{e}");
}

/// One catalog entry placed alone in a 800x300 movie with these params,
/// drawn at `t`.
fn entry_at(entry: &str, params: &str, t: f64) -> Vec<u8> {
    entry_sized(entry, "800 300", params, t)
}

fn entry_sized(entry: &str, size: &str, params: &str, t: f64) -> Vec<u8> {
    let src = format!(
        "<< /Size [{size}] /Duration 30 /FPS 10 >> animation
         /x /{entry} << /Params << {params} >> >> instance
         /scene {{ /x << /After /hold >> place }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    m.render_at(t)
        .unwrap_or_else(|e| panic!("{e}"))
        .premultiplied
        .to_vec()
}

#[test]
fn a_splitflap_board_settles_to_the_same_picture_however_it_got_there() {
    // Shown from the start, and flipped there from blank: once the last flap has
    // landed (and bounced) the two boards are the same picture.
    let direct = entry_at("splitflap", "/States [ [ 0 [ (HELLO 42) (OK) ] ] ]", 0.0);
    let flipped = entry_at("splitflap", "/States [ [ 1 [ (HELLO 42) (OK) ] ] ]", 29.0);
    assert!(
        direct == flipped,
        "a settled board differs from a fresh one"
    );
    // Mid-flip it is something else, and before its first state it is blank.
    let mid = entry_at("splitflap", "/States [ [ 1 [ (HELLO 42) (OK) ] ] ]", 1.5);
    let blank = entry_at("splitflap", "/States [ [ 1 [ (HELLO 42) (OK) ] ] ]", 0.5);
    assert!(mid != direct && mid != blank && blank != direct);
}

#[test]
fn a_splitflap_cell_flips_forward_through_its_drum_only() {
    // 'A' to 'B' is one flap; 'B' to 'A' goes all the way round, so a moment
    // after both start, the second is still turning while the first has landed.
    let params = |a: &str, b: &str| {
        format!("/States [ [ 0 [ ({a}) ] ] [ 1 [ ({b}) ] ] ] /Scatter 0 /Rate 10")
    };
    let one = entry_at("splitflap", &params("A", "B"), 1.45);
    let one_done = entry_at("splitflap", &params("A", "B"), 5.0);
    let far = entry_at("splitflap", &params("B", "A"), 1.45);
    let far_done = entry_at("splitflap", &params("B", "A"), 5.0);
    assert!(one == one_done, "one flap should have landed by 0.45 s");
    assert!(
        far != far_done,
        "a full lap of the drum is still turning at 0.45 s"
    );
}

#[test]
fn an_odometer_carries_only_as_the_wheels_below_roll_past_nine() {
    // Four wheels, no commas: the movie is the entry's own 200x88.
    let at = |v: &str, t: f64| {
        let p = format!("/From {v} /To {v} /Digits 4 /Commas false /Over 1");
        entry_sized("odometer", "200 88", &p, t)
    };
    // The thousands wheel is the first wheel's columns, x = 14..54.
    let thousands = |px: &[u8]| -> Vec<u8> {
        (0..88)
            .flat_map(|y| px[(y * 200 + 14) * 4..(y * 200 + 54) * 4].to_vec())
            .collect()
    };
    let rest = thousands(&at("1998", 0.0));
    assert!(
        rest == thousands(&at("1998.5", 0.0)),
        "the thousands wheel moved before the carry"
    );
    assert!(
        rest != thousands(&at("1999.5", 0.0)),
        "the thousands wheel did not start to carry"
    );
    assert!(at("1999", 0.0) != at("2000", 0.0));
    // A number counted to settles to the same picture as one set there.
    let p = "/From 0 /To 1234 /Digits 4 /Commas false /Over 2";
    assert!(entry_sized("odometer", "200 88", p, 29.0) == at("1234", 0.0));
}

#[test]
fn a_fast_odometer_wheel_is_blurred_and_a_still_one_crisp() {
    // Four wheels at 200x88; the brightest red in wheel k's columns (k from the left).
    let brightest = |px: &[u8], k: usize| -> u8 {
        let x0 = 14 + k * 44;
        (0..88)
            .flat_map(|y| (x0..x0 + 40).map(move |x| (y * 200 + x) * 4))
            .map(|i| px[i])
            .max()
            .unwrap()
    };
    // 300 a second at 10 frames a second: the units wheel turns 30 digits a frame.
    let p = "/From 0 /To 300 /Start 0 /Over 1 /Ease /linear /Digits 4 /Commas false";
    let moving = entry_sized("odometer", "200 88", p, 0.55);
    let still = entry_sized(
        "odometer",
        "200 88",
        "/From 7 /To 7 /Digits 4 /Commas false",
        0.55,
    );
    // A digit in front is drawn in full ink; averaged over its turn no pixel is.
    assert!(brightest(&still, 3) > 230, "{}", brightest(&still, 3));
    assert!(brightest(&moving, 3) < 200, "{}", brightest(&moving, 3));
    // The thousands wheel does not turn below 1000: crisp, as when still.
    assert!(brightest(&moving, 0) > 230, "{}", brightest(&moving, 0));
}

#[test]
fn an_odometer_wrapping_past_its_capacity_turns_forward() {
    // 9500 to 10500 on four wheels: at 0.5 s the frame's turn runs from about
    // 9966.7 to 10000, which the wheels show as 9966.7 to 0 (it rendered with a
    // rangecheck when both ends were wrapped together without a safe digit index).
    let p = "/From 9500 /To 10500 /Start 0 /Over 1 /Ease /linear /Digits 4 /Commas false";
    let before = entry_sized("odometer", "200 88", p, 0.45);
    let wrap = entry_sized("odometer", "200 88", p, 0.5);
    assert!(before != wrap);
}

// ---- /ledmatrix ----------------------------------------------------------------

/// A raw LED movie of a grid, as the host's parameters would give it.
fn raw_led(cols: u32, rows: u32, extra: &[(&str, psanim::Param)]) -> Movie {
    let mut o = Options::default();
    for (k, v) in [("Raw", 1.0), ("Cols", cols as f64), ("Rows", rows as f64)] {
        o.params.insert(k.into(), psanim::Param::Number(v));
    }
    for (k, v) in extra {
        o.params.insert((*k).into(), v.clone());
    }
    Movie::load(psanim::catalog::source("ledmatrix").unwrap(), &o).unwrap()
}

/// The picture of a raw LED movie at `t` as rows of '#' (lit) and '.'.
fn led_rows(cols: u32, rows: u32, extra: &[(&str, psanim::Param)], t: f64) -> Vec<String> {
    let mut m = raw_led(cols, rows, extra);
    let f = m.render_at(t).unwrap();
    let w = cols as usize;
    (0..rows as usize)
        .map(|y| {
            (0..w)
                .map(|x| {
                    if f.premultiplied[(y * w + x) * 4] > 0 {
                        '#'
                    } else {
                        '.'
                    }
                })
                .collect()
        })
        .collect()
}

fn text(s: &str) -> psanim::Param {
    psanim::Param::Text(s.into())
}

#[test]
fn a_raw_led_movie_is_the_grid_itself() {
    let src = psanim::catalog::source("ledmatrix").unwrap();
    let mut o = Options::default();
    for (k, v) in [("Raw", 1.0), ("Cols", 65.0), ("Rows", 5.0)] {
        o.params.insert(k.into(), psanim::Param::Number(v));
    }
    let mut m = Movie::load(src, &o).unwrap();
    assert_eq!((m.meta().width, m.meta().height), (65, 5));
    let f = m.render_at(0.3).unwrap();
    assert_eq!((f.width, f.height), (65, 5));
    // One canvas unit an LED: pure on or off, one colour, nothing in between.
    let colours: std::collections::BTreeSet<[u8; 4]> = f
        .premultiplied
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0], p[1], p[2], p[3]])
        .collect();
    assert!(
        colours.len() <= 2,
        "raw frames hold more than on and off: {colours:?}"
    );
    assert!(colours.iter().all(|c| c[3] == 255));
}

#[test]
fn the_pixel_font_sets_text_exactly() {
    let still = |t: &str, rows: u32| {
        led_rows(
            7,
            rows,
            &[("Text", text(t)), ("Effect", text("static"))],
            0.1,
        )
    };
    assert_eq!(
        still("A", 7),
        [
            ".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"
        ]
        .map(|r| format!(".{r}."))
    );
    // /Font /Diode7 sets it in PSCat's LED face: its A has the crossbar a row lower.
    let diode = led_rows(
        7,
        7,
        &[
            ("Text", text("A")),
            ("Effect", text("static")),
            ("Font", text(face("diode7"))),
        ],
        0.1,
    );
    assert_eq!(
        diode,
        [
            ".###.", "#...#", "#...#", "#...#", "#####", "#...#", "#...#"
        ]
        .map(|r| format!(".{r}."))
    );
    // Five rows use the lower font; lower case falls back to capitals there.
    assert_eq!(still("a", 5), still("A", 5));
    assert!(still("a", 5).iter().any(|r| r.contains('#')));
}

#[test]
fn the_five_row_font_has_lower_case_when_asked() {
    // The table in the entry: 26 letters, each 5 rows, none ragged.
    let src = psanim::catalog::source("ledmatrix").unwrap();
    let table = src
        .split("/.lower5 [")
        .nth(1)
        .and_then(|t| t.split("] def").next())
        .expect("the lower case table");
    let mut letters = Vec::new();
    for line in table.lines().filter(|l| l.trim_start().starts_with("[ (")) {
        let strings: Vec<&str> = line
            .split('(')
            .skip(1)
            .map(|p| p.split(')').next().unwrap())
            .collect();
        let rows = &strings[1..];
        assert_eq!(rows.len(), 5, "{line}");
        assert!(
            rows.iter().all(|r| r.len() == rows[0].len()),
            "ragged: {line}"
        );
        assert!(
            rows.iter().all(|r| r.chars().all(|c| c == '.' || c == '#')),
            "{line}"
        );
        letters.push(strings[0].to_string());
    }
    let want: Vec<String> = ('a'..='z').map(String::from).collect();
    assert_eq!(letters, want);
    // Set on the grid: each lower case letter is its own picture, not its capital's.
    let still = |t: &str, lower: bool| {
        let mut extra = vec![("Text", text(t)), ("Effect", text("static"))];
        if lower {
            extra.push(("Lower", psanim::Param::Number(1.0)));
        }
        led_rows(7, 5, &extra, 0.1)
    };
    let mut seen = std::collections::BTreeSet::new();
    for c in 'a'..='z' {
        let lo = still(&c.to_string(), true);
        assert!(
            lo != still(&c.to_ascii_uppercase().to_string(), true),
            "{c} is its capital"
        );
        assert!(lo.iter().any(|r| r.contains('#')), "{c} is blank");
        assert!(seen.insert(lo), "{c} looks like another letter");
    }
    assert_eq!(
        still("a", true),
        ["....", ".##.", "...#", "#.##", ".###"].map(|r| format!(".{r}.."))
    );
    // a c e o s are a row taller than the x-height; o is closed, not c; c is not e.
    assert_eq!(
        still("o", true),
        ["....", ".##.", "#..#", "#..#", ".##."].map(|r| format!(".{r}.."))
    );
    assert_eq!(
        still("c", true),
        ["...", ".##", "#..", "#..", ".##"].map(|r| format!("..{r}.."))
    );
    // Capitals and the 7-row font are as they were.
    assert_eq!(still("A", true), still("A", false));
    let tall = |lower: bool| {
        let mut extra = vec![("Text", text("ag")), ("Effect", text("static"))];
        if lower {
            extra.push(("Lower", psanim::Param::Number(1.0)));
        }
        led_rows(14, 7, &extra, 0.1)
    };
    assert_eq!(tall(true), tall(false));
}

#[test]
fn a_held_message_wider_than_the_grid_pans_across_it_when_asked() {
    let wide = "WIDER THAN IT";
    let movie = |overflow: &str| {
        raw_led(
            12,
            5,
            &[
                ("Text", text(wide)),
                ("Effect", text("static")),
                ("Overflow", text(overflow)),
                ("Speed", psanim::Param::Number(20.0)),
            ],
        )
    };
    let picture = |m: &mut Movie, t: f64| m.render_at(t).unwrap().premultiplied.to_vec();
    let (mut clip, mut pan) = (movie("clip"), movie("scroll"));
    // It starts where /clip does, and holds there a moment.
    assert!(picture(&mut pan, 0.1) == picture(&mut clip, 0.1));
    assert!(picture(&mut pan, 0.5) == picture(&mut clip, 0.1));
    // Its hold is long enough to pan the whole width at /Speed, with a pause at each end.
    let font = |t: &str| led_rows(80, 5, &[("Text", text(t)), ("Effect", text("static"))], 0.1);
    let width = font(wide)
        .iter()
        .map(|r| r.trim_end_matches('.').len())
        .max()
        .unwrap()
        - font(wide)
            .iter()
            .map(|r| r.len() - r.trim_start_matches('.').len())
            .min()
            .unwrap();
    let hold = (width as f64 - 12.0) / 20.0 + 1.2;
    let dur = pan.meta().duration;
    assert!(
        (dur - (hold + 0.4)).abs() < 1e-9,
        "duration {dur}, hold {hold}"
    );
    // At the end of the hold it shows the message's last columns, its end at the grid's right edge.
    let end = led_rows(
        12,
        5,
        &[
            ("Text", text(wide)),
            ("Effect", text("static")),
            ("Overflow", text("scroll")),
            ("Speed", psanim::Param::Number(20.0)),
        ],
        hold - 0.1,
    );
    assert!(end.iter().any(|r| r.ends_with('#')), "{end:?}");
    assert!(
        end != led_rows(
            12,
            5,
            &[("Text", text(wide)), ("Effect", text("static"))],
            0.1
        )
    );
    // And the loop closes exactly.
    assert!(picture(&mut pan, 0.0) == picture(&mut pan, dur));
    // A message that fits does not move.
    let fits = |o: &str, t: f64| {
        led_rows(
            12,
            5,
            &[
                ("Text", text("HI")),
                ("Effect", text("static")),
                ("Overflow", text(o)),
            ],
            t,
        )
    };
    assert_eq!(fits("scroll", 1.5), fits("clip", 1.5));
}

#[test]
fn a_marquee_is_a_seamless_loop_of_the_texts_own_length() {
    let mut m = raw_led(20, 7, &[("Text", text("HI THERE"))]);
    assert!(m.meta().looping);
    let dur = m.meta().duration;
    let first = m.render_at(0.0).unwrap().premultiplied.to_vec();
    let again = m.render_at(dur).unwrap().premultiplied.to_vec();
    let mid = m.render_at(dur / 2.0).unwrap().premultiplied.to_vec();
    assert!(
        first == again,
        "the marquee does not come back to where it began"
    );
    assert!(first != mid);
}

#[test]
fn a_repeating_message_list_closes_its_loop_exactly() {
    // /Items repeat by default: the movie is exactly one round long, so the
    // frame after the last is the first. (A list cannot come in through the
    // command line, so the entry's own default is replaced in its source.)
    let src = psanim::catalog::source("ledmatrix").unwrap().replace(
        "/Items null param",
        "/Items [ [ (AB) /fade 1 ] [ (CD) /static 0.95 ] ] param",
    );
    let mut o = Options::default();
    for (k, v) in [("Raw", 1.0), ("Cols", 14.0), ("Rows", 7.0)] {
        o.params.insert(k.into(), psanim::Param::Number(v));
    }
    let mut m = Movie::load(&src, &o).unwrap();
    assert!(m.meta().looping);
    let dur = m.meta().duration;
    // The round is 4.11 s, not a tenth: rounded up to 4.2 the last frames would
    // replay the start of the next round and the loop would stutter.
    assert!((dur - 4.11).abs() < 1e-9, "duration {dur}");
    let first = m.render_at(0.0).unwrap().premultiplied.to_vec();
    let again = m.render_at(dur).unwrap().premultiplied.to_vec();
    assert!(first == again, "the message list does not close its loop");
}

#[test]
fn messages_follow_one_another_and_effects_settle_to_the_plain_text() {
    let items = |fx: &str| {
        // A list needs a real array, which only a component's /Params can carry.
        format!("/Items [ [ (AB) /{fx} 1 ] [ (CD) /static 1 ] ] /Between 0.5 /Repeat false")
    };
    let picture = |fx: &str, t: f64| -> Vec<u8> {
        entry_sized(
            "ledmatrix",
            "14 7",
            &format!("/Raw true /Grid [14 7] {}", items(fx)),
            t,
        )
    };
    let plain = |t: &str| {
        entry_sized(
            "ledmatrix",
            "14 7",
            &format!("/Raw true /Grid [14 7] /Text ({t}) /Effect /static"),
            0.1,
        )
    };
    let dark = [0u8, 0, 0, 255].repeat(14 * 7);
    assert!(picture("static", 0.5) == plain("AB"));
    assert!(picture("static", 1.2) == dark, "not dark between messages");
    assert!(picture("static", 1.8) == plain("CD"));
    // Every effect begins as something else, and ends (after its entry) as the text.
    for fx in ["drop", "wipe", "sparkle", "flash", "fade"] {
        assert!(
            picture(fx, 0.1) != plain("AB"),
            "/{fx} begins as the plain text"
        );
        assert!(
            picture(fx, 1.3) == plain("AB"),
            "/{fx} did not settle to the text"
        );
    }
}

#[test]
fn a_cell_procedure_draws_a_pattern_on_the_grid() {
    // A checkerboard: lit where column + row is odd.
    let px = entry_sized(
        "ledmatrix",
        "4 3",
        "/Raw true /Grid [4 3] /Text () /Cell { add 2 mod }",
        0.1,
    );
    let rows: Vec<String> = (0..3)
        .map(|y| {
            (0..4)
                .map(|x| if px[(y * 4 + x) * 4] > 0 { '#' } else { '.' })
                .collect()
        })
        .collect();
    // Row 0 is the top; lit where col + row is odd.
    assert_eq!(rows, [".#.#", "#.#.", ".#.#"]);
}

/// Every glyph in the pkpixel library is the right height and a rectangle, and
/// the 5 and 7 row fonts have every printable character (the 9-row table only
/// replaces the descenders of the 7-row one).
#[test]
fn the_pixel_font_is_complete_and_regular() {
    let src = psanim::LIBRARIES
        .iter()
        .find(|l| l.0 == "pkpixel")
        .expect("the library")
        .1;
    let mut fonts: std::collections::BTreeMap<usize, std::collections::BTreeSet<u8>> =
        Default::default();
    let mut height = 0;
    for line in src.lines() {
        if line.starts_with("/.pxglyphs") {
            height = match &line[10..11] {
                "7" => 7,
                "5" => 5,
                _ => 9,
            };
            continue;
        }
        let Some(rest) = line.strip_prefix("  [ (") else {
            continue;
        };
        if height == 0 {
            continue;
        }
        // Strings of the line: a backslash escapes the next character.
        let mut strings = Vec::new();
        let mut cur = String::new();
        let mut open = true;
        let mut esc = false;
        let mut bytes_key: Option<u8> = None;
        for ch in rest.chars() {
            if open {
                if esc {
                    esc = false;
                    if ch.is_ascii_digit() {
                        cur.push(ch);
                        continue;
                    }
                    cur.push(ch);
                } else if ch == '\\' {
                    esc = true;
                } else if ch == ')' {
                    strings.push(std::mem::take(&mut cur));
                    open = false;
                } else {
                    cur.push(ch);
                }
            } else if ch == '(' {
                open = true;
            }
        }
        let key = &strings[0];
        let rows = &strings[1..];
        let code = if key.len() == 3 && key.chars().all(|c| c.is_ascii_digit()) {
            u8::from_str_radix(key, 8).unwrap()
        } else {
            assert_eq!(key.len(), 1, "glyph key {key:?}");
            key.as_bytes()[0]
        };
        bytes_key.replace(code);
        assert_eq!(rows.len(), height, "glyph {key:?} has {} rows", rows.len());
        assert!(
            rows.iter().all(|r| r.len() == rows[0].len()),
            "glyph {key:?} is ragged"
        );
        assert!(
            rows.iter().all(|r| r.chars().all(|c| c == '.' || c == '#')),
            "glyph {key:?}"
        );
        assert!(
            fonts.entry(height).or_default().insert(code),
            "glyph {key:?} twice"
        );
    }
    for c in 32u8..=126 {
        assert!(
            fonts[&7].contains(&c),
            "the 7-row font lacks {:?}",
            c as char
        );
        if !c.is_ascii_lowercase() {
            assert!(
                fonts[&5].contains(&c),
                "the 5-row font lacks {:?}",
                c as char
            );
        }
    }
    assert!(
        fonts[&7].contains(&176) && fonts[&5].contains(&176),
        "no degree sign"
    );
    assert!(
        fonts[&9].is_subset(&fonts[&7]),
        "a 9-row glyph with no 7-row one to replace"
    );
}

// --- chat ------------------------------------------------------------------

fn chat_duration(params: &str) -> f64 {
    let src = format!(
        "<< /Size [40 80] /Duration 1 >> animation
         /x /chat << /Params << {params} >> >> instance
         /scene {{ /x componentduration = }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    m.take_output();
    m.render_at(0.0).unwrap();
    m.take_output().trim().parse().unwrap()
}

#[test]
fn chat_length_follows_the_script_and_the_pace() {
    // explicit time: arrives at 2, then rests for the hold
    let at = chat_duration("/Script [ [ /them (hi) << /At 2 /Typing 1 >> ] ] /Hold 1");
    assert!((at - 3.0).abs() < 1e-9, "{at}");
    // typing time follows the length of the message ...
    let short = chat_duration("/Script [ [ /them (ok) ] ] /Hold 0");
    let long = chat_duration(
        "/Script [ [ /them (this one goes on for quite a while, with plenty to say about it) ] ] /Hold 0",
    );
    assert!(long > short + 1.0, "{short} {long}");
    // ... and is overridden, and /Pace speeds up the default but not the override
    let fixed = chat_duration(
        "/Script [ [ /them (this one goes on and on and on and on) << /Typing 0.5 >> ] ] /Hold 0 /Lead 0",
    );
    assert!((fixed - 0.5).abs() < 1e-9, "{fixed}");
    let slow =
        chat_duration("/Script [ [ /them (a fairly long message to be typed) ] ] /Hold 0 /Pace 1");
    let quick =
        chat_duration("/Script [ [ /them (a fairly long message to be typed) ] ] /Hold 0 /Pace 2");
    assert!(quick < slow, "{quick} {slow}");
    // a numeric third element is the pause before the next one starts typing
    let a = chat_duration("/Script [ [ /them (hi) ] [ /me (yo) 0.5 ] ] /Hold 0");
    let b = chat_duration("/Script [ [ /them (hi) ] [ /me (yo) 3.5 ] ] /Hold 0");
    assert!((b - a - 3.0).abs() < 1e-9, "{a} {b}");
}

fn chat_frame(params: &str, t: f64) -> Vec<u8> {
    let src = format!(
        "<< /Size [200 400] /Duration 20 /FPS 10 /Background [0 0 0] >> animation
         /x /chat << /Params << {params} >> >> instance
         /scene {{ /x << >> place }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    m.render_at(t).unwrap().premultiplied.to_vec()
}

#[test]
fn chat_shows_typing_then_the_message_then_a_reaction() {
    let plain = "/Script [ [ /them (see you at eight :party:) << /At 3 /Typing 1.5 >> ] ] /Hold 4";
    let reacted = "/Script [ [ /them (see you at eight :party:) << /At 3 /Typing 1.5 /React /heart /ReactAt 1 >> ] ] /Hold 4";
    let before = chat_frame(plain, 0.2);
    let dots = chat_frame(plain, 2.0);
    let arrived = chat_frame(plain, 3.8);
    assert_ne!(before, dots, "the typing indicator did not appear");
    assert_ne!(dots, arrived, "the message did not arrive");
    // nothing more happens to a plain message once it has arrived ...
    assert_eq!(chat_frame(plain, 3.8), chat_frame(plain, 5.5));
    // ... but a reaction (arrived 3 + 1, popped by 4.5) appears on the bubble
    assert_eq!(chat_frame(reacted, 3.6), chat_frame(reacted, 3.8));
    assert_ne!(chat_frame(reacted, 3.8), chat_frame(reacted, 5.5));
}

#[test]
fn chat_scrolls_to_keep_the_newest_message_in_view() {
    // twelve messages cannot fit: the first must have gone by the end, and the frame
    // just before an arrival differs from the frame just after it everywhere it scrolls.
    let msgs: String = (0..12)
        .map(|i| {
            format!(
                "[ {} (message number {i} with a few words) << /At {} /Typing 0.5 >> ]",
                if i % 2 == 0 { "/them" } else { "/me" },
                2 + i * 2
            )
        })
        .collect();
    let p = format!("/Script [ {msgs} ] /Hold 2 /Frame false /Header false /Composer false");
    let start = chat_frame(&p, 2.6);
    let end = chat_frame(&p, 27.0);
    // the bubble at the top of the list is a "them" bubble at first; at the end the
    // top rows hold later messages, so the two frames differ at the top
    let w = 200 * 4;
    let top = |f: &[u8]| f[w * 20..w * 60].to_vec();
    assert_ne!(top(&start), top(&end));
    // smooth: a run of frames across one arrival changes a little at a time
    let mut prev = chat_frame(&p, 21.0);
    let mut biggest = 0usize;
    for k in 1..=20 {
        let f = chat_frame(&p, 21.0 + k as f64 * 0.05);
        let d = f.iter().zip(&prev).filter(|(a, b)| a != b).count();
        biggest = biggest.max(d);
        prev = f;
    }
    assert!(
        biggest < 200 * 400 * 4 / 2,
        "a jump: {biggest} bytes changed in one frame"
    );
}

#[test]
fn chat_themes_restyle_and_a_dictionary_overrides_one_colour() {
    let s = "/Script [ [ /me (hello) << /At 1 /Typing 0.5 >> ] ] /Hold 1";
    let light = chat_frame(&format!("{s} /Theme /light"), 3.0);
    let dark = chat_frame(&format!("{s} /Theme /dark"), 3.0);
    let custom = chat_frame(&format!("{s} /Theme << /me [1 0 0] >>"), 3.0);
    assert_ne!(light, dark);
    assert_ne!(light, custom);
}

#[test]
fn chat_sets_its_messages_in_the_font_it_is_given() {
    let s = "/Script [ [ /them (hello there) << /At 1 /Typing 0.5 >> ] [ /me (a longer reply to wrap) << /At 2.5 /Typing 1 >> ] ] /Hold 1";
    let helv = chat_frame(&format!("{s} /Font /Helvetica"), 3.0);
    assert!(helv == chat_frame(s, 3.0), "Helvetica is the default");
    assert!(helv != chat_frame(&format!("{s} /Font /Times-Roman"), 3.0));
    // a name given as text is the same font; the field being typed in takes it too
    assert!(
        chat_frame(&format!("{s} /Font (Times-Roman)"), 2.2)
            == chat_frame(&format!("{s} /Font /Times-Roman"), 2.2)
    );
    assert!(chat_frame(s, 2.2) != chat_frame(&format!("{s} /Font /Times-Roman"), 2.2));
}

#[test]
fn chat_group_names_its_people_and_waits_for_each_to_read() {
    // the same two messages as a two-person chat and as a group: the group adds a
    // name and an initial, so it looks different
    let two = "/Script [ [ /them (hi all) << /At 1 /Typing 0.5 >> ] [ /me (hey) << /At 2 /Typing 0.5 >> ] ] /Hold 1";
    let group = "/Script [ [ /ana (hi all) << /At 1 /Typing 0.5 >> ] [ /me (hey) << /At 2 /Typing 0.5 >> ] ] /Hold 1";
    assert!(chat_frame(two, 3.0) != chat_frame(group, 3.0));
    // /People names a /them sender too, and turns the group look on
    assert!(chat_frame(two, 3.0) != chat_frame(&format!("{two} /People << /them (Ana) >>"), 3.0));
    assert!(
        chat_frame(&format!("{group} /People << /ana (Ana) >>"), 3.0)
            != chat_frame(&format!("{group} /People << /ana (Zed) >>"), 3.0)
    );
    // each person reads at the time given; the film lasts until the last of them
    let reads = |r: &str| {
        chat_duration(&format!(
            "/Script [ [ /ana (hi) << /At 1 /Typing 0.5 >> ] [ /ben (yo) << /At 2 /Typing 0.5 >> ] \
             [ /me (hey) << /At 3 /Typing 0.5 /Read {r} >> ] ] /Hold 0"
        ))
    };
    assert!((reads("<< /ana 1 /ben 4 >>") - 7.8).abs() < 1e-9);
    assert!((reads("<< /ana 1 /ben 2 >>") - 5.8).abs() < 1e-9);
    assert!((reads("1") - 4.8).abs() < 1e-9);
    // /me in /People is not one of the readers
    let me_named = chat_duration(
        "/Script [ [ /ana (hi) << /At 1 /Typing 0.5 >> ] [ /me (hey) << /At 2 /Typing 0.5 /Read << /ana 1 >> >> ] ] \
         /Hold 0 /People << /ana (Ana) /me (Me) >>",
    );
    assert!((me_named - 3.8).abs() < 1e-9, "{me_named}");
    // the second reader's initial appears after the first's
    let p = "/Script [ [ /ana (hi) << /At 1 /Typing 0.5 >> ] [ /ben (yo) << /At 2 /Typing 0.5 >> ] \
             [ /me (hey) << /At 3 /Typing 0.5 /Read << /ana 1 /ben 4 >> >> ] ] /Hold 1";
    let one = chat_frame(p, 5.0);
    assert!(one != chat_frame(p, 3.9), "the first reader");
    assert!(one != chat_frame(p, 7.6), "the second reader");
}

#[test]
fn chat_edits_and_deletes_a_message_after_it_arrives() {
    let plain = "/Script [ [ /them (see you at eight) << /At 1 /Typing 0.5 >> ] ] /Hold 5";
    let edited = "/Script [ [ /them (see you at eight) << /At 1 /Typing 0.5 /Edit (see you at nine instead) /EditAt 2 >> ] ] /Hold 5";
    let deleted =
        "/Script [ [ /them (see you at eight) << /At 1 /Typing 0.5 /Delete 2 >> ] ] /Hold 5";
    // as sent, all three look the same; later the edit and the deletion show
    assert!(chat_frame(plain, 2.0) == chat_frame(edited, 2.0));
    assert!(chat_frame(plain, 2.0) == chat_frame(deleted, 2.0));
    let late_e = chat_frame(edited, 4.0);
    let late_d = chat_frame(deleted, 4.0);
    assert!(late_e != chat_frame(plain, 4.0));
    assert!(late_d != chat_frame(plain, 4.0));
    assert!(late_e != late_d);
    // the film waits for them: arrives at 1, changes at 3, and 0.8 to settle
    assert!((chat_duration(&edited.replace("/Hold 5", "/Hold 0")) - 3.8).abs() < 1e-9);
    assert!((chat_duration(&deleted.replace("/Hold 5", "/Hold 0")) - 3.8).abs() < 1e-9);
}

#[test]
fn chat_shows_a_photo_card() {
    let text = "/Script [ [ /them (the view) << /At 1 /Typing 0.5 >> ] ] /Hold 5";
    let photo = "/Script [ [ /them (the view) << /At 1 /Typing 0.5 /Image true >> ] ] /Hold 5";
    let bare = "/Script [ [ /them () << /At 1 /Typing 0.5 /Image true >> ] ] /Hold 5";
    let f = chat_frame(photo, 3.0);
    assert!(f != chat_frame(text, 3.0));
    assert!(f != chat_frame(bare, 3.0));
    let off = text.replace("/Typing 0.5", "/Typing 0.5 /Image false");
    assert!(chat_frame(text, 3.0) == chat_frame(&off, 3.0));
}

#[test]
fn chat_grows_my_message_in_whole_with_no_flash_of_its_tail() {
    // Sent at 2 with no dots before it (no typing, no composer): a tenth of a second later it has barely
    // begun, so nothing of it is drawn in its full blue yet (it once was a thin
    // line with a full-size tail); settled, it is a whole bubble.
    let p = "/Script [ [ /me (on my way) << /At 2 /Typing 0 >> ] ] /Hold 3 /Composer false /Header false";
    let blue = |f: &[u8]| {
        f.as_chunks::<4>()
            .0
            .iter()
            .filter(|p| p[2] > 200 && p[0] < 90)
            .count()
    };
    assert_eq!(blue(&chat_frame(p, 2.1)), 0);
    let settled = blue(&chat_frame(p, 3.0));
    assert!(settled > 500, "{settled}");
}

#[test]
fn chat_header_says_typing_only_once_the_dots_show() {
    // The dots start at 2: for the first frames they are too small to see, and the
    // header still says "online"; a little later it says typing.
    let p = "/Script [ [ /them (see you there) << /At 3 /Typing 1 >> ] ] /Hold 1";
    let header = |t: f64| chat_frame(p, t)[29 * 200 * 4..61 * 200 * 4].to_vec();
    assert!(header(1.9) == header(2.07), "typing before the dots show");
    assert!(header(1.9) != header(2.3), "no typing while the dots show");
}

#[test]
fn chat_words_fit_their_bubble_as_it_widens_into_the_message() {
    // A long message's dots widen into it from 3: at no moment are its words cut
    // off at the bubble's edge. The bubble's right edge stays clear of ink.
    let p = "/Script [ [ /them (a long message that fills the width of a bubble) << /At 3 /Typing 1 >> ] ] \
             /Hold 2 /Frame false /Header false /Composer false";
    for k in 0..12 {
        let t = 3.0 + k as f64 * 0.04;
        let f = chat_frame(p, t);
        let px = f.as_chunks::<4>().0;
        // in each row, the bubble's last pixel against the last of its ink
        for y in 0..400 {
            let row = &px[y * 200..(y + 1) * 200];
            let bubble = row
                .iter()
                .rposition(|p| (226..=238).contains(&p[0]) && p[2] > p[0]);
            let ink = row
                .iter()
                .rposition(|p| p[0] < 200 && p[1] < 200 && p[2] < 200);
            if let (Some(b), Some(i)) = (bubble, ink) {
                assert!(
                    i + 3 <= b,
                    "t {t}: ink at x {i}, the bubble ends at {b} (row {y})"
                );
            }
        }
    }
}

#[test]
fn chat_bubbles_fade_under_the_header_as_the_list_scrolls() {
    // Twelve messages scroll up under the header. The row just under its edge
    // (y 32 of 400: with no phone around it, the list starts 64 of 800 units
    // down) is all but the background, never a bubble cut off there.
    let msgs: String = (0..12)
        .map(|i| {
            format!(
                "[ {} (message number {i} with a few words) << /At {} /Typing 0.5 >> ]",
                if i % 2 == 0 { "/them" } else { "/me" },
                2 + i * 2
            )
        })
        .collect();
    let p = format!("/Script [ {msgs} ] /Hold 2 /Frame false /Composer false");
    let mut darkest = 255;
    for k in 0..60 {
        let f = chat_frame(&p, 12.0 + k as f64 * 0.25);
        let row = &f.as_chunks::<4>().0[32 * 200..33 * 200];
        darkest = row
            .iter()
            .map(|p| p[0].min(p[1]).min(p[2]))
            .min()
            .unwrap()
            .min(darkest);
    }
    assert!(darkest > 215, "a bubble at the header's edge: {darkest}");
}

#[test]
fn chat_header_names_a_typist_until_their_dots_turn_into_the_message() {
    // Ana's message arrives at 2, the moment Ben starts typing. Her dots take a
    // moment to fade into it, and the header names her until they have.
    let p = "/Script [ [ /ana (ramen tonight?) << /At 2 /Typing 1 >> ] \
             [ /ben (in) << /At 4 /Typing 2 >> ] ] /Hold 1";
    // the header's rows, in the 200 x 400 frame
    let header = |t: f64| chat_frame(p, t)[29 * 200 * 4..61 * 200 * 4].to_vec();
    assert!(header(1.5) == header(2.1), "Ana, while her dots fade");
    assert!(header(2.1) != header(2.4), "then Ben");
}

#[test]
fn signal_entries_take_the_signal_name_as_text_and_value_entries_need_no_labels() {
    // As --param or the browser gives it: text, not a name.
    for entry in ["counter", "gauge", "stat"] {
        let mut opts = Options::default();
        opts.params
            .insert("Signal".into(), psanim::Param::Text("cpu".into()));
        opts.signals.set("cpu", 42.0);
        let src = psanim::catalog::source(entry).unwrap();
        let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("/{entry}: {e}"));
        m.render_at(1.0)
            .unwrap_or_else(|e| panic!("/{entry} with Signal=(cpu): {e}"));
    }
    // /Values alone, no /Signals and no /Labels.
    for entry in ["status", "timeseries"] {
        let src = format!(
            "<< /Size [400 300] /Duration 2 /FPS 10 >> animation
             /x /{entry} << /Params << /Values [[1 2 3] [3 2 1]] >> >> instance
             /scene {{ /x << >> place }} def"
        );
        let mut m = Movie::load(&src, &Options::default())
            .unwrap_or_else(|e| panic!("/{entry} with /Values only: {e}"));
        m.render_at(0.5).unwrap();
    }
}

#[test]
fn alignpath_refuses_an_outline_too_long_to_compare() {
    let mut m = Movie::load(
        "<< /Size [64 48] /Duration 1 /FPS 10 >> animation
         /big [ 0 1 9999 { dup } for ] def
         /scene { big big alignpath pop } def",
        &Options::default(),
    )
    .unwrap();
    let e = m.render_at(0.0).unwrap_err().to_string();
    assert!(e.contains("at most"), "{e}");
}

#[test]
fn theme_given_as_text_selects_the_theme() {
    for entry in [
        "stat",
        "gauge",
        "status",
        "counter",
        "horizon",
        "timeseries",
        "dashboard",
        "titlecard",
    ] {
        let mut opts = Options::default();
        opts.params
            .insert("Theme".into(), psanim::Param::Text("paper".into()));
        let src = psanim::catalog::source(entry).unwrap();
        let mut m =
            Movie::load(src, &opts).unwrap_or_else(|e| panic!("/{entry} Theme=(paper): {e}"));
        m.render_at(0.5).unwrap();
    }
}

// ---- /timeseries --------------------------------------------------------------

/// The numbers up the left of a /timeseries, as written, bottom first, with
/// each one's box.
fn y_labels(params: &[(&str, &str)], signal: Option<f64>) -> Vec<(String, [f64; 4])> {
    let mut opts = Options::default();
    for (k, v) in params {
        opts.params
            .insert((*k).into(), psanim::Param::literal(v).unwrap());
    }
    if let Some(v) = signal {
        opts.params
            .insert("Signals".into(), psanim::Param::literal("[/load]").unwrap());
        opts.signals.set("load", v);
    }
    let src = catalog::source("timeseries").unwrap();
    let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("{params:?}: {e}"));
    m.set_text_check(true);
    m.render_at(5.0)
        .unwrap_or_else(|e| panic!("{params:?}: {e}"));
    m.frame_text()
        .into_iter()
        .filter(|t| t.text.starts_with(|c: char| c.is_ascii_digit()))
        .map(|t| (t.text, t.bbox))
        .collect()
}

#[test]
fn a_time_series_axis_has_the_decimals_its_ticks_need_unless_told() {
    let read = |params: &[(&str, &str)]| {
        let labels: Vec<String> = y_labels(params, None).into_iter().map(|l| l.0).collect();
        labels.join(" ")
    };
    assert_eq!(read(&[("Range", "[0 1]")]), "0 0.2 0.4 0.6 0.8 1");
    assert_eq!(read(&[("Range", "[0 4]")]), "0 1 2 3 4");
    assert_eq!(
        read(&[("Range", "[0 1]"), ("Unit", "( s)")]),
        "0 s 0.2 s 0.4 s 0.6 s 0.8 s 1 s"
    );
    // A number that is given is kept.
    assert_eq!(
        read(&[("Range", "[0 1]"), ("Decimals", "0")]),
        "0 0 0 1 1 1"
    );
    assert_eq!(
        read(&[("Range", "[0 4]"), ("Decimals", "1")]),
        "0.0 1.0 2.0 3.0 4.0"
    );
}

#[test]
fn a_time_series_makes_room_for_its_decimals_without_a_jump() {
    // A steady signal: the range is 0 to 1.15 times it. The labels end where
    // the plot begins, so their right edge is the plot's place.
    let mut before: Option<(f64, f64)> = None;
    let (mut fractions, mut whole) = (0, 0);
    for k in 0..=160 {
        let v = 1.0 + 0.05 * f64::from(k);
        let labels = y_labels(&[], Some(v));
        for (text, bbox) in &labels {
            assert!(bbox[0] > 4.0, "{v}: {text} runs off the card: {bbox:?}");
        }
        let right = labels[0].1[2];
        if labels.iter().any(|l| l.0.contains('.')) {
            fractions += 1;
        } else {
            whole += 1;
        }
        // (At 9.5 the top of the range is 10, which is one digit more.)
        let top = v * 1.15;
        if let Some((r, t)) = before.filter(|(_, t)| (*t < 9.5) == (top < 9.5)) {
            assert!((right - r).abs() < 8.0, "{t} to {top}: {r} to {right}");
        }
        before = Some((right, top));
    }
    assert!(fractions > 10 && whole > 10, "{fractions} {whole}");
    // Nor where 8e-7 gives way to 0.000001, which is twice as wide, nor at
    // any later number that comes in at the top. In steps this fine a glide
    // moves by a fraction of a unit, a jump by a digit's width.
    for (from, by) in [(8.6e-7, 2e-10), (1e-6, 1e-9), (0.24, 3e-4), (2.5, 2e-3)] {
        let mut before: Option<f64> = None;
        for k in 0..=100 {
            let v = from + by * f64::from(k);
            let right = y_labels(&[("Least", "0")], Some(v))[0].1[2];
            if let Some(r) = before {
                assert!((right - r).abs() < 1.0, "{v}: {r} to {right}");
            }
            before = Some(right);
        }
    }
}

#[test]
fn a_time_series_that_runs_down_has_the_margin_of_one_that_runs_up() {
    for (up, down) in [("[0 1]", "[1 0]"), ("[0 1e-6]", "[1e-6 0]")] {
        let right = |range: &str| {
            let labels = y_labels(&[("Range", range)], None);
            labels.iter().map(|l| l.1[2]).fold(0.0, f64::max)
        };
        let (u, d) = (right(up), right(down));
        assert!((u - d).abs() < 1.0, "{up}: {u}, {down}: {d}");
    }
}

// ---- /terminal ----------------------------------------------------------------

#[test]
fn a_terminal_switches_off_at_the_end_when_asked() {
    let base = "/Session [ [/type (ls)] [/out (ok)] ] /Bezel false /Grain 0 /Hold 0.5";
    let movie = |extra: &str| {
        let src = format!(
            "/t /terminal << /Seed 1 /Params << {base} {extra} >> >> instance
             /d /t componentduration def
             << /Size [480 360] /Duration d /FPS 10 /Background [0 0 0] >> animation
             /scene {{ /t << /Box [0 0 480 360] >> place }} def"
        );
        Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
    };
    let mut on = movie("");
    let mut off = movie("/PowerOff 1.2");
    let (d_on, d_off) = (on.meta().duration, off.meta().duration);
    assert!((d_off - d_on - 1.2).abs() < 1e-9, "{d_on} then {d_off}");
    // Up to the hold's end it is the same picture; at the very end the screen is dark.
    let brightest = |px: &[u8]| px.as_chunks::<4>().0.iter().map(|p| p[1]).max().unwrap();
    let held = on.render_at(d_on - 0.05).unwrap().premultiplied.to_vec();
    assert!(held == off.render_at(d_on - 0.05).unwrap().premultiplied.to_vec());
    assert!(brightest(&held) > 120, "the held screen shows no text");
    let last = off.render_at(d_off).unwrap().premultiplied.to_vec();
    assert!(
        brightest(&last) < 20,
        "the last frame is not dark: {}",
        brightest(&last)
    );
    // Halfway through it is a bright line across the middle, and dark above it.
    let mid = off.render_at(d_on + 0.75).unwrap();
    let row = |y: usize| &mid.premultiplied[y * 480 * 4..(y + 1) * 480 * 4];
    assert!(brightest(row(180)) > 150 && brightest(row(90)) < 20);
}

// ---- /crawl -------------------------------------------------------------------

#[test]
fn a_crawl_can_end_as_its_last_line_reaches_the_fade() {
    let at = |end: &str, t: f64| {
        let src = format!(
            "<< /Size [320 180] /Duration 40 /FPS 10 /Background [0 0 0] >> animation
             /c /crawl << /Params << /Stars 0 /End {end} >> >> instance
             /scene {{ /c << /Box [0 0 320 180] >> place }} def"
        );
        let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
        m.render_at(t).unwrap().premultiplied.to_vec()
    };
    let lit = |px: &[u8]| px.as_chunks::<4>().0.iter().filter(|p| p[0] > 60).count();
    // Fitted to the fade, the last lines are still there to read as the entry ends;
    // fitted to the vanishing (the default), they are gone.
    assert!(lit(&at("/fade", 39.9)) > 100, "{}", lit(&at("/fade", 39.9)));
    assert!(lit(&at("/gone", 39.9)) < 5, "{}", lit(&at("/gone", 39.9)));
    // A name it does not know is the default.
    assert!(at("/bogus", 20.0) == at("/gone", 20.0));
    assert!(at("/fade", 20.0) != at("/gone", 20.0));
}

// ---- /automaton -------------------------------------------------------------

fn automaton(params: &str) -> Movie {
    automaton_seeded(1, params)
}

fn automaton_seeded(seed: u32, params: &str) -> Movie {
    let src = format!(
        "<< /Size [320 200] /Duration 6 /FPS 10 /Background [0 0 0] >> animation
         /a /automaton << /Seed {seed} /Params << {params} >> >> instance
         /scene {{ /a << /Box [0 0 320 200] >> place }} def"
    );
    Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn automaton_is_the_same_film_in_any_order() {
    let params = "/Pattern /rpentomino /Grid [80 50] /Edge /open /Rate 40 /Pitch 4";
    let mut seq = automaton(params);
    let mut late = None;
    for k in 0..=50 {
        let f = seq.render_at(f64::from(k) * 0.1).unwrap();
        if k == 50 {
            late = Some(f.premultiplied.to_vec());
        }
    }
    let mut cold = automaton(params);
    let at5 = cold.render_at(5.0).unwrap().premultiplied.to_vec();
    assert_eq!(
        late.unwrap(),
        at5,
        "seeking to 5 s gives the frame playing to it gives"
    );
    let back = cold.render_at(1.0).unwrap().premultiplied.to_vec();
    let fresh = automaton(params)
        .render_at(1.0)
        .unwrap()
        .premultiplied
        .to_vec();
    assert_eq!(back, fresh, "and seeking back gives the same again");
}

#[test]
fn automaton_pattern_and_seed_change_the_film() {
    let a = automaton("").render_at(2.0).unwrap().premultiplied.to_vec();
    let b = automaton_seeded(2, "")
        .render_at(2.0)
        .unwrap()
        .premultiplied
        .to_vec();
    assert_ne!(a, b, "two seeds, two soups");
    let gun = automaton("/Pattern /gun")
        .render_at(2.0)
        .unwrap()
        .premultiplied
        .to_vec();
    assert_ne!(a, gun);
}

#[test]
fn automaton_clock_replaces_the_rate() {
    let rate = automaton("/Pattern /acorn /Rate 6")
        .render_at(2.5)
        .unwrap()
        .premultiplied
        .to_vec();
    let clock = automaton("/Pattern /acorn /Clock { 6 mul }")
        .render_at(2.5)
        .unwrap()
        .premultiplied
        .to_vec();
    assert_eq!(rate, clock, "a /Clock of 6 t is a /Rate of 6");
    let held = automaton("/Pattern /acorn /Clock { pop 4 }")
        .render_at(2.5)
        .unwrap()
        .premultiplied
        .to_vec();
    assert_ne!(rate, held);
}

#[test]
fn automaton_with_no_ground_shows_what_is_behind_it() {
    // A blue movie behind a placed automaton with /Ground /none: the square look
    // must paint only the cells, so most of its box is still blue.
    let src = "<< /Size [400 300] /Duration 2 /FPS 10 /Background [0 0 1] >> animation
         /a /automaton << /Params << /Ground /none /Pattern /gun /Grid [50 30] >> >> instance
         /scene { /a << /Box [0 0 400 300] >> place } def";
    let mut m = Movie::load(src, &Options::default()).unwrap();
    let f = m.render_at(1.0).unwrap();
    let px = f.premultiplied;
    let blue = px
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[2] > 200 && p[0] < 40 && p[1] < 40)
        .count();
    let total = px.len() / 4;
    assert!(
        blue * 10 > total * 8,
        "only {blue} of {total} pixels show the blue behind"
    );
    assert!(blue < total, "and the cells are drawn");
}

#[test]
fn automaton_history_covers_a_clock_that_runs_backward() {
    // An elementary rule under a clock that starts at generation 200 and runs back
    // to 0 must show generation 190 at 1 s: the same picture as a forward clock
    // shows when it reaches 190.
    let movie = |clock: &str, t: f64| {
        let src = format!(
            "<< /Size [384 240] /Duration 20 /FPS 10 /Background [0 0 0] >> animation
             /a /automaton << /Params << /Rule 30 /Pitch 4 /Length 20 /Clock {{ {clock} }} >> >> instance
             /scene {{ /a << /Box [0 0 384 240] >> place }} def"
        );
        Movie::load(&src, &Options::default())
            .unwrap()
            .render_at(t)
            .unwrap()
            .premultiplied
            .to_vec()
    };
    let back = movie("20 exch sub 10 mul", 1.0);
    let fwd = movie("10 mul", 19.0);
    assert_eq!(back, fwd, "generation 190 either way");
}

#[test]
fn a_crawl_facing_the_viewer_scrolls_straight_up_and_away() {
    // /Tilt 0 is documented as facing the viewer: no vanishing point, the
    // text rises and leaves by the top, and the entry still lasts 40 s.
    let src = "<< /Size [320 180] /Duration 40 /FPS 10 /Background [0 0 0] >> animation
        /c /crawl << /Params << /Tilt 0 /Stars 0 /Sky /none >> >> instance
        /scene { /c << >> place } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let mut lit = |t: f64| {
        let f = m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
        f.premultiplied.chunks(4).filter(|p| p[0] > 40).count()
    };
    assert_eq!(lit(0.0), 0, "starts below the frame");
    assert!(lit(10.0) > 100, "in view on the way up");
    assert_eq!(lit(39.9), 0, "gone by the end");
}

#[test]
fn fireworks_with_no_bursts_shows_its_message_from_the_start() {
    let src = "<< /Size [320 180] /Duration 4 /Background [0 0 0] >> animation
        /fw /fireworks << /Params << /Bursts [] /Sky false >> >> instance
        /scene { /fw << >> place } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let f = m.render_at(2.0).unwrap_or_else(|e| panic!("{e}"));
    assert!(has_ink(f.premultiplied), "the message is up");
    // And with no message either, it is an empty picture, not an error.
    let src = src.replace("/Sky false", "/Sky false /Message () /Detail ()");
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    m.render_at(2.0).unwrap_or_else(|e| panic!("{e}"));
}

/// One frame of catalog entry `entry` run on its own, with host params.
fn hosted_frame(entry: &str, params: &[(&str, psanim::Param)], t: f64) -> Result<Vec<u8>, String> {
    // Capped, so a word that loops for ever (an entry's own /scene) fails
    // instead of hanging the test.
    let mut o = Options {
        budget: psanim::Budget::untrusted(),
        ..Options::default()
    };
    for (k, v) in params {
        o.params.insert((*k).into(), v.clone());
    }
    let mut m = Movie::load(catalog::source(entry).unwrap(), &o).map_err(|e| e.to_string())?;
    m.render_at(t)
        .map(|f| f.premultiplied.to_vec())
        .map_err(|e| e.to_string())
}

/// A host's /Style picks one of the entry's own styles and nothing else
/// (#253): a name it does not know, even one that is a word in scope (an
/// operator, a prelude word, one of the entry's own procedures), draws the
/// default style and is never run.
#[test]
fn a_style_param_names_a_known_style_and_never_runs_another_word() {
    use psanim::Param;
    // entry, its other params, the time drawn, the words given as /Style
    type Case<'a> = (&'a str, &'a [(&'a str, Param)], f64, &'a [&'a str]);
    let cases: [Case; 3] = [
        (
            "fire",
            &[],
            1.3,
            &["quit", "animation", "scene", "smoke", "halo", "realistic "],
        ),
        (
            "spinner",
            &[],
            0.5,
            &["quit", "animation", "scene", "answer", "ph"],
        ),
        // The spinner that fades into its answer runs the style a second way.
        (
            "spinner",
            &[
                ("Resolve", Param::Number(0.6)),
                ("Result", Param::Name("fail".into())),
            ],
            0.7,
            &["quit", "animation", "scene", "answer", "ph"],
        ),
    ];
    let mut wrong = Vec::new();
    for (entry, base, t, hostile) in cases {
        let want = hosted_frame(entry, base, t).unwrap();
        assert!(has_ink(&want), "/{entry} draws its default style");
        for word in hostile {
            for v in [Param::Name((*word).into()), Param::Text((*word).into())] {
                let mut p = base.to_vec();
                p.push(("Style", v.clone()));
                match hosted_frame(entry, &p, t) {
                    Ok(got) if got == want => {}
                    Ok(_) => wrong.push(format!("/{entry} /Style {v:?}: not the default style")),
                    Err(e) => wrong.push(format!("/{entry} /Style {v:?}: {e}")),
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

// ---- /dancers -------------------------------------------------------------------

/// A movie with the backing dancers placed with these params, and its signals.
fn dancers(params: &str, csv: Option<&str>) -> Movie {
    let src = format!(
        "<< /Size [420 200] /Duration 12 /FPS 10 /Background [0 0 0] >> animation
         /d /dancers << /Params << /Pets [/kitty /frog /chick] {params} >> >> instance
         /scene {{ /d << /After /hold >> place }} def"
    );
    let mut opts = Options::default();
    if let Some(csv) = csv {
        opts.signals = psanim::Signals::from_csv(csv).unwrap();
    }
    Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn dancers_dance_only_to_music_and_sleep_still_without_it() {
    let mut m = dancers("", None);
    assert_ne!(frame_at(&mut m, 1.1), frame_at(&mut m, 1.3));
    for p in ["/Tempo 0", "/Beat /beat", "/Beat (beat)", "/From 20"] {
        let mut m = dancers(p, None);
        let a = frame_at(&mut m, 1.0);
        assert_eq!(a, frame_at(&mut m, 2.7), "{p}: asleep should be still");
        assert_eq!(a, frame_at(&mut m, 9.0), "{p}: asleep should be still");
    }
    // When the music stops they settle, then are asleep and still.
    let mut m = dancers("/Until 4", None);
    assert_ne!(frame_at(&mut m, 3.1), frame_at(&mut m, 3.3));
    assert_eq!(frame_at(&mut m, 6.0), frame_at(&mut m, 9.0));
    // An event track is a beat too.
    let csv = "t,level,beat!\n0,0.9,x\n0.5,0.5,x\n1,0.9,x\n1.5,0.5,x\n2,0.9,x\n2.5,0.5,x\n";
    let mut m = dancers("/Beat /beat /Level /level", Some(csv));
    assert_ne!(frame_at(&mut m, 1.1), frame_at(&mut m, 1.3));
    assert_eq!(frame_at(&mut m, 6.0), frame_at(&mut m, 9.0));
    // An event track says only when its last event was, so its pets step
    // together whatever /Ripple says.
    let mut r = dancers("/Beat /beat /Level /level /Ripple 0.07", Some(csv));
    for t in [1.02, 1.3, 2.05, 4.0] {
        assert_eq!(frame_at(&mut m, t), frame_at(&mut r, t), "at {t}");
    }
    // A ripple puts each pet a little after the one on its left.
    assert_ne!(
        frame_at(&mut dancers("", None), 1.1),
        frame_at(&mut dancers("/Ripple 0.07", None), 1.1)
    );
}

/// The right half of a frame, as rows of pixels.
fn right_half(f: &[u8], width: usize) -> Vec<u8> {
    f.chunks(width * 4)
        .flat_map(|row| row[width * 2..].to_vec())
        .collect()
}

#[test]
fn a_rippling_dancer_waits_for_its_own_first_beat() {
    // Two pets, the second 2 s behind the first: it is asleep and still
    // until its first beat arrives at 2 s, then dances.
    let mut m = dancers("/Pets [/frog /bear] /Ripple 2", None);
    let w = m.meta().pixel_width as usize;
    let half = |m: &mut Movie, t| right_half(&frame_at(m, t), w);
    let asleep = half(&mut m, 0.6);
    assert_eq!(asleep, half(&mut m, 1.2), "asleep before its first beat");
    assert_eq!(asleep, half(&mut m, 1.9), "asleep before its first beat");
    assert_ne!(half(&mut m, 3.1), half(&mut m, 3.3), "dancing after it");
}

#[test]
fn dancers_are_the_pets_named_one_slot_each() {
    let width = |pets: psanim::Param| {
        let mut o = Options::default();
        o.params.insert("Pets".into(), pets);
        Movie::load(catalog::source("dancers").unwrap(), &o)
            .unwrap_or_else(|e| panic!("{e}"))
            .meta()
            .width
    };
    use psanim::Param::{Array, Name, Text};
    assert_eq!(width(Array(vec![Name("frog".into())])), 140);
    // Text is a name; a name not in the troupe, or anything else, is left out.
    let mixed = Array(vec![
        Text("kitty".into()),
        Name("quit".into()),
        Name("bear".into()),
    ]);
    assert_eq!(width(mixed), 280);
    // Nobody named: the frog alone.
    assert_eq!(width(Array(vec![])), 140);
    assert_eq!(width(Name("scene".into())), 140);
}

#[test]
fn dancers_and_twiddle_dance_to_one_beat_together() {
    let src = "<< /Size [600 200] /Duration 6 /FPS 10 /Background [0 0 0] >> animation
         /beat << /Tempo 120 /Until 3 >> def
         /tw /twiddle << /Params beat >> instance
         /d /dancers << /Params beat >> instance
         /scene { /tw << /Box [0 0 200 200] /After /hold >> place
                  /d << /Box [200 0 400 100] /After /hold >> place } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_ne!(frame_at(&mut m, 1.1), frame_at(&mut m, 1.3));
    assert_eq!(frame_at(&mut m, 5.0), frame_at(&mut m, 5.9));
}

// ---- /dashboard -----------------------------------------------------------------

fn dashboard(params: &str) -> Result<Movie, String> {
    let src = format!(
        "<< /Size [800 400] /Duration 12 /FPS 10 /Background /transparent >> animation
         /w /dashboard << /Params << /Width 800 /Height 400 {params} >> >> instance
         /scene {{ /w << /After /hold >> place }} def"
    );
    Movie::load(&src, &Options::default()).map_err(|e| e.to_string())
}

/// Whether the part [x0, x1) x [y0, y1) of a frame (pixels, from the top
/// left) has ink.
fn ink_in(f: &psanim::Frame, x0: usize, x1: usize, y0: usize, y1: usize) -> bool {
    let w = f.width as usize;
    f.premultiplied
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .any(|(i, p)| (x0..x1).contains(&(i % w)) && (y0..y1).contains(&(i / w)) && p[3] > 0)
}

#[test]
fn a_dashboard_puts_a_panel_in_each_cell_and_nothing_in_a_spare_one() {
    let mut m = dashboard(
        "/Ground false /Cols 2 /Panels [ [/stat << >>] [/gauge << >>] [(status) << >>] ]",
    )
    .unwrap();
    let f = m.render_at(2.0).unwrap();
    // cells 0, 1, 2 hold a panel, the fourth (bottom right) is empty
    assert!(ink_in(&f, 40, 360, 40, 160), "top left");
    assert!(ink_in(&f, 440, 760, 40, 160), "top right");
    assert!(ink_in(&f, 40, 360, 240, 360), "bottom left");
    assert!(!ink_in(&f, 420, 800, 210, 400), "the spare cell");
    // a panel is made the shape of its cell: no bars, so the card reaches
    // across the cell's whole width (16 margin, 12 gap)
    assert!(ink_in(&f, 18, 24, 100, 110), "the card fills its cell");
    assert!(ink_in(&f, 380, 386, 100, 110), "the card fills its cell");
}

#[test]
fn a_dashboard_panel_names_a_component_and_runs_nothing() {
    for name in ["(quit)", "/quit", "/scene"] {
        let e = dashboard(&format!("/Panels [ [{name} << >>] ]"))
            .err()
            .unwrap_or_else(|| panic!("{name}: no error"));
        assert!(e.contains("no component named"), "{name}: {e}");
    }
}

#[test]
fn a_dashboard_passes_its_theme_to_panels_that_name_none() {
    let frame = |params: &str| {
        let mut m = dashboard(params).unwrap();
        frame_at(&mut m, 2.0)
    };
    let p = "/Ground false /Panels [ [/stat << >>] ]";
    let paper = frame(&format!("{p} /Theme (paper)"));
    assert_ne!(frame(p), paper);
    assert_eq!(
        paper,
        frame("/Ground false /Panels [ [/stat << /Theme /paper >>] ] /Theme /paper")
    );
}

#[test]
fn dancers_listening_sleep_in_silence_so_a_live_host_can_too() {
    let csv = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../widgets/visualizers/fixture/music.csv"),
    )
    .unwrap();
    for ripple in [0.0, 0.07] {
        let mut o = Options {
            signals: psanim::Signals::from_csv(&csv).unwrap(),
            ..Options::default()
        };
        o.params
            .insert("Beat".into(), psanim::Param::Name("audio".into()));
        o.params
            .insert("Ripple".into(), psanim::Param::Number(ripple));
        let mut m =
            Movie::load(catalog::source("dancers").unwrap(), &o).unwrap_or_else(|e| panic!("{e}"));
        // the fixture is silent from 28 s to 34 s
        m.render_at(10.0).unwrap();
        assert!(!m.unchanged_at(10.1), "/Ripple {ripple}: dancing");
        m.render_at(32.0).unwrap();
        assert!(m.unchanged_at(33.0), "/Ripple {ripple}: asleep and still");
    }
}

// ---- /titlecard -----------------------------------------------------------------

fn titlecard_at(params: &[(&str, psanim::Param)], t: f64) -> Vec<u8> {
    hosted_frame("titlecard", params, t).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_titlecard_arrives_line_by_line_then_holds_still() {
    assert!(!has_ink(&titlecard_at(&[], 0.1)), "nothing before /Start");
    let held = titlecard_at(&[], 2.0);
    assert!(has_ink(&held));
    assert_ne!(titlecard_at(&[], 0.5), held, "still arriving at 0.5 s");
    assert_eq!(titlecard_at(&[], 3.9), held, "held");
    // /Out takes it away again
    use psanim::Param::Number;
    let out = [("Out", Number(3.0))];
    assert_eq!(titlecard_at(&out, 2.0), held);
    assert!(!has_ink(&titlecard_at(&out, 3.5)), "gone after /Out");
}

#[test]
fn a_titlecard_takes_only_the_tones_and_entrances_it_knows() {
    use psanim::Param::{Name, Text};
    let want = titlecard_at(&[], 2.0);
    for word in ["quit", "scene", "tc-line", "fg"] {
        for v in [Name(word.into()), Text(word.into())] {
            for key in ["Tone", "Enter", "Align"] {
                assert_eq!(
                    titlecard_at(&[(key, v.clone())], 2.0),
                    want,
                    "/{key} {v:?} is the default"
                );
            }
        }
    }
    // a tone it knows changes the rule and the kicker
    assert_ne!(titlecard_at(&[("Tone", Text("bad".into()))], 2.0), want);
}

/// What a film prints with `==` in its setup, line by line.
fn setup_prints(body: &str) -> Vec<String> {
    let mut m = Movie::load(
        &format!("<< /Size [64 64] >> animation\n{body}\n/scene {{ }} def"),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{body}: {e}"));
    m.take_output().lines().map(str::to_string).collect()
}

#[test]
fn every_published_value_is_documented_and_every_documented_one_is_published() {
    let mut some = 0;
    for (name, src) in CATALOG {
        // The error lists what an instance does publish.
        let e = Movie::load(
            &format!(
                "<< /Size [64 64] >> animation /x /{name} component /x /- componentvalue /scene {{ }} def"
            ),
            &Options::default(),
        )
        .err()
        .map(|e| e.to_string())
        .unwrap_or_else(|| panic!("/{name} publishes /-"));
        let published: Vec<String> = e
            .split_once("/x publishes no /-: it publishes ")
            .unwrap_or_else(|| panic!("/{name}: {e}"))
            .1
            .lines()
            .next()
            .unwrap()
            .split_whitespace()
            .filter_map(|w| w.strip_prefix('/').map(str::to_string))
            .filter(|_| !e.contains("it publishes nothing"))
            .collect();
        let notes = catalog::publish_notes(src);
        assert_eq!(
            published,
            notes.keys().cloned().collect::<Vec<_>>(),
            "/{name}: each value of /Publish << has a line and a comment of its own"
        );
        assert!(notes.values().all(|n| !n.is_empty()), "/{name}: {notes:?}");
        some += published.len();
    }
    assert!(some >= 7, "{some}");
}

#[test]
fn the_celebrations_publish_their_bursts() {
    assert_eq!(
        setup_prints(
            "/a /fireworks component /a /Bursts componentvalue ==
             /b /fireworks << /Params << /Bursts [0.5 2] >> >> instance /b /Bursts componentvalue ==
             /c /confetti component /c /Bursts componentvalue ==
             /d /confetti << /Params << /Style /rain >> >> instance /d /Bursts componentvalue =="
        ),
        [
            "[0.8 1.45 2.05 2.7 3.25 3.8]",
            "[0.5 2]",
            "[0.25 1.7]",
            "[]"
        ]
    );
}

#[test]
fn chat_publishes_when_each_message_arrives() {
    assert_eq!(
        setup_prints(
            "/a /chat << /Params << /Script [ [/them (hi) << /At 2 >>] [/me (yo) << /At 3.5 >>] ] >> >> instance
             /a /Arrivals componentvalue =="
        ),
        ["[2 3.5]"]
    );
}

#[test]
fn a_terminal_publishes_its_marks_and_a_plan_that_answers_as_the_screen_does() {
    let out = setup_prints(
        "/s [ [/type (ls)] [/mark /ran] [/out (a\\nb)] [/mark /done] ] def
         /a /terminal << /Seed 4 /Params << /Session s /Prompt ($ ) >> >> instance
         /p /a /Plan componentvalue def /m /a /Marks componentvalue def
         p /ran planmark m /ran get eq == p /done planmark m /done get eq ==
         m /ran get 0 gt == m /done get m /ran get gt ==
         p planlength 1.5 add /a componentduration eq ==
         p m /done get 6 20 screenat pop pop ==
         % the plan is what a host would have made with the same seed and options
         p /Events get s 4 << /Prompt ($ ) /Typos 0.03 /Tail 0.4 >> sessionplan /Events get
         2 copy length exch length eq == 0 exch { 2 index 2 index get ne { (differs) == } if 1 add } forall",
    );
    assert_eq!(&out[..5], ["true"; 5], "{out:?}");
    assert!(out[5].starts_with("[($ ls) (a) (b)"), "{out:?}");
    assert_eq!(&out[6..], ["true"], "{out:?}");
    // Any mark that names a moment does (`/1` reads as a number), and text
    // past ASCII comes through the copy as it was.
    let out = setup_prints(
        "/a /terminal << /Params << /Prompt (> ) /Session [
             [/type (é→)] [/mark /1] [/out (señal)] [/mark /día]
         ] >> >> instance
         /p /a /Plan componentvalue def /m /a /Marks componentvalue def
         p /1 planmark m /1 get eq == p /día planmark m /día get eq ==
         p 1000 6 20 screenat pop pop dup 0 get (> é→) eq == 1 get (señal) eq ==
         /b /terminal << /Params << /Plan p >> >> instance /b /Marks componentvalue /1 get m /1 get eq ==",
    );
    assert_eq!(out, ["true"; 5]);
}
