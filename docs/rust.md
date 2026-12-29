# Using psanim from Rust

The `psanim` crate is the engine: load a program, ask for frames. It has
no platform dependencies beyond PSCat's library and does no I/O of its
own, so it embeds in a server, a GUI, a test, or a browser (through
`psanim-wasm`).

```sh
cargo add psanim                              # from crates.io
cargo add psanim --path ../psanim/crates/psanim   # or from a checkout
```

The Rust API is **Experimental** ([STABILITY.md](STABILITY.md)): a minor
release (0.3 to 0.4) may change it, and its `CHANGELOG.md` section says
what changed. The release pipeline refuses a patch release in which it finds
a break ([RELEASING.md](RELEASING.md#the-rust-api-check)).

## Load and render

```rust
use psanim::{Movie, Options, Scale};

let source = std::fs::read_to_string("movie.ps")?;
let mut movie = Movie::load(&source, &Options {
    scale: Scale::Width(1280),            // output width in pixels; the canvas stays in its own units
    ..Options::default()
})?;

let meta = movie.meta();                  // size, fps, duration, frames, mode, ...
println!("{} frames, {:?}", meta.frames, meta.mode);

let frame = movie.render_frame(120)?;     // any frame, any order
std::fs::write("f120.png", frame.to_png())?;

let frame = movie.render_at(2.5)?;        // or any time, not only frame times
let rgba: &[u8] = frame.premultiplied;    // borrowed until the next render
```

`Movie` owns one PSCat interpreter and is not `Send`: one per thread.

## Options

| Field | What it does |
|---|---|
| `scale` | `Factor(f)`, `Width(px)` or `Height(px)`: output pixels per canvas unit |
| `fps`, `duration`, `seed` | override what the program declared; `seed` also reaches the code before `animation`, so a length computed from random numbers follows it (`Movie::seed_note` says when a declared `/Seed` does not) |
| `params` | values for the program's `param` (`Param::Number`, `Param::Text`) |
| `signals` | a `Signals` set: sampled tracks and event times (`Signals::from_csv`) |
| `budget` | `Budget { setup, frame }` of PSCat `Limits`; `Budget::untrusted()` is a preset |
| `motion_blur` | `Some(Some(MotionBlur { samples, shutter }))` to force, `Some(None)` to disable |
| `read_roots` | directories the program may read; `Some(vec![])` for built-in libraries only |
| `interrupt` | an `Arc<AtomicBool>` another thread raises to stop a render |

## Many frames, many cores

```rust
use psanim::render::render_frames;

let frames: Vec<u64> = (0..meta.frames).collect();
render_frames(&source, &options, &frames, 0 /* one thread per core */, |f| {
    // called in order, on this thread
    encoder.write(&f.premultiplied).map_err(|e| e.to_string())
})?;
```

Each worker loads its own `Movie`. A stateful or persistent movie renders
on one thread whatever is asked (`render::effective_threads`).

## A live host

Nothing assumes an offline loop. Drive the clock yourself and feed inputs
before each frame:

```rust
movie.set_signal("mousex", pointer.x);
movie.set_signal("level", audio.rms());
if clicked { movie.push_event("click", clock.seconds()); }
let frame = movie.render_at(clock.seconds())?;
```

The program reads them with `/mousex signal` and `/click sinceevent`.
A live event track keeps its newest 100,000 events and counts the older
ones, so `eventcount` and `sinceevent` answer exactly from then on;
`clear_events` forgets a track, for a host whose clock starts over. The same program renders
offline with those signals loaded from a file.

`set_signal` replaces the signal with a constant. A dashboard wants the
signal's past as well (a sparkline, a horizon row) and values that glide
between readings, so record each reading at the movie time it arrives
instead; the track keeps the most recent 100,000:

```rust
movie.record_signal("cpu", clock.seconds(), sample.cpu);
```

The program then reads `/cpu signal`, `/cpu 0.5 signalago` (half a
second late, interpolated between readings) or `/cpu 60 120
signalseries` (the last minute), exactly as it reads a recording passed
with `--signals`. In the browser the same call is `engine.recordSignal(name, t, value)` (see wasm.md).

A bank of signals goes in one call: `movie.set_signal_bank("audio.band",
&bands)` or `movie.record_signal_bank("audio.band", t, &bands)` sets or
records `audio.band.0`, `audio.band.1` and so on, which the program reads
with `/audio.band 16 signalbank`. The audio names and scales a live feed
gives are in [audio.md](audio.md).

The engine reads no sound file. To render a film to a song, load the CSV
that `psanim analyze song.ogg` writes and pass it as the options' signals;
the beats come with it, as events on `audio.beat`, and setup can read them:

```rust
let song = Signals::from_csv(&std::fs::read_to_string("song.csv")?)?;
let options = Options { signals: song, ..Options::default() };
```

The movies loaded from one `Options` (the threads of `render_frames`, or
your own) share one copy of its signals, an hour of sound's 104 MB. A movie
you set or record a signal in takes its own copy at that first write.

Muxing the song into a file is the command line's (`render --audio`). A
host that plays it draws the frame at the song's own clock.

Text goes as a text signal: `movie.set_text("now.playing", Some(title))`,
read with `/now.playing (nothing playing) textsignal`, which gives the
default until one is set and after `set_text(name, None)`. Offline,
`Signals::from_csv` reads a column headed `name$` as a text track, each
text held until the next, and `set_text` replaces such a track. It is cut to 256 bytes of UTF-8 at a character's boundary, and the
program only ever gets it as a string: nothing in it runs. A frame that
reads it sleeps until it changes, as for a number. Text signals have names
of their own: `/x signal` and `/x () textsignal` are two signals.
`psanim_set_text(h, name, text)` is the same call in C (a null `text`
forgets it), `engine.setText(name, text)` in the browser.

## Errors

`psanim::Error` is data: `phase` (load, setup, frame *k*, step *n*),
`kind` (a PostScript error name, or `declaration`, `options`,
`stackleft`, `unclosedlayer`, `unclosedgroup`, `groupnesting`), `command`, `line` (setup only),
`backtrace` (the program's procedures, innermost first, with the failing
element marked and, for a procedure written in the movie's source, its
`line`), `stack` (the operands it was looking at), `hint`, and
`printed` (what a failing frame printed before it failed; `printed` in
`to_json()` when there was any).
`Display` prints all of it; `to_json()` gives it to tools. After an
error the movie is still usable: the next frame starts from the
checkpoint.

A `stackleft` from `render_frame` or `render_at` loads the movie a second
time, with its procedures wrapped, to name the one that returned what was
left ([cli.md](cli.md), "`check`, in detail"): its setup, file reads
included, runs again, once for each different `stackleft` up to four.

The one exception is kind `panic`: the engine itself panicked (a bug in
psanim or PSCat, never the program's fault). `Movie::load`, `render_frame`,
`render_at` and `string_snapshot` return it as an error that names the
panic's message and the phase and time it happened at: PSCat contains a
panic inside a run (`PsError::Panicked`, PSCatLabs/pscat#1560) and the
engine catches one anywhere else. The movie is then *poisoned*: the interpreter may be half
way through an operation, so it is not touched again, and every later
call that would run PostScript returns the same error
(`Movie::poisoned()` says so too). The signal and event calls run no
PostScript and stay harmless. To go on, load the movie again; other
movies in the process are unaffected. This holds only in a build that
unwinds, as native release builds do. The browser build
(`[profile.wasm]`) has `panic = "abort"`, so there a panic still ends
the module.

## From C, Swift or another native host

`crates/psanim-ffi` builds `libpsanim_ffi.a`, a static library with a C
ABI (`crates/psanim-ffi/include/psanim.h`): the browser build's
operations, by handle, for a desktop host. `scripts/ffi_smoke.sh` builds
it, compiles a C test against the header and shows the link flags.

```c
psanim_movie *h = psanim_new();
psanim_param(h, "Theme", "amber");              /* for the next load only */
psanim_param_json(h, "Grid", "[65, 5]");        /* an array or object, as JSON */
psanim_param(h, "Signal", "clock");             /* clock-digital reads the time from it */
psanim_options o = {0};
o.height = 44;                                  /* or .scale, or .width */
o.timeout_ms = 1000;                            /* 0 for 5000 */
if (psanim_load_entry(h, "clock-digital", &o))  /* or psanim_load(h, source, &o) */
    fprintf(stderr, "%s\n", psanim_error_text(h));
psanim_set_signal(h, "clock", seconds_since_midnight);
if (psanim_render(h, t) == 0) {
    size_t len;
    const uint8_t *rgba = psanim_pixels(h, &len);  /* until the next call on h */
    draw(rgba, psanim_width(h), psanim_height(h));
}
psanim_close(h);
```

- **Threads.** Each handle owns a worker thread, and its `Movie` lives
  there (a `Movie` is not `Send`). A call blocks until the worker
  answers, so a handle can be used from any thread, one call at a time;
  different handles run in parallel. The threads are for that
  parallelism and for the budgets below, not for isolation: PSCat's name
  table is shared by every interpreter on a thread, and since
  PSCatLabs/pscat#1560 a panic leaves it whole, so a panic in one movie
  does not reach another on the same thread either.
- **Budgets.** A load and each frame have a wall-clock budget. The
  engine's own time limit stops a runaway program with kind
  `limitexceeded`; a frame whose work that limit does not see as one
  piece (a stateful movie's many short ticks) is stopped a moment later
  by the interrupt, kind `interrupt`. Either way the movie goes on, and
  the frames after it are the ones a freshly loaded movie draws, wherever
  the stop fell (#276). Work
  neither can stop (native drawing between the engine's checks): at most
  0.5 s past the budget the call gives up on the thread, returns kind
  `timeout` and drops the movie, and the next load starts a new thread.
  The abandoned thread finishes on its own (`psanim_stuck_threads`
  counts them). Across the process, at most `PSANIM_MAX_BUSY_THREADS`
  (64) workers are running a call with a budget or abandoned and still
  running: each such call reserves one before it is sent, an abandoned
  worker keeps it until its thread ends, and a call past the limit is not
  run, starts no thread, and fails with kind `busy`. A load refused so
  still discards the handle's previous movie, and an unload refused so
  returns 0 and frees the movie shortly after it returns, on the thread
  it ran on.
- **Time.** `realtime` and `usertime` read the movie's time in
  milliseconds, as everywhere in psanim; no program reads the wall clock.
- **Sleep.** `psanim_unchanged(h, t)` (`Movie::unchanged_at` in Rust)
  answers 1 when a render at `t`, with the signals as set, would draw
  exactly the picture `psanim_pixels` holds: the engine records which
  time words, signals and events each frame read. Set the frame's
  signals, ask, and keep the picture on 1 (`docs/widgets.md`, "Sleeping
  when nothing changes"). `Movie::last_frame_reads()` lists the reads;
  `psanim_frame_reads(h)` gives them as JSON (`time`, `signals`,
  `events`, `texts`, `complete`), empty when the last render drew nothing.
- **Hit regions.** A program names shapes with `path /name hitregion`;
  `psanim_hits(h, x, y)` (`Movie::hits_at` in Rust) gives the names of the
  regions of the picture `psanim_pixels` holds that contain a point, as a
  JSON array, topmost first (`["ok"]`, `[]` for none). The point is in
  canvas units with y up, the space of the `mousex` and `mousey` signals,
  so a host converts a click once for both. A frame's regions are the ones
  its drawing tagged; a host that slept through frames asks the picture it
  shows. The browser's `<psanim-widget>` turns a press into a `psanim-hit`
  event (`docs/widgets-guide/web.md`, "Telling the page what was pressed").
  To tell the program too, a host adds the press, after its `click`, to
  the topmost name's track `hit.NAME` at the same time
  (`psanim_event(h, "hit.ok", t)`; #655), as `<psanim-widget>` and the
  macOS host do: the movie reads `/hit.ok sinceevent`.
- **Sound.** A simulation's `step` (or a persistent movie's scene) says
  `/name opts sound`; the host makes the sound (`docs/audio.md`, "Sound
  out"). `Movie::take_sounds()` returns what the ticks said since the
  last call, oldest first: each `Sound` has the tick's time `t`, the
  `name`, the `opts` given (`/Gain`, `/Pitch`, `/Length`, `/Pan`, `/From`,
  `/Hold`, `/Seed`) and
  `catchup`, true for a tick run only to catch up (again after a seek
  back, or by the first or a backward frame to reach the frame one
  interval before it: `render --from`, a host that starts late), which a
  host drops. `psanim_sounds(h)` gives the last
  frame's as a JSON array
  (`[{"t":0.5,"name":"thud","opts":{"Gain":0.5},"catchup":false}]`),
  `[]` when it drew nothing; a failed frame leaves its ticks' sounds for
  the next frame that draws. A movie keeps 4096 between takes, dropping
  the oldest.
- **Pointers** into the handle: the pixels, the meta, the reads and the
  sounds stay valid until the next load, render, unload or close; the error strings until the
  next call that returns a status; the output until the next
  `psanim_output`. The getters invalidate nothing, and a failed render
  keeps the last good frame.
- **Panics.** None crosses the boundary. Kind `panic` poisons the movie
  (`psanim_poisoned`); every render returns that error until the next
  load, which runs on a fresh thread. Every exported function also
  catches a panic of its own.
- **Sandbox.** Programs read only the interpreter's built-in libraries,
  as in the browser.
- **Pixels** are straight RGBA, or premultiplied with
  `o.premultiplied = 1`.
- Return codes: 0 success, 1 an error (`psanim_error` as JSON,
  `psanim_error_text` as the command line prints it), -1 a null handle.

## Debugging a program from the host

`Movie::take_output()` returns what the program printed with `=`, `==`,
`print` and `pstack` since the last call. Output is kept to 64 KB per
call; past that the text ends with a line `[output truncated at 64 KB]`.
`Movie::take_printed()` returns the same text with a `truncated` flag.
`Movie::last_frame_steps()` is the interpreter's step count for the last
frame when a step budget is set.

What `psanim check` says about a film, a host can ask for too, one line
each: `Movie::setup_warnings()` (values left on the stack by setup, and
the like) and `Movie::text_warnings()` (a character no font has). For
options, call `Movie::set_option_check(true)` before the frames are
drawn: `Movie::option_warnings(source)` then names each option that a
library word was given and does not know (`source` is the movie's text),
and `Movie::size_notes()` each line `textflow` set smaller than its
`/Size`. The check changes no pixels.

## Building blocks

Usable without a `Movie`: `psanim::ease` (easing curves by name),
`psanim::pathmath` (flatten, measure, trim, resample paths),
`psanim::raster` (composite, blur, flatten, downscale, frame statistics
and differences), `psanim::signals`, `psanim::sheet` (contact sheets),
`psanim::api` (the vocabulary as a table, Markdown or JSON),
`psanim::voice` (the built-in voices' samples, `voice::render("thud",
&VoiceOptions::default(), 48000)`, the same to the bit on every
platform; [audio.md](audio.md), "Built-in voices"). From C, the voices
need no handle: `psanim_voice(name, opts_json, rate, &len)` returns
`len` floats to free with `psanim_voice_free`, or NULL with the reason
in `psanim_voice_error()`.
