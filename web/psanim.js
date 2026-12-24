// psanim.js: load the psanim WebAssembly module and render movies with it.
//
//   import { PsAnim } from "./psanim.js";
//   const engine = await PsAnim.load("psanim.wasm");
//   const meta = engine.open(source, { scale: 0.5 });   // throws PsAnimError
//   const frame = engine.render(1.25);                  // { width, height, data }
//   ctx.putImageData(new ImageData(frame.data, frame.width, frame.height), 0, 0);
//   engine.open(engine.catalog("clock-digital"), { params: { Signal: "clock" } });
//   engine.setSignal("clock", 12 * 3600);               // live inputs
//   engine.event("click", 3.2);                         // an event at movie time 3.2
//   if (!engine.unchanged(1.3)) draw(engine.render(1.3)); // skip a frame that would repeat
//   label.textContent = engine.frameText();              // the words that frame shows
//   console.log(engine.takePrinted());                  // what the program printed since
//   for (const s of engine.takeSounds()) play(s);       // { t, name, opts, catchup } from `sound`
//   const thud = engine.voice("thud", { Gain: 0.5 }, 48000); // a built-in voice's samples
//
// The module is the same engine as the native `psanim` binary; there is no
// generated glue, only the C ABI in crates/psanim-wasm.

export class PsAnimError extends Error {
  /** @param {object} info the engine's structured error */
  constructor(info, text) {
    super(text || info.message);
    this.name = "PsAnimError";
    this.info = info;
  }
}

export class PsAnim {
  constructor(instance) {
    this.x = instance.exports;
    this.meta = null;
    this.encoder = new TextEncoder();
    this.decoder = new TextDecoder();
  }

  /** Fetch and instantiate the module. */
  static async load(url = "psanim.wasm") {
    const response = await fetch(url);
    if (!response.ok) throw new Error(`cannot fetch ${url}: ${response.status}`);
    const bytes = await response.arrayBuffer();
    return PsAnim.fromBytes(bytes);
  }

  /** Instantiate from the module's bytes (Node, or a page that has them). */
  static async fromBytes(bytes) {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new PsAnim(instance);
  }

