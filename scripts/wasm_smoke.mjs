// Smoke test of the browser build in Node: load, render, signals, errors, limits.
//   scripts/build_wasm.sh && node scripts/wasm_smoke.mjs
import { readFileSync } from "node:fs";
import { gzipSync } from "node:zlib";
import assert from "node:assert/strict";
import { PsAnim } from "../web/psanim.js";
import { pointerReadings, openMovie, drawFrame } from "../web/widget-core.js";

const bytes = readFileSync(new URL("../web/psanim.wasm", import.meta.url));

// Size budget (#458), in MB of 10^6 bytes as build_wasm.sh prints them.
// Measured 2026-12-10 on macOS (Rust 1.100.1): 17.44 MB, 7.50 MB gzipped by Node's zlib
// (build_wasm.sh's gzip -9 says 7.4), almost all of it PSCat's fonts and
// libraries. 16.25 MB (0.2.0) to 17.44 MB once went
// unnoticed. A breach means something new got embedded or the code grew a
// lot: decide on purpose, then raise it (and the sizes the docs give, below).
const BUDGET_MB = 18.0;
const BUDGET_GZ_MB = 7.8;
const mb = bytes.length / 1e6;
const gzMb = gzipSync(bytes, { level: 9 }).length / 1e6;
console.log(`psanim.wasm: ${bytes.length} bytes, ${mb.toFixed(2)} MB of ${BUDGET_MB} (${(BUDGET_MB - mb).toFixed(2)} to spare); ` +
  `${gzMb.toFixed(2)} MB gzipped of ${BUDGET_GZ_MB} (${(BUDGET_GZ_MB - gzMb).toFixed(2)} to spare)`);
assert.ok(mb <= BUDGET_MB, `psanim.wasm is ${mb.toFixed(2)} MB, over the ${BUDGET_MB} MB budget`);
assert.ok(gzMb <= BUDGET_GZ_MB, `psanim.wasm is ${gzMb.toFixed(2)} MB gzipped, over the ${BUDGET_GZ_MB} MB budget`);
// The docs give the size as "about X MB, Y MB gzipped" (or "compressed"):
// each must say it at least once, within 0.5 MB of what was built (0.3 MB
// gzipped; Node's zlib reads about 0.08 MB above gzip -9).
for (const doc of ["docs/wasm.md", "docs/widgets-guide/web.md", "npm/README.md"]) {
  const text = readFileSync(new URL(`../${doc}`, import.meta.url), "utf8");
  const said = [...text.matchAll(/about\s+(\d+(?:\.\d+)?)\s+MB,\s+(\d+(?:\.\d+)?)\s+MB\s+(?:gzipped|compressed)/g)];
  assert.ok(said.length > 0, `${doc} no longer gives the wasm size as "about X MB, Y MB gzipped" (or "compressed")`);
  for (const [phrase, raw, gz] of said) {
    assert.ok(Math.abs(raw - mb) <= 0.5 && Math.abs(gz - gzMb) <= 0.3,
      `${doc} says "${phrase.replace(/\s+/g, " ")}", the build is ${mb.toFixed(1)} MB, ${gzMb.toFixed(1)} MB gzipped: update it`);
  }
}

const module = await WebAssembly.compile(bytes);
assert.deepEqual(WebAssembly.Module.imports(module), [], "the module must have no imports");
const engine = await PsAnim.fromBytes(bytes);

const hello = readFileSync(new URL("../examples/hello.ps", import.meta.url), "utf8");
const meta = engine.open(hello);
assert.equal(meta.pixel_width, 640);
assert.equal(meta.mode, "pure");
let started = performance.now();
const first = Uint8Array.from(engine.render(2).data);
for (let k = 0; k < 60; k++) engine.render(k / 15);
const perFrame = (performance.now() - started) / 61;
assert.deepEqual(Uint8Array.from(engine.render(2).data), first, "a frame is a function of its time");
assert.ok(first.some((b) => b > 200), "the frame has something bright in it");

