// audio-context.js: the page's one AudioContext, shared by every widget that
// listens (audio-feed.js) and every widget that sounds (sound-out.js). A
// module of its own so that a widget that only sounds loads none of the
// listening code.

let shared = null;

/** The page's AudioContext, made on first use (one for every feed and every
 * sound out: an element's source node belongs to one context for good). */
export function audioContext() {
  shared ??= new AudioContext({ latencyHint: "interactive" });
  return shared;
}

/** The page's AudioContext if one was made, else null. */
export function existingAudioContext() {
  return shared;
}
