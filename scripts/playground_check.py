#!/usr/bin/env python3
"""Check the playground's library examples (#457), the ones scripts/build_site.py
takes from the library chapters (LIBRARY_EXAMPLES). Only the Pages build runs
build_site.py, so a chapter whose heading moved, or whose movie stopped
running, would otherwise be found when the site is published.

    scripts/playground_check.py                   # each example: found, unique, and runs natively
    scripts/playground_check.py --site DIR        # build only the playground page (and what it loads) into DIR

The first is the `test` job's step in CI (it needs target/release/psanim,
which `cargo test --release` builds). The second is the `wasm-smoke` job's:
scripts/browser_smoke.mjs --playground DIR opens the page in headless
Chromium and loads each example there, in the wasm engine, from a Worker.
DIR also gets library-examples.json, the titles the browser run loads, so
the list comes from LIBRARY_EXAMPLES and is kept nowhere else.

Standard library only. Exit 1 if an example fails, 2 for a missing binary.
"""
import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build_site as site  # noqa: E402  (importing it builds nothing)


def examples():
    """[(title, source)] for LIBRARY_EXAMPLES, or SystemExit when a chapter or heading is gone."""
    titles = [t for t, *_ in site.LIBRARY_EXAMPLES]
    dupes = sorted({t for t in titles if titles.count(t) > 1})
    if dupes:
        sys.exit(f"playground: a library example title is used twice: {dupes}")
    found = []
    for title, path, heading, n in site.LIBRARY_EXAMPLES:
        movie = site.chapter_movie(path, heading, n)
        if not movie.startswith("%!PS"):
            sys.exit(f"playground: {path} under {heading!r}: movie {n} does not start with %!PS")
        found.append((title, movie))
    return found


def other_titles():
    """The titles the playground already has: Hello, patterns.md's headings, the two parts."""
    patterns = (site.ROOT / "skills/psanim/references/patterns.md").read_text()
    return {"Hello", "Pointer (move over the canvas)", "Printing (what it prints shows below)",
            *re.findall(r"^## ([^\n]+)\n(?:(?!^## ).)*?```postscript\n", patterns, re.S | re.M)}


def check_native(found):
    if not site.PSANIM.exists():
        print(f"playground: {site.PSANIM} is not built (cargo build --release)", file=sys.stderr)
        return 2
    clash = sorted({t for t, _ in found} & other_titles())
    failed = []
    for t in clash:
        print(f"  FAIL {t}: the title is also another playground example's, which it would replace")
        failed.append(t)
    with tempfile.TemporaryDirectory() as tmp:
        for i, (title, movie) in enumerate(found):
            src = Path(tmp) / f"example{i}.ps"
            src.write_text(movie)
            done = subprocess.run([str(site.PSANIM), "check", str(src)], capture_output=True, text=True, timeout=120)
            text = done.stdout + done.stderr
            # `check` exits 1 for an error. A blank movie is only a warning there, and fatal here;
            # the others ("nothing moves": typing is a readout) are fine for a chapter's movie.
            problem = (done.stderr.strip().splitlines() or ["check failed"])[0] if done.returncode != 0 else \
                "every sampled frame is blank" if "every sampled frame is blank" in text else None
            print(f"  {'FAIL' if problem else 'ok  '} {title}" + (f": {problem}" if problem else ""))
            if problem:
                failed.append(title)
    if failed:
        print(f"playground: {len(failed)} of {len(found)} library examples failed", file=sys.stderr)
        return 1
    print(f"playground: {len(found)} library examples run")
    return 0


def build_page(dest, found):
    """Only the playground page and what it loads, into dest: not the site (no gallery, no
    analytics beacon), which is the Pages build's."""
    dest = Path(dest)
    dest.mkdir(parents=True, exist_ok=True)
    if not (site.ROOT / "web/psanim.wasm").exists():
        sys.exit("playground: web/psanim.wasm is not built (scripts/build_wasm.sh)")
    site.SITE = dest
    site.copy_assets()
    site.build_playground()
    (dest / "library-examples.json").write_text(json.dumps([t for t, _ in found]))
    page = (dest / "playground.html").read_text()
    for title, movie in found:
        if json.dumps(movie)[1:-1] not in page:
            sys.exit(f"playground: {title!r} is not in the playground page as written")
    print(f"playground: page for {len(found)} library examples in {dest}")


def main():
    args = sys.argv[1:]
    found = examples()
    if args[:1] == ["--site"] and len(args) == 2:
        return build_page(args[1], found) or 0
    if args:
        sys.exit(__doc__)
    return check_native(found)


if __name__ == "__main__":
    sys.exit(main())