engine.open("<< /Size [16 8] >> animation /scene { /mousex signal 16 div 0 0 setrgbcolor 0 0 16 8 rectfill } def");
engine.setSignal("mousex", 8);
assert.equal(engine.render(0).data[0], 128, "signals reach the program");
engine.open("<< /Size [16 8] >> animation /scene { /title (none) textsignal length 16 div 0 0 setrgbcolor 0 0 16 8 rectfill } def");
assert.ok(Math.abs(engine.render(0).data[0] - 64) <= 1, "a text signal's default");
engine.setText("title", "Grüße 👋");
assert.ok(Math.abs(engine.render(0).data[0] - 191) <= 1, "a text signal reaches the program as UTF-8 (12 bytes)");
engine.setText("title", null);
assert.ok(Math.abs(engine.render(0).data[0] - 64) <= 1, "a forgotten text signal gives the default");
engine.open("<< /Size [16 8] >> animation /scene { /cpu 0.5 signalago 0 0 setrgbcolor 0 0 16 8 rectfill } def");
engine.recordSignal("cpu", 0, 0);
engine.recordSignal("cpu", 1, 1);
assert.ok(Math.abs(engine.render(1).data[0] - 128) <= 1, "recorded signals keep their past");
engine.open("<< /Size [16 8] >> animation /scene { /audio.band 3 signalbank aload pop setrgbcolor 0 0 16 8 rectfill } def");
engine.setSignalBank("audio.band", [1, 0.5, 0]);
assert.deepEqual([...engine.render(0).data.slice(0, 3)].map((v) => Math.round(v / 127.5) / 2), [1, 0.5, 0], "a signal bank reaches the program");
engine.recordSignalBank("audio.band", 0, [0, 0, 0]);
engine.recordSignalBank("audio.band", 1, Float64Array.of(1, 1, 1));
assert.ok(Math.abs(engine.render(0.5).data[2] - 128) <= 1, "a recorded bank keeps its past");
// A signals CSV (`psanim analyze`'s format, pa_load_signals) at open: read
// at movie time, the setup included, for that open only (#197).
const LEVEL = "/audio.level hassignal { 0 } { 1 } ifelse /none exch def << /Size [8 8] /Duration 2 >> animation " +
  "/scene { /audio.level signal none add /audio.beat eventcount 0 setrgbcolor 0 0 8 8 rectfill } def";
const SIDE = "t,audio.level,audio.beat!\n0,0,\n1,1,x\n2,0.5,\n";
engine.open(LEVEL, { signals: SIDE });
assert.ok(Math.abs(engine.render(0.5).data[0] - 128) <= 1, "a signals CSV reaches the frames at their time");
assert.deepEqual([...engine.render(1.5).data.slice(0, 2)], [191, 255], "interpolated, and its events");
const fromWidget = openMovie(engine, { width: 0, height: 0 }, { text: LEVEL, scale: 1, signals: SIDE });
assert.equal(fromWidget.meta.width, 8);
assert.ok(Math.abs(engine.render(0.5).data[0] - 128) <= 1, "openMovie passes the signals on");
engine.open(LEVEL);
assert.equal(engine.render(0.5).data[0], 255, "the signals were for one open");
// An event column with no marked cell is the same as no column (#827):
// pkaudio's beats are then its own, and no onsets are none.
const HITS = "<< /Size [8 8] /Duration 3 >> animation /pkaudio use /scene { " +
  "audiobeats =only ( ) print /audio.onset eventcount =only ( ) print /audio.beat eventcount =only 0 0 8 8 rectfill } def";
const hits = (tracks, hit, rest) => {
  const rows = Array.from({ length: 20 }, (_, k) =>
    `${(0.5 + k / 10).toFixed(1)},${0.9 - 0.15 * (k % 5)}${k % 5 ? rest : hit}`);
  engine.open(HITS, { signals: [`t,audio.level${tracks}`, `0,0${rest}`, ...rows].join("\n") });
  engine.render(2.9);
  return engine.takePrinted();
};
assert.equal(hits(",audio.onset!", ",x", ","), "4 4 0", "no beat column: pkaudio's own beats");
assert.equal(hits(",audio.onset!,audio.beat!", ",x,", ",,"), "4 4 0", "an empty one: the same");
assert.equal(hits(",audio.onset!,audio.beat!", ",x,x", ",,"), "4 4 4", "the file's beats");
assert.equal(hits("", "", ""), "0 0 0", "no onset column");
assert.equal(hits(",audio.onset!", ",", ","), "0 0 0", "an empty one: the same");
assert.throws(() => engine.open(LEVEL, { params: { Level: 1 }, signals: "t,level\n0,loud\n" }),
  (e) => e.name === "PsAnimError" && e.info.kind === "signals" && /loud/.test(e.message));
