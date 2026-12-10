//! The built-in voices (#474) are the same to the bit everywhere: each
//! case in `tests/voices/golden.txt` (a voice, a rate and options) must
//! hash to what the file says. CI runs this on Linux, macOS and Windows,
//! and `scripts/wasm_smoke.mjs` checks the same file against the browser
//! build, so a film and its widget make the same sound.
//!
//! A line of the file: `name<TAB>rate<TAB>options as JSON<TAB>samples<TAB>hash`,
//! the hash FNV-1a (32 bits) over the samples' little-endian `f32` bytes.

use std::fmt::Write as _;
use std::path::Path;

use psanim::voice;

/// FNV-1a, 32 bits, over the samples' little-endian bytes: what
/// `scripts/wasm_smoke.mjs` computes from a `Float32Array`.
fn fnv1a(samples: &[f32]) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for s in samples {
        for b in s.to_le_bytes() {
            h ^= u32::from(b);
            h = h.wrapping_mul(0x0100_0193);
        }
    }
    h
}

/// Set `PSANIM_UPDATE_GOLDEN=1` to write the hashes again, after a change
/// to a voice that is meant to change its sound (say why in the commit).
#[test]
fn every_voice_hashes_to_the_golden_file() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/voices/golden.txt");
    let text = std::fs::read_to_string(&path).unwrap();
    let mut got = String::new();
    let mut seen = std::collections::BTreeSet::new();
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            got.push_str(line);
            got.push('\n');
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 5, "bad line: {line}");
        let rate: u32 = f[1].parse().unwrap();
        let x = voice::render_json(f[0], f[2], rate).unwrap_or_else(|e| panic!("{line}: {e}"));
        seen.insert(f[0]);
        writeln!(
            got,
            "{}\t{}\t{}\t{}\t{:08x}",
            f[0],
            f[1],
            f[2],
            x.len(),
            fnv1a(&x)
        )
        .unwrap();
    }
    if std::env::var_os("PSANIM_UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &got).unwrap();
    }
    for name in voice::names() {
        assert!(
            seen.contains(name),
            "the golden file has no case for {name}"
        );
    }
    assert_eq!(
        got, text,
        "a voice's samples changed; if that was meant, run with PSANIM_UPDATE_GOLDEN=1 and say why in the commit"
    );
}

/// Every voice is in the docs' table with its doc line and its keys.
#[test]
fn every_voice_has_its_line_in_the_docs() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/audio.md");
    let docs = std::fs::read_to_string(path).unwrap();
    for v in voice::VOICES {
        let keys = v
            .keys
            .iter()
            .map(|k| format!("`/{k}`"))
            .collect::<Vec<_>>()
            .join(" ");
        let row = format!("| `{}` | {} | {} |", v.name, keys, v.doc);
        assert!(
            docs.contains(&row),
            "docs/audio.md, \"Built-in voices\", needs the row\n{row}"
        );
    }
}
