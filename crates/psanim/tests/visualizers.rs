//! The visualizers (#288): the fixture they are checked against
//! (`widgets/visualizers/fixture/music.csv`, synthetic music in the audio
//! contract's names), what pkaudio's words find in it, that they find the
//! same live as offline, and that every visualizer in `widgets/visualizers/`
//! sleeps through silence. `psanim check` of each, compact and panel, is in
//! the command line's tests (`crates/psanim-cli/tests/visualizers.rs`).

mod audio_fixture;

use std::path::{Path, PathBuf};

use audio_fixture as fx;
use psanim::{Movie, Options, Param, Signals};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Where the fixture is kept.
fn fixture_path() -> PathBuf {
    root().join("widgets/visualizers/fixture/music.csv")
}

fn fixture() -> Signals {
    Signals::from_csv(&std::fs::read_to_string(fixture_path()).unwrap()).unwrap()
}

/// Every visualizer in the folder.
fn visualizers() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root().join("widgets/visualizers"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "ps"))
        .collect();
    v.sort();
    assert!(!v.is_empty(), "no visualizers in widgets/visualizers");
    v
}

/// Writes the fixture: `scripts/gen_music_fixture.sh` runs this.
#[test]
#[ignore = "writes widgets/visualizers/fixture/music.csv; run by scripts/gen_music_fixture.sh"]
fn write_music_fixture() {
    std::fs::write(fixture_path(), fx::music_csv()).unwrap();
}

/// The committed fixture is what the generator writes, to within the
/// rounding a different maths library could cause.
#[test]
fn the_fixture_is_what_its_generator_writes() {
    let made = Signals::from_csv(&fx::music_csv()).unwrap();
    let kept = fixture();
    assert_eq!(
        made.events, kept.events,
        "onsets differ: run scripts/gen_music_fixture.sh"
    );
    assert_eq!(made.tracks.len(), kept.tracks.len());
    assert_eq!(
        kept.tracks.len(),
        18 + 2 * psanim::audio::WAVE_POINTS,
        "level, bands, 16 bands and two waveform banks"
    );
    for (name, track) in &made.tracks {
        let other = &kept.tracks[name];
        assert_eq!(track.samples.len(), other.samples.len(), "{name}");
        for (a, b) in track.samples.iter().zip(&other.samples) {
            assert!(
                a.0 == b.0 && (a.1 - b.1).abs() <= 0.002,
                "{name} at {}: {} against {}: run scripts/gen_music_fixture.sh",
                a.0,
                a.1,
                b.1
            );
        }
    }
    let end = fx::MUSIC_SECTIONS[3].2;
    assert!(kept.tracks["audio.level"].samples.last().unwrap().0 >= end - 0.05);
}

/// The fixture's waveform banks (#289): both channels, different, on the
/// music and quieter in the quiet passage; exactly 0 in silence, so a frame
/// that reads them sleeps there and not in the music.
#[test]
fn the_fixture_has_waveform_banks() {
    let s = fixture();
    let bank = |prefix: &str, t: f64| s.bank(prefix, t, psanim::audio::WAVE_POINTS);
    let peak = |t: f64| {
        bank(psanim::audio::WAVE_LEFT, t)
            .iter()
            .chain(&bank(psanim::audio::WAVE_RIGHT, t))
            .fold(0.0f64, |m, v| m.max(v.abs()))
    };
    // The loudest bank of each section, from the rows that carry them.
    let loudest = |k: usize| {
        let (_, a, b) = fx::MUSIC_SECTIONS[k];
        (0..)
            .map(|i| i as f64 * 0.27)
            .skip_while(|t| *t < a)
            .take_while(|t| *t < b)
            .map(peak)
            .fold(0.0, f64::max)
    };
    let (music, quiet) = (loudest(0), loudest(1));
    assert!(music > 0.3, "{music}");
    assert!(
        quiet < music / 4.0 && quiet > 0.0,
        "{quiet} against {music}"
    );
    assert_eq!(loudest(2), 0.0);
    assert_ne!(
        bank(psanim::audio::WAVE_LEFT, 10.2),
        bank(psanim::audio::WAVE_RIGHT, 10.2)
    );
    let mut m = probe_movie(
        s.clone(),
        "/audio.wave.l 128 signalbank 0 get pop /audio.wave.r 128 signalbank 0 get pop",
    );
    m.render_at(31.0).unwrap();
    assert!(m.unchanged_at(32.0), "{:?}", m.last_frame_reads());
    m.render_at(10.0).unwrap();
    assert!(!m.unchanged_at(10.1));
}

/// The quiet passage is the music quieter, not the music without its bass
/// (#467): the kick is a bass drum, so in the music the lowest bands are
/// at least as often above a reading of 0.08 as the highest, and 24 dB
/// down (0.4 off every band) they still are.
#[test]
fn the_quiet_passage_keeps_the_bass() {
    let s = fixture();
    let share = |k: usize, section: usize| {
        let r: Vec<f64> = s.tracks[&format!("audio.band.{k}")]
            .samples
            .iter()
            .filter(|x| in_section(x.0, section))
            .map(|x| x.1)
            .collect();
        r.iter().filter(|v| **v > 0.08).count() as f64 / r.len() as f64
    };
    let lows = |sec: usize| (0..2).map(|k| share(k, sec)).fold(1.0, f64::min);
    let highs = |sec: usize| (12..16).map(|k| share(k, sec)).fold(0.0, f64::max);
    for sec in [0, 1] {
        assert!(
            lows(sec) >= highs(sec),
            "section {sec}: bands 0-1 above 0.08 at least {:.2} of the time, bands 12-15 at most {:.2}",
            lows(sec),
            highs(sec)
        );
    }
    assert!(lows(1) > 0.1, "{}", lows(1));
}

