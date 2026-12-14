// <psanim-widget>'s scheduler (`#step`) in Node, against a fake Worker:
//   node --test web/test/*.test.mjs   (crates/psanim/tests/web.rs runs it)
import test from "node:test";
import assert from "node:assert/strict";
import { env, animationFrame, settle, emptyWasm } from "./dom.mjs";

const { PsAnimWidget } = await import("../widget.js");
env.fetches.set(new URL("../psanim.wasm", import.meta.url).href,
  () => ({ ok: true, arrayBuffer: async () => emptyWasm.buffer }));

/** A widget open on a pure movie of `duration` seconds at 10 fps. */
async function widget(duration, attrs = {}, meta = {}) {
  env.now = 0;
  env.meta = { duration, fps: 10, loop: false, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50, ...meta };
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
    assert.equal(typeof f.signals.weektime, "number");
  }
  w.disconnectedCallback();
});

test("the wall clock's signals: clock from midnight, weektime from Monday 00:00 (#78)", async () => {
  const { secondsSinceMidnight, secondsSinceMonday, clockSignals } = await import("../widget-core.js");
  // Local times: Monday is day 0 of psanim's week, Sunday day 6.
  const mon = new Date(2026, 11, 7, 0, 0, 1, 500);   // Monday 7 December 2026
  const wed = new Date(2026, 11, 9, 9, 41, 50);
  const sun = new Date(2026, 11, 13, 23, 59, 59);
  assert.equal(mon.getDay(), 1);
  assert.equal(secondsSinceMidnight(wed), 9 * 3600 + 41 * 60 + 50);
  assert.equal(secondsSinceMonday(mon), 1.5);
  assert.equal(secondsSinceMonday(wed), 2 * 86400 + 9 * 3600 + 41 * 60 + 50);
  assert.equal(secondsSinceMonday(sun), 7 * 86400 - 1);
  assert.deepEqual(clockSignals(wed), [["clock", 34910], ["weektime", 2 * 86400 + 34910]]);
  // Still exported where the package has always had it.
  const widget = await import("../widget.js");
  assert.equal(widget.secondsSinceMidnight, secondsSinceMidnight);
  assert.equal(widget.secondsSinceMonday, secondsSinceMonday);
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

test("a text signal set on a held movie draws a frame at once, and holds", async () => {
  const { w, worker } = await widget(1, { fps: "1" });
  await run(0, 2);
  const before = worker.frames.length;
  env.now += 100;
  w.setText("title", "Grüße");
  animationFrame();
  await settle();
  assert.equal(worker.frames.length, before + 1);
  assert.equal(worker.frames.at(-1).texts.title, "Grüße");
  // The same text again is no new input; null forgets it.
  w.setText("title", "Grüße");
  animationFrame();
  await settle();
  assert.equal(worker.frames.length, before + 1);
  w.setText("title", null);
  animationFrame();
  await settle();
  assert.equal(worker.frames.length, before + 2);
  assert.equal(worker.frames.at(-1).texts.title, null);
  // The clear is sent once, then nothing for it; forgetting it again is no input.
  env.now += 1000;
  animationFrame();
  await settle();
  assert.ok(!("title" in worker.frames.at(-1).texts));
  const n = worker.frames.length;
  w.setText("title", null);
  animationFrame();
  await settle();
  assert.equal(worker.frames.length, n);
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

/** An engine for openMovie whose movie is `own` units ([w, h]) and, when it
 * `takes` /Aspect, lays itself out to it: `h` high and `h` times the shape
 * wide. It counts its opens. */
function shapedEngine(takes, own = [160, 90]) {
  return {
    opens: [],
    open(text, { scale, params }) {
      this.opens.push({ scale, params });
      const h = own[1];
      const w = takes && params.Aspect != null ? Math.round(h * Number(params.Aspect)) : own[0];
      return { width: w, height: h, pixel_width: Math.round(w * scale), pixel_height: Math.round(h * scale),
               duration: 1, fps: 10, loop: false, mode: "pure", params: takes ? { Aspect: "2" } : {} };
    },
    takePrinted() { return ""; },
    catalog() { return null; },
  };
}

/** A `fill` widget in a box `bw` by `bh` (CSS pixels), open on `engine`. */
async function filled(engine, bw, bh, attrs = {}) {
  env.now = 0;
  env.engine = engine;
  const w = new PsAnimWidget();
  w.clientWidth = bw;
  w.clientHeight = bh;
  w.setAttribute("fill", "");
  for (const [k, v] of Object.entries(attrs)) w.setAttribute(k, v);
  w.connectedCallback();
  w.source = "% a movie";
  const deadline = Date.now() + 10000;
  while (!w.meta && Date.now() < deadline) await new Promise((r) => setTimeout(r, 5));
  assert.ok(w.meta, "the movie opened");
  return { w, worker: env.workers.at(-1) };
}

/** Resize `w`'s box to `bw` by `bh`, as a ResizeObserver delivers it. */
function resize(w, bw, bh) {
  w.clientWidth = bw;
  w.clientHeight = bh;
  w.ro.resized();
}

const pause = (ms) => new Promise((r) => setTimeout(r, ms));
const loads = (w) => w.listeners.filter((e) => e.type === "psanim-load").length;

test("fill gives a movie that takes /Aspect the box's shape, and opens it once more when a resize stops (#435)", async () => {
  const { w, worker } = await filled(shapedEngine(true, [180, 90]), 400, 100);
  try {
    assert.equal(loads(w), 1);
    assert.equal(w.aspect, 4, "the box's shape");
    assert.equal(w.takesAspect, true);
    assert.deepEqual([w.meta.width, w.meta.height], [360, 90]);
    assert.equal(w.canvas.style.width, "400px", "stretched over the box");
    assert.equal(w.canvas.style.height, "100px");
    // Dragged: four sizes, less than 0.3 s apart. One open, after the last.
    for (const bw of [380, 350, 320, 300]) { resize(w, bw, 100); await pause(60); }
    assert.equal(loads(w), 1, "not while the box is being resized");
    await pause(400);
    await settle();
    assert.equal(loads(w), 2, "once, when it stopped");
    assert.equal(worker.opens.at(-1).box.join(), "300,100");
    assert.equal(w.aspect, 3);
    assert.equal(w.meta.width, 270);
    // The movie's own shape: no Aspect.
    resize(w, 200, 100);
    await pause(400);
    await settle();
    assert.equal(loads(w), 3);
    assert.equal(w.aspect, null, "its own shape is given no Aspect");
    assert.equal(w.meta.width, 180);
    // Within 1% of the shape it was opened at: nothing.
    resize(w, 201, 100);
    await pause(400);
    await settle();
    assert.equal(loads(w), 3, "a shape within 1% does not open it again");
    // A hidden box (no size): nothing.
    resize(w, 0, 0);
    await pause(400);
    await settle();
    assert.equal(loads(w), 3, "a box of no size does not open it again");
  } finally {
    w.disconnectedCallback();
    env.engine = null;
  }
});

test("fill opens a movie that takes no /Aspect again only for its size, never for a shape; it is centred (#435)", async () => {
  const engine = shapedEngine(false);
  const { w, worker } = await filled(engine, 400, 90);
  try {
    assert.equal(w.takesAspect, false);
    assert.equal(w.aspect, null);
    assert.ok(!Object.hasOwn(worker.opens[0].params ?? {}, "Aspect"));
    assert.deepEqual([w.meta.pixel_width, w.meta.pixel_height], [160, 90], "fitted to the box's height");
    assert.equal(w.canvas.style.left, "120px", "centred");
    assert.equal(w.canvas.style.width, "160px");
    // A wider box of the same height: the same picture, so nothing opens.
    resize(w, 600, 90);
    await pause(400);
    await settle();
    assert.equal(loads(w), 1, "a new shape does not open it again");
    assert.equal(w.canvas.style.left, "220px", "centred again at once");
    // Twice as high: twice the pixels, so it opens again, for its size.
    resize(w, 600, 180);
    await pause(400);
    await settle();
    assert.equal(loads(w), 2);
    assert.deepEqual([w.meta.pixel_width, w.meta.pixel_height], [320, 180]);
    // And settles: no more opens.
    resize(w, 600, 180);
    await pause(400);
    await settle();
    assert.equal(loads(w), 2);
  } finally {
    w.disconnectedCallback();
    env.engine = null;
  }
});

test("fill: an Aspect in params wins over the box's shape (#435)", async () => {
  const { w, worker } = await filled(shapedEngine(true), 400, 100, { params: '{"Aspect": 3}' });
  try {
    assert.equal(worker.opens[0].params.Aspect, 3);
    assert.equal(w.aspect, null, "the widget gave none of its own");
    assert.equal(w.meta.width, 270);
    resize(w, 360, 100);
    await pause(400);
    await settle();
    assert.equal(loads(w), 1, "a new shape does not open it again");
    assert.equal(w.canvas.style.left, "30px", "its picture is centred");
  } finally {
    w.disconnectedCallback();
    env.engine = null;
  }
});

test("a press on a named region tells the page with psanim-hit; a press on none does not (#78)", async () => {
  const { w, worker } = await widget(1);
  try {
    // The canvas is 1 by 1 client pixels: a press at (0.2, 0.3) is (20, 35)
    // on the 100 by 50 canvas, y up.
    worker.hits = (d) => (d.x < 50 ? ["ok", "panel"] : []);
    w.fire("pointerdown", { clientX: 0.2, clientY: 0.3 });
    await settle();
    w.fire("pointerdown", { clientX: 0.8, clientY: 0.3 });
    await settle();
    // Each asks at the press's movie time, the click's (#655).
    const clicks = worker.posted.filter((d) => d.type === "event" && d.name === "click");
    assert.equal(clicks.length, 2);
    assert.deepEqual(worker.hitAsks, [{ x: 20, y: 35, t: clicks[0].t }, { x: 80, y: 35, t: clicks[1].t }]);
    assert.equal(typeof clicks[0].t, "number");

    const hits = w.listeners.filter((e) => e.type === "psanim-hit");
    assert.equal(hits.length, 1, "one press held a region");
    assert.deepEqual(hits[0].detail, { name: "ok", x: 20, y: 35 });
    // An answer for a movie since replaced is not given.
    worker.holds = (d) => d.type === "hits";
    w.fire("pointerdown", { clientX: 0.2, clientY: 0.3 });
    await settle();
    w.source = "% another movie";
    await settle();
    worker.release();
    await settle();
    assert.equal(w.listeners.filter((e) => e.type === "psanim-hit").length, 1);
  } finally {
    w.disconnectedCallback();
  }
});

test("pressAt adds the topmost region's hit.NAME event at the press's time, in the same call (#655)", async () => {
  const { pressAt, hitTrack } = await import("../widget-core.js");
  const events = [];
  const engine = {
    hitsAt: (x, y) => (x < 50 ? ["ok", "panel"] : []),
    event: (name, t) => events.push([name, t]),
  };
  assert.equal(hitTrack("ok"), "hit.ok");
  assert.deepEqual(pressAt(engine, 20, 35, 1.25), ["ok", "panel"]);
  assert.deepEqual(events, [["hit.ok", 1.25]]);
  assert.deepEqual(pressAt(engine, 80, 35, 1.5), [], "a press on no region");
  assert.deepEqual(pressAt(engine, 20, 35), ["ok", "panel"], "no time: a question only");
  assert.deepEqual(events, [["hit.ok", 1.25]]);
});

test("a loop going round clears the hit.NAME tracks in order with the presses, whenever the answers come (#655)", async () => {
  const { w, worker } = await widget(1, { time: "loop" });
  try {
    worker.hits = () => ["ok"];
    await run(0, 0.2);
    // Two presses on the same region either side of the loop going round,
    // the first answered late (Codex, PR #657): the engine hears press,
    // clearHits, press, in that order, and nothing clears after the
    // answers, so the second press's event stays.
    worker.holds = (d) => d.type === "hits";
    await run(0.9, 0.95);
    w.fire("pointerdown", { clientX: 0.2, clientY: 0.3 });
    await settle();
    await run(1.05, 1.1);
    w.fire("pointerdown", { clientX: 0.2, clientY: 0.3 });
    await settle();
    worker.release();
    await settle();
    const order = worker.posted.map((d) => d.type === "event" ? d.name : d.type).filter((n) => n !== "clear");
    assert.deepEqual(order, ["click", "clearHits", "click"]);
    assert.equal(worker.hitAsks.length, 2);
    assert.ok(worker.hitAsks[0].t > 0.85 && worker.hitAsks[1].t < 0.2, JSON.stringify(worker.hitAsks));
    // No clear of a hit track from the page itself: the engine side does it.
    assert.ok(!worker.posted.some((d) => d.type === "clear" && d.name.startsWith("hit.")));
  } finally {
    w.disconnectedCallback();
  }
});

test("clearHits forgets the hit.NAME tracks pressAt added, in order with the presses (#655)", async () => {
  const { pressAt, clearHits } = await import("../widget-core.js");
  const log = [];
  const engine = {
    hitsAt: () => ["ok"],
    event: (name, t) => log.push(["event", name, t]),
    clearEvents: (name) => log.push(["clear", name]),
  };
  const tracks = new Set();
  pressAt(engine, 1, 1, 0.95, tracks);
  clearHits(engine, tracks);
  pressAt(engine, 1, 1, 0.05, tracks);
  assert.deepEqual(log, [["event", "hit.ok", 0.95], ["clear", "hit.ok"], ["event", "hit.ok", 0.05]]);
  assert.deepEqual([...tracks], ["hit.ok"], "the new round's track is kept for the next clear");
  clearHits(engine, tracks);
  assert.equal(tracks.size, 0);
});

test("the picture is an image named by its /Title, or by alt; alt=\"\" hides it (#78)", async () => {
  const { w } = await widget(1, {}, { title: "Stat panel", description: "A dashboard tile." });
  try {
    const a = (k) => w.canvas.getAttribute(k);
    assert.equal(a("role"), "img");
    assert.equal(a("aria-label"), "Stat panel");
    assert.equal(a("aria-description"), "A dashboard tile.");
    w.setAttribute("alt", "CPU at 40%");
    assert.equal(a("aria-label"), "CPU at 40%");
    assert.equal(a("aria-description"), null, "the page's words stand alone");
    assert.equal(w.shownText, "CPU at 40%");
    w.setAttribute("alt", "");
    assert.equal(a("role"), null);
    assert.equal(a("aria-hidden"), "true", "decorative");
  } finally {
    w.disconnectedCallback();
  }
});

test("the words a frame draws are given to a screen reader; a change is announced once it holds (#78)", async () => {
  const { w, worker } = await widget(100, { time: "run" });
  try {
    // The words of each frame: "3,180" until 4 s, then a number that
    // changes every frame until 7 s, then "1,879" for good.
    worker.answer = (f) => ({ text: f.at < 4 ? "3,180" : f.at < 7 ? `${Math.round(f.at * 10)}` : "1,879" });
    const said = [];
    let last = "";
    const watch = async (from, to) => {
      for (let t = from; t <= to + 1e-9; t += 1 / 60) {
        await run(t, t);
        if (w.saidNote.textContent && w.saidNote.textContent !== last) said.push([t, w.saidNote.textContent]);
        last = w.saidNote.textContent;
      }
    };
    await watch(0, 3);
    assert.equal(w.wordsNote.textContent, "3,180", "read when asked");
    assert.equal(w.shownText, "3,180");
    assert.deepEqual(said, [], "a movie's first words are not announced");
    await watch(3, 6.9);
    assert.deepEqual(said, [], "words that change every frame are never announced");
    assert.match(w.wordsNote.textContent, /^[0-9]+$/, "but are read when asked");
    await watch(6.9, 9.5);
    assert.equal(said.length, 1, JSON.stringify(said));
    assert.equal(said[0][1], "1,879");
    assert.ok(said[0][0] >= 8.5 && said[0][0] < 8.7, `announced once it held 1.5 s: ${said[0][0]}`);
    assert.equal(w.wordsNote.textContent, "1,879");
  } finally {
    w.disconnectedCallback();
  }
});

/** Run from `from` to `to` s, noting each new announcement as [t, words]. */
async function announcements(w, from, to, said) {
  let last = w.saidNote.textContent;
  for (let t = from; t <= to + 1e-9; t += 1 / 60) {
    await run(t, t);
    if (w.saidNote.textContent && w.saidNote.textContent !== last) said.push([+t.toFixed(2), w.saidNote.textContent]);
    last = w.saidNote.textContent;
  }
  return said;
}

test("a looping movie announces each change of its words once, not on every loop (#688)", async () => {
  const { w, worker } = await widget(6, { time: "loop" });
  try {
    // A credits roll: "Cast", then a name joins it, then "Crew", each held
    // two seconds, round and round.
    worker.answer = (f) => ({ text: f.at < 2 ? "Cast" : f.at < 4 ? "Cast Mara Quillfeather" : "Crew Fenwick Alder" });
    const said = await announcements(w, 0, 6, []);
    assert.deepEqual(said.map((s) => s[1]), ["Mara Quillfeather", "Crew Fenwick Alder"],
      "the first round: what changed, the first words not announced");
    await announcements(w, 6, 20, said);
    assert.equal(said.length, 2, `nothing again on later rounds: ${JSON.stringify(said)}`);
    assert.equal(w.wordsNote.textContent.length > 0, true, "still read when asked");
    // Tabbing through, a screen reader's own keys, and the same movie
    // opened again at a new size do not make it say the round again.
    w.fire("keydown", { key: "Tab", keyCode: 9 });
    w.fire("keydown", { key: "ArrowRight", keyCode: 39, ctrlKey: true, altKey: true });
    w.setAttribute("scale", "3");
    await settle();
    await announcements(w, 20, 32, said);
    assert.equal(said.length, 2, `nothing after Tab or a reopen: ${JSON.stringify(said)}`);
    // A key the movie may answer is an input: the next round is said again.
    w.fire("keydown", { key: " ", keyCode: 32 });
    await announcements(w, 32, 44, said);
    assert.ok(said.length > 2, `said again after a key: ${JSON.stringify(said)}`);
  } finally {
    w.disconnectedCallback();
  }
});

test("words the page sets back are announced again: an input forgets what was heard (#688)", async () => {
  const { w, worker } = await widget(100, { time: "run" });
  try {
    let status = "build passed";
    worker.answer = () => ({ text: status });
    const set = (s) => { status = s; w.setText("status", s); };
    const said = await announcements(w, 0, 3, []);
    set("build failed");
    await announcements(w, 3, 6, said);
    set("build passed");
    await announcements(w, 6, 9, said);
    assert.deepEqual(said.map((s) => s[1]), ["failed", "passed"]);
    // The same through a signal and through an event.
    status = "build failed";
    w.setSignal("n", 1);
    await announcements(w, 9, 12, said);
    status = "build passed";
    w.event("tick");
    await announcements(w, 12, 15, said);
    assert.deepEqual(said.map((s) => s[1]), ["failed", "passed", "failed", "passed"]);
    // With no input since, words heard since the last one are not
    // announced again: "passed" was, "failed" (not since the event) is.
    status = "build failed";
    await announcements(w, 15, 18, said);
    status = "build passed";
    await announcements(w, 18, 21, said);
    status = "build failed";
    await announcements(w, 21, 24, said);
    assert.deepEqual(said.map((s) => s[1]), ["failed", "passed", "failed", "passed", "failed"]);
  } finally {
    w.disconnectedCallback();
  }
});

test("an announcement the same as the one still there says all the words, so it is heard (#688)", async () => {
  const { w, worker } = await widget(100, { time: "run" });
  try {
    let words = "a 1";
    worker.answer = () => ({ text: words });
    const said = await announcements(w, 0, 3, []);
    words = "a 3";
    w.setText("t", words);
    await announcements(w, 3, 6, said);
    words = "a 3 3";
    w.setText("t", words);
    await announcements(w, 6, 9, said);
    assert.deepEqual(said.map((s) => s[1]), ["3", "a 3 3"]);
  } finally {
    w.disconnectedCallback();
  }
});

test("changedWords: the part that changed where that is clear, else all of it (#688)", async () => {
  const { changedWords } = await import("../widget-core.js");
  assert.equal(changedWords("CPU 67 %", "CPU 70 %"), "70", "between what stayed");
  assert.equal(changedWords("Requests / s 3,180 7.0%", "Requests / s 3,200 7.1%"), "3,200 7.1%", "at the end");
  assert.equal(changedWords("Cast", "Cast Mara Quillfeather"), "Mara Quillfeather", "added at the end");
  assert.equal(changedWords("hi there Sam online 9:41", "hi there ramen at 7? Sam online 9:41"), "ramen at 7?", "added between");
  assert.equal(changedWords("Cast Mara Tobias", "Mara Tobias Crew"), "Crew", "scrolled on");
  assert.equal(changedWords("7 passed 1 failed", "7 passed"), "7 passed", "only taken away: all");
  assert.equal(changedWords("Thanks for watching", "The End"), "The End", "nothing shared: all");
  assert.equal(changedWords("a b", "a b c"), "c");
  assert.equal(changedWords("", "a b"), "a b");
  assert.equal(changedWords("a b", "b"), "b", "a scroll that brought nothing new: all");
});

test("drawFrame sends a frame's words only when they change (#78)", async () => {
  const { drawFrame, openMovie } = await import("../widget-core.js");
  let words = "a";
  const engine = {
    open: () => ({ width: 1, height: 1, pixel_width: 1, pixel_height: 1 }),
    takePrinted: () => "", unchanged: () => false, takeSounds: () => [], lastSteps: 0,
    render: () => ({ width: 1, height: 1, data: new Uint8ClampedArray(4) }),
    frameText: () => words,
    setSignal() {}, setText() {}, recordSignal() {},
  };
  const ctx = { putImageData() {} };
  openMovie(engine, {}, { text: "%", scale: 1 });
  assert.equal(drawFrame(engine, ctx, 0, []).text, "a");
  assert.equal("text" in drawFrame(engine, ctx, 0.1, []), false);
  words = "";
  assert.equal(drawFrame(engine, ctx, 0.2, []).text, "");
  openMovie(engine, {}, { text: "%", scale: 1 });
  assert.equal(drawFrame(engine, ctx, 0, []).text, "", "a new movie says its words, even none");
});
