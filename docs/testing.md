# Testing, benchmarking, contributing

## Run everything

```sh
scripts/test.sh                 # all crates: unit, integration, doc and documentation tests
cargo clippy --all-targets -- -D warnings
cargo fmt --all -- --check
scripts/build_wasm.sh && node scripts/wasm_smoke.mjs     # the browser build
```

The player's checks in real browsers, and the widget's `fill` and the
visualizer page's (#435): `scripts/build_wasm.sh && node
scripts/browser_smoke.mjs chromium webkit safari` (or `firefox`; the script's
header says what it needs, and [Browser](wasm.md) what was last run). CI
runs the page checks in headless Chromium and the playground's library examples
(`--playground`, [Browser](wasm.md)) in headless Chromium and WebKit, with a Playwright version pinned in
`ci.yml` ([DEVELOPMENT.md](DEVELOPMENT.md), "Moving the Playwright pin").
The page of `psanim watch` has its own: `cargo build --release && node
scripts/watch_smoke.mjs chromium webkit firefox` (CI runs Chromium).

`--release` matters: the tests render thousands of frames.

`scripts/test.sh` is the gate's test step (`SDLC.md`, `quality_gate`).
With [cargo-nextest](https://nexte.st) installed it runs every test in a
process of its own, the test binaries side by side rather than one after
another, then `cargo test --doc` for the doctests nextest does not run;
without it, `cargo test --release --no-fail-fast`, the same tests. CI
installs nextest at a pinned version (`ci.yml`) and sets
`PSANIM_REQUIRE_NEXTEST=1`, so a runner without it fails rather than
falling back. Its settings are `.config/nextest.toml`: no retries, so a
test that fails once fails the run. Arguments go to the runner
(`scripts/test.sh -p psanim --test docs`), and with any argument the
doctests are left out (`cargo test --release --doc` runs them). Plain `cargo test --release`
runs the same tests, and `release.yml` runs it that way. Since each test
has a process of its own under nextest and binaries run at the same time, a test
must not share a fixed path under `CARGO_TARGET_TMPDIR` (`target/tmp`,
one folder for every test binary) with a test in another binary: name it
for the binary (`atomic-…`, `mcp-…`) or the test.

CI runs the first two on Linux, macOS and Windows (jobs `test`,
`test-macos`, `test-windows`) and the format check on Linux. On macOS
and Windows it fails the job if ffmpeg (with the encoders the renders
use) or node is missing, since the tests that need them pass by skipping
without them (`scripts/ci_tools_check.sh`). On Linux ffmpeg comes from
apt with a time limit and one retry (`scripts/ci_install_ffmpeg.sh`), as
the browsers of `wasm-smoke` and `watch-smoke` and their system libraries do
(`scripts/ci_install_playwright.sh`). `.github/workflows/ci-rerun.yml`
reruns a CI run once when a job never got a runner or one of those
installs ran out of time or found no Ubuntu apt sources (which the
scripts first try to mend, #567), or a package mirror answered the
browsers' install with a 403 or a 5xx (#685), and a second attempt once more when a
job starved again; `scripts/ci_rerun_test.sh` (CI job `test`) runs its
rules on recorded runs, and the install scripts' handling of a runner
with no Ubuntu apt sources, or refused by a mirror, on recorded apt
answers.
[The roadmap](roadmap.md), "Platform",
says what runs where.

## What is tested, and where

| Area | Test | What it pins |
|---|---|---|
| Easing, path math, raster ops, signals, hashing | unit tests beside the code | endpoints, monotonicity, symmetry; arc length; trim proportions; compositing keeps pixels premultiplied; cropped blur equals full blur |
| The engine | `crates/psanim/tests/engine.rs` | strings written by a scene survive the rollback and `string_snapshot` finds them; frames are time-addressable (any order, fresh movie, same bytes); every time scope; tweens and keyframes; paths; layers; every transition starts on A and ends on B; stateful replay and frame-rate independence; persistent seek; motion blur; errors, hints and backtraces; budgets; file access; interrupt |
| The vocabulary | `tests/vocabulary.rs` | every documented word exists; every public prelude and library name is documented, under its own library and no other; a library loads once and an unloaded library's word says which library it is in; no PSCat library redefines a psanim word |
| The libraries | `tests/libraries.rs` | every entrance is absent before, moving during, and **pixel-identical to the plain drawing** after; every emphasis rests at both ends; a motion scales about the drawing's measured centre; exits are entrances backward; scripts, storyboards and cascades give the clocks they promise; boxes cut up cover their parent and interpolate; `within` re-bases and clips; themes; text is measured, wrapped and fitted, and kinetic text ends as plain text; equations set term by term match the line set whole; connectors run edge to edge; charts map data and grow in proportion; code types, focuses and diffs; a frame using every library still depends on its time alone and its viewport |
| Options a library word does not know | `tests/option_notes.rs`, unit tests in `src/optnotes.rs` | `check` names the word, the key and the nearest; the vocabulary table's keys are the ones the libraries read, and a new word with options must note them; no piece, widget, template, catalog entry or doc example is told anything (`docs.rs`, `templates.rs`, `catalog.rs`, `visualizers.rs`) |
| Type smaller than its /Size | `tests/option_notes.rs` | `check` notes a `textflow` line that came out smaller than its /Size, with both sizes and the cause; fitted lines are quiet, and so is every doc example and gallery piece (`docs.rs`) |
| Errors a `stopped` catches in a component | `tests/component_errors.rs` | after a failed `component`, `instance`, `playlist` or `place` the dictionary stack, the graphics state, the clock and the parameters are the movie's, in setup and in a frame |
| Too few operands | `tests/operands.rs` | every word called on an empty stack is named in the error, with what it takes, not the operator inside it; the movie's own code and what it gives a word keep theirs; what `check` says of a tempo that is none |
| A redefined name in the line that failed | `tests/redefined.rs` | it is named with the line of its definition; one that is elsewhere, a library's, or local to a dictionary the movie opened is not, and the error keeps its text; what the failed frame noted is kept |
| Motions, code, formatting | unit tests in `src/motion.rs`, `src/code.rs`, `src/vocab.rs` | poses at the ends of every built-in motion; tokenized lines round-trip; the diff; number formats; ticks; smooth keys; straightening keeps length |
| Documentation | `tests/docs.rs` | every `postscript` fence in the skill and docs runs as a movie; every example and gallery piece loads and renders |
| Calls named in prose | `tests/vocabulary.rs` | a phrase of inline code that is plainly a call (`2 /pop { ... } enters`) ends in a word that exists, has at least the operands the reference gives it, and names no option that nothing reads |
| Commands in the docs | `crates/psanim-cli/tests/unit/doc_commands.rs` | every `psanim` command in a shell, `text`, `console` or unlabelled fence, or in inline code, of `docs/`, `skills/`, `README.md` and `plugin/README.md` is one the CLI's own parser reads; a command that runs one of `scripts/` names a script and options that exist. A fence that shows only the form of a command, not one to run, has the language `text unchecked` |
| The command line | `crates/psanim-cli/tests/cli.rs` | `--json` says when printed output was cut at 64 KB; `check` notes a slow preamble and not definitions or one that prints; `frame` and `sheet` say when `--at` or `--frame` is past the end; `render --format webm-alpha`, `prores4444` and `apng` keep a transparent movie's alpha (decoded with ffmpeg: a clear pixel clear, a half-clear one half, an opaque one its colour), `prores` is ProRes 422 HQ flattened onto the background, an APNG plays once or for ever as `/Loop` says, and a WebP is an animated WebP with alpha (read as a RIFF container; skipped without libwebp, except on Linux CI); in `src/encode.rs`, the ffmpeg arguments of MP4, WebM and GIF are the ones they were before the formats were added |
| Atomic outputs | `crates/psanim-cli/tests/atomic.rs` | `frame`, `sheet`, `render` (mp4, webm, gif), `--poster`, `--contact-sheet` and PNG sequences replace the old file whole; a failure leaves the old file (for a PNG sequence, every old frame) and no `.psanim-*` temporary file; SIGINT, SIGTERM or SIGHUP part way through a gif, mp4 or PNG sequence render (Unix), or Ctrl-Break sent to its process group (Windows), ends the process as that signal would and leaves the old output and no temporary file; Ctrl-C ends a write into a FIFO nobody reads (and, in `src/atomic.rs`, one whose reader stops reading); Ctrl-C ends a video render whose ffmpeg waits on a FIFO nobody reads, whether psanim is writing a frame or waiting for ffmpeg to exit, and ffmpeg with it (and, in `src/encode.rs`, on every platform, with a stand-in for ffmpeg that never reads); `-o` a name with no extension that is not a directory needs `--format`, and with it writes into `/dev/null` or a file; Ctrl-C part way through moving a PNG sequence into place says how many frames moved; parallel runs writing one name leave a whole picture from one of them, seen by a reader that polls; a file held open, a read-only file, `/dev/null` and a symlink; on Windows, a rename blocked by a holder is retried until it lets go (a unit test in `src/atomic.rs`, released by the first retry) |
| Parallel rendering | `src/render.rs` tests | parallel equals serial, in order; errors and sink failures stop the render |
| Contact sheets | `src/sheet.rs` tests | every thumbnail is on the sheet |
| `psanim watch` | `crates/psanim-cli/tests/watch.rs` | driven over HTTP: a file written over, renamed over, made anew or saved at the same length is shown; a file run by a file, and signals; an error keeps the last good film and is mended; an endless setup and an endless frame are stopped by the next save; another `Host`, `Origin` or site is refused, and any path that is not one of its own; cues and a soundtrack (with ffmpeg) are the render's; what a step sounds comes with its frames, as many as `render` mixes, in whatever order the frames are asked for; a signal (Ctrl-Break on Windows) ends it and its ffmpeg. How long a half-written file is waited for is tested on a clock of its own in `src/watch/files.rs` |
| The page of `psanim watch` | `scripts/watch_smoke.mjs` (CI job `watch-smoke`, headless Chromium on Linux) | with the real program and a film saved under the open page: the film plays and starts again; the slider and the keys; an edit shows at the same frame, playing or paused, without a new page; an error shows over the last good picture and clears; the soundtrack runs, pauses and seeks with the picture; a film too heavy to play, and one whose frames are held back under a soundtrack, go on after each stall; a step's sounds play once a round, at their frames, not again after a pause, the slider or a save, and in order and apart when their samples come late or the simulation is slower than the film; a pause before or after any of them, or while the simulation is behind, loses none and doubles none, nor does a save between two sounds of one tick or one that changes the frame rate; the film does not start again before its last sounds. `--prove` breaks the page's script in one place at a time and expects these checks to fail; run it after changing either |
| `psanim check` | `crates/psanim-cli/tests/check.rs`, `raster.rs` tests | a small pop in a busy frame is flagged, also where no sampled frame is; steady fast motion, fades, wipes and counters that step are not; a write into a string made in setup is reported, a copy or a read is not, a stateful movie is left alone |
| The browser ABI | `crates/psanim-wasm` test, `scripts/wasm_smoke.mjs` (CI job `wasm-smoke`) | load, render, signals, errors through the C ABI, natively and in Node |
| PSCat's host API | `tests/host_api.rs` in the PSCat repository | see [pscat-integration](pscat-integration.md) |

Determinism is tested on pixels, not assumed: the same frame must be the
same bytes whether rendered first, last, twice, on another `Movie`, or on
another thread.

## Benchmarks

```sh
psanim bench gallery/epicycles/epicycles.ps          # per-frame timings, serial and parallel
scripts/bench_gallery.sh                             # every gallery piece, as a table
node scripts/bench_chrome.mjs --runs 3                   # the pachinko widgets in headless Chromium, beside native
node scripts/bench_chrome.mjs --wasm old.wasm,web/psanim.wasm   # two builds of the module, turn about, same browser
```

Results and their conditions are in [benchmarks.md](benchmarks.md). The Chromium
script needs `PLAYWRIGHT_DIR` (the `playwright` package) and the wasm and CLI builds;
its header says how.

## Adding a word to the vocabulary

1. Implement it: a native operator in `ops.rs`, or a procedure in
   `prelude.ps` if it must run a body (never `begin` a dictionary around a
   user procedure).
2. Add its entry to `api.rs`. The vocabulary tests fail until it is there,
   and fail if a PSCat library already uses the name.
3. Test it in `tests/engine.rs` (core) or `tests/libraries.rs` (a library word).
4. `scripts/gen_reference.sh` regenerates the skill's `vocabulary.md`.

## Adding a gallery piece

Put `name.ps` and a `README.md` in `gallery/name/`. It must pass `psanim
check` and is picked up by `tests/docs.rs` and `scripts/build_gallery.sh`
automatically. Follow the skill's `craft.md`; look at every sheet.

## Conventions

- The engine crate stays portable: no processes, clocks, or files.
  Platform code goes in `psanim-cli`.
- An error message says what to do. If a mistake is easy to make, add a
  hint for it (`explain` in `engine.rs`) and a pitfall to the skill.
- Do not claim what was not run. Benchmarks say when and on what;
  platform notes say what was exercised.
