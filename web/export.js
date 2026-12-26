// export.js: render a movie to a video file in the page, with WebCodecs
// (#7): no CLI, no ffmpeg.
//
//   import { exportVideo, exportFormats } from "./export.js";
//   await exportFormats();                    // ["mp4", "webm"]: what this browser can encode,
//                                             // those that can carry the sound first
//   const { blob } = await exportVideo(engine, source, { format: "mp4" });
//
// Each frame is rendered from its time, k / fps for every frame k of the
// movie, in order, at the movie's own size (scale 1) and rate: what
// `psanim render` renders, not what a player happened to show. The frames
// are flattened onto the movie's /Background, padded by a pixel to even
// sizes, converted to BT.709 limited-range YUV 4:2:0 here (so the colour
// is the one the file says it is), and encoded:
//
//   format   video   audio   as `psanim render --format` names them
//   mp4      H.264   AAC     (no sound where the browser cannot encode AAC or its
//                             priming cannot be measured: `audio` says)
//   webm     VP9     Opus
//
// The sound is `render`'s mix (crates/psanim-cli/src/mix.rs, ported here):
// the sounds a simulation's step makes (`sound`), each placed one frame
// after its tick and never before the frame that shows it, and the
// declaration's `/Cues` at their own times, made by the built-in voices,
// panned, summed, a sound still playing at the end faded over 50 ms, and
// limited to -1 dBFS; a stereo track at 48 kHz. A movie that makes no sound
// has no audio track, as from `render`.
//
// A `soundtrack` (#722) lies under them as `render --audio FILE` has it: its
// first sample at the film's start, cut at the film's end with a 50 ms fade
// or followed by silence, a mono one on both sides at its own level, and
// limited only when the movie's sounds are mixed over it. `signals` is
// `render --signals`'s CSV, and `sounds` its --sounds map, decoded. A Worker
// cannot decode a sound file (it has no OfflineAudioContext), so the page
// does (`loadSoundtrack`, `loadSoundFile`) and gives the samples.
//
// WebCodecs needs a secure context (https or localhost); run in
// Playwright's Chromium 159 and WebKit 27.2 (docs/wasm.md, "Saving a
// video"). exportFormats() says what this browser can do: the formats it
// can encode the sound of first (#696), so that the default, the first, is
// one with sound where there is one (Linux Chromium has no AAC encoder:
// there it is ["webm", "mp4"]).

import { voiceKey } from "./widget-core.js";
import { muxMp4, muxWebm } from "./mux.js";

/** A copy of an ArrayBuffer or a view's bytes. */
function copyBytes(d) {
  return ArrayBuffer.isView(d)
    ? new Uint8Array(d.buffer.slice(d.byteOffset, d.byteOffset + d.byteLength))
    : new Uint8Array(d.slice(0));
}

/** The mix's sample rate (mix.rs RATE). */
export const RATE = 48000;
/** The loudest sample the mix may have: -1 dBFS, as an f32 (mix.rs CEILING). */
const CEILING = Math.fround(0.8912509381337456);
const ATTACK = 0.005;
const RELEASE = 0.05;
const FADE = 0.05;
/** The longest part of a cue's or sound's file that is played, in seconds
 * (mix.rs FILE_SECONDS). */
const FILE_SECONDS = 10;
/** The most voice samples the export keeps made at once (64 MB), as mix.rs
 * CACHE_SAMPLES. */
const CACHE_SAMPLES = 16 << 20;
/** How many frames are mixed at a time: about five and a half seconds, 2 MB
 * (mix.rs BLOCK). */
const BLOCK = 1 << 18;
/** How many frames the audio encoder is given at a time: a tenth of a
 * second. */
const PIECE = RATE / 10;
/** How many pieces may wait in the audio encoder, which holds a copy of
 * each. */
const QUEUE = 8;
/** A key frame every this many seconds. */
const KEY_EVERY = 2;

// ---- the mix: mix.rs's arithmetic, step for step, so the numbers are its
// numbers, and in blocks as it does (#704, #803). The soundtrack is held
// whole, as Web Audio gives it. ----

/** sin(2πx) (psanim::voice::sin2pi): the voices' own sine, so a pan's
 * gains are the native mix's to the bit. */
export function sin2pi(x) {
  let r = x - Math.floor(x + 0.5);
  if (r > 0.25) r = 0.5 - r;
  else if (r < -0.25) r = -0.5 - r;
  const t = r * (2 * Math.PI);
  const t2 = t * t;
  let p = 1 / 355687428096000;
  p = p * -t2 + 1 / 1307674368000;
  p = p * -t2 + 1 / 6227020800;
  p = p * -t2 + 1 / 39916800;
  p = p * -t2 + 1 / 362880;
  p = p * -t2 + 1 / 5040;
  p = p * -t2 + 1 / 120;
  p = p * -t2 + 1 / 6;
  p = p * -t2 + 1;
  return Math.min(1, Math.max(-1, t * p));
}

/** Left and right gains for `pan`, -1 to 1: equal power (mix.rs pan_gains). */
export function panGains(pan) {
  const x = (Math.min(1, Math.max(-1, pan)) + 1) / 8;
  return [sin2pi(x + 0.25), sin2pi(x)];
}

/** Where a step's sound plays, in seconds from the first frame (mix.rs
 * place): one frame after its tick `t`, never before the frame `shown`
 * that shows it; a persistent movie's one tick sooner. */
export function place(t, shown, start, fps, tickRate, persistent) {
  const lag = 1 / fps - (persistent ? 1 / tickRate : 0);
  return Math.max(Math.max(t + lag, shown) - start, 0);
}

/**
 * Turns interleaved stereo down where it would pass its ceiling, looking
 * ahead (mix.rs Limiter): no sample passes it, and below it nothing
 * changes. It holds back ATTACK of sound to look ahead; what comes out does
 * not depend on how the sound was cut up going in.
 */
