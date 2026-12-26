//! End-to-end tests of the engine: PostScript in, pixels and metadata out.

use psanim::{Error, Mode, MotionBlur, Movie, Options, Param, Phase, Scale};

const HEAD: &str = "<< /Size [64 48] /Duration 2 /FPS 10 /Background [0 0 0] >> animation\n";

fn load(body: &str) -> Movie {
    Movie::load(&format!("{HEAD}{body}"), &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

fn load_err(source: &str) -> Error {
    match Movie::load(source, &Options::default()) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e,
    }
}

/// Run `expr` (which leaves one number) inside a scene at frame `k` and
/// return the number, by drawing it: the value is written into the red
/// channel of the whole frame as value/scale.
fn eval_at(setup: &str, expr: &str, k: u64) -> f64 {
    let src = format!(
        "{HEAD}{setup}\n/scene {{ {expr} 1000 div 0.5 add dup 0 lt {{ pop 0 }} if dup 1 gt {{ pop 1 }} if
          0 0 setrgbcolor 0 0 64 48 rectfill }} def"
    );
    // 8 bits of red is too coarse; print the value instead.
    let _ = src;
    let src =
        format!("{HEAD}{setup}\n/scene {{ /psanim.probe {expr} store }} def /psanim.probe 0 def");
    // `store` into a setup-defined name would be rolled back with the frame,
    // so read it out through the canvas instead: encode in three channels.
    let _ = src;
    let src = format!(
        "{HEAD}{setup}
         /emit {{ % v -> paints v as 24-bit fixed point (v in -8388..8388, 1/1000 units)
           1000 mul round cvi 8388608 add
           dup 65536 idiv 255 div exch dup 256 idiv 256 mod 255 div exch 256 mod 255 div
           setrgbcolor 0 0 64 48 rectfill }} def
         /scene {{ {expr} emit }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let f = m.render_frame(k).unwrap_or_else(|e| panic!("{e}"));
    let p = &f.premultiplied[..3];
    let raw = (i64::from(p[0]) << 16) | (i64::from(p[1]) << 8) | i64::from(p[2]);
    (raw - 8_388_608) as f64 / 1000.0
}

fn px(frame: &psanim::Frame, x: u32, y: u32) -> [u8; 4] {
    let o = ((y * frame.width + x) * 4) as usize;
    frame.premultiplied[o..o + 4].try_into().unwrap()
}

#[test]
fn declaration_becomes_metadata() {
    let m = Movie::load(
        "<< /Size [320 180] /Duration 2.5 /FPS 24 /Seed 9 /Title (Dawn) /Loop true
            /Background [1 0.5 0] >> animation
         /scene { } def",
        &Options::default(),
    )
    .unwrap();
    let meta = m.meta();
    assert_eq!((meta.width, meta.height), (320, 180));
    assert_eq!((meta.pixel_width, meta.pixel_height), (320, 180));
    assert_eq!(meta.frames, 60);
    assert_eq!(meta.seed, 9);
    assert_eq!(meta.title.as_deref(), Some("Dawn"));
    assert!(meta.looping);
    assert_eq!(meta.mode, Mode::Pure);
    assert_eq!(meta.background, Some([1.0, 0.5, 0.0]));
    assert_eq!(meta.to_json()["frames"], 60);
    assert_eq!(meta.time_of(12), 0.5);
    assert_eq!(meta.frame_at(0.51), 12);
    assert_eq!(meta.frame_at(99.0), 59);
}

#[test]
fn options_override_the_declaration() {
    let opts = Options {
        scale: Scale::Width(32),
        fps: Some(5.0),
        duration: Some(1.0),
        seed: Some(77),
        ..Options::default()
    };
    let mut m = Movie::load(&format!("{HEAD}/scene {{ }} def"), &opts).unwrap();
    let meta = m.meta().clone();
    assert_eq!(
        (meta.pixel_width, meta.pixel_height, meta.scale),
        (32, 24, 0.5)
    );
    assert_eq!((meta.frames, meta.seed), (5, 77));
    let f = m.render_frame(0).unwrap();
    assert_eq!((f.width, f.height), (32, 24));
    assert_eq!(f.premultiplied.len(), 32 * 24 * 4);
}

#[test]
fn a_program_without_a_declaration_gets_the_defaults() {
    let m = Movie::load(
        "/scene { } def",
        &Options {
            scale: Scale::Factor(0.1),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(
        (
            m.meta().width,
            m.meta().height,
            m.meta().fps,
            m.meta().duration
        ),
        (1280, 720, 30.0, 5.0)
    );
}

#[test]
fn background_is_painted_and_transparent_is_transparent() {
    let mut m = Movie::load(
        "<< /Size [8 8] /Background [1 0 0] >> animation /scene { } def",
        &Options::default(),
    )
    .unwrap();
    assert_eq!(px(&m.render_frame(0).unwrap(), 3, 3), [255, 0, 0, 255]);
    let mut m = Movie::load(
        "<< /Size [8 8] /Background /transparent >> animation
         /scene { 0 1 0 setrgbcolor 0 0 4 8 rectfill } def",
        &Options::default(),
    )
    .unwrap();
    let f = m.render_frame(0).unwrap();
    assert_eq!(px(&f, 1, 1), [0, 255, 0, 255]);
    assert_eq!(px(&f, 6, 1), [0, 0, 0, 0]);
    // PNG keeps the alpha.
    assert_eq!(&f.to_png()[1..4], b"PNG");
    assert_eq!(f.to_rgba8()[..4], [0, 255, 0, 255]);
}

#[test]
fn pngs_carry_pixels_only() {
    // PSCat 0.8.0's `Page::to_png` writes `Software = pscat X.Y.Z`; psanim's
    // PNGs leave every text chunk out, so a PSCat upgrade that changes no
    // pixel changes no byte.
    let mut m = load("/scene { 0 0 1 setrgbcolor 0 0 4 4 rectfill } def");
    let png = m.render_frame(0).unwrap().to_png();
    for chunk in [b"tEXt", b"iTXt", b"zTXt"] {
        assert!(!png.windows(4).any(|w| w == chunk), "{chunk:?}");
    }
    let page = psanim::Page::transparent(4, 4).unwrap();
    let sheet = psanim::encode_png(&page).unwrap();
    assert!(!sheet.windows(4).any(|w| w == b"tEXt"));
}

#[test]
fn frames_are_time_addressable() {
    let mut m = load(
        "/n 0 def
         /scene { /n n 1 add def   % a mutation every frame: rolled back
           32 24 translate now 180 mul rotate 1 1 1 setrgbcolor -20 -3 40 6 rectfill
           rand 1000 mod 100 div 0 moveto 2 2 rlineto stroke } def",
    );
    let in_order: Vec<Vec<u8>> = (0..20)
        .map(|k| m.render_frame(k).unwrap().premultiplied.to_vec())
        .collect();
    assert_ne!(in_order[0], in_order[1]);
    for k in [19, 0, 7, 7, 3, 12] {
        assert_eq!(
            m.render_frame(k).unwrap().premultiplied,
            &in_order[k as usize][..],
            "frame {k}"
        );
    }
    // A second movie from the same source agrees: nothing depends on the
    // process or on what was rendered before.
    let mut again = load(
        "/n 0 def
         /scene { /n n 1 add def
           32 24 translate now 180 mul rotate 1 1 1 setrgbcolor -20 -3 40 6 rectfill
           rand 1000 mod 100 div 0 moveto 2 2 rlineto stroke } def",
    );
    assert_eq!(
        again.render_frame(13).unwrap().premultiplied,
        &in_order[13][..]
    );
}

#[test]
fn scene_gets_the_time_on_the_stack_and_from_now() {
    assert_eq!(eval_at("", "now", 5), 0.5);
    assert_eq!(eval_at("", "now", 5), 0.5);
    assert_eq!(eval_at("", "globaltime", 15), 1.5);
    assert_eq!(eval_at("", "frame", 7), 7.0);
    assert_eq!(eval_at("", "progress", 5), 0.25);
    assert_eq!(
        eval_at("", "duration fps add dt add width add height add", 0),
        2.0 + 10.0 + 0.1 + 64.0 + 48.0
    );
    assert_eq!(eval_at("", "span", 0), 2.0);
}

#[test]
fn a_scene_must_leave_the_stack_empty() {
    // An operand nothing used is reported, with its value: it is usually
    // the trace of a mistake that would otherwise draw the wrong thing.
    let mut m = load("/scene { 7 1 setgray 0 0 64 48 rectfill } def");
    let e = m.render_frame(3).unwrap_err();
    assert_eq!(e.kind, "stackleft");
    assert_eq!(
        e.phase,
        Phase::Frame {
            index: 3,
            time: 0.3
        }
    );
    assert!(e.message.contains("`scene` left 1 operand"), "{e}");
    assert!(e.hint.unwrap().contains("`now`"));
    // One operand short is now an error too, where the old contract
    // (the time passed as an operand) let it eat the engine's value.
    let mut m = load("/scene { 0.5 0.25 between pop } def");
    assert_eq!(m.render_frame(0).unwrap_err().kind, "stackunderflow");
    // The movie is still usable.
    let mut ok = load("/scene { 1 setgray 0 0 64 48 rectfill } def");
    assert!(ok.render_frame(0).is_ok());
    // The same for a step.
    let mut m = Movie::load(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation /step { 42 } def /scene { } def",
        &Options::default(),
    )
    .unwrap();
    let e = m.render_frame(2).unwrap_err();
    assert_eq!(
        (e.kind.as_str(), e.stack.as_slice()),
        ("stackleft", &["42".to_string()][..])
    );
    assert!(matches!(e.phase, Phase::Step { tick: 0, .. }));
}

/// The message of the `stackleft` frame `index` of `source` fails with.
fn stackleft(source: &str, index: u64) -> String {
    let mut m = Movie::load(source, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let e = m.render_frame(index).unwrap_err();
    assert_eq!(e.kind, "stackleft", "{e}");
    e.message
}

#[test]
fn a_stackleft_names_the_procedure_that_returned_it() {
    let head = "<< /Size [64 48] /Duration 1 /FPS 10 >> animation ";
    // The innermost procedure that returned more than it took, and the
    // outermost one the value came back out of.
    let m = stackleft(
        &format!(
            "{head}/label {{ 7 }} def /box {{ 0 0 4 4 rectfill }} def /drawall {{ box label }} def /scene {{ drawall }} def"
        ),
        0,
    );
    assert_eq!(
        m,
        "`scene` left 1 operand on the stack; `label` returned with 1 more operand than it was called with (called from `drawall`)"
    );
    // `arc` handed the six operands of artkit's `ellipsearc` (#721): one is
    // left by every pass, and the scene that drew it fails.
    let m = stackleft(
        &format!(
            "{head}/gs {{ 3 {{ newpath 58 52 24 24 60 200 arc stroke }} repeat }} def /scene {{ gs }} def"
        ),
        0,
    );
    assert_eq!(
        m,
        "`scene` left 3 operands on the stack; `gs` returned with 3 more operands than it was called with"
    );
    // A helper whose values its caller took is not blamed for what the
    // caller left in their place.
    let m = stackleft(
        &format!("{head}/pt {{ 3 4 }} def /bad {{ pt moveto 9 }} def /scene {{ bad }} def"),
        0,
    );
    assert!(
        m.ends_with("; `bad` returned with 1 more operand than it was called with"),
        "{m}"
    );
    // Nor for what the scene pushed itself: the message says no more.
    let m = stackleft(
        &format!("{head}/pt {{ 3 4 }} def /scene {{ pt moveto 9 }} def"),
        0,
    );
    assert_eq!(m, "`scene` left 1 operand on the stack");
    // A procedure that takes its operands and returns one is not a culprit;
    // the lowest value a procedure returned more than it took is named.
    let m = stackleft(
        &format!("{head}/sum {{ add }} def /two {{ 1 2 }} def /scene {{ 5 1 2 sum two }} def"),
        0,
    );
    assert!(
        m.ends_with("; `two` returned with 2 more operands than it was called with"),
        "{m}"
    );
    // A call that never returned (an `exit` through it) is dropped, and a
    // recursive one is matched to its own return.
    let m = stackleft(
        &format!(
            "{head}/brk {{ exit }} def /down {{ dup 0 gt {{ 1 sub down }} {{ pop 6 6 }} ifelse }} def /scene {{ {{ brk }} loop 2 down }} def"
        ),
        0,
    );
    assert!(
        m.ends_with("; `down` returned with 1 more operand than it was called with"),
        "{m}"
    );
    // A step, and a movie with a library loaded (whose words are not the
    // movie's own and are not wrapped).
    let m = stackleft(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation /pkmotion use /helper { 42 } def /step { helper } def /scene { } def",
        2,
    );
    assert!(
        m.starts_with("`step` left 1 operand on the stack; `helper` returned with 1 more"),
        "{m}"
    );
    // A string is told by its text: the one `show` took is not the one the
    // scene left.
    let m = stackleft(
        &format!(
            "{head}/title {{ (Hello) }} def /scene {{ /Helvetica 9 selectfont 0 0 moveto title show (stray) }} def"
        ),
        0,
    );
    assert_eq!(m, "`scene` left 1 operand on the stack");
    // A name that is not ASCII.
    let m = stackleft(
        &format!("{head}/étiquette {{ 7 }} def /scene {{ étiquette }} def"),
        0,
    );
    assert!(
        m.ends_with("; `étiquette` returned with 1 more operand than it was called with"),
        "{m}"
    );
    // When the wrapped pass does not fail the same way (here the program
    // looks inside its own procedure), the message is the plain one.
    let mut m = load("/pts { 1 2 3 } def /scene { /pts load length } def");
    let e = m.render_frame(0).unwrap_err();
    assert_eq!(
        (e.message.as_str(), e.stack.as_slice()),
        (
            "`scene` left 1 operand on the stack",
            &["3".to_string()][..]
        )
    );
    // The scene of a simulation, and the overlay of a persistent movie.
    let m = stackleft(
        "<< /Size [8 8] /Duration 1 /FPS 10 >> animation /n 0 def /step { /n n 1 add def } def /leak { n } def /scene { leak } def",
        3,
    );
    assert!(
        m.starts_with("`scene` left 1 operand on the stack; `leak` returned"),
        "{m}"
    );
    let m = stackleft(
        "<< /Size [8 8] /Duration 1 /FPS 10 /Persist true >> animation /leak { 1 } def /scene { } def /overlay { leak } def",
        2,
    );
    assert!(
        m.starts_with("`overlay` left 1 operand on the stack; `leak` returned"),
        "{m}"
    );
    // The same values left by another procedure in another frame are
    // looked into again, not taken for the first frame's.
    let mut m = load("/a { 1 } def /b { 1 } def /scene { frame 0 eq { a } { b } ifelse } def");
    assert!(
        m.render_frame(0)
            .unwrap_err()
            .message
            .contains("`a` returned")
    );
    assert!(
        m.render_frame(1)
            .unwrap_err()
            .message
            .contains("`b` returned")
    );
    // And the same frame after a signal changed.
    let mut m =
        load("/a { 1 } def /b { 1 } def /scene { /level signal 0 gt { a } { b } ifelse } def");
    m.set_signal("level", 1.0);
    assert!(
        m.render_frame(0)
            .unwrap_err()
            .message
            .contains("`a` returned")
    );
    m.set_signal("level", 0.0);
    assert!(
        m.render_frame(0)
            .unwrap_err()
            .message
            .contains("`b` returned")
    );
    // A frame that works draws the same as it ever did: nothing is wrapped
    // unless a frame left operands.
    let mut ok = load("/sq { 0 0 4 4 rectfill } def /scene { 1 setgray sq } def");
    assert!(ok.render_frame(0).is_ok());
}

#[test]
fn what_a_program_prints_is_collected() {
    let mut m = load("(setup says hi) = /scene { frame 2 eq { now == (x) print } if } def");
    assert_eq!(m.take_output(), "setup says hi\n");
    m.render_frame(1).unwrap();
    assert_eq!(m.take_output(), "");
    m.render_frame(2).unwrap();
    assert_eq!(m.take_output(), "0.2\nx");
    assert_eq!(m.take_output(), "");
}

#[test]
fn printed_output_cut_at_64_kb_says_so() {
    // 3000 lines of 41 bytes: about 120 KB, twice what is kept.
    let mut m =
        load("/scene { 1 1 3000 { pop (0123456789012345678901234567890123456789) = } for } def");
    assert_eq!(
        m.take_printed(),
        psanim::Printed::default(),
        "setup printed nothing"
    );
    m.render_frame(0).unwrap();
    let p = m.take_printed();
    assert!(p.truncated);
    assert!(p.text.ends_with("[output truncated at 64 KB]\n"));
    let marker = "\n[output truncated at 64 KB]\n".len();
    assert!(
        p.text.len() <= 64 * 1024 + marker,
        "{} bytes kept",
        p.text.len()
    );
    assert!(p.text.len() > 64 * 1024 - 64, "most of the 64 KB is kept");
    // Each collection starts fresh: a short print afterwards is whole.
    m.render_frame(1).unwrap();
    let p = m.take_printed();
    assert!(p.truncated, "the second frame prints as much again");
    let mut quiet = load("/scene { frame 1 eq { (short) = } if } def");
    quiet.render_frame(0).unwrap();
    assert!(!quiet.take_printed().truncated);
    quiet.render_frame(1).unwrap();
    assert_eq!(
        quiet.take_printed(),
        psanim::Printed {
            text: "short\n".into(),
            truncated: false
        }
    );
}

#[test]
fn printed_output_under_the_limit_is_whole() {
    let mut m =
        load("/scene { 1 1 1000 { pop (0123456789012345678901234567890123456789) = } for } def");
    m.render_frame(0).unwrap();
    let p = m.take_printed();
    assert!(!p.truncated);
    assert_eq!(p.text.len(), 1000 * 41);
    assert!(!p.text.contains("truncated"));
}

#[test]
fn printed_output_in_setup_is_cut_too() {
    let mut m =
        load("1 1 3000 { pop (0123456789012345678901234567890123456789) = } for /scene { } def");
    let p = m.take_printed();
    assert!(p.truncated);
    assert!(p.text.ends_with("[output truncated at 64 KB]\n"));
    assert!(p.text.len() <= 64 * 1024 + 40);
    // `take_output` gives the same text.
    let mut m2 =
        load("1 1 3000 { pop (0123456789012345678901234567890123456789) = } for /scene { } def");
    assert_eq!(m2.take_output(), p.text);
}

/// A clock that advances 0.1 s each time it is read: whatever it times
/// looks like it took 0.1 s.
fn slow_clock() -> f64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TICKS: AtomicU64 = AtomicU64::new(0);
    TICKS.fetch_add(1, Ordering::SeqCst) as f64 * 0.1
}

/// A clock that advances a millisecond each time it is read.
fn fast_clock() -> f64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TICKS: AtomicU64 = AtomicU64::new(0);
    TICKS.fetch_add(1, Ordering::SeqCst) as f64 * 0.001
}

fn meta_with_clock(source: &str, clock: Option<fn() -> f64>) -> psanim::Meta {
    let options = Options {
        clock,
        ..Options::default()
    };
    Movie::load(source, &options)
        .unwrap_or_else(|e| panic!("{e}"))
        .meta()
        .clone()
}

#[test]
fn a_slow_preamble_is_measured_and_warned_about() {
    let src = format!("/helper {{ 1 add }} def\n{HEAD}/scene {{ }} def");
    let slow = meta_with_clock(&src, Some(slow_clock));
    assert!(slow.preamble_seconds.unwrap() > psanim::PREAMBLE_WARN_SECONDS);
    assert!(!slow.preamble_printed);
    let w = slow.preamble_warning().expect("a remark");
    assert!(
        w.contains("before `animation`") && w.contains("runs twice"),
        "{w}"
    );
    // What a computed declaration needs stays; only the rest moves.
    assert!(
        w.contains("computed from") && w.contains("the rest after `animation`"),
        "{w}"
    );
    // The meta JSON carries both facts.
    assert!(slow.to_json()["preamble_ms"].as_f64().unwrap() > 50.0);
    assert_eq!(slow.to_json()["preamble_printed"], false);
}

#[test]
fn a_quick_quiet_preamble_is_not_warned_about() {
    let src = format!("/helper {{ 1 add }} def\n{HEAD}/scene {{ }} def");
    let m = meta_with_clock(&src, Some(fast_clock));
    assert!(m.preamble_seconds.unwrap() < psanim::PREAMBLE_WARN_SECONDS);
    assert_eq!(m.preamble_warning(), None);
    // Without a clock nothing is measured, and nothing is warned about.
    let m = meta_with_clock(&src, None);
    assert_eq!(m.preamble_seconds, None);
    assert_eq!(m.preamble_warning(), None);
    // A program with no `animation` has no preamble.
    let m = meta_with_clock("/scene { } def", Some(slow_clock));
    assert_eq!(m.preamble_seconds, None);
    assert_eq!(m.preamble_warning(), None);
    // Code after `animation` is not the preamble, however slow.
    let m = meta_with_clock(
        &format!("{HEAD}1 1 100000 {{ pop }} for /scene {{ }} def"),
        None,
    );
    assert_eq!(m.preamble_warning(), None);
}

/// The probe pass prints it too; only the real pass's output is shown, so
/// nothing is doubled and there is nothing to warn about.
#[test]
fn what_is_printed_before_animation_is_shown_once_and_not_warned_about() {
    let src = format!("(preamble) =\n{HEAD}(setup) =\n/scene {{ }} def");
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    assert!(m.meta().preamble_printed);
    assert_eq!(m.meta().preamble_warning(), None);
    assert_eq!(m.take_output(), "preamble\nsetup\n");
    // Printing after `animation` alone is not the preamble's.
    let src = format!("{HEAD}(setup) =\n/scene {{ }} def");
    let m = Movie::load(&src, &Options::default()).unwrap();
    assert!(!m.meta().preamble_printed);
    // A component made up there prints once an instance, not twice (#90).
    let component =
        "/c << /Size [64 48] /Duration 2 /Setup { (component) = } /Scene { } >> component\n";
    let src = format!(
        "{component}/d /c << >> instance\n\
         << /Size [64 48] /Duration /c componentduration /FPS 10 >> animation\n/scene {{ }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    assert_eq!(m.meta().preamble_warning(), None);
    assert_eq!(m.take_output(), "component\ncomponent\n");
}

/// Code above `animation` sees the movie the declaration makes, not the
/// probe pass's defaults, and a playlist, which takes the canvas's size
/// where it is defined, depends on it (#79: the reason the declaration is
/// not applied in place).
#[test]
fn code_before_animation_sees_the_declared_movie() {
    let src = "[ width height fps duration movieseed ] ==
        << /Size [320 200] /FPS 12 /Duration 3 /Seed 9 >> animation /scene { } def";
    let mut m = Movie::load(src, &Options::default()).unwrap();
    assert_eq!(m.take_output(), "[320.0 200.0 12.0 3.0 9]\n");
}

/// The declaration of a movie that computes `length` above `animation`, loaded
/// with a `/Seed` of its own (or none) and with a seed asked for (or none).
/// What the frames would get is `real`: the same expression, printed by the
/// pass that draws them.
fn seeded(length: &str, declared: Option<i64>, asked: Option<i64>) -> (Movie, f64) {
    let declared = declared.map_or(String::new(), |s| format!("/Seed {s} "));
    let src = format!(
        "/len {length} def len =
        << /Size [64 48] /FPS 10 /Duration len /Cues [ [len 2 div /tick] ] {declared}>> animation
        /scene {{ }} def"
    );
    let opts = Options {
        seed: asked,
        ..Options::default()
    };
    let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{length}: {e}"));
    let real = m.take_output().trim().parse().unwrap();
    (m, real)
}

/// Lengths of 1 to 3 seconds from each source of randomness a program has.
const RANDOM_LENGTHS: [&str; 4] = [
    "movieseed 97 mod 97 div 2 mul 1 add",
    "[3 4] hash01 2 mul 1 add",
    "rand 1000 mod 500 div 1 add",
    "(a line to type) movieseed << >> typingplan planlength",
];
const NOISE_LENGTH: &str = "3.7 1.3 gnoise2 2 add";

/// A seed asked for reaches the declaration, a declared `/Seed` or not, so
/// the film is as long as what its frames draw (#781).
#[test]
fn a_length_from_random_numbers_follows_the_seed_asked_for() {
    for length in RANDOM_LENGTHS.into_iter().chain([NOISE_LENGTH]) {
        let mut seen = Vec::new();
        for seed in [1, 2, 7, 1234, -5] {
            for declared in [None, Some(3)] {
                let (m, real) = seeded(length, declared, Some(seed));
                let meta = m.meta();
                assert_eq!(meta.seed, seed);
                assert!((meta.duration - real).abs() < 1e-4, "{length}, {seed}");
                assert!((meta.cues[0].t - real / 2.0).abs() < 1e-4, "{length}");
                assert_eq!(m.seed_note(), None, "{length}, {seed}");
                seen.push(meta.duration);
            }
        }
        seen.dedup();
        assert_eq!(seen.len(), 5, "{length}: {seen:?}");
    }
}

/// With no seed asked for, the declaration is read at seed 1 as it always
/// was, a `/Seed` in it or not: it is not known before the pass has read it.
#[test]
fn without_a_seed_asked_for_the_declaration_is_read_at_seed_1() {
    for length in RANDOM_LENGTHS {
        let one = seeded(length, None, Some(1)).0.meta().clone();
        let (plain, real) = seeded(length, None, None);
        assert_eq!(*plain.meta(), one, "{length}");
        assert!((one.duration - real).abs() < 1e-4, "{length}");
        assert_eq!(plain.seed_note(), None, "{length}");

        let (own, real) = seeded(length, Some(7), None);
        assert_eq!(own.meta().seed, 7);
        assert_eq!(own.meta().duration, one.duration, "{length}");
        // Its frames use seed 7, and `check` says what that comes to.
        assert!((one.duration - real).abs() > 0.02, "{length}");
        let note = own.seed_note().expect(length);
        assert!(
            note.contains("/Seed 7")
                && note.contains(&format!("{:.3} s, and {real:.3} s at seed 7", one.duration))
                && note.contains("/Cues")
                && !note.contains("/Cuts"),
            "{length}, {real}: {note}"
        );
        let asked = seeded(length, Some(7), Some(7)).0;
        assert!((asked.meta().duration - real).abs() < 1e-4, "{length}");
    }
    // The noise operators start at 0 there, a new interpreter's state, and
    // at 1 in the frames: `noiseseed` above `animation` settles both.
    let zero = seeded(NOISE_LENGTH, None, Some(0)).0;
    let (plain, real) = seeded(NOISE_LENGTH, None, None);
    assert_eq!(plain.meta().duration, zero.meta().duration);
    assert!((plain.meta().duration - real).abs() > 1e-3);
    let (own, real) = seeded(&format!("5 noiseseed {NOISE_LENGTH}"), None, None);
    assert!((own.meta().duration - real).abs() < 1e-4);
    // A length that is not random has nothing to say, whatever the seed is.
    assert_eq!(seeded("2.5", Some(7), None).0.seed_note(), None);
}

/// `reelduration` above `animation` reads clips whose lengths are random.
#[test]
fn a_reel_of_random_lengths_follows_the_seed_asked_for() {
    let reel = "/r [ [ [5] hash01 1 add { } ] [ [6] hash01 1 add { } ] ] def r reelduration";
    let at = |seed| {
        let (m, real) = seeded(reel, None, Some(seed));
        assert!((m.meta().duration - real).abs() < 1e-4);
        m.meta().duration
    };
    assert_ne!(at(1), at(7));
}

/// A bad declaration fails there: nothing after it has run.
#[test]
fn a_bad_declaration_is_reported_before_the_code_after_it() {
    let src = "<< /Size [320 200] /Fps 12 >> animation nosuchword";
    let e = Movie::load(src, &Options::default()).err().unwrap();
    assert!(e.to_string().contains("unknown key /Fps"), "{e}");
}

#[test]
fn globally_reads_movie_time_inside_a_scope() {
    assert_eq!(
        eval_at("", "-1 0.5 2 { pop { now } globally } during", 9),
        0.9
    );
    assert_eq!(
        eval_at(
            "",
            "-1 0.5 2 { pop { 0 2 /linear tween } globally } during",
            10
        ),
        0.5
    );
    // ...and the scope it was called from is back afterwards.
    assert_eq!(
        eval_at("", "-1 0.5 2 { pop { } globally now } during", 9),
        0.4
    );
}

#[test]
fn spaced_and_path_text() {
    let font = "/Helvetica findfont 10 scalefont setfont";
    // spacedwidth = natural width + track * (n - 1)
    assert_eq!(
        eval_at(
            "",
            &format!("{font} (ABCD) 3 spacedwidth (ABCD) stringwidth pop sub"),
            0
        ),
        9.0
    );
    assert_eq!(
        eval_at(
            "",
            &format!("{font} (A) 3 spacedwidth (A) stringwidth pop sub"),
            0
        ),
        0.0
    );
    // eachspaced: track 0 is eachglyph; a positive track spreads the origins.
    let mut plain = load(&format!(
        "/scene {{ {font} 1 setgray 4 20 moveto (WAVE) {{ pop show }} eachglyph }} def"
    ));
    let mut zero = load(&format!(
        "/scene {{ {font} 1 setgray 4 20 moveto (WAVE) 0 {{ pop show }} eachspaced }} def"
    ));
    let a = plain.render_frame(0).unwrap().premultiplied.to_vec();
    assert_eq!(zero.render_frame(0).unwrap().premultiplied, &a[..]);
    let spread = "(WAVE) 4 { exch pop 3 eq { currentpoint pop } if } eachspaced";
    let natural = "(WAVE) 0 { exch pop 3 eq { currentpoint pop } if } eachspaced";
    let d = eval_at("", &format!("{font} 4 20 moveto {spread}"), 0)
        - eval_at("", &format!("{font} 4 20 moveto {natural}"), 0);
    assert!((d - 12.0).abs() < 0.01, "{d}");
    // eachonpath: along a horizontal line it is plain text, shifted by u0.
    let mut on = load(&format!(
        "/scene {{ {font} 1 setgray newpath 4 20 moveto 60 20 lineto (WAVE) 0 {{ pop show }} eachonpath }} def"
    ));
    let b = on.render_frame(0).unwrap().premultiplied.to_vec();
    let lit = |buf: &[u8]| buf.chunks(4).filter(|p| p[0] > 128).count() as f64;
    assert!(
        (lit(&a) - lit(&b)).abs() / lit(&a) < 0.05,
        "{} vs {}",
        lit(&a),
        lit(&b)
    );
    // On a vertical line the text runs upward: tall, not wide.
    let mut up = load(&format!(
        "/scene {{ {font} 1 setgray newpath 30 4 moveto 30 44 lineto (WAVE) 0 {{ pop show }} eachonpath
                  pathlength 40 ne {{ 1 }} if }} def"
    ));
    let f = up.render_frame(0).unwrap().premultiplied.to_vec();
    let cols = (0..64)
        .filter(|x| (0..48).any(|y| f[(y * 64 + x) * 4] > 128))
        .count();
    let rows = (0..48)
        .filter(|y| (0..64).any(|x| f[(y * 64 + x) * 4] > 128))
        .count();
    assert!(rows > 2 * cols, "{rows} rows, {cols} cols");
}

#[test]
fn sequence_gap_and_wiggle_array_key() {
    let seq = "-1 [ 0.5 null 1 { pop 20 now add } ] sequence";
    assert_eq!(eval_at("", seq, 2), -1.0);
    assert_eq!(eval_at("", seq, 7), 20.2);
    let w = eval_at("", "[3 7] 2 50 wiggle", 4);
    assert!((-50.0..=50.0).contains(&w));
    assert_ne!(w, eval_at("", "[3 8] 2 50 wiggle", 4));
    assert_eq!(w, eval_at("", "[3 7] 2 50 wiggle", 4));
}

/// `delayed` only shifts the clock: `turns` and `loopnoise` inside it are
/// the undelayed value from `d` seconds earlier, so a loop still closes
/// (issue 40). `progress` and `span` still see the shortened window.
#[test]
fn delayed_is_a_pure_shift_for_turns_and_loopnoise() {
    // The film is 2 s at 10 fps: frame 5 is t = 0.5, frame 3 is t = 0.3.
    assert_eq!(eval_at("", "0.2 { 2 turns } delayed", 5), 108.0);
    assert_eq!(
        eval_at("", "0.2 { 2 turns } delayed", 5),
        eval_at("", "2 turns", 3)
    );
    assert_eq!(
        eval_at("", "0.2 { 4 0.8 loopnoise } delayed", 5),
        eval_at("", "4 0.8 loopnoise", 3)
    );
    // Through the words built on it.
    assert_eq!(
        eval_at("", "3 0.1 { 2 turns } staggered", 5),
        eval_at("", "2 turns", 2)
    );
    assert_eq!(
        eval_at("", "[ 0 0 ] 0.1 { pop pop 2 turns } cascade add", 5),
        eval_at("", "2 turns", 5) + eval_at("", "2 turns", 4)
    );
    // The loop closes: a delayed turn gains whole turns over the film.
    let gain =
        eval_at("", "0.3 { 3 turns } delayed", 19) - eval_at("", "0.3 { 3 turns } delayed", 0);
    let step =
        eval_at("", "0.3 { 3 turns } delayed", 1) - eval_at("", "0.3 { 3 turns } delayed", 0);
    assert!((gain + step - 1080.0).abs() < 0.01, "{gain} {step}");
    // Inside a window the loop is the window, delayed or not.
    assert_eq!(
        eval_at("", "0 1 { 0.1 { 3 turns } delayed } during", 5),
        432.0
    );
    // progress and span keep the shortened window, as they always did.
    assert!((eval_at("", "0.2 { progress } delayed", 5) - 0.3 / 1.8).abs() < 0.001);
    assert!((eval_at("", "0.2 { span } delayed", 5) - 1.8).abs() < 0.001);
}

#[test]
fn polypath_turns_and_loopnoise() {
    assert_eq!(eval_at("", "[0 0 10 0 10 10] polypath pathlength", 0), 20.0);
    // In the current user space, like any path.
    assert_eq!(
        eval_at("", "3 3 scale [0 0 10 0] polypath pathlength", 0),
        10.0
    );
    assert_eq!(
        eval_at(
            "",
            "gsave 2 2 scale [0 0 10 0] polypath grestore 5 5 moveto pathlength",
            0
        ),
        0.0
    );
    assert_eq!(eval_at("", "2 turns", 5), 180.0);
    assert_eq!(eval_at("", "0 1 { 3 turns } during", 5), 540.0);
    // loopnoise closes: its value just before the end is close to its value at the start.
    let at = |k| eval_at("", "4 0.8 loopnoise 1000 mul", k);
    assert!((-1000.0..=1000.0).contains(&at(7)));
    assert!(
        (at(19) - at(0)).abs() < 2.0 * (at(1) - at(0)).abs() + 1.0,
        "{} {} {}",
        at(19),
        at(0),
        at(1)
    );
    assert_ne!(at(3), at(11));
}

#[test]
fn render_at_takes_any_time() {
    let mut m = load("/scene { now 2 div dup dup setrgbcolor 0 0 64 48 rectfill } def");
    let f = m.render_at(1.0).unwrap();
    assert_eq!((f.index, f.time), (10, 1.0));
    assert_eq!(px(&f, 0, 0)[0], 128);
    let f = m.render_at(0.333).unwrap();
    assert_eq!(f.index, 3);
    assert_eq!(px(&f, 0, 0)[0], 42);
}

#[test]
fn time_scopes_rebase_the_clock() {
    // during: live only inside the window, local clock from 0.
    assert_eq!(eval_at("", "-1 0.5 1.5 { pop now } during", 2), -1.0);
    assert_eq!(eval_at("", "-1 0.5 1.5 { pop now } during", 7), 0.2);
    assert_eq!(eval_at("", "-1 0.5 1.5 { pop progress } during", 10), 0.5);
    assert_eq!(eval_at("", "-1 0.5 1.5 { pop span } during", 10), 1.0);
    assert_eq!(eval_at("", "-1 0.5 1.5 { pop now } during", 15), -1.0);
    // after / before
    assert_eq!(eval_at("", "-1 0.5 { pop now } after", 3), -1.0);
    assert_eq!(eval_at("", "-1 0.5 { pop now } after", 9), 0.4);
    assert_eq!(eval_at("", "-1 0.5 { pop progress } before", 2), 0.4);
    assert_eq!(eval_at("", "-1 0.5 { pop now } before", 5), -1.0);
    // delayed, staggered, timescaled
    assert_eq!(eval_at("", "0.3 { now } delayed", 5), 0.2);
    assert_eq!(eval_at("", "3 0.1 { now } staggered", 5), 0.2);
    assert_eq!(eval_at("", "2 { now } timescaled", 5), 1.0);
    // looped, pingpong
    assert_eq!(eval_at("", "0.4 { now } looped", 9), 0.1);
    assert_eq!(eval_at("", "0.4 { progress } looped", 9), 0.25);
    assert_eq!(eval_at("", "0.4 { now } pingpong", 3), 0.3);
    assert_eq!(eval_at("", "0.4 { now } pingpong", 5), 0.3);
    assert_eq!(eval_at("", "0.4 { now } pingpong", 6), 0.2);
    // attime, timewindow, reversed
    assert_eq!(eval_at("", "1.25 { now } attime", 3), 1.25);
    assert_eq!(eval_at("", "0.5 2 { progress } timewindow", 3), 0.25);
    assert_eq!(eval_at("", "{ now } reversed", 5), 1.5);
    // Scopes nest, and the clock comes back afterwards.
    assert_eq!(eval_at("", "0.5 2 { 0.2 { now } delayed } during", 9), 0.2);
    assert_eq!(eval_at("", "0.5 2 { 0.2 { } delayed } during now", 9), 0.9);
    // A procedure can be given by name.
    assert_eq!(eval_at("/lt { now } def", "0.3 /lt delayed", 5), 0.2);
}

#[test]
fn sequence_plays_clips_in_turn() {
    let seq = "-1 [ 0.5 { pop 10 now add } 1 { pop 20 now add } 0.5 /third ] sequence";
    let setup = "/third { pop 30 progress add } def";
    assert_eq!(eval_at(setup, seq, 2), 10.2);
    assert_eq!(eval_at(setup, seq, 5), 20.0);
    assert_eq!(eval_at(setup, seq, 14), 20.9);
    assert_eq!(eval_at(setup, seq, 17), 30.4);
    // Past the end nothing plays.
    let m = Movie::load(
        "<< /Size [8 8] /Duration 4 /FPS 10 >> animation /scene { [ 1 { 1 1 1 setrgbcolor 0 0 8 8 rectfill } ] sequence } def",
        &Options::default(),
    );
    let mut m = m.unwrap();
    assert_eq!(px(&m.render_frame(5).unwrap(), 0, 0)[0], 255);
    assert_eq!(px(&m.render_frame(15).unwrap(), 0, 0)[0], 0);
}

#[test]
fn tween_ease_between_and_friends() {
    assert_eq!(eval_at("", "0.5 1.5 /linear tween", 10), 0.5);
    assert_eq!(eval_at("", "0.5 1.5 /linear tween", 2), 0.0);
    assert_eq!(eval_at("", "0.5 1.5 /linear tween", 19), 1.0);
    assert_eq!(eval_at("", "0.5 1.5 /quad-in tween", 10), 0.25);
    assert_eq!(eval_at("", "0.5 1.5 ramp", 10), 0.5);
    assert_eq!(eval_at("", "0.5 /cubic-out ease", 0), 0.875);
    assert_eq!(eval_at("", "0.25 100 200 between", 0), 125.0);
    assert_eq!(
        eval_at("", "0.5 [0 10] [4 20] between aload pop add", 0),
        17.0
    );
    assert_eq!(eval_at("", "1.5 0 100 between", 0), 150.0); // unclamped
    assert_eq!(eval_at("", "7 0 5 clamp", 0), 5.0);
    assert_eq!(eval_at("", "2.75 1 fmod", 0), 0.75);
    assert_eq!(eval_at("", "-0.25 1 fmod", 0), 0.75);
    assert_eq!(eval_at("", "0 10 5 smoothstep", 0), 0.5);
    assert_eq!(eval_at("", "5 0 10 100 200 remap", 0), 150.0);
    // The idiom: tween piped into between.
    assert_eq!(eval_at("", "0 2 /linear tween 100 300 between", 5), 150.0);
}

#[test]
fn keyframes_interpolate_and_hold() {
    let k = "[ 0.5 10  1.0 20  1.5 0 /quad-in ] keyframes";
    assert_eq!(eval_at("", k, 0), 10.0); // before the first key
    assert_eq!(eval_at("", k, 5), 10.0);
    assert_eq!(eval_at("", k, 7), 14.0);
    assert_eq!(eval_at("", k, 10), 20.0);
    assert_eq!(eval_at("", k, 12), 20.0 - 20.0 * 0.16); // quad-in at u=0.4
    assert_eq!(eval_at("", k, 19), 0.0); // after the last
    assert_eq!(
        eval_at("", "0.75 [ 0.5 [0 0] 1.0 [8 4] ] keyat aload pop add", 0),
        6.0
    );
}

#[test]
fn hash01_and_wiggle_are_stable_across_frames_and_seeds_differ() {
    let a = eval_at("", "5 hash01", 0);
    assert_eq!(a, eval_at("", "5 hash01", 13));
    assert_ne!(a, eval_at("", "6 hash01", 0));
    assert_ne!(a, eval_at("", "[5 1] hash01", 0));
    assert!((0.0..1.0).contains(&a));
    let w = eval_at("", "1 2 50 wiggle", 4);
    assert!((-50.0..=50.0).contains(&w));
    assert_ne!(w, eval_at("", "1 2 50 wiggle", 5));
    assert_ne!(w, eval_at("", "2 2 50 wiggle", 4));
}

#[test]
fn rand_is_reseeded_every_frame() {
    // The same scatter on every frame: no flicker.
    assert_eq!(
        eval_at("", "rand 1000 mod", 0),
        eval_at("", "rand 1000 mod", 17)
    );
    let mut a = Movie::load(
        &format!(
            "{HEAD}/scene {{ rand 255 mod 255 div dup dup setrgbcolor 0 0 64 48 rectfill }} def"
        ),
        &Options::default(),
    )
    .unwrap();
    let mut b = Movie::load(
        &format!(
            "{HEAD}/scene {{ rand 255 mod 255 div dup dup setrgbcolor 0 0 64 48 rectfill }} def"
        ),
        &Options {
            seed: Some(2),
            ..Options::default()
        },
    )
    .unwrap();
    assert_ne!(
        px(&a.render_frame(0).unwrap(), 0, 0),
        px(&b.render_frame(0).unwrap(), 0, 0)
    );
}

#[test]
fn path_operators() {
    let sq = "newpath 0 0 moveto 10 0 lineto 10 10 lineto 0 10 lineto closepath";
    assert_eq!(eval_at("", &format!("{sq} pathlength"), 0), 40.0);
    assert_eq!(
        eval_at("", &format!("{sq} 0.375 pathpoint pop exch pop"), 0),
        5.0
    );
    assert_eq!(
        eval_at("", &format!("{sq} 0.375 pathpoint 3 1 roll pop pop"), 0),
        90.0
    );
    // trimpath changes the path's length in proportion, under a transform too.
    assert_eq!(
        eval_at(
            "",
            &format!("3 3 scale {sq} 0.25 0.75 trimpath pathlength"),
            0
        ),
        20.0
    );
    assert_eq!(
        eval_at("", &format!("{sq} 0 1 trimpath pathlength"), 0),
        40.0
    );
    assert_eq!(
        eval_at(
            "",
            "newpath 0 0 moveto 10 0 lineto 0 5 moveto 10 5 lineto 0 0.5 trimeach pathlength",
            0
        ),
        10.0
    );
    // resample + morph: halfway between a small and a large square.
    let morph = format!(
        "{sq} 4 resamplepath
         newpath 0 0 moveto 30 0 lineto 30 30 lineto 0 30 lineto closepath 4 resamplepath
         0.5 morphpath pathlength"
    );
    assert_eq!(eval_at("", &morph, 0), 80.0);
    assert_eq!(eval_at("", &format!("{sq} 8 resamplepath length"), 0), 16.0);
}

#[test]
fn resampling_counts_its_work_against_the_frame_budget() {
    // 500 curves of 200 chords: 100,000 edges, in few interpreter steps.
    let scene = |op: &str| {
        format!(
            "{HEAD}/scene {{ newpath 0 0 moveto
               500 {{ 0 900 900 -900 0 0 curveto }} repeat {{ {op} }} stopped pop clear }} def"
        )
    };
    let steps = |op: &str, max: u64| {
        let mut opts = Options::default();
        opts.budget.frame = psanim::Limits::none().with_max_steps(max);
        let mut m = Movie::load(&scene(op), &opts).unwrap();
        m.render_frame(0)
            .map(|_| ())
            .map(|()| m.last_frame_steps())
            .map_err(|e| (e.kind.clone(), e.limit))
    };
    for word in ["resamplepath", "resampleeach"] {
        // Flattened, walked once, and a point each: not 20,000 walks.
        let work = (100_000 + 100_000 + 20_000) / 16;
        let with = steps(&format!("20000 {word}"), 1_000_000).unwrap();
        let without = steps("20000", 1_000_000).unwrap();
        let took = with - without;
        assert!((work - 100..work + 200).contains(&took), "{word}: {took}");
        // A cap the rest of the frame keeps to stops the word, and the
        // program cannot catch it.
        assert!(without < 9_000, "{without}");
        assert!(steps("20000", 9_000).is_ok());
        assert_eq!(
            steps(&format!("20000 {word}"), 9_000),
            Err(("limitexceeded".into(), Some("steps"))),
            "{word}"
        );
        // Too many points is an error of its own, before any work.
        for n in [1, 20_001, 2_000_000_000] {
            let e = Movie::load(
                &scene("").replace("{  } stopped pop", &format!("{n} {word}")),
                &Options::default(),
            )
            .unwrap()
            .render_frame(0)
            .unwrap_err();
            assert_eq!(e.kind, "rangecheck", "{n} {word}");
            assert!(e.hint.unwrap().contains("between 2 and 20000"));
        }
    }
}

