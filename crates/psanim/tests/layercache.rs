//! `cachedlayer` (#171): a procedure drawn once and kept as pixels. The
//! cache must never show: a frame is the same whether its pictures were
//! drawn now, kept from an earlier frame, evicted, never kept (budget 0),
//! sought cold, rendered in reverse or on several threads.

use psanim::{Movie, Options, render};

/// A reveal in the shape of chalk-proof's: strokes of many translucent
/// fills, each drawn whole under a clip that is the stretch of the path the
/// pen covered this step, kept from step to step. Then a translucent fill
/// over it in the same step, which rounds from the fill shadow the cache's
/// canvas swap leaves.
const STROKES: &str = "
/strokepath1 { 20 20 moveto 300 160 lineto } def
/strokepath2 { 30 150 moveto 100 20 220 20 290 150 curveto } def
/marks { % n seed -> many translucent discs along the current path
  /sd exch def /n exch def
  0 1 n 1 sub { n div pathpoint pop
      2 copy sd add 3 mul sin 3 mul add exch sd add 5 mul cos 3 mul add
      4 0 360 arc closepath } for
} def
/ink { % path-proc seed -> the whole stroke
  /s exch def
  0.9 0.95 1 setrgbcolor 0.35 setalpha
  dup exec 60 s marks fill
  0.6 setalpha newpath exec 30 s 7 add marks fill
} def
/reveal { % path-proc seed u0 u1
  /u1 exch def /u0 exch def /sd exch def /pp exch def
  u1 0 gt u0 1 lt and {
    gsave
      newpath pp u0 0 1 clamp u1 0 1 clamp trimpath
      14 setlinewidth 1 setlinecap 1 setlinejoin strokepath clip
      sd { newpath /pp load sd ink } cachedlayer
    grestore
  } if
} def
";

fn persistent(overlay: bool) -> String {
    format!(
        "<< /Size [320 180] /Duration 2 /FPS 12 /Persist true /Background [0.1 0.2 0.15] >> animation
{STROKES}
/scene {{
  /strokepath1 load 1 now dt sub 1.2 div now 1.2 div reveal
  /strokepath2 load 2 now dt sub 0.6 sub 1.2 div now 0.6 sub 1.2 div reveal
  0 0 0 setrgbcolor 0.03 setalpha 0 0 320 180 rectfill
}} def
{}",
        if overlay {
            "/overlay { 1 0 0 setrgbcolor now 100 mul 10 10 10 rectfill } def"
        } else {
            ""
        }
    )
}

fn pure() -> String {
    format!(
        "<< /Size [320 180] /Duration 2 /FPS 12 /Background [0.1 0.2 0.15] >> animation
{STROKES}
/scene {{
  /strokepath1 load 1 0 now 1.5 div reveal
  /strokepath2 load 2 0 now 0.5 sub 1.2 div reveal
  0 0 0 setrgbcolor 0.2 setalpha 40 40 100 60 rectfill
}} def"
    )
}

fn load(src: &str, budget: Option<usize>) -> Movie {
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    if let Some(b) = budget {
        m.set_layer_cache_bytes(b);
    }
    m
}

fn frames(m: &mut Movie, order: &[u64]) -> Vec<(u64, Vec<u8>)> {
    let mut out: Vec<(u64, Vec<u8>)> = order
        .iter()
        .map(|&k| {
            let f = m
                .render_frame(k)
                .unwrap_or_else(|e| panic!("frame {k}: {e}"));
            (k, f.premultiplied.to_vec())
        })
        .collect();
    out.sort_by_key(|f| f.0);
    out
}

fn every(
    src: &str,
    budget: Option<usize>,
    order: &[u64],
) -> (Vec<(u64, Vec<u8>)>, psanim::LayerCacheStats) {
    let mut m = load(src, budget);
    let f = frames(&mut m, order);
    (f, m.layer_cache_stats())
}

