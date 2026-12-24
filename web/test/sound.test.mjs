// <psanim-widget sound> (#477) in Node: when a frame's sounds start
// (sound-out.js), which voices a frame carries (widget-core.js voicesFor),
// and the element turning sound on at the page's first gesture. A stand-in
// AudioContext records each start(when); nothing makes a sound.
//   node --test web/test/*.test.mjs   (crates/psanim/tests/web.rs runs it)
import test from "node:test";
import assert from "node:assert/strict";
import { env, animationFrame, settle, emptyWasm, pageEvent } from "./dom.mjs";

/** An AudioContext that plays nothing: it records the sources started. */
class Node {
  constructor(ctx) { this.ctx = ctx; this.to = null; }
  connect(n) { this.to = n; return n; }
  disconnect() { this.to = null; }
}
class StandInContext {
  constructor({ state = "suspended", rate = 48000 } = {}) {
    this.state = state;
    this.sampleRate = rate;
    this.currentTime = 0;
    this.baseLatency = 0.005;
    this.outputLatency = 0.02;
    this.destination = new Node(this);
    this.started = [];   // { when, buffer, gain, pan, src }
    this.resumes = 0;
  }
  resume() { this.resumes++; this.state = "running"; return Promise.resolve(); }
  createGain() { const n = new Node(this); n.gain = { value: 1 }; return n; }
  createStereoPanner() { const n = new Node(this); n.pan = { value: 0 }; return n; }
  createBuffer(channels, length, rate) {
    return { numberOfChannels: channels, length, sampleRate: rate, samples: null, copyToChannel(a) { this.samples = a; } };
  }
  createBufferSource() {
    const src = new Node(this);
    src.start = (when) => {
      const g = src.to, p = g.to;
      this.started.push({ when, buffer: src.buffer, gain: g.gain.value, pan: p.pan.value, src, out: p.to });
    };
    src.stop = () => { src.stopped = true; };
    return src;
  }
  decodeAudioData(bytes) { return Promise.resolve({ decoded: bytes, length: 100, sampleRate: this.sampleRate }); }
}
globalThis.AudioContext = StandInContext;

const { playTime, SoundOut, MAX_VOICES, STALE_AFTER, VOLUME, FADE, fadeCurve, CueSchedule, cueTime, MAX_CUES_A_FRAME } = await import("../sound-out.js");
const { voicesFor, voiceKey, drawFrame } = await import("../widget-core.js");
const { PsAnimWidget, soundMapFrom } = await import("../widget.js");
const { readFile } = await import("node:fs/promises");
env.fetches.set(new URL("../psanim.wasm", import.meta.url).href,
  () => ({ ok: true, arrayBuffer: async () => emptyWasm.buffer }));

const near = (a, b, msg) => assert.ok(Math.abs(a - b) < 1e-9, `${msg}: ${a} is not ${b}`);
const tick = (t, o = {}) => ({ t, name: "tick", opts: {}, catchup: false, ...o });

test("a sound starts one frame after its picture less its age, never before it, and a stale one is dropped", () => {
  const D = 1 / 30;
  near(playTime(1, 1, 10, D), 10 + D, "a sound of the frame's own time: one interval on");
  near(playTime(1 - D / 2, 1, 10, D), 10 + D / 2, "half an interval older: half an interval sooner");
  near(playTime(1 - D, 1, 10, D), 10, "a whole interval older: with the picture");
  near(playTime(1 - 0.2, 1, 10, D), 10, "older still: with the picture, never before it");
  near(playTime(1.01, 1, 10, D), 10 + D, "never more than one interval after it");
  assert.equal(playTime(1 - STALE_AFTER - 0.001, 1, 10, D), null, "older than 0.25 s: dropped");
  near(playTime(0.6, 1, 10, 0.5), 10.1, "a widget drawing twice a second still sounds");
  assert.equal(playTime(0.4, 1, 10, 0.5), null, "but not older than its interval");
});