#[test]
fn alignpath_turns_an_outline_to_its_best_start_and_sense() {
    // The same square, started at another corner and walked the other way:
    // aligned, the morph does not move a point at all.
    let a = "newpath 0 0 moveto 20 0 lineto 20 20 lineto 0 20 lineto closepath 8 resamplepath";
    let b = "newpath 20 20 moveto 20 0 lineto 0 0 lineto 0 20 lineto closepath 8 resamplepath";
    let still = format!(
        "{a} dup {b} alignpath 0.5 morphpath pathlength {a} {a} 0.5 morphpath pathlength sub"
    );
    assert_eq!(eval_at("", &still, 0), 0.0);
    // Unaligned, the halfway shape is smaller (the points cross the middle).
    let raw = format!("{a} {b} 0.5 morphpath pathlength");
    assert!(eval_at("", &raw, 0) < 79.0);
}

/// An outline 4..44 square with square holes (wound the other way) of
/// side 12 whose lower left corners are `holes`, as `resampleeach` gives it.
fn holed(holes: &[(i32, i32)]) -> String {
    let mut s = String::from("newpath 4 4 moveto 44 4 lineto 44 44 lineto 4 44 lineto closepath ");
    for (x, y) in holes {
        s += &format!(
            "{x} {y} moveto {x} {y1} lineto {x1} {y1} lineto {x1} {y} lineto closepath ",
            x1 = x + 12,
            y1 = y + 12
        );
    }
    s + "16 resampleeach"
}

