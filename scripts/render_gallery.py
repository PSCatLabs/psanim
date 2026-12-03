#!/usr/bin/env python3
"""Render the gallery with several films at once, and record what each one cost.

    scripts/render_gallery.py [name ...]     # every piece, or just the named ones

Each film is still made by scripts/build_gallery.sh (one call per film, with the
same environment: NOGIF, PREVIEW, FORCE, GALLERY_ENGINE_ID), so a film's cache
key and its files are exactly what that script alone would make. This script
only decides which films run side by side, and measures them.

Why side by side: a film whose frames depend on earlier frames (a persistent or
stateful movie) renders on one thread, and its contact sheet and poster replay
it from the start, so on its own it leaves every other core idle. A pure film
renders on every core. So films run in two lanes: up to GALLERY_PURE pure films
(default 1), and beside them up to GALLERY_SINGLE single-threaded ones (default
one less than the cores; every core once no pure film is left). The longest go
first, by the previous run's times. A film's own thread count cannot be capped
from here without changing its cache key (the key hashes build_gallery.sh), and
capping the process's cores would change ffmpeg's thread count and so the MP4's
bytes; so lanes are the only lever, and the machine is somewhat oversubscribed
while a pure film overlaps single-threaded ones.

What it writes: site/gallery/timings.json, one entry per film (rendered or
cached, frames, threads, the video render's seconds and fps from render.json,
and the film's whole build: wall seconds and CPU seconds of info, check,
poster, sheet and render together). A film that was up to date keeps the
numbers of the run that rendered it. With GITHUB_STEP_SUMMARY set, the same
table goes to the job's summary, and a film whose CPU seconds grew by more than
GALLERY_REGRESSION (default 25) percent over its previous render is flagged
there and as a warning. CPU seconds, not wall: wall time depends on what else
ran beside the film.
"""
import datetime
import json
import os
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "site", "gallery")
TIMINGS = os.path.join(OUT, "timings.json")
BUILD = os.path.join(ROOT, "scripts", "build_gallery.sh")


def load(path):
    try:
        with open(path) as f:
            return json.load(f)
    except (OSError, ValueError):
        return None


def plan(names, previous, cores):
    """Each film's lane (single or pure) and estimated seconds, from what an earlier run left."""
    films = []
    for name in names:
        render = load(os.path.join(OUT, name, "render.json")) or {}
        info = (load(os.path.join(OUT, name, "info.json")) or {}).get("movie") or {}
        if "threads" in render:
            single = render["threads"] == 1
        elif "mode" in info:
            single = info["mode"] != "pure"
        else:
            single = False
        before = previous.get(name) or {}
        if before.get("wall_seconds"):
            estimate = before["wall_seconds"]
        elif render.get("total_seconds"):
            # A single-threaded film's sheet and poster replay it from the start:
            # its whole build measured about three times its video render (#151).
            estimate = render["total_seconds"] * (3 if single else 1.3)
        else:
            estimate = float("inf")  # never measured: start it early
        films.append({"name": name, "single": single, "estimate": estimate})
    films.sort(key=lambda f: -f["estimate"])
    return films


def run(films, cores, pure_lanes, single_lanes):
    """Run the films, longest first within each lane. Returns name -> result."""
    queue = list(films)
    running = {}  # pid -> (film, start, log file)
    results = {}
    failed = False
    while queue or running:
        if not failed:
            while True:
                pure_left = any(not f["single"] for f in queue) or any(
                    not f["single"] for f, _, _ in running.values())
                n_pure = sum(1 for f, _, _ in running.values() if not f["single"])
                n_single = len(running) - n_pure
                single_cap = single_lanes if pure_left else max(single_lanes, cores)
                pick = next((f for f in queue if (n_single < single_cap if f["single"] else n_pure < pure_lanes)),
                            None)
                if pick is None:
                    break
                queue.remove(pick)
                log = tempfile.TemporaryFile()
                proc = subprocess.Popen(["bash", BUILD, pick["name"]], cwd=ROOT, stdout=log,
                                        stderr=subprocess.STDOUT)
                running[proc.pid] = (pick, time.monotonic(), log)
        if not running:
            break
        pid, status, usage = os.wait4(-1, 0)
        if pid not in running:
            continue
        film, start, log = running.pop(pid)
        wall = time.monotonic() - start
        code = os.waitstatus_to_exitcode(status)
        log.seek(0)
        text = log.read().decode(errors="replace")
        log.close()
        github = bool(os.environ.get("GITHUB_ACTIONS"))
        print(f"::group::{film['name']}" if github else f"-- {film['name']}", flush=True)
        sys.stdout.write(text)
        print("::endgroup::" if github else "", flush=True)
        if code != 0:
            print(f"{film['name']}: scripts/build_gallery.sh failed (exit {code}); "
                  "starting no more films", file=sys.stderr, flush=True)
            failed = True
            queue.clear()
            continue
        results[film["name"]] = {
            "result": "cached" if f"== {film['name']} (up to date)" in text else "rendered",
            "wall_seconds": round(wall, 1),
            "cpu_seconds": round(usage.ru_utime + usage.ru_stime, 1),
        }
    return results, failed


