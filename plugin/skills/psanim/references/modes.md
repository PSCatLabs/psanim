# Beyond pure frames: state, persistence, inputs, blur

By default a movie is **pure**: frame = f(time). Prefer it. It renders in
parallel, seeks instantly, and cannot drift. Reach for the modes below
only when the piece needs what they give.

## Stateful: a simulation with `step`

Define `step` and the movie becomes stateful. The engine calls `step` at
a fixed rate (`/StepRate`, default the FPS); inside it `dt` is the tick
length, and what it `def`s **persists**. `scene` then draws the state, and
whatever *it* changes is rolled back as usual.

```postscript
%!PS
<< /Size [640 360] /Duration 6 /FPS 30 /StepRate 120 >> animation
/N 40 def
/px N array def /py N array def /vx N array def /vy N array def
0 1 N 1 sub { /i exch def
  px i 320 put  py i 300 put
  vx i [i 1] hash01 0.5 sub 400 mul put
  vy i [i 2] hash01 200 mul put } for
/step {
  /h dt def                   % seconds per tick
  0 1 N 1 sub { /i exch def
    vy i vy i get 500 h mul sub put                        % gravity
    px i px i get vx i get h mul add put
    py i py i get vy i get h mul add put
    py i get 20 lt { py i 20 put vy i vy i get -0.8 mul put } if      % floor
    px i get dup 20 lt exch 620 gt or { vx i vx i get neg put } if    % walls
  } for
} def
/scene {
  0 1 N 1 sub { /i exch def
    i N div 0.6 1 sethsbcolor
    px i get py i get 6 0 360 arc fill } for
} def
```

- `step` and `scene` are called on an empty stack. Inside `step`, `dt`
  is the tick length, `now` the tick's start time, `frame` the tick
  index; `hash01`, `wiggle`, `signal` and `rand` all work.
- **Frame 0 is drawn before any tick has run**: the scene sees the state
  exactly as setup left it. Frame *k* sees the state after
  `floor(k / fps × StepRate)` ticks. Initialise everything the scene
  reads in setup, not in the first `step`.
- Keep state in arrays or names made in setup. Strings are exempt from
  rollback in PostScript, so do not keep state in strings.
- The result does not depend on the output frame rate: ticks are fixed.
- `rand` inside `step` is seeded per tick, so a replay repeats exactly.
- Seeking backward replays ticks from the nearest checkpoint (the engine
  takes one every two seconds of movie, or every 64th of the film if that
  is longer). Frames render on one thread.
  Past `/Duration` (a live widget under `run`) it keeps only the newest
  few, so a host open for hours holds a bounded number.
- **Sleeping at rest** (a live widget). A frame of a simulation is drawn
  at every tick, since its state may have moved. When the step knows the
  ticks after it change nothing shown, it says `stepsettled`, each tick
  that holds: the host then sleeps until an input that tick read changes.
  Read the inputs that should wake it in every tick, not only some.
