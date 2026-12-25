#!/usr/bin/env python3
"""Does the Rust API still fit the version being released? (#406)

    python3 scripts/semver_check.py            # a dry run
    python3 scripts/semver_check.py --release  # a release: its version is final
    python3 scripts/semver_check.py --self-test

release.yml's `verify` runs it; docs/RELEASING.md, "The Rust API check", says
what it does and does not see. For every package of the workspace that is
published and has a library, `cargo semver-checks` compares the tree with
the last version on crates.io. The tool is always asked for every break
(`--release-type minor`), and the versions then say what a break means:

- within one compatible series (0.3.0 to 0.3.1, 1.2.0 to 1.3.0) it fails;
- a breaking bump by Cargo's rules (0.3.1 to 0.4.0, 1.3.0 to 2.0.0) may
  break: it passes, and the breaks are listed for CHANGELOG.md;
- in a dry run whose version is already out (main between two releases, the
  next number not chosen yet) they are listed and nothing fails.

X.Y.Z-rc.N is judged as X.Y.Z. A check that could not be made fails.
"""
import argparse
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FINAL = re.compile(r"(\d+)\.(\d+)\.(\d+)")
# cargo-semver-checks' exit status: 0 no break, 100 breaks found. Anything
# else (101: a build or the network failed) is no answer.
CLEAN, BREAKS = 0, 100


def final(version):
    """(X, Y, Z) of `X.Y.Z` or of a candidate `X.Y.Z-rc.N`."""
    m = FINAL.fullmatch(re.sub(r"-rc\.\d+$", "", version))
    if not m:
        sys.exit(f"semver check: version '{version}' is neither X.Y.Z nor X.Y.Z-rc.N")
    return tuple(map(int, m.groups()))


def dotted(v):
    return ".".join(map(str, v))


def baseline(target, published):
    """The version to compare `target` with, or None when there is none.
    `published` is [(version, yanked)]. The same version when it is out,
    else the highest one below it (a patch to an older series is compared
    with that series). One it must be compatible with comes first, and within
    that a yanked one last: 0.3.2 after a yanked 0.3.1 is compared with
    0.3.0, or a break that 0.3.1 was yanked for would pass; 0.4.1 after a
    yanked 0.4.0, the only one of its series, with 0.4.0."""
    finals = [(tuple(map(int, v.split("."))), y) for v, y in published if FINAL.fullmatch(v)]
    if any(v == target for v, _ in finals):
        return target
    below = [(v, y) for v, y in finals if v < target]
    best = max(below, key=lambda b: (not may_break(b[0], target), not b[1], b[0]), default=None)
    return best and best[0]


def may_break(old, new):
    """Cargo's rule: the leftmost number that is not zero changed."""
    def series(v):
        n = next((i for i, part in enumerate(v) if part), 2)
        return v[: n + 1]
    return series(old) != series(new)


def judge(old, new, status, release):
    """(passes, what to say) for the tool's exit status."""
    if status == CLEAN:
        return True, "no breaks found"
    if status != BREAKS:
        return False, f"the check could not be made (cargo semver-checks exited {status}); this says nothing about the API"
    if old == new and not release:
        return True, (f"the API has breaks since {dotted(old)}, listed here. {dotted(new)} is already out, so nothing "
                      "fails yet: the next release has to be a breaking one, or they have to go")
    if old == new:
        return False, f"{dotted(new)} is already on crates.io, and this tree's API breaks it: it needs a new version"
    if may_break(old, new):
        return True, f"the API has breaks, which {dotted(old)} to {dotted(new)} allows: CHANGELOG.md must name them"
    return False, (f"the API has breaks, and {dotted(old)} to {dotted(new)} is a compatible release: undo them, "
                   "or release a breaking version")


def fetch(url, what):
    """The bytes at `url`, or None on a definite 404."""
    request = urllib.request.Request(url, headers={"User-Agent": "release-semver-check"})
    try:
        with urllib.request.urlopen(request, timeout=60) as answer:
            return answer.read()
    except urllib.error.HTTPError as e:
        if e.code == 404:
            return None
        sys.exit(f"::error::could not get {what} from crates.io (HTTP {e.code})")
    except OSError as e:
        sys.exit(f"::error::could not get {what} from crates.io ({e})")


def published(name):
    """{version: its line} from crates.io's sparse index; empty when the
    crate was never published."""
    n = name.lower()
    at = {1: "1", 2: "2", 3: f"3/{n[0]}"}.get(len(n), f"{n[:2]}/{n[2:4]}")
    index = fetch(f"https://index.crates.io/{at}/{n}", f"the index of {name}") or b""
    return {v["vers"]: v for v in map(json.loads, filter(None, index.decode().splitlines()))}


