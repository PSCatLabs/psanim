// audio-worklet.js: the audio thread's half of a <psanim-widget>'s audio
// feed (audio-feed.js). It copies every sample it is given, left and
// right, and posts them to the page in chunks of about 10 ms, with the
// context frame the chunk starts at; it analyses nothing (the page does,
// audio-analysis.js). Its input is two channels, so a mono source arrives
// as the same samples on both. Its output is silence.

const CHUNK = 512; // frames a post: 4 render quanta, 10.7 ms at 48 kHz

class PsanimTap extends AudioWorkletProcessor {
  constructor() {
    super();
    this.left = new Float32Array(CHUNK);
    this.right = new Float32Array(CHUNK);
    this.fill = 0;
    this.start = 0; // the context frame of the chunk's first sample
    this.on = true;
    this.port.onmessage = (m) => { if (m.data === "stop") this.on = false; };
  }

  process(inputs) {
    if (!this.on) return false;
    const input = inputs[0];
    // No input connected (a source not yet playing, or gone): silence, so
    // the stream's sample count keeps pace with the context's clock.
    const l = input?.[0], r = input?.[1] ?? l;
    const n = l ? l.length : 128;
    for (let i = 0; i < n; i++) {
      if (this.fill === 0) this.start = currentFrame + i;
      this.left[this.fill] = l ? l[i] : 0;
      this.right[this.fill] = r ? r[i] : 0;
      if (++this.fill === CHUNK) {
        this.port.postMessage({ frame: this.start, left: this.left, right: this.right }, [this.left.buffer, this.right.buffer]);
        this.left = new Float32Array(CHUNK);
        this.right = new Float32Array(CHUNK);
        this.fill = 0;
      }
    }
    return true;
  }
}

registerProcessor("psanim-tap", PsanimTap);
