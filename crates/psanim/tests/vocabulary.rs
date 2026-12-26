//! The reference table against the interpreter: everything documented
//! exists, everything that exists is documented, and none of it collides
//! with a name one of PSCat's own libraries defines.

use std::collections::BTreeSet;

use psanim::api::{API, CATEGORIES};
use psanim::{Movie, Options};

/// Names `lib` adds to userdict or systemdict, once `before` has loaded.
fn defined_by(before: &str, lib: &str) -> BTreeSet<String> {
    let mut interp = pscat::Interp::new();
    interp.capture_stdout();
    interp
        .run_str(before)
        .unwrap_or_else(|e| panic!("{before}: {e}"));
    let base = names(&mut interp);
    interp.run_str(lib).unwrap_or_else(|e| panic!("{lib}: {e}"));
    names(&mut interp).difference(&base).cloned().collect()
}

fn names(interp: &mut pscat::Interp) -> BTreeSet<String> {
    interp
        .run_str("[ systemdict { pop } forall userdict { pop } forall ]")
        .unwrap();
    match interp.pop_value().unwrap() {
        pscat::host::Value::Array(a) => a
            .iter()
            .filter_map(|v| v.as_text().map(str::to_string))
            .collect(),
        _ => panic!(),
    }
}

#[test]
fn every_documented_name_is_defined_in_a_movie() {
    // A scene that looks every name up; an undefined one fails the load.
    let lookups: String = API
        .iter()
        .map(|e| {
            format!(
                "/{} where {{ pop }} {{ /{} missing }} ifelse\n",
                e.name, e.name
            )
        })
        .collect();
    let libs: String = psanim::LIBRARIES
        .iter()
        .map(|l| format!("/{} use\n", l.0))
        .collect();
    let src = format!("<< /Size [8 8] >> animation\n{libs}{lookups}/scene {{ }} def");
    Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn every_entry_is_complete_and_categories_are_known() {
    let cats: BTreeSet<&str> = CATEGORIES.iter().map(|c| c.0).collect();
    let mut seen = BTreeSet::new();
    for e in API {
        assert!(
            cats.contains(e.category),
            "{}: unknown category {}",
            e.name,
            e.category
        );
        assert!(
            e.stack.contains(&format!("  {}  ", e.name))
                || e.stack.starts_with(&format!("-  {}  ", e.name)),
            "{}: stack effect `{}` should show the name",
            e.name,
            e.stack
        );
        assert!(
            e.summary.len() > 10 && e.summary.ends_with('.'),
            "{}: summary",
            e.name
        );
        assert!(seen.insert(e.name), "{} is listed twice", e.name);
    }
    for (key, _) in CATEGORIES {
        assert!(
            API.iter().any(|e| e.category == *key),
            "category {key} is empty"
        );
    }
    assert!(psanim::api::to_markdown().contains("### `tween`"));
    assert!(!psanim::api::to_markdown().contains("### `enters`"));
    assert!(
        psanim::api::library_markdown("pkmotion")
            .unwrap()
            .contains("### `enters`")
    );
    assert!(psanim::api::library_markdown("tween").is_none());
    assert_eq!(psanim::api::to_json().as_array().unwrap().len(), API.len());
    assert_eq!(psanim::api::lookup("now").unwrap().category, "clock");
}

/// The built-ins the prelude wraps so a file loaded with `run` binds none
/// of psanim's operators (#283).
const LOADERS: &[&str] = &["run", "bind"];

/// The built-ins the prelude wraps so where motions moved text is forgotten
/// with the text an erase or a new page device clears (#447, #596).
const ERASERS: &[&str] = &["erasepage", "setpagedevice"];

/// The built-ins the prelude redefines so `onplane` can project them.
const PAINTERS: &[&str] = &[
    "fill",
    "eofill",
    "stroke",
    "show",
    "ashow",
    "widthshow",
    "awidthshow",
    "rectfill",
    "rectstroke",
    "clip",
    "eoclip",
    "rectclip",
];

#[test]
fn every_public_name_the_prelude_defines_is_documented() {
    // The prelude's public names are the `/name { ... } bind def` lines
    // whose name does not start with a dot.
    let documented: BTreeSet<&str> = API.iter().map(|e| e.name).collect();
    for line in psanim::PRELUDE.lines() {
        let line = line.trim_start();
        if let Some(rest) = line.strip_prefix('/')
            && !line.starts_with("/.")
            && (rest.contains("{") || rest.contains(" dict def"))
            && !line.starts_with("  ")
        {
            let name = rest.split_whitespace().next().unwrap();
            // Transition names live in their own dictionary.
            if psanim::TRANSITIONS.contains(&name) {
                continue;
            }
            // Built-in painting operators the prelude wraps for `onplane`:
            // PostScript's own, documented there.
            if PAINTERS.contains(&name) || LOADERS.contains(&name) || ERASERS.contains(&name) {
                continue;
            }
            assert!(
                documented.contains(name),
                "prelude defines `{name}` but the reference does not list it"
            );
        }
    }
}

#[test]
fn transitions_table_matches_the_prelude() {
    let src = format!(
        "<< /Size [8 8] >> animation
         {}
         /n 0 def transitions {{ pop pop /n n 1 add def }} forall
         n {} ne {{ /transitions-count-mismatch missing }} if
         /scene {{ }} def",
        psanim::TRANSITIONS
            .iter()
            .map(|t| format!("transitions /{t} known not {{ /{t} missing }} if\n"))
            .collect::<String>(),
        psanim::TRANSITIONS.len()
    );
    Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
}

/// The public names a library's source defines at its top level: lines
/// that start `/name {`, `/name <<`, `/name [` or `/name N dict def`.
fn public_names(source: &str) -> Vec<&str> {
    source
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix('/')?;
            if rest.starts_with('.') {
                return None;
            }
            let mut words = rest.split_whitespace();
            let name = words.next()?;
            let next = words.next()?;
            (next.starts_with('{')
                || next.starts_with("<<")
                || next.starts_with('[')
                || rest.ends_with(" def"))
            .then_some(name)
        })
        .collect()
}

