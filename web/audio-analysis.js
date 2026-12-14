// audio-analysis.js: the browser's producer of the audio contract's signals
// (docs/audio.md, #198). Sound in, as samples; out, rows of `audio.level`
// and the `audio.band` bank every 10 ms, onsets, and the waveform banks.
// No Web Audio here: audio-feed.js captures the sound and hands the samples
// over, and the Node tests (web/test/audio.test.mjs) feed the contract's
// fixture files through the same code.
//
// The rules are the reference producer's (crates/psanim/tests/audio_fixture)
// and the macOS host's (hosts/macos/menubar/Sources/PsanimHostCore/Audio.swift),
// which this is a port of: a Hann window of 4096 samples centred on each
// row, zeros before the sound starts, each FFT bin's power shared between
// the bands by how much of its width falls in each, and onsets from the
// spectral flux of 10 ms frames (#315). No smoothing over time: the
// contract leaves that to the movie.

/** The contract's constants (`psanim::audio` in the engine). */
export const FLOOR_DB = -60;
export const BAND_LOW_HZ = 40;
export const BAND_HIGH_HZ = 16000;
export const DEFAULT_BANDS = 16;
export const MAX_BANDS = 64;
export const ROWS_PER_SECOND = 100;
export const MIN_ONSET_GAP = 0.05;
export const ONSET_BANDS = 24;
export const ONSET_FLOOR = 0.012;
export const ONSET_RATIO = 0.7;
export const ONSET_MEAN_FRAMES = 50;
export const ONSET_HOLD_FRAMES = 6;
export const WAVE_POINTS = 128;
export const WAVE_FLOOR = 0.001;
/** The widest bin a producer may use: a 4096-sample window's at 48 kHz,
 * narrower than the lowest of 16 bands (40 to 58 Hz). */
export const WIDEST_BIN_HZ = 48000 / 4096;
/** The onset bands of the silence before a sound. */
const SILENT_BANDS = new Float64Array(ONSET_BANDS);

/** A level from an amplitude (that of a sine with the same power; 1 is
 * full scale): 0 at the floor and below, 1 at full scale, linear in dB. */
export function scale(amplitude) {
  if (!(amplitude > 0)) return 0;
  return Math.min(1, Math.max(0, 1 + (20 * Math.log10(amplitude)) / -FLOOR_DB));
}

/** The `n + 1` edges of `n` bands, evenly spaced in log frequency. */
export function bandEdges(n) {
  n = Math.max(1, n);
  const ratio = BAND_HIGH_HZ / BAND_LOW_HZ;
  const out = [];
  for (let k = 0; k <= n; k++) {
    out.push(k === 0 ? BAND_LOW_HZ : k === n ? BAND_HIGH_HZ : BAND_LOW_HZ * Math.pow(ratio, k / n));
  }
  return out;
}

/** The band of `n` that `hz` falls in, or null. */
export function bandOf(hz, n) {
  if (!(hz >= BAND_LOW_HZ && hz < BAND_HIGH_HZ)) return null;
  const k = Math.floor((Math.log(hz / BAND_LOW_HZ) / Math.log(BAND_HIGH_HZ / BAND_LOW_HZ)) * n);
  return Math.min(k, n - 1);
}

/** The samples averaged into each waveform point: the rate over 6000,
 * rounded (8 at 48 kHz, 7 at 44.1 kHz). */
export function waveStep(rate) {
  return Math.max(1, Math.round(rate / 6000));
}

/** The onset rule's window: the smallest power of two at least `rate / 24`
 * samples (2048 at 44.1 and 48 kHz). */
export function onsetWindow(rate) {
  const want = Math.max(1, Math.ceil(rate / 24));
  let n = 1;
  while (n < want) n *= 2;
  return n;
}

/** The window the rows use: the smallest power of two whose bins are no
 * wider than WIDEST_BIN_HZ (4096 at 44.1 and 48 kHz, 8192 at 96 kHz). */
export function windowSize(rate) {
  let n = 256;
  while (rate / n > WIDEST_BIN_HZ + 1e-9) n *= 2;
  return n;
}

