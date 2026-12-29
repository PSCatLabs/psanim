// Smoke test of <psanim-player> in real browsers: the Worker, printed output,
// the time budget, an error's text, the main-thread fallback, `src` with
// autoplay, the wall clock's signals (clock, weektime), and removing and
// re-adding the element; <psanim-widget fill>
// giving its box's shape as Aspect and opening again when it is resized, and
// the visualizer page (web/visualizers.html) doing the same with its stage
// as the window changes (#435; Playwright's browsers only); a widget that
// sounds (#477, #579: Chromium muted, and WebKit with a silent movie, so
// nothing is heard); a click on a region a widget's movie named sending
// psanim-hit (#78; Playwright's browsers only); a widget's name, words and
// announcements for a screen reader (#78; Playwright's browsers, and the
// accessibility tree itself in Chromium); a player whose soundtrack's clock
// drives the film, with a signals CSV and cues (#197; Playwright's browsers
// only, main and worker thread), and goes on to the film's end or round its
// loop in a page that is not seen (#872); a movie exported to MP4 and WebM in
// the page (#7), and one exported from a player with a soundtrack, signals
// and sounds, against the page's own picture (#722), read back with ffprobe
// and ffmpeg (in every run, the --playground-only ones included; it needs
// both on the PATH). And, with --playground,
// the playground page loading each library example (#457). CI's `wasm-smoke`
// job runs the page checks and the playground in Playwright's headless
// Chromium, and the playground alone in its WebKit (#462; not Firefox,
// whose Worker canvas sometimes read back blank there);
// docs/wasm.md says what was last run of the rest, and where.
//
//   scripts/build_wasm.sh
//   node scripts/browser_smoke.mjs chromium webkit         # through Playwright
//   node scripts/browser_smoke.mjs safari                  # the installed Safari
//
//   scripts/build_wasm.sh && scripts/playground_check.py --site out/playground
//   node scripts/browser_smoke.mjs --playground out/playground chromium
//       adds the playground page's checks to the page checks (Playwright's
//       browsers only); --playground-only runs just those
//   --export-expect mp4+aac,webm+opus
//       the export formats (with their sound; a bare mp4 or webm, with or
//       without it) every browser of the run must offer, in this order
//       (exportFormats() lists those that carry the sound first, #696);
//       without it, one not offered is said as NOT VERIFIED
//   --sound-expect
//       every browser of the run has audio: a check that found no running
//       AudioContext, no OfflineAudioContext or no soundtrack playing, and
//       so verified nothing, fails. Without it such a check passes, says
//       NOT VERIFIED, and is counted under the browser's results (#711)
//   --export-colour-off webm
//       formats whose colour this run's browsers are known to change in
//       their encoder (Playwright's WebKit on Linux, VP9): the check says
//       so, KNOWN OFF, and does not fail on it
//
// The checks run inside the page and are posted back to this script, so any
// browser that can open a URL can run them. Names:
//   chromium, firefox, webkit  Playwright's builds (`npx playwright install
//                              chromium firefox webkit`; the `playwright`
//                              package, or PLAYWRIGHT_DIR=<its folder>)
//   safari                     opens the page in the installed Safari with
//                              `open -a Safari` (a tab in your own Safari,
//                              which has to be visible: with the screen
//                              locked or off the tab stays hidden, its
//                              timers and animation frames stop, and the
//                              run fails after 20 s saying so)
//   url                        prints the URL to open by hand, and waits
// With no names it runs chromium, firefox and webkit. A browser that cannot
// start is reported as NOT RUN (SMOKE_DEBUG=1 logs each request); one that starts but sends no report in time
// counts as a failure. Exits 1 if anything failed, 2 if nothing ran.
//
// Each check's start and result are printed as they happen, as lines that
// start "[browser seconds]" (#661), so a run cut off by CI's time limit
// shows which check was running; the summary per browser follows at the end,
// and only it decides the exit status.
import { createServer } from "node:http";
import { mkdtemp, readFile, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";
import { extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".ps": "text/plain",
  ".css": "text/css", ".json": "application/json", ".png": "image/png", ".ico": "image/x-icon" };

// A movie whose frames past 2 s run long. The loop takes about a second on a
// laptop, and its 20 million iterations are under the engine's own step
// limit (50 million; 100 million iterations hit it), so the timeout used
// below (300 ms) is what stops it.
const SLOW = `%!PS
<< /Size [160 90] /Duration 4 /FPS 30 >> animation
(opened) =
/scene {
  now 2 gt { 1 1 20000000 { pop } for } if
  (t=) print now 100 mul round 100 div =
  1 0.8 0.3 setrgbcolor
  now 40 mul 20 add 45 15 0 360 arc fill
} def`;
const BROKEN = `%!PS
<< /Size [160 90] /Duration 2 /FPS 30 >> animation
/scene { (before the error) = nosuchname } def`;
// A movie that lays itself out to the shape it is given (/Aspect), as a visualizer does.
const SHAPED = `%!PS
/Aspect 2 param /shape exch def
<< /Size [shape 90 mul round cvi 90] /Duration 4 /FPS 30 >> animation
/scene { 0.2 0.5 0.9 setrgbcolor 0 0 width height rectfill } def`;
const PRINTS = `%!PS
<< /Size [160 90] /Duration 4 /FPS 30 >> animation
(setup line) =
/scene { (t=) print now 100 mul round 100 div =
  0.2 0.5 0.9 setrgbcolor 0 0 160 90 rectfill 1 1 1 setrgbcolor 20 20 60 40 rectfill } def`;
// A movie that prints the wall clock's signals the player sets (#78): `weektime`
// outside a playlist reads the host's signal.
const CLOCKS = `%!PS
<< /Size [16 9] /Duration 4 /FPS 30 >> animation
/scene { (c=) print /clock signal = (w=) print weektime = } def`;

// The page: it runs every check, then posts { ua, results: [{ name, ok, note }] } to /report.
const page = `<!doctype html><meta charset="utf-8"><title>psanim browser smoke</title>
<body style="margin:0;background:#222;color:#ccc;font:14px sans-serif"><p id="status">running</p>
<script type="module">
import "/web/player.js";
import "/web/widget.js";
const PROGRAMS = ${JSON.stringify({ SLOW, BROKEN, PRINTS, SHAPED, CLOCKS })};
const events = [];
const gaps = { max: 0, last: 0, n: 0, on: false };
const raf = (t) => { if (gaps.on) { if (gaps.last) gaps.max = Math.max(gaps.max, t - gaps.last); gaps.last = t; gaps.n++; } requestAnimationFrame(raf); };
requestAnimationFrame(raf);
const logs = [];
addEventListener("error", (e) => logs.push("error: " + e.message));
addEventListener("unhandledrejection", (e) => logs.push("rejection: " + (e.reason?.message ?? e.reason)));

const make = (attrs, program) => {
  const p = document.createElement("psanim-player");
  for (const [k, v] of Object.entries(attrs)) p.setAttribute(k, v);
  p.style.width = "320px";
  for (const n of ["psanim-load", "psanim-error", "psanim-print"])
    p.addEventListener(n, (e) => events.push({ n, ...JSON.parse(JSON.stringify(e.detail ?? {})) }));
  document.body.append(p);
  if (program != null) p.source = program;
  return p;
};
const until = async (f, ms = 15000) => {
  const end = performance.now() + ms;
  while (performance.now() < end) { if (f()) return true; await new Promise((r) => setTimeout(r, 25)); }
  return false;
};
const fresh = () => { events.length = 0; document.querySelectorAll("psanim-player").forEach((e) => e.remove()); };
const ok = (cond, msg) => { if (!cond) throw new Error(msg); };
// Pixels of the player's canvas that are bright blue (the PRINTS movie's
// background), read back through a 2D canvas.
const lit = (player) => {
  const c = document.createElement("canvas");
  c.width = player.canvas.width; c.height = player.canvas.height;
  const g = c.getContext("2d");
  g.drawImage(player.canvas, 0, 0);
  const d = g.getImageData(0, 0, c.width, c.height).data;
  let n = 0;
  for (let i = 0; i < d.length; i += 4) if (d[i + 2] > 150) n++;
  return [n, c.width * c.height];
};

// Whether this browser gives the page the pixels of a canvas a Worker drew
// on: a control with no psanim in it. (WebKit does not: such a canvas reads
// back transparent, and it is blank in Playwright's screenshots too.)
const report = (results) => fetch("/report", { method: "POST", body: JSON.stringify({ run: new URLSearchParams(location.search).get("run"), ua: navigator.userAgent, results }) });

// A tab in the background has its animation frames and timers throttled or
// stopped, which would make every check below meaningless.
if (!(await until(() => document.visibilityState === "visible", 20000))) {
  await report([{ name: "the page is visible", ok: false, note: "the tab stayed in the background for 20 s (bring the browser to the front, and keep the screen awake)" }]);
  throw new Error("hidden");
}

const readable = await (async () => {
  const src = "onmessage = (e) => { const g = e.data.getContext('2d'); g.fillStyle = '#f00'; g.fillRect(0, 0, 4, 4); postMessage(1); }";
  const w = new Worker(URL.createObjectURL(new Blob([src], { type: "text/javascript" })));
  const c = document.createElement("canvas");
  c.width = c.height = 4;
  document.body.append(c);   // a canvas gets its Worker's frames only while it is in the page
  const off = c.transferControlToOffscreen();
  const done = new Promise((r) => { w.onmessage = r; });
  w.postMessage(off, [off]);
  await done;
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  w.terminate();
  const g = Object.assign(document.createElement("canvas"), { width: 4, height: 4 }).getContext("2d");
  g.drawImage(c, 0, 0);
  const seen = g.getImageData(0, 0, 4, 4).data[0] === 255;
  c.remove();
  return seen;
})();

const results = [];
// Each check's start and result, to the script as they happen (#661); a post that fails changes no check.
const progress = (body) => fetch("/progress", { method: "POST", body: JSON.stringify({ run: new URLSearchParams(location.search).get("run"), ...body }) }).catch(() => {});
const check = async (name, fn) => {
  await progress({ start: name });
  try { results.push({ name, ok: true, note: (await fn()) ?? "" }); }
  catch (e) { results.push({ name, ok: false, note: String(e?.message ?? e).split("\\n")[0] }); }
  await progress({ result: results.at(-1) });
};

await check("the engine runs in a Worker and the frame is drawn", async () => {
  fresh();
  const pl = make({ thread: "worker" }, PROGRAMS.PRINTS);
  ok(await until(() => events.some((e) => e.n === "psanim-load")), "no psanim-load");
  ok(pl.thread === "worker", "thread is " + pl.thread);
  ok((await pl.seek(1.5)) === true, "seek did not draw");
  // Chromium reads them back (it is CI's gate, #462): there an unreadable canvas is a failure.
  ok(readable || new URLSearchParams(location.search).get("browser") !== "chromium", "the page reads no pixels of a Worker's canvas");
  if (!readable) return "frame reported drawn; pixels NOT VERIFIED (this browser gives the page no pixels of a Worker's canvas)";
  const [n, all] = lit(pl);
  ok(n > all / 2, "the canvas looks empty (" + n + " of " + all + " pixels bright)");
  return n + " of " + all + " pixels bright";
});

await check("printed output arrives as psanim-print (setup once, then frames)", async () => {
  const ev = events.filter((e) => e.n === "psanim-print");
  ok(ev.length >= 2, "only " + ev.length + " print events");
  const setups = ev.filter((e) => e.phase === "setup");
  ok(setups.length === 1 && setups[0] === ev[0], "setup text did not arrive exactly once, first (" + setups.length + " setup events)");
  ok(setups[0].text === "setup line\\n", "the setup print is " + JSON.stringify(setups[0].text));
  ok(ev.some((e) => e.phase === "frame" && e.text.includes("t=1.5")), "no frame print for t=1.5");
  return ev.length + " events";
});

await check("a PostScript error carries its text and what was printed", async () => {
  fresh();
  const pl = make({ thread: "worker" }, PROGRAMS.BROKEN);
  ok(await until(() => events.some((e) => e.n === "psanim-error")), "no psanim-error");
  const e = events.find((e) => e.n === "psanim-error");
  ok(JSON.stringify(e).includes("nosuchname"), "the error does not name the word");
  ok(JSON.stringify(e).includes("before the error"), "the error has no printed text");
  ok(pl.shadowRoot.querySelector(".err").textContent.length > 0, "the error panel is empty");
});

await check("a slow frame is stopped at the timeout; the page stays smooth; a seek recovers", async () => {
  fresh();
  const pl = make({ thread: "worker", timeout: "300" }, PROGRAMS.SLOW);
  ok(await until(() => events.some((e) => e.n === "psanim-load")), "no psanim-load");
  gaps.max = 0; gaps.last = 0; gaps.n = 0; gaps.on = true;
  const t0 = performance.now();
  const drew = await pl.seek(2.5);
  const took = performance.now() - t0;
  gaps.on = false;
  ok(drew === false, "the slow frame reported that it drew");
  ok(took >= 250 && took < 3000, "the slow frame was stopped after " + Math.round(took) + " ms, not near 300");
  const e = events.find((e) => e.n === "psanim-error");
  ok(e && /took longer than 300 ms/.test(e.message ?? ""), "no timeout error: " + JSON.stringify(e));
  ok(pl.thread === null, "the Worker was not dropped");
  ok(gaps.n >= 5, "only " + gaps.n + " animation frames ran while the slow frame was stopped (is the tab hidden?)");
  ok(gaps.max < 400, "the page's animation frames stalled for " + Math.round(gaps.max) + " ms");
  ok((await pl.seek(0.5)) === true, "a seek after the timeout did not draw");
  ok(pl.thread === "worker", "no new Worker after the seek");
  return "stopped after " + Math.round(took) + " ms; longest animation-frame gap " + Math.round(gaps.max) + " ms";
});

await check("the main-thread fallback draws", async () => {
  fresh();
  const pl = make({ thread: "main" }, PROGRAMS.PRINTS);
  ok(await until(() => events.some((e) => e.n === "psanim-load")), "no psanim-load");
  ok(pl.thread === "main", "thread is " + pl.thread);
  ok((await pl.seek(1)) === true, "seek did not draw");
  const [n, all] = lit(pl);
  ok(n > all / 2, "the canvas looks empty");
});

await check("src and autoplay: the clock runs and frames print", async () => {
  fresh();
  const pl = make({ src: "/prints.ps", autoplay: "", loop: "" });
  ok(await until(() => pl.time > 0.3 && events.filter((e) => e.n === "psanim-print").length > 3), "the clock did not run");
  ok(pl.playing, "not playing");
  pl.pause();
});

await check("the player sets clock and weektime from the page's wall clock (#78, #611)", async () => {
  fresh();
  const pl = make({ thread: "worker" }, PROGRAMS.CLOCKS);
  ok(await until(() => pl.meta), "did not open");
  // The page's wall clock frozen for the seek (Sunday 23:59:59.5 local, the
  // last moment of psanim's week), so the check cannot straddle midnight or
  // a daylight-saving change; Date.now and the waits stay real.
  const Real = Date;
  const fixed = new Real(2026, 11, 13, 23, 59, 59, 500).getTime();
  globalThis.Date = class extends Real {
    constructor(...a) { if (a.length === 0) super(fixed); else super(...a); }
  };
  let drew;
  try { drew = await pl.seek(1); } finally { globalThis.Date = Real; }
  ok(drew === true, "seek did not draw");
  const ev = events.filter((e) => e.n === "psanim-print" && e.phase === "frame").at(-1);
  const m = /c=([0-9.]+)\\s+w=([0-9.]+)/.exec(ev?.text ?? "");
  ok(m, "the frame printed " + JSON.stringify(ev?.text));
  const [c, w] = [Number(m[1]), Number(m[2])];
  ok(Math.abs(c - 86399.5) < 0.01, "clock " + c + ", frozen at 86399.5");
  ok(Math.abs(w - (6 * 86400 + 86399.5)) < 0.01, "weektime " + w + ", frozen at " + (6 * 86400 + 86399.5));
  return "clock " + c + ", weektime " + w;
});

await check("removing a player stops its Worker; putting it back reopens", async () => {
  fresh();
  const pl = make({ thread: "worker" }, PROGRAMS.PRINTS);
  ok(await until(() => pl.meta), "did not open");
  pl.remove();
  ok(pl.thread === null, "the Worker is still held after removal");
  document.body.append(pl);
  ok(await until(() => pl.thread === "worker"), "did not reopen");
  ok((await pl.seek(1)) === true, "no frame after reopening");
});

// A <psanim-widget fill> in a box of the page's: the box's element, the widget, and its loads.
const filling = (width, height, program) => {
  const box = document.createElement("div");
  box.style.cssText = "position: relative; width: " + width + "px; height: " + height + "px";
  document.body.append(box);
  const w = document.createElement("psanim-widget");
  w.setAttribute("fill", "");
  const seen = { loads: 0 };
  w.addEventListener("psanim-load", () => seen.loads++);
  box.append(w);
  w.source = program;
  return { box, w, seen };
};
const pause = (ms) => new Promise((r) => setTimeout(r, ms));

await check("a fill widget gives a movie its box's shape as Aspect, and opens it once more when the box is resized (#435)", async () => {
  const { box, w, seen } = filling(400, 100, PROGRAMS.SHAPED);
  try {
    ok(await until(() => w.meta), "did not open");
    ok(w.aspect === 4 && w.meta.width === 360, "opened at Aspect " + w.aspect + ", " + w.meta.width + " units wide, not 4 and 360");
    const r = w.canvas.getBoundingClientRect(), b = box.getBoundingClientRect();
    ok(Math.abs(r.width - b.width) <= 1 && Math.abs(r.height - b.height) <= 1, "the picture is " + r.width + " by " + r.height + ", not the box's " + b.width + " by " + b.height);
    box.style.width = "300px";
    ok(await until(() => seen.loads >= 2 && w.meta.width === 270, 5000), "not opened again at Aspect 3 (" + seen.loads + " loads, " + w.meta.width + " units wide)");
    await pause(700);
    ok(seen.loads === 2, seen.loads + " loads for one resize, not 2");
    ok(w.aspect === 3, "Aspect " + w.aspect + ", not 3");
    return "360 by 90 units at Aspect 4; 270 by 90 at Aspect 3 after the resize, in 2 loads";
  } finally { box.remove(); }
});

await check("a fill widget does not open a movie that takes no Aspect again for a new shape; it is centred (#435)", async () => {
  const { box, w, seen } = filling(400, 90, PROGRAMS.PRINTS);
  try {
    ok(await until(() => w.meta), "did not open");
    ok(w.takesAspect === false && w.aspect === null, "takesAspect " + w.takesAspect + ", Aspect " + w.aspect);
    box.style.width = "600px";
    await pause(800);
    ok(seen.loads === 1, seen.loads + " loads, not 1");
    const r = w.canvas.getBoundingClientRect(), b = box.getBoundingClientRect();
    ok(Math.abs(r.left - b.left - 220) <= 1 && Math.abs(r.width - 160) <= 1, "the picture is at " + (r.left - b.left) + ", " + r.width + " wide, not centred at 220, 160 wide");
    return "1 load; the 160 by 90 picture centred in the 600 by 90 box";
  } finally { box.remove(); }
});

// Sound out (#477), rendered by an OfflineAudioContext, so nothing is heard:
// a frame's sounds start one frame after the picture less their age, to the
// sample, at their pan; a catch-up sound and a stale one are not played.
await check("a widget's sounds start at their times, to the sample, at their pan (#477)", async () => {
  if (typeof OfflineAudioContext !== "function") return "NOT VERIFIED: no OfflineAudioContext";
  const { SoundOut } = await import("/web/sound-out.js");
  const { voiceKey } = await import("/web/widget-core.js");
  const rate = 48000;
  const ctx = new OfflineAudioContext(2, rate / 2, rate);
  const out = new SoundOut({ context: ctx, warn: () => {} });
  await out.start();
  ok(out.running, "an offline context counts as running");
  const impulse = new Float32Array(64); impulse[0] = 1;
  out.addVoices({ epoch: 1, rate, list: [[voiceKey("tick", {}), impulse]] });
  const D = 1 / 30, frameTime = 2, shown = 0.1;
  const sounds = [
    { t: frameTime - D, name: "tick", opts: { Pan: -1 }, catchup: false },    // with the picture, left
    { t: frameTime - D / 2, name: "tick", opts: {}, catchup: true },          // a replay: not played
    { t: frameTime - D / 2, name: "tick", opts: {}, catchup: false },         // half a frame later, centre
    { t: frameTime, name: "tick", opts: { Pan: 1 }, catchup: false },         // a frame later, right
    { t: frameTime - 0.3, name: "tick", opts: {}, catchup: false },           // stale: dropped
  ];
  const r = out.play(sounds, { frameTime, interval: D, shown });
  ok(r.played === 3 && r.dropped === 1, "played " + r.played + ", dropped " + r.dropped);
  const buf = await ctx.startRendering();
  const L = buf.getChannelData(0), R = buf.getChannelData(1);
  const hits = [];
  for (let i = 0; i < L.length; i++) if (Math.abs(L[i]) + Math.abs(R[i]) > 1e-3) hits.push([i, L[i], R[i]]);
  const want = [shown, shown + D / 2, shown + D].map((x) => Math.round(x * rate));
  ok(hits.length === 3, "onsets at " + hits.map((h) => h[0]).join(", ") + ", not " + want.join(", "));
  for (let k = 0; k < 3; k++) ok(Math.abs(hits[k][0] - want[k]) <= 1, "onset " + k + " at sample " + hits[k][0] + ", not " + want[k]);
  const g = 0.6; // the widget's mix gain
  ok(Math.abs(hits[0][1] - g) < 1e-3 && Math.abs(hits[0][2]) < 1e-3, "the first is left: " + hits[0].slice(1));
  ok(Math.abs(hits[1][1] - hits[1][2]) < 1e-3 && Math.abs(hits[1][1] - g * Math.SQRT1_2) < 1e-3, "the second is centred: " + hits[1].slice(1));
  ok(Math.abs(hits[2][1]) < 1e-3 && Math.abs(hits[2][2] - g) < 1e-3, "the third is right: " + hits[2].slice(1));
  return "onsets at samples " + hits.map((h) => h[0]).join(", ") + " (" + want.join(", ") + " wanted), left, centre, right";
});

// /Cues (#194), rendered by an OfflineAudioContext (nothing is heard): a
// 0.25 s loop with a cue at 0.1 s, drawn at 30 frames a second from context
// time 0.05: each round's cue starts at its own time, to the sample.
await check("a movie's cues start at their own times, again each loop, to the sample (#194)", async () => {
  if (typeof OfflineAudioContext !== "function") return "NOT VERIFIED: no OfflineAudioContext";
  const { SoundOut } = await import("/web/sound-out.js");
  const { voiceKey } = await import("/web/widget-core.js");
  const rate = 48000;
  const ctx = new OfflineAudioContext(2, rate, rate);
  const out = new SoundOut({ context: ctx, warn: () => {} });
  await out.start();
  const impulse = new Float32Array(64); impulse[0] = 1;
  out.addVoices({ epoch: 1, rate, list: [[voiceKey("tick", {}), impulse]] });
  const cues = [{ t: 0.1, name: "tick", opts: {} }];
  const D = 1 / 30, start = 0.05;
  for (let i = 0; i < 27; i++) {
    const u = i * D;   // the loop's unwrapped time, shown at start + u
    const taken = out.takeCues(cues, 0.25, u, D, true);
    if (taken) out.playCues(taken, { position: u, shown: start + u });
  }
  const buf = await ctx.startRendering();
  const L = buf.getChannelData(0);
  const hits = [];
  for (let i = 0; i < L.length; i++) if (Math.abs(L[i]) > 1e-3) hits.push(i);
  const want = [0.1, 0.35, 0.6, 0.85].map((t) => Math.round((start + t) * rate));
  ok(hits.length === want.length, "onsets at " + hits.join(", ") + ", not " + want.join(", "));
  for (let k = 0; k < want.length; k++) ok(Math.abs(hits[k] - want[k]) <= 1, "onset " + k + " at sample " + hits[k] + ", not " + want[k]);
  return "onsets at samples " + hits.join(", ") + " (" + want.join(", ") + " wanted)";
});

// #637: a voice that gives way at 32, and stop, fade out over 10 ms rather
// than cut, rendered by an OfflineAudioContext (nothing is heard): a 440 Hz
// sine never steps by more than its own slope, and is exact 0 after.
await check("a voice that gives way and stop fade out, never cut (#637)", async () => {
  if (typeof OfflineAudioContext !== "function") return "NOT VERIFIED: no OfflineAudioContext";
  const { SoundOut, MAX_VOICES, FADE, VOLUME } = await import("/web/sound-out.js");
  const { voiceKey } = await import("/web/widget-core.js");
  const rate = 48000, at = 0.1;
  const sine = new Float32Array(rate);
  for (let i = 0; i < rate; i++) sine[i] = 0.5 * Math.sin(2 * Math.PI * 440 * i / rate);
  const D = 1 / 30;
  const sound = (name, pan) => ({ t: 1 - D, name, opts: pan == null ? {} : { Pan: pan }, catchup: false });
  async function run(act) {
    const ctx = new OfflineAudioContext(2, rate * 0.3, rate);
    const out = new SoundOut({ context: ctx, warn: () => {} });
    await out.start();
    out.addVoices({ epoch: 1, rate, list: [[voiceKey("sine", {}), sine], [voiceKey("zero", {}), new Float32Array(rate)]] });
    // The sine first, so it is the first to give way; 31 silent voices besides.
    out.play([sound("sine", -1), ...Array.from({ length: MAX_VOICES - 1 }, () => sound("zero", -1))], { frameTime: 1, interval: D, shown: 0 });
    let when = null;
    // The fades start at the first time not rendered yet: shownTime().
    ctx.suspend(at).then(() => { when = out.shownTime(); act(out, ctx); ctx.resume(); });
    const L = (await ctx.startRendering()).getChannelData(0);
    const cut = Math.round(when * rate);
    let step = 0;
    for (let i = 1; i < L.length; i++) step = Math.max(step, Math.abs(L[i] - L[i - 1]));
    let after = 0;
    for (let i = cut + Math.ceil(FADE * rate) + 1; i < L.length; i++) after = Math.max(after, Math.abs(L[i]));
    return { step, after, before: Math.abs(L[cut - 1]) };
  }
  const slope = VOLUME * 0.5 * 2 * Math.PI * 440 / rate;    // the sine's own largest step
  const steal = await run((out, ctx) => out.play([sound("zero", -1)], { frameTime: 1, interval: D, shown: ctx.currentTime }));
  const stop = await run((out) => out.stop());
  for (const [name, r] of [["gave way", steal], ["stop", stop]]) {
    ok(r.before > 0.05, name + ": the sine was sounding when it went (" + r.before + ")");
    ok(r.step < 1.2 * slope, name + ": a step of " + r.step.toFixed(4) + ", over the sine's own " + slope.toFixed(4));
    ok(r.after === 0, name + ": " + r.after + " after the fade, not 0");
  }
  return "largest step " + steal.step.toFixed(4) + " (gave way), " + stop.step.toFixed(4) + " (stop), the sine's own " + slope.toFixed(4) + "; exact 0 after";
});

await check("no uncaught errors in the page", async () => { ok(logs.length === 0, logs.join(" | ")); });

fresh();
document.getElementById("status").textContent = results.every((r) => r.ok) ? "all passed" : "FAILED";
document.body.append(Object.assign(document.createElement("pre"), { textContent: results.map((r) => (r.ok ? "ok   " : "FAIL ") + r.name + (r.note ? ": " + r.note : "")).join("\\n") }));
await report(results);
</script></body>`;

// Progress (#661): each check's start and result as it happens, on stdout,
// each line written out before the run goes on, so a run that is killed
// part way shows which check was running.
const t0 = Date.now();
let who = "";
const shown = new WeakSet();
const say = (line) => new Promise((r) => process.stdout.write(line + "\n", r));
// A reader that has closed (`| head -1`) stops none of the run, as it does not stop console.log.
process.stdout.on("error", () => {});
const stamp = () => `[${who} ${((Date.now() - t0) / 1000).toFixed(1)}s]`;
const started = (name) => say(`${stamp()} start ${name}`);
/** Whether check `c` verified nothing at all (its note starts so; a part not
 * verified is said later in the note). With --sound-expect that is a failure:
 * each such check is one of sound, in a browser that has none (#711). */
const unverified = (c) => /^NOT VERIFIED:/.test(c.note ?? "");
const judge = (c) => {
  if (soundExpect && c.ok && unverified(c)) {
    c.ok = false;
    c.note += "; --sound-expect says this browser has audio";
  }
};
const finished = (c) => {
  judge(c);
  shown.add(c);
  return say(`${stamp()} ${c.ok ? "ok  " : "FAIL"} ${c.name}${c.note ? `: ${c.note}` : ""}`);
};
/** A check list whose push prints each result as it is pushed. */
function reporting(items = []) {
  const out = [];
  out.push = (...cs) => { for (const c of cs) finished(c); return Array.prototype.push.apply(out, cs); };
  out.push(...items);
  return out;
}
/** Runs a group of checks, `fn`, saying `label` as it starts; the results its list did not print already are printed when it returns. */
async function group(label, fn) {
  await started(label);
  const rs = await fn();
  for (const c of rs) if (!shown.has(c)) await finished(c);
  return rs;
}

// One run at a time: a report is taken only if it carries the current run's id,
// so a tab that reports late cannot stand in for the next browser.
let runId = 0;
let onReport = () => {};
function serve() {
  const server = createServer(async (req, res) => {
    const url = new URL(req.url, "http://x");
    if (process.env.SMOKE_DEBUG) console.log("  request", req.method, req.url);
    if (url.pathname === "/test.html") {
      res.writeHead(200, { "content-type": "text/html" });
      return res.end(page);
    }
    if (url.pathname === "/export.html") {
      res.writeHead(200, { "content-type": "text/html" });
      return res.end(EXPORT_PAGE);
    }
    if (url.pathname === "/prints.ps") {
      res.writeHead(200, { "content-type": "text/plain" });
      return res.end(PRINTS);
    }
    if (url.pathname === "/progress" && req.method === "POST") {
      // A post the page dropped part way (it closed) is passed over: progress never stops the run.
      let r = null;
      try {
        let body = "";
        for await (const chunk of req) body += chunk;
        r = JSON.parse(body);
      } catch {
        if (req.destroyed || req.aborted) return;
      }
      if (r && String(r.run) === String(runId)) {
        if (typeof r.start === "string") await started(r.start);
        else if (r.result && typeof r.result.name === "string") await finished(r.result);
      }
      res.writeHead(204);
      return res.end();
    }
    if (url.pathname === "/report" && req.method === "POST") {
      let body = "";
      for await (const chunk of req) body += chunk;
      res.writeHead(204);
      res.end();
      const r = JSON.parse(body);
      return String(r.run) === String(runId) ? onReport(r) : undefined;
    }
    // The visualizer page as the site serves it (scripts/build_site.py), with two of them:
    // /viz/ is web/, and its visualizers/ the programs of widgets/visualizers/.
    if (url.pathname === "/viz/visualizers/index.json") {
      res.writeHead(200, { "content-type": "application/json" });
      return res.end(JSON.stringify(VIZ_NAMES));
    }
    const viz = url.pathname.startsWith("/viz/") ? url.pathname.slice("/viz/".length) : null;
    const vizProgram = viz && /^visualizers\/([a-z]+\.ps)$/.exec(viz);
    // The playground page and what it loads (scripts/playground_check.py --site DIR).
    const inSite = playground && url.pathname.startsWith("/site/");
    const base = vizProgram ? join(root, "widgets", "visualizers") : viz != null ? join(root, "web") : inSite ? playground : join(root, "web");
    const path = vizProgram ? normalize(join(base, vizProgram[1])) : viz != null ? normalize(join(base, viz))
      : inSite ? normalize(join(playground, url.pathname.slice("/site/".length))) : normalize(join(root, url.pathname));
    if (!path.startsWith(join(base) + sep)) {
      res.writeHead(404);
      return res.end();
    }
    try {
      const body = await readFile(path);
      res.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream" });
      res.end(body);
    } catch {
      res.writeHead(404);
      res.end();
    }
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

/** The page's report, or an error if none arrives within `ms`. */
function reported(ms) {
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error(`no report within ${ms / 1000} s`)), ms);
    onReport = (r) => { clearTimeout(timer); resolve(r); };
  });
}