test("a persistent movie's tick paints its own frame: its sound plays on that frame, as render places it (#475)", () => {
  const D = 1 / 30, tick = 1 / 30;
  // A simulation's frame at 1.0 carries the tick stamped 1.0 - 1/30: on the frame.
  near(playTime(1 - D, 1, 10, D), 10, "simulation: on the frame that shows it");
  // A persistent movie's frame at 1.0 carries its own tick, stamped 1.0.
  near(playTime(1, 1, 10, D, tick), 10, "persistent: on its own frame, not one later");
  near(playTime(1, 1, 10, D), 10 + D, "(without the tick it would be a frame late)");
  // Drawn at 10 fps, ticks at 30: the frame at 1.0 carries ticks 0.9333 and 1.0.
  near(playTime(1, 1, 10, 0.1, tick), 10 + 0.1 - tick, "persistent, slower frames: an interval after its tick, less the tick");
  near(playTime(1 - 2 * tick, 1, 10, 0.1, tick), 10, "never before the frame");
});

/** A sound out on a running stand-in context, with a tick's voice. */
async function running() {
  const ctx = new StandInContext({ state: "running" });
  const out = new SoundOut({ context: ctx, warn: () => {} });
  await out.start();
  out.addVoices({ epoch: 1, rate: 48000, list: [[voiceKey("tick", {}), new Float32Array(480).fill(0.5)]] });
  return { ctx, out };
}

test("one frame's sounds keep their spacing to the sample, at their pan; catch-up sounds are not played", async () => {
  const { ctx, out } = await running();
  ctx.currentTime = 5;
  const sounds = [tick(1.0 - 2 / 60, { opts: { Pan: -1 } }), tick(1.0 - 1 / 60, { catchup: true }), tick(1.0 - 1 / 60), tick(1.0, { opts: { Pan: 0.5 } })];
  const r = out.play(sounds, { frameTime: 1.0, interval: 1 / 30 });
  assert.deepEqual(r, { played: 3, dropped: 0 });
  // Shown now, plus the context's own lead (its baseLatency, 5 ms here).
  const at = ctx.started.map((s) => Math.round((s.when - 5.005) * 48000));
  assert.deepEqual(at, [0, 800, 1600], "1/60 s apart is 800 samples at 48 kHz");
  assert.deepEqual(ctx.started.map((s) => s.pan), [-1, 0, 0.5]);
  assert.deepEqual(ctx.started.map((s) => s.gain), [1, 1, 1], "a voice has its /Gain built in");
  assert.ok(ctx.started.every((s) => s.buffer.samples.length === 480 && s.out === out.out));
  assert.equal(out.out.gain.value, VOLUME);
  assert.equal(out.report().played, 3);
});

test("sounds before the context runs are dropped, not queued; a sound with no voice is dropped", async () => {
  const ctx = new StandInContext();
  const out = new SoundOut({ context: ctx, warn: () => {} });
  assert.equal(out.request(1), null, "no voices are asked for before it runs");
  assert.deepEqual(out.play([tick(1)], { frameTime: 1, interval: 0.1 }), { played: 0, dropped: 1 });
  await out.start();
  assert.ok(out.running);
  assert.deepEqual(out.request(3), { rate: 48000, epoch: 3, files: [] });
  assert.deepEqual(out.play([tick(1)], { frameTime: 1, interval: 0.1 }), { played: 0, dropped: 1 }, "no voice yet");
  assert.equal(ctx.started.length, 0, "nothing was queued");
});

test("at most 32 sound at once: a new one stops the one that started first", async () => {
  const { ctx, out } = await running();
  // A burst (a frame drawn on waking), oldest first.
  const many = Array.from({ length: MAX_VOICES + 2 }, (_, i) => tick(0.9 + i / 1000));
  assert.deepEqual(out.play(many, { frameTime: 1, interval: 0.5 }), { played: MAX_VOICES + 2, dropped: 0 });
  assert.equal(out.playing.length, MAX_VOICES);
  assert.deepEqual(ctx.started.map((s, i) => [i, !!s.src.stopped]).filter(([, s]) => s).map(([i]) => i), [0, 1]);
  // One older than all 32 would go first: it is dropped, not started.
  assert.deepEqual(out.play([tick(0.8)], { frameTime: 1, interval: 0.5 }), { played: 0, dropped: 1 });
  // One that ends leaves its place.
  out.playing[0].src.onended();
  assert.equal(out.playing.length, MAX_VOICES - 1);
});

/** A gain whose automation is recorded, as a context that has it. */
function automated(node) {
  node.gain.curves = [];
  node.gain.cancelScheduledValues = () => {};
  node.gain.setValueCurveAtTime = (c, at, d) => { node.gain.curves.push({ c, at, d }); };
  return node;
}

