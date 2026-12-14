// <psanim-widget>: a psanim program that keeps running in a page.
//
//   <script type="module" src="widget.js"></script>
//   <psanim-widget entry="clock-digital" params='{"Signal": "clock"}'></psanim-widget>
//   <psanim-widget src="status.ps" fps="10"></psanim-widget>
//
// A widget is a movie plus live inputs. Where <psanim-player> plays a film
// with a scrubber, a widget has no controls and no end: it runs from the
// moment it opens, on the page's clock, until it is removed.
//
// Attributes
//   src      URL of a .ps program; or
//   entry    the name of a catalog entry (`psanim catalog` lists them)
//   params   JSON object of the program's `param` values, given at open:
//            '{"Theme": "amber", "Signal": "clock"}'. A string or number is
//            a number if it parses, else text; an array or object is an
//            array or dictionary (docs/wasm.md). Nothing in a value is run.
//   time     how the page's clock maps to movie time:
//              loop  wrap at the duration (the default for a movie that
//                    declares /Loop true)
//              hold  run to the end and stay there (the default otherwise);
//                    the clock signal and the inputs still reach it
//              run   seconds since open, past the declared duration (for a
//                    movie written to be open-ended)
//   fps      the most frames a second to draw (default: the movie's /FPS)
//   scale    pixels per canvas unit (default: fit the element's width, at
//            most 2). Changing it reopens the movie at the new size, so a
//            page can cap the render size of a widget it shows large
//            (web/visualizers.html does)
//   fill     the widget fills the box the page gives it (its CSS width and
//            height; 100% of its container's by default, 2:1 when the
//            container has no height of its own), and gives the movie the
//            box's shape: a movie that takes `/Aspect` (a visualizer: docs/
//            widgets-guide/writing.md, "The shape") is given the box's width
//            over its height as its `Aspect` param, and opened again when
//            the box's shape changes (0.3 s after a resize stops), so it lays
//            itself out to fill it. A box of the movie's own shape gives none,
//            and an `Aspect` in `params` wins. A movie that takes no `Aspect`
//            is not opened again for a new shape (a stateful one would start
//            over): it keeps its own shape, centred in the box. A picture
//            within 1% of the box's shape is stretched over the whole box.
//   wasm     URL of psanim.wasm (default: beside this file)
//   thread   worker  render in a Worker of its own, off the page's main
//                    thread (the default where the browser has
//                    OffscreenCanvas and module Workers)
//            main    render on the page's main thread
//   timeout  the longest, in milliseconds, opening the movie or drawing one
//            frame may take in a Worker before the widget stops it and
//            shows an error (default 5000). On the main thread only the
//            engine's step budget stops a frame.
//   audio    listen, and give the movie the audio contract's signals
//            (docs/audio.md; audio-feed.js):
//              mic       the microphone
//              file:URL  a sound file the widget plays (widget.audioElement)
//              #id       the page's <audio> or <video> element with that id
//            A user gesture starts it: a click or a key on the widget, or
//            the page calling widget.listen() from its own. It stops while
//            the widget is hidden and when it is removed. A widget that
//            listens always runs (`time` becomes run): its readings are
//            stamped with the time they came.
//   bands    how many bands it listens in (default 16, at most 64)
//   sound    play the sounds the movie makes (`sound` in a simulation's
//            step: docs/audio.md, "Sound out"), with the built-in voices
//            or the files the `sounds` property names (sound-out.js). Off
//            without it. The page's first user gesture (a click or a key
//            anywhere on it) starts the sound, as the browsers' autoplay
//            rule wants; the sounds of frames before it are dropped.
//            A movie's `/Cues` (sounds at times it declares, #194) play
//            too, each at its own time, again at each loop.
//   sounds   the URL of a sound map (JSON, the shape `psanim render
//            --sounds` takes: a name to a file, or to { "file", "gain" }),
//            fetched relative to the page; its files are relative to the
//            map. Loaded, it replaces the `sounds` property; removed, it
//            empties it.
//   volume   the sounds' volume, 0 to 1 (default 0.6, the macOS host's);
//            out of range is clamped, anything else is the default.
//            Changing it changes the sounds playing too.
//   alt      the words a screen reader reads for the picture, instead of
//            the movie's /Title and the text its frames draw (below);
//            alt="" marks it decorative: nothing is read
//
// Screen readers: the picture is an image named by the movie's /Title (its
// /Description describes it), and the host a group of that name, unless the
// page gives its own role or aria-label. The words the frame shows (the
// strings it draws, in drawing order: engine.frameText) are read with it,
// at most once a second, and a change to them is announced, politely, once
// it has held for 1.5 s: a counter or a clock that changes every frame is
// read when asked, never announced. Only the words that changed are said
// where that is clear (a new number between a label and its unit, a line
// added). Words already announced are not announced again until the page
// gives the widget an input (setSignal, setText, event, a press, or a key
// other than Tab, a modifier or a chord with Ctrl, Alt or Meta), so a
// looping movie says each change once, and a resize does not reset that. The words a movie shows until they
// first hold that long are not announced. A movie whose characters are a picture (a split-flap board, an
// odometer), a persistent movie, and one that draws no text give the name
// only; `alt` gives words of the page's own. widget.shownText has them.
//
// Inputs, set before every frame it draws
//   clock      local seconds since midnight, fractions included (what the
//              catalog clocks read with /Signal /clock)
//   weektime   local seconds since Monday 00:00, fractions included (what
//              `weektime` reads outside a playlist, and in a playlist's
//              scenes with /Clock /signal)
//   mousex, mousey   pointer position in canvas units, y up
//   mousedown  1 while a button is down over the widget
//   hover      1 while the pointer is over the widget
//   pointerx, pointery   the pointer anywhere on the page, in the same
//              units from the widget's own corner (below 0 or past the
//              movie's size is outside it), recorded each frame it has
//              moved, so `signalago` reads where it was; none until the
//              pointer first moves on the page
//   key        the code of the last key pressed while it had focus
//   and any signal the page sets with widget.setSignal(name, value)
// Text signals (read with `/name (default) textsignal`): any the page sets
// with widget.setText(name, text), a short string (cut to 256 bytes of
// UTF-8) that the program only ever gets as data; null forgets it
// Listening, recorded as the sound comes (so `signalago` and pkaudio's
// beats work): audio.level and the bank audio.band.0..N-1; set: the
// waveform banks audio.wave.l.0..127 and audio.wave.r.0..127 (the newest
// sound) and audio.bands (N); an event track: audio.onset. None of them
// before the first sound arrives, so `/audio.level hassignal` is false
// until then, and stays false if the microphone is refused.
// Events (tracks for `/name sinceevent` and `/name eventcount`)
//   click      a press on the widget
//   hit.NAME   a press on the widget's region NAME (`hitregion`), the
//              topmost holding it, at the click's time; none when the
//              press is on no region
//   keydown    a key press while it had focus
//   and any event the page adds with widget.event(name)
// Sound (with the `sound` attribute)
//   widget.sounds = { name: URL, ... }  a sound's name to a sound file,
//              fetched and decoded once, played at the sound's /Gain and
//              /Pan instead of the built-in voice of that name (or as a
//              new name). An entry may be { file: URL, gain: 0 to 1 }
//              instead, the gain times the sound's /Gain (#194). A name
//              in neither is silent, with a warning.
//   widget.volume  the `volume` attribute, as a number (0 to 1)
//   widget.soundStats  { played, dropped, afterPictureMeanMs,
//              afterPictureMaxMs, jitterMeanMs, jitterMaxMs, baseLatency,
//              outputLatency }, or null while sound is off
//
// It draws only when there is something new to draw: when the frame
// number changes (at `fps`) or an input changed, and one frame at a
// time. Even then the engine is asked first, and a frame it knows would
// repeat the picture (it read no clock and none of the inputs it read
// changed) is not rendered: a status light on a steady signal sleeps. It stops drawing while it is off screen or the tab is hidden. It
// dispatches psanim-load (detail: metadata), psanim-error (detail: the
// structured error, with what the program printed before it failed in
// `printed`) and psanim-print (detail: { text, phase, time }: what the
// program printed, `phase` "setup" while it opened, else "frame" at movie
// time `time`; a frame the engine slept through prints nothing) and
// psanim-audio (detail: { state, message }: the feed's state, one of
// waiting (for a gesture), starting, listening, denied, error, stopped)
// and psanim-hit (detail: { name, x, y }: a press on a region the picture
// shown named with `hitregion`, the topmost holding the point when they
// overlap, at x, y in canvas units with y up, as mousex and mousey; none
// when no region holds it).

