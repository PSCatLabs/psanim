#!/usr/bin/env node
// `psanim watch` as a person uses it (#748): the real program, serving a
// film that is saved while its page is open in a headless browser. The
// server's side is tested in crates/psanim-cli/tests/watch.rs; the page's
// script runs only here.
//
//   cargo build --release
//   node scripts/watch_smoke.mjs [--psanim FILE] [chromium|firefox|webkit ...]
//   node scripts/watch_smoke.mjs --prove [--only TEXT] [chromium]
//
// It needs ffmpeg and ffprobe (the soundtrack), and the `playwright`
// package, or PLAYWRIGHT_DIR=<its folder>, as scripts/browser_smoke.mjs.
// With no names it runs chromium, which is what CI's `watch-smoke` job
// runs. A browser that cannot start is reported as NOT RUN. Exits 1 if
// anything failed, 2 if nothing ran.
//
// `--prove` tests the test: it breaks the page's script in one place at a
// time (BREAKS below), on its way to the browser, and expects the checks
// named there to fail. It takes some ten minutes (`--only` takes the
// breaks whose names hold a text); run it after changing either.
//
// Every wait is for something to come true, for up to WAIT ms: nothing
// here says how fast. A machine that is slow makes it late, not wrong.

import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const args = process.argv.slice(2);
const prove = args.includes("--prove");
// Only the breaks whose names hold this text.
const only = args.includes("--only") ? args.splice(args.indexOf("--only"), 2)[1] : "";
const at = args.indexOf("--psanim");
const root = fileURLToPath(new URL("..", import.meta.url));
const psanim = at >= 0 ? args.splice(at, 2)[1] : join(root, "target/release/psanim");
const names = args.filter((a) => !a.startsWith("--"));
const WAIT = Number(process.env.WATCH_SMOKE_WAIT ?? (prove ? 15_000 : 60_000));

const dir = mkdtempSync(join(tmpdir(), "psanim-watch-smoke-"));
const started = performance.now();
const say = (line) => console.log(`[${((performance.now() - started) / 1000).toFixed(1).padStart(5)} s] ${line}`);
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

// --- The film ---

const FPS = 30;
const SECONDS = 4;
const FRAMES = FPS * SECONDS;

/** A film whose pictures say which they are: a white column at x = the
 * frame's number, over one colour. */
const film = (colour, more = "") => `%!PS
<< /Size [${FRAMES} 40] /Duration ${SECONDS} /FPS ${FPS} >> animation
/scene {
  ${colour} setrgbcolor 0 0 ${FRAMES} 40 rectfill
  1 setgray now ${FPS} mul round 0 1 40 rectfill
  ${more}
} def
`;
const RED = "1 0 0";
const GREEN = "0 1 0";
const BLUE = "0 0 1";

/** The same film as a simulation whose step sounds at these frames, each
 * time at another gain, which tells them apart: 1 for the first. */
const BEATS = [15, 45, 75, 105];
const sounding = (colour, { first = 1, beats = BEATS, step = "" } = {}) =>
  film(colour)
    .replace(" animation", ` /StepRate ${FPS} >> animation`)
    .replace(">> /StepRate", "/StepRate") +
  `/n 0 def
/step {
  ${step}
  /n n 1 add def
  ${beats.map((k, i) => `n ${k} eq { /tone << /Gain ${(first + i) / 10} /Length ${i ? 0.05 : 1.5} >> sound } if`).join("\n  ")}
} def
`;

/** A quiet tone, as long as the film. */
function tone() {
  const rate = 8000;
  const n = rate * SECONDS;
  const b = Buffer.alloc(44 + n * 2);
  b.write("RIFF", 0);
  b.writeUInt32LE(36 + n * 2, 4);
  b.write("WAVEfmt ", 8);
  b.writeUInt32LE(16, 16);
  b.writeUInt16LE(1, 20);
  b.writeUInt16LE(1, 22);
  b.writeUInt32LE(rate, 24);
  b.writeUInt32LE(rate * 2, 28);
  b.writeUInt16LE(2, 32);
  b.writeUInt16LE(16, 34);
  b.write("data", 36);
  b.writeUInt32LE(n * 2, 40);
  for (let i = 0; i < n; i++) b.writeInt16LE(Math.round(3000 * Math.sin((2 * Math.PI * 220 * i) / rate)), 44 + i * 2);
  const file = join(dir, "tone.wav");
  writeFileSync(file, b);
  return file;
}

// --- The program and its page ---

class Failed extends Error {}
const must = (ok, message) => {
  if (!ok) throw new Failed(message);
};

/** Before the page's own script: keep the sounds it makes, which are in no
 * document, where the checks can look at them. */
function spy(fps) {
  const Real = window.Audio;
  window.__audio = [];
  window.Audio = function (...a) {
    const e = new Real(...a);
    window.__audio.push(e);
    return e;
  };
  // And each sound of a step: which (by its gain), when it was handed over
  // and when it starts, and at what frame the film will be then.
  window.__steps = [];
  window.__cut = 0;
  // The round it is in: how often the slider has gone back by half the
  // film (at a stall it goes back a little).
  window.__round = 0;
  let last = 0;
  const look = () => {
    const scrub = document.getElementById("scrub");
    const k = Number(scrub?.value ?? 0);
    if (last - k > Number(scrub?.max ?? 0) / 2) window.__round += 1;
    last = k;
    requestAnimationFrame(look);
  };
  requestAnimationFrame(look);
  // Heard: come to its start before it was cut.
  window.__begun = (n) => window.__steps.slice(n).filter((s) => s.when <= (s.cut ?? window.__player.currentTime));
  // An output as slow on every machine: what is started is heard so much
  // later.
  Object.defineProperty(AudioContext.prototype, "outputLatency", { get: () => 0.06 });
  const { connect } = AudioNode.prototype;
  const { start } = AudioBufferSourceNode.prototype;
  const { stop } = AudioScheduledSourceNode.prototype;
  AudioNode.prototype.connect = function (to, ...rest) {
    this.__to = to;
    return connect.call(this, to, ...rest);
  };
  AudioBufferSourceNode.prototype.start = function (when = 0, ...rest) {
    window.__player = this.context;
    const frame = Number(document.getElementById("scrub").value) + Math.round((when - this.context.currentTime) * fps);
    const which = Math.round(this.__to.gain.value * 10);
    this.__step = { which, frame, round: window.__round, at: this.context.currentTime, when, seconds: this.buffer.duration, lasts: Math.min(this.buffer.duration, rest[1] ?? Infinity) };
    window.__steps.push(this.__step);
    return start.call(this, when, ...rest);
  };
  AudioScheduledSourceNode.prototype.stop = function (...rest) {
    window.__cut += 1;
    if (this.__step) this.__step.cut ??= this.context.currentTime;
    return stop.call(this, ...rest);
  };
}

