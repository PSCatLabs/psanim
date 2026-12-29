#!/usr/bin/env bash
# Build the browser engine and put it beside the player: web/psanim.wasm, and
# in web/third-party/pscat/ the licences of what is compiled into it.
#   scripts/build_wasm.sh
# Needs the wasm32-unknown-unknown target (rustup target add wasm32-unknown-unknown).
# No wasm-bindgen or wasm-pack: the module exports a plain C ABI (crates/psanim-wasm).
set -euo pipefail
cd "$(dirname "$0")/.."
# 128-bit SIMD (#465): tiny-skia's pipelines use it, about a tenth off a
# pachinko frame with the pixels byte for byte the same (docs/benchmarks.md,
# "Pachinko in a browser"). A browser without wasm SIMD cannot compile the
# module; the CI browsers (Chromium, WebKit) have it. Added to RUSTFLAGS
# (which, when set, takes the place of any rustflags in a cargo config); with
# --target it does not reach build scripts. CARGO_ENCODED_RUSTFLAGS would take
# the place of RUSTFLAGS and drop the flag without a word, so it is refused.
if [[ -n "${CARGO_ENCODED_RUSTFLAGS:-}" ]]; then
  echo "build_wasm.sh: CARGO_ENCODED_RUSTFLAGS is set and would drop the SIMD flag; put the flags in RUSTFLAGS" >&2
  exit 1
fi
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-C target-feature=+simd128"
cargo build --profile wasm -p psanim-wasm --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/wasm/psanim_wasm.wasm web/psanim.wasm
# The fonts and assets PSCat compiles into the module carry their own licences:
# PSCat's notices go beside it, the files a release ships (release.yml), from the
# crate it was just built from. The site build copies them and stops without them.
pscat=$(cargo metadata --format-version 1 --locked | python3 -c '
import json, os, sys
print(os.path.dirname(next(p["manifest_path"] for p in json.load(sys.stdin)["packages"] if p["name"] == "pscat")))')
rm -rf web/third-party/pscat
mkdir -p web/third-party/pscat
for f in LICENSE-MIT LICENSE-APACHE LICENSE-OFL THIRD_PARTY_NOTICES.md fonts/LICENSE licenses/assets.json; do
  cp "$pscat/$f" "web/third-party/pscat/$(echo "$f" | tr / -)"
done
ls -l web/psanim.wasm | awk '{printf "web/psanim.wasm: %.1f MB", $5/1e6}'
printf ' (%.1f MB gzipped)\n' "$(gzip -9 -c web/psanim.wasm | wc -c | awk '{print $1/1e6}')"
