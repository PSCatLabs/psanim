//! The audio contract (#190, `docs/audio.md`): the fixture's tolerances
//! hold for the reference producer, with two different windows, so they
//! are tolerances a real producer can meet; and a movie reading the bands
//! with `signalbank` sees the sweep as one bump moving at an even pace.

mod audio_fixture;

use audio_fixture as fx;
use fx::{Analysis, Window};
use psanim::audio;
use psanim::{Movie, Options, Signals};

/// The producers held to the contract here: the same rules, different
/// windows, at both common rates.
fn producers() -> Vec<(&'static str, u32, Window, usize)> {
    vec![
        ("hann 4096 @ 48k", 48_000, Window::Hann, 4096),
        ("hann 4096 @ 44.1k", 44_100, Window::Hann, 4096),
        ("blackman 4096 @ 48k", 48_000, Window::Blackman, 4096),
        ("hann 8192 @ 48k", 48_000, Window::Hann, 8192),
    ]
}

fn loudest(bands: &[f64]) -> usize {
    (0..bands.len())
        .max_by(|&a, &b| bands[a].total_cmp(&bands[b]))
        .unwrap()
}

#[test]
fn the_scale_and_the_bands_are_as_documented() {
    assert_eq!(audio::scale(1.0), 1.0);
    assert_eq!(audio::scale(2.0), 1.0, "clamped");
    assert!((audio::scale(10f64.powf(-30.0 / 20.0)) - 0.5).abs() < 1e-12);
    assert!(audio::scale(10f64.powf(audio::FLOOR_DB / 20.0)) < 1e-12);
    assert_eq!(audio::scale(f64::NAN), 0.0);
    let e = audio::band_edges(audio::DEFAULT_BANDS);
    assert_eq!(e.len(), 17);
    for k in 0..16 {
        let mid = (e[k] * e[k + 1]).sqrt();
        assert_eq!(audio::band_of(mid, 16), Some(k));
        assert!((e[k + 1] / e[k] - 400f64.powf(1.0 / 16.0)).abs() < 1e-9);
    }
    assert_eq!(audio::band_of(39.9, 16), None);
    assert_eq!(audio::band_of(16_000.0, 16), None);
    assert_eq!(audio::band_of(15_999.0, 16), Some(15));
}

/// At the default 16 bands every band is wider than the bins of a
/// 4096-sample window at 44.1 and 48 kHz, so no two bands share a bin.
/// Past about 24 bands the lowest ones are narrower than a bin, and a
/// producer gives them the nearest bin: neighbours can read alike.
#[test]
fn the_default_bands_are_each_wider_than_a_bin() {
    for rate in [44_100.0, 48_000.0] {
        let bin = rate / 4096.0;
        let e = audio::band_edges(audio::DEFAULT_BANDS);
        assert!(e[1] - e[0] > bin, "band 0 at {rate}");
        let e = audio::band_edges(audio::MAX_BANDS);
        assert!(
            e[1] - e[0] < bin,
            "64 bands: the lowest is narrower than a bin"
        );
    }
}

#[test]
fn silence_reads_zero_and_gives_no_onset() {
    for (name, rate, window, size) in producers() {
        let a = fx::analyze(&vec![0.0; rate as usize], rate, 16, window, size);
        for r in &a.rows {
            assert_eq!(r.level, fx::SILENCE, "{name}");
            assert!(r.bands.iter().all(|&b| b == fx::SILENCE), "{name}");
        }
        assert!(a.onsets.is_empty(), "{name}");
    }
}

