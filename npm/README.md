# psanim

[psanim](https://github.com/PSCatLabs/psanim), the animation engine for
PostScript programs, compiled to WebAssembly: **`<psanim-widget>`** and
**`<psanim-player>`** for a web page, and headless rendering in Node. The
engine is the same code as the native `psanim` command, and the catalog
of ready-made clocks, charts, gauges and widgets is compiled into it.
Zero dependencies.

```sh
npm install psanim
```

## A clock in three lines

With a bundler that follows `new URL("...", import.meta.url)` assets and module Workers (Vite and webpack 5, both tried; for esbuild or Rollup see "Bundlers and CDNs" below):

```js
import "psanim/widget";
```

```html
<psanim-widget entry="clock-digital" params='{"Signal": "clock", "Theme": "amber"}'></psanim-widget>
```

That is the whole of it: the widget opens the catalog's digital clock, is
given the time of day as the signal `clock`, and keeps drawing, in a Worker
of its own, until it is removed from the page. Without a bundler, load the
module straight from where it is served:

```html
<script type="module" src="/node_modules/psanim/widget.js"></script>
<psanim-widget entry="clock-digital" params='{"Signal": "clock", "Theme": "amber"}'></psanim-widget>
```

The page must be served over HTTP (not opened as a file).

## What is in it

| Import | What |
|---|---|
| `psanim/widget` | registers `<psanim-widget>`: a movie that keeps running, with live inputs (the clock, the pointer, signals and events from your code, sound) and no controls |
| `psanim/player` | registers `<psanim-player>`: play, pause and a scrubber, with the engine's own error panel |
| `psanim` | the engine for your own code: `loadEngine()`, `PsAnim`, `PsAnimError` |
| `psanim/psanim.wasm` | the engine's module, a file (about 17.4 MB, 7.4 MB compressed) |

`<psanim-widget>` takes `entry` (a catalog entry by name) or `src` (the URL
of a `.ps` program of your own), `params` (JSON), `time`, `fps`,
`scale`, `thread` and `audio`; `<psanim-player>` takes `src`, `autoplay`,
`loop`, `scale` and `thread`, and for a film with sound `audio` (a
soundtrack whose clock drives the film), `signals` (a signals CSV, the format
`psanim render --signals` reads) and `sounds` (a sound map for its cues). Both dispatch `psanim-load`, `psanim-error`
and `psanim-print`. `player.exportVideo({ format: "mp4" })` saves the movie
as an MP4 or a WebM, with its sounds, using the browser's WebCodecs
(`PsAnimPlayer.exportFormats()` says which it can make). Every attribute, signal and event is in the guides:
[Widgets in a web page](https://github.com/PSCatLabs/psanim/blob/main/docs/widgets-guide/web.md)
and [psanim in the browser](https://github.com/PSCatLabs/psanim/blob/main/docs/wasm.md).

The elements, the engine's loader and the Worker are ES modules in one
flat folder, so they find `psanim.wasm` and each other by relative URL.
TypeScript declarations are included.

## Your own movie

```html
<script type="module" src="/node_modules/psanim/player.js"></script>
<psanim-player src="movie.ps" autoplay loop></psanim-player>
```

## The engine in your own code

```js
import { loadEngine } from "psanim";

const engine = await loadEngine();           // fetches psanim.wasm beside the module
engine.open(engine.catalog("clock-digital"), { scale: 0.5, params: { Signal: "clock" } });
engine.setSignal("clock", 12 * 3600 + 34 * 60);   // 12:34:00
const { width, height, data } = engine.render(0); // RGBA bytes
ctx.putImageData(new ImageData(data, width, height), 0, 0);
```

`engine.open(source)` takes a PostScript animation program; `engine.catalogNames()`
lists the catalog.

## Node: headless rendering

The engine runs in Node with no browser (tried on Node 24): `import { loadEngine }
from "psanim"` reads the `.wasm` from the package, and `engine.render(t)`
returns the frame's RGBA bytes, which you can encode with whatever PNG
library you like. A frame is a pure function of its time and inputs. The
elements need a browser's DOM and do not load in Node.

```js
import { loadEngine } from "psanim";
const engine = await loadEngine();
engine.open(engine.catalog("clock-digital"), { scale: 0.25, params: { Signal: "clock" } });
engine.setSignal("clock", 12 * 3600 + 34 * 60 + 56);
const { width, height, data } = engine.render(0);
```

## Bundlers and CDNs

Vite 8 and webpack 5 follow the `new URL("psanim.wasm", import.meta.url)` and
Worker URLs inside the package and emit them as assets; a production build
and Vite's dev server were both tried. A bundler that does not (plain esbuild
or Rollup were not tried, and do not copy such assets by themselves) needs
`psanim.wasm` and the Worker's files served beside the output: copy the
package's files there, or load `psanim/widget` as in the unbundled example. From a CDN that serves npm files
(unpkg, jsDelivr), a `<script type="module">` pointing at the package's
`widget.js` or `player.js` loads the elements (tried with a second origin
standing in for a CDN). A browser does not let a
page start a Worker from another origin, so a widget or player loaded from
a CDN falls back to rendering on the page's own thread (`widget.thread`
says `"main"`); host the files on your own origin to keep the Worker.

`psanim.wasm` uses WebAssembly SIMD: a browser without it cannot compile
the module.

## Versions

The package's version is psanim's: `psanim@X.Y.Z` is the engine of psanim
X.Y.Z, the same one in that release's command-line archives. Release
candidates are not published to npm: each one's GitHub pre-release carries
the package as a tarball, which `npm install` takes by its URL.

The browser API is Experimental for now: a release may change it, and
its notes say how ([STABILITY.md](https://github.com/PSCatLabs/psanim/blob/main/docs/STABILITY.md)).

## Licence

The code is MIT or Apache-2.0. The engine embeds fonts and assets with
their own licences (SIL OFL 1.1, LPPL 1.3c, CC BY 4.0 and others), which is
why the package's licence expression lists them; their texts are in
`third-party/pscat/`.
