# The Builds Passed

An 18.2 second film (1280x720, 30 fps) in one continuous story: someone types
`cargo test` at an old green terminal (in PSCat's Phosphor face), a grid of test dots fills in beside it
while the pipeline lights up a stage at a time, the tests pass and `./deploy`
ships them (the pipeline's last stage), the screen clears, the tube
shuts to a line, and the dashboard drops to the bottom of a night sky where
"Huzzah! The builds passed" bursts in with fireworks and confetti.

`--param result=fail` is the same film with a different ending: test
`net::retry_limit` fails (a red dot, a red test stage, a red flash), the
deploy stage is skipped, there is no celebration, the screen fades, and the
same dashboard settles to the bottom of an empty frame under "The builds did
not pass".

```sh
psanim render gallery/builds-passed/builds-passed.ps -o builds-passed.mp4
psanim render gallery/builds-passed/builds-passed.ps --param result=fail -o builds-failed.mp4
```

## What it is for

It is the worked example of the component API: the host is about a hundred
lines, most of them the terminal's script and the picture, and it draws
nothing but a red flash and the failure text.
Everything else is a catalog entry (`/terminal`, `/testdots`, `/pipeline`,
`/fireworks`, `/confetti`), made once with `instance` and placed with
`place`. See the section "A worked example" in
`skills/psanim/references/components.md`.

- **Instance**: each part is `/name /entry << /Params << ... >> >> instance`,
  with its own seed and parameters (`/Fails`, `/Fail`, `/Times`, `/Bursts`,
  `/Message`).
- **Place**: `/name << /At t /Box [x y w h] /Before /hold /After /hold >> place`
  puts it in time and space. The terminal is placed at its 800 x 600 box,
  the dots and the pipeline in boxes that the host animates from the
  dashboard to the stage (boxes are plain arrays, so `u pbox pend between`
  is a box). They go on paths that miss the screen and each other (#222):
  the dots drop down the right side while the tube shuts, then slide left
  along the bottom; the pipeline leaves once the screen is gone. Their
  film's `slide` moves x and size by one tween and the height by another.
- **Time comes from one place.** The terminal's session is a plan the host
  makes (`sessionplan`) and gives to the terminal as `/Plan`, so the host can
  ask it for marks (`session /built planmark`). The pipeline's stages
  start and end at marks (`/Times [ [ty tb] [tb td] [tdgo tdd] ]`, a start
  and an end for each), so no stage lights before the screen shows its
  work: the deploy stage waits, idle, while `./deploy` is typed, and runs
  from the Enter (the plan's first new-line event after the mark) until
  its output ends (#156, #222). The dots read the plan
  itself: its `/Events` say when each line is printed, so the host lists
  when each `test ` line appears and gives the list to the dots as
  `/Times`, and each dot pops in (the failure rings red) on the frame its
  line is printed (#222). Before the run a still at `/Value -1`, not
  started, shows no dot lit as running. On their own clock they ran
  behind the screen (#141). Slow the typing or add a line and everything
  after it moves.
- **Persistence, but not while scrolling.** The terminal is made twice,
  with `/Persistence` 0.6 and 0, and the host places the second whenever
  the screen's top rows differ from those of 0.2 s before: a scroll, or the
  clear before the finale. Otherwise the ghost of the old screen, one row
  off, doubled the words.
- **`componentduration`** sets the film's length: the finale starts half a
  second after the screen clears, and the movie lasts as long as the finale
  does (`fstart /cheer componentduration add`). Instances are made before the
  declaration so that it can read this.
- **Reacting to events**: the finale publishes its burst times, and the host reads
  them on the movie's clock (`/hostbursts /cheer /Bursts << /At fstart >>
  componentvalue def`). `hostbursts sincelast` is how long ago the last burst was, so the
  dashboard kicks a little bigger on every burst and settles. In the failing
  film the one event is the moment the result prints (`[tt] sincelast`), and
  it makes the red flash.
- **One host, two endings.** The whole difference is `result`, read once
  with `param`; it picks the session text, which dot fails, which stage
  fails, and whether the finale is placed.

## The face

The terminal shows its session in PSCat's Phosphor, the 8x16 video terminal
face, named once at the top of the film (`/crtface /Phosphor def`, passed as
`/Font crtface`) and loaded by the entry in its setup. A Phosphor cell is
half as wide as it is high and has no leading, against Courier's 0.6 and
1.2, so at the entry's default 50 by 18 characters the type came out the
same size as Courier's and lighter. The screen is 42 by 15 instead, which
the longest line (the failing run's last, `error: test failed, ...`, 41
characters) still fits, and the type is about a fifth larger.
Phosphor-Scan, with the entry's own scanlines turned off and more glow, was
tried and looked more like a tube close up, but read fainter on a contact
sheet, so the film keeps plain Phosphor under the entry's scanlines.

## Cost

Measured with `psanim bench` at full size: median 33.6 ms a frame for the
passing film (p95 58.6 ms in the fireworks), 34.8 ms for the failing one,
mostly the terminal's glow and the particles. Those are from before the
film used Phosphor. With it (#139) the load went from about 10 to 12 ms to
about 21 to 35 ms (two runs), Phosphor being loaded once in setup; per-frame times,
taken on a machine at a load average of about 11, were too noisy to compare.

## Render

```sh
psanim check  gallery/builds-passed/builds-passed.ps
psanim sheet  gallery/builds-passed/builds-passed.ps --count 16 --cols 4 -o sheet.png
psanim sheet  gallery/builds-passed/builds-passed.ps --param result=fail --count 16 --cols 4 -o fail.png
```
