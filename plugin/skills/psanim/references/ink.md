# Ink: marks with a hand in them, and PSCat's media over time

```postscript partial
/pkink use                       % loads pkstage
(lib/artkit.ps) run (lib/paintkit.ps) run     % PSCat's own media, when wanted
```

Scene bodies below run on a 640x360 canvas, 4 seconds, libraries loaded.
`psanim api pkink` lists every word. For the media themselves
(watercolour, oil, chalk, charcoal, hatching, handwriting) see the
`psart` skill: everything it describes works inside a scene, and
[modes.md](modes.md) covers the persistent canvas that paintings want.

## A stroke with a shape

`[w ...] taperpath` turns the current path into the outline of a stroke
whose width follows the list along its length; `brushstroke` fills it.
`[0 9 0]` is a brush mark, `[14 0]` a comet, `[2 10 3 8 0]` an uneven
hand. Trim first and the mark draws itself.

```postscript
ground /fg ink
newpath 60 120 moveto 200 330 420 20 580 240 curveto
0  0.3 2.5 /cubic-inout tween trimpath
[ 1 12 4 10 0 ] brushstroke
```

## Anything, drawn on by a pen

`u width { ... } revealalong` runs a body clipped to a band along the
first `u` of the current path. The body draws a whole mark in any medium
(a paintkit stroke, a hatched ribbon, a gradient) and only the
part the pen has reached shows. This is how a textured stroke that
cannot be trimmed (a paint stroke) is made to draw itself. Chalk,
crayon and charcoal can do better: they grow (below).

```postscript
ground
newpath 70 180 moveto 220 300 400 60 570 180 curveto
0.3 3 /cubic-inout tween 46 {
  % the "medium": a ribbon of fine hatching along the same curve
  /accent ink 1.2 setlinewidth
  0 1 60 { /i exch def
    newpath 70 180 moveto 220 300 400 60 570 180 curveto
    i 60 div pathpoint /a exch def /y exch def /x exch def newpath
    gsave x y translate a 62 add rotate -22 0 moveto 22 0 lineto stroke grestore
  } for
} revealalong
```

With paintkit, put the brush call in the body and make it the same
stroke on every frame: `N srand` immediately before the call pins every
paint preset. `/Seed` is ignored by the presets that draw from `rand`
(the brushes); it pins only `pkwash` and `pkpaper`.