class Limiter {
  constructor(ceiling, rate) {
    this.ceiling = ceiling;
    this.ahead = Math.max(Math.round(ATTACK * rate), 1);   // frames held back
    this.release = 1 / (RELEASE * rate);
    // Whether any sample yet was over the ceiling: until one is, the gain is
    // 1 and the sound goes through as it is.
    this.on = false;
    this.given = 0;   // frames given out so far
    this.gain = 1;
    // The lowest need ahead of each of the last `ahead + 1` frames given
    // (frame i's at i modulo that), and their sum.
    this.past = new Float64Array(this.ahead + 1);
    this.sum = 0;
    // The frames held back, from `from` to `to` in `sound`, each with the
    // gain it needs; and those that need less than all after them, from
    // `head` to `tail` in `lowest`: the first is the lowest need ahead.
    this.sound = new Float32Array(0);
    this.need = new Float64Array(0);
    this.lowest = new Int32Array(0);
    this.from = this.to = this.head = this.tail = 0;
  }

  /** Take the sound's next frames; gives those that are ready, good until
   * the next call. */
  push(x) {
    this.#room(x.length / 2);
    const { sound, need, ceiling, ahead } = this;
    const start = this.to;
    this.to += x.length / 2;
    sound.set(x, 2 * start);
    let over = false;
    for (let i = start; i < this.to; i++) {
      const p = Math.max(Math.abs(sound[2 * i]), Math.abs(sound[2 * i + 1]));
      need[i] = p > ceiling ? ceiling / p : 1;
      over ||= p > ceiling;
    }
    const ready = Math.max(this.to - ahead, 0);   // `from` is 0 here
    if (!this.on && !over) return this.#give(ready);
    let first = start;
    if (!this.on) {
      // As if it had been on all along: nothing given needed less than 1,
      // nor did anything it looked ahead to.
      this.on = true;
      this.past.fill(1);
      this.sum = Math.min(this.given, ahead + 1);
      first = 0;
    }
    const { lowest } = this;
    for (let j = first; j < this.to; j++) {
      while (this.tail > this.head && need[lowest[this.tail - 1]] >= need[j]) this.tail--;
      lowest[this.tail++] = j;
      if (j >= ahead) this.#turnDown(j - ahead);
    }
    return this.#give(ready);
  }

  /** The frames held back, at the sound's end. */
  finish() {
    this.#room(0);
    if (this.on) for (let i = 0; i < this.to; i++) this.#turnDown(i);
    return this.#give(this.to);
  }

  /** Move what is held back to the front, with room for `frames` more. */
  #room(frames) {
    const { from, head } = this;
    const held = this.to - from;
    const grown = (a, size) => (a.length >= size ? a : new a.constructor(size));
    const [sound, need, lowest] = [this.sound, this.need, this.lowest];
    this.sound = grown(sound, 2 * (held + frames));
    this.need = grown(need, held + frames);
    this.lowest = grown(lowest, held + frames);
    this.sound.set(sound.subarray(2 * from, 2 * this.to));
    this.need.set(need.subarray(from, this.to));
    for (let k = head; k < this.tail; k++) this.lowest[k - head] = lowest[k] - from;
    this.from = 0;
    this.to = held;
    this.tail -= head;
    this.head = 0;
  }

  /** Frame `i` of `sound` at its gain: all it looks ahead to is there. */
  #turnDown(i) {
    const { past, ahead: a, sound } = this;
    const low = this.need[this.lowest[this.head]];
    if (this.lowest[this.head] === i) this.head++;
    const at = this.given++;
    this.sum += low;
    const slot = at % (a + 1);
    if (at > a) this.sum -= past[slot];
    past[slot] = low;
    // Near the start the window reaches before the sound: those terms count
    // as 1.
    const terms = Math.min(at + 1, a + 1);
    const mean = (this.sum + (a + 1 - terms)) / (a + 1);
    const attack = Math.min(mean, this.need[i]);
    this.gain = Math.min(attack, this.gain + (1 - this.gain) * this.release);
    if (this.gain < 1) {
      sound[2 * i] = sound[2 * i] * this.gain;
      sound[2 * i + 1] = sound[2 * i + 1] * this.gain;
    }
  }

  #give(ready) {
    if (!this.on) this.given += ready;
    this.from = ready;
    return this.sound.subarray(0, 2 * ready);
  }
}

/**
 * The film's sound, `seconds` long, a part at a time (mix.rs Mix::stream):
 * interleaved stereo at `rate`, each part good until the next is asked for.
 *
 * `soundtrack` (one or two channels at `rate`) lies as `render --audio` has
 * it (encode.rs Soundtrack::filter, at offset 0): its first sample at 0,
 * silence after its end, or cut at the film's with a 50 ms fade (at most
 * half the film), one channel on both sides at its own level.
 *
 * `placed` ([{ at, name, opts }], `at` in seconds) are the movie's sounds
 * over it, and the whole is then limited; null: none, and the soundtrack is
 * not limited. `samples(name, opts)` gives a sound's samples at /Gain 1 (a
 * Float32Array); /Gain and /Pan are applied here. It is asked again for
 * each block of `block` frames the sound is in.
 *
 * The samples do not depend on `block`. A float sum depends on its order,
 * so in each block every sample is the soundtrack's, then each sound's in
 * the order they were placed, whenever each began.
 */
