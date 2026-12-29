# psanim vocabulary

Generated from `crates/psanim/src/api.rs` by `scripts/gen_reference.sh`. Do not edit by hand.

Stack effects read left to right, topmost operand last, as in the PostScript Language Reference: `a b /name  tween  u` takes three operands and leaves one.

Easings (for `ease`, `tween`, `keyframes`): linear smooth smoother quad-in quad-out quad-inout cubic-in cubic-out cubic-inout quart-in quart-out quart-inout quint-in quint-out quint-inout sine-in sine-out sine-inout expo-in expo-out expo-inout circ-in circ-out circ-inout back-in back-out back-inout elastic-in elastic-out elastic-inout bounce-in bounce-out bounce-inout spring hold

Transitions (for `reel` and `storyboard`): cut dissolve dip wipe-left wipe-right wipe-up wipe-down softwipe-left softwipe-right softwipe-up softwipe-down iris push-left push-right zoom

## Declaring the movie

### `animation`

`dict  animation  -`

Declare the movie. Put it before anything that takes time or draws (definitions it needs, such as a reel array for `reelduration`, may come first). Keys, all optional: /Size [w h] (canvas units, default [1280 720]), /Duration seconds (5), /FPS (30), /Seed (1), /Background [r g b] or /transparent (black), /Title, /Description, /Loop bool, /Cuts [t ...] (seconds where the movie cuts on purpose: `psanim check` does not report an abrupt change there), /Cues [ [t /name] [t /name gain] [t /name << opts >>] ... ] (sounds at times known before the film starts, such as storyboard beats, `counts` or a plan's marks, worked out above `animation`: the name and options as `sound` takes them, played at t exactly; `psanim render` mixes them, from its `--sounds` map or the built-in voices, and a widget with sound on plays them, again each loop), /TypeFloor size (the smallest em, in canvas units, the movie means to draw, such as a miniature's or a device's labels: `psanim check` reports type too small to read only under it), or [t0 t1 size ...] (that floor only in those spans of seconds, three numbers a span), /Bleed [t0 t1 ...] (spans of seconds where text crosses the canvas's edge on purpose, a camera move or a strip running off it: `psanim check` does not report it there), /Scene /name (scene), /Step /name (step), /StepRate ticks per second (FPS), /Persist bool, /MotionBlur samples, /Shutter above 0, to 1 (0.5), /Publish << /Name value ... >> (what a movie that places this one as a component may read of it with `componentvalue`: times on its own clock, or other data; or a procedure that leaves that dictionary, run once when setup ends, for values worked out after `animation`).

## The clock

### `now`

`-  now  t`

The current time in seconds, in the innermost time scope. At the top of a scene it is the movie time.

### `progress`

`-  progress  u`

How far through the current time scope's window `now` is, 0 to 1, clamped. At the top of a scene: now / duration.

### `span`

`-  span  seconds`

The length of the current time scope's window.

### `globaltime`

`-  globaltime  t`

The movie time in seconds, whatever time scopes are open.

### `frame`

`-  frame  int`

The index of what is running: in a persistent movie's scene the step being painted (at the declared FPS, whatever `--fps` it is shown at), inside `step` the tick, otherwise the frame being shown (at `fps`).

### `fps`

`-  fps  num`

The rate frames are shown at: the declared FPS, or the `--fps` the movie is rendered or shown at. The same everywhere; the rate the movie steps at is `steprate`.

### `dt`

`-  dt  seconds`

The length of one of what `frame` counts: in a persistent movie's scene one declared step, inside `step` one simulation tick, otherwise one frame shown. In setup, the `dt` the scene will see.

### `steprate`

`-  steprate  num`

The rate the movie steps at: for a persistent movie its declared FPS, whatever `--fps` it is rendered or shown at (its canvas is painted one step a declared frame), for a simulation its /StepRate (in setup too, once the step procedure is defined), otherwise the frame rate. The same in setup, the scene and the overlay. `fps` is the rate frames are shown at.

### `stepnow`

`-  stepnow  int`

The last step run at this moment: in a persistent movie's scene the step being painted (its `frame`), in its overlay the last step the kept canvas holds, in a simulation's scene the last tick applied (-1 before the first), in a pure movie the frame. In the overlay, under any `--fps`, `t stepat stepnow le` says whether the scene has painted the step that reaches t. Inside a component, the step its own clock has reached, at the movie's step rate, so a delayed, sped-up or looping instance counts its own.

### `stepat`

`t  stepat  int`

The step on which movie time t is reached: the first whose time is at or after t (a t within a millionth of a step after a step's time counts as that step's), 0 for t at or before 0. `t stepat stepnow eq` in a persistent scene is true on exactly one step for any t: the way to do something once when a time is crossed, which `now dt sub` cannot say exactly in floating point.

### `duration`

`-  duration  seconds`

The movie's length.

### `width`

`-  width  num`

The canvas width in units.

### `height`

`-  height  num`

The canvas height in units.

### `movieseed`

`-  movieseed  int`

The movie's seed.

### `turns`

`k  turns  degrees`

k whole turns spread over the current window: k * 360 * now / (the window's length). The angle for anything that must come home when a loop closes; k must be a whole number (or a whole number divided by the part's rotational symmetry). Under `delayed` (and so `staggered`, `cascade`, `echoed`) the length is the undelayed window's, so it is the undelayed angle from that much earlier and a late copy still closes the loop.

## Time of day, for clocks that show it

### `parseclock`

`(HH:MM:SS) | seconds  parseclock  seconds`

A time of day as seconds since midnight. Text is (H:MM), (H:MM:SS) or (H:MM:SS.fff), the form `--param Start=12:34:56` gives; a number is passed through, so a parameter can be either. A malformed time is an error that says what is accepted.

### `daytime`

`start /signal|null  daytime  seconds`

The time of day to show, in seconds since midnight (fractions kept, wrapped into one day). A movie is a pure function of its own time and never reads the wall clock, so the host supplies the time one of two ways. With null: `start` (seconds, or text as for `parseclock`) plus the movie time, so a render shows the clock running from the start time. With a signal name (a name, or text from `--param`): that signal's value, which a live page sets to the viewer's local seconds since midnight before each frame (`engine.setSignal("clock", s)`); `start` is then ignored.

### `clockparts`

`seconds  clockparts  h m s frac`

Split a time of day, wrapped into one day: hours 0..23, minutes and seconds 0..59 (integers) and the fraction of the second, 0 up to 1. 45296.25 gives 12 34 56 0.25.

### `fmtday`

`seconds  fmtday  string`

A time of day on the 24 hour clock as text: (07:05:09). Build other forms from `clockparts` and `zeropad`.

## Time scopes: re-basing the clock for a procedure

### `during`

`a b proc  during  -`

Run proc only while a <= now < b. Inside, now runs from 0 to b-a and progress from 0 to 1.

### `after`

`a proc  after  -`

Run proc only once now >= a. Inside, now starts from 0.

### `before`

`b proc  before  -`

Run proc only while now < b. Inside, progress runs 0 to 1 over 0..b.

### `delayed`

`d proc  delayed  -`

Run proc with its clock d seconds behind: whatever it does happens d seconds later. A pure shift: `span` and `progress` see the window shortened by d, but `turns` and `loopnoise` are the undelayed values from d seconds earlier.

### `staggered`

`i gap proc  staggered  -`

Run proc delayed by i * gap seconds: item i of a row starts gap after item i-1.

### `timescaled`

`k proc  timescaled  -`

Run proc with its clock running k times as fast (k < 1 is slow motion).

### `looped`

`period proc  looped  -`

Run proc with now wrapping to 0 every period seconds; progress runs 0 to 1 each cycle.

### `pingpong`

`period proc  pingpong  -`

Run proc with now running 0 to period, back to 0, and so on.

### `reversed`

`proc  reversed  -`

Run proc with now running backward through the current window.

### `globally`

`proc  globally  -`

Run proc with now set back to the movie time, whatever time scopes are open. For a value shared by things in different scopes (a sun that the whole film sees): `{ [ ... ] keyframes } globally`.

### `attime`

`t proc  attime  -`