Dry media (chalk, crayon, charcoal, drykit's `dkstroke`) do not need a
clip: they grow. See the next section.

### Build the texture once: `cachedlayer`

A body that draws a whole textured stroke is built again on every frame
for the sliver the clip lets through: a chalk or paint stroke revealed
over a second costs thirty strokes. `key { ... } cachedlayer` draws the
body once on a layer of its own (with no clip), keeps its pixels, and
puts them down through the clip in force; later calls with the same key
only put the pixels down. Put it inside the reveal, around the drawing:

```postscript
ground
newpath 70 180 moveto 220 300 400 60 570 180 curveto
0.3 3 /cubic-inout tween 46 {
  /ribbon {
    /accent ink 1.2 setlinewidth
    0 1 60 { /i exch def
      newpath 70 180 moveto 220 300 400 60 570 180 curveto
      i 60 div pathpoint /a exch def /y exch def /x exch def newpath
      gsave x y translate a 62 add rotate -22 0 moveto 22 0 lineto stroke grestore
    } for
  } cachedlayer
} revealalong
```

- **The key names the picture.** Everything the body draws from that
  differs between strokes goes in it: `[/stroke 3]`, the stroke's index
  and seed. The graphics state the body inherits (CTM, colour, alpha,
  line width, dash, font ...), the time scope's length and the component
  instance are added for you, so a stroke under a moving camera is drawn
  again each frame (still correct, just not faster). `psanim check` draws
  the body on every call and fails if one key gave two pictures. That
  makes the frame timings `check` prints for a film that uses
  `cachedlayer` uncached: the body is built on every frame, as if the
  word were not there. Time such a film with `psanim bench`, which keeps
  the pictures.
- **The body must not depend on the moment.** One that reads the clock, a
  signal or `rand` is drawn every time and never kept. It starts with no
  current path, forgets what it defines, must leave the operand and
  dictionary stacks as it found them, and prints only when it is drawn. Seed paintkit
  with `N srand` before the brush (above) and that seed is the key.
- **Not byte for byte the same as drawing directly.** The body is drawn
  on a transparent layer, then put down: translucent marks (chalk,
  watercolour) round differently from marks laid straight on the canvas,
  by a few levels where they overlap. A frame is the same however it is
  reached (played, sought, on any thread, kept or not).
- Each movie keeps up to 64 MiB of pixels, least recently used out first.

## Dry media: grow the stroke itself

`dcchalk`, `dkstroke`, `dycrayon` and `dhstroke` take `/From` and `/To`
(0 to 1, along each subpath). Since PSCat 0.8.0, `/From 0 /To u` with a
growing `u` is exact: the part already drawn keeps every pixel from
frame to frame (only the last dozen widths or so behind the tip move), and
`/To 1` is the whole stroke. The stroke lands, tires and lifts where
the whole one does, which a clip over a whole stroke cannot show.

```postscript
%!PS
<< /Size [640 360] /Duration 3 /FPS 30 /Background [0.17 0.25 0.21] >> animation
(lib/artkit.ps) run (lib/paintkit.ps) run (lib/drykit.ps) run
(lib/handscript.ps) run (lib/strokeglyphs.ps) run (lib/drychalk.ps) run
<< /Surface /greenboard >> dksurface
/scene {
  /white dcchalkcolor
  newpath 140 120 moveto 260 260 380 80 500 230 curveto
  << /Width 4 /Hand 0.6 /From 0 /To 0.1 2.5 /linear tween >> dcchalk
} def
```

- **Grow from 0, never in pieces.** Drawing `/From prev /To now` each
  frame onto a kept canvas is not exact: each piece's round end is
  painted again by the next ones, and the anti-aliased clip gains
  coverage on every repaint. PSCat measured the ink of such a stroke
  against the whole one at 1.001 to 1.006 times at the default touch,
  1.09 to 1.32 at `/Touch 0.5` and about 1.85 at `/Touch 0.3` for 300
  pieces (PSCatLabs/pscat#1487).
- **One stroke, one subpath.** `/From` and `/To` cut every subpath of
  the path at once, so `/To 0.5` on a word grows all its letters
  together. To write in order, split the path into subpaths
  (`pathforall`) and give each its own times. `/Corners /separate` cuts
  a box into four strokes that also grow together: draw each side as
  its own path.
- **Seeds.** The stroking words (`dcchalk`, `dkstroke`, `dycrayon`,
  `dhstroke`) take nothing from your `rand`: with no `/Seed` a stroke's
  texture is seeded from its first point's position on the canvas, so
  a stroke drawn alone is the same as in a whole board drawn at once.
  With `/Seed` each subpath's seed comes from it and the subpath's
  index (`dcchalk`: `Seed + 7919 i`), so splitting a path changes the
  seeds: leave it out, or give each stroke its own. `sgpath` and
  `mkpath` take their jitter from their own `/Seed`. drycrayon's path
  builders (`dywobble`, `dyscribble`, `dyloop` ...) do draw from
  artkit's `frnd`: build those paths in setup, or `N srand` first.
- **Cost.** A grown part costs about its share of the stroke's ink,
  plus working out the whole stroke's profile. One stroke a frame is
  cheap; a whole board redrawn every frame is not (seconds a frame).

## Painting over time: `paintplan`

A painting or a board is a list of strokes, each painted over a stretch
of time onto a persistent canvas (modes.md). `paintplan` takes the list
and does the bookkeeping, which is easy to get wrong by hand:

- **Each stroke is kept once, whole,** in `scene`, on the step that
  reaches its end (`plan paintkept`). Chalk, washes and dry brush are
  not opaque: a stroke regrown on the kept canvas every frame is laid
  down again each time (on the Chalk Lecture film, 5.8% more ink and up
  to 63 levels off), and built from pieces (`/From prev /To now`) it
  gains ink at its joins, 1.09 to 1.85 times at a light `/Touch`
  (PSCatLabs/pscat#1487).
- **Until then it is regrown from nothing in `overlay`** (`plan
  paintlive`), which is shown and never kept, so the growing stroke costs
  one stroke a frame and the kept canvas stays exact.
- **By step number, at any rate.** The scene steps at the declared FPS
  whatever `--fps` the film is rendered at, while the overlay runs at the
  output's; the plan counts the scene's own steps (`stepnow`, `stepat`),
  so a stroke is kept on exactly one step and shown in the overlay on
  every frame before it: it never vanishes for a frame, and seeking
  (`psanim frame --at`) gives the frame playing gives.
- **No accumulation.** The last frame is the board painted in one go
  (`plan paintall`) to the pixel; the strokes are kept in the order they
  end, and the overlay draws those in progress in the same order.

```postscript
%!PS
<< /Size [640 360] /Duration 4 /FPS 30 /Persist true /Background [0.17 0.25 0.21] >> animation
(lib/artkit.ps) run (lib/paintkit.ps) run (lib/drykit.ps) run
(lib/handscript.ps) run (lib/strokeglyphs.ps) run (lib/drychalk.ps) run
/pkink use
<< /Surface /greenboard >> dksurface
/chalk { % u ->   the stroke (its path is current) grown to u
  /ch-u exch def
  /white dcchalkcolor << /Width 4 /Hand 0.6 /From 0 /To ch-u >> dcchalk
} def
/plan [
  << /At 0.1 /For 1.3 /Path { 100 120 moveto 540 130 lineto } /Paint /chalk load >>
  << /At 1.6 /For 1.6 /Path { 320 200 80 270 630 arc } /Paint /chalk load /Ease /sine-inout >>
] paintplan def
/scene { plan paintkept } def        % kept: each stroke once, whole, when it is done
/overlay {                           % shown: the strokes in progress, and the chalk's tip
  plan paintlive
  plan painttip { pop pop 1 0.9 0.6 setrgbcolor 4 0 360 arc fill } if
} def
```

A stroke is a dictionary:

| key | | |
|---|---|---|
| `/At` | seconds | when it starts (movie time); without it, when the stroke before it in the list ends |
| `/For` or `/Until` | seconds | how long it takes, or when it ends |
| `/Paint` | `u -> -` | draws the stroke as far as `u`; `1` is the stroke finished, and what is kept |
| `/Kind` | `/along` (default) | `/Path { ... }` builds its path, which is the current path when `/Paint` runs: `/From 0 /To u` grows a dry medium. With `/Reveal w` the library shows it through a band `w` wide along the path instead (a paint stroke that cannot grow), and `/Paint` gets 1 |
| | `/sweep` | `/Across [a b]`: a front moves from a to b (across x, or up y with `/Axis /y`) and `/Paint` (given 1) shows behind it: a wash crossing the page |
| | `/soak` | `/Passes n`: n passes laid one over another, evenly over its time, `/Paint` given (k+1)/n for pass k: a bloom that soaks outward, a glaze built up |
| `/Write` | strokes | instead of `/Path`: many strokes from `capture`, one after another, with `/Speed` and `/Lift` (below) |
| `/Seed` | integer | given to `srand` just before `/Path` and `/Paint` (pass k of a soak: Seed + k), which pins every paintkit preset; default the stroke's index + 1. pkwash and pkpaper take their own `/Seed` |
| `/Ease` | name or `{ u -> u }` | paces an `/along` or a `/sweep` |
| `/Cache` | a name (or string, number, array) | an `/along` with `/Reveal`, or a `/sweep`: the whole stroke is drawn once with `cachedlayer`, keyed `[c k]` (`k` the stroke's index), and its pixels put down through the band or the front from then on |
| lower case | anything | yours, kept: `plan /Strokes get k get /colour get` |

A number between two strokes in the list is a pause, in seconds.

`plan painttip` leaves `x y angle k true` while a stroke is being drawn
(the tip on its path, or the middle of a sweep's front; `k` its index)
and `false` between strokes: a brush cursor in `overlay`. Errors name
the entry in the list (counting from 0) and the field: `paintplan: stroke 3: /For
is 0: how long the stroke takes, in seconds, more than 0`.

- **`/Paint 1` must be where `/Paint u` was heading.** The overlay shows
  `/Paint u` and the kept canvas gets `/Paint 1`; if they disagree the
  stroke jumps when it is kept. Dry media grown with `/To u` agree to the
  pixel; `trimpath` on a curve does not quite (pitfalls.md).
- **The procedures run with no dictionary of the library's open**, in
  their own `gsave`, after `newpath` (an `/along`: after its `/Path`),
  and must take `u` and leave nothing: one that does not is named.
- **Cost.** A frame pays for the strokes in progress, each drawn whole
  up to `u`, and for the units kept on its step; finished strokes cost
  nothing. Choosing them is a binary search and a pass over the plan's
  times, native.
- **`/Cache` for a stroke shown through a band or a front.** Its `/Paint`
  is given 1 every frame, so the same whole stroke is built every frame
  for the part that shows. With `/Cache /myplan` it is built once and
  kept as pixels (`cachedlayer`, above), live, kept and in `paintall`
  alike, so the last frame is still the board painted in one go. On Evening
  Harbour the mean frame went from 13.4 ms to 0.8 ms (`psanim bench`). The cost: a stroke put down
  from a layer rounds a few levels differently from one drawn straight
  on the canvas (a visible change to review, not a byte-identical one),
  and rand is where it was before the stroke's `/Paint`, not after.
  Give each plan in a movie its own name: the key is that name and the
  stroke's index.
- In a pure movie the same calls work, at the cost of repainting every
  finished stroke each frame: call `paintkept` then `paintlive` in
  `scene`. So does a component (components.md): its plan runs on its
  own clock, delayed, sped up or looping. A component has no kept
  canvas, so placed in a persistent movie it belongs in `overlay`; in
  the scene `paintkept` refuses.

`gallery/directions/` (a map drawn and lettered with a pen, from `capture`
and `/Write`), `gallery/chalk-lecture/` (265 strokes of chalk in a hand's order) and
`gallery/evening-harbour/` (56 strokes of gouache: broad bands, sweeps, soaks, liner) are written this way.

A straight sweep and a bloom no longer need the tricks they did by hand
(the front on whole pixels, a dozen faint whole passes): a sweep in
progress is shown, not kept, and kept whole once; a soak is its passes.

## Writing: `capture`, a speed and a pen

Handwriting, a formula, a diagram: many strokes, each as long as its line
at the speed of a hand. `capture` takes the current path as strokes, one
for each `moveto`, each with its length; a `paintplan` entry writes them
one after another, given `/Write` and a `/Speed`.

```postscript
%!PS
/pkink use
(lib/handscript.ps) run (lib/strokeglyphs.ps) run
/heading newpath (a right angle) 60 280 << /Size 40 /Seed 2 >> sgpath capture def
/corner newpath 80 60 moveto 80 210 lineto 330 60 moveto 80 60 lineto capture def
/line { % u ->   the stroke (its path is current), as far as u
  0 exch trimpath 0.15 0.2 0.35 setrgbcolor 3 setlinewidth 1 setlinecap 1 setlinejoin stroke
} def
/plan [
  0.4 << /Write heading /Speed 420 /Paint /line load >>
  0.6 << /Write corner  /Speed 260 /Lift 0.2 /Paint /line load >>
  1.2                                            % a hold at the end
] paintplan def
<< /Size [640 360] /FPS 30 /Persist true /Background [0.97 0.96 0.92]
   /Duration plan /End get >> animation          % as long as its writing
/pen { % x y down ->
  { 0 } { 5 } ifelse add                         % lifted, a little higher
  gsave translate 0.8 0.35 0.2 setrgbcolor
  newpath 0 0 moveto 9 24 lineto 17 19 lineto closepath fill grestore
} def
/scene { plan paintkept } def
/overlay { plan paintlive plan paintpen { exch pop pen } if } def
```

- **In setup, once.** `capture` measures and `paintplan` times; a frame
  only looks up the strokes in progress. The film has the same length at
  every output size. The strokes' own times move with it in about the
  sixth digit (Directions' `/End`, 43.439 s, by 0.00007 s between
  `--scale 0.25` and 1), so a stroke that ends exactly on a frame boundary
  can finish a frame earlier or later at another size. Both work before
  `animation`, which is how `/Duration` can come from `/End`: then the
  `use`, the lettering and the plan belong above it.
- **Pace.** `/Speed` is in the path's units a second, and longer strokes
  take longer, as by hand. Lettering reads as writing at 6 to 10 times its
  `/Size` a second, the lines of a diagram at 500 to 700. `/For 3` or `/Until 8` in its
  place fits the writing into a time, for a voice or a beat. Each stroke
  goes at an even speed; `/Ease { dup /smooth ease 0.4 mul exch 0.6 mul add }`
  slows every stroke a little at its own two ends, which long lines want.
- **Lifts and pauses.** `/Lift` (0.05) is the seconds between two strokes,
  and between two entries. In a drawing whose strokes are far apart the
  pen would cross the page in a frame or two: `/Lift [0.05 2500]` adds the
  time the way takes at 2500 units a second. No stroke takes less than
  `/Least` (0.04 s: at 25 frames a second or more a dot gets a frame of its
  own, with the pen on it; at fewer, give a frame's length).
  A number in the list is the whole gap instead: leave one after each idea.
- **The pen.** `plan paintpen` gives `x y k down true` from the start of
  the first stroke to the end of the last, on its way to the next stroke
  while it is up (`painttip` is `false` there, so a pen drawn with it
  blinks at every lift). `k` finds the stroke: `plan /Strokes get k get
  /colour get`. Before the first stroke and after the last it is `false`:
  bring the pen in to the first stroke's `/First` point and take it away
  from the last one's `/Last`, by their `/At` and `/Until`
  (`gallery/directions/` does, and changes pens the same way).
- **A pen's lines, not outlines.** PSCat's `(text) x y << /Size 40 /Seed 2
  >> sgpath` (letters, from the left end of the baseline; also `/Slant`
  degrees, and `/Jitter`, 0.016 of the size) and `mkpath` (TeX) are single
  lines; `psanim api` does not list PSCat's words. To centre a word, build
  it at 0 0, take its `pathbbox`, and build it again in its place. `(text) false charpath capture` works, but a font's
  letters are outlines: each edge is a closed ring, and the pen traces
  round them. Written that way, keep `/Paint` a thin line.
- **Strokes are data.** They come in the order the path was built; reverse
  or sort them, join two `capture`s, or change a `/Length` to make one
  stroke slower. Lower-case keys put into a stroke are kept in the plan.
- `capture` takes the path, so the next word starts clean. Paths are in
  the coordinates in force: capture and paint under the same transform.

## Soft and ragged edges

A clip cuts hard, and a wash revealed by a moving rectangle reads as a
scanner, not a brush. `spec proc softclip` draws `proc` through the
current path with a soft edge: `spec` is a feather (the width, in canvas
units, over which the edge goes from nothing to full, centred on the
path), or `<< /Feather f /Ragged r /Seed n /Outside bool >>`. `/Ragged`
moves the edge by up to `r` with a noise fixed to the canvas, so a
moving front changes shape as it goes, like paint finding the paper.

```postscript
0.955 0.94 0.90 backdrop
% two washes revealed by a soft, ragged front moving left to right
/front 0.2 3.2 /sine-inout tween -40 700 between def
newpath -40 -40 moveto front -40 lineto front 400 lineto -40 400 lineto closepath
<< /Feather 20 /Ragged 14 /Seed 7 >> {
  0.50 0.58 0.64 setrgbcolor 0.6 setalpha
  newpath 0 120 moveto 170 280 330 150 640 250 curveto 640 0 lineto 0 0 lineto closepath fill
  0.26 0.33 0.40 setrgbcolor 0.7 setalpha
  newpath 0 0 moveto 0 90 lineto 260 50 420 170 640 100 curveto 640 0 lineto closepath fill
} softclip
```

With `/Ragged` and no `/Feather` the edge stays whole pixels: slivers
revealed one after another (a persistent canvas painting only what the
front crossed this frame) meet without a seam or a doubled line, as long
as every sliver uses the same `/Ragged` and `/Seed` and its straight
edges fall on whole pixels.

The same edge elsewhere:

- `spotlight` takes a dictionary for a soft edge round its boxes:
  `box << /Amount 0.6 /Feather 30 >> spotlight`.
- A reel or a storyboard has `/softwipe-left`, `/softwipe-right`,
  `/softwipe-up` and `/softwipe-down`: the wipes with a feathered edge.
- A motion of your own fades a wipe's edge with `/feather`, in canvas
  units; the wipe is still gone at 0 and whole at 1:

```postscript
motions /softreveal { /u exch def << /wipe [0 0 u 1] /feather 60 >> } put
ground /fg ink /title 48 face
0.3 [/softreveal 1.6] { 60 160 moveto (A soft entrance) show } enters
```

## A shape that unrolls

`u anchor straightenpath` unbends the current path while keeping its
length, which `morphpath` does not: an arc becomes a strip of the same
length, a circumference is laid out flat. `anchor` is the point (0..1
along) that stays put.

```postscript
ground
/u 0.5 3 /cubic-inout tween def
0 1 5 { /i exch def
  /r 30 i 18 mul add def
  i 6 div 0.6 1 sethsbcolor 14 setlinewidth
  % each ring is cut at the top and opens about its lowest point
  newpath 320 250 r 90 450 arc  u 0.5 straightenpath stroke
} for
```

## Radial repetition, gradients, an uneven hand

```postscript
canvasbox /bg /surface 90 boxgradient
gsave 320 180 translate
  0 4 /linear tween 30 mul rotate
  12 { /i exch def
    i 12 div 0.6 1 sethsbcolor
    newpath 40 0 moveto 70 30 110 -30 150 0 curveto [ 0 10 0 ] brushstroke
  } around
grestore
/fg ink 0 1 9 { /i exch def
  60 i 56 mul add 40  i 6 jitter 3 -1 roll add 3 1 roll add exch  5 disc
} for
```

- `n { } around` runs the body n times, each turned 360/n further, with
  the copy's index on the stack.
- `box c0 c1 angle boxgradient` fills a box between two colours (roles
  or `[r g b]`).
- `key amount jitter` gives a small steady `dx dy`, the same for the
  same key on every frame: hand-set unevenness that does not flicker.

## Media and motion together

The libraries compose with PSCat's media in two ways.

- **In a pure movie**, a painted or drawn element is a procedure like any
  other: give it to `enters`, `kinetic`'s cousins, `revealalong`. Cost is
  the medium's, per frame, so keep painted areas small or few.
- **In a persistent movie** (`/Persist true`) the canvas accumulates, so
  each frame paints only what is new, and motion-graphics elements that
  must not stay (a caption, a pointer, a moving highlight) go in
  `overlay`. See modes.md.
