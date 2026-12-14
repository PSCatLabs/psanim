// mux.js: put encoded video and audio (WebCodecs chunks) into an MP4 or a
// WebM file, in memory. Written for export.js (#7): the smallest muxer that
// does what it needs, so the page needs no library. Not a general muxer:
// one video track, at most one audio track, every chunk given at once.
//
//   muxMp4({ video, audio }) -> Uint8Array   H.264 (+ AAC), `moov` first
//   muxWebm({ video, audio }) -> Uint8Array  VP9 (+ Opus), with Cues
//
// `video`: { codec, width, height, timescale, description, frames }, each
// frame { data: Uint8Array, pts, duration, key } with `pts` and `duration`
// in `timescale` units. `audio` (or null): { codec, rate, channels,
// description, delay, samples, frames }, each frame { data, pts, duration }
// in samples at `rate`; `delay` is how many samples the encoder put before
// the sound (AAC's priming, Opus's pre-skip), which a player leaves out,
// and `samples` how long the sound is (an MP4's edit ends it there; the
// encoder's last frame runs on past it).
//
// The colour is tagged BT.709, limited range (primaries, transfer and
// matrix), what export.js converts the frames to: the `colr` box of an MP4
// and the `Colour` element of a WebM.

const enc = new TextEncoder();

/** Bytes, big-endian, from a list of [bits, value] and byte arrays. */
function bytes(...parts) {
  let n = 0;
  for (const p of parts) n += Array.isArray(p) ? p[0] / 8 : p.length;
  const out = new Uint8Array(n);
  const view = new DataView(out.buffer);
  let at = 0;
  for (const p of parts) {
    if (!Array.isArray(p)) {
      out.set(p, at);
      at += p.length;
      continue;
    }
    const [bits, v] = p;
    if (bits === 8) view.setUint8(at, v);
    else if (bits === 16) view.setUint16(at, v);
    else if (bits === 24) {
      view.setUint8(at, (v >>> 16) & 255);
      view.setUint16(at + 1, v & 0xffff);
    } else if (bits === 32) view.setUint32(at, v >>> 0);
    else if (bits === 64) view.setBigUint64(at, BigInt(v));
    else throw new Error(`mux: no field of ${bits} bits`);
    at += bits / 8;
  }
  return out;
}

function concat(list) {
  let n = 0;
  for (const b of list) n += b.length;
  const out = new Uint8Array(n);
  let at = 0;
  for (const b of list) {
    out.set(b, at);
    at += b.length;
  }
  return out;
}

const u8 = (v) => [8, v];
const u16 = (v) => [16, v];
const u24 = (v) => [24, v];
const u32 = (v) => [32, v];
const u64 = (v) => [64, v];

// ---- MP4 (ISO BMFF) ----

function box(type, ...parts) {
  const body = concat(parts.map((p) => (Array.isArray(p) ? bytes(p) : p)));
  return concat([bytes(u32(8 + body.length)), enc.encode(type), body]);
}

function fullBox(type, version, flags, ...parts) {
  return box(type, bytes(u8(version), u24(flags)), ...parts);
}

const MATRIX = bytes(u32(0x10000), u32(0), u32(0), u32(0), u32(0x10000), u32(0), u32(0), u32(0), u32(0x40000000));

/** 32-bit big-endian numbers, in a loop (a long film's tables are too
 * many for a call's arguments). */
function u32s(values) {
  const out = new Uint8Array(4 * values.length);
  const view = new DataView(out.buffer);
  for (let i = 0; i < values.length; i++) view.setUint32(4 * i, values[i] >>> 0);
  return out;
}

/** The largest of `values`, in a loop. */
function largest(values) {
  let m = -Infinity;
  for (const v of values) if (v > m) m = v;
  return m;
}

/** Runs of equal values: [[count, value], ...]. */
function runs(values) {
  const out = [];
  for (const v of values) {
    const last = out[out.length - 1];
    if (last && last[1] === v) last[0]++;
    else out.push([1, v]);
  }
  return out;
}

/** An MPEG-4 descriptor: its tag, a one-byte length (each here is small),
 * its body. */
function descriptor(tag, body) {
  if (body.length > 127) throw new Error("mux: a descriptor over 127 bytes");
  return concat([bytes(u8(tag), u8(body.length)), body]);
}

function esds(asc, bitrate) {
  const dsi = descriptor(5, asc);
  const dcd = descriptor(4, concat([bytes(u8(0x40), u8(0x15), u24(0), u32(bitrate), u32(bitrate)), dsi]));
  const sl = descriptor(6, bytes(u8(2)));
  const es = descriptor(3, concat([bytes(u16(1), u8(0)), dcd, sl]));
  return fullBox("esds", 0, 0, es);
}

