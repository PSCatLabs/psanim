// The video export's pieces in Node (#7): the sound mix ported from
// `psanim render` (crates/psanim-cli/src/mix.rs, whose tests these follow),
// the BT.709 conversion, and the MP4 and WebM muxers' structure. The
// encoders themselves are the browser's: scripts/browser_smoke.mjs exports
// a movie in a real one and reads the file back with ffprobe.
//   node --test web/test/*.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { place, panGains, sin2pi, soundBlocks, effect, exportVideo, loadSoundtrack, toI420, RATE } from "../export.js";
import { muxMp4, muxWebm } from "../mux.js";
import * as whole from "./whole-mix.mjs";

const CEILING = Math.fround(0.8912509381337456);

/** The whole of the film's sound, gathered from its blocks. */
function sound(seconds, options) {
  const parts = Array.from(soundBlocks(seconds, options), (b) => b.slice());
  const out = new Float32Array(parts.reduce((k, b) => k + b.length, 0));
  let at = 0;
  for (const b of parts) {
    out.set(b, at);
    at += b.length;
  }
  return out;
}

test("a sound is never before its frame and at most a frame after (mix.rs place)", () => {
  const [fps, rate] = [30, 60];
  for (const k of [58, 59]) {
    const at = place(k / rate, 1, 0, fps, rate, false);
    assert.ok(at >= 1 && at < 1 + 1 / fps, `tick ${k}: ${at}`);
  }
  const a = place(58 / rate, 1, 0, fps, rate, false);
  const b = place(59 / rate, 1, 0, fps, rate, false);
  assert.ok(Math.abs(b - a - 1 / rate) < 1e-12);
  assert.ok(Math.abs(place(29 / 30, 1, 0, 30, 30, false) - 1) < 1e-12);
  assert.ok(Math.abs(place(29 / 30, 1, 0, 60, 30, false) - 1) < 1e-12);
  assert.ok(Math.abs(place(1, 1, 0, 30, 30, true) - 1) < 1e-12);
  assert.ok(Math.abs(place(58 / rate, 1, 0.5, fps, rate, false) - (a - 0.5)) < 1e-12);
  assert.equal(place(0, 0, 0, fps, rate, false), 1 / fps);
  assert.equal(place(0.4, 0.5, 0.5, fps, rate, false), 0);
});

test("the pan is equal power, from the voices' own sine", () => {
  for (let x = -2; x <= 2; x += 0.01) assert.ok(Math.abs(sin2pi(x) - Math.sin(2 * Math.PI * x)) < 1e-13, `x ${x}`);
  const [l, r] = panGains(0);
  assert.ok(Math.abs(l - Math.SQRT1_2) < 1e-15 && Math.abs(r - Math.SQRT1_2) < 1e-15);
  assert.deepEqual(panGains(-1), [1, 0]);
  const [l1, r1] = panGains(1);
  assert.ok(Math.abs(l1) < 1e-15 && r1 === 1);
});

test("the mix places, pans and cuts (mix.rs the_mix_places_pans_and_cuts)", () => {
  // Stand-in voices at /Gain 1: a click of 0.01 s and a tone of 0.4 s.
  const voices = {
    click: Float32Array.from({ length: 480 }, (_, i) => Math.fround(Math.sin(i / 3) * 0.9)),
    tone: Float32Array.from({ length: 19200 }, (_, i) => Math.fround(Math.sin(i / 10) * 0.8)),
  };
  const asked = [];
  const out = sound(0.5, {
    placed: [
      { at: 0.25, name: "click", opts: { Pan: -1, Gain: 0.4 } },
      { at: 0.25, name: "tone", opts: { Gain: 0.4 } },
    ],
    samples: (name, opts) => { asked.push([name, opts]); return voices[name]; },
  });
  assert.equal(out.length, 2 * 24000);
  assert.ok(out.subarray(0, 2 * 12000).every((v) => v === 0), "silence before 0.25 s");
  const c = Math.SQRT1_2;
  const i = 12000 + 5;
  const wantR = Math.fround(voices.tone[5] * c * 0.4);
  assert.ok(Math.abs(out[2 * i + 1] - wantR) < 1e-6);
  assert.ok(Math.abs(out[2 * i] - (voices.click[5] * 0.4 + wantR)) < 1e-6);
  // The tone runs past the end: faded to nothing by the last sample.
  assert.ok(Math.abs(out[2 * 23999]) < 1e-3 && Math.abs(out[2 * 23999 + 1]) < 1e-3);
  assert.ok(out.every((v) => Math.abs(v) <= CEILING));
  // A sound at or past the end is not made.
  const none = sound(0.5, { placed: [{ at: 0.5, name: "tone", opts: {} }], samples: () => assert.fail("made") });
  assert.ok(none.every((v) => v === 0));
});

test("the limiter never lets a sample past the ceiling, and leaves a quiet mix alone", () => {
  let seed = 7;
  const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648) * 2 - 1;
  const loud = sound(1, { placed: [], soundtrack: [Float32Array.from({ length: RATE }, (_, i) => rnd() * (i > RATE / 2 ? 3 : 0.5))] });
  assert.equal(loud.length, 2 * RATE);
  assert.ok(loud.every((v) => Math.abs(v) <= CEILING), "past the ceiling");
  const quiet = Float32Array.from({ length: 4800 }, () => rnd() * 0.5);
  const same = sound(0.1, { placed: [], soundtrack: [quiet] });
  assert.deepEqual(same.filter((_, i) => i % 2 === 0), quiet);
});

