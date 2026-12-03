// Smoke test of the browser build in Node: load, render, signals, errors, limits.
//   scripts/build_wasm.sh && node scripts/wasm_smoke.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { PsAnim } from "../web/psanim.js";

const bytes = readFileSync(new URL("../web/psanim.wasm", import.meta.url));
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
engine.open("<< /Size [16 8] >> animation /scene { /cpu 0.5 signalago 0 0 setrgbcolor 0 0 16 8 rectfill } def");
engine.recordSignal("cpu", 0, 0);
engine.recordSignal("cpu", 1, 1);
assert.ok(Math.abs(engine.render(1).data[0] - 128) <= 1, "recorded signals keep their past");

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
engine.close();

console.log(`wasm ok: ${(bytes.length / 1e6).toFixed(1)} MB, hello.ps at ${perFrame.toFixed(2)} ms/frame`);