#[test]
fn a_steady_sine_reads_its_level_in_its_band() {
    let edges = audio::band_edges(16);
    for (name, rate, window, size) in producers() {
        for k in 0..16 {
            let hz = (edges[k] * edges[k + 1]).sqrt();
            for amp in [1.0, fx::AMPLITUDE, 0.01] {
                let a = fx::analyze(&fx::tone(rate, hz, amp, 0.5), rate, 16, window, size);
                let want = audio::scale(amp);
                // A row whose window is all inside the tone.
                let r = &a.rows[25];
                assert!(
                    (r.level - want).abs() <= fx::LEVEL_TOLERANCE,
                    "{name}: level {} for {want} at {hz:.0} Hz",
                    r.level
                );
                assert!(
                    (r.bands[k] - want).abs() <= fx::BAND_TOLERANCE,
                    "{name}: band {k} reads {} for {want}",
                    r.bands[k]
                );
                assert_eq!(loudest(&r.bands), k, "{name}: {:?}", r.bands);
                for (j, &b) in r.bands.iter().enumerate() {
                    if j.abs_diff(k) >= 2 {
                        assert!(
                            r.bands[k] - b >= fx::BAND_SEPARATION.min(r.bands[k]),
                            "{name}: band {j} reads {b} beside band {k} at {}",
                            r.bands[k]
                        );
                    }
                }
            }
        }
    }
}

/// The sweep crosses the bands one by one, evenly: the check a person
/// makes by eye on a 16-bar movie, made by the numbers.
fn check_sweep(name: &str, a: &Analysis) {
    let mut last = 0;
    let mut dwell = [0usize; 16];
    for r in &a.rows {
        if r.t < 0.1 || r.t > fx::SWEEP_SECONDS - 0.1 {
            continue;
        }
        let k = loudest(&r.bands);
        let want = audio::band_of(fx::sweep_hz(r.t), 16).unwrap();
        assert!(
            k.abs_diff(want) <= 1,
            "{name}: at {:.2} s band {k} is loudest, the sweep is in {want}",
            r.t
        );
        assert!(k >= last, "{name}: the bump went back at {:.2} s", r.t);
        last = k;
        dwell[k] += 1;
        assert!((r.level - audio::scale(fx::AMPLITUDE)).abs() <= fx::LEVEL_TOLERANCE);
    }
    let even = fx::SWEEP_SECONDS / 16.0 * audio::ROWS_PER_SECOND;
    for (k, &d) in dwell.iter().enumerate() {
        // The first and last bands lose the 0.1 s trimmed at each end.
        let want = if k == 0 || k == 15 { even - 10.0 } else { even };
        assert!(
            (d as f64 - want).abs() <= want * fx::SWEEP_DWELL_TOLERANCE,
            "{name}: band {k} was loudest for {d} rows, not about {want}: {dwell:?}"
        );
    }
    assert!(
        a.onsets.len() <= 1 && a.onsets.iter().all(|&o| o <= fx::ONSET_TOLERANCE),
        "{name}: the sweep starts once: {:?}",
        a.onsets
    );
}

#[test]
fn the_sweep_moves_through_the_bands_at_an_even_pace() {
    for (name, rate, window, size) in producers() {
        let a = fx::analyze(&fx::sweep(rate), rate, 16, window, size);
        check_sweep(name, &a);
    }
}

#[test]
fn each_click_is_one_onset() {
    for (name, rate, window, size) in producers() {
        let a = fx::analyze(&fx::clicks(rate), rate, 16, window, size);
        let want = fx::click_times();
        assert_eq!(a.onsets.len(), want.len(), "{name}: {:?}", a.onsets);
        for (got, want) in a.onsets.iter().zip(&want) {
            assert!(
                (got - want).abs() <= fx::ONSET_TOLERANCE,
                "{name}: onset at {got} for the click at {want}"
            );
        }
        // Between clicks the level falls to silence.
        let r = a
            .rows
            .iter()
            .find(|r| (r.t - (want[0] + 0.25)).abs() < 1e-9)
            .unwrap();
        assert_eq!(r.level, 0.0, "{name}");
    }
}

/// Sustained music (#315): each note over the ringing of the ones before
/// is one onset, though the level hardly moves.
#[test]
fn each_sustained_note_is_one_onset() {
    for rate in [48_000, 44_100] {
        let got = fx::onsets(&fx::notes(rate), rate);
        let want = fx::note_times();
        assert_eq!(got.len(), want.len(), "{rate}: {got:?}");
        for (got, want) in got.iter().zip(&want) {
            assert!(
                (got - want).abs() <= fx::ONSET_TOLERANCE,
                "{rate}: onset at {got} for the note at {want}"
            );
        }
    }
}