/** Whether two tracks are the same to the bit, or where they part. */
function sameBits(a, b, what) {
  assert.equal(a.length, b.length, what);
  const [x, y] = [a, b].map((t) => new Uint32Array(t.buffer, t.byteOffset, t.length));
  assert.equal(x.findIndex((v, i) => v !== y[i]), -1, `${what}: the first sample that differs`);
}

test("the sound made in blocks is the one made whole, to the bit (#803)", () => {
  let seed = 803;
  const rnd = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
  const noise = (n, level) => Float32Array.from({ length: n }, () => (rnd() - 0.5) * level);
  const voices = { tick: noise(300, 1.6), thud: noise(9000, 1.6), hum: noise(30000, 0.6), none: noise(0, 1) };
  const samples = (name) => voices[name];
  // In no order of time, ten to a moment and anywhere, some past the end.
  const placed = Array.from({ length: 60 }, (_, k) => ({
    at: k % 2 ? rnd() * 1.3 : (k % 3) * 0.25, name: Object.keys(voices)[k % 4],
    opts: k % 5 ? { Gain: rnd(), Pan: rnd() * 2 - 1 } : undefined,
  }));
  const byTime = placed.toSorted((a, b) => a.at - b.at);
  const [n, long] = [57600, 70000];
  assert.notDeepEqual(whole.mix(byTime, n / RATE, samples), whole.mix(placed, n / RATE, samples), "the order matters");
  const peaks = noise(n, 1);   // over the ceiling here and there, the first and last too
  for (const i of [0, 1, 239, 240, 241, 242, 5000, 5100, 5239, 5240, 30000, n - 1]) peaks[i] = 1 + rnd() * 3;
  peaks[40000] = NaN;
  const quietStart = noise(long, 1).map((v, i) => (i > 30000 ? v * 3 : v));
  const songs = [null, [noise(long, 1), noise(long, 3)], [noise(20000, 1)], [new Float32Array(0)], [peaks], [quietStart]];
  for (const [k, song] of songs.entries()) {
    for (const frames of [n, 5241, 481, 240, 1, 0]) {
      const seconds = frames / RATE;
      for (const block of [1 << 18, 4096, 241, 240, 7]) {
        const what = `song ${k}, ${frames} frames by ${block}`;
        const bed = () => song && whole.bed(song, seconds);
        const o = { soundtrack: song, samples, block };
        if (song) sameBits(sound(seconds, o), bed(), `${what}, alone`);
        sameBits(sound(seconds, { ...o, placed }), whole.mix(placed, seconds, samples, RATE, bed()), `${what}, mixed`);
        if (song) sameBits(sound(seconds, { ...o, placed: [] }), whole.mix([], seconds, samples, RATE, bed()), `${what}, limited`);
      }
    }
  }
});

test("frames are converted to BT.709 limited range, flattened and padded to even", () => {
  // 3 by 1: white, black, and a transparent pixel over the /Background.
  const rgba = Uint8ClampedArray.from([255, 255, 255, 255, 0, 0, 0, 255, 9, 9, 9, 0]);
  const out = toI420(rgba, 3, 1, 4, 2, [51, 102, 204]);
  const [W, H] = [4, 2];
  assert.equal(out.length, (W * H * 3) / 2);
  assert.equal(out[0], 235, "white is Y 235");
  assert.equal(out[1], 16, "black is Y 16");
  assert.equal(out[2], 101, "the matte (51, 102, 204) is Y 101 by BT.709");
  assert.equal(out[3], 16, "the padding column is black");
  for (let x = 0; x < 4; x++) assert.equal(out[4 + x], 16, "the padding row is black");
  const flat = toI420(new Uint8ClampedArray(4 * 4).fill(255).map((v, i) => [51, 102, 204, 255][i % 4]), 2, 2, 2, 2, [0, 0, 0]);
  assert.deepEqual([...flat], [101, 101, 101, 101, 178, 101], "Y 101, Cb 178, Cr 101 for (51, 102, 204)");
});

/** The boxes of an MP4 (or a box's body), by type: { type, start, size, body }. */
function boxes(b, from = 0, to = b.length) {
  const out = [];
  const view = new DataView(b.buffer, b.byteOffset, b.byteLength);
  for (let at = from; at < to;) {
    const size = view.getUint32(at);
    const type = String.fromCharCode(...b.subarray(at + 4, at + 8));
    out.push({ type, start: at, size, body: [at + 8, at + size] });
    at += size;
  }
  return out;
}
function find(b, path, from = 0, to = b.length) {
  const [first, ...rest] = path;
  const box = boxes(b, from, to).find((x) => x.type === first);
  if (!box || !rest.length) return box;
  // Sample entries and full boxes have a head before their children.
  const skip = { stsd: 8, dref: 8, avc1: 78, mp4a: 28 }[first] ?? 0;
  return find(b, rest, box.body[0] + skip, box.body[1]);
}

