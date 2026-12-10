// `import "psanim/widget"` registers <psanim-widget>.
import type { MovieMeta, ParamValue, PsAnimErrorInfo } from "./index.js";

/** Local seconds since midnight, with the fraction: what the catalog clocks
 * read with `/Signal /clock`. */
export function secondsSinceMidnight(d?: Date): number;

export class PsAnimWidget extends HTMLElement {
  /** The program text. Setting it opens the movie. */
  source: string;
  /** The `params` attribute, parsed. */
  readonly params: Record<string, ParamValue>;
  /** Where the engine runs: "worker", "main", or null before it opens. */
  readonly thread: "worker" | "main" | null;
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

export interface PsAnimWidgetEventMap {
  "psanim-load": CustomEvent<MovieMeta>;
  "psanim-error": CustomEvent<PsAnimErrorInfo | { message: string }>;
  "psanim-print": CustomEvent<{ text: string; phase: "setup" | "frame"; time: number }>;
  "psanim-audio": CustomEvent<{ state: string; message: string }>;
}

declare global {
  interface HTMLElementTagNameMap {
    "psanim-widget": PsAnimWidget;
  }
}