#[test]
fn morphpath_carries_holes_from_one_shape_to_another() {
    // A: one hole on the left. B: a hole on the right and one on the left,
    // listed first and second; alignpath pairs A's hole with B's left one
    // and lets the right one grow.
    let setup = format!(
        "/A {} def /B A {} alignpath def",
        holed(&[(8, 18)]),
        holed(&[(28, 18), (10, 18)])
    );
    for fill in ["fill", "eofill"] {
        // Rows count down from the top: y = 24 is row 23. The left hole,
        // the right hole, and the body below both.
        let probe = |u: f64| {
            let mut m = load(&format!(
                "{setup} /scene {{ A B {u} morphpath 1 setgray {fill} }} def"
            ));
            let f = m.render_frame(0).unwrap();
            (px(&f, 14, 23)[0], px(&f, 34, 23)[0], px(&f, 24, 40)[0])
        };
        assert_eq!(probe(0.0), (0, 255, 255), "{fill}");
        assert_eq!(probe(1.0), (0, 0, 255), "{fill}");
    }
    // At either end the path is the shape itself: no contour of nothing.
    let len = |u: &str| eval_at(&setup, &format!("A B {u} morphpath pathlength"), 0);
    assert_eq!(len("0"), 160.0 + 48.0);
    assert_eq!(len("1"), 160.0 + 96.0);
}

#[test]
fn morphpath_mixes_a_flat_outline_and_contours() {
    // A circle (flat, from resamplepath) into a holed square: the circle
    // becomes the outline and the hole grows.
    let setup = format!(
        "/A newpath 24 24 18 0 360 arc closepath 16 resamplepath def /B A {} alignpath def",
        holed(&[(18, 18)])
    );
    assert_eq!(eval_at(&setup, "B length", 0), 2.0);
    let mut m = load(&format!(
        "{setup} /scene {{ A B 1 morphpath 1 setgray fill }} def"
    ));
    let f = m.render_frame(0).unwrap();
    assert_eq!((px(&f, 24, 23)[0], px(&f, 5, 23)[0]), (0, 255));
}

