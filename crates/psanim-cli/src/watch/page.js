// The page of `psanim watch`. It is never loaded again: the server says on
// an event stream what the film is now, and the page asks for the frames
// it wants of that version. So the playhead, play or pause and the zoom
// are simply kept.
//
// The clock is the soundtrack's where one plays, else the page's own.
// Frames are asked for a little ahead of it. When they come too slowly, a
// film whose frames stand alone (a pure one) skips some; a simulation,
// which must run every tick whatever is shown, has its clock (and its
// sound) wait for it instead.
//
// What a simulation's step sounds comes with its frames, and is played as
// the clock comes to them.

const $ = (id) => document.getElementById(id);
const picture = $("picture");
const pen = picture.getContext("2d", { alpha: false });

/** Frames kept, in bytes: stepping back and short loops need no new ones. */
const KEEP = 128 << 20;
/** How far ahead of the clock frames are asked for, in seconds. */
const AHEAD = 0.5;
/** How far the picture may fall behind the clock before the clock waits,
 * in ms: less when there is a sound to be late for. */
const PATIENCE = 250;
const PATIENCE_WITH_SOUND = 100;
/** How far ahead of the clock a step's sound is handed to the browser, in
 * seconds: longer than from one look at the clock to the next. */
const SOON = 0.05;
/** A step's sound this late is not played, in seconds. The clock is never
 * so far ahead of the pictures: the page was out of sight, or held up. */
const LATE = 0.5;
/** How near its end the soundtrack may be about to end, in seconds, and how
 * long the film waits there to be told that it has, in ms. */
const ENDING = 0.03;
const ENDING_WAIT = 100;
/** The most of a step's sounds that ring at once, as in a widget. */
const RINGING = 32;
/** Voices kept, in samples: 64 MB. */
const VOICES = 16 << 20;

let server = null; // the run of psanim this page talks to
let film = null; // the version shown: { gen, movie, workers, ... }
let state = null; // the last state the server sent
let connected = false;
let since = 0; // when the state last began to be "loading"

/** Frame index to an ImageData, or to { error } for a frame that failed. */
let frames = new Map();
/** Frame index to when it was asked for. */
let asked = new Map();
let shown = -1; // the frame on the canvas, -1 when it is another version's
let shownAt = 0;
let frameError = null; // the first frame of this version that failed
let frameNotes = { warnings: [], printed: "" };
let cost = 10; // what a frame takes to draw, in ms, smoothed

// --- The clock ---

let playing = false;
let waiting = false; // playing, but the frames have not come
let base = 0; // the film's time, in seconds, at `from`
let from = 0;
let audio = null; // the <audio> element, once it can play
let audioId = null;
let blocked = false; // the browser wants a click before it plays sound
let muted = false;
let endingAt = null; // when the film came to its end before its soundtrack
let reloadedAt = -Infinity; // when the soundtrack was last loaded again

const running = () => playing && !waiting;
const sounding = () => audio && !audio.paused && !audio.ended && !audio.seeking && audio.readyState >= 3;

function now() {
  const t = performance.now();
  if (running()) {
    base = sounding() ? audio.currentTime : base + (t - from) / 1000;
  }
  from = t;
  return base;
}

/** Move the clock to `t`, the sound with it. */
function seek(t) {
  base = t;
  from = performance.now();
  if (audio) audio.currentTime = t;
}

/** Move the clock to `t`, where frame `frameAt(t)` is new. */
function jump(t) {
  seek(t);
  afresh(t);
}

/** Of the step's sounds, those of the frame at `t` are next. */
function afresh(t) {
  next = { t: startOf(frameAt(t)), n: 0 };
  reached = -Infinity;
}

/** Whether the soundtrack is at its end and the browser has not said so
 * yet: it pauses the sound as it does. Moved before that, WebKit takes the
 * end it was about to tell for one at the new place, and the sound stops
 * there (#871, as in the player: #729). */
const ending = () => audio && !audio.paused && audio.currentTime >= audio.duration - ENDING;

/** Whether the film, at its end, waits for its soundtrack's. An end that is
 * never told is not waited for long. */
