# What goes wrong, and why

## The frame is blank

`psanim check` says so before you look. Usual causes, most likely first:

- **Colour equals the background.** Every frame starts with the default
  colour, black, and the default `/Background` is black. Set a colour.
- **Off the canvas.** Coordinates are in `/Size` units, origin bottom
  left, y up. `psanim frame --json` reports the bounding box of what was
  drawn (`stats.bbox`, in pixels, y down).
- **The window is closed.** `a b { } during` draws nothing outside
  `a..b`. A sequence or reel shorter than `/Duration` leaves the tail
  empty: set `/Duration film reelduration`.
- **A tween is at 0.** `u 0 0 between`-style mistakes: a scale of 0, an
  alpha of 0, `0 0 trimpath`.

## It errors on some frames only

That is normal for a time-dependent program: a branch only taken after
t = 3. The error names the frame, and each of your procedures that was
running with the line it is on (`in petal (line 14): ...`); reproduce it
with `psanim frame movie.ps --frame N`. Run `psanim check --all` (every frame, small) before a long
render.

## `invalidfont`

Nothing selected a font *in this frame*. Graphics state does not carry
from setup or from the previous frame. Put `findfont scalefont setfont`
in the scene (it is cheap: fonts are cached).

## `nocurrentpoint`

`show`, `lineto`, `rlineto`, `curveto` need a `moveto` first; every frame
starts with an empty path. Also: `grestore` and `stroke`/`fill` discard
the path. To use a path twice, `gsave fill grestore stroke`.

## A shape I did not draw gets filled

`clip` does not clear the path. After `x y r 0 360 arc clip`, the circle
is still the current path and the next `fill` paints it too. Write
`clip newpath`. Likewise `gsave ... grestore` restores the path that was
current at the `gsave`.

The same goes for artkit's `gradfill`: it paints the current path with a
gradient and leaves the path in place. Follow it with `newpath`, or the
next small `fill` repaints the whole gradient area in a flat colour.

## Things inside `faded` come out fainter than expected

The current `setalpha` applies to what is painted inside a layer, and
then the layer's own opacity applies to the result. `0.5 setalpha` before
`0.8 { ... } faded` gives 0.4. Set `1 setalpha` before a layer unless you
mean it. A component you `place` in there is fainter in the same way, all
of it alike.

## `faded` versus a transparency group, and what must not go inside one

PSCat has its own group opacity: `<< /Alpha 0.5 >> begingroup ... endgroup`
draws everything inside opaque on a layer of its own and composites it
once, so where two shapes inside overlap the overlap is no darker. That
is what `0.5 { ... } faded` does too, and on psanim's pixels the two agree
to one level in 255. Either works for a fade; the group can also set
`/Blend /Multiply` and nests 64 deep (psanim's layers, 16). `faded` is
cheaper per frame (about half the time for a full-canvas fade, measured
in `docs/benchmarks.md`) and is what `blurred`, `glowing` and the motions
are made of. To fade a group in, tween its `/Alpha`.

```postscript
<< /Alpha 0 1.5 /sine-inout tween >> begingroup
  1 0.3 0.2 setrgbcolor 260 180 80 0 360 arc fill
  0.2 0.5 1 setrgbcolor 380 180 80 0 360 arc fill   % the overlap is no darker
endgroup
```

A group may go inside any psanim layer or motion body. **Most psanim
layers cannot go inside a group**: `blurred`, `glowing`, `beginlayer`,
`blended` with `/add` or `/screen`, the pixel effects (`blurlayer`,
`glowlayer`, `vignette`, `filmgrain`) and a motion while it moves all
draw on a layer of their own by swapping the canvas, and inside a group
the program is painting on the group's layer, which psanim cannot reach.
They stop the frame with `groupnesting`, naming the word. `faded` and
`blended` with `/normal` or `/multiply` do work inside a group: there
they run as a group of their own. Put the group inside the layer:

```postscript partial
<< >> begingroup 6 1 { petals } glowing endgroup                     % groupnesting
6 1 { << /Alpha 0.6 >> begingroup petals endgroup } glowing          % right
<< >> begingroup 0.5 { petals } faded endgroup                       % works: a group in a group
<< /Alpha 0.5 >> begingroup petals endgroup                          % the same, cheaper
<< >> begingroup 1 [/rise 0.8] { petals } enters endgroup            % groupnesting while it moves
1 [/rise 0.8] { << /Alpha 0.6 >> begingroup petals endgroup } enters % right
```

Every `begingroup` needs its `endgroup` in the same procedure: inside a
layer's body (`faded`, `blurred`, a motion's), a group must close before
the body ends (`groupnesting`), and a frame must not end with one open
(`unclosedgroup`). An error caught with `stopped` does not close a group
the failing code opened, any more than it closes a `gsave`, unless that
code is the body of one of psanim's words (a motion, a time word such as
`during`, a layer word such as `faded`, `within`, `onplane`) or the setup or
scene of a component: the word closes what its body left open before the
`stopped` sees the error.