/** Watch a film saved as `text` in a page of `browser`, and give `body` the
 * two; `edit` changes the page's script on its way, and `frames` and
 * `voices` are given each request for one. */
async function watching(browser, { text, flags = [], edit, frames, voices }, body) {
  const file = join(dir, "film.ps");
  writeFileSync(file, text);
  const p = spawn(psanim, ["watch", file, "--port", "0", "--json", ...flags], { stdio: ["ignore", "pipe", "pipe"] });
  let out = "";
  let err = "";
  p.stdout.on("data", (d) => (out += d));
  p.stderr.on("data", (d) => (err += d));
  const gone = new Promise((done) => {
    p.on("exit", (code, signal) => done(`${code ?? signal}`));
    p.on("error", (e) => done(e.message));
  });
  const context = await browser.newContext({ viewport: { width: 700, height: 500 } });
  let said;
  try {
    let ended = null;
    gone.then((how) => (ended = how));
    while (!out.includes("\n")) {
      if (ended !== null) throw new Failed(`psanim watch ended (${ended}): ${err}`);
      await sleep(20);
    }
    const { url } = JSON.parse(out.split("\n")[0]);
    const page = await context.newPage();
    const wrong = [];
    page.on("pageerror", (e) => wrong.push(e.message));
    page.on("console", (m) => {
      if (m.type() === "error") wrong.push(m.text());
    });
    await page.addInitScript(spy, FPS);
    if (edit) {
      await page.route("**/page.js", async (route) => {
        const response = await route.fetch();
        await route.fulfill({ response, body: edit(await response.text()) });
      });
    }
    if (frames) await page.route(/\/frame\?/, frames);
    if (voices) await page.route(/\/voice\?/, voices);
    const w = new Watched(page, file);
    try {
      await page.goto(url);
      said = await body(w);
    } catch (e) {
      const text = await page.locator("body").innerText().catch(() => "");
      throw new Failed(`${e.message}\n    the page: ${JSON.stringify(text)}${wrong.length ? `\n    its errors: ${wrong.join("; ")}` : ""}${err ? `\n    psanim said: ${err}` : ""}`);
    }
    must(wrong.length === 0, `errors in the page: ${wrong.join("; ")}`);
  } finally {
    await context.close();
    p.kill("SIGINT");
    // Ctrl-C ends it; the time limit is only so that a hang is reported.
    const how = await Promise.race([gone, sleep(WAIT).then(() => "hung")]);
    if (how === "hung") {
      p.kill("SIGKILL");
      throw new Failed("psanim watch did not end at Ctrl-C");
    }
  }
  return said;
}

class Watched {
  constructor(page, file) {
    this.page = page;
    this.file = file;
  }

  save(text) {
    writeFileSync(this.file, text);
  }

  text(id) {
    return this.page.locator(`#${id}`).textContent();
  }

  /** What is on the canvas: the frame its white column names, and the
   * colour under it as "r g b"; null before there is a picture. */
  picture() {
    return this.page.evaluate((width) => {
      const c = document.getElementById("picture");
      if (c.width === 1) return null;
      const d = c.getContext("2d").getImageData(0, c.height >> 1, c.width, 1).data;
      const at = (x) => [d[x * 4], d[x * 4 + 1], d[x * 4 + 2]].map((v) => (v > 127 ? 1 : 0)).join(" ");
      const step = c.width / width;
      let frame = -1;
      for (let k = 0; k < width; k++) if (at(Math.floor((k + 0.5) * step)) === "1 1 1") frame = k;
      return { frame, colour: at(Math.floor((frame === 0 ? 1.5 : 0.5) * step)) };
    }, FRAMES);
  }

  /** The soundtrack that plays, or the newest that has been asked for. */
  sound() {
    return this.page.evaluate(() => {
      const a = window.__audio.findLast((e) => !e.paused) ?? window.__audio.at(-1);
      return a ? { paused: a.paused, ended: a.ended, at: a.currentTime, seconds: a.duration } : null;
    });
  }

  /** The sounds of the step so far, or from the `n`th on. */
  steps(n = 0) {
    return this.page.evaluate((from) => window.__steps.slice(from), n);
  }

  /** Play on until sound `which` of those from the `n`th on is handed over,
   * or has `begun`, and pause there and then. The longest the page was held
   * up meanwhile, in ms. */
  async playTo(n, which, begun) {
    const gap = await this.page.evaluate(async ({ n, which, begun, wait }) => {
      const play = document.getElementById("play");
      const from = performance.now();
      let last = from;
      let gap = 0;
      play.click();
      for (;;) {
        const now = await new Promise(requestAnimationFrame);
        gap = Math.max(gap, now - last);
        last = now;
        const list = begun ? window.__begun?.(n) ?? [] : window.__steps.slice(n);
        const here = list.some((s) => s.which === which);
        if (!here && now - from < wait) continue;
        play.click();
        return here ? gap : null;
      }
    }, { n, which, begun, wait: WAIT });
    must(gap !== null, `waited ${WAIT / 1000} s for sound ${which}: heard ${await this.heard(n)}`);
    return gap;
  }

  /** The sounds that have begun, from the `n`th handed over on. */
  async heard(n) {
    return (await this.page.evaluate((from) => window.__begun?.(from) ?? [], n)).map((s) => s.which).join();
  }

  /** Wait until sound `s` has begun: paused before, it would come again. */
  begun(s) {
    return this.until("the sound begins", () => this.page.evaluate((when) => window.__player.currentTime > when, s.when));
  }

