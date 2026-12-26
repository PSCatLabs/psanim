//! An error in a line with a name the movie redefined says so (#784).

use psanim::{Budget, Error, Movie, Options};

/// The movie (`setup` from its line 2) and the error of its setup or scene.
fn fails(setup: &str, scene: &str) -> (Option<Movie>, Error) {
    let src = format!(
        "<< /Size [90 60] /Duration 1 >> animation\n{setup}\n/scene {{ /Helvetica findfont 9 scalefont setfont\n{scene}\n}} def"
    );
    let options = Options {
        budget: Budget::untrusted(),
        ..Options::default()
    };
    let mut m = match Movie::load(&src, &options) {
        Ok(m) => m,
        Err(e) => return (None, e),
    };
    m.set_text_check(true);
    let e = m.render_frame(0).err().unwrap_or_else(|| panic!("{src}"));
    (Some(m), e)
}

/// Films as `setup | scene | what is said to be redefined`, `;` a new line.
/// All fail in an `add` given a string.
const FILMS: &str = r"
/mul [1 2] def | mul (a) add | `mul` (line 2)
/a 1 def;/mul { 3 } bind def | mul (a) add | `mul` (line 3)
/begin { pop } def;/mul (3) def | mul (a) add | `mul` (line 3)
/pkchart use /mul 3 1 sub def | mul (a) add | `mul` (line 2)
/was /mul load def;/mul {;3 } def | mul (a) add | `mul` (line 3)
/pkchart use;/ruler 3 def | ruler (a) add | `ruler` (line 3)
/mul 3 def;/dup 4 def | mul dup (a) add | `dup` (line 3) and `mul` (line 2)
/mul 3 def;mul (a) add | | `mul` (line 2)
/f {;mul (a) add pop } def;/mul 3 def;f | | `mul` (line 4)
 | 2 3 mul (a) add |
/mul 3 def | mul;(a) add |
/mul 3 def | (x;mul) pop 1 (a) add |
/mul 3 def | 1 /mul pop (\) mul) add % mul |
/pkchart use;4 dict begin /ruler 3 def end | 1 (a) add ruler |
/mine 3 def | mine (a) add |
4 dict begin /mul 3 def end | 2 3 mul (a) add |
 | 4 dict begin /mul 3 def;mul (a) add end |
/mul 3 def | 4 dict begin (mul) cvn 5 def;mul (a) add |
/mul 3 def userdict /mul undef | 2 3 mul (a) add |
/mul 3 def;/mul 4 def | mul (a) add |
";

#[test]
fn a_redefined_name_in_the_line_that_failed_is_named_and_no_other() {
    let plain =
        "`add` got an operand of the wrong type. The operand stack above shows what it was handed.";
    for film in FILMS.trim_matches('\n').lines() {
        let part: Vec<&str> = film.split('|').map(str::trim).collect();
        let [setup, scene] = [0, 1].map(|k| part[k].replace(';', "\n"));
        let hint = fails(&setup, &scene).1.hint;
        let want = match part[2] {
            "" => plain.to_string(),
            said => format!("This movie redefines {said}. {plain}"),
        };
        assert_eq!(hint.as_deref(), Some(&*want), "{film}");
    }
    assert_eq!(fails("/mul 3 def", "mul pop (no) raise").1.hint, None);
}

#[test]
fn it_is_said_once_beside_other_hints_and_what_the_frame_noted_is_kept() {
    let setup = "/ruler 1 def /pkchart use\n/mul 3 def";
    let noted = "5 5 moveto (a\u{3c0}b) show 0 1 500 { pop } for mul pop";
    // The second fails in the prelude's own code.
    for (end, rest) in [
        ("ruler 1 pop", "`ruler` found too few"),
        ("/none beat 1 pop", "the storyboard has no beat"),
    ] {
        let (movie, error) = fails(setup, &format!("{noted} {end}"));
        let (movie, hint) = (movie.unwrap(), error.hint.unwrap());
        let start = format!("This movie redefines `mul` (line 3). {rest}");
        let also = hint.split_once(" Also: `ruler` was already defined when");
        let once = hint.matches("redefines").count() == 1;
        assert!(hint.starts_with(&start) && also.is_some() && once, "{hint}");
        assert_eq!(movie.text_warnings().len(), 1);
        assert!(movie.last_frame_steps() > 1000);
    }
}