/**
 * The playground page (scripts/playground_check.py --site DIR) in this browser, once per library
 * example: opened at /playground.html#<title>, which loads it as a visitor's link would. Each
 * must load in the engine (the wasm, in a Worker), draw a frame half way through that is not
 * one colour, and leave no error in the page, its console or its requests. The state is polled,
 * not waited for as events, because the page's own script has run before this one can listen.
 * Playwright's WebKit often gives the page no pixels of a Worker's canvas (docs/wasm.md): there,
 * and only there, a frame with no ink is "NOT VERIFIED" when a probe finds those pixels unreadable.
 */
async function playgroundChecks(browser, url, name) {
  const titles = JSON.parse(await readFile(join(playground, "library-examples.json"), "utf8"));
  const out = reporting([{ name: "the playground lists library examples", ok: titles.length > 0, note: `${titles.length} of them` }]);
  for (const title of titles) {
    await started(`playground loads: ${title}`);
    const problems = [];
    const page = await browser.newPage({ viewport: { width: 1000, height: 800 } });
    page.on("pageerror", (e) => problems.push("page error: " + e.message));
    page.on("console", (m) => { if (m.type() === "error") problems.push("console: " + m.text()); });
    page.on("response", (r) => { if (r.status() >= 400) problems.push(`${r.status()} for ${r.url()}`); });
    page.on("requestfailed", (r) => problems.push(`request failed: ${r.url()}`));
    let note = "";
    try {
      await page.goto(`${url}/site/playground.html#${encodeURIComponent(title)}`);
      note = await page.evaluate(async ([title, mayBeUnreadable]) => {
        const player = document.getElementById("player");
        const src = document.getElementById("src");
        const until = async (f, ms) => {
          const end = performance.now() + ms;
          while (performance.now() < end) { if (f()) return true; await new Promise((r) => setTimeout(r, 50)); }
          return false;
        };
        const ok = (cond, msg) => { if (!cond) throw new Error(msg); };
        const select = document.getElementById("ex");
        ok(select.value === title, `the example picked is ${JSON.stringify(select.value)}`);
        ok(src.value.startsWith("%!PS") && src.value.length > 200, "the editor does not hold the example's program");
        const err = () => player.shadowRoot.querySelector(".err")?.textContent ?? "";
        ok(await until(() => player.meta || err(), 30000), "the movie did not open in 30 s");
        ok(!err(), "the engine reported: " + err().slice(0, 300));
        const m = player.meta;
        ok(m.duration > 0, "no duration");
        ok(player.thread === "worker", `the movie runs on thread ${player.thread}, not in a Worker`);
        player.pause();   // the page autoplays; a playing clock would draw other times over the one asked for
        const t = m.duration * 0.5;
        ok((await player.seek(t)) === true, `no frame drawn at ${t} s: ${err().slice(0, 300)}`);
        // A Worker's canvas shows its frame in the page a frame or more later, longer on a slow
        // machine: read it back until it has ink, for a few seconds.
        const readInk = () => {
          const c = document.createElement("canvas");
          c.width = player.canvas.width; c.height = player.canvas.height;
          const g = c.getContext("2d");
          g.drawImage(player.canvas, 0, 0);
          const d = g.getImageData(0, 0, c.width, c.height).data;
          let n = 0;
          for (let i = 4; i < d.length; i += 4) if (d[i] !== d[0] || d[i + 1] !== d[1] || d[i + 2] !== d[2]) n++;
          return [n, c.width * c.height];
        };
        let [ink, all] = readInk();
        const end = performance.now() + 5000;
        while (ink <= 50 && performance.now() < end) {
          await new Promise((r) => requestAnimationFrame(r));
          [ink, all] = readInk();
        }
        if (ink <= 50 && mayBeUnreadable) {
          // The page checks' probe: a Worker fills a 4x4 canvas red; is it red in the page?
          const code = "onmessage = (e) => { const g = e.data.getContext('2d'); g.fillStyle = '#f00'; g.fillRect(0, 0, 4, 4); postMessage(1); }";
          const w = new Worker(URL.createObjectURL(new Blob([code], { type: "text/javascript" })));
          const c = document.createElement("canvas");
          c.width = c.height = 4;
          document.body.append(c);
          const off = c.transferControlToOffscreen();
          const done = new Promise((r, no) => { w.onmessage = r; w.onerror = () => no(new Error("the probe Worker failed")); });
          w.postMessage(off, [off]);
          ok(await Promise.race([done, new Promise((r) => setTimeout(() => r(false), 5000))]), "the probe Worker did not answer in 5 s");
          await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
          w.terminate();
          const g = Object.assign(document.createElement("canvas"), { width: 4, height: 4 }).getContext("2d");
          g.drawImage(c, 0, 0);
          const readable = g.getImageData(0, 0, 4, 4).data[0] === 255;
          c.remove();
          if (!readable) {
            ok(!err(), "the engine reported: " + err().slice(0, 300));
            return `${m.width}x${m.height}, ${m.duration} s; frame at ${t} s reported drawn; pixels NOT VERIFIED ` +
              "(this browser gives the page no pixels of a Worker's canvas)";
          }
        }
        ok(ink > 50, `the frame at ${t} s is one colour (${ink} pixels differ from the first)`);
        ok(!err(), "the engine reported: " + err().slice(0, 300));
        return `${m.width}x${m.height}, ${m.duration} s; ${ink} of ${all} pixels inked after a seek to ${t} s`;
      }, [title, name === "webkit"]);
    } catch (e) {
      problems.unshift(String(e?.message ?? e).split("\n")[0]);
    }
    await page.close();
    out.push({ name: `playground loads: ${title}`, ok: problems.length === 0, note: problems.length ? problems.join(" | ") : note });
  }
  return out;
}