Run proc with now frozen at t: a still of a moving thing.

### `timewindow`

`t dur proc  timewindow  -`

Run proc with now set to t in a window dur seconds long.

### `sequence`

`[ dur proc dur proc ... ]  sequence  -`

Play procs one after another, each for its duration, each with its own clock from 0. A proc may be given by name (/intro); `null` in place of a proc is a gap.

## Values over time

### `ease`

`x /name  ease  y`

Pass x (clamped to 0..1) through an easing curve. Names: linear smooth smoother hold spring, and quad cubic quart quint sine expo circ back elastic bounce each with -in, -out, -inout (as /cubic-out).

### `tween`

`a b /name  tween  u`

The eased progress of now from a to b: 0 before a, 1 after b. The usual way to animate anything: `1 2.5 /cubic-out tween 100 400 between`.

### `ramp`

`a b  ramp  u`

The linear progress of now from a to b, clamped to 0..1.

### `between`

`u v0 v1  between  v`

Interpolate from v0 (at u=0) to v1 (at u=1). v0 and v1 are numbers, or arrays of numbers of one length (points, colours); u is not clamped, so an overshooting easing overshoots.

### `keyframes`

`[ t v /ease /stop t v ... ]  keyframes  v`

The value at now of a track through the keys. Each key is a time and a value (number or array), optionally followed by the easing used to arrive at it, then optionally `/stop`. Holds the first value before the first key and the last after the last. The speed into a key comes from the arriving easing and the speed out from the leaving one: a key reached still moving (no easing, an -in) and left from rest (an -in or -inout), the motion going on the same way, stops it dead, and `psanim check` warns. `/stop` after a key marks such a stop as meant (`1 100 /quad-in /stop`); it changes nothing drawn.

### `keyat`

`t [ t v /ease ... ]  keyat  v`

Like keyframes, at time t instead of now.

### `clamp`

`x lo hi  clamp  y`

x limited to lo..hi.

### `fmod`

`x m  fmod  r`

