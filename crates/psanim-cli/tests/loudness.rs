//! A film's loudness, its soundtrack's level and credit (#195): `render
//! --loudness`, `--audio-gain`, the `--audio-*` credit flags, the
//! loudness `render --json` measures, and `info --audio`. The tests make
//! their own sounds (D7).

use std::path::{Path, PathBuf};
use std::process::Command;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
}

fn have_audio_tools() -> bool {
    let ok = |tool: &str| {
        Command::new(tool)
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !ok("ffmpeg") || !ok("ffprobe") {
        return false;
    }
    let encoders = Command::new("ffmpeg")
        .args(["-hide_banner", "-encoders"])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    encoders.contains(" aac ") && encoders.contains("libopus")
}

/// Run `psanim` with `--json`: its status, its JSON and its stderr.
fn run(args: &[&std::ffi::OsStr]) -> (i32, serde_json::Value, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(args)
        .arg("--json")
        // `--audio`'s analyses (#192) are kept here, not in the user's cache.
        .env(
            "PSANIM_CACHE_DIR",
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("cache"),
        )
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(!stderr.contains("panicked"), "{stderr}");
    let value = serde_json::from_str(stdout.lines().last().unwrap_or(""))
        .unwrap_or_else(|e| panic!("{e}: {stdout}\n{stderr}"));
    (out.status.code().unwrap_or(-1), value, stderr)
}

fn movie(name: &str) -> PathBuf {
    let ps = dir().join(format!("{name}.ps"));
    std::fs::write(
        &ps,
        "<< /Size [64 48] /Duration 6 /FPS 10 >> animation\n\
         /scene { 0.5 setgray 0 0 64 48 rectfill } def\n",
    )
    .unwrap();
    ps
}

/// A mono 48 kHz 16-bit WAV of a 440 Hz sine at `amplitude` (of full
/// scale), `seconds` long.
fn tone_wav(path: &Path, amplitude: f64, seconds: f64) {
    let rate = 48_000u32;
    let n = (seconds * f64::from(rate)).round() as u32;
    let mut b = Vec::with_capacity(44 + 2 * n as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + 2 * n).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(2 * rate).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(2 * n).to_le_bytes());
    for i in 0..n {
        let t = f64::from(i) / f64::from(rate);
        let v = amplitude * 32767.0 * (2.0 * std::f64::consts::PI * 440.0 * t).sin();
        b.extend_from_slice(&(v.round() as i16).to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// The integrated loudness of a file's sound, by ffmpeg's ebur128.
fn lufs(file: &Path) -> f64 {
    let out = Command::new("ffmpeg")
        .args(["-hide_banner", "-nostats", "-i"])
        .arg(file)
        .args(["-vn", "-af", "ebur128=framelog=verbose", "-f", "null", "-"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    let summary = said.rsplit("Summary:").next().unwrap();
    summary
        .lines()
        .find_map(|l| l.trim().strip_prefix("I:"))
        .and_then(|r| r.split_whitespace().next())
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("no loudness in {said}"))
}

fn format_tags(file: &Path) -> serde_json::Value {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries", "format_tags", "-of", "json"])
        .arg(file)
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    // Matroska upper-cases its tag names.
    let mut tags = serde_json::Map::new();
    if let Some(m) = v["format"]["tags"].as_object() {
        for (k, v) in m {
            tags.insert(k.to_ascii_lowercase(), v.clone());
        }
    }
    serde_json::Value::Object(tags)
}

/// How far from the target a normalized film may measure: loudnorm's
/// own result is within half an LU (`loudness::TOLERANCE`), and the AAC
/// and Opus encoders move it a little more (measured: 0.3 LU at most on
/// ffmpeg 9.0.2).
const SLACK: f64 = 1.0;

#[test]
fn loudness_brings_a_quiet_and_a_loud_soundtrack_to_one_level() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let ps = movie("loudness");
    let quiet = dir().join("tone_quiet.wav");
    let loud = dir().join("tone_loud.wav");
    tone_wav(&quiet, 0.02, 6.0);
    tone_wav(&loud, 0.7, 6.0);
    let mut levels = Vec::new();
    for (track, ext) in [(&quiet, "mp4"), (&loud, "mp4"), (&quiet, "webm")] {
        let out = dir().join(format!(
            "loudness_{}.{ext}",
            track.file_stem().unwrap().to_string_lossy()
        ));
        let (code, r, _) = run(&[
            "render".as_ref(),
            ps.as_os_str(),
            "--audio".as_ref(),
            track.as_os_str(),
            "--loudness".as_ref(),
            "-16".as_ref(),
            "-o".as_ref(),
            out.as_os_str(),
        ]);
        assert_eq!(code, 0, "{r}");
        let l = &r["loudness"];
        assert_eq!(l["target_lufs"], -16.0, "{r}");
        let said = l["integrated_lufs"].as_f64().unwrap();
        let measured = lufs(&out);
        // What --json says is what the file measures.
        assert!((said - measured).abs() < 0.11, "{said} vs {measured}");
        assert!((measured + 16.0).abs() < SLACK, "{ext}: {measured} LUFS");
        assert!(l["true_peak_dbtp"].as_f64().unwrap() < 0.0, "{r}");
        // A plain tone fits under the peak: the level alone moved.
        assert_eq!(l["mode"], "linear", "{r}");
        assert!(l["before"]["integrated_lufs"].as_f64().is_some(), "{r}");
        levels.push(measured);
    }
    // Some 31 dB apart before, within the slack after.
    assert!((levels[0] - levels[1]).abs() < SLACK, "{levels:?}");
}

#[test]
fn audio_gain_sets_the_soundtrack_level_and_json_measures_it() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let ps = movie("gain");
    let track = dir().join("tone_gain.wav");
    tone_wav(&track, 0.25, 6.0);
    let render = |name: &str, extra: &[&str]| {
        let out = dir().join(name);
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "render".as_ref(),
            ps.as_os_str(),
            "--audio".as_ref(),
            track.as_os_str(),
            "-o".as_ref(),
            out.as_os_str(),
        ];
        args.extend(extra.iter().map(std::ffi::OsStr::new));
        let (code, r, _) = run(&args);
        assert_eq!(code, 0, "{r}");
        r
    };
    // No flags: the film's loudness is measured all the same, nothing set.
    let plain = render("gain_plain.mp4", &[]);
    assert!(plain["loudness"]["target_lufs"].is_null(), "{plain}");
    assert!(plain["loudness"]["mode"].is_null(), "{plain}");
    let down = render("gain_down.mp4", &["--audio-gain", "-6"]);
    assert_eq!(down["audio"]["gain_db"], -6.0);
    // The mono file goes out as stereo through the mix, the plain render
    // muxes it as mono; the measure counts a mono track as the same sound
    // on both sides (dual mono), so the two compare and the step is -6.
    let step = down["loudness"]["integrated_lufs"].as_f64().unwrap()
        - plain["loudness"]["integrated_lufs"].as_f64().unwrap();
    assert!((step + 6.0).abs() < 0.3, "{step}");
}

#[test]
fn bad_loudness_and_level_flags_are_usage_errors() {
    let ps = movie("loudness_flags");
    let track = dir().join("tone_flags.wav");
    tone_wav(&track, 0.1, 1.0);
    let out = dir().join("loudness_flags.mp4");
    for args in [
        &["--loudness", "0"][..],
        &["--loudness", "-90"][..],
        &["--loudness", "loud"][..],
        &["--audio-gain", "-6"][..],
        &["--audio-licence", "CC0 1.0"][..],
        &["--audio", "TRACK", "--audio-gain", "NaN"][..],
        &["--audio", "TRACK", "--audio-gain", "80"][..],
    ] {
        let mut a: Vec<&std::ffi::OsStr> = vec!["render".as_ref(), ps.as_os_str()];
        for w in args {
            a.push(if *w == "TRACK" {
                track.as_os_str()
            } else {
                w.as_ref()
            });
        }
        a.extend([std::ffi::OsStr::new("-o"), out.as_os_str()]);
        let (code, r, _) = run(&a);
        assert_eq!(code, 2, "{args:?}: {r}");
        assert_eq!(r["error"]["kind"], "usage", "{args:?}: {r}");
    }
}

#[test]
fn the_credit_goes_into_every_container_with_sound_and_info_prints_it() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let ps = movie("credit");
    // A soundtrack with its own tags: a title, an artist and a licence.
    let wav = dir().join("tone_credit.wav");
    tone_wav(&wav, 0.1, 6.0);
    let tagged = dir().join("tone_credit.mka");
    let made = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-i"])
        .arg(&wav)
        .args(["-c:a", "pcm_s16le"])
        .args([
            "-metadata",
            "title=Their Title",
            "-metadata",
            "artist=Someone",
        ])
        .args(["-metadata", "license=CC BY 4.0"])
        .arg(&tagged)
        .status()
        .unwrap();
    assert!(made.success());
    for (name, format) in [
        ("credit.mp4", None),
        ("credit.webm", None),
        ("credit.mov", Some("prores")),
        ("credit.mkv", Some("ffv1")),
        // Through the mix: --audio-gain.
        ("credit_mixed.mp4", None),
    ] {
        let out = dir().join(name);
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "render".as_ref(),
            ps.as_os_str(),
            "--audio".as_ref(),
            tagged.as_os_str(),
            // The flag wins over the file's own title.
            "--audio-title".as_ref(),
            "Fresh".as_ref(),
            "--audio-source".as_ref(),
            "https://example.org/fresh".as_ref(),
            "-o".as_ref(),
            out.as_os_str(),
        ];
        if let Some(f) = format {
            args.extend([std::ffi::OsStr::new("--format"), std::ffi::OsStr::new(f)]);
        }
        if name.contains("mixed") {
            args.extend([
                std::ffi::OsStr::new("--audio-gain"),
                std::ffi::OsStr::new("-3"),
            ]);
        }
        let (code, r, _) = run(&args);
        assert_eq!(code, 0, "{name}: {r}");
        assert_eq!(r["audio"]["credit"]["title"], "Fresh", "{r}");
        assert_eq!(r["audio"]["credit"]["licence"], "CC BY 4.0", "{r}");
        let tags = format_tags(&out);
        assert_eq!(tags["soundtrack_title"], "Fresh", "{name}: {tags}");
        assert_eq!(tags["soundtrack_artist"], "Someone", "{name}: {tags}");
        assert_eq!(tags["soundtrack_licence"], "CC BY 4.0", "{name}: {tags}");
        assert_eq!(
            tags["soundtrack_source"], "https://example.org/fresh",
            "{name}: {tags}"
        );
        assert!(
            tags["comment"].as_str().unwrap().contains("CC BY 4.0"),
            "{name}: {tags}"
        );
    }
    // `info --audio` prints the same credit.
    let (code, r, _) = run(&[
        "info".as_ref(),
        ps.as_os_str(),
        "--audio".as_ref(),
        tagged.as_os_str(),
        "--audio-licence".as_ref(),
        "CC0 1.0".as_ref(),
    ]);
    assert_eq!(code, 0, "{r}");
    let c = &r["soundtrack"]["credit"];
    assert_eq!(
        (&c["title"], &c["artist"], &c["licence"]),
        (
            &serde_json::json!("Their Title"),
            &serde_json::json!("Someone"),
            &serde_json::json!("CC0 1.0")
        ),
        "{r}"
    );
    let text = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(["info".as_ref(), ps.as_os_str(), "--audio".as_ref()])
        .arg(&tagged)
        .env("PSANIM_CACHE_DIR", dir().join("cache"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&text.stdout);
    assert!(
        text.contains("credit      \u{201c}Their Title\u{201d} by Someone, licence CC BY 4.0"),
        "{text}"
    );
}