test("a voice that gives way, and stop, fade out over 10 ms rather than cut; one not started stops at once (#637)", async () => {
  const { ctx, out } = await running();
  const gain = ctx.createGain.bind(ctx);
  ctx.createGain = () => automated(gain());
  automated(out.out);
  const stops = [];
  const source = ctx.createBufferSource.bind(ctx);
  ctx.createBufferSource = () => {
    const src = source();
    src.stop = (at) => { src.stopped = true; stops.push(at); };
    return src;
  };
  ctx.currentTime = 5;
  // 32 sounding, then one more: the first to start fades out from now.
  const many = Array.from({ length: MAX_VOICES }, (_, i) => tick(0.5 + i / 1000));
  out.play(many, { frameTime: 1, interval: 0.5, shown: 4 });
  out.play([tick(1)], { frameTime: 1, interval: 0.5 });
  const first = ctx.started[0];
  const fade = first.src.to.gain.curves;
  assert.equal(fade.length, 1);
  const at = 5 + 0.005;                  // now, plus the context's lead (baseLatency)
  assert.equal(fade[0].at, at);
  assert.equal(fade[0].d, FADE);
  assert.equal(fade[0].c[0], 1);
  assert.equal(fade[0].c.at(-1), 0);
  assert.deepEqual(stops, [at + FADE], "stopped at the fade's end");
  assert.ok(first.src.to.to, "still connected while it fades");
  const g = first.src.to;
  first.src.onended();
  assert.ok(first.src.to === null && g.to === null, "let go once it ended");
  // Stop: the mix fades from now; each sounding voice stops at its end,
  // and the mix lets go once they all ended.
  stops.length = 0;
  const mix = out.out;
  const playing = [...out.playing];
  const startedNow = playing.filter((v) => v.when < at).length;
  out.stop();
  assert.equal(mix.gain.curves.length, 1);
  assert.equal(mix.gain.curves[0].at, at);
  assert.equal(stops.filter((t) => t === at + FADE).length, startedNow);
  assert.equal(stops.filter((t) => t === undefined).length, playing.length - startedNow);
  assert.ok(mix.to, "the mix is connected while it fades");
  for (const v of playing) if (v.when < at) v.src.onended();
  assert.equal(mix.to, null, "and let go once every voice ended");
  // Stop while a voice that gave way still fades (Codex, PR #640): the
  // mix stays connected until that one ends too.
  const burst = await running();
  burst.ctx.createGain = () => automated(gain());
  automated(burst.out.out);
  burst.ctx.currentTime = 5;
  burst.out.play(Array.from({ length: MAX_VOICES }, (_, i) => tick(0.5 + i / 1000)), { frameTime: 1, interval: 0.5, shown: 4 });
  burst.out.play([tick(1)], { frameTime: 1, interval: 0.5, shown: 6 });   // later: replaces the first
  const tail = burst.ctx.started[0];
  assert.equal(burst.out.fading.size, 1);
  const bmix = burst.out.out;
  burst.out.stop();
  for (const v of burst.ctx.started.slice(1)) if (v.src.onended && v.src.to) v.src.onended();
  assert.ok(bmix.to, "connected while the voice that gave way still fades");
  tail.src.onended();
  assert.equal(bmix.to, null, "let go once it ended");
  // Stop during a change of volume (Codex, PR #640): the fade starts from
  // where the glide will be then, not from the gain before it.
  const glide = await running();
  automated(glide.out.out);
  glide.out.out.gain.setTargetAtTime = () => {};
  glide.ctx.currentTime = 5;
  glide.out.play([tick(0.9)], { frameTime: 1, interval: 0.5, shown: 4 });
  glide.out.setVolume(0.2);                                  // from 0.6, tau 10 ms
  const gmix = glide.out.out;
  glide.out.stop();
  const want = 0.2 + 0.4 * Math.exp(-0.005 / 0.01);         // at now + 5 ms
  assert.ok(Math.abs(gmix.gain.curves[0].c[0] - want) < 1e-6, `${gmix.gain.curves[0].c[0]} is not ${want}`);
  // A volume set directly (a context not running) ends any glide.
  const direct = await running();
  automated(direct.out.out);
  direct.out.out.gain.setTargetAtTime = () => {};
  direct.ctx.currentTime = 5;
  direct.out.play([tick(0.9)], { frameTime: 1, interval: 0.5, shown: 4 });
  direct.out.setVolume(0.2);
  direct.ctx.state = "suspended";
  direct.out.setVolume(0.8);
  direct.ctx.state = "running";
  const dmix = direct.out.out;
  direct.out.stop();
  assert.equal(dmix.gain.curves[0].c[0], Math.fround(0.8));
  // One that has not started yet gives way at once: nothing of it is heard.
  const later = await running();
  later.ctx.createGain = () => automated(gain());
  later.out.play(Array.from({ length: MAX_VOICES + 1 }, (_, i) => tick(1 + i / 1000)), { frameTime: 1, interval: 0.5, shown: 6 });
  const gone = later.ctx.started[0];
  assert.ok(gone.src.stopped && gone.src.to === null);
});