function waitsForSound() {
  if (!ending()) return false;
  endingAt ??= performance.now();
  if (performance.now() - endingAt < ENDING_WAIT) return true;
  audio.pause();
  return false;
}

/** WebKit's idea of the soundtrack's length may still turn false, which
 * silences it: shorter than what it has played of it. Load it again then, at
 * most once a second; the film goes on, and the sound joins it. */
function mend() {
  if (!audio || !running() || performance.now() - reloadedAt < 1000) return;
  const { duration, played } = audio;
  if (!(played.length && played.end(played.length - 1) > duration + 0.05)) return;
  reloadedAt = performance.now();
  const again = audio;
  again.addEventListener("loadedmetadata", () => {
    if (audio !== again) return;
    now();
    seek(base);
    run();
  }, { once: true });
  again.load();
}

/** Start or stop the clock and the sound, as `playing` and `waiting` say. */
function run() {
  from = performance.now();
  // While the clock waits for a frame, what rings may ring on.
  if (playing && atRest()) player.resume().catch(() => {});
  if (!audio) return;
  if (!running()) {
    audio.pause();
  } else if (audio.paused) {
    audio.currentTime = base;
    audio.play().then(
      () => { blocked = false; label(); },
      (e) => {
        // Before the first click or key, a browser may refuse sound: the
        // picture plays on without it.
        if (e.name === "NotAllowedError") { blocked = true; label(); }
      },
    );
  }
}

function setPlaying(on) {
  now();
  playing = on;
  waiting = false;
  shownAt = performance.now();
  if (!on) stopHere();
  if (on && film && base >= last() / film.movie.fps) jump(0);
  run();
  label();
}

const last = () => film.movie.frames - 1;
const frameAt = (t) => Math.max(0, Math.min(last(), Math.floor(t * film.movie.fps + 1e-6)));

// --- Frames ---

/** How many frames on from `a` frame `b` is, in a film that loops. */
const ahead = (a, b) => (b - a + film.movie.frames) % film.movie.frames;

/** Every how many frames one is asked for, to keep up. */
function stride() {
  if (film.movie.mode !== "pure") return 1;
  const need = (cost * film.movie.fps) / (1000 * film.workers);
  return Math.max(1, Math.min(8, Math.ceil(need * 1.15)));
}

function keep(k, f) {
  frames.set(k, f);
  const size = film.movie.pixel_width * film.movie.pixel_height * 4;
  const most = Math.max(8, Math.floor(KEEP / size));
  const at = frameAt(base);
  // Playing, the frame needed last is the one just behind; paused, the
  // one farthest off either way.
  const use = (i) => (playing ? ahead(at, i) : Math.min(ahead(at, i), ahead(i, at)));
  while (frames.size > most) {
    let worst = null;
    for (const i of frames.keys()) {
      if (i !== shown && (worst === null || use(i) > use(worst))) worst = i;
    }
    frames.delete(worst);
  }
}

async function ask(k, seeking) {
  const of = film;
  let came = false;
  asked.set(k, performance.now());
  try {
    const r = await fetch(`frame?gen=${of.gen}&k=${k}${seeking ? "&seek=1" : ""}`);
    if (of !== film) return;
    const kind = r.headers.get("content-type");
    if (r.status === 200 && kind === "application/octet-stream") {
      const body = await r.arrayBuffer();
      if (of !== film) return;
      const n = new DataView(body).getUint32(0, true);
      const facts = JSON.parse(new TextDecoder().decode(new Uint8Array(body, 4, n)));
      const image = new ImageData(new Uint8ClampedArray(body, 4 + n), facts.w, facts.h);
      image.facts = facts;
      learn(k, facts.sounds);
      cost += (facts.ms - cost) * 0.2;
      keep(k, image);
      came = true;
      // A drag has moved on: show the frame it asked for all the same.
      if (!playing && !frames.has(frameAt(base))) draw(k);
    } else if (r.status === 200) {
      // The program failed in the frame; or nothing, when a newer version
      // is here (its state is on the way) or another frame was wanted more.
      const { error } = await r.json();
      if (of !== film || !error) return;
      keep(k, { error });
      frameError ??= error;
      showError();
    } else if (r.status === 503) {
      await new Promise((done) => setTimeout(done, 200));
    }
  } catch {
    // The server has gone, or this answer was cut off: not at once again.
    await new Promise((done) => setTimeout(done, 300));
  } finally {
    if (of === film) {
      asked.delete(k);
      // The next at once, not when the screen is next drawn.
      if (came && playing) request();
    }
  }
}

