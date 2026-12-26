//! An error in a component word that a `stopped` catches leaves the movie
//! where it was (#839): nothing of the component's is left open, and what
//! the movie defines next is its own.

use psanim::{Movie, Options};

const HEAD: &str =
    "<< /Size [200 100] /Duration 4 /FPS 10 /Background [0 0 0] >> animation /pkstage use\n";

fn load(body: &str) -> Movie {
    Movie::load(&format!("{HEAD}{body}"), &Options::default())
        .unwrap_or_else(|e| panic!("{body}\n{e}"))
}

/// The dictionary stack and where a `def` lands, the clock, the size, the
/// seed, a parameter, the graphics state, `weektime`, whether a file is
/// loading, the instances being set up and every depth the engine counts.
const STATE: &str = "/state {
    /landed now def
    [ countdictstack userdict /landed known currentdict userdict eq
      now globaltime duration progress width height movieseed /P (none) param weektime
      currentrgbcolor currentalpha currentblendmode currentlinewidth
      matrix currentmatrix aload pop
      .inlib .compdepth .compst /n get .planest /n get ] ==
    .motiondepth == gsave initmatrix clippath pathbbox 4 array astore == grestore
  } def
  /ok << /Size [50 50] /Duration 1 /Publish << /T 1 >> /Scene { 1 0 0 setrgbcolor 0 0 50 50 rectfill } >> component
  /list [ [1 /ok] ] << >> playlist\n";

/// `scene` drawn at 1.5 s: what it printed.
fn printed(setup: &str, scene: &str) -> String {
    let mut m = load(&format!("{STATE}{setup}\n/scene {{ {scene} }} def"));
    m.take_output();
    m.render_at(1.5).unwrap_or_else(|e| panic!("{scene}\n{e}"));
    m.take_output()
}

/// What setup printed.
fn printed_in_setup(setup: &str) -> String {
    load(&format!("{STATE}{setup}\n/scene {{ }} def")).take_output()
}

/// `word` under a `stopped`: whether it was stopped, and by which error;
/// what it left on the operand stack is dropped.
fn caught(word: &str) -> String {
    format!(
        "/below {{ {word} }} stopped {{ $error /errorname get }} {{ (not stopped) }} ifelse
         == {{ count 0 eq {{ exit }} if /below eq {{ exit }} if }} loop\n"
    )
}

/// Bodies that fail with everything of theirs open, for a setup.
const BODIES: [&str; 5] = [
    "1 0 div",
    "7 dict begin gsave 0 1 0 setrgbcolor 3 setlinewidth 2 2 scale 0 0 5 5 rectclip 0.5 setalpha 1 0 div",
    "end 1 0 div",
    "0 9 { [0 0 9 9] { 0.5 { 1 0 div } faded } within } during",
    "/in << /Setup { /in2 << /Setup { 1 0 div } /Scene { } >> component } /Scene { } >> component",
];

/// The words that set a component up, each with every way in to a failure.
fn setup_words() -> Vec<(String, &'static str)> {
    let mut words = Vec::new();
    for body in BODIES {
        words.push((
            format!("/c << /Setup {{ {body} }} /Scene {{ }} >> component"),
            "/undefinedresult",
        ));
        words.push((
            format!("/c << /Publish {{ {body} }} /Scene {{ }} >> component"),
            "/undefinedresult",
        ));
        words.push((
            format!("/p [ [1 /ok] [1 << /Setup {{ {body} }} /Scene {{ }} >>] ] << >> playlist"),
            "/undefinedresult",
        ));
    }
    for (word, error) in [
        // Keys and values refused: the declaration's and the options'.
        ("/c << /Sise [9 9] /Scene { } >> component", "/rangecheck"),
        ("/c << /Persist true /Scene { } >> component", "/rangecheck"),
        (
            "/c << /Setup { /step { } def } /Scene { } >> component",
            "/rangecheck",
        ),
        ("/c << /Setup { 1 } /Scene { } >> component", "/rangecheck"),
        ("/c << /Setup { } >> component", "/rangecheck"),
        ("/c (no-such-file.ps) component", "/undefinedfilename"),
        ("/c /no-such-entry component", "/undefined"),
        ("/c /ok << /Sed 2 >> instance", "/rangecheck"),
        ("/c /none << /Seed 2 >> instance", "/rangecheck"),
        ("/c /ok << /Params 3 >> instance", "/typecheck"),
        ("/p [ [1 /ok] ] << /Saef 0 >> playlist", "/rangecheck"),
        ("/p [ [1 /ok << /Dys 1 >>] ] << >> playlist", "/rangecheck"),
        ("/p [ [1 /none] ] << >> playlist", "/rangecheck"),
        ("/p [ [1 /ok] ] << /Seed (x) >> playlist", "/typecheck"),
        ("/none playlistduration", "/undefined"),
        ("/none componentduration", "/rangecheck"),
        ("/ok << >> componentduration", "/typecheck"),
        ("/none componentsize", "/rangecheck"),
        ("/none /T componentvalue", "/rangecheck"),
        ("/ok /Tt componentvalue", "/rangecheck"),
        ("/ok /T << /Att 1 >> componentvalue", "/rangecheck"),
    ] {
        words.push((word.to_string(), error));
    }
    words
}

