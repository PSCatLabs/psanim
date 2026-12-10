# Audio signals

Sound reaches a movie only as signals and event tracks: numbers the
movie reads with `signal`, `signalbank` and `sinceevent`. This page is the
contract between the producers of those numbers and every movie that
reads them (#190, part of the audio epic #189). The producers are:

- the command line's analyzer, from a file into a `--signals` CSV (#192);
- the macOS host's `audio` feed, from the microphone or a file (#176),
  or what the Mac plays (`"source": "output"`, #199, not yet run);
- the browser's `audio` feed, from the microphone or a file (#198;
  [Widgets in a web page](widgets-guide/web.md), "Sound").

Because all three give the same names on the same scales, one movie runs
unchanged on any of them, offline or live. The engine never decodes or
analyses sound. The constants below are in `psanim::audio`
(`crates/psanim/src/audio.rs`), so a producer written in Rust uses them
instead of copying them.

Putting a soundtrack in a rendered video is a separate thing:
`render --audio` ([cli.md](cli.md), "A soundtrack").

## The names

| Name | Kind | Range | Who gives it |
|---|---|---|---|
| `audio.level` | signal | 0 to 1 | every producer |
| `audio.band.0` … `audio.band.N-1` | a bank of signals, lowest band first | 0 to 1 each | every producer |
| `audio.bands` | signal, constant | N | every producer |
| `audio.onset` | event track (`audio.onset!` in a CSV) | | every producer |
| `audio.beat` | event track (`audio.beat!` in a CSV) | | the analyzer only |
| `audio.wave.l.0` … `audio.wave.l.127` | a bank: the left channel's waveform, oldest first | −1 to 1 each | optional: the macOS host, the browser |
| `audio.wave.r.0` … `audio.wave.r.127` | a bank: the right channel's, the same window | −1 to 1 each | optional: the macOS host, the browser |

A movie reads them so:

```postscript partial
/audio.level signal                  % 0 to 1
/audio.band 16 signalbank            % [b0 ... b15], each 0 to 1
/audio.onset sinceevent              % seconds since a sound started
/audio.beat eventcount               % beats so far (from an analyzed file)
/audio.level hassignal               % is anything feeding this movie?
/audio.wave.l 128 signalbank         % [l0 ... l127], each -1 to 1
/audio.wave.l.0 hassignal            % does this producer give waveforms?
```

Dotted names work everywhere a name goes: a CSV header, a PostScript
name, the FFI's C strings and the JavaScript strings (all tested).

## One scale

Every level and band is on one scale. Take the amplitude `a` of a sine
with the same power as the sound (√2 times its RMS, so 1 is a full-scale
sine), in decibels, and map it linearly:

    value = clamp(1 + 20·log10(a) / 60, 0, 1)

| Sound | dB | Reads |
|---|---|---|
| a full-scale sine | 0 | 1 |
| half of full scale | −6 | 0.9 |
| the silence floor, and anything quieter | −60 | 0 |
| digital silence | | exactly 0 |

The floor is `audio::FLOOR_DB`, −60 dB. The scale is linear in decibels,
not in amplitude, because loudness is heard that way: a bar that rises
evenly as a sound grows louder reads well. A movie that wants a sharper
response shapes the value itself (`dup mul`, or `ease`).

`audio.level` is the whole sound's level, measured over the producer's
analysis window.

## Bands

N bands, spaced evenly in log frequency from 40 Hz to 16 kHz: band `k`
covers `40·400^(k/N)` to `40·400^((k+1)/N)` hertz
(`audio::band_edges`). Each band reads the level of the sound inside it,
on the same scale: a sine at half of full scale inside a band makes that
band read 0.9.

A producer gives N = 16 (`audio::DEFAULT_BANDS`) unless it is asked for
another number, at most 64. It sets `audio.bands` to N, so a movie can
check what it was given. `/audio.band n signalbank` reads the first `n`
members: a movie that reads 16 from a 64-band producer gets the lowest
quarter of the spectrum, not the whole of it. So a movie meant to run
anywhere reads the default 16, and one that wants another number checks
`audio.bands` first.

The default edges, in hertz:

| Band | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 |
|---|---|---|---|---|---|---|---|---|
| from | 40 | 58 | 85 | 123 | 179 | 260 | 378 | 550 |
| **Band** | **8** | **9** | **10** | **11** | **12** | **13** | **14** | **15** |
| from | 800 | 1163 | 1692 | 2460 | 3578 | 5203 | 7566 | 11002 |

The last band ends at 16 kHz. A steady tone moving up evenly in pitch
crosses the bands at an even pace.

**Resolution.** A producer's frequency bins must be narrower than its
narrowest band. At 16 bands the narrowest is 18 Hz wide (40 to 58 Hz),
so a producer needs a window of at least 4096 samples at 44.1 or 48 kHz;
a 2048-sample window cannot meet the tolerances below in the lowest band
(a test pins this). Past about 24 bands, the lowest bands are narrower
than a 4096-sample window's bins, and neighbouring bands can read alike.
That is why 64 is the most a producer may be asked for and 16 the
default.

How a producer windows the sound, and which FFT it uses, is its own
choice: the contract fixes what a sound reads, and the fixture below
checks it at the default 16 bands. The reference producer in the tests
shares each FFT bin's power between the bands by how much of the bin's
width falls in each. It passes with a Hann or a Blackman window of 4096
samples, and with a Hann window of 8192. Giving each bin wholly to the
band its centre falls in does not pass with 4096 samples: the lowest
band gets one bin and the next three, and the sweep lingers in band 1
(measured 0.63 s in band 0 and 1.38 s in band 1, against one second
each). So a producer with a 4096-sample window shares its bins too. A live feed turns off any smoothing its platform
adds (an `AnalyserNode`'s `smoothingTimeConstant` is set to 0). Smoothing
over time belongs to the movie: `signalago` and `signalseries`.

## Time

- **Rows.** The analyzer writes 100 rows a second
  (`audio::ROWS_PER_SECOND`), whatever the film's frame rate; `signal`
  interpolates between them. A row's time is the centre of its window.
- **Live.** A live producer records each reading as it arrives, with
  `record_signal_bank` and `record_signal`, at the time the reading
  describes. A movie reading `signal` at the current time gets the newest
  reading, about half a window (some 40 ms) behind the sound, so a live
  movie lags by that much.
- **Onsets.** `audio.onset` has an event where a sound starts: a hit, a
  note, a click, a note of a piano over the ringing of the notes before.
  Its time is the start of the sound, not the centre of a window. A
  producer reports at most one onset in any 50 ms
  (`audio::MIN_ONSET_GAP`), so an onset track grows by at most 20 events a
  second. Every producer finds them by one rule, below.
- **Beats.** `audio.beat` has an event on each beat of the music's tempo,
  whether or not anything sounds on it. Only the analyzer gives it. A
  live movie that wants a pulse uses pkaudio's beats, which follow the
  tempo of the recorded bands (`audiobeats`).
- **Silence.** Below the floor, a level or band reads 0 and no onset is
  reported. Digital silence reads exactly 0.

## Onsets

Every producer finds onsets by one rule (#315), so a movie sees the same
onsets live and from a file. It is spectral flux over an adaptive
threshold, the constants in `psanim::audio`:

- **Frames.** The sound is cut into frames of 10 ms (`rate / 100`
  samples) from its first sample. Frame `i`'s window is the
  `audio::onset_window(rate)` samples ending at the frame's end (2048 at
  44.1 and 48 kHz, about 43 ms), zeros before the sound, under a Hann
  window.
- **Flux.** The window's power is shared into 24 bands
  (`audio::ONSET_BANDS`, the band edges above for N = 24) as the bands'
  is, and each band's level is put on the one scale. The frame's flux is
  the mean over the 24 bands of how much each band's level rose since the
  frame before (a fall counts 0; before the first frame is silence).
  Because the scale is in decibels, a new note rises in its own bands
  however loud the chord ringing under it.
- **Threshold.** Frame `i` is an onset when its flux is at least
  `audio::ONSET_FLOOR` (0.012) plus `audio::ONSET_RATIO` (0.7) times the
  mean flux of the 50 frames before it (`audio::ONSET_MEAN_FRAMES`;
  frames before the sound count 0); at least the flux of each of the 6
  frames before it (`audio::ONSET_HOLD_FRAMES`, so a kick whose pitch
  falls is one onset, not two); more than the next frame's (none after
  the last); and at least 50 ms after the last onset. Its time is the
  frame's start.

A producer decides a frame one frame after it ends, so live an onset is
known about 20 ms after the sound starts. A sound that stops abruptly
(a tone cut off mid-wave) clicks, and the click is an onset.

The rule before #315 was a level rule (a frame 18 dB above the quietest
of the 50 ms before it). On sustained music it found almost nothing: on
Maple Leaf Rag (a 1916 piano roll, about 120 beats a minute) 8 onsets a
minute against about 270 that librosa finds. This rule finds 352 a
minute in the reference producer at 48 kHz, and 670 in the first 120 s
in the macOS host from the M4A at 44.1 kHz (18 before). On the
fixture's sustained notes (below) it finds every note, against one.

