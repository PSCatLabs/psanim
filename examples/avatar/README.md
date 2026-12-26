# Talking avatar example

A deterministic talking avatar: a character drawn by a PostScript
program, driven by a metadata stream of the kind an LLM + TTS
pipeline emits — timestamped emotion targets plus speech timing.
No image model, no GPU; identical frames on every machine.

## Pieces

- `avatar.ps` — the rig. A parameter dict `P` (mouth, smile, brow,
  lid, gazeX, gazeY, tilt) and a character procedure that draws
  from it. Jolly is the example; any character honouring the same
  parameters can be driven by the same stream, so appearance is
  arbitrary. Idle life (bob, breathing) is procedural from `now`,
  so the avatar never freezes between events.
- `events.json` — a demo metadata stream: emotion targets
  timestamped against the speech. In production a facade over the
  LLM/TTS APIs emits this; viseme events come from the TTS engine.
- `drive.py` — the driver. Evaluates parameters over time (mouth
  fast, emotions eased with a 350 ms time constant, blinks
  procedural), bakes the timeline into a psanim movie, renders it,
  and muxes the voice. Mouth openness here comes from the speech
  envelope — the stand-in for TTS viseme events; it syncs to the
  actual voice, which is the part that has to be right.
- `jolly-talking.ps` — a generated movie: the demo stream baked
  into a parameter timeline. Render it directly, no voice needed.

## Run it

```
psanim render examples/avatar/jolly-talking.ps -o jolly-talking.mp4
```

Or drive it from your own voice recording and event stream:

```
python3 examples/avatar/drive.py --audio voice.mp3 \
    --events examples/avatar/events.json --out jolly-talking
```

`drive.py` finds psanim via `--psanim`, `$PSANIM`, or PATH. It
needs `ffmpeg`/`ffprobe` for the envelope and the audio mux.

## Where this goes

- The seam is the event stream: everything upstream (STT, LLM,
  TTS) terminates in timestamped emotion/viseme events; the
  character program neither knows nor cares where they came from.
- A live mode would evaluate the frame function against a live
  parameter stream and present frames to a display, instead of
  baking the timeline into the movie. The character program and
  the event format don't change.
- pscat's host procedure calls are the other seam: a host driver
  could set `P` and call the character procedure per frame without
  going through a movie file at all.
