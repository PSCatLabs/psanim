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

/// Ten minutes of 48 kHz 16-bit stereo, a kick every half second: 115 MB,
/// written a second at a time.
fn ten_minutes(file: &Path) {
    use std::io::Write;
    let second: Vec<u8> = (0..48_000)
        .flat_map(|i| {
            let t = f64::from(i % 24_000) / 48_000.0;
            let v = (20_000.0 * (400.0 * t).sin() * (-15.0 * t).exp()) as i16;
            [v.to_le_bytes(), v.to_le_bytes()].concat()
        })
        .collect();
    let data = 600 * second.len() as u32;
    let mut f = std::io::BufWriter::new(std::fs::File::create(file).unwrap());
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt \x10\0\0\0\x01\0\x02\0").unwrap();
    f.write_all(&48_000u32.to_le_bytes()).unwrap();
    f.write_all(&192_000u32.to_le_bytes()).unwrap();
    f.write_all(b"\x04\0\x10\0data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for _ in 0..600 {
        f.write_all(&second).unwrap();
    }
}

/// `psanim args` under the memory limit `mb` MiB: its exit status, stderr,
/// and the most memory it had, in bytes (Unix).
#[allow(clippy::zombie_processes)] // `wait4` reaps it.
fn run_within(cache: &Path, mb: &str, args: &[&std::ffi::OsStr]) -> (i32, String, Option<u64>) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_psanim"));
    c.args(args)
        .args(["--max-memory-mb", mb])
        .env("PSANIM_CACHE_DIR", cache)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped());
    let mut child = c.spawn().unwrap();
    let mut said = String::new();
    std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut said).unwrap();
    #[cfg(unix)]
    {
        // SAFETY: plain system calls on our own child, reaped only here.
        let (status, used) = unsafe {
            let mut status = 0;
            let mut used: libc::rusage = std::mem::zeroed();
            let pid = child.id() as libc::pid_t;
            assert_eq!(libc::wait4(pid, &mut status, 0, &mut used), pid);
            (status, used)
        };
        assert!(libc::WIFEXITED(status), "{said}");
        let unit = if cfg!(target_os = "macos") { 1 } else { 1024 };
        let most = used.ru_maxrss as u64 * unit;
        (libc::WEXITSTATUS(status), said, Some(most))
    }
    #[cfg(not(unix))]
    (child.wait().unwrap().code().unwrap_or(-1), said, None)
}

/// A long sound is analysed a part at a time, and what is kept counts
/// against `--max-memory-mb` (#734): ten minutes, 115 MB in the file,
/// fit in 96 MiB and are refused in 8, by a message that names the limit.
#[test]
fn a_long_sound_is_analysed_in_little_memory_or_refused() {
    let d = dir("long");
    let wav = d.join("long.wav");
    ten_minutes(&wav);
    let ps = d.join("m.ps");
    std::fs::write(
        &ps,
        "<< /Size [16 16] /Duration 1 /FPS 10 >> animation /scene { (/audio.level) pop } def",
    )
    .unwrap();
    let png = d.join("m.png");
    let csv = d.join("out.csv");
    let frame = [
        os("frame"),
        ps.as_os_str(),
        os("--audio"),
        wav.as_os_str(),
        os("-o"),
        png.as_os_str(),
    ];
    let analyze = [os("analyze"), wav.as_os_str(), os("-o"), csv.as_os_str()];
    let cache = d.join("cache");
    // Refused, and nothing kept: made now, then from the cache.
    for args in [&frame[..], &analyze[..]] {
        let (code, said, _) = run_within(&cache, "8", args);
        assert_eq!(code, 2, "{said}");
        for part in ["long.wav is too long", "8 MiB", "--max-memory-mb"] {
            assert!(said.contains(part), "{part}: {said}");
        }
    }
    assert!(!csv.exists() && !cache.join("analysis").exists());
    for (what, args) in [
        ("made", &frame[..]),
        ("from the cache", &frame[..]),
        ("analyze", &analyze[..]),
    ] {
        let (code, said, most) = run_within(&cache, "96", args);
        assert_eq!(code, 0, "{what}: {said}");
        if let Some(most) = most {
            assert!(most < 200 << 20, "{what}: {} MiB", most >> 20);
        }
    }
    let (code, said, _) = run_within(&cache, "8", &frame);
    assert_eq!(code, 2, "from the cache: {said}");
    assert!(said.contains("8 MiB"), "{said}");
    std::fs::remove_file(wav).unwrap();
}

/// The threads of a render share one copy of the signals (#775): 32 MB here,
/// which each thread's movie used to hold twice. So eight threads render
/// under a limit the copies would pass (the limit counts the whole process,
/// so each thread was charged for the others'), in little more than one.
#[test]
fn eight_threads_render_in_the_memory_of_one() {
    let d = dir("shared");
    let csv = d.join("s.csv");
    let mut rows = String::from("t,a,b,c,d,e,f,g,h,i,j\n");
    for k in 0..200_000 {
        rows += &format!("{k},1,2,3,4,5,6,7,8,9,{}\n", k % 7);
    }
    std::fs::write(&csv, rows).unwrap();
    let ps = d.join("m.ps");
    std::fs::write(
        &ps,
        "<< /Size [16 16] /Duration 8 /FPS 10 >> animation
         /scene { /j signal 7 div setgray 0 0 16 16 rectfill } def",
    )
    .unwrap();
    let render = |threads: &str| {
        let out = d.join(format!("frames-{threads}"));
        let args = [
            os("render"),
            ps.as_os_str(),
            os("--signals"),
            csv.as_os_str(),
            os("--format"),
            os("png"),
            os("--threads"),
            os(threads),
            os("-o"),
            out.as_os_str(),
        ];
        let (code, said, most) = run_within(&d.join("cache"), "24", &args);
        assert_eq!(code, 0, "{threads} threads: {said}");
        let mut frames: Vec<_> = std::fs::read_dir(&out)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        frames.sort();
        let frames: Vec<Vec<u8>> = frames.iter().map(|f| std::fs::read(f).unwrap()).collect();
        (frames, most)
    };
    let (one, alone) = render("1");
    let (eight, together) = render("8");
    assert_eq!(one.len(), 80);
    assert!(one == eight, "the frames differ");
    if let (Some(alone), Some(together)) = (alone, together) {
        assert!(
            together < alone + (64 << 20),
            "{} MiB on 8 threads, {} on one",
            together >> 20,
            alone >> 20
        );
    }
    std::fs::remove_dir_all(d).unwrap();
}

