#!/usr/bin/env python3
"""Render a movie with sound cues made by ffmpeg, as a host would (#201).

    python3 scripts/cue_demo.py MOVIE.ps -o FILM.mp4 [--psanim BIN] [-j N]
    python3 scripts/cue_demo.py --measure FILM.mp4 --kind cards|bars

The spike's demo of "PostScript says when and what kind; the host makes the
sound". The movie prints its cues in setup, one line each:

    CUE <t> <voice> key=value ...

(`examples/sound/cards.ps` and `barsound.ps` work them out from their
storyboards). This script reads those lines from `psanim frame --at 0`,
makes each voice from ffmpeg's own sources (lavfi: aevalsrc, anoisesrc,
afade), delays each to its time, mixes them into one WAV and muxes it with
`psanim render --audio`. No asset, no engine change.

Voices, all mono at 48 kHz; every one takes gain=:
  thud              a falling sine (90 to 50 Hz) and a brown-noise knock
  tick              a 2.6 kHz ping and a hiss, 50 ms
  whoosh  len=      pink noise around 900 Hz swelling for len seconds
  chime             three partials of A5, ringing 1.8 s
  tone    hz= len=  a sine held len seconds
  glide   from= to= len= hold=  a sine whose pitch rises evenly from `from`
                    to `to` over len seconds (quietly), then holds `to` for hold

--measure decodes a rendered film's sound and pictures (ffmpeg, numpy) and
prints, per event, when the picture shows it and when the sound starts:
for cards, the frame each card lands on the table, the thud's onset, and
the frame its impact squash is over; for bars,
the frame each bar starts and stops growing, the onset of its rising tone and
the pitch it holds.
"""
import argparse
import json
import math
import os
import re
import subprocess
import sys
import tempfile

RATE = 48000
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def default_psanim():
    for p in ("out/bin/psanim", "target/release/psanim"):
        if os.path.exists(os.path.join(ROOT, p)):
            return os.path.join(ROOT, p)
    return "psanim"


def read_cues(psanim, movie):
    """The movie's CUE lines, from running its setup once."""
    with tempfile.TemporaryDirectory() as d:
        out = subprocess.run(
            [psanim, "frame", movie, "--at", "0", "--scale", "0.1", "-o", os.path.join(d, "f.png")],
            capture_output=True, text=True, check=True,
        ).stderr  # what a program prints goes to standard error
    cues = []
    for line in out.splitlines():
        if not line.startswith("CUE "):
            continue
        parts = line.split()
        opts = dict(p.split("=", 1) for p in parts[3:])
        cues.append((float(parts[1]), parts[2], {k: float(v) for k, v in opts.items()}))
    return cues


def duration(psanim, movie):
    out = subprocess.run([psanim, "info", movie, "--json"], capture_output=True, text=True, check=True).stdout
    return json.loads(out)["movie"]["duration"]


def voice(name, o):
    """lavfi sources for one cue: a list of filtergraph strings."""
    g = o.get("gain", 0.5)
    ev = lambda expr, d: f"aevalsrc='{expr}':s={RATE}:d={d}"
    if name == "thud":
        return [
            ev(f"{g}*sin(2*PI*(50*t+40*(1-exp(-28*t))/28))*exp(-11*t)*min(1,t*600)", 0.45),
            f"anoisesrc=c=brown:a={g * 0.5}:d=0.09:r={RATE},lowpass=f=320,afade=t=out:d=0.09",
        ]
    if name == "tick":
        return [
            ev(f"{g}*sin(2*PI*2600*t)*exp(-90*t)*min(1,t*2000)", 0.05),
            f"anoisesrc=c=white:a={g * 0.3}:d=0.012:r={RATE},highpass=f=3000",
        ]
    if name == "whoosh":
        n = o.get("len", 0.5)
        return [
            f"anoisesrc=c=pink:a={g}:d={n}:r={RATE},bandpass=f=900:width_type=o:w=2,"
            f"afade=t=in:d={n * 0.92:.4f}:curve=exp,afade=t=out:st={n - 0.04:.4f}:d=0.04"
        ]
    if name == "chime":
        return [ev(f"{g}*(0.6*sin(2*PI*880*t)*exp(-2.5*t)+0.3*sin(2*PI*1760*t)*exp(-4*t)"
                   f"+0.15*sin(2*PI*2640*t)*exp(-6*t))*min(1,t*400)*min(1,(1.8-t)/0.4)", 1.8)]
    if name == "tone":
        hz, n = o["hz"], o.get("len", 0.4)
        return [ev(f"{g}*sin(2*PI*{hz}*t)*min(1,t/0.01)*min(1,({n}-t)/0.04)", n)]
    if name == "glide":
        f0, f1, n, hold = o["from"], o["to"], o.get("len", 0.9), o.get("hold", 0)
        # Pitch even in time, f(t) = f0 r^(t/n), then held at f1: the phase is
        # its integral, so the rise runs into the held note with no click.
        r = f1 / f0
        rise = f"{f0}*{n}*(pow({r},t/{n})-1)/log({r})" if abs(r - 1) > 1e-6 else f"{f0}*t"
        at_n = f0 * n * (r - 1) / math.log(r) if abs(r - 1) > 1e-6 else f0 * n
        phase = f"if(lt(t,{n}),{rise},{at_n}+{f1}*(t-{n}))"
        # Quieter while it rises; full as it lands.
        amp = f"(0.4+0.6*clip((t-{n}+0.03)/0.03,0,1))" if hold > 0 else "1"
        end = n + hold
        return [ev(f"{g}*{amp}*sin(2*PI*({phase}))*min(1,t/0.02)*min(1,({end}-t)/0.04)", end)]
    raise SystemExit(f"cue_demo: unknown voice {name!r}")