#[test]
fn every_library_word_is_documented_under_its_library_and_nowhere_else() {
    let mut owner: std::collections::BTreeMap<&str, &str> = Default::default();
    for (lib, source, what) in psanim::LIBRARIES {
        assert!(what.len() > 20, "{lib}: describe it");
        let defined = public_names(source);
        assert!(defined.len() >= 4, "{lib}: found only {defined:?}");
        for name in &defined {
            let entry = psanim::api::lookup(name).unwrap_or_else(|| {
                panic!("{lib} defines `{name}` but the reference does not list it")
            });
            assert_eq!(
                entry.category, *lib,
                "`{name}` is defined by {lib} but documented under {}",
                entry.category
            );
            if let Some(other) = owner.insert(name, lib) {
                panic!("`{name}` is defined by both {other} and {lib}");
            }
        }
        // And the other way: every word documented under the library is one
        // its source defines, or a native operator documented with it.
        let src = format!(
            "<< /Size [8 8] >> animation\n/{lib} use\n{}/scene {{ }} def",
            API.iter()
                .filter(|e| e.category == *lib)
                .map(|e| format!(
                    "/{} where {{ pop }} {{ /{} missing }} ifelse\n",
                    e.name, e.name
                ))
                .collect::<String>()
        );
        Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{lib}: {e}"));
    }
}