test("the fade is a smootherstep from the gain to exactly 0", () => {
  const c = fadeCurve(0.8);
  assert.equal(c.length, 129);
  assert.equal(c[0], Math.fround(0.8));
  assert.equal(c[128], 0);
  for (let i = 1; i < c.length; i++) assert.ok(c[i] <= c[i - 1]);
  // Flat at both ends: the first and last steps are tiny against the middle's.
  const mid = c[63] - c[64];
  assert.ok(c[0] - c[1] < mid / 1000 && c[127] - c[128] < mid / 1000);
});

test("a name the sounds map gives plays its file at the sound's /Gain and /Pan; a name in neither warns once", async () => {
  const warned = [];
  const ctx = new StandInContext({ state: "running" });
  const out = new SoundOut({ context: ctx, warn: (m) => warned.push(m) });
  env.fetches.set("https://example.test/door.wav", () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(8) }));
  out.setFiles({ door: "https://example.test/door.wav" });
  await out.start();
  await settle();
  assert.deepEqual(out.request(1).files, ["door"]);
  out.play([{ t: 1, name: "door", opts: { Gain: 0.25, Pan: 1 }, catchup: false }], { frameTime: 1, interval: 0.1 });
  assert.equal(ctx.started.length, 1);
  assert.equal(ctx.started[0].gain, 0.25);
  assert.equal(ctx.started[0].pan, 1);
  out.addVoices({ epoch: 1, rate: 48000, list: [], warnings: [["boing", "no built-in voice boing"]] });
  out.addVoices({ epoch: 1, rate: 48000, list: [], warnings: [["boing", "no built-in voice boing"]] });
  assert.equal(warned.length, 1);
});

test("a sounds entry may give a gain, which multiplies the sound's /Gain; another shape is left out with a warning (#194)", async () => {
  const warned = [];
  const ctx = new StandInContext({ state: "running" });
  const out = new SoundOut({ context: ctx, warn: (m) => warned.push(m) });
  env.fetches.set("https://example.test/c4.wav", () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(8) }));
  out.setFiles({
    c4: { file: "https://example.test/c4.wav", gain: 0.5 },
    loud: { file: "https://example.test/c4.wav", gain: 2 },
    odd: { file: "https://example.test/c4.wav", Gain: 1 },
    none: { gain: 1 },
  });
  await out.start();
  await settle();
  assert.deepEqual(out.request(1).files, ["c4"]);
  assert.equal(warned.length, 3);
  out.play([{ t: 1, name: "c4", opts: { Gain: 0.5 }, catchup: false }], { frameTime: 1, interval: 0.1 });
  assert.equal(ctx.started.length, 1);
  assert.equal(ctx.started[0].gain, 0.25);
});

test("a frame carries each voice once for an epoch, keyed without /Pan; files, catch-ups and refusals carry none", () => {
  const made = [];
  const engine = {
    voice(name, opts, rate) {
      if (name === "boing") throw new Error("no built-in voice boing");
      made.push([name, opts, rate]);
      return new Float32Array(4);
    },
  };
  const want = { rate: 44100, epoch: 1, files: ["door"] };
  const a = voicesFor(engine, [tick(0, { opts: { Pan: 1 } }), tick(0, { opts: { Pan: -1 } }), { t: 0, name: "door", opts: {} },
    { t: 0, name: "chime", opts: {}, catchup: true }, { t: 0, name: "boing", opts: {} }], want);
  assert.deepEqual(a.list.map(([k]) => k), ["tick[]"]);
  assert.deepEqual(made, [["tick", {}, 44100]], "made without its Pan, at the page's rate");
  assert.deepEqual(a.warnings.map(([n]) => n), ["boing"]);
  assert.equal(voicesFor(engine, [tick(0), { t: 0, name: "boing", opts: {} }], want).list.length, 0, "sent already; refused once");
  const b = voicesFor(engine, [tick(0)], { ...want, epoch: 2 });
  assert.deepEqual([b.reset, b.list.length], [false, 1], "a new epoch: the page has nothing yet");
});

