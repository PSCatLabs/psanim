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
beat and every level is 0, so you would be judging another film. The same
goes for `--audio-offset`, if the film begins inside the song. `render`
also puts the sound into the file. (A PCM or float WAV needs no ffmpeg to
be read; anything else does.)

The examples here run on [example-song.csv](example-song.csv), the analysis
of 13 seconds of drums and bass at 100 beats a minute: half a second of
silence, 20 beats, and the hats and claps come in at beat 8. Their
`% Signals:` line is for psanim's own tests; your film needs only `--audio`.

## Look at the song first

```sh
psanim analyze song.ogg       # ... 20 beats at 100.0 bpm, the first at 0.50 s; 13.00 s ...
                              #   the sound ends at 12.51 s; no rest of 2 s or more before it
```

Those lines have what you plan with: the length, the tempo, the first beat,
where the sound ends (often before the file does: a place to end the
picture) and its long rests.
(It also writes `song.csv` beside the song, which `--audio` reads from then
on.) Then draw the song on one picture, with [song-map.ps](../examples/song-map.ps)
from this skill:

```sh
psanim frame song-map.ps --audio song.ogg --param len=30 -o map.png     # and --param from=30: the next 30 s
```

Its rows are the song's 16 bands, the lowest at the bottom, and its lines
are the beats, by number. Read off it, and write down as beat numbers:

- **The parts.** Where a row starts, stops or changes its pattern, the song
  changes: a place to cut. A long tail in the top rows is a crash cymbal,
  which often opens a part.
- **The instruments.** The bottom rows are the kick and the bass. A burst
  through the middle and the top on every second beat is the clap or snare.
  Short marks in the top rows, between the beats, are the hats. So you can
  give each its own thing on the screen.
- **The short rests.** A gap in every row is a silence, and a place to hold
  the picture still. `analyze` names those of 2 s or more.
- **The strong beats.** psanim finds no bars. The red line every fourth
  beat is only a count from beat 0: look whether the parts start on it.