#[test]
fn a_caught_error_in_a_word_that_sets_up_leaves_the_movie_as_it_was() {
    let start = printed_in_setup("state");
    for (word, _) in setup_words() {
        let got = printed_in_setup(&format!("{} state", caught(&word)));
        let (error, state) = got.split_once('\n').unwrap();
        assert!(error.starts_with('/'), "{word}: {error}");
        assert_eq!(state, start, "{word}");
    }
    // In a component's own setup too, with a graphics state of its own: what
    // it defines next is the component's.
    let inside = |word: &str| {
        printed_in_setup(&format!(
            "/host << /Size [60 60] /Duration 2 /Seed 5 /Setup {{ gsave 3 3 translate 0.2 setgray
               {word} [ countdictstack currentdict /.isinst known now duration width movieseed
               currentgray .compdepth .compst /n get ] == .motiondepth == grestore }} /Scene {{ }} >> component"
        ))
    };
    let start = inside("");
    for (word, _) in setup_words() {
        // `list` and `ok` are the movie's: the component finds them.
        let got = inside(&caught(&word));
        assert_eq!(got.split_once('\n').unwrap().1, start, "{word}");
    }
}

#[test]
fn a_stopped_sees_the_components_own_error() {
    for (word, error) in setup_words() {
        let got = printed_in_setup(&caught(&word));
        assert_eq!(got.trim_end(), error, "{word}");
    }
}

#[test]
fn a_caught_error_in_a_placement_leaves_the_frame_as_it_was() {
    let around = |inner: &str| {
        format!(
            "gsave 3 4 translate 10 10 150 90 rectclip 0.4 0.5 0.6 setrgbcolor
             0.5 {{ 0.8 {{ {inner} state }} faded }} after grestore"
        )
    };
    let mut scenes: Vec<String> = BODIES[..4].iter().map(|b| b.to_string()).collect();
    scenes.extend(
        [
            "{ 1 0 div } << /At [0 0 -300] >> pop pop 1 0 div",
            "<< >> begingroup 1 0 div",
            "/ok << /After /nope >> place",
            "/k { 1 0 div } cachedlayer",
        ]
        .map(String::from),
    );
    let start = printed("", &around(""));
    for scene in scenes {
        let setup = format!(
            "/bad << /Size [50 50] /Duration 9 /Seed 3 /Scene {{ {scene} }} >> component
             /badlist [ [9 /bad] ] << /Day /wed >> playlist
             /nest << /Size [50 50] /Duration 9 /Setup {{ /in << /Duration 9 /Scene {{ {scene} }} >> component }}
                      /Scene {{ /in << >> place }} >> component"
        );
        for place in [
            "/bad << >> place",
            "/bad << /Box [5 5 20 20] /At 0.2 >> place",
            // Below full opacity: on a layer of its own (#766).
            "gsave 0.5 setalpha /bad << >> place",
            "/badlist << >> place",
            "/nest << >> place",
        ] {
            // The `gsave` above is the caller's own, given back below.
            let back = if place.starts_with("gsave") {
                "grestore"
            } else {
                ""
            };
            let place = place.trim_start_matches("gsave ");
            let open = if back.is_empty() { "" } else { "gsave " };
            let got = printed(&setup, &around(&format!("{open}{} {back}", caught(place))));
            let (error, state) = got.split_once('\n').unwrap();
            assert!(error.starts_with('/'), "{place} {scene}: {error}");
            assert_eq!(state, start, "{place} {scene}");
        }
    }
    for refused in [
        "/ok << /Att 1 >> place",
        "/ok << /After /nope >> place",
        "/ok 3 place",
        "/none << >> place",
        "/ok << /Box [1 2] /After /hold >> place",
    ] {
        let got = printed("", &around(&caught(refused)));
        let (error, state) = got.split_once('\n').unwrap();
        assert!(error.starts_with('/'), "{refused}: {error}");
        assert_eq!(state, start, "{refused}");
    }
}

