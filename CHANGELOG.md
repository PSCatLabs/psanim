# Changelog

All notable changes to psanim, newest first. Each entry is a merged pull
request. Versions follow semantic versioning; before 1.0 a minor release may
change the language, the CLI or the library API, and a patch release does
not. Release candidates (`-rc.N`) have no section of their own: a release's
section covers its candidates.

## [0.4.0] - 2026-12-30

### Features and changes

- Memory limit: taperpath and /Write ask for room first; capheight, paintpen and a NaN signal time (#883) (#885)
- Player: in a hidden tab the soundtrack keeps to the film's end and loop (#872) (#880)
- Budgets: a blurred frame's samples share one budget, /Publish gets what setup left (#868) (#873)
- check: no option warning for a key the film reads itself (#869) (#878)
- psanim watch: the soundtrack goes on at a loop in WebKit (#871) (#874)
- Catalog: whole-number parameters take the number --param gives (#867) (#875)
- textflow, capheight: a pixel face's own cap height and descenders (#863) (#864)
- check: a note when textflow sets a line smaller than its /Size (#756) (#862)
- check: name an option a library word does not know (#840) (#845)
- pktype: type turned up the side of its box, and outline type that fills (#34) (#780)
- Menu-bar host: template pictures in the layer too, about a fifth of the CPU (#407) (#853)
- Stability policy: an option the reference does not list may become an error in a minor release (#856) (#857)
- Errors: the hint says when the line that failed has a name the movie redefined (#784) (#792)
- macOS menu bar: "brightness": "drawn" lets a visualizer look as loud as the music (#607) (#769)
- New Year's Eve: the widget comes back after hours out of sight (#858) (#859)
- New Year's Eve: a countdown widget and its film (#850) (#852)
- render --loudness: measure the film with ffmpeg 5.1 too (#847) (#848)
- Component words clean up after a caught error, and an error names the word that ran short (#839, #841) (#844)
- Messages say what is wrong in order: /Cues, /FPS 0, the length note; the length of a sound in a file with a picture (#828) (#832)
- Catalog: an empty or short list says what is wrong and names the parameter (#834) (#838)
- Stop an ffmpeg that hangs, wherever a command waits for one (#826) (#837)
- An event column with no events reads as no column: written down and tested (#827) (#836)
- Small defects from the pre-release review: overlap scan memory, capture, hbars, heatmap, turned pixel faces, gsaves after an error (#824) (#825)
- Rust API check: changed types, PSCat moves, and minors held to a deprecation or a recorded reason (#773) (#817)
- use: say when a library's word takes the place of one the movie defined above it (#820) (#821)
- Player: a pause on suspended audio stops the scheduled cues; the export checks a late cue's name; doc sentences (#819) (#823)
- Songs with no length render, late sound files are heard whole, a cancelled MCP render leaves no files, watch ends sounds with the film, --loudness says why a silent film is left (#818) (#822)
- check, render: the length note loads the movie again only when it read the song (#809) (#816)
- resamplepath and resampleeach walk the path once, and path words count their work against the limits (#674) (#815)
- ci-rerun: rerun once when a package mirror refuses the browser install (#685) (#814)
- check: a note for two different texts that show through each other (#745) (#813)
- Catalog: six more entries publish when things happen in them (#789) (#812)
- Motions: how a turned drawing moves in its own directions, and what becomes of a clip its body sets (#37) (#811)
- place: an instance below full opacity is one picture (#766) (#810)
- A test reads the psanim commands in the docs with the CLI's own parser (#710) (#808)
- The site build stops in CI for any film or picture that does not render (#806) (#807)
- audiorise and bandgains hear steady sound however short /QuietFor is (#802) (#804)
- Browser export: mix, limit and encode the sound in blocks (#803) (#805)
- check looks at the ends of transitions inside placed components (#771) (#801)
- render: the sound is mixed, limited and muxed in blocks (#704) (#797)
- Two checks fail where they passed with nothing checked (#711) (#800)
- pkink: a nested paint plan that ends early leaves the outer stack check its own (#708) (#799)
- audiophase counts each reading above the gate until the next, however short /QuietFor (#701) (#796)
- A PNG sequence follows a frame linked to another volume (#705) (#798)
- place and playlist refuse a misspelt value or option; check notes a misspelt parameter (#793) (#795)
- watch: hold no more copies of a sound's signals than render (#787) (#794)
- catalog/timeseries: the decimals its ticks need; ruler: ticks told apart over a very small range (#783) (#786)
- place, instance and a component's declaration refuse an unknown key (#788) (#791)
- The declaration follows --seed: a length from random numbers is the film's own (#781) (#790)
- componentvalue: a movie reads the times and values a placed component publishes (#74) (#782)
- Render: the threads share one copy of a sound's signals (#775) (#785)
- plotaxes: the decimals the ticks need, and no ticks outside the range (#777) (#778)
- Code before animation: a note with the right advice; frame --at past the end says so (#79) (#779)
- pkchart: log scales (#35) (#774)
- Sound analysis in bounded memory, ffmpeg stopped without kill, a bounded analysis cache (#734) (#772)
- check: look at the frames where a reel's transitions end (#764) (#768)
- Writing over time: capture, a paint plan timed by a writing speed, and paintpen (#12) (#767)
- psanim watch: a save neither repeats nor drops a simulation's sound (#761) (#765)
- check: a storyboard transition's end, large text out of a mask, rounded durations (#756, partial) (#762)
- Library words keep the caller's opacity: bars, charts, spotlight, captions, emoji (#758) (#763)
- fontsize is right in a pixel face (#755) (#760)
- psanim watch: play a step's sounds, end two freezes, and test the page in a browser (#748) (#753)
- waffle: a cell's colour no longer jumps when it is full (#751) (#757)
- The length note: whole other songs, not a moved last beat (#750) (#754)
- pktype: textflow, tracking in kinetic, capheight (#34, partial) (#747)
- process.ps: the column makes room for a sentence when it comes; no blank poem card (#157) (#749)
- pkchart: stacked and grouped bars, waffle, ruler, plotregion, a level y title (#35) (#746)
- psanim watch: a live preview that follows the file (#27) (#743)
- Audio authoring: note a film and a song of two lengths, both ends of --sync, a hint for mod, rests in analyze (#738) (#744)
- Storyboards: carry an element and a heading across beats, and keep beats on the music (#33) (#742)
- check warns about an event track with no events; frame prints the setup warning (#447, partial) (#739)
- pkphysics: a sleeping ball falls however slowly the ball under it slides away (#699) (#741)
- A frame drawn on a beat wakes for a beat sent ahead; counts of uneven events is their mean (#730) (#736)
- MP4 sound on ffmpeg 9.1: a coder that always finishes, and an error for a stuck encoder (#733) (#735)
- Seeing sound in stills: a strip of the sound on sheets, sheet --events, check --sync (#196) (#732)
- Player: the soundtrack no longer stops at a loop in WebKit; exports refuse unknown cues first and place MP3s by their tag (#729) (#731)
- MCP: check, sheet and frame take a soundtrack, as start_render does (#723) (#728)
- Beats: psanim analyze finds them, /audio.beat tempo follows them, eventtime (#193) (#727)
- Player export: the soundtrack, signals and sound files; cue timing fixes (#722, #698) (#726)
- psanim analyze: a sound file into the audio signals CSV; --audio loads it, cached (#192) (#717)
- check: warn about operands setup leaves on the stack; arc against ellipsearc (#721) (#724)
- Player: a soundtrack's clock drives the film; signals CSV, cues from a sound map (#197) (#718)
- Audio A6: --loudness, --audio-gain, measured loudness and the soundtrack's credit (#195) (#719)
- Add native Linux clock widget window for Chromebook (#601)

### Gallery and site

- Site and docs: licence texts beside the New Year film and the browser engine, gallery README links (#882) (#884)
- Gallery films made to their sound: Twiddle dances to a real rag, and Typewriter Song (#202) (#740)

### Documentation

- Docs: what the 0.4.0 release review found wrong or out of date (#876) (#879)
- Docs: what was out of date before 0.4.0, and a test of the calls written in prose (#830) (#833)
- Skill: a chapter on films to music, and the pages that said sound is signals only (#200) (#737)
- skill: what a social feed covers, and where to put the greeting (#714) (#725)

### Build, CI and release

- CI path filters name build.rs and hosts/linux; the watch check meets its case every time (#829) (#831)
- Tests: the Ctrl-C test on stdin sets its signals, and an ignored signal is tested (#759) (#776)
- Release: check the Rust API against the last version on crates.io (#406) (#770)

## [0.3.0] - 2026-12-16

The 0.3 release is about sound, live visualizers and widgets. A movie can
now make sound and listen to it, the engine ships a set of music
visualizers, and the macOS host and the browser player run widgets for
real. Everything below is a summary: each item names the pull request
or issue to read for the detail.

### Breaking

- **`--param` reads a literal when the value starts with `[`, `/`, `(` or
  `<<`** (#75, #249). In 0.2.0 these were plain text. Now
  `--param 'Caption=[SALE] today'` and `--param Path=/tmp/a.png` exit 2
  with an error naming the fix, `--param Palette=/dusk` is the name
  `/dusk`, and `--param 'Caption=(Preview)'` loses its parentheses. To pass such
  text, give it as a PostScript string, `--param 'Caption=([SALE] today)'`,
  or start it with another character. `docs/cli.md` ("Inputs") has the
  rule. Before 1.0 a minor release may change the CLI; this is the one
  intended break.

### Sound

- **Sound out.** A `sound` word lets a simulation's step make sounds;
  `psanim voice` and the built-in voices are one deterministic synth for
  render and every host. `render` mixes them into MP4, WebM, ProRes and
  FFV1 (`--no-sounds` to leave them out), and `/Cues` in the declaration
  plus `render --sounds map.json` places sounds by a map file (#473-#479,
  #561, #573-#581, #194).
- **Sound in** (the audio contract): signals, bands and waveform banks, onsets
  by spectral flux, tempo-following beats, `pkaudio` words for phase,
  tempo and quiet. The macOS host listens to a microphone, a file or what
  the Mac plays (a Core Audio process tap, `psanim-menubar.app`); the
  browser listens to the microphone, a file or a page's element (#176,
  #190, #198, #199, #315, #343, #469, #679).
- `render --audio` muxes a soundtrack into MP4 and WebM (#191).
- Text signals: `--text NAME=VALUE`, `name$` columns in `--signals` CSVs,
  `textsignal`, `psanim_set_text` and `setText` (#427, #564, #638, #643).

### Visualizers

- A showcase of live, music-driven visualizers that fill any screen
  shape: scope, goniometer, spectrum, waterfall, ridgelines, harmonograph,
  synthwave, tunnel, lasers, starfield, murmuration, orrery, fire, neon,
  ink, pets, Twiddle, fractal, and an agent visualizer for Claude Code
  hooks (#287, #290-#307, #423). Run them full screen on the Mac or in
  the browser page with a picker (#309, #344, #350).
- **Pachinko.** `pkphysics` (balls, pins, walls, pockets, a native step) and
  `pkpachinko`, a skinnable toolkit with two games, Starfall and Abyss
  (#311, #354, #359, #363, #379, #391, #699).

### Libraries and the language

- `pkmotion`: motions given their box, `/Vector` motions without one,
  error-safe motion bodies, `softclip`, `/feather` and soft wipes, a
  moving layer stays inside its clip, parallax, `morphpath` for shapes
  with several contours (#15, #17, #32, #37, #233).
- `cachedlayer` keeps a stroke's raster across frames (Chalk Proof about
  8x faster, Heron and Evening Harbour 10-16x), and the engine sleeps when
  a settled step or a still component repeats frames (#171, #358, #394).
- `pktype` displayed formulas, `unitscale`, `signalat`, `odometer` motion
  blur along the wheel, playlists that loop without a cut (#31, #77, #83,
  #340).
- New catalog entries and options: `/titlecard`, `/dancers`, `/dashboard`,
  chat with group chats and read receipts, `pipeline`, `ledmatrix` lower
  case, `dotmatrix`, `fire`, `terminal`, `crawl` (#81, #82).
- Library words leave no `gsave` or clip open when a caller's procedure
  fails (#700). Files loaded with `run` bind none of psanim's operators
  (#283).

### Widgets and hosts

- The macOS host: a full-screen window for any widget, a free-resize window
  that passes its shape to the movie, hit regions, and sound out, with
  about 10x less CPU for a menu-bar frame in a layer (#273, #344, #388,
  #476, #655).
- An Eyes widget whose pupils follow the pointer anywhere, with
  `pointerx`, `pointery` and `steadyfor` (#215, #250).
- The browser: `<psanim-player>` and `<psanim-widget>` run a movie in a
  Worker with a time budget, play its sounds with Web Audio, report hits
  and give a screen reader the picture's words. A page can **export a movie
  to MP4 or WebM with WebCodecs, sound included**, listing the formats
  that carry sound first (#6, #7, #78, #263, #575, #691, #697).
- `psanim mcp` and a plugin for Claude Code and Codex (#370, #375).
- The browser engine is an npm package, `psanim`, and the CLI and
  library are crates, `psanim` and `psanim-cli`, both built on PSCat
  0.8.0 from crates.io (#4, #205, #374).

### Command line

- `render --format` gains `webm-alpha`, `prores4444`, `prores`, `apng`
  and `webp`; GIF palette and dither options; lossless FFV1; BT.709
  colour tags (#24, #554, #602, #623).
- Outputs are written atomically (a temporary file beside the target,
  then a rename), Ctrl-C stops a render cleanly and a closed stdout ends
  the run quietly with exit 141 (#256, #441, #449, #497).
- `check` finds more: no-glyph text, text cut off, small type, blank
  frames at beat starts, where a keyframes key stops a motion dead,
  and the procedure that left operands on the stack (#18, #227, #442).
  `bench --from/--to` times one stretch of a movie (#260). `render
  --poster` and `--contact-sheet` write a poster and a contact sheet in
  the same run as the video (#403, #412).
- `--param` also takes arrays, names and dictionaries, and JSON params
  (#75, #249). `api NAME --json` prints only what the name picks (#259).

### Fixes

- A frame stopped by its budget no longer breaks the frames after it
  (#276); PNGs carry no text chunks (#374).
- A sleeping ball in `pkphysics` falls when the ball under it goes
  (#699); the beat and onset rules count from the first reading that
  shows them (#682, #687, #693). The rest of #699 is for 0.4.0.

### Gallery, site and documentation

- The docs site has a widgets user guide (the Mac, configuration, the web,
  writing your own), a Visualizers page, a playable pachinko page and a
  gallery that renders films side by side with per-film times (#151,
  #204, #353, #367).
- The browser player was run in Safari 27.2 and Firefox 162.0 (#6, #593).

### Build, CI and release

- One required check, `ci-ok`; clippy and tests on macOS and Windows; a
  `msrv` job; a wasm smoke test; render comparisons between two binaries
  (#244, #252, #381, #397, #437).
- Releases follow `docs/RELEASING.md`: release candidates, `STABILITY.md`,
  and publication to crates.io and npm from the tag workflow (#4, #376,
  #402).

## [0.2.0] - 2026-12-04

### Fixes

- Templates: fix the review's findings, with a test for each
- Fix the small bugs from the 0.2 work: particles, credits, check, CLI
- Fix signal-driven entries, the banner row, and the terminal's glow note

### Features and changes

- Catalog entries never run a host's value: fire/spinner style (from #253), fireworks/confetti bracket reader (0.2 only) (#267)
- Pre-release library edge cases: visiblebox scale, codeblock scroll, kinetic scope, reel overlaps, empty charts, crawl tilt 0, fireworks without bursts, difflines budget (#231) (#236)
- Held clocks keep the time past the movie's end; the player ignores a stale src response (#230) (#235)
- Pre-release fixes: release.sh bumps every workspace member, CLI panics, stale PNG frames, cookbook cache (#229) (#234)
- Launch trailer: live gallery films cut into a 24 s montage, and sibling-file components (#224) (#228)
- macOS host: recording widgets run; virtual interfaces out of the network sum; sampling test deadline (#186) (#217)
- macOS host: desktop and floating widgets, movable, resizable, place remembered (#203) (#206)
- Catalog clocks: unlit segments with their own opacity (/Unlit) (#218)
- Ship It / Builds Passed: unclipped soft glow on the test dots; no dot or deploy chip lit early (#156) (#219)
- Components: a setup that leaves or takes an operand is reported naming the component (#158) (#216)
- Sleep: a stateful movie's tick reads are not the frame's reads (#211) (#213)
- macOS host: wall-clock seconds on DST days; --render-once fails on unwritten images and seeds system-feed initial values (#212) (#214)
- Process: session state out of git; docs/HANDOFF.md becomes docs/DEVELOPMENT.md (#209) (#210)
- macOS host: a system feed (CPU, memory, network, battery) and a monitor widget (#185)
- psanim-ffi: compile the test helpers out; last_steps on poisoned renders; reserve before spawn; header notes (#167) (#182)
- Move the PSCat pin to dbc1f1d7: panics contained by PSCat, host clock; no film changes (#170) (#172)
- Bound layers to what is painted on them (#76) (#174)
- Widgets: true sleep, the engine says which frames would repeat (#78) (#173)
- A macOS menu-bar widget host in Swift over psanim-ffi (#161) (#168)
- A native static library over the engine for desktop hosts (#160) (#166)
- Guard the engine against an interpreter panic: poison the movie, keep the process (#159) (#165)
- Widgets: which layer owns what, and whether to split pswidget (#162) (#164)
- Terminal: one cell per character for UTF-8; pixel faces lend non-ASCII to Courier-Bold (#145) (#152)
- Templates: the minor defects named after #130 (#136) (#155)
- Terminal films: the scoreboard reads the screen's plan; no ghosting while scrolling (#153)
- SDLC.md and a CI gate, modelled on PSCat's process (#149)
- Follow PSCat's main: feature/0.8.0 was merged into it and retired
- Pinpoint-Sparse: a banner's times follow its letters, say so and test it
- Type, wrap and show UTF-8 by character in plans and catalog entries (#45)
- Banner: back to psanim's own 9-pin font; drop /dotmatrix /BannerFont
- Backtraces: leave the prelude's frames out by where they came from; test what the library case claims
- Line numbers in frame errors; pin PSCat 286a4e2
- process.ps: refuse a path-back line wider than the column (Codex P2)
- Clock words: say and test the one rule they follow under --fps
- process.ps: a summary too wide for the node column starts at the page's edge (#130)
- process.ps: label the path back once, set its sentence by its step, arrowheads on the line (#130)
- poem.ps: no ghost at a handoff, no lone last word, a firmer label and heading (#130)
- raise: the message survives catch, clean up and stop; wrong operands keep their hints
- `raise`, and errors that are sentences said plainly
- A paint plan in a pattern's PaintProc is an error; tidy the helper
- Refuse a paint plan inside a group at the start of each paint word
- Drop the fill shadow with PSCat's own call (pscat#1506)
- Grouped fades: hold the captured operators in the procedure itself
- Grouped fades: run any body as exec does; catch a restore; no private state
- Grouped fades count gsave levels with PSCat's gsave depth (pscat#1497)
- paintplan and stepnow in a component run on its own clock; cite pscat#1506
- Engine: a simulation's setup reads its /StepRate, as its scene does
- Engine: drop the 16-bit shadow only where a path might, so a veil still fades
- revealband's entry points to paintplan
- Poem template: the marked words light and dim with the card
- Poem template: whole notes, a clean handoff, and the defects as tests
- Evening Harbour: a gouache harbour at dusk, painted on paintplan
- Chalk Lecture on paintplan; tests that catch a stroke vanishing
- pkink: /Until, a tip only while unkept; ink.md, modes.md and pitfalls.md teach paintplan
- pkink: paintplan, a stroke scheduler for painting over time
- Engine: a persistent canvas is the same played or sought
- Engine: steprate, stepnow and stepat, so a movie can count its own steps under any --fps
- Chalk Lecture: the weight arrow starts at the bob's edge and is longer; README checks as measured
- Chalk Lecture: keep showing a stroke until the scene has kept it
- Chalk Lecture: a pendulum lecture whose chalk strokes grow
- Templates: limits measured under every theme; reason at the steps' size
- Evaluation, section 5: templates for everyday explainers
- Templates: answer the blind review of the films they made
- Templates: measure against every theme; test the real check
- Templates for everyday explainers: a short poem, a process (#108)
- Ask PSCat which transparency groups are open (pscat#1494)
- Chart names and readouts read UTF-8; test the merged words with it
- Catching Up: start the axis at 50, and check every claim in data.py
- pkchart: serieslabels, tracer and lineat take degenerate lines and fail cleanly
- pkchart: name lines at their ends and ride one with a tracer
- Complete the Square: terms that change sides fade instead of sliding through =
- pktype: run words check their operands before opening a dictionary
- Complete the Square: the last move lets ±2 fade instead of crossing the new terms
- pktype: morphruns, one equation becoming the next (#104)
- Logo: validate params, README GIF on GitHub's ground, idempotent favicon
- Logo: keep clear of PostScript and psanim names; favicon on widgets page
- Add a logo for psanim, written as a psanim movie (#110)
- Boot Sequence: scroll the boot text, centre the report, slower camera
- pkpixel: load faces privately, reject bad names, keep the columns
- Boot Sequence labels print the face names; clock-ledsign takes /Font /Diode7
- pkpixel: read PSCat's pixel faces; let the terminal, printer and LED entries use them
- how-it-works: section headings swap at the dissolve's midpoint
- Storyboard transitions: decimal lengths, enforced order, ground notes
- Storyboards: transitions between beats, reusing the reel's
- Step text as the current font reads it; keep graphemes whole in code
- Name the Unicode key once; end the film on a still picture
- Text in face fonts reads UTF-8; a missing glyph is reported
- Benchmarks: what #109 costs a movie that uses no groups
- Ask the interpreter about groups in one place; drop the prelude wrappers
- Run `faded` as a group with a layer's graphics-state rules
- Document transparency groups beside psanim's layers, and their cost
- Know when a transparency group is open, and keep layers out of it
- Publish the site and the gallery on GitHub Pages
- Depend on PSCat's feature/0.8.0 branch through git
- cellcolors: /Fade and /Mature only as long as a cell's age can count
- Turing: a missing rule on the last allowed step is a halt
- Turing labels hold any head position; cellmask takes histories taller than a grid
- Cellular automata: review fixes (sizes, open edges, no ground, clocks)
- Simple Rules: pull back instead of scrolling; the gun off the edge
- Simple Rules: a scroll that never stops, and a blur while it rushes
- Cellular automata: say what the caps and the looks cost, as measured
- Catalog /automaton: /Clock runs, and a test that it does
- cellbounds: the box of everywhere life has been
- Catalog: /automaton, a cellular automaton to place
- Cellular automata words: cellgrid, cellsteps, cellrows, cellcolors, cellcount
- Turing: larger labels, tails read from the parameters
- Catalog: /turing, a Turing machine that runs the table it is given
- Widgets: recheck the open after its engine is made
- Widgets: an open's timeout stops its Worker even after a newer open
- Widgets: a Worker call's timeout starts when the Worker starts on it
- Widgets: a superseded Worker start leaves the canvas alone; no frames while opening
- Widgets: the timeout holds across sleep and wake; a Worker that fails to start falls back
- Widgets render in a Worker of their own, with a timeout
- A failing frame's printed output travels with its error; setup output is no frame's
- check: --sweep N scans exactly N runs, the same on any machine
- check: local pops are notes by default, the scan scales to frame cost, /Cuts declares cuts
- Signage reads times with the public time words
- Move the pixel font into one library, pkpixel
- build_site.py: build the gallery table from every piece's declaration
- Playlists in components find their scenes and keep their seed; moving periodic emitters repeat
- Vignette and film grain stay inside a turned component's box
- Gust tables count against the budget; library words reach every component that asks
- Periodic gusts repeat exactly; a widget redraws at each new loop round
- Confine blur and glow to the clip they began under
- Cap gust work per frame; usetheme takes a name given as text
- Bound fadeticks; hold inside a component's last frame; widget width from CSS
- Bound gust cells at huge times; component library loads keep the movie's words; grain follows the instance seed
- Bound alignpath; signal entries take text names; value-only entries get labels
- psanim-widget: count loop rounds on the unwrapped clock
- check: count pop-scan coverage over the judged pairs, not every frame
- Live event tracks keep every event, so counts are right at any time
- psanim-widget: one animation loop, even after a quick detach and reattach
- Components: in-place blurs keep the movie's pixels; libraries loaded inside one are its own
- particles: a stream's slot loop always ends
- psanim-widget: an event just after a loop wraps is kept
- Components: effect bounds from all four corners; playlists kept per instance
- psanim-widget: a module per wasm URL, and no open after disconnect
- onplane: install the projecting operators where the component looks them up
- psanim-widget: a superseded src fetch never opens its movie
- Components: each instance keeps the components it defines
- particles: bound the gust table, from the first emission
- Catalog: dot-matrix printer entry and the Banner gallery piece
- Dashboards: telemetry panels, horizon charts, vanity counters
- check: report a scene that writes into a string made in setup
- check: find small pops tile by tile, not by mean difference
- Signage: playlists of scenes that cycle, with schedules and safe areas
- gallery.md: keep every row inside the table
- Widgets: <psanim-widget>, live inputs in the browser engine, design note
- Add the chat catalog entry, drawn emoji, and the Two Yellow Kayaks piece
- components.md: drop the note about movie names leaking in, now fixed
- Components: a movie redefining a word does not change it inside one
- Catalog: LED matrix with a pixel font, marquee, news-sign look and raw grid output
- Catalog: split-flap board and odometer, and a departures board
- Catalog: Twiddle, a dancing avatar, and pkfigure, a rig for more
- Perspective: onplane, projectpath, planepoint, a /crawl entry and The Salt Roads
- Components: blur, glow, grain and vignette stay inside the box
- Celebrations last until their last particles are gone
- Catalog: fireworks and confetti around a message
- Particles: emitters whose every particle is a function of time
- Add progress, test dots and pipeline entries; spinner can come to a result
- Add typing and session plans, and the terminal catalog entry
- fire: drop the hand-made glow scaling now that components scale radii
- Components: blur and glow radii are in the component's own units
- Add the /fire catalog entry and the Campfire gallery piece
- Add clocks: time-of-day words, four catalog clocks, and the Midnight film
- Text: end credits rolling upward (credits, creditsduration, /credits)
- catalog: --sheet is a switch, so -o after it is the output
- Warn in check when the code before animation prints or is slow
- Mark printed output that was cut at 64 KB
- Make `turns` and `loopnoise` a pure shift under `delayed`
- Make a mis-measured reelduration an error at load
- Catalog: ready-made elements placed as components
- Components: movies defined on their own and placed in another
- Follow PSCat's host API: push_value returns a Result
- The pk libraries: boxes, themes, motions, type, diagrams, code, charts, ink
- Murmuration; stateful-movie guidance; api explains scene, step and overlay
- Easing chart drawn by psanim itself; hello no longer claims to loop; clearer seam message
- Benchmarks, handoff notes, CLAUDE.md
- Docs, site generator, README, licences, recipes for paintings and transitions
- Engine changes from the gallery authors' friction reports
- Browser build: psanim-wasm, psanim.js, <psanim-player>
- Skill, tested recipes, PostScript backtraces, clean-stack layer combinators, Epicycles
- psanim: engine, vocabulary, CLI

### Gallery and site

- Gallery READMEs: say what the faces cost, as measured
- Gallery: set the terminals, the printer and the signs in PSCat's pixel faces
- Pages: the film cache's engine id leaves out tests and examples
- Gallery key: fail on any unreadable input; cover ffmpeg; no skipping under PSCat overrides
- Pages: a manual run can render every film again
- Gallery build: skip films that are up to date; Pages keeps them between runs
- Pages: do not cancel a deploy in progress on main
- Gallery: Boot Sequence, set in PSCat's pixel faces; skill text for them
- Gallery: Hello, world in many scripts, with colour emoji
- Gallery: Ridgelines, five ranges each one transparency group
- Gallery: Simple Rules, cellular automata from Rule 30 to the Game of Life
- Gallery: A Turing machine at work (#88)
- gallery: paper-boat's boat enters from above, how-it-works' ball fades in and out
- Gallery: list Banner; handoff and README for the third build
- Gallery: list The Builds Passed
- Gallery: The Builds Passed, a film made of catalog components
- Gallery: Huzzah, a celebration card built from the catalog
- Gallery: Ship It
- Gallery: How psanim works, Circle Area, Twenty-Three, Fresh, Heron, Canon
- Gallery: Lissajous and Tesseract
- Gallery: Neon, Letter, Halftone, Ripple; per-frame cost of PSCat's libraries
- Gallery: Chalk Proof, Pythagoras in PSCat's chalk on a persistent board
- Gallery build also exports an animated GIF of each piece
- Gallery: Taiji, a recursive yin-yang loop

### Documentation

- README and site facts; the desktop example's floating clock uses Unlit 0.1 (#223) (#225)
- Skill: keyframes easings that disagree at a key stop the motion dead (#92) (#220)
- Docs: first release is 0.2.0; HANDOFF state after wave 1 (#163)
- HANDOFF: the deploy queue holds one waiting run; names are looked up in one place, not spelled in one
- HANDOFF: forty-five films; keep machine notes out of the public doc
- HANDOFF: how the orchestration runs, for the session that takes over
- Docs: finish saying the host API is merged in PSCat's main
- Docs: the host API is merged in PSCat's main, say so everywhere
- Roadmap and HANDOFF: what #45 changed and what is still byte text
- Evaluation: round 4 (#130 polish) and process v2's second review
- README: forty-five films, about 500 tests
- Evaluation: round 3, two blind reviews of the third poem template
- HANDOFF and pitfalls: the shadow rule, and a veil that stalls with an overlay
- Evaluation: round 2 of the template review, and the third poem revision
- Skill: close the gaps the from-scratch authors hit
- Docs: load pixel faces in setup; pixelvariant; the names the font files define
- Docs: groups as they stand until PSCat can report them
- docs: tested PSCat revision is 7a9e024
- Skill and libraries revised after the Opus, Sonnet and Haiku comparison
- Skill chapters, design rationale and evaluation for the libraries
- Docs for the pushed PSCat branch; gallery stills kept in the repository

### Build, CI and release

- Release: build the Linux CLI against glibc 2.28 and run it in Debian 10 and 12 (#245) (#246)
- CI: merges don't wait on Pages; Pages and ffi-macos run on PRs only when they can be affected (#226) (#238)
- SDLC: re-copy sdlcify/work-issue from PSCat 1a87b40c; pscat#1590 fields; merge checklist (#188)
- CI: move the pinned toolchain from 1.96.1 to 1.100.1 and fix the new lints (#150) (#183)
- SDLC: adopt PSCat's sdlcify and work-issue skills; SDLC.md from the template (#169)
- SDLC: main as the development branch, release branches and RCs; a release pipeline (#154)
- Pin PSCat 486ba2b: Phosphor's new percent sign, and /Pinpoint-Sparse
- Pin PSCat at c0a5636: pixel-font files leave only pf-variant behind
- Test a transition of one's own between storyboard beats
- Tests: load each PSCat library after its declared prerequisites
- Tests: the Turing machine's runs are right


