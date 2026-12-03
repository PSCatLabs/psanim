#!/usr/bin/env python3
"""Render the gallery with several films at once, and record what each one cost.

    scripts/render_gallery.py [name ...]     # every piece, or just the named ones

Each film is still made by scripts/build_gallery.sh (one call per film, with
the same environment: NOGIF, PREVIEW, FORCE, GALLERY_ENGINE_ID), so a film's
cache key and its files are exactly what that script alone would make. This
script only decides which films run side by side, and measures them.

Why side by side: a film whose frames depend on earlier frames (a persistent or
stateful movie) renders on one thread, and its contact sheet and poster replay
it from the start, so on its own it leaves every other core idle. A pure film
renders on every core. So films run in two lanes: up to GALLERY_PURE pure films
(default 1), and beside them up to GALLERY_SINGLE single-threaded ones (default
one less than the cores; every core once no pure film is left), and never more
than GALLERY_JOBS films in all (default: no limit beyond the lanes; 1 renders
one film after another). The longest go first, by the previous run's times. A
film's own thread count cannot be capped from here without changing its cache
key (the key hashes build_gallery.sh), and capping the process's cores would
change ffmpeg's thread count and so the MP4's bytes; so lanes are the only
lever, and the machine is somewhat oversubscribed while a pure film overlaps
single-threaded ones.

What it writes: site/gallery/timings.json, one entry per film (rendered or
cached, frames, threads, the video render's seconds and fps from render.json,
and the film's whole build: wall seconds and CPU seconds of info, check,
poster, sheet and render together). A film that was up to date keeps the
numbers of the run that rendered it. With GITHUB_STEP_SUMMARY set, the same
table goes to the job's summary.

Slower films. A film's CPU seconds against its previous render is a ratio. The
films rendered in one run share the runner and the contention, so a film is
flagged (in the summary, and as a warning) when its ratio exceeds the median
ratio of its kind (single-threaded or pure; of all films when fewer than three
of its kind were rendered) by more than GALLERY_REGRESSION (default 25)
percent. A raw comparison would flag every film whenever the runner is slower:
hosted runners differ by half again in speed from one run to the next, and a
single-threaded film's CPU seconds grow by half when it shares the cores
(#151). With fewer than five films to compare, nothing is flagged, nor is a
film that took under ten CPU seconds. A slowdown of every film shows only in
the median, so the run is flagged as a whole when the median grew by more than
the limit and the films were last rendered on the same CPU.
"""
import datetime
import json
import os
import platform
import statistics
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


def cpu_model():
    try:
        with open("/proc/cpuinfo") as f:
            for line in f:
                if line.startswith("model name"):
                    return line.split(":", 1)[1].strip()
    except OSError:
        pass
    try:
        return subprocess.run(["sysctl", "-n", "machdep.cpu.brand_string"], capture_output=True,
                              text=True).stdout.strip() or platform.processor()
    except OSError:
        return platform.processor()


