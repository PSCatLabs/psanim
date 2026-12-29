# psanim library vocabulary

Generated from `crates/psanim/src/api.rs` by `scripts/gen_reference.sh`. Do not edit by hand.

The words of the libraries loaded with `use`. The chapters (stage.md, type.md, explain.md, ink.md) show them at work; this is the list. `psanim api NAME` prints one entry.

Motions (for `enters`, `leaves`, `onstage`, `kinetic` ...): /fade /rise /fall /slide-left /slide-right /pop /grow /zoom /drop /focus /spin /flip /unfold /unroll /wipe-right /wipe-left /wipe-up /wipe-down /mask-up /mask-down /mask-right

Emphases (for `emphasized`): /pulse /shake /wobble /jump /squash /blink /tada /dim

## pkstage: boxes, layout, themes, the camera by box

Load with `/pkstage use`.

### `canvasbox`

`-  canvasbox  box`

The whole canvas as a box, [0 0 width height]. A box is an array [x y w h], x y its bottom-left corner. Inside `within`, the enclosing box.

### `vmin`

`n  vmin  units`

n hundredths of the canvas's shorter side, in canvas units: a size that suits the frame whatever its shape. `4 vmin` is a comfortable text size, `6 vmin` a margin.

### `inset`

`box m  inset  box`

The box shrunk by m on every side; a negative m grows it.

### `insetxy`

`box mx my  insetxy  box`

The box shrunk by mx at the left and right and by my at the top and bottom.

### `subbox`

`box fx fy fw fh  subbox  box`

The part of a box that starts fx across and fy up and is fw of its width and fh of its height, all as fractions: `stage 0 0.6 1 0.4 subbox` is its top two fifths.

### `aspect`

`-  aspect  ratio`

The canvas's width divided by its height: above 1 is landscape. For a layout that changes with the frame's shape: `aspect 1 gt { wide } { tall } ifelse`.

### `shifted`

`box dx dy  shifted  box`

The box moved by dx, dy.

### `boxpoint`

`box /anchor  boxpoint  x y`

A point of the box: /c centre, /n /s /e /w the middles of its edges, /ne /nw /se /sw its corners, or [fx fy] as fractions across and up.

### `placed`

`box w h /anchor  placed  box`

A new box w by h, set inside the given box against that anchor: `canvasbox 600 200 /c placed` is centred, /sw sits in the bottom-left corner.

### `boxat`

`x y w h /anchor  boxat  box`

A box w by h whose anchor point is at (x, y): `640 360 300 120 /c boxat` is centred on that point.

### `cols`

`box n gap  cols  [ box ... ]`

Cut the box into n equal columns with gap between them, left to right.

### `rows`

`box n gap  rows  [ box ... ]`

Cut the box into n equal rows with gap between them, top to bottom.

### `cells`

`box ncols nrows gap  cells  [ box ... ]`

Cut the box into a grid of equal cells, row by row from the top left. gap is one number, or [gapx gapy] for different spacing across and down.

### `splitx`

`box f  splitx  left right`

Cut the box in two at fraction f of its width.

### `splity`

`box f  splity  top bottom`

Cut the box in two at fraction f of its height, measured from the top.

### `boxunion`

`boxA boxB  boxunion  box`

The smallest box that holds both: the frame around a group, or a camera target that takes in two things.

### `boxpath`

`box  boxpath  -`

Add the box to the current path as a rectangle.

### `roundpath`

`box r  roundpath  -`

Add the box to the current path with corners of radius r (limited to half its shorter side, so a large r makes a pill).

### `disc`

`x y r  disc  -`

Fill a circle in the current colour.

### `lookat`

`box  lookat  -`

Point the camera at a box: set the transformation so the whole box is in frame, centred, as large as fits. Wrap in gsave/grestore. The box can come from `keyframes`, `smoothkeys` or `between` over boxes, which is a camera move: `[ 0 whole  3 detail /cubic-inout ] keyframes lookat`.

### `visiblebox`

`-  visiblebox  box`

The part of the world the frame shows under the current transformation (the bounding box, if the view is rotated; inside `parallax`, the part of that layer): test against it to skip drawing what is off screen.

### `themes`

`-  themes  dict`

The built-in themes by name: /midnight /paper /blueprint /terminal /poster /dusk. Each maps roles to colours (/bg /surface /line /fg /muted /accent /accent2 /accent3 /good /warn /bad), fonts (/title /body /mono /display /serif) and sizes (/corner /stroke).

### `theme`

`-  theme  dict`

The theme in force: read a role with `theme /accent get`, change one with `theme /accent [1 0.3 0.2] put` (in setup).

### `usetheme`

`/name  usetheme  -`

Make a built-in theme the one in force (in setup, or inside a scene for a part of it); or give a dictionary of roles to change just those: `<< /accent [1 0.3 0.2] /title /Bookman-Demi >> usetheme`.

### `rgbof`

`role  rgbof  r g b`

The colour of a theme role (or of an [r g b] array, unchanged) as three numbers.

### `ink`

`role  ink  -`

Set the colour by theme role: `/accent ink`. Every pk word that takes a colour takes a role name or an [r g b] array.

### `mixink`

`roleA roleB u  mixink  [ r g b ]`

The colour u of the way from one role (or [r g b]) to another: `/muted /accent 1 2 ramp mixink ink` is a colour change over time.

### `face`

`/role size  face  -`

Select a font by theme role at a size: /title /body /mono /display /serif. Any font name works too (`/Palatino-Italic 30 face`). The font reads its strings as UTF-8 (`unicodefont`), so `(Grüße 👋)` shows as written; Symbol and ZapfDingbats keep their own codes.

### `ground`

`-  ground  -`

Fill the canvas (or the enclosing `within` box) with the theme's background colour, and set the current colour to the theme's text colour (/fg), so text drawn without choosing a colour is visible. The first line of most scenes.

### `spotlight`

`box-or-boxes amount-or-dict  spotlight  -`

Wash everything drawn so far, except the box (or an array of boxes), toward the theme's ground colour by amount 0..1 (darker on a dark theme, paler on a light one): directs the eye to one part of a busy picture. Animate the amount; draw afterwards anything that should stay bright. For a soft edge round the boxes give << /Amount a /Feather f >> (canvas units; /Ragged r and /Seed n as for `softclip`); overlapping boxes then join.

## pkmotion: entrances, exits, emphasis

Load with `/pkmotion use`.

### `entering`

`spec proc  entering  -`

Draw proc arriving by a motion at the start of the current time scope. spec is /name, [/name seconds], [/name seconds /easing] or << /Motion /name /Seconds s /Ease /easing /Box [x y w h] /Vector true >>; with /Box, the drawing's resting box in the current coordinates, the pose is a change of coordinates in that box's own space instead of a moved layer: sharp while it scales, and moving along the drawing's own axes under a rotation (offsets in the box's units). With /Vector true and no /Box, a pose that is only an offset (/fade /rise /fall /slide-left /slide-right /drop /focus /shake /blink /dim) is a change of coordinates along the canvas's axes, sharp and with no layer but for an opacity or a blur; any other is placed as a layer, as without it. An error in the body that a `stopped` around the motion catches leaves no layer, pose, clip, group or change of coordinates of the motion's open. Motions: /fade /rise /fall /slide-left /slide-right /pop /grow /zoom /drop /focus /spin /flip /unfold /unroll /wipe-right /wipe-left /wipe-up /wipe-down /mask-up /mask-down /mask-right. The motion needs no anchor: the drawing is measured, so /pop scales it about its own centre. proc must contain everything it needs: operands left outside the braces stay on the stack while the thing is absent. Inside a `cascade` body, `def` the item and index first.

### `leaving`

`spec proc  leaving  -`

Draw proc departing by a motion, run backward, over the last seconds of the current time scope (so the scope must have an end: inside `during`, `thenfor`, `inbeat`). A whole shot leaving: inside `inbeat`, wrap everything but `ground` in `[/fade 1] { ... } leaving`.

### `enters`

`t spec proc  enters  -`

Nothing before t; at t proc arrives by the motion; then it stays. Inside proc the clock starts from 0 at t (read a film-wide value with `globally`). The usual way to bring something on: `1.5 /pop { ... } enters`.

### `leaves`

`t spec proc  leaves  -`

proc is there until t, departing by the motion (run backward) so that it is gone at t.

### `onstage`

`a b specin specout proc  onstage  -`

proc arrives at a by one motion and has left by b by another; inside, the clock runs from 0. A whole appearance in one line: `2 6 /rise /fade { ... } onstage`.

### `staged`

`specin specout proc  staged  -`

proc arrives by one motion at the start of the current time scope and departs by another at its end: a whole appearance inside `inbeat`, `thenfor` or `during`. `/rise /fade { ... } staged`.

### `emphasized`

`t spec proc  emphasized  -`

proc is drawn throughout; at t it performs an emphasis and returns to rest. Emphases: /pulse /shake /wobble /jump /squash /blink /tada /dim. Nest it around an entrance to do both.

### `motion`

`u spec proc  motion  -`

Draw proc at stage u of a motion, driven by you: 0 is absent and 1 in place for an entrance, 0 and 1 both in place for an emphasis. For a motion tied to a signal, a scroll position or your own tween. The spec's time and easing are ignored.

### `swapped`

`t spec procA procB  swapped  -`

A until t, B from t: A leaves by the motion (gone at t) and B enters by it. One thing replacing another in the same place. Inside B the clock starts from 0 at t; inside A it is the outer clock.

### `motions`

`-  motions  dict`

Your own motions: put a procedure there that takes u and returns a dictionary of any of /dx /dy (canvas units) /dxrel /dyrel (multiples of the drawing's own width and height) /scale /sx /sy /rotate /alpha /blur /wipe [l b r t] (the part of its box shown) /feather (canvas units over which a wipe's edge fades: `<< /wipe [0 0 u 1] /feather 40 >>` is a soft wipe, gone at 0 and whole at 1) /mask (clip to its resting box) /pivot [fx fy]. Then use its name wherever a motion goes.

### `motionnames`

`-  motionnames  [ /name ... ]`

The names of the built-in motions, entrances first, for a catalogue or a test.

### `rank`

`i n /order  rank  j`

Where item i of n comes in a cascade: /forward, /reverse, /center (the middle first), /edges (the ends first) or /random. Use the result as the index for `staggered`.

### `echoed`

`n gap proc  echoed  -`

Draw proc as it was at n earlier moments, gap seconds apart, oldest faintest, then as it is now: a trail behind anything that moves. Works because proc is a function of its clock; there is no state.

## pktype: text in boxes, kinetic type, captions

Load with `/pktype use`.

### `fontsize`

`-  fontsize  size`

