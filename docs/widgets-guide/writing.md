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
| The past of a recorded number | `/cpu 5 signalago` (5 seconds ago), `signalseries`, `signalbetween` | a recorded feed (`system`, `audio`, `"record": true`) |
| The time of day | `/clock signal`: seconds since midnight | set by every host |
| The pointer over the widget | `/mousex signal`, `/mousey signal`, `/hover signal`, `/mousedown signal` | the page, and desktop widgets on the Mac |
| The pointer anywhere | `/pointerx signal`, `/pointery signal`, from the widget's own corner | the page, and every widget on the Mac |
| A click | `/click sinceevent` (seconds since the last), `/click eventcount` | the page, and desktop widgets on the Mac |
| Sound | `/audio.level signal`, `/audio.band 16 signalbank`, `/audio.onset sinceevent` | the Mac's `audio` feed |
| The widget's own time | `now` | how long it has been open, by its `time` mode |

A fragment that reads the pointer and the clock:

```postscript partial
/x /mousex signal def                    % the pointer, in canvas units, y up
/t /clock signal 60 mod def              % seconds into the minute
/c /click sinceevent def                 % seconds since the last click
c 0.3 lt { 1 0 0 setrgbcolor } if        % flash red just after a click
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