def run(films, cores, pure_lanes, single_lanes, jobs):
    """Run the films, longest first within each lane. Returns name -> result."""
    queue = list(films)
    running = {}  # pid -> (film, start, log file)
    results = {}
    failed = False
    began = time.monotonic()
    while queue or running:
        if not failed:
            while len(running) < jobs:
                pure_left = any(not f["single"] for f in queue) or any(
                    not f["single"] for f, *_ in running.values())
                n_pure = sum(1 for f, *_ in running.values() if not f["single"])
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
                # The Popen is kept until its film is reaped below: CPython reaps a
                # dropped Popen's process itself, which would hide it from wait4.
                running[proc.pid] = (pick, time.monotonic(), log, proc)
        if not running:
            break
        pid, status, usage = os.wait4(-1, 0)
        if pid not in running:
            continue
        film, start, log, proc = running.pop(pid)
        wall = time.monotonic() - start
        code = os.waitstatus_to_exitcode(status)
        proc.returncode = code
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
            "started_at": round(start - began, 1),
            # Peak resident size of the largest process (kilobytes on Linux, bytes on macOS).
            "max_rss": usage.ru_maxrss,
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
    jobs = max(1, int(os.environ.get("GALLERY_JOBS") or 1 << 30))
    limit = float(os.environ.get("GALLERY_REGRESSION") or 25)
    previous = (load(TIMINGS) or {}).get("films") or {}

    # Build once here, so the per-film calls find it built and do not queue on cargo's lock.
    subprocess.run(["cargo", "build", "--release", "-q", "-p", "psanim-cli"], cwd=ROOT, check=True)
    films = plan(names, previous, cores)
    model = cpu_model()
    print(f"gallery: {len(films)} films on {cores} cores ({model}), up to {pure_lanes} pure and "
          f"{single_lanes} single-threaded at once" + (f", {jobs} in all" if jobs < 1 << 30 else "")
          + ", longest first", flush=True)
    began = time.monotonic()
    results, failed = run(films, cores, pure_lanes, single_lanes, jobs)
    wall = time.monotonic() - began
    if failed:
        sys.exit(1)

    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    entries = {}
    for name in names:
        r = results[name]
        render = load(os.path.join(OUT, name, "render.json")) or {}
        before = previous.get(name) or {}
        e = {"result": r["result"], "frames": render.get("frames"), "threads": render.get("threads"),
             "render_seconds": render.get("total_seconds"), "fps": render.get("frames_per_second")}
        if r["result"] == "rendered":
            e.update(wall_seconds=r["wall_seconds"], cpu_seconds=r["cpu_seconds"], started_at=r["started_at"],
                     max_rss=r["max_rss"], cpu=model, measured=now, previous_cpu_seconds=before.get("cpu_seconds"),
                     previous_cpu=before.get("cpu"))
        else:
            # Up to date: the numbers of the run that last rendered it, if any did.
            e.update({k: before.get(k) for k in ("wall_seconds", "cpu_seconds", "started_at", "max_rss", "cpu",
                                                 "measured", "previous_cpu_seconds", "previous_cpu")})
        entries[name] = e
    # Each rendered film's CPU seconds against its previous render, then against the median of its kind.
    ratios = {n: e["cpu_seconds"] / e["previous_cpu_seconds"] for n, e in entries.items()
              if e["result"] == "rendered" and e.get("previous_cpu_seconds")}
    median = statistics.median(ratios.values()) if len(ratios) >= 5 else None
    kind_median = {}
    for single in (True, False):
        kind = [v for n, v in ratios.items() if (entries[n]["threads"] == 1) == single]
        kind_median[single] = statistics.median(kind) if median and len(kind) >= 3 else median
    for n, e in entries.items():
        if n in ratios:
            m = kind_median[e["threads"] == 1]
            e["ratio"] = round(ratios[n], 3)
            e["relative"] = round(ratios[n] / m, 3) if m else None
    # A film of a few CPU seconds is left out: its timing is mostly noise.
    flagged = [n for n in names if entries[n].get("relative") and entries[n]["relative"] > 1 + limit / 100
               and entries[n]["cpu_seconds"] >= 10]
    # The whole run slower, on the CPU the films were last rendered on.
    same_cpu = [v for n, v in ratios.items() if entries[n].get("previous_cpu") == model]
    whole = statistics.median(same_cpu) if len(same_cpu) >= 5 else None
    run_slower = bool(whole and whole > 1 + limit / 100)
    # Films not in this run (a run of named films) keep their entries.
    for name, e in previous.items():
        if name not in entries and os.path.isfile(os.path.join(ROOT, "gallery", name, f"{name}.ps")):
            entries[name] = e
    rendered = [n for n in names if entries[n]["result"] == "rendered"]
    cpu = sum(results[n]["cpu_seconds"] for n in names)
    summary = {
        "generated": now, "cores": cores, "cpu": model,
        "lanes": {"pure": pure_lanes, "single": single_lanes, "jobs": jobs if jobs < 1 << 30 else None},
        "rendered": len(rendered), "cached": len(names) - len(rendered),
        "wall_seconds": round(wall, 1), "cpu_seconds": round(cpu, 1),
        # How busy the cores were: 1.0 is every core busy for the whole run.
        "utilisation": round(cpu / (wall * cores), 2) if wall > 0 else None,
        "median_ratio": round(median, 3) if median else None,
        "same_cpu_median_ratio": round(whole, 3) if whole else None, "run_slower": run_slower,
        "regression_percent": limit, "regressed": flagged, "run": names, "films": entries,
    }
    os.makedirs(OUT, exist_ok=True)
    with open(TIMINGS, "w") as f:
        json.dump(summary, f, indent=1)
        f.write("\n")
    print(f"gallery: {len(rendered)} rendered, {len(names) - len(rendered)} up to date, "
          f"{wall:.0f} s wall, {cpu:.0f} s CPU ({summary['utilisation']} of {cores} cores)")
    for name in flagged:
        e = entries[name]
        print(f"::warning::{name}: {e['cpu_seconds']:.0f} s CPU, was {e['previous_cpu_seconds']:.0f} s; "
              f"{100 * (e['relative'] - 1):.0f}% slower than the run's other films of its kind")
    if run_slower:
        print(f"::warning::every film is slower: median {whole:.2f} times its previous CPU seconds, on the same CPU ({model})")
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
        f"utilisation {s['utilisation']}. CPU: {s['cpu']}. Lanes: {s['lanes']['pure']} pure, "
        f"{s['lanes']['single']} single-threaded" + (f", {s['lanes']['jobs']} in all" if s["lanes"]["jobs"] else "") + ".", "",
    ]
    if s["run_slower"]:
        lines += [f"**The whole run is slower:** on the same CPU as before, the median film took "
                  f"{s['same_cpu_median_ratio']:.2f} times its previous CPU seconds.", ""]
    if s["median_ratio"]:
        lines += [f"CPU seconds against each film's previous render: median {s['median_ratio']:.2f} "
                  "(the runner and the contention). The last column is each film against the median "
                  "of its kind (single-threaded or pure).", ""]
    else:
        lines += ["Too few films with a previous render to compare (five needed): nothing is flagged.", ""]
    if s["regressed"]:
        lines += [f"**Slower by more than {s['regression_percent']:g}% than the run's other films:** "
                  + ", ".join(s["regressed"]), ""]
    lines += ["Film wall and CPU cover info, check, poster, sheet and video; cached films show the run that rendered them.", "",
              "| film | result | frames | threads | video s | fps | started s | film wall s | film CPU s | vs median |",
              "|---|---|--:|--:|--:|--:|--:|--:|--:|---|"]
    films = sorted(((n, s["films"][n]) for n in s["run"]), key=lambda kv: -(kv[1].get("wall_seconds") or 0))
    for name, e in films:
        change = ""
        if e["result"] == "rendered":
            if e.get("relative"):
                change = f"{100 * (e['relative'] - 1):+.0f}%" + (" **slower**" if name in s["regressed"] else "")
            elif e.get("ratio"):
                change = "not comparable"
            else:
                change = "no baseline"
        lines.append(f"| {name} | {e['result']} | {num(e['frames'], '{}')} | {num(e['threads'], '{}')} | "
                     f"{num(e['render_seconds'])} | {num(e['fps'])} | {num(e.get('started_at'))} | {num(e.get('wall_seconds'))} | "
                     f"{num(e.get('cpu_seconds'))} | {change} |")
    with open(path, "a") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
