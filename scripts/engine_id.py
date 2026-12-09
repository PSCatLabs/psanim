#!/usr/bin/env python3
"""The engine id: one hash of everything that can change what the psanim
binary draws or writes for a gallery film (#151).

The Pages workflow passes it to scripts/build_gallery.sh as GALLERY_ENGINE_ID,
and each film's cache key is made from it (with the film's own files, the
render script and options, and `ffmpeg -version`). A film is rendered again
only when its key changes, so this hash must change whenever anything that
reaches a film's pixels or its info, check or render JSON changes. Missing
an input would let a stale film pass as fresh, which nothing would catch; an
extra input only costs a render. So the inputs are an allowlist, every entry
says why it is there, and where a part of a file is left out (test modules,
the MCP server, the version number) the cut is checked and the whole file is
hashed when the check fails.

    python3 scripts/engine_id.py            # the id
    python3 scripts/engine_id.py --explain  # each input's own hash, then the id
    python3 scripts/engine_id.py --root DIR # of another checkout

What is not here, on purpose: tests (crates/*/tests and the `mod tests` at the
end of a source file, which a release build does not compile), examples,
docs, skills, other workflows, the browser engine and the C interface (the
gallery is rendered by the CLI alone), the MCP server (crates/psanim-cli/src/
mcp.rs, reached only through `psanim mcp`), and the version number (it
reaches only `psanim --version` and the MCP server's handshake).
"""
import hashlib
import json
import os
import platform
import re
import subprocess
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Directories whose every file goes in, as it is compiled into the binary.
# Symbolic links are followed: crates/psanim/catalog/visualizers points at
# widgets/visualizers, and its files are what the catalog compiles in (the
# git tree hash this replaces saw only the link's text, so a visualizer edit
# did not change it).
TREES = [
    # The engine: the interpreter glue, the operators, the renderer, and the
    # PostScript prelude it compiles in (engine.rs, PRELUDE).
    "crates/psanim/src",
    # The pk libraries, compiled in (vocab.rs) and loaded with `use`.
    "crates/psanim/lib",
    # The widget catalog (catalog.rs), the visualizers through the symlink.
    "crates/psanim/catalog",
    # The CLI: info, check (its notes are in check.json), render, the
    # encoder pipe to ffmpeg, the poster and contact sheet. mcp.rs is left
    # out below.
    "crates/psanim-cli/src",
]
# Single files.
FILES = [
    # Chooses where the visualizers are read from (PSANIM_VISUALIZERS_DIR).
    "crates/psanim/build.rs",
]
# Files that change the build when they are there, absent today.
OPTIONAL = [
    "crates/psanim-cli/build.rs",  # Cargo runs one if it is there (env!, cfg)
    ".cargo/config.toml",   # rustflags (target-cpu and the like) change codegen
    ".cargo/config",
    "rust-toolchain.toml",  # the compiler
    "rust-toolchain",
]
# Directories that change what the binary draws when they are there, absent
# today: PSCat reads a font catalog from ./fonts/catalog (the gallery is
# rendered from the repository's root), and font packs from fonts/packs.
OPTIONAL_TREES = ["fonts"]
# Environment that changes what Cargo builds. Read where the id is computed;
# the Pages shards compute it again after building, with their own
# environment, and stop when it differs from the plan's.
BUILD_ENV = re.compile(r"^(RUSTFLAGS|RUSTC_WRAPPER|RUSTC_BOOTSTRAP|CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_.*|CARGO_PROFILE_.*|CARGO_TARGET_.*|CARGO_UNSTABLE_.*)$")
# Manifests, parsed, so a comment does not count. The version is dropped
# (see version_free).
MANIFESTS = ["Cargo.toml", "crates/psanim/Cargo.toml", "crates/psanim-cli/Cargo.toml"]

# The CLI's MCP server: left out while nothing but `mcp::run(` in main.rs
# reaches it.
MCP = "crates/psanim-cli/src/mcp.rs"


def sha(data):
    return hashlib.sha256(data).hexdigest()


def strip_test_module(text):
    """The source without its trailing `#[cfg(test)] mod tests { ... }`, which
    a release build does not compile. Cut only in the shape rustfmt gives it
    (the quality gate runs `cargo fmt --check`): a `#[cfg(test)]` line at
    column 0, then `mod tests {` on the next line, and the module's closing
    `}` (the only `}` at column 0 after it) as the last line that is not
    blank. Any other shape: the whole text, which is always safe."""
    lines = text.split("\n")
    starts = [i for i, l in enumerate(lines) if l == "#[cfg(test)]"]
    if len(starts) != 1:
        return text
    i = starts[0]
    if i + 1 >= len(lines) or lines[i + 1] != "mod tests {":
        return text
    rest = lines[i + 2:]
    closes = [j for j, l in enumerate(rest) if l == "}"]
    nonblank = [j for j, l in enumerate(rest) if l.strip()]
    if len(closes) != 1 or not nonblank or closes[0] != nonblank[-1]:
        return text
    # rustfmt indents everything inside the module. A line at column 0
    # before its close is the inside of a multi-line string, or code after
    # a string that only looked like the module; either way, keep it all.
    if any(l and not l[0].isspace() for l in rest[:closes[0]]):
        return text
    return "\n".join(lines[:i]) + "\n"


