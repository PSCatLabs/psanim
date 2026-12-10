#!/usr/bin/env python3
"""Render the gallery with several films at once, and record what each one cost.

    scripts/render_gallery.py [name ...]     # every piece, or just the named ones

The Pages workflow splits that over several runners (#151):

    scripts/render_gallery.py --plan N               # which films need rendering, shared among <= N runners
    scripts/render_gallery.py --results FILE name ...  # one runner: render these, keep its numbers in FILE
    scripts/render_gallery.py --merge FILE ...       # timings.json and the summary from every runner's FILE

--plan asks scripts/build_gallery.sh (KEYS=1) which films are out of date and
gives them out longest first, each to the runner it would finish soonest on
(its films' CPU seconds over GALLERY_SHARD_CORES, default 4, or its longest
single-threaded film), using one runner per GALLERY_SHARD_MIN_SECONDS (default
300) of estimated time at most. It writes `count` and `matrix` to
GITHUB_OUTPUT. A film --merge finds in no runner's file was up to date.

Each film is still made by scripts/build_gallery.sh (one call per film, with
the same environment: NOGIF, PREVIEW, FORCE, GALLERY_ENGINE_ID), so a film's
cache key and its files are exactly what that script alone would make. This
script only decides which films run side by side, and measures them.

Why side by side: a film whose frames depend on earlier frames (a persistent or
stateful movie) renders on one thread (three while its contact sheet and its
`psanim check` run beside the video, #403, #417), so on its own it leaves the other
cores idle. A pure film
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
films rendered on one runner share its CPU and the contention, so a film is
flagged (in the summary, and as a warning) when its ratio exceeds the median
ratio of its kind on its runner (single-threaded or pure; of all the runner's
films when fewer than three of its kind were rendered there) by more than
GALLERY_REGRESSION (default 25) percent. A raw comparison would flag every film whenever the runner is slower:
hosted runners differ by half again in speed from one run to the next, and a
single-threaded film's CPU seconds grow by half when it shares the cores
(#151). With fewer than five films to compare on a runner, nothing on it is flagged, nor is a
film that took under ten CPU seconds. A slowdown of every film shows only in
the median, so the run is flagged as a whole when the median grew by more than
the limit and the films were last rendered on the same CPU.
"""
import datetime
import json
import math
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
        before = previous.get(name) or {}
        if "threads" in render:
            single = render["threads"] == 1
        elif "mode" in info:
            single = info["mode"] != "pure"
        elif before.get("threads"):
            single = before["threads"] == 1
        else:
            single = False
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


def gallery_names():
    return sorted(d for d in os.listdir(os.path.join(ROOT, "gallery"))
                  if os.path.isfile(os.path.join(ROOT, "gallery", d, f"{d}.ps")))


def github_output(**values):
    path = os.environ.get("GITHUB_OUTPUT")
    if path:
        with open(path, "a") as f:
            for k, v in values.items():
                f.write(f"{k}={v}\n")


def split(films, shards, cores, min_seconds):
    """Share the films out among at most `shards` runners, longest first, each to the
    runner it finishes soonest on. A runner's time is its films' CPU seconds over its
    cores, or its longest single-threaded film if that is longer. Few films use fewer
    runners: one per `min_seconds` of the total, since each costs minutes to set up."""
    total = sum(f["weight"] for f in films)
    n = max(1, min(shards, len(films), math.ceil(total / cores / min_seconds) if min_seconds > 0 else shards))
    bins = [{"films": [], "cpu": 0.0, "longest": 0.0} for _ in range(n)]

    def span(b, extra=None):
        cpu = b["cpu"] + (extra["weight"] if extra else 0)
        longest = max(b["longest"], extra["weight"] if extra and extra["single"] else 0)
        return max(cpu / cores, longest)

    for f in sorted(films, key=lambda f: -f["weight"]):
        b = min(bins, key=lambda b: (span(b, f), b["cpu"]))
        b["films"].append(f["name"])
        b["cpu"] += f["weight"]
        if f["single"]:
            b["longest"] = max(b["longest"], f["weight"])
    return [{"films": b["films"], "estimate": round(span(b))} for b in bins if b["films"]]


