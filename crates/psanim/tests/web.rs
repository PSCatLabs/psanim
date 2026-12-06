//! The browser elements' own tests (`web/test/*.test.mjs`: the widget's
//! scheduler and the player's src handling, on a fake DOM, and the audio
//! feed's analysis against the audio contract's fixture), run with Node's
//! test runner. Without `node` the test says so and passes, except under
//! CI, where Node is installed and a missing one is a failure.

mod audio_fixture;

use std::path::Path;
use std::process::Command;

#[test]
fn web_elements_pass_their_node_tests() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/test");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().ends_with(".test.mjs"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no tests in {}", dir.display());
    // The fixture's files, for web/test/audio.test.mjs.
    let fixture = Path::new(env!("CARGO_TARGET_TMPDIR")).join("audio-fixture-web");
    audio_fixture::write_files(&fixture);
    let out = match Command::new("node")
        .arg("--test")
        .args(&files)
        .env("PSANIM_AUDIO_FIXTURE", &fixture)
        .output()
    {
        Ok(out) => out,
        Err(e) if std::env::var_os("CI").is_none() => {
            eprintln!("skipped: cannot run node ({e})");
            return;
        }
        Err(e) => panic!("cannot run node under CI: {e}"),
    };
    assert!(
        out.status.success(),
        "node --test failed:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}
