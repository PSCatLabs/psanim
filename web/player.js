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
//   audio    URL of the film's soundtrack, a file the browser's <audio>
//            plays (player.audioElement). Its clock drives the film: the
//            time drawn is the sound's currentTime, so a sound that waits
//            to load, or plays faster, takes the picture with it; past
//            the sound's end (a sound shorter than the film) the frame
//            clock carries the film on. Play, pause, a seek, the scrubber
//            and a loop's return move both. No autoplay with it (the
//            `autoplay` attribute is passed over): the play button starts
//            both, as the browsers' autoplay rule wants. Not
//            <psanim-widget>'s `audio`, which listens to a sound for
//            signals: here the movie hears it through `signals`.
//   signals  URL of a signals CSV (what `psanim render --signals` reads and
//            `psanim analyze` (#192) writes): its signals and events, read at
//            movie time, the setup included. The movie opens once it has
//            them; one that cannot be fetched or read is the player's
//            error. Changed, the movie opens again with the new ones.
//   sound    play the movie's /Cues (sounds at times it declares, #194)
//            with Web Audio, each at its own time, again at each loop:
//            the built-in voices, or the files of the `sounds` map. On
//            with `audio` too. The play button starts it; while paused, or
//            scrubbing, no cue plays.
//   sounds   the URL of a sound map (JSON, the shape `psanim render
//            --sounds` takes: a name to a file, or to { "file", "gain" }),
//            fetched relative to the page, its files relative to the map;
//            as <psanim-widget>'s. Loaded, it replaces the `sounds`
//            property; removed, it empties it.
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
//              movie's own size and rate, its sounds mixed in over the
//              `audio` soundtrack, drawn with the `signals` file and with
//              the `sounds` files for its cues, in a Worker of its own (the
//              player plays on, and nothing of it changes); a promise of
//              { blob, format, audio, ... }. `sound` false leaves out the
//              movie's own sounds, not the soundtrack. A soundtrack the page
//              cannot fetch (another origin's needs CORS headers) or decode
//              is an error, before the first frame. PsAnimPlayer.exportFormats()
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
//
// Sound (with `audio`, `sound` or `sounds`)
//   player.audioElement  the soundtrack's <audio> element (not in the
//              page), or null without `audio`: its volume, say, is the
//              page's to set
//   player.sounds = { name: URL | { file, gain } }  the cues' sound files
//              (`sounds` above)
//   player.soundStats  what the cues' sound out has done (as
//              <psanim-widget>'s), or null while it is off

import { PsAnim, PsAnimError } from "./psanim.js";
import { compiled, timedOut, guard, newDriver } from "./drivers.js";
import { clockSignals, resumePageContext, soundEntry, soundMapFrom } from "./widget-core.js";

/** `work`, or `signal`'s reason once it is aborted. Its listener goes when
 * the work is done: a signal kept for many exports holds none of them. */
function orStopped(work, signal) {
  if (!signal) return work;
  let stop;
  const stopped = new Promise((_, reject) => {
    stop = () => reject(signal.reason);
    signal.addEventListener("abort", stop, { once: true });
  });
  return Promise.race([work, stopped]).finally(() => signal.removeEventListener("abort", stop));
}

/** With no animation frame for this long, in ms, the page is not seen, and
 * the soundtrack's end and loop are kept without one (`#unseen`). */
const UNSEEN = 250;