/** The frames to have while the film plays, the clock being at frame `at`:
 * those of the next AHEAD seconds that there is room for, the one needed
 * first first. What is asked for and what a clock that waits waits for are
 * both this list: it never waits for a frame nobody has asked for. */
function wanted(at) {
  const s = stride();
  const { fps, frames: all, pixel_width, pixel_height } = film.movie;
  const room = Math.max(3, Math.floor(KEEP / 2 / (pixel_width * pixel_height * 4)));
  const span = Math.min(all, s * Math.min(room, Math.max(3, Math.ceil((AHEAD * fps) / s))));
  // A clock that waits needs the very frame it is at. One that runs, in a
  // film that skips and is late already, is better served by the frame at
  // the time it will be here.
  const list = waiting ? [at] : [];
  const late = !waiting && s > 1 && !frames.has(at) ? Math.ceil((cost * fps) / 1000) : 0;
  for (let j = late; j < late + span; j++) {
    const k = (at + j) % all;
    if (k % s === 0 && !list.includes(k)) list.push(k);
  }
  return list;
}

/** Ask for what is wanted next. */
function request() {
  if (!film || !connected) return;
  const at = frameAt(base);
  if (!playing) {
    // Only the frame under the playhead, one at a time, so a drag shows
    // what it can; a simulation on its way to a later one is called back.
    if (frames.has(at) || asked.has(at)) return;
    const back = film.movie.mode !== "pure" && [...asked.keys()].every((k) => at < k);
    if (asked.size === 0 || (back && asked.size < 3)) ask(at, true);
    return;
  }
  // Of a simulation one at a time: two requests may arrive in either
  // order, and the earlier frame would then be run to again.
  const most = film.movie.mode === "pure" ? Math.max(2, film.workers) : 1;
  for (const k of wanted(at)) {
    if (asked.size >= most) break;
    if (!frames.has(k) && !asked.has(k)) ask(k, false);
  }
}

/** The newest frame here that is due at frame `at`: -1 for none. */
function due(at) {
  const back = playing ? Math.min(last(), Math.ceil(film.movie.fps)) : 0;
  for (let j = 0; j <= back; j++) {
    const k = at - j;
    if (k < 0) break;
    if (frames.has(k)) return k;
  }
  return -1;
}

function draw(k) {
  const f = frames.get(k);
  shown = k;
  shownAt = performance.now();
  // A frame that failed leaves the last good picture.
  if (f.error) return;
  if (picture.width !== f.width || picture.height !== f.height) {
    picture.width = f.width;
    picture.height = f.height;
    zoom();
  }
  pen.putImageData(f, 0, 0);
  frameNotes = f.facts;
  showNotes();
}

