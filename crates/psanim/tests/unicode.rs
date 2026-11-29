//! Unicode text (#45): UTF-8 strings in the fonts psanim selects, measured
//! as drawn, wrapped and revealed by character, typed by character, and a
//! character no face has reported. A raw `findfont` keeps reading bytes.

use psanim::{Movie, Options};
use unicode_segmentation::UnicodeSegmentation;

const HEAD: &str = "<< /Size [400 160] /Duration 4 /FPS 10 /Background [0 0 0] >> animation
/pkstage use /pkmotion use /pktype use\n";

fn load(body: &str) -> Movie {
    Movie::load(&format!("{HEAD}{body}"), &Options::default()).unwrap_or_else(|e| panic!("{e}"))
}

/// What `expr` prints in the scene at time `t`.
fn eval_at(setup: &str, expr: &str, t: f64) -> String {
    let mut m = load(&format!("{setup}\n/scene {{ {expr} }} def"));
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
    m.take_output().trim().to_string()
}

fn nums(text: &str) -> Vec<f64> {
    text.split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect()
}

/// The box of pixels that are not black, as (x0, x1), over the whole frame.
fn ink_x(m: &mut Movie, t: f64) -> (u32, u32) {
    let f = m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    let (mut x0, mut x1) = (u32::MAX, 0);
    for y in 0..f.height {
        for x in 0..f.width {
            let o = ((y * f.width + x) * 4) as usize;
            if f.premultiplied[o..o + 3].iter().any(|c| *c > 8) {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
            }
        }
    }
    (x0, x1)
}

/// Every prefix of `text` that ends between two characters (graphemes).
fn whole_prefixes(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut acc = String::new();
    for g in text.graphemes(true) {
        acc.push_str(g);
        out.push(acc.clone());
    }
    out
}

/// Thumbs up with a skin tone, and a ZWJ family of three: one character
/// each to a reader, eight code points between them.
const JOINED: &str = "ok 👍🏽 👨‍👩‍👧 é!";

#[test]
fn accented_and_greek_text_measures_as_it_draws() {
    // `show` moves the current point by exactly what `stringwidth` says,
    // and the outline `charpath` makes lies inside that advance.
    let out = nums(&eval_at(
        "",
        "/body 30 face /s (Ωμέγα café Ἀθήνα) def
         s stringwidth pop =
         10 50 moveto s show currentpoint pop 10 sub =
         newpath 10 50 moveto s false charpath pathbbox pop exch pop exch sub =",
        0.0,
    ));
    assert_eq!(out.len(), 3, "{out:?}");
    let (w, advance, outline) = (out[0], out[1], out[2]);
    assert!(w > 100.0, "{w}");
    assert!(
        (w - advance).abs() < 1e-6,
        "stringwidth {w}, show moved {advance}"
    );
    assert!(outline <= w + 1.0 && outline > w * 0.9, "{outline} vs {w}");
    // Centred by its measure, the ink sits in the middle of the canvas: a
    // byte measure (é and every Greek letter two codes) would not.
    let mut m =
        load("/scene { 1 setgray /body 30 face 200 70 moveto (Ωμέγα café) showcenter } def");
    let (x0, x1) = ink_x(&mut m, 0.0);
    assert!(
        (x0 as i32 - (400 - x1) as i32).abs() <= 3,
        "ink {x0}..{x1} is off centre"
    );
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
}

#[test]
fn wrapping_counts_characters_not_bytes() {
    // Five é a word (ten bytes): a width for two words gives two per line,
    // where measuring bytes would have made each word twice as wide.
    let out = eval_at(
        "",
        "/body 20 face
         /w (ééééé ééééé) stringwidth pop 1 add def
         (ééééé ééééé ééééé ééééé ééééé) w wraplines dup length =
         { (ééééé ééééé) eq = } forall",
        0.0,
    );
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines, ["3", "true", "true", "false"], "{out}");
    // textlayout places each of those lines; none is wider than the box.
    let out = eval_at(
        "",
        "/body 20 face
         (Zoë Saldaña · Ωμέγα 👋🏽 · Жук and a few more words to wrap) [0 0 150 160] /left textlayout
         dup length 1 gt = { 0 get stringwidth pop 150 le = } forall",
        0.0,
    );
    assert!(out.lines().all(|l| l == "true"), "{out}");
    // A terminal grid wraps by characters too: four é in three columns are
    // a row of three and a row of one, with the cursor at column 1.
    let out = eval_at(
        "/p (éééé) 1 << /Typos 0 >> typingplan def",
        "p p planlength 1 add 5 3 screenat pop = { = } forall",
        0.0,
    );
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines, ["1", "ééé", "é"], "{out}");
}