assert.equal(engine.meta, null);

engine.open("<< /Size [8 8] >> animation /scene { 1 (a) add } def");
assert.throws(() => engine.render(0), (e) => e.name === "PsAnimError" && e.info.kind === "typecheck" && e.info.backtrace[0].procedure === "scene");
engine.open("<< /Size [8 8] >> animation /scene { { } loop } def", { maxSteps: 100000 });
assert.throws(() => engine.render(0), (e) => e.info.kind === "limitexceeded" && e.info.limit === "steps");
assert.throws(() => engine.open("<< /Size [8 8] >> animation (/etc/hosts) (r) file /scene { } def"), (e) => e.info.kind === "invalidfileaccess" || e.info.kind === "undefinedfilename");

// Live use: parameters at open, catalog entries by name, events from the page.
assert.ok(engine.catalogNames().includes("clock-digital"));
assert.equal(engine.catalog("no-such-entry"), null);
const clock = engine.catalog("clock-digital");
const cmeta = engine.open(clock, { scale: 0.25, params: { Signal: "clock", Theme: "amber" } });
engine.setSignal("clock", 12 * 3600 + 34 * 60 + 56);
const noon = Uint8Array.from(engine.render(0).data);
assert.deepEqual(Uint8Array.from(engine.render(5000).data), noon, "a signal-driven clock ignores movie time");
engine.setSignal("clock", 13 * 3600);
assert.notDeepEqual(Uint8Array.from(engine.render(0).data), noon, "and follows its signal");
// True sleep: the clock reads its signal, not the movie's time.
assert.equal(engine.unchanged(10), true, "the same signal at another time is the same picture");
engine.setSignal("clock", 13 * 3600 + 1);
assert.equal(engine.unchanged(10), false, "a new signal value is a new picture");
engine.open("<< /Size [8 8] >> animation /scene { /tap sinceevent 1 lt { 1 } { 0 } ifelse 0 0 setrgbcolor 0 0 8 8 rectfill } def");
engine.event("tap", 2);
assert.equal(engine.render(1.5).data[0], 0, "no event before 2 s");
assert.equal(engine.render(2.5).data[0], 255, "an event from the page");
engine.clearEvents("tap");
assert.equal(engine.render(2.5).data[0], 0, "events cleared");
const spin = engine.open(engine.catalog("spinner"), { params: { Style: "dots" } });
assert.equal(spin.loop, true);
engine.render(spin.duration * 3.5); // a looping widget past its duration renders

