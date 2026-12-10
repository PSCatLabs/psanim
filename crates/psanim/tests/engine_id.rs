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

/// The film cache keys each film by the compiled-in sources it read (#506),
/// so the engine must record every one: a library a movie `use`s, a catalog
/// entry it places, a visualizer, and a library one of those `use`s in turn,
/// each with the FNV-1a of the file it was compiled from. A source the
/// movie never reads is not recorded.
#[test]
fn a_movie_records_every_compiled_in_source_it_reads() {
    use psanim::{Movie, Options, embedded};
    let src = "<< /Size [200 100] /Duration 2 /FPS 10 /Background [0 0 0] >> animation\n\
        /pktype use\n\
        /sign /dotmatrix << >> instance\n\
        /viz /viz-bars << >> instance\n\
        /scene { /sign << /Box [0 0 100 100] >> place /viz << /Box [100 0 100 100] >> place } def\n";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    m.render_at(1.0).unwrap_or_else(|e| panic!("{e}"));
    let reads: std::collections::BTreeMap<String, u64> = embedded::reads().into_iter().collect();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    for (key, file) in [
        ("lib:pktype", "lib/pktype.ps"),
        ("catalog:dotmatrix", "catalog/dotmatrix.ps"),
        // dotmatrix's own `/pkpixel use`, which the movie never names.
        ("lib:pkpixel", "lib/pkpixel.ps"),
        ("viz:bars", "catalog/visualizers/bars.ps"),
    ] {
        let bytes = std::fs::read(here.join(file)).unwrap();
        assert_eq!(
            reads.get(key),
            Some(&embedded::fnv1a(&bytes)),
            "{key} recorded with the hash of {file}: {reads:?}"
        );
    }
    for key in ["lib:pkcode", "catalog:spinner", "viz:neon"] {
        assert!(!reads.contains_key(key), "{key} was never read: {reads:?}");
    }
    assert!(embedded::reads_text().starts_with("psanim-reads 1\n"));
}

/// Which edits make a gallery film stale, on a copy of the tree (#506): an
/// edit to a source the film read does, one to a source it did not read
/// does not, one to the engine's own sources makes every film stale, and a
/// missing or damaged read list counts as stale. Its cases are in
/// `scripts/gallery_keys_test.py`.
#[test]
fn a_film_is_stale_exactly_when_something_it_read_changed() {
    let modern = Command::new("python3")
        .args(["-c", "import tomllib"])
        .status()
        .is_ok_and(|s| s.success());
    if !modern {
        eprintln!("skipped: python3 is missing or older than 3.11");
        return;
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/gallery_keys_test.py");
    let out = Command::new("python3")
        .arg(&script)
        .output()
        .expect("python3 runs scripts/gallery_keys_test.py");
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
