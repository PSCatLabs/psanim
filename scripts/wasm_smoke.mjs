// Smoke test of the browser build in Node: load, render, signals, errors, limits.
//   scripts/build_wasm.sh && node scripts/wasm_smoke.mjs
import { readFileSync } from "node:fs";
import assert from "node:assert/strict";
import { PsAnim } from "../web/psanim.js";
import { pointerReadings, openMovie, drawFrame } from "../web/widget-core.js";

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
engine.open("<< /Size [16 8] >> animation /scene { /audio.band 3 signalbank aload pop setrgbcolor 0 0 16 8 rectfill } def");
engine.setSignalBank("audio.band", [1, 0.5, 0]);
assert.deepEqual([...engine.render(0).data.slice(0, 3)].map((v) => Math.round(v / 127.5) / 2), [1, 0.5, 0], "a signal bank reaches the program");
engine.recordSignalBank("audio.band", 0, [0, 0, 0]);
engine.recordSignalBank("audio.band", 1, Float64Array.of(1, 1, 1));
assert.ok(Math.abs(engine.render(0.5).data[2] - 128) <= 1, "a recorded bank keeps its past");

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
// pkphysics (#310): the same world, steps and inputs give the same bits as
// the native engine, whose output crates/psanim/tests/physics.rs keeps.
const physics = (name) => readFileSync(new URL(`../crates/psanim/tests/physics/${name}`, import.meta.url), "utf8");
engine.open(physics("determinism.ps"));
engine.takePrinted();
engine.render(4);
assert.equal(engine.takePrinted(), physics("determinism.txt"), "pkphysics steps to the native engine's bits");
engine.close();

console.log(`wasm ok: ${(bytes.length / 1e6).toFixed(1)} MB, hello.ps at ${perFrame.toFixed(2)} ms/frame`);
