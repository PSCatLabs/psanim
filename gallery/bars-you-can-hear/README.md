# A bar chart you can hear

A 16 second chart (1280x720, 30 fps) of a made-up week of rain. Seven
bars rise one at a time, evenly, each with a tone that climbs as it grows and
holds the bar's own note as it lands: the higher the bar, the higher the
note. At the end the tallest bar turns gold and its note sounds again.
With eyes shut, the highest note names the tallest bar (Thursday); the
values are unsorted, so it is not simply the last.

## What it is for

It is the first chart with sound (#201, #479): pkchart's `barcues` turns
the chart's values and its `/Grow` timing into a cue list, and the
movie's `step` sounds each cue on its tick. `psanim render` mixes them
into the film's sound.

```postscript partial
/cues [
  values << /Time [t0 t1] /Stagger stagger /Range [0 100] >> barcues aload pop
  [ endt 0.3 add /tone << /Pitch 2 top 50 div exp 220 mul /Length 0.9 /Gain 0.42 >> ]
] def
/step { cues { aload pop 3 -1 roll steprate mul 1e-6 sub ceiling cvi frame eq { sound } { pop pop } ifelse } forall } def
```

## Techniques

- **Pitch is height**, on a log scale: two octaves over the axis, 220 Hz
  at 0 up to 880 Hz at 100, so even steps of value are even steps of
  pitch. Each bar's glide rises evenly in pitch while the bar grows and
  lands on its note as the bar does.
- **The bar tracks its note** (#583). `bars` with `/Ease /linear` grows
  evenly, even in value as the glide is even in pitch, so at every moment
  of the rise the bar's top is the value of the pitch then sounding; its
  label counts up with it (`/Count true`) instead of showing the final
  number from the start.
- **One note at a time.** `bars` gives bar i of n the window
  [s·i/(n−1), 1 + s·i/(n−1)] / (1 + s) of `/Grow`; a `/Stagger` of 12
  over seven bars puts each start two rises after the one before, so a
  note has held and faded before the next bar moves.
- **Why a simulation.** A pure scene runs any number of times a moment
  and cannot sound; the step does nothing but sound the cues, and the
  scene is still a function of time. Once `/Cues` (#194) exists, the cue
  list can go in the declaration and the movie can be pure again.

## Measured

On the rendered MP4: each glide starts on the frame its bar's first
pixel shows, the held pitches are the values' 220·2^(v/50) to 0.1 Hz
(745.1 Hz for Thursday's 88, the highest), and nothing sounds between
one note and the next bar's rise. Mid-rise, each bar's top is within 3.4
units (mean 1.1 to 3.2) of the value its sounding pitch stands for, about one frame
ahead (the render places a step's sound a frame after its tick); with
`bars`' default cubic-out grow it ran a mean 9 to 29 units ahead, 37 at most
(#583).