/// Each library, loaded alone, must be able to run every word it
/// documents: a word that quietly needs another library fails here.
#[test]
fn each_library_alone_can_run_its_own_words() {
    let uses = [
        (
            "pkstage",
            "ground canvasbox 2 2 1 cells 0 get 1 roundpath fill /accent ink [1 1 4 4] 0.5 spotlight",
        ),
        ("pkmotion", "0 /pop { 1 setgray 1 1 3 3 rectfill } enters"),
        (
            "pktype",
            "/body 2 face /fg ink (a) canvasbox /c showin [ (a) /pi [/sup (2)] ] showruns 1 1 moveto /heart emoji (a:heart:) emojitext",
        ),
        (
            "pkdiagram",
            "(a) [0 0 4 4] /surface node [0 0 2 2] [5 5 2 2] /elbow edge /body 1 face (n) [2 2 2 2] /n 1 note",
        ),
        (
            "pkcode",
            "(x = 1) /python codetokens canvasbox << /Title (t) >> codeblock",
        ),
        (
            "pkchart",
            "canvasbox [0 1] [0 1] plotframe << >> plotaxes [1] << >> bars 0.5 0.5 << /Label (m) >> plotmark << /Y 0.5 /Label (r) >> plotrule [1 2] canvasbox << /Center (c) >> donut [ [[0 0] [1 1]] [0.5 0.6] ] [ (a) (b) ] << /Draw 0.5 /Ride true >> serieslabels [[0 0] [1 1]] 0.5 << /XDecimals 0 >> tracer [0 1] 0.5 lineat pop [[1 2]] << /Stack true /Parts [(a)] >> bars [3] canvasbox << /Parts [(a)] >> waffle canvasbox [0 1] << >> ruler [0 1] [0 1] plotregion pop",
        ),
        (
            "pkink",
            "newpath 0 0 moveto 8 8 lineto 1 2 { 1 setgray 0 0 8 8 rectfill } revealalong canvasbox /bg /accent 0 boxgradient",
        ),
        (
            "pkfigure",
            "<< /Beat 3 /Since 0.1 /Length 0.5 /Loud 0.9 >> dancepose restpose exch 0.5 blendpose begin Hop Squash Lean { 0 1 ArmR 1 0.2 limb pop pop 0 2 0.3 << /State Eyes >> eye 0 1 0.3 << /Open Mouth >> mouth } squashed end 0.2 1.7 3 spring pop",
        ),
        (
            "pkpixel",
            "7 pixelfont dup 65 pixelcols pop (Hi) pixeltext pop [ (#.) (.#) ] pixelpicture pop 5 pixelfont 9 pixelfont pop pop",
        ),
        (
            "pkaudio",
            "<< /Gate 0.1 >> audiorules 0.5 gatelevel /audio.level 4 0.04 heldsignal 0 4 0.04 bandheld 16 4 0.04 bandsheld audiobeats sinceaudiobeat 0.2 beatpulse 0.2 onsetpulse 8 audiopattern audioquiet pop pop pop pop pop pop pop pop pop pop",
        ),
        (
            "pkphysics",
            "<< /Pins [[4 4 1]] /Pockets [[0 -9 8 2]] >> worldnew dup 4 6 0 0 worldadd pop dup 0.5 worldstep dup { pop pop pop } worldevents dup { pop pop pop } worldballs dup worldcount pop dup worldmoving pop dup 0 worldpinage pop dup 0 worldpocketage pop dup 0 worldpocketcount pop dup 0 worldremove pop dup [0 0 8 8] worldcountin pop 0 worldpocketclear pop 0 0 1 0 90 4 worldarc pop",
        ),
        (
            "pkpachinko",
            "<< /Pockets [ << /Cup [150 198] /Pay 3 >> ] >> pachinkonew dup pachinkostep dup pachinkoscene dup 3 150 198 pachinkopay dup /fever 2 pachinkomode dup /fever pachinkomodetime pop [1 2] 10 7 pachinkoreelpick pop 0 3 1 0.5 7 pachinkoreelat 7 [0 0 8 8] 4 { pop pop pop } pachinkoreel dup [0 4 4 1 1 5] 0.5 pachinkoburst [[4 4]] 1 pachinkolamps",
        ),
    ];
    assert_eq!(uses.len(), psanim::LIBRARIES.len());
    for (lib, body) in uses {
        let src =
            format!("<< /Size [8 8] /Duration 1 >> animation /{lib} use /scene {{ {body} }} def");
        let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{lib}: {e}"));
        m.render_at(0.5)
            .map(|_| ())
            .unwrap_or_else(|e| panic!("{lib} alone: {e}"));
    }
}

#[test]
fn a_library_loads_once_and_an_unknown_one_is_explained() {
    let src = "<< /Size [8 8] >> animation
        /pkchart use /pkchart use (pkchart) use
        /theme where { pop } { /pkstage-was-not-loaded-by-pkchart missing } ifelse
        /scene { } def";
    Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let err = Movie::load(
        "<< /Size [8 8] >> animation /pkmagic use /scene { } def",
        &Options::default(),
    )
    .map(|_| ())
    .expect_err("no such library");
    assert!(err.to_string().contains("/pkmotion"), "{err}");
    // A library word used without its library says which library.
    let mut movie = Movie::load(
        "<< /Size [8 8] >> animation /scene { 0 /pop { } enters } def",
        &Options::default(),
    )
    .unwrap();
    let err = movie
        .render_frame(0)
        .map(|_| ())
        .expect_err("enters is not loaded");
    assert!(err.to_string().contains("/pkmotion use"), "{err}");
}