const VIZ_NAMES = ["tunnel", "goniometer"];

/**
 * The visualizer page (web/visualizers.html, served as the site does) in this browser (#435): its
 * stage is 2:1 unless the window is too short for that, and the widget fills it (`fill`). In a
 * short window the tunnel (it takes /Aspect) is given the stage's shape and fills it; in a tall
 * one the stage is 2:1 and it is given none; the goniometer (it does not take /Aspect) keeps its
 * 2:1, centred, and is not opened again when the window changes shape.
 */
async function vizPageChecks(browser, url) {
  const problems = [];
  const page = await browser.newPage({ viewport: { width: 1000, height: 500 } });
  page.on("pageerror", (e) => problems.push("page error: " + e.message));
  page.on("console", (m) => { if (m.type() === "error") problems.push("console: " + m.text()); });
  page.on("response", (r) => { if (r.status() >= 400) problems.push(`${r.status()} for ${r.url()}`); });
  const state = () => page.evaluate(() => {
    const w = window.viz?.widget, stage = document.getElementById("stage");
    if (!w?.meta) return null;
    const c = w.canvas.getBoundingClientRect(), s = stage.getBoundingClientRect();
    return { ...window.viz.state(), stage: [s.width, s.height], pic: [c.left - s.left, c.top - s.top, c.width, c.height],
             loads: window.vizLoads, opening: !!(w.fetching || w.opening) };
  });
  // Until `want(state)` holds and the widget is not opening, for up to `ms`.
  const settled = async (want, ms = 30000) => {
    const end = Date.now() + ms;
    let s = null;
    while (Date.now() < end) {
      s = await state();
      if (s && !s.opening && want(s)) return s;
      await new Promise((r) => setTimeout(r, 100));
    }
    throw new Error("not settled: " + JSON.stringify(s));
  };
  const near = (a, b) => Math.abs(a - b) <= 1.5;
  let note = "";
  try {
    await page.addInitScript(() => {
      window.vizLoads = 0;
      addEventListener("psanim-load", () => window.vizLoads++, true);
    });
    await page.goto(`${url}/viz/visualizers.html#tunnel`);
    const notes = [];
    // A short window: the stage is wider than 2:1, and the tunnel is laid out to it.
    let s = await settled((s) => s.name === "tunnel" && s.aspect != null);
    await new Promise((r) => setTimeout(r, 800));   // and stays: no more opens on their way
    s = await settled(() => true);
    const firstLoads = s.loads;
    const shape = s.stage[0] / s.stage[1];
    if (!(shape > 2.05)) throw new Error(`the stage is ${s.stage.join(" by ")}: not wider than 2:1 in a 1000 by 500 window`);
    if (Math.abs(s.aspect - shape) > 1e-3) throw new Error(`Aspect ${s.aspect}, not the stage's ${shape.toFixed(6)}`);
    if (!near(s.pic[2], s.stage[0]) || !near(s.pic[3], s.stage[1])) throw new Error(`the tunnel's picture is ${s.pic.join(", ")}, not the stage's ${s.stage.join(" by ")}`);
    notes.push(`tunnel in 1000x500: stage ${s.stage.map(Math.round).join("x")}, Aspect ${s.aspect}, ${s.units.join("x")} units, filled`);
    // A tall window: the stage is 2:1, the tunnel's own shape, so it is given none.
    await page.setViewportSize({ width: 1000, height: 900 });
    s = await settled((s) => s.aspect == null && s.units[0] === 360);
    await new Promise((r) => setTimeout(r, 800));
    s = await settled(() => true);
    if (s.loads - firstLoads > 2) throw new Error(`the tunnel was opened ${s.loads - firstLoads} times for one change of the window, not at most 2`);
    if (!near(s.pic[2], s.stage[0]) || !near(s.pic[3], s.stage[1])) throw new Error(`the tunnel's picture is ${s.pic.join(", ")}, not the 2:1 stage's ${s.stage.join(" by ")}`);
    notes.push(`in 1000x900: stage ${s.stage.map(Math.round).join("x")}, no Aspect, 360x180 units, ${s.loads - firstLoads} load(s) for the change`);
    // The goniometer in a short window: its own 2:1, centred, and not opened again for a new shape.
    await page.setViewportSize({ width: 1000, height: 500 });
    await page.selectOption("#pick", "goniometer");
    s = await settled((s) => s.name === "goniometer" && s.takesAspect === false);
    await new Promise((r) => setTimeout(r, 800));
    s = await settled(() => true);
    if (s.aspect != null || s.units.join() !== "360,180") throw new Error(`the goniometer is ${s.units.join("x")} units at Aspect ${s.aspect}`);
    if (!near(s.pic[0], (s.stage[0] - s.pic[2]) / 2) || !near(s.pic[2], s.pic[3] * 2)) throw new Error(`the goniometer's picture is ${s.pic.join(", ")} in ${s.stage.join(" by ")}: not 2:1, centred`);
    const before = s.loads;
    await page.setViewportSize({ width: 900, height: 500 });
    await new Promise((r) => setTimeout(r, 1000));
    s = await settled(() => true);
    if (s.loads !== before) throw new Error(`the goniometer was opened ${s.loads - before} more times when the window changed shape`);
    notes.push(`goniometer: 360x180 units, centred, not opened again for a new shape`);
    note = notes.join("; ");
  } catch (e) {
    problems.unshift(String(e?.message ?? e).split("\n")[0]);
  }
  await page.close();
  return [{ name: "the visualizer page gives the tunnel its stage's shape and keeps the goniometer's (#435)", ok: problems.length === 0,
            note: problems.length ? problems.join(" | ") : note }];
}

/** Wait (in Node, not the page) for one more of the page's console reports
 * than `count()` gives now, up to 2 s: the state judged before a click is
 * then one the page reported after whatever ran before (#649). */
async function nextReport(count) {
  const n = count();
  for (let i = 0; i < 40 && count() === n; i++) await new Promise((r) => setTimeout(r, 50));
}

/**
 * Poll the widget's sound counts after a click until `done(stats)`, or until
 * `beats` sounds have been offered (played or dropped) past the counts
 * `from` (as this returns them), or for `capMs` of wall time in which the
 * page had animation frames. The bound is in beats, not seconds (#649): on
 * a loaded machine the movie's beats come as slowly as its frames. And a
 * loaded machine may give the page no animation frames at all for a while
 * (Playwright's Chromium, the machine's load average over 100: none for
 * over 20 s, the page's script running all the while), so no widget can
 * draw: that time is not counted, up to 120 s in all. Returns the last
 * counts, whether `done` held, and, if it did not, why.
 */
async function untilBeats(page, done, from, beats, capMs) {
  const t0 = Date.now();
  let gap = 0;
  let counted = 0;
  let last = null;
  for (;;) {
    // A page whose script never yields would hold an evaluate for good:
    // that fails at the cap too.
    let held;
    const s = await Promise.race([
      page.evaluate(() => {
        const w = document.getElementById("w");
        const st = w.soundStats;
        return { played: st?.played ?? 0, dropped: st?.dropped ?? 0, frames: w.framesDrawn, slept: w.framesSlept, at: performance.now(),
          gap: window.smokeFrameGap(), animationFrames: window.smokeAnimationFrames };
      }),
      new Promise((_, reject) => {
        held = setTimeout(() => reject(new Error(`the page did not answer for ${Math.round((Date.now() - t0) / 1000)} s`)), Math.max(0, 120000 - (Date.now() - t0)) + 1000);
      }),
    ]).finally(() => clearTimeout(held));
    s.gap = gap = Math.max(gap, s.gap);
    const now = Date.now();
    // Counted only where animation frames came, and at most a second a
    // poll: one frame after a long starvation does not count all of it.
    if (last && s.animationFrames !== last.animationFrames) counted += Math.min(now - last.now, 1000);
    last = { now, animationFrames: s.animationFrames };
    const offered = s.played + s.dropped - from.played - from.dropped;
    if (done(s)) return { stats: s, done: true };
    if (offered >= beats) return { stats: s, done: false, why: `${offered} beats offered` };
    if (counted > capMs || now - t0 > 120000) {
      // What the widget's loop was doing, to tell a page that stopped
      // drawing from one that drew but offered nothing.
      const w = await Promise.race([
        page.evaluate(() => {
          const w = document.getElementById("w");
          return { running: w.running, inflight: w.inflight, visible: w.visible, opening: w.opening != null,
            page: document.visibilityState, skips: w.frameSkips, error: w.err?.textContent || null, errors: window.smokeErrors };
        }),
        new Promise((r) => { held = setTimeout(() => r("the page did not answer"), 5000); }),
      ]).finally(() => clearTimeout(held));
      const why = counted > capMs ? `in ${capMs / 1000} s with animation frames` : `in 120 s, ${Math.round(counted / 1000)} s of them with animation frames`;
      return { stats: s, done: false, timedOut: true, why: `only ${offered} beats offered ${why} (${stall(from, s).text}; ${JSON.stringify(w)})` };
    }
    await page.waitForTimeout(100);
  }
}

/**
 * In the page, from its start: the longest wait between two frames drawn,
 * in ms, of those that ended since the last call of window.smokeFrameGap()
 * (a frame after a wait is where its stale sounds are dropped). Watched on
 * animation frames, which the widget's own loop also runs on.
 */
function watchFrameGaps() {
  let frames = -1;
  let at = performance.now();
  let longest = 0;
  const look = () => {
    const n = document.getElementById("w")?.framesDrawn;
    const now = performance.now();
    if (n !== frames) {
      if (frames >= 0) longest = Math.max(longest, now - at);
      frames = n;
      at = now;
    }
  };
  window.smokeAnimationFrames = 0;
  const watch = () => {
    window.smokeAnimationFrames++;
    look();
    requestAnimationFrame(watch);
  };
  requestAnimationFrame(watch);
  window.smokeFrameGap = () => {
    look();   // a frame drawn since the last animation frame counts here
    const g = longest;
    longest = 0;
    return g;
  };
}

/**
 * What happened between two of untilBeats's counts: played, dropped, and
 * whether it was a stall: a wait of over 200 ms between two frames. The
 * frame after one runs the ticks it missed, and sound-out.js drops their
 * sounds as stale (older than their frame by over 0.25 s), rightly; with
 * no such wait none is stale. #649: an 8 s freeze of the page's main thread
 * dropped 15 of the 16 beats in it, on either thread and in a persistent
 * movie.
 */
