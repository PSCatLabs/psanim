<p align="center">
  <picture>
    <source media="(prefers-color-scheme: light)" srcset="docs/img/logo-light.gif">
    <img src="docs/img/logo.gif" width="456" alt="The psanim logo: an amber tile with an ease-in-out curve cut through it and a coral point at its end, beside the word psanim. The point runs back to the start and plays forward again, redrawing the curve.">
  </picture>
</p>

# psanim

Programmable animation in PostScript, on the [PSCat](https://github.com/PSCatLabs/pscat) graphics engine.

A movie is one PostScript file: a declaration, and a `scene` procedure
that draws the frame for the current moment. psanim runs it on the PSCat
interpreter (as a library, in process) and gives you frames, contact
sheets and video. There is no timeline and no scene graph. **A frame is a
function of its time**, so any frame renders on its own, in any order, on
every core.

```postscript
%!PS
<< /Size [640 360] /Duration 4 /FPS 30 /Background [0.06 0.07 0.10] >> animation

/scene {
  % A ring of dots, each starting a little after the last.
  0 1 11 {
    /i exch def
    i 0.08 {
      gsave
        320 180 translate
        i 30 mul  0 2 /cubic-inout tween 360 mul add rotate
        0.3 1.2 /back-out tween 110 mul 0 translate
        i 12 div 0.7 1 sethsbcolor
        0 0  0.3 1.0 /spring tween 14 mul  0 360 arc fill
      grestore
    } staggered
  } for
  % The title draws itself on, then fills.
  /Helvetica-Bold findfont 54 scalefont setfont
  320 162 moveto (psanim) dup stringwidth pop 2 div neg 0 rmoveto
  true charpath
  gsave 1.2 2.6 /cubic-out tween { 1 setgray fill } faded grestore
  0 0.6 2.2 /cubic-inout tween trimpath
  1 0.85 0.3 setrgbcolor 1.5 setlinewidth stroke
} def
```

```sh
psanim check  examples/hello.ps                 # loads it, samples frames, reports problems
psanim sheet  examples/hello.ps -o sheet.png    # twelve frames on one image
psanim frame  examples/hello.ps --at 2.4 -o still.png
psanim render examples/hello.ps -o hello.mp4    # 120 frames in about 0.1 s
```

That is the core vocabulary. Most films are written a level up, with the
libraries: draw each thing at rest, in a box, in theme colours, then say
when it arrives and by what motion.

```postscript
%!PS
<< /Size [640 360] /Duration 6 /FPS 30 >> animation
/pkdiagram use
/slots canvasbox 10 vmin inset 0.35 splity exch pop 3 14 vmin cols def
/scene {
  ground
  /display 30 face /fg ink 36 300 moveto (How a frame is made) /glyphs 0.03 /mask-up kinetic
  {
    0.9 wait
    0.6 { /pop { (program) slots 0 get /surface node } entering } then
    0.6 { /pop { (clock) slots 1 get /surface node } entering
          slots 0 get slots 1 get << /Draw 0.1 0.6 /cubic-inout tween >> edge } then
    0.6 { /pop { (picture) slots 2 get << /Fill /accent /Ink /bg >> node } entering
          slots 1 get slots 2 get << /Draw 0.1 0.6 /cubic-inout tween /Pulse 1.2 2 pulsetrain >> edge } then
  } script
} def
```

## What is here

- **An engine** (`crates/psanim`): load a program, render any frame.
  Pure movies, stateful simulations with a `step` procedure, persistent
  canvases for paintings; motion blur; parameters, signals and events
  from outside; budgets and file confinement for programs you did not
  write.
- **A core vocabulary of about 160 words** added to PostScript: a clock (`now`),
  time scopes that re-base it for a procedure (`during`, `delayed`,
  `looped`, `staggered`), eased values (`tween`, `between`,
  `keyframes`), arc-length path operations (`trimpath`, `pathpoint`,
  `morphpath`), layers (`faded`, `glowing`, `blurred`), reels with
  transitions, text helpers. One table in the source generates the
  reference, `psanim api`, and the agent skill.
- **A CLI** (`crates/psanim-cli`): `info`, `check`, `watch` (a live
  preview that follows the file), `frame`, `sheet`,
  `render` (MP4, WebM, GIF, PNG sequence), `analyze` (a sound file),
  `bench`, `api`. Everything has
  `--json`. `psanim mcp` serves them as MCP tools for agents.
- **A browser build** (`crates/psanim-wasm`, `web/`): the same engine in
  WebAssembly, a `<psanim-player>` element, a playground, and
  `<psanim-widget>` for movies that keep running in a page with live
  inputs ([widgets](docs/widgets.md)). It is also an npm package,
  `psanim` (`npm/`; [Browser](docs/wasm.md#from-npm)).
- **A native static library** (`crates/psanim-ffi`): the browser
  build's operations behind a C ABI, by handle, each movie on a thread
  of its own with a wall-clock budget, for desktop hosts
  ([from C or Swift](docs/rust.md#from-c-swift-or-another-native-host)).
- **A macOS menu-bar host** (`hosts/macos/`): widgets in the menu bar,
  in Swift over that library, fed by the clock, shell commands and HTTP
  JSON endpoints from a config file ([README](hosts/macos/README.md)),
  and, as a preview, on the desktop or floating above other windows.
- **A Linux clock window** (`hosts/linux/`): a small native host for the
  catalog's live digital clock, including ChromeOS's Linux environment
  ([build and run](hosts/linux/README.md)).
- **Films to music**: `psanim analyze` finds a song's beats, loudness and
  bands, a movie cuts and moves to them, `render --audio` puts the song in
  the film, and `check --sync` and `sheet` show from stills whether the
  picture is on the beat ([the chapter](skills/psanim/references/audio.md)).
  A movie makes sounds of its own too, on cues or from a simulation.
- **Audio visualizers** (`widgets/visualizers/`): widgets that follow
  sound, outside any host, on the shared words of `/pkaudio use`
  ([writing one](docs/widgets-guide/writing.md#writing-a-visualizer));
  `./play-visualizer.sh -v NAME SONG` plays a song with one on the Mac
  (`-f`: full screen).
- **Pachinko games** (`widgets/pachinko.ps`, `widgets/abyss.ps`): games on
  `/pkpachinko use`, a toolkit where a board is data, the game is hooks and
  the look is a skin ([the chapter](skills/psanim/references/pachinko.md)).
  Starfall and Abyss are [to play in a browser](https://pscatlabs.github.io/psanim/pachinko.html)
  or float on the Mac's desktop ([the guide](docs/widgets-guide/mac.md)).
- **Libraries for saying what you mean** (`/pkmotion use` ...): boxes and
  themes, named motions that work on any drawing (`2 /pop { ... }
  enters`), kinetic type, diagrams with flowing edges, code panels and
  animated diffs, charts that move between datasets, brush marks, balls
  that bounce off pins into pockets, pachinko games. About 200 more words in twelve
  libraries, written in PostScript.
  [Design](docs/vocabulary-design.md), [evaluation](docs/vocabulary-evaluation.md).
- **A gallery** (`gallery/`): forty-five films, each one file. [Watch them](https://pscatlabs.github.io/psanim/gallery.html), or see the [index, with stills](docs/gallery.md).
- **An agent skill** (`skills/psanim/`) and a documentation site built
  from the same text; **a plugin** (`plugin/`) that installs the skill and
  the MCP server in Claude Code or Codex ([README](plugin/README.md)).
- **A host API for PSCat**, released in PSCat: what PSCat needed to
  become a library other applications build on.
  [Details](docs/pscat-integration.md).

## Install

Each release ([Releases](https://github.com/PSCatLabs/psanim/releases))
carries the command-line tool for macOS on Apple silicon and Linux x86_64
(glibc 2.28 or newer), the browser engine with its player, and
`SHA256SUMS`; download, check, unpack, and put `psanim` on `PATH`.

From the registries, once the owner has turned each on
([docs/RELEASING.md](docs/RELEASING.md)):

```sh
cargo install psanim-cli --locked    # the CLI from crates.io; the binary is `psanim`
cargo add psanim                     # the engine, as a Rust library (docs/rust.md)
npm install psanim                   # the browser engine and its elements (docs/wasm.md)
```

The crate with the binary is `psanim-cli` (`cargo install psanim` finds
only the library). A release candidate is never on crates.io or npm: it
is a GitHub pre-release, installed from its assets and its tag
([docs/RELEASING.md](docs/RELEASING.md#testing-a-candidate)). The plugin for Claude Code and Codex installs from this
repository's marketplace ([For agents](#for-agents)). Video output needs
`ffmpeg` on `PATH`. What stays stable between versions:
[STABILITY.md](docs/STABILITY.md).

## Build

psanim builds against PSCat 0.8.0 from crates.io, which Cargo fetches;
`Cargo.lock` records the version. To build against a local PSCat
checkout, see [psanim and PSCat](docs/pscat-integration.md#building-against-a-local-pscat-checkout).
Rust 1.88 or later: the `rust-version` in `Cargo.toml`, which CI's `msrv`
job checks the workspace with (`cargo +1.88 check --locked --workspace`),
so a dependency version in `Cargo.lock` that needs a newer Rust fails a
pull request, not a release. The gate and the releases use the pinned
1.100.1.

```sh
cargo build --release                # target/release/psanim
scripts/test.sh                      # about 500 tests; renders thousands of frames
                                     # (cargo-nextest if installed, else cargo test --release)

# 3. optional
scripts/build_wasm.sh                # web/psanim.wasm (needs: rustup target add wasm32-unknown-unknown)
scripts/build_gallery.sh             # render every gallery film into site/gallery/
scripts/compare_renders.sh OLD NEW   # two binaries, every film, widget and catalog element, frame by frame
gh workflow run compare.yml --ref BRANCH   # the same, main against BRANCH, on GitHub's runners
scripts/build_site.py                # the documentation site, into site/
python3 -m http.server -d site 8000
```

Video output needs `ffmpeg` on PATH. Everything else is Rust and the
standard library of Python 3 (for the site).

## Documentation

| | |
|---|---|
| [Writing an animation](docs/authoring.md) | the tutorial |
| [Staging](skills/psanim/references/stage.md), [type](skills/psanim/references/type.md), [diagrams, code, charts](skills/psanim/references/explain.md), [ink](skills/psanim/references/ink.md), [storytelling](skills/psanim/references/storytelling.md), [films to music](skills/psanim/references/audio.md) | the libraries, by what you want to make; every example is run by the tests and rendered on the site |
| [Patterns](skills/psanim/references/patterns.md), [craft](skills/psanim/references/craft.md), [pitfalls](skills/psanim/references/pitfalls.md), [modes](skills/psanim/references/modes.md) | the chapters, shared with the agent skill; every example is run by the tests |
| [Vocabulary](skills/psanim/references/vocabulary.md), [library vocabulary](skills/psanim/references/vocabulary-libraries.md) | every word (generated) |
| [Widgets on your Mac](docs/widgets-guide/mac.md) · [configuring them](docs/widgets-guide/config.md) · [in a web page](docs/widgets-guide/web.md) · [writing your own](docs/widgets-guide/writing.md) | the widgets user guide |
| [Command line](docs/cli.md) · [Rust API](docs/rust.md) · [Browser](docs/wasm.md) · [Widgets](docs/widgets.md) · [Audio signals and sounds](docs/audio.md) | reference |
| [Stability](docs/STABILITY.md) · [Releasing](docs/RELEASING.md) | what a version keeps; how a release is cut and published |
| [Architecture](docs/architecture.md) | the model, the decisions, what was rejected |
| [The expressive vocabulary](docs/vocabulary-design.md) · [its evaluation](docs/vocabulary-evaluation.md) | the five ideas behind the libraries, and what fresh agents did with them |
| [psanim and PSCat](docs/pscat-integration.md) | the version, the API, building both |
| [Security](docs/security.md) | what is and is not guaranteed for untrusted programs |
| [Benchmarks](docs/benchmarks.md) · [Testing](docs/testing.md) | measurements and how to repeat them |
| [Limits and roadmap](docs/roadmap.md) | what it does not do |

The same pages, with diagrams, films and a live player: `scripts/build_site.py`.

## For agents

`skills/psanim/SKILL.md` is a skill: how to author, check, look at and
render a movie, with tested recipes and a list of what goes wrong. Ten of
the gallery pieces were written by agents given that skill and nothing
else; their friction reports shaped the engine and then the libraries
([evaluation](docs/vocabulary-evaluation.md)).

The loop is built so an agent need not watch anything: `psanim check`
reports blank frames, stillness, pops and loop seams as data; errors name
the frame, the command, the procedure and the element, and suggest a fix;
`psanim sheet` puts motion on one image.

**The plugin for Claude Code and Codex** installs the skill and the psanim
MCP server (`psanim mcp`: `check`, `sheet`, `frame`, render jobs, `api`):

```text
/plugin marketplace add PSCatLabs/psanim
/plugin install psanim@psanim
```

In Codex: `codex plugin marketplace add PSCatLabs/psanim`, then `codex
plugin add psanim@psanim`. It uses an installed psanim, or downloads the
release's binary (macOS on Apple silicon, Linux x86_64 with glibc 2.28 or
newer) and checks it against `SHA256SUMS`; elsewhere, build psanim and put
it on `PATH`. [plugin/README.md](plugin/README.md) has the details: the
tools, where files are saved, the limits.

## Status

A first version: the engine, CLI, browser build, gallery and docs work.
CI runs the test suite on Linux, macOS and Windows; [the
roadmap](docs/roadmap.md), "Platform", says what runs where and what has
not been run. It depends on PSCat 0.8.0 from crates.io (which carries the host API,
[PSCatLabs/pscat#1410](https://github.com/PSCatLabs/pscat/pull/1410)), is
published there as `psanim` and `psanim-cli` by the release pipeline once
the owner turns that on, and has the limits listed in [the roadmap](docs/roadmap.md).

## License

MIT OR Apache-2.0, as PSCat's code is. The gallery pieces are original
work in this repository under the same terms.

<!-- sdlcify:managed:start -->
## Development process

This repo's lifecycle (issue → branch from `main` → PR →
review → merge → cleanup), who may merge, and the release process are in
`SDLC.md` (the authoritative source). Day-to-day issue work uses
the `work-issue` skill.
<!-- sdlcify:managed:end -->
