# Handoff: where psanim stands

Written 2026-11-23 at the end of the first build; updated 2026-11-24 at
the end of the second, which added the expressive libraries, and
2026-11-25 at the end of the third (milestone 0.2: components, the
catalog, and the pieces built from them); 2026-11-30 at the end of a
long orchestration session (the section "Running the work" below, and the
state of `main` at `2c175f5`). For the next person or agent.

## State

Working and tested on macOS (Apple silicon):

- `crates/psanim`: engine. Pure, stateful (`step`) and persistent
  (`/Persist`, with optional `overlay`) movies; motion blur; params,
  signals, events; budgets; structured errors with PostScript backtraces.
- `crates/psanim-cli`: `info check frame sheet render bench api`.
  MP4, WebM, GIF, PNG sequence exercised.
- `crates/psanim-wasm` + `web/`: browser engine, `<psanim-player>`,
  playground. Exercised in Node and Chromium.
- **The pk libraries** (second build): `crates/psanim/lib/pk*.ps`, seven
  libraries in PostScript loaded with `/name use`, and their native
  halves in `src/vocab.rs` (operators), `src/motion.rs` (the motion
  table and poses), `src/code.rs` (tokenizer, diff), plus
  `raster::composite_placed`. About 140 new words; one reference table
  for all of it. `tests/libraries.rs` (31 tests) checks what the words
  promise and that they compose. Read `docs/vocabulary-design.md` before
  changing them and `docs/vocabulary-evaluation.md` for what agents did
  with them.
- `gallery/`: forty-five pieces. `skills/psanim/`: the agent skill, now
  with a chapter per kind of film (`stage`, `type`, `explain`, `ink`,
  `storytelling`). `docs/` + `scripts/build_site.py`: Markdown docs and
  the HTML site, which renders every library example as a looping film.
