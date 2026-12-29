// <psanim-player> in Node: its src attribute, with fetches the test
// controls, and its frames, timeout and printed output against a fake Worker:
//   node --test web/test/*.test.mjs   (crates/psanim/tests/web.rs runs it)
import test from "node:test";
import assert from "node:assert/strict";
import { env, settle, animationFrame, intervals, emptyWasm } from "./dom.mjs";

const { PsAnimPlayer } = await import("../player.js");
env.fetches.set(new URL("../psanim.wasm", import.meta.url).href,
  () => ({ ok: true, arrayBuffer: async () => emptyWasm.buffer }));

/** A fetch of `url` that answers only when the test says. */
function held(url) {
  let answer;
  const gate = new Promise((r) => { answer = r; });
  env.fetches.set(url, () => gate);
  return {
    text: (body) => answer({ ok: true, status: 200, text: async () => body }),
    fail: (status) => answer({ ok: false, status }),
  };
}

test("a late response for an earlier src does not replace the current one (#230)", async () => {
  const p = new PsAnimPlayer();
  const a = held("A.ps");
  const b = held("B.ps");
  p.setAttribute("src", "A.ps");
  p.setAttribute("src", "B.ps");
  b.text("% movie B");
  await settle();
  assert.equal(p.source, "% movie B");
  a.text("% movie A");
  await settle();
  assert.equal(p.source, "% movie B", "A's response came after B was asked for");
});

test("a late failure for an earlier src shows no error over the current one", async () => {
  const p = new PsAnimPlayer();
  const a = held("A2.ps");
  const b = held("B2.ps");
  p.setAttribute("src", "A2.ps");
  p.setAttribute("src", "B2.ps");
  b.text("% movie B");
  await settle();
  a.fail(404);
  await settle();
  assert.ok(!p.err.textContent.includes("A2.ps"), p.err.textContent);
  assert.ok(!p.listeners.some((e) => e.detail?.message?.includes("A2.ps")));
});

test("setting source supersedes a src fetch still in flight", async () => {
  const p = new PsAnimPlayer();
  const a = held("A3.ps");
  p.setAttribute("src", "A3.ps");
  p.source = "% set directly";
  a.text("% movie A");
  await settle();
  assert.equal(p.source, "% set directly");
});

/** Wait (in real time) until `f()` is true. */
async function until(f, what) {
  const deadline = Date.now() + 5000;
  while (!f() && Date.now() < deadline) await new Promise((r) => setTimeout(r, 2));
  assert.ok(f(), what);
}

