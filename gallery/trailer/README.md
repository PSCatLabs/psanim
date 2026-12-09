# The trailer

A 25.8 second launch trailer (1280x720, 30 fps; 1080x1080 with
`--param shape=square`) made of the gallery itself:

1. **The wall** (0 to 3 s): nine gallery films playing at once in a three
   by three grid, dimmed under the hook "Every film here is one PostScript
   program", large and readable from the first frame, while the wall
   settles back from a little closer. The hook leaves at 1.5 s, the wall
   lights up, and the camera pushes into the middle tile, the neon sign,
   until it fills the frame.
2. **The cut** (3 to 20.9 s): six films full frame, two and a half to
   three seconds each, joined by psanim's own transitions (dissolve, zoom,
   wipe, iris, push): Neon (the second line strikes), Halftone (the sun
   comes up through the ink screens), A Turing machine at work (the busy
   beaver's long stretch, at four times speed), Departures (the board turns over), Midnight (23:59:59
   melts into 00:00:00), then the source beat, then Huzzah (the release
   lands and the sky fills), which the source beat dips to black into, so
   its pipeline never shows over the program.
   - **The source beat** (13.9 to 18.5 s): a short film, `wash.ps`
     beside this file, painting a lake at dusk in PSCat's paintkit
     watercolours, next to its own program, with "This whole film: N
     lines" under it. The line that loads paintkit stays lit, and so does
     the wash being brushed on. In the wide cut the whole program is on
     the left; in the square cut the film is on top and the program,
     larger, scrolls through every line below it.
3. **The title** (20.9 to 25.8 s): the logo, "animation in PostScript" and
   `pscatlabs.github.io/psanim`, over a strip of the same films still
   running and drifting left. The strip comes to rest, films and all, for
   the last second and a half, so the film ends on a still card.

```sh
psanim render gallery/trailer/trailer.ps --read-root gallery -o trailer.mp4
psanim render gallery/trailer/trailer.ps --read-root gallery --param shape=square -o trailer-square.mp4
# for X's 15 MB limit on GIFs
psanim render gallery/trailer/trailer.ps --read-root gallery --width 560 --fps 15 -o trailer.gif
```

Render them from the repository's root; the files land where `-o` says
(the launch posts used `out/trailer/`, which git ignores).

## How it is made

- **The source on screen is the file.** `(wash.ps) readtext` reads
  `wash.ps` whole when the trailer loads, and pkcode's `codetokens` and
  `codeblock` draw it, so the program shown and the line count under it
  (the number of lines `codetokens` found, which is `wc -l wash.ps` for a
  file that ends in a newline) cannot drift from the film. The lines it
  lights are found in the text too (the one naming `paintkit.ps`, and the
  six that end in `wash`); the trailer stops with an error if they are
  not there.
- **Short enough to read.** `wash.ps` is written to be shown: its lines
  fit the panel at a legible size, and it is a whole movie on its own
  (`psanim check gallery/trailer/wash.ps`).

- **Every clip is the real film, drawn live.** Each film is read as a
  component from its own directory (`/f-neon (../neon/neon.ps)
  component`) and drawn with `place`, so every frame of the trailer runs
  the films' own PostScript at that moment. Nothing is pasted video, and a
  change to a film shows in the trailer the next time it renders.
- **Reading a sibling's file.** A movie reads only its own directory unless
  it is given more, and PSCat refuses a path with `..` in it. The trailer
  says `% ReadRoot: ..` at the top; the gallery scripts and the docs test
  read that line and pass `--read-root gallery`, and psanim folds `dir/..`
  out of a component's path (`gallery/trailer/../neon/neon.ps` is read as
  `gallery/neon/neon.ps`), so the read roots decide as for any other file.
  The gallery's cache key for the trailer covers every file under that
  root, so it renders again when any film it shows changes.
- **One storyboard.** The beats and transitions are one list at the top
  (`storyboard`), and the film's length is `storylength`. Where each clip
  starts in its film, and how fast it runs, is a second table (`clips`):
  `/At` is the film's start time made negative and divided by its speed,
  so a clip opens on the film's best few seconds.
- **The push is a scale about the middle.** The wall's tiles have the
  canvas's shape, so scaling the wall about the centre by the canvas width
  over a tile's width ends with the middle tile exactly full frame; the
  neon clip then carries on from the film time the tile had reached.
- **Square by a parameter.** `--param shape=square` is read before the
  declaration and sets the canvas; the wall, the hook, the title and the
  strip are measured in vmin, so the same file lays itself out in both.
  The hook is set no wider than nine tenths of the frame.
- **Closer in the square.** A 16:9 film fills only a band across the
  square, so in that cut some films are shown closer about their centre
  (the `framing` table), as far as nothing they show reaches an edge:
  Neon, Halftone (filling the frame), Midnight and Huzzah. The wall's
  tiles are framed the same way, so the push still ends on the neon clip.
  Departures and the clock set their own captions larger there (their
  `/Captions` parameter, 1 by default), and the Turing machine, which runs
  edge to edge, is shown whole without its caption band, whose small type
  changes as it runs.
- **A strip that stops.** Each film in the end strip is placed with
  `/At now - (film time)/speed`, a fresh start on every frame, so the strip
  can hold its films still on a chosen moment without a word for it.
- **Declared cuts.** The zoom transitions and the films themselves change
  abruptly in places (the Turing machine stepping at four times speed, the
  clock's digits melting, the fireworks' flashes), which `psanim check
  --all` would report as pops. They are declared in `/Cuts`, as the frames
  they follow, one list per shape, and must be listed again if the
  storyboard is retimed. The films' own type is a miniature's, and the
  strip under the title runs off both edges: `/TypeFloor 2` and `/Bleed`
  over the title beat say so, so `psanim check` does not report them as
  type too small to read or text cut off.
- **Chosen by a blind look.** A reviewer with no context watched the first
  cut and said what it was and what confused it: the opening frame was
  half empty, the orrery was pillarboxed and slow, the pills naming each
  file read as debug labels, and the end was still moving. This version
  is the answer to that review.