/// A film's sound is mixed, limited and put in the film a part at a time
/// (#704): ten minutes of soundtrack with six cues over it that pass the
/// ceiling every ten seconds. The mix alone is 230 MB, and with the
/// limiter's arrays it took over 700.
#[test]
fn a_long_films_sound_is_mixed_in_little_memory() {
    let d = dir("mix");
    let wav = d.join("long.wav");
    ten_minutes(&wav);
    let ps = d.join("m.ps");
    std::fs::write(
        &ps,
        "<< /Size [16 16] /Duration 600 /FPS 1
            /Cues [ 0 10 590 { /t exch def 6 { [ t /thud ] } repeat } for ] >> animation
         /scene { 0 0 16 16 rectfill } def",
    )
    .unwrap();
    let film = d.join("m.mkv");
    let args = [
        os("render"),
        ps.as_os_str(),
        os("--audio"),
        wav.as_os_str(),
        os("--format"),
        os("ffv1"),
        os("-o"),
        film.as_os_str(),
    ];
    let (code, said, most) = run_within(&d.join("cache"), "256", &args);
    assert_eq!(code, 0, "{said}");
    if let Some(most) = most {
        assert!(most < 160 << 20, "it had {} MiB", most >> 20);
    }
    std::fs::remove_dir_all(d).unwrap();
}

/// A round of the analysis is refused before it is made, not after (#734):
/// a quarter of an hour at 1 kHz comes in one round, and its million rows
/// of 64 bands would take over 500 MB.
#[test]
fn an_analysis_too_large_is_refused_before_it_is_made() {
    let d = dir("dense");
    let wav = d.join("low.wav");
    std::fs::write(&wav, fx::wav(&vec![0.1; 1_000_000], 1000)).unwrap();
    let csv = d.join("out.csv");
    let args = [
        os("analyze"),
        wav.as_os_str(),
        os("-o"),
        csv.as_os_str(),
        os("--rate"),
        os("1000"),
        os("--bands"),
        os("64"),
    ];
    let (code, said, most) = run_within(&d.join("cache"), "32", &args);
    assert_eq!(code, 2, "{said}");
    assert!(said.contains("32 MiB"), "{said}");
    if let Some(most) = most {
        assert!(most < 100 << 20, "{} MiB", most >> 20);
    }
}