The size of the current font, as `face` or `scalefont` set it, in a pixel face too.

### `capheight`

`-  capheight  h`

How tall the current font's capitals are, measured from the face: about 0.69 of the size in Helvetica, 0.66 in Times and Courier, 0.74 in AvantGarde. For a rule level with the top of a title, or the box a line covers: `[ x y (TITLE) stringwidth pop capheight ]`. `textflow` stacks by it; `fitface`, `showin`, `placetext` and `textlayout` take 0.72 of the size for every face.

### `showright`

`(text)  showright  -`

Show the string so that it ends at the current point: right-aligned, which keeps a changing number steady.

### `sym`

`/name  sym  -`

Show a mathematical sign or Greek letter at the current point at the current font's size, keeping the font: /neq /le /ge /approx /pm /times /div /dot /infinity /degree /arrow /larrow /uparrow /downarrow /implies /sum /product /sqrt /integral /in /bullet /minus (a true minus sign, wider than the hyphen), and /alpha /beta /gamma /delta /epsilon /theta /lambda /mu /pi /rho /sigma /tau /phi /omega /Delta /Sigma /Pi /Omega. A font chosen with `face` also takes the sign typed into the string as UTF-8; `sym` sets it in Symbol's design and works in any font. `(kiwi ) show /neq sym ( plum) show`.

### `symwidth`

`/name  symwidth  w`

The width `sym` advances by for that sign, for centring a line that contains one.

### `symbols`

`-  symbols  dict`

The signs `sym` knows, by name, as strings in the Symbol font.

### `showruns`

`runs  showruns  -`

Show a line of mixed type at the current point, in the current font and colour. A run list is an array of (text), /name (a sign from `symbols`: /pi /times ...), [/it (r)] (italic, as variables are set), [/sup x], [/sub x] and [/frac a b]: `[ (Area = ) /pi [/it (r)] [/sup (2)] ] showruns`. [/as /key run] tags a term for `morphruns` and draws as the run; an array of runs, `[ /minus (5) ]`, is a group set as one term. [/tex (TeX)] is a formula set by PSCat's mathkit at the current size, stroked in the current colour (`[/tex (\\frac{a}{b})]`; load mathkit first: `(lib/handscript.ps) run (lib/strokeglyphs.ps) run (lib/mathkit.ps) run`); [/tex (TeX) opts] passes opts to mathkit (/Irregular 1 for board writing; clean by default) and /Weight is the stroke, a fraction of the size (default 0.06). A lone relation or operator loses TeX's spacing: write `[/tex ({}={})]`.

### `showrun`

`runs i  showrun  -`

Show only run i of a run list, at the place it has in the line that starts at the current point: an equation brought in term by term, each term with its own time and motion. The current point is left for the next call to start from only if you reset it: `moveto` before each.

### `runwidth`

`runs  runwidth  w`

The width of a run list in the current font, for centring it.

### `morphruns`

`[ runs runs ... ] s  morphruns  -    or  [ runs ... ] s /align|opts  morphruns  -`

One equation becoming the next, at the current point. s goes from 0 (the first line, exactly as `showruns` sets it) to n-1 (the last): between k and k+1, terms of line k slide to their places in line k+1, terms with no partner fade away and new ones fade in. A term matches the first unmatched equal term of the other line, so the second x stays the second x; tag terms `[/as /key run]` to pair them otherwise, or to pair terms that look different (`[/as /n (+ 6)]` becoming `[/as /n (- 6)]` slides and cross-fades). No clock: make s with `keyframes`, holding each line, `[1 0  2.5 1 /cubic-inout  5 1  6.5 2 /cubic-inout] keyframes`. opts: /Align /left /center /right (or /l /c /r), or a tag every line has, whose centre then stays on the current point (an aligned derivation); /Arc 1 (terms crossing lift apart; 0 for straight); /Rise 0.25 (ems a leaving or arriving term drifts). Keeps the current point.

### `runbox`

`runs i  runbox  box`

The box of run i in the line that starts at the current point: the target for a `marker`, a `circled`, a `note` or a `spotlight` on one term of an equation.

### `textbox`

`(text)  textbox  box`

The box the string would cover if shown at the current point in the current font: for a plate behind it, a marker over it, a camera move onto it.

### `partbox`

`(text) (part)  partbox  box`

The box of the first occurrence of part within text, were text shown at the current point: to mark, underline or point at one word of a line.

### `showin`

`(text) box /anchor  showin  -    or  runs box /anchor  showin  -`

Show the string inside a box, set against an anchor: /c centres it both ways, /w sets it left and vertically centred, /nw top left. A run list (see `showruns`) is set by its width and by how far it reaches up and down, so a formula centres as a whole; a run list of plain text sits where the string would.

### `placetext`

`(text) box /anchor  placetext  -    or  runs box /anchor  placetext  -`

Move to where `showin` would start the string, without showing it: the way to put `kinetic`, `typewrite`, `showruns` or a `charpath` in a box. `(TITLE) box /c placetext (TITLE) /glyphs 0.05 /rise kinetic`.

### `fitface`

`(text) box /role  fitface  -    or  runs box /role  fitface  -`

Select the role's font (or any font name) at the largest size at which the string's width fits the box's width and its capital height the box's height: a headline that fills its column whatever the words. For lines stacked by their real heights, see `textflow`. A run list fits by its width and its whole height.

### `wraplines`

`(text) width  wraplines  [ (line) ... ]`

Break text at its spaces into lines no wider than width in the current font; \n forces a break. A word wider than width has a line to itself and sticks out: nothing splits it.

### `emojinames`

`-  emojinames  [ /name ... ]`

The emoji psanim draws itself, no font needed: smile laugh wink sad cool heart thumbsup party fire check rocket eyes. Flat, round and friendly, in a style of their own; they paint in their own colours.

### `emoji`

`/name  emoji  -`

Draw an emoji at the current point as if it were a letter of the current font: sized to it, sitting on its baseline, and the current point moves past it. `(Great ) show /party emoji`.

### `emojiat`

`/name x y size  emojiat  -`

Draw an emoji centred on x y, size across: for a reaction, a badge, a big one on its own.

### `emojiwidth`

`-  emojiwidth  w`

How far `emoji` advances in the current font: 1.2 times its size.

### `emojitext`

`(text)  emojitext  -`

Show text at the current point, each `:name:` of a known emoji (`:heart:`, `:laugh:`, see `emojinames`) drawn as that emoji. Anything else with colons, like 9:41, is plain text.

### `emojitextwidth`

`(text)  emojitextwidth  w`

The width `emojitext` will advance by.

### `emojilines`

`(text) width  emojilines  [ (line) ... ]`

`wraplines` for text with `:name:` emoji: each counts as the emoji it will be drawn as. Show the lines with `emojitext`.

### `textlayout`

`(text) box opts  textlayout  [ [ (line) x y ] ... ]`

Wrap text into a box and return each line with where it goes. opts is /left, /center or /right, or << /Align /left /Leading 1.3 /VAlign /top >> (/VAlign /top /middle /bottom).

### `paragraph`

`(text) box opts  paragraph  -`

Set wrapped text in a box. opts as for `textlayout`.

### `textflow`

`[ item ... ] box /role|opts  textflow  [ line ... ]`

Stack lines of type from the top of a box down, each placed by the one above it: a title block that holds at any aspect ratio. An item is (text), set at the largest size that fits the box's width; [ (text) << ... >> ], with options of its own; or a number, an empty slot that high and as wide as the lines stand together (for a rule or a picture; [ number << /Gap g >> ] with a gap of its own). Returns one line for each item, in order: show it with `showline`, bring it in with `kinetic`, or read its /Box, the box its capitals cover, to place something by it. Compute it in setup or in the scene; it draws nothing. opts, all optional: /Role /display (a theme role or a font name); /Size, set lines at this size instead of fitting them (smaller only if the box is too narrow); /Track 0, extra space between letters in ems (0.1 is loose capitals); /Gap, the space above a line (3 vmin); /Align /left /center /right; /Outline 0.02, the type as an outline that many ems thick, centred on the letters' edge, and /Fill u, how far the inside has filled while the outline thins: 0 is hollow, 1 plain type (`kinetic` takes both too, as numbers that change; a pixel face has no outline and is shown as it is); for the whole stack only, /VAlign /top /middle /bottom, /OneSize true, one size for all the fitted lines, and /Turn 90 or -90, the stack turned to read up or down the box, which stays the box on the page, as each line's /Box does. If the stack is too tall for the box the fitted lines shrink together, and only when they are down to the size of the largest line with a /Size does everything shrink. Lines stand flush by their ink (a very short one is held to 8 times the size of the smallest fitted one, and may not reach the others' edge), a descender or an accent hangs in the gap (which opens if it would fill more than half of it) and stays inside the box, and an empty string takes no room.

### `showline`

`line  showline  -`

Show a line of a `textflow` in its place, in its own face, size, tracking, outline and turn, in the current colour: `title { showline } forall`. It leaves the line's font selected.

### `placeline`

`line  placeline  (text)`

Select the face of a line of a `textflow`, move to where it starts and leave its text, for whatever takes a string at the current point: `line placeline 0 2 ramp typewrite`, `line placeline true charpath`. These set it untracked, and it is placed for that; `showline` and `kinetic` keep the line's /Track and /Outline. A line of a /Turn'd stack leaves the coordinates turned for what is drawn with it: put gsave and grestore around.

### `eachword`

`(text) proc  eachword  -`

Like `eachglyph`, by words: proc runs once per word with `(word) i` on the stack and the current point at the word's origin.

### `kinetic`

`(text) /unit gap spec  kinetic  -    or  line /unit gap spec  kinetic  -`

Show text at the current point with each /glyphs, /words or the /whole entering by a motion, gap seconds apart: `(MOVE) /glyphs 0.05 /mask-up kinetic`. A spec dictionary with /Vector true gives each unit its own /Box, the ink box of its outline where it is shown, so every unit moves sharp, about its own centre: `(MOVE) /glyphs 0.05 << /Motion /pop /Vector true >> kinetic`. In a spec dictionary /Track sets the text looser by that many ems between letters (tighter below 0); give it a number that changes and the line tracks out or in: `<< /Motion /fade /Track 0 3 /cubic-out tween 0.05 0.4 between >>`. /Outline w draws it as an outline w ems thick (0.02 when only /Fill is given), centred on the letters' edge, and /Fill u fills it in and thins the outline as u goes 0 to 1, where it is plain type again: `<< /Motion /fade /Outline 0.02 /Fill 1 2 ramp >>`; a pixel face has no outline and is shown as it is. A line of a `textflow` goes in place of the text: its face, place, turn, tracking and outline are used where the spec gives none, and with a /Track in the spec it opens from the side it is aligned by, or from its middle, at the same size. Its clock is the current scope's: wrap it in `after` or `then` to start it later, in `leaving` to take it away.