/** Which DFT bins each band sums, and with what share of the bin's power:
 * bin b covers (b - 1/2) to (b + 1/2) bin widths, shared by how much of
 * that width falls in each band. Per band: [[bin, share], ...]. */
export function bandBins(edges, binHz, size) {
  const out = [];
  for (let k = 0; k + 1 < edges.length; k++) {
    const lo = edges[k] / binHz, hi = edges[k + 1] / binHz;
    const first = Math.max(1, Math.floor(lo - 0.5));
    const last = Math.min(size / 2 - 1, Math.ceil(hi + 0.5));
    const bins = [];
    for (let b = first; b <= last; b++) {
      const overlap = Math.min(b + 0.5, hi) - Math.max(b - 0.5, lo);
      if (overlap > 0) bins.push([b, overlap]);
    }
    out.push(bins);
  }
  return out;
}

function hann(n) {
  const w = new Float64Array(n);
  for (let i = 0; i < n; i++) w[i] = 0.5 - 0.5 * Math.cos((2 * Math.PI * i) / n);
  return w;
}

/** An in-place radix-2 forward FFT of one size, unscaled. */
class FFT {
  constructor(n) {
    this.n = n;
    this.rev = new Uint32Array(n);
    let bits = 0;
    while ((1 << bits) < n) bits++;
    for (let i = 0; i < n; i++) {
      let r = 0;
      for (let b = 0; b < bits; b++) if (i & (1 << b)) r |= 1 << (bits - 1 - b);
      this.rev[i] = r;
    }
    this.cos = new Float64Array(n / 2);
    this.sin = new Float64Array(n / 2);
    for (let i = 0; i < n / 2; i++) {
      this.cos[i] = Math.cos((2 * Math.PI * i) / n);
      this.sin[i] = -Math.sin((2 * Math.PI * i) / n);
    }
  }

  forward(re, im) {
    const n = this.n, rev = this.rev;
    for (let i = 0; i < n; i++) {
      const j = rev[i];
      if (j > i) {
        let t = re[i]; re[i] = re[j]; re[j] = t;
        t = im[i]; im[i] = im[j]; im[j] = t;
      }
    }
    for (let len = 2; len <= n; len *= 2) {
      const half = len / 2, step = n / len;
      for (let s = 0; s < n; s += len) {
        for (let k = 0; k < half; k++) {
          const wr = this.cos[k * step], wi = this.sin[k * step];
          const a = s + k, b = a + half;
          const xr = re[b] * wr - im[b] * wi;
          const xi = re[b] * wi + im[b] * wr;
          re[b] = re[a] - xr; im[b] = im[a] - xi;
          re[a] += xr; im[a] += xi;
        }
      }
    }
  }
}

/** The level of each band: the power of its bins, as a sine's amplitude,
 * on the one scale. */
function bandLevels(bins, re, im, norm, out) {
  bandAmplitudes(bins, re, im, norm, out);
  for (let k = 0; k < bins.length; k++) out[k] = scale(out[k]);
  return out;
}

/** Each band's amplitude (that of a sine of its power), not yet scaled. */
function bandAmplitudes(bins, re, im, norm, out) {
  for (let k = 0; k < bins.length; k++) {
    let p = 0;
    for (const [b, w] of bins[k]) p += w * (re[b] * re[b] + im[b] * im[b]);
    out[k] = 2 * Math.sqrt(p / norm);
  }
  return out;
}

/** How much a frame of onset bands rose since the one before: the mean
 * over the bands of each one's rise (a fall counts 0), every amplitude
 * divided by `by` before it is scaled. */
function onsetRise(now, before, by) {
  let rise = 0;
  for (let k = 0; k < ONSET_BANDS; k++) rise += Math.max(0, scale(now[k] / by) - scale(before[k] / by));
  return rise / ONSET_BANDS;
}

/**
 * A streaming analyzer: push mono samples in chunks of any size, get the
 * rows whose windows are complete and the onsets found. The same samples
 * give the same output however they are chunked.
 *
 * `push` and `finish` return { rows: [{ centre, level, bands }], onsets:
 * [index, ...] }: a row's `centre` is the stream index (samples from the
 * first pushed) its window is centred on, an onset's index the start of
 * its 10 ms frame, or of the frame before when its sound started there
 * (docs/audio.md, "Onsets"). An onset is given one frame after its own.
 */
