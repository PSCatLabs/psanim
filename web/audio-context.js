// audio-context.js: the page's one AudioContext, shared by every widget that
// listens (audio-feed.js) and every widget that sounds (sound-out.js). A
// module of its own so that a widget that only sounds loads none of the
// listening code.
//
// It is kept in a slot on globalThis, not in this module, so that widget.js
// (through widget-core.js) can make it within the page's first gesture before this module has loaded
// (Safari lets a context start only within one, #579), and so that two
// copies of psanim on one page still share one context. widget.js makes it
// with the same options (CONTEXT_OPTIONS in widget-core.js, whose
// resumePageContext widget.js and player.js call).

/** The slot on globalThis that holds the page's AudioContext. */
export const CONTEXT_SLOT = Symbol.for("psanim.audioContext");

/** The page's AudioContext, made on first use (one for every feed and every
 * sound out: an element's source node belongs to one context for good). */
export function audioContext() {
  globalThis[CONTEXT_SLOT] ??= new AudioContext({ latencyHint: "interactive" });
  return globalThis[CONTEXT_SLOT];
}
