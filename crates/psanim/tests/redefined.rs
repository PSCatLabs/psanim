//! The hint of an error in code that uses an operator the movie has given
//! its own definition (#784): said when it is so, and only then.

use psanim::{Error, Movie, Options};

const HEAD: &str = "<< /Size [640 360] /Duration 2 /FPS 10 >> animation\n";

/// The error of the first frame, or of the setup, of a movie whose text
/// starts on line 2.
fn error(body: &str) -> Error {
    failure(&format!("{HEAD}{body}"))
}

fn failure(source: &str) -> Error {
    match Movie::load(source, &Options::default()) {
        Err(e) => e,
        Ok(mut m) => match m.render_frame(0) {
            Err(e) => e,
            Ok(_) => panic!("nothing failed:\n{source}"),
        },
    }
}

/// What the hint says about a redefinition: `sub (line 3)`, or nothing.
fn named(e: &Error) -> String {
    let hint = e.hint.clone().unwrap_or_default();
    match hint.split_once(" is redefined by this movie (") {
        None => String::new(),
        Some((before, after)) => format!(
            "{} ({})",
            before.rsplit('`').nth(1).unwrap(),
            after.split_once(')').unwrap().0
        ),
    }
}

#[test]
fn an_error_names_the_operator_the_movie_redefined() {
    let e = error(
        "/pkstage use
         /sub [0 0 10 10] def
         /scene { ground /x [ 0 0  1 0.3 sub 12 /sine-inout ] keyframes def } def",
    );
    assert_eq!(
        (e.kind.as_str(), e.command.as_deref()),
        ("typecheck", Some("keyframes"))
    );
    let hint = e.hint.clone().unwrap();
    assert!(
        hint.starts_with("`sub` is redefined by this movie (line 3), so it no longer subtracts. "),
        "{hint}"
    );
    // What the hint said before is still there, and so it is in the JSON.
    assert!(hint.contains("keyframes: expected ["), "{hint}");
    assert_eq!(e.to_json()["hint"], hint);
}

#[test]
fn it_is_found_wherever_the_failing_code_got_its_operands() {
    for (name, body) in [
        // Far more than the trace shows before what failed.
        (
            "sub (line 2)",
            "/sub [0 0 9 9] def
             /scene { [ 0 0 1 3 sub 2 2 3 3 4 4 5 5 6 6 7 7 ] keyframes pop } def",
        ),
        // In the definition of a value it used, or of a procedure.
        (
            "sub (line 2)",
            "/sub [0 0 9 9] def /x 0 def
             /scene { /x width 5 sub exch pop def x 3 mul pop } def",
        ),
        (
            "sub (line 2)",
            "/sub [0 0 9 9] def /half { 2 div 1 sub } def
             /scene { 10 half 3 mul pop } def",
        ),
        // It took the place of the key, so the name was never defined.
        (
            "sub (line 2)",
            "/sub [0 0 9 9] def
             /scene { /left 10 4 sub def  left 3 moveto } def",
        ),
        // The operands of a procedure, or of a library's word, that failed.
        (
            "sub (line 2)",
            "/sub [0 0 9 9] def /dot { 0 360 arc fill } def
             /scene { 10 10 5 2 sub dot } def",
        ),
        (
            "mul (line 3)",
            "/pkstage use
             /mul (x) def
             /scene { canvasbox 2 mul inset pop } def",
        ),
        (
            "mul (line 3)",
            "/pkstage use
             /mul (x) def
             /scene { canvasbox 2 mul inset } def",
        ),
        // Inside a loop, a scope and a branch.
        (
            "sub (line 2)",
            "/sub [0 0 9 9] def
             /scene { 0 2 { true { 0 1 3 { 5 sub 2 add pop } for } if } during } def",
        ),
        // A name given again on other lines.
        (
            "exch (lines 2 and 3)",
            "/exch (a) def
             /exch (b) def
             /scene { 1 2 exch add pop } def",
        ),
        // One of psanim's words, and one of a library's.
        (
            "clamp (line 2)",
            "/clamp [0 1] def
             /scene { now 0 1 clamp 3 mul pop } def",
        ),
        (
            "mixink (line 3)",
            "/pkstage use
             /mixink (none) def
             /scene { /fg /accent 0.5 mixink aload pop setrgbcolor } def",
        ),
        // Bound after the name was taken.
        (
            "sub (line 2)",
            "/sub [0 0 9 9] def
             /scene { 10 4 sub 3 mul pop } bind def",
        ),
        // A dictionary of the code's own.
        (
            "neg (line 3)",
            "/scene { 5 dict begin
             /neg (no) def
             3 neg 2 mul pop end } def",
        ),
    ] {
        let e = error(body);
        assert_eq!(named(&e), name, "{body}\n{e}");
    }
}