## Waveforms

Two optional banks carry the sound itself, for a visualizer that draws
it (an oscilloscope, a goniometer): `audio.wave.l` and `audio.wave.r`,
128 points each (`audio::WAVE_POINTS`), the left and right channels of
one short window of the newest sound. A mono source gives the same
values in both. Unlike everything above they are samples, not levels:
−1 to 1, full scale, linear, 0 the centre line.

A producer makes them so (`audio::wave_step`, and the reference,
`wave_bank` in the fixture):

- **The window** is `128 × s` samples, `s` being the rate over 6000,
  rounded: 8 at 48 kHz, 7 at 44.1 kHz, about 21 ms either way. Each point
  is the mean of `s` samples.
- **The trigger.** The producer looks at the newest two windows (zeros
  before the sound) for the latest rising zero crossing of the mid
  signal, `l + r`: a sample below 0 and the next at or above 0, with a
  whole window after it. The window starts there; with no crossing it is
  the newest window. So a steady tone above about 50 Hz stands still on
  every host, as on an oscilloscope triggered on a rising edge, and a
  goniometer's figure does not spin.
- **Silence.** A window whose loudest sample, on either channel, is
  below the floor (−60 dB, `audio::WAVE_FLOOR`, 0.001) reads exactly 0,
  as levels do.