/** A player open on a pure movie of `duration` seconds, in a fake Worker. */
async function player(attrs = {}, setup = () => {}) {
  env.now = 0;
  env.meta = { duration: 4, fps: 10, loop: false, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  const p = new PsAnimPlayer();
  for (const [k, v] of Object.entries(attrs)) p.setAttribute(k, v);
  const before = env.workers.length;
  p.source = "% a movie";
  await until(() => env.workers.length > before, "a worker was started");
  const worker = env.workers.at(-1);
  setup(worker);
  await until(() => p.meta && worker.frames.length > 0, "the movie opened and drew");
  return { p, worker };
}

const events = (p, type) => p.listeners.filter((e) => e.type === type).map((e) => e.detail);

test("the player renders in a Worker and sends the pointer with each frame", async () => {
  const { p, worker } = await player();
  assert.equal(p.thread, "worker");
  assert.equal(worker.opens.length, 1);
  p.pointer.x = 12;
  await p.seek(2);
  const last = worker.frames.at(-1);
  assert.equal(last.at, 2);
  assert.equal(last.signals.mousex, 12);
  assert.ok("mousey" in last.signals && "mousedown" in last.signals);
});

/** Run `f` with `new Date()` (no arguments) giving the local time `at`:
 * the wall clock frozen, so a test of it cannot straddle midnight or a
 * daylight-saving change. `Date.now` and every other use stay real (the
 * waits time out on it). */
async function frozenDate(at, f) {
  const Real = globalThis.Date;
  const fixed = at.getTime();
  globalThis.Date = class extends Real {
    constructor(...a) { if (a.length === 0) super(fixed); else super(...a); }
  };
  try { return await f(); } finally { globalThis.Date = Real; }
}

test("the player sets the wall clock's signals, clock and weektime, with each frame (#78)", async () => {
  const { p, worker } = await player();
  // Sunday 13 December 2026, half a second before midnight: the last moment of psanim's week.
  const at = new Date(2026, 11, 13, 23, 59, 59, 500);
  assert.equal(at.getDay(), 0);
  await frozenDate(at, () => p.seek(1));
  const { clock, weektime } = worker.frames.at(-1).signals;
  assert.equal(clock, 86399.5);
  assert.equal(weektime, 6 * 86400 + 86399.5);
});

test("what the program printed is a psanim-print event, setup and frames", async () => {
  const { p } = await player({}, (w) => {
    w.printed = (d) => (d.type === "open" ? "setup text" : `at ${d.at}\n`);
  });
  // The open was answered before the test set `printed`: open again.
  p.source = "% again";
  await until(() => events(p, "psanim-print").some((d) => d.phase === "setup"), "setup printed");
  await p.seek(1.5);
  const prints = events(p, "psanim-print");
  assert.deepEqual(prints.find((d) => d.phase === "setup"), { text: "setup text", phase: "setup", time: null });
  assert.ok(prints.some((d) => d.phase === "frame" && d.time === 1.5 && d.text === "at 1.5\n"), JSON.stringify(prints));
});

test("one frame at a time: a scrub during a slow frame draws its last position once", async () => {
  const { p, worker } = await player();
  const drawn = worker.frames.length;
  worker.holds = (d) => d.type === "frame";
  p.seek(1);
  await until(() => worker.frames.length === drawn + 1, "the slow frame began");
  for (const t of [1.2, 1.4, 1.6, 3.3]) p.seek(t);
  await settle();
  assert.equal(worker.frames.length, drawn + 1, "nothing more is sent while a frame is drawn");
  worker.holds = () => false;
  worker.release();
  await until(() => worker.frames.length === drawn + 2, "the newest time was drawn next");
  await settle();
  assert.equal(worker.frames.length, drawn + 2, "once");
  assert.equal(worker.frames.at(-1).at, 3.3);
});

test("a frame past the timeout stops the Worker; a seek starts another", async () => {
  const { p, worker } = await player({ timeout: "30" });
  worker.holds = (d) => d.type === "frame";
  p.play();
  env.now = 500;
  animationFrame();
  await until(() => worker.terminated, "the stuck worker was stopped");
  assert.equal(p.playing, false, "paused");
  assert.match(p.err.textContent, /the frame at 0.50 s took longer than 30 ms/);
  assert.equal(p.time, 0.5, "the scrubber is put back at the frame that ran over");
  assert.ok(events(p, "psanim-error").some((d) => /took longer/.test(d.message)));
  assert.equal(p.thread, null);
  // A draw (what a pointer move asks for) does not start another: it would only time out again.
  const workers = env.workers.length;
  await p.draw();
  assert.equal(env.workers.length, workers);
  p.seek(0.5);
  await until(() => env.workers.length === workers + 1, "a seek started a new worker");
  const fresh = env.workers.at(-1);
  await until(() => fresh.frames.length > 0, "and drew");
  assert.equal(fresh.frames.at(-1).at, 0.5);
  assert.equal(p.err.textContent, "");
});

test("a new program does not wait behind a slow frame", async () => {
  const { p, worker } = await player();
  worker.holds = (d) => d.type === "frame";
  p.seek(2);
  await until(() => worker.held.length === 1, "a slow frame");
  const workers = env.workers.length;
  p.source = "% edited";
  await until(() => env.workers.length === workers + 1, "a new worker for the new program");
  assert.ok(worker.terminated, "the busy one was stopped");
  const fresh = env.workers.at(-1);
  await until(() => fresh.frames.length > 0, "the new program drew");
  assert.equal(p.err.textContent, "", "the old frame's end is not an error");
});

test("thread=main renders on the page's thread", async () => {
  // The fake module has no exports: opening fails, but on the page's thread.
  const p = new PsAnimPlayer();
  p.setAttribute("thread", "main");
  const workers = env.workers.length;
  p.source = "% a movie";
  await until(() => p.err.textContent !== "", "the open finished");
  assert.equal(env.workers.length, workers, "no worker");
  assert.equal(p.thread, "main");
});

test("removed from the page the Worker stops; put back, it opens again", async () => {
  const { p, worker } = await player();
  await p.seek(1.25);
  p.disconnectedCallback();
  assert.ok(worker.terminated);
  assert.equal(p.thread, null);
  const workers = env.workers.length;
  p.connectedCallback();
  await until(() => env.workers.length === workers + 1 && env.workers.at(-1).frames.length > 0, "opened and drew again");
  assert.equal(env.workers.at(-1).frames.at(-1).at, 1.25, "at the time it had");
});

test("a frame that fails while playing pauses, and the frames asked for meanwhile are not drawn", async () => {
  const { p, worker } = await player();
  const drawn = worker.frames.length;
  worker.holds = (d) => d.type === "frame";
  p.play();
  for (let k = 1; k <= 5; k++) {
    env.now = k * 50;
    animationFrame();
  }
  await until(() => worker.held.length === 1, "one frame being drawn");
  const original = worker.onmessage;
  // Answer the frame being drawn with a program error.
  const id = Math.max(...p.driver.calls.keys());
  worker.held = [];
  original({ data: { id, ok: false, info: { kind: "undefined", message: "boom" }, text: "boom", ps: true } });
  await settle();
  assert.equal(p.playing, false);
  assert.equal(p.err.textContent, "boom");
  assert.equal(worker.frames.length, drawn + 1, "no second frame after the error");
  assert.equal(events(p, "psanim-error").filter((d) => d.message === "boom").length, 1);
});

test("after a timeout, a seek on an autoplay player draws there without playing on", async () => {
  const { p, worker } = await player({ timeout: "30", autoplay: "" });
  assert.equal(p.playing, true, "autoplay played the program given");
  worker.holds = (d) => d.type === "frame";
  env.now += 500;
  animationFrame();
  await until(() => worker.terminated, "stopped");
  const workers = env.workers.length;
  p.seek(1);
  await until(() => env.workers.length === workers + 1 && env.workers.at(-1).frames.length > 0, "drew in a new worker");
  assert.equal(p.playing, false, "not playing into the slow frame again");
  assert.equal(env.workers.at(-1).frames.at(-1).at, 1);
});

test("play after an open that timed out starts another engine", async () => {
  env.meta = { duration: 4, fps: 10, loop: false, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  const p = new PsAnimPlayer();
  p.setAttribute("timeout", "30");
  const before = env.workers.length;
  env.holds = (d) => d.type === "open";
  p.source = "% slow to open";
  await until(() => env.workers.length > before && env.workers.at(-1).terminated, "the open timed out");
  env.holds = undefined;
  assert.equal(p.meta, null);
  assert.match(p.err.textContent, /opening the movie took longer than 30 ms/);
  p.play();
  await until(() => env.workers.length === before + 2 && p.meta, "play started another and opened");
  await until(() => p.playing, "and plays");
});

test("a pause while a new program opens is kept when it opens", async () => {
  const { p } = await player();
  p.play();
  assert.equal(p.playing, true);
  env.holds = (d) => d.type === "open";
  // A frame is in flight or not: either way the open goes to a Worker that holds it.
  const before = env.workers.length;
  p.source = "% another";
  p.pause();
  await settle();
  const w = env.workers.length > before ? env.workers.at(-1) : null;
  env.holds = undefined;
  const target = w ?? env.workers.at(-1);
  await until(() => target.held.length > 0 || p.meta, "the open is held");
  target.holds = () => false;
  target.release();
  await until(() => target.opens.length > 0 && p.opening == null, "opened");
  await settle();
  assert.equal(p.playing, false, "the pause stood");
});

test("a seek after a timeout settles with the restarted frame's result", async () => {
  const { p, worker } = await player({ timeout: "30" });
  worker.holds = (d) => d.type === "frame";
  p.seek(2);
  await until(() => worker.terminated, "stopped");
  assert.equal(await p.seek(0.5), true, "drawn in the new engine");
  assert.equal(env.workers.at(-1).frames.at(-1).at, 0.5);
});

test("a program that arrives while the player is detached opens when it is put back", async () => {
  env.meta = { duration: 4, fps: 10, loop: false, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  const p = new PsAnimPlayer();
  p.setAttribute("autoplay", "");
  p.isConnected = false;
  const before = env.workers.length;
  p.source = "% fetched after removal";
  await settle();
  await new Promise((r) => setTimeout(r, 20));
  assert.equal(env.workers.length, before, "no engine for a detached player");
  p.isConnected = true;
  p.connectedCallback();
  await until(() => p.meta && env.workers.at(-1).frames.length > 0, "opened and drew once connected");
  await until(() => p.playing, "and autoplays");
});

test("the player's picture is an image named by its /Title, or by alt (#78)", async () => {
  const meta = env.meta;
  env.meta = { ...meta, title: "Spinner", description: "A loading indicator." };
  const before = env.workers.length;
  const p = new PsAnimPlayer();
  p.source = "% a movie";
  await until(() => env.workers.length > before && p.meta, "opened");
  env.meta = meta;
  const a = (k) => p.stage.getAttribute(k);
  assert.equal(a("role"), "img");
  assert.equal(a("aria-label"), "Spinner");
  assert.equal(a("aria-description"), "A loading indicator.");
  p.setAttribute("alt", "Loading");
  assert.equal(a("aria-label"), "Loading");
  assert.equal(a("aria-description"), null);
  p.setAttribute("alt", "");
  assert.equal(a("role"), null);
  assert.equal(a("aria-hidden"), "true");
});

test("exportVideo renders in a Worker of its own: the program, progress, the result, an error, a stop (#7)", async () => {
  const posts = [];
  const made = [];
  const Fake = globalThis.Worker;
  globalThis.Worker = class extends Fake {
    constructor(url, o) {
      super(url, o);
      this.url = String(url);
      made.push(this);
    }
    postMessage(d) {
      if (d.type == null) posts.push(d);
      else super.postMessage(d);
    }
  };
  try {
    const p = new PsAnimPlayer();
    p.source = "% the movie";
    await settle();
    const progress = [];
    const done = p.exportVideo({ format: "webm", onProgress: (k, n) => progress.push([k, n]) });
    await until(() => posts.length === 1, "the program posted");
    const w = made.at(-1);
    assert.match(w.url, /export-worker\.js$/);
    assert.equal(posts[0].text, "% the movie");
    assert.equal(posts[0].format, "webm");
    assert.equal(posts[0].sound, true);
    assert.ok(posts[0].module, "the compiled module goes with it");
    w.onmessage({ data: { progress: [1, 2] } });
    w.onmessage({ data: { progress: [2, 2] } });
    w.onmessage({ data: { ok: true, value: { format: "webm", audio: "opus" } } });
    assert.deepEqual(await done, { format: "webm", audio: "opus" });
    assert.deepEqual(progress, [[1, 2], [2, 2]]);
    assert.ok(w.terminated, "the Worker is stopped when it is done");

    const failed = p.exportVideo({ sound: false });
    await until(() => posts.length === 2, "posted again");
    assert.equal(posts[1].sound, false);
    made.at(-1).onmessage({ data: { ok: false, ps: true, info: { kind: "undefined", message: "nosuchname" }, text: "nosuchname" } });
    await assert.rejects(failed, (e) => e.name === "PsAnimError" && e.info.kind === "undefined");
    assert.ok(made.at(-1).terminated);

    const stop = new AbortController();
    const stopped = p.exportVideo({ signal: stop.signal });
    await until(() => posts.length === 3, "posted a third time");
    stop.abort(new Error("stopped by the page"));
    await assert.rejects(stopped, /stopped by the page/);
    assert.ok(made.at(-1).terminated, "a stop ends the Worker");

    // A Worker whose script never runs: the export goes on on the page's
    // thread (Node has no VideoEncoder, so there it says so: the fallback
    // was taken).
    const fallback = p.exportVideo({});
    await until(() => posts.length === 4, "posted a fourth time");
    made.at(-1).onerror({ message: "blocked", preventDefault() {} });
    await assert.rejects(fallback, /no WebCodecs VideoEncoder/);
    assert.ok(made.at(-1).terminated);

    // After the script ran, a Worker error is the export's error.
    const broke = p.exportVideo({});
    await until(() => posts.length === 5, "posted a fifth time");
    made.at(-1).onmessage({ data: { started: true } });
    made.at(-1).onerror({ message: "out of memory", preventDefault() {} });
    await assert.rejects(broke, /export's worker failed: out of memory/);

    const empty = new PsAnimPlayer();
    await assert.rejects(empty.exportVideo(), /no program/);
  } finally {
    globalThis.Worker = Fake;
  }
});

/** What the player's `audio` makes: an <audio> with a clock the test sets. */
class FakeAudio {
  constructor() {
    Object.assign(this, { currentTime: 0, duration: NaN, paused: true, ended: false, error: null, src: "", plays: 0, seeks: [], loads: 0, playbackRate: 1 });
    this.on = new Map();
    this.heard = 0;   // it has played from 0 to here
    this.played = { get length() { return this.a.heard > 0 ? 1 : 0; }, end: () => this.heard, a: this };
  }
  set currentTime(t) { this._t = t; this.seeks?.push(t); this.ended = false; }
  get currentTime() { return this._t; }
  play() { this.plays++; this.paused = false; this.ended = false; return Promise.resolve(); }
  pause() { this.paused = true; }
  addEventListener(type, f, o) { this.on.set(type, [...(this.on.get(type) ?? []), { f, once: o?.once }]); }
  fire(type) {
    const all = this.on.get(type) ?? [];
    this.on.set(type, all.filter((l) => !l.once));
    for (const l of all) l.f({ type });
  }
  removeAttribute() {}
  /** As a browser's: the length unknown again, stopped, at 0, at rate 1. */
  load() { Object.assign(this, { loads: this.loads + 1, duration: NaN, paused: true, ended: false, heard: 0, playbackRate: 1, _t: 0 }); }
  /** It comes to its end, and the browser says so. */
  end() {
    Object.assign(this, { _t: this.duration, heard: this.duration, paused: true, ended: true });
    this.fire("ended");
  }
}

/** Run `f` with document.createElement("audio") giving FakeAudios. */
async function withFakeAudio(f) {
  const make = document.createElement;
  document.createElement = (tag) => (tag === "audio" ? new FakeAudio() : make(tag));
  try { return await f(); } finally { document.createElement = make; }
}

/** One animation frame `ms` after the last. */
function tickAfter(ms) {
  env.now += ms;
  animationFrame();
}

test("with a soundtrack, autoplay waits for the play button, which starts both (#197)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", autoplay: "" });
  const a = p.audioElement;
  assert.ok(a instanceof FakeAudio);
  assert.equal(a.src, "song.wav");
  await settle();
  assert.equal(p.playing, false, "no autoplay with audio");
  assert.equal(a.plays, 0);
  p.play();
  assert.equal(p.playing, true);
  assert.equal(a.plays, 1);
  assert.equal(a.paused, false);
  p.pause();
  assert.equal(a.paused, true, "pause stops both");
}));

