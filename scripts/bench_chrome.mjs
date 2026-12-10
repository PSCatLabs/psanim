// Frame time of the pachinko widgets in a browser, beside the same `psanim bench` on this machine (#392).
//
//   scripts/build_wasm.sh && cargo build --release -p psanim-cli
//   PLAYWRIGHT_DIR=<folder of the playwright package> node scripts/bench_chrome.mjs --runs 3 --json out.json
//
// For each game (widgets/pachinko.ps "Starfall", widgets/abyss.ps) and each stream (the knob held for
// ever, at its own pace: `default`; or one that keeps about 30 balls on the board: `dense`) it holds
// a <psanim-widget time="run" fps="30"> in Playwright's headless Chromium, with its engine in the
// widget's Worker, and records, for every frame the widget draws, the time the engine took in the
// Worker (the `ms` of drawFrame: the steps and the render, not putImageData) and the page's own
// time for the call (the round trip). It records the page's animation-frame gaps over the same
// window. Then it runs `psanim bench` on the same program and parameters (-j 1, same scale, the
// same movie window), so each round has a Chrome figure and a native one a few seconds apart.
// Rounds interleave: every configuration once, then again, so a loaded machine's drift shows in
// the spread. An untimed pass first prints the balls in play (the world's count) and in hand, in
// the browser and natively, from a copy of the program that prints them.
//
// Options (all optional):
//   --runs N        rounds (3)         --frames N   timed frames per run (600)
//   --from S        movie seconds to run before timing starts (10)
//   --games a,b     pachinko,abyss     --streams a,b   default,dense
//   --scale F       pixels per canvas unit, in both arms (1)
//   --bin PATH      the psanim CLI (target/release/psanim)
//   --wasm A[,B]    the module(s) the widget loads (web/psanim.wasm; paths from the repository's root, as
//                   --bin). Two or more: each round runs every configuration once with each module in
//                   turn (the order turned about each round), in the same browser, then natively, so two
//                   builds are compared under the same conditions (#465)
//   --no-balls      skip the untimed pass that counts the balls
//   --json FILE     write every figure there
// A dense stream: Starfall's `Interval` param; Abyss has none, so the script patches the machine's
// /Launcher in a copy, and fails if the text does not match.
import { createServer } from "node:http";
import { readFile, writeFile, mkdtemp } from "node:fs/promises";
import { existsSync, rmSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { extname, join, normalize, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const argv = process.argv.slice(2);
const opt = (name, dflt) => { const i = argv.indexOf("--" + name); return i >= 0 ? argv[i + 1] : dflt; };
const RUNS = Number(opt("runs", 3));
const FRAMES = Number(opt("frames", 600));
const FROM = Number(opt("from", 10));
const SCALE = Number(opt("scale", 1));
const BIN = resolve(root, opt("bin", "target/release/psanim"));
const WASMS = opt("wasm", "web/psanim.wasm").split(",").map((p) => resolve(root, p));
for (const w of WASMS) if (!existsSync(w)) throw new Error(`--wasm: no file ${w}`);
const GAMES = opt("games", "pachinko,abyss").split(",");
const STREAMS = opt("streams", "default,dense").split(",");
const FPS = 30;
// The dense stream's seconds between balls, found by counting the balls on the board over the timed
// window (the untimed pass below prints them): 0.1 puts about 29 balls on Starfall's board. Abyss's
// board has more in its way, and needs 0.07, which empties the 100 balls in hand within the window,
// so it starts with 1000.
const DENSE = { pachinko: { interval: 0.1 }, abyss: { interval: 0.07, start: 1000 } };

const types = { ".html": "text/html", ".js": "text/javascript", ".wasm": "application/wasm", ".ps": "text/plain", ".json": "application/json" };
const sh = (cmd, args) => { try { return execFileSync(cmd, args, { encoding: "utf8" }).trim(); } catch { return "?"; } };
const q = (xs, p) => xs.length ? xs[Math.min(xs.length - 1, Math.round((xs.length - 1) * p))] : NaN;
const stats = (xs) => {
  const s = [...xs].sort((a, b) => a - b);
  return { n: s.length, min: q(s, 0), median: q(s, 0.5), mean: s.reduce((a, b) => a + b, 0) / (s.length || 1), p95: q(s, 0.95), max: q(s, 1) };
};

// ---- the programs: one text each, written out for both arms, plus a printing copy for the ball counts.
const SCENE = "/scene { m pachinkoscene } def";
const PROBE = "/scene { m pachinkoscene (B ) print now =only ( ) print m /World get worldcount =only ( ) print " +
  "m /Hand get =only ( ) print m /Tray known { m /Tray get dup null eq { pop 0 } { worldcount } ifelse } { 0 } ifelse = } def";
const dir = await mkdtemp(join(tmpdir(), "bench-chrome-"));
process.on("exit", () => rmSync(dir, { recursive: true, force: true }));   // whatever fails, from here on
const configs = [];
for (const game of GAMES) {
  const text = await readFile(join(root, "widgets", game + ".ps"), "utf8");
  for (const stream of STREAMS) {
    let body = text;
    const params = { Auto: 1 };
    if (stream === "dense") {
      if (game === "abyss") {
        const at = "/Auto auto /Seed 7";
        if (!body.includes(at)) throw new Error("abyss.ps changed: the dense variant's patch point is gone");
        body = body.replace(at, `${at} /Launcher << /Interval ${DENSE.abyss.interval} >>`);
        params.Start = DENSE.abyss.start;
      } else {
        params.Interval = DENSE.pachinko.interval;
      }
    }
    if (!body.includes(SCENE)) throw new Error(`${game}.ps changed: no "${SCENE}" to probe`);
    const name = `${game}-${stream}`;
    await writeFile(join(dir, name + ".ps"), body);
    await writeFile(join(dir, name + "-probe.ps"), body.replace(SCENE, PROBE));
    configs.push({ name, game, stream, params, file: join(dir, name + ".ps"), probe: join(dir, name + "-probe.ps") });
  }
}
const cliParams = (p) => Object.entries(p).flatMap(([k, v]) => ["--param", `${k}=${v}`]);

// ---- the server: web/ for the widget, the programs, the harness page, and a result drop.
const harness = `<!doctype html><meta charset="utf-8"><title>bench</title><body style="margin:0;background:#111">
<script type="module">
import "/web/widget.js";
const cfg = JSON.parse(new URLSearchParams(location.search).get("cfg"));
const until = async (f, ms) => { const end = performance.now() + ms; while (performance.now() < end) { if (f()) return true; await new Promise((r) => setTimeout(r, 20)); } return false; };
const gaps = []; let last = 0, on = true;
const raf = (t) => { if (on) { if (last) gaps.push([t, t - last]); last = t; requestAnimationFrame(raf); } };
requestAnimationFrame(raf);
const prints = [];
const w = document.createElement("psanim-widget");
w.setAttribute("src", "/prog/" + cfg.file);
w.setAttribute("time", "run");
w.setAttribute("fps", String(cfg.fps));
w.setAttribute("scale", String(cfg.scale));
w.setAttribute("params", JSON.stringify(cfg.params));
w.setAttribute("timeout", "20000");
w.setAttribute("wasm", location.origin + "/arm/" + cfg.arm + "/psanim.wasm");
w.style.width = "300px";
w.addEventListener("psanim-print", (e) => { if (e.detail?.phase === "frame") for (const l of String(e.detail.text).split("\\n")) if (l.startsWith("B ")) prints.push(l); });
let error = null;
w.addEventListener("psanim-error", (e) => { error = e.detail?.message ?? JSON.stringify(e.detail); });
document.body.append(w);
const rec = [];
let wrapped = false;
const wrap = () => {
  const d = w.driver;
  if (!d || wrapped) return;
  wrapped = true;
  const orig = d.frame.bind(d);
  // The same promise comes back (the element's timeout reads \`begun\` off it); a side branch records.
  d.frame = (at, ...rest) => {
    const t0 = performance.now();
    const p = orig(at, ...rest);
    p.then((r) => rec.push({ at, ms: r.ms, slept: r.slept, round: performance.now() - t0, wall: t0 }), () => {});
    return p;
  };
};
const timed = () => rec.filter((r) => !r.slept && r.at >= cfg.from).length;
const ok = await until(() => { wrap(); return error || (wrapped && timed() >= cfg.frames); }, cfg.limitMs);
on = false;
await fetch("/result", { method: "POST", body: JSON.stringify({ id: cfg.id, ok: ok && !error, error, rec, gaps, prints,
  thread: w.thread, meta: w.meta, pixelWidth: w.canvas?.width, ua: navigator.userAgent, isolated: crossOriginIsolated }) });
</script></body>`;

let onResult = () => {};
const server = createServer(async (req, res) => {
  const url = new URL(req.url, "http://x");
  if (url.pathname === "/bench.html") { res.writeHead(200, { "content-type": "text/html" }); return res.end(harness); }
  if (url.pathname === "/result" && req.method === "POST") {
    let body = "";
    for await (const c of req) body += c;
    res.writeHead(204); res.end();
    return onResult(JSON.parse(body));
  }
  const arm = url.pathname.match(/^\/arm\/(\d+)\/psanim\.wasm$/);
  if (arm && WASMS[+arm[1]]) {
    res.writeHead(200, { "content-type": "application/wasm" });
    return res.end(await readFile(WASMS[+arm[1]]));
  }
  const inProg = url.pathname.startsWith("/prog/");
  const base = inProg ? dir : join(root, "web");
  const path = normalize(join(base, inProg ? url.pathname.slice(6) : url.pathname.replace(/^\/web\//, "")));
  if (!path.startsWith(base + sep)) { res.writeHead(404); return res.end(); }
  try {
    const body = await readFile(path);
    res.writeHead(200, { "content-type": types[extname(path)] ?? "application/octet-stream" });
    res.end(body);
  } catch { res.writeHead(404); res.end(); }
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const origin = `http://127.0.0.1:${server.address().port}`;

const require = createRequire(process.env.PLAYWRIGHT_DIR ? join(process.env.PLAYWRIGHT_DIR, "x.js") : import.meta.url);
const playwright = require(process.env.PLAYWRIGHT_DIR ?? "playwright");
const browser = await playwright.chromium.launch();
const browserVersion = browser.version();
let seq = 0;

/** One run of a configuration in a fresh page; `file` is the program to run. */
async function inBrowser(c, file, frames, limitMs, arm = 0) {
  const id = ++seq;
  const cfg = { id, file, params: c.params, scale: SCALE, fps: FPS, from: FROM, frames, limitMs, arm };
  const got = new Promise((resolve, reject) => {
    const timer = setTimeout(() => reject(new Error("no result")), limitMs + 30000);
    onResult = (r) => { clearTimeout(timer); resolve(r); };
  });
  const page = await (await browser.newContext({ viewport: { width: 400, height: 500 } })).newPage();
  const problems = [];
  page.on("pageerror", (e) => problems.push(e.message));
  await page.goto(`${origin}/bench.html?cfg=${encodeURIComponent(JSON.stringify(cfg))}`);
  const r = await got;
  await page.context().close();
  if (!r.ok || problems.length) throw new Error(`${c.name}: ${r.error ?? problems.join("; ") ?? "did not finish"}`);
  if (r.thread !== "worker") throw new Error(`${c.name}: ran on thread ${r.thread}, not in a Worker`);
  if (r.pixelWidth !== Math.round(300 * SCALE)) throw new Error(`${c.name}: canvas is ${r.pixelWidth} px wide`);
  return r;
}

/** The figures of a run: engine time in the Worker over the timed frames, and the page's side. */
function summarize(r, frames) {
  const all = r.rec.filter((x) => !x.slept && x.at >= FROM).slice(0, frames);
  const contiguous = all.filter((x, i) => i > 0 && x.at - all[i - 1].at < 1.5 / FPS + 1e-9);
  const t0 = all[0].wall, t1 = all[all.length - 1].wall + all[all.length - 1].round;
  const gaps = r.gaps.filter(([t]) => t >= t0 && t <= t1).map(([, g]) => g);
  const distinct = [...new Set(all.map((x) => x.ms))].sort((a, b) => a - b);
  return {
    frames: all.length, skipped_frames: Math.round((all[all.length - 1].at - all[0].at) * FPS) + 1 - all.length,
    engine_ms: stats(all.map((x) => x.ms)), engine_ms_unskipped: stats(contiguous.map((x) => x.ms)),
    round_trip_ms: stats(all.map((x) => x.round)),
    raf_gap_ms: { ...stats(gaps), over_20ms: gaps.filter((g) => g > 20).length },
    distinct_values: distinct.slice(0, 8).map((v) => +v.toFixed(4)),
    distinct_ms: distinct.length,
  };
}

function nativeBench(c) {
  const first = Math.ceil(FROM * FPS - 1e-9);
  const out = execFileSync(BIN, ["bench", c.file, ...cliParams(c.params), "--scale", String(SCALE), "--from", String(FROM),
    "--count", String(FRAMES), "-j", "1", "--json"], { encoding: "utf8", maxBuffer: 1 << 26 });
  const j = JSON.parse(out.trim().split("\n").pop());
  if (j.first_frame !== first || j.frames_timed !== FRAMES) throw new Error(`native window is ${j.first_frame} +${j.frames_timed}`);
  return { ...j.frame_ms, load_ms: j.load_ms, width: j.width };
}

function nativeBalls(c) {
  // The program's prints come on stderr or stdout; take both.
  const r = spawnSync(BIN, ["render", c.probe, ...cliParams(c.params), "--scale", String(SCALE), "--from", String(FROM),
    "--to", String(FROM + FRAMES / FPS), "-o", join(dir, c.name + "-frames"), "-q"], { encoding: "utf8", maxBuffer: 1 << 26 });
  if (r.status !== 0) throw new Error(`${c.name}: psanim render failed: ${r.stderr}`);
  return r.stdout + "\n" + r.stderr;
}
const balls = (lines) => {
  const rows = lines.filter((l) => l.startsWith("B ")).map((l) => l.split(/\s+/).slice(1).map(Number)).filter((r) => r[0] >= FROM);
  const col = (i) => stats(rows.map((r) => r[i]));
  return { frames: rows.length, in_play: col(1), in_hand: col(2), tray: col(3) };
};

const env = {
  machine: sh("sysctl", ["-n", "machdep.cpu.brand_string"]), cores: sh("sysctl", ["-n", "hw.ncpu"]),
  memory_gb: Math.round(Number(sh("sysctl", ["-n", "hw.memsize"])) / 2 ** 30), os: `${sh("sw_vers", ["-productName"])} ${sh("sw_vers", ["-productVersion"])}`,
  rustc: sh("rustc", ["-V"]), browser: `Chromium ${browserVersion}, Playwright ${playwright.version ?? require(join(process.env.PLAYWRIGHT_DIR ?? "playwright", "package.json")).version}`,
  node: process.version, commit: sh("git", ["-C", root, "rev-parse", "--short", "HEAD"]),
  wasm: WASMS.map((w) => ({ path: w, bytes: Number(sh("stat", ["-f", "%z", w])) })), bin: BIN, scale: SCALE, from: FROM, frames: FRAMES, fps: FPS,
};
const load = () => sh("sysctl", ["-n", "vm.loadavg"]).replace(/[{}]/g, "").trim();
console.error(JSON.stringify(env));

const results = { env, balls: {}, runs: [] };
try {
  // Untimed: the balls on the board and in hand, in the browser and natively.
  for (const c of argv.includes("--no-balls") ? [] : configs) {
    const b = await inBrowser(c, c.name + "-probe.ps", FRAMES, 180000);
    results.balls[c.name] = { browser: balls(b.prints), native: balls(nativeBalls(c).split("\n")) };
    console.error(c.name, "balls", JSON.stringify(results.balls[c.name].browser.in_play), "native", JSON.stringify(results.balls[c.name].native.in_play));
  }
  for (let round = 1; round <= RUNS; round++) {
    for (const c of configs) {
      const l0 = load();
      const chromes = [];
      const order = WASMS.map((_, k) => k);
      if (round % 2 === 0) order.reverse();
      for (const arm of order) chromes[arm] = summarize(await inBrowser(c, c.name + ".ps", FRAMES, 180000, arm), FRAMES);
      const native = nativeBench(c);
      const [chrome, ...others] = chromes;
      results.runs.push({ round, config: c.name, load_before: l0, load_after: load(), chrome, native, ...(others.length ? { chrome_arms: chromes } : {}) });
      const show = (x) => `${x.engine_ms.median.toFixed(2)} ms (p95 ${x.engine_ms.p95.toFixed(2)}, max ${x.engine_ms.max.toFixed(1)}, ${x.skipped_frames} skipped)`;
      console.error(`round ${round} ${c.name}: chrome ${chromes.map(show).join(" | ")}, native ${native.median.toFixed(2)} ms; load ${l0}`);
    }
  }
} finally {
  await browser.close().catch(() => {});
  server.close();
}
if (opt("json")) await writeFile(opt("json"), JSON.stringify(results, null, 1));
console.log(JSON.stringify(results));
