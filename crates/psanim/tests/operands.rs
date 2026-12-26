//! A word of psanim's given too few operands is the word the error names,
//! with what it takes (#841): not the `exch` or the helper inside it that
//! ran out, which the author never wrote.

use psanim::api::{self, API};
use psanim::{Error, Movie, Options};

/// The error of a scene that ends in `code`, in a movie with every library
/// loaded, a font set and a current point.
fn fails(code: &str) -> Error {
    let mut src = String::from("<< /Size [90 60] /Duration 1 /FPS 10 >> animation\n");
    let libs: std::collections::BTreeSet<_> = (API.iter())
        .filter_map(|e| api::library_of(e.category))
        .collect();
    assert!(libs.len() > 8, "{libs:?}");
    for lib in libs {
        src.push_str(&format!("/{lib} use\n"));
    }
    src.push_str(&format!(
        "/scene {{ /Helvetica findfont 9 scalefont setfont 5 5 moveto {code} }} def"
    ));
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{code}: {e}"));
    match m.render_at(0.0) {
        Ok(_) => panic!("`{code}` drew"),
        Err(e) => e,
    }
}

/// Words that say something else first when there is nothing on the stack.
const OTHER: [(&str, &str); 2] = [
    ("parallax", "it asks for a camera around it"),
    ("sound", "it asks for a `step`"),
];

#[test]
fn every_word_on_an_empty_stack_is_named_with_what_it_takes() {
    let mut wrong = Vec::new();
    let mut tried = 0;
    for e in API.iter().filter(|e| !e.stack.starts_with("- ")) {
        if OTHER.iter().any(|(name, _)| *name == e.name) {
            continue;
        }
        tried += 1;
        // As the scene's last word, whose own line the trace drops, and not.
        for code in [e.name.to_string(), format!("{} 1 pop", e.name)] {
            let got = fails(&code);
            let named = got.message == format!("stackunderflow in `{}`", e.name);
            let takes = got.hint.as_deref().is_some_and(|h| h.contains(e.stack));
            if !named || !takes || got.kind != "stackunderflow" {
                wrong.push(format!("{code}: {got}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
    assert!(tried > 200, "{tried}");
    for (name, why) in OTHER {
        let e = fails(name);
        assert_ne!(e.kind, "stackunderflow", "{name}: {why}: {e}");
    }
}

/// One operand of several is too few as well.
#[test]
fn a_word_short_of_some_operands_is_named() {
    for (code, word) in [
        ("[1 2] [0 0 9 9] waffle 1 pop", "waffle"),
        ("<< >> { } enters", "enters"),
        ("[/rise 1] { } leaves", "leaves"),
        ("{ } staged", "staged"),
        ("1 [/rise 1] [/rise 1] { } onstage", "onstage"),
        ("0.5 spotlight", "spotlight"),
        ("{ } eachword", "eachword"),
        ("{ } during", "during"),
        ("{ } faded", "faded"),
        ("<< >> place", "place"),
        ("0 9 { 3 staggered 1 pop } during", "staggered"),
    ] {
        let e = fails(code);
        assert_eq!(
            e.message,
            format!("stackunderflow in `{word}`"),
            "{code}: {e}"
        );
        let shown = e.to_string();
        assert!(!shown.contains("in ."), "{code}: {shown}");
    }
}

/// A word that fails in another, the last thing it runs: the hint says which
/// one the movie called.
#[test]
fn a_word_inside_the_one_called_is_told_from_it() {
    let e = fails("/c << /Scene { } >> component /c << /Box [1 2] >> place 1 pop");
    let hint = e.hint.as_deref().unwrap();
    assert!(hint.starts_with("`place` ran `fitted`"), "{e}");
    assert!(hint.contains("/name opts  place  -"), "{e}");
}

/// The movie's own mistake stays the movie's: in its scene, its procedures,
/// a body it gave to a word, code it made as it ran, a component's setup.
#[test]
fn the_movies_own_code_keeps_its_operator() {
    for code in [
        "exch 1 pop",
        "exch",
        "/q { exch } def q",
        "/q { exch 1 pop } def q 1 pop",
        "0 1 { exch } during",
        "0 1 { exch 1 pop } during 1 pop",
        "0.5 { exch 1 pop } faded",
        "-0.5 [/rise 1] { exch 1 pop } enters",
        "[ (a) ] 0.1 { pop pop exch 1 pop } cascade",
        "{ exch 1 pop } inplot",
        "[ /exch cvx ] cvx exec",
        "0 1 [ /exch cvx 1 /pop cvx ] cvx during",
        "(exch) cvx exec",
        "/c << /Setup { exch 1 pop } /Scene { } >> component",
        "/c << /Setup { exch } /Scene { } >> component",
        "/c << /Scene { exch 1 pop } >> component /c << >> place",
    ] {
        let e = fails(code);
        assert_eq!(e.message, "stackunderflow in `exch`", "{code}: {e}");
    }
    // A word in a body is the word, not the one around it.
    for code in [
        "0 1 { waffle 1 pop } during",
        "0.5 { 0 1 { waffle 1 pop } during } faded 1 pop",
        "/q { waffle 1 pop } def q",
        "/c << /Scene { waffle 1 pop } >> component /c << >> place",
    ] {
        let e = fails(code);
        assert_eq!(e.message, "stackunderflow in `waffle`", "{code}: {e}");
    }
}

/// A word the movie has defined over is the movie's.
#[test]
fn a_word_the_movie_took_is_its_own() {
    for code in [
        "/waffle { exch 1 pop } def waffle 1 pop",
        // Made as it ran, so it has no file, and bound, as a library's are.
        "/waffle [ /exch load 1 /pop load ] cvx def waffle 1 pop",
        "/hash01 [ /exch load 1 /pop load ] cvx def hash01 1 pop",
        "/waffle { [ /exch load 1 /pop load ] cvx exec 1 pop } bind def waffle 1 pop",
    ] {
        let e = fails(code);
        assert_eq!(e.message, "stackunderflow in `exch`", "{code}: {e}");
    }
}
