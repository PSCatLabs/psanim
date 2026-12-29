# Type: text in boxes, kinetic type, counters, captions

```postscript partial
/pktype use        % loads pkstage and pkmotion too
```

Scene bodies below run on a 640x360 canvas, 4 seconds, libraries loaded.
`psanim api pktype` lists every word. Set a font before any of these
(`/title 40 face`): they measure with it.

## Contents

- [Text in a box](#text-in-a-box)
- [A stack of lines](#a-stack-of-lines)
- [Type up the side: turned lines and stacked letters](#type-up-the-side-turned-lines-and-stacked-letters)
- [Paragraphs](#paragraphs)
- [Kinetic type](#kinetic-type)
- [Tracking](#tracking)
- [Outline type](#outline-type)
- [Marking a word](#marking-a-word)
- [Numbers that count](#numbers-that-count)
- [Typing](#typing)
- [Text in any language](#text-in-any-language)
- [Emoji](#emoji)
- [Pixel faces: terminals, printers, LED signs](#pixel-faces-terminals-printers-led-signs)
- [Captions](#captions)
- [End credits](#end-credits)
- [Mathematics](#mathematics)
- [Hierarchy](#hierarchy)
- [An opening crawl](#an-opening-crawl)

## Text in a box

`(text) box /anchor showin` sets a line in a box; `fitface` picks the
largest size that fits, so a headline fills its column whatever the
words.

```postscript
ground
canvasbox 8 vmin inset 0.45 splity /low exch def /high exch def
/fg ink (FITS THE BOX) high /display fitface  (FITS THE BOX) high /c showin
/body 20 face /muted ink (centred in the lower box) low /c showin
(top right) low /ne showin  (bottom left) low /sw showin
```

`fitface` fits the string's width to the box's width and its capital
height to the box's height, whichever binds first. `showin` does not
shrink or wrap: a string wider than its box overflows it (use `fitface`
first, or `paragraph`).

`(text) box /anchor placetext` moves to where `showin` would start,
without showing: that is how `kinetic`, `typewrite` or anything else
that starts at the current point is put in a box.

```postscript
ground
/b canvasbox 10 vmin inset def
/fg ink (IN A BOX) b /display fitface
(IN A BOX) b /c placetext (IN A BOX) /glyphs 0.06 /mask-up kinetic
```

`(text) textbox` is the box a string would cover at the current point,
and `(text) (part) partbox` the box of one word of it: targets for
plates, markers, notes and camera moves. `capheight` is how tall the
capitals of the current font are, measured from the face.

## A stack of lines

A title of several lines, each as large as its column allows, is
`textflow`: it stacks lines from the top of a box down, each placed by
the one above it, so the block holds together in any shape of frame.
Rows cut at fixed fractions of the page (`rows`, `subbox`) do not: a
short word fitted to a wide row is as tall as the row lets it be, and
the space around it changes with the frame.

```postscript
ground
/title [ (WE MAKE) (THINGS) [ (that move) << /Role /body /Size 5 vmin >> ] ]
       canvasbox 8 vmin inset << /Role /display /Gap 4 vmin >> textflow def
/fg ink title { showline } forall
```

You get a list of lines back, one for each item, in order. Compute it in
setup when the words and the frame are fixed. A line is used in one of
three ways:

- `line showline` shows it, in its face, size and place.
- `line /glyphs 0.05 /mask-up kinetic` brings it in: a line goes where
  `kinetic` takes a string. (By `/words`, as always, spaces at the start
  are dropped and several in a row are one.)
- `line placeline` selects its face, moves to its start and leaves its
  text, for any word that starts at the current point:
  `line placeline 0 1 ramp typewrite`, `line placeline true charpath`.

`line /Box get` is the box its capitals cover: hang a rule, a note or a
picture on it. Do not call `fitface` on it to set the line again: that
takes the capitals as 0.72 of the size, and comes out smaller.

An item is a string, fitted to the width of the box; `[ (text) << ... >> ]`,
with options of its own; or a number, an empty slot that high and as
wide as the lines stand together (`[ 0.8 vmin << /Gap 5 vmin >> ]`, with
a gap of its own). The options:

| key | default | |
|---|---|---|
| `/Role` | `/display` | a theme role or a font name |
| `/Size` | fitted | set the line at this size (smaller only if the box is too narrow for it) |
| `/Track` | 0 | extra space between letters, in ems ([Tracking](#tracking)) |
| `/Gap` | `3 vmin` | the space above the line |
| `/Align` | `/left` | or `/center`, `/right` |
| `/VAlign` | `/top` | or `/middle`, `/bottom`: the stack in the box |
| `/OneSize` | `false` | `true`: all the fitted lines at the size of the widest |
| `/Turn` | 0 | `90` or `-90`: the stack reads up or down the box ([turned lines](#type-up-the-side-turned-lines-and-stacked-letters)) |
| `/Outline`, `/Fill` | plain type | type as an outline, and how far it has filled ([Outline type](#outline-type)) |

`/VAlign`, `/OneSize` and `/Turn` are the stack's; the others can be a line's own.
When the stack is too tall, the fitted lines shrink together, so their
edges still line up, inside the box's sides; a line with a `/Size` keeps
it until the fitted ones are no larger than it (`psanim check` has a note
when one comes out smaller than its `/Size`). The one fitted line that
does not reach the others' edges is a very short one over a long one
(`(I)` over `(REMEMBER)`): it is held to 8 times the size of the
smallest, in every frame. That is what happens to
short lines in a wide frame: the block is as tall as the box and
narrower. Look at every shape, `/Align` it for that (`/center` in the
middle of a wide frame), and to fill the width use fewer or longer lines
or a smaller `/Gap`; `line /Box get 2 get` is how wide a line came out. An empty string takes no room and keeps its place
in the list, so a language with no subtitle needs no other layout. The
letters themselves stand flush, not their side bearings, and a descender
or an accent hangs in the gap, which opens only when it would be more
than half filled; those of the first and the last line stay inside the
box.

Each line on its own time, with a rule that follows the first one:

```postscript
/rows [ (BIG IDEAS) 0.8 vmin (IN SMALL STEPS) ]
      canvasbox 8 vmin inset << /Align /center /VAlign /middle /Gap 5 vmin >> textflow def
ground /fg ink
rows 0 get /glyphs 0.05 /mask-up kinetic
0.6 [/unroll 0.5] { /accent ink rows 1 get /Box get boxpath fill } enters
1 { rows 2 get /words 0.15 /rise kinetic } after
```

The same for a list of any length: `title 0.3 { pop /glyphs 0.03 /rise
kinetic } cascade`.

## Type up the side: turned lines and stacked letters

Two different things are called vertical type.

**A turned line** runs up or down the side of the frame, its letters
lying on their side. That is `/Turn` on a `textflow`: 90 reads up, -90
reads down. The box is the one on the page, tall and narrow, and the
lines are as long as it is high:

```postscript
ground
canvasbox 6 vmin inset 0.3 splitx /rest exch def /side exch def
/up [ (SIDEWAYS) 0.8 vmin [ (reads upward) << /Role /body /Size 4 vmin >> ] ]
    side << /Turn 90 >> textflow def
/fg ink up 0 get /glyphs 0.05 << /Motion /rise /Vector true >> kinetic
0.4 [/unfold 0.5] { /accent ink up 1 get /Box get boxpath fill } enters
/muted ink 0.7 { up 2 get showline } after
/fg ink (THE REST) rest /display fitface (THE REST) rest /nw showin
```

`/Align` and `/VAlign` go by the turned type: `/left` is where a line
starts (the bottom reading up, the top reading down), and the first line
is the left one reading up, the right one reading down. `line /Box get`
is still a box on the page, so what hangs on it is drawn as for any other
line. A motion moves in the frame's directions, so `/mask-up` slides a
turned letter along its line; with `/Vector true` it rises from its own
baseline. `placeline` leaves the coordinates turned, so that a caret or a
marker drawn with the text lies along it: put it between `gsave` and
`grestore`.

**Letters stacked upright**, one over the other, are a `textflow` of
letters, centred and at one size:

```postscript
ground
/letters [ (T) (I) (M) (E) ] canvasbox 8 vmin inset
         << /Align /center /OneSize true /Gap 2 vmin >> textflow def
/fg ink letters 0.12 { pop /whole 0 /pop kinetic } cascade
```

Capitals and few of them: a tall word is read letter by letter. For a
string known only when the film runs, `[ 0 0 moveto str { pop } eachglyph ]`
is its list of letters (with a face selected).

To turn any other drawing in a box, turn the canvas inside it. `width`,
`height` and `canvasbox` are then those of the turned page:

```postscript
ground
[ 40 40 120 280 ] {
  width 0 translate 90 rotate
  [ 0 0 height width ] {
    /surface ink canvasbox boxpath fill
    /body 22 face /fg ink (a paragraph that reads up the page) canvasbox 12 inset /left paragraph
  } within
} within
```

## Paragraphs

`(text) box opts paragraph` wraps and sets text. `opts` is `/left`,
`/center` or `/right`, or `<< /Align /center /Leading 1.4 /VAlign
/middle >>`. `\n` forces a break. `textlayout` returns the lines and
their places instead of drawing them.

```postscript
ground /body 20 face /fg ink
(A frame is a function of its time. Nothing is remembered from one frame to the next, so any frame can be drawn alone.)
canvasbox 12 vmin inset << /Align /center /VAlign /middle /Leading 1.5 >> paragraph
```

## Kinetic type

`(text) /unit gap spec kinetic` shows a line at the current point with
each unit (`/glyphs`, `/words`, `/whole`) entering by a motion, `gap`
seconds apart. It runs on the current clock: wrap it in `after` or a
script step to start it later.

```postscript
ground
/display 64 face /fg ink
60 210 moveto (MOVE) /glyphs 0.07 /mask-up kinetic
/title 34 face /accent ink
1 { 60 150 moveto (one word at a time) /words 0.15 /rise kinetic } after
/body 20 face /muted ink
2 { 60 100 moveto (and a whole line at once) /whole 0 [/wipe-right 0.8] kinetic } after
```

A wrapped paragraph: `kineticparagraph`, with `/lines` as a further unit.

```postscript
ground /title 30 face /fg ink
(Every line of this paragraph rises into place, one after the other.)
canvasbox 10 vmin inset << /Align /left /VAlign /middle /Leading 1.5 >>
/lines 0.25 /mask-up kineticparagraph
```

To take kinetic text away, put it inside a scope with an end and wrap it
in `leaving`:

```postscript
ground /display 56 face /fg ink
0.3 3.2 { [/fade 0.5] { 320 (GONE SOON) stringwidth pop 2 div sub 160 moveto
                         (GONE SOON) /glyphs 0.05 /pop kinetic } leaving } during
```

For effects `kinetic` does not have, use the iterators directly:
`eachglyph`, `eachword` (and the core `eachspaced`, `eachonpath`) call
your procedure per unit with `(unit) i` on the stack and the current
point set; combine with `staggered`, `rank` and any motion.

```postscript
ground /title 40 face
120 160 moveto
(from the middle out) {
  /i exch def /w exch def
  i 4 /center rank 0.25 { /pop { /accent2 ink w show } entering } staggered
} eachword
```

## Tracking

Space between the letters is `/Track`, in ems, so it holds at any size:
0.05 to 0.2 for a line of capitals, a little below 0 (-0.02) for a very
large one. It is an option of a `textflow` line and of `kinetic`, where
it goes in the motion's dictionary:

```postscript
ground
/label [ (A SPACED LABEL) ] canvasbox 10 vmin inset
       << /Role /body /Size 5 vmin /Track 0.18 /Align /center /VAlign /middle >> textflow 0 get def
/muted ink label showline
/body 18 face /accent ink
40 40 moveto (from the current point) /glyphs 0.03 << /Motion /rise /Track 0.1 >> kinetic
```

There is no gap after the last letter, so a centred or right-aligned line
is where it looks.

**Tracking out** (or in) is a `/Track` that changes. The line opens from
the side it is aligned by, or from its middle with `/Align /center`, and
its letters keep their size:

```postscript
/l [ (HORIZON) ] canvasbox 10 vmin inset
   << /Size 9 vmin /Align /center /VAlign /middle >> textflow 0 get def
ground /fg ink
l /whole 0 << /Motion /fade /Seconds 1 /Track 0 4 /cubic-out tween 0.05 0.5 between >> kinetic
```

Give the number to `kinetic`, not to `textflow`: a fitted line whose
`/Track` changes there is fitted again on every frame, and shrinks as it
opens. To end exactly as wide as the box, fit the line with the final
`/Track` and let `kinetic` count up to it. Type that tracks for longer
than it takes to read should do it slowly: 0.1 em a second is a drift.

In your own loops, `(text) track { ... } eachspaced` and `spacedwidth`
do the same in canvas units.

## Outline type

`/Outline` draws type as its outline, so many ems thick, and `/Fill` says
how far the inside has filled, from 0 (hollow) to 1 (plain type). They go
where `/Track` goes: on a `textflow` line, or in `kinetic`'s dictionary,
which also takes a line's own:

```postscript
ground
/title [ (MAKE IT) [ (HOLLOW) << /Outline 0.02 >> ] ] canvasbox 8 vmin inset
       << /VAlign /middle >> textflow def
/fg ink title 0 get showline
title 1 get /glyphs 0.05 << /Motion /rise /Fill 1.5 2.5 /cubic-inout tween >> kinetic
```

The outline is centred on the letter's edge, half of its thickness inside
and half outside, and it thins to nothing as the letter fills: at `/Fill 1`
it is the plain line. The box is the filled line's, so hollow type reaches
half a thickness past it, a hundredth of its size at 0.02; tight letters
(`/Track` below 0) can touch. 0.015 to 0.03 em is a fine line, 0.05 a
heavy one; keep it above a pixel (0.02 of a 30-unit
size is a grey haze). It needs large, bold type: in a light face the two
sides of a stroke meet. A pixel face has no outlines and is shown as it
is; an emoji becomes a line drawing, and takes its colours as it fills.

**Filling letter by letter**, or by any motion, is the filled line
entering over the hollow one. The outline stays there, so the letters end
half its thickness larger all round. A second colour works the same way,
with the outline drawn last:

```postscript
/l [ (IGNITE) ] canvasbox 10 vmin inset
   << /Outline 0.025 /Align /center /VAlign /middle >> textflow 0 get def
ground
/fg ink 0.8 { l /glyphs 0.12 << /Motion /wipe-up /Seconds 0.6 /Fill 1 >> kinetic } after
/accent ink l showline
```

To draw the outline on like a pen, use its path:
`line placeline false charpath 0 u trimpath stroke` (untracked).

## Marking a word

```postscript
ground /title 36 face
90 170 moveto
/accent ink (the important word here) (important) partbox 1 2 /cubic-inout tween marker
/bg ink 90 170 moveto (the important word here) show
% (dark text over the marker; on the words outside it, draw the line again in /fg first)
/fg ink 3 setlinewidth 90 110 moveto (underlined as it is said) textbox 2 3 /cubic-out tween underline
/body 22 face 90 110 moveto (underlined as it is said) show
```

`marker`, `underline` and `strikethrough` (a straight line through a
word: `box u strikethrough`) keep the current point. For a hand-drawn ring
or a strike-through use pkdiagram's `circled` and `struck` on the same
boxes.

## Numbers that count

A counter is a tween through `fmtnum` (thousands separators: 2,907) or
`fmtfixed` (none: 2907; right for years and identifiers). `n width
zeropad` gives (07), `seconds fmtclock` gives (01:05). `showright` keeps the last digit still while the number
grows.

```postscript
ground
/display 70 face /fg ink
520 170 moveto  0.3 3 /cubic-out tween 0 1284500 between 0 fmtnum showright
/body 20 face /muted ink 520 130 moveto (frames rendered) showright
/title 30 face /accent ink
520 70 moveto  0.3 3 /cubic-out tween 0 99.2 between 1 fmtnum (%) strcat showright
```

## Typing

```postscript
ground /mono 24 face /good ink
60 180 moveto (psanim render film.ps -o film.mp4) 0.4 2.6 ramp typewrite
```

### Typing like a person

`typewrite` reveals a string at an even rate. A person does not: keys come
in bursts, words are separated by longer gaps, there is the odd thinking
pause, and now and then a finger slips to a neighbouring key and the
mistake is backspaced and fixed. `typingplan` makes that schedule from a
seed, once, in setup; `typedat` then answers what is on the line at any
time, so it stays a pure function of the clock. Another seed types the
same text another way; `/Typos 0` types it cleanly; `/Slips [4]` makes
the fifth character slip for certain.

```postscript
%!PS
<< /Size [640 360] /Duration 6 /FPS 30 /Background [0.03 0.05 0.04] >> animation
/pktype use
/line (git push origin main) 11 << /Think 0.4 /Slips [5] >> typingplan def
/scene {
  /mono 28 face /good ink
  40 200 moveto (> ) show
  line now typedat show
} def
```

A whole terminal session is data too. `sessionplan` takes prompts, typed
commands, output that arrives at once (`/out`) or line by line (`/lines`),
a line redrawn in place (`/progress`), waits and marks, and `screenat`
gives the character grid at any time (the screen scrolls when it fills).
Because the screen is a function of time, the screen a moment ago is
`t 0.1 sub screenat`: that is how the catalog's `/terminal` fades text
out like a phosphor. For a screen to look at, place that entry; to act
when the session reaches a point, give it the plan and ask `plan /name
planmark` (see [catalog.md](catalog.md)).

Both plans type a character per key, as `charcount` counts them: an
accented letter, a flag or a joined emoji such as 👨‍👩‍👧 arrives whole and
is erased whole, `typedat` never ends inside one, and `screenat` counts
its columns, and the cursor's, in characters. Slips happen only on ASCII
letters. Show the text in a `face` font so it reads as UTF-8.

```postscript
%!PS
<< /Size [640 200] /Duration 4 /FPS 30 /Background [0.03 0.05 0.04] >> animation
/pkstage use
/msg (see you at 6 👍🏽 — Zoë) 4 << /Think 0.3 >> typingplan def
/scene { /mono 26 face /good ink 40 90 moveto msg now typedat show } def
```

```postscript
%!PS
<< /Size [640 360] /Duration 7 /FPS 30 /Background [0 0 0] >> animation
/pktype use
/session [
  [/type (make test)] [/lines (cc a.c\ncc b.c\nlink) 0.25]
  [/mark /ran] [/out (all 12 tests passed)]
] 3 << /Prompt ($ ) >> sessionplan def
/scene {
  /mono 24 face /good ink
  session now 9 50 screenat pop pop
  /rows exch def
  0 1 rows length 1 sub { /i exch def 40 320 i 28 mul sub moveto rows i get show } for
  session /ran planmark now lt { /accent ink 40 30 moveto (the tests ran) show } if
} def
```

## Text in any language

A font chosen with `face` reads its strings as UTF-8: write the text as it
is, in a `.ps` file saved as UTF-8. Accented Latin, Greek, Cyrillic, signs
(→ ≠ ± €) and colour emoji (👋🏽 🇯🇵 👨‍👩‍👧, flags, skin tones, keycaps and
ZWJ sequences joined) draw from the font's own face or from PSCat's
fallback faces, and `stringwidth` measures what `show` draws, so
`showin`, `fitface`, `paragraph`, `kinetic` and `captions` place it right.

```postscript
ground /title 40 face /fg ink
(Grüße · Привет · Γειά σου) [40 220 560 80] /c showin
/body 30 face /accent ink
(¡Hola! 👋🏽  café ☕  1 → 2  🇫🇷 🇧🇷 🇺🇦) [40 120 560 60] /c showin
```

The words that step through a string by character (`typed`, `typewrite`,
`eachglyph`, `eachspaced`, `eachonpath`, `spacedwidth`, `kinetic`'s
`/glyphs`, the karaoke in `captions`, the code block's `/Reveal`) step
the way the current font reads. In a `face` font that is by what a reader
calls a character, the string's grapheme clusters: `é` (one code point or
`e` and a combining accent), `🇫🇷` and `👨‍👩‍👧` are one each, and these
words do not cut them. A byte that is not well-formed UTF-8 is a
character of its own (PSCat draws it as one replacement box). In a font
chosen with `findfont`, which reads bytes, they step by byte, as they
always did. `(text) charcount` counts the text's characters as UTF-8,
whatever the font. Cutting a string yourself with `getinterval` can still
split a character: cut with `typed` instead.

```postscript
ground /display 56 face /fg ink
(Olá 👋🏽 🌍) [40 140 560 100] /c placetext (Olá 👋🏽 🌍) /glyphs 0.12 /pop kinetic
/body 26 face /muted ink 60 80 moveto (Ωμέγα 🧑🏽‍💻) 0 3 /linear tween typewrite
```

**Where it stops.** Korean, Japanese, Chinese, Thai, Arabic, the Indic
scripts, Armenian, Georgian and Ethiopic have no face in the chain: each
of their characters draws as an empty box, and `psanim check` (and
`frame`) says which, once per character. Hebrew draws, but left to right:
PSCat does no shaping or bidi. Fallback
faces are regular weight, so a bold title's accented capital that comes
from a fallback is lighter than its neighbours.

A font chosen with `findfont` still reads bytes, one character each, as
PostScript always has. `/Helvetica findfont unicodefont 24 scalefont
setfont` makes it read UTF-8; `check` warns when UTF-8 text is shown in a
font that reads bytes. Symbol and ZapfDingbats keep their codes (`sym`
relies on that), and so does a font that states which it wants.

**Moving a film from before UTF-8 text.** Two things read differently in
a `face` font, on purpose:

- `'` and `` ` `` are the typewriter apostrophe and the grave accent, as
  in Unicode, where a byte font draws the curly ’ and ‘ of PostScript's
  standard encoding. For curly quotes, type them: `(it’s “here”)`.
- A Latin-1 escape such as `(caf\351)` is not UTF-8: it draws a
  replacement box and `check` warns. Write the character itself
  (`(café)`), or keep the font reading bytes by choosing it with
  `findfont`.

`check` and `frame` report text warnings; `render` and `sheet` do not, so
run `check` on a film before rendering it.

The emoji art is Twemoji (CC-BY 4.0): a film that shows it should say so,
for example in its README: "Emoji graphics by Twemoji (Twitter, Inc and
other contributors), CC BY 4.0".

## Emoji

`face` fonts draw real colour emoji (above). psanim also draws twelve of
its own, which predate them: `emojinames` lists them (smile laugh wink sad
cool heart thumbsup party fire check rocket eyes). They are flat, round and
in one style, paint in their own colours, and scale to any size without a
font.

`/name emoji` draws one as if it were a letter of the current font: sized
to it, sitting on its baseline, and the current point moves past it.
`(text) emojitext` shows a string in which `:name:` is the emoji (anything
else with colons, like 9:41, stays text). `/name x y size emojiat` puts one
anywhere, as big as you like, for a reaction or a stamp.

```postscript
ground /title 34 face /fg ink
60 290 moveto (Shipped it :party: thanks :heart: all) emojitext
/body 22 face /muted ink
60 230 moveto (:smile: :laugh: :wink: :sad: :cool: :heart:) emojitext
60 190 moveto (:thumbsup: :party: :fire: :check: :rocket: :eyes:) emojitext
/rocket 500 110 120 emojiat  /fire 590 70 50 emojiat
```

Wrap text that has emoji with `emojilines`, which counts each as the
emoji it will be drawn as (`wraplines` would count its seven letters), and
show the lines with `emojitext`. `emojitextwidth` is the width a string
will take.

```postscript
ground /body 22 face /fg ink
(Dinner is at eight :party: bring a friend :smile: and an appetite :fire:)
300 emojilines
/y 250 def
{ 60 y moveto emojitext /y y 34 sub def } forall
```

A conversation of text messages, with these in it, is the `chat` entry of
the [catalog](catalog.md).

## Pixel faces: terminals, printers, LED signs

PSCat has four pixel fonts, seven faces, for things made of dots:

| Face | What it is | One font pixel on one unit at |
|---|---|---|
| `/Phosphor`, `/Phosphor-Scan` | a video terminal, 8x16 cell, square pixels (`-Scan` leaves a dark gap between scan lines) | 16 |
| `/Pinpoint-Draft`, `/Pinpoint-NLQ` | a 9-pin dot-matrix printer, round dots (`-NLQ` adds a dot between neighbours) | 9 |
| `/Pinpoint-Sparse` | the same printer on a sparser grid: 5 dot columns and a dark sixth (Draft has 7 and an eighth), one-dot strokes, a one-dot period; for small print and for a device that draws its own dots | 9 |
| `/Diode7` | an LED sign, 7 lamps high and a descender row, proportional | 8 |
| `/Diode5` | an LED strip, 5 lamps high, capitals only | 5 |

`/Pinpoint-Sparse` (PSCat's working name) was drawn for psanim's Banner,
where Draft's small print ran together. PSCat's agent learned pkpixel's
column format from psanim's own 9-pin font; on a 5 by 7 grid many letters
have one legible form, so PSCat counts 27 of its drawn glyphs dot for dot
the same as psanim's (E F H L O T U X Z, o x z, 0 8 and some punctuation),
and elsewhere it uses forms of its own.

`findfont` does not load them by name: asked for one that was never
loaded, it quietly gives you Helvetica. `/name pixelface` (pkpixel) is
`findfont` that loads the face's file first, and fails on a name that is
neither a face nor a font that exists. **Call it in setup and keep the
font**; in the scene only scale it. A frame starts from the VM as setup
left it, so a face first asked for in the scene is loaded again every
frame (about 30 ms a frame for Phosphor, measured on a busy machine, against
0.2 ms when it was loaded in setup). Size a face at a whole multiple of the
number in the table and its pixels land on whole units.

```postscript
%!PS
<< /Size [1280 720] /Duration 4 /FPS 30 /Background [0.03 0.04 0.05] >> animation
/pkpixel use
/crt  /Phosphor pixelface def                   % in setup: loads lib/fonts/phosphor.ps once
/lamp /Diode7 pixelface def
/scene {
  0.3 1 0.5 setrgbcolor  crt 48 scalefont setfont         % 3 units a pixel
  80 560 moveto (READY.) show
  80 490 moveto (LOAD "BOOT",8) 0 now 0.12 div cvi 13 min getinterval show
  1 0.25 0.1 setrgbcolor lamp 64 scalefont setfont         % 8 units a lamp
  80 200 moveto (ALL SYSTEMS GO) show
} def
```

They are printable ASCII only: no block cursor (draw a rectangle), no
degree sign, no box drawing. The colour is the current colour, so a face
glows under `glowing` like any drawing. The dials (dot shape, dot size,
scan gap, in-between dots) are set by making a variant once, in setup:
`/Phosphor-Round /Phosphor << /DotShape /round /DotSize 0.85 >> pixelvariant`,
then `/Phosphor-Round findfont` in the scene.

`pixelface` runs a face's file in a dictionary of its own. Running the file
yourself, `(lib/fonts/phosphor.ps) run`, defines its names in your current
dictionary and overwrites any of yours with the same name: `pf-variant`,
which all four files define. With `pixelface` you need not avoid it.

Each face's bitmaps are also data. `/Diode7 pixelfont` gives them as the
column masks `pixelcols` and `pixeltext` read (the same shape as pkpixel's
own 5, 7 and 9 row fonts, `font /Rows get` the height), for lighting LEDs
or striking pins one at a time. Build it in setup too: in a scene the face is
loaded and converted every frame (about 15 ms).

The catalog's devices take a face:

- `/terminal` with `/Font /Phosphor` sets its session in the face (default
  Courier-Bold).
- `/dotmatrix` with `/Face /Pinpoint-Draft` prints Pinpoint's letters, 7
  dots wide on the same 9 pins; `/Quality` still chooses one pass or two.
  A `/Banner`'s big letters take the face's shapes too, so each is 7 columns
  and its page 24 lines, not 18. Draft's period is 2 by 2 dots, and its
  columns are closer together than psanim's: at a small print size its
  strokes run together and dotted leaders read as small squares, where
  psanim's own font still shows separate pins.
- `/dotmatrix` with `/Face /Pinpoint-Sparse` keeps psanim's geometry: 5
  dots in a 6-column cell, the same dot pitch and size, a one-dot period,
  so a full-width banner letter is still 6 columns and 18 lines. A
  banner's times follow its letters' shapes, so they can move a little:
  `HELLO` takes the same time in both, but psanim's `I` is 3 columns and
  Sparse's 5, so a banner `I` runs 5.94 s in psanim's font and 6.19 s in
  Sparse, and `A` 6.42 s against 6.38 s. Check a film's page breaks and
  tears after switching. The letter shapes change (59 of the 95 printable
  characters differ as printed, among them the digits 1 to 7 and 9 and
  A B C D G M N R S W). Its `#` is 5 dots high where psanim's is 7
  (16 dots against 20), so banner letters built from `#` print lighter.
- `/ledmatrix` with `/Font /Diode7` or `/Diode5` lights the face's lamps;
  Diode7's lower case needs a grid 8 rows high for its descenders. Copy in
  capitals never lights that row, so a 7-row sign takes Diode7 as it is.
  With psanim's own 5-row font (a grid under 7 rows), `/Lower true` sets
  lower case as lower case, from a table in the entry: x-height 3 rows,
  a c e o s and g j p q y a row taller. Without it lower case is set as capitals there.
- `/clock-ledsign` with `/Font /Diode7` shows the time in Diode7's digits.

The face names live in one table at the top of pkpixel, so a rename
touches one line there. The gallery's *Boot Sequence* uses all three
devices; *Builds Passed* and *Ship It* set their terminals in Phosphor and
*News Sign* lights Diode7 and Diode5. *Banner* keeps psanim's own 9-pin
font: in Pinpoint-Draft its header read less like pins, and in
Pinpoint-Sparse the header was as good but the big `#` letters were lighter.

## Captions

`[ [t0 t1 (text)] ... ] box opts captions` shows each caption in its
time, at the bottom of the box, on a plate. `/Karaoke true` lights the
words up across the caption's time.

```postscript
ground
/accent ink 320 200 now 30 mul 40 add disc
[ [0.2 1.9 (captions sit at the bottom of a box)]
  [2.1 3.9 (and can light up word by word)] ]
canvasbox 5 vmin inset << /Karaoke true /Size 20 >> captions
```

## End credits

`sections opts credits` rolls credits upward at a constant rate, as at
the end of a film. `sections` is an array of entries, each an array that
starts with a name:

| Entry | Sets |
|---|---|
| `[/heading (Cast)]` | a heading, centred, in the title face and the accent colour; a third element scales it: `[/heading (THE END) 2.5]` |
| `[/pair (Director) (Name) (Name2)]` | the role right-aligned on the left of a gutter, its names left-aligned on the right |
| `[/name (Name) (Name2)]` | centred names, one to a line |
| `[/text (a note)]` | a centred note, smaller and muted |
| `[/space n]` | n lines of space |
| `[/proc { ... } h]` | a slot h high: the procedure runs with the origin at its centre, over the column's centre (a logo) |

`opts` is a dictionary, every key optional. The roll moves through
`/Box` (the canvas) and everything is sized from the box: `/Size` is the
size of the names (4% of the box's shorter side), `/HeadingSize`,
`/RoleSize`, `/TextSize`, `/Leading`, `/Gutter` and `/HeadingGap` follow it
unless given. `/HeadingFace /RoleFace /NameFace /TextFace` and
`/HeadingInk /RoleInk /NameInk /TextInk` are theme roles (or font names
and colours), so a theme change restyles the whole roll. Lines fade over
`/Fade` of the box's height at its top and bottom (0.12).

Timing comes from either end. `/Speed` is units a second; `/Duration` is
the seconds the roll takes, and the speed follows. The clock is the
current scope's, so `after` places it like anything else; the roll starts
with the first card or, with none, with the first line entering at the
bottom edge. `/Cards [ sections ... ]` shows each section list centred
for `/CardTime` seconds (4) before the roll. `/Final sections` is a card
at the end of the same roll that stops centred in the box; `/Settle`
units before it the roll slows to the stop (0 keeps the rate constant
all the way), and `/FinalGap` is the space before it (half the box's
height, so the last credits have gone when it arrives).

```postscript
%!PS
/pktype use
/film [
  [/heading (Cast)]
  [/pair (The Keeper) (Odette Brandvold)]
  [/pair (The Visitor) (Imre Lindqvist)]
  [/space 1]
  [/heading (Crew)]
  [/pair (Directed by) (Fenwick Alder)]
  [/pair (Music by) (Lucian Marsh)]
  [/space 1]
  [/name (Thanks to everyone who held a lamp)]
] def
/opts << /Box [0 0 640 360] /Speed 44 /Settle 50
         /Cards [ [[/text (Lamp Oil Films presents)]] ] /CardTime 2
         /Final [ [/heading (The End) 2] ] >> def
<< /Size [640 360] /Duration film opts creditsduration 1 add /FPS 30 >> animation
/scene { ground film opts credits } def
```

`creditsduration` (the cards, then the roll to its stop) works before
`animation` when `opts` has a `/Box`, so the movie can be as long as its
credits. The other way round, leave out `/Speed` and give `/Duration`
(the movie's length minus the cards and a hold at the end). `creditsspeed`
and `creditsheight` report the speed and the content's height;
`creditsat` takes the distance rolled instead of using the clock, for a
roll that is eased or scrubbed by the caller. The catalog's `/credits`
(`psanim catalog credits`) wraps all of this with the sections as a
parameter, to place as a component.

**No shimmer.** Type that moves a fraction of a pixel a frame is
re-rasterised at a new subpixel position each frame and its edges
flicker. `credits` moves its whole content by a distance that puts it on
a whole device pixel, measured through the current transformation, so it
holds at any render scale, inside a placed component and under a camera
(checked on pixels at scales 1, 1.5 and 2, placed, and under `lookat`),
and the lines never move relative to one another. A frame is then the one
before it shifted by whole rows, give or take colour rounding. The snap is
skipped if the transformation is rotated. The speed is constant to within
half a pixel, and steps of 3 and 4 pixels a frame alternate if it is not a
whole number of pixels a frame; to avoid that, give `/Speed` as pixels a
frame times the frame rate divided by the render scale (4 px a frame at
30 fps and scale 1 is 120). Where the roll slows below a pixel a frame
(the end of a `/Settle` tail) it stops snapping and glides by fractions of
a pixel, since snapping there would make it hold and hop. `creditsat`
does not know the speed (you own the clock) and always snaps. `/Snap
false` turns it off.

**A title card.** For an ending (or an opening) that is one card rather
than a roll, the catalog's `/titlecard` sets a kicker, a headline that
shrinks to fit the width, a rule in the card's tone and a detail line,
arriving one after another by a pkmotion entrance (`/Enter`, `/rise` by
default) and then held; `/Out` takes them away again. `/Tone` is a theme
role, `/accent` or `/good /warn /bad` for how a run ended, so the card
agrees with the rest of the film; `/Flash` washes the card in it as it
arrives.

```postscript
%!PS
<< /Size [1280 720] /Duration 5 /Background [0.02 0.03 0.04] >> animation
/end /titlecard << /Params << /Kicker (cargo test) /Message (The builds did not pass)
  /Detail (1 of 24 tests failed: net::retry_limit) /Tone /bad /Flash 0.5 /Duration 5 >> >> instance
/scene { /end << /After /hold >> place } def
```

## Mathematics

A `face` font takes a sign typed into the string (`(2πr)`, `(a ≠ b)`).
`/name sym` shows one from the Symbol font at the current size, in
Symbol's design and in any font (`/neq /le /ge /approx
/times /dot /arrow /infinity /pi /theta /Sigma` ... the list is in
`psanim api sym`).

A line of mathematics is a **run list**: an array of `(text)`, `/name`
(a sign), `[/it (r)]` (italic, as variables are set), `[/sup x]`,
`[/sub x]` and `[/frac a b]` (and, for `morphruns` below, `[/as /key
run]` and groups, and formulas set by mathkit, `[/tex (TeX)]`). `showruns` sets it; `runs i showrun` sets
one term where the line puts it, so an equation arrives term by term;
`runs i runbox` is a term's box, for a ring, a marker or a pulse that
ties it to the picture.

```postscript
/eq [ (Area = ) [/frac (1) (2)] ( ) /dot ( 2) /pi [/it (r)] ( ) /dot ( ) [/it (r)] ( = ) /pi [/it (r)] [/sup (2)] ] def
ground /serif 34 face
/x0 320 eq runwidth 2 div sub def
/fg ink
% the terms in four groups, each arriving on its own
[ [0 0] [1 6] [7 10] [11 14] ] 0.6 {
  /k exch def aload pop /last exch def /first exch def
  [/rise 0.5] { first 1 last { /i exch def x0 180 moveto eq i showrun } for } entering
} cascade
% then the base of the triangle is singled out
/accent ink 2.5 setlinewidth x0 180 moveto
eq 4 runbox eq 6 runbox boxunion circled 0 2.8 3.5 /cubic-inout tween trimpath stroke
```

### One equation becoming the next

`[ line line ... ] s morphruns` draws a derivation. `s` runs from 0 to
the number of lines less one: at a whole number it is that line exactly,
as `showruns` would set it; between, the terms that carry over slide to
their new places, terms with no partner fade away and new ones fade in.
The word owns no clock: make `s` with `keyframes`, giving each line a
hold and each move an easing.

```postscript
/X [/it (x)] def  /EQ [/as /eq ( = )] def
/lines [
  [ (2) X [/as /n ( + 6)] EQ (10) ]
  [ (2) X EQ (10) [/as /n [( ) /minus ( 6)]] ]
  [ (2) X EQ (4) ]
  [ X EQ (2) ]
] def
ground /serif 40 face /fg ink
320 180 moveto
lines [ 0.3 0  0.9 1 /cubic-inout  1.6 1  2.2 2 /cubic-inout  2.6 2  3.2 3 /cubic-inout ] keyframes
/eq morphruns
```

How terms are paired:

- **By content, in order.** A term goes to the first term of the next
  line that is the same and not yet taken, so the first x stays the
  first x and the second the second.
- **By tag.** `[/as /key run]` draws as the run and is paired with the
  term of the same tag in the next line, whatever either shows. Tag a
  term to pair it out of order, or to let it change on the way: above,
  `+ 6` crosses the equals sign and becomes `- 6`, its glyphs
  cross-fading as it moves.
- **A group is one term.** An array of runs, `[ ( ) /minus ( 6) ]`,
  moves as one piece. `/minus` is a true minus sign; the hyphen in a
  string is too short.

The third operand is optional: `/left` (the default), `/center` or
`/right` aligns every line on the current point, or a tag that every
line has keeps that term's centre on it, as `/eq` keeps the equals sign
still above (an aligned derivation). As a dictionary: `<< /Align /center
/Arc 0 /Rise 0.25 >>`, where `/Arc 0` moves terms in straight lines
(by default a term lifts or dips a little in proportion to how far it
goes, so terms that cross do not overprint) and `/Rise` is how far, in
ems, a leaving term rises and an arriving one comes up from.

A tagged term that crosses a term held still passes through it: in the
example the `+ 6` slides across the equals sign. Where that reads badly,
leave the term untagged in one of the two lines, and it fades out on one
side while its negative fades in on the other.

Matching is by term, so split a line where you want things to move
separately: `( + 6)` moves as one, `( + ) (6)` as two. To mark a term
of a line while it holds, move to where the line starts and use
`runbox`; with `/eq` alignment the start is the current point less the
width of the runs before the equals sign and half its own. The gallery
film `gallery/complete-the-square/complete-the-square.ps` derives a
quadratic's roots in six moves this way.

### Displayed formulas as terms: `[/tex ...]`

For what a line of type cannot set (stacked fractions, radicals, sums
with limits, matrices), a term can be a formula: `[/tex (TeX)]` is set
by PSCat's mathkit (a TeX subset laid out as strokes) at the current
font's size, stroked in the current colour. It is a term like any
other: `showruns`, `showrun`, `runbox`, `runwidth` and `morphruns`
take it, a tag pairs it, and its box reaches as high and low as the
formula does. Load mathkit in setup first:

```postscript
%!PS
<< /Size [640 360] /Duration 4 >> animation
/pktype use
(lib/handscript.ps) run (lib/strokeglyphs.ps) run (lib/mathkit.ps) run
/T { [/tex 3 -1 roll] } def                   % (TeX) T -> [/tex (TeX)]
/EQ [/as /eq [/tex ({}={})]] def
/lines [
  [ (ax^2) T [/as /b [/tex ({}+bx)]] ({}+c) T EQ (0) T ]
  [ (ax^2) T [/as /b [/tex ({}+bx)]] EQ [/as /c [/tex (-c)]] ]
  [ (x^2) T [/as /b [/tex ({}+\\frac{b}{a}x)]] EQ [/as /c [/tex (-\\frac{c}{a})]] ]
] def
/scene {
  ground /serif 44 face /fg ink
  340 170 moveto
  lines [ 0.3 0  1.1 1 /cubic-inout  1.9 1  2.7 2 /cubic-inout ] keyframes /eq morphruns
} def
```

- **Write a backslash twice** in a PostScript string: `(\\frac{a}{b})`.
- **A lone relation or operator has no spacing.** TeX spaces `=` and
  `+` by what is beside them, and a term has nothing beside it: write
  `({}={})` and `({}+bx)`, which set exactly as they would inside one
  formula.
- **Split where things should move separately**, as with text: each
  term is laid out on its own, so the parts of one fraction move
  together. A term whose content changes (`b` becoming `\\frac{b}{a}`)
  is tagged and cross-fades as it moves.
- **Terms with options pair by content only if they share the options**:
  `[/tex (x) << /Irregular 1 >>]` written twice is two dictionaries, so
  define the dictionary once (`/chalk << /Irregular 1 >> def`) and use
  it in both lines, or tag the term.
- **The look**: mathkit's letters are drawn with a pen, not a font, so a
  line reads best with every term a formula (the example's equals sign
  is `[/tex ({}={})]`, not a string). `[/tex (TeX) << ... >>]` passes options to mathkit:
  `/Irregular 1` writes it like a hand on a board (the default is clean
  type that does not change as it moves), `/MathHand false` writes x
  plainly, and `/Weight` is the stroke as a fraction of the size
  (default 0.06).
- **Cost**: a term is measured once per frame and drawn with mathkit
  each time it shows; a seven-term line morphing costs a few
  milliseconds a frame.

A run list also goes in a box: `showin`, `placetext`, `fitface` and a
`node`'s label take one in place of a string, set by its width and by
how far it reaches up and down, so a fraction centres as a whole
(`[ [/tex (\\sqrt{2})] ] box /surface node`).

For a formula that does not move in parts, `mkpath` draws it whole as a
path (see the psart skill); a path takes `trimpath` and any motion, and
mathkit's `mkalign` lays out a derivation on a board.

## Hierarchy

The chapter examples are drawn on a 640x360 canvas, so their numbers are
half what a 1280x720 film wants. At 1280x720: headline 70 to 110,
section heading 40 to 54, body 28 to 36, labels on diagrams and axes no
smaller than 22. In `vmin` these are 10 to 15, 5.5 to 7.5, 4 to 5 and 3.


- Three sizes are enough: a headline (`fitface` or 8 to 12 vmin), body
  (3.5 to 4.5 vmin), a small label (3 vmin, no smaller). One weight contrast.
- One accent colour for the one thing the frame is about; everything else
  `/fg` and `/muted`.
- Leave text on screen long enough to read twice: about 0.3 s per word
  plus a second.
- Moving type should be legible while it moves: short distances
  (`/rise`, `/mask-up`), 0.4 to 0.8 s, gaps of 0.03 to 0.08 s per glyph
  and 0.1 to 0.2 s per word.

## An opening crawl

Text that recedes on a tilted plane towards a vanishing point, fading as
it goes, is the catalog's `/crawl` entry: give it title lines and
paragraphs, and it justifies them once in setup and draws each line on
the plane with `onplane` (see
[patterns.md](patterns.md#perspective-drawing-on-a-plane)). Its clock
runs 40 seconds and fits the text into them; `/Speed` in `place` makes
the whole crawl slower or faster.

```postscript
%!PS
<< /Size [1280 720] /Duration 12 /Background [0 0 0] >> animation
/intro /crawl << /Params <<
  /Title [ (PART ONE) (A LONG WAY ROUND) ]
  /Text [ (The ferry was late, the map was wrong, and the only road north had been closed for a hundred years.)
          (Nobody told the cartographer, who set out anyway.) ]
  /Font /Palatino-Bold /Size 52 /Width 900
  /Color [0.9 0.95 1] /Stars 300
>> >> instance
/scene { /intro << /Speed 3 >> place } def
```

At 720p, keep `/Size` at 40 or more where the plane meets the bottom
edge. Letters shrink with distance in width and, faster, in height (with
the square of it): a third of the way up to the vanishing point they are
two thirds as wide and under half as tall, and half way up a quarter as
tall, a texture rather than words. That is where `/Fade` (fractions of
the way up) should take them away.

The crawl reads its text as UTF-8, like `face` (so `/Text [ (Zoë’s ship…) ]`
draws as written), and so do the `/chat` entry's messages and contact name
and `/pipeline`'s stage names.