test("the soundtrack's clock is the film's: a seek, the scrubber and a loop move both (#197)", () => withFakeAudio(async () => {
  const { p, worker } = await player({ audio: "song.wav", loop: "" });
  const a = p.audioElement;
  a.duration = 6;   // longer than the 4 s film
  p.play();
  a.currentTime = 1.25;
  tickAfter(16);
  assert.equal(p.time, 1.25, "the time is the sound's");
  // The sound stalls (or the page pauses it): the film waits with it.
  a.paused = true;
  tickAfter(500);
  assert.equal(p.time, 1.25, "the film waits for the sound");
  a.paused = false;
  a.currentTime = 2.5;
  tickAfter(16);
  assert.equal(p.time, 2.5);
  await settle();
  assert.equal(worker.frames.at(-1).at, 2.5);
  // A seek while playing moves the sound.
  await p.seek(3);
  assert.equal(a.currentTime, 3);
  // Past the film's end the sound goes round with it.
  a.currentTime = 4.1;
  tickAfter(16);
  assert.ok(Math.abs(p.time - 0.1) < 1e-9, `${p.time}`);
  assert.ok(Math.abs(a.currentTime - 0.1) < 1e-9, "the sound went back to the film's time");
  assert.equal(p.round, 1);
  p.pause();
}));

