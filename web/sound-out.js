// sound-out.js: a widget plays the sounds its movie makes (`sound` in a
// simulation's step, #473) with Web Audio, for <psanim-widget sound> (#477).
// The design is docs/audio.md, "Sound out (design notes)"; the macOS host
// does the same with its own mixer (#476), by the same timing rule (less
// the persistent movie's tick, below, which it does not take off yet).
//
// Each frame's result carries the sounds its ticks made ({t, name, opts,
// catchup}) and the samples of any built-in voice (#474) it had not sent yet,
// made by the engine where it runs (the element's Worker) and kept here as
// AudioBuffers by name and options. A sound plays through a gain and a
// StereoPannerNode into the widget's own gain, on the page's AudioContext
// (audio-context.js), started with AudioBufferSourceNode.start(when):
//
//   when = shown + D - (tF - t), never before shown nor after shown + D
//
// (one tick sooner for a persistent movie, whose tick paints its own frame:
// `psanim render`'s rule, so a widget sounds where its film does), where
// `shown` is the context's time as the frame's result arrives (the
// picture goes up with it) plus a lead of the context's own processing
// time (`baseLatency`, at least one render quantum: a time already past
// when the audio thread sees it would start late, and closer to the next
// sound), `D` the interval between frames, `tF` the frame's movie time and
// `t` the tick's. A sound is thus at most one frame after its picture and
// never before it, and the sounds of one frame keep their spacing (to the
// sample in an OfflineAudioContext). Older than its frame by more than 0.25 s (or
// one interval, when that is longer) it is dropped: a frame drawn on waking
// runs many ticks at once. A catch-up sound (a replay) is never played. At
// most 32 sound at once; a new one stops the one that started first, fading
// it out over 10 ms (#637: cut, it clicked), as `stop` fades the whole mix.
//
// Nothing is made or played before the context runs: a page may start
// sound only after a user gesture (the browsers' autoplay rule), and the
// sounds of the frames before it are dropped, not queued.

import { audioContext } from "./audio-context.js";
import { voiceKey } from "./widget-core.js";

/** A sound this much older than its frame (seconds) is dropped. */
export const STALE_AFTER = 0.25;
/** At most this many sounds play at once. */
export const MAX_VOICES = 32;
/** How long a voice that gives way, and the mix on `stop`, take to fade
 * out (seconds): as a change of volume, and the macOS host's mixer. */
export const FADE = 0.01;

/** A smootherstep from `from` down to 0, for setValueCurveAtTime, which
 * joins its points with straight lines: at 129 points over 10 ms the
 * corners between them are far below a straight fade's two. */
export function fadeCurve(from, points = 129) {
  const c = new Float32Array(points);
  for (let i = 0; i < points; i++) {
    const u = 1 - i / (points - 1);
    c[i] = from * u * u * u * (10 + u * (6 * u - 15));
  }
  c[points - 1] = 0;
  return c;
}

/** Fade `param` from `from` (its value at `at`) to 0 over FADE from `at`;
 * false where the context cannot (a stand-in, an automation it refuses). */
function fadeOut(param, at, from = param?.value) {
  if (typeof param?.setValueCurveAtTime !== "function") return false;
  try {
    param.cancelScheduledValues?.(at);
    param.setValueCurveAtTime(fadeCurve(from), at, FADE);
    return true;
  } catch {
    return false;
  }
}
/** The widget's mix gain by default (the macOS host's default `volume`;
 * the widget's `volume` attribute sets it, widget.js DEFAULT_VOLUME). */
export const VOLUME = 0.6;

/**
 * The context time a sound made by the tick at movie time `t` starts, for a
 * frame of movie time `frameTime` shown at context time `shown`, frames
 * coming every `interval` seconds: one interval after the tick and never
 * before the frame that shows it, `shown + max(0, t + interval - tick -
 * frameTime)`, and never after `shown + interval`. `tick` is one tick
 * (1 / tick_rate) for a persistent movie, whose tick paints the frame at its
 * own time, else 0: `psanim render`'s rule (crates/psanim-cli/src/mix.rs
 * `place`), so a widget sounds where its film does. Null when the sound is
 * stale: older than the frame by more than 0.25 s, or than one interval
 * when that is longer (a widget drawing twice a second still sounds).
 */
