#!/usr/bin/env python3
"""Does the Rust API still fit the version being released? (#406, #773)

    python3 scripts/semver_check.py            # a dry run
    python3 scripts/semver_check.py --release  # a release: its version is final
    python3 scripts/semver_check.py --self-test

release.yml's `verify` runs it; docs/RELEASING.md, "The Rust API check", says
what it does and does not see. For every package of the workspace that is
published and has a library, the tree is compared with the last version on
crates.io, in three ways:

- `cargo semver-checks`, always asked for every break (`--release-type
  minor`);
- the two APIs as `cargo public-api` lists them, item by item with their
  types: an item that is gone, or whose line changed, may be a break. The
  rustdoc JSON it reads is made here, with the toolchain in use;
- the requirements on the crates whose types the API uses (PSCat): moving to
  an incompatible version of one is a break for whoever passes those types.

The versions then say what a break means:

- within one compatible series (0.3.0 to 0.3.1, 1.2.0 to 1.3.0) it fails;
- a breaking bump by Cargo's rules (0.3.1 to 0.4.0, 1.3.0 to 2.0.0) may
  break an item that was `#[deprecated]` in the version compared with, or a
  break that docs/rust-api-breaks.toml records, with its reason; any other
  fails;
- in a dry run whose version is already out (main between two releases, the
  next number not chosen yet) they are listed and nothing fails.

X.Y.Z-rc.N is judged as X.Y.Z. A check that could not be made fails.
"""
import argparse
import collections
import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RECORD = "docs/rust-api-breaks.toml"
FINAL = re.compile(r"(\d+)\.(\d+)\.(\d+)")
# cargo-semver-checks' exit status: 0 no break, 100 breaks found. Anything
# else (101: a build or the network failed) is no answer.
CLEAN, BREAKS = 0, 100
# The version of rustdoc's JSON the pinned cargo-public-api was made for. It
# does not check: another one it can parse would be listed as if it were this.
FORMAT = 61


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


class NoAnswer(Exception):
    """A tool or a build failed: that says nothing about the API."""

    # The breaks found before that, for `judge`.
    breaks = ()


def path_of(line):
    """What a line of the listing is about: the path of its item, or for an
    `impl` the whole line. `pub fn a::B::c(&self) -> u8` is `a::B::c`."""
    if line.startswith("impl"):
        return line
    m = re.search(r"(?:\w+(?:<[^()]*?>)?::)+\w+", line)
    return m.group(0) if m else line


def changes(old, new, deprecated=()):
    """{item: (what happened to it, whether it was deprecated)} for each item
    of the listing `old` that `new` has no more, or has otherwise. A function
    that only became `const` is no break. How often a line is listed says
    nothing: a type that a `pub use` also gives another path has its methods
    twice, both by one path, and itself once by each."""
    old, new = dict.fromkeys(old), dict.fromkeys(new)
    now = collections.defaultdict(list)
    for line in new:
        if line not in old:
            now[path_of(line)].append(line)
    found = {}
    for line in old:
        if line in new or line.startswith("pub fn ") and line.replace("pub fn ", "pub const fn ", 1) in new:
            continue
        item = path_of(line)
        after = " and ".join(now.get(item, []))
        what = f"was `{line}`, is `{after}`" if after else f"gone: `{line}`"
        before, was = found.get(item, ("", True))
        found[item] = (f"{before}; {what}" if before else what, was and line in deprecated)
    return found


def findings(output):
    """What cargo semver-checks printed as breaks: `lint: item`, without
    where in which file."""
    found, lint, listing = [], None, False
    for line in output.splitlines():
        if m := re.match(r"--- (\w+) (\w+):", line):
            # A `--- warning` is no break, and has a list of its own.
            lint, listing = m.group(2) if m.group(1) == "failure" else None, False
        elif lint and line.startswith("Failed in:"):
            listing = True
        elif listing and line.startswith("  "):
            what = re.sub(r"(?:, previously)?(?: in file| in| at) /.*$", "", line.strip())
            found.append(f"{lint}: {what}")
        else:
            listing = False
    return list(dict.fromkeys(found))


def plain(text):
    """Without generic arguments: `a::Frame<'_>::b` is `a::Frame::b`."""
    while (shorter := re.sub(r"<[^<>]*>", "", text)) != text:
        text = shorter
    return text