/** sound-out.js, loaded when a player gets `sound` or `audio`. */
let soundModule = null;
function soundOuts() {
  soundModule ??= import("./sound-out.js");
  return soundModule;
}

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
  static observedAttributes = ["src", "alt", "audio", "signals", "sound", "sounds"];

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
    this.audio = null;       // the soundtrack's <audio> (the `audio` attribute)
    this.audioAway = null;   // why its clock is not the film's for a moment: "looping", "ending", "loading", "refused" (#729)
    this.audioAwayAt = 0;
    this.audioTold = false;  // its end, waited for, has been told
    this.heldCues = [];      // the next round's, kept until it starts (the film may wait for that end)
    this.audioLoadedAt = -Infinity;   // when it was last loaded again
    this.audioWarned = false;
    this.round = 0;          // the loops played since the movie opened: the cues' unwrapped clock
    this.lastU = null;       // the unwrapped time of the last frame asked for while playing
    this.playFrom = null;    // where play or a seek started, on the unwrapped clock: the first cues are taken from there
    this.cueGeneration = 0;  // moves on when the cues start afresh: a frame's cues from before are dropped
    this.signalsLoad = null; // the `signals` fetch: a promise of { text } or { error }
    this.signalsRequest = 0;
    this.signalsAbort = null; // stops the `signals` fetch when a newer value replaces it
    this.soundOut = null;    // the cues' sound out (sound-out.js), with `sound` or `audio`
    this.soundFiles = {};    // the `sounds` property
    this.soundMapRequest = 0;
    this.soundMapLoad = null; // the `sounds` map's fetch, while it is under way
    this.soundMapAbort = null; // stops it when newer sounds replace it
    this.soundEpoch = 0;     // which voices the page holds (widget-core.js voicesFor)
    this.soundDriver = null; // the engine those voices came from
    this.soundWant = 0;      // which turning on is current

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
    if (name === "audio") {
      this.#setAudio(value);
      this.#soundCheck();
      return;
    }
    if (name === "sound") return this.#soundCheck();
    if (name === "sounds") {
      // An export meanwhile waits for the map.
      const load = this.#loadSoundMap(value).then((files) => {
        if (this.soundMapLoad === load) this.soundMapLoad = null;
        return files;
      });
      this.soundMapLoad = load;
      return load;
    }
    if (name === "signals") return this.#loadSignals(value);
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
    this.#soundCheck();
    // Moved in the document: disconnect stopped the engine, so open again
    // (the time is kept).
    if (!this.driver && this._source != null && this.opening == null) this.#open();
  }

  disconnectedCallback() {
    this.pause();
    this.#soundOff();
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
      if (fromSource && this.#autoplays()) this.playAfterOpen = true;
      return;
    }
    const generation = ++this.generation;
    const text = this._source;
    // Autoplay is for a program given to it, not for a restart after a
    // timeout or a move in the document (which would only meet the same
    // slow frame again).
    // Kept on the element so that a pause while it opens cancels it.
    this.playAfterOpen = this.playing || this.playAfterOpen || (fromSource && this.#autoplays());
    this.stopped = false;
    // No frames while it opens: one asked for now is drawn after the open,
    // at the new movie's time.
    this.opening = generation;
    this.playing = false;
    this.audio?.pause();   // the soundtrack waits for the film (play() after the open starts both)
    this.#silence();       // and the old movie's cues already scheduled stop (Codex, PR #718)
    if (this.inflight) this.#dropDriver();
    let opening = null;
    let driver = null;
    let pending = null;
    try {
      // The `signals` file first: the movie opens with them (its setup may
      // read them), or not at all.
      // A newer `signals` while it waited is waited for in its place.
      const read = await this.#signalsText(() => generation !== this.generation);
      if (generation !== this.generation) return;
      pending = read.load;
      const signals = read.text;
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
        text, scale: scale > 0 ? scale : null, want: (this.clientWidth || 0) * dpr, maxScale: dpr, signals,
      });
      this.inflight = opening;
      const opened = await guard(opening, driver, this.#timeout(), "opening the movie", "the player");
      if (this.inflight === opening) this.inflight = null;
      if (generation !== this.generation) return;
      // `signals` changed while the engine opened (Codex, PR #718): open
      // again with the new ones (a play asked for carries over).
      if (this.signalsLoad !== pending) {
        this.opening = null;
        this.#open();
        return;
      }
      this.meta = opened.meta;
      this.canvas.style.aspectRatio = `${this.meta.pixel_width} / ${this.meta.pixel_height}`;
      this.#label();
      this.err.textContent = "";
      this.time = Math.min(this.time, this.meta.duration);
      this.round = 0;
      this.#forgetCues();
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
    // Playing, with sound on: the movie's cues due before the next frame
    // (sound-out.js CueSchedule), on the unwrapped clock (a loop's rounds
    // end to end, so each round plays them again). The interval is the
    // step since the last frame asked for (a slow movie's frames come
    // further apart), at least one frame and at most half a second.
    const out = this.soundOut;
    if (out && this.soundDriver !== driver) {
      out.clearVoices();   // a new engine sends the voices again
      this.soundEpoch++;
      this.soundDriver = driver;
    }
    let cues = null;
    if (out && !out.running) {
      // The page's sound is held up (its context suspended) while the film
      // runs on: the cues passed meanwhile are not played late when it runs
      // again (#722). Where play started is kept: a context still starting
      // takes the first cues from there.
      this.lastU = null;
      this.heldCues = [];
      out.dropCues();
    } else if (out && this.playing && meta.cues?.length) {
      const u = this.round * meta.duration + at;
      let from = u;
      let step = this.lastU != null && u > this.lastU ? u - this.lastU : 0;
      // The first frame since play or a seek takes from where it started,
      // unless it came later than CueSchedule's stale limit (0.25 s): then,
      // as for any late frame, from its own time (Codex, PR #718: from
      // further back the next frame took the same cues again).
      if (this.lastU == null && this.playFrom != null && u >= this.playFrom && u - this.playFrom <= 0.25) {
        from = this.playFrom;
        step = u - from + 1 / meta.fps;
      }
      this.playFrom = null;
      this.lastU = u;
      cues = out.takeCues(meta.cues, meta.duration, from, Math.max(1 / meta.fps, Math.min(step, 0.5)), this.#loops());
    }
    const sound = out?.request(this.soundEpoch, cues) ?? null;
    const cueGeneration = this.cueGeneration;
    const began = performance.now();
    const frame = driver.frame(at, signals, [], null, [], sound);
    this.framedAt += performance.now() - began;   // drawing on the page's thread is not a wait for a frame
    this.inflight = frame;
    guard(frame, driver, this.#timeout(), `the frame at ${at.toFixed(2)} s`, "the player")
      .then((r) => {
        // The voices first, whatever became of the frame: the engine counts
        // them as sent.
        if (r.voices && out === this.soundOut && r.voices.epoch === this.soundEpoch) out.addVoices(r.voices);
        if (generation !== this.generation) return false;
        // The cues it took, each at its own time against the clock as it
        // is now (a slow frame does not put them late against the sound).
        if (cues && out === this.soundOut && this.playing && cueGeneration === this.cueGeneration) {
          // Those past a loop where the film may wait for the soundtrack
          // are kept until the round starts (Codex, PR #731).
          const end = this.#loopMayWait() ? (this.round + 1) * meta.duration : Infinity;
          this.heldCues.push(...cues.filter((c) => c.at >= end));
          this.#playCues(cues.filter((c) => c.at < end));
        }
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
    if (this.audioAway === "looping") this.audioAway = "ending";   // it joins here instead
    this.#forgetCues();   // the cues skipped over are not played
    if (this.playing) {
      // Nor those already scheduled from where it was (Codex, PR #718).
      this.#silence();
      this.#gesture();
      this.playFrom = this.round * (this.meta?.duration ?? 0) + this.time;
    }
    if (this.audio && this.#audioTo(this.time) && this.playing) this.#audioPlay();
    if (this.stopped) this.#open();   // the request waits for the open
    return this.#request();
  }

  /**
   * Render the movie to a video file (export.js exportVideo): `format`
   * "mp4" or "webm" (default: the first the browser can encode), `sound`
   * false to leave the movie's own sounds out, `onProgress(done, total)`
   * after each frame, `signal` an AbortSignal that stops it. The whole film
   * from its start, with what the player has when this is called: the
   * `signals` file, the `audio` soundtrack from its first sample, at its own
   * level and rate whatever `audioElement` is set to, and the `sounds`
   * files. In a Worker of its own where the page can start one (unless
   * `thread="main"`), with no timeout: a frame takes what it takes. The
   * player goes on as it was. A promise of exportVideo's result, `blob` the
   * file; it rejects before the first frame when the signals or the
   * soundtrack cannot be read, or when the `signals` or `sounds` it waits
   * for are replaced before they are here (never a film of two halves).
   */
  async exportVideo({ format, sound = true, onProgress, signal } = {}) {
    const text = this._source;
    if (!text) throw new Error("the player has no program to export");
    signal?.throwIfAborted();
    const url = this.getAttribute("wasm") ?? new URL("psanim.wasm", import.meta.url).href;
    const [module, signals, { soundtrack, sounds }] = await orStopped(Promise.all([
      compiled(url), this.#exportSignals(), this.#exportSounds({ sound, signal }),
    ]), signal);
    signal?.throwIfAborted();
    const options = { format, sound, signals, soundtrack, sounds };
    const r = await this.#exportIn(module, text, options, { onProgress, signal });
    if (soundtrack && !r.audio) {
      console.warn(`psanim-player: the ${r.format} was saved without its soundtrack: this browser cannot encode its sound`);
    }
    return r;
  }

  /** The `signals` text of the load the player has now, for an export. */
  async #exportSignals() {
    const load = this.signalsLoad;
    if (!load) return null;
    const r = await load;
    if (r.error?.name === "AbortError") throw new Error("the player's signals changed while the export waited for them");
    if (r.error) throw r.error;
    return r.text;
  }

  /** The export's sound files, decoded on the page (a Worker cannot): the
   * soundtrack, and with `sound` the `sounds` map's, one that cannot be read
   * as its Error (the export's only if the movie plays it: here it is a
   * warning, and the cue silent). */
  async #exportSounds({ sound, signal }) {
    const track = this.audio && (this.audio.src || this.getAttribute("audio"));
    const given = sound ? this.soundMapLoad ?? this.soundFiles : {};
    const entries = async () => {
      const files = await given;
      if (!files) throw new Error("the player's sounds changed while the export waited for them");
      return Object.entries(files).map(([name, v]) => [name, soundEntry(name, v)]).filter(([, entry]) => entry);
    };
    if (!track && !(await entries()).length) return { soundtrack: null, sounds: {} };
    const { loadSoundtrack, loadSoundFile } = await import("./export.js");
    const [soundtrack, sounds] = await Promise.all([
      track ? loadSoundtrack(track, { signal }).catch((e) => {
        signal?.throwIfAborted();
        throw Object.assign(new Error(`${e?.message ?? e}; without the player's \`audio\` attribute the film is saved with no soundtrack`), { name: "ExportError" });
      }) : null,
      entries().then((list) => Promise.all(list.map(async ([name, { url, gain }]) =>
        [name, await loadSoundFile(url, { gain, signal }).catch((e) => (e instanceof Error ? e : new Error(String(e))))]))),
    ]);
    return { soundtrack, sounds: Object.fromEntries(sounds) };
  }

  /** Run the export (export.js exportVideo with `options`) in a Worker, or
   * on the page's thread where it cannot. */
  async #exportIn(module, text, options, { onProgress, signal }) {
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
        return await exportVideo(engine, text, { ...options, onProgress, signal });
      } finally {
        try { engine.close(); } catch { /* the export's own error, if any, is the one to show */ }
      }
    };
    if (!worker) return onPage();
    let started = false;
    try {
      const r = await orStopped(new Promise((resolve, reject) => {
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
        // The samples are copied, not transferred: the page's thread needs
        // them if this Worker never starts.
        worker.postMessage({ module, text, ...options });
      }), signal);
      if (!r.fallback) return r.value;
    } finally {
      worker.terminate();
    }
    signal?.throwIfAborted();
    return onPage();
  }

  play() {
    if (this.playing) return;
    // Called from a click (the play button, or the page's own): the sound
    // may start now, as the browsers' autoplay rule wants.
    this.#gesture();
    if (this.stopped) {
      this.playAfterOpen = true;
      this.#open();
      return;
    }
    if (!this.meta) return;
    if (this.time >= this.meta.duration - 1e-3) this.time = 0;
    this.playing = true;
    this.#icon();
    this.#forgetCues();
    if (this.audioAway !== "loading") this.audioAway = null;
    if (this.audio && this.#audioTo(this.time)) this.#audioPlay();
    this.lastTick = performance.now();
    // The cues are taken from where it starts, so one at that very time
    // plays (Codex, PR #718: a cue at 0 was skipped, the first frame
    // coming an animation frame later).
    this.playFrom = this.round * this.meta.duration + this.time;
    const loop = (this.loop = (this.loop ?? 0) + 1);
    const tick = (now) => {
      if (!this.playing || loop !== this.loop) return;
      this.framedAt = performance.now();
      if (!this.#advance(now)) return;
      // While a frame is being drawn the newest time asked for is drawn
      // next: a slow frame drops frames rather than falling behind.
      this.#request();
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
    this.framedAt = performance.now();
    if (!this.audio) return;
    const unseen = setInterval(() => {
      if (this.playing && loop === this.loop) this.#unseen();
      else clearInterval(unseen);
    }, UNSEEN);
  }

  /** Bring the film's clock to `now`, over its end or round its loop with
   * the soundtrack. False when that ended it. `unseen`: from `#unseen`. */
  #advance(now, unseen = false) {
    const a = this.audio;
    if (a && !this.audioAway && this.#audioMisled()) this.#audioReload();
    const was = this.time;
    if (this.#audioEnds()) {
      // The film waits those few milliseconds, so that both start
      // together; an end that is never told is not waited for. From here,
      // not from the event: played again inside `ended`, WebKit's sound
      // now and then says it plays and stands still.
      const late = performance.now() - this.audioAwayAt > 100;
      if (late) a.pause();
      if (late || this.audioTold) this.#audioBack();
    } else if (a && this.#audioDrives()) {
      // The soundtrack's clock is the film's.
      this.time = a.currentTime;
    } else {
      // (A frame's time may be a little before `#unseen`'s last.)
      this.time += Math.max(0, now - this.lastTick) / 1000;
    }
    this.lastTick = Math.max(now, this.lastTick);
    if (this.time >= this.meta.duration) {
      if (this.#loops() && a && !this.audioAway && this.#audioEnding()) {
        this.time = was;
        this.#audioLeaves("looping");
      } else if (this.#loops()) {
        // Unseen it may be up to a second past the end: the next round is
        // heard from its start, not from there, which may be past the end
        // of a short sound (Codex, PR #880).
        this.time = unseen ? 0 : this.time % this.meta.duration;
        this.round++;
        // The sound goes round with it (or, past its end, plays again).
        if (a && this.#audioTo(this.time)) this.#audioPlay();
        this.#playHeldCues();
      } else {
        this.time = this.meta.duration;
        // Not seen, the last frame is drawn when the page is seen again:
        // drawing on the page's thread would keep the sound going.
        if (unseen) requestAnimationFrame(() => this.#request());
        else this.#request();
        this.pause();
        return false;
      }
    }
    return true;
  }

  /** A page that is not seen gets no animation frames, but its soundtrack
   * plays on: the film's end and its loop come to it from here, by the
   * sound's own events and a timer (#872). Nothing is drawn, and the cues
   * passed are not played. */
  #unseen() {
    const now = performance.now();
    if (!this.playing || now - this.framedAt < UNSEEN) return;
    // The last `timeupdate` comes when the sound is over and `ended` is not
    // told yet: played again from there, WebKit's now and then stands still.
    if (this.audio?.ended && !this.audioOver) return;
    this.heldCues = [];   // the last frame's, for a round nobody sees begin
    this.cueGeneration++;   // and those of a frame still being drawn
    this.#advance(now, true);
  }

  pause() {
    this.playing = false;
    this.playAfterOpen = false;
    this.audio?.pause();
    this.#forgetCues();
    this.#silence();   // the cues already scheduled stop with it
    this.#icon();
  }

  /** Whether the movie goes round at its end. */
  #loops() {
    return this.hasAttribute("loop") || !!this.meta?.loop;
  }

  /** `autoplay`, unless a soundtrack waits for the play button. */
  #autoplays() {
    return this.hasAttribute("autoplay") && !this.hasAttribute("audio");
  }

  /** The cues start afresh from the next frame: after a seek, a pause, a
   * new movie (sound-out.js CueSchedule). */
  #forgetCues() {
    this.lastU = null;
    this.heldCues = [];
    this.cueGeneration++;
    this.soundOut?.cueSchedule?.reset();
  }

  /** Play cues, each at its own time against the clock as it is now. */
  #playCues(cues) {
    // The film runs at the soundtrack's rate while it drives (#722).
    const rate = this.#audioDrives() ? this.audio.playbackRate : 1;
    this.soundOut?.playCues(cues, { position: this.round * this.meta.duration + this.time, rate });
  }

  /** A round starts: the cues kept for it play, but not those it is long
   * past (a hidden page's frames stop), as in CueSchedule. */
  #playHeldCues() {
    const now = this.round * this.meta.duration + this.time;
    const cues = this.heldCues.filter((c) => now - c.at <= 0.25);
    this.heldCues = [];
    if (cues.length) this.#playCues(cues);
  }

  /** Stop the cues already scheduled (the sound out fades out and lets
   * the context go); the next play or seek starts it again, and the engine
   * sends the voices again for the new epoch. */
  #silence() {
    // On a context at rest too, if it holds cues: they would sound once it
    // runs again, the film paused (#819).
    const out = this.soundOut;
    if (!out?.running && !out?.playing.length) return;
    out.stop();
    this.soundEpoch++;
  }

  // The soundtrack (`audio`).

  #setAudio(value) {
    const old = this.audio;
    // A soundtrack added, changed or taken away while playing: pause, and
    // the play button starts the film and the new sound together (Codex,
    // PR #718: one added to a playing film froze it at the sound's 0).
    if (this.playing) this.pause();
    if (old) {
      old.pause();
      old.removeAttribute("src");
      try { old.load(); } catch { /* nothing to drop */ }
      this.audio = null;
    }
    if (!value) return;
    const a = document.createElement("audio");
    a.preload = "auto";
    try { a.src = new URL(value, document.baseURI).href; } catch { a.src = value; }
    this.audio = a;
    this.audioWarned = false;
    this.audioAway = null;
    this.audioLoadedAt = -Infinity;
    a.addEventListener("timeupdate", () => { if (a === this.audio) this.#unseen(); });
    a.addEventListener("ended", () => {
      if (a !== this.audio) return;
      this.audioTold = this.audioOver = true;
      // Just after the event, not inside it (`#advance` says why). A hidden
      // page's timers come once a second; a message comes at once.
      const { port1, port2 } = new MessageChannel();
      port1.onmessage = () => {
        port1.close();
        if (a === this.audio) this.#unseen();
      };
      port2.postMessage(null);
    });
    a.addEventListener("error", () => this.#audioWarn(`cannot play ${value}: ${a.error?.message || `media error ${a.error?.code}`}`));
  }

  /** The soundtrack's length in seconds (Infinity until it is known). */
  #audioLength() {
    const d = this.audio?.duration;
    return Number.isFinite(d) ? d : Infinity;
  }

  /** Whether the soundtrack's clock is the film's now: it plays (or waits
   * to), has not ended, and the film is not past its end. */
  #audioDrives() {
    const a = this.audio;
    return !!a && !this.audioAway && !a.error && !a.ended && this.time < this.#audioLength();
  }

  /** Put the soundtrack at film time `t`; false when the sound has no `t`
   * (past its end: the frame clock carries the film there), failed, or is
   * away for a moment (`audioAway`: it joins the film when it is back). */
  #audioTo(t) {
    const a = this.audio;
    if (!a || a.error || this.audioAway) return false;
    if (this.#audioMisled() && this.#audioReload()) return false;
    const len = this.#audioLength();
    if (t >= len) {
      a.pause();
      return false;
    }
    if (this.playing && this.#audioEnding()) {
      this.#audioLeaves("ending");
      return false;
    }
    if (a.ended || Math.abs(a.currentTime - t) > 0.005) a.currentTime = t;
    return true;
  }

  /** Whether the soundtrack is at its end but the browser has not said so
   * yet (it pauses the sound then). Moved now, WebKit takes the end it was
   * about to tell for one at the new place, and the sound stops there for
   * good (#729): so it is moved once the end is told. */
  #audioEnding() {
    const a = this.audio;
    return !a.error && !a.paused && a.currentTime >= this.#audioLength() - 0.03;
  }

  /** Whether the film waits at its loop for the soundtrack's end, or may
   * have to: the sound still plays and is no longer than the film. */
  #loopMayWait() {
    const a = this.audio;
    if (!a || !this.#loops()) return false;
    if (this.audioAway) return this.audioAway === "looping";
    return !a.error && !a.paused && !a.ended && this.#audioLength() <= this.meta.duration + 0.1;
  }

  /** The soundtrack's clock is not the film's until `#audioBack`. */
  #audioLeaves(why) {
    this.audioAway = why;
    this.audioTold = false;
    this.audioAwayAt = performance.now();
  }

  /** Whether the film waits for the soundtrack's end: to go round with it
   * ("looping"), or to go on where it was sought ("ending"). */
  #audioEnds() {
    return this.audioAway === "looping" || this.audioAway === "ending";
  }

  /** Whether the browser's idea of the soundtrack's length is false:
   * shorter than what it has already played of it (#729). A short sound, an
   * end, a pause or a slow network never is. */
  #audioMisled() {
    const { duration, played } = this.audio;
    return Number.isFinite(duration) && played?.length > 0 && played.end(played.length - 1) > duration + 0.05;
  }

  /** Load the soundtrack again, which gives it its length back; the film
   * goes on by the frame clock and the sound joins it there. At most once a
   * second: false when it was only just done. */
  #audioReload() {
    const a = this.audio;
    const now = performance.now();
    if (now - this.audioLoadedAt < 1000) return false;
    this.audioLoadedAt = now;
    this.#audioLeaves("loading");
    const rate = a.playbackRate;   // load() sets it back
    a.addEventListener("loadedmetadata", () => {
      if (a !== this.audio || this.audioAway !== "loading") return;
      a.playbackRate = rate;
      this.#audioBack(true);
    }, { once: true });
    a.load();
    return true;
  }

  /** The soundtrack is back: it joins the film where that is now. */
  #audioBack(reloaded = false) {
    const looped = this.audioAway === "looping" && this.playing;
    if (looped) {
      this.time = 0;
      this.round++;
    }
    this.audioAway = null;
    if (this.playing && this.#audioTo(this.time)) this.#audioPlay(reloaded);
    if (looped) this.#playHeldCues();
  }

  /** Play it. Refused after a reload, the film does not wait for a click:
   * it was playing, and goes on without. */
  #audioPlay(reloaded = false) {
    const a = this.audio;
    this.audioOver = false;   // until its next `ended`
    let p;
    try {
      p = a.play();
    } catch (e) {
      p = Promise.reject(e);
    }
    Promise.resolve(p).catch((e) => {
      if (a !== this.audio) return;
      // Refused without a gesture: the film waits for the play button too.
      if (e?.name === "NotAllowedError" && reloaded) {
        this.audioAway = "refused";
        this.#audioWarn("the browser did not start the sound again: pause and play for it");
      } else if (e?.name === "NotAllowedError") {
        if (this.playing) this.pause();
        this.#audioWarn("the browser starts the sound only from a click: press play");
      } else if (e?.name !== "AbortError") {
        this.#audioWarn(`cannot play ${this.getAttribute("audio")}: ${e?.message ?? e}`);
      }
    });
  }

  #audioWarn(message) {
    if (this.audioWarned) return;
    this.audioWarned = true;
    console.warn(`psanim-player: ${message}`);
  }

  // The signals file (`signals`).

  /** The `signals` file's text (null without one) and the load it came
   * from, once it is here; a newer `signals` meanwhile is waited for in its
   * place, until `stale()`. Throws when it cannot be read. */
  async #signalsText(stale) {
    let load = this.signalsLoad;
    while (load) {
      const r = await load;
      if (stale()) break;
      if (this.signalsLoad === load) {
        if (r.error) throw r.error;
        return { load, text: r.text };
      }
      load = this.signalsLoad;
    }
    return { load, text: null };
  }

  /** Fetch the `signals` file; the movie opens again with it (an open
   * waits for it). Only the newest request counts: it stops the fetch
   * before it, so an open waiting for one that stalled goes on (#722). */
  #loadSignals(value) {
    const request = ++this.signalsRequest;
    this.signalsAbort?.abort();
    this.signalsAbort = value ? new AbortController() : null;
    if (!value) {
      this.signalsLoad = null;
    } else {
      let url = value;
      try { url = new URL(value, document.baseURI).href; } catch { /* as given */ }
      this.signalsLoad = fetch(url, { signal: this.signalsAbort.signal })
        .then((r) => {
          if (!r.ok) throw new Error(`cannot fetch the signals ${value}: ${r.status}`);
          return r.text();
        })
        .then((text) => ({ text }), (e) => ({ error: e instanceof Error ? e : new Error(String(e)) }));
    }
    const load = this.signalsLoad;
    Promise.resolve(load).then(() => {
      // An open under way waits for this one itself.
      if (request !== this.signalsRequest || this._source == null || this.opening != null || !this.isConnected) return;
      this.#open();
    });
  }

  // The cues' sound (`sound`, `sounds`; on with `audio`).

  #soundWanted() {
    return this.hasAttribute("sound") || this.hasAttribute("audio");
  }

  #soundCheck() {
    if (this.#soundWanted() && this.isConnected) this.#soundOn();
    else this.#soundOff();
  }

  #soundOn() {
    if (this.soundOut) return;
    const want = ++this.soundWant;
    soundOuts().then(({ SoundOut }) => {
      if (want !== this.soundWant || this.soundOut || !this.isConnected || !this.#soundWanted()) return;
      this.soundOut = new SoundOut({ warn: (m) => console.warn(m.replace(/^psanim-widget/, "psanim-player")) });
      this.soundOut.setFiles(this.soundFiles);
      this.soundEpoch++;
      this.soundDriver = null;
      if (this.playing) this.#gesture();
    }).catch((e) => console.warn(`psanim-player: no sound: ${e?.message ?? e}`));
  }

  #soundOff() {
    this.soundWant++;
    this.soundOut?.stop();
    this.soundOut = null;
  }

  /** From the play button (a user gesture): let the page's sound run. */
  #gesture() {
    if (!this.#soundWanted()) return;
    resumePageContext();
    try {
      if (this.soundOut && !this.soundOut.running) this.soundOut.start();
    } catch (e) {
      console.warn(`psanim-player: no sound: ${e?.message ?? e}`);   // no Web Audio
    }
  }

  /** The soundtrack's <audio> element, or null without `audio`. */
  get audioElement() {
    return this.audio;
  }

  /** The `sounds` map: a sound's name to a sound file's URL, or to
   * `{ file: URL, gain }`. */
  get sounds() {
    return { ...this.soundFiles };
  }

  set sounds(map) {
    if (map != null && typeof map !== "object") throw new TypeError("sounds is an object of names to URLs");
    ++this.soundMapRequest;   // a map the attribute is still fetching is superseded
    this.soundMapAbort?.abort();
    this.soundMapLoad = null;
    this.#setSoundFiles(map);
  }

  #setSoundFiles(map) {
    this.soundFiles = { ...(map ?? {}) };
    this.soundOut?.setFiles(this.soundFiles);
  }

  /** The `sounds` attribute, as <psanim-widget>'s: only the newest
   * request is kept (it stops the one before it); one that fails is a
   * warning, and the map before it stays. A promise of the files the player
   * then has, null when a newer request took its place. */
  async #loadSoundMap(value) {
    const request = ++this.soundMapRequest;
    this.soundMapAbort?.abort();
    const { signal } = (this.soundMapAbort = new AbortController());
    if (!value) {
      this.#setSoundFiles({});
      return this.soundFiles;
    }
    try {
      const url = new URL(value, globalThis.document?.baseURI).href;
      const r = await fetch(url, { signal });
      if (!r.ok) throw new Error(`${r.status}`);
      const map = await r.json();
      if (request !== this.soundMapRequest) return null;
      if (map == null || typeof map !== "object" || Array.isArray(map)) {
        throw new Error("it is not a JSON object of names");
      }
      this.#setSoundFiles(soundMapFrom(map, url));
    } catch (e) {
      if (request !== this.soundMapRequest) return null;
      console.warn(`psanim-player: sounds="${value}": ${e?.message ?? e}`);
    }
    return this.soundFiles;
  }

  /** What the cues' sound out has done (sound-out.js `report`), or null
   * while it is off. */
  get soundStats() {
    return this.soundOut?.report() ?? null;
  }
}

customElements.define("psanim-player", PsAnimPlayer);
