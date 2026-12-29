# Widgets: psanim programs that keep running

A widget is a small psanim program that lives in a web page, or on a Mac's
menu bar or desktop, and keeps running: a clock, a build-status light, a weather
glass, a spinner beside a form. This note says what a widget is, how a
host talks to it, and what exists today. It ends with a brainstorm about
how far the idea could go.

To install, run and configure widgets, read the user guide instead:
[Widgets on your Mac](widgets-guide/mac.md), [Configuring
widgets](widgets-guide/config.md), [Widgets in a web
page](widgets-guide/web.md) and [Writing your own](widgets-guide/writing.md).

## What exists (first step, issue #58)

- **`<psanim-widget>`** (`web/widget.js`): a custom element that opens a
  movie (a URL, inline text, or a catalog entry by name) with parameters,
  feeds it a wall-clock signal, the pointer and key presses, runs it
  indefinitely, and stops drawing when it is off screen, when the tab is
  hidden, or when nothing would change (the engine says which frames
  would repeat: "Sleeping when nothing changes").
- **Live-use additions to the browser engine** (`crates/psanim-wasm`,
  `web/psanim.js`): parameters at open (`open(src, { params })`, read as
  `--param` reads them), catalog entries by name (`catalog(name)`,
  `catalogNames()`), and events from the page (`event(name, t)`,
  `clearEvents(name)`), backed by `Movie::push_event` /
  `Movie::clear_events` in the engine.