### `kineticparagraph`

`(text) box opts /unit gap spec  kineticparagraph  -`

A wrapped paragraph whose /glyphs, /words or /lines enter one after another by a motion. opts as for `textlayout`; a /Track in a spec dictionary, as for `kinetic`, is counted in the wrapping; /Outline and /Fill work as there.

### `marker`

`box u  marker  -`

A highlighter bar over the first u (0..1) of a box, in the current colour: draw it before the text it marks, with the box from `textbox` or `partbox`. Keeps the current point.

### `underline`

`box u  underline  -`

A rule under a box, drawn on as u goes 0 to 1, in the current colour and line width. Keeps the current point.

### `strikethrough`

`box u  strikethrough  -`

A straight line through the middle of a box, drawn on as u goes 0 to 1, in the current colour and line width: a word struck out. Use it with `textbox` or `partbox`. Keeps the current point. pkdiagram's `struck` is the hand-drawn version.

### `typewrite`

`(text) u  typewrite  -`

Show the first u (0..1) of the string with a block caret after it; the caret blinks once the typing is done.

### `captions`

`[ [ t0 t1 (text) ] ... ] box opts  captions  -`

Subtitles: show the caption whose time has come, centred at the bottom of the box on a plate, fading in and out. opts: << /Size s /Role /body /Plate true /Karaoke false >>; with /Karaoke the words light up across the caption's time. Times are on the current scope's clock.

### `credits`

`sections opts  credits  -`