#[test]
fn morphpath_contour_errors_name_the_fix() {
    let mut m = load("/scene { [[0 0 1 0 1 1]] [[0 0 1 0 1 1 0 1]] 0.5 morphpath } def");
    let e = m.render_frame(0).unwrap_err();
    assert!(e.hint.unwrap().contains("different number of points"));
    let mut m = load("/scene { [[0 0 1 0 1 1]] [(x)] 0.5 morphpath } def");
    let e = m.render_frame(0).unwrap_err();
    assert!(e.hint.unwrap().contains("resampleeach"));
    // A flat outline beside a list is held to the same rule.
    let mut m = load("/scene { [0 0 1] [[0 0 1 0 1 1]] 0.5 morphpath } def");
    let e = m.render_frame(0).unwrap_err();
    assert!(e.hint.unwrap().contains("x y pairs"));
    let mut m = load("/scene { [[0 0 1 0 1 1]] [[0 0 1 0] [0 0 1 0 1 1]] alignpath } def");
    let e = m.render_frame(0).unwrap_err();
    assert!(e.hint.unwrap().contains("same number of points"));
}

#[test]
fn trimpath_draws_on() {
    let mut m = load(
        "/scene { 0 24 moveto 64 24 lineto 0 progress 2 mul trimpath 1 setgray 8 setlinewidth stroke } def",
    );
    let f = m.render_frame(5).unwrap(); // progress 0.25 -> half the line
    assert_eq!(px(&f, 16, 24)[0], 255);
    assert_eq!(px(&f, 48, 24)[0], 0);
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 48, 24)[0], 255);
}

#[test]
fn layers_fade_as_a_group_and_blend() {
    // Two overlapping white squares at half opacity: as a group the overlap
    // is no brighter than the rest.
    let mut m =
        load("/scene { 0.5 { 1 setgray 0 0 40 48 rectfill 20 0 44 48 rectfill } faded } def");
    let f = m.render_frame(0).unwrap();
    assert_eq!(px(&f, 10, 10)[0], 128);
    assert_eq!(px(&f, 30, 10)[0], 128, "the overlap");
    // Additive blend.
    let mut m = load(
        "/scene { 0.4 0.4 0.4 backdrop 1 /add { 0.5 0 0 setrgbcolor 0 0 32 48 rectfill } blended } def",
    );
    let f = m.render_frame(0).unwrap();
    assert_eq!(px(&f, 5, 5), [230, 102, 102, 255]);
    assert_eq!(px(&f, 50, 5), [102, 102, 102, 255]);
    // Explicit begin/end with a nested layer.
    let mut m = load(
        "/scene { beginlayer 1 0 0 setrgbcolor 0 0 64 48 rectfill
                  beginlayer 0 0 1 setrgbcolor 0 0 32 48 rectfill 1 endlayer
                  0.5 endlayer } def",
    );
    let f = m.render_frame(0).unwrap();
    assert_eq!(px(&f, 5, 5), [0, 0, 128, 255]);
    assert_eq!(px(&f, 50, 5), [128, 0, 0, 255]);
}

#[test]
fn layer_combinator_bodies_see_the_callers_stack() {
    // The body reaches operands left under the combinator's own.
    for body in [
        "20 0.5 { 0 30 48 rectfill } faded",
        "20 0.5 /normal { 0 30 48 rectfill } blended",
        "20 0.01 { 0 30 48 rectfill } blurred",
        "20 0.01 0.01 { 0 30 48 rectfill } glowing",
    ] {
        let mut m = load(&format!("/scene {{ 1 setgray {body} }} def"));
        let f = m.render_frame(0).unwrap_or_else(|e| panic!("{body}: {e}"));
        assert!(px(&f, 30, 10)[0] > 100, "{body}");
        assert_eq!(px(&f, 10, 10)[0], 0, "{body}");
    }
    let mut m = load(
        "/scene { 7 { 1 0 0 setrgbcolor 0 0 64 48 rectfill } { 0 0 1 setrgbcolor 0 0 64 48 rectfill } 0.5 crossfade
                  7 ne { wrong } if } def",
    );
    assert_eq!(px(&m.render_frame(0).unwrap(), 5, 5), [127, 0, 128, 255]);
}

#[test]
fn blur_and_glow_spread_light() {
    let mut sharp = load("/scene { 1 setgray 28 20 8 8 rectfill } def");
    let mut soft = load("/scene { 3 { 1 setgray 28 20 8 8 rectfill } blurred } def");
    let mut glow = load("/scene { 3 1 { 1 setgray 28 20 8 8 rectfill } glowing } def");
    let s = sharp.render_frame(0).unwrap().premultiplied.to_vec();
    let at = |buf: &[u8], x: usize, y: usize| buf[(y * 64 + x) * 4];
    assert_eq!((at(&s, 32, 24), at(&s, 24, 24)), (255, 0));
    let b = soft.render_frame(0).unwrap().premultiplied.to_vec();
    assert!(at(&b, 32, 24) < 255 && at(&b, 24, 24) > 0, "blurred edges");
    let g = glow.render_frame(0).unwrap().premultiplied.to_vec();
    assert_eq!(at(&g, 32, 24), 255, "glow keeps the core");
    assert!(at(&g, 24, 24) > 0, "and adds a halo");
}

#[test]
fn blur_and_glow_stay_inside_a_within_box() {
    // The box is x 16..48, rows 12..36. The blur and the glow are drawn
    // inside it and must not spread past it; the backdrop is kept.
    for effect in [
        "4 { 1 setgray 0 0 32 24 rectfill } blurred",
        "4 1.5 { 1 setgray 0 0 32 24 rectfill } glowing",
        "beginlayer 1 setgray 0 0 32 24 rectfill 4 blurlayer 1 endlayer",
        "beginlayer 1 setgray 0 0 32 24 rectfill 4 1.5 glowlayer 1 endlayer",
        "1 setgray 0 0 32 24 rectfill 4 blurlayer",
    ] {
        let mut m = load(&format!(
            "/scene {{ 0 0 0.5 setrgbcolor 0 0 64 48 rectfill [16 12 32 24] {{ {effect} }} within }} def"
        ));
        let f = m.render_frame(0).unwrap();
        for y in 0..48 {
            for x in 0..64 {
                if !((16..48).contains(&x) && (12..36).contains(&y)) {
                    assert_eq!(px(&f, x, y), [0, 0, 128, 255], "{effect}: {x},{y}");
                }
            }
        }
        assert_eq!(px(&f, 32, 24)[0], 255, "{effect}: the middle is lit");
    }
}

#[test]
fn a_glow_follows_a_rotated_clip_exactly() {
    // A square clip turned 45 degrees: a diamond about (50, 50) reaching
    // 28 pixels each way. (30, 30) lies inside the diamond's bounding box
    // but outside the diamond, within the glow's reach: it must stay dark.
    let mut m = Movie::load(
        "<< /Size [100 100] /Duration 1 /FPS 10 /Background [0 0 0] >> animation
         /scene { gsave 50 50 translate 45 rotate -20 -20 40 40 rectclip
                  6 1.5 { 0.5 setgray -50 -50 100 100 rectfill } glowing grestore } def",
        &Options::default(),
    )
    .unwrap();
    let f = m.render_frame(0).unwrap();
    assert!(px(&f, 50, 50)[0] > 128, "the glow brightens the inside");
    for (x, y) in [(30, 30), (70, 70), (30, 70), (70, 30)] {
        assert_eq!(
            px(&f, x, y),
            [0, 0, 0, 255],
            "{x},{y} is outside the diamond"
        );
    }
}

#[test]
fn a_blur_ends_inside_the_clip_it_began_in() {
    // Not the clip in force where it ends: a clip set and kept by the
    // body does not decide where the blur may spread...
    let mut m = load(
        "/scene { [16 12 32 24] { 4 { 1 setgray 0 0 32 24 rectfill } blurred } within
                  8 { 0 0 4 4 rectclip 1 setgray 0 0 4 4 rectfill } blurred } def",
    );
    let f = m.render_frame(0).unwrap();
    // ...but the clip it began under (none here) does: the corner square's
    // blur reaches past its own clip.
    assert!(
        px(&f, 6, 47 - 2)[0] > 0,
        "the blur spreads past the body's own clip"
    );
    assert_eq!(
        px(&f, 14, 24),
        [0, 0, 0, 255],
        "and the within box still holds"
    );
}

#[test]
fn a_layer_reused_from_another_frame_starts_empty() {
    // Layers are cleared only where they were painted, and kept between
    // frames: every frame, rendered in any order on one movie, must equal
    // the same frame rendered by a fresh one. The drawing moves from frame
    // to frame, nests layers, spreads them past a clip and a component's
    // box, and places a moving, blurred motion.
    let body = "/pkmotion use /scene {
        /dx frame 5 mod 11 mul def
        0.6 { 1 0 0 setrgbcolor dx 0 30 30 rectfill
              3 1 { 0 1 0 setrgbcolor 40 dx sub 20 10 10 rectfill } glowing } faded
        gsave 8 4 40 30 rectclip
          2 { 0 0 1 setrgbcolor dx 2 div 30 8 8 rectfill } blurred grestore
        [10 10 30 20] { frame 2 mod 4 mul 1.2 { 1 setgray 0 0 12 12 rectfill } glowing } within
        beginlayer 1 1 0 setrgbcolor frame 7 mul 64 mod 5 6 6 rectfill 0.5 /add endlayerblend
        0 /pop { 0.5 setgray 30 dx add 10 12 12 rectfill } enters
      } def";
    let fresh = |k: u64| load(body).render_frame(k).unwrap().premultiplied.to_vec();
    let mut m = load(body);
    for k in [0, 7, 1, 13, 2, 3, 19, 4, 6, 5, 11, 0] {
        let got = m.render_frame(k).unwrap().premultiplied.to_vec();
        assert!(got == fresh(k), "frame {k} differs from a fresh render");
    }
}

#[test]
fn an_unclosed_layer_is_reported_and_does_not_poison_the_next_frame() {
    let mut m = load("/scene { frame 1 eq { beginlayer } if 1 setgray 0 0 64 48 rectfill } def");
    let e = m.render_frame(1).unwrap_err();
    assert_eq!(e.kind, "unclosedlayer");
    assert!(e.hint.unwrap().contains("endlayer"));
    assert_eq!(px(&m.render_frame(2).unwrap(), 5, 5)[0], 255);
}

#[test]
fn backdrop_camera_vignette_grain() {
    let mut m = load("/scene { 0.2 0.4 0.6 backdrop } def");
    let f = m.render_frame(0).unwrap();
    assert_eq!(px(&f, 0, 0), [51, 102, 153, 255]);
    assert_eq!(px(&f, 63, 47), [51, 102, 153, 255]);
    // camera: the world point looked at lands in the middle of the frame.
    let mut m = load("/scene { 500 500 2 0 camera 1 setgray 498 498 4 4 rectfill } def");
    let f = m.render_frame(0).unwrap();
    assert_eq!(px(&f, 32, 24)[0], 255);
    assert_eq!(px(&f, 20, 24)[0], 0);
    let mut m = load("/scene { 1 1 1 backdrop 1 vignette } def");
    let f = m.render_frame(0).unwrap();
    assert_eq!(px(&f, 32, 24)[0], 255);
    assert!(px(&f, 0, 0)[0] < 30);
    let mut m = load("/scene { 0.5 0.5 0.5 backdrop 0.5 filmgrain } def");
    let a = m.render_frame(0).unwrap().premultiplied.to_vec();
    let b = m.render_frame(1).unwrap().premultiplied.to_vec();
    assert_ne!(a, b, "grain moves");
    assert_eq!(
        m.render_frame(0).unwrap().premultiplied,
        &a[..],
        "and is repeatable"
    );
    assert!(a.chunks(4).any(|p| p[0] != 128));
}

#[test]
fn text_helpers() {
    assert_eq!(eval_at("", "(abcdefgh) 0.5 typed length", 0), 4.0);
    assert_eq!(eval_at("", "(abc) 0 typed length", 0), 0.0);
    assert_eq!(eval_at("", "(abc) 9 typed length", 0), 3.0);
    // eachglyph visits every character in order, at advancing positions.
    let setup = "/acc 0 def /lastx -1 def /ok 1 def";
    let expr = "/Helvetica findfont 10 scalefont setfont 5 5 moveto (HELLO) {
        exch pop                           % i
        acc add /acc exch def
        currentpoint pop dup lastx le { /ok 0 def } if /lastx exch def
      } eachglyph acc ok 100 mul add";
    assert_eq!(eval_at(setup, expr, 0), 0.0 + 1.0 + 2.0 + 3.0 + 4.0 + 100.0);
    // `{ pop show }` reproduces show.
    let mut a = load(
        "/scene { /Helvetica findfont 12 scalefont setfont 1 setgray 4 20 moveto (Wave) show } def",
    );
    let mut b = load(
        "/scene { /Helvetica findfont 12 scalefont setfont 1 setgray 4 20 moveto (Wave) { pop show } eachglyph } def",
    );
    let fa = a.render_frame(0).unwrap().premultiplied.to_vec();
    assert!(fa.contains(&255));
    assert_eq!(b.render_frame(0).unwrap().premultiplied, &fa[..]);
    // showcenter centres on the current point.
    let mut m = load(
        "/scene { /Helvetica findfont 12 scalefont setfont 1 setgray 32 20 moveto (WWWW) showcenter } def",
    );
    let f = m.render_frame(0).unwrap().premultiplied.to_vec();
    let cols: Vec<usize> = (0..64)
        .filter(|x| (0..48).any(|y| f[(y * 64 + x) * 4] > 100))
        .collect();
    let mid = (cols[0] + cols[cols.len() - 1]) as f64 / 2.0;
    assert!((mid - 32.0).abs() < 1.5, "{mid}");
}

fn reel_movie(transition: &str) -> Movie {
    Movie::load(
        &format!(
            "<< /Size [40 20] /Duration 3 /FPS 10 >> animation
             /red  {{ 1 0 0 setrgbcolor 0 0 40 20 rectfill }} def
             /blue {{ 0 0 1 setrgbcolor 0 0 40 20 rectfill }} def
             /film [ [1.5 /red] [1 /{transition}] [1.5 {{ blue }}] ] def
             /total film reelduration def
             /scene {{ film reel }} def"
        ),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn reel_places_clips_and_transitions() {
    // 1.5 + 1.5 - 1 overlap = 2 seconds; the transition runs 0.5..1.5.
    let mut m = reel_movie("dissolve");
    assert_eq!(px(&m.render_frame(2).unwrap(), 5, 5), [255, 0, 0, 255]);
    assert_eq!(px(&m.render_frame(10).unwrap(), 5, 5), [127, 0, 128, 255]);
    assert_eq!(px(&m.render_frame(17).unwrap(), 5, 5), [0, 0, 255, 255]);
    // After the reel ends nothing is drawn: the background shows.
    assert_eq!(px(&m.render_frame(25).unwrap(), 5, 5), [0, 0, 0, 255]);
}

#[test]
fn every_transition_starts_on_a_and_ends_on_b() {
    for name in psanim::TRANSITIONS {
        let mut m = reel_movie(name);
        let first = m.render_frame(5).unwrap(); // u = 0
        let n = first
            .premultiplied
            .chunks(4)
            .filter(|p| p[0] > 200 && p[2] < 50)
            .count();
        assert!(
            n as f64 > 0.95 * 800.0,
            "{name} at u=0 shows {n} red pixels"
        );
        let last = m.render_frame(15).unwrap(); // just past the transition
        assert!(
            last.premultiplied.chunks(4).all(|p| p == [0, 0, 255, 255]),
            "{name} after"
        );
        // Late in the transition B dominates.
        let late = m.render_frame(14).unwrap();
        let blue = late.premultiplied.chunks(4).filter(|p| p[2] > p[0]).count();
        assert!(
            blue as f64 > 0.6 * 800.0,
            "{name} at u=0.9 shows {blue} blue pixels"
        );
    }
}

#[test]
fn clips_that_start_with_backdrop_can_be_wiped_and_pushed() {
    let mut m = Movie::load(
        "<< /Size [40 20] /Duration 3 /FPS 10 >> animation
         /a { 1 0 0 backdrop } def /b { 0 0 1 backdrop } def
         /scene { [ [1.5 /a] [1 /wipe-right] [1.5 /b] ] reel } def",
        &Options::default(),
    )
    .unwrap();
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 2, 10), [0, 0, 255, 255]);
    assert_eq!(
        px(&f, 37, 10),
        [255, 0, 0, 255],
        "the outgoing clip's backdrop is still there"
    );
    let mut m = Movie::load(
        "<< /Size [40 20] /Duration 3 /FPS 10 >> animation
         /a { 1 0 0 backdrop } def /b { 0 0 1 backdrop } def
         /scene { [ [1.5 /a] [1 /push-left] [1.5 /b] ] reel } def",
        &Options::default(),
    )
    .unwrap();
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 2, 10), [255, 0, 0, 255]);
    assert_eq!(px(&f, 37, 10), [0, 0, 255, 255]);
}

