// widget-core.js: what <psanim-widget> and <psanim-player> do with an
// engine, wherever the engine runs (in the page, or in the element's
// Worker: widget-worker.js).

/** A picture this near a box's shape fills it (it is stretched over the
 * whole box): a canvas is whole units, so a picture made to a box's shape
 * can be a hair off it. The macOS host's `fillTolerance`. */
export const FILL_TOLERANCE = 0.01;

/** Whether a picture of shape `aspect` (width over height) fills a box
 * `w` by `h`, within FILL_TOLERANCE. */
export function fillsBox(aspect, w, h) {
  if (!(aspect > 0 && w > 0 && h > 0)) return false;
  const s = w / h;
  return Math.abs(aspect - s) / s <= FILL_TOLERANCE;
}

/** The `Aspect` param for a box `w` by `h`: its width over its height, to
 * six places (as the macOS host passes it). */
export function aspectParam(w, h) {
  return Math.round((w / h) * 1e6) / 1e6;
}

/** Local seconds since midnight, with the fraction: the `clock` signal,
 * what the catalog clocks read with `/Signal /clock`. */
export function secondsSinceMidnight(d = new Date()) {
  return d.getHours() * 3600 + d.getMinutes() * 60 + d.getSeconds() + d.getMilliseconds() / 1000;
}

/** Local seconds since Monday 00:00, with the fraction: the `weektime`
 * signal, what `weektime` reads outside a playlist and inside one given
 * `/Clock /signal` (Monday is day 0, as psanim counts). */
export function secondsSinceMonday(d = new Date()) {
  return ((d.getDay() + 6) % 7) * 86400 + secondsSinceMidnight(d);
}

/** What to announce when the words a widget shows go from `before` to
 * `after` (#688): the words that changed, where that is well defined,
 * else all of `after`. Words are split at spaces. Kept from the start and
 * the end alike, the run between is what changed ("CPU 67 %" to "CPU 70 %"
 * says "70"; a chat's new message between the old ones and the footer
 * says the message); a list that scrolled on, its end now its start, says
 * what came in at the end. A change that only took words away, or that
 * shares no word at either end, says all of `after`. */
