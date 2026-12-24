//! `psanim analyze` and `--audio` (#192), run as a user would, on the audio
//! contract's fixture (`docs/audio.md`, "The fixture"): the sounds are
//! made here, never committed (decision D7 of #189).

#[path = "../../psanim/tests/audio_fixture/mod.rs"]
mod audio_fixture;

use std::path::{Path, PathBuf};
use std::process::Command;

use audio_fixture as fx;
use psanim::{Signals, audio};

/// A folder of the test's own, empty.
fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("analyze")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Run `psanim` with `args`, the analysis cache in `cache`: exit status,
/// stdout, stderr.
fn run(cache: &Path, args: &[&std::ffi::OsStr]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_psanim"))
        .args(args)
        .env("PSANIM_CACHE_DIR", cache)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(!stderr.contains("panicked"), "{stderr}");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr,
    )
}

fn os(s: &str) -> &std::ffi::OsStr {
    s.as_ref()
}

/// Analyse `samples` (written as a 16-bit WAV file) with `extra` options;
/// the CSV's text.
fn analyze(d: &Path, name: &str, samples: &[f32], extra: &[&str]) -> String {
    analyze_at(d, name, samples, fx::RATE, extra)
}

/// [`analyze`], the sound at `rate`.
fn analyze_at(d: &Path, name: &str, samples: &[f32], rate: u32, extra: &[&str]) -> String {
    let wav = d.join(format!("{name}.wav"));
    std::fs::write(&wav, fx::wav(samples, rate)).unwrap();
    let csv = d.join(format!("{name}.csv"));
    let mut args = vec![os("analyze"), wav.as_os_str(), os("-o"), csv.as_os_str()];
    args.extend(extra.iter().map(|a| os(a)));
    let (code, out, err) = run(&d.join("cache"), &args);
    assert_eq!(code, 0, "{out}{err}");
    std::fs::read_to_string(csv).unwrap()
}

fn onsets(s: &Signals) -> Vec<f64> {
    // Every event's time: walk back from the end.
    let (mut t, mut out) = (1e6, Vec::new());
    while let (Some(ago), n) = s.last_event("audio.onset", t) {
        if n == 0 {
            break;
        }
        let at = t - ago;
        out.push(at);
        t = at - 1e-9;
    }
    out.reverse();
    out
}

fn bands(s: &Signals, t: f64, n: usize) -> Vec<f64> {
    (0..n)
        .map(|k| s.value(&format!("audio.band.{k}"), t).unwrap())
        .collect()
}

/// The fixture's clicks: one onset per click within one hop (10 ms), no
/// other; the file agrees with the reference producer's to within the
/// rounding of the CSV and the 16-bit file.
#[test]
fn the_click_lands_its_onsets_within_one_hop_and_agrees_with_the_reference() {
    let d = dir("clicks");
    let sound = fx::clicks(fx::RATE);
    let text = analyze(&d, "clicks", &sound, &[]);
    let s = Signals::from_csv(&text).unwrap();
    let got = onsets(&s);
    let want = fx::click_times();
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (g, w) in got.iter().zip(&want) {
        assert!((g - w).abs() <= 0.01 + 1e-9, "onset {g} for a click at {w}");
    }
    assert_eq!(s.value(audio::BANDS, 0.0), Some(16.0));
    // The reference producer, on the samples as the file holds them.
    let reference = fx::analyze(&fx::quantized(&sound), fx::RATE, 16, fx::Window::Hann, 4096);
    assert_eq!(reference.onsets, got);
    let r = Signals::from_csv(&reference.csv()).unwrap();
    for row in &reference.rows {
        let mine = s.value(audio::LEVEL, row.t).unwrap();
        assert!((mine - r.value(audio::LEVEL, row.t).unwrap()).abs() <= 0.0002);
        for (a, b) in bands(&s, row.t, 16).iter().zip(bands(&r, row.t, 16)) {
            assert!((a - b).abs() <= 0.0002, "{a} {b} at {}", row.t);
        }
    }
}

