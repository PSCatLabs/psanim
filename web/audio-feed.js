// audio-feed.js: sound in a web page, as the audio contract's signals
// (docs/audio.md, #198), for <psanim-widget audio="...">. widget.js loads
// this module only when a widget listens, so a page without audio needs
// neither it nor its two helpers (audio-analysis.js, audio-worklet.js).
//
// A feed is one source of sound: the microphone, a file the feed plays
// itself, an <audio> or <video> element of the page, a MediaStream, or (for
// tests) any AudioNode. Its samples go through an AudioWorklet
// (audio-worklet.js), which copies every one of them, to an AudioAnalyzer
// on the page's thread (audio-analysis.js). An AnalyserNode would not do:
// polled once a frame it gives neither every 10 ms frame the onset rule
// needs nor 100 rows a second, and its own window and smoothing are not the
// contract's. The rows and onsets are timed on the page's clock
// (performance.now(), in milliseconds) at the moment they are heard, and
// kept for the last 10 s so a movie opened later (a resize) is given the
// recent past too.
//
// Feeds are shared: two widgets on one source and band count share one feed,
// one analysis. It runs while any widget wants it. A file is shared further:
// widgets on one "file:URL" with different band counts have a feed each (the
// analysis depends on the band count) but one <audio> element, one source
// node and so one decode; the song plays once and pauses when the last of
// them lets go.

import { AudioAnalyzer, WaveTail, waveBanks, waveHistoryFrames, DEFAULT_BANDS } from "./audio-analysis.js";

/** The rows a feed keeps for a movie opened later: 10 s. */
const KEEP_ROWS = 1000;

let shared = null;
/** The page's AudioContext, made on first use (one for every feed: an
 * element's source node belongs to one context for good). */
export function audioContext() {
  shared ??= new AudioContext({ latencyHint: "interactive" });
  return shared;
}

const modules = new WeakMap();   // context -> the worklet module, loading or loaded
const elementSources = new WeakMap(); // media element -> its source node, for good

function tapModule(ctx) {
  let p = modules.get(ctx);
  if (!p) {
    p = ctx.audioWorklet.addModule(new URL("audio-worklet.js", import.meta.url).href);
    modules.set(ctx, p);
  }
  return p;
}

/** A media element's source node. Once captured an element is heard only
 * through the context, so the node goes to the speakers and stays there,
 * whatever the feeds do. */
function elementSource(ctx, el) {
  let node = elementSources.get(el);
  if (!node) {
    node = ctx.createMediaElementSource(el);
    node.connect(ctx.destination);
    elementSources.set(el, node);
  }
  return node;
}

/** The file `url` ("file:" taken off) as one <audio> element per context,
 * with the feeds holding it: the element plays while any holds it. Keyed by
 * the resolved URL, so "song.mp3" and "./song.mp3" are one file. */
const fileSources = new WeakMap(); // context -> url -> { element, holders }

function fileSource(ctx, url) {
  let byUrl = fileSources.get(ctx);
  if (!byUrl) fileSources.set(ctx, (byUrl = new Map()));
  let key = url;
  try { key = new URL(url, globalThis.document?.baseURI).href; } catch { /* a bare name outside a page */ }
  let file = byUrl.get(key);
  if (!file) {
    const element = new Audio();
    element.crossOrigin = "anonymous";
    element.preload = "auto";
    element.src = url;
    byUrl.set(key, (file = { element, holders: new Set() }));
  }
  return file;
}

/** Context frames to times on the page's clock, anchored once a stream and
 * then counted in frames; anchored again when the two part by more than
 * 50 ms (a dropout, a context that was suspended). A frame's time is when
 * it is heard (getOutputTimestamp), or when it was processed where the
 * browser cannot say. */
class Clock {
  constructor(ctx) {
    this.ctx = ctx;
    this.anchor = null; // { frame, ms }
  }

  #estimate(frame) {
    const ctx = this.ctx, at = frame / ctx.sampleRate;
    const ts = ctx.getOutputTimestamp?.();
    if (ts && ts.contextTime > 0 && ts.performanceTime > 0) return ts.performanceTime + (at - ts.contextTime) * 1000;
    return performance.now() - (ctx.currentTime - at) * 1000;
  }

  /** A chunk starting at context frame `frame` arrived. */
  chunk(frame) {
    const est = this.#estimate(frame);
    if (!this.anchor || Math.abs(this.time(frame) - est) > 50) this.anchor = { frame, ms: est };
  }

  time(frame) {
    return this.anchor.ms + ((frame - this.anchor.frame) / this.ctx.sampleRate) * 1000;
  }
}

const feeds = new Map(); // source -> band count -> AudioFeed