export function* soundBlocks(seconds, { placed = null, samples, soundtrack = null, rate = RATE, block = BLOCK } = {}) {
  const n = Math.max(Math.round(seconds * rate), 0);
  const fade = Math.min(Math.max(Math.round(FADE * rate), 1), Math.max(n, 1));
  const limiter = placed && new Limiter(CEILING, rate);
  // The sounds not reached yet, the next one last; and those reached and
  // not over.
  const coming = (placed ?? []).map((p, k) => ({ k, first: Math.round(p.at * rate) }))
    .filter((p) => p.first < n).sort((a, b) => b.first - a.first || b.k - a.k);
  let sounding = [];
  const buf = new Float32Array(2 * Math.min(block, n));
  for (let start = 0; start < n; start += block) {
    const end = Math.min(start + block, n);
    const out = buf.subarray(0, 2 * (end - start)).fill(0);
    if (soundtrack) under(out, soundtrack, start, n, Math.min(FADE, seconds / 2) * rate);
    while (coming.length && coming.at(-1).first < end) sounding.push(coming.pop());
    sounding.sort((a, b) => a.k - b.k);
    sounding = sounding.filter(({ k, first }) => {
      const p = placed[k];
      const s = samples(p.name, p.opts ?? {});
      const over = first + s.length;
      const cut = over > n;
      const gain = p.opts?.Gain ?? 1;
      const [l, r] = panGains(p.opts?.Pan ?? 0);
      const left = l * gain;
      const right = r * gain;
      for (let at = Math.max(first, start); at < Math.min(over, end); at++) {
        let v = s[at - first];
        if (cut && at >= n - fade) v *= (n - at) / fade;
        out[2 * (at - start)] += Math.fround(v * left);
        out[2 * (at - start) + 1] += Math.fround(v * right);
      }
      return over > end;
    });
    yield limiter ? limiter.push(out) : out;
  }
  if (limiter) yield limiter.finish();
}

/** The soundtrack `channels` into `out`, from frame `start` of a film of `n`
 * frames, faded over the film's last `fade` if it is longer. */
function under(out, channels, start, n, fade) {
  const left = channels[0];
  const right = channels[1] ?? left;
  const to = Math.min(left.length, start + out.length / 2);
  for (let at = start; at < to; at++) {
    out[2 * (at - start)] = left[at];
    out[2 * (at - start) + 1] = right[at];
  }
  if (left.length <= n) return;
  for (let at = Math.max(start, Math.ceil(n - fade)); at < to; at++) {
    const g = (n - at) / fade;
    out[2 * (at - start)] *= g;
    out[2 * (at - start) + 1] *= g;
  }
}

/** A sound map file's samples as the mix plays them (mix.rs load_files,
 * set_file): the mean of its `channels`, their first 10 s (cut there, a
 * 50 ms fade), at the map entry's `gain`. */
export function effect(channels, gain = 1, rate = RATE) {
  const full = Math.round(FILE_SECONDS * rate);
  const n = Math.min(channels[0].length, full);
  const fade = Math.round(FADE * rate);
  const out = new Float32Array(n);
  for (let i = 0; i < n; i++) {
    let v = 0;
    for (const c of channels) v += c[i];
    v = (v / channels.length) * gain;
    if (channels[0].length > full && i + fade >= n) v *= (n - i) / fade;
    out[i] = v;
  }
  return out;
}

/** Fetch the sound file `url` and decode it at RATE, in a context of its
 * own (the page's is left alone, and none need run): an AudioBuffer.
 * `what` names it in the error. */
async function decodeSound(url, what, signal) {
  let bytes;
  try {
    const r = await fetch(url, { signal });
    if (!r.ok) throw new Error(`${r.status}`);
    bytes = await r.arrayBuffer();
  } catch (e) {
    signal?.throwIfAborted();
    // fetch says no more than that it failed when another origin's server
    // does not allow it, though an <audio> plays the same file.
    const base = globalThis.document?.baseURI ?? globalThis.location?.href;
    let elsewhere = false;
    try { elsewhere = !/^(blob|data):/.test(url) && new URL(url, base).origin !== new URL(base).origin; } catch { /* no page */ }
    throw fail(`cannot fetch ${what} ${url}: ${e?.message ?? e}` + (elsewhere && e instanceof TypeError
      ? " (it is on another origin, whose server must allow this page to read it, with CORS headers; playing it needs none)" : ""));
  }
  const mp3 = mp3Tag(new Uint8Array(bytes));
  // (Kept: decodeAudioData takes the bytes it is given.)
  const extra = mp3 ? await mp3Extra() : null;
  if (extra != null) {
    try {
      return trimmed(await decodeBytes(bytes.slice(mp3.end)), mp3, extra);
    } catch { /* the whole file, as the browser has it */ }
  }
  try {
    return await decodeBytes(bytes);
  } catch (e) {
    throw fail(`cannot decode ${what} ${url}: ${e?.message || e}`);
  }
}

const decodeBytes = (bytes) => new OfflineAudioContext(2, 1, RATE).decodeAudioData(bytes);

// ---- where an MP3's sound starts (#729) ----
//
// An MP3 encoder puts samples of its own before the sound (576 as a rule)
// and after it, and says how many in a tag in the file's first frame; the
// decoder adds 529 more. ffmpeg and Chromium leave all of them out. WebKit
// does so for some files only: on a Mac (27.2) others came 576 samples late,
// or, stereo at 48 kHz from ffmpeg, 1152 early; on Linux ffmpeg's came 1105
// late. Without the tag's frame each browser always does the same, which one
// click measures: so in all of them the frame is taken off and the tag read
// here.

/** The samples an MP3 decoder adds before the sound. */
const MP3_DECODER = 529;

/** The tag of the MP3 in `b` (Xing or Info, with the encoder's part that
 * says the delay): { end, rate, start, length }, `end` the byte after its
 * frame, `start` and `length` the sound's in samples at `rate`, the
 * decoder's own left out. Null for any other file, or an MP3 without it. */
