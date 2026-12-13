// <psanim-widget sound> on a cold page (#579): the page's first gesture
// lands while sound-out.js and audio-context.js are still loading, in a
// browser that lets an AudioContext start only within a gesture (Safari).
// A file of its own, so that node --test runs it in a fresh process, with
// neither module loaded yet. Also the `volume` attribute. A stand-in
// AudioContext records what is asked of it; nothing makes a sound.
//   node --test web/test/*.test.mjs   (crates/psanim/tests/web.rs runs it)
import test from "node:test";
import assert from "node:assert/strict";
import { env, settle, pageEvent } from "./dom.mjs";

const SLOT = Symbol.for("psanim.audioContext");

/** A context that runs only when resumed within a gesture (`inGesture`). */
let inGesture = false;
let made = 0;
class Node {
  connect(n) { this.to = n; return n; }
  disconnect() { this.to = null; }
}
class GestureGatedContext {
  constructor(options) {
    made++;
    this.options = options;
    this.state = "suspended";
    this.sampleRate = 48000;
    this.currentTime = 0;
    this.destination = new Node();
    this.resumes = { inGesture: 0, outside: 0 };
  }
  resume() {
    if (inGesture) {
      this.resumes.inGesture++;
      this.state = "running";
    } else {
      this.resumes.outside++;
    }
    return Promise.resolve();
  }
  createGain() { const n = new Node(); n.gain = { value: 1 }; return n; }
}
globalThis.AudioContext = GestureGatedContext;

/** A gesture anywhere on the page, as the browser dispatches it. */
function gesture(type = "pointerdown") {
  inGesture = true;
  try { pageEvent(type); } finally { inGesture = false; }
}

const { PsAnimWidget } = await import("../widget.js");
const removable = (w) => {
  w.removeAttribute = (k) => { const old = w.getAttribute(k); w._attrs.delete(k); return w.attributeChangedCallback(k, old, null); };
  return w;
};

test("the page's first gesture makes the context within it, before sound-out.js and audio-context.js load", async () => {
  env.meta = { duration: 10, fps: 10, loop: false, mode: "stateful", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  assert.equal(globalThis[SLOT], undefined, "no context before the gesture");
  const w = new PsAnimWidget();
  w.connectedCallback();
  w.setAttribute("sound", "");
  assert.equal(w.soundOut, null, "sound-out.js still loading");
  assert.equal(made, 0, "no context is made before the gesture");
  gesture();
  const ctx = globalThis[SLOT];
  assert.ok(ctx instanceof GestureGatedContext, "made within the gesture");
  assert.deepEqual(ctx.options, { latencyHint: "interactive" }, "with audio-context.js's options");
  assert.equal(ctx.resumes.inGesture, 1, "and resumed within it");
  assert.equal(ctx.state, "running");
  await settle(10);
  assert.ok(w.soundOut?.running, "the sound out runs on it once loaded, with no second gesture");
  assert.equal(w.soundOut.ctx, ctx, "the sound out takes the context the gesture made");
  const { audioContext } = await import("../audio-context.js");
  assert.equal(audioContext(), ctx, "and so does every other user of the page's context");
  assert.equal(made, 1, "one context for the page");
  w.disconnectedCallback();
});

test("volume: the attribute and the property set the widget's gain, now and after sound is turned off and on", async () => {
  const w = removable(new PsAnimWidget());
  w.connectedCallback();
  const { VOLUME } = await import("../sound-out.js");
  assert.equal(w.volume, VOLUME, "sound-out.js's VOLUME (0.6) by default");
  w.setAttribute("volume", "0.25");
  assert.equal(w.volume, 0.25);
  w.setAttribute("sound", "");
  await settle(10);
  gesture();
  await settle(5);
  assert.ok(w.soundOut?.running);
  assert.equal(w.soundOut.out.gain.value, 0.25, "a new sound out starts at the volume");
  w.volume = 0.8;
  assert.equal(w.getAttribute("volume"), "0.8", "the property sets the attribute");
  assert.equal(w.soundOut.out.gain.value, 0.8, "and the gain of the sound out that plays");
  // Muted and unmuted, as the pachinko page's button does: the volume stays.
  w.removeAttribute("sound");
  w.setAttribute("sound", "");
  await settle(10);
  gesture();
  await settle(5);
  assert.equal(w.soundOut.out.gain.value, 0.8, "kept through sound off and on");
  for (const [v, want] of [["2", 1], ["-1", 0], ["0", 0], ["", 0.6], ["loud", 0.6], [" ", 0.6]]) {
    w.setAttribute("volume", v);
    assert.equal(w.volume, want, `volume="${v}"`);
    assert.equal(w.soundOut.out.gain.value, want, `volume="${v}": the gain`);
  }
  w.volume = null;
  assert.equal(w.getAttribute("volume"), null, "null removes the attribute");
  assert.equal(w.soundOut.out.gain.value, 0.6, "and the default comes back");
  w.disconnectedCallback();
});