/// No decision on the fixtures sits near the threshold, so a producer
/// whose FFT rounds differently finds the same onsets: every onset clears
/// it by a third, and no other frame that could be one comes within a
/// tenth of it (the sweep's nearest, as it enters the top bands, is 0.87
/// of it).
#[test]
fn the_onset_decisions_have_margin() {
    for (name, sound) in [
        ("clicks", fx::clicks(fx::RATE)),
        ("notes", fx::notes(fx::RATE)),
        ("sweep", fx::sweep(fx::RATE)),
    ] {
        let flux = fx::onset_flux(&sound, fx::RATE);
        let onsets: Vec<usize> = fx::onsets_of_flux(&flux)
            .iter()
            .map(|t| (t * audio::ROWS_PER_SECOND).round() as usize)
            .collect();
        for (i, &f) in flux.iter().enumerate() {
            let from = i.saturating_sub(audio::ONSET_MEAN_FRAMES);
            let mean = flux[from..i].iter().sum::<f64>() / audio::ONSET_MEAN_FRAMES as f64;
            let ratio = f / (audio::ONSET_FLOOR + audio::ONSET_RATIO * mean);
            let peak = flux[i.saturating_sub(audio::ONSET_HOLD_FRAMES)..i]
                .iter()
                .all(|&b| f >= b)
                && f > flux.get(i + 1).copied().unwrap_or(0.0);
            if onsets.contains(&i) {
                assert!(
                    ratio >= 1.33,
                    "{name}: the onset at frame {i} clears by {ratio}"
                );
            } else if peak {
                assert!(
                    ratio <= 0.9,
                    "{name}: frame {i} comes within {ratio} of an onset"
                );
            }
        }
    }
}

/// An onset is timed from the start of its sound at any level (#682):
/// in the music from 6 dB up to 30 dB down, every onset near a kick or a
/// hat (each on a 10 ms frame) is on it. Timed on the one scale, the
/// quiet passage's (24 dB down) came a frame late, and all of them by
/// 20 dB down.
#[test]
fn onsets_are_on_their_sounds_at_any_level() {
    let music = fx::music(fx::RATE);
    for db in [6.0, 0.0, -10.0, -20.0, -30.0] {
        let gain = 10f64.powf(db / 20.0) as f32;
        let sound: Vec<f32> = music.iter().map(|x| x * gain).collect();
        let onsets = fx::onsets(&sound, fx::RATE);
        let mut near = 0;
        for t in &onsets {
            // Kicks on the beats, hats on the off-beats: every 0.25 s.
            let off = t - (t * 4.0).round() / 4.0;
            if off.abs() < 0.03 {
                near += 1;
                assert!(off.abs() < 1e-9, "{db} dB: an onset at {t}");
            }
        }
        assert!(near >= 100, "{db} dB: {near} onsets on kicks and hats");
    }
}

/// The choice of the frame an onset is timed from has margin on the
/// fixtures the producers are checked against: the frame before rose at
/// least a quarter more than the onset frame, or at most four fifths as
/// much, so a producer whose FFT rounds differently times them alike.
#[test]
fn the_onset_times_have_margin() {
    for (name, sound) in [
        ("clicks", fx::clicks(fx::RATE)),
        ("notes", fx::notes(fx::RATE)),
        ("sweep", fx::sweep(fx::RATE)),
        ("music", fx::music(fx::RATE)),
    ] {
        let bands = fx::onset_bands(&sound, fx::RATE);
        for t in fx::onsets_of_flux(&fx::flux_of_bands(&bands)) {
            let i = (t * audio::ROWS_PER_SECOND).round() as usize;
            if i == 0 {
                continue;
            }
            let loudest = bands[i].iter().copied().fold(0.0, f64::max);
            let (before, at) = (
                fx::rise(&bands, i - 1, loudest),
                fx::rise(&bands, i, loudest),
            );
            assert!(
                before >= 1.25 * at || before <= 0.8 * at,
                "{name}: the onset at {t} rose {at}, the frame before {before}"
            );
        }
    }
}