#[test]
fn a_reveal_keeps_skin_tones_and_families_whole() {
    let prefixes = whole_prefixes(JOINED);
    let whole = |s: &str| prefixes.iter().any(|p| p == s);
    // `typed`, by twentieths
    let out = eval_at(
        &format!("/s ({JOINED}) def"),
        "/body 20 face 0 1 20 { 20 div s exch typed = } for s charcount =",
        0.0,
    );
    let mut lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.pop(), Some("9"), "{out}");
    assert!(lines.iter().all(|l| whole(l)), "{lines:?}");
    assert!(lines.contains(&"ok 👍🏽") && lines.contains(&"ok 👍🏽 👨‍👩‍👧"));
    // eachglyph hands over the characters themselves
    let out = eval_at(
        &format!("/s ({JOINED}) def"),
        "/body 20 face 10 10 moveto s { pop = } eachglyph",
        0.0,
    );
    let glyphs: Vec<&str> = out.lines().collect();
    let expect: Vec<&str> = JOINED.graphemes(true).filter(|g| *g != " ").collect();
    assert_eq!(
        glyphs
            .iter()
            .filter(|g| !g.trim().is_empty())
            .collect::<Vec<_>>(),
        expect.iter().collect::<Vec<_>>()
    );
    // A typing plan: at every moment the line is whole characters, and the
    // keys are the characters (nine of them, no slips: none is a letter
    // that could slip but o and k, and /Typos is 0).
    let out = eval_at(
        &format!("/p ({JOINED}) 4 << /Typos 0 >> typingplan def"),
        "0 0.01 p planlength 0.1 add { p exch typedat = } for p /Events get length 3 idiv =",
        0.0,
    );
    let mut lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.pop(), Some("9"), "{out}");
    assert!(lines.iter().all(|l| whole(l)), "{lines:?}");
    assert_eq!(*lines.last().unwrap(), JOINED);
    // A slip and its correction erase whole characters too: slip on the k,
    // with the family and the accent right after it.
    let text = "ak👨‍👩‍👧é👍🏽";
    let out = eval_at(
        &format!("/p ({text}) 9 << /Typos 0 /Slips [1] >> typingplan def"),
        "0 0.01 p planlength 0.1 add { p exch typedat = } for",
        0.0,
    );
    let mut wrong = 0;
    for l in out.lines() {
        if whole_prefixes(text).iter().any(|p| p == l) {
            continue;
        }
        // `a`, a wrong key, then perhaps the characters after the k.
        wrong += 1;
        assert!(
            l.starts_with('a') && whole_prefixes(&text[2..]).iter().any(|p| p == &l[2..]),
            "{l:?} is not whole characters"
        );
    }
    assert!(wrong > 0, "the slip never showed");
    assert_eq!(out.lines().last(), Some(text));
    // kinetic per glyph draws every frame without a cut character (a cut
    // one is malformed UTF-8, which PSCat reports as U+FFFD)
    let mut m = load(&format!(
        "/scene {{ 1 setgray /title 24 face ({JOINED}) [0 40 400 60] /c placetext
                   ({JOINED}) /glyphs 0.2 /pop kinetic
                   /body 16 face 10 20 moveto ({JOINED}) now 3 div typewrite }} def"
    ));
    for k in 0..40 {
        m.render_at(f64::from(k) * 0.1)
            .unwrap_or_else(|e| panic!("{e}"));
    }
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
}

#[test]
fn ascii_typing_plans_are_unchanged() {
    // Typing by character must not change how ASCII is typed: these are
    // the numbers the byte-by-byte planner of 0.2 gave (event count, length,
    // the sum of the flat event array), for a plan with slips and a session.
    let out = eval_at(
        "",
        "/p (git commit -m \"Fix the build\" && make test) 5 << /Typos 0.3 >> typingplan def
         p /Events get length = p planlength 20 string cvs = 0 p /Events get { add } forall 20 string cvs =
         /q [ [/type (ls -la)] [/out (a\\nb)] [/type (make all) << /Slips [2] >>] [/progress (1\\n2\\n3)] ] 3 << >> sessionplan def
         q /Events get length = q planlength 20 string cvs = 0 q /Events get { add } forall 20 string cvs =",
        0.0,
    );
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(
        lines,
        [
            "150",
            "5.9128805304174605",
            "4123.550029792486",
            "93",
            "4.552187225888435",
            "1619.6325932357524"
        ]
    );
}