test("a soundtrack as long as the film: once it has ended the frame clock reaches the loop, and both go round (#197)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", loop: "" });
  const a = p.audioElement;
  a.duration = 3.99;
  p.play();
  a.currentTime = 3.98;
  tickAfter(16);
  assert.equal(p.time, 3.98);
  // It ends (an element that ends pauses); the film runs on for the last moment.
  a.ended = true;
  a.paused = true;
  tickAfter(50);
  assert.ok(Math.abs(p.time - 0.03) < 1e-9, `${p.time}`);
  assert.equal(a.ended, false);
  assert.ok(Math.abs(a.currentTime - 0.03) < 1e-9);
  assert.equal(a.plays, 2, "played again from the start");
  // A seek past the sound's end: the frame clock carries the film there.
  await p.seek(3.995);
  assert.equal(a.paused, true);
  tickAfter(100);
  assert.ok(p.time < 0.2 && p.round === 2, `${p.time} ${p.round}`);
  p.pause();
}));

test("at the film's loop the sound is not moved until its end has been told, and the film waits for that (#729)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", loop: "" });
  const a = p.audioElement;
  a.duration = 4;   // as long as the film
  p.play();
  const round = () => { a.currentTime = 4.002; a.heard = 4; a.seeks = []; tickAfter(16); };
  a.currentTime = 3.9;
  tickAfter(16);
  round();
  assert.deepEqual(a.seeks, [], "WebKit would take the end it is about to tell for one at the new place");
  tickAfter(16);
  assert.deepEqual([p.time, p.round], [3.9, 0], "the film waits at its end");
  a.end();
  assert.deepEqual(a.seeks, [], "not inside the event: WebKit's sound may stand still then");
  tickAfter(16);
  assert.deepEqual([p.time, p.round, a.seeks], [0, 1, [0]], "both go round, from the very start");
  assert.equal(a.paused, false);
  a.currentTime = 1;
  tickAfter(16);
  assert.equal(p.time, 1, "its clock is the film's again");
  // An end that is never told is waited for 100 ms.
  round();
  tickAfter(60);
  assert.deepEqual(a.seeks, []);
  tickAfter(60);
  assert.deepEqual([p.round, a.seeks, a.paused], [2, [0], false]);
  // A seek meanwhile: both go on from there.
  round();
  await p.seek(2.5);
  assert.deepEqual(a.seeks, []);
  a.end();
  tickAfter(16);
  assert.deepEqual([p.time, p.round, a.seeks], [2.5, 2, [2.5]]);
  // A pause meanwhile, then play: from where the film is.
  tickAfter(16);
  round();
  p.pause();
  a.fire("ended");
  assert.deepEqual([p.time, p.round, a.seeks], [2.5, 2, []]);
  p.play();
  assert.deepEqual([a.currentTime, a.paused, a.loads], [2.5, false, 0]);
  p.pause();
}));

test("a page that is not seen, with no animation frames: the soundtrack still stops at the film's end (#872)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav" });
  const a = p.audioElement;
  a.duration = 60;   // the film is 4 s
  p.play();
  a.currentTime = 1;
  tickAfter(16);
  // The tab is hidden: from here the sound's own events and timers come.
  env.now += 1000;
  a.currentTime = 2;
  a.fire("timeupdate");
  assert.deepEqual([p.time, p.playing, a.paused], [2, true, false]);
  env.now += 2100;
  a.currentTime = 4.1;
  a.fire("timeupdate");
  assert.deepEqual([p.time, p.playing, a.paused], [4, false, true], "both stop at the film's end");
  // Shown again, the frame that waited changes nothing.
  tickAfter(5000);
  assert.deepEqual([p.time, p.playing, a.paused], [4, false, true]);
  intervals();
  assert.equal(env.intervals.size, 0, "the timer ends with the film");
}));

test("not seen, a loop takes the soundtrack round, one longer, as long and shorter than the film (#872)", () => withFakeAudio(async () => {
  for (const [length, told] of [[60, false], [4, true], [1.5, true]]) {
    const { p, worker } = await player({ audio: "song.wav", loop: "" });
    const a = p.audioElement;
    a.duration = length;
    p.play();
    a.currentTime = 1;
    tickAfter(16);
    await settle();
    const drawn = worker.frames.length;
    if (!told) {
      env.now += 3100;
      a.currentTime = 4.1;
      a.fire("timeupdate");
    } else {
      // Its last event before `ended`; at the loop the end is waited for.
      env.now += (length - 1) * 1000;
      a.currentTime = length;
      a.fire("timeupdate");
      assert.equal(p.round, 0);
      a.end();
      assert.equal(p.round, 0, "not inside the event (#729)");
      await settle();
      if (length < 4) {
        env.now += 2600;   // silent to the film's end: only the timer comes
        intervals();
      }
    }
    assert.equal(p.round, 1, `a sound of ${length} s goes round`);
    assert.ok(p.time < 0.2 && Math.abs(a.currentTime - p.time) < 1e-9, `film ${p.time}, sound ${a.currentTime}`);
    assert.equal(a.paused, false);
    await settle();
    assert.equal(worker.frames.length, drawn, "nothing is drawn meanwhile");
    // Shown again: a frame at the sound's time.
    a.currentTime = 1.2;
    tickAfter(1000);
    await settle();
    assert.deepEqual([p.time, worker.frames.at(-1).at, p.round], [1.2, 1.2, 1]);
    p.pause();
  }
}));