/// `info --audio` describes the movie the other commands load with that
/// sound (#723): setup may read it. A sound that cannot be analysed is a
/// warning here, for the credit does not need it.
#[test]
fn info_describes_the_movie_with_its_soundtrack() {
    let ps = dir().join("info-audio.ps");
    std::fs::write(
        &ps,
        "<< /Size [64 48] /Duration /audio.level 0.5 signalat 0.5 gt { 3 } { 1 } ifelse /FPS 10 >>
animation /scene { } def",
    )
    .unwrap();
    let wav = dir().join("info-audio.wav");
    tone_wav(&wav, 0.5, 1.0);
    let broken = dir().join("info-audio-broken.wav");
    std::fs::write(&broken, b"RIFF\0\0\0\0WAVEfmt ").unwrap();
    let info = |more: &[&std::ffi::OsStr]| {
        let mut args = vec!["info".as_ref(), ps.as_os_str()];
        args.extend(more);
        run(&args)
    };
    let audio = std::ffi::OsStr::new("--audio");
    let (code, r, _) = info(&[]);
    assert_eq!((code, r["movie"]["frames"].as_u64()), (0, Some(10)), "{r}");
    let (code, r, err) = info(&[audio, wav.as_os_str()]);
    assert_eq!((code, r["movie"]["frames"].as_u64()), (0, Some(30)), "{r}");
    assert!(!err.contains("warning"), "{err}");
    let late = "--audio-offset=2".as_ref();
    let (code, r, _) = info(&[audio, wav.as_os_str(), late]);
    assert_eq!((code, r["movie"]["frames"].as_u64()), (0, Some(10)), "{r}");
    let (code, r, err) = info(&[audio, broken.as_os_str()]);
    assert_eq!((code, r["movie"]["frames"].as_u64()), (0, Some(10)), "{r}");
    assert!(r["soundtrack"].is_object(), "{r}");
    assert!(
        err.contains("no data chunk") && err.contains("without its sound"),
        "{err}"
    );
    let (code, r, _) = info(&[late]);
    assert_eq!(code, 2, "--audio-offset needs --audio: {r}");
}

