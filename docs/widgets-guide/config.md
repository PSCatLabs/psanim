# Configuring widgets

The Mac app, `psanim-menubar`, reads one file, `widgets.json`, that lists
the widgets to run. For each widget it says what to draw (a ready-made
entry from psanim's catalog, or a program file of your own), where to
show it (the menu bar, the desktop, or floating above your windows), and
where its numbers come from: the clock, a command, a web address, the
Mac itself, or sound.

The app reads `~/.config/psanim/widgets.json`, or the file you name when
you start it (`~/psanim/hosts/macos/menubar/.build/release/psanim-menubar ~/my-widgets.json`). It reads the file
once, at start: after an edit, quit the app and start it again. [Widgets
on your Mac](mac.md) says how to build and start it.

## The shape of the file

One object with a list, `widgets`. Each widget is an object:

```json
{
  "widgets": [
    { "name": "clock", "entry": "clock-digital", "...": "..." },
    { "name": "build", "source": "~/psanim/hosts/macos/widgets/build-light.ps", "...": "..." }
  ]
}
```

(`"...": "..."` stands for the rest of each widget; the examples below are
complete.) The examples assume psanim is cloned at `~/psanim`, as on
[Widgets on your Mac](mac.md). Put several examples in one file by
listing their widgets one after another in `widgets`, separated by
commas.

## Examples

### A clock in the menu bar

```json
{
  "widgets": [
    {
      "name": "clock",
      "entry": "clock-digital",
      "time": "run",
      "fps": 2,
      "params": { "Signal": "clock", "Seconds": 0 },
      "menubar": { "template": true, "params": { "Panel": 0, "Slant": 0 } },
      "panel": { "height": 90, "params": { "Seconds": 1, "Theme": "amber" } },
      "signals": { "clock": { "feed": "clock" } }
    }
  ]
}
```

`clock-digital` is a catalog entry. Its parameter `Signal` names the
signal it reads the time from, and the `clock` feed sets that signal to
the time of day before every frame. In the menu bar it hides seconds and
its panel (`Panel 0`), draws upright digits (`Slant 0`), and is a
*template* image, so it takes the menu bar's own colour. The panel, the
larger view a click opens, shows the seconds in amber.

### A clock floating on the desktop

```json
{
  "widgets": [
    {
      "name": "desk-clock",
      "entry": "clock-digital",
      "time": "run",
      "fps": 2,
      "params": { "Signal": "clock", "Seconds": 1, "Theme": "amber", "Panel": 0, "Unlit": 0.1 },
      "place": "floating",
      "desktop": { "height": 60 },
      "signals": { "clock": { "feed": "clock" } }
    }
  ]
}
```

`"place": "floating"` gives it a window of its own above other windows
and no menu-bar item; `"desktop"` would put it below them, on the
desktop. `Panel 0` draws the digits on nothing, so only the digits show,
and `Unlit 0.1` draws the segments that are off as a faint hint (0 hides
them). The other clocks in the catalog, `clock-analog`, `clock-ledsign`
and `clock-morph`, take `Signal`, `Theme` and `Panel` too, but not all
of the rest: `clock-analog` has no `Seconds` or `Unlit` (its `Second`
picks the second hand: `"tick"`, `"sweep"` or `"none"`), and in
`clock-morph`, which has no unlit segments, `Unlit` dims the colons
only with `Blink 1`. `psanim catalog NAME` prints one's source, its
parameters at the top.

### A GitHub build light

```json
{
  "widgets": [
    {
      "name": "build",
      "source": "~/psanim/hosts/macos/widgets/build-light.ps",
      "time": "loop",
      "fps": 15,
      "menubar": { "params": { "Compact": 1 } },
      "panel": { "height": 120 },
      "signals": {
        "build": {
          "feed": "command",
          "command": "gh run list --repo PSCatLabs/psanim --limit 1 --json status,conclusion --jq '.[0] | if .status == \"completed\" then .conclusion else .status end'",
          "every": 60,
          "timeout": 20,
          "map": { "success": 0, "skipped": 0, "in_progress": 80, "queued": 80, "waiting": 80, "pending": 80,
                   "failure": 100, "cancelled": 100, "timed_out": 100, "startup_failure": 100 },
          "default": 80,
          "initial": 80
        }
      }
    }
  ]
}
```

Every 60 seconds the app runs the command, which prints the state of the
repository's latest GitHub Actions run (`success`, `in_progress`,
`failure` ...). The `map` turns that word into a number, since a widget
reads numbers: below 70 is green, 70 to 90 amber, 90 and over red. Change
`PSCatLabs/psanim` to your repository; add `--branch main` to watch one
branch. It needs `gh`, signed in.