- **Set, not recorded.** A live host sets both banks before each frame
  (`set_signal_bank`), so a movie reads the newest window; there is no
  past to read with `signalago`. In a CSV they are columns like any
  other, and `signal` reads straight lines between rows: a frame between
  two rows sees the two windows blended, which a live host never gives.

A frame that reads them sleeps only when no point changed: in silence,
where they are 0, and not while there is any sound above the floor. So
a visualizer that should rest in a quiet room stops reading them when
pkaudio's `audioquiet` says so. A producer that gives no waveforms (a
`--signals` CSV without the columns) leaves the banks absent: `/audio.wave.l 128
signalbank` reads 128 zeros, which is silence, and `/audio.wave.l.0
hassignal` is false, so a visualizer can say it has nothing to draw.

## Live feeds

A live host sets or records the numbers before each frame, through one
call for the whole bank:

| | Rust (`psanim::Movie`) | C (`psanim.h`) | Browser (`web/psanim.js`) |
|---|---|---|---|
| set | `set_signal_bank(prefix, &[f64])` | `psanim_set_signal_bank(h, prefix, values, n)` | `setSignalBank(prefix, values)` |
| record | `record_signal_bank(prefix, t, &[f64])` | `psanim_record_signal_bank(h, prefix, t, values, n)` | `recordSignalBank(prefix, t, values)` |

`values[k]` becomes the signal `prefix.k`; a bank has at most 1024
members. The wasm exports underneath the browser calls are
`pa_set_signal_bank` and `pa_record_signal_bank`, taking the values as
little-endian doubles at any alignment.