function stall(from, to) {
  const ms = to.at - from.at;
  const d = { played: to.played - from.played, dropped: to.dropped - from.dropped, frames: to.frames - from.frames, slept: (to.slept ?? 0) - (from.slept ?? 0) };
  // 200, not 250: a frame is seen up to an animation frame late, so a wait
  // is measured up to that much short (Codex, #649).
  d.stalled = to.gap > 200;
  d.text = `${d.played} played and ${d.dropped} dropped of ${d.played + d.dropped} offered in ${Math.round(ms)} ms ` +
    `(${d.frames} frames, ${((d.frames * 1000) / ms).toFixed(1)} a second, the longest wait ${Math.round(to.gap)} ms, ${d.slept} slept, ` +
    `${(to.animationFrames ?? 0) - (from.animationFrames ?? 0)} animation frames)`;
  return d;
}

/** Stalls are passed over for up to this long, in ms, from the click or
 * from the first sound played: on a machine whose load average was over
 * 100 one window after another was a stall (#649). */
const STALLS_FOR = 120000;

/** untilBeats for the first sound played past `from` (counts as untilBeats
 * gives them): within 6 beats offered, or 6 more after each stall that
 * dropped them all, for up to STALLS_FOR. */
async function untilFirstPlayed(page, from) {
  const stalls = [];
  const t0 = Date.now();
  for (;;) {
    // Played within the 6 beats: a sound played after 6 dropped is late.
    const r = await untilBeats(page, (s) => s.played > from.played && s.dropped - from.dropped < 6, from, 6, 20000);
    if (r.done || r.timedOut) return r;
    const d = stall(from, r.stats);
    if (!d.stalled || Date.now() - t0 > STALLS_FOR) {
      return { ...r, why: r.why + (stalls.length ? `, after ${stalls.length} stalled (${stalls.join("; ")})` : "") + (d.stalled ? `, the last a stall too (${d.text})` : "") };
    }
    stalls.push(d.text);
    from = r.stats;
  }
}

/**
 * A widget that sounds (#477), in Playwright's Chromium only: headless, it
 * runs with --mute-audio, so nothing is heard. web/test/sound.html's
 * metronome clicks twice a second; a click on the page is the gesture that
 * starts the sound. On the main thread and in a Worker, the widget must play
 * its clicks and drop none, each starting at most one frame after its
 * picture; the main-thread run also records the widget's own sound in the
 * page and gives each click's onset against the frame that flashed with it
 * (the measurement docs/audio.md quotes).
 *
 * Nothing of Playwright's runs in the page before the click (#645): its
 * `evaluate` and `waitForFunction` give the page user activation, as a
 * click would, so a widget whose sound-out.js loaded after one of them
 * started its context then, rightly (the page had had its gesture), and
 * counted a sound "before the click". The page reports itself instead, on
 * the console, and sound-out.js is held a second so that it loads after the
 * first frames: the click waits for four beats dropped with it loaded, on a
 * page with no activation and no context, played 0. After the click the
 * widget plays no more sounds than the beats since it, and none of a tick
 * offered before it: the four were not kept to play once the context ran
 * (sound-out.js drops them).
 *
 * After the click the waits count beats, not seconds (#649): on a loaded
 * machine the frames, and a simulation's beats with them, come slower, and
 * a wait of 5 or 6 s failed a widget that had played every beat it was
 * offered. A span of them that was a stall of the machine (`stall`) is
 * not judged; the next is. A wall-clock cap still fails a page that offers
 * no beats.
 */
async function soundChecks(browser, url) {
  const out = reporting();
  const TAG = "psanim-smoke-sound ";
  for (const [thread, persist] of [["main", false], ["worker", false], ["worker", true]]) {
    const name = `a ${persist ? "persistent " : ""}widget plays its movie's sounds from the page's first click, ${thread} thread (#477)`;
    await started(name);
    const page = await browser.newPage({ viewport: { width: 700, height: 500 } });
    const problems = [];
    page.on("pageerror", (e) => problems.push("page error: " + e.message));
    try {
      await page.route(/\/web\/sound-out\.js$/, async (route) => {
        await new Promise((r) => setTimeout(r, 1000));
        await route.continue().catch(() => {});   // the page may be closed by then
      });
      // The page's state every 50 ms until the click, and the click's own
      // moment (a window listener in the capture phase runs before the
      // widget's, on the document).
      await page.addInitScript(watchFrameGaps);
      await page.addInitScript((tag) => {
        const id = setInterval(() => {
          const w = document.getElementById("w");
          if (!w) return;
          if (!window.smokeErrors) {
            window.smokeErrors = [];
            w.addEventListener("psanim-error", (e) => window.smokeErrors.push(String(e.detail?.message ?? e.detail)));
          }
          if (window.smokeClick) {
            clearInterval(id);
            return;
          }
          const active = navigator.userActivation ? navigator.userActivation.hasBeenActive : null;
          // Seen by any report before the click, so that the click records
          // it too: an evaluate after the last report read here shows (#649).
          if (active) window.smokeActiveBefore = true;
          console.log(tag + JSON.stringify({
            active,
            context: w.soundOut?.ctx?.state ?? null, frames: w.framesDrawn, stats: w.soundStats,
          }));
        }, 50);
        addEventListener("pointerdown", () => {
          if (!window.smokeClick) window.smokeFrameGap();   // the waits from the click on
          window.smokeClick ??= { at: performance.now(), stats: document.getElementById("w")?.soundStats ?? null,
            frames: document.getElementById("w")?.framesDrawn ?? 0, slept: document.getElementById("w")?.framesSlept ?? 0, activeBefore: !!window.smokeActiveBefore };
        }, true);
        // Every frame's sounds as the sound out takes them (the module the
        // widget loads, by the same URL): the latest tick offered before the
        // click, and any call after it that played more than its sounds of
        // later ticks, an earlier beat played late (Codex, PR #648).
        // And every tick offered after the click, to find a beat missing
        // (#649: the waits count the beats that came, so one never offered
        // would not show in the counts).
        const k = (window.smokeSounds = { lastBefore: -Infinity, replayed: [], after: [] });
        if (location.pathname.endsWith("/sound.html")) {
          import(new URL("/web/sound-out.js", location.href).href).then(({ SoundOut }) => {
            const play = SoundOut.prototype.play;
            SoundOut.prototype.play = function (sounds, o) {
              const fresh = (sounds ?? []).filter((x) => !x.catchup);
              const r = play.call(this, sounds, o);
              if (!window.smokeClick) {
                for (const x of fresh) k.lastBefore = Math.max(k.lastBefore, x.t);
              } else {
                if (k.after.length < 2000) k.after.push(...fresh.map((x) => x.t));
                const later = fresh.filter((x) => x.t > k.lastBefore).length;
                if (r.played > later) k.replayed.push({ played: r.played, later, ticks: fresh.map((x) => x.t), lastBefore: k.lastBefore });
              }
              return r;
            };
          });
        }
      }, TAG);
      let last = null;
      let reports = 0;
      let ready;
      const readied = new Promise((r) => (ready = r));
      page.on("console", (m) => {
        const text = m.text();
        if (!text.startsWith(TAG)) return;
        last = JSON.parse(text.slice(TAG.length));
        reports++;
        // Ready, or already wrong (checked below).
        if ((last.frames > 5 && last.stats?.dropped >= 4) || last.active || last.context != null || last.stats?.played > 0) ready();
      });
      await page.goto(`${url}/web/test/sound.html?measure=1&thread=${thread}${persist ? "&persist=1" : ""}`);
      const t = setTimeout(() => ready("timeout"), 20000);
      const why = await readied;
      clearTimeout(t);
      if (why === "timeout") throw new Error(`no four beats with sound-out.js loaded in 20 s: ${JSON.stringify(last)}`);
      await nextReport(() => reports);
      const before = last;
      if (before.active || before.context != null || before.stats.played !== 0) {
        throw new Error(`before the click: ${JSON.stringify(before)}`);
      }
      await page.mouse.click(10, 10);
      // Counted from the first click played: the beat whose frame was on
      // its way as the context started has no voice yet, and is dropped.
      // Waited for by beats, not wall time (#649): on a loaded machine the
      // frames come slower, and the movie's beats with them (89 frames and
      // 5 beats in 6 s, all 5 played), so a wait in seconds failed a widget
      // that played every beat it was given.
      const click = await page.evaluate(() => window.smokeClick);
      const start = await untilFirstPlayed(page, { played: click.stats?.played ?? 0, dropped: click.stats?.dropped ?? 0, frames: click.frames, slept: click.slept, at: click.at });
      if (!start.done) {
        const r = await page.evaluate(() => ({ ...window.soundReport(), errors: window.smokeErrors }));
        // A browser with no audio output here: the OfflineAudioContext
        // check above is then the only one of the rule.
        if (!/context running/.test(r.context)) {
          out.push({ name, ok: true, note: `NOT VERIFIED: the AudioContext did not run after the click (${r.context})` });
          continue;
        }
        throw new Error(`nothing played after the click: ${start.why} (${r.context}, ${JSON.stringify(r.stats)}; ${start.stats.frames} frames drawn, ${start.stats.slept} slept, ${r.flashes} beats printed; errors ${JSON.stringify(r.errors)})`);
      }
      const first = start.stats;
      // Then windows of 12 beats (6 s at the movie's pace), however long
      // they take: at most 2 dropped in one. A stall of the machine may drop
      // more, rightly (`stall`; under load, once 69 of 79 in a 40 s window
      // with 163 frames, #649): a window with more dropped that was a stall
      // is not judged, the next one is, for up to STALLS_FOR.
      const windows = [];
      let from = first;
      let judged = null;
      const t0 = Date.now();
      while (!judged && (windows.length === 0 || Date.now() - t0 < STALLS_FOR)) {
        const w = await untilBeats(page, () => false, from, 12, 30000);
        if (w.timedOut) throw new Error(`after the first click played: ${w.why}`);
        const d = stall(from, w.stats);
        windows.push(d);
        if (d.dropped <= 2 || !d.stalled) judged = d;
        from = w.stats;
      }
      if (!judged) {
        const errors = await page.evaluate(() => window.smokeErrors);
        throw new Error(`after the first click played: ${windows.length} windows of 12 beats in ${STALLS_FOR / 1000} s, each a stall that dropped more than 2: ${windows.map((d) => d.text).join("; ")}; errors ${JSON.stringify(errors)}`);
      }
      const span = (windows.length > 1 ? `after ${windows.length - 1} stalled (${windows.slice(0, -1).map((d) => d.text).join("; ")}), ` : "") + judged.text;
      if (judged.dropped > 2) throw new Error(`after the first click played: ${span}, more than 2 dropped`);
      if (judged.played < 8) throw new Error(`after the first click played: ${span}, not 8 or more played`);
      const r = await page.evaluate(() => ({ ...window.soundReport(), click: window.smokeClick, now: performance.now(), sounds: window.smokeSounds }));
      const s = r.stats;
      // None played by the click, and no more since than the beats (two a
      // second) in that time and the quarter second before it (a sound that
      // old still plays with its frame): none was kept from before it.
      if (r.click?.stats?.played !== 0 || r.click.activeBefore) throw new Error(`at the click: ${JSON.stringify(r.click)}`);
      const beats = Math.floor((r.now - r.click.at + 250) / 500) + 1;
      if (s.played > beats) throw new Error(`played ${s.played} in the ${Math.round(r.now - r.click.at)} ms since the click, which had ${beats} beats at most`);
      // And none of a tick offered before the click, by its time.
      if (!(r.sounds?.lastBefore > -Infinity)) throw new Error(`no sound was seen offered before the click: ${JSON.stringify(r.sounds)}`);
      if (r.sounds.replayed.length) throw new Error(`a sound from before the click played after it: ${JSON.stringify(r.sounds.replayed[0])}`);
      // No beat missing since the click: the metronome's ticks offered are
      // half a second apart (15 ticks at 30 a second), stalls or not.
      // From the last tick offered before the click, so a beat lost as the
      // sound started shows too (Codex, round 2).
      const ticks = [...new Set([r.sounds.lastBefore, ...r.sounds.after])].sort((a, b) => a - b);
      const missing = ticks.findIndex((t, i) => i > 0 && t - ticks[i - 1] > 0.5 + 0.01);
      if (ticks.length < 12 || missing > 0) throw new Error(`the beats offered since the click are not every 0.5 s: ${ticks.length} ticks, ${missing > 0 ? `${ticks[missing - 1]} then ${ticks[missing]}` : "too few"}`);
      if (!(s.afterPictureMaxMs <= 1000 / 30 + 0.5)) throw new Error(`a click started ${s.afterPictureMaxMs} ms after its picture`);
      const f = (x) => (x == null ? "-" : x.toFixed(1));
      let note = `${s.played} played (at most ${beats} beats since the click); after the first, ${span}; after its picture mean ${f(s.afterPictureMeanMs)} max ${f(s.afterPictureMaxMs)} ms, ` +
        `frame jitter mean ${f(s.jitterMeanMs)} max ${f(s.jitterMaxMs)} ms; ${r.context}`;
      // Each sound on the frame that painted its tick, as render places it
      // (#475): a simulation's tick is one tick old when its frame comes, a
      // persistent movie's is the frame's own; both start with the picture.
      if (!(s.afterPictureMaxMs <= 0.5)) throw new Error(`a click started ${s.afterPictureMaxMs} ms after its picture, not with it`);
      if (thread === "main") {
        if (r.onsets < 8) throw new Error(`the tap heard ${r.onsets} onsets`);
        const h = r.heardMinusShown, p = r.processedMinusShown;
        note += `; recorded onset minus the flash's animation frame: ` +
          (h ? `heard mean ${f(h.mean)} (${f(h.min)} to ${f(h.max)}) ms over ${h.n}, ` : "heard: no output timestamp, ") +
          (p ? `processed mean ${f(p.mean)} (${f(p.min)} to ${f(p.max)}) ms` : "processed: none paired");
      }
      if (problems.length) throw new Error(problems.join(" | "));
      out.push({ name, ok: true, note });
    } catch (e) {
      out.push({ name, ok: false, note: String(e?.message ?? e).split("\n")[0] });
    } finally {
      await page.close();
    }
  }
  return out;
}

/**
 * The page's first click lands while sound-out.js and audio-context.js are
 * still loading (#579, held here by the test): the widget must make the
 * page's AudioContext within that click, as Safari wants, and sound from it
 * with no second click; and the `volume` attribute and property set its
 * gain. In Chromium (muted) the metronome sounds; in WebKit, which cannot
 * be muted here, it is silent=1 (no sound word at all), and only the
 * context and the gain are checked. As in soundChecks, nothing of
 * Playwright's runs in the page before the click (#649): the page reports
 * on the console, and the click waits for its frames with no activation,
 * no sound out and no context.
 */