/// PSCat's libraries, each with what it needs loaded first: its `@requires`
/// line. PSCat 0.8.0 fails at load, not at first call, when one is missing.
const PSCAT_LIBS: &[(&str, &str)] = &[
    ("artkit", ""),
    ("paintkit", "artkit"),
    ("drykit", "artkit paintkit"),
    ("drychalk", "artkit paintkit drykit"),
    ("drycharcoal", "artkit paintkit drykit hatchkit"),
    ("drycrayon", "artkit paintkit drykit"),
    ("graph", ""),
    ("dataviz", ""),
    ("pagekit", "artkit"),
    ("functional", ""),
    ("aspect", "functional"),
    ("fillkit", "artkit"),
    ("hatchkit", "artkit"),
    ("stipplekit", "artkit"),
    ("halftonekit", "artkit"),
    ("surfacekit", "artkit"),
    ("mathkit", "artkit handscript strokeglyphs"),
    ("lettering", "artkit"),
    ("headline", "artkit"),
    ("handscript", "artkit"),
    ("strokeglyphs", "handscript"),
    ("typewriter_outlines", ""),
    ("typewriter", "typewriter_outlines"),
    ("warp", "functional aspect"),
    ("printkit", "artkit hatchkit surfacekit"),
    ("etching", ""),
    ("qr", ""),
    ("kernel", ""),
    ("apparel", "artkit headline lettering"),
    ("jersey", "artkit"),
    ("hangul", "artkit"),
    ("noiseref", ""),
    ("fonts/phosphor", ""),
    ("fonts/pinpoint", ""),
    ("fonts/diode7", ""),
    ("fonts/diode5", ""),
];

/// PSCat's libraries define hundreds of short names. If one of them
/// redefined a psanim word, loading that library in a movie would silently
/// change what the word means. This loads each library on a bare
/// interpreter and checks the names it adds against the vocabulary.
#[test]
fn no_pscat_library_redefines_a_psanim_word() {
    let vocabulary: BTreeSet<&str> = API.iter().map(|e| e.name).collect();
    let mut clashes = Vec::new();
    for &(lib, needs) in PSCAT_LIBS {
        let before: String = needs
            .split_whitespace()
            .map(|n| format!("(lib/{n}.ps) run "))
            .collect();
        let added = defined_by(&before, &format!("(lib/{lib}.ps) run"));
        assert!(
            !added.is_empty(),
            "lib/{lib}.ps defined nothing: was it found?"
        );
        for name in added {
            if vocabulary.contains(name.as_str()) {
                clashes.push(format!("{lib}: {name}"));
            }
        }
    }
    assert!(
        clashes.is_empty(),
        "name clashes with PSCat libraries: {clashes:?}"
    );
}

/// Setup that loads every PSCat library once, each after what it needs.
fn load_all_pscat_libraries() -> String {
    let mut loaded = BTreeSet::new();
    let mut src = String::new();
    for &(lib, needs) in PSCAT_LIBS {
        for name in needs.split_whitespace().chain([lib]) {
            if loaded.insert(name) {
                src.push_str(&format!("(lib/{name}.ps) run\n"));
            }
        }
    }
    src
}

/// What a movie that loads every PSCat library finds psanim's operators
/// captured in: `who name` for each procedure (in userdict, or a font's
/// dictionary) holding psanim's operator `name` where its text had the name.
fn captured_operators() -> BTreeSet<String> {
    // The walk goes into procedures to any depth (they nest, but do not
    // loop), and into dictionaries and data arrays only near the top, where
    // a library keeps procedures (a font's /CharProcs, a table of them):
    // deeper, shared structure makes a full walk take minutes. Never into
    // the interpreter's own dictionaries.
    // obj depth .pvwalk -
    let src = format!(
        "<< /Size [8 8] >> animation
/.pv 4 dict def
/.pvwalk {{
  dup 40 gt {{ pop pop }} {{
    1 add exch
    dup type /operatortype eq {{
      exch pop 64 string cvs dup cvn .libshield exch known
        {{ .pv /who get print ( ) print print (\n) print }} {{ pop }} ifelse
    }} {{
      dup type dup /arraytype eq exch /packedarraytype eq or
      1 index xcheck 3 index 3 le or and {{
        {{ 1 index .pvwalk }} forall pop
      }} {{
        dup type /dicttype eq 2 index 2 le and
        {{ false .pvskip {{ 2 index eq or }} forall not }} {{ false }} ifelse
          {{ {{ exch pop 1 index .pvwalk }} forall pop }} {{ pop pop }} ifelse
      }} ifelse
    }} ifelse
  }} ifelse
}} def
% The interpreter's own dictionaries, which a procedure may hold (warp's
% `//systemdict /exec get`): every psanim operator is in there.
/.pvskip [ systemdict userdict globaldict FontDirectory ] def
/.pvnames {{ dup length dict exch {{ pop 1 index exch true put }} forall }} def
/.pvuser userdict .pvnames def
/.pvfonts FontDirectory .pvnames def
{libs}
% Two controls, each a procedure with a local named like psanim's `span`:
% bound as a library loading binds, and with the built-in `bind`, which
% the walk must find holding psanim's operator.
.libenter /pvguarded {{ /span 1 def span }} bind def .libleave
/pvbare {{ /span 1 def span }} .sysbind def
/.pvscan {{ % dict before -
  exch {{
    2 index 2 index known {{ pop pop }} {{
      exch 64 string cvs .pv exch /who exch put 0 .pvwalk
    }} ifelse
  }} forall pop
}} def
userdict .pvuser .pvscan
FontDirectory .pvfonts .pvscan
/scene {{ }} def",
        libs = load_all_pscat_libraries()
    );
    let mut movie = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    movie.take_output().lines().map(str::to_string).collect()
}