End credits, rolling upward at a constant rate, on the current scope's clock. sections is an array of entries, each an array that starts with a name: [/heading (Cast)] (or [/heading (THE END) 2.5], larger), [/pair (Director) (Name) (Name2)] (the role right-aligned left of a gutter, its names left-aligned right of it), [/name (Name) ...] (centred, one a line), [/text (a note)], [/space n] (n lines), [/proc { ... } h] (a slot h high: the procedure runs with the origin at its centre, over the column's centre: a logo). opts is a dictionary, all keys optional: /Box [x y w h] it rolls through (the canvas); /Size /HeadingSize /RoleSize /TextSize /Leading /Gutter /HeadingGap (units; sizes follow the box); /HeadingFace /RoleFace /NameFace /TextFace and /HeadingInk /RoleInk /NameInk /TextInk (theme roles or font names and colours); /Speed units a second, or /Duration seconds the roll takes (the speed follows); /Cards [ sections ... ] each held /CardTime seconds (4) before the roll; /Final sections, which the roll stops on, centred, after /FinalGap (half the box's height); /Settle units over which it slows to the stop; /Fade the fraction of the box's height over which lines fade at its top and bottom (0.12); /Snap (true) moves it whole device pixels a frame, so type does not shimmer (but not where the roll slows below a pixel a frame, in the /Settle tail, where it glides). The roll starts when the scope's clock does: wrap it in `after` or a scope to place it. Keep the movie /Duration at least `creditsduration`.

### `creditsat`

`sections opts offset  creditsat  -`

The roll after it has moved offset units, for a caller who owns the clock (an eased or scrubbed roll). opts as for `credits`; cards and /Settle are not applied.

### `creditsheight`

`sections opts  creditsheight  h`

The height of the roll's content in units, final card included: what the roll has to travel, besides the box's own height. opts as for `credits`.

### `creditsspeed`

`sections opts  creditsspeed  units-a-second`

How fast the roll goes: /Speed if opts gives one, else the speed that makes it take /Duration seconds, else 8% of the box's height a second. To move whole pixels a frame at a render scale, give /Speed as pixels-a-frame times fps divided by the scale. opts as for `credits`.

### `creditsduration`

`sections opts  creditsduration  seconds`

How long the credits take: the cards, then the roll to its stop. opts as for `credits`. Use it for the movie's /Duration (it works before `animation`, when opts has a /Box, since sizes follow the box): `<< /Duration secs opts creditsduration ... >> animation`.

## pkdiagram: nodes, connectors, flows, a presenter's marks

Load with `/pkdiagram use`.

### `node`

`(label) box opts  node  -`

Draw a labelled node filling a box. The label is a string or a run list (see `showruns`), so a node can hold a formula. opts is a fill role (/surface, /accent) or << /Fill /surface /Stroke /line /Ink /fg /Shape /box /Sub (second line) /Size s /Font /title >>; shapes: /box /pill /circle /diamond /cylinder /plain. The label is sized to fit; /Size, like every size, is in canvas units (`4 vmin`, not 4).

### `group`

`(label) box opts  group  -`

Draw a container: a dashed outline around a box with its name on the top edge. opts is a role for the line, or << /Stroke /muted /Ink /muted /Size s >>. `boxA boxB boxunion -30 inset` is the box around two nodes.

### `connect`

`boxA boxB /route  connect  -`

Make the current path a connector from the edge of box A to the edge of box B. Routes: /straight, /elbow (right angles, sideways or vertical as the boxes' places call for), /hv and /vh (one corner: across then up, or up then across), /arc and /arc-right (a curve bulging left or right of the direction of travel), [/sideA /sideB] to name the side of each box it leaves and arrives by ([/s /n] goes down, across and down), or [ x y x y ... ], points to pass through (to go round a node). Being a path, it takes `trimpath`, `onpath`, `pathpoint`, `arrow`, `pulse`.

### `connectgap`

`-  connectgap  units`

The space left between a box and a connector's end (6). Redefine it in setup to change it.

### `arrow`

`u  arrow  -`

Stroke the first u (0..1) of the current path with an arrowhead riding its tip, in the current colour and line width: an arrow that draws itself. Consumes the path.

### `pulse`

`u len  pulse  -`

A comet at u (0..1) along the current path, len of the path long, in the current colour: a message in flight. Draws nothing for u outside 0..1. Keeps the path, so several can ride one connector.

### `pulsetrain`

`period n  pulsetrain  [ u ... ]`

n evenly spaced positions, each travelling 0 to 1 every period seconds: a steady flow for an edge's /Pulse.

### `edge`

`boxA boxB opts  edge  -`

Draw a connector between two boxes. opts is a route name, or << /Route /elbow /Draw u /Label (text) /Pulse u-or-array /Role /line /Head true /Dash false /Width w /LabelRole /muted /LabelSize s /PulseRole /accent /PulseLen 0.18 >>. Animate /Draw to draw it on; the label fades in over the second half; /Pulse puts comets at those places once it is drawn (a place of exactly 0 or 1, or outside, draws none, so a clamped tween shows one message and then nothing).

### `circled`

`box  circled  -`

Make the current path a loose hand-drawn ring around a box. Draw it on: `0 u trimpath stroke`.

### `struck`

`box  struck  -`

Make the current path a strike-through line across a box.

### `bracepath`

`box /side  bracepath  -`

Make the current path a curly brace along one side of a box (/n /s /e /w), opening away from it.

### `bracepoint`

`box /side  bracepoint  x y`

The tip of the brace `bracepath` draws on that side: where its label goes.

### `note`

`(text) box /side u  note  -`

A label beside a box with a leader line to it: the line draws on and the text fades in as u goes 0 to 1. /side is where the label sits (/n /s /e /w /ne /nw /se /sw). Uses the current font and colour.

## pkcode: source code on screen

Load with `/pkcode use`.

### `codeblock`

`lines box opts  codeblock  -`

Draw tokenized code (from `codetokens`) in a box as a panel. opts: << /Reveal u (typed so far, 0..1) /Focus [ line ... ] (keep these bright, dim the rest) /FocusAmount a (0..1, animate it) /Scroll n (lines scrolled off the top) /Numbers bool /Title (file.rs) /Size s /Leading 1.4 /Plate true >>. The size is chosen to fit unless given.

### `codelinebox`

`lines box opts n  codelinebox  box`

The box where line n (from 0) of a code block is drawn, given the same lines, box and opts as `codeblock`: for notes, arrows, circles and camera moves onto a line.

### `codecolors`

`-  codecolors  dict`

Which theme role each kind of token is drawn in (/keyword /string /number /comment /type /call /name /punct /plain). Change an entry in setup to restyle.

### `diffrows`

`(old) (new) /language  diffrows  rows`

A line diff with each line tokenized, for `codediff`. Call it in setup.

### `codediff`

`rows box opts u  codediff  -`

Draw a change to code: the old version at u = 0 becomes the new at u = 1. Removed lines redden and close up, then added lines open in green, and unchanged lines slide to their new places. opts as for `codeblock` (/Title /Size /Leading /Plate).

## pkchart: data that moves

Load with `/pkchart use`.

### `plotframe`

`box [ x0 x1 ] [ y0 y1 ]  plotframe  -`

Say where the plot is and what range of data it spans. Every pkchart word after it draws in that frame. Call it in the scene (or in setup, if there is one chart). **A log axis** is a range with /log after its ends, `box [0 10] [1 1000 /log] plotframe`: equal steps on the canvas are equal ratios, for data that spans several powers of ten or grows by a percentage. Either range or both. Every word that places data follows it, lines are straight on the canvas, and a value of 0 or below is an error that names the word and the value. `bars` (`hbars` on x) refuse a log axis, since a bar's length is read from zero: mark the values with `dots`, `plotmark` or `plotline`. To move a log range, tween the exponent, not the value: `[ 1 10 t0 t1 /cubic-inout tween 2 6 between exp /log ]` goes from 1..100 to 1..1,000,000 at an even pace (`between` does not take the /log, and a plain tween of the end rushes through the first decades). Bring data in with `dots`, `trimpath` or /Draw, not by growing it from 0.

### `plotbox`

`-  plotbox  box`

The current plot frame's box.

### `plotpoint`

`x y  plotpoint  X Y`

Data coordinates to canvas coordinates, in the current plot frame (a log axis included): for placing a note, a marker or a label at a data point.

### `plotregion`

`[ x0 x1 ] [ y0 y1 ]  plotregion  box`

The box on the canvas that a range of the data takes up, in the current plot frame: what `spotlight`, `lookat`, `circled` or `note` takes, said in data. `[2019 2021] [0 60] plotregion 0.6 spotlight`. Under `bars` in a frame with x range [0 n], bar i is [i i+1].

### `plotaxes`

`opts  plotaxes  -`

Draw the axes, ticks, labels and grid of the current plot frame. opts: << /Draw u (drawn on, 0..1) /YTicks 5 /XTicks 5 /Grid true /Decimals n /XDecimals n (of the y and the x numbers; default: as many as the ticks need, see below) /XNames [ (a) ... ] (names under evenly spaced slots, for bars) /XValues [ ... ] /YValues [ ... ] (ticks exactly there; those outside the range are left out) /Fade true (while the range moves, ticks cross-fade between round steps instead of jumping) /Suffix (%) /Short false (true: y ticks as 5k, 2M, 1B) /XShort false (the same for x) /XLabel (text) /YLabel (text) (on its side; /YLabelAt /top writes it level, above the axis) /Size s >>. Without /Decimals one number of decimals serves the whole axis: 0.0 0.2 0.4, or 2015 2020. With /Fade each tick has its own, 0 0.5 1, so that no number changes while the range moves. A /Decimals you give is kept, even where it makes two ticks read the same (0 on an axis from 0 to 1). On a log axis the ticks are the powers of ten, with 2 and 5 between them where there is room, every second or fourth power when there are many, and round steps when the range spans less than about one; each number has the decimals it needs (0.01, 1, 100; below a millionth 5e-7), whatever /Decimals says less. The grid then has faint lines at 2 to 9 of each power (up to about as many powers as /YTicks or /XTicks asks for), and upright lines for a log x axis: they crowd towards the next power, which tells the reader that the scale is a log one. With /Fade a range at rest can leave one set of ticks part-faded: choose /YTicks or /XTicks for the view it rests in (the number of powers shown labels every one). The plot frame's box is the data rectangle; labels and titles are drawn outside it, about three times /Size to the left and below, so inset the box from the page.

### `bars`

`[ v ... ] opts  bars  -`

Columns across the plot frame, one per value, on the frame's y scale: from zero, or from the end of the axis nearest it. opts: << /Grow u (bars rise one after another as u goes 0..1) /Stagger 0.6 /Ease /cubic-out (how each bar rises over its window: any `ease` name; /linear rises evenly, in step with a `barcues` glide; a curve that overshoots overshoots, and while one dips below 0, as /back-in does, the bar is not drawn) /Role /accent or /Roles [ ... ] /Dim [ i ... ] (draw these muted) /Accent [ i ... ] (draw all but these muted) /Gap 0.3 /Values true /Count false (true: labels count up with the bars; otherwise they show the true value) /Decimals 0 /Prefix () /Suffix () /Size s >>. To move between datasets, interpolate the values: `u A B between`. **A bar of parts:** give an array of parts for each bar, [ [ a b c ] [ a b c ] ... ], and they stand side by side; with /Stack true they are stacked, those above zero up from it and those below zero down from it, and the bar grows as one, so its parts add up in every frame. Then /Roles is one per part (by default /accent /accent2 /accent3 /muted /good /bad), /Dim and /Accent still name bars (paled, so their parts still show), /Values writes each part's number (in a stack on the part, where it fits, the rest left out; side by side past its end, made small enough for the narrow bars, fading out as that nears 1.2 vmin unless /Values true or /Size is given), /Total true writes the sum past the end of a stack (= 7 when the parts lie on both sides of zero; false for shares of 100), and /Parts [ (name) ... ] names the parts right of the frame, level with the last stack's: inset the box to leave room. `between` moves whole charts of parts too. One bar of parts is [ [ a b c ] ]: /Stack or /Parts with a flat [ a b c ] is a typecheck.

### `barcues`

`[ v ... ] opts  barcues  [ [ t /name opts ] ... ]`

The sounds of `bars` rising, as a cue list: one cue a bar, its pitch its height, so with eyes shut the highest note is the tallest bar. opts: << /Time [t0 t1] (required: the seconds over which the bars' /Grow goes 0 to 1, evenly, as `/Grow t0 t1 ramp`) /Stagger 0.6 (as given to `bars`, so each cue starts as its bar does) /Range [lo hi] (the values heard; default the plot frame's y range; [lo hi /log], or a frame with a log y axis: even ratios are even steps of pitch, for the marks `dots` brings in, which arrive with /Stagger 1, since `bars` take no log axis) /Low 220 /Octaves 2 (the pitch at lo, and how far hi is above it: even steps of value are even steps of pitch) /Voice /glide (a glide from /Low up to the bar's pitch while it rises, landing as it lands; a rise under 0.02 s, the shortest glide, starts as its bar does and lands up to 0.02 s late; any other voice sounds as it lands) /Hold 0.45 (seconds a glide holds the note) /Gain 0.42 >>. Each cue is [t /name << /Pitch ... >>], a time and the operands of `sound`. Give `bars` /Ease /linear and each bar rises in step with its glide, even in value as the glide is even in pitch (when /Range starts at the bars' base, 0 for a frame whose y range starts at 0); /Count true makes its label count up with it. At most 64 values (`sound`'s limit a tick, were they all to start at once); a glide is at most 10 s, so a longer rise sounds its last 10 s, still landing as the bar lands. The list is what the declaration's `/Cues` takes: build it above `animation` (`/pkchart use` there, with /Range given, since no plot frame is drawn yet) and the chart stays a pure movie, each glide played at its own time; or, in a simulation, sound each cue on the tick it falls in: `/step { cues { aload pop 3 -1 roll steprate mul 1e-6 sub ceiling cvi frame eq { sound } { pop pop } ifelse } forall } def`. With the default /Stagger the bars' windows overlap; for one note at a time give n bars a /Stagger of at least (n-1)(1 + /Hold over the rise).

### `hbars`

`[ v ... ] opts  hbars  -`

Rows down the plot frame, on the frame's x scale: from zero, those below it to the left. opts as for `bars`, plus /Names [ (a) ... ] written left of the rows (the number of a row that runs left is then written right of zero, clear of its name) and /Ranks [ r ... ], the row each bar sits in: `u A ranks B ranks between` slides bars past each other as their order changes. Arrays of parts work as in `bars` (/Stack, /Total, /Parts; values below zero go left from it); there /Parts is a key in a row above the frame (where /YLabelAt /top would write a title: use one of them).

### `plotline`

`[ [ x y ] ... ]  plotline  -`

Make the current path the line through the data points. Stroke it; `0 u trimpath` first draws it on.

### `seriesline`

`[ y ... ]  seriesline  -`

Like `plotline` for values spread evenly across the frame (on a log x axis: at x values in even ratios).

### `plotarea`

`-  plotarea  -`

Close the current line (from `plotline`) down to the bottom of the plot frame, to fill the area under it. On a log axis the bottom is not zero, so the area is shading and not an amount.

### `dots`

`[ [ x y ] ... ] u radius  dots  -`

A dot at each data point, popping in one after another as u goes 0 to 1, in the current colour.

### `donut`

`[ v ... ] box opts  donut  -`

A ring of shares in a box, swept on clockwise from the top. opts: << /Grow u /Roles [ ... ] /Inner 0.62 /Gap 2 /Center (text) /CenterRole /fg >>.

### `waffle`

`[ v ... ] box opts  waffle  -`

Counted cells in the box, row by row from the top left: that many cells for each value, the rest left empty. Counting reads truer than comparing slices, and one cell can stand for one person. [ bool ... ] (flags) is a cell each, filled where true. opts: << /Cells 100 (how many in all; with flags, as many as the flags) /Cols 10 (in a row) /Each 1 (what a cell stands for; a value below zero, or more than /Cells of them, is a rangecheck) /Share false (true: the values are shares of their own sum, and fill the cells) /Roles [ ... ] (one per value; by default /accent /accent2 /accent3 /muted /good /bad) /Empty role (the cells left) /Parts [ (name) ... ] (written right of the cells, inside the box and in at most half its width, each level with its own; one name more than the values names the empty cells; flags are mixed, so theirs are a key half-way down: [ (open) (shut) ]) /Grow u (filled one after another; the empty cells fade in first, over the first fifth) /Stagger 4 /Ease /cubic-out /Shape /square (or /disc) /Gap 0.15 (of the step from one cell to the next) /Size 2.6 vmin (of the names) >>. Animate the values with `between`: each boundary between two values is their running sum rounded to a cell, so the cells always come to the right total, and a value that is not whole has its number of cells to within one.

### `ruler`

`box [ v0 v1 ] opts  ruler  -`

A number line in a box of its own, with no plot frame (the current one is left alone): the line along the box's top edge from v0 to v1, ticks and numbers under it (the end numbers, centred on the ends, stick out by half their width). opts: << /Vertical false (true: the line up the box's right edge, numbers left of it) /Ticks 5 (about how many round numbers) or /Values [ ... ] (exactly there) /Minor 0 (parts to cut each step into, by short ticks; not with /Fade) /Fade false (true: while [ v0 v1 ] moves, ticks cross-fade) /Draw u (drawn on from v0) /Decimals n (as many as the ticks have; with /Fade each tick its own; below a millionth 2e-8) /Short false (true: 5k, 2M) /Prefix () /Suffix () /Size s (half the box's height, or 0.3 of its width when vertical, up to 2.4 vmin) >>. [ v0 v1 /log ] is a log scale: its ticks are as on a log axis of `plotaxes`, and any /Minor above 1 adds short ticks at 2 to 9 of each power of ten. Numbers are written without commas, as `fmtfixed` does, so years read as years. v is at x coordinate `v v0 v1 x x w add remap`, on the line `y h add` (log: `v log v0 log v1 log x x w add remap`).

### `inplot`

`proc  inplot  -`

Run proc clipped to the plot frame. Lines are not clipped by themselves, so use it whenever data can leave the frame's range, which is always when the range is animated (a zoom is `u [0 365] [0 80] between` as the x range).

### `plotrule`

`opts  plotrule  -`

A reference line across the plot frame at a data value: << /Y 50 (or /X v) /Label (even odds) /Draw u /Dash true /Role /muted /Size s >>.

### `plotmark`

`x y opts  plotmark  -`

Mark a data point: a dot, dashed drop lines to both axes, and a label on a leader line. opts: << /Label (23 people) /Side /ne /Draw u /Drop true /Role /accent /Radius r /Size s >> (/Side is where the label sits: /n /s /e /w /ne /nw /se /sw; /Size defaults to 3 vmin). The one-call form of the annotation every data story needs.

### `serieslabels`

`[ pts ... ] [ (name) ... ] opts  serieslabels  -`

Name each line at its end, in its colour, so no legend is needed: the names are moved apart where lines end close together (in order, as little as possible, with a short leader when one is moved) and kept within the frame's height; when more names end together than fit in it, the gap between them shrinks evenly so they stay inside (and overlap). Names slide as the ends move, as long as the ends keep their order; where two ends cross, their names trade places. Each pts is what `plotline` takes ([ [x y] ... ]) or `seriesline` takes ([ y ... ]). Line i is in role i of /Roles: stroke it with `chartroles i get ink`. opts: << /Roles chartroles /Draw u (or [ u ... ], one per line: how much is drawn, the number given to `0 u trimpath`) /X x (instead: the lines are drawn up to data x, e.g. clipped there) /Ride false (true: each name rides its line's drawn end; otherwise it fades in at the end as the line completes) /Size 3 vmin /Face /title /Gap (between baselines, 1.2 x /Size) /Pad (from the line's end, 0.7 x /Size) /Leader true >>. An empty series is skipped. Names are written right of the frame's box: inset the box to leave room for them.

### `tracer`

`pts x opts  tracer  -`

A point riding a line at data x, read between the data points: a dot on the line, a dashed drop to the x axis and its value beside it (to the left near the frame's right edge). Tween x to move it. opts: << /Along false (true: x is the drawn fraction, as for `0 u trimpath`, so the tracer leads the pen) /Role /accent /Radius 0.9 vmin /Size 3 vmin /Draw u (brought in, 0..1) /Decimals 0 /Prefix () /Suffix () (the value, as `fmtnum` writes it) /XDecimals n (write x before the value, as `fmtfixed` does: a year; the value is then the line's at x as written, so the pair shown is a true reading while the dot glides) /Drop true /Readout true /Plate true (a backing in /bg under the readout, so it reads over lines) >>. An empty series draws nothing.

### `lineat`

`pts x  lineat  y`

The line through the points read at data x: straight between data points, the end value beyond either end. pts as for `plotline` or `seriesline`; the points must be in increasing x (equal x is a step), and no points, or x going back, is a rangecheck. Straight is as the current plot frame draws it, so the reading is on the line `plotline` makes: on a log axis it goes by even ratios, half-way from 10 to 1000 is 100. (With no plot frame yet, plain numbers.) For a readout of your own: `pts year lineat 1 fmtnum show`.

### `chartroles`

`-  chartroles  [ /role ... ]`

The roles marks cycle through when none are given.

### `thresholdrole`

`v [ role v1 role v2 role ... ]  thresholdrole  role`

The role for a value by thresholds, the way dashboards colour status: the first role below v1, the next from v1 up, and so on. `v [ /good 70 /warn 90 /bad ] thresholdrole ink`.

### `sparkline`

`[ v ... ] box opts  sparkline  -`

A small line chart filling the box, no axes: the shape of a recent past. opts: << /Range [lo hi] (the data's own, padded) /Role /accent2 /Fill 0.18 (opacity of the shading under it; 0 for none) /Width w /Dot true (a dot on the newest value) /Draw u (the part drawn, from the left) /From 0 /To 1 (where the first and last values sit, as fractions of the box's width, the rest clipped: for a window read on a fixed grid that slides by part of a step) >>.

### `horizon`

`[ v ... ] box opts  horizon  -`

A horizon chart in the box: the series folded into bands of colour, darker the higher, so a row a few pixels high still shows its shape and a fleet of rows fits on a screen. Values above /Base rise from the bottom in /Role; below it, they hang from the top in /NegRole. opts: << /Extent e (the value that fills every band; the data's largest by default) /Bands 3 /Base 0 /Role /accent2 /NegRole /accent3 /Ground /surface (the colour the bands rise from) /Mirror false (negatives from the bottom too) /Draw u (the part drawn, from the left) >>. The catalog's /horizon draws many rows with a cursor.

### `heatmap`

`[ [ v ... ] ... ] box opts  heatmap  -`

A matrix as cells in the box, first row at the top, coloured from a low role to a high one. opts: << /Range [lo hi] (the data's; [lo hi /log] colours by even ratios, for counts that span powers of ten: every value must then be above zero) /Roles [ /surface /accent ] (low high, or low mid high) /Gap g /Draw u (columns brought in from the left) >>.

### `statuslight`

`x y r role  statuslight  -`

A status lamp: a dot of radius r in the role with a soft halo and a glint. With `thresholdrole`, a status light: `x y 8 v [ /good 70 /warn 90 /bad ] thresholdrole statuslight`.

### `panel`

`box opts  panel  box`

A dashboard card: the theme's surface with rounded corners and a title; leaves the box inside it for the contents. opts: << /Title (text) /Status role (a lamp at the top right) /Fill /surface /Size s (title size; a fifteenth of the card's width, at most a seventh of its height) /Pad p >>.

### `stattile`

`v box opts  stattile  -`

A stat panel: a card with a title, the value large in its threshold's colour, its unit, a change with an up or down arrow, and a sparkline of its recent past along the bottom. opts: << /Title (text) /Unit (%) /Decimals 0 /Short false (12.4k instead of 12,431) /Thresholds [ /good 70 /warn 90 /bad ] (default /fg) /Delta d (the change to show) /DeltaDecimals 1 /DeltaSuffix (%) /DownIsGood false /Spark [ v ... ] /SparkRange [lo hi] /SparkFrom 0 /SparkTo 1 (as sparkline's /From /To) /Fill /surface, or /threshold to colour the card instead of the number >>.

### `dial`

`v box opts  dial  -`

A gauge: an arc from bottom left round to bottom right, filled to the value in its threshold's colour, the thresholds as a thin band round it, the number in the middle. opts: << /Range [0 100] /Thresholds [ /good 70 /warn 90 /bad ] (default all /accent) /Sweep 240 /Thick 0.17 (of the radius) /Unit (%) /Decimals 0 /Short false /Label (text, under the number) /Track /line >>.

## pkink: marks with a hand in them

Load with `/pkink use`.

### `revealalong`

`u width proc  revealalong  -`

Run proc clipped to a band of that width along the first u (0..1) of the current path: proc draws a whole mark (a paintkit brush stroke, a chalk line, a hatched ribbon) and only the part a pen moving along the path has reached shows. A textured stroke that draws itself. Consumes the path.

### `revealband`

`u0 u1 width proc  revealband  -`

Like `revealalong`, for the stretch of the path between u0 and u1 only. On a persistent canvas, `paintplan` (a stroke kept once, whole, and shown in progress in the overlay) is exact where pieces laid frame by frame are not: they can leave seams or extra ink at their joins.

### `around`

`n proc  around  -`

Run proc n times, each turned 360/n further about the origin, with the copy's index on the stack: petals, spokes, ticks.

### `brushstroke`

`[ w ... ]  brushstroke  -`

Fill the current path as a stroke whose width follows the list, in the current colour: `taperpath fill`.

### `boxgradient`

`box c0 c1 angle  boxgradient  -`

Fill a box with a gradient between two colours (roles or [r g b]) along an angle: 0 runs left to right, 90 bottom to top. `canvasbox /bg /surface 90 boxgradient` is a ground.

### `jitter`

`key amount  jitter  dx dy`

A small steady offset within amount either way, fixed by key: the hand-set unevenness of a row of marks. The same key always gives the same offset.

### `capture`

`-  capture  [ stroke ... ]`

Take the current path as a pen's strokes, for a `paintplan`'s /Write: one for each moveto, in order, each << /Path { ... } /Length l /First [x y] /Last [x y] >>. /Path builds that stroke again (curves stay curves); /Length is its arc length in the path's units, the same at every output scale; /First and /Last are where a pen starts and stops. The path is consumed. A closed subpath is one stroke that ends where it began, its closing side counted; a stroke of no length (a dot) is kept, with length 0; a moveto with nothing after it is dropped; no path gives [ ]. Call it in setup, once. For handwriting take a pen's own lines (PSCat's `sgpath`, `mkpath`): `charpath` gives the outlines of letters, a closed ring for each edge, so a pen would trace round them.

### `paintplan`

`[ stroke | pause ... ]  paintplan  plan`

A stroke scheduler for painting over time, in setup: each stroke a dictionary << /Kind /At t /For d /Paint { u -> } /Seed n ... >>, painted from movie time t for d seconds (or /Until an end time, kept exactly). Kinds: /along (default: /Path { ... } builds its path, the current path when /Paint runs; /Paint draws the stroke as far as u, as `/From 0 /To u` grows a dry medium; with /Reveal w the library reveals it through a band w wide along the path and /Paint gets 1), /sweep (/Across [a b]: the whole of /Paint shown up to a front moving from a to b, across x, or up y with /Axis /y; /Paint gets 1), /soak (/Passes n: n passes laid one over another, evenly over the time, /Paint given (k+1)/n for pass k). /Ease, a name or a procedure, paces an /along or a /sweep. /Seed (default the stroke's index + 1; a soak's pass k uses Seed + k) is given to `srand` immediately before /Path and before /Paint, which pins every paintkit preset; it does not set pkwash's or pkpaper's own /Seed. Writing: `capture`'s strokes in /Write, in place of /Path, are drawn one after another at /Speed (units a second; or in /For seconds, or by /Until, at the speed that fits), the pen up for /Lift seconds (0.05) between two, or /Lift [s v], s seconds plus the distance to the next stroke at v units a second; no stroke takes less than /Least seconds (0.04, so at 25 frames a second or more a pen is seen to touch every dot); stroke j takes Seed + j. An entry with no /At starts when the one before it in the list ends (a /Write lifts the pen first); a number in the list is a pause of that many seconds instead. `plan /End get` is when the last entry, or a pause after it, ends: a film's /Duration, or a scene's length. Keys with a small first letter are the author's, kept (`plan /Strokes get k get`, k counting strokes; /Item is the entry it came from). Errors name the entry (its place in the list, from 0) and the field. Inside a component the plan runs on the component's own clock (a component has no kept canvas, so `paintkept` draws everything reached so far); a component drawn into a persistent movie's scene cannot use it (place it in the overlay). /Cache c (an /along with /Reveal, or a /sweep) keeps the stroke's whole picture as pixels with `cachedlayer`, keyed [c k] (k the stroke's index): drawn once, then only put down through each frame's reveal, kept, live and in `paintall` alike, so the film is faster and the stroke rounds a few levels differently from one drawn directly; c names the plan, rand is put back after the stroke. Up to 10,000 strokes and 100,000 units (strokes and passes).

### `paintkept`

`plan  paintkept  -`

In a persistent movie's `scene`: lay what this step finishes, once, whole (/Paint given 1, or a soak's pass), in the order the units end (ties in plan order). Each unit is laid on the one step that reaches its time, at the declared rate whatever `--fps` says, so the kept canvas is the board painted in one go (`paintall`) to the pixel. In a pure movie it draws every unit finished by now.

### `paintlive`

`plan  paintlive  -`

In a persistent movie's `overlay` (shown, never kept): every stroke in progress, drawn from nothing as far as it has got, in the order it will be kept, and a stroke that has ended but is not yet on the kept canvas whole. Regrowing in the overlay is exact where pieces laid frame by frame are not, and nothing vanishes for a frame at any `--fps`. Soaks have nothing in progress. In a pure movie, call it after `paintkept`.

### `painttip`

`plan  painttip  x y angle k true | false`

Where the brush is: of the strokes being drawn now (started, not ended), the one begun last; its tip on an /along's path (with the path's direction there) or the middle of a sweep's front; k is its index in the plan (`plan /Strokes get k get` for its keys). false between strokes, and for a soak. For a cursor in `overlay`: `plan painttip { pop pop 6 0 360 arc fill } if`. For a pen that stays in sight between strokes, `paintpen`.

### `paintpen`

`plan  paintpen  x y k down true | false`

Where the pen is, all through the writing: over a plan's /along strokes, down (true) on the stroke being drawn (the one begun last), or up (false) between two: it rests where the last one ended and moves to where the next starts, to arrive as it starts (over the last 0.35 s of a longer gap). k is the stroke being drawn, or the next one. false before the first stroke and after the last. `plan paintpen { /down exch def pop pen } if` in `overlay` draws it (`x y pen`), and a pen drawn a little higher while down is false reads as lifted.

### `paintall`

`plan  paintall  -`

Every unit of the plan laid whole, in the order `paintkept` lays them: the finished board in one go, for a still, a poster or a reference to compare the last frame with.

## pkfigure: a rig for characters that dance

Load with `/pkfigure use`.

### `squashed`

`hop squash lean proc  squashed  -`

Run proc with a character's bounce: the origin on the ground under it, lifted by hop, squashed (squash < 1) or stretched (> 1) keeping its area, and leaned (x moves lean times y). Draw the figure standing on y = 0 and the squash stays anchored to its feet. No dictionary is open around proc.

### `limb`

`x y angle len r  limb  ex ey`

Fill an arm or a leg from the joint (x, y): len long, 2r thick, round at both ends, in the current colour. angle is from straight down, counter-clockwise (90 points right, -90 left, 180 straight up). Leaves where it ends, for a hand or a foot: `0.9 1.4 armR 0.7 0.14 limb 0.2 0 360 arc fill`.

### `eye`

`x y r opts  eye  -`

A cartoon eye about r wide either side of x, taller than wide. opts: /State /open (with two highlights), /blink (a line), /grin (shut tight, ^), /sleep (shut softly, a lid curved down); /Look how far it has turned right, in eye widths; /Ink and /Shine colours (roles or [r g b]).

### `mouth`

`x y w opts  mouth  -`

A cartoon mouth, its top edge centred at (x, y), w wide either side: a smile when shut, opening downward into a D with a tongue as /Open goes from 0 to 1. opts: /Open, /Ink, /Tongue.

### `spring`

`t freq damp  spring  u`

1 at t = 0, swinging about 0 at freq Hz and dying away at rate damp; 0 before. Multiply by how far a part was left behind by a jolt t seconds ago: an antenna's bobble, an ear, a tail lagging behind a hop, as a function of time and not of the last frame.

### `dancepose`

`beat  dancepose  pose`

A dance step as numbers, from a beat the caller reads (a tempo, an event track, a signal): beat is << /Beat index /Since seconds /Length seconds-per-beat /Loud 0..1 /Sing 0..1 >>. The pose has /Hop /Squash /Lean (for `squashed`), /ArmL /ArmR (degrees raised), /LiftL /LiftR /Spread (feet), /Eyes (/open /grin /wink) /Look, /Mouth (0..1) and /BobX /BobY (a bobble left behind). Eight moves, one a beat; louder beats hop higher, and a beat at /Loud 0.75 or more is a grin. Lengths are in body half-widths.

### `restpose`

`-  restpose  pose`

A pose standing still with the eyes softly shut: asleep, with the same keys as `dancepose`.

### `blendpose`

`a b u  blendpose  pose`

The pose u of the way from a to b: numbers in between, anything else (the eyes) a's until halfway and b's after. For settling from a dance into rest, or waking.

## pkpixel: a pixel font for signs and printers

Load with `/pkpixel use`.

### `pixelvariant`

`/new /face dials  pixelvariant  -`

Define /new as a copy of a pixel face with its dials changed: `/Round /Phosphor << /DotShape /round /DotSize 0.85 >> pixelvariant`. Dials: /DotShape /square or /round, /DotSize (fraction of the pitch, up to 4), /ScanGap (0 to below 1, square marks), /Interpolate (true adds dots between neighbours, round marks). The faces' own `pf-variant`, without its name in your dictionaries. Once, in setup; then `/Round findfont`.

### `pixelfont`

`rows  pixelfont  font`

A pixel font of 5, 7 or 9 rows, as a dictionary from character code to the character's columns (see `pixelcols`). The 7-row font has capitals, digits, lower case with descenders held to the last row and punctuation; the 5-row font has capitals, digits and punctuation; the 9-row font is the 7-row one with the descenders of g j p q y hanging below the baseline. Given the name of one of PSCat's pixel faces instead of a number (`/Diode7 pixelfont`; see `pixelface`), the same from that face's bitmaps: printable ASCII, a monospaced face's glyphs padded to its cell, psanim's degree sign lent. `font /Rows get` is the height in rows. Build it once, in setup (a face's columns are kept after the first call there; in a scene they are rebuilt every frame).