async function soundColdCheck(browser, url, name) {
  const audible = name === "chromium";
  const check = `the page's first click makes the AudioContext within it while the sound modules load, and the volume sets the gain (#579)`;
  const TAG = "psanim-smoke-cold ";
  const page = await browser.newPage({ viewport: { width: 700, height: 500 } });
  const problems = [];
  page.on("pageerror", (e) => problems.push("page error: " + e.message));
  let release;
  const held = new Promise((r) => (release = r));
  try {
    await page.route(/\/web\/(sound-out|audio-context)\.js$/, async (route) => {
      await held;
      await route.continue();
    });
    // Nothing of Playwright's runs in the page before the click (#645,
    // #649): an `evaluate` would give the page the activation the click is
    // there to give. The page reports itself on the console every 50 ms
    // until the click. What the click left behind is seen after every
    // listener of the page's (the widget's are on the document, in the
    // capture phase).
    await page.addInitScript(watchFrameGaps);
    await page.addInitScript((tag) => {
      const id = setInterval(() => {
        const w = document.getElementById("w");
        if (!w) return;
        if (window.inClick) {
          clearInterval(id);
          return;
        }
        const active = navigator.userActivation ? navigator.userActivation.hasBeenActive : null;
        if (active) window.smokeActiveBefore = true;   // as in soundChecks
        console.log(tag + JSON.stringify({
          active,
          frames: w.framesDrawn ?? 0, out: !!w.soundOut, ctx: !!globalThis[Symbol.for("psanim.audioContext")],
        }));
      }, 50);
      window.addEventListener("pointerdown", () => {
        if (!window.inClick) window.smokeFrameGap();   // the waits from the click on
        const c = globalThis[Symbol.for("psanim.audioContext")];
        window.inClick ??= { context: c ? c.state : null, soundOut: !!document.getElementById("w")?.soundOut, activeBefore: !!window.smokeActiveBefore };
      });
    }, TAG);
    let last = null;
    let reports = 0;
    let ready;
    const readied = new Promise((r) => (ready = r));
    page.on("console", (m) => {
      const text = m.text();
      if (!text.startsWith(TAG)) return;
      last = JSON.parse(text.slice(TAG.length));
      reports++;
      // Ready, or already wrong (checked below).
      if (last.frames > 5 || last.active || last.out || last.ctx) ready();
    });
    await page.goto(`${url}/web/test/sound.html?volume=0.5${audible ? "" : "&silent=1"}`, { waitUntil: "commit" });
    const t = setTimeout(() => ready("timeout"), 20000);
    const why = await readied;
    clearTimeout(t);
    if (why === "timeout") throw new Error(`no frames drawn in 20 s: ${JSON.stringify(last)}`);
    await nextReport(() => reports);
    // The page's own activation is false where the browser says
    // (Chromium and WebKit both do), so the click below is its first.
    if (last.active !== false || last.out || last.ctx) throw new Error(`before the click: ${JSON.stringify(last)} (the modules were held)`);
    await page.mouse.click(10, 10);
    const inClick = await page.evaluate(() => window.inClick);
    if (!inClick || inClick.soundOut) throw new Error(`the click did not land while sound-out.js loaded: ${JSON.stringify(inClick)}`);
    if (inClick.activeBefore) throw new Error(`the page had activation before the click: ${JSON.stringify(inClick)}`);
    if (inClick.context == null) throw new Error("no AudioContext when the click's listeners had run");
    release();
    await page.waitForFunction(() => document.getElementById("w").soundOut?.out, null, { timeout: 10000 });
    const gain = () => page.evaluate(() => document.getElementById("w").soundOut.out.gain.value);
    const near = (a, b) => Math.abs(a - b) < 0.01;
    const g0 = await gain();
    if (!near(g0, 0.5)) throw new Error(`volume="0.5": the gain is ${g0}`);
    const same = await page.evaluate(() => document.getElementById("w").soundOut.ctx === globalThis[Symbol.for("psanim.audioContext")]);
    if (!same) throw new Error("the sound out took another context than the click made");
    let note = `context ${inClick.context} at the end of the click`;
    // resume() settles a little after the click (WebKit reads "suspended"
    // at its end): give it 2 s to run.
    await page.waitForFunction(() => document.getElementById("w").soundOut.ctx.state === "running", null, { timeout: 2000 })
      .catch(() => {});
    const state = await page.evaluate(() => document.getElementById("w").soundOut.ctx.state);
    if (audible) {
      if (state !== "running") throw new Error(`the context is ${state} after the click`);
      // By beats, not seconds (#649).
      const played = await untilFirstPlayed(page, await page.evaluate(() => {
        const w = document.getElementById("w");
        return { played: w.soundStats?.played ?? 0, dropped: w.soundStats?.dropped ?? 0, frames: w.framesDrawn, slept: w.framesSlept, at: performance.now() };
      }));
      if (!played.done) throw new Error(`nothing played after the one click: ${played.why} (${JSON.stringify(played.stats)})`);
      note += `, ${state} after; played from the one click`;
    } else {
      if (soundExpect && state !== "running") throw new Error(`the context is ${state} after the click; --sound-expect says this browser has audio`);
      note += state === "running"
        ? `, running after (silent: no sound word)`
        : `, ${state} after: NOT VERIFIED that it runs (silent: no sound word)`;
    }
    // A new volume (while it plays, in Chromium): the gain glides to it.
    // Chromium moves the reading of gain.value only while the node has
    // sound to process, so between two clicks (half a second apart) it can
    // read part way: polled, for up to 2 s.
    await page.evaluate(() => { document.getElementById("w").volume = 0.2; });
    let g1 = await gain();
    for (let i = 0; i < 20 && !near(g1, 0.2); i++) {
      await page.waitForTimeout(100);
      g1 = await gain();
    }
    if (!near(g1, 0.2)) throw new Error(`widget.volume = 0.2: the gain is ${g1} after 2 s`);
    note += "; gain 0.5 from volume=\"0.5\", then 0.2 from widget.volume";
    if (problems.length) throw new Error(problems.join(" | "));
    return [{ name: check, ok: true, note }];
  } catch (e) {
    return [{ name: check, ok: false, note: String(e?.message ?? e).split("\n")[0] }];
  } finally {
    release();
    await page.close();
  }
}

/**
 * Hit regions (#78), in Playwright's browsers: a widget whose movie names two
 * buttons with `hitregion` (the right one unpainted) tells the page which one
 * a real click pressed with `psanim-hit`, on the main thread and in a Worker;
 * a click on neither sends none. The page is served by a route, so the
 * server is unchanged.
 */
const HIT_SOURCE = `<< /Size [200 100] /Duration 1 >> animation
/box { 4 2 roll moveto 1 index 0 rlineto 0 exch rlineto neg 0 rlineto closepath } def
/scene { 0.2 0.4 0.8 setrgbcolor 10 10 80 80 box /left hitregion fill
         110 10 80 80 box /right hitregion newpath
         % What the movie heard (#655): each region's own track, and click.
         (counts) print [/hit.left /hit.right /click] { ( ) print eventcount 9 string cvs print } forall
         (\n) print } def`;
async function hitChecks(browser, url) {
  const out = [];
  const TAG = "psanim-smoke-hit ";
  for (const thread of ["main", "worker"]) {
    const name = `a click on a region the movie named sends psanim-hit with its name and the movie hit.NAME, ${thread} thread (#78, #655)`;
    const page = await browser.newPage({ viewport: { width: 600, height: 400 } });
    const problems = [];
    const said = [];
    page.on("pageerror", (e) => problems.push("page error: " + e.message));
    page.on("console", (m) => { if (m.text().startsWith(TAG)) said.push(m.text().slice(TAG.length)); });
    try {
      await page.route(`${url}/hit-smoke.html`, (route) => route.fulfill({ contentType: "text/html", body: `<!doctype html>
<body style="margin:0"><script type="module">
import "/web/widget.js";
const w = document.createElement("psanim-widget");
w.id = "w";
w.setAttribute("thread", ${JSON.stringify(thread)});
w.style.width = "400px";
const say = (text) => console.log(${JSON.stringify(TAG)} + text);
w.addEventListener("psanim-hit", (e) => say("psanim-hit " + JSON.stringify(e.detail)));
w.addEventListener("psanim-load", () => say("psanim-load"));
w.addEventListener("psanim-error", (e) => say("psanim-error " + e.detail.message));
w.addEventListener("psanim-print", (e) => { if (e.detail.text.startsWith("counts")) say(e.detail.text.trim()); });
document.body.append(w);
w.source = ${JSON.stringify(HIT_SOURCE)};
</script>` }));
      await page.goto(`${url}/hit-smoke.html`);
      const until = async (f, what, ms = 20000) => {
        const end = Date.now() + ms;
        while (!f()) {
          if (Date.now() > end) throw new Error(`no ${what} within ${ms / 1000} s (heard: ${said.join(" | ") || "nothing"})`);
          await page.waitForTimeout(50);
        }
      };
      await until(() => said.some((s) => s.startsWith("psanim-load")), "psanim-load");
      await page.waitForFunction(() => document.getElementById("w").framesDrawn > 0, null, { timeout: 20000 });
      if (said.some((s) => s.startsWith("psanim-error"))) throw new Error(said.join(" | "));
      // The widget is 400 by 200 pixels: two pixels a canvas unit, y up.
      const hits = () => said.filter((s) => s.startsWith("psanim-hit ")).map((s) => JSON.parse(s.slice("psanim-hit ".length)));
      await page.mouse.click(100, 100);      // (50, 50): left
      await until(() => hits().length >= 1, "psanim-hit for the left button");
      await page.mouse.click(300, 60);       // (150, 70): right, unpainted
      await until(() => hits().length >= 2, "psanim-hit for the right button");
      await page.mouse.click(200, 10);       // (100, 95): neither
      await page.mouse.click(20, 190);       // (10, 5): neither
      await page.waitForTimeout(500);
      const got = hits();
      const near = (h, n, x, y) => h?.name === n && Math.abs(h.x - x) < 1 && Math.abs(h.y - y) < 1;
      if (got.length !== 2 || !near(got[0], "left", 50, 50) || !near(got[1], "right", 150, 70)) {
        throw new Error(`heard ${JSON.stringify(got)}, not left at (50, 50) and right at (150, 70) only`);
      }
      // The movie heard each region's press on its own track, and four clicks.
      const counts = () => said.filter((s) => s.startsWith("counts ")).at(-1);
      await until(() => counts() === "counts 1 1 4", "the movie's counts 1 1 4 (hit.left, hit.right, click)", 5000);
      if (problems.length) throw new Error(problems.join(" | "));
      out.push({ name, ok: true, note: `left at (${got[0].x}, ${got[0].y}), right at (${got[1].x}, ${got[1].y}); none for two clicks on neither; the movie heard ${counts()}` });
    } catch (e) {
      out.push({ name, ok: false, note: String(e?.message ?? e).split("\n")[0] });
    }
    await page.close();
  }
  return out;
}

/**
 * Screen readers (#78), in Playwright's browsers: a widget's picture is an
 * image named by the movie's /Title, its host a group of that name, and the
 * words its frame draws are read with it; a change to them that holds is
 * announced in a polite live region. Playwright's own role query runs in
 * every browser; in Chromium the browser's accessibility tree is read too
 * (the Chrome DevTools Protocol), which is what a screen reader is given.
 */
const WORDS_SOURCE = `<< /Size [200 100] /Duration 1 /Title (Deploy status) /Description (The state of the deploy.) >> animation
/scene { 0.1 0.1 0.15 setrgbcolor 0 0 200 100 rectfill 1 setgray /Helvetica 16 selectfont
         10 60 moveto (Deploy) show 10 30 moveto /state (running) textsignal show } def`;
async function wordsChecks(browser, url, name) {
  const out = [];
  for (const thread of ["main", "worker"]) {
    const check = `a widget is an image named by its /Title, reads the words it draws and announces a change, ${thread} thread (#78)`;
    const page = await browser.newPage({ viewport: { width: 600, height: 400 } });
    const problems = [];
    page.on("pageerror", (e) => problems.push("page error: " + e.message));
    try {
      await page.route(`${url}/words-smoke.html`, (route) => route.fulfill({ contentType: "text/html", body: `<!doctype html>
<body style="margin:0"><script type="module">
import "/web/widget.js";
const w = document.createElement("psanim-widget");
w.id = "w";
w.setAttribute("thread", ${JSON.stringify(thread)});
w.style.width = "400px";
document.body.append(w);
w.source = ${JSON.stringify(WORDS_SOURCE)};
</script>` }));
      await page.goto(`${url}/words-smoke.html`);
      const shadow = (sel) => page.evaluate((s) => document.getElementById("w").shadowRoot.querySelector(s).textContent, sel);
      const img = page.getByRole("img", { name: "Deploy status" });
      await img.waitFor({ timeout: 20000 });
      // The words, once the widget has given them (at most once a second).
      await page.waitForFunction(() => document.getElementById("w").shownText === "Deploy running", null, { timeout: 20000 });
      await page.waitForFunction(() => document.getElementById("w").shadowRoot.querySelector(".words").textContent === "Deploy running", null, { timeout: 5000 });
      if (await shadow(".said")) throw new Error(`the first words were announced: ${await shadow(".said")}`);
      // In Chromium, what the browser tells a screen reader.
      let tree = "";
      const ax = async () => {
        const cdp = await page.context().newCDPSession(page);
        const { nodes } = await cdp.send("Accessibility.getFullAXTree");
        await cdp.detach();
        // Each node with the text of the nodes under it, which is what a
        // live region reads out.
        const byId = new Map(nodes.map((n) => [n.nodeId, n]));
        const below = (n) => [n.name?.value ?? "", ...(n.childIds ?? []).map((c) => byId.get(c)).filter(Boolean).map(below)].join(" ");
        return nodes.filter((n) => !n.ignored).map((n) => ({
          role: n.role?.value, name: n.name?.value ?? "", text: below(n).replace(/\s+/g, " ").trim(),
          live: n.properties?.find((p) => p.name === "live")?.value?.value ?? "",
        }));
      };
      if (name === "chromium") {
        const nodes = await ax();
        const has = (role, nm) => nodes.some((n) => n.role === role && n.name === nm);
        if (!has("image", "Deploy status")) throw new Error(`no image named "Deploy status" in the accessibility tree: ${JSON.stringify(nodes.slice(0, 12))}`);
        if (!has("group", "Deploy status")) throw new Error("the host is not a group named \"Deploy status\" in the accessibility tree");
        if (!nodes.some((n) => n.name === "Deploy running")) throw new Error("the drawn words are not in the accessibility tree");
        tree = "; Chromium's accessibility tree has the image, the group and the words";
      }
      // A change that holds is announced: one made once the first words
      // have held 1.5 s (those, and any change before then, are not).
      await page.waitForFunction(() => document.getElementById("w").words?.said === "Deploy running", null, { timeout: 10000 });
      await page.evaluate(() => document.getElementById("w").setText("state", "finished"));
      await page.waitForFunction(() => document.getElementById("w").shadowRoot.querySelector(".said").textContent === "finished", null, { timeout: 8000 });
      if (name === "chromium") {
        const nodes = await ax();
        if (!nodes.some((n) => n.live === "polite" && n.text.startsWith("finished"))) {
          throw new Error(`the announcement is not in a polite live region: ${JSON.stringify(nodes.filter((n) => n.live))}`);
        }
        tree += ", and the announcement in a polite live region";
      }
      if (problems.length) throw new Error(problems.join(" | "));
      out.push({ name: check, ok: true, note: `image "Deploy status"; read "Deploy running"; announced "finished" (the words that changed)${tree}` });
    } catch (e) {
      out.push({ name: check, ok: false, note: String(e?.message ?? e).split("\n")[0] });
    }
    await page.close();
  }
  return out;
}

// The export check (#7): a short movie, exported in the page with WebCodecs
// (player.exportVideo, in its Worker), in each format the browser says it
// can make, then read back here with ffprobe and ffmpeg: the frame count,
// size, duration, codec and colour tags, a background pixel's colour, and
// the sound: a stereo track whose cues (clicks at 0.5 s and, past the second
// key frame, 2.5 s, centred) and step sound (a thud panned hard left, from tick 35, 7/6 s, heard a frame later)
// start where `psanim render` places them (measured from its own render of
// this movie: 0.4998 s and 1.2003 s, the threshold a few samples into each).
const EXPORTED = `%!PS
<< /Size [161 91] /Duration 3 /FPS 30 /StepRate 30 /Background [0.2 0.4 0.8]
   /Cues [ [0.5 /click 0.8] [2.5 /click 0.8] ] >> animation
/n 0 def
/step { /n n 1 add def n 36 eq { /thud << /Gain 0.8 /Pan -1 >> sound } if } def
/scene { 1 1 1 setrgbcolor now 40 mul 10 add 30 20 20 rectfill } def`;
const EXPORT_PAGE = `<!doctype html><meta charset="utf-8"><title>psanim export smoke</title>
<body><script type="module">
import "/web/player.js";
import { exportFormats } from "/web/export.js";
const player = document.createElement("psanim-player");
player.style.width = "320px";
document.body.append(player);
window.exportSmoke = async (program) => {
  player.source = program;
  const formats = await exportFormats();
  const out = [];
  for (const [i, format] of formats.entries()) {
    const started = performance.now();
    let progress = 0;
    // The first without a format: exportVideo's default, which must be the first offered (#696).
    const r = await player.exportVideo({ format: i === 0 ? undefined : format, onProgress: (done) => { progress = done; } });
    const bytes = new Uint8Array(await r.blob.arrayBuffer());
    let bin = "";
    for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    out.push({ format: r.format, listed: format, asked: i === 0 ? "default" : format, type: r.blob.type, audio: r.audio, video: r.video, frames: r.frames, sounds: r.sounds,
      progress, ms: Math.round(performance.now() - started), b64: btoa(bin) });
  }
  return out;
};
</script></body>`;

