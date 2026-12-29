// Just enough of a browser to run <psanim-widget> and <psanim-player> in
// Node (`node --test`), with a clock, animation frames and fetches the
// test controls. Imported before the element's module.

import { openMovie } from "../widget-core.js";

export const env = {
  now: 0,              // performance.now(), in milliseconds
  frames: [],          // requestAnimationFrame callbacks waiting
  intervals: new Set(), // setInterval callbacks, run by `intervals()`
  fetches: new Map(),  // url -> a function giving the Response (or a promise of one)
  workers: [],         // FakeWorkers made
  engine: null,        // an engine for openMovie (widget-core.js): opens answer with it, not env.meta
  pageListeners: new Map(), // the document's listeners: type -> Set of functions
};

/** Fire the document's listeners for `type` (a gesture anywhere on the page). */
export function pageEvent(type, e = {}) {
  for (const f of [...(env.pageListeners.get(type) ?? [])]) f({ type, ...e });
}

/** Run the waiting animation frames once, at `env.now`. */
export function animationFrame() {
  const due = env.frames;
  env.frames = [];
  for (const f of due) f?.(env.now);
}

/** Run each setInterval callback once. */
export function intervals() {
  for (const f of [...env.intervals]) f();
}

/** Let promises and posted messages settle. */
export async function settle(times = 20) {
  for (let i = 0; i < times; i++) await new Promise((r) => setImmediate(r));
}

Object.defineProperty(globalThis, "performance", {
  value: { now: () => env.now }, configurable: true, writable: true,
});
globalThis.devicePixelRatio = 1;
globalThis.requestAnimationFrame = (f) => env.frames.push(f) - 1;
globalThis.setInterval = (f) => { env.intervals.add(f); return f; };
globalThis.clearInterval = (f) => { env.intervals.delete(f); };
globalThis.cancelAnimationFrame = (id) => { env.frames[id] = null; };
globalThis.fetch = async (url, { signal } = {}) => {
  signal?.throwIfAborted();
  const respond = env.fetches.get(String(url));
  if (!respond) return { ok: false, status: 404 };
  if (!signal) return respond();
  return new Promise((resolve, reject) => {   // a fetch still waiting ends when it is aborted
    signal.addEventListener("abort", () => reject(signal.reason), { once: true });
    Promise.resolve(respond()).then(resolve, reject);
  });
};

class Stub {
  constructor() {
    this.style = {};
    this.attributes = new Map();
    this.textContent = "";
    this.innerHTML = "";
    this.value = "0";
    this.width = 0;
    this.height = 0;
  }
  addEventListener() {}
  setAttribute(k, v) { this.attributes.set(k, String(v)); }
  getAttribute(k) { return this.attributes.has(k) ? this.attributes.get(k) : null; }
  removeAttribute(k) { this.attributes.delete(k); }
  getContext() { return { putImageData() {} }; }
  getBoundingClientRect() { return { left: 0, top: 0, width: 1, height: 1 }; }
  replaceWith() {}
}

globalThis.HTMLCanvasElement = class HTMLCanvasElement extends Stub {
  transferControlToOffscreen() { return { offscreen: true }; }
};
globalThis.OffscreenCanvas = class OffscreenCanvas {};

function stubFor(selector) {
  return selector === "canvas" ? new HTMLCanvasElement() : new Stub();
}

globalThis.document = {
  visibilityState: "visible",
  createElement: (tag) => stubFor(tag),
  addEventListener(type, f) {
    if (!env.pageListeners.has(type)) env.pageListeners.set(type, new Set());
    env.pageListeners.get(type).add(f);
  },
  removeEventListener(type, f) { env.pageListeners.get(type)?.delete(f); },
};

