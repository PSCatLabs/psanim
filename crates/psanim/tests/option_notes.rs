//! `psanim check` names an option a library word passes over, and a value
//! outside a fixed list (#840); a movie that has one draws as it always did.
//! That no piece, widget, template, catalog entry or doc example is told so
//! is held where those are drawn (`docs.rs`, `templates.rs`, `catalog.rs`,
//! `visualizers.rs`).

use psanim::{Movie, Options};

fn warned(setup: &str, scene: &str) -> Vec<String> {
    let src = format!(
        "<< /Size [200 100] /Duration 1 /FPS 10 >> animation
         /pkstage use /pktype use /pkdiagram use /pkcode use /pkchart use /pkfigure use
         {setup}
         /scene {{ /Helvetica findfont 9 scalefont setfont 9 9 moveto {scene} }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{scene}: {e}"));
    m.set_option_check(true);
    for k in 0..3 {
        m.render_frame(k).unwrap_or_else(|e| panic!("{scene}: {e}"));
    }
    m.option_warnings(&src)
}

#[test]
fn an_option_a_word_does_not_know_is_named_with_the_nearest() {
    for (scene, says) in [
        (
            "[1 2 3] << /Rol /accent >> bars",
            "`bars` was given /Rol, an option it does not know: did you mean /Role?",
        ),
        ("[1 2 3] << /role /accent >> bars", "did you mean /Role?"),
        (
            "[1 2 3] << /Colour (red) >> bars",
            "`bars` was given /Colour, an option it does not know. It takes /Accent",
        ),
        ("<< /Titel (a) >> plotaxes", "`plotaxes` was given /Titel"),
        (
            "[1 2] [0 0 90 90] << /Celz 9 >> waffle",
            "`waffle` was given /Celz",
        ),
        (
            "(a) [0 0 90 30] << /Algn /center >> paragraph",
            "`paragraph` was given /Algn, an option it does not know: did you mean /Align?",
        ),
        (
            "[0 0 90 30] << /Amuont 1 >> spotlight",
            "`spotlight` was given /Amuont, an option it does not know: did you mean /Amount?",
        ),
        (
            "0 1 { (a) [0 0 50 50] << /Shpae /box >> node } during",
            "`node` was given /Shpae",
        ),
    ] {
        let w = warned("", scene);
        assert_eq!(w.len(), 1, "{scene}: {w:?}");
        assert!(w[0].contains(says), "{scene}: {w:?}");
    }
    // The keys of the word whose options it takes are offered as well.
    let shared = "/s [ [ /name (A) ] ] def";
    for (scene, says) in [
        (
            "(a) [0 0 90 30] << /Algn /left >> /words 0.1 << /Motion /rise >> kineticparagraph",
            "did you mean /Align?",
        ),
        (
            "s << /Box [0 0 90 90] /Spede 9 >> creditsduration pop",
            "did you mean /Speed?",
        ),
    ] {
        let w = warned(shared, scene);
        assert!(w.len() == 1 && w[0].contains(says), "{scene}: {w:?}");
    }
    // In setup too, a component's included.
    let w = warned(
        "/h [ [ /name (A) ] ] << /Fnial (x) >> creditsheight def",
        "",
    );
    assert!(w[0].contains("/Fnial"), "{w:?}");
    let part = "/c << /Size [90 90] /Scene { [1 2] << /Gorw 1 >> bars } >> component";
    let w = warned(part, "/c << >> place");
    assert!(w[0].contains("did you mean /Grow?"), "{w:?}");
}

#[test]
fn a_value_outside_a_fixed_list_is_named() {
    for (scene, says) in [
        (
            "(a) [0 0 90 30] << /Align /centre >> paragraph",
            "`paragraph` was given /centre for /Align, a value it does not know: did you mean /center? /Align takes /left /center /right",
        ),
        (
            "(a) [0 0 90 30] /centre paragraph",
            "`paragraph` was given /centre",
        ),
        (
            "(a) [0 0 90 30] << /VAlign /center >> textlayout pop",
            "/VAlign takes /top /middle /bottom",
        ),
        (
            "(a) [0 0 50 50] << /Shape /circel >> node",
            "did you mean /circle?",
        ),
        ("[0 0 9 9] [50 50 9 9] /elbwo edge", "did you mean /elbow?"),
        (
            "50 50 9 << /State /shut >> eye",
            "`eye` was given /shut for /State",
        ),
    ] {
        let w = warned("", scene);
        assert_eq!(w.len(), 1, "{scene}: {w:?}");
        assert!(w[0].contains(says), "{scene}: {w:?}");
    }
}

#[test]
fn what_a_word_takes_is_not_remarked_on() {
    for scene in [
        "(a) [0 0 90 30] << /Align /right /VAlign /middle /Leading 1.2 >> paragraph",
        "(a) [0 0 90 30] << /Align (center) >> paragraph",
        "(a) [0 0 50 50] /accent node",
        "[0 0 9 9] [50 50 9 9] << /Route [ 20 20 ] >> edge",
        "[0 0 9 9] [50 50 9 9] << /Route [ /s /n ] >> edge",
        // The bars' options, given to the sounds of the bars too.
        "[1 2] << /Time [0 1] /Range [0 2] /Grow 1 /Role /accent >> barcues pop",
        // One dictionary for two words, each reading what it knows.
        "/st << /Fill /surface /Thresholds [ /accent ] >> def
         (a) [0 0 50 50] st node 5 [50 0 50 50] st dial",
    ] {
        assert_eq!(warned("", scene), [""; 0], "{scene}");
    }
    // Nor what the movie's own procedure reads before it hands the rest on.
    let card = "/card { dup /Badge get show [0 0 50 50] exch panel pop } def";
    assert_eq!(warned(card, "<< /Badge (n) /Pad 4 >> card"), [""; 0]);
    assert_eq!(
        warned("", "[0 0 50 50] << /Badge (n) >> panel pop").len(),
        1
    );
}

/// Frames are looked at only when asked: a render notes nothing.
#[test]
fn frames_are_noted_only_when_asked() {
    let src = "<< /Size [90 60] /Duration 1 /FPS 10 >> animation /pkchart use
        /scene { [1 2] << /Rol /accent >> bars } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    m.render_frame(0).unwrap();
    assert_eq!(m.option_warnings(src), [""; 0]);
    m.set_option_check(true);
    m.render_frame(1).unwrap();
    assert_eq!(m.option_warnings(src).len(), 1);
}
