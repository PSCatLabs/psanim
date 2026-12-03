// <psanim-player>'s src attribute in Node, with fetches the test controls:
//   node --test web/test/*.test.mjs   (crates/psanim/tests/web.rs runs it)
import test from "node:test";
import assert from "node:assert/strict";
import { env, settle } from "./dom.mjs";

const { PsAnimPlayer } = await import("../player.js");

/** A fetch of `url` that answers only when the test says. */
function held(url) {
  let answer;
  const gate = new Promise((r) => { answer = r; });
  env.fetches.set(url, () => gate);
  return {
    text: (body) => answer({ ok: true, status: 200, text: async () => body }),
    fail: (status) => answer({ ok: false, status }),
  };
}

test("a late response for an earlier src does not replace the current one (#230)", async () => {
  const p = new PsAnimPlayer();
  const a = held("A.ps");
  const b = held("B.ps");
  p.setAttribute("src", "A.ps");
  p.setAttribute("src", "B.ps");
  b.text("% movie B");
  await settle();
  assert.equal(p.source, "% movie B");
  a.text("% movie A");
  await settle();
  assert.equal(p.source, "% movie B", "A's response came after B was asked for");
});

test("a late failure for an earlier src shows no error over the current one", async () => {
  const p = new PsAnimPlayer();
  const a = held("A2.ps");
  const b = held("B2.ps");
  p.setAttribute("src", "A2.ps");
  p.setAttribute("src", "B2.ps");
  b.text("% movie B");
  await settle();
  a.fail(404);
  await settle();
  assert.ok(!p.err.textContent.includes("A2.ps"), p.err.textContent);
  assert.ok(!p.listeners.some((e) => e.detail?.message?.includes("A2.ps")));
});

test("setting source supersedes a src fetch still in flight", async () => {
  const p = new PsAnimPlayer();
  const a = held("A3.ps");
  p.setAttribute("src", "A3.ps");
  p.source = "% set directly";
  a.text("% movie A");
  await settle();
  assert.equal(p.source, "% set directly");
});