/**
 * A track's sample table. Samples come in decode order; a track whose
 * presentation order differs (B-frames) gets `ctts`. Returns { parts,
 * media, first }: `media` is the track's length in media units, from its
 * first decode time, and `first` the media time its first picture or
 * sample is shown at (past 0 only with B-frames).
 */
function sampleTable(entry, frames, sync) {
  const n = frames.length;
  const pts = frames.map((f) => f.pts);
  const sorted = [...pts].sort((a, b) => a - b);
  // Decode times: the presentation times in order, moved back so that no
  // sample decodes after it is shown; media time 0 is the first of them.
  let delay = 0;
  for (let i = 0; i < n; i++) delay = Math.max(delay, sorted[i] - pts[i]);
  const dts = sorted.map((p) => p - delay);
  const deltas = [];
  for (let i = 0; i < n; i++) deltas.push(i + 1 < n ? dts[i + 1] - dts[i] : frames[i].duration);
  const offsets = pts.map((p, i) => p - dts[i]);
  const r = runs(deltas);
  const parts = [
    fullBox("stsd", 0, 0, u32(1), entry),
    fullBox("stts", 0, 0, u32(r.length), u32s(r.flat())),
  ];
  if (offsets.some((o) => o !== 0)) {
    const c = runs(offsets);
    parts.push(fullBox("ctts", 0, 0, u32(c.length), u32s(c.flat())));
  }
  if (sync) {
    const keys = frames.flatMap((f, i) => (f.key ? [i + 1] : []));
    if (keys.length < n) parts.push(fullBox("stss", 0, 0, u32(keys.length), u32s(keys)));
  }
  parts.push(fullBox("stsc", 0, 0, u32(1), u32(1), u32(n), u32(1)));
  parts.push(fullBox("stsz", 0, 0, u32(0), u32(n), u32s(frames.map((f) => f.data.length))));
  const end = largest(frames.map((f) => f.pts + f.duration));
  return { parts, media: end - dts[0], first: sorted[0] - dts[0] };
}

/** One track's `trak`, its samples in one chunk at `offset`. `skip`: media
 * units at its start a player leaves out (the audio encoder's delay). */
function trak(id, kind, entry, frames, timescale, movieScale, offset, skip, long, length = Infinity) {
  const t = sampleTable(entry, frames, kind === "vide");
  const chunk = long
    ? fullBox("co64", 0, 0, u32(1), u64(offset))
    : fullBox("stco", 0, 0, u32(1), u32(offset));
  // The edit: shown from `from` media units in, for the rest.
  const from = t.first + skip;
  const shown = Math.max(0, Math.min(t.media - from, length));
  const movieDuration = Math.round((shown * movieScale) / timescale);
  const handler = kind === "vide" ? "VideoHandler" : "SoundHandler";
  const head = kind === "vide"
    ? fullBox("vmhd", 0, 1, u16(0), u16(0), u16(0), u16(0))
    : fullBox("smhd", 0, 0, u16(0), u16(0));
  const dims = kind === "vide" ? [u32(entry.width * 65536), u32(entry.height * 65536)] : [u32(0), u32(0)];
  const edts = from > 0 || shown < t.media
    ? [box("edts", fullBox("elst", 0, 0, u32(1), u32(movieDuration), u32(from), u32(0x10000)))]
    : [];
  return {
    duration: movieDuration,
    box: box("trak",
      fullBox("tkhd", 0, 3, u32(0), u32(0), u32(id), u32(0), u32(movieDuration), u32(0), u32(0),
        u16(0), u16(0), u16(kind === "soun" ? 0x100 : 0), u16(0), MATRIX, ...dims),
      ...edts,
      box("mdia",
        fullBox("mdhd", 0, 0, u32(0), u32(0), u32(timescale), u32(t.media), u16(0x55c4), u16(0)),
        fullBox("hdlr", 0, 0, u32(0), enc.encode(kind), u32(0), u32(0), u32(0), enc.encode(handler + "\0")),
        box("minf", head,
          box("dinf", fullBox("dref", 0, 0, u32(1), fullBox("url ", 0, 1))),
          box("stbl", ...t.parts, chunk)))),
  };
}