/// The producers read the fixture from 16-bit WAV files, the reference
/// from the samples before: the onsets are the same at the same times.
#[test]
fn the_onsets_are_the_same_from_16_bit_samples() {
    for (name, rate, sound) in [
        ("clicks", fx::RATE, fx::clicks(fx::RATE)),
        ("notes", fx::RATE, fx::notes(fx::RATE)),
        ("notes @ 44.1k", 44_100, fx::notes(44_100)),
        ("sweep", fx::RATE, fx::sweep(fx::RATE)),
    ] {
        assert_eq!(
            fx::onsets(&sound, rate),
            fx::onsets(&fx::quantized(&sound), rate),
            "{name}"
        );
    }
}

#[test]
fn the_wav_writer_writes_a_header_and_samples() {
    let w = fx::wav(&[0.0, 1.0, -1.0], 48_000);
    assert_eq!(&w[..4], b"RIFF");
    assert_eq!(&w[8..16], b"WAVEfmt ");
    assert_eq!(u32::from_le_bytes(w[24..28].try_into().unwrap()), 48_000);
    assert_eq!(w.len(), 44 + 6);
    assert_eq!(i16::from_le_bytes([w[46], w[47]]), 32767);
}

/// The perceptual check, by the numbers: a 16-bar movie fed the sweep
/// through a `--signals` CSV draws one bar tallest at a time, moving left
/// to right. `PSANIM_AUDIO_FIXTURE=dir` writes the CSV and the WAV files
/// there, to look at the movie (`docs/audio.md`, "The fixture").
#[test]
fn a_sixteen_bar_movie_shows_the_sweep_moving_left_to_right() {
    let a = fx::analyze(&fx::sweep(fx::RATE), fx::RATE, 16, Window::Hann, 4096);
    let csv = a.csv();
    if let Some(dir) = std::env::var_os("PSANIM_AUDIO_FIXTURE") {
        fx::write_files(std::path::Path::new(&dir));
    }
    let signals = Signals::from_csv(&csv).unwrap();
    assert_eq!(signals.value(audio::BANDS, 9.0), Some(16.0));
    // Bar k is drawn 1 unit wide at x = k, as tall as band k (0 to 16).
    let src = "<< /Size [16 16] /Duration 16 /FPS 10 >> animation
               /scene { 1 setgray /audio.band 16 signalbank { 16 mul 0 0 1 4 -1 roll rectfill 1 0 translate } forall } def";
    let opts = Options {
        signals,
        ..Options::default()
    };
    let mut m = Movie::load(src, &opts).unwrap_or_else(|e| panic!("{e}"));
    let mut last = 0;
    for f in 1..16 {
        let t = f as f64 + 0.5;
        let frame = m.render_at(t).unwrap();
        let px = frame.premultiplied;
        // The tallest bar: the column with the most lit pixels.
        let height = |x: usize| (0..16).filter(|y| px[(y * 16 + x) * 4] > 128).count();
        let tallest = (0..16).max_by_key(|&x| (height(x), x)).unwrap();
        let want = audio::band_of(fx::sweep_hz(t), 16).unwrap();
        assert!(
            tallest.abs_diff(want) <= 1,
            "at {t} s bar {tallest}, not {want}"
        );
        assert!(tallest >= last, "the bump went back at {t} s");
        last = tallest;
    }
}