def names(finding):
    """The names of the item a finding of cargo semver-checks is about, outer
    ones first. It writes `a::S::m`, `S.field`, `E:Variant`, and `field f of
    struct S`."""
    text = plain(finding.split(": ", 1)[1])
    if m := re.search(r"(?:field|method) (\w+) of \w+ ([\w:]+)", text):
        return [*m.group(2).strip(":").split("::"), m.group(1)]
    m = re.search(r"\w+(?:(?:::?|\.)\w+)+", text)
    return re.split(r"[:.]+", m.group(0)) if m else []


def same_item(finding, items):
    """Whether a finding is about one of `items`, which the listing found
    too. The last two names must be the same, and the longer path must have
    the names of the shorter: each may go by the path of a `pub use`."""
    def within(short, long):
        rest = iter(long)
        return all(n in rest for n in short)
    theirs = names(finding)
    ours = [plain(i).split("::") for i in items if not i.startswith("impl")]
    return len(theirs) > 1 and any(o[-2:] == theirs[-2:] and (within(o, theirs) or within(theirs, o)) for o in ours)


def deprecated_lines(old, lasting):
    """The lines of `old` whose item is not in `lasting`, the listing without
    the deprecated items. By item, not by line: a signature that names a
    deprecated type is printed otherwise there, and is not deprecated. An
    `impl` goes with the type it is for."""
    def head(line):
        return line[:line.index(path_of(line)) + len(path_of(line))]
    kept = {head(line) for line in lasting if not line.startswith("impl")}
    gone = {line for line in old if not line.startswith("impl") and head(line) not in kept}
    types = {plain(path_of(line)) for line in gone}

    def of(line):
        return plain(line.removeprefix("impl").split(" where ")[0]).split(" for ")[-1].strip()
    return gone | {line for line in old if line.startswith("impl") and of(line) in types}


def merged(listed, found):
    """The breaks of the listing and of cargo semver-checks as one list for
    `judge`, one that both found once."""
    both = {item for item in listed for f in found if same_item(f, [item])}
    return [(item, what, deprecated, item in both) for item, (what, deprecated) in listed.items()] + \
        [(f, "found by cargo semver-checks", False, True) for f in found if not same_item(f, listed)]


def moved(name, old, new):
    """The break in moving the requirement on a crate the API's types come
    from, as `judge` takes it, or None. A requirement that is not one plain
    version is compared as it is written, and that is not sure."""
    def version(req):
        m = re.fullmatch(r"[\^~=]?\s*(\d+)(?:\.(\d+))?(?:\.(\d+))?", req)
        return m and tuple(int(n or 0) for n in m.groups())
    a, b = version(old), version(new)
    if (may_break(a, b) if a and b else old != new):
        return f"dependency {name}", f"its types are in the API, and it moves from {old} to {new}", False, bool(a and b)
    return None


def record(text):
    """The breaks docs/rust-api-breaks.toml records: {(release, item): entry}."""
    entries = {}
    try:
        table = tomllib.loads(text)
        extra = set(table) - {"break"}
        for e in table.get("break", []):
            need, may = {"release", "item", "why"}, {"compatible"}
            if not need <= set(e) <= need | may or not all(isinstance(e[k], str) and e[k].strip() for k in need) \
                    or not isinstance(e.get("compatible", False), bool):
                raise ValueError(f"an entry needs release, item and why, and may say compatible = true: {e}")
            if not FINAL.fullmatch(e["release"]):
                raise ValueError(f"release is X.Y.Z, not {e['release']}")
            entries[e["release"], e["item"]] = e
        if extra:
            raise ValueError(f"only [[break]] entries, not {sorted(extra)}")
    except (tomllib.TOMLDecodeError, ValueError) as error:
        sys.exit(f"::error::{RECORD}: {error}")
    return entries


def counts(entry_release, old, new, release):
    """Whether an entry is for the release being judged. Between two
    releases that is the next one, whichever it is."""
    if old == new and not release:
        return final(entry_release) > old
    return final(entry_release) == new


def unmatched(old, new, breaks, recorded, release):
    """The items recorded for this release that are no break in it: undone
    since, or mistyped. A version compared with itself has none."""
    if old == new and release:
        return []
    items = {b[0] for b in breaks}
    return [i for r, i in recorded if counts(r, old, new, release) and i not in items]