test("not seen, a sound shorter than the timer is late plays in every round (Codex, PR #880)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", loop: "" });
  const a = p.audioElement;
  a.duration = 0.1;   // the film is 4 s
  p.play();
  tickAfter(16);
  a.end();
  await settle();
  for (let round = 1; round <= 3; round++) {
    const plays = a.plays;
    env.now += 4300;   // 0.2 s and more past the film's end
    intervals();
    assert.deepEqual([p.round, p.time, a.currentTime, a.plays, a.paused], [round, 0, 0, plays + 1, false]);
    a.end();
    await settle();
  }
  p.pause();
}));

test("not seen, the sound is not played again before its end is told (#872)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", loop: "" });
  const a = p.audioElement;
  a.duration = 4;   // as long as the film
  p.play();
  tickAfter(16);
  a.currentTime = 3;
  tickAfter(16);
  const plays = a.plays;
  env.now += 1000;
  Object.assign(a, { _t: 4, heard: 4, paused: true, ended: true });
  a.fire("timeupdate");
  intervals();
  assert.deepEqual([p.round, a.plays], [0, plays], "it is over, but `ended` has not come");
  a.fire("ended");
  await settle();
  assert.deepEqual([p.round, a.plays, a.paused], [1, plays + 1, false]);
  p.pause();
}));

test("a frame drawn on the page's thread for long does not pass for a page not seen (Codex, PR #880)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", loop: "" });
  p.meta = { ...p.meta, duration: 4, fps: 30, cues: [{ t: 0, name: "tick", opts: {} }] };
  const out = await fakeOut(p);
  const played = [];
  out.playCues = (cues) => played.push(...cues.map((c) => c.at));
  const a = p.audioElement;
  a.duration = 4;
  p.play();
  const at = async (t) => { a.currentTime = t; tickAfter(16); await settle(); };
  await at(0.01);
  const { driver } = p;
  const frame = driver.frame.bind(driver);
  driver.frame = (...args) => { env.now += 300; return frame(...args); };
  await at(3.95);   // the next round's first cue is within this frame's reach
  await at(3.98);
  await at(4);      // the film waits for the sound's end
  a.end();          // told before the next frame
  a.fire("timeupdate");
  intervals();
  await settle();
  tickAfter(16);
  await settle();
  assert.equal(p.round, 1);
  assert.deepEqual(played, [0, 4], "the round's first cue is heard");
  p.pause();
  p.soundOut = null;
}));

test("a film that ends not seen stops its sound first and draws its end when seen (Codex, PR #880)", () => withFakeAudio(async () => {
  const { p, worker } = await player({ audio: "song.wav" });
  const a = p.audioElement;
  a.duration = 60;
  p.play();
  tickAfter(16);
  await settle();
  const drawn = worker.frames.length;
  env.now += 1000;
  a.currentTime = 4.2;
  a.fire("timeupdate");
  await settle();
  assert.deepEqual([p.playing, a.paused, p.time], [false, true, 4]);
  assert.equal(worker.frames.length, drawn, "nothing is drawn that nobody sees");
  tickAfter(16);
  await settle();
  assert.equal(worker.frames.length, drawn + 1);
  assert.ok(worker.frames.at(-1).at > 3.99);
}));

test("not seen, the cues the last frame kept for the next round are not played (Codex, PR #880)", () => withFakeAudio(async () => {
  for (const [told, late] of [[true, false], [false, false], [true, true], [false, true]]) {
    const { p, worker } = await player({ audio: "song.wav", loop: "" });
    p.meta = { ...p.meta, duration: 4, fps: 30, cues: [{ t: 0, name: "tick", opts: {} }] };
    const out = await fakeOut(p);
    const played = [];
    out.playCues = (cues) => played.push(...cues.map((c) => c.at));
    const a = p.audioElement;
    a.duration = 4;
    p.play();
    const at = async (t) => { a.currentTime = t; tickAfter(16); await settle(); };
    await at(0.01);
    if (late) worker.holds = (d) => d.type === "frame";   // answered only after the loop
    await at(3.95);   // the next round's first cue is within this frame's reach
    await at(3.98);
    assert.deepEqual(played, [0]);
    env.now += 270;
    a.currentTime = 4;
    if (told) a.fire("timeupdate");   // the film waits for the end to be told
    a.end();
    await settle();
    env.now += 1000;
    intervals();
    assert.equal(p.round, 1);
    assert.equal(worker.held.length, late ? 1 : 0);
    worker.holds = () => false;
    worker.release();
    await settle();
    assert.deepEqual(played, [0], `nothing sounds that nobody sees (told ${told}, late ${late})`);
    p.pause();
    p.soundOut = null;
  }
}));

test("a frame whose time is just before the timer's does not take the film back (#872)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", loop: "" });
  const a = p.audioElement;
  a.duration = 1;
  p.play();
  a.currentTime = 1;
  a.end();
  env.now += 500;
  intervals();
  const at = p.time;
  env.now -= 10;
  animationFrame();
  assert.equal(p.time, at);
  env.now += 60;
  animationFrame();
  assert.ok(Math.abs(p.time - at - 0.05) < 1e-9, `${p.time - at}`);
  p.pause();
}));

test("a soundtrack whose length the browser gets wrong is loaded again, and joins the film where it is (#729)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", loop: "" });
  const a = p.audioElement;
  a.duration = 4;
  p.play();
  a.playbackRate = 1.5;
  // What WebKit does: played to 4 s, sent back, and said to end there.
  const wrong = () => Object.assign(a, { heard: 4, _t: 0.0003, duration: 0.0003, paused: true, ended: true });
  wrong();
  tickAfter(16);
  assert.equal(a.loads, 1);
  const from = p.time;
  tickAfter(300);
  tickAfter(300);
  assert.ok(Math.abs(p.time - from - 0.6) < 1e-9, "the film goes on meanwhile");
  assert.equal(a.loads, 1);
  const plays = a.plays;
  a.duration = 4;
  a.fire("loadedmetadata");
  assert.equal(a.currentTime, p.time);
  assert.equal(a.plays, plays + 1);
  assert.equal(a.playbackRate, 1.5, "load() sets the rate back");
  a.currentTime = 2;
  tickAfter(16);
  assert.equal(p.time, 2, "its clock is the film's again");
  // Wrong again at once: not a load each frame, one a second.
  wrong();
  tickAfter(16);
  assert.equal(a.loads, 1);
  tickAfter(1000);
  assert.equal(a.loads, 2);
  // Paused while it loads: it stays quiet, and play starts it.
  p.pause();
  a.duration = 4;
  a.fire("loadedmetadata");
  assert.equal(a.paused, true);
  p.play();
  assert.equal(a.paused, false);
  // Refused without a click after a load: the film plays on without it.
  tickAfter(1000);
  wrong();
  tickAfter(16);
  assert.equal(a.loads, 3);
  const { warn } = console;
  const said = [];
  console.warn = (m) => said.push(m);
  try {
    a.play = () => Promise.reject(Object.assign(new Error("no gesture"), { name: "NotAllowedError" }));
    a.duration = 4;
    a.fire("loadedmetadata");
    await settle();
  } finally { console.warn = warn; }
  assert.equal(p.playing, true);
  assert.match(said.join(), /did not start the sound again/);
  const at = p.time;
  tickAfter(100);
  assert.ok(Math.abs(p.time - at - 0.1) < 1e-9);
  delete a.play;
  p.pause();
  p.play();
  assert.equal(a.paused, false, "the play button brings it back");
  p.pause();
}));