function avc1(v) {
  const entry = box("avc1",
    bytes(u32(0), u16(0), u16(1)),             // reserved, data_reference_index
    bytes(u16(0), u16(0), u32(0), u32(0), u32(0)),
    bytes(u16(v.width), u16(v.height), u32(0x480000), u32(0x480000), u32(0), u16(1)),
    new Uint8Array(32),                         // compressor name
    bytes(u16(0x18), u16(0xffff)),
    box("avcC", v.description),
    // BT.709 primaries, transfer and matrix, limited range.
    box("colr", enc.encode("nclx"), bytes(u16(1), u16(1), u16(1), u8(0))));
  entry.width = v.width;
  entry.height = v.height;
  return entry;
}

function mp4a(a) {
  return box("mp4a",
    bytes(u32(0), u16(0), u16(1)),
    bytes(u32(0), u32(0)),
    bytes(u16(a.channels), u16(16), u16(0), u16(0), u32(a.rate * 65536)),
    esds(a.description, a.bitrate ?? 0));
}

/** An MP4 of H.264 video and, given, AAC audio (`moov` before `mdat`, so
 * a player can start before the whole file has come). */
export function muxMp4({ video, audio = null }) {
  if (!video.codec.startsWith("avc1")) throw new Error(`mux: an MP4 here holds H.264, not ${video.codec}`);
  if (!video.description) throw new Error("mux: H.264 with no avcC (the encoder gave no description)");
  if (audio && !audio.codec.startsWith("mp4a")) throw new Error(`mux: an MP4 here holds AAC, not ${audio.codec}`);
  const movieScale = 1000;
  const ftyp = box("ftyp", enc.encode("isom"), bytes(u32(512)), enc.encode("isomiso2avc1mp41"));
  const vEntry = avc1(video);
  const aEntry = audio ? mp4a(audio) : null;
  const vBytes = video.frames.reduce((n, f) => n + f.data.length, 0);
  const aBytes = audio ? audio.frames.reduce((n, f) => n + f.data.length, 0) : 0;
  const payload = vBytes + aBytes;
  const long = payload + 1e6 > 0xffffffff;
  const build = (base) => {
    const v = trak(1, "vide", vEntry, video.frames, video.timescale, movieScale, base, 0, long);
    const a = audio
      ? trak(2, "soun", aEntry, audio.frames, audio.rate, movieScale, base + vBytes, audio.delay ?? 0, long, audio.samples)
      : null;
    const duration = Math.max(v.duration, a?.duration ?? 0);
    const mvhd = fullBox("mvhd", 0, 0, u32(0), u32(0), u32(movieScale), u32(duration), u32(0x10000), u16(0x100),
      u16(0), u32(0), u32(0), MATRIX, new Uint8Array(24), u32(audio ? 3 : 2));
    return box("moov", mvhd, v.box, ...(a ? [a.box] : []));
  };
  const mdatHead = long ? 16 : 8;
  // The offsets do not change the moov's size: build once to measure.
  const size = build(0).length;
  const moov = build(ftyp.length + size + mdatHead);
  const head = long
    ? concat([bytes(u32(1)), enc.encode("mdat"), bytes(u64(16 + payload))])
    : concat([bytes(u32(8 + payload)), enc.encode("mdat")]);
  return concat([ftyp, moov, head, ...video.frames.map((f) => f.data), ...(audio ? audio.frames.map((f) => f.data) : [])]);
}

// ---- WebM (Matroska) ----

/** An element ID's bytes (IDs are given with their length marker). */
function idBytes(id) {
  const out = [];
  for (let v = id; v > 0; v = Math.floor(v / 256)) out.unshift(v & 255);
  return Uint8Array.from(out);
}

/** A data size as an EBML variable-length integer, in the fewest bytes
 * (all ones is reserved for "unknown", so one more byte then). */
function vint(n, width = 0) {
  let len = 1;
  while (len < 8 && n >= 2 ** (7 * len) - 1) len++;
  if (width) len = width;
  const out = new Uint8Array(len);
  let v = n;
  for (let i = len - 1; i >= 0; i--) {
    out[i] = v % 256;
    v = Math.floor(v / 256);
  }
  out[0] |= 0x80 >> (len - 1);
  return out;
}

function el(id, ...parts) {
  const body = concat(parts);
  return concat([idBytes(id), vint(body.length), body]);
}

function uint(id, v) {
  const out = [];
  let x = BigInt(v);
  do {
    out.unshift(Number(x & 255n));
    x >>= 8n;
  } while (x > 0n);
  return el(id, Uint8Array.from(out));
}

function float(id, v) {
  const b = new Uint8Array(8);
  new DataView(b.buffer).setFloat64(0, v);
  return el(id, b);
}

const str = (id, s) => el(id, enc.encode(s));