function tick() {
  requestAnimationFrame(tick);
  if (!film) {
    status();
    return;
  }
  mend();
  let t = now();
  const end = film.movie.frames / film.movie.fps;
  if (t < end) endingAt = null;
  if (t >= end && (running() || (playing && ready(last())))) {
    // What the last pictures sound comes with them: wait for those.
    if (sounds && !said.has(last()) && !frames.has(last())) {
      waiting = true;
      run();
    } else if (waitsForSound()) {
      // The last picture stays: both start again together.
      base = t = end;
    } else {
      waiting = false;
      sound(t);
      // What it still has to play is from before the start of this round.
      for (const s of [...queue, ...ringing.map((r) => r.s)]) {
        s.at -= end;
        s.t -= end;
      }
      latest = { at: latest.at - end, when: latest.when };
      // A save may have made the film shorter than it had been heard.
      next = next.t > end ? { t: 0, n: 0 } : { t: next.t - end, n: next.n };
      reached -= end;
      seek(endingAt === null ? t % end : 0);
      endingAt = null;
      run();
      t = base;
    }
  }
  const at = frameAt(t);
  const k = due(at);
  if (k >= 0 && k !== shown) draw(k);
  if (playing) {
    const here = shown === at || (shown >= 0 && at - shown >= 0 && at - shown < stride());
    if (here) shownAt = performance.now();
    // Behind by the film's time, when late frames keep coming, or by the
    // page's, when none does.
    const behind = Math.max(shown >= 0 ? ((at - shown) * 1000) / film.movie.fps : 0, performance.now() - shownAt);
    if (!waiting && !here && behind > (audio ? PATIENCE_WITH_SOUND : PATIENCE)) {
      waiting = true;
      run();
    } else if (waiting && ready(at)) {
      waiting = false;
      run();
    }
  }
  if (running()) sound(t);
  request();
  clockFace(at);
  status();
}

/** Whether a clock that waits at frame `at` may go on. A silent film goes
 * on with each frame, in slow motion; sound in snatches is no use, so a
 * film with sound first gathers most of what it has asked for, up to its
 * end. */
function ready(at) {
  if (!frames.has(at)) return false;
  if (!audio) return true;
  const list = wanted(at).filter((k) => k >= at);
  return list.slice(0, Math.ceil(list.length * 0.8)).every((k) => frames.has(k));
}

// --- What the step sounds ---

let player = null; // the AudioContext, once a film's step has sounded
let out = null; // its volume: 0 when muted
/** Frame index to its sounds, each [frame, voice, seconds after it, gain,
 * pan, its tick's time, its place in the tick]: of every frame the server
 * has told of. */
let said = new Map();
let sounds = false; // whether the newest frame came with any word of them
/** Where the next sound is: at the tick's time `t` or later, and in that
 * tick the `n`th or later; before 0 in the round before. They begin in the
 * film's order, so this one place tells what has been heard, in any version
 * of the film. */
let next = { t: 0, n: 0 };
let reached = -Infinity; // where it was when a pause or a save moved it back
/** A voice's number to its samples: { buffer, ready }. */
const voices = new Map();
let queue = []; // the sounds whose turn it is, in the film's order
let ringing = []; // the sounds handed to the browser, the oldest first
/** The last sound handed over: its time in the film, and when it starts. */
const NONE = { at: 0, when: -Infinity };
let latest = NONE;
let voiceFailed = null;

/** Take in what the server says sounds in frame `k` and just before it. */
function learn(k, news) {
  sounds = Boolean(news);
  if (!news) return;
  const fresh = new Map();
  for (let i = news.from; i <= k; i++) fresh.set(i, []);
  for (const s of news.list) fresh.get(s[0]).push(s);
  for (const [i, list] of fresh) if (list.length || !said.has(i)) said.set(i, list);
  // The most a film of a day gathers; frames come again with their sounds.
  for (const i of said.keys()) {
    if (said.size <= 50_000) break;
    said.delete(i);
  }
  if (!news.list.length) return;
  if (!player) {
    try {
      player = new AudioContext();
    } catch (e) {
      voiceFailed = e.message;
      return;
    }
    // Put to rest as the film was started again, or by the system: nobody
    // else would wake it.
    player.onstatechange = () => {
      if (playing && atRest()) player.resume().catch(() => {});
    };
    out = player.createGain();
    out.gain.value = muted ? 0 : 1;
    out.connect(player.destination);
    if (playing) run();
    label();
  }
  for (const s of news.list) voice(s[1]);
}