/// At 44.1 kHz and at 22.05 kHz, whose 10 ms is no whole number of
/// samples (frames of 220, as the live producers cut them), the click's
/// onsets still land within a hop and a tone in its band.
#[test]
fn other_sample_rates_keep_the_onsets_and_the_bands() {
    let d = dir("rates");
    for rate in [44_100, 22_050] {
        let text = analyze_at(&d, &format!("clicks{rate}"), &fx::clicks(rate), rate, &[]);
        assert!(
            text.lines()
                .next()
                .unwrap()
                .contains(&format!("sample_rate={rate} "))
        );
        let got = onsets(&Signals::from_csv(&text).unwrap());
        let want = fx::click_times();
        assert_eq!(got.len(), want.len(), "{rate}: {got:?}");
        for (g, w) in got.iter().zip(&want) {
            assert!(
                (g - w).abs() <= 0.01 + 1e-9,
                "{rate}: onset {g} for a click at {w}"
            );
        }
        let tone = fx::tone(rate, 1000.0, fx::AMPLITUDE, 1.0);
        let s =
            Signals::from_csv(&analyze_at(&d, &format!("tone{rate}"), &tone, rate, &[])).unwrap();
        let b = bands(&s, 0.5, 16);
        let loudest = (0..16).max_by(|&i, &j| b[i].total_cmp(&b[j])).unwrap();
        assert_eq!(Some(loudest), audio::band_of(1000.0, 16), "{rate}: {b:?}");
    }
}

/// The notes: one onset per note within the contract's 20 ms, none other.
#[test]
fn every_sustained_note_is_an_onset() {
    let d = dir("notes");
    let s = Signals::from_csv(&analyze(&d, "notes", &fx::notes(fx::RATE), &[])).unwrap();
    let got = onsets(&s);
    let want = fx::note_times();
    assert_eq!(got.len(), want.len(), "{got:?}");
    for (g, w) in got.iter().zip(&want) {
        assert!(
            (g - w).abs() <= fx::ONSET_TOLERANCE,
            "onset {g} for a note at {w}"
        );
    }
}

/// A steady 1 kHz tone peaks in the band that holds 1 kHz, at the scale's
/// value; silence is exactly 0 with no onset.
#[test]
fn a_tone_peaks_in_its_band_and_silence_reads_zero() {
    let d = dir("tone");
    let tone = fx::tone(fx::RATE, 1000.0, fx::AMPLITUDE, 2.0);
    let s = Signals::from_csv(&analyze(&d, "tone", &tone, &[])).unwrap();
    let k = audio::band_of(1000.0, 16).unwrap();
    let want = audio::scale(fx::AMPLITUDE);
    for t in [0.5, 1.0, 1.5] {
        let b = bands(&s, t, 16);
        let loudest = (0..16).max_by(|&i, &j| b[i].total_cmp(&b[j])).unwrap();
        assert_eq!(loudest, k, "{b:?}");
        assert!((b[k] - want).abs() <= fx::BAND_TOLERANCE, "{}", b[k]);
        let level = s.value(audio::LEVEL, t).unwrap();
        assert!((level - want).abs() <= fx::LEVEL_TOLERANCE, "{level}");
    }
    let s = Signals::from_csv(&analyze(&d, "quiet", &vec![0.0; 48_000], &[])).unwrap();
    for t in [0.0, 0.5, 1.0] {
        assert_eq!(s.value(audio::LEVEL, t), Some(0.0));
        assert!(bands(&s, t, 16).iter().all(|&b| b == 0.0));
    }
    assert!(onsets(&s).is_empty());
}

/// The sweep: the loudest band is the sweep's or a neighbour's at every
/// row, and never goes back.
#[test]
fn the_sweep_crosses_the_bands_in_order() {
    let d = dir("sweep");
    let text = analyze(&d, "sweep", &fx::sweep(fx::RATE), &[]);
    let s = Signals::from_csv(&text).unwrap();
    let mut last = 0;
    let mut dwell = [0usize; 16];
    for r in 5..1595 {
        let t = r as f64 / 100.0;
        let b = bands(&s, t, 16);
        let loudest = (0..16).max_by(|&i, &j| b[i].total_cmp(&b[j])).unwrap();
        let want = audio::band_of(fx::sweep_hz(t), 16).unwrap();
        assert!(loudest.abs_diff(want) <= 1, "{loudest} at {t}, want {want}");
        assert!(loudest >= last, "went back to {loudest} at {t}");
        last = loudest;
        dwell[loudest] += 1;
    }
    // Each band the loudest for a second (100 rows), within 25%; the first
    // and the last lose the rows left out at the ends.
    for (k, &n) in dwell.iter().enumerate() {
        let want = if k == 0 || k == 15 { 95.0 } else { 100.0 };
        assert!(
            (n as f64 - want).abs() <= want * fx::SWEEP_DWELL_TOLERANCE,
            "band {k} the loudest for {n} rows: {dwell:?}"
        );
    }
}