/// A mono 48 kHz 16-bit WAV, `seconds` long, with a 10 ms 1 kHz click at
/// the start of every second.
fn click_wav(path: &Path, seconds: f64) {
    let rate = 48_000u32;
    let n = (seconds * f64::from(rate)).round() as u32;
    let mut b = Vec::with_capacity(44 + 2 * n as usize);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + 2 * n).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(2 * rate).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(2 * n).to_le_bytes());
    for i in 0..n {
        let in_second = i % rate;
        let v = if in_second < rate / 100 {
            let t = f64::from(in_second) / f64::from(rate);
            (20_000.0 * (2.0 * std::f64::consts::PI * 1000.0 * t).sin()) as i16
        } else {
            0
        };
        b.extend_from_slice(&v.to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

/// The times, in seconds, at which the file's sound goes from silence to
/// a click, and how long the sound is.
fn clicks(file: &Path) -> (Vec<f64>, f64) {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-map", "0:a", "-ac", "1", "-ar", "48000", "-f", "s16le", "-",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let samples = out.stdout.as_chunks::<2>().0;
    let mut onsets = Vec::new();
    let mut last: Option<usize> = None;
    for (i, s) in samples.iter().enumerate() {
        if i16::from_le_bytes(*s).unsigned_abs() > 3000 {
            if last.is_none_or(|l| i - l > 24_000) {
                onsets.push(i as f64 / 48_000.0);
            }
            last = Some(i);
        }
    }
    (onsets, samples.len() as f64 / 48_000.0)
}

/// Normalizing moves no sound against the frames: the clicks of a track
/// that clicks every second land where they land without --loudness, for
/// the whole film and for spans of it, the short ones included (shorter
/// than loudnorm's 3 s window, and than the 0.4 s a loudness is measured
/// over).
#[test]
fn loudness_keeps_the_sound_in_sync() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let ps = movie("loudness_sync");
    let track = dir().join("clicks_sync.wav");
    click_wav(&track, 6.0);
    let frame = 0.1;
    for (name, span, want) in [
        (
            "sync_all.webm",
            &[][..],
            &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0][..],
        ),
        (
            "sync_part.webm",
            &["--from", "0.4", "--to", "2.5"][..],
            &[0.6, 1.6][..],
        ),
        (
            "sync_short.webm",
            &["--from", "0.9", "--to", "2.0"][..],
            &[0.1][..],
        ),
        (
            "sync_tiny.webm",
            &["--from", "0.9", "--to", "1.2"][..],
            &[0.1][..],
        ),
    ] {
        let out = dir().join(name);
        let mut args: Vec<&std::ffi::OsStr> = vec![
            "render".as_ref(),
            ps.as_os_str(),
            "--audio".as_ref(),
            track.as_os_str(),
            "--loudness".as_ref(),
            "-14".as_ref(),
            "-o".as_ref(),
            out.as_os_str(),
        ];
        args.extend(span.iter().map(std::ffi::OsStr::new));
        let (code, r, _) = run(&args);
        assert_eq!(code, 0, "{name}: {r}");
        let seconds = r["seconds_of_video"].as_f64().unwrap();
        let (got, length) = clicks(&out);
        assert!(
            (length - seconds).abs() < frame,
            "{name}: {length} s of sound for {seconds}"
        );
        assert_eq!(got.len(), want.len(), "{name}: clicks at {got:?}: {r}");
        for (g, w) in got.iter().zip(want) {
            assert!((g - w).abs() < 0.01, "{name}: a click at {g}, not {w}");
        }
    }
}