- **Sounds.** `/name sound` or `/name << /Gain 0.5 /Pitch 660 >> sound`
  in `step` (a ball hits a pin, a pocket pays) says "now, this kind of
  sound": the host makes it, stamped with the tick's time
  (`docs/audio.md`, "Sound out"). Only `step` and a persistent scene may
  sound; anywhere else it is an error. `psanim check` lists the sounds a
  run made, by name, and `psanim render` mixes them into the film
  (`docs/cli.md`, "Sounds a movie makes"; `--no-sounds` leaves them out); `psanim voice thud` writes
  one voice to a WAV to hear it. A step that will sound later must not
  say `stepsettled` meanwhile. Each `/click`, `/tick`, `/thud`, `/knock`,
  `/pluck` or `/whoosh` is the same noise every time; give `/Seed n` (a
  whole number) to vary repeats, from a small set such as a ball's
  index or a count mod 8 (each seed is made and kept once per host).
  A `/pluck` above about 2 kHz dies fast, and from 4 kHz is a burst.
  A sound at a time known in advance (a storyboard beat, `counts`, a
  plan's `planmark`) needs no step: declare it in the animation
  dictionary, worked out above `animation`, so a pure movie sounds too:
  `/Cues [ /c1 beat 0.5 add [ exch /thud 0.8 ] ... ]` gives
  `[t /name]`, `[t /name gain]` or `[t /name << opts >>]` entries
  (`docs/audio.md`, "Cues"). A render plays each at its own time, and
  so does a widget with sound on (the page, the macOS host), again each
  loop; your
  own samples come from `psanim render --sounds map.json`, a name to a
  file or `{"file": ..., "gain": 0.8}`, looked up before the voices.
- No motion blur.
- **Iteration cost.** Every CLI invocation starts from tick 0, so `psanim
  frame --at 20` simulates twenty seconds before it draws, and a sheet of
  the last few seconds simulates the whole movie. While tuning, shorten
  the movie (`--duration`), lower the population with a `param`
  (`/birds /birds 1200 param def`, then `--param birds=200`), and look at
  late moments only when the early ones are right. `psanim bench` reports
  the cost of the first frames in order: ticks and drawing together.
- An interpreted simulation is slow: budget roughly 30 to 45 microseconds
  per particle per tick for a flocking rule set, and use a grid for
  neighbour search rather than all pairs.

## Cellular automata: a simulation that stays pure

A grid of cells under a rule (Conway's Life, Brian's Brain, Rule 30) does
not need `step`: `cellsteps` gives generation n of a starting grid
directly, natively, so the scene asks for `now rate mul` and the movie
stays pure (it seeks, renders in parallel, and can be a component). It
remembers what it has computed, so playing forward costs one generation a
frame. `cellcolors` turns the grid into one `colorimage`, with dying cells
fading over a few generations; the catalog's `/automaton` entry does all of
this with looks and palettes.

```postscript
%!PS
<< /Size [640 400] /Duration 6 /FPS 30 /Background [0.03 0.03 0.05] >> animation
/C 80 def /R 50 def
/g0 C R << /Pattern [ [/gun 22 8] [/rpentomino 60 36] ] >> cellgrid def   % x y: the cell each centres on
/rules << /Rule /life /Edge /open >> def                                % /open: gliders fly off the edge
/pal << /Born [1 1 0.9] /Alive [1 0.7 0.3] /Mature 3 /Trail [0.8 0.2 0.15] /Fade 6
        /Ground [0.03 0.03 0.05] >> def
/scene {
  /gen now 12 mul def                                    % twelve generations a second
  /g g0 C rules gen cellsteps def
  640 400 scale                                          % a unit square, row 0 at the top
  C R 8 [C 0 0 R neg 0 R] g pal gen dup floor sub cellcolors false 3 colorimage
} def
```

`cellbounds` gives the box of everywhere life has been (leaving out the
thin tracks of gliders that flew away): frame a camera on it and it
pulls back as the pattern spreads. `cellcount` counts the live cells.
`cellrows` gives the whole history of an elementary rule at once, one row a
generation: compute it in setup and show as many rows as the clock has
reached. Each grid is capped at 2048 x 2048 cells. A cold seek (`frame
--at` far into a long film) computes every generation before it, once: a
render's threads share what each has computed. What a frame is charged
does not depend on that: each call pays for the generations since a
checkpoint every 2^24 cell updates of its grid, as if played in order, so
a budget passes or fails the same frames however they are reached. A
frame's calls may ask for at most about 8.6 billion cell updates from their
grids (generation n of c cells is n x c), the most a cold seek may do.

## Persistent: paint over the last frame

`/Persist true` stops the engine erasing between frames. Each call of
`scene` adds to the picture: trails, a painting built stroke by stroke,
feedback. Draw only what is new this frame.

```postscript
%!PS
<< /Size [640 360] /Duration 5 /FPS 30 /Persist true /Background [0.96 0.94 0.88] >> animation
/scene {
  % veil the past a little, then add this frame's mark
  0.96 0.94 0.88 setrgbcolor 0.04 setalpha 0 0 640 360 rectfill 1 setalpha
  0.1 0.2 0.5 setrgbcolor
  320 now 150 mul cos 240 mul add
  180 now 210 mul sin 120 mul add  6 0 360 arc fill
} def
```

- `scene` runs once per frame of the *declared* FPS, in order. Rendering
  at another `--fps` resamples those frames.
- `/Background` is painted once, before the first frame. For a textured
  ground (paper), paint it yourself under `frame 0 eq { ... } if`.
- `rand` is reseeded the same way every frame, so call `srand` yourself
  when a mark's texture must not depend on which frame draws it.
- Inside the scene, `frame` and `stepnow` are the step being painted, and
  `t stepat stepnow eq` is true on exactly one step: the way to act once
  when a time is crossed (`now dt sub` is not exactly the previous
  step's `now`, PSCatLabs/psanim#121). Under `--fps` the scene still
  steps at the declared rate, `steprate`.
- **Seeking is not free.** A frame is reached by painting every frame
  before it since the last checkpoint, and checkpoints live only as long
  as the process: `psanim frame --at 20` paints from the start, and so
  does every `sheet`. Iterate on late details with `--from`/`--to` on a
  shortened copy, or with the earlier strokes switched off.

### A stroke that travels across frames

One whole stroke per frame is easy (stroke number `frame`). A wash that
takes two seconds to cross the page is the real problem: a textured or
translucent stroke cannot be laid down "a bit longer" each frame, because
its texture would change and its alpha would stack. pkink's `paintplan`
does the bookkeeping: a list of strokes, each with a start, a length, a
seed and a procedure that paints all of it, is kept on the canvas one
stroke at a time, whole, on the step that finishes it, and shown in
progress in `overlay` until then.

```postscript
%!PS
<< /Size [640 360] /Duration 4 /FPS 30 /Persist true /Background [0.95 0.93 0.87] >> animation
/pkink use
/blobs {     % y colour ->   forty translucent dots in a band: a whole stroke
  aload pop setrgbcolor 0.5 setalpha /by exch def
  40 { rand 560 mod 40 add rand 60 mod by add rand 40 mod 10 add 0 360 arc fill } repeat
} def
/plan [
  << /Kind /sweep /At 0.2 /For 1.6 /Seed 11 /Across [40 600]
     /Paint { pop 230 [0.20 0.35 0.60] blobs } >>
  << /Kind /sweep /At 1.4 /For 1.8 /Seed 23 /Across [40 600]
     /Paint { pop 110 [0.75 0.40 0.25] blobs } >>
] paintplan def
/scene { plan paintkept } def
/overlay {
  plan paintlive                                  % the strokes in progress
  plan painttip { pop pop pop 0.1 setgray 3 sub 60 3 240 rectfill } if   % the brush
} def
```

A stroke in progress is drawn whole, under its front's clip, on every
frame it spans: a long travelling wash pays its full cost each of those
frames. ink.md has the kinds (along a path, a sweep, a soak of passes)
and why a stroke is kept once rather than in pieces.

### An overlay that is not kept

If a persistent movie defines `overlay`, it is drawn over each frame as
shown and then discarded: a brush or cursor, a caption, a wet sheen that
fades, a vignette. It runs like a pure scene (it reads `now`, may use
time scopes and layers) and cannot change the painting.

## Parameters

`/name default param` reads a host value: `psanim render m.ps --param
title=Hello --param count=12`. Call it in setup. `psanim info` lists the
parameters a program asks for. A plain value is a number (a real: `cvi`
it for a count) or text; a value starting with `[`, `/`, `(` or `<<` is a
PostScript literal, read without running anything: `--param
'Grid=[65 5]'`, `--param Palette=/dusk`, `--param 'Path=(/tmp/a.png)'`
for text that starts with one of them. A page's JSON array or object
arrives as an array or dictionary. A host never gives a procedure.

```postscript partial
/title /title (Untitled) param def
/count /count 8 param cvi def
```

## Signals and events

A signal is a number that varies with time and comes from outside: audio
level, a data series, a pointer. An event track is a list of moments.
`psanim render m.ps --signals beats.csv` loads them from CSV: first column
time, other columns signals; a header ending in `!` is an event track,
one ending in `$` a text signal for `textsignal`, each text held until
the next (quote a text with a comma in it). For sound, `psanim analyze
song.ogg` writes `song.csv` in the audio contract's names
(`audio.level`, `/audio.band 16 signalbank`, `audio.onset`,
`audio.beat`), and
`--audio song.ogg` on `frame`, `sheet`, `check` and `render` reads it
(analysing the file if there is none), so a sheet shows the music's
frames. How to make a film to a song: [audio.md](audio.md).

```
t,level,beat!,title$
0.00,0.10,,Intro
0.50,0.90,x,
1.00,0.30,x,"Act one, scene two"
```

`--text NAME=VALUE` gives a text signal for the whole movie:
`psanim render m.ps --text 'title=Opening night'`, read with
`/title (Untitled) textsignal`.

```postscript partial
/level signal 200 mul 40 add             % radius follows the level
/beat sinceevent 4 mul neg 2.718 exch exp   % 1 at each beat, decaying
/beat 16 eventtime                       % when beat 16 falls (from 0), come or not
/beat tempo                              % kick, countnow and counts follow the track (stage.md)
```

In the browser player the host sets `mousex`, `mousey` (canvas units) and
`mousedown` before each frame; the same program runs offline with those
signals read from a file, or 0.

### Sleeping as a live widget

A live host (a page's widget, the macOS menu bar) skips a frame when the
engine says it would draw the same picture: it read no clock, and every
signal and event it read answers as before. To let a widget sleep:

- Read a signal no finer than the picture shows: `/clock 1 signalfloor`
  is the time of day in whole seconds, so a clock showing seconds draws
  once a second though the host sets `clock` every frame. A picture that
  moves for part of each step and holds for the rest reads it exactly
  only in that window: `/clock 1 0 0.12 signalclamp` for a second hand
  that ticks over 0.12 s.
- A still thing inside `during`, `after` or `before` in the scene, or in
  any scope that only shifts the clock (`delayed`, `looped`), sleeps;
  reading `now` or `progress` inside does not.
- **It sleeps wrongly** when the picture depends on anything the engine
  does not see: state kept in global VM or in a dictionary from one frame
  to the next, a string written into inside a procedure body (strings
  are not restored between frames), a file read in the scene. Keep such
  state out of a widget's scene, or read the clock (`now pop`) in it so
  it always draws.

## Time of day

A movie must not read the wall clock: it is a pure function of its own
time, so the same render gives the same film tomorrow. A clock therefore
gets its time from the host, in one of two ways, and `daytime` hides the
difference:

```postscript
%!PS
<< /Size [480 160] /Duration 12 /FPS 10 >> animation
/Start (23:59:55) param /start exch def          % --param Start=23:59:55, or seconds
/scene {
  0.1 setgray 0 0 width height rectfill
  1 setgray /Helvetica-Bold findfont 90 scalefont setfont
  start null daytime fmtday                       % the start plus the movie's time
  dup stringwidth pop width exch sub 2 div 40 moveto show
} def
```

- **A render**: a start time plus the movie's own time. `start null
  daytime` is the start (seconds since midnight, or text `HH:MM[:SS]`, which
  is what `--param Start=12:34:56` gives) plus `globaltime`, wrapped into
  one day. Movie time 0 shows the start; a clock placed later in a movie
  (or inside a component) counts from where it was placed.
- **A live page**: a signal. `start /clock daytime` is the value of the
  signal `clock`, which the page sets to the viewer's local seconds since
  midnight, fractions included, before each frame (`engine.setSignal(
  "clock", secs)` in the browser player; `Movie::set_signal` in Rust).
  The start is ignored. A page that sends only whole seconds shows a clock
  that never animates between them: send the fraction. The page's
  `<psanim-widget>` element (`web/widget.js`, `docs/widgets.md`) and
  `<psanim-player>` set `clock` before every frame.

`clockparts` splits a time into hours, minutes, seconds and the fraction of
the second (`45296.25 clockparts` leaves `12 34 56 0.25`), `fmtday` writes
(HH:MM:SS), `parseclock` reads text or seconds. The catalog's clocks
(`/clock-digital`, `/clock-analog`, `/clock-morph`, `/clock-ledsign`) all
take `/Start` and `/Signal` parameters and are written with these words.
They declare a /Duration of 24 hours so that a clock placed in a movie never
ends before the movie does; to render one on its own, say how long you want:
`psanim render clock-morph.ps --duration 60 --param Start=23:59:30`.

## Motion blur

`/MotionBlur 8 /Shutter 0.5` in the declaration (or `--motion-blur 8`)
renders 8 moments per frame and averages them. It costs 8x. Use it for
fast, large motion, on the final render only; `--motion-blur 0` turns it
off for previews. Pure movies only.