/// The same file gives the same bytes on every run; the header says what
/// made it.
#[test]
fn the_output_is_the_same_bytes_every_run_and_says_what_made_it() {
    let d = dir("same");
    let sound = fx::clicks(fx::RATE);
    let a = analyze(&d, "a", &sound, &[]);
    let b = analyze(&d, "b", &sound, &[]);
    assert_eq!(a, b);
    let header = a.lines().next().unwrap();
    assert!(header.starts_with("# psanim analyze 1: bands=16 rate=100 sha256="));
    assert!(header.ends_with("sample_rate=48000 channels=1 samples=396000 decoder=wav"));
    // Other options: other columns, other rows; an onset between two rows
    // has a row of its own.
    let c = analyze(&d, "c", &sound, &["--bands", "32", "--rate", "30"]);
    assert!(c.starts_with("# psanim analyze 1: bands=32 rate=30 "));
    let s = Signals::from_csv(&c).unwrap();
    assert_eq!(s.value(audio::BANDS, 0.0), Some(32.0));
    assert!(s.value("audio.band.31", 1.0).is_some());
    assert_eq!(onsets(&s).len(), fx::CLICKS);
    assert!(c.contains("\n0.033333,"), "rows every 1/30 s");
    assert!(
        c.contains("\n0.25,,,"),
        "the first click's onset on a row of its own"
    );
}

#[test]
fn bad_options_are_usage_errors() {
    let d = dir("usage");
    let wav = d.join("x.wav");
    std::fs::write(&wav, fx::wav(&[0.0; 4800], fx::RATE)).unwrap();
    let cache = d.join("cache");
    // The sound file by another name: through `..`, and (on Unix) a link
    // to it.
    let alias = d.join("sub").join("..").join("x.wav");
    std::fs::create_dir_all(d.join("sub")).unwrap();
    let aliases: Vec<PathBuf> = std::iter::once(alias).chain(link_to(&wav, &d)).collect();
    for a in &aliases {
        let (code, _, err) = run(
            &cache,
            &[os("analyze"), wav.as_os_str(), os("-o"), a.as_os_str()],
        );
        assert_eq!(code, 2, "{}: {err}", a.display());
        assert!(err.contains("write over"), "{err}");
    }
    for (args, says) in [
        (&["--bands", "0"][..], "--bands"),
        (&["--bands", "65"][..], "--bands"),
        (&["--rate", "0"][..], "--rate"),
        (&["--rate", "1001"][..], "--rate"),
        (&["-o", wav.to_str().unwrap()][..], "write over"),
    ] {
        let mut a = vec![os("analyze"), wav.as_os_str()];
        a.extend(args.iter().map(|x| os(x)));
        let (code, _, err) = run(&cache, &a);
        assert_eq!(code, 2, "{args:?}: {err}");
        assert!(err.contains(says), "{err}");
    }
    let (code, _, err) = run(&cache, &[os("analyze"), d.join("none.wav").as_os_str()]);
    assert_eq!(code, 2, "{err}");
    // A WAV file whose data chunk is empty: no audio.
    let empty = d.join("empty.wav");
    std::fs::write(&empty, fx::wav(&[], fx::RATE)).unwrap();
    let (code, _, err) = run(&cache, &[os("analyze"), empty.as_os_str()]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("no samples"), "{err}");
    // A WAV file with no data chunk.
    let broken = d.join("broken.wav");
    let bytes = fx::wav(&[0.5; 4800], fx::RATE);
    std::fs::write(&broken, &bytes[..36]).unwrap();
    let (code, _, err) = run(&cache, &[os("analyze"), broken.as_os_str()]);
    assert_eq!(code, 2);
    assert!(err.contains("no data chunk"), "{err}");
    // No -o: the sidecar beside the sound.
    let (code, out, err) = run(&cache, &[os("analyze"), wav.as_os_str(), os("--json")]);
    assert_eq!(code, 0, "{err}");
    let v: serde_json::Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(v["output"], d.join("x.csv").to_str().unwrap());
    assert_eq!(v["decoder"], "wav");
    assert!(d.join("x.csv").is_file());
}

/// A symbolic link to `file` in `dir`, where links are made (Unix).
fn link_to(file: &Path, dir: &Path) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        let link = dir.join("link.csv");
        std::os::unix::fs::symlink(file, &link).unwrap();
        Some(link)
    }
    #[cfg(not(unix))]
    {
        let _ = (file, dir);
        None
    }
}