#[test]
fn setup_errors_say_it_too_before_and_after_animation() {
    let e = failure(
        "/sub [0 0 9 9] def
         /long 10 4 sub 2 mul def
         << /Duration long >> animation /scene { } def",
    );
    assert_eq!(
        (e.phase.name(), named(&e).as_str()),
        ("setup", "sub (line 1)")
    );
    let e = error("/sub [0 0 9 9] def\n10 4 sub\n2 mul pop /scene { } def");
    assert_eq!((e.line, named(&e).as_str()), (Some(4), "sub (line 2)"));
    // The top level called what failed.
    let e = error(
        "/sub [0 0 9 9] def /twice { 2 mul exch pop } def
         10 4 sub twice pop /scene { } def",
    );
    assert_eq!(named(&e), "sub (line 2)");
}

#[test]
fn a_procedure_that_calls_the_operator_it_replaced_is_told_so() {
    for body in [
        "/roll { << /Motion 3 -1 roll /Seconds 0.6 >> } def
         /scene { /mask-up roll pop } def",
        // The last thing it does: it runs until the budget is out.
        "/scale { 2 div dup 1 scale } def
         /scene { 3 scale } def",
    ] {
        let mut options = Options::default();
        options.budget.frame.max_steps = Some(200_000);
        let mut m = Movie::load(&format!("{HEAD}{body}"), &options).unwrap();
        let e = m.render_frame(0).unwrap_err();
        let hint = e.hint.clone().unwrap_or_default();
        assert!(
            hint.contains("is redefined by this movie (line 2), and its own body calls"),
            "{e}"
        );
    }
}

#[test]
fn operands_left_over_are_the_redefined_operators() {
    let e = error("/sub [0 0 9 9] def\n/scene { 10 3 sub pop } def");
    assert_eq!(
        (e.kind.as_str(), named(&e).as_str()),
        ("stackleft", "sub (line 2)")
    );
    // The box, drawn as a box, left nothing.
    let e = error("/sub [0 0 9 9] def\n/scene { sub aload pop rectfill 7 } def");
    assert_eq!((e.kind.as_str(), named(&e).as_str()), ("stackleft", ""));
}