Two limits keep a feed that runs for hours from growing without end:

- **Recorded bands.** A bank recorded with `record_signal_bank` keeps a
  million samples in all, shared evenly by its members
  (`Signals::MAX_RECORDED_BANK`): 64 bands keep 15,625 samples each, two
  and a half minutes at 100 readings a second, in about 16 MB. Sixteen
  bands keep 62,500 each, ten minutes. A signal recorded on its own
  keeps 100,000 samples (`Signals::MAX_RECORDED`), which is what 64 such
  signals cost: about 100 MB.
- **Live onsets.** An event track keeps its newest 100,000 events
  (`Signals::MAX_EVENTS`): at the most a producer gives, 20 a second,
  that is about an hour and a half, in 800 KB. The older ones are counted
  but not kept, so `eventcount` and `sinceevent` stay exact from the
  latest dropped event on. The bound matters for a `run` widget, whose
  clock never wraps: nothing else would ever clear its tracks. A `loop`
  widget clears them at each wrap ([widgets.md](widgets.md), "Time").

Both are cut back once they are a sixteenth over, so a long feed pays
for the cut once in a while, not on every reading.

A frame that reads the bands sleeps when none of them changed
(`Movie::unchanged_at`, [widgets.md](widgets.md)): a `signalbank` read is
one probe whose answer is the whole array, and `last_frame_reads` lists it
by its prefix, `audio.band`.

**Record the level and the bands; do not set them.** pkaudio's beats
are decided from the recorded past: the tempo from the bands' readings,
an accent from the level over the second before an onset, a beat heard
from the level just before it. A host that sets `audio.level` (or a
band) instead of recording it gives one value with no past, and setting
it again starts the beats over from the readings there are. With a level
set rather than recorded, every onset at least /BeatGap after the last
is a beat (there is no accent to find), and no beat is ever left out as
unheard. No host does this today. A frame that reads any of pkaudio's
beat words is listed in `last_frame_reads` as reading `audio.band`,
`audio.level`, `audio.onset` and `audio.beat`, all four, as a change
in any of them can change its answer.

## The fixture

Each producer is held to two sounds and a set of tolerances, in
`crates/psanim/tests/audio_fixture/mod.rs`; `crates/psanim/tests/audio.rs`
runs the reference producer against them:

- **The sweep.** A sine at half of full scale gliding from 40 Hz to 16 kHz
  in 16 seconds, evenly in log frequency, so it spends one second in each
  default band.
- **The click.** Sixteen clicks at 120 bpm from 0.25 s, each a 1 kHz
  burst that decays by 60 dB in 30 ms, with silence between.