/// Ink places each bloom's colour against the beats before it (#483): over
/// the fixture, whose kick puts every beat's sound low on the spectrum, the
/// blooms in the music still take inks from both ends of the span and the
/// middle, and a bloom keeps its ink while it is on the page.
#[test]
fn ink_varies_its_colour_over_a_drum_heavy_mix() {
    let path = root().join("widgets/visualizers/ink.ps");
    // Each bloom prints its beat's number and its place (bn age lv p bloom).
    let src = std::fs::read_to_string(&path).unwrap()
        + "\n/bloom { 4 2 roll pop =only ( ) print = pop } def\n";
    let mut opts = Options {
        signals: fixture(),
        ..Options::default()
    };
    opts.params.insert("Compact".into(), Param::Number(0.0));
    let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"));
    let mut places = Vec::new();
    // Between kicks: a bloom's ink is read up to 60 ms after its beat (at
    // most now), so in its first two frames it may still move, and since
    // the fixture's beats are on its kicks (#485) a whole second lands
    // just after one.
    for t in [6.25, 9.25, 12.25, 15.25, 18.25, 21.25] {
        let now = read(&mut m, t);
        let later = read(&mut m, t + 1.0);
        for b in now.chunks(2) {
            places.push(b[1]);
            if let Some(l) = later.chunks(2).find(|l| l[0] == b[0]) {
                assert_eq!(l[1], b[1], "bloom {} changed its ink after {t}", b[0]);
            }
        }
    }
    assert!(places.len() > 40, "{} blooms", places.len());
    assert!(places.iter().all(|p| (0.0..=1.0).contains(p)), "{places:?}");
    for (lo, hi) in [(0.0, 0.25), (0.375, 0.625), (0.75, 1.0)] {
        assert!(
            places.iter().any(|p| (lo..=hi).contains(p)),
            "no bloom placed in {lo}..{hi}: {places:?}"
        );
    }
}

/// Ink over the fixture, its `bloom` replaced by one that prints each
/// bloom's age and place (bn age lv p bloom) and draws nothing.
fn ink_probe() -> Movie {
    let src = std::fs::read_to_string(root().join("widgets/visualizers/ink.ps")).unwrap()
        + "\n/bloom { 4 2 roll exch pop =only ( ) print = pop } def\n";
    let mut opts = Options {
        signals: fixture(),
        ..Options::default()
    };
    opts.params.insert("Compact".into(), Param::Number(0.0));
    Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"))
}

/// Ink sets a bloom only against the beats before it that were about as
/// loud (#566): the quiet passage sits lower on the spectrum than the
/// music, so set against it the first beats after the silence were all at
/// the cool end (0.56 to 1). Now they take inks from the warm half too.
#[test]
fn ink_does_not_colour_a_change_of_level() {
    let mut m = ink_probe();
    let now = read(&mut m, 37.9);
    // The blooms of the music after the silence (34 s on): younger than 3.9 s.
    let after: Vec<f64> = now.chunks(2).filter(|b| b[0] < 3.9).map(|b| b[1]).collect();
    assert!(after.len() >= 6, "{now:?}");
    let low = after.iter().copied().fold(1.0, f64::min);
    assert!(
        low < 0.45,
        "the first beats after the silence all sit at the cool end: {after:?}"
    );
}

/// A quiet note's small bloom goes sooner than a big one (#566), so the
/// quiet passage's dots are gone by the time ink's page stills in the
/// silence (2.2 s in), instead of staying on it as specks: the still page
/// is the paper.
#[test]
fn ink_leaves_no_specks_through_a_silence() {
    let path = root().join("widgets/visualizers/ink.ps");
    let mut m = load_visualizer(&path, false, None, fixture());
    let f = m.render_at(31.0).unwrap();
    let px = f.premultiplied;
    let paper = [px[0], px[1], px[2]];
    let marked = px
        .chunks(4)
        .filter(|p| (0..3).any(|c| p[c].abs_diff(paper[c]) > 4))
        .count();
    assert_eq!(marked, 0, "pixels off the paper in the silence");
}

/// Without a producer of waveforms (the browser's feed, an analyzer that
/// gives none), the banks read 128 zeros, `hassignal` says they are absent,
/// and the frame sleeps; set as a host sets them, they are present, and a
/// frame sleeps until a member changes.
#[test]
fn absent_waveform_banks_read_zero_and_sleep() {
    let expr = "/audio.wave.l.0 hassignal = /audio.wave.l 128 signalbank dup length = 0 exch { add } forall =";
    let mut m = probe_movie(Signals::default(), expr);
    assert_eq!(read(&mut m, 1.0), vec![0.0, 128.0, 0.0]);
    assert!(m.unchanged_at(2.0));
    let mut bank = vec![0.0; psanim::audio::WAVE_POINTS];
    bank[5] = 0.5;
    m.set_signal_bank(psanim::audio::WAVE_LEFT, &bank);
    assert!(!m.unchanged_at(2.0));
    assert_eq!(read(&mut m, 2.0), vec![1.0, 128.0, 0.5]);
    m.set_signal_bank(psanim::audio::WAVE_LEFT, &bank);
    assert!(m.unchanged_at(3.0), "the same values again");
    bank[127] = -0.25;
    m.set_signal_bank(psanim::audio::WAVE_LEFT, &bank);
    assert!(!m.unchanged_at(3.0));
}

/// A movie whose scene prints what `expr` gives.
fn probe_movie(signals: Signals, expr: &str) -> Movie {
    let src = format!(
        "<< /Size [8 8] /Duration 40 /FPS 30 >> animation /pkaudio use
         /scene {{ {expr} }} def"
    );
    let opts = Options {
        signals,
        ..Options::default()
    };
    Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{e}"))
}

/// The numbers `m` prints at time `t`.
fn read(m: &mut Movie, t: f64) -> Vec<f64> {
    m.take_output();
    m.render_at(t).unwrap_or_else(|e| panic!("{e}"));
    m.take_output()
        .split_whitespace()
        .map(|w| match w {
            "true" => 1.0,
            "false" => 0.0,
            _ => w.parse().unwrap(),
        })
        .collect()
}

const COUNT_SINCE: &str = "audiobeats = sinceaudiobeat =";

/// The beats the words find, frame by frame: the times they land at, from
/// `audiobeats` and `sinceaudiobeat`.
fn beat_times(m: &mut Movie, frames: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut times = Vec::new();
    let mut last = 0.0;
    for t in frames {
        let r = read(m, t);
        assert!(
            r[0] >= last,
            "the count went down at {t}: {} after {last}",
            r[0]
        );
        if r[0] > last {
            assert_eq!(r[0], last + 1.0, "two beats in one frame at {t}");
            times.push(t - r[1]);
            last = r[0];
        }
    }
    times
}

/// The fixture's frames at 30 fps.
fn frames() -> impl Iterator<Item = f64> {
    (0..(38 * 30)).map(|f| f as f64 / 30.0)
}

