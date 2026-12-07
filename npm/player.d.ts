// `import "psanim/player"` registers <psanim-player>.
import type { MovieMeta, PsAnimErrorInfo } from "./index.js";

export class PsAnimPlayer extends HTMLElement {
  /** The program text. Setting it opens the movie. */
  source: string;
  /** Where the engine runs: "worker", "main", or null before it opens. */
  readonly thread: "worker" | "main" | null;
  /** Draw the frame at the scrubber's time. Resolves to whether it drew. */
  draw(): Promise<boolean>;
  /** Draw the frame at `time` seconds. Resolves to whether it drew. */
  seek(time: number): Promise<boolean>;
  play(): void;
  pause(): void;

  addEventListener<K extends keyof PsAnimPlayerEventMap>(
    type: K,
    listener: (this: PsAnimPlayer, ev: PsAnimPlayerEventMap[K]) => unknown,
    options?: boolean | AddEventListenerOptions,
  ): void;
  addEventListener(
    type: string,
    listener: EventListenerOrEventListenerObject,
    options?: boolean | AddEventListenerOptions,
  ): void;
}

export interface PsAnimPlayerEventMap {
  "psanim-load": CustomEvent<MovieMeta>;
  "psanim-error": CustomEvent<PsAnimErrorInfo | { message: string }>;
  "psanim-print": CustomEvent<{ text: string; phase: "setup" | "frame"; time: number }>;
}

declare global {
  interface HTMLElementTagNameMap {
    "psanim-player": PsAnimPlayer;
  }
}