The light is a program file, `build-light.ps`, in the psanim clone. With
`Compact 1` it draws one lamp, for the menu bar; without, a card with the
lamp and the state in words.

### A system monitor

```json
{
  "widgets": [
    {
      "name": "monitor",
      "source": "~/psanim/hosts/macos/widgets/monitor.ps",
      "time": "run",
      "fps": 2,
      "menubar": { "template": true, "params": { "Compact": 1 } },
      "panel": { "height": 226 },
      "signals": {
        "cpu": { "feed": "system", "metric": "cpu" },
        "core": { "feed": "system", "metric": "cores" },
        "memory": { "feed": "system", "metric": "memory" },
        "memory_used": { "feed": "system", "metric": "memory_used" },
        "memory_total": { "feed": "system", "metric": "memory_total" },
        "pressure": { "feed": "system", "metric": "pressure" },
        "net_in": { "feed": "system", "metric": "net_in" },
        "net_out": { "feed": "system", "metric": "net_out" },
        "battery": { "feed": "system", "metric": "battery" },
        "charging": { "feed": "system", "metric": "charging" }
      }
    }
  ]
}
```

`system` feeds read the Mac's own counters once a second, without running
a command. The monitor needs the signal names shown here. To put it on
the desktop instead, add `"place": "desktop"` and
`"desktop": { "height": 226 }`.

### Eyes that follow the pointer

```json
{
  "widgets": [
    {
      "name": "eyes",
      "entry": "eyes",
      "time": "loop",
      "fps": 30,
      "params": { "Style": "googly" },
      "place": "floating",
      "desktop": { "height": 90 }
    }
  ]
}
```

`Style` is one of `normal`, `sexy`, `creepy`, `scary`, `cartoon`,
`robot`, `sleepy`, `googly`; `Iris` sets the colour (`blue`, `green`,
`brown`, `hazel`, `grey`, `amber`, `red`, `violet`, `cyan`). The eyes
startle when clicked, so a plain drag is theirs: Command-drag to move
them. Keep `"time": "loop"`, or they stop blinking after a minute.

### A widget from your own program

```json
{
  "widgets": [
    {
      "name": "downloads",
      "source": "~/widgets/downloads.ps",
      "fps": 2,
      "place": ["menubar", "floating"],
      "desktop": { "height": 80 },
      "signals": {
        "count": { "feed": "command", "command": "ls ~/Downloads | wc -l", "every": 30 }
      }
    }
  ]
}
```

`source` is a psanim program; [Writing your own](writing.md) writes this
one. A relative path is relative to the folder of `widgets.json`, and `~`
is your home folder. This widget is in the menu bar and floating on the
desktop at once.

### Bars that move with sound

```json
{
  "widgets": [
    {
      "name": "visualizer",
      "source": "~/psanim/widgets/visualizers/bars.ps",
      "fps": 30,
      "menubar": { "template": true, "brightness": "drawn", "params": { "Compact": 1 } },
      "panel": { "height": 180 },
      "signals": { "audio": { "feed": "audio", "file": "~/Music/song.m4a" } }
    }
  ]
}
```