/// The kept analyses stay within 256 MiB (#734): a new one drops those not
/// used for longest, and one that is read counts as used.
#[test]
fn the_kept_analyses_are_bounded() {
    let d = dir("bounded");
    let kept = d.join("cache").join("analysis");
    let ps = d.join("m.ps");
    std::fs::write(
        &ps,
        "<< /Size [16 16] /Duration 1 /FPS 10 >> animation /scene { } def",
    )
    .unwrap();
    let see = |name: &str, at: f32| {
        let wav = d.join(name);
        std::fs::write(&wav, fx::wav(&[at; 4800], fx::RATE)).unwrap();
        let png = d.join("m.png");
        let args = [
            os("frame"),
            ps.as_os_str(),
            os("--audio"),
            wav.as_os_str(),
            os("-o"),
            png.as_os_str(),
        ];
        let (code, _, err) = run(&d.join("cache"), &args);
        assert_eq!(code, 0, "{err}");
    };
    see("first.wav", 0.1);
    let first = std::fs::read_dir(&kept).unwrap().next().unwrap().unwrap();
    // Two of 120 MiB (all hole), used after the first was.
    let hour = std::time::Duration::from_secs(3600);
    let old = |c: &str, ago: u32| {
        let f = kept.join(format!("{}-v2-b16-r100.csv", c.repeat(64)));
        let made = std::fs::File::create(&f).unwrap();
        made.set_len(120 << 20).unwrap();
        made.set_modified(std::time::SystemTime::now() - hour * ago)
            .unwrap();
        f
    };
    let (a, b) = (old("a", 2), old("b", 3));
    std::fs::OpenOptions::new()
        .write(true)
        .open(first.path())
        .unwrap()
        .set_modified(std::time::SystemTime::now() - hour * 9)
        .unwrap();
    see("second.wav", 0.2);
    assert!(a.exists() && b.exists(), "240 MiB and a little fit");
    // Used again, the first is no longer the oldest; `b` is.
    see("first.wav", 0.1);
    let c = old("c", 1);
    see("third.wav", 0.3);
    assert!(first.path().exists() && a.exists() && c.exists());
    assert!(!b.exists(), "the one not used for longest stayed");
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
    assert!(header.starts_with("# psanim analyze 2: bands=16 rate=100 sha256="));
    assert!(header.ends_with("sample_rate=48000 channels=1 samples=396000 decoder=wav"));
    // Other options: other columns, other rows; an onset between two rows
    // has a row of its own.
    let c = analyze(&d, "c", &sound, &["--bands", "32", "--rate", "30"]);
    assert!(c.starts_with("# psanim analyze 2: bands=32 rate=30 "));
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

// --- The beat track (#193) ---

fn beats(s: &Signals) -> &[f64] {
    s.events.get(audio::BEAT).map_or(&[], Vec::as_slice)
}

/// Clicks at each tempo in turn, for about so many seconds, from 0.25 s;
/// and when they start.
fn click_track(parts: &[(f64, f64)]) -> (Vec<f32>, Vec<f64>) {
    let (mut t, mut end, mut times) = (0.25, 0.25, Vec::new());
    for (bpm, seconds) in parts {
        end += seconds;
        while t < end - 1e-6 {
            times.push(t);
            t += 60.0 / bpm;
        }
    }
    let mut out = vec![0.0; ((end + 0.5) * f64::from(fx::RATE)) as usize];
    for &t in &times {
        strike(&mut out, t, |s| {
            0.5 * (TAU * 1000.0 * s).sin() * 10f64.powf(-3.0 * s / 0.03)
        });
    }
    (out, times)
}

const TAU: f64 = std::f64::consts::TAU;

/// Add a sound of up to 0.3 s, `voice(seconds since)`, at `t`.
fn strike(out: &mut [f32], t: f64, mut voice: impl FnMut(f64) -> f64) {
    let from = (t * f64::from(fx::RATE)).round() as usize;
    for (i, x) in out.iter_mut().skip(from).take(14_400).enumerate() {
        *x += voice(i as f64 / f64::from(fx::RATE)) as f32;
    }
}

/// Every beat wanted has one within `near` seconds, and there is no other.
fn on_the_beat(got: &[f64], want: &[f64], near: f64) {
    assert_eq!(got.len(), want.len(), "{got:?}\nwant {want:?}");
    for (g, w) in got.iter().zip(want) {
        assert!((g - w).abs() <= near, "a beat at {g} for {w}: {got:?}");
    }
}

/// A beat a frame from an onset is at the onset's time: one moment, not two.
fn on_its_onsets(s: &Signals) {
    for b in beats(s) {
        for o in &s.events[audio::ONSET] {
            assert!(
                b == o || (b - o).abs() > 0.015,
                "a beat at {b}, an onset at {o}"
            );
        }
    }
}

/// A click track is followed click for click, and its tempo printed within
/// 2% (the issue's bar; it is within 0.2%).
#[test]
fn a_click_track_is_followed_and_its_tempo_printed() {
    let d = dir("beats");
    for bpm in [90.0, 140.0] {
        let (sound, clicks) = click_track(&[(bpm, 20.0)]);
        let wav = d.join(format!("{bpm}.wav"));
        std::fs::write(&wav, fx::wav(&sound, fx::RATE)).unwrap();
        let out = d.join(format!("{bpm}.csv"));
        let args = [os("analyze"), wav.as_os_str(), os("-o"), out.as_os_str()];
        let (code, text, err) = run(&d.join("cache"), &args);
        assert_eq!(code, 0, "{err}");
        assert!(
            text.contains(&format!("{} beats at {bpm:.0}.", clicks.len()))
                || text.contains(&format!("{} beats at {:.0}.", clicks.len(), bpm - 1.0)),
            "{text}"
        );
        assert!(text.contains("the first at 0.25 s"), "{text}");
        let s = Signals::from_csv(&std::fs::read_to_string(&out).unwrap()).unwrap();
        on_the_beat(beats(&s), &clicks, 0.011);
        let json: Vec<_> = args.into_iter().chain([os("--json")]).collect();
        let v: serde_json::Value =
            serde_json::from_str(run(&d.join("cache"), &json).1.trim()).unwrap();
        let got = v["bpm"].as_f64().unwrap();
        assert!((got / bpm - 1.0).abs() < 0.002, "{got} for {bpm}");
        assert_eq!(v["beats"], clicks.len());
        assert_eq!(v["first_beat"], 0.25);
        // What the engine makes of the track is what was printed.
        let d = psanim::signals::beat_length(beats(&s)).unwrap();
        assert!((60.0 / d - got).abs() < 0.01);
    }
}

/// The tempo changes half way; `kick` stays on the clicks: near 0 just
/// before each, near 1 just after.
#[test]
fn kick_stays_on_the_clicks_through_a_change_of_tempo() {
    let d = dir("change");
    for (name, parts) in [
        ("up", &[(90.0, 12.0), (140.0, 12.0)][..]),
        ("down", &[(140.0, 12.0), (90.0, 12.0)][..]),
        ("twice", &[(100.0, 12.0), (130.0, 12.0), (80.0, 12.0)][..]),
    ] {
        let (sound, clicks) = click_track(parts);
        let s = Signals::from_csv(&analyze(&d, name, &sound, &[])).unwrap();
        on_the_beat(beats(&s), &clicks, 0.011);
        let options = psanim::Options {
            signals: s,
            ..Default::default()
        };
        let mut m = psanim::Movie::load(
            "<< /Size [8 8] /Duration 40 /FPS 30 >> animation /audio.beat tempo
             /scene { kick = countnow = } def",
            &options,
        )
        .unwrap();
        let mut read = |t: f64| -> (f64, f64) {
            m.take_output();
            m.render_at(t).unwrap();
            let out = m.take_output();
            let v: Vec<f64> = out.split_whitespace().map(|w| w.parse().unwrap()).collect();
            (v[0], v[1])
        };
        for (k, t) in clicks.iter().enumerate() {
            let (before, after) = (read(t - 0.015), read(t + 0.015));
            assert!(
                before.0 < 0.01,
                "{name}: {before:?} before click {k} at {t}"
            );
            assert!(after.0 > 0.75, "{name}: {after:?} after click {k} at {t}");
            assert!(
                (after.1 - k as f64).abs() < 0.07,
                "{name}: {after:?} at click {k}"
            );
        }
    }
}

/// Nothing with a beat in it: none is found, the column is there all the
/// same, and the track is absent, so pkaudio's own beats still apply.
#[test]
fn silence_a_tone_and_noise_have_no_beat() {
    let d = dir("nobeat");
    let long = |f: &dyn Fn(f64) -> f64| -> Vec<f32> {
        (0..fx::RATE * 12)
            .map(|i| f(f64::from(i) / f64::from(fx::RATE)) as f32)
            .collect()
    };
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..fx::RATE * 12)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (f64::from(seed >> 8) / f64::from(1u32 << 24) * 0.6 - 0.3) as f32
        })
        .collect();
    for (name, sound) in [
        ("silence", long(&|_| 0.0)),
        ("tone", long(&|t| 0.5 * (TAU * 440.0 * t).sin())),
        (
            "chord",
            long(&|t| {
                [220.0, 277.0, 330.0]
                    .iter()
                    .map(|f| 0.1 * (TAU * f * t).sin())
                    .sum()
            }),
        ),
        (
            "swell",
            long(&|t| 0.3 * (TAU * 330.0 * t).sin() * (0.5 + 0.5 * (TAU * 0.23 * t).sin())),
        ),
        ("noise", noise),
        // Too short for a tempo: two clicks.
        ("short", click_track(&[(120.0, 1.0)]).0),
    ] {
        let text = analyze(&d, name, &sound, &[]);
        assert!(
            text.lines()
                .nth(1)
                .unwrap()
                .ends_with(",audio.onset!,audio.beat!"),
            "{name}"
        );
        let s = Signals::from_csv(&text).unwrap();
        assert!(
            !s.events.contains_key(audio::BEAT),
            "{name}: {:?}",
            beats(&s)
        );
    }
    let wav = d.join("silence.wav");
    let out = d.join("again.csv");
    let args = [os("analyze"), wav.as_os_str(), os("-o"), out.as_os_str()];
    let (_, text, _) = run(&d.join("cache"), &args);
    assert!(text.contains("no beat found"), "{text}");
    let json: Vec<_> = args.into_iter().chain([os("--json")]).collect();
    let v: serde_json::Value = serde_json::from_str(run(&d.join("cache"), &json).1.trim()).unwrap();
    assert_eq!(v["beats"], 0);
    assert!(v["bpm"].is_null() && v["first_beat"].is_null(), "{v}");
}

