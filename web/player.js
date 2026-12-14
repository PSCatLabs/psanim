// <psanim-player>: a live player for a psanim program.
//
//   <script type="module" src="player.js"></script>
//   <psanim-player src="hello.ps" autoplay loop></psanim-player>
//
// Serve psanim.js, drivers.js, widget-core.js, widget-worker.js and
// psanim.wasm beside this file, and for exportVideo export.js,
// export-worker.js and mux.js.
//
// Attributes
//   src      URL of a .ps program; or set the text with `player.source = "..."`
//   autoplay, loop
//   scale    pixels per canvas unit (default: fits the element's width)
//   wasm     URL of psanim.wasm (default: beside this file)
//   thread   worker  render in a Worker of its own, off the page's main
//                    thread (the default where the browser has
//                    OffscreenCanvas and module Workers)
//            main    render on the page's main thread
//   timeout  the longest, in milliseconds, opening the movie or drawing one
//            frame may take in a Worker before the player stops it and
//            shows an error (default 5000). On the main thread only the
//            engine's step budget stops a frame.
//   alt      the picture's name for a screen reader, instead of the movie's
//            /Title (which names it otherwise, its /Description describing
//            it); alt="" marks it decorative
//
// The element renders with the real engine, compiled to WebAssembly: the
// frame on screen is computed at the time on the scrubber. One frame is
// drawn at a time; while it is drawn the scrubber and the clock run on,
// and the next frame drawn is the newest time asked for. A frame that runs
// past the timeout stops the Worker and pauses the player with the error
// shown; a seek, play or new program starts another Worker.
//
// Events
//   psanim-load   detail: the movie's metadata
//   psanim-error  detail: the structured error (`printed` has what the
//                 program printed before it failed)
//   psanim-print  detail: { text, phase, time }: what the program printed,
//                 `phase` "setup" while it opened (the code before
//                 `animation` included), else "frame", at movie time `time`
//
// Saving a video
//   player.exportVideo({ format, sound, onProgress, signal })
//              renders the movie to an MP4 or a WebM in the page, with
//              WebCodecs (export.js): every frame from its time, at the
//              movie's own size and rate, its sounds mixed in, in a Worker
//              of its own (the player plays on); a promise of
//              { blob, format, audio, ... }. PsAnimPlayer.exportFormats()
//              says which formats the browser can make, those that can
//              carry the sound first.
//
// Signals, set before every frame it draws
//   clock      local seconds since midnight, fractions included (what the
//              catalog clocks read with /Signal /clock)
//   weektime   local seconds since Monday 00:00, fractions included (what
//              `weektime` reads outside a playlist, and in a playlist's
//              scenes with /Clock /signal)
//   mousex, mousey, mousedown   the pointer while it is over the canvas
//              (canvas units, y up; mousedown 0 or 1)
// The wall clock moves on only in the frames it draws: playing, every
// animation frame; paused, a clock shows the time of the last seek or draw.

import { PsAnim, PsAnimError } from "./psanim.js";
import { compiled, timedOut, guard, newDriver } from "./drivers.js";
import { clockSignals } from "./widget-core.js";

const css = `
:host { display: block; position: relative; background: #0b0d12; color: #e8e6df;
        font: 13px/1.4 ui-sans-serif, system-ui, sans-serif; border-radius: 6px; overflow: hidden; }
canvas { display: block; width: 100%; height: auto; background: #000; }
.bar { display: flex; align-items: center; gap: 10px; padding: 7px 10px; background: #12151c; }
button { all: unset; cursor: pointer; width: 26px; height: 26px; display: grid; place-items: center;
         border-radius: 4px; color: inherit; }
button:hover { background: #232836; }
button:focus-visible, input:focus-visible { outline: 2px solid #ffc94d; outline-offset: 1px; }
input[type=range] { flex: 1; accent-color: #ffc94d; min-width: 60px; }
.time { font-variant-numeric: tabular-nums; color: #9aa3b5; white-space: nowrap; }
.err { position: absolute; left: 0; right: 0; top: 0; margin: 0; padding: 10px 12px; max-height: 60%;
       overflow: auto; background: rgba(60, 12, 16, 0.94); color: #ffd9d4; white-space: pre-wrap;
       font: 12px/1.45 ui-monospace, Menlo, monospace; }
.err:empty { display: none; }
`;

