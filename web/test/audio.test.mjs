// The browser's audio producer (web/audio-analysis.js) held to the audio
// contract (docs/audio.md, #198), as the macOS host's is by its Swift tests:
// sounds made here, and the fixture's files, which tests/web.rs writes
// into PSANIM_AUDIO_FIXTURE before running this. And what a listening
// <psanim-widget> sends with each frame.
//   node --test web/test/audio.test.mjs   (crates/psanim/tests/web.rs runs it)
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import {
  AudioAnalyzer, scale, bandEdges, bandOf, windowSize, onsetWindow, waveStep, waveBanks, waveHistoryFrames, WAVE_POINTS,
} from "../audio-analysis.js";
import {
  AMPLITUDE, LEVEL_TOLERANCE, BAND_TOLERANCE, BAND_SEPARATION, loudest, readWav,
  checkSweep, checkClicks, checkNotes, checkReference, checkWave, banksBefore,
} from "./audio-checks.mjs";

/** Pushed in uneven chunks, as an audio device delivers them, then finished. */
function stream(samples, rate) {
  const a = new AudioAnalyzer(rate);
  const out = { rows: [], onsets: [] };
  const sizes = [1, 7, 512, 480, 4096, 333, 1024, 4800, 100];
  for (let i = 0, k = 0; i < samples.length; k++) {
    const j = Math.min(samples.length, i + sizes[k % sizes.length]);
    const o = a.push(samples.subarray(i, j));
    out.rows.push(...o.rows);
    out.onsets.push(...o.onsets);
    i = j;
  }
  const o = a.finish();
  out.rows.push(...o.rows);
  out.onsets.push(...o.onsets);
  return out;
}

function tone(rate, hz, amp, seconds) {
  const out = new Float32Array(Math.floor(seconds * rate));
  for (let i = 0; i < out.length; i++) out[i] = amp * Math.sin((2 * Math.PI * hz * i) / rate);
  return out;
}

const concat = (...xs) => {
  const out = new Float32Array(xs.reduce((n, x) => n + x.length, 0));
  let o = 0;
  for (const x of xs) { out.set(x, o); o += x.length; }
  return out;
};

test("the contract's numbers", () => {
  assert.equal(scale(1), 1);
  assert.equal(scale(2), 1);
  assert.ok(Math.abs(scale(0.5) - 0.8995) < 0.001);
  assert.ok(scale(0.001) < 1e-12);
  assert.equal(scale(0), 0);
  assert.equal(scale(NaN), 0);
  const e = bandEdges(16);
  const from = [40, 58, 85, 123, 179, 260, 378, 550, 800, 1163, 1692, 2460, 3578, 5203, 7566, 11002];
  from.forEach((f, k) => assert.ok(Math.floor(e[k]) === f || Math.round(e[k]) === f, `band ${k}: ${e[k]}`));
  assert.equal(e[16], 16000);
  assert.equal(bandOf(39.9, 16), null);
  assert.equal(bandOf(15999, 16), 15);
  assert.deepEqual([44100, 48000, 96000, 16000].map(windowSize), [4096, 4096, 8192, 2048]);
  assert.deepEqual([44100, 48000, 96000].map(onsetWindow), [2048, 2048, 4096]);
  assert.deepEqual([48000, 44100, 96000].map(waveStep), [8, 7, 16]);
});

test("silence reads exactly 0 and gives no onset", () => {
  for (const rate of [44100, 48000]) {
    const out = stream(new Float32Array(rate), rate);
    assert.equal(out.rows.length, 101);
    assert.ok(out.rows.every((r) => r.level === 0 && r.bands.every((b) => b === 0)));
    assert.equal(out.onsets.length, 0);
  }
});

test("noise 70 dB down reads 0, so bars rest in a quiet room", () => {
  const rms = Math.pow(10, -70 / 20) / Math.SQRT2;
  let seed = 7;
  const rand = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648) * 2 - 1;
  const s = Float32Array.from({ length: 48000 }, () => rand() * Math.sqrt(3) * rms);
  const out = stream(s, 48000);
  assert.ok(out.rows.every((r) => r.level === 0 && r.bands.every((b) => b === 0)));
  assert.equal(out.onsets.length, 0);
});

test("a steady sine reads its level in its band, at the rates a device gives", () => {
  const edges = bandEdges(16);
  for (const rate of [16000, 24000, 44100, 48000, 96000]) {
    for (let k = 0; k < 16; k++) {
      if (!(edges[k + 1] < (rate / 2) * 0.95)) continue;
      const hz = Math.sqrt(edges[k] * edges[k + 1]);
      for (const amp of [1, AMPLITUDE, 0.01]) {
        const r = new AudioAnalyzer(rate).push(tone(rate, hz, amp, 0.5)).rows[25];
        const want = scale(amp);
        assert.ok(Math.abs(r.level - want) <= LEVEL_TOLERANCE, `${rate} ${hz}: level ${r.level}`);
        assert.ok(Math.abs(r.bands[k] - want) <= BAND_TOLERANCE, `${rate}: band ${k} ${r.bands[k]} for ${want}`);
        assert.equal(loudest(r.bands), k, `${rate}: ${r.bands}`);
        r.bands.forEach((b, j) => {
          if (Math.abs(j - k) >= 2) assert.ok(r.bands[k] - b >= Math.min(BAND_SEPARATION, r.bands[k]), `${rate}: band ${j} beside ${k}`);
        });
      }
    }
  }
});

