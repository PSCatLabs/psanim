# Audio signals

Sound reaches a movie only as signals and event tracks: numbers the
movie reads with `signal`, `signalbank` and `sinceevent`. This page is the
contract between the producers of those numbers and every movie that
reads them (#190, part of the audio epic #189). The producers are:

- the command line's analyzer, `psanim analyze`, from a file into a
  `--signals` CSV (#192; [cli.md](cli.md), "`psanim analyze`");
- the macOS host's `audio` feed, from the microphone or a file (#176),
  or what the Mac plays (`"source": "output"`, #199; run by the owner, #466);
- the browser's `audio` feed, from the microphone or a file (#198;
  [Widgets in a web page](widgets-guide/web.md), "Sound").

Because all three give the same names on the same scales, one movie runs
unchanged on any of them, offline or live. The engine never decodes or
analyses sound. The one sound it makes is the samples of its built-in
voices ([Built-in voices](#built-in-voices)), computed as it computes
pixels, with no audio I/O. The constants below are in `psanim::audio`
(`crates/psanim/src/audio.rs`), so a producer written in Rust uses them
instead of copying them.

Putting a soundtrack in a rendered video is a separate thing:
`render --audio` ([cli.md](cli.md), "A soundtrack"). So is sound a
movie makes, cues and effects: [Sound out](#sound-out-design-notes) has
the design.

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
/audio.beat tempo                    % countnow, kick and counts follow it
/audio.beat 16 eventtime             % when beat 16 falls (from 0), come or not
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
  whether or not anything sounds on it. Only the analyzer gives it
  ([Beats](#beats), below). A live movie that wants a pulse uses
  pkaudio's beats, which follow the tempo of the recorded bands
  (`audiobeats`), and are the analyzer's where a file has any.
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
  the last); and at least 50 ms after the last onset frame.
- **Time** (#682). An onset's time is its frame's start, or the frame
  before's when that frame rose more than the onset frame itself, both
  read 60 dB down from the onset frame's loudest band (each band's
  amplitude divided by that band's before it is put on the one scale),
  and the frame before is at least 50 ms after the last onset's time.
  The one scale stops at −60 dB: the first frame of a quiet sound's rise
  (only its last 10 ms in the window, under the window's tail) is cut off
  there, so its flux peaks a frame later. On the fixture's music 24 dB
  down every kick and hat was 10 ms late, and every one by 20 dB down;
  timed from their own loudest band they are on their frames from 6 dB up
  to 30 dB down. Which frames are onsets does not change.

A producer decides a frame one frame after it ends, so live an onset is
known 20 ms after its time, or 30 ms when it is timed from the frame
before. A sound that stops abruptly
(a tone cut off mid-wave) clicks, and the click is an onset.

The rule before #315 was a level rule (a frame 18 dB above the quietest
of the 50 ms before it). On sustained music it found almost nothing: on
Maple Leaf Rag (a 1916 piano roll, about 120 beats a minute) 8 onsets a
minute against about 270 that librosa finds. This rule finds 352 a
minute in the reference producer at 48 kHz, and 670 in the first 120 s
in the macOS host from the M4A at 44.1 kHz (18 before). On the
fixture's sustained notes (below) it finds every note, against one.

## Beats

`psanim analyze` finds the beats (#193, `crates/psanim-cli/src/beats.rs`)
from the onset rule's 10 ms frames, with the whole file to look at:

- **How much the sound rose** in each frame: the flux above its mean over
  the second around it, plus the bass's rise in amplitude (the bands
  below 180 Hz), each against its own mean over 8 s, so a quiet passage
  counts as a loud one does. The bass tells the beat from the off-beat: a
  hat rises in more bands than a kick, and without the bass the beats of
  the fixture's music fell on its hats.
- **The tempo**, four times a second: the autocorrelation of the 6 s
  around, at 60 to 200 beats a minute, and the path through the piece
  that scores best in all, where a small change of tempo costs a little
  and a jump more. "No beat" is one of the choices.
- **The beats** along it: the ones that fall best on the rises, each about
  a period after the last (dynamic programming). A beat a frame from an
  onset is given the onset's time.

**Twice or half the tempo** fits a piece as well, so the rule has a
favourite: 120 beats a minute, less the further away, and nothing under 60
or over 200. The live rule has the same range and favourite, but only the
past to go by, so the two can still differ by an octave on one piece. In practice a piece comes out between about 70 and 160:
music counted at 66 with eighths in it reads 132, drum and bass at 174
reads 87, and clicks alone at 180 read 90. Every beat is still on the
music's beat or half way between two. A jump to twice or half the tempo
within a piece is made dear, and a stretch where nothing starts, such as
a held chord, has little say in the tempo; it can still happen after a
break, below.

**No beat.** A tone, a chord, noise, speech (16 s of the Mac's `say`) and
silence give no event: the column is there and empty, which reads as no
column at all ([below](#a-column-with-no-events)). Fewer than four beats
are none. Two seconds of silence or more hold no beats, nor does the
silence before the first sound and after the last (`psanim analyze` prints
where these rests are, and where the sound ends); a shorter rest keeps
them, and so does a quiet passage in which the tempo goes on.

**How well.** Measured with the program (tests and synthetic pieces with a
known grid, and the two real tracks here):

| Sound | Found |
|---|---|
| clicks at 60 to 160 bpm; 90 then 140, 140 then 90, 100 then 130 then 80 | every click, none other, within 5 ms |
| a kick on each beat with louder hats between; swing; sixteenths; waltzes at 90 and 150; a beat slowing from 126 to 90; a player 12 ms unsteady | every beat, none other, within 10 ms |
| a syncopated bass drum at 110 | every beat, within 20 ms where nothing sounds on it |
| drums, a chord alone for 3 to 13 s, the drums again, 120 pieces of five patterns at 72 to 165 bpm | one tempo through, but in 3 of them twice or half of it for a part |
| random clicks, 0.15 to 0.9 s apart | a beat that is not there, in 15 of 30 tries |
| `gallery/fresh/fresh.ogg` (120 bpm) | its 68 beats exactly, from 0.00 s |
| Maple Leaf Rag (a 1916 piano roll, 130 s) | 258 beats at 121 (librosa's are a median 0.49 s apart, 123 a minute), following the roll between about 114 and 128 |

Nobody has marked Maple Leaf Rag's beats, so what is known of it is
indirect: the bass rises 4.4 dB at the beats against 3.0 half way between
them, but in 4 of 16 stretches of 16 beats it rises more half way, so in
some of them the beats may be the off-beats.

**Bars** are not given. A trial (the phase, in threes and fours, whose
beats have the strongest bass and the largest change of spectrum) was
right on ten synthetic pieces and wrong on Fresh, where it put the bar on
the fourth beat with more confidence than it had in one of the right
ones. A film that knows its music counts from the beat it knows:
`countnow 3 sub 4 fmod`.

**In a movie.** `/audio.beat tempo`, in setup, has the tempo words follow
the track; `eventtime` gives the time of a beat still to come:

```postscript
%!PS
<< /Size [640 360] /Duration 12 /FPS 30 /Background [0.05 0.05 0.08] >> animation
/pkmotion use
/audio.beat tempo
/scene {
  1 0.5 0.2 setrgbcolor
  320 120 40 1 kick 0.4 mul add mul 0 360 arc fill      % swells on every beat
  /audio.beat 8 eventtime 0.4 sub [/pop 0.4] {          % there on beat 8, not starting then
    1 setgray 220 240 200 60 rectfill
  } enters
} def
```

| | `countnow` | `kick` | `counts` |
|---|---|---|---|
| on beat k (from 0) | k | 1 | |
| between two | evenly from one to the next | falling, as with a bpm | |
| before the first | below 0, at the tempo of the first beats | 0 | |
| after the last | goes on, at the tempo of the last beats | falls over one beat, then 0 | |
| after the last, on a live track | goes on until the next comes, then is set right: back, if it was late | the same | of the beats so far |
| in a silence between two | evenly, one count for all of it | falls over one beat, then 0 | |
| one event | through it, at the last bpm given (120) | as above | 60 / that bpm |
| no events | 0 | 0 | 60 / that bpm |

`n counts` is one length for the whole film: n times the track's beat,
the median over the track of the mean of eight beats in a row, silences
left out (`psanim::signals::beat_length`, the tempo `analyze` prints). At
most two of the eight are taken for silences, when they are over 1.5
times as long as the other six; a rhythm written by hand, 0.7 and 0.3 s
in turn, has none, and a count of it is 0.5. It is right for how long a thing lasts. Music drifts, so when a given beat falls is
`eventtime`'s to say. With a sidecar the words are pure: the same at any
time, in any order, with `--from` and on any number of threads, and
`--audio-offset` moves the beats with the sound. The track is there before
the program runs, so setup reads it too; a live host has sent nothing
yet when setup runs, so there `counts` is the bpm's and `eventtime` a
million.

### A column with no events

An event column with no marked cell is the same as no column (#827), for
every word and every way in: `--signals`, `--audio`, `watch`, and the
`signals` of a player in a page.

- **`audio.beat!`.** The track has no events: `eventcount` is 0,
  `eventtime` a million, and `/audio.beat tempo` stands still. pkaudio's
  beats (`audiobeats`, `beatpulse`) go by the live rule, as they do in a
  widget, where no producer gives `audio.beat`. So speech, or a song in
  which `analyze` found no beat, moves a visualizer from its file by the
  rule that moves it live: 13 s of the Mac's `say` gave 20 beats with the
  column empty and 20 without it. With one event or more the file's beats
  are the only ones, all through the film.
- **`audio.onset!`.** There are no onsets, and nothing stands in for them:
  `onsetpulse` is 0, and pkaudio's live rule has no accents to count, only
  the tempo it finds in the bands.

A film that should rest where the analysis found no beat asks the track
first (live there is never one, so there it always rests):

```postscript partial
/audio.beat 0 eventtime 1e5 lt { 0.3 beatpulse } { 0 } ifelse
```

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
from the level just before it. Before the level's first reading counts
as silence there, as before the sound does for the onsets (#519): a
sound that starts at the first reading (the fixture's first kick, a
feed opened mid-song) is an accent, and in the first second of readings
an onset rises over a second partly silent. Started at ten places in
Maple Leaf Rag, that gave 49 beats from onsets in the first 3 s against
37 when a read before the first reading returned the first. An onset is
judged on the level up to 30 ms after it: a reading centred on the
onset hears only half of the attack, so on Maple Leaf Rag the accents
that need the 30 ms rise a median 0.038 at the onset and 0.059 within
it, and with no wait the accents found (with no bands, the accent rule
alone) fall from 115 to 70. The 30 ms is the most it waits (#682): its
beat counts from the first reading, at the onset or 10, 20 or 30 ms
after it, that shows the accent, once that reading is in, so a loud
accent (the fixture's first kick, and its first after the silence)
counts on the onset's own frame. A look between two readings reads the
later one too, so it counts from that reading's time. A beat the tempo places up to 10 ms
(a flux step) after an onset counts at the onset, the beat heard; live,
an onset that arrives after that moment leaves the beat where the tempo
placed it. A host that sets `audio.level` (or a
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

The sheet shows the sound itself under each row of frames, with its onsets
marked (`docs/cli.md`, "The sound under a sheet").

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
Its level and bands are the music's left channel's, 100 rows a second
as the analyzer and the hosts give them; its waveform banks are both
channels', every 0.27 s (about 4 a second, to keep the file near
680 KB), so between those rows a frame sees two windows blended. The
music starts after half a second of silence, with a kick at 0.5 s.

## Sound out (design notes)

How a movie should make sounds: effects on its events, and data heard
as pitch. This is the design from the spike #201, with the issues that
build it. The built-in voices (#474), the `sound` word with its
outbox (#473: below, "When a movie may sound" and "Live"), the render
mix of the sounds a step makes (#475: `docs/cli.md`, "Sounds a movie
makes"), the macOS host's playback (#476), the browser's playback
(#477: below, "The browser"), the macOS host's OSC out (#478: below,
"OSC out") and the first consumers (#479: pkpachinko's sounds and
pkchart's `barcues`, below) are built, and so are `/Cues`, `render`'s
sound map and the hosts playing the cues (#194: below, "Cues"). The demo
works with no engine change.

**The rule: PostScript says when and what kind; the host makes the
sound.** A movie names a sound (`/thud`, `/tone` at 440 Hz) and a time.
Scheduling the samples, mixing them and playing them is the host's job:
the command line's `render`, the macOS host, the browser. A built-in
voice's samples come from the engine (`psanim::voice`), the same for
every host. PostScript never holds samples or a synthesizer.

### The demo

`scripts/cue_demo.py` shows the rule with what exists today.
`examples/sound/cards.ps` (four cards land on storyboard beats) and
`examples/sound/barsound.ps` (a bar chart you can hear) work out their
cues in setup, from their own storyboard and data, and print one line
each: `CUE <t> <voice> key=value ...`. The script reads those lines,
makes each voice from ffmpeg's own sources (`aevalsrc`, `anoisesrc`,
`afade`: a thud, a tick, a whoosh, a chime, a tone, a rising glide), places
each with `adelay`, mixes them with `amix=normalize=0` into one WAV, and
muxes that with `render --audio`:

```sh
python3 scripts/cue_demo.py examples/sound/cards.ps -o cards.mp4
python3 scripts/cue_demo.py --measure cards.mp4 --kind cards   # numpy
```

`--measure` decodes the film's own pictures and sound, as a viewer gets
them. It finds the frame each card lands on the table from the pixels (its
lower edge, and separately when the impact's squash is over), the
thud's onset from the sound below 150 Hz, and for the chart each bar's
first and last frame of growth and the pitch held after it. Measured on
the rendered MP4s (30 fps; onsets on a 5 ms grid):

- **Cards.** Each thud starts on the frame its card lands (1.300,
  2.300, 3.300 and 4.300 s; 0 ms apart at both resolutions). The
  squash after the impact is over 1 to 5 frames later. With the second beat lengthened from 1.0 to 1.6 s and
  nothing else edited, the last two cards landed at 3.900 and 4.900 s
  and so did their thuds. This is #194's perceptual check, done with
  printed cues in place of `/Cues`.
- **Bars.** Each rising tone starts at its bar's beat, one frame before
  the bar's first visible pixel (it rises from 0). The held pitches
  measured from the film were 393.9, 557.0, 357.4, 745.1, 465.1, 588.7
  and 328.9 Hz, the values' 220·2^(v/50) to 0.1 Hz. The order of the
  pitches is the order of the bars' pixel heights, and the highest note
  (745 Hz) is the tallest bar (88, Thursday). That is the acceptance
  check measured, not heard: nobody has listened with eyes shut yet.
- Pitch maps height on a log scale, two octaves over the axis (220 Hz
  at 0, 880 at 100). Equal steps of value are then equal steps of
  pitch. The bars are unsorted, so the tallest is not simply the last,
  and each bar's tone rises with it, quietly, and holds the bar's note
  as it lands. The rise runs into the note with its phase continuous,
  since a join with a jump in phase clicks.

What the demo says about #201's three questions. **Cue sounds from
lavfi alone** are enough for effects with no asset: each voice is one
or two sources and a fade. **A pitch per bar** does read as an order,
by measurement at least. **The cost**: printed cues need no flag and no
word. The real design (below) costs one word, one declaration key
(#194's `/Cues`) and a sound map, which #194 already plans.

### When a movie may sound

A sound is said only where code runs exactly once for each moment:

- **Before the film, for times known in advance: `/Cues`** (#194, below,
  "Cues"). A storyboard beat, a `counts` time, a plan's mark or a
  data-driven schedule worked out above `animation` (the demo's cues
  are all of this kind). A render mixes them at their own times. A live
  host reads them from the meta and schedules each ahead on its audio
  clock, again at each loop (below, "Cues"). They have none of a step's
  one-frame lag.
- **While running, for what a simulation decides: `sound`**
  (#473). `/name sound` or `/name << /Gain 0.5 /Pitch 660 >> sound`
  inside `step`: a pin hit seen by `worldevents`, a jackpot, a click
  that bought balls, a beat that pkaudio's rules heard. `step` runs
  once a tick, in order, deterministically, and `now` there is the
  tick's time, so the sound is stamped with it. The spike ran a
  `step` against the visualizers' fixture (`--signals
  widgets/visualizers/fixture/music.csv`): it saw each `audio.onset`
  through `eventcount` on the tick it landed, and pkaudio's first
  `audiobeats` (accents) on their onsets' ticks too: 0.5 s for the
  onset at 0.5 and 1.0 s for the one at 1, at 60 ticks a second (33 ms
  later before #682). A beat can therefore be sounded from `step`.

  ```postscript
  %!PS
  << /Size [160 90] /Duration 4 /FPS 30 >> animation
  /n 0 def /hits 0 def
  /step {
    /n n 1 add def
    % once a second (30 ticks), a tick a little higher each time
    n 30 mod 1 eq {
      /hits hits 1 add def
      /tick << /Gain 0.5 /Pitch 440 hits 110 mul add >> sound
    } if
  } def
  /scene { 0.9 setgray 0 0 160 90 rectfill 0.2 setgray 10 10 hits 20 mul 20 rectfill } def
  ```

  `psanim check` lists what a run said (`sounds the ticks made: /tick
  4`), so the sounds can be seen with no host.
- **In a persistent movie's scene** (`/Persist true`), too: it paints
  each step once, in order, so `t stepat stepnow eq` already says "once"
  there. Its overlay runs once per frame shown and may not sound.
- **Never from a pure scene.** A scene runs any number of times a
  moment: `check`, `sheet`, motion blur, frames in parallel, a host that
  sleeps through unchanged frames or draws one twice. "Now, once" has no
  meaning there. `sound` anywhere else is an error that points at
  `/Cues`. A pure movie whose moments depend on live input (a level
  crossing a line) becomes a simulation to sound. That has a price: a
  stateful movie draws its frames in order only, so a render cannot
  share them out over cores, and `check`, `sheet` and `frame` replay it
  from the start. Every visualizer today is a pure movie, so one that
  ticks on the beat pays this.
- **Rejected as the main route: a host binding from input to voice**
  (the host plays `tick` for each `click` it delivers). It has the least
  latency, since no frame is involved, but it cannot see the movie's
  state. A press with no balls left would still click, and a pin hit
  is no input at all. It may come later as a convenience in the host's
  config.

One declaration serves both outputs: `/Cues` and the `sound` outbox are
what `render` mixes into the film (#194, #475) and what a live host
plays (#476, #477, #194). `render` places a step's sound by the live rule
below, with the frame shown at its own time: one frame interval after
the tick, never before the frame that first shows what the tick did (a
persistent movie's tick paints its own frame, so its sound is on it).
It mixes only the sounds not marked catch-up: a movie that sounds
renders on one thread, in order, so each tick's sound is mixed once
(`docs/cli.md`, "Sounds a movie makes"). A sound inside a component or a time scope in `step`
is stamped with the movie's tick time. A movie that needs to sound at
a moment inside a pure component needs #74 first, as #194 does.

### What a sound is

A name and options: `/Gain` 0 to 1, `/Pitch` 20 to 20000 Hz, `/Length`
0.02 to 10 s, `/Pan` -1 to 1, for `glide` `/From` (20 to 20000 Hz)
and `/Hold` (0 to 10 s, with `/Length` at most 10 in all), and for the
voices made of noise `/Seed` (a whole number, 0 to 2147483647): the built-in
voices' own keys and ranges (`crate::voice`), so a step can say anything
a voice can make. Names resolve in order:

1. the host's sound map, a name to a file and a gain (`render --sounds
   map.json`, the Mac widget's `"sounds"`, the page's `sounds` property,
   all one shape: below, "Cues"), for samples, licensed and small as D7
   says;
2. a built-in voice (#474): `click`, `tick`, `thud`, `knock`, `pluck`,
   `chime`, `tone`, `glide`, `whoosh`. These sound with no asset.

A name in neither is an error in `render` and silence plus a warning
live.

**Built-in voices are made once, in Rust, for everyone** (#474): one
deterministic function renders a voice to samples, and every host only
schedules and mixes buffers. The alternative was each host
synthesizing its own (Web Audio nodes, a Swift synth, the command
line's ffmpeg expressions, as the demo does). That gives three versions
of `thud` that drift apart, and a film that does not sound like its
widget. The owner decided (12-10, on #201) that synthesis belongs in
the engine crate, as a module of its own that decodes and analyses
nothing: `psanim::voice` computes samples as the engine computes
pixels, with no audio I/O.

### Cues

`/Cues` in the animation dictionary (#194) lists sounds at times known
before the film starts, so a pure movie can sound: `[ [t /name] [t /name
gain] [t /name << options >>] ... ]`, with `t` in seconds of movie time,
the name as `sound` takes it (1 to 64 bytes) and either a gain from 0 to
1 or the options dictionary `sound` takes (`/Gain`, `/Pitch`, `/Length`,
`/Pan`, `/From`, `/Hold`, `/Seed`, with its ranges). So `barcues`'s list
goes in as it is. It is read and checked at `animation` (a bad one is the
declaration's error), at most 10 000 cues, and carried in the meta
(`"cues"` in `info --json`, `psanim_info`, the page's meta): `[{"t", "name",
"opts"}]`, in the order given. `check` lists them, and warns about a
name nothing makes and a cue at or after the end, which is never heard.

Work the times out above `animation`, from the same data the scene draws
from, and retiming the film moves its sounds with it. The two supported
sources: a storyboard's beats or `counts`,

```postscript
%!PS
% Four cards land on storyboard beats, written in counts at 120 a
% minute; each thuds as it stops, and a tick keeps the time.
/Fall 0.5 def
[ /intro 2 counts /c1 2 counts /c2 2 counts /c3 2 counts /end 4 counts ] storyboard
/cards [ /c1 /c2 /c3 ] def
<< /Size [320 180] /Duration storylength /FPS 30 /Background [0.05 0.16 0.11]
   /Cues [
     cards { beat Fall add [ exch /thud 0.8 ] } forall   % each card lands
     0 1 11 { counts [ exch /tick 0.3 ] } for            % the count
   ] >> animation
/scene {
  0 1 2 {
    /i exch def
    cards i get beat dup Fall add /quad-in tween 190 50 between /y exch def
    0.95 0.93 0.88 setrgbcolor 40 i 90 mul add y 60 80 rectfill
  } for
} def
```

and a plan read with `planmark`, the same plan that draws the screen:

```postscript
%!PS
% A terminal session is data: the plan that draws the screen also says
% when the build starts (a tick) and when the tests pass (a chime).
/session [
  [/type (make test)] [/mark /built] [/lines (cc a.c\ncc b.c\nlink) 0.25]
  [/out (all 12 tests passed)] [/mark /passed]
] 3 << /Prompt ($ ) /Tail 1 >> sessionplan def
<< /Size [480 200] /Duration session planlength /FPS 30
   /Cues [
     [ session /built planmark /tick 0.5 ]
     [ session /passed planmark /chime 0.6 ]
   ] >> animation
/scene {
  /Courier 16 selectfont 0.6 1 0.6 setrgbcolor
  session now 6 40 screenat pop pop
  /rows exch def
  0 1 rows length 1 sub { /i exch def 20 170 i 24 mul sub moveto rows i get show } for
} def
```

`examples/sound/cues.ps` is #194's acceptance check: three cards land on
storyboard beats, each with a thud as it stops, and a marimba note from a
sound map (`examples/sound/sounds.json`, its `marimba.wav` made for it
from ffmpeg's sine source, CC0). Rendered with `--param Beat=1.0` and
`1.6`, every sound started within 8 ms (the test's bound; the onset
finder reads an AAC track) of the time its cue gives, the beat plus the
fall, which is when the scene's tween puts the card down: 1.0, 2.0, 3.0
and 3.5 s, then 1.0, 2.6, 4.2 and 5.3 s, the cue list untouched (the
test `render_mixes_cues_at_their_own_times_from_a_sound_map`). Measured
against the cues' times, not the pictures, and not heard.

Not supported: the times of `script`'s cursor (it runs in the scene, and
its times are not known above `animation`), and moments inside a
component that its owner does not publish (#74).

**Rendering.** `psanim render` mixes the cues in the span with the
sounds the steps make (`docs/cli.md`, "Sounds a movie makes"). A cue
plays at its own time, to the sample: the frame that shows `t` is
already its moment, so it has none of a step's one-frame lag. With
`--from` and `--to` the cues in the span keep their offsets, and one
before it is left out. A name in neither the sound map nor the voices
stops the render before its first frame, naming the cue; `--no-sounds`
leaves the cues out with the rest.

**The sound map** is one JSON shape for every host: an object of names,
each a file's path, or `{"file": path, "gain": 0.8}` with the gain (0 to
1, default 1) multiplying the sound's own `/Gain`. `render --sounds
map.json` reads it (relative paths from the map's folder), the macOS
host's widget config takes it as `"sound": {"sounds": ...}` (relative to
the config), the page as `widget.sounds` (URLs). A name in the map is
played from its file before a built-in voice of that name is, at the
sound's `/Gain` (times the entry's gain) and `/Pan`; its other options do
not change it, so a piano is one file a note. `render` and the macOS host
play a file as one channel, the mean of its channels, and only its first
10 s; the page plays the file as the browser decodes it, every channel
and its whole length. In a render the sound map's files are read by
ffmpeg, so any format it reads works.

**Live.** The macOS host and the page play a movie's cues too, from
its meta, through the same voices, files, volume and mute as its other
sounds, with no one-frame lag: one rule in both (`CueSchedule`, in
`web/sound-out.js` and the host's `Sound.swift`, tested on one table,
`web/test/cue-cases.json`):

- Each frame of the surface that sounds takes the cues due from where
  the last frame's reach ended up to one frame interval `D` past its own
  time, so each cue is taken once, by the frame before it (or the one on
  it), even a frame the engine sleeps through (a still picture). A cue
  at `p` taken by a frame at `u` plays at `shown + (p - u)` on the
  host's audio clock (`shown` as for a step's sound, below, "Live"), so
  the cues one frame takes keep their spacing to the sample, and a cue
  sounds as the frame showing its time goes up. Across frames they move
  with the frames' own jitter (a few milliseconds, measured below).
- Time is counted on the movie's unwrapped clock: a looping movie's
  rounds end to end, so its cues play again each round, the cue at 0
  included. A held movie plays each once; a cue at or after the
  duration is never heard, as in a render.
- A frame on the same time as the last (drawn again) takes none, and
  so does one a little behind it (less than its `D`), except for cues
  past the last frame's reach. The first frame that sounds (the page's
  first gesture, unmuting), a step back of `D` or more, and a step
  forward of more than `D` plus 0.25 s (a frame over 0.25 s late: a
  widget waking, a stall) take afresh from the frame's own time: cues
  already past are not played late, as catch-up sounds are not. At most
  64 a frame.
- On the macOS host a widget's surfaces share where the taking has got
  to (#684): the surface that takes over sounding (the panel opened,
  full screen, back to the desktop window) goes on from the last one's
  reach, so a cue near the switch is taken, and played and sent over
  OSC, once. A cue a frame took plays when that frame goes up, even if
  another surface has taken over by then.
- The page asks the engine for a cue's voice with the frame that takes
  it; the macOS host makes it on its sound out's queue, as for a step's
  sound (a voice not ready by its time starts as soon as it is, and an
  engine paused after 30 s of silence starts again with the next sound,
  late by its start-up, about 60 ms).
- `<psanim-widget sounds="map.json">` loads the map from a URL
  (relative to the page; its files relative to the map, as `render`
  takes them from the map's folder), so one file serves the film and the
  page.
- `<psanim-player>` plays a movie's cues too, with `sound` or with a
  soundtrack (`audio`), from the same `sounds` map (#197; `docs/wasm.md`,
  "A soundtrack"): on the film's clock, which is the soundtrack's, so a
  cue lands where the soundtrack is. Paused or scrubbing, none plays.
  Its `exportVideo` mixes them, files included, into the saved film
  (#722; `docs/wasm.md`, "Saving a video").

Not built yet: cue pitch for a file, and ducking.

### Built-in voices

Nine voices, made by one Rust function (#474). A host asks for a voice
by name, options and sample rate, gets its samples back, and only
schedules and mixes them:

- Rust: `psanim::voice::render(name, &VoiceOptions, rate)`, or
  `render_json(name, "{\"Gain\":0.5}", rate)`; `voice::VOICES` lists
  them.
- C: `psanim_voice(name, opts_json, rate, &len)` returns a buffer of
  `len` floats to free with `psanim_voice_free(buf, len)`, or NULL with
  the reason in `psanim_voice_error()`; `psanim_voice_names()` lists
  them. No handle is needed.
- wasm: `pa_voice(name, nlen, opts, olen, rate)` returns the count and
  leaves the samples at `pa_voice_ptr()`.
- JavaScript: `engine.voice(name, opts, rate)` returns a `Float32Array`
  of its own, `engine.voiceNames()` the names; no movie need be open.

The samples are mono, the sound starts at the first sample (a host puts
sample 0 at the sound's time), and the last sample is 0. At `/Gain 1`
(the default) the loudest sample is −1 dBFS (0.891), except `whoosh`
(0.2) and `chime` (0.82), and `/Gain` scales that. Those two keep the
demo's levels, which were lower: a `/Gain` is as loud as the same
`gain=` in `cue_demo.py`, so the balance the demo's films had holds
(`whoosh` normalised to −1 dBFS would be 14 dB louder than the demo's). `whoosh` and `glide` swell in by design; their
first sample sounds, quietly. Any rate from 8 000 to 192 000 samples a
second. The last 2 ms ramp to that 0 on a smootherstep (#628), so a
host can stop a voice at its end without a click and the ramp has no
corner to tick at.

| Voice | Keys | What it is (defaults in brackets) |
|---|---|---|
| `click` | `/Gain` `/Seed` | a dry 12 ms click: a burst of high-passed noise, for a button or a switch |
| `tick` | `/Gain` `/Pitch` `/Seed` | a 50 ms ping at /Pitch (2600 Hz) with a hiss, for a card's edge or a clock |
| `thud` | `/Gain` `/Pitch` `/Seed` | a sine falling from 1.8 × /Pitch to /Pitch (50 Hz) with a knock of brown noise, 0.45 s, for an impact |
| `knock` | `/Gain` `/Pitch` `/Seed` | a hollow wooden knock, three damped partials over /Pitch (220 Hz), 0.18 s |
| `pluck` | `/Gain` `/Pitch` `/Length` `/Seed` | a plucked string at /Pitch (330 Hz), dying away over /Length (1 s); high notes die sooner, and above about 4 kHz (at 44.1 or 48 kHz) it is a burst of under 20 ms, not a note |
| `chime` | `/Gain` `/Pitch` `/Length` | a bell of three partials of /Pitch (880 Hz) ringing for /Length (1.8 s), for an arrival |
| `tone` | `/Gain` `/Pitch` `/Length` | a sine at /Pitch (440 Hz) held for /Length (0.4 s), for a value heard as pitch |
| `glide` | `/Gain` `/Pitch` `/Length` `/From` `/Hold` | a sine rising evenly in pitch from /From (an octave below) to /Pitch (440 Hz) over /Length (0.9 s), then holding /Pitch for /Hold (0 s); with a hold, the rise is quieter |
| `whoosh` | `/Gain` `/Pitch` `/Length` `/Seed` | pink noise in two octaves around /Pitch (900 Hz) swelling for /Length (0.5 s), for something moving |

The options are a JSON object with these keys, each a number: `Gain` 0
to 1, `Pitch` and `From` 20 Hz to 20 kHz and below 0.45 of the sample
rate (under 19,845 Hz at 44.1 kHz; at 48 kHz, 20 kHz is the limit; a
`thud` starts at 1.8 × `Pitch`, which must be below 0.45 of the rate
too, so its `Pitch` stays under 0.25 of it), `Length` 0.02 to 10 s,
`Hold` 0 to 10 s (`Length` plus `Hold` at most 10), `Seed` a whole number 0 to 2147483647. `Pan` is accepted and
ignored: where a sound sits is the host's mix. A key a voice does not read is ignored, whatever its
value, so a host can pass a movie's options on as they are; a key not
in that list, a value out of range for a key the voice reads, an
unknown voice or a rate out of range is an error.
`/From` and `/Hold` are `glide`'s alone, for a bar chart's tone that
rises from the axis's pitch and holds its bar's note (`barsound.ps`).

The thud, tick, whoosh, chime, tone and glide are the demo's
`cue_demo.py` recipes (the glide's attack, swell and release, #622,
the tone's attack and release, #628, and the chime's 2.5 ms attack,
#637, turn smoothly where the demo's ramps were straight: a straight
ramp's corner is a faint broadband tick); `click`, `knock` (the modes of a struck wooden
bar) and `pluck` (Karplus-Strong, its all-pass tuned at the note itself,
measured within 3 cents up to 2 kHz) are new.

**A high `pluck` is a burst, not a note** (#569). Each time round the
string loses a little to the average of two neighbours that makes it a
string, more the higher the note, and a note goes round /Pitch times a
second, so high notes die much sooner than /Length says. Measured with
the default /Length 1, the time from the loudest moment until the sound
(its level over 1 ms) first falls 20 dB below it: at 44.1 and 48 kHz
about 75 ms at 2 kHz, 30 ms at 3 kHz, 12 to 15 ms at 4 kHz and 8 to 14
ms above, a tick with a pitch rather than a note. The loss goes with
/Pitch over the sample rate, so at a lower rate it starts lower: at
22.05 kHz a 2 kHz pluck falls 20 dB in 23 ms, and at 8 kHz a 1 kHz one
in 20 ms. For a ringing note above about 2 kHz use `chime` or `tone`.

**Noise and `/Seed`.** `click`, `tick`, `thud`, `knock`, `pluck` and
`whoosh` are made with noise (`click` and `whoosh` all of it; the strike
of `tick`, `thud` and `knock`; the string's first shape in `pluck`). The
noise comes from a fixed seed, so every `thud` is the same `thud`, as a
sample would be. `/Seed` picks another noise: a whole number from 0 to
2147483647, where 0 (the default) is the voice's own, and the same seed
gives the same sound to the bit. Every seed has the same recipe and
is scaled to the same peak (the voice's level), except as below for
`click` and `pluck`; the detail moves, so a run of sounds with seeds 1,
2, 3 is one thing heard again, not a loop of one sample. At the same
peak, the loudness (RMS) of `click` and `pluck` moved with the seed by
up to 3.4 and 3.8 dB (48 kHz, seeds 0 to 9; at 44.1 and 48 kHz every
`click` seed from 1 to 9 was louder than seed 0), so for these two a
seed louder than seed 0 at the same options and rate is turned down to
seed 0's loudness (#625), and so peaks lower; a quieter one is left at
the level, since raising it would take its peak past it. Measured at 48 kHz over seeds 0 to 9,
after this: `click` within 0.01 dB of seed 0 (0.4 dB at 96 kHz), `pluck`
within 1 dB at 110, 330 and 1000 Hz but up to 4.6 dB quieter at 2 kHz,
where it is a short burst (above); the others move by 2 dB or less. The
spectrum's centre moves by under 10% (`pluck`, whose string starts from
the noise, by up to 35%); `thud` and `knock` change least, their noise
being only the strike. Seed 0 is never rescaled: every default sound is
as it was. `chime`, `tone`
and `glide` have no noise and ignore it. The OSC message (below)
carries `/Seed` as its last argument.

**The same to the bit everywhere.** The voices use only `+ - * /`,
`sqrt`, `floor` and bit operations on `f64`, which IEEE 754 rounds alike on
every platform: sine, exponential and logarithm are computed in the
module, never by the platform's maths library, whose last bits differ.
`crates/psanim/tests/voices/golden.txt` holds a hash of each case's
samples (every voice at 44.1 and 48 kHz, and options and rates besides);
`crates/psanim/tests/voices.rs` checks it on Linux, macOS and Windows in
CI, and `scripts/wasm_smoke.mjs` checks the browser build against the
same file.

### Live: how the host hears and when it plays

- **The channel.** After each render the host drains the movie's sound
  outbox: Rust `Movie::take_sounds`, C `psanim_sounds` (JSON, like
  `psanim_frame_reads`), wasm `pa_sounds_ptr`/`pa_sounds_len` (JS
  `engine.takeSounds()`), and the web widget worker's frame result,
  which carries `sounds` beside `printed`. Each sound is `{t, name,
  opts, catchup}`. `catchup` is true for a tick run only to catch up: run
  again from a checkpoint (a seek back, a tick that failed and ran
  again), or run by the first frame drawn, or one earlier than the last,
  to reach the frame one interval (at the movie's FPS) before it
  (`render --from`, a host that starts late, a seek). That frame's own
  ticks are fresh, as in play, so a loop that wraps sounds again. Sounds
  no host took yet of ticks a rollback runs again are taken back and
  said again as those ticks run. A host
  drops those. A failed frame leaves its ticks' sounds for the next
  frame that draws, and a tick that failed part way keeps none (it runs
  again). At most 64 sounds a tick, and 4096 kept between takes (the
  oldest dropped).
  The printed text (`psanim_output`, `takePrinted`) carries the
  demo's cues today, but it is shared with a program's debugging
  output, unstructured and unvalidated, and `render` ignores it: fine
  for a prototype, not as the contract.
- **When.** A render runs the ticks up to this frame's time `tF`, so a
  sound of tick time `t` is played at `shown(F) + max(0, L - (tF - t))`,
  where `L` is one frame interval `D` (33 ms at 30 fps, 17 at 60), less
  one tick for a persistent movie, whose tick paints the frame at its own
  time: never before `shown(F)`. It is `render`'s rule (#475: a frame
  interval after the tick, never before the frame that first shows it),
  put on the frame's clock, so a film and its widget agree; with one tick
  a frame, a persistent movie's sound plays on the frame its tick paints. The time is anchored to this frame, never the one
  before. A frame drawn on waking from `stepsettled` sleep may come
  seconds after the last, and a press's sound must not wait that long.
  In steady running, `tF - t` lies within one frame, so a sound is at
  most one frame after the picture that shows it and never before it.
  A persistent movie's tick paints the frame at its own time, so its
  sound comes one tick sooner, `shown(F) + max(0, t + D - tick - tF)`
  with `tick` one tick (`1 / tick_rate`), as `render` places it (#475):
  with frames drawn at the tick rate, on the frame it paints. The browser (#477) and the
  macOS host follow this.
  The spacing between sounds is exact to the tick within one frame's
  batch. Across frames it moves with any jitter in when frames are
  shown, unless the host keeps a smoothed offset from movie time to its
  audio clock and schedules `t + offset + D` (falling back to the
  formula when the offset jumps, as on a wake). On the Mac (#476) the
  frames' jitter measured 0.5 to 4.3 ms a second on average, 8.4 ms at
  most (up to 22 ms on a busy machine), under a frame, so the plain
  formula is kept there, with one constant lead (about
  24 ms) so that a sound handed to the output starts on its own sample;
  the browser's are below ("The browser"). Add the render's own time and the output
  buffer. The thresholds usually quoted from ITU-R BT.1359 (about 45 ms
  of sound early, 125 ms late, before viewers notice) were not checked
  against the text here, but the direction is the point: sound late is
  forgiven more, and this design is only ever late. These are the
  design's bounds. On the Mac the lead and the output device's own 16.7
  ms come on top (`hosts/macos/README.md`, "Sound out"); the delay from
  a sound to the speaker has not been recorded yet. The browser's is
  measured below ("The browser").
- **Stale sounds are dropped.** A frame drawn on waking from
  `stepsettled` sleep, after a stall or a reload, runs many ticks at
  once. A sound more than 0.25 s older than the frame (or than one
  frame interval, if that is longer) is dropped, and at most 32 voices
  sound at once. Nothing that sounds is cut: a voice that gives way to
  the 33rd, and the mix on Mute Sound or stop, fade out over 10 ms
  (#637).
- **One surface sounds.** A Mac widget draws on up to four surfaces
  (menu bar, desk, panel, full screen), each its own movie, so each
  would emit the same sounds. The one being used sounds; the menu bar's
  small picture never does.
- **Off by default.** A widget that makes noise unasked is a bad
  surprise: sound is opt-in in the widget config and on the element.
  A page can only sound after a user gesture anyway (the browsers'
  autoplay rule); sounds before it are dropped.
- **Feedback.** A widget whose audio feed hears the system output
  (`"source": "output"`) would hear its own sounds as onsets. The tap
  excludes the host's own process when a widget has sound on
  (`CATapDescription(stereoGlobalTapButExcludeProcesses:)`; not heard yet).

The macOS host (#476, built: `hosts/macos/README.md`, "Sound out"): its
own AVAudioEngine, separate from the audio feed's, with one
AVAudioSourceNode that mixes pre-made buffers at sample offsets. It runs
on the CACurrentMediaTime clock the feed already uses. Voices are handed
to the render callback under a lock it only tries, so it never waits. The browser (#477): the AudioContext
`web/audio-feed.js` already shares, `AudioBufferSourceNode.start(when)`
through a gain and a `StereoPannerNode`, voice buffers made in the
worker and cached.

### The browser

`<psanim-widget sound>` (#477, `web/sound-out.js`;
[the guide](widgets-guide/web.md#7-sound) says how a page uses it). Off
without the attribute. The page's first click or key, anywhere on it,
makes or resumes the AudioContext that `web/audio-context.js` shares
with the audio feed, within that click or key even while
`sound-out.js` and `audio-context.js` are still loading (#579: the
context is kept in a `globalThis` slot, so `widget.js` can make it
before either has loaded, as Safari wants); until it runs, a frame asks for no voices and its
sounds are dropped. Each frame's result carries its sounds, and the
samples of each built-in voice the page does not hold yet for that
name, options (without `/Pan`) and rate: made by `engine.voice` in the
widget's Worker and transferred (`widget-core.js` `voicesFor`). The page
keeps them as AudioBuffers; a new engine or a new context starts the
record again. A name in the `sounds` property (a name to a URL) is a
file, fetched and decoded once per URL and played at `/Gain`; a name in
neither is a warning, once, and silence. Each sound is an
`AudioBufferSourceNode` through a `GainNode` and a `StereoPannerNode`
(`/Pan`) into the widget's gain (its `volume` attribute, 0 to 1; 0.6 by
default, the macOS host's default volume; a change glides there in a few
milliseconds),
started with `start(when)`:

- `when` is the rule above, `shown + D - (tF - t)` clamped to `shown` ...
  `shown + D`, as the macOS host's `SoundTiming.playTime` has it, and
  for a persistent movie one tick sooner, as `render` places it (#475):
  `shown + max(0, t + D - tick - tF)`. `shown` is the context's
  `currentTime` as the frame's result comes (the page puts the picture up
  then, or the Worker already has), plus a lead of the context's
  `baseLatency` (at least one render quantum, 128 samples): a time
  already past when the audio thread sees it starts late, and closer to
  the sound after it. `D` is one interval at the rate the widget draws. A
  sound older than its frame by more than 0.25 s, or than `D` when that is
  longer, is dropped; so is a catch-up sound, uncounted. At most 32 sound
  at once: a new one stops the one that starts first (or is dropped, when
  it would be that one). The one that gives way fades out over 10 ms on
  a smootherstep, and turning the sound off (`stop`) fades the whole mix
  so, rather than cutting what sounds (#637: a cut is a click); one not
  started yet just stops.
- A frame's own step is stamped with the start of its tick: the frame at
  0.5 s of a 30 fps movie carries the sound of the tick at 0.4667 s. So
  in steady running at the movie's rate `tF - t` is one interval and the
  sound starts as the picture goes up, which is what was measured. A
  persistent movie's scene sounds at the frame's own time (the frame at
  0.5 s carries a sound at 0.5 s), and with the tick taken off it too
  starts with the picture (measured the same: `persist=1`).
- The output's own delay comes on top: nothing subtracts `outputLatency`,
  since a sound cannot start before `currentTime` and moving one sound of
  a frame would break its spacing.

What was run, on a Mac mini (Mac16,10, Apple M4, macOS 27.2.1), headless,
so with `--mute-audio` (Playwright's default for headless Chromium):
nothing was heard, and the sound was recorded inside the page.
`web/test/sound.html?measure=1` is a metronome, a `click` and a white
frame every 15 ticks at 30 fps; an AudioWorklet tap after the widget's
gain records its sound, each onset is timed on the page's clock by
`getOutputTimestamp` (when the context says it is heard), and set
against the animation frame after the result of the frame that flashed
(on the page's thread, the canvas is drawn as that result comes). 20 s
each in Google Chrome 158, headless:

| Thread | Clicks | Dropped | `when - shown` | Frame jitter, mean / most | Heard onset minus that animation frame | Onset to onset (24 000 samples wanted) | `baseLatency` / `outputLatency` |
|---|---|---|---|---|---|---|---|
| page | 40 | 0 | 0 ms | 2.0 / 4.0 ms | 10.4 ms mean, 7.2 to 13.5 | 23 808 (10), 24 064 (29) | 5.3 / 16.0 ms |
| Worker | 40 | 0 | 0 ms | 2.3 / 6.7 ms | 11.0 ms mean, 7.1 to 16.0 | 23 808 (12), 24 064 (26), 24 320 (1) | 5.3 / 16.0 ms |

The same onsets as processed by the graph (before the output's delay)
came 6 to 15 ms before that animation frame, so the heard time is the
graph's time plus about what the context reported (16 + 5 ms; its
`outputLatency` read 0 until the first sound played). Between frames the
spacing moves by the quantum `currentTime` advances in (128 samples,
2.7 ms) and the frames' own jitter: in the Worker at 10 frames a second
with a click every 2 ticks (`fps=10&every=2&quiet=15`, 300 clicks, 3200
samples wanted), the gaps within one frame's batch were exact (3200, 98
of them) and those across frames 3008 to 3520, with one of 2240 (−6 to
+7 ms, once −20). No smoothed offset from movie time to the context's
clock was built for that; whether a stream of pin hits needs one is for
a person listening to say. These are numbers from a muted, headless browser and what
its context reported, not a recording from a speaker, and an animation
frame's time is when the browser starts the frame, before the picture
is on the screen. Not run: Firefox (Playwright's does not start on this
Mac), Safari (it would play aloud), and a person listening.
`scripts/browser_smoke.mjs` checks the rule to the sample in an
`OfflineAudioContext` (Chromium and WebKit: three ticks of one frame at
samples 4800, 5600 and 6400 at 48 kHz, panned left, centre and right),
and the metronome on both threads in Chromium (CI runs that one). Until
its click nothing of Playwright's runs in the page, whose `evaluate`
gives the page user activation as a click would (#645): the page itself
reports, on the console, no activation, no context, nothing played and
four beats dropped, and after the click no more sounds play than the
beats since it, and none of a tick offered before it. After the click
its waits count beats, not seconds (#649): on a loaded machine the
frames come slower, and a simulation's beats with them (89 frames and 5
beats in 6 s, every one played, failed the old 6 s wait), so it waits
for the first sound played (within 6 beats offered) and then judges
windows of 12 beats, at most 2 dropped in one, and no beat missing (the
ticks offered from the last before the click on are every half second). The frame after a
stall of the machine runs the ticks it missed and the rule drops their
sounds stale, rightly (an 8 s freeze of the page's main thread dropped
15 of the 16 beats in it): a span with a wait of over 200 ms between two
frames (a stale sound needs 250, and a frame is seen up to an animation
frame late) is such a stall (with none, no sound is stale), and the next
is judged instead, for up to 120 s. A page that offers no beats at all
fails after a wall-clock cap (20 s for the first, 30 s a window),
counting only time in which the page had animation frames (at most a
second a poll): on a machine whose load average was over 100,
Playwright's Chromium gave the page none for over 20 s while its script
ran on (up to 120 s in all). A first click that lands while
`sound-out.js` and `audio-context.js` are still loading (the script
holds both) makes the context within the click, and the metronome sounds
from that one click, with no second (#579); that check too runs nothing
of Playwright's in the page before its click (#649), and waits for its
first sound by beats:
checked in Playwright's Chromium 159 (muted) and, with the metronome
silent, its WebKit 27.2, whose context ran after the click. Neither
browser holds a context to a gesture the way Safari does, so the Node
test `web/test/sound-cold.test.mjs` does, with a stand-in context that
runs only when resumed within one. Not run in Safari.

### A synth engine (SuperCollider)

Assessed on paper: SuperCollider is not installed on the machine the
spike ran on, and nothing was installed for it. A host talks to its
server, `scsynth`, over OSC on UDP. `/s_new` starts a SynthDef by name
with arguments (`freq`, `amp`), and a bundle with a timetag schedules it
to the sample. SynthDefs must be compiled first, by `sclang` or shipped
as `.scsyndef` files. Its non-real-time mode renders a score of OSC
commands to a sound file, which would fit `render`. Against it:

- it is a separate program to install, start and keep running;
- it does not run in a browser (no UDP from a page);
- it is GPL-3. Talking to a separately installed copy over OSC keeps it
  apart; whether `scsynth` could ever be bundled with the Mac host is a
  licensing question for the owner, and this design does not need it.

So psanim does not depend on it. The event stream is the interface:
an optional OSC out in the Mac host (#478, built: next section) sends
every sound as `/psanim/sound name t gain pitch length pan from hold seed` in
a timetagged bundle. SuperCollider, Pure Data, Max or a DAW can then
voice a widget their own way, and the built-in voices stay the
default. Nothing of SuperCollider is installed or bundled.

### OSC out

The macOS host sends a widget's sounds as OSC over UDP when its config
says where (#478; `hosts/macos/README.md`, "Sound out"):

```json
"sound": { "osc": "127.0.0.1:57120" }
```

`osc` is `host:port` (`[::1]:57120` for an IPv6 address); 57120 is
SuperCollider's language, `sclang`. It is off unless given, and works
with or without `"on": true`: `on` plays the sounds here, `osc` sends
them too, so with `osc` alone the receiver is the only voice. **Mute
Sound** stops both. The same sounds are sent as would be played: those of
the surface that sounds, after its frame is put up. Catch-up sounds are
never sent, and neither are stale ones (over 0.25 s old, "Live" above).
A name with no voice and no file is still sent: the receiver may know
it.

**One datagram a sound**: an OSC 1.0 bundle holding one message.

- The bundle's **timetag** is the time the sound is scheduled for
  (`SoundTiming.playTime`: "Live" above), on the host's clock
  (`CACurrentMediaTime`) mapped to the wall clock as NTP time: seconds
  since 1900 and a 32-bit fraction. The two clocks are read together
  once a frame, so the sounds of one frame keep their spacing exactly.
  It does not include the lead the host's own output adds (about 24
  ms), nor any delay the receiver needs. The time is at most one frame
  after the picture, so a bundle arrives at most a frame before its own
  time, and often at it: a receiver that waits for a bundle's time adds
  a fixed latency of its own (say 50 ms) to every sound, so none is
  late and all keep their spacing. Measured on an M4 Mac mini (the
  metronome, `hosts/macos/examples/sound-osc.json`, at 30 fps for 20 s,
  received by a Python socket on localhost): 19 sounds, the first
  frame's catch-up sound not sent, each bundle's time 16.4 to 16.6 ms
  after it arrived.
- The message's address is `/psanim/sound`; its type tags are
  `,sfffffffi`; its arguments, in order:

| # | Argument | Type | Value |
|---|---|---|---|
| 1 | `name` | string | the sound's name, as the movie gave it (`tick`) |
| 2 | `t` | float32 | the movie time of the tick that made it, in seconds |
| 3 | `gain` | float32 | `/Gain`, 0 to 1; 1 when not given |
| 4 | `pitch` | float32 | `/Pitch` in Hz; 0 when not given (the voice's own) |
| 5 | `length` | float32 | `/Length` in seconds; 0 when not given (the voice's own) |
| 6 | `pan` | float32 | `/Pan`, -1 left to 1 right; 0 when not given |
| 7 | `from` | float32 | `/From` in Hz (`glide`); 0 when not given |
| 8 | `hold` | float32 | `/Hold` in seconds (`glide`); 0 when not given |
| 9 | `seed` | int32 | `/Seed`, 0 to 2147483647 (the noise voices); 0 when not given (the voice's own noise) |

A given `/Pitch`, `/Length` or `/From` is never 0, so 0 means "not
given". `t` is for information: as a float32 it is about 8 ms coarse
after a day of a `"time": "run"` widget, and the timetag, not `t`, is
when the sound plays. A receiver that only knows the first six
arguments can ignore the last three. `seed` (#625) is an int32, not a
float32, because a float32 cannot hold every seed past 16777216; a
receiver that voices a noise sound can seed its own noise with it, so
that one seed is one sound each time. The host does not wait for an
answer. With no one listening on a port of this Mac, sends are refused
(a line on stderr, `failed` in `--stats`) and dropped, never sent late;
a receiver started after the host (or again) gets the sounds from then
on: measured with the listener started 8 s into a run, its first bundle
was the next sound, on time. An IPv6 or named host is parsed but was
not sent to here. The encoding is
written in `hosts/macos/menubar/Sources/PsanimHostCore/Osc.swift`, with
no library; `OscTests.swift` checks it to the byte and receives real
packets on a localhost socket.

**SuperCollider** (not run: SuperCollider was not installed where this
was written). Run it in `sclang`, whose port is 57120. It plays a
SynthDef named after the sound, if one is defined, 50 ms after the
bundle's time. It assumes that the function's `time` is the bundle's
timetag on sclang's clock (`Main.elapsedTime`); print the two side by
side before relying on the timing.

```supercollider
(
s.waitForBoot {
    SynthDef(\psanim_tick, { |freq = 2600, amp = 1, pan = 0|
        var env = EnvGen.kr(Env.perc(0.001, 0.05), doneAction: 2);
        Out.ar(0, Pan2.ar(SinOsc.ar(freq) * env * amp * 0.5, pan));
    }).add;
    SynthDef(\psanim_knock, { |freq = 220, amp = 1, pan = 0|
        var env = EnvGen.kr(Env.perc(0.001, 0.18), doneAction: 2);
        Out.ar(0, Pan2.ar(SinOsc.ar(freq * [1, 2.76, 5.4]).sum * env * amp * 0.2, pan));
    }).add;
    ~latency = 0.05;
    OSCdef(\psanim, { |msg, time|
        var name = msg[1], gain = msg[3], pitch = msg[4], pan = msg[6];
        var def = ("psanim_" ++ name).asSymbol;
        var args = [\amp, gain, \pan, pan] ++ (if (pitch > 0) { [\freq, pitch] } { [] });
        var wait = (time - Main.elapsedTime).max(0) + ~latency;
        if (SynthDescLib.global.at(def).notNil) {
            s.sendBundle(wait, [\s_new, def, -1, 0, 1] ++ args);
        };
    }, '/psanim/sound');
};
)
```

**Pure Data** (not run). Vanilla's `[netreceive -u -b 57120]` gives the
packets' bytes and `[oscparse]` turns them into lists. This patch takes
`[oscparse]` to unpack a bundle into its message and to ignore the
timetag, so each sound plays as it arrives, up to a frame early or late:

```text
[netreceive -u -b 57120]
|
[oscparse]
|
[list trim]
|
[route psanim]
|
[route sound]
|
[route tick knock thud]     <- one outlet a name; each gets t gain pitch length pan from hold seed
|
[unpack f f f f f f f f]
```

Max's `[udpreceive 57120]` should take the same message (not tried).
Neither Pd nor Max was run for this.

### The first consumers

Built (#479). **pkpachinko** sounds from `pachinkostep`, after
`worldevents`: a `tick` for each pin struck, pitched by its row and panned
to where it is, a `chime` for a pocket that pays, a fanfare of four rising
chimes as a `/jackpot` mode starts, and a `click` for each ball paid into
the tray; `/Sound false` turns them off
(`skills/psanim/references/pachinko.md`, "Sounds"). Every game on the
library, the two widgets included, now makes them; a live host plays them
only with its sound on.

**pkchart's `barcues`** turns a bar chart's values and its `/Grow`
timing into a cue list, `[t /name opts]`, one glide a bar from 220 Hz to
its pitch on the scale above, landing as the bar lands. Its list is
what `/Cues` takes (#194), so a chart can stay a pure movie that sounds
in a render. `gallery/bars-you-can-hear` came before `/Cues`: it is a
simulation whose `step` sounds each cue on the tick it falls in (so
each glide plays a frame after its beat, the render's rule for a step);
the scene stays a function of time. It is `barsound.ps` built this way,
and is left so: moving it to `/Cues` would move each glide a frame
sooner, a change to hear before making. Measured on its MP4 (30 fps, 5 ms onset
grid): each glide starts on the frame its bar's first pixel shows (one
frame after the beat, as the render places a step's sound), the held
pitches are 393.8, 556.9, 357.4, 745.1, 465.1, 588.7 and 328.9 Hz
(220·2^(v/50) to 0.1 Hz), the highest is the tallest bar, and nothing
sounds between one bar's note and the next bar's rise. Since #583 its
bars grow evenly (`bars` `/Ease /linear`), as the glide rises evenly in
pitch: mid-rise, each bar's top is within 3.4 units (mean 1.1 to 3.2) of
the value its pitch then sounds (about a frame ahead, the render's
one-frame placement), where the default cubic-out grow ran a mean 9 to
29 units ahead (37 at most). A person has not yet named the tallest bar
with eyes shut.

The cue's third element is the options dictionary of `sound`: `/Cues`
takes this shape as well as a gain alone (the owner's call on #194,
12-10).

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
"The audio feed").

**The command line's analyzer (#192)** is held to the fixture by
`crates/psanim-cli/tests/analyze.rs`, through the `psanim` binary: the
click, the notes, the sweep, a 1 kHz tone and silence, written as 16-bit
WAV files and analysed by `psanim analyze`, pass the table's rows for
silence, the steady sine's level, the sweep and the onsets (the click's
within 10 ms, one hop, not only 20); the tone is the loudest band, within
0.05 of the scale's value. On the click the rows agree with
the reference producer's analysis of the same samples to within 0.0002,
and give the same onsets. It is a port of the reference: a Hann window of
4096 samples at 44.1 and 48 kHz centred on each row, bins shared, onset
frames of `rate / 100` samples. A FLAC of the click, decoded by ffmpeg,
gives the WAV's numbers exactly.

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