  #string(ptr, len) {
    return this.decoder.decode(new Uint8Array(this.x.memory.buffer, ptr, len));
  }

  #withString(text, f) {
    const bytes = this.encoder.encode(text);
    const ptr = this.x.pa_alloc(bytes.length);
    new Uint8Array(this.x.memory.buffer, ptr, bytes.length).set(bytes);
    try {
      return f(ptr, bytes.length);
    } finally {
      this.x.pa_free(ptr, bytes.length);
    }
  }

  // Doubles as little-endian bytes through a DataView: a pa_alloc buffer
  // need not be 8-byte aligned, which a Float64Array view would require.
  #withDoubles(values, f) {
    const n = values.length;
    const ptr = this.x.pa_alloc(n * 8);
    const view = new DataView(this.x.memory.buffer, ptr, n * 8);
    for (let k = 0; k < n; k++) view.setFloat64(k * 8, Number(values[k]), true);
    try {
      return f(ptr, n);
    } finally {
      this.x.pa_free(ptr, n * 8);
    }
  }

  #error() {
    const info = JSON.parse(this.#string(this.x.pa_error_ptr(), this.x.pa_error_len()));
    const text = this.#string(this.x.pa_error_text_ptr(), this.x.pa_error_text_len());
    return new PsAnimError(info, text);
  }

  /**
   * Load a program. Returns its metadata (the same object as
   * `psanim info --json`'s `movie`). Throws PsAnimError.
   * `params` gives the program's `/Name default param` values: a string or
   * number is a number if it parses as one, else text; an array is an
   * array and an object a dictionary (with name keys), whose strings are
   * text: `{ Signal: "clock", Theme: "amber", Grid: [65, 5] }`. Nothing in
   * a value is run. A value that cannot be read throws PsAnimError.
   * `signals` is the text of a signals CSV (what `psanim render --signals`
   * reads and `psanim analyze` (#192) writes: a `t` column, then one per signal,
   * `name!` an event track, `name$` a text track), read at movie time by
   * `signal`, `sinceevent` and the rest, the setup included; one that
   * cannot be read throws PsAnimError (kind "signals"). A signal set later
   * with setSignal takes its name's place.
   * @param {string} source
   * @param {{scale?: number, maxSteps?: number, params?: Record<string, string|number|boolean|Array<any>|object>, signals?: string}} [options]
   */
  open(source, { scale = 1, maxSteps = 50_000_000, params = {}, signals = null } = {}) {
    // Serialize every value before queuing any, so a value that cannot be
    // (a cycle, a BigInt) leaves nothing behind for the next open.
    const values = Object.entries(params).map(([name, value]) => {
      const json = value !== null && typeof value === "object";
      let text;
      try {
        text = json ? JSON.stringify(value) : String(value);
      } catch (e) {
        text = undefined;
      }
      if (typeof text !== "string") {
        this.meta = null;
        const message = `parameter ${name}: the value cannot be sent as JSON`;
        throw new PsAnimError({ phase: "load", kind: "param", message }, message);
      }
      return [name, json, text];
    });
    for (const [name, json, text] of values) {
      const status = this.#withString(name, (np, nn) =>
        this.#withString(text, (vp, vn) =>
          json ? this.x.pa_param_json(np, nn, vp, vn) : this.x.pa_param(np, nn, vp, vn)));
      if (json && status !== 0) {
        this.meta = null;
        throw this.#error();
      }
    }
    if (signals != null && this.#withString(String(signals), (p, n) => this.x.pa_load_signals(p, n)) !== 0) {
      this.meta = null;
      throw this.#error();
    }
    const status = this.#withString(source, (p, n) => this.x.pa_load(p, n, scale, maxSteps));
    if (status !== 0) {
      this.meta = null;
      throw this.#error();
    }
    this.meta = JSON.parse(this.#string(this.x.pa_meta_ptr(), this.x.pa_meta_len()));
    return this.meta;
  }

  /**
   * Render the moment `time` seconds in. The returned `data` is a view of
   * the module's memory, valid until the next call: copy it or draw it now.
   */
  render(time) {
    this.#soundsTaken = false;
    if (this.x.pa_render(time) !== 0) throw this.#error();
    const width = this.x.pa_width();
    const height = this.x.pa_height();
    const data = new Uint8ClampedArray(this.x.memory.buffer, this.x.pa_pixels_ptr(), width * height * 4);
    return { width, height, data };
  }

  /**
   * Whether rendering `time` now, with the signals and events as they are,
   * would draw exactly the last render's picture: true only when the
   * engine knows (the last frame read no clock, or this is the same time,
   * or a time within its `steadyfor` promise, and every signal and event it read is as it was). A live host asks
   * before each frame and keeps the picture it has on true.
   */
  unchanged(time) {
    return this.x.pa_unchanged(time) === 1;
  }

  /**
   * The names of the hit regions (`hitregion` in the program) of the last
   * frame rendered that hold the point (`x`, `y`), topmost first, each
   * once: ["ok"]. The point is in canvas units with y up, as the `mousex`
   * and `mousey` signals are. [] for none, before the first render and
   * after a failed one. It runs no PostScript.
   */
  hitsAt(x, y) {
    const n = this.x.pa_hits(x, y);
    return n > 0 ? JSON.parse(this.#string(this.x.pa_out_ptr(), n)) : [];
  }

  /**
   * The words the last frame rendered shows, for a screen reader: its
   * strings in drawing order, one space apart, each once (at most 1024
   * bytes). "" when it drew no text, when the characters it drew are a
   * picture (a split-flap board, an odometer's wheels: overprinted, or
   * mostly one character a string), for a persistent movie, before the
   * first render and after a failed one. It runs no PostScript.
   */
  frameText() {
    const n = this.x.pa_frame_text();
    return n > 0 ? this.#string(this.x.pa_out_ptr(), n) : "";
  }

  /** Set a signal the program reads with `/name signal`. */
  setSignal(name, value) {
    this.#withString(name, (p, n) => this.x.pa_set_signal(p, n, value));
  }

  /** Set a text signal the program reads with `/name (default) textsignal`:
   *  a short string (cut to 256 bytes of UTF-8), only ever data to the
   *  program. `null` forgets it, so the word gives its default. */
  setText(name, text) {
    if (text == null) {
      this.#withString(name, (p, n) => this.x.pa_clear_text(p, n));
      return;
    }
    this.#withString(String(text), (tp, tn) =>
      this.#withString(name, (p, n) => this.x.pa_set_text(p, n, tp, tn)));
  }

  /** Add an event at movie time `time` to the track the program reads with
   * `/name sinceevent` and `/name eventcount`. */
  event(name, time) {
    this.#withString(name, (p, n) => this.x.pa_event(p, n, time));
  }

  /** Forget the events of a track. */
  clearEvents(name) {
    this.#withString(name, (p, n) => this.x.pa_clear_events(p, n));
  }

  /** The source of a catalog entry (a whole movie), or null. */
  catalog(name) {
    const n = this.#withString(name, (p, len) => this.x.pa_catalog(p, len));
    return n < 0 ? null : this.#string(this.x.pa_out_ptr(), this.x.pa_out_len());
  }

  /** The names of the catalog's entries. */
  catalogNames() {
    this.x.pa_catalog_names();
    return this.#string(this.x.pa_out_ptr(), this.x.pa_out_len()).split("\n");
  }

  /** Add a reading of a signal taken at movie time `t`, keeping the earlier
   *  ones, so the program can read its recent past (`signalago`,
   *  `signalseries`) and draw smoothly between readings. */
  recordSignal(name, t, value) {
    this.#withString(name, (p, n) => this.x.pa_record_signal(p, n, t, value));
  }

  /** Set a bank of signals in one call: `values[k]` becomes the signal
   *  `prefix.k`, read with `/prefix n signalbank` (the audio bands are the
   *  bank `audio.band`). At most 1024 values. */
  setSignalBank(prefix, values) {
    this.#withDoubles(values, (vp, n) =>
      this.#withString(prefix, (p, len) => this.x.pa_set_signal_bank(p, len, vp, n)));
  }

  /** Add a reading of a bank of signals taken at movie time `t`, keeping
   *  the earlier ones, as `recordSignal` does for each member. */
  recordSignalBank(prefix, t, values) {
    this.#withDoubles(values, (vp, n) =>
      this.#withString(prefix, (p, len) => this.x.pa_record_signal_bank(p, len, t, vp, n)));
  }

  /**
   * What the program printed (`print`, `=`, `==`, `pstack`) since the last
   * call, and forget it: after `open`, what the setup printed; after
   * `render`, what that frame printed. "" when nothing was. A failed
   * frame's text is also in its error's `info.printed`, and is returned
   * here again unless taken. Kept to 64 KB between calls.
   */
  takePrinted() {
    const n = this.x.pa_take_printed();
    return n > 0 ? this.#string(this.x.pa_out_ptr(), n) : "";
  }

  #soundsTaken = true;

  /**
   * The sounds the last `render` made (`sound` in a simulation's `step` or
   * a persistent movie's scene), oldest first, each
   * { t, name, opts: { Gain, Pitch, Length, Pan, From, Hold, Seed } (only those given), catchup },
   * `t` being the movie time of the tick that made it. A host plays the
   * ones whose `catchup` is false (the rest ran only to catch up: again
   * after a seek back, or by the first or a backward frame to reach the
   * frame one interval before it). [] when it made
   * none, after a failed render (which leaves its sounds for the next one
   * that draws), and on a second call for the same render.
   */
  takeSounds() {
    if (this.#soundsTaken) return [];
    this.#soundsTaken = true;
    const n = this.x.pa_sounds_len();
    return n > 0 ? JSON.parse(this.#string(this.x.pa_sounds_ptr(), n)) : [];
  }

  /**
   * The samples of a built-in voice (`thud`, `tone`, ...: `voiceNames()`),
   * mono, from -1 to 1, at `rate` samples a second, the sound starting at
   * the first sample: the same to the bit as the native engine makes them,
   * so a page sounds as the rendered film does. `opts` takes `Gain` (0 to
   * 1), `Pitch` (Hz), `Length` (s), for `glide` `From` and `Hold`, and for the
   * voices made of noise `Seed` (a whole number, 0 to 2147483647);
   * `Pan` is accepted and left to the caller's mix. Needs no open movie.
   * Throws PsAnimError (kind `voice`) for an unknown name or a bad option.
   * @returns {Float32Array} a copy, the caller's to keep
   */
  voice(name, opts = {}, rate = 48000) {
    if (!Number.isInteger(rate) || rate < 0 || rate > 0xffffffff) {
      const message = `sample rate ${rate} is not a whole number of samples a second`;
      throw new PsAnimError({ phase: "voice", kind: "voice", message }, message);
    }
    const json = JSON.stringify(opts ?? {});
    const n = this.#withString(name, (np, nn) =>
      this.#withString(json, (op, on) => this.x.pa_voice(np, nn, op, on, rate)));
    if (n < 0) {
      const message = this.#string(this.x.pa_out_ptr(), this.x.pa_out_len());
      throw new PsAnimError({ phase: "voice", kind: "voice", message }, message);
    }
    return new Float32Array(this.x.memory.buffer, this.x.pa_voice_ptr(), n).slice();
  }

  /** The names of the built-in voices. */
  voiceNames() {
    const n = this.x.pa_voice_names();
    return this.#string(this.x.pa_out_ptr(), n).split("\n");
  }

  /** Interpreter steps the last frame took. */
  get lastSteps() {
    return this.x.pa_last_steps();
  }

  close() {
    this.x.pa_unload();
    this.meta = null;
  }
}