- **The notes** (#315). Thirty-two piano-like notes, one every 0.3 s from
  0.255 s, each ringing 2.4 s under the notes after it (a sustain
  pedal), so the level stays near 0.7 while each note starts.
- **The waveform.** The first 4 s of the visualizers' music (below), in
  stereo, and the reference banks of it every 0.09 s.

| Check | Tolerance |
|---|---|
| silence | every value exactly 0, no onset |
| a steady sine, `audio.level` | within 0.03 of the scale's value |
| a steady sine at a band's centre | that band within 0.05 and the loudest; bands two or more away at least 0.2 lower |
| the sweep | at each row the loudest band is the sweep's band or a neighbour, never goes back, and each band is the loudest for one second, within 25% |
| the click | one onset per click, within 20 ms, and no other |
| the notes | one onset per note, within 20 ms, and no other |
| a steady sine, the waveform banks | the sine from a rising zero crossing, within 0.03 a point; banks at other times agree within 0.03 |
| silence, the waveform banks | every point exactly 0 |

To get the sounds as files (for a producer in Swift or JavaScript), and
the reference producer's CSVs for them:

    PSANIM_AUDIO_FIXTURE=out/audio cargo test --release -p psanim --test audio

writes `sweep.wav`, `clicks.wav`, `notes.wav` (48 kHz, 16-bit mono),
`sweep.csv`, `clicks.csv` and `notes.csv` there, and `wave.wav` (48 kHz, 16-bit stereo) with
`wave.csv`: on each row the sample the history ends before, then the
left bank and the right, computed from the samples as the file holds
them.

## A visualizer

Sixteen bars, the level under them, and a light that flashes on each
onset. Fed the sweep's CSV, one bump crosses the bars from left to right
at an even pace:

    psanim sheet visualizer.ps --signals out/audio/sweep.csv -o sheet.png

```postscript
%!PS
<< /Size [640 360] /Duration 16 /FPS 30 /Background [0.05 0.05 0.08] >> animation
/scene {
  /bands /audio.band 16 signalbank def
  0 1 15 {
    /k exch def
    k 15 div 0.7 mul 0.7 0.95 sethsbcolor
    40 k 36 mul add 48 28 bands k get 270 mul 2 max rectfill
  } for
  0.85 setgray 40 30 /audio.level signal 568 mul 6 rectfill
  1 /audio.onset sinceevent 4 mul sub 0 max setgray
  610 334 8 0 360 arc fill
} def
```

The widget hosts' visualizers are in `widgets/visualizers/`, written on
the pkaudio library's shared words (bands that rise at once and fall in
time, the live beat rule, silence), and checked against a fixture of
synthetic music in these names, `widgets/visualizers/fixture/music.csv`:
[Writing a visualizer](widgets-guide/writing.md#writing-a-visualizer).
Its level and bands are the music's left channel's, about 33 rows a
second; its waveform banks are both channels', every 0.27 s (about 4 a
second, to keep the file near 340 KB), so between those rows a frame
sees two windows blended.

## What was run

The tests above: the contract's numbers, the fixture against the
reference producer with four windows, the bank calls through Rust, the C
library and the wasm ABI, `scripts/wasm_smoke.mjs` in Node, and the sleep
test of a frame reading 64 bands.

**The macOS feed (#176)** is held to the fixture by its Swift tests
(`hosts/macos/menubar/Tests/PsanimHostCoreTests/AudioTests.swift`, run by
`hosts/macos/build.sh test`): `sweep.wav`, `clicks.wav` and `notes.wav`
decoded with AVAudioFile as the host decodes a file, fed to its analyzer
in uneven chunks, pass every row of the table above, and agree with the
reference producer's CSVs to within 0.0002 (the CSVs' rounding and the
16-bit files), onsets on the same rows (1, 16 and 32 of them; #315). It shares bins as the reference does, with a Hann window of 4096
samples at 44.1 and 48 kHz (the smallest power of two whose bins are no
wider than 11.7 Hz at other rates). Its waveform banks (#289) agree with
the reference's of `wave.wav` to within 0.00001, and a steady sine stands
still in them at 44.1 and 48 kHz. Its live microphone path has not been
run by anyone yet ([hosts/macos/README.md](../hosts/macos/README.md),
"The audio feed"). Not run yet: the analyzer (#192), held to this
fixture when it lands.

**The browser's feed (#198)** is held to the fixture twice. In Node, by
`web/test/audio.test.mjs` (run by `cargo test`, through
`crates/psanim/tests/web.rs`, which writes the files first): the
analysis (`web/audio-analysis.js`, a port of the macOS host's) fed
`sweep.wav`, `clicks.wav` and `notes.wav` in uneven chunks passes every
row of the table above and agrees with the reference producer's CSVs to
within 0.00016, onsets on the same rows; its waveform banks of
`wave.wav` agree to within 0.00001. And in Chrome 158 on a Mac, by
`web/test/audio-fixture.html`: the four files played through Web Audio
in real time at 48 kHz and heard by the whole feed (an AudioWorklet that
copies every sample, then the same analysis) pass the same checks,
within 0.0002 of the reference, onsets on the same rows, and the
worklet's samples are the file's. The feed shares bins as the reference
does, with a Hann window of 4096 samples; it does not use an
AnalyserNode, whose window, smoothing and once-a-frame snapshots are not
the contract's. A real microphone, Firefox and Safari have not been run.