  /** Play from frame `k`, before the first sound of a round, until `count`
   * sounds of the step have begun, with a pause of `rest` ms before each has
   * begun, after each but the last of a round, and at the start of a round:
   * they began each once and in order (`beats` of them in a round), whenever
   * the pauses came. With `every`, it pauses each time it has played for so
   * many ms too: between two pictures that are late. */
  async pausing(k, count, beats, rest, every = Infinity) {
    const attempt = () => this.page.evaluate(async ({ count, beats, rest, every, wait }) => {
      const play = document.getElementById("play");
      const n = window.__steps.length;
      const from = performance.now();
      const paused = new Set();
      const start = window.__round;
      let last = from;
      let gap = 0;
      let since = from;
      paused.add(`round ${start}`);
      play.click();
      for (;;) {
        const now = await new Promise(requestAnimationFrame);
        gap = Math.max(gap, now - last);
        last = now;
        const begun = window.__begun?.(n) ?? [];
        const enough = begun.length >= count;
        const late = performance.now() - from > wait;
        const s = window.__steps.slice(n).at(-1);
        // The start of a round is to be met with the last sound uncut.
        const after = begun.includes(s);
        const name = s && !(after && s.which === beats) && `${s.which} ${after ? "after" : "before"}`;
        const round = `round ${window.__round}`;
        const time = now - since > every && `${paused.size}: ${Math.round(now - from)} ms`;
        const why = [round, name, time].find((x) => x && !paused.has(x));
        if (!why && !enough && !late) continue;
        play.click();
        if (enough || late) return { begun: window.__begun?.(n) ?? [], start, gap, paused: [...paused].slice(1) };
        paused.add(why);
        await new Promise((done) => setTimeout(done, rest));
        play.click();
        last = since = performance.now();
      }
    }, { count, beats, rest, every: every === Infinity ? 1e9 : every, wait: WAIT });
    // A page held up for half a second leaves sounds out: look again.
    let r;
    for (let i = 0; i < 5 && !(r?.gap < 200); i++) {
      await this.scrub(k);
      // The slider's own jump back is no round.
      await this.page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));
      r = await attempt();
    }
    const all = JSON.stringify(r);
    must(r.begun.length >= count, `${r.begun.length} sounds, not ${count}: ${all}`);
    for (const [i, s] of r.begun.entries()) {
      const place = (s.round - r.start) * beats + s.which;
      must(place === i + 1, `sound ${place} began in place of ${i + 1}: ${all}`);
    }
    return r;
  }

  /** Wait until `look()` gives something true, and return it. */
  async until(what, look) {
    const from = performance.now();
    for (;;) {
      const r = await look();
      if (r) return r;
      if (performance.now() - from > WAIT) throw new Failed(`waited ${WAIT / 1000} s: ${what}`);
      await sleep(15);
    }
  }

  /** Wait for a picture of this colour, and of this frame if one is named. */
  shows(colour, frame = null) {
    return this.until(`frame ${frame ?? "(any)"} on "${colour}" shows`, async () => {
      const p = await this.picture();
      return p?.colour === colour && (frame === null || p.frame === frame) && p;
    });
  }

  /** Drag the slider to a frame, which also pauses. */
  async scrub(k) {
    await this.page.locator("#scrub").evaluate((s, v) => {
      s.value = v;
      s.dispatchEvent(new Event("input"));
    }, String(k));
    // Else a film that plays on would come past the frame by itself.
    must((await this.text("play")) === "Play", "the slider did not pause the film");
  }

  /** Watch the pictures go by until one is earlier than the one before. */
  async round() {
    const seen = new Set();
    let last = -1;
    await this.until("the film comes to its end and starts again", async () => {
      const p = await this.picture();
      if (!p) return false;
      const wrapped = p.frame < last;
      last = p.frame;
      seen.add(p.frame);
      return wrapped;
    });
    return seen;
  }
}

/** Where the page says the playhead is. */
const face = (k) => `${(k / FPS).toFixed(2)} / ${SECONDS.toFixed(2)} s, frame ${k} of ${FRAMES}`;

// --- The checks ---

const CHECKS = {
  "the film plays by itself, and again from the start": async (browser, edit) => {
    return watching(browser, { text: film(RED), edit }, async (w) => {
      await w.shows(RED);
      const seen = await w.round();
      must(seen.size > 3, `only ${seen.size} different pictures before the end`);
      must((await w.text("play")) === "Pause", "the button does not offer to pause");
      return `${seen.size} different pictures seen in a round`;
    });
  },

  "the slider and the keys go to a frame": async (browser, edit) => {
    return watching(browser, { text: film(RED), edit }, async (w) => {
      await w.shows(RED);
      await w.scrub(90);
      await w.shows(RED, 90);
      must((await w.text("time")) === face(90), `the time reads ${await w.text("time")}`);
      await w.page.keyboard.press("ArrowRight");
      await w.shows(RED, 91);
      await w.page.keyboard.press("Shift+ArrowLeft");
      await w.shows(RED, 61);
      await w.page.keyboard.press("Home");
      await w.shows(RED, 0);
      await w.page.keyboard.press("Space");
      await w.until("the film plays on", async () => (await w.picture()).frame > 5);
    });
  },

  "an edit shows where the playhead was, in the same page": async (browser, edit) => {
    return watching(browser, { text: film(RED), edit }, async (w) => {
      await w.shows(RED);
      await w.page.evaluate(() => (window.__same = true));
      await w.scrub(75);
      await w.shows(RED, 75);
      w.save(film(GREEN));
      await w.shows(GREEN, 75);
      must((await w.text("play")) === "Play", "the save started the film");
      // And while it plays, it plays on.
      await w.page.locator("#play").click();
      await w.until("the film plays", async () => (await w.picture()).frame > 80);
      w.save(film(BLUE));
      const p = await w.shows(BLUE);
      await w.until("it plays on after the save", async () => (await w.picture()).frame !== p.frame);
      must((await w.text("play")) === "Pause", "the save paused the film");
      must(await w.page.evaluate(() => window.__same === true), "the page was loaded again");
    });
  },

  "an error shows over the last good picture, and clears": async (browser, edit) => {
    return watching(browser, { text: film(RED), edit }, async (w) => {
      await w.shows(RED);
      await w.scrub(40);
      await w.shows(RED, 40);
      must(await w.page.locator("#error").isHidden(), "an error shows before there is one");
      w.save(film(GREEN).replace("animation", "animation\nnosuchname"));
      await w.until("the error shows", () => w.page.locator("#error").isVisible());
      const said = `${await w.text("error-title")} ${await w.text("error-message")}`;
      must(said.includes("nosuchname") && said.includes("line 3"), `the error reads: ${said}`);
      const p = await w.picture();
      must(p.colour === RED && p.frame === 40, `the last good picture is gone: ${JSON.stringify(p)}`);
      // An error in a frame, which loads.
      w.save(film(GREEN, "now 1 gt { 1 0 div pop } if"));
      await w.until("the frame's error shows", async () => (await w.text("error-title")).includes("frame 40"));
      w.save(film(BLUE));
      await w.shows(BLUE, 40);
      await w.until("the error clears", () => w.page.locator("#error").isHidden());
    });
  },

  "the soundtrack runs with the picture": async (browser, edit) => {
    return watching(browser, { text: film(RED), flags: ["--audio", tone()], edit }, async (w) => {
      await w.shows(RED);
      await w.until("there is a soundtrack", async () => (await w.sound())?.seconds > 0);
      // A click, which a browser may want before it plays sound.
      await w.scrub(0);
      await w.shows(RED, 0);
      await w.page.locator("#play").click();
      const first = await w.until("the sound plays", async () => {
        const s = await w.sound();
        return !s.paused && s.at > 0.1 && s;
      });
      await w.until("the sound goes on", async () => (await w.sound()).at > first.at + 0.5);
      await w.until("the picture goes with it", async () => (await w.picture()).frame > (first.at + 0.4) * FPS);
      await w.page.locator("#play").click();
      await w.until("the sound pauses with the film", async () => (await w.sound()).paused);
      must(!(await w.sound()).ended, "the sound played to its end after the pause");
      await w.scrub(60);
      await w.shows(RED, 60);
      const s = await w.sound();
      must(Math.abs(s.at - 2) < 0.02 && s.paused, `at 2 s the sound is at ${s.at} s, paused: ${s.paused}`);
      // A save keeps it.
      await w.page.locator("#play").click();
      await w.until("the sound plays again", async () => !(await w.sound()).paused);
      w.save(film(GREEN));
      await w.shows(GREEN);
      const kept = (await w.sound()).at;
      await w.until("the sound goes on after a save", async () => {
        const n = await w.sound();
        return !n.paused && n.at !== kept;
      });
      must((await w.page.evaluate(() => window.__audio.length)) === 1, "the save fetched the same sound again");
    });
  },

  "at a loop the soundtrack is moved once its end is told": async (browser, edit) => {
    return watching(browser, { text: film(RED), flags: ["--audio", tone()], edit }, async (w) => {
      await w.shows(RED);
      await w.until("there is a soundtrack", async () => (await w.sound())?.seconds > 0);
      await w.scrub(100);
      // WebKit's clock may be at the end before it says so, and a sound moved
      // then is lost (#871). Every browser's is here: for its last 40 ms.
      await w.page.evaluate(() => {
        const a = window.__audio.at(-1);
        const { get, set } = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "currentTime");
        const early = () => !a.paused && get.call(a) > a.duration - 0.04;
        window.__moves = [];
        Object.defineProperty(a, "currentTime", {
          get: () => (early() ? a.duration : get.call(a)),
          set: (t) => {
            window.__moves.push({ to: t, early: early() });
            set.call(a, t);
          },
        });
      });
      await w.page.locator("#play").click();
      const rounds = 2;
      for (let i = 0; i < rounds; i++) {
        await w.round();
        await w.until("the sound plays in the new round", async () => {
          const s = await w.sound();
          return !s.paused && s.at > 0.2 && s.at < 2;
        });
      }
      const moves = await w.page.evaluate(() => window.__moves);
      must(moves.length >= rounds, `the sound was moved ${moves.length} times in ${rounds} rounds`);
      must(!moves.some((m) => m.early), `the sound was moved before its end was told: ${JSON.stringify(moves)}`);
    });
  },

  "a soundtrack whose length turns false is loaded again": async (browser, edit) => {
    return watching(browser, { text: film(RED), flags: ["--audio", tone()], edit }, async (w) => {
      await w.shows(RED);
      await w.until("there is a soundtrack", async () => (await w.sound())?.seconds > 0);
      await w.scrub(0);
      await w.page.locator("#play").click();
      await w.until("the sound plays", async () => (await w.sound()).at > 0.3);
      // As WebKit does when it has taken one end for another (#871).
      await w.page.evaluate(() => {
        const a = window.__audio.at(-1);
        const { load } = a;
        window.__loads = 0;
        Object.defineProperty(a, "duration", { get: () => 0.0003, configurable: true });
        a.load = () => {
          window.__loads += 1;
          delete a.duration;
          load.call(a);
        };
      });
      await w.until("the sound is loaded again", () => w.page.evaluate(() => window.__loads > 0));
      const apart = await w.until("it plays on, with the picture", async () => {
        const [s, p] = [await w.sound(), await w.picture()];
        const d = Math.abs(s.at - p.frame / FPS);
        return !s.paused && s.at > 0.5 && d < 0.2 && `${(d * 1000).toFixed(0)} ms`;
      });
      must((await w.page.evaluate(() => window.__loads)) === 1, "it was loaded more than once");
      return `${apart} apart after it`;
    });
  },
};