### `pixelface`

`name  pixelface  font`

`findfont` for PSCat's pixel faces, which `findfont` does not load by name (it hands back a substitute): the first call runs the face's file (lib/fonts/...) in a dictionary of its own, so nothing the file defines (pf-variant, PhosphorDict ...) lands among the movie's names; later calls find it. The faces: /Phosphor and /Phosphor-Scan (an 8x16 video terminal), /Pinpoint-Draft, /Pinpoint-NLQ and /Pinpoint-Sparse (a 9-pin dot-matrix printer; Sparse is 5 dots in a 6-column cell, for small print), /Diode7 and /Diode5 (LED signs). Another name must be a font that exists: a misspelt one is an error, not Helvetica. Call it in setup and keep the font (`/crt /Phosphor pixelface def`, then `crt 32 scalefont setfont` in the scene): called in the scene it loads the file again every frame. Printable ASCII only. The names are kept in one table in pkpixel.

### `pixelcols`

`font code  pixelcols  cols`

The columns of one character, left to right, each a bit mask: bit r (value 2^r) is the dot in row r, row 0 at the top. `cols length` is the width. A lower case letter the font lacks is set as its capital, any other character it lacks as a question mark.

### `pixeltext`

`font string  pixeltext  cols`

The columns of a line: each character's columns side by side with one blank column between, none after the last. Light the dots yourself: `cols i get 1 r bitshift and 0 ne`.

