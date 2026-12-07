// psanim for a browser or a bundler (the "default" export condition).
//
//   import { loadEngine } from "psanim";
//   const engine = await loadEngine();          // fetches psanim.wasm beside this file
//   engine.open(engine.catalog("clock-digital"), { params: { Signal: "clock" } });
//   const frame = engine.render(1.25);          // { width, height, data }
//
// The elements are separate imports, so a page that only renders frames
// does not register them:
//
//   import "psanim/player";    // <psanim-player>
//   import "psanim/widget";    // <psanim-widget>

import { PsAnim } from "./psanim.js";

export { PsAnim, PsAnimError } from "./psanim.js";

/**
 * Fetch and instantiate the engine. `url` is where psanim.wasm is served;
 * by default the copy beside this file, which a bundler (Vite, webpack,
 * esbuild) turns into an asset of the build.
 * @param {string | URL} [url]
 * @returns {Promise<PsAnim>}
 */
export function loadEngine(url = new URL("./psanim.wasm", import.meta.url)) {
  return PsAnim.load(url);
}