function mp3Tag(b) {
  let p = 0;
  if (b[0] === 0x49 && b[1] === 0x44 && b[2] === 0x33) {   // ID3v2
    p = 10 + ((b[6] << 21) | (b[7] << 14) | (b[8] << 7) | b[9]);
  }
  if (p + 4 > b.length || b[p] !== 0xff || (b[p + 1] & 0xe6) !== 0xe2) return null;   // Layer III
  const version = (b[p + 1] >> 3) & 3;   // 3: MPEG-1, 2: MPEG-2, 0: MPEG-2.5
  const first = version === 3;
  const bitrate = (first ? [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320]
    : [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160])[b[p + 2] >> 4];
  const base = [44100, 48000, 32000][(b[p + 2] >> 2) & 3];
  if (version === 1 || !bitrate || !base) return null;
  const rate = base / { 3: 1, 2: 2, 0: 4 }[version];
  const end = p + Math.floor(((first ? 144 : 72) * bitrate * 1000) / rate) + ((b[p + 2] >> 1) & 1);
  const mono = b[p + 3] >> 6 === 3;
  const x = p + 4 + (first ? (mono ? 17 : 32) : mono ? 9 : 17);
  const name = String.fromCharCode(...b.subarray(x, x + 4));
  if (name !== "Xing" && name !== "Info") return null;
  const flags = b[x + 7];
  const at = x + 8 + (flags & 1 ? 4 : 0) + (flags & 2 ? 4 : 0) + (flags & 4 ? 100 : 0) + (flags & 8 ? 4 : 0);
  if (!(flags & 1) || !b[at] || at + 24 > Math.min(end, b.length)) return null;
  const count = ((b[x + 8] << 24) | (b[x + 9] << 16) | (b[x + 10] << 8) | b[x + 11]) >>> 0;
  const start = (b[at + 21] << 4) | (b[at + 22] >> 4);
  const length = count * (first ? 1152 : 576) - start - (((b[at + 22] & 15) << 8) | b[at + 23]);
  return start && length > 0 ? { end, rate, start, length } : null;
}

/** The sound `tag` names in `buffer`, the file decoded without its frame,
 * with `extra` samples more before it: as much of an AudioBuffer as is read
 * here. */
function trimmed(buffer, tag, extra) {
  const from = Math.round(((tag.start + extra) * RATE) / tag.rate);
  const to = Math.min(buffer.length, from + Math.round((tag.length * RATE) / tag.rate));
  if (to <= from) throw new Error("the MP3 is shorter than its tag says");
  return {
    length: to - from, numberOfChannels: buffer.numberOfChannels,
    getChannelData: (c) => buffer.getChannelData(c).subarray(from, to),
  };
}

/** A 48 kHz MP3 without a tag (LAME, 480 bytes): one click, which a decoder
 * that takes nothing off gives at sample 3105. */
const MP3_CLICK =
  "//sUxAADwAABpAAAACAAADSAAAAEGBGQQDAlBpMu8MX2zhSH/h8vDC3+Uh9TvTDC35RJJJJICDOIsHMBZUJcPneWCoY+kAiP+ZCoo/+5mqlZ" +
  "QUAkoOrBp5WeIrOq9waU//sUxCWAAAABpAAAACB0ACGmgDAAHV/ZO/kodK/BpYaLKkxBTUU0LjCqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq" +
  "qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq//sUxDyAA3gBcrgBABB5gF8ngAAAqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq" +
  "qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq//sUxESDwAABpAAAACAAADSAAAAEqqqqqqqqqqqqqqqqqqqq" +
  "qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq//sUxGoDwAABpAAAACAAADSAAAAE" +
  "qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqq";
let mp3Measured = null;

/** What this browser's decoder leaves of its own before the sound of an MP3
 * without a tag: MP3_DECODER samples (Chromium, WebKit on Linux) or 0
 * (WebKit on a Mac). Null when it is neither: its own decoding is then left
 * alone. Measured once a page. */
function mp3Extra() {
  mp3Measured ??= decodeBytes(Uint8Array.from(atob(MP3_CLICK), (c) => c.charCodeAt(0)).buffer).then((buffer) => {
    const s = buffer.getChannelData(0);
    let peak = 0;
    for (let i = 1; i < s.length; i++) if (Math.abs(s[i]) > Math.abs(s[peak])) peak = i;
    return [MP3_DECODER, 0].find((extra) => Math.abs(3105 - MP3_DECODER + extra - peak) <= 2) ?? null;
  }).catch(() => null);
  return mp3Measured;
}

const channelsOf = (buffer) => Array.from({ length: buffer.numberOfChannels }, (_, c) => buffer.getChannelData(c));

/**
 * The file at `url` as exportVideo's `soundtrack`: one or two channels at
 * RATE. Four (quad) and six (5.1) are mixed down to two as Web Audio mixes
 * them for a stereo output (which leaves out the low-frequency channel); of
 * any other number it would drop all but two, so that is an error. On the page
 * only: a Worker has no OfflineAudioContext. Rejects when it cannot be
 * fetched or decoded.
 */
export async function loadSoundtrack(url, { signal } = {}) {
  let buffer = await decodeSound(url, "the soundtrack", signal);
  if (buffer.numberOfChannels > 2) {
    if (![4, 6].includes(buffer.numberOfChannels)) {
      throw fail(`the soundtrack ${url} has ${buffer.numberOfChannels} channels, which the browser cannot mix down: give it one or two`);
    }
    const down = new OfflineAudioContext(2, buffer.length, RATE);
    const source = down.createBufferSource();
    source.buffer = buffer;
    source.connect(down.destination);
    source.start();
    buffer = await down.startRendering();
  }
  signal?.throwIfAborted();
  return channelsOf(buffer);
}

/** The file at `url` as an entry of exportVideo's `sounds`, at `gain`: see
 * `effect`. On the page only, as loadSoundtrack. */