### `pixelpicture`

`[ (.#.) (###) ... ]  pixelpicture  cols`

The columns of a picture drawn as an array of row strings, # for a lit dot and anything else dark, top row first. Rows may differ in length; the width is the first row's.

## pkaudio: what audio visualizers share (bands, beats, silence)

Load with `/pkaudio use`.

### `audiorules`

`dict  audiorules  -`

Change pkaudio's rules, so every visualizer gates, beats and sleeps alike: `<< /Gate 0.1 >> audiorules`, any of /Gate (0.08: levels at or below it rest, for `gatelevel` and the held words), /BeatLevel (0.3: the least `audio.level` at an onset for a beat while no tempo is followed), /BeatGap (0.28 s between such beats at least), /QuietLevel (0.1) and /QuietFor (1.5 s: `audioquiet`), /BandLift (4: the most `bandgains` lifts a band), /BandEven (1: how far toward even `bandgains` goes, 0 to 1) and /BandFall (0.05: how far a band's peak falls a second while the sound is heard). Call it in setup. Inside a component it changes that component's rules only, so visualizers placed side by side each keep their own. An unknown key, a value that is not a number, a negative one, a /Gate of 1 or more, a /BandLift below 1 or a /BandEven above 1 is an error.

### `audiorule`

`/key  audiorule  v`

One of pkaudio's rules (`audiorules`) as it stands: `/Gate audiorule` is 0.08 unless a movie changed it. For a visualizer that inlines a rule in a loop too hot for the word that uses it, so it still follows `audiorules`. An unknown key is an error.

### `gatelevel`

`v  gatelevel  v'`

A level through the gate: 0 at or below /Gate (`audiorules`), then straight up to 1 at 1, so a quiet room shows still bars, not jitter. `/audio.level signal gatelevel`.

### `heldsignal`

`/name steps dt  heldsignal  v`

The largest of `steps` readings of signal name taken dt seconds apart back from now, each weighed down by its age (the newest by nothing, the oldest by (steps-1)/steps), then gated (`gatelevel`): a level that rises at once and falls in a straight line over steps*dt seconds. Read from the recorded past (`signalago`), so it needs no state and a live frame in silence can sleep. `/audio.level 4 0.04 heldsignal` falls over 0.16 s.

### `bandheld`

`k steps dt  bandheld  v`

`heldsignal` for audio band k (`audio.band.k`, k from 0 to 63, lowest first): `k 4 0.04 bandheld` for a bar, `k 6 0.05 bandheld` for a cap that falls over 0.3 s.

### `bandsheld`

`n steps dt  bandsheld  [ v ... ]`

`bandheld` for bands 0 to n-1, as an array, lowest first: `16 4 0.04 bandsheld`. The contract's producers give 16 bands unless asked for more (docs/audio.md).

### `heldbetween`

`/name t0 t1 n hold  heldbetween  [ v ... ]`

The readings of signal name at n times evenly from t0 to t1 (`signalbetween`'s grid, oldest first), each gated (`gatelevel`) and held: the largest of it and the value before, which falls to 1/e over hold seconds (0: no hold). A reading before time 0 (before the movie began) is 0. One input read whatever n is, and fixed times, so a quiet frame may ask: for a history drawn a row at a time, read on times that step with the clock (t0 and t1 multiples of the step) so the rows do not shimmer, and start t0 a few holds early, as the first values have nothing to hold. `/audio.band.3 t 1.25 sub t 38 0.3 heldbetween`.

### `bandgains`

`n  bandgains  [ g ... ]`

For each of bands 0 to n-1 (1 to 64), how much to lift its readings so that what it has reached lately meets what the loudest band has: 1 for the loudest band, up to /BandLift (4) for one far below it, 1 for every band before any has sounded; with /BandEven below 1 (0 to 1) only part of the way, the gain raised to it, so 0.5 keeps some of the music's tilt. On most music the treble is far quieter than the middle and rarely clears /Gate; lifted, it moves. What a band has reached lately is its peak, which rises at once to each reading and falls /BandFall (0.05) a second while the sound is heard and stands still while it is quiet (`audioquiet`'s rule, but a level reading above /QuietLevel counts until the next one, as in `audiophase`), so a quiet frame can sleep, and a passage quiet in every band stays quiet. Multiply a raw reading by its band's gain before gating it: `liftlevel`. One input read, O(1) a frame, the same live and offline. Opt-in: a visualizer that does not call it is unchanged. `16 bandgains /g exch def  /audio.band.12 signal g 12 get liftlevel`.