/// The visualizers' music: a kick on every beat and a louder hat on every
/// off-beat. The beats are the kicks, 24 dB down too; the silence has none.
#[test]
fn the_beats_are_the_kicks_not_the_hats_between_them() {
    let d = dir("music");
    let s = Signals::from_csv(&analyze(&d, "music", &fx::music(fx::RATE), &[])).unwrap();
    let kicks: Vec<f64> = (1..76)
        .map(|k| f64::from(k) * 0.5)
        .filter(|t| !(28.0..34.0).contains(t))
        .collect();
    on_the_beat(beats(&s), &kicks, 0.011);
    // Lower rates, whose frames are no whole number of samples.
    for rate in [44_100, 22_050] {
        let text = analyze_at(&d, &format!("music{rate}"), &fx::music(rate), rate, &[]);
        let s = Signals::from_csv(&text).unwrap();
        on_the_beat(beats(&s), &kicks, 0.021);
        on_its_onsets(&s);
    }
}

/// `bars` of four from `from`: a bass drum on `kicks` and hats on `hats`,
/// in beats, a snare on 2 and 4.
fn drums(out: &mut [f32], from: f64, beat: f64, bars: u32, kicks: &[f64], hats: &[f64]) {
    let mut seed = 7u32;
    let mut noise = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(seed >> 8) / f64::from(1u32 << 23) - 1.0
    };
    for bar in 0..bars {
        let at = |b: f64| from + (f64::from(bar) * 4.0 + b) * beat;
        for &b in kicks {
            strike(out, at(b), |s| {
                let turns = 50.0 * s + 4.0 * (1.0 - (-s / 0.04).exp());
                0.8 * (TAU * turns).sin() * (-s / 0.12).exp()
            });
        }
        for b in [1.0, 3.0] {
            strike(out, at(b), |s| 0.35 * noise() * (-s / 0.06).exp());
        }
        for &b in hats {
            strike(out, at(b), |s| 0.3 * noise() * (-s / 0.04).exp());
        }
    }
}