/** Answer a request for a frame `late` ms late, and say it took `ms` to
 * draw, as one of a film too heavy to play would: a machine's own speed is
 * then no part of the check. */
async function heavy(route, ms, late) {
  const response = await route.fetch();
  const body = await response.body();
  const n = body.readUInt32LE(0);
  const facts = Buffer.from(JSON.stringify({ ...JSON.parse(body.subarray(4, 4 + n)), ms }));
  const head = Buffer.alloc(4);
  head.writeUInt32LE(facts.length);
  await sleep(late);
  await route.fulfill({ response, body: Buffer.concat([head, facts, body.subarray(4 + n)]) });
}

/** Hold up each request for a frame from the `from`th on for `ms`: those of
 * a simulation come one at a time, so it is that slow on any machine. */
const slow = (ms, from = 0) => async (route) => {
  if (Number(new URL(route.request().url()).searchParams.get("k")) >= from) await sleep(ms);
  await route.continue().catch(() => {});
};

Object.assign(CHECKS, {
  "a film too heavy to play goes on after each stall": async (browser, edit) => {
    // It skips frames, so where it stalls is mostly not one it asks for.
    let late = 0;
    const frames = (route) => heavy(route, 600, late).catch(() => {});
    return watching(browser, { text: film(RED), edit, frames }, async (w) => {
      await w.shows(RED);
      // The page goes by a mean of the frames before.
      for (let k = 100; k < 115; k++) {
        await w.scrub(k);
        await w.shows(RED, k);
      }
      late = 600;
      for (const from of [5, 34, 63]) {
        await w.scrub(from);
        await w.shows(RED, from);
        await w.page.locator("#play").click();
        await w.until(`the film goes on from frame ${from}`, async () => (await w.picture()).frame > from + 20);
      }
    });
  },

  "a stall with a soundtrack ends, however few frames are kept": async (browser, edit) => {
    // Large pictures at a high rate: the page keeps fewer than it would
    // like to have before the sound goes on.
    const text = `<< /Size [${FRAMES} ${FRAMES}] /Duration 2 /FPS 60 >> animation
/scene { 1 0 0 setrgbcolor 0 0 ${FRAMES} ${FRAMES} rectfill 1 setgray now 60 mul round 0 1 ${FRAMES} rectfill } def
`;
    let held = null;
    const frames = async (route) => {
      await held;
      await route.continue().catch(() => {});
    };
    return watching(browser, { text, flags: ["--width", "960", "--audio", tone()], edit, frames }, async (w) => {
      await w.until("there is a soundtrack", async () => (await w.sound())?.seconds > 0);
      await w.scrub(0);
      await w.shows(RED, 0);
      let go;
      held = new Promise((done) => (go = done));
      await w.page.locator("#play").click();
      // A save drops the frames the page has, so it must stall.
      w.save(text.replace("1 0 0", "0 1 0"));
      await w.until("the sound waits for the picture", async () => (await w.text("play")) === "Pause" && (await w.sound()).paused);
      go();
      await w.until("the sound goes on", async () => !(await w.sound()).paused);
      const { frame } = await w.shows(GREEN);
      await w.until("the picture goes on", async () => (await w.picture()).frame !== frame);
    });
  },

  "a step's sounds play as the film comes to them, once a round": async (browser, edit) => {
    return watching(browser, { text: sounding(RED), edit }, async (w) => {
      await w.shows(RED);
      await w.scrub(0);
      await w.shows(RED, 0);
      const n = (await w.steps()).length;
      await w.page.locator("#play").click();
      // The system may put sound to rest at any time.
      await w.until("the first sound", async () => (await w.steps(n)).length > 0);
      await w.page.evaluate(() => window.__player.suspend());
      // Into the second round, and all four.
      const heard = await w.until("the step's sounds play", async () => {
        const s = await w.steps(n);
        return s.length >= 6 && new Set(s.map((x) => x.which)).size === 4 && s;
      });
      inTurn(heard);
      must(heard[0].seconds > 1.4 && heard[1].seconds < 0.1, `not their own samples: ${JSON.stringify(heard)}`);
      must(!(await w.page.locator("#mute").isHidden()), "no button to mute them");
      return heard.map((x) => `${x.which} at frame ${x.frame}`).join(", ");
    });
  },

  "a step's sounds are not played again by a pause, the slider or a save": async (browser, edit) => {
    return watching(browser, { text: sounding(RED), edit }, async (w) => {
      await w.shows(RED);
      await w.scrub(0);
      await w.shows(RED, 0);
      let n = (await w.steps()).length;
      const next = async (which) => {
        const [s] = await w.until("another sound of the step", async () => {
          const s = await w.steps(n);
          return s.length > 0 && s;
        });
        must(s.which === which, `sound ${s.which} was next, not ${which}`);
        must(isAtItsFrame(s), `sound ${s.which} starts at frame ${s.frame}`);
        await w.begun(s);
        n += 1;
      };
      const silent = async (what) => {
        // Long enough to catch one; a slow machine only makes it easier.
        await sleep(300);
        const s = await w.steps(n);
        must(s.length === 0, `${what} sounded: ${JSON.stringify(s)}`);
      };
      const play = w.page.locator("#play");
      // From far into the film, before anything has sounded.
      await w.scrub(100);
      await w.shows(RED, 100);
      await play.click();
      await next(4);
      await next(1);
      // The first is long: it is cut.
      const cut = await w.page.evaluate(() => window.__cut);
      await play.click();
      must((await w.page.evaluate(() => window.__cut)) > cut, "the pause did not cut the sound");
      await silent("a pause");
      await play.click();
      await next(2);
      // Over the frames that sound, by hand.
      for (const k of [74, 75, 76, 15, 105]) {
        await w.scrub(k);
        await w.shows(RED, k);
      }
      await silent("the slider");
      await w.scrub(60);
      await w.shows(RED, 60);
      await play.click();
      await next(3);
      // Saved just after it: the new version's fourth is next, as it is
      // now, and the second is no more.
      w.save(sounding(GREEN, { first: 5 }).replace(/n 45 eq/, "n -1 eq"));
      await w.shows(GREEN);
      await next(8);
      await next(5);
      await next(7);
      // Saved while paused.
      await w.scrub(100);
      await w.shows(GREEN, 100);
      w.save(sounding(BLUE));
      await w.shows(BLUE, 100);
      await silent("a save");
      const { round } = await w.page.evaluate(() => ({ round: window.__round }));
      await play.click();
      await next(4);
      // Saved at the start of the next round: its first sound is still to
      // come, unless this machine is slow.
      await w.until("the next round", () => w.page.evaluate((r) => window.__round > r, round));
      w.save(sounding(GREEN, { first: 5 }));
      await w.shows(GREEN);
      const at = await w.page.evaluate(() => ({ frame: Number(document.getElementById("scrub").value), round: window.__round }));
      const s = await w.until("a sound of the new version", async () => (await w.steps(n)).find((s) => s.which > 4));
      if (at.frame < BEATS[0] - 5) must(s.which === 5 && s.round === at.round, `after a save at ${JSON.stringify(at)} came ${JSON.stringify(s)}`);
    });
  },

  "a pause in the middle of a frame keeps the sounds still to come, and only those": async (browser, edit) => {
    // Two frames a second and 60 ticks: each frame's sound is 0.4 s after
    // its picture, but is handed over with it.
    const text = `<< /Size [${FRAMES} 40] /Duration ${SECONDS} /FPS 2 /StepRate 60 >> animation
/scene { 1 0 0 setrgbcolor 0 0 ${FRAMES} 40 rectfill 1 setgray now ${FPS} mul round 0 1 40 rectfill } def
/n 0 def
/step { n 30 mod 24 eq n 180 lt and { /tone << /Gain n 24 sub 30 div 1 add 10 div /Length 0.05 >> sound } if /n n 1 add def } def
`;
    return watching(browser, { text, edit }, async (w) => {
      await w.shows(RED);
      await w.scrub(1);
      await w.shows(RED, 15);
      // Six a round, the last well before the last frame: paused in that,
      // the film would start again by Play and not by itself.
      const { paused } = await w.pausing(1, 7, 6, 60);
      return `paused at: ${paused.join(", ")}`;
    });
  },

  "sounds whose samples come late keep their distance": async (browser, edit) => {
    let held = null;
    const voices = async (route) => {
      await held;
      await route.continue().catch(() => {});
    };
    const text = sounding(RED, { beats: [30, 31, 32, 33, 34, 35, 36, 37] });
    return watching(browser, { text, edit, voices }, async (w) => {
      let go;
      held = new Promise((done) => (go = done));
      await w.shows(RED);
      await w.scrub(20);
      await w.shows(RED, 20);
      await w.page.locator("#play").click();
      // By now most of them are due. On a machine so slow that they are
      // too late, those of the next round are what is looked at.
      await w.until("the frames that sound", async () => (await w.picture()).frame >= 36);
      go();
      const heard = await w.until("eight sounds of the step", async () => {
        const s = await w.steps();
        return s.length >= 8 && s;
      });
      for (const [i, s] of heard.entries()) {
        must(i === 0 || s.when - heard[i - 1].when > 0.5 / FPS - 0.002, `piled up: ${JSON.stringify(heard)}`);
      }
      return heard.map((x) => `${x.which} at ${x.when.toFixed(2)} s`).join(", ");
    });
  },

  "a pause while the simulation is behind loses no sound": async (browser, edit) => {
    const text = sounding(RED, { beats: [10, 11, 12, 13, 14, 15, 16, 17] });
    return watching(browser, { text, edit, frames: slow(120) }, async (w) => {
      await w.shows(RED);
      await w.scrub(0);
      await w.shows(RED, 0);
      // Long enough for the pictures to come up to the clock.
      const { paused } = await w.pausing(0, 8, 8, 300, 150);
      return `${paused.length} pauses`;
    });
  },

  "a pause where the clock is ahead of the sounds it has been told of loses none": async (browser, edit) => {
    // The check above meets this only by luck: here no frame that sounds
    // comes until the film has been paused past the first of them.
    const beats = [10, 11, 12, 13, 14, 15, 16, 17];
    const once = async () => {
      let go;
      const held = new Promise((done) => (go = done));
      const frames = async (route) => {
        if (Number(new URL(route.request().url()).searchParams.get("k")) >= beats[0]) await held;
        await route.continue().catch(() => {});
      };
      return watching(browser, { text: sounding(RED, { beats }), edit, frames }, async (w) => {
        await w.shows(RED);
        await w.scrub(0);
        await w.shows(RED, 0);
        // The clock goes on for a quarter of a second without a picture.
        const past = beats[0] + 2;
        const { at, round } = await w.page.evaluate(async ({ past, wait }) => {
          const scrub = document.getElementById("scrub");
          const play = document.getElementById("play");
          await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));
          const round = window.__round;
          const from = performance.now();
          play.click();
          while (Number(scrub.value) < past && performance.now() - from < wait) await new Promise(requestAnimationFrame);
          play.click();
          return { at: Number(scrub.value), round };
        }, { past, wait: WAIT });
        must(at >= past, `the clock came to frame ${at}, not ${past}`);
        const n = (await w.steps()).length;
        must(n === 0, `${n} sounds before their frames came`);
        // The frame under the playhead brings word of those before it.
        go();
        await w.shows(RED, at);
        const gap = await w.playTo(n, beats.length, true);
        // In this round: lost, they would come in the next.
        const heard = await w.page.evaluate((r) => window.__begun(0).filter((s) => s.round === r).map((s) => s.which).join(), round);
        return { at, gap, heard };
      });
    };
    // A page held up while the clock runs goes too far past them: look again.
    let r;
    for (let i = 0; i < 5 && !(r?.gap < 200 && r.at < beats.at(-1) + 3); i++) r = await once();
    must(r.heard === "1,2,3,4,5,6,7,8", `heard ${r.heard}, paused at frame ${r.at}`);
    return `paused at frame ${r.at}`;
  },

  "a round does not begin before the last one's sounds are here": async (browser, edit) => {
    // Slow in its last frames only, which sound.
    const text = sounding(RED, { beats: [111, 112, 113, 114, 115, 116, 117, 118] });
    return watching(browser, { text, edit, frames: slow(120, 105) }, async (w) => {
      await w.shows(RED);
      await w.scrub(90);
      await w.shows(RED, 90);
      const n = (await w.steps()).length;
      await w.page.locator("#play").click();
      const eight = await w.until("eight sounds", async () => (await w.steps(n)).length >= 8 && (await w.steps(n)).slice(0, 8));
      const heard = eight.map((s) => s.which).join();
      must(heard === "1,2,3,4,5,6,7,8", `the sounds of the last frames: ${heard}`);
    });
  },

  "a step's sound ends with the film": async (browser, edit) => {
    // 1.5 s of sound, a quarter of a second before the end.
    const last = FRAMES - 8;
    return watching(browser, { text: sounding(RED, { beats: [last] }), edit }, async (w) => {
      await w.shows(RED);
      await w.scrub(last - 20);
      await w.shows(RED, last - 20);
      const n = (await w.steps()).length;
      await w.page.locator("#play").click();
      const [s] = await w.until("the sound", async () => {
        const s = await w.steps(n);
        return s.length > 0 && s;
      });
      must(s.seconds > 1.4, `not the long sound: ${JSON.stringify(s)}`);
      must(s.lasts < 9.5 / FPS && s.lasts > 6 / FPS, `it rings ${s.lasts} s`);
      return `${s.lasts.toFixed(3)} s of ${s.seconds} s`;
    });
  },

  "a save between two sounds of one tick plays the second, and only that": async (browser, edit) => {
    // The second's samples are on their way when the first is heard.
    const text = (colour) => sounding(colour, { beats: [60], first: 3 }).replace("/n n 1 add def", `/n n 1 add def
  n 30 eq { /tone << /Gain 0.1 /Length 0.05 >> sound /tone << /Gain 0.2 /Length 0.06 >> sound } if`);
    const once = async () => {
      const ids = [];
      let go;
      const held = new Promise((done) => (go = done));
      let came = false;
      const voices = async (route) => {
        ids.push(route.request().url());
        const second = ids.length === 2;
        if (second) await held;
        await route.fulfill({ response: await route.fetch() }).catch(() => {});
        came ||= second;
      };
      return watching(browser, { text: text(RED), edit, voices }, async (w) => {
        await w.shows(RED);
        await w.scrub(24);
        await w.shows(RED, 24);
        const n = (await w.steps()).length;
        const gap = await w.playTo(n, 1, true);
        w.save(text(GREEN));
        await w.shows(GREEN);
        go();
        await w.until("the second's samples", () => came);
        await w.playTo(n, 3, true);
        return { gap, heard: await w.heard(n) };
      });
    };
    // Held up for half a second, the page gives the second up: look again.
    let r;
    for (let i = 0; i < 5 && !(r?.gap < 300); i++) r = await once();
    must(r.heard === "1,2,3", `heard ${r.heard}`);
  },

  "a save that changes the frame rate loses no sound and doubles none": async (browser, edit) => {
    // One each 0.4 s, which is a tick at each of these rates; a film's ticks
    // go with its /FPS unless it says otherwise.
    const rates = [15, 60, 10, 30];
    const size = `/Size [${FRAMES} 40] /Duration ${SECONDS}`;
    const scene = (colour) => film(colour).split("\n").slice(2).join("\n");
    const tone = "10 div /g exch def /tone << /Gain g /Length 0.05 >> sound";
    const kinds = {
      persistent: (colour, fps) => `<< ${size} /FPS ${fps} /Persist true >> animation
${scene(colour).replace("} def", `now 0.4 div dup round sub abs 0.001 lt now 0.2 gt and { now 0.4 div round ${tone} } if\n} def`)}`,
      stateful: (colour, fps) => `<< ${size} /FPS ${fps} >> animation
${scene(colour)}/n 0 def
/step { n 0 gt n ${0.4 * fps} cvi mod 0 eq and { n ${0.4 * fps} div ${tone} } if /n n 1 add def } def
`,
    };
    for (const [kind, text] of Object.entries(kinds)) {
      const once = () => watching(browser, { text: text(RED, 30), edit }, async (w) => {
        await w.shows(RED);
        await w.scrub(0);
        await w.shows(RED, 0);
        const n = (await w.steps()).length;
        let gap = 0;
        // Saved before each has begun, and after.
        for (let i = 0; i < 8; i++) {
          gap = Math.max(gap, await w.playTo(n, (i >> 1) + 1, i % 2 === 1));
          const colour = i % 2 ? GREEN : BLUE;
          w.save(text(colour, rates[i % 4]));
          await w.shows(colour);
        }
        gap = Math.max(gap, await w.playTo(n, 6, true));
        return { gap, heard: await w.heard(n) };
      });
      let r;
      for (let i = 0; i < 5 && !(r?.gap < 200); i++) r = await once();
      must(r.heard === "1,2,3,4,5,6", `${kind}: heard ${r.heard}`);
    }
  },

  "a save in the last frame plays what the new version has after it": async (browser, edit) => {
    // At 2 frames a second the last is up from 3.5 s to 4 s, and shows none
    // of the ticks in it; at 30 they come.
    const text = (colour, fps) => `<< /Size [${FRAMES} 40] /Duration ${SECONDS} /FPS ${fps} /StepRate 60 >> animation
${film(colour).split("\n").slice(2).join("\n")}/n 0 def
/step { n 216 ge n 6 mod 0 eq and { /tone << /Gain n 210 sub 60 div /Length 0.05 >> sound } if /n n 1 add def } def
`;
    const once = () => watching(browser, { text: text(RED, 2), edit }, async (w) => {
      await w.shows(RED);
      await w.scrub(6);
      await w.shows(RED, 90);
      const n = (await w.steps()).length;
      const round = await w.page.evaluate(async () => {
        const play = document.getElementById("play");
        const round = window.__round;
        play.click();
        const from = performance.now();
        while (document.getElementById("scrub").value !== "7" && performance.now() - from < 5000) await new Promise(requestAnimationFrame);
        play.click();
        return round;
      });
      w.save(text(GREEN, 30));
      await w.shows(GREEN);
      const { frame } = await w.picture();
      const gap = frame > 107 ? 1e9 : await w.playTo(n, 4, true);
      // In this round: lost, they would come in the next.
      const heard = await w.page.evaluate(({ from, round }) => {
        const list = window.__begun?.(from) ?? [];
        return list.filter((s) => s.round === round).map((s) => s.which).join();
      }, { from: n, round });
      return { frame, gap, heard };
    });
    // Paused too late in it: look again.
    let r;
    for (let i = 0; i < 5 && !(r?.gap < 300); i++) r = await once();
    must(r.heard === "1,2,3,4", `heard ${r.heard}, from frame ${r.frame}`);
  },

  "a simulation slower than the film sounds with its pictures": async (browser, edit) => {
    // At 30 frames a second a step has 33 ms; these take far longer.
    // Eight frames in a row sound.
    const beats = [10, 11, 12, 13, 14, 15, 16, 17];
    const text = sounding(RED, { beats, step: "0 1 4000000 { pop } for" });
    return watching(browser, { text, edit }, async (w) => {
      await w.shows(RED);
      await w.scrub(0);
      await w.shows(RED, 0);
      const n = (await w.steps()).length;
      await w.page.locator("#play").click();
      const heard = await w.until("eight sounds of the step", async () => {
        const s = await w.steps(n);
        return s.length >= 8 && s;
      });
      const all = JSON.stringify(heard);
      must(heard.map((x) => x.which).join() === "1,2,3,4,5,6,7,8", `not each once, in order: ${all}`);
      // However many came with one picture, they are as far apart as in the
      // film, or half as far where they catch up.
      let together = 0;
      for (const [i, s] of heard.entries()) {
        if (i === 0) continue;
        together += s.at === heard[i - 1].at;
        must(s.when - heard[i - 1].when > 0.5 / FPS - 0.002, `late sounds are piled up: ${all}`);
      }
      must(together > 0, `the simulation was not slow: ${all}`);
      return `${together} of 7 came with the one before, over ${(heard[7].when - heard[0].when).toFixed(2)} s`;
    });
  },
});

