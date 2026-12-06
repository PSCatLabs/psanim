// The audio contract's fixture checks (docs/audio.md, "The fixture"), for
// the browser's producer: run in Node by audio.test.mjs on the analyzer
// alone, and in a browser by audio-fixture.html on the whole feed (Web
// Audio, the worklet, the analysis). Each check returns a list of what
// failed (empty: it passed) and what it measured.
//
// An analysis is { rows: [{ centre, level, bands }], onsets: [index] },
// stream indices at 48 kHz from the file's first sample.
import { scale, bandOf, bandEdges, BAND_LOW_HZ, BAND_HIGH_HZ, ROWS_PER_SECOND, WAVE_POINTS, waveBanks, waveHistoryFrames }
  from "../audio-analysis.js";

// The fixture's numbers (crates/psanim/tests/audio_fixture/mod.rs).
export const AMPLITUDE = 0.5;
export const SWEEP_SECONDS = 16;
export const LEVEL_TOLERANCE = 0.03;
export const BAND_TOLERANCE = 0.05;
export const BAND_SEPARATION = 0.2;
export const DWELL_TOLERANCE = 0.25;
export const ONSET_TOLERANCE = 0.02;
export const CLICK_TIMES = Array.from({ length: 16 }, (_, k) => 0.25 + k * 0.5);
export const NOTE_TIMES = Array.from({ length: 32 }, (_, k) => 0.255 + k * 0.3);

export const sweepHz = (t) => BAND_LOW_HZ * Math.pow(BAND_HIGH_HZ / BAND_LOW_HZ, t / SWEEP_SECONDS);
export const loudest = (b) => b.reduce((best, v, k) => (v > b[best] ? k : best), 0);

/** A 16-bit PCM WAV's channels as floats (x / 32768, as browsers decode
 * it), and its rate. */
export function readWav(bytes) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (o) => String.fromCharCode(...bytes.subarray(o, o + 4));
  if (tag(0) !== "RIFF" || tag(8) !== "WAVE") throw new Error("not a WAV file");
  let o = 12, channels = 1, rate = 0, data = null;
  while (o + 8 <= bytes.length) {
    const id = tag(o), size = v.getUint32(o + 4, true);
    if (id === "fmt ") {
      channels = v.getUint16(o + 10, true);
      rate = v.getUint32(o + 12, true);
      if (v.getUint16(o + 22, true) !== 16) throw new Error("not 16-bit");
    } else if (id === "data") {
      data = { at: o + 8, size };
    }
    o += 8 + size + (size & 1);
  }
  const frames = data.size / (2 * channels);
  const out = Array.from({ length: channels }, () => new Float32Array(frames));
  for (let i = 0; i < frames; i++) {
    for (let c = 0; c < channels; c++) out[c][i] = v.getInt16(data.at + 2 * (i * channels + c), true) / 32768;
  }
  return { channels: out, rate };
}

export function checkSweep(a, rate) {
  const fails = [];
  let last = 0;
  const dwell = new Array(16).fill(0);
  for (const r of a.rows) {
    const t = r.centre / rate;
    if (t < 0.1 || t > SWEEP_SECONDS - 0.1) continue;
    const k = loudest(r.bands), want = bandOf(sweepHz(t), 16);
    if (Math.abs(k - want) > 1) fails.push(`at ${t} s band ${k}, the sweep is in ${want}`);
    if (k < last) fails.push(`the bump went back at ${t} s`);
    last = k;
    dwell[k]++;
    if (Math.abs(r.level - scale(AMPLITUDE)) > LEVEL_TOLERANCE) fails.push(`level ${r.level} at ${t} s`);
  }
  const even = (SWEEP_SECONDS / 16) * ROWS_PER_SECOND;
  dwell.forEach((d, k) => {
    const want = k === 0 || k === 15 ? even - 10 : even;
    if (Math.abs(d - want) > want * DWELL_TOLERANCE) fails.push(`band ${k}: ${d} rows, not about ${want}`);
  });
  if (a.onsets.length > 1 || a.onsets.some((i) => i / rate > ONSET_TOLERANCE)) fails.push(`onsets in the sweep: ${a.onsets}`);
  return { fails, measured: { dwell } };
}