test("a short soundtrack, a real end, a pause and a slow network do not load it again (#729)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", loop: "" });
  const a = p.audioElement;
  // A slow network: nothing known, nothing played.
  p.play();
  for (let i = 0; i < 5; i++) tickAfter(500);
  assert.equal(p.time, 0, "the film waits for it");
  // A real length of 0.4 s: it plays, ends, and is silent to the loop.
  a.duration = 0.4;
  a.currentTime = 0.2;
  a.heard = 0.2;
  tickAfter(16);
  a.end();
  for (let i = 0; i < 40; i++) tickAfter(100);
  assert.equal(p.round, 1);
  // Paused by the page in the middle, then waiting for data.
  a.currentTime = 0.3;
  a.pause();
  for (let i = 0; i < 5; i++) tickAfter(500);
  // A length only estimated, put right at the end.
  a.paused = false;
  a.duration = 3.5;
  a.currentTime = 3;
  a.heard = 3;
  tickAfter(16);
  a.duration = 3.1;
  a.end();
  tickAfter(100);
  tickAfter(100);
  assert.equal(a.loads, 0);
  p.pause();
}));

test("the signals file: the movie opens with it, again when it changes, and a missing one is the error (#197)", async () => {
  env.now = 0;
  env.meta = { duration: 4, fps: 10, loop: false, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  let answer;
  env.fetches.set("a.csv", () => new Promise((r) => { answer = r; }));
  env.fetches.set("b.csv", () => ({ ok: true, status: 200, text: async () => "t,level\n0,2\n" }));
  const p = new PsAnimPlayer();
  p.setAttribute("signals", "a.csv");
  const before = env.workers.length;
  p.source = "% a movie";
  await settle();
  assert.equal(env.workers.length, before, "the open waits for the signals");
  answer({ ok: true, status: 200, text: async () => "t,level\n0,1\n" });
  await until(() => p.meta, "opened");
  const worker = env.workers.at(-1);
  assert.equal(worker.opens.length, 1, "once");
  assert.equal(worker.opens[0].signals, "t,level\n0,1\n");
  p.setAttribute("signals", "b.csv");
  await until(() => worker.opens.length === 2, "opened again");
  assert.equal(worker.opens[1].signals, "t,level\n0,2\n");
  p.setAttribute("signals", "missing.csv");
  await until(() => events(p, "psanim-error").length > 0, "an error");
  assert.match(events(p, "psanim-error")[0].message, /cannot fetch the signals missing\.csv: 404/);
});

test("signals changed while the open waits: it opens with the newest, once (#197)", async () => {
  env.now = 0;
  env.meta = { duration: 4, fps: 10, loop: false, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  let answerA;
  env.fetches.set("slow.csv", () => new Promise((r) => { answerA = r; }));
  env.fetches.set("fast.csv", () => ({ ok: true, status: 200, text: async () => "t,level\n0,9\n" }));
  const p = new PsAnimPlayer();
  p.setAttribute("signals", "slow.csv");
  const before = env.workers.length;
  p.source = "% a movie";
  await settle();
  p.setAttribute("signals", "fast.csv");
  await settle();
  answerA({ ok: true, status: 200, text: async () => "t,level\n0,1\n" });
  await until(() => p.meta, "opened");
  await settle();
  const worker = env.workers.at(-1);
  assert.equal(env.workers.length, before + 1);
  assert.deepEqual(worker.opens.map((o) => o.signals), ["t,level\n0,9\n"]);
});

test("a newer signals replaces one whose fetch has stalled, and so does taking it away (#722)", async () => {
  env.now = 0;
  env.meta = { duration: 4, fps: 10, loop: false, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  env.fetches.set("stalled.csv", () => new Promise(() => {}));   // never answers
  env.fetches.set("ready.csv", () => ({ ok: true, status: 200, text: async () => "t,level\n0,9\n" }));
  for (const [change, want] of [[(p) => p.setAttribute("signals", "ready.csv"), "t,level\n0,9\n"],
    [(p) => { p._attrs.delete("signals"); p.attributeChangedCallback("signals", "stalled.csv", null); }, null]]) {
    const p = new PsAnimPlayer();
    p.setAttribute("signals", "stalled.csv");
    p.source = "% a movie";
    await settle();
    assert.equal(p.meta, null);
    change(p);
    await until(() => p.meta, "opened without the stalled one");
    assert.deepEqual(env.workers.at(-1).opens.map((o) => o.signals), [want]);
    assert.equal(p.err.textContent, "", "the fetch it stopped is no error");
  }
});

test("signals changed while the engine opens: it opens again with them (Codex, PR #718)", async () => {
  env.now = 0;
  env.meta = { duration: 4, fps: 10, loop: false, mode: "pure", width: 100, height: 50, pixel_width: 100, pixel_height: 50 };
  env.fetches.set("one.csv", () => ({ ok: true, status: 200, text: async () => "t,level\n0,1\n" }));
  env.fetches.set("two.csv", () => ({ ok: true, status: 200, text: async () => "t,level\n0,2\n" }));
  env.holds = (d) => d.type === "open";
  try {
    const p = new PsAnimPlayer();
    p.setAttribute("signals", "one.csv");
    const before = env.workers.length;
    p.source = "% a movie";
    await until(() => env.workers.length > before && env.workers.at(-1).held.length === 1, "the open is under way");
    const worker = env.workers.at(-1);
    p.setAttribute("signals", "two.csv");
    await settle();
    env.holds = () => false;
    worker.holds = () => false;
    worker.release();
    await until(() => p.meta && worker.opens.length === 2, "opened again");
    assert.deepEqual(worker.opens.map((o) => o.signals), ["t,level\n0,1\n", "t,level\n0,2\n"]);
  } finally {
    env.holds = undefined;
  }
});

test("the cues from where play starts are taken once, a first frame early or late (Codex, PR #718)", async () => {
  const { SoundOut } = await import("../sound-out.js");
  for (const [first, cueAt] of [[16, 0], [300, 0.32]]) {
    const { p, worker } = await player();
    p.meta = { ...p.meta, fps: 30, cues: [{ t: cueAt, name: "tick", opts: {} }] };
    const out = new SoundOut();
    Object.defineProperty(out, "running", { get: () => true });
    const played = [];
    out.request = () => null;
    out.playCues = (cues) => played.push(...cues.map((c) => c.at));
    p.soundOut = out;
    p.play();
    tickAfter(first);
    await settle();
    tickAfter(16);
    await settle();
    tickAfter(16);
    await settle();
    assert.ok(worker.frames.length >= 3);
    assert.deepEqual(played, [cueAt], `first frame ${first} ms after play`);
    p.pause();
    p.soundOut = null;
  }
});

/** A stand-in for the player's sound out, `state` its context's: the cues
 * played, each `{ at, rate }`. */
async function fakeOut(p) {
  const { SoundOut } = await import("../sound-out.js");
  const out = new SoundOut();
  out.state = "running";
  Object.defineProperty(out, "running", { get: () => out.state === "running" });
  out.start = () => {};
  out.request = () => null;
  out.played = [];
  out.playCues = (cues, { rate }) => out.played.push(...cues.map((c) => ({ at: c.at, rate })));
  p.soundOut = out;
  return out;
}

test("cues passed while the page's sound is held up are not played when it runs again (#722)", async () => {
  // Held up briefly (the schedule would still go on from before it), and
  // for longer than a frame may be late.
  for (const held of [[84, 50], [84, 100, 100]]) {
    const back = (16 + held.reduce((a, b) => a + b, 0) + 100) / 1000;   // when it runs again
    const { p } = await player();
    p.meta = { ...p.meta, fps: 30, cues: [{ t: 0.12, name: "tick", opts: {} }, { t: back + 0.02, name: "tick", opts: {} }] };
    const out = await fakeOut(p);
    const frame = async (ms) => { tickAfter(ms); await settle(); };
    p.play();
    await frame(16);
    out.state = "suspended";
    for (const ms of held) await frame(ms);
    out.state = "running";
    await frame(100);   // 0.12 is past, the other due before the next frame
    assert.deepEqual(out.played.map((c) => c.at), [back + 0.02], `back at ${back} s`);
    p.pause();
    p.soundOut = null;
  }
});

test("a cue at 0 still plays when the page's sound starts a frame or two after play (#722)", async () => {
  const { p } = await player();
  p.meta = { ...p.meta, fps: 30, cues: [{ t: 0, name: "tick", opts: {} }] };
  const out = await fakeOut(p);
  out.state = "suspended";
  p.play();
  for (const state of ["suspended", "suspended", "running", "running"]) {
    out.state = state;
    tickAfter(16);
    await settle();
  }
  assert.deepEqual(out.played.map((c) => c.at), [0]);
  p.pause();
  p.soundOut = null;
});

test("a pause while the page's sound is suspended stops the cues already scheduled (#819)", async () => {
  for (const state of ["running", "suspended"]) {
    const { p } = await player();
    const out = await fakeOut(p);
    let stops = 0;
    out.stop = () => { stops++; out.playing = []; };
    p.play();
    out.playing = [{ when: 0.5, cue: true }];
    out.state = state;
    p.pause();
    assert.equal(stops, 1, state);
    // With nothing scheduled a context that has not begun is left alone.
    out.state = "suspended";
    p.play();
    p.pause();
    assert.equal(stops, 1, `${state}, then none scheduled`);
    p.soundOut = null;
  }
});

test("cues are timed at the soundtrack's rate while it drives the film (#722)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav" });
  p.meta = { ...p.meta, fps: 2, cues: [{ t: 0.4, name: "tick", opts: {} }, { t: 2.4, name: "tick", opts: {} }] };
  const out = await fakeOut(p);
  const a = p.audioElement;
  a.duration = 1;
  a.playbackRate = 2;
  p.play();
  a.currentTime = 0.1;
  tickAfter(16);
  await settle();
  await p.seek(2);   // past the sound's end: the frame clock, at its own rate
  tickAfter(16);
  await settle();
  assert.deepEqual(out.played, [{ at: 0.4, rate: 2 }, { at: 2.4, rate: 1 }]);
  p.pause();
  p.soundOut = null;
}));