/** Whether a sound starts near the frame it belongs to: nearer than to the
 * one before or after it. */
function isAtItsFrame({ which, frame }) {
  const off = Math.abs((frame % FRAMES) - BEATS[(which - 1) % 4]);
  return Math.min(off, FRAMES - off) < 15;
}

/** Each sound is the next of the round (or a later one: a page held up for
 * half a second leaves some out), at its place in the film, and starts
 * after the one before. */
function inTurn(heard) {
  const all = JSON.stringify(heard);
  for (const [i, s] of heard.entries()) {
    must(isAtItsFrame(s), `sound ${s.which} is not at its frame: ${all}`);
    if (i === 0) continue;
    must(s.which !== heard[i - 1].which, `sound ${s.which} played twice: ${all}`);
    must(s.when > heard[i - 1].when, `two sounds at once: ${all}`);
  }
}

// --- The breaks, for --prove ---

const HEAVY = "a film too heavy to play goes on after each stall";
const TOLD = "at a loop the soundtrack is moved once its end is told";
const FALSE = "a soundtrack whose length turns false is loaded again";
const STALL = "a stall with a soundtrack ends, however few frames are kept";
const MIDDLE = "a pause in the middle of a frame keeps the sounds still to come, and only those";
const LATE = "sounds whose samples come late keep their distance";
const ONCE = "a step's sounds play as the film comes to them, once a round";
const AGAIN = "a step's sounds are not played again by a pause, the slider or a save";
const LAST = "a round does not begin before the last one's sounds are here";
const AHEAD = "a pause where the clock is ahead of the sounds it has been told of loses none";
const TICK = "a save between two sounds of one tick plays the second, and only that";
const END = "a save in the last frame plays what the new version has after it";
const PAST = "a step's sound ends with the film";
const RATE = "a save that changes the frame rate loses no sound and doubles none";
const SLOW = "a simulation slower than the film sounds with its pictures";