function checkOnsets(a, rate, want, what) {
  const fails = [];
  const got = a.onsets.map((i) => i / rate);
  if (got.length !== want.length) fails.push(`${got.length} onsets for ${want.length} ${what}: ${got}`);
  let worst = 0;
  got.forEach((g, k) => {
    if (k >= want.length) return;
    worst = Math.max(worst, Math.abs(g - want[k]));
    if (Math.abs(g - want[k]) > ONSET_TOLERANCE) fails.push(`onset at ${g} for the ${what} at ${want[k]}`);
  });
  return { fails, measured: { onsets: got.length, worstMs: +(worst * 1000).toFixed(2) } };
}

export function checkClicks(a, rate) {
  const r = checkOnsets(a, rate, CLICK_TIMES, "click");
  const between = a.rows.find((row) => Math.abs(row.centre / rate - 0.5) < 1e-9);
  if (between && between.level !== 0) r.fails.push(`the level between clicks is ${between.level}`);
  return r;
}

export const checkNotes = (a, rate) => checkOnsets(a, rate, NOTE_TIMES, "note");

/** Against the reference producer's CSV: the rows within `tolerance`
 * (0.002, as the macOS host is held to) and the onsets on the same rows.
 * `allRows`: the analysis has every row of the file (finished), so the
 * counts must match; a live feed stops at the last whole window. */
export function checkReference(a, rate, csv, { tolerance = 0.002, allRows = true } = {}) {
  const fails = [];
  const lines = csv.trim().split("\n").map((l) => l.split(","));
  const header = lines.shift();
  if (header.length !== 20 || header[1] !== "audio.level" || header[3] !== "audio.band.0" || header[19] !== "audio.onset!") {
    fails.push(`header ${header}`);
  }
  if (allRows && lines.length !== a.rows.length) fails.push(`${lines.length} reference rows, ${a.rows.length} here`);
  let worst = 0, compared = 0;
  const refOnsets = [];
  for (let i = 0; i < lines.length; i++) {
    const row = lines[i], t = Number(row[0]);
    if (row[19] === "x") refOnsets.push(t);
    const mine = a.rows[i];
    if (!mine) continue;
    if (Math.abs(t - mine.centre / rate) > 1e-9) { fails.push(`row ${i} at ${mine.centre / rate}, not ${t}`); break; }
    compared++;
    worst = Math.max(worst, Math.abs(Number(row[1]) - mine.level));
    for (let k = 0; k < 16; k++) worst = Math.max(worst, Math.abs(Number(row[3 + k]) - mine.bands[k]));
  }
  if (worst > tolerance) fails.push(`the largest difference from the reference is ${worst}`);
  // The CSV puts an onset on the row at or after it.
  const lastT = compared ? a.rows[compared - 1].centre / rate : 0;
  const mine = a.onsets.map((i) => Math.ceil((i / rate) * 100 - 1e-9) / 100);
  const ref = allRows ? refOnsets : refOnsets.filter((t) => t <= lastT - 0.02);
  const mineCut = allRows ? mine : mine.filter((t) => t <= lastT - 0.02);
  if (mineCut.join() !== ref.join()) fails.push(`onsets ${mineCut} against the reference's ${ref}`);
  return { fails, measured: { rows: compared, worst, onsets: mineCut.length } };
}

/** Waveform banks against `wave.csv`: `banksAt(end)` gives the banks of
 * the sound before sample `end`. */
export function checkWave(csv, banksAt, { tolerance = 0.0001 } = {}) {
  const fails = [];
  const lines = csv.trim().split("\n").map((l) => l.split(","));
  const header = lines.shift();
  if (header.length !== 1 + 2 * WAVE_POINTS || header[1] !== "l0" || header[1 + WAVE_POINTS] !== "r0") fails.push(`header`);
  let worst = 0, loud = 0;
  for (const row of lines) {
    const w = banksAt(Number(row[0]));
    if (!w) continue;
    for (let k = 0; k < WAVE_POINTS; k++) {
      worst = Math.max(worst, Math.abs(Number(row[1 + k]) - w.left[k]), Math.abs(Number(row[1 + WAVE_POINTS + k]) - w.right[k]));
      loud = Math.max(loud, Math.abs(w.left[k]));
    }
  }
  if (worst > tolerance) fails.push(`the largest waveform difference is ${worst}`);
  if (!(loud > 0.1)) fails.push(`the banks are quiet: ${loud}`);
  return { fails, measured: { banks: lines.length, worst } };
}

/** The banks of the stereo `left`, `right` before sample `end`. */
export function banksBefore(left, right, rate, end) {
  const n = waveHistoryFrames(rate);
  return waveBanks(left.subarray(Math.max(0, end - n), end), right.subarray(Math.max(0, end - n), end), rate);
}

export { bandEdges };