/** What ffprobe says of `file`'s streams and format. */
function probe(file) {
  const out = execFileSync("ffprobe", ["-v", "error", "-count_frames", "-show_streams", "-show_format", "-of", "json", file]);
  return JSON.parse(out.toString());
}

/** The first sample at or after `from` seconds louder than `level`, in each
 * channel of `file`'s sound decoded to 48 kHz stereo: [left, right] seconds, or null. */
function onsets(file, from, to, level = 0.02) {
  const raw = execFileSync("ffmpeg", ["-v", "error", "-i", file, "-map", "0:a:0", "-f", "f32le", "-ac", "2", "-ar", "48000", "-"],
    { maxBuffer: 1 << 28 });
  const f = new Float32Array(raw.buffer, raw.byteOffset, raw.length / 4);
  const found = [null, null];
  for (let i = Math.round(from * 48000); i < Math.min(f.length / 2, Math.round(to * 48000)); i++) {
    for (const c of [0, 1]) if (found[c] == null && Math.abs(f[2 * i + c]) > level) found[c] = i / 48000;
  }
  return found;
}

/** The background's colour in frame 45 of `file` (162 by 92): the mean
 * Y, Cb and Cr over a block of it (rows 2 to 19, columns 100 to 149, away
 * from the square), and that read as BT.709 limited range, in RGB. A mean,
 * not one pixel, so an encoder's quantizing of a block does not stand in
 * for the colour matrix. */
function background(file) {
  const raw = execFileSync("ffmpeg", ["-v", "error", "-i", file, "-vf", "select=eq(n\\,45)", "-frames:v", "1",
    "-f", "rawvideo", "-pix_fmt", "yuv420p", "-"], { maxBuffer: 1 << 26 });
  const [w, h] = [162, 92];
  let [y, u, v, n, m] = [0, 0, 0, 0, 0];
  for (let r = 2; r < 20; r++) for (let c = 100; c < 150; c++) { y += raw[r * w + c]; n++; }
  for (let r = 1; r < 10; r++) for (let c = 50; c < 75; c++) {
    u += raw[w * h + r * (w / 2) + c];
    v += raw[w * h + (w * h) / 4 + r * (w / 2) + c];
    m++;
  }
  [y, u, v] = [y / n, u / m, v / m];
  const yy = (y - 16) * 255 / 219, cb = (u - 128) * 255 / 224, cr = (v - 128) * 255 / 224;
  const rgb = [yy + 1.5748 * cr, yy - 0.1873 * cb - 0.4681 * cr, yy + 1.8556 * cb].map(Math.round);
  return { rgb, yuv: [y, u, v].map((x) => x.toFixed(1)).join(" ") };
}

// --export-expect LIST (mp4+aac,webm+opus): the formats, with their sound
// (a bare "mp4": with or without it), each browser of the run must offer,
// in the list's order (exportFormats()'s, those that carry the sound first:
// #696). A format the list names and the browser does not offer, or offers
// without the sound, or in another order, fails; without the flag, it is
// said as NOT VERIFIED. A format offered is always read back. The first is
// exported with no format named, so it is exportVideo's default.
async function exportChecks(browser, url, name) {
  const out = reporting();
  let ffprobe = true;
  try { execFileSync("ffprobe", ["-version"], { stdio: "ignore" }); } catch { ffprobe = false; }
  await started("export: the page encodes the movie in each format it offers");
  const page = await browser.newPage();
  const problems = [];
  page.on("pageerror", (e) => problems.push("page error: " + e.message));
  let files;
  try {
    await page.goto(`${url}/export.html`);
    files = await page.evaluate((p) => window.exportSmoke(p), EXPORTED);
  } catch (e) {
    out.push({ name: "export: the page encodes the movie in each format it offers", ok: false, note: String(e?.message ?? e).split("\n")[0] });
    await page.close();
    return out;
  }
  await page.close();
  const offered = files.map((f) => `${f.format}${f.audio ? "+" + (f.audio === "opus" ? "opus" : "aac") : ""}`);
  // "mp4" asks for the format, with or without its sound; "mp4+aac" for both.
  const missing = (exportExpect ?? []).filter((e) => !offered.some((o) => o === e || o.startsWith(e + "+")));
  const unverified = exportExpect ? [] : ["mp4+aac", "webm+opus"].filter((e) => !offered.includes(e));
  const named = (exportExpect ?? []).map((e) => e.split("+")[0]);
  const order = offered.map((o) => o.split("+")[0]).filter((f) => named.includes(f));
  const misordered = missing.length === 0 && order.join() !== named.join();
  // The default export (the first, asked with no format) is the first format offered.
  const defaultWrong = files.length > 0 && files[0].asked === "default" && files[0].format !== files[0].listed;
  out.push({ name: "export: the page encodes the movie in each format it offers", ok: problems.length === 0 && missing.length === 0 && !misordered && !defaultWrong,
    note: (files.length ? files.map((f) => `${f.format} (${f.video}${f.audio ? ` + ${f.audio}` : ", no sound"}, ${f.ms} ms)`).join(", ")
      : "no format offered: this browser has no WebCodecs encoder for H.264 or VP9")
      + (missing.length ? `; expected ${missing.join(", ")} (--export-expect), not offered` : "")
      + (misordered ? `; offered in the order ${order.join(", ")}, not ${named.join(", ")} (--export-expect)` : "")
      + (defaultWrong ? `; the default export was ${files[0].format}, not the first offered, ${files[0].listed}` : "")
      + (unverified.length ? `; ${unverified.join(", ")} NOT VERIFIED (not offered here)` : "")
      + (problems.length ? " | " + problems.join(" | ") : "") });
  const dir = await mkdtemp(join(tmpdir(), "psanim-export-"));
  for (const f of files) {
    const check = `export: the ${f.format} file reads back as the movie, with its sounds (#7)`;
    await started(check);
    try {
      const file = join(dir, `${name}.${f.format}`);
      await writeFile(file, Buffer.from(f.b64, "base64"));
      if (!ffprobe) throw new Error(`ffprobe is not installed, so ${file} was not read back`);
      const ok = (cond, msg) => { if (!cond) throw new Error(msg); };
      ok(f.progress === 90 && f.frames === 90, `progress said ${f.progress} of ${f.frames} frames, not 90`);
      ok(f.type === (f.format === "mp4" ? "video/mp4" : "video/webm"), `the blob's type is ${f.type}`);
      const p = probe(file);
      const v = p.streams.find((s) => s.codec_type === "video");
      const a = p.streams.find((s) => s.codec_type === "audio");
      ok(v, "no video stream");
      ok(v.codec_name === (f.format === "mp4" ? "h264" : "vp9"), `video codec ${v.codec_name}`);
      ok(v.width === 162 && v.height === 92, `size ${v.width}x${v.height}, not 162x92 (161x91 padded to even)`);
      ok(Number(v.nb_read_frames) === 90, `${v.nb_read_frames} frames, not 90`);
      ok(v.pix_fmt === "yuv420p", `pixel format ${v.pix_fmt}`);
      for (const k of ["color_space", "color_primaries", "color_transfer"]) ok(v[k] === "bt709", `${k} ${v[k]}, not bt709`);
      ok(v.color_range === "tv", `color_range ${v.color_range}, not tv`);
      const duration = Number(p.format.duration);
      ok(Math.abs(duration - 3) < 0.05, `duration ${duration} s, not 3`);
      // (51, 102, 204) is Y 101, Cb 178, Cr 101 by BT.709 (by BT.601, as
      // `render`'s WebM has it, Cr 98: read as BT.709 that is red 46).
      const bg = background(file);
      const [r, g, b] = bg.rgb;
      const right = Math.abs(r - 51) <= 3 && Math.abs(g - 102) <= 3 && Math.abs(b - 204) <= 3;
      // --export-colour-off: a browser whose encoder is known to change the
      // colour of that format (Linux WebKit's VP9: no kind of frame tried came back right).
      const knownOff = exportColourOff.includes(f.format);
      ok(right || knownOff, `the background reads ${r} ${g} ${b} (YCbCr ${bg.yuv}), not 51 102 204 (within 3)`);
      const colourNote = right ? (knownOff ? " (right now: drop --export-colour-off)" : "")
        : ` (KNOWN OFF, --export-colour-off: reads ${r} ${g} ${b}, not 51 102 204)`;
      const videoNote = `${v.codec_name} ${v.width}x${v.height}, ${v.nb_read_frames} frames, ${duration.toFixed(3)} s, bt709/tv, background YCbCr ${bg.yuv}${colourNote}`;
      ok(f.sounds === 3, `the movie made ${f.sounds} sounds, not 3`);
      if (!f.audio) {
        ok(!a, "an audio stream, though the export said it has no sound");
        const want = `${f.format}+${f.format === "mp4" ? "aac" : "opus"}`;
        ok(!exportExpect?.includes(want), `no sound: this browser could not encode it, and --export-expect names ${want}`);
        out.push({ name: check, ok: true, note: `${videoNote}; no sound (the browser could not encode it): sound NOT VERIFIED` });
        continue;
      }
      ok(a, "no audio stream");
      ok(a.codec_name === (f.format === "mp4" ? "aac" : "opus"), `audio codec ${a.codec_name}`);
      ok(Number(a.sample_rate) === 48000 && a.channels === 2, `audio ${a.sample_rate} Hz, ${a.channels} channels`);
      // The click, centred, at 0.5 s; the thud, hard left: the 36th tick (tick 35, 7/6 s), heard a frame later.
      const [cl, cr] = onsets(file, 0.3, 0.8);
      ok(cl != null && cr != null && Math.abs(cl - 0.5) < 0.002 && Math.abs(cr - 0.5) < 0.002,
        `the click starts at ${cl} s (left) and ${cr} s (right), not 0.5 s`);
      const [kl, kr] = onsets(file, 2.3, 2.8);
      ok(kl != null && kr != null && Math.abs(kl - 2.5) < 0.002 && Math.abs(kr - 2.5) < 0.002,
        `the second click, past the second key frame, starts at ${kl} s (left) and ${kr} s (right), not 2.5 s`);
      const [tl, tr] = onsets(file, 1.0, 1.6);
      const want = 35 / 30 + 1 / 30;
      ok(tl != null && Math.abs(tl - want) < 0.003, `the thud starts at ${tl} s on the left, not ${want.toFixed(4)} s`);
      ok(tr == null, `the thud, panned hard left, sounds on the right at ${tr} s`);
      out.push({ name: check, ok: true,
        note: `${videoNote}; ${a.codec_name} 48 kHz stereo; clicks at ${cl.toFixed(4)} and ${kl.toFixed(4)} s, thud at ${tl.toFixed(4)} s (left only)` });
    } catch (e) {
      out.push({ name: check, ok: false, note: String(e?.message ?? e).split("\n")[0] });
    }
  }
  return out;
}

/** `file`'s sound: interleaved stereo at 48 kHz. */
function decoded(file) {
  const raw = execFileSync("ffmpeg", ["-v", "error", "-i", file, "-map", "0:a:0", "-f", "f32le", "-ac", "2", "-ar", "48000", "-"],
    { maxBuffer: 1 << 28 });
  return new Float32Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length));
}

/** How much of `track`'s left side is at `hz` from `from` to `to` seconds: a sine's amplitude. */
function toneAt(track, hz, from, to) {
  let [re, im, n] = [0, 0, 0];
  for (let i = Math.round(from * 48000); i < Math.round(to * 48000); i++) {
    re += track[2 * i] * Math.cos((2 * Math.PI * hz * i) / 48000);
    im += track[2 * i] * Math.sin((2 * Math.PI * hz * i) / 48000);
    n++;
  }
  return (2 * Math.hypot(re, im)) / n;
}

/**
 * player.exportVideo() on a player with `audio`, `signals` and `sounds`
 * (#722): web/test/player-audio.html, played, and exported while it plays,
 * in each format the browser offers. The file, read back with ffmpeg, has
 * the soundtrack's clicks on the beats with the frames that flash for them,
 * both cues (the voice, and the `sounds` map's file) at their times, and
 * the picture the page draws with those signals at the same moment, all of
 * it, frame for frame (the page's from a player on the page's own thread,
 * whose pixels every browser gives). The player plays on: film and sound
 * together, every cue played. Then the errors: a soundtrack that is
 * missing, no sound file, or on another origin that does not allow the
 * page to read it; and a stop part way.
 */