#[test]
fn nothing_is_said_when_the_redefinition_is_not_why() {
    for (why, body) in [
        ("nothing is redefined", "/scene { 1 (a) add pop } def"),
        (
            "the code that failed does not use it",
            "/sub [0 0 9 9] def /scene { sub pop /y 3 def 1 (a) add pop } def",
        ),
        (
            "it is used for what it is",
            "/pkstage use /sub [0 0 9 9] def /scene { (text) sub /q inset pop } def",
        ),
        (
            "it starts a statement",
            "/pkstage use /log [0 0 9 9] def /scene { gsave log (x) inset pop } def",
        ),
        (
            "an array of boxes",
            "/log [0 0 9 9] def /scene { [ log log ] 3 add pop } def",
        ),
        (
            "a name nobody defined",
            "/sub [0 0 9 9] def /scene { 3 1 sub nosuchword } def",
        ),
        (
            "the movie's own procedure, which takes nothing, failed inside",
            "/pkstage use
             /ink { aload pop setrgbcolor } def
             /subbox { [0 0 0] ink (x) 1 inset } def
             /scene { true { subbox pop } if 3 pop } def",
        ),
        (
            "a psanim word that takes nothing, as a procedure that failed inside",
            "/pkstage use
             /ground { (x) 1 inset } def
             /scene { true { ground pop } if 3 pop } def",
        ),
        (
            "only a definition that was replaced used it",
            "/sub [] def /x { 2 1 sub } def /x { (a) } def /scene { x 1 add pop } def",
        ),
        (
            "what is left over has nothing to do with it",
            "/sub [0 0 9 9] def /scene { [10 3 sub] pop 7 } def",
        ),
        (
            "a branch that did not run",
            "/sub [0 0 9 9] def /scene { false { 10 3 sub } if 7 } def",
        ),
        (
            "a procedure that calls itself and ends",
            "/scale { dup 0 eq { pop (a) 2 add pop exit } if 1 sub scale 1 pop } def
             /scene { { 3 scale } loop } def",
        ),
        (
            "the other branch ran",
            "/sub [] def /scene { true { (bad) } { 5 1 sub } ifelse 2 mul pop } def",
        ),
        (
            "what would have defined it never ran",
            "/sub [] def /init { /x 5 3 sub def } def /scene { x 3 moveto } def",
        ),
        (
            "what would have defined it comes later",
            "/sub [] def /scene { x 3 moveto /x 5 3 sub def } def",
        ),
        (
            "the movie's own message",
            "/sub (Bad input) def /scene { sub raise } def",
        ),
        (
            "a scope that was not open",
            "/sub [] def /scene { 1 2 { 5 1 sub pop } during 7 } def",
        ),
        (
            "a loop that had no turn",
            "/sub [] def /scene { 0 { 5 1 sub pop } repeat 7 } def",
        ),
        (
            "either procedure can have called it",
            "/sub 3 def /dot { (a) add pop } def
             /one { 5 1 sub dot } def /two { 5 dot } def /scene { two } def",
        ),
        (
            "the procedure was bound before",
            "/twice { 2 1 sub (a) mul } bind def /sub [0 0 9 9] def /scene { twice pop } def",
        ),
        (
            "it was in a dictionary that is closed again",
            "5 dict begin /sub 3 def end /scene { 5 1 sub (a) add pop } def",
        ),
        (
            "only a comment and a string have it",
            "% /sub 3 def
             /s (/sub 3 def) def /scene { 5 1 sub (a) add pop } def",
        ),
        (
            "it is a motion's name, and an operator still",
            "/pkmotion use /scene { 0.1 /pop { } enters /x 3 def (a) dup pop 2 add pop } def",
        ),
        (
            "a library's name, and the library is not loaded",
            "/ground { 3 } def /scene { ground (a) add pop } def",
        ),
        (
            "a number where `width` gives one",
            "/width 300 def /scene { width (a) add pop } def",
        ),
        (
            "the painters `onplane` puts in place of the built-ins",
            "/scene { { 0 0 9 9 rectfill 3 (a) add pop }
               << /At [0 0 0] >> onplane /rectfill load pop } def",
        ),
        (
            "bind and run, which the prelude wraps",
            "/scene { /f { 1 } bind def f (a) add pop } def",
        ),
        (
            "a syntax error",
            "/sub 3 def /scene { 5 1 sub } def 5 1 sub )",
        ),
    ] {
        let e = error(body);
        assert_eq!(named(&e), "", "{why}\n{e}");
    }
}

#[test]
fn text_of_any_kind_is_read_without_harm() {
    // Tokens that hold brackets, escapes, line ends and characters of more
    // than one byte, before the code that fails: the lines still agree.
    let tricky = "/s (a \\( \\) (nested\n) é ) def <41\n42> pop <~87cURD]~> pop\r\n/é 3 def 16#FF pop\r-.5 pop /t //s def\n";
    let e = error(&format!(
        "{tricky}/sub [0 0 9 9] def\n/scene {{ é 1 sub 3 mul pop }} def"
    ));
    let line = format!("{HEAD}{}", tricky.replace("\r\n", "\n").replace('\r', "\n"))
        .matches('\n')
        .count()
        + 1;
    assert_eq!(named(&e), format!("sub (line {line})"), "{e}");
    // Deep nesting, and text that stops in the middle of anything.
    let deep = format!(
        "/sub 3 def /x {}1{} def ",
        "{".repeat(3000),
        "}".repeat(3000)
    );
    let _ = failure(&format!("{deep} /scene {{ 5 1 sub (a) add }} def"));
    for cut in [
        "(", "<", "{", "/", "//", "<<", "%", "(\\", "{ (", ")", "}", ">",
    ] {
        let _ = failure(&format!("/sub 3 def 1 (a) add {cut}"));
    }
}

#[test]
fn every_failing_frame_says_it_and_the_movie_goes_on() {
    let mut m = Movie::load(
        &format!(
            "{HEAD}/sub [0 0 9 9] def
             /scene {{ now 0.45 lt {{ 5 3 sub 1 add pop }} if 0 0 9 9 rectfill }} def"
        ),
        &Options::default(),
    )
    .unwrap();
    for k in 0..4 {
        assert_eq!(named(&m.render_frame(k).unwrap_err()), "sub (line 2)");
    }
    m.render_frame(8).unwrap();
}