export async function loadSoundFile(url, { gain = 1, signal } = {}) {
  const buffer = await decodeSound(url, "the sound file", signal);
  signal?.throwIfAborted();
  return effect(channelsOf(buffer), gain);
}

// ---- the pictures ----

let rgbScratch = new Uint8Array(0);

/**
 * Straight RGBA `rgba` (`w` by `h`) flattened onto `matte` ([r, g, b],
 * 0 to 255) and converted to I420, BT.709 limited range, `W` by `H` (even;
 * the extra column and row are black, as `render`'s pad). Returns `out`.
 */
export function toI420(rgba, w, h, W, H, matte, out = new Uint8Array((W * H * 3) / 2)) {
  // Flattened RGB, W by H, black past the picture (kept between frames).
  if (rgbScratch.length !== W * H * 3) rgbScratch = new Uint8Array(W * H * 3);
  const rgb = rgbScratch;
  if (w < W) for (let y = 0; y < H; y++) rgb.fill(0, 3 * (y * W + w), 3 * (y * W + W));
  if (h < H) rgb.fill(0, 3 * h * W);
  const mul255 = (a, b) => {
    const t = a * b + 128;
    return (t + (t >> 8)) >> 8;
  };
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const s = 4 * (y * w + x);
      const d = 3 * (y * W + x);
      const a = rgba[s + 3];
      if (a === 255) {
        rgb[d] = rgba[s];
        rgb[d + 1] = rgba[s + 1];
        rgb[d + 2] = rgba[s + 2];
      } else {
        const inv = 255 - a;
        rgb[d] = Math.min(255, mul255(rgba[s], a) + mul255(matte[0], inv));
        rgb[d + 1] = Math.min(255, mul255(rgba[s + 1], a) + mul255(matte[1], inv));
        rgb[d + 2] = Math.min(255, mul255(rgba[s + 2], a) + mul255(matte[2], inv));
      }
    }
  }
  // BT.709: Y = 16 + 219 (0.2126 R + 0.7152 G + 0.0722 B) / 255, and the
  // colour differences scaled to 16..240 about 128.
  const kr = 0.2126;
  const kb = 0.0722;
  const kg = 1 - kr - kb;
  const ys = 219 / 255;
  const cs = 224 / 255;
  for (let i = 0, p = 0; i < W * H; i++, p += 3) {
    out[i] = Math.round(16 + ys * (kr * rgb[p] + kg * rgb[p + 1] + kb * rgb[p + 2]));
  }
  const u = W * H;
  const v = u + (W * H) / 4;
  const cw = W / 2;
  for (let y = 0; y < H / 2; y++) {
    for (let x = 0; x < cw; x++) {
      let r = 0;
      let g = 0;
      let b = 0;
      for (const [dx, dy] of [[0, 0], [1, 0], [0, 1], [1, 1]]) {
        const p = 3 * ((2 * y + dy) * W + 2 * x + dx);
        r += rgb[p];
        g += rgb[p + 1];
        b += rgb[p + 2];
      }
      r /= 4;
      g /= 4;
      b /= 4;
      const yy = kr * r + kg * g + kb * b;
      out[u + y * cw + x] = Math.round(128 + (cs * (b - yy)) / (2 * (1 - kb)));
      out[v + y * cw + x] = Math.round(128 + (cs * (r - yy)) / (2 * (1 - kr)));
    }
  }
  return out;
}

// ---- codecs ----

/** H.264 High at the lowest level that holds `w` by `h` at `fps`. */
function avcCodec(w, h, fps) {
  const mbs = Math.ceil(w / 16) * Math.ceil(h / 16);
  const levels = [[30, 1620, 40500], [31, 3600, 108000], [32, 5120, 216000], [40, 8192, 245760],
    [42, 8704, 522240], [50, 22080, 589824], [51, 36864, 983040], [52, 36864, 2073600],
    [60, 139264, 4177920], [61, 139264, 8355840], [62, 139264, 16711680]];
  const level = levels.find(([, f, s]) => mbs <= f && mbs * fps <= s)?.[0] ?? 62;
  return `avc1.6400${level.toString(16).padStart(2, "0")}`;
}

/** VP9 profile 0, 8 bits, at the lowest level that holds it. */
function vp9Codec(w, h, fps) {
  const size = w * h;
  const levels = [[10, 36864, 829440], [11, 73728, 2764800], [20, 122880, 4608000], [21, 245760, 9216000],
    [30, 552960, 20736000], [31, 983040, 36864000], [40, 2228224, 83558400], [41, 2228224, 160432128],
    [50, 8912896, 311951360], [51, 8912896, 588251136], [52, 8912896, 1176502272],
    [60, 35651584, 1176502272], [61, 35651584, 2353004544], [62, 35651584, 4706009088]];
  const level = levels.find(([, s, r]) => size <= s && size * fps <= r)?.[0] ?? 62;
  return `vp09.00.${level}.08`;
}

const FORMATS = {
  // Bits a pixel a frame: about what `render`'s CRF 16 (H.264) and CRF 28
  // (VP9) spend on a movie's flat colour and sharp edges, a little over.
  mp4: { video: avcCodec, audio: "mp4a.40.2", audioBitrate: 192000, bpp: 0.25, type: "video/mp4" },
  webm: { video: vp9Codec, audio: "opus", audioBitrate: 128000, bpp: 0.2, type: "video/webm" },
};

function videoConfig(format, w, h, fps) {
  const f = FORMATS[format];
  const config = {
    codec: f.video(w, h, fps),
    width: w,
    height: h,
    framerate: fps,
    bitrate: Math.max(200000, Math.round(w * h * fps * f.bpp)),
    latencyMode: "quality",
  };
  if (format === "mp4") config.avc = { format: "avc" };
  return config;
}

function audioConfig(format) {
  const f = FORMATS[format];
  return { codec: f.audio, sampleRate: RATE, numberOfChannels: 2, bitrate: f.audioBitrate };
}

