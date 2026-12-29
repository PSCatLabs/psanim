//! Documentation that runs. Every `postscript` code fence in the skill and
//! the Markdown docs, every example and every gallery piece is loaded as a
//! movie and a spread of its frames rendered small. A recipe that stops
//! working fails here, not in front of a reader.
//!
//! A fence that starts with `%!PS` is a whole program. Any other fence is
//! the body of a scene on a 640x360 canvas, 4 seconds long, with every
//! psanim library loaded. A fence marked
//! `postscript partial` is not run. A fence may name a recording beside its
//! Markdown file, as `% Signals: example-song.csv`.

use std::path::{Path, PathBuf};

use psanim::{Movie, Options, Scale};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn files_under(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            files_under(&p, ext, out);
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
    out.sort();
}

/// The runnable fences of a Markdown file, with the line each starts on.
fn fences(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut current: Option<(usize, String)> = None;
    for (n, line) in text.lines().enumerate() {
        let t = line.trim_start();
        match &mut current {
            None if t.starts_with("```postscript") && !t.contains("partial") => {
                current = Some((n + 2, String::new()))
            }
            None => {}
            Some(_) if t.starts_with("```") => out.extend(current.take()),
            Some((_, body)) => {
                body.push_str(line);
                body.push('\n');
            }
        }
    }
    out
}

/// The recordings a program names with `% Signals: FILE` lines, from `dir`.
fn recordings(what: &str, source: &str, dir: &Path) -> Result<psanim::Signals, String> {
    let mut signals = psanim::Signals::default();
    for line in source.lines() {
        if let Some(file) = line
            .strip_prefix('%')
            .map(str::trim_start)
            .and_then(|l| l.strip_prefix("Signals:"))
        {
            let path = dir.join(file.trim());
            let text = std::fs::read_to_string(&path)
                .map_err(|e| format!("{what}: cannot read {}: {e}", path.display()))?;
            signals.extend(psanim::Signals::from_csv(&text).map_err(|e| format!("{what}: {e}"))?);
        }
    }
    Ok(signals)
}

/// Load `source` and render a few frames; the error names `what`. `dir` is
/// a program's own folder, `None` for a fence, which may read no file.
fn exercise(
    what: &str,
    source: &str,
    dir: Option<&Path>,
    signals: psanim::Signals,
) -> Result<(), String> {
    // A piece that places other pieces names the directory above them,
    // relative to itself, as `% ReadRoot: ..`; the gallery scripts pass it too.
    let mut roots: Vec<std::path::PathBuf> = dir.map(|d| vec![d.to_path_buf()]).unwrap_or_default();
    for line in source.lines() {
        if let Some(r) = line
            .strip_prefix('%')
            .map(str::trim_start)
            .and_then(|l| l.strip_prefix("ReadRoot:"))
        {
            let root = dir.unwrap_or(Path::new(".")).join(r.trim());
            roots.push(root.canonicalize().unwrap_or(root));
        }
    }
    let options = Options {
        scale: Scale::Width(160),
        read_roots: Some(roots),
        signals,
        // A program that reads files (a component, a playlist) finds them beside itself.
        base_dir: dir.map(Path::to_path_buf),
        ..Options::default()
    };
    let mut movie = Movie::load(source, &options).map_err(|e| format!("{what}: {e}"))?;
    if let Some(w) = movie.setup_warnings().first() {
        return Err(format!("{what}: {w}"));
    }
    movie.set_option_check(true);
    let frames = movie.meta().frames;
    let mut any_ink = false;
    // A pure movie is sampled across its length. One whose frames depend on
    // the ones before would have to render everything up to each sample, so
    // its opening second stands for it here (`scripts/build_gallery.sh`
    // renders the whole of every piece).
    let picks = if movie.meta().mode == psanim::Mode::Pure {
        psanim::sheet::spread(frames, 7)
    } else {
        (0..frames.min(24)).step_by(4).collect()
    };
    for k in picks {
        let f = movie.render_frame(k).map_err(|e| format!("{what}: {e}"))?;
        let first = &f.premultiplied[..4];
        any_ink |= f
            .premultiplied
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p != first);
    }
    // `check`'s note on a misspelt parameter: none of these has one (#793).
    if let Some(n) = movie.param_notes().first() {
        return Err(format!("{what}: {n}"));
    }
    // Nor an option a library word does not know (#840).
    if let Some(w) = movie.option_warnings(source).first() {
        return Err(format!("{what}: {w}"));
    }
    // Nor type set smaller than it asks for (#756).
    if let Some(n) = movie.size_notes().first() {
        return Err(format!("{what}: {n}"));
    }
    if !any_ink {
        return Err(format!("{what}: every sampled frame is one flat colour"));
    }
    Ok(())
}