def plan_shards(shards):
    """`--plan N`: which films need rendering (scripts/build_gallery.sh with KEYS=1), and
    how they are shared out among at most N runners."""
    env = dict(os.environ, KEYS="1")
    out = subprocess.run(["bash", BUILD], cwd=ROOT, env=env, check=True, capture_output=True, text=True).stdout
    state = dict(line.split() for line in out.splitlines() if line.strip())
    names = gallery_names()
    stale = [n for n in names if state.get(n) != "fresh"]
    previous = (load(TIMINGS) or {}).get("films") or {}
    cores = int(os.environ.get("GALLERY_SHARD_CORES") or 4)
    min_seconds = float(os.environ.get("GALLERY_SHARD_MIN_SECONDS") or 300)
    films = []
    for f in plan(stale, previous, cores):
        before = previous.get(f["name"]) or {}
        render = load(os.path.join(OUT, f["name"], "render.json")) or {}
        if before.get("cpu_seconds"):
            weight = before["cpu_seconds"]
        elif render.get("total_seconds"):
            weight = render["total_seconds"] * (3 if f["single"] else 1.3 * (render.get("threads") or cores))
        else:
            weight = None
        films.append({"name": f["name"], "single": f["single"], "weight": weight})
    # A film never measured is guessed as long as the longest known one, so it is not left to the end.
    known = [f["weight"] for f in films if f["weight"]]
    for f in films:
        if not f["weight"]:
            f["weight"] = max(known) if known else 600.0
    bins = split(films, shards, cores, min_seconds)
    matrix = {"include": [{"shard": i + 1, "films": " ".join(b["films"]), "estimate": b["estimate"]}
                          for i, b in enumerate(bins)]}
    print(f"gallery plan: {len(stale)} of {len(names)} films to render on {len(bins)} runner(s)")
    for m in matrix["include"]:
        print(f"  shard {m['shard']}: about {m['estimate']} s: {m['films']}")
    github_output(count=len(bins), matrix=json.dumps(matrix, separators=(",", ":")))
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if path:
        lines = ["## Gallery plan", "", f"{len(stale)} of {len(names)} films to render on {len(bins)} runner(s), "
                 f"at most {shards}; estimates from the previous run's CPU seconds on {cores} cores.", ""]
        if bins:
            lines += ["| shard | estimate s | films |", "|--:|--:|---|"]
            lines += [f"| {m['shard']} | {m['estimate']} | {m['films']} |" for m in matrix["include"]]
        with open(path, "a") as f:
            f.write("\n".join(lines) + "\n")


def render(names, shard=None):
    """Render the named films side by side on this machine. Returns this machine's results."""
    cores = os.cpu_count() or 1
    pure_lanes = max(1, int(os.environ.get("GALLERY_PURE") or 1))
    single_lanes = max(1, int(os.environ.get("GALLERY_SINGLE") or max(1, cores - 1)))
    jobs = max(1, int(os.environ.get("GALLERY_JOBS") or 1 << 30))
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
    cpu = sum(r["cpu_seconds"] for r in results.values())
    print(f"gallery: {sum(r['result'] == 'rendered' for r in results.values())} rendered, "
          f"{sum(r['result'] == 'cached' for r in results.values())} up to date, {wall:.0f} s wall, {cpu:.0f} s CPU "
          f"({round(cpu / (wall * cores), 2) if wall > 0 else None} of {cores} cores)", flush=True)
    return {"shard": shard, "cores": cores, "cpu": model, "wall_seconds": round(wall, 1), "cpu_seconds": round(cpu, 1),
            "lanes": {"pure": pure_lanes, "single": single_lanes, "jobs": jobs if jobs < 1 << 30 else None},
            "films": results}