export function playTime(t, frameTime, shown, interval, tick = 0) {
  const d = Math.max(0, interval);
  const age = frameTime - t;
  if (age > Math.max(STALE_AFTER, d)) return null;
  return Math.min(shown + d, shown + Math.max(0, t + d - (tick > 0 ? tick : 0) - frameTime));
}

const clamp = (x, lo, hi) => Math.min(hi, Math.max(lo, x));

/** Decoded sound files, per context and URL: fetched and decoded once. */
const decoded = new WeakMap(); // context -> url -> Promise<AudioBuffer | null>

function decodeFile(ctx, url, warn) {
  let byUrl = decoded.get(ctx);
  if (!byUrl) decoded.set(ctx, (byUrl = new Map()));
  let key = url;
  try { key = new URL(url, globalThis.document?.baseURI).href; } catch { /* a bare name outside a page */ }
  let p = byUrl.get(key);
  if (!p) {
    const entry = { buffer: null };
    p = fetch(key)
      .then((r) => {
        if (!r.ok) throw new Error(`${r.status}`);
        return r.arrayBuffer();
      })
      .then((bytes) => ctx.decodeAudioData(bytes))
      .then((b) => (entry.buffer = b))
      .catch((e) => {
        warn(`psanim-widget: cannot play the sound file ${url}: ${e?.message ?? e}`);
        return null;
      });
    p.entry = entry;
    byUrl.set(key, p);
  }
  return p;
}

/** One widget's sound out. `o.context`: an AudioContext (or an
 * OfflineAudioContext, for a test) of the caller's; default the page's,
 * made at the first `start()`. */
export class SoundOut {
  constructor({ context = null, volume = VOLUME, warn = (m) => console.warn(m) } = {}) {
    this.given = context;
    this.ctx = null;
    this.out = null;          // the widget's own gain, into the destination
    this.volume = volume;
    this.warn = warn;
    this.voices = new Map();  // voice key -> AudioBuffer (what the engine sent)
    this.files = new Map();   // sound name -> URL (the `sounds` property)
    this.fileGains = new Map(); // sound name -> the gain its entry gives (#194)
    this.playing = [];        // [{ src, nodes, when }] oldest first
    this.fading = new Set();  // voices that gave way, fading out (#637)
    this.warned = new Set();  // names already warned about
    this.stats = { played: 0, dropped: 0, afterSum: 0, afterMax: 0, jitterSum: 0, jitterMax: 0, jitterCount: 0 };
    this.logged = false;      // the latency was logged
    this.last = null;         // { shown, frameTime } of the last frame with sounds
  }

  /** Whether sounds play now: the context exists and runs (or is an
   * OfflineAudioContext, which renders when asked and needs no gesture). */
  get running() {
    if (!this.ctx) return false;
    return this.ctx.state === "running" ||
      (typeof OfflineAudioContext !== "undefined" && this.ctx instanceof OfflineAudioContext && this.ctx.state !== "closed");
  }

  /** The sample rate voices are made at, or null before the context exists. */
  get rate() {
    return this.ctx?.sampleRate ?? null;
  }