import { PsAnimError } from "./psanim.js";
import { pointerReadings, fillsBox, clockSignals, changedWords } from "./widget-core.js";
import { compiled, timedOut, guard, newDriver } from "./drivers.js";

/** sound-out.js, loaded when a widget gets the `sound` attribute, so the
 * page's gesture finds it loaded (Safari starts sound only within it). */
let soundModule = null;
function soundOuts() {
  soundModule ??= import("./sound-out.js");
  return soundModule;
}

/** The page's AudioContext, made or resumed now, within a gesture, even
 * while sound-out.js still loads: Safari starts a context only within one.
 * It is kept where audio-context.js keeps it (its CONTEXT_SLOT, with the
 * same options), so the sound out and the audio feed take this one; a page
 * without sound never loads that module, so it is not imported here. */
const CONTEXT_SLOT = Symbol.for("psanim.audioContext");
const CONTEXT_OPTIONS = { latencyHint: "interactive" };
function resumePageContext() {
  try {
    globalThis[CONTEXT_SLOT] ??= new AudioContext(CONTEXT_OPTIONS);
    globalThis[CONTEXT_SLOT].resume().catch(() => {});
  } catch { /* no Web Audio */ }
}

/** The `volume` attribute: 0 to 1, the default (VOLUME in sound-out.js, the
 * macOS host's) when it is absent or not a number. */
const DEFAULT_VOLUME = 0.6;
function parseVolume(value) {
  const v = value == null || String(value).trim() === "" ? NaN : Number(value);
  return Number.isFinite(v) ? Math.min(1, Math.max(0, v)) : DEFAULT_VOLUME;
}

/** Widgets whose sound waits for a gesture: a click or a key anywhere on
 * the page starts them all (the context may run only after one). */
const awaitingGesture = new Set(); // functions to call from the gesture
const GESTURES = ["pointerdown", "keydown", "touchend"];
/** Keys that are only modifiers (KeyboardEvent.key). */
const MODIFIERS = new Set(["Shift", "Control", "Alt", "Meta", "AltGraph", "CapsLock", "Fn"]);
function pageGesture() {
  for (const f of [...awaitingGesture]) f();
}
function awaitGesture(f, on) {
  const had = awaitingGesture.size > 0;
  if (on) awaitingGesture.add(f);
  else awaitingGesture.delete(f);
  const has = awaitingGesture.size > 0;
  if (had === has || typeof document === "undefined") return;
  for (const g of GESTURES) {
    if (has) document.addEventListener(g, pageGesture, { capture: true });
    else document.removeEventListener(g, pageGesture, { capture: true });
  }
}

/** audio-feed.js, loaded on first use (fetched as soon as a widget has an
 * `audio` attribute, so that the gesture's click finds it loaded and starts
 * the sound in the click's own task, as Safari wants). */
let feedModule = null;
let feedsLoaded = null;
function audioFeeds() {
  feedModule ??= import("./audio-feed.js").then((m) => (feedsLoaded = m));
  return feedModule;
}

// Kept here too: the package has exported it from psanim/widget since 0.2.
export { secondsSinceMidnight, secondsSinceMonday } from "./widget-core.js";

const css = `
:host { display: inline-block; position: relative; line-height: 0; width: 300px; }
/* The host's width comes from CSS (300px unless the page says otherwise),
   never from the canvas: the canvas's pixel buffer is sized from the host's
   width times the device pixel ratio, so letting the canvas size the host
   would grow it on every resize. */
:host(:focus-visible) { outline: 2px solid #ffc94d; outline-offset: 2px; }
canvas { display: block; width: 100%; height: auto; }
/* fill: the page gives the box; the canvas is placed in it from the script. */
:host([fill]) { display: block; width: 100%; height: 100%; aspect-ratio: 2; overflow: hidden; }
:host([fill]) canvas { position: absolute; }
.err { position: absolute; inset: 0; margin: 0; padding: 8px; overflow: auto; background: rgba(60, 12, 16, 0.94);
       color: #ffd9d4; white-space: pre-wrap; font: 11px/1.4 ui-monospace, Menlo, monospace; }
.err:empty { display: none; }
.listen { position: absolute; left: 0; right: 0; bottom: 0; margin: 0; padding: 4px 8px; line-height: 1.3;
          background: rgba(0, 0, 0, 0.55); color: #f2f2f2; font: 12px system-ui, sans-serif; text-align: center;
          pointer-events: none; }
.listen:empty { display: none; }
/* For a screen reader only: the words the picture shows, and their changes. */
.sr { position: absolute; width: 1px; height: 1px; margin: -1px; padding: 0; overflow: hidden;
      clip: rect(0 0 0 0); clip-path: inset(50%); white-space: nowrap; border: 0; }
`;

/** A screen reader is given the words the picture shows at most this often
 * (ms), and told of a change once they have held this long: a clock or a
 * counter that changes every frame is read when asked, never announced. */
const TEXT_EVERY_MS = 1000;
const TEXT_SETTLE_MS = 1500;
/** An announcement is taken out again after this long (ms), so the words
 * are not read twice when the page is read through. */
