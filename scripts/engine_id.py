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
    python3 scripts/engine_id.py --self-test # the cuts' cases (cargo test runs it)
    python3 scripts/engine_id.py --data     # the sources keyed per film: name -> path, hashes

The pk libraries, catalog entries and visualizers the engine compiles in are
not in the id (#506). The engine records each one a run reads
(crates/psanim/src/embedded.rs), and scripts/build_gallery.sh keys each film
by the ones it read, so an edit to one widget renders only the films that
place it. That holds only while nothing hands a source out without
recording it, so the script stops when a table is mentioned anywhere it was
not audited (TABLE_MENTIONS), when one of those files is included outside
its table, or when a table entry is in a shape it cannot read. The tables'
names stay in the id (catalog.rs, vocab.rs): what a lookup of an unknown
name does depends on them. scripts/gallery_keys_test.py has the cases.

What is not here, on purpose: tests (crates/*/tests and the `mod tests` at the
end of a source file, which a release build does not compile), examples,
docs, skills, other workflows, the browser engine and the C interface (the
gallery is rendered by the CLI alone), the MCP server (crates/psanim-cli/src/
mcp.rs, reached only through `psanim mcp`), and the version number (it
reaches only `psanim --version` and the MCP server's handshake).
"""
import hashlib
import io
import json
import os
import platform
import re
import subprocess
import sys
import tokenize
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
    # The pk libraries, compiled in (vocab.rs) and loaded with `use`, and
    # the widget catalog (catalog.rs), the visualizers through the symlink:
    # the files the tables compile in are keyed per film instead (TABLES
    # below), and the rest (the showcase, the fixture) are hashed here.
    "crates/psanim/lib",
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
    # Cargo runs one if it is there (env!, cfg). The script stops while
    # there is one (see STOP_IF_PRESENT): a build script can read any file
    # and generate code from it, which hashing its own text does not cover.
    "crates/psanim-cli/build.rs",
    ".cargo/config.toml",   # rustflags (target-cpu and the like) change codegen
    ".cargo/config",
    "rust-toolchain.toml",  # the compiler
    "rust-toolchain",
]
# Of those, the ones whose inputs this script cannot see. When one appears,
# list what it reads (as crates/psanim/build.rs is above) and take it out.
STOP_IF_PRESENT = {"crates/psanim-cli/build.rs"}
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

# The compiled-in sources a film may read, each kept out of the id and keyed
# per film instead (#506): the engine records every one a run reads
# (crates/psanim/src/embedded.rs) and scripts/build_gallery.sh keys each film
# by the ones it read. A source is one of these only when it is an entry of
# one of these tables, included there and nowhere else: (file, table, the
# name the engine records it under). The visualizers are included by the
# `viz!` macro (VISUALIZERS below), from the catalog's symlink.
TABLES = [
    ("crates/psanim/src/catalog.rs", "CATALOG", "catalog"),
    ("crates/psanim/src/catalog.rs", "VISUALIZERS", "viz"),
    ("crates/psanim/src/vocab.rs", "LIBRARIES", "lib"),
]
VIZ_DIR = "crates/psanim/catalog/visualizers"
# Every mention of a table in the sources that are hashed, by file: what was
# audited. Each one either reads names only, or goes through the two
# functions that record the read (catalog::source, vocab::library_source).
# A mention that is not here, or one more, stops the script: a new reader
# of a table could hand a source to a film without recording it.
TABLE_MENTIONS = {
    # Its doc comment (comments count too: the count is a plain search).
    "crates/psanim/build.rs": {"VISUALIZERS": 1},
    # The definitions; source(), which records; the unknown-entry error,
    # which lists names.
    "crates/psanim/src/catalog.rs": {"CATALOG": 3, "VISUALIZERS": 2},
    # The definition; library_source(), which records; the unknown-library
    # error, which lists names.
    "crates/psanim/src/vocab.rs": {"LIBRARIES": 3},
    # The re-exports.
    "crates/psanim/src/lib.rs": {"CATALOG": 1, "LIBRARIES": 1},
    # library_of: names only.
    "crates/psanim/src/api.rs": {"LIBRARIES": 1},
    # The keys each library word knows, for the warnings of `check`
    # (Movie::option_warnings): no frame asks for them.
    "crates/psanim/src/optnotes.rs": {"LIBRARIES": 1},
    # `catalog`: names, each source through catalog::source; `api --libs`:
    # names and summaries.
    "crates/psanim-cli/src/main.rs": {"CATALOG": 2, "LIBRARIES": 2},
}
MENTION = re.compile(r"\b(CATALOG|VISUALIZERS|LIBRARIES)\b")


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
    # Those lines can still all be inside a string or a comment (an
    # indented raw string that ends inside an item closing at column 0), so
    # read the source as Rust tokens too: the attribute must start outside
    # every string, comment and brace, and the module's `{` must be closed
    # by its last `}`, with only blank lines after it.
    at = line_starts(text)
    attr, brace, close = at[i], at[i + 1] + len("mod tests {") - 1, at[i + 2 + closes[0]]
    if lexed_braces(text, attr, brace, close) is not True:
        return text
    return "\n".join(lines[:i]) + "\n"


def line_starts(text):
    """The offset at which each line of `text` starts."""
    return [0] + [m.end() for m in re.finditer("\n", text)]


RAW_PREFIX = re.compile(r'(?:br|cr|r)(#*)"')
IDENT = re.compile(r"[A-Za-z0-9_]")


def lexed_braces(text, attr, brace, close):
    """True only when, reading `text` as Rust, offset `attr` is code at
    brace depth 0, the `{` at offset `brace` is code at depth 0, its
    matching `}` is at offset `close`, and only whitespace follows it.
    Strings (plain, byte, C and raw, with any number of #), character
    literals, lifetimes, and line and nested block comments are skipped;
    braces count only in code. False or None (unsure: an unterminated
    string or comment, a quote it cannot place) means keep the whole file."""
    depth, i, n = 0, 0, len(text)
    seen_attr = seen_brace = False
    while i < n:
        if i == attr:
            if depth != 0:
                return False
            seen_attr = True
        if i == brace:
            if text[i] != "{" or depth != 0 or not seen_attr:
                return False
            seen_brace = True
        c = text[i]
        after_ident = i > 0 and IDENT.match(text[i - 1])
        if text.startswith("//", i):
            j = text.find("\n", i)
            i = n if j < 0 else j
            continue
        if text.startswith("/*", i):
            level, i = 1, i + 2
            while i < n and level:
                if text.startswith("/*", i):
                    level, i = level + 1, i + 2
                elif text.startswith("*/", i):
                    level, i = level - 1, i + 2
                else:
                    i += 1
            if level:
                return None
            continue
        raw = None if after_ident else RAW_PREFIX.match(text, i)
        if raw:
            end = text.find('"' + raw.group(1), raw.end())
            if end < 0:
                return None
            i = end + 1 + len(raw.group(1))
            continue
        if c == '"' or (not after_ident and text.startswith(('b"', 'c"'), i)):
            i += 1 if c == '"' else 2
            while i < n and text[i] != '"':
                i += 2 if text[i] == "\\" else 1
            if i >= n:
                return None
            i += 1
            continue
        if c == "'" or (not after_ident and text.startswith("b'", i)):
            q = i if c == "'" else i + 1
            if text.startswith("\\", q + 1):
                # An escaped character: '\n', '\'', '\x7f', '\u{1F600}'.
                end = text.find("'", q + 3)
                if end < 0 or end - q > 12 or "\n" in text[q:end]:
                    return None
                i = end + 1
            elif q + 2 < n and text[q + 2] == "'" and text[q + 1] != "\n":
                i = q + 3  # one character: 'a', '{', '"'
            elif q + 1 < n and (text[q + 1].isalpha() or text[q + 1] == "_"):
                i = q + 1  # a lifetime or a label: 'a, 'static, 'outer
            else:
                return None
            continue
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
            if depth < 0:
                return None
            if depth == 0 and seen_brace:
                return i == close and not text[i + 1:].strip()
        i += 1
    return None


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


def table_body(path, text, table):
    """The span (start, end) of `pub const TABLE: ... = &[` ... `];`: the
    entries. Not found in that shape: the script stops."""
    m = re.search(rf"^pub const {table}: [^\n=]*= &\[\n", text, re.M)
    end = text.find("\n];", m.end()) if m else -1
    if not m or end < 0 or len(re.findall(rf"^pub const {table}:", text, re.M)) != 1:
        sys.exit(f"engine_id: {path} has no `pub const {table}: ... = &[` ... `];` table to read")
    return m.end(), end


def recordable(root, compiled):
    """The sources the engine records when a film reads them: name (as the
    engine records it, `lib:pkmotion`) -> (path as served, resolved path),
    read from the tables' entries. An entry in any other shape stops the
    script. Also returns, for each table file, its text with the tables'
    bodies cut, which is where any other include of those files would be."""
    out, cut = {}, {}
    for rel, table, kind in TABLES:
        path = root / rel
        text = cut.get(path, compiled[path])
        start, end = table_body(path, text, table)
        body = text[start:end]
        if kind == "viz":
            entries = re.findall(r'viz!\("([a-z0-9-]+)"\)', body)
            found = [(n, f"{VIZ_DIR}/{n}.ps") for n in entries]
            macros = body.count("!")
        else:
            entries = re.findall(r'\(\s*"([a-z0-9-]+)",\s*include_str!\("([^"\\]+)"\)', body)
            found = [(n, (path.parent / lit).resolve().relative_to(root.resolve()).as_posix())
                     for n, lit in entries]
            macros = body.count("!")
        if not found or macros != len(found):
            sys.exit(f"engine_id: {rel}'s {table} has an entry this script cannot read; say in scripts/engine_id.py what it reads")
        for name, served in found:
            key = f"{kind}:{name}"
            f = root / served
            if key in out or not f.is_file():
                sys.exit(f"engine_id: {rel}'s {table} entry {name} is a second entry, or {served} is missing")
            out[key] = (served, f.resolve())
        cut[path] = text[:start] + text[end:]
    if len({r for _, r in out.values()}) != len(out):
        sys.exit("engine_id: two table entries read the same file")
    return out, cut


def check_mentions(texts):
    """Every mention of a table in `texts` (path -> compiled text) is one
    TABLE_MENTIONS audited, so nothing reads a source past the record."""
    for rel, text in texts.items():
        found = {}
        for m in MENTION.finditer(text):
            found[m.group(1)] = found.get(m.group(1), 0) + 1
        if found != TABLE_MENTIONS.get(rel, {}):
            sys.exit(f"engine_id: {rel} mentions the catalog or library tables {found or 'nowhere'}, "
                     f"where {TABLE_MENTIONS.get(rel, {}) or 'none'} was audited. Read each new mention: if it "
                     "hands a source out, route it through catalog::source or vocab::library_source, which "
                     "record the read; then set TABLE_MENTIONS in scripts/engine_id.py")


def data_files(root):
    """`--data`: every recordable source, by name: its path, the SHA-256 the
    film keys hash, and the FNV-1a hash the engine records."""
    files, compiled = sources(root)
    table, _ = recordable(root, compiled)
    out = {}
    for key, (served, resolved) in sorted(table.items()):
        data = resolved.read_bytes()
        out[key] = {"path": served, "sha256": sha(data), "fnv1a": f"{fnv1a(data):016x}"}
    return out


def fnv1a(data):
    """FNV-1a, 64 bits, as crates/psanim/src/embedded.rs computes it."""
    h = 0xcbf29ce484222325
    for b in data:
        h = ((h ^ b) * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return h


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
    import tomllib  # Python 3.11; --data and --self-test run without it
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
    import tomllib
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
    import tomllib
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


def sources(root):
    """Every file under TREES and FILES, sorted, and what the compiler sees
    of each Rust source (the test module cut)."""
    files = []
    for t in TREES:
        base = root / t
        if not base.is_dir():
            sys.exit(f"engine_id: {base} is missing")
        for d, _, fs in os.walk(base, followlinks=True):
            files += [Path(d) / f for f in fs]
    files += [root / f for f in FILES]
    files = sorted(files, key=lambda p: p.relative_to(root).as_posix())
    compiled = {f: strip_test_module(f.read_bytes().decode()) for f in files if f.suffix == ".rs"}
    return files, compiled


def inputs(root):
    """(label, hash) for every input, in a fixed order."""
    out = []
    files, compiled = sources(root)
    # The sources a film may read are keyed per film, not here (#506).
    table, cut = recordable(root, compiled)
    per_film = {r for _, r in table.values()}
    files = [f for f in files if f.resolve() not in per_film]
    hashed = {f.resolve() for f in files}
    cli = root / "crates/psanim-cli/src"
    skip_mcp = mcp_is_separate({f.relative_to(cli).as_posix(): t for f, t in compiled.items()
                                if f.is_relative_to(cli)})
    mentions = {}
    for f in files:
        rel = f.relative_to(root).as_posix()
        if rel == MCP and skip_mcp:
            continue
        if f in compiled:
            # Outside the tables' bodies, a source may include only files
            # hashed here: the per-film ones only through their table.
            check_includes(f, cut.get(f, compiled[f]), hashed)
            mentions[rel] = compiled[f]
            data = compiled[f].encode()
        else:
            data = f.read_bytes()
        out.append((rel, sha(data)))
    check_mentions(mentions)
    if not skip_mcp:
        out.append(("note", sha(b"mcp.rs can reach other commands, so it is hashed")))
    for f in OPTIONAL:
        p = root / f
        if f in STOP_IF_PRESENT and p.exists():
            sys.exit(f"engine_id: {f} is there; say in scripts/engine_id.py what it reads, and hash that")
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
    # This script: a change to what it hashes is a change to the id. Its
    # comments are left out, so editing one renders nothing again.
    out.append(("scripts/engine_id.py", sha(without_comments(Path(__file__).read_bytes()))))
    return out


def without_comments(source):
    """Python source as its tokens, comments and the line breaks between
    statements left out, so that only a change Python can see changes it
    (docstrings are strings, and stay). The first line is kept as it is
    (the shebang, which is a comment to Python). Source that does not
    tokenize: all of its bytes. One known blind spot: the spaces around the
    `=` of a self-documenting f-string (`f"{x = }"`) are not tokens, so
    they do not count; they change only text the script prints, never the
    id, which is a hash of its inputs."""
    try:
        toks = [(t.type, t.string) for t in tokenize.tokenize(io.BytesIO(source).readline)
                if t.type not in (tokenize.COMMENT, tokenize.NL)]
    except (tokenize.TokenError, SyntaxError):
        return source
    return source.split(b"\n", 1)[0] + b"\n" + json.dumps(toks).encode()


def self_test():
    """Cases for the cuts that would otherwise hide a change: each is the
    text of a source file and whether the test module may be cut from it."""
    mod = "#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {\n        let _ = '{';\n    }\n}\n"
    cases = [
        ("rustfmt's shape", "fn a() {}\n\n" + mod, True),
        ("blank lines after it", "fn a() {}\n" + mod + "\n\n", True),
        ("braces and quotes in strings, chars and comments before it",
         'fn a() -> &\'static str {\n    let _ = \'"\';\n    // }\n    /* { /* } */ */\n'
         '    r#"}"# ; b"{"; br##"}"##;\n    "\\"}"\n}\n' + mod, True),
        ("code after it", "fn a() {}\n" + mod + "fn b() {}\n", False),
        ("inside an indented raw string that ends in an item closing at column 0",
         'mod m {\n    pub const X: &str = r"\n#[cfg(test)]\nmod tests {\n    ";\n    pub fn draw() {}\n}\n', False),
        ("inside a block comment", "/*\n#[cfg(test)]\nmod tests {\n    x\n*/\n}\n", False),
        ("an unterminated string before it", 'fn a() { let s = "\n' + mod, False),
        ("a quote it cannot place", "fn a() { let _ = '' ; }\n" + mod, False),
    ]
    bad = []
    for name, text, cut in cases:
        if (strip_test_module(text) != text) != cut:
            bad.append(f"{'not cut' if cut else 'cut'}: {name}")
    src = b"#!/usr/bin/env python3\nX = 1  # one\n# two\n\ndef f():\n    return '# not a comment'\n"
    same = src.replace(b"# one", b"# uno").replace(b"# two\n", b"")
    pairs = [("a comment edited or removed", same, True),
             ("a string's text", src.replace(b"# not", b"# now"), False),
             ("a value", src.replace(b"X = 1", b"X = 2"), False),
             ("an indent", src.replace(b"    return", b"  return"), False),
             ("the first line", src.replace(b"python3", b"python"), False)]
    for name, other, equal in pairs:
        if (without_comments(src) == without_comments(other)) != equal:
            bad.append(f"{'differs' if equal else 'same'}: {name}")
    for b in bad:
        print(f"engine_id self-test: {b}")
    print(f"engine_id self-test: {len(cases) + len(pairs) - len(bad)} of {len(cases) + len(pairs)} cases pass")
    sys.exit(1 if bad else 0)


def main():
    args = sys.argv[1:]
    if "--self-test" in args:
        self_test()
    root = ROOT
    if "--root" in args:
        root = Path(args[args.index("--root") + 1]).resolve()
    if "--data" in args:
        print(json.dumps(data_files(root), indent=1, sort_keys=True))
        return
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