export class AudioAnalyzer {
  constructor(rate, bands = DEFAULT_BANDS) {
    this.rate = rate;
    this.bandCount = Math.max(1, Math.min(MAX_BANDS, Math.round(bands) || DEFAULT_BANDS));
    const n = (this.size = windowSize(rate));
    this.weights = hann(n);
    this.sumW2 = this.weights.reduce((a, w) => a + w * w, 0);
    this.bins = bandBins(bandEdges(this.bandCount), rate / n, n);
    this.fft = new FFT(n);
    this.re = new Float64Array(n);
    this.im = new Float64Array(n);
    const m = (this.onsetSize = onsetWindow(rate));
    this.onsetWeights = hann(m);
    this.onsetSumW2 = this.onsetWeights.reduce((a, w) => a + w * w, 0);
    this.onsetBins = bandBins(bandEdges(ONSET_BANDS), rate / m, m);
    this.onsetFFT = new FFT(m);
    this.fre = new Float64Array(m);
    this.fim = new Float64Array(m);
    this.onsetBefore = new Float64Array(ONSET_BANDS);
    this.onsetNow = new Float64Array(ONSET_BANDS);
    this.fluxes = [];
    this.lastOnset = null;
    // The onset bands' amplitudes of the newest frames, oldest first, the
    // first of them frame `onsetAmpsFrom`: an onset is timed from them
    // (#682). Silence before the first frame.
    this.onsetAmps = [];
    this.onsetAmpsFrom = 0;
    this.lastStamp = null;
    // Samples kept, from stream index `bufferStart` (negative at first: the
    // zeros before the sound); `buffer[0..count)` holds them.
    this.buffer = new Float64Array(8 * n);
    this.count = n / 2;
    this.bufferStart = -(n / 2);
    this.nextRow = 0;
    this.frame = Math.max(1, Math.floor(rate / ROWS_PER_SECOND));
    this.frameFill = 0;
    this.frameIndex = 0;
  }

  /** The stream index row `r` is centred on. */
  centreOfRow(r) {
    return Math.round((r / ROWS_PER_SECOND) * this.rate);
  }

  /** Samples pushed so far. */
  get samplesIn() {
    return this.bufferStart + this.count;
  }

