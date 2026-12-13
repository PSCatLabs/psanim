# Pachinko games (`pkpachinko`)

For a pachinko machine to play: a board of nails, a launcher, pockets that
pay out, and a game of your own on top (a slot, a boss to beat, a fever
mode, a ladder of lanes). `/pkpachinko use` gives a **machine**: you
describe the board as data, write the game as a few hooks, and dress it
with a skin; the library does the rest. Two games are built on it:
[`widgets/pachinko.ps`](https://pscatlabs.github.io/psanim/pachinko.html)
(Starfall: a three-reel slot and a jackpot) and `widgets/abyss.ps` (a
deep-sea boss with health). Read them next to this page.

What the library does, so your program does not:

- the knob: a press turns it and the gauge fills while the button is held;
  letting go fires one ball at that power, a full gauge fires a stream;
- the world (pkphysics, [physics.md](physics.md)), stepped in `step`;
- pockets: a payout flies ball by ball from the pocket to the spout and
  drops into the tray; the ball count (balls in hand) takes each as it
  lands; at 0, with nothing in play, a press buys more;
- spinners that spin up when struck, a ball stuck asleep in the field
  drained, timed modes that end on time;
- **sleep**: when nothing has moved for a second it stops stepping and says
  `stepsettled`, so a live widget costs nothing at rest;
- the drawing, through a skin you can change piece by piece;
- the sounds: a tick for each pin struck, a chime for a pocket that pays,
  the jackpot's fanfare, a click for each ball paid ("Sounds" below).

## A whole game

A board of nails, two bumpers, a lane that starts a fever and two cups that
pay 5, or 15 during a fever: a new name, a neon palette, nails drawn as
studs, and the lane drawn in `/feature`. `/Auto true` holds the knob for
ever, so the film plays itself; drop it for a game to play.

```postscript
%!PS
<< /Size [300 420] /Duration 10 /FPS 30 /StepRate 60 /Background [0.03 0.02 0.06] >> animation
/pkpachinko use
/nailok { /y_ exch def /x_ exch def                       % x y -> bool: a nail may go here
  x_ 150 sub dup mul y_ 280 sub dup mul add 110 dup mul lt y_ 280 lt or   % under the arc
  x_ 40 gt and x_ 262 lt and y_ 150 gt and
  x_ 150 sub abs 22 gt y_ 250 sub abs 24 gt or and          % not in the FEVER lane
  x_ 70 sub abs 24 gt x_ 230 sub abs 24 gt and y_ 200 gt or and } def   % nor on the cups
/m <<
  /Name (NEON RUSH) /Banner (FEVER!) /Auto true
  /Pins [ 0 1 12 { /k exch def /y_ k 16 mul 156 add def
            k 2 mod 9 mul 42 add 18 262 { /x_ exch def x_ y_ nailok { [x_ y_ 2] } if } for } for ]
  /Bumpers [ [110 300 6 120] [190 300 6 120] ]
  /Pockets [
    << /Box [138 244 24 10] /Role /lane /Pass true >>     % a sensor: counted, the ball goes on
    << /Cup [70 176] /Role /win /Label (5) >>  << /Cup [230 176] /Role /win /Label (5) >>
  ]
  /OnPocket { /p exch def /mm exch def                    % m pocket
    p /Role get /lane eq { mm /jackpot 6 pachinkomode } if   % the lane starts a fever
    p /Role get /win eq {                                 % a cup pays 5, or 15 in a fever
      mm  mm /jackpot pachinkomodetime 0 ge { 15 } { 5 } ifelse  p /From get aload pop pachinkopay } if }
  /Palette << /body [0.08 0.03 0.14] /face [0.04 0.02 0.09] /panel [0.06 0.02 0.1]
              /trim [1 0.25 0.75] /rail [0.3 0.9 1] /cup [0.3 0.9 1] /start [1 0.25 0.75]
              /digits [0.3 0.9 1] /bulb [0.45 0.15 0.6] /glint [1 0.6 1] >>
  /Skin << /nail { pop 0.3 0.9 1 setrgbcolor 1.8 0 360 arc fill }   % x y age -> a cyan stud
           /feature { pop 1 0.25 0.75 setrgbcolor 1 setlinewidth 138 244 24 10 rectstroke } >>
>> pachinkonew def
/step { m pachinkostep } def
/scene { m pachinkoscene } def
```

That is the whole shape: `pachinkonew` in setup, `pachinkostep` in `step`,
`pachinkoscene` in the scene. The movie must be stateful (`/StepRate`,
[modes.md](modes.md), "Stateful"); 300 by 420 at 30 fps and 60 steps a
second is what the standard frame and both widgets use.

## The board

`spec pachinkonew m` takes a dictionary. With `/Frame true` (the default)
you get the **standard frame**: a 300 by 420 cabinet, the arc (centre 150
280, radius 134) and the launch rail inside it at the left, the floor
sloping to a drain at the bottom, a foul pocket at the rail's foot (a ball
that falls back comes back to hand), the lamps round the frame, and below
the glass a tray of balls, the counter and the knob. You add the inside:

- `/Pins [[x y r] ...]`: the nails. Generate them with a loop and a
  keep-out test, as above, or list them. Keep them over the floor (the
  floor runs from 151 at the left wall down to 118 at the drain, and from
  118 up to 150 at the right): a nail too near it traps balls.
- `/Spinners [[x y r spin] ...]`: windmills; a hit adds `spin` degrees a
  second (negative turns the other way), which decays.
- `/Bumpers [[x y r kick] ...]`: a hit throws the ball off at `kick` more
  speed. A big one can be a character (Abyss's king is `[150 292 24 70]`).
- `/Walls [[x0 y0 x1 y1 ...] ...]`: as pkphysics's. End one with a name to
  say how the default skin strokes it: `/rail` (silver), `/trim` (brass),
  `/plain` (the default). The cups' walls go where the name `/cups`
  stands in the list, else last. For an arc: `[ 150 280 60 0 180 16 worldarc aload pop /trim ]`.
- `/Pockets [dict ...]`, each a dictionary:

| Key | Means |
|---|---|
| `/Cup [x y]` | a cup whose floor's centre is x y: its three walls, and a 14 by 9 pocket in it |
| `/Box [x y w h]` | a pocket without a cup (give one of the two) |
| `/Role` | `/start`, `/win`, `/out`, `/foul`, or a name of your own; the hooks read it. Default: `/win` with a positive `/Pay`, else `/out` |
| `/Pay n` | balls paid out from it, by the library, before `/OnPocket` |
| `/Back true` | the ball comes back to hand |
| `/Pass true` | a sensor: counted (and `/OnPocket` called), the ball goes on |
| `/Label (s)`, `/LabelSize 9` | the default cup's label (default: the pay): in the cup if it fits its floor, else on a plate under it, drawn after `/balls` so the payouts falling out of the cup pass behind it |

The default `/pockets` slot draws cups and `/out` drains only: a `/Box`
pocket of any other role (a lane, a sensor) is yours to draw, in
`/feature`, as the example does. The library adds `/Index` (the world's pocket index) and `/From` (where
payouts fly from: the cup, or the box's centre) to each. The standard
frame's drain and foul pockets come after yours.

`/Frame false` leaves the whole board to you: give the frame's walls,
`/Bounds`, `/Lamps [[x y] ...]`, and a skin that draws your cabinet (the
default skin's panel, tray and knob assume the standard frame). `/Start 100` is the balls in hand at the start, and what a press buys at
0; `/Seed` seeds the bursts (and is yours for the game's own hashes);
`/Name` and `/Banner` are the default header's words. The
launcher (`/Launcher << /At [19.6 124] /VX -12 /Power [754 816] /Clear
[26 140] /Interval 0.25 /Fill 1.2 >>`) and the physics rules
(`/Physics << /Radius 3.5 /Restitution 0.55 /Friction 0.06 /MaxBalls 160
/HitSpeed 30 >>`) take only the keys you change. `/Tray false` has no
tray: balls won go straight to hand. `psanim api pachinkonew` lists every key.

## The game: hooks

Each hook is a procedure in the spec, called with the machine `m` on the
stack (and its other operands) and **no dictionary open**, so it reads
and writes your own names as anywhere else in the program. Keep a game's
state in your own names, set in setup and changed in hooks: they run in
`step`, so the engine keeps and replays them.

| Hook | Called | With |
|---|---|---|
| `/OnLaunch` | after a ball is fired | `m power` |
| `/OnPin` | each pin hit (at `/HitSpeed` or more) | `m i`: i in world order: nails, then spinners, then bumpers |
| `/OnPocket` | each ball into a pocket (a sensor: each entry), after its payout | `m pocket` (the dictionary) |
| `/OnTick` | every tick the board is awake | `m` |
| `/Busy` | every tick | `m`, and leaves a bool: true while your game is still animating |

Words for hooks: `m n x y pachinkopay` pays n balls from x y (a boss, a
jackpot); `m /name s pachinkomode` starts a timed mode (a fever, a bonus)
for s seconds; `m /name pachinkomodetime` is the seconds since it began, or
-1. There is no hook for a mode's end: test `m /name pachinkomodetime 0 lt`
in `/OnTick`. A running mode keeps the board awake, so the tick after it
ends always comes. Keys to read: `/Hand` (balls in hand), `/World` (the board's
pkphysics world: `m /World get [x y w h] worldcountin` counts balls in a
region), `/Shots`, `/Level` and `/Holding` (the gauge), `/Pockets`,
`/SpinAngle`, `/Seed`.

**Sleep, and what keeps it.** The machine sleeps when no ball is in play,
nothing is paying, no mode runs, no spinner turns, the tray has settled,
and `/Busy` says false. So:

- a game that animates after the balls stop (reels still spinning, a boss
  sinking) says so in `/Busy`, or runs it as a mode;
- the scene must not read the clock at rest. `now` in the scene wakes the
  frame every time; read it only while something moves (`beatenT 0 ge {
  now beatenT sub } if`). For ambient motion (water, a sway), use the
  world's own clock, `m /World get /Time get`: it stands still while the
  machine sleeps. `pachinkomodetime` reads `now` only while its mode runs.
- Anything random must be seeded (`[seed n] hash01`), so a session
  replays: Starfall's reels are `[seed spins balls] odds 7 pachinkoreelpick`.

## Sounds

`pachinkostep` sounds what happens on the board (`sound`, in
[modes.md](modes.md)), so every game on the library makes them:

| What | Sound |
|---|---|
| a nail struck | `tick`, pitched by the nail's height on the board (1200 Hz at the bottom of `/Bounds` to 2950 at the top), so each row has its note; panned to where it is |
| a windmill struck | the same `tick` a fourth lower |
| a bumper struck | `knock` at 330 Hz |
| a ball into a pocket that pays | `chime`: 1568 Hz for a `/start` pocket, 1175 for the others |
| a `/jackpot` mode starts | four rising chimes (784, 988, 1175, 1568 Hz), 0.11 s apart |
| a ball paid drops into the tray | `click` |

At most 8 pin sounds a tick (a crowd of balls on the nails is one rattle)
and 16 in all, pocket chimes only while fewer than 12 have sounded, so the
fanfare and a click find room and a game's own hooks keep the rest of the
engine's 64.
`/Sound false` in the spec turns them all off (the game plays the same).
A hook may add its own: `/OnPocket { pop /thud sound pop }`. A live host
plays a widget's sounds only with its sound on (`"sound": {"on": true}`
on the Mac); `psanim render` mixes them into the film, and `psanim check`
counts them. The fanfare follows the mode by name: a game whose big win
is not a `/jackpot` mode sounds its own.

## The skin

`pachinkoscene` draws the skin's procedures in this order, each inside
`gsave` with round joins and caps, given `m` and no dictionary open:

| Slot | Draws (default) | Given |
|---|---|---|
| `/cabinet` | the body, the glass's face, `/decor`, the lower panel | `m` |
| `/decor` | nothing: stars, water, a pattern on the face | `m` |
| `/lamps` | the frame's bulbs: `pachinkolamps`, chasing while `/jackpot` runs | `m` |
| `/walls` | the walls by style | `m` |
| `/pockets` | cups (lit for 0.6 s after a ball), labels, the drain (a label on a plate comes after `/balls`, and only with this default `/pockets`) | `m` |
| `/pins` | each nail, spinner and bumper, through the next three | `m` |
| `/nail` | a brass nail whose head flashes white in a soft amber glow when struck | `x y age` |
| `/spinner` | a windmill | `x y angle age` |
| `/bumper` | a ring that flashes | `x y r age` |
| `/feature` | nothing: your display, reels, boss | `m` |
| `/balls` | balls in play (streaked when fast), then payouts in flight, through `/ball` | `m` |
| `/ball` | a steel ball | `x y` |
| `/tray` | the tray and the balls in it, the spout | `m` |
| `/counter` | BALLS and the count | `m` |
| `/launcher` | the knob and its gauge, HOLD TO FIRE or PRESS TO REFILL | `m` |
| `/header` | `/Name`, or `/Banner` flashing for 7 s of `/jackpot` | `m` |
| `/hammer` | the hammer at the rail's foot | `m` |
| `/overlay` | nothing: sparks, a banner over everything | `m` |

`age` is seconds since that pin was last hit (about 1e9 if never): glow
while it is small. Replace a slot with `/Skin << /slot { ... } >>`; the
rest stay. Recolour the defaults with `/Palette << /key [r g b] >>`, keys:
`/body /trim /face /panel` (the cabinet), `/rail /trim /plain` (walls),
`/start /cup /lit /drain` (pockets) and `/label` (the label's text,
drawn on the dark face inside the cup: keep it light), `/socket /bulb /glint /dim`
(lamps), `/well /screen /digits /warn` (tray and counter), `/track /knob
/grip /gripheld /text /alert` (the knob), `/strike` (the hammer). A palette
alone is a new theme (the example above); a new look replaces slots
(Abyss replaces the cabinet, nails, spinners, bumpers, balls and pockets).

The standard frame's places, for a skin that draws there: the glass is
`newpath 150 280 134 0 180 arc 284 114 lineto 16 114 lineto closepath
clip newpath` (clip to it for sparks; the last `newpath` matters, or the
next `arc fill` fills the whole glass); the header is the box 20 82 118 21; the counter 190 80 92 22;
the knob's centre 240 48; the tray 16 14 164 66, its spout at 180 88.

**The mode `/jackpot`** is the default skin's own convention: while it runs
the lamps chase and the header shows `/Banner`. Start it from a hook for
your big moment: a jackpot, a boss beaten, a fever.

## Features to build with

- **Reels.** `key odds n pachinkoreelpick` gives three symbols (0 to n-1):
  one in `odds` all alike, three in ten a reach (two alike), the rest
  none. `from to stop t n pachinkoreelat` is where a reel is t seconds
  into its spin; `p n box cell proc pachinkoreel` draws the strip,
  clipped, calling proc with `s x y` for each symbol in view:

```postscript partial
/sym [seed nspins m /Hand get] 10 7 pachinkoreelpick def          % in a hook, at the spin's start
0 1 2 { /k exch def                                               % in /feature, each reel
  prev k get sym k get stops k get now spinS sub 7 pachinkoreelat
  7 [k 31 mul 106 add 254 26 44] 26
    { /y_ exch def /x_ exch def 1 add 2 string cvs dup stringwidth pop 2 div x_ exch sub y_ 9 sub moveto show }
  pachinkoreel } for
```

- **Bursts.** `m [t0 x y rx ry n] t pachinkoburst` draws n sparks flying
  out from an ellipse t seconds after a burst began (2.6 s long), seeded
  by the machine's `/Seed` and t0.
- **Lamps.** `m pts t pachinkolamps` draws bulbs, unlit while t < 0, else
  a wave chasing round them.
- **A boss.** A big bumper; in `/OnPin`, compare i with its index
  (`m /Pins get length m /Spinners get length add` for the first bumper)
  and take a point off; at 0, `pachinkomode` and `pachinkopay`. Abyss.
- **Counting by region.** `m /World get [x y w h] worldcountin`: a frenzy
  while three balls swarm round the boss, a lane full, a multiball.

## Playing it offline, and checking it

The inputs are the `click` event and the `mousedown` signal. Offline, a CSV
`t,mousedown,click!` with an `x` in the event column for each press, a row
either side of each edge (`widgets/pachinko-session.csv`). The `x` goes on
the row where the button goes down; a row just before each edge keeps
the button from reading half pressed in between. A soft shot at 1 s, then
a stream held from 3 s to 12 s:

```
t,mousedown,click!
0,0,
0.99,0,
1.0,1,x
1.05,1,
1.06,0,
2.99,0,
3.0,1,x
12.0,1,
12.01,0,
30,0,
```

Then:

```
psanim check widgets/abyss.ps --signals widgets/abyss-session.csv
psanim sheet widgets/abyss.ps --signals widgets/abyss-session.csv --count 12 -o sheet.png
```

`/Auto true` holds the knob for ever, for a demo, a film or a benchmark.
Look at a sheet over a held stream: are balls piling anywhere (a nail too
near the floor, a cup on the floor)? Do the pockets get balls? Does the
feature happen within the session? Then look at the frames after the last
ball drains: they should be still.

## Limits

One frame shape is built in (the standard 300 by 420); another needs
`/Frame false` and a skin of its own. One ball size; pins do not move;
the game's state is yours to keep in `step`. Each machine makes two worlds
(the board and the tray; one with `/Tray false`), and a movie may make 64.
