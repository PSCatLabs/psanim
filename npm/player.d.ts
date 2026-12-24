// `import "psanim/player"` registers <psanim-player>.
import type { MovieMeta, PsAnimErrorInfo } from "./index.js";
import type { SoundStats } from "./widget.js";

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
  /**
   * The soundtrack's <audio> element (the `audio` attribute: its clock
   * drives the film), not in the page; null without `audio`.
   */
  readonly audioElement: HTMLAudioElement | null;
  /**
   * The cues' sound files (`/Cues`, played with the `sound` or `audio`
   * attribute): a name to a URL, or to { file, gain }. The `sounds`
   * attribute (a sound map's URL) replaces it once loaded.
   */
  sounds: Record<string, string | { file: string; gain?: number }>;
  /** What the cues' sound has done, or null while it is off. */
  readonly soundStats: SoundStats | null;
  /**
   * Render the movie to an MP4 or a WebM in the page, with WebCodecs: every
   * frame from its time, at the movie's own size and rate, its sounds mixed
   * in over the `audio` soundtrack, drawn with the `signals` file, in a
   * Worker of its own; the player goes on as it was. Needs a secure context
   * (https, localhost). Rejects when the soundtrack or the signals cannot be
   * read (a file on another origin needs CORS headers).
   */
  exportVideo(options?: ExportOptions): Promise<ExportResult>;
  /**
   * The formats exportVideo can make in this browser ([] without WebCodecs),
   * those whose sound it can encode first: ["webm", "mp4"] where only a
   * WebM carries the sound (Chromium on Linux has no AAC encoder),
   * ["mp4", "webm"] otherwise. The first call on a page tries the AAC
   * encoder on a quarter second of noise.
   */
  static exportFormats(): Promise<ExportFormat[]>;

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

/** As `psanim render --format` names them: H.264 + AAC, or VP9 + Opus. */
export type ExportFormat = "mp4" | "webm";

export interface ExportOptions {
  /** Default: the first PsAnimPlayer.exportFormats() gives (one that carries the sound, where one can). */
  format?: ExportFormat;
  /** false leaves the movie's own sounds out, not the `audio` soundtrack (`render --no-sounds`). Default true. */
  sound?: boolean;
  /** Called after each frame is encoded. */
  onProgress?: (done: number, total: number) => void;
  /** Stops the export; the promise rejects with its reason. */
  signal?: AbortSignal;
}

export interface ExportResult {
  /** The file: video/mp4 or video/webm. */
  blob: Blob;
  format: ExportFormat;
  /** Pixels, padded by one to even sizes. */
  width: number;
  height: number;
  fps: number;
  frames: number;
  /** Seconds: frames / fps. */
  duration: number;
  /** The video codec, e.g. "avc1.64001e" or "vp09.00.10.08". */
  video: string;
  /** "mp4a.40.2" or "opus"; null when the file has no sound. */
  audio: string | null;
  /** How many sounds the movie made (cues and a step's `sound`; not the soundtrack): in the file unless `audio` is null. */
  sounds: number;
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