def make_track(cues, seconds, wav):
    """Every cue's sources, each delayed to its time, mixed unscaled into a WAV."""
    args = ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y"]
    chains = []
    k = 0
    for t, name, o in cues:
        for src in voice(name, o):
            args += ["-f", "lavfi", "-i", src]
            chains.append(f"[{k}:a]aformat=sample_rates={RATE}:channel_layouts=mono,"
                          f"adelay={round(t * 1000, 3)}:all=1[c{k}]")
            k += 1
    mix = "".join(f"[c{i}]" for i in range(k))
    graph = ";".join(chains) + f";{mix}amix=inputs={k}:normalize=0:duration=longest,apad,atrim=0:{seconds}[out]"
    args += ["-filter_complex", graph, "-map", "[out]", "-ac", "2", "-ar", str(RATE), "-c:a", "pcm_s16le", wav]
    subprocess.run(args, check=True)


def build(a):
    cues = read_cues(a.psanim, a.movie)
    if not cues:
        raise SystemExit("cue_demo: the movie printed no CUE lines")
    seconds = duration(a.psanim, a.movie)
    wav = a.wav or os.path.splitext(a.output)[0] + ".cues.wav"
    make_track(cues, seconds, wav)
    print(f"{len(cues)} cues -> {wav}")
    for t, name, o in cues:
        print(f"  {t:7.3f}  {name:6}  " + " ".join(f"{k}={v:g}" for k, v in o.items()))
    subprocess.run([a.psanim, "render", a.movie, "--audio", wav, "-o", a.output, "-j", str(a.threads), "-q"],
                   check=True, stdout=subprocess.DEVNULL)
    print(f"wrote {a.output}")


# ---- measuring a rendered film ----

def pcm(film, af=None):
    """The film's sound, mono float, through ffmpeg filters af (causal, so an onset is not smeared earlier)."""
    import numpy as np
    args = ["ffmpeg", "-v", "error", "-i", film] + (["-af", af] if af else []) + \
        ["-f", "f32le", "-ac", "1", "-ar", str(RATE), "-"]
    return np.frombuffer(subprocess.run(args, capture_output=True, check=True).stdout, np.float32)


def decode(film):
    import numpy as np
    probe = json.loads(subprocess.run(
        ["ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries", "stream=r_frame_rate,width,height",
         "-of", "json", film], capture_output=True, text=True, check=True).stdout)["streams"][0]
    num, den = map(int, probe["r_frame_rate"].split("/"))
    w, h = 320, 180
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", film, "-vf", f"scale={w}:{h},format=rgb24",
                          "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
    frames = np.frombuffer(raw, np.uint8).reshape(-1, h, w, 3).astype(np.float32)
    return pcm(film), frames, num / den


def onsets(x, thresh_db=-34, quiet_s=0.15):
    """Times (s) where the 5 ms RMS first rises above thresh after quiet_s below it."""
    import numpy as np
    hop = RATE // 200
    n = len(x) // hop
    rms = np.sqrt((x[: n * hop].reshape(n, hop) ** 2).mean(axis=1) + 1e-12)
    db = 20 * np.log10(rms * np.sqrt(2))
    out, below = [], int(quiet_s * 200)
    run = below
    for i, v in enumerate(db):
        if v > thresh_db:
            if run >= below:
                out.append(i * hop / RATE)
            run = 0
        else:
            run += 1
    return out


def pitch(x, t0, t1):
    import numpy as np
    seg = x[int(t0 * RATE): int(t1 * RATE)] * np.hanning(int(t1 * RATE) - int(t0 * RATE))
    spec = np.abs(np.fft.rfft(seg, 1 << 18))
    return np.fft.rfftfreq(1 << 18, 1 / RATE)[spec.argmax()]