fn on_beat(t: f64) -> bool {
    ((t * 2.0) - (t * 2.0).round()).abs() < 0.02
}

fn in_section(t: f64, k: usize) -> bool {
    t >= fx::MUSIC_SECTIONS[k].1 && t < fx::MUSIC_SECTIONS[k].2
}

/// How far `t` is from the nearest kick (every half second).
fn off_kick(t: f64) -> f64 {
    ((t * 2.0) - (t * 2.0).round()).abs() / 2.0
}

/// On the fixture's music the beats are the kicks (#315): the first few
/// are onsets on accents (the hats a quarter-beat after each are onsets
/// too, but no accent and within the gap), then the beats follow the
/// tempo, a beat a half second, kept on the kicks through the quiet
/// passage. Silence has none.
#[test]
fn the_beats_of_the_music_are_its_kicks() {
    let s = fixture();
    let onsets = s.events["audio.onset"].clone();
    // The fixture has hats among its onsets, so the rule has work to do.
    assert!(
        onsets.iter().filter(|t| !on_beat(**t)).count() >= 40,
        "{onsets:?}"
    );
    let mut m = probe_movie(s, COUNT_SINCE);
    let beats = beat_times(&mut m, frames());
    // The first kick, after the silent lead-in (#485), is a beat: it rises
    // over the silence. (A sound at the very first reading is one too,
    // #519: src/listen.rs tests that.)
    assert_eq!(beats.first(), Some(&fx::MUSIC_LEAD_IN), "{beats:?}");
    for &b in &beats {
        let near = if b < 8.0 { 0.08 } else { 0.035 };
        assert!(off_kick(b) < near, "a beat off the kick at {b}");
    }
    for w in beats.windows(2) {
        if in_section(w[0], 0) && w[0] > 4.0 && w[1] < 22.0 {
            assert!(
                (w[1] - w[0] - 0.5).abs() < 0.03,
                "a beat a half second: {w:?}"
            );
        }
    }
    let count = |k: usize| beats.iter().filter(|b| in_section(**b, k)).count();
    assert!(
        (40..=44).contains(&count(0)),
        "a kick of 22 s at 120 bpm: {}",
        count(0)
    );
    assert!(
        count(1) >= 10,
        "the quiet passage keeps its kicks: {}",
        count(1)
    );
    // None in the silence: not even the one the tempo would place just
    // after the music stops (#330).
    assert_eq!(count(2), 0, "silence");
    assert!(count(3) >= 6, "{}", count(3));
    // The quiet passage's hats are onsets too.
    assert!(onsets.iter().any(|t| in_section(*t, 1) && !on_beat(*t)));
}

/// Fed as a live host feeds it (each reading recorded when it arrives,
/// some 45 ms after the moment it describes; each onset when it is
/// heard), the words find the beats the CSV gives and never take one back.
#[test]
fn live_beats_are_the_offline_beats() {
    let s = fixture();
    let offline = beat_times(&mut probe_movie(s.clone(), COUNT_SINCE), frames());
    let mut m = probe_movie(Signals::default(), COUNT_SINCE);
    let level = &s.tracks["audio.level"].samples;
    let bands: Vec<&Vec<(f64, f64)>> = (0..16)
        .map(|k| &s.tracks[&format!("audio.band.{k}")].samples)
        .collect();
    let onsets = &s.events["audio.onset"];
    let (mut r, mut o) = (0, 0);
    let lag = 0.045;
    let mut live = Vec::new();
    let mut last = 0.0;
    for t in frames() {
        while r < level.len() && level[r].0 + lag <= t {
            m.record_signal("audio.level", level[r].0, level[r].1);
            let row: Vec<f64> = bands.iter().map(|b| b[r].1).collect();
            m.record_signal_bank("audio.band", level[r].0, &row);
            r += 1;
        }
        while o < onsets.len() && onsets[o] <= t {
            m.push_event("audio.onset", onsets[o]);
            o += 1;
        }
        let v = read(&mut m, t);
        assert!(v[0] >= last, "live, the count went down at {t}");
        if v[0] > last {
            live.push(t - v[1]);
            last = v[0];
        }
    }
    assert_eq!(live.len(), offline.len());
    for (a, b) in live.iter().zip(&offline) {
        assert!((a - b).abs() < 1e-6, "live {a}, offline {b}");
    }
}

/// A feed longer than the readings a level keeps: once the oldest are let
/// go, the count still never goes down.
#[test]
fn the_count_never_goes_down_when_readings_are_let_go() {
    let mut m = probe_movie(Signals::default(), "audiobeats =");
    let cap = Signals::MAX_RECORDED;
    let mut last = 0.0;
    let mut k = 0usize;
    // Readings every 10 ms, loud and soft by turns of a second; an onset
    // every 0.25 s, so half pass the level and half of those the gap.
    while k < cap + cap / 4 {
        for _ in 0..2000 {
            let t = k as f64 * 0.01;
            let loud = (t as u64).is_multiple_of(2);
            m.record_signal("audio.level", t, if loud { 0.8 } else { 0.1 });
            if k.is_multiple_of(25) {
                m.push_event("audio.onset", t);
            }
            k += 1;
        }
        let v = read(&mut m, k as f64 * 0.01)[0];
        assert!(v >= last, "{v} after {last} at reading {k}");
        last = v;
    }
    assert!(last > 1000.0, "{last}");
}

/// Analyzed beats (`audio.beat`) win over the live rule.
#[test]
fn analyzed_beats_are_the_beats() {
    let mut s = fixture();
    s.events.insert("audio.beat".into(), vec![1.0, 3.0]);
    let mut m = probe_movie(s, "audiobeats = sinceaudiobeat = 2 audiopattern =");
    // Two beats are the first pattern of two; the third starts the next
    // (#519: the pattern is the count less one).
    assert_eq!(read(&mut m, 3.5), vec![2.0, 0.5, 0.0]);
    let mut s = fixture();
    s.events.insert("audio.beat".into(), vec![1.0, 2.0, 3.0]);
    let mut m = probe_movie(s, "2 audiopattern =");
    assert_eq!(read(&mut m, 0.5), vec![0.0]);
    assert_eq!(read(&mut m, 2.5), vec![0.0]);
    assert_eq!(read(&mut m, 3.5), vec![1.0]);
    // Their tempo, from the third beat (#330).
    let mut s = fixture();
    s.events
        .insert("audio.beat".into(), vec![1.0, 1.5, 2.0, 2.5]);
    let mut m = probe_movie(s, "audiotempo = audiobeatphase =");
    assert_eq!(read(&mut m, 1.75), vec![0.0, 0.0]);
    assert_eq!(read(&mut m, 2.75), vec![120.0, 0.5]);
    assert_eq!(read(&mut m, 3.6), vec![0.0, 0.0], "two periods with none");
}

