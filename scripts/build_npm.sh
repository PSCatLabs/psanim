#!/usr/bin/env bash
# build_npm.sh: assemble the npm package (#205) in out/npm/package and,
# with --pack, `npm pack` it and check the tarball.
#
#   scripts/build_npm.sh                 # build the engine and stage the package
#   scripts/build_npm.sh --no-build      # stage with the web/psanim.wasm already built
#   scripts/build_npm.sh --pack DIR      # also write DIR/<name>-X.Y.Z.tgz and check it
#
# The package is flat: npm/ holds its own files (package.json, README.md,
# index.js, node.js and the declarations), web/ the engine's modules, copied
# as they are, and web/psanim.wasm the engine (scripts/build_wasm.sh).
# Flat, because player.js and widget.js find psanim.wasm and their Worker
# with `new URL("...", import.meta.url)`, which works from a CDN and which a
# bundler follows. Licence files come from the repository, and PSCat's (the
# engine compiles in its fonts, which have their own licences) from the
# pscat package cargo resolves, as the release archives do.
#
# The package name is the `name` in npm/package.json and nowhere else in
# this script or in release.yml; they read it from there.
#
# Checks with --pack: package.json's version is Cargo.toml's (they move in
# lockstep: scripts/release.sh), the tarball holds exactly the expected
# files, and it fits the size budget.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
SRC="$ROOT/npm"
STAGE="$ROOT/out/npm/package"

# Size budget (bytes). Measured 2026-12-10 (docs/RELEASING.md, "The npm
# package"): tarball 7.56 MB (7.21 MiB), unpacked 17.67 MB (16.86 MiB),
# almost all of it the engine (PSCat's fonts and libraries are compiled into
# the wasm). A breach means something new got embedded or the
# code grew a lot: decide on purpose, then raise it.
MAX_TARBALL=$((9 * 1024 * 1024))
MAX_UNPACKED=$((20 * 1024 * 1024))

BUILD=1
PACK_DIR=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --no-build) BUILD=0; shift ;;
    --pack) PACK_DIR="${2:?--pack needs a directory}"; shift 2 ;;
    -h|--help) sed -n '2,24p' "$0"; exit 0 ;;
    *) echo "build_npm.sh: unknown argument $1" >&2; exit 2 ;;
  esac
done

field() { node -e 'console.log(JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))[process.argv[2]])' "$SRC/package.json" "$1"; }
CARGO_VERSION=$(awk '/^\[workspace\.package\]/{p=1; next} /^\[/{p=0} p && /^version *=/{gsub(/.*= *"|".*/, ""); print; exit}' "$ROOT/Cargo.toml")
NPM_VERSION=$(field version)
if [[ "$CARGO_VERSION" != "$NPM_VERSION" ]]; then
  echo "build_npm.sh: npm/package.json is $NPM_VERSION, Cargo.toml is $CARGO_VERSION (they move in lockstep: scripts/release.sh)" >&2
  exit 1
fi

if [[ $BUILD -eq 1 ]]; then
  "$ROOT/scripts/build_wasm.sh"
fi
[[ -s "$ROOT/web/psanim.wasm" ]] || { echo "build_npm.sh: web/psanim.wasm is missing (scripts/build_wasm.sh)" >&2; exit 1; }

rm -rf "$STAGE"
mkdir -p "$STAGE/third-party/pscat"
cp "$SRC/package.json" "$SRC/README.md" "$SRC"/index.js "$SRC"/node.js "$SRC"/*.d.ts "$STAGE/"
cp "$ROOT"/web/*.js "$ROOT/web/psanim.wasm" "$STAGE/"
cp "$ROOT/LICENSE-MIT" "$ROOT/LICENSE-APACHE" "$STAGE/"
pscat=$(cd "$ROOT" && cargo metadata --format-version 1 --locked |
  node -e 'const m = JSON.parse(require("fs").readFileSync(0, "utf8")); const p = m.packages.find((p) => p.name === "pscat"); console.log(p.manifest_path.replace(/[\\/][^\\/]*$/, ""))')
# The crates.io package (#1) has no LICENSE-CC0 (PSCatLabs/pscat#1767), as in release.yml.
for f in LICENSE-MIT LICENSE-APACHE LICENSE-OFL THIRD_PARTY_NOTICES.md fonts/LICENSE licenses/assets.json; do
  cp "$pscat/$f" "$STAGE/third-party/pscat/$(echo "$f" | tr / -)"
done
echo "staged ${STAGE#"$ROOT"/}, version $NPM_VERSION"

[[ -n "$PACK_DIR" ]] || exit 0

mkdir -p "$PACK_DIR"
PACK_DIR=$(cd "$PACK_DIR" && pwd)
PACK_JSON=$(cd "$STAGE" && npm pack --json --pack-destination "$PACK_DIR")
python3 - "$PACK_JSON" "$PACK_DIR" "$MAX_TARBALL" "$MAX_UNPACKED" "$SRC" "$STAGE" <<'PY'
import json, os, sys
info = json.loads(sys.argv[1])[0]
pack_dir, max_tar, max_unpacked, src, stage = sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6]
expected = {
    "package.json", "README.md", "index.js", "node.js", "psanim.wasm", "LICENSE-MIT", "LICENSE-APACHE",
    *(f for f in os.listdir(src) if f.endswith(".d.ts")),
    *(f for f in os.listdir(os.path.join(src, "..", "web")) if f.endswith(".js")),
    *(f"third-party/pscat/{n}" for n in (
        "LICENSE-MIT", "LICENSE-APACHE", "LICENSE-OFL", "THIRD_PARTY_NOTICES.md",
        "fonts-LICENSE", "licenses-assets.json")),
}
got = {f["path"] for f in info["files"]}
problems = []
if got - expected:
    problems.append(f"unexpected files in the tarball: {sorted(got - expected)}")
if expected - got:
    problems.append(f"missing from the tarball: {sorted(expected - got)}")
tarball = os.path.join(pack_dir, info["filename"])
size = os.path.getsize(tarball)
if size > max_tar:
    problems.append(f"tarball is {size} bytes, over the {max_tar} budget")
if info["unpackedSize"] > max_unpacked:
    problems.append(f"unpacked size is {info['unpackedSize']} bytes, over the {max_unpacked} budget")
print(f"{tarball}: {size} bytes packed, {info['unpackedSize']} unpacked, {len(got)} files")
print(f"integrity {info['integrity']}")
if problems:
    for p in problems:
        print(f"build_npm.sh: {p}", file=sys.stderr)
    sys.exit(1)
PY