/** What to break in page.js, and the checks that must see it: each `from`
 * is in the script exactly once. */
const BREAKS = [
  { name: "the script does not parse", from: "// The page of `psanim watch`.", to: ") // ", fails: Object.keys(CHECKS) },
  { name: "the clock does not run", from: "base + (t - from) / 1000", to: "base", fails: ["the film plays by itself, and again from the start"] },
  { name: "the film does not start again", from: "if (t >= end && (running() || (playing && ready(last())))) {", to: "if (false) {", fails: ["the film plays by itself, and again from the start"] },
  { name: "the slider does nothing", from: '$("scrub").oninput = ', to: "const unused = ", fails: ["the slider and the keys go to a frame"] },
  { name: "a key steps the wrong way", from: "go(at + (e.shiftKey ? second : 1))", to: "go(at - (e.shiftKey ? second : 1))", fails: ["the slider and the keys go to a frame"] },
  { name: "a new version is not taken up", from: "if (s.film && s.film.gen !== film?.gen) newFilm(s.film);", to: "if (s.film && !film) newFilm(s.film);", fails: ["an edit shows where the playhead was, in the same page"] },
  { name: "a save goes back to the start", from: "if (base > end) seek(end);", to: "seek(0);", fails: ["an edit shows where the playhead was, in the same page"] },
  { name: "the error is never shown", from: '$("error").hidden = !e;', to: "", fails: ["an error shows over the last good picture, and clears"] },
  { name: "the error stays", from: '$("error").hidden = !e;', to: 'if (e) $("error").hidden = false;', fails: ["an error shows over the last good picture, and clears"] },
  { name: "the sound is not started", from: "audio.play().then(", to: "Promise.resolve().then(", fails: ["the soundtrack runs with the picture"] },
  { name: "the sound does not follow the slider", from: "if (audio) audio.currentTime = t;", to: "", fails: ["the soundtrack runs with the picture"] },
  { name: "the sound is moved at once at a loop", from: "} else if (waitsForSound()) {", to: "} else if (false) {", fails: [TOLD] },
  { name: "a false length is not seen", from: "  mend();\n", to: "", fails: [FALSE] },
  { name: "a stalled film waits for a frame it never asks for", from: "const list = waiting ? [at] : [];", to: "const list = [];", fails: [HEAVY] },
  { name: "a stall waits for more frames than are asked for", from: "const list = wanted(at).filter((k) => k >= at);", to: "const list = Array.from({ length: 30 }, (_, j) => at + j);", fails: [STALL] },
  { name: "a player put to rest is not woken", from: "if (playing && atRest()) player.resume().catch(() => {});\n    };", to: "};", fails: [ONCE] },
  { name: "a step's sounds are not played", from: "  if (running()) sound(t);", to: "", fails: [ONCE, AGAIN, SLOW] },
  { name: "a step's sounds do not come again in the next round", from: "{ t: next.t - end, n: next.n };", to: "next;", fails: [ONCE] },
  { name: "a step's sounds play again and again", from: "  next = { t: endOf(to), n: 0 };", to: "", fails: [ONCE, AGAIN, SLOW] },
  { name: "every voice has the same samples", from: "const v = voice(queue[0].id);", to: "const v = voices.values().next().value;", fails: [ONCE] },
  { name: "a step's sound rings on when paused", from: "  for (const r of ringing) fade(r);", to: "", fails: [AGAIN] },
  { name: "the slider sounds the frames it goes over", from: "  jump(Math.max(0, Math.min(last(), k)) / film.movie.fps);", to: "  jump(Math.max(0, Math.min(last(), k)) / film.movie.fps);\n  sound(base);", fails: [AGAIN] },
  { name: "a save plays the sounds before it again", from: "  if (!told) afresh(base);", to: "  next = { t: 0, n: 0 };", fails: [AGAIN] },
  { name: "a save keeps the sounds of the version before", from: "  said = new Map();", to: "", fails: [AGAIN] },
  { name: "late sounds start all at once", from: "  const when = Math.max(wish, player.currentTime, gap < 0 ? 0 : latest.when + gap);", to: "  const when = player.currentTime;", fails: [SLOW, LATE] },
  { name: "samples that come late start all at once", from: "gap < 0 ? 0 : latest.when + gap", to: "0", fails: [LATE] },
  { name: "a pause loses the sounds still to come", from: "  if (first) {", to: "  if (false) {", fails: [MIDDLE, RATE] },
  { name: "a pause plays the frame it is in again", from: "ringing.find((r) => r.when > t)?.s", to: "ringing[0]?.s", fails: [MIDDLE] },
  { name: "a pause passes over what the pictures are late with", from: "?? queue[0];", to: "?? queue[0];\n  if (!first) next = { t: Math.max(next.t, endOf(frameAt(base))), n: 0 };", fails: [AHEAD] },
  { name: "a round begins with the sounds of the last one played", from: "{ t: next.t - end, n: next.n };", to: "{ t: latest.at + end - 0.5, n: 0 };", fails: [MIDDLE, AGAIN] },
  { name: "the film starts again before its last sounds are here", from: "if (sounds && !said.has(last()) && !frames.has(last())) {", to: "if (false) {", fails: [LAST] },
  { name: "the last frame passes for all the film", from: "  next = { t: endOf(to), n: 0 };", to: "  next = { t: to === last() ? (last() + 1) / fps : endOf(to), n: 0 };", fails: [END] },
  { name: "a step's sound rings into the next round", from: "source.start(when, 0, left);", to: "source.start(when);", fails: [PAST] },
  { name: "a save plays all of a tick again", from: "(t < next.t + 1e-6 && n < next.n)", to: "false", fails: [TICK] },
  { name: "a sound's tick is worked out from the frame rate", from: "const s = { t: tick + round, n,", to: "const s = { t: k / fps + after - 1 / fps, n,", fails: [RATE] },
  { name: "the sound plays on when paused", from: "  if (!running()) {\n    audio.pause();", to: "  if (!running()) {", fails: ["the soundtrack runs with the picture"] },
];

