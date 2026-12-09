#!/usr/bin/env python3
"""The Rust toolchain psanim is built with: `toolchain` in the frontmatter of
SDLC.md, the one place it is written down (#453).

    python3 scripts/toolchain.py          # print it, for example 1.100.1
    python3 scripts/toolchain.py --check  # fail unless every workflow agrees

The Pages workflow installs what this prints, in the plan job and in the
tools job, and each shard installs the plan's number; so a new stable Rust
does not change the engine id (scripts/engine_id.py hashes `rustc -V`) and
does not render every film again. Moving the pin does: docs/DEVELOPMENT.md,
"Moving the toolchain".

ci.yml and release.yml still spell the number out (release.yml once, in
its workflow-level `env`; ci.yml in each of its jobs, on three operating
systems), so `--check` (run by the
`test` job in ci.yml) fails the build when any of them differs, and when a
workflow stops installing a toolchain in the shape the check reads.
"""
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERSION = re.compile(r"\d+\.\d+\.\d+")


def pin(root=ROOT):
    """`toolchain` from SDLC.md's frontmatter."""
    lines = (root / "SDLC.md").read_text().split("\n")
    if not lines or lines[0] != "---":
        sys.exit("toolchain: SDLC.md does not start with its frontmatter")
    for line in lines[1:]:
        if line == "---":
            break
        m = re.fullmatch(r'toolchain:\s*"?([^"\s#]*)"?\s*(?:#.*)?', line)
        if m:
            if not VERSION.fullmatch(m.group(1)):
                sys.exit(f"toolchain: SDLC.md's `toolchain` is {m.group(1)!r}, not a release like 1.100.1")
            return m.group(1)
    sys.exit("toolchain: SDLC.md's frontmatter has no `toolchain`")


def check(root=ROOT):
    want = pin(root)
    bad = []

    def literals(path, pattern):
        text = (root / path).read_text()
        # Comment lines may name any version.
        text = "\n".join(l for l in text.split("\n") if not l.lstrip().startswith("#"))
        return re.findall(pattern, text)

    # ci.yml: `rustup toolchain install X` and `rustup default X`, X a
    # literal version. The one exception is the msrv job, which installs
    # "$msrv" (the workspace's rust-version) and selects it through
    # RUSTUP_TOOLCHAIN; any other variable, or `stable`, is wrong.
    ci = ".github/workflows/ci.yml"
    install = literals(ci, r"rustup toolchain install\s+(\S+)")
    default = literals(ci, r"rustup default\s+(\S+)")
    if len([v for v in install if v == want]) < 2:
        bad.append(f"{ci}: expected `rustup toolchain install {want}` in several jobs, found {install}")
    bad += [f"{ci}: `rustup toolchain install {v}`, but SDLC.md's toolchain is {want}"
            for v in install if v != want and v != '"$msrv"']
    bad += [f"{ci}: `rustup default {v}`, but SDLC.md's toolchain is {want}" for v in default if v != want]
    if install.count('"$msrv"') != 1:
        bad.append(f"{ci}: expected the msrv job's one `rustup toolchain install \"$msrv\"`, found {install}")
    # release.yml: RELEASE_TOOLCHAIN, installed by name everywhere else.
    rel = ".github/workflows/release.yml"
    found = literals(rel, r'RELEASE_TOOLCHAIN:\s*"?([^"\s]+)"?')
    if len(found) != 1:
        bad.append(f"{rel}: expected one RELEASE_TOOLCHAIN, found {found}")
    bad += [f"{rel}: RELEASE_TOOLCHAIN is {v}, but SDLC.md's toolchain is {want}" for v in found if v != want]
    for v in literals(rel, r"rustup (?:toolchain install|default)\s+(\S+)"):
        if v.strip('"') != "$RELEASE_TOOLCHAIN":
            bad.append(f"{rel}: installs {v}, not $RELEASE_TOOLCHAIN")
    # pages.yml: reads the pin, never a channel or a number of its own. The
    # plan and the tools job each take it from scripts/toolchain.py; the
    # shards install the number the plan reports.
    pages = ".github/workflows/pages.yml"
    text = "\n".join(l for l in (root / pages).read_text().split("\n") if not l.lstrip().startswith("#"))
    if text.count("pin=$(python3 scripts/toolchain.py)") != 2 or len(re.findall(r"^\s*pin=", text, re.M)) != 2:
        bad.append(f"{pages}: the plan and tools jobs must each have exactly `pin=$(python3 scripts/toolchain.py)` and no other `pin=`")
    if len(re.findall(r"RUST: \$\{\{ needs\.plan\.outputs\.rust \}\}", text)) != 1 or len(re.findall(r"^\s*RUST:", text, re.M)) != 1:
        bad.append(f"{pages}: the shards must install the plan's output (`RUST: ${{{{ needs.plan.outputs.rust }}}}`)")
    installs = re.findall(r"rustup (?:toolchain install|default)\s+(\S+)", text)
    if sorted(installs) != sorted(['"$pin"'] * 4 + ['"$RUST"'] * 2):
        bad.append(f"{pages}: expected the pin (plan, tools) and the plan's version (shards) installed, found {installs}")
    if bad:
        print("\n".join(bad), file=sys.stderr)
        sys.exit(f"toolchain: the workflows disagree with SDLC.md's toolchain ({want}); docs/DEVELOPMENT.md, \"Moving the toolchain\"")
    print(f"toolchain {want}: ci.yml, release.yml and pages.yml agree with SDLC.md")


if __name__ == "__main__":
    args = sys.argv[1:]
    if args == ["--check"]:
        check()
    elif not args:
        print(pin())
    else:
        sys.exit("usage: toolchain.py [--check]")