INCLUDE = re.compile(r"\b(?:include_str|include_bytes|include)!")
# What may follow one: a string literal in parentheses, over any lines.
LITERAL = re.compile(r'\s*\(\s*"([^"\\]*)"\s*\)')
# The one computed include: the visualizers, from build.rs's directory (the
# catalog symlink, hashed above, or widgets/visualizers where it points).
VISUALIZERS = 'include_str!(concat!(env!("PSANIM_VISUALIZERS_DIR"), "/", $name, ".ps"))'


def check_includes(path, text, hashed):
    """Every file a source compiles in must be hashed too. Every include
    macro outside a comment line is read; one whose argument is not a plain string literal (other
    than the visualizers'), or that names a file not hashed, stops the
    script, so a new kind of input cannot slip past it."""
    text = text.replace(VISUALIZERS, "")
    for m in INCLUDE.finditer(text):
        # A comment line naming the macro compiles nothing. (Only whole
        # lines: a mention after code on the same line stops the script.)
        if text[text.rfind("\n", 0, m.start()) + 1:m.start()].lstrip().startswith("//"):
            continue
        lit = LITERAL.match(text, m.end())
        if not lit:
            snippet = text[m.start():m.start() + 80].split("\n")[0]
            sys.exit(f"engine_id: {path} has {snippet!r}; say in scripts/engine_id.py what that reads")
        target = (path.parent / lit.group(1)).resolve()
        if target not in hashed:
            sys.exit(f"engine_id: {path} includes {target}, which is not among the engine id's inputs")
    if re.search(r"#!?\[\s*path\b", text):
        sys.exit(f"engine_id: {path} has a #[path] module; say in scripts/engine_id.py what it reads")


def mcp_is_separate(texts):
    """True while mcp.rs cannot change what any other command does: the only
    reference to it is `mcp::run(` in main.rs, `mod mcp` carries no
    attribute (no #[macro_use]), it defines no macro, and every impl in it is
    for a struct, enum or union it defines itself (not a `type` alias, which
    can name another module's type). `texts` maps a CLI source's name to the
    text that is compiled (test modules cut)."""
    for name, text in texts.items():
        if name == "mcp.rs":
            continue
        uses = re.findall(r"\bmcp::[A-Za-z_]*\(?|\buse\s+(?:crate::|self::|super::)?mcp\b", text)
        if uses != (["mcp::run("] if name == "main.rs" else []):
            return False
    main = texts.get("main.rs", "")
    if not re.search(r"^mod mcp;$", main, re.M) or re.search(r"#\[[^\]]*\]\s*mod mcp\b", main):
        return False
    mcp = texts.get("mcp.rs", "")
    if "macro_rules!" in mcp or "#[macro_export]" in mcp:
        return False
    own = set(re.findall(r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:struct|enum|union)\s+([A-Za-z_]\w*)", mcp, re.M))
    for m in re.finditer(r"^\s*impl\b(?:\s*<[^{]*?>)?\s+([^{]*?)\s*(?:where\b[^{]*)?\{", mcp, re.M):
        head = m.group(1)
        target = head.split(" for ")[-1].strip()
        base = re.match(r"&?\s*(?:mut\s+)?([A-Za-z_]\w*)", target)
        if not base or base.group(1) not in own:
            return False
    return True


def version_free(path, data):
    """A manifest's content without the psanim version: the workspace's
    [workspace.package] version and the `=X.Y.Z` that pins psanim for the
    other members. Everything else (dependencies and their versions and
    features, profiles) stays."""
    doc = tomllib.loads(data.decode())
    ws = doc.get("workspace", {})
    ws.get("package", {}).pop("version", None)
    dep = ws.get("dependencies", {}).get("psanim")
    if isinstance(dep, dict):
        dep.pop("version", None)
    return json.dumps(doc, sort_keys=True).encode()


# The workspace members whose sources and manifests are hashed above.
COVERED = {"psanim", "psanim-cli"}


def lock_without_versions(data, members):
    """Cargo.lock without the workspace members' own versions. Every other
    package stays with its version and checksum: a PSCat release or any
    other crate moving changes the id. A package with no source that is not
    a member (a path or [patch] PSCat) has no checksum standing for its
    files, so the script stops rather than miss a change to them."""
    doc = tomllib.loads(data.decode())
    # What the CLI is built from: every package it depends on, directly or
    # not (dev-dependencies too, which only over-counts). A member there
    # other than the covered two has sources this script does not hash.
    by_name = {}
    for p in doc.get("package", []):
        by_name.setdefault(p["name"], []).append(p)
    reach, todo = set(), ["psanim-cli"]
    while todo:
        n = todo.pop()
        if n in reach:
            continue
        reach.add(n)
        for p in by_name.get(n, []):
            todo += [d.split()[0] for d in p.get("dependencies", [])]
    stray = sorted((reach & members) - COVERED)
    if stray:
        sys.exit(f"engine_id: the CLI is built from {', '.join(stray)}, whose sources are not among the engine id's inputs")
    for p in doc.get("package", []):
        if "source" in p:
            continue
        if p["name"] not in members:
            sys.exit(f"engine_id: Cargo.lock has {p['name']} from a path; its files are not among the engine id's inputs")
        p.pop("version", None)
    return json.dumps(doc, sort_keys=True).encode()


def workspace_members(root):
    """The package names of the workspace's members (Cargo's member globs
    expanded, its excludes left out)."""
    ws = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]
    excluded = {(root / e).resolve() for e in ws.get("exclude", [])}
    names = set()
    for pattern in ws["members"]:
        for d in sorted(root.glob(pattern)):
            if (d / "Cargo.toml").is_file() and d.resolve() not in excluded:
                names.add(tomllib.loads((d / "Cargo.toml").read_text())["package"]["name"])
    return names