/// What a movie reads at `at` with `args`: the onsets so far and the level.
fn read_at(cache: &Path, movie: &Path, at: &str, args: &[&std::ffi::OsStr]) -> (f64, f64, String) {
    let png = movie.with_extension("png");
    let mut a = vec![
        os("frame"),
        movie.as_os_str(),
        os("--at"),
        os(at),
        os("-o"),
        png.as_os_str(),
    ];
    a.extend_from_slice(args);
    let (code, out, err) = run(cache, &a);
    assert_eq!(code, 0, "{out}{err}");
    // What the frame printed comes on stderr, before the line it wrote.
    let nums: Vec<f64> = err.lines().filter_map(|l| l.trim().parse().ok()).collect();
    assert_eq!(nums.len(), 2, "{err}");
    (nums[0], nums[1], err)
}

#[test]
fn audio_loads_the_sidecar_or_the_cache_and_follows_the_offset() {
    let d = dir("cache");
    let cache = d.join("cache");
    let wav = d.join("clicks.wav");
    std::fs::write(&wav, fx::wav(&fx::clicks(fx::RATE), fx::RATE)).unwrap();
    let movie = d.join("m.ps");
    std::fs::write(
        &movie,
        "<< /Size [8 8] /Duration 8 /FPS 10 >> animation\n\
         /scene { /audio.onset eventcount = /audio.level hassignal { /audio.level signal } { -1 } ifelse = } def",
    )
    .unwrap();
    let audio = [os("--audio"), wav.as_os_str()];
    // Nothing beside it: analysed now, kept in the cache.
    let (n, level, err) = read_at(&cache, &movie, "1.1", &audio);
    assert_eq!(n, 2.0, "clicks at 0.25 and 0.75");
    assert!(level >= 0.0);
    assert!(err.contains("analysing"), "{err}");
    let kept: Vec<_> = std::fs::read_dir(cache.join("analysis")).unwrap().collect();
    assert_eq!(kept.len(), 1);
    // Again: from the cache, with nothing said.
    let (n2, _, err) = read_at(&cache, &movie, "1.1", &audio);
    assert_eq!(n2, 2.0);
    assert!(!err.contains("analysing"), "{err}");
    // The soundtrack starts 0.5 s in: so do its signals.
    let mut shifted = audio.to_vec();
    shifted.extend([os("--audio-offset"), os("0.5")]);
    assert_eq!(read_at(&cache, &movie, "1.1", &shifted).0, 1.0);
    // A current sidecar is read as it is: its numbers are the movie's.
    let (code, _, err) = run(&cache, &[os("analyze"), wav.as_os_str()]);
    assert_eq!(code, 0, "{err}");
    let side = d.join("clicks.csv");
    let text = std::fs::read_to_string(&side).unwrap();
    // Row 1.10's level, set to 0.5: proof the sidecar was read.
    let marked: String = text
        .lines()
        .map(|line| match line.strip_prefix("1.10,") {
            Some(rest) => format!("1.10,0.5000,{}\n", rest.split_once(',').unwrap().1),
            None => format!("{line}\n"),
        })
        .collect();
    std::fs::write(&side, &marked).unwrap();
    let (_, level, err) = read_at(&cache, &movie, "1.1", &audio);
    assert_eq!(level, 0.5);
    assert!(!err.contains("analysing"), "{err}");
    // A sidecar of another sound (its hash differs) is not read: the sound
    // is analysed again, and the user told.
    let other = marked.replacen("sha256=", "sha256=0", 1);
    std::fs::write(&side, other).unwrap();
    let (n, level, err) = read_at(&cache, &movie, "1.1", &audio);
    assert_eq!(n, 2.0);
    assert_ne!(level, 0.5);
    assert!(err.contains("another version"), "{err}");
    // --signals that give any audio.* win, a band past the first too:
    // nothing is analysed or read.
    let band1 = d.join("band1.csv");
    std::fs::write(&band1, "t,audio.band.1\n0,0.125\n").unwrap();
    let none = d.join("none-cache");
    let mut with = audio.to_vec();
    with.extend([os("--signals"), band1.as_os_str()]);
    let (_, level, _) = read_at(&none, &movie, "1.1", &with);
    assert_eq!(level, -1.0, "no audio.level: the analysis was not read");
    assert!(!none.exists());
    // A waveform bank alone counts too.
    let wave = d.join("wave.csv");
    std::fs::write(&wave, "t,audio.wave.l.3\n0,0.5\n").unwrap();
    let mut with = audio.to_vec();
    with.extend([os("--signals"), wave.as_os_str()]);
    assert_eq!(read_at(&none, &movie, "1.1", &with).1, -1.0);
    assert!(!none.exists());
    // --signals that give audio.* win: nothing is analysed or read.
    let given = d.join("given.csv");
    std::fs::write(&given, "t,audio.level\n0,0.25\n").unwrap();
    let empty = d.join("empty-cache");
    let mut with = audio.to_vec();
    with.extend([os("--signals"), given.as_os_str()]);
    let (n, level, _) = read_at(&empty, &movie, "1.1", &with);
    assert_eq!((n, level), (0.0, 0.25));
    assert!(!empty.exists());
    // Without --audio the movie hears nothing; --audio-offset alone is an error.
    assert_eq!(read_at(&cache, &movie, "1.1", &[]).1, -1.0);
    let (code, _, err) = run(
        &cache,
        &[
            os("frame"),
            movie.as_os_str(),
            os("--audio-offset"),
            os("1"),
        ],
    );
    assert_eq!(code, 2);
    assert!(err.contains("needs --audio"), "{err}");
}

