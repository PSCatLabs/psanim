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

ci.yml and release.yml read it here too (#454): ci.yml's `test` job and
its `changes` job, whose output the other jobs install (so neither the
macOS nor the Windows runner needs Python for it), and release.yml's
`verify`, whose output the later jobs install. `--check` (run by ci.yml's
`test` job and by release.yml's `verify`) fails when a workflow installs a
toolchain any other way: a number of its own, a channel, or a variable not
read from here.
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

    def code(path):
        """The workflow without its comment lines, which may name any version."""
        text = (root / path).read_text()
        return "\n".join(l for l in text.split("\n") if not l.lstrip().startswith("#"))

    def installs(text):
        return re.findall(r"rustup (?:toolchain install|default)\s+(\S+)", text)

    def assigned(text, name):
        """Every value `name` is given: as a YAML env key or in shell."""
        return [m.strip() for m in re.findall(rf"^\s*{name}:\s*(.+)$", text, re.M)] + \
            [v[1:-1] if len(v) > 1 and v[0] == v[-1] and v[0] in "'\"" else v
             for v in re.findall(rf"\b{name}=(\"[^\"]*\"|'[^']*'|\$\([^)]*\)|[^\s\"']+)", text)]

    def jobs(text):
        """{job name: its text}, from the two-space keys under `jobs:`."""
        body = text.split("\njobs:\n", 1)[-1]
        parts = re.split(r"^  ([A-Za-z0-9_-]+):\s*$", body, flags=re.M)
        return dict(zip(parts[1::2], parts[2::2]))

    # ci.yml: every job installs "$TOOLCHAIN" (`${TOOLCHAIN:?...}` counts),
    # which `test` reads with scripts/toolchain.py and the other jobs take
    # from the `changes` job's `toolchain` output, which reads it the same
    # way. The one exception is the msrv job, which installs "$msrv" (the
    # workspace's rust-version) and selects it through RUSTUP_TOOLCHAIN.
    ci = ".github/workflows/ci.yml"
    text = code(ci)
    found = installs(text)
    ours = [v for v in found if re.fullmatch(r'"\$(?:TOOLCHAIN|\{TOOLCHAIN:\?[^}]*)\}?"?', v)]
    if len(ours) < 4:
        bad.append(f"{ci}: expected `rustup toolchain install` and `rustup default` of \"$TOOLCHAIN\" in several jobs, found {found}")
    bad += [f"{ci}: installs {v}, not \"$TOOLCHAIN\" (SDLC.md's toolchain, {want})"
            for v in found if v not in ours and v != '"$msrv"']
    if found.count('"$msrv"') != 1:
        bad.append(f"{ci}: expected the msrv job's one `rustup toolchain install \"$msrv\"`, found {found}")
    allowed = {"$(python3 scripts/toolchain.py)", "${{ needs.changes.outputs.toolchain }}"}
    values = assigned(text, "TOOLCHAIN")
    if not values:
        bad.append(f"{ci}: TOOLCHAIN is never set")
    bad += [f"{ci}: TOOLCHAIN is set to {v}, not read from SDLC.md" for v in values if v not in allowed]
    if text.count('echo "toolchain=$(python3 scripts/toolchain.py)" >> "$GITHUB_OUTPUT"') != 1 or \
            text.count("toolchain: ${{ steps.toolchain.outputs.toolchain }}") != 1:
        bad.append(f"{ci}: the changes job must output `toolchain` read by scripts/toolchain.py")
    # Each job that installs it sets it: `test` by reading the pin, the
    # others from the `changes` job's output.
    for name, job in jobs(text).items():
        if any(v in ours for v in installs(job)) and not (
                "TOOLCHAIN=$(python3 scripts/toolchain.py)" in job
                or "TOOLCHAIN: ${{ needs.changes.outputs.toolchain }}" in job):
            bad.append(f"{ci}: job {name} installs \"$TOOLCHAIN\" but never sets it from the pin")

    # release.yml: RELEASE_TOOLCHAIN, set by verify from scripts/toolchain.py
    # and passed to the later jobs as verify's `toolchain` output; installed
    # by name everywhere.
    rel = ".github/workflows/release.yml"
    text = code(rel)
    allowed = {"$pin", "${{ needs.verify.outputs.toolchain }}"}
    values = assigned(text, "RELEASE_TOOLCHAIN")
    bad += [f"{rel}: RELEASE_TOOLCHAIN is set to {v}, not read from SDLC.md" for v in values if v not in allowed]
    if text.count("pin=$(python3 scripts/toolchain.py)") != 1 or len(re.findall(r"^\s*pin=", text, re.M)) != 1 or \
            text.count("toolchain: ${{ steps.toolchain.outputs.toolchain }}") != 1:
        bad.append(f"{rel}: verify must read the pin (`pin=$(python3 scripts/toolchain.py)`) and output it as `toolchain`")
    if text.count('echo "toolchain=$pin" >> "$GITHUB_OUTPUT"') != 1 or \
            text.count('echo "RELEASE_TOOLCHAIN=$pin" >> "$GITHUB_ENV"') != 1:
        bad.append(f"{rel}: verify must write the pin to its `toolchain` output and to RELEASE_TOOLCHAIN in $GITHUB_ENV")
    for name, job in jobs(text).items():
        if installs(job) and name != "verify" and \
                "RELEASE_TOOLCHAIN: ${{ needs.verify.outputs.toolchain }}" not in job:
            bad.append(f"{rel}: job {name} installs $RELEASE_TOOLCHAIN but does not take it from verify's output")
    found = installs(text)
    if not found:
        bad.append(f"{rel}: installs no toolchain")
    bad += [f"{rel}: installs {v}, not $RELEASE_TOOLCHAIN" for v in found if v.strip('"') != "$RELEASE_TOOLCHAIN"]

    # pages.yml: reads the pin, never a channel or a number of its own. The
    # plan and the tools job each take it from scripts/toolchain.py; the
    # shards install the number the plan reports.
    pages = ".github/workflows/pages.yml"
    text = code(pages)
    if text.count("pin=$(python3 scripts/toolchain.py)") != 2 or len(re.findall(r"^\s*pin=", text, re.M)) != 2:
        bad.append(f"{pages}: the plan and tools jobs must each have exactly `pin=$(python3 scripts/toolchain.py)` and no other `pin=`")
    if len(re.findall(r"RUST: \$\{\{ needs\.plan\.outputs\.rust \}\}", text)) != 1 or len(re.findall(r"^\s*RUST:", text, re.M)) != 1:
        bad.append(f"{pages}: the shards must install the plan's output (`RUST: ${{{{ needs.plan.outputs.rust }}}}`)")
    if sorted(installs(text)) != sorted(['"$pin"'] * 4 + ['"$RUST"'] * 2):
        bad.append(f"{pages}: expected the pin (plan, tools) and the plan's version (shards) installed, found {installs(text)}")
    if bad:
        print("\n".join(bad), file=sys.stderr)
        sys.exit(f"toolchain: a workflow does not install SDLC.md's toolchain ({want}); docs/DEVELOPMENT.md, \"Moving the toolchain\"")
    print(f"toolchain {want}: ci.yml, release.yml and pages.yml all read it from SDLC.md")


if __name__ == "__main__":
    args = sys.argv[1:]
    if args == ["--check"]:
        check()
    elif not args:
        print(pin())
    else:
        sys.exit("usage: toolchain.py [--check]")
