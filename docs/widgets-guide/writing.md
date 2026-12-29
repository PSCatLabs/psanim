# Writing your own widget

A widget is an ordinary psanim program: PostScript that draws one picture
for a moment in time, run again for every frame. Nothing marks it as a
widget. The same file renders to a video with `psanim render`, plays in a
web page, and runs in the menu bar. What makes it live is its inputs:
numbers called *signals*, which the Mac app or the web page sets as they
change, and which the program reads with `signal`.

This page writes a small widget from scratch: a card that shows how many
files are in your Downloads folder, and turns amber, then red, as it
fills up. It runs on the Mac and in a page.

## You need

The `psanim` command, and for the Mac steps the app, both built from
the clone (see [Widgets on your Mac](mac.md) for getting the source and
building the app). Put both on your `PATH` for this Terminal window:

```sh
cd ~/psanim
cargo build --release
hosts/macos/build.sh
export PATH="$HOME/psanim/target/release:$HOME/psanim/hosts/macos/menubar/.build/release:$PATH"
```

## The program

Save this as `~/widgets/downloads.ps`:

```postscript
%!PS
% Downloads: how many files are waiting, from the signal /count.
<< /Size [240 80] /Duration 1 /FPS 30 /Background /transparent /Title (Downloads) >> animation

/Full 40 param /full exch def          % this many files is "full": red
/Compact 0 param /compact exch def     % 1: the number alone, for the menu bar

/roundbox {                            % x y w h r  roundbox  -
  /r exch def /h exch def /w exch def /y exch def /x exch def
  newpath
  x r add y moveto
  x w add y x w add y h add r arcto 4 {pop} repeat
  x w add y h add x y h add r arcto 4 {pop} repeat
  x y h add x y r arcto 4 {pop} repeat
  x y x w add y r arcto 4 {pop} repeat
  closepath
} def

/scene {
  /known /count hassignal def
  /n known { /count signal round cvi } { 0 } ifelse def
  /share n full div 1 min def
  % green below half full, amber below full, red at full
  share 0.5 lt { 0.30 0.85 0.50 } { share 1 lt { 1.0 0.75 0.25 } { 1.0 0.36 0.36 } ifelse } ifelse
  /cb exch def /cg exch def /cr exch def
  /label known { n 10 string cvs } { (-) } ifelse def
  compact 1 eq {
    cr cg cb setrgbcolor
    /Helvetica-Bold findfont 64 scalefont setfont
    120 label stringwidth pop 2 div sub 18 moveto label show
  } {
    0.09 0.10 0.13 setrgbcolor 0 0 240 80 14 roundbox fill
    cr cg cb setrgbcolor
    /Helvetica-Bold findfont 40 scalefont setfont
    18 28 moveto label show
    0.75 setgray /Helvetica findfont 14 scalefont setfont
    18 12 moveto (in Downloads) show
    % a bar on the right, filled to the share
    0.2 0.22 0.27 setrgbcolor 196 12 20 56 6 roundbox fill
    cr cg cb setrgbcolor 196 12 20 56 share mul 12 max 6 roundbox fill
  } ifelse
} def
```

How it reads:

- The first line after the comment declares the canvas: 240 by 80 units,
  one second long, with nothing behind it (`/transparent`), so on the
  desktop only the card shows.
- `param` gives the program its settings, with defaults. A host sets them
  by name: `"params": { "Full": 100 }` in `widgets.json`.
- `scene` is run for every frame. `/count signal` reads the number the
  host gives it; `hassignal` says whether there is one yet, so the card
  shows a dash before the first answer instead of a wrong 0.
- Nothing in it reads the time, so when the count does not change the
  picture does not either, and the engine skips the work: a widget like
  this costs nothing between changes.

## Look at it

Every step below works without the Mac app, from signals in a file.
Make a file of readings, `counts.csv`: a time in seconds, then the
signal's value:

```text
time,count
0,3
0.3,24
0.6,57
```

**Check it.** `psanim check` loads the program, draws a sample of frames
and reports errors, blank frames and the cost of a frame:

```sh
psanim check ~/widgets/downloads.ps --signals counts.csv
```

**See it.** `psanim sheet` draws several moments on one picture, here
the three readings:

```sh
psanim sheet ~/widgets/downloads.ps --signals counts.csv --at 0,0.3,0.6 -o sheet.png
open sheet.png
```

![The Downloads widget at 3, 24 and 57 files](../img/widgets/downloads-sheet.png)

Try a setting the way a host would, with `--param`, and draw one frame:

```sh
psanim frame ~/widgets/downloads.ps --signals counts.csv --at 0.3 --param Full=20 -o frame.png
```

**Run it in the Mac app.** Save this as `~/widgets/downloads.json` (or
add its widget to your `widgets.json`): a command feed counts the files
every 30 seconds. `--render-once` draws it through the app into PNG
files, menu bar and panel, without opening anything:

```json
{
  "widgets": [
    {
      "name": "downloads",
      "source": "~/widgets/downloads.ps",
      "fps": 2,
      "menubar": { "params": { "Compact": 1 } },
      "panel": { "height": 80 },
      "place": ["menubar", "floating"],
      "desktop": { "height": 80 },
      "signals": {
        "count": { "feed": "command", "command": "ls ~/Downloads | wc -l", "every": 30 }
      }
    }
  ]
}
```

```sh
psanim-menubar ~/widgets/downloads.json --render-once ~/Desktop/downloads-pictures
```

Then start the app on that file to have it live.

**Run it in a page.** Give the file to `<psanim-widget>` and set the
signal from JavaScript ([Widgets in a web page](web.md)):

```html
<psanim-widget id="dl" src="downloads.ps" style="width: 240px"></psanim-widget>
<script type="module">
  import "./widget.js";
  document.getElementById("dl").setSignal("count", 12);
</script>
```

## What a widget can read

| Input | In the program | Comes from |
|---|---|---|
| Settings | `/Name default param` | `params` in `widgets.json` or the page |
| Numbers that change | `/name signal`, and `/name hassignal` to ask if it has come | a feed, or `setSignal` in a page |
| Short text that changes | `/name (default) textsignal`: a string, the default until one is set | `setText` in a page, `psanim_set_text` in a host; `--text name=value` or a CSV column `name$` from the command line |
| The past of a recorded number | `/cpu 5 signalago` (5 seconds ago), `/cpu t signalat` (at movie time t), `signalseries`, `signalbetween` | a recorded feed (`system`, `audio`, `"record": true`) |
| The time of day | `/clock signal`: seconds since midnight; `weektime`: seconds since Monday 00:00 | set by every host |
| The pointer over the widget | `/mousex signal`, `/mousey signal`, `/hover signal`, `/mousedown signal` | the page, and desktop widgets on the Mac |
| The pointer anywhere | `/pointerx signal`, `/pointery signal`, from the widget's own corner | the page, and every widget on the Mac |
| A click | `/click sinceevent` (seconds since the last), `/click eventcount` | the page, and desktop widgets on the Mac |
| Sound | `/audio.level signal`, `/audio.band 16 signalbank`, `/audio.onset sinceevent` | the Mac's `audio` feed |
| The widget's own time | `now` | how long it has been open, by its `time` mode |

A scene's body that reads the pointer and the clock (a signal is a real
number, so `fmod`, not `mod`):

```postscript
/x /mousex signal def  /y /mousey signal def      % the pointer, in canvas units, y up
/t /clock signal 60 fmod def                      % seconds into the minute
/c /click sinceevent def                          % seconds since the last click
c 0.3 lt { 1 0 0 } { 1 1 1 } ifelse setrgbcolor   % red just after a click
x y 8 0 360 arc fill                              % a dot under the pointer
0 0 t 60 div width mul 4 rectfill                 % a line that fills once a minute
```

## Catalog entries that make good widgets

psanim comes with ready-made entries; `psanim catalog` lists them all,
with their settings, and `psanim catalog NAME` prints one's source, a
good start for your own. These are written to take live signals:

| Entry | What it is | Reads |
|---|---|---|
| `clock-digital`, `clock-analog`, `clock-ledsign`, `clock-morph` | clocks | `Signal`: the signal with the time of day (`clock`) |
| `eyes` | eyes that follow the pointer, in eight styles | the pointer anywhere, clicks |
| `gauge` | a dial filled to a value, coloured by thresholds | `Signal` |
| `stat` | a big number with a sparkline of its past | `Signal` |
| `counter` | a number counting up to a value | `Signal` |
| `progress` | a bar, ring or blocks, with a finished and a failed look | `Signal` |
| `pipeline` | build, test, deploy stages lighting up | `Signal`: the stage |
| `spinner` | a loading indicator | nothing: it loops |
| `ledmatrix` | an LED sign: a scrolling message, a ticker, a clock | settings |
| `fire` | a looping flame | nothing |

`status` and `horizon` take a list of signal names (`Signals`), which a
web page can pass but the Mac app cannot yet: on the Mac, use a program
file such as the build light (`hosts/macos/widgets/build-light.ps`
in the clone).

## Writing a visualizer

An audio visualizer is a widget on the `audio` feed: the same program in
the menu bar (small) and in its panel (large), following whatever plays.
The visualizers live in `widgets/visualizers/` in the clone, outside any
host, so the Mac app and a page can both reach them. A visualizer is a
file in the folder, and `play-visualizer.sh --list` and the tests find them
by listing it (a host's config names the file it runs). Each is also
compiled into psanim (`VISUALIZERS` in `crates/psanim/src/catalog.rs`), so
a movie can place one as a component by name, `/neon /viz-neon component`,
in every host: add a new one there too (a test fails until you do).
`bars.ps` is the first one and the one to copy. Those whose first lines say
they are ported from twiddle come from a project by the same author; the
ports are under this repository's licence.

```sh
./play-visualizer.sh --list                  # the visualizers there are
./play-visualizer.sh -v bars ~/Music/x.m4a   # play a song with one (macOS)
```

Bring a song of your own, or take a film's in the clone:
`gallery/twiddle/sunflower.ogg` or `gallery/fresh/fresh.ogg` (each film's
first lines give its credit and licence).

`goniometer.ps` (a stereo phase scope: mid up, side across) is the one to read for a visualizer that draws the waveform banks: a trail within the window, a gain that settles slowly, and the rest picture when the banks are absent.

`lasers.ps` (a club laser show: beams sweep with the groove, flash on each beat and change rig every 8 beats) is a second one to read, for a trail of afterimages drawn at earlier moments of the clock instead of kept in state.

`lasers.ps`, `tunnel.ps` and the other `audiophase` visualizers are the ones to read for a stop that eases: `audiophase` stops dead when `audioquiet` turns true, so they take pkaudio's `windphase`, which from `quietsince` bends the phase to arrive at the same place with its speed falling to 0; `lasers.ps` also holds its pose inputs as they stood when the sound fell quiet, and comes up over a third of a second when it returns (`0.3 audiorise`: 0 when the sound returns, up to 1 over 0.3 s); `tunnel.ps` uses that clock to tell the beat rings from before a silence, which its panel keeps unlit so the return swaps no ring and its menu bar drops.

`neon.ps` (a word in neon tubes on a brick wall, each letter on a band of its own, flaring on the beat, a tube buzzing on a treble jump) is the one to read for text from a parameter (`/Text (twiddle) param`) and for borrowing PSCat's font data: the letters are the skeletons in `NeonDict /CharDefs` (after `(lib/fonts/neon.ps) run`), stroked in passes of its own so one routine serves both sizes. It is also the one to read for a cheap glow on a wall that has a texture: eight stacked translucent discs a tube (0.7 ms for seven tubes) where a radial shading in an added group cost 4 ms, a buzz judged against the treble's own mean over the last two seconds (a signal read at eight past times, so it holds at any level of song) that waits until the sound has played 2 s after a silence or the start (`2 audiorise`, so the sign comes on clean), and a hum that is one tube's floor in every state, so the resting picture is just the frame with every band at 0.

`fractal.ps` (Julia sets and mandalas that morph with the energy, zoom on the beat and change form every 16 beats) is the one to read for a picture computed point by point: the escape-time loop for 16,200 cells is far past the interpreter, so a cell procedure of plain arithmetic is compiled and painted by PSCat's `kernelimage` (the menu bar's grid comes back as numbers from `kernelarray`), and the scene works out every audio-driven number first, so the procedure reads only those and a palette table.