**A part of a long song:** `--audio-offset -30` starts the film 30 seconds
into the song (`render` cuts the end at the film's); give it to every
command. The beats keep the
song's numbers, so beat 64 on the map is still beat 64.

## Cut to the track

Write times as beat numbers and ask the track when each falls. Music
drifts, so a time worked out from the tempo is off by the end of the song.

```postscript
%!PS
% Signals: example-song.csv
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

- **A transition moves the beats after it** earlier by its length. Give that
  time back to the beat before it: `/intro 8 beatat 0.4 add [0.4 /dissolve]
  /drop ...` still starts `/drop` on beat 8. The picture then changes after
  the beat, most at the middle of the transition: in a half-second one,
  `check --sync` finds a dissolve 1 or 2 frames late and a push or a wipe 6
  to 9. For a hit, cut on the beat instead.
- **Keep one clock.** `eventtime` answers on the film's clock, so give it to
  words used at the top of `scene`. Inside `inbeat`, `after` or a `script`
  step the clock has started again from 0: wrap the call,
  `{ 17 beatat 0.3 sub { ... } after } globally`.
- **`kick`** is 1 on each beat and falls to 0 before the next; `countnow` is
  the beat the film is on (below 0 before the first), so `countnow 4 fmod`
  is the place in a group of four (`fmod`, since `mod` takes integers
  only). `2 counts` is how *long* two beats last.
  The rest of the beat words: [stage.md](stage.md#the-beat-of-a-real-track).
- **A step on every beat** (a needle, a counter, a sun that climbs) should
  arrive with the beat too, so move in the last part of the beat before:

  ```postscript partial
  /stepped { countnow 0 max dup floor exch 1 index sub     % which beat, and how far through it
    0.6 sub 0.4 div 0 max dup mul add } def                % still, then quickly to the next
  stepped 45 mul neg rotate
  ```

- **Not every beat.** At 120 a minute a cut on every beat is two a second.
  Cut where the song changes, bring things on every second or fourth beat,
  and let `kick` carry the rest.
- **A song that starts at 0 s** has its beat 0 on the first frame. Nothing
  can arrive there: open on a picture that is already whole.
- **End where a part of the song ends**, on the finished picture, and hold
  it. A film shorter than the song cuts it off in a twentieth of a second,
  which sounds like a fault unless the cut is on a rest or the part's last
  beat: fade the song in its file, and mind a film longer than the song
  ([pitfalls](pitfalls.md#the-film-and-the-song-are-not-the-same-length)).

## Which entrances land on the beat

An entrance takes time, and the eye puts it where the picture moves most.
Measured with `check --sync` at 30 frames a second, each 0.3 s long, on
beats that fall on frames and on beats that fall between them:

| Entrance | Its peak of change |
|---|---|
| a hard cut on beat k | on the beat |
| `kick` on a size | on the beat |
| something that switches at beat k: a lamp lights, a colour turns | on the beat, as sharp as a cut |
| `k beatat 0.3 sub [/pop 0.3 /quad-in]` (also `/drop`, `/zoom`, `/slide-left` with an `-in` easing) | on the beat or one frame before: it speeds up and stops there |
| `k beatat [/pop 0.3]`, `[/rise 0.3]`, started on the beat | on the beat, now and then 2 to 4 frames after; it settles later |
| `k beatat 0.3 sub [/pop 0.3]`, `[/rise 0.3]`, `[/mask-up 0.3]` | 6 to 9 frames early: these ease out, so they do most of their moving at once |
| `/fade` | spread out: no moment to hear |

So for a hit, **start early and ease in**, or cut. The default easings start
fast and settle, which is right for calm things: start those on the beat.

- **A switch reads better with a flare**, bright at the beat and gone in half
  a second. Add `8 flare` to a size, a glow or a colour:

  ```postscript partial
  /flare { beatat now exch sub dup 0 lt { pop 0 }         % 1 at beat k, 0 before it
    { -5 mul 2.718 exch exp } ifelse } def
  ```

- **Finish one before the next beat.** A move that is still large at the
  next beat hides what happens there.
- **`check` calls a hard stop "abrupt",** and `check --all` more often: that
  is what you made. Declare those times with the cuts, in the animation
  dictionary, `/Cuts [ 8 beatat 16 beatat ]`, and the pops you did not mean
  are left. It also silences a mistake at those times: run `check --all`
  once before you add it.

## React to a band

`16 steps dt bandsheld` and `k steps dt bandheld` (pkaudio) are bands that rise at
once and fall in time. Raw readings (`/audio.band.1 signal`) flicker.

```postscript
%!PS
% Signals: example-song.csv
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
% Signals: example-song.csv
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
   and what is typical. **Anything that pulses on every beat (`kick`) makes
   every beat read "on it"**, whatever your entrances do. So give the pulse a
   switch, `/pulse /pulse 1 param def` and `kick pulse mul`, and measure with
   `--param pulse=0`. A beat you did not use then has "no clear change",
   which is fine. Look at the ones you meant. It looks at up to 64 beats, spread
   over the film (`--all`: every one). The text shows the first and the last
   12 of them, where a drift shows; `--json` has them all, in `sync.looks`, with how much of the
   picture each `change` was: one far smaller than your other hits is on the
   beat and still not seen. A beat mostly falls between two
   frames, and the count is from the later one, where `kick` is near its highest and a cut
   at `k beatat` shows: do not round a beat to the nearest frame yourself.
2. **The sheet** shows every frame around one hit with the sound under it:
   the red line is the beat, the arrows are the frames. The hit is right
   when the first frame on or after the red line is the first of the new
   picture (a cut) or the one where the thing has stopped (an entrance). Count frames from the line.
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
beats in it, so the same movie renders to a film. Where `analyze` found no
beat (speech, a held chord) its column is empty, and pkaudio goes on as live.

```postscript
%!PS
% Signals: example-song.csv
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

- For the first few seconds its beats are the loud onsets: the tempo has to
  be heard first.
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
  held chord there is none (pkaudio's `beatpulse` still moves, on loud onsets
  or a tempo of its own); random clicks may be given one.
- **No bars.** Find the strong beat yourself and count from it:
  `countnow 3 sub 4 fmod` starts again from 0 on beats 3, 7, 11.
- **Onsets are not beats.** `/audio.onset` marks every note and hat, hundreds
  a minute in busy music: use it for sparks, not for cuts.
