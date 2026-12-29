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
        // Its spec takes this one; in the options it does nothing.
        (
            "(a) [0 0 90 30] << /Outline 0.02 >> /words 0.1 /rise kineticparagraph",
            "It takes /Align /Leading /VAlign",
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
        "(a) [0 0 90 30] << /Align /left /Leading 1.2 >> /words 0.1
         << /Motion /rise /Track 0.1 /Outline 0.02 /Fill 0.5 >> kineticparagraph",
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

/// A key the movie reads itself is no mistake, however it reads it (#869):
/// each scene here has a second one, /Rol, which nobody reads.
#[test]
fn a_key_the_movie_reads_in_its_own_way_is_no_mistake() {
    let o = "/o << /Badge (new) /Rol 1 >> def";
    let show = "[0 0 50 50] o panel pop";
    for (setup, scene) in [
        // By a string.
        (o, format!("o (Badge) get show {show}")),
        (o, format!("o (Badge) cvn get show {show}")),
        // While another dictionary is made.
        (
            o,
            format!("[50 0 50 50] << /Title o /Badge {{ get }} stopped pop >> panel pop {show}"),
        ),
        (
            o,
            format!(
                "[50 0 50 50] << /Title o /Badge 2 copy known {{ get }} {{ pop pop () }} ifelse >>
                 panel pop {show}"
            ),
        ),
        // By a procedure of its own.
        (
            &format!("{o} /field {{ get }} bind def"),
            format!("/b o /Badge field def b show {show}"),
        ),
        (
            &format!("{o} /of {{ o exch get }} def"),
            format!("[50 0 50 50] << /Title /Badge of >> panel pop {show}"),
        ),
    ] {
        let w = warned(setup, &scene);
        assert_eq!(w.len(), 1, "{setup} {scene}: {w:?}");
        assert!(
            w[0].starts_with("`panel` was given /Rol,"),
            "{scene}: {w:?}"
        );
    }
}

/// One dictionary for two words, the movie adding a key, or taking one out,
/// between them (#869).
#[test]
fn a_dictionary_changed_between_two_words_is_still_for_both() {
    let two = |change: &str, second: &str| {
        warned(
            "/o << /Fill /surface >> def",
            &format!("(a) [0 0 50 50] o node {change} (b) [50 0 50 50] {second} paragraph"),
        )
    };
    assert_eq!(two("o /Align /right put", "o"), [""; 0]);
    assert_eq!(two("o begin /Align /right def end", "o"), [""; 0]);
    // Another one, with a key the movie never changes in any.
    let w = two("", "<< /Fill 0.5 /Align /right >>");
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].starts_with("`paragraph` was given /Fill,"), "{w:?}");
}

/// What only looks like a reader keeps no remark back.
#[test]
fn a_key_nobody_reads_is_still_named() {
    for (setup, options) in [
        ("/pal { [1 0 0] 0 get } def", "/Colour pal"),
        ("", "/Colour { 1 } bind"),
        ("", "/Colour { 1 }"),
        ("", "/Colour (A Colour)"),
        ("", "/Colour 1 % (Colour) get\n"),
    ] {
        let w = warned(setup, &format!("[1 2] << {options} >> bars"));
        assert_eq!(w.len(), 1, "{options}: {w:?}");
        assert!(w[0].starts_with("`bars` was given /Colour,"), "{w:?}");
    }
}