#[test]
fn a_character_no_face_has_is_a_check_warning() {
    // 가 is in none of PSCat's fallback faces: it draws .notdef and is
    // reported once, however many frames draw it.
    let mut m = load("/scene { 1 setgray /body 24 face 10 40 moveto (Hi 가 ok) show } def");
    for t in [0.0, 1.0, 2.0] {
        m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    }
    let w = m.text_warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].contains("U+AC00") && w[0].contains("가") && w[0].contains(".notdef"),
        "{w:?}"
    );
    assert!(!w[0].starts_with("pscat:"), "{w:?}");
    // Every character it does have draws: accents, Greek, Cyrillic, arrows,
    // signs and emoji give no warning.
    let mut m = load(
        "/scene { 1 setgray /body 14 face 4 40 moveto
                  (Zoë Ωμέγα Жук → ≈ ✓ ★ € 👍🏽 👨‍👩‍👧 🇫🇷 #️⃣ ❤️) show } def",
    );
    m.render_at(0.0).unwrap_or_else(|e| panic!("{e}"));
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
}

#[test]
fn a_raw_findfont_is_left_reading_bytes() {
    // findfont is PostScript's own: no Unicode key, and a Latin-1 escape is
    // one character that draws (é in ISO Latin-1 order), with no warning.
    let out = eval_at(
        "",
        "/Helvetica findfont dup /PSCatUnicode known = 20 scalefont setfont
         currentfont /PSCatUnicode known =
         (caf\\351) 0.75 typed length = (caf\\351) charcount =",
        0.0,
    );
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines, ["false", "false", "3", "4"], "{out}");
    let mut m = load(
        "/scene { 1 setgray /Helvetica findfont 20 scalefont setfont 10 40 moveto (caf\\351 \\327) show } def",
    );
    let (x0, x1) = ink_x(&mut m, 0.0);
    assert!(x1 > x0 + 30, "{x0} {x1}");
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
    // unicodefont makes a copy; the font findfont gave is untouched.
    let out = eval_at(
        "",
        "/Helvetica findfont dup unicodefont /PSCatUnicode get = /PSCatUnicode known =",
        0.0,
    );
    assert_eq!(out.lines().collect::<Vec<_>>(), ["true", "false"]);
}

#[test]
fn chat_crawl_and_pipeline_entries_read_utf8() {
    let mut m = Movie::load(
        "<< /Size [640 360] /Duration 12 /FPS 10 /Background [0 0 0] >> animation
         /c /chat << /Params << /Contact (Élodie) /Script [
             [ /them (on arrive à 8h 👍🏽) ] [ /me (parfait — à tout à l’heure 👨‍👩‍👧) ] ] >> >> instance
         /k /crawl << /Params << /Title [ (ÉPISODE IV) ] /Text [ (Zoë’s ship crossed the Ωmega reach.) ] >> >> instance
         /p /pipeline << /Params << /Stages [ (build) (prüfen) (déployer 🚀) ] >> >> instance
         /scene { /c << /Box [0 0 200 360] >> place /k << /Box [200 0 240 360] >> place
                  /p << /Box [440 150 200 60] >> place } def",
        &Options::default(),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    for k in 0..12 {
        m.render_at(f64::from(k)).unwrap_or_else(|e| panic!("{e}"));
    }
    assert!(m.text_warnings().is_empty(), "{:?}", m.text_warnings());
    // The avatar's initial is the first character, É, not half of it.
    let out = {
        let mut m = Movie::load(
            "<< /Size [100 100] /Duration 1 /FPS 1 >> animation
             /scene { /Helvetica-Bold findfont unicodefont 19 scalefont setfont
                      (Élodie) dup .fontoffsets dup length 1 gt { 1 .charpre } { pop } ifelse = } def",
            &Options::default(),
        )
        .unwrap();
        m.take_output();
        m.render_at(0.0).unwrap();
        m.take_output()
    };
    assert_eq!(out.trim(), "É");
}