/// A soundtrack that starts late or ends early is silent where it does
/// not play: the movie does not read its first or last row held.
#[test]
fn audio_is_silent_before_and_after_the_soundtrack() {
    let d = dir("silence");
    let cache = d.join("cache");
    let wav = d.join("tone.wav");
    std::fs::write(
        &wav,
        fx::wav(&fx::tone(fx::RATE, 1000.0, fx::AMPLITUDE, 2.0), fx::RATE),
    )
    .unwrap();
    let movie = d.join("m.ps");
    std::fs::write(
        &movie,
        "<< /Size [8 8] /Duration 5 /FPS 10 >> animation\n\
         /scene { 0 = /audio.level signal = } def",
    )
    .unwrap();
    let args = [
        os("--audio"),
        wav.as_os_str(),
        os("--audio-offset"),
        os("1"),
    ];
    let want = audio::scale(fx::AMPLITUDE);
    for (at, playing) in [("0.5", false), ("2", true), ("3.5", false)] {
        let level = read_at(&cache, &movie, at, &args).1;
        if playing {
            assert!((level - want).abs() <= fx::LEVEL_TOLERANCE, "{at}: {level}");
        } else {
            assert_eq!(level, 0.0, "{at}");
        }
    }
}

/// A file only ffmpeg reads is decoded at its own rate: a FLAC of the
/// click (lossless) gives the WAV's numbers.
#[test]
fn ffmpeg_decodes_other_files_to_the_same_numbers() {
    let have = |t: &str| {
        Command::new(t)
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !have("ffmpeg") || !have("ffprobe") {
        eprintln!("skipped: needs ffmpeg and ffprobe");
        return;
    }
    let d = dir("ffmpeg");
    let wav_text = analyze(&d, "clicks", &fx::clicks(fx::RATE), &[]);
    let flac = d.join("clicks.flac");
    let ok = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(d.join("clicks.wav"))
        .arg(&flac)
        .status()
        .unwrap();
    assert!(ok.success());
    let out = d.join("flac.csv");
    let (code, _, err) = run(
        &d.join("cache"),
        &[os("analyze"), flac.as_os_str(), os("-o"), out.as_os_str()],
    );
    assert_eq!(code, 0, "{err}");
    let flac_text = std::fs::read_to_string(out).unwrap();
    assert!(
        flac_text
            .lines()
            .next()
            .unwrap()
            .ends_with("decoder=ffmpeg")
    );
    let body = |t: &str| t.split_once('\n').unwrap().1.to_string();
    assert_eq!(body(&flac_text), body(&wav_text));

    // An MPEG-TS lists its stream twice in ffprobe's output, once under
    // its program: still one sound, of the stream's own rate.
    let ts = d.join("clicks.ts");
    let ok = Command::new("ffmpeg")
        .args(["-hide_banner", "-loglevel", "error", "-y", "-i"])
        .arg(d.join("clicks.wav"))
        .args(["-c:a", "aac"])
        .arg(&ts)
        .status()
        .unwrap();
    assert!(ok.success());
    let out = d.join("ts.csv");
    let (code, _, err) = run(
        &d.join("cache"),
        &[os("analyze"), ts.as_os_str(), os("-o"), out.as_os_str()],
    );
    assert_eq!(code, 0, "{err}");
    let text = std::fs::read_to_string(out).unwrap();
    let head = text.lines().next().unwrap();
    assert!(
        head.contains(&format!("sample_rate={} channels=1 ", fx::RATE)),
        "{head}"
    );
}