/**
 * The feed for `source`: "mic", "file:URL", an HTMLMediaElement, a
 * MediaStream or an AudioNode; shared with any widget on the same source
 * and band count. `o.context`: an AudioContext of the caller's (default:
 * the page's, `audioContext()`).
 */
export function feedFor(source, o = {}) {
  const bands = Math.round(o.bands) || DEFAULT_BANDS;
  let feed = feeds.get(source)?.get(bands);
  if (!feed || (o.context && feed.ctx !== o.context)) {
    feed = new AudioFeed(source, { ...o, bands });
    feed.register();
  }
  return feed;
}

export class AudioFeed {
  constructor(source, { bands = DEFAULT_BANDS, context = null } = {}) {
    this.source = source;
    this.bands = bands;
    // A node can only be connected within its own context.
    this.ctx = context ?? (typeof AudioNode !== "undefined" && source instanceof AudioNode ? source.context : null);
    this.state = "idle";       // idle, starting, listening, denied, error, stopped
    this.message = "";
    this.users = new Set();    // who wants it running
    this.listeners = new Set();
    this.rows = [];            // [{ seq, t, level, bands, centre, frame }]
    this.onsets = [];          // [{ seq, t, index, frame }]
    this.seq = 0;
    this.lastRowT = -Infinity;
    this.element = null;       // the file's <audio> (shared by its feeds), for "file:URL"
    this.file = null;          // the shared file this feed holds while it runs
    this.run = 0;              // which start is current
    this.analysisMs = 0;       // time spent analysing, for the frame report
    this.samples = 0;
  }

  /** Be the feed widgets on this source and band count share. */
  register() {
    let byBands = feeds.get(this.source);
    if (!byBands) feeds.set(this.source, (byBands = new Map()));
    if (!byBands.has(this.bands)) byBands.set(this.bands, this);
  }