/** The voice's samples, asked for once. */
function voice(id) {
  const kept = voices.get(id);
  if (kept) {
    voiceFailed ??= kept.error;
    return kept;
  }
  const v = { buffer: null, error: null, failed: false };
  v.ready = fetch(`voice?id=${id}`).then(async (r) => {
    if (!r.ok) throw new Error(`${r.status}`);
    if (r.headers.get("content-type") === "audio/wav") {
      v.buffer = await player.decodeAudioData(await r.arrayBuffer());
      let held = 0;
      for (const w of voices.values()) held += w.buffer?.length ?? 0;
      for (const [i, w] of voices) {
        if (held <= VOICES) break;
        if (w === v || !w.buffer) continue;
        held -= w.buffer.length;
        voices.delete(i);
      }
    } else {
      v.error = (await r.json()).error;
      v.failed = true;
      voiceFailed ??= v.error;
      showNotes();
    }
  }).catch(() => {
    // The server is gone or busy, or the answer was cut off: not at once
    // again.
    v.failed = true;
    setTimeout(() => {
      if (voices.get(id) === v) voices.delete(id);
    }, 1000);
  });
  voices.set(id, v);
  return v;
}

/** Not running: "suspended", or in Safari "interrupted" too. */
const atRest = () => player !== null && player.state !== "running";
/** The browser holds the step's sounds back until a click or a key. */
const held = () => atRest() && !(navigator.userActivation?.hasBeenActive ?? true);

/** Just after the last tick that frame `k` shows: `ticks_by` in steps.rs.
 * Not at the next one: at another frame rate there may be ticks between.
 * Frames before 0 are the round before's. */
function endOf(k) {
  const { fps, frames: all, tick_rate, mode } = film.movie;
  const round = Math.floor(k / all);
  const ran = Math.floor(((k - round * all) / fps) * tick_rate + 1e-9) + (mode === "persistent" ? 1 : 0);
  return (ran - 1) / tick_rate + 2e-6 + (round * all) / fps;
}

/** Where the sounds of frame `k` start. */
const startOf = (k) => (k % film.movie.frames === 0 ? k / film.movie.fps : endOf(k - 1));

/** Whether the `n`th sound of the tick at `t` comes before `next`. */
const isPast = (t, n) => t < next.t - 1e-6 || (t < next.t + 1e-6 && n < next.n);

/** Play the sounds of the frames the clock, at `t`, has come to: each at
 * its own time, which is its picture's or later (`place` in mix.rs), to
 * within a refresh of the screen. When the picture is late its sounds are:
 * those of the frames passed over come with it, as far apart as they are
 * in the film. The next follow in turn, and catch up at twice its pace. */
function sound(t) {
  const { fps, frames: all } = film.movie;
  // One that waits for samples that never come is given up.
  if (queue.length) ring();
  // A sound handed over now is heard this much later.
  const lag = Math.min(player?.outputLatency || 0, 0.25);
  // One too late is left out, but not one that a pause has cut.
  const oldest = startOf(frameAt(t) - Math.ceil(LATE * fps));
  if (next.t < oldest && next.t >= reached) next = { t: oldest, n: 0 };
  // The frames from the one that shows `next`, or one before, to the newest
  // here.
  const from = Math.floor(next.t * fps) - 1;
  const told = (k) => said.get(((k % all) + all) % all);
  let to = frameAt(t + SOON + lag);
  while (to >= from && !told(to)) to--;
  if (to < from || endOf(to) <= next.t) return;
  // The player is on its way to start: they keep their turn.
  if (atRest() && !held()) return;
  const due = [];
  for (let k = from; k <= to; k++) {
    const round = (Math.floor(k / all) * all) / fps;
    for (const [, id, after, gain, pan, tick, n] of told(k) ?? []) {
      const s = { t: tick + round, n, at: k / fps + after, id, gain, pan };
      if (!isPast(s.t, n) && (s.t < reached || s.t > oldest - 1e-6)) due.push(s);
    }
  }
  next = { t: endOf(to), n: 0 };
  reached = -Infinity;
  if (!due.length || !player || atRest()) return;
  // No more behind than LATE, however long the player took to wake: those
  // after it would be too.
  const late = Math.min(LATE, Math.max(0, t + lag - due[0].at));
  const start = player.currentTime - t - lag + late;
  for (const s of due) queue.push(Object.assign(s, { wish: start + s.at }));
  ring();
}

