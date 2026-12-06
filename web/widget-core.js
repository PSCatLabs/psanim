// widget-core.js: what <psanim-widget> and <psanim-player> do with an
// engine, wherever the engine runs (in the page, or in the element's
// Worker: widget-worker.js).

/**
 * Open a widget's movie on `engine` and size `canvas` to it.
 * `o`: { text, entry, params, scale, want }: the program text or a catalog
 * entry's name; its params; pixels per canvas unit, or none to fit `want`
 * device pixels across, at most `maxScale` pixels per unit (2 unless
 * given). Returns { meta, scale, printed }: `printed` is what the program
 * printed while it opened (the code before `animation` and the setup).
 */
export function openMovie(engine, canvas, o) {
  let text = o.text;
  if (o.entry) {
    text = engine.catalog(o.entry);
    if (text == null) throw new Error(`no catalog entry named ${o.entry}`);
  }
  if (!text) throw new Error("the widget has no program");
  const params = o.params ?? {};
  let scale = o.scale;
  if (!(scale > 0)) {
    const probe = engine.open(text, { scale: 0.05, params });
    const want = o.want || probe.width;
    scale = Math.max(0.05, Math.min(o.maxScale > 0 ? Math.min(2, o.maxScale) : 2, want / probe.width));
  }
  const meta = engine.open(text, { scale, params });
  canvas.width = meta.pixel_width;
  canvas.height = meta.pixel_height;
  return { meta, scale, printed: engine.takePrinted() };
}

/**
 * The readings of the pointer anywhere on the page (`pointerx`,
 * `pointery`) to record for the frame at movie time `at`, the pointer being
 * at `x`, `y` in canvas units: [[name, t, value], ...]. A reading is
 * recorded when the pointer has moved, with the old place again at the
 * last frame's time, so the movie reads it still until then and moving
 * since (`signalago` does not glide across a long rest). The first frame,
 * and a time earlier than the last reading or the last frame (a loop's new
 * round, which restarts the track), record where it is now. `rec` is the widget's
 * state for this, {} for a movie just opened.
 */
export function pointerReadings(rec, at, x, y) {
  const out = [];
  const last = rec.last;
  if (!last || at < last.t || (rec.prevAt !== undefined && at < rec.prevAt)) {
    // A new round whose time is past the last reading would only add to the
    // old round's track: a reading earlier than every one restarts it.
    if (last && at >= last.t) {
      const before = last.t - 1;
      out.push(["pointerx", before, x], ["pointery", before, y]);
    }
    out.push(["pointerx", at, x], ["pointery", at, y]);
  } else if (x !== last.x || y !== last.y) {
    if (rec.prevAt > last.t && rec.prevAt < at) {
      out.push(["pointerx", rec.prevAt, last.x], ["pointery", rec.prevAt, last.y]);
    }
    out.push(["pointerx", at, x], ["pointery", at, y]);
  }
  if (out.length) rec.last = { t: at, x, y };
  rec.prevAt = at;
  return out;
}

/**
 * Record `readings` ([[name, t, value], ...]: the pointer, above), set
 * `signals` ([[name, value], ...]), render the moment `at` and draw it
 * on `ctx`. `audio`, from a widget that listens (audio-feed.js), is
 * { recordBanks: [[prefix, t, values]], record: [[name, t, value]],
 * events: [[name, t]], setBanks: [[prefix, values]] }: the bands and the
 * level recorded, the onsets added and the waveform banks set, in that
 * order, before everything else. Returns { ms, steps, slept, printed }, `printed` being what
 * the frame printed. When the engine knows the frame
 * would be the picture already on the canvas (it read no clock, or the
 * same time, or a time its `steadyfor` promise covers, and the signals and events it read are as they were), it is
 * not rendered: `slept` is true and the canvas is left alone.
 */
export function drawFrame(engine, ctx, at, signals, readings = [], audio = null) {
  if (audio) {
    for (const [prefix, t, values] of audio.recordBanks ?? []) engine.recordSignalBank(prefix, t, values);
    for (const [name, t, value] of audio.record ?? []) engine.recordSignal(name, t, value);
    for (const [name, t] of audio.events ?? []) engine.event(name, t);
    for (const [prefix, values] of audio.setBanks ?? []) engine.setSignalBank(prefix, values);
  }
  for (const [name, t, value] of readings) engine.recordSignal(name, t, value);
  for (const [name, value] of signals) engine.setSignal(name, value);
  if (engine.unchanged(at)) return { ms: 0, steps: 0, slept: true, printed: "" };
  const started = performance.now();
  let frame;
  try {
    frame = engine.render(at);
  } catch (e) {
    // The error's info.printed has what the frame printed: not again with
    // the next frame.
    engine.takePrinted();
    throw e;
  }
  const ms = performance.now() - started;
  ctx.putImageData(new ImageData(frame.data, frame.width, frame.height), 0, 0);
  return { ms, steps: engine.lastSteps, slept: false, printed: engine.takePrinted() };
}