def merge(machines, names, limit):
    """timings.json and the step summary, from what each machine rendered. A film that no
    machine ran was up to date (the plan left it out)."""
    previous = (load(TIMINGS) or {}).get("films") or {}
    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    ran = {}
    for m in machines:
        for name, r in m["films"].items():
            ran[name] = (r, m)
    entries = {}
    for name in names:
        r, m = ran.get(name, ({"result": "cached"}, None))
        render = load(os.path.join(OUT, name, "render.json")) or {}
        before = previous.get(name) or {}
        e = {"result": r["result"], "frames": render.get("frames"), "threads": render.get("threads"),
             "render_seconds": render.get("total_seconds"), "fps": render.get("frames_per_second")}
        if r["result"] == "rendered":
            e.update(wall_seconds=r["wall_seconds"], cpu_seconds=r["cpu_seconds"], started_at=r["started_at"],
                     max_rss=r["max_rss"], cpu=m["cpu"], shard=m.get("shard"), measured=now,
                     previous_cpu_seconds=before.get("cpu_seconds"), previous_cpu=before.get("cpu"))
        else:
            # Up to date: the numbers of the run that last rendered it, if any did.
            e.update({k: before.get(k) for k in ("wall_seconds", "cpu_seconds", "started_at", "max_rss", "cpu",
                                                 "shard", "measured", "previous_cpu_seconds", "previous_cpu")})
        entries[name] = e
    # Each rendered film's CPU seconds against its previous render, then against the median of its kind.
    ratios = {n: e["cpu_seconds"] / e["previous_cpu_seconds"] for n, e in entries.items()
              if e["result"] == "rendered" and e.get("previous_cpu_seconds")}
    median = statistics.median(ratios.values()) if len(ratios) >= 5 else None
    # Each film is compared with the films that ran on its own runner: runners
    # draw different CPUs, so a run-wide median would flag every film of a slow one.
    kind_median = {}
    for shard in {entries[n].get("shard") for n in ratios}:
        here = {n: v for n, v in ratios.items() if entries[n].get("shard") == shard}
        runner = statistics.median(here.values()) if len(here) >= 5 else None
        for single in (True, False):
            kind = [v for n, v in here.items() if (entries[n]["threads"] == 1) == single]
            kind_median[shard, single] = statistics.median(kind) if runner and len(kind) >= 3 else runner
    for n, e in entries.items():
        if n in ratios:
            m = kind_median[e.get("shard"), e["threads"] == 1]
            e["ratio"] = round(ratios[n], 3)
            e["relative"] = round(ratios[n] / m, 3) if m else None
    # A film of a few CPU seconds is left out: its timing is mostly noise.
    flagged = [n for n in names if entries[n].get("relative") and entries[n]["relative"] > 1 + limit / 100
               and entries[n]["cpu_seconds"] >= 10]
    # The whole run slower: films rendered on the CPU they were last rendered on.
    same_cpu = [v for n, v in ratios.items() if entries[n].get("previous_cpu") == entries[n].get("cpu")]
    whole = statistics.median(same_cpu) if len(same_cpu) >= 5 else None
    run_slower = bool(whole and whole > 1 + limit / 100)
    # Films not in this run (a run of named films) keep their entries.
    for name, e in previous.items():
        if name not in entries and os.path.isfile(os.path.join(ROOT, "gallery", name, f"{name}.ps")):
            entries[name] = e
    rendered = [n for n in names if entries[n]["result"] == "rendered"]
    wall = max((m["wall_seconds"] for m in machines), default=0.0)
    cpu = sum(m["cpu_seconds"] for m in machines)
    shards = [{"shard": m.get("shard"), "films": len(m["films"]), "cores": m["cores"], "cpu": m["cpu"],
               "wall_seconds": m["wall_seconds"], "cpu_seconds": m["cpu_seconds"],
               "utilisation": round(m["cpu_seconds"] / (m["wall_seconds"] * m["cores"]), 2) if m["wall_seconds"] > 0 else None}
              for m in machines]
    models = sorted({m["cpu"] for m in machines})
    summary = {
        "generated": now, "cores": machines[0]["cores"] if len(machines) == 1 else None,
        "cpu": models[0] if len(models) == 1 else (", ".join(models) or None),
        "lanes": machines[0]["lanes"] if machines else None,
        "rendered": len(rendered), "cached": len(names) - len(rendered),
        # The longest machine's time: the machines run at once.
        "wall_seconds": round(wall, 1), "cpu_seconds": round(cpu, 1), "shards": shards,
        "median_ratio": round(median, 3) if median else None,
        "same_cpu_median_ratio": round(whole, 3) if whole else None, "run_slower": run_slower,
        "regression_percent": limit, "regressed": flagged, "run": names, "films": entries,
    }
    os.makedirs(OUT, exist_ok=True)
    with open(TIMINGS, "w") as f:
        json.dump(summary, f, indent=1)
        f.write("\n")
    for name in flagged:
        e = entries[name]
        print(f"::warning::{name}: {e['cpu_seconds']:.0f} s CPU, was {e['previous_cpu_seconds']:.0f} s; "
              f"{100 * (e['relative'] - 1):.0f}% slower than its runner's other films of its kind")
    if run_slower:
        print(f"::warning::every film is slower: median {whole:.2f} times its previous CPU seconds, on the same CPU")
    step_summary(summary)


