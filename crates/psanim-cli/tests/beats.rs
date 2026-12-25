//! Joining storyboard beats (#33), run as a user would: the blank frames of
//! beats that fade out and in, and the film in the skill's storytelling
//! chapter that carries a drop and its headings across the same cuts.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

/// `psanim COMMAND film.ps ARGS --json` on `src`, in a folder named `name`.
fn facts(name: &str, src: &str, command: &str, args: &[&str]) -> Value {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("beats")
        .join(name);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("film.ps"), src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args([command, "film.ps", "--json"])
        .args(args)
        .current_dir(&d)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{name}: {text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_str(&text).unwrap()
}

/// `check`'s warnings, but the one for code before `animation` that is slow:
/// a wall-clock limit a loaded runner crosses on any `storyboard` (#617).
fn warnings(name: &str, src: &str, args: &[&str]) -> Vec<String> {
    facts(name, src, "check", args)["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_string())
        .filter(|w| !w.starts_with("the code before `animation` takes "))
        .collect()
}

/// When each beat starts, and the film's length.
fn times(name: &str, src: &str) -> (Vec<f64>, f64) {
    let movie = &facts(name, src, "info", &[])["movie"];
    let starts = movie["beats"].as_array().unwrap().iter();
    (
        starts.map(|b| b["start"].as_f64().unwrap()).collect(),
        movie["duration"].as_f64().unwrap(),
    )
}

/// Four beats that fade out and in: the film as it is first written.
const FADES: &str = "120 tempo
[ /cloud 4 counts  /sand 4 counts  /clay 4 counts  /spring 6 counts ] storyboard
<< /Size [640 360] /Duration storylength /FPS 30 >> animation
/pktype use
/say { canvasbox /c showin } def
/scene {
  ground /title 34 face /fg ink
  /cloud  { /rise /fade { (Rain falls) say } staged } inbeat
  /sand   { /rise /fade { (Sand lets it through) say } staged } inbeat
  /clay   { /rise /fade { (Clay turns it aside) say } staged } inbeat
  /spring { /rise { (It comes out as a spring) say } entering } inbeat
} def";

/// The film under "Carry something across the beats", as the skill prints it.
fn carried() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../skills/psanim/references/storytelling.md");
    let text = std::fs::read_to_string(path).unwrap();
    let chapter = text
        .split("\n## Carry something across the beats\n")
        .nth(1)
        .expect("the chapter");
    let film = chapter.split("```postscript\n").nth(1).expect("the film");
    film.split("```").next().unwrap().to_string()
}

#[test]
fn beats_that_fade_out_and_in_are_blank_between_and_joined_ones_are_not() {
    let blank = warnings("fades_all", FADES, &["--all"]);
    assert!(
        blank.len() == 1
            && blank[0].contains("blank frames in the middle of the movie at [60, 120, 180]"),
        "{blank:?}"
    );
    // Without --all the beat starts are looked at, and the report says what to do.
    let looked = warnings("fades", FADES, &["--sweep", "0"]);
    assert_eq!(looked.len(), 3, "{looked:?}");
    for (w, beat) in looked.iter().zip(["sand", "clay", "spring"]) {
        assert!(
            w.contains(&format!("storyboard beat /{beat} starts"))
                && w.contains("`[0.5 /dissolve]` between the two beats"),
            "{w}"
        );
    }
    // The transition alone fills them.
    let joined = FADES
        .replace("/cloud 4 counts", "/cloud 5 counts [1 counts /dissolve]")
        .replace("/sand 4 counts", "/sand 5 counts [1 counts /dissolve]")
        .replace("/clay 4 counts", "/clay 5 counts [1 counts /dissolve]");
    assert_eq!(warnings("joined", &joined, &["--all"]), [""; 0]);
    assert_eq!(warnings("carried", &carried(), &["--all"]), [""; 0]);
}

#[test]
fn a_beat_longer_by_its_transition_leaves_the_later_beats_where_they_were() {
    let plain = times("times_fades", FADES);
    assert_eq!(plain, (vec![0.0, 2.0, 4.0, 6.0], 9.0));
    assert_eq!(times("times_carried", &carried()), plain);
}