async function supported(Encoder, config) {
  try {
    return (await Encoder?.isConfigSupported(config))?.supported === true;
  } catch {
    return false;
  }
}

/** Whether this browser can put `format`'s sound in a file: its
 * AudioEncoder takes the codec (AAC for an MP4, Opus for a WebM) and, for
 * AAC, the encoder's priming can be measured (#698; aacPriming: once a
 * page, a quarter second of noise encoded and decoded). */
async function carriesSound(format) {
  const config = audioConfig(format);
  return typeof AudioEncoder === "function" && (await supported(AudioEncoder, config))
    && (format !== "mp4" || (await aacPriming(config)) != null);
}

/** The formats this browser can encode a movie to, "mp4" and "webm" (each
 * with its video codec at 640 by 360, 30 fps), those whose sound it can
 * encode too first (#696), "mp4" before "webm" otherwise: ["mp4", "webm"]
 * where both carry their sound, ["webm", "mp4"] where only a WebM does (no
 * AAC encoder, as in Chromium on Linux, or one whose priming cannot be
 * measured). [] where there is no WebCodecs.
 * exportVideo's default is the first. */
export async function exportFormats() {
  if (typeof VideoEncoder !== "function") return [];
  const withSound = [];
  const without = [];
  for (const format of Object.keys(FORMATS)) {
    if (!(await supported(VideoEncoder, videoConfig(format, 640, 360, 30)))) continue;
    ((await carriesSound(format)) ? withSound : without).push(format);
  }
  return [...withSound, ...without];
}

/** An error of the export's own (not the program's). */
function fail(message) {
  const e = new Error(message);
  e.name = "ExportError";
  return e;
}

/**
 * Render the movie `source` on `engine` (a PsAnim) to a video file.
 * Options: `format` ("mp4" or "webm"; default the first exportFormats()
 * gives: one that can carry the sound where this browser has one), `params` (the program's parameters, as engine.open takes them),
 * `signals` (a signals CSV's text, as engine.open takes it),
 * `soundtrack` (one or two Float32Arrays at 48 kHz, `loadSoundtrack`'s: the
 * sound under the film, as `render --audio`),
 * `sounds` (a sound map, decoded: a name to its mono samples at 48 kHz,
 * `loadSoundFile`'s, played instead of the voice of that name, or to the
 * Error that kept it from being read, thrown if the movie plays it),
 * (a cue, or a step's `sound`, that neither names nor a built-in voice is
 * an error: a cue's before the first frame),
 * `sound` (false: leave the movie's own sounds out and keep the
 * soundtrack, as `render --no-sounds`),
 * `onProgress(done, total)` after each frame, `signal` (an AbortSignal).
 * Returns { blob, format, width, height, fps, frames, duration, video,
 * audio, sounds }: `video` and `audio` the codecs (`audio` null when the
 * file has no sound), `sounds` how many sounds the movie made (cues and a
 * step's `sound`; not the soundtrack): in the file unless `audio` is null,
 * when the browser could not encode the format's sound. The engine is
 * left with the movie open at scale 1. Throws PsAnimError when the program
 * fails, as engine.open and engine.render do.
 */