## `stackunderflow` in a combinator

Operands in the wrong order. The procedure is always last:

```postscript partial
0 2 { ... } during          % not  { ... } 0 2 during
3 0.1 { ... } staggered     % index, gap, body
0.5 { ... } faded           % alpha, body
6 0.8 { ... } glowing       % radius, strength, body
```

`psanim api NAME` prints the order. A word of psanim's that found too few
operands is named with what it takes, wherever in it that came out:

```
stackunderflow in `waffle`
hint: `waffle` found too few operands. It is called as `[ v ... ] box opts  waffle  -`: ...
```

## `scene` left N operands on the stack

Something pushed a value nothing consumed. The error lists the values,
which usually identifies the line: a number computed and not used, a
procedure name written `/name` where `name` was meant, an operator given
one operand too many. (One operand too few is a `stackunderflow`.) Bodies
of loops and combinators must be stack-neutral too.

When one of your own procedures returned the value, the message names it,
and the outermost procedure the value came back out of:

```
`scene` left 1 operand on the stack; `label` returned with 1 more operand than it was called with (called from `drawall`)
```

No name means the scene or step pushed it itself, or it came from a
procedure defined inside a dictionary, a component, or during the frame.

`arc` takes 5 operands, `x y r ang1 ang2`; PSCat artkit's `ellipsearc`
takes 6, `cx cy rx ry a1 a2`. Code ported from one to the other draws in
the wrong place and leaves a value behind:

```postscript partial
58 52 24 24 60 200 arc      % wrong: an arc about (52, 24), and 58 is left
58 52 24 60 200 arc         % the arc that was meant
```

Setup (the top level) is not a frame: what it leaves is dropped, and only
`psanim check` and `frame` say so (`setup left N operands on the stack`). A `clear`
or `cleartomark` after a leak hides it from both.

## The value is right at the top level and wrong inside a scope

`now`, `tween`, `keyframes` and `progress` read the innermost time scope.
A procedure that computes a film-wide value (the sun's height, a camera
position) gives a different answer when called inside `during` or
`sequence`. Wrap its body in `{ ... } globally`, or pass `globaltime` to
`keyat`.

## I cannot see what a value is

Print it. `now ==`, `x y pstack`, `(reached here) =` in setup or in the
scene are shown by `psanim frame` (on stderr) and `psanim check`, and are
in `--json` output as `printed`. Remove them before the final render.
Only the first 64 KB is kept: a line `[output truncated at 64 KB]` ends the
text, and `--json` has `"output_truncated": true`. Print less (one value
per frame, or `frame 0 eq { ... } if`).

## An option does nothing

A library word passes over a key it does not know, and draws:
`[1 2] << /Colour (red) >> bars` is not red. `check` names the key and the
nearest one the word takes, and a value outside a fixed list (`/Align /centre`); `render` says
nothing. `psanim api bars` lists what the word takes.

## A name I defined has the wrong value

