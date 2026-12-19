// The video export's pieces in Node (#7): the sound mix ported from
// `psanim render` (crates/psanim-cli/src/mix.rs, whose tests these follow),
// the BT.709 conversion, and the MP4 and WebM muxers' structure. The
// encoders themselves are the browser's: scripts/browser_smoke.mjs exports
// a movie in a real one and reads the file back with ffprobe.
//   node --test web/test/*.test.mjs
import test from "node:test";
import assert from "node:assert/strict";
import { place, panGains, sin2pi, mix, limit, toI420, RATE } from "../export.js";
import { muxMp4, muxWebm } from "../mux.js";

const CEILING = Math.fround(0.8912509381337456);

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
  const out = mix([
    { at: 0.25, name: "click", opts: { Pan: -1, Gain: 0.4 } },
    { at: 0.25, name: "tone", opts: { Gain: 0.4 } },
  ], 0.5, (name, opts) => { asked.push([name, opts]); return voices[name]; });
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
  const none = mix([{ at: 0.5, name: "tone", opts: {} }], 0.5, () => assert.fail("made"));
  assert.ok(none.every((v) => v === 0));
});

test("the limiter never lets a sample past the ceiling, and leaves a quiet mix alone", () => {
  let seed = 7;
  const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648) * 2 - 1;
  const loud = Float32Array.from({ length: 2 * RATE }, (_, i) => rnd() * (i > RATE ? 3 : 0.5));
  limit(loud);
  assert.ok(loud.every((v) => Math.abs(v) <= CEILING), "past the ceiling");
  const quiet = Float32Array.from({ length: 2 * 4800 }, () => rnd() * 0.5);
  const copy = quiet.slice();
  limit(quiet);
  assert.deepEqual(quiet, copy);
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
  const saved = { VideoEncoder: globalThis.VideoEncoder, AudioEncoder: globalThis.AudioEncoder };
  const stub = (codecs) => class {
    static async isConfigSupported(config) {
      return { supported: codecs.some((c) => config.codec.startsWith(c)), config };
    }
  };
  if (video) globalThis.VideoEncoder = stub(video);
  else delete globalThis.VideoEncoder;
  if (audio) globalThis.AudioEncoder = stub(audio);
  else delete globalThis.AudioEncoder;
  try {
    const { exportFormats } = await import("../export.js");
    return await exportFormats();
  } finally {
    for (const [k, v] of Object.entries(saved)) {
      if (v === undefined) delete globalThis[k];
      else globalThis[k] = v;
    }
  }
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
