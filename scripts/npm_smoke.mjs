// Smoke test of the npm package (#205): install a packed tarball into a
// fresh project, as a user would, and use it from there.
//   scripts/build_npm.sh --pack out/npm-pack && node scripts/npm_smoke.mjs out/npm-pack/psanim-X.Y.Z.tgz
//
// In Node it renders a catalog clock through the package's "." export (the
// "node" condition) and watches it tick; it resolves every export; and it
// imports `<name>/player` and `<name>/widget` against the fake DOM of
// web/test/dom.mjs, which shows their imports (drivers, workers, the
// engine) resolve from inside the installed package. The package name is
// read from the tarball. No registry is used: the package has no
// dependencies.
import { execFileSync } from "node:child_process";
import { mkdtempSync, mkdirSync, writeFileSync, existsSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const tarball = resolve(process.argv[2] ?? "");
if (!process.argv[2] || !existsSync(tarball)) {
  console.error("usage: node scripts/npm_smoke.mjs <package>.tgz");
  process.exit(2);
}
const domShim = pathToFileURL(fileURLToPath(new URL("../web/test/dom.mjs", import.meta.url))).href;
const manifest = JSON.parse(execFileSync("tar", ["-xzOf", tarball, "package/package.json"], { encoding: "utf8" }));
const name = manifest.name;

const dir = mkdtempSync(join(tmpdir(), "psanim-npm-smoke-"));
try {
  writeFileSync(join(dir, "package.json"), JSON.stringify({ name: "smoke", private: true, type: "module" }));
  execFileSync("npm", ["install", "--no-audit", "--no-fund", "--ignore-scripts", tarball], { cwd: dir, stdio: "inherit" });
  mkdirSync(join(dir, "check"));
  // The test file lives in the project, so a bare `import "psanim"` resolves
  // from node_modules there, as it would for a user.
  writeFileSync(join(dir, "check", "check.mjs"), `
import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
import * as pkg from ${JSON.stringify(name)};

const at = (spec) => fileURLToPath(import.meta.resolve(spec));

// Every export resolves to a file that is there.
for (const spec of ["", "/player", "/player.js", "/widget", "/widget.js", "/psanim.wasm", "/package.json"]) {
  assert.ok(existsSync(at(${JSON.stringify(name)} + spec)), "export " + spec + " resolves to a file");
}
const manifest = JSON.parse(readFileSync(at(${JSON.stringify(name)} + "/package.json"), "utf8"));
for (const types of [manifest.types, manifest.exports["."].types, manifest.exports["./player"].types, manifest.exports["./widget"].types]) {
  assert.ok(existsSync(new URL("../node_modules/${name}/" + types, import.meta.url)), types + " is in the package");
}
assert.ok(readFileSync(at(${JSON.stringify(name)} + "/psanim.wasm")).length > 1_000_000, "the wasm is the engine");

// The engine, headless: a catalog clock ticks.
assert.equal(typeof pkg.loadEngine, "function");
assert.equal(typeof pkg.PsAnim, "function");
const engine = await pkg.loadEngine();
assert.ok(engine instanceof pkg.PsAnim);
assert.ok(engine.catalogNames().includes("clock-digital"), "the catalog is in the engine");
const meta = engine.open(engine.catalog("clock-digital"), { scale: 0.25, params: { Signal: "clock", Theme: "amber" } });
assert.equal(meta.title, "Digital clock");
const second = (s) => { engine.setSignal("clock", 12 * 3600 + 34 * 60 + s); return Uint8Array.from(engine.render(0).data); };
const a = second(56), b = second(57);
assert.ok(a.some((v) => v > 200), "the clock draws something bright");
assert.notDeepEqual(a, b, "a second later the clock's picture is different");
assert.deepEqual(second(56), a, "and a frame is a function of its inputs");
assert.throws(() => engine.open("1 (a) add"), (e) => e instanceof pkg.PsAnimError && e.info.kind === "typecheck");
engine.close();

// The elements, against the fake DOM: their imports resolve in the package.
await import(${JSON.stringify(domShim)});
const defined = {};
globalThis.customElements = { define: (tag, cls) => { defined[tag] = cls; } };
const player = await import(${JSON.stringify(name + "/player")});
const widget = await import(${JSON.stringify(name + "/widget")});
assert.equal(defined["psanim-player"], player.PsAnimPlayer);
assert.equal(defined["psanim-widget"], widget.PsAnimWidget);
assert.equal(typeof widget.secondsSinceMidnight(), "number");
console.log("npm smoke ok: " + ${JSON.stringify(name + "@" + manifest.version)} + ", " + engine.constructor.name + " renders, " + Object.keys(defined).join(" and ") + " register");
`);
  execFileSync(process.execPath, [join(dir, "check", "check.mjs")], { cwd: dir, stdio: "inherit" });
} finally {
  rmSync(dir, { recursive: true, force: true });
}