/** Hand over what is in the queue, each at the time it wishes or as soon
 * after it as those before it leave room. One whose samples are on the way
 * holds up the ones after it, until it is too late itself. */
function ring() {
  while (queue.length) {
    const v = voice(queue[0].id);
    const late = player.currentTime > queue[0].wish + LATE;
    if (!v.buffer && !v.failed && !late) {
      v.ready.then(ring);
      return;
    }
    const s = queue.shift();
    if (v.buffer && !late) ringOne(v.buffer, s);
  }
}

function ringOne(buffer, s) {
  const { at, gain, pan, wish } = s;
  // Half as far from the one before as in the film, at least: but no wait
  // for the length of a stretch in which the player was at rest.
  const gap = Math.min(at - latest.at, LATE) / 2;
  const when = Math.max(wish, player.currentTime, gap < 0 ? 0 : latest.when + gap);
  latest = { at, when };
  const source = new AudioBufferSourceNode(player, { buffer });
  const level = new GainNode(player, { gain });
  // As much of it as the film has room for, as in a render: a round ends
  // the sounds that are still playing. One that comes late has as much.
  const end = film.movie.frames / film.movie.fps;
  const left = end - (((at % end) + end) % end);
  if (buffer.duration > left) level.gain.setTargetAtTime(0, when + Math.max(0, left - 0.02), 0.005);
  source.connect(level).connect(new StereoPannerNode(player, { pan })).connect(out);
  const one = { source, level, when, s };
  source.onended = () => (ringing = ringing.filter((r) => r !== one));
  source.start(when, 0, left);
  ringing.push(one);
  // As this one begins, the one so many before it ends.
  const oldest = ringing[ringing.length - 1 - RINGING];
  if (oldest) fade(oldest, when);
}

function fade({ source, level }, at = player.currentTime) {
  level.gain.setTargetAtTime(0, at, 0.005);
  source.stop(at + 0.03);
}

/** Cut what rings, the film going on from here later, or in another
 * version: with the first sound that had not begun. One that had is on its
 * way out, though the film's clock may not be there yet: it began early by
 * what the output takes. */
function stopHere() {
  const t = player?.currentTime ?? 0;
  const first = ringing.find((r) => r.when > t)?.s ?? queue[0];
  if (first) {
    reached = Math.max(reached, next.t);
    // The first of its tick: from just after the tick before, if the round
    // has one.
    const leads = first.n === 0 && Math.abs(first.t) > 1e-6;
    next = leads ? { t: first.t - 1 / film.movie.tick_rate + 2e-6, n: 0 } : { t: first.t, n: first.n };
  }
  hush();
}

/** Cut what rings, and what was to. */
function hush() {
  queue = [];
  for (const r of ringing) fade(r);
  ringing = [];
  latest = NONE;
  // A player at rest keeps some computers awake.
  setTimeout(() => {
    if (!playing && player?.state === "running") player.suspend();
  }, 1000);
}

// --- What the server says ---

let stream = null;

/** Listen while the page can be seen: a browser opens six connections to
 * one address, for all its tabs, and each listening tab holds one. */
function listen() {
  stream?.close();
  stream = null;
  if (document.hidden) return;
  stream = new EventSource("events");
  stream.onmessage = hear;
  stream.onerror = () => {
    connected = false;
    asked.clear();
    // Refused, not cut off: the browser would not try again by itself.
    if (stream?.readyState === EventSource.CLOSED) setTimeout(listen, 1000);
  };
}
document.addEventListener("visibilitychange", listen);

function hear(m) {
  const s = JSON.parse(m.data);
  connected = true;
  if (s.server !== server) {
    // Another run of psanim on this address: nothing here is its.
    server = s.server;
    hush();
    voices.clear();
    film = null;
    newSound(null);
  }
  if (s.loading && !(state && state.loading)) since = performance.now();
  state = s;
  $("title").textContent = s.film?.movie.title ?? s.file;
  document.title = `${s.file} - psanim watch`;
  if (s.film && s.film.gen !== film?.gen) newFilm(s.film);
  if (s.film) newSound(s.sound);
  showError();
  showNotes();
  label();
}