### `bandgainsat`

`n t  bandgainsat  [ g ... ]`

`bandgains` as they were at movie time t (now, if t is later): the gains for a reading of the past, so a loud note now does not change a history row drawn from a second ago. For a t in the past it is steady.

### `liftlevel`

`v g  liftlevel  v'`

v times g, at most 1, then gated (`gatelevel`): a raw band reading and its gain from `bandgains`, lifted before the gate so a quiet band can clear it. `/audio.band.12 signal 16 bandgains 12 get liftlevel`.

### `audiobeats`

`-  audiobeats  n`

How many beats there have been. A live feed has onsets, not beats (on a piano rag nearly every note is an onset), so the beats follow the music's tempo, found from the recorded bands: once the tempo is clear (some 3 s into the music), a beat every period, kept in line with the strongest flux and the bass, and none where nothing sounds (no `audio.level` reading above /QuietLevel just before it: the music stopped). While no tempo is followed (the first seconds, silence, music with no steady pulse), a beat is an accent: an onset (`audio.onset`) where `audio.level` reaches /BeatLevel and is 0.05 above its mean over the second before (before the first reading is silence, so a sound that starts with the readings is an accent), at least /BeatGap seconds after the last beat (`audiorules`); the level is judged up to 30 ms after the onset, and the beat counts from the first reading there that shows the accent (at the onset itself for a loud one), once it is in. A beat the tempo places just after an onset (up to 10 ms) counts at the onset. Where the producer gives beats itself (`audio.beat`, an analyzed file) those are the beats, all through the movie; an `audio.beat!` column with none in it (speech, a song with no clear beat) is the same as no column, so the beats are found as live. A beat is decided only from readings already recorded, so a beat once counted stays counted, live as offline (src/listen.rs has the rule).

### `sinceaudiobeat`

`-  sinceaudiobeat  seconds`

Seconds since the last beat (`audiobeats` says what a beat is); a million before the first. It changes every frame, so a frame that reads it never sleeps: for a flash, use `beatpulse`.

### `beatpulse`

`d  beatpulse  u`

1 at a beat (`audiobeats`), falling straight to 0 over d seconds, then 0 until the next: a flash or a kick in size. Steady at 0 between beats, so a live frame in silence can sleep, which one that reads `sinceaudiobeat` cannot.

### `onsetpulse`

`d  onsetpulse  u`

1 at each onset (`audio.onset`: every sound that starts), falling straight to 0 over d seconds, then 0 until the next. Steady at 0 between onsets, so a frame that reads it can sleep.

### `audiopattern`

`n  audiopattern  i`

Which pattern of n beats this is: 0 until the first n beats (`audiobeats`) have passed, so the n+1th beat starts pattern 1, and so on (the count less one, divided by n). For a visualizer that changes formation every 8 or 16 beats: `8 audiopattern 3 mod`.

### `audioquiet`

`-  audioquiet  bool`

True when no `audio.level` reading has been above /QuietLevel for the last /QuietFor seconds (`audiorules`; 0.1 and 1.5 s), or there is no level at all: the moment every visualizer goes to sleep. Draw a resting picture then, from steady reads only (the held bands, `beatpulse`, `onsetpulse`; not `sinceaudiobeat` or `now`), and a live host draws nothing until the sound comes back.

### `quietsince`

`-  quietsince  t`

The movie time `audio.level` was last above /QuietLevel (`audiorules`): now while it is, minus a million if it never was. Steady through a quiet, so a frame that reads it can still sleep: a picture that freezes where it was when the quiet began reads its signals at `quietsince`.

### `audiotempo`

`-  audiotempo  bpm`

The tempo the beats follow (`audiobeats`), in beats a minute: 0 while they follow none (before the tempo is clear, a beat from an accent, or two periods since the last beat). For a producer's `audio.beat`, the median of its last four intervals, from the third beat on. Steady between beats.

### `audiobeatphase`

`-  audiobeatphase  u`