/// A frame that reads the beats lists every input they depend on (#330):
/// the onsets, the producer's beats, the bands and the level.
#[test]
fn the_beats_read_summary_names_their_inputs() {
    let mut m = probe_movie(fixture(), "0.2 beatpulse pop");
    m.render_at(10.0).unwrap();
    let r = m.last_frame_reads().unwrap();
    assert_eq!(r.events, vec!["audio.beat", "audio.onset"]);
    assert_eq!(r.signals, vec!["audio.band", "audio.level"]);
    let mut m = probe_movie(fixture(), "16 bandgains pop");
    m.render_at(10.0).unwrap();
    assert_eq!(
        m.last_frame_reads().unwrap().signals,
        vec!["audio.band", "audio.level"]
    );
}

/// Silence is quiet after a second and a half; the music and the quiet
/// passage are not; nothing at all is quiet. The pulses rest at 0.
#[test]
fn quiet_is_silence_held() {
    let expr = "audioquiet = 0.2 beatpulse = 0.2 onsetpulse = 8 audiopattern =";
    let mut m = probe_movie(fixture(), expr);
    assert_eq!(read(&mut m, 10.0)[0], 0.0);
    assert_eq!(
        read(&mut m, 25.0)[0],
        0.0,
        "the quiet passage is not silence"
    );
    assert_eq!(read(&mut m, 28.5)[0], 0.0, "not yet");
    let v = read(&mut m, 30.0);
    assert_eq!(&v[..3], &[1.0, 0.0, 0.0]);
    assert!(v[3] >= 6.0, "{v:?}");
    assert_eq!(read(&mut m, 34.5)[0], 0.0);
    // A beat's pulse falls straight over 0.2 s from the beat.
    let since = read(&mut probe_movie(fixture(), "sinceaudiobeat ="), 10.1)[0];
    assert!(since < 0.2, "{since}");
    assert!((read(&mut m, 10.1)[1] - (1.0 - since / 0.2)).abs() < 1e-9);
    let mut none = probe_movie(Signals::default(), expr);
    assert_eq!(read(&mut none, 1.0), vec![1.0, 0.0, 0.0, 0.0]);
}

/// The held words: an instant rise, a straight fall, the gate.
#[test]
fn held_bands_rise_at_once_and_fall_in_time() {
    let mut s = Signals::default();
    s.tracks.insert(
        "audio.band.3".into(),
        psanim::signals::Track {
            samples: vec![(0.0, 0.0), (0.99, 0.0), (1.0, 1.0), (1.01, 0.0)],
            ..Default::default()
        },
    );
    let mut m = probe_movie(
        s,
        "3 4 0.04 bandheld = 16 4 0.04 bandsheld 3 get = 0.04 gatelevel =",
    );
    assert_eq!(read(&mut m, 1.0), vec![1.0, 1.0, 0.0]);
    // 0.08 s later: the reading 0.08 s ago weighs half, through the gate.
    let half = (0.5 - 0.08) / (1.0 - 0.08);
    let v = read(&mut m, 1.08);
    assert!((v[0] - half).abs() < 1e-6, "{v:?}");
    assert_eq!(read(&mut m, 1.2)[0], 0.0, "fallen after 0.16 s");
}

/// heldbetween (#330): a grid of past readings, gated, each held and
/// falling to 1/e over the hold; before the movie began, 0. audiorule
/// reads a rule back.
#[test]
fn held_between_holds_a_grid_of_the_past() {
    let mut s = Signals::default();
    s.tracks.insert(
        "audio.band.3".into(),
        psanim::signals::Track {
            samples: vec![
                (0.0, 1.0),
                (0.01, 0.0),
                (0.99, 0.0),
                (1.0, 1.0),
                (1.01, 0.0),
            ],
            ..Default::default()
        },
    );
    let mut m = probe_movie(
        s,
        "/audio.band.3 0.98 1.06 5 0.04 heldbetween { = } forall \
         /audio.band.3 -0.02 0 2 0 heldbetween { = } forall \
         /Gate audiorule = << /Gate 0.2 >> audiorules /Gate audiorule = << /Gate 0.08 >> audiorules",
    );
    let v = read(&mut m, 2.0);
    let fall = (-0.5f64).exp();
    let want = [
        0.0,
        1.0,
        fall,
        fall * fall,
        fall * fall * fall,
        0.0,
        1.0,
        0.08,
        0.2,
    ];
    assert_eq!(v.len(), want.len(), "{v:?}");
    for (g, w) in v.iter().zip(want) {
        assert!((g - w).abs() < 1e-9, "{v:?}");
    }
    let mut bad = probe_movie(Signals::default(), "/Gat audiorule");
    let err = bad.render_at(1.0).expect_err("no such rule");
    assert!(err.to_string().contains("not a rule"), "{err}");
}

