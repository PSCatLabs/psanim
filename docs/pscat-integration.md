# psanim and PSCat

psanim is a consumer of PSCat's Rust library. It never runs the `pscat`
binary. This page records which PSCat it is built against, what it needed
PSCat to grow, and how the two repositories are built together.

## What is tested together

| | |
|---|---|
| PSCat | [`pscat` on crates.io](https://crates.io/crates/pscat) |
| Version | 0.8.0 (tag `v0.8.0`, commit `a684c21`), recorded in `Cargo.lock` |
| Features | none (`default-features = false`) |
| Repository | https://github.com/PSCatLabs/pscat |

Since #1 psanim depends on a released PSCat from crates.io, not on a git
revision of PSCat's `main`: crates.io refuses a crate with a git
dependency, so this is what lets psanim itself be published. Before it,
psanim followed `main` (from `ef600ee`, where PSCat merged
`feature/0.8.0`, PSCatLabs/pscat#1546) pinned at `dbc1f1d`, 0.7.1.

0.8.0 (#1, with #187 folded in) brought, from `dbc1f1d`:

- **Faster dry media**: drykit's catch carries its values on the stack
  and builds its knuckles in one native call (PSCatLabs/pscat#1587,
  #1604, #1608), and the haze field runs through kernels (#1588). All
  byte-identical. Chalk Proof and Chalk Lecture load and render about
  twice as fast (`docs/benchmarks.md`, "PSCat 0.8.0 and the chalk films").
- **PNG metadata** (PSCatLabs/pscat#1071): `Page::to_png` now writes a
  `Software = pscat X.Y.Z` text chunk. psanim writes its PNGs through
  `psanim::encode_png`, which leaves every text chunk out
  (`Page::to_png_with(&Metadata::none())`), as psanim's PNGs were before.
  So a PSCat upgrade that changes no pixel changes no byte, and a byte
  comparison of sheets stays the check for a version move.
- **`no_glyph` in the UTF-8 check** (PSCatLabs/pscat#1556): UTF-8 shown in
  a Type 3 font with no glyph at those bytes (the pixel faces, `/Phosphor`
  and the rest) is reported too. `check` and `frame` say to show it in a
  face that reads UTF-8, since `unicodefont` cannot help there, where for
  an outline face they still suggest `unicodefont`.
- Additive, not used by psanim yet: hit regions (`hitregion`,
  `Interp::hit_regions_at`, PSCatLabs/pscat#1565, for widgets' hit
  regions), shown text out of a raster render
  (`Interp::set_text_recording`, `shown_text`, #1563; off by default), the
  `/redraw` convention (#1564, #1626), transfer functions and halftone
  screens (#1267, #1268; no psanim film or library calls `settransfer`,
  `setscreen` or `sethalftone`), PSCat's own C ABI (#1562), a per-interpreter
  memory limit (`Limits::max_interp_memory`, #1567) and a wasm clock
  (`ps_set_clock_ms`, #1583). psanim's browser build does not need the
  wasm clock: `realtime` and `usertime` read movie time through
  `ClockSource::host` in every build.
- Not in 0.8.0, so not here: shown text's clip, angle and ink box
  (PSCatLabs/pscat#1652), `<< >>` keeping the first of a repeated key
  (#1727; 0.8.0 keeps the last, as before: #281 is for 0.9.0), and
  `Interp::host_save` / `host_restore` (#1736; #282 is for 0.9.0).

The check for the move: the gate on Rust 1.100.1 with no other source
change than the above, and 16-frame sheets of all 46 gallery films and
the catalog sheet, byte-identical with `dbc1f1d`'s.

Earlier, on `main`: `dbc1f1d` (#170) brought:

- **Drykit's part mode (chalk grown with `/From /To`):** PSCatLabs/pscat#1420,
  a growing stroke's `/Tilt` lanes cut where the stroke is cut, and
  PSCatLabs/pscat#1419, a growing stroke keeps the whole stroke's chunks,
  so its edge no longer shifts at a chunk boundary. A test movie that
  grows a `/Tilt` stroke differs at the tip by a few pixels a frame. No
  gallery film changes: 16-frame sheets of all 45, and every frame of
  Chalk Lecture, Chalk Proof, Birthday, Evening Harbour and Salt Roads,
  are byte-identical with the old pin. (Chalk Proof reveals whole strokes
  through a trimmed clip rather than growing them; Salt Roads' `/Tilt` is
  the crawl's, not chalk's.)
- **Panics contained at the `Interp` boundary** (PSCatLabs/pscat#1560): a
  panic inside a run returns `PsError::Panicked` and poisons that
  interpreter (`Interp::poisoned`), and other interpreters on the thread
  keep working. psanim maps it to its kind `panic` and poisons the movie
  as it did for an unwinding panic (#159), whose `catch_unwind` stays as
  a second line of defence.
- **A host clock** (PSCatLabs/pscat#1566): `Interp::set_clock_source`.
  psanim's `realtime` and `usertime` read movie time through
  `ClockSource::host` instead of replacing the two operators.
- `languagelevel`, `version`, `product` and `revision` are values now
  (`version` is `(2017)`, `revision` PSCat's release); nothing in psanim
  reads them. Also a DOS EPS header (PSCatLabs/pscat#1572), SVG output
  unchanged by a `--max-time` stop (PSCatLabs/pscat#1558) and a
  performance guide (PSCatLabs/pscat#1580).

`486ba2b` (#142) brought PSCatLabs/pscat#1539: Phosphor's redrawn `%`
and the `/Pinpoint-Sparse` face, which pkpixel's table now names. psanim's
suite passed unchanged at `486ba2b`, and of the gallery only Ship It's
frames changed, where they show a `%`.

The host API psanim needs was developed on `feature/psanim-library-api`
(PR [#1410](https://github.com/PSCatLabs/pscat/pull/1410), issue
[#1403](https://github.com/PSCatLabs/pscat/issues/1403)) and merged into
0.7.1.

## Building both together

Nothing to check out: Cargo fetches PSCat from crates.io.

```sh
cargo build --release
cargo test  --release
```

The dependency is declared once, in the workspace `Cargo.toml`:

```toml
[workspace.dependencies]
pscat = { version = "0.8.0", default-features = false }
```

`default-features = false` leaves out PSCat's window (winit, softbuffer):
psanim uses only the headless library, and turns on no other feature.
`Cargo.lock` records the exact version and its checksum, so a build is
reproducible.

### Moving to another PSCat version

1. Change the version in the workspace `Cargo.toml` (`"0.8.0"` accepts
   any 0.8.x; a new minor, such as 0.9.0, needs the line changed), then
   `cargo update -p pscat` (or `cargo update -p pscat --precise 0.8.1`).
   Only pscat's entry in `Cargo.lock` should move; `git diff Cargo.lock`
   shows whether anything else did.
2. Run the gate on the pinned toolchain (`quality_gate` in `SDLC.md`),
   `cargo check --locked --workspace` on the MSRV (`rust-version` in
   `Cargo.toml`; CI's `msrv` job does it), the wasm
   build (`scripts/build_wasm.sh`) and `cargo publish --dry-run -p psanim`.
3. Render a 16-frame sheet of every gallery film, and the catalog sheet,
   with the old binary and the new one, and compare the files
   (`docs/DEVELOPMENT.md`, "Moving the PSCat version").
4. Update the table and the list above, and the measurements a change
   touches (`docs/benchmarks.md`).

A pre-release or an unreleased fix is tried the same way, with a git
source in place of the version (`pscat = { git = "https://github.com/PSCatLabs/pscat",
tag = "v0.9.0-rc.1", default-features = false }`). While the manifest
has a git source, psanim cannot be published to crates.io.

### Building against a local PSCat checkout

To try a change in both at once, point Cargo at the checkout without
editing the manifest:

```sh
cargo test --release --config 'paths=["/path/to/pscat"]'
```

A `paths` override replaces the crates.io source whatever version the
checkout's `Cargo.toml` says (PSCat's `main` can still read 0.7.1 after
0.8.0 is released), and leaves `Cargo.lock` alone.

A `[patch]` does the same through the lock:

```sh
cargo test --release --config 'patch.crates-io.pscat.path="/path/to/pscat"'
```

It applies only when the checkout's version satisfies the manifest's
(`0.8.x` for `"0.8.0"`); otherwise Cargo warns that the patch "was not
used in the crate graph" and builds the crates.io release. It rewrites
pscat's entry in `Cargo.lock`: do not commit that.

## What psanim uses from PSCat

Only the supported, documented API (`docs.rs` surface), nothing hidden:

| psanim needs to | PSCat API | New on the branch |
|---|---|---|
| build an interpreter of the movie's size | `Interp::with_page_scaled` | |
| run setup, the prelude, each frame | `Interp::run_str` | |
| bound untrusted programs | `Limits`, `Interp::set_limits`, `steps_used`, `set_read_roots`, `TrackingAllocator` | |
| add `now`, `tween`, `trimpath`, layers, ... (about 70 operators) | `Interp::register_operator` | yes |
| read the `animation` dictionary; hold `save` objects | `host::Value`, `pop_value`, `push_value`, `lookup` | yes |
| take typed operands, leave results | `pop_f64`, `pop_int`, `pop_name`, `pop_numbers`, `push_real`, ... | yes (documented; `pop_f64`/`pop_int` existed hidden) |
| measure, walk, trim and morph paths | `Interp::current_path`, `set_current_path`, `host::PathSegment` | yes |
| read a frame without copying | `Interp::canvas_premultiplied_rgba8`, `canvas_size` | yes |
| draw on layers and composite them; keep a canvas across frames | `Interp::swap_canvas`, `Page::transparent`, `premultiplied_rgba8_mut`, `from_premultiplied_rgba8` | yes |
| say where in the program a frame failed | `Interp::error_details`, `host::ErrorDetails::backtrace` | yes |
| cancel a render | `Interp::set_interrupt`, `PsError::Interrupted` | yes |
| survive a panic in a run | `PsError::Panicked`, `Interp::poisoned` | yes (PSCatLabs/pscat#1560) |
| make `realtime` and `usertime` read movie time | `Interp::set_clock_source`, `host::ClockSource::host` | yes (PSCatLabs/pscat#1566) |
| encode PNGs, lay out contact sheets | `Page::to_png_with` (with `Metadata::none()`), `pscat::sheet` | `to_png_with` (0.8.0) |
| roll frames back | the PostScript operators `save` / `restore` | |
| know whether a transparency group is open, and which | `Interp::open_group_count`, `innermost_group_serial` (0.8.0, experimental) | yes (PSCatLabs/pscat#1494) |

## The PSCat changes

Three commits on `feature/psanim-library-api`, each reviewable alone:

1. **Host integration API**: `pscat::host` (operators from closures,
   `Value`, the current path as data), canvas access and swap on
   `Interp`/`Page`, `error_details`, `set_interrupt`.
2. **Error backtrace**: the procedures that were running and the element
   in each, including a procedure that failed at its last element.
3. **Docs**: a section in `docs/guides/library.md` and a design note,
   `notes/psanim-library-api.md` (decisions, compatibility, what was left
   out).

They are general: nothing in them mentions animation, time or psanim's
types, and PSCat gains no dependency. `tests/host_api.rs` exercises them
as any embedder would. PSCat's full suite passes with them (3688 tests,
0 failures, `cargo test --profile ci`), clippy and rustdoc are clean, and
`benches/perf` is unchanged (fib 27: 88-90 ms before, 89-90 ms after).

Compatibility: additive only. `PsError` gains the `Interrupted` variant
(the enum is `#[non_exhaustive]`).

## What PSCat could still grow

Found while building psanim, not needed to ship it:

- **Group opacity and blend as PostScript operators.** Done in 0.8.0:
  `begingroup` / `endgroup`. See below for how psanim lives with them.
- **A host query for open transparency groups.** Done in 0.8.0
  (PSCatLabs/pscat#1494): `open_group_count` and
  `innermost_group_serial`. While a group is open `swap_canvas`
  exchanges the page below the group's layer, so a host that draws layers
  by swapping must not do so inside one.
- **The gsave depth.** Done in 0.8.0 (PSCatLabs/pscat#1497):
  `gsave_depth`, which lets psanim put a body's open gsave levels back
  across `endgroup`.
- **Control of the 16-bit fill shadow.** Done in 0.8.0
  (PSCatLabs/pscat#1506): `drop_fill_shadow`. A `swap_canvas` clears the
  shadow, so a persistent movie's frames played in order and frames
  sought to from a checkpoint (a page made from 8-bit pixels) differed by
  a level in translucent fills; psanim drops it before each step that
  either path might start from. A `Page` does not carry the shadow.
- **Virtual files**: a host serving `(name) run` from memory.
- **A host `image`**: painting host pixels under the current CTM.
- **Source positions for procedure bodies.** Done in 0.8.0
  (PSCatLabs/pscat#1405): a backtrace frame carries the line the running
  element was written on. PSCat records it only for a text read under a
  name, so psanim names the movie's load (and its prelude's, under
  another name) with `set_main_file_name` and clears the name after.
- **Dropping an `Interp` during thread-local teardown panics** (the name
  interner's thread-local can be destroyed first). Observed in a test of
  `psanim-wasm`; hosts should drop interpreters explicitly.

## Transparency groups and psanim's layers

What PSCat does with a group open, as a host sees it (PSCat's
`docs/guides/library.md`; the parts psanim relies on are checked by
`crates/psanim/tests/groups.rs`): the program paints on the group's
layer; `canvas_premultiplied_rgba8`, `pages`, `page`, `into_last_page`
and `swap_canvas` all act on the page below that layer, and the group
composites onto whatever page is there at `endgroup`; the end of a run
(and an uncaught error) closes open groups with their marks kept; an
interrupt drops them, leaving the page whole; `swap_canvas` inside a
pattern's `PaintProc` hands the page back.

So a psanim layer opened inside a group would be swapped in *below* the
group and never painted on: its effect lost, and the group composited
onto the layer page instead of the frame. Before psanim guarded against
it, `faded` and `blurred` inside a group drew at full strength and sharp,
and `vignette` and `filmgrain` turned the frame white (the clip mask they
paint landed in the group). A group *inside* a psanim layer or motion is
fine.

What psanim does about it:

- `begingroup` and `endgroup` are PSCat's operators, untouched. (A first
  attempt counted groups by wrapping them in the prelude. It could not be
  made safe: an `endgroup` in a pattern's `PaintProc` closes nothing at
  the page's level, and `//begingroup` must stay an operator.)
- Every question about groups goes through `crates/psanim/src/groups.rs`:
  `groups_open` (how many are open at the page's level) and
  `innermost_group` (which one is innermost). They are asked before a
  layer or pixel effect opens, at the end of a layer's, motion's or
  grouped fade's body, and at the end of a frame's run (`.framedone`,
  before PSCat would close a group left open).
- With an answer, a layer or pixel effect refuses to open inside a group
  (`groupnesting`, naming the word); `faded` and `blended` (`/normal`,
  `/multiply`) run as a group of their own (`.groupfaded` in the
  prelude) by a layer's rules: the caller's alpha and blend mode go to
  the marks inside, the graphics state the body leaves outlasts it, gsave
  levels included (counted with `gsave_depth`, taken off before `endgroup`
  and put back after, however many and whatever the body set); a body
  that ends below the depth it began at (a `grestore` past its start) or
  that `restore`s a save made outside it is refused. Not detected: a body
  that `grestore`s past its start and `gsave`s again, which gets back the
  state the fade began with, where a layer would give back the caller's
  saved level; a body must leave its
  fade's own group innermost, checked by identity; a frame must close
  its groups (`unclosedgroup`).
- What PSCat counts: groups at the page's level, opened by any route
  (`systemdict`, `//begingroup`, bound). A group is closed by `endgroup`,
  `erasepage`, `showpage`, `copypage`, a `restore` past it, the end of a
  run, an uncaught error, a limit or the interrupt flag. An error caught
  with `stopped` does not close one. Inside a pattern's `PaintProc` both
  queries report the page's groups. A group opened under `nulldevice` is
  counted though it has no layer.
- Tested (`crates/psanim/tests/groups.rs`): each refusal and conversion
  above, the pattern and `systemdict` cases, the next frame after an
  error or interrupt with a group open (byte-identical to a fresh
  movie's, all three modes), groups inside layers and motions, and
  parallel renders.

What psanim uses from PSCat for this, all host API on `Interp`
(experimental in 0.8.0), read from inside its native operators mid-run:
`open_group_count`, `innermost_group_serial` and `gsave_depth`. A fade
abandoned by a caught error leaves its group open, like any group whose
`endgroup` was skipped; psanim's record of it is dropped when an
enclosing fade ends or the frame does.