/// A chord rings on when the drums stop, at the end or for a while: the
/// beat does not turn into twice the tempo there.
#[test]
fn a_held_chord_does_not_double_the_beat() {
    let d = dir("chord");
    let every = |step: f64| -> Vec<f64> {
        (0..)
            .map(|k| f64::from(k) * step)
            .take_while(|b| *b < 4.0)
            .collect()
    };
    let eighths: (&[f64], _) = (&[0.0, 2.0, 2.5], every(0.5));
    let sixteenths: (&[f64], _) = (&[0.0, 2.0], every(0.25));
    for (bpm, (kicks, hats)) in [
        (88.0, &eighths),
        (91.0, &eighths),
        (160.0, &sixteenths),
        (162.0, &sixteenths),
    ] {
        let beat = 60.0 / bpm;
        let part = 48.0 * beat;
        let gap = 12.0 * beat;
        // 12 bars, 3 bars of the chord alone, 12 bars, 2 s of the chord.
        let mut out = vec![0.0; ((0.4 + 2.0 * part + gap + 2.0) * f64::from(fx::RATE)) as usize];
        for from in [0.4, 0.4 + part + gap] {
            drums(&mut out, from, beat, 12, kicks, hats);
        }
        for (i, x) in out.iter_mut().enumerate() {
            let t = i as f64 / f64::from(fx::RATE);
            *x += [220.0, 277.0, 330.0]
                .iter()
                .map(|f| 0.03 * (TAU * f * t).sin())
                .sum::<f64>() as f32;
        }
        let s = Signals::from_csv(&analyze(&d, &format!("{bpm}"), &out, &[])).unwrap();
        on_its_onsets(&s);
        // One length of beat in both parts; what it does in the chord alone
        // is its own affair.
        let ends = (0.4 + part - beat, 0.4 + part + gap - 0.1);
        let lengths: Vec<f64> = beats(&s)
            .windows(2)
            .filter(|w| w[1] < ends.0 + 0.1 || w[0] > ends.1)
            .map(|w| w[1] - w[0])
            .collect();
        // On the music's beat, or on every other from first to last.
        let times = (lengths[0] / beat).round();
        assert!([1.0, 2.0].contains(&times), "{bpm}: {lengths:?}");
        assert!(lengths.len() as f64 > 80.0 / times, "{bpm}: {lengths:?}");
        for l in &lengths {
            assert!((l / beat - times).abs() < 0.2, "{bpm}: {lengths:?}");
        }
    }
}

/// Off the beat as much as on it: a bass drum on 1, the half after 2 and
/// the half after 3, a snare on 2 and 4.
#[test]
fn a_syncopated_pattern_keeps_its_beat() {
    let d = dir("synco");
    let beat = 60.0 / 110.0;
    let mut out = vec![0.0; (27.0 * f64::from(fx::RATE)) as usize];
    drums(&mut out, 0.4, beat, 12, &[0.0, 1.5, 2.5], &[]);
    let s = Signals::from_csv(&analyze(&d, "synco", &out, &[])).unwrap();
    let want: Vec<f64> = (0..48).map(|k| 0.4 + f64::from(k) * beat).collect();
    on_the_beat(beats(&s), &want, 0.031);
    let bpm = 60.0 / psanim::signals::beat_length(beats(&s)).unwrap();
    assert!((bpm / 110.0 - 1.0).abs() < 0.01, "{bpm}");
}

/// `--audio-offset` moves the beats with the sound, and `--from` changes
/// nothing: the same moment draws the same frame.
#[test]
fn the_beats_follow_the_offset_and_a_part_draws_what_the_whole_does() {
    let d = dir("offset");
    let cache = d.join("cache");
    let wav = d.join("clicks.wav");
    std::fs::write(&wav, fx::wav(&click_track(&[(120.0, 8.0)]).0, fx::RATE)).unwrap();
    let movie = d.join("m.ps");
    std::fs::write(
        &movie,
        "<< /Size [16 16] /Duration 4 /FPS 10 >> animation /audio.beat tempo\n\
         /scene { /audio.beat 3 eventtime = countnow =
                  kick setgray 0 0 8 16 rectfill
                  /audio.beat 3 eventtime 0.5 sub { 1 0 0 setrgbcolor 8 0 now 16 mul 16 rectfill } after } def",
    )
    .unwrap();
    // The clicks are at 0.25, 0.75, ...: the fourth at 1.75.
    let args = [os("--audio"), wav.as_os_str(), os("--audio-offset")];
    for (offset, time, count) in [("0", 1.75, 1.5), ("0.5", 2.25, 0.5), ("-1", 0.75, 3.5)] {
        let mut a = args.to_vec();
        a.push(os(offset));
        let (t, n, _) = read_at(&cache, &movie, "1", &a);
        assert!((t - time).abs() < 0.011, "{offset}: {t}");
        assert!((n - count).abs() < 0.03, "{offset}: {n}");
    }
    let frames = |name: &str, more: &[&str]| -> Vec<Vec<u8>> {
        let out = d.join(name);
        let mut a = vec![os("render"), movie.as_os_str(), os("-o"), out.as_os_str()];
        a.extend_from_slice(&args);
        a.push(os("0.5"));
        a.extend(more.iter().map(|x| os(x)));
        let (code, _, err) = run(&cache, &a);
        assert_eq!(code, 0, "{err}");
        let mut files: Vec<_> = std::fs::read_dir(&out)
            .unwrap()
            .map(|f| f.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "png"))
            .collect();
        files.sort();
        files.iter().map(|f| std::fs::read(f).unwrap()).collect()
    };
    let whole = frames("whole", &[]);
    let part = frames("part", &["--from", "1.5", "--to", "2.5"]);
    assert_eq!((whole.len(), part.len()), (40, 10));
    assert!(part[..] == whole[15..25], "a part draws other frames");
    assert!(whole[15] != whole[16], "the film moves");
}