test("an onset is timed from the start of its sound, loud or quiet (#682)", () => {
  // Kicks (a falling sine, as the fixture's) on 10 ms frames, 0 to 30 dB
  // down: on the one scale a quiet kick's first frame was cut off at the
  // floor, and its onset came a frame late.
  const rate = 48000;
  for (const db of [0, -10, -20, -30]) {
    const s = new Float32Array(rate * 3);
    for (const t0 of [0.5, 1.0, 1.5, 2.0]) {
      const from = Math.round(t0 * rate);
      for (let j = 0; j < rate * 0.4; j++) {
        const t = j / rate, phase = 50 * t + (90 * (1 - Math.exp(-60 * t))) / 60;
        s[from + j] += 0.6 * 10 ** (db / 20) * Math.exp(-t * 36) * Math.sin(2 * Math.PI * phase);
      }
    }
    assert.deepEqual(stream(s, rate).onsets.map((i) => i / rate), [0.5, 1, 1.5, 2], `${db} dB`);
  }
});

test("how the samples are chunked changes nothing", () => {
  const s = concat(tone(48000, 440, 0.3, 0.7), new Float32Array(9000), tone(48000, 2000, 0.8, 0.3));
  const whole = new AudioAnalyzer(48000);
  const one = whole.push(s);
  const rest = whole.finish();
  one.rows.push(...rest.rows);
  one.onsets.push(...rest.onsets);
  assert.deepEqual(stream(s, 48000), one);
  // Each tone's start, and the click where the first is cut off.
  assert.deepEqual(one.onsets.map((i) => i / 48000), [0, 0.7, 0.89]);
});

test("a steady sine stands still in the waveform banks", () => {
  for (const rate of [44100, 48000]) {
    const step = waveStep(rate), n = waveHistoryFrames(rate);
    const s = tone(rate, 220, AMPLITUDE, 1);
    const at = (end) => waveBanks(s.subarray(end - n, end), s.subarray(end - n, end), rate);
    const first = at(rate / 2);
    assert.deepEqual(first.left, first.right);
    for (let k = 0; k < WAVE_POINTS; k++) {
      let want = 0;
      for (let j = 0; j < step; j++) want += AMPLITUDE * Math.sin((2 * Math.PI * 220 * (k * step + j)) / rate);
      want /= step;
      assert.ok(Math.abs(first.left[k] - want) < 0.03, `${rate}: point ${k}`);
    }
    for (const end of [Math.floor(rate * 0.6), Math.floor(rate * 0.7) + 13, rate - 1]) {
      const other = at(end);
      assert.ok(first.left.every((v, k) => Math.abs(v - other.left[k]) < 0.03), `${rate} at ${end}`);
    }
  }
});

test("silence reads 0 in the waveform banks", () => {
  for (const amp of [0, 0.0009]) {
    const s = tone(48000, 1000, amp, 0.2);
    const w = waveBanks(s, s, 48000);
    assert.ok(w.left.every((v) => v === 0) && w.right.every((v) => v === 0));
  }
  const w = waveBanks([], [], 48000);
  assert.equal(w.left.length, WAVE_POINTS);
  assert.ok(w.left.every((v) => v === 0));
});

// --- The fixture's files ---

const dir = process.env.PSANIM_AUDIO_FIXTURE;
const have = dir && existsSync(join(dir, "wave.csv"));
const why = "no fixture: PSANIM_AUDIO_FIXTURE=<dir> cargo test --release -p psanim --test audio a_sixteen writes it (tests/web.rs does)";
const file = (name) => readWav(new Uint8Array(readFileSync(join(dir, name))));
const csv = (name) => readFileSync(join(dir, name), "utf8");

test("the fixture: the sweep, the clicks and the notes pass the tolerances", { skip: !have && why }, () => {
  const checks = { sweep: checkSweep, clicks: checkClicks, notes: checkNotes };
  for (const [name, check] of Object.entries(checks)) {
    const { channels, rate } = file(`${name}.wav`);
    assert.equal(rate, 48000);
    const r = check(stream(channels[0], rate), rate);
    assert.deepEqual(r.fails, [], name);
  }
});