def judge(old, new, breaks, recorded, release):
    """(passes, lines to say). `breaks` is [(item, what, deprecated, sure)];
    `sure` for one that cannot be recorded as compatible: cargo semver-checks
    found it, or it is an incompatible version of a dependency."""
    if not breaks:
        return True, ["no breaks found"]
    allowed = may_break(old, new)
    next_one = old == new and not release
    lines, open_ones = [], []
    for item, what, deprecated, sure in breaks:
        entry = next((e for (r, i), e in recorded.items() if i == item and counts(r, old, new, release)), None)
        if entry and entry.get("compatible") and not sure:
            said = f"recorded as no break: {entry['why']}"
        elif entry and (allowed or next_one) and not entry.get("compatible"):
            said = f"recorded for {entry['release']}: {entry['why']}"
        elif deprecated and (allowed or next_one):
            said = f"was deprecated in {dotted(old)}"
        else:
            said = "NOT RECORDED" if allowed or next_one else "A BREAK"
            open_ones.append(item)
        lines.append(f"- `{item}`: {what} ({said})")
    entry = "\n```toml\n" + "\n".join(f'[[break]]\nrelease = "{"X.Y.Z" if next_one else dotted(new)}"\n'
                      f"item = {json.dumps(i, ensure_ascii=False)}\nwhy = \"\"\n" for i in open_ones) + "```"
    if not open_ones:
        return True, ["every break is recorded or was deprecated: CHANGELOG.md must name them", *lines]
    if next_one:
        return True, [f"breaks since {dotted(old)} that nothing allows yet: {len(open_ones)}. {dotted(new)} is already "
                      f"out, so nothing fails now. The next minor needs each in {RECORD}; a patch cannot have them",
                      *lines, entry]
    if allowed:
        return False, [f"breaks that nobody deprecated in {dotted(old)} or recorded: {len(open_ones)}. Undo them, or "
                       f"add each to {RECORD} with its reason, and to CHANGELOG.md", *lines, entry]
    if old == new:
        return False, [f"{dotted(new)} is already on crates.io, and this tree's API breaks it: it needs a new version", *lines]
    return False, [f"{dotted(old)} to {dotted(new)} is a compatible release: undo these, or release a breaking "
                   f"version. One that the listing shows and that breaks no caller goes in {RECORD} with "
                   "`compatible = true`", *lines]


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


def tool(command, what, **options):
    run = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, **options)
    if run.returncode != 0:
        print(run.stderr, flush=True)
        raise NoAnswer(f"{what} failed (exit {run.returncode})")
    return run.stdout


def rustdoc(package, crate, root, target):
    """The crate's API as rustdoc's JSON. The option is unstable: this one
    command is let use it with the pinned stable toolchain, as cargo
    semver-checks does, so no nightly is needed."""
    tool(["cargo", "rustdoc", "--locked", "--quiet", "--package", package, "--lib", "--all-features", "--",
          "-Z", "unstable-options", "--output-format", "json", "--cap-lints", "allow"],
         f"documenting {package} in {root}", cwd=root,
         env={**os.environ, "RUSTC_BOOTSTRAP": "1", "CARGO_TARGET_DIR": str(target)})
    doc = json.loads((target / "doc" / f"{crate}.json").read_text())
    if doc["format_version"] != FORMAT:
        raise NoAnswer(f"rustdoc writes format {doc['format_version']} and cargo-public-api reads {FORMAT} "
                       '(docs/DEVELOPMENT.md, "Moving the toolchain")')
    return doc


def listing(doc, folder):
    """The lines of `cargo public-api` for rustdoc's JSON. Without the impls
    every type gets and the derived ones, which cargo semver-checks follows."""
    file = folder / "listed.json"
    file.write_text(json.dumps(doc))
    lines = tool(["cargo", "public-api", "--rustdoc-json", str(file), "-sss", "--color", "never"],
                 "cargo public-api").splitlines()
    if not lines:
        raise NoAnswer("cargo public-api listed nothing")
    return lines


def lasting(doc):
    """`doc` without the items marked `#[deprecated]`, and so without all
    that is in them."""
    return {**doc, "index": {k: v for k, v in doc["index"].items() if not v["deprecation"]}}