/// The eased stop (#351): `windphase` is `audiophase` while the sound
/// plays, goes on past it over the quiet hold without ever stepping back,
/// arrives at the very phase `audiophase` stopped at, and once quiet reads
/// nothing that keeps a frame awake.
#[test]
fn wind_phase_coasts_to_where_audiophase_stops() {
    let expr = "/audio.level 0.4 1 windphase = /audio.level 0.4 1 audiophase = \
                /audio.level 0.4 1 now windphaseat = audioquiet =";
    let mut m = probe_movie(fixture(), expr);
    let v = read(&mut m, 10.0);
    assert_eq!(v[0], v[1], "while the music plays it is audiophase: {v:?}");
    assert_eq!(v[0], v[2], "and windphaseat now is windphase: {v:?}");
    // Through the fixture's fall into silence, frame by frame.
    let mut last = f64::MIN;
    let mut stopped = None;
    let mut ahead = false;
    for f in (27 * 30)..(32 * 30) {
        let v = read(&mut m, f as f64 / 30.0);
        assert!(v[0] >= last, "it stepped back at frame {f}: {v:?}");
        last = v[0];
        if v[3] == 1.0 {
            stopped.get_or_insert(v[0]);
            assert!(
                (v[0] - v[1]).abs() < 1e-9,
                "once quiet it is where audiophase stopped: {v:?}"
            );
        } else if v[0] > v[1] {
            ahead = true;
        }
    }
    assert!(ahead, "over the hold it runs ahead of audiophase");
    let stopped = stopped.expect("the fixture falls quiet");
    assert_eq!(read(&mut m, 33.0)[0], stopped);
    // A hold of 0 stops at once: windphase is audiophase.
    let mut z = probe_movie(
        fixture(),
        "<< /QuietFor 0 >> audiorules /audio.level 0.4 1 windphase = /audio.level 0.4 1 audiophase =",
    );
    let v = read(&mut z, 28.5);
    assert_eq!(v[0], v[1], "{v:?}");
    assert!(v[0] > 20.0, "it counted the music: {v:?}");
    // Under a hold shorter than the time between two readings too (#701),
    // through the fall into silence a millisecond at a time: never back,
    // never behind audiophase, and at its stop once quiet, asleep.
    for hold in ["0", "0.005"] {
        let mut z = probe_movie(
            fixture(),
            &format!(
                "<< /QuietFor {hold} >> audiorules /audio.level 0.4 1 windphase = \
                 /audio.level 0.4 1 audiophase = audioquiet ="
            ),
        );
        let (mut last, mut quiet) = (f64::MIN, false);
        for f in 27_500..28_500 {
            let v = read(&mut z, f64::from(f) * 0.001);
            assert!(v[0] >= last, "hold {hold}: back at {f} ms: {last} {v:?}");
            assert!(v[0] >= v[1] - 1e-9, "hold {hold}: behind at {f} ms: {v:?}");
            last = v[0];
            quiet = v[2] == 1.0;
            assert!(!quiet || (v[0] - v[1]).abs() < 1e-9, "{hold}, {f}: {v:?}");
        }
        assert!(quiet, "the fixture falls quiet");
        assert!(z.unchanged_at(33.0), "{:?}", z.last_frame_reads());
    }
    let mut q = probe_movie(fixture(), "/audio.level 0.4 1 windphase =");
    q.render_at(31.0).unwrap();
    assert!(q.unchanged_at(33.5), "{:?}", q.last_frame_reads());
}

/// The rise (#351): 1 in the music, 0 and asleep in a quiet, and straight
/// up from 0 over d seconds when the music comes back.
#[test]
fn audio_rise_comes_up_over_its_time_after_a_quiet() {
    let mut m = probe_movie(fixture(), "0.3 audiorise =");
    assert!((read(&mut m, 10.0)[0] - 1.0).abs() < 1e-9);
    assert_eq!(read(&mut m, 31.0), vec![0.0]);
    assert!(m.unchanged_at(33.0), "{:?}", m.last_frame_reads());
    // The first frame of sound after the quiet, then up to 1 by 0.3 s on.
    let back = frames()
        .find(|&t| t > 33.0 && read(&mut m, t)[0] > 0.0)
        .expect("the music comes back");
    let mut last = 0.0;
    for k in 0..12 {
        let u = read(&mut m, back + k as f64 / 30.0)[0];
        assert!(u >= last, "it fell at {k}: {u} after {last}");
        last = u;
    }
    assert!(read(&mut m, back + 0.05)[0] < 1.0, "not at once");
    assert!((read(&mut m, back + 0.35)[0] - 1.0).abs() < 1e-9);
    // Any d starts at 0 (#383): a quiet that ended 0.2 s after audioquiet
    // turned true, with d of 1 s (a rise measured from the clock's stop
    // would start at 0.8).
    let mut s = Signals::default();
    for k in 0..=1200 {
        let t = k as f64 * 0.01;
        s.record(
            "audio.level",
            t,
            if !(5.0..6.7).contains(&t) { 0.5 } else { 0.0 },
        );
    }
    let mut short = probe_movie(s, "1 audiorise =");
    assert_eq!(read(&mut short, 6.55)[0], 0.0);
    assert!(short.unchanged_at(6.65), "{:?}", short.last_frame_reads());
    assert_eq!(read(&mut short, 6.7)[0], 0.0);
    assert!((read(&mut short, 7.2)[0] - 0.5).abs() < 1e-9);
    assert_eq!(read(&mut short, 7.7)[0], 1.0);
    assert!(short.unchanged_at(9.0), "settled, a frame sleeps");
    // A /QuietFor shorter than the time between readings (#802): steady
    // sound is up, and the quiet begins with its first reading.
    for hold in ["1.5", "0.05", "0.005", "0"] {
        let mut s = Signals::default();
        for k in 0..=200 {
            s.record(
                "audio.level",
                k as f64 * 0.01,
                if k < 100 { 0.8 } else { 0.0 },
            );
        }
        let expr = format!("<< /QuietFor {hold} >> audiorules 0.3 audiorise =");
        let mut m = probe_movie(s, &expr);
        assert_eq!(read(&mut m, 0.9), vec![1.0], "/QuietFor {hold}");
        assert!(
            (read(&mut m, 0.15)[0] - 0.5).abs() < 1e-9,
            "/QuietFor {hold}"
        );
        let after = read(&mut m, 1.9)[0];
        assert_eq!(after, if hold == "1.5" { 1.0 } else { 0.0 }, "{hold}");
    }
    let mut bad = probe_movie(fixture(), "0 audiorise");
    let err = bad.render_at(1.0).expect_err("0 seconds");
    assert!(err.to_string().contains("above 0"), "{err}");
}

/// The lifts (#328): the loudest band 1, none past /BandLift, a quiet
/// band lifted to clear the gate, and still through silence, so a frame
/// that reads them sleeps; a frame in the music does not.
#[test]
fn band_gains_lift_the_quiet_bands_and_sleep_in_silence() {
    let expr = "16 bandgains { = } forall 16 10 bandgainsat 0 get = 0.05 4 liftlevel =";
    let mut m = probe_movie(fixture(), expr);
    let v = read(&mut m, 10.0);
    assert_eq!(v.len(), 18);
    let gains = &v[..16];
    assert!(gains.iter().all(|g| (1.0..=4.0).contains(g)), "{gains:?}");
    assert!(gains.contains(&1.0), "{gains:?}");
    assert_eq!(v[16], gains[0], "at now, bandgainsat is bandgains");
    // 0.05 is under the gate; lifted four times it clears it.
    assert!((v[17] - (0.2 - 0.08) / 0.92).abs() < 1e-9, "{v:?}");
    m.render_at(31.0).unwrap();
    assert!(m.unchanged_at(33.5), "{:?}", m.last_frame_reads());
    m.render_at(10.0).unwrap();
    assert!(!m.unchanged_at(10.5));
    let mut bad = probe_movie(fixture(), "0 bandgains");
    let err = bad.render_at(1.0).expect_err("0 bands");
    assert!(err.to_string().contains("1 to 64"), "{err}");
}