fn check_every_way(src: &str) {
    let n = load(src, None).meta().frames;
    let forward: Vec<u64> = (0..n).collect();
    let (played, stats) = every(src, None, &forward);
    assert!(stats.hits > 0, "the reveal must hit the cache: {stats:?}");
    assert!(stats.entries > 0);
    // Never kept: every picture drawn every time.
    let (none, s0) = every(src, Some(0), &forward);
    assert_eq!((s0.hits, s0.entries), (0, 0));
    assert!(played == none, "budget 0 differs from a warm cache");
    // A budget that holds about one stroke: evicted and drawn again mid-stroke.
    let (tight, st) = every(src, Some(60_000), &forward);
    assert!(st.bytes <= 60_000);
    assert!(played == tight, "a budget that evicts differs");
    // Backward, and each frame sought cold in a fresh movie.
    let backward: Vec<u64> = (0..n).rev().collect();
    assert!(
        played == every(src, None, &backward).0,
        "reverse order differs"
    );
    for k in [n / 3, n / 2, n - 1] {
        let cold = every(src, None, &[k]).0;
        assert!(
            cold[0].1 == played[k as usize].1,
            "frame {k} sought cold differs"
        );
    }
}

#[test]
fn a_persistent_reveal_is_the_same_however_it_is_reached() {
    check_every_way(&persistent(false));
    check_every_way(&persistent(true));
}

#[test]
fn a_pure_reveal_is_the_same_however_it_is_reached_and_on_any_thread_count() {
    let src = pure();
    check_every_way(&src);
    let n = load(&src, None).meta().frames;
    let idx: Vec<u64> = (0..n).collect();
    let collect = |threads| {
        let mut out = Vec::new();
        render::render_frames(&src, &Options::default(), &idx, threads, |r| {
            out.push(r.premultiplied);
            Ok(())
        })
        .unwrap_or_else(|e| panic!("{e}"));
        out
    };
    assert!(collect(1) == collect(4), "four threads differ from one");
}

#[test]
fn motion_blur_and_a_component_keep_it_the_same() {
    let blurred = pure().replace("/FPS 12", "/FPS 12 /MotionBlur 3");
    check_every_way(&blurred);
    // Two instances with different parameters and one key: each its own
    // picture, not the other's.
    let src = "<< /Size [200 100] /Duration 1 /FPS 4 /Background [0 0 0] >> animation
/dot << /Size [100 100]
  /Setup { /Hue 0 param /Hue exch def }
  /Scene { 0 0 100 100 rectclip /k { Hue 1 1 sethsbcolor 50 50 30 0 360 arc fill } cachedlayer } >> component
/red /dot << /Params << /Hue 0 >> >> instance
/blue /dot << /Params << /Hue 0.6 >> >> instance
/scene { /red << /Box [0 0 100 100] >> place /blue << /Box [100 0 100 100] >> place } def";
    let mut m = load(src, None);
    let f = m
        .render_frame(1)
        .unwrap_or_else(|e| panic!("{e}"))
        .premultiplied
        .to_vec();
    let px = |x: usize, y: usize| f[(y * 200 + x) * 4..(y * 200 + x) * 4 + 4].to_vec();
    assert_ne!(
        px(50, 50),
        px(150, 50),
        "the second instance drew the first's picture"
    );
    assert!(m.layer_cache_stats().entries >= 2);
}

fn scene(body: &str) -> String {
    format!(
        "<< /Size [100 60] /Duration 1 /FPS 6 /Background [1 1 1] >> animation
/scene {{ {body} }} def"
    )
}

fn error_of(src: &str, k: u64) -> psanim::Error {
    let mut m = load(src, None);
    for i in 0..k {
        m.render_frame(i).unwrap_or_else(|e| panic!("{e}"));
    }
    match m.render_frame(k) {
        Ok(_) => panic!("expected an error from\n{src}"),
        Err(e) => e,
    }
}

