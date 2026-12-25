# Twiddle

A 40 second short (1280x720, 30 fps): Twiddle, the twiddle project's
mascot, is asleep in a dark kitchen beside an old Bakelite set. The set
warms up and is tuned through the hiss, its needle stopping between 1610
and 1620 AM, the gap he was born in, and a military band is playing a rag.
He wakes on its first beat and dances: small steps through the quiet
phrase, higher as the band swells, grinning `^ ^` through the loud strain.
Then the set goes off. He settles, his eyes droop, and he is asleep where
he stands, with a z.

## What it is for

It shows the catalog's `/twiddle` dancing to a real recording. He is
placed once, as a component, and told what to listen to:

```postscript partial
/audio.beat tempo
/tw /twiddle << /Params << /Beat /audio.beat /Period 1 counts
  /Level /audio.level /Range [0.53 0.78] >> >> instance
```

Nothing in the film is a list of beats. `sunflower.csv` is what
`psanim analyze sunflower.ogg` heard (51 beats at 96 a minute), and his
steps, the speaker's breathing, the lamp, the cup and the notes in the air
are all read from it, so everything he does answers something you can hear. That
is his rule: nothing may look like a reaction to music unless it is one.

## Techniques

- **The film's length comes from the song.** `/audio.beat 0 eventtime` is
  when the station comes in, the last beat is when the set is switched off,
  and the film ends 5.5 seconds later. Without the recording it still
  loads: he sleeps through it.
- **A song keeps to a part of the level's scale.** `audio.level` is on a
  decibel scale, and this song moves between about 0.53 and 0.78 on its beats. `/Range`
  stretches that part over the whole of his step.
- **A height per beat.** The catalog entry reads the level just after each
  beat and holds it for the step, so a hop does not shrink in the air as
  the note under it dies away.
- **Notes from the onsets.** Each `audio.onset` sends up one note from the
  speaker, as large as the band was loud at that moment.
- **The cup on the set** rattles at each onset once the band is loud, so
  the runs in the tune are seen as well as the beats.
- **The switch and the hiss** are `/Cues`, made by psanim's own voices: the
  hiss is sixteen short whooshes, each higher than the last.
- **Pure frames.** Each pose is a closed form in the time since the last
  beat, so any frame renders on its own.

A median of about 10 ms a frame at full size over the 48 frames
`psanim bench` times (an Apple M-series laptop with other work running).

## The song

"Sunflower Slow Drag" by Scott Joplin and Scott Hayden, 1901, arranged and
conducted by Colonel John R. Bourgeois, played by "The President's Own"
United States Marine Band in May 1994 (*Courtly Dances*, track 6). The film
uses 32 seconds of it, 7 dB louder; `song.sh` makes `sunflower.ogg` from the
band's own MP3.

- **The composition** is in the public domain: it was published in 1901.
- **The recording** is a work of the United States government, made by the
  band as part of its duties, and so not under copyright in the United
  States (other countries' rules can differ). The
  Marine Corps says of its band, on [a page of its own](https://www.hqmc.marines.mil/Agencies/USMC-FOIA/FRR/2013-Presidential-Inauguration-Ceremony):
  "Please be advised that the recorded sound of the Marine Band is in the
  public domain". [Wikimedia Commons](https://commons.wikimedia.org/wiki/File:%22Sunflower_Slow_Drag%22_performed_by_the_United_States_Marine_Band_in_May_1994.mp3)
  carries this recording, the same file byte for byte, as public domain.
- **The arrangement** is taken to be public domain for the same reason: the
  band's director made it for the band. No page says so in as many words.

## Render

```sh
psanim check  gallery/twiddle/twiddle.ps --signals gallery/twiddle/sunflower.csv --sync audio.beat
psanim sheet  gallery/twiddle/twiddle.ps --signals gallery/twiddle/sunflower.csv --from 2.4 --to 4.4 -o wake.png
psanim render gallery/twiddle/twiddle.ps --signals gallery/twiddle/sunflower.csv --audio gallery/twiddle/sunflower.ogg -o twiddle.mp4
```