/// A PSCat library's `bind` must not turn one of its own names into a
/// psanim operator. mathkit's `/mknsqrt` keeps the length of a root's bar
/// in a local `/span`; bound to psanim's `span` it was the time scope's
/// length, and every `\sqrt` was cut short (#283). This walks every
/// procedure every library defines, in a movie, for a psanim operator.
#[test]
fn no_pscat_library_binds_a_psanim_operator() {
    let found = captured_operators();
    // The walk finds a capture (the control bound with the built-in
    // `bind`), and nothing else.
    assert!(
        found.contains("pvbare span"),
        "the walk did not find the control's /span bound to psanim's operator: {found:?}"
    );
    let found: Vec<&String> = found.iter().filter(|f| *f != "pvbare span").collect();
    assert!(
        found.is_empty(),
        "PSCat libraries hold psanim operators bound by name: {found:?}"
    );
}

/// The width of mathkit's `\sqrt{x}` at 46 points, as PostScript prints it.
const SQRT_X: &str =
    "newpath (\\\\sqrt{x}) 0 0 << /Size 46 /Seed 21 >> mkpath pathbbox pop exch pop exch sub ==";
const MATHKIT: &str =
    "(lib/artkit.ps) run (lib/handscript.ps) run (lib/strokeglyphs.ps) run (lib/mathkit.ps) run";

/// A root's bar in a movie is as long as PSCat draws it, whatever the time
/// scope's length (#283).
#[test]
fn a_mathkit_root_is_as_wide_in_a_movie_as_in_pscat() {
    let mut interp = pscat::Interp::new();
    interp.capture_stdout();
    interp
        .run_str(&format!("{MATHKIT} {SQRT_X}"))
        .unwrap_or_else(|e| panic!("{e}"));
    let width = |text: &str| -> f64 { text.trim().parse().unwrap_or_else(|_| panic!("{text:?}")) };
    let pscat_width = width(&String::from_utf8_lossy(interp.captured_stdout()));
    let src = format!(
        "<< /Size [200 100] /Duration 60 >> animation
{MATHKIT}
{SQRT_X}
0 6.5 {{ {SQRT_X} }} during
/scene {{ }} def"
    );
    let mut movie = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let out = movie.take_output();
    let widths: Vec<f64> = out.lines().map(width).collect();
    // The same to rounding; cut to
    // the scope's length it was 75 points at 60 s and 51 inside 6.5 s.
    assert_eq!(widths.len(), 2, "{out}");
    for w in widths {
        assert!(
            (w - pscat_width).abs() < 1e-3,
            "{w} in psanim, {pscat_width} in PSCat"
        );
    }
}