def compiler():
    """`rustc -V`: a new compiler may generate different floating-point code
    (the Pages workflow installs the pinned one, scripts/toolchain.py).
    RUSTC names another."""
    return subprocess.run([os.environ.get("RUSTC", "rustc"), "-V"], check=True,
                          capture_output=True, text=True).stdout.strip()


def inputs(root):
    """(label, hash) for every input, in a fixed order."""
    out = []
    files = []
    for t in TREES:
        base = root / t
        if not base.is_dir():
            sys.exit(f"engine_id: {base} is missing")
        for d, _, fs in os.walk(base, followlinks=True):
            files += [Path(d) / f for f in fs]
    files += [root / f for f in FILES]
    files = sorted(files, key=lambda p: p.relative_to(root).as_posix())
    hashed = {f.resolve() for f in files}
    # What the compiler sees of each source: the test module cut.
    compiled = {}
    for f in files:
        if f.suffix == ".rs":
            compiled[f] = strip_test_module(f.read_bytes().decode())
    cli = root / "crates/psanim-cli/src"
    skip_mcp = mcp_is_separate({f.relative_to(cli).as_posix(): t for f, t in compiled.items()
                                if f.is_relative_to(cli)})
    for f in files:
        rel = f.relative_to(root).as_posix()
        if rel == MCP and skip_mcp:
            continue
        if f in compiled:
            check_includes(f, compiled[f], hashed)
            data = compiled[f].encode()
        else:
            data = f.read_bytes()
        out.append((rel, sha(data)))
    if not skip_mcp:
        out.append(("note", sha(b"mcp.rs can reach other commands, so it is hashed")))
    for f in OPTIONAL:
        p = root / f
        out.append((f, sha(p.read_bytes()) if p.exists() else "absent"))
    for t in OPTIONAL_TREES:
        base = root / t
        found = sorted(Path(d) / f for d, _, fs in os.walk(base, followlinks=True) for f in fs)
        for f in found:
            out.append((f.relative_to(root).as_posix(), sha(f.read_bytes())))
        if not found:
            out.append((t, "absent"))
    for f in MANIFESTS:
        out.append((f, sha(version_free(f, (root / f).read_bytes()))))
    out.append(("Cargo.lock", sha(lock_without_versions((root / "Cargo.lock").read_bytes(),
                                                        workspace_members(root)))))
    # The compiler, and the C library the float functions (sin, exp, pow)
    # come from on Linux. Both are of the machine that computes the id, which
    # in the Pages workflow is a runner like the ones that render.
    out.append(("rustc", compiler()))
    env = sorted(f"{k}={v}" for k, v in os.environ.items() if BUILD_ENV.match(k))
    out.append(("build environment", sha("\n".join(env).encode()) if env else "none"))
    libc = os.confstr("CS_GNU_LIBC_VERSION") if "CS_GNU_LIBC_VERSION" in os.confstr_names else None
    out.append(("platform", f"{platform.system()} {platform.machine()} {libc or 'no glibc'}"))
    # This script: a change to what it hashes is a change to the id.
    out.append(("scripts/engine_id.py", sha(Path(__file__).read_bytes())))
    return out


def main():
    args = sys.argv[1:]
    root = ROOT
    if "--root" in args:
        root = Path(args[args.index("--root") + 1]).resolve()
    parts = inputs(root)
    h = hashlib.sha256()
    for label, value in parts:
        h.update(label.encode() + b"\0" + value.encode() + b"\n")
    if "--explain" in args:
        for label, value in parts:
            print(f"{value[:16] if len(value) == 64 else value}  {label}")
    print(h.hexdigest())


if __name__ == "__main__":
    main()
