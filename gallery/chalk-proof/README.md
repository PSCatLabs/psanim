# Chalk Proof

A 37 second film (1280x720, 30 fps, 1110 frames): Pythagoras proved on a
green chalkboard. A square of side a + b is drawn, a tilted square of
side c inside it, and the four triangles left over are shaded. Then the
area is written two ways, 2ab is struck from both sides, the result is
boxed and signed Q.E.D. A stick of chalk follows the writing.

## PSCat's chalk, animated

The board, the chalk and the formulas come from PSCat's libraries,
unchanged: `dcboard` (the green board with its haze, eraser swipes and
last lecture's ghost), `dcchalk` (a stroke that lands heavy, tires and
sheds dust), `sgpath` (single-stroke handwriting) and `mkpath` /
`mkalign` (a TeX subset laid out as stroke paths). What psanim adds is
time:

- **Persistent canvas.** The board is painted once, on frame 0. Each
  frame adds only the chalk laid down since the last one, so each
  stroke is paid for about once.
- **Strokes as data.** In setup every path is split into its subpaths,
  one per stroke, measured with `pathlength`, and scheduled end to end
  at a writing speed with a 0.05 s lift between strokes.
- **A stroke across frames.** A stroke that is partly written in a
  frame is drawn whole, clipped to a fat outline (`trimpath`,
  `strokepath clip`) of the part covered in that frame. `dcchalk` is
  seeded per stroke, so the pieces drawn by successive frames are parts
  of the same stroke and join exactly. The stroke is drawn inside
  `cachedlayer`, keyed by its seed: its chalk is built once, on its first
  frame, and later frames put those pixels down through their own clip
  (#171).
- **Hatching with the side of the stick.** The shading uses `/Tilt` and
  `/Side`, so a stripe is a broad grainy mark rather than a line. Its
  ends are pulled in from the sides of the triangle by more than the
  mark's half width, so it stays inside the lines; the stripes start about
  a fifth of the way out from the corner, so the shortest is still a
  stripe after that and not a stub. `/Twice` (the
  film's own key, which `dcchalk` ignores) draws it a second time under
  another seed, which fills the gaps one pass leaves. The tilted square's
  sides use a steady hand (`/Hand 0.15`), so they stay straight.
- **`overlay`** draws the stick of chalk at the writing point, in the
  colour in use, moving to the next stroke during a lift. It is shown
  and never kept.

Chalk is expensive (it is thousands of small fills), and the canvas
persists, so the film renders in order on one thread: about ten seconds
of drawing since `cachedlayer`, about half a minute before it.

## Render

```sh
psanim check  gallery/chalk-proof/chalk-proof.ps
psanim frame  gallery/chalk-proof/chalk-proof.ps --at 36.5 -o board.png
psanim render gallery/chalk-proof/chalk-proof.ps -o chalk-proof.mp4
```