export async function exportVideo(engine, source, { format, params = {}, signals = null, soundtrack = null, sounds = {}, sound = true, onProgress, signal } = {}) {
  if (typeof VideoEncoder !== "function") {
    throw fail("this browser has no WebCodecs VideoEncoder (it needs a secure context: https or localhost)");
  }
  if (format == null) {
    format = (await exportFormats())[0];
    if (!format) throw fail("this browser cannot encode H.264 or VP9 with WebCodecs");
  }
  if (!Object.hasOwn(FORMATS, format)) throw fail(`no export format ${JSON.stringify(format)}: mp4 or webm`);
  const meta = engine.open(source, { scale: 1, params, signals });
  engine.takePrinted();
  const w = meta.pixel_width;
  const h = meta.pixel_height;
  const W = w + (w % 2);
  const H = h + (h % 2);
  const fps = meta.fps;
  const frames = meta.frames;
  const matte = (meta.background ?? [0, 0, 0]).map((c) => Math.round(c * 255));
  const vConfig = videoConfig(format, W, H, fps);
  if (!(await supported(VideoEncoder, vConfig))) {
    throw fail(`this browser cannot encode ${vConfig.codec} at ${W}x${H}, ${fps} fps for ${format}`);
  }
  const check = () => {
    if (signal?.aborted) throw signal.reason ?? fail("the export was stopped");
  };
  // The sounds, as they are found: one whose file could not be read, or
  // that nothing is called (#729), stops the export there, the cues' before
  // the first frame, a step's `sound` at the frame that makes it.
  const placed = [];
  let voices = null;
  const known = (name) => {
    voices ??= new Set(engine.voiceNames());
    if (Object.hasOwn(sounds, name) || voices.has(name)) return;
    const list = (names) => names.map((n) => `/${n}`).join(" ");
    const mapped = Object.keys(sounds);
    throw fail(`nothing is called /${name}: ${mapped.length ? `the sounds map names ${list(mapped)}` : "no sounds map was given"}, and the built-in voices are ${list([...voices])}`);
  };
  const put = (s) => {
    if (sound) {
      known(s.name);
      if (Object.hasOwn(sounds, s.name) && sounds[s.name] instanceof Error) throw sounds[s.name];
    }
    placed.push(s);
  };
  const seconds = frames / fps;
  if (sound) {
    const end = Math.min(seconds, meta.duration);
    for (const c of meta.cues ?? []) {
      // One past the end is not heard, but its name is checked, as
      // `render` does (#819).
      known(c.name);
      if (c.t >= 0 && c.t < end) put({ at: c.t, name: c.name, opts: c.opts });
    }
  }

  // Video: one frame at a time, its time k / fps.
  const timescale = Math.round(fps * 1000);
  const vChunks = [];
  let description = null;
  let encodeError = null;
  const vEncoder = new VideoEncoder({
    output: (chunk, m) => {
      const data = new Uint8Array(chunk.byteLength);
      chunk.copyTo(data);
      if (m?.decoderConfig?.description && !description) description = copyBytes(m.decoderConfig.description);
      vChunks.push({ data, us: chunk.timestamp, key: chunk.type === "key" });
    },
    error: (e) => { encodeError = e; },
  });
  vEncoder.configure(vConfig);
  const persistent = meta.mode === "persistent";
  const yuv = new Uint8Array((W * H * 3) / 2);
  const keyEvery = Math.max(1, Math.round(KEY_EVERY * fps));
  try {
    for (let k = 0; k < frames; k++) {
      check();
      if (encodeError) throw encodeError;
      const t = k / fps;
      const f = engine.render(t);
      toI420(f.data, f.width, f.height, W, H, matte, yuv);
      for (const s of engine.takeSounds()) {
        if (!s.catchup) put({ at: place(s.t, t, 0, fps, meta.tick_rate, persistent), name: s.name, opts: s.opts });
      }
      engine.takePrinted();
      const frame = new VideoFrame(yuv, {
        format: "I420", codedWidth: W, codedHeight: H,
        timestamp: Math.round((k * 1e6) / fps), duration: Math.round(1e6 / fps),
        colorSpace: { primaries: "bt709", transfer: "bt709", matrix: "bt709", fullRange: false },
      });
      vEncoder.encode(frame, { keyFrame: k % keyEvery === 0 });
      frame.close();
      while (vEncoder.encodeQueueSize > 2 && !encodeError) await new Promise((r) => setTimeout(r, 0));
      onProgress?.(k + 1, frames);
    }
    await vEncoder.flush();
  } finally {
    if (vEncoder.state !== "closed") vEncoder.close();
  }
  if (encodeError) throw encodeError;
  check();
  // Presentation times from the encoder's own (microseconds), in frames.
  const video = {
    codec: vConfig.codec, width: W, height: H, timescale, description,
    frames: vChunks.map((c) => ({ data: c.data, key: c.key, pts: Math.round((c.us * fps) / 1e6) * 1000, duration: 1000 })),
    duration_ms: (frames / fps) * 1000,
  };

  // Sound: the cues in the film's span and the step's sounds, mixed over
  // the soundtrack.
  let audio = null;
  let audioCodec = null;
  const mixed = sound && placed.length > 0;
  if (mixed || soundtrack) {
    const aConfig = audioConfig(format);
    // AAC's priming is the encoder's own: measured, or no sound.
    const priming = !(await carriesSound(format)) ? null : format === "mp4" ? await aacPriming(aConfig) : 0;
    if (priming != null) {
      // Each waveform made once for its name and options, the cache bounded
      // as mix.rs bounds it: past CACHE_SAMPLES it starts again, so a step
      // whose pitch never repeats costs time, not memory.
      const made = new Map();
      let held = 0;
      const samples = (name, opts) => {
        if (Object.hasOwn(sounds, name)) return sounds[name];
        const o = Object.fromEntries(Object.entries(opts).filter(([key]) => key !== "Gain" && key !== "Pan"));
        const key = voiceKey(name, o);
        let s = made.get(key);
        if (!s) {
          s = engine.voice(name, o, RATE);
          if (held + s.length > CACHE_SAMPLES) {
            made.clear();
            held = 0;
          }
          held += s.length;
          made.set(key, s);
        }
        return s;
      };
      const blocks = soundBlocks(seconds, { placed: mixed ? placed : null, samples, soundtrack });
      audio = await encodeAudio(blocks, Math.round(seconds * RATE), aConfig, check, priming);
      audioCodec = aConfig.codec;
    }
  }
  const bytes = format === "mp4" ? muxMp4({ video, audio }) : muxWebm({ video, audio });
  return {
    blob: new Blob([bytes], { type: FORMATS[format].type }),
    format, width: W, height: H, fps, frames, duration: seconds,
    video: vConfig.codec, audio: audioCodec, sounds: sound ? placed.length : 0,
  };
}

/** Silence encoded before an AAC track, and skipped with the priming by the
 * MP4's edit list: one frame. WebKit's encoder (27.2, macOS) gives back
 * silence for the first 1024 samples it is fed, so a soundtrack lost its
 * first 21 ms (#722). */
const AAC_LEAD = 1024;
/** Silence encoded after an AAC track, whose packets past the track's end
 * are dropped: four frames. WebKit's encoder on Linux keeps its last frames
 * back when flushed, so a film's last 49 ms of sound were lost (#722). */
const AAC_TAIL = 4096;

/** Encode interleaved stereo (RATE), `n` frames that come in `blocks`, with
 * `config`; the muxer's audio: { codec, rate, channels, description, delay,
 * frames }. The next block is made once the encoder has taken most of the
 * one before, so the film's sound is never held (#803). `check` throws to
 * stop it. */