- **Components and the catalog** (third build, epic #43): `component`,
  `instance`, `place` make any movie a part of another, each instance
  with its own names, clock, seed, parameters and box (blur, glow,
  grain and vignette stay inside it; operators and library words mean
  what it was written against). `crates/psanim/catalog/*.ps` holds 26
  ready-made entries compiled in (`psanim catalog`): spinner, progress,
  testdots, pipeline, terminal, fire, fireworks, confetti, clocks,
  credits, crawl, chat, twiddle, splitflap, odometer, ledmatrix,
  dotmatrix, stat, gauge, horizon, timeseries, status, counter. New core
  words: particles, onplane (perspective), playlist, typing and session
  plans, time of day, signals with a past. New library: pkfigure
  (character rigs). `<psanim-widget>` runs a movie live in a page
  (`docs/widgets.md`). Each piece of this was built on its own branch and
  merged in `integration-0.2`; the merge commits say what met what.
- PSCat: a git dependency on `main` (PSCat retired `feature/0.8.0` into
  it at `ef600ee`, PSCatLabs/pscat#1546), pinned at `dbc1f1d` by
  `Cargo.lock` (#170). The host API (PSCatLabs/pscat#1410) is merged there.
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

## Handoff, 2026-12-02 (session "psanim-orch")

Read this first; it supersedes the older state lines below where they differ.

### State
- `main` is at `1ba17f5`. PSCat is pinned at `dbc1f1d` (`main`). CI runs on
  Rust **1.100.1** (`SDLC.md` `toolchain`); run the gate with
  `RUSTUP_TOOLCHAIN=1.100.1` (this machine's default is still 1.96.1).
- Process: PSCat's shared `sdlcify` and `work-issue` skills, copied from
  PSCat `1a87b40c` (#188). Ship an issue with `/work-issue <N>`.
  `docs/merge-checklist.md` holds the two merge-time rules.
- Milestones are releases: **0.2.0** (done, 27/27), **0.3.0** (26 open),
  **0.4.0** (25 open), Backlog. Themes are labels: `widgets`,
  `performance`, `platforms`, `audio`.
- Nothing is released yet: no tag, no GitHub Release, no crate, no npm.

### Today's plan: release 0.2.0
The owner chose to release on 2026-12-02: 0.3.0 if done (it isn't), else
`main` as **0.2.0**.
1. **Owner:** `docs/RELEASING.md` one-time setup steps 1–3 (the `release`
   environment with the owner as only reviewer; `v*` tags allowed on
   `github-pages`; `RELEASE_ENABLED=true`). Not done as of 10:18 PST. The
   `release-*` ruleset (step 4) is already applied (ruleset 28523006).
2. **Codex batch review of every `codex-deferred` PR** once Codex's usage
   limit resets (about 13:09 PST): #166, #168, #169, #172, #173, #174,
   #182, #183, #185, #188, and #206 when merged. Claude reviewers stood
   in for Codex (owner, 2026-12-01). Real findings become fix PRs.
3. Cut `release-0.2`; Codex's full pass over the release branch (whole
   tree for the first release); `scripts/release.sh 0.2.0-rc.1`; merge the
   release PR; push the tag; the owner approves the `release` environment.
   Then the final `v0.2.0`; the docs site deploys from that tag.

### In flight
- **PR #206 (#203): floating and resizable desktop widgets** in the macOS
  host. Reviewed (Claude), all findings fixed at `f1f236c`, CI green,
  **not merged: waiting for the owner's look on a real screen.** The
  owner's running binary is in `../psanim-issue-203` at the older
  `7a3b439`; the fixed build is in `../psanim-203-review`. The check:
  `hosts/macos/menubar/.build/release/psanim-menubar hosts/macos/examples/desktop.json --stats`
  (look, Cmd-drag to move, drag edges to resize, right-click menu, hide,
  relaunch keeps place). Merge it as `codex-deferred` once the owner is
  happy, then remove both worktrees.
- **#58 (widgets)** stays open only for the owner's look at the menu-bar
  host; the owner has run it and seen the items in the menu bar.

### Next (0.3.0), suggested order
#204 (widgets user guide, HTML; after #206), #207 (clocks' unlit segments
transparent), #187 (PSCat pin to a5b1fbad or later: about 1.31x on chalk,
hit regions, the Type 3 UTF-8 warning), #171 (stroke raster cache, up to
10x on chalk films), #181 and #186 (sleep and monitor follow-ups), #177
(agent visualizer), #205 (npm package), #1 and #4 (crates.io once PSCat
0.8.0 is published), #190 then #176 and #198 (audio contract, live audio).

### Audio
Epic **#189**, scoped by a Fable-model agent: 13 sub-issues #190–#202.
Nine owner decisions (D1–D9) are open in #189, each with a
recommendation; D1 (bands as a bank of scalar signals) gates #190.

### Other sessions
The PSCat session ("postscript-interpreter-…"; find it with ListAgents)
announces merges and answers questions. Its open items for psanim are in
PSCat's 0.8.0 milestone (label `psanim`). The owner may open a one-off
session in this folder to work on another project; it should not touch
the #206 worktrees.

## Running the work: for the session that orchestrates

Written 2026-11-30 by the session that ran issues #97 to #147, for the
one that takes over. Everything here was true of `main` at `2c175f5`.

### Where things stand

- `main` is clean, no pull request is open, and the site is deployed
  from it: https://pscatlabs.github.io/psanim/ (45 films in the gallery).
  From the release process on (`SDLC.md`, "Release lifecycle"), the site
  deploys from final release tags and manual runs, not from every merge; nothing
  has been released yet, so it stays as last deployed from `main` until
  the first release or a manual Pages run. The first release is 0.2.0
  (owner, 2026-12-01), cut when milestone 0.2 is done (its remaining
  items: #43 and #150; `docs/RELEASING.md`). #58 moved to the
  Widgets milestone (owner, 2026-12-01), which continues independently.
- 570 tests pass, 0 fail, 1 ignored (a slow one:
  `cargo test --release -p psanim --test paintplan -- --ignored`).
- PSCat is pinned at `dbc1f1d` on its `main` (#170: drykit growth and
  `/Tilt` parts, panic containment, the host clock; no gallery film
  changed; `docs/pscat-integration.md`). PSCat's `feature/0.8.0` no longer
  exists; do not name it.
- Milestone 0.2: its remaining item is #43 (the gallery epic);
  #76 (bounded layers, PR #174), #170 (the PSCat pin move) and #150 (CI
  toolchain, now 1.100.1) are done. #58
  (widgets on the desktop and in pages) moved to the Widgets milestone
  (owner, 2026-12-01), which continues independently; its #159 to #162
  are done, #78, #75 and #167 are open.
- 59 issues are open. #136, #141 and #145 were fixed on 2026-12-01
  (PRs #155, #153, #152). Their follow-ups: #156, #157, #158 and
  PSCatLabs/pscat#1556. Also open: #150 (move CI to current stable Rust)
  and #151 (a full gallery render takes about 55 minutes). The rest is in
  the tracker, milestone Backlog.
- With the owner, not blocking: upload `docs/img/social-preview.png` in
  the repository's settings; the one-time release setup in
  `docs/RELEASING.md` (the `release` environment, the Pages tag rule,
  `RELEASE_ENABLED`). The owner decided to guard against an interpreter
  panic (#159). PSCat still calls
  the `/PSCatUnicode` key and the pixel faces' names provisional. The
  code looks each up in one place (`.unicodekey` in the prelude, used by
  `unicodefont`; the `.pxfaces` table in `lib/pkpixel.ps`), though films,
  tests and docs also spell the names, so a rename is a grep as well.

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
5. After a merge, whoever merged cancels the merged branch's own Pages
   run (also in `docs/merge-checklist.md`).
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

`.github/workflows/pages.yml` renders the gallery on every pull request
(no deploy), nightly on `main` (no deploy; this run keeps the film cache
current, because only runs on `main` save a cache other refs can read),
and on a release tag; it deploys on a final release tag and on a manual
run. The comment at the top of the workflow has the trade-off. Each film
is cached under a key made from its files,
the render script and options, `ffmpeg -version` and an engine id (the
git hash of `Cargo.lock`, `Cargo.toml`, the engine's and the CLI's
`Cargo.toml`, `src`, `lib` and `catalog`).

- A change to gallery files or docs only: the films that changed are
  rendered and the rest skipped. Measured: 3 of 45 rendered, six minutes.
- A change to the engine, the libraries, the catalog or the PSCat pin:
  every film is rendered again, about an hour.
- A release changes the version in `Cargo.toml`, which is in the engine
  id, so a release tag renders every film again before it deploys.
- A run for a merged pull request's branch is wasted: cancel it.
- Merging engine changes together still saves rendering: each one
  re-renders the gallery in the next nightly run and in its pull
  request's own Pages run.

### Moving the PSCat pin

`cargo update pscat --precise <rev>`, then the suite. Before merging,
render a 16-frame sheet of every gallery film with the old binary and
the new one and compare the files: byte-identical sheets are the
evidence that nothing moved, and a differing one tells you which film to
look at. A pin move that changes nothing visible is still an hour of
rendering. The PSCat session says when its `main` moves and what
changed; there is no need to follow every revision.

### Other sessions

Other sessions may be working on this machine: one in the PSCat
repository and, at times, a second one in psanim. List them, do not
assume their addresses, and:

- agree a split before starting (one worktree per issue; say which files
  you will touch, in particular `api.rs`, the generated references and
  `type.md`, where two branches meet most often);
- one of you moves the pin, not both;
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
   outside the explicit modes.
2. **Time scopes are host state**, a stack in `Ctx`; combinators are
   `native-decide + PostScript-exec` pairs because a native operator
   cannot call a procedure. The prelude never `begin`s a dictionary
   around a user procedure.
3. **`scene` and `step` run on an empty operand stack and must leave it
   empty.** This replaced "time is passed as an operand" after an agent's
   stack underflow silently consumed the engine's value.
4. **Layer combinators take their operands before running the body**
   (`.fadebegin` and friends), so a body sees its caller's stack.
5. **The declaration is found by a probe pass**: the program runs in a
   throwaway interpreter until `animation`, which `quit`s. Code before
   `animation` therefore runs twice; keep it to definitions. The probe's
   printing is dropped (the real pass prints once), and `check` warns when
   that code prints or takes over 50 ms (`Meta::preamble_warning`; the
   host passes `Options::clock` because the engine keeps no clock). Not
   removed: letting `animation` size the canvas in place would also have
   to rebuild the interpreter's scale, seed and the `width` / `height`
   the preamble sees, which is a larger change than the warning.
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
    `/Grow`, `/Reveal`, `u marker`) are numbers the caller computes, so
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
    save the fill and the scan. pkmotion's moving layers still ignore the
    clip (a slide or /focus inside a `within` shows past its edge). The
    same mask fixes them, but a 12-item cascade then measured +3.9 ms a
    frame inside a `within` (+1.0 ms unclipped), so that is a follow-up.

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
- a parallax camera and "visible world rectangle" for culling;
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
they are the record of what the vocabulary lacked that day.
`docs/vocabulary-evaluation.md` has the numbers and what was *not*
built; `docs/roadmap.md` ranks it.

## Known rough edges

- Motions rasterize what moves (soft at large scale-ups) and cost a
  layer each, about 1 to 1.5 ms at 720p.
- Cuts between storyboard beats leave single blank frames unless
  something persists across them; only `check --all` sees them.
- The round-two films' hand-built helpers duplicate words added after
  them. Porting them is optional tidying, not a fix.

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
  proven. Local pops are notes by default and warnings under `--all`
  (a change over half the frame is always a warning); a movie declares
  intended cuts with `/Cuts [t ...]`. The default scan takes about 3 s
  however slow the frames are, so it covers fewer runs of 24 frames
  (none over about 100 ms a frame): a pop elsewhere in a long movie is
  found only by `check --all`. How many runs it covers depends on the
  machine; `--sweep N` fixes the number. A movie with state is scanned only around
  its sampled frames. Rendering a pure movie's frames is cheap enough
  that `--all` costs seconds; for the slowest pieces it is minutes.
- Code before `animation` still runs twice (see decision 5); `check`
  warns when it prints or takes over 50 ms, but nothing prevents it.
- `MAX_OUTPUT` truncates printed text at 64 KB per collection. The text
  then ends with `[output truncated at 64 KB]` and `--json` says
  `"output_truncated": true`.
- The browser player renders on the main thread and has no way to show
  `print` output.
- Dropping a `Movie` from thread-local teardown panics (a PSCat interner
  ordering issue; documented in the PSCat note). `psanim-wasm`'s test
  unloads explicitly.

## Next steps

`docs/roadmap.md`, in two lists. For the vocabulary: equations that
transform, soft reveal edges (the stroke scheduler is `paintplan`). For
the engine: depend on a released PSCat (the host API is merged in its
`main`, not yet released); a Worker-based
browser player; an MCP server over the CLI's JSON.
