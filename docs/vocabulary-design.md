# The expressive vocabulary: design and rationale

The first phase of psanim built the machinery: a clock, time scopes, pure
frames, layers, reels. This document explains the second: the `pk`
libraries, the vocabulary an author (usually an agent) writes a film in.
It says what the abstractions are, why these and not others, and what was
tried and rejected. The measurements behind the claims are in
[the evaluation](vocabulary-evaluation.md).

## The question

*What would an expressive, composable vocabulary for animation look like
if its primary authors were intelligent agents?*

Our answer has three parts.

1. **An agent's scarce resource is correct spatial and temporal
   bookkeeping, not ideas.** The first gallery's friction reports are
   mostly arithmetic: where a label goes, when an entrance ends, which
   alpha multiplies which. A vocabulary should take the bookkeeping and
   leave the decisions.
2. **PostScript already has the right shape.** Its drawing model is
   *state you re-base for a procedure* (`translate`, `gsave`). psanim's
   core extended that to time. The libraries extend it twice more, to
   the canvas and to the look, and stop there.
3. **Few orthogonal ideas beat many convenient ones.** There are
   a few hundred words, but five ideas. A reader who knows the five can
   guess most of the words.

## The five ideas

### 1. A box is four numbers

`[x y w h]`. Layout is cutting boxes (`inset`, `cols`, `rows`, `cells`,
`splitx`, `placed`) in setup and naming the pieces. Everything that
needs a place takes a box: `node`, `showin`, `codeblock`, `plotframe`,
`lookat`, `spotlight`, `within`.

Because a box is a plain array, the core's interpolation already works on
it: `u a b between` is a thing moving and resizing, `[t box t box ...]
keyframes lookat` is a camera move, and no new word was needed for
either. This is the main reason boxes are arrays and not dictionaries or
objects.

What a box is *not*: an object with identity, children or a transform.
There is no scene graph. A "node" is a procedure call that draws into a
box this frame; next frame it is drawn again from nothing. That is what
keeps frames pure, and it turned out not to cost expressiveness, because
of the next idea.

### 2. A motion measures what it moves

The obvious design for entrances needs every drawable to know its
bounds, which means objects. We did not want objects. Instead:

> the engine draws the body on its own layer, finds the box of what was
> actually painted, and composites that layer under the motion's pose.

So `1.5 /pop { anything } enters` scales *anything* about its own centre,
`/mask-up` slides it inside its own box, `/wipe-right` reveals it across
its own width, with no anchor, size or pivot from the author. The
drawing is an object for exactly as long as it is moving. At rest
(before, it is skipped; after, it is drawn directly) there is no layer
and no cost, and the result is pixel-identical to the plain drawing,
which a test asserts for every motion.

A motion is a function from one number to a pose (offset, scale, turn,
opacity, blur, reveal, pivot). Entrances run it 0 to 1, exits run the
same function backward (so the exit of `/pop` anticipates, for free),
emphases are poses that rest at both ends. A program adds a motion by
putting a procedure in `motions` that returns a pose dictionary.

Costs, stated plainly: a moving thing is rasterized, so a large scale-up
is soft while it moves; each concurrent motion is a canvas-sized layer
(measured at about 1 to 1.5 ms at 720p, `docs/roadmap.md`); and a motion
applied to something that covers the frame measures the frame.