How far through the beat now is: 0 at a beat, rising straight to 1 when the next is due a period later (held at 1 if it comes late); 0 while no tempo is followed (`audiotempo` is 0; a producer's `audio.beat` has one from its third beat). For motion in time between beats: `audiobeatphase 360 mul sin`. It changes every frame, as `sinceaudiobeat` does.

### `audiobeattime`

`n  audiobeattime  t`

The movie time of the nth most recent beat (`audiobeats`), 0 the newest: `0 audiobeattime` is `now sinceaudiobeat sub`. Minus a million when there have not been n + 1 beats, or they were let go (more than 100000 ago). Steady between beats, so a frame that reads it can sleep: a ring launched at each of the last few beats, `0 1 7 { audiobeattime ... } for`.

### `audiophase`

`/name base k  audiophase  phase`

The integral over time of base + k × the signal: a position whose speed follows the music, `/audio.level 0.2 1.5 audiophase` turns a little always and faster when it is loud. Each reading holds until the next, and the integral stops once no reading of the signal has been above /QuietLevel for /QuietFor seconds (for `audio.level`, when `audioquiet` turns true; a reading above it counts until the next one, however short /QuietFor is), so a quiet frame can sleep and the motion goes on from where it stopped when the sound comes back. It costs the same every frame, goes on across old readings let go, and is the same live and offline: a function of the readings up to now only. On a feed whose readings come on a steady grid (the audio contract's 10 ms rows), readings that arrive late never step it back. 0 before the first reading. A signal a host sets (not records) counts from 0 at its value each time it is set, and while it stands above /QuietLevel it never stops.

### `audiophaseat`

`/name base k t  audiophaseat  phase`

`audiophase` as it was at movie time t (now, if t is later): for something launched at t, `audiophase` minus this is how far it has travelled since, at the music's speed. A ring launched on each beat: `/audio.level 0.3 1.2 audiophase  /audio.level 0.3 1.2 0 audiobeattime audiophaseat sub`. For a t in the past it is steady, so it does not keep a frame awake; it costs at most a second of readings more than `audiophase`.

### `windphase`

`/name base k  windphase  phase`

`audiophase` with its stop eased: `audiophase` stops dead the moment `audioquiet` turns true, and this phase, from the moment the sound fell quiet (`quietsince`), goes on at the speed it had and slows to a stop over the quiet hold (/QuietFor), arriving at the very place `audiophase` stops. It covers the same ground, a third faster at first (u + u² − u³, u the share of the hold gone); while the sound plays it is `audiophase`, and a dip that ends within the hold leaves at most a quarter of its own travel to catch up. Once quiet it reads its phase at `quietsince` plus /QuietFor (or at the reading after `quietsince`, if that is later), so a quiet frame can sleep. The quiet is `audio.level`'s whatever signal is integrated. For a grid or a field that should coast to a stop, not halt: `/audio.level 0.4 1 windphase`.

### `windphaseat`

`/name base k t  windphaseat  phase`

`windphase` as it was at movie time t (`audiophaseat` with its stop eased): for a trail, or something launched at t on the same eased clock. It reads steady things once the quiet has come, given a t that is steady then (`quietsince` plus /QuietFor, not `now`).

### `audiorise`

`d  audiorise  u`

How far d seconds have gone since the sound came back, 0 to 1: 0 at the first `audio.level` reading above /QuietLevel after `audioquiet` was true, rising straight to 1 over d seconds, whatever d and however short the quiet was. 0 in the quiet, reading nothing that changes, so a quiet frame can sleep; 1 from d seconds after the restart, and through a dip shorter than the hold (no quiet). A reading above /QuietLevel counts until the next one, however short /QuietFor is, as in `audiophase` (so with one shorter than the time between readings `audioquiet` can be true up to a reading before the rise is 0). For a picture that comes up from its rest instead of jumping to full on the first frame of sound: `/up 0.3 audiorise def`, then multiply a brightness by it (eased, if wanted). A signal a host sets, not records, stands heard: 1. d must be above 0.

### `vizsize`

`aspect short  vizsize  [w h]`

The canvas for a visualizer laid out to a shape: aspect is the width over the height (the host passes its window's as the program's `/Aspect` param), short the short side in units. A wide shape keeps the height and grows the width, a tall one keeps the width and grows the height, so lines, text and circles drawn in units stay the same size whatever the shape. aspect is held to 0.2 to 5, and the long side is rounded to whole units, as /Size needs (so short must be whole too). `2 180 vizsize` is [360 180], the panel's size: `/Aspect 2 param /shape exch def` then `<< /Size shape 180 vizsize ... >> animation`, so load pkaudio before `animation`. Both must be numbers above 0.

## pkphysics: balls that bounce off pins and walls, rest and drop into pockets

Load with `/pkphysics use`.

### `worldnew`

`dict  worldnew  w`

A world of balls, made once in setup and kept by the movie (`/board << ... >> worldnew def`): a plain dictionary, so the engine's checkpoints keep it and a seek replays it. Fixed parts: /Pins [[x y r] ...] (a fourth number, [x y r kick], makes a bumper that throws a ball off at that much more speed), /Walls [[x0 y0 x1 y1 ...] ...] (each a line through two points or more: walls, rails, a curve from `worldarc`), /Pockets [[x y w h] ...] (a ball whose centre enters one, or whose move crosses it, is taken out and counted; [x y w h /pass] is a sensor, which counts each ball that enters and lets it go on), /Bounds [x y w h] (a ball whose centre leaves it is taken out, as lost). Rules, with their defaults: /Gravity [0 -980], /Radius 5 (every ball's), /Restitution 0.5 (0 to 1), /Friction 0.1, /Step 1/240 (the fixed step, seconds), /MaxBalls 256, /HitSpeed 40 (the least approach speed that is a hit), /SleepSpeed 12 and /SleepTime 0.4 (a ball that slow and touching something that long is asleep: it holds still and others rest on it), /WakeSpeed 80 (a sleeping ball struck harder wakes). Canvas units and seconds throughout. An unknown key or a malformed entry is an error. Read-only keys of w: /Pins /Walls /Pockets as given (a sensor's entry still ends in /pass: `0 4 getinterval aload pop` before drawing it), /Radius, /Time (seconds the world has run), /Balls (records [x y vx vy id rest]).

### `worldadd`

`w x y vx vy  worldadd  id`

Add a ball at x y moving at vx vy (canvas units a second); leaves its id, a number never used before in this world, or -1 if the world holds /MaxBalls already. In `step`, as balls are launched; in setup, for balls there from the start.

### `worldstep`

`w dt  worldstep  -`

Advance the world by dt seconds, natively, in fixed steps of /Step (the part of a step left over carries to the next call; at most a second a call): gravity, contacts with pins, walls and other balls (restitution, a little friction, so balls roll down rails; a contact that only grazes a wall does not bounce, so a rail of segments is smooth), sleep, pockets and bounds. A step is cut finer while a ball is fast, so none passes through a wall. In `step`: `board dt worldstep`. Deterministic: the same world, balls and steps give the same numbers to the bit, natively and in the browser. Charged to the budgets.

### `worldballs`

`w proc  worldballs  -`

Run proc for each ball with `x y id` on the stack, in the order they were added; draw with it: `board { pop 5 0 360 arc fill } worldballs`. No dictionary is open around proc.

### `worldevents`

`w proc  worldevents  -`

Run proc for each thing the last `worldstep` saw, in order, with `kind index ball` on the stack: /pin (index: the pin, in /Pins order; a hit at /HitSpeed or more), /pocket (the pocket; the ball is gone, or for a sensor went through) or /lost (index -1; the ball left /Bounds). In `step`, right after `worldstep`, to count, pay out or fire a jackpot. The scene runs less often than `step`, so for drawing read `worldpinage` and `worldpocketcount`, which keep every step's.

### `worldcount`

`w  worldcount  n`

How many balls are in the world.

### `worldmoving`

`w  worldmoving  n`

How many balls are awake: 0 once every ball has come to rest or gone.

### `worldcountin`

`w box  worldcountin  n`

How many balls have their centre in the box [x y w h] (its left and bottom edges in, its right and top out): balls in a tray, a lane, the top of the board. Reads /Balls, so the scene can call it too.

### `worldpinage`

`w i  worldpinage  s`

Seconds of world time since pin i was last hit (about 1e9 if never): a pin that flashes, `board i worldpinage 0.25 lt`.

### `worldpocketage`

`w i  worldpocketage  s`

Seconds of world time since a ball last dropped into pocket i, or entered it if it is a sensor (about 1e9 if never).

### `worldpocketcount`

`w i  worldpocketcount  n`

How many balls have dropped into pocket i, or for a sensor ([x y w h /pass]) how many times a ball has entered it.

### `worldremove`

`w id  worldremove  bool`

Take ball id out of the world: true if it was there. The other balls wake, so what it held up falls. No event, and no count changes; ids are still never reused, and a full world takes a ball again. In `step` (a change the scene makes is rolled back).

### `worldpocketclear`

`w i  worldpocketclear  n`

Take out every ball whose centre is in pocket i's box, and leave how many: empty a tray by giving it a sensor pocket ([x y w h /pass]) and clearing that. The other balls wake. No event, and no count changes. In `step`.

### `worldarc`

`cx cy r a0 a1 n  worldarc  pts`

The points of an arc as n straight pieces, [x0 y0 ... xn yn], from angle a0 to a1 (degrees, counterclockwise from +x as `arc`, either way round): a curved wall or the top of a launch rail, `/Walls [ 150 300 140 0 180 48 worldarc ]`.

## pkpachinko: pachinko games from a board, hooks and a skin

Load with `/pkpachinko use`.

### `pachinkonew`

`spec  pachinkonew  m`

A pachinko machine, made once in setup (`/m << ... >> pachinkonew def`) and kept by the movie's `step`, as a pkphysics world is: a plain dictionary. The board: /Pins [[x y r] ...] (the nails), /Spinners [[x y r spin] ...] (windmills: a hit adds spin degrees a second, which decays), /Bumpers [[x y r kick] ...], /Walls (as pkphysics's; end one with a name, [... /rail], /trim or /plain, to say how the default skin strokes it; the name /cups in the list is where the cups' walls go, else last), /Pockets [dict ...], each << /Cup [x y] (a cup whose floor centre is x y: its walls and its 14 by 9 pocket) or /Box [x y w h], /Role (/start, /win, /out, /foul or a tag of your own: the default skin draws /start red, the others blue), /Pay n (balls paid out from it), /Back true (the ball comes back to hand), /Pass true (a sensor: counted, the ball goes on), /Label (string) /LabelSize 9 >>. /Frame true (the default) adds the standard 300 by 420 frame: the arc and the rail, the launcher, the floor, a drain (/out) and a foul pocket at the rail's foot (/foul /Back), the lamps, the tray and the counter; false leaves the board to you. The game: /Start 100 (balls in hand, and a refill), /Seed, /Auto (true: the knob is held for ever), /Name and /Banner (the default header's), /Launcher << /At [19.6 124] /VX -12 /Power [754 816] (launch speed, empty to full gauge) /Clear [26 140] /Interval 0.25 (seconds between balls of a held stream) /Fill 1.2 (seconds to fill the gauge) >>, /Physics << /Radius 3.5 /Restitution 0.55 /Friction 0.06 /MaxBalls 160 /HitSpeed 30 >> (worldnew's rules), /Tray false (no tray: balls won go straight to hand), /TrayCap 180, /Stuck 0.4 (a ball asleep this long in the field is drained; 0: never), /Sound true (false: the machine makes no sound; see `pachinkostep`). Hooks, each called with the machine on the stack and no dictionary open: /OnLaunch {m power}, /OnPin {m i} (i in world order: nails, spinners, bumpers), /OnPocket {m pocket} (after its payout), /OnTick {m} (each tick the board is awake), /Busy {m -> bool} (true while the game is still animating, so the board stays awake). /Skin << /slot {proc} ... >> and /Palette << /key [r g b] ... >> replace the default skin's entries (`pachinkoscene`). Keys to read: /Hand /World /Tray /Level /Holding /Shots /ShotAt /Seed /Pockets (each with /Index and /From) /SpinAngle /Lamps.

### `pachinkostep`

`m  pachinkostep  -`

Run the machine for one tick, in `step` (`/step { m pachinkostep } def`). A press (the `click` event) turns the knob and the gauge fills while `mousedown` holds; letting go fires a ball at that power, a full gauge fires a stream while held. Then the world steps; each pocket pays out (every ball won flies from its pocket to the spout and drops into the tray, and /Hand takes it as it lands), spinners spin, the hooks run (/OnPin, /OnPocket, /OnTick), timed modes end, the tray feeds. It sounds (`sound`, unless the machine was made with /Sound false): a `tick` for each pin struck, pitched by the pin's height on the board (1200 Hz at the bottom of /Bounds to 2950 at the top, each row of nails its own note; a windmill a fourth lower) and panned to where it is, a `knock` for a bumper, at most 8 of these a tick; a `chime` for each ball into a pocket that pays (1568 Hz for a /start pocket, 1175 for the others); the jackpot's fanfare, four rising chimes from the tick a `/jackpot` mode starts (`pachinkomode`); and a `click` as each ball paid drops into the tray; at most 16 in all a tick (pocket chimes while fewer than 12 have sounded), so a game's hooks keep the rest of the engine's 64. A live host plays them only with its sound on. At 0 balls with nothing in play a press buys /Start more. When nothing has moved for a second (no ball, payout, press, spinner, mode, tray change, and /Busy false) it skips the world and says `stepsettled`, so a live host sleeps until the next press. Reads `now`, `frame`, `dt` and `steprate`.

### `pachinkoscene`

`m  pachinkoscene  -`

Draw the machine, in the scene (`/scene { m pachinkoscene } def`): the skin's procedures in order, each inside gsave with round joins and caps, given m and no dictionary open: /cabinet (calls /decor after the face), /lamps, /walls, /pockets, /pins (calls /nail {x y age} for each nail, /spinner {x y angle age} and /bumper {x y r age}; age is seconds since the pin was hit), /feature (your display: nothing by default), /balls (calls /ball {x y}), /tray, /counter, /launcher, /header, /hammer, /overlay (nothing by default). The default skin is the Starfall widget's look on the standard frame, coloured from /Palette: /body /trim /face /panel /rail /plain /start /cup /lit /label /drain /socket /bulb /glint /dim /well /screen /digits /warn /track /knob /text /alert /grip /gripheld /strike. While the mode /jackpot runs its lamps chase and its header shows /Banner for 7 seconds. Reads `mousedown` and `click` too, as a live host needs.

### `pachinkopay`

`m n x y  pachinkopay  -`

Pay out n balls from x y (a pocket, a boss): one leaves every other tick, flies to the spout and drops into the tray, and /Hand counts it as it lands. In `step`, from a hook. A pocket's /Pay calls it for you.

### `pachinkomode`

`m /name s  pachinkomode  -`

Start a timed mode for s seconds (or start it again): a fever, a bonus round, a jackpot. The machine stays awake while any mode runs and ends it when its time is up. In `step`, from a hook. The default skin chases the lamps and shows the banner while /jackpot runs.

### `pachinkomodetime`

`m /name  pachinkomodetime  t`

Seconds since the mode began, or -1 if it is not running: in a hook, or in the scene to draw it (`m /fever pachinkomodetime 0 ge`).

### `pachinkoreelpick`

`key odds n  pachinkoreelpick  [a b c]`

Three reels' symbols, each 0 to n-1, from a seeded key array (`[seed spins balls]`): one time in odds all three alike (a win), three times in ten the first two alike and the third one off (a reach), else no two first alike. The same key gives the same reels, so a session replays.

### `pachinkoreelat`

`from to stop t n  pachinkoreelat  p`

Where a reel is, in symbols (a real number), t seconds into a spin from symbol from to symbol to that stops at stop seconds: two turns and the way round, slowing to a stop, then a small settle. Draw it with `pachinkoreel`.

### `pachinkoreel`

`p n box cell proc  pachinkoreel  -`

Draw a reel strip of n symbols at position p (from `pachinkoreelat`), clipped to the box [x y w h], symbols cell apart: proc runs for each one in view with `s x y` (the symbol, its centre) and draws it. No dictionary is open around proc.

### `pachinkoburst`

`m [t0 x y rx ry n] t  pachinkoburst  -`

Draw n sparks bursting outward from the ellipse at x y (radii rx ry) t seconds after it began, for 2.6 seconds; t0 tells bursts apart in the seeded sparks (with m's /Seed). In the scene: `m [0.6 150 290 48 30 70] m /jackpot pachinkomodetime 0.6 sub pachinkoburst`.

### `pachinkolamps`

`m pts t  pachinkolamps  -`

Draw bulbs at the points [[x y] ...] in m's palette (/socket /bulb /glint /dim): unlit while t is negative, else a wave of light chasing round them t seconds in, a new colour each lap. The default /lamps is `dup /Lamps get 1 index /jackpot pachinkomodetime pachinkolamps`.