/// Mistakes in the rules are errors that say what is wrong.
#[test]
fn bad_rules_are_explained() {
    for (rules, want) in [
        ("<< /Gat 0.1 >>", "not a rule"),
        ("<< /Gate (x) >>", "wants a number"),
        ("[ ]", "takes a dictionary"),
        ("<< /QuietFor -1 >>", "wants 0 or more"),
        ("<< /Gate 1 >>", "below 1"),
        ("<< /BandLift 0.5 >>", "/BandLift wants 1 or more"),
        ("<< /BandEven 2 >>", "/BandEven wants 0 to 1"),
    ] {
        let src =
            format!("<< /Size [8 8] >> animation /pkaudio use {rules} audiorules /scene {{ }} def");
        let err = Movie::load(&src, &Options::default())
            .map(|_| ())
            .expect_err(rules);
        assert!(err.to_string().contains(want), "{rules}: {err}");
    }
}

/// `vizsize` (#352): the panel's canvas for a shape, the short side kept,
/// the long side rounded to whole units; 2:1 is the panel's own 360 by 180.
#[test]
fn vizsize_keeps_the_short_side_and_fits_the_shape() {
    for (aspect, want) in [
        ("2", (360, 180)),
        ("1.777778", (320, 180)),
        ("1.6", (288, 180)),
        ("2.388889", (430, 180)),
        ("1", (180, 180)),
        ("0.5625", (180, 320)),
        ("10", (900, 180)),
        ("0.01", (180, 900)),
    ] {
        let src = format!(
            "/pkaudio use << /Size {aspect} 180 vizsize /Duration 1 >> animation /scene {{ }} def"
        );
        let m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{aspect}: {e}"));
        assert_eq!((m.meta().width, m.meta().height), want, "{aspect}");
    }
    for (args, want) in [
        ("0 180", "the aspect"),
        ("-1 180", "the aspect"),
        ("2 0", "the short side"),
        ("(wide) 180", "takes the aspect and the short side"),
        ("2 /tall", "takes the aspect and the short side"),
    ] {
        let src = format!("/pkaudio use << /Size {args} vizsize >> animation /scene {{ }} def");
        let err = Movie::load(&src, &Options::default())
            .map(|_| ())
            .expect_err(args);
        assert!(err.to_string().contains(want), "{args}: {err}");
    }
}

/// Visualizers placed side by side (the showcase) each run by the rules
/// their own file set: a component's `audiorules` is its own, and the
/// movie's stand for a component that sets none.
#[test]
fn each_component_keeps_its_own_audio_rules() {
    let rule = "/Gate audiorule = /BandEven audiorule =";
    let src = format!(
        "<< /Size [8 8] /Duration 4 >> animation /pkaudio use
         << /Gate 0.2 >> audiorules
         /a << /Setup {{ /pkaudio use << /Gate 0.3 /BandEven 0.5 >> audiorules }} /Scene {{ {rule} }} >> component
         /b << /Setup {{ /pkaudio use << /Gate 0.4 >> audiorules }} /Scene {{ {rule} }} >> component
         /c << /Setup {{ /pkaudio use }} /Scene {{ {rule} }} >> component
         /scene {{ {rule} /a << >> place /b << >> place /c << >> place {rule} }} def"
    );
    let mut m = Movie::load(&src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        read(&mut m, 1.0),
        [0.2, 1.0, 0.3, 0.5, 0.4, 1.0, 0.2, 1.0, 0.2, 1.0]
    );
}

/// A visualizer, compact or the panel, with `/Aspect` set when `aspect` is
/// given (#352).
fn load_visualizer(path: &Path, compact: bool, aspect: Option<f64>, signals: Signals) -> Movie {
    let mut opts = Options {
        signals,
        ..Options::default()
    };
    opts.params.insert(
        "Compact".into(),
        Param::Number(if compact { 1.0 } else { 0.0 }),
    );
    if let Some(a) = aspect {
        opts.params.insert("Aspect".into(), Param::Number(a));
    }
    let src = std::fs::read_to_string(path).unwrap();
    let mut m = Movie::load(&src, &opts).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    m.set_option_check(true);
    assert_eq!(
        m.setup_warnings(),
        Vec::<String>::new(),
        "{}",
        path.display()
    );
    // The showcase gives all its solos the same names, on purpose (#793).
    assert_eq!(m.param_notes(), Vec::<String>::new(), "{}", path.display());
    m
}

/// Every visualizer, compact and panel, has the two sizes the hosts give
/// it and sleeps through silence: a frame in the fixture's silence would
/// draw the same a second later, so a live host draws nothing until the
/// sound comes back (`Movie::unchanged_at`).
#[test]
fn every_visualizer_sleeps_through_silence() {
    // The showcase changes scene on its own clock, so it never sleeps; it
    // only places the others, which do.
    for path in visualizers()
        .into_iter()
        .filter(|p| !p.ends_with("showcase.ps"))
    {
        // A visualizer that lays itself out to a shape (/Aspect, #352)
        // sleeps at a wide and a tall one too; the menu bar's view keeps
        // its size whatever /Aspect says.
        let fills = std::fs::read_to_string(&path)
            .unwrap()
            .contains("/Aspect 2 param");
        let mut shapes = vec![(true, None, (40, 20)), (false, None, (360, 180))];
        if fills {
            shapes.extend([
                (true, Some(16.0 / 9.0), (40, 20)),
                (false, Some(16.0 / 9.0), (320, 180)),
                (false, Some(21.0 / 9.0), (420, 180)),
                (false, Some(9.0 / 16.0), (180, 320)),
            ]);
        }
        for (compact, aspect, want) in shapes {
            let name = format!("{} (compact {compact}, aspect {aspect:?})", path.display());
            let mut m = load_visualizer(&path, compact, aspect, fixture());
            let size = (m.meta().width, m.meta().height);
            assert_eq!(size, want, "{name}");
            let asleep = m
                .render_at(31.0)
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .premultiplied
                .to_vec();
            assert!(
                m.unchanged_at(32.0),
                "{name} does not sleep in silence: it reads {:?}",
                m.last_frame_reads()
            );
            // And it is right to: the picture a second later is the same.
            let later = m.render_at(32.0).unwrap().premultiplied.to_vec();
            assert!(asleep == later, "{name} slept, but its picture moved");
            m.render_at(10.0).unwrap();
            assert!(!m.unchanged_at(10.5), "{name} sleeps through music");
            let src = std::fs::read_to_string(&path).unwrap();
            assert_eq!(m.option_warnings(&src), [""; 0], "{name}");
        }
    }
}

