# The trailer

A 22.9 second launch trailer (1280x720, 30 fps; 1080x1080 with
`--param shape=square`) made of the gallery itself:

1. **The wall** (0 to 3 s): nine gallery films playing at once in a three
   by three grid, the rows sliding in from the sides, over the line "Every
   film here is one PostScript program". The camera then pushes into the
   middle tile, the neon sign, until it fills the frame.
2. **The cut** (3 to 18.4 s): seven films full frame, two and a half
   seconds each, joined by psanim's own transitions (push, zoom, wipe,
   iris, dissolve): Neon (the second line strikes), Orrery, A Turing
   machine at work (the busy beaver's long stretch, at four times speed and
   closer than the film frames it), Departures (the board turns over),
   Midnight (23:59:59 melts into 00:00:00), Banner (the sheets close up
   into HELLO) and Huzzah (the release lands and the sky fills). A pill at
   the bottom left names each clip's file.
3. **The title** (18.4 to 22.9 s): the logo film, "animation in
   PostScript" and `pscatlabs.github.io/psanim`, over a strip of the same
   films still running, drifting left. It holds, fully arrived, for the
   last three seconds.

```sh
psanim render gallery/trailer/trailer.ps --read-root gallery -o trailer.mp4
psanim render gallery/trailer/trailer.ps --read-root gallery --param shape=square -o trailer-square.mp4
# for X's 15 MB limit on GIFs
psanim render gallery/trailer/trailer.ps --read-root gallery --width 640 --fps 15 -o trailer.gif
```

Render them from the repository's root; the files land where `-o` says
(the launch posts used `out/trailer/`, which git ignores).

## How it is made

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
  declaration and sets the canvas; the wall, the pill, the title and the
  strip are measured in vmin, so the same file lays itself out in both.
- **Declared cuts.** The films change abruptly in places of their own (the
  Turing machine stepping at four times speed, the clock's digits melting,
  the fireworks' flashes), which `psanim check --all` would report as
  pops. They are declared in `/Cuts`, one list per shape, and must move if
  the storyboard is retimed.