function newFilm(f) {
  const first = film === null && shown === -1 && picture.width === 1;
  now();
  // Paused, it has stopped already.
  if (playing) stopHere();
  const told = film && sounds;
  film = f;
  said = new Map();
  voiceFailed = null;
  frames = new Map();
  asked = new Map();
  shown = -1;
  shownAt = performance.now();
  frameError = null;
  frameNotes = { warnings: [], printed: "" };
  // A shorter film: the playhead goes to its last frame.
  const end = last() / f.movie.fps;
  if (base > end) seek(end);
  // Else what has been heard is known by `next`, in this version too.
  if (!told) afresh(base);
  $("scrub").max = last();
  const m = f.movie;
  $("facts").textContent = `${m.pixel_width} x ${m.pixel_height} px, ${m.fps} fps, ${m.mode}`;
  picture.setAttribute("aria-label", m.description ?? m.title ?? "The film");
  if (first && !matchMedia("(prefers-reduced-motion: reduce)").matches) setPlaying(true);
}

function newSound(s) {
  const id = s?.id ?? null;
  if (id === audioId) return;
  audioId = id;
  soundFailed = null;
  if (id === null) {
    now();
    audio?.pause();
    audio = null;
    blocked = false;
    return;
  }
  // The old sound plays until the new one can.
  const next = new Audio(`sound?id=${id}`);
  next.preload = "auto";
  next.muted = muted;
  next.addEventListener("canplay", () => {
    if (audioId !== id) return;
    now();
    audio?.pause();
    audio = next;
    seek(base);
    run();
    label();
  }, { once: true });
  next.addEventListener("error", () => {
    if (audioId === id) soundFailed = "this browser could not play the sound";
    showNotes();
  });
}
let soundFailed = null;

// --- What is written around the picture ---

const put = (id, text) => {
  const e = $(id);
  if (e.textContent !== text) e.textContent = text;
};

function where(e) {
  if (e.line == null) return "";
  return `${e.file ?? state.file}, line ${e.line}`;
}

function showError() {
  const e = state?.error ?? frameError;
  $("error").hidden = !e;
  if (!e) return;
  const trace = e.backtrace ?? [];
  // A frame's error has no line of its own: that of the innermost
  // procedure the program wrote.
  const spot = where(e) || trace.map(where).find((w) => w) || state.file;
  const phase = {
    setup: "Error in setup",
    frame: `Error in frame ${e.frame}${e.time == null ? "" : ` (${e.time.toFixed(2)} s)`}`,
    step: `Error in the simulation${e.time == null ? "" : ` at ${e.time.toFixed(2)} s`}`,
  }[e.phase] ?? "Error";
  put("error-title", `${phase}: ${spot}`);
  put("error-message", e.message);
  put("error-hint", e.hint ? `Hint: ${e.hint}` : "");
  const lines = trace.map((t) => `in ${t.procedure ?? "{...}"}${where(t) ? ` (${where(t)})` : ""}: ${t.excerpt}`);
  if (e.stack?.length) lines.push(`operand stack (top last): ${e.stack.join(" ")}`);
  if (e.printed) lines.push(`printed: ${e.printed}`);
  put("error-detail", lines.join("\n"));
}

function showNotes() {
  const list = [...(film?.warnings ?? []), ...(frameNotes.warnings ?? [])];
  if (state?.sound_note) list.push(`No sound: ${state.sound_note}`);
  if (soundFailed) list.push(`No sound: ${soundFailed}`);
  if (voiceFailed) list.push(`No sound: ${voiceFailed}`);
  const printed = [film?.printed, frameNotes.printed].filter((p) => p).join("");
  const key = JSON.stringify([list, printed]);
  if (key === showNotes.key) return;
  showNotes.key = key;
  $("notes").hidden = !list.length && !printed;
  const n = list.length;
  put("notes-title", [n ? `${n} warning${n === 1 ? "" : "s"}` : "", printed ? "printed output" : ""].filter((p) => p).join(", "));
  $("warnings").replaceChildren(...list.map((w) => Object.assign(document.createElement("li"), { textContent: w })));
  put("printed", printed);
}