#[test]
fn a_program_can_add_a_transition_and_bad_names_fail_early() {
    // Any name put in `transitions` is one; the reel's length accounts for it.
    let src = |entry: &str| {
        format!(
            "/a {{ 1 0 0 backdrop }} def /b {{ 0 0 1 backdrop }} def
             transitions /halves {{ pop exch gsave 0 0 20 20 rectclip exec grestore gsave 20 0 20 20 rectclip exec grestore }} put
             /film [ [1.5 /a] [1 /{entry}] [1.5 /b] ] def
             << /Size [40 20] /Duration film reelduration /FPS 10 >> animation
             /scene {{ film reel }} def"
        )
    };
    let mut m = Movie::load(&src("halves"), &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.meta().duration, 2.0);
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 5, 10), [255, 0, 0, 255]);
    assert_eq!(px(&f, 30, 10), [0, 0, 255, 255]);
    // A name that is neither is refused as soon as the reel plays, on the
    // first frame, not only when that entry's turn comes.
    let mut m = Movie::load(&src("nosuchthing"), &Options::default()).unwrap();
    let e = m.render_frame(0).unwrap_err();
    assert!(
        e.hint
            .unwrap()
            .contains("/nosuchthing is neither a transition"),
        "hint names it"
    );
}

/// A reel measured by `reelduration` in the declaration, with a custom
/// transition named `name` put in `transitions` either `before` the
/// declaration or after it.
fn measured_reel(name: &str, before: bool) -> Result<Movie, Box<psanim::Error>> {
    let define = format!("transitions /{name} {{ pop exch pop exec }} put\n");
    let (early, late) = if before {
        (define, String::new())
    } else {
        (String::new(), define)
    };
    Movie::load(
        &format!(
            "/a {{ 1 0 0 backdrop }} def /b {{ 0 0 1 backdrop }} def
             {early}/film [ [1.5 /a] [1 /{name}] [1.5 /b] ] def
             << /Size [40 20] /Duration film reelduration /FPS 10 >> animation
             {late}/scene {{ film reel }} def"
        ),
        &Options::default(),
    )
    .map_err(Box::new)
}

#[test]
fn reelduration_before_a_custom_transition_is_defined_is_an_error() {
    // `shutter` is not built in and does not start with `t-`, and it is put
    // in `transitions` after `reelduration` measured the reel: it was
    // counted as a clip (4 s, not 2 s). That must be loud.
    let e = measured_reel("shutter", false).err().expect("an error");
    assert_eq!(e.kind, "reelduration");
    assert!(
        e.message.contains("/shutter"),
        "names the entry: {}",
        e.message
    );
    assert!(e.message.contains("4 s"), "{}", e.message);
    assert!(e.message.contains("2 s"), "{}", e.message);
    assert!(e.message.contains("name it t-shutter"), "{}", e.message);
    assert!(e.message.contains("before `reelduration`"), "{}", e.message);
}

#[test]
fn reelduration_with_the_right_order_or_a_t_name_still_works() {
    // Defined before the measurement, with any name.
    let m = measured_reel("shutter", true).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.meta().duration, 2.0);
    // Defined after, but named `t-...`: recognised before it exists.
    let mut m = measured_reel("t-shutter", false).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.meta().duration, 2.0);
    assert_eq!(px(&m.render_frame(2).unwrap(), 5, 5), [255, 0, 0, 255]);
    // Built-in transitions, with clips defined after the measurement.
    let m = Movie::load(
        "/film [ [1.5 /a] [1 /dissolve] [1.5 /b] ] def
         << /Size [40 20] /Duration film reelduration /FPS 10 >> animation
         /a { 1 0 0 backdrop } def /b { 0 0 1 backdrop } def
         /scene { film reel } def",
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.meta().duration, 2.0);
}

#[test]
fn a_t_name_that_is_never_defined_fails_when_the_reel_plays() {
    let mut m = Movie::load(
        "/a { 1 0 0 backdrop } def /b { 0 0 1 backdrop } def
         /film [ [1.5 /a] [1 /t-missing] [1.5 /b] ] def
         << /Size [40 20] /Duration film reelduration /FPS 10 >> animation
         /scene { film reel } def",
        &Options::default(),
    )
    .unwrap();
    let e = m.render_frame(0).unwrap_err();
    assert!(
        e.hint
            .unwrap()
            .contains("/t-missing is neither a transition"),
        "names it"
    );
}

#[test]
fn directional_transitions_move_the_right_way() {
    // wipe-right: the reveal travels rightward, so B appears at the left first.
    let mut m = reel_movie("wipe-right");
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 2, 10), [0, 0, 255, 255]);
    assert_eq!(px(&f, 37, 10), [255, 0, 0, 255]);
    let mut m = reel_movie("wipe-left");
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 2, 10), [255, 0, 0, 255]);
    assert_eq!(px(&f, 37, 10), [0, 0, 255, 255]);
    // wipe-up: from the bottom of the frame (the last rows of the buffer).
    let mut m = reel_movie("wipe-up");
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 20, 18), [0, 0, 255, 255]);
    assert_eq!(px(&f, 20, 1), [255, 0, 0, 255]);
    let mut m = reel_movie("wipe-down");
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 20, 1), [0, 0, 255, 255]);
    assert_eq!(px(&f, 20, 18), [255, 0, 0, 255]);
    // push-left: B enters from the right.
    let mut m = reel_movie("push-left");
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 2, 10), [255, 0, 0, 255]);
    assert_eq!(px(&f, 37, 10), [0, 0, 255, 255]);
    // iris: B opens from the centre.
    let mut m = reel_movie("iris");
    let f = m.render_frame(8).unwrap();
    assert_eq!(px(&f, 20, 10), [0, 0, 255, 255]);
    assert_eq!(px(&f, 1, 1), [255, 0, 0, 255]);
}

#[test]
fn reel_clips_keep_their_own_clocks_through_a_transition() {
    // Each clip paints its local time into a channel.
    let mut m = Movie::load(
        "<< /Size [8 8] /Duration 2 /FPS 10 >> animation
         /a { now 1.5 div 0 0 setrgbcolor 0 0 4 8 rectfill } def
         /b { 0 0 now 1.5 div setrgbcolor 4 0 4 8 rectfill } def
         /scene { [ [1.5 /a] [1 /cut] [1.5 /b] ] reel } def",
        &Options::default(),
    )
    .unwrap();
    // t = 0.7: in the transition, before the cut: A at local 0.7.
    assert_eq!(
        px(&m.render_frame(7).unwrap(), 1, 1)[0],
        (0.7f64 / 1.5 * 255.0).round() as u8
    );
    // t = 1.2: after the cut: B at local 0.7 (it started at 0.5).
    assert_eq!(
        px(&m.render_frame(12).unwrap(), 6, 1)[2],
        (0.7f64 / 1.5 * 255.0).round() as u8
    );
}

#[test]
fn params_signals_and_events_reach_the_program() {
    let src = format!(
        "{HEAD}/gain /gain 2 param def /label /label (none) param def
         /scene {{ /level signal gain mul /beat sinceevent 10 lt {{ 0.5 }} {{ 0 }} ifelse /beat eventcount 4 div
                  setrgbcolor 0 0 64 48 rectfill }} def"
    );
    let mut opts = Options::default();
    opts.params.insert("gain".into(), Param::parse("0.5"));
    opts.params.insert("label".into(), Param::parse("hello"));
    opts.signals = psanim::Signals::from_csv("t,level,beat!\n0,0,\n1,1,x\n2,1,x\n").unwrap();
    let mut m = Movie::load(&src, &opts).unwrap();
    assert_eq!(m.meta().params.get("gain").map(String::as_str), Some("2"));
    assert_eq!(
        m.meta().params.get("label").map(String::as_str),
        Some("(none)")
    );
    assert_eq!(px(&m.render_frame(5).unwrap(), 0, 0), [64, 0, 0, 255]); // level .5 * gain .5, no beat yet
    assert_eq!(px(&m.render_frame(15).unwrap(), 0, 0), [128, 128, 64, 255]); // one beat
    // A live host overrides the signal.
    m.set_signal("level", 2.0);
    assert_eq!(px(&m.render_frame(5).unwrap(), 0, 0)[0], 255);
    // Defaults when the host supplies nothing.
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    assert_eq!(px(&m.render_frame(5).unwrap(), 0, 0), [0, 0, 0, 255]);
}

/// Arrays, names and dictionaries from the host (#75) arrive as PostScript
/// values, read without running anything.
#[test]
fn literal_params_arrive_as_values() {
    let src = format!(
        "{HEAD}/scene {{ [/A /B /C /D /E /F] {{ null param dup type =only ( ) print == }} forall }} def"
    );
    let mut opts = Options::default();
    for (k, v) in [
        ("A", "[1 2.5 (x) /y]"),
        ("B", "/sym"),
        ("C", "<< /Grid [65 5] /On true >>"),
        ("D", "(/tmp/a.png)"),
        ("E", "3"),
        ("F", "hello"),
    ] {
        opts.params
            .insert(k.into(), Param::from_command_line(v).unwrap());
    }
    let mut m = Movie::load(&src, &opts).unwrap();
    m.take_output();
    m.render_frame(0).unwrap();
    let out = m.take_output();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "arraytype [1 2.5 (x) /y]");
    assert_eq!(lines[1], "nametype /sym");
    assert!(lines[2].starts_with("dicttype "), "{out}");
    assert_eq!(lines[3], "stringtype (/tmp/a.png)");
    assert_eq!(lines[4], "realtype 3.0");
    assert_eq!(lines[5], "stringtype (hello)");
    // The dictionary's values, and a JSON object as the browser gives it.
    let src = format!(
        "{HEAD}/scene {{ /C null param dup /Grid get == /On get == /J null param dup /a get == /b get == }} def"
    );
    opts.params.insert(
        "J".into(),
        Param::from_json(r#"{"a": [1, "dusk"], "b": null}"#).unwrap(),
    );
    let mut m = Movie::load(&src, &opts).unwrap();
    m.take_output();
    m.render_frame(0).unwrap();
    assert_eq!(m.take_output(), "[65 5]\ntrue\n[1 (dusk)]\nnull\n");
}

/// #340: `/name t signalat` is the one reading `/name t t 2 signalbetween
/// 0 get` made, and `signalbetween` takes n = 1, the reading at t1.
#[test]
fn a_signal_can_be_read_at_a_given_movie_time() {
    let src = format!(
        "{HEAD}/scene {{
           [ -1 0 0.25 0.5 1 1.7 5 ] {{
             dup /level exch signalat exch /level exch dup 2 signalbetween 0 get
             eq == }} forall
           [ -1 0 0.25 0.5 1 1.7 5 ] {{ /level exch signalat == }} forall
           /nope 0.5 signalat == /nope 0.5 0.5 2 signalbetween 0 get ==
           /level 0 0.5 1 signalbetween == }} def"
    );
    let opts = Options {
        signals: psanim::Signals::from_csv("t,level\n0,0\n1,10\n").unwrap(),
        ..Options::default()
    };
    let mut m = Movie::load(&src, &opts).unwrap();
    m.take_output();
    m.render_frame(0).unwrap();
    let out = m.take_output();
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[..7].iter().all(|l| *l == "true"), "{out}");
    // Before the first reading the first value, between them the line, after
    // the last the last.
    assert_eq!(
        lines[7..14],
        ["0.0", "0.0", "2.5", "5.0", "10.0", "10.0", "10.0"],
        "{out}"
    );
    assert_eq!(lines[14..16], ["0.0", "0.0"], "{out}");
    // One reading is the one at t1.
    assert_eq!(lines[16], "[5.0]", "{out}");
}

