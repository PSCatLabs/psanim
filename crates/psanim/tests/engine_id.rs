//! `scripts/engine_id.py`, which keys the gallery's film cache (#151), cuts
//! test modules and its own comments out of what it hashes. A cut that went
//! too far would let a stale film pass as fresh, so its cases run here, in
//! the quality gate (#454). Not on Windows, where CI has no `python3`
//! command; the Linux job runs it, and the script runs only on Linux in
//! the Pages workflow.

#![cfg(unix)]

use std::path::Path;
use std::process::Command;

/// Whether there is a Python the script runs on: it needs 3.11 (tomllib),
/// and macOS's own python3 is 3.9. CI's Linux runner has a newer one, so
/// its cases always run there.
fn modern_python() -> bool {
    let modern = Command::new("python3")
        .args(["-c", "import tomllib"])
        .status()
        .is_ok_and(|s| s.success());
    if !modern {
        eprintln!("skipped: python3 is missing or older than 3.11");
    }
    modern
}

/// On this tree, not only in the self-test's cases: the CLI's tests and its
/// MCP server are not in the id, so an edit to one renders no film again. A
/// second `#[cfg(test)]` at the left edge of `main.rs`, or a use of `mcp::`
/// beside `mcp::run`, puts them in without a word (#710).
#[test]
fn the_engine_id_leaves_out_the_cli_s_tests_and_its_mcp_server() {
    if !modern_python() {
        return;
    }
    let code = "
import sys
sys.path.insert(0, 'scripts')
import engine_id as e
main = (e.ROOT / 'crates/psanim-cli/src/main.rs').read_text()
labels = [label for label, _ in e.inputs(e.ROOT)]
if e.MCP in labels or 'note' in labels:
    print('mcp.rs')
if 'mod tests {' in e.strip_test_module(main):
    print('the tests of main.rs')
";
    let out = Command::new("python3")
        .args(["-c", code])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .output()
        .expect("python3 runs");
    let hashed = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && hashed.is_empty(),
        "in the engine id, though no film changes with it: {hashed}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn engine_id_cuts_only_what_cannot_change_a_film() {
    if !modern_python() {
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
