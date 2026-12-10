//! `scripts/engine_id.py`, which keys the gallery's film cache (#151), cuts
//! test modules and its own comments out of what it hashes. A cut that went
//! too far would let a stale film pass as fresh, so its cases run here, in
//! the quality gate (#454). Not on Windows, where CI has no `python3`
//! command; the Linux job runs it, and the script runs only on Linux in
//! the Pages workflow.

#![cfg(unix)]

use std::path::Path;
use std::process::Command;

#[test]
fn engine_id_cuts_only_what_cannot_change_a_film() {
    // The script needs Python 3.11 (tomllib); macOS's own python3 is 3.9.
    // CI's Linux runner has a newer one, so the cases always run there.
    let modern = Command::new("python3")
        .args(["-c", "import tomllib"])
        .status()
        .is_ok_and(|s| s.success());
    if !modern {
        eprintln!("skipped: python3 is missing or older than 3.11");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/engine_id.py");
    let out = Command::new("python3")
        .arg(&script)
        .arg("--self-test")
        .output()
        .expect("python3 runs scripts/engine_id.py");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