/// An event column with no marked cell is the same as no column (#827), so
/// a sound the analyzer found no beat in moves pkaudio's words the same from
/// its file as on a live host, which gives no `audio.beat`.
#[test]
fn an_event_column_with_no_events_is_no_column() {
    let a = fx::analyze(&fx::notes(fx::RATE), fx::RATE, 16, Window::Hann, 4096);
    let csv = a.csv();
    // The fixture's CSV ends in `audio.onset!`: a column more, `cell(t)` in
    // each row, and the onsets' cells left out or blank.
    let with = |name: &str, cell: &dyn Fn(f64) -> &'static str| -> String {
        let mut out = String::new();
        for (i, l) in csv.lines().enumerate() {
            let t = l.split(',').next().unwrap().parse().unwrap_or(0.0);
            let end = if i == 0 { name } else { cell(t) };
            out += &format!("{l},{end}\n");
        }
        out
    };
    let onsets = |keep: bool| -> String {
        csv.lines()
            .enumerate()
            .map(|(i, l)| {
                let (rest, last) = l.rsplit_once(',').unwrap();
                match (keep, i) {
                    (true, 0) => format!("{rest},{last}\n"),
                    (true, _) => format!("{rest},\n"),
                    (false, _) => format!("{rest}\n"),
                }
            })
            .collect()
    };
    let src = "<< /Size [8 8] /Duration 10 /FPS 20 >> animation /pkaudio use
               /scene { [ audiobeats sinceaudiobeat 0.3 beatpulse audiotempo audiobeatphase
                          0 audiobeattime 0.3 onsetpulse /audio.beat eventcount
                          /audio.beat 0 eventtime /audio.onset eventcount ] == } def";
    let movie = |csv: &str| {
        let opts = Options {
            signals: Signals::from_csv(csv).unwrap(),
            ..Options::default()
        };
        Movie::load(src, &opts).unwrap_or_else(|e| panic!("{e}"))
    };
    let said = |mut m: Movie| -> Vec<String> {
        (0..200)
            .map(|k| {
                m.render_at(k as f64 / 20.0).unwrap();
                m.take_printed().text
            })
            .collect()
    };
    let missing = said(movie(&csv));
    assert!(csv.lines().next().unwrap().ends_with("audio.onset!"));
    // The last frame has beats of pkaudio's own, and none of the file's.
    let last: Vec<f64> = missing[199]
        .trim_matches(|c: char| "[] \n".contains(c))
        .split_whitespace()
        .map(|v| v.parse().unwrap())
        .collect();
    assert!(
        last[0] > 5.0 && last[7] == 0.0 && last[8] == 1e6,
        "{last:?}"
    );
    assert_eq!(said(movie(&with("audio.beat!", &|_| ""))), missing);
    // A live host's readings and onsets, each given at its time.
    let file = Signals::from_csv(&csv).unwrap();
    let mut live = Movie::load(src, &Options::default()).unwrap();
    let (mut row, mut onset) = (0, 0);
    let level = &file.tracks[audio::LEVEL].samples;
    let heard = &file.events[audio::ONSET];
    for (k, want) in missing.iter().enumerate() {
        let t = k as f64 / 20.0;
        while row < level.len() && level[row].0 <= t {
            let at = level[row].0;
            live.record_signal(audio::LEVEL, at, level[row].1);
            live.record_signal_bank(audio::BAND, at, &file.bank(audio::BAND, at, 16));
            row += 1;
        }
        while onset < heard.len() && heard[onset] <= t {
            live.push_event(audio::ONSET, heard[onset]);
            onset += 1;
        }
        live.render_at(t).unwrap();
        assert_eq!(&live.take_printed().text, want, "live at {t}");
    }
    // One event, and the file's beats are the only ones.
    let one = with("audio.beat!", &|t| if t == 2.0 { "x" } else { "" });
    let one = &said(movie(&one))[199];
    assert!(
        one.trim_start_matches('[').trim().starts_with("1 "),
        "{one}"
    );
    // No onsets: the same, blank or missing, and nothing in their place.
    let none = said(movie(&onsets(false)));
    assert_eq!(said(movie(&onsets(true))), none);
    assert!(
        none[199].contains(" 0 1000000.0 0]") || none[199].contains(" 0 1000000 0]"),
        "{}",
        none[199]
    );
}