  #append(samples) {
    if (this.count + samples.length > this.buffer.length) {
      const grown = new Float64Array(Math.max(2 * this.buffer.length, this.count + samples.length));
      grown.set(this.buffer.subarray(0, this.count));
      this.buffer = grown;
    }
    this.buffer.set(samples, this.count);
    this.count += samples.length;
  }

  /** Add samples (any array of numbers); returns the rows and onsets they
   * complete. */
  push(samples) {
    const out = { rows: [], onsets: [] };
    let i = 0;
    while (i < samples.length) {
      // Up to the end of the current onset frame at most.
      const take = Math.min(samples.length - i, this.frame - this.frameFill);
      this.#append(samples.subarray ? samples.subarray(i, i + take) : samples.slice(i, i + take));
      this.frameFill += take;
      i += take;
      if (this.frameFill === this.frame) this.#endFrame(out);
    }
    this.#rows(out);
    return out;
  }

  /** The sound ended: zeros after it until the last row (the one at or
   * before its end) is given, as the reference does for a file. */
  finish() {
    const out = { rows: [], onsets: [] };
    const end = this.samplesIn;
    const lastRow = Math.floor((end / this.rate) * ROWS_PER_SECOND);
    const need = this.centreOfRow(lastRow) + this.size / 2 - end;
    if (need > 0) this.#append(new Float64Array(need));
    this.#rows(out);
    if (this.frameFill > 0) this.#endFrame(out, end);  // the last, shorter frame
    this.#decide(0, out);                             // nothing after the last
    return out;
  }

  /** The sample at stream index `i`: 0 before the sound or past `limit`. */
  #sample(i, limit) {
    if (i >= limit) return 0;
    const j = i - this.bufferStart;
    return j >= 0 && j < this.count ? this.buffer[j] : 0;
  }

  /** A frame ended: its flux, the mean over the onset bands of each band's
   * rise since the frame before; then the frame before it is decided, now
   * that the flux after it is known. `limit`: samples at or past it are
   * zeros (finish's padding is not part of the last frame). */
  #endFrame(out, limit = Infinity) {
    const m = this.onsetSize;
    const end = (this.frameIndex + 1) * this.frame;
    const fre = this.fre, fim = this.fim, w = this.onsetWeights;
    for (let j = 0; j < m; j++) {
      fre[j] = this.#sample(end - m + j, limit) * w[j];
      fim[j] = 0;
    }
    this.onsetFFT.forward(fre, fim);
    const amps = bandAmplitudes(this.onsetBins, fre, fim, m * this.onsetSumW2, new Float64Array(ONSET_BANDS));
    for (let k = 0; k < ONSET_BANDS; k++) this.onsetNow[k] = scale(amps[k]);
    this.onsetAmps.push(amps);
    if (this.onsetAmps.length > 4) {
      this.onsetAmps.shift();
      this.onsetAmpsFrom += 1;
    }
    let rise = 0;
    for (let k = 0; k < ONSET_BANDS; k++) {
      rise += Math.max(0, this.onsetNow[k] - this.onsetBefore[k]);
      this.onsetBefore[k] = this.onsetNow[k];
    }
    const flux = rise / ONSET_BANDS;
    this.#decide(flux, out);
    this.fluxes.push(flux);
    const keep = ONSET_MEAN_FRAMES + 1;
    if (this.fluxes.length > 2 * keep) this.fluxes.splice(0, this.fluxes.length - keep);
    this.frameIndex += 1;
    this.frameFill = 0;
  }

  /** Decide the newest frame not yet decided (frame `frameIndex - 1`)
   * given the flux of the frame after it. */
  #decide(next, out) {
    const fl = this.fluxes;
    if (!fl.length || this.frameIndex < 1) return;
    const c = fl.length - 1, f = fl[c];
    let sum = 0;
    for (let j = Math.max(0, c - ONSET_MEAN_FRAMES); j < c; j++) sum += fl[j];
    const mean = sum / ONSET_MEAN_FRAMES;
    let held = true;
    for (let j = Math.max(0, c - ONSET_HOLD_FRAMES); j < c; j++) if (!(f >= fl[j])) held = false;
    const i = this.frameIndex - 1, start = i * this.frame;
    const t = start / this.rate;
    if (f >= ONSET_FLOOR + ONSET_RATIO * mean && held && f > next &&
        (this.lastOnset == null || t - this.lastOnset >= MIN_ONSET_GAP - 1e-9)) {
      const stamp = this.#onsetTime(i, start);
      out.onsets.push(stamp);
      this.lastOnset = t;
      this.lastStamp = stamp / this.rate;
    }
  }

  /** The onset bands of frame `j` (silence before the first). */
  #amps(j) {
    return j < this.onsetAmpsFrom ? SILENT_BANDS : this.onsetAmps[j - this.onsetAmpsFrom];
  }

  /** When the sound of the onset at frame `i` (starting at sample `start`)
   * started (docs/audio.md, "Onsets"; #682): the frame before when it rose
   * more than frame `i`, both read from frame `i`'s loudest band, and it
   * stays the gap after the onset before; else frame `i`. */
  #onsetTime(i, start) {
    const e = start - this.frame;
    if (i < 1 || (this.lastStamp != null && e / this.rate - this.lastStamp < MIN_ONSET_GAP - 1e-9)) return start;
    const now = this.#amps(i), before = this.#amps(i - 1);
    let loudest = 0;
    for (let k = 0; k < ONSET_BANDS; k++) loudest = Math.max(loudest, now[k]);
    if (!(loudest > 0)) return start;
    return onsetRise(before, this.#amps(i - 2), loudest) > onsetRise(now, before, loudest) ? e : start;
  }

  #rows(out) {
    const size = this.size, half = size / 2, re = this.re, im = this.im, w = this.weights;
    for (;;) {
      const c = this.centreOfRow(this.nextRow);
      const first = c - half;
      if (first + size > this.samplesIn) break;
      const off = first - this.bufferStart;
      let sum2 = 0;
      for (let i = 0; i < size; i++) {
        const x = this.buffer[off + i];
        sum2 += x * x;
        re[i] = x * w[i];
        im[i] = 0;
      }
      const level = scale(Math.sqrt((2 * sum2) / size));
      this.fft.forward(re, im);
      const bands = bandLevels(this.bins, re, im, size * this.sumW2, new Array(this.bandCount));
      out.rows.push({ centre: c, level, bands });
      this.nextRow += 1;
    }
    // Drop what no later window or onset frame reaches, in batches.
    const keepFrom = Math.min(this.centreOfRow(this.nextRow) - half,
      (this.frameIndex + 1) * this.frame - this.onsetSize);
    const drop = keepFrom - this.bufferStart;
    if (drop > 4 * size) {
      this.buffer.copyWithin(0, drop, this.count);
      this.count -= drop;
      this.bufferStart += drop;
    }
  }
}