#[test]
fn the_question_is_asked_whatever_the_movie_has_named() {
    // The words the engine asks with are the movie's by now.
    for name in [
        "begin",
        "end",
        "known",
        "get",
        "eq",
        "not",
        "pop",
        "exch",
        "index",
        "copy",
        "xcheck",
        "ifelse",
        "systemdict",
        "userdict",
    ] {
        let e = error(&format!(
            "/{name} (mine) def /sub [0 0 9 9] def /scene {{ 5 3 sub 1 add newpath }} def"
        ));
        assert_eq!(named(&e), "sub (line 2)", "{name}: {e}");
    }
}

#[test]
fn a_frame_after_a_failed_one_is_the_frame_it_would_have_been() {
    // The failure is in what draws, not in what keeps the state.
    let fails = "now 0.25 lt { 5 3 sub 1 add pop } if";
    let ball = "0.2 0.6 0.9 setrgbcolor n 9 mul 40 60 60 rectfill";
    for (extra, body) in [
        (
            "",
            format!("/n {{ now 10 mul }} def /scene {{ {fails} {ball} }} def"),
        ),
        (
            "/StepRate 10",
            format!("/n 0 def /step {{ /n n 1 add def }} def /scene {{ {fails} {ball} }} def"),
        ),
        (
            "/Persist true",
            format!("/n 0 def /scene {{ /n n 1 add def {ball} }} def /overlay {{ {fails} }} def"),
        ),
    ] {
        let source = format!(
            "<< /Size [320 180] /Duration 2 /FPS 10 {extra} >> animation
             /sub [0 0 9 9] def {body}"
        );
        let load = || Movie::load(&source, &Options::default()).unwrap();
        let (mut failed, mut clean) = (load(), load());
        for k in 0..2 {
            let e = failed.render_frame(k).unwrap_err();
            assert_eq!(named(&e), "sub (line 2)", "{extra}: {e}");
        }
        for k in [5, 8] {
            let (a, b) = (
                failed.render_frame(k).unwrap(),
                clean.render_frame(k).unwrap(),
            );
            assert!(
                a.premultiplied == b.premultiplied,
                "{extra}: frame {k} differs"
            );
        }
    }
}

#[test]
fn a_large_movie_does_not_make_its_errors_slow() {
    // An error is reported outside the budget that stopped the movie.
    let names = "/a ".repeat(150_000);
    let sums = "/x 1 2 add def ".repeat(30_000);
    let uses = "x 1 mul pop ".repeat(30_000);
    for body in [
        format!("/sub [] def /data [ {names}] def /scene {{ 5 3 sub 1 add pop }} def"),
        format!("/sub [] def {sums} /scene {{ {uses} 5 3 sub 1 add pop }} def"),
        format!("/sub [] def /scene {{ {sums} {uses} x (a) mul pop }} def"),
        format!(
            "/sub [] def /scene {{ {} 7 }} def",
            "5 3 sub pop pop pop ".repeat(30_000)
        ),
    ] {
        let source = format!("{HEAD}{body}");
        let mut m = Movie::load(&source, &Options::default()).unwrap();
        let start = std::time::Instant::now();
        let plain = {
            m.render_frame(0).unwrap_err();
            start.elapsed()
        };
        assert!(
            plain < std::time::Duration::from_secs(2),
            "{plain:?}: {}",
            &source[..90]
        );
    }
}

#[test]
fn bind_leaves_a_library_word_to_be_looked_up() {
    let e = error(
        "/pkstage use
/pad { canvasbox 2 inset } bind def
/inset (bad) def
/scene { pad aload pop rectfill } def",
    );
    assert_eq!(named(&e), "inset (line 4)", "{e}");
}

#[test]
fn a_failed_frame_keeps_its_text_warning_and_its_steps() {
    // Asking what a name is runs the interpreter, which starts both again.
    for fails in ["5 1 sub 2 mul pop", "(a) 2 mul pop", "7"] {
        let load = |names: &str| {
            let source = format!(
                "{HEAD}/x 1 def {names} /scene {{ /Helvetica findfont 20 scalefont setfont
                 20 20 moveto (a\u{3c0}b) show 0 1 500 {{ pop }} for x pop {fails} }} def"
            );
            let options = Options {
                budget: psanim::Budget::untrusted(),
                ..Options::default()
            };
            let mut m = Movie::load(&source, &options).unwrap();
            m.set_text_check(true);
            m.render_frame(0).unwrap_err();
            (m.text_warnings(), m.last_frame_steps())
        };
        let (warnings, steps) = load("/sub [] def");
        assert_eq!(warnings.len(), 1, "{fails}: {warnings:?}");
        assert!(steps > 1000, "{fails}: {steps} steps");
    }
}
