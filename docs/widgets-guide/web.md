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

### 1. The files

The page needs six files from psanim, served from one folder beside it:
`widget.js`, `widget-core.js`, `widget-worker.js`, `drivers.js`,
`psanim.js` and `psanim.wasm`. The `.js` files are in the clone's `web/`
folder; `psanim.wasm` (the engine, about 16 MB, 7 MB compressed) is
built from the clone:

```sh
cd ~/psanim
rustup target add wasm32-unknown-unknown     # once
scripts/build_wasm.sh                        # writes web/psanim.wasm
cp web/widget.js web/widget-core.js web/widget-worker.js web/drivers.js web/psanim.js web/psanim.wasm ~/my-site/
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
given as the signal `clock`.

The widget is as wide as CSS makes it (300 pixels unless you say), and
as tall as its shape needs.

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
`/click sinceevent`; and `pointerx` and `pointery`, the pointer
anywhere on the page, which is how the eyes follow it. A key pressed
while the widget has focus is a `keydown` event, and its code the signal
`key`.

The page can listen for clicks on the element as on any other:

```js
document.getElementById("ci").addEventListener("click", () => console.log("clicked"));
```

The widget cannot yet tell the page which part of its picture was
clicked.

### 6. Time

`time` says what happens when the program reaches its end:

- `loop` starts again (the default for a program that says it loops:
  spinners, the eyes);
- `hold` stays on the last frame, though it still follows its signals
  (the default otherwise);
- `run` keeps counting, for a program written to run for ever: the
  clocks, and the pipeline driven by a signal.

`fps` caps how many frames a second it draws (lower is cheaper).

## Every attribute

| Attribute | What it does |
|---|---|
| `entry` | A catalog entry by name. |
| `src` | Or the URL of a program file (`downloads.ps`). Or set `widget.source` to the program's text from JavaScript. |
| `params` | Settings, as a JSON object. Changing it reopens the widget. |
| `time` | `loop`, `hold` or `run` (above). |
| `fps` | The most frames a second to draw (default: the program's own). |
| `scale` | Pixels per unit of the program's canvas, instead of fitting the element's width. |
| `wasm` | The URL of `psanim.wasm`, if it is not beside `widget.js`. |
| `thread` | `worker` (the default where the browser can): the widget draws in a Worker of its own, so a slow picture never holds up the page. `main`: on the page's own thread. |
| `timeout` | Milliseconds opening the program or drawing one frame may take in a Worker before the widget stops it and shows an error (default 5000). |

## Events from the widget

| Event | `event.detail` |
|---|---|
| `psanim-load` | What the program declares: its size, length, frames a second. |
| `psanim-error` | The error, as the engine reports it, with `printed`: what the program printed before it failed. |
| `psanim-print` | `{ text, phase, time }`: what the program printed with `print`, `=` or `==`. `phase` is `"setup"` while it opens, then `"frame"`, with the movie time; a frame the engine skipped prints nothing. |

```js
const w = document.querySelector("psanim-widget");
w.addEventListener("psanim-error", (e) => console.error(e.detail.message));
w.addEventListener("psanim-print", (e) => console.log(e.detail.phase, e.detail.time, e.detail.text));
```

`psanim-print` is handy while you write a widget: put `(count: ) print n
==` in its `scene` and watch the browser's console.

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
build of WebKit, the engine behind Safari. **Not run: Firefox, Safari
itself, a phone, a hidden tab, and a page left open for hours.** The
microphone is not available to widgets in a page yet.