- **In the scene, `def` is per frame.** `/x x 1 add def` in `scene` does
  not accumulate: the VM is rolled back before every frame. Compute from
  `now`, or make the movie stateful (see modes.md).
- **Nested procedures share names.** `/i exch def` in a loop that calls a
  procedure which also does `/i exch def` clobbers the outer `i`. Open a
  dictionary: `/myproc { 6 dict begin ... end } def`. (The body of a
  psanim combinator may `def` freely; the engine's own procedures never
  open a dictionary around it.)
- **A local dictionary and `exit`/errors.** If a body leaves a `begin`
  open, the next frame still starts clean, but later lookups in *this*
  frame resolve in the stale dictionary.

## A frame depends on the frames rendered before it (strings)

Every frame starts with a `restore`, which rolls back arrays, dictionaries
and names, **but not the contents of a string**. A scene that `put`s into
a string made in setup (a buffer, a text it edits in place) changes that
string for every later frame. The picture then depends on which frames
were rendered before: a parallel render differs from a serial one, and
`psanim frame --at 5` differs from frame 150 of the full render.
`psanim check` reports it, naming the string
("a frame wrote into a string made in setup: `buf`").

```postscript partial
/buf 16 string def              % setup
/scene { buf 0 now cvi put  ... } def                         % wrong: the write stays
/scene { /buf buf dup length string copy def
         buf 0 now cvi put  ... } def                         % right: a copy that is the frame's own
```

Copy the string inside the scene (`s dup length string copy` makes a new
one) or build the string there. Reading a setup string is fine; so is
`def`ing a new string in the scene (that is rolled back). The same goes
for a string held in an array or a dictionary made in setup: `check`
looks inside them. It does not look inside a procedure body, so a literal
`(abc)` written into by the scene is not caught.

Stateful and persistent movies keep their state on purpose, and `check`
does not report this for them; but they should still not keep state in a
string, because seeking back replays ticks over a string that did not
roll back (modes.md).

## A name I defined broke something else

`/width 300 def`, `/frame { ... } def`, `/span ... def`, `/dt ... def`
shadow psanim's own words for the rest of the program; `/index`, `/add`,
`/count`, `/copy` shadow PostScript's. Prefix your names (`/bar-w`,
`/cardframe`). psanim's own procedures are bound and keep working, but
your code that expected the original will not. When such a name stands in the
line that failed, the hint says "This movie redefines `sub` (line 19)": a
fact, which may or may not be the cause.

It goes the other way too: a name you defined **above** `/pkchart use` is
the library's after it, if the library has a word of that name (`/ruler`,
`/ink`, `/node`). So load the libraries first and define your names after.
`check` has a warning of it, and an error in such a movie says it in its
hint. A release adds words: in this order, a new one does not take the place
of yours.

## The motion pops

- An object appears at full size: animate its entry (`0 0.4 /back-out
  tween` on scale, or `faded`).
- Two adjacent `during` windows compute a value differently at the
  boundary. Make the end of one equal the start of the next, or use one
  `keyframes` track across both.
- `check` reports an abrupt change with the frame number and, for a local
  one, where on the canvas (in canvas units). It compares each tile of
  the preview with the same tile in the frame pairs either side, so a
  small element that appears or vanishes in a busy frame is caught, and
  steady fast motion, fades and wipes are not. Counters and typing show up
  as one note, not many. A local pop is a **note** by default (films cut
  on purpose: a screen clears, a digit ticks) and a warning under
  `--all`; a change over half the frame (a cut) is always a warning. Look
  at each note with `sheet --frame F,F+1`: if something simply appears,
  with no entrance, fix it; if the change is meant, declare it with
  `/Cuts [t ...]` in the `animation` dictionary and `check --all` is clean.
  The default scan covers a few runs of consecutive frames of a pure movie
  (fewer when frames are slow); `--all` scans every one: do that before a
  long render.

## It flickers

