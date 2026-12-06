//! Every visualizer in `widgets/visualizers/` (#288) passes `psanim
//! check` over the visualizers' fixture, in both sizes: compact (the menu
//! bar, `--param Compact=1`) and panel. Warnings are allowed (a visualizer
//! resting in the fixture's silence may draw little or nothing still);
//! failing, printing, or leaving output unfinished is not.

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn every_visualizer_passes_check_over_the_fixture_in_both_sizes() {
    let dir = root().join("widgets/visualizers");
    let fixture = dir.join("fixture/music.csv");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "ps"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no visualizers in {}", dir.display());
    for file in &files {
        for compact in ["1", "0"] {
            let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
                .arg("check")
                .arg(file)
                .arg("--signals")
                .arg(&fixture)
                .args(["--param", &format!("Compact={compact}")])
                // The fixture is 38 s long; a visualizer declares more.
                .args(["--to", "38"])
                .arg("--json")
                .output()
                .expect("psanim runs");
            let text = String::from_utf8_lossy(&out.stdout);
            let name = format!("{} (Compact={compact})", file.display());
            let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_else(|e| {
                panic!(
                    "{name}: not JSON ({e}): {text}\n{}",
                    String::from_utf8_lossy(&out.stderr)
                )
            });
            assert_eq!(json["ok"], true, "{name}: {json}");
            assert!(out.status.success(), "{name}: {json}");
            assert_eq!(json["printed"], "", "{name} prints: {json}");
        }
    }
}
