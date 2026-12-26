// Types for psanim's engine (psanim.js). The elements have their own:
// "psanim/player" and "psanim/widget".

/** The engine's structured error, the same one `psanim ... --json` prints. */
export interface PsAnimErrorInfo {
  /** Where it happened: "load", "setup" or "frame". */
  phase: string;
  /** What went wrong: "typecheck", "limitexceeded", "invalidfileaccess", "param", ... */
  kind: string;
  message: string;
  hint?: string;
  /** The operator that failed. */
  command?: string;
  line?: number;
  /** The operand stack, as PostScript text. */
  stack?: string[];
  /** The procedures that were running, innermost first. */
  backtrace?: { procedure: string | null; [key: string]: unknown }[];
  /** For kind "limitexceeded": which limit ("steps", ...). */
  limit?: string;
  /** What the program printed before it failed. */
  printed?: string;
  [key: string]: unknown;
}

export class PsAnimError extends Error {
  constructor(info: PsAnimErrorInfo, text?: string);
  name: "PsAnimError";
  info: PsAnimErrorInfo;
}

/** A movie's metadata: what `psanim info --json` calls `movie`. */
export interface MovieMeta {
  title: string | null;
  description: string | null;
  /** "pure", "stateful" or "persistent". */
  mode: string;
  /** Canvas size in canvas units. */
  width: number;
  height: number;
  /** Canvas size in pixels at the `scale` given to `open`. */
  pixel_width: number;
  pixel_height: number;
  scale: number;
  /** Seconds. */
  duration: number;
  fps: number;
  frames: number;
  loop: boolean;
  seed: number;
  /** The program's `param` names and their defaults, as text. */
  params: Record<string, string>;
  [key: string]: unknown;
}

/** A value for a program's `/Name default param`: a string or number is a
 * number if it parses as one, else text; an array or object is sent as JSON
 * (an array or a dictionary with name keys). Nothing in it is run. */
export type ParamValue = string | number | boolean | unknown[] | { [key: string]: unknown };

export interface OpenOptions {
  /** Pixels per canvas unit (default 1). */
  scale?: number;
  /** The most interpreter steps one frame may take (default 50 000 000). */
  maxSteps?: number;
  params?: Record<string, ParamValue>;
  /**
   * The text of a signals CSV (what `psanim render --signals` reads and
   * `psanim analyze` (#192) writes), for this open: read at movie time, the setup
   * included. One that cannot be read throws PsAnimError (kind "signals").
   */
  signals?: string;
}

/** A built-in voice's options (docs/audio.md, "Built-in voices"). */
export interface VoiceOptions {
  /** 0 to 1 (default 1: the loudest sample at -1 dBFS). */
  Gain?: number;
  /** Hz. */
  Pitch?: number;
  /** Seconds. */
  Length?: number;
  /** `glide`'s starting pitch, Hz. */
  From?: number;
  /** `glide`'s time on its last pitch, seconds. */
  Hold?: number;
  /** Accepted and ignored: where the sound sits is the caller's mix. */
  Pan?: number;
  /** Which noise a noise voice is made of: a whole number, 0 (the default,
   * the voice's own) to 2147483647. */
  Seed?: number;
}

export interface Frame {
  width: number;
  height: number;
  /** RGBA bytes: a view of the engine's memory, valid until the next call.
   * Copy it, or draw it now. */
  data: Uint8ClampedArray;
}

export class PsAnim {
  /** Fetch and instantiate `psanim.wasm` (in a browser; see `loadEngine`). */
  static load(url?: string | { readonly href: string }): Promise<PsAnim>;
  /** Instantiate from the module's bytes. */
  static fromBytes(bytes: ArrayBuffer | ArrayBufferView): Promise<PsAnim>;

  /** The last opened movie's metadata, or null. */
  meta: MovieMeta | null;

  /** Load a program. Throws PsAnimError. */
  open(source: string, options?: OpenOptions): MovieMeta;
  /** Render the moment `time` seconds in. Throws PsAnimError. */
  render(time: number): Frame;
  /** Whether rendering `time` now would draw exactly the last render's picture. */
  unchanged(time: number): boolean;
  /**
   * The names of the hit regions (`hitregion`) of the last frame rendered
   * that hold the point, topmost first; canvas units, y up (as `mousex`).
   */
  hitsAt(x: number, y: number): string[];
  /**
   * The words the last frame rendered shows, for a screen reader: its
   * strings in drawing order, one space apart. "" when it drew none, when
   * its characters are a picture (a split-flap board), and for a
   * persistent movie.
   */
  frameText(): string;
  /** Set a signal the program reads with `/name signal`. */
  setSignal(name: string, value: number): void;
  /** Set a text signal the program reads with `/name (default) textsignal`
   *  (cut to 256 bytes of UTF-8; only ever data). `null` forgets it. */
  setText(name: string, text: string | null): void;
  /** Add an event at movie time `time`, read with `/name sinceevent`. */
  event(name: string, time: number): void;
  /** Forget the events of a track. */
  clearEvents(name: string): void;
  /** The source of a catalog entry (a whole movie), or null. */
  catalog(name: string): string | null;
  /** The names of the catalog's entries. */
  catalogNames(): string[];
  /** Add a reading of a signal taken at movie time `t`, keeping the earlier ones. */
  recordSignal(name: string, t: number, value: number): void;
  /** Set `prefix.0`, `prefix.1`, ... in one call (at most 1024 values). */
  setSignalBank(prefix: string, values: ArrayLike<number>): void;
  /** Add a reading of a bank of signals at movie time `t`. */
  recordSignalBank(prefix: string, t: number, values: ArrayLike<number>): void;
  /** What the program printed since the last call, and forget it. */
  takePrinted(): string;
  /**
   * The sounds the last render made (`sound` in a simulation's `step` or a
   * persistent movie's scene), oldest first; [] on a second call for the
   * same render. Play the ones whose `catchup` is false.
   */
  takeSounds(): Sound[];
  /**
   * The samples of a built-in voice, mono, -1 to 1, at `rate` samples a
   * second (48000 by default), the same to the bit as the native engine's.
   * Throws PsAnimError for an unknown name or a bad option.
   */
  voice(name: string, opts?: VoiceOptions, rate?: number): Float32Array;
  /** The names of the built-in voices. */
  voiceNames(): string[];
  /** Interpreter steps the last frame took. */
  readonly lastSteps: number;
  close(): void;
}

/** A sound a movie's tick made (`/name opts sound`). */
export interface Sound {
  /** The movie time of the tick that made it, in seconds. */
  t: number;
  /** The sound's name, without the slash. */
  name: string;
  /** Only the keys the movie gave. */
  opts: { Gain?: number; Pitch?: number; Length?: number; Pan?: number; From?: number; Hold?: number; Seed?: number };
  /** The tick ran only to catch up (again after a seek back, or by the
   * first or a backward frame to reach the frame one interval before it):
   * drop it. */
  catchup: boolean;
}

/**
 * Instantiate the engine from the `psanim.wasm` in this package. In Node it
 * reads the file (`path` is a file path or file: URL); in a browser or a
 * bundler it fetches it (`path` is the URL), by default the copy beside
 * the module, which a bundler makes an asset of the build.
 */
export function loadEngine(path?: string | { readonly href: string }): Promise<PsAnim>;
