# psanim in the macOS menu bar

`psanim-menubar` is a menu-bar-only app (no Dock icon, no window) that
runs psanim widgets: a digital clock, a build-status light, a system
monitor, any catalog entry or program file. Each widget gets a menu-bar
item; clicking it opens a small panel with a larger view of the same
widget. Signals come from the system clock, from shell commands polled
every N seconds, from HTTP JSON endpoints, and from the machine's own
CPU, memory, network and battery counters, as a config file says. It is Swift and AppKit in
code, built with Swift Package Manager alone (no Xcode project), over the
native static library `crates/psanim-ffi` (issue #161; the library is
#160).

## Build

Needs Rust (the workspace's toolchain) and Swift 6 (the Xcode
command-line tools are enough; Xcode is not needed). macOS 14 or later.

```sh
hosts/macos/build.sh          # cargo build --release -p psanim-ffi, then swift build -c release
hosts/macos/build.sh test     # also swift test, and the --render-once self-test below
```

The binary is `hosts/macos/menubar/.build/release/psanim-menubar`. To
run SwiftPM by hand, once `target/release/libpsanim_ffi.a` exists, do it
from the repository root:

```sh
swift build -c release --package-path hosts/macos/menubar
swift test --package-path hosts/macos/menubar
```

`Package.swift` links the library by its full path, with `-liconv -lm`
(what `rustc --print native-static-libs` lists; `scripts/ffi_smoke.sh`).
As with the smoke test, build after `cargo test`, not alongside it: both
use `target/release`. After a new `cargo build`, `swift build` alone may
not relink the library (SwiftPM does not track it); `build.sh` touches a
source when the library is newer than the binary.

**The first `swift test`.** With the Swift 6.4 command-line tools, the
first `swift test` of this package at a path where it was never built
fails to compile the tests with `plugin for module 'TestingMacros' not
found`. Later runs at the same path pass, even after deleting `.build`.
Reproduced in fresh copies at new paths. In one of them, naming the
toolchain's plugin directory made the first run pass:

```sh
swift test --package-path hosts/macos/menubar \
  -Xswiftc -plugin-path -Xswiftc "$(dirname "$(xcrun --find swift)")/../lib/swift/host/plugins/testing"
```

`build.sh test` passes that flag when the directory exists. CI's Swift
6.3.3 (Xcode) did not show the error. Before this was understood the
package was moved into `menubar/`, which did not help, but it stays
there.

## Run

```sh
hosts/macos/menubar/.build/release/psanim-menubar                         # ~/.config/psanim/widgets.json
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/widgets.json
```

Without a config file it shows the clock alone and says so on stderr.
The panel has a Quit button. Other flags:

| Flag | What it does |
|---|---|
| `--render-once DIR` | No UI. Polls each feed once, then renders each widget's menu-bar view (at 2x and 1x) and panel view (2x) to PNG files in `DIR`. Each is also composited over a light and a dark background (a menu bar, a popover). A `system` feed is sampled every `every` seconds from the start to `--at`, in real time, so a widget with one takes `--at` seconds (at least one interval; the example config's monitor, 1 s at the default). Exits 1 if a widget failed without `"expect_error": true`, or if an image could not be written. Uses the same code as the app: config, feeds, load, signals, render, premultiplied `CGImage`. |
| `--at S` | With `--render-once`: seconds since the widget opened (default 1). |
| `--stats` | Every second, prints to stderr the display-link ticks, and per widget the frames drawn, the frames whose pixels were unchanged, and the ticks skipped. |
| `--timer` | Diagnostics. Paces frames with a 30 Hz timer instead of the display link, and ignores lock and sleep. The display link does not tick while the screen is locked. |
| `--open-panel NAME` | Diagnostics. Opens that widget's panel at launch, as a click would. |

## The config file