#[test]
fn a_body_that_reads_the_clock_or_rand_is_drawn_but_not_kept() {
    for body in [
        "/k { 0 0 1 setrgbcolor 10 10 now 40 mul 10 add 20 rectfill } cachedlayer",
        "/k { 0 0 1 setrgbcolor 10 10 rand 40 mod 10 add 20 rectfill } cachedlayer",
        "/k { 0 0 1 setrgbcolor 10 10 /x signal 40 mul 10 add 20 rectfill } cachedlayer",
        // A given time (#181) is not the clock, but the body follows it.
        "frame 2 mod { /k { 0 0 1 setrgbcolor 10 10 now 40 mul 10 add 20 rectfill } cachedlayer } attime",
    ] {
        let src = scene(body);
        let mut m = load(&src, None);
        let a: Vec<Vec<u8>> = (0..6)
            .map(|k| m.render_frame(k).unwrap().premultiplied.to_vec())
            .collect();
        let s = m.layer_cache_stats();
        assert_eq!((s.hits, s.entries), (0, 0), "{body}: {s:?}");
        let mut fresh = load(&src, Some(0));
        for (k, f) in a.iter().enumerate() {
            assert!(
                fresh.render_frame(k as u64).unwrap().premultiplied == &f[..],
                "{body}"
            );
        }
    }
    // What the body defines is forgotten: a kept picture defines nothing either.
    let src = scene(
        "/k { /x 1 def 0 setgray 0 0 5 5 rectfill } cachedlayer /x where { pop 1 } { 0 } ifelse ==",
    );
    let mut m = load(&src, None);
    m.render_frame(0).unwrap();
    m.render_frame(1).unwrap();
    assert_eq!(
        m.take_output().split_whitespace().collect::<Vec<_>>(),
        ["0", "0"]
    );
}

#[test]
fn misuse_is_an_error_that_names_the_word() {
    let e = error_of(&scene("{ 0 0 5 5 rectfill } { } cachedlayer"), 0);
    assert!(e.to_string().contains("key must be"), "{e}");
    let e = error_of(&scene("/k { 1 } cachedlayer"), 0);
    assert!(
        e.to_string().contains("operand stack as it found it"),
        "{e}"
    );
    let e = error_of(&scene("1 /k { pop } cachedlayer"), 0);
    assert!(
        e.to_string().contains("operand stack as it found it"),
        "{e}"
    );
}

#[test]
fn verification_finds_a_key_that_does_not_name_the_picture() {
    // The width comes from the frame, but the key does not say so.
    let src = scene("/w frame 10 mul 5 add def /k { 0 setgray 0 0 w 10 rectfill } cachedlayer");
    let mut m = load(&src, None);
    m.render_frame(0).unwrap();
    m.render_frame(1).unwrap(); // kept from frame 0: wrong, and unchecked
    m.set_layer_cache_verify(true);
    let e = m.render_frame(2).unwrap_err();
    assert!(e.to_string().contains("different picture"), "{e}");
    // A good key passes, and verifying changes no pixel.
    let good =
        scene("/w frame 10 mul 5 add def [/k w] { 0 setgray 0 0 w 10 rectfill } cachedlayer");
    let mut plain = load(&good, None);
    let mut checked = load(&good, None);
    checked.set_layer_cache_verify(true);
    for k in [0, 1, 1, 2, 0] {
        let a = plain.render_frame(k).unwrap().premultiplied.to_vec();
        assert!(checked.render_frame(k).unwrap().premultiplied == &a[..]);
    }
}

#[test]
fn an_opaque_picture_is_what_drawing_it_directly_gives() {
    let direct = scene(
        "0 0 50 60 rectclip 0.8 0.1 0.1 setrgbcolor 10 10 moveto 90 50 lineto 6 setlinewidth stroke",
    );
    let cached = scene(
        "0 0 50 60 rectclip /k { 0.8 0.1 0.1 setrgbcolor 10 10 moveto 90 50 lineto 6 setlinewidth stroke } cachedlayer",
    );
    let a = load(&direct, None)
        .render_frame(0)
        .unwrap()
        .premultiplied
        .to_vec();
    let mut m = load(&cached, None);
    assert!(m.render_frame(0).unwrap().premultiplied == &a[..]);
    assert!(m.render_frame(1).unwrap().premultiplied == &a[..]);
    assert_eq!(m.layer_cache_stats().hits, 1);
}

/// What the kept picture and the drawn one must agree on, frame by frame:
/// a movie rendered warm against each frame at budget 0.
fn same_warm_and_cold(src: &str, frames: u64) {
    let mut warm = load(src, None);
    let mut cold = load(src, Some(0));
    for k in 0..frames {
        let a = warm
            .render_frame(k)
            .unwrap_or_else(|e| panic!("{e}\n{src}"))
            .premultiplied
            .to_vec();
        let b = cold
            .render_frame(k)
            .unwrap_or_else(|e| panic!("{e}\n{src}"))
            .premultiplied
            .to_vec();
        assert!(a == b, "frame {k} differs warm and cold:\n{src}");
        assert_eq!(
            warm.take_output(),
            cold.take_output(),
            "frame {k} printed differently:\n{src}"
        );
    }
}