async function encodeAudio(blocks, n, config, check, priming) {
  const chunks = [];
  let description = null;
  let error = null;
  let wake = null;
  const encoder = new AudioEncoder({
    output: (chunk, m) => {
      const data = new Uint8Array(chunk.byteLength);
      chunk.copyTo(data);
      if (m?.decoderConfig?.description && !description) description = copyBytes(m.decoderConfig.description);
      chunks.push({ data, us: chunk.timestamp, dus: chunk.duration });
    },
    error: (e) => { error = e; wake?.(); },
  });
  encoder.ondequeue = () => wake?.();
  encoder.configure(config);
  const opus = config.codec === "opus";
  const lead = opus ? 0 : AAC_LEAD;
  const put = (at, samples) => {
    const data = new AudioData({
      format: "f32", sampleRate: RATE, numberOfChannels: 2, numberOfFrames: samples.length / 2,
      timestamp: Math.round((at * 1e6) / RATE), data: samples,
    });
    encoder.encode(data);
    data.close();
  };
  const go = () => {
    check();
    if (error) throw error;
  };
  // Until the encoder has taken a piece, or 10 ms: an `abort` is heard, and
  // a browser without `dequeue` goes on.
  const wait = (ms = 10) => new Promise((resolve) => {
    const timer = setTimeout(resolve, ms);
    wake = () => { clearTimeout(timer); resolve(); };
  });
  const piece = new Float32Array(2 * PIECE);
  let filled = 0;
  let at = lead;
  const send = async () => {
    go();
    put(at, piece.subarray(0, filled));
    at += filled / 2;
    filled = 0;
    while (encoder.encodeQueueSize > QUEUE && !error) {
      await wait();
      go();
    }
  };
  try {
    if (lead) put(0, new Float32Array(2 * lead));
    for (const b of blocks) {
      for (let i = 0; i < b.length;) {
        const part = b.subarray(i, i + piece.length - filled);
        piece.set(part, filled);
        filled += part.length;
        i += part.length;
        if (filled === piece.length) await send();
      }
      // An encoder that keeps up never makes this wait: let an `abort` in.
      await wait(0);
      go();
    }
    if (filled) await send();
    if (!opus) put(lead + n, new Float32Array(2 * AAC_TAIL));
    await encoder.flush();
    go();
  } finally {
    if (encoder.state !== "closed") encoder.close();
  }
  if (error) throw error;
  // Opus says its pre-skip in its header (OpusHead, bytes 10 and 11).
  const delay = opus && description?.length >= 12 ? description[10] | (description[11] << 8) : opus ? 312 : priming + lead;
  const toSamples = (us) => Math.round((us * RATE) / 1e6);
  // An AAC frame is 1024 samples, whatever the microseconds round to; those
  // up to the track's end are kept.
  const frames = !opus ? chunks.slice(0, Math.ceil((delay + n) / 1024)).map((c, i) => ({ data: c.data, pts: i * 1024, duration: 1024 })) : chunks.map((c, i) => {
    const pts = toSamples(c.us);
    const next = i + 1 < chunks.length ? toSamples(chunks[i + 1].us) : pts + toSamples(c.dus ?? 0);
    return { data: c.data, pts, duration: Math.max(next - pts, 0) };
  });
  return {
    codec: config.codec, rate: RATE, channels: 2, description, delay, frames, samples: n,
    bitrate: config.bitrate,
  };
}

let primingMeasured = null;

/**
 * The AAC encoder's priming: the samples it puts before the sound, which
 * the MP4's edit list skips. Each encoder has its own (Apple's, which
 * Chromium and Safari use on macOS, 2112), so it is measured, once a page:
 * a burst of noise 0.05 s in is encoded with `config`, decoded with
 * WebCodecs' AudioDecoder (which leaves the priming in: it has no edit
 * list to read), and found again by cross-correlation; the lag is the
 * priming. Null when it cannot be measured (no AudioDecoder, a decode that
 * fails, or no clear match): the MP4 then has no sound, not sound at the
 * wrong time. Measured 2112 in Chromium 159 and WebKit 27.2 on macOS.
 */
function aacPriming(config) {
  primingMeasured ??= measurePriming(config).catch(() => null);
  return primingMeasured;
}

async function measurePriming(config) {
  if (typeof AudioDecoder !== "function") return null;
  const n = 12000;
  const [from, to] = [2400, 7200];
  const src = new Float32Array(n);
  let seed = 1;
  for (let i = from; i < to; i++) {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    src[i] = (seed / 2147483648 - 0.5) * 0.8;
  }
  const interleaved = new Float32Array(2 * n);
  for (let i = 0; i < n; i++) interleaved[2 * i] = interleaved[2 * i + 1] = src[i];
  const chunks = [];
  let decoderConfig = null;
  const encoder = new AudioEncoder({
    output: (c, m) => {
      chunks.push(c);
      if (m?.decoderConfig) decoderConfig ??= m.decoderConfig;
    },
    error: () => {},
  });
  encoder.configure(config);
  const data = new AudioData({ format: "f32", sampleRate: RATE, numberOfFrames: n, numberOfChannels: 2, timestamp: 0, data: interleaved });
  encoder.encode(data);
  data.close();
  await encoder.flush();
  encoder.close();
  if (!decoderConfig || !chunks.length) return null;
  const parts = [];
  let failed = false;
  const decoder = new AudioDecoder({
    output: (d) => {
      const f = new Float32Array(d.numberOfFrames);
      d.copyTo(f, { planeIndex: 0, format: "f32-planar" });
      parts.push(f);
      d.close();
    },
    error: () => { failed = true; },
  });
  decoder.configure(decoderConfig);
  for (const c of chunks) decoder.decode(c);
  await decoder.flush();
  decoder.close();
  if (failed) return null;
  const total = parts.reduce((k, f) => k + f.length, 0);
  const decoded = new Float32Array(total);
  let at = 0;
  for (const f of parts) {
    decoded.set(f, at);
    at += f.length;
  }
  let energy = 0;
  for (let i = from; i < to; i++) energy += src[i] * src[i];
  let best = -Infinity;
  let lag = 0;
  for (let k = 0; k + to <= total && k < 8192; k++) {
    let sum = 0;
    for (let i = from; i < to; i++) sum += src[i] * decoded[i + k];
    if (sum > best) {
      best = sum;
      lag = k;
    }
  }
  // A clear match carries most of the burst's energy (the codec loses a little).
  return best > 0.5 * energy ? lag : null;
}