#[test]
fn every_postscript_fence_in_the_docs_runs() {
    let root = root();
    let mut md = Vec::new();
    files_under(&root.join("skills"), "md", &mut md);
    files_under(&root.join("docs"), "md", &mut md);
    md.push(root.join("README.md"));
    let mut failures = Vec::new();
    let mut count = 0;
    for path in md.iter().filter(|p| p.exists()) {
        let text = std::fs::read_to_string(path).unwrap();
        for (line, body) in fences(&text) {
            count += 1;
            let source = if body.trim_start().starts_with("%!PS") {
                body
            } else {
                // A scene body may use any library: the chapters say which.
                let libs: String = psanim::LIBRARIES
                    .iter()
                    .map(|l| format!("/{} use ", l.0))
                    .collect();
                format!(
                    "<< /Size [640 360] /Duration 4 /FPS 30 /Background [0.05 0.06 0.09] >> animation\n{libs}\n/scene {{\n{body}\n}} def\n"
                )
            };
            let what = format!("{}:{line}", path.strip_prefix(&root).unwrap().display());
            // A fence may name a recording beside its file; it still reads
            // no other file.
            let run = recordings(&what, &source, path.parent().unwrap())
                .and_then(|signals| exercise(&what, &source, None, signals));
            if let Err(e) = run {
                failures.push(e);
            }
        }
    }
    assert!(
        count >= 10,
        "only {count} fences found: is the skill where this test looks?"
    );
    assert!(
        failures.is_empty(),
        "{} of {count} documentation examples fail:\n\n{}",
        failures.len(),
        failures.join("\n\n")
    );
}

#[test]
fn every_example_and_gallery_piece_loads_and_renders() {
    let root = root();
    let mut ps = Vec::new();
    files_under(&root.join("examples"), "ps", &mut ps);
    files_under(&root.join("gallery"), "ps", &mut ps);
    files_under(&root.join("skills"), "ps", &mut ps);
    assert!(!ps.is_empty());
    let mut failures = Vec::new();
    for path in &ps {
        let source = String::from_utf8_lossy(&std::fs::read(path).unwrap()).into_owned();
        let what = path.strip_prefix(&root).unwrap().display().to_string();
        // A piece that reads host data names its recording beside it, as
        // `% Signals: day.csv`; the gallery scripts pass it, and so does this.
        let dir = path.parent().unwrap();
        let run = recordings(&what, &source, dir)
            .and_then(|signals| exercise(&what, &source, Some(dir), signals));
        if let Err(e) = run {
            failures.push(e);
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} programs fail:\n\n{}",
        failures.len(),
        ps.len(),
        failures.join("\n\n")
    );
}

/// The widgets (`widgets/*.ps`, and the macOS host's own) leave nothing on
/// the stack in setup, in the panel and in the menu bar (`/Compact 1`), with
/// their recording and without one, as a live host loads them (#447). The
/// visualizers are held to it by `visualizers.rs`.
#[test]
fn every_widget_leaves_a_balanced_setup() {
    let root = root();
    for folder in ["widgets", "hosts/macos/widgets"] {
        let dir = root.join(folder);
        let widgets: Vec<PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "ps"))
            .collect();
        assert!(!widgets.is_empty(), "no widgets in {folder}");
        for path in widgets {
            let what = path.strip_prefix(&root).unwrap().display().to_string();
            let source = std::fs::read_to_string(&path).unwrap();
            let recorded = recordings(&what, &source, &dir).unwrap();
            for signals in [recorded, psanim::Signals::default()] {
                for compact in [0.0, 1.0] {
                    let mut options = Options {
                        scale: Scale::Width(160),
                        signals: signals.clone(),
                        base_dir: Some(dir.clone()),
                        ..Options::default()
                    };
                    let param = psanim::Param::Number(compact);
                    options.params.insert("Compact".into(), param);
                    let mut movie = Movie::load(&source, &options)
                        .unwrap_or_else(|e| panic!("{what}, /Compact {compact}: {e}"));
                    movie.set_option_check(true);
                    movie
                        .render_frame(0)
                        .unwrap_or_else(|e| panic!("{what}: {e}"));
                    assert_eq!(movie.option_warnings(&source), [""; 0], "{what}");
                    assert_eq!(
                        movie.setup_warnings(),
                        Vec::<String>::new(),
                        "{what}, /Compact {compact}"
                    );
                }
            }
        }
    }
}

/// The audio chapter's films are to music: each names the chapter's song,
/// and draws other pictures with it than in silence. (Every one of them
/// runs without it, so `exercise` alone would not miss a lost beat.)
#[test]
fn the_audio_chapters_films_hear_its_song() {
    let dir = root().join("skills/psanim/references");
    let text = std::fs::read_to_string(dir.join("audio.md")).unwrap();
    let films = fences(&text);
    assert!(films.len() >= 4, "only {} films", films.len());
    // The chapter's map of a song is a file of the skill's.
    let map = std::fs::read_to_string(dir.join("../examples/song-map.ps")).unwrap();
    let heard = recordings("map", "% Signals: example-song.csv", &dir).unwrap();
    let map_with = |signals| exercise("song-map.ps", &map, None, signals);
    map_with(heard).unwrap();
    map_with(psanim::Signals::default()).unwrap();
    for (line, source) in films {
        let what = format!("audio.md:{line}");
        let song = recordings(&what, &source, &dir).unwrap();
        assert!(
            song.events.get("audio.beat").is_some_and(|b| b.len() == 20),
            "{what}: no `% Signals: example-song.csv` line"
        );
        let frames = |signals: psanim::Signals| -> Vec<Vec<u8>> {
            let options = Options {
                scale: Scale::Width(160),
                signals,
                ..Options::default()
            };
            let mut movie = Movie::load(&source, &options).unwrap();
            let picks = psanim::sheet::spread(movie.meta().frames, 7);
            let mut draw = |k| movie.render_frame(k).unwrap().premultiplied.to_vec();
            picks.into_iter().map(&mut draw).collect()
        };
        assert!(
            frames(song) != frames(psanim::Signals::default()),
            "{what}: the same film with the song and without it"
        );
    }
}