test("a persistent widget plays a tick's sound with the frame it paints", async () => {
  env.now = 0;
  env.meta = { duration: 10, fps: 10, tick_rate: 10, loop: false, mode: "persistent", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  const w = new PsAnimWidget();
  w.connectedCallback();
  w.setAttribute("sound", "");
  w.source = "% a persistent movie that sounds";
  const deadline = Date.now() + 10000;
  while (!(w.meta && w.soundOut) && Date.now() < deadline) await new Promise((r) => setTimeout(r, 5));
  pageEvent("pointerdown");
  await settle(5);
  const worker = env.workers.at(-1);
  worker.answer = (frame) => ({
    sounds: [tick(frame.at)],   // its own tick, stamped with the frame's time
    ...(frame.sound ? { voices: { epoch: frame.sound.epoch, rate: frame.sound.rate, reset: false, list: [[voiceKey("tick", {}), new Float32Array(48)]], warnings: [] } } : {}),
  });
  const ctx = w.soundOut.ctx;
  ctx.started.length = 0;
  for (let i = 0; i < 4; i++) {
    env.now += 100;
    animationFrame();
    await settle(5);
  }
  assert.ok(ctx.started.length >= 2, `played ${ctx.started.length}`);
  near(ctx.started.at(-1).when - ctx.currentTime, 0.005, "on its frame (shown plus the lead), not a frame later");
  w.disconnectedCallback();
});

test("the widget sounds only with the `sound` attribute, from the page's first gesture on", async () => {
  env.now = 0;
  env.meta = { duration: 10, fps: 10, loop: false, mode: "stateful", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  const w = new PsAnimWidget();
  w.connectedCallback();
  w.source = "% a movie that sounds";
  const deadline = Date.now() + 10000;
  while (!w.meta && Date.now() < deadline) await new Promise((r) => setTimeout(r, 5));
  const worker = env.workers.at(-1);
  // Each frame makes a tick at its own time; the voice comes with the first
  // frame that asks for it, as the engine would send it.
  let sent = false;
  worker.answer = (frame) => {
    const out = { sounds: [tick(frame.at)] };
    if (frame.sound && !sent) {
      sent = true;
      out.voices = { epoch: frame.sound.epoch, rate: frame.sound.rate, reset: false, list: [[voiceKey("tick", {}), new Float32Array(48)]], warnings: [] };
    }
    return out;
  };
  const frames = async (n) => {
    for (let i = 0; i < n; i++) {
      env.now += 100;
      animationFrame();
      await settle(5);
    }
  };
  await frames(3);
  assert.equal(w.soundStats, null, "off without the attribute");
  assert.ok(worker.frames.every((f) => f.sound === null));

  w.setAttribute("sound", "");
  await settle(10);
  assert.ok(w.soundOut, "sound on");
  await frames(3);
  assert.ok(worker.frames.slice(-3).every((f) => f.sound === null), "no voices are made before the gesture");
  assert.equal(w.soundStats.played, 0);
  assert.ok(w.soundStats.dropped >= 2, "the sounds before the gesture were dropped");

  // A click anywhere on the page.
  pageEvent("pointerdown");
  await settle(5);
  assert.ok(w.soundOut.running);
  const ctx = w.soundOut.ctx;
  // The browser suspends it (a phone call, a device change): the next
  // gesture anywhere on the page resumes it.
  ctx.state = "suspended";
  pageEvent("keydown");
  await settle(5);
  assert.equal(ctx.state, "running", "a later page gesture resumes it");
  await frames(4);
  assert.equal(worker.frames.at(-1).sound.rate, 48000);
  assert.ok(ctx.started.length >= 3, `played ${ctx.started.length}`);
  near(ctx.started.at(-1).when - ctx.currentTime, 0.105, "a sound of the frame's own time: one frame (at 10 fps) on, past the lead");

  w.sounds = { door: "door.wav" };
  assert.deepEqual(w.sounds, { door: "door.wav" });
  assert.deepEqual(w.soundOut.request(1).files, ["door"]);

  w.removeAttribute = (k) => { const old = w.getAttribute(k); w._attrs.delete(k); return w.attributeChangedCallback(k, old, null); };
  w.removeAttribute("sound");
  assert.equal(w.soundOut, null);
  assert.equal(env.pageListeners.get("pointerdown")?.size ?? 0, 0, "the page's gestures are no longer watched");
  await frames(2);
  assert.ok(worker.frames.slice(-2).every((f) => f.sound === null), "off again");
  w.disconnectedCallback();
});

test("a context that cannot start a sound or keep a voice is a warning, never the frame's error", async () => {
  const warned = [];
  const ctx = new StandInContext({ state: "running" });
  ctx.createStereoPanner = () => { throw new Error("no panner here"); };
  const out = new SoundOut({ context: ctx, warn: (m) => warned.push(m) });
  await out.start();
  out.addVoices({ epoch: 1, rate: 48000, list: [[voiceKey("tick", {}), new Float32Array(8)]] });
  assert.deepEqual(out.play([tick(1), tick(1)], { frameTime: 1, interval: 0.1 }), { played: 0, dropped: 2 });
  assert.equal(out.playing.length, 0);
  ctx.createBuffer = () => { throw new Error("no buffer here"); };
  out.addVoices({ epoch: 1, rate: 48000, list: [[voiceKey("tone", {}), new Float32Array(8)]] });
  assert.equal(warned.length, 2, warned.join(" | "));
});

test("a gesture while sound-out.js still loads resumes the page's context within it", async () => {
  env.meta = { duration: 10, fps: 10, loop: false, mode: "stateful", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  const { audioContext } = await import("../audio-context.js");
  const ctx = audioContext();
  ctx.state = "suspended";
  const resumesBefore = ctx.resumes;
  const w = new PsAnimWidget();
  w.connectedCallback();
  w.setAttribute("sound", "");
  // At once, before the module's promise settles: the click lands now.
  assert.equal(w.soundOut, null, "still loading");
  pageEvent("pointerdown");
  assert.equal(ctx.resumes, resumesBefore + 1, "resumed within the gesture");
  await settle(10);
  assert.ok(w.soundOut?.running, "and the sound out runs on it");
  w.disconnectedCallback();
});

// /Cues (#194): which cues a frame takes, when each plays, and the widget
// playing them. The table is shared with the macOS host's tests.
const cueCases = JSON.parse(await readFile(new URL("./cue-cases.json", import.meta.url), "utf8"));

for (const c of cueCases.cases) {
  test(`cues: ${c.what}`, () => {
    const s = new CueSchedule(cueCases.cues, cueCases.duration);
    for (const [u, want] of c.frames) {
      const got = s.take(u, c.interval, c.loop).map((x) => `${x.name}@${x.at}`);
      assert.deepEqual(got, want, `the frame at ${u}`);
    }
  });
}

test("cues: a cue at or after the end is never taken, at most 64 a frame, and each plays at its own time from its frame", () => {
  const s = new CueSchedule([{ t: 2, name: "late" }, { t: -1, name: "early" }, { t: NaN, name: "nan" }, { t: 0.5, name: "" }], 2);
  assert.equal(s.size, 0);
  const many = new CueSchedule(Array.from({ length: 100 }, () => ({ t: 0.5, name: "tick" })), 1);
  assert.equal(many.take(0.5, 0.1).length, MAX_CUES_A_FRAME);
  near(cueTime(1.25, 1, 10), 10.25, "a quarter of a second after the frame's time: that much after it is shown");
  near(cueTime(0.9, 1, 10), 10, "a cue the frame is past: with it, never before it");
  near(cueTime(1.3, 1, 10, 2), 10.15, "a clock at twice the speed reaches it in half the time (#722)");
  near(cueTime(1.3, 1, 10, 0), 10.3, "a rate that says nothing is passed over");
});

test("a cue scheduled when the context is held up plays once when it runs again, or not at all once passed (Codex, PR #726)", async () => {
  for (const [back, want] of [[0.1, 1], [0.6, 0]]) {
    const ctx = new StandInContext({ state: "suspended" });
    const out = new SoundOut({ context: ctx, warn: () => {} });
    const cues = [{ t: 0.4, name: "tick", opts: {} }];
    await out.start();
    out.addVoices({ epoch: 1, rate: 48000, list: [[voiceKey("tick", {}), new Float32Array(48)]] });
    const frame = (u) => { const c = out.takeCues(cues, 2, u, 0.5, false); if (c) out.playCues(c, { position: u, shown: ctx.currentTime }); };
    frame(0);
    assert.equal(out.playing.length, 1, "scheduled ahead, by a movie of two frames a second");
    const first = out.playing[0];
    ctx.state = "suspended";
    frame(0.05);
    assert.equal(out.playing.length, 0, "taken back");
    ctx.state = "running";
    frame(back);
    assert.equal(out.playing.length, want, `back at ${back} s`);
    assert.ok(!out.playing.includes(first));
  }
});

test("cues play through the voices and the files at their own times; none while nothing plays, and they start afresh after", async () => {
  const ctx = new StandInContext({ state: "suspended" });
  const out = new SoundOut({ context: ctx, warn: () => {} });
  const cues = [{ t: 0, name: "tick", opts: {} }, { t: 0.5, name: "door", opts: { Gain: 0.5, Pan: -1 } }];
  assert.equal(out.takeCues(cues, 1, 0, 0.5, true), null, "no context yet: nothing taken");
  env.fetches.set("https://example.test/door.wav", () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(8) }));
  out.setFiles({ door: { file: "https://example.test/door.wav", gain: 0.5 } });
  await out.start();
  await settle();
  out.addVoices({ epoch: 1, rate: 48000, list: [[voiceKey("tick", {}), new Float32Array(48)]] });
  ctx.currentTime = 7;
  // Sound started at 3.25 s of a 1 s loop: the cues from there on, round 3.
  const taken = out.takeCues(cues, 1, 3.25, 0.5, true);
  assert.deepEqual(taken.map((c) => `${c.name}@${c.at}`), ["door@3.5"]);
  assert.deepEqual(out.request(1, taken).cues, [{ t: 0.5, name: "door", opts: { Gain: 0.5, Pan: -1 } }]);
  assert.equal("cues" in out.request(1, null), false, "a frame with no cues asks as it always did");
  assert.deepEqual(out.playCues(taken, { position: 3.25, shown: 7 }), { played: 1, dropped: 0 });
  near(ctx.started[0].when, 7.25, "a quarter of a second after the frame");
  assert.equal(ctx.started[0].gain, 0.25, "the file's gain times the cue's /Gain");
  assert.equal(ctx.started[0].pan, -1);
  const next = out.takeCues(cues, 1, 3.75, 0.5, true);
  assert.deepEqual(next.map((c) => `${c.name}@${c.at}`), ["tick@4"], "round 4's first cue");
  out.playCues(next, { position: 3.75, shown: 7.5 });
  near(ctx.started[1].when, 7.75, "the next round's cue, a quarter of a second on");
  const r = out.report();
  assert.equal(r.played, 2);
  assert.deepEqual([out.stats.afterSum, out.last], [0, null], "a cue is not a frame's sound: not in the after-picture times nor the jitter");
  assert.equal(r.afterPictureMeanMs, null, "cues alone give no after-picture time (#680 review)");
  // Suspended (a phone call): nothing is taken, and on resuming the cues
  // start afresh from the frame then, none of those passed meanwhile.
  ctx.state = "suspended";
  assert.equal(out.takeCues(cues, 1, 4.25, 0.5, true), null);
  ctx.state = "running";
  assert.deepEqual(out.takeCues(cues, 1, 4.5, 0.5, true).map((c) => `${c.name}@${c.at}`), ["door@4.5", "tick@5"]);
});

test("a frame that took cues carries their voices, even when the engine sleeps through it", () => {
  const made = [];
  const engine = {
    unchanged: () => true,
    voice(name, opts, rate) { made.push([name, opts, rate]); return new Float32Array(4); },
  };
  const sound = { rate: 48000, epoch: 9, files: [], cues: [{ t: 0.5, name: "chime", opts: { Pitch: 660, Pan: 1 } }] };
  const r = drawFrame(engine, {}, 0.25, [], [], null, [], sound);
  assert.equal(r.slept, true);
  assert.deepEqual(r.voices.list.map(([k]) => k), [voiceKey("chime", { Pitch: 660 })]);
  const quiet = drawFrame(engine, {}, 0.25, [], [], null, [], { rate: 48000, epoch: 9, files: [] });
  assert.equal("voices" in quiet, false, "a slept frame with no cues carries nothing, as before");
});

test("a looping widget plays its movie's cues at their own times, again each round; a movie without cues asks as before", async () => {
  env.now = 0;
  env.meta = { duration: 1, fps: 10, loop: true, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50,
    cues: [{ t: 0.25, name: "tick", opts: {} }] };
  const w = new PsAnimWidget();
  w.connectedCallback();
  w.setAttribute("sound", "");
  w.source = "% a loop with a cue";
  const deadline = Date.now() + 10000;
  while (!(w.meta && w.soundOut) && Date.now() < deadline) await new Promise((r) => setTimeout(r, 5));
  pageEvent("pointerdown");
  await settle(5);
  const worker = env.workers.at(-1);
  worker.sleeps = () => true;   // a still picture: the engine sleeps, the cues still play
  const ctx = w.soundOut.ctx;
  w.soundOut.addVoices({ epoch: w.soundEpoch, rate: 48000, list: [[voiceKey("tick", {}), new Float32Array(48)]] });
  w.soundDriver = w.driver;
  ctx.started.length = 0;
  const heard = [];
  for (let i = 0; i < 25; i++) {
    env.now += 100;
    ctx.currentTime = env.now / 1000;
    const before = ctx.started.length;
    animationFrame();
    await settle(5);
    for (const s of ctx.started.slice(before)) heard.push(Math.round((s.when - 0.005) * 1000));
  }
  // Each round's cue at 0.25 s of movie time: 0.25, 1.25 and 2.25 s on the
  // widget's clock (which began at 0, the context's clock with it).
  assert.deepEqual(heard, [250, 1250, 2250]);
  assert.ok(worker.frames.some((f) => f.sound?.cues?.length === 1), "the frame before each cue asks for its voice");
  w.disconnectedCallback();

  env.meta = { duration: 1, fps: 10, loop: true, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  const v = new PsAnimWidget();
  v.connectedCallback();
  v.setAttribute("sound", "");
  v.source = "% a loop without cues";
  while (!(v.meta && v.soundOut) && Date.now() < deadline) await new Promise((r) => setTimeout(r, 5));
  pageEvent("pointerdown");
  await settle(5);
  for (let i = 0; i < 3; i++) {
    env.now += 100;
    animationFrame();
    await settle(5);
  }
  const asked = env.workers.at(-1).frames.filter((f) => f.sound);
  assert.ok(asked.length > 0);
  for (const f of asked) assert.deepEqual(Object.keys(f.sound).sort(), ["epoch", "files", "rate"]);
  v.disconnectedCallback();
});

test("the sounds attribute loads a sound map relative to the page, its files relative to the map (#194)", async () => {
  globalThis.document.baseURI = "https://example.test/page/index.html";
  const mapAt = "https://example.test/page/sound/map.json";
  env.fetches.set(mapAt, () => ({ ok: true, json: async () => ({ thud: "thud.wav", c4: { file: "../piano/c4.wav", gain: 0.8 }, far: "https://cdn.test/x.wav" }) }));
  env.fetches.set("https://example.test/page/slow.json", () => new Promise((r) => setTimeout(() => r({ ok: true, json: async () => ({ slow: "s.wav" }) }), 30)));
  env.fetches.set("https://example.test/page/list.json", () => ({ ok: true, json: async () => ["thud.wav"] }));
  const warned = [];
  const warn = console.warn;
  console.warn = (m) => warned.push(m);
  try {
    const w = new PsAnimWidget();
    await w.setAttribute("sounds", "sound/map.json");
    assert.deepEqual(w.sounds, {
      thud: "https://example.test/page/sound/thud.wav",
      c4: { file: "https://example.test/page/piano/c4.wav", gain: 0.8 },
      far: "https://cdn.test/x.wav",
    });
    // A map that is not an object: a warning, and the map before it stays.
    await w.setAttribute("sounds", "list.json");
    assert.equal(Object.keys(w.sounds).length, 3);
    assert.equal(warned.length, 1, warned.join(" | "));
    // The property set while a map is still on its way wins over it.
    const pending = w.setAttribute("sounds", "slow.json");
    w.sounds = { mine: "mine.wav" };
    await pending;
    assert.deepEqual(w.sounds, { mine: "mine.wav" });
    w.removeAttribute = (k) => { const old = w.getAttribute(k); w._attrs.delete(k); return w.attributeChangedCallback(k, old, null); };
    await w.removeAttribute("sounds");
    assert.deepEqual(w.sounds, {}, "removed: no map");
    assert.deepEqual(soundMapFrom({ odd: 3 }, mapAt), { odd: 3 }, "another shape is left for setFiles to refuse");
  } finally {
    console.warn = warn;
    delete globalThis.document.baseURI;
  }
});