test("the next round's cues wait with the film for the soundtrack's end (Codex, PR #731)", () => withFakeAudio(async () => {
  const { p } = await player({ audio: "song.wav", loop: "" });
  p.meta = { ...p.meta, duration: 4, fps: 30, cues: [{ t: 0, name: "tick", opts: {} }, { t: 3.99, name: "tock", opts: {} }] };
  const out = await fakeOut(p);
  const played = [];
  out.playCues = (cues, { position }) => played.push(...cues.map((c) => [c.name, c.at, +position.toFixed(3)]));
  const a = p.audioElement;
  a.duration = 4;
  p.play();
  const at = async (t) => { a.currentTime = t; tickAfter(16); await settle(); };
  await at(0.01);
  await at(3.95);
  await at(3.98);   // the round's end is within this frame's reach
  await at(4);      // the sound is at its end, not told: the film waits
  assert.equal(p.round, 0);
  assert.deepEqual(played, [["tick", 0, 0.01], ["tock", 3.99, 3.95]], "the next round's is not played yet");
  a.end();
  tickAfter(16);
  await settle();
  assert.equal(p.round, 1);
  assert.deepEqual(played.slice(2), [["tick", 4, 4]], "it starts with the round, once");
  await at(0.03);
  assert.equal(played.length, 3);
  // Paused or sought while it waits, the round's cues are not kept.
  await at(3.95);
  await at(3.98);
  await at(4);
  await p.seek(2);
  a.end();
  tickAfter(16);
  await settle();
  assert.deepEqual(played.slice(3), [["tock", 7.99, 7.95]]);
  // The end told between two frames: nothing waits, and it plays as well.
  p.pause();
  await p.seek(3.9);
  played.length = 0;
  p.play();
  await at(3.95);
  await at(3.98);
  a.end();
  tickAfter(30);
  await settle();
  assert.equal(p.round, 2);
  assert.deepEqual(played.map((c) => c.slice(0, 2)), [["tock", 7.99], ["tick", 8]]);
  // The page hidden for a second then: the round's first cue is long past.
  p.pause();
  await p.seek(3.9);
  played.length = 0;
  p.play();
  await at(3.95);
  await at(3.98);
  a.end();
  tickAfter(1000);
  await settle();
  assert.equal(p.round, 3);
  assert.deepEqual(played.map((c) => c.slice(0, 2)), [["tock", 11.99]]);
  p.pause();
  p.soundOut = null;
}));