/// The prelude's `run` leaves nothing behind when the file fails: an error
/// is reported at the library's own line, and a `stopped` that catches it
/// finds the dictionary stack as it was.
#[test]
fn a_library_that_fails_to_load_is_reported_and_leaves_no_dictionary_open() {
    let err = Movie::load(
        "<< /Size [8 8] >> animation (lib/drykit.ps) run /scene { } def",
        &Options::default(),
    )
    .map(|_| ())
    .expect_err("drykit needs artkit");
    assert_eq!(err.file.as_deref(), Some("lib/drykit.ps"), "{err}");
    let mut movie = Movie::load(
        "<< /Size [8 8] >> animation
         countdictstack currentdict { (lib/drykit.ps) run } stopped ==
         currentdict eq == countdictstack eq ==
         /scene { } def",
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(movie.take_output().trim(), "true\ntrue\ntrue");
}

/// Libraries share one dictionary, so a word one defines for itself (its
/// name starts with a dot) replaces another's of the same name.
#[test]
fn no_two_libraries_define_the_same_name() {
    let mut by: std::collections::BTreeMap<&str, &str> = std::collections::BTreeMap::new();
    for lib in psanim::LIBRARIES {
        let here: BTreeSet<&str> = lib
            .1
            .lines()
            .filter(|l| l.starts_with('/') && !l.trim_end().ends_with(" use"))
            .filter_map(|l| l[1..].split([' ', '{', '[', '<', '(']).next())
            .collect();
        for name in here {
            if let Some(other) = by.insert(name, lib.0) {
                panic!("/{name} is defined by both {other} and {}", lib.0);
            }
        }
    }
    assert!(by.contains_key(".textlayout") && by.len() > 300);
}

// --- the words named in the prose of the docs (#830) ---------------------------------
//
// The `postscript` fences run (`tests/docs.rs`); inline code does not. Two
// things are asked of a phrase there, and only where it is plainly a call:
// `/pop { ... } enters`, `16 6 0.1 bandsheld`. A word that stands alone says
// too little: it may be a file, a flag, or a name of the reader's own.

/// Phrases that are right as they stand: the file, and the phrase.
const RIGHT_AS_WRITTEN: &[(&str, &str)] = &[
    // What is left of a call, where the text before says so.
    ("skills/psanim/SKILL.md", "v0 v1 between"),
    ("skills/psanim/references/stage.md", "(label) box"),
    // A word that was not needed.
    ("docs/DEVELOPMENT.md", "/name deftransition"),
    // An option that was rejected, a face of a font pack, and a parameter
    // of the reader's own.
    ("docs/vocabulary-design.md", "/YLog true"),
    ("skills/psanim/references/pitfalls.md", "/NotoSansKR"),
    (
        "skills/psanim/references/signage.md",
        "/List (lobby.playlist) param",
    ),
];

/// Fewer than this means the reader stopped finding them. When written it
/// looked up the word of 305 calls, counted the operands of 389, and looked
/// up 1002 keys.
const AT_LEAST: (usize, usize, usize) = (240, 300, 800);

fn files_below(dir: &std::path::Path, ext: &[&str], out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files_below(&path, ext, out);
        } else if path
            .extension()
            .is_some_and(|x| ext.iter().any(|e| x == *e))
        {
            out.push(path);
        }
    }
}

/// The inline code of a Markdown text, outside its fences: the line it
/// starts on, and the code with its line breaks as spaces.
fn inline_code(text: &str) -> Vec<(usize, String)> {
    let mut fenced = false;
    let prose: Vec<&str> = text
        .lines()
        .map(|l| {
            let fence = l.trim_start().starts_with("```");
            fenced ^= fence;
            if fence || fenced { "" } else { l }
        })
        .collect();
    let prose = prose.join("\n");
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = prose[at..].find('`').map(|i| at + i) {
        let n = prose[i..].len() - prose[i..].trim_start_matches('`').len();
        let from = i + n;
        // The next run of as many ticks.
        let mut to = from;
        let end = loop {
            let Some(j) = prose[to..].find('`').map(|j| to + j) else {
                break None;
            };
            let m = prose[j..].len() - prose[j..].trim_start_matches('`').len();
            if m == n {
                break Some(j);
            }
            to = j + m;
        };
        // A tick with no other in its paragraph is one by itself.
        match end.filter(|j| !prose[from..*j].contains("\n\n")) {
            Some(j) => {
                let words: Vec<&str> = prose[from..j].split_whitespace().collect();
                out.push((prose[..i].matches('\n').count() + 1, words.join(" ")));
                at = j + n;
            }
            None => at = from,
        }
    }
    out
}

/// PostScript's tokens, a string as `(S)`.
fn tokens(code: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let c: Vec<char> = code.chars().collect();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            ' ' => i += 1,
            '(' => {
                let mut depth = 0;
                while i < c.len() {
                    match c[i] {
                        '\\' => i += 1,
                        '(' => depth += 1,
                        ')' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                out.push("(S)".into());
            }
            d @ ('<' | '>') if c.get(i + 1) == Some(&d) => {
                out.push(format!("{d}{d}"));
                i += 2;
            }
            d @ ('[' | ']' | '{' | '}' | ')' | '<' | '>') => {
                out.push(d.into());
                i += 1;
            }
            first => {
                let from = i;
                i += usize::from(first == '/');
                while i < c.len() && !" ()<>[]{}/".contains(c[i]) {
                    i += 1;
                }
                out.push(c[from..i].iter().collect());
            }
        }
    }
    out
}

