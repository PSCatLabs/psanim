#!/usr/bin/env python3
"""The song the skill's audio chapter is written to: 13 s at 100 bpm, synthesized.

    python3 scripts/make_audio_example.py out/song.wav
    psanim analyze out/song.wav --rate 20 -o skills/psanim/references/example-song.csv
    scripts/sync_plugin_skill.sh

The chapter's examples (skills/psanim/references/audio.md) are run by
crates/psanim/tests/docs.rs on that CSV, so they play to real beats. Make it
again when the analyzer's version goes up. Half a second of silence, then 20
beats: a kick on each, a bass note under it, a hat between from beat 8 (the
"drop") and a clap on 2 and 4 from there; then the last note rings out.
Standard library only, the same WAV every run. The song, its analysis and
this script are dedicated to the public domain under CC0 1.0.
"""
import math
import struct
import sys
import wave

RATE = 48_000
BEAT = 60 / 100
START, BEATS, DROP, SECONDS = 0.5, 20, 8, 13.0
ROOTS = [55.00, 43.65, 65.41, 49.00]  # one bass note a bar (Hz): A, F, C, G

out = [0.0] * round(SECONDS * RATE)


def add(start, length, voice):
    """Mix voice(t) into the song from `start` seconds for `length` seconds."""
    i0 = round(start * RATE)
    for i in range(i0, min(len(out), i0 + round(length * RATE))):
        out[i] += voice((i - i0) / RATE)


def noise(seed):
    """White noise in [-1, 1], from a seeded linear congruential generator."""
    state = seed

    def voice():
        nonlocal state
        state = (state * 1103515245 + 12345) & 0x7FFFFFFF
        return state / 0x3FFFFFFF - 1

    return voice


def kick(t):
    phase = 2 * math.pi * (50 * t + 4 * (1 - math.exp(-t / 0.04)))
    return 0.9 * math.sin(phase) * math.exp(-t / 0.12)


def bass(freq):
    def voice(t):
        w = 2 * math.pi * freq * t
        return 0.3 * min(1, t / 0.01) * math.exp(-t / 0.35) * (math.sin(w) + 0.35 * math.sin(2 * w))

    return voice


def hiss(seed, gain, fall):
    n = noise(seed)
    return lambda t: gain * n() * math.exp(-t / fall)


for b in range(BEATS):
    t = START + b * BEAT
    add(t, 0.6, kick)
    add(t, BEAT, bass(ROOTS[b // 4 % len(ROOTS)]))
    if b >= DROP:
        add(t + BEAT / 2, 0.1, hiss(100 + b, 0.15, 0.018))
        if b % 2:
            add(t, 0.3, hiss(200 + b, 0.35, 0.05))

gain = 10 ** (-1 / 20) / max(abs(v) for v in out)
with wave.open(sys.argv[1], "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(RATE)
    w.writeframes(b"".join(struct.pack("<h", round(32767 * gain * v)) for v in out))