async function playerExportChecks(browser, url, browserName) {
  const out = reporting();
  const page = await (await browser.newContext({ viewport: { width: 700, height: 700 } })).newPage();
  const problems = [];
  page.on("pageerror", (e) => problems.push("page error: " + e.message));
  const name = (what) => `export from a player with a soundtrack: ${what} (#722)`;
  const step = async (what, fn) => {
    await started(name(what));
    try {
      out.push({ name: name(what), ok: true, note: (await fn()) ?? "" });
    } catch (e) {
      out.push({ name: name(what), ok: false, note: String(e?.message ?? e).split("\n")[0] });
    }
  };
  const ok = (cond, msg) => { if (!cond) throw new Error(msg); };
  const FRAMES = [0, 1, 2, 7, 14, 15, 16, 22, 29, 30, 31, 45, 46, 59];
  try {
    await page.goto(`${url}/web/test/player-audio.html?thread=worker`);
    await page.waitForFunction(() => window.playerAudio?.player.meta, null, { timeout: 15000 });
    let files = [];
    await step("the player plays on while it is exported", async () => {
      await page.click("psanim-player .play");
      const plays = await page.waitForFunction(() => window.playerAudio.player.audioElement.currentTime > 0.1, null, { timeout: 5000 })
        .then(() => true, () => false);
      ok(plays || browserName !== "chromium", "the soundtrack did not start on the click");
      const r = await page.evaluate(async () => {
        const { player } = window.playerAudio;
        const a = player.audioElement;
        const at = () => ({ playing: player.playing, paused: a.paused, on: player.round * player.meta.duration + player.time,
          played: player.soundStats?.played ?? 0, dropped: player.soundStats?.dropped ?? 0, src: a.src });
        const files = [];
        const before = at();
        const t0 = performance.now();
        let worst = 0;
        let n = 0;
        const watch = setInterval(() => {
          if (a.paused || a.ended) return;
          worst = Math.max(worst, Math.abs(player.time - a.currentTime));
          n++;
        }, 20);
        for (const format of await player.constructor.exportFormats()) {
          const e = await player.exportVideo({ format });
          const bytes = new Uint8Array(await e.blob.arrayBuffer());
          let bin = "";
          for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
          files.push({ format, audio: e.audio, sounds: e.sounds, frames: e.frames, b64: btoa(bin) });
        }
        // At least a loop more, so both cues come round again.
        await new Promise((r) => setTimeout(r, 2200));
        clearInterval(watch);
        return { files, before, after: at(), wall: (performance.now() - t0) / 1000, worst, n };
      });
      files = r.files;
      if (!plays) return `NOT VERIFIED: the soundtrack did not start in this browser; ${files.length} files made`;
      const moved = r.after.on - r.before.on;
      ok(r.after.playing && !r.after.paused && r.after.src === r.before.src, `after: ${JSON.stringify(r.after)}`);
      // (Each loop's return costs the sound a moment, about 0.1 s in WebKit.)
      ok(Math.abs(moved - r.wall) < 0.3 + 0.1 * r.wall, `the film moved ${moved.toFixed(2)} s in ${r.wall.toFixed(2)} s`);
      ok(r.after.played - r.before.played >= 2 && r.after.dropped === r.before.dropped, `cues: ${JSON.stringify([r.before, r.after])}`);
      // 16 ms in CI's Chromium and WebKit, 41 in WebKit on a Mac, in every run looked at.
      ok(r.n >= 30 && r.worst < 0.1, `film and sound apart by up to ${r.worst.toFixed(3)} s over ${r.n} readings`);
      return `${files.length} exports: the film moved ${moved.toFixed(2)} s in ${r.wall.toFixed(2)} s, within ${(r.worst * 1000).toFixed(0)} ms of its sound; ${r.after.played - r.before.played} cues played, none dropped`;
    });
    // The page's own frames with the same signals, at the film's size.
    const drawn = await page.evaluate(async (frames) => {
      const { film, files } = window.playerAudio;
      const p = document.createElement("psanim-player");
      for (const [k, v] of [["thread", "main"], ["scale", "1"], ["signals", files.csv]]) p.setAttribute(k, v);
      const loaded = new Promise((r) => p.addEventListener("psanim-load", r, { once: true }));
      document.body.append(p);
      p.source = film;
      await loaded;
      const out = [];
      for (const k of frames) {
        await p.seek(k / 30);
        out.push([...p.canvas.getContext("2d").getImageData(0, 0, 320, 180).data].filter((_, i) => i % 4 < 3));
      }
      p.remove();
      return out;
    }, FRAMES);
    const dir = await mkdtemp(join(tmpdir(), "psanim-player-export-"));
    // The formats --export-expect names must have come from the player too.
    const missing = (exportExpect ?? []).map((e) => e.split("+")[0]).filter((e) => !files.some((f) => f.format === e));
    if (missing.length) out.push({ name: name("the files"), ok: false, note: `the player exported no ${missing.join(", ")}, which --export-expect names` });
    else if (!files.length) out.push({ name: name("the files"), ok: browserName !== "chromium", note: "no format offered: NOT VERIFIED" });
    for (const f of files) {
      await step(`the ${f.format} has the page's sound and picture`, async () => {
        const file = join(dir, `${browserName}.${f.format}`);
        await writeFile(file, Buffer.from(f.b64, "base64"));
        ok(f.frames === 60 && f.sounds === 2, `${f.frames} frames and ${f.sounds} sounds, not 60 and 2`);
        const raw = execFileSync("ffmpeg", ["-v", "error", "-i", file, "-map", "0:v:0", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], { maxBuffer: 1 << 28 });
        const size = 320 * 180 * 3;
        ok(raw.length === 60 * size, `${raw.length / size} frames decoded, not 60`);
        let worst = 0;
        FRAMES.forEach((k, i) => {
          let sum = 0;
          for (let j = 0; j < size; j++) sum += Math.abs(raw[k * size + j] - drawn[i][j]);
          worst = Math.max(worst, sum / size);
        });
        const knownOff = exportColourOff.includes(f.format);
        ok(worst < 4 || knownOff, `the picture is ${worst.toFixed(1)} of 255 from the page's on average, at its worst frame`);
        // The corner is audio.level's grey: the frames where it jumps up are the flashes.
        const grey = (k) => raw[k * size + 3 * (320 * 2 + 318)];
        const flashes = Array.from({ length: 60 }, (_, k) => k).filter((k) => grey(k) - (k ? grey(k - 1) : 0) > 100);
        ok(flashes.join() === "0,15,30,45", `flashes on frames ${flashes.join(", ")}, not 0, 15, 30, 45`);
        const picture = `flashes on frames ${flashes.join(", ")}; the picture within ${worst.toFixed(2)} of 255 of the page's on average in ${FRAMES.length} frames${knownOff ? " (--export-colour-off)" : ""}`;
        if (!f.audio) {
          const want = `${f.format}+${f.format === "mp4" ? "aac" : "opus"}`;
          ok(!exportExpect?.includes(want), `no sound: this browser could not encode it, and --export-expect names ${want}`);
          return `${picture}; no sound (the browser could not encode it): sound NOT VERIFIED`;
        }
        const track = decoded(file);
        ok(Math.abs(track.length / 96000 - 2) < 0.03, `${track.length / 96000} s of sound, not 2`);
        // Over the cues' own levels only a click passes 0.3.
        const clicks = [0, 0.5, 1, 1.5].map((b) => onsets(file, Math.max(0, b - 0.1), b + 0.1, 0.3)[0]);
        clicks.forEach((c, i) => ok(c != null && Math.abs(c - flashes[i] / 30) < 0.002, `the click of frame ${flashes[i]} (${(flashes[i] / 30).toFixed(3)} s) starts at ${c} s`));
        const chime = onsets(file, 0.1, 0.4)[0];
        ok(chime != null && Math.abs(chime - 0.25) < 0.003, `the chime starts at ${chime} s, not 0.25`);
        // boop: a 220 Hz sine of 0.5 at /Gain 0.8, panned to the middle: 0.28, from 0.75 to 0.87 s.
        const [before, during, after] = [[0.64, 0.74], [0.76, 0.86], [0.89, 0.99]].map(([a, b]) => toneAt(track, 220, a, b));
        ok(Math.abs(during - 0.283) < 0.04 && before < 0.05 && after < 0.05, `220 Hz at ${[before, during, after].map((x) => x.toFixed(3)).join(", ")} before, in and after the boop`);
        return `${picture}; clicks at ${clicks.map((c) => c.toFixed(4)).join(", ")} s, chime at ${chime.toFixed(4)} s, boop ${during.toFixed(3)} loud from 0.75 s`;
      });
    }
    if (files.length) {
      await step("a soundtrack the page cannot read is an error, and a stop stops it", async () => {
        const elsewhere = url.replace("127.0.0.1", "localhost");
        const said = await page.evaluate(async ({ elsewhere }) => {
          const { player } = window.playerAudio;
          player.pause();
          const wav = player.getAttribute("audio");
          const said = [];
          for (const audio of ["/web/test/none.wav", "/prints.ps", `${elsewhere}/prints.ps`]) {
            player.setAttribute("audio", audio);
            let frames = 0;
            said.push(await player.exportVideo({ onProgress: () => frames++ }).then(() => "saved", (e) => e.message) + ` [${frames} frames]`);
          }
          player.setAttribute("audio", wav);
          // A `sounds` file that is missing: an error if a cue plays it, else nothing.
          const map = player.sounds;
          for (const sounds of [{ ...map, boop: "/web/test/none.wav" }, { ...map, other: "/web/test/none.wav" }]) {
            player.sounds = sounds;
            let frames = 0;
            said.push(await player.exportVideo({ onProgress: () => frames++ }).then((r) => `saved, ${r.sounds} sounds`, (e) => e.message) + ` [${frames} frames]`);
          }
          // A cue nothing is called (#729).
          player.sounds = {};
          let done = 0;
          const unknown = await player.exportVideo({ onProgress: () => done++ }).then(() => "saved", (e) => e.message) + ` [${done} frames]`;
          player.sounds = map;
          const stop = new AbortController();
          said.push(await player.exportVideo({ signal: stop.signal, onProgress: () => stop.abort() }).then(() => "saved", (e) => e.name));
          said.push(unknown);
          return said;
        }, { elsewhere });
        ok(/cannot fetch the soundtrack .*none\.wav: 404;.* \[0 frames\]$/.test(said[0]), `missing: ${said[0]}`);
        ok(/cannot decode the soundtrack .* \[0 frames\]$/.test(said[1]), `not a sound: ${said[1]}`);
        ok(/another origin, whose server must allow .*CORS.* \[0 frames\]$/.test(said[2]), `another origin: ${said[2]}`);
        ok(/^cannot fetch the sound file .*none\.wav: 404 \[0 frames\]$/.test(said[3]), `a cue's file missing: ${said[3]}`);
        ok(said[4] === "saved, 2 sounds [60 frames]", `a file no cue plays missing: ${said[4]}`);
        ok(said[5] === "AbortError", `stopped: ${said[5]}`);
        ok(/^nothing is called \/boop: .* \[0 frames\]$/.test(said[6]), `an unknown cue: ${said[6]}`);
        return said.join(" | ");
      });
    }
    await step("an MP3 soundtrack starts where ffmpeg has it (#729)", async () => {
      // The page's soundtrack as MP3s whose tags WebKit reads differently.
      const wav = join(dir, "song.wav");
      const bytes = await page.evaluate(async () => [...new Uint8Array(await (await fetch(window.playerAudio.files.wav)).arrayBuffer())]);
      await writeFile(wav, Buffer.from(bytes));
      const said = [];
      const off = [];
      for (const [rate, channels] of [[44100, 1], [48000, 1], [44100, 2], [48000, 2]]) {
        const file = join(dir, `song-${rate}-${channels}.mp3`);
        execFileSync("ffmpeg", ["-v", "error", "-y", "-i", wav, "-ar", `${rate}`, "-ac", `${channels}`, "-b:a", "192k", file]);
        const got = await page.evaluate(async (b64) => {
          const { loadSoundtrack } = await import("/web/export.js");
          const url = URL.createObjectURL(new Blob([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))], { type: "audio/mpeg" }));
          return [...(await loadSoundtrack(url))[0]];
        }, (await readFile(file)).toString("base64"));
        const raw = execFileSync("ffmpeg", ["-v", "error", "-i", file, "-f", "f32le", "-ac", "1", "-ar", "48000", "-"], { maxBuffer: 1 << 28 });
        const want = new Float32Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length));
        let best = -Infinity;
        let lag = 0;
        for (let k = -3000; k <= 3000; k++) {
          let sum = 0;
          for (let i = 23500; i < 25000; i++) sum += want[i] * (got[i + k] ?? 0);   // the click at 0.5 s
          if (sum > best) [best, lag] = [sum, k];
        }
        said.push(`${rate / 1000} kHz ${channels === 1 ? "mono" : "stereo"} ${lag}`);
        if (Math.abs(lag) > 48) off.push(lag);
      }
      if (off.length) {
        // What this browser's decoder made of what it was given: the
        // measuring MP3 of export.js, then the song without its tag's frame.
        said.push(await page.evaluate(async (b64) => {
          const seen = [];
          const { decodeAudioData } = OfflineAudioContext.prototype;
          OfflineAudioContext.prototype.decodeAudioData = async function (bytes) {
            const n = bytes.byteLength;
            const buffer = await decodeAudioData.call(this, bytes);
            const c = buffer.getChannelData(0);
            let k = 0;
            for (let i = 1; i < c.length; i++) if (Math.abs(c[i]) > Math.abs(c[k])) k = i;
            seen.push(`${n} bytes: ${c.length} samples, loudest at ${k}`);
            return buffer;
          };
          try {
            const { loadSoundtrack } = await import("/web/export.js?again");
            await loadSoundtrack(URL.createObjectURL(new Blob([Uint8Array.from(atob(b64), (c) => c.charCodeAt(0))])));
          } finally {
            OfflineAudioContext.prototype.decodeAudioData = decodeAudioData;
          }
          return `decoded: ${seen.join("; ")}`;
        }, (await readFile(join(dir, "song-48000-1.mp3"))).toString("base64")));
      }
      ok(!off.length, `samples late, at 48 kHz: ${said.join(", ")}`);
      return `samples late, at 48 kHz: ${said.join(", ")}`;
    });
    // WebKit says the refusal of the other origin as an error of the page's too.
    const unexpected = problems.filter((m) => !/localhost:\d+\/prints\.ps due to access control checks/.test(m));
    if (unexpected.length) out.push({ name: name("no errors in the page"), ok: false, note: unexpected.join(" | ") });
  } catch (e) {
    out.push({ name: name("the page"), ok: false, note: String(e?.message ?? e).split("\n")[0] });
  } finally {
    await page.close();
  }
  return out;
}

/**
 * <psanim-player audio signals sounds> (#197), in Playwright's browsers,
 * on the page's thread and in a Worker: the page
 * web/test/player-audio.html, a two-second film whose soundtrack (a click
 * each half second), signals CSV and sound map (a cue's file) are made in
 * the page. With `autoplay` set the soundtrack waits for the play button;
 * a trusted click on it starts both, and from then on the film's time is
 * the sound's currentTime, and so is the frame drawn (its bar, read off
 * the canvas, against the sound's time as it is read); the scrubber
 * pauses both and moves the sound; play goes on from there, and two loops
 * later both are still together, each cue (a built-in voice, and a file
 * from the `sounds` map) played each loop and none dropped; the signals
 * reach the frames (the picture's grey is audio.level, from the CSV, at
 * the time sought); the film follows the sound at another rate and stops
 * when the sound element is paused under it; pause stops both. The
 * pixels are read where the page can read them (the page's thread, and
 * Chromium's Worker canvas). Headless, nothing is heard: the by-ear check
 * is a person's (docs/wasm.md).
 */