/// The tokens that are in no `[ ]`, `{ }` or `<< >>`, each of those as what
/// opens it.
fn top(tokens: &[String]) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0;
    for t in tokens {
        let opens = ["[", "{", "<<"].contains(&t.as_str());
        if ["]", "}", ">>"].contains(&t.as_str()) {
            depth -= 1;
        } else if depth == 0 {
            out.push(t.as_str());
        }
        depth += i32::from(opens);
    }
    out
}

/// The fewest operands a word takes in any of its forms; none where the
/// reference does not count them.
fn fewest_operands(e: &psanim::api::ApiEntry) -> usize {
    e.stack
        .split("   or   ")
        .flat_map(|f| f.split("    or  "))
        .filter_map(|form| {
            let (operands, _) = form.trim().split_once(&format!("  {}  ", e.name))?;
            // `dict-or-(file.ps)-or-/entry` and `v|[ v ... ]` are one operand.
            let mut words = String::new();
            for w in operands.split(' ') {
                words += w.split("-or-").next().unwrap();
                words.push(' ');
            }
            let t = tokens(&words);
            let t = top(&t);
            let more = t.iter().any(|t| t.contains("...") || t.contains('|'));
            Some(if more || t == ["-"] { 0 } else { t.len() })
        })
        .min()
        .unwrap_or(0)
}

fn is_number(t: &str) -> bool {
    t.parse::<f64>().is_ok() && !t.starts_with(|c: char| c.is_alphabetic())
}

#[derive(Default)]
struct Prose {
    /// Every name a PostScript program finds: PostScript's, PSCat's and its
    /// libraries', psanim's.
    known: BTreeSet<String>,
    /// Every capitalised name a program or a library may read.
    keys: BTreeSet<String>,
    calls: usize,
    counted: usize,
    seen: usize,
}

impl Prose {
    /// What is wrong with a phrase of a file that defines the names `own`.
    fn fault(&mut self, code: &str, own: &BTreeSet<&str>) -> Option<String> {
        // A command, a path or an address, or a phrase with a gap in it.
        let path = code
            .as_bytes()
            .windows(2)
            .any(|w| w[1] == b'/' && (w[0].is_ascii_alphanumeric() || b".~_-/:".contains(&w[0])));
        let gap = ["--", "=", "...", "…", "*"]
            .iter()
            .any(|s| code.contains(s));
        let first = code.split(' ').next().unwrap_or_default();
        if path || gap || ["psanim", "cargo", "git", "gh", "npm", "$"].contains(&first) {
            return None;
        }
        let t = tokens(code);
        let name = |t: &str| t.len() > 1 && t.starts_with('/');
        for key in t.iter().filter(|t| name(t)).map(|t| &t[1..]) {
            let key = key.trim_end_matches([',', '.', ';', ':']);
            if key.starts_with(|c: char| c.is_ascii_uppercase()) {
                self.seen += 1;
                if !self.keys.contains(key) {
                    return Some(format!("nothing in psanim reads a /{key}"));
                }
            }
        }
        let (last, before) = t.split_last()?;
        let word = last.starts_with(|c: char| c.is_ascii_lowercase()) && !last.contains('@');
        if before.is_empty() || !word {
            return None;
        }
        let entry = API.iter().find(|e| e.name == last);
        let operand = |t: &str| ["[", "{", "<<", "(S)"].contains(&t) || name(t);
        // `/Gain level` is a key and a word that stands for its value.
        let key_first = name(&before[0]) && before[0][1..].starts_with(|c: char| c.is_uppercase());
        if !key_first && before.iter().any(|t| operand(t)) {
            self.calls += 1;
            if entry.is_none() && !self.known.contains(last) && !own.contains(last.as_str()) {
                return Some(format!("no word is called `{last}`"));
            }
        }
        let given = top(before);
        let plain = |t: &&str| operand(t) || is_number(t) || !self.known.contains(*t);
        if let Some(e) = entry
            && given.iter().all(plain)
        {
            self.counted += 1;
            let least = fewest_operands(e);
            if given.len() < least {
                return Some(format!(
                    "`{last}` takes {least} operands, not {}: `{}`",
                    given.len(),
                    e.stack
                ));
            }
        }
        None
    }
}