/// A film with nothing to measure is left as it is, and that is what is
/// said: not that its peaks leave no room (#818).
#[test]
fn a_film_with_no_loudness_says_so() {
    if !have_audio_tools() {
        eprintln!("skipped: needs ffmpeg and ffprobe with aac and libopus");
        return;
    }
    let silent = dir().join("silent.wav");
    tone_wav(&silent, 0.0, 6.0);
    let short = dir().join("short_tone.ps");
    std::fs::write(
        &short,
        "<< /Size [64 48] /Duration 0.3 /FPS 10 /Cues [[0 /tone]] >> animation /scene {} def\n",
    )
    .unwrap();
    let ps = movie("silent_song");
    let out = dir().join("no_loudness.mkv");
    let film = ["--loudness", "-14", "--format", "ffv1", "-o"];
    let run = |more: &[&Path]| {
        let mut args = vec![std::ffi::OsStr::new("render")];
        args.extend(more.iter().map(|a| a.as_os_str()));
        args.extend(film.iter().map(std::ffi::OsStr::new));
        args.push(out.as_os_str());
        run(&args)
    };
    for more in [
        vec![short.as_path()],
        vec![&ps, Path::new("--audio"), &silent],
    ] {
        let (code, r, said) = run(&more);
        assert_eq!(code, 0, "{r}\n{said}");
        assert!(said.contains("is left as it is: silent"), "{said}");
        assert!(!said.contains("no more room"), "{said}");
    }
}