// The pointer anywhere on the page (#215): recorded only when it moves, with
// the old place again at the last frame's time, and afresh after a loop wraps.
const rec = {};
assert.deepEqual(pointerReadings(rec, 1, 10, 20), [["pointerx", 1, 10], ["pointery", 1, 20]]);
assert.deepEqual(pointerReadings(rec, 1.5, 10, 20), [], "still: nothing new");
assert.deepEqual(pointerReadings(rec, 2, 30, 20), [
  ["pointerx", 1.5, 10], ["pointery", 1.5, 20], ["pointerx", 2, 30], ["pointery", 2, 20],
], "moved: where it rested until the last frame, then where it is");
assert.deepEqual(pointerReadings(rec, 0.1, 30, 20), [["pointerx", 0.1, 30], ["pointery", 0.1, 20]], "a new round");
// A new round whose frame comes after the last reading but before the last frame.
const rec2 = {};
pointerReadings(rec2, 0, 5, 5);
pointerReadings(rec2, 0.02, 6, 5);
assert.deepEqual(pointerReadings(rec2, 59.99, 6, 5), [], "still");
assert.deepEqual(pointerReadings(rec2, 0.03, 6, 5), [
  ["pointerx", -0.98, 6], ["pointery", -0.98, 5], ["pointerx", 0.03, 6], ["pointery", 0.03, 5],
], "a new round after a long rest: a reading before every one restarts the track");
// ...and the engine's track does restart: a lagged read gives where it rests, not last round's place.
engine.open("<< /Size [8 8] /Duration 60 /Loop true >> animation /scene { /pointerx 0.1 signalago 10 div 0 0 setrgbcolor 0 0 8 8 rectfill } def");
const rec3 = {};
for (const [t, px] of [[0, 5], [0.02, 6], [59.99, 6], [0.03, 6]]) {
  for (const [n, at, v] of pointerReadings(rec3, t, px, 5)) engine.recordSignal(n, at, v);
}
assert.equal(engine.render(0.03).data[0], 153, "the old round's movement is gone");
// The eyes follow it and sleep while it rests between blinks.
engine.open(engine.catalog("eyes"), { scale: 0.25, params: { Style: "scary" } });
const eyes = {};
const look = (t, x, y) => {
  engine.setSignal("mousex", 0);
  for (const [n, at, v] of pointerReadings(eyes, t, x, y)) engine.recordSignal(n, at, v);
  const same = engine.unchanged(t);
  return { same, data: Uint8Array.from(engine.render(t).data) };
};
look(2, -500, 0);
const left = look(2.1, -500, 0);
assert.equal(left.same, true, "the pointer rests, no blink: asleep");
look(2.2, 900, 0);
const right = look(4, 900, 0);
assert.notDeepEqual(right.data, left.data, "the pupils turned to the other side");

// Arrays and objects as params (#75): values, never run; a string is never a literal.
const probe = "/A /A null param def /O /O null param def /S /S null param def << /Size [8 8] >> animation " +
  "/scene { A 2 get type /stringtype eq A 0 get type /integertype eq and O /k get 1 get 7 eq and " +
  "S type /stringtype eq and S ([1 2]) eq and O /t get type /stringtype eq and " +
  "{ 1 } { 0 } ifelse 0 0 setrgbcolor 0 0 8 8 rectfill } def";
engine.open(probe, { params: { A: [1, 2.5, "on"], O: { k: [6, 7], t: "x" }, S: "[1 2]" } });
assert.equal(engine.render(0).data[0], 255, "arrays and objects arrive as values; strings stay text");
const led = engine.open(engine.catalog("ledmatrix"), { scale: 0.25, params: { Grid: [65, 5], Colour: [1, 0.5, 0] } });
engine.render(1);
assert.ok(led.width > 0, "the ledmatrix example in docs/wasm.md opens and renders");
let deep = [];
for (let k = 0; k < 40; k++) deep = [deep];
assert.throws(() => engine.open(probe, { params: { S: "kept?", A: deep } }),
  (e) => e.name === "PsAnimError" && e.info.kind === "param");
const cycle = [1];
cycle.push(cycle);
assert.throws(() => engine.open(probe, { params: { S: "kept?", A: cycle } }),
  (e) => e.name === "PsAnimError" && e.info.kind === "param");
assert.throws(() => engine.open(probe, { params: { S: "kept?", A: [10n] } }),
  (e) => e.name === "PsAnimError" && e.info.kind === "param");