x modulo m for reals, always in 0..m (PostScript's mod is integers only): the wrap-around every repeating particle needs.

### `smoothstep`

`e0 e1 x  smoothstep  u`

0 below e0, 1 above e1, a smooth S-curve between.

### `remap`

`x a b c d  remap  y`

Map x from the range a..b to the range c..d, linearly, unclamped.

### `wiggle`

`key freq amp  wiggle  v`

Smooth random motion: a value wandering in -amp..amp about freq times a second. Different keys (a number, or an array of numbers) give independent wanderings; the same key always gives the same one.

### `loopnoise`

`key radius  loopnoise  v`

Smooth random motion in -1..1 (key is a number or an array of numbers) that returns exactly to its start after the current window's length: noise sampled around a circle. A larger radius wanders more. For organic drift in a seamless loop, where wiggle would not close. Under `delayed` the length is the undelayed window's, so a late copy still closes.

### `hash01`

`key  hash01  u`

A repeatable random number in 0..1 determined by key (a number or an array of numbers) and the movie seed. Stateless: the same key gives the same value on every frame, which keeps per-particle properties from flickering.

### `smoothkeys`

`[ t v t v ... ]  smoothkeys  v`

The value at now of a smooth track through the keys (numbers, or arrays of one length: points, boxes, colours): it passes through every key without stopping or turning a corner, and starts and ends at rest. For camera paths and anything that should flow; use `keyframes` where each move should ease in and out on its own.

### `valueat`

`array x  valueat  v`

The array read at a fractional index: element x where x is whole, the linear blend of its neighbours between (clamped to the ends). For a readout that follows a table: `table people valueat 1 fmtnum show` while `people` is a tween.

### `ranks`

`[ v ... ]  ranks  [ r ... ]`

The rank of each value, 0 for the largest. Interpolating two rank arrays with `between` slides rows past each other: a bar-chart race.

### `niceticks`

`lo hi n  niceticks  [ v ... ]`

About n round numbers covering lo..hi (steps of 1, 2, 2.5 or 5 times a power of ten): tick positions for an axis.

### `fadeticks`

`lo hi n  fadeticks  [ v alpha ... ]`

Ticks for a range that is moving: about n round numbers over lo..hi from the two nice steps either side of the ideal one, each with an opacity. Ticks both steps share stay at 1; the rest cross-fade as the range grows or shrinks, so labels never jump. `plotaxes` uses it with /Fade true.

### `seriespoints`

`[ v ... ] box [lo hi]  seriespoints  [ x0 y0 x1 y1 ... ]`

A series spread evenly across a box, lo at its bottom and hi at its top, clamped to the box: points for `polypath`. A reversed range [hi lo] turns it upside down. The fast way to draw a long series.

## Particles: emitters whose particles are functions of time

### `particles`

`spec proc  particles  -`

Draw proc once for every particle alive now, with the origin moved to the particle (inside gsave) and the caller's stack; `particleage`, `particleu`, `particlevel`, `particlekey` and the rest read the particle. spec is an emitter dictionary or an array of them, all keys optional: /At [x y] or keyframes [t [x y] /ease t [x y] ...] (a moving emitter; the view's centre), /Area [w h] (scatter births over a box centred on /At), /Rate per second with /From and /To (continuous), /Bursts [t ...] each emitting /Count (50) at once, /Life seconds or [lo hi] (2), /Speed or [lo hi] (100), /Angle degrees (90, up) and /Spread degrees (360), /Shape /random /even (evenly round) /sphere (a 3-D burst seen from the side), /Gravity (downward units/s/s, or [gx gy]), /Drag (per second: speeds settle to (gravity+wind)/drag), /Wind [ax ay] (a steady force), /Gust [ax ay] with /GustFreq (a force that wanders over time, the same for every particle), /Sway [dx dy] with /SwayFreq (each particle's own wandering offset: snow, leaves, confetti), /Inherit (share of a moving emitter's velocity), /Period seconds (continuous emission and noise repeat: give the loop's length in a /Loop movie; with /Life no longer than it every particle has its own key; longer, a particle is the one born a period earlier, same key and flight), /Seed (this emitter's randomness), /Draw proc (draws this emitter's particles instead of proc). A particle's state is computed from its birth and the time alone, so frames render in any order.

### `particleage`

`-  particleage  seconds`

Inside a particles procedure: seconds since this particle was born.

### `particleu`

`-  particleu  u`

Inside a particles procedure: how far through its life the particle is, 0 at birth to 1 at death. `1 particleu sub setalpha` fades it out.

### `particlelife`

`-  particlelife  seconds`

Inside a particles procedure: how long this particle lives in all.

### `particlepos`

`-  particlepos  x y`

Inside a particles procedure: where the particle is, in the coordinates `particles` was called in (the origin is already there).

### `particlevel`

`-  particlevel  vx vy`

Inside a particles procedure: the particle's velocity, units a second. `particlevel exch atan rotate` turns to its heading.

### `particlekey`

`-  particlekey  n`

Inside a particles procedure: a whole number standing for this particle, the same on every frame: `[particlekey 1] hash01` is its own constant (a size, a colour, a spin). With /Period, keys repeat every period, which is what closes the loop: if /Life is longer than /Period, two live particles can share a key (one is the other, a period older) and fly the same path a period apart.

### `particleemitter`

`-  particleemitter  i`

Inside a particles procedure: the index of the emitter it came from, in the spec array (0 for a single dictionary).

### `particleburst`

`-  particleburst  i`

Inside a particles procedure: the index in /Bursts of the burst it came from, or -1 for continuous emission.

### `particletrail`

`seconds n  particletrail  -`

Inside a particles procedure: replace the current path with the particle's own track over the last seconds (from its birth at most), n segments, oldest first, ending at the origin: `0.2 6 particletrail stroke` is a streak. The track is where the particle was on the page, drawn in the space you are in: it stays right after a `rotate` or `scale` inside the procedure.

## Cellular automata: grids of cells that run a rule

### `cellgrid`

`cols rows opts  cellgrid  cells`

A new grid for `cellsteps`: a string of one byte per cell, row after row from the top. opts is a pattern or a dictionary: /Pattern, /Density (0.3), /Seed (the movie's). A pattern is a name (/glider /blinker /block /beacon /lwss /rpentomino /acorn /diehard /gun (Gosper's glider gun) /pulsar /single /empty, or /random: each cell alive with chance /Density, from /Seed), a picture (an array of strings, `O` or `#` alive, as LifeWiki's plaintext), RLE text ((bo$2bo$3o!)), or a list of placements [ [pattern x y] ... ] with x y the cell its centre goes on, from the top left. One pattern alone is centred. A byte is 128 and up for a live cell (128 + its age), 1 to 127 for a dead one that once lived (127 the generation it died), 0 for never alive.

### `cellsteps`

`cells cols opts n  cellsteps  cells'`

Generation n of a grid `cols` wide: the rule applied n times, natively. opts is the rule or a dictionary of /Rule and /Edge: /dead (the default: dead cells beyond the edge, where a glider becomes a block), /wrap (a torus), or /open (an open plane as near as a grid gets: a lone glider that nears the edge is taken off, as it would fly away for ever; exact while nothing else reaches the edge). A rule is a name (/life /highlife /seeds /daynight /maze /replicator /lifewithoutdeath, or /brain for Brian's Brain) or births and survivals as text ((B3/S23)). A pure function of its operands: a film asks for `now rate mul` and gets that generation however it seeks. States already computed are remembered, so the next frame's generation costs one step, not all of them, and a render's threads share them. Capped at 2048 x 2048 cells. What a call is charged depends on its operands alone, so a budget passes or fails the same frames in order, cold (`frame --at`) and on any thread: the generations since a checkpoint every 2^24 cell updates of the grid (at most about 16 million updates a call), against the budgets and about a billion updates a frame; and the generations from the grid (n x the cells, summed over the frame's calls) against about 8.6 billion a frame, which bounds what a cold seek can do.

### `cellrows`

`row rule rows  cellrows  cells`

The history of an elementary automaton: `rows` rows, the first being `row` (a grid of one row, as `cols 1 /single cellgrid` makes), each next cell bit 4l+2c+r of the rule (0 to 255: 30, 90, 110) from the three cells above it. rule may be a dictionary of /Rule and /Edge (/dead or /wrap). Live cells 255, dead 0, `cols` wide: draw it with `cellcolors` and `colorimage`.

### `cellcolors`

`cells palette frac  cellcolors  rgb`

Three bytes a cell, for `cols rows 8 [cols 0 0 rows neg 0 rows] rgb false 3 colorimage` in a unit square (row 0 at the top, square cells). palette is a dictionary of colours [r g b] or grey levels: /Alive, /Born and /Mature (a newborn cell is /Born and takes /Mature generations to become /Alive), /Trail and /Fade (a cell that dies starts at /Trail and fades over /Fade generations to /Ghost), /Ghost (where a cell once lived: /Ground unless given), /Ground. frac (0 to 1, how far the clock is to the next generation) keeps a dying cell fading smoothly between generations.

### `cellbounds`

`cells cols share  cellbounds  [x0 y0 x1 y1] | null`

The box, in cells from the top left (inclusive), of the cells that are or once were alive, counting only rows and columns that hold more than `share` of what the fullest one holds (0.2 leaves out the thin tracks of gliders that flew away; 0 counts every one); null if none ever lived. It grows as a pattern spreads, so a camera framed on it pulls back smoothly.

### `cellmask`

`rgb cols ground  cellmask  mask`

A stencil for the colours `cellcolors` made: one bit a cell, rows padded to whole bytes, set where the colour is not the ground [r g b]. As the /MaskDict of an `ImageType 3` image (/BitsPerComponent 1, /Decode [1 0]) it paints the cells and leaves the ground transparent.

### `cellcount`

`cells  cellcount  n`

How many cells of a grid are alive.

## Paths: measuring, following, drawing on, morphing

### `pathlength`

`-  pathlength  len`

The length of the current path, all subpaths together.

### `pathpoint`

`u  pathpoint  x y angle`

The point u (0..1) of the way along the current path, and the direction of travel there in degrees. Does not change the path. For moving something along a curve: `u pathpoint 3 1 roll translate rotate`.

### `trimpath`

`u0 u1  trimpath  -`

Replace the current path by the part of it between fractions u0 and u1 of its length, subpaths taken one after another. `0 u trimpath stroke` draws a path on as u goes 0 to 1.

### `trimeach`

`u0 u1  trimeach  -`

Like trimpath, but every subpath is trimmed to the same fractions of its own length, so all of them grow together.

### `resamplepath`

`n  resamplepath  array`

n points evenly spaced along the current path, as [x0 y0 x1 y1 ...], in the user space current now (y up, like every coordinate). Does not change the path.

### `resampleeach`

`n  resampleeach  [array ...]`

Like resamplepath, but every subpath on its own: n points along each, as one array per subpath, [[x0 y0 ...] [x0 y0 ...] ...]. A glyph from `true charpath` gives one array per contour, holes included, for `alignpath` and `morphpath`. Does not change the path.

### `polypath`

`array  polypath  -`

Replace the current path by the open polyline through [x0 y0 x1 y1 ...], in the current user space. Follow with closepath for a polygon. The fast way to replay geometry computed in setup: build the array once, then translate/rotate and polypath it each frame.

### `morphpath`

`arrayA arrayB u  morphpath  -`

Replace the current path by the closed polygon u of the way from A to B, two arrays from resamplepath with the same n. The points are placed in the current user space, so the transformation in force applies to them as to any path. For shapes of several contours (a glyph with holes, a word) A and B are lists of contours from resampleeach: contour k of A becomes contour k of B, and one without a partner (the other list is shorter, or its entry is []) shrinks to its centre, or grows from it; `alignpath` pairs them first.

### `alignpath`

`arrayA arrayB  alignpath  arrayB2`

B's points (from resamplepath, a closed outline) started from the place that lies closest to A's, as a new array; if B runs the other way round it is also reversed, since a morph between opposite senses collapses on the way. Morph A into the result with `morphpath` and every point travels the least, so a shape melts into the next rather than twisting. Do it once in setup for each pair you will morph, not per frame (it costs n squared). Given two lists of contours (from resampleeach, the same n) it pairs them: an outline with an outline and a hole with a hole, by position and size, each pair turned as above; the result lists B's partner of each of A's contours in A's order ([] where one has none and shrinks away), then B's contours left over, which grow.

### `projectpath`

`plane  projectpath  -`

Replace the current path by its projection onto a plane in perspective (the plane dictionary as onplane takes it), in the current user space. Curves are cut into chords about a pixel long on the screen; straight edges stay straight, as they do in perspective; open subpaths stay open, and the part of the path behind the eye is cut away.

### `planepoint`

`x y plane  planepoint  x' y' opacity`

Where the point (x, y) of a plane (as onplane takes it) appears on the screen, and the opacity the plane's /Fade leaves there. For placing a flat thing (a label, a sprite) at a place on the plane. An error if the point is behind the eye.

### `onpath`

`u proc  onpath  -`

Run proc with the origin at the point u (0..1) of the way along the current path and the x axis along the direction of travel: draw the thing that rides the path as if at 0 0 facing right. The path is kept.

### `straightenpath`

`u anchor  straightenpath  -`

Unbend the current path by u (0 as it is, 1 a straight line), keeping its length: every turn is scaled by 1 - u. The point anchor (0..1 of the way along) stays where it is, with its direction. An arc that unrolls into a strip, a circle's circumference laid flat, a rope pulled taut: `morphpath` would shrink them on the way.

### `taperpath`

`[ w ... ]  taperpath  -`

Replace the current path by the outline of a stroke along it whose width follows the list, spread evenly along its length: [12 0] is a comet, [0 9 0] a brush mark. Fill the result.

## Layers and effects

### `beginlayer`

`-  beginlayer  -`

Start drawing on a separate transparent layer. The graphics state is unchanged. Not inside a PSCat begingroup (groupnesting).

### `endlayer`

`alpha  endlayer  -`

Finish the layer and composite it over what is beneath at opacity alpha.

### `endlayerblend`

`alpha /mode  endlayerblend  -`

Finish the layer and composite it with a blend mode: /normal /add /screen /multiply.

### `blurlayer`

`radius  blurlayer  -`

Blur everything drawn on the current layer so far (Gaussian, radius in canvas units, whatever the CTM: `unitscale` converts). Only inside the current clip: what lies outside it is left as it was.

### `glowlayer`

`radius strength  glowlayer  -`

Add a soft halo around everything on the current layer: a blurred copy added back, strength 0..2. The halo's light is the shape's own, spread out: a thin line needs a larger radius and a strength above 1 to show. Only inside the current clip, like blurlayer.

### `faded`

`alpha proc  faded  -`

Draw proc as one group at opacity alpha. Unlike setalpha, overlapping shapes inside do not show through each other. Inside a PSCat begingroup it runs as a group of its own; giving the outer group an /Alpha is cheaper.

### `blended`

`alpha /mode proc  blended  -`

Draw proc as a group composited with a blend mode. Inside a PSCat begingroup, /normal and /multiply run as a group of their own; /add and /screen stop with groupnesting.

### `blurred`

`radius proc  blurred  -`

Draw proc out of focus, radius in canvas units whatever the CTM (multiply by `unitscale` for a blur that grows under a camera zoom). The blur stays inside the clip in force when it begins (a within box, a rectclip, any clip path). Not inside a PSCat begingroup (groupnesting): put the group inside proc.

### `softclip`

`spec proc  softclip  -`

Draw proc through the current path, as a clip would, but with a soft or ragged edge; the path is used up, as `fill` uses it. spec is a feather, the width in canvas units over which the edge goes from nothing to full (centred on the path), or << /Feather f /Ragged r /Seed n /Outside bool >>: /Ragged moves the edge by up to r canvas units by a noise fixed to the canvas (a brush or paper edge; with no feather it stays whole pixels, so slivers revealed one after another meet without a seam), /Outside keeps what lies outside the path instead. A feathered spotlight, a wash front, a vignette by hand. proc is drawn inside the clip in force. Not inside a PSCat begingroup (groupnesting): put the group inside proc.

### `glowing`

`radius strength proc  glowing  -`

Draw proc with a halo of light. Try 8 1 for solid shapes, 24 1.6 for thin strokes. The radius is in canvas units whatever the CTM, like blurred's (`unitscale` converts). The halo stays inside the clip in force when it begins. Not inside a PSCat begingroup (groupnesting): put the group inside proc.

### `cachedlayer`

`key proc  cachedlayer  -`

Draw proc once on a layer of its own, with no clip and no current path, keep its pixels under key, and put them down through the clip in force; the next call with the same key (this frame or any later one) only puts them down. For a textured stroke revealed through a clip that grows each frame (chalk, paint): the texture is built once, not once a frame. key is a number, name, string or an array of them that names everything proc draws from (a stroke's index and seed); the graphics state proc inherits (CTM, colour, alpha, blend mode, line width, dash, caps, joins, flatness, font and its encoding, the rand seed), the time scope's length, the viewport and the component instance are added to it for you. The picture is the layer's composited at full opacity, as beginlayer ... 1 endlayer would give it. proc runs inside save/restore, so what it defines is forgotten; rand goes on as if it had not run; it must leave the operand and dictionary stacks as it found them and close any layer it opens. A proc that reads the clock, a signal or rand is drawn every time and never kept; what proc prints is printed only when it is drawn. A frame is the same whether its pictures were kept or not (seeking, threads, any budget); `psanim check` draws proc on every call and fails if a key gave two pictures, so the frame timings it prints for a film that uses cachedlayer are uncached (time it with `psanim bench`). Each movie keeps up to 64 MiB, least recently used out first. Not inside a PSCat begingroup (groupnesting).

### `crossfade`

`procA procB u  crossfade  -`

Draw A, then B over it at opacity u.

### `vignette`

`amount  vignette  -`

Darken the corners of everything drawn so far, 0..1.

### `filmgrain`

`amount  filmgrain  -`

Add film grain to everything drawn so far, 0..1. The grain changes every frame.

## The canvas and the camera

### `backdrop`

`r g b  backdrop  -`

Fill the canvas rectangle (0 0 width height) with a colour, in the current coordinates and inside the current clip. Call it first, before any camera. A clip that starts with a backdrop can be wiped, pushed or irised by a reel's transitions.

### `camera`

`cx cy zoom angle  camera  -`

Set the transformation so the world point (cx, cy) is at the centre of the frame, magnified by zoom and rotated by angle. Wrap in gsave/grestore.

### `parallax`

`p proc  parallax  -`

Run proc as a layer nearer or farther than the world, which moves less or more than the world as the camera moves. The layer follows the share p of the camera's travel away from the canvas centre, and of its zoom (the zoom to the power p); the roll is the camera's. 1 is the world itself (proc runs as it would without `parallax`), below 1 farther (a far hill at 0.3; 0 is fixed to the frame, a sun or sky), above 1 nearer (foreground at 1.5). Every layer lines up with the world when the camera looks at the canvas centre at zoom 1. Put it right under `camera` or `lookat`, in the scope they set (several layers in a row are fine, and so is a camera scoped by gsave/grestore in between; anything else that changes the transformation between them is an error), and draw the farthest layer first. `visiblebox` inside proc is what that layer shows: draw only the tiles in it, and a layer of any width is as cheap as one screenful. No dictionary is open around proc, and it sees its caller's operands.

### `unitscale`

`-  unitscale  s`

How many of the units blur and glow radii are in (canvas units; a placed component's own units inside it) one unit of the current coordinates spans: 1 at the top of a frame, z under `cx cy z 0 camera`, 2 after `2 2 scale`. Radii do not follow the CTM, so multiply by it for a blur or glow that grows with the picture: `6 unitscale mul { ... } blurred` under a camera zoom. Measured along x, as `place` measures a component's unit; inside `onplane` and a motion it is the scale of the coordinates proc draws in, not the size on screen.

### `onplane`

`proc plane  onplane  -`

Run proc with its painting laid on a plane in 3D and seen in perspective: fill, eofill, stroke, rectfill, rectstroke, clip, eoclip, rectclip and the show family (show, ashow, widthshow, awidthshow) are projected when proc calls them. Procedures bind-ed before (the prelude's, the pk libraries') hold the built-ins and paint flat. The plane's coordinates are the user space onplane was called in; proc's own translate, scale and rotate move things on the plane. plane is a dictionary: /Tilt degrees the plane is tipped back about the x axis through the origin (0 faces you, 90 is a floor seen edge-on; +y goes away), /Turn degrees then turned about the vertical axis, /Depth how far the origin is pushed behind the screen, /Eye [x y] the point the eye is straight in front of (default [0 0]), /Distance how far the eye is from the screen (default the view's width), /Fade [z0 z1] the depth behind the screen over which ink fades out (each painted path takes one opacity, from the depth of its middle). Strokes go through strokepath, so line widths lie on the plane and shrink with distance. Ink behind the eye is cut away. image, shfill, kshow, xshow and glyphshow are not projected.

## Text

### `typed`

`string u  typed  string`

The first u (0..1) of the string, by the characters the current font draws: a typewriter reveal. In a font that reads UTF-8 (any `face` font) a character is a whole grapheme, so a letter and its accent, a flag or an emoji sequence are never cut; in a font that reads bytes it is a byte, as PostScript has it.

### `typingplan`

`(text) seed opts  typingplan  plan`

Plan how a person would type a string, from a seed: a key every ~0.1 s with jitter, bursts and slow words, longer gaps after a space, a thinking pause now and then, and an occasional slip to a neighbouring key that is noticed a character or two later, backspaced and retyped. opts: << /Speed 1 (keys-rate multiplier) /Typos 0.02 (chance of a slip per letter) /Slips [4] (letters that always slip) /Pauses 1 /Think 0 (seconds before the first key) >>. Make the plan in setup; `plan t typedat` then gives the text typed by time t, a pure function of t. Same text and seed always type the same way. A key is a character as `charcount` counts it, so an accent, a flag or a joined emoji (👨‍👩‍👧) is typed and erased whole; only ASCII letters slip.

### `sessionplan`

`[ item ... ] seed opts  sessionplan  plan`

Plan a terminal session, from a seed. Items: [/type (cmd)] or [/type (cmd) << /Speed 1.4 /Slips [3] /Think 1 >>] (prompt, human typing, Enter); [/out (text\nmore)] (lines appear at once); [/lines (text) gap] (one line every ~gap s, a little uneven); [/progress (frame1\nframe2 ...) gap] (a line redrawn in place); [/wait s]; [/clear]; [/prompt (> )]; [/mark /name] (note the time: `plan /name planmark`; a mark right after an [/out] has the same time as one right before it, so put a [/wait s] between two that should not fall together). opts: << /Prompt ($ ) /Speed /Typos /Think 0.6 /Latency 0.18 (Enter to output) /Gap 0.07 /Start 0 /FinalPrompt true /Tail 0 >>. Output follows its command after the latency. The plan is data: `plan t rows cols screenat` is the grid at any time.

### `planlength`

`plan  planlength  seconds`

The time of the last thing a typing or session plan does (plus the session's /Tail): how long to give it.

### `planmark`

`plan /name  planmark  seconds`

The time a session plan reached `[/mark /name]`, or -1 if it has no such mark: to start something else (a progress bar, a flash) when the session gets there.

### `typedat`

`plan t  typedat  (string)`

The line under the cursor at time t: for a `typingplan`, what has been typed so far, backspaces and all. `(text) 7 << >> typingplan` in setup; `plan now typedat show` in the scene.

### `screenat`

`plan t rows cols  screenat  [ (row) ... ] col last`

What a character grid shows at time t: its rows (at most `rows`, top to bottom; long lines wrap at `cols` characters, counted as `charcount` counts them; the screen scrolls when full), the cursor's column in the last row, in characters, and the time of the latest keystroke or line before t (-1 if none), for a cursor that stays solid while typing and blinks at rest. Pure in t, so the screen a moment ago (`t 0.1 sub screenat`) is phosphor persistence.

### `showcenter`

`string  showcenter  -`

Show the string centred horizontally on the current point.

### `charcount`

`string  charcount  n`

How many characters the string has read as UTF-8 text, as a reader counts them: its grapheme clusters, so an accented letter, a flag, a skin-toned or ZWJ emoji is one; a byte that is not part of a well-formed sequence counts as one; ASCII is its length. It looks at the text only, not the current font: the words that draw (`typed`, `eachglyph`, `eachspaced`, `eachonpath`, `spacedwidth`, `kinetic`'s /glyphs) step the way the current font reads, which for a font chosen with findfont is by byte.

### `unicodefont`

`font  unicodefont  font'`

A copy of the font that reads its strings as UTF-8: accents, Greek, Cyrillic, signs and colour emoji, with the characters its face lacks taken from PSCat's fallback faces. `face` does this already; this is for a font chosen with findfont: `/Helvetica findfont unicodefont 24 scalefont setfont`. Symbol, ZapfDingbats and Type 3 fonts come back unchanged. Korean, Japanese, Chinese, Thai, Arabic, the Indic scripts and others have no glyphs yet: they draw an empty box, and `check` names each.

### `eachglyph`

`string proc  eachglyph  -`

Run proc once per character with `(c) i` on the stack (the character as a string, and its index; a character is a whole grapheme in a font that reads UTF-8, a byte in one that reads bytes) and the current point at that character's origin. The font must be set. proc consumes both operands; `{ pop show }` reproduces show. The current point is set afresh before each call, so proc may move it, build paths and paint; graphics state it changes (colour, CTM) stays changed, so wrap transforms in gsave/grestore.

### `spacedwidth`

`string track  spacedwidth  w`

The width of the string when letterspaced: track extra units after each character but the last. For centring text drawn with eachspaced.

### `eachspaced`

`string track proc  eachspaced  -`

Like eachglyph, letterspaced: each character's origin is track units further along than its natural place. `(TITLE) 6 { pop show } eachspaced` sets spaced capitals.

### `eachonpath`

`string u0 proc  eachonpath  -`

Set the string along the current path, starting u0 (0..1) of the way along. proc runs per character with `(c) i` on the stack, in coordinates whose origin is the character's place on the path and whose x axis follows the path, with the current point at the character's origin. The path is left as it was. `{ pop show }` sets the text.

### `strcat`

`(a) (b)  strcat  (ab)`

Join two strings.

### `fmtnum`

`num decimals  fmtnum  string`

The number as text with that many decimal places and commas between thousands: 1234567.8 1 fmtnum is (1,234,567.8). For counters: `1 3 /cubic-out tween 0 48213 between 0 fmtnum show`.

### `fmtshort`

`num decimals  fmtshort  string`

The number in a dashboard's short form: 950, 12.4k, 3.2M, 1.1B, 4.0T, with that many decimal places (below a thousand too, so a tween keeps its width). A value that rounds up takes the next unit: 999.96 1 fmtshort is (1.0k).

### `fmtfixed`

`num decimals  fmtfixed  string`

The number as text with that many decimal places and no thousands separators (years, versions).

### `zeropad`

`int width  zeropad  string`

The integer as text, padded with zeros on the left to that width: 7 2 zeropad is (07).

### `fmtclock`

`seconds  fmtclock  string`

Seconds as a clock: (01:05), or (1:01:05) from an hour up.

### `splitwords`

`(text)  splitwords  [ (word) ... ]`

The words of a string, split at spaces and line breaks.

### `splitlines`

`(text)  splitlines  [ (line) ... ]`

The lines of a string, split at \n.

### `codetokens`

`(source) /language  codetokens  lines`

Source code as data, one array per line of alternating text and kind: [ (fn) /keyword ( ) /plain (main) /call ... ]. Kinds: /plain /keyword /string /number /comment /type /call /name /punct. Languages: /rust /python /javascript /typescript /c /go /postscript /shell /json /plain. Call it in setup; draw with pkcode.

### `difflines`

`(old) (new)  difflines  rows`

A line diff as data: an array of [ /same|/del|/add (line) oldindex newindex ] rows, in the order they would be printed.

## Reels: clips and transitions

### `reel`

`[ [dur proc] [dur /transition] [dur proc] ... ]  reel  -`

Play clips in order with transitions between them. A transition overlaps the end of the clip before it and the start of the clip after it, so it is no longer than either, and a clip lasts at least the transitions into and out of it together. Transitions: /cut /dissolve /dip /wipe-left /wipe-right /wipe-up /wipe-down /softwipe-left /softwipe-right /softwipe-up /softwipe-down (the wipes with a feathered edge) /iris /push-left /push-right /zoom. Under /dissolve, the wipes and /iris the incoming clip is drawn over the outgoing one, which is not faded: each clip must paint its own ground (`ground`, `backdrop`), or what the incoming clip does not cover stays at full strength through the transition and vanishes at its end. /cut, /dip, /push-left, /push-right and /zoom also work with clips that draw only their own subject over whatever the scene drew before the reel.

### `reelduration`

`[ ... ]  reelduration  seconds`

The total length of a reel array: the clips' durations added up, minus the transitions' (a transition overlaps the clips on both sides, so a clip's own duration includes the transitions into and out of it). Use it for /Duration: define the reel array first, then `<< /Duration film reelduration ... >> animation`. It runs before the clips and your own transitions exist, so it takes the built-in transitions and any name starting `t-` for transitions and every other name for a clip; once the program has loaded, a measurement that a custom transition (any other name) would have changed is an error naming it, not a longer film.

### `transitions`

`-  transitions  dict`

The dictionary of transitions. To define your own, put a procedure there: `transitions /t-shutter { ... } put`, then use `[dur /t-shutter]` in a reel (or between a storyboard's beats, defined before the storyboard). Name it with a `t-` prefix, or define it before the reel is measured with reelduration: otherwise reelduration counts the entry as a clip, and loading the movie fails, naming it. It is called with `procA procB u`: draw the frame that is u (0 to 1, linear) of the way from A to B. A and B are ready-made procedures that draw each clip with its own clock still running; call them inside gsave/grestore with whatever clip, transform or layer the transition needs. Between storyboard beats each beat's `inbeat` draws its own side (A with an empty B, then an empty A with B), so a transition used there must draw A's part and then B's part, neither depending on the other, as every built-in one does.

## Parameters, signals and events

### `param`

`/name default  param  value`

A value the host supplied for name (`--param name=value`), or default. Call it in setup. The host gives a number or text, or (`--param name=[1 2 3]`, `/sym`, `<< /K v >>`, a page's JSON array or object) an array, a name or a dictionary; never a procedure.

### `raise`

`(message)  raise  -`

Stop with an error whose message is the program's own: `(--param style must be /flat or /round) raise`. For a movie, component or template that checks what it was given. `psanim check` and `--json` show the text as the message, with kind `raised`. Works before `animation` too.

### `signal`

`/name  signal  num`

The value of the host's signal name at the current movie time; 0 if there is none.

### `signalfloor`

`/name step  signalfloor  num`

`/name signal` rounded down to a multiple of step (positive): `/clock 1 signalfloor` is the time of day in whole seconds. To a live host it is a read that changes only when the rounded value does, so a frame that reads a signal only this way sleeps between steps (`Movie::unchanged_at`) though the host sets the signal every frame: a clock showing whole seconds draws once a second.

### `signalclamp`

`/name step lo hi  signalclamp  num`

`/name signal` with its part past the last multiple of step held between lo and hi (0 <= lo <= hi <= step): exact inside that window of each step, the window's nearer edge outside it. For a picture that moves for part of each step and holds for the rest: `/clock 1 0 0.12 signalclamp` is the time of day exactly in the first 0.12 s of each second and the second plus 0.12 for the rest of it, so a ticking second hand draws while it ticks and a live host sleeps until the next second. With lo = hi = 0 it is `signalfloor`.

### `sinceevent`

`/name  sinceevent  seconds`

Seconds since the most recent event on track name; a million if there has been none.

### `sincelast`

`[t ...]  sincelast  seconds`

Seconds since the most recent of the times that has passed, in the current scope; a million if none has. An array of times is an event track you own: `bursts sincelast 6 mul neg exp 0.1 mul 1 add` is a scale that kicks on each one and settles.

### `eventcount`

`/name  eventcount  int`

How many events on track name have happened so far.

### `eventtime`

`/name k  eventtime  t`

When event k of track name falls, in seconds on the movie's clock, whether it has come or not: `sinceevent` looks back, this looks ahead, for an entrance that must have arrived on beat 16 (`/audio.beat 16 eventtime 0.4 sub /pop { ... } enters`). k counts from 0, as `countnow` does on a track, so `/audio.beat dup eventcount eventtime` is the next event to come. The answer does not depend on the time or the scope it is asked in, so it can be asked in setup (a storyboard cut on the music's beats) when the track is a file's; a live host has sent no events by then. It is on the clock signals are read at (`signaltime`), as `signalat` takes: in a scene that is `now`; inside a time scope use `globally`, or `signaltime sub now add` for the time on the scope's own clock. A million when there is no event k: past the end of a file's track, or one a live host has not sent yet, so what waits for it does not start. A million before 0 for a negative k, and for an event a live track has let go (it keeps its newest 100,000), except the newest of those, whose time is still known.

### `hitregion`

`/name  hitregion  -`

Name the current path as a region a live host can ask about, the other way from an event: a click on it tells the page which shape was pressed (`<psanim-widget>` dispatches `psanim-hit`), and the movie itself as an event on the track `hit.NAME` for the topmost region, at the `click`'s time (`/hit.dial sinceevent`; `<psanim-widget>` and the macOS host add it). PSCat's operator, which keeps the path in device space as it is now (the CTM applied) and leaves it for the `fill` that usually follows: `50 50 20 0 360 arc /dial hitregion fill`. It paints nothing, so a larger, unpainted path can be a finger-sized target. The regions are the frame's own: the engine forgets them at the start of each frame drawn, so tag them in every frame that shows them (a persistent movie, in its overlay: its scene, run once a tick, tags nothing), and a host that slept through frames asks the picture it shows. Where shapes overlap the one tagged last is on top. A region is the whole path, whatever the clip, and follows the CTM (a camera, a placed component, a reel's push); it ignores opacity. While a motion moves its body (an entrance or exit under way), or inside `onplane`, it tags nothing, since the picture shows elsewhere; a motion at rest tags as usual. A `cachedlayer` body that tags one is drawn each frame, not kept. Under /MotionBlur the regions are the last sample's. Changes nothing a render draws. The host asks with `Movie::hits_at` (C `psanim_hits`, the browser's `hitsAt`).

### `eohitregion`

`/name  eohitregion  -`

`hitregion` by the even-odd rule, as `eofill` fills: the hole of a ring drawn as two circles is not in it.

### `signalago`

`/name dt  signalago  num`

The host's signal name as it was dt seconds ago, interpolated between readings: the recent past of a recording, or of a live signal its host records (`Movie::record_signal`). `/cpu 0.5 signalago` reads half a second late, so a value updated once a second glides instead of stepping.

### `signalat`

`/name t  signalat  num`

The host's signal name at movie time t, a fixed moment: a beat's time, a cursor. Interpolated between readings (the first value before the first, the last after the last), 0 for a signal the host did not give. The same as `/name t t 2 signalbetween 0 get`, as one input read, so a quiet frame may ask: `/audio.level beat signalat` is the loudness at that beat. `signalago` is the same read relative to now.

### `signalseries`

`/name span n  signalseries  [ v ... ]`

n readings of signal name spread over the last span seconds, oldest first, the last one now: the history for a sparkline. The readings move with now; for a window that must not shimmer use `signalbetween` on a grid.

### `signalbetween`

`/name t0 t1 n  signalbetween  [ v ... ]`

n readings of signal name evenly spaced from movie time t0 to t1, both included: a fixed stretch of a recording (a day replayed behind a cursor), or a window aligned to a grid so samples do not slide. n is 1 to 100000; one reading is the one at t1 (see `signalat`).

### `signalbank`

`/prefix n  signalbank  [ v ... ]`

The signals prefix.0 to prefix.(n-1) at the current movie time, as an array: a bank a host sets in one call. The audio bands are `/audio.band 16 signalbank`, each 0 to 1, lowest first (docs/audio.md). A member the host did not give reads 0. n is 1 to 1024.

### `signaltime`

`-  signaltime  t`

The movie time signals are read at: the movie's own clock, also inside a component (whose `globaltime` starts at its /At).

### `hassignal`

`/name  hassignal  bool`

Whether the host gave a signal of that name: to draw a "no data" state instead of a row of zeros.

### `textsignal`

`/name (default)  textsignal  string`

The host's text signal name, a new string each time: short text a live host sets (`psanim_set_text`, `setText` in the browser) or the command line gives (`--text name=value`, or a `--signals` CSV column whose header ends in `$`), such as a title now playing, a build's name or an agent's task; the default when none is set. UTF-8, at most 256 bytes; it is data, never run. A frame that reads it sleeps until the text changes, as for `signal`. Text signals are their own names: `/x signal` and `/x () textsignal` read two different signals.

### `steadyfor`

`d  steadyfor  -`

A promise to a live host: this frame's picture stays the same for the next d seconds of movie time, as long as the signals and events it read do not change, though it read the clock. The host can then sleep through those frames (`Movie::unchanged_at`) instead of drawing every one: eyes that blink now and then sleep between blinks. Within the promise a `sinceevent` read counts as unchanged until a new event lands, and so do `countnow` and `kick` on a track, until one lands or one sent ahead of the clock changes how long the beat they are in lasts. The shortest promise in a frame counts; d <= 0 is none. Only the movie's own scene can promise: inside a time scope (`during`, `delayed`, ...) or a component it cancels the frame's promise, since that clock is not the movie's. It changes nothing offline, and it trusts the program: promise only up to the next moment something moves (a blink, a loop's end).

### `stepsettled`

`-  stepsettled  -`

In a simulation's `step`: a promise to a live host that the ticks after this one change nothing the scene shows, as long as the signals and events this tick read answer the same (a physics world whose balls all rest, nothing left to spawn, no glow still fading). The host can then sleep through the frames (`Movie::unchanged_at`) instead of drawing every one, and wakes when an input the tick read changes (read `/click eventcount` in every tick, not only some) or the scene's own reads do. Nothing is skipped: the frame drawn on waking runs every tick up to its time. The engine believes it only after two frames drawn under it at different ticks came out the same picture, so a step that promises while it still moves keeps drawing; past that it trusts the program: promise only while the next ticks would change nothing shown. Say it again each tick it holds. Outside a stateful movie's step it does nothing; it changes nothing offline.

### `sound`

`/name  sound  -   or   /name opts  sound  -`

Make a sound now, in a simulation's `step` or a persistent movie's scene: PostScript says when and what kind, the host makes it. /name names the sound (`/thud`, `/tick`, `/tone`: a voice or the host's sound map decides what it is); opts is a dictionary of any of /Gain (0 to 1), /Pitch (20 to 20000 Hz), /Length (0.02 to 10 s), /Pan (-1 left to 1 right), for a glide /From (20 to 20000 Hz, where it starts) and /Hold (0 to 10 s held at /Pitch; /Length plus /Hold at most 10), and /Seed (a whole number 0 to 2147483647: which noise a voice made of noise, `click` `tick` `thud` `knock` `pluck` `whoosh`, makes; 0, the default, is its own, so each sound is the same until seeds vary it), the built-in voices' keys: `/tone << /Pitch 660 /Gain 0.5 >> sound`. A `pluck` above about 2 kHz rings much shorter than its /Length, and from about 4 kHz it is a burst, not a note (`docs/audio.md`, "Built-in voices"). The sound is stamped with the tick's time (the movie's, inside a time scope or a component too) and kept until the host takes it after the frame (`Movie::take_sounds`, C `psanim_sounds`, the browser's `takeSounds`); a tick run only to catch up (a replay after a seek back, the ticks a first or backward frame runs to reach the frame before it, as in `render --from`; a loop that wraps sounds again) marks its sounds so the host can drop them. `psanim render` mixes them into the film, a frame interval after the tick and never before the frame that shows it (`docs/cli.md`, "Sounds a movie makes"); a name in neither `render --sounds` map nor the built-in voices stops the render. At most 64 a tick. Anywhere else (a pure scene, an overlay, setup) it is an error: those run any number of times a moment. A sound at a time known in advance (a storyboard beat, a plan's mark) belongs in the declaration's `/Cues` instead, which a pure movie may have. A step that will sound later must not say `stepsettled` while it waits, or a live host sleeps through the sound. `psanim check` counts the sounds a run made.

## Viewports and libraries

### `within`

`box proc  within  -`

Run proc inside the box [x y w h]: the origin moves to the box's corner, drawing is clipped to it, and `width` and `height` report the box's size. The spatial twin of `during`: a scene written against width and height can be placed in any box (a panel, one half of a comparison, a picture in a picture).

### `fitted`

`box w h proc  fitted  -`

Run proc, which draws for a canvas w by h, scaled to fit inside the box and centred there, clipped. Inside, `width` and `height` are w and h. For placing a finished scene in a panel whatever its aspect.

### `use`

`/library  use  -`

Load one of psanim's libraries, once: /pkstage /pkmotion /pktype /pkdiagram /pkcode /pkchart /pkink /pkfigure /pkpixel /pkaudio /pkphysics /pkpachinko. Call it in setup, after `animation`. A library loads the ones it needs. `psanim api --libs` lists them; `psanim api pkmotion` lists one's words.

## Components: movies placed inside movies

### `component`

`/name dict-or-(file.ps)-or-/entry  component  -`

Define a component and set up its first instance under the same name. A name is an entry of the catalog of ready-made elements (`psanim catalog` lists them: /busy /spinner component), or one of the audio visualizers of widgets/visualizers/, compiled in, as /viz- and its name (/neon /viz-neon component), which works in every host, the browser and the Mac's included. A component is written like a movie: from a file, the file's own `animation` declaration, setup and `scene`; inline, a dictionary with the declaration's keys (/Size, /Duration, /Loop, /Seed, /Background) and /Setup { } and /Scene { }. A key that is neither is an error, as in a movie's own declaration. What it lists under /Publish the movie reads with `componentvalue`. Its setup runs once, in a dictionary of its own, so its names do not reach the movie or another instance; inside it `width`, `height`, `duration`, `globaltime`, `movieseed` and `param` are the component's. A file name is read from the movie's own directory. Call it in setup.

### `instance`

`/new /name << /Seed s /Params << ... >> >>  instance  -`

Another instance of a component or a catalog entry, set up again: /Seed for its randomness, /Params for its `param` lookups (a name not given gets the default the component wrote). Inside a component, `param` reads only these, never the host's --param values. Any other option is an error; a name in /Params that the component never reads is not, but `psanim check` notes one that looks like a misspelling. Call it in setup.

### `place`

`/name opts  place  -`

Draw an instance into the scene. opts (all optional): /At the movie time it starts (0), /Speed (1), /Box [x y w h] its declared size is fitted into (the whole view), /Before /hide or /hold (its first frame), /After /hide /hold (its last frame), /loop, or /run (its time runs on past its end, as a live host runs a movie's clock: for a widget such as a visualizer, which reads the past at its own `now`) (default /loop if it declared /Loop true, else /hide). Inside, `now` and `globaltime` run from 0 at /At. It paints its /Background only if it declares one. Below full opacity (`0.5 setalpha` before it) the whole of it is one picture at that opacity, as `0.5 { ... } faded` around it has it; at 0 nothing shows. Blur and glow radii inside it are in its own units, so they scale with its box. Place the same instance as often as you like: each placement is drawn from its own time. An option it does not take (/at for /At), or another value of /Before or /After, is an error that lists what there is; with nothing to say, give it an empty dictionary.

### `componentduration`

`/name  componentduration  seconds`

The /Duration an instance declared, for timing the movie around it: placed with /At and /Speed it ends at /At + duration / /Speed. It takes the name alone, not `place`'s options. For the moments inside it, `componentvalue`.

### `componentsize`

`/name  componentsize  w h`

The /Size an instance declared, for choosing a box with its aspect.

### `componentvalue`

`/name /Key  componentvalue  value   or   /name /Key opts  componentvalue  value`

What an instance publishes under Key: the moments inside it (`/cheer /Bursts componentvalue`), or other values its author lists under /Publish in the component's `animation` dictionary. `psanim catalog` says what each entry publishes; a name that is not published is an error that lists the ones that are. It can be read from the moment `component` or `instance` has run: before the movie's own `animation` (for its /Duration), in setup, in the scene, or by a component about one of its own. Published times are on the instance's own clock, 0 when it starts, whatever the placement. Give the opts you `place` it with and every number t in the value comes back as /At + t / /Speed, a time on the clock of the scope it is placed in: `/cheer /Bursts << /At 3 >> componentvalue sincelast` in the scene (the first pass, for one that loops). Only for times: with opts, a value that holds text or names is an error, but a count or a size would be moved too. The value is a new copy each time, so changing it changes nothing in the component; read it once, in setup.

### `readtext`

`(file)  readtext  (text)`

A text file read whole, found beside the movie as a component's file is, the read roots deciding: a program's own source to show (`(film.ps) readtext /postscript codetokens`). Up to 1 MB. Call it in setup.

## Playlists: scenes that cycle, for signage

### `playlist`

`/name entries-or-(file) opts  playlist  -`

Define a playlist, in setup (before `animation` too, to use `playlistduration` for /Duration). It is a component: `/name << /Box [x y w h] >> place` draws it, and it loops for ever, the last scene handing over to the first. entries is an array of [hold scene] and [seconds /transition], or the name of a file holding that array (read from the movie's directory, like a component file; it is data: write the array and nothing else). A scene is a catalog entry or component (/spinner), a component file ((events.ps)), a component dictionary, or a procedure (a name, or { }) that draws for `width` by `height`; [hold scene << options >>] adds /Params and /Seed (as for `instance`), /Fill true (the component is laid out for the whole box instead of its declared /Size), /Background (this scene's ground), /Days and /From /To (see below), /Orientation /landscape or /portrait, and /Continue true (for a scene listed more than once: this entry's clock goes on from where the same scene's last entry before it in the round left off, instead of starting again). hold is seconds fully on screen; the transition after a scene (any in `transitions`; [0 /cut] or none is a plain cut; none written gets /Transition) is extra, so a round takes the sum of both for every scene. Every scene is drawn over its own ground, full bleed, so transitions work as in a reel. opts, all optional: /Size [w h] (the playlist's canvas; default the movie's), /Safe 0.05 (the fraction of each edge kept clear, for a TV that crops; scenes are placed inside it, grounds and transitions are not), /Background [r g b] or a procedure (default a dark blue-black), /Transition [1 /dissolve] (the default), /Guides true (draw the safe area), /Seed. An option that is not one of these, or for a scene not one of those above, is an error. Schedule: a scene on the list only /Days (/mon .. /sun, /weekdays, /weekend, /daily, 0 Monday to 6, or an array) and between /From and /To (hours 9.5, or (9:30), crossing midnight allowed). The set is chosen when a round starts, so a scene is never cut off, and for a scheduled playlist the loop is one week (/Duration to change). With a loop of whole weeks the rounds start again every week, and the week's last round is fitted to the wrap (the last scene that keeps at least half its hold is held until its hand-over ends there, and the scenes after it wait for the next round) and hands over to the week's first, so the week loops without a cut; with another /Duration there is a cut at the wrap. The playlist knows the time of day from /Day (default /mon) and /Time (hours or (H:MM), default 0): the time at its own time 0, which the movie takes from `param`, never the wall clock. /Clock /signal makes `weektime` inside the scenes read the host's `weektime` signal instead of /Day and /Time plus the clock, for a live display whose page sets it every frame (the schedule still follows /Day and /Time); the default is /Clock /playlist.

### `playlistduration`

`/name  playlistduration  seconds`

The length of one round of a playlist at its start time: the holds and transitions of the scenes on the list added up. For a playlist with no schedule that is the loop, and `<< /Duration /name playlistduration /Loop true >> animation` makes a movie that loops without a seam. For a scheduled one it is the round the movie opens with (0 if nothing is scheduled then); the set can change later in a longer run. A scheduled playlist's own loop is a week: `componentduration` says so.

### `weektime`

`-  weektime  seconds`

The time the schedule is at, as seconds since Monday 00:00. Inside a scene of a playlist: its /Day and /Time plus its own clock, wrapping at a week, so a clock tile can read the time without owning one (`weektime 86400 fmod` is the time of day). Outside a playlist: the host's `weektime` signal, 0 if there is none.

## Storyboards, scripts and cascades

### `storyboard`

`[ /name seconds [seconds /transition] /name seconds ... ]  storyboard  -`

Name the stretches of the film, in order. Call it before `animation` and use `storylength` for /Duration; then place things by beat name instead of by second, so retiming the film is editing one list. Between two beats the picture cuts, unless a transition is written between them: `[ /intro 4 [0.6 /dissolve] /main 8 ]`, any name in `transitions`, defined before the storyboard. As in a reel it overlaps the two beats: the next beat starts that many seconds before this one ends, so the film is shorter by it, and each beat keeps its full length and its clock. To leave the later beats where they were, make the beat before it longer by as much: `[ /intro 4.6 [0.6 /dissolve] /main 8 ]`. Under /dissolve, the wipes and /iris each beat on either side must paint its own ground (`ground` or `backdrop` first), as a reel's clips must. The `inbeat` calls come in the storyboard's order: drawing the outgoing beat after the incoming one in a transition is an error. Draw what the beats share after all of them. A beat lasts at least the transitions into and out of it together.

### `storylength`

`-  storylength  seconds`

The total length of the storyboard: the beats added up, less the transitions between them.

### `beat`

`/name  beat  t`

The movie time at which the named beat starts. Add to it for a moment inside the beat: `/build beat 0.5 add`.

### `beatspan`

`/name  beatspan  a b`

The start and end of the named beat, on the movie's clock: operands for `during` at the top level of a scene. With a transition the spans of two beats overlap by its length.

### `inbeat`

`/name proc  inbeat  -`

Run proc during the named beat, with the clock starting from 0 at the beat's start and `span` its length, whatever time scopes are open. In a transition into or out of the beat, proc is that side of it: the incoming beat drawn over the outgoing one, both on their own clocks.

### `frombeat`

`/name proc  frombeat  -`

Run proc from the start of the named beat to the end of the film, with the clock starting from 0 there: for something a beat introduces that then stays. It comes in with the transition into the beat, if there is one, and no later transition takes it away.

### `script`

`proc  script  -`

Run proc as a script: a cursor starts at 0 and each `then`, `thenfor` and `wait` inside moves it on, so things happen one after another without any times written down. Scripts nest; the cursor outside is untouched.

### `then`

`seconds proc  then  -`

In a script: run proc from the cursor on (it stays for good, its clock starting from 0), and move the cursor seconds forward. The seconds are how long before the next step starts, not how long proc lasts.

### `thenfor`

`seconds proc  thenfor  -`

In a script: run proc for seconds starting at the cursor (it is gone afterwards; inside, `span` is seconds), and move the cursor past it.

### `wait`

`seconds  wait  -`

In a script: move the cursor forward, leaving a pause. Negative overlaps the next step with the last.

### `cursor`

`-  cursor  t`

The script cursor: the time, in the current scope, at which the next `then` will start.

### `tempo`

`bpm  tempo  -   or   /track  tempo  -`

Set the tempo in beats a minute (in setup; 120 if never set; above 0, or `psanim check` warns), for films cut to a pulse; or, given a name, follow the beats of that event track: `/audio.beat tempo` for the beats `psanim analyze` found in a sound file. `countnow` and `kick` then stay on the track's beats through every change of tempo, and `counts` is the length of its usual beat. A component's tempo is its own. Where the track has fewer than two events (no beat found, no `--audio` given), a beat is as long as the last number given says: `90 tempo /audio.beat tempo`.

### `counts`

`n  counts  seconds`

n beats at the tempo, in seconds: write times and storyboard lengths in beats (`[ /intro 8 counts /drop 16 counts ] storyboard`, `2 counts /pop { } enters`). On a track (`/audio.beat tempo`) a beat is one length for the whole film, the same wherever it is asked: the median over the track of the mean of eight beats in a row, silences left out (at most two of the eight, when they are over 1.5 times as long as the other six; events 0.7 and 0.3 s apart in turn have none, and a count is 0.5), the tempo `psanim analyze` prints (of a live track, the beats sent so far, so it moves a little as they come). So it is right for how long something lasts; for when a given beat falls in music that drifts, ask the track: `/audio.beat 16 eventtime`.

### `countnow`

`-  countnow  n`

The beat the film is on, as a number that grows by 1 every beat (movie clock): its whole part is the beat's index, `countnow 4 fmod` the place in a bar of four. On a track (`/audio.beat tempo`) it is k at event k, counted from 0, and goes evenly from each to the next; before the first it is below 0 and after the last it goes on, at the tempo of the beats there, so test `countnow 0 ge` before using it as an index. It is 0 throughout when the track has no events. A track is read on the movie's own clock, inside a component too. A live track's next beat is not known yet, so between beats the count goes on at the tempo so far and is set right when the beat comes, back a little if it is late.

### `kick`

`-  kick  u`

1 on every beat, falling quickly to 0 before the next: multiply a size, a brightness or a blur by it and the picture keeps time. On a track (`/audio.beat tempo`) it is 1 on each event and 0 where there is no beat: before the first, once the last beat is over, and through a silence between two (it falls in one beat's length), so nothing moves to a beat that is not there.

### `cascade`

`array gap proc  cascade  -`

Run proc once per element with `item i` on the stack, each element's clock gap seconds behind the one before: a row of things arriving one after another, written as if each were alone.

### `cascadespan`

`array gap  cascadespan  seconds`

How long after a cascade starts its last item starts: (n - 1) x gap. Use it for the time of the step that follows a cascade, or of item k (`k gap mul`), instead of working the number out and typing it: `buckets gap cascadespan 0.6 add wait`.