Something random changes per frame. `rand` is reseeded each frame, so
flicker usually comes from seeding with `frame` or `now`, from `wiggle`
at too high a frequency, or from `filmgrain` (which is meant to move).
For per-item constants use `i hash01`.

## A persistent mark comes out heavier than it should

Something was painted on the kept canvas twice.

- **An "it ended this frame" test on times.** `now dt sub t lt now t ge
  and` looks true on exactly one frame. In floating point `now dt sub`
  is not exactly the last frame's `now`, so it can be true on two
  (PSCatLabs/psanim#121). To do a thing once, compare step numbers:
  `t stepat stepnow eq` is true on exactly one step of the scene for any
  `t`, at any `--fps`. Not `fps` or `dt`: under `--fps` a persistent
  scene still steps at its declared rate (`steprate`), while `fps` and
  the overlay's `frame` and `dt` are the output's (PSCatLabs/psanim#122).
- **A growing stroke regrown on the kept canvas.** Chalk and other
  translucent media stack. Keep it once when it is finished and grow it
  in `overlay`: `paintplan` does both (ink.md, "Painting over time").
- **Pieces laid frame by frame.** `/From prev /To now` (or `revealband`)
  onto the kept canvas paints each piece's ends again and gains ink at a
  light touch: 1.09 to 1.85 times at `/Touch` 0.5 to 0.3
  (PSCatLabs/pscat#1487). Regrow from 0 where nothing is kept.

## A veil never quite fades

A faint fill laid every step (`0.04 setalpha` over the whole canvas, to
fade a trail) moves each pixel by less than half a level once it is
close to the ground, and an 8-bit canvas then stops. PSCat composites
fills through a 16-bit shadow that keeps it going, but a persistent movie
with an `overlay` starts every step from the 8-bit pixels (the shadow is
dropped so that playing and seeking agree), so there the trail stalls short
of the ground: modes.md's trail, every step started from 8 bits, left
17,806 pixels more than 10 levels off after 5 s, against 8,384 with the
shadow kept. Veil less
often with a stronger alpha
(`frame 4 mod 0 eq { 0.15 setalpha ... }`), or keep the veil in a movie
without an overlay.

## A painted stroke jumps when it is finished

`paintplan` shows a stroke in the overlay as `/Paint` draws it at `u`,
and keeps `/Paint 1`. If `/Paint 1` is not where `/Paint u` was heading,
the stroke changes on the frame it is kept.

- **`trimpath` on a curve or a corner.** `0 u trimpath` flattens a curve
  it cuts, and a cut near a corner ends square where the whole path
  joins: the trimmed stroke is not quite the start of the whole one (a
  pixel or two off at the tip). Dry media grown with `/From 0 /To u`
  are exact; for a trimmed line, `flattenpath` in `/Path`, or reveal it
  (`/Reveal w`).
- **A random texture with no seed.** `/Seed` is given to `srand` before
  `/Path` and `/Paint`; a procedure that seeds from `frame` or `now`
  draws a different stroke every frame.
- **`u` used for something other than how far.** A colour or a width
  that follows `u` is kept at its value for 1.

## It is slow

`psanim bench movie.ps` gives milliseconds per frame (`check` times
*preview-size* frames, which are several times cheaper). Typical costs
at 1280x720 on one core: a few hundred shapes and text, 1 to 5 ms; each
layer (`faded`, `blurred`, `glowing`), 2 to 4 ms to composite, plus for a
blur or glow 5 to 30 ms depending on how much of the frame is drawn on
it (an empty region costs nothing; a full-frame layer is the expensive
case, and cost grows with the pixel count); `vignette` and `filmgrain`,
about 3 to 6 ms each; paintkit watercolour strokes, tens of ms each.
Cures, in order:

1. Move anything that does not depend on time into setup (loading
   libraries, building arrays of points, L-system strings, fonts that
   come from files: `/crt /Phosphor pixelface def`, `/Diode7 pixelfont`).
   A frame starts from the VM as setup left it, so whatever a scene loads
   it loads again every frame.
2. Fewer, larger layers: one `glowing` around many shapes, not one per
   shape.
3. Preview at `--scale 0.5`; render final frames on all cores (the
   default for a pure movie).
4. For a picture that only accumulates (a painting), use `/Persist true`
   so each frame paints only what is new (modes.md).
5. A textured stroke drawn whole every frame and clipped to what the pen
   has covered (chalk, paint): wrap the drawing in `key { ... }
   cachedlayer` so its texture is built once (ink.md). Chalk Proof went
   from about 30 to about 4 ms a frame.

## `check` notes that the code before `animation` runs twice

The declaration is read by a first pass that runs the program up to
`animation`, so everything above it runs twice: once to find the canvas,
once for real. Definitions are free, and what is printed there is shown
once. A table built in a loop or a library's `use` is paid for twice, and
`check` notes that code when it takes more than 50 ms.

What the declaration is computed from has to be above it: a `storyboard`,
the arrays `reelduration` reads, a component's instance
(`/c componentduration`), or a `paintplan` whose `/End` is the length, with
the `use` and the lettering it needs. Move the rest below `animation`; if
nothing is left to move, the note is only the price of a computed length.

## `check` notes that the declaration was read at the default seed

A `/Duration` (or `/Cues`, `/Cuts`, `/Bleed`, `/TypeFloor`) computed from
random numbers (`rand`, `hash01`, a `sessionplan` seeded with `movieseed`)
follows `--seed N`, which replaces any `/Seed` the movie declares. Without
`--seed` the declaration is read at seed 1, because its `/Seed` is not
known until it has been read; the frames then use that `/Seed`. So under
`/Seed 7` a random length is seed 1's and the film can stop early or run
on. Give the plan a seed written in the code (`session 7 << >>
sessionplan`), or leave `/Seed` out and choose with `--seed`. For a length
from PSCat's noise operators (`gnoise2`), call `noiseseed` yourself above
`animation`: without `--seed` that first reading has them at 0, and
`check` says nothing of it when there is no `/Seed`.

## `check` says cover 0 but the frame is not empty

`cover` is the fraction of pixels that differ from the frame's most
common colour, so a frame filled edge to edge with one colour has cover
0 and no bounding box. It measures "is there a subject", not "was
anything painted".

## The video looks different from the PNG

MP4 and WebM are 4:2:0: fine saturated red or blue detail softens, and
very dark gradients can band. Check stills from the video itself:
`ffmpeg -ss 2.5 -i movie.mp4 -frames:v 1 f.png`. Raise quality with
`--crf 12`. Fine line work compresses poorly: tens of megabytes for ten
seconds is normal at the default quality (`--crf 22` halves it), and a
GIF of it will be large whatever you do; prefer MP4 or WebM. Thin lines under 1.5 px shimmer in motion: thicken them or
render larger.

## A character does not appear

Read `psanim check`'s warnings; it names the character and the font.

- **An empty box (.notdef) where a character should be**: no face has it.
  Korean, Japanese, Chinese, Thai, Arabic, the Indic scripts, Armenian,
  Georgian and Ethiopic are not in PSCat's fallback faces yet. `check`
  warns `no glyph for U+AC00 (가) in /Helvetica ...`, once per character.
  Leave the text out, or set it as a picture you draw. (The warning comes
  from PSCat and may name a Unicode-mode face such as `/NotoSansKR` from
  an optional font pack; a movie can use one only where that pack is
  installed, so a film meant to render anywhere should not rely on it.)
- **Stray accents or blanks**: UTF-8 text in a font chosen with
  `findfont`, which reads one byte per character. `check` warns `UTF-8
  text (é) shown in /Helvetica, a font that reads one byte ...`. Choose the
  font with `face`, or `/Helvetica findfont unicodefont 24 scalefont
  setfont`.
- **A sign in a `sym` or run list**: Symbol reads its own codes, so write
  `/pi sym`, not `(π) sym`.
- **A replacement box where `é` was**: a Latin-1 escape (`(caf\351)`) in a
  `face` font, which reads UTF-8. `check` warns `no glyph for U+FFFD`.
  Write the character itself: `(café)`.
- **Half an emoji, a flag as two letters**: a string cut by byte
  (`getinterval`, `length`) can split a character. Cut with `typed` and
  step with `eachglyph`, which take whole characters in a `face` font;
  `charcount` counts them. `typingplan`, `sessionplan` and `screenat`
  type, erase and wrap by the same characters.

`check` and `frame` print these warnings; `render` and `sheet` do not.

## My apostrophes went straight

In a font chosen with `face`, `'` is the straight typewriter apostrophe and
`` ` `` the grave accent, as Unicode has them. Before UTF-8 text, the same
bytes drew PostScript's curly ’ and ‘. Type the curly characters you want:
`(it’s)`, `(“quoted”)`, `(‘single’)`. Code keeps the straight ones, which
is what code means.

## My pixel font came out as Helvetica

`/Phosphor findfont` (or Pinpoint, Diode) before the face's file has run
gives a substitute font, with no error, and keeps it under the face's
name. Load it with `/Phosphor pixelface` (pkpixel) in setup, which
replaces the substitute with the face; see [type.md](type.md#pixel-faces-terminals-printers-led-signs).

## Single blank frames between sections

One section fades out by its end and the next fades in from its start,
so the frame between them is empty. `check` looks for it at each beat of a
`storyboard` and clip of a `reel`; between other sections only `check
--all` sees it. Overlap the two (a transition between the beats) or let
something persist across the cut:
[storytelling.md](storytelling.md#carry-something-across-the-beats).

## `storyboard` refuses a list that used to load

`storyboard` checks its list. Two beats with one name (`[ /a 1 /a 2 ]`)
and a name with no length after it (`[ /a 1 /b ]`) used to load: the
first silently made a 3-second film with one `/a`, the second dropped
`/b`. Both are errors now, naming the beat. Give each beat its own name
and a length in seconds.

## A transition between beats looks wrong

- **The outgoing beat stays solid, then vanishes.** A dissolve, wipe or
  iris draws the incoming beat over the outgoing one: a beat with no
  ground of its own leaves the other uncovered. Start each beat that
  has a transition with `ground` (or `backdrop`).
- **`draw /a before /b`.** The `inbeat` calls must come in the
  storyboard's order (and a `frombeat` of the incoming beat after both).
- **Something drawn between the two calls ends up under the incoming
  beat only.** `/a { } inbeat  (caption) show  /b { } inbeat` puts the
  caption on top of `a` but under `b`, so it dissolves away with `a`.
  This cannot be detected: draw shared things after all the beats.

## `typecheck in mod`

`mod` takes integers, and `now`, `countnow` and nearly everything worked out
from them are reals. `countnow 4 fmod` is the remainder of a real, never
below 0; `countnow floor cvi 4 mod` is an integer, for `get`
(below 0 before the first beat).

## My smoothing does nothing

`/v v 0.9 mul /audio.level signal 0.1 mul add def` in `scene` keeps nothing:
every frame starts from what setup left, so `v` is a tenth of the level, on
every frame. A frame has no memory, but the recording does. Read its past:

- `/audio.level 5 0.04 heldsignal` and `1 5 0.04 bandheld` (`/pkaudio use`)
  rise at once and fall over 0.2 s: right for a hit;
- a mean of the last 0.3 s: `/audio.level now 0.3 sub now 9 signalbetween
  0 exch { add } forall 9 div`;
- a position that moves faster when it is loud is `/audio.level 0.2 1.5
  audiophase`, never `now /audio.level signal mul`.

The same goes for any signal, and for a counter (`/n n 1 add def` on each
beat): ask `/audio.beat eventcount`.

## A beat is at a million seconds, or `rangecheck` before the first one

`sinceevent` and `eventcount` look back. Before the first beat `sinceevent`
is 1000000 and `eventcount` 0, so `words /audio.beat eventcount 1 sub get`
fails on the opening frames, and `countnow` is below 0 there: test
`countnow 0 ge` first. In setup nothing has happened yet, so `eventcount` is
0 (with `--audio-offset -30`, the beats skipped).

For a beat still to come ask `/audio.beat 16 eventtime`. It is 1000000 when
there is no beat 16: past the end of the song, or in a command without
`--audio`. An entrance on it never starts, a storyboard built on it is a
million seconds long, and `check` says a cue there is never heard. Where
the track has no events at all, `check` warns and says what to pass. Give the
whole film one fallback ([audio.md](audio.md#cut-to-the-track), `beatat`),
and give every command the song. A live host has sent no beats when setup
runs, and never knows the next one.

## A cue cannot follow a `script`

`/Cues` belongs to the declaration, and `then` and `wait` move a cursor that
exists only while a frame is drawn. So a cue cannot ask when a
step starts, and `sound` in a pure movie's scene is an error. Put the times
where both can read them, above `animation`: a `storyboard`'s names
(`/c1 beat 0.5 add`), `counts`, `eventtime`, or numbers with names
(`/t-land 2.4 def`), then start the picture from the same name.
`psanim check film.ps --sync cues` shows whether the two still agree.

## The film and the song are not the same length

`check` and `render` print a note with both lengths, and it may be what you
meant (a length worked out from the song's own beats gets none). A film longer than the song ends in silence, with no beats
(`kick` stays 0); a shorter one cuts the song off, with a fade of a
twentieth of a second. `psanim analyze song.ogg` prints the song's length,
and where its sound ends:
set `/Duration` to one of them, or end the film on a beat you chose and let the
picture finish there. To fade the song out, do it in the file (`ffmpeg -i
song.ogg -t 20 -af afade=t=out:st=18:d=2 part.wav`) and give the film
`part.wav`. `render --json` says what happened: `audio.source_seconds`, and
`audio.cut` when the song was longer.

## Hairlines between shapes that should touch

N pieces tiling a shape (wedges of a disc, slices of a bar) show faint
seams where their antialiased edges meet, worst in a sheet's small
thumbnails. Stroke each piece in its own colour, or draw the whole
shape underneath the pieces.

## A stray line into an arc

`show` leaves a current point at the end of the text. An `arc` after it
draws a line from there to the arc's start. Begin a new shape with
`newpath`.

## The movie became stateful, or an overlay appeared, by accident

`step` and `overlay` are names the engine looks for: defining a
procedure called `step` makes the movie a simulation and the engine
calls it every tick (usually failing with a stack underflow in your
procedure, "in step 0"). Rename yours.

## A PSCat library says it needs another

`drykit needs (lib/paintkit.ps) run first`: PSCat's libraries check what
they are built on when they load. Run the file it names before the one
that complained; the top of each library file lists its own
(`% @requires:`).

## Stopping with a message of your own

`(--param style must be /flat or /round) raise` stops the movie with that
text as the error, in setup or in a frame. Use it to check parameters and
content; do not print and then run an undefined name.

## `undefined` for a word that sounds right

Words like `placetext-right` or `showcentered` are easy to imagine and do
not exist. `psanim api NAME` answers in a moment, and lists related
words when the name is close.

## Everything after one thing is translucent

`setalpha` stays set for the rest of the frame, like a colour. Wrap a
dimmed drawing in `gsave ... grestore`, or set `1 setalpha` after it.

## Text I drew is invisible

Text drawn before any colour is chosen is black. `ground` sets the
colour to the theme's `/fg`; if you paint your own background, or
change colour for one thing, say `/fg ink` before the next text.
`fitface` and `face` choose a font, never a colour.

## A name of mine broke something far away

`mark`, `count`, `index`, `copy`, `length`, `load`, `step`, `frame` and
`width` are operators or engine words. A procedure of yours with one of
those names changes what the libraries get when they call it, and the
error appears inside some other procedure. Prefix your names
(`markcell`, `nlooks`).
