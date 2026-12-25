# Physics: balls, pins, walls and pockets (`pkphysics`)

For anything where balls fall and bounce: a Galton board, a pachinko
machine ([play the one in `widgets/pachinko.ps`](https://pscatlabs.github.io/psanim/pachinko.html)), a marble run,
balls poured into a tray. For a pachinko game to play, start from
`pkpachinko` ([pachinko.md](pachinko.md)), which is built on this and does
the launcher, payouts, tray and sleep for you. `/pkphysics use` gives a
**world**: fixed pins, walls and pockets, and balls that fall under
gravity, bounce off them and off each other, roll down rails, come to rest
and drop into pockets. The stepping is native and deterministic; the
drawing is yours, as everywhere else in psanim.

A world is a simulation, so it lives in a stateful movie
([modes.md](modes.md), "Stateful"): make it in setup, advance it in
`step`, draw it in `scene`.

```postscript
%!PS
<< /Size [300 420] /Duration 6 /FPS 30 /StepRate 60 /Background [0.1 0.1 0.12] >> animation
/pkphysics use
/pins [ 0 1 9 { /r exch def 0 1 14 { /c exch def
          [ c 18 mul 24 add r 2 mod 9 mul add  340 r 26 mul sub 3 ] } for } for ] def
/board << /Pins pins /Walls [ [10 410 10 10 290 10 290 410] ] /Radius 4
          /Pockets [ [130 10 40 20] ] >> worldnew def
/step {
  frame 4 mod 0 eq board /Next get 60 lt and              % 60 balls, one every 4 ticks
    { board 150 [frame] hash01 0.5 sub 20 mul add 400 0 0 worldadd pop } if
  board dt worldstep
} def
/scene {
  0 1 pins length 1 sub { /i exch def                       % a pin glows when hit
    board i worldpinage 0.2 lt { 1 0.5 0.2 } { 0.5 0.5 0.55 } ifelse setrgbcolor
    pins i get aload pop 0 360 arc fill } for
  0.3 0.8 0.5 setrgbcolor 130 10 40 20 rectfill
  1 0.8 0.3 setrgbcolor board { pop 4 0 360 arc fill } worldballs   % x y id
  1 setgray /Helvetica 14 selectfont 20 395 moveto
  board 0 worldpocketcount 3 string cvs show
} def
```

## A world

`spec worldnew w` compiles the fixed part once and gives a plain
dictionary, which the movie keeps (`/board ... worldnew def`). Because it
is ordinary PostScript data, the engine's checkpoints keep it, a seek
replays it, and a frame cannot change it.

- `/Pins [[x y r] ...]`: circles. A fourth number, `[x y r kick]`, makes
  a **bumper**: a hit throws the ball off at that much more speed.
- `/Walls [[x0 y0 x1 y1 ...] ...]`: lines through two points or more:
  walls, floors, rails, and curves from `worldarc`. A wall is a thin line,
  solid from both sides; no ball's centre passes through one, however
  fast, however hard a heap presses, and not at the joint of two.
- `/Pockets [[x y w h] ...]`: a ball whose centre enters one is taken out
  and counted (`worldpocketcount`, `worldpocketage`, a `/pocket` event).
  The ball's move is tested, not only where it ends, so a fast ball does
  not step over a thin pocket.
- `[x y w h /pass]` in `/Pockets` is a **sensor**: it counts a ball that
  enters it (a `/pocket` event, the count and the age) and lets the ball
  go on: a start pocket the ball falls through, a gate, a tray's floor. It
  counts entries: a ball that comes to rest inside counts once, but one
  that bounces out and back in counts again (the event's ball id tells
  them apart if a payout must not). So a tray sensor's count is not how
  many balls are in the tray: `worldpocketclear` says how many it took.
  `w /Pockets get` still holds the `/pass`: draw a sensor's box with
  `0 4 getinterval aload pop rectfill`.
- `/Bounds [x y w h]`: a ball whose centre leaves it is taken out (a
  `/lost` event). Without bounds, a ball that falls off the board falls
  for ever (and costs a little each step): give bounds or a drain pocket.
- Rules: `/Gravity [0 -980]`, `/Radius 5` (every ball's), `/Restitution
  0.5`, `/Friction 0.1`, `/Step 1/240` (the fixed step), `/MaxBalls 256`,
  `/HitSpeed 40` (the least approach speed that counts as a pin hit),
  `/SleepSpeed 12` and `/SleepTime 0.4` (a ball that slow and touching
  something that long is asleep: it holds still, and others rest on it),
  `/WakeSpeed 80` (a sleeping ball struck harder wakes). Canvas units and
  seconds throughout. `psanim api worldnew` has them all.

`cx cy r a0 a1 n worldarc` gives the points of an arc as n straight
pieces, for a curved wall: `/Walls [ 150 300 140 0 180 48 worldarc ]` is
the top of a pachinko board. A contact that only grazes a wall does not
bounce, so a ball runs round an arc of segments, or down a rail, without
hopping at the joints.

## Stepping, and what the scene reads

`w dt worldstep` advances the world by `dt` seconds in fixed steps of
`/Step`, carrying the part of a step left over to the next call, so the
world runs the same whatever `/StepRate` the movie has. Call it once in
`step`. A step is cut finer while a ball is fast, so none tunnels through
a wall.

`w x y vx vy worldadd` adds a ball and leaves its id (never reused in that
world), or -1 if the world already holds `/MaxBalls`.

The scene reads the world; it never needs to remember anything:

| Word | Gives |
|---|---|
| `w proc worldballs` | runs proc with `x y id` for each ball |
| `w i worldpinage` | seconds since pin i was last hit: a flash, a ring, a spinner's kick |
| `w i worldpocketcount`, `w i worldpocketage` | balls a pocket has taken (a sensor: entries), and how long since the last |
| `w worldcount`, `w worldmoving` | balls in the world, and those still moving |
| `w [x y w h] worldcountin` | balls whose centre is in the box: a tray's fill, a lane, a crowd round a target |
| `w /Balls get` | every ball as `[x y vx vy id rest]`, for a streak or a shadow |

`w proc worldevents` runs proc with `kind index ball` for each thing the
**last** `worldstep` saw: `/pin` (the pin's index), `/pocket` (the
pocket's: the ball is gone, or for a sensor it went through) or `/lost`. Use it in `step`, right after `worldstep`, for
anything that must count every event: a score, a payout, a jackpot. The
scene runs less often than `step` (two ticks a frame at `/StepRate 60`,
30 fps), so it would miss some; for drawing, read the ages and counts,
which keep every step's.

## Launching from clicks and a held button

A widget's inputs reach `step` as they reach the scene ([modes.md](modes.md),
"Signals and events"). Inside `step` they are read at the tick's time.

```postscript partial
/clicks 0 def  /lastshot -99 def
/step {
  % a click fires one ball: compare the count, not `sinceevent`, which a tick can miss
  /click eventcount dup clicks gt { /clicks exch def board 280 30 0 1100 worldadd pop } { pop } ifelse
  % holding the button fires a stream, one every six ticks
  /mousedown signal 0.5 gt frame lastshot sub 6 ge and
    { /lastshot frame def board 280 30 0 1100 worldadd pop } if
  board dt worldstep
} def
```

- Test the path offline with a CSV: `t,mousedown,click!` with an `x` in
  the event column for each click. A CSV signal is read straight between
  its rows, so a press needs a row each side of each edge (`1.99,0` then
  `2.0,1`), or the button reads half pressed in between.
- Clicks are events on the movie's clock, so a seek that replays the
  ticks fires the same balls. A held signal a live host sets (`mousedown`)
  has no past: a replay reads its present value. Live widgets render
  forward, so this matters only when a looping widget wraps.

## Removing balls

- `w id worldremove bool` takes ball id out (true if it was there).
- `w i worldpocketclear n` takes out every ball whose centre is in pocket
  i's box and leaves how many: give a tray a sensor over its floor and
  clear that to empty it.

The other balls wake, so what a removed ball held up falls. Neither makes
an event or changes a count; ids are still never reused, and a full world
takes balls again. Call them in `step`: the scene's changes are rolled
back.

```postscript partial
/tray << /Walls [[40 60 40 0 160 0 160 60]] /Pockets [[40 0 120 40 /pass]] >> worldnew def
/step {
  /click eventcount dup clicks gt { /clicks exch def tray 0 worldpocketclear pop } { pop } ifelse
  tray dt worldstep
} def
```

## Trays, resting and waking

Balls that land in a box settle and fall asleep: they stop moving and
cost almost nothing, and others rest on them, so a tray holds a heap
without jitter. A sleeping ball wakes when:

- it is struck at `/WakeSpeed` or faster;
- the ball under it draws away faster than twice the speed gravity adds
  in one `/Step` (about 8 units a second with the defaults);
- a ball under it or beside it leaves it, or goes from under it to beside
  it, at any speed, and nothing else holds it up. Two balls touch while
  the gap between them is under a tenth of `/Radius`. Something straight
  under a ball holds it up, and so do things on both sides of it that are
  too close together for it to drop between;
- a ball it touches drops into a pocket or leaves the bounds;
- the ball it rests on wakes: a stack wakes from its foot up.

Without gravity nothing is under anything, and only a strike, a pocket or
the bounds wake a ball. So what a ball holds up falls when it goes, and a heap whose balls only
jostle sleeps on. A ball pushed so gently that it stops while still
touching the one on it (under 11 units a second along a floor, with the
defaults) leaves that one resting on it, a little off centre. A resting ball rolls:
nothing holds it on a slope, and rolling slows it to rest on a floor in a
second or two. In a crowded heap a few balls may go on jostling and never
sleep: do not wait for `worldmoving` to be 0 there without a time limit.

A live board at rest can sleep: `stepsettled` (modes.md, "Sleeping at rest").

## Cost, checkpoints and determinism

- Measured on an Apple M4 (load average 4 to 5), 50 live balls on 150
  pins at 30 fps with two ticks a frame, frames 5 to 15 s: 0.12 ms a frame
  for the two ticks alone natively, 0.58 ms with a scene that draws every
  pin and ball at 300x420; in the browser engine (Node 24) 0.30 ms and
  0.91 ms.
- A checkpoint is the engine's `save`, about two seconds apart; nine of
  them added nothing measurable to reaching 18 s (40 ms either way). A
  seek back replays at most two seconds of ticks: about 4.5 ms for that
  board.
- The step uses plain `f64` arithmetic and square roots, in a fixed
  order, so the same world, balls and steps give the same numbers to the
  bit natively and in the browser (a test compares the two). What the
  movie computes around it is its own: `rand`, `hash01` and PSCat's
  `sin` and `cos` are the same everywhere too.

## What it does not do (yet)

One radius per world; balls do not spin; the pins, walls and pockets do
not move once the world is made. A ball dropped exactly onto the top of a pin can come
to rest there: give drops a little jitter, as the examples do. A world
holds at most `/MaxBalls` balls (up to 4096), and a movie makes at most
64 different worlds: make each one once, in setup.

## A Galton board

Two hundred balls fall through a lattice of pins into thirteen bins. Each
bin's mouth is a pocket, so the counts build the histogram, the newest
ball dropping into its stack; the curve is the normal with the counts' own
mean and spread. The same world, with launched balls, sensor
pockets and reels, is the [pachinko machine](https://pscatlabs.github.io/psanim/pachinko.html) you can play in a
browser.

```postscript
%!PS
<< /Size [360 480] /Duration 16 /FPS 30 /StepRate 60 /Background [0.07 0.08 0.11] >> animation
/pkphysics use
/N 200 def  /rows 12 def  /gap 20 def  /cx 180 def  /top 410 def
/pins [ 0 1 rows 1 sub { /k exch def                            % a staggered lattice
          k 2 mod 2 div 5 sub 1 5.5 { gap mul cx add  top k gap mul 0.866 mul sub  4 3 array astore } for
        } for ] def
/bins rows 1 add def
/binx { bins 1 sub 2 div sub gap mul cx add } def           % j -> the bin's centre
/bintop top rows gap mul 0.866 mul sub 4 sub def
/walls [ [cx 130 sub 445 cx 130 sub bintop] [cx 130 add 445 cx 130 add bintop]
         0 1 bins { 0.5 sub binx dup bintop exch 20 4 array astore } for     % dividers
         [ 0 binx gap 2 div sub 20  bins 1 sub binx gap 2 div add 20 ] ] def
/pockets [ 0 1 bins 1 sub { binx gap 2 div sub 1 add bintop 14 sub gap 2 sub 10 4 array astore } for ] def
/board << /Pins pins /Walls walls /Pockets pockets /Radius 3.5 /Restitution 0.5 /Friction 0.05 >> worldnew def
/step {
  /dropped board /Next get def
  frame 3 mod 0 eq dropped N lt and                            % twenty a second
    { board cx [dropped 1] hash01 0.5 sub 2 mul add 460 0 0 worldadd pop } if
  board dt worldstep
} def
/stacked { board exch worldpocketcount } def               % j -> balls landed
/scene {
  0.55 0.6 0.7 setrgbcolor 1.2 setlinewidth
  walls { dup 0 get 1 index 1 get moveto 2 2 2 index length 1 sub
          { 1 index exch 2 getinterval aload pop lineto } for pop stroke } forall
  0.75 0.78 0.85 setrgbcolor pins { aload pop 0 360 arc fill } forall
  0.98 0.76 0.25 setrgbcolor
  0 1 bins 1 sub { /j exch def                               % two to a row, the newest falling in
    /n j stacked def  /fall board j worldpocketage 0.3 div def
    0 1 n 1 sub { /i exch def
      /x j binx i 2 mod 0.5 sub 7 mul add def  /y i 2 idiv 7 mul 23.5 add def
      i n 1 sub eq fall 1 lt and { /y bintop 9 sub dup y sub fall dup mul mul sub def } if
      x y 3.5 0 360 arc fill } for
  } for
  board { pop 3.5 0 360 arc fill } worldballs
  /landed 0 0 1 bins 1 sub { stacked add } for def
  /mean 0 0 1 bins 1 sub { dup stacked mul add } for landed 1 max div def
  /var 0 0 1 bins 1 sub { dup mean sub dup mul exch stacked mul add } for landed 1 max div def
  landed 5 ge var 0.1 gt and {                                 % the normal through the counts
    0.35 0.75 0.95 setrgbcolor 1.5 setlinewidth
    0 1 60 { /k exch def  /u k 60 div bins 0.2 add mul 0.6 sub def
      u binx  u mean sub dup mul -2 var mul div 2.71828 exch exp  var 6.2832 mul sqrt div
      landed mul 2 div 7 mul 20 add  k 0 eq { moveto } { lineto } ifelse } for stroke
  } if
  0.85 setgray /Helvetica 13 selectfont 62 452 moveto landed 3 string cvs show ( of 200) show
} def
```
