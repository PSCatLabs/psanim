# Widgets on your Mac

psanim widgets are small animated programs that keep running: a clock, a
light that shows whether your last build passed, a system monitor, a pair
of eyes that follow the pointer, bars that move with sound. On a Mac they
live in the menu bar, on the desktop under your windows, or floating
above them. One small app, `psanim-menubar`, runs them all, and one file,
`widgets.json`, says which widgets to show and where.

This page takes you from nothing to a clock floating on your desktop and
a build light in the menu bar. [Configuring widgets](config.md) explains
the file in full, [Widgets in a web page](web.md) puts the same widgets
in a page, and [Writing your own](writing.md) makes a new one.

## What they look like

Every picture on this page was drawn by the app itself
(`psanim-menubar --render-once`, which draws each widget once into PNG
files instead of opening any windows), not mocked up.

The **clock** in the menu bar takes the bar's own colour, dark on a light
bar and light on a dark one. Clicking it opens a larger view, the panel:

![The clock in a light and a dark menu bar](../img/widgets/clock-menubar.png)

![The clock's panel, in the amber theme](../img/widgets/clock-panel.png)

The **build light** is one lamp in the menu bar. Its panel says the state
in words: green for passed, amber for running, red (pulsing) for failed.
It reads a command you choose, such as GitHub's `gh run list`:

![The build light's panel: passed, running and failed](../img/widgets/build-light.png)

The **system monitor** shows the CPU as a number and a line in the menu
bar, and in its panel the CPU and each core, memory, the network, and the
battery on a Mac that has one:

![The system monitor's panel](../img/widgets/monitor-panel.png)

The **eyes** follow the pointer anywhere on the screen, blink, and
startle when you click them. They come in eight styles: normal, sexy,
creepy and scary (top row), cartoon, robot, sleepy and googly (bottom
row):

![The eyes in their eight styles](../img/widgets/eyes-styles.png)

The **audio visualizer** turns sound (the microphone, or a music file)
into sixteen bars, low notes on the left. Here it follows a test tone
gliding from low to high:

![The audio visualizer's panel, following a test tone](../img/widgets/visualizer-panel.png)

## What you need

- A Mac with macOS 14 (Sonoma) or later.
- Apple's command-line developer tools, for Swift and git. Xcode itself is
  not needed. In Terminal: `xcode-select --install`.
- Rust, from [rustup.rs](https://rustup.rs): it builds the psanim engine.
- For the build light: the GitHub command-line tool `gh`, signed in
  (`gh auth login`). The other widgets need nothing else.

The first build compiles the whole engine and takes a few minutes; later
builds are quick.

## Build it

### 1. Get the source

```sh
git clone https://github.com/PSCatLabs/psanim.git ~/psanim
cd ~/psanim
```

This page assumes the clone is at `~/psanim`. If you put it elsewhere,
change `~/psanim` in the commands and the config below to match.

### 2. Build the app

```sh
hosts/macos/build.sh
```

This builds the engine with Rust, then the app with Swift. The app is one
file: `~/psanim/hosts/macos/menubar/.build/release/psanim-menubar`.

### 3. Try it

```sh
hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/widgets.json
```

A clock, a build light for psanim's own repository and a system monitor
appear in the menu bar, and the clock also appears on the desktop. Click
an item to open its panel. To stop the app, click Quit in any panel, or
press Control-C in the Terminal window.

A game to play: `hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/pachinko.json`
floats a pachinko machine (`widgets/pachinko.ps`) above your windows.
Hold it to turn the knob and let go to fire a ball at the gauge's power;
hold until the gauge is full to fire a stream. Command-drag moves it. Only the desktop window takes presses: the menu
bar shows a small machine with its own count (a separate copy, so it does
not follow the game), and its panel does not take clicks. To try it
without the app, [play it in your browser](https://pscatlabs.github.io/psanim/pachinko.html).
`hosts/macos/examples/abyss.json` floats the second game, Abyss
(`widgets/abyss.ps`, a deep-sea boss to beat), played the same way; it has
no menu-bar view. Both turn sound on (`"sound": { "on": true }`,
[Sound](config.md#sound)): the desktop window ticks as balls strike the
nails and chimes when a pocket pays. **Mute Sound**, in the widget's menu
(right-click it), silences it.

For the 31st of December: `hosts/macos/examples/new-years-eve.json` floats
`gallery/new-years-eve/new-years-eve.ps`, which counts down to midnight and
then drops the ball, with fireworks, a tune and balloons
([its README](../../gallery/new-years-eve/README.md)). Start it a minute or
more before. Without the app, [it runs in a page](https://pscatlabs.github.io/psanim/new-year.html).

## Your own widgets.json

The app reads `~/.config/psanim/widgets.json` when it is started with no
file named. Make the folder and the file:

```sh
mkdir -p ~/.config/psanim
touch ~/.config/psanim/widgets.json
open -e ~/.config/psanim/widgets.json
```

`open -e` opens it in TextEdit; any plain-text editor will do. Paste this
in and save (if you type into it by hand, keep the quotes straight: a
curly quote is a mistake in JSON). It floats a clock on the desktop and puts a
build light in the menu bar:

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
    },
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

Change `PSCatLabs/psanim` to your own repository (`owner/name`) to watch
your builds. Then start the app with no arguments:

```sh
~/psanim/hosts/macos/menubar/.build/release/psanim-menubar
```

The clock appears at the top right of the screen, above your windows. The
build light starts amber (it has not heard from GitHub yet), then shows
your latest run: green, amber while one is running, or red.

The app reads the file once, when it starts: after an edit, quit and
start it again. If a value in the file is wrong (a `place` it does not
know, a widget with no `entry` or `source`), the app says which, in the
Terminal window, and does not start. A key it does not know is ignored
without a word, so if a setting seems to do nothing, check its
spelling. [Configuring widgets](config.md) has every setting.

## The menu bar

Each widget whose `place` includes `"menubar"` (the default) gets an item
in the menu bar.

- **Click** the item to open its panel, a larger view of the same widget,
  just below it.
- **The panel** has a **Quit** button, which quits the whole app (every
  widget). When a widget has failed (a program error, a command that
  failed), the panel says what went wrong; so does the tooltip over the
  item.
- **Right-click** (or Control-click) the item for **Show Hidden Widgets**
  (below).

## On the desktop

A widget whose `place` is `"desktop"` sits on the desktop, below all your
windows, like the desktop's icons. One whose `place` is `"floating"`
stays above your windows. A widget can be in the menu bar and on the
desktop at once: `"place": ["menubar", "floating"]`. These windows have
no frame and no shadow: you see only what the widget draws.

New widgets start at the top right of the main display, one under the
next. Then:

- **Move** a widget by dragging it. A widget that reacts to clicks (the
  eyes, for one) keeps a plain drag for itself: hold **Command** and drag.
  Command-drag always moves.
- **Resize** it by dragging an edge or a corner. The pointer turns into a
  resize arrow there. Holding **Command** over a widget shows its outline
  and a handle in the bottom-right corner, which you can Command-drag.
  It keeps its shape unless the config says `"resize": "free"`, and is
  drawn again sharp at the new size a moment after you stop. A free
  window is given its shape as the `Aspect` param, so a visualizer that
  takes it is laid out to fill the window, as it fills the screen
  full screen; any other widget is fitted inside.
- **Right-click** (or Control-click) it for its menu (next list).

The right-click menu of a desktop widget:

- **Open Panel**: the larger view, beside the widget.
- **Lock Position**: it can no longer be moved or resized, until
  **Unlock Position**.
- **Keep in Front**: tick it to float the widget above your windows,
  untick it to put it back on the desktop below them.
- **Hide**: the widget goes away, and stays hidden the next time the app
  starts.
- **Show Hidden Widgets**: brings back every hidden widget.
- **Quit psanim**.

The app remembers where you put each widget, its size, the lock, Keep in
Front and whether it is hidden, by the widget's `name`, in
`~/Library/Application Support/psanim/desktop-widgets.json`. Two copies
of the app running at once (two configs, say) can share that file: each
change takes a lock on it and keeps the other copy's widgets. If a display
is unplugged, its widgets move to a screen you have, and go back when the
display returns.

If every widget is hidden and none is in the menu bar, the app puts an
item of its own in the menu bar, an eye with a line through it, whose
menu has **Show Hidden Widgets** and **Quit psanim**. So there is always a
way back.

## Full screen

Any widget can fill a screen, which suits the audio visualizers best: a
song playing, the bars or the synthwave road over the whole display.

- **From a menu**: **Full Screen** in a menu-bar item's right-click menu
  or a desktop widget's, or the **Full Screen** button in a panel. It
  opens on the screen the pointer is on (from a desktop widget's menu,
  on that widget's screen). With more than one display, **Full Screen
  On** lists them.
- **From Terminal**: `--full-screen NAME`, with the widget's `name` from
  your config, opens it at launch, on the display with the menu bar; add
  `--screen 2` for another display. For a song:

  ```sh
  ./play-visualizer.sh -f -v synthwave ~/Music/song.m4a
  ```

The window has no frame and covers the menu bar and the Dock. The widget
is given the screen's shape (its `Aspect` param), and a visualizer that
takes it is laid out to fill the screen
([The shape](writing.md#writing-a-visualizer) lists which do). Any other
widget keeps its shape, with black bars at the sides (or at the top and
bottom) where the screen's shape differs. It is drawn at the screen's own pixel
size, up to 2880 by 1440 pixels (a larger display scales that up). A
widget whose frames are slower to draw than its frame rate allows is
drawn smaller and scaled up to fill the screen; the app prints the size
it chose. The pointer hides after two seconds without moving, and comes
back when you move it.

- **Escape** closes it, as does **Exit Full Screen** in the same menus.
- Switching to another app (Command-Tab) leaves it behind your windows,
  as an ordinary window, until you click it or come back.
- The widget's menu-bar item and desktop window keep running beside it,
  and its panel can be open too. A sound feed is shared by all of them: a
  song is played once, the microphone opened once.

## Starting at login

Start the app with a launch agent: a small file that tells macOS to
run a program when you log in. (`build.sh` also makes an app bundle,
`psanim-menubar.app`, beside the program. Adding that under Login Items
in System Settings should do the same, but has not been tried.) Save this as
`~/Library/LaunchAgents/com.psanim.widgets.plist`, with `YOU` changed to
your user name (run `whoami` to see it):

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>com.psanim.widgets</string>
  <key>ProgramArguments</key>
  <array>
    <string>/Users/YOU/psanim/hosts/macos/menubar/.build/release/psanim-menubar</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>StandardErrorPath</key>
  <string>/tmp/psanim-widgets.log</string>
</dict>
</plist>
```

Write the full path, starting `/Users/`, not `~`: launchd starts the
program itself, not through a shell. Then load it once (from then on it
starts at each login):

```sh
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.psanim.widgets.plist
```

To stop it starting at login:

```sh
launchctl bootout gui/$(id -u) ~/Library/LaunchAgents/com.psanim.widgets.plist
rm ~/Library/LaunchAgents/com.psanim.widgets.plist
```

A program started this way sees a short `PATH`. The app adds
`/opt/homebrew/bin` and `/usr/local/bin` for the commands your widgets
run, which is where Homebrew puts `gh`; a tool anywhere else needs its
full path in the config.

## Quitting

- **Quit** in any widget's panel, or **Quit psanim** in a desktop widget's
  right-click menu, quits the app and every widget in it.
- Started from Terminal: Control-C in that window.
- Started at login: `launchctl bootout` as above, or Activity Monitor
  (search for `psanim-menubar`).

## Troubleshooting

**A widget is missing from the menu bar.** Look in three places:

- **A full menu bar, or the notch.** On a MacBook with a notch, items
  that do not fit are hidden behind it, with no warning. Quit an app that
  has a menu-bar item to make room. The widget keeps running while it
  is hidden.
- **macOS's own settings.** Recent versions of macOS let you choose which
  apps may show items in the menu bar, in System Settings. If
  `psanim-menubar` is turned off there, its items do not show.
- **A menu-bar manager** (Bartender, Ice and the like) may have hidden it.

**A desktop widget is missing.** Right-click any menu-bar item of the app
for **Show Hidden Widgets**. With no menu-bar item, look for the eye with
a line through it. A `desktop` widget sits under every window: hide your
windows, or show the desktop, to see it.

**Nothing moves while the screen is locked.** That is on purpose: the app
pauses every widget, and stops running their commands, while the screen
is locked, the display sleeps, the Mac sleeps, or another user's session
is in front. They catch up as soon as you are back.

**The build light stays amber.** Its command has not answered with a
state it knows. Run the command yourself in Terminal; if `gh` is not
signed in, run `gh auth login`. Started at login, the app may not find a
tool outside `/opt/homebrew/bin` or `/usr/local/bin`: give its full path.
When a command fails, the panel shows the error and the widget keeps its
last value.

**A widget shows a red mark.** Its program failed. The tooltip and the
panel give the error. The app tries again after 2 seconds, then 4, 8 and
so on up to a minute; the other widgets carry on.

**What is it doing?** Start the app from Terminal with `--stats`:

```sh
~/psanim/hosts/macos/menubar/.build/release/psanim-menubar --stats
```

Every second it prints, for each widget, the frames it drew, the frames
it skipped because nothing had changed, and the frames the engine slept
through. A widget whose picture does not change (a green build light)
should draw almost nothing: that is how the app stays cheap.

**Trying a config without moving your widgets.** `--positions FILE` keeps
the positions in another file, so a test config does not move the
widgets you use:

```sh
~/psanim/hosts/macos/menubar/.build/release/psanim-menubar ~/test-widgets.json --positions ~/test-positions.json
```

**Seeing a widget without opening it.** `--render-once DIR` draws every
widget of a config once into PNG files in `DIR` and exits: the menu-bar
view at two sizes, over a light and a dark bar, and the panel. Useful
for checking a config, or a widget you are writing.

```sh
~/psanim/hosts/macos/menubar/.build/release/psanim-menubar ~/.config/psanim/widgets.json --render-once ~/Desktop/widget-pictures
```

## What has and has not been checked

The build from a fresh clone, the pictures on this page and every
config on this page (through `--render-once`) were run on an Apple M4
Mac with macOS 27. The app has automated tests for its config, its
feeds, the desktop windows' geometry and the positions file, and CI
builds and tests it on every change to the app or the engine. These
have **not** been checked in a recorded run, so tell us if they
misbehave:

- **The app on an unlocked screen.** The recorded runs of the app were
  made with the screen locked, or without anyone looking at the screen:
  how the widgets look in a real menu bar and on a real desktop,
  dragging, resizing, the right-click menus, the panel opening, and the
  eye item that appears when every widget is hidden were not seen in
  them.

- **Full screen on an unlocked screen.** Its frames were drawn and timed
  with the screen locked, so the window itself, the black bars, Escape,
  the pointer hiding, Command-Tab and the menu items were not seen, nor
  the panel open beside it (only the menu-bar view ran beside it). A
  second display and a Retina display were not tried either.

- **The live microphone.** The audio visualizer has been run from sound
  files, but nobody has yet allowed the microphone and watched the bars
  move with music.
- **What the Mac plays** (`"source": "output"`). Run by the owner: the
  bars follow the music on speakers and on earbuds, once the app that
  started `psanim-menubar` (the terminal) was allowed System Audio
  Recording by hand; started from a terminal, no prompt came. The app
  bundle `psanim-menubar.app`, opened with `open`, is expected to ask for
  itself; nobody has seen that prompt yet.
  `hosts/macos/examples/visualizer-output.json` is the config to try.
- **Sound** (`"sound"` in the config). The timing and the mix are
  tested offline, sample by sample, and the app ran with sound on at
  volume 0, but nobody has listened to it: how loud the sounds are,
  whether they keep time with the picture to the ear, Mute Sound (and
  that it is remembered when the app starts again), the engine pausing
  after 30 s with no sound and waking for the next, and a
  widget not hearing its own sounds through `"source": "output"`.
  `hosts/macos/examples/sound.json` (a metronome) is the config to try,
  and `pachinko.json` and `abyss.json` sound too.
  The OSC out (`"osc"`) was received on a localhost socket, not by
  SuperCollider, Pure Data or Max, and Mute Sound, sleep and a lock
  stopping it were not tried;
  `hosts/macos/examples/sound-osc.json` is the config to try.
- **The launch agent** above: the file is a valid property list
  (`plutil -lint`), but it has not been loaded at a login.
- The exact wording of macOS's menu-bar settings, which changes between
  versions.
- An Intel Mac, a second display, and the battery card on a laptop.