engine.open("/S /S (none) param def << /Size [8 8] >> animation /scene { S (none) eq { 1 } { 0 } ifelse 0 0 setrgbcolor 0 0 8 8 rectfill } def");
assert.equal(engine.render(0).data[0], 255, "a failed param drops the ones given before it");
// What a program prints (#6): the setup's after open, each frame's after
// render, taken once; a failed frame's text in its error and not again
// with the next frame; the probe open of an element prints nothing twice.
engine.open("(setup) print << /Size [8 8] >> animation /scene { (t=) print now == 0 0 8 8 rectfill } def");
assert.equal(engine.takePrinted(), "setup");
assert.equal(engine.takePrinted(), "", "taken once");
engine.render(0.5);
assert.equal(engine.takePrinted(), "t=0.5\n");
const canvas = { width: 0, height: 0 };
const ctx = { putImageData() {} };
globalThis.ImageData ??= class { constructor(data, width, height) { Object.assign(this, { data, width, height }); } };
const talky = "(setup) print << /Size [8 8] >> animation /scene { now 1 gt { (late) print nosuchword } { (ok) print } ifelse 0 0 8 8 rectfill } def";
assert.equal(openMovie(engine, canvas, { text: talky, want: 16 }).printed, "setup", "the probe's setup print is not kept");
assert.equal(drawFrame(engine, ctx, 0.5, []).printed, "ok");
assert.throws(() => drawFrame(engine, ctx, 1.5, []), (e) => e.info.printed === "late");
assert.equal(drawFrame(engine, ctx, 0.25, []).printed, "ok", "the failed frame's text is not repeated");
// Sound out (#473): a simulation's step says `sound`; the frame result and
// takeSounds carry it once, stamped with the tick's time.
engine.open("<< /Size [8 8] /Duration 2 /FPS 10 >> animation /step { stepnow 3 eq { /thud << /Gain 0.5 >> sound } if } def /scene { } def");
engine.render(0);
assert.deepEqual(engine.takeSounds(), []);
engine.render(0.5);
assert.deepEqual(engine.takeSounds(), [{ t: 0.3, name: "thud", opts: { Gain: 0.5 }, catchup: false }]);
assert.deepEqual(engine.takeSounds(), [], "taken once");
engine.open("<< /Size [8 8] /Duration 2 /FPS 10 >> animation /step { stepnow 3 eq { /tick sound } if } def /scene { } def");
assert.deepEqual(drawFrame(engine, ctx, 0, []).sounds, []);
assert.deepEqual(drawFrame(engine, ctx, 0.5, []).sounds.map((s) => [s.name, s.t, s.catchup]), [["tick", 0.3, false]]);
// A frame takes texts in and gives sounds out, both (#427, #473).
engine.open("<< /Size [8 8] /Duration 2 /FPS 10 >> animation /step { stepnow 3 eq { /title () textsignal cvn sound } if } def /scene { } def");
assert.deepEqual(drawFrame(engine, ctx, 0, [], [], null, [["title", "bell"]]).sounds, []);
assert.deepEqual(drawFrame(engine, ctx, 0.5, [], [], null, []).sounds.map((s) => s.name), ["bell"]);
engine.open("<< /Size [8 8] /Duration 2 /FPS 10 >> animation /scene { /tick sound } def");
assert.throws(() => engine.render(0.5), (e) => e.info.kind === "soundplace");
// pkphysics (#310): the same world, steps and inputs give the same bits as
// the native engine, whose output crates/psanim/tests/physics.rs keeps.
const physics = (name) => readFileSync(new URL(`../crates/psanim/tests/physics/${name}`, import.meta.url), "utf8");
engine.open(physics("determinism.ps"));
engine.takePrinted();
engine.render(4);
assert.equal(engine.takePrinted(), physics("determinism.txt"), "pkphysics steps to the native engine's bits");
// The built-in voices (#474): every case in the golden file hashes to what
// the native engine's samples hash to (crates/psanim/tests/voices.rs), so a
// page sounds as the rendered film does. FNV-1a 32 over the f32 bytes.
const fnv1a = (samples) => {
  const bytes = new Uint8Array(samples.buffer, samples.byteOffset, samples.byteLength);
  let h = 0x811c9dc5;
  for (const b of bytes) h = Math.imul(h ^ b, 0x01000193) >>> 0;
  return h.toString(16).padStart(8, "0");
};
const voiceCases = readFileSync(new URL("../crates/psanim/tests/voices/golden.txt", import.meta.url), "utf8")
  .split("\n").filter((l) => l && !l.startsWith("#"));
