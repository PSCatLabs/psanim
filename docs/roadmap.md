# Limitations and roadmap

What psanim does not do today, stated plainly, and what would come next.

## Known limitations

**Rendering**

- CPU only. Frames are rasterized by PSCat (tiny-skia) on the CPU;
  throughput comes from rendering frames on all cores. A full-canvas
  blur or glow costs about 10 to 30 ms at 1080p.
- 8 bits per channel, sRGB-encoded, composited in gamma space. Layer
  blends and motion-blur averaging are not linear-light, so very
  saturated additive glows can band or shift slightly.
- Layers are raster. `faded`, `blurred` and `glowing` work on pixels at
  output resolution, which is right for video and means there is no
  vector (SVG or PDF) export of a frame that uses them.
- MP4 and WebM are 4:2:0 through ffmpeg. Alpha video is `webm-alpha`,
  `prores4444` or `ffv1`, opaque ProRes `prores` (`docs/cli.md`, "Alpha,
  ProRes, APNG and WebP"). The only image sequence is PNG.
- The canvas is at most 8000 pixels a side (PSCat's limit).

**Model**

- A movie sees sound as signals only: a file's analysis or a live feed. `render --audio` muxes a
  soundtrack into MP4 and WebM (`docs/cli.md`, "A soundtrack"), and
  `<psanim-player audio>` plays one in the page, its clock driving the
  film (#197; `docs/wasm.md`, "A soundtrack"). `psanim analyze` turns a
  sound file into signals in the names and scales of the audio contract
  (`docs/audio.md`: a level, sixteen bands read with `signalbank`,
  onsets and beats as event tracks), and `--audio` reads that analysis. The
  tempo words follow the beats (`/audio.beat tempo`, #193). It finds no
  bars, and counts slow or very fast music at twice or half its tempo
  (`docs/audio.md`, "Beats"). `check --sync` measures the whole frame, so
  it reads an entrance that eases as early or late, and nothing compares the
  film's length with the song's. The live feeds, the macOS
  host's (#176) and a browser widget's (#198), are held to the contract's
  fixture; neither has been run with a real microphone yet.
- Stateful and persistent movies render on one thread, in order, and
  seeking back replays from a checkpoint.
- `trimpath` and friends flatten curves to polylines (about 1.5 pixels
  per chord), invisible at normal sizes, visible if the result is scaled
  up a great deal afterwards.
- `morphpath` pairs the contours of two shapes (`resampleeach`,
  `alignpath`) by role, position and size, and grows or shrinks the ones
  left over about their own centres; it does not split or merge a
  contour, so a hole that closes up as a letter changes is a hole
  shrinking away, not an outline pinching shut.
- An error inside a scene names each of the movie's procedures that was
  running, the element, and its line in the movie's source. A procedure
  made at run time (`array`, `copy`, an executable string) or belonging
  to a pk library has no line, and a procedure whose last element is the
  failing call is not listed (it has been left: a tail call).
- Strings are exempt from PostScript's `restore`, so a scene that writes
  into a string made in setup leaks that change to later frames.

**Platform**

- Developed on macOS (Apple silicon). CI (`.github/workflows/ci.yml`,
  #2) runs clippy and the whole test suite, `scripts/test.sh`
  (cargo-nextest, #528), on
  three platforms, each with ffmpeg and node; on macOS and Windows a
  step before the tests fails the job if ffmpeg, ffprobe, an encoder the
  renders use or node is missing (`scripts/ci_tools_check.sh`), so no
  test passes there by skipping. The three are Linux (`test`:
  ubuntu-26.04, x86_64, ffmpeg 8.0), macOS (`test-macos`:
  macos-26, arm64, ffmpeg 9.1 from Homebrew) and Windows (`test-windows`:
  Windows Server 2025, x86_64, the MSVC toolchain, ffmpeg 9.1 from
  gyan.dev). The format check and the C smoke test run on Linux; the C
  smoke test and the Swift host on macOS (`ffi-macos`); the C smoke test
  on Windows, built with MSVC (`scripts/ffi_smoke.ps1`, a step of
  `test-windows`, #393). Not run anywhere: Intel macOS, Linux or Windows
  on ARM. Images, versions and times are what the
  `-latest` runners had on 2026-12-08 (the jobs ask for the latest image
  and ffmpeg, not these): `test` 4 to 6 minutes, `test-macos` 5 to 7,
  `test-windows` 5 to 10 (the low end with a warm build cache).
- On Windows: CI checks the repository out with symlinks as links
  (`core.symlinks true`) and runs the tests there, then builds `psanim`
  from a checkout that has none (`core.symlinks false`: the catalog's
  `crates/psanim/catalog/visualizers` is a plain file then, and
  `build.rs` reads the visualizers from `widgets/visualizers/` instead;
  with neither it stops and says what to do) (#393). A path in a
  PostScript string is written with `/`, since `\` is an escape there.
  The plugin's launcher, `psanim-mcp.cmd` and `.ps1` (and the Git Bash
  entry, `psanim-mcp`), is tested on the runner. The MCP server's cancel
  and time limit put the child `psanim` in a Job Object that kills what it
  holds when closed, so the ffmpeg a render started dies with it, as the
  process group does on macOS and Linux; a call whose child the system
  will not put in a job fails before the child runs (#585); tests of the
  Job Object and of a cancelled and a timed-out render run there (#393). Not tested on
  Windows: the MCP server's handling of symlinks under its roots (that
  part of `tests/mcp.rs` is Unix-only).
- `psanim render --audio` asks ffmpeg for its `twoloop` AAC coder: 9.1's
  new default (`nmr`) never finished some sounds, which hung the render
  on macOS and Windows (#2).
- The browser build is tested in Node and Chromium only, runs on the
  main thread, and has no time limit (step limit only).
- On crates.io (`psanim`, `psanim-cli`) only from the first release after
  the owner turns that on (`docs/RELEASING.md`, "crates.io"); the C ABI
  (`psanim-ffi`) and the wasm crate are built from the repository.

**Safety**

- Resource limits are checked between interpreter steps; a single heavy
  operator can overrun them. Not an OS sandbox. See
  [security](security.md).

**Vocabulary** (the pk libraries)

- A thing in motion is rasterized: `enters` and its relatives draw the
  body on a layer and place that, so a large scale-up is soft while it
  moves, and each concurrent motion costs a canvas-sized layer (measured:
  about 1 to 1.5 ms per moving thing at 1280x720; 24 at once, 23 ms a
  frame). A motion given the drawing's box (`<< /Motion /pop /Box b >>`,
  #37) is a change of coordinates instead: sharp, with a layer only for
  an opacity below 1, a blur or a feathered wipe; so is one given
  `/Vector true` whose pose is only an offset, and each glyph of a
  `kinetic` given it.
- A motion measures what was painted. Applied to something that covers
  the frame (a ground) it moves the frame. Motions move in screen
  directions whatever the transformation, unless given the drawing's box
  (#37). For a motion that only moves the drawing (`/rise`, `/drop`), any
  box will do.
- Text in a `face` font is UTF-8 with PSCat's fallback faces and colour
  emoji, but Korean, Japanese, Chinese, Thai, Arabic, the Indic scripts,
  Armenian, Georgian and Ethiopic have no face yet (each character draws
  an empty box, and `check` names it); there is no shaping or bidi, so
  Hebrew runs left to right; fallback faces are regular weight. Fonts
  chosen with `findfont` still read bytes (`check` warns on UTF-8 in one).
  Chat, crawl, pipeline and the terminal entry read UTF-8, and typing
  and session plans type by character (#45); the terminal draws one
  character to a cell, as `screenat` counts them, its pixel faces
  lending their non-ASCII characters to Courier-Bold (#145). PSCat's
  check leaves pixel faces out, so UTF-8 a movie shows in one itself
  draws blanks unreported. Still byte text: splitflap's 256-entry drum,
  and chat's big-emoji line, which knows only `:name:` emoji. In a UTF-8 font `'`
  draws straight; write `’` for the curly one.
- `showin` does not wrap or shrink a long string by itself; a `node`
  label shrinks to fit its box when the node has no `/Size`, but does not
  wrap.
- `textflow` sets each item on one line: it does not wrap. `fitface`,
  `showin`, `placetext` and `textlayout` take a capital as 0.72 of the
  size in every face (`capheight` and `textflow` measure it). A tracked
  line (`/Track`) goes to `showline` and `kinetic`; `typewrite` and
  `charpath`, after `placeline`, set it untracked. So does an outlined one
  (`/Outline`, also for `kineticparagraph`); a pixel face has no outlines
  and stays filled, and the outline's outer edge is a clip's, which PSCat
  draws with 16 levels, so it is a little coarser than a filled letter's.
  `/Turn` is 90 or -90.
- pkchart's ticks jump between round steps while a range animates unless
  `plotaxes` is given `/Fade true`. A log axis takes values above zero only,
  and there is no scale that passes through zero (symlog); `dial`
  and `sparkline` have linear scales only.
- pkdiagram has no automatic layout: boxes are placed by the author.
- A transition between storyboard beats (`[ /a 4 [0.6 /dissolve] /b 6 ]
  storyboard`) works as a reel's does, with the same conditions: each
  beat on either side paints its own ground, its `inbeat` calls come in
  the storyboard's order, and a transition of one's own draws the
  outgoing side and then the incoming one, neither depending on the
  other (every built-in one does). A beat body that fails inside a
  transition's layer leaves the layer open, as in a reel.
- The code tokenizer is a highlighter, not a parser: one keyword list
  per language, no nested or multi-line strings.

## Next: the vocabulary

What the second gallery's authors built by hand, in the order of how
much it cost them. Each is self-contained and can be given to another
agent with the report it came from (summarised in
[the evaluation](vocabulary-evaluation.md)).

1. **A stroke scheduler for painting over time**: done, as pkink's
   `paintplan` (#107): strokes /along a path, /sweep and /soak, kept once
   on the step that finishes them and regrown in `overlay` until then,
   exact at any `--fps`, with `painttip` for a brush. Chalk Lecture uses
   it (byte-identical to its hand-written scheduler); Evening Harbour was
   painted with it. Heron and Chalk Proof keep their own: Heron regrows its
   pen strokes on the kept canvas and Chalk Proof lays its chalk in
   clipped pieces, so either would change its look if moved. Since #12
   `capture` splits and measures a path, and a plan takes its strokes at a
   writing speed, with lifts and pauses; Directions is written with it.
2. **Equations as objects.** Run lists set a line and bring it in term
   by term, and `morphruns` (#104) makes one line become the next: terms
   are paired by content in order or by tag (`[/as /key run]`), slide,
   cross-fade when a tag joins different glyphs, and leave or arrive;
   a chain of lines is one progress number, and a tagged term can hold
   still (an aligned derivation). Displayed formulas are terms too
   (`[/tex (TeX)]`, set by mathkit, #31), and `showin`, `placetext`,
   `fitface` and `node` take a run list. Still missing: splitting one
   TeX formula into its atoms (each term is laid out on its own, so the
   parts of one fraction move together); colour per term inside a run
   list (today a term is marked by drawing over its `runbox`); and
   pairing a term with two (one 3 becoming two halves).
3. **Soft and ragged reveals**: done in 0.3.0 (#32): `softclip`, a
   motion's `/feather`, `spotlight`'s dictionary form and the
   `/softwipe-*` transitions. Still missing: a front whose progress
   varies along its length (a stroke, not a band), and a pooled, darker
   wet edge.
4. **Typography**: done (#34). Tracking in `kinetic`, a number that can
   change (`/Track`); `capheight`; `textflow`, a stack of fitted lines that
   place their neighbours, each with the box its capitals cover; the same
   stack turned to read up or down its box (`/Turn`), and letters stacked
   upright as a list of letters; outline type as a state between hollow and
   filled (`/Outline`, `/Fill`).
5. **Charts**: done. Names at line ends kept clear of each
   other (`serieslabels`) and a tracer with its readout (`tracer`,
   `lineat`), #105; cross-fading ticks (`plotaxes /Fade`); stacked and
   grouped bars, counted cells (`waffle`), a number line outside a plot
   frame (`ruler`), a level y title and a range of the data as a box
   (`plotregion`), and log scales (`[1 1000 /log]` as a range), #35.
6. **Diagrams**: a layered layout for graphs given as data; labels along
   curved edges. A section header or lower third needs no word of its own:
   `/name beatspan in out { } onstage` (#33).
7. **Motion**: a vector scale or turn without a box, which waits for
   PSCat to measure a procedure's ink without drawing it (pscat#1819). Not
   planned: the drawing's own axes on the layer path, and a body's clip
   kept past a mask or wipe given its box (`docs/vocabulary-design.md` says
   why). Done: per-contour `morphpath` (#17);
   vector motions, and motion along the drawing's own axes, for a motion
   given the drawing's box, a `/Vector` offset without one, and a box for
   each unit of `kinetic` (#37).
8. **Diagnostics**. Done: a `stackleft` names the procedure that left
   the operands (#18); `check` warns on text held past the canvas's edge, on type
   below a legible size and on a character with no glyph, looks around each
   storyboard beat start for a blank frame, and takes `/Cuts` and a beat
   with no transition as intended cuts (#38).
9. **A review loop.** Blind review found what authors did not (holds
   that are not holds, dead time, faint text) and authors score
   themselves 7 to 8 whatever the film. `check` could measure some of it
   (frames changing during a stated hold, a second with nothing
   changing mid-film, an ending in motion); the rest wants a second
   agent reviewing a sheet and one revision pass.
   The template experiment (issue #108, [evaluation, section
   5](vocabulary-evaluation.md#5-templates-for-everyday-explainers))
   adds two things. Reviewers' commonest complaint across eight films was
   reading time with nothing changing, and text swapped through an empty
   frame; `check` could flag both (a long run of identical frames
   mid-film; a region that goes blank and refills). And a template is a
   place where one review pays many times: both models made the same
   film from it, so fixing a template fixes every film made from it. It
   took three rounds: after blind review and revision, both templates
   rank first in their sets, and the template tests now catch the poem
   template's round-2 defects (two notes legible at once, a card left
   empty, unfinished sentences, the closing hold) mechanically. A fourth
   round polished the minor defects the reviews named (#130); both
   polished templates rank above their shipped versions on two blind
   reviews each, and tests now also catch a lingering ghost note, a lone
   last word and a label shown twice.

## Decided: the devices' default faces

PSCat's pixel faces are options of the catalog's devices (#101). Since
#139 the gallery's terminals and LED signs set one; Banner's printer keeps
psanim's own font (in a blind before-and-after review its Pinpoint header
read less like pin impressions at the film's print size; retried in
Pinpoint-Sparse in #142, whose `#` letters printed lighter). Whether the
entries' *defaults* should become the faces was decided there; no default
changed, because a default restyles every user of the entry. Every entry is
also rendered with its defaults, alone and as a component, by
`crates/psanim/tests/catalog.rs` (`every_entry_runs_on_its_own_and_says_what_it_is`,
`every_entry_places_as_a_component_inside_its_box`), so that file is a user
of each default below. The recommendation, entry by entry, with every user
today:

- **`/terminal`: change to `/Phosphor`, in a PR of its own, once PSCat's
  face names are final.** It is a video terminal, and Phosphor is one;
  Courier-Bold was the stand-in. The gallery no longer depends on the
  default (Boot Sequence, The Builds Passed and Ship It all pass `/Font`).
  Restyled by the change: the entry's own demo and its catalog sheet,
  `crates/psanim/tests/terminal.rs` and `tests/catalog.rs`, and the worked example in
  `skills/psanim/references/components.md` (a doc fence that runs as a
  movie). A movie that relies on the default's 50 by 18 grid would get
  type of the same size but lighter: in #139 both gallery terminals came out
  better with fewer, larger cells (42 by 15, 44 by 16), so the change should
  come with a look at the default `/Rows` and `/Cols` too. (Canon's
  `/terminal` is pkstage's theme, not this entry; its faces are Courier and
  are a separate question.)
- **`/dotmatrix`: keep psanim's own font.** Pinpoint's capitals are 7 dots
  wide, so a `/Banner` letter in the face is 8 columns, 24 lines, where
  psanim's is 6 columns, 18 lines: a film that lays out banner pages by
  `/PageLines` (as Banner does) changes length, tear times and layout. And
  at Banner's print size Pinpoint's closer columns run its strokes together
  and its 2 by 2 period makes dotted leaders read as squares; smaller dots
  only made it paler (tried in #139). Those objections are Draft's:
  `/Pinpoint-Sparse` (#142) has psanim's cell, dot pitch and one-dot period,
  so leaders stay dots and a full-width banner letter stays 18 lines;
  banner times still follow the letters' shapes (a banner `I` is 3 columns
  in psanim's font and 5 in Sparse, 5.94 s against 6.19 s), so a film
  checks its page breaks and tears after switching. It is still
  not recommended as the default: it changes the shape of 59 of the 95
  printable characters as printed, its `#` has 16 dots against psanim's
  20 so banner letters print lighter (Banner kept psanim's font for that),
  and PSCat calls its name a working name. Revisit when the name is
  final, as a choice between two equal-geometry fonts. Users of the default: Banner,
  `crates/psanim/tests/dotmatrix.rs` and `tests/catalog.rs`, and the catalog
  sheet (Boot Sequence passes `/Face`).
- **`/ledmatrix`: keep psanim's own fonts.** Diode7 needs 8 rows for its
  lower case and the default grid is 7 rows, so mixed-case text would lose
  its descenders; Diode7 is proportional, so the time and any static text
  change width and position; and `/Raw` drives real LED strips, whose
  output should not change under them (`docs/cli.md`). Users of the
  default: `crates/psanim/tests/catalog.rs` (its own ledmatrix tests and the
  two every-entry loops), `docs/cli.md`'s raw-strip
  example and the catalog sheet (News Sign and Boot Sequence pass `/Font`).
- **`/clock-ledsign`: keep it, with `/ledmatrix`**, so the two LED entries
  match. It shows digits only, so Diode7 would not clip, but no film uses it;
  its users are `crates/psanim/tests/clocks.rs`, `tests/catalog.rs` and the
  catalog sheet.

## Next: the engine

Roughly in order of value:

1. **Depend on a released PSCat.** Done (#1): psanim depends on PSCat
   0.8.0 from crates.io, which carries the host API. Publishing psanim
   itself is in the release pipeline (#4): `psanim` and `psanim-cli`.
2. **A Worker-based browser player** with a time budget, and export from
   the page through WebCodecs. Done: the player and the widget draw in a
   Worker, and `exportVideo()` saves an MP4 or a WebM with its sound (#7,
   #722; `docs/wasm.md`).
3. **An MCP server**: done, as `psanim mcp`: `check`, `frame`, `sheet`,
   render jobs and `api` as tools, with a soundtrack where the command line
   takes one (`plugin/README.md`).
4. **Audio**: done: a sound file read into level, band, onset and beat
   signals (`psanim analyze`), the `tempo` words following a real track, the
   file muxed into the render (`render --audio`) with its loudness and
   credit, sounds of the movie's own (`sound`, `/Cues`), and sync judged
   from stills (the strip under a sheet, `check --sync`). Not done: bars,
   and ducking a soundtrack under the cues.
5. **Linear-light compositing** and 16-bit intermediates for layers.
6. **Incremental rendering**: cache frames by a hash of program,
   options and time so an edit that changes one clip re-renders only its
   frames; cache static layers within a render; checkpoints on disk for
   persistent paintings.
7. **Group opacity and placed layers in PSCat itself**, so layered and
   moving frames can export as vector. *Where it stands (#109):* PSCat
   0.8.0 has group opacity (`begingroup` / `endgroup`, with `/Alpha` and
   `/Blend /Normal` or `/Multiply`), and movies can use it: a group
   inside any psanim layer or motion works (`crates/psanim/tests/groups.rs`,
   the gallery's *Ridgelines*). psanim asks PSCat whether a group
   is open in one place (`crates/psanim/src/groups.rs`,
   PSCatLabs/pscat#1494): `faded` and `blended` (`/normal`, `/multiply`)
   inside a group run as groups (`.groupfaded`), and blur, glow, `/add`,
   `/screen`, the pixel effects and a moving motion stop with
   `groupnesting`. psanim's own layers still swap the canvas;
   nothing exports as vector, since psanim writes pixels only. Placed
   layers (a motion's pose) have no PSCat counterpart. Moving `faded`
   onto groups everywhere was not done: a full-canvas group costs about
   twice the layer here.
8. **Source positions in PSCat procedures.** Done: PSCat 0.8.0 records
   them and psanim's backtraces show the line (PSCatLabs/pscat#1405).