/** The history the waveform banks are made from: two windows, in frames. */
export function waveHistoryFrames(rate) {
  return 2 * WAVE_POINTS * waveStep(rate);
}

/**
 * The waveform banks of a history (docs/audio.md, "Waveforms"; `wave_bank`
 * in the Rust fixture): `left` and `right` are the newest frames, oldest
 * first, zeros assumed before them if they are shorter than two windows.
 * The window starts at the latest rising zero crossing of `l + r` that
 * leaves a whole window after it, else it is the newest; each point is the
 * mean of `waveStep` samples; a window quieter than the floor on both
 * channels reads 0. Returns { left, right }, WAVE_POINTS numbers each.
 */
export function waveBanks(left, right, rate) {
  const step = waveStep(rate), n = WAVE_POINTS * step;
  const l = padded(left, 2 * n), r = padded(right, 2 * n);
  let start = n;
  for (let i = n; i >= 1; i--) {
    if (l[i - 1] + r[i - 1] < 0 && l[i] + r[i] >= 0) { start = i; break; }
  }
  let peak = 0;
  for (let i = start; i < start + n; i++) peak = Math.max(peak, Math.abs(l[i]), Math.abs(r[i]));
  const bl = new Array(WAVE_POINTS).fill(0), br = new Array(WAVE_POINTS).fill(0);
  if (peak >= WAVE_FLOOR) {
    for (let k = 0; k < WAVE_POINTS; k++) {
      let sl = 0, sr = 0;
      const i = start + k * step;
      for (let j = i; j < i + step; j++) { sl += l[j]; sr += r[j]; }
      bl[k] = sl / step;
      br[k] = sr / step;
    }
  }
  return { left: bl, right: br };
}

function padded(x, n) {
  const out = new Float64Array(n);
  const m = Math.min(n, x.length);
  for (let i = 0; i < m; i++) out[n - m + i] = x[x.length - m + i];
  return out;
}

/** The newest frames of a stereo stream, for the waveform banks. */
export class WaveTail {
  constructor(frames) {
    this.frames = Math.max(1, frames);
    this.left = new Float32Array(this.frames);
    this.right = new Float32Array(this.frames);
    this.head = 0;
    this.written = 0;
  }

  append(left, right) {
    const n = left.length;
    for (let i = 0; i < n; i++) {
      this.left[this.head] = left[i];
      this.right[this.head] = right[i];
      if (++this.head === this.frames) this.head = 0;
    }
    this.written += n;
  }

  /** The ring's frames, oldest first (zeros before the first written). */
  history() {
    const l = new Float32Array(this.frames), r = new Float32Array(this.frames);
    const tail = this.frames - this.head;
    l.set(this.left.subarray(this.head)); l.set(this.left.subarray(0, this.head), tail);
    r.set(this.right.subarray(this.head)); r.set(this.right.subarray(0, this.head), tail);
    return { left: l, right: r };
  }
}