assert.ok(voiceCases.length >= 18, "the voices' golden file has its cases");
for (const line of voiceCases) {
  const [name, rate, opts, len, hash] = line.split("\t");
  const x = engine.voice(name, JSON.parse(opts), Number(rate));
  assert.equal(`${x.length}\t${fnv1a(x)}`, `${len}\t${hash}`, `voice ${line}: not the native engine's samples`);
}
assert.deepEqual(engine.voiceNames().slice(0, 3), ["click", "tick", "thud"]);
assert.throws(() => engine.voice("boing"), (e) => e.info.kind === "voice" && /no built-in voice boing/.test(e.message));
assert.throws(() => engine.voice("tone", { Gain: 2 }), /\/Gain 2/);
for (const rate of [48000.5, 4295015296, -4294919296, NaN]) {
  assert.throws(() => engine.voice("tone", {}, rate), (e) => e.info.kind === "voice", `rate ${rate} is refused, not wrapped`);
}
// A widget whose sound plays (#477): the frame carries the samples of each
// voice its sounds need, once for an epoch, by name and options without
// /Pan; a name the page maps to a file needs none, and a voice the engine
// refuses is a warning, not the frame's error.
engine.open(`<< /Size [8 8] /Duration 4 /FPS 10 >> animation /step {
  stepnow 3 eq { /tick << /Pan -1 >> sound /tick << /Pan 1 >> sound /boing sound /door sound } if
  stepnow 5 eq { /tick sound /tone << /Pitch 660 /Gain 0.5 >> sound } if } def /scene { } def`);
const want = { rate: 44100, epoch: 1, files: ["door"] };
drawFrame(engine, ctx, 0, [], [], null, [], want);
const v1 = drawFrame(engine, ctx, 0.4, [], [], null, [], want).voices;
assert.deepEqual(v1.list.map(([k]) => k), ["tick[]"]);
assert.deepEqual(Array.from(v1.list[0][1]), Array.from(engine.voice("tick", {}, 44100)), "the engine's own samples");
assert.deepEqual(v1.warnings.map(([n]) => n), ["boing"]);
const v2 = drawFrame(engine, ctx, 0.6, [], [], null, [], want).voices;
assert.deepEqual(v2.list.map(([k]) => k), ['tone[["Gain",0.5],["Pitch",660]]'], "tick was sent already");
assert.equal(drawFrame(engine, ctx, 0.4, [], [], null, [], want).voices.list.length, 0, "sent already");
assert.deepEqual(drawFrame(engine, ctx, 0.6, [], [], null, [], { ...want, epoch: 2 }).voices.list.map(([k]) => k).sort(),
  ["tick[]", 'tone[["Gain",0.5],["Pitch",660]]'], "a new epoch sends them again");
assert.equal(drawFrame(engine, ctx, 0.6, []).voices, undefined, "none without sound");
// The pk libraries (#41): compiled into the module with include_str!, so a
// movie that says `/pkmotion use` needs no file. Each one runs here, and
// what is checked is a picture or a value, not that the call returned.
const inked = (f) => { // pixels that are not the frame's first pixel (the background)
  let n = 0;
  for (let k = 4; k < f.data.length; k += 4) {
    if (f.data[k] !== f.data[0] || f.data[k + 1] !== f.data[1] || f.data[k + 2] !== f.data[2]) n++;
  }
  return n;
};
// pkdiagram, with pkstage, pkmotion and pktype (their faces and text): the
// docs' explainer (skills/psanim/references/explain.md, "Putting them in a film").
const explainer = `%!PS
<< /Size [640 360] /Duration 8 /FPS 30 >> animation
/pkdiagram use
/g canvasbox 10 vmin inset 0.3 splity exch pop 3 14 vmin cols def
/a g 0 get def /b g 1 get def /c g 2 get def
/head canvasbox 10 vmin inset 0.2 splity pop def
/scene {
  ground
  {
    1.0 { /title 26 face /fg ink head /w boxpoint moveto
          (How a frame is made) /words 0.08 /rise kinetic } then
    0.6 { /pop { (program) a /surface node } entering } then
    0.6 { /pop { (clock) b /surface node } entering
          a b << /Draw 0.2 0.8 /cubic-inout tween >> edge } then
    1.0 { /pop { (picture) c << /Fill /accent /Ink /bg >> node } entering
          b c << /Draw 0.2 0.8 /cubic-inout tween /Pulse 1 2 pulsetrain >> edge } then
    0.5 wait
    2.0 { /body 15 face /accent ink
          (no memory between frames) b /n 0 0.8 ramp note } then
  } script
} def
`;
const film = engine.open(explainer);
assert.equal(film.pixel_width, 640);
const bare = inked(engine.render(0));
const half = inked(engine.render(3));
const full = inked(engine.render(7.5));
assert.ok(bare < half && half < full, `pkdiagram builds up: ${bare} < ${half} < ${full} inked pixels`);
assert.ok(full > 5000, "boxes, edges and text are drawn");
assert.deepEqual(Uint8Array.from(engine.render(3).data), Uint8Array.from(engine.render(3).data), "and a frame is a function of its time");
assert.equal(inked(engine.render(0)), bare, "seeking back draws the early film again");
assert.equal(engine.takePrinted(), "", "a library prints nothing of its own");
// pkmotion's named motions: absent before the time, the shape after, a part of it between.
engine.open("<< /Size [64 36] /Duration 3 /FPS 10 /Background [0 0 0] >> animation /pkmotion use " +
  "/scene { 1 /pop { 1 0 0 setrgbcolor 8 4 48 28 rectfill } enters } def");