const TEXT_ANNOUNCED_MS = 10000;
/** At most this many words a widget has settled on are remembered, so
 * that a loop does not announce them again (#688). */
const TEXT_REMEMBERED = 64;

export class PsAnimWidget extends HTMLElement {
  static observedAttributes = ["src", "entry", "params", "audio", "scale", "fill", "sound", "volume", "sounds", "alt"];

  constructor() {
    super();
    this._request = 0;
    const root = this.attachShadow({ mode: "open" });
    root.innerHTML = `<style>${css}</style><canvas part="canvas"></canvas><p class="sr words"></p>` +
      `<p class="sr said" aria-live="polite"></p><p class="listen" part="listen"></p><pre class="err" role="alert"></pre>`;
    this.canvas = root.querySelector("canvas");
    this.wordsNote = root.querySelector(".words");   // the words shown, read when asked
    this.saidNote = root.querySelector(".said");     // a change to them, announced
    // The host's own role and name, as defaults a page's role and
    // aria-label attributes win over (where the browser has them).
    try { this.internals = this.attachInternals?.() ?? null; } catch { this.internals = null; }
    this.words = { now: "", since: 0, shown: null, shownAt: -Infinity, said: null, timer: 0, heard: new Set(), program: null };
    this.err = root.querySelector(".err");
    this.listenNote = root.querySelector(".listen");
    this.feed = null;               // the audio feed, once it listens (audio-feed.js)
    this.feedSource = null;         // what it listens to, or null for the `audio` attribute's
    this.audioCursor = 0;           // the feed's readings given to this movie so far
    this.audioHeld = false;         // this widget holds the feed running
    this.driver = null;             // the engine, in the page or in a Worker
    this.meta = null;
    this.shape = null;              // fill: { own, takes } of the program as it is (openMovie)
    this.boxAspect = null;          // fill: the Aspect the movie was opened with for its box, or null
    this.signals = new Map();       // the page's own signals, kept across reopens
    this.texts = new Map();         // and its text signals, kept across reopens
    this.textClears = new Set();    // texts forgotten, to clear in the next frame only
    this.eventNames = new Set();    // event tracks used so far
    this.pointer = { x: 0, y: 0, down: 0, hover: 0, key: 0 };
    this.page = null;               // the pointer on the page (client coordinates), once it moved
    this.pointerRec = {};           // what has been recorded of it (pointerReadings)
    this.dirty = true;              // an input changed since the last frame
    this.inflight = false;          // a frame is being drawn
    this.lastFrame = -1;
    this.lastT = 0;
    this.visible = true;
    this.running = false;
    this.frameMs = 0;               // cost of the last frame drawn
    this.framesDrawn = 0;           // frames rendered
    this.framesSlept = 0;           // frames the engine knew would repeat, not rendered
    this.frameSkips = 0;            // animation frames with nothing new to draw
    this.soundOut = null;           // the sound out, with `sound` (sound-out.js)
    this.soundFiles = {};           // the `sounds` property
    this.soundMapRequest = 0;       // which `sounds` map (attribute or property) is current
    this.soundEpoch = 0;            // which voices the page holds (widget-core.js voicesFor)
    this.soundDriver = null;        // the engine those voices came from
    this.soundWant = 0;             // which turning on is current
    this.soundGesture = () => this.#startSound();
    this.#wire();
  }

  /** Where the engine runs: "worker", "main", or null before it opens. */
  get thread() {
    return this.driver?.thread ?? null;
  }

  /** The words the picture shows, as a screen reader is given them: the
   * `alt` attribute when there is one, else the text the last frame drew
   * (engine.frameText: "" for none, or for characters drawn as a picture). */
  get shownText() {
    return this.getAttribute("alt") ?? this.words.now;
  }

