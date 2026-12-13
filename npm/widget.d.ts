// `import "psanim/widget"` registers <psanim-widget>.
import type { MovieMeta, ParamValue, PsAnimErrorInfo } from "./index.js";

/** Local seconds since midnight, with the fraction: what the catalog clocks
 * read with `/Signal /clock`. */
export function secondsSinceMidnight(d?: Date): number;

/** Local seconds since Monday 00:00, with the fraction: the `weektime`
 * signal both elements set before each frame. */
export function secondsSinceMonday(d?: Date): number;

export class PsAnimWidget extends HTMLElement {
  /** The program text. Setting it opens the movie. */
  source: string;
  /** The `params` attribute, parsed. */
  readonly params: Record<string, ParamValue>;
  /** Where the engine runs: "worker", "main", or null before it opens. */
  readonly thread: "worker" | "main" | null;
  /**
   * The words a screen reader is given for the picture: the `alt`
   * attribute, else the text the last frame drew ("" for none, or for
   * characters drawn as a picture).
   */
  readonly shownText: string;
  /** Set a signal the program reads with `/name signal`; it holds until set again. */
  setSignal(name: string, value: number): void;
  /** Set a text signal the program reads with `/name (default) textsignal`;
   *  `null` forgets it. */
  setText(name: string, text: string | null): void;
  /** Add an event now to the track the program reads with `/name sinceevent`. */
  event(name: string): void;
  /**
   * Listen to `source` ("mic", "file:URL", an <audio> or <video> element, a
   * MediaStream or an AudioNode), or to what the `audio` attribute names.
   * Call it from a user gesture the first time. Its state is in the
   * `psanim-audio` events.
   */
  listen(source?: unknown, options?: { context?: AudioContext | null }): Promise<unknown>;
  stopListening(): void;
  /** The feed's own <audio> element, for `audio="file:URL"`, else null. */
  readonly audioElement: HTMLAudioElement | null;
  /**
   * With the `sound` attribute: a sound's name to a sound file's URL (or
   * `{ file: URL, gain: 0..1 }`, the gain times the sound's /Gain),
   * fetched and decoded once, played at the sound's /Gain and /Pan instead
   * of the built-in voice of that name (or as a new name). The `sounds`
   * attribute, a map's URL, sets it once the map loads.
   */
  sounds: Record<string, string | { file: string; gain?: number }>;
  /**
   * The `volume` attribute as a number: the widget's sounds' volume, 0 to 1
   * (0.6 without it). Setting it sets the attribute; null removes it.
   */
  get volume(): number;
  set volume(v: number | string | null);
  /** What the widget's sound out has done, or null while `sound` is off. */
  readonly soundStats: SoundStats | null;
  /** With `fill`: the `Aspect` the program was given for its box, or null for none. */
  readonly aspect: number | null;
  /** With `fill`: whether the program takes `/Aspect` (null until it is known). */
  readonly takesAspect: boolean | null;

  addEventListener<K extends keyof PsAnimWidgetEventMap>(
    type: K,
    listener: (this: PsAnimWidget, ev: PsAnimWidgetEventMap[K]) => unknown,
    options?: boolean | AddEventListenerOptions,
  ): void;
  addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions,
  ): void;
}

export interface SoundStats {
  /** Sounds started, and dropped (before the page's first gesture, stale, or with no voice or file). */
  played: number;
  dropped: number;
  /** How long after its picture a sound starts, ms (null before one played). */
  afterPictureMeanMs: number | null;
  afterPictureMaxMs: number | null;
  /** How much the frames wander against the movie's clock as they come, ms. */
  jitterMeanMs: number | null;
  jitterMaxMs: number | null;
  /** The AudioContext's own figures, seconds (null where the browser gives none). */
  baseLatency: number | null;
  outputLatency: number | null;
}

export interface PsAnimWidgetEventMap {
  "psanim-load": CustomEvent<MovieMeta>;
  "psanim-error": CustomEvent<PsAnimErrorInfo | { message: string }>;
  "psanim-print": CustomEvent<{ text: string; phase: "setup" | "frame"; time: number }>;
  "psanim-audio": CustomEvent<{ state: string; message: string }>;
  /** A press on a region the picture named with `hitregion` (the topmost
   * where they overlap), at x, y in canvas units, y up. The program gets
   * it as an event on the track `hit.NAME`. */
  "psanim-hit": CustomEvent<{ name: string; x: number; y: number }>;
}

declare global {
  interface HTMLElementTagNameMap {
    "psanim-widget": PsAnimWidget;
  }
}