function status() {
  let text = "live";
  let kind = "";
  const slow = (t) => `${((performance.now() - t) / 1000).toFixed(0)} s`;
  const oldest = Math.min(...asked.values());
  if (!connected) {
    [text, kind] = ["psanim is not running", "bad"];
  } else if (state?.loading && performance.now() - since > 700) {
    [text, kind] = [`loading, ${slow(since)}`, "busy"];
  } else if (state?.error || frameError) {
    [text, kind] = [state?.error && film && !frameError ? "error: showing the last good version" : "error", "bad"];
  } else if (film && shown !== frameAt(base) && performance.now() - oldest > 700) {
    const to = frameAt(base);
    text = film.movie.mode === "pure" ? `drawing frame ${to}, ${slow(oldest)}` : `running the simulation to frame ${to}, ${slow(oldest)}`;
    kind = "busy";
  } else if (blocked || (playing && held())) {
    [text, kind] = ["click for sound", "busy"];
  } else if (!film) {
    [text, kind] = ["loading", "busy"];
  } else if (playing && film.movie.mode !== "pure" && cost * film.movie.fps > 1100) {
    text = "live, slower than real time";
  }
  put("status", text);
  $("status").dataset.kind = kind;
}

function clockFace(at) {
  const m = film.movie;
  const k = playing && shown >= 0 && waiting ? shown : at;
  if (document.activeElement !== $("scrub") || playing) $("scrub").value = k;
  put("time", `${(k / m.fps).toFixed(2)} / ${m.duration.toFixed(2)} s, frame ${k} of ${m.frames}`);
}

function label() {
  put("play", playing ? "Pause" : "Play");
  $("mute").hidden = !audio && !player;
  put("mute", muted ? "Unmute" : "Mute");
}

function zoom() {
  const z = $("zoom").value;
  let s = Number(z);
  if (z === "fit") {
    const box = $("stage");
    s = Math.min((box.clientWidth - 24) / picture.width, (box.clientHeight - 24) / picture.height);
  }
  picture.style.width = `${Math.max(1, picture.width * s)}px`;
  picture.style.height = `${Math.max(1, picture.height * s)}px`;
  picture.classList.toggle("big", s >= 2);
}

// --- The controls ---

function go(k) {
  if (!film) return;
  playing = false;
  waiting = false;
  run();
  hush();
  jump(Math.max(0, Math.min(last(), k)) / film.movie.fps);
  label();
}

$("play").onclick = () => setPlaying(!playing);
$("scrub").oninput = () => go(Number($("scrub").value));
$("mute").onclick = () => {
  muted = !muted;
  if (audio) audio.muted = muted;
  if (out) out.gain.value = muted ? 0 : 1;
  label();
};
$("zoom").onchange = zoom;
new ResizeObserver(zoom).observe($("stage"));

addEventListener("keydown", (e) => {
  if (e.ctrlKey || e.metaKey || e.altKey || !film) return;
  // The zoom list and the notes keep their own keys.
  if (e.target.closest?.("select, summary")) return;
  const second = Math.round(film.movie.fps);
  const at = frameAt(now());
  const act = {
    " ": () => setPlaying(!playing),
    ArrowLeft: () => go(at - (e.shiftKey ? second : 1)),
    ArrowRight: () => go(at + (e.shiftKey ? second : 1)),
    Home: () => go(0),
    End: () => go(last()),
    m: () => $("mute").click(),
    0: () => pick("fit"),
    1: () => pick("1"),
    2: () => pick("2"),
    4: () => pick("4"),
  }[e.key];
  if (!act) return;
  e.preventDefault();
  act();
});
function pick(z) {
  $("zoom").value = z;
  zoom();
}
listen();
// The click or key a browser wants before it plays sound.
for (const kind of ["pointerup", "keyup"]) {
  addEventListener(kind, () => {
    if ((blocked || held()) && playing) run();
  });
}

requestAnimationFrame(tick);