assert.equal(inked(engine.render(0.5)), 0, "before /pop's time: nothing");
const midpop = inked(engine.render(1.1));
const settled = inked(engine.render(2.5));
assert.equal(settled, 48 * 28, "after it: the shape, whole");
assert.ok(midpop > 0 && midpop < settled, `/pop is under way at 1.1 s: ${midpop} of ${settled} pixels`);
// pktype: the typing plan is seeded, so these strings are the native engine's.
engine.open("<< /Size [64 36] /Duration 6 /FPS 30 >> animation /pktype use " +
  "/line (git push origin main) 11 << /Think 0.4 /Slips [5] >> typingplan def " +
  "/scene { line now typedat print (|) print 0 0 64 36 rectfill } def");
const typed = [0, 0.5, 1.5, 2, 3, 4.5, 6].map((t) => { engine.render(t); return engine.takePrinted(); });
assert.deepEqual(typed, ["|", "g|", "git |", "git pi|", "git p|", "git push origin main|", "git push origin main|"],
  "typing a line, slip and all, as the native engine types it");
// pkaudio: beats from a recorded signal, as the native engine finds them (12 beats and a
// tempo near 120 bpm by 6 s, from a pulse every half second, the 12th the onset at 6 s
// itself (#682): the same data, as a --signals CSV, gave exactly this natively).
engine.open("<< /Size [64 36] /Duration 8 /FPS 10 /Background [0 0 0] >> animation /pkaudio use " +
  "/scene { audiobeats =only ( ) print audioquiet { 1 } { 0 } ifelse =only ( ) print audiotempo round cvi =only " +
  "0 0 64 36 rectfill } def");
for (let k = 0; k <= 160; k++) {
  const t = k * 0.05;
  const level = 0.05 + 0.85 * Math.exp(-(t % 0.5) * 10);
  engine.recordSignal("audio.level", t, level);
  engine.recordSignalBank("audio.band", t, [level, level * 0.5, level * 0.25, level * 0.1]);
  if (k > 0 && k % 10 === 0) engine.event("audio.onset", t);
}
engine.render(3);
assert.match(engine.takePrinted(), /^\d+ 0 /, "a pulse every half second is not quiet");
engine.render(6);
assert.equal(engine.takePrinted(), "12 0 120", "pkaudio follows the tempo as the native engine does");
engine.open("<< /Size [64 36] /Duration 8 /FPS 10 >> animation /pkaudio use /scene { audioquiet { 1 } { 0 } ifelse =only 0 0 64 36 rectfill } def");
for (let k = 0; k <= 80; k++) { engine.recordSignal("audio.level", k * 0.1, 0); engine.recordSignalBank("audio.band", k * 0.1, [0, 0, 0, 0]); }
engine.render(6);
assert.equal(engine.takePrinted(), "1", "silence for seconds reads as quiet");
engine.close();

console.log(`wasm ok: ${(bytes.length / 1e6).toFixed(1)} MB, hello.ps at ${perFrame.toFixed(2)} ms/frame`);