`orrery.ps` (the sixteen bands as sixteen planets, bass inside and slow, treble outside and fast, with a comet on each beat) is the one to read for one position per band: a planet's angle is a fixed start, a drift on the shared running clock (`/audio.level 1 0 audiophase`) and `audiophase` of its own band (`/audio.band.k 0 s audiophase`), so every orbit speeds up with its own band; its trail is the same phases a half second earlier (`audiophaseat`), a comet's age is the running clock now less its beat's (`n audiobeattime`), and every phase is read at one time, `now` while the music plays and `quietsince` plus the quiet hold once it stops, so a band that stays above the quiet level in a quiet cannot keep the frame awake or jump the picture.

`waterfall.ps` (a spectrogram falling down the screen) is the one to read for a wall of cells, rows born on a fixed lattice (1/24 s in the panel, 1/12 s in the menu bar), the loudest reading in each row, drawn as one rectangle a cell and skipping the dark ones (its header has the cost), and for a rest picture that is not a pop: `QuietFor` is set a little over the wall's length, so the wall is already dark when `audioquiet` turns true.

`showcase.ps` places all the others, first together in a grid (five by four at 2:1, the columns and rows that fit another shape best), then one at a time full screen (each solo a second instance made at the shape, #387), each named, with a different transition into each, then the grid again, for ever. It is the one to read for placing visualizers as components (`/viz-` names, and `instance` with /Params for one that needs a parameter), for a reel inside a looping component (a host on the audio feed runs its clock past the end, so the show loops by itself), and for a seamless round: it ends as the dissolve back to the built grid does, and only the first round, which the movie knows from its own clock, shows the cast arriving. It is the one visualizer that does not sleep in silence: it changes scene on its own clock. It places each with `/At now sc.now sub /After /run`, so every visualizer runs on the movie's own clock and hears the sound at the moment the host plays it, as its own file would. The grid draws all nineteen every frame: a median of 17.7 ms a frame at the panel's 360 wide and 62 ms at 1920 wide, against 33 ms for the neon solo at 1920 (`psanim bench` over the fixture, 4 to 7 s and 10 to 13 s, one thread, on an Apple M4).

`fire.ps` (the Doom fire: heat rising from a floor fed by the spectrum, torn into tongues, flaring on each beat) is the one to read for a simulation done without `step`: a cell shows the floor's held bands as they were a moment ago (`heldbetween`: one grid of the past, gated and held), as long ago as the noise there says, less its height times that noise, the noise carried up by `audiophase`; and for a field of 1800 cells drawn as one indexed `image`, its grid chosen by `psanim bench` (its header has the sweep).

**What a visualizer reads.** The audio contract's names
([Audio signals](../audio.md)): `audio.band.0` to `audio.band.15`,
`audio.level` and the onsets on `audio.onset`, and nothing else, so one
file runs from the microphone, from a file the app plays, and from a
`--signals` CSV. A visualizer that draws the sound itself (a scope, a
goniometer) also reads the optional waveform banks, `/audio.wave.l 128
signalbank` and `/audio.wave.r 128 signalbank`, and says when
`/audio.wave.l.0 hassignal` is false that its host gives none
([Waveforms](../audio.md#waveforms)).

**The two sizes.** A visualizer takes `/Compact 0 param`. With 1 it is
the menu bar's view: `/Size [40 20]`, a transparent background, drawn
in white only (the menu bar shows it as a template image, recoloured for
light and dark menus; with [`"brightness": "drawn"`](config.md#a-widget) in
the config it is as faint as you draw it, so keep a quiet passage at
about a third of full white or more). With 0 it is the panel: `/Size [360 180]` on a
background of its own. The tests hold every file in the folder to these
sizes.

**The shape.** A full screen is seldom 2:1 (16:9, 16:10 and 21:9 are
common), so a visualizer can take `/Aspect 2 param`, the panel's width
over its height, and lay itself out to it (#352). pkaudio's
`shape 180 vizsize` gives the canvas: the short side stays 180 units and
the long side grows, so `/Aspect 1.777778` is 320 by 180, 21:9 is 420 by
180, a tall 9:16 is 180 by 320, and 2 is the panel's own 360 by 180, the
same bytes as a fixed size. Lines, text and circles drawn in units keep
their size; the layout spreads things across the width and up the height
(`width`, `height`, or factors such as `width 360 div`, which are exactly
1 at 2:1, so the default picture does not move). The menu bar's view
keeps its 40 by 20 whatever `/Aspect` says. A host that knows its
window's shape passes it: the Mac app's full-screen window gives the
screen's, a Mac desktop window with `"resize": "free"` gives its own
(#388), a `<psanim-widget fill>` in a web page gives its box's, and the
browser's visualizer page its stage's, in full screen and out (#435,
[Widgets in a web page](web.md#8-visualizers-full-screen)), and `psanim` takes
`--param Aspect=1.777778`. A program that does not declare `/Aspect`
ignores it and is shown in its own shape, letterboxed. The tests check
each one that takes it at 16:9, 21:9 and 9:16. Which fill:

| Visualizer | The shape |
|---|---|
| `bars` | fills: the bars spread across the width and rise up the height |
| `spectrum` | fills: the 32 bars across the width, the floor and reach in proportion to the height |
| `starfield` | fills: the field spread over all of it |
| `synthwave` | fills: the grid, mountains and stars span the width, the horizon at 0.45 of the height, the sun its own size |
| `tunnel` | fills: the rings sized by the short side, swaying across all of it; wider than 2:1, laid out as a 2:1 panel as wide would be, its top and bottom cut off, so the round rings reach the sides (#435) |
| `fire` | fills: cells of the same size, more columns when wider, more rows when taller |
| `lasers` | fills: the rigs placed across all of it |
| `murmuration` | fills: the sky, the reeds and the flock's wander spread over it |
| `neon` | fills: the wall over all of it, the word in the middle, as large as at 2:1 if it fits |
| `ridgelines` | fills: the range stretched to it |
| `scope` | fills: the screen spread over it |
| `waterfall` | fills: the wall's 64 columns across the width, its 48 rows (1/24 s each) up the height |
| `harmonograph` | fills: the figure's two swings spread to the width and the height |
| `ink` | fills: the paper is the shape, the blooms land all over it, each its own size |
| `orrery` | fills: the system along the long side (on its side when tall), seen from higher up on a squarer screen, the stars over all of it |
| `fractal` | fills: cells of the same size, the set as large, the rings further out; the cost goes with the cells, about twice 2:1's at the widest, 900 by 180, with 2.5 times the cells (the numbers are in its header) |
| `showcase` | fills: the grid of 2:1 tiles in the columns and rows that fit largest, and each solo made at the shape (those that stay 2:1 centred in it), every solo named in the same safe-area place, the caption scaled to the screen's width |
| `goniometer` | stays 2:1: its figure is square by nature, beside the graticule and the correlation bar |
| `pets` | stays 2:1: six pets on the floor, one a slot |
| `twiddle` | stays 2:1: the kitchen set is a picture of its own proportions |

**The shared words.** Load `/pkaudio use` after `animation`, or before
it when the size comes from `vizsize`. Its words are what every
visualizer would otherwise write again, each a little differently:

| Word | What it gives |
|---|---|
| `k 4 0.04 bandheld` | band k, rising at once and falling over 0.16 s, gated; `16 4 0.04 bandsheld` for the bank |
| `/audio.level 4 0.04 heldsignal` | the same for any signal |
| `/audio.band.3 t0 t1 n 0.3 heldbetween` | the band on a grid of n past times, gated and held (falling to 1/e over 0.3 s): a history in one read |
| `v gatelevel` | 0 at or below the gate, so a quiet room shows still bars |
| `16 bandgains`, `16 t bandgainsat` | how much to lift each band so the quiet ones (the treble, on most music) move; `v g liftlevel` lifts a raw reading, then gates it |
| `audiobeats`, `sinceaudiobeat` | beats so far, seconds since the last |
| `0.2 beatpulse`, `0.2 onsetpulse` | a flash on each beat or onset, fading over 0.2 s |
| `8 audiopattern` | which pattern of 8 beats this is: change formation when it changes |
| `audioquiet` | true once the sound has been quiet for 1.5 s |
| `quietsince` | when the sound was last above the quiet level (now while it is) |
| `audiotempo`, `audiobeatphase` | the tempo the beats follow (0 if none), and how far through the beat now is, 0 to 1 |
| `n audiobeattime` | the time of the nth most recent beat, 0 the newest |
| `/audio.level 0.4 1 audiophase` | the integral of 0.4 + 1 × the level: a position whose speed follows the music |
| `/audio.level 0.4 1 t audiophaseat` | the same as it was at time t |
| `/audio.level 0.4 1 windphase`, `... t windphaseat` | the same, coasting to its stop over the quiet hold instead of halting when `audioquiet` turns true |
| `0.3 audiorise` | 0 to 1 over 0.3 s from the moment the sound comes back after a quiet: 0 in a quiet and at the first reading of sound, to bring a picture up from its rest |
| `<< /Gate 0.1 >> audiorules` | change the rules, in setup; `/Gate audiorule` reads one back |
| `shape 180 vizsize` | the canvas for a shape (`/Aspect`): 180 on the short side, `[360 180]` at 2:1 |

A live feed has onsets, not beats: on a piano rag nearly every note is
an onset. pkaudio's beats follow the music's tempo, found from the
recorded bands: about 3 s into the music, a beat every period, kept in
line with the strongest flux and the bass, and none where nothing sounds, so the beat the tempo would place just after the music stops is not counted (on Maple Leaf Rag, 122 a
minute; librosa, as a reference, puts its tempo at 117.5 and its beats a
median 0.49 s apart, 123 a minute). Until then, and in music with no steady pulse,
a beat is an onset on an accent (`audio.level` at least 0.3 and rising
over the second before) at least 0.28 s after the last. A file the
analyzer read gives real beats (`audio.beat`), and then those are used,
their tempo the median of their last four intervals.
All of the words read only the recorded past and the time, so a
visualizer needs no state, and it looks the same live as from a CSV.

**Silence.** When `audioquiet` turns true, draw a resting picture. The
host sleeps through frames that would come out the same as the last
(see [Widgets: design](../widgets.md)), and a visualizer at rest in
silence must let it: read steady things only (the held bands, which rest
at 0; `beatpulse` and `onsetpulse`, which rest at 0 between flashes),
not `sinceaudiobeat`, `sinceevent` or `now`, which change every frame.
The tests check that every visualizer in the folder sleeps through the
fixture's silence, in both sizes. A frame that reads more than 4096
inputs never sleeps, and each held read is `steps` of them: sixteen
bars and sixteen caps at `6 0.04` and `8 0.06` (bars' panel) are 224.
Placing a component in the movie's own scene is not a read of the clock: the component's own reads count, so one at rest, as `twiddle.ps`'s Twiddle is asleep, lets the frame sleep, waking when it appears or goes (its `/At`, its end; placed inside a time scope or another component, it reads the clock).

**The treble is quiet.** On most music the upper bands are far below the
middle ones: on Maple Leaf Rag, in the reference producer's analysis, the
band from 3.6 to 5.2 kHz reads about 0.04 when the middle reads 0.5, and
the three bands above it read 0 nearly always (almost nothing there
clears −60 dB). Gated at
0.08, the right of a spectrum rests flat. `16 bandgains` gives, for each
band, how much to lift it so that its recent peak meets the loudest
band's: 1 for the loudest, at most /BandLift (4) for one far below it.
A band's peak rises at once and falls /BandFall (0.05) a second while
the sound is heard, and stands still in the quiet, so a quiet frame can
still sleep, and a passage quiet in every band stays quiet. Multiply a
raw reading by its gain before the gate (`v g liftlevel`), and for a
reading of the past use the gains of its time (`16 t bandgainsat`), so a
loud note now does not change a row drawn a second ago. /BandEven 0.5
goes half the way, keeping some of the music's tilt. A band that reads 0
stays 0: no lift can show what is not there. It is opt-in: a visualizer
that does not call it is unchanged.

**Onsets are many in real music.** A producer reports an onset where
the spectrum's bands rise more than they have lately been rising
([Audio signals](../audio.md), "Onsets"): each kick and hat, and each
note of a piano over its own ringing, some 350 a minute on Maple Leaf
Rag. So `onsetpulse` flickers on busy music: flash on beats
(`beatpulse`), and keep onsets for small sparks.

**A speed that follows the energy.** A frame has no memory, so motion
whose speed varies cannot be added up frame by frame. `audiophase` does
it natively: `/audio.level base k audiophase` is the integral over time
of base + k × the level, each reading holding until the next. It costs
the same every frame, goes on across old readings let go, is the same
live and from a CSV, and stops at the moment `audioquiet` turns true, so
a picture drawn from it comes to rest where it is (no jump to a resting
picture) and goes on from there when the sound comes back. `lasers.ps`
sweeps its beams by it. `synthwave.ps` puts its grid lines and sun
stripes on a lattice of it: evenly spaced, rushing in as it grows.

`tunnel.ps` (rings rushing down a tunnel) is the one to read for things that are launched and then fly: a ring is launched every 0.2 of the tunnel's travel (`audiophase`) and at each of the last beats (`n audiobeattime`, the travel then from `audiophaseat`), and its depth is how far the tunnel has travelled since, with no state kept.

`starfield.ps` (flying through stars) is the one to read for a kick that adds to a position instead of flashing: each beat's lurch is a settled ease in the travel (`audiophase` plus the beat count times the lurch, less what each recent `n audiobeattime` has yet to give), so the ship surges on the beat, stays ahead and is never pulled back, and a streak is the distance the speed covers in 0.03 s.

**In time with the beat.** `audiotempo` and `audiobeatphase` give the
tempo the beats follow and how far through the beat now is: a sway or a
step can move in time between beats, not only jump on them. They are 0
while no tempo is followed (the first seconds, music with no steady
pulse), so keep a fallback. The catalog's Twiddle, listening (`/Beat
/audio`), takes each step as long as the tempo's beat.

`pets.ps` (twiddle's troupe of six cartoon animals) is the one to read for a cast drawn with pkfigure's rig, a formation for each pattern of 16 beats (`16 audiopattern`), and a step on each beat read from `n audiobeattime`, which a quiet frame may read.

`scope.ps` (an oscilloscope) is the one to read for drawing the waveform banks: `/audio.wave.l 128 signalbank` and `.r`, already triggered by the producer, a gain that follows a peak hold of `audio.level` (the banks have no past to read), a bloom under the trace instead of a persistent fade (which could not sleep), and `/audio.wave.l.0 hassignal` for a host that gives none.

`ridgelines.ps` (the spectrum's recent past as stacked ridges, each one moment's sixteen bands) is the one to read for drawing the past: a grid of times read with `signalbetween` (16 reads a frame, one a band), so each ridge keeps its shape and only slides, `signalseries` for the resting frames, and a nearer shape hiding what is behind it (a fill in the panel, a clip in the transparent menu bar).

`ink.ps` (each beat drops a bloom of ink on paper that spreads, feathers and dries lighter) is the one to read for something a persistent movie would paint and keep, drawn instead from the recorded past: each of the last beats (`n audiobeattime`, until one is older than the ink lasts) is a bloom whose colour and size are the bands and the level read at that moment with `signalat` (the colour set against the same reading at those of the 15 beats before that were about as loud, so it varies on any mix and a change of level is not a change of colour, #483, #566), and whose age is the running clock (`/audio.level 1 0 audiophase`) now less at its beat, so the page holds still in a quiet and goes on without a jump.

`harmonograph.ps` (a two-pendulum figure) is the one to read for a choice that must not flicker: the two loudest bands pick a snapped ratio, but only once an epoch of a second, from the mean of the second before it, so the choice is a pure function of the epoch's number and the new figure fades in over the old for half a second.

`murmuration.ps` (a starling flock that tightens on the bass, swirls with the energy and bursts on strong beats) is the one to read for many things moving as one with no state and no `step`: each bird has a fixed place in the flock, a noise field of that place and the flock's travel (`audiophase`) folds it, and a beat louder than the second before it throws the flock outward for half a second.

`spectrum.ps` (cava-style bars with gravity, held peak caps and a reflection) is the one to read for motion that is a function of a band's recent past: a bar's parabolic fall and a cap's hold and fall are the largest of the readings less a penalty for their age, read on a grid of times fixed on the clock so a held peak stands still, with no state kept.

A small visualizer, whole:

```postscript
%!PS
/Compact 0 param /compact exch def
compact 1 eq
  { << /Size [40 20] /Duration 60 /Background /transparent >> animation }
  { << /Size [360 180] /Duration 60 /Background [0.05 0.05 0.08] >> animation }
ifelse
/pkaudio use
/scene {
  /bands 16 4 0.04 bandsheld def
  /pulse 0.15 beatpulse def
  compact 1 eq { 1 setgray } { 0.3 0.8 0.3 pulse mul add 0.9 sethsbcolor } ifelse
  /w width 16 div def
  0 1 15 { /k exch def
    w k mul 0 w 0.8 mul bands k get height mul 1 max rectfill
  } for
  audioquiet compact 0 eq and {
    /Helvetica findfont 11 selectfont 0.5 setgray 12 160 moveto (quiet) show
  } if
} def
```

**Checking one.** The folder has a fixture, `fixture/music.csv`: half a
second of silence, then synthetic music to 22 s (a kick on every beat at
120 bpm, a chord every two bars, a hat on each off-beat), 6 s of it
24 dB down, 6 s of silence and 4 s of music again. `scripts/gen_music_fixture.sh` writes it. Check a
visualizer over it in both sizes, and look at it:

```sh
psanim check widgets/visualizers/bars.ps --signals widgets/visualizers/fixture/music.csv --param Compact=0 --to 38
psanim check widgets/visualizers/bars.ps --signals widgets/visualizers/fixture/music.csv --param Compact=1 --to 38
scripts/visualizer_sheets.sh bars    # out/visualizers/bars-panel.png and bars-compact.png
```

`cargo test` runs the same check for every file in the folder, and the
sleep test above. Name the fixture in the file's header, as
`% Signals: fixture/music.csv` (the line every visualizer has):
`scripts/compare_renders.sh` plays the file with the recording it names,
at its panel size and at its menu-bar size.

**Frame time.** A menu-bar widget draws up to 30 frames a second while
music plays, so measure:

```sh
psanim bench widgets/visualizers/bars.ps --signals widgets/visualizers/fixture/music.csv --param Compact=0 --to 38
```

`bars.ps` takes a median 0.17 ms a frame for the panel (on an Apple
M4). Most of a widget's cost on the Mac is the app's, per frame (the
image made and shown), not the program's, so keep the program well
under a millisecond and let silence sleep.

## Writing a pachinko game

A pachinko game is a widget too: `widgets/pachinko.ps` (Starfall, a slot
and a jackpot) and `widgets/abyss.ps` (a deep-sea boss with health) are
both built on `pkpachinko`, which takes the board as data, the game as a
few hooks and the look as a skin, and does the knob, the launch, payouts,
the tray, the ball count and sleep. The chapter for writing one is
[pachinko.md](../../skills/psanim/references/pachinko.md); a whole game
there is thirty lines.

Copy the shape of either widget: parameters first (`Start`, `Seed`,
`Auto`), the board, the game's state and hooks, the skin, then
`/m << ... >> pachinkonew def` and the two one-line `step` and `scene`.
Give it a scripted session (`widgets/abyss-session.csv`: a soft shot, a
half press, then a held stream) and look at it the usual way:

```sh
psanim check widgets/abyss.ps --signals widgets/abyss-session.csv
psanim sheet widgets/abyss.ps --signals widgets/abyss-session.csv --count 12 -o abyss.png
psanim bench widgets/abyss.ps --param Auto=1 --from 5 --to 25
```

Under a held stream (`Auto=1`) Starfall takes a median 2.6 ms a frame and
Abyss 3.6 ms, natively on an Apple M4. Both sleep once the last ball has
drained: a game keeps that by drawing ambient motion on the world's clock
(`m /World get /Time get`) and never reading `now` in the scene at rest.
`tests/pachinko.rs` checks both sessions, their replay and their sleep.

## Going further

- [Writing an animation](../authoring.md): the tutorial for psanim
  programs in general.
- [Vocabulary](../../skills/psanim/references/vocabulary.md): every word
  psanim adds to PostScript.
- [State, inputs, blur](../../skills/psanim/references/modes.md):
  signals, events and recorded readings in depth.
- [Widgets: design](../widgets.md): how hosts talk to widgets, and why
  they work as they do.
- The psanim skill for AI coding agents, in `skills/psanim/` in the
  clone: point an agent at it to write a widget for you, then check its
  work with `psanim check` and `psanim sheet`.
