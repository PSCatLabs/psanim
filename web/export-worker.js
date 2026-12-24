// export-worker.js: a movie rendered to a video file (export.js) in a
// Worker of its own, so the page and its player run on meanwhile.
// <psanim-player>'s exportVideo starts it, one per export.
//
// The page posts { module, text, format, sound, params, signals,
// soundtrack, sounds } (a compiled psanim.wasm, the program, and
// exportVideo's options: the sound files decoded, which a Worker cannot do)
// and gets back
//   { started: true }             first, so the page knows the script ran
//   { progress: [done, total] }   after each frame
//   { ok: true, value }           exportVideo's result (the blob included)
//   { ok: false, info, text, ps } the error: a PsAnimError's info when `ps`

import { PsAnim, PsAnimError } from "./psanim.js";
import { exportVideo } from "./export.js";

self.onmessage = async (m) => {
  const d = m.data;
  self.postMessage({ started: true });
  try {
    const engine = new PsAnim(await WebAssembly.instantiate(d.module, {}));
    const value = await exportVideo(engine, d.text, {
      format: d.format,
      sound: d.sound,
      params: d.params,
      signals: d.signals,
      soundtrack: d.soundtrack,
      sounds: d.sounds,
      onProgress: (done, total) => self.postMessage({ progress: [done, total] }),
    });
    self.postMessage({ ok: true, value });
  } catch (e) {
    self.postMessage({
      ok: false,
      info: e instanceof PsAnimError ? e.info : { message: String(e?.message ?? e) },
      text: String(e?.message ?? e),
      ps: e instanceof PsAnimError,
    });
  }
};