export class PsAnimPlayer extends HTMLElement {
  static observedAttributes = ["src", "alt"];

  /** The formats exportVideo can make in this browser: "mp4", "webm",
   * both, or none ([] where there is no WebCodecs); those whose sound the
   * browser can encode first, so the first, exportVideo's default, carries
   * the sound where one can (["webm", "mp4"] in Chromium on Linux, which
   * has no AAC encoder). */
  static async exportFormats() {
    const { exportFormats } = await import("./export.js");
    return exportFormats();
  }

  constructor() {
    super();
    const root = this.attachShadow({ mode: "open" });
    root.innerHTML = `<style>${css}</style>
      <div class="stage"><canvas part="canvas"></canvas></div>
      <pre class="err" role="alert"></pre>
      <div class="bar" part="controls">
        <button class="play" aria-label="Play"></button>
        <input type="range" min="0" max="1" step="0.001" value="0" aria-label="Time">
        <span class="time">0.00 / 0.00 s</span>
      </div>`;
    this.stage = root.querySelector(".stage");
    this.canvas = root.querySelector("canvas");
    this.err = root.querySelector(".err");
    this.playButton = root.querySelector(".play");
    this.slider = root.querySelector("input");
    this.label = root.querySelector(".time");
    this.driver = null;      // the engine, in a Worker or in the page
    this.meta = null;
    this.time = 0;
    this.playing = false;
    this.lastTick = 0;
    this.pointer = { x: 0, y: 0, down: 0 };
    this.frameMs = 0;        // what the last frame drawn took in the engine
    this.generation = 0;     // moves on with each open
    this.inflight = null;    // the open or frame the engine is on, if any
    this.waiting = [];       // draw requests for the next frame
    this.stopped = false;    // a timeout stopped the engine: a seek, play or source starts another

    this.playButton.addEventListener("click", () => (this.playing ? this.pause() : this.play()));
    this.slider.addEventListener("input", () => {
      this.pause();
      this.seek(Number(this.slider.value) * (this.meta?.duration ?? 0));
    });
    // On the stage, not the canvas: the canvas is replaced whenever a new
    // engine is made (an OffscreenCanvas can be taken from a canvas once).
    const move = (e) => {
      if (!this.meta) return;
      const r = this.canvas.getBoundingClientRect();
      if (!(r.width > 0 && r.height > 0)) return;
      this.pointer.x = ((e.clientX - r.left) / r.width) * this.meta.width;
      this.pointer.y = (1 - (e.clientY - r.top) / r.height) * this.meta.height;
      if (!this.playing) this.#request();
    };
    this.stage.addEventListener("pointermove", move);
    this.stage.addEventListener("pointerdown", (e) => { this.pointer.down = 1; move(e); });
    this.stage.addEventListener("pointerup", (e) => { this.pointer.down = 0; move(e); });
    this.#icon();
  }

  /** Where the engine runs: "worker", "main", or null when none is running. */
  get thread() {
    return this.driver?.thread ?? null;
  }