/// The names a file defines or is given (`/card { ... } def`), its fences
/// included.
fn own_names(text: &str) -> BTreeSet<&str> {
    text.split('/')
        .skip(1)
        .map(|rest| {
            let end = rest.find(|c: char| !(c.is_alphanumeric() || "_-.".contains(c)));
            &rest[..end.unwrap_or(rest.len())]
        })
        .collect()
}

#[test]
fn the_calls_written_in_prose_are_of_words_that_exist_with_operands_enough() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut interp = pscat::Interp::new();
    interp.capture_stdout();
    interp.run_str(&load_all_pscat_libraries()).unwrap();
    let mut prose = Prose {
        known: names(&mut interp),
        ..Prose::default()
    };
    prose.known.extend(API.iter().map(|e| e.name.to_string()));
    // Every capitalised name in psanim's sources, and in PSCat's libraries.
    let mut texts: Vec<String> = PSCAT_LIBS
        .iter()
        .map(|(lib, _)| {
            let read = format!("(lib/{lib}.ps) (r) file 4000000 string readstring pop");
            interp.run_str(&read).unwrap();
            let v = interp.pop_value().unwrap();
            v.as_text().unwrap_or_else(|| panic!("{lib}")).to_string()
        })
        .collect();
    let mut sources = Vec::new();
    for dir in [
        "crates/psanim",
        "widgets",
        "gallery",
        "skills",
        "examples",
        "web",
    ] {
        files_below(&root.join(dir), &["rs", "ps", "js"], &mut sources);
    }
    // This file names the keys that are nowhere else.
    sources.retain(|p| !p.ends_with("tests/vocabulary.rs"));
    texts.extend(sources.iter().map(|p| std::fs::read_to_string(p).unwrap()));
    for text in &texts {
        prose.keys.extend(
            text.split(|c: char| !(c.is_alphanumeric() || "_-.".contains(c)))
                .filter(|w| w.starts_with(|c: char| c.is_ascii_uppercase()))
                .map(|w| w.trim_end_matches('.').to_string()),
        );
    }

    let mut files = vec![root.join("README.md"), root.join("plugin/README.md")];
    files_below(&root.join("docs"), &["md"], &mut files);
    files_below(&root.join("skills/psanim"), &["md"], &mut files);
    let mut wrong = Vec::new();
    let mut excused = BTreeSet::new();
    for path in &files {
        let file = path
            .strip_prefix(&root)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        // Made from the table itself.
        if ["vocabulary.md", "vocabulary-libraries.md", "catalog.md"]
            .iter()
            .any(|f| file == format!("skills/psanim/references/{f}"))
        {
            continue;
        }
        let text = std::fs::read_to_string(path).unwrap();
        let own = own_names(&text);
        for (line, code) in inline_code(&text) {
            if let Some(why) = prose.fault(&code, &own) {
                match RIGHT_AS_WRITTEN.iter().find(|r| **r == (&*file, &*code)) {
                    Some(r) => drop(excused.insert(r)),
                    None => wrong.push(format!("{file}:{line}: `{code}`: {why}")),
                }
            }
        }
    }
    for r in RIGHT_AS_WRITTEN.iter().filter(|r| !excused.contains(r)) {
        wrong.push(format!("RIGHT_AS_WRITTEN has {r:?}, and nothing to excuse"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let found = (prose.calls, prose.counted, prose.seen);
    assert!(
        found.0 >= AT_LEAST.0 && found.1 >= AT_LEAST.1 && found.2 >= AT_LEAST.2,
        "only {found:?} found"
    );

    // And it sees what it is for (#823's `16 bandsheld` was one).
    let none = BTreeSet::new();
    for (code, says) in [
        ("16 bandsheld", Some("takes 3 operands, not 1")),
        ("16 6 0.1 bandsheld", None),
        ("2 /pop { card } entres", Some("no word is called `entres`")),
        ("2 /pop { card } enters", None),
        ("0 0.6 tween", Some("takes 3 operands, not 2")),
        ("/Stagerr 0.6", Some("/Stagerr")),
        ("/Stagger 0.6", None),
        ("60 tempo", None),
    ] {
        let why = prose.fault(code, &none);
        assert_eq!(why.is_some(), says.is_some(), "`{code}`: {why:?}");
        assert!(
            why.unwrap_or_default().contains(says.unwrap_or("")),
            "{code}"
        );
    }
}