`~/.config/psanim/widgets.json`, or the path given. `examples/widgets.json`
holds the clock, the build light and the system monitor (below); the
first two:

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
    },
    {
      "name": "build",
      "source": "../widgets/build-light.ps",
      "time": "loop",
      "fps": 15,
      "menubar": { "params": { "Compact": 1 } },
      "panel": { "height": 120 },
      "signals": {
        "build": {
          "feed": "command",
          "command": "gh run list --repo PSCatLabs/psanim --branch main --limit 1 --json status,conclusion --jq '.[0] | if .status == \"completed\" then .conclusion else .status end'",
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

A widget:

| Key | Meaning |
|---|---|
| `name` | Unique; used in messages and the panel. |
| `entry` or `source` | A catalog entry (`psanim catalog` lists them), or a program file. A relative path is relative to the config file's directory, and `~` is expanded. Exactly one of the two. |
| `params` | `/Name default param` values: text, numbers or booleans, read as `--param` reads them. Arrays cannot be passed (the library has no way to write one). |
| `time` | `loop`, `hold` or `run`, as on `<psanim-widget>` (`docs/widgets.md`, "Time"). Default: `loop` if the movie declares `/Loop true`, else `hold`. A widget driven by the `clock` signal that is not a loop needs `run`: with `hold` a movie stops drawing at its end (the catalog clocks declare 24 hours), and a held movie draws only when a feed changes. A widget with a recorded signal always runs (see the recording paragraph below; a `system` feed records unless it says `"record": false`). |
| `fps` | The most frames a second to draw, never above the movie's `/FPS`. |
| `timeout_ms` | The wall-clock budget for a load and for each frame (default 1000). |
| `menubar` | `height` in points (default: the menu bar's thickness less 4, at most 20), `params` added over the widget's, and `template`. With `template: true` the frame becomes a template image: brightness becomes opacity, squared against the brightest pixel so the clock's faint unlit segments stay faint, and macOS tints it black or white to suit the bar. |
| `panel` | `height` in points (default 120) and `params`, for the larger view. |
| `signals` | Signal name to feed, below. |

A feed:

| Key | Meaning |
|---|---|
| `feed` | `clock`: local seconds since midnight, set before every frame. `command`: `/bin/sh -c command`, its standard output is the value. `http`: a GET, the JSON value at `path` is the value. `system`: the machine's `metric`, below. |
| `command`, `cwd` | The command line and its working directory. |
| `url`, `path` | The endpoint (http or https only), and a key path into the answer: `runs.0.conclusion` (a number indexes an array; no path takes the whole body). Bodies over 1 MB are refused. |
| `every` | Seconds between polls (default 60, a `system` feed 1; 1 to 86400, a `system` feed from 0.25). A poll still running when the next is due is not overlapped. |
| `timeout` | Seconds a poll may take in all (default `every`, between 1 and 30; at most 600 if given). Past it a command's whole process group is killed (TERM, then KILL half a second later), so the other processes of a pipeline go too, and an HTTP request is cancelled. |
| `map` | Text to number. Signals are numbers, so text output must be mapped. A number is read as a number unless the map names it. The text is trimmed and one pair of quotes is removed; it is looked up exactly, then ignoring case; `true` and `false` are 1 and 0. |
| `default` | The value for text the map does not name. Without it, such text is an error. |
| `initial` | The value before the first poll answers. |
| `metric`, `interface` | A `system` feed: what it reads (below), and for `net_in` and `net_out` one interface (`en0`, or a virtual one such as `utun4`) instead of the sum below. |
| `record` | Keep every reading with its time, so the movie can read the past (`signalago`, `signalseries`, `signalbetween`), instead of holding the latest value. Default true for a `system` feed, false otherwise. The host keeps the last 300 readings of each recorded signal and gives them to a movie it loads later (the panel, a reload). |

A `system` feed's `metric`, read through the host's APIs (Mach host
statistics, sysctl, IOKit power sources), never a command:

| `metric` | The signal |
|---|---|
| `cpu` | Busy share of all cores, 0 to 100, over the last interval (`host_processor_info`). |
| `cores` | Fans out: the signal is the number of cores, and `NAME0`, `NAME1` ... each core's busy share. A config does not need to know the core count. |
| `memory` | Memory used, percent of RAM: app memory, wired and compressed, as Activity Monitor's "Memory Used" counts it (`host_statistics64`, `hw.memsize`). |
| `memory_used`, `memory_total` | The same and the RAM, in bytes. |
| `pressure` | Memory pressure, 0 normal, 1 warning, 2 critical (`kern.memorystatus_vm_pressure_level`). |
| `net_in`, `net_out` | Bytes a second received and sent, over the last interval, summed over the interfaces other than loopback and the virtual ones (64-bit counters from `sysctl` `NET_RT_IFLIST2`). An interface that appears, or whose counter goes back, adds nothing that interval. The virtual interfaces left out carry traffic that a physical one carries too, or AirDrop's: `utun`, `ipsec` and `ppp` (VPN tunnels), `gif` and `stf` (IPv6 tunnels), `bridge` (the Thunderbolt bridge, a VM's bridge), `vmenet`, `awdl` and `llw`, each followed by its number. `interface` reads any one of them. |
| `battery`, `charging` | The internal battery's charge, percent, and 1 while it charges (`IOPSCopyPowerSourcesInfo`). On a Mac without a battery the signals are left unset (the program's `hassignal` says false), and this is said once on stderr, not as an error each second. |

The signals of one widget's `system` feeds with the same `every` are read
together, once an interval, from one timer. `cpu`, `cores` and the network
rates need two readings, so they are first set one interval after the
start (and after a wake, since the reading before a sleep is dropped).

A recorded signal is given to the movie with `psanim_record_signal` at
the time it came, and the host sets one more signal, `sampletime`, to the
movie time of the newest reading. A program that reads its window of the
past with `signalbetween` from `sampletime` back, rather than from `now`,
reads no clock, so the engine can tell that a frame would repeat until a
reading comes (see "Wasted frames" below). Recording needs `"time":
"run"`: on a loop the movie's clock goes back, and a reading earlier than
a track's newest starts the track again; held, the clock stops at the
movie's end, so every later reading would have one time. So a widget
with a recorded signal runs: without `time` it gets `run`, and a `loop`
or `hold` it asks for becomes `run`, with a note on stderr when the
config is read. A `system` feed records by default: to loop or hold a
widget that reads one, give each such feed `"record": false`. The engine keeps up to 100,000
readings a signal; the host gives a movie its 300-reading window again
after ten times that many, which starts each track afresh at that size.

The clock signal `clock` is always set, as the web element sets it; a
`clock` feed under another name sets that name too.

A failed poll (a non-zero exit, a timeout, an HTTP error, text with no
mapping) keeps the signal's last value, prints the reason to stderr, and
shows it in the panel as stale. Commands run with the app's PATH plus
`/opt/homebrew/bin` and `/usr/local/bin`. An app started from Finder or
Login Items has a short PATH; give a full path if a tool is elsewhere.
`gh` uses its own stored login.

## The build light

`widgets/build-light.ps` reads the signal `build`: below 70 is passed
(green), 70 to 90 running (amber), 90 and over failed (red, pulsing).
These are the catalog's `status` entry's thresholds, and it draws with
the same pkchart words as that entry (`thresholdrole`, `statuslight`,
`panel`). With `/Compact 1` (the menu bar) it draws one lamp. Otherwise
(the panel) it draws a card with the lamp, its name and the state in
words ("passed", "running", "failed"), where the `status` entry would
show the number.

It is a program file rather than the `status` entry by name for two
reasons. `status` takes its signal names as an array, and a host cannot
pass an array parameter (with the text value `Signals=build` the entry
fails: `signalago` gets a string). And it always shows the value as a
number.

## The system monitor

`widgets/monitor.ps` reads the `system` signals the example config names
(`cpu`, `core`, `memory`, `memory_used`, `memory_total`, `pressure`,
`net_in`, `net_out`, `battery`, `charging`) and `sampletime`. With
`/Compact 1` (the menu bar, a template image) it draws a sparkline of the
last 30 seconds of CPU and the CPU share as a number, 56 by 20 points. In
the panel (360 by 226) it draws four cards with pkchart's `panel`,
`sparkline` and `dial`, the words the catalog's `stat` and `gauge` entries
are made of: the CPU share, large and coloured by the catalog's
thresholds (70 and 90), a sparkline of the last minute and a bar per core;
memory as a dial, with used and total in GB and the pressure as the card's
lamp (memory that is nearly full is normal on macOS, so the dial is not
coloured by thresholds); the network's rates in and out with a sparkline
each; and, when there is a battery, its charge with a bolt while it
charges. Without one, the network card takes the whole width. A value not
come yet (the first second) is a dash. The catalog entries themselves are
not placed as components: their sparklines read a window counted back from
the clock (`signaltime`), so every frame would be drawn.

`/Window` (60) and `/BarWindow` (30) are the sparklines' seconds, and
`/Step` (1) the seconds between readings, the feeds' `every`.

## How it works

- **Threads.** Each widget has one movie handle for the menu bar and
  one for the panel. Each handle has a serial queue of its own: calls
  into the library block for up to the budget plus 0.5 s, so none is
  made on the main thread. That includes `psanim_close`: a dropped
  handle is closed on its queue, and a handle released anywhere else is
  closed on a background queue. Pixels and error text are copied on that
  queue before the next call can invalidate them. A generation number
  drops answers from a movie that has since been reloaded.
- **Pacing.** The display link of the first menu-bar item's view
  (`NSView.displayLink`, macOS 14) drives every widget. If it has not
  ticked for 2 s while nothing is paused (that item hidden by the notch
  or a menu-bar manager, say), a 30 Hz timer stands in until it ticks
  again. While it does, the widgets keep rendering at their own rates
  even if the item cannot be seen: occlusion is the only visibility the
  host reads. On each tick,
  `FramePacer` decides whether to draw, by the rules of `web/widget.js`:
  - the frame number on the movie's clock, at `min(fps, /FPS)`;
  - a change from a feed counts as an input, but the clock signal does
    not;
  - a new loop round counts as a change;
  - a stateful movie is rendered at its own ticks;
  - one frame in flight at a time.

  A surface whose window is not visible (`occlusionState`) is not ticked.
  The panel's first frame is the exception: the popover has no size until
  it has a picture. A frame whose pixels equal the last one's is not set
  on the button, so nothing is redrawn.
- **Pause.** Sleep, display sleep, screen lock (also when the app starts
  while the screen is locked), and switching to another user's session
  pause the display link and stop every feed. Waking resumes them, polls
  every feed at once, and marks every widget to draw.
- **Errors.** A failed load or frame shows a red error glyph in the item.
  The tooltip and the panel give the error's kind and message, and the
  host carries on. After `timeout`, `panic` or a failed load the movie is
  loaded again. After `limitexceeded` or `interrupt` (the movie still
  works) or `busy`, a frame is tried again. The wait grows 2, 4, 8 ... up
  to 60 s. Each `timeout` leaves a worker thread running in the library,
  which allows 64 across the process. So after three `timeout`s in a row
  (a frame drawn resets the count; a `busy` failure leaves it) a surface
  stops trying and keeps its error (restart the app to try
  again). A reload waits the full 60 s while 16 or more such threads are
  still running.
- **Feeds.** A command runs in a process group of its own, through
  `posix_spawn`, with no descriptor of the app's but its pipes. The
  polling thread reads both pipes itself (no extra thread), keeps at most
  16 KB of each, and kills the group at the timeout. A command that
  leaves a child in the background holding its output open (`cmd &`)
  is therefore reported as a timeout even when the shell itself has
  exited: the poll waits for the output to close.
- **Pixels.** The movie is loaded at the surface's height in pixels (the
  height in points times the screen's scale) with premultiplied output.
  The RGBA bytes become a `CGImage` (`premultipliedLast`, big-endian)
  without conversion. A screen change re-renders at the new size.

## What was run

On an Apple M4 Mac, macOS 27.2.1, Swift 6.4.2 command-line tools (no
Xcode; Swift Testing ships with them), one external display at scale
1.0. The screen was locked during every app run below. CI runs
`hosts/macos/build.sh test` on macos-latest (the `ffi-macos` job).

- `swift build -c release` and `swift test`: 28 tests of config parsing
  and validation, feed values (numbers, maps, defaults, quotes,
  booleans), JSON key paths and HTTP bodies, command feeds (output, a
  working directory, non-zero exit with stderr, output capped at 16 KB, a
  `sleep 10` killed at 0.5 s, a `sleep | cat | cat` pipeline past its
  timeout with no process of it left afterwards, eight timed-out
  pipelines in a row with none left and a command still working after
  them, a fast producer (`yes`) still stopped at its timeout), non-http
  URLs refused, the pacer's rules (time modes, the fps
  cap, skips until an input changes, a busy tick that keeps the change,
  a held movie at its end, a new loop round, stateful ticks), and the
  recovery policy (giving up after three timeouts in a row, a frame
  drawn in between resetting the count, `busy` leaving it). Issue #175
  added 19, for 47 in all: the `system` feed's config (defaults, every
  metric, mistakes refused); CPU busy share from tick counts (nice
  counted busy, several cores summed, counters wrapping past 2^32, no
  ticks or a changed core list giving nothing); the `cores` fan-out;
  memory used (app, wired, compressed; purgeable above internal not
  negative); the pressure levels; network rates (summed, one interface,
  a counter that goes back or an interface that appears adding nothing);
  the battery from power-source descriptions (percent and mAh, a UPS
  ignored, none present); a group sampling this Mac twice (values in
  range, the core count and RAM as `ProcessInfo` gives them, a reset
  starting over); and the log of recorded readings and the cursor that
  gives each movie what it has not had, reseeding on schedule. Issue
  #186 added 2, for 50 (with the host fixes since #175): the virtual
  interfaces left out of the network sum (a VPN tunnel and a bridge
  over the interfaces they ride on, and read when named), and a widget
  with a recorded signal running whatever `time` it names. The group sampling this Mac now waits
  twice as long each time, up to 10 s, until the CPU and network rates
  have a value, instead of once for 0.2 s.