/// The visualizers the issue named lay themselves out to the shape a host
/// passes (#352); `docs/widgets-guide/writing.md`, "The shape", lists the
/// rest and why.
#[test]
fn the_named_visualizers_fill_the_shape() {
    let filling: Vec<String> = visualizers()
        .iter()
        .filter(|p| {
            std::fs::read_to_string(p)
                .unwrap()
                .contains("/Aspect 2 param")
        })
        .map(|p| p.file_stem().unwrap().to_string_lossy().into_owned())
        .collect();
    for want in [
        "bars",
        "spectrum",
        "starfield",
        "synthwave",
        "tunnel",
        "harmonograph",
        "ink",
        "orrery",
        "fractal",
    ] {
        assert!(filling.iter().any(|f| f == want), "{want} takes /Aspect");
    }
    let docs = std::fs::read_to_string(root().join("docs/widgets-guide/writing.md")).unwrap();
    let start = docs
        .find("**The shape.**")
        .expect("writing.md has \"The shape\"");
    let section = &docs[start..start + docs[start..].find("\n\n**").unwrap_or(docs.len() - start)];
    for p in visualizers() {
        let name = p.file_stem().unwrap().to_string_lossy().into_owned();
        assert!(
            section.contains(&format!("`{name}`")),
            "writing.md, \"The shape\", says whether {name} fills"
        );
    }
}

/// The showcase lays itself out to the shape too (#387): its panel is the
/// shape, and a solo is a second instance made at it, so neon (the first)
/// fills the screen to its left edge instead of standing letterboxed.
#[test]
fn the_showcase_takes_the_shape_and_its_solos_fill_it() {
    let path = root().join("widgets/visualizers/showcase.ps");
    for (aspect, want) in [
        (None, (360, 180)),
        (Some(16.0 / 9.0), (320, 180)),
        (Some(9.0 / 16.0), (180, 320)),
    ] {
        let mut m = load_visualizer(&path, false, aspect, fixture());
        assert_eq!((m.meta().width, m.meta().height), want, "{aspect:?}");
        // 12 s in: neon's solo, past the zoom in from the grid. Its wall
        // reaches the top and the bottom rows, where a 2:1 picture fitted
        // into the shape would leave bars.
        let f = m.render_at(12.0).unwrap();
        let (w, h) = (want.0 as usize, want.1 as usize);
        for y in [1, h - 2] {
            let lit = (0..w)
                .filter(|x| {
                    f.premultiplied[(y * w + x) * 4..(y * w + x) * 4 + 3]
                        .iter()
                        .any(|&c| c > 8)
                })
                .count();
            assert!(
                lit > w / 2,
                "{aspect:?}: neon's wall fills row {y} ({lit} of {w})"
            );
        }
    }
    // The menu bar keeps 40 by 20.
    let m = load_visualizer(&path, true, Some(16.0 / 9.0), fixture());
    assert_eq!((m.meta().width, m.meta().height), (40, 20));
}

/// One caption rule for every solo (#450): the name sits in the screen's
/// safe area, the same place for a solo that keeps its 2:1 centred between
/// bars (the pets) as for one that fills the screen (the tunnel), and clear
/// of harmonograph's ratio in its own bottom-left corner.
#[test]
fn the_showcase_names_every_solo_in_one_place() {
    let path = root().join("widgets/visualizers/showcase.ps");
    // The caption's amber bar, `1 0.79 0.3`, 18 pixels in from the left.
    let amber = |px: &[u8], w: usize, x: usize, y: usize| {
        let p = &px[(y * w + x) * 4..(y * w + x) * 4 + 3];
        p[0] > 200 && p[1] > 150 && p[2] < 120
    };
    // (shape, panel size, the bar's rows): 18 pixels up from the bottom,
    // 42 units tall at the caption's scale (0.82 at 9:16, 1 at 16:9).
    for (aspect, (w, h), rows) in [
        (9.0 / 16.0, (180usize, 320usize), 285..302),
        (16.0 / 9.0, (320, 180), 141..162),
    ] {
        // 47 s: the pets, centred; 55 s: the tunnel, which fills.
        let mut m = load_visualizer(&path, false, Some(aspect), fixture());
        for at in [47.0, 55.0] {
            let f = m.render_at(at).unwrap();
            assert!(
                rows.clone().all(|y| amber(f.premultiplied, w, 19, y)),
                "{aspect}, {at} s: the caption's bar in rows {rows:?}"
            );
            assert!(
                (rows.end..h).all(|y| !amber(f.premultiplied, w, 19, y)),
                "{aspect}, {at} s: nothing of the caption below the safe area"
            );
        }
    }
    // Harmonograph's ratio, in its bottom-left corner, is under the caption,
    // not behind it: its rows (about 305 to 313) are below the caption's.
    let mut m = load_visualizer(&path, false, Some(9.0 / 16.0), fixture());
    let f = m.render_at(98.2).unwrap();
    let w = 180usize;
    let ratio = |x: usize, y: usize| {
        let p = &f.premultiplied[(y * w + x) * 4..(y * w + x) * 4 + 3];
        p[0] > 90 && p[0] > p[2] + 40
    };
    assert!(
        (303..318).any(|y| (4..40).any(|x| ratio(x, y))),
        "the ratio shows below the caption"
    );
}