  /** Make the context (or take the one given) and ask it to run. Call it
   * from a user gesture: a page's context runs only after one. Resolves
   * once it runs (or stays suspended: a later gesture tries again). */
  start() {
    if (!this.ctx) {
      this.ctx = this.given ?? audioContext();
      this.out = this.ctx.createGain();
      this.out.gain.value = this.volume;
      this.glide = null;
      this.out.connect(this.ctx.destination);
      for (const url of this.files.values()) decodeFile(this.ctx, url, (m) => this.#warnOnce(url, m));
    }
    const ctx = this.ctx;
    const done = this.running || typeof ctx.resume !== "function"
      ? Promise.resolve()
      : ctx.resume().catch(() => {});
    return done;
  }

  /** The widget's volume, 0 to 1, for its sounds from now and those
   * playing (a short glide on a running context, so the change does not
   * click). */
  setVolume(v) {
    this.volume = clamp(Number(v), 0, 1);
    if (!Number.isFinite(this.volume)) this.volume = VOLUME;
    const g = this.out?.gain;
    if (!g) return;
    if (typeof g.setTargetAtTime === "function" && this.running) {
      const t0 = this.ctx.currentTime;
      g.cancelScheduledValues?.(t0);
      g.setTargetAtTime(this.volume, t0, 0.01);
      this.glide = { from: g.value, to: this.volume, t0 };
    } else {
      this.glide = null;
      g.value = this.volume;
    }
  }

  /** The `sounds` map: a sound's name to a file's URL, or to
   * `{ file: URL, gain: 0..1 }` (#194, the shape `psanim render --sounds`
   * and the macOS host take), used instead of the built-in voice of that
   * name, or as a new name. An entry of another shape is left out, with a
   * warning. */
  setFiles(map) {
    this.files = new Map();
    this.fileGains = new Map();
    for (const [name, v] of Object.entries(map ?? {})) {
      const url = typeof v === "string" ? v : v?.file;
      const gain = typeof v === "string" || v?.gain == null ? 1 : v.gain;
      const ok = name && typeof url === "string" && url && typeof gain === "number" && gain >= 0 && gain <= 1
        && (typeof v === "string" || Object.keys(v).every((k) => k === "file" || k === "gain"));
      if (!ok) {
        this.#warnOnce(`sounds ${name}`, `psanim-widget: sounds: ${name} is not a URL or { file: URL, gain: 0 to 1 }; left out`);
        continue;
      }
      this.files.set(name, url);
      this.fileGains.set(name, gain);
    }
    if (this.ctx) for (const url of this.files.values()) decodeFile(this.ctx, url, (m) => this.#warnOnce(url, m));
  }

  /** What a frame sends along with its sounds, for the engine
   * (widget-core.js drawFrame): null while nothing plays, so no voice is
   * made before the gesture. `epoch` says which cache it fills. */
  request(epoch) {
    if (!this.running) return null;
    return { rate: this.ctx.sampleRate, epoch, files: [...this.files.keys()] };
  }

  /** Forget the voices (a new engine, or another rate): the engine sends
   * them again. */
  clearVoices() {
    this.voices.clear();
  }

  /** The time a frame's sounds count from: now, plus the lead (above). */
  shownTime() {
    const c = this.ctx;
    if (!c) return 0;
    const quantum = 128 / c.sampleRate;
    return c.currentTime + Math.max(quantum, Number(c.baseLatency) || 0);
  }

  /** The voices a frame's result carried (drawFrame's `voices`). Never
   * throws: a voice the context cannot take is a warning. */
  addVoices(v) {
    try {
      this.#addVoices(v);
    } catch (e) {
      this.#warnOnce("addVoices", `psanim-widget: cannot keep a voice: ${e?.message ?? e}`);
    }
  }

  #addVoices(v) {
    if (!v || !this.ctx) return;
    if (v.reset) this.voices.clear();
    if (v.rate !== this.ctx.sampleRate) return;
    for (const [key, samples] of v.list ?? []) {
      if (!samples?.length) continue;
      const b = this.ctx.createBuffer(1, samples.length, v.rate);
      b.copyToChannel(samples, 0);
      this.voices.set(key, b);
    }
    for (const [name, message] of v.warnings ?? []) this.#warnOnce(name, `psanim-widget: no sound ${name}: ${message}`);
  }

  /**
   * Play a frame's `sounds` ({t, name, opts, catchup}), the frame being of
   * movie time `frameTime`, frames coming every `interval` seconds, shown at
   * context time `shown` (`shownTime()`, by default); `tick` as `playTime`
   * takes it (a persistent movie's tick). Returns how many were
   * played and dropped (a catch-up sound is neither). Never throws: a
   * sound the context cannot start is dropped, with a warning.
   */
  play(sounds, { frameTime, interval, shown = this.shownTime(), tick = 0 } = {}) {
    let played = 0;
    let dropped = 0;
    const fresh = (sounds ?? []).filter((s) => !s.catchup);
    if (!fresh.length) return { played, dropped };
    if (!this.running) {
      this.stats.dropped += fresh.length;
      return { played, dropped: fresh.length };
    }
    for (const s of fresh) {
      const when = playTime(s.t, frameTime, shown, interval, tick);
      const opts = s.opts ?? {};
      let buffer = null;
      let gain = 1;
      const url = this.files.get(s.name);
      if (url != null) {
        buffer = decodeFile(this.ctx, url, (m) => this.#warnOnce(url, m)).entry.buffer;
        // A file is played at the sound's /Gain times its entry's gain; a
        // voice has the /Gain built in.
        gain = clamp(Number(opts.Gain ?? 1), 0, 1) * (this.fileGains.get(s.name) ?? 1);
      } else {
        buffer = this.voices.get(voiceKey(s.name, opts)) ?? null;
      }
      if (when == null || !buffer) {
        dropped++;
        continue;
      }
      let started = false;
      try {
        started = this.#start(buffer, when, gain || 0, clamp(Number(opts.Pan ?? 0) || 0, -1, 1));
      } catch (e) {
        this.#warnOnce("start", `psanim-widget: cannot start a sound: ${e?.message ?? e}`);
      }
      if (!started) {
        dropped++;
        continue;
      }
      played++;
      this.stats.afterSum += when - shown;
      this.stats.afterMax = Math.max(this.stats.afterMax, when - shown);
    }
    if (played && !this.logged) {
      // What the browser says of its output, once it plays: a sound is heard
      // about this much after its context time (docs/audio.md, "Live").
      this.logged = true;
      const c = this.ctx;
      console.info?.(`psanim-widget: sound on, ${c.sampleRate} Hz, baseLatency ${ms(c.baseLatency)}, outputLatency ${ms(c.outputLatency)}`);
    }
    this.stats.played += played;
    this.stats.dropped += dropped;
    // How much the frames wander against the movie's clock as they arrive:
    // the error in the spacing of two sounds from different frames.
    const l = this.last;
    if (l && frameTime > l.frameTime && frameTime - l.frameTime < 1) {
      const j = Math.abs((shown - l.shown) - (frameTime - l.frameTime));
      this.stats.jitterSum += j;
      this.stats.jitterMax = Math.max(this.stats.jitterMax, j);
      this.stats.jitterCount++;
    }
    this.last = { shown, frameTime };
    return { played, dropped };
  }

  /** Start `buffer` at `when`; false when 32 are sounding then that all
   * start sooner (it would be the first to go). */
  #start(buffer, when, gain, pan) {
    const ctx = this.ctx;
    // Kept in order of when they start: the first to go is the one that
    // starts first, which may be this one.
    let i = this.playing.length;
    while (i > 0 && this.playing[i - 1].when > when) i--;
    if (i === 0 && this.playing.length >= MAX_VOICES) return false;
    while (this.playing.length >= MAX_VOICES) {
      this.#release(this.playing.shift());
      i--;
    }
    const src = ctx.createBufferSource();
    src.buffer = buffer;
    const g = ctx.createGain();
    g.gain.value = gain;
    const p = ctx.createStereoPanner();
    p.pan.value = pan;
    src.connect(g);
    g.connect(p);
    p.connect(this.out);
    const voice = { src, gain: g.gain, nodes: [src, g, p], when };
    src.onended = () => {
      const k = this.playing.indexOf(voice);
      if (k >= 0) this.playing.splice(k, 1);
      this.#end(voice, false);
    };
    try {
      src.start(Math.max(when, 0));
    } catch (e) {
      this.#end(voice, false);
      throw e;
    }
    this.playing.splice(Math.max(0, i), 0, voice);
    return true;
  }

  /** A voice that gave way: one sounding fades out over FADE, then stops;
   * one not started yet stops at once (nothing to cut). */
  #release(voice) {
    // From the first time the audio thread has not rendered yet, as a
    // sound's start: a fade at `currentTime` may already be past.
    const now = this.shownTime();
    if (!(voice.when < now) || !fadeOut(voice.gain, now)) {
      this.#end(voice, true);
      return;
    }
    this.fading.add(voice);
    voice.src.onended = () => { this.fading.delete(voice); this.#end(voice, false); };
    try {
      voice.src.stop(now + FADE);
    } catch {
      this.fading.delete(voice);
      this.#end(voice, true);
    }
  }

  #end(voice, stop) {
    if (stop) {
      voice.src.onended = null;
      try { voice.src.stop(); } catch { /* not started, or over */ }
    }
    for (const n of voice.nodes) {
      try { n.disconnect(); } catch { /* already */ }
    }
  }