When the author knows the box, measuring is optional (#37): a motion
given it (`<< /Motion /pop /Box b >>`) applies its pose as a change of
coordinates in the box's own space. The drawing stays vector while it
moves, and under a rotation it moves along its own axes, which a
measured layer cannot (the painted box of turned text is not its box).
Only an opacity below 1, a blur or a feathered wipe (drawn with
`softclip`) still takes a layer. It is opt-in, not
chosen for the author: it does not match the placed layer pixel for
pixel, and the box is the author's claim rather than a measurement. The
spec takes a dictionary for it, as other words take one for what is
optional, and the dictionary is a plain value like the array forms, so
`staged`, `onstage` and the rest pass it on unchanged. One box is one
drawing's: `kinetic` hands its spec to every glyph, so there a spec with
`/Vector true` makes a box for each unit from the ink of its outline.

Without a box, `/Vector true` is the same change of coordinates for the
poses that need no box: an offset only, along the canvas's axes, as the
layer would move. A scale or a turn needs a pivot, and the pivot needs
the box, which is known only by drawing the thing; drawing it twice, once
to measure and once to show, would run the body's side effects twice
(its text, its hit regions, its definitions), so those poses are placed
as a layer, as without the key. It is opt-in for the same reason as
`/Box`: a placed layer is resampled and the vector drawing is not.

Two things were looked at and left out (#37). *The drawing's own axes on
the layer path, without a box*: the offsets already have them with any
`/Box` (they read its axes and units, not its place or size), `kinetic`
has them with `/Vector true`, and a line of type has `textbox`. What is
left is an unknown drawing, turned, under a wipe, a mask or a scale along
one axis. That needs the ink measured along the turned axes, wipes and
masks turned in the compositor, and a new key; turning the offset alone
would leave `/mask-up` and `/unfold` in the canvas's directions under that
key. *A clip the body sets, kept past a mask or wipe given its box*:
PostScript cannot take one clip away and leave another, so the mask would
have to be painted on a layer, for every such motion, since a body's clip
is not known before it runs. The clip would still be where the drawing
moves, not where it rests, and there is none at all while the drawing is
absent.

A motion's body may fail. When a `stopped` around the motion catches the
error, the motion ends what it opened (its layers, its pose, its clip and
change of coordinates, and the layers of effects inside the body) and
stops again, so the `stopped` sees the same error. Only then: catching an
error loses PSCat's record of where it happened, so an error nothing
catches is left alone; it ends the frame, which drops it all.

The component words do the same and more (#839). A motion's body is the
caller's own procedure, so its `begin`s and colours are the caller's to
put back; a component's setup is a program of its own, run with its
namespace open, so after an error the dictionary stack and the graphics
state go back too. A component or playlist that failed is not
registered, and one of that name defined before it stays.

### 3. Time is scripted or storyboarded, never tabulated

The first gallery's films are full of absolute seconds. Changing one
means changing thirty. Two small devices remove them:

- **`script` / `then` / `wait`**: a cursor. Each step starts where the
  last one said the next should. Because a frame is a pure function, a
  script is not a timeline being played: it is re-run every frame and
  each step asks "has my time come?". That is why scripts nest and need
  no engine support beyond a counter.
- **`storyboard`**: named beats with durations, declared before
  `animation` so they also give the film's length. `/build { } inbeat`,
  `/build { } frombeat`.

`cascade` (a row of things, each a gap later) completes the set. These
live in the core, not a library, because they are about time, like
`during`.

### 4. A scene is a function of its viewport and its theme, too

`box { } within` re-bases the canvas the way `during` re-bases the
clock: `width`, `height`, `canvasbox` and `vmin` become the box's. A
scene written against those can be placed in a panel, twice side by side
for a comparison, or inside itself ([Canon](../gallery/canon/README.md)).
The same property gives aspect-ratio independence: a film composed in
boxes and `vmin` is a function of `/Size`.

A **theme** maps roles to colours and fonts (`/accent ink`, `/title 40
face`). Library words take roles wherever they take colours, so a
diagram, a chart and a code panel in one film agree without the author
choosing a single RGB value, and changing the look is one line.

Together these give the four separations the skill teaches: content (a
procedure that draws a thing at rest), place (a box), look (roles), time
(a motion at a moment). Each can be edited without touching the others.

### 5. Structure is the current path

Connectors, plotted lines, hand-drawn marks and braces are all delivered
as *the current path*, not as finished drawings: `a b /elbow connect`,
`pts plotline`, `box circled`. The core already knows how to draw a path
on (`trimpath`), ride it (`onpath`, `pathpoint`), taper it (`taperpath`)
and reveal a texture along it (`revealalong`), so every one of those
structures animates in every one of those ways without each library
re-implementing them. One-call conveniences (`edge`, `arrow`) sit on top
for the common case.

## The libraries

| | what it adds | built on |
|---|---|---|
| core additions | `within`, `fitted`, `script`/`then`, `storyboard`, `tempo`/`counts`, `cascade`, `onpath`, `taperpath`, `straightenpath`, `smoothkeys`, `valueat`, `fmtnum`, `codetokens` ... | Rust + prelude |
| `pkstage` | boxes, themes, `lookat`, `spotlight` | PostScript |
| `pkmotion` | `enters`, `leaves`, `onstage`, `emphasized`, `motion`, `echoed`, `rank` | native layer placement |
| `pktype` | `showin`, `placetext`, `fitface`, `textflow`, `paragraph`, `kinetic`, `marker`, `typewrite`, `captions`, `credits`, `sym`, run lists (`showruns`, `morphruns`, mathkit formulas as `[/tex ...]` terms) | pkstage, pkmotion |
| `pkdiagram` | `node`, `edge`, `connect`, `arrow`, `pulse`, `group`, `note`, `circled` | pktype |
| `pkcode` | `codeblock`, `codelinebox`, `codediff` | native tokenizer and diff |
| `pkchart` | `plotframe`, `plotaxes`, `bars`, `hbars`, `plotline`, `plotmark`, `plotrule`, `serieslabels`, `tracer`, `dots`, `donut`, `waffle`, `ruler`, `plotregion`; for dashboards `stattile`, `dial`, `horizon`, `sparkline`, `heatmap`, `statuslight`, `panel`, `thresholdrole` | pktype |
| `pkink` | `revealalong`, `revealband`, `around`, `brushstroke`, `boxgradient`; painting over time: `capture`, `paintplan`, `paintkept`, `paintlive`, `paintpen` | pkstage |
| `pkfigure` | `squashed`, `limb`, `eye`, `mouth`, `spring`, `dancepose`, `restpose`, `blendpose` | pkstage |
| `pkpixel` | `pixelfont`, `pixelcols`, `pixeltext`, `pixelpicture` | none |
| `pkaudio` | `bandheld`, `audiobeats`, `beatpulse`, `audioquiet`, `audiopattern`, `audiophase` | native beat and silence rules |
| `pkphysics` | `worldnew`, `worldadd`, `worldstep`, `worldballs`, `worldevents`, `worldpinage`, `worldpocketcount`, `worldremove`, `worldpocketclear`, `worldarc` | native step and removal |
| `pkpachinko` | `pachinkonew`, `pachinkostep`, `pachinkoscene`, `pachinkomode`, `pachinkoreel`, `pachinkoburst`, `pachinkolamps` | pkphysics |

Libraries are PostScript source compiled into the binary and loaded with
`/pkmotion use`. They are opt-in so that a movie's namespace holds only
what it asked for; a word used without its library produces an error
that names the library.

### Why characters have a library of their own

`pkfigure` came with the catalog's first character (`/twiddle`, #51). A
dancing character is a pose computed from a beat, then a drawing that
reads it. The drawing is each character's own, so it stays in the
character's catalog entry, where `psanim catalog twiddle` shows it to
anyone who wants to copy it. The rest is shared by every dancer: the
bounce, the limbs, the faces and the dance step. A library is the only
place two catalog entries can share code. pkmotion was the wrong home,
because its words measure and place an arbitrary drawing, and a rig
draws a particular kind of one.

The same rules as everywhere else apply. No word reads the clock:
`dancepose` takes the beat index, the seconds since that beat and the
loudness, so an entry can read the beat from a tempo, an event track or
a signal. A pose is a plain dictionary of numbers, not an object. The
lag of an antenna, an ear or a tail is `spring`, a closed form in the
time since the jolt, so the frames stay pure.

### Why the pixel font is a library

Three catalog entries (the LED matrix, the LED sign clock and the
dot-matrix printer) each carried a copy of the same 5 by 7 font (#71).
`pkpixel` is the one place it lives. Like the rest it computes and does
not draw: `pixelcols` and `pixeltext` return dot columns as bit masks and
the entry lights them, because what a dot looks like (a glowing LED, an
ink dot on paper) is the entry's business. The font is a dictionary the
entry builds once in setup, so the frames stay pure.

### What is in Rust and what is in PostScript

In Rust: anything that touches pixels (placing a layer under a pose),
anything that is data processing rather than drawing (tokenizing,
diffing, number formatting, tick selection, ranks), and anything that
needs the flattened path (`taperpath`). In PostScript: everything that
draws, so an author can read a library word, copy it and change it. The
libraries are in `crates/psanim/lib/`.

### Conventions

- Operands first, procedure last; positional for what is always given,
  a dictionary (`<< /Grow u /Role /accent >>`) for what is optional. A
  bare name is accepted where the dictionary would hold one common
  option (`a b /elbow edge`).
- Animated quantities are plain numbers the caller computes (`/Draw`,
  `/Grow`, `/Reveal`, `box u marker`), almost always with `tween` or `ramp`.
  No library word owns a clock. This keeps every word usable under any
  time scope, script or signal.
- Library words that run a caller's procedure never leave a dictionary
  open around it; private names carry a dot or a prefix.
- A word draws at the caller's opacity and leaves it as it was.
  `setalpha` sets, it does not multiply, so a word reads `currentalpha`
  before its first mark, multiplies its own fades by it and never ends a
  mark with `1 setalpha` (#758). The marks that make a mask are the
  exception: they are not seen. A test draws the words that fade
  something at opacity 0 and looks for ink.
- A component, a catalog entry included, need not follow that rule: it is
  a film of its own and sets opacities as if it had the canvas to itself.
  `place` applies the caller's opacity to the whole of it, on a layer when
  that is below 1 and with none at 1 (#766). Multiplying in each entry was
  the other way. It would have been some 200 lines, right at 0 but not at
  0.5, where the parts of a clock or a phone show through each other, and
  no help to the components users write, nor against `filmgrain` and
  `vignette`, which take no opacity. A test places every entry and
  visualizer at 0 and at 0.5.
- Names are checked by a test against every PSCat library and against
  each other.
- `credits` lives in pktype because it is set type measured with the
  theme's faces; it reads `now` as `captions` and `kinetic` do, and
  `creditsat` is the same drawing from a distance the caller computes.
  It lays the whole roll out in a settings dictionary, turns it into
  finished records (place, alpha, text) and only then draws, so the
  caller's `/proc` entries run with no dictionary open. It snaps the
  roll's offset to a whole device pixel through the current
  transformation: the one place a library word looks at device space,
  because shimmer is a property of pixels.

### Why a stack of lines is not a list of boxes

Everything else that lays out returns boxes. `textflow` (#34) returns
lines, which are dictionaries with a `/Box` in them, because a box does
not say what was decided: the size and the tracking. An author given
boxes would call `fitface` on each to get the size back, and `fitface`
takes a capital as 0.72 of the size for every face, where a Helvetica
capital is 0.69 and a Courier one 0.66: the type would come out up to a
tenth smaller than the box that was measured for it. So a line carries
its text, face, size and tracking, and the words that use one
(`showline`, `placeline`, `kinetic`) need nothing repeated. It is a
value, computed from its operands and kept nowhere, like a motion's
dictionary.

`fitface`, `showin`, `placetext` and `textlayout` keep their 0.72.
Measuring there would be more exact and would move the type of every
film already made; `capheight` gives the measured height to who wants it.

`/Track` is a number the caller computes, as `/Draw` and `/Grow` are, so
tracking out is that number changing. Rejected: a motion named
`/track-out` (a motion places a finished drawing and cannot reach the
letters in it, so the name would work in `kinetic` and nowhere else, and
would fix the two trackings and the time); `/Track` for `showin`,
`placetext` and `fitface` (a line of one item says it once, where they
would each have to be told, and one forgotten puts the line off centre);
and a word that runs a procedure with every `show` tracked (it would have
to redefine `show` and `stringwidth` for code it did not write).

**Vertical type is two things.** A line turned to run up the side of the
frame is an option of the stack, `/Turn 90` or `-90`, because the box an
author has is the one on the page: the stack is laid out along it and
every line's `/Box` is again a box on the page, so what hangs on a line
needs no turned coordinates. Upright letters one over the other are
already a `textflow` of letters, and stay a recipe. Rejected: a word that
runs a procedure in a turned box (`within` and `90 rotate` do that in one
line, and it leaves the author working out where things came out);
`/Turn` on `within` (it clips, and a letter's descender or its motion
hangs outside its box); an option for stacked letters (it would only
split the string, and the author wants the lines one by one anyway); and
other angles (what fits a box at 8 degrees is a different question, and
`rotate` answers the usual one, a finished block tilted).

**Outline type is a state of the letter, not another drawing.** `/Outline`
is the thickness and `/Fill` how far the inside has filled, both numbers
the caller computes. The outline is centred on the letter's edge and thins
to nothing as the inside fills by opacity, which is what lets it be a
state: hollow and filled type have the same box, spacing and motion, and
nothing thickens or steps when plain type takes over at 1. It thins late
(by 1 - u²), or a light face would dim before it filled. The price is that
hollow type reaches half a thickness past the filled letter. Rejected: an
outline inside the edge, which has the filled letter's size (in two blind
reviews the reviewer preferred the centred one at every shape: inside a
heavy M or W the points of its corners run into the letter's far edge, and
cut short they look chopped); a word `showoutline` (it would need the tracking, the place and
the motion that a line and `kinetic` have); a motion (as with tracking, it
cannot reach the letters, and the outline is where type rests, not how it
arrives); and one number, the outline growing inward until the letter is
full (how far that is depends on the heaviest stem of the face, so the
last part of the tween would do nothing in one face and stop short in
another).

## What was deliberately not built

- **A scene graph or retained objects.** See idea 2: measuring the
  drawing gave the benefits without the model.
- **`introduce`, `compare`, `explain` operators.** The brief suggested a
  storytelling library. The intents are real, but as operators they
  would fix a layout and a pacing that every film wants to choose. They
  are instead a chapter of the skill (`storytelling.md`): each intent is
  five to fifteen lines of the existing words, shown and tested.
- **A separate camera library.** `lookat` plus interpolated boxes covered
  every camera move the productions needed. Parallax (#15) is one core
  word beside `camera`, not a camera object: `camera` notes what it set,
  and `p { ... } parallax` right under it redraws the view for a nearer
  or farther layer, so there is still no rig to build or hold.
- **Words for what stays across storyboard beats** (#33). A transition
  between beats is an entry of the storyboard. An element carried over it,
  and a section heading or lower third that lives as long as its beat, are
  existing words on the film's clock, drawn after the beats: the next
  beat's start and this one's end are the transition's two times, and `/name beatspan in
  out { } onstage` overlaps two headings by exactly the transition
  (`storytelling.md`, "Carry something across the beats"). Rejected: a
  `crossbeat` (a second way to write the transition); a transition that
  keeps the later beats' times (the beat before it made longer by as much
  says that, in the list where the times are); a `carry` word taking a
  place for each beat (it would own the clock and the easing of a
  `keyframes` track); a heading word (one line already, and it would fix a
  look); and a word for a beat less half of each transition (how-it-works
  works that out by hand for its headings; the overlapping spans make it
  unnecessary).
- **Auto-layout of graphs.** Explainers want deliberate layouts, and
  grids of boxes give them. A layered-graph layout is on the roadmap for
  data-driven diagrams.
- **An equation layout engine.** PSCat's mathkit already sets a TeX
  subset as paths, which `trimpath` and motions animate. For the lines
  an explainer needs, run lists (`showruns`, `showrun`, `runbox`) set
  mixed type and bring it in term by term; they were added after the
  maths film's author wrote a fifty-line typesetter by hand. One
  equation *becoming* another is `morphruns`: idea 2 again, in one
  dimension. Nothing is an object between frames; the word lays out
  both lines, pairs their terms (by content in order, or by an `/as`
  tag written in the line itself) and draws each term at its place
  for the progress the caller gives. Rejected: a diff that keeps order
  (it cannot let a term cross the equals sign), and pairing by index
  arrays beside the lines (they are miscounted and drift when a line
  is edited).
  Displayed formulas join the same model as a run form, `[/tex (TeX)]`:
  a term set by mathkit at the current size, measured with its
  `mkmetrics` and drawn with its `mkpath`, so fractions, radicals and
  sums slide and pair like any other term (#31). The author splits a
  formula into terms, as a line of text is split; mathkit's layout is
  clean and seeded by the term, so a term does not change as it moves.
  A malformed formula is found before any dictionary opens: each public
  run word lays its formulas out once first and raises mathkit's own
  error. Rejected: splitting one TeX string into atoms in psanim (it
  needs mathkit's atom boxes, which mathkit does not return); and
  adding TeX's spacing round every term automatically (whether a `-` is
  a sign or an operation depends on the neighbours the term no longer
  has, so `({}={})` is written where it is meant).

## How it was arrived at

By use. The libraries were drafted from the first gallery's friction
reports, exercised on small test films, documented, and then given to
fresh agents with only the skill and a brief for an ambitious film each,
with a required friction report. Their reports changed the libraries and
the skill; the evaluation lists what changed and what the experiment
measured.

## Components (added for 0.2)

A movie can be built from parts written on their own (`component`,
`instance`, `place`). The constraints above still hold: there is no scene
graph, nothing owns a clock, and a box is a plain array. A component is
not an object with bounds: it is a movie whose scene is called, at a time
the host computes, inside `fitted`.

What makes a component more than a procedure is isolation:

- **Names.** Each instance gets a dictionary, open while its setup and
  scene run. This is the one place the prelude opens a dictionary around
  code it did not write, and it is the point: that dictionary is the
  component's namespace, not one left around a caller's procedure.
  Libraries always load into userdict, whoever calls `use`.
- **Clock, seed, parameters.** A native stack of component frames
  (`Ctx::comps`) makes `globaltime`, `duration`, `globally`, `movieseed`,
  the noise words and `param` answer for the innermost component. Signals
  and events stay on the movie's clock: they come from outside.
- **Library state.** Libraries that change a shared dictionary (pkstage's
  `theme`, pkchart's current plot) do it through `.mine`, which inside a
  component gives a private copy made on first use.

- **What it publishes** (#74). The one way out of the namespace:
  `/Publish` in the declaration, read with `componentvalue`. Films had
  copied a celebration's burst times, or read a printer's plan with a debug
  copy and typed the numbers in. The dictionary is in the declaration
  because it is a promise, like /Size: a name that is not there cannot be
  read, so an entry can still change everything else. A value is copied
  when setup ends and again at each read, so a film that sorts or scales
  what it got changes nothing inside. (A read-only reference would be
  cheaper, but would turn that into an error, and some of what is
  published is what the component draws from.)
  Times are published on the component's own clock, because an instance has
  no other: where it stands in the film is said at each `place`, and it may
  be placed twice. So the conversion takes `place`'s own dictionary. A word
  of its own for the conversion was not needed, and publishing lengths was
  avoided (a length is not moved by /At): a part that lasts publishes
  `[start end]`. Rejected names: `published`, `componentmarks` (not only
  marks), `instancevalue` (the neighbours are `componentduration` and
  `componentsize`), `placedtimes` (the second word), /Exports and /Outputs
  for the key. A key per value in the declaration (/Marks, /Bursts) was
  rejected because every new one would be vocabulary. Also rejected:
  reading any name of the namespace (a debugger, not a contract).
  What an entry publishes (#789) is what a film answers with a sound, a
  caption or a cut, and no more. `/Finish` is one word for one moment, in
  every entry that comes to an end of its own (`/progress`, `/odometer`,
  `/turing`), and null when it does not get there; the others are named for
  what is seen (`/Results`, `/Failures`, `/Runs`, `/Changes`, `/Stamps`).
  What did not happen is left out of a list, so every time in it is one
  where the picture changes. Rejected: `/Halt` (`/turing` has a parameter of
  that name, the halting state), `/Stages` (`/pipeline`'s names), `/Fails`
  (`/testdots`' positions), a `/Finish` for the entries whose list ends with
  it, and every flap of `/splitflap` or carry of `/odometer` (hundreds of
  times, where a film wants the start and the end).

- **Unknown keys are errors** (#788) in the options of `place`,
  `instance` and `componentvalue` and in a component's declaration, with
  the keys there are. No piece, template or doc fence passed one, so an
  error costs nothing that a `check` note would have spared, and a note is
  not seen by someone who only renders. The options of `playlist` and of
  its scenes, and the values that are one of a few names (/Before, /After,
  /Orientation, /Clock), followed for the same reason (#793). The names
  inside /Params are never an error: the showcase hands every visualizer
  the same /Text and /Aspect and each reads what it knows, and a `param`
  may be read as late as the scene. `check` has a note for a near miss
  only: not read by any component given it, and a letter or a capital from
  a name that was read and not given. No film, widget or doc fence in the
  tree raises one, and a test keeps it so.
  `componentduration` given `place`'s options is an error too, not
  the part's end: a word called duration that answers with a time on the
  film's clock would be read wrongly.

Rejected: running each instance in its own interpreter (cost, and the
drawing must land in the host's page); a `/Params` key in the declaration
(the movie's own `param` defaults already say it, and keep a component
file runnable on its own).

## Particles (added for 0.2)

`spec proc particles` is in the core, not a library. It is a time
primitive of the same kind as `wiggle` and `keyframes`: it reads the
clock of the current scope and the seed of the current component, and
needs nothing from a theme or a box. Its names all begin `particle`, so
it adds no likely collision to a movie's namespace.

Purity is kept the way the rest of the engine keeps it, by computing
instead of remembering. A particle's birth time, place, velocity and
life come from its emitter and `hash01` of its key; its state at time t
is the closed form for gravity, linear drag and a steady wind, or, when
a gust varies over time, a walk through cells of a grid anchored at time
0 (the gust is constant over each cell, and each cell is integrated
exactly). Either way the answer depends on the birth and t alone, so
frames still render in any order. Only particles that can be alive are
visited, so cost follows what is on screen, not how long the film has
run. `/Period` makes continuous emission and the noise forces repeat, for
loops.

The split follows the time scopes: the native half computes every live
particle and keeps them on a stack in `Ctx`; the prelude's loop calls the
author's procedure once per particle inside `gsave`, with the origin at
the particle and the caller's stack; `particleage`, `particleu`,
`particlevel`, `particlekey` and the rest read the current particle the
way `now` reads the clock. No dictionary is opened around the procedure,
and no per-particle dictionary is allocated. `particletrail` hands back
the particle's own recent track as the current path, from the same
closed form, so streaks and comet tails need no history either. The
prelude records the matrix the procedure starts with (the caller's, moved
to the particle), and the trail is carried from there into whatever space
the procedure has made by the time it asks, so a `rotate` or `scale`
inside the procedure does not bend it.

With `/Period`, a periodic emitter's keys are its slots', the same every
lap, which is what makes the loop close. A particle whose `/Life` is
longer than the period is therefore the same particle as the one a period
older and has its key and its flight; it cannot be both distinct and
periodic. (Snow that crosses the screen in a short loop is the usual
case; it is documented, not fixed.)

Rejected: a dictionary per particle passed to the procedure (allocation
for every particle on every frame, and an invitation to `begin` it);
simulating in `step` (stateful movies render on one thread and cannot
seek); noise forces evaluated at every step of every particle (done that
way, the gust alone doubled the frame time of 10,000 particles; it is
now worked out once per cell per frame, and `/Sway` gives each particle
its own wandering as an offset, in closed form).

## Playlists (added for 0.2)

A playlist (`playlist`, `playlistduration`, `weektime`) is a component whose
scene plays other scenes in turn, for signage. It follows the same
constraints: no scene graph, nothing owns a clock, a frame is a function of
time.

- **It reuses the reel.** Each frame builds the reel for the round it is in
  and plays it, so the transitions (the `transitions` dictionary, including a
  program's own), the clips' clocks and the validation are the reel's. What
  is new is only the loop: the reel is padded with the next round's first
  scene as a last clip and played from the length of the last hand-over in,
  so at the wrap both copies of the first scene are at the same moment.
- **Scenes are components, placed by `place`**, each over its own ground so
  a transition works as in a reel. A playlist is itself registered as a
  component, so it is placed, timed, and nested like any other.
- **Time of day is data, never the wall clock.** A playlist knows /Day and
  /Time at its own time 0 (the movie takes them from `param`) and `weektime`
  is that plus its clock. A frame stays a pure function of time. A live host
  can instead set a `weektime` signal (/Clock /signal).
- **Schedules are per round.** Which scenes are on the list is chosen when a
  round starts, so a scene is never cut off and the hand-over always goes to
  a scene that will play. Finding the round that contains a time without
  playing the rounds before it is native (`src/playlist.rs`: a stretch of
  rounds with one set is skipped arithmetically, so a render of a long run
  costs the same per frame). Rejected: a fixed-length round with a substitute
  scene for each one that is off the list (a scene could then never be left
  out, only replaced).
- **The week loops without a cut (#83).** Rounds laid end to end from time
  0 do not divide a week, so the round under way at the wrap used to be cut
  off. A scheduled list whose loop is whole weeks now starts its rounds again
  every week and fits the week's last round to the wrap: the last scene
  whose hand-over fits with at least half its hold left is held until that
  hand-over ends at the wrap, and hands over to the week's first scene,
  whose clock is set to where the first round has it. Half a hold keeps a
  scene from flashing past: fitting whichever scene's hand-over fits last
  could leave it no hold at all, seen only inside its two transitions. The first round is left exactly as it was
  (it still has itself before it), so every round before the last of the
  week, and every film shorter than a week, is unchanged. Rejected:
  stretching every round of the week by a little (every frame of every
  scheduled film would move), and making the first round follow the week's
  last (its first scene's clock would change for every film).
- **A repeated scene may go on (`/Continue true`).** A scene listed twice in
  a round restarts by default, as clips in a reel do; the option on the
  later entry shifts its clock to where the same scene's last entry before
  it in the round left off. It is per round and per entry, so a schedule that
  drops the earlier entry leaves the later one starting at 0, and a frame is
  still a function of its time. "Continue" resumes; it does not run the scene
  while it is off screen (a clock tile reads `weektime` for that).
- **Legible type is the existing type floor.** `check` already measures the
  em of every string it sees held on screen; a room's rule (signage.md, "Text
  for a room") is a floor in canvas units, so a signage movie declares it as
  `/TypeFloor` and gets the warning, rather than a new key for viewing
  distance and screen size.
- **The list is PostScript data in a file**, read like a component file: no
  parser to write or to disagree with the language, typed `/Params`, comments,
  the same read roots. A line-oriented format would have needed its own quoting.
- **No library word owns a clock**: `weektime` is read, not driven; a scene
  that shows a clock owns none.

## Dashboards (added for 0.2)

Telemetry panels follow the same rules. The pkchart words (`stattile`,
`dial`, `horizon`, `sparkline`, `heatmap`) take numbers and a box; none
reads a signal or a clock. Data reaches a movie only from the host:
signals, which now have a past (`signalago`, `signalseries`,
`signalbetween`) so a pure frame can draw a window of history, and which
a live host feeds with `Movie::record_signal` so the same movie works on
a wall display. The ready-made panels are catalog entries that read
their signal by name. A recorded day and a live feed are the same thing
to the movie; a gallery piece names its recording with a
`% Signals: day.csv` line that the gallery scripts and the docs test pass
as `--signals`.

Two choices keep a dashboard steady. A window of history is read on a
grid fixed in time, not at instants that slide with `now`, so peaks do
not shimmer. And a moving axis cross-fades between the round tick sets
either side of its ideal step (`fadeticks`, `plotaxes /Fade`), instead of
re-picking ticks and jumping.

Rejected: a declaration key naming the movie's data file (the host
should decide where data comes from, and a browser host has no files);
an accumulating history inside the movie (state between frames; a host
recording is the explicit place for it).

## Names at line ends and a tracer (added for #105)

Reviewers marked down lines with no name and legends the eye has to
travel to, and authors placed names by hand with `plotpoint`, which
leaves the author to keep names that end close together from
overlapping.

- **One call names every line.** Keeping names apart needs all of them at
  once, so `serieslabels` takes the list of lines and the list of names,
  in the forms `plotline` and `seriesline` already take. Line i's colour
  is `chartroles i get` unless `/Roles` says otherwise, so the name and
  the line agree without a legend.
- **Moved apart by least squares, keeping order.** The names' heights are
  fitted by pool-adjacent-violators on `y - k gap`, then clamped to the
  frame. That moves each name as little as possible and, while the ends
  keep their order, moves the names continuously with them, so they
  slide rather than hop. Where two ends cross, the two names trade places
  by a whole gap in one frame: no rule that keeps names from overlapping
  can avoid it. That happens when names ride the drawn ends (`/Ride
  true`) and lines cross, and also with the default if the final ends
  are animated past each other. The default, a name fading in at its
  line's end as the line completes, avoids it for fixed data. When more
  names end together than fit in the frame's height, the gap shrinks
  evenly so they stay inside.
- **The drawn end is found on the path that is stroked.** `/Draw u` is the
  number given to `0 u trimpath`, which measures canvas arc length, so the
  word builds the same path and trims it; reading the data at a fraction
  of x would put the name off the pen. `/X x` serves lines drawn up to
  the same data x (clipped there), where all the ends share one x.
- **No clock, no procedure.** Both words take numbers the caller computes
  (`/Draw`, `/X`, the tracer's x), and neither runs a caller's procedure.
- **A failure leaves nothing behind.** Each word does everything that can
  fail (reading the data, roles, fonts, formatting) before it draws, and
  runs under `.guarded`, which ends any dictionary it began and raises the
  error again as from the word. A message of the library's own (`raise`)
  passes through as it is. A caller that stops the error finds the
  dictionary stack and the graphics state as they were. Empty lines are
  skipped, a line of no length drawn in part is its start, and `lineat`
  refuses no points or x going back with a rangecheck.
- **The tracer reads what it writes.** `lineat` reads a line straight
  between its points. With `/XDecimals` the tracer's value is read at x as
  written, so a moving dot never shows a year beside another year's value.

Rejected: a legend word (the problem being solved); a label per
`plotline` call (it cannot see its neighbours); a force layout (its
result depends on an iteration count, and it does not guarantee the
gap).

## Bars of parts, counted cells and a ruler (added for #35)

- **A bar of parts is a value that is an array.** `bars` and `hbars` take
  `[ [a b c] ... ]` where they took `[ v ... ]`, and `/Stack true` puts the
  parts end to end. `between` already moved nested arrays, so a chart of
  parts animates as a flat one does. One inner array is one bar, as one
  number was: `/Dim`, `/Accent`, `/Names` and `/Ranks` keep their meaning,
  and only `/Roles` goes by part, because parts are what colour has to
  tell apart. Flat values run the code they always ran.
- **A stack grows as one bar.** Each part growing in its own window would
  show sums that are nowhere in the data. The gap between two parts comes
  off the inner end of the outer one, so a part's outer end is the running
  sum to the pixel.
- **The colours of parts are not `chartroles`.** Its fourth and fifth roles
  are /good and /bad, which say something, and /good is /accent in the
  terminal theme. Parts take /muted fourth.
- **`plotregion`, not a spotlight that knows data.** `spotlight` lives in
  pkstage, which knows no charts. A word that turns a range of the data
  into a box serves `spotlight`, `lookat`, `circled` and `note` alike.
- **A waffle rounds the running sum.** A boundary between two values is
  their sum so far, rounded to a cell. The cells come to the right total
  whatever the values, and a boundary moves only as the data moves. The
  largest-remainder rule is nearer for some single values, but the odd cell
  jumps from one value to another as remainders pass each other, which is
  seen as a flicker in a value that is not changing. A waffle too full, or
  a value below zero, is an error: a chart that draws 100 cells for 110
  says something false.
- **A ruler is a word, not a plot frame.** Setting a frame to draw a scale
  under a diagram would take the frame away from the chart beside it. It
  draws inside its box, so it can be laid out like any other piece.

Rejected: words for each form (`stackedbars`, `groupedbars`); values by
series, `[ [a over the bars] [b over the bars] ]`, which reads well for
lines but makes `/Names` and `/Ranks` index something else; a number
beside each waffle name (it would be the count, or the value, and they
differ).

## Log scales (added for #35)

- **The range carries its scale**: `[1 1000 /log]`. A plot's geometry is
  its box and its two ranges, so the scale belongs there, and one form
  serves `plotframe`, `ruler`, and the `/Range` of `heatmap` and `barcues`,
  which has to work above `animation`, where there is no plot frame. A
  word that takes a range and has no log scale refuses it by name.
- **Straight is straight on the picture.** `plotline` draws a straight
  segment between two points, so `lineat` and `tracer` read by even ratios
  on a log axis: the dot is on the line and its number is where the axis
  says. `seriesline` spreads its values evenly across the frame, so on a
  log x axis they stand at even ratios of x.
- **No bars.** A bar is read by its length from zero, and a log axis has
  none: the same two values look near or far with the axis's low end. The
  error names the words that mark a position. `plotarea` stays, since it
  closes a path and draws nothing itself, as it does over a cut linear axis.
- **Zero and below stop the film**, with the word and the value, before the
  word has drawn anything. A gap would say that there was no data.
- **Ticks by how many decades are shown**, each set's opacity a continuous
  function of it: round linear steps under about 0.8 of a decade, then 1 2
  5, the decades, every second, every fourth. Each set holds the one above
  it, so while a range moves ticks only come and go between those that
  stay. The unnumbered lines at 2 to 9 are what tells a reader that the
  axis is a log one.
- **A moving range tweens the exponent**, which is one line of PostScript.
  Teaching `between` to see `/log` in an array would give a core word a
  meaning that only one library knows.

Rejected: `/YLog true` on `plotaxes` (axes are optional, and drawing one
would move the marks); options on `plotframe` (`ruler`, `heatmap` and
`barcues` would each need a key of their own); a word for each combination
(`semilogy`, `loglog`); exponents as the range, `[0 3 /log]` (read as 0 to
3); a bar from the frame's low end.

## Writing over time (added for #12)

Chalk Proof and Chalk Lecture each split a path into strokes, measured
them and timed them by hand. `capture` and three keys of `paintplan` are
that code.

- **`capture` gives data, not procedures.** A stroke is a dictionary with
  its path, its length and its two ends, so an author can reorder the
  strokes, join two lists or slow one down before the plan takes them, and
  no frame has to measure a path again.
- **It takes the path.** `strokepath` and `trimpath` leave a path to paint.
  This one is for later, and a path left behind would be captured again
  with the next word.
- **Its lengths do not know the output's scale.** `pathlength` cuts a curve
  by the pixel, which is right for drawing and wrong for a clock: the same
  film at half size would keep some strokes a step earlier. `capture` cuts
  every curve into the same 200 chords.
- **An option of `paintplan`, not a scheduler of its own.** A plan already
  keeps, regrows, seeds and caches strokes. `/Write` only says that one
  entry stands for many, and `/Speed` that their times come from their
  lengths. `k` goes on counting strokes, so a plan without `/Write` has the
  seeds and cache keys it had; errors name the entry the author wrote.
- **A number in the list is a pause**, as a number is a gap in `textflow`.
  It is the whole gap, not added to the lift, so what is written is what is
  seen. An entry without `/At` follows the one before: that is what makes
  a pause mean anything, and a changed word move all that comes after it.
- **A stroke's ends are `/First` and `/Last`**, points: `/From` and `/To`
  are fractions along a stroke in the same chapter (dry media).
- **No stroke takes less than a frame** at 25 a second or more,
  `/Least 0.04`: at 0.01 a dot
  began and ended between two frames and came up under a lifted pen, which
  a blind viewer noticed. It is a time and not a length, as Chalk Proof's
  was, so it holds in any units.
- **A lift may grow with the way.** One time for every lift suits lettering
  and makes a pen cross a drawing in three frames, which a blind viewer
  called a teleport. `/Lift [s v]` adds the distance at v, as Chalk Lecture
  did by hand; `capture` already knows both ends.
- **`/End` in the plan, not a word.** `storylength`, `reelduration` and
  `creditsduration` are words because their lists are not kept. A plan is,
  and `plan /Strokes get` was already how it is read.
- **`paintpen` beside `painttip`.** `painttip` is `false` between strokes,
  which is right for a brush and makes a pen blink at every lift. The pen
  rests where it stopped and leaves in time to arrive as the next stroke
  starts: drifting through a two second pause looks like a machine.

Rejected: a `written` word that runs a painter for each stroke, as the
issue first had it (`/Paint` in a plan is that painter); `/Pause` and
`/After` as keys (`/After` says something else in `place`); speeds and
lifts that carry over from the entry before (an entry would mean
something else when moved); `/Strokes` for `/Write` (a plan's own
`/Strokes` is every stroke); `pathstrokes` and `penstrokes` for `capture`.

## Physics (added for #310)

`pkphysics` gives balls that fall, bounce off pins and walls, knock into
each other, rest and drop into pockets: a Galton board, a pachinko
machine (#311), a tray of balls. Collisions have no closed form, so unlike
particles this is a simulation, and it lives where simulations live, in a
`step` movie. The split follows pkmotion and pkcode, with one rule added:
**the native half keeps no simulation state.**

- **Native (`src/physics.rs`): the step.** Integration, contacts with
  pins, walls and other balls, sleep, pockets and bounds. A board of 150
  pins and 50 balls is about 40 microseconds a tick natively; the same
  rules in PostScript would be the 30 to 45 microseconds per particle per
  tick that modes.md budgets for a flock, far past a widget's frame. The
  step uses only `+ - * /` and `sqrt` on `f64`, visits balls, pins and
  pairs in a fixed order (pairs by a sweep along x, sorted by position
  then index; no hash map), and picks a fixed normal when two centres
  coincide. So it gives the same bits natively and in the wasm engine,
  which `tests/physics.rs` and `scripts/wasm_smoke.mjs` check against one
  golden file.
- **PostScript (`lib/pkphysics.ps`): the world and its reading.** A world
  is a plain dictionary the movie keeps: its balls as records
  `[x y vx vy id rest]`, its clock, the part of a step left over, each
  pin's last hit and each pocket's count. `worldstep` hands the moving
  parts to the native step and puts back what it returns. Because the
  state is PostScript data, the engine's own `save` and `restore`
  checkpoint it, roll it back for a seek and keep a frame from changing
  it, with no engine change; a checkpoint costs nothing measurable.
- **The fixed part is compiled once and found by its contents.** The
  pins, walls, pockets, a grid over them and the rules never change after
  `worldnew`, so they are kept natively (`Ctx::worlds`) under a
  fingerprint and compared in full. A rollback to before the world was
  made, and the world made again, finds the same entry; nothing native
  can disagree with the PostScript state after a rollback.
- **Events are kept for the scene as ages and counts.** `step` runs more
  often than the scene, so a per-step event list would be gone before a
  frame drew it. `worldevents` gives the last step's events to `step`, for
  what must count each one (a score, a payout); each pin's last hit and
  each pocket's count and last entry are kept in the world, which the
  scene reads (`worldpinage`, `worldpocketcount`) to flash a pin or fill a
  bin.
- **No word draws or reads the clock.** `worldstep` takes the seconds to
  advance (`dt` in `step`); the world's time is its own. The names all
  begin `world` (with the constructor `worldnew`, not `world`, which a
  movie would want for its own variable), as the particle words all begin
  `particle`.
- **Contacts are tuned for what the boards need.** A contact that only
  grazes a wall does not bounce, so a ball runs round an arc of segments
  without hopping; a ball pushed across a wall's line in a piece (squeezed
  between a pin and the wall) goes back to the side it came from, the
  walls are resolved once more after the balls, and last a centre whose
  move in a piece crosses a wall, ends included, is put back where the
  piece began, so however hard a deep heap presses (a test pours 600
  balls under triple gravity) no ball gets through a floor or out at a
  corner; a step is cut so that no ball moves more than half its
  radius a piece. Friction acts in collisions; a resting ball rolls (a
  drag, no static hold), so it rolls off the top of a pin and comes to
  rest on a floor.

Rejected: keeping the balls in Rust and snapshotting them at every
checkpoint and around every frame (an engine change for one library, and
a handle in PostScript that a rollback can leave pointing at the wrong
state); a ball per dictionary (allocation, and an invitation to `begin`
one); stacking all 200 Galton balls physically in their bins (the
example counts them into pockets and draws the stacks, which is exact and
cheap). Added for #357: sensor pockets (`[x y w h /pass]`), which count an entry
and let the ball go on, in the same index space as pockets so the same
words read them; pocket entry tested along each piece's move, so a fast
ball cannot step over a thin pocket; and `worldremove` and
`worldpocketclear`, native like the step, which wake the remaining balls
so nothing is left resting on a ball that is gone. Not yet built:
spinning balls, a radius per ball, moving pins or flippers.

## Pachinko games (added for #363)

`pkpachinko` is a different kind of library: not words for a film but a
toolkit for one kind of program, a pachinko game to play, so that an agent
can make its own board, art and rules in a short program. The pachinko
widget (#311) took about 475 lines and several review rounds, most of it
plumbing every game needs and gets wrong in the same places: the knob's
press, hold and stream, the launch, payouts that fly from the pocket, the
tray and its feeder, the ball count, and the condition under which the
board may sleep. That is the library; the widget was rebuilt on it and
drew the same pixels (3673 frames over five sessions, byte for byte),
and it is now the board, the reels and the jackpot. One fix followed
(Codex): the reel strip drew one symbol too few while a reel turned, so
a strip of the window's top stayed blank; it now draws the symbol coming
in.

- **A machine is a plain dictionary, kept by `step`,** as a pkphysics
  world is, so checkpoints, seeks and rollbacks need nothing new. Its
  state is capitalised keys a game reads (`/Hand`, `/World`, `/Level`).
- **The board is data; the game is hooks; the look is a skin.** The board
  (nails, spinners, bumpers, walls with a drawing style, pockets with a
  role, a pay and a cup) is given once to `pachinkonew`. The game's logic
  is in hooks the library calls from `step` with the events it saw
  (`/OnPin`, `/OnPocket`, `/OnTick`) and a `/Busy` question. The drawing
  is a fixed order of skin slots, each replaceable, with a palette for
  the defaults: a theme is a palette, a new look replaces slots.
- **Hooks and skin procedures run with no dictionary open,** given the
  machine on the stack, as the rule for library words that run a
  caller's procedure says. The library's own temporaries live in the
  machine or in private dictionaries, never in the movie's, and a hook
  that fails leaves the dictionary stack as the caller had it (tested).
  A skin slot or a reel's procedure that fails under a `stopped` leaves
  none of the library's gsaves or clips in force, which holds for every
  library word that runs a caller's procedure (#700, tested).
- **It reads the clock and draws,** which the other libraries do not
  (decision 10). A game loop is a `step` movie's whole program: `now`,
  `frame` and `dt` are the game's time, and a machine is not placed under
  a time scope. What stays true is sleep: the library says `stepsettled`
  only from its own state and the game's `/Busy`, and the default skin
  reads the clock in the scene only while something moves, so a board at
  rest is a still picture. Ambient motion uses the world's clock
  (`/Time`), which stops while the machine sleeps.
- **Conventions instead of options.** One mode name, `/jackpot`, lights
  the default skin's lamps and banner; the standard 300 by 420 frame is
  built in, and `/Frame false` hands the whole board to the game.

`worldcountin` (balls in a box) went into pkphysics with it, for a tray's
fill, a lane or a crowd round a target (#362). Rejected: hooks that
receive a dictionary to `begin` (the rule above); a skin as a list of
draw calls the game orders itself (the order is where the default look
lives, and a game that needs another can replace a slot); a reel strip
of any number of reels (three is what the reach logic means).

## Soft and ragged edges (added for #32)

A clip cuts hard, and every reveal built on one (`spotlight`, the wipes,
a wash shown behind a moving rectangle) read as a scanner. One native
answers all of them: `spec proc softclip` paints the current path on a
layer of its own (under `initclip`, so an outer clip is not feathered),
keeps its coverage as a mask, softens it, and puts the body's layer down
through it. The body runs as `blurred`'s does: operands taken first, no
dictionary open, refused inside a PSCat group.

- **Feather** is a blur of the mask (three box passes), so the ramp is
  centred on the path: a half at the edge.
- **Ragged** reads the mask at a displaced point rather than
  thresholding it, so it is pointwise: masks that tile the canvas still
  tile once each is moved. With no feather a mask of whole pixels stays
  whole pixels, which is what lets a persistent canvas reveal a wash in
  slivers (Heron) without a seam. A threshold would erase a thin sliver.
- **The noise is fixed to the canvas** (integer hashing, plain
  arithmetic, so native and wasm agree), and separable: the shift
  across depends on the row only, the shift down on the column only. An
  upright or level front then keeps its shape as it travels; a 2-D
  noise made the edge crawl, which a blind review caught.
- A motion's wipe does not need the mask: `/feather` is an analytic ramp
  in the placement, over the box widened by the feather, so the wipe is
  gone at 0 and whole at 1 and the rest pose is drawn directly as
  before. `spotlight` takes a dictionary instead of a number for its
  soft form, and the soft wipes are new transitions, so every existing
  film renders byte for byte as it did.

Rejected: new built-in motions (`motionnames` feeds a catalogue page laid
out for the current count), and feathering the clip in force (it would
feather the frame a film is clipped to as well).

## Beats of a real track (added for #193)

Decision D4 of the audio epic (#189): no second family of tempo words.
`tempo` takes an event track's name where it takes a bpm, and `countnow`,
`kick` and `counts` answer from it. One word is new, `eventtime`.

- **A number is what it always was.** The prelude's arithmetic for
  `120 tempo` is the same tokens in the same order; the track is a branch
  beside it, and native, since it searches and interpolates.
- **`eventtime` counts from 0,** so its k is `countnow`'s whole part and
  `eventcount` is the next event's number. "Never" is a million, as
  `sinceevent`'s "never yet" is: a wait for a beat that does not come
  never ends, with no case to write. A negative k is long ago, not an
  error, because `countnow floor cvi 1 sub` is one before the second
  beat.
- **It answers in the movie's time, not the scope's.** An answer that
  followed the scope would read the clock, could not be asked in setup,
  and would not be what `signalat` takes. `globally` runs a body on the
  clock it is on.
- **The count runs past the ends, the kick does not.** A count is a
  position (a scroll, a turn), and one that stopped would jam what it
  drives. A kick says a beat happened, and none did. The price is a live
  track: the count guesses until the next beat comes, and a late one sets
  it back. Holding at the next whole number instead would stop every
  film's count one beat after its music.
- **`counts` is one length.** A storyboard adds and subtracts lengths, so
  a `4 counts` that depended on where it was asked would not add up. The
  rule that lands on the music is `eventtime`.
- **No events is no beat,** not a silent return to 120 in `countnow` and
  `kick`: a film rendered without its `--audio` stands still, which is
  seen, where one dancing to a beat that is not the music's is not.

Rejected: a tempo map as an array (the event track is one, and has a
file format); an offset for `tempo` (a track with an offset is
`--audio-offset`; a bpm with one is `delayed`); the time of the next
event as a word of its own (`/x dup eventcount eventtime`).
