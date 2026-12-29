//! pkink's stroke scheduler: a plan of strokes painted over time onto a
//! persistent canvas. What it promises: the last frame is the board
//! painted in one go, at any output rate; no stroke vanishes or fades for
//! a frame on its way from the overlay to the kept canvas; seeking gives
//! the same frames as playing; errors name the stroke and the field.

use psanim::{Movie, Options, Param};

/// Five translucent strokes on a light ground, every kind, in a plan that
/// overlaps: stroke 0 starts first and ends last, stroke 2 ends exactly on
/// a step's time (1.8 s, step 54 at 30), the soak's passes land between
/// other strokes' ends. Strokes 5 and 6 end off a step (0.61 s, kept on
/// step 19 at 0.633 s; 0.835 s, kept on step 26 at 0.867 s), so an output
/// frame at --fps 24 or 60 (0.625, 0.617) and at 25 (0.84) falls after the
/// end and before the keeping: a stroke the overlay dropped at its end
/// would vanish there. Dark media on a light ground: ink only darkens.
/// The paths are straight: a trimmed stroke of a curve or a corner is not
/// exactly the start of the whole one (`trimpath` flattens a curve it
/// cuts, and a cut near a corner ends square where the whole one joins),
/// which would test `trimpath`, not the plan.
const PLAN: &str = "%!PS
<< /Size [160 90] /Duration 3 /FPS 30 /Persist true /Background [0.96 0.94 0.90] >> animation
/pkink use
/oneshot /oneshot 0 param cvi 1 eq def
/tip /tip 0 param cvi 1 eq def
/plan [
  << /At 0.2 /For 2.0 /Path { 10 20 moveto 150 50 lineto }
     /Paint { 0 exch trimpath 0.2 0.3 0.6 setrgbcolor 0.45 setalpha 7 setlinewidth stroke } >>
  << /Kind /sweep /At 0.5 /For 0.9 /Across [6 154] /Ease /sine-inout
     /Paint { pop 0.7 0.3 0.2 setrgbcolor 0.3 setalpha 0 40 160 22 rectfill } >>
  << /At 1.0 /For 0.8 /Path { 20 10 moveto 140 80 lineto } /Seed 7
     /Paint { 0 exch trimpath 0.1 setgray rand 1000 mod 1e4 div 0.4 add setalpha 5 setlinewidth stroke } >>
  << /Kind /soak /At 1.1 /For 1.3 /Passes 5
     /Paint { 0.1 0.45 0.3 setrgbcolor 0.15 setalpha 80 45 3 -1 roll 30 mul 6 add 0 360 arc fill } >>
  << /At 1.5 /For 0.7 /Path { 30 85 moveto 130 5 lineto } /Reveal 9 /Ease { dup mul }
     /Paint { pop 0.25 setgray 0.4 setalpha 9 setlinewidth stroke } >>
  << /At 0.3 /Until 0.61 /Path { 20 60 moveto 70 60 lineto }
     /Paint { 0 exch trimpath 0.5 0.1 0.1 setrgbcolor 0.5 setalpha 4 setlinewidth stroke } >>
  << /At 0.6 /Until 0.835 /Path { 90 70 moveto 150 70 lineto }
     /Paint { 0 exch trimpath 0.5 0.1 0.1 setrgbcolor 0.5 setalpha 4 setlinewidth stroke } >>
] paintplan def
/scene { oneshot { frame 0 eq { plan paintall } if } { plan paintkept } ifelse } def
/overlay {
  oneshot not { plan paintlive } if
  tip { plan painttip { pop pop 0 0 1 setrgbcolor 3 0 360 arc fill } if } if
} def
";

