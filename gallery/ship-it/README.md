# Ship It

A 37.6 second night shift (1280x720, 30 fps): someone types at an old
green terminal, in PSCat's Phosphor face, builds a release, watches one test go red, fixes it with a
one-line `sed`, runs the tests again and ships. A pipeline, a progress bar
and a grid of test dots keep score beside the screen, and when the deploy
finishes the banner prints, the release spinner closes into a check and a
ring of green light leaves the monitor, fading out before it reaches the
scoreboard (#560).

## What it is for

It is the first piece made almost entirely of catalog entries. The
terminal, the scoreboard and the typing are not drawn here: this file says
what is typed and what comes back, and what happens when.

- **`/terminal`** shows the session (phosphor glow, scanlines, a bowed
  screen, grain, persistence, a warm-up from a line of light).
- **`/pipeline`**, **`/progress`**, **`/testdots`** and **`/spinner`** are
  placed beside it, each started by a *mark* in the session.

The session is one array of items, made into a plan with `sessionplan`:

```postscript partial
/session [
  [/type (./run-tests) << /Think 0.9 >>]
  [/mark /tests]
  [/lines tests1 0.11]                  % 24 lines, one every ~0.11 s
  [/mark /failed]
  [/out (1 failed, 23 passed\n  net::retry_limit: expected 3, got 4)]
  [/type (sed -i 's/< 3/<= 3/' net/retry.c) << /Speed 1.5 /Slips [1] >>]
] 5 << /Prompt (vault# ) >> sessionplan def
/tt session /tests planmark def         % when the tests started
/tf session /failed planmark def        % and when the last line was out
```

The pipeline is timed from those marks, a start and an end for each
stage (`/Times [ [tb tbarend] [tt tf] ... ]`): each stage runs from the
Enter that starts it to the line that ends it, so the build chip passes
as `build ok` prints and the ship chip waits, idle, while `./deploy
--prod` is typed (#222). Changing a typing speed or adding a line to the
output moves it with them. The terminal is given the plan (`/Plan session`) rather than the
script, so the movie and the screen agree on every time.

The bar and the dots go further: they read the plan itself. A plan is
data, and its `/Events` say when each line is printed (and its `/Texts`
what it says), so the film lists when each test line appears and when the
progress line first reads 0%, 5%, ... 100%, and gives those lists to the
dots and the bar as `/Times` (#222). Each dot pops in, and the failure
rings red, on the frame its line is printed; the bar glides from step to
step while its label reads the step the screen shows, and at 100% it
turns green and shines. Timed on their own clocks they drifted from the
screen: at 9.4 s the screen said 15% and the bar 21% (#141). Stills, one
for each value, kept them in step but lost the pop, the ring and the
smooth fill. Before the tests start the dots are a still at `/Value -1`,
not started, so no dot is lit as the next one to run while the screen is
still building (#156).

## The face

The terminal is set in PSCat's Phosphor, the 8x16 video terminal face,
named once at the top (`/crtface /Phosphor def`, passed as `/Font
crtface`). The screen is 44 characters by 16 rows (the entry's default is
50 by 18) so the face, which is lighter than Courier-Bold, is about an
eighth larger; the widest lines (the SHIPPED banner, 43 characters, and the
login line) still fit, and the last screen still runs from the passing
tests to the prompt. Phosphor-Scan was tried on The Builds Passed, the
sister film, and read fainter on a contact sheet.

## Techniques

- `typingplan` / `sessionplan` / `planmark`: the human rhythm (bursts,
  word pauses, a thinking pause, a slip to a neighbouring key that is
  noticed, backspaced and retyped: `/Slips [4]` forces one) comes from
  the seed.
- Phosphor persistence by asking for the screen at `t - lag`: `screenat`
  is a pure function of time, so the ghost of a scrolled line is a second
  call, not stored state. A pure movie throughout. While the screen
  scrolls, though, that ghost is the whole old screen one row off, and
  the words double. So there are two terminal instances, the same but for
  `/Persistence` (0.45 and 0), and the film places the second whenever
  the top two rows differ from those of 0.2 s before (the entry's longest
  lag): a scroll or a clear.
- `during` to swap the first pipeline and test grid (failed) for a second
  pair (green) when the tests are run again, and to change the progress
  bar's caption from BUILD to DEPLOY. At the rerun's Enter the tally goes
  to the new run, and the first run's dots, placed again without their
  tally (`/Label false`), fade out over the new grid until its first test
  line prints (#560).
- The release spinner is a still, faint track until the Enter of
  `./deploy --prod`; it spins only while the release goes out, as the
  pipeline's ship stage does (#560).
- `/After /hold` on every placed entry, so each keeps its last picture.

Cost, measured with `psanim bench` while the machine was busy (load
average 18 to 31, so these are upper bounds): about 42 ms a frame for the
whole piece at 1280x720; the terminal alone about 28 ms at 960x720, of
which the glow is a quarter or so (`/Glow 0` measured 20 ms); each of the
pipeline, progress bar, test dots and spinner under 1 ms. Those are from
before the film used Phosphor. With it (#139) the load went from about 6 to
about 19 to 24 ms, Phosphor being loaded once in setup; per-frame times,
taken at a load average of about 11, were too noisy to compare.

## Render

```sh
psanim check  gallery/ship-it/ship-it.ps
psanim sheet  gallery/ship-it/ship-it.ps -o sheet.png
psanim render gallery/ship-it/ship-it.ps -o ship-it.mp4
```
