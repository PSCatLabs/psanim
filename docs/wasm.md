# psanim in the browser

Status: **working and exercised**. The engine compiles to
`wasm32-unknown-unknown` and renders movies in a page, with the same code
as the native build. The engine was run in Node 24; the player in Chrome,
Safari 27.2, Firefox 162 and Playwright's WebKit build, and in Playwright's
Firefox on CI's Linux runner, in a trial only (see "What was run for the player in a Worker", below). `scripts/browser_smoke.mjs` runs the
player's checks in a browser. Its API, here and in the npm package, is
**Experimental** ([STABILITY.md](STABILITY.md)): a release may change it
until a release lists it as Stable.

## Build

```sh
rustup target add wasm32-unknown-unknown     # once
scripts/build_wasm.sh                        # writes web/psanim.wasm, its notices in web/third-party/
```

No wasm-bindgen, wasm-pack or bundler: `crates/psanim-wasm` exports a
small C ABI and the module has **no imports**, so it instantiates with
`WebAssembly.instantiate(bytes, {})`. Size: about 17.9 MB, 7.5 MB gzipped.
Measured at `577a137` (26 December 2026) with Rust 1.100.1 on macOS
(aarch64), all twelve pk libraries and the catalog compiled in:
`scripts/build_wasm.sh` wrote 17,862,912 bytes, 7,547,707 by `gzip -9`.
At `511e12d` (10 December) it was 17,440,407 and 7,417,587, and
`scripts/wasm_smoke.mjs` read 7.50 MB gzipped by Node 24's zlib. The
`wasm-smoke` job, on Linux with the same Rust and Node 24, built 17,439,574
bytes at `c9c8b1e` (7.50 MB by Node's zlib). Most of it is PSCat's embedded
fonts and libraries. The pk libraries are a small part: their sources are
229 KB (64 KB by `gzip -9`), and the same module built with every
`crates/psanim/lib/*.ps` emptied is 17,211,735 bytes (7,354,435 by
`gzip -9`), so they cost 0.23 MB (63 KB by `gzip -9`). Before them, the
0.2.0 release's module (in `psanim-web-0.2.0.zip`, nine libraries) is
16,250,403 bytes, 7,042,942 by `gzip -9`, measured from the release asset;
what else grew since (pkaudio, pkphysics, pkpachinko, the visualizers, a
PSCat version) was not separated. That growth went unnoticed,
so `scripts/wasm_smoke.mjs` now prints the size on every run and fails past
a budget of 20.0 MB (8.7 MB gzipped), and when this page,
`docs/widgets-guide/web.md` or `npm/README.md` gives a size more than 0.5 MB
(0.3 MB gzipped) from what was built. The budget is only a guard against a
sudden jump: raise it when features need the room. The sizes in the three
pages are what makes slow growth noticed: update them together.

The module uses WebAssembly's 128-bit SIMD (`-C target-feature=+simd128`
in `scripts/build_wasm.sh`, #465), which tiny-skia's pipelines use: about
a tenth off a pachinko frame, the pixels the same byte for byte as without
([benchmarks.md](benchmarks.md), "Where the frame goes, SIMD, the tray,
and the target"). A browser without wasm SIMD cannot compile the module
at all. With it, `scripts/browser_smoke.mjs` passed in Playwright's
Chromium 159 and WebKit 27.2 (#465), and on 10 December 2026 in Safari 27.2
and Firefox 162.0 with the module built at `10327fa`, after #465 (below).
Of the sizes above, only that of 26 December is of the module with it.
At `511e12d`, on the same Mac, `scripts/build_wasm.sh` with it wrote
17,324,563 bytes (7,382,640 by `gzip -9`, 7.47 MB by Node's zlib),
0.12 MB less.

## The pk libraries in the browser

`/pkmotion use` and the rest need no file: the libraries are compiled into
the module, and the browser engine has no file system to find them in.
`scripts/wasm_smoke.mjs` (the `wasm-smoke` job in CI) runs a movie from
each of these and checks a picture or a value, not that the call returned:

| Library | What the smoke test checks |
|---|---|
| pkdiagram (with pkstage, pkmotion, pktype's faces and kinetic type, the explainer from `skills/psanim/references/explain.md`) | the film fills with ink as boxes, edges and notes arrive (at 0 s, 3 s and 7.5 s); a frame is a function of its time; seeking back draws the early film again |
| pkmotion | `/pop` is absent before its time, partly drawn at 1.1 s and whole after it |
| pktype | `typingplan` and `typedat` type `git push origin main`, slip and backspace included, as the native engine does at seven times |
| pkaudio | from a recorded pulse every half second, `audiobeats` reads 11 and `audiotempo` rounds to 120 bpm at 6 s, as the native engine reads them (11 and 119.98) from the same readings in a `--signals` CSV; silence reads as quiet |
| pkphysics | the step prints the native engine's bits (the golden file in `crates/psanim/tests/physics/`) |

Those checks are in Node, as the rest of the smoke test. The playground
(`site/playground.html`, built by `scripts/build_site.py`) offers five movies from the
library chapters (pkdiagram and pkcode from the explainers' chapter, then pktype,
pkmotion and pkphysics), taken from the chapters' own text so they are the ones the
test suite runs. Two CI checks keep them working (#457), because only the Pages build
runs `build_site.py`: `scripts/playground_check.py` (job `test`) finds each in its
chapter, checks its title is not another example's and runs it with `psanim check`,
and the `wasm-smoke` job builds the playground page alone (`scripts/playground_check.py
--site DIR`) and opens it in Playwright's headless Chromium
(`node scripts/browser_smoke.mjs --playground DIR chromium`): each
example, opened at `playground.html#<its title>`, loads in the wasm engine in a Worker,
draws a frame half way through that is not one colour, and leaves no error in the page,
its console or its requests. The same job runs the playground in Playwright's WebKit too
(`--playground-only webkit`; there only, a frame it cannot read back is "NOT VERIFIED"
rather than failed, which no CI run has needed so far), and the page checks below, timed
ones included, in Chromium (#462: in 30 runs on the Linux runner the slow frame stopped
after 301 to 304 ms and the longest animation-frame gap was 17 ms, far inside the checks'
limits). Not Firefox: see below.

## From npm

The engine, `<psanim-player>`, `<psanim-widget>`, the Worker they render
in and TypeScript declarations are one npm package, `psanim` (#205),
whose version is psanim's own:

```sh
npm install psanim
```

A catalog clock on a page, with a bundler (Vite 8 and webpack 5 were tried,
a production build and Vite's dev server):

```js
import "psanim/widget";
```

```html
<psanim-widget entry="clock-digital" params='{"Signal": "clock"}'></psanim-widget>
```

or without one, from where the package is served:

```html
<script type="module" src="/node_modules/psanim/widget.js"></script>
<psanim-widget entry="clock-digital" params='{"Signal": "clock"}'></psanim-widget>
```

| Import | |
|---|---|
| `psanim/widget`, `psanim/player` | register `<psanim-widget>`, `<psanim-player>` |
| `psanim` | `loadEngine()`, `PsAnim`, `PsAnimError`: the engine for your own code |
| `psanim/psanim.wasm` | the module, a file |

`loadEngine()` fetches `psanim.wasm` beside the module in a browser, and
reads it from the package in Node, where the engine renders headlessly
(`engine.render(t).data` is the frame's RGBA bytes; tried on Node 24, in
`scripts/npm_smoke.mjs`); the elements need a DOM. The files are flat in
the package, so the elements find `psanim.wasm` and their Worker by
relative URL, as in the rest of this page. From a CDN that serves npm
files (unpkg, jsDelivr) a `<script type="module">` pointing at the
package's `widget.js` loads the elements; a page cannot start a Worker from
another origin, so there they render on the page's own thread
(`widget.thread` is `"main"`, shown working from a second origin on
localhost, not from a real CDN, which could not be tried before the first
publish). Host the files on the page's own origin for the Worker. The
package's README is `npm/README.md`; `scripts/build_npm.sh` builds it
and `docs/RELEASING.md` says how it is published.

## Use

```html
<script type="module" src="player.js"></script>
<psanim-player src="movie.ps" autoplay loop></psanim-player>
```

`<psanim-player>` (`web/player.js`) gives play, pause, a scrubber and an
error panel showing the engine's own message. Serve `psanim.js`,
`drivers.js`, `widget-core.js`, `widget-worker.js` and `psanim.wasm`
beside `player.js`: a page with only `player.js` and `psanim.js` does not
load. A player with `sound` or `audio` also needs `sound-out.js` and
`audio-context.js`, and saving a video (below) `export.js`,
`export-worker.js` and `mux.js`.

The player renders in a Worker of its own where the browser has
`OffscreenCanvas` and module Workers, so a heavy frame does not hold up
the page: the scrubber and the clock run on, one frame is drawn at a
time, and the next one drawn is the newest time asked for (a slow movie
drops frames). Opening the movie or drawing one frame may take
`timeout` milliseconds (5000 unless set); past that the player
terminates the Worker, pauses and shows the error, and a seek, play or
new program starts another. `thread="main"` keeps the engine on the
page's thread, as where Workers are missing; there only the step budget
(50 M steps) stops a frame. `player.thread` says which it got.

| Attribute | |
|---|---|
| `src` | URL of the program (or set `player.source`) |
| `autoplay`, `loop` | |
| `scale` | pixels per canvas unit (default: fit the element's width) |
| `wasm` | URL of `psanim.wasm` (default: beside `player.js`) |
| `thread` | `worker` (default) or `main` |
| `timeout` | milliseconds for an open or a frame in a Worker (default 5000) |
| `alt` | what a screen reader reads for the picture (default: the movie's `/Title`); `alt=""` marks it decorative |
| `audio` | URL of the film's soundtrack, whose clock drives the film (below) |
| `signals` | URL of a signals CSV, the movie's signals and events (below) |
| `sound` | play the movie's `/Cues` with Web Audio (on with `audio` too) |
| `sounds` | URL of a sound map for the cues, as `<psanim-widget>`'s |

| Event | `detail` |
|---|---|
| `psanim-load` | the movie's metadata |
| `psanim-error` | the structured error; `printed` holds what the program printed before it failed |
| `psanim-print` | `{ text, phase, time }`: what the program printed; `phase` is `"setup"` for the open (the code before `animation` and the setup), else `"frame"` with the movie time |

`player.draw()` and `player.seek(t)` return a promise of whether the
frame drew. `<psanim-widget>` dispatches the same three events.

### A soundtrack

```html
<psanim-player src="film.ps" audio="song.ogg" signals="song.csv" sounds="sounds.json" loop></psanim-player>
```

With `audio` the soundtrack's clock is the film's (#197): the player
plays the file in an `<audio>` element of its own (`player.audioElement`,
not in the page) and draws the frame at its `currentTime`, so a sound
that stops to load, or plays faster, takes the picture with it. Play,
pause, a seek, the scrubber and a loop's return move both; past the
sound's end (a sound shorter than the film) the frame clock carries the
film on, silent, and a loop starts the sound again. There is no autoplay
with a soundtrack: `autoplay` is passed over, and the play button starts
both, as the browsers' autoplay rule wants. The file is what the
browser's `<audio>` plays; the checks below ran a 16-bit WAV, and those
of #731 an M4A and MP3s too, in Chromium and WebKit. This `audio` is a
soundtrack, not `<psanim-widget>`'s `audio`, which listens to a sound for
the audio contract's signals: here the movie hears its soundtrack through
`signals`.

`signals` names a signals CSV, the format `psanim render --signals`
reads and `psanim analyze` (#192) writes (`docs/audio.md`), so a film reads the
same `audio.level`, bands and `audio.beat` events in the page as in a
render. The movie opens once the file is fetched (its setup may read
them), and again when the attribute changes; one that cannot be fetched
or read is the player's error. Signals the player sets itself (the
pointer, the clock) keep their own names. The engine takes the file as
text: `engine.open(source, { signals: csvText })`, below
(`pa_load_signals` in the module).

The movie's `/Cues` (`docs/audio.md`, "Cues") play with `sound`,
or with `audio`: each with Web Audio at its own time against the film's
clock, again at each loop, from the built-in voices or the files of a
`sounds` map (the shape `psanim render --sounds` takes), as in
`<psanim-widget sound>`. Paused or scrubbing, no cue plays.
`player.soundStats` counts what they did. The movie's other sounds (a
simulation's `sound`) are the widget's: the player does not play them.

`player.exportVideo()` ("Saving a video", below) saves the film with the
soundtrack, the signals and the cues' files (#722).

`web/test/player-audio.html` is a page to see and hear it: a click track,
its signals and a cue's file, all made in the page, a picture that
flashes on each click, and two cues each loop, a built-in chime and a
file from the `sounds` map. `scripts/browser_smoke.mjs` drives it on the
page's thread and in a Worker, with a trusted click on play: `autoplay`
waits for the button; after it the film's time and the sound's
`currentTime`, read together every 40 ms, stay within 0.06 s, and the
frame drawn (its bar, read off the canvas) within 0.15 s of the sound,
through a scrub to the middle, a play from there and two loops; both cues
play each loop and none is dropped; the signals reach the frames; the
film follows the sound at double speed and holds when the sound element
is paused under it. On 19 December 2026 it passed in Playwright 1.65.2's
headless Chromium 159 and WebKit 27.2 on a Mac. The frame drawn trailed
the sound by about 2 ms on the page's thread and 31 ms in a Worker
(Chromium; in WebKit only on the page's thread, since it gives the page
no pixels of a Worker's canvas), and Playwright's WebKit played on at
its own rate whatever `playbackRate` said. CI runs it in Chromium (its
WebKit step runs the playground and the exports); it was not run in
Firefox or Safari. Headless browsers play nothing aloud, so whether the picture and
the sound are together to the ear is a person's check, not yet made.

**A soundtrack that stopped for good at a loop** (#729). In WebKit, an
`<audio>` moved back to its start at its end, before the browser had told
that end (`ended`), took the end for one at the new place: it said it was
0.0003 s long and stopped, and the film went on in silence. So at a loop
the player now waits for the end to be told, the film holding its last
frame for those few milliseconds (100 at most), and both start together,
the next round's cues with them. A
page that moves `player.audioElement` itself can still set it off: the
player sees that the length is shorter than what has been played, loads the
file again, and the sound joins the film where it is; the film goes on
meanwhile. On 24 December 2026, in Playwright's headless WebKit 27.2 on a
Mac, alternated runs of `web/test/player-audio.html` for 12 s went silent
for good in 14 of 60 before this and in none of 60 with it, nor in 12 of a
minute (648 loops in all; the reload was needed at 3 of them); a stall set
off on purpose was over in 66 to 89 ms, 8 times of 8. Not run in Safari
itself.

**In a tab that is not seen** (#872) the soundtrack plays on, as a
`<video>`'s does, and stops at the film's end or goes round with a film
that loops. Browsers give such a page no animation frames, so the player
goes by the sound's own events there (`timeupdate`): a song longer than the
film may be heard a moment past its end, and where the song is shorter than
a film that loops, the next round waits for a timer, which browsers slow
down in such a page. Nothing is drawn and no cue plays meanwhile; seen
again, the film goes on where the sound is. `scripts/browser_smoke.mjs`
checks it with a page made to look hidden (no frames, timers once a
second), since a headless browser hides none. On 28 December 2026 it
passed in Playwright's headless Chromium 159 and WebKit 27.2 on a Mac, ten
times each: the sound was heard to 2.25 s at most with a 2 s film, and film
and sound were within 16 ms after the return. Not run with a really hidden tab, nor in
Safari or Firefox.

## Saving a video

`player.exportVideo()` renders the movie to a video file in the page,
with the browser's WebCodecs encoders (#7): no CLI, no ffmpeg. The
playground's **Save video** button calls it.

```js
const formats = await customElements.get("psanim-player").exportFormats(); // ["mp4", "webm"]
const { blob, audio } = await player.exportVideo({
  format: "mp4",                                   // or "webm"; default: the first of exportFormats()
  onProgress: (done, total) => (bar.value = done / total),
});
```

It renders what `psanim render` renders, not what the player showed:
every frame `k` at `k / fps`, in order, on a fresh engine at the movie's
own size (scale 1) and rate, in a Worker of its own
(with `thread="main"`, or without Workers, on the page's thread), so the
player plays on and no `timeout` applies. The frames are flattened onto
the movie's `/Background`, padded by a pixel to even sizes as `render`
pads them, and converted here to YUV 4:2:0, BT.709, limited range, which
is what the file is tagged (primaries, transfer and matrix: an MP4's
`colr` box, a WebM's `Colour`).

| `format` | Video | Sound | `render`'s |
|---|---|---|---|
| `mp4` | H.264 (High) | AAC-LC, 192 kb/s | H.264, AAC 192 kb/s; BT.709 tags |
| `webm` | VP9 (profile 0) | Opus, 128 kb/s | VP9, Opus 128 kb/s; matrix tagged smpte170m, as libvpx converts |

The sound is `render`'s mix (`docs/cli.md`, "Sounds a movie makes"),
ported step for step from `crates/psanim-cli/src/mix.rs` into
`web/export.js` (its Node tests follow mix.rs's), and as there made five
and a half seconds at a time, each part once the browser's encoder has
taken most of the one before (#803): the sounds a step makes,
each one frame after its tick and never before the frame that shows it
(catch-up ticks left out), and the `/Cues` in the film's span at their own
times, made by the built-in voices (`engine.voice`, the native samples),
panned, summed, faded at the end and limited to -1 dBFS, in stereo at
48 kHz. A movie that makes no sound gets no audio track; `sound: false`
leaves the movie's own sounds out (`render --no-sounds`). Where the browser cannot encode the format's sound
(`AudioEncoder` missing or refusing the codec, or for AAC an encoder
whose priming cannot be measured, below) the file has none, and the
result's `audio` is `null`.

**With a player's `audio`, `signals` and `sounds`** (#722) the file is the
film the page shows, as `render --audio FILE --signals CSV --sounds MAP`
makes it:

- The export takes what the player has when it is called and leaves the
  player as it is: it may play on, or go on to another film. A `signals` or
  `sounds` file still being fetched is waited for; replaced before it is
  here, the export is an error, not a mixture. The sound files are fetched
  again for it, so keep an object URL (`URL.createObjectURL`) until the
  export's promise settles. It covers the whole film once from its start,
  wherever the player is.
- The soundtrack's first sample is at the film's start. Longer than the
  film, it is cut at the end with a 50 ms fade; shorter, silence follows.
  The cues and a step's sounds are added over it and the sum limited to -1
  dBFS; with none, it goes in as it is. A mono file sounds on both sides at
  its own level; one of four or six channels is mixed down as Web Audio
  does it (a 5.1 file's low-frequency channel is left out), and any other
  number is an error.
- The page decodes the files (`decodeAudioData`, at 48 kHz: a Worker cannot),
  so the soundtrack is whatever the browser decodes, held in memory whole
  while the export runs.
- A soundtrack that cannot be fetched or decoded, or a `signals` file that
  cannot be read, is an error before the first frame, never a silent film.
  A file on **another origin** needs CORS headers that let the page read
  it, though an `<audio>` plays it without them; the error says so. To
  save such a film without its soundtrack, take the `audio` attribute
  off. A `sounds` file that cannot be read is an error if the movie plays it.
- A cue whose name is neither in `sounds` nor a built-in voice is an error
  before the first frame, as in `render` (#729). A simulation's `sound` is
  known only when its step runs, so a wrong name there stops the export at
  that frame, with nothing saved. It is an error also where the browser
  could not encode the sound; `sound: false` saves the film without its own
  sounds.
- An MP3's sound starts where `render` has it, by the encoder's tag in the
  file (LAME's and ffmpeg's write one). An MP3 **without** that tag does not say how much
  silence its encoder put before the sound: Chromium leaves it all in, as
  `render` does (25 ms at 44.1 kHz), and WebKit on a Mac 12 ms less of it. For sound
  on the frame, use a WAV, M4A or Ogg, or an MP3 with the tag.
- Where the browser cannot encode the format's sound the file has no
  soundtrack: `audio` is `null`, as above, and the console says so. The
  default format is one that carries sound where there is one.
- `sound: false` leaves out the movie's own sounds, not the soundtrack.

What differs from the page: the soundtrack is at its own level and speed,
whatever `player.audioElement`'s `volume`, `muted` or `playbackRate` are, and
the cues at theirs, where the page plays them at 0.6 of it (so they are
louder against the soundtrack in the file, as in `render`'s); a cue's file
is mixed to mono and its first 10 s used, as by `render`; a simulation's
`sound`s are in the file, which the player does not play; and the clock and
pointer signals the player sets are the viewer's, so they are not set. From
`render`: the soundtrack starts at the film's start (no `--audio-offset`),
with no `--audio-gain`, `--loudness` or credit; the sound is always stereo.

The result is `{ blob, format, width, height, fps, frames, duration,
video, audio, sounds }`, `sounds` being how many sounds the movie made (in
the file unless `audio` is `null`). `signal` (an `AbortSignal`) stops it. WebCodecs needs a secure context (https, or
`localhost`); elsewhere `exportFormats()` is `[]` and `exportVideo` throws.

`exportFormats()` lists the formats whose video the browser can encode,
those whose sound it can encode too first (#696): an MP4 needs an
`AudioEncoder` that takes AAC, a WebM one that takes Opus; otherwise `mp4`
before `webm`. So it is `["mp4", "webm"]` where both carry their sound,
and `["webm", "mp4"]` where only a WebM can (Chromium on Linux has no AAC
encoder), and the default format, the first, is one with sound wherever
the browser has one; the playground's format menu starts on it too. A
page that names a `format` gets that format, with or without its sound.
An MP4 counts as carrying its sound only if its AAC encoder's priming can
be measured too (below, #698): the first call on a page encodes and
decodes a quarter second of noise for it.
The muxers (`web/mux.js`) are written for this, about 370 lines, with no
library: one H.264 or VP9 track and one AAC or Opus track, the whole file
built in memory, so a long film at a large size needs the memory its file
takes. MP4: `moov` before `mdat`, an edit list skipping the AAC
encoder's priming (without it a click mixed at 0.5 s decoded 44 ms late
on macOS), which each encoder has its own of, so it is measured once a
page: a burst of noise encoded, decoded with `AudioDecoder` and found
again by cross-correlation (2112 samples, Apple's encoder's, in Chromium
159 and WebKit 27.2 on macOS; where it cannot be measured the MP4 has no
sound rather than sound at the wrong time), and one more AAC frame of
silence encoded before the sound, since WebKit's encoder gives back silence
for the first 1024 samples it is fed (#722: a soundtrack lost its first
21 ms), and four after it, whose packets are dropped, since WebKit's on
Linux keeps its last frames back when flushed (it lost the last 49 ms); WebM:
Opus's pre-skip as `CodecDelay`, a cluster at each key frame (one every
2 s), and `Cues`. To use the engine directly, `web/export.js` exports the
same `exportVideo(engine, source, options)` (with `params`, `signals`, a
CSV's text, and `soundtrack` and `sounds`, decoded by its `loadSoundtrack(url)`
and `loadSoundFile(url, { gain })`) and `exportFormats()`.

What was run (13 December 2026, an Apple M4 laptop, macOS 27.2): `node
scripts/browser_smoke.mjs --export-expect mp4+aac,webm+opus chromium
webkit`, whose export check exports a 3 s movie of 161 by 91 units with
two cues (one past the second key frame) and a step's sound, in each
format the browser offers, and reads the file back with ffprobe and
ffmpeg. In Playwright's Chromium 159 and WebKit 27.2 both offered `mp4`
(H.264 + AAC) and `webm` (VP9 + Opus), and every file had 90 frames at
162 by 92, 3.000 s, BT.709 tags with limited range, a background (the
mean of a block in frame 45) within 3 of its colour (YCbCr 101 178 101), a 48 kHz stereo track, and the clicks and the
thud starting within 0.3 ms of where `psanim render`'s own MP4 and WebM
of the movie start them (0.4998 s and 1.2003 s; its decoded chroma for
the background, 178 and 101, is the export's to the code value). The
playground's button saved the pkphysics example as MP4 and WebM in both
(180 frames, 300 by 420, 6.000 s each by ffprobe). Not run: Safari
itself, Chrome on Windows, Firefox (whose Playwright build does not start
on this Mac), and an AAC encoder other than Apple's (whose priming the
measurement is there to find). `--export-expect` names the formats a run requires, in the order
`exportFormats()` must give them (the check exports the first with no
`format`, so it is the default); without it a format the browser does
not offer is said as NOT VERIFIED.

A player with a soundtrack, signals and a sound map (#722, 24 December
2026, the same browsers and Mac): the script exports
`web/test/player-audio.html` in both formats while it plays, and reads the
files back. In all four the flashes the signals make were on frames 0, 15,
30 and 45 and the soundtrack's clicks at 0.0000, 0.5001, 1.0001 and
1.5001 s; the picture was within 2 of 255 (a mean over the frame) of the
page's own canvas in 14 frames; the built-in cue started at 0.2508 s and
the map's file sounded from 0.75 s; and the player played on with its
sound, dropping no cue. A missing file, a file that is no sound and one
on another origin were refused before the first frame, as was a cue's
missing file, and a stop stopped it. Against `psanim render`'s own files, with 1.2 and 3 s of music
under the 2 s film, WAV, MP3, M4A and Ogg Opus: the sounds lined up to the
sample in Chromium and in WebKit's MP4, with the same cut, fade and
silence. WebKit's WebMs' Opus came 1 to 2 ms early by cross-correlation,
and a little quieter.

The memory a ten-minute film's sound takes (#803, 25 December 2026, the
same browsers, headless, on an Apple silicon Mac): the peak footprint of
the process that exports it, the pictures 64 by 36 at 1 fps, three runs
each, before the sound was made in parts and after. With six cues at a
time that pass the limiter's ceiling, 1,062 to 1,101 MB before and 201 to
226 MB after in Chromium, 1,623 to 1,626 and 203 to 207 in WebKit. With a
soundtrack under them, 1,770 to 1,779 and 947 to 1,023 (Chromium, WebM),
2,146 to 2,153 and 1,363 to 1,364 (WebKit, MP4): the soundtrack is decoded
whole on the page and copied to the export's Worker. The sound's packets
were the same bytes. The encoded film is held until it is saved.

WebKit's own `decodeAudioData` heeds an MP3's tag in some files only: of 13
made by ffmpeg and LAME (mono and stereo, 22.05, 44.1 and 48 kHz, constant
and variable rate), on a Mac, six came 576 of the file's samples late (12 to
26 ms) and one, stereo at 48 kHz, 24 ms early. Without the tag's frame every
one started 576 samples in. WebKit on Linux (CI's) did not heed ffmpeg's tags:
25 ms late at 44.1 kHz. So the player takes the tag's frame off, in every
browser, and reads the tag itself (#729); what the decoder adds of its own it
measures once, with a small built-in MP3. Then all 13, and six more with other
delays written in the tag, started at the sample where ffmpeg's decoding does,
in Chromium and in WebKit on a Mac. The smoke test checks four of these kinds
in each browser, on Linux too.

CI's `wasm-smoke` job (Ubuntu, Playwright 1.65.2) runs the same check, on
#691's runs: **Linux Chromium 159** offered `mp4` without sound (it has no
AAC encoder) and `webm` with Opus, both right (background YCbCr 101 178
101, the clicks at 0.4998 s and 2.4998 s, the thud at 1.2004 s);
**Playwright's WebKit 27.2 on Linux** offered both with their sound, the
MP4 right in every respect, its AAC encoder's priming measured as the
onsets show (0.4999 s, 2.4999 s, 1.2003 s), but its **VP9 changes the
colour**: a flat (51, 102, 204) sent as BT.709 I420 or as RGBA came back as
YCbCr 102 180 107, which reads 62 100 210, and sent as I420 tagged BT.601,
102 170 107; none of the three came back right, while its H.264 kept 101
178 101 for every one. So the CI step passes `--export-colour-off webm`
and the check says KNOWN OFF there; a WebM made in that browser has the
wrong colour. Chromium's step requires `webm+opus,mp4` (the WebM, which
carries the sound, first: #696), WebKit's `mp4+aac,webm+opus`.

What was run for the player in a Worker (#6), the page served over
HTTP, on an Apple M4 laptop. In Chrome 158 (through Playwright): a movie
whose frames past 2 s take about 2 s, with `timeout="800"`, played from
1.8 s; the player stopped the Worker about 1 s after play, paused at the
frame that ran over (2.01 s) with the error shown, and the page's own
animation frames never waited more than 17.6 ms meanwhile; a seek then
drew in a new Worker, without playing on although the player had
`autoplay`. The same frame with `thread="main"` held the page for 1.8 s.
Printed text arrived as `psanim-print` (setup once, then each frame
drawn), and a failing frame's text once, in the error's `printed`. The
pointer reached the program after the canvas was replaced. In the
playground (`autoplay loop`) a frame over the default 5 s was stopped
and a scrub drew the new time, paused; its panel showed the setup line,
each frame's line and the error. The widgets demo still drew all eight
widgets in Workers. In Playwright's WebKit 27.2 (not Safari) a smaller
set passed: the Worker, setup and frame prints, the 800 ms timeout and a
seek after it, a PostScript error's `printed`, and `thread="main"`; the
longest animation-frame gap during the slow frame was 39 ms.

`node scripts/browser_smoke.mjs chromium webkit safari` runs one set of
checks in the page itself and prints what passed: a Worker draws a frame,
setup and frame text arrive as `psanim-print`, a PostScript error's text
and printed output, a frame stopped at a 300 ms `timeout` (a loop of 20
million iterations, under the engine's 50-million-step limit: it takes
about 1 s here) with the page's animation frames never more than 400 ms
apart (the check's limit), a seek that starts a new Worker,
`thread="main"`, `src` with `autoplay`, and removing and re-adding the
player. It passed in Playwright's headless Chromium 159 (stopped after
301 ms, longest animation-frame gap 17 ms) and WebKit 27.2, and by hand
in **Safari 27.2** and **Firefox 162.0** (#6). Both of those runs were on
10 December 2026, on a Mac mini with macOS 27.2.1, with the checkout at
`10327fa` and the ten checks the script had then (the player's above,
the two `fill` checks below, and no uncaught errors in the page; the sound
check came later, #477). Safari 27.2 (22625.2.8.11.9),
with `node scripts/browser_smoke.mjs safari`, passed all ten: the
Worker-drawn canvas read back as drawn (14400 of 14400 pixels bright), the
slow frame was stopped after 302 ms, and the longest animation-frame gap
was 17 ms. An earlier Safari run, of the script before it checked that the
tab is visible and that the setup text arrives exactly once, had passed
too (stopped after 302 ms, gap 18 ms). Firefox 162.0, the regular app,
with `node scripts/browser_smoke.mjs url` and the page opened by hand,
passed all ten, with the Worker's pixels NOT VERIFIED: Firefox gives the
page no pixels of a canvas a Worker draws on, so the first check says the
frame was drawn without reading it back.
In Playwright's WebKit a canvas a Worker draws on is blank in the page
and in its screenshots, even in a six-line page with no psanim in it, so
that run could not check pixels (the script says "NOT VERIFIED"); Safari
could. **Playwright's Firefox** (Nightly 159) exits at
start-up on this Mac: headless with "Could not find profile folder",
headed with exit code 1 and no stated reason. On CI's Linux runner
(Ubuntu 26.04, Playwright 1.65.2, Firefox 159.0) it starts, and the page
checks passed in nine runs (stopped after 301 to 302 ms, longest
animation-frame gap 17 ms) with the Worker's pixels NOT VERIFIED, as in
WebKit, and the playground's frames mostly read back inked: in 3 of 30
runs one example's frame (a different one each time) read back blank
after 5 s, so Firefox is not a CI step (#462). The release Firefox above
was run by hand only.

A sound check that finds no `AudioContext` running has checked nothing:
it passes with "NOT VERIFIED", and the browser's summary counts such
checks. `--sound-expect` says that the run's browsers have audio, and each
of them then fails. CI passes it for Chromium and WebKit (#711).

The same run checks `<psanim-widget fill>` (#435): a widget in a 400 by
100 box gives a program that takes `/Aspect` the shape 4 and, when the
box is made 300 wide, opens it once more at 3 (two loads in all); one
that takes no `Aspect` is not opened again when its box gets wider, and
is centred in it. Then it drives the visualizer page (served as the site
serves it, with the tunnel and the goniometer): in a 1000 by 500 window
the tunnel is given the stage's shape and fills it, at 1000 by 900 it is
given none, and the goniometer is not opened again when the window
changes shape. These passed in Playwright 1.65.2's Chromium 159 and
WebKit 27.2 on a Mac; CI runs them in Chromium (its WebKit step runs the
playground only). The two `fill` checks also passed in Safari 27.2 and
Firefox 162.0 (the runs above). The visualizer page's check runs in
Playwright's browsers only, so it was not run in Safari or Firefox, and
neither was the playground's. Nor were the sound checks (#477, #579;
`docs/audio.md`, "Sound out"), which the script gained after those runs.

Or drive the engine directly (`web/psanim.js`):

```js
import { PsAnim } from "./psanim.js";
const engine = await PsAnim.load("psanim.wasm");
const meta = engine.open(source, { scale: 0.5, maxSteps: 50_000_000 });
const frame = engine.render(1.25);           // { width, height, data: Uint8ClampedArray }
ctx.putImageData(new ImageData(frame.data, frame.width, frame.height), 0, 0);
engine.setSignal("mousex", 320);             // read in the program with /mousex signal
engine.event("click", 1.25);                 // an event at movie time 1.25: /click sinceevent

// A catalog entry by name, with parameters at open:
engine.open(engine.catalog("clock-digital"), { params: { Signal: "clock", Theme: "amber" } });
engine.open(engine.catalog("ledmatrix"), { params: { Grid: [65, 5], Colour: [1, 0.5, 0] } });
engine.open(source, { signals: csvText });   // a signals CSV, as `psanim render --signals` reads it
engine.catalogNames();                       // ["clock-analog", "clock-digital", ...]
engine.recordSignal("cpu", 12.5, 73.0);      // a reading at movie time 12.5, keeping the earlier ones
engine.setSignalBank("audio.band", bands);   // audio.band.0 ... in one call: /audio.band 16 signalbank
engine.setText("now.playing", "Maple Leaf Rag"); // text: /now.playing () textsignal; null forgets it
engine.takePrinted();                        // what it printed since the last call: "t=1.25\n"
engine.takeSounds();                         // what its step said with `sound` in that render
engine.hitsAt(40, 30);                       // names of that render's `hitregion`s under a point: ["ok"]
engine.frameText();                          // the words that render shows, for a screen reader: "CPU 67 %"
engine.voice("thud", { Gain: 0.5 }, 48000);  // a built-in voice's samples: a Float32Array of 21600
```

`voice(name, opts, rate)` makes a built-in voice's samples (mono, the
sound from the first sample), the same to the bit as the native engine
makes them, so a page sounds as the rendered film does; no movie need be
open. `voiceNames()` lists the voices; [audio.md](audio.md), "Built-in
voices", has their options. Playing them is the page's own Web Audio.

`takePrinted()` returns what the program printed (`print`, `=`, `==`,
`pstack`) since the last call and forgets it: after `open`, the setup's
text; after `render`, that frame's. The engine keeps 64 KB between
calls, then ends the text with a line saying it was cut. A failed frame's
text is also in its error's `info.printed`.

`takeSounds()` returns the sounds the last `render` made (`sound` in a
simulation's `step` or a persistent movie's scene), oldest first, each
`{ t, name, opts, catchup }`: the tick's movie time, the name, the
options given (`Gain`, `Pitch`, `Length`, `Pan`, `From`, `Hold`, `Seed`) and whether the tick ran
only to catch up (drop those). `[]` when it made none, after a failed
render (which leaves its sounds for the next render that draws) and on a
second call. The element's frame result carries them as `sounds`
(`docs/audio.md`, "Sound out"). The module export is
`pa_sounds_ptr`/`pa_sounds_len`, a JSON array.

A parameter that is a string or a number is a number if it parses as
one, else text (`"[SALE]"` stays text: a string is never read as
PostScript). An array or an object is sent as JSON (`pa_param_json`) and
arrives as an array or a dictionary with name keys; strings inside are
text, never names, integers stay integers, and nothing in it is run. It
may be up to 1 MiB, nest 32 deep and hold 100 000 values; a value past
that, or one that is not JSON, makes `open` throw a `PsAnimError` of
kind `param`, and the parameters given before it are dropped.

`signals` is the text of a signals CSV, the format `psanim render
--signals` reads and `psanim analyze` (#192) writes: a `t` column, then one per
signal, `name!` an event track, `name$` a text track. The program reads
them at movie time with `signal`, `sinceevent` and the rest, its setup
included. They are for that open only (the module's `pa_load_signals`
gives them to the next `pa_load`). One that cannot be read makes `open`
throw a `PsAnimError` of kind `signals`, dropping the parameters too.
A signal set later with `setSignal` takes its name's place.

`setSignal` replaces a signal with a constant; `recordSignal` adds a
reading and keeps the earlier ones, so a live dashboard can draw the
signal's recent past (`signalseries`) and read it a little late to glide
between readings (`signalago`). `setSignalBank` and `recordSignalBank`
do the same for a bank of signals in one call (the audio bands:
[audio.md](audio.md)). `setText` sets a text signal, read with
`/name (default) textsignal`: at most 256 bytes of UTF-8, only ever data
to the program; `null` forgets it, so the word gives its default.
`<psanim-widget>` has `setText(name, text)` too, beside `setSignal`. `scripts/wasm_smoke.mjs` exercises them in
Node; it has not yet been run in a browser page.

For a movie that keeps running in a page, with live inputs and no
controls, use `<psanim-widget>` (`web/widget.js`). It renders in a
Worker of its own where the browser has `OffscreenCanvas`, so serve
`drivers.js`, `widget-worker.js` and `widget-core.js` beside it. `docs/widgets.md` says
what it does and `web/widgets.html` is a demo.

Errors throw `PsAnimError` with `.info`, the same structured error the
CLI prints with `--json`.

The player sets three signals from the pointer before every frame:
`mousex`, `mousey` (canvas units, y up) and `mousedown`. A program that
reads them is interactive in the page and still renders offline (with the
signals from a file, or zero). It sets the wall clock's two too, below.

A live clock is the same mechanism: the catalog's clocks take a `Signal`
parameter naming a signal that carries seconds since midnight, and a page
that embeds the engine sets it before each frame, fractions included
(`const d = new Date(); engine.setSignal("clock", d.getHours() * 3600 +
d.getMinutes() * 60 + d.getSeconds() + d.getMilliseconds() / 1000)`),
and opens the clock with `{ params: { Signal: "clock" } }`.
`<psanim-widget>` and `<psanim-player>` both set `clock` before every
frame they draw, and `weektime` (local seconds since Monday 00:00, what
`weektime` reads outside a playlist and in a playlist's scenes with
`/Clock /signal`), so a clock, and the clock tiles of a playlist's
scenes, run live in either. The signal does not move a playlist's
schedule: that still follows its `/Day` and `/Time` plus movie time, so
a live schedule also needs the page to seek to the present
([signage](../skills/psanim/references/signage.md)). The player sets them only in the frames it draws: paused, a clock
shows the time of the last seek. Offline the same
movie takes a start time instead, so a render is still a pure function of
its own time.

## Measured

On an Apple M-series laptop, Chromium, single thread:

| Movie | Size | Per frame |
|---|---|---|
| examples/hello.ps | 640x360 | 0.9 ms |
| gallery/epicycles | 640x360 | 14 ms (one glow layer) |

Native is about 1.5 to 2 times faster per thread and uses every core.

## What the browser build does not do

- **Threads inside a movie.** One movie renders on one thread: the
  player's or widget's Worker, or the page's thread with `thread="main"`.
- **Time limits inside the engine.** There is no clock in this target, so
  the engine itself stops a frame only at its step limit, which all the
  samples of a motion-blurred frame share. The elements add a wall-clock
  limit from outside, by terminating their Worker (`timeout`); `PsAnim`
  used directly has none.
- **Files.** A program can `run` PSCat's built-in libraries and nothing
  else: no images from disk, no font packs.
- **Every video format.** `exportVideo` makes MP4 (H.264, AAC) and WebM
  (VP9, Opus) only: no GIF, APNG, WebP, ProRes, alpha or `--crf`, which
  are the CLI's.
- **Stateful and persistent movies** play, but seeking backward replays
  from a checkpoint, and a long replay counts against the player's
  `timeout`: one that runs past it is stopped, and seeking there again
  replays again, so that time cannot be reached until `timeout` is
  raised.