  #icon() {
    this.playButton.innerHTML = this.playing
      ? `<svg width="14" height="14" viewBox="0 0 14 14"><rect x="2" y="1" width="4" height="12" fill="currentColor"/><rect x="8" y="1" width="4" height="12" fill="currentColor"/></svg>`
      : `<svg width="14" height="14" viewBox="0 0 14 14"><path d="M3 1l10 6-10 6z" fill="currentColor"/></svg>`;
    this.playButton.setAttribute("aria-label", this.playing ? "Pause" : "Play");
  }

  async attributeChangedCallback(name, _old, value) {
    if (name === "alt") {
      this.#label();
      return;
    }
    if (name === "src" && value) {
      // A later src or source supersedes this fetch: only the newest
      // request may load its movie, whatever order the responses come in.
      const request = (this._request = (this._request ?? 0) + 1);
      try {
        const r = await fetch(value);
        if (!r.ok) throw new Error(`cannot fetch ${value}: ${r.status}`);
        const text = await r.text();
        if (request === this._request) this.source = text;  // (the setter moves _request on)
      } catch (e) {
        if (request === this._request) this.#fail(e);
      }
    }
  }

  connectedCallback() {
    // Moved in the document: disconnect stopped the engine, so open again
    // (the time is kept).
    if (!this.driver && this._source != null && this.opening == null) this.#open();
  }

  disconnectedCallback() {
    this.pause();
    ++this.generation;   // an open still under way must not finish detached
    this.opening = null;
    this.#dropDriver();
    this.#settle(false);
  }

  /** The program text. Setting it loads the movie. */
  get source() {
    return this._source ?? "";
  }

  set source(text) {
    this._request = (this._request ?? 0) + 1; // supersedes any src fetch still in flight
    this._source = text;
    this.#open(true);
  }

  #timeout() {
    const ms = Number(this.getAttribute("timeout"));
    return ms > 0 ? ms : 5000;
  }

  /** Stop the engine; what it was doing is dropped. */
  #dropDriver() {
    this.driver?.close();
    this.driver = null;
    this.inflight = null;
  }

  /** Name the picture for a screen reader: an image named by `alt`, else
   * by the movie's /Title (its /Description as the description);
   * `alt=""` makes it decorative. */
  #label() {
    const alt = this.getAttribute("alt");
    const name = alt ?? (this.meta?.title || this.meta?.description || "");
    const stage = this.stage;
    if (name) {
      stage.setAttribute("role", "img");
      stage.setAttribute("aria-label", name);
    } else {
      stage.removeAttribute("role");
      stage.removeAttribute("aria-label");
    }
    if (alt === "") stage.setAttribute("aria-hidden", "true");
    else stage.removeAttribute("aria-hidden");
    const description = alt == null && this.meta?.description && this.meta.description !== name ? this.meta.description : "";
    if (description) stage.setAttribute("aria-description", description);
    else stage.removeAttribute("aria-description");
  }

  /** A fresh canvas in place of the current one: a canvas handed to an
   * OffscreenCanvas cannot be drawn on from the page again. */
  #freshCanvas() {
    const fresh = document.createElement("canvas");
    fresh.setAttribute("part", "canvas");
    if (this.canvas.style.aspectRatio) fresh.style.aspectRatio = this.canvas.style.aspectRatio;
    this.canvas.replaceWith(fresh);
    this.canvas = fresh;
    return fresh;
  }

  /** Open the program in `_source` (`fromSource`: it was just given). On
   * a new engine when the engine is busy (a newer program does not wait
   * behind a slow frame) or a timeout stopped the last one. */
  async #open(fromSource = false) {
    // Detached (a src fetch that came back after removal, or a program set
    // before the element is put in a page): connectedCallback opens it.
    if (!this.isConnected) {
      if (fromSource && this.hasAttribute("autoplay")) this.playAfterOpen = true;
      return;
    }
    const generation = ++this.generation;
    const text = this._source;
    // Autoplay is for a program given to it, not for a restart after a
    // timeout or a move in the document (which would only meet the same
    // slow frame again).
    // Kept on the element so that a pause while it opens cancels it.
    this.playAfterOpen = this.playing || this.playAfterOpen || (fromSource && this.hasAttribute("autoplay"));
    this.stopped = false;
    // No frames while it opens: one asked for now is drawn after the open,
    // at the new movie's time.
    this.opening = generation;
    this.playing = false;
    if (this.inflight) this.#dropDriver();
    let opening = null;
    let driver = null;
    try {
      if (!this.driver) {
        const url = this.getAttribute("wasm") ?? new URL("psanim.wasm", import.meta.url).href;
        const module = await compiled(url);
        if (generation !== this.generation) return;
        const made = await newDriver(module, {
          thread: this.getAttribute("thread"),
          canvas: () => this.#freshCanvas(),
          ms: this.#timeout(),
          stale: () => generation !== this.generation,
        });
        if (!made) return;
        if (generation !== this.generation) {
          made.close();
          return;
        }
        this.driver = made;
      }
      driver = this.driver;
      const scale = Number(this.getAttribute("scale"));
      // Fit the element: at most one device pixel per CSS pixel times dpr.
      const dpr = Math.min(devicePixelRatio || 1, 2);
      opening = driver.open({
        text, scale: scale > 0 ? scale : null, want: (this.clientWidth || 0) * dpr, maxScale: dpr,
      });
      this.inflight = opening;
      const opened = await guard(opening, driver, this.#timeout(), "opening the movie", "the player");
      if (this.inflight === opening) this.inflight = null;
      if (generation !== this.generation) return;
      this.meta = opened.meta;
      this.canvas.style.aspectRatio = `${this.meta.pixel_width} / ${this.meta.pixel_height}`;
      this.#label();
      this.err.textContent = "";
      this.time = Math.min(this.time, this.meta.duration);
      this.opening = null;
      this.dispatchEvent(new CustomEvent("psanim-load", { detail: this.meta }));
      this.#printed(opened.printed, "setup");
      this.#request();
      const play = this.playAfterOpen;
      this.playAfterOpen = false;
      if (play) this.play();
    } catch (e) {
      if (opening && this.inflight === opening) this.inflight = null;
      if (e?.closed || generation !== this.generation) return;
      this.meta = null;
      this.opening = null;
      this.#fail(e);
      this.#settle(false);
    } finally {
      if (this.opening === generation) this.opening = null;
    }
  }

  /** Tell the page what the program printed, if anything. */
  #printed(text, phase, time = null) {
    if (text) this.dispatchEvent(new CustomEvent("psanim-print", { detail: { text, phase, time } }));
  }

  #fail(e) {
    this.pause();
    // A Worker that ran over its time is stopped for good; a seek, play or
    // new program starts another.
    if (timedOut(e)) {
      this.#dropDriver();
      this.stopped = true;
    }
    this.err.textContent = e.message;
    this.dispatchEvent(new CustomEvent("psanim-error", { detail: e instanceof PsAnimError ? e.info : { message: e.message } }));
  }

  /** The current time, on the scrubber and the label. */
  #showTime() {
    if (!this.meta) return;
    this.slider.value = String(this.meta.duration > 0 ? this.time / this.meta.duration : 0);
    this.label.textContent = `${this.time.toFixed(2)} / ${this.meta.duration.toFixed(2)} s`;
  }

  /**
   * Ask for the current time to be drawn. A frame being drawn finishes
   * first; then the newest time asked for is drawn, once. A promise of
   * whether the frame that covers this request drew (false: the program
   * failed, there is no movie, or a timeout stopped the engine).
   */
  #request() {
    this.#showTime();
    const done = new Promise((resolve) => this.waiting.push(resolve));
    if (this.opening != null) return done;   // drawn once the movie is open
    if (this.stopped || !this.meta || !this.driver) this.#settle(false);
    else this.#pump();
    return done;
  }

  #settle(ok) {
    const waiting = this.waiting;
    this.waiting = [];
    for (const resolve of waiting) resolve(ok);
  }

  /** Draw the newest time asked for, unless the engine is busy. */
  #pump() {
    if (this.inflight || this.opening != null || !this.waiting.length || !this.meta || !this.driver) return;
    const meta = this.meta;
    const driver = this.driver;
    const generation = this.generation;
    const waiting = this.waiting;
    this.waiting = [];
    // A movie with state exists only at its own ticks; a pure one at any time.
    const t = meta.mode === "pure" ? this.time : Math.floor(this.time * meta.fps + 1e-9) / meta.fps;
    const at = Math.min(t, meta.duration - 1e-6);
    const signals = [
      ...clockSignals(),
      ["mousex", this.pointer.x], ["mousey", this.pointer.y], ["mousedown", this.pointer.down],
    ];
    const frame = driver.frame(at, signals, []);
    this.inflight = frame;
    guard(frame, driver, this.#timeout(), `the frame at ${at.toFixed(2)} s`, "the player")
      .then((r) => {
        if (generation !== this.generation) return false;
        if (!r.slept) {
          this.frameMs = r.ms;
          this.err.textContent = "";
          this.#printed(r.printed, "frame", at);
        }
        return true;
      }, (e) => {
        if (e?.closed) return false;
        // A timeout stops the engine whatever happened since; another
        // error matters only for the program still open.
        if (this.driver !== driver) return false;
        if (timedOut(e)) {
          // The scrubber ran on while it waited: put it back at the frame.
          if (generation === this.generation) this.time = at;
          this.#fail(e);
          this.#showTime();
          // What was asked for meanwhile waits for a seek, play or program.
          this.#settle(false);
        } else if (generation === this.generation) {
          // Playing, the times asked for meanwhile were the clock's: the
          // error pauses it, so they are not drawn (a scrub pauses first,
          // and its time is drawn).
          const playing = this.playing;
          this.#fail(e);
          if (playing) this.#settle(false);
        }
        return false;
      })
      .then((ok) => {
        for (const resolve of waiting) resolve(ok);
        if (this.inflight === frame) this.inflight = null;
        if (this.driver === driver) this.#pump();
      });
  }

  /** Draw the current time. A promise of whether it drew. */
  draw() {
    return this.#request();
  }

  /** Go to `time` and draw it. A promise of whether it drew. After a
   * timeout this starts a new engine and draws the time once it is open. */
  seek(time) {
    this.time = Math.max(0, Math.min(time, this.meta?.duration ?? 0));
    if (this.stopped) this.#open();   // the request waits for the open
    return this.#request();
  }

  /**
   * Render the movie to a video file (export.js exportVideo): `format`
   * "mp4" or "webm" (default: the first the browser can encode), `sound`
   * false to leave its sounds out, `onProgress(done, total)` after each
   * frame, `signal` an AbortSignal that stops it. In a Worker of its own
   * where the page can start one (unless `thread="main"`), with
   * no timeout: a frame takes what it takes. A promise of exportVideo's
   * result, `blob` the file.
   */
  async exportVideo({ format, sound = true, onProgress, signal } = {}) {
    const text = this._source;
    if (!text) throw new Error("the player has no program to export");
    const url = this.getAttribute("wasm") ?? new URL("psanim.wasm", import.meta.url).href;
    const module = await compiled(url);
    signal?.throwIfAborted();
    let worker = null;
    if (this.getAttribute("thread") !== "main" && typeof Worker === "function") {
      // A page cannot start a Worker from another origin (a CDN): there,
      // on the page's thread, as the elements' own engine.
      try {
        worker = new Worker(new URL("export-worker.js", import.meta.url), { type: "module" });
      } catch {
        worker = null;
      }
    }
    const onPage = async () => {
      const { exportVideo } = await import("./export.js");
      const engine = new PsAnim(await WebAssembly.instantiate(module, {}));
      try {
        return await exportVideo(engine, text, { format, sound, onProgress, signal });
      } finally {
        try { engine.close(); } catch { /* the export's own error, if any, is the one to show */ }
      }
    };
    if (!worker) return onPage();
    let started = false;
    try {
      const r = await new Promise((resolve, reject) => {
        signal?.addEventListener("abort", () => reject(signal.reason), { once: true });
        worker.onerror = (e) => {
          e.preventDefault?.();
          // A Worker that never ran its script (a policy that blocks it, a
          // module Worker the browser lacks): on the page's thread instead.
          if (!started) resolve({ fallback: true });
          else reject(new Error(`the export's worker failed: ${e.message || "it stopped"}`));
        };
        worker.onmessage = (m) => {
          const r = m.data;
          if (r.started) started = true;
          else if (r.progress) onProgress?.(...r.progress);
          else if (r.ok) resolve({ value: r.value });
          else reject(r.ps ? new PsAnimError(r.info, r.text) : new Error(r.text));
        };
        worker.postMessage({ module, text, format, sound });
      });
      if (!r.fallback) return r.value;
    } finally {
      worker.terminate();
    }
    signal?.throwIfAborted();
    return onPage();
  }

  play() {
    if (this.playing) return;
    if (this.stopped) {
      this.playAfterOpen = true;
      this.#open();
      return;
    }
    if (!this.meta) return;
    if (this.time >= this.meta.duration - 1e-3) this.time = 0;
    this.playing = true;
    this.#icon();
    this.lastTick = performance.now();
    const loop = (this.loop = (this.loop ?? 0) + 1);
    const tick = (now) => {
      if (!this.playing || loop !== this.loop) return;
      this.time += (now - this.lastTick) / 1000;
      this.lastTick = now;
      if (this.time >= this.meta.duration) {
        if (this.hasAttribute("loop") || this.meta.loop) {
          this.time %= this.meta.duration;
        } else {
          this.time = this.meta.duration;
          this.#request();
          this.pause();
          return;
        }
      }
      // While a frame is being drawn the newest time asked for is drawn
      // next: a slow frame drops frames rather than falling behind.
      this.#request();
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }

  pause() {
    this.playing = false;
    this.playAfterOpen = false;
    this.#icon();
  }
}

customElements.define("psanim-player", PsAnimPlayer);