test("an MP4 has moov before mdat, its samples where stco says, BT.709 tags and the AAC edit", () => {
  const frames = [0, 1, 2].map((k) => ({ data: new Uint8Array([k + 1, k + 1, k + 1]), pts: k * 1000, duration: 1000, key: k === 0 }));
  const audioFrames = [0, 1, 2, 3].map((k) => ({ data: new Uint8Array([0xa0 + k]), pts: k * 1024, duration: 1024 }));
  const mp4 = muxMp4({
    video: { codec: "avc1.64001e", width: 162, height: 92, timescale: 30000, description: new Uint8Array([1, 0x64, 0, 0x1e]), frames },
    audio: { codec: "mp4a.40.2", rate: 48000, channels: 2, description: new Uint8Array([0x11, 0x90]), delay: 2112, samples: 1920, frames: audioFrames },
  });
  assert.deepEqual(boxes(mp4).map((x) => x.type), ["ftyp", "moov", "mdat"]);
  const view = new DataView(mp4.buffer);
  const traks = boxes(mp4, ...find(mp4, ["moov"]).body).filter((x) => x.type === "trak");
  assert.equal(traks.length, 2);
  const [v, a] = traks;
  const stco = find(mp4, ["mdia", "minf", "stbl", "stco"], ...v.body);
  const offset = view.getUint32(stco.body[0] + 8);
  assert.deepEqual([...mp4.subarray(offset, offset + 9)], [1, 1, 1, 2, 2, 2, 3, 3, 3], "the video samples at its chunk offset");
  const aOffset = view.getUint32(find(mp4, ["mdia", "minf", "stbl", "stco"], ...a.body).body[0] + 8);
  assert.deepEqual([...mp4.subarray(aOffset, aOffset + 4)], [0xa0, 0xa1, 0xa2, 0xa3]);
  const colr = find(mp4, ["mdia", "minf", "stbl", "stsd", "avc1", "colr"], ...v.body);
  assert.deepEqual([...mp4.subarray(colr.body[0], colr.body[1])], [...new TextEncoder().encode("nclx"), 0, 1, 0, 1, 0, 1, 0]);
  const stss = find(mp4, ["mdia", "minf", "stbl", "stss"], ...v.body);
  assert.equal(view.getUint32(stss.body[0] + 4), 1, "one sync sample");
  assert.equal(find(mp4, ["edts"], ...v.body), undefined, "the video needs no edit");
  // The audio's edit skips the priming and ends with the sound: 1920 samples is 40 ms.
  const elst = find(mp4, ["edts", "elst"], ...a.body);
  assert.equal(view.getUint32(elst.body[0] + 8), 40, "segment duration (ms)");
  assert.equal(view.getUint32(elst.body[0] + 12), 2112, "media time: the priming");
  const mdhd = find(mp4, ["mdia", "mdhd"], ...v.body);
  assert.equal(view.getUint32(mdhd.body[0] + 12), 30000, "video timescale");
  assert.equal(view.getUint32(mdhd.body[0] + 16), 3000, "video duration: three frames");
});

test("an MP4 with B-frames gets ctts and an edit to its first picture", () => {
  // Decode order I P B: presentation 0, 2, 1.
  const frames = [0, 2, 1].map((k) => ({ data: new Uint8Array([k]), pts: k * 1000, duration: 1000, key: k === 0 }));
  const mp4 = muxMp4({ video: { codec: "avc1.64001e", width: 16, height: 16, timescale: 30000, description: new Uint8Array([1]), frames } });
  const trak = boxes(mp4, ...find(mp4, ["moov"]).body).find((x) => x.type === "trak");
  const view = new DataView(mp4.buffer);
  const ctts = find(mp4, ["mdia", "minf", "stbl", "ctts"], ...trak.body);
  assert.ok(ctts, "ctts");
  const elst = find(mp4, ["edts", "elst"], ...trak.body);
  assert.equal(view.getUint32(elst.body[0] + 12), 1000, "starts at the first picture's media time");
  assert.equal(view.getUint32(elst.body[0] + 8), 100, "lasts three frames (ms)");
});

/** The EBML elements of `b` from `from` to `to`: { id, start, body }. */
function ebml(b, from = 0, to = b.length) {
  const out = [];
  const vint = (at, keepMarker) => {
    let len = 1;
    while (len <= 8 && !(b[at] & (0x80 >> (len - 1)))) len++;
    let v = keepMarker ? b[at] : b[at] & (0xff >> len);
    for (let i = 1; i < len; i++) v = v * 256 + b[at + i];
    return [v, len];
  };
  for (let at = from; at < to;) {
    const [id, il] = vint(at, true);
    const [size, sl] = vint(at + il, false);
    out.push({ id, body: [at + il + sl, at + il + sl + size] });
    at += il + sl + size;
  }
  return out;
}