export function changedWords(before, after) {
  const a = before ? before.split(" ") : [];
  const b = after ? after.split(" ") : [];
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  let s = 0;
  while (s < a.length - p && s < b.length - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++;
  if (p + s > 0) {
    const run = b.slice(p, b.length - s);
    return run.length ? run.join(" ") : after;
  }
  // Scrolled: the longest end of `before` that starts `after`.
  for (let k = Math.min(a.length, b.length - 1); k > 0; k--) {
    let same = true;
    for (let i = 0; i < k && same; i++) same = a[a.length - k + i] === b[i];
    if (same) return b.slice(k).join(" ");
  }
  return after;
}

/** The wall-clock signals both elements set before every frame:
 * [["clock", s], ["weektime", s]], read from one `Date`. */
export function clockSignals(d = new Date()) {
  return [["clock", secondsSinceMidnight(d)], ["weektime", secondsSinceMonday(d)]];
}

/** The words (engine.frameText) of the last frame each engine drew, for
 * drawFrame to send only a change. */
const shownText = new WeakMap();

/**
 * Open a widget's movie on `engine` and size `canvas` to it.
 * `o`: { text, entry, params, scale, want, wantHeight, box, shape }: the
 * program text or a catalog entry's name; its params; pixels per canvas
 * unit, or none to fit `want` device pixels across (and, given
 * `wantHeight`, that many down: the picture fits inside both), at most
 * `maxScale` pixels per unit (2 unless given).
 * `box` ([width, height], a widget with `fill`): the box the picture
 * fills. A movie that takes `/Aspect` (it asks for it in its setup) is
 * given the box's shape as its `Aspect` param, unless it is its own shape
 * already (within FILL_TOLERANCE) or `params` has an `Aspect`. `shape`
 * ({ own, takes }: the movie's shape with no `Aspect` given, and whether
 * it takes one), when an earlier open found it; else a probe finds it.
 * Returns { meta, scale, printed, shape, aspect }: `printed` is what the
 * program printed while it opened (the code before `animation` and the
 * setup); `shape` as above (null without `box`), `aspect` the `Aspect`
 * given for the box (null for none). `signals`: a signals CSV's text
 * (PsAnim.open's `signals`), given to every open.
 */
export function openMovie(engine, canvas, o) {
  let text = o.text;
  if (o.entry) {
    text = engine.catalog(o.entry);
    if (text == null) throw new Error(`no catalog entry named ${o.entry}`);
  }
  if (!text) throw new Error("the widget has no program");
  let params = o.params ?? {};
  const signals = o.signals ?? null;   // a signals CSV's text, for every open
  let shape = null;
  let aspect = null;
  if (o.box && !Object.hasOwn(params, "Aspect")) {
    shape = o.shape ?? null;
    if (!shape) {
      const own = engine.open(text, { scale: 0.05, params, signals });
      engine.takePrinted();   // printed again by the open below
      shape = { own: own.width / own.height, takes: Object.hasOwn(own.params ?? {}, "Aspect") };
    }
    const [w, h] = o.box;
    if (shape.takes && !fillsBox(shape.own, w, h)) {
      aspect = aspectParam(w, h);
      params = { ...params, Aspect: aspect };
    }
  }
  let scale = o.scale;
  if (!(scale > 0)) {
    const probe = engine.open(text, { scale: 0.05, params, signals });
    const want = o.want || probe.width;
    let fit = want / probe.width;
    if (o.wantHeight > 0) fit = Math.min(fit, o.wantHeight / probe.height);
    scale = Math.max(0.05, Math.min(o.maxScale > 0 ? Math.min(2, o.maxScale) : 2, fit));
  }
  const meta = engine.open(text, { scale, params, signals });
  shownText.delete(engine);   // a new movie's first frame says its words
  canvas.width = meta.pixel_width;
  canvas.height = meta.pixel_height;
  return { meta, scale, printed: engine.takePrinted(), shape, aspect };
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

/** The event track a press on the hit region `name` adds to: `hit.NAME`,
 * which the movie reads with `/hit.NAME sinceevent` (#655). */
export function hitTrack(name) {
  return `hit.${name}`;
}

/**
 * A press at (`x`, `y`), canvas units with y up: the names of the hit
 * regions (`hitregion`) of the last frame drawn that hold it, topmost
 * first, and, when one does and `t` is given, an event at movie time `t`
 * (the press's) on the topmost's track (`hitTrack`), added to the set
 * `tracks` for `clearHits`. One call, so no frame can be drawn between the
 * question and the event.
 */
export function pressAt(engine, x, y, t, tracks = null) {
  const names = engine.hitsAt(x, y);
  if (names.length && typeof t === "number") {
    const track = hitTrack(names[0]);
    engine.event(track, t);
    tracks?.add(track);
  }
  return names;
}

/** Forget the events of every track in `tracks` (`pressAt`'s): a loop
 * went round. Done where the presses are, in their order, so it takes
 * every press made before the loop went round, whenever the page heard
 * the answer, and none made after. */
export function clearHits(engine, tracks) {
  for (const track of tracks) engine.clearEvents(track);
  tracks.clear();
}

/**
 * Record `readings` ([[name, t, value], ...]: the pointer, above), set
 * `signals` ([[name, value], ...]) and `texts` ([[name, text], ...]; a null
 * text forgets it), render the moment `at` and draw it
 * on `ctx`. `audio`, from a widget that listens (audio-feed.js), is
 * { recordBanks: [[prefix, t, values]], record: [[name, t, value]],
 * events: [[name, t]], setBanks: [[prefix, values]] }: the bands and the
 * level recorded, the onsets added and the waveform banks set, in that
 * order, before everything else. Returns { ms, steps, slept, printed, sounds, text }, `printed` being what
 * the frame printed and `sounds` the sounds its ticks made (engine.takeSounds(): a
 * simulation's `step` says them; [] when it slept), and `text` the words it
 * shows (engine.frameText()) when they differ from the last frame's this
 * engine drew since the movie opened, else absent (a slept frame shows the
 * same words). When the engine knows the frame
 * would be the picture already on the canvas (it read no clock, or the
 * same time, or a time its `steadyfor` promise covers, and the signals and events it read are as they were), it is
 * not rendered: `slept` is true and the canvas is left alone.
 * `sound` ({ rate, epoch, files, cues }, from a widget whose sound plays:
 * sound-out.js `request`) asks for the samples of the built-in voices its
 * fresh sounds and the cues it took (`/Cues`, #194) need (`voicesFor`),
 * returned as `voices`, on a frame slept through too when it took cues.
 */
export function drawFrame(engine, ctx, at, signals, readings = [], audio = null, texts = [], sound = null) {
  if (audio) {
    for (const [prefix, t, values] of audio.recordBanks ?? []) engine.recordSignalBank(prefix, t, values);
    for (const [name, t, value] of audio.record ?? []) engine.recordSignal(name, t, value);
    for (const [name, t] of audio.events ?? []) engine.event(name, t);
    for (const [prefix, values] of audio.setBanks ?? []) engine.setSignalBank(prefix, values);
  }
  for (const [name, t, value] of readings) engine.recordSignal(name, t, value);
  for (const [name, value] of signals) engine.setSignal(name, value);
  for (const [name, text] of texts) engine.setText(name, text);
  if (engine.unchanged(at)) {
    const slept = { ms: 0, steps: 0, slept: true, printed: "", sounds: [] };
    // The page still plays the cues the frame took (#194): their voices.
    if (sound?.cues?.length) slept.voices = voicesFor(engine, sound.cues, sound);
    return slept;
  }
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
  const sounds = engine.takeSounds();
  const out = { ms, steps: engine.lastSteps, slept: false, printed: engine.takePrinted(), sounds };
  if (sound) out.voices = voicesFor(engine, sound.cues?.length ? [...sounds, ...sound.cues] : sounds, sound);
  const words = engine.frameText?.() ?? "";
  if (words !== shownText.get(engine)) {
    shownText.set(engine, words);
    out.text = words;
  }
  return out;
}

/** A voice's key: its name and the options it is made with, in order,
 * without `Pan` (where a sound sits is the mix's, so one buffer serves
 * every pan). */
export function voiceKey(name, opts = {}) {
  const keys = Object.keys(opts ?? {}).filter((k) => k !== "Pan").sort();
  return `${name}${JSON.stringify(keys.map((k) => [k, opts[k]]))}`;
}

/** The voice samples an engine has sent since its epoch began: at most this
 * many samples (32 MB of floats) before it starts afresh. */
export const VOICE_SAMPLES_KEPT = 1 << 23;
const sent = new WeakMap(); // engine -> { epoch, rate, keys, samples }

/**
 * The samples of the built-in voices `sounds` need that this engine has
 * not sent for `sound.epoch` and `sound.rate` yet (the page keeps them:
 * sound-out.js): { epoch, rate, reset, list: [[key, Float32Array]],
 * warnings: [[name, message]] }. A catch-up sound needs none, nor a name
 * in `sound.files` (the page's own file). Past VOICE_SAMPLES_KEPT the
 * record starts again and `reset` says so, for the page to forget its
 * copies too. A name or an option the engine refuses is a warning, once,
 * never the frame's error.
 */
export function voicesFor(engine, sounds, sound) {
  const { epoch, rate } = sound;
  const files = new Set(sound.files ?? []);
  let rec = sent.get(engine);
  let reset = false;
  if (!rec || rec.epoch !== epoch || rec.rate !== rate || rec.samples > VOICE_SAMPLES_KEPT) {
    reset = !!rec && rec.epoch === epoch && rec.rate === rate;
    rec = { epoch, rate, keys: new Set(), samples: 0 };
    sent.set(engine, rec);
  }
  const list = [];
  const warnings = [];
  for (const s of sounds) {
    if (s.catchup || files.has(s.name)) continue;
    const opts = Object.fromEntries(Object.entries(s.opts ?? {}).filter(([k]) => k !== "Pan"));
    const key = voiceKey(s.name, opts);
    if (rec.keys.has(key)) continue;
    rec.keys.add(key);
    try {
      const samples = engine.voice(s.name, opts, rate);
      rec.samples += samples.length;
      list.push([key, samples]);
    } catch (e) {
      warnings.push([s.name, String(e?.message ?? e)]);
    }
  }
  return { epoch, rate, reset, list, warnings };
}

/** A sound map read from `base` (the `sounds` attribute's URL): each
 * entry's file resolved relative to it, as `psanim render --sounds`
 * resolves a map's paths from its folder. An entry of another shape is
 * kept as it is, for `setFiles` to leave out with a warning. */
export function soundMapFrom(map, base) {
  const at = (f) => {
    try { return new URL(f, base).href; } catch { return f; }
  };
  const out = {};
  for (const [name, v] of Object.entries(map)) {
    if (typeof v === "string") out[name] = at(v);
    else if (v && typeof v === "object" && typeof v.file === "string") out[name] = { ...v, file: at(v.file) };
    else out[name] = v;
  }
  return out;
}

/** One entry of a `sounds` map: `v` a file's URL or { file: URL, gain: 0
 * to 1 }, as { url, gain }; null for any other shape. */
export function soundEntry(name, v) {
  const url = typeof v === "string" ? v : v?.file;
  const gain = typeof v === "string" || v?.gain == null ? 1 : v.gain;
  const ok = name && typeof url === "string" && url && typeof gain === "number" && gain >= 0 && gain <= 1
    && (typeof v === "string" || Object.keys(v).every((k) => k === "file" || k === "gain"));
  return ok ? { url, gain } : null;
}

/** The page's AudioContext, made or resumed now, within a gesture, even
 * while sound-out.js still loads: Safari starts a context only within one.
 * It is kept where audio-context.js keeps it (its CONTEXT_SLOT, with the
 * same options), so the sound out and the audio feed take this one; a page
 * without sound never loads that module, so it is not imported here. */
const CONTEXT_SLOT = Symbol.for("psanim.audioContext");
const CONTEXT_OPTIONS = { latencyHint: "interactive" };
export function resumePageContext() {
  try {
    globalThis[CONTEXT_SLOT] ??= new AudioContext(CONTEXT_OPTIONS);
    globalThis[CONTEXT_SLOT].resume().catch(() => {});
  } catch { /* no Web Audio */ }
}
