//! Which compiled-in sources a run has read: the pk libraries, the catalog
//! entries and the visualizers (#506).
//!
//! The gallery's film cache keys each film by the engine binary and by the
//! embedded files the film actually read, so an edit to one widget renders
//! only the films that place it again. Every place that hands out one of
//! those sources records it here: [`crate::catalog::source`] (`.catsource`,
//! `.catknown`, the hosts) and `vocab::library_source` (`use`, the pixel
//! faces). `scripts/engine_id.py` stops when the tables are read anywhere
//! else, so a new reader cannot slip past the record.
//!
//! The record is one set for the whole process: the render workers and the
//! sheet thread each run their own interpreter. Each entry carries a hash
//! of the bytes compiled in, which `scripts/build_gallery.sh` checks against
//! the file it maps the name to, so a wrong mapping stops the build.

use std::collections::BTreeMap;
use std::sync::Mutex;

static READS: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

/// FNV-1a, 64 bits: a check that the recorded name maps to the file whose
/// bytes were compiled in, not a defence against crafted input.
pub fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Note that the source `key` (`lib:pkmotion`, `catalog:spinner`,
/// `viz:neon`) was read.
pub(crate) fn record(key: &str, text: &str) {
    let mut reads = READS.lock().unwrap_or_else(|e| e.into_inner());
    if !reads.contains_key(key) {
        reads.insert(key.to_string(), fnv1a(text.as_bytes()));
    }
}

/// Every source read so far in this process, by key, with the FNV-1a hash
/// of its bytes.
pub fn reads() -> Vec<(String, u64)> {
    let reads = READS.lock().unwrap_or_else(|e| e.into_inner());
    reads.iter().map(|(k, v)| (k.clone(), *v)).collect()
}

/// The record as the gallery build reads it: a header line, then one
/// `KEY HASH` line per source (the hash in 16 hex digits).
pub fn reads_text() -> String {
    let mut s = String::from("psanim-reads 1\n");
    for (k, v) in reads() {
        s.push_str(&format!("{k} {v:016x}\n"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fnv1a_matches_the_reference_values() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }
}