test("a WebM has its header, tracks, Colour, Opus's delay, every block and Cues", () => {
  const frames = [0, 1, 2, 3].map((k) => ({ data: new Uint8Array([k]), pts: k * 1000, duration: 1000, key: k % 2 === 0 }));
  const opusHead = new Uint8Array([79, 112, 117, 115, 72, 101, 97, 100, 1, 2, 56, 1, 128, 187, 0, 0, 0, 0, 0]);
  const audioFrames = [0, 1, 2, 3, 4, 5, 6].map((k) => ({ data: new Uint8Array([0xf0 | k]), pts: k * 960, duration: 960 }));
  const webm = muxWebm({
    video: { codec: "vp09.00.10.08", width: 162, height: 92, timescale: 30000, frames, duration_ms: 133.333 },
    audio: { codec: "opus", rate: 48000, channels: 2, description: opusHead, delay: 312, frames: audioFrames },
  });
  const top = ebml(webm);
  assert.deepEqual(top.map((e) => e.id.toString(16)), ["1a45dfa3", "18538067"]);
  const seg = ebml(webm, ...top[1].body);
  const ids = seg.map((e) => e.id.toString(16));
  assert.deepEqual(ids.filter((id) => id !== "1f43b675"), ["114d9b74", "1549a966", "1654ae6b", "1c53bb6b"]);
  const clusters = seg.filter((e) => e.id === 0x1f43b675);
  assert.equal(clusters.length, 2, "a cluster at each key frame");
  let blocks = 0;
  for (const c of clusters) blocks += ebml(webm, ...c.body).filter((e) => e.id === 0xa3).length;
  assert.equal(blocks, 4 + 7, "every frame and every audio packet");
  const tracks = ebml(webm, ...seg.find((e) => e.id === 0x1654ae6b).body);
  const video = ebml(webm, ...tracks[0].body);
  const colour = ebml(webm, ...ebml(webm, ...video.find((e) => e.id === 0xe0).body).find((e) => e.id === 0x55b0).body);
  assert.deepEqual(colour.map((e) => [e.id.toString(16), webm[e.body[0]]]),
    [["55b1", 1], ["55b9", 1], ["55ba", 1], ["55bb", 1]], "BT.709, broadcast range");
  const audio = ebml(webm, ...tracks[1].body);
  const delay = audio.find((e) => e.id === 0x56aa);
  let ns = 0;
  for (let i = delay.body[0]; i < delay.body[1]; i++) ns = ns * 256 + webm[i];
  assert.equal(ns, 6500000, "CodecDelay: 312 samples is 6.5 ms");
  // The SeekHead's Cues position finds the Cues.
  const segStart = top[1].body[0];
  const seeks = ebml(webm, ...seg[0].body).map((s) => ebml(webm, ...s.body));
  const cueSeek = seeks.find(([id]) => webm[id.body[0]] === 0x1c);
  const view = new DataView(webm.buffer);
  const pos = Number(view.getBigUint64(cueSeek[1].body[0]));
  assert.equal(webm[segStart + pos], 0x1c, "the SeekHead points at the Cues element");
});

test("a long film's tables are built without running out of a call's arguments", () => {
  // An hour at 60 frames a second, each frame a byte.
  const n = 216000;
  const data = new Uint8Array([0]);
  const frames = Array.from({ length: n }, (_, k) => ({ data, pts: k * 1000, duration: 1000, key: k % 120 === 0 }));
  const mp4 = muxMp4({ video: { codec: "avc1.640032", width: 16, height: 16, timescale: 60000, description: new Uint8Array([1]), frames } });
  assert.ok(mp4.length > 4 * n, "stsz holds every frame");
  const webm = muxWebm({ video: { codec: "vp09.00.10.08", width: 16, height: 16, timescale: 60000, frames } });
  assert.ok(webm.length > 4 * n);
});

// exportFormats' order (#696): the formats whose sound the browser can
// encode first, so exportVideo's default carries it where one can. The
// encoders are stubs: `video` and `audio` list the codecs each accepts.
async function formatsWith({ video, audio }) {
  const { VideoEncoder, AudioEncoder, AudioData, AudioDecoder } = fakeCodecs().globals;
  const taking = (Encoder, codecs) => codecs && class extends Encoder {
    static async isConfigSupported(config) {
      return { supported: codecs.some((c) => config.codec.startsWith(c)), config };
    }
  };
  const { exportFormats } = await import("../export.js");
  return withGlobals({ VideoEncoder: taking(VideoEncoder, video), AudioEncoder: taking(AudioEncoder, audio), AudioData, AudioDecoder }, exportFormats);
}

test("exportFormats lists the formats that carry the sound first (#696)", async () => {
  const both = ["avc1", "vp09"];
  // Both carry their sound (macOS Chromium, WebKit): mp4 first, as before.
  assert.deepEqual(await formatsWith({ video: both, audio: ["mp4a", "opus"] }), ["mp4", "webm"]);
  // No AAC encoder (Linux Chromium): webm, with its Opus, first.
  assert.deepEqual(await formatsWith({ video: both, audio: ["opus"] }), ["webm", "mp4"]);
  // Only AAC: mp4 first.
  assert.deepEqual(await formatsWith({ video: both, audio: ["mp4a"] }), ["mp4", "webm"]);
  // No AudioEncoder, or one that takes neither: neither carries it, so the order stays.
  assert.deepEqual(await formatsWith({ video: both }), ["mp4", "webm"]);
  assert.deepEqual(await formatsWith({ video: both, audio: [] }), ["mp4", "webm"]);
  // A format whose video the browser cannot encode is not offered, sound or not.
  assert.deepEqual(await formatsWith({ video: ["vp09"], audio: ["mp4a", "opus"] }), ["webm"]);
  assert.deepEqual(await formatsWith({ video: ["avc1"], audio: ["opus"] }), ["mp4"]);
  // No WebCodecs: nothing.
  assert.deepEqual(await formatsWith({ audio: ["mp4a", "opus"] }), []);
});

