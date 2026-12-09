// psanim in Node (the "node" export condition): headless rendering.
//
//   import { loadEngine } from "psanim";
//   const engine = await loadEngine();          // reads psanim.wasm from this package
//   engine.open(engine.catalog("clock-digital"), { params: { Signal: "clock" } });
//   engine.setSignal("clock", 12 * 3600 + 34 * 60);
//   const { width, height, data } = engine.render(0);   // RGBA bytes
//
// The elements (`psanim/player`, `psanim/widget`) need a browser's DOM and
// are not usable here.

import { readFile } from "node:fs/promises";
import { PsAnim } from "./psanim.js";

export { PsAnim, PsAnimError } from "./psanim.js";

/**
 * Instantiate the engine from the psanim.wasm in this package, or from
 * `path` (a file path or a file: URL) when given.
 * @param {string | URL} [path]
 * @returns {Promise<PsAnim>}
 */
export async function loadEngine(path = new URL("./psanim.wasm", import.meta.url)) {
  return PsAnim.fromBytes(await readFile(path));
}
