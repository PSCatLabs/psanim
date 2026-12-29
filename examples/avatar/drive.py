#!/usr/bin/env python3
"""drive.py — prototype driver for a talking psanim avatar.

This is the streaming facade in miniature. In the real system an
LLM + TTS pipeline emits a metadata stream: timestamped viseme
events and emotion targets. Here the stream is events.json (emotion
targets) plus the speech envelope of a synthesized voice standing
in for TTS viseme events. The driver evaluates the avatar
parameters over time — mouth fast, emotions eased, blinks
procedural — and bakes the parameter timeline into a psanim movie:
frame = f(time, parameters). On a device the same evaluation runs
live, one frame at a time; baking is the offline proof.

Usage:
  drive.py --audio voice.mp3 --events events.json --out jolly-talking
  (psanim is found via --psanim, $PSANIM, or PATH)
Produces jolly-talking.ps (the movie), jolly-talking-silent.mp4,
and jolly-talking.mp4 (with audio muxed in).
"""

import argparse
import array
import json
import math
import os
import random
import shutil
import subprocess
import sys
from pathlib import Path

FPS = 30
LEAD = 0.4          # seconds of avatar before the voice starts
TAIL = 0.9          # seconds to settle after it ends
EMOTION_TAU = 0.35  # emotion easing time constant, seconds
PARAMS = ["mouth", "smile", "brow", "lid", "gazeX", "gazeY", "tilt"]
DEFAULTS = {"mouth": 0.0, "smile": 0.4, "brow": 0.0, "lid": 1.0,
            "gazeX": 0.0, "gazeY": 0.0, "tilt": 0.0}
def find_psanim(explicit=None):
    """Locate psanim: --psanim, then $PSANIM, then PATH.

    Falls back to the Muse VM's local install so the demo still
    runs there with no setup; anywhere else, PATH is the contract.
    """
    for candidate in (explicit, os.environ.get("PSANIM"),
                      shutil.which("psanim")):
        if candidate:
            return candidate
    fallback = Path.home() / ("workspace/tools/psanim-0.2.0/"
                              "psanim-0.2.0-x86_64-unknown-linux-gnu/psanim")
    if fallback.exists():
        return str(fallback)
    sys.exit("psanim not found: pass --psanim PATH, set $PSANIM, "
             "or put psanim on PATH")


def audio_duration(path):
    out = subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration",
         "-of", "csv=p=0", str(path)],
        capture_output=True, text=True, check=True)
    return float(out.stdout.strip())


def mouth_envelope(path, duration):
    """Speech amplitude envelope at FPS, mapped to mouth openness.

    A production driver takes viseme events from the TTS engine;
    the envelope is the honest stand-in — it syncs to the actual
    voice, which is the part that has to be right.
    """
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-i", str(path),
         "-f", "s16le", "-ac", "1", "-ar", "16000", "-"],
        capture_output=True, check=True).stdout
    samples = array.array("h")
    samples.frombytes(raw[: len(raw) - len(raw) % 2])
    win = 16000 // FPS
    frames = int(duration * FPS) + 1
    rms = []
    for i in range(frames):
        chunk = samples[i * win:(i + 1) * win]
        if not chunk:
            rms.append(0.0)
            continue
        rms.append(math.sqrt(sum(s * s for s in chunk) / len(chunk)))
    peak = sorted(rms)[int(0.95 * len(rms))] or 1.0
    mouth, level = [], 0.0
    for r in rms:
        target = min(1.0, max(0.0, (r / peak - 0.08)) * 1.7)
        # fast attack, slower release: mouths open quicker than close
        k = 0.75 if target > level else 0.38
        level += (target - level) * k
        mouth.append(round(level, 3))
    return mouth


