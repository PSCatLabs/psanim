#!/usr/bin/env python3
"""The film cache's keys, on a copy of the tree (#506): which edits make a
gallery film stale. crates/psanim/tests/engine_id.rs runs it.

    python3 scripts/gallery_keys_test.py

Two films are set up as rendered, as scripts/build_gallery.sh leaves them,
each with the read list its render would have recorded: `sign` read
catalog:dotmatrix and, through it, lib:pkpixel; `camp` read catalog:fire.
Then, one edit at a time, KEYS=1 must say:

- an edit to a source a film read makes that film stale, and only it;
- an edit to a widget, visualizer or library no film read changes no key;
- an edit to the engine's own sources makes every film stale;
- a read list that is missing, has no header, or names a source the tables
  no longer have makes the film stale;
- and scripts/engine_id.py stops on a new mention of a table, or on an
  include of a recordable file outside its table.

Nothing is rendered or built: KEYS mode with GALLERY_ENGINE_ID set builds
nothing. The recording itself (that the engine lists every source a movie
reads) is tested in Rust, in the same file that runs this.
"""
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# What scripts/engine_id.py and scripts/build_gallery.sh read.
COPY = ["scripts/engine_id.py", "scripts/build_gallery.sh", "Cargo.toml", "Cargo.lock",
        "crates/psanim/Cargo.toml", "crates/psanim/build.rs", "crates/psanim/src",
        "crates/psanim/lib", "crates/psanim/catalog", "widgets/visualizers",
        "crates/psanim-cli/Cargo.toml", "crates/psanim-cli/src",
        # The other members' manifests: the script reads which packages are members.
        "crates/psanim-wasm/Cargo.toml", "crates/psanim-ffi/Cargo.toml",
        "hosts/linux/Cargo.toml"]
FILMS = {"sign": ["catalog:dotmatrix", "lib:pkpixel"], "camp": ["catalog:fire"]}
OUTPUTS = ["{n}.mp4", "poster.png", "sheet.png", "info.json", "check.json", "render.json", "{n}.ps"]


