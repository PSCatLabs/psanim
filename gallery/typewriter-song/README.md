# Typewriter Song

A 46 second short with sound (1280x720, 30 fps). A typewriter types five
lines:

> a typewriter cannot sing.
> it has no voice, only keys.
> give every vowel a string,
> let the others keep time,
> and any line is a tune.

The first two are dry clicks. On the third, each vowel draws its own string
across the page and plucks it; on the fourth the consonants start to knock
and tick. Then the reading goes back to the top, and the two lines about
having no voice are sung. The camera pulls back, all five lines play at
once, and the machine signs off: la la la.

## What it is for

Every note of the tune is a letter on the page. One table, `score`, made from the
words, holds each letter's line, column and string. The scene draws from it,
and the film's `/Cues` are made from the same table and the same storyboard
beats, so a sound and its letter cannot come apart. Change one of the first five
lines and the tune changes with it ("la la la." is timed by hand, in `lakeys`):

```postscript partial
/words [ (a typewriter cannot sing.)  ... ] def
```

A line has room for 28 characters, and only lower-case vowels have strings.

| Letter | Sound |
|---|---|
| u, a, i, o, e | a string each: G, A, C, D, E (`/pluck`), low to high as on the page |
| t, k, p, b, d, g | a knock, once the consonants keep time |
| the other letters, the comma and the full stop | a tick |
| any key in the first three lines | a click, with a tick under it |
| the key on each beat, once the consonants keep time | a thud under it |
| the end of a line | the bell (`/chime`) and the carriage's ratchet |

The five notes are a pentatonic scale, which has no half steps, so the five
lines can be played together, whatever the words are.

## Techniques

- **A grid in the storyboard.** A line is a beat of `8 counts` at 108 a
  minute, and a key is a sixteenth. `/line2 5 at` is the sixth key of the
  third line, for the cue and for the picture.
- **A letter's place is heard**: `/Pan` follows its column.
- **A string that rings** is a corner where it was plucked, rounding off as
  it dies away, drawn as the blur of its swing with the string inside it.
- **Cues on one table** leave room in the mix by hand: the plucks are turned
  down when five lines play at once, so the film peaks below full scale
  without `--loudness`.

A median of about 4 ms a frame at full size over the 48 frames
`psanim bench` times (an Apple M-series laptop with other work running).

## Licence

The words, the tune and the sounds were made for this film and are CC0 1.0.
The sounds are psanim's built-in voices, synthesized as it renders; there is
no recording in it.

## Render

```sh
psanim check  gallery/typewriter-song/typewriter-song.ps --sync cues
psanim sheet  gallery/typewriter-song/typewriter-song.ps --from 10 --to 12 -o strings.png
psanim render gallery/typewriter-song/typewriter-song.ps -o typewriter-song.mp4
```