test("exportVideo takes the player's signals, soundtrack and sound files, and leaves the player as it was (#722)", () => withFakeAudio(async () => {
  const posts = [];
  const Fake = globalThis.Worker;
  const Context = globalThis.OfflineAudioContext;
  const fetchBefore = globalThis.fetch;
  globalThis.Worker = class extends Fake {
    postMessage(d) {
      if (d.type != null) return super.postMessage(d);
      posts.push(d);
      queueMicrotask(() => this.onmessage?.({ data: { ok: true, value: { format: "webm", audio: "opus" } } }));
    }
  };
  // A "file" is its samples, one channel.
  globalThis.OfflineAudioContext = class {
    async decodeAudioData(bytes) {
      const f = new Float32Array(bytes);
      return { numberOfChannels: 1, length: f.length, getChannelData: () => f };
    }
  };
  const file = (...v) => () => ({ ok: true, status: 200, arrayBuffer: async () => new Float32Array(v).buffer });
  env.fetches.set("tune.wav", file(0.5, 0.25));
  env.fetches.set("boop.wav", file(1, 1));
  env.fetches.set("tune.csv", () => ({ ok: true, status: 200, text: async () => "t,level\n0,3\n" }));
  try {
    const { p, worker } = await player({ audio: "tune.wav", signals: "tune.csv", loop: "" });
    p.sounds = { boop: { file: "boop.wav", gain: 0.5 }, gone: "gone.wav", odd: 3 };
    const a = p.audioElement;
    a.duration = 6;
    p.play();
    a.currentTime = 1.5;
    tickAfter(16);
    await settle();
    const was = () => ({ playing: p.playing, time: p.time, round: p.round, sound: a.currentTime, plays: a.plays, paused: a.paused, src: a.src, opens: worker.opens.length, seeks: a.seeks.length });
    const before = was();
    await p.exportVideo({ format: "webm" });
    assert.deepEqual(was(), before);
    p.pause();
    const d = posts.at(-1);
    assert.equal(d.signals, "t,level\n0,3\n");
    assert.deepEqual(d.soundtrack.map((c) => [...c]), [[0.5, 0.25]]);
    assert.deepEqual([...d.sounds.boop], [0.5, 0.5]);
    assert.match(d.sounds.gone.message, /cannot fetch the sound file gone\.wav: 404/);
    assert.ok(!("odd" in d.sounds));

    // What the player is given after the call is another film's (PR #726).
    const later = p.exportVideo();
    p.setAttribute("signals", "other.csv");
    p.sounds = {};
    p.setAttribute("audio", "boop.wav");
    await later;
    assert.equal(posts.at(-1).signals, "t,level\n0,3\n");
    assert.deepEqual([...posts.at(-1).sounds.boop], [0.5, 0.5]);
    assert.deepEqual([...posts.at(-1).soundtrack[0]], [0.5, 0.25]);
    p.setAttribute("audio", "tune.wav");

    // Files still being fetched are waited for; replaced or taken away
    // before they are here, the export says so and does not hang.
    env.fetches.set("https://here.test/stalled.json", () => new Promise(() => {}));
    env.fetches.set("stalled.csv", () => new Promise(() => {}));
    const take = (name) => () => { p._attrs.delete(name); p.attributeChangedCallback(name, "stalled", null); };
    for (const [name, value, replace] of [["sounds", "https://here.test/stalled.json", () => { p.sounds = { boop: "boop.wav" }; }],
      ["sounds", "https://here.test/stalled.json", take("sounds")], ["signals", "stalled.csv", () => p.setAttribute("signals", "tune.csv")]]) {
      p.setAttribute("signals", "tune.csv");
      await settle();
      p.setAttribute(name, value);
      const k = posts.length;
      const waiting = p.exportVideo();
      await settle();
      replace();
      await assert.rejects(waiting, new RegExp(`the player's ${name} changed while the export waited`));
      assert.equal(posts.length, k);
    }

    // Without the movie's sounds their files are not read; the soundtrack stays.
    await p.exportVideo({ sound: false });
    assert.deepEqual(posts.at(-1).sounds, {});
    assert.equal(posts.at(-1).soundtrack.length, 1);

    // A soundtrack or signals that cannot be read: an error, and nothing is rendered.
    const n = posts.length;
    p.setAttribute("audio", "missing.wav");
    await assert.rejects(p.exportVideo(), /cannot fetch the soundtrack missing\.wav: 404; without the player's `audio` attribute/);
    p.setAttribute("audio", "tune.wav");
    p.setAttribute("signals", "missing.csv");
    await assert.rejects(p.exportVideo(), /cannot fetch the signals missing\.csv: 404/);

    // A stop while a file is still being fetched.
    env.fetches.set("slow.wav", () => new Promise(() => {}));
    p.setAttribute("signals", "tune.csv");
    p.setAttribute("audio", "slow.wav");
    const stop = new AbortController();
    const stopped = p.exportVideo({ signal: stop.signal });
    await settle();
    stop.abort(new Error("stopped by the page"));
    await assert.rejects(stopped, /stopped by the page/);
    assert.equal(posts.length, n, "no export was started");

    // A signal that outlives the export keeps no listener of it.
    p.setAttribute("audio", "tune.wav");
    const kept = new AbortController();
    let listening = 0;
    const { addEventListener: add, removeEventListener: remove } = kept.signal;
    kept.signal.addEventListener = function (type, f, o) { listening++; add.call(this, type, f, o); };
    kept.signal.removeEventListener = function (type, f) { listening--; remove.call(this, type, f); };
    globalThis.fetch = ((fetch) => (url) => fetch(url))(globalThis.fetch);   // the stand-in's own listener is not the player's
    await p.exportVideo({ signal: kept.signal });
    assert.equal(listening, 0);
  } finally {
    globalThis.Worker = Fake;
    globalThis.OfflineAudioContext = Context;
    globalThis.fetch = fetchBefore;
  }
}));