function broken({ name, from, to }) {
  return (script) => {
    const parts = script.split(from);
    if (parts.length !== 2) throw new Error(`"${name}": its text is in page.js ${parts.length - 1} times, not once; mend BREAKS`);
    return parts.join(to);
  };
}

// --- The run ---

const require = createRequire(process.env.PLAYWRIGHT_DIR ? join(process.env.PLAYWRIGHT_DIR, "x.js") : import.meta.url);
const playwright = require(process.env.PLAYWRIGHT_DIR ?? "playwright");

/** Run a check: what it says of itself, or why it failed. */
const run = async (browser, name, edit) => {
  try {
    return { said: await CHECKS[name](browser, edit) };
  } catch (e) {
    // That says nothing of the page, broken or not.
    if (!browser.isConnected()) throw new Error(`the browser is gone: ${e.message}`);
    return { why: e.message };
  }
};

// Each break still finds its text: looked at in every run, so that a
// change to the page that moves it is seen at once.
const script = readFileSync(join(root, "crates/psanim-cli/src/watch/page.js"), "utf8").replaceAll("\r\n", "\n");
for (const b of BREAKS) broken(b)(script);

let ran = 0;
let bad = 0;
try {
  for (const name of names.length ? names : ["chromium"]) {
    let browser;
    try {
      browser = await playwright[name].launch();
    } catch (e) {
      say(`${name}: NOT RUN: ${e.message}`);
      continue;
    }
    say(`${name} ${browser.version()}`);
    if (prove) {
      // A check that fails by itself would see every break.
      const list = BREAKS.filter((b) => b.name.includes(only));
      for (const check of new Set(list.flatMap((b) => b.fails))) {
        const { why } = await run(browser, check);
        if (!why) continue;
        ran += 1;
        bad += 1;
        say(`FAILED with nothing broken: ${check}\n    ${why}`);
      }
      for (const b of list) {
        for (const check of b.fails) {
          ran += 1;
          const { why } = await run(browser, check, broken(b));
          if (!why) bad += 1;
          say(`${why ? "seen" : "NOT SEEN"}: ${b.name}\n    by "${check}"${why ? `: ${why.split("\n")[0]}` : ""}`);
        }
      }
    } else {
      for (const check of Object.keys(CHECKS)) {
        ran += 1;
        say(`start  ${check}`);
        const { why, said } = await run(browser, check);
        if (why) bad += 1;
        say(why ? `FAILED ${check}\n    ${why}` : `ok     ${check}${said ? `\n    ${said}` : ""}`);
      }
    }
    await browser.close();
  }
} finally {
  rmSync(dir, { recursive: true, force: true });
}
say(prove ? `${ran - bad} of ${ran} breaks seen` : `${ran - bad} of ${ran} passed`);
process.exit(bad ? 1 : ran ? 0 : 2);