def evaluate(events, mouth, duration):
    """Parameter timeline: eased emotions, procedural blinks/gaze."""
    total = LEAD + duration + TAIL
    frames = int(total * FPS) + 1
    # emotion targets over time (event times are relative to audio)
    targets = []
    current = dict(DEFAULTS)
    ev = sorted(events, key=lambda e: e["t"])
    for i in range(frames):
        t = i / FPS - LEAD
        while ev and ev[0]["t"] <= t:
            current.update(ev.pop(0)["set"])
        targets.append(dict(current))
    # ease emotions toward targets
    state = dict(DEFAULTS)
    k = 1 - math.exp(-(1 / FPS) / EMOTION_TAU)
    timeline = {p: [] for p in PARAMS}
    rng = random.Random(7)
    blink_at, next_blink = -10.0, rng.uniform(1.2, 2.4)
    for i in range(frames):
        t = i / FPS
        for p in ("smile", "brow", "gazeX", "gazeY", "tilt"):
            state[p] += (targets[i][p] - state[p]) * k
        # blinks: Gaussian dips like the idle loop
        if t >= next_blink:
            blink_at, next_blink = t, t + rng.uniform(2.4, 4.6)
        dt = t - blink_at
        lid = 1 - 0.92 * math.exp(-dt * dt / 0.008)
        # mouth from the envelope, silent outside the audio
        ai = i - int(LEAD * FPS)
        m = mouth[ai] if 0 <= ai < len(mouth) else 0.0
        timeline["mouth"].append(round(m, 3))
        timeline["lid"].append(round(lid, 3))
        for p in ("smile", "brow", "gazeX", "gazeY", "tilt"):
            timeline[p].append(round(state[p], 3))
    return timeline, total


def bake_movie(timeline, total, avatar_ps, out_ps):
    arrays = []
    for p in PARAMS:
        vals = " ".join(f"{v:g}" for v in timeline[p])
        arrays.append(f"/A_{p} [{vals}] def")
    sets = "\n    ".join(
        f"P /{p} A_{p} fi get put" for p in PARAMS)
    movie = f"""%!PS
% jolly-talking.ps — generated by drive.py from a metadata stream.
% The parameter timeline below is the stream, baked: mouth from the
% speech envelope, emotions eased from timestamped targets, blinks
% procedural. A live driver evaluates the same parameters per frame
% instead of baking them; the character program is identical.
<< /Size [1280 720] /Duration {total:.2f} /FPS {FPS}
   /Background [0.16 0.14 0.11] >> animation

{avatar_ps}

% --- baked parameter timeline, {FPS} fps ---
{chr(10).join(arrays)}

/scene {{
  /fi now {FPS} mul floor cvi def
  fi A_mouth length 1 sub gt {{ /fi A_mouth length 1 sub def }} if
  fi 0 lt {{ /fi 0 def }} if
    {sets}
  drawjolly
}} def
"""
    out_ps.write_text(movie)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--audio", required=True)
    ap.add_argument("--events", required=True)
    ap.add_argument("--out", required=True, help="output prefix")
    ap.add_argument("--avatar", default=str(Path(__file__).parent / "avatar.ps"))
    ap.add_argument("--psanim", default=None,
                    help="path to psanim (default: $PSANIM, then PATH)")
    args = ap.parse_args()
    psanim = find_psanim(args.psanim)

    audio = Path(args.audio)
    duration = audio_duration(audio)
    events = json.loads(Path(args.events).read_text())["events"]
    for e in events:  # allow frac-of-audio times
        if "t" not in e:
            e["t"] = e["frac"] * duration
    mouth = mouth_envelope(audio, duration)
    timeline, total = evaluate(events, mouth, duration)

    out_ps = Path(args.out + ".ps")
    bake_movie(timeline, total, Path(args.avatar).read_text(), out_ps)
    silent = Path(args.out + "-silent.mp4")
    subprocess.run([psanim, "check", str(out_ps)], check=True)
    subprocess.run([psanim, "render", str(out_ps), "-o", str(silent)],
                   check=True)
    final = Path(args.out + ".mp4")
    subprocess.run(
        ["ffmpeg", "-y", "-v", "error", "-i", str(silent),
         "-i", str(audio),
         "-filter_complex",
         f"[1:a]adelay={int(LEAD * 1000)}:all=1,apad[a]",
         "-map", "0:v", "-map", "[a]", "-c:v", "copy", "-c:a", "aac",
         "-t", f"{total:.2f}", str(final)],
        check=True)
    print(f"audio {duration:.2f}s, movie {total:.2f}s -> {final}")


if __name__ == "__main__":
    sys.exit(main())
