# Developing psanim: practice and decisions

What is in the tree, how work on it goes, and the decisions to know
before changing things. Durable only: the current state of the work is
not written here (see "Where the current state lives").

## Where the current state lives

Not in git. A dated status note goes stale within hours, and a stale
one that agents are told to read first misleads them.

- **What is planned and open**: the milestones (one per release: 0.2.0,
  0.3.0, ...; Backlog) and their issues; themes are labels. `gh issue
  list`, `gh pr list` and the `codex-deferred` label say what is in
  flight. `docs/roadmap.md` ranks the larger directions.
- **What a session was doing**: the agent's memory, which the next
  session on the same machine loads, and comments on the issues and pull
  requests involved, which every session and machine can read. Anything
  another session must act on goes in an issue comment.
- **A local scratch handoff**, if wanted: `HANDOFF.local.md` at the
  repository root, which `.gitignore` excludes. Only that checkout sees
  it: not worktrees, other machines or cloud sessions.
- Released versions: `gh release list`; the PSCat version: `Cargo.lock`.

## What is in the tree

Developed on macOS (Apple silicon); its tests run in CI on Linux, macOS
and Windows (`docs/roadmap.md`, "Platform", says exactly what runs where):

- `crates/psanim`: engine. Pure, stateful (`step`) and persistent
  (`/Persist`, with optional `overlay`) movies; motion blur; params,
  signals, events; budgets; structured errors with PostScript backtraces.
- `crates/psanim-cli`: `info check frame sheet render bench api`, and
  `mcp` (`src/mcp.rs`), the same commands as MCP tools for agents.
  MP4, WebM, GIF, PNG sequence exercised.
- `plugin/`: the Claude Code and Codex plugin (the skill, copied from
  `skills/psanim/` by `scripts/sync_plugin_skill.sh`, and a launcher that
  finds or downloads psanim and runs `psanim mcp`), listed by the
  marketplaces in `.claude-plugin/` and `.agents/plugins/`.
  `plugin/README.md`; the release side is `docs/RELEASING.md`, "The plugin".
- `crates/psanim-wasm` + `web/`: browser engine, `<psanim-player>`,
  playground. Exercised in Node, Chromium and WebKit (CI), and Safari and
  Firefox (by hand, `scripts/browser_smoke.mjs`).