- `--render-once` with `examples/selftest.json`, then looking at the
  PNGs: a runaway widget (`{ } loop` in its scene, `timeout_ms` 300)
  failed each surface after about 300 ms with `limitexceeded` and wrote
  the error glyph. After it, the clock (120x40 at 2x, 60x20 at 1x, panel
  540x180) and the build light as failed, passed and running (from
  `echo failure`, a quoted `"success"` and an unmapped `in_progress`, so
  100, 0 and 80) each rendered in 2 to 7 ms, load included. The template
  clock reads as dark digits on the light bar and light digits on the
  dark one, with the unlit segments barely visible. At 1x, upright digits
  (`Slant 0`, now in the examples) were visibly sharper than the
  catalog's default slant, whose diagonal strokes blur; both read.
- `--render-once` with `examples/widgets.json`: the `gh` command answered
  `queued`, mapped to 80 (amber).
- The system monitor (#175). `--render-once --at 40` and `--at 60`
  sampled this Mac (no battery) every second and rendered from the
  readings. In a run beside `top -l 7 -s 1` its CPU share over the last
  second, 47.6 percent busy, fell inside `top`'s samples over those
  seconds (34 to 73), and at moments when other work had all ten cores
  busy it read 100 on each. Memory used, 14,320,877,568 bytes (13.3 GiB),
  was below `top`'s "PhysMem: 15G used" just after, which counts file
  cache too, as Activity Monitor's "Memory Used" does not. Looked at: the menu bar at
  2x and 1x on the light and dark composites (the share reads as dark
  text on the light bar and light on the dark, 1x softer but legible; the
  sparkline's fill shows on both); the panel with and without a battery
  (the battery from command feeds giving 76 and charging, and 18); and,
  with `psanim frame` and signals from a CSV, the first second (a dash
  for every value), 100 percent and 3 percent. `psanim check` passed with
  those signals and without any.
- **Cost, with true sleep** (issue #78): `examples/widgets.json`'s
  monitor alone, `--timer --stats`, one-second readings, the panel
  closed, measured from 5 s to 65 s after launch with `ps -o time`
  (user plus system CPU of that process): 0.77 s of CPU in 60 s (about
  1.3 percent of one core), 75 MB resident. In its first 61 s the
  menu-bar surface was asked for 185 frames (2 a second, the config's
  `fps`), the engine said 123 of them would repeat (`slept`), and 62 were
  drawn, about one per reading. A second run of the same gave 0.64 s.
  The panel's view (`/Compact 0`, 226 points high), run as the menu-bar
  surface since the lock keeps a popover
  occluded: 1.03 s in 60 s, 90 MB resident; 186 frames asked, 124
  slept, 62 drawn. The clock alone, run alongside the first in the same
  way, used 1.25 s (127 frames drawn, none slept: it reads the clock).
  All of these include the 30 Hz diagnostic timer (`--timer`), which the screen lock
  made necessary; the display link was not measured. The load average
  was about 30 during the runs (other work on the machine); CPU time,
  not wall time, is what was compared.
- An HTTP feed against a local `python3 -m http.server`: `runs.0.conclusion`
  = `failure` became 100, and a 404 kept the `initial` value with the
  error printed.
- The app, run in the background and killed by PID:
  - With the display link and the screen locked, it started, detected
    the lock, paused (`paused (lock)`) and drew nothing (0 ticks).
  - With `--timer --stats` and `selftest.json` for 15 s, it stayed up
    while the runaway widget failed three times, each try about 300 ms
    and the waits between them 2 s and then 4 s. The clock drew about 2 frames a second and skipped
    the other ticks. The build lights drew every frame at 30 fps; the
    unchanged ones were all "same" (pixels equal, image not set).
  - `examples/widgets.json` with `--timer` for 20 s used 1.06 s of CPU
    and 80 MB resident. The build light at 15 fps rendered 285 frames,
    283 of them identical.
  - `--open-panel clock` drew the panel's first frame. Then its window
    reported itself occluded and no more frames were drawn. The lock is
    the likely cause, not a checked one.

## Not verified, and limits

- **Seen in a real menu bar: nothing.** The menu bar was never looked at
  on an unlocked screen, so these are untested: the clock's legibility on
  a real light or dark bar, flicker, the popover's look and placement,
  and the display link, which was never seen to tick at all: the
  default pacing is unverified end to end. Whether the panel animates
  after its first frame (its window reporting itself visible) is
  unverified too. A person should run it once, unlocked, with `--stats
  --open-panel clock`.
- **The system monitor** was not seen in a real menu bar or popover
  either (the same lock). Its battery card was drawn from command feeds
  only: this Mac has no battery, so `IOPSCopyPowerSourcesInfo` on a
  laptop (charge, charging) was not run, only the parsing of
  descriptions in the tests. The panel's cost was measured with its view
  in the menu-bar surface, not in an open popover. The per-interface
  network counters were checked only as a sum against nothing exact:
  `netstat -ib` shows en0 idle here and traffic on another interface.
- Issue #186's acceptance check was not run: a monitor left running
  for an hour, and its network numbers against Activity Monitor with a
  VPN on. The virtual interfaces left out of the sum were chosen from
  this Mac's `ifconfig -l` and what each kind carries, and tested on
  made-up counters only.
- Lock, unlock, sleep and wake transitions were not exercised (only
  "started while locked"). Neither was a screen with another scale, a
  second display (one display link, on the first item's screen), or an
  Intel Mac.
- Panics: the `panic` path (reload on a fresh thread) is the library's,
  tested in its Rust tests; it was not triggered through this host. The
  `timeout` kind (native work past the budget) was not triggered either.
  The runaway fixture is stopped by the engine's own limit.
- **Wasted frames** (issue #78). Before each frame a surface asks the
  library (`psanim_unchanged`) whether the frame would repeat the last
  picture, and does not render it if so: the engine records which time
  words, signals and events a frame read (`docs/widgets.md`, "Sleeping
  when nothing changes"). The green and amber build lights now render
  once and then sleep. Measured with `--timer --stats` for 20 s and the
  feeds fixed (`echo success`, `echo in_progress`, `echo failure`), 15
  fps, 2a1c532 against this change: the green light rendered 297 frames
  (295 with the same pixels) before and 1 after, the engine saying the
  other 297 would repeat; amber 299 (297 the same) before and 1 after.
  The red light pulses (it reads `globaltime`) and still renders every
  frame (300 before, 299 after). The clock reads the `clock` signal,
  which changes every tick, so it still renders at its `fps`. `--stats`
  prints, per surface: `asked` (frames the pacer sent), `slept` (the
  engine said they would repeat), `drawn` (rendered), `same` (rendered,
  pixels unchanged) and `skipped`.
- No pointer or key input reaches the widgets (`mousex`, `click` ...), and
  no events.
- All widgets run in one process. A runaway or panicking movie is
  contained by the library (budgets, poisoning, a fresh thread), but a
  crash in native code would take the host down. Untrusted widgets
  belong in a separate process (an XPC service), not built.
- The config is read once at launch; edit it and restart.

## Owner steps (not done)

- **Signing and notarisation.** The binary is ad-hoc signed by the
  linker. To hand it to others: wrap it in an `.app` bundle with an
  `Info.plist` (`LSUIElement` true, a bundle id), sign it with a Developer
  ID (`codesign --options runtime --timestamp`), notarise it
  (`xcrun notarytool submit --wait`), and staple the ticket.
- **Login Items.** To start it at login: the `.app` bundle, then System
  Settings > General > Login Items, or `SMAppService.mainApp.register()`
  in a signed bundle. A bare binary can be started by a LaunchAgent plist
  instead. Either way, check the PATH that commands see.