/** A WebM of VP9 video and, given, Opus audio. Clusters start at each key
 * frame (and at least every 30 s); Cues name them, for seeking. */
export function muxWebm({ video, audio = null }) {
  if (!video.codec.startsWith("vp09")) throw new Error(`mux: a WebM here holds VP9, not ${video.codec}`);
  if (audio && audio.codec !== "opus") throw new Error(`mux: a WebM here holds Opus, not ${audio.codec}`);
  // Times in milliseconds (TimestampScale 1 000 000 ns).
  const vms = (t) => Math.round((t * 1000) / video.timescale);
  const ams = (t) => Math.round((t * 1000) / audio.rate);
  const header = el(0x1a45dfa3, uint(0x4286, 1), uint(0x42f7, 1), uint(0x42f2, 4), uint(0x42f3, 8),
    str(0x4282, "webm"), uint(0x4287, 4), uint(0x4285, 2));
  const vEnd = largest(video.frames.map((f) => vms(f.pts + f.duration)));
  const info = el(0x1549a966, uint(0x2ad7b1, 1000000), str(0x4d80, "psanim"), str(0x5741, "psanim"),
    float(0x4489, video.duration_ms ?? vEnd));
  const colour = el(0x55b0, uint(0x55b1, 1), uint(0x55b9, 1), uint(0x55ba, 1), uint(0x55bb, 1));
  const tracks = [el(0xae, uint(0xd7, 1), uint(0x73c5, 1), uint(0x83, 1), uint(0x9c, 0), str(0x86, "V_VP9"),
    el(0xe0, uint(0xb0, video.width), uint(0xba, video.height), colour))];
  if (audio) {
    const ns = (s) => Math.round((s * 1e9) / audio.rate);
    tracks.push(el(0xae, uint(0xd7, 2), uint(0x73c5, 2), uint(0x83, 2), uint(0x9c, 0), str(0x86, "A_OPUS"),
      ...(audio.description ? [el(0x63a2, audio.description)] : []),
      uint(0x56aa, ns(audio.delay ?? 0)), uint(0x56bb, 80000000),
      el(0xe1, float(0xb5, audio.rate), uint(0x9f, audio.channels))));
  }
  const trackEl = el(0x1654ae6b, ...tracks);
  // Every block, in time order (video before audio at the same time).
  const blocks = video.frames.map((f) => ({ track: 1, ms: vms(f.pts), key: f.key, data: f.data }));
  if (audio) for (const f of audio.frames) blocks.push({ track: 2, ms: ams(f.pts), key: true, data: f.data });
  blocks.sort((a, b) => a.ms - b.ms || a.track - b.track);
  const clusters = [];
  let current = null;
  for (const b of blocks) {
    if (!current || (b.track === 1 && b.key) || b.ms - current.ms > 30000) {
      current = { ms: b.ms, blocks: [], key: b.track === 1 && b.key };
      clusters.push(current);
    }
    current.blocks.push(b);
  }
  const clusterEls = clusters.map((c) => el(0x1f43b675, uint(0xe7, c.ms), ...c.blocks.map((b) => {
    const rel = b.ms - c.ms;
    const head = new Uint8Array(4);
    head[0] = 0x80 | b.track;
    new DataView(head.buffer).setInt16(1, rel);
    head[3] = b.key ? 0x80 : 0;
    return el(0xa3, head, b.data);
  })));
  // Positions are from the start of the Segment's data: a SeekHead (of
  // fixed size: its positions are 8-byte numbers) then Info, Tracks, the
  // clusters, the Cues.
  const seek = (id, pos) => el(0x4dbb, el(0x53ab, idBytes(id)), el(0x53ac, bytes(u64(pos))));
  const seekHead = (p) => el(0x114d9b74, seek(0x1549a966, p.info), seek(0x1654ae6b, p.tracks), seek(0x1c53bb6b, p.cues));
  const seekSize = seekHead({ info: 0, tracks: 0, cues: 0 }).length;
  const pos = { info: seekSize };
  pos.tracks = pos.info + info.length;
  let at = pos.tracks + trackEl.length;
  const cuePoints = [];
  clusters.forEach((c, i) => {
    if (c.key) cuePoints.push(el(0xbb, uint(0xb3, c.ms), el(0xb7, uint(0xf7, 1), uint(0xf1, at))));
    at += clusterEls[i].length;
  });
  pos.cues = at;
  const cues = el(0x1c53bb6b, ...cuePoints);
  const body = concat([seekHead(pos), info, trackEl, ...clusterEls, cues]);
  return concat([header, idBytes(0x18538067), vint(body.length, 8), body]);
}