def main():
    names = sys.argv[1:]
    if not names:
        names = sorted(d for d in os.listdir(os.path.join(ROOT, "gallery"))
                       if os.path.isfile(os.path.join(ROOT, "gallery", d, f"{d}.ps")))
    cores = os.cpu_count() or 1
    pure_lanes = max(1, int(os.environ.get("GALLERY_PURE") or 1))
    single_lanes = max(1, int(os.environ.get("GALLERY_SINGLE") or max(1, cores - 1)))
    limit = float(os.environ.get("GALLERY_REGRESSION") or 25)
    previous = (load(TIMINGS) or {}).get("films") or {}

    # Build once here, so the per-film calls find it built and do not queue on cargo's lock.
    subprocess.run(["cargo", "build", "--release", "-q", "-p", "psanim-cli"], cwd=ROOT, check=True)
    films = plan(names, previous, cores)
    print(f"gallery: {len(films)} films on {cores} cores, up to {pure_lanes} pure and "
          f"{single_lanes} single-threaded at once, longest first", flush=True)
    began = time.monotonic()
    results, failed = run(films, cores, pure_lanes, single_lanes)
    wall = time.monotonic() - began
    if failed:
        sys.exit(1)

    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    entries, flagged = {}, []
    for name in names:
        r = results[name]
        render = load(os.path.join(OUT, name, "render.json")) or {}
        before = previous.get(name) or {}
        e = {"result": r["result"], "frames": render.get("frames"), "threads": render.get("threads"),
             "render_seconds": render.get("total_seconds"), "fps": render.get("frames_per_second")}
        if r["result"] == "rendered":
            e.update(wall_seconds=r["wall_seconds"], cpu_seconds=r["cpu_seconds"], measured=now,
                     previous_cpu_seconds=before.get("cpu_seconds"))
            if before.get("cpu_seconds") and r["cpu_seconds"] > before["cpu_seconds"] * (1 + limit / 100):
                flagged.append(name)
        else:
            # Up to date: the numbers of the run that last rendered it, if any did.
            e.update({k: before.get(k) for k in ("wall_seconds", "cpu_seconds", "measured", "previous_cpu_seconds")})
        entries[name] = e
    rendered = [n for n in names if entries[n]["result"] == "rendered"]
    cpu = sum(results[n]["cpu_seconds"] for n in names)
    summary = {
        "generated": now, "cores": cores, "lanes": {"pure": pure_lanes, "single": single_lanes},
        "rendered": len(rendered), "cached": len(names) - len(rendered),
        "wall_seconds": round(wall, 1), "cpu_seconds": round(cpu, 1),
        # How busy the cores were: 1.0 is every core busy for the whole run.
        "utilisation": round(cpu / (wall * cores), 2) if wall > 0 else None,
        "regression_percent": limit, "regressed": flagged, "films": entries,
    }
    os.makedirs(OUT, exist_ok=True)
    with open(TIMINGS, "w") as f:
        json.dump(summary, f, indent=1)
        f.write("\n")
    print(f"gallery: {len(rendered)} rendered, {len(names) - len(rendered)} up to date, "
          f"{wall:.0f} s wall, {cpu:.0f} s CPU ({summary['utilisation']} of {cores} cores)")
    for name in flagged:
        e = entries[name]
        print(f"::warning::{name}: {e['cpu_seconds']:.0f} s CPU, was {e['previous_cpu_seconds']:.0f} s "
              f"(more than {limit:g}% slower)")
    step_summary(summary)


def step_summary(s):
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not path:
        return

    def num(v, fmt="{:.1f}"):
        return "" if v is None else fmt.format(v)

    lines = [
        "## Gallery render times", "",
        f"{s['rendered']} rendered, {s['cached']} up to date in {s['wall_seconds']:.0f} s "
        f"({s['wall_seconds'] / 60:.1f} min) on {s['cores']} cores; {s['cpu_seconds']:.0f} s CPU, "
        f"utilisation {s['utilisation']}. Lanes: {s['lanes']['pure']} pure, {s['lanes']['single']} single-threaded.", "",
    ]
    if s["regressed"]:
        lines += [f"**Slower by more than {s['regression_percent']:g}% (CPU seconds against the previous render):** "
                  + ", ".join(s["regressed"]), ""]
    lines += ["Film wall and CPU cover info, check, poster, sheet and video; cached films show the run that rendered them.", "",
              "| film | result | frames | threads | video s | fps | film wall s | film CPU s | vs previous CPU |",
              "|---|---|--:|--:|--:|--:|--:|--:|---|"]
    films = sorted(s["films"].items(), key=lambda kv: -(kv[1].get("wall_seconds") or 0))
    for name, e in films:
        change = ""
        if e["result"] == "rendered":
            if e.get("previous_cpu_seconds"):
                pct = 100 * (e["cpu_seconds"] / e["previous_cpu_seconds"] - 1)
                change = f"{pct:+.0f}%" + (" **slower**" if name in s["regressed"] else "")
            else:
                change = "no baseline"
        lines.append(f"| {name} | {e['result']} | {num(e['frames'], '{}')} | {num(e['threads'], '{}')} | "
                     f"{num(e['render_seconds'])} | {num(e['fps'])} | {num(e.get('wall_seconds'))} | "
                     f"{num(e.get('cpu_seconds'))} | {change} |")
    with open(path, "a") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