  #warnOnce(key, message) {
    if (this.warned.has(key)) return;
    this.warned.add(key);
    this.warn(message);
  }

  /** The counts since the start: played, dropped, how long after its
   * picture a sound starts (mean and most, ms), how much the frames wander
   * (mean and most, ms), and what the browser says of its latency now (s;
   * null where it does not say). */
  report() {
    const s = this.stats;
    const c = this.ctx;
    const msOf = (x) => Math.round(x * 1e4) / 10;
    return {
      played: s.played,
      dropped: s.dropped,
      afterPictureMeanMs: s.played ? msOf(s.afterSum / s.played) : null,
      afterPictureMaxMs: s.played ? msOf(s.afterMax) : null,
      jitterMeanMs: s.jitterCount ? msOf(s.jitterSum / s.jitterCount) : null,
      jitterMaxMs: s.jitterCount ? msOf(s.jitterMax) : null,
      baseLatency: c?.baseLatency ?? null,
      outputLatency: c?.outputLatency ?? null,
    };
  }

  /** Stop every sound and let the context go (it is the page's, shared).
   * On a running context the mix fades out over FADE first, and each
   * voice stops at its end (#637: cut, it clicked). */
  stop() {
    const out = this.out;
    const voices = this.playing.splice(0);
    const now = this.shownTime();   // as #release: a time not rendered yet
    // Those not started yet stop at once: nothing of them is heard.
    const sounding = voices.filter((v) => v.when < now);
    for (const v of voices) if (!(v.when < now)) this.#end(v, true);
    // Those that gave way are still fading through the mix (Codex, PR
    // #640): the mix stays connected until they end too. Their stop is
    // already set, no later than the mix's fade ends.
    const fading = [...this.fading];
    this.fading.clear();
    // A volume glide may still run: the fade starts from where it will be
    // at `now` (Codex, PR #640: from the gain before it, it stepped).
    const gl = this.glide;
    const from = gl && now > gl.t0 ? gl.to + (gl.from - gl.to) * Math.exp(-(now - gl.t0) / 0.01) : out?.gain.value;
    if (out && sounding.length + fading.length && this.running && fadeOut(out.gain, now, from)) {
      let left = sounding.length + fading.length;
      const gone = (v) => {
        this.#end(v, false);
        if (--left === 0) { try { out.disconnect(); } catch { /* already */ } }
      };
      for (const v of fading) v.src.onended = () => gone(v);
      for (const v of sounding) {
        v.src.onended = () => gone(v);
        try { v.src.stop(now + FADE); } catch { v.src.onended = null; gone(v); }
      }
    } else {
      for (const v of [...sounding, ...fading]) this.#end(v, true);
      try { out?.disconnect(); } catch { /* already */ }
    }
    this.out = null;
    this.ctx = null;
    this.voices.clear();
    this.last = null;
  }
}

function ms(s) {
  return typeof s === "number" ? `${(s * 1000).toFixed(1)} ms` : "not given";
}