/// Bars' solo is named at the top, in the middle (#438, kept by #450's
/// rule), clear of the words bars draws itself (#485): "level" and the
/// level meter along the bottom, and "no audio feed" at the top left when
/// there is no feed, which on a tall or square screen sits just above the
/// caption, not under it.
#[test]
fn the_showcase_names_bars_clear_of_its_words() {
    let path = root().join("widgets/visualizers/showcase.ps");
    // 21 s: bars has the screen, its caption fully up.
    let at = 21.0;
    for (aspect, (w, h)) in [
        (9.0 / 16.0, (180usize, 320usize)),
        (1.0, (180, 180)),
        (16.0 / 9.0, (320, 180)),
    ] {
        // The two renders, with no feed first: then nothing in the top
        // quarter is amber but the caption, so that render finds it.
        let frames: Vec<Vec<u8>> = [Signals::default(), fixture()]
            .into_iter()
            .map(|signals| {
                let mut m = load_visualizer(&path, false, Some(aspect), signals);
                m.render_at(at).unwrap().premultiplied.to_vec()
            })
            .collect();
        let px = |f: &[u8], x: usize, y: usize| {
            let p = &f[(y * w + x) * 4..(y * w + x) * 4 + 3];
            (p[0] as i32, p[1] as i32, p[2] as i32)
        };
        // The caption's amber, `1 0.79 0.3`: its bar at the plate's left
        // edge, and its name.
        let amber = |f: &[u8], x: usize, y: usize| {
            let (r, g, b) = px(f, x, y);
            r > 200 && g > 150 && b < 120
        };
        let quiet = &frames[0];
        let lit: Vec<(usize, usize)> = (0..h / 4)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| amber(quiet, x, y))
            .collect();
        assert!(!lit.is_empty(), "{aspect}: bars' caption is at the top");
        // The bar: the amber in the leftmost few columns, a strip 42 units
        // tall at the caption's scale (17 pixels at 9:16 and 1:1, 21 at 16:9).
        let left = lit.iter().map(|p| p.0).min().unwrap();
        let bar: Vec<(usize, usize)> = lit.iter().copied().filter(|p| p.0 < left + 3).collect();
        let top = bar.iter().map(|p| p.1).min().unwrap();
        let rows = bar.iter().map(|p| p.1).max().unwrap() - top + 1;
        assert!(
            (15..=23).contains(&rows),
            "{aspect}: the caption's bar is {rows} rows tall"
        );
        for (f, feed) in frames.iter().zip([false, true]) {
            let name = format!("{aspect}, feed {feed}");
            // The caption is drawn over the bars, so with the fixture its
            // bar is in the same place.
            assert!(
                bar.iter().all(|&(x, y)| amber(f, x, y)),
                "{name}: the caption's bar at rows {top}.. column {left}"
            );
            // Nothing amber under the bars' baseline (bars' y 34, a pixel
            // to its unit at these sizes), over the level meter and
            // "level", where the caption's lower-left place would put it.
            assert!(
                (h - 33..h).all(|y| (0..w).all(|x| !amber(f, x, y))),
                "{name}: nothing of the caption over the level meter"
            );
        }
        // "no audio feed", grey, left of the caption: every row of it is
        // above the caption's first row.
        let grey = |x: usize, y: usize| {
            let (r, g, b) = px(quiet, x, y);
            r > 90 && (r - g).abs() < 8 && (r - b).abs() < 8
        };
        let words: Vec<usize> = (0..h / 4)
            .filter(|&y| (0..left.saturating_sub(2)).any(|x| grey(x, y)))
            .collect();
        assert!(!words.is_empty(), "{aspect}: \"no audio feed\" shows");
        let last = *words.iter().max().unwrap();
        assert!(
            last < top,
            "{aspect}: \"no audio feed\" reaches row {last}, the caption starts at {top}"
        );
    }
}

/// Every visualizer but the showcase is compiled in (`psanim::catalog::VISUALIZERS`)
/// as the file says, so the showcase, and any movie, can place it by name
/// (`/viz-NAME`) in a host that reads no files.
#[test]
fn every_visualizer_is_compiled_in_and_places_by_name() {
    let mut files: Vec<(String, String)> = visualizers()
        .iter()
        .filter(|p| !p.ends_with("showcase.ps"))
        .map(|p| {
            (
                p.file_stem().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(p).unwrap(),
            )
        })
        .collect();
    files.sort();
    let mut table: Vec<(String, String)> = psanim::catalog::VISUALIZERS
        .iter()
        .map(|(n, s)| (n.to_string(), s.to_string()))
        .collect();
    table.sort();
    assert_eq!(
        files.iter().map(|f| &f.0).collect::<Vec<_>>(),
        table.iter().map(|f| &f.0).collect::<Vec<_>>(),
        "add the visualizer to VISUALIZERS in crates/psanim/src/catalog.rs"
    );
    assert!(
        files == table,
        "a compiled-in visualizer differs from its file"
    );
    let src = "<< /Size [360 180] /Duration 2 /FPS 10 >> animation\n\
        /n /viz-neon component\n\
        /scene { /n << /Box [0 0 360 180] >> place } def\n";
    let mut m = Movie::load(src, &Options::default()).unwrap_or_else(|e| panic!("{e}"));
    let f = m.render_at(1.0).unwrap();
    assert!(f.premultiplied.chunks(4).any(|p| p[3] > 0), "it draws");
    assert!(psanim::catalog::source("viz-showcase").is_none());
    assert!(psanim::catalog::source("viz-nothing").is_none());
}

/// The tunnel's panel is a full tunnel from the first sound (#432): no
/// empty tunnel building from the far end, which `check` found blank at
/// 0.1 to 0.2 s. Its rings 0.13 s after the first sound light about as much of the panel as
/// they do in full flight.
#[test]
fn the_tunnel_is_full_from_the_first_sound() {
    let path = root().join("widgets/visualizers/tunnel.ps");
    let mut m = load_visualizer(&path, false, None, fixture());
    let mut lit = |t: f64| {
        let f = m.render_at(t).unwrap();
        f.premultiplied
            .chunks(4)
            .filter(|p| p[..3].iter().any(|&c| c > 40))
            .count()
    };
    // 0.13 s after the first sound, the kick that ends the lead-in (#485).
    let (first, flight) = (lit(fx::MUSIC_LEAD_IN + 0.13), lit(5.0));
    assert!(
        first * 2 > flight,
        "lit 0.13 s after the first sound: {first} pixels, at 5 s: {flight}"
    );
}
