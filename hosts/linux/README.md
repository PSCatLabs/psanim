# Native Linux clock window

`psanim-linux-widget` displays the catalog's digital clock in a live Linux
window. It uses the native Rust `psanim` engine, with no browser or WebAssembly.
The host supplies local time as the `clock` signal and asks the engine whether
the picture has changed before rendering another frame.

## Build and run

Rust 1.88 or newer, a C compiler (the window library builds one small C file;
Debian's `build-essential` has one) and an X11 display are required. On ChromeOS,
the Linux environment's XWayland display (`DISPLAY`) is the X11 display. The window backend is
X11, including XWayland; direct Wayland, a tray icon, and desktop placement are
tracked by [the full Linux host issue](https://github.com/PSCatLabs/psanim/issues/178).

```sh
cargo run --release -p psanim-linux-widget
```

The window starts at 480 × 160 pixels and can be resized. Close it with its
window controls. The displayed time follows the Linux environment's local
timezone.

To render one frame without a display (useful in CI):

```sh
cargo run --release -p psanim-linux-widget -- --once clock.png --clock 45296
```

`--clock` is seconds since midnight and is optional; without it, `--once`
uses the current local time. The PNG has the widget's native transparency.

## Scope

This is the first native window on Linux, intended to verify the engine and
ChromeOS GUI path. It opens the built-in digital clock only. The macOS host's
`widgets.json`, build light, system and audio feeds, panels, and desktop or
tray placement remain in the [Linux host issue](https://github.com/PSCatLabs/psanim/issues/178).