def measure(a):
    import numpy as np
    x, frames, fps = decode(a.measure)
    if a.kind == "cards":
        # The middle of each card's column (canvas x 280 + 240 i, +-50, clear of a
        # neighbour's tilted corner as it falls), in the 320-wide frames.
        whites = (frames.min(axis=3) > 200)
        # The thud is the only sound below 150 Hz (the whoosh before it is around 900).
        thuds = onsets(pcm(a.measure, "lowpass=f=150,lowpass=f=150"))
        print("card  lands (frame, s)   thud onset (s)   sound - picture (ms)   settles (frame, s)")
        for i in range(4):
            c0, c1 = int((280 + 240 * i - 50) / 4), int((280 + 240 * i + 50) / 4)
            edges = []
            for f in whites:
                rows = np.nonzero(f[:, c0:c1].any(axis=1))[0]
                edges.append((rows.min(), rows.max()) if len(rows) > 10 else (np.nan, np.nan))
            edges = np.array(edges, dtype=float)
            final = edges[-1]
            # Lands: the first frame its lower edge is on the table (within 2 px of where
            # it ends) for good. Settles: the first frame both edges are exactly where they
            # end up, so the impact's squash (which keeps the centre still) is over too.
            low = np.abs(edges[:, 1] - final[1]) <= 2
            k = next(k for k in range(len(low)) if low[k:].all())
            # (Against the edges 0.4 s after landing: the last beat's gold outline
            # later moves the edges a pixel.)
            ref = edges[min(k + int(0.4 * fps), len(edges) - 1)]
            still = (edges[k:] == ref).all(axis=1)
            ks = k + next(j for j in range(len(still)) if still[j:int(0.4 * fps) + 1].all())
            tv = k / fps
            ta = min(thuds, key=lambda t: abs(t - tv))
            print(f"  {i}   {k:4d}  {tv:6.3f}        {ta:7.3f}          {1000 * (ta - tv):+6.1f}"
                  f"                {ks:4d}  {ks / fps:6.3f}")
    else:
        # Each bar's column: canvas x 220 + 120 i + 21.6 .. + 76.8; height = bar-coloured rows.
        bar = (frames[..., 2] > 120) & (frames[..., 2] - frames[..., 0] > 60)
        rises = onsets(x, thresh_db=-40, quiet_s=0.3)
        print("bar  first drawn (s)  rise onset (s)  diff (ms)  stops (s)  held pitch (Hz)")
        heights, pitches = [], []
        for i in range(7):
            c0, c1 = int((220 + 120 * i + 30) / 4), int((220 + 120 * i + 70) / 4)
            hts = bar[:, :, c0:c1].any(axis=2).sum(axis=1)
            start = next(k for k in range(len(hts)) if hts[k] > 0)
            top = hts[: int(len(hts) * 0.85)].max()
            stop = next(k for k in range(start, len(hts)) if hts[k] >= top)
            ts, te = start / fps, stop / fps
            ta = min(rises, key=lambda t: abs(t - ts))
            hz = pitch(x, te + 0.08, te + 0.38)
            heights.append(top)
            pitches.append(hz)
            print(f"  {i}  {ts:9.3f}        {ta:7.3f}       {1000 * (ta - ts):+6.1f}   {te:7.3f}   "
                  f"{hz:7.1f}   (bar {top} px)")
        order = lambda v: sorted(range(len(v)), key=lambda i: v[i])
        print(f"bars by height {order(heights)}, by pitch {order(pitches)}: "
              f"{'the same order' if order(heights) == order(pitches) else 'DIFFERENT'}; "
              f"highest note: bar {order(pitches)[-1]}, tallest: bar {order(heights)[-1]}")
    print(f"peak {20 * np.log10(np.abs(x).max()):.1f} dBFS")


def main():
    p = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    p.add_argument("movie", nargs="?")
    p.add_argument("-o", "--output")
    p.add_argument("--wav", help="where to keep the cue track (default: beside the film)")
    p.add_argument("--psanim", default=default_psanim())
    p.add_argument("-j", "--threads", type=int, default=3)
    p.add_argument("--measure", metavar="FILM")
    p.add_argument("--kind", choices=["cards", "bars"])
    a = p.parse_args()
    if a.measure:
        if not a.kind:
            p.error("--measure needs --kind")
        return measure(a)
    if not a.movie or not a.output:
        p.error("give MOVIE and -o FILM")
    if re.search(r"\.(gif)$", a.output) or os.path.isdir(a.output):
        p.error("a film with sound: .mp4 or .webm")
    build(a)


if __name__ == "__main__":
    sys.exit(main())