fn movie(fps: Option<f64>, oneshot: bool) -> Movie {
    let mut params = std::collections::BTreeMap::new();
    if oneshot {
        params.insert("oneshot".to_string(), Param::Number(1.0));
    }
    Movie::load(
        PLAN,
        &Options {
            fps,
            params,
            ..Options::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

fn last(m: &mut Movie) -> Vec<u8> {
    let n = m.meta().frames;
    m.render_frame(n - 1)
        .unwrap_or_else(|e| panic!("{e}"))
        .premultiplied
        .to_vec()
}

/// Per pixel, the darkest channel's distance from white: how much ink.
fn darkness(px: &[u8]) -> Vec<i32> {
    px.chunks(4)
        .map(|p| 255 - i32::from(*p[..3].iter().min().unwrap_or(&255)))
        .collect()
}

#[test]
fn the_last_frame_is_the_board_painted_in_one_go_at_any_rate() {
    let board = last(&mut movie(None, true));
    for fps in [None, Some(24.0), Some(25.0), Some(60.0)] {
        let got = last(&mut movie(fps, false));
        let differ = got
            .chunks(4)
            .zip(board.chunks(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differ, 0, "{differ} pixels differ at --fps {fps:?}");
    }
}

#[test]
fn no_stroke_fades_or_vanishes_between_frames_at_any_rate() {
    for fps in [None, Some(24.0), Some(25.0), Some(60.0)] {
        let mut m = movie(fps, false);
        let mut prev: Option<Vec<i32>> = None;
        for k in 0..m.meta().frames {
            let d = darkness(m.render_frame(k).unwrap().premultiplied);
            if let Some(p) = &prev {
                let lost = d.iter().zip(p).filter(|(a, b)| *a < *b).count();
                assert_eq!(
                    lost, 0,
                    "frame {k} at --fps {fps:?} lost ink on {lost} pixels"
                );
            }
            prev = Some(d);
        }
    }
}

#[test]
fn seeking_gives_the_frames_playing_gives() {
    let mut played = movie(Some(25.0), false);
    let frames: Vec<Vec<u8>> = (0..played.meta().frames)
        .map(|k| played.render_frame(k).unwrap().premultiplied.to_vec())
        .collect();
    let mut seek = movie(Some(25.0), false);
    for k in [60, 3, 44, 27, 74, 0, 45, 46, 41] {
        assert_eq!(
            seek.render_frame(k).unwrap().premultiplied,
            &frames[k as usize][..],
            "frame {k}"
        );
    }
    // And at a time between frames, as a live host asks.
    let mut a = movie(None, false);
    let mut b = movie(None, false);
    a.render_at(2.5).unwrap();
    let x = a.render_at(1.234).unwrap().premultiplied.to_vec();
    assert_eq!(b.render_at(1.234).unwrap().premultiplied, &x[..]);
}

#[test]
fn a_stroke_ending_on_a_step_is_kept_on_that_step_once() {
    // Stroke 2 ends at 1.8 s: step 54. Count the steps on which paintkept
    // lays it by running the plan's own selection in the scene.
    let src = PLAN.replace(
        "/scene {",
        "/scene { plan /UT get false .paintdue 2 copy lt { 1 sub 1 exch { plan /US get exch get 2 eq { (laid ) print stepnow == } if } for } { pop pop } ifelse ",
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    m.render_frame(89).unwrap();
    assert_eq!(m.take_output(), "laid 54\n");
}

#[test]
fn the_tip_follows_the_stroke_being_drawn() {
    let src = format!(
        "{PLAN}\n/overlay {{ plan painttip {{ 4 array astore == }} {{ (none) = }} ifelse }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    m.take_output();
    m.render_at(0.1).unwrap();
    assert_eq!(m.take_output(), "none\n");
    // At 0.95 the sweep (started 0.5) is the latest begun: its front, half
    // way up the canvas.
    m.render_at(0.95).unwrap();
    let out = m.take_output();
    assert!(out.contains(" 45.0 0 1]"), "{out}");
    // At 1.4 stroke 2 (a line from 20,10 to 140,80) is 0.5 done.
    m.render_at(1.4).unwrap();
    let out = m.take_output();
    let v: Vec<f64> = out
        .trim_matches(|c| c == '[' || c == ']' || c == '\n')
        .split(' ')
        .map(|x| x.parse().unwrap())
        .collect();
    assert!(
        (v[0] - 80.0).abs() < 1e-6 && (v[1] - 45.0).abs() < 1e-6 && v[3] == 2.0,
        "{out}"
    );
}

#[test]
fn procedures_run_with_no_dictionary_of_the_librarys_open() {
    let src = PLAN.replace(
        "/Paint { pop 0.25 setgray",
        "/Paint { countdictstack (depth ) print == pop 0.25 setgray",
    ) + "/overlay { countdictstack (overlay ) print == plan paintlive } def";
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    m.take_output();
    m.render_at(1.9).unwrap();
    let out = m.take_output();
    let mut lines = out.lines();
    let outer = lines.next().unwrap().trim_start_matches("overlay ");
    assert_eq!(
        lines.next(),
        Some(format!("depth {outer}").as_str()),
        "{out}"
    );
}

fn frame_err(m: &mut Movie, k: u64) -> psanim::Error {
    match m.render_frame(k) {
        Ok(_) => panic!("expected an error at frame {k}"),
        Err(e) => e,
    }
}

fn error_of(strokes: &str) -> String {
    let src = format!(
        "<< /Size [64 36] /Duration 2 /FPS 10 /Persist true >> animation /pkink use
         /plan [ {strokes} ] paintplan def /scene {{ plan paintkept }} def"
    );
    match Movie::load(&src, &Options::default()) {
        Ok(_) => panic!("expected an error for {strokes}"),
        Err(e) => format!("{e} {}", e.hint.clone().unwrap_or_default()),
    }
}

#[test]
fn errors_name_the_stroke_and_the_field() {
    let ok = "<< /At 0 /For 1 /Path { 0 0 moveto 9 9 lineto } /Paint { pop } >>";
    let cases = [
        (
            "<< /At 0 /For 0 /Path { } /Paint { pop } >>",
            "stroke 1: /For",
        ),
        (
            "<< /At (soon) /For 1 /Path { } /Paint { pop } >>",
            "stroke 1: /At is a string",
        ),
        (
            "<< /At 0 /For 1 /Paint { pop } >>",
            "stroke 1: /Path is missing",
        ),
        (
            "<< /At 0 /For 1 /Path { } /Paint 3 >>",
            "stroke 1: /Paint is 3",
        ),
        (
            "<< /Kind /wash /At 0 /For 1 /Paint { pop } >>",
            "stroke 1: /Kind is /wash",
        ),
        (
            "<< /Kind /sweep /At 0 /For 1 /Paint { pop } >>",
            "stroke 1: /Across",
        ),
        (
            "<< /Kind /soak /At 0 /For 1 /Passes 0 /Paint { pop } >>",
            "stroke 1: /Passes",
        ),
        (
            "<< /Kind /soak /At 0 /For 1 /Passes 3 /Ease /linear /Paint { pop } >>",
            "stroke 1: /Ease has no meaning",
        ),
        (
            "<< /At 0 /For 1 /Path { } /Paint { pop } /Revael 4 >>",
            "did you mean /Reveal?",
        ),
        (
            "<< /At 0 /For 1 /Path { } /Paint { pop } /Ease /wobbly >>",
            "stroke 1: /Ease",
        ),
        ("(42)", "stroke 1 is a string"),
        ("-0.5", "item 1 is -0.5: a number in the list is a pause"),
        (
            "<< /Path { } /Speed 9 /Paint { pop } >>",
            "stroke 1: /Speed is for /Write",
        ),
        (
            "<< /Path { } /For 1 /Lift 1 /Paint { pop } >>",
            "stroke 1: /Lift is for /Write",
        ),
        (
            "<< /Write 0 0 moveto 9 9 lineto capture /Paint { pop } >>",
            "stroke 1: /Speed is missing",
        ),
        (
            "<< /Write 0 0 moveto 9 9 lineto capture /Speed 0 /Paint { pop } >>",
            "stroke 1: /Speed is 0",
        ),
        (
            "<< /Write 0 0 moveto 9 9 lineto capture /Speed 9 /For 1 /Paint { pop } >>",
            "stroke 1: /Speed and /For are both given",
        ),
        (
            "<< /Write newpath capture /Speed 9 /Paint { pop } >>",
            "stroke 1: /Write has no strokes",
        ),
        (
            "<< /Write [ 3 ] /Speed 9 /Paint { pop } >>",
            "stroke 1: /Write",
        ),
        (
            "<< /Write 0 0 moveto 9 9 lineto capture /Path { } /Speed 9 /Paint { pop } >>",
            "stroke 1: /Write and /Path are both given",
        ),
        (
            "<< /Kind /sweep /Across [0 9] /Write 0 0 moveto 9 9 lineto capture /Speed 9 /Paint { pop } >>",
            "stroke 1: /Write has no meaning for a /sweep",
        ),
        (
            "<< /Write 0 0 moveto 9 9 lineto 5 5 moveto 9 0 lineto 1 1 moveto 2 2 lineto capture /For 1 /Lift 0.6 /Paint { pop } >>",
            "stroke 1: /For is 1: its 2 lifts",
        ),
        (
            "<< /Write 0 0 moveto 9 9 lineto capture /Speed 9 /Lift [0.1 0] /Paint { pop } >>",
            "stroke 1: /Lift is an array",
        ),
        (
            "<< /Write 0 0 moveto 9 9 lineto capture /Speed 9 /Least -1 /Paint { pop } >>",
            "stroke 1: /Least is -1",
        ),
        (
            "<< /At 0 /For 1 /Until 2 /Path { } /Paint { pop } >>",
            "stroke 1: /Until and /For are both given",
        ),
        (
            "<< /At 3 /Until 2 /Path { } /Paint { pop } >>",
            "stroke 1: /Until is 2",
        ),
        (
            "<< /At 0 /For 1 /Path { } /Paint { pop } /Cache /p >>",
            "stroke 1: /Cache is for an /along with /Reveal or a /sweep",
        ),
        (
            "<< /Kind /soak /At 0 /For 1 /Passes 3 /Paint { pop } /Cache /p >>",
            "stroke 1: /Cache is for an /along with /Reveal or a /sweep",
        ),
        (
            "<< /At 0 /For 1 /Path { } /Reveal 4 /Paint { pop } /Cache { } >>",
            "stroke 1: /Cache is a procedure",
        ),
        (
            "<< /At 0 /For 1 /Path { } /Reveal 4 /Paint { pop } /Cache 4070 string >>",
            "stroke 1: /Cache is a string",
        ),
    ];
    for (bad, want) in cases {
        let e = error_of(&format!("{ok} {bad}"));
        assert!(e.contains(want), "{bad}: {e}");
    }
    // A key of the author's own (small letter first) is kept.
    let src = "<< /Size [64 36] /Duration 2 /FPS 10 >> animation /pkink use
         /plan [ << /At 0 /For 1 /Path { } /Paint { pop } /colour /white >> ] paintplan def
         /scene { plan /Strokes get 0 get /colour get == } def";
    let mut m = Movie::load(src, &Options::default()).unwrap();
    m.render_frame(0).unwrap();
    assert_eq!(m.take_output(), "/white\n");
}

#[test]
fn a_procedure_that_leaves_the_stack_wrong_is_named() {
    let src = "<< /Size [64 36] /Duration 2 /FPS 10 /Persist true >> animation /pkink use
         /plan [ << /At 0 /For 0.5 /Path { 0 0 moveto 9 9 lineto } /Paint { pop } >>
                 << /At 0 /For 0.5 /Path { 0 0 moveto 9 9 lineto } /Paint { } >> ] paintplan def
         /scene { plan paintkept } def";
    let mut m = Movie::load(src, &Options::default()).unwrap();
    let e = frame_err(&mut m, 9);
    let text = format!("{e} {}", e.hint.clone().unwrap_or_default());
    assert!(
        text.contains("stroke 1: /Paint left 1 more operand"),
        "{text}"
    );
}

/// A plan is laid on the canvas's own pixels. Inside a transparency group
/// the program paints on the group's layer, whose shadow psanim cannot
/// settle, so a plan there is refused, by name.
#[test]
fn a_plan_inside_a_transparency_group_is_refused() {
    let head = "<< /Size [64 36] /Duration 2 /FPS 10 /Persist true >> animation /pkink use
         /plan [ << /At 0 /For 0.5 /Path { 0 0 moveto 9 9 lineto }
                    /Paint { 0 exch trimpath 1 setgray 0.5 setalpha 3 setlinewidth stroke } >> ] paintplan def";
    for scene in [
        "<< >> begingroup plan paintkept endgroup",
        "<< >> begingroup plan paintall endgroup",
    ] {
        let mut m = Movie::load(
            &format!("{head} /scene {{ {scene} }} def"),
            &Options::default(),
        )
        .unwrap();
        // The stroke ends at 0.5 s: `paintkept` lays it on step 5
        // (`paintall` lays everything on every step).
        let e = frame_err(&mut m, 5);
        assert_eq!(e.kind, "groupnesting", "{e}");
        assert!(e.message.contains("paint plan"), "{e}");
    }
    // On the first frame, though the plan has nothing to lay until 2 s
    // (and none in progress for the overlay to show).
    let late = "<< /Size [64 36] /Duration 4 /FPS 10 /Persist true >> animation /pkink use
         /plan [ << /At 2 /For 0.5 /Path { 0 0 moveto 9 9 lineto } /Paint { pop } >> ] paintplan def";
    for (scene, overlay) in [
        ("<< >> begingroup plan paintkept endgroup", ""),
        ("<< >> begingroup plan paintall endgroup", ""),
        ("", "<< >> begingroup plan paintlive endgroup"),
    ] {
        let mut m = Movie::load(
            &format!("{late} /scene {{ {scene} }} def /overlay {{ {overlay} }} def"),
            &Options::default(),
        )
        .unwrap();
        let e = frame_err(&mut m, 0);
        assert_eq!(e.kind, "groupnesting", "{e}");
        assert!(e.message.contains("paint plan"), "{e}");
    }
    // The tip only reads the path: it may be asked for inside a group.
    let mut m = Movie::load(
        &format!("{late} /scene {{ }} def /overlay {{ << >> begingroup plan painttip {{ pop pop pop pop }} if endgroup }} def"),
        &Options::default(),
    )
    .unwrap();
    m.render_frame(22).unwrap_or_else(|e| panic!("{e}"));
    // Nor inside a pattern's PaintProc, where the canvas is the tile.
    let mut m = Movie::load(
        &format!(
            "{head}
             /pat << /PatternType 1 /PaintType 1 /TilingType 1 /BBox [0 0 16 16] /XStep 16 /YStep 16
                     /PaintProc {{ pop plan paintall }} >> matrix makepattern def
             /scene {{ pat setpattern 0 0 64 36 rectfill }} def"
        ),
        &Options::default(),
    )
    .unwrap();
    let e = frame_err(&mut m, 0);
    assert!(format!("{e}").contains("PaintProc"), "{e}");
    // A group inside a stroke's own procedure is fine.
    let mut m = Movie::load(
        "<< /Size [64 36] /Duration 2 /FPS 10 /Persist true >> animation /pkink use
         /plan [ << /At 0 /For 0.5 /Path { 0 0 moveto 9 9 lineto }
                    /Paint { pop << /Alpha 0.5 >> begingroup 1 setgray 0 0 20 20 rectfill endgroup } >> ] paintplan def
         /scene { plan paintkept } def",
        &Options::default(),
    )
    .unwrap();
    m.render_frame(8).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn paintkept_in_the_overlay_and_paintlive_in_the_scene_are_errors() {
    let head = "<< /Size [64 36] /Duration 2 /FPS 10 /Persist true >> animation /pkink use
         /plan [ << /At 0 /For 0.5 /Path { 0 0 moveto 9 9 lineto } /Paint { pop } >> ] paintplan def";
    let mut m = Movie::load(
        &format!("{head} /scene {{ }} def /overlay {{ plan paintkept }} def"),
        &Options::default(),
    )
    .unwrap();
    let e = frame_err(&mut m, 3);
    assert!(e.hint.unwrap_or_default().contains("call it in `scene`"));
    let mut m = Movie::load(
        &format!("{head} /scene {{ plan paintlive }} def"),
        &Options::default(),
    )
    .unwrap();
    let e = frame_err(&mut m, 3);
    assert!(e.hint.unwrap_or_default().contains("call it in `overlay`"));
}

#[test]
fn in_a_pure_movie_the_same_calls_draw_the_board_so_far() {
    // Nothing is kept, so paintkept draws every stroke finished by now.
    let src = PLAN.replace("/Persist true", "");
    let src = src.replace(
        "/overlay {",
        "/scene { plan paintkept plan paintlive } def /unused {",
    );
    let mut pure = Movie::load(&src, &Options::default()).unwrap();
    let mut kept = movie(None, false);
    for t in [0.0, 0.9, 1.8, 2.4, 2.99] {
        let a = pure.render_at(t).unwrap().premultiplied.to_vec();
        let b = kept.render_at(t).unwrap().premultiplied.to_vec();
        let differ = a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count();
        assert_eq!(differ, 0, "at {t}");
    }
}

/// Real chalk, grown with `/From 0 /To u`: on a dark board ink lightens.
/// The first stroke ends off a step (0.61 s), between output frames of
/// --fps 24 and 60 and the step that keeps it.
const CHALK: &str = "%!PS
<< /Size [160 90] /Duration 1.4 /FPS 30 /Persist true /Background [0.17 0.25 0.21] >> animation
(lib/artkit.ps) run (lib/paintkit.ps) run (lib/drykit.ps) run (lib/drychalk.ps) run
/pkink use
/oneshot /oneshot 0 param cvi 1 eq def
<< /Surface /greenboard >> dksurface
/chalk { /ch-u exch def /white dcchalkcolor << /Width 3 /Hand 0.6 /From 0 /To ch-u >> dcchalk } def
/plan [
  << /At 0.1 /Until 0.61 /Path { 10 20 moveto 150 40 lineto } /Paint /chalk load >>
  << /At 0.4 /Until 0.9 /Path { 20 80 moveto 60 10 100 80 140 15 curveto } /Paint /chalk load /Ease /sine-inout >>
  << /At 0.95 /For 0.35 /Path { 80 45 30 0 300 arc } /Paint /chalk load >>
] paintplan def
/scene { oneshot { frame 0 eq { plan paintall } if } { plan paintkept } ifelse } def
/overlay { oneshot not { plan paintlive } if } def
";

fn chalk(fps: Option<f64>, oneshot: bool) -> Movie {
    let mut params = std::collections::BTreeMap::new();
    if oneshot {
        params.insert("oneshot".to_string(), Param::Number(1.0));
    }
    Movie::load(
        CHALK,
        &Options {
            fps,
            params,
            ..Options::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn grown_chalk_is_exact_and_never_vanishes_at_any_rate() {
    let board = last(&mut chalk(None, true));
    // Light chalk on a dark board: brightness only grows.
    let light = |px: &[u8]| -> Vec<i32> {
        px.chunks(4)
            .map(|p| p[..3].iter().map(|c| i32::from(*c)).sum())
            .collect()
    };
    for fps in [None, Some(24.0), Some(60.0)] {
        let mut m = chalk(fps, false);
        let n = m.meta().frames;
        let mut ground: Vec<i32> = Vec::new();
        let mut before = 0i64;
        for k in 0..n {
            let px = m.render_frame(k).unwrap().premultiplied.to_vec();
            let l = light(&px);
            if k == 0 {
                ground = l.clone(); // nothing is drawn until 0.1 s
            }
            // The chalk on the board: what each pixel has above the ground.
            let ink: i64 = l
                .iter()
                .zip(&ground)
                .map(|(a, g)| i64::from((a - g).max(0)))
                .sum();
            // A grown stroke moves only the last widths behind its tip, so
            // the whole board's chalk may wobble by texture noise; a stroke
            // that vanished for a frame would take thousands.
            assert!(
                ink * 1000 >= before * 995,
                "frame {k} at --fps {fps:?}: the chalk went from {before} to {ink}"
            );
            before = ink;
            if k == n - 1 {
                let differ = px
                    .chunks(4)
                    .zip(board.chunks(4))
                    .filter(|(a, b)| a != b)
                    .count();
                assert_eq!(
                    differ, 0,
                    "{differ} pixels differ from the board at --fps {fps:?}"
                );
            }
        }
    }
}

/// One plan, drawn as a pure scene: three translucent strokes over 2 s.
const PIECE_SETUP: &str = "/pkink use
  /line { 0 exch trimpath 0.2 0.3 0.6 setrgbcolor 0.5 setalpha 4 setlinewidth stroke } def
  /plan [
    << /At 0.1 /For 0.8 /Path { 4 6 moveto 60 10 lineto } /Paint /line load >>
    << /At 0.6 /Until 1.45 /Path { 6 30 moveto 58 4 lineto } /Paint /line load >>
    << /Kind /sweep /At 1.2 /For 0.7 /Across [2 62] /Paint { pop 0.7 0.3 0.2 setrgbcolor 0.4 setalpha 0 14 64 8 rectfill } >>
  ] paintplan def";
const PIECE_SCENE: &str = "plan paintkept plan paintlive";

fn piece_alone() -> Movie {
    let src = format!(
        "<< /Size [64 36] /Duration 2 /FPS 30 /Background [1 1 1] >> animation
         {PIECE_SETUP} /scene {{ {PIECE_SCENE} }} def"
    );
    Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn piece_placed(opts: &str) -> Movie {
    let src = format!(
        "<< /Size [64 36] /Duration 12 /FPS 30 /Background [1 1 1] >> animation
         /art << /Size [64 36] /Duration 2 /Setup {{ {PIECE_SETUP} }} /Scene {{ {PIECE_SCENE} }} >> component
         /scene {{ /art {opts} place }} def"
    );
    Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_plan_in_a_component_runs_on_the_components_own_clock() {
    let mut alone = piece_alone();
    // (placement, start, speed, whole laps before): local time t is shown
    // at movie time start + laps * 2 / speed + t / speed.
    let cases = [
        ("<< /At 3 >>", 3.0, 1.0, 0.0),              // delayed
        ("<< /At 1 /Speed 2 >>", 1.0, 2.0, 0.0),     // sped up
        ("<< /At 3 /After /loop >>", 3.0, 1.0, 2.0), // its third time round
    ];
    for (opts, start, speed, laps) in cases {
        let at = |t: f64| start + (laps * 2.0 + t) / speed;
        let mut placed = piece_placed(opts);
        for t in [0.3, 0.7, 1.0, 1.3, 1.6, 1.9] {
            let want = alone.render_at(t).unwrap().premultiplied.to_vec();
            let got = placed.render_at(at(t)).unwrap().premultiplied.to_vec();
            let differ = want
                .chunks(4)
                .zip(got.chunks(4))
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(differ, 0, "{opts} at local {t}: {differ} pixels differ");
        }
    }
}

#[test]
fn a_component_counts_its_own_steps_and_tip() {
    // stepnow and painttip inside a component read its own clock.
    let src = format!(
        "<< /Size [64 36] /Duration 12 /FPS 30 >> animation
         /art << /Size [64 36] /Duration 2 /Setup {{ {PIECE_SETUP} }}
            /Scene {{ (step ) print stepnow =only ( ) print plan painttip {{ 4 array astore == }} {{ (none) = }} ifelse }} >> component
         /scene {{ /art << /At 3 >> place }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    m.take_output();
    m.render_at(3.5).unwrap();
    let out = m.take_output();
    // local 0.5 s: step 15, stroke 0 half way (0.4 of 0.8 s) along 4,6 -> 60,10
    assert!(out.starts_with("step 15 [32.0"), "{out}");
    assert!(out.trim_end().ends_with(" 0]"), "{out}");
}

#[test]
fn a_plan_in_a_component_drawn_onto_a_kept_canvas_is_an_error() {
    let src = format!(
        "<< /Size [64 36] /Duration 4 /FPS 30 /Persist true >> animation
         /art << /Size [64 36] /Duration 2 /Setup {{ {PIECE_SETUP} }} /Scene {{ {PIECE_SCENE} }} >> component
         /scene {{ /art << >> place }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    let e = frame_err(&mut m, 10);
    assert!(
        e.hint
            .unwrap_or_default()
            .contains("a component has no kept canvas"),
        "wrong error"
    );
    // In the overlay it is fine.
    let src = src.replace("/scene {", "/scene { } def /overlay {");
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    m.render_at(1.0).unwrap();
}

/// PLAN with its sweep and its revealed stroke kept by `cachedlayer`
/// (/Cache): their whole pictures are drawn once and put down after.
fn cached_plan() -> String {
    let src = PLAN
        .replace(
            "<< /Kind /sweep /At 0.5",
            "<< /Kind /sweep /Cache /t /At 0.5",
        )
        .replace("/Reveal 9", "/Reveal 9 /Cache [/t 2]");
    assert_ne!(src, PLAN);
    src
}

fn cached(fps: Option<f64>, oneshot: bool, budget: Option<usize>) -> Movie {
    let mut params = std::collections::BTreeMap::new();
    if oneshot {
        params.insert("oneshot".to_string(), Param::Number(1.0));
    }
    let mut m = Movie::load(
        &cached_plan(),
        &Options {
            fps,
            params,
            ..Options::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    if let Some(b) = budget {
        m.set_layer_cache_bytes(b);
    }
    m
}

/// With /Cache the plan keeps its promises: the last frame is the board
/// painted in one go (kept, live and `paintall` all put the same pixels
/// down), no stroke loses ink between frames, and a frame is the same
/// however it is reached: played, sought cold, in reverse, or with nothing
/// kept. The pictures are kept: later frames hit.
#[test]
fn a_cached_plan_keeps_every_promise_and_is_kept() {
    let board = last(&mut cached(None, true, None));
    for fps in [None, Some(24.0), Some(60.0)] {
        let mut m = cached(fps, false, None);
        let mut prev: Option<Vec<i32>> = None;
        let mut frames = Vec::new();
        for k in 0..m.meta().frames {
            let px = m.render_frame(k).unwrap().premultiplied.to_vec();
            let d = darkness(&px);
            if let Some(p) = &prev {
                let lost = d.iter().zip(p).filter(|(a, b)| *a < *b).count();
                assert_eq!(lost, 0, "frame {k} at --fps {fps:?} lost ink");
            }
            prev = Some(d);
            frames.push(px);
        }
        assert_eq!(
            frames.last().unwrap(),
            &board,
            "last frame at --fps {fps:?}"
        );
        let stats = m.layer_cache_stats();
        assert!(stats.hits > 20 && stats.entries >= 2, "{stats:?}");
        if fps.is_none() {
            let mut cold = cached(fps, false, None);
            let mut none = cached(fps, false, Some(0));
            for k in [60, 3, 44, 27, 74, 0, 45, 46, 41, 89] {
                let want = &frames[k as usize][..];
                assert_eq!(cold.render_frame(k).unwrap().premultiplied, want, "{k}");
                assert_eq!(none.render_frame(k).unwrap().premultiplied, want, "{k}");
            }
            assert_eq!(none.layer_cache_stats().entries, 0);
        }
    }
}

/// Evening Harbour's last frame against its board painted in one go
/// (`--param oneshot=1`), at 30 fps and at `--fps` 24 and 60. A whole
/// render each: about a minute, so it is run on request:
/// `cargo test --release -p psanim --test paintplan -- --ignored`.
#[test]
#[ignore]
fn evening_harbour_ends_on_the_board_painted_in_one_go() {
    let src = include_str!("../../../gallery/evening-harbour/evening-harbour.ps");
    let load = |fps: Option<f64>, oneshot: bool| {
        let mut params = std::collections::BTreeMap::new();
        if oneshot {
            params.insert("oneshot".to_string(), Param::Number(1.0));
        }
        Movie::load(
            src,
            &Options {
                fps,
                params,
                ..Options::default()
            },
        )
        .unwrap_or_else(|e| panic!("{e}"))
    };
    let board = last(&mut load(None, true));
    for fps in [None, Some(24.0), Some(60.0)] {
        let mut m = load(fps, false);
        // In order, as a render does.
        for k in 0..m.meta().frames - 1 {
            m.render_frame(k).unwrap();
        }
        let got = last(&mut m);
        let differ = got
            .chunks(4)
            .zip(board.chunks(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(differ, 0, "{differ} pixels differ at --fps {fps:?}");
    }
}

// --- writing: `capture`, and a plan timed from a speed and pauses (#12) --------------

/// What a movie prints from its setup, at an output scale.
fn printed(setup: &str, scale: f64) -> String {
    let src = format!(
        "<< /Size [200 100] /Duration 9 /FPS 30 >> animation /pkink use
         /scene {{ {setup} }} def"
    );
    let mut m = Movie::load(
        &src,
        &Options {
            scale: psanim::Scale::Factor(scale),
            ..Options::default()
        },
    )
    .unwrap_or_else(|e| panic!("{setup}: {e}"));
    m.render_frame(0).unwrap_or_else(|e| panic!("{setup}: {e}"));
    m.take_output()
}

const SHOW: &str = "{ dup /Length get 100 mul round cvi =only ( ) print
    dup /First get { round cvi =only ( ) print } forall
    dup /Last get { round cvi =only ( ) print } forall
    /Path get length =only ( ; ) print } forall";

#[test]
fn capture_counts_the_chords_it_measures_against_the_frame_budget() {
    // 500 curves of 200 chords: a step for every 16 (#674, #824).
    let steps = |curve: &str, max: u64| {
        let src = format!(
            "<< /Size [200 100] /Duration 1 /FPS 2 >> animation /pkink use
             /scene {{ newpath 0 0 moveto 500 {{ {curve} curveto }} repeat capture pop }} def"
        );
        let mut opts = Options::default();
        opts.budget.frame = psanim::Limits::none().with_max_steps(max);
        let mut m = Movie::load(&src, &opts).unwrap();
        m.render_frame(0)
            .map(|_| ())
            .map(|()| m.last_frame_steps())
            .map_err(|e| e.limit)
    };
    let (dots, curves) = ("0 0 0 0 0 0", "0 900 900 -900 0 0");
    let flat = steps(dots, 1_000_000).unwrap();
    let took = steps(curves, 1_000_000).unwrap() - flat;
    let work = 100_000 / 16;
    assert!((work - 200..work + 200).contains(&took), "{took}");
    assert!(steps(dots, flat + 1000).is_ok());
    assert_eq!(steps(curves, flat + 1000), Err(Some("steps")));
}

#[test]
fn capture_splits_the_path_into_measured_strokes() {
    for (path, want) in [
        // Two open strokes, and the trailing moveto, which marks nothing.
        (
            "10 10 moveto 50 10 lineto 50 40 lineto 60 60 moveto 60 80 lineto 90 90 moveto",
            "7000 10 10 50 40 9 ; 2000 60 60 60 80 6 ; ",
        ),
        // Closed: the closing side counts, and the pen ends where it began.
        (
            "10 10 moveto 40 10 lineto 40 50 lineto closepath",
            "12000 10 10 10 10 10 ; ",
        ),
        // Drawing on after closepath starts a stroke of its own there.
        (
            "10 10 moveto 40 10 lineto closepath 10 60 lineto",
            "6000 10 10 10 10 7 ; 5000 10 10 10 60 6 ; ",
        ),
        // Dots: no length, still strokes.
        (
            "10 10 moveto closepath 20 20 moveto 20 20 lineto",
            "0 10 10 10 10 4 ; 0 20 20 20 20 6 ; ",
        ),
        // A quarter circle stays a curve.
        ("50 10 40 0 90 arc", "6284 90 10 50 50 10 ; "),
        ("", ""),
    ] {
        let got = printed(&format!("newpath {path} capture {SHOW}"), 1.0);
        assert_eq!(got, want, "{path}");
    }
    // The path is taken: the next capture starts clean.
    assert_eq!(
        printed(
            "newpath 0 0 moveto 9 9 lineto capture pop capture length ==",
            1.0
        ),
        "0\n"
    );
    // Each stroke draws what it was cut from.
    let curve = "10 10 moveto 30 90 60 -40 90 50 curveto 120 20 moveto 150 80 lineto 180 20 lineto closepath";
    let draw = |body: &str| {
        let src = format!(
            "<< /Size [200 100] /Duration 1 /FPS 2 >> animation /pkink use /scene {{ newpath {curve} {body} }} def"
        );
        Movie::load(&src, &Options::default())
            .unwrap()
            .render_frame(0)
            .unwrap()
            .premultiplied
            .to_vec()
    };
    assert_eq!(
        draw("1 setgray stroke"),
        draw("capture 1 setgray { newpath /Path get exec stroke } forall")
    );
    // Letters set in a font come as outlines: `o` is two rings, not a pen's line.
    assert_eq!(
        printed(
            "/Helvetica 40 selectfont newpath 10 10 moveto (o) false charpath capture length ==",
            1.0
        ),
        "2\n"
    );
}

/// A schedule's times and its end, in ten-thousandths of a second.
const TIMES: &str = "dup /Strokes get { dup /At get 1e4 mul round cvi =only ( ) print /Until get 1e4 mul round cvi =only ( ; ) print } forall /End get 1e4 mul round cvi ==";

#[test]
fn writing_is_timed_by_its_speed_lifts_and_pauses() {
    let two = "/two newpath 0 0 moveto 50 0 lineto 0 20 moveto 100 20 lineto capture def
        /one newpath 0 40 moveto 20 40 lineto capture def ";
    let paint = "/Paint { pop }";
    let plan = |list: &str| printed(&format!("{two} [ {list} ] paintplan {TIMES}"), 1.0);
    // 100 units a second, a tenth off the page between strokes, and the
    // same between entries; a pause is the whole of its gap.
    assert_eq!(
        plan(&format!(
            "<< /At 1 /Write two /Speed 100 /Lift 0.1 {paint} >> << /Write one /Speed 100 /Lift 0.1 {paint} >> 0.5 << /Write one /Speed 100 {paint} >> 2"
        )),
        "10000 15000 ; 16000 26000 ; 27000 29000 ; 34000 36000 ; 56000\n"
    );
    // The first entry starts at 0; a pause before it is a wait.
    assert_eq!(
        plan(&format!("0.25 << /Write one /Speed 100 {paint} >>")),
        "2500 4500 ; 4500\n"
    );
    // The default lift is 0.05.
    assert_eq!(
        plan(&format!("<< /Write two /Speed 100 {paint} >>")),
        "0 5000 ; 5500 15500 ; 15500\n"
    );
    // Fitted to a time: 1.5 seconds of drawing over 150 units.
    assert_eq!(
        plan(&format!(
            "<< /At 1 /Write two /For 1.6 /Lift 0.1 {paint} >>"
        )),
        "10000 15000 ; 16000 26000 ; 26000\n"
    );
    assert_eq!(
        plan(&format!(
            "<< /At 1 /Write two /Until 2.6 /Lift 0.1 {paint} >>"
        )),
        "10000 15000 ; 16000 26000 ; 26000\n"
    );
    // A lift that grows with the way: 0.1 s and 200 units a second, from
    // (50, 0) back to (0, 20), and from (100, 20) to (0, 40).
    assert_eq!(
        plan(&format!(
            "<< /Write two /Speed 100 /Lift [0.1 200] {paint} >> << /Write one /Speed 100 /Lift [0.1 200] {paint} >>"
        )),
        "0 5000 ; 8693 18693 ; 24792 26792 ; 26792\n"
    );
    // /Least, for a hand that dots faster than a frame, or slower.
    assert_eq!(
        plan(&format!(
            "<< /Write one /Speed 1000 /Least 0.01 {paint} >> << /Write one /Speed 1000 /Least 0.3 {paint} >>"
        )),
        "0 200 ; 700 3700 ; 3700\n"
    );
    // Any stroke without /At follows on, a sweep too.
    assert_eq!(
        plan(&format!(
            "<< /At 1 /For 1 /Path {{ 0 0 moveto 9 9 lineto }} {paint} >> << /Kind /sweep /For 2 /Across [0 9] {paint} >>"
        )),
        "10000 20000 ; 20000 40000 ; 40000\n"
    );
    // A dot takes a moment, whatever the speed, and fitted writing still fits.
    let dot = "/two newpath 0 0 moveto 100 0 lineto 5 5 moveto closepath capture def ";
    assert_eq!(
        printed(
            &format!("{dot} [ << /Write two /Speed 100 /Lift 0.1 {paint} >> ] paintplan {TIMES}"),
            1.0
        ),
        "0 10000 ; 11000 11400 ; 11400\n"
    );
    assert_eq!(
        printed(
            &format!("{dot} [ << /Write two /For 1 /Lift 0.1 {paint} >> ] paintplan {TIMES}"),
            1.0
        ),
        "0 8600 ; 9600 10000 ; 10000\n"
    );
}

#[test]
fn a_schedule_is_the_same_at_any_scale_and_before_animation() {
    let word = "newpath 10 10 moveto 30 90 60 -40 90 50 curveto 120 50 30 0 300 arc capture";
    let list = format!("[ << /Write {word} /Speed 37 /Paint {{ pop }} >> ] paintplan {TIMES}");
    let one = printed(&list, 1.0);
    for scale in [0.25, 0.5, 2.0] {
        assert_eq!(printed(&list, scale), one, "at --scale {scale}");
    }
    // Under a transform the lengths are the path's own units.
    assert_eq!(printed(&format!("2 2 scale {list}"), 1.0), one);
    // The film as long as its writing: the plan is made before `animation`.
    let src = format!(
        "/pkink use /plan [ 0.5 << /Write {word} /Speed 100 /Paint {{ pop }} >> 1 ] paintplan def
         << /Size [200 100] /FPS 30 /Duration plan /End get >> animation
         /scene {{ plan paintkept plan /End get duration sub abs 1e-3 lt == }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    m.render_frame(0).unwrap();
    assert_eq!(m.take_output(), "true\n");
}

#[test]
fn a_plan_with_no_writing_in_it_compiles_as_before() {
    // k, and so the default /Seed and the /Cache key, counts strokes: not
    // pauses, and not entries. An entry's own /Seed is its first stroke's.
    let two = "newpath 0 0 moveto 50 0 lineto 0 20 moveto 100 20 lineto capture";
    let p = "/Paint { pop }";
    let list = format!(
        "[ << /At 0 /For 1 /Path {{ }} {p} >> 1 << /Write {two} /Speed 99 /colour /red {p} >>
           << /Write {two} /Speed 99 /Seed 40 {p} >> << /For 1 /Path {{ }} {p} >> ] paintplan
         /Strokes get {{ dup /Seed get =only (/) print dup /Item get =only
           dup /colour known {{ /colour get == }} {{ pop ( ) print }} ifelse }} forall"
    );
    assert_eq!(printed(&list, 1.0), "1/0 2/2/red\n3/2/red\n40/3 41/3 6/4 ");
}

/// Two strokes and a third after a pause, written left to right; the pen's
/// place is printed as x y k down.
const WRITING: &str =
    "<< /Size [200 100] /Duration 5 /FPS 30 /Persist true /Background [1 1 1] >> animation
/pkink use
/two newpath 20 20 moveto 120 20 lineto 20 60 moveto 70 60 lineto capture def
/one newpath 150 20 moveto 150 80 lineto capture def
/ink { 0 exch trimpath 0 setgray 4 setlinewidth stroke } def
/plan [ << /At 0.5 /Write two /Speed 100 /Lift 0.2 /Paint /ink load >>
        1 << /Write one /Speed 60 /Paint /ink load >> ] paintplan def
/scene { plan paintkept } def
/overlay { plan paintlive plan paintpen
  { == == round cvi == round cvi == } { (none) == } ifelse } def";

/// Where the pen is at t: (x, y, k, down), or None.
fn pen(m: &mut Movie, t: f64) -> Option<(i64, i64, i64, bool)> {
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("{t}: {e}"));
    let out = m.take_output();
    let l: Vec<&str> = out.lines().collect();
    let n = l.len();
    (l[n - 1] != "(none)").then(|| {
        let i = |s: &str| s.parse().unwrap_or_else(|_| panic!("{out}"));
        (i(l[n - 1]), i(l[n - 2]), i(l[n - 3]), l[n - 4] == "true")
    })
}

#[test]
fn the_pen_is_somewhere_from_the_first_stroke_to_the_last() {
    // Strokes: 0.5-1.5, 1.7-2.2, 3.2-4.2.
    let mut m = Movie::load(WRITING, &Options::default()).unwrap();
    let want = [
        (0.2, None),
        (0.5, Some((20, 20, 0, true))),  // the start of a stroke
        (1.0, Some((70, 20, 0, true))),  // its middle
        (1.4, Some((110, 20, 0, true))), // near its end
        (1.6, Some((70, 40, 1, false))), // half way through a lift
        (2.0, Some((50, 60, 1, true))),
        (2.4, Some((70, 60, 2, false))), // in the pause it rests where it was
        (3.2, Some((150, 20, 2, true))), // and is there when the next begins
        (3.7, Some((150, 50, 2, true))),
        (4.5, None),
    ];
    for (t, w) in want {
        assert_eq!(pen(&mut m, t), w, "at {t}");
    }
    // In any order, the same.
    for k in [7, 2, 9, 4, 0, 8, 1, 6, 3, 5] {
        assert_eq!(
            pen(&mut m, want[k].0),
            want[k].1,
            "out of order, at {}",
            want[k].0
        );
    }
    // It never jumps: under 30 units a frame, all the way through.
    let mut last: Option<(i64, i64)> = None;
    for f in 15..=125 {
        let p = pen(&mut m, f64::from(f) / 30.0).unwrap_or_else(|| panic!("no pen on frame {f}"));
        if let Some((x, y)) = last {
            assert!(
                (p.0 - x).abs().max((p.1 - y).abs()) <= 30,
                "frame {f}: {x} {y} to {p:?}"
            );
        }
        last = Some((p.0, p.1));
    }
}

#[test]
fn a_hand_made_path_has_a_pen_too() {
    let src = WRITING.replace(
        "1 << /Write one /Speed 60 /Paint /ink load >>",
        "<< /At 2.4 /For 1 /Path { 150 20 moveto 150 80 lineto } /Paint /ink load >>",
    );
    assert_ne!(src, WRITING);
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    assert_eq!(pen(&mut m, 2.3), Some((110, 40, 2, false)));
    assert_eq!(pen(&mut m, 2.9), Some((150, 50, 2, true)));
}

/// However a dot is written, a pen (and a tip) touches it.
#[test]
fn a_dot_has_a_pen() {
    let dots = [
        "/Write newpath 40 30 moveto closepath capture",
        "/Write newpath 40 30 moveto 40 30 lineto capture",
        "/Write newpath 40 30 moveto 40 30 lineto closepath capture",
        "/Path { 40 30 moveto closepath }",
        "/Path { 40 30 moveto }",
    ];
    for dot in dots {
        let src = format!(
            "/pkink use << /Size [200 100] /FPS 30 /Duration 4 /Persist true >> animation \
             /plan [ << {dot} /At 1 /For 1 /Paint {{ pop }} >> \
             << /Write newpath 90 30 moveto 90 80 lineto capture /At 3 /For 1 /Paint {{ pop }} >> ] paintplan def \
             /scene {{ }} def /overlay {{ \
               plan painttip {{ == pop round cvi == round cvi == }} {{ (no tip) == }} ifelse \
               plan paintpen {{ == == round cvi == round cvi == }} {{ (none) == }} ifelse }} def"
        );
        let mut m = Movie::load(&src, &Options::default()).unwrap();
        for t in [1.0, 1.5, 1.9] {
            assert_eq!(pen(&mut m, t), Some((40, 30, 0, true)), "{dot} at {t}");
        }
        // Up, it leaves from the dot.
        assert_eq!(pen(&mut m, 2.1), Some((40, 30, 1, false)), "{dot}");
    }
}

#[test]
fn writing_seeks_as_it_plays_and_ends_on_the_whole_board() {
    let src = WRITING.replace(
        " plan paintpen\n  { == == round cvi == round cvi == } { (none) == } ifelse",
        "",
    );
    assert_ne!(src, WRITING);
    let frames = |order: &[u64], fps: Option<f64>| -> Vec<Vec<u8>> {
        let mut m = Movie::load(
            &src,
            &Options {
                fps,
                ..Options::default()
            },
        )
        .unwrap();
        order
            .iter()
            .map(|k| m.render_frame(*k).unwrap().premultiplied.to_vec())
            .collect()
    };
    // The start, middle and end of a stroke, a lift and a pause.
    let at = [15, 30, 44, 45, 48, 60, 66, 80, 96, 110, 126, 149];
    let played = frames(&(0..150).collect::<Vec<_>>(), None);
    let mut back = at;
    back.reverse();
    for (k, f) in back.iter().zip(frames(&back, None)) {
        assert_eq!(f, played[*k as usize], "frame {k} sought");
    }
    let all = src
        .replace(
            "/scene { plan paintkept } def",
            "/scene { frame 0 eq { plan paintall } if } def",
        )
        .replace("/overlay { plan paintlive", "/overlay {");
    let board = Movie::load(&all, &Options::default())
        .unwrap()
        .render_frame(0)
        .unwrap()
        .premultiplied
        .to_vec();
    assert_eq!(played[149], board);
    assert_eq!(frames(&[299], Some(60.0))[0], board);
}

/// A /Path may move the coordinates it draws in. The tip is told in those
/// the plan is painted in, its heading too (#883).
#[test]
fn the_tip_is_where_a_moved_path_draws() {
    let src = "<< /Size [240 120] /Duration 4 >> animation
        /pkink use
        /p [
          << /At 0 /For 1 /Path { 100 50 translate 10 20 moveto 110 20 lineto } /Paint { pop } >>
          0.5
          << /For 1 /Path { 90 rotate 2 1 scale 0 0 moveto 50 0 lineto } /Paint { pop } >>
        ] paintplan def
        /told { round cvi 10 string cvs print ( ) print } def
        /scene {
          0.5 0.5 scale 7 9 translate
          p painttip { pop 3 1 roll exch told told told } if
          (| ) print
          p paintpen { pop pop exch told told } if
          (/ ) print
        } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    // On the first, on the way from it to the second, and on the second.
    for t in [0.5, 1.25, 2.0] {
        m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    }
    assert_eq!(
        m.take_output().trim(),
        "160 70 0 | 160 70 / | 168 56 / 0 50 90 | 0 50 /"
    );
}