- **A Worker of its own per widget** (`web/widget-worker.js`, shared code
  in `web/widget-core.js` and `web/drivers.js`, which `<psanim-player>`
  uses too since #6): where the browser has `OffscreenCanvas` and
  module Workers, each widget's engine runs in a Worker and draws into the
  widget's canvas through an `OffscreenCanvas`, so a heavy frame does not
  hold up the page. The page keeps the clock, the inputs and the decision
  to draw; it sends at most one frame at a time. A frame (or an open) that
  runs past the widget's `timeout` (5000 ms unless set) gets the Worker
  terminated and an error shown; a new `src`, `entry` or `params` starts
  another. `thread="main"` keeps the engine in the page, which is also
  what happens where Workers are missing.
- **Printed output** (#6): what the program prints, at open and in each
  frame it draws, reaches the page as a `psanim-print` event (`detail`:
  `{ text, phase, time }`), from the widget and the player alike; a
  frame the engine sleeps through prints nothing. `docs/wasm.md` has the
  player's attributes and events.
- **A demo**, `web/widgets.html`: a digital clock and an analog clock
  (the catalog's clocks on the `clock` signal), a pointer toy reacting to
  hover and clicks, the catalog's eyes following the pointer anywhere on
  the page (a menu of their styles), three spinners, and a build-status pipeline driven by a
  signal the page sets from JavaScript.
- **The visualizers page** (#308), `web/visualizers.html`: the audio
  visualizers of `widgets/visualizers/` in a browser, full screen if you
  like, from a song the visitor picks (or the microphone); the docs site
  serves it as `visualizers.html`
  ([the guide](widgets-guide/web.md#8-visualizers-full-screen)). The
  widget's `scale` attribute reopens the movie when it changes (for this
  page, which draws a visualizer at the size it fills, and smaller when
  the computer cannot keep up).
- **The pachinko page** (#369): `widgets/pachinko.ps` in a
  `<psanim-widget>` on the docs site's [`pachinko.html`](https://pscatlabs.github.io/psanim/pachinko.html), with
  the `click` event and the `mousedown` signal the widget gives every
  movie, and its scripted session (`widgets/pachinko-session.csv`)
  rendered as a film beside it. The page is built by
  `scripts/build_site.py` from `scripts/site/pachinko.html`.
- **A native static library for desktop hosts** (`crates/psanim-ffi`,
  issue #160): the browser engine's operations behind a C ABI
  (`crates/psanim-ffi/include/psanim.h`), by handle, so a process holds
  many movies. Each handle owns a worker thread its movie lives on; a
  call blocks for the worker's answer, so a handle can be used from any
  host thread. Each load and frame has a wall-clock budget (`timeout_ms`,
  5000 ms unless set): the engine stops itself at the deadline (kind
  `limitexceeded`), or the library interrupts it a moment later (kind
  `interrupt`), and the movie goes on; if it is stuck in native work,
  0.5 s past the budget at most the call gives up on that thread (the
  movie is dropped, kind `timeout`) and the next load starts another.
  Abandoned threads are bounded: at most 64 workers across the process
  are running a call with a budget or abandoned and still running, and a
  call past that fails with kind `busy`. No panic crosses the
  boundary: an engine panic is kind `panic`, the movie is poisoned, and
  the next load runs on a fresh thread. (Since #170 PSCat contains the
  panic itself and keeps its per-thread name table whole,
  PSCatLabs/pscat#1560, so the fresh thread is no longer needed for
  isolation.) Programs read the
  built-in libraries only, as in the browser. Pixels are straight RGBA,
  or premultiplied on request (what CoreGraphics prefers). See
  `docs/rust.md` ("From C, Swift or another native host").
- **A macOS menu-bar host** (`hosts/macos/`, issue #161): a Swift and
  AppKit app built with SwiftPM alone, over that library. Each widget in
  `~/.config/psanim/widgets.json` gets a menu-bar item and a panel with a
  larger view. Its signals come from the clock, from shell commands
  polled every N seconds, and from HTTP JSON endpoints, with text mapped
  to numbers. The first widgets are a template-image digital clock and a
  build-status light fed by `gh run list`. See "A desktop host" below and
  `hosts/macos/README.md`.

What was run for the Worker player (headless Chromium through
Playwright, the page served over HTTP): all seven demo widgets drew in
Workers, and again with `thread="main"` on each; a widget scrolled off
screen drew no frames and resumed when it came back; a resize reopened
the movie at the new width in the same Worker; a widget removed and put
back opened again in a new Worker and drew; a click reached the program
(`/click sinceevent`) and its picture changed and changed back. A widget
whose frames run for about two-thirds of a second, with `timeout="400"`,
was stopped with its error shown, and the page's own animation frames
never waited more than 18.5 ms meanwhile; the same widget with
`thread="main"` held each of the page's animation frames for 668 ms.
The player's checks and the `fill` widget's were later run by hand in
Safari 27.2 and Firefox 162.0 ([wasm.md](wasm.md)). Not run for the
Worker player: the widget demo in Firefox or Safari, a hidden tab, a browser
without `OffscreenCanvas` (the fallback is the same code as
`thread="main"`), memory per Worker.

What was run for the native library: its Rust tests (the whole ABI,
four handles rendering from four threads, a runaway frame stopped by
the engine at a 1 s budget and a stateful movie's many short ticks
stopped by the interrupt, both movies still usable after, a stuck worker
abandoned and the handle reloaded, an engine panic poisoning one handle
and not another), a test that the header matches the Rust signatures,
and the C smoke test (`scripts/ffi_smoke.sh`: every exported function
linked, the catalog's digital clock with params at 44 px high, a frame
at t=1 checked for size and drawn pixels, error paths, two handles at
once), on macOS (Apple M4) locally; CI runs the smoke test on Linux and
on macOS (macos-latest). The
smoke frame matches the one `psanim frame` draws. Measured on that
laptop, under load (load average 8 to 13 on 10 cores), five interleaved
runs of 300 frames each: the digital clock at 132x44 (menu bar height at
2x) took 0.52 to 0.53 ms per frame through the library, including the
hop to the worker thread and the conversion to straight RGBA, against
0.51 to 0.58 ms in `psanim bench --count 300 --threads 1`. An earlier
batch under heavier load read 1.1 to 1.4 ms through the library. The two
sample different times (consecutive frames from t=1 against frames
spread over the clock's 24 hours), at the same size and theme. Not run:
Intel macOS, a host left running for hours. The Swift host (#161) is
below.

What was run for the first step: the wasm crate's native ABI test, `scripts/wasm_smoke.mjs` in
Node 24, and the demo page in headless Chromium through Playwright (all
seven widgets drew without errors; a widget scrolled off screen stopped
drawing and resumed when it came back; a held movie stopped drawing after
its last frame and drew again when a signal changed (since #230 a held
movie is still asked at its fps for the clock signal, and the engine
sleeps it: "Sleeping when nothing changes"); clicks and key
presses reached the program as events). Not run: Firefox, Safari, a
hidden tab (the code listens for `visibilitychange`, untested), a page
left open for hours.

Measured in that Chromium run (Apple M-series laptop): each widget's own
module instance holds 12 to 18 MB of linear memory; per-frame cost at the
sizes on the page was 0.1 to 0.2 ms for a 96-pixel spinner, 0.6 ms for the
288-pixel pointer toy, 1.3 ms for the 288-pixel analog clock, 1.2 to 2.7 ms
for the 952x190 pipeline and about 6 ms for the 952x317 digital clock.

## What a widget is

**A movie, plus live inputs, plus (optionally) state.**

- **The movie** is an ordinary psanim program. Nothing marks it as a
  widget: the same file renders offline with `psanim render`, plays in
  `<psanim-player>`, and runs as a widget. That is the main design
  decision, and it follows the rule that frames are pure functions of
  time: a widget is that function evaluated at the page's clock, with the
  page's inputs.
- **Inputs** are what psanim already has for offline renders: parameters
  (fixed at open), signals (numbers that vary with time) and event tracks
  (moments). Offline they come from `--param` and a CSV file; live they
  come from the host. The program cannot tell the difference, which keeps
  a widget testable with `psanim check` and `psanim sheet`.
- **State** lives in the host, not the program. The build-status demo is
  the pattern: the page knows which stage the build is in and sets a
  signal; the movie draws that stage. A stateful movie (`step`) works as
  a widget too, but its state is a simulation of its own time, not memory
  of what the viewer did.

A widget that reacts to the pointer:

```postscript
%!PS
<< /Size [240 240] /Duration 4 /Loop true /FPS 30 /Background [0.06 0.07 0.1] >> animation
/scene {
  /mx /mousex signal def  /my /mousey signal def  /hv /hover signal def
  /s /click sinceevent def                 % seconds since the last click
  20 20 220 { /x exch def
    20 20 220 { /y exch def
      /d x mx sub dup mul y my sub dup mul add sqrt def
      /near 1 d 90 div sub 0 max hv mul def
      /wave x y add 480 div now 4 div add 360 mul sin 0.5 mul 0.5 add def
      0.25 near 0.75 mul add  0.45 wave 0.3 mul add near 0.4 mul add  0.9 setrgbcolor
      x y 1.6 near 6 mul add wave 0.6 mul add 0 360 arc fill
    } for
  } for
  s 1 lt { 1 s sub setgray 2 setlinewidth mx my s 160 mul 0 360 arc stroke } if
} def
```

## How the host talks to it

```html
<script type="module" src="widget.js"></script>
<psanim-widget entry="clock-digital" time="run" fps="10"
               params='{"Signal": "clock", "Theme": "amber"}'></psanim-widget>
<psanim-widget id="ci" entry="pipeline" time="run" params='{"Signal": "build"}'></psanim-widget>
<script type="module">
  document.getElementById("ci").setSignal("build", 1.5);   // build done, tests half way
</script>
```

| Channel | When | Widget API | In the program |
|---|---|---|---|
| Parameters | at open | `params` attribute (JSON); changing it reopens | `/Name default param` |
| Signals | any time, hold until set again | `widget.setSignal(name, v)` | `/name signal` |
| Events | the moment they happen | `widget.event(name)` | `/name sinceevent`, `/name eventcount` |
| Wall clock | before every frame | automatic: `clock` (local seconds since midnight, with the fraction) and `weektime` (local seconds since Monday 00:00); `<psanim-player>` and the macOS host set both too | `/clock signal`, or a catalog clock with `/Signal (clock)`; `weektime` |
| Pointer | before every frame | automatic: `mousex`, `mousey` (canvas units, y up), `mousedown`, `hover` | `/mousex signal` |
| Pointer anywhere | each frame it has moved | automatic: `pointerx`, `pointery` (canvas units from the widget's corner, outside it too), recorded | `/pointerx 0.1 signalago` |
| Pointer and keys | as they happen | automatic: events `click`, `keydown`, `hit.NAME` (a press on the region NAME); signal `key` (last key code) | `/click sinceevent`, `/hit.deploy eventcount` |
| Sounds out | each frame it draws, from the page's first click or key | `sound` attribute; `volume` attribute (0 to 1, default 0.6); `widget.sounds` (a name to a file's URL); `widget.soundStats` | `/tick sound` in `step` ([audio.md](audio.md#the-browser)) |

### The pointer anywhere (#215)

`mousex` and `mousey` are the pointer over the widget, clamped to it.
`pointerx` and `pointery` are the pointer anywhere on the page (in
`<psanim-widget>`) or the screen (in the macOS host), in the same units,
measured from the widget's own bottom-left corner: below 0 or past the
movie's `/Size` is outside it. Eyes that look at the pointer across the
screen read these. How the hosts give them:

- **Recorded, not set**: each frame the host draws, if the pointer has
  moved since the last reading, it records a reading at that frame's
  movie time (`Movie::record_signal`), with the old place again at the
  last frame's time. So `/pointerx 0.2 signalago` reads where it was a
  fifth of a second ago, and the movie can trail or ease after it; a
  pointer at rest reads the same at any time, so it does not wake a
  sleeping frame. The first frame records where it is, and so does a
  frame earlier than the last reading (a loop's new round restarts the
  track). There are none until the host has seen the pointer:
  `/pointerx hassignal` is false before it first moves on the page.
- **Never a wake-up of its own**: the host picks the pointer up at the
  frames it draws anyway (its `fps`), and the engine draws one only if
  the movie read the pointer (rule 3 below). A clock on the same page is
  not redrawn on every move.
- **`<psanim-widget>`**: a document-level `pointermove` keeps the
  pointer's client position, turned into the widget's units at each frame
  (so a scroll or a resize does not leave it stale).
- **The macOS host**: `NSEvent.mouseLocation` read for each frame drawn
  (no Accessibility permission is needed), against where the picture is on
  screen: the desktop or floating window, the menu-bar button's image, or
  the panel's. Only while that surface is visible, since only then is it
  ticked.

The catalog's `eyes` entry is the widget written for this: a pair of eyes
whose pupils follow the pointer, blink, glance about while it rests, and
react to the pointer over them and to a click, in eight styles.

```html
<psanim-widget entry="eyes" params='{"Style": "creepy"}'></psanim-widget>
```

It declares `/Loop true`, so the widget's `time` is `loop` unless set:
keep it so. Under `run` its 60 s schedule ends after the first round: no
more blinks or glances, and no promise to sleep on.

| Parameter | Default | |
|---|---|---|
| `Style` | `normal` | `normal`, `sexy`, `creepy`, `scary`, `cartoon`, `robot`, `sleepy`, `googly`: the shape, colours, blink rhythm, how far the pupils trail the pointer and what the hover does. Unknown names are `normal`. |
| `Iris` | the style's | `blue`, `green`, `brown`, `hazel`, `grey`, `amber`, `red`, `violet`, `cyan` |
| `Lag` | the style's | seconds the pupils trail the pointer |
| `Seed` | 0 | moves the blinks and glances |
| `Width`, `Height` | 240, 120 | the canvas, in units |

Its blinks, glances and twitches are on a seeded schedule inside each
60 s round. Between them, with the pointer at rest, the frame promises
the host its picture holds until the next one (`steadyfor`, below), so
the engine sleeps through those frames. With no pointer signals at all
(`psanim sheet`, an offline render) a scripted pointer wanders round and
through the box, so a sheet shows the eyes looking several ways.

A parameter given as a string or a number is a number if it parses as
one, else a string (a string is never read as PostScript, so `"[SALE]"`
stays text). A catalog entry's
name-valued parameters (`/Theme /amber`) accept the string, because
PostScript compares a string and a name by their characters (checked in
Node: `Second: "sweep"` on the analog clock gives a different picture from
`"tick"` at the same moment). An array or object is passed as JSON and
arrives as an array or a dictionary: `params='{"Colour": [1, 0, 0]}'`,
or `psanim_param_json(h, "Grid", "[65, 5]")` from C (docs/wasm.md says
what it holds and its bounds).

A catalog clock with no panel behind it (`"Panel": 0`) floats on
whatever the page or desktop is. By default its unlit segments (or dots)
stay opaque in the theme's dim colour, which suits only a background
like the theme's own panel: dark ghosts on a light wallpaper, pale ones
under `paper` on a dark one. `"Unlit": 0.1` draws them in the lit colour
at a tenth of its opacity instead, a faint hint over any background, and
`0` hides them (`clock-digital`, `clock-ledsign`, and the `/led` look of
`automaton` with `/Ground /none`; on `clock-morph`, which has no unlit
segments, it is the opacity of the colons' dim half second with
`"Blink": 1`).

The other way, a widget tells the page what was pressed: a program
names shapes with `path /name hitregion`, and a press on one sends the
page `psanim-hit` with the name (`widgets-guide/web.md`, "Telling the
page what was pressed"; #78). The program hears it too: the same press
adds an event on the track `hit.NAME` (`/hit.deploy sinceevent`), at the
`click`'s time, for the topmost region only (#655), so a widget can
react to its own buttons. The macOS host's desktop windows add the
`hit.NAME` event too (they have no page to tell); other hosts ask the
engine the same way, with `psanim_hits` (`rust.md`).

## Time

A page has no end, and most movies have a duration. `time` chooses how
the page's clock (seconds since the widget opened) maps to movie time:

- **`loop`** (the default when the movie declares `/Loop true`): wrap at
  the duration. Events are on the movie's clock, so when it wraps the
  widget clears its event tracks; `eventcount` therefore counts events
  since the last wrap, not since the page opened. A widget that must count
  clicks for ever should take the count as a signal the page keeps.
- **`hold`** (the default otherwise): run to the end and stay on the last
  frame. Its movie time is frozen there, but the widget is still asked
  for a frame at its `fps` with the new `clock` signal, so a clock on the
  signal keeps the time past the movie's duration (#230); a held movie
  that reads neither the clock nor an input that changed sleeps in the
  engine (rule 3 below). An event lands at that same frozen time and
  `sinceevent` stays 0: a click ripple freezes instead of playing. Use
  `run` for a widget that reacts to events.
- **`run`**: seconds since open, past the declared duration. Its event
  tracks are never cleared, so each keeps its newest 100,000 events and
  counts the older ones (`eventcount` stays exact; [audio.md](audio.md),
  "Live feeds"). For movies
  that are written to be open-ended: the catalog clocks on a signal (held,
  they still follow the signal after their 24-hour duration, but any
  motion on the movie's own clock stops there) and the signal-driven
  pipeline (which declares one second when it is driven, so `hold` would
  freeze its spinning ring). A pure movie can be asked for any time, but
  what it draws past its end is up to the program: checked in Node at twice
  the duration, confetti, fireworks, pipeline, progress, testdots, spinner
  and fire all still draw a picture; other entries were not checked.

Reopening a widget (new `params`, a resize) keeps its clock, so a clock
does not jump, but starts the movie afresh: its events are gone.

A stateful movie as a widget renders forward from its last tick each
frame, which is cheap; when a `loop` widget wraps, it replays from its
first checkpoint.

## Sizing

The movie declares its size in canvas units. The widget fits its
element's CSS width (300 pixels unless the page sets one; the canvas
never sizes the element, or a 2x screen would grow it on every resize): scale = element width x device pixel ratio (at most
2) / movie width, clamped to [0.05, 2], so a 960-unit clock in a 476-pixel column renders at
952 pixels on a 2x screen. A `scale` attribute fixes it instead. A
`ResizeObserver` reopens the movie at the new scale when the width
changes by more than 15% (debounced 200 ms); smaller changes just stretch
the canvas. Height follows the movie's aspect ratio.

This is a design choice worth revisiting: a widget could instead receive
its box (`width` and `height` from the host, as a component does from
`place`), so a status light could reflow into a wide or a tall slot. The
engine already supports this inside a movie (`within`, components); what
is missing is a host-side override of `/Size` at open.

## Sleeping when nothing changes

Each animation frame the widget decides whether to draw:

1. **Off screen or tab hidden**: it stops its `requestAnimationFrame`
   loop altogether (`IntersectionObserver`, `visibilitychange`), and
   restarts when it becomes visible. Measured: zero frames drawn while
   scrolled out of view.
2. **Same frame, same inputs**: it computes the frame number at
   `min(fps attribute, movie /FPS)`, on the movie's clock for a `loop` and
   on the widget's own clock otherwise. If that has not changed and no
   input changed (a signal set from the page, the pointer, an event), it
   skips the frame. For example, on a 120 Hz display a 30 fps movie would
   draw one animation frame in four (the headless Chromium run drew about
   one in two). The `clock` signal does not count as a change (it changes
   every frame); a clock widget is woken by its own frame rate, so
   `fps="10"` on a digital clock is a cheap way to make it sleep 90% of
   the time. A held movie at its end is still woken at that rate, at its
   frozen time, for the clock signal (#230); rule 3 then puts one that
   does not read the clock back to sleep.
3. **The engine knows the picture would repeat** (issue #78): before
   rendering, the widget sets the frame's signals and asks the engine
   (`engine.unchanged(t)`, `Movie::unchanged_at`). If the last frame read
   no clock, or this is the same time, and every signal and event it read
   would read the same now, the frame is not rendered and the canvas keeps
   its picture. The demo page counts these as `unchanged`.
4. **The program promised a steady picture** (#215): a frame that reads
   the clock but knows it will not change for a while says so with
   `d steadyfor`: the picture stays the same for the next `d` seconds of
   movie time, as long as the signals and events it read do not change.
   Within the promise the engine treats the clock read as unchanged (and
   a `sinceevent` read too, until a new event lands); the inputs are still
   asked as in rule 3. Eyes that blink every few seconds promise until
   the next blink and sleep in between. The promise is the program's, so
   it is trusted: a frame that promises past a moment it moves would show
   a stale picture. It holds only forwards (a loop's new round draws
   again), and only at the top of the movie's own scene: inside a time
   scope or a component it cancels the frame's promise.

### How the engine knows (read tracking)

psanim owns every word that reads the clock or the host's inputs, so it
records the reads as the frame runs (`crates/psanim/src/reads.rs`):

- **The clock.** `now`, `progress`, `globaltime`, `frame`, `stepnow`,
  `signaltime`, `realtime`, a time scope that decides by the time what
  runs (a reel's clip, a storyboard's beat, `sequence`), a component's
  clock, the particles, `wiggle` and the other words that read the
  moment all go through a few accessors of the engine's context, which
  set one flag. The clock fields are private to that context, so a new
  word that reads them goes through an accessor or does not compile.
  `span` and `duration` are lengths, not reads of the clock. Opening a
  scope that only shifts or bends the clock (`delayed`, `timescaled`,
  `looped`, `pingpong`, `reversed`, `globally`) is not a read; reading
  the time inside it is. Inside `attime` and `timewindow` the time is
  given, not the clock's, so reading it there is not a read of the clock
  either (#181).
- **Windows.** `during`, `after` and `before` in the movie's own scene
  keep only whether their window is open, as placing does: a still body
  sleeps until the window opens or closes. Nested in another scope or
  inside a component they read the clock.
- **Placing a component** in the movie's own scene keeps only whether the instance is drawn (before its `/At`, past its end), not the clock: its own reads count, so a still instance sleeps (inside a time scope or another component, placing reads the clock).
- **The inputs.** `signal`, `signalfloor`, `signalclamp`, `signalago`, `signalat`, `signalseries`,
  `signalbetween`, `hassignal`, `sinceevent`, `eventcount`, `eventtime` and
  the tempo words on an event track are each
  kept with the answer they gave (a series with every reading, compared
  exactly), up to 4096 different reads a frame: a read already kept with
  the same answer (a loop going round a few signals) is kept once.
  `signalfloor` keeps the value rounded down to its step, so a clock
  showing whole seconds reads a new value once a second though the host
  sets the signal every frame. `signalclamp` keeps it exact inside a
  window of each step and at the window's edge outside it (#420), so a
  ticking second hand reads a new value while it ticks and the same one
  until the next second. To decide, the engine asks each again, against the signals and
  events as they are now and at the new time, exactly as the word would.
  So `/build signal` on a held value answers the same at any time;
  `/click eventcount` stays the same until a click lands, and `/click 0
  eventtime` is "never" until then; `/click
  sinceevent` stays at "long ago" until the first click and then moves
  with time; a recorded track (`record_signal`) read between its readings
  moves with time.
- **State.** A stateful or persistent movie also has to be at the same
  tick (its state is what its steps made of it). What the ticks read
  (the `step`, a persistent movie's painting) is not kept: they ran at
  their own times and a frame at the same tick runs none of them again,
  so only the frame's own drawing is asked (#211).
- **A settled simulation** (#358). A stateful movie's step that knows
  the ticks after it change nothing shown (a physics world whose balls
  all rest) says `stepsettled`. The reads of the tick a frame shows are
  then kept, and a frame at a later tick is unchanged when they answer
  as before at the time of every tick since (each tick asked once) and
  the drawing's own reads do: the board
  at rest sleeps, and a click the step reads (`/click eventcount` in
  every tick) wakes it. The engine believes the promise only after two
  frames drawn under it at different ticks came out the same picture, so
  a step that promises while its picture moves keeps drawing. Nothing is
  skipped: the frame that wakes runs every tick up to its time, those the
  host slept through on the inputs it slept on (a held signal set since
  then is read only by the ticks after it). A test
  (`crates/psanim/tests/settle.rs`) drives a host that draws only when
  the engine says the frame changed against a movie that draws every
  frame, and checks the pixels match at every frame.

Anything unknown is a change: no frame drawn yet, a failed frame, a
poisoned movie, a frame that read more than 4096 different inputs. Motion blur is
covered (each sample's reads are asked at that sample's time). A test
(`crates/psanim/tests/sleep.rs`) renders anyway every time the engine
says a frame is unchanged and checks the pixels are equal, on small
movies that read each kind of input, on the build light, and on every
catalog entry on its own clock and driven by a `/Signal` held still on
some steps (clock-analog, clock-digital, clock-morph, gauge, pipeline
and testdots then sleep; the rest read the clock and never do).

Measured (20 s each, 2a1c532 against this change). On the demo page
(`web/widgets.html`, Chromium driven by Playwright) the pipeline
widget, resting on its `build` signal, rendered 600 frames before and 0
after (529 frames the engine said would repeat); during a passing run
(8 s) it rendered 284 before and 179 after, and 5 s after the run ended
150 before and 0 after. The clocks, the pointer toy and the spinners
read the clock and render as before. In the macOS host (`--timer
--stats`, fixed feeds) the green build light at 15 fps rendered 297
frames before and 1 after (`hosts/macos/README.md`).

Clocks (#181), measured in the macOS host (`--timer --stats`, 30 fps,
seven clocks on the `clock` feed in one process, 59 s from 5 s after
launch, 22d6aa8 against this change), frames drawn a second:

| Clock | Before | After | Pixels changed, before |
|---|---|---|---|
| `clock-digital`, seconds, no blink | 29.5 | 1.00 | 1.0 |
| `clock-digital`, blinking colons | 30.0 | 2.00 | 2.0 |
| `clock-digital`, minutes, no blink | 30.0 | 0.02 (one a minute) | 0 |
| `clock-ledsign`, `/Scroll 0` | 30.0 | 1.00 | 1.0 |
| `clock-ledsign`, scrolling | 30.0 | 30.0 | 14.0 |
| `clock-analog` | 30.0 | 30.0 | 7.7 |
| `clock-morph` | 30.0 | 30.0 | 19.0 |

After, none of the frames drawn had the same pixels as the one before:
each was a visible change, and each still clock drew as many as its
picture changed before.

The analog and morphing clocks (#420), measured in the macOS host
(`--timer --stats`, 30 fps, six clocks in the menu bar on the `clock`
feed in one process, 59 s from 5 s after launch, 3fc2b16 against this
change), frames drawn a second, and of them how many had the same pixels
as the one before:

| Clock | Before: drawn, same | After: drawn, same |
|---|---|---|
| `clock-analog`, ticking | 29.07, 19.24 | 4.90, 0.12 |
| `clock-analog`, `/Second /none` | 29.98, 23.44 | 0.98, 0 |
| `clock-analog`, `/Second /sweep` | 29.98, 0.93 | 30.00, 0.93 |
| `clock-morph` | 29.98, 10.97 | 18.95, 0 |
| `clock-morph`, blinking colons | 29.98, 10.97 | 18.95, 0 |
| `clock-morph`, minutes | 29.98, 29.66 | 0.31, 0 |

They read the clock with `signalclamp`: the analog clock exactly for the
tick's 0.12 s (the minute and hour hands step when the second turns,
glide a little during the tick and stand for the rest of the second), the morphing clock exactly while a digit melts.
Before, the ticking analog clock had about 10 frames a second with new
pixels, most of them its minute hand gliding by a fraction of a pixel;
now its hands step once a second, at the tick. 0.12 frames a second
had the same pixels: in offline renders on the signal, that is the first
frame past the tick when the frame before it fell just short of the
tick's end, where the overshoot has settled. The morphing clock draws the same pictures as
before (byte-identical renders on the signal), and only those. A sweep
moves all the time and draws every frame.

What it relies on: a frame is a function of its time and inputs, which
is the contract of a pure movie. A frame that reads a file, or keeps
state in global VM from one frame to the next, is assumed unchanged when
those change. Skipped frames print nothing: a frame the host skips runs
no PostScript, so it adds nothing to `psanim_output` (`take_output`)
and no text warnings; a host that shows the output sees it only from
frames it drew. A movie that prints every frame for a log should not
expect a line per tick from a sleeping widget.

A sleeping movie gives back its spare layer pages once they pass 8 MiB
(a screen-sized canvas holds a few), so many widgets resting in one
process do not each hold their layers' worth; smaller ones stay, so a
clock that wakes once a second allocates none.

What it does not do:

- **Clocks that move all the time draw at their fps.** The `clock`
  signal is set to the second with its fraction every frame. The digital
  clock and the LED sign with `/Scroll 0` read it with `signalfloor`, as
  finely as they show it, so they draw once per visible change (#181);
  the analog clock reads it exactly only during its tick and the
  morphing clock only during its melt, with `signalclamp` (#420): in the
  macOS host at 30 fps, see the measurements above. An analog clock
  with a sweeping second hand and a scrolling LED sign move all the
  time and draw at their `fps`. On the movie's own clock (no `/Signal`)
  the clocks draw every frame.
- **Comparing pixels after rendering** costs the render and saves only
  the copy to the canvas. The macOS host does it anyway, so an identical
  image is never set on the menu-bar button.

## Sandboxing and budgets

What a widget can do is what a psanim program can do (`docs/security.md`):
no file writes, no network, no wall clock (the clock comes in as a
signal), and in the browser no file reads beyond PSCat's built-in
libraries. Each frame has a step budget (the engine's default of 50 M
steps from `web/psanim.js`), and a frame over budget is an error shown
on the widget, not a hung page. Steps do not count the engine's native
work (drawing, blur, particles), and the browser engine has no clock, so
the step budget alone can let a frame run for seconds. In a Worker the
widget's `timeout` covers that: the page terminates the Worker. On the
main thread (`thread="main"`, or a browser without Workers) a frame
within budget still holds up the page while it runs.

Each widget instantiates its own copy of the module (the compiled code is
shared, the memory is not): 12 to 18 MB per widget measured. Seven widgets
on the demo page cost about 100 MB. Two ways down, neither built:

- **One engine, many movies.** The wasm state holds one `Movie`; holding
  a table of them by handle would let every widget on a page share one
  instance (and its fonts and libraries, which are most of the memory).
- **One Worker for every widget**: rendering all of a page's widgets in
  one Worker would share the engine as above, but a runaway widget could
  then only be stopped by terminating the others with it. Built instead:
  a Worker per widget (above), which keeps that isolation and costs a
  module instance each, as before.

## Which layer owns what (issue #162)

**The rule.** A feature goes to PSCat if a host with no timeline would
need it: a NeWS-style widget, a PostScript program with inputs that is
redrawn when they change. It stays in psanim if it involves time, scenes
or the catalog. It goes to the host if it touches the OS or the page:
clocks, pointer, visibility, feeds, threads, processes. PSCat's
`pscat::host` knows nothing about animation (`docs/DEVELOPMENT.md`, decision
7). Widgets need nothing new from PSCat to exist.

What PSCat has was read for this comparison at commit `92dbb728` of its
`main`, when psanim still pinned a commit (`ef600eeb`; of the files cited
here only `font.rs` differed between the two). psanim now takes PSCat from
crates.io, and `Cargo.lock` has the version. What a widget host needs is
there:

- **Host API** (`src/host.rs`): `register_operator` (it can also replace
  a built-in, which is how psanim overrides `showpage`, and until #170
  `realtime`),
  `pop_value`/`push_value`/`lookup`/`define_value`,
  `current_path`/`set_current_path` (user space), `error_details`,
  `set_interrupt`, `add_virtual_file`, `draw_page`.
- **Sandbox**: no write roots by default (`src/write_roots.rs`), read
  roots, and `Limits` for steps, wall time and memory (`src/limits.rs`).
  Wall time is not enforced in wasm, which has no clock. The memory limit
  counts the whole process heap through a global `TrackingAllocator`
  (`src/memtrack.rs`), not one interpreter's share. The PostScript
  `realtime` and `usertime` read the wall clock (`src/ops/level2.rs`).
  psanim replaces both with movie time, so "no wall clock" is a psanim
  rule, not a PSCat one. (Since PSCatLabs/pscat#1566 a host supplies the
  clock with `set_clock_source`, which psanim uses from #170.)
- **Panics**: `catch_unwind` appears only around third-party font and
  JPEG parsers (`src/guard.rs`, crate-private) and in the MCP server's
  tool calls. Since pscat#1560 (in psanim's pin since #170) a panic
  inside a run returns `PsError::Panicked` and poisons that `Interp`
  instead of reaching the embedder.
- **Threads**: an `Interp` holds `Rc` values, so it is not `Send`: it
  stays on the thread that made it (a thread can hold several).
  `docs/pscat-integration.md` notes a panic when an `Interp` is dropped
  during thread-local teardown; PSCatLabs/pscat#1404 is closed, not
  rechecked here.
- **Shared data**: the bundled font faces are parsed once per process (a
  static `OnceLock` in `src/font.rs`). The 12 to 18 MB per widget
  measured above is one wasm module instance per widget, a psanim-wasm
  matter (#78), not a PSCat one. Not measured: what each interpreter's
  setup costs natively.
- **Hit testing**: `infill`, `instroke`, `inufill` and `inustroke` test a
  point against a path. Text runs (`src/textrun.rs`) record what `show`
  drew, but only for the SVG and PDF exporters. A host accessor for a
  raster render was not found (not checked further).
- **C ABI**: `src/wasm.rs` (`ps_begin`, `ps_step`, `ps_pixels`, ...)
  keeps one interpreter in a `thread_local` and runs one program once,
  stepped or whole. It has no handles and no call to run a procedure
  again with new inputs.

| Part | Owner | Why |
|---|---|---|
| Program model: a program with inputs, redrawn on demand | PSCat (convention), psanim (movies) | Redrawing with inputs is general. Time, scenes, tweens and `step` checkpoints are animation. |
| Inputs: named values the program reads | psanim today. PSCat only to standardise | Any host can provide them now with `register_operator`/`define_value`. `sinceevent` and `eventcount` read time, so they stay in psanim. |
| Hit regions: which named path holds a point | PSCat (`hitregion`, the query, pscat#1565), psanim (the frame's regions, `Movie::hits_at`, `psanim-hit`, #78) | It is geometry of one paint, as useful to a static form as to a movie. psanim wraps PSCat's operator so a frame's regions are its own and a moving motion tags none. |
| Host ABI: open, set input, render into RGBA, by handle | psanim (#160, `crates/psanim-ffi`) for movies. PSCat for a widget without psanim | PSCat's ABI has one global program and no inputs. |
| Panic containment | psanim (#159), and PSCat since PSCatLabs/pscat#1560 (used from #170) | Every embedder that runs a program for hours needs it. #159 guards psanim's own entry points either way. |
| Sleep and wake | psanim (which time words and signals a frame read: `Movie::unchanged_at`, #78). Host (visibility, display link, asking before each frame) | psanim owns the time words and `signal`, so it records their reads itself. PSCat needs nothing here. |
| Sandbox and budgets | PSCat (roots, limits, interrupt). Host (Worker or process boundary, wall-clock timeout in wasm) | Already general. Gaps: a per-interpreter memory count, and the wall clock being readable by default. |
| Text and accessibility | PSCat (text out of a render). psanim (a declared `/Label`). Host (ARIA, live region) | What a paint drew as text is a fact of the paint. What to announce is the author's choice. |
| Sizing | psanim (`/Size` override, #78). Host (the box) | PSCat already takes a page size when an interpreter is made. |
| The catalog and composition | psanim | Entries are movies with parameters and components. |

### What PSCat would add for a NeWS-style widget without psanim

Missing today, for a widget written against PSCat alone:

1. A handle-based C ABI over `Interp`: open a program, define a value, call a named procedure, read RGBA, close. The wasm ABI does not cover this.
2. Text out of a raster render: the strings shown, with their device boxes, for a screen-reader label.

Possible today through the host API; the ask is a standard form, so
every host does not build its own:

3. A documented convention for interactive programs: a named procedure, for example `/redraw`, that the host calls after setting inputs with `define_value`, plus an example.
4. Hit regions: an operator that tags the current path with a name while painting, and an `Interp` query for which tag holds a device point (built on `infill`).
5. A sandbox switch that makes `realtime`/`usertime` read a clock the host supplies, instead of each host replacing the operators. Done: `Interp::set_clock_source` (PSCatLabs/pscat#1566), which psanim uses since #170.

These would help psanim but are not needed for it to work:

6. Panic containment at the `Interp` boundary: a run that panics returns an error and leaves the interpreter poisoned. Done (PSCatLabs/pscat#1560); psanim maps it to kind `panic` since #170 and keeps #159's guard as a second line.
7. A memory limit per interpreter, instead of the whole-process `TrackingAllocator` count.
8. Cloning an interpreter after its setup (libraries loaded, prelude defined), so many widgets do not each repeat it. Not measured whether setup cost matters.

### A third repository, `pswidget`?

The owner asked whether the widget framework should live in a repository
of its own, depending on psanim (and through it PSCat) by git pin, as
psanim then depended on PSCat.

- **Would move**: `web/widget.js`, `web/widgets.html` (`web/drivers.js`,
  `web/widget-core.js` and `web/widget-worker.js` are the player's too
  since #6, so they stay or are copied), most of this note (the host
  channels, time policies, sizing, sleep rules and the desktop sketch),
  and `hosts/macos/` (#161) with its feeds config. Possibly
  the native static library (`crates/psanim-ffi`, #160), since only
  hosts use it.
- **Must stay in psanim**: `Movie::push_event` and `clear_events`,
  signals and parameters, the panic guard (#159), `crates/psanim-wasm`
  and `web/psanim.js` (the player uses them too), the catalog, and any
  engine work for sleep (read tracking) or hit regions. Most widget
  features touch both: a hit-region change is an engine word plus a host
  event, so it would be two PRs in two repositories.
- **Pins and releases**: pswidget would pin psanim in `Cargo.lock` (Rust
  hosts) and copy a built `psanim.wasm` plus `psanim.js` for the web,
  which is a second artifact to version by hand, unless the web part takes
  the npm package.
  psanim names PSCat by crates.io version (`0.8.0`, so any 0.8.x), and
  Cargo ignores a dependency's lockfile, so pswidget's own lock could pick
  a later 0.8.x psanim never tested, unless pswidget pins PSCat too. Each
  change that crosses the boundary means moving pins, and pswidget's CI
  would build psanim's wasm (today the Pages and release workflows do,
  and CI's `wasm-smoke` job, which also runs the Node smoke test and the
  widget page's checks in a browser). `README.md`, `docs/wasm.md`,
  `docs/DEVELOPMENT.md`, `skills/psanim/references/modes.md` and
  `scripts/build_site.py` refer to the widget files and would need links.
- **Cost**: another pin to move, cross-repo changes for most features,
  and a third set of docs and CI. The gain is a smaller psanim and a
  boundary that keeps the host ABI honest.

**Recommendation: not now. Split when two things are true:** the C ABI
(#160) and the menu-bar host (#161) have shipped, and a host change can
land without an engine change. A reasonable test is three widget PRs in a
row that touch only `web/widget*` or `hosts/`. A Swift package with its
own build is also the natural first piece to move. Until then, keep the
hosts in `hosts/` and `web/widget*` in this repository, so that one PR
can change the engine and the host together.

## Brainstorm: NeWS on steroids

NeWS ran PostScript inside the window server: each window was drawn by a
PostScript process that also handled its own input, and the client sent
it programs rather than pixels. Widgets written in PostScript, drawn by
PSCat, animated by psanim and composed from the catalog could go further.
What that system would need, beyond this first step:

- **Hit regions and output.** A widget draws paths; it should be able to
  name some of them (`/deploy { ...path... } hitregion`) so the host can
  report which region a click landed in, both as an event to the program
  (`/deploy sinceevent`) and as a DOM event to the page
  (`psanim-hit` with the name). That is the widget talking back without
  breaking purity: hit regions are a function of the frame, like pixels.
  Built (#78, #655), in PSCat's form, `path /deploy hitregion`, the
  event to the program being `/hit.deploy sinceevent`.
- **Composition across widgets.** Today a widget is one movie. The
  catalog's components already compose inside a movie (`place` with a
  box). A dashboard could be one movie placing many entries, each fed by
  its own signals (namespaced: `ci.build`, `weather.temp`), so a layout
  change is a PostScript edit, not a page edit.
- **Durable state, kept outside.** A to-do widget needs memory. Keep the
  program pure and give the host a small store: the program declares
  named values it would like kept, the host persists them and feeds them
  back as signals or parameters. State changes become events the program
  emits through hit regions. This keeps every frame reproducible from
  (time, inputs, stored values).
- **Text input.** Keys arrive as events today, with the last key code as
  a signal. Real text fields need the host to own the string (and IME,
  accessibility) and pass it as a parameter or as a text signal
  (`textsignal`), which a page sets with `setText` and a native host with
  `psanim_set_text`.
- **Accessibility.** A canvas is opaque to screen readers. A widget
  should declare its text alternative (`/Label (Build: tests failing)`),
  computed per frame like everything else, and the host should mirror it
  into `aria-label` or a live region.
- **Scheduling across many widgets.** One Worker (or one desktop
  process) rendering dozens of widgets needs a scheduler: frame rates,
  wake rates and dependency tracking decide who draws this vsync, and a
  per-widget budget decides who gets throttled.
- **Trust.** NeWS trusted its clients. Here, widgets from strangers are
  the point (a catalog anyone can publish to), so the sandbox must hold:
  no wall clock, no network, no files, budgets on every frame, and an OS
  boundary (a Worker, a separate process) around the interpreter.
- **Sharing the engine.** One interpreter's worth of fonts and libraries
  shared by all widgets (above), and the catalog's components compiled
  once.
- **Network data without network access.** Weather or CI status comes
  from a host-side fetcher that turns a JSON feed into signals; the
  widget declares which feeds it wants and never sees a URL.

## A desktop host: the macOS menu bar (issue #161)

`hosts/macos/` holds the menu-bar variant of the desktop host:
`psanim-menubar`, Swift and AppKit in code, built with SwiftPM alone (the
Xcode command-line tools, no Xcode project). It links `libpsanim_ffi.a`
and has no Dock icon. `hosts/macos/README.md` covers building, running,
the config format and what was run. In short:

- **Shape**: one `NSStatusItem` per widget, showing the frame. With
  `template: true` the frame is a template image: brightness becomes
  opacity (against the frame's brightest pixel, or as drawn with
  `"brightness": "drawn"`, for the visualizers) and the button's cell
  tints it for a light or dark bar. Either way it is shown in a
  layer over the button, which spares AppKit a snapshot of the button
  for each of the item's off-screen replicants (#273, #407). A click opens an `NSPopover` with the same
  widget at a larger size, on its own movie handle. Each handle has a
  serial queue of its own, since the library's calls block.
- **Clock**: one display link (`NSView.displayLink`, macOS 14) on the
  first item's view paces every widget. The skip rules are those of the
  web element: frame number at `min(fps, /FPS)`, feed changes as inputs,
  the clock signal not counted, one frame in flight. A surface whose
  window is occluded is not ticked. Sleep, display sleep, screen lock and
  a session switch pause the display link and the feeds. Before each
  frame the surface sets the signals and asks the engine
  (`psanim_unchanged`) whether the frame would repeat the last picture;
  if so it is not rendered. A frame whose pixels equal the last one's is
  not set on the button.
- **Inputs**: a JSON file (`~/.config/psanim/widgets.json` or a path)
  names each widget (a catalog entry or a program file, params, sizes)
  and each signal's feed. A feed is the system clock, a shell command
  polled every N seconds, an HTTP endpoint with a key path into its
  JSON, or the machine itself (`system`, issue #175): CPU (all cores,
  and each core), memory used and pressure, network bytes a second in
  and out, and the battery, read through Mach host statistics, sysctl
  and IOKit every second, not by running a command. Or sound (`audio`,
  issue #176): the microphone or a sound file, analyzed into the audio
  contract's signals (`audio.level`, `audio.band.0`..`15`, `audio.onset`;
  [audio.md](audio.md)) and recorded 100 times a second, with the
  waveform banks `audio.wave.l` and `audio.wave.r` set before each frame. A word that
  a command or an address answers is turned into a number by a `map`. A
  feed can be recorded:
  each reading is given to the movie with its time
  (`psanim_record_signal`), so `signalago` and `signalbetween` read the
  past, and a panel opened later is given the last 300 readings. The
  host also sets `sampletime`, the time of the newest reading: a window
  counted back from it reads no clock, so a sparkline is redrawn when a
  reading comes and sleeps in between. The pointer reaches desktop
  windows (below); keys reach no widget.
- **Errors**: a failed load or frame shows a red glyph with the error in
  the tooltip and the panel. After `timeout` or `panic` the movie is
  reloaded, after `limitexceeded`, `interrupt` or `busy` a frame is
  retried, waiting 2, 4, 8 ... up to 60 s. After three `timeout`s in a
  row a surface gives up, since each leaves an abandoned worker thread
  and the library allows 64. The other widgets carry on. A feed command
  runs in a process group of its own, killed whole at its timeout.
- **Isolation** is the library's: a thread per handle, a budget per call,
  and a panic contained and the movie poisoned. Widgets from untrusted
  sources would still belong in a separate process (an XPC service).
  That is not built, and neither is a WidgetKit extension.
- **On the desktop** (issue #203; a **preview** in 0.2.0: the controls and
  the positions file may change): a widget's `place` can be `desktop`
  (a window just above the desktop's icons, below every other window),
  `floating` (above other windows), or either with `menubar`. The window
  is a borderless, non-activating `NSPanel`, one per widget, transparent
  around the movie's pixels and without a shadow unless `shadow` asks, on
  every Space unless `spaces` is `current`. Command-drag moves it, and a
  plain drag too when the movie reads no pointer input (the host asks
  `psanim_frame_reads` what each frame read: once one reads `mousex`,
  `mousey`, `mousedown`, `hover`, `click` or a `hit.NAME` track, a plain
  drag is the movie's for good); an edge or corner drag (a band of up to 11 points, with
  resize cursors; Command shows a faint outline and a corner handle) or a
  Command-drag from the bottom-right resizes it,
  keeping the movie's shape unless `resize` is `free` (or `fixed`: no
  resizing). While a resize is under way the last frame is shown scaled;
  when it pauses the movie is opened again at the new pixel size, so it
  is drawn 1:1. The position, size, a lock, whether it is hidden and
  whether it is kept in front are remembered per widget name in
  `~/Library/Application Support/psanim/desktop-widgets.json`,
  and a window is kept on a screen when displays change. A click reaches
  the movie as the `click` event, a click on a hit region also as its
  `hit.NAME` event, and the pointer as `mousex`, `mousey`,
  `mousedown` and `hover`, as `<psanim-widget>` gives them; a loop's new
  round clears the events. Every surface (the menu bar, the panel, a
  window) also records the pointer anywhere on the screen as `pointerx`
  and `pointery` ("The pointer anywhere", above). Reading `pointerx` does
  not make a plain drag the movie's; reading `click` does, so a widget
  such as `eyes`, which startles at a click, moves with a Command-drag. `click_through` makes the window ignore the
  mouse. Right-click gives Open Panel, Lock or Unlock Position, Keep in
  Front (floating above other windows or on the desktop below them, at
  once, overriding the window part of `place`), Hide, Show Hidden
  Widgets and Quit. A hidden widget stays hidden across relaunches until
  Show Hidden Widgets (in a menu-bar item's right-click menu and panel,
  and in a shown widget's menu) brings it back; with no widget in the
  menu bar and every window hidden, the app shows a menu-bar item of its
  own for that, so it never runs with no way back. Pacing, sleep and pausing are the menu-bar
  item's, and a window that is covered is not drawn.

What was run: `swift build`, `swift test` (feed parsing, config, the
pacer's rules, the recovery policy), and a headless `--render-once` that
renders every widget through the app's own path to PNG. It rendered a
runaway widget (stopped at its 300 ms budget, error glyph drawn) and,
after it, the clock and the build light in its three states. The app
itself was launched in the background with the screen locked. It
detected the lock and paused, so the display link was never seen to
tick. With a diagnostic timer in place of the
display link it ran for 15 s through the runaway widget's repeated
failures, and the clock drew about two frames a second. No one has looked
at it in a real menu bar yet: its legibility, flicker and the popover
are unverified. In CI, the `ffi-macos` job builds the host, runs its
tests and the self-test, on every push to `main` or a release branch
and every manual run, and on a pull request that can change the FFI,
the host or the engine.

The **system monitor** (`hosts/macos/widgets/monitor.ps`) is the first
widget on the `system` feed: in the menu bar a CPU sparkline and the
share as a number (a template image); in the panel, cards for the CPU
and each core, memory, the network and the battery, drawn with the
pkchart words the catalog's `stat` and `gauge` are made of.

The **audio visualizer** (`widgets/visualizers/bars.ps`) is the
widget on the `audio` feed: sixteen bars in the menu bar, and in the panel
coloured bars with falling caps, the level and a beat light. It reads
only the audio contract's names, so it runs unchanged from a `--signals`
CSV. The visualizers live in `widgets/visualizers/`, outside any host,
and share the words of the pkaudio library
([Writing a visualizer](widgets-guide/writing.md#writing-a-visualizer)).

The **build light** is a program file (`hosts/macos/widgets/build-light.ps`),
not the catalog's `status` entry by name: `status` takes its signal names
as an array, which a host cannot pass, and shows the value as a number.
It draws with the same pkchart words and thresholds (one lamp in the menu
bar; in the panel a card with the lamp and the state in words).

### Full screen (issue #309)

Any widget can be shown in a borderless window the size of one screen:
**Full Screen** in its menu-bar item's or desktop window's right-click
menu or its panel, or `--full-screen NAME [--screen N]` at launch
(`./play-visualizer.sh -f` for a visualizer). It is one more surface of
the widget, on its own movie handle with the panel's parameters, fed
from the widget's feeds, so an audio feed is opened once and shared with
the menu bar, the panel and a desktop window, which keep running (only
the menu bar was run beside it). It gives the movie the screen's shape
as its `Aspect` param (#352): a visualizer that declares `/Aspect 2 param`
is laid out to the screen and fills it; any other picture keeps the
movie's shape, letterboxed on black. Escape closes it;
the pointer hides after two seconds still; when another app becomes
active the window drops to the normal level. `hosts/macos/README.md`
("Full screen") has the details and
[the guide](widgets-guide/mac.md#full-screen) the user's view.

**The size it is drawn at.** The visualizers were written for a 360 by
180 panel, and their cost grows with the pixels. `psanim bench --threads 1
--width W` (over the fixture `widgets/visualizers/fixture/music.csv` as
#482 left it, its default 48 frames, median ms a frame; Apple M4, load
average 2 to 2.4, 2026-12-12) at 360 by 180, 1440 by 720 and 2880 by
1440, the fitted size of a 2:1 visualizer on a 3440 by 1440 display
(ranges are two runs; one number, the two agreed to within 0.1 ms or 5%):

| Visualizer | 360x180 | 1440x720 | 2880x1440 |
|---|---|---|---|
| bars | 0.37 | 0.66 | 1.2 to 1.3 |
| spectrum | 2.7 | 4.2 | 9.3 to 12.7 |
| fire | 2.4 | 6.1 to 6.3 | 21 |
| ridgelines | 3.5 | 9.7 | 25 to 28 |
| synthwave | 1.2 | 8.0 to 8.5 | 28 |
| neon | 2.0 | 9.6 | 29 |

At 2880 by 1440, in two more runs of every visualizer the same way, neon
was 29.4 and 30.5 ms, showcase 27 and twiddle 25.5; synthwave and
ridgelines 25 to 28; fire 21; fractal, ink, lasers and starfield 14.8 to
16.7; waterfall, spectrum and orrery 8.5 to 10.7; the other seven 1.2 to
6.3. The same session over the fixture before #482 (whose kick had no
bass), table's rows only, came within 0.6 ms of these at every size (the
nearest run on one fixture to the nearest on the other), and the largest
gaps between two runs were on one fixture each (neon 29.8 and 41 ms on
the old, spectrum 9.3 and 12.7 on the new), so the fixture's change did
not move them. An earlier table, on the files before #329 and #429 and
on a loaded Mac (load average 8 to 28), read more: up to 18 ms for
spectrum, 64 for synthwave and 193 for neon at 2880 by 1440, with
twiddle, ink, lasers, starfield and orrery past 30 ms in one run or
both. The host's figures below for ridgelines predate #429.
Several cannot hold 30 frames a second at full size, so the host chooses
the size: the fitted size in the screen's pixels, at most 2880 by 1440
pixels' worth (a 5K display starts there too) and 4096 a side, and
whenever the median render time of 30 frames (after the first 10 at a
size) is over three quarters of a frame (25 ms at 30 fps), three quarters of that on each side, down to 360
pixels on the short side. Core Animation scales the picture up to the
window. Sizes only go down while the window is open, and the app says
each step on stderr. `--full-screen-native` turns this off, for
measuring.

**Measured in the host** (Apple M4, macOS 27.2.1, one 3440 by 1440
display at scale 1, not Retina; load average 3 to 5). Each run: the
visualizer's widget in the menu bar (40 by 20, template) and full screen,
reading Maple Leaf Rag from a file with `"play": false`, `--timer
--stats` with the screen locked, CPU from `ps -o time` from 10 s to 40 s
after launch, ms from `--stats` (median of the 30 one-second means). The
screen was locked, so macOS counted the window as covered and drew
nothing of it: `--timer` makes the full-screen surface render anyway.
These are the costs of rendering a frame and handing it to Core
Animation, not of compositing it on a display.

| Visualizer | Size (auto) | Render ms | Full-screen fps | CPU | Native 2880x1440: render ms, fps, CPU |
|---|---|---|---|---|---|
| bars | 2880x1440 | 2.5 | 30 | 29% | 2.5, 30, 29% |
| spectrum | 2880x1440 | 13.0 | 30 | 65% | 12.9, 30, 64% |
| fire | 2880x1440 | 20.6 | 30 | 84% | 20.7, 30, 84% |
| ridgelines | 2160x1080 (1 step) | 16.9 | 30 | 74% | 25.6, 30, 102% |
| synthwave | 2160x1080 (1 step) | 19.4 | 30 | 80% | 33.0, 21, 91% |
| neon | 2160x1080 (1 step) | 22.6 | 30 | 86% | 37.0, 16.5, 79% |

CPU is the whole process's share of one core, menu-bar view, audio
analysis and all; the same widget without the full-screen window used 18
to 24%. Neon, the most expensive, cannot hold 30 fps at 2880 by 1440
(16.5 fps), nor can synthwave (21); with one step each holds 30 at 2160
by 1080, scaled up by a third. Ridgelines held 30 at full size here but
with its render over the budget, so it steps too. Before the 10-frame
warm-up was added, neon stepped three times, to 1215 by 607, on the slow
first frames after each reopening. Making the `CGImage` costs nothing
measurable (no copy), and the main thread's part (comparing with the last
frame, setting the layer) was 0.06 to 0.5 ms a frame. Under the lock the
app was never made active (it says so on stderr), so whether Escape
reaches the window when it is opened from Terminal is not known.

**Not a status item.** #273 found each picture set on a status item
costs 7 to 12 ms of CPU, almost all in AppKit's replicant. An ordinary
window has none of that. Subtracting the run of the same widget without
the full-screen window, a full-screen picture costs about its render
time and no more: bars 2.3 ms of CPU a picture (6.8% of a core over 30
a second, first runs) against 2.3 ms of render, spectrum 13.3 against
12.9, synthwave at 2880 by 1440 32.1 against 32.0. That is with the window
in sRGB, the frames' colour space. Before that, Core Animation converted
each frame to the display's colour space on the main thread as it was
set, 4 to 11 ms a frame at 2880 by 1440 in some runs (a `sample` showed
`CA::Render::copy_image` and a vImage colour conversion). Under the lock nothing was
composited, so what the window server spends showing the frames, and
whether the display link keeps 30 fps on the full-screen view, were not
measured.