/// A file too long to look through may read any key: nothing is said (#869).
#[test]
fn a_file_too_long_to_look_through_keeps_remarks_back() {
    let dir = std::env::temp_dir().join(format!("psanim-optlong-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let line = format!("%{}\n", "x".repeat(1022));
    // `/`, or PostScript takes a Windows path's `\\` for an escape.
    let file = dir.join("long.ps").display().to_string().replace('\\', "/");
    let src = &format!(
        "<< /Size [90 60] /Duration 1 /FPS 10 >> animation /pkchart use
         ({file}) run /scene {{ [1 2] << /Colour (red) >> bars }} def"
    );
    for (kib, warnings) in [(4095, 1), (4097, 0)] {
        std::fs::write(dir.join("long.ps"), line.repeat(kib)).unwrap();
        let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
        m.set_option_check(true);
        m.render_frame(1).unwrap();
        assert_eq!(m.option_warnings(src).len(), warnings, "{kib} KiB");
    }
    std::fs::remove_dir_all(&dir).unwrap();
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

/// A key that a file the movie runs reads for itself is no mistake (#840):
/// a component's file, or one of helpers; and one nobody reads still is.
#[test]
fn a_key_read_in_a_file_the_movie_runs_is_no_mistake() {
    let dir = std::env::temp_dir().join(format!("psanim-optnotes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let helpers = "/card { 2 copy exch pop
          dup /Badge 2 copy known { get } { pop pop () } ifelse pop pop panel pop } def";
    let scene = "/scene { [9 9 80 40] << /Badge (new) /Rol 1 >> card } def";
    let film = "<< /Size [90 60] /Duration 1 /FPS 10 >> animation /pkchart use";
    std::fs::write(dir.join("helpers.ps"), helpers).unwrap();
    std::fs::write(dir.join("card.ps"), format!("{film} {helpers} {scene}")).unwrap();
    // `/`, or PostScript takes a Windows path's `\\` for an escape.
    let file = dir.join("helpers.ps").display().to_string();
    let file = file.replace('\\', "/");
    for src in [
        format!("{film} {helpers} {scene}"),
        format!("{film} ({file}) run {scene}"),
        format!("{film} /c (card.ps) component /scene {{ /c << >> place }} def"),
    ] {
        let opts = Options {
            base_dir: Some(dir.clone()),
            ..Options::default()
        };
        let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{src}: {e}"));
        m.set_option_check(true);
        m.render_frame(1).unwrap_or_else(|e| panic!("{src}: {e}"));
        let w = m.option_warnings(&src);
        assert_eq!(w.len(), 1, "{src}: {w:?}");
        assert!(w[0].starts_with("`panel` was given /Rol,"), "{w:?}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Only a file that is run, and that the movie may read, is looked in: what
/// is in a refused one does not show in the warnings (#840).
#[test]
fn a_file_that_is_refused_or_only_text_changes_no_warning() {
    let dir = std::env::temp_dir().join(format!("psanim-optroots-{}", std::process::id()));
    let (inside, outside) = (dir.join("in"), dir.join("out"));
    for d in [&inside, &outside] {
        std::fs::create_dir_all(d).unwrap();
        std::fs::write(d.join("words.txt"), "Colour").unwrap();
    }
    let path = |d: &std::path::Path| d.join("words.txt").display().to_string();
    let (near, far) = (path(&inside), path(&outside));
    for (setup, warnings) in [
        (format!("{{ ({far}) run }} stopped clear"), 1),
        (format!("/text ({near}) readtext def"), 1),
        // The same word in a file it may run is taken for a reader's.
        (format!("{{ ({near}) run }} stopped clear"), 0),
    ] {
        let src = format!(
            "<< /Size [90 60] /Duration 1 /FPS 10 >> animation /pkchart use {}
             /scene {{ [1 2] << /Colour (red) >> bars }} def",
            setup.replace('\\', "/")
        );
        let opts = Options {
            read_roots: Some(vec![inside.clone()]),
            ..Options::default()
        };
        let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{src}: {e}"));
        m.set_option_check(true);
        m.render_frame(1).unwrap_or_else(|e| panic!("{src}: {e}"));
        assert_eq!(m.option_warnings(&src).len(), warnings, "{src}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `check` says when a `textflow` set a line smaller than its /Size, with
/// both sizes and why (#756); a fitted line, or one at its size, is no news.
#[test]
fn a_textflow_smaller_than_its_size_is_noted() {
    let notes = |setup: &str, scene: &str| {
        let src = format!(
            "<< /Size [200 100] /Duration 1 /FPS 10 >> animation /pktype use
             /o << /Role /Helvetica /Size 40 >> def {setup}
             /scene {{ {scene} }} def"
        );
        let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
        m.set_option_check(true);
        for k in 0..10 {
            m.render_frame(k).unwrap_or_else(|e| panic!("{scene}: {e}"));
        }
        m.size_notes()
    };
    let show = "textflow { showline } forall";
    // Too wide, made in setup; too tall, made in the scene.
    let wide = notes(
        "/t [ (HELLO) ] [0 0 60 90] o textflow def",
        "t { showline } forall",
    );
    assert_eq!(wide.len(), 1, "{wide:?}");
    assert!(
        wide[0].starts_with("`textflow` set (HELLO) at size "),
        "{wide:?}"
    );
    let why = ", not at its /Size 40: the line is too wide for its box";
    assert!(wide[0].ends_with(why), "{wide:?}");
    let tall = notes(
        "",
        &format!("[ (A) (B) [ (C) << /Size 20 >> ] ] [0 0 190 40] o {show}"),
    );
    assert_eq!(tall.len(), 2, "{tall:?}");
    let why = "not at its /Size 40: the stack is too tall for its box (another line as well)";
    assert!(tall[0].ends_with(why), "{tall:?}");
    assert!(tall[1].contains("set (C) at size ") && tall[1].contains("/Size 20"));
    // One remark for a size that is animated, and for a text that counts.
    let grows = "<< /Role /Helvetica /Size 40 now 60 mul add >>";
    assert_eq!(
        notes("", &format!("[ (HELLO) ] [0 0 60 90] {grows} {show}")).len(),
        1
    );
    let counts = "[ now 10 mul round cvi 8 string cvs ( left) strcat ]";
    assert_eq!(
        notes("", &format!("{counts} [0 0 60 90] o {show}")).len(),
        1
    );
    // Fitted to its box, at the size it asks for, or with nothing to show.
    for quiet in [
        "[ (FITTED) [ (small) << /Size 9 >> ] (AND MORE) ] [0 0 190 60] /Helvetica",
        "[ (HI) ] [0 0 190 90] o",
        "[ () 30 ] [0 0 190 20] o",
    ] {
        assert_eq!(notes("", &format!("{quiet} {show}")), [""; 0], "{quiet}");
    }
}