/// The sound is analysed before the program runs, so a movie's setup reads
/// the track: a storyboard can be cut on it. Without one, the bpm before
/// the track's name stands.
#[test]
fn setup_reads_the_beats() {
    let d = dir("setup");
    let cache = d.join("cache");
    let wav = d.join("clicks.wav");
    std::fs::write(&wav, fx::wav(&click_track(&[(140.0, 8.0)]).0, fx::RATE)).unwrap();
    let movie = d.join("m.ps");
    std::fs::write(
        &movie,
        "<< /Size [16 16] /Duration 2 /FPS 10 >> animation 90 tempo /audio.beat tempo\n\
         /B 1 counts def /T /audio.beat 4 eventtime def /scene { B = T = } def",
    )
    .unwrap();
    let (beat, fifth, _) = read_at(&cache, &movie, "0", &[os("--audio"), wav.as_os_str()]);
    assert!((60.0 / beat - 140.0).abs() < 1.0, "{beat}");
    assert!(
        (fifth - (0.25 + 4.0 * 60.0 / 140.0)).abs() < 0.011,
        "{fifth}"
    );
    let (beat, fifth, _) = read_at(&cache, &movie, "0", &[]);
    assert!((60.0 / beat - 90.0).abs() < 1e-3, "{beat}");
    assert!(fifth >= 1e6, "{fifth}");
}

/// #738: where the sound ends and its rests, by the beats' rule for silence,
/// in the text and in `--json`; the CSV says nothing new.
#[test]
fn analyze_says_where_the_sound_ends_and_rests() {
    let d = dir("rests");
    let tone = |s: f64, a: f64| -> Vec<f32> {
        (0..(s * f64::from(fx::RATE)) as usize)
            .map(|i| {
                (a * (i as f64 * 440.0 * std::f64::consts::TAU / f64::from(fx::RATE)).sin()) as f32
            })
            .collect()
    };
    let facts = |name: &str, parts: &[(f64, f64)]| -> (String, serde_json::Value) {
        let sound: Vec<f32> = parts.iter().flat_map(|(s, a)| tone(*s, *a)).collect();
        let (wav, csv) = (d.join(format!("{name}.wav")), d.join("out.csv"));
        std::fs::write(&wav, fx::wav(&sound, fx::RATE)).unwrap();
        let args = [os("analyze"), wav.as_os_str(), os("-o"), csv.as_os_str()];
        let (_, text, _) = run(&d.join("cache"), &args);
        let (code, json, err) = run(&d.join("cache"), &[&args[..], &[os("--json")]].concat());
        assert_eq!(code, 0, "{err}");
        (text, serde_json::from_str(&json).unwrap())
    };
    let near = |v: &serde_json::Value, t: f64| {
        assert!((v.as_f64().unwrap() - t).abs() <= 0.05, "{v} is not {t}");
    };
    // Loud and near the floor: silence to open, a rest, a gap too short to
    // be one, and silence to close.
    for (name, a) in [("loud", 0.9), ("soft", 0.004)] {
        let parts = [
            (3.0, 0.0),
            (2.0, a),
            (2.5, 0.0),
            (1.0, a),
            (1.0, 0.0),
            (1.0, a),
            (4.0, 0.0),
        ];
        let (text, j) = facts(name, &parts);
        near(&j["sound_end"], 10.5);
        let rests = j["rests"].as_array().unwrap();
        assert_eq!(rests.len(), 2, "{j}");
        for (r, (from, to)) in rests.iter().zip([(0.0, 3.0), (5.0, 7.5)]) {
            near(&r["from"], from);
            near(&r["to"], to);
        }
        assert!(text.contains("the sound ends at 10.5"), "{text}");
        assert!(text.contains("rests of 2 s or more: 0.00 to 3.0"), "{text}");
    }
    let (text, j) = facts("steady", &[(3.0, 0.5)]);
    assert_eq!(
        (&j["sound_end"], j["rests"].as_array().unwrap().len()),
        (&3.0.into(), 0)
    );
    assert!(text.contains("no rest of 2 s or more"), "{text}");
    let (text, j) = facts("silence", &[(3.0, 0.0)]);
    assert!(
        j["sound_end"].is_null() && text.contains("silence throughout"),
        "{j}{text}"
    );
}