/// The resolution rule: a producer's bins must be narrower than its
/// narrowest band. A 2048-sample window at 48 kHz has 23 Hz bins, wider
/// than the lowest of 16 bands (40 to 58 Hz): a tone there spills into
/// the next band and its own reads low, outside the tolerance.
#[test]
fn a_window_coarser_than_the_lowest_band_cannot_meet_the_contract() {
    let e = audio::band_edges(16);
    let hz = (e[0] * e[1]).sqrt();
    let a = fx::analyze(
        &fx::tone(48_000, hz, 1.0, 0.5),
        48_000,
        16,
        Window::Blackman,
        2048,
    );
    assert!(48_000.0 / 2048.0 > e[1] - e[0]);
    assert!((a.rows[25].bands[0] - 1.0).abs() > fx::BAND_TOLERANCE);
}

// --- Waveforms (#289) ---

/// A steady sine, at both common rates: the bank starts at a rising zero
/// crossing (it is the sine from phase 0, within a sample), and banks taken
/// at other times agree, so the trace stands still.
#[test]
fn a_steady_sine_stands_still_in_the_waveform_banks() {
    for rate in [48_000u32, 44_100] {
        let step = audio::wave_step(rate as f64);
        let hz = 220.0;
        let s = fx::tone(rate, hz, fx::AMPLITUDE, 1.0);
        let (first, right) = fx::wave_bank(&s, &s, rate, rate as usize / 2);
        assert_eq!(first.len(), audio::WAVE_POINTS);
        assert_eq!(first, right, "a mono sound reads the same on both sides");
        // The sine from phase 0, each point the mean of `step` samples.
        let tau = std::f64::consts::TAU;
        let want: Vec<f64> = (0..audio::WAVE_POINTS)
            .map(|k| {
                (0..step)
                    .map(|j| fx::AMPLITUDE * (tau * hz * (k * step + j) as f64 / rate as f64).sin())
                    .sum::<f64>()
                    / step as f64
            })
            .collect();
        for (k, (a, b)) in first.iter().zip(&want).enumerate() {
            assert!(
                (a - b).abs() < fx::WAVE_STEADY_TOLERANCE,
                "{rate}: point {k} is {a}, the sine from 0 is {b}"
            );
        }
        for end in [
            rate as usize * 6 / 10,
            rate as usize * 7 / 10 + 13,
            rate as usize - 1,
        ] {
            let (other, _) = fx::wave_bank(&s, &s, rate, end);
            for (a, b) in first.iter().zip(&other) {
                assert!((a - b).abs() < fx::WAVE_STEADY_TOLERANCE, "{rate} at {end}");
            }
        }
    }
}

/// Stereo: the two banks are the two channels of one window. In antiphase
/// the mid signal is silent and has no crossing, so the window is the
/// newest; the banks are still each other's negatives.
#[test]
fn the_waveform_banks_are_the_two_channels() {
    let l = fx::tone(48_000, 330.0, 0.5, 0.5);
    let r: Vec<f32> = l.iter().map(|x| -x).collect();
    let (bl, br) = fx::wave_bank(&l, &r, 48_000, 20_000);
    assert!(bl.iter().any(|v| v.abs() > 0.4));
    for (a, b) in bl.iter().zip(&br) {
        assert_eq!(*a, -b);
    }
    // The newest window: its last point is the mean of the last 8 samples.
    let last: f64 = (20_000 - 8..20_000).map(|i| l[i] as f64).sum::<f64>() / 8.0;
    assert!((bl[audio::WAVE_POINTS - 1] - last).abs() < 1e-12);
}

/// Silence, digital or below the floor, reads exactly 0; so does the start
/// of a sound, before there is any.
#[test]
fn silence_reads_zero_in_the_waveform_banks() {
    let zero = vec![0.0; audio::WAVE_POINTS];
    for amp in [0.0, 0.0009] {
        let s = fx::tone(48_000, 1000.0, amp, 0.2);
        assert_eq!(
            fx::wave_bank(&s, &s, 48_000, 9000),
            (zero.clone(), zero.clone())
        );
    }
    let s = fx::tone(48_000, 1000.0, 0.5, 0.2);
    assert_eq!(
        fx::wave_bank(&s, &s, 48_000, 0),
        (zero.clone(), zero.clone())
    );
    let (l, _) = fx::wave_bank(&s, &s, 48_000, 9000);
    assert!(l.iter().any(|v| v.abs() > 0.1));
}