  /** No longer shared: only a feed on a page's object (an element, a node,
   * a stream) is let go, so the map does not keep the page's object alive;
   * one on "mic" or "file:URL" names nothing of the page and stays, so a
   * widget made later shares it (and its file goes on where it was). */
  #forget() {
    if (typeof this.source === "string") return;
    const byBands = feeds.get(this.source);
    if (byBands?.get(this.bands) === this) byBands.delete(this.bands);
    if (byBands && !byBands.size) feeds.delete(this.source);
  }

  /** Call `f(state, message)` on every change of state; returns an undo. */
  onStatus(f) {
    this.listeners.add(f);
    return () => {
      this.listeners.delete(f);
      // Nobody wants it or listens to it (its widgets were removed): let
      // the shared map drop it, and with it the page's element it names.
      if (!this.users.size && !this.listeners.size) this.#forget();
    };
  }

  #status(state, message = "") {
    this.state = state;
    this.message = message;
    for (const f of this.listeners) f(state, message);
  }

  /** `user` wants the feed running. The first start of a page wants a user
   * gesture (the context's resume, the microphone's prompt, a file's play),
   * so call it from one. */
  acquire(user) {
    this.users.add(user);
    this.register(); // a widget put back: shared again, unless another took its place
    if (this.state !== "starting" && this.state !== "listening") this.#start();
  }

  /** `user` no longer wants it; the last to leave stops it. */
  release(user) {
    this.users.delete(user);
    if (!this.users.size) this.#stop();
  }

  async #start() {
    const run = ++this.run;
    this.#status("starting");
    const stale = () => run !== this.run;
    try {
      const ctx = (this.ctx ??= audioContext());
      const resumed = ctx.state === "running" ? null : ctx.resume();
      let node;
      let made = null; // a node this start made, which only it may disconnect
      let play = null; // the feed's own element, to play once the tap is on
      let stream = null; // the microphone's stream this start opened
      const src = this.source;
      if (src === "mic") {
        if (!navigator.mediaDevices?.getUserMedia) throw new Error("this browser gives no microphone here (it needs https or localhost)");
        try {
          stream = await navigator.mediaDevices.getUserMedia({
            audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
          });
        } catch (e) {
          if (stale()) return;
          if (e?.name === "NotAllowedError" || e?.name === "SecurityError") {
            this.#status("denied", "microphone access was refused");
          } else {
            this.#status("error", `no microphone: ${e?.message ?? e}`);
          }
          return;
        }
        if (stale()) { stream.getTracks().forEach((t) => t.stop()); return; }
        this.stream = stream;
        node = made = this.micNode = ctx.createMediaStreamSource(stream);
      } else if (typeof src === "string" && src.startsWith("file:")) {
        // One element for the file whatever the band count: a feed on
        // another count shares it, and the file plays once.
        this.file = fileSource(ctx, src.slice(5));
        this.file.holders.add(this);
        this.element = this.file.element;
        node = elementSource(ctx, this.element);
        play = this.element; // once the tap hears it, so no sound goes by unheard
      } else if (typeof HTMLMediaElement !== "undefined" && src instanceof HTMLMediaElement) {
        node = elementSource(ctx, src);
      } else if (typeof MediaStream !== "undefined" && src instanceof MediaStream) {
        node = made = this.micNode = ctx.createMediaStreamSource(src);
      } else if (typeof AudioNode !== "undefined" && src instanceof AudioNode) {
        node = src;
      } else {
        throw new Error(`not a source of sound: ${src}`);
      }
      await tapModule(ctx);
      if (resumed) await resumed;
      if (stale()) {
        // Stopped (or started again) while this one waited. An element's
        // source node stays as it is: it is the element's way to the
        // speakers, for good.
        made?.disconnect();
        stream?.getTracks().forEach((t) => t.stop());
        return;
      }
      const tap = new AudioWorkletNode(ctx, "psanim-tap", {
        numberOfInputs: 1, numberOfOutputs: 1, outputChannelCount: [1],
        channelCount: 2, channelCountMode: "explicit", channelInterpretation: "speakers",
      });
      node.connect(tap);
      tap.connect(ctx.destination); // silence; keeps the tap pulled
      this.node = node;
      this.tap = tap;
      this.rate = ctx.sampleRate;
      this.analyzer = new AudioAnalyzer(this.rate, this.bands);
      this.waveTail = new WaveTail(waveHistoryFrames(this.rate));
      this.clock = new Clock(ctx);
      this.streamStart = null;
      tap.port.onmessage = (m) => { if (!stale()) this.#chunk(m.data); };
      if (play) {
        // A refused play (no click yet: a click on the widget tries again)
        // or a missing file fails here.
        await play.play().catch((e) => { throw new Error(`cannot play ${src.slice(5)}: ${e?.message ?? e}`); });
        if (stale()) return;
      }
      this.#status("listening");
    } catch (e) {
      if (stale()) return;
      this.#teardown();
      this.#status("error", String(e?.message ?? e));
    }
  }

  #chunk(chunk) {
    const { frame, left, right } = chunk;
    const started = performance.now();
    this.onChunk?.(chunk); // tests: every sample, as the tap gave it
    this.streamStart ??= frame;
    this.clock.chunk(frame);
    const n = left.length, mono = new Float32Array(n);
    for (let i = 0; i < n; i++) mono[i] = (left[i] + right[i]) / 2;
    this.waveTail.append(left, right);
    const out = this.analyzer.push(mono);
    for (const r of out.rows) {
      const f = this.streamStart + r.centre;
      // Times only go forward, across restarts too: a reading earlier than
      // a track's newest would start the track again.
      let t = this.clock.time(f);
      if (t <= this.lastRowT) t = this.lastRowT + 0.001;
      this.lastRowT = t;
      this.rows.push({ seq: ++this.seq, t, level: r.level, bands: r.bands, centre: r.centre, frame: f });
    }
    for (const i of out.onsets) {
      const f = this.streamStart + i;
      this.onsets.push({ seq: ++this.seq, t: this.clock.time(f), index: i, frame: f });
    }
    if (this.rows.length >= 2 * KEEP_ROWS) {
      this.rows.splice(0, this.rows.length - KEEP_ROWS);
      const oldest = this.rows[0].t;
      this.onsets = this.onsets.filter((o) => o.t >= oldest);
    }
    this.samples += n;
    this.analysisMs += performance.now() - started;
  }

  /** The rows and onsets after `cursor` (0 for everything kept), and the
   * cursor to pass next time. */
  take(cursor = 0) {
    return {
      rows: this.rows.filter((r) => r.seq > cursor),
      onsets: this.onsets.filter((o) => o.seq > cursor),
      cursor: this.seq,
    };
  }

  /** The waveform banks of the newest sound, or null before any came. */
  wave() {
    if (!this.waveTail?.written) return null;
    const h = this.waveTail.history();
    return waveBanks(h.left, h.right, this.rate);
  }

  #teardown() {
    if (this.tap) {
      this.tap.port.onmessage = null;
      this.tap.port.postMessage("stop");
      try { this.node?.disconnect(this.tap); } catch { /* already */ }
      this.tap.disconnect();
    }
    this.tap = null;
    if (this.micNode) this.micNode.disconnect();
    this.micNode = null;
    this.node = null;
    this.stream?.getTracks().forEach((t) => t.stop());
    this.stream = null;
    // The file's element pauses with its last holder, not with each feed.
    if (this.file) {
      this.file.holders.delete(this);
      if (!this.file.holders.size) this.file.element.pause();
      this.file = null;
    }
    this.analyzer = null;
  }

  #stop() {
    this.run++;
    this.#teardown();
    if (this.state !== "denied" && this.state !== "idle") this.#status("stopped");
  }
}
