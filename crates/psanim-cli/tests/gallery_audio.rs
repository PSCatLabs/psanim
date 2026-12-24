//! Every sound file in the gallery has a licence line (D7, #195): it is
//! named by its piece's `% Audio: FILE` line, and the piece says whose it
//! is with a `% Audio-Licence: ...` line, which `scripts/build_gallery.sh`
//! writes into the film and `scripts/build_site.py` shows beside it.

use std::path::{Path, PathBuf};

/// The extensions a sound file in the gallery may have.
const SOUND: &[&str] = &["ogg", "oga", "opus", "wav", "flac", "mp3", "m4a", "aac"];

/// The values of a piece's `% Key: value` comment lines.
fn lines(src: &str, key: &str) -> Vec<String> {
    src.lines()
        .filter_map(|l| l.strip_prefix('%'))
        .filter_map(|l| l.trim_start().strip_prefix(key))
        .filter_map(|l| l.strip_prefix(':'))
        .map(|v| v.trim().to_string())
        .collect()
}

/// What is wrong with the sound files of the gallery at `gallery`: each
/// file no piece names, and each piece with a soundtrack but no licence.
fn problems(gallery: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(gallery)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    for d in dirs {
        let name = d.file_name().unwrap().to_string_lossy().into_owned();
        let src = std::fs::read_to_string(d.join(format!("{name}.ps"))).unwrap_or_default();
        let named = lines(&src, "Audio");
        let licences = lines(&src, "Audio-Licence");
        let mut files: Vec<String> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|f| {
                Path::new(f)
                    .extension()
                    .is_some_and(|e| SOUND.contains(&e.to_string_lossy().to_lowercase().as_str()))
            })
            .collect();
        files.sort();
        for f in &files {
            if !named.contains(f) {
                found.push(format!(
                    "gallery/{name}/{f}: no `% Audio: {f}` line in {name}.ps names it"
                ));
            }
        }
        if !named.is_empty() && licences.iter().all(String::is_empty) {
            found.push(format!(
                "gallery/{name}/{name}.ps names a soundtrack but has no `% Audio-Licence: ...` line"
            ));
        }
    }
    found
}

#[test]
fn every_gallery_sound_has_a_licence_line() {
    let gallery = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../gallery");
    let found = problems(&gallery);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The check fails where it should: a piece's sound with no licence line,
/// and a sound file no piece names.
#[test]
fn a_sound_with_no_licence_line_fails() {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gallery_audio");
    let _ = std::fs::remove_dir_all(&root);
    let piece = root.join("song");
    std::fs::create_dir_all(&piece).unwrap();
    std::fs::write(piece.join("song.ogg"), b"not really sound").unwrap();
    std::fs::write(piece.join("extra.wav"), b"").unwrap();
    std::fs::write(
        piece.join("song.ps"),
        "%!PS\n% Audio: song.ogg\n% Audio-Title: Song\n",
    )
    .unwrap();
    let found = problems(&root);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("extra.wav"), "{found:?}");
    assert!(found[1].contains("no `% Audio-Licence"), "{found:?}");
    // An empty licence line is no licence either; a real one passes.
    std::fs::remove_file(piece.join("extra.wav")).unwrap();
    std::fs::write(
        piece.join("song.ps"),
        "%!PS\n% Audio: song.ogg\n% Audio-Licence:\n",
    )
    .unwrap();
    assert_eq!(problems(&root).len(), 1);
    std::fs::write(
        piece.join("song.ps"),
        "%!PS\n% Audio: song.ogg\n% Audio-Licence: CC0 1.0\n",
    )
    .unwrap();
    assert!(problems(&root).is_empty());
}