#[test]
fn a_signal_has_a_past_that_a_movie_can_read() {
    // 10 FPS; level rises 0 -> 10 over the first second, then holds.
    let src = format!(
        "{HEAD}/scene {{ /level 0.5 signalago == /level 1 3 signalseries == /level 0 1 3 signalbetween ==
                  signaltime == /level hassignal == /nope hassignal == /nope 1 signalago == }} def"
    );
    let opts = Options {
        signals: psanim::Signals::from_csv("t,level\n0,0\n1,10\n").unwrap(),
        ..Options::default()
    };
    let mut m = Movie::load(&src, &opts).unwrap();
    m.take_output();
    m.render_frame(10).unwrap(); // t = 1
    let out = m.take_output();
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "5.0", "{out}");
    assert_eq!(lines[1], "[0.0 5.0 10.0]", "{out}");
    assert_eq!(lines[2], "[0.0 5.0 10.0]", "{out}");
    assert_eq!(lines[3], "1.0", "{out}");
    assert_eq!(&lines[4..], ["true", "false", "0.0"], "{out}");
    // A live host records readings as they come; the movie reads between them.
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    m.record_signal("level", 0.0, 0.0);
    m.record_signal("level", 1.0, 10.0);
    m.take_output();
    m.render_at(1.0).unwrap();
    assert!(m.take_output().starts_with("5.0\n[0.0 5.0 10.0]"));
    // signaltime is the movie's clock inside a component too.
    let src = format!(
        "{HEAD}/c << /Size [10 10] /Duration 9 /Scene {{ globaltime == signaltime == }} >> component
         /scene {{ /c << /At 0.5 >> place }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap();
    m.take_output();
    m.render_at(2.0).unwrap();
    assert_eq!(m.take_output(), "1.5\n2.0\n");
}

const BOUNCE: &str = "<< /Size [64 48] /Duration 4 /FPS 10 /StepRate 50 >> animation
    /x 5 def /vx 40 def /bounces 0 def
    /step { /h dt def
      /x x vx h mul add def
      x 60 gt { /vx vx neg def /bounces bounces 1 add def } if
      x 4 lt  { /vx vx neg def } if
      % a little randomness, to check replay reproduces it
      /x x rand 100 mod 100 div 0.5 sub 0.2 mul add def
    } def
    /scene { 1 setgray x 2 sub 22 4 4 rectfill
             /x 999 def   % the scene cannot corrupt the simulation
           } def";

#[test]
fn stateful_movies_replay_to_the_same_frames() {
    let mut m = Movie::load(BOUNCE, &Options::default()).unwrap();
    assert_eq!(m.meta().mode, Mode::Stateful);
    assert_eq!(m.meta().tick_rate, 50.0);
    let forward: Vec<Vec<u8>> = (0..40)
        .map(|k| m.render_frame(k).unwrap().premultiplied.to_vec())
        .collect();
    assert_ne!(forward[0], forward[5]);
    // The ball moves about 4 units a frame at first.
    let col = |buf: &[u8]| (0..64).find(|x| buf[(24 * 64 + x) * 4] > 0).unwrap();
    assert!((col(&forward[5]) as i64 - col(&forward[0]) as i64 - 20).abs() <= 2);
    // Backward, random access, repeated: identical.
    for k in [39, 0, 20, 19, 21, 3, 3, 38] {
        assert_eq!(
            m.render_frame(k).unwrap().premultiplied,
            &forward[k as usize][..],
            "frame {k}"
        );
    }
    // A fresh movie jumping straight to a late frame agrees.
    let mut cold = Movie::load(BOUNCE, &Options::default()).unwrap();
    assert_eq!(
        cold.render_frame(33).unwrap().premultiplied,
        &forward[33][..]
    );
}

#[test]
fn stateful_result_does_not_depend_on_the_output_frame_rate() {
    let mut a = Movie::load(BOUNCE, &Options::default()).unwrap();
    let mut b = Movie::load(
        BOUNCE,
        &Options {
            fps: Some(25.0),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(b.meta().tick_rate, 50.0);
    // t = 2.0 is frame 20 at 10 fps and frame 50 at 25 fps.
    let fa = a.render_frame(20).unwrap().premultiplied.to_vec();
    assert_eq!(b.render_frame(50).unwrap().premultiplied, &fa[..]);
}

const TRAIL: &str =
    "<< /Size [64 48] /Duration 6 /FPS 10 /Persist true /Background [0 0 0] >> animation
    /scene { 1 setgray frame 1 add 0 1 48 rectfill } def";

#[test]
fn persistent_movies_accumulate_and_seek() {
    let mut m = Movie::load(TRAIL, &Options::default()).unwrap();
    assert_eq!(m.meta().mode, Mode::Persistent);
    let lit = |f: &psanim::Frame| (0..64).filter(|x| px(f, *x, 10)[0] == 255).count();
    // Frame k has painted columns 1..=k+1.
    assert_eq!(lit(&m.render_frame(0).unwrap()), 1);
    assert_eq!(lit(&m.render_frame(9).unwrap()), 10);
    assert_eq!(lit(&m.render_frame(45).unwrap()), 46);
    // Seeking back restores the canvas of that moment (across a checkpoint).
    assert_eq!(lit(&m.render_frame(25).unwrap()), 26);
    assert_eq!(lit(&m.render_frame(3).unwrap()), 4);
    assert_eq!(lit(&m.render_frame(59).unwrap()), 60);
    let mut cold = Movie::load(TRAIL, &Options::default()).unwrap();
    let a = cold.render_frame(30).unwrap().premultiplied.to_vec();
    assert_eq!(m.render_frame(30).unwrap().premultiplied, &a[..]);
}

#[test]
fn a_persistent_movie_can_show_an_overlay_that_is_not_kept() {
    // The painting adds one column per frame; the overlay is a marker at
    // the brush, which must not be left behind in the painting.
    let src = "<< /Size [64 48] /Duration 3 /FPS 10 /Persist true /Background [0 0 0] >> animation
        /scene { 1 setgray frame 0 1 20 rectfill } def
        /overlay { 1 0 0 setrgbcolor frame 24 4 4 rectfill } def";
    let mut m = Movie::load(src, &Options::default()).unwrap();
    let f = m.render_frame(10).unwrap();
    assert_eq!(px(&f, 11, 21), [255, 0, 0, 255], "the overlay is shown");
    assert_eq!(px(&f, 5, 40)[0], 255, "over the painting");
    let f = m.render_frame(20).unwrap();
    assert_eq!(
        px(&f, 11, 21),
        [0, 0, 0, 255],
        "and an earlier frame's overlay is gone"
    );
    assert_eq!(px(&f, 21, 21), [255, 0, 0, 255]);
    // Seeking back still gives the same frame.
    let again = m.render_frame(10).unwrap().premultiplied.to_vec();
    let mut cold = Movie::load(src, &Options::default()).unwrap();
    assert_eq!(cold.render_frame(10).unwrap().premultiplied, &again[..]);
    assert_eq!(cold.last_frame_ticks(), 11);
}

#[test]
fn redefining_a_psanim_word_is_reported() {
    let m = load("/width 300 def /frame { } def /scene { 1 setgray 0 0 8 8 rectfill } def");
    assert_eq!(m.meta().shadowed, ["frame", "width"]);
    let m = load("/scene { 1 setgray 0 0 8 8 rectfill } def");
    assert!(m.meta().shadowed.is_empty());
    // A word the prelude defines is reported only when the program replaces it.
    let m = load("/vignette { pop } def /scene { } def");
    assert_eq!(m.meta().shadowed, ["vignette"]);
}

#[test]
fn motion_blur_averages_the_shutter_interval() {
    let src = "<< /Size [64 8] /Duration 1 /FPS 4 >> animation
               /scene { 1 setgray now 64 mul 0 2 8 rectfill } def";
    let mut sharp = Movie::load(src, &Options::default()).unwrap();
    let mut blur = Movie::load(
        src,
        &Options {
            motion_blur: Some(Some(MotionBlur {
                samples: 8,
                shutter: 1.0,
            })),
            ..Options::default()
        },
    )
    .unwrap();
    let lit = |f: &psanim::Frame| (0..64).filter(|x| px(f, *x, 4)[0] > 0).count();
    assert_eq!(lit(&sharp.render_frame(1).unwrap()), 2);
    let f = blur.render_frame(1).unwrap();
    // The bar travels 16 units during the frame: a streak, dimmer than the bar.
    assert!((14..=18).contains(&lit(&f)), "{}", lit(&f));
    assert!(px(&f, 24, 4)[0] < 80);
    // Declared in the program, and switched off by the host.
    let declared =
        "<< /Size [64 8] /Duration 1 /FPS 4 /MotionBlur 4 /Shutter 0.5 >> animation /scene { } def";
    let m = Movie::load(declared, &Options::default()).unwrap();
    assert_eq!(
        m.meta().motion_blur,
        Some(MotionBlur {
            samples: 4,
            shutter: 0.5
        })
    );
    let m = Movie::load(
        declared,
        &Options {
            motion_blur: Some(None),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(m.meta().motion_blur, None);
    // Not available to a simulation.
    let e = match Movie::load(
        BOUNCE,
        &Options {
            motion_blur: Some(Some(MotionBlur {
                samples: 4,
                shutter: 0.5,
            })),
            ..Options::default()
        },
    ) {
        Err(e) => e,
        Ok(_) => panic!(),
    };
    assert_eq!(e.kind, "options");
}

#[test]
fn setup_errors_carry_the_line() {
    let e = load_err("<< /Size [64 48] >> animation\n/scene { } def\n\n1 (two) add\n");
    assert_eq!(e.phase, Phase::Setup);
    assert_eq!(
        (e.kind.as_str(), e.command.as_deref(), e.line),
        ("typecheck", Some("add"), Some(4))
    );
    assert_eq!(e.stack, ["1", "(two)"]);
    assert!(e.to_string().contains("[line 4]"));
    let e = load_err("<< /Size [64 48] >> animation\n/scene { (unterminated } def");
    assert_eq!(e.kind, "syntaxerror");
}

#[test]
fn frame_errors_say_which_frame_and_suggest_a_fix() {
    let mut m = load("/scene { now 0.5 ge { 0 0 1 durring } if } def");
    assert!(m.render_frame(2).is_ok());
    let e = m.render_frame(7).unwrap_err();
    assert_eq!(
        e.phase,
        Phase::Frame {
            index: 7,
            time: 0.7
        }
    );
    assert_eq!(
        (e.kind.as_str(), e.command.as_deref()),
        ("undefined", Some("durring"))
    );
    assert!(e.hint.as_deref().unwrap().contains("`during`"), "{e}");
    assert_eq!(e.line, None);
    assert_eq!(e.to_json()["frame"], 7);
    // The movie still renders other frames afterwards.
    assert!(m.render_frame(3).is_ok());

    let mut m = load("/scene { 0.5 /cubic-oot ease pop } def");
    let e = m.render_frame(0).unwrap_err();
    assert_eq!(e.kind, "rangecheck");
    assert!(e.hint.unwrap().contains("/cubic-out"));

    let mut m = load("/scene { 0 1 during } def");
    let e = m.render_frame(0).unwrap_err();
    assert!(e.hint.unwrap().contains("procedure"));
}

/// #738: `mod` with a real says so, and which: the stack shows a real 0 as
/// `0`. Any other wrong operand keeps the plain hint.
#[test]
fn mod_of_a_real_suggests_fmod_and_cvi() {
    let hint = |code: &str| {
        let mut m = load(&format!("120 tempo /scene {{ {code} pop }} def"));
        let e = m.render_frame(0).unwrap_err();
        assert_eq!((&*e.kind, e.command.as_deref()), ("typecheck", Some("mod")));
        e.hint.unwrap()
    };
    for (code, real) in [
        ("countnow 4 mod", "0.0 here"),
        ("7 2.5 mod", "2.5 here"),
        ("1.5 2.5 mod", "1.5 here"),
    ] {
        let h = hint(code);
        assert!(
            h.contains(real) && h.contains("fmod") && h.contains("cvi"),
            "{code}: {h}"
        );
    }
    assert!(hint("(a) 2.5 mod").contains("wrong type"));
    let setup = load_err(&format!("{HEAD}2.5 2 mod pop /scene {{ }} def"));
    assert!(setup.hint.unwrap().contains("2.5 here"));
}

#[test]
fn frame_errors_show_where_in_the_program() {
    let mut m = load(
        "/petal { 0 0 moveto 10 (x) lineto stroke } def
         /flower { 4 { petal 90 rotate } repeat } def
         /scene { 32 24 translate 0.2 1.5 { gsave flower grestore } during 1 setgray } def",
    );
    let e = m.render_frame(5).unwrap_err();
    assert_eq!(e.command.as_deref(), Some("lineto"));
    let names: Vec<Option<&str>> = e.backtrace.iter().map(|t| t.procedure.as_deref()).collect();
    // petal, the repeat body, flower's caller (the during body), scene.
    assert_eq!(names.first(), Some(&Some("petal")), "{e}");
    assert_eq!(names.last(), Some(&Some("scene")), "{e}");
    assert_eq!(
        e.backtrace[0].excerpt,
        "0 0 moveto 10 (x) >>> lineto <<< stroke"
    );
    // The prelude's own plumbing is not in the way.
    assert!(
        e.backtrace.iter().all(|t| !t.excerpt.contains(".timepop")),
        "{e}"
    );
    let text = e.to_string();
    assert!(
        // The declaration is line 1 of this movie; `petal` is on line 2.
        text.contains("in petal (line 2): 0 0 moveto 10 (x) >>> lineto <<< stroke"),
        "{text}"
    );
    assert_eq!(e.to_json()["backtrace"][0]["procedure"], "petal");
    // A scene failing at its very last operator is still located.
    let mut m = load("/scene { 1 setgray 5 5 moveto (no font) show } def");
    let e = m.render_frame(0).unwrap_err();
    assert_eq!(e.backtrace[0].procedure.as_deref(), Some("scene"), "{e}");
    assert!(e.backtrace[0].excerpt.ends_with(">>> show <<<"));
}

#[test]
fn declaration_errors_are_explained() {
    let e = load_err("<< /Size [64 48] /Durration 3 >> animation /scene { } def");
    assert_eq!((e.phase, e.kind.as_str()), (Phase::Load, "declaration"));
    assert!(e.hint.unwrap().contains("/Duration"));
    let e = load_err("<< /Size [64.5 48] >> animation /scene { } def");
    assert!(e.message.contains("/Size"));
    let e = load_err("<< /Size [64 48] >> animation /draw { } def");
    assert!(e.message.contains("`scene`") && e.hint.unwrap().contains("/scene"));
    let e = load_err("<< /Size [64 48] /Duration -1 >> animation /scene { } def");
    assert_eq!(e.kind, "options");
    // The key at fault, and the message a sentence in order (#828).
    let fault = |keys: &str| {
        let e = load_err(&format!("<< {keys} >> animation /scene {{ }} def"));
        let said = e.message.strip_prefix("/").unwrap_or("").to_string();
        assert_eq!(e.kind, "declaration", "{said}");
        said.replace(" in the animation dictionary", "")
    };
    assert_eq!(fault("/FPS 0"), "FPS must be above 0 and at most 1000");
    assert_eq!(
        fault("/StepRate -1"),
        "StepRate must be above 0 and at most 10000"
    );
    for (cues, says) in [
        ("3", "Cues must be an array of cues, each [t /name], "),
        (
            "[ << >> ]",
            "Cues: cue 0 is not an array. A cue is [t /name], ",
        ),
        ("[ [1 /a] [2] ]", "Cues: cue 1 has 1 elements, not 2 or 3. "),
        ("[ [(a) /a] ]", "Cues: cue 0's time must be a number "),
        ("[ [1 2] ]", "Cues: cue 0's sound must be a name "),
        (
            "[ [1 /a 7] ]",
            "Cues: cue 0's third element must be a gain ",
        ),
        ("[ [1 /a << /Gain 7 >>] ]", "Cues: cue 0: sound's /Gain "),
        (
            "[ 10001 { [1 /a] } repeat ]",
            "Cues may have at most 10000 cues, not 10001",
        ),
    ] {
        let said = fault(&format!("/Cues {cues}"));
        assert!(said.starts_with(says), "{said}");
    }
    let e = load_err("42 animation /scene { } def");
    assert!(e.hint.unwrap().contains("dictionary"));
    // A custom scene name.
    let mut m = Movie::load(
        "<< /Size [8 8] /Scene /draw >> animation /draw { 1 setgray 0 0 8 8 rectfill } def",
        &Options::default(),
    )
    .unwrap();
    assert_eq!(px(&m.render_frame(0).unwrap(), 0, 0)[0], 255);
}

#[test]
fn budgets_bound_setup_and_frames() {
    let mut opts = Options::default();
    opts.budget.setup = psanim::Limits::none().with_max_steps(50_000);
    opts.budget.frame = psanim::Limits::none().with_max_steps(20_000);
    let e = match Movie::load(&format!("{HEAD}{{ }} loop /scene {{ }} def"), &opts) {
        Err(e) => e,
        Ok(_) => panic!(),
    };
    assert_eq!(
        (e.phase, e.kind.as_str(), e.limit),
        (Phase::Setup, "limitexceeded", Some("steps"))
    );
    let mut m = Movie::load(
        &format!("{HEAD}/scene {{ frame 3 eq {{ {{ }} loop }} if 100 {{ 1 pop }} repeat }} def"),
        &opts,
    )
    .unwrap();
    m.render_frame(0).unwrap();
    assert!(
        (200..2000).contains(&m.last_frame_steps()),
        "{}",
        m.last_frame_steps()
    );
    let e = m.render_frame(3).unwrap_err();
    assert_eq!((e.kind.as_str(), e.limit), ("limitexceeded", Some("steps")));
    assert!(e.hint.unwrap().contains("budget"));
    assert!(m.render_frame(4).is_ok());
}

#[test]
fn programs_cannot_write_files_or_read_outside_their_roots() {
    let dir = std::env::temp_dir().join(format!("psanim-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("out.txt");
    // Written with `/` in the PostScript string: a `\` there is an escape,
    // and Windows takes `/` as well (#2).
    let name = target.display().to_string().replace('\\', "/");
    let e = load_err(&format!(
        "{HEAD}({name}) (w) file closefile /scene {{ }} def"
    ));
    assert_eq!(e.kind, "invalidfileaccess");
    assert!(!target.exists());
    std::fs::write(&target, "secret").unwrap();
    let read = format!("{HEAD}({name}) (r) file closefile /scene {{ }} def");
    // Open by default, as for any program you run yourself...
    assert!(Movie::load(&read, &Options::default()).is_ok());
    // ...and confined when the host says so; the built-in libraries still load.
    let confined = Options {
        read_roots: Some(vec![]),
        ..Options::default()
    };
    assert!(Movie::load(&read, &confined).is_err());
    assert!(
        Movie::load(
            &format!("{HEAD}(lib/artkit.ps) run /scene {{ }} def"),
            &confined
        )
        .is_ok()
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn interrupt_stops_a_render() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    let stop = Arc::new(AtomicBool::new(false));
    let mut m = Movie::load(
        &format!("{HEAD}/scene {{ {{ }} loop }} def"),
        &Options {
            interrupt: Some(stop.clone()),
            ..Options::default()
        },
    )
    .unwrap();
    let s = stop.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(40));
        s.store(true, Ordering::Relaxed);
    });
    let e = m.render_frame(0).unwrap_err();
    t.join().unwrap();
    assert_eq!(e.kind, "interrupt");
}

#[test]
fn showpage_in_a_scene_is_harmless_and_the_wall_clock_is_the_movie_clock() {
    let mut m = load("/scene { 1 setgray 0 0 64 48 rectfill showpage } def");
    for k in 0..3 {
        assert_eq!(px(&m.render_frame(k).unwrap(), 5, 5)[0], 255);
    }
    assert_eq!(eval_at("", "realtime", 5), 500.0);
    assert_eq!(eval_at("", "usertime", 5), 500.0);
}

#[test]
fn a_font_set_in_setup_does_not_carry_and_the_error_says_so() {
    let mut m = load("/Helvetica findfont 10 scalefont setfont /scene { 5 5 moveto (x) show } def");
    let e = m.render_frame(0).unwrap_err();
    assert_eq!(e.kind, "invalidfont");
    assert!(e.hint.unwrap().contains("inside the scene"));
}

#[test]
fn pscat_libraries_work_inside_a_movie() {
    // artkit's palette and star, loaded in setup, used every frame.
    let mut m = load(
        "(lib/artkit.ps) run
         /scene { 32 24 translate now 90 mul rotate 1 0.8 0.2 setrgbcolor 0 0 18 8 5 star fill } def",
    );
    let a = m.render_frame(0).unwrap().premultiplied.to_vec();
    assert!(
        a.chunks(4).any(|p| p[0] > 200 && p[2] < 100),
        "a star was drawn"
    );
    assert_ne!(m.render_frame(3).unwrap().premultiplied, &a[..]);
}

/// How many pixels of row `y` have any ink.
fn lit_in_row(frame: &psanim::Frame, y: u32) -> usize {
    (0..frame.width)
        .filter(|&x| px(frame, x, y)[0] > 40)
        .count()
}

#[test]
fn onplane_facing_the_eye_is_plain_drawing() {
    let draw = "1 setgray 8 8 40 30 rectfill 2 setlinewidth newpath 32 24 10 0 360 arc stroke";
    let mut a = load(&format!("/scene {{ {draw} }} def"));
    let mut b = load(&format!("/scene {{ {{ {draw} }} << >> onplane }} def"));
    let (fa, fb) = (a.render_frame(0).unwrap(), b.render_frame(0).unwrap());
    let differ = fa
        .premultiplied
        .iter()
        .zip(fb.premultiplied)
        .filter(|(p, q)| p.abs_diff(**q) > 24)
        .count();
    // The stroke is outlined by strokepath and filled, so its edge pixels
    // may round differently; the shapes are the same.
    assert!(differ < 40, "{differ} channels differ");
}

#[test]
fn onplane_foreshortens_what_is_far() {
    // A square on a floor tilted away: its far edge is narrower and it is
    // squashed vertically. Rows are counted from the top of the frame.
    let mut m = load(
        "/scene { 32 4 translate
           { 1 setgray -20 0 40 40 rectfill } << /Tilt 70 /Distance 60 >> onplane } def",
    );
    let f = m.render_frame(0).unwrap();
    let near = lit_in_row(&f, 43);
    let far = (0..43)
        .rev()
        .map(|y| (y, lit_in_row(&f, y)))
        .take_while(|r| r.1 > 0)
        .last()
        .unwrap();
    assert!(near >= 38, "near edge {near}");
    assert!(far.1 * 3 < near * 2, "far edge {} vs near {near}", far.1);
    assert!(far.0 > 30, "squashed: the top is at row {}", far.0);
}

#[test]
fn onplane_leaves_defs_where_they_belong_and_the_built_ins_alone() {
    // A def inside lands in the caller's dictionary; afterwards fill is the
    // built-in again, even after nested planes.
    let v = eval_at(
        "",
        "{ /q 7 def { } << >> onplane userdict /fill known { /q q 100 add def } if } << >> onplane
         userdict /fill known { 1000 } { q } ifelse",
        0,
    );
    assert_eq!(v, 107.0);
}

#[test]
fn onplane_projects_text_strokes_and_clips() {
    let mut m = load(
        "/scene { 32 2 translate 1 setgray
           { /Helvetica-Bold findfont 14 scalefont setfont
             -28 0 moveto (AB) show (CD) show 2 0 (EF) ashow
             3 setlinewidth newpath -25 30 moveto 25 30 lineto stroke
             newpath -30 20 moveto 30 20 lineto 30 25 lineto -30 25 lineto closepath clip -30 0 60 60 rectfill
           } << /Tilt 50 /Distance 120 >> onplane } def",
    );
    let f = m.render_frame(0).unwrap_or_else(|e| panic!("{e}"));
    assert!(lit_in_row(&f, 40) > 20, "the text is drawn");
}

#[test]
fn onplane_cuts_away_what_is_behind_the_eye_and_fades_the_distance() {
    // The plane tipped flat: -y runs towards and past the eye.
    let mut m = load(
        "/scene { 32 24 translate 1 setgray
           { -20 -5000 40 5010 rectfill } << /Tilt 90 /Distance 50 /Eye [0 20] >> onplane } def",
    );
    let f = m.render_frame(0).unwrap_or_else(|e| panic!("{e}"));
    assert!(lit_in_row(&f, 47) > 0);
    // Past the end of the fade, nothing is drawn.
    let mut m = load(
        "/scene { 1 setgray { 0 0 64 48 rectfill } << /Depth 500 /Fade [100 200] >> onplane } def",
    );
    let f = m.render_frame(0).unwrap();
    assert!(f.premultiplied.as_chunks::<4>().0.iter().all(|p| p[0] < 10));
}

#[test]
fn planepoint_and_projectpath() {
    // Twice as far from the eye: half the size, about the eye point.
    let v = eval_at(
        "",
        "40 20 << /Depth 100 /Distance 100 >> planepoint pop exch pop",
        0,
    );
    assert_eq!(v, 10.0);
    let v = eval_at(
        "",
        "newpath 0 0 moveto 40 0 lineto 40 20 lineto closepath
         << /Depth 100 /Distance 100 >> projectpath pathbbox pop exch pop exch pop",
        0,
    );
    assert_eq!(v, 20.0);
}

#[test]
fn strings_written_by_a_scene_survive_the_rollback_and_are_found() {
    // `restore` does not roll string contents back: a scene that writes into
    // a string made in setup changes it for every later frame.
    let mut m = load(
        "/buf 4 string def buf 0 65 put
         /table << /name (abc) /rows [ (xy) (zw) ] /note (read only) >> def
         /scene { buf 0 buf 0 get 1 add put
                  table /rows get 1 get 0 66 put
                  /local 4 string def local 0 7 put } def",
    );
    let before = m.string_snapshot().unwrap().expect("a pure movie");
    assert!(
        before.len() >= 5,
        "buf, name, two rows, note: {}",
        before.len()
    );
    assert!(
        m.string_snapshot()
            .unwrap()
            .unwrap()
            .changed_since(&before)
            .is_empty()
    );
    m.render_frame(0).unwrap();
    m.render_frame(1).unwrap();
    let after = m.string_snapshot().unwrap().unwrap();
    assert_eq!(after.changed_since(&before), vec!["buf", "table/rows[1]"]);
}

#[test]
fn a_literal_string_in_a_procedure_is_found_when_a_scene_writes_into_it() {
    // A string literal in a procedure body is one string shared by every call:
    // the write below changes it for every later frame, so it is found, and so
    // is one in a procedure nested in another. A literal that is only read is not.
    let mut m = load(
        "/stamp { (abcd) dup 0 now cvi 65 add put pop } def
         /outer { { (wxyz) dup 1 90 put pop } exec (read only) pop } def
         /scene { stamp outer } def",
    );
    let before = m.string_snapshot().unwrap().expect("a pure movie");
    assert!(before.len() >= 3, "{}", before.len());
    m.render_frame(1).unwrap();
    let after = m.string_snapshot().unwrap().unwrap();
    assert_eq!(
        after.changed_since(&before),
        vec!["outer{0}{0}", "stamp{0}"]
    );
}

#[test]
fn only_a_pure_movie_has_a_string_snapshot() {
    let mut m = load("/step { } def /scene { } def");
    assert!(m.string_snapshot().unwrap().is_none());
}

#[test]
fn a_failing_frame_carries_what_it_printed() {
    let src = "<< /Size [8 8] /Duration 1 /FPS 4 >> animation
        /scene { (before the fall) == frame 2 eq { nosuchword } if } def";
    // Serial and parallel: the error holds frame 2's output.
    for threads in [1, 4] {
        let err =
            psanim::render::render_frames(src, &Options::default(), &[0, 1, 2, 3], threads, |_| {
                Ok(())
            })
            .unwrap_err();
        assert_eq!(err.kind, "undefined");
        assert!(
            err.printed.text.contains("(before the fall)"),
            "{threads}: {:?}",
            err.printed
        );
        assert_eq!(err.to_json()["printed"], "(before the fall)\n");
    }
}

#[test]
fn setup_output_is_no_frames_whatever_the_thread_count() {
    let src = "<< /Size [8 8] /Duration 1 /FPS 4 >> animation
        (from setup) ==
        /scene { (frame) == } def";
    let mut outs = Vec::new();
    for threads in [1, 4] {
        let mut seen = Vec::new();
        psanim::render::render_frames(src, &Options::default(), &[0, 1, 2, 3], threads, |f| {
            seen.push(f.printed.text);
            Ok(())
        })
        .unwrap();
        outs.push(seen);
    }
    assert_eq!(outs[0], outs[1]);
    assert_eq!(outs[0][0], "(frame)\n");
}

/// A persistent movie that prints, in setup, the scene and the overlay,
/// what it is told about its steps.
const STEPS: &str = "<< /Size [16 16] /Duration 2 /FPS 30 /Persist true >> animation
    (setup ) print steprate =only ( ) print dt 30 mul =only ( ) print stepnow == 
    /scene { frame 6 eq { (scene ) print steprate =only ( ) print stepnow =only ( ) print frame == } if
      1.8 stepat stepnow eq { (kept ) print stepnow == } if } def
    /overlay { (overlay ) print steprate =only ( ) print stepnow == } def";

#[test]
fn a_persistent_movie_counts_its_steps_at_the_declared_rate_under_any_fps() {
    // #122: under --fps 20 the scene still steps at 30, and setup, the
    // scene and the overlay agree on it.
    let mut m = Movie::load(
        STEPS,
        &Options {
            fps: Some(20.0),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(m.take_output(), "setup 30.0 1.0 0\n");
    m.render_at(0.2).unwrap();
    // 0.2 s is step 6 at 30.
    assert_eq!(m.take_output(), "scene 30.0 6 6\noverlay 30.0 6\n");
    // Frame 7 at 20 fps is 0.35 s: the canvas holds step 10.
    m.render_frame(7).unwrap();
    assert_eq!(m.take_output(), "overlay 30.0 10\n");
}

#[test]
fn stepat_is_true_on_exactly_one_step() {
    // #121: `now dt sub` at step 55 is not exactly step 54's `now`, so a
    // test built on it fires on both. 1.8 s is reached on step 54 alone.
    let mut m = Movie::load(STEPS, &Options::default()).unwrap();
    m.render_frame(59).unwrap();
    let out = m.take_output();
    assert_eq!(out.matches("kept").count(), 1, "{out}");
    assert!(out.contains("kept 54\n"), "{out}");
    let eval = |expr: &str| eval_at("", expr, 0);
    assert_eq!(eval("1.8 stepat") as i64, 18, "at 10 fps");
    assert_eq!(eval("0.15 stepat") as i64, 2);
    assert_eq!(eval("-3 stepat") as i64, 0);
    assert_eq!(eval("steprate") as i64, 10);
    assert_eq!(
        eval_at("", "stepnow", 7) as i64,
        7,
        "a pure movie's step is its frame"
    );
}

#[test]
fn a_persistent_canvas_is_the_same_played_or_sought() {
    // Faint fills laid one a step: PSCat composites a fill through a 16-bit
    // shadow of the page, which showing a frame's overlay (or seeking from
    // a checkpoint) drops. The kept canvas must not depend on that.
    let src =
        "<< /Size [32 16] /Duration 8 /FPS 10 /Persist true /Background [0.9 0.9 0.9] >> animation
        /scene { 0.1 0.4 0.3 setrgbcolor 0.07 setalpha newpath 0 0 moveto 32 0 lineto 32 16 lineto 0 16 lineto closepath fill } def
        /overlay { } def";
    let mut played = Movie::load(src, &Options::default()).unwrap();
    for k in 0..79 {
        played.render_frame(k).unwrap();
    }
    let a = played.render_frame(79).unwrap().premultiplied.to_vec();
    let mut sought = Movie::load(src, &Options::default()).unwrap();
    assert_eq!(sought.render_frame(79).unwrap().premultiplied, &a[..]);
    // Without an overlay too, across a checkpoint (every 2 s here). By
    // 6 s a step moves a pixel under half a level: 8 bits alone stall.
    // A veil over the past and a moving mark, as modes.md's trail.
    let bare_src = "<< /Size [64 36] /Duration 8 /FPS 10 /Persist true /Background [0.96 0.94 0.88] >> animation
        /scene { 0.96 0.94 0.88 setrgbcolor 0.04 setalpha 0 0 64 36 rectfill 1 setalpha
          0.1 0.2 0.5 setrgbcolor 32 now 150 mul cos 24 mul add 18 now 210 mul sin 12 mul add 3 0 360 arc fill } def";
    let mut bare = Movie::load(bare_src, &Options::default()).unwrap();
    for k in 0..79 {
        bare.render_frame(k).unwrap();
    }
    let b = bare.render_frame(79).unwrap().premultiplied.to_vec();
    let mut cold = Movie::load(bare_src, &Options::default()).unwrap();
    assert_eq!(cold.render_frame(79).unwrap().premultiplied, &b[..]);
    cold.render_frame(65).unwrap(); // back: from the checkpoint at 6 s
    assert_eq!(cold.render_frame(79).unwrap().premultiplied, &b[..]);
}

#[test]
fn a_simulation_counts_steps_at_its_step_rate_in_setup_too() {
    // /FPS 30 /StepRate 120: setup and the scene agree on the step rate
    // (once the step procedure is defined), and setup's dt is the scene's,
    // a frame's.
    let src = "<< /Size [16 16] /Duration 1 /FPS 30 /StepRate 120 >> animation
        /step { } def
        (setup ) print steprate =only ( ) print 1 stepat =only ( ) print dt 30 mul ==
        /scene { (scene ) print steprate =only ( ) print 1 stepat =only ( ) print dt 30 mul == } def";
    let mut m = Movie::load(src, &Options::default()).unwrap();
    assert_eq!(m.take_output(), "setup 120.0 120 1.0\n");
    m.render_frame(3).unwrap();
    assert_eq!(m.take_output(), "scene 120.0 120 1.0\n");
    // Before the step procedure is defined the movie is not yet a
    // simulation: setup reads the frame rate, as a pure movie's scene does.
    let early = "<< /Size [16 16] /Duration 1 /FPS 30 /StepRate 120 >> animation
        steprate == /step { } def /scene { } def";
    let mut m = Movie::load(early, &Options::default()).unwrap();
    assert_eq!(m.take_output(), "30.0\n");
}

/// `raise` stops with the program's own message, in setup (before
/// `animation` too) and in a frame.
#[test]
fn raise_stops_with_the_programs_own_message() {
    for source in [
        "(--param style must be /flat or /round) raise << /Size [8 8] >> animation /scene { } def",
        "<< /Size [8 8] >> animation (--param style must be /flat or /round) raise /scene { } def",
    ] {
        let e = load_err(source);
        assert_eq!(e.kind, "raised", "{e}");
        assert_eq!(e.message, "--param style must be /flat or /round", "{e}");
        assert!(e.hint.is_none(), "{e}");
    }
    let mut m = load("/scene { frame 2 eq { (no third frame) raise } if } def");
    m.render_frame(1).unwrap_or_else(|e| panic!("{e}"));
    let e = match m.render_frame(2) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e,
    };
    assert_eq!(e.kind, "raised", "{e}");
    assert_eq!(e.message, "no third frame", "{e}");
    // Caught, cleaned up after and stopped again, it is still that error.
    let e = load_err(
        "<< /Size [8 8] >> animation { (original reason) raise } stopped { /x 0 param pop stop } if /scene { } def",
    );
    assert_eq!(e.kind, "raised", "{e}");
    assert_eq!(e.message, "original reason", "{e}");
    // Given the wrong operand, or none, it fails as any word does, with
    // that error's own advice.
    for (source, kind) in [("42 raise", "typecheck"), ("raise", "stackunderflow")] {
        let e = load_err(&format!(
            "<< /Size [8 8] >> animation {source} /scene {{ }} def"
        ));
        assert_eq!(e.kind, kind, "{e}");
        assert!(e.hint.is_some(), "{e}");
    }
    // Caught, it is an error like any other, and does not describe a
    // later one.
    let e = load_err(
        "<< /Size [8 8] >> animation { (first) raise } stopped pop nosuchword /scene { } def",
    );
    assert_eq!(e.kind, "undefined", "{e}");
    assert!(e.message.contains("nosuchword"), "{e}");
}

/// A PSCat library loaded without what it needs fails with a sentence for
/// its "command": said plainly, with what to do, and no spelling advice.
#[test]
fn a_missing_library_prerequisite_is_said_plainly() {
    let e = load_err("<< /Size [8 8] >> animation (lib/drykit.ps) run /scene { } def");
    assert!(
        e.message.starts_with("drykit needs (lib/") && e.message.ends_with(" run first"),
        "{e}"
    );
    let hint = e.hint.clone().unwrap_or_default();
    assert!(hint.contains(".ps) run` before"), "{e}");
    assert!(
        !hint.contains("spelling") && !format!("{e}").contains("is not defined"),
        "{e}"
    );
}

/// One rule for the clock words under `--fps` (PSCatLabs/psanim#122):
/// `fps` is the rate frames are shown at and `steprate` the rate the movie
/// steps at, everywhere; `frame` and `dt` count whatever is running, a
/// step of a persistent scene or a simulation, or a frame shown otherwise;
/// and setup's `dt` is the one its scene will see (setup here runs after
/// the procedures are defined, so a simulation is one already). Declared at 30, shown
/// at 20, frame 4 is t = 0.2: step 6 of a persistent movie.
#[test]
fn the_clock_words_follow_one_rule_under_fps() {
    let report = "frame =only ( ) print dt 600 mul round cvi =only ( ) print fps cvi =only ( ) print steprate cvi ==";
    let opts = Options {
        fps: Some(20.0),
        ..Options::default()
    };
    let run = |head: &str, body: &str| {
        let src = format!(
            "<< /Size [16 16] /Duration 1 /FPS 30 {head} >> animation\n\
             {body}\n(setup ) print dt 600 mul round cvi =only ( ) print fps cvi =only ( ) print steprate cvi =="
        );
        let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"));
        let setup = m.take_output();
        m.render_frame(4).unwrap_or_else(|e| panic!("{e}"));
        (setup, m.take_output())
    };
    // A persistent movie: its scene runs once a declared step, steps 0..=6;
    // its overlay once, for the frame shown.
    let (setup, frames) = run(
        "/Persist true",
        &format!(
            "/scene {{ (scene ) print {report} }} def /overlay {{ (overlay ) print {report} }} def"
        ),
    );
    assert_eq!(setup, "setup 20 20 30\n");
    let mut want: String = (0..=6).map(|k| format!("scene {k} 20 20 30\n")).collect();
    want.push_str("overlay 4 30 20 30\n");
    assert_eq!(frames, want);
    // A simulation at /StepRate 120: its step runs once a tick, its scene
    // once, for the frame shown.
    let (setup, frames) = run(
        "/StepRate 120",
        &format!("/step {{ }} def /scene {{ (scene ) print {report} }} def"),
    );
    assert_eq!(setup, "setup 30 20 120\n");
    assert_eq!(frames, "scene 4 30 20 120\n");
    // A pure movie: frames shown, at the shown rate.
    let (setup, frames) = run("", &format!("/scene {{ (scene ) print {report} }} def"));
    assert_eq!(setup, "setup 30 20 20\n");
    assert_eq!(frames, "scene 4 30 20 20\n");
}

/// An error in a frame names each of the movie's procedures that was
/// running with the line its failing element is written on. A procedure
/// made at run time, or one of a library's, has none.
#[test]
fn a_frame_error_names_the_line_in_the_movies_source() {
    let source = "<< /Size [16 16] /Duration 1 /FPS 4 >> animation\n\
                  /petal {\n\
                  \x20 10 10 moveto\n\
                  \x20 nosuchword\n\
                  } def\n\
                  /flower {\n\
                  \x20 gsave\n\
                  \x20 petal\n\
                  \x20 grestore\n\
                  } def\n\
                  /scene { flower } def\n";
    let mut m = Movie::load(source, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let e = match m.render_frame(0) {
        Ok(_) => panic!("expected an error"),
        Err(e) => e,
    };
    let named: Vec<(Option<&str>, Option<usize>, Option<&str>)> = e
        .backtrace
        .iter()
        .map(|t| (t.procedure.as_deref(), t.line, t.file.as_deref()))
        .collect();
    assert_eq!(named[0], (Some("petal"), Some(4), None), "{e}");
    assert_eq!(named[1], (Some("flower"), Some(8), None), "{e}");
    let text = format!("{e}");
    assert!(text.contains("in petal (line 4): "), "{text}");
    assert!(text.contains("in flower (line 8): "), "{text}");
    assert_eq!(e.to_json()["backtrace"][0]["line"], 4, "{e}");
    // The same in a later frame, and after other frames have run.
    let e2 = m.render_frame(2).map(|_| ()).unwrap_err();
    assert_eq!(e2.backtrace[0].line, Some(4), "{e2}");

    // The prelude's own procedures are never shown, named or not: a
    // failure inside `unicodefont`'s branches names the movie's lines only.
    let inside = "<< /Size [16 16] /Duration 1 /FPS 2 >> animation\n\
                  /label { /Helvetica findfont dup length dict copy dup /Encoding [] put unicodefont pop 0 pop } def\n\
                  /scene { label 0 pop } def\n";
    let mut m = Movie::load(inside, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let e = m.render_frame(0).map(|_| ()).unwrap_err();
    assert!(!format!("{e}").contains("prelude"), "{e}");
    assert!(e.backtrace.iter().all(|t| t.file.is_none()), "{e}");
    assert_eq!(e.backtrace[0].procedure.as_deref(), Some("label"), "{e}");
    assert_eq!(e.backtrace[0].line, Some(2), "{e}");

    // A procedure made at run time has no line, and says none.
    let made = "<< /Size [16 16] /Duration 1 >> animation\n\
                /built [ /nosuchword cvx ] cvx def\n\
                /scene { built } def\n";
    let mut m = Movie::load(made, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let e = m.render_frame(0).map(|_| ()).unwrap_err();
    assert!(
        e.backtrace
            .iter()
            .all(|t| t.procedure.as_deref() != Some("built") || t.line.is_none()),
        "{e}"
    );

    // A library's own procedures never show a line as if it were the
    // movie's: a failure inside a pk word names the movie's line only.
    // (The `0 pop` after each call keeps the caller on the stack: a
    // procedure whose last element is the call that fails has already
    // been left, and is not in the backtrace.)
    let lib = "<< /Size [16 16] /Duration 1 >> animation\n\
               /pkstage use /pktype use\n\
               /label {\n\
               \x20 (x) 5 /c showin 0 pop\n\
               } def\n\
               /scene { label 0 pop } def\n";
    let mut m = Movie::load(lib, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let e = m.render_frame(0).map(|_| ()).unwrap_err();
    assert!(
        e.backtrace
            .iter()
            .any(|t| t.procedure.as_deref() == Some("label")),
        "{e}"
    );
    for t in &e.backtrace {
        match t.procedure.as_deref() {
            Some("label") => assert_eq!((t.line, t.file.as_deref()), (Some(4), None), "{e}"),
            Some("scene") => assert_eq!((t.line, t.file.as_deref()), (Some(6), None), "{e}"),
            // Anything else would be a library's or the prelude's: it
            // must not carry a line that reads as the movie's.
            _ => assert!(t.line.is_none() || t.file.is_some(), "{e}"),
        }
    }
}

#[test]
fn a_clip_shorter_than_its_transitions_in_and_out_is_refused() {
    // B lasts 1 s with a 1 s transition each side: the one out would start
    // before the one in had finished, and C would cut in. Refused, both
    // when it plays and when it is measured.
    let film = "[ [3 /a] [1 /dissolve] [1 /b] [1 /dissolve] [3 /c] ]";
    let mut m = Movie::load(
        &format!(
            "<< /Size [40 20] /Duration 6 /FPS 10 >> animation
             /a {{ }} def /b {{ }} def /c {{ }} def
             /scene {{ {film} reel }} def"
        ),
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let e = m.render_at(3.5).map(|_| ()).expect_err("overlap");
    assert!(
        e.to_string()
            .contains("shorter than the transitions into and out of it together"),
        "{e}"
    );
    let e = Movie::load(
        &format!("/film {film} def << /Size [40 20] /Duration film reelduration >> animation"),
        &Options::default(),
    )
    .map(|_| ())
    .expect_err("measured");
    assert!(
        e.to_string().contains("shorter than the transitions"),
        "{e}"
    );
    // Exactly long enough, written in decimals, still plays.
    let mut m = Movie::load(
        "<< /Size [40 20] /Duration 3 /FPS 10 >> animation
         /a { } def /b { } def /c { } def
         /scene { [ [1 /a] [0.1 /dissolve] [0.3 /b] [0.2 /dissolve] [1 /c] ] reel } def",
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    m.render_at(1.0).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn the_storyboard_beats_are_in_the_meta() {
    let source = "[ /a 2 [0.5 /dissolve] /b 3 /c 1 ] storyboard
<< /Size [64 48] /Duration storylength /FPS 10 >> animation
/scene { /a { 0 0 64 48 rectfill } inbeat /b { 0 0 64 48 rectfill } inbeat /c { } inbeat } def";
    let m = Movie::load(source, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let beats: Vec<(&str, f64, f64, bool)> = m
        .meta()
        .beats
        .iter()
        .map(|b| (b.name.as_str(), b.start, b.end, b.transition_in))
        .collect();
    assert_eq!(
        beats,
        [
            ("a", 0.0, 2.0, false),
            ("b", 1.5, 4.5, true),
            ("c", 4.5, 5.5, false)
        ]
    );
    assert_eq!(m.meta().to_json()["beats"][1]["name"], "b");
    // A movie with no storyboard has no beats.
    assert!(load("/scene { } def").meta().beats.is_empty());
}

#[test]
fn frame_text_is_in_canvas_units_with_y_up() {
    let mut m = Movie::load(
        "<< /Size [200 100] /Duration 1 /FPS 10 >> animation
/scene { /Helvetica findfont 20 scalefont setfont 10 60 moveto (Hi) show } def",
        &Options {
            scale: Scale::Factor(2.0),
            ..Options::default()
        },
    )
    .unwrap_or_else(|e| panic!("{e}"));
    // Off by default.
    m.render_frame(0).unwrap();
    assert!(m.frame_text().is_empty());
    m.set_text_check(true);
    for k in [0, 1] {
        m.render_frame(k).unwrap();
        let text = m.frame_text();
        // One string a frame: each frame's record starts empty.
        assert_eq!(text.len(), 1, "{text:?}");
        let t = &text[0];
        assert_eq!((t.text.as_str(), t.font.as_str()), ("Hi", "Helvetica"));
        assert!((t.size - 20.0).abs() < 1e-6, "{t:?}");
        assert!((t.bbox[0] - 10.0).abs() < 1e-6, "{t:?}");
        assert!(
            t.bbox[1] < 60.0 && t.bbox[3] > 60.0 && t.bbox[3] < 100.0,
            "{t:?}"
        );
    }
}

#[test]
fn frame_text_holds_its_place_when_the_raster_height_is_rounded() {
    // 101 units at scale 0.5 is a 51-pixel raster, not 50.5: y is flipped
    // about the raster's own height.
    let source = "<< /Size [200 101] /Duration 1 /FPS 10 >> animation
/scene { /Helvetica findfont 20 scalefont setfont 10 60 moveto (Hi) show } def";
    let boxes: Vec<[f64; 4]> = [1.0, 0.5]
        .into_iter()
        .map(|f| {
            let mut m = Movie::load(
                source,
                &Options {
                    scale: Scale::Factor(f),
                    ..Options::default()
                },
            )
            .unwrap_or_else(|e| panic!("{e}"));
            m.set_text_check(true);
            m.render_frame(0).unwrap();
            m.frame_text()[0].bbox
        })
        .collect();
    for (a, b) in boxes[0].iter().zip(boxes[1]) {
        assert!((a - b).abs() < 0.01, "{boxes:?}");
    }
}

#[test]
fn reel_joins_are_where_the_clips_start_in_the_movies_time() {
    // A reel that starts 1 s in: its second clip starts 2 s later (a cut),
    // its third where the dissolve into it begins, 0.5 s before the second
    // ends.
    let source = "/one { } def /two { } def /three { } def
/film [ [2 /one] [3 /two] [0.5 /dissolve] [2 /three] ] def
<< /Size [64 48] /Duration film reelduration 1 add /FPS 10 >> animation
/scene { 1 100 { film reel } during } def";
    // The same reel shifted by `delayed` instead is found at the same times.
    let delayed = source.replace("1 100 { film reel } during", "1 { film reel } delayed");
    let mut d = Movie::load(&delayed, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    d.set_join_check(true);
    d.render_frame(20).unwrap();
    // One frame is not enough: a second at the same offset confirms it.
    assert!(d.reel_joins().is_empty());
    d.render_frame(21).unwrap();
    let joins = d.reel_joins();
    assert!(
        joins.len() == 2 && (joins[0] - 3.0).abs() < 1e-9 && (joins[1] - 5.5).abs() < 1e-9,
        "{joins:?}"
    );
    // Sped up, the reel's clock drifts from the movie's: nothing is listed.
    let fast = source.replace("1 100 { film reel } during", "2 { film reel } timescaled");
    let mut q = Movie::load(&fast, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    q.set_join_check(true);
    for k in [5, 6, 20, 21] {
        q.render_frame(k).unwrap();
    }
    assert!(q.reel_joins().is_empty(), "{:?}", q.reel_joins());
    let mut m = Movie::load(source, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    // Off by default.
    m.render_frame(20).unwrap();
    assert!(m.reel_joins().is_empty());
    m.set_join_check(true);
    // A frame before the reel draws finds none; one inside it finds all.
    m.render_frame(5).unwrap();
    assert!(m.reel_joins().is_empty());
    m.render_frame(20).unwrap();
    m.render_frame(60).unwrap();
    let joins = m.reel_joins();
    assert_eq!(joins.len(), 2, "{joins:?}");
    assert!((joins[0] - 3.0).abs() < 1e-9, "{joins:?}");
    assert!((joins[1] - 5.5).abs() < 1e-9, "{joins:?}");
}

/// Where a reel's transitions end, in the movie's time, with their length
/// and the clip each leads into: not one that ends with its clip, nor one
/// past the reel's scope. Recording changes no pixel.
#[test]
fn reel_transitions_are_listed_with_their_ends() {
    let ends = |clips: &str, stop: &str| {
        let source = format!(
            "/one {{ 1 setgray 0 0 now 9 mul 9 rectfill }} def
            /two {{ 0.5 setgray 9 9 now 9 mul 9 rectfill }} def
            << /Size [64 48] /Duration 20 /FPS 10 >> animation
            /scene {{ 1 {stop} {{ [ {clips} ] reel }} during }} def"
        );
        let load = || Movie::load(&source, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
        let (mut plain, mut m) = (load(), load());
        m.set_join_check(true);
        for k in [15, 16, 28, 29, 30, 50] {
            let off = plain.render_frame(k).unwrap().premultiplied.to_vec();
            assert!(off == m.render_frame(k).unwrap().premultiplied, "frame {k}");
            assert_eq!(m.reel_transitions().is_empty(), k == 15, "two confirm it");
        }
        assert!(plain.reel_transitions().is_empty(), "off by default");
        let round = |v: f64| (v * 1e6).round() / 1e6;
        m.reel_transitions()
            .into_iter()
            .map(|(end, length, clip)| (round(end), round(length), clip))
            .collect::<Vec<_>>()
    };
    let clips = "[2 /one] [0.5 /dissolve] [3 { two }] [1 /wipe-left] [4 /two]";
    let first = (3.0, 0.5, "2".to_string());
    assert_eq!(
        ends(clips, "20"),
        [first.clone(), (5.5, 1.0, "/two".into())]
    );
    // The scope ends 3 s into the reel, before its second transition does.
    assert_eq!(ends(clips, "4"), std::slice::from_ref(&first));
    // One as long as the clip it leads into ends with that clip.
    let whole = "[2 /one] [0.5 /dissolve] [2 { two }] [1 /dissolve] [1 /two] [2 /one]";
    assert_eq!(ends(whole, "20"), [first]);
    // Two that meet: the clip between them never draws alone.
    let meet = "[2 /one] [0.5 /dissolve] [1 /two] [0.5 /dissolve] [2 { one }]";
    assert_eq!(ends(meet, "20"), [(3.5, 0.5, "3".to_string())]);
}

/// Those in the storyboard of a placed component too, in the movie's time:
/// not one of the movie's own storyboard, nor of a component whose clock is
/// held or runs at another speed. Recording changes no pixel.
#[test]
fn component_transitions_are_listed_with_their_ends() {
    let ends = |opts: &str| {
        let source = format!(
            "[ /x 3 [1 /dissolve] /y 18 ] storyboard
            << /Size [64 48] /Duration 20 /FPS 10 >> animation
            /part << /Size [64 48] /Duration 8
              /Setup {{ [ /one 2 [0.5 /dissolve] /two 3 [1 /wipe-left] /three 4.5 ] storyboard }}
              /Scene {{
                /one {{ 1 setgray 0 0 now 9 mul 9 rectfill }} inbeat
                /two {{ 0.5 setgray 9 9 now 9 mul 9 rectfill }} inbeat
                /three {{ 0.7 setgray 9 20 now 9 mul 9 rectfill }} inbeat }} >> component
            /scene {{ /x {{ }} inbeat /y {{ }} inbeat /part << {opts} >> place }} def"
        );
        let load = || Movie::load(&source, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
        let (mut plain, mut m) = (load(), load());
        m.set_join_check(true);
        for k in [30, 31, 150, 151] {
            let off = plain.render_frame(k).unwrap().premultiplied.to_vec();
            assert!(off == m.render_frame(k).unwrap().premultiplied, "frame {k}");
        }
        assert!(plain.component_transitions().is_empty(), "off by default");
        let round = |v: f64| (v * 1e6).round() / 1e6;
        m.component_transitions()
            .into_iter()
            .map(|(end, length, beat, part)| (round(end), round(length), beat, part))
            .collect::<Vec<_>>()
    };
    let at = |t: f64| {
        [
            (t + 2.0, 0.5, "two".to_string(), "part".to_string()),
            (t + 4.5, 1.0, "three".to_string(), "part".to_string()),
        ]
    };
    assert_eq!(ends("/At 0 /After /hold"), at(0.0));
    assert_eq!(ends("/At 1 /After /hold"), at(1.0));
    assert_eq!(ends("/After /loop"), [at(0.0), at(8.0)].concat());
    assert_eq!(ends("/At 0 /Speed 2"), []);
    // Two at another speed, a frame apart, do not vouch for each other.
    assert_eq!(
        ends("/At 0 /Speed 2 >> place /part << /At 0.05 /Speed 2"),
        []
    );
    // The scene goes on past the component's length.
    assert_eq!(ends("/At -9 /After /run"), at(-9.0));
}
