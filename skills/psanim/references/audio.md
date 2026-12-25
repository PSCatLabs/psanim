# A film to music

You cannot hear the song, so this chapter works from what `psanim analyze`
finds in it: when the beats fall, how loud each part of the sound is, and
where a sound starts. A movie reads those numbers like any other input, and
is still a function of time.

- [Look at the song first](#look-at-the-song-first)
- [Cut to the track](#cut-to-the-track)
- [Which entrances land on the beat](#which-entrances-land-on-the-beat)
- [React to a band](#react-to-a-band)
- [Cue a sound](#cue-a-sound)
- [Judge the sync without hearing it](#judge-the-sync-without-hearing-it)
- [A live widget](#a-live-widget)
- [What the analysis gets wrong](#what-the-analysis-gets-wrong)

**Give every command the song.** `check`, `sheet`, `frame` and `render`
take `--audio song.ogg` (the MCP tools take `audio`). Without it there is no
beat and every level is 0, so you would be judging another film. `render`
also puts the sound into the file. (A WAV needs no ffmpeg to be read;
anything else does.)

The examples here run on [song.csv](song.csv), the analysis of 13 seconds of
drums and bass at 100 beats a minute: half a second of silence, 20 beats,
and the hats and claps come in at beat 8. Their `% Signals: song.csv` line
is for psanim's own tests; your film needs only `--audio`.

## Look at the song first

```sh
psanim analyze song.ogg       # ... 20 beats at 100.0 bpm, the first at 0.50 s; 13.00 s ...
```

That line has what you plan with: the length, the tempo, the first beat.
(It also writes `song.csv`, which `--audio` reads from then on.) Then draw
the whole song on one picture. Save this as `map.ps`, with the song's length:

```postscript
%!PS
% Signals: song.csv
/len /len 13 param def                                  % the song's length: --param len=...
<< /Size [1600 460] /Duration 1 /Background [1 1 1] >> animation
/x { len div 1540 mul 50 add } def                      % a time, across the page
/scene {
  /Helvetica 14 selectfont
  0 1 999 { /k exch def /t /audio.beat k eventtime def  % the beats, numbered from 0
    t len ge { exit } if
    k 4 mod 0 eq { 0.9 0.4 0.3 } { 0.88 dup dup } ifelse setrgbcolor
    t x 30 1 420 rectfill
    k 4 mod 0 eq { t x 3 sub 12 moveto k 4 string cvs show } if
  } for
  /y 350 def
  [ [(all) /audio.level] [(bass) /audio.band.1] [(mid) /audio.band.7] [(high) /audio.band.13] ] {
    aload pop /name exch def
    0 setgray 8 y moveto show
    0.2 0.35 0.6 setrgbcolor
    /i 0 def
    name 0 len 1540 signalbetween { i 50 add y 1 4 -1 roll 90 mul rectfill /i i 1 add def } forall
    /y y 105 sub def
  } forall
} def
```

```sh
psanim frame map.ps --audio song.ogg --param len=13 -o map.png
```

Read the parts off it: where a row starts, stops or changes its pattern,
the song changes, and that beat is a place to cut. Write them down as beat
numbers. A red line every fourth beat is only a count from beat 0. psanim
finds no bars, so look which beats are the strong ones.

**A part of a long song:** `--audio-offset -30` starts the film 30 seconds
into the song (`render` cuts the end at the film's, with a short fade). The
beats keep the song's numbers, so beat 64 on the map is still beat 64.

## Cut to the track

Write times as beat numbers and ask the track when each falls. Music
drifts, so a time worked out from the tempo is late by the end of the song.

```postscript
%!PS
% Signals: song.csv
/audio.beat tempo                                       % kick and countnow follow the track
% k beatat: when beat k falls. Without --audio, a steady 120 a minute.
/beatat { /audio.beat 1 index eventtime dup 1e5 gt { pop counts } { exch pop } ifelse } def
/film 13 def                                            % the song's length, or less
[ /intro 8 beatat   /drop 16 beatat 8 beatat sub   /close film 16 beatat sub ] storyboard
<< /Size [640 360] /Duration film /FPS 30 >> animation
/pktype use

/line { canvasbox /c showin } def
/scene {
  /intro { ground } inbeat                              % the cuts are the storyboard's
  /drop  { /accent ink 0 0 width height rectfill } inbeat
  /close { ground } inbeat
  /display 60 face
  /fg ink                                               % the words, on the film's own clock
  0 beatat 4 beatat { (QUIET) line } during
  4 beatat 8 beatat { (WAIT) line } during
  /bg ink
  8 beatat 16 beatat { (NOW) line } during
  /accent ink
  16 beatat 0.3 sub [/pop 0.3 /quad-in] { (DONE) line } enters
  /muted ink                                            % a small pulse all the way through
  width 2 div 40 6 kick 6 mul add 0 360 arc fill
} def
```

- **Keep one clock.** `eventtime` answers on the film's clock, so give it to
  words used at the top of `scene`. Inside `inbeat`, `after` or a `script`
  step the clock has started again from 0: wrap the call,
  `{ 17 beatat 0.3 sub { ... } after } globally`.
- **`kick`** is 1 on each beat and falls to 0 before the next; `countnow` is
  the beat the film is on (below 0 before the first), so `countnow 4 mod`
  is the place in a group of four. `2 counts` is how *long* two beats last.
  The rest of the beat words: [stage.md](stage.md#the-beat-of-a-real-track).
- **Not every beat.** At 120 a minute a cut on every beat is two a second.
  Cut where the song changes, bring things on every second or fourth beat,
  and let `kick` carry the rest.
- **End with the song or before it.** psanim does not compare the two
  lengths ([pitfalls](pitfalls.md#the-film-and-the-song-are-not-the-same-length)).

## Which entrances land on the beat

An entrance takes time, and the eye puts it where the picture moves most.
Measured with `check --sync` at 30 frames a second, each 0.3 s long:

| Entrance | Its peak of change |
|---|---|
| a hard cut on beat k | on the beat |
| `kick` on a size | on the beat |
| `k beatat 0.3 sub [/pop 0.3 /quad-in]` (also `/drop`, `/zoom`, `/slide-left` with an `-in` easing) | on the beat: it speeds up and stops there |
| `k beatat [/pop 0.3]`, `[/rise 0.3]`, started on the beat | on the beat, now and then 2 to 4 frames after; it settles later |
| `k beatat 0.3 sub [/pop 0.3]`, `[/rise 0.3]`, `[/mask-up 0.3]` | 6 or 7 frames early: these ease out, so they do most of their moving at once |
| `/fade` | spread out: no moment to hear |

So for a hit, **start early and ease in**, or cut. The default easings start
fast and settle, which is right for calm things: start those on the beat.

## React to a band

`16 bandsheld` and `k steps dt bandheld` (pkaudio) are bands that rise at
once and fall in time. Raw readings (`/audio.band.1 signal`) flicker.

```postscript
%!PS
% Signals: song.csv
<< /Size [640 360] /Duration 13 /FPS 30 /Background [0.05 0.05 0.08] >> animation
/pkaudio use
/scene {
  /bass 1 5 0.04 bandheld def                           % 0..1; bands count from the lowest
  /hats 13 4 0.04 bandheld def
  1 0.45 0.2 setrgbcolor                                % the bass pushes a disc
  320 200 40 bass bass mul 70 mul add 0 360 arc fill
  1 1 1 setrgbcolor 3 setlinewidth                      % the hats light the rays
  0 1 23 { /i exch def gsave 320 200 translate
    i 15 mul /audio.level 4 40 audiophase add rotate    % they turn faster when it is loud
    125 0 moveto 6 hats 50 mul add 0 rlineto stroke grestore } for
  /bars 16 4 0.04 bandsheld def                         % the whole spectrum
  0 1 15 { /k exch def 96 k 28 mul add 20 22 bars k get 60 mul 1 add rectfill } for
} def
```

- **A level is on a decibel scale**, so music sits between 0.5 and 0.9 and
  a raw one hardly seems to move. Square it, or stretch the range the map
  shows: `bass 0.4 sub 0.5 div 0 max`.
- **Pick the band from the map**, not from a table: the row that hits when
  the thing should.
- **Do not smooth in the scene.** `/v v 0.9 mul level 0.1 mul add def` starts
  again each frame ([pitfalls](pitfalls.md#my-smoothing-does-nothing)). Read
  the past instead: `bandheld`, or `signalbetween` for a mean.
- **A speed that follows the music** is `audiophase` (above), never
  `now level mul`, which jumps back whenever the level falls.

## Cue a sound

`/Cues` are sounds the film makes itself, mixed over the song: a thud as a
card lands, a chime at the end. They are part of the declaration, so work
their times out above `animation`, from the same names the scene uses.

```postscript
%!PS
% Signals: song.csv
/beatat { /audio.beat 1 index eventtime dup 1e5 gt { pop counts } { exch pop } ifelse } def
/lands [ 8 10 12 14 ] def                               % the beats the cards land on
<< /Size [640 360] /Duration 13 /FPS 30
   /Cues [ lands { beatat [ exch /thud 0.6 ] } forall   % [time /name gain]
           [ 16 beatat /chime 0.5 ] ]
>> animation
/pkstage use /pkmotion use
/scene {
  ground
  0 1 3 { /i exch def
    lands i get beatat 0.35 sub [/drop 0.35 /quad-in] {
      /accent ink 80 i 125 mul add 120 105 130 rectfill } enters
  } for
} def
```

The built-in voices are `click`, `tick`, `thud`, `knock`, `pluck`, `chime`,
`tone`, `glide` and `whoosh`; `psanim voice thud` writes one to a WAV, and
`render --sounds map.json` plays your own files. `check` lists the cues and
warns about one that is never heard. A cue on a drum hit is hardly heard:
put cues where the song leaves room, or turn it down (`--audio-gain -6`).
Sounds whose time only a simulation knows are [modes.md](modes.md)'s.

## Judge the sync without hearing it

```sh
psanim check film.ps --audio song.ogg --sync audio.beat       # the whole film, in frames early or late
psanim check film.ps --audio song.ogg --sync cues             # its own sounds
psanim sheet film.ps --audio song.ogg --from 5.0 --to 5.8 --count 24 --cols 6 -o hit.png
```

1. **`check --sync`** says where the picture changes most near each beat,
   and what is typical. A film that uses only some beats has beats with "no
   clear change", which is fine. Look at the ones you meant.
2. **The sheet** shows every frame around one hit with the sound under it:
   the red line is the beat, the arrows are the frames. The hit is right
   when the frame on the red line is the first of the new picture (a cut) or
   the one where the thing stops (an entrance). Count frames from the line.
   Time it by the marks, not by the grey loudness, which swells a little
   before a hit. Do this at an early hit, one in the middle and one near the
   end: a film timed from the tempo is right at the start and drifts.
3. `--events audio.beat --from 5 --count 8` shows each beat's frame beside
   the one before it: two different pictures where the film cuts.

**`--sync` measures and does not judge.** An entrance that eases reads early
or late by the table above; a small thing that hits under a large move is
not seen; and past half a beat late reads as early. If it warns, look at the
sheet it names before changing a time.

Then ask a person to listen. Say which moments to watch.

## A live widget

A widget that listens (`<psanim-widget audio="#song">` in a page, the `audio`
feed of the Mac's menu-bar host) gets the levels and bands as they are heard
and no `audio.beat`, since a beat to come is not known yet. Ask pkaudio for
the beat: it follows the tempo live, and uses `audio.beat` where a file has
one, so the same movie renders to a film.

```postscript
%!PS
% Signals: song.csv
<< /Size [360 180] /Duration 13 /FPS 30 /Background [0.05 0.05 0.08] >> animation
/pkaudio use
/scene {
  /pulse 0.25 beatpulse def                             % 1 at a beat, 0 a quarter second later
  0.3 0.8 0.4 pulse 0.6 mul add setrgbcolor
  90 90 30 pulse 20 mul add 0 360 arc fill
  1 setgray
  0 1 7 { /k exch def 160 k 22 mul add 40 16 k 2 mul 4 0.04 bandheld 100 mul 1 add rectfill } for
  audioquiet { /Helvetica 12 selectfont 160 20 moveto (quiet) show } if
} def
```

- Its first beats come a few seconds late: the tempo has to be heard first.
- In a silence it should draw a still picture, so the host can sleep: read
  `beatpulse` and the held bands, which rest at 0, not `now` or `sinceevent`.
- A finished film in a page is `<psanim-player src="film.ps" audio="song.ogg"
  signals="song.csv">`: the song's clock drives it, and `song.csv` (what
  `analyze` wrote) gives it its beats. The player has no offset: cut the
  file to the part you use.

## What the analysis gets wrong

- **Half or twice the tempo.** It finds 60 to 200 beats a minute and favours
  120: a ballad at 66 may read 132, drum and bass at 174 reads 87. Use every
  second beat (`k 2 mul beatat`), or the half beats
  (`k beatat k 1 add beatat add 2 div`).
- **The off-beat.** In syncopated music the beats can sit half way between
  the ones people tap. On the map, the bass row should rise at the lines.
- **A beat that is not there.** In a break the count goes on; in speech or a
  held chord there is none; random clicks may be given one.
- **No bars.** Find the strong beat yourself and count from it:
  `countnow 3 sub 4 mod` is 0 on beats 3, 7, 11.
- **Onsets are not beats.** `/audio.onset` marks every note and hat, hundreds
  a minute in busy music: use it for sparks, not for cuts.