def main():
    tmp = Path(tempfile.mkdtemp(prefix="gallery-keys-"))
    try:
        sys.exit(run(tmp))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def run(root):
    for rel in COPY:
        src, dst = ROOT / rel, root / rel
        dst.parent.mkdir(parents=True, exist_ok=True)
        if src.is_dir():
            shutil.copytree(src, dst, symlinks=True)
        else:
            shutil.copy2(src, dst)
    for name in FILMS:
        (root / "gallery" / name).mkdir(parents=True)
        (root / "gallery" / name / f"{name}.ps").write_text(f"% {name}\n")
    site = root / "site" / "gallery"
    site.mkdir(parents=True)
    (site / ".encoder").write_text("ffmpeg version test\n")

    def engine(quiet=False):
        r = subprocess.run([sys.executable, root / "scripts/engine_id.py"], capture_output=True, text=True)
        if r.returncode != 0 and not quiet:
            sys.exit(f"gallery keys: scripts/engine_id.py stopped: {r.stderr.strip()}")
        return r.stdout.strip() if r.returncode == 0 else None

    def keys(mode):
        env = dict(os.environ, KEYS=mode, NOGIF="1", GALLERY_ENGINE_ID=engine(),
                   GALLERY_ENCODER=str(site / ".encoder"))
        for k in ("PREVIEW", "FORCE", "PSCAT_LIB", "PSCAT_HOME", "PSCAT_ROOT"):
            env.pop(k, None)
        out = subprocess.run(["bash", root / "scripts/build_gallery.sh", *FILMS], cwd=root, env=env,
                             check=True, capture_output=True, text=True).stdout
        return dict(line.split() for line in out.splitlines())

    # The films as a render leaves them: outputs, the read list, the key.
    for name, reads in FILMS.items():
        out = site / name
        out.mkdir()
        for f in OUTPUTS:
            (out / f.format(n=name)).write_text("x")
        (out / ".deps").write_text("psanim-deps 1\n" + "".join(r + "\n" for r in reads))
    for name, key in keys("hash").items():
        (site / name / ".key").write_text(key + "\n")
    base = keys("hash")

    bad = []

    def expect(what, stale):
        got = {n for n, s in keys("1").items() if s == "stale"}
        if got != set(stale):
            bad.append(f"{what}: stale {sorted(got)}, expected {sorted(stale)}")

    def edited(rel, what, stale, text="\n% an edit\n"):
        f = root / rel
        before = f.read_bytes()
        f.write_bytes(before + text.encode())
        expect(what, stale)
        f.write_bytes(before)

    expect("as rendered", [])
    edited("crates/psanim/lib/pkpixel.ps", "a library one film read through a catalog entry", ["sign"])
    edited("crates/psanim/catalog/dotmatrix.ps", "a catalog entry one film placed", ["sign"])
    edited("crates/psanim/catalog/fire.ps", "the other film's catalog entry", ["camp"])
    # Unrelated: no film read them, so no key moves at all.
    for rel in ("crates/psanim/catalog/spinner.ps", "widgets/visualizers/neon.ps", "crates/psanim/lib/pkcode.ps"):
        f = root / rel
        before = f.read_bytes()
        f.write_bytes(before + b"\n% an edit\n")
        if keys("hash") != base:
            bad.append(f"{rel}, which no film read, changed a key")
        f.write_bytes(before)
    edited("crates/psanim/src/ease.rs", "the engine's own source", list(FILMS), "\n// an edit\n")
    edited("crates/psanim/catalog/visualizers/showcase.ps", "a catalog file no table compiles in", list(FILMS))
    edited("crates/psanim/src/catalog.rs", "the catalog's table", list(FILMS), "\n// an edit\n")

    deps = site / "sign" / ".deps"
    before = deps.read_text()
    for what, text in [("no read list", None), ("a read list without its header", "catalog:dotmatrix\n"),
                       ("a read list naming a source the tables lack", "psanim-deps 1\ncatalog:gone\n"),
                       ("a read list cut short", "psanim-deps 1\ncatalog:dotmatrix")]:
        if text is None:
            deps.unlink()
        else:
            deps.write_text(text)
        expect(what, ["sign"])
    deps.write_text(before)
    expect("restored", [])

    # The guard: a new reader of a table, or a recordable file included
    # outside its table, stops scripts/engine_id.py.
    for what, text in [("a new mention of a table", "\nfn sneaky() -> usize { crate::CATALOG.len() }\n"),
                       ("an include of a library outside its table",
                        '\npub const SNEAKY: &str = include_str!("../lib/pkpixel.ps");\n')]:
        f = root / "crates/psanim/src/ease.rs"
        before = f.read_bytes()
        f.write_bytes(before + text.encode())
        if engine(quiet=True) is not None:
            bad.append(f"{what}: scripts/engine_id.py did not stop")
        f.write_bytes(before)

    # After a render: a read record that is missing, cut short, without its
    # header, naming a source the tables lack, or hashing a file that is not
    # what the tables compile in stops build_gallery.sh's write_deps, which
    # then writes no read list.
    script = (root / "scripts/build_gallery.sh").read_text()
    func = script[script.index("write_deps() {"):]
    func = func[:func.index("\n}\n") + 3]
    data = subprocess.run([sys.executable, root / "scripts/engine_id.py", "--data"], check=True,
                          capture_output=True, text=True).stdout
    fnv = __import__("json").loads(data)["catalog:fire"]["fnv1a"]
    rec = root / "rec"
    rec.mkdir()
    cases = [("a whole record", f"psanim-reads 1\ncatalog:fire {fnv}\n", True),
             ("no record", None, False),
             ("no header", f"catalog:fire {fnv}\n", False),
             ("cut short", f"psanim-reads 1\ncatalog:fire {fnv}", False),
             ("an unknown source", f"psanim-reads 1\ncatalog:gone {fnv}\n", False),
             ("a wrong hash", "psanim-reads 1\ncatalog:fire 0000000000000000\n", False)]
    for what, text, ok in cases:
        deps = rec / "deps"
        deps.unlink(missing_ok=True)
        r = rec / "r"
        r.unlink(missing_ok=True)
        if text is not None:
            r.write_text(text)
        run = subprocess.run(["bash", "-c", func + f'\nwrite_deps "{deps}" "{r}"'], cwd=root,
                             env=dict(os.environ, GALLERY_DATA=data), capture_output=True, text=True)
        if (run.returncode == 0) != ok or deps.exists() != ok:
            bad.append(f"write_deps with {what}: exit {run.returncode}, read list written: {deps.exists()}")

    for b in bad:
        print(f"gallery keys: {b}")
    print(f"gallery keys: {'all cases pass' if not bad else f'{len(bad)} failed'}")
    return 1 if bad else 0


if __name__ == "__main__":
    main()