With `file`, the app plays the file aloud and the bars follow what you
hear. Leave `file` out to listen to the microphone: macOS
asks once for permission. Or add `"source": "output"` to hear what the
Mac itself plays (music in any app, through speakers or headphones)
instead of the room. See [the audio feed](#audio-sound) below.
`"brightness": "drawn"` lets a visualizer's menu-bar view look dimmer in
a soft passage than in a loud one ([below](#a-widget)).

## Every key

### A widget

| Key | What it does |
|---|---|
| `name` | Required, and different for each widget. Shown in messages, and the key the app remembers a desktop widget's place by. |
| `entry` | A ready-made widget from psanim's catalog, by name: `clock-digital`, `eyes` ... (`psanim catalog` lists them all). Give `entry` or `source`, not both. |
| `source` | A program file. A relative path is relative to the folder `widgets.json` is in; `~` is your home folder. |
| `params` | The program's settings: `{ "Theme": "amber", "Seconds": 1 }`. Values are text, numbers, or `true` and `false`. A list (`[1, 0, 0]`) is refused here, though a web page can pass one. |
| `time` | How the widget's clock runs: `loop`, `hold` or `run` (below). Default: `loop` if the program says it loops, else `hold`. |
| `fps` | The most pictures a second to draw (never more than the program asks for). Lower is cheaper: a clock without seconds needs 2. |
| `timeout_ms` | How long, in milliseconds, loading the program or drawing one picture may take before it counts as failed (default 1000). |
| `place` | Where it shows: `"menubar"` (the default), `"desktop"` (on the desktop, below your windows), `"floating"` (above your windows), or a list such as `["menubar", "floating"]`. Not `desktop` and `floating` together. |
| `menubar` | The menu-bar view: `height` in points (default: what fits the bar, at most 20), `params` added to the widget's, `template` and `brightness` (both below). |
| `panel` | The larger view a click opens: `height` in points (default 120) and `params` added to the widget's. |
| `desktop` | The window on the desktop or floating (next table). |
| `signals` | Where the widget's numbers come from: a name for each, and its feed (below). |
| `sound` | Whether the widget plays the sounds its program makes (next section). Off unless you turn it on. |

**Template images.** With `"template": true` in `menubar`, the picture
becomes a shape that macOS colours to suit the menu bar, dark on a light
bar and light on a dark one, as it does for its own icons. Use it for a
widget drawn in one colour, such as the clock. Leave it off for one whose
colour means something, such as the build light.

A template image has no colour, only how solid each point is.
`"brightness"` says how that follows the picture:

- `"normalized"` (the default): the brightest point of each picture is
  solid, whatever its colour, and the faint ones stay faint. Right for a
  clock or a meter. A picture that is dimmer all over looks the same.
- `"drawn"`: as bright as the program draws it, so white is solid and
  half-bright is half solid. Right for the visualizers, which draw their
  menu-bar view in white and dim it when the music is soft. (`ridgelines`
  is the exception: its lines read better with `"normalized"`, and their
  height shows the loudness.) A widget drawn in a colour would look faint.

**Sizes.** Heights are in points, as macOS measures windows. The width
follows from the program's own shape.

### The desktop window

Used when `place` has `desktop` or `floating`.

| Key | What it does |
|---|---|
| `height` | Height in points. Default: the panel's height (or 120). |
| `size` | `[width, height]` in points instead: a box the widget is fitted into, keeping its shape (with `"resize": "free"` a visualizer fills the box instead). Give `size` or `height`, not both. |
| `params` | Settings for this view, over the widget's and the panel's. A catalog clock wants `"Panel": 0` here, to float its digits with no box behind them. |
| `shadow` | `true` gives the window a shadow. Default `false`. |
| `spaces` | `"all"` (the default): on every Space (desktop) of Mission Control. `"current"`: only on the Space it opened on. |
| `click_through` | `true`: clicks go through the widget to whatever is below it. It can no longer be moved, resized or right-clicked, so place it first. Only allowed for a widget that is also in the menu bar, whose panel can still quit the app. |
| `resize` | `"aspect"` (the default): resizing keeps its shape. `"free"`: any shape; a visualizer is laid out to the window's shape and fills it (it takes the shape as its `Aspect` param, [The shape](writing.md#writing-a-visualizer)), any other widget is fitted inside. `"fixed"`: cannot be resized. |
| `position` | `[x, y]`: where its top-left corner starts, in points from the top-left of the main display. Once you move it, the place you chose wins. |

### Sound

A program can make sounds: a tick when a ball hits a pin, a chime on a
jackpot (the `sound` word, in a program that runs step by step). The
widget plays them only if you turn sound on:

```json
"sound": { "on": true, "volume": 0.6, "sounds": { "thud": "thud.wav" } }
```

| Key | What it does |
|---|---|
| `on` | `true` plays the program's sounds. Default `false`. |
| `volume` | 0 to 1 (default 0.6), for all of this widget's sounds. |
| `osc` | Also send every sound to another program, such as SuperCollider, Pure Data or Max, as OSC over the network: `"osc": "127.0.0.1:57120"` (`host:port`). Works with or without `on`. The message is in [Audio signals](../audio.md#osc-out). Default: none. |
| `sounds` | Your own sound files, by the name the program gives: `{ "thud": "thud.wav" }` plays `thud.wav` (relative to the folder `widgets.json` is in) where the program says `/thud`, at the program's loudness and place left or right (its other options, such as pitch, are for the built-in sounds, so a piano is one file a note). `{ "c4": { "file": "piano/c4.wav", "gain": 0.8 } }` also sets the file's loudness, 0 to 1, times the program's: the same map `psanim render --sounds` takes, so a film and its widget sound alike. Any other name plays psanim's built-in sound of that name (`click`, `tick`, `thud`, `knock`, `pluck`, `chime`, `tone`, `glide`, `whoosh`); a name that is neither is silent, with a message. |

Only the view you are using sounds: the full-screen view, else the open
panel, else the desktop window. The menu bar's small picture never does.
**Mute Sound**, in the widget's menu (right-click it in the menu bar or
on the desktop), silences it, and stops its OSC too. The app remembers
it: a widget you muted starts muted next time, until you choose Mute
Sound again. With an `audio`
feed of `"source": "output"`, the widget does not hear its own sounds.
A widget only in the menu bar sounds only while its panel is open, and
a desktop window that is covered makes no sound.
**Not heard yet:** see [Widgets on your Mac](mac.md#what-has-and-has-not-been-checked).

### A feed

| Key | What it does |
|---|---|
| `feed` | The kind: `clock`, `command`, `http`, `system`, `audio` or `file` (next section). |
| `command` | For `command`: what to run, as you would type it in Terminal. |
| `cwd` | For `command`: the folder to run it in. |
| `url` | For `http`: the web address (http or https) to fetch JSON from. |
| `path` | For `http`: which value in the JSON, such as `runs.0.conclusion` (a number picks from a list, counting from 0). |
| `every` | Seconds between runs or fetches, or between looks at a `file` feed's file (default 60, at least 1; for `system` 1, at least 0.25; for `file` 0.5, at least 0.1; at most 86400). |
| `timeout` | Seconds one run or fetch may take before it is stopped (default: `every`, between 1 and 30). |
| `map` | Words to numbers: `{ "success": 0, "failure": 100 }` (below). |
| `default` | The number for a word the map does not have. Without it, such a word is an error. |
| `initial` | The number before the first answer comes. |
| `metric` | For `system`: what to read (below). |
| `interface` | For `system` with `net_in` or `net_out`: one network interface, such as `en0`, instead of all of them. |
| `file` | For `audio`: a sound file to play and follow, instead of the microphone. For `file`: the file to follow. |
| `source` | For `audio` without a `file`: `input` (the microphone, the default) or `output` (what the Mac plays; macOS 14.2 or later). |
| `bands` | For `audio`: how many bars of frequencies (default 16, 1 to 64). |
| `play` | For `audio` with a `file`: `false` keeps it silent (default `true`). |
| `loop` | For `audio` with a `file`: `false` stops at its end (default `true`: it starts again). |
| `record` | `true` keeps every reading with its time, so the widget can draw the recent past (a graph); `false` keeps only the latest. Default `true` for `system` and `audio`, `false` for the others. An `audio` feed is always recorded (`false` is an error); a `clock` or `file` feed never is (`true` is an error). |

## The feeds

A widget reads numbers, called *signals*, by name. In `signals`, each
name gets a feed that sets it.

| Feed | What the widget gets | Example |
|---|---|---|
| `clock` | The time of day as seconds since midnight, fractions included, before every picture. A signal named `clock` is always set anyway (and `weektime`, the time of the week); this sets another name too. | `{ "feed": "clock" }` |
| `command` | What a shell command prints, every `every` seconds: a number, or a word turned into one by `map`. | `{ "feed": "command", "command": "cat ~/count.txt", "every": 30 }` |
| `http` | A value from a JSON web address, every `every` seconds. | `{ "feed": "http", "url": "https://example.com/status.json", "path": "builds.0.state", "map": { "ok": 0, "broken": 100 } }` |
| `system` | One of the Mac's own counters (`metric`, next table), every second. | `{ "feed": "system", "metric": "cpu" }` |
| `audio` | Sound, as a loudness and a bank of frequency bars. | `{ "feed": "audio" }` |
| `file` | Lines another program adds to a file. The one kind so far is Claude Code's agents starting and finishing, written by a hook: see [the agent visualizer](../../hosts/macos/README.md#the-agent-visualizer) for the widget, the hook and how to install it. | `{ "feed": "file", "file": "~/.local/state/psanim/agents.jsonl" }` |

When a command fails (it exits with an error, runs out of time, or prints
a word the map does not have), or a web address does not answer, the
widget keeps its last number, the panel shows the error, and the feed
tries again at the next interval.

Commands run with `/bin/sh`, with the app's `PATH` plus
`/opt/homebrew/bin` and `/usr/local/bin`. A tool installed anywhere else
needs its full path.

A `system` feed's `metric`:

| `metric` | The number |
|---|---|
| `cpu` | How busy the processor is, 0 to 100, all cores together. |
| `cores` | The number of cores, and one more signal per core, 0 to 100 each: under the name `core`, they are `core0`, `core1` ... |
| `memory` | Memory used, percent, as Activity Monitor's "Memory Used" counts it. |
| `memory_used`, `memory_total` | Memory used, and all the memory, in bytes. |
| `pressure` | Memory pressure: 0 normal, 1 warning, 2 critical. |
| `net_in`, `net_out` | Bytes a second received and sent. |
| `battery`, `charging` | The battery's charge, percent, and 1 while it charges. Not set on a Mac with no battery. |

### Audio: sound

`"feed": "audio"`, under the signal name `audio`, gives the widget
`audio.level` (how loud, 0 to 1), the bars `audio.band.0` to
`audio.band.15` (low notes first), a moment for each new sound
(`audio.onset`) and the sound's newest 21 ms as two lists of 128 numbers,
left and right (`audio.wave.l`, `audio.wave.r`), for a visualizer that
draws the waveform. Name it `audio`: that is what the visualizer and any
widget written for sound expect. A widget has at most one.

- **With `file`**: the app reads the file (WAV, AIFF or M4A; at most its
  first 6 minutes), plays it unless `"play": false`, and follows the
  sound as it is heard.
- **Without `file`**: the microphone. The first time, macOS asks whether
  to allow it, naming the app you started `psanim-menubar` from
  (Terminal, for instance). If you say no, the panel says so and the bars
  stay still. **This has not been tried yet with a live microphone:** see
  [Widgets on your Mac](mac.md#what-has-and-has-not-been-checked).
- **With `"source": "output"`** (no `file`): what the Mac plays, from
  every app, as your speakers or headphones get it, so the bars follow
  the music and not the room (macOS 14.2 or later). It needs System
  Audio Recording permission for the app that started it. Started from a
  terminal, macOS did not ask: allow the terminal by hand in System
  Settings > Privacy & Security > Screen & System Audio Recording >
  System Audio Recording Only, then quit and reopen it. Started as the
  app bundle `psanim-menubar.app` with `open`, macOS is expected to ask
  for the app itself (not seen yet). Without the permission the bars stay
  still, and after 5 s of silence the panel says that nothing is playing
  or the permission is missing. On an older Mac, a loopback device
  (an audio driver such as BlackHole, chosen as the input) should do the
  same through the microphone setting (not tried). The details are in
  `hosts/macos/README.md`, "System output: what the spike found".

## Mapping words to numbers

A widget reads numbers, but commands and web addresses often answer with
words: `success`, `"failure"`, `true`. The `map` says which number each
word means:

```json
"map": { "success": 0, "in_progress": 80, "failure": 100 },
"default": 80
```

- The answer is trimmed of spaces and line ends, and one pair of quotes
  around it is removed, so `"success"` (as `jq` prints it) is `success`.
- It is looked up exactly, then ignoring capitals.
- `true` and `false` are 1 and 0 without a map.
- An answer that is already a number is used as it is, unless the map
  names it.
- A word the map does not have is `default`; with no `default`, it is an
  error (the widget keeps its last number and shows the error).

## Time: loop, hold, run

A psanim program is an animation with a length; a widget runs for as long
as the app does. `time` says what happens at the end:

- **`loop`**: start again from the beginning, for ever. For a widget that
  repeats: a spinner, the eyes, a pulsing build light.
- **`hold`**: stop at the end and stay there. The widget still follows
  its numbers (a clock on the `clock` signal keeps the time), but
  anything animated on the program's own clock stops.
- **`run`**: keep counting past the end. For a widget written to run for
  ever, such as the catalog's clocks.

**A recorded feed always runs.** A `system` or `audio` feed, or any feed
with `"record": true`, keeps its readings with the time they came, so
the widget can draw a graph of the last minute. That only works if the
widget's clock keeps counting, so such a widget gets `"time": "run"`
whatever it asks for (the app says so in Terminal when it starts). To
loop or hold a widget that reads a `system` feed, give each of those
feeds `"record": false`; it then sees only the latest reading. An
`audio` feed is always recorded, and a `file` feed's events are stamped
with the widget's clock, so a widget with either gets `"time": "run"`
too.

## Settings for the app

These go on the command line, not in the file:

| Flag | What it does |
|---|---|
| `--stats` | Every second, print what each widget drew and skipped. |
| `--positions FILE` | Remember desktop widgets' places in another file, to try a config without moving your usual widgets (which widgets you muted is kept beside it). |
| `--render-once DIR` | Open no windows: draw each widget once into PNG files in `DIR`, and exit. Fails (exit status 1) if a widget fails. |
| `--at S` | With `--render-once`: draw as if the widget had been open `S` seconds (default 1). |