/** WebCodecs stand-ins whose AAC encoder puts `priming` samples of silence
 * before the sound, and whose decoder gives back what was encoded; `tracks`
 * collects each AudioEncoder's samples (interleaved stereo). */
function fakeCodecs({ priming = 2112, decodes = true } = {}) {
  const tracks = [];
  class Encoder {
    constructor({ output }) { this.output = output; this.state = "configured"; this.encodeQueueSize = 0; }
    static async isConfigSupported() { return { supported: true }; }
    configure(c) { this.config = c; }
    close() { this.state = "closed"; }
    async flush() {}
  }
  const chunk = (data, o) => ({ byteLength: data.byteLength, copyTo: (d) => d.set(new Uint8Array(data.buffer, data.byteOffset, data.byteLength)), data, ...o });
  return {
    tracks,
    globals: {
      VideoEncoder: class extends Encoder {
        encode(f, { keyFrame }) {
          this.output(chunk(new Uint8Array([1, 2, 3]), { timestamp: f.timestamp, type: keyFrame ? "key" : "delta" }), { decoderConfig: { description: new Uint8Array([1]) } });
        }
      },
      VideoFrame: class { constructor(_, o) { Object.assign(this, o); } close() {} },
      AudioEncoder: class extends Encoder {
        configure(c) { super.configure(c); this.parts = []; tracks.push(this.parts); }
        encode(d) {
          this.parts.push(...d.data);
          this.output(chunk(d.data, { timestamp: d.timestamp, duration: d.duration ?? 0 }), { decoderConfig: { description: new Uint8Array(19) } });
        }
      },
      AudioData: class { constructor(o) { Object.assign(this, o, { data: o.data.slice() }); } close() {} },
      AudioDecoder: decodes ? class {
        constructor({ output }) { this.output = output; }
        configure() {}
        decode(c) {
          const f = new Float32Array(priming + c.data.length / 2);
          for (let i = 0; i < c.data.length / 2; i++) f[priming + i] = c.data[2 * i];
          this.output({ numberOfFrames: f.length, copyTo: (d) => d.set(f), close() {} });
        }
        async flush() {}
        close() {}
      } : undefined,
    },
  };
}

/** Run `f` with `globals` in place, and the ones before put back after. */
async function withGlobals(globals, f) {
  const before = Object.keys(globals).map((k) => [k, Object.getOwnPropertyDescriptor(globalThis, k)]);
  for (const [k, value] of Object.entries(globals)) Object.defineProperty(globalThis, k, { value, configurable: true, writable: true });
  try { return await f(); } finally {
    for (const [k, d] of before) if (d) Object.defineProperty(globalThis, k, d); else delete globalThis[k];
  }
}

test("an MP4 counts as carrying its sound only where the AAC priming can be measured (#698)", async () => {
  for (const [decodes, want] of [[true, ["mp4", "webm"]], [false, ["webm", "mp4"]]]) {
    // A fresh module each time: the priming is measured once a page.
    const { exportFormats } = await import(`../export.js?decodes=${decodes}`);
    assert.deepEqual(await withGlobals(fakeCodecs({ decodes }).globals, exportFormats), want, `decoder: ${decodes}`);
  }
});

test("the soundtrack is lined up as `render --audio`: from 0, silence after it, or cut with a 50 ms fade (#722)", () => {
  const ones = (n, v = 1) => new Float32Array(n).fill(v);
  const bed = (soundtrack, seconds) => sound(seconds, { soundtrack });
  // Shorter: as it is, then silence; a mono file on both sides at its own level.
  const short = bed([ones(1000, 0.5)], 0.1);
  assert.equal(short.length, 9600);
  assert.ok(short.subarray(0, 2000).every((v) => v === 0.5));
  assert.ok(short.subarray(2000).every((v) => v === 0));
  // As long as the film: no fade.
  assert.ok(bed([ones(4800)], 0.1).every((v) => v === 1));
  // Longer: a straight line down over the last 50 ms, each side its own.
  const long = bed([ones(96000), ones(96000, -0.5)], 1);
  assert.equal(long.length, 96000);
  const at = (i) => [long[2 * i], long[2 * i + 1]];
  assert.deepEqual(at(48000 - 2400), [1, -0.5]);
  assert.deepEqual(at(48000 - 1200), [0.5, -0.25]);
  assert.ok(Math.abs(at(47999)[0] - 1 / 2400) < 1e-6);
  // A film shorter than two fades: the fade is half of it.
  const brief = bed([ones(4800)], 0.05);
  assert.equal(brief[2 * 1200], 1);
  assert.equal(brief[2 * 1800], 0.5);
});

test("a sound map's file plays as `render --sounds` has it: mono, its first 10 s, at its gain (mix.rs set_file)", () => {
  const e = effect([new Float32Array([1, 0, 1]), new Float32Array([0, 0, 1])], 0.5);
  assert.deepEqual([...e], [0.25, 0, 0.5]);
  const long = effect([new Float32Array(1100).fill(1)], 1, 100);   // 11 s at 100 Hz
  assert.equal(long.length, 1000);
  assert.equal(long[994], 1);
  assert.ok(Math.abs(long[999] - 0.2) < 1e-6);
});