/// The stereo WAV writer: two channels, interleaved.
#[test]
fn the_stereo_wav_writer_interleaves() {
    let w = fx::wav_stereo(&[1.0, 0.0], &[-1.0, 0.5], 48_000);
    assert_eq!(u16::from_le_bytes([w[22], w[23]]), 2);
    assert_eq!(u32::from_le_bytes(w[28..32].try_into().unwrap()), 192_000);
    assert_eq!(w.len(), 44 + 8);
    let s = |i: usize| i16::from_le_bytes([w[44 + 2 * i], w[45 + 2 * i]]);
    assert_eq!((s(0), s(1), s(2), s(3)), (32767, -32767, 0, 16384));
}

/// A measurement, not a check (#315): `PSANIM_MEASURE=song.f32` (raw
/// 32-bit float mono samples at 48 kHz, as `ffmpeg -ac 1 -ar 48000 -f
/// f32le` writes them) through the reference producer and pkaudio's beat
/// rule, recorded as a live feed would; prints the onsets and beats a
/// minute and writes the beat times beside the file (and with
/// `PSANIM_MEASURE_CSV=1` the analysis, as a `--signals` CSV).
#[test]
#[ignore]
fn measure_onsets_and_beats() {
    let Some(path) = std::env::var_os("PSANIM_MEASURE") else {
        return;
    };
    let bytes = std::fs::read(&path).unwrap();
    let samples: Vec<f32> = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| f32::from_le_bytes(*c))
        .collect();
    let a = fx::analyze(&samples, fx::RATE, 16, Window::Hann, 4096);
    let seconds = samples.len() as f64 / fx::RATE as f64;
    let src = "<< /Size [8 8] /Duration 100000 /FPS 30 >> animation /pkaudio use
               /scene { audiobeats == sinceaudiobeat == } def";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let (mut row, mut onset) = (0, 0);
    let mut beat_times = Vec::new();
    let mut last = 0;
    for f in 0..(seconds * 30.0) as usize {
        let g = f as f64 / 30.0;
        // Readings arrive 50 ms after the moment they describe.
        while row < a.rows.len() && a.rows[row].t <= g - 0.05 {
            let r = &a.rows[row];
            m.record_signal_bank(audio::BAND, r.t, &r.bands);
            m.record_signal(audio::LEVEL, r.t, r.level);
            row += 1;
        }
        while onset < a.onsets.len() && a.onsets[onset] <= g - 0.03 {
            m.push_event(audio::ONSET, a.onsets[onset]);
            onset += 1;
        }
        m.render_at(g).unwrap();
        let out = m.take_output();
        let mut words = out.split_whitespace();
        let n: usize = words.next().unwrap().parse().unwrap();
        let since: f64 = words.next().unwrap().parse().unwrap();
        if n > last {
            beat_times.push(g - since);
            last = n;
        }
    }
    let per_min = |n: usize| n as f64 / seconds * 60.0;
    let gaps: Vec<f64> = beat_times.windows(2).map(|w| w[1] - w[0]).collect();
    let mut sorted = gaps.clone();
    sorted.sort_by(f64::total_cmp);
    let median = sorted.get(sorted.len() / 2).copied().unwrap_or(0.0);
    println!(
        "{}: {seconds:.1} s, {} onsets ({:.0} a minute), {} beats ({:.0} a minute), median beat gap {median:.3} s ({:.1} bpm)",
        std::path::Path::new(&path).display(),
        a.onsets.len(),
        per_min(a.onsets.len()),
        last,
        per_min(last),
        60.0 / median.max(1e-9)
    );
    let out: String = beat_times.iter().map(|t| format!("{t:.3}\n")).collect();
    std::fs::write(format!("{}.beats", path.to_string_lossy()), out).unwrap();
    if std::env::var_os("PSANIM_MEASURE_CSV").is_some() {
        std::fs::write(format!("{}.csv", path.to_string_lossy()), a.csv()).unwrap();
    }
}