globalThis.HTMLElement = class HTMLElement {
  constructor() {
    this._attrs = new Map();
    this.isConnected = true;
    this.clientWidth = 300;
    this.clientHeight = 0;
    this.listeners = [];
  }
  attachShadow() {
    const parts = new Map();
    return {
      set innerHTML(_) {},
      querySelector: (s) => {
        if (!parts.has(s)) parts.set(s, stubFor(s));
        return parts.get(s);
      },
    };
  }
  getAttribute(k) { return this._attrs.has(k) ? this._attrs.get(k) : null; }
  hasAttribute(k) { return this._attrs.has(k); }
  /** Set an attribute and run the element's callback, as a browser does. */
  setAttribute(k, v) {
    const old = this.getAttribute(k);
    this._attrs.set(k, String(v));
    if (this.constructor.observedAttributes?.includes(k)) return this.attributeChangedCallback?.(k, old, String(v));
  }
  /** Kept, so a test can deliver an event with `fire`. */
  addEventListener(type, f) {
    this.handlers ??= new Map();
    if (!this.handlers.has(type)) this.handlers.set(type, []);
    this.handlers.get(type).push(f);
  }
  /** Run the element's own listeners for `type` with `e` (a press, say). */
  fire(type, e = {}) {
    for (const f of this.handlers?.get(type) ?? []) f(e);
  }
  dispatchEvent(e) { this.listeners.push(e); return true; }
};

globalThis.customElements = { define() {} };
// Node before 19 has no CustomEvent.
globalThis.CustomEvent ??= class CustomEvent extends Event {
  constructor(type, init) { super(type); this.detail = init?.detail; }
};
globalThis.IntersectionObserver = class {
  constructor(cb) { this.cb = cb; }
  observe() { this.cb([{ isIntersecting: true }]); }
  disconnect() {}
};
// A resize is delivered by the test: `element.ro.resized()`.
globalThis.ResizeObserver = class {
  constructor(cb) { this.cb = cb; }
  observe() {}
  disconnect() {}
  resized() { this.cb([]); }
};
globalThis.ImageData = class { constructor(data, width, height) { Object.assign(this, { data, width, height }); } };

/**
 * A Worker that answers the widget worker's protocol (web/widget-worker.js)
 * without an engine: `open` gives `env.meta`; each `frame` is recorded with
 * its time and signals, and answers `slept` when `sleeps(frame)` says so.
 * `printed(d)` is what an open or frame printed; `answer(frame, d)` adds to a
 * frame's result (its `sounds`, `voices`). A message `holds(d)` says
 * to keep is begun but not answered until `release()` (a slow frame).
 */
globalThis.Worker = class FakeWorker {
  constructor() {
    this.frames = [];
    this.opens = [];
    this.sleeps = () => false;
    this.printed = () => "";
    this.answer = () => ({});
    this.hits = () => [];                       // the names a `hits` call answers
    this.hitAsks = [];
    this.posted = [];                           // the events and clears, which have no answer
    this.holds = env.holds ?? (() => false);   // env.holds: for the next Workers made
    this.held = [];
    this.terminated = false;
    env.workers.push(this);
  }
  postMessage(d) {
    if (this.terminated) return;
    if (d.id == null) {
      if (d.type === "event" || d.type === "clear" || d.type === "clearHits") this.posted.push(d);
      return;
    }
    queueMicrotask(() => {
      if (this.terminated) return;
      this.onmessage?.({ data: { id: d.id, begun: true } });
      let value;
      if (d.type === "open") {
        this.opens.push(d);
        if (env.engine) {
          try { value = openMovie(env.engine, {}, d); } catch (e) { this.onmessage?.({ data: { id: d.id, ok: false, text: e.message } }); return; }
        } else value = { meta: env.meta, scale: 1, printed: this.printed(d) };
      }
      if (d.type === "hits") {
        this.hitAsks.push({ x: d.x, y: d.y, t: d.t });
        value = this.hits(d);
      }
      if (d.type === "frame") {
        const frame = { at: d.at, signals: Object.fromEntries(d.signals), texts: Object.fromEntries(d.texts ?? []), audio: d.audio, sound: d.sound ?? null };
        this.frames.push(frame);
        const slept = this.sleeps(frame);
        value = { ms: 0, steps: 0, slept, printed: this.printed(d), sounds: [], ...(slept ? {} : this.answer(frame, d)) };
      }
      const answer = () => { if (!this.terminated) this.onmessage?.({ data: { id: d.id, ok: true, value } }); };
      if (this.holds(d)) this.held.push(answer);
      else answer();
    });
  }
  /** Answer the messages held so far. */
  release() {
    const held = this.held;
    this.held = [];
    for (const answer of held) answer();
  }
  terminate() { this.terminated = true; }
};

/** The smallest WebAssembly module: what the elements fetch as psanim.wasm. */
export const emptyWasm = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);
