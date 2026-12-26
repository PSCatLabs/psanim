// The export's sound as it was made before #803, the whole film's at once:
// what web/export.js's soundBlocks must equal, to the bit. The functions
// are as they were in export.js.
import { panGains, RATE } from "../export.js";

const CEILING = Math.fround(0.8912509381337456);
const ATTACK = 0.005;
const RELEASE = 0.05;
const FADE = 0.05;

/**
 * Turn the interleaved stereo `buf` (a Float32Array) down where it would
 * pass `ceiling`, looking ahead (mix.rs Limiter): no sample passes it, and
 * below it nothing changes.
 */
export function limit(buf, ceiling = CEILING, rate = RATE) {
  const frames = buf.length / 2;
  const peak = (i) => Math.max(Math.abs(buf[2 * i]), Math.abs(buf[2 * i + 1]));
  let over = false;
  for (let i = 0; i < frames && !over; i++) over = peak(i) > ceiling;
  if (!over) return;
  const need = new Float64Array(frames);
  for (let i = 0; i < frames; i++) {
    const p = peak(i);
    need[i] = p > ceiling ? ceiling / p : 1;
  }
  const a = Math.max(Math.round(ATTACK * rate), 1);
  const ahead = new Float64Array(frames);
  const q = new Int32Array(frames);   // a deque of rising minima
  let head = 0;
  let tail = 0;
  for (let j = frames - 1; j >= 0; j--) {
    while (tail > head && need[q[tail - 1]] >= need[j]) tail--;
    q[tail++] = j;
    while (tail > head && q[head] > j + a) head++;
    ahead[j] = need[q[head]];
  }
  const release = 1 / (RELEASE * rate);
  let sum = 0;
  let gain = 1;
  for (let i = 0; i < frames; i++) {
    sum += ahead[i];
    if (i > a) sum -= ahead[i - a - 1];
    const terms = Math.min(i + 1, a + 1);
    const mean = (sum + (a + 1 - terms)) / (a + 1);
    const attack = Math.min(mean, need[i]);
    gain = Math.min(attack, gain + (1 - gain) * release);
    if (gain < 1) {
      buf[2 * i] = buf[2 * i] * gain;
      buf[2 * i + 1] = buf[2 * i + 1] * gain;
    }
  }
}

/**
 * The mix (mix.rs Mix::stream): `placed` ([{ at, name, opts }], `at` in
 * seconds) over `seconds` of interleaved stereo at `rate`, limited.
 * `samples(name, opts)` gives a sound's samples at /Gain 1 (a
 * Float32Array); the mix applies /Gain and /Pan. `under` is what they are
 * mixed over (`bed`), changed in place; silence without it.
 */
export function mix(placed, seconds, samples, rate = RATE, under = null) {
  const n = Math.max(Math.round(seconds * rate), 0);
  const out = under ?? new Float32Array(2 * n);
  const fade = Math.min(Math.max(Math.round(FADE * rate), 1), Math.max(n, 1));
  for (const p of placed) {
    const first = Math.round(p.at * rate);
    if (first >= n) continue;
    const s = samples(p.name, p.opts ?? {});
    const cut = first + s.length > n;
    const gain = p.opts?.Gain ?? 1;
    const [l, r] = panGains(p.opts?.Pan ?? 0);
    const left = l * gain;
    const right = r * gain;
    const m = Math.min(s.length, n - first);
    for (let i = 0; i < m; i++) {
      const at = first + i;
      let v = s[i];
      if (cut && at >= n - fade) v *= (n - at) / fade;
      out[2 * at] += Math.fround(v * left);
      out[2 * at + 1] += Math.fround(v * right);
    }
  }
  limit(out, CEILING, rate);
  return out;
}

/**
 * The soundtrack as `render --audio` lines it up (encode.rs
 * Soundtrack::filter, at offset 0): `channels` (one or two Float32Arrays at
 * `rate`) over `seconds` of interleaved stereo, the first sample at 0,
 * silence after its end, or cut at the film's with a 50 ms fade (at most
 * half the film). One channel goes to both sides at its own level.
 */
export function bed(channels, seconds, rate = RATE) {
  const n = Math.max(Math.round(seconds * rate), 0);
  const out = new Float32Array(2 * n);
  const left = channels[0];
  const right = channels[1] ?? left;
  const m = Math.min(left.length, n);
  for (let i = 0; i < m; i++) {
    out[2 * i] = left[i];
    out[2 * i + 1] = right[i];
  }
  if (left.length > n) {
    const fade = Math.min(FADE, seconds / 2) * rate;
    for (let i = Math.max(0, Math.ceil(n - fade)); i < n; i++) {
      const g = (n - i) / fade;
      out[2 * i] *= g;
      out[2 * i + 1] *= g;
    }
  }
  return out;
}
