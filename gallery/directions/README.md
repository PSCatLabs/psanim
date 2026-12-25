# Directions

A 43 second film (1280x720, 30 fps). Somebody draws a friend the way to
their house: the station, the road, the church to turn at, the bridge, the
hill. Then they take the red pen and draw the route.

## Written at the speed of a hand

No stroke in the film has a time typed in. Each part of the drawing is an
ordinary path, taken by pkink's `capture` as the pen's strokes, each with
its length; one `paintplan` writes them in order:

```postscript partial
/plan [
  0.8
  newpath (how to find us) 74 622 58 3 hand letters
  0.2 newpath 76 602 moveto 190 607 300 597 426 605 curveto drawing
  0.6 newpath station drawing
  ...
] paintplan def
<< /Duration plan /End get ... >> animation
```

- **`letters`, `drawing` and `redpen`** turn the current path into an entry
  of the plan: `/Write capture`, a `/Speed`, a `/Lift` and a colour.
  Lettering goes at 340 units a second, long lines at 640.
- **A number is a pause**, in seconds, before the next thing is said.
- **`/Lift [0.07 2200]`** in the drawings: a pen that has further to go
  takes longer to get there.
- **`/Ease`** slows every stroke a little at its two ends.
- **`/Duration plan /End get`**: change a word and the film's length
  follows.

## The pen

`plan paintpen` says where the pen is from the first stroke to the last,
and whether it is down. The film draws it there: on the paper while it
writes, a little above it, with its shadow further off, on the way to the
next stroke. When the next stroke is another pen's, the blue one is carried
off and the red one brought in; that, the entrance and the exit come from
the ends (`/First`, `/Last`) and the times of the strokes in the plan.

## Cost

A finished stroke stays on the canvas and costs nothing more. Paths are
measured once, in setup: the film loads in 25 ms and draws a frame in 0.2 ms
(`psanim bench`, one thread, Apple M4, at full size).

## Render

```sh
psanim check  gallery/directions/directions.ps
psanim sheet  gallery/directions/directions.ps -o out/directions/sheet.png
psanim render gallery/directions/directions.ps -o out/directions/directions.mp4
```
