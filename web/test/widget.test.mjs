// <psanim-widget>'s scheduler (`#step`) in Node, against a fake Worker:
//   node --test web/test/*.test.mjs   (crates/psanim/tests/web.rs runs it)
import test from "node:test";
import assert from "node:assert/strict";
import { env, animationFrame, settle, emptyWasm } from "./dom.mjs";

const { PsAnimWidget } = await import("../widget.js");
env.fetches.set(new URL("../psanim.wasm", import.meta.url).href,
  () => ({ ok: true, arrayBuffer: async () => emptyWasm.buffer }));

/** A widget open on a pure movie of `duration` seconds at 10 fps. */
async function widget(duration, attrs = {}) {
  env.now = 0;
  env.meta = { duration, fps: 10, loop: false, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  const w = new PsAnimWidget();
  for (const [k, v] of Object.entries(attrs)) w.setAttribute(k, v);
  w.connectedCallback();
  w.source = "% a movie";
  // The first open compiles the module off the thread: wait for it.
  const deadline = Date.now() + 10000;
  while (!w.meta && Date.now() < deadline) await new Promise((r) => setTimeout(r, 5));
  assert.ok(w.meta, "the movie opened");
  return { w, worker: env.workers.at(-1) };
}

/** Animation frames at 60 Hz from `from` to `to` seconds. */
async function run(from, to) {
  for (let t = from; t <= to + 1e-9; t += 1 / 60) {
    env.now = t * 1000;
    animationFrame();
    await settle(3);
  }
}

test("a held movie past its end is still asked for frames, for the clock (#230)", async () => {
  const { w, worker } = await widget(1);
  await run(0, 3);
  const late = worker.frames.filter((_, i) => i > 0).filter((f) => f.at >= 1 - 1e-3);
  // Two seconds past the end at 10 fps: about 20 frames, all at the held
  // time, each with the clock signal set.
  assert.ok(late.length >= 18, `frames after the end: ${late.length}`);
  assert.ok(late.length <= 22, `no more than its fps: ${late.length}`);
  for (const f of late) {
    assert.ok(Math.abs(f.at - (1 - 1e-6)) < 1e-9, `held time, got ${f.at}`);
    assert.equal(typeof f.signals.clock, "number");
  }
  w.disconnectedCallback();
});

test("frames the engine says would repeat are slept through, past the end too", async () => {
  const { w, worker } = await widget(1);
  worker.sleeps = () => true;
  await run(0, 2);
  assert.equal(w.framesDrawn, 0);
  assert.ok(w.framesSlept > 0);
  w.disconnectedCallback();
});

test("before its end a held movie draws at its fps, not at every animation frame", async () => {
  const { w, worker } = await widget(10, { fps: "5" });
  await run(0, 2);
  // 2 s at 5 fps, plus the first frame.
  assert.ok(worker.frames.length >= 10 && worker.frames.length <= 12, `${worker.frames.length}`);
  assert.ok(w.frameSkips > 90);
  w.disconnectedCallback();
});

test("a signal set on a held movie draws a frame at once", async () => {
  const { w, worker } = await widget(1, { fps: "1" });
  await run(0, 2);
  const before = worker.frames.length;
  env.now += 100;     // within the same frame of its fps
  w.setSignal("level", 3);
  animationFrame();
  await settle();
  assert.equal(worker.frames.length, before + 1);
  assert.equal(worker.frames.at(-1).signals.level, 3);
  w.disconnectedCallback();
});

/** A feed with `rows` (times on the page's clock, ms) and one onset, as
 * audio-feed.js gives them; it counts who holds it. */
function fakeFeed() {
  const f = {
    state: "listening", bands: 16, rows: [], onsets: [], seq: 0, held: 0,
    add(tMs, level) {
      this.rows.push({ seq: ++this.seq, t: tMs, level, bands: new Array(16).fill(level) });
    },
    take(cursor) {
      return { rows: this.rows.filter((r) => r.seq > cursor), onsets: this.onsets.filter((o) => o.seq > cursor), cursor: this.seq };
    },
    wave() { return { left: new Array(128).fill(0.25), right: new Array(128).fill(-0.25) }; },
    onStatus() { return () => {}; },
    acquire() { this.held++; },
    release() { this.held--; },
  };
  return f;
}

test("a listening widget records the sound with each frame, on the movie's clock, and runs past its end (#198)", async () => {
  const { w, worker } = await widget(1, { audio: "mic" });
  const feed = fakeFeed();
  // What listen() would have made; set here, as Node has no Web Audio.
  w.feed = feed;
  await run(0, 0.5);
  feed.add(500, 0.4);
  feed.add(510, 0.6);
  feed.onsets.push({ seq: ++feed.seq, t: 505 });
  await run(0.55, 0.6);
  const f = worker.frames.find((x) => x.audio?.record?.length);
  assert.ok(f, "a frame carried the readings");
  assert.deepEqual(f.audio.record.map(([n, t, v]) => [n, +t.toFixed(3), v]), [["audio.level", 0.5, 0.4], ["audio.level", 0.51, 0.6]]);
  assert.equal(f.audio.recordBanks[0][0], "audio.band");
  assert.equal(f.audio.recordBanks[0][2].length, 16);
  assert.deepEqual(f.audio.events.map(([n, t]) => [n, +t.toFixed(3)]), [["audio.onset", 0.505]]);
  assert.equal(f.signals["audio.bands"], 16);
  assert.deepEqual(f.audio.setBanks.map(([p, v]) => [p, v[0]]), [["audio.wave.l", 0.25], ["audio.wave.r", -0.25]]);
  // A listening widget runs: past its 1 s duration the time goes on.
  await run(0.6, 2);
  // Each reading once: the next frames carry none of them again.
  const later = worker.frames.filter((x) => x.at > f.at);
  assert.ok(later.length > 0 && later.every((x) => x.audio.record.length === 0));
  assert.ok(worker.frames.at(-1).at > 1.5, `time ${worker.frames.at(-1).at}`);
  w.disconnectedCallback();
});

test("an audio widget waits for a gesture, and lets its feed go when hidden or removed (#198)", async () => {
  const { w } = await widget(1, { audio: "mic" });
  assert.ok(w.listeners.some((e) => e.type === "psanim-audio" && e.detail.state === "waiting"));
  const feed = fakeFeed();
  w.feed = feed;
  w.audioHeld = false;
  w.onVisibility();          // visible: held
  assert.equal(feed.held, 1);
  document.visibilityState = "hidden";
  w.onVisibility();
  assert.equal(feed.held, 0, "a hidden tab lets the feed go");
  document.visibilityState = "visible";
  w.onVisibility();
  assert.equal(feed.held, 1);
  let subscribed = 0;
  feed.onStatus = () => { subscribed++; return () => { subscribed--; }; };
  w.unstatus = feed.onStatus();
  w.isConnected = false;
  w.disconnectedCallback();
  assert.equal(feed.held, 0, "removed, it lets the feed go");
  assert.equal(subscribed, 0, "and stops listening to its state");
  w.isConnected = true;
  w.connectedCallback();
  assert.equal(feed.held, 1, "put back, it holds it again");
  assert.equal(subscribed, 1);
  w.disconnectedCallback();
});

test("changing `scale` reopens the movie at the new size, but not while a new src is being fetched (#308)", async () => {
  const { w, worker } = await widget(1);
  const opened = () => worker.opens.length;
  const before = opened();
  w.setAttribute("scale", "3");
  await settle();
  assert.equal(opened(), before + 1, "a new scale opens the movie again");
  assert.equal(worker.opens.at(-1).scale, 3, "at that scale");
  w.setAttribute("scale", "3");
  await settle();
  assert.equal(opened(), before + 1, "the same scale does not");
  // A new program on its way: it opens once, at the new scale, and the old one is not opened at it first.
  let finish;
  env.fetches.set("next.ps", () => new Promise((r) => { finish = () => r({ ok: true, text: async () => "% next" }); }));
  w.setAttribute("src", "next.ps");
  w.setAttribute("scale", "5");
  await settle();
  assert.equal(opened(), before + 1, "no open while the src is fetched");
  finish();
  await settle();
  assert.equal(opened(), before + 2, "one open when it arrives");
  assert.equal(worker.opens.at(-1).scale, 5, "at the new scale");
  w.disconnectedCallback();
});

test("a scale change after a src fetch was superseded by a source still reopens (#308)", async () => {
  const { w, worker } = await widget(1);
  let finish;
  env.fetches.set("late.ps", () => new Promise((r) => { finish = () => r({ ok: true, text: async () => "% late" }); }));
  w.setAttribute("src", "late.ps");
  w.source = "% a newer program";          // supersedes the fetch
  await settle();
  const before = worker.opens.length;
  w.setAttribute("scale", "4");
  await settle();
  assert.equal(worker.opens.length, before + 1, "the scale change opens the current movie");
  assert.equal(worker.opens.at(-1).scale, 4);
  finish();
  await settle();
  assert.equal(worker.opens.length, before + 1, "and the late fetch does not open its program");
  w.disconnectedCallback();
});
