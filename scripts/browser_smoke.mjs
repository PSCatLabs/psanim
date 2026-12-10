// Smoke test of <psanim-player> in real browsers: the Worker, printed output,
// the time budget, an error's text, the main-thread fallback, `src` with
// autoplay, and removing and re-adding the element. And, with --playground,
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
import { createServer } from "node:http";
import { readFile } from "node:fs/promises";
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
const PRINTS = `%!PS
<< /Size [160 90] /Duration 4 /FPS 30 >> animation
(setup line) =
/scene { (t=) print now 100 mul round 100 div =
  0.2 0.5 0.9 setrgbcolor 0 0 160 90 rectfill 1 1 1 setrgbcolor 20 20 60 40 rectfill } def`;

// The page: it runs every check, then posts { ua, results: [{ name, ok, note }] } to /report.
const page = `<!doctype html><meta charset="utf-8"><title>psanim browser smoke</title>
<body style="margin:0;background:#222;color:#ccc;font:14px sans-serif"><p id="status">running</p>
<script type="module">
import "/web/player.js";
const PROGRAMS = ${JSON.stringify({ SLOW, BROKEN, PRINTS })};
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
const check = async (name, fn) => {
  try { results.push({ name, ok: true, note: (await fn()) ?? "" }); }
  catch (e) { results.push({ name, ok: false, note: String(e?.message ?? e).split("\\n")[0] }); }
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

await check("no uncaught errors in the page", async () => { ok(logs.length === 0, logs.join(" | ")); });

fresh();
document.getElementById("status").textContent = results.every((r) => r.ok) ? "all passed" : "FAILED";
document.body.append(Object.assign(document.createElement("pre"), { textContent: results.map((r) => (r.ok ? "ok   " : "FAIL ") + r.name + (r.note ? ": " + r.note : "")).join("\\n") }));
await report(results);
</script></body>`;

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
    if (url.pathname === "/prints.ps") {
      res.writeHead(200, { "content-type": "text/plain" });
      return res.end(PRINTS);
    }
    if (url.pathname === "/report" && req.method === "POST") {
      let body = "";
      for await (const chunk of req) body += chunk;
      res.writeHead(204);
      res.end();
      const r = JSON.parse(body);
      return String(r.run) === String(runId) ? onReport(r) : undefined;
    }
    // The playground page and what it loads (scripts/playground_check.py --site DIR).
    const inSite = playground && url.pathname.startsWith("/site/");
    const base = inSite ? playground : join(root, "web");
    const path = inSite ? normalize(join(playground, url.pathname.slice("/site/".length))) : normalize(join(root, url.pathname));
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
  const out = [{ name: "the playground lists library examples", ok: titles.length > 0, note: `${titles.length} of them` }];
  for (const title of titles) {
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
      await page.goto(test);
      r = await wait;
    }
    if (playground) {
      r.results.push(...(await playgroundChecks(browser, url, name)));
    }
    r.version = `${name} ${browser.version()}`;
    return r;
  } finally {
    await browser.close();
  }
}

const args = process.argv.slice(2);
let playground = null;
let playgroundOnly = false;
const wanted = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--playground") playground = resolve(args[++i] ?? "");
  else if (args[i] === "--playground-only") playgroundOnly = true;
  else wanted.push(args[i]);
}
if (playgroundOnly && !playground) {
  console.error("--playground-only needs --playground DIR (scripts/playground_check.py --site DIR makes it)");
  process.exit(2);
}
const names = wanted.length ? wanted : ["chromium", "firefox", "webkit"];
const server = await serve();
const url = `http://127.0.0.1:${server.address().port}`;
let failed = 0;
let ran = 0;
for (const name of names) {
  let r;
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
    console.log(`  ${c.ok ? "ok  " : "FAIL"} ${c.name}${c.note ? `: ${c.note}` : ""}`);
    if (!c.ok) failed++;
  }
}
server.close();
process.exit(failed ? 1 : ran ? 0 : 2);