/// `exit` out of a component word still leaves the loop around it.
#[test]
fn an_exit_from_a_component_leaves_the_loop_and_nothing_open() {
    let start = printed_in_setup("state");
    let word = "/c << /Setup { 5 dict begin 1 0 0 setrgbcolor exit } /Scene { } >> component";
    assert_eq!(
        printed_in_setup(&format!(
            "mark {{ 3 {{ {word} }} repeat (left) = }} stopped {{ (stopped) = }} if cleartomark state"
        )),
        format!("left\n{start}")
    );
}

#[test]
fn what_the_movie_defines_after_a_caught_error_is_its_own() {
    // The issue's movie.
    let mut m = Movie::load(
        "<< /Size [100 100] /Duration 2 /FPS 10 >> animation
         { /dot << /Size [100 100] /Duration 1 /Setup { 1 0 div } /Scene { } >> component } stopped { clear } if
         /scene { 1 0 0 setrgbcolor 0 0 now 50 mul 20 rectfill } def",
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let f = m.render_at(1.0).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(&f.to_rgba8()[(90 * 100 + 10) * 4..][..3], [255, 0, 0]);
}

#[test]
fn a_component_or_playlist_that_failed_leaves_the_one_before_it() {
    let mut m = load(
        "/c << /Duration 3 /Scene { } >> component
         /p [ [2 /c] ] << >> playlist
         mark { /p [ [5 /c] ] << /Seed (x) >> playlist } stopped cleartomark
         mark { /q [ [5 /c] ] << /Seed (x) >> playlist } stopped cleartomark
         mark { /c << /Duration 1 /Setup { 1 0 div } /Scene { } >> component } stopped cleartomark
         /c componentduration = /p playlistduration = mark { /q playlistduration } stopped = cleartomark
         /scene { } def",
    );
    assert_eq!(m.take_output(), "3\n3\ntrue\n");
}

/// A plane a failed drawing left open would keep projecting what the movie
/// paints next.
#[test]
fn a_caught_error_on_a_plane_closes_it() {
    let plane = "<< /At [100 50 0] /Tilt 60 >>";
    let draw = "1 1 1 setrgbcolor 20 20 60 40 rectfill";
    let pixels = |scene: &str| {
        let mut m = load(&format!(
            "/bad << /Size [200 100] /Duration 9 /Scene {{ {{ 1 0 div }} {plane} onplane }} >> component
             /scene {{ {scene} }} def"
        ));
        m.render_at(1.0)
            .unwrap_or_else(|e| panic!("{e}"))
            .to_rgba8()
    };
    let plain = pixels(draw);
    let flat = pixels(&format!("{{ {draw} }} {plane} onplane"));
    assert_ne!(plain, flat);
    for bad in [
        format!("{{ 1 0 div }} {plane} onplane"),
        "/bad << >> place".into(),
    ] {
        let bad = format!("mark {{ {bad} }} stopped cleartomark");
        assert_eq!(pixels(&format!("{bad} {draw}")), plain, "{bad}");
        assert_eq!(
            pixels(&format!("{bad} {{ {draw} }} {plane} onplane")),
            flat,
            "{bad}"
        );
    }
}

#[test]
fn an_error_nothing_catches_is_reported_from_the_component() {
    let oops = "/oops { 1 0 div 2 pop } def";
    for setup in [
        format!("/c << /Setup {{ {oops} oops 3 pop }} /Scene {{ }} >> component /scene {{ }} def"),
        format!(
            "/c << /Setup {{ {oops} }} /Scene {{ oops 3 pop }} >> component /scene {{ /c << >> place }} def"
        ),
        format!(
            "{oops} /p [ [1 << /Setup {{ oops 3 pop }} /Scene {{ }} >>] ] << >> playlist /scene {{ }} def"
        ),
    ] {
        let e = match Movie::load(&format!("{HEAD}{setup}"), &Options::default()) {
            Err(e) => e,
            Ok(mut m) => m.render_at(0.0).map(|_| ()).unwrap_err(),
        };
        assert_eq!(e.kind, "undefinedresult", "{e}");
        let names: Vec<_> = e.backtrace.iter().map(|t| t.procedure.as_deref()).collect();
        assert_eq!(names[0], Some("oops"), "{e}");
        assert!(!e.to_string().contains("guard"), "{e}");
    }
}

/// An instance of a playlist is set up again without touching the playlist
/// of the name it came from, which may be another by then.
#[test]
fn an_instance_of_a_playlist_leaves_the_one_it_came_from() {
    let src = "<< /Size [90 60] /Duration 1 /FPS 10 >> animation
        /a << /Size [9 9] /Duration 9 /Scene { } >> component
        /p [ [3 /a] ] << >> playlist
        /q /p << >> instance
        /p [ [6 /a] ] << >> playlist
        /p playlistduration
        /r /q << >> instance
        /p playlistduration eq =
        /scene { } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(m.take_output(), "true\n");
}
