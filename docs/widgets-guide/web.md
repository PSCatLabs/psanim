# Widgets in a web page

The widgets that run in the Mac's menu bar also run in a web page, with
no server code: psanim's engine is compiled to WebAssembly and runs in
the browser. A widget is one HTML element, `<psanim-widget>`. The page
gives it a program (a catalog entry by name, or a file of your own),
its settings, and numbers to show; it keeps drawing for as long as the
page is open, and stops when nothing would change, when it is scrolled
out of sight, or when the tab is hidden.

## Try it

These widgets are running live in this page: two clocks, a toy that
reacts to the pointer, eyes that follow it (pick a style), spinners, and
a build pipeline driven from JavaScript by the buttons.

<!-- embed: widgets -->

[Open the demo on its own page](../../web/widgets.html).

## Put one in your page

### With npm

If your page has a bundler that follows asset and Worker URLs (Vite and webpack 5 were tried), install the package
and import the element; the engine, the Worker and the files they need come
with it (#205):

```sh
npm install psanim
```

```js
import "psanim/widget";
```

Then use `<psanim-widget>` as in the sections below; there is nothing to
copy. Without a bundler, serve `node_modules/psanim/` and load
`widget.js` from it with `<script type="module" src="/node_modules/psanim/widget.js">`.
The package has TypeScript declarations (`psanim/widget` types the element
and its events).

### 1. The files (without npm)

The page needs six files from psanim, served from one folder beside it:
`widget.js`, `widget-core.js`, `widget-worker.js`, `drivers.js`,
`psanim.js` and `psanim.wasm`. The `.js` files are in the clone's `web/`
folder; `psanim.wasm` (the engine, about 17.9 MB, 7.5 MB compressed) is
built from the clone. A widget that listens to sound (below, "7.
Sound") needs three more beside them: `audio-feed.js`,
`audio-analysis.js` and `audio-worklet.js`, and one that makes sounds
(the `sound` attribute) needs `sound-out.js`; both need
`audio-context.js`. A page without sound never loads them.

```sh
cd ~/psanim
rustup target add wasm32-unknown-unknown     # once
scripts/build_wasm.sh                        # writes web/psanim.wasm
cp web/widget.js web/widget-core.js web/widget-worker.js web/drivers.js web/psanim.js web/psanim.wasm ~/my-site/
cp web/audio-feed.js web/audio-analysis.js web/audio-worklet.js web/audio-context.js ~/my-site/   # to listen
cp web/sound-out.js web/audio-context.js ~/my-site/                                            # to sound
```

The page must be served over HTTP, not opened as a file: browsers do not
load these scripts from `file://`. To try it on your own machine:

```sh
cd ~/my-site && python3 -m http.server 8000     # then open http://localhost:8000/
```

### 2. A clock

```html
<!doctype html>
<meta charset="utf-8">
<script type="module" src="widget.js"></script>

<psanim-widget entry="clock-digital" time="run" fps="10"
               params='{"Signal": "clock", "Theme": "amber"}'
               style="width: 320px"></psanim-widget>
```

`entry` picks a ready-made widget from psanim's catalog by name
([Writing your own](writing.md#catalog-entries-that-make-good-widgets)
lists the ones made for this). `params` sets its settings, as JSON.
`Signal` tells the clock to read the time of day, which every widget is
given as the signal `clock` (and the time of the week as `weektime`, which
a playlist's scenes read with `/Clock /signal`).

The widget is as wide as CSS makes it (300 pixels unless you say), and
as tall as its shape needs.

Or give it a box of its own with `fill`: the widget is then as wide and
as tall as CSS makes it (100% of its container's width and height unless
you say; 2:1 when the container has no height of its own), and the
movie is given the box's shape. A program that takes `/Aspect` (a
visualizer: [The shape](writing.md#writing-a-visualizer)) is given the
box's width over its height as its `Aspect` param and lays itself out to
fill it; when the box changes shape (a window or a container resized),
the widget opens it again at the new shape once the resize has stopped
for 0.3 s. A box of the program's own shape gives no `Aspect`, and an
`Aspect` in `params` wins over the box's. A program that takes no
`Aspect` keeps its own shape, centred in the box, and is not opened again
for a new shape (only for a new size, as without `fill`), so a stateful
one does not start over each time the box is resized (#435):

```html
<div style="resize: both; overflow: hidden; width: 640px; height: 240px">
  <psanim-widget src="tunnel.ps" fill audio="mic"></psanim-widget>
</div>
```

`widget.aspect` is the `Aspect` it gave (null for none) and
`widget.takesAspect` whether the program takes one.

### 3. Settings

`params` is a JSON object. A string or a number becomes a number if it
reads as one, otherwise text; a list or an object arrives as a
PostScript array or dictionary, so a page can pass what the Mac app
cannot:

```html
<psanim-widget entry="eyes" params='{"Style": "cartoon", "Iris": "green"}'></psanim-widget>
<psanim-widget entry="ledmatrix" params='{"Text": "OPEN", "Grid": [48, 7], "Colour": [1, 0.5, 0]}'></psanim-widget>
```

Nothing in a value is ever run as a program: `"[SALE]"` is the text
`[SALE]`. Changing the `params` attribute from JavaScript reopens the
widget with the new settings:

```js
document.querySelector("psanim-widget").setAttribute("params", JSON.stringify({ Style: "robot" }));
```

### 4. Numbers from JavaScript

A widget shows what the page tells it. The page keeps the state, and
sets a *signal* whenever it changes; the widget redraws. The catalog's
`pipeline` reads its stage (0 to 3: build, test, deploy, done) from a
signal it is told the name of:

```html
<psanim-widget id="ci" entry="pipeline" time="run" params='{"Signal": "build"}'></psanim-widget>
<script type="module">
  import "./widget.js";
  const ci = document.getElementById("ci");
  ci.setSignal("build", 0);                         // building
  setTimeout(() => ci.setSignal("build", 1.5), 2000); // build done, tests half way
</script>
```

A signal holds its value until it is set again. For a moment rather than
a value (a message arrived, a deploy started), add an event; the program
reads the seconds since with `/deploy sinceevent`:

```js
ci.event("deploy");
```

### 5. Clicks and the pointer

The widget passes the pointer to its program on its own: `mousex` and
`mousey` (where it is over the widget, in the program's units), `hover`,
`mousedown`, and a `click` event the program reads with
`/click sinceevent` (a click on a shape named with `hitregion` is also
a `hit.NAME` event: "Telling the page what was pressed", below); and
`pointerx` and `pointery`, the pointer
anywhere on the page, which is how the eyes follow it. A key pressed
while the widget has focus is a `keydown` event, and its code the signal
`key`.

The page can listen for clicks on the element as on any other:

```js
document.getElementById("ci").addEventListener("click", () => console.log("clicked"));
```

To learn which part of the picture was pressed, listen for
`psanim-hit` instead ("Telling the page what was pressed", below).

### 6. Time

`time` says what happens when the program reaches its end:

- `loop` starts again (the default for a program that says it loops:
  spinners, the eyes);
- `hold` stays on the last frame, though it still follows its signals
  (the default otherwise);
- `run` keeps counting, for a program written to run for ever: the
  clocks, and the pipeline driven by a signal.

`fps` caps how many frames a second it draws (lower is cheaper).

### 7. Sound

A widget can listen, and its program reads what it hears as the audio
contract's signals ([Audio signals](../audio.md)): the level, sixteen
bands, onsets and the waveform. The visualizers in
`widgets/visualizers/` run unchanged in a page this way:

```html
<psanim-widget src="bars.ps" audio="mic"></psanim-widget>
<psanim-widget src="scope.ps" audio="file:song.mp3"></psanim-widget>
<audio id="song" src="song.mp3" controls></audio>
<psanim-widget src="twiddle.ps" audio="#song"></psanim-widget>
```

- `audio="mic"` listens to the microphone (the browser asks first; the
  page must be on `https` or `localhost`). Echo cancelling, noise
  suppression and automatic gain are turned off, so the levels are the
  room's.
- `audio="file:URL"` plays a sound file and listens to it. The element
  it plays is `widget.audioElement`, to pause, seek or loop it. A file
  from another site must be served with CORS, or it is heard as silence.
- `audio="#id"` listens to the page's own `<audio>` or `<video>`
  element with that id; the page plays it. Once a widget has listened to
  an element, the element's sound goes through the widget's audio
  context, and still to the speakers.

Browsers start sound only after a click, so the widget shows "Click to
listen" (or "Click to play") until it is clicked or a key is pressed on
it. A page with its own button calls `widget.listen()` from the button's
click instead; `widget.listen(source)` takes `"mic"`, `"file:URL"`, an
element, a `MediaStream` or a Web Audio node, and `widget.stopListening()`
stops. The note is the widget's `listen` part, so a page can restyle or
hide it (`psanim-widget::part(listen) { display: none }`).

While the widget is scrolled out of sight, its tab is hidden, or it is
removed, it stops listening: the microphone is let go and its own file
pauses (a page's element is not paused, only no longer heard). It starts
again when it comes back. Two widgets on the same source share one
analysis. Widgets on the same `file:URL` share the file too, whatever
their `bands` (each count has its own analysis): the song is one
element, decoded and played once, and it pauses when the last of them
lets go.

A widget that listens always runs (its `time` is `run`), because each
reading is stamped with the moment it was heard: past the program's
duration its clock goes on. Until the first sound arrives, and if the
microphone is refused, `/audio.level hassignal` is false, which the
visualizers draw as "no audio feed". In silence the readings are all 0
and the waveform stays flat, so a program that reads nothing else
sleeps, as any widget does on a steady input.

**Making sounds (#477).** A program that says `sound` in a simulation's
`step` ([Sound out](../audio.md#sound-out-design-notes): a pin hit, a
click that bought balls, a beat) is heard in the page when the widget has
the `sound` attribute; without it the widget is silent:

```html
<psanim-widget src="metronome.ps" sound></psanim-widget>
<script type="module">
  document.querySelector("psanim-widget").sounds = { jackpot: "jackpot.mp3" };
</script>
```

- The built-in voices (`click`, `tick`, `thud`, `knock`, `pluck`, `chime`,
  `tone`, `glide`, `whoosh`) need no file: the engine makes their samples,
  the same as in a rendered film, in the widget's Worker, once for each
  name and set of options.
- `widget.sounds` maps a sound's name to a file's URL, fetched and decoded
  once, played at the sound's `/Gain` and `/Pan` instead of the voice of
  that name (or as a new name). An entry may also be `{ file: URL, gain:
  0.8 }`, the gain (0 to 1) times the sound's `/Gain`: the shape
  `psanim render --sounds` and the macOS host's `"sounds"` take (#194). A
  name in neither is silent, with a warning in the console.
- A movie's `/Cues` (sounds at times it declares in advance, #194) play
  too, each at its own time as the frame showing it goes up, with the
  same voices, files and volume, again each time a loop goes round. The
  cues the page missed (before the first click, while it was hidden) are
  not played late.
- `sounds="map.json"` loads the map from a file instead (a URL, relative
  to the page; the files in it are relative to the map): the JSON that
  `psanim render --sounds` takes, so one map serves the film and the
  page. Once loaded it replaces `widget.sounds` (and setting
  `widget.sounds` afterwards replaces it); removing the attribute
  empties it. A map that does not load is a warning in the console, and
  the one before it stays.
- Browsers start sound only after a click or a key, so nothing sounds
  until the page's first one (anywhere on the page, not only on the
  widget); the sounds before it are dropped, not saved up. A click that
  comes while the sound's scripts are still loading starts it too
  (checked in Chromium and WebKit, not yet in Safari).
- Each sound starts with the picture its tick drew, or up to one frame
  after it, never before; sounds of one frame keep their spacing. One
  that comes more than 0.25 s late (the frame drawn on waking, after the
  tab was hidden) is dropped, and at most 32 sound at once.
- The `volume` attribute (or `widget.volume`) sets the widget's volume, 0
  to 1, for every sound it makes, those playing included; 0.6 without it,
  the macOS host's default. A value out of range is clamped, one that is
  not a number is the default. `<psanim-widget src="metronome.ps" sound
  volume="0.3">`
- `widget.soundStats` counts what it played and dropped, and how long after
  its picture each sound starts. `web/test/sound.html` is a metronome to
  try it with.

### 8. Visualizers, full screen

[`web/visualizers.html`](../../web/visualizers.html) (on the docs site,
`visualizers.html`) shows each of the visualizers in `widgets/visualizers/`
in a widget, with a picker, and fills the screen on a button. It is a
page built only from what this guide describes, so it is also an example:

- **The sound.** A file picker or a URL starts a song in the page's own
  `<audio id="song" crossorigin="anonymous">`, from the click's handler
  (`song.play()` and `widget.listen()` both), and the widget is
  `<psanim-widget audio="#song">`. Swapping the visualizer opens another
  program in the same widget, so the song never stops. The **Microphone**
  button sets `audio="mic"` and calls `widget.listen()` from its click. A
  song from another site must send CORS headers: without them the element
  fails to load (the page says so), it is not heard as silence.
- **The shape.** The widget fills the page's stage (`<psanim-widget
  fill>`, section 2), so a visualizer that takes `/Aspect` is given the
  stage's shape and lays itself out to fill it
  ([The shape](writing.md#writing-a-visualizer)), in full screen and out
  of it, and is opened again at a new shape 0.3 s after a resize stops
  (#435). Out of full screen the stage is 2:1, the visualizers' own shape,
  so they are given none, unless the window is too short for that: the
  stage is at most 76% of the window's height, and wider than 2:1 below
  it. A picture within 1% of the stage's shape is stretched over all of
  it. One that keeps its own 2:1 (the goniometer, the pets, the twiddle)
  is centred, with black bars (60 pixels above and below it on 1920 by
  1080), and is not opened again when the shape changes.
- **Full screen.** The Fullscreen API on the widget's wrapper
  (`stage.requestFullscreen()`): the stage takes the screen's size, so
  the visualizer is given the screen's shape. (What was run, #435:
  `scripts/browser_smoke.mjs` serves this page as the site does and
  checks it in Playwright 1.65.2's Chromium 159 and WebKit 27.2 on a Mac:
  in a 1000 by 500 window the stage is 968 by 380, and the tunnel is
  given `Aspect` 2.547368, opens 459 by 180 units and fills it; at 1000
  by 900 the stage is 2:1 and the tunnel is given none, 360 by 180; the
  goniometer stays 360 by 180, centred, and is not opened again when the
  window changes shape. CI runs it in Chromium. A real full screen was
  not run.) Escape leaves it (a browser does that itself, and the page
  handles the key too where one passes it on); the arrow keys
  change the visualizer, in full screen too, and Space plays and pauses.
- **The size it is drawn at.** A widget with no `scale` is drawn at 2
  pixels a unit at most (720 pixels wide for a visualizer), so the page
  sets `scale` to the pixels the picture covers (its CSS width times the
  device pixel ratio, at most 2), no more than 2880 by 1440 pixels in all
  or 4096 on a side, and the browser scales it up to the element. The
  browser's engine is several times slower than the Mac host's, and a
  visualizer's cost grows with its pixels, so many cannot keep 30 frames a
  second at full size. The page times the widget's frames (`frameMs`,
  and the frames drawn in a second), over 30 frames at a time after the
  10 that follow each open, and when the median is over three quarters of
  a frame (25 ms at 30 fps), or the frames arrive short of 30 a second
  while they cost half a frame or more, it draws that visualizer at three
  quarters of a side (less, down to half, when it is far too slow) by
  setting `scale` again, which reopens the movie, and remembers it for
  that visualizer. The line under the picture says the size it chose. The
  macOS host does the same ([Full screen](mac.md#full-screen)), but only
  this page goes on from there: once a visualizer has been fine for a few
  windows it judges less often, and after a longer quiet stretch it tries
  one step back up (once: if that is too dear it stays down).

Changing `scale` reopens the movie at the new size (and not while a new
`src` is being fetched, which opens at the new `scale` when it arrives),
so a page can set `src` and `scale` together.

**Frame times at full screen.** Chrome 158, driven by Playwright, on an
Apple M4 with a generated song playing, in a Worker. Uncapped is the
widget's own drawing time for the median frame at 1920 by 960 pixels (a
full screen of 1920 by 1080 at a pixel ratio of 1) and at 2880 by 1440 (a
pixel ratio of 2 is capped to that), each visualizer alone on a fresh
page; then what the page settled on, in each case, after the window and
the full screen were opened (headless Chrome, so no display was
involved):

| Visualizer | uncapped 1920x960 | uncapped 2880x1440 | page, ratio 1 | page, ratio 2 |
|---|---|---|---|---|
| bars | 3.5 ms, 30 fps | 6.2 ms, 30 fps | 1920x960, 3.4 ms, 30 fps | 2880x1440, 5.6 ms, 30 fps |
| fire | 20.9 ms, 30 fps | 40.4 ms, 20 fps | 1920x960, 20.8 ms, 30 fps | 2124x1062, 23.6 ms, 30 fps (1 step) |
| fractal | 21.3 ms, 30 fps | 40.7 ms, 20 fps | 1920x960, 21.7 ms, 30 fps | 1583x791, 16.4 ms, 30 fps (2 steps) |
| goniometer | 7.6 ms, 30 fps | 11.2 ms, 30 fps | 1920x960, 7.1 ms, 30 fps | 2880x1440, 10.7 ms, 30 fps |
| harmonograph | 23.1 ms, 28 fps | 40 ms, 19 fps | 1440x720, 13.7 ms, 30 fps (1 step) | 1215x608, 12.5 ms, 30 fps (3 steps) |
| ink | 24 ms, 30 fps | 44.1 ms, 20 fps | 1920x960, 23.2 ms, 30 fps | 1620x810, 18.3 ms, 30 fps (2 steps) |
| lasers | 25 ms, 27 fps | 46.2 ms, 17 fps | 1080x540, 19.2 ms, 29.5 fps (2 steps) | 1477x739, 15.9 ms, 30 fps (2 steps) |
| murmuration | 9.5 ms, 30 fps | 14.2 ms, 30 fps | 1920x960, 9.6 ms, 30 fps | 2880x1440, 13.5 ms, 30 fps |
| neon | 56.6 ms, 14 fps | 103.2 ms, 8 fps | 960x480, 16 ms, 30 fps (2 steps) | 810x405, 16.6 ms, 30 fps (3 steps) |
| orrery | 20.4 ms, 30 fps | 33.8 ms, 20 fps | 1920x960, 19.9 ms, 30 fps | 2034x1017, 21 ms, 30 fps (1 step) |
| pets | 7.7 ms, 30 fps | 12.2 ms, 30 fps | 1920x960, 7.6 ms, 30 fps | 2880x1440, 11.5 ms, 30 fps |
| ridgelines | 33.8 ms, 20 fps | 58.5 ms, 15 fps | 1440x720, 23.6 ms, 30 fps (1 step) | 1326x663, 22.2 ms, 30 fps (2 steps) |
| scope | 19 ms, 30 fps | 28.8 ms, 25 fps | 1920x960, 17.8 ms, 30 fps | 2160x1080, 20.7 ms, 29 fps (1 step) |
| spectrum | 24.2 ms, 30 fps | 44.6 ms, 18 fps | 1920x960, 24.2 ms, 30 fps | 1978x989, 24.5 ms, 30 fps (1 step) |
| starfield | 44.5 ms, 20 fps | 96.2 ms, 9 fps | 1348x674, 22.6 ms, 30 fps (1 step) | 1080x540, 14.9 ms, 30 fps (2 steps) |
| synthwave | 71.1 ms, 12 fps | 152.8 ms, 6 fps | 1062x531, 24.5 ms, 30 fps (1 step) | 1044x522, 23.5 ms, 30 fps (2 steps) |
| tunnel | 7 ms, 30 fps | 11 ms, 30 fps | 1920x960, 7.5 ms, 30 fps | 2880x1440, 12.3 ms, 30 fps |
| twiddle | 49.9 ms, 15 fps | 106.6 ms, 9 fps | 1266x633, 22.2 ms, 30 fps (1 step) | 1080x540, 16.2 ms, 30 fps (2 steps) |
| waterfall | 10.7 ms, 30 fps | 14.4 ms, 30 fps | 1920x960, 10.7 ms, 30 fps | 2880x1440, 13.9 ms, 30 fps |

Lasers and tunnel were measured again after #349 changed them; the
others are the files as they were at #298. Frames a second in the table
are those handled in 8 s after the size settled, in a fresh page per visualizer (a window first, then the full
screen). The machine was shared: the load average was 2 to 6 for the
uncapped columns and 4 to 7 for the others, on 10 cores. A busy machine
makes the page settle smaller: an earlier run of the same page at a load
of 13 to 38 chose 777 by 388 for synthwave at ratio 1 and 795 by 397 for
neon at ratio 2, and one cell of it ended at 22 fps, still stepping, on a
load of 38. Ink and the others whose cost changes as they play (ink's
blooms pile up over some seconds) are judged again every 30 frames, so a
size can change later than the table shows. The Mac host's numbers are in
[Full screen](mac.md#full-screen).

**Fit and fill.** The page's stage is 2:1 (360 by 180 units, a
visualizer's own shape) when the window is tall enough, and the screen's
shape in full screen; the widget fills it and gives a visualizer that
takes `/Aspect` its shape (section 8 above, #435), and the visualizer lays
itself out to it. The three that keep their own 2:1 (the goniometer, the
pets and the twiddle) stay a centred picture with black bars. Which
visualizer does which is the table in
[The shape](writing.md#writing-a-visualizer) (#352, #387).

## Every attribute

| Attribute | What it does |
|---|---|
| `entry` | A catalog entry by name. |
| `src` | Or the URL of a program file (`downloads.ps`). Or set `widget.source` to the program's text from JavaScript. |
| `params` | Settings, as a JSON object. Changing it reopens the widget. |
| `time` | `loop`, `hold` or `run` (above). |
| `fps` | The most frames a second to draw (default: the program's own). |
| `fill` | Fill the box CSS gives it (100% of its container unless you say), and give a program that takes `/Aspect` the box's shape, opening it again when the shape changes (section 2, #435). |
| `scale` | Pixels per unit of the program's canvas, instead of fitting the element's width (without it, at most 2 pixels a unit). Changing it reopens the movie at the new size, so a page can draw a widget it shows large at fewer pixels than it covers ([the visualizers page](#8-visualizers-full-screen) does). |
| `wasm` | The URL of `psanim.wasm`, if it is not beside `widget.js`. |
| `thread` | `worker` (the default where the browser can): the widget draws in a Worker of its own, so a slow picture never holds up the page. `main`: on the page's own thread. |
| `timeout` | Milliseconds opening the program or drawing one frame may take in a Worker before the widget stops it and shows an error (default 5000). |
| `audio` | Listen: `mic`, `file:URL` or `#id` (above, "7. Sound"). |
| `bands` | How many bands a listening widget hears in (default 16, at most 64). |
| `sound` | Play the sounds the program makes (above, "Making sounds"), from the page's first click or key on. Off without it. |
| `sounds` | The URL of a sound map (JSON: a name to a file, or to `{ "file", "gain" }`), relative to the page, its files relative to it (above, "Making sounds"). |
| `volume` | The sounds' volume, 0 to 1 (default 0.6). |
| `alt` | What a screen reader reads for the picture, instead of the program's `/Title` and the words it draws (below, "Screen readers"). `alt=""` marks it decorative. |

## Events from the widget

| Event | `event.detail` |
|---|---|
| `psanim-load` | What the program declares: its size, length, frames a second. |
| `psanim-error` | The error, as the engine reports it, with `printed`: what the program printed before it failed. |
| `psanim-print` | `{ text, phase, time }`: what the program printed with `print`, `=` or `==`. `phase` is `"setup"` while it opens, then `"frame"`, with the movie time; a frame the engine skipped prints nothing. |
| `psanim-audio` | `{ state, message }` for a widget that listens: `waiting` (for a click), `starting`, `listening`, `denied` (the microphone was refused), `error` (with why), `stopped`. |
| `psanim-hit` | `{ name, x, y }`: a press on a shape the program named with `hitregion` (below). `name` is the topmost region holding the point; `x`, `y` are where, in canvas units with y up, as `mousex` and `mousey`. A press on no region sends none. The program gets the same press as the event `hit.NAME`. |

```js
const w = document.querySelector("psanim-widget");
w.addEventListener("psanim-error", (e) => console.error(e.detail.message));
w.addEventListener("psanim-print", (e) => console.log(e.detail.phase, e.detail.time, e.detail.text));
```

`psanim-print` is handy while you write a widget: put `(count: ) print n
==` in its `scene` and watch the browser's console.

### Telling the page what was pressed

A program names the shapes a person can press with `hitregion`: it takes
the current path as the region, in the place it is drawn, and leaves the
path for the `fill` that follows. A press on the widget sends the page
`psanim-hit` with the name of the topmost region under it:

```postscript
%!PS
<< /Size [200 80] /Duration 1 >> animation
/button { % x name label
  3 1 roll /n exch def /x exch def
  newpath x 20 moveto 80 0 rlineto 0 40 rlineto -80 0 rlineto closepath
  n hitregion 0.2 0.4 0.8 setrgbcolor fill
  1 setgray /Helvetica 16 selectfont x 14 add 34 moveto show
} def
/scene { 10 /deploy (Deploy) button 110 /cancel (Cancel) button } def
```

```js
w.addEventListener("psanim-hit", (e) => {
  if (e.detail.name === "deploy") startDeploy();
});
```

The program hears the press too. The widget adds an event on the track
`hit.NAME` for the topmost region, at the movie time of the press's
`click` event, so a widget can answer its own buttons with no code on
the page (#655). A press on no region adds only `click`. Here each press
on the button turns it from blue to orange and back:

```postscript
%!PS
<< /Size [200 80] /Duration 1 >> animation
/scene {
  newpath 10 20 moveto 80 0 rlineto 0 40 rlineto -80 0 rlineto closepath
  /deploy hitregion
  /hit.deploy eventcount 2 mod 1 eq { 0.9 0.6 0.1 } { 0.2 0.4 0.8 } ifelse
  setrgbcolor fill
} def
```

A region is the frame's own: the engine forgets them as each frame
starts, so a program tags them in every frame that shows them (a
persistent movie, in its overlay: its scene, which runs once a tick,
tags none), and a widget asleep on an unchanged picture still answers
for the picture it shows. A region is the whole path, whatever the clip;
under `/MotionBlur` it is the last sample's. The widget asks the engine
after the press, so a press made while the next frame is being drawn
is answered by that frame's regions, and its `hit.NAME` event names
that frame's region. While a motion is moving
the shapes (an entrance under way) or inside `onplane`, `hitregion` tags
nothing, as the shapes are not where they were drawn. The path need not
be painted: an unpainted circle larger than a small dot makes a target a
finger can find. `eohitregion` uses the even-odd rule. The engine's own
call is `hitsAt(x, y)` (`psanim.js`), `psanim_hits` in C and
`Movie::hits_at` in Rust, for any other host.

## Screen readers

A widget tells a screen reader what it shows, with nothing to set up:

- **Its name** is the program's `/Title`: the picture is an image of that
  name, described by its `/Description`, and the widget itself, where Tab
  stops, a group of that name. Every catalog entry has both. A page's own
  `aria-label` or `role` on the element wins.
- **The words it draws** are read with it: the strings the frame shows,
  in the order the program drew them (`(CPU) show (67) show` reads "CPU
  67"), updated at most once a second. `widget.shownText` has them.
- **A change to those words is announced**, politely, once it has held
  for a second and a half: a stat panel that settles on a new number says
  it, while a counter or a clock that changes every frame is never
  announced, only read when asked. The words a widget shows until they
  first hold that long are not announced, so a page of widgets does not
  talk over itself as it opens.
- **Only what changed is said**, where that is clear: the words between
  those that stayed at the start and at the end ("CPU 67 %" to "CPU 70 %"
  says "70"; a chat's new message between the old ones says the message),
  or, for a list that scrolled on, what came in at its end. A change that
  only took words away, or that kept none at either end, says all the
  words.
- **A loop says each change once.** Words the widget has already shown
  long enough to announce are not announced again until the page gives it
  an input: `setSignal`, `setText` or `event` with something new, a press,
  or a key (not Tab, a modifier, or a chord with Ctrl, Alt or Meta, which
  is how screen readers take their own commands). A credits roll or a chat
  that loops is announced on its first round only, while a status the page
  sets from "failed" back to "passed" says "passed" again. Opening another
  movie starts afresh; the same one opened again at a new size does not.

Some pictures have characters but no words to read. A split-flap board or
an odometer draws each character on its own, overprinted and clipped to
its window; the widget reads nothing for those rather than a jumble (a
frame with strings drawn over others, more than 160 strings, or mostly
strings of one character). A terminal that leaves faded copies of a line
under it reads nothing while the copies overlap, and its lines once they
have faded. A persistent movie reads nothing either: its canvas keeps
text earlier frames drew, which the frame's own record does not have.
Clocks drawn as segments or dots and spinners draw no text at all.
For all of these the title is what is read, unless the page says more with
`alt`:

```html
<psanim-widget entry="clock-digital" params='{"Signal": "clock"}' alt="The time in London"></psanim-widget>
<psanim-widget entry="spinner" alt=""></psanim-widget>   <!-- decorative: nothing is read -->
```

`alt` replaces both the title and the drawn words, and turns the
announcements off. `<psanim-player>` names its picture the same way (the
title, the description, `alt`), without the drawn words. The engine's own
call is `frameText()` in `psanim.js`.

Checked by `scripts/browser_smoke.mjs` in Playwright's Chromium, where it
reads the accessibility tree the browser builds (the image, the group, the
words, the announcement in a polite live region), and in Playwright's
WebKit with Playwright's own role query (13 December 2026). **Not checked
with a real screen reader** (VoiceOver, NVDA, JAWS), nor in Safari or
Firefox themselves.

## A film, not a widget

To play a finished animation with a play button and a scrubber, use
`<psanim-player>` instead, from the same files plus `player.js`:

```html
<script type="module" src="player.js"></script>
<psanim-player src="movie.ps" autoplay loop></psanim-player>
```

It takes the same `thread` and `timeout`, and sends the same three
events. [Browser](../wasm.md) has the details, and driving the engine
from JavaScript yourself.

## What has and has not been checked

The widgets and the player have been run in Chrome (driven by
Playwright, on a Mac): every widget in the demo above, in Workers and on
the page's thread; a widget scrolled out of sight stopping and
resuming; a slow frame stopped at its `timeout` while the page stayed
smooth; clicks reaching the program; printed text arriving as
`psanim-print`. The player also passed a smaller set in Playwright's
build of WebKit, and in Safari 27.2 and Firefox 162.0 themselves
(`scripts/browser_smoke.mjs`, run by hand on 10 December 2026; in
Firefox the Worker's pixels could not be read back, [wasm.md](../wasm.md)
has the details). The same script checks a widget with `fill` and the
visualizer page (section 8) in Playwright's Chromium and WebKit (#435;
CI runs them in Chromium); the `fill` checks also passed in that Safari
and Firefox run, the visualizer page's was not run there. **Not run: the
widget demo above in Safari or Firefox, a phone, a hidden tab, and a page
left open for hours.**

A widget that sounds (#477) was run in headless Chromium and headless
Google Chrome on a Mac, which play nothing aloud: the sound was recorded
inside the page, not heard. `scripts/browser_smoke.mjs` checks a
frame's sounds to the sample in an `OfflineAudioContext` in Playwright's
Chromium and WebKit, and in Chromium the metronome
(`web/test/sound.html`) on the page's thread and in a Worker
([Audio](../audio.md#sound-out-design-notes) has the numbers). In
Chromium and WebKit it also checks a first click made while the sound's
scripts are still loading, and the `volume` attribute (#579). **Not run:
Firefox, Safari, and anyone listening.**

The module needs WebAssembly SIMD (since #465, [wasm.md](../wasm.md)): a
browser without it cannot load the engine at all. Since then the player
and the page checks were run in Playwright's Chromium 159 and WebKit 27.2;
in Safari 27.2 and Firefox 162.0, only the ten page checks the script had
on 10 December (the run above: not the visualizer page's, the
playground's or the sound check).

**Sound (#198)** was run in Chrome 158 only, on a Mac (Apple silicon),
driven by Playwright, at the context's rate of 48 kHz:

- The audio contract's fixture (the sweep, the clicks, the notes and the
  stereo waveform files) played through Web Audio in real time and heard
  by the feed (`web/test/audio-fixture.html`): every check of
  [the fixture's table](../audio.md#the-fixture) passes, and every row
  is within 0.0002 of the reference producer's, with the onsets on the
  same rows. The same checks run in Node on the analysis alone, in
  `cargo test` (`web/test/audio.test.mjs`).
- All eighteen visualizers in `widgets/visualizers/` opened from their
  files and drew while a generated 40 s test song played (`file:`), in a
  Worker, each at its 30 frames a second (120 frames in 4 s). Each
  frame's drawing time in the widget's Worker, the mean over those 4 s,
  for a widget 720 pixels wide (a device pixel ratio of 1):

  | Visualizer | ms a frame |
  |---|---|
  | bars | 0.7 |
  | fire | 5.4 |
  | goniometer | 2.4 |
  | harmonograph | 7.4 |
  | ink | 4.0 |
  | lasers | 8.4 |
  | murmuration | 4.0 |
  | neon | 11.6 |
  | orrery | 6.6 |
  | pets | 2.4 |
  | ridgelines | 10.3 |
  | scope | 4.5 |
  | spectrum | 7.1 |
  | starfield | 7.4 |
  | synthwave | 12.7 |
  | tunnel | 2.1 |
  | twiddle | 8.1 |
  | waterfall | 3.5 |

  bars, scope and twiddle were also run for 12 s each (0.75, 4.5 and
  8.0 ms a frame on average, at most 1.5, 5.6 and 11.0 ms), and looked
  at. The analysis itself costs the page's own thread 10 to 12 ms per
  second of sound (about 1%). The visualizers are written at 30 frames
  a second and a widget draws at most at its program's rate, so there
  is no 60 fps number.
- In silence (the last seconds of the song, played to its end) bars,
  scope and twiddle slept through every frame (90 of 90 in 3 s).
- The microphone refused (a browser context with no permission): the
  widget says so, `psanim-audio` gives `denied`, and bars rests on "no
  audio feed", sleeping. An `#id` element of the page was heard too. A
  removed widget, and one scrolled out of sight, paused its file and
  let its feed go; the removed one, put back, played and listened again.
- Two widgets on one `file:` URL with `bands` 16 and 8 (#346), one
  written with an absolute path and the other with a relative one, and
  a generated 40 s song: one `<audio>` element and one captured source
  node (two of each before), each widget's rows with its own band
  count. Removing one left the song playing; removing the other paused
  it.

**Not run for sound:** a real microphone (only the refused one), a
hidden tab (only in the Node tests' fake page), Firefox,
Safari, a phone, a rate other than 48 kHz in the browser (44.1 kHz is
covered in Node), and a feed left running for hours.

**The visualizers page (#308)** was run in Chrome 158 only (headless, driven
by Playwright), on a Mac (Apple silicon), served from the built site's
files, with a generated 90 s test song (a WAV; no song is in the
repository):

- The file picker, a URL on the same site, a URL on another origin with
  CORS (heard: its mean level 0.7), and one without CORS (the element
  fails with error 4 and the page says why; nothing is heard). A missing
  file says the same. The microphone button was run against Chrome's fake
  audio device (`--use-fake-device-for-media-stream`), not a real
  microphone: the widget listened, the song paused, and Play (or the
  audio element's own play button) afterwards heard the song again.
- Changing visualizer with the arrow keys (wrapping at both ends), the
  picker and the buttons while the song played: the song kept playing
  (its time went on) and the feed kept listening. Space plays and pauses.
- Full screen: `requestFullscreen()` on the wrapper took the page's 1920 by
  1080 and the picture was 1920 by 960, centred; the arrow keys changed
  the visualizer in it; a synthetic Escape key left it (through the page's
  own handler: the browser's own Escape was not exercised, nor a real
  window on a real display, nor the pointer hiding).
- The speed judging: a page whose main thread was blocked for 1.2 s, six
  times, kept its size where it had shrunk the picture before the guard
  against stalls; with Workers switched off (`OffscreenCanvas` deleted,
  so the widget draws on the page's thread) neon still stepped down and
  settled. A real hidden tab was not run (headless Chrome has none).
- The frame times above, for all nineteen visualizers, at 1920 by 1080 at
  pixel ratios 1 and 2.

**Not run for the page:** Firefox, Safari, a phone, a real microphone,
a visible window on a display (headless Chrome draws no display), a
cross-site song on an `https` page with real CORS headers (only a second
origin on localhost), and a song played for longer than a few minutes.