/// #738: `check` notes a film and a song of two lengths, by the frames it
/// draws and where the song starts, and never one the song gave its length.
#[test]
fn check_notes_a_film_and_a_song_of_two_lengths() {
    let d = dir("lengths");
    // Clicks at 120 a minute for 8 s.
    let song: Vec<f32> = (0..8 * fx::RATE)
        .map(|i| {
            let t = f64::from(i % (fx::RATE / 2)) / f64::from(fx::RATE);
            ((-40.0 * t).exp() * (t * 100.0 * std::f64::consts::TAU).sin()) as f32
        })
        .collect();
    let wav = d.join("song.wav");
    std::fs::write(&wav, fx::wav(&song, fx::RATE)).unwrap();
    let film = |name: &str, before: &str, duration: &str| {
        let p = d.join(format!("{name}.ps"));
        let src = format!(
            "{before} << /Size [64 48] /Duration {duration} /FPS 30 >> animation /scene {{ now 5 mul 9 9 9 rectfill }} def"
        );
        std::fs::write(&p, src).unwrap();
        p
    };
    let notes = |film: &Path, extra: &[&str]| -> Vec<String> {
        let mut args = vec![os("check"), film.as_os_str(), os("--json")];
        args.extend([os("--count"), os("2"), os("--sweep"), os("1")]);
        args.extend(extra.iter().map(|a| os(a)));
        let (code, out, err) = run(&d.join("cache"), &args);
        assert_eq!(code, 0, "{out}{err}");
        let j: serde_json::Value = serde_json::from_str(&out).unwrap();
        j["notes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap().to_string())
            .filter(|n| n.contains("the song"))
            .collect()
    };
    let audio = ["--audio", wav.to_str().unwrap()];
    let (long, short) = (film("long", "", "12"), film("short", "", "5"));
    let one = |film: &Path, extra: &[&str], says: &str| {
        let n = notes(film, &[&audio[..], extra].concat());
        assert!(n.len() == 1 && n[0].contains(says), "{extra:?}: {n:?}");
    };
    let none = |film: &Path, extra: &[&str]| {
        let n = notes(film, &[&audio[..], extra].concat());
        assert!(n.is_empty(), "{extra:?}: {n:?}");
    };
    one(
        &long,
        &[],
        "the film ends at 12.00 s and the song at 8.00 s: the last 4.00 s",
    );
    one(&short, &[], "cuts the song's last 3.00 s");
    none(&film("same", "", "8"), &[]);
    none(&film("near", "", "8.05"), &[]);
    // Where the song starts.
    none(&long, &["--audio-offset", "4"]);
    one(&long, &["--audio-offset", "-2"], "the song at 6.00 s");
    one(&long, &["--audio-offset", "-9"], "none of the song plays");
    one(&short, &["--audio-offset", "6"], "it starts at 6.00 s");
    // The frames drawn: a part of a film that has its song throughout says
    // nothing, and `--to` is what cuts it.
    none(&long, &["--from", "1", "--to", "7"]);
    none(&short, &["--to", "3"]);
    one(&long, &["--to", "10"], "the frames end at 10.00 s");
    one(&long, &["--from", "9"], "none of the song plays");
    one(
        &long,
        &["--audio-offset", "4", "--to", "3"],
        "it starts at 4.00 s",
    );
    // Signals that are given leave the song's length known.
    std::fs::write(d.join("own.csv"), "t,audio.level\n0,0.5\n").unwrap();
    let own = d.join("own.csv");
    one(
        &long,
        &["--signals", own.to_str().unwrap()],
        "the song at 8.00 s",
    );
    // The song gave the length: a beat to cut on, some time after the last
    // beat there is, or where the level falls.
    let beatat = "/audio.beat tempo /beatat { /audio.beat 1 index eventtime dup 1e5 gt { pop counts } { exch pop } ifelse } def /n 0 def { /audio.beat n eventtime 1e5 gt { exit } if /n n 1 add def } loop";
    let on = |name: &str, length: &str| film(name, beatat, length);
    none(&on("on_a_beat", "7 beatat 0.3 add"), &[]);
    none(&on("after_the_last", "n 1 sub beatat 4 add"), &[]);
    let level = "/T 1 def 0 0.1 20 { dup /audio.level exch signalat 0 gt { /T exch def } { pop } ifelse } for";
    none(&film("by_the_level", level, "T 5 add"), &[]);
    // As long as the song and no longer, with sound up to its end.
    let tone: Vec<f32> = (0..4 * fx::RATE)
        .map(|i| (f64::from(i) * 0.05).sin() as f32 * 0.5)
        .collect();
    let full = d.join("full.wav");
    std::fs::write(&full, fx::wav(&tone, fx::RATE)).unwrap();
    let scan = level.replace("0 0.1 20", "0 0.1 4");
    let by_its_end = film("by_its_end", &scan, "T 4 add");
    assert!(notes(&by_its_end, &["--audio", full.to_str().unwrap()]).is_empty());
    none(&on("rounded", "12 beatat round"), &[]);
    // One that never plays is said whatever gave the length.
    one(
        &on("at_its_tempo", "8 counts"),
        &["--audio-offset", "20"],
        "it starts at 20.00 s",
    );
    // A length of its own, in a movie that does not load with every other
    // song: a last part that would be less than nothing, and a division by
    // the loudest level.
    let parts = |cut: &str, film: &str| {
        format!("{beatat} /film {film} def [ /a {cut} /b film {cut} sub ] storyboard")
    };
    let peak = "/peak 0 def 0 0.1 5 { /audio.level exch signalat dup peak gt { /peak exch def } { pop } ifelse } for /norm 1 peak div def";
    one(
        &film("tight", &parts("14 beatat", "7.2"), "film"),
        &[],
        "the film ends at 7.20 s",
    );
    let both = format!(
        "{beatat} /film 7.2 def [ /a 3.4 /b 7 beatat 3.4 sub /c 7 beatat /d film 14 beatat sub ] storyboard"
    );
    one(
        &film("tight_both_ways", &both, "film"),
        &[],
        "the film ends at 7.20 s",
    );
    one(
        &film("tight_after", &parts("n 1 sub beatat", "8.2"), "film"),
        &[],
        "the film ends at 8.20 s",
    );
    one(&film("peak", peak, "5"), &[], "the film ends at 5.00 s");
    // Where only silence is cut there is nothing to say.
    let mut tail = song.clone();
    tail.resize(tail.len() + 3 * fx::RATE as usize, 0.0);
    let quiet = d.join("quiet_end.wav");
    std::fs::write(&quiet, fx::wav(&tail, fx::RATE)).unwrap();
    let quiet = ["--audio", quiet.to_str().unwrap()];
    assert!(notes(&film("to_the_sound", "", "8"), &quiet).is_empty());
    assert_eq!(notes(&short, &quiet).len(), 1);
    // But not a beat the song does not have: the fallback made the length.
    one(
        &on("past_the_last", "28 beatat"),
        &[],
        "the song at 8.00 s: the last ",
    );
    // Nor signals of the author's own.
    std::fs::write(d.join("end.csv"), "t,end\n0,11\n").unwrap();
    let end = d.join("end.csv");
    let own = film("own", "", "/end signal 0 eq { 3 } { /end signal } ifelse");
    one(
        &own,
        &["--signals", end.to_str().unwrap()],
        "the film ends at 11.00 s",
    );
    // No song, no note.
    assert!(notes(&long, &[]).is_empty());
}

/// #750: a length worked out from the song's end is told from one worked out
/// from its tempo, however few its beats, and at any frame rate.
#[test]
fn the_note_on_two_lengths_holds_for_few_beats_and_few_frames() {
    let d = dir("lengths_few");
    // A tone of `seconds`, and beats at these times.
    let song = |name: &str, seconds: u32, times: &[f64]| {
        let tone: Vec<f32> = (0..seconds * fx::RATE)
            .map(|i| (f64::from(i) * 0.05).sin() as f32 * 0.5)
            .collect();
        let wav = d.join(format!("tone{seconds}.wav"));
        std::fs::write(&wav, fx::wav(&tone, fx::RATE)).unwrap();
        let mut csv = "t,audio.beat!\n".to_string();
        for t in times {
            csv += &format!("{t},1\n");
        }
        let beats = d.join(format!("{name}.csv"));
        std::fs::write(&beats, csv).unwrap();
        (wav, beats)
    };
    let four = song("four", 2, &[0.0, 0.5, 1.0, 1.5]);
    // As beats are: the last a little late, and one here and there.
    let late = song("late", 2, &[0.0, 0.5, 1.0, 1.6]);
    let sixteen = |name: &str, by: f64, sway: f64| {
        let at = |k: i32| by * f64::from(k) + sway * f64::from(k * k % 7);
        song(name, 8, &(0..16).map(at).collect::<Vec<f64>>())
    };
    let swaying = sixteen("swaying", 0.5, 0.012);
    let fast = sixteen("fast", 0.2, 0.0);
    let brisk = sixteen("brisk", 0.46, 0.0);
    let sixteen = sixteen("sixteen", 0.5, 0.0);
    // `n` is how many beats there are, found by asking for each.
    let head = "/audio.beat tempo /beatat { /audio.beat 1 index eventtime dup 1e5 gt { pop counts } { exch pop } ifelse } def /n 0 def { /audio.beat n eventtime 1e5 gt { exit } if /n n 1 add def } loop";
    let noted = |(wav, beats): &(PathBuf, PathBuf), duration: &str, fps: &str| {
        let film = d.join("film.ps");
        let src = format!(
            "{head} << /Size [64 48] /Duration {duration} /FPS {fps} >> animation /scene {{ now 5 mul 9 9 9 rectfill }} def"
        );
        std::fs::write(&film, src).unwrap();
        let mut args = vec![os("check"), film.as_os_str(), os("--json")];
        args.extend([os("--count"), os("2"), os("--sweep"), os("1")]);
        args.extend([os("--audio"), wav.as_os_str()]);
        args.extend([os("--signals"), beats.as_os_str()]);
        let (code, out, err) = run(&d.join("cache"), &args);
        assert_eq!(code, 0, "{out}{err}");
        let j: serde_json::Value = serde_json::from_str(&out).unwrap();
        j["notes"].to_string().contains("and the song at")
    };
    let mut wrong = Vec::new();
    for (song, duration, says) in [
        // A beat the song does not have: 28 counts, 14 s of film.
        (&four, "28 beatat", true),
        (&late, "28 beatat", true),
        (&swaying, "60 beatat", true),
        (&swaying, "16 beatat 4 add", true),
        (&four, "n 1 sub beatat 4 add", false),
        (&late, "n counts 4 add", false),
        (&swaying, "n counts 6 add", false),
        (&fast, "n counts 6 add", false),
        // Rounded to a second: from the first beat to the last, and a
        // storyboard that has little room.
        (&sixteen, "n 2 sub beatat 0 beatat sub ceiling 4 add", false),
        (&sixteen, "n counts round 3 add", false),
        (&sixteen, "8 counts round", false),
        (&sixteen, "2 beatat 4 add round", false),
        (
            &brisk,
            "15 counts ceiling [ /a 15 beatat /b 15 counts ceiling 15 beatat sub ] storyboard",
            false,
        ),
        // Its own, with a last part of a tenth of a second.
        (
            &sixteen,
            "7.1 [ /a 14 beatat /b 7.1 14 beatat sub ] storyboard",
            true,
        ),
    ] {
        if noted(song, duration, "30") != says {
            wrong.push(format!("{duration} with {:?}", song.1.file_name()));
        }
    }
    for fps in ["0.5", "1", "3", "30"] {
        for (duration, says) in [
            // From the song's end, and rounded, by its last bar, by how
            // many beats it has.
            ("n 1 sub beatat 4 add", false),
            ("n 1 sub beatat 6 add ceiling", false),
            ("n 4 sub beatat 8 add", false),
            ("n counts 6 add", false),
            // On a beat, before the end.
            ("8 beatat", false),
            ("8 beatat ceiling", false),
            ("7 beatat ceiling", false),
            ("8 counts", false),
            // Its own.
            ("40 beatat", true),
            ("40 counts", true),
            ("14", true),
            ("4", true),
        ] {
            if noted(&sixteen, duration, fps) != says {
                wrong.push(format!("{duration} at {fps} FPS"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