async function playerAudioChecks(browser, url, browserName, thread) {
  const out = reporting();
  const page = await (await browser.newContext({ viewport: { width: 700, height: 500 } })).newPage();
  const problems = [];
  page.on("pageerror", (e) => problems.push("page error: " + e.message));
  const pixels = thread === "main" || browserName === "chromium";
  const name = (what) => `player with a soundtrack, ${thread} thread: ${what} (#197)`;
  const step = async (what, fn) => {
    await started(name(what));
    try {
      out.push({ name: name(what), ok: true, note: (await fn()) ?? "" });
    } catch (e) {
      out.push({ name: name(what), ok: false, note: String(e?.message ?? e).split("\n")[0] });
    }
  };
  const ok = (cond, msg) => { if (!cond) throw new Error(msg); };
  const state = () => page.evaluate(() => {
    const { player } = window.playerAudio;
    const a = player.audioElement;
    return { playing: player.playing, time: player.time, sound: a.currentTime, paused: a.paused, ended: a.ended,
      round: player.round, error: a.error?.message ?? null, stats: player.soundStats };
  });
  // Film and sound read together every 40 ms for `ms`: the worst gap
  // between the film's clock and the sound's (while the sound plays), and,
  // with `pixels`, between the time the canvas shows (its bar's left edge,
  // at x = 10 + 150 t in a 320-wide picture) and the sound's, as the frame
  // drawn lags it (readings across a loop's return passed over).
  const together = (ms, pixels) => page.evaluate(async ({ ms, pixels }) => {
    const { player } = window.playerAudio;
    const a = player.audioElement;
    const c = document.createElement("canvas");
    const drawn = () => {
      const w = player.canvas.width;
      const h = player.canvas.height;
      c.width = w; c.height = h;
      const g = c.getContext("2d");
      g.drawImage(player.canvas, 0, 0);
      const row = Math.round(h * (1 - 30 / 180));
      const d = g.getImageData(0, row, w, 1).data;
      for (let x = 0; x < w; x++) {
        if (d[x * 4] > 200 && d[x * 4 + 1] < 120 && d[x * 4 + 2] < 100) return ((x * 320) / w - 10) / 150;
      }
      return null;
    };
    let worst = 0;
    let lagWorst = 0;
    let lagSum = 0;
    let n = 0;
    let lags = 0;
    const end = performance.now() + ms;
    while (performance.now() < end) {
      await new Promise((r) => requestAnimationFrame(r));
      if (!a.ended && !a.paused && player.playing) {
        worst = Math.max(worst, Math.abs(player.time - a.currentTime));
        n++;
        if (pixels) {
          const t = drawn();
          const lag = t == null ? null : a.currentTime - t;
          if (lag != null && Math.abs(lag) < 1) {
            lagWorst = Math.max(lagWorst, Math.abs(lag));
            lagSum += Math.abs(lag);
            lags++;
          }
        }
      }
      await new Promise((r) => setTimeout(r, 40));
    }
    return { worst, n, lagWorst, lagMean: lags ? lagSum / lags : null, lags, round: player.round };
  }, { ms, pixels });
  const drawnNote = (r) => (pixels ? `; the frame drawn ${(r.lagMean * 1000).toFixed(0)} ms behind the sound on average, ${(r.lagWorst * 1000).toFixed(0)} ms at most (${r.lags} readings)` : "; the frames drawn NOT VERIFIED (this browser gives the page no pixels of a Worker's canvas)");
  const drawnOk = (r) => !pixels || (r.lags >= 5 && r.lagWorst < 0.15);
  try {
    await page.goto(`${url}/web/test/player-audio.html?thread=${thread}&autoplay=1`);
    await page.waitForFunction(() => window.playerAudio?.player.meta, null, { timeout: 15000 });
    await step("autoplay waits for the play button", async () => {
      await page.waitForTimeout(400);
      const s = await state();
      ok(!s.playing && s.paused && s.sound === 0 && s.time === 0, `before the click: ${JSON.stringify(s)}`);
      return "film and sound still at 0 after 0.4 s with `autoplay`";
    });
    if (pixels) {
      await step("the signals CSV reaches the frames at the time sought", async () => {
        const grey = await page.evaluate(async () => {
          const { player } = window.playerAudio;
          const at = async (t) => {
            await player.seek(t);
            await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
            const c = document.createElement("canvas");
            c.width = player.canvas.width; c.height = player.canvas.height;
            const g = c.getContext("2d");
            g.drawImage(player.canvas, 0, 0);
            return g.getImageData(c.width - 2, 2, 1, 1).data[0];
          };
          return [await at(0.5), await at(0.6), await at(0.75)];
        });
        // audio.level: 1 on the click at 0.5 s, exp(-0.1/0.08) at 0.6, exp(-0.25/0.08) at 0.75.
        ok(grey[0] >= 250 && Math.abs(grey[1] - 73) <= 3 && grey[2] <= 14, `grey ${grey.join(", ")}, not about 255, 73, 11`);
        await page.evaluate(() => window.playerAudio.player.seek(0));
        return `grey ${grey.join(", ")} at 0.5, 0.6, 0.75 s`;
      });
    }
    await step("the play button starts both, and the film's time is the sound's", async () => {
      await page.click("psanim-player .play");
      await page.waitForFunction(() => window.playerAudio.player.audioElement.currentTime > 0.1, null, { timeout: 5000 });
      const r = await together(700, pixels);
      const s = await state();
      ok(s.playing && !s.paused, `after the click: ${JSON.stringify(s)}`);
      ok(r.n >= 5 && r.worst < 0.06, `film and sound apart by up to ${r.worst.toFixed(3)} s over ${r.n} readings`);
      ok(drawnOk(r), `the frame drawn up to ${r.lagWorst.toFixed(3)} s from the sound (${r.lags} readings)`);
      return `${r.n} readings, apart by at most ${(r.worst * 1000).toFixed(1)} ms${drawnNote(r)}`;
    });
    await step("the scrubber pauses both and moves the sound to the middle", async () => {
      await page.evaluate(() => {
        const { player } = window.playerAudio;
        player.slider.value = "0.5";
        player.slider.dispatchEvent(new Event("input"));
      });
      await page.waitForTimeout(300);
      const s = await state();
      ok(!s.playing && s.paused, `still playing: ${JSON.stringify(s)}`);
      ok(Math.abs(s.time - 1) < 1e-6 && Math.abs(s.sound - 1) < 0.01, `film at ${s.time}, sound at ${s.sound}, not 1 s`);
      return `film ${s.time.toFixed(3)} s, sound ${s.sound.toFixed(3)} s`;
    });
    await step("play from the middle, then two loops: still together, and both cues (a voice, a file) play each loop", async () => {
      const before = (await state()).stats ?? { played: 0, dropped: 0 };
      await page.click("psanim-player .play");
      await page.waitForFunction(() => window.playerAudio.player.audioElement.currentTime > 1.05, null, { timeout: 5000 });
      const r = await together(4600, pixels);
      const s = await state();
      ok(s.round >= 2, `${s.round} loops in 4.6 s, not 2`);
      ok(r.n >= 30 && r.worst < 0.06, `film and sound apart by up to ${r.worst.toFixed(3)} s over ${r.n} readings`);
      ok(drawnOk(r), `the frame drawn up to ${r.lagWorst.toFixed(3)} s from the sound (${r.lags} readings)`);
      const played = (s.stats?.played ?? 0) - before.played;
      const dropped = (s.stats?.dropped ?? 0) - before.dropped;
      ok(played >= 4 && dropped === 0, `${played} cues played and ${dropped} dropped over ${s.round} loops, not 4 and 0 (${JSON.stringify(s.stats)})`);
      return `${s.round} loops, ${r.n} readings apart by at most ${(r.worst * 1000).toFixed(1)} ms${drawnNote(r)}; ${played} cues played, none dropped`;
    });
    await step("the film follows the sound at another rate, and waits when the sound is paused under it; pause stops both", async () => {
      let sped = true;
      const r = await page.evaluate(async () => {
        const { player } = window.playerAudio;
        const a = player.audioElement;
        await player.seek(0.1);
        await new Promise((r) => setTimeout(r, 200));
        a.playbackRate = 2;
        const [t0, s0, w0] = [player.time, a.currentTime, performance.now()];
        await new Promise((r) => setTimeout(r, 500));
        const rate = { film: player.time - t0, sound: a.currentTime - s0, wall: (performance.now() - w0) / 1000 };
        a.playbackRate = 1;
        a.pause();   // not the player's pause: the film must wait for the sound
        await new Promise((r) => setTimeout(r, 100));
        const p0 = player.time;
        await new Promise((r) => setTimeout(r, 400));
        const held = { playing: player.playing, moved: player.time - p0 };
        await a.play();
        return { rate, held };
      });
      // Playwright's WebKit plays on at its own rate, whatever playbackRate
      // says: there the film is still held to the sound, and the pause
      // below is what shows the film follows it.
      sped = Math.abs(r.rate.sound - r.rate.wall) > 0.2;
      ok(Math.abs(r.rate.film - r.rate.sound) < 0.06 && (sped || browserName !== "chromium"),
        `film moved ${r.rate.film.toFixed(3)} s, sound ${r.rate.sound.toFixed(3)} s, in ${r.rate.wall.toFixed(3)} s at double speed`);
      ok(r.held.playing && Math.abs(r.held.moved) < 0.01, `with the sound paused under it the film moved ${r.held.moved.toFixed(3)} s`);
      await page.click("psanim-player .play");   // now the pause button
      const a = await state();
      await page.waitForTimeout(300);
      const b = await state();
      ok(!b.playing && b.paused && b.time === a.time && Math.abs(b.sound - a.sound) < 0.01, `after pause: ${JSON.stringify(a)} then ${JSON.stringify(b)}`);
      return `at double speed ${r.rate.film.toFixed(2)} s of film and ${r.rate.sound.toFixed(2)} s of sound in ${r.rate.wall.toFixed(2)} s` +
        `${sped ? "" : " (this browser's sound kept its own rate: another rate NOT VERIFIED here)"}; ` +
        `the sound paused under it, the film held; paused at ${b.time.toFixed(3)} s`;
    });
    if (problems.length) out.push({ name: name("no errors in the page"), ok: false, note: problems.join(" | ") });
  } catch (e) {
    out.push({ name: name("the page"), ok: false, note: String(e?.message ?? e).split("\n")[0] });
  } finally {
    await page.close();
  }
  return out;
}

/**
 * The player's soundtrack while its page is not seen (#872): the same page
 * with a silent soundtrack, no animation frames, and timers once a second,
 * as a hidden tab has them (a headless browser hides none, so the page is
 * made to be so). A film that ends stops its longer sound; one that loops
 * takes it round, whether it is longer than the film or as long; and seen
 * again, film and sound are together, and no cue passed meanwhile comes late.
 */
async function playerHiddenChecks(browser, url) {
  const out = reporting();
  const hide = () => {
    const frame = window.requestAnimationFrame.bind(window);
    const { setInterval: every, setTimeout: after } = window;
    let hidden = false;
    let waiting = [];
    window.requestAnimationFrame = (f) => frame((t) => { if (hidden) waiting.push(f); else f(t); });
    window.setTimeout = (f, ms = 0, ...rest) => after(f, hidden ? Math.max(ms, 1000) : ms, ...rest);
    window.setInterval = (f, ms, ...rest) => {
      let last = performance.now();
      return every(() => {
        if (hidden && performance.now() - last < 1000) return;
        last = performance.now();
        f(...rest);
      }, ms);
    };
    Object.defineProperty(document, "visibilityState", { get: () => (hidden ? "hidden" : "visible") });
    Object.defineProperty(document, "hidden", { get: () => hidden });
    window.hideThePage = (on) => {
      hidden = on;
      document.dispatchEvent(new Event("visibilitychange"));
      if (!on) for (const f of waiting.splice(0)) window.requestAnimationFrame(f);
    };
  };
  const FILM = 2;     // the page's film, in seconds
  const LATE = 1;     // how far past its end the sound may be heard (its events come about every 0.25 s; a busy machine is later)
  const cases = [
    { what: "a film that ends stops its longer soundtrack", query: "silent=60&once=1", ends: true },
    { what: "a film that loops takes its longer soundtrack round", query: "silent=60" },
    { what: "a film that loops takes a soundtrack as long as it round", query: `silent=${FILM}` },
  ];
  for (const { what, query, ends } of cases) {
    const name = `player with a soundtrack, not seen: ${what}, and is in step when seen again (#872)`;
    await started(name);
    const page = await (await browser.newContext({ viewport: { width: 700, height: 500 } })).newPage();
    const ok = (cond, msg) => { if (!cond) throw new Error(msg); };
    const state = () => page.evaluate(() => {
      const { player } = window.playerAudio;
      const a = player.audioElement;
      return { playing: player.playing, time: player.time, round: player.round, sound: a.currentTime, paused: a.paused, cues: player.soundStats?.played ?? 0 };
    });
    try {
      await page.addInitScript(hide);
      await page.goto(`${url}/web/test/player-audio.html?${query}`);
      await page.waitForFunction(() => window.playerAudio?.player.meta, null, { timeout: 15000 });
      await page.click("psanim-player .play");
      await page.waitForFunction(() => window.playerAudio.player.audioElement.currentTime > 1, null, { timeout: 5000 });
      await page.evaluate(() => window.hideThePage(true));
      const before = await state();
      let most = 0;
      const until = Date.now() + 6500;
      while (Date.now() < until) {
        most = Math.max(most, (await state()).sound);
        await new Promise((r) => setTimeout(r, 25));
      }
      const s = await state();
      ok(most < FILM + LATE, `the sound went on to ${most.toFixed(2)} s, the film is ${FILM} s: ${JSON.stringify(s)}`);
      if (ends) ok(!s.playing && s.paused && s.time === FILM, `it has not ended: ${JSON.stringify(s)}`);
      else ok(s.playing && !s.paused && s.round >= 2, `not 2 rounds in 6.5 s: ${JSON.stringify(s)}`);
      ok(s.cues === before.cues, `${s.cues - before.cues} cues played meanwhile`);
      await page.evaluate(() => window.hideThePage(false));
      const seen = await page.evaluate(async () => {
        const { player } = window.playerAudio;
        const a = player.audioElement;
        const at = performance.now();
        const cues = [];
        let [worst, n] = [0, 0];
        while (performance.now() - at < 1500) {
          await new Promise((r) => requestAnimationFrame(r));
          cues.push(player.soundStats?.played ?? 0);
          if (a.paused || a.ended || a.seeking || !player.playing) continue;
          worst = Math.max(worst, Math.abs(player.time - a.currentTime));
          n++;
        }
        return { worst, n, cues: cues.at(-1) };
      });
      const t = await state();
      if (ends) {
        ok(!t.playing && t.paused && t.time === FILM && t.sound === s.sound, `seen again, it went on: ${JSON.stringify(t)}`);
      } else {
        ok(t.playing && seen.n >= 10 && seen.worst < 0.06, `seen again, film and sound apart by up to ${seen.worst.toFixed(3)} s over ${seen.n} readings: ${JSON.stringify(t)}`);
        ok(seen.cues - s.cues <= 3, `${seen.cues - s.cues} cues in the 1.5 s after`);
      }
      out.push({ name, ok: true, note: `the sound was heard to ${most.toFixed(2)} s at most${ends ? "" : `, ${s.round} rounds; then apart by at most ${(seen.worst * 1000).toFixed(1)} ms over ${seen.n} readings`}` });
    } catch (e) {
      out.push({ name, ok: false, note: String(e?.message ?? e).split("\n")[0] });
    } finally {
      await page.close();
    }
  }
  return out;
}

class NotRun extends Error {}

async function run(name, url) {
  const test = `${url}/test.html?run=${++runId}&browser=${name}`;
  if (playgroundOnly && !["chromium", "firefox", "webkit"].includes(name)) {
    throw new NotRun("--playground-only runs in Playwright's browsers only");
  }
  if (name === "safari") {
    const wait = reported(120_000);
    try {
      execFileSync("open", ["-a", "Safari", test]);
    } catch (e) {
      wait.catch(() => {});
      throw new NotRun(e.message);
    }
    return wait;
  }
  if (name === "url") {
    console.log(`open ${test} in a browser`);
    return reported(600_000);
  }
  const require = createRequire(process.env.PLAYWRIGHT_DIR ? join(process.env.PLAYWRIGHT_DIR, "x.js") : import.meta.url);
  const playwright = require(process.env.PLAYWRIGHT_DIR ?? "playwright");
  let browser;
  try {
    browser = await playwright[name].launch();
  } catch (e) {
    throw new NotRun(e.message);
  }
  try {
    let r = { ua: "(the page checks were not run)", results: [] };
    if (!playgroundOnly) {
      const page = await (await browser.newContext({ viewport: { width: 400, height: 400 } })).newPage();
      const wait = reported(120_000);
      wait.catch(() => {});   // handled below, unless goto throws first
      await started("the page checks (each prints its own start and result)");
      await page.goto(test);
      r = await wait;
      r.results.push(...(await group("the visualizer page (#435)", () => vizPageChecks(browser, url))));
      r.results.push(...(await group("the hit-region checks, main and worker thread (#78)", () => hitChecks(browser, url))));
      r.results.push(...(await group("the screen reader checks, main and worker thread (#78)", () => wordsChecks(browser, url, name))));
      if (name === "chromium") r.results.push(...(await group("the sound checks (#477)", () => soundChecks(browser, url))));
      if (name === "chromium" || name === "webkit") {
        r.results.push(...(await group("the cold sound check (#579)", () => soundColdCheck(browser, url, name))));
      }
      for (const thread of ["main", "worker"]) {
        r.results.push(...(await group(`the player's soundtrack checks, ${thread} thread (#197)`, () => playerAudioChecks(browser, url, name, thread))));
      }
      r.results.push(...(await group("the player's soundtrack while its page is not seen (#872)", () => playerHiddenChecks(browser, url))));
    }
    if (playground) {
      r.results.push(...(await group("the playground checks (#457)", () => playgroundChecks(browser, url, name))));
    }
    r.results.push(...(await group("the export checks (#7)", () => exportChecks(browser, url, name))));
    r.results.push(...(await group("the export from a player with a soundtrack (#722)", () => playerExportChecks(browser, url, name))));
    r.version = `${name} ${browser.version()}`;
    return r;
  } finally {
    await browser.close();
  }
}

/** Exit with `code` once what was written to stdout and stderr has gone:
 * `process.exit` drops what a pipe has not taken yet, so the last lines
 * were lost when piped into grep or tail (#649). A write's callback comes
 * once the earlier writes are out, or with the error of a reader that has
 * closed. */
async function exit(code) {
  await Promise.all([process.stdout, process.stderr].map((s) => new Promise((r) => s.write("", r))));
  process.exit(code);
}

const args = process.argv.slice(2);
let playground = null;
let playgroundOnly = false;
let exportExpect = null;
let soundExpect = false;
let exportColourOff = [];
const wanted = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--playground") playground = resolve(args[++i] ?? "");
  else if (args[i] === "--playground-only") playgroundOnly = true;
  else if (args[i] === "--export-expect") exportExpect = (args[++i] ?? "").split(",").filter(Boolean);
  else if (args[i] === "--sound-expect") soundExpect = true;
  else if (args[i] === "--export-colour-off") exportColourOff = (args[++i] ?? "").split(",").filter(Boolean);
  else wanted.push(args[i]);
}
if (playgroundOnly && !playground) {
  console.error("--playground-only needs --playground DIR (scripts/playground_check.py --site DIR makes it)");
  await exit(2);
}
const names = wanted.length ? wanted : ["chromium", "firefox", "webkit"];
const server = await serve();
const url = `http://127.0.0.1:${server.address().port}`;
let failed = 0;
let ran = 0;
for (const name of names) {
  let r;
  who = name;
  try {
    r = await run(name, url);
  } catch (e) {
    if (e instanceof NotRun) {
      console.log(`${name}: NOT RUN: ${String(e.message).split("\n")[0]}`);
    } else {
      // It started but did not finish its checks: that is a failure.
      console.log(`${name}: FAIL: ${String(e.message).split("\n")[0]}`);
      failed++;
    }
    continue;
  }
  ran++;
  console.log(`${r.version ?? name}\n  ${r.ua}`);
  for (const c of r.results) {
    judge(c);
    console.log(`  ${c.ok ? "ok  " : "FAIL"} ${c.name}${c.note ? `: ${c.note}` : ""}`);
    if (!c.ok) failed++;
  }
  const none = r.results.filter((c) => c.ok && unverified(c)).length;
  if (none) console.log(`  ${none} of ${r.results.length} checks NOT VERIFIED: passed with nothing checked (--sound-expect fails them)`);
}
server.close();
await exit(failed ? 1 : ran ? 0 : 2);