test("the fixture: every row and onset agrees with the reference producer", { skip: !have && why }, () => {
  for (const name of ["sweep", "clicks", "notes"]) {
    const { channels, rate } = file(`${name}.wav`);
    const r = checkReference(stream(channels[0], rate), rate, csv(`${name}.csv`));
    assert.deepEqual(r.fails, [], name);
    console.log(`audio fixture ${name}: ${r.measured.rows} rows, ${r.measured.onsets} onsets, largest difference ${r.measured.worst}`);
  }
});

test("the fixture: the waveform banks agree with the reference producer", { skip: !have && why }, () => {
  const { channels: [l, r], rate } = file("wave.wav");
  const c = checkWave(csv("wave.csv"), (end) => banksBefore(l, r, rate, end));
  assert.deepEqual(c.fails, []);
  console.log(`waveform fixture: ${c.measured.banks} banks, largest difference ${c.measured.worst}`);
});

// --- Feeds on one file ---

/** Just enough of Web Audio and <audio> for audio-feed.js to run on: counts
 * the elements and source nodes made and the plays and pauses, and lets a
 * test post chunks from a feed's tap as the audio thread would. */
function fakeWebAudio() {
  const log = { audios: [], sources: 0, taps: [], plays: 0, pauses: 0 };
  class Audio {
    constructor() { this.paused = true; log.audios.push(this); }
    play() { log.plays++; this.paused = false; return Promise.resolve(); }
    pause() { log.pauses++; this.paused = true; }
  }
  class Node { connect() {} disconnect() {} }
  class AudioWorkletNode extends Node {
    constructor() { super(); this.port = { onmessage: null, postMessage() {} }; log.taps.push(this); }
  }
  const ctx = {
    state: "running", sampleRate: 48000, currentTime: 0, destination: new Node(),
    audioWorklet: { addModule: () => Promise.resolve() },
    resume: () => Promise.resolve(),
    createMediaElementSource: (el) => {
      assert.ok(!el.captured, "an element is captured once");
      el.captured = true;
      log.sources++;
      return new Node();
    },
  };
  return { log, ctx, install: () => Object.assign(globalThis, { Audio, AudioWorkletNode, document: { baseURI: "http://localhost/page/" } }) };
}

test("two band counts on one file share its element, its decode and its play (#346)", async () => {
  const fake = fakeWebAudio();
  fake.install();
  try {
    const { feedFor } = await import("../audio-feed.js");
    const url = "file:song-346.mp3";
    const wide = feedFor(url, { bands: 16, context: fake.ctx });
    const narrow = feedFor(url, { bands: 8, context: fake.ctx });
    const again = feedFor(url, { bands: 8, context: fake.ctx });
    assert.notEqual(wide, narrow, "analysis is per band count");
    assert.equal(again, narrow, "the same band count shares the feed");
    wide.acquire("a");
    narrow.acquire("b");
    again.acquire("c");
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(wide.state, "listening");
    assert.equal(narrow.state, "listening");
    assert.equal(fake.log.audios.length, 1, "one <audio> element");
    assert.equal(fake.log.sources, 1, "the element is captured once");
    assert.equal(wide.element, narrow.element, "widget.audioElement is the same element");
    assert.equal(fake.log.taps.length, 2, "a tap and an analysis for each band count");
    // The same sound through both: 100 ms of a tone in a chunk, band rows per count.
    const chunk = () => {
      const left = tone(48000, 440, 0.3, 0.1);
      return { frame: 0, left, right: left };
    };
    for (const tap of fake.log.taps) tap.port.onmessage({ data: chunk() });
    assert.ok(wide.rows.length > 0 && narrow.rows.length > 0);
    assert.equal(wide.rows[0].bands.length, 16);
    assert.equal(narrow.rows[0].bands.length, 8);
    assert.equal(wide.rows[0].level, narrow.rows[0].level, "the same level");
    // It plays until the last holder lets go, and no longer.
    wide.release("a");
    assert.equal(fake.log.audios[0].paused, false, "still held by the other band count");
    narrow.release("b");
    assert.equal(fake.log.audios[0].paused, false, "a feed's other widget still holds it");
    narrow.release("c");
    assert.equal(fake.log.audios[0].paused, true, "the last to leave pauses it");
    // Back again: the same element, played from where it was.
    narrow.acquire("c");
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(fake.log.audios.length, 1);
    assert.equal(fake.log.audios[0].paused, false);
    assert.equal(fake.log.sources, 1);
    narrow.release("c");
    // Another way of writing the file is the same file; another file is not.
    const other = feedFor("file:./song-346.mp3", { bands: 4, context: fake.ctx });
    const different = feedFor("file:other-346.mp3", { bands: 16, context: fake.ctx });
    other.acquire("d");
    different.acquire("e");
    await new Promise((r) => setTimeout(r, 10));
    assert.equal(other.element, wide.element);
    assert.notEqual(different.element, wide.element);
    assert.equal(fake.log.audios.length, 2);
    other.release("d");
    different.release("e");
  } finally {
    delete globalThis.Audio;
    delete globalThis.AudioWorkletNode;
    delete globalThis.document;
  }
});
