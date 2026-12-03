#!/usr/bin/env python3
"""Fresh's soundtrack: a 34 second, 120 bpm beat, synthesized from nothing.

    python3 gallery/fresh/beat.py /tmp/fresh.wav
    ffmpeg -i /tmp/fresh.wav -c:a libopus -b:a 64k -map_metadata -1 gallery/fresh/fresh.ogg

Standard library only, no samples, no randomness that is not seeded: the
same WAV every run. The film's storyboard is on the same grid (fresh.ps):
a kick on every beat (the metronome squares), a clap on beats 2 and 4, a
hat on the off-beats, a bass note per bar under the bar-line flash, and a
crash on each cut between shots. The track and this script are dedicated
to the public domain under CC0 1.0.
"""
import math
import struct
import sys
import wave

RATE = 48_000
BPM = 120
BEAT = 60 / BPM
# Shot lengths in beats, as in fresh.ps's storyboard.
SHOTS = [8, 8, 8, 8, 8, 12, 6, 6, 4]
BEATS = sum(SHOTS)
SECONDS = BEATS * BEAT
# One bass root per bar (Hz): A, F, C, G.
ROOTS = [55.00, 43.65, 65.41, 49.00]

out = [0.0] * round(SECONDS * RATE)


def add(start, length, voice):
    """Mix voice(t) into the track from `start` seconds for `length` seconds."""
    i0 = round(start * RATE)
    for i in range(i0, min(len(out), i0 + round(length * RATE))):
        out[i] += voice((i - i0) / RATE)


class Noise:
    """A seeded linear congruential generator: white noise in [-1, 1]."""

    def __init__(self, seed):
        self.s = seed

    def __call__(self, _t):
        self.s = (self.s * 1103515245 + 12345) & 0x7FFFFFFF
        return self.s / 0x3FFFFFFF - 1


def kick(t):
    # A sine falling from 150 Hz to 50 Hz, the phase integrated by hand.
    phase = 2 * math.pi * (50 * t + 100 * 0.04 * (1 - math.exp(-t / 0.04)))
    return 0.9 * math.sin(phase) * math.exp(-t / 0.12)


def clap(seed):
    n = Noise(seed)
    return lambda t: 0.35 * n(t) * math.exp(-t / 0.05) + 0.15 * math.sin(2 * math.pi * 190 * t) * math.exp(-t / 0.03)


def hat(seed):
    n, prev = Noise(seed), [0.0]

    def voice(t):
        # A first difference of the noise: a crude high-pass.
        v = n(t)
        d, prev[0] = v - prev[0], v
        return 0.12 * d * math.exp(-t / 0.018)
    return voice


def crash(seed):
    n, prev = Noise(seed), [0.0]

    def voice(t):
        v = n(t)
        d, prev[0] = v - prev[0], v
        return 0.10 * d * math.exp(-t / 0.6)
    return voice


def bass(freq):
    def voice(t):
        env = min(1, t / 0.01) * math.exp(-t / 0.35)
        w = 2 * math.pi * freq * t
        return 0.32 * env * (math.sin(w) + 0.35 * math.sin(2 * w) + 0.12 * math.sin(3 * w))
    return voice


cuts = {sum(SHOTS[:k]) for k in range(len(SHOTS))}
for b in range(BEATS):
    t = b * BEAT
    add(t, 0.6, kick)
    if b % 2 == 1:
        add(t, 0.3, clap(1000 + b))
    add(t + BEAT / 2, 0.1, hat(2000 + b))
    root = ROOTS[(b // 4) % len(ROOTS)]
    add(t, BEAT, bass(root if b % 4 != 2 else root * 1.5))
    if b in cuts:
        add(t, 2.5, crash(3000 + b))

# Normalize to -1 dBFS peak, with a 20 ms fade at the end.
peak = max(abs(v) for v in out)
gain = 10 ** (-1 / 20) / peak
fade = round(0.02 * RATE)
frames = bytearray()
for i, v in enumerate(out):
    edge = min(1, (len(out) - 1 - i) / fade)
    frames += struct.pack("<h", round(32767 * gain * edge * v))

with wave.open(sys.argv[1] if len(sys.argv) > 1 else "fresh.wav", "wb") as w:
    w.setnchannels(1)
    w.setsampwidth(2)
    w.setframerate(RATE)
    w.writeframes(bytes(frames))
