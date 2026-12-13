// drivers.js: where an element's engine runs. <psanim-widget> and
// <psanim-player> both use these: a Worker of the element's own
// (widget-worker.js, drawing into the element's canvas through an
// OffscreenCanvas), or the page's main thread where Workers cannot.
// A driver has the same calls either way:
//   open(o)                      -> { meta, scale, printed }   (widget-core.js openMovie)
//   frame(at, signals, readings, audio, texts, sound) -> { ms, steps, slept, printed, sounds, voices } (drawFrame)
//   event(name, t), clear(name), close()
//   hits(x, y, t) -> names       (widget-core.js pressAt: with t, the press
//                                 also adds the topmost name's hit.NAME event)
//   clearHits()                  forget those events (a loop went round)
// and `thread`, "worker" or "main".

import { PsAnim, PsAnimError } from "./psanim.js";
import { openMovie, drawFrame, pressAt, clearHits } from "./widget-core.js";

// Compiled engines, one per wasm URL. A failed fetch or compile is
// forgotten, so a later element (or a retry) can try again.
const modules = new Map();
export function compiled(url) {
  let p = modules.get(url);
  if (!p) {
    p = fetch(url)
      .then((r) => {
        if (!r.ok) throw new Error(`cannot fetch ${url}: ${r.status}`);
        return r.arrayBuffer();
      })
      .then((bytes) => WebAssembly.compile(bytes));
    p.catch(() => modules.delete(url));
    modules.set(url, p);
  }
  return p;
}

/** Whether an error is a timeout's (from `guard`). */
export function timedOut(e) {
  return e?.timedOut === true;
}

/** Whether this browser can render an element in a Worker. */
export function workersWork() {
  return typeof Worker === "function" && typeof OffscreenCanvas === "function" &&
    typeof HTMLCanvasElement.prototype.transferControlToOffscreen === "function";
}

/**
 * `work` (a driver's call), or an error once it has taken longer than `ms`.
 * Only a Worker can be stopped: on the page's own thread nothing can
 * interrupt a frame, so there `work` is returned as it is. The time counts
 * from when the Worker starts on it (`work.begun`), not while it waits
 * behind an earlier call: that call has its own limit. `what` names the
 * work and `stopped` the thing stopped, for the message.
 */
export function guard(work, driver, ms, what, stopped) {
  if (driver?.thread !== "worker") return work;
  let timer;
  let settled = false;
  const late = new Promise((_, reject) => {
    const arm = () => {
      timer = setTimeout(() => {
        const e = new Error(
          `${what} took longer than ${ms} ms, so ${stopped} was stopped (its timeout attribute sets the limit)`);
        e.timedOut = true;
        reject(e);
      }, ms);
    };
    if (work.begun) work.begun.then(() => { if (!settled) arm(); });
    else arm();
  });
  return Promise.race([work, late]).finally(() => {
    settled = true;
    clearTimeout(timer);
  });
}

/** An element's engine on the page's main thread. */
export class PageDriver {
  constructor(module, canvas) {
    this.thread = "main";
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.ready = WebAssembly.instantiate(module, {}).then((instance) => {
      this.engine = new PsAnim(instance);
    });
  }
  async open(o) {
    await this.ready;
    this.hitTracks = new Set();
    return openMovie(this.engine, this.canvas, o);
  }
  async frame(at, signals, readings, audio, texts, sound) {
    return drawFrame(this.engine, this.ctx, at, signals, readings, audio, texts, sound);
  }
  event(name, t) { this.engine?.event(name, t); }
  clear(name) { this.engine?.clearEvents(name); }
  async hits(x, y, t) { return this.engine ? pressAt(this.engine, x, y, t, this.hitTracks) : []; }
  clearHits() { if (this.engine && this.hitTracks) clearHits(this.engine, this.hitTracks); }
  close() { this.engine?.close(); this.engine = null; }
}

/** An element's engine in a Worker of its own, drawing into the element's
 * canvas through an OffscreenCanvas. */
export class WorkerDriver {
  constructor(module, canvas) {
    this.thread = "worker";
    this.worker = new Worker(new URL("widget-worker.js", import.meta.url), { type: "module" });
    this.calls = new Map();
    this.next = 0;
    this.worker.onmessage = (m) => {
      const r = m.data;
      const call = this.calls.get(r.id);
      if (!call) return;
      if (r.begun) {
        call.begin();
        return;
      }
      this.calls.delete(r.id);
      if (r.ok) call.resolve(r.value);
      else call.reject(r.ps ? new PsAnimError(r.info, r.text) : new Error(r.text));
    };
    this.worker.onerror = (e) => {
      e.preventDefault?.();
      this.#failAll(new Error(`the engine's worker failed: ${e.message || "it could not start"}`));
    };
    const off = canvas.transferControlToOffscreen();
    // Settles once the Worker has run its script and started the engine;
    // rejects if the browser could not run it (a module Worker it does not
    // support fails here, after the constructor returned). Timed from now,
    // not from when it begins: a script that never loads never begins.
    this.ready = this.#call({ type: "init", module, canvas: off }, [off]);
    delete this.ready.begun;
  }
  /** Post `msg`; a promise of its result, with `begun`, a promise that
   * settles when the Worker starts on it (after anything queued before). */
  #call(msg, transfer = []) {
    const id = ++this.next;
    let begin;
    const begun = new Promise((r) => { begin = r; });
    const done = new Promise((resolve, reject) => {
      this.calls.set(id, { resolve, reject, begin });
      this.worker.postMessage({ ...msg, id }, transfer);
    });
    done.begun = begun;
    return done;
  }
  #failAll(err) {
    for (const call of this.calls.values()) call.reject(err);
    this.calls.clear();
  }
  open(o) { return this.#call({ type: "open", ...o }); }
  frame(at, signals, readings, audio, texts, sound) {
    return this.#call({ type: "frame", at, signals, readings, audio, texts, sound });
  }
  event(name, t) { this.worker.postMessage({ type: "event", name, t }); }
  clear(name) { this.worker.postMessage({ type: "clear", name }); }
  hits(x, y, t) { return this.#call({ type: "hits", x, y, t }); }
  clearHits() { this.worker.postMessage({ type: "clearHits" }); }
  close() {
    this.worker.terminate();
    // What was waiting on it was cut off by the element itself (a timeout,
    // a disconnect, a new movie): not an error of its own to show.
    const e = new Error("the engine was closed");
    e.closed = true;
    this.#failAll(e);
  }
}

/**
 * A driver for `module`: in a Worker unless `thread` is "main" or this
 * browser cannot run one, else on the page's thread. `canvas()` gives the
 * canvas to draw on (a fresh one each call: a canvas handed to an
 * OffscreenCanvas cannot be drawn on from the page again). A Worker that
 * fails to start within `ms` (synchronously, or once it runs its script) is
 * dropped for the page. Null when `stale()` says, once the Worker started,
 * that a newer open superseded this one: the canvas is that open's by then.
 */
export async function newDriver(module, { thread, canvas, ms, stale }) {
  if (thread !== "main" && workersWork()) {
    let driver = null;
    try {
      driver = new WorkerDriver(module, canvas());
      await guard(driver.ready, driver, ms, "starting the engine's worker", "the worker");
    } catch {
      driver?.close();
      driver = null;
    }
    if (stale()) {
      driver?.close();
      return null;
    }
    if (driver) return driver;
  }
  return new PageDriver(module, canvas());
}