/** An engine that draws grey and gives /tick a tenth of a second of 1s. */
function fakeEngine(meta = {}) {
  return {
    opens: [],
    frames: 0,
    open(source, o) {
      this.opens.push({ source, ...o });
      return { pixel_width: 2, pixel_height: 2, fps: 10, frames: 10, duration: 1, mode: "pure", tick_rate: 10, cues: [], ...meta };
    },
    takePrinted() { return ""; },
    render() { this.frames++; return { width: 2, height: 2, data: new Uint8ClampedArray(16).fill(255) }; },
    takeSounds() { return []; },
    voiceNames: () => ["tick"],
    voice(name) {
      if (name !== "tick") throw new Error(`nothing is called /${name}`);
      return new Float32Array(4800).fill(1);
    },
  };
}

test("exportVideo muxes the soundtrack, opens with the signals, and mixes the cues over it (#722)", async () => {
  const codecs = fakeCodecs();
  const song = [new Float32Array(24000).fill(0.25)];   // half the film
  const run = (engine, o) => withGlobals(codecs.globals, () => exportVideo(engine, "% m", { format: "webm", ...o }));
  const level = (track, t) => track[2 * Math.round(t * RATE)];

  // The soundtrack alone, in a movie that makes no sound.
  const engine = fakeEngine();
  let r = await run(engine, { soundtrack: song, signals: "t,a\n0,1\n" });
  assert.equal(engine.opens[0].signals, "t,a\n0,1\n");
  assert.equal(r.audio, "opus");
  assert.equal(r.sounds, 0, "the soundtrack is not one of the movie's sounds");
  let track = codecs.tracks.at(-1);
  assert.equal(track.length, 2 * RATE, "as long as the film");
  assert.equal(level(track, 0), 0.25);
  assert.equal(level(track, 0.49), 0.25);
  assert.equal(level(track, 0.51), 0);
  // It is not limited alone, as `render --audio` copies it through.
  await run(fakeEngine(), { soundtrack: [new Float32Array(48000).fill(1)] });
  assert.equal(level(codecs.tracks.at(-1), 0.5), 1);

  // A voice and a map's file over it; the file takes its name from the voice.
  const cues = [{ t: 0.2, name: "tick", opts: { Gain: 0.5, Pan: -1 } }, { t: 0.7, name: "boop", opts: { Pan: -1 } }];
  const boop = new Float32Array(480).fill(0.125);
  r = await run(fakeEngine({ cues }), { soundtrack: song, sounds: { boop } });
  track = codecs.tracks.at(-1);
  assert.equal(r.sounds, 2);
  assert.ok(Math.abs(level(track, 0.25) - 0.75) < 1e-6, `${level(track, 0.25)}`);
  assert.ok(Math.abs(level(track, 0.705) - 0.125) < 1e-6);

  // Without the movie's sounds the soundtrack stays (`render --no-sounds`).
  r = await run(fakeEngine({ cues }), { soundtrack: song, sound: false, sounds: { boop: new Error("unread") } });
  assert.equal(r.audio, "opus");
  assert.equal(level(codecs.tracks.at(-1), 0.25), 0.25);
  // An MP4's AAC has a frame of silence before the track (WebKit's encoder
  // gives back silence for the first it is fed), skipped with the priming,
  r = await run(fakeEngine(), { format: "mp4", soundtrack: song });
  assert.equal(r.audio, "mp4a.40.2");
  track = codecs.tracks.at(-1);
  // ... and four after it, for an encoder that keeps its last frames back.
  assert.equal(track.length, 2 * (1024 + RATE + 4096));
  assert.deepEqual([track[2 * 1023], track[2 * 1024]], [0, 0.25]);
  const mp4 = Buffer.from(await r.blob.arrayBuffer());
  const elst = mp4.lastIndexOf("elst");   // the sound track's: version, count, length, media time
  assert.equal(mp4.readInt32BE(elst + 16), 2112 + 1024);
  // Neither: no sound at all.
  assert.equal((await run(fakeEngine({ cues }), { sound: false })).audio, null);

  // A cue's file that could not be read stops it before the first frame; one no cue names does not.
  const broken = fakeEngine({ cues });
  await assert.rejects(run(broken, { sounds: { boop: new Error("cannot fetch the sound file") } }), /cannot fetch the sound file/);
  assert.equal(broken.frames, 0);
  await run(fakeEngine({ cues: [cues[0]] }), { sounds: { boop: new Error("cannot fetch the sound file") } });
});

/** An AudioEncoder that takes a piece every `ms` and gives its packet then:
 * `seen` has each AudioData's time and length, and the longest its queue
 * was. After `failAt` pieces it fails. `dequeue: false`: it never says so.
 * `keepsUp`: its queue is always empty. */
