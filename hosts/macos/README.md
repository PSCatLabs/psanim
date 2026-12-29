# psanim in the macOS menu bar and on the desktop

`psanim-menubar` is an app with no Dock icon that runs psanim widgets: a
digital clock, a build-status light, a system monitor, any catalog entry
or program file. A widget gets a menu-bar item, whose click opens a small
panel with a larger view of the same widget, or a window of its own on
the desktop or floating above other windows (issue #203), or both. Signals come from the system clock, from shell commands polled
every N seconds, from HTTP JSON endpoints, and from the machine's own
CPU, memory, network and battery counters, and from sound (the
microphone or a file), as a config file says. It is Swift and AppKit in
code, built with Swift Package Manager alone (no Xcode project), over the
native static library `crates/psanim-ffi` (issue #161; the library is
#160).

This README is the developer reference. The user guide, for someone who
wants to install, run and configure widgets, is
[Widgets on your Mac](../../docs/widgets-guide/mac.md) and
[Configuring widgets](../../docs/widgets-guide/config.md), also on the
docs site.

## Build

Needs Rust (the workspace's toolchain) and Swift 6 (the Xcode
command-line tools are enough; Xcode is not needed). macOS 14 or later.

```sh
hosts/macos/build.sh          # cargo build --release -p psanim-ffi, then swift build -c release
hosts/macos/build.sh test     # also swift test, and the --render-once self-test below
```

The binary is `hosts/macos/menubar/.build/release/psanim-menubar`.
Beside it `build.sh` makes `psanim-menubar.app` (#677), the same binary
in an app bundle: its `Contents/Info.plist` is `menubar/Info.plist` (the
usage strings) with a bundle's keys added (`CFBundleIdentifier`
`com.pscatlabs.psanim-menubar`, `CFBundleExecutable`, `LSUIElement` true
for no Dock icon, `LSMinimumSystemVersion` 14.0, the workspace version),
signed ad hoc (`codesign --sign -`). It is for the system output feed's
permission ("System output: what the spike found"): opened with `open`,
the app is the one macOS asks about and records the grant for, not the
terminal. Being signed ad hoc, its identity is its code hash, which
changes with every build, so a grant may not survive a rebuild (expected,
not tried; what then helps, removing the entry and granting again, is not
tried either). `build.sh test` checks the bundle (`plutil -lint`, the keys,
`codesign --verify --strict`, the signing identifier) and runs its binary's
`--render-once` self-test to `target/menubar-selftest-app/`. Nothing is
installed: the bundle stays in `.build`; copying it elsewhere (not
`/Applications` for a build that changes) is expected to work the same
(not tried).

To run SwiftPM by hand, once `target/release/libpsanim_ffi.a` exists, do it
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

From the app bundle, for the system output feed's permission, open it
with `open`, so that macOS counts the app, not the terminal, as the one
asking. `open` starts it in `/`, so give absolute paths, and send its
output to a file to read it (`-W` waits until it quits; Quit is in the
panel), and `tail -f` the file from another window (`--stderr "$(tty)"`,
to the terminal itself, was not tried):

```sh
open -W -n --stderr /tmp/psanim-menubar.log hosts/macos/menubar/.build/release/psanim-menubar.app \
  --args "$PWD/hosts/macos/examples/visualizer-output.json" --stats --open-panel visualizer
```

Its binary run directly (`psanim-menubar.app/Contents/MacOS/psanim-menubar`)
behaves as the bare one, the terminal included.

Without a config file it shows the clock alone and says so on stderr.
The panel has a Quit button. Other flags:

| Flag | What it does |
|---|---|
| `--render-once DIR` | No UI. Polls each feed once, then renders each widget's menu-bar view (at 2x and 1x) and panel view (2x) to PNG files in `DIR`. Each is also composited over a light and a dark background (a menu bar, a popover). A `system` feed is sampled every `every` seconds from the start to `--at`, in real time, so a widget with one takes `--at` seconds (at least one interval; the example config's monitor, 1 s at the default). A `file` feed is read at once: a replay's lines up to `--at`, or a live file's tail as if the widget had opened `--at` seconds ago. Exits 1 if a widget failed without `"expect_error": true`, or if an image could not be written. Uses the same code as the app: config, feeds, load, signals, render, premultiplied `CGImage`. |
| `--at S` | With `--render-once`: seconds since the widget opened (default 1). |
| `--gap A-B` | With `--render-once`: the `system` feeds stop from A to B seconds, as under a screen lock. The gap is marked at A, no sample is taken in it, and each feed forgets its last sample, so a rate's first value comes one interval after B. For seeing how a widget draws a gap without locking the screen. It does not run the app's stop and start of the pollers (`Widget.stopFeeds`). |
| `--desktop-box WxH` | With `--render-once`, repeatable: also draws each desktop or floating widget with `"resize": "free"` as its window shows it in a box of W by H points (2x, transparent around the picture, and over a light and a dark desktop), as `NAME-desktop-WxH.png`, through the same shape, size and placement code as the window (it always passes the shape; the app passes none to a window within 1% of the movie's own shape, which loads that shape anyway). For checking a free window at several shapes without the screen. |
| `--stats` | Every second, prints to stderr the display-link ticks, and per widget the frames drawn, the frames whose pixels were unchanged, and the ticks skipped, and per surface `ms R/I/M`: the mean milliseconds per frame drawn in that second spent in the movie's render, making the `CGImage`, and on the main thread. |
| `--timer` | Diagnostics. Paces frames with a 30 Hz timer instead of the display link, and ignores lock and sleep. The display link does not tick while the screen is locked. A full-screen window is drawn even while macOS counts it as covered (as it does under the lock), so its frames can be timed there. |
| `--open-panel NAME` | Diagnostics. Opens that widget's panel at launch, as a click would. |
| `--full-screen NAME` | Opens that widget full screen at launch ("Full screen" below). |
| `--screen N` | With `--full-screen`: on the Nth display in `NSScreen.screens` (1, the default, is the display with the menu bar). |
| `--full-screen-native` | Diagnostics. Renders full screen at the window's whole pixel size (at most 4096 a side), never lowered for slow frames. |
| `--positions FILE` | Where desktop widgets' positions, sizes and locks are kept (default `~/Library/Application Support/psanim/desktop-widgets.json`), and beside it, in `sound-muted.json`, the widgets muted from their menus. For trying a config without moving the widgets you use. |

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
| `time` | `loop`, `hold` or `run`, as on `<psanim-widget>` (`docs/widgets.md`, "Time"). Default: `loop` if the movie declares `/Loop true`, else `hold`. With `hold` the movie's time stops at its end (the catalog clocks declare 24 hours), but the widget is still asked for a frame at its `fps` with the new `clock` signal, so a clock on the signal keeps the time; a held movie that reads no clock and no changed feed sleeps in the engine. A clock that also animates on movie time wants `run`. A widget with a recorded signal always runs (see the recording paragraph below; a `system` feed records unless it says `"record": false`). |
| `fps` | The most frames a second to draw, never above the movie's `/FPS`. |
| `timeout_ms` | The wall-clock budget for a load and for each frame (default 1000). |
| `menubar` | `height` in points (default: the menu bar's thickness less 4, at most 20), `params` added over the widget's, `template` and `brightness`. With `template: true` the frame becomes a template image: brightness becomes opacity, and macOS tints it black or white to suit the bar. `brightness` says how: `"normalized"` (the default) squares each pixel against the frame's own brightest, so any ink colour is solid and the clock's faint unlit segments stay faint; `"drawn"` keeps the brightness as drawn (white is opaque, in every frame), so a visualizer's soft passages are dimmer than its loud ones and its beats flash (#607). |
| `panel` | `height` in points (default 120) and `params`, for the larger view. |
| `place` | Where the widget is shown: `"menubar"` (the default), `"desktop"` (a window on the desktop, below other windows) or `"floating"` (above other windows), or a list: `["menubar", "desktop"]`. Desktop and floating exclude each other. |
| `desktop` | The desktop or floating window, below. |
| `signals` | Signal name to feed, below. |
| `sound` | `on` (default `false`), `volume` (0 to 1, default 0.6), `sounds` (a name to a file) and `osc` (`host:port`, default none): the movie's sounds, "Sound out" below. |

The `desktop` block (used when `place` has `desktop` or `floating`):

| Key | Meaning |
|---|---|
| `height` | Height in points. Default: the panel's `height` (or 120). The width follows the movie's shape. |
| `size` | `[width, height]` in points instead: a box the movie is fitted into, its shape kept (with `resize` `free`, a movie that takes `Aspect` is laid out to the box's shape, see "Resizing"). Give `size` or `height`, not both. |
| `params` | Parameters over the widget's and the panel's: the desktop view starts as the panel's view. A catalog clock wants `"Panel": 0` here, to draw its digits on nothing rather than on its rounded panel. |
| `shadow` | `true` gives the window a shadow. Default `false`: nothing around the movie's own pixels. |
| `spaces` | `"all"` (the default): on every Space. `"current"`: on the Space it opened on. |
| `click_through` | `true`: the window ignores the mouse, and clicks go to whatever is below. It cannot then be moved, resized or given its menu: place it first (or give `position`), then set this. Only with `"menubar"` in `place` too (the config is refused otherwise): the menu-bar item's panel is then the way to quit. |
| `resize` | `"aspect"` (the default): resizing keeps the movie's shape. `"free"`: any box; a movie that takes `/Aspect` (a visualizer) is laid out to the box's shape and fills it, any other is fitted inside it and transparent around. `"fixed"`: not resizable. |
| `position` | `[x, y]`: the top-left corner's first place, in points from the top-left of the main display. Without it a widget starts at the top right of the primary display (the one with the menu bar in System Settings' arrangement), each further one below the last, by its real height and a 20-point gap. Once the widget is moved or resized, the remembered place wins. |

A feed:

| Key | Meaning |
|---|---|
| `feed` | `clock`: local seconds since midnight, set before every frame (`clock` and `weektime` are set anyway; this sets another name). `command`: `/bin/sh -c command`, its standard output is the value. `http`: a GET, the JSON value at `path` is the value. `system`: the machine's `metric`, below. `audio`: sound, analyzed into the audio contract's signals ("The audio feed" below). `file`: a JSON-lines file another program appends to, tailed ("The agent visualizer" below). |
| `command`, `cwd` | The command line and its working directory. |
| `url`, `path` | The endpoint (http or https only), and a key path into the answer: `runs.0.conclusion` (a number indexes an array; no path takes the whole body). Bodies over 1 MB are refused. |
| `every` | Seconds between polls (default 60, a `system` feed 1; 1 to 86400, a `system` feed from 0.25). A poll still running when the next is due is not overlapped. |
| `timeout` | Seconds a poll may take in all (default `every`, between 1 and 30; at most 600 if given). Past it a command's whole process group is killed (TERM, then KILL half a second later), so the other processes of a pipeline go too, and an HTTP request is cancelled. A `system` reading (a Mach or IOKit call, which cannot be cancelled) that takes longer, the longest `timeout` of the feeds read with it, fails each of their signals with a reason in the panel and on stderr; no new reading starts until it returns, and its answer is dropped. `--render-once` reads without a limit. |
| `map` | Text to number. Signals are numbers, so text output must be mapped. A number is read as a number unless the map names it. The text is trimmed and one pair of quotes is removed; it is looked up exactly, then ignoring case; `true` and `false` are 1 and 0. |
| `default` | The value for text the map does not name. Without it, such text is an error. |
| `initial` | The value before the first poll answers. |
| `metric`, `interface` | A `system` feed: what it reads (below), and for `net_in` and `net_out` one interface (`en0`, or a virtual one such as `utun4`) instead of the sum below. |
| `file`, `source`, `bands`, `play`, `loop` | An `audio` feed: a sound file instead of the microphone; without a file, what it hears (`source`: `input`, the microphone, the default, or `output`, what the Mac plays, macOS 14.2 and later: "The audio feed" below); how many bands (default 16, 1 to 64), whether a file is played aloud (default true) and whether it starts again at its end (default true). |
| `file`, `format`, `window`, `slots`, `replay`, `stale`, `settle` | A `file` feed: the file (relative to the config file, `~` expanded), how its lines are read (`agents`, the only format so far and the default), the seconds its `started` and `finished` counts span (default 10), how many agents are drawn at once (default 8, 1 to 32), whether to play the file from its first line at the widget's start instead of following its end (default false), the seconds after which an agent still running is forgotten (default 7200), and the seconds a `SubagentStop` is held in case another follows for the same agent (default 5, 0 to 60; 0 finishes an agent at its first stop). Its `every` defaults to 0.5 (at least 0.1). |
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
| `net_in`, `net_out` | Bytes a second received and sent, over the last interval, summed over the interfaces other than loopback and the virtual ones (64-bit counters from `sysctl` `NET_RT_IFLIST2`). An interface that appears, or whose counter goes back, adds nothing that interval, except a wrap: this process is given only the low 32 bits of each counter (on macOS 27.2; `netstat -ib` shows the whole count), so a counter steps back every 4 GB. A step back is counted as a wrap, the bytes up to it and after it, when the interface's packet count went on and that many bytes could cross a 10 Gbit/s link in the interval; otherwise it is a reset (a new interface of the same name, whose packets start again too). An interval over which more than 4 GB crosses one interface reads low. The virtual interfaces left out carry traffic that a physical one carries too, or AirDrop's: `utun`, `ipsec` and `ppp` (VPN tunnels), `gif` and `stf` (IPv6 tunnels), `bridge` (the Thunderbolt bridge, a VM's bridge), `vmenet`, `awdl` and `llw`, each followed by its number. `interface` reads any one of them. |
| `battery`, `charging` | The internal battery's charge, percent, and 1 while it charges (`IOPSCopyPowerSourcesInfo`). On a Mac without a battery the signals are left unset (the program's `hassignal` says false), and this is said once on stderr, not as an error each second. |

The signals of one widget's `system` feeds with the same `every` are read
together, once an interval, from one timer. A reading, of a `system`,
command or HTTP feed, carries the time it was taken (a command's or a
request's when it finished), not the time the app's main thread got it. `cpu`, `cores` and the network
rates need two readings, so they are first set one interval after the
start (and after a wake, since the reading before a sleep is dropped).

A recorded signal is given to the movie with `psanim_record_signal` at
the time it came, and the host sets one more signal, `sampletime`, to the
movie time of the newest reading. A program that reads its window of the
past with `signalbetween` from `sampletime` back, rather than from `now`,
reads no clock, so the engine can tell that a frame would repeat until a
reading comes (see "Wasted frames" below). The feeds stop while the Mac
sleeps, its screen is locked or the session is switched. Under a lock
the widget's clock runs on (in system sleep it may stop, not measured),
so the readings have a gap, and a movie reading
between two readings either side of it would draw a straight line across
it. The host sets `samplestart` to the movie time from which the readings
after the last gap start: the latest of each recorded signal's first
reading after it, among those that have read since (0 when there has
been no gap, as in `--render-once` without `--gap`). A window read from `samplestart` on
joins only readings that follow each other. A signal read less often
than the others (a longer `every`, or a rate's first value one interval
late) moves `samplestart` on when its first reading comes; until then
its track holds its last reading from before the gap. The host also sets the recent gaps themselves:
`samplegaps`, how many (0 when there has been none, at most 4), and the
bank `samplegap`, each gap's last reading before it and first reading
after it, oldest first, as movie times: `samplegap.0` and `samplegap.1`
are the first gap's, `samplegap.2` and `samplegap.3` the next, and so on
(`/samplegap n 2 mul signalbank`). The last reading before a gap is the
earliest of the last readings before it of the signals that have read
since, as `samplestart` is the latest of their first after it, so with
signals read at different rates no signal is joined across it (a signal
read every minute moves it back up to a minute). A signal that was silent
across an earlier gap (its next reading came after a later stop, or was
taken before it and delivered late) widens that gap too: from its last
reading before it to its first after it. A movie may join readings
up to a gap's first value and from its second on. `widgets/monitor.ps`
draws its sparklines in parts, one either side of each gap, with the gap
left empty, so after a lock the minute before it is still there; with a
host that sets only `samplestart` it starts its sparklines there, as
before. A reading taken
before the stop and delivered after it is dropped. Recording needs `"time":
"run"`: on a loop the movie's clock goes back, and a reading earlier than
a track's newest starts the track again; held, the clock stops at the
movie's end, so every later reading would have one time. So a widget
with a recorded signal runs: without `time` it gets `run`, and a `loop`
or `hold` it asks for becomes `run`, with a note on stderr when the
config is read. A `system` feed records by default: to loop or hold a
widget that reads one, give each such feed `"record": false`. The engine keeps up to 100,000
readings a signal; the host gives a movie its 300-reading window again
after ten times that many, which starts each track afresh at that size.

The wall clock's two signals are always set before every frame, as the
web elements set them, from one reading of the time: `clock` (local
seconds since midnight, with the fraction) and `weektime` (local seconds
since Monday 00:00, what `weektime` reads outside a playlist and in a
playlist's scenes with `/Clock /signal`). A `clock` feed under another
name sets that name too, to `clock`'s value. A signal named `weektime`
in the widget's `signals` replaces the wall clock's, from the start (no
wall-clock value before its first reading), as a page's own `weektime`
signal does on the web.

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
`net_in`, `net_out`, `battery`, `charging`), `sampletime`,
`samplestart` and the `samplegap` bank. With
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

## The audio feed

`"feed": "audio"` turns sound into the signals of the audio contract
(`docs/audio.md`, #190), under the feed's name as their prefix. Name it
`audio`, as every movie written to the contract expects:

```json
"signals": { "audio": { "feed": "audio" } }
```

gives `audio.level`, the bank `audio.band.0` ... `audio.band.15`
(`/audio.band 16 signalbank`), `audio.bands` (16, a constant), the
event track `audio.onset`, and the waveform banks `audio.wave.l.0` ...
`audio.wave.l.127` and `audio.wave.r.*` (#289; `/audio.wave.l 128
signalbank`). A widget has at most one audio feed. It is
always recorded, so the widget runs (`time` becomes `run`); the waveform
banks are set, not recorded: before each frame a surface draws, from the
newest stereo frames the feed keeps (two windows, 2048 frames at 48 kHz),
triggered and averaged by the contract's rule (`AudioWave` in
`Sources/PsanimHostCore/Audio.swift`, vDSP). They are absent until the
first sound comes.

- **From the microphone** (no `file`): the default input device, through
  `AVAudioEngine` and an `AVAudioSinkNode`, which hands over each device
  buffer as it comes (a tap's buffers are 100 ms at the least). The
  first start asks for microphone permission
  (`AVCaptureDevice.requestAccess`). The prompt is expected to name the
  app that started the host, Terminal for instance, since a bare binary
  is not an app bundle (not seen yet); the binary carries an `Info.plist` with the usage string
  in its `__TEXT,__info_plist` section (`Package.swift` embeds
  `menubar/Info.plist`). Refused, the feed says so in the panel and on
  stderr, and the movie's `/audio.level hassignal` stays false. Choosing
  another input, or plugging in headphones, restarts the feed on the new
  device. The analysis hears the mean of all the device's channels; the
  waveform banks are its first two (a mono input gives the same on both
  sides).
- **From what the Mac plays** (`"source": "output"`, #199, opt-in): every
  app's sound, as the speakers or headphones get it, so a visualizer
  hears the music and not the room. A Core Audio process tap
  (`AudioHardwareCreateProcessTap`, macOS 14.2 and later; a global stereo
  tap, `CATapDescription(stereoGlobalTapButExcludeProcesses: [])`) in a
  private aggregate device clocked by the default output device, read by
  an IO block that hands each buffer over as the microphone's sink node
  does (`Sources/psanim-menubar/SystemOutput.swift`). The tap and the
  aggregate are made private (meant to be seen by this process only; not
  checked in Audio MIDI Setup) and are destroyed when the feed stops: nothing is
  installed and no setting is changed. Choosing another output, or
  plugging in headphones, restarts the feed. It needs System Audio
  Recording permission (System Settings > Privacy & Security > Screen &
  System Audio Recording > System Audio Recording Only) for the app that
  started it. The bare binary started from a terminal raised no prompt
  (#466): without the grant the tap runs and gives exact zeros, with no
  error, and there is no public call to ask first or to check. So the feed
  watches for it (#677, `SilenceWatch` in
  `Sources/PsanimHostCore/Silence.swift`): a tap that has given nothing but
  exact zeros for 5 s since it started gets one line on stderr and in the
  panel, saying nothing is playing or the permission is missing and where
  the setting is, and `--stats` adds `(exactly silent: no permission?)` to
  the audio part. The first sample that is not zero clears it, and from
  then on silence is only silence (an allowed tap with nothing playing is
  expected to be exact zeros too; not seen, the bars came to rest). Below macOS 14.2 the feed says so in the panel and on
  stderr. "System output: what the spike found" below has the owner's run
  and how to grant it.
- **From a file** (`"file": "song.m4a"`, relative to the config file):
  anything `AVAudioFile` reads (tried: 16-bit and 32-bit float WAV, AIFF,
  AAC in M4A), its first two channels, at most its first 6 minutes (kept in memory, 138 MB
  for a stereo file at 48 kHz and 69 MB for a mono one, so
  the audio thread never reads the disk). It is played in stereo through the default output
  (`"play": false` mutes it) from an `AVAudioSourceNode`, and the samples
  played are the samples analyzed (the channels' mean) and drawn by the
  waveform banks, so the bars keep time with what is heard. It loops unless `"loop": false`, after which it is silence.

The analysis (`Sources/PsanimHostCore/Audio.swift`) is the reference
producer's (`crates/psanim/tests/audio_fixture`): a Hann window of 4096
samples at 44.1 or 48 kHz (8192 at 96 kHz, 2048 at 16 or 24 kHz: the
smallest power of two whose bins are no wider than 11.7 Hz) centred on a
row every 10 ms, each FFT bin's power shared between the bands by how
much of its width falls in each (vDSP's DFT, in double precision), and
onsets by the contract's rule (`docs/audio.md`, "Onsets"; #315): the
spectral flux of 10 ms frames over 24 bands, from a Hann window of 2048
samples at 44.1 or 48 kHz ending at each frame's end, over an adaptive
threshold, each frame decided once the next has ended. It does not smooth over
time: the contract leaves that to the movie, and the visualizers'
shared library, pkaudio, does.
Each row is recorded at the time its window's centre was captured (or
will be heard), from the device's host time stamp, counted on in samples
so the times never go back. A movie reading `signal` now sees the
newest row, whose time is about half a window (43 ms) before the newest
sample: from a file, measured with `--stats`, 26 to 38 ms behind the
host's clock (a file's samples are stamped with the time they will be
heard, a little ahead); from the microphone it should be about 43 ms plus
the input's buffer (not measured). One bank call
(`psanim_record_signal_bank`) and one `psanim_record_signal` give each
row to each movie, and an onset is a `psanim_event` at its time. Rows
are not frame triggers: a widget draws at its `fps`, reading the newest.
The host keeps the last 300 rows (3 s) for a movie loaded later.

`--render-once` analyzes a file feed from its start to `--at` at once,
without playing it, and never opens the microphone or the system output
(no prompt in a headless run).

### System output: what the spike found

#199 asked which API captures what the Mac plays, on which macOS, behind
which prompt, and whether a bare SwiftPM binary is enough. The agents'
part: the SDK headers were read (Command Line Tools SDK, macOS 27.2.1 on an
M4 Mac), the tap code was compiled and its config tested, and no agent run
made or opened a tap. The owner ran it (#466, below).

| Way | macOS | Permission | Notes |
|---|---|---|---|
| Core Audio process tap (chosen) | 14.2 and later (`AudioHardwareCreateProcessTap` in `CoreAudio/AudioHardwareTapping.h`; the open-source AudioCap sample, github.com/insidegui/AudioCap, says 14.4) | System Audio Recording: System Settings > Privacy & Security > Screen & System Audio Recording > System Audio Recording Only. Needs `NSAudioCaptureUsageDescription` in `Info.plist` | Audio only, no screen. No public call to request or check the permission; without it the tap gives exact zeros, no error. |
| ScreenCaptureKit audio (`SCStreamConfiguration.capturesAudio`) | 13 and later (the SDK header) | Screen Recording, as far as is known (not tried) | Captures through a screen-capture stream with a content filter, so it asks for more than the feed needs. Not used, not tried. |
| A loopback device (BlackHole, Loopback) as the default input | any | The microphone's (the feed's `input`) | Installs an audio driver and changes the Mac's output routing (a multi-output device to keep hearing it). The way below macOS 14.2. Not tried: nothing was installed. |

**What the owner saw** (#466, 12-13, macOS 27.2.1, a Mac mini, the bare
binary started from the Ghostty terminal with
`examples/visualizer-output.json --stats --open-panel visualizer`):

- **No permission prompt appeared**, at all, though the binary embeds
  `NSAudioCaptureUsageDescription` in its `__TEXT,__info_plist` section.
  The tap started and gave about 100 audio rows a second, but every
  buffer was silence (`--stats`: `drawn 1`, the visualizer asleep), on
  both Bose QC Earbuds (an output with a microphone, so the tap-only
  aggregate) and the Mac mini's speakers.
- Adding **Ghostty** by hand under System Settings > Privacy & Security >
  **Screen & System Audio Recording** > **System Audio Recording Only**,
  then quitting and reopening Ghostty: **the bars move with the music.**
- With the permission granted: on the Bluetooth Bose QC Earbuds (the
  tap-only aggregate) the bars keep moving with the music; with the music
  paused or muted they come to rest.

So the capture code works, the tap-only aggregate delivers sound, the
permission belongs to the app responsible for the process (the terminal
that started it), and a refusal or a missing grant is silence, not an
error. The embedded plist is not enough for a prompt from a bare binary.

**The `.app` bundle** (#677): `build.sh` makes
`menubar/.build/release/psanim-menubar.app` ("Build"), and opened with
`open` ("Run"), macOS should treat the app as responsible, ask with its
`NSAudioCaptureUsageDescription`, and record the grant under
psanim-menubar. **Expected, not seen**: no agent can answer the prompt,
so none started a tap from the bundle. Until the owner's run confirms it,
the manual grant below is the way that is known to work.

**Granting it by hand** (known to work, for the bare binary):

1. System Settings > Privacy & Security > Screen & System Audio Recording.
2. Under **System Audio Recording Only**, turn on the app that starts the
   host: the terminal (Ghostty, Terminal, iTerm) for the bare binary, or
   psanim-menubar for the bundle if it is listed. Not listed: the **+**
   button, then choose the app (for the bundle,
   `hosts/macos/menubar/.build/release/psanim-menubar.app`; Shift-Command-G
   in the file dialog takes a path).
3. Quit and reopen that app (a terminal: every window of it), then start
   the host again.

Without the grant, after 5 s of exact zeros the host says so once on
stderr and in the panel (`feed audio: system output exactly silent since
it started: allow System Audio Recording ...`), and `--stats` shows
`(exactly silent: no permission?)`. With nothing playing the same line is
expected even when the permission is there: play something, and it clears at the first sound.

One more unknown comes from clocking the aggregate by the default
output device (as AudioCap does). The feed analyzes at the aggregate's
nominal rate, says on stderr when the tap's format has another one, and
restarts when either changes; whether that ever happens was not seen.

**What a person must check** (the bundle's prompt, #677):

1. `hosts/macos/build.sh`, then, from the repository root:
   `open -W -n --stderr /tmp/psanim-menubar.log hosts/macos/menubar/.build/release/psanim-menubar.app --args "$PWD/hosts/macos/examples/visualizer-output.json" --stats --open-panel visualizer`,
   with `tail -f /tmp/psanim-menubar.log` in another window
2. Note the prompt: whether it comes, the app it names, the string it
   shows. Allow it. Play music: the bars should move, and `--stats`
   should show about 100 audio rows a second and no `exactly silent`.
3. If no prompt came and the panel shows the `exactly silent` line with
   music playing: grant psanim-menubar by hand (above), Quit from the
   panel and run step 1 again.
4. To see a refusal: turn psanim-menubar off in the setting, run step 1
   again with music playing. Expected: the bars stay still and, after 5 s,
   the `exactly silent` line on stderr and in the panel.
5. Change the output's sample rate in Audio MIDI Setup while it plays:
   the feed restarts and the bars stay in step.
6. Rebuild (`hosts/macos/build.sh`) and run step 1 again: whether the
   grant survives the new ad-hoc signature, or macOS asks again.

## The audio visualizer

The visualizers live outside this host, in `widgets/visualizers/` at the
top of the repository, so any host can reach them; `bars.ps` is the one
the example configs run. Each reads the audio contract's names and
nothing else, so it runs unchanged from a `--signals` CSV (`psanim sheet
widgets/visualizers/bars.ps --signals sweep.csv`), the microphone or a
file. `./play-visualizer.sh -v NAME SONG` at the top of the repository
plays a song with one of them (`--list` names them), and
[Writing a visualizer](../../docs/widgets-guide/writing.md#writing-a-visualizer)
says how to make another.
With `/Compact 1` (the menu bar, a template image, 40 by 20 points) it
draws sixteen thin bars; in the panel (360 by 180) sixteen coloured bars
with caps that fall more slowly, the level under them and a light that
flashes on each onset. It smooths from the recorded past (pkaudio's
`bandheld`, built on `signalago`):
a bar rises at once and falls over 0.16 s, a cap over 0.6 s. Levels at
or below `/Gate` (0.08, about 55 dB below a full-scale sine) rest at
the bottom, so a quiet room shows still bars rather than jitter, and in
silence the engine sleeps through every frame. Before any sound has come
the bars rest and the panel says "no audio feed".

```sh
hosts/macos/build.sh test     # builds, and writes the fixture's sweep to target/audio-fixture/
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/visualizer.json --stats        # the microphone
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/visualizer-file.json --stats   # the fixture's sweep
```

With `--stats`, each line ends with the audio rows of the last second
(100) and how far behind now the newest one is.

`visualizer-file.json` analyzes the contract's sweep (written by
`hosts/macos/build.sh test` to `target/audio-fixture/`), muted with
`"play": false`, since it is a loud sine tone: one bar lit at a time,
crossing from left to right in 16 seconds. To see and hear music, point
its `file` at a song and drop `"play": false`.

## The agent visualizer

`widgets/agents.ps` shows Claude Code agents starting and finishing (#177,
a first pass: one machine, the subagents of any session on it, no
hierarchy). Three parts:

- **The hook**, `hosts/agents/hook.zsh`. Claude Code runs it on four
  hook events and it appends one JSON line per event to
  `~/.local/state/psanim/agents.jsonl` (or `$PSANIM_AGENTS_FILE`): the
  wall-clock time, the event, the session, and the agent's id and type, or
  for a launch its short description (cut to 80 characters). Nothing else
  from the payload: no prompt, no answer, no paths. It is zsh with
  builtins only (no process started; 7 to 10 ms a call, measured on an M4
  with the repository on an external disk, and 0.18 s for a 3 MB payload,
  which it reads 64 KB at a time and searches whole, since JSON keeps no
  order), writes each line with one append, and exits 0 whatever happens, so it cannot block or fail the
  agent. Past 4 MB the file is renamed to `agents.jsonl.1`, under a lock (`agents.jsonl.lock`, `zsystem flock`) so that two hooks at the threshold cannot both rename.
- **The feed**: `"feed": "file"` tails the file every half second and
  reads its lines by `format` `agents`. Under the feed's name as prefix
  (`agents`) it sets `agents.running` (agents running now),
  `agents.started` and `agents.finished` (in the last `window` seconds),
  `agents.slots`, and per slot K the bank `agents.slot.K` (0 empty, 1
  running, 2 its agent finished), `agents.since.K` and `agents.until.K`
  (when its agent started and when it was shown finished, in movie time)
  and `agents.ran.K` (how long it ran, from its start to its last stop);
  the text signal `agents.label.K` (read with `textsignal`: its agent's
  launch description, else its type, empty for an empty slot; below);
  and it gives the movie an event on `agents.start` and `agents.finish`
  for each start and finish, a start at the time the hook wrote it and a
  finish when its stop has settled (below). Each running agent holds a slot;
  a finished agent keeps its slot until another needs it, so the widget can
  draw it leaving and then as done: a new agent takes the first empty slot,
  else at once the one whose agent finished first; an agent waiting for a
  slot (more running than slots) takes a finished one after two seconds. A widget with a file feed runs (`time` becomes `run`), since
  its events are on the widget's clock.
- **The widget**. In the menu bar (24 by 20 points, in colour, not a
  template): a grey ring when no agent runs; an amber orb that breathes
  while any does, with a satellite circling it per running agent, growing
  in place when the agent starts and flying off in green when it
  finishes, as a green ring bursts from the orb. For 8 s after the last
  finish (`/Afterglow`) a green ring stays round the orb with a dark check
  mark on it, or the idle ring is green with a green check mark inside,
  fading to grey, so a glance a few seconds late still sees that one just
  finished; the check mark is the cue for anyone who cannot tell the green
  from the amber or the grey (#427). In the panel (360 by 216): the count, the starts and
  finishes of the last `window` seconds, and a lane per slot. Each lane is
  a timeline (#427): its right end is now and its left end 1, 2, 5, 10,
  15, 30, 60 or 120 minutes ago, the shortest span that holds the oldest
  agent shown, labelled above the lanes. A working agent's bar runs from
  when it started to now, with a token at its head that grows in and
  breathes, and the time it has run at the right; a finished agent's bar
  runs from its start to its last stop, where a green check mark grows,
  and the lane says how long it ran ("ran 0:08"), bright while it counts
  among the finished of the last `window` seconds (`/Window`, which should
  match the feed's) and dim after, for 60 s (`/Done`) or until another
  agent needs the slot. So a bar's left end says when an agent started and
  its length how long it ran, on one scale for every lane. Above each
  lane's line is what its agent is doing (`agents.label.K`, cut with an
  ellipsis before the token at now), bright while it works and muted
  once it finished. Text in a script the panel's font lacks (CJK, for
  one) shows as boxes. While an
  agent's stop is held (below) it is drawn as running; when the finish
  comes its bar ends at its last stop. Idle,
  it promises its picture with `steadyfor` until the next thing that would
  change it, so the engine sleeps through its frames; in the panel, while
  finished lanes still show, that is until the lanes have moved by a
  point, since they scroll with the time.

The hook events, from Claude Code's hooks reference
(<https://code.claude.com/docs/en/hooks>, read 2026-12-08, Claude Code
2.1.339) and seen in a headless run:

| Event | What it marks | What the hook keeps |
|---|---|---|
| `PreToolUse`, matcher `Agent` | An Agent tool call about to launch a subagent (the tool is `Agent`, not `Task`). | `tool_input.subagent_type` and `tool_input.description`; `agent_id`, the calling agent, as `parent` when a subagent launches one. Not `tool_input.prompt`. |
| `SubagentStart` | A subagent starts. It also fires when a subagent resumes, and each time an agent-team teammate handles a message. | `agent_id`, `agent_type`. |
| `SubagentStop` | A subagent finished responding. It can fire more than once for one agent, when a Stop hook keeps it going (seen: a second time with `stop_hook_active` true), and for Claude Code's internal agents, which have no start. | `agent_id`, `agent_type`. Not `last_assistant_message` or the transcript path. |
| `SessionEnd` | The session ends: its agents still running are finished. | `reason`. |

The feed takes a start for an agent already running, or a stop for one
not running, as nothing. A start for an agent that finished (a resume)
is a new start.

**Which launch is which agent** (#427). A launch (`PreToolUse`) has the
description but comes before its agent exists; the start
(`SubagentStart`) has the agent's id and type but no description. So
the feed pairs them by order: a new agent's start takes the oldest
launch of the same session and type not yet taken, from the last 60
seconds of the recording's clock (first in, first out; at most 16
waiting per session and type, later ones not kept; a session's end
drops its own). That
is right for agents launched one after another; two launched together
with the same type may swap descriptions. A launch that names no type
pairs with a start of any type that finds none of its own. A start with
no launch to take (one launched more than a minute before it started,
or before the file's tail was read) is labelled with its type; a
resumed agent keeps the label it had. Control characters in a
description become spaces. The label is a text signal, so a replay and
`--render-once` give the same picture as the app did.

**A stop settles before it is a finish** (#427). When another Stop hook
blocks a subagent's stop, the subagent works on and `SubagentStop` comes
again for it: in a headless run with Claude Code 2.1.341 and the plugins
installed here, one of two agents stopped twice, 2.8 s apart, the second
time with `stop_hook_active` true. So the feed holds a stop for `settle`
seconds (default 5): the agent still counts as running, a further stop
for it starts the wait again, and a `SubagentStart` for it (it went on
working) ends the wait. When the wait runs out the agent finishes, then:
the `agents.finish` event, its `until` and the `finished` count are at
that moment, so the widget's finish cue plays when it is drawn, and
`ran` runs to its last stop (`ran` is set already while the stop is
held, with the slot still running; a further stop moves it on, and a
start while it is held sets it back to 0). A held stop read back from
before the widget opened finishes its agent at that stop, with no
event. The finish shows `settle` seconds after the
real one. A session's end finishes its agents at once, held or not. A
Stop hook that keeps an agent going for longer than `settle` still
shows it finished at its first stop, and its later stops change
nothing; raise `settle` if your Stop hooks are slow. The docs say the built-in `web-fetch` subagent runs
`SubagentStart` and `SubagentStop` hooks from managed settings only, so it
is not shown.

When it opens, the feed reads the last megabyte of the file, from a line's
start, to learn who is running; those lines, and any written while the
feed was stopped (sleep, a lock), set who is running but are not events,
so a widget does not burst for the past. A line is an event when it is
read within three polls (at least 2 s) of being written, and was written after the widget opened. Lines are read
again, never lost, when a read is dropped: the place read to moves on
only once the main thread has taken them. When the hook has renamed the
file, the lines added to the old one since the last read (now
`agents.jsonl.1`) are read before the new file. A replay reads the whole
recording, up to 16 MB. A start never followed by its
stop or its session's end (a session killed) is forgotten after `stale`
seconds.

**Installing the hook** (the owner's step: nothing here edits a settings
file). Add the four entries of `hosts/agents/settings-example.json` to
the `hooks` of `~/.claude/settings.json` (every project) or a project's
`.claude/settings.json`, with `/path/to/psanim` replaced by the
checkout's absolute path. They are synchronous with a 5 s timeout: the
docs say an `async` hook still running when a `claude -p` session ends is
killed, and the hook takes milliseconds. Then:

```sh
hosts/macos/build.sh
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/agents.json --stats
```

and start Claude Code sessions that use agents. With `--stats` each line
ends with the agents running and the events given so far. To try it
with no hook, `examples/agents-replay.json` replays `hosts/agents/sample.jsonl`
(a made-up 31-second session of nine agents, two sessions, a repeated
stop and a session's end finishing an agent that never stopped) from the
widget's start:

```sh
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/agents-replay.json
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/agents-replay.json --render-once out/agents --at 12
```

To try the hook alone without touching your settings, give a headless
session a settings file of its own and a file of its own (`--settings`
adds to your settings for that session only):

```sh
PSANIM_AGENTS_FILE=/tmp/agents.jsonl claude -p --settings my-hooks.json --allowedTools Agent \
  'Launch three subagents in parallel with the Agent tool; each replies "ok".'
```

## On the desktop

**Preview** (0.2.0): desktop and floating widgets work and are tested,
but their controls (dragging, resizing, the right-click menu) and the
positions file may still change.

A widget with `place` `desktop` or `floating` gets a window of its own:
borderless, transparent around the movie's pixels (a movie whose
`/Background` is `/transparent` and that paints no box shows its marks
alone), with no shadow unless `shadow` asks, and non-activating: clicking
it does not take the keyboard from the app you are in. A `desktop` window
sits just above the desktop's icons and below every ordinary window; a
`floating` one above ordinary windows. `examples/widgets.json` puts its
clock in the menu bar and on the desktop; `examples/desktop.json` has no
menu-bar item, only a floating clock and the system monitor on the
desktop, so it can run beside a menu-bar host:

```sh
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/desktop.json --stats
```

`examples/eyes.json` puts the catalog's `eyes` (#215) in the menu bar and
in a floating window (a cartoon pair in the panel), and a scary pair on
the desktop. Their pupils follow the pointer anywhere on the screen
(`pointerx`, `pointery`: "Pointer" below); they startle at a click, so a
plain drag is theirs and a Command-drag moves them:

```sh
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/eyes.json --stats
```

By default the catalog clocks draw their unlit segments opaque, in the
colour of their theme's panel, which suits only a background like that
panel: with `Panel 0` a dark theme's unlit segments show as dark ghosts
on a light desktop, `paper`'s as pale ones on a dark desktop. `Unlit`
gives them an opacity of their own, in the lit colour: the floating
clock in `examples/desktop.json` sets `"Unlit": 0.1`, a faint hint of
the digits on a dark wallpaper and a fainter one on a light one, never a
block of `88:88`; 0.08 to 0.12 all work, and `0` hides them
([widgets](../../docs/widgets.md)).

- **Moving.** Command-drag the widget. A plain drag moves it too when
  its movie does not use the pointer: the host asks the library what each
  frame read (`psanim_frame_reads`), and once a frame has read `mousex`,
  `mousey`, `mousedown`, `hover`, the `click` event or a `hit.NAME` event
  (or more than the engine keeps track of), a plain click and drag are the movie's for as
  long as the widget runs, and only a Command-drag moves it. Until a
  first frame is drawn the movie is assumed to use the pointer. A locked
  widget never moves.
- **Resizing.** Drag an edge or a corner (a band of up to 11 points
  inside the window's edge, at most a sixth of its short side; corners
  take twice that), or Command-drag from the bottom-right corner. Over an
  edge or a corner the pointer becomes a resize arrow. While Command is
  held over a widget that is not locked, a faint outline shows its edges
  and, when it can be resized, a handle marks the bottom-right corner. While you drag, the last frame is shown scaled;
  0.3 s after the pointer stops, and when the button is released, the
  movie is opened again at the new size in pixels (the library takes a
  width or a height and the movie's shape gives the other), so it is
  drawn 1:1 and stays crisp. With `resize` `aspect` the window keeps the
  movie's shape and, once the new frame comes, takes its exact size in
  pixels. A window is at least 16 points on its short side and at most
  the screen's visible area and the library's 4096 pixels a side. The
  edge band takes the press, so a click within it resizes (by nothing)
  rather than reaching the movie; on a small widget the band is
  narrower (a sixth of its short side). `resize` `fixed` or a lock
  gives the whole window to the movie.
- **The shape of a `free` window (#388).** A window with `resize` `free`
  gives its movie its own shape as the `Aspect` parameter
  (`DesktopGeometry.shapeParam`: the width over the height to six
  places, over any `Aspect` the config's parameters give), as the
  full-screen window gives the screen's (#352): when it opens with a
  chosen size (`size`, or one remembered), and again, when a resize
  pauses (0.3 s) or ends, if the shape changed. The movie is then opened
  again (a stateful visualizer starts afresh, as it does at each new
  size) at the size that fills the window. A visualizer that declares
  `/Aspect 2 param` lays itself out to the shape
  (`docs/widgets-guide/writing.md`, "The shape"; it holds the shape to
  0.2 to 5, and a window past that has the picture fitted inside it); a
  movie that does not ignores it and is fitted in the window, as before
  (and, being opened again whenever the shape changes, restarts like any
  other at a new size).
  A picture that took the shape and is within 1% of it
  (`FullScreenGeometry.fills`) is stretched over the whole window
  rather than drawn 1:1, so no bar a pixel or two wide is left along an
  edge. A window of the movie's own shape (to 1%), which is every
  `free` window that has not been resized, passes no `Aspect` and loads
  as it always did. `resize` `aspect` and `fixed` windows pass none, and
  the panel has none to pass: it is not resizable, and its picture is
  the movie's own shape at the configured height.
- **Remembered.** Position (the top-left corner), size, the lock,
  whether it is hidden (`"hidden": true`) and "Keep in Front"
  (`"front": true` or `false`, written only once chosen) are kept per
  widget name in `~/Library/Application Support/psanim/desktop-widgets.json`
  (or `--positions FILE`), written after each move, resize, lock, hide,
  show or switch. The
  size is kept only once you have resized the widget: until then the
  config's `height` or `size` decides it, and with `resize` `fixed` it
  always does. Two configs with a widget of the same name share its
  place. A write reads the file again and replaces only that widget's
  entry, so two hosts running at once keep each other's widgets; each
  write holds a lock on `desktop-widgets.json.lock` from that read to
  the write, so two writing at the same moment both keep their change. An
  entry that cannot be read is skipped (the others kept); a file that
  cannot be read whole is copied to `desktop-widgets.json.bak` before the
  next write. What is saved is always where you put the widget: at
  launch, and when displays are added, removed or rearranged, a window
  whose place is on no screen is shown on the nearest one (moved, and
  shrunk, keeping its shape, only if the screen is too small), but that
  forced place is never saved, not even by a lock or a move of another
  widget, so it returns to where you left it when its display comes back.
- **Pointer.** Before each frame the window sets `mousex` and `mousey`
  (the pointer in the movie's units, y up, clamped to the picture),
  `mousedown` (1 while the button is down) and `hover` (1 while the
  pointer is over it), and a press adds a `click` event at that moment's
  movie time (`/click sinceevent`). The window then asks the library
  which hit regions (`hitregion`) of the picture last drawn hold the press
  (`psanim_hits`) and adds an event at the same time on the topmost's
  track `hit.NAME` (`/hit.deploy sinceevent`, #655). Both are asked on the
  widget's queue, so a frame already being drawn answers (at most a frame
  later than the one shown). These are the signals and events
  `<psanim-widget>` gives (`docs/widgets.md`). On a looping movie a new
  round clears the events, as on the web. Keys are not passed: the window
  never takes the keyboard. The menu-bar item and its panel take no
  clicks or `mousex`. Every surface, the menu-bar item and the panel
  included, records the pointer anywhere on the screen as `pointerx` and
  `pointery` (#215): `NSEvent.mouseLocation`, read for each frame drawn
  while the surface is visible, in the movie's units from the corner of
  its picture (outside it, below 0 or past the size), recorded when it has
  moved (`docs/widgets.md`, "The pointer anywhere"). It never wakes a frame
  of its own, and reading it does not make a plain drag the movie's.
- **Menu.** Right-click or Control-click: Open Panel (the popover with
  the panel view, beside the window), Lock Position or Unlock Position
  (locked, it cannot be moved or resized; remembered), Keep in Front,
  Hide, Show Hidden Widgets (when another widget is hidden), Quit psanim.
- **Keep in Front** (a check mark) switches the window between floating
  above other windows and sitting on the desktop below them, at once.
  The choice is remembered per widget and overrides the window part of
  the config's `place` (`desktop` or `floating`); a `menubar` part is
  unchanged. Until it is chosen, `place` decides.
- **Hide and show.** Hide takes the window away and is remembered: the
  widget stays hidden across relaunches until shown again. Show Hidden
  Widgets brings back every hidden widget; it is in the menu of any
  widget's menu-bar item (right-click or Control-click the item; greyed
  out when nothing is hidden), in its panel (a button, shown when
  something is hidden), and in the right-click menu of any desktop widget
  still shown. When nothing is left to show (no widget in the menu bar
  and every desktop widget hidden, after a Hide or at launch), the app
  puts a menu-bar item of its own (an eye with a slash) whose menu has
  Show Hidden Widgets and Quit psanim, and removes it once a widget is
  shown again, so the app never runs with no way back. Editing the
  positions file (`"hidden": true` to `false`, or removing the entry)
  also shows it at the next launch.
- **Pacing and sleep** are the menu-bar item's: the same display link
  (the first menu-bar item's, or with none in the menu bar, the first
  desktop window that can be seen; the link moves to another when that
  one is hidden or covered, and stops while every window is hidden), the same skipping and sleeping, and paused on
  sleep, display sleep, lock and a session switch. A window that other
  windows cover entirely (`occlusionState`) is not drawn. A window moved
  to a display of another scale is opened again at that scale's pixels.

## Full screen

Issue #309. Any widget can be shown full screen: **Full Screen** in the
menu-bar item's right-click menu, in a desktop widget's menu, or the
button in its panel, on the screen the pointer is on (a desktop widget's
menu: its own screen; with several displays, **Full Screen On** names
each); or `--full-screen NAME [--screen N]` at launch.
`./play-visualizer.sh -f` runs a visualizer that way.

- **The window** is a borderless `NSWindow` the size of the screen's
  whole frame, black, opaque, one level above the menu bar while the app
  is active, so it covers the menu bar and the Dock. The app is an
  accessory app, so opening it activates the app (`NSApp.activate()`)
  and makes the window key, which is what lets Escape reach it. When
  another app becomes active the window drops to the normal level
  (behind that app's windows) and comes back up when the app is active
  again, so it never holds the screen against the user. Escape (or
  **Exit Full Screen**) closes it; so does its display going away. The
  pointer hides after two seconds still
  (`NSCursor.setHiddenUntilMouseMoves`, which AppKit undoes when it
  moves).
- **One more surface.** It is a surface of the widget, like the panel:
  its own movie handle and queue, the panel's parameters, ticked from the
  widget's tick with the same signals, recorded readings and audio rows.
  So the feeds (an audio file or the microphone) are opened once and
  shared with the menu-bar item, the panel and a desktop window, which
  all keep running (only the menu-bar view was run beside it). While it
  is open and not covered, the display link lives on its view, so frames
  keep step with the display it is on.
- **The shape (#352).** The surface loads with the screen's shape as
  the movie's `Aspect` parameter (`FullScreenGeometry.aspectParam`, the
  width over the height to six places, over any `Aspect` the config's
  panel parameters give), and loads again when its screen changes shape.
  A visualizer that declares `/Aspect 2 param` lays itself out to it
  (`docs/widgets-guide/writing.md`, "The shape"); a movie that does not
  ignores it. A movie within 1% of the screen's shape
  (`FullScreenGeometry.fills`: a canvas laid out to it is whole units, a
  hair off) is rendered at the screen's shape and stretched to the whole
  window (`contentsGravity` `resize`), so no pixel-wide bar is left.
- **Size.** Any other picture keeps the movie's shape inside the window
  (`contentsGravity` `resizeAspect`, letterboxed on black). It is
  rendered at the fitted size in the screen's pixels, at most 2880 by
  1440 pixels' worth (`FullScreenGeometry.maxPixelCount`; a 5K display
  starts there and the layer scales up) and 4096 a side. If the median
  render time of 30 frames drawn at one size (after the first 10, which
  a newly opened movie draws more slowly) is over three quarters of a
  frame at the widget's rate (25 ms at 30 fps; `fps`, never above the
  movie's `/FPS`), it is opened again at three quarters of the
  size on each side, down to 360 pixels on the short side, and the app
  says so on stderr. Sizes only go down while the window is open, so a
  loud passage does not make the picture hunt; it starts afresh at the
  next opening. A reopened movie gets the last 300 readings again, so a
  visualizer drawn from the recorded past carries on; one that keeps
  state (fire, ink, murmuration) starts its simulation again.
- **Colour space.** The window's colour space is sRGB, the frames'.
  Without that, setting each picture made Core Animation convert it to
  the display's colour space on the main thread before the commit
  (`CA::Render::copy_image`, `CGColorTransformConvertUsingCMSConverter`
  in a `sample`): 4 to 11 ms a frame at 2880 by 1440, in some runs and
  not others. In an sRGB window it takes about 0.1 ms. Handing the frames
  over in CoreGraphics' native byte order (BGRA) instead was tried and
  only added a 1.4 ms swizzle. The measurements are in `docs/widgets.md`
  ("Full screen").

## Sound out

A widget plays the sounds its movie makes (#476): `/name sound` in a
simulation's `step` or a persistent scene (#473; docs/audio.md, "Sound
out (design notes)"), voiced by the engine's built-in voices (#474,
`psanim_voice`) or the config's own files. Off unless the config says:

```json
"sound": { "on": true, "volume": 0.6, "sounds": { "thud": "thud.wav" } }
```

`volume` (0 to 1, default 0.6) is the mix's gain; `sounds` maps a
sound's name to a file (relative to the config; its first 10 s, the
channels' mean, resampled to the output's rate by straight lines),
used before a built-in voice of that name; of the sound's options only
`/Gain` and `/Pan` apply to a file. An entry may also be `{"file":
"c4.wav", "gain": 0.8}`, the gain (0 to 1) times the sound's `/Gain`:
the shape `psanim render --sounds` and the page's `sounds` take (#194),
so one map serves the film and the widget. A name in neither is silence
and one line on stderr. `examples/sound.json` is a metronome
(`examples/metronome.ps`): a knock and three ticks a bar, panned left
and right in turn, each with a flash of its dot and of a wide bar.

- **One sound out a widget** (`SoundOut`, `Sources/PsanimHostCore/Sound.swift`):
  an `AVAudioEngine` of its own (not the audio feed's) at the default
  output's rate, with one `AVAudioSourceNode` that runs a `SoundMixer`.
  It starts with the feeds (unless muted) and stops with them (sleep, a
  lock), on **Mute Sound** (the menu-bar item's menu and the desktop
  window's) and at quit. Stopping does not cut what sounds (#637): the
  mixer glides the mix to exact silence over 10 ms, and the engine stops
  once that has been heard (the render runs ahead of the ear; at most
  0.3 s later); a quit and a change of output device still cut. A
  change of output device starts it again on the new one; with no
  output to start on, it tries
  again every 3 s. Every widget's sound out starts before any widget's
  feeds (at launch and on waking), so an output tap finds this process
  to leave out (#580).
- **Idle** (#580). 30 s after the last voice is over the engine pauses
  (`AVAudioEngine.pause`), and the next sound starts it again;
  `--stats` says `(idle)` meanwhile. A running output keeps a
  `PreventUserIdleSystemSleep` assertion in `coreaudiod`; a paused
  engine lets it go. The price is the start-up on the sound that wakes
  it, which may start late (whole, as any late voice). `SoundIdle` in
  `Sound.swift`.
- **Mute Sound is remembered** (#580) across launches, by widget name,
  in `sound-muted.json` beside the positions file
  (`~/Library/Application Support/psanim/`, or beside `--positions
  FILE`), written as the positions are (read again, merged and replaced
  holding `sound-muted.json.lock`; an unreadable file is kept as
  `sound-muted.json.bak`). A widget that starts muted says so once on
  stderr; Mute Sound again turns it back on.
- **Which surface sounds.** One a widget: the full-screen window if
  open, else the open panel, else the desktop window if not hidden. The
  menu bar's picture never does. Only that surface reads
  `psanim_sounds` after each frame; the others' sounds are dropped with
  their outbox, which every render empties. So a desktop window that is
  covered (not drawn) makes no sound, and a widget only in the menu bar
  sounds only while its panel is open.
- **When.** After a frame of the sounding surface is drawn, on the main
  thread as its picture is put up (`shown`, `CACurrentMediaTime`), each
  sound of tick time `t` in a frame of movie time `tF` plays at
  `shown + max(0, L − (tF − t))`, at most `shown + D`, where `D` is the
  surface's frame interval (`1 / fps`, not the movie's tick: a widget
  drawing 15 frames over 60 ticks keeps the 1/60 s spacing inside a
  frame) and `L` is `D`, less one tick (`tick_rate` in the movie's
  meta) for a persistent movie, whose tick paints the frame at its own
  time. That is `render`'s rule (#475, `docs/cli.md`, "Sounds a movie
  makes") on the frame's clock, so a widget sounds as its film does
  (tested against it, `theLiveRuleIsTheRendersRule`). A render at `tF` runs the ticks before `tF`, so the first
  frame that shows a tick's effect is the one whose sound it carries.
  Catch-up sounds (a first frame, a reload, a seek back) are not played;
  a sound more than 0.25 s older than its frame (or one `D`, if longer)
  is dropped, so a frame drawn on waking does not play the backlog and
  does not wait out the gap. `SoundTiming` in `Sound.swift`.
- **The lead.** The output renders each buffer about 11.6 ms before it
  is heard, a buffer (10.7 ms) at a time, so a sound handed over at its
  time would already be due: it would start late, at the next buffer's
  first sample, 12 to 22 ms late and uneven (measured). Every sound's
  time therefore gets the same lead, measured by the mixer: the newest
  render's head start, plus one buffer, plus 2 ms (24.2 ms here; 25 ms
  before the first render, at most 60). Every sound then starts on its
  own sample and keeps its spacing; the price is that much more delay
  after the picture. This departs from the issue's bare formula.
- **The mix** (`SoundMixer`). The main thread hands sounds to a serial
  queue of the sound out's, which makes each voice (or finds it: up to
  128 buffers and 8 M samples, by name, options without `Pan`, and rate,
  the least recently used dropped) and hands it to the mixer under a
  short `OSAllocatedUnfairLock`. The audio thread only *tries* that lock
  (a voice handed over while it is held is taken at the next buffer),
  and never allocates or frees: the mixer retains each buffer when it is
  scheduled, the audio thread hands a voice that is over (or gave way)
  back under the same lock, and the queue releases it at the next sound. A
  voice starts on its sample (the render's host time stamp, on
  `CACurrentMediaTime`'s clock as the audio feed's); one handed over
  late starts at once, whole. At most 32 voices sound at once (a new
  one replaces the one furthest through, which fades out over 10 ms on
  a smootherstep beside it, #637: cut, it clicked; one that has not
  sounded yet is dropped), `Pan` is an equal-power law
  (−3 dB a side at centre), and the mix is clipped to ±1. The mix's
  gain is the config's `volume` from the first sample; a new one
  (`setVolume`, which the app does not call yet) glides there over
  10 ms on a smootherstep, from the gain it has, as the web host's
  does, so it never steps (#628: a step at a buffer's edge is a click
  on anything sounding).
- **Feedback.** With `"source": "output"`, the tap leaves this process
  out (`CATapDescription(stereoGlobalTapButExcludeProcesses:)`, the
  process object from `kAudioHardwarePropertyTranslatePIDToProcessObject`)
  when any widget in the config has sound on, so a widget does not hear
  its own sounds as onsets. A file feed played aloud in the same app is
  then left out of the tap too.
- **OSC out** (#478, `OscOut` in `Sources/PsanimHostCore/Osc.swift`).
  With `"osc": "127.0.0.1:57120"` every sound the sounding surface
  plays is also sent over UDP (Network.framework) as one OSC bundle,
  timetagged with the time it is scheduled for (before the lead), holding
  `/psanim/sound name t gain pitch length pan from hold seed`: the layout and
  receiving examples are docs/audio.md, "OSC out". It works without
  `on` (then nothing plays here), starts and stops with the sound out
  (feeds, Mute Sound, quit), and a surface sounds while either runs. With
  no one listening on a local port, every other send is refused (one
  line on stderr, then counted as `failed` in `--stats`) and the
  connection is made afresh, so a refused packet is never sent late with
  the next; a receiver started later gets the sounds from then on
  (measured). Until the connection is ready, and while it waits for a
  network (a remote host with Wi-Fi off), sounds are dropped and counted
  as `failed`, never queued to go out late. A connection that fails
  outright (a host that does not resolve) is made again a second later. It is not left out of an output tap:
  the receiver is another process. `examples/sound-osc.json` is the
  metronome with OSC only.
- **Cues** (`/Cues`, #194): the sounding surface plays the movie's
  cues from its meta (`CueSchedule` in `Sound.swift`, the page's rule,
  docs/audio.md "Cues"). Each frame, drawn or slept through, takes the
  cues due before the next frame, on the movie's unwrapped clock (a
  loop's rounds end to end, so they come again each round), and each
  plays at `shown + (p − u)`, its place less the frame's, with the lead
  on top: no frame's lag, and the cues of one frame keep their spacing
  to the sample. The widget's surfaces share one cursor (#684): a
  surface taking over sounding (the panel, full screen, the desktop
  window again) goes on from the last one's reach, so a cue near the
  switch plays, locally and over OSC, once, and a cue a frame took
  plays as that frame goes up even after a switch. The first frame that
  sounds (sound started, unmuted), a step back of a frame interval or
  more and a step forward of more than 0.25 s (waking) take afresh from
  the frame's time, so cues already past are not played late. They go through the same voices, files,
  volume, Mute Sound and OSC out as a step's sounds; `--stats` counts
  them with the sounds played. Tested offline to the sample
  (`cuesPlayThroughTheMixAtTheirOwnTimesEachRound`), not heard.
- `--stats` adds, per widget with sound on, the sounds played and
  dropped each second, how long after its picture each is scheduled
  (mean and largest, before the lead), the sounding surface's frame
  jitter (how far apart two frames were put up against how far apart
  their movie times are: the error in the spacing of two sounds from
  different frames), the lead, how many sounds the mixer started on
  their own sample and how many late (and by how much), how far ahead
  of now a buffer is rendered, and any render without a host time.
  With `osc`, the OSC packets sent and not sent.

**Measured** (Apple M4 Mac mini, macOS 27.2.1, the screen locked):

- Offline, by `swift test` (`SoundTests.swift`): a voice starts on the
  sample its time asks for, across buffer boundaries, through the mixer
  alone and through an `AVAudioEngine` in offline manual rendering mode
  (no device opened); twelve hits a second over 15 fps keep 1/12 s gaps
  to the sample with frames put up evenly, and within the jitter (4 ms
  here) when they are not.
- Live, `examples/sound.json` at `"volume": 0` (exact silence: tested),
  `--timer --stats --full-screen metronome` (the full-screen window
  draws while the screen is locked), 20 to 30 s each:
  - one sound a second at 30 fps: none dropped, each scheduled 0 ms
    after its picture (a beat's tick is the first of a frame, so its age
    is one frame), catch-up sounds from the first frame and a reload not
    played. Every render carried a host time, 11.6 ms ahead of now.
    Without the lead every sound started late (12 to 22 ms); with it
    (24.2 ms) every one started on its own sample. Frame jitter per
    second: mean 0.5 to 2.2 ms, largest 7.9 ms;
  - twelve a second at 15 fps (a copy of the metronome beating every 5
    ticks): 12 played a second, none dropped, all on their own sample,
    scheduled 0 to 50 ms after the picture (mean 25), frame jitter mean
    2.1 to 4.3 ms, largest 8.4 ms. A second run of it, 15 s while the
    machine was busy with other builds: mean 6.6 to 8.3 ms, largest
    22.3 ms, every sound still on its own sample.

  The jitter is with a timer, not the display link, so the screen's own
  refresh is not in it. It stays under a frame, so the bare formula is
  kept with no smoothed offset from movie time to the audio clock (the
  design's alternative); whether 20 ms swings under load are heard in a
  fast stream of hits is for the ear (the owner's check).
- The default output's own latency, as the device reports it (read with
  `AudioObjectGetPropertyData`, no sound played; Mac mini speakers at
  48 kHz): latency 60 frames (1.25 ms), safety offset 48 (1.00 ms), IO
  buffer 512 (10.67 ms), stream latency 183 (3.81 ms), 16.7 ms in all.
  Adding it up, a sound should reach the speaker the lead (about 24
  ms) plus the device's 17 ms plus 0 to one frame (`D`) after its
  picture is put up, before the display's own delay: about 41 to 74 ms
  at 30 fps. **Not the acoustic delay**: nobody has recorded a click
  against the flash yet (the owner's steps below).
- While the sound out ran (in a `--timer` run, which ignores lock and
  sleep), `coreaudiod` held a `PreventUserIdleSystemSleep` assertion for
  the speakers (`pmset -g assertions`). The app stops the engine with
  the feeds on a lock, display sleep or system sleep, and on Mute Sound,
  and pauses it when idle (above). A standalone probe (not the app: an
  `AVAudioEngine` whose only source renders zeros, its main mixer at
  volume 0, Mac mini speakers at 48 kHz, #580) saw the assertion while
  it ran and none 3 s after `pause()` (nor 2 s after a later `stop()`), `start()` after a pause
  take 26 ms on the calling thread and the first render come 36 ms
  after the call (three tries each). The same probe found this
  process's Core Audio process object (the one an output tap leaves
  out) before it made any engine: asking for it is itself a call to
  Core Audio. `swift test` pauses a `SoundOut` whose engine is in
  offline manual rendering mode and wakes it with a sound
  (`anIdleEnginePausesAndTheNextSoundWakesIt`); the app's idle pause
  was not run with sound on (only the owner runs sound), and whether a widget keeps an idle Mac awake
  through a whole idle-sleep timeout was not waited out.

**The owner's check** (sound plays out loud, so a person runs it):

1. `hosts/macos/build.sh`, then
   `hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/sound.json --stats`
   on an unlocked screen. A floating metronome appears; it should knock
   on the first dot and tick on the others, alternately left and right,
   each with the flash, and stderr's `sound played 1 dropped 0` each
   second.
2. Right-click it: **Mute Sound** silences it (`(stopped)` on stderr);
   again turns it back on. The menu-bar item's menu has the same item.
   Mute it, quit (Control-C) and start it again: it starts muted, says
   `sound muted (remembered; ...)` on stderr, and makes no sound until
   Mute Sound is chosen again. Unmute it before going on.
3. Open its panel from the menu: the panel sounds, the floating window
   no longer does (one tick a beat, not two). Full Screen: the same.
4. The delay: film the screen and the speaker with a phone at 240 fps
   (or record the speaker with a microphone beside the flash's light
   sensor), and count the frames from the wide bar's flash to the
   tick's onset. Expected about 41 to 74 ms (above), sound after the
   picture.
5. Feedback: add `"signals": { "audio": { "feed": "audio", "source": "output" } }`
   to the widget, play music, and check that the ticks do not show as
   onsets (`--stats` audio rows; a visualizer beside it). Then the same
   with the sound out started after the tap: Mute Sound, quit, start it
   again (it starts muted, the tap opens), unmute it, and check the ticks
   still do not show as onsets.
6. Idle (#580): with the metronome running, choose **Hide** in its
   window's menu (no surface sounds then; the menu bar's never does).
   30 s later `--stats` shows `(idle)` and
   `pmset -g assertions | grep coreaudiod` prints nothing (with no other
   app playing). **Show Hidden Widgets** in the menu-bar item's menu: the ticks
   come back (the first may be a little late) and so does the assertion.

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
- **Where a menu-bar frame's time goes** (#273). An image set on the
  status item's button costs AppKit a snapshot of the button for every
  *replicant* of the item: a copy of the item in a status-bar window of
  its own, off screen (`-[NSStatusItem _updateReplicants]`, then
  `_redrawReplicantSnapshot:sourceView:` once per replicant, each drawn
  again by its `NSStatusItemReplicantImageView`). The Mac measured has
  ten Spaces and one display, and its items have 20 replicants each: 20
  snapshots for each picture, about 5 to 12 ms of CPU (macOS 27.2, scale
  1), against about a tenth of that in the movie, the frame queue and the
  host's own code. The replicants look tied to the Spaces, so a Mac with
  fewer may pay less; that was not measured.
- **The menu-bar picture in a layer** (#273, #407). The picture is shown
  in a layer over the button (`BarPicture`). A
  layer's contents change is not a display of the button, so it updates
  no replicant. The button keeps a blank image of the picture's size, so
  the item's length, its clicks, menu, tooltip, the popover's anchor and
  the pointer geometry stay as they were; the layer's view takes no
  clicks. The replicants are brought up to date by marking the button
  for display at most once a second; a picture that comes sooner is
  picked up by one pending refresh, at most a second after the last, so
  the replicants are at most about a second behind
  (what another Space, a second display or Mission Control then shows
  was not seen). Their snapshot draws the layer: for the same frame, it is byte
  for byte the snapshot of the button with the picture as its image
  (20 by 20, 40 by 20, 36 by 18, 38 by 36 and 360 by 180 pixels at
  scale 1). A template image (the clocks, the visualizers' bars, the
  monitor) has to be tinted as the button tints it, so the button's own
  cell draws it, once into the layer and again for each replicant's
  snapshot, whose appearance may be another. A light or dark change of
  the menu bar tints a picture that stands still again. The button's
  blank image is then a template too: AppKit dims half of the replicants'
  snapshots here, and dims them differently over a blank image that is
  not one (found by measuring, not documented). ("What was run", #407.)
  An error glyph goes on the button as before, with the layer cleared.
  The other levers measured did not lower the cost: the `CGImage` in
  CoreGraphics' native byte order and a fixed item length; the host's
  own share (pixel copies, the template pass) is about a tenth. Frames whose pixels did not change
  are not set, and frames the engine knows would not change are not
  rendered. An open popover's panel view is not a status item and costs
  little beside it. ("What was run", #273.)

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
  have a value, instead of once for 0.2 s. The rest of #186 added 6:
  a gap in the recorded readings marked at each signal's first reading
  after it (a reading sampled before the stop not ending it, a slower
  signal moving it on); a call with a time
  limit giving its answer, and one blocked on a semaphore timing out,
  starting nothing while it hangs and running again once it returns; a
  timed-out `system` reading failing every signal and forgetting the
  last sample; and a network counter wrapping at 2^32 (3 GB across a wrap in 600 s
  counted; 4 GB in a second, or bytes and packets both going back,
  taken for a reset).
- For #186, on the same Mac (Tailscale disconnected, so no VPN
  interface carried traffic): `--render-once` with `net_in` and
  `net_out` read `every` 60 s and then 600 s (one rate over the whole
  run), bracketed by `netstat -ib` summed over the `Link#` rows of the
  interfaces the host counts. 60 s: 577 KB/s in and 25.1 KB/s out
  against `netstat`'s 567 and 22.8 over 70.7 s (the bracket includes the
  start-up). 600 s, before the wrap fix: 0 in (the Wi-Fi counter, which
  this process gets as 32 bits, wrapped in the interval: a probe read
  555,512,832 where `netstat` read 387,102,591,418, the same modulo
  2^32) and 47.3 KB/s out against 47.1; after it, 679 KB/s in and 43.4
  KB/s out against 672 and 43.2 over 611.9 s (no wrap fell in that
  interval: the wrap itself is checked by the unit test). The menu-bar app with `--timer
  --stats` ran a monitor and a monitor whose `system` feeds had a
  `timeout` of 0.000001 s for about 250 s, eight `yes` processes loading
  the CPU, and was stopped by PID: the monitor drew 249 frames, one a
  reading, and no reading timed out; the other said once per signal that
  the reading took too long, and drew once. `widgets/monitor.ps` was
  rendered with `psanim frame` from a CSV with 30 s of readings missing
  and `samplestart` after them: its sparklines start after the gap, and
  999,700 and 999.6 bytes a second read 1.0 MB/s and 1.0 KB/s (they
  read 1,000 KB/s and 1,000 B/s before). Renders from a CSV with no gap
  are byte-identical to the old program's.
- Readings before a gap (#411). `widgets/monitor.ps` rendered with
  `psanim frame` from CSVs of readings with gaps and the host's
  `samplegap` signals: a 20 s lock, two locks a minute apart, one reading
  after an unlock, a gap partly left of the window, and the menu bar with
  a gap in its 30 s window. Each sparkline is drawn before and after each
  gap with the gap empty. With no gap list (no gap, `samplestart` alone,
  neither, or `samplegaps` 0) the panel and the menu bar are
  byte-identical to the old program's. `--render-once --at 50 --gap
  20-35` drew the monitor's readings either side of 20 to 35 s, through
  the host's own sampling and `SignalLog`. `--timer --stats` for 60 s:
  59 frames drawn, one a reading. Three Swift tests: the gap list
  (a late reading, a second stop before any reading, the cap of 4), the
  earliest last reading across signals read at different rates, and the
  `samplegap` bank.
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

- **Desktop widgets** (#203), on the same Mac, with the screen unlocked
  this time, on one 3440 by 1440 display at scale 1.0. `swift test`: 31
  more tests, 78 in all: `place` and the `desktop` block (defaults, each
  key, mistakes refused, the example configs), the positions file (a
  round trip, directories made, a missing, corrupt or newer file), and
  the geometry (fitting, the pixel size to load at by width or height
  within 4096, size limits, resizing from each edge and corner with and
  without the shape kept, which edges a press grabs, keeping a window on
  a screen when a display goes, first places, where the picture is drawn
  (1:1 when it fits, scaled while a resize waits), a box of the movie's
  shape loading by its height, snapping to pixels, the pointer in movie
  units, loop rounds; after the PR's review: two hosts writing the file
  in turn, a bad entry skipped and a broken file backed up, the intended
  place saved rather than a clamped one, shrinking keeping the shape, a
  move before the first load kept, where placements come from, stacking
  by real heights, and `click_through` refused without a menu-bar
  item). `--render-once` of `selftest.json`
  from this build and from `main`'s: the build lights, the runaway
  widget and the menu-bar clock byte-identical; the panel clock (it shows
  seconds) and the monitor (live readings) differ, as they do between two
  runs. The app with a scratch config (a floating clock, a desktop
  monitor, no menu-bar item) and `--stats --positions` in a scratch
  directory, for 15 s, killed by PID: the display link of the first
  desktop window ticked, 30 a second; the floating clock (180 by 60
  points, its shape from a 60-point height) reported itself visible and
  drew 2 frames a second; the desktop monitor, under other windows,
  reported itself occluded and drew only its first frame. 0.15 s of CPU,
  66 MB resident. The clock's frame (`Panel 0`) is 58 percent fully
  transparent pixels: the digits alone, no box. A screenshot was refused
  (no Screen Recording permission for the agent), so nothing was looked
  at on the screen itself, and dragging, resizing, the menu, the panel
  from a desktop window, Spaces and a second display were not exercised
  by the agent. Two more runs of 8 s, the desktop monitor first in the
  config, so the display link was its window's: with a hand-written
  positions file (the clock at 400,1000, 300 by 100 points, locked; the
  monitor at 9000,5000, on no screen) the clock came back at that place
  and size and locked, the monitor was moved onto the display's top-right
  corner, and the file was not rewritten; with no positions file, the
  monitor under other windows (occluded, its first frame only), its
  window's display link still ticked 30 a second, with no fallback timer,
  and the floating clock drew; no file was written. The four clock
  themes with `Panel 0` were rendered over light and dark backgrounds
  (`--render-once`, composites). `examples/desktop.json` for 5 s with no positions
  file: the floating clock (180 by 60) and the monitor (360 by 226) at
  the top right, their right edges 20 points in from the display's.
- **The owner's review of #206** (Hide remembered and Show Hidden
  Widgets, resize cursors and Command grips, Keep in Front, plain drag):
  `swift test`, 6 more tests, 84 in all (hidden and front through the
  positions file, an older file read as shown and as configured, the
  placement's front over `place`, the edge band and Command corner, the
  frame-reads JSON, the plain-drag decision and what a press does, locked
  included); `psanim_frame_reads` in the FFI unit tests and the C smoke
  test (the catalog clock reads the clock and no pointer; the desktop
  example's monitor reads none either, so both move with a plain drag);
  `hosts/macos/build.sh test`. The app itself was not run by the agent:
  the cursors, the grips, the menus, the fallback menu-bar item and
  dragging were not seen on screen.
- **The audio feed and the visualizer** (#176), on the same Mac with the
  screen locked. `swift test`, 14 more tests, 106 in all: the contract's
  scale and band edges (the table in `docs/audio.md`), the window size at
  rates from 16 to 192 kHz, silence and noise 70 dB down reading exactly
  0 with no onset, a steady sine at each band's centre (below Nyquist)
  at 16, 24, 44.1, 48 and 96 kHz and three amplitudes, a stereo WAV
  mixed to mono, chunking that changes nothing, the fixture's
  `sweep.wav` and `clicks.wav` (decoded with AVAudioFile, pushed in
  uneven chunks) against the contract's tolerances, agreement with the
  reference producer's `sweep.csv` and `clicks.csv` (largest difference
  0.00007 on 1601 and 826 rows, the 16 onsets on the same rows), row
  times that never go back, the log and its cursor, and the config.
  `--render-once` of `selftest.json`: the visualizer from the sweep at
  1 s (96 rows, the first two bars tall, the third lower, as `psanim
  sheet` of the reference CSV shows at that time) and with a microphone
  feed (not opened; the resting bars and "no audio feed"), and a missing
  file failing the widget (`expect_error`). The click fixture converted
  with `afconvert` to AAC in M4A, AIFF and 32-bit float stereo WAV at
  44.1 kHz, through `--render-once --at 4.6`: 9 onsets from each, as
  from the WAV; at `--at 0.3` the panel's onset light is lit. `psanim
  check` and `psanim sheet` of `visualizer.ps` (now
  `widgets/visualizers/bars.ps`) with the sweep's and the
  clicks' CSVs, both views: one bar at a time crossing the sweep, a
  spread of bars and the onset light on each click, falling back within
  0.15 s.

  **Cost**, the app with `--timer --stats`, a file feed of the sweep
  (muted, looping), measured from 5 s to 65 s after launch with `ps -o
  time` as above. The menu-bar view at 30 fps: 8.03 s of CPU in 60 s
  (13 percent of one core), 73 MB resident, 30 frames a second drawn,
  100 audio rows a second.
  The panel's view (360 by 180 at scale 1), run as the menu-bar surface
  since the lock keeps a popover occluded (`--open-panel` drew its first
  frame and no more): 18.1 s in 60 s (30 percent of one core), 52 MB.
  The same widget at `fps` 2 used 0.73 s in 30 s (2.4 percent): the audio
  engine, the analysis and the 30 Hz timer. For comparison, the red
  build light (30 fps, the same timer) used 12.1 s in 60 s on the same
  run. `psanim bench` of `visualizer.ps` gives 0.13 ms a frame at 80 by
  40 pixels and 0.22 ms at 720 by 360, so most of the cost is the host's
  per frame (the image made and set), not the movie or the analysis. A
  silent file: 1014 of 1016 frames slept, 0.61 s of CPU in 30 s.
  Rewritten on pkaudio as `widgets/visualizers/bars.ps` (#288), it draws
  the same pixels (every frame of the music fixture, the sweep and the
  clicks, both views, byte for byte against `visualizer.ps` on the
  binary built from main) at the same cost: medians of 0.05 to 0.07 ms at 80 by 40
  and 0.21 to 0.22 ms at 720 by 360, three runs of each interleaved on
  an Apple M4. The panel now sleeps in silence after sound too: its onset
  light reads `onsetpulse`, steady at 0 between onsets, where
  `sinceevent` changed every frame.

- **The waveform banks** (#289), on an Apple M4 with the screen locked.
  `swift test`, 4 more tests, 110 in all: the banks of the fixture's
  `wave.wav` (the music fixture's first 4 s in stereo, decoded with
  AVAudioFile) against the reference producer's `wave.csv` (45 banks,
  largest difference 0.00001, so every trigger on the same sample), a
  steady 220 Hz sine standing still at 44.1 and 48 kHz, silence and
  sound below the floor reading exactly 0, and the stereo ring's order
  across its wrap. `--render-once --at 20` of a throwaway scope and
  goniometer reading the banks, from `maple-leaf-rag.m4a` (AAC, 44.1
  kHz, stereo): a trace starting at a rising crossing, peak 0.15. The
  app itself with `--timer --stats`, both views as menu-bar surfaces,
  muted file feeds looping: `bars.ps` on the sweep drew 30 frames and
  took 100 audio rows a second, as before; the throwaway scope on the
  song drew 30 frames a second and slept only its first 7 frames,
  before the first sound came and while the banks were absent. The
  microphone was not opened.

  **Cost per frame**, the release host's library calls, in a throwaway
  build timing 3000 frames of each, three runs of three surfaces: making
  the banks (the ring copied under a lock, the trigger, vDSP's
  averaging) 0.9 to 2.0 µs; the two `psanim_set_signal_bank` calls of 128
  values each, 41 to 74 µs. So 30 frames a second cost about 1.3 to 2.3
  ms of CPU a second for each surface drawn, 0.1 to 0.2 percent of a
  core, against the 13 to 30 percent the visualizer's frames cost
  (#176 above). Every widget with an audio feed pays it, whether or not
  its movie reads the banks; a frame that sleeps still sets them.

- **The per-frame image path** (#273), on macOS 27.2.1, one 3440 by
  1440 display at scale 1, the machine shared and loaded (load average
  20 to 40 on 10 cores). Each run: the app with `--timer --stats` and a
  config of its own, CPU from `ps -o time` from 10 s to 70 s after
  launch, the `--stats` counters read at both ends; the screen was
  locked for every run in the table (unlocked 20 s runs gave the same
  costs). The visualizer reads the sweep fixture, muted and looping;
  "panel view" is the 360 by 180 view run as the menu-bar surface, as
  in #176; the build light's signal is a command that prints `failure`.
  "Changed" is the hand-over changes of "Where a menu-bar frame's time
  goes" together, in a throwaway build (the layer only for pictures that
  are not template images, so the template row has byte order and fixed
  length only); before and changed runs alternated, two pairs per
  config. Sizes are in pixels. The last column is the process's whole
  CPU over the pictures set on the button, so the visualizer's rows
  also carry the audio analysis and the frames rendered but not set
  (pixels unchanged).

  | Config, 30 fps | Before: CPU share | Changed: CPU share | ms of CPU per picture set (before / changed) |
  |---|---|---|---|
  | visualizer menu bar, 40 by 20 px, template | 14.4%, 15.6% | 14.5%, 12.1% | 9.2, 9.8 / 9.2, 8.9 |
  | visualizer panel view, 360 by 180 px | 30.9%, 30.1% | 33.8%, 32.4% | 11.1, 10.8 / 12.0, 11.5 |
  | red build light, 20 by 20 px | 21.8%, 21.8% | 21.5%, 21.5% | 7.3, 7.3 / 7.2, 7.2 |

  Each change alone on the panel view, 60 s, against a before run
  straight after: native byte order 32.6%, fixed length 30.1%, layer
  30.0%, before 30.1%. (The layer's 30.0% disagrees with "The menu-bar
  picture in a layer" below, where a layer took the same view to about
  4%; that build was not kept, so why it did not help was not
  established. Perhaps it still redrew the button each frame.) The second changed menu-bar run drew fewer frames
  (1539 of 1800) and so used less; per picture it is the same. A
  separate pair of three runs a config before any change gave 14.8 and
  15.0% (menu bar), 31.3 and 28.6% (panel view), 20.2 and 20.9% (build
  light). With the popover open as well (`--open-panel`, unlocked, one
  20 s run) the visualizer used 15.5%, its menu-bar view and panel view
  both drawing. Where the time goes was read from `sample` (20 s, 1 ms)
  of the panel view and of the menu-bar view before any change. A
  throwaway build that put the picture in the deprecated
  `NSStatusItem.view` instead of the button used 1.5 ms of CPU per
  picture with the screen locked; whether that view reaches the menu bar
  was not seen, so the number says nothing yet.

- **The menu-bar picture in a layer** (#273), on the same Mac (macOS
  27.2.1, one 3440 by 1440 display at scale 1, ten Spaces), the screen
  locked for every run, the machine shared (load average 7 to 29 during
  the runs, the other processes using 5.5 to 8.5 cores). Each run: the
  app with `--timer --stats`, CPU from `ps -o time` from 10 s to 70 s
  after launch, WindowServer's over the same 60 s. Before is a frozen
  build of `main`, after one of the branch; they alternated, two pairs
  per config, all frames drawn at 30 a second in both. The configs are
  those of "The per-frame image path" above. Share of one core:

  | Config, 30 fps | Before | After | WindowServer, before / after |
  |---|---|---|---|
  | red build light, 20 by 20 px | 17.0%, 18.4% | 1.9%, 1.7% | 7.5%, 7.5% / 4.2%, 4.9% |
  | visualizer panel view, 360 by 180 px | 27.4%, 25.6% | 4.4%, 4.1% | 8.3%, 8.4% / 4.7%, 4.5% |
  | visualizer menu bar, 40 by 20 px, template (unchanged path) | 13.3%, 11.7% | 12.6%, 11.3% | 4.8%, 5.8% / 5.5%, 5.8% |

  A throwaway app setting a 40 by 20 image on a status item 30 times a
  second, with AppKit's methods counted: 451 `_updateReplicants` and
  9020 `_redrawReplicantSnapshot:sourceView:`, 20 a picture, and 16% of
  a core; the same pictures as a layer's contents, none and 0.2%. Its
  item had 21 status-bar windows: one on screen, 20 off screen holding
  an `NSStatusItemReplicantView`. The replicant snapshots, old path and
  new, compared byte for byte at five sizes, as above; a click at the
  button's centre still hits the button. `--render-once` of
  `selftest.json` from both builds: the same files, byte for byte, but
  for the clock and the monitor, which read the time and the machine
  and differ between two runs of the same build too. Not seen: the
  menu bar itself (nobody looked at the screen), another Space, a
  full-screen app, Mission Control, and a display at scale 2.

- **Template pictures in the layer** (#407), on the same Mac (macOS
  27.2.1, one display at scale 1, ten Spaces, 20 replicants an item), the
  screen locked, the machine shared (load average 5 to 17). Timed as in
  #273 above: `--timer --stats`, CPU of the app from `ps` over 60 s from
  10 s after launch, frozen builds before and after in turn, every frame
  set at 30 a second. Share of one core:

  | Config, 30 fps | Before | After | WindowServer, before / after |
  |---|---|---|---|
  | visualizer `bars`, 40 by 20 px, template | 23.9%, 22.9%, 21.7% | 4.7%, 4.7%, 4.1% | 5.6%, 5.4%, 5.2% / 2.5%, 2.7%, 2.2% |
  | the same view, not a template | 3.2% | 3.8% | 2.1% / 2.5% |

  Two more pairs of the first row at a load of 2 to 4, after a last
  change to how the layer finds its drawing: 19.9%, 23.8% before, 3.2%,
  3.8% after.

  Of the 7.3 to 8.0 ms of CPU a picture before, the movie took about 0.2,
  the `CGImage` 0.01 and the host's main-thread part 0.15; the rest is
  mostly AppKit's. A throwaway app with nothing else in it used 6.2 and
  6.4 ms to set a template image on the button (20 replicant snapshots a
  picture), as much in an `NSImageView` over the button, and 0.1 to 0.2
  as a layer's contents. The cell's drawing costs 0.04 ms a picture.

  The pictures were compared through `BarPicture.swift` itself in a
  throwaway app: 2480 frames (the 20 visualizers' menu-bar views, two
  loudnesses, 31 frames each, at 2x and 1x), in the light and dark
  appearances, plain and vibrant, highlighted and not. The button's
  snapshot with the picture as its image and with the layer, at scales 1
  and 2, and the layer's own contents against the button's drawing: no
  byte differs (another frame in its place: every one differs). So with
  the 20 replicants' content for 25 of the frames, dimmed ones included,
  and with six other sizes, odd ones too. Coloured pictures that are not
  templates were compared between the old `BarPicture.swift` and the new
  in the same way (ten pictures, five sizes, both scales, and the
  replicants for one picture at each): no byte differs. Not seen: the
  menu bar itself,
  another Space or a second display (where the picture may now move once
  a second only), a full-screen app, Mission Control, and a real display
  at scale 2.

- **Loudness in the menu bar** (#607), on an Apple M4, macOS 27.2.1. Every
  visualizer's `Compact` view through `--render-once`, 31 frames over 2 s,
  from one made-up piece (chords, kick, hats) at full level, 26 dB down
  ("soft") and 40 dB down ("quiet"). The opacity of the brightest pixel,
  averaged over the frames, at 2x, with `normalized` and `main`'s movies,
  then with `"brightness": "drawn"` and this version's:

  | View | `normalized`, loud / soft / quiet | `drawn`, loud / soft / quiet |
  |---|---|---|
  | `tunnel` | 1.00 / 1.00 / 1.00 | 0.99 / 0.60 / 0.37 |
  | `waterfall` | 1.00 / 1.00 / 1.00 | 1.00 / 0.56 / 0.30 |
  | `neon` | 1.00 / 1.00 / 1.00 | 1.00 / 0.88 / 0.77 |
  | `starfield` | 1.00 / 1.00 / 1.00 | 1.00 / 0.91 / 0.83 |

  Views that always hold a white pixel (`bars`, `spectrum`, the pets) show
  loudness by shape, as before. When loud beats came in over a soft pad,
  `waterfall`'s mean opacity went from 26% to 13% with `normalized` and from
  25% to 26% with `drawn`. The clock as drawn would have been fainter
  (its brightest pixel is 0.78 of white), so `normalized` stays the default:
  the clock, pachinko, the build light and the eyes are byte-identical to
  the old host's, 54 images. The app itself ran for 14 s with `--timer`
  and a file; how macOS tints the picture in a real bar was not seen.
- **Two hosts writing the positions file at once** (#232): two
  processes running the host's `PositionStore` (its sources compiled
  with a small driver, not the app, since the app writes the file only
  on a drag or a menu choice), started together, each writing 300
  entries of its own to one scratch file: before the lock 302, 309 and
  314 of the 600 survived in three runs; with it, 600 of 600 in five.
  `swift test`, 2 more tests, 92 in all: four threads writing 50
  entries each keep all 200 (each opens the lock itself, so they
  contend as hosts do), and a write waits while the lock is held, then
  keeps the entry written meanwhile; both fail with the lock taken out.
  Two `psanim-menubar` processes on one scratch `--positions` file ran
  6 s and were stopped by PID; the screen was locked, so they paused and
  wrote nothing.

- Issue #177 (the agent visualizer): `swift test` adds 13 tests: the
  hook's lines parsed (and lines cut short, unknown events, a stop with
  no agent refused); the tracker (a repeated start and an unknown or
  repeated stop changing nothing, the counts leaving the window with time
  alone, lines from the past giving no events, a session's end finishing
  its agents only, more agents than slots waiting and taking a finished
  agent's slot after it lingers, stale agents forgotten); the clock; the
  tail (a missing file, a partial last line, a dropped read made again
  from the same place, a renamed and replaced file, a file cut short, the
  first read starting at a line, a rotation's late lines read from the
  old file first, a replay past one read's megabyte); a batch giving the
  slots playback gives; `hosts/agents/sample.jsonl` replayed
  (who runs at 0.05, 1, 4, 12, 29 and 40 s; nine starts and nine
  finishes); the event log; the config (defaults, `time` becoming `run`,
  twelve mistakes refused); and the hook run on 25 crafted payloads with
  `PATH` empty (so builtins only): a prompt holding `"description":"..."`,
  an answer holding `"agent_id":"..."`, a 200 KB answer before the agent's
  id, newlines, `\u` escapes, emoji and
  descriptions cut at every place among escapes and surrogate pairs; every
  line written parses, has only the hook's keys, and holds none of the
  prompt or answer text, and an unwritable file still exits 0. The
  self-test renders the replay at 1 s (three agents running) and a file
  feed whose file does not exist (idle, no error). Existing widgets: the
  base commit's host and this one rendered `selftest`, `widgets`, `eyes`,
  `visualizer-file`, `pachinko` and `desktop` with `--render-once`; all
  117 images are byte-identical except the clocks' and the monitors'
  (the time of day and the machine's counters). Live, with the screen
  locked so with `--timer`: the host on a scratch file, and a headless
  `claude -p --settings` session (Claude Code 2.1.339, a settings file
  in a scratch directory, `PSANIM_AGENTS_FILE` there, no settings file of
  the owner's changed: its checksum was the same before and after)
  launching three subagents. `--stats` read 0 running before (the file's
  earlier session, read back, gave no events), then 3 running with 3
  events, then 2, 1 and 0 with 6 events, though each agent's
  `SubagentStop` came two or three times.
- Issue #427 (the agent visualizer's second pass): `swift test` adds
  four tests and extends two: a held stop finishing once at its last
  stop plus `settle` (a second stop 2.8 s later moving it on, a start
  while held meaning it went on, a session's end finishing a held stop at
  once, a stop after the finish and a read-back stop giving no event);
  held stops of two agents settling in time order; a recorded headless
  run (Claude Code 2.1.341, `claude -p --settings` with a scratch settings
  file and `PSANIM_AGENTS_FILE` in scratch, two subagents) whose double
  stop shows finished early with `settle` 0, and with 5 keeps both
  running until the session ends (and, without that end, finishes each
  once, 5 s after its last stop); a held stop outliving `stale`; the `ran` bank;
  and `settle` in the config (default 5, below 0, above 60 and on another
  feed refused). Live, the host (`--timer --stats`) followed a scratch
  file while a script appended a start, a stop and a second stop 2.8 s
  later: `--stats` read 1 running from the start through both stops, then
  0 running with 2 events about 5 s after the second stop. The panel and the menu bar were rendered with
  `--render-once` from the replay at 1, 4.5, 5, 9.6, 10, 12, 20, 32, 36
  and 60 s with the base commit's host and this one, and two reviewers
  with no context compared them blind (folders shuffled, labels swapped):
  both preferred this one in every state, for the check mark in greyscale
  and the timeline lanes. A second round tried drawing a held stop (its
  bar and clock stopped at the stop, "ran" in grey while still counted
  as running); both reviewers found the rows contradicting the count, so
  that was dropped and the widget is the one the first round passed.
- The app bundle and the silence hint (#677), by an agent: `build.sh
  test` made `psanim-menubar.app`; `plutil -p` showed the keys above,
  `codesign -dv` `Identifier=com.pscatlabs.psanim-menubar`,
  `Signature=adhoc`, `Format=app bundle with Mach-O thin (arm64)`, and
  `codesign --verify --strict` passed. Its binary ran the `--render-once`
  self-test (108 files, as the bare binary), and so did the bundle
  opened by `open -W -n --stdout ... --stderr ... --args <absolute
  selftest.json> --render-once <dir>` (arguments passed, the files
  written, the app quit), and `--args --help` (its usage printed; `open`
  said "Unable to block on applications", the app having quit before it
  could wait). `SilenceWatch` was tested
  with zero buffers and a quiet tone (`SilenceTests.swift`). No tap was
  started, so the prompt and the hint in a live run were not seen.

## Not verified, and limits

- **The agent visualizer (#177) was not seen on screen.** The screen was
  locked, so its frames were read from `--stats` and its look from
  `--render-once` stills; the owner's check is to install the hook and
  watch the menu bar through a session that runs agents. Not tried:
  background agents, agent teams (their `SubagentStart` per message),
  several sessions at once beyond the sample's two, and more agents than
  slots outside the tests. The
  widget draws no text from the lines: a description is kept in the file
  for a later pass, since signals are numbers.

- **The pause and resume of the feeds (#186) was not run live**: the
  screen was locked during every app run, and `--timer` ignores the
  lock. That a lock leaves a gap that the monitor's sparklines start
  after, rather than a ramp across it, was seen only in a render from a
  CSV. Whether the widget's clock runs on through a system sleep (so
  that a sleep leaves a gap too) was not measured. Drawing the readings
  before a gap as their own part (#411) was seen in renders from CSVs and
  through `--render-once --gap`, which marks the gap as `stopFeeds` does
  but does not stop and start the pollers. The owner's check: run the
  monitor an hour, lock the screen for about 20 s and unlock it, and
  compare its network numbers with Activity Monitor's with a VPN on.

- **The live microphone has not been run.** The permission prompt can
  only be answered by a person, so no agent run touched the input device:
  the prompt itself, the `Info.plist` usage string in it (it is in the
  binary: `otool -s __TEXT __info_plist`), `AVAudioSinkNode` on the input,
  the input's rate and channels, the restart on a device change, the
  latency, and whether bars move with music without visible lag and
  settle in a quiet room were none of them seen. A file feed played aloud
  was not heard either (the runs were muted). The owner's check: run
  `examples/visualizer.json` from Terminal with `--stats --open-panel
  visualizer`, allow the microphone, play music, then stay quiet.
- **System output (`"source": "output"`, #199, #466, #677).** The owner
  ran it from a terminal: no prompt from the bare binary, silence until
  the terminal was granted System Audio Recording by hand, then the bars
  moved with the music, on speakers and on earbuds with a microphone (the
  tap-only aggregate), and rested when the music paused. Not seen: the
  prompt from `psanim-menubar.app` (#677), whether a grant survives a
  rebuild of the ad-hoc signed bundle, the `exactly silent` hint in a live
  run (tested with zeros only), the device-change restart, the rate
  check, and the latency. The steps are in "System output: what the
  spike found".

- **Sound out (#476) has not been heard.** The schedule and the mix are
  tested offline to the sample, and the app ran with sound on at volume
  0 with the screen locked; the sounds' level and balance, their timing
  to the ear and to a camera (the acoustic delay), Mute Sound, the panel
  taking over from the desktop window, a device change, and the tap
  leaving the app's own sounds out were none of them heard or seen. The
  owner's steps are in "Sound out". Playing `/Cues` (#194) is tested
  offline, not heard either. The idle
  pause and the remembered mute (#580) are tested offline (the pause
  and wake on an offline engine, the file), not run with sound on; a
  remembered mute was seen at launch on an OSC-only widget.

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
- Pointer input reaches desktop and floating windows only (`mousex`,
  `mousey`, `mousedown`, `hover`, the `click` event), not the menu-bar
  item or its panel, which get only the pointer anywhere (`pointerx`,
  `pointery`). No keys reach any widget.
- All widgets run in one process. A runaway or panicking movie is
  contained by the library (budgets, poisoning, a fresh thread), but a
  crash in native code would take the host down. Untrusted widgets
  belong in a separate process (an XPC service), not built.
- The config is read once at launch; edit it and restart.
- **Full screen** (#309) was run only with the screen locked, where
  macOS counts the window as covered: its frames were drawn and timed
  through `--timer`, but the window, the letterbox, Escape, the pointer
  hiding, the level change on Command-Tab, the menu items and the
  display link on its view were not seen. Nor was whether
  `NSApp.activate()` is granted when it is opened from Terminal at
  launch: if not, the window drops to the normal level and says so on
  stderr, and `--stats` shows `inactive` in its part. One display, at scale 1: a
  second display (`--screen`, **Full Screen On**), a Retina display and a
  display unplugged while it is open were not tried.
- Desktop widgets (#203): see "What was run" for what was seen. A
  window over two displays is drawn at the scale of the display that has
  most of it.

## Owner steps (not done)

- **Signing and notarisation.** The binary is ad-hoc signed by the
  linker, and `build.sh`'s `psanim-menubar.app` by `codesign --sign -`.
  To hand it to others: sign the bundle with a Developer
  ID (`codesign --options runtime --timestamp`), notarise it
  (`xcrun notarytool submit --wait`), and staple the ticket.
- **Login Items.** To start it at login: the `.app` bundle, then System
  Settings > General > Login Items, or `SMAppService.mainApp.register()`
  in a signed bundle. A bare binary can be started by a LaunchAgent plist
  instead. Either way, check the PATH that commands see.