def requirements(deps, package_of):
    """{crate: the versions asked for}, by the name of the package itself: the
    listing prints that one, whatever the manifest calls the dependency."""
    found = collections.defaultdict(set)
    for d in deps:
        if d["kind"] in (None, "normal"):
            found[package_of(d).replace("-", "_")].add(d["req"])
    return found


def moves(used, was, now):
    """The breaks of `moved` for the crates in `used`. For one asked for in
    several versions each new one is held against each old one: which of them
    the API's types come from is not known."""
    pairs = [(n, a, b) for n in sorted(used & set(was)) for a in sorted(was[n]) for b in sorted(now.get(n, ()))]
    return list({m[0]: m for p in pairs if (m := moved(*p))}.values())


def compare(package, crate, source, line, folder):
    """The breaks from the published `source` to the tree, for `judge`. Those
    of the dependencies are known even when the tree cannot be built."""
    old_doc = rustdoc(package["name"], crate, source, folder / "target")
    old = listing(old_doc, folder)
    going = deprecated_lines(old, listing(lasting(old_doc), folder))
    # A renamed one: crates.io's `name` is the alias, cargo metadata's is not.
    was = requirements(line["deps"], lambda d: d.get("package") or d["name"])
    now = requirements(package["dependencies"], lambda d: d["name"])
    used = {m for text in old for m in re.findall(r"(?<![\w:])(\w+)::", text)}
    breaks = moves(used, was, now)
    try:
        new = listing(rustdoc(package["name"], crate, ROOT, folder / "target"), folder)
        listed = changes(old, new, going)
        run = subprocess.run(["cargo", "semver-checks", "--package", package["name"], "--baseline-root", str(source),
                              "--release-type", "minor", "--color", "never"],
                             cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        print(run.stdout, flush=True)
        if run.returncode not in (CLEAN, BREAKS):
            raise NoAnswer(f"cargo semver-checks failed (exit {run.returncode})")
        found = findings(run.stdout)
        if run.returncode == BREAKS and not found:
            raise NoAnswer("cargo semver-checks found breaks, and this script could not read which")
    except NoAnswer as e:
        e.breaks = breaks
        raise
    return breaks + merged(listed, found)


def check(release):
    metadata = subprocess.run(["cargo", "metadata", "--no-deps", "--format-version", "1"],
                              cwd=ROOT, stdout=subprocess.PIPE, check=True)
    # `publish = false` is an empty list here; no `publish` line is null.
    packages = [p for p in json.loads(metadata.stdout)["packages"] if p["publish"] != []]
    if not packages:
        sys.exit("::error::semver check: the workspace has no published package")
    recorded = record((ROOT / RECORD).read_text())
    failed = False
    for p in packages:
        name, new = p["name"], final(p["version"])
        libraries = [t for t in p["targets"] if {"lib", "rlib", "proc-macro"} & set(t["kind"])]
        if not libraries:
            say(f"Rust API of {name}: none, it has no library")
            continue
        index = published(name)
        old = baseline(new, [(v, line["yanked"]) for v, line in index.items()])
        if old is None:
            say(f"Rust API of {name} {p['version']}: nothing on crates.io to compare it with")
            continue
        with tempfile.TemporaryDirectory() as folder:
            line = index[dotted(old)]
            source = unpack(name, dotted(old), line["cksum"], folder)
            made = True
            try:
                breaks = compare(p, libraries[0]["name"].replace("-", "_"), source, line, Path(folder))
                passes, lines = judge(old, new, breaks, recorded, release)
            except NoAnswer as e:
                breaks, made = e.breaks, False
                passes, lines = judge(old, new, breaks, recorded, release)
                if passes:
                    passes, lines = False, [f"the check could not be made: {e}. This says nothing about the API"]
                else:
                    lines.append(f"The rest could not be checked: {e}")
        if not passes:
            print(f"::error::Rust API of {name}: {lines[0]}")
        say("\n".join([f"Rust API of {name} {p['version']} against {dotted(old)} on crates.io: {lines[0]}", *lines[1:]]))
        # Not after a check that could not be made: it did not see them all.
        if made and (extra := unmatched(old, new, breaks, recorded, release)):
            say(f"{RECORD} has entries that match no break (undone since, or not as the check names it): {', '.join(extra)}")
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
    # The listing: an item that is gone, one with another type, one listed
    # twice, one that became const; what is new is no break.
    before = ["pub fn a::S::bytes(&self) -> alloc::vec::Vec<u8>", "pub fn a::S::old(&self)", "pub fn a::S::old(&self)",
              "pub fn a::S::k(&self)", "pub a::S::n: u32", "impl a::S", "pub fn a::S::kept(&self)", "pub mod a"]
    after = ["pub fn a::S::bytes(&self) -> alloc::boxed::Box<[u8]>", "pub const fn a::S::k(&self)", "pub a::S::n: u32",
             "impl a::S", "pub fn a::S::kept(&self)", "pub mod a", "pub fn a::S::added(&self)"]
    got = changes(before, after, {"pub fn a::S::old(&self)"})
    assert {k: v[1] for k, v in got.items()} == {"a::S::bytes": False, "a::S::old": True}, got
    assert "Vec<u8>" in got["a::S::bytes"][0] and "Box<[u8]>" in got["a::S::bytes"][0], got
    assert changes(after, after) == {}
    assert changes(["impl a::S", "impl a::S", "pub fn a::S::m()", "pub fn a::S::m()"], ["impl a::S", "pub fn a::S::m()"]) == {}
    assert path_of("pub fn a::W<T>::get(&self) -> b::C") == "a::W<T>::get"
    assert path_of("#[non_exhaustive] pub enum a::E") == "a::E"
    # cargo semver-checks' own words, and that both say one thing once.
    said = """
--- failure constructible_struct_adds_field: struct adds field ---

Description:
A pub struct has a new pub field.
        ref: https://doc.rust-lang.org/reference

Failed in:
  field S.extra in /tmp/a/src/lib.rs:103

--- failure inherent_method_missing: pub method removed or renamed ---

Failed in:
  a::S::old, previously in file /tmp/a/src/lib.rs:11
  a::inner::S::old, previously at /tmp/a/src/lib.rs:11

--- warning function_must_use_added: now warns ---

Failed in:
  function a::f in /tmp/a/src/lib.rs:20

     Summary semver requires new major version: 2 major and 0 minor checks failed
"""
    found = findings(said)
    assert found == ["constructible_struct_adds_field: field S.extra", "inherent_method_missing: a::S::old",
                     "inherent_method_missing: a::inner::S::old"], found
    assert [(b[0], b[2], b[3]) for b in merged(got, found)] == [
        ("a::S::bytes", False, False), ("a::S::old", True, True), (found[0], False, True)], merged(got, found)
    # One item, as each tool names it; and two that only look alike.
    for finding, item, want in [
        ("inherent_method_missing: a::Frame::png", "a::Frame<'_>::png", True),
        ("inherent_method_missing: a::W::get", "a::w::W<alloc::vec::Vec<T>>::get", True),
        ("struct_pub_field_missing: field fps of struct Options", "a::Options::fps", True),
        ("struct_pub_field_missing: field fps of struct Meta", "a::Options::fps", False),
        ("enum_variant_missing: variant Kind::Ball", "a::physics::Kind::Ball", True),
        ("enum_variant_added: variant Kind:Ball", "a::physics::Kind::Ball", True),
        ("constructible_struct_adds_field: field S.extra", "a::S::extra", True),
        ("struct_missing: struct a::signals::Track", "a::signals::Track", True),
        ("function_missing: function a::motion::Kind::go", "a::physics::Kind::go", False),
        ("feature_missing: feature test-panic in the package's Cargo.toml", "a::S::panic", False),
    ]:
        assert same_item(finding, [item]) == want, (finding, item)
    # What is deprecated: `Error`, all in it and its impls. `load` only names
    # it, and is listed otherwise without it.
    listed = ["pub enum a::Error", "pub a::Error::Io", "impl core::fmt::Debug for a::Error", "impl a::Movie",
              "impl core::convert::From<a::Error> for a::Movie", "pub fn a::Movie::load() -> a::Error",
              "pub fn a::Frame<'_>::png(&self)", "impl<'a> a::Frame<'a>"]
    without = ["impl a::Movie", "impl core::convert::From<a::error::Error> for a::Movie",
               "pub fn a::Movie::load() -> a::error::Error", "impl<'a> a::Frame<'a>"]
    got = deprecated_lines(listed, without)
    assert got == {*listed[:3], listed[6]}, got
    for old, new, want in [("^0.8.0", "^0.8.3", False), ("^0.8.0", "^0.9.0", True), ("0.8", "=0.8.1", False),
                           ("^1.2.0", "^1.9.0", False), ("^1", "^2", True), (">=0.8, <0.10", ">=0.8, <0.10", False),
                           ("^0.8.0", ">=0.8", True)]:
        assert bool(moved("pscat", old, new)) == want, f"pscat {old} to {new}"
    # A dependency under another name in the manifest is the same crate.
    old_deps = requirements([{"name": "cat", "package": "ps-cat", "req": "^0.8.0", "kind": "normal"},
                             {"name": "tests", "req": "^1", "kind": "dev"}], lambda d: d.get("package") or d["name"])
    for deps, want in [([("ps-cat", "^0.9.0")], 1), ([("ps-cat", "^0.8.4")], 0), ([], 0),
                       ([("ps-cat", "^0.8.0"), ("ps-cat", "^0.9.0")], 1)]:
        new_deps = requirements([{"name": n, "req": v, "kind": None} for n, v in deps], lambda d: d["name"])
        assert len(moves({"ps_cat", "core"}, old_deps, new_deps)) == want, deps
    gone, sure, soon = ("a::x", "gone", False, False), ("a::y", "gone", False, True), ("a::z", "gone", True, True)
    book = record("""
[[break]]
release = "0.4.0"
item = "a::x"
why = "a reason"
[[break]]
release = "0.3.1"
item = "a::x"
why = "only spelled otherwise"
compatible = true
[[break]]
release = "0.3.1"
item = "a::y"
why = "not for the tool to say"
compatible = true
[[break]]
release = "0.3.2"
item = "a::x"
why = "a patch cannot"
""")
    for old, new, breaks, release, want in [
        ("0.3.0", "0.3.1", [], True, True), ("0.3.0", "0.3.0", [], True, True),
        # A patch: a break fails, deprecated or not; the listing's only when nothing records it as none.
        ("0.3.0", "0.3.2", [gone], True, False), ("0.3.0", "0.3.1", [gone], True, True), ("0.3.0", "0.3.1", [sure], True, False),
        ("0.3.0", "0.3.1", [soon], True, False), ("0.3.0", "0.3.1", [soon], False, False),
        # A minor: what was deprecated or is recorded for it.
        ("0.3.0", "0.4.0", [soon], True, True), ("0.3.0", "0.4.0", [gone], True, True), ("0.3.0", "0.4.0", [sure], True, False),
        ("0.3.0", "0.4.0-rc.1", [gone, soon], True, True), ("0.3.0", "0.4.0", [gone, sure], False, False),
        ("0.4.0", "0.5.0", [gone], True, False),
        # Between two releases nothing fails; a release of a version that is out does.
        ("0.3.0", "0.3.0", [gone, sure], False, True), ("0.3.0", "0.3.0", [gone], True, False),
    ]:
        got = judge(final(old), final(new), breaks, book, release)
        assert got[0] == want, f"{old} to {new}, {breaks}, release {release}: {got}"
    # An entry that matches nothing is said before the release it is for, and
    # not once that release is out.
    for old, new, release, want in [("0.3.0", "0.3.0", False, ["a::typo"]), ("0.3.0", "0.4.0", True, ["a::typo"]),
                                    ("0.4.0", "0.4.0", False, []), ("0.3.0", "0.3.1", True, []), ("0.4.0", "0.4.0", True, [])]:
        got = unmatched(final(old), final(new), [gone], {("0.4.0", "a::typo"): {}, ("0.4.0", "a::x"): {}}, release)
        assert got == want, f"{old} to {new}: {got}"
    assert "NOT RECORDED" not in "".join(judge((0, 3, 0), (0, 3, 0), [gone], book, False)[1])
    record((ROOT / RECORD).read_text())
    print("semver check: self-test passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--release", action="store_true", help="the version is the one being released")
    parser.add_argument("--self-test", action="store_true", help="check the version rules, offline")
    args = parser.parse_args()
    sys.exit(self_test() if args.self_test else check(args.release))