function slowAudioEncoder({ ms = 0, failAt = Infinity, dequeue = true, keepsUp = false, onPiece } = {}) {
  const seen = { pieces: [], most: 0, closed: 0 };
  const Encoder = class {
    constructor({ output, error }) { Object.assign(this, { output, error, state: "configured", encodeQueueSize: 0, done: 0, idle: Promise.resolve() }); }
    static async isConfigSupported() { return { supported: true }; }
    configure() {}
    encode(d) {
      if (this.state === "closed") throw new Error("InvalidStateError");
      seen.pieces.push([d.timestamp, d.data.length]);
      if (!keepsUp) this.encodeQueueSize++;
      seen.most = Math.max(seen.most, this.encodeQueueSize);
      onPiece?.(seen.pieces.length);
      const { timestamp } = d;
      this.idle = this.idle.then(() => new Promise((r) => setTimeout(r, ms))).then(() => {
        if (this.state === "closed") return;
        if (!keepsUp) this.encodeQueueSize--;
        if (++this.done === failAt) {
          this.state = "closed";
          this.error(new Error("the encoder broke"));
          return;
        }
        this.output({ byteLength: 1, copyTo() {}, timestamp, duration: 0 }, {});
        if (dequeue) this.ondequeue?.();
      });
    }
    async flush() { await this.idle; }
    close() { this.state = "closed"; seen.closed++; }
  };
  return { seen, Encoder };
}

test("the audio encoder is fed as it takes the sound, and a stop or its failure ends the wait (#803)", async () => {
  const seconds = 12;   // over two blocks
  const run = (o, options = {}) => {
    const { seen, Encoder } = slowAudioEncoder(o);
    const engine = fakeEngine({ frames: 12, fps: 1, duration: seconds, cues: [{ t: 0, name: "tick", opts: {} }, { t: 11.95, name: "tick", opts: {} }] });
    return withGlobals({ ...fakeCodecs().globals, AudioEncoder: Encoder },
      () => exportVideo(engine, "% m", { format: "webm", ...options }).then((r) => ({ r, seen }), (e) => ({ e, seen })));
  };
  const want = Array.from({ length: 120 }, (_, k) => [k * 100000, 9600]);
  for (const o of [{}, { dequeue: false }]) {
    const { r, e, seen } = await run(o);
    assert.equal(e, undefined);
    assert.equal(r.audio, "opus");
    assert.deepEqual(seen.pieces, want, "a tenth of a second at a time, as before");
    assert.ok(seen.most > 1 && seen.most <= 9, `${seen.most} waited`);
    assert.equal(seen.closed, 1);
  }
  // Stopped while the encoder is busy: no more pieces, and it is closed.
  const stop = new AbortController();
  let { e, seen } = await run({ ms: 5, onPiece: (k) => { if (k === 20) setTimeout(() => stop.abort(), 0); } }, { signal: stop.signal });
  assert.equal(e?.name, "AbortError");
  assert.ok(seen.pieces.length < 30, `${seen.pieces.length} pieces`);
  assert.equal(seen.closed, 1);
  // An encoder that keeps up is never waited for: the stop is heard after
  // the first block, 54 pieces and a part.
  const soon = new AbortController();
  ({ e, seen } = await run({ keepsUp: true, onPiece: (k) => { if (k === 1) setTimeout(() => soon.abort(), 0); } }, { signal: soon.signal }));
  assert.equal(e?.name, "AbortError");
  assert.equal(seen.most, 0);
  assert.equal(seen.pieces.length, 54);
  // Its own failure is the export's.
  ({ e, seen } = await run({ failAt: 15 }));
  assert.equal(e?.message, "the encoder broke");
  assert.ok(seen.pieces.length < 30, `${seen.pieces.length} pieces`);
});

test("a soundtrack that cannot be fetched or decoded says why (#722)", async () => {
  const context = class { async decodeAudioData() { throw new Error("Unable to decode audio data"); } };
  const load = (fetch, url = "https://here.test/song.ogg") => withGlobals(
    { fetch, OfflineAudioContext: context, document: { baseURI: "https://here.test/page" } }, () => loadSoundtrack(url));
  await assert.rejects(load(async () => ({ ok: false, status: 404 })), /cannot fetch the soundtrack https:\/\/here\.test\/song\.ogg: 404$/);
  const refused = async () => { throw new TypeError("Failed to fetch"); };
  await assert.rejects(load(refused), (e) => /Failed to fetch$/.test(e.message));
  await assert.rejects(load(refused, "https://there.test/song.ogg"), /another origin, whose server must allow .* CORS/);
  const bytes = async () => ({ ok: true, arrayBuffer: async () => new ArrayBuffer(4) });
  await assert.rejects(load(bytes), /cannot decode the soundtrack .*Unable to decode/);
  // 7.1: Web Audio would drop its centre and surrounds without a word.
  context.prototype.decodeAudioData = async () => ({ numberOfChannels: 8 });
  await assert.rejects(load(bytes), /has 8 channels, which the browser cannot mix down/);
});