  /** Name the picture for a screen reader: the canvas is an image named by
   * `alt`, else by the movie's /Title (its /Description as the
   * description), and the host a group of that name. `alt=""` makes it
   * decorative: nothing is read. */
  #label() {
    const alt = this.getAttribute("alt");
    const title = this.meta?.title || this.meta?.description || "";
    const name = alt ?? title;
    const c = this.canvas;
    if (name) {
      c.setAttribute("role", "img");
      c.setAttribute("aria-label", name);
      c.removeAttribute("aria-hidden");
    } else {
      c.removeAttribute("role");
      c.removeAttribute("aria-label");
      if (alt === "") c.setAttribute("aria-hidden", "true");
      else c.removeAttribute("aria-hidden");
    }
    const description = alt == null && this.meta?.description && this.meta.description !== name ? this.meta.description : "";
    if (description) c.setAttribute("aria-description", description);
    else c.removeAttribute("aria-description");
    if (this.internals && "role" in this.internals) {
      this.internals.role = name ? "group" : null;
      this.internals.ariaLabel = name || null;
    }
    if (alt != null) {
      this.wordsNote.textContent = "";
      this.#unsay();
    }
  }

  /** The words a frame drew (drawFrame's `text`), from now. */
  #heard(text) {
    if (text === this.words.now) return;
    this.words.now = text;
    this.words.since = performance.now();
  }

  /** Give a screen reader the words shown (at most every TEXT_EVERY_MS),
   * and announce a change once it has held TEXT_SETTLE_MS: only what
   * changed (changedWords). The words a movie shows until they first hold
   * that long are not announced, only read when asked; nor is a change to
   * no words. Words the widget has already settled on are not announced
   * again until the page gives it an input (#688): a looping title card
   * says each line once, while a status the page sets back to "passed"
   * says it again. Not with `alt`. */
  #speak(now) {
    if (this.hasAttribute("alt")) return;
    const w = this.words;
    if (w.now !== w.shown && now - w.shownAt >= TEXT_EVERY_MS) {
      this.wordsNote.textContent = w.now;
      w.shown = w.now;
      w.shownAt = now;
    }
    if (w.now !== w.said && now - w.since >= TEXT_SETTLE_MS) {
      const first = w.said == null;
      const before = w.said;
      w.said = w.now;
      if (!w.now) return;
      const again = w.heard.has(w.now);
      if (!again) {
        if (w.heard.size >= TEXT_REMEMBERED) w.heard.delete(w.heard.values().next().value);
        w.heard.add(w.now);
      }
      if (first || again) return;
      // The same words as the announcement still there would not be
      // said again (the live region does not change): say them all.
      const part = changedWords(before, w.now);
      this.saidNote.textContent = part === this.saidNote.textContent ? w.now : part;
      clearTimeout(w.timer);
      w.timer = setTimeout(() => this.#unsay(), TEXT_ANNOUNCED_MS);
    }
  }

  /** The page gave an input: words heard before may mean something new. */
  #inputChanged() {
    this.words.heard.clear();
  }

  #unsay() {
    clearTimeout(this.words.timer);
    this.saidNote.textContent = "";
  }

  /** A movie opened: no words heard from it yet, and its first are not
   * announced. The same program opened again (a new size, a reconnect)
   * keeps what it has announced, so a resize does not say a loop again. */
  #wordsAfresh(program) {
    this.#unsay();
    const heard = program === this.words.program ? this.words.heard : new Set();
    this.words = { now: "", since: performance.now(), shown: null, shownAt: -Infinity, said: null, timer: 0, heard, program };
    this.wordsNote.textContent = "";
  }

  // On the host, not the canvas: the canvas is replaced whenever a new
  // engine is made (an OffscreenCanvas can be taken from a canvas once).
  #wire() {
    const at = (e) => {
      if (!this.meta) return;
      const r = this.canvas.getBoundingClientRect();
      this.pointer.x = ((e.clientX - r.left) / r.width) * this.meta.width;
      this.pointer.y = (1 - (e.clientY - r.top) / r.height) * this.meta.height;
      this.dirty = true;
    };
    this.addEventListener("pointermove", at);
    this.addEventListener("pointerenter", (e) => { this.pointer.hover = 1; at(e); });
    this.addEventListener("pointerleave", (e) => { this.pointer.hover = 0; this.pointer.down = 0; at(e); });
    this.addEventListener("pointerdown", (e) => {
      this.pointer.down = 1;
      at(e);
      this.#inputChanged();
      const t = this.#push("click");
      this.#hit(this.pointer.x, this.pointer.y, t);
      this.#gesture();
    });
    this.addEventListener("pointerup", (e) => { this.pointer.down = 0; at(e); });
    this.addEventListener("keydown", (e) => {
      this.pointer.key = e.keyCode || 0;
      // A key that may change what the movie shows: not Tab moving the
      // focus through, a modifier, or a screen reader's own command.
      if (!(e.key === "Tab" || MODIFIERS.has(e.key) || e.ctrlKey || e.altKey || e.metaKey)) this.#inputChanged();
      this.#push("keydown");
      this.#gesture();
    });
  }

  /** Ask which named regions (`hitregion`) of the picture shown hold a
   * press at (`x`, `y`), canvas units, y up, made at movie time `t`; the
   * engine adds the topmost's `hit.NAME` event at `t` as it answers (a
   * loop's new round clears those with `clearHits`, in order with the
   * presses), and the page is told with psanim-hit. The answer is dropped
   * if another movie opened since. */
  #hit(x, y, t) {
    const driver = this.driver;
    if (!this.meta || !driver) return;
    const generation = this.generation;
    driver.hits(x, y, t).then((names) => {
      if (generation !== this.generation || driver !== this.driver || !names?.length) return;
      this.dirty = true;
      this.dispatchEvent(new CustomEvent("psanim-hit", { detail: { name: names[0], x, y } }));
    }, () => {}); // a closed or stopped engine: no answer to give
  }

  /** A click or a key on the widget: the gesture that starts listening. */
  #gesture() {
    this.#startSound();
    if (!this.feed && (this.feedSource || this.getAttribute("audio"))) this.listen().catch(() => {});
    // Refused or failed before (a file the browser would not play without
    // a click): this click tries again.
    else if (this.feed && (this.feed.state === "denied" || this.feed.state === "error") && this.audioHeld) this.feed.acquire(this);
    // Still starting: a listen() outside a gesture waits for the context to
    // be allowed to run, which this click allows.
    else if (this.feed?.state === "starting") this.feed.ctx?.resume().catch(() => {});
  }

  /** What the `audio` attribute names: "mic", "file:URL", or the page's
   * media element for "#id". */
  #audioSource() {
    const a = (this.getAttribute("audio") ?? "").trim();
    if (!a) return null;
    if (a.startsWith("#")) {
      const el = document.getElementById(a.slice(1));
      if (!el) throw new Error(`audio="${a}": no element with that id`);
      return el;
    }
    if (a === "mic" || a.startsWith("file:")) return a;
    throw new Error(`audio="${a}": not mic, file:URL or #id`);
  }

  /**
   * Listen to `source` ("mic", "file:URL", an <audio> or <video> element,
   * a MediaStream or an AudioNode), or to what the `audio` attribute names.
   * Call it from a user gesture (a click handler, say) the first time: the
   * browser starts sound only then. Resolves to the feed (audio-feed.js);
   * its state is in the psanim-audio events.
   */
  listen(source = null, { context = null } = {}) {
    try {
      if (source != null) this.feedSource = source;
      const src = this.feedSource ?? this.#audioSource();
      if (src == null) throw new Error("nothing to listen to: give a source or the audio attribute");
      if (feedsLoaded) return Promise.resolve(this.#listenWith(feedsLoaded, src, context));
      return audioFeeds().then((m) => this.#listenWith(m, src, context));
    } catch (e) {
      return Promise.reject(e);
    }
  }

  #listenWith({ feedFor }, src, context) {
    const bands = Math.max(1, Math.min(64, Number(this.getAttribute("bands")) || 16));
    const feed = feedFor(src, { bands, context });
    if (feed !== this.feed) {
      this.stopListening();
      this.feed = feed;
      this.audioCursor = 0;
      this.unstatus = feed.onStatus((state, message) => this.#audioStatus(state, message));
    }
    this.#holdFeed();
    if (this.feed.state === "listening") this.#audioStatus("listening", "");
    return this.feed;
  }

  /** Stop listening (until listen() again). The readings given stay. */
  stopListening() {
    if (!this.feed) return;
    if (this.audioHeld) this.feed.release(this);
    this.audioHeld = false;
    this.unstatus?.();
    this.unstatus = null;
    this.feed = null;
    this.listenNote.textContent = "";
  }

  /** The feed's own <audio> element, for audio="file:URL" (to pause it,
   * seek, loop), else null. */
  get audioElement() {
    return this.feed?.element ?? null;
  }

  /** Hold the feed running while the widget is awake; let it go otherwise. */
  #holdFeed() {
    if (!this.feed) return;
    const want = this.isConnected && this.visible && document.visibilityState !== "hidden";
    if (want && !this.audioHeld) this.feed.acquire(this);
    else if (!want && this.audioHeld) this.feed.release(this);
    this.audioHeld = want;
  }

  #audioStatus(state, message) {
    const notes = { denied: message || "the microphone was refused", error: message, starting: "" };
    this.listenNote.textContent = state === "listening" || state === "stopped" ? "" : (notes[state] ?? "");
    this.dispatchEvent(new CustomEvent("psanim-audio", { detail: { state, message } }));
  }

  connectedCallback() {
    // Focusable, for keys; set here because a constructor may not add attributes.
    if (!this.hasAttribute("tabindex")) this.tabIndex = 0;
    this.io = new IntersectionObserver((entries) => {
      this.visible = entries.some((e) => e.isIntersecting);
      this.#holdFeed();
      this.#wake();
    });
    this.io.observe(this);
    this.onVisibility = () => {
      this.#holdFeed();
      this.#wake();
    };
    document.addEventListener("visibilitychange", this.onVisibility);
    // The pointer anywhere on the page: kept in client coordinates and
    // turned into the widget's units at each frame, so a scroll or a resize
    // does not leave it stale. It wakes nothing: the next frame at the
    // widget's fps picks it up (the engine then draws only if the movie
    // reads it), so a clock is not redrawn on every move.
    this.onPagePointer = (e) => { this.page = { x: e.clientX, y: e.clientY }; };
    document.addEventListener("pointermove", this.onPagePointer, { passive: true });
    this.ro = new ResizeObserver(() => this.#resized());
    this.ro.observe(this);
    // Moved in the document: disconnect closed the engine, so open again
    // (the widget's clock is kept).
    if (!this.driver && (this._source || this._entry)) this.#open();
    // Back in the document: hear the feed's state again, and hold it.
    if (this.feed && !this.unstatus) this.unstatus = this.feed.onStatus((state, message) => this.#audioStatus(state, message));
    this.#holdFeed();
    this.#waiting();
    if (this.getAttribute("audio")) audioFeeds().catch(() => {});
    if (this.hasAttribute("sound")) this.#soundOn();
  }

  /** The note asking for the gesture, while an `audio` widget waits for one. */
  #waiting() {
    if (this.feed || !this.getAttribute("audio")) {
      if (!this.feed) this.listenNote.textContent = "";
      return;
    }
    this.listenNote.textContent = this.getAttribute("audio") === "mic" ? "Click to listen" : "Click to play";
    this.dispatchEvent(new CustomEvent("psanim-audio", { detail: { state: "waiting", message: "" } }));
  }

  disconnectedCallback() {
    // An open still compiling or instantiating must not finish on a
    // detached element, and a pending resize must not reopen it.
    this.generation = (this.generation ?? 0) + 1;
    clearTimeout(this.resizeTimer);
    cancelAnimationFrame(this.frameRequest);
    this.loop = (this.loop ?? 0) + 1;
    this.running = false;
    this.io?.disconnect();
    this.ro?.disconnect();
    document.removeEventListener("visibilitychange", this.onVisibility);
    document.removeEventListener("pointermove", this.onPagePointer);
    this.#dropDriver();
    this.meta = null;
    this.#unsay();
    this.#soundOff();
    this.#holdFeed();
    // A removed widget is not kept alive by its feed's listeners.
    this.unstatus?.();
    this.unstatus = null;
  }

  async attributeChangedCallback(name, old, value) {
    if (old === value) return;
    if (name === "sound") {
      if (value == null) this.#soundOff();
      else this.#soundOn();
      return;
    }
    if (name === "volume") {
      this.soundOut?.setVolume(parseVolume(value));
      return;
    }
    if (name === "alt") {
      this.#label();
      if (value == null) this.words.shown = null;   // the drawn words again, at the next frame
      return;
    }
    if (name === "sounds") return this.#loadSoundMap(value);
    if (name === "audio") {
      // A new source: listen to it at the next gesture (or now, if this
      // widget was listening already, the page having had its gesture).
      const was = !!this.feed && !this.feedSource;
      if (!this.feedSource) this.stopListening();
      this.#waiting();
      if (was && value) this.listen().catch((e) => this.#audioStatus("error", e.message));
      return;
    }
    if (name === "src" && value) {
      // A later src or entry supersedes this fetch: only the newest request
      // may open its movie, whatever order the responses arrive in.
      const request = ++this._request;
      this.fetching = request;
      try {
        const r = await fetch(value);
        if (!r.ok) throw new Error(`cannot fetch ${value}: ${r.status}`);
        const text = await r.text();
        if (request === this._request) this.source = text;  // (the setter moves _request on)
      } catch (e) {
        if (request === this._request) this.#fail(e);
      } finally {
        if (this.fetching === request) this.fetching = null;
      }
    } else if (name === "entry" && value) {
      ++this._request;
      this.fetching = null;   // a src still on its way is superseded
      this._entry = value;
      this._source = null;
      this.shape = null;
      this.#open();
    } else if (name === "fill") {
      this.shape = null;
      this.#layout();
      if (this._source || this._entry) this.#open();
    } else if (name === "params" && (this._source || this._entry)) {
      this.shape = null;      // other params, maybe another shape
      this.#open();
    } else if (name === "scale" && (this._source || this._entry) && !this.fetching) {
      // Not while a new src is being fetched: it opens at this scale when it
      // arrives, and the old program need not be opened at it first.
      this.#open();
    }
  }

  /** The program text. Setting it opens the movie. */
  get source() {
    return this._source ?? "";
  }

  set source(text) {
    ++this._request; // supersedes any src fetch still in flight
    this.fetching = null;
    this._source = text;
    this._entry = null;
    this.shape = null;
    this.#open();
  }

  /** The params given at open, from the `params` attribute. */
  get params() {
    const text = this.getAttribute("params");
    if (!text) return {};
    try {
      return JSON.parse(text);
    } catch {
      throw new Error(`params is not JSON: ${text}`);
    }
  }

  /** Set a signal the program reads with `/name signal`; it holds until set again. */
  setSignal(name, value) {
    if (this.signals.get(name) === value) return;
    this.signals.set(name, value);
    this.#inputChanged();
    this.dirty = true;
  }

  /** Set a text signal the program reads with `/name (default) textsignal`;
   * it holds until set again. null forgets it: the word gives its default. */
  setText(name, text) {
    if (text == null) {
      if (!this.texts.delete(name)) return;
      this.textClears.add(name);
    } else {
      const value = String(text);
      if (this.texts.get(name) === value) return;
      this.texts.set(name, value);
      this.textClears.delete(name);
    }
    this.#inputChanged();
    this.dirty = true;
  }

  /** The `sounds` map: a sound's name to a sound file's URL, or to
   * `{ file: URL, gain }`. */
  get sounds() {
    return { ...this.soundFiles };
  }

  set sounds(map) {
    if (map != null && typeof map !== "object") throw new TypeError("sounds is an object of names to URLs");
    ++this.soundMapRequest;   // a map the attribute is still fetching is superseded
    this.#setSoundFiles(map);
  }

  #setSoundFiles(map) {
    this.soundFiles = { ...(map ?? {}) };
    this.soundOut?.setFiles(this.soundFiles);
  }

  /** The `sounds` attribute: fetch the map it names (relative to the
   * page), its files resolved relative to the map, and make it the
   * `sounds` property. Removed: no map. Only the newest request (this
   * attribute's or the property's) is kept; one that fails is a warning,
   * and the map before it stays. */
  async #loadSoundMap(value) {
    const request = ++this.soundMapRequest;
    if (!value) {
      this.#setSoundFiles({});
      return;
    }
    try {
      const url = new URL(value, globalThis.document?.baseURI).href;
      const r = await fetch(url);
      if (!r.ok) throw new Error(`${r.status}`);
      const map = await r.json();
      if (request !== this.soundMapRequest) return;
      if (map == null || typeof map !== "object" || Array.isArray(map)) {
        throw new Error("it is not a JSON object of names");
      }
      this.#setSoundFiles(soundMapFrom(map, url));
    } catch (e) {
      if (request === this.soundMapRequest) console.warn(`psanim-widget: sounds="${value}": ${e?.message ?? e}`);
    }
  }

  /** The sounds' volume, 0 to 1: the `volume` attribute (default 0.6). */
  get volume() {
    return parseVolume(this.getAttribute("volume"));
  }

  set volume(v) {
    if (v == null) this.removeAttribute("volume");
    else this.setAttribute("volume", String(v));
  }

  /** What the sound out has done (sound-out.js `report`), or null while
   * sound is off. */
  get soundStats() {
    return this.soundOut?.report() ?? null;
  }

  /** `sound` on: make the sound out, and start it now if the page has had
   * its gesture, else at the next one. */
  #soundOn() {
    if (this.soundOut || !this.isConnected) return;
    const want = ++this.soundWant;
    // Watched from now, while the module loads too, and for as long as sound
    // is on: a context the browser suspends later is resumed by the next
    // gesture anywhere on the page.
    awaitGesture(this.soundGesture, true);
    soundOuts().then(({ SoundOut }) => {
      if (want !== this.soundWant || this.soundOut || !this.isConnected || !this.hasAttribute("sound")) return;
      this.soundOut = new SoundOut({ volume: this.volume });
      this.soundOut.setFiles(this.soundFiles);
      this.soundEpoch++;
      this.soundDriver = null;
      if (globalThis.navigator?.userActivation?.hasBeenActive || this.gestureEarly) this.#startSound();
    }).catch((e) => console.warn(`psanim-widget: no sound: ${e?.message ?? e}`));
  }

  #soundOff() {
    this.soundWant++;
    awaitGesture(this.soundGesture, false);
    this.soundOut?.stop();
    this.soundOut = null;
  }

  /** From a gesture (or once the page has had one): let the context run.
   * A gesture while sound-out.js still loads makes or resumes the page's
   * context there and then (Safari allows it only within the gesture), and
   * the sound out starts on it once loaded. */
  #startSound() {
    const out = this.soundOut;
    if (!out) {
      if (this.soundWant && this.hasAttribute("sound")) {
        this.gestureEarly = true;
        resumePageContext();
      }
      return;
    }
    if (!out.running) out.start();
  }

  /** Add an event now to the track the program reads with `/name sinceevent`. */
  event(name) {
    this.#inputChanged();
    this.#push(name);
  }

  /** `event(name)`, giving the movie time it was added at (undefined when
   * there is no movie to add it to). */
  #push(name) {
    if (!this.meta || !this.driver) return undefined;
    this.eventNames.add(name);
    // Wrap first, so clearing the last time round cannot take this event.
    const elapsed = this.#elapsed();
    const t = this.#movieTime(elapsed);
    this.#rollover(elapsed, t);
    this.driver.event(name, t);
    this.dirty = true;
    return t;
  }

  /** The loop wrapped since the clock was last read, once or many times
   * (a hidden widget can sleep through several): events from earlier time
   * rounds are in this one's future, so forget them. Counted on the
   * unwrapped clock. Call before adding an event. */
  #rollover(elapsed, t) {
    const round = this.#timeMode() === "loop" ? Math.floor(elapsed / this.meta.duration) : 0;
    if (this.lastRound != null && round !== this.lastRound) {
      for (const name of this.eventNames) this.driver.clear(name);
      this.driver.clearHits();
      // A new round is a new picture even when the frame number is the
      // same (a one-frame loop): the clock signal and the events changed.
      this.dirty = true;
    }
    this.lastRound = round;
    this.lastT = t;
  }

  #elapsed() {
    return (performance.now() - this.t0) / 1000;
  }

  #timeMode() {
    // A listening widget records readings at the time they came: in hold
    // they would all share the end's time, and a loop would start every
    // track again at each wrap (the macOS host's RunMode.swift).
    if (this.feed || this.getAttribute("audio")) return "run";
    const mode = this.getAttribute("time");
    if (mode === "loop" || mode === "hold" || mode === "run") return mode;
    return this.meta?.loop ? "loop" : "hold";
  }

  #movieTime(elapsed) {
    const d = this.meta.duration;
    switch (this.#timeMode()) {
      case "loop": return elapsed % d;
      case "run": return elapsed;
      default: return Math.min(elapsed, d - 1e-6);
    }
  }

  #timeout() {
    const ms = Number(this.getAttribute("timeout"));
    return ms > 0 ? ms : 5000;
  }

  /** `work`, or an error once it has taken longer than the timeout (a
   * Worker's only: drivers.js `guard`). */
  #guard(work, what, driver = this.driver) {
    return guard(work, driver, this.#timeout(), what, "the widget");
  }

  /** Close the engine and put a fresh canvas in place of the one it had. */
  #dropDriver() {
    this.driver?.close();
    this.driver = null;
    this.inflight = false;
  }

  /** Put a fresh canvas in place of the current one: a canvas handed to
   * an OffscreenCanvas cannot be drawn on from the page again. */
  #freshCanvas() {
    const fresh = document.createElement("canvas");
    fresh.setAttribute("part", "canvas");
    this.canvas.replaceWith(fresh);
    this.canvas = fresh;
    this.#label();
    return fresh;
  }

  /** An engine in a Worker if this browser can run one, else in the page
   * (drivers.js `newDriver`). Null when a newer open (or a disconnect)
   * superseded `generation` while the Worker started. */
  #newDriver(module, generation) {
    return newDriver(module, {
      thread: this.getAttribute("thread"),
      canvas: () => this.#freshCanvas(),
      ms: this.#timeout(),
      stale: () => generation !== this.generation || !this.isConnected,
    });
  }

  async #open() {
    const generation = (this.generation = (this.generation ?? 0) + 1);
    let openedOn = null; // the engine this open was sent to
    try {
      if (!this.driver) {
        const url = this.getAttribute("wasm") ?? new URL("psanim.wasm", import.meta.url).href;
        const module = await compiled(url);
        if (generation !== this.generation || !this.isConnected) return;
        // Another open may have made the engine while this one waited.
        if (!this.driver) {
          const driver = await this.#newDriver(module, generation);
          // A newer open (or a disconnect) superseded this one while the
          // engine was made, even in the moment after #newDriver returned:
          // that one makes its own engine and canvas.
          if (!driver) return;
          if (generation !== this.generation || !this.isConnected) {
            driver.close();
            return;
          }
          this.driver = driver;
        }
      }
      const text = this._entry ? null : this._source;
      if (!this._entry && !text) return;
      let scale = Number(this.getAttribute("scale"));
      const dpr = Math.min(devicePixelRatio || 1, 2);
      const want = (this.clientWidth || 0) * dpr;
      // fill: the box, when it has a size (a hidden one has none: the
      // movie opens at its own shape, and again once the box has one).
      const fill = this.hasAttribute("fill");
      const box = fill && this.clientWidth > 0 && this.clientHeight > 0 ? [this.clientWidth, this.clientHeight] : null;
      // No frames while the movie opens: one sent now would be drawn after
      // the open, from the old movie's clock, and its timeout would count
      // the open's time as its own.
      this.opening = generation;
      openedOn = this.driver;
      const opened = await this.#guard(this.driver.open({
        text, entry: this._entry, params: this.params, scale: scale > 0 ? scale : null, want,
        wantHeight: box ? box[1] * dpr : 0, box, shape: box ? this.shape : null,
      }), "opening the movie");
      if (generation !== this.generation || !this.isConnected) return;
      this.scale = opened.scale;
      this.meta = opened.meta;
      if (box) this.shape = opened.shape ?? null;
      this.boxAspect = opened.aspect ?? null;
      // The canvas's pixel size is set where it is drawn; its shape here.
      this.canvas.style.aspectRatio = `${this.meta.pixel_width} / ${this.meta.pixel_height}`;
      this.#layout();
      this.#label();
      this.#wordsAfresh(JSON.stringify([this._entry ?? null, text, this.params]));
      this.err.textContent = "";
      this.t0 ??= performance.now();   // a reopen keeps the widget's clock
      this.lastFrame = -1;
      this.lastT = 0;
      this.lastRound = null;   // a new movie has no events from earlier rounds
      this.pointerRec = {};    // nor any of the pointer's past
      this.audioCursor = 0;    // but the sound's recent past, again
      this.dirty = true;
      this.dispatchEvent(new CustomEvent("psanim-load", { detail: this.meta }));
      this.#printed(opened.printed, "setup");
      this.#wake();
      // The box may have changed while it opened.
      if (fill) queueMicrotask(() => this.#resized());
    } catch (e) {
      if (e?.closed) return;
      // A timeout stops the Worker that was stuck, even when a newer open
      // has come since: that open waits behind this one and never begins.
      if (timedOut(e) && openedOn && this.driver === openedOn) {
        this.#fail(e);
        return;
      }
      if (generation !== this.generation) return;
      this.#fail(e);
    } finally {
      if (this.opening === generation) this.opening = null;
    }
  }

  /** Tell the page what the program printed, if anything. */
  #printed(text, phase, time = null) {
    if (text) this.dispatchEvent(new CustomEvent("psanim-print", { detail: { text, phase, time } }));
  }

  #resized() {
    this.#layout();
    if (!this.#wantsReopen()) return;
    clearTimeout(this.resizeTimer);
    // fill: a new shape opens the movie again, so wait for the resize to
    // stop (the macOS host waits 0.3 s too).
    this.resizeTimer = setTimeout(() => { if (this.#wantsReopen()) this.#open(); }, this.hasAttribute("fill") ? 300 : 200);
  }

  /** Whether the box asks for another open: for its size (without
   * `scale`, 15% off the pixels drawn), and with `fill` for its shape (a
   * movie that takes `Aspect`, 1% off the shape it was opened at). */
  #wantsReopen() {
    if (!this.meta || this.fetching || !(this._source || this._entry)) return false;
    const dpr = Math.min(devicePixelRatio || 1, 2);
    const pw = this.meta.pixel_width;
    if (!this.hasAttribute("fill")) {
      if (this.hasAttribute("scale")) return false;
      const want = this.clientWidth * dpr;
      return want > 0 && Math.abs(want - pw) >= pw * 0.15;
    }
    // An open under way read the box as it was: it looks again when it is done.
    if (this.opening != null) return false;
    const bw = this.clientWidth, bh = this.clientHeight;
    if (!(bw > 0 && bh > 0)) return false;   // hidden: nothing to fit
    let given = false;
    try { given = Object.hasOwn(this.params, "Aspect"); } catch { return false; }   // params that are not JSON fail at the open
    if (!given) {
      if (!this.shape) return true;          // opened with no box: learn its shape now
      if (this.shape.takes) {
        const fits = fillsBox(this.shape.own, bw, bh);
        if (fits !== (this.boxAspect == null)) return true;
        if (!fits && !fillsBox(this.boxAspect, bw, bh)) return true;
      }
    }
    if (this.hasAttribute("scale")) return false;
    // The pixels across that an open would draw: the picture fitted in the
    // box, at most 2 a unit, at least 0.05 (openMovie's limits).
    const ar = this.meta.width / this.meta.height;
    const cssW = fillsBox(ar, bw, bh) || bw / bh <= ar ? bw : bh * ar;
    const target = Math.max(0.05 * this.meta.width, Math.min(cssW * dpr, 2 * this.meta.width));
    return Math.abs(target - pw) >= pw * 0.15;
  }

  /** fill: place the canvas in the box, the picture's shape, centred;
   * stretched over the whole box when it is within 1% of its shape. */
  #layout() {
    const st = this.canvas.style;
    if (!this.hasAttribute("fill")) {
      if (st.position) Object.assign(st, { position: "", left: "", top: "", width: "", height: "" });
      return;
    }
    const bw = this.clientWidth, bh = this.clientHeight;
    if (!this.meta || !(bw > 0 && bh > 0)) return;
    const ar = this.meta.width / this.meta.height;
    let w = bw, h = bh;
    if (!fillsBox(ar, bw, bh)) {
      if (bw / bh > ar) w = bh * ar;
      else h = bw / ar;
    }
    Object.assign(st, { position: "absolute", left: `${(bw - w) / 2}px`, top: `${(bh - h) / 2}px`, width: `${w}px`, height: `${h}px` });
  }

  /** fill: whether the movie takes `/Aspect` (null until it is known). */
  get takesAspect() {
    return this.shape ? this.shape.takes : null;
  }

  /** fill: the `Aspect` the movie was given for its box, or null for none. */
  get aspect() {
    return this.boxAspect;
  }

  #fail(e) {
    this.running = false;
    // A Worker that ran over its time is stopped for good; the next open
    // (a new src, entry or params) starts another.
    if (timedOut(e)) {
      this.#dropDriver();
      this.meta = null;
    }
    this.err.textContent = e.message;
    this.dispatchEvent(new CustomEvent("psanim-error", { detail: e instanceof PsAnimError ? e.info : { message: e.message } }));
  }

  #awake() {
    return this.meta && this.driver && this.visible && document.visibilityState !== "hidden" && this.isConnected;
  }

  #wake() {
    if (this.running || !this.#awake()) return;
    this.running = true;
    // One loop at a time: a callback from an earlier loop (one queued
    // before a disconnect, say) finds its token stale and stops.
    const loop = (this.loop = (this.loop ?? 0) + 1);
    const tick = () => {
      if (!this.running || loop !== this.loop) return;
      if (!this.#awake()) {
        this.running = false;   // asleep until the observer or the tab wakes it
        return;
      }
      this.#step();
      if (this.running && loop === this.loop) this.frameRequest = requestAnimationFrame(tick);
    };
    this.frameRequest = requestAnimationFrame(tick);
  }

  /** The sound since the last frame, for drawFrame (widget-core.js), on
   * the movie's clock (a listening widget runs: movie time is seconds since
   * the widget's clock began); adds audio.bands to `signals`. Null when
   * not listening. */
  #audioReadings(signals) {
    const feed = this.feed;
    if (!feed) return null;
    const got = feed.take(this.audioCursor);
    this.audioCursor = got.cursor;
    const sec = (ms) => (ms - this.t0) / 1000;
    const audio = {
      recordBanks: got.rows.map((r) => ["audio.band", sec(r.t), r.bands]),
      record: got.rows.map((r) => ["audio.level", sec(r.t), r.level]),
      events: got.onsets.map((o) => ["audio.onset", sec(o.t)]),
      setBanks: [],
    };
    if (feed.rows.length) signals.push(["audio.bands", feed.bands]);
    const wave = feed.state === "listening" ? feed.wave() : null;
    if (wave) audio.setBanks.push(["audio.wave.l", wave.left], ["audio.wave.r", wave.right]);
    return audio;
  }

  /** One animation frame: start drawing if there is something new and no
   * frame is being drawn already. */
  #step() {
    // A frame still being drawn, or the movie being opened: wait, leaving
    // what changed meanwhile for the next frame.
    this.#speak(performance.now());
    if (this.inflight || this.opening != null) return;
    const meta = this.meta;
    const fps = Math.min(Number(this.getAttribute("fps")) || meta.fps, meta.fps);
    const elapsed = this.#elapsed();
    const t = this.#movieTime(elapsed);
    this.#rollover(elapsed, t);
    // The frame number at `fps`. On the movie's clock for a loop (whose
    // rounds wrap it); on the widget's own clock otherwise, so a held movie
    // past its end is still asked at its fps: its time stops there but the
    // clock signal does not (#230). One that reads no clock, and no input
    // that changed, sleeps in the engine.
    const index = Math.floor((this.#timeMode() === "loop" ? t : elapsed) * fps + 1e-9);
    // New sound is drawn at the next frame at `fps`, not sooner.
    if (index === this.lastFrame && !this.dirty) {
      this.frameSkips++;
      return;
    }
    this.lastFrame = index;
    this.dirty = false;
    // A movie with state exists only at its own ticks; a pure one at any time.
    const at = meta.mode === "pure" ? t : Math.floor(t * meta.fps + 1e-9) / meta.fps;
    const signals = [
      ...clockSignals(),
      ["mousex", this.pointer.x],
      ["mousey", this.pointer.y],
      ["mousedown", this.pointer.down],
      ["hover", this.pointer.hover],
      ["key", this.pointer.key],
      ...this.signals,
    ];
    let readings = [];
    if (this.page) {
      const r = this.canvas.getBoundingClientRect();
      if (r.width > 0 && r.height > 0) {
        const x = ((this.page.x - r.left) / r.width) * meta.width;
        const y = (1 - (this.page.y - r.top) / r.height) * meta.height;
        readings = pointerReadings(this.pointerRec, at, x, y);
      }
    }
    const audio = this.#audioReadings(signals);
    const generation = this.generation;
    this.inflight = true;
    const driver = this.driver;
    // The texts held, and each one forgotten since the last frame, once.
    const texts = [...this.texts, ...[...this.textClears].map((name) => [name, null])];
    this.textClears.clear();
    // With sound on and running: the voices the frame's sounds need, from
    // this engine (a new engine sends them all again).
    const out = this.soundOut;
    if (out && this.soundDriver !== driver) {
      out.clearVoices();
      this.soundEpoch++;
      this.soundDriver = driver;
    }
    const epoch = this.soundEpoch;
    // The movie's cues due before the next frame (#194), on the unwrapped
    // clock: a loop's rounds end to end, so each round plays them again.
    let cues = null;
    let position = at;
    if (out && meta.cues?.length) {
      const loop = this.#timeMode() === "loop";
      const d = meta.duration;
      if (loop && d > 0) position = Math.floor(elapsed / d) * d + at;
      cues = out.takeCues(meta.cues, d, position, 1 / fps, loop);
    }
    const sound = out?.request(epoch, cues) ?? null;
    this.#guard(driver.frame(at, signals, readings, audio, texts, sound), "a frame")
      .then((r) => {
        // The voices first, whatever became of the frame: the engine counts
        // them as sent.
        if (r.voices && out === this.soundOut && r.voices.epoch === this.soundEpoch) out.addVoices(r.voices);
        if (generation !== this.generation) return;
        if (typeof r.text === "string") this.#heard(r.text);
        // The cues it took, each at its own time from now (a frame the
        // engine slept through still shows its time).
        if (cues && out === this.soundOut) out.playCues(cues, { position });
        if (r.slept) {
          this.framesSlept++;
          return;
        }
        this.frameMs = r.ms;
        this.framesDrawn++;
        this.err.textContent = "";
        // Its sounds, as its picture goes up (sound-out.js says when).
        if (r.sounds?.length && out && out === this.soundOut) out.play(r.sounds, {
          frameTime: at, interval: 1 / fps, tick: meta.mode === "persistent" ? 1 / (meta.tick_rate || meta.fps) : 0,
        });
        this.#printed(r.printed, "frame", at);
      })
      .catch((e) => {
        // Decided by the engine, not the animation loop: a widget that went
        // off screen and back has a new loop, and its Worker is still stuck
        // on this frame. A timeout stops that Worker whatever happened
        // since; another error matters only for the movie still open.
        if (this.driver !== driver) return;
        if (timedOut(e) || generation === this.generation) this.#fail(e);
      })
      .finally(() => {
        if (this.driver === driver) this.inflight = false;
      });
  }
}

/** A sound map read from `base` (the `sounds` attribute's URL): each
 * entry's file resolved relative to it, as `psanim render --sounds`
 * resolves a map's paths from its folder. An entry of another shape is
 * kept as it is, for `setFiles` to leave out with a warning. */
export function soundMapFrom(map, base) {
  const at = (f) => {
    try { return new URL(f, base).href; } catch { return f; }
  };
  const out = {};
  for (const [name, v] of Object.entries(map)) {
    if (typeof v === "string") out[name] = at(v);
    else if (v && typeof v === "object" && typeof v.file === "string") out[name] = { ...v, file: at(v.file) };
    else out[name] = v;
  }
  return out;
}

customElements.define("psanim-widget", PsAnimWidget);