def unpack(name, version, checksum, into):
    """The published crate's source, in a folder of `into`. Fetched here
    because the tool cannot take a yanked version from crates.io itself."""
    crate = fetch(f"https://static.crates.io/crates/{name}/{name}-{version}.crate", f"{name} {version}")
    if crate is None or hashlib.sha256(crate).hexdigest() != checksum:
        sys.exit(f"::error::{name} {version} from crates.io is missing or is not the file its index names")
    with tarfile.open(fileobj=io.BytesIO(crate), mode="r:gz") as tar:
        tar.extractall(into, filter="data")
    return Path(into) / f"{name}-{version}"


def say(text):
    """To the log and, on a runner, to the run's summary."""
    print(text, flush=True)
    if os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as f:
            f.write(f"{text}\n\n")


def check(release):
    metadata = subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1"],
                              cwd=ROOT, stdout=subprocess.PIPE, check=True)
    # `publish = false` is an empty list here; no `publish` line is null.
    packages = [p for p in json.loads(metadata.stdout)["packages"] if p["publish"] != []]
    if not packages:
        sys.exit("::error::semver check: the workspace has no published package")
    failed = False
    for p in packages:
        name, new = p["name"], final(p["version"])
        if not any({"lib", "rlib", "proc-macro"} & set(t["kind"]) for t in p["targets"]):
            say(f"Rust API of {name}: none, it has no library")
            continue
        index = published(name)
        old = baseline(new, [(v, line["yanked"]) for v, line in index.items()])
        if old is None:
            say(f"Rust API of {name} {p['version']}: nothing on crates.io to compare it with")
            continue
        with tempfile.TemporaryDirectory() as folder:
            source = unpack(name, dotted(old), index[dotted(old)]["cksum"], folder)
            run = subprocess.run(["cargo", "semver-checks", "--package", name, "--baseline-root", str(source),
                                  "--release-type", "minor", "--color", "never"],
                                 cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        print(run.stdout, flush=True)
        passes, what = judge(old, new, run.returncode, release)
        if not passes:
            print(f"::error::Rust API of {name}: {what}")
        say(f"Rust API of {name} {p['version']} against {dotted(old)} on crates.io: {what}")
        if run.returncode != CLEAN and os.environ.get("GITHUB_STEP_SUMMARY"):
            with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as f:
                f.write(f"````text\n{run.stdout}\n````\n\n")
        failed |= not passes
    return 1 if failed else 0


def self_test():
    out = [("0.2.0", False), ("0.3.0", False), ("0.3.1", True), ("0.4.0-rc.1", False)]
    for version, versions, want in [
        ("0.3.1", out[:2], (0, 3, 0)),      # a patch
        ("0.3.2", out, (0, 3, 0)),          # past a yanked patch
        ("0.4.0", out, (0, 3, 0)),          # a minor; a candidate is no baseline
        ("0.4.0-rc.2", out, (0, 3, 0)),     # judged as 0.4.0
        ("0.2.1", out, (0, 2, 0)),          # a patch to an older series
        ("0.3.0", out, (0, 3, 0)),          # already out
        ("0.10.0", [("0.9.0", False), ("0.2.0", False)], (0, 9, 0)),
        ("0.3.2", out[2:3], (0, 3, 1)),     # only a yanked one
        ("0.3.2", [out[0], out[2]], (0, 3, 1)),  # its own series, yanked, before another
        ("0.4.0", out[:1] + out[2:3], (0, 2, 0)),  # in no series yet: not the yanked one
        ("0.1.0", out, None),               # nothing below it
        ("0.1.0", [], None),                # never published
    ]:
        got = baseline(final(version), versions)
        assert got == want, f"baseline of {version}: {got}, not {want}"
    for old, new, want in [
        ("0.3.0", "0.3.1", False), ("0.3.1", "0.4.0", True), ("0.3.0", "0.4.0-rc.1", True),
        ("0.3.0", "0.3.1-rc.1", False), ("0.0.1", "0.0.2", True), ("0.9.0", "1.0.0", True),
        ("1.2.0", "1.3.0", False), ("1.2.0", "1.2.1", False), ("1.3.0", "2.0.0", True), ("0.3.0", "0.3.0", False),
    ]:
        assert may_break(final(old), final(new)) == want, f"{old} to {new}"
    for old, new, status, release, want in [
        ("0.3.0", "0.3.1", 0, True, True), ("0.3.0", "0.3.1", 100, True, False), ("0.3.0", "0.3.1", 100, False, False),
        ("0.3.0", "0.4.0", 100, True, True), ("0.3.0", "0.3.0", 100, False, True), ("0.3.0", "0.3.0", 100, True, False),
        ("0.3.0", "0.4.0", 101, True, False), ("0.3.0", "0.3.0", 101, False, False), ("0.3.0", "0.4.0", 2, False, False),
        ("0.3.0", "0.4.0", -9, False, False),
    ]:
        got = judge(final(old), final(new), status, release)[0]
        assert got == want, f"{old} to {new}, exit {status}, release {release}: {got}"
    print("semver check: self-test passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--release", action="store_true", help="the version is the one being released")
    parser.add_argument("--self-test", action="store_true", help="check the version rules, offline")
    args = parser.parse_args()
    sys.exit(self_test() if args.self_test else check(args.release))