test("a cue nothing is called stops the export before the first frame, a step's sound at its frame (#729)", async () => {
  await withGlobals(fakeCodecs().globals, async () => {
    const run = (engine, options = {}) => {
      let done = 0;
      return exportVideo(engine, "%!PS", { format: "webm", onProgress: () => { done++; }, ...options })
        .then(() => ["saved", done], (e) => [e.message, done]);
    };
    const cues = [{ t: 0, name: "tick", opts: {} }, { t: 0.5, name: "boop", opts: {} }];
    let [said, frames] = await run(fakeEngine({ cues }));
    assert.match(said, /^nothing is called \/boop: no sounds map was given, and the built-in voices are \/tick$/);
    assert.equal(frames, 0);
    [said, frames] = await run(fakeEngine({ cues }), { sounds: { bop: new Float32Array(9) } });
    assert.match(said, /nothing is called \/boop: the sounds map names \/bop,/);
    assert.equal(frames, 0);
    assert.equal((await run(fakeEngine({ cues }), { sounds: { boop: new Float32Array(9) } }))[0], "saved");
    assert.equal((await run(fakeEngine({ cues }), { sound: false }))[0], "saved", "not played, not asked");
    // One after the end is not heard, and its name still checked, as in
    // `render`; a file for it that could not be read is no error (#819).
    const late = [{ t: 0, name: "tick", opts: {} }, { t: 1e6, name: "boop", opts: {} }];
    [said, frames] = await run(fakeEngine({ cues: late }));
    assert.match(said, /^nothing is called \/boop/);
    assert.equal(frames, 0);
    assert.equal((await run(fakeEngine({ cues: late }), { sounds: { boop: new Error("cannot be read") } }))[0], "saved");
    // A step's sounds are known only as it runs.
    const engine = fakeEngine({ cues: [] });
    let k = 0;
    engine.takeSounds = () => (k++ === 3 ? [{ t: 0.1, name: "boop", opts: {} }] : []);
    [said, frames] = await run(engine);
    assert.match(said, /nothing is called \/boop/);
    assert.equal(frames, 3);
  });
});

/** The first frame of a 44.1 kHz mono MP3 (128 kb/s: 417 bytes) with LAME's
 * tag: `count` frames, `delay` samples before the sound, `padding` after. */
function mp3(count, delay, padding, { name = "Info", encoder = "LAME3.100" } = {}) {
  const b = new Uint8Array(417 + 40);
  b.set([0xff, 0xfb, 0x90, 0xc0]);
  const text = (at, s) => b.set([...s].map((c) => c.charCodeAt(0)), at);
  text(21, name);
  b[28] = 15;
  new DataView(b.buffer).setUint32(29, count);
  text(141, encoder);
  b.set([delay >> 4, ((delay & 15) << 4) | (padding >> 8), padding & 255], 162);
  b.fill(7, 417);
  return b;
}

test("an MP3's sound starts where its tag says, whatever the browser makes of the tag (#729)", async () => {
  const before = [globalThis.fetch, globalThis.OfflineAudioContext];
  /** The samples `file` gives in a browser that takes `early` of the
   * decoder's 529 off: a click at 3105 - early in the measuring MP3, and
   * otherwise a ramp. */
  const load = async (file, early) => {
    const decoded = [];
    globalThis.OfflineAudioContext = class {
      async decodeAudioData(bytes) {
        decoded.push(bytes.byteLength);
        const s = new Float32Array(20000).map((_, i) => i);
        if (bytes.byteLength === 480) s.fill(0)[3105 - early] = -0.24;
        return { length: s.length, numberOfChannels: 1, getChannelData: () => s };
      }
    };
    globalThis.fetch = async () => ({ ok: true, arrayBuffer: async () => file.buffer.slice(0) });
    const fresh = await import(`../export.js?early=${early}-${Math.random()}`);   // it measures once a page
    const [s] = await fresh.loadSoundtrack("song.mp3");
    return { first: s[0], length: s.length, decoded };
  };
  try {
    const file = mp3(10, 576, 1080);
    // WebKit: without the tag's frame, 576 samples at 44.1 kHz cut, and the padding.
    assert.deepEqual(await load(file, 529), { first: 627, length: Math.round((11520 - 1656) * 48 / 44.1), decoded: [480, 40] });
    assert.equal((await load(mp3(10, 1105, 0), 529)).first, Math.round(1105 * 48 / 44.1));
    // An ID3 tag before it (its length in 7-bit bytes) goes with the frame.
    const id3 = new Uint8Array(10 + 200 + file.length);
    id3.set([0x49, 0x44, 0x33, 3, 0, 0, 0, 0, 1, 72]);
    id3.set(file, 210);
    assert.equal((await load(id3, 529)).first, 627);
    // Chromium, and WebKit on Linux: the decoder's 529 are there, and go too.
    assert.deepEqual(await load(file, 0), { first: 1203, length: Math.round((11520 - 1656) * 48 / 44.1), decoded: [480, 40] });
    // A decoder that is like none of them is left alone.
    assert.deepEqual(await load(file, 300), { first: 0, length: 20000, decoded: [480, file.length] });
    // No tag, or one that does not say; a file cut short; no MP3: the browser's own.
    for (const other of [mp3(10, 576, 1080, { name: "none" }), mp3(10, 576, 1080, { encoder: "" }), mp3(10, 0, 0), mp3(1, 1000, 1000),
      file.slice(0, 100), new Uint8Array([0xff, 0xf1, 0x50, 0x80, 0, 0, 0]), new Uint8Array(3), new TextEncoder().encode("RIFF....WAVEfmt ")]) {
      assert.deepEqual(await load(other, 529), { first: 0, length: 20000, decoded: [other.length] });
    }
  } finally {
    [globalThis.fetch, globalThis.OfflineAudioContext] = before;
  }
});
