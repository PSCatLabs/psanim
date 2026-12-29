# The `psanim` command

```text unchecked
psanim <command> <program.ps> [options]
```

Install it with `cargo install psanim-cli --locked` (the crate is
`psanim-cli`, the binary `psanim`), or take a release archive (README,
"Install").

The program `-` is read from stdin; relative file names in it start at the
working directory.

| Command | Does |
|---|---|
| `info` | Prints what the program declares: canvas, output size, duration, frames, mode, seed, parameters. |
| `check` | Loads the program and renders a sample of frames small. Reports errors, blank frames (around each storyboard beat start, transition end and reel clip start too), no motion, abrupt changes, a loop that does not close, strings written by a frame, text cut off at an edge, too small to read or with no glyph, two texts that show through each other, and timings. |
| `watch` | Shows the movie in a page on this machine that follows the file: save, and the new version is drawn where the old one was ("`watch`, in detail", below). |
| `frame` | Renders one frame to a PNG. |
| `sheet` | Renders several frames onto one labelled contact-sheet PNG. |
| `render` | Renders the movie to `.mp4`, `.webm`, `.gif`, or a directory of PNGs; the sounds a simulation's step makes and the declaration's `/Cues` are mixed in, from the built-in voices or a `--sounds` map of files ("Sounds a movie makes"). |
| `bench` | Times loading and rendering, serial and on all cores. `--from`/`--to` time one stretch. A stateful or persistent movie times the stretch's first `--count` frames in order; given a `--from` past frame 0 it first reaches it (`catch_up_ms`, not counted in the frame times) and skips the pass on all cores (`parallel_fps` is null). |
| `api` | Prints the vocabulary; `psanim api tween` explains one word; `--markdown`, `--json` (an array of entries: all of them, or only what the name picks: one word, a library's words with `psanim api pkmotion`, the libraries with `--libs`). |
| `catalog` | Lists the ready-made elements a movie places as components, with their parameters and what each publishes for `componentvalue`; `psanim catalog spinner` prints one's source (with `--json`, `{"ok", "name", "source"}`); `--sheet -o a.png` draws every entry on one sheet; `--markdown`, `--json`. |
| `analyze` | Analyses a sound file into the audio signals a movie reads (`audio.level`, the `audio.band` bank, `audio.onset`, `audio.beat`) as a `--signals` CSV ("`psanim analyze`", below). |
| `voice` | Writes a built-in voice, the sound `sound` makes, to a WAV file; with no name, lists the voices ("`psanim voice`", below). |
| `mcp` | Serves `check`, `sheet`, `frame`, `api` and render jobs as MCP tools on stdin and stdout, for agents; the plugin starts it (`plugin/README.md`, which lists the tools and the sandbox). `psanim mcp --help` lists its limits. |

Every command except `mcp`, `help` and `version` takes `--json` for a machine-readable result on stdout.
Errors are JSON too in that mode, with `"ok": false`. The result (but for
`watch`, which writes a line as each thing happens) is written as the command ends, so a caller reads stdout as it comes, or
sends it to a file: one that waits for psanim to exit before it reads a
pipe can wait forever, since psanim's last write waits for room in the
pipe (on the Mac where #629 measured it, a pipe nobody reads holds 512
bytes, and a render's result with `--audio` is longer).

What the program prints (`=`, `==`, `print`, `pstack`) is shown by `frame`
(on stderr) and `check`, and is `"printed"` in their JSON. At most 64 KB
is kept per command; past that the text ends with
`[output truncated at 64 KB]` and the JSON has `"output_truncated": true`
(`false` otherwise).

## Selecting frames

| Option | Meaning | Commands |
|---|---|---|
| `--at T[,T...]` | times in seconds; past the end, the last frame and a note (`"notes"` in the JSON) | frame, sheet |
| `--frame K[,K...]` | frame indices; past the end, as `--at` | frame, sheet |
| `--count N` | N frames spread evenly (12 for sheet, 16 for check) | sheet, check, render with `--contact-sheet` |
| `--from T --to T` | a time range | sheet, render, check, bench |
| `--seam N` | the last N frames, then the first N | sheet |
| `--events NAME` | the frame at each event of a track, and the one before it; `--count` is then how many events (default 8) | sheet |
| `--all` | every frame | check |
| `--sync NAME` | the events the picture is compared with ("Sync", below) | check |
| `--sweep N` | exactly N runs of 24 frames scanned for pops, and every beat start, transition end and reel clip start, the same on any machine | check |

## Size and timing

`--scale F` (pixels per canvas unit), `--width PX`, `--height PX`,
`--fps N`, `--duration S`, `--seed N`, `--motion-blur N` (0 turns
declared blur off), `--shutter F` (with `--motion-blur` only: alone it
changes nothing, whatever blur the movie declares).

`--seed` replaces the declared `/Seed` everywhere, the code before
`animation` included, so a `/Duration` or `/Cues` computed from random
numbers is that seed's, in every command. Without it that code is read for
the declaration at seed 1, whatever `/Seed` the movie declares (it is not
known until it has been read), and the frames use the declared one; `check`
notes a movie whose declaration comes out otherwise there. PSCat's noise
operators (`gnoise2` and its kin) are at 0 in that first reading, and at 1
in the frames of a movie with no `/Seed`: for a length computed from them,
give `--seed` or call `noiseseed` first.

`sheet` and `check` default to small frames (320 px wide) because they
are previews; `watch` fits the longest side into 960 px; `frame`, `render`
and `bench` default to scale 1.

## Inputs

`--param NAME=VALUE` (repeatable) for the program's `param`. VALUE is a
number if it parses as one (a real: `--param Speed=3`), else text
(`--param Theme=amber`), unless it starts with `[`, `/`, `(` or `<<`:
then it is one PostScript literal, `--param 'Grid=[65 5]'`,
`--param Palette=/dusk`, `--param 'Opts=<< /Grid [8 4] /On true >>'`,
read without running anything. A literal holds numbers (an integer stays
one), `/names`, `(strings)`, arrays, dictionaries with name keys, `true`,
`false` and `null`; a procedure, `//name`, a bare word to run, a hex
string, or more than one value is an error, and so is a string that is
not UTF-8. Text that starts with one of those characters is written as a
string: `--param 'Path=(/tmp/a.png)'`. A literal may be up to 1 MiB, nest
32 deep and hold 100 000 values.
`--signals FILE.csv` (repeatable) for `signal`, `sinceevent`,
`eventcount` and `textsignal`. The CSV's first column is time; other
columns are signals; a header ending in `!` is an event track (one with no
marked cell is the same as no column); a header
ending in `$` is a text signal, each cell's text held from its row's time
until the next (before the first, `textsignal` gives its default). In a
file with a text column a cell may be quoted, `"Act one, scene two"`,
with `""` for a quote inside and `""` alone for the empty text; in a file
without one, quotes are characters like any other. `--text NAME=VALUE`
(repeatable) sets a text signal for the whole movie, over a CSV's of the
same name: `--text 'now.playing=Maple Leaf Rag'`. A text is cut to 256
bytes of UTF-8. `--audio FILE` and
`--audio-offset S` give `render` a soundtrack ("A soundtrack", below),
and give `info`, `frame`, `sheet`, `check` and `render` the file's analysis as
signals ("`psanim analyze`", below);
`--audio-gain`, `--loudness` and the `--audio-title`,
`--audio-artist`, `--audio-licence` and `--audio-source` credit set its
level, the film's loudness and whose the music is ("Loudness, level and
credit", below);
`--sounds MAP.json` gives `render` (and `check`, for its warnings) a map
of sound files ("Sounds a movie makes", below).

## Output

`-o PATH`; the format follows the extension: `.mp4` (`.m4v`, `.mov`),
`.webm`, `.gif`, `.apng`, `.webp`, or no extension for a directory of PNG
frames. `render --format mp4|webm|gif|png` names it instead, whatever the
name says, for an output whose name has no extension or a different one;
`--format` also names the formats that have no extension of their own
(`webm-alpha`, `prores`, `prores4444`, `ffv1`; "Alpha, ProRes, APNG and
WebP", below). A
name with no extension that already exists and is not a directory
(`/dev/null`, a FIFO, a file) is not made a PNG sequence: the run stops
(exit 2) and says to pass `--format`; with it, a video is written into
it (in place, for a device or a FIFO). `render --format gif -o
/dev/null` renders every frame and keeps nothing. MP4 needs an output
it can seek, so it cannot go into a FIFO (ffmpeg says so); GIF and WebM
can. Run on macOS with ffmpeg 9.0: MP4, WebM and GIF into `/dev/null`,
GIF and WebM into a FIFO with a reader. `--crf N` sets video
quality (lower is better; default 16 for MP4, 28 for WebM);
`--gif-colors` and `--gif-dither` set a GIF's palette ("GIF palette and
dither", below). `-j N`
threads (default one per core; stateful and persistent movies use one).
`-q` quiet. `--cols N`, `--thumb PX` for sheets.

### The sound under a sheet

With `--audio FILE`, or `--signals` that hold a sound's level, beats or
onsets, `sheet` draws a strip under each row of frames, so sync can be
judged from a still (#196). `render --contact-sheet` draws the same.

- **Time.** A black arrow and a dotted line stand under the middle of each
  frame, at its time. Time runs evenly from one to the next. A row's strip
  starts half way from the frame before it and ends half way to the next
  row's first frame, so nothing falls between two rows. Where the frames
  are not evenly spaced, the seconds between two of them are written under
  the strip. Where the next frame is not later (`--seam`) the strip breaks.
- **Marks.** A beat (`audio.beat`) is a red triangle with a line through
  the strip, an onset (`audio.onset`) a blue ring under it, one of the
  movie's `/Cues` a green diamond, and an event of another track named with
  `--events` a purple square. Each kind has its own lane, so a beat and its
  onset both show. Where marks are too close for all their shapes, the
  lines are thin and only some have one: that says nothing of the beat.
- **Loudness** is `audio.level` as amplitude, against the sound's loudest
  moment. It is smoothed (measured over about 45 ms), so on a sheet of
  neighbouring frames it swells some 40 ms before a hit: read the time from
  the marks.

To see whether a cut is on the beat, take every frame around it. The
picture is late by the frames from the beat's line to the first frame that
changed:

```sh
psanim sheet film.ps --audio song.ogg --from 1.8 --to 2.6 --count 24 --cols 6
psanim sheet film.ps --audio song.ogg --events audio.beat    # the first 8 beats
```

`--events NAME` takes the frame at each event, which is the first drawn at
or after it, and the frame before it: a film that cuts on the beat shows
two pictures in each pair. A late film shows the same one twice, which
does not say how late. NAME is an event track (`audio.beat`,
`audio.onset`, or a CSV's own, with or without its `!`), `cues` for all of
the declaration's `/Cues`, or one cue's sound (`thud`). `--from T` starts
later. A name nothing has is a usage error that lists what there is; so is
a sound with no such event in the range. `--json` adds `events` (`name`,
`shown`, `in_range`).

A sheet with no sound among its signals is what it always was, byte for
byte.

### A poster and a contact sheet in the same run

`render --poster FILE.png --poster-at T` also writes the frame at T
seconds (default 0), and `render --contact-sheet FILE.png` (with
`--count`, `--cols`, `--thumb`) the contact sheet of the frames rendered.
They are the bytes `psanim frame --at T` and `psanim sheet` would write
of the same movie, with the same options, except that `--scale`,
`--width` and `--height` size the video, so they apply to the poster
(as they would to `frame`) and not to the sheet, which is what `sheet`
makes without them. The poster is one of the video's own frames, so it
must be one of the frames rendered (`--from`/`--to`). The sheet's frames
are drawn at thumbnail size, since a frame drawn small is not the same
pixels as a large one scaled down, by a second copy of the movie on a
thread beside the video's. `--max-memory-mb` caps the whole process,
so the two copies share it.

What this saves is for a stateful or persistent movie, which `frame`
and `sheet` each play from the start, on one core, to reach their
frames. Here the poster costs nothing. The sheet is still a pass
through the movie at thumbnail size, but it runs beside the video, on a
core such a movie leaves idle when nothing else is running. The
gallery's build uses both (`scripts/build_gallery.sh`).

```sh
psanim render film.ps -o film.mp4 --poster poster.png --poster-at 12 \
  --contact-sheet sheet.png --count 12 --thumb 400
```

### A soundtrack

Making a film to a song, from the first look at the song to checking the
cuts: the skill's chapter
[A film to music](../skills/psanim/references/audio.md). This section and
the ones after it are the reference.

`render --audio FILE` muxes a sound file into the video: AAC in an MP4,
Opus in a WebM, 16-bit PCM in ProRes, FLAC in FFV1. The input is any file ffmpeg can decode; WAV and Ogg
Opus are the ones run. `ffprobe`, which comes with ffmpeg, reads its
length before the render starts, so a file that holds no audio fails at
once (exit 2; a missing ffprobe is exit 3, like a missing ffmpeg).

```sh
psanim render gallery/fresh/fresh.ps --audio gallery/fresh/fresh.ogg -o fresh.mp4
psanim render film.ps --audio song.wav --audio-offset 1.5 -o film.webm   # the song starts 1.5 s in
psanim render film.ps --audio song.wav --from 10 --to 20 -o part.mp4     # 10 s of film, 10 s of song
```

- `--audio-offset S` is the movie time at which the file's first sample
  plays (default 0). A positive offset delays the sound, with silence
  before it; a negative one skips the first `-S` seconds of the file.
- The sound covers the same span as the frames: with `--from`/`--to` it
  starts at the first frame's time (`first / fps`) and lasts as long as
  the frames do, so a part rendered alone is in sync on its own.
- A file longer than the render is cut at its end with a 50 ms fade; a
  shorter one is padded with silence. A note names both lengths when they
  differ ("A film and a song of two lengths", below), and `--json` has
  them. The video and audio streams are
  the same length to within a frame.
- A GIF, APNG, WebP or a PNG sequence has no sound: `--audio` prints a
  warning and the frames are written anyway. ProRes takes it as 16-bit
  PCM, FFV1 as FLAC.
- An MP4's sound is encoded with ffmpeg's `nmr` coder at an average rate
  where ffmpeg has it (9.1 on), and with `twoloop` before that. In 9.1
  `twoloop`, and `nmr` at its default constant rate, never finish some
  sounds that start after silence (#733).
- If ffmpeg stops making progress while it encodes a film with sound,
  the render stops it and fails (exit 3), naming its version, and the
  file that was there stays. It waits for five minutes of ffmpeg's own
  progress reports that all say the same, so a slow machine or a long
  film is not stopped. A video written in place (a FIFO) is not watched.
- The other runs of ffmpeg and ffprobe that a command waits for have the
  same five minutes (#826): reading a soundtrack or a file of a `--sounds`
  map, the passes of `--loudness` and the measure of the film, and
  `analyze`. The time counts only while nothing new comes, neither sound nor
  a report that has moved, so a long song on a slow machine is read to its
  end; a soundtrack that is skipped into gets the skipped sound's length on
  top. The error names the file or the pass (exit 3). Only the measure of
  the finished film is no error: the film stays, with a warning.
- With `--json` the result has `"audio"`: the file, `"codec"` (`aac`,
  `opus`, `pcm_s16le` or `flac`), `"offset"`, `"start"` and `"seconds"` (the span, in movie
  time), the file's own `"source_seconds"`, and `"cut"` (whether it ran
  past the end and was faded). It is `null` without a soundtrack.
  `"notes"` is a list, empty but for the note on the lengths.

**A film and a song of two lengths** (#738). `render` (before the first
frame) and `check` print a note, and `--json` has it in `notes`:

```
note: the film ends at 20.00 s and the song at 12.00 s: the last 8.00 s have no sound from it. To end with the song, set /Duration to 12.00
```

It is no warning and changes no exit code: a film may well use a part of
its song. `--audio-offset` moves the song's end, and the frames drawn are
what is compared: with `--from` and `--to`, only whether the song covers
them, since a range that stops early cuts it on purpose. A difference under
a tenth of a second, or a frame and a half, is not one. A GIF or a PNG
sequence has no sound, so `render` says nothing there.

Nothing is said where the film stops in the silence after the song's last
sound, nor where its length was worked out from the song, or may have been:
cut on one of its beats, or some time after one. A movie that read nothing
of the song (`audio.*`) while it loaded has a length of its own. To tell for
one that did, it is loaded with other songs, and the note is printed only if
its length stays the same with each. (Each time takes the memory of the
song's signals twice: about 200 MB for an hour.) For a film that ends first
they are the song slower, faster and later, by a second or more of the film;
for one that outruns it, the song some seconds later, and without its end.
So a film that asks for a beat the song does not have gets the note, and one
of a length that follows the song's beats, their number, its tempo (where
the film ends first) or its last sound does not. Where the movie does not
load with such a song, nor with one a hair from its own, nothing is said,
nor where all this takes over ten seconds (a setup of more than about
three). A setup over 200 million steps gets no such note either. The song's
length is its analysis's, so `check` needs no ffprobe for it.

Sync was measured on a movie that flashes white on every whole second,
muxed with a WAV that clicks on every whole second (the test
`render_audio_muxes_a_soundtrack_in_sync_with_the_frames`): the decoded
clicks land on the flash frames, within a frame, in MP4 and WebM, for a
whole render and for `--from 0.4 --to 2.5`. A gallery piece names its
soundtrack with a `% Audio: FILE` comment, which `scripts/build_gallery.sh`
passes to the MP4 render; Fresh is the first.

### Loudness, level and credit

```sh
psanim render film.ps --audio song.ogg --loudness -14 -o film.mp4      # the film at -14 LUFS
psanim render film.ps --audio song.ogg --audio-gain -6 -o film.mp4     # the song 6 dB down under the cues
psanim render film.ps --audio song.ogg --audio-licence 'CC0 1.0' -o film.mp4
psanim info film.ps --audio song.ogg                                   # prints the song's credit
```

- `--loudness LUFS` (-70 to -5) brings the film's whole sound, the
  soundtrack with the sounds and cues mixed over it, to that integrated
  loudness, with ffmpeg's `loudnorm`: once to measure, once to change. It
  changes the level alone when that keeps the true peak under -1 dBTP;
  otherwise `loudnorm` limits the peaks as it goes, which reaches less
  than asked on a track of loud transients, so the result is measured
  and, while it is more than 0.5 LU off, normalized again from the
  original with the aim moved by the miss (at most three times). A
  target the peaks leave no room for is missed rather than met by
  clipping, with a warning: Fresh, a beat with 0 dBTP kicks, asked for
  -9, reached -12.0 LUFS after three passes (and its MP4's true peak
  went to +1.0 dBTP, which is warned about too). It is
  off unless asked for (D6 in #189): `-14` is the usual figure for
  streaming. A film that is silent, or too quiet or
  too short to have a loudness, is left as it is, with a warning. A loudness is the whole
  film's, so the mix and what `loudnorm` makes of it go through files in
  the system's temporary directory, removed when the render ends: 1.4 GB
  for each hour of film and each file, and at most three files at once.
- `--audio-gain DB` (-60 to 60) sets the soundtrack's level before the
  sounds are mixed over it: `-6` puts a song 6 dB under the cues. It
  needs `--audio`.
- Either flag sends the soundtrack through the mix (as the sounds a
  movie makes go, below), so it is limited to -1 dBFS like them. A mono
  file goes out on both sides at its own level.
- With `--json`, `"loudness"` says how loud the written film is,
  measured by ffmpeg's `ebur128` over its sound (a mono track counted
  as the same sound on both sides, as it plays): `"integrated_lufs"`,
  `"true_peak_dbtp"` and `"range_lu"`, with `"target_lufs"` (`null`
  without `--loudness`) and, when it normalized, the mix `"before"`,
  `loudnorm`'s last `"mode"` (`linear` or `dynamic`) and how many
  `"passes"`. It is `null` for a film with no sound, one written in
  place (a FIFO), or one whose measure failed (a warning says why; the
  film is written by then and stays). The lossy encoders move the peak: Fresh, asked for
  -14, measured -14.1 LUFS with a true peak of -0.9 dBTP in FFV1 (FLAC,
  lossless) and -0.1 dBTP in its MP4 (AAC).
- **The credit**: `--audio-title`, `--audio-artist`, `--audio-licence`
  and `--audio-source` say what the soundtrack is and whose; each one
  left out is taken from the file's own tag (`title`; `artist`;
  `license` or `licence`; `source`, `url` or `purl`). The film carries
  them as container metadata under `soundtrack_title`,
  `soundtrack_artist`, `soundtrack_licence` and `soundtrack_source`
  (an MP4 or a QuickTime file with `+use_metadata_tags`, without which
  its muxer drops keys of its own), with a `comment` that says the
  whole credit in one line. `render --json` has it as
  `"audio"`'s `"credit"`; `info --audio FILE` prints it (and `info
  --json` has it as `"soundtrack"`).
- **In the gallery**, a piece's soundtrack carries a licence line (D7):
  `% Audio-Licence: CC0 1.0` beside its `% Audio: FILE`, with
  `% Audio-Title:`, `% Audio-Artist:` and `% Audio-Source:` lines if it
  has them. `scripts/build_gallery.sh` passes them to the render, and
  `scripts/build_site.py` shows the credit under the film. A test
  (`every_gallery_sound_has_a_licence_line`) fails for a sound file in
  `gallery/` that no piece names, or a soundtrack with no licence line.

### Sounds a movie makes

A simulation's `step` (or a persistent movie's scene) can say `sound`
(`docs/audio.md`, "Sound out"): a ball lands, a pin is struck. Any movie
can declare `/Cues`, sounds at times known before it starts (a card
lands on a storyboard beat; `docs/audio.md`, "Cues"). `render` mixes
both into the film's sound, with no flag: an MP4, WebM, ProRes or FFV1
of a movie that sounds has a stereo track at 48 kHz (the codec as for
`--audio`). A movie that makes no sound renders exactly as before.
`--no-sounds` leaves the sounds and the cues out: the film is the one a
movie that makes none would give, with only the `--audio` soundtrack if
there is one, and a name nothing makes is then no error.

```postscript
%!PS
% A ball that thuds when it lands, panned to where it lands.
<< /Size [160 90] /Duration 3 /FPS 30 /StepRate 60 >> animation
/x 20 def /y 80 def /vx 50 def /vy 0 def
/step {
  /vy vy -900 dt mul add def
  /x x vx dt mul add def /y y vy dt mul add def
  y 6 lt vy 0 lt and {
    /y 6 def /vy vy neg 0.8 mul def
    vy 40 gt { /thud << /Gain vy 400 div 1 min /Pan x 80 sub 80 div >> sound } if
  } if
} def
/scene { 0.1 setgray 0 0 160 90 rectfill 1 setgray newpath x y 6 0 360 arc fill } def
```

```sh
psanim render bounce.ps -o bounce.mp4                          # the thuds, mixed in
psanim render bounce.ps --audio song.wav -o bounce.mp4         # over a soundtrack
psanim render bounce.ps --no-sounds -o silent.mp4              # the pictures alone
psanim voice thud --opts '{"Gain": 0.6}' -o thud.wav           # hear one voice alone
psanim render cues.ps --sounds sounds.json -o cues.mp4         # your own files (#194)
```

- **The voices, and your own files.** A sound's name is looked up first
  in the `--sounds` map, if there is one, then among the built-in voices
  (`psanim::voice`: `click`, `tick`, `thud`, `knock`, `pluck`, `chime`,
  `tone`, `glide`, `whoosh`), made with the options the step or the cue
  gave it. A step's sound that nothing makes stops the render at the
  frame that made it, a cue's before the first frame (exit 1, the
  error's kind `sound`, naming the cue), and `check` warns about either
  first (`check --sounds MAP.json` knows the map's names).
- **The sound map** (#194) is a JSON object of names, each a file's path
  or a file and a gain, 0 to 1 (1 if left out), that multiplies the
  sound's own `/Gain`:

  ```json
  { "thud": "samples/thud.wav", "c4": { "file": "piano/c4.wav", "gain": 0.8 } }
  ```

  A relative path is from the map's folder, `~/` from your home. The
  macOS host's `"sounds"` and the page's `sounds` take the same shape,
  so one map serves the film and the widget. Each file named is checked
  when the render starts (a usage error if one is not there), and the
  files the cues name are read then too (one ffmpeg cannot read is a
  usage error before the first frame). The rest, which only a step's
  `sound` may name, are probed then (for a movie with a step; a pure
  movie has none), so one ffprobe finds no audio in is a usage error
  before the first frame as well, even if no step names it; they are read
  after the last frame, so one that ffprobe passes but ffmpeg cannot
  decode still stops the render there. A file is read with ffmpeg (any format it reads): its first 10 s,
  as one channel, the mean of its channels (as the macOS host plays it),
  and placed and panned as a voice is. A file cut at 10 s fades out over
  its last 50 ms. Of the sound's options only `/Gain` and `/Pan` apply to
  a file: `/Pitch` does not retune it, so a piano is one file a note
  (`c4`, `d4`, ...). Names the map gives a voice's name (`thud`) play
  the file instead.
- **Cues play at their own time.** A cue is known before the film, so it
  plays as the frame showing its time goes up, to the sample, with no
  frame's lag (a step's sound has one: below). With `--from` and `--to`,
  the cues in the span play at their offsets in it, and one before it is
  left out (its tail too, as a step's sound before `--from` is).
- **When each plays.** A tick's sound plays one frame interval after
  the tick, and never before the frame that first shows what the tick
  did, the rule a live host follows (`docs/audio.md`, "Live"). So a sound
  is never ahead of its picture and at most a frame behind it, and
  sounds a tick apart stay a tick apart, unless one waits for its frame
  (frames faster than ticks, at a rate that does not divide into theirs,
  as 10 ticks a second filmed at 24). With the step rate equal to
  the frame rate (the default), it is on that frame exactly. A
  persistent movie's tick paints the frame at its own time, so its sound
  plays on that frame.
- **Each once.** Only a simulation or a persistent movie sounds, and
  either renders on one thread, in order, so every tick runs once and its
  sounds come with the one frame that shows it. With `--from`, the first
  frame runs the ticks before it again only to catch up; their sounds
  are marked catch-up and left out. A sound plays where it plays in the
  whole film, less the start: a part rendered alone has the same sounds
  as that part of the whole, except the tails of sounds that started
  before it.
- **Pan and level.** `/Pan` places a sound between the speakers with
  equal power (as the browser's `StereoPannerNode`): in the middle it is
  1/√2 on each side. The sounds are added over the soundtrack (the file
  lined up, padded and cut as above), and where the sum would pass −1
  dBFS a limiter turns the whole mix down, both sides alike, looking
  5 ms ahead and coming back over 50 ms; below that the mix is the
  plain sum. A sound still ringing at the end fades out over 50 ms.
- **How it is written.** The pictures are encoded as they are rendered;
  the sounds are known only once the last frame is drawn. So the mix is
  put beside the finished pictures by a second ffmpeg run that copies
  the video stream as it is, into a new file that then takes the
  target's place: the target is the film with its sound, or untouched.
  A video written in place (a FIFO, `/dev/null`) keeps no sound, with a
  warning, as does a format with none (GIF, PNG, APNG, WebP). ProRes
  takes the mix as 16-bit PCM, FFV1 as FLAC. The mix is made five and a
  half seconds at a time as that ffmpeg takes it, so its memory does not
  grow with the film (#704). Measured on an Apple silicon Mac: a render
  of one hour with six long sounds every twelve seconds had 132 MB at its
  peak, against 4.2 GB when the whole mix was held.
- With `--json` the result has `"sounds"`: `"count"` (mixed, cues
  included), `"cues"` (of them, the cues), `"names"` (how many of each),
  `"catchup"` (left out), `"dropped"` (lost: more than 4096 between two
  frames), `"mixed"` and `"rate"`. It is `null` for a movie that made
  none and has no cue in the span. With `--no-sounds` the sounds are still
  counted, and `"mixed"` is `false`. `"audio"` still describes only `--audio`.

Measured on a three-ball version of the example (60 ticks a second,
one ball sounding per render, the decoded MP4's onsets against the
times the step printed for its thuds), at 24, 30 and 60 fps: the big
and the small ball's thuds (19 a render) each started within 2.1 ms of
where the rule puts them, which is as fine as the onset finder reads
an AAC track, and so between the frame that shows the landing and the
frame after it. The middle ball's last thuds come 0.1 s apart while
its 61 Hz thud before still rings, which the finder cannot pull apart;
its first four, in silence, start where the rule puts them. The test
`render_mixes_the_sounds_a_step_makes_once_each_where_they_play` holds
the same for a click every 0.75 s, in MP4 and WebM, with `--from`, over a
soundtrack, and for a persistent movie.

### `psanim analyze`

`psanim analyze FILE` writes the sound file's audio signals, in the
names and scales of the audio contract (`docs/audio.md`), as a
`--signals` CSV: `FILE` with `.csv` for its extension unless `-o` says
(#192).

```sh
psanim analyze song.ogg -o song.csv                 # 16 bands, 100 rows a second
psanim analyze song.wav --bands 32 --rate 50        # writes song.csv
psanim render film.ps --signals song.csv --audio song.ogg -o film.mp4
psanim sheet film.ps --audio song.ogg -o sheet.png  # the analysis, found or made
```

- **What it gives.** `audio.level`, the bands `audio.band.0` ...
  `audio.band.N-1` (`--bands N`, 1 to 64, default 16), `audio.bands`
  (N, on the first row) and the event tracks `audio.onset` and
  `audio.beat`. The rows come
  `--rate` times a second (1 to 1000, default 100, the contract's), each
  from a window centred on its time; `signal` reads straight lines
  between them. The rules are the contract's reference producer's
  (`docs/audio.md`, "Bands" and "Onsets"), the ones the macOS host and the
  browser follow. It does not give the waveform banks.
- **The beat** (#193). `audio.beat` has an event on each beat of the
  music, through changes of tempo, and none where there is no clear beat;
  `/audio.beat tempo` has a movie's tempo words follow it. The command
  prints how many, the tempo and the first one's time (`68 beats at 120.0
  bpm, the first at 0.00 s`, or `no beat found`: the column is then empty,
  and pkaudio's words find their beats as they do live). The tempo is the median
  over the piece, and is found between 60 and 200 with 120 favoured, so
  slow music may be counted twice as fast and very fast music half as
  fast; how it is found and how well, in `docs/audio.md`, "Beats".
- **The end and the rests** (#738). A second line says where the sound
  ends, often before the file does, and its rests of two seconds or more
  before that (`the sound ends at 13.02 s; rests of 2 s or more: 0.00 to
  3.00 s, 5.02 to 7.50 s`; the first eight, `--json` has them all). Silence is what the
  beats take for it: every band under -60 dB. On tones and noise between
  silences, loud and near that floor, the times were within 0.03 s. They
  are not in the CSV, whose levels are 0 there. A rest within a twentieth of
  a second of two seconds may be left out: it is counted from when the
  analysis window is clear of the sound before it.
- **The file.** Its first line is a `#` line, which a `--signals` reader
  skips: the analyzer's version, the options, the SHA-256 of the sound
  file's bytes, the sample rate, channels and samples decoded, and the
  decoder. Then the columns, which a reader finds by name, in this order:
  `t`, `audio.level`, `audio.bands`, the bands, then the event tracks,
  `audio.onset!` and `audio.beat!` (a later analyzer appends more).
  Times are written to the microsecond. An event on a row's time marks
  that row; one between rows has a row of its own, its other cells
  empty. The analyzer's version goes up only when the numbers for the
  same sound and options would change, not with each release: 1 had no
  `audio.beat!`, 2 has it, so a file by version 1 is made again.
- **Decoding.** A WAV file of integer PCM (8, 16, 24 or 32 bits) or
  floats (32 or 64) is read by psanim itself, with or without ffmpeg.
  Anything else is decoded by ffmpeg, at the file's own sample rate, to
  32-bit floats on a pipe (`ffprobe` and `ffmpeg` on PATH; without them
  such a file is exit 3, as for `render`). So is a WAV file whose data
  is cut short; one written to a pipe, its data's size unknown, is read
  to its end. Several channels are analysed as one, their mean. A WAV
  file with no data, or a file with no audio, is a usage error (exit 2).
- **The same bytes.** The same file and options give the same CSV, byte
  for byte, on every run (tested; on any number of cores, as the rows are
  computed apart). A file ffmpeg decodes is only as repeatable as that
  ffmpeg's decoder.
- **How long.** A 3-minute stereo WAV at 44.1 kHz took 0.30 to 0.37 s,
  and the same as a 160 kb/s AAC M4A 0.66 to 0.69 s with ffmpeg 9.0.2's
  decoding (an Apple M4, 10 cores, release build, three and two runs).
  The beats add about 0.06 s to that WAV's length of sound (0.24 to
  0.26 s without them, 0.29 to 0.31 s with, five runs of each).
- With `--json`: `output`, `version`, `bands`, `rate`, `rows`, `onsets`,
  `beats` (how many), `bpm` and `first_beat` (null with no beat),
  `sound_end` (null in silence), `rests` (a list of `from` and `to`), `seconds`, `sample_rate`, `decoder`, `sha256` and `elapsed` (seconds).

**`--audio FILE`** on `frame`, `sheet`, `check` and `render` puts the
file's analysis among the signals, unless `--signals` already gives one
of the contract's names (then nothing is analysed). So does `info`, whose
facts are then those of the movie the others load (setup may read the
sound, for a length or a size); there an analysis that cannot be made is
a warning, not an error. The MCP tools' `audio` is this flag
(`plugin/README.md`, "Films with a soundtrack"). It reads, in order:

1. the sidecar, `FILE` with `.csv` for its extension (what `analyze`
   writes by default), if its `#` line names this analyzer's version and
   the sound's hash: the committed analysis of a piece;
2. else the analysis kept in the user's cache folder
   (`$PSANIM_CACHE_DIR`, else `~/Library/Caches/psanim` on a Mac,
   `$XDG_CACHE_HOME/psanim` or `~/.cache/psanim` elsewhere,
   `%LOCALAPPDATA%\psanim` on Windows) under the same key;
3. else it analyses the file (saying so on stderr) and keeps the result
   there. A sidecar of another version of the sound, or by an older
   analyzer, is not read, and the note says how to bring it up to date;
   one made with other `--bands` or `--rate` is read as it is.

The cache folder keeps at most 256 MiB of analyses, in `analysis/` (about
5 hours of sound at the default options): a new one that takes it over
that removes those not used for longest. An analysis that is removed is
made again when its sound is next used, so deleting `analysis/` by hand is
safe at any time, also while psanim runs.

The sound is read a part at a time, so memory grows with the analysis, not
with the sound file. With `--max-memory-mb N` (or `--untrusted`, 1 GiB) an
analysis that needs more than that is refused with an error that says so
(exit 2; `info` warns). Ten minutes of 48 kHz stereo WAV fit in 64 MiB and
an hour in 320 MiB. The movies of a render share one copy of the signals,
whatever the number of threads, and that copy comes on top: it is there
before the program starts, so it does not count as the program's memory,
and a limit that is enough on one thread is not used up by the signals on
eight. An hour's signals take 104 MB a copy (the command holds a second),
and its analysis and 120 frames of a 360x180 film together took 0.4 GB on 1
thread and on 4 (Apple M4). For a longer one, raise the limit, or run `psanim analyze FILE --rate 10` once: its smaller CSV
beside the sound is read first.

`--audio-offset S` moves the signals with the soundtrack: its first
sample, and the analysis's time 0, are at movie time `S`. (Not those of a
`--signals` file that has the sound's signals itself: its times are the
movie's, and stay.) Before the
soundtrack plays and after it ends the levels and bands read 0 (a row of
silence half a window outside the sound is added as the file is read,
not written into it). A GIF or PNG sequence has no sound, but the
analysis is still read. It is the file's own sound that is analysed:
`--audio-gain` and `--loudness` change what the film plays, not the
signals. An analysis that cannot be made stops the
command (but `info`): a usage error for the file's fault (exit 2), exit 3 for the
machine's (no ffmpeg).

### `psanim voice`

`psanim voice NAME` writes a built-in voice to a WAV file (mono, 32-bit
float, `NAME.wav` unless `-o` says), the samples `render` mixes for
`/NAME sound`: `--opts JSON` gives the options (`{"Pitch": 660, "Gain":
0.5}`, the keys of `docs/audio.md`, "Built-in voices"), `--rate R` the
sample rate (48000; 8000 to 192000). With no name it lists the voices
and their keys. A name no voice has, or an option out of range, is a
usage error (exit 2).

Video needs `ffmpeg` on PATH. Formats exercised: MP4 (H.264, yuv420p),
WebM (VP9, yuv420p), GIF, PNG sequence, and the formats below. An MP4 and
ProRes are tagged BT.709 for the colour space, the primaries and the
transfer, limited range (`ffprobe` says `bt709` for each; before #576 the
primaries and transfer said `unknown`: ffmpeg 9.0.2, where this was
measured, takes them from the frames, which carry none when made from
RGB, over its `-color_primaries` and `-color_trc`), and their pixels are
converted from RGB with the BT.709 matrix, as tagged: the filter chain
says so (#631; red is luma 63), so an ffmpeg whose own conversion would
be BT.601 does not make BT.601 pixels under a BT.709 tag. A WebM is tagged
with the same primaries and transfer, limited range, and the colour
space its pixels are made with, BT.601 (`ffprobe` says `smpte170m`; red
is luma 81, not BT.709's 63; untagged before #629). PNG frames
keep transparency, as do `webm-alpha`, `prores4444`, `ffv1`, APNG and WebP; MP4,
WebM, GIF and `prores` are flattened onto the background colour (black
when the background is transparent).

### Alpha, ProRes, APNG and WebP

A movie whose `/Background` is `/transparent` renders frames with alpha.
These formats keep it, for compositing over other footage:

| `--format` | extension | file |
|---|---|---|
| `webm-alpha` | `.webm` | VP9 with alpha (yuva420p) in a WebM; `--crf` as for WebM; `--audio` as Opus |
| `prores4444` | `.mov` | ProRes 4444 with alpha (prores_ks, yuva444p10le, 16-bit alpha) |
| `prores` | `.mov` | ProRes 422 HQ (prores_ks, yuv422p10le), opaque: flattened like MP4 |
| `ffv1` | `.mkv` | FFV1 level 3 in Matroska, lossless (bgra: the frames' own bytes, alpha included); `--audio` as FLAC |
| `apng` | `.apng` | animated PNG, lossless RGBA; plays once, or for ever for a `/Loop true` movie |
| `webp` | `.webp` | animated WebP with alpha (libwebp, lossy at quality 90); loops as APNG does |

`.mov` alone is still H.264: ProRes is asked for by name, `--format
prores -o cut.mov`. `.apng` and `.webp` name their formats. Asked of a
movie with a background colour, a format with alpha still renders, with a
note that every frame is opaque. ProRes carries sound as 16-bit PCM and
FFV1 as FLAC; APNG and WebP carry none (`--audio` is ignored, with a
warning). `--crf` does not apply to ProRes, FFV1, APNG or WebP. `.mkv`
names no format: FFV1 is asked for by name, `--format ffv1 -o cut.mkv`. VP9's alpha is a second stream that ffmpeg's own VP9 decoder
drops: decode a `webm-alpha` file with `-c:v libvpx-vp9` before `-i`
(browsers and libvpx-based players keep it). WebP needs an ffmpeg built
with libwebp (encoder `libwebp_anim`); Homebrew's is not, and the run
stops before rendering when the encoder is missing (exit 3), as it does
for every format added here. libwebp merges frames that are the same,
so a movie that never moves comes out as a still WebP.

`webm-alpha`, `prores4444`, `prores` and `apng` were run, and decoded
by ffmpeg back to the same pixels (a clear pixel clear, a half-clear one
within 8 of half, an opaque one within 8 of its colour; the test
`render_alpha_formats_keep_transparency_after_decoding`), with ffmpeg
9.0.2 and 9.1 from Homebrew on macOS, 8.0.1 from apt on Ubuntu (CI's
`test`) and gyan.dev's 9.1 essentials build on Windows. WebP was run on
Ubuntu (8.0.1) and Windows (9.1 essentials), which have libwebp, not on
macOS: `render_webp_is_an_animated_webp_with_alpha` reads the file's
RIFF chunks (alpha and animation flags, loop count, frames carrying
alpha) and fails rather than skip on Linux CI if the encoder is missing.
`ffv1` was run on macOS with ffmpeg 9.0.2: every frame decodes to the
bytes the PNG sequence of the same movie decodes to
(`render_ffv1_is_lossless`), and ProRes
and FFV1 with a soundtrack keep it in sync
(`render_audio_muxes_a_soundtrack_in_sync_with_the_frames`).
The ffmpeg arguments of MP4, WebM and GIF are unchanged (a unit test
holds the arguments the binary before these formats gave a logging
stand-in for ffmpeg).

### GIF palette and dither

A GIF has one palette of at most 256 colours for the whole film, made
from what changes between frames (ffmpeg's `palettegen=stats_mode=diff`),
and each frame is dithered onto it (`paletteuse`). Two options change
that, for a GIF only (on another format they are a usage error, exit 2):

- `--gif-colors N`: the palette's size, 2 to 256 (default 256). Fewer
  colours make coarser gradients, and with error diffusion not always a
  smaller file (`taiji` below grows): pair a small palette with `bayer`
  or `none`.
- `--gif-dither D`: `sierra2_4a` (the default), `none`, `bayer` (an
  ordered pattern; `bayer:0` to `bayer:5` sets its scale, ffmpeg's
  default 2, 0 the strongest crosshatch), `floyd_steinberg`, `sierra2`,
  `sierra3`, `burkes` or `heckbert`. Error diffusion (the default and the
  others but `bayer` and `none`) moves its noise every frame; `bayer` and
  `none` keep a still area the same from frame to frame.

With neither option the GIF is the one it has always been, byte for byte
(checked on `hello-world`, `taiji` and `orrery` against the binary before
the options). What they save depends on the film: a film whose every
pixel moves keeps most of its size. Measured with ffmpeg 9.0.2 on macOS,
480 wide at 20 fps, as the gallery renders its GIFs:

| film | default | `--gif-colors 64` | `--gif-dither none` | `--gif-colors 64 --gif-dither bayer:3` | `--gif-colors 32 --gif-dither bayer` |
|---|---|---|---|---|---|
| `orrery` | 30.4 MB | 23.1 MB | 27.1 MB | 19.2 MB | 15.9 MB |
| `taiji` | 7.3 MB | 8.6 MB | 7.2 MB | 5.4 MB | 4.5 MB |

On these two films the options took a third to a half off at most, not
a factor of ten. A gallery piece may set its own GIF's options with a
`% Gif: colors=N dither=NAME` comment (either or both), which
`scripts/build_gallery.sh` passes to its GIF render as `--gif-colors`
and `--gif-dither`; a piece without one gets the default GIF, and none
sets one yet (the published site builds no GIFs: `NOGIF=1`).

A PNG sequence is `frame_00000.png`, `frame_00001.png`,
... in the directory; a render into a directory that already holds a
longer sequence removes the old `frame_NNNNN.png` files past its own last
frame once it succeeds, so the directory holds one render's frames. Other
files there are left alone.

Every file `-o`, `--poster` and `--contact-sheet` name is written whole or
not at all: the CLI writes it under a hidden name (`.psanim-PID-N.tmp.EXT`)
in the same directory, flushes it to the disk and renames it into place
when it is complete, so a reader, or a second run writing the same name,
sees the old file or the new one, never a truncated or mixed one. A render
or write that fails removes its temporary file and leaves an existing
target as it was (each output is its own: a failed poster does not undo
the video written before it). A PNG sequence is rendered into a hidden
directory (`.psanim-PID-N.tmp`) inside its directory and moved into place
frame by frame once every frame is made, so a render that fails or is
stopped leaves the old sequence, every frame of it, as it was. The move is
not one step: a reader in the moment it takes, or a second run finishing
into the same directory at the same moment, can see frames of both runs.
That is by design, not left to do (#495): a true swap would need the
sequence in a directory of psanim's own (a rename cannot replace a
directory that holds files, and other files in this one are left alone),
or an exchanging rename that Linux and macOS each spell their own way
and Windows lacks, and it matters only to two runs rendering into one
directory at once. Its frames are not flushed to the disk one by one,
also by design: a full flush costs 4 to 50 ms a file on macOS, and a
sequence lost to a power cut is rendered again. While it renders, the new sequence sits beside the
old one, so it needs room for both. Its frames are moved into the
directory itself. An old frame that is a symlink is followed, to another
filesystem too: the new frame is first copied beside the file it leads to
(so that directory must be writable), before any frame is moved, and a
copy that fails leaves the old sequence as it was. A target, or an old
frame, that exists and is not a regular file (`/dev/null`, a FIFO) is
written in place; a symlink is followed and stays a link.
The directory must be writable (it was enough before that the file was).

Ctrl-C (or SIGTERM, SIGHUP) while `frame`, `sheet`, `render` or `catalog
--sheet` runs stops the render (at once while frames are drawn; a video
ffmpeg is still encoding is given 3 s to exit, then killed, and thrown away; after the
last frame, the decode of the soundtrack a movie's sounds are mixed over, the mix and its
limiter, and the second ffmpeg that adds the mix stop too), removes its
temporary files, stops ffmpeg and commits nothing more, then ends the process as the signal would
(a shell sees an interrupted command); a second Ctrl-C ends it at once.
Ctrl-C while a PNG sequence is being moved into place moves no further
frame (those moved stay, and the message says how many of them are
new), and on Windows a rename waiting for a file another process holds
stops waiting. On Unix, a FIFO that psanim writes in place (`frame`,
`sheet`, `--poster`, `--contact-sheet`, a frame of a PNG sequence) is
written without blocking, so Ctrl-C also stops a write that waits for
its reader to open it or to read on; the reader keeps what it was sent.
(`--json` gives the counts as the error's `partly_moved`.) A video into
a FIFO is written by ffmpeg, not by psanim, and ffmpeg waits for the
FIFO's reader: one Ctrl-C still ends the run. psanim's write of a frame
that ffmpeg does not take for 100 ms after it is ended by killing ffmpeg,
and its wait for ffmpeg to exit stops (ffmpeg is given 3 s, then killed).
Tested on Unix with ffmpeg waiting on a FIFO nobody reads, and on Unix
and Windows with a stand-in for ffmpeg that never reads its stdin
(`src/encode.rs`). Until the program has been read
(`-` reads it from stdin), Ctrl-C ends the process at once: nothing has
been written yet. A
signal the run was started with ignored (`nohup`, a background job of a
script) stays ignored. Tested on Unix with SIGINT, SIGTERM and SIGHUP,
and on Windows with Ctrl-Break sent to the render's process group
(`GenerateConsoleCtrlEvent`; a console Ctrl-C cannot be sent to one
process group alone, and the same handler takes both). A run killed outright (SIGKILL, a crash, power) can
leave its `.psanim-*` file or directory behind; the number in its name is
the process id, and it is safe to delete once that process is gone.
psanim does not sweep them itself (#495): another run's live temporary
file sits in the same directory, and telling a dead process from a live
one by its id is not safe (ids are reused). On Windows, ffmpeg runs in
a Job Object of its own, so a kill of ffmpeg (Ctrl-C, a failed frame)
also ends what it started: when the `ffmpeg` on PATH is a launcher that
runs the real one, the real one dies too and does not hold the
temporary file open. Tested on Windows with `cmd.exe` running `ping` as
the stand-in launcher and ffmpeg (`src/encode.rs`), not with a real
launcher install; when the system will not make the job, ffmpeg runs
without one and a kill reaches the launcher alone.
ffmpeg's log is `psanim-ffmpeg-PID-N.log` in the system's
temporary directory, removed when the render ends.

### LED grids at true size

The catalog's `/ledmatrix` has a raw mode for driving real LEDs: with `Raw`
the movie's canvas *is* the grid, one canvas unit an LED, plain colour, no
glow or housing. A catalog entry is a movie, so print it, set the grid and
the message with `--param`, and render at scale 1 to a directory (a PNG
sequence) or a GIF:

```sh
psanim catalog ledmatrix > strip.ps
psanim render strip.ps -o frames/ --scale 1 \
    --param Raw=1 --param Cols=65 --param Rows=5 --param Text="HELLO LED STRIP"
# wrote frames/ (png sequence, 81 frames, 65x5 ...): frames/frame_00000.png ...
psanim render strip.ps -o strip.gif --scale 1 --param Raw=1 --param Cols=65 --param Rows=5
```

Each frame is exactly 65x5 pixels holding only black and the LED colour
(`--param Colour=white`, or edit the file's default), the scroll speed is
`--param Speed=` LEDs a second (a divisor of the frame rate, `--fps`, keeps
it even), and everything the entry can show (`/Items`, `/Cell`) works the
same, set in the copy of the file. Frames are pure functions of time, so a
single one is `psanim frame strip.ps --at 1.5 --scale 1 -o f.png --param ...`.
The files were checked for size and pixel values, not against hardware.

## Safety

`--untrusted` bounds steps, time and memory and confines reads to the
built-in libraries; `--max-steps`, `--max-seconds`, `--max-memory-mb`
set the bounds one by one (the memory bound is also what an `--audio`
analysis must fit in, by itself); `--read-root DIR` allows reads under DIR
(default: the program's own directory). Programs never write files. See
[security](security.md).

## Exit status

0 success; 1 the program has an error; 2 bad usage; 3 output failed
(cannot write, ffmpeg missing or failed); 141 the reader of stdout went
away early, as in `psanim api | head`: the run stops quietly, the status
a shell gives a command killed by SIGPIPE.

## `watch`, in detail

```sh
psanim watch film.ps --open                      # and edit film.ps
psanim watch film.ps --audio song.ogg            # with the soundtrack, in step
psanim watch gallery/trailer/trailer.ps --read-root gallery --width 640
```

`watch` serves one page on `127.0.0.1` and prints its address on stdout;
`--open` opens it in the browser. The page plays the film, and when a file
it is made from is saved, shows the new version at the same moment of the
film, playing or paused as it was, at the same zoom. A film that has
become shorter goes to its last frame. Ctrl-C ends it.

- **The picture** is drawn by the engine in the command, as `render` draws
  it, and sent to the page as it is. A pure film that draws too slowly to
  play skips frames. A simulation or a persistent film cannot: it plays
  slower than its clock, sound included, and after a save it runs from its
  start to the playhead again, so keep the playhead early while you
  edit a heavy one. `--width` makes the preview smaller.
- **What is watched**: the program, the `--signals`, `--audio` and
  `--sounds` files, and every file the program names in a string
  (`(scenes/intro.ps) run`), those files' own included, whether it is
  there yet or not, in the folders it may read from. A name the program puts together as it runs is not
  seen: save the program to load the film again.
- **An error** is shown with its file, line, hint and backtrace over the
  last good picture, and goes when the file is mended. A save in several
  writes is waited for. A program that never ends is stopped by the next
  save. The warnings that cost nothing (operands left in setup, a
  redefined word, text with no glyph) and what the program
  printed are at the top right; `check` still looks for the rest.
- **The sound** is the one `render` would mix: `--audio` with
  `--audio-offset` and `--audio-gain`, and the declaration's `/Cues`
  (`--sounds`, `--no-sounds`). The picture follows its clock. A
  soundtrack always plays through the mix's limiter here, at -1 dBFS at
  most: a `render` with no sounds, `--audio-gain` or `--loudness` leaves a
  louder one as it is. It needs ffmpeg, as for `render`: without it a WAV file's film plays silent
  and the page says why, and another format is an error. A film over 20
  minutes long plays without its soundtrack and `/Cues` too.
- **What a step sounds** (`sound`) is played as the film comes to it, where
  `render` places it, in step with the soundtrack, from the built-in voices
  and the `--sounds` map (a file of the map needs ffmpeg). It plays once
  each time the film plays past it: not for a frame you drag or step to,
  and not again after a pause or a save, which cut what is ringing. A
  simulation that cannot keep up plays its sounds with its pictures, late
  as they are: none is left out, and those of frames passed over follow one
  another as in the film, about a quarter of a second late at most; at the
  film's end it waits for the last ones before it starts again. Only when
  the page was held up for half a second or more, or was out of sight, are
  the sounds it missed left out. At most 32 ring at once,
  each for as long as the film has left, as in a `render`.
  `render` turns the mix down where it would clip, and the page does not:
  many loud sounds at once may crackle here and not in the film. A name
  that nothing is called stops a `render`; here it is a warning.
- **A click first**: a browser wants one click or key in a page before it
  plays sound. The page says so when it does.
- **Keys**: space plays and pauses, the arrows step a frame (with shift, a
  second), Home and End, `m` mutes, `0` fits the picture to the window and
  `1`, `2` and `4` are 100, 200 and 400%.
- **The port** is 7726, or the first free one of the next nine, or any;
  `--port N` is that port or an error (exit 3), and `--port 0` any. A page
  left open finds `watch` again when it is started on the same port. More
  than five windows of one browser showing the page at once is more than
  the browser has connections for; tabs behind others do not count.
- It takes the size, timing, input and safety options above, but no
  stdin. Who can reach the page: [security](security.md), "The page of
  `psanim watch`".

With `--json` it writes one line at a time (Experimental: the lines may
change): `{"event": "serving", "url", "port", "file"}`, then for each
version `{"event": "loaded", "gen", "load_ms", "warnings", "movie"}` or
`{"event": "error", "ok": false, "gen", "error"}`.

From a save to the new picture in the page took a median of 0.10 to 0.15 s
on an Apple M4 (Fresh, Tesseract and Neon at 960 px, headless Chromium),
most of it to see that the file has settled. Murmuration, a
heavy simulation, took 1.5 s with the playhead at 1 s, nearly all of it to
run to the playhead.

## `check`, in detail

```
$ psanim check movie.ps
Epicycles: 1280x720 units, 22s at 30 fps = 660 frames, pure
  loaded in 12.1 ms; 16 frames sampled at 320x180
  frame    time    ms   luma  cover  motion   (motion: difference from the next frame)
      0   0.00s  11.8  0.047  0.134  0.0006
     73   2.43s   1.7  0.059  0.206  0.0046
  ...
  ok: no problems found
```

- **luma**: mean brightness, 0 to 1.
- **cover**: the fraction of pixels that differ from the frame's most
  common colour. Near 0 is a blank or flat frame (a frame filled with one
  colour has cover 0, whatever the colour).
- **motion**: the mean difference between this frame and the next, 0 to
  1. Runs of 0 are stillness; a value many times its neighbours is a cut
  or a pop.

Warnings: every frame blank; blank frames in the middle; a slow start or
early end; nothing moves (no sampled frame differs from the next, nor
from the sample before, and no pair the scan for pops looked at changes:
typing that changes in steps between samples moves); a cut (a change that fills the frame); a write
into a string made in setup; operands setup left on the stack; an event track
the movie follows that has no events (below); for a `/Loop true` movie, a join whose step
is larger than the steps beside it and than the film's other big steps; a blank
frame where a storyboard beat starts, a transition into one ends, or a
reel's clip starts; text with a character the font has
no glyph for, text cut off at an edge, and type too small to read; an
option a library word does not know (below). Under
`--all`, also every local abrupt change. Notes (not problems): opening
from or closing to the background; local abrupt changes in the default
scan; frequent small changes taken as an effect; a join excused as a beat;
code before `animation` that takes more than 50 ms.

**Timings under `cachedlayer`.** `check` runs in verify mode: every
`cachedlayer` body is drawn on every call, and compared with the kept
picture, so the ms column for a film that uses the word is uncached and
says nothing of what a render costs. Time such a film with `psanim bench`.

**A scene or step that leaves operands** fails with `stackleft`. To say
which procedure left them, the engine loads the movie a second time with
every procedure the program defined in userdict wrapped to note the
operand height at each call and return, and draws the failing frame again.
The message then names the innermost procedure that returned more than it
was called with, and the outermost one the value came back out of (`` `scene` left 1 operand on the
stack; `label` returned with 1 more operand than it was called with
(called from `drawall`) ``). PSCat reports nothing about where an operand
came from, and only calls and returns are seen, so the value left is
matched to the one returned by its place on the stack and its content: a
number, name, boolean or string by value, an array, dictionary or
procedure only by type. A value the scene pushed itself in place of an
equal one a procedure returned is taken for the procedure's. A value the
scene pushed, or one from a procedure in a dictionary, a component or
defined during the frame, is not named. The second pass runs only after
the error, so a movie that works pays nothing for it; it runs the setup
again, file reads included. A movie looks into at most four different
`stackleft`s, and the same one again (the same frame or step, message
and values, with no signal or event changed since) gets the same answer
without another pass.

**Setup that leaves operands** is a warning, not an error: they are
dropped before the first frame, so nothing drawn changes. `frame` prints it
too. The warning gives how many and the top six values, not the procedure that left them;
`count =` between the lines of setup, read with `psanim frame`, finds the
line. A `clear` or `cleartomark` anywhere discards what is there on
purpose, and is not reported.

**An option a word does not know.** A library word draws and passes over a
key of its options that it does not read, so `[1 2] << /Colour (red) >> bars`
is not red and `render` says nothing. `check` names the word, the key and the
nearest one the word takes, or all it takes; and the same for a value outside
a fixed list (`/Align /centre`). It sees the calls made in setup and in the
frames it draws. A dictionary may serve several words: a key that another
word given the same keys takes, or that the movie's own text or a file it
runs reads (`/Tint get`, `/Tint 2 copy known`, or `Tint` with the dictionary
open), is not remarked on. Which keys a word reads comes from the library's source, so a key it
knows is never reported.

**Type smaller than it was asked for.** `textflow` makes a line with a
`/Size` smaller when it is too wide for its box, or when the whole stack is
too tall. `check` has a note with the text, both sizes and which of the two it
was: "`textflow` set (label) at size 22.8, not at its /Size 40: the stack is
too tall for its box". A line without a `/Size` is fitted to the box on
purpose, and a difference under a hundredth is not seen; neither gets a note.
Lines with one text or one `/Size` share a note, which gives the smallest.

**An event track with no events.** A movie that follows one (`/audio.beat
tempo` or `/audio.beat 16 eventtime`, with `--audio` forgotten) still
renders: nothing kicks, and a cut on a missing beat is a million seconds
in. The warning names the track, says what came of it, and what to pass:
`--audio FILE`, or a `--signals` CSV with that column. It is a note when
the movie may provide for a missing track: a tempo of its own (`90 tempo
/audio.beat tempo`), or an `eventtime` whose million it replaces
(`dup 1e5 gt { pop 16 counts } if`). `check` cannot see the replacing,
only a million that reaches the declaration, the storyboard, a time
window, a `tween`, a `reel` or a component's `/At`; it tells one from a
large number of the movie's own by running the movie again with another
answer in its place. One given to `keyframes`, or compared with `now`,
gets the note.

Nothing is said of a track read only with `sinceevent` or `eventcount`, of
`pkaudio`'s own beats, or in a movie that speaks to a live host in a frame
`check` draws (`steadyfor` at the top of the scene, `stepsettled`,
`hitregion`): there the events are the host's to send. None has come when
setup runs, so a timeline built on one is still warned about. A widget that
says none of these and follows a live track with `tempo` is warned about.

**A misspelt parameter of a component.** `/Params << /Stile /finale >>`
for /Style leaves the default, so `check` has a note: "/g (the catalog's
/fireworks) was given /Stile in /Params and did not read it: did you mean
/Style?". Only for a name close to one the component read in its setup and
was not given. A name that is close to none, or that any component given
it reads by the last sampled frame, gets no note: one set of parameters
may go to several components.

**Code before `animation` runs twice.** The declaration is found by a
first pass that runs the program in a throwaway interpreter until
`animation` is called (the canvas must exist before the real pass can
start). Everything above `animation` therefore runs in both passes. That
is harmless for definitions, but a loop that builds a table is paid for
twice. When that code takes more than 50 ms (`PREAMBLE_WARN_SECONDS` in the
engine), `check` says so in a note. It is a note and not a warning because
some of that code may have to be there: whatever the declaration is
computed from, such as a `storyboard`, a component's instance
(`/c componentduration`) or a `paintplan` whose `/End` is the length. Move
the rest below `animation`. What the code prints is shown once (the first
pass's output is dropped). `info --json` and `check --json` report
`preamble_ms` and `preamble_printed` (whether anything above `animation`
printed) in `movie`.

**Abrupt change.** Two kinds. A change that fills the frame (a cut) is a
whole-frame difference many times the typical one, seen among the sampled
frames, or a tile pop over more than half the tiles. (Where one of the
pairs before and after changes at least 0.7 times as much and the other
half as much, the picture is on the move there, and the whole-frame
difference is no cut.) A cut is always a
warning, because films rarely mean one by accident. A local pop is found
tile by tile: the preview is cut into tiles about a twentieth of its width
(16 pixels at the default 320), and a pair of adjacent frames is flagged
where one tile's change is at least 0.04 and more than four times the same
tile's change in the pairs just before and after, by at least 0.04 more.
(At the default size, a white dot of 4 pixels, about 16 canvas units, on
black just reaches it.) A pop is a spike in time, so steady fast motion
(the same change every pair) and a fade (growing) are not flagged, and a
small element appearing in a busy frame is: its own tile was calm. The
report gives the frame, the number of tiles and the area they cover in
canvas units, and the `psanim sheet` command that shows it.

A local pop is a **note** by default and a **warning** under `--all`.
Films change things on purpose (a terminal clears its screen, a digit
ticks, a finale flashes), and a warning tells an author to change what is
right; the note still gives the frame and the place, so look at it with
`sheet --frame F,F+1` and decide. `--all` is the strict pass for before a
long render: every local pop becomes a warning, to be fixed or declared.

**Declaring a cut.** `/Cuts [t ...]` in the `animation` dictionary lists
the times (seconds) where the movie changes abruptly on purpose. `check`
does not report an abrupt change, of either kind, in the pair of frames
whose later frame is within a frame of one of those times, in any mode,
and a note counts how many it left out. That makes `check --all` clean for
a film whose only abrupt changes are its own cuts. Nothing else reads the
times. A storyboard cuts between two beats unless a transition is written
between them, so the start of a beat with no transition into it counts as a
declared cut too.

**Around the beat starts.** A single blank frame where one storyboard beat
ends and the next begins (the two `inbeat` bodies do not meet) falls
between the sampled frames. So `check` also renders the five frames around
each beat start (the first beat's excepted, at most 64 of them; near
either end of the checked range, the ones inside it), and warns
on a blank frame there with drawn frames on both sides, naming the frame,
the time and the beat. A dip to the background on purpose is declared with
`/Cuts [t]`. The look is bounded like the scan for pops: past about 2
seconds the remaining beats are left out and a note says how many. With
`--sweep N` there is no time limit here either, so every beat start (up to
64) is looked at on any machine; `--all` looks at every frame and skips it. The summary line says how many beat
starts were looked at; `--json` has it as `beat_scan` (`beats`, `skipped`,
`ms`, and the two below), and the beats themselves in `movie.beats`.

**Around the ends of transitions.** A transition into a beat starts where
the beat does and ends where the beat before it ends, away from any beat's
start; a `reel`'s own (`[dur /transition]` in its list) ends inside the clip
it leads into; one in the storyboard of a placed component does as the
film's own does, at that time of the component's clock. A body timed from
there (a `during` for the length of the transition, an `after` that comes a
frame late) can leave its gap on that frame, so `check` renders the five frames around the end of each transition
as well, a storyboard's, a reel's and a placed component's (at most 64 in
all; one on a beat start's frame, or on another's end, is looked at there,
and one that ends where a reel's next clip starts, at that start), and warns
in the same way, naming the beat, the clip (`/name`, or its place in the
reel) or the beat and its component the transition goes into. These looks
share the beat starts' 2 seconds and go last: one is left out when the time
left is needed for the beat starts still to come, and a note says how many
were. The summary line counts them, and `beat_scan` has
them as `transition_ends` and `ends_skipped`. A reel's and a component's are
learnt from the frames, as a reel's clip starts are (next), so a movie with
history misses one before the first sampled frame that draws the reel or
the component, and a note says so. A component's are found once two of the
frames drawn show it, with its clock at the movie's pace. So one on screen
for less than the distance between two samples can be missed (`--count N`
takes more of them), and one placed with a `/Speed` other than 1 always is.
The starts of a component's beats that have no transition are not looked at.
Use `--all` for those. A gap of one or two frames is found; a longer one
needs `--all`.

**Around the reel clip starts.** A `reel`'s clips meet in the same way, and
a clip whose procedure draws nothing for its first frame or two leaves a
gap there. A reel is played by the frames, not declared, so `check` learns
where its clips start from the frames it renders: each frame that draws a
reel reports where each of its clips after the first starts (where a
transition into it begins), in the movie's time, once two different frames
have drawn it with its clock at the same offset from the movie's. `check` then renders the
five frames around each of those (at most 64; one on a beat start's frame
is looked at there, and a blank frame the looks around a beat start and a
clip start near it both find is reported once, for the beat) and warns as
for a beat start, naming the time the clip starts. The reel's clock is taken to run at the movie's
pace, which holds in a scope that only shifts the clock (`during`,
`delayed`, `inbeat` were tried). Where a reel's clock drifts from the
movie's (a component held with `/After /hold`, `timescaled`, `reversed`,
the backward half of `pingpong`), the frames drawn then are ignored; the
part of its run at the movie's pace still counts. The window brackets
a gap of one or two frames; a longer one needs `--all`. A pure movie finds
every clip start of a reel from the first sampled frame that draws it; a movie with
history cannot go back, so a clip start before that frame is left out and
a note says so. The look has its own 2 s limit like the beats', and none
under `--sweep N`. `--json` has it as `reel_scan` (`clip_starts`, the
clip starts in the checked range after its first frame that are not on a
beat start's frame; `looked_at`; `ms`); `--all` looks at every frame and skips it.

**Sync.** `check --sync NAME` says how far the picture's changes are from
the events of a track (names as for `sheet --events`), in a pass of its
own that changes nothing else in the report:

```sh
psanim check film.ps --audio song.ogg --sync audio.beat
```

```
  sync with audio.beat: 15 of 15 events looked at; where the picture changes most near each
       0.500s  frame    15  3 frames (0.10 s) late
       1.000s  frame    30  3 frames (0.10 s) late
  ...
    typically 3 frames (0.10 s) late
```

It compares each frame near an event with the one before it, over the whole
frame. The nearest peak of that change, at least half way up from the usual
change there to the largest, is the picture's answer to the event. It is
counted in frames from the first frame that can show the event: a cut on it
is `on it`. The text lists the first and the last twelve events looked at
and says how many are between them. The search goes half way to the event on either side, and no
further than half a second. At most 64 events are looked at, spread over
the range; `--all` takes every one. A range picks the events reported and
changes no answer: the change may be outside it. Slow frames end the look
after about 20 seconds, and a note says how many events were left out;
`--all` and `--sweep N` have no such limit.

The typical offset is the one most events share. Past the tolerance (a
fifteenth of a second, at least one frame; `--sync-frames N` sets it) it is
a warning. Single events that are off are a warning for `/Cues` and tracks
of your own, and a note for `audio.beat` and `audio.onset`, since no film
answers every beat.

**It is a measurement, not a verdict.** An entrance timed to settle on the
beat moves most before it, and one that eases in from the beat moves most
after it. A small change is lost in a large one. The beats are found by
analysis: a fast song can be read at half its tempo and a slow one at twice
it (`docs/audio.md`, "Beats"), and they can be the off-beats. Look at the
sheet the message names before changing anything.

`--json` has `sync` only when it was asked for: `name`,
`tolerance_frames`, `events` (in the range), `looked_at`, `skipped` (the
time was up), `typical_frames` and `typical_seconds` (null when no offset
is shared; above 0 is late), and `looks`, one for each event looked at: `t`, `frame`, `offset_frames` and
`offset_seconds` (null when no change stands out) and `change`. Events that
fall on one frame count as one, and one on the film's first frame, which has
none before it to compare, is not counted.

**Text.** `check` records the text each sampled frame draws (PSCat's
record of what `show` painted: the string, its font, its em and its box)
and reports three things, each with the frame and the time:

- a character the font has no glyph for. A byte above 127 in a font that
  reads bytes means what the font's encoding says: in StandardEncoding
  `\351` is Ø and `\357` is nothing at all. The blank is reported; UTF-8
  shown in such a font is reported once, by the warning that says so, with
  the first sampled frame that drew it.
- text that runs past an edge of the canvas by more than a quarter of its
  em and holds there (the same string, font and box in the frame after),
  with most of its box on the canvas, and whose marks reach that edge: one
  of the lines of pixels along the edge, a quarter of the em deep (three
  at least), holds more than one colour across the box. Text sliding in or
  out, text parked off the canvas, and a string larger than the canvas are
  not reported, nor text a clip or a window inside the canvas cuts before
  the edge (an odometer's rolling digits, whose neighbours above and below
  are clipped to the wheel's window). Each line is judged alone, so a rule
  along the edge is not taken for ink. A string whose part past the edge
  starts after a run of spaces wider than that strip is missed.
  Text a camera move or a strip running off the edge crops on purpose is
  declared with `/Bleed [t0 t1 ...]` in `animation`, spans of seconds:
  not reported in them.
- type too small to read, held still: an em under 1.2% of the canvas's
  shorter side (8.6 units at 1280x720, a capital about 6 pixels tall at
  the movie's own size; 13 at 1920x1080). That is a floor for type nobody
  can read; a label reads well from 3% of the shorter side. It is a
  fraction of the canvas, not a number of pixels, because a widget's small
  canvas is drawn at its host's scale (twice on a Retina screen). Type
  meant as texture, a miniature or a drawn device's labels, is declared
  with `/TypeFloor size` in `animation`: the smallest em the movie means
  to draw, in canvas units, which replaces the floor (type under it still
  warns). Where only part of the film draws it, declare spans instead:
  `/TypeFloor [t0 t1 size ...]`, seconds then the size, three numbers a
  span (`/TypeFloor [ /printer beatspan 6 ]` for a beat). The floor in
  a span is its size (the smallest, where spans overlap); outside every
  span it is the canvas's own.

The place and size checks judge only text that shows: the part of its box
on the canvas must hold more than one colour in the frame, so text clipped
away, faded out or covered is left alone.

The box is the glyphs' advances by the face's ascent and descent, not their
ink, in the coordinates the text was drawn in: the clip is not applied
(PSCat 0.8.0 does not know it). Text a motion (pkmotion) draws is judged
where the motion places it: the upright box around its box moved by every
motion that placed it (nested motions composed, so a turn undone by an
outer one leaves the box as it was), its em scaled with it. Text projected `onplane` is drawn as outlines and not
judged. A stateful
or persistent movie's text is what the frame and the ticks run to reach it
drew.

**Two texts that show through each other** (#745) get a note: two headings
that cross-fade in one place for half a second, a label left under another.
It names both strings, the frames and times, and the `psanim sheet` command
that shows them. The boxes of the frames `check` draws (all of them, not
only the samples) say which strings lie over each other. A box does not say
whether its text can be seen, so a second copy of the movie draws such a
frame again, 480 pixels wide, with one string left out, then the other, then
both: what changes is each one's ink, however it is faded, covered, clipped
or moved. A pair is noted when, for 0.17 s on end (and three frames at
least), each ink differs from what is behind it by a quarter of full scale
or more, the weaker is at least 0.4 of the stronger, enough of each is in
sight where they meet (ink in 0.6 of the rows its lower-case letters fill
and in 0.4 of the columns, so not a text a plate hides but for its feet),
and glyphs of the two cross. That time is looked at frame by frame; how far
the overlap goes on after it is found by steps. A straight cross-fade of 0.5 s is over that and one of 0.3 s is under.

The default check finds these too, not only `--all`: from a frame that drew
both strings it looks further, to where one takes over from the other. It
takes half a second at most, out of what the scan for pops left of its 4 s
(with `--all`, 4 s of its own; with `--sweep N`, no limit), and looks at 12
pairs at most, those in the fewest frames first; where that is not all of
them, `--all` may find more. A movie with no strings over each other pays
nothing. `--json` has `overlap_scan`: the
pairs found, how many were looked at, and the milliseconds.

It rather misses a case than is wrong. Not noted: one string drawn twice or
in parts (a shadow, an outline, a glow), a string that changes a few
characters in place (a clock), strings of fewer than three letters or digits
(type set a glyph at a time), a text 2.5 times the other's size, text drawn
as outlines (`onplane`, `charpath`) or by `kshow`, a movie with a `step` or
`/Persist`, and an overlap in a stretch none of the frames drawn come near.

Four more rules keep intended motion out of the report. A spike with
another spike within three tiles in the pair before or after is motion
(a wipe, or a fast edge crossing the frame, changes each tile for one pair
only, tile after tile). Text on its way is motion too: a large line that
rises out of a mask (`/mask-up`) uncovers an accent, or the foot of a
letter, in one pair of frames, and that tile alone spikes. `check` knows
where each frame drew each string, so it looks for the pixels that changed
where the string went; if they are there, the string moved. A string that
appears whole, or jumps and rests, is still reported, as is anything that
changes beside it. This is asked of text only: a picture or a shape that
comes out of a mask can still be reported, and so can an accent that stands
clear of its letter and comes out whole in one frame. Small changes (at most 8 tiles) that recur within a
tile of each other (a counter, typed letters, lights coming on one by one)
are one note naming the area and the frames. And more than one pair in
twenty popping is a style (sparkle, particles): one note. A persistent
movie is a painting that accumulates marks, so small local changes are its
substance: one note says how many.

**The loop's join** is the step from the last frame to the first. A film
that steps on a beat has a join like every bar's downbeat, bigger than the
frames beside it and not wrong. So a join larger than the steps beside it
is a warning only if it is also larger than 1.25 times the 95th percentile
of the steps the scan measured (when it measured at least 20); one like
the film's other big steps is a note. A disc that does not come back to
its start in a film that otherwise moves evenly is still a warning.

What is scanned. Judging a pair needs the pairs either side, so frames are
rendered in runs. In a pure movie, besides the sampled frames and the one
after each, `check` scans runs of 24 consecutive frames spread evenly over
the movie, in an order that is a fixed function of the movie. How many runs
is set by what a frame costs: as many (up to 8, about 230 frames) as fit in
about 3 seconds, measured on the sampled frames. So the scan adds at most
about 3 s however slow the frames are; the cost is that a movie with slow
frames is looked at more thinly (35 ms a frame: 2 runs, about 50 pairs;
over about 100 ms: none beyond the sampled frames, and a note says so).
How many runs that is depends on the machine's speed, so when it is fewer
than 8 a note names the number: `--sweep N` scans exactly N runs, with no
time limit, and looks around every storyboard beat start and transition
end ("Around the beat starts", above), so it gives the same pairs and the same findings on
any machine (`--json` has it as `pop_scan.stretches`, with `sized_by`
"time", "flag" or "all"). The summary line says how many of the frame pairs were
covered. `--all` covers every one: use it before a long render. If a
default run is still going after 4 seconds, the scan stops there and a
note says so. A movie with
state (stateful or persistent) is scanned only in a run of six frames
around each sampled frame, because reaching a frame costs every tick before
it.

**A string written in a frame.** After setup, `check` fingerprints every
string reachable from `userdict` (strings in the dictionaries and arrays
it holds too), and again after the sampled frames, once the interpreter
has been rolled back. PostScript's `restore` does not roll back the
contents of a string, so a string that differs was written by a scene and
leaks into every later frame. The warning names it (`buf`, `table/name`,
`rows[3]`) and gives the fix, copying the string inside the scene
(`/buf buf dup length string copy def`). Only pure movies are checked:
stateful and persistent ones keep state on purpose. A literal string in a
procedure body is not looked at.

**A key that stops a motion dead (#227).** `check` judges every
`keyframes` and `keyat` track the frames it renders evaluate. The speed
into a key comes from the arriving easing and the speed out from the
leaving one; each easing's ends are measured (a slope under 0.2 is at
rest, 0.5 or more is moving; no easing is linear, `/hold` is skipped). A
key is a warning when the motion goes on through it the same way (the
two segments' changes point the same way; numbers, points, boxes), it is
reached moving and left at rest (`/quad-in` into `/sine-inout`), and the
arriving speed is at least a quarter of the leaving segment's average,
so the stop can be seen. A turn back, an arrival at rest (a pause, or a
snap away with `/back-out`) and a `/bounce-` landing are not reported.
The warning gives the track as written (frames run no source lines), the
key, both easings and the movie time nearest the key; each track once,
by its times and easings, five at most. A stop that is meant, or that
cannot be seen (an amplitude, a level), is marked `/stop` after the
key's value or easing: `[0 0  1 100 /quad-in /stop  2 200 /sine-inout]`.
It changes nothing drawn. A track only frames outside the sample reach
needs `--all`.