def main():
    args = sys.argv[1:]
    limit = float(os.environ.get("GALLERY_REGRESSION") or 25)
    if args[:1] == ["--plan"]:
        plan_shards(int(args[1]))
    elif args[:1] == ["--results"]:
        # One runner of several: render its films, keep the numbers for --merge.
        out, shard, names = args[1], int(os.environ.get("GALLERY_SHARD") or 0) or None, args[2:]
        machine = render(names, shard)
        with open(out, "w") as f:
            json.dump(machine, f, indent=1)
            f.write("\n")
    elif args[:1] == ["--merge"]:
        merge([load(p) for p in args[1:]], gallery_names(), limit)
    else:
        names = args or gallery_names()
        merge([render(names)], names, limit)


def step_summary(s):
    path = os.environ.get("GITHUB_STEP_SUMMARY")
    if not path:
        return

    def num(v, fmt="{:.1f}"):
        return "" if v is None else fmt.format(v)

    lines = [
        "## Gallery render times", "",
        f"{s['rendered']} rendered, {s['cached']} up to date in {s['wall_seconds']:.0f} s "
        f"({s['wall_seconds'] / 60:.1f} min, the longest runner); {s['cpu_seconds']:.0f} s CPU in all.", "",
    ]
    if s["shards"]:
        lines += ["| runner | films | cores | CPU | wall s | CPU s | cores busy |", "|--:|--:|--:|---|--:|--:|--:|"]
        lines += [f"| {m['shard'] or 1} | {m['films']} | {m['cores']} | {m['cpu']} | {m['wall_seconds']:.0f} | "
                  f"{m['cpu_seconds']:.0f} | {num(m['utilisation'], '{:.2f}')} |" for m in s["shards"]]
        if s["lanes"]:
            lines += ["", f"Lanes on each runner: {s['lanes']['pure']} pure, {s['lanes']['single']} single-threaded"
                      + (f", {s['lanes']['jobs']} in all" if s["lanes"]["jobs"] else "") + "."]
        lines += [""]
    if s["run_slower"]:
        lines += [f"**The whole run is slower:** on the same CPU as before, the median film took "
                  f"{s['same_cpu_median_ratio']:.2f} times its previous CPU seconds.", ""]
    if s["median_ratio"]:
        lines += [f"CPU seconds against each film's previous render: median {s['median_ratio']:.2f} "
                  "(the runners and the contention). The last column is each film against the median "
                  "of its kind (single-threaded or pure) on its own runner.", ""]
    else:
        lines += ["Too few films with a previous render to compare (five needed): nothing is flagged.", ""]
    if s["regressed"]:
        lines += [f"**Slower by more than {s['regression_percent']:g}% than the other films on their runner:** "
                  + ", ".join(s["regressed"]), ""]
    lines += ["Film wall and CPU cover info, check, poster, sheet and video; cached films show the run that rendered them.", "",
              "| film | result | runner | frames | threads | video s | fps | started s | film wall s | film CPU s | vs median |",
              "|---|---|--:|--:|--:|--:|--:|--:|--:|--:|---|"]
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
        lines.append(f"| {name} | {e['result']} | {num(e.get('shard') if e['result'] == 'rendered' else None, '{}')} | {num(e['frames'], '{}')} | {num(e['threads'], '{}')} | "
                     f"{num(e['render_seconds'])} | {num(e['fps'])} | {num(e.get('started_at'))} | {num(e.get('wall_seconds'))} | "
                     f"{num(e.get('cpu_seconds'))} | {change} |")
    with open(path, "a") as f:
        f.write("\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