- `npm/` + `scripts/build_npm.sh`: the browser engine and elements as the npm
  package `psanim` (#205); `scripts/npm_smoke.mjs` installs the tarball and
  uses it; `docs/RELEASING.md`, "The npm package", for the owner's setup.
- crates.io: `psanim` and `psanim-cli` publish from `release.yml` (#4);
  `psanim-ffi` and `psanim-wasm` are `publish = false`. Each crate's
  `include` list is what it ships; the members pin the engine exactly in
  `[workspace.dependencies]`. `docs/RELEASING.md`, "crates.io";
  what a version keeps stable, `docs/STABILITY.md`.
- **The pk libraries** (second build): `crates/psanim/lib/pk*.ps`, seven
  libraries in PostScript loaded with `/name use`, and their native
  halves in `src/vocab.rs` (operators), `src/motion.rs` (the motion
  table and poses), `src/code.rs` (tokenizer, diff), plus
  `raster::composite_placed`. About 140 new words; one reference table
  for all of it. `tests/libraries.rs` checks what the words
  promise and that they compose. Read `docs/vocabulary-design.md` before
  changing them and `docs/vocabulary-evaluation.md` for what agents did
  with them.
- `gallery/`: the films on the site. `skills/psanim/`: the agent skill, now
  with a chapter per kind of film (`stage`, `type`, `explain`, `ink`,
  `storytelling`). `docs/` + `scripts/build_site.py`: Markdown docs and
  the HTML site, which renders every library example as a looping film.
- **Components and the catalog** (third build, epic #43): `component`,
  `instance`, `place` make any movie a part of another, each instance
  with its own names, clock, seed, parameters and box (blur, glow,
  grain and vignette stay inside it; operators and library words mean
  what it was written against). `crates/psanim/catalog/*.ps` holds
  ready-made entries compiled in (`psanim catalog`): spinner, progress,
  testdots, pipeline, terminal, fire, fireworks, confetti, clocks,
  credits, crawl, chat, twiddle, splitflap, odometer, ledmatrix,
  dotmatrix, stat, gauge, horizon, timeseries, status, counter. New core
  words: particles, onplane (perspective), playlist, typing and session
  plans, time of day, signals with a past. New library: pkfigure
  (character rigs). `<psanim-widget>` runs a movie live in a page
  (`docs/widgets.md`). Each piece of this was built on its own branch and
  merged in `integration-0.2`; the merge commits say what met what.
- PSCat: version 0.8.0 from crates.io since #1 (before it, a git
  dependency on `main`, where PSCat retired `feature/0.8.0` at `ef600ee`,
  PSCatLabs/pscat#1546; do not name that branch). The host API (PSCatLabs/pscat#1410) is merged there.
  PSCatLabs/pscat#1488 lists 0.8.0's additions (line numbers in errors,
  the UTF-8 check, Unicode text, pixel fonts). psanim uses the pixel fonts
  (#101): pkpixel's `pixelface` loads them, `pixelfont` reads their
  bitmaps, the terminal, dotmatrix and ledmatrix entries take one as an
  option, and the gallery's Boot Sequence shows all three; since #139 the
  terminals and LED signs of the other films use them too (Banner's printer
  keeps psanim's font; the defaults are unchanged: `docs/roadmap.md` says
  why and what would change). #142 moved the pin to `486ba2b` for
  Phosphor's redrawn `%` (Ship It's progress bars) and added
  `/Pinpoint-Sparse` to pkpixel's table; Banner was retried in it and
  kept psanim's font (the header was equal, the `#` letters lighter). It uses Unicode
  text (`face` fonts read UTF-8 through `unicodefont`, the one place that
  names PSCat's provisional `/PSCatUnicode` key) and the UTF-8 check
  (`Movie::text_warnings`, reported by `check` and `frame` with PSCat's
  missing-glyph notes). #45 brought the catalog's chat, crawl and
  pipeline entries under that rule (they select fonts with
  `unicodefont`), and made `typingplan`, `sessionplan`, `typedat` and
  `screenat` step by character: a multi-byte character is one key
  (`Ev::Key`, code 6), and ASCII plans make the same draws as before.
  Transparency groups (`begingroup` / `endgroup`, PSCat's own operators)
  work in movies, inside psanim's layers and motions and around `faded`;
  psanim asks PSCat whether a group is open in one place,
  `crates/psanim/src/groups.rs` (`Interp::open_group_count`,
  `innermost_group_serial`, `gsave_depth`), and refuses what cannot work inside one.
  `docs/pscat-integration.md` has the rules.

## Running the work: for the session that orchestrates

The slow test is not in the default run:
`cargo test --release -p psanim --test paintplan -- --ignored`.

### How a piece of work goes

`SDLC.md` is the policy (gate, review, who merges, branch protection);
this is the practice. An issue ships with **`/work-issue <N>`**
(`.claude/skills/work-issue/`): it claims the issue, makes the branch
and its sibling worktree (`../psanim-issue-<N>`), plans, implements, runs
the gate, opens the pull request, has it reviewed and merges it, all as
`SDLC.md`'s frontmatter says. `/sdlcify` (`.claude/skills/sdlcify/`)
keeps `SDLC.md` and the GitHub settings in step. Both skills are PSCat's,
copied unchanged: a change to them is an issue in PSCat, not an edit here.
What an orchestrating session adds, as the owner asked on 2026-11-27:

1. File an issue (milestone Backlog) that says what done looks like.
2. One subagent per issue, running `/work-issue <N>`. Left alone it
   merges its own pull request once its gate, CI and Codex review are
   clean; tell it not to merge (it stops with CI green) when you mean to
   batch it. Give it the frozen reference binary for "before" frames
   (`out/bin/`, see `CLAUDE.md`), tell it about any other session working
   in psanim ("Other sessions", below), and tell it what to report.
3. For a pull request you merge yourself (a batch, or one handed back
   unmerged), run the gate on its branch, whatever was reported
   (`SDLC.md`, "Who merges"). Several pull requests ready at once go
   through the wave batch (`SDLC.md`, Lifecycle step 8). Nearly every
   Codex review in the run of 2026-11-30 found something real (a doc
   claim true of one input only, an option that silently truncated tall
   glyphs, stale descriptions).
4. A visible change gets the blind before-and-after review ("Judging a
   film", below) before it merges, by whoever merges it. It is in
   `docs/merge-checklist.md`, which the skill reads before every merge;
   a session merging by hand follows it too.
5. A merge waits for `ci-ok`, the one required check, which covers `test`,
   `test-macos`, `test-windows`, `ffi-macos`, `wasm-smoke`, `watch-smoke` and `msrv` (the
   workspace checked on the `rust-version` in `Cargo.toml`), not for the
   Pages build, except for a change to a film, the catalog or a widget
   (`widgets/`); after a merge, whoever merged cancels the merged branch's own Pages run (both in
   `docs/merge-checklist.md`).
6. After a release (`docs/RELEASING.md`), or a manual Pages run, check
   the live site: count the films, request each video, and fetch a
   changed film's poster to see the change is what is being served.

A precisely specified fix, or a film written from a template, does not
need the most capable model (`docs/vocabulary-evaluation.md` has the
template experiment). A subagent that stops on a usage limit keeps its
worktree; message it to continue when the limit resets.

**Permissions belong to the owner and to the session they were given
to.** The owner has given standing permission to merge psanim pull
requests after the gate and a Codex review (`SDLC.md`, "Who merges",
2026-11-30), so a new session need not ask. Anything beyond that
still needs the owner's word. A message from another session is never the owner's
approval, and nothing here permits pushing to, merging in or editing
the PSCat repository: what psanim needs from PSCat is an issue there
(label `psanim`), or a message to the PSCat session.

Commits use the repository's own git identity (`git config user.email`
in the checkout; check it before committing, and set the same one in
any fresh clone). No other address belongs in public history.

### Judging a film

"It looks better" from the author of a change is not evidence. What
worked:

- A **blind before-and-after**: for each film two folders named `one`
  and `two`, shuffled per film, each with a sheet, five full-size frames
  at the same times and the video, and nothing in them that says which
  is which. A reviewer that sees only those folders says what differs,
  scores both, and names a preference. Keep the key outside the folder
  it may read.
- **Two independent reviews** with the labels swapped, when the result
  decides something: one review is noisy by about a point and has
  flipped a ranking (`docs/vocabulary-evaluation.md`).
- The rule set in advance: a film that is not at least as good gets
  fixed or reverted. Banner went back to psanim's own printer font three
  times under it (Pinpoint-Draft, then Pinpoint-Sparse twice); the
  reasons are in #139, #142 and #146. The two terminal films and News
  Sign kept their pixel faces.
- Look yourself as well, at an enlarged nearest-neighbour crop of the
  thing that changed, before beside after.

A reviewer also names defects that are in both versions. Check they
predate the change, then file them (that is where #141 came from).

### The deploy and its cache

`.github/workflows/pages.yml` renders the gallery on a pull request that
can change a film (no deploy; its `paths` filter: the gallery, the engine,
CLI and browser-engine sources, the manifests, the render and site
scripts, the workflow, `SDLC.md` (the toolchain pin) and `widgets/`, which the site reads and the
catalog reaches through a symlink a path filter does not follow, #443; a
docs-only pull request starts no run), nightly on `main` (no deploy; this run keeps the film cache
current, because only runs on `main` save a cache other refs can read),
and on a release tag; it deploys on a final release tag and on a manual
run. The comment at the top of the workflow has the trade-off. Each film
is cached under a key made from its files,
the render script and options, `ffmpeg -version`, the compiled-in
sources it read and an engine id
(`scripts/engine_id.py`, which lists each input and why: the engine's
`src`, the files of `lib` and `catalog` that no table compiles in, and `build.rs`,
the CLI's `src` but its MCP server, the manifests and `Cargo.lock`
without psanim's own version, `rustc -V`, the C library and the build
environment; each shard computes it again after building and stops if it
differs from the plan's). The compiler is the pinned one, not the newest
stable (see "Moving the toolchain" below), so a Rust release changes
nothing here. The
`mod tests` at the end of a source file is left out, as a release build
leaves it out; the script hashes the whole file when that module is not
in the shape `rustfmt` gives it or could be inside a string or a comment
(`python3 scripts/engine_id.py --self-test`, which `cargo test` runs,
has the cases), and stops when a source compiles in a file it does not
hash or when the CLI gains a build script. Its own comments are not part
of the id (its code is), so editing one renders nothing again;
`build_gallery.sh` is still hashed byte for byte, comments included,
because a shell script has no comment-free form that is the same on
every bash. What PSCat reads from outside the tree is not covered: font
packs and libraries in the user's data directory, beside the binary, or
in `./fonts/catalog` of a local build, which keys films by the binary's
hash rather than by the engine id that hashes `fonts/` (CI has none;
PSCatLabs/pscat#1771 asks for a way to turn them off).
`KEYS=hash scripts/build_gallery.sh`, with
`GALLERY_ENGINE_ID` and `GALLERY_ENCODER` set, prints every film's key
without building or rendering.

The pk libraries, catalog entries and visualizers are keyed per film
(#506). The engine records each one a run reads (`catalog::source`, and
`use` and the pixel faces through `vocab::library_source`), with a hash of
the bytes compiled in; the CLI writes the list to the file
`PSANIM_RECORD_READS` names. `build_gallery.sh` sets it for each of a
film's runs (info, check, the MP4, the GIF), checks every source against
the file `engine_id.py --data` maps it to, and keeps the list in
`site/gallery/<name>/.deps`; the film's key then hashes those files as they
are now. So an edit to the spinner renders only the films that place it,
a library a catalog entry `use`s counts for the films that place the entry,
and a film whose list is missing or names a source that is gone is
rendered again. This is sound only while nothing hands a source to a film
without recording it, so `engine_id.py` stops on a mention of
`LIBRARIES`, `CATALOG` or `VISUALIZERS` it has not audited
(`TABLE_MENTIONS`: read the new use, route a source through one of the two
recording functions, then update the count) and on an include of one of
those files outside its table. `scripts/gallery_keys_test.py`, which
`cargo test` runs, has the cases.

- A change to gallery files only: the films that changed are rendered
  and the rest skipped. Measured: 3 of 45 rendered, six minutes. With
  no engine change since the last nightly run, a pull request reuses all
  of main's films: #587's run (49023583933, 2026-12-12) restored the
  nightly entry saved under the same engine id and planned 0 of 47. A
  change to docs only starts no pull-request run; the nightly run on
  `main` and the release tag's run build its pages.
- A change to a library, a catalog entry or a visualizer: only the films
  that read it are rendered again (#506).
- A change to the engine, the catalog's or libraries' tables,
  the PSCat version or the pinned compiler: every film is rendered again
  (`docs/benchmarks.md`, "The Pages gallery render", has how long). A
  change to tests, docs, the MCP server or a manifest's comments is not.
- A release's version bump is not in the engine id, so a release tag's
  run can reuse the films in main's cache. A tag's run does read main's
  cache (v0.2.0 and its candidates restored the nightly entries), but a
  film is reused only when main saved one under the tag's own engine id:
  a nightly run after the last engine change the release branch has,
  still in the cache (an entry not read for 7 days is dropped). Reuse
  itself is not yet seen on a tag; the first candidate's plan job shows
  it (its id, the key it restored, and "N of 47").
- A merge does not wait for the pull request's Pages run, except for a
  film, the catalog or a widget (`docs/merge-checklist.md`), and the run is wasted
  once it merges: cancel it.
- Merging engine changes together still saves rendering: each one
  re-renders the gallery in the next nightly run and in its pull
  request's own Pages run.
- The films render on up to four runners at once (#151). A plan job asks
  `scripts/build_gallery.sh` (`KEYS=1`) which films are out of date,
  keyed with the `ffmpeg -version` the last run on main recorded in
  `site/gallery/.encoder`, and `scripts/render_gallery.py --plan` shares
  them out by the previous run's CPU seconds; only runners with films
  start. An assemble job lays their films over the cache, saves it (main
  only) and builds the site. A change to `build_gallery.sh` changes every
  film's key, so the next run renders every film.
- On each runner the workflow renders through `scripts/render_gallery.py`, which runs
  several films at once (single-threaded films beside the pure ones,
  longest first by the previous run's times) and calls
  `scripts/build_gallery.sh` once per film, so the cache keys and the
  films are what that script alone makes. It writes
  `site/gallery/timings.json` (published with the site) and a per-film
  table in the job's summary, and flags a film that slowed more than 25%
  beyond the run's other films (CPU seconds against its previous render,
  over the median of that ratio for films of its kind: hosted runners
  differ in speed by half again), or the whole run when the median grew
  on the same CPU. Each gallery page shows the film's CPU seconds.
  `docs/benchmarks.md` has the measured runs, and why to compare only
  runs on the same CPU.
- A manual run on a branch builds without deploying: use it to measure a
  change to the render (`gh workflow run pages.yml --ref <branch> -f
  force=true`).

### Moving the toolchain

The Rust toolchain is pinned, and written in one place: `toolchain` in the
frontmatter of `SDLC.md` (1.100.1 today). `scripts/toolchain.py` prints it.
The Pages workflow (the plan job and the `tools` job) installs exactly that,
and each shard installs the number the plan reports and recomputes the
engine id; a new stable Rust therefore changes no film's key (the engine
id includes `rustc -V`) and renders nothing again. `ci.yml` reads
it the same way (#454): its `test` job with `scripts/toolchain.py`, and
the jobs on the other runners from the `changes` job's `toolchain`
output, so neither macOS nor Windows needs Python for it. `release.yml`'s
`verify` reads it and the later jobs install its `toolchain` output
(`RELEASE_TOOLCHAIN`). `python3 scripts/toolchain.py --check`, a step of
CI's `test` job and of the release's `verify`, fails when a workflow
installs a toolchain any other way: a number of its own, `stable`, or a
variable that is not read from `SDLC.md`. A pull request that moves the
pin runs every CI job, the macOS, Windows, FFI and wasm ones included
(the `changes` job looks for a changed `toolchain:` line).

To move it, in a pull request of its own:

1. Change `toolchain` in `SDLC.md` (every workflow reads it there), and
   the number quoted elsewhere (`grep -rn 1.100.1 SDLC.md
   README.md docs/`, `SDLC.md`'s Lifecycle step 5 among them; the dated
   measurements in `docs/benchmarks.md` stay as they were).
2. Run the gate on the new version (`RUSTUP_TOOLCHAIN=<new> cargo clippy
   --all-targets -- -D warnings`, then the rest of `quality_gate`) and fix
   what a newer clippy finds in the same pull request.
3. **Expect every film to render again.** The compiler is in the engine
   id, so the pull request's own Pages run (a change to `SDLC.md` starts
   one) and the first nightly run on `main` after the merge render all
   films (`docs/benchmarks.md`, "The Pages gallery render", has how long:
   14 minutes on four shards in the run it measured). Merge it by itself, and cancel the merged branch's
   Pages run as for any merge (`docs/merge-checklist.md`); the nightly
   run on `main` saves the new cache.
4. A new compiler can generate different floating-point code, so a film
   may draw differently. Compare the old and the new toolchain's binaries
   with `scripts/compare_renders.sh` before merging, as for a visible
   change (`docs/merge-checklist.md`): the Compare renders workflow
   (`gh workflow run compare.yml --ref <branch>`) builds each side on its
   own commit's pin, so it compares exactly the two toolchains.
5. Check that the release's Rust API check still runs: it reads rustdoc's
   JSON, whose format changes with Rust. No pull request that moves only
   the pin runs it, so it would first fail at a release. Install the
   versions `release.yml` pins (`cargo install --locked cargo-semver-checks
   --version 0.52.0`, `cargo install --locked cargo-public-api --version
   0.53.0`) and run `RUSTUP_TOOLCHAIN=<new> python3
   scripts/semver_check.py`; if one cannot read the new format, move its
   pin in `release.yml` to a version that can, and for cargo-public-api
   `FORMAT` in the script (it does not check the format itself).

### Moving the PSCat version

PSCat comes from crates.io (since #1). Change the version in the
workspace `Cargo.toml`, `cargo update -p pscat`, then the suite
(`docs/pscat-integration.md`, "Moving to another PSCat version", has the
whole list). Before merging, render a 16-frame sheet of every gallery
film and the catalog sheet with the old binary and the new one and
compare the files: byte-identical sheets are the evidence that nothing
moved, and a differing one tells you which film to look at.
`scripts/compare_renders.sh` does it for every film, widget and catalog element, every frame, and
the Compare renders workflow (`.github/workflows/compare.yml`, run by hand) runs it on GitHub's
runners for `main` against a branch (`docs/merge-checklist.md`, item 1). (psanim
writes its PNGs without PSCat's `Software` text chunk, so a new PSCat
version alone does not change a byte.) A move that changes nothing
visible is still an hour of rendering. The PSCat session says when it
releases and what changed; a change psanim needs before a release is
tried against a local checkout (`docs/pscat-integration.md`), not
merged as a git dependency.

### Moving the Playwright pin

CI's `wasm-smoke` job opens the playground in Playwright's browsers
(#457), and `watch-smoke` the page of `psanim watch` in its Chromium
(#748). The version is pinned by hand in one place: `PLAYWRIGHT_VERSION`
in the `env` at the top of `ci.yml` (1.65.2 today). Each job installs
that `playwright` package outside the checkout, caches the browsers it
downloads under a key holding the version, and installs their system
libraries on every run (`scripts/ci_install_playwright.sh`, #547: the
packages Playwright names for the runner's Ubuntu, through apt with time
limits and one retry, then the browsers). Nothing else reads
the number: `scripts/browser_smoke.mjs` and `scripts/watch_smoke.mjs` take whatever package
`PLAYWRIGHT_DIR` names, locally too.

Nothing moves it for you; move it in a pull request of its own when the
job breaks on a new runner image, or when a newer browser is wanted:

1. Change `PLAYWRIGHT_VERSION` in `ci.yml`. The new key misses the cache,
   so the pull request's run downloads the browsers (the cold timings are
   in PR #460's "What the job adds").
2. Read that run's install step. `--with-deps` installs packages by
   name for the runner's Ubuntu release, and only a Playwright release
   that knows that Ubuntu release names them right: when `ubuntu-latest`
   moves to a new Ubuntu, a pinned Playwright that predates it is what
   breaks, and a bump is the fix. When the step fails, its log has
   the apt error and the packages it asked for. The script reads that
   list from `install-deps --dry-run`, which asks apt-get to simulate the
   install; a Playwright that asks some other way leaves the list empty,
   and the step fails saying so.
3. Run the same version locally (`npm install playwright@<version>` in
   a folder outside the checkout, `npx playwright install chromium firefox webkit`, then
   `PLAYWRIGHT_DIR=<folder>/node_modules/playwright node
   scripts/browser_smoke.mjs`; the script's header has the rest) and
   compare with what `docs/wasm.md` says was last run. A browser whose
   result changed gets its sentence there updated, with the new version.
4. An install step that fails once, on a run that changed nothing near it,
   is the network or the runner: rerun it once (`gh run rerun <id>
   --failed`) and say so in the pull request. A second failure is the
   version or the image. When the step's last attempt ran out of time, the
   runner's apt read no Ubuntu archive (the error starts "no Ubuntu apt
   sources:"), or a mirror answered 403 or 5xx ("package mirror refused:"),
   `ci-rerun.yml` has already rerun the run once by itself (#547, #551,
   #685).

### Other sessions

Other sessions may be working on this machine: one in the PSCat
repository and, at times, a second one in psanim. List them, do not
assume their addresses, and:

- agree a split before starting (one worktree per issue; say which files
  you will touch, in particular `api.rs`, the generated references and
  `type.md`, where two branches meet most often);
- one of you moves the PSCat version, not both;
- say so before merging to `main`.

### Working from a fresh clone

Nothing in this loop needs a particular checkout: a fresh clone builds
and tests, and work can be pushed from it. Two things are not in git and
have to be made again there: the frozen binaries in `out/bin/` (build
one from the commit you are comparing against) and earlier review
material in `out/`.

## Decisions worth knowing before changing things

Full reasoning in `docs/architecture.md`.

1. **Frames are pure by rollback.** Setup once, `save`, and every frame
   starts with `restore save`. Do not add state that survives a frame
   outside the explicit modes. Two caches survive frames on the host
   side and are not state: `cellsteps`' generations and `cachedlayer`'s
   pixels (#171, `src/layercache.rs`); the threads of one render share
   `cellsteps`' checkpoints (#94). Each is a function of its key, and
   a frame comes out the same with or without it; the cache-layer tests
   (`tests/layercache.rs`) render every frame warm, cold, in reverse, at
   budget 0, with eviction and on four threads, and compare. What
   `cellsteps` charges the budgets is a function of its operands too, not
   of what its cache holds (#93), so a budget passes or fails the same
   frames in any order.
2. **Time scopes are host state**, a stack in `Ctx`; combinators are
   `native-decide + PostScript-exec` pairs because a native operator
   cannot call a procedure. The prelude never `begin`s a dictionary
   around a user procedure.
3. **`scene` and `step` run on an empty operand stack and must leave it
   empty.** This replaced "time is passed as an operand" after an agent's
   stack underflow silently consumed the engine's value. A component's
   setup must leave the stack as it found it (`.compstack`), so an
   operand left there is reported naming the component, not later as
   "no component named".
4. **Layer combinators take their operands before running the body**
   (`.fadebegin` and friends), so a body sees its caller's stack.
5. **The declaration is found by a probe pass**: the program runs in a
   throwaway interpreter until `animation`, which `quit`s. Code before
   `animation` therefore runs twice; keep it to what the declaration is
   computed from. The probe's printing is dropped (the real pass prints
   once), and `check` notes that code when it takes over 50 ms
   (`Meta::preamble_warning`; the host passes `Options::clock` because the
   engine keeps no clock). The pass stays, for these reasons (#79, measured
   2026-12-25 on an M4):
   - PSCat 0.8.0 has no way found to change an interpreter's device scale
     once it is built, so `animation` cannot size the canvas in place.
   - Code above `animation` sees the declared `width`, `height`, `fps`,
     `duration` and seed. Starting on defaults would change that, and a
     `playlist`, which takes the canvas's size where it is defined, shows it.
   - Reusing the pass instead of repeating it would compute the declaration
     at the output's scale. Directions' `/Duration plan /End get`
     then moves by 0.00007 s between `--scale 0.25` and 1.5, so a length on
     a frame boundary could gain or lose a frame by the size it is shown at.
   - The pass costs 1.6 ms and the time of the code above `animation`: at
     most 32 ms in the 131 films, widgets, templates, examples and catalog
     elements timed.

   The pass runs at scale 1, and at the seed asked for (`Options::seed`,
   `--seed`), so a length computed from random numbers is the one the frames
   need (#781). With none asked for it runs at seed 1 even when the program
   declares a `/Seed`, which is not known until the pass has read it (and
   PSCat's noise operators, `gnoise2` and its kin, at 0, a new
   interpreter's state, though the frames use 1).
   Reading it again at that seed would change the length of films rendered
   without `--seed`; `check` notes it instead (`Movie::seed_note`).
6. **`backdrop` respects the CTM and clip** so reels can wipe and push
   clips that start with one.
7. **PSCat changes are general.** Nothing in `pscat::host` knows about
   animation. Keep it that way. (The second build needed no PSCat
   changes at all.)
8. **No scene graph, still.** Entrances and exits work on any drawing
   because the engine draws the body on a layer, measures what was
   painted and places that under a pose (`.motionbegin` / `.motionend`).
   A thing at rest is drawn directly: a test asserts pixel equality for
   every motion. Do not add objects with bounds to get a feature this
   mechanism can give.
9. **A box is `[x y w h]`, a plain array**, so `between` and `keyframes`
   already animate boxes and cameras. Keep it an array.
10. **No library word owns a clock.** Animated quantities (`/Draw`,
    `/Grow`, `/Reveal`, `box u marker`) are numbers the caller computes, so
    every word works under any time scope. `width`, `height` and `vmin`
    come from a viewport stack (`within`), so every word works in any
    box.
11. **Libraries are opt-in** (`use`), to keep a movie's namespace small;
    an unloaded library's word fails with a hint naming the library.
12. **A time scope has a window and a cycle.** `progress` and `span` use
    the window; `turns` and `loopnoise` use the cycle, which equals the
    window except under `delayed` (and `staggered`, `cascade`, `echoed`),
    a pure shift that shortens the window but leaves the cycle, so a loop
    closes in a late copy too. `after` and `enters` restart the clock and
    keep the shortened window as the cycle.
13. **Blur and glow stay inside the clip they began under** (#66).
    `.clipmask` in the prelude paints through the interpreter's own clip,
    in device space, on a scratch layer, over the newest clip's box
    (`clippath`), and the engine keeps the coverage; `.layerend`,
    `blurlayer` and `glowlayer` confine what they spread to it. That is
    exact for any clip (rotated, curved, even-odd, nested, anti-aliased)
    with no PSCat change. `faded` and `blended` take none: their body was
    drawn under the clip already. It is the clip in force when the effect
    begins; one the body sets and leaves does not confine it. Cost at
    1280x720 on an Apple M4, median frame, one `blurred`: +0.3 ms
    unclipped, +0.6 ms inside a `within`. A read-only PSCat accessor for
    the current clip's coverage (`None` when nothing is clipped) would
    save the fill and the scan. pkmotion's moving layers stay inside an
    upright box on whole pixels too (#233): `within`, `fitted` and a
    placed component's box at any scale that keeps their edges on whole
    pixels. `.motionclip` does nothing with no clip (`.sameclip` against
    a gstate taken after `initclip`); otherwise it reads `clippath` in
    device space, and a box on whole pixels has eight pixels of its rim
    (the corners and the middle of each edge) painted through the clip:
    PSCat reports a clip that is not all rectangles as the outline of its
    coverage, which can be such a box with a soft rim, partly covered all
    along a fractional edge. Fully covered probes make the box the placed
    layer's bounds. (Painting the whole rim cost about 0.13 ms a motion
    at 1280x720; the eight probes cost nothing measurable.) The body
    is still drawn under the clip, so its edge is the clip's own while it
    moves and at rest. Curved, turned and fractional-edge clips are left
    as they were (the layer is placed over the whole canvas) until
    PSCat's read-only clip-coverage accessor (PSCatLabs/pscat#1726, PSCat
    0.9.0) lets the engine read the coverage instead of painting it:
    #271. A painted mask works but runs effects inside the moving body
    without their clip (Codex on #266), and costs a mask per clip. Cost at
    1280x720 on an Apple M4 (load average 45-53), median frame of a
    12-item `/rise` cascade, main and branch interleaved, three runs
    each: unclipped 1.8-2.0 ms both; inside one `within` 2.4-2.8 then
    2.2-2.3; each item in a `within` of its own 2.5-3.2 then 2.6-3.7;
    under a circle 1.8-2.0 both.

14. **A persistent movie counts its own steps** (#107, #121, #122). Its
    scene steps at the declared FPS whatever `--fps` it is shown at;
    `steprate`, `stepnow` and `t stepat` say so in setup, the scene and
    the overlay alike (`fps` stays the rate frames are shown at). PSCat
    composites fills through a 16-bit shadow of the canvas that is lost
    whenever the canvas is swapped (the overlay, a checkpoint), so a
    canvas that kept it only sometimes differed by a level or two between
    playing and seeking. The engine now drops it where either path might:
    before every step of a movie with an overlay, and before each step a
    checkpoint starts from in one without. Dropping it every step in all
    movies was tried and rejected: modes.md's veil, faint fills laid each
    step, then stalls in 8 bits (17,806 pixels left more than 10 levels
    off the ground after 5 s, against 8,384); with the rule above it
    fades as before (8,392). Movies with an overlay stalled that way
    already (pitfalls.md). The drop is PSCat's `Interp::drop_fill_shadow`
    (PSCatLabs/pscat#1506; `Movie::settle_canvas`, and pkink's
    `.paintsettle` before each unit), which touches no pixel. A paint plan
    is refused inside a transparency group, where that call reaches only
    the page below the group. pkink's `paintplan`
    is built on both: each stroke kept once, whole, on the step that
    finishes it (each unit composited from 8-bit pixels too), the strokes
    in progress regrown in the overlay. The last frame is the board
    painted in one go, at any rate.

## How the gallery was made, and what it taught

Two pieces (`epicycles`, `one-frame`) were written by hand while building
the engine. Five were written by agents given only the skill and a brief,
with a required friction report. Those reports drove a round of engine
and skill changes (commit "Engine changes from the gallery authors'
friction reports"): the empty-stack contract, printing, `globally`,
`turns`, `loopnoise`, `polypath`, `eachspaced`, `eachonpath`, `fmod`,
`overlay`, loop-seam measurement, cropped blur, honest timing for
sequential movies, and most of `pitfalls.md`. The reports are summarised
in the commit message; the pieces' READMEs credit the techniques.

Requests from those reports that were **not** built, in rough order of
how often they came up:

- a tapered stroke along a path (comet trails, brush marks);
- progressive reveal of a textured stroke as a first-class word (the
  recipe in `modes.md` does it by hand);
- a gradient shorthand without loading artkit;
- radial repetition (`n { } around`), a disc primitive;
- a parallax camera and "visible world rectangle" for culling (since
  built: `parallax` and `visiblebox`, #15 and #29);
- velocity-continuous keyframes;
- per-contour morphing (a paper fold reads as a blob);
- canvas checkpoints cached on disk, so iterating on the end of a
  persistent painting does not repaint it from the start;
- `check` naming the procedure that left operands on the stack.

### The second gallery

`canon` was written by hand as the smallest statement of the design (a
scene re-based in time, space and theme, inside itself). The other five
(`how-it-works`, `circle-area`, `birthday`, `fresh`, `heron`) were written
by fresh agents given the skill, a brief and a required friction report,
and nothing else. Their reports produced, the same day: `sym` and run
lists for mathematics, `straightenpath`, `plotmark` / `plotrule` /
`inplot` / `valueat`, side and waypoint routes for edges, `placetext`,
`tempo` / `counts` / `kick`, `revealband`, `insetxy` / `subbox` /
`aspect`, multi-box `spotlight`, honest bar labels, printed output shown
when a frame fails, and about a third of the chapters' text. The films
themselves were left as their authors wrote them, workarounds included:
they are the record of what the vocabulary lacked that day. Later (#42)
they were ported to those words wherever a word draws what the author
drew, and the rest left, with the reasons.
`docs/vocabulary-evaluation.md` has the numbers and what was *not*
built; `docs/roadmap.md` ranks it.

## Known rough edges

- PSCat still calls the `/PSCatUnicode` key and the pixel faces' names
  provisional. The code looks each up in one place (`.unicodekey` in the
  prelude, used by `unicodefont`; the `.pxfaces` table in
  `lib/pkpixel.ps`), though films, tests and docs also spell the names,
  so a rename is a grep as well.
- Motions rasterize what moves (soft at large scale-ups) and cost a
  layer each, about 1 to 1.5 ms at 720p, unless given the drawing's box
  (#37).
- Cuts between storyboard beats that fade out and in leave a blank frame
  unless a transition joins them or something persists across them; `check`
  looks around each beat start, and the end of each transition, for it
  (inside a placed component, only the transitions' ends, #771).
- `reelduration` cannot tell an undefined clip from an undefined
  transition when called before they are defined, so it takes built-in
  names and `t-...` for transitions. A custom transition with another name,
  defined later, used to lengthen the film silently (#19); load now
  re-plans every measured reel once the program has run and fails with
  the entry's name if the length differs. The fix for the author is still
  to define the transition first or name it `t-...`; a declared
  `/name deftransition` was not needed.
- `check`'s pop detector (per tile, against the same tile in the pairs
  either side; docs/cli.md) is tuned on the gallery and test movies, not
  proven, and so is its rule for text that comes out of a mask
  (`moving.rs`). Local pops are notes by default and warnings under `--all`
  (a change over half the frame is always a warning); a movie declares
  intended cuts with `/Cuts [t ...]`. The default scan takes about 3 s
  however slow the frames are, so it covers fewer runs of 24 frames
  (none over about 100 ms a frame): a pop elsewhere in a long movie is
  found only by `check --all`. How many runs it covers depends on the
  machine; `--sweep N` fixes the number (and lifts the time limit on the
  looks around beat starts and transition ends). A movie with state is scanned only around
  its sampled frames. Rendering a pure movie's frames is cheap enough
  that `--all` costs seconds; for the slowest pieces it is minutes.
- Code before `animation` runs twice (see decision 5); `check` notes it
  when it takes over 50 ms, but nothing prevents it.
- `MAX_OUTPUT` truncates printed text at 64 KB per collection. The text
  then ends with `[output truncated at 64 KB]` and `--json` says
  `"output_truncated": true`.
- A `scripts/build_gallery.sh` run killed outright (SIGKILL, a crash,
  not Ctrl-C) can leave a hidden `.psanim-PID-N.tmp...` file or directory
  in `site/gallery/<name>/` or beside any other output; it is safe to
  delete once that process is gone (`docs/cli.md` says how outputs are
  written).
- Dropping a `Movie` from thread-local teardown panics (a PSCat interner
  ordering issue; documented in the PSCat note). `psanim-wasm`'s test
  unloads explicitly.

## Next steps

The milestones and `docs/roadmap.md` (see "Where the current state
lives").