#[test]
fn what_the_body_inherits_is_in_the_key() {
    // The font, the dash and the time scope's length, set outside the body.
    for body in [
        "/Helvetica findfont frame 6 mul 10 add scalefont setfont /k { 0 setgray 10 20 moveto (X) show } cachedlayer",
        "[frame 2 add 3] 0 setdash /k { 0 setgray 4 setlinewidth 5 30 moveto 95 30 lineto stroke } cachedlayer",
        "0 frame 1 add { /k { 0 setgray 0 0 span 20 mul 10 rectfill } cachedlayer } during",
        "0 frame 2 mod 1 add { /k { 0 setgray 0 0 span 20 mul 10 rectfill } cachedlayer } during",
    ] {
        same_warm_and_cold(&scene(body), 6);
    }
    // A font reencoded under the same name and size: (A) shows as B.
    same_warm_and_cold(
        &scene("/Helvetica findfont 20 scalefont dup length dict copy dup /Encoding 2 copy get 256 array copy dup 65 /B put put
                /re exch def /Helvetica findfont 20 scalefont /pl exch def
                frame 2 mod 0 eq { pl } { re } ifelse setfont
                /k { 0 setgray 10 10 moveto (A) show } cachedlayer"),
        4,
    );
    // Two components alike in every setting, drawing different things under one key.
    let src = "<< /Size [200 100] /Duration 1 /FPS 4 /Background [0 0 0] >> animation
/red << /Size [100 100] /Scene { /k { 1 0 0 setrgbcolor 20 20 60 60 rectfill } cachedlayer } >> component
/blue << /Size [100 100] /Scene { /k { 0 0 1 setrgbcolor 20 20 60 60 rectfill } cachedlayer } >> component
/scene { /red << /Box [0 0 100 100] >> place /blue << /Box [0 0 100 100] >> place } def";
    same_warm_and_cold(src, 4);
    let mut m = load(src, None);
    m.set_layer_cache_verify(true);
    m.render_frame(0).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn rand_goes_on_as_if_the_body_had_not_run() {
    same_warm_and_cold(
        &scene("1 srand /k { 1 srand } cachedlayer 2 srand /k { 1 srand } cachedlayer rrand =="),
        3,
    );
    same_warm_and_cold(
        &scene("frame srand /k { 0 setgray 0 0 9 9 rectfill } cachedlayer rand 7 mod =="),
        3,
    );
    // A body that saves and restores the seed around its own draws.
    same_warm_and_cold(
        &scene(
            "frame srand /k { rrand 0 setgray 0 0 rand 70 mod 10 add 20 rectfill srand } cachedlayer",
        ),
        4,
    );
}

#[test]
fn the_body_sees_its_callers_operands_and_must_close_what_it_opens() {
    same_warm_and_cold(
        &scene("20 /k { 0 setgray dup 0 0 3 -1 roll 10 rectfill } cachedlayer pop"),
        3,
    );
    let e = error_of(&scene("/k { 1 dict begin } cachedlayer end"), 0);
    assert!(
        e.to_string().contains("dictionary stack as it found it"),
        "{e}"
    );
    // The same number of dictionaries on the stack, but not the same ones:
    // depth alone would call this balanced.
    let e = error_of(
        &scene("1 dict begin /k { end 1 dict begin } cachedlayer end"),
        0,
    );
    assert!(e.to_string().contains("not the same ones"), "{e}");
    // Both of two replaced.
    let e = error_of(
        &scene(
            "1 dict begin 1 dict begin /k { end end 1 dict begin 1 dict begin } cachedlayer end end",
        ),
        0,
    );
    assert!(e.to_string().contains("not the same ones"), "{e}");
    // The same two dictionaries, in the other order.
    let swap = "/da 1 dict def /db 1 dict def da begin db begin";
    let e = error_of(
        &scene(&format!(
            "{swap} /k {{ end end db begin da begin }} cachedlayer end end"
        )),
        0,
    );
    assert!(e.to_string().contains("not the same ones"), "{e}");
    // The same dictionary closed and opened again is the same stack.
    same_warm_and_cold(
        &scene(&format!(
            "{swap} /k {{ end db begin 0 0 9 9 rectfill }} cachedlayer end end"
        )),
        3,
    );
    // A body that opens and closes its own dictionary is balanced.
    same_warm_and_cold(
        &scene("1 dict begin /k { 2 dict begin 0 0 9 9 rectfill end } cachedlayer end"),
        3,
    );
    let e = error_of(&scene("/k { beginlayer 0 0 5 5 rectfill } cachedlayer"), 0);
    assert!(e.to_string().contains("left a layer open"), "{e}");
}

/// Each frame's steps under a step cap (`None` where the frame failed),
/// rendering `order` on one movie (or each frame on a fresh one, a cold
/// seek), with `budget` bytes of cache and verification on or off.
fn steps_in(
    src: &str,
    max_steps: u64,
    order: &[u64],
    fresh: bool,
    budget: Option<usize>,
    verify: bool,
) -> Vec<(u64, Option<u64>)> {
    let mut opts = Options::default();
    opts.budget.frame = psanim::Limits::none().with_max_steps(max_steps);
    let open = || {
        let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("{e}"));
        if let Some(b) = budget {
            m.set_layer_cache_bytes(b);
        }
        m.set_layer_cache_verify(verify);
        m
    };
    let mut m = open();
    let mut out: Vec<(u64, Option<u64>)> = order
        .iter()
        .map(|&k| {
            if fresh {
                m = open();
            }
            let ok = m.render_frame(k).is_ok();
            (k, ok.then(|| m.last_frame_steps()))
        })
        .collect();
    out.sort();
    out
}

#[test]
fn what_a_frame_is_charged_does_not_depend_on_what_the_cache_holds() {
    // #545: a kept picture is charged what drawing it cost, so a step cap
    // passes or fails the same frames however they are reached.
    let src = pure();
    let n = load(&src, None).meta().frames;
    let forward: Vec<u64> = (0..n).collect();
    let backward: Vec<u64> = (0..n).rev().collect();
    let roomy = 1 << 40;
    let played = steps_in(&src, roomy, &forward, false, None, false);
    assert!(played.iter().all(|f| f.1.is_some()), "{played:?}");
    for (what, got) in [
        (
            "in reverse",
            steps_in(&src, roomy, &backward, false, None, false),
        ),
        (
            "each a cold seek",
            steps_in(&src, roomy, &forward, true, None, false),
        ),
        (
            "never kept",
            steps_in(&src, roomy, &forward, false, Some(0), false),
        ),
        (
            "evicting",
            steps_in(&src, roomy, &forward, false, Some(60_000), false),
        ),
        (
            "verified (check)",
            steps_in(&src, roomy, &forward, false, None, true),
        ),
    ] {
        assert_eq!(got, played, "{what}");
    }
    let mut opts = Options::default();
    opts.budget.frame = psanim::Limits::none().with_max_steps(roomy);
    let mut on4 = Vec::new();
    render::render_frames(&src, &opts, &forward, 4, |r| {
        on4.push((r.index, Some(r.steps)));
        Ok(())
    })
    .unwrap_or_else(|e| panic!("{e}"));
    on4.sort();
    assert_eq!(on4, played, "on four threads");

    // A cap below what drawing the strokes costs: the frames that show
    // them fail in every order, the others pass in every order.
    let most = played.iter().filter_map(|f| f.1).max().unwrap();
    let least = played.iter().filter_map(|f| f.1).min().unwrap();
    let tight = (most + least) / 2;
    let a = steps_in(&src, tight, &forward, false, None, false);
    let fails: Vec<u64> = a.iter().filter(|f| f.1.is_none()).map(|f| f.0).collect();
    assert!(!fails.is_empty() && fails.len() < a.len(), "{a:?}");
    assert_eq!(
        steps_in(&src, tight, &backward, false, None, false),
        a,
        "in reverse"
    );
    assert_eq!(
        steps_in(&src, tight, &forward, true, None, false),
        a,
        "cold"
    );
}
