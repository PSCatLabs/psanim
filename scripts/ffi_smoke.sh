#!/usr/bin/env bash
# Build the native static library (crates/psanim-ffi), compile the C smoke
# test against its header, and run it. CI runs this on Linux and macOS;
# scripts/ffi_smoke.ps1 does the same with MSVC on Windows.
#
#   scripts/ffi_smoke.sh              the smoke test
#   scripts/ffi_smoke.sh bench 300    time per frame of the digital clock
#                                     at 44 px high, through the library
#
# Run it after `cargo test`, not alongside it: both use target/release.
set -euo pipefail
cd "$(dirname "$0")/.."

# rustc prints the system libraries a static library needs only when it
# compiles the crate; the extra flag makes sure it does.
libs=$(cargo rustc --release -p psanim-ffi --lib -- --print native-static-libs 2>&1 |
  sed -n 's/.*native-static-libs: //p' | tail -n 1)
if [ -z "$libs" ]; then
  case "$(uname -s)" in
    Darwin) libs="-lSystem -lc -lm" ;;
    *) libs="-lgcc_s -lutil -lrt -lpthread -lm -ldl -lc" ;;
  esac
fi

out=target/ffi-smoke
mkdir -p "$out"
cc -std=c11 -D_POSIX_C_SOURCE=200809L -Wall -Wextra -Werror -O2 \
  -I crates/psanim-ffi/include \
  crates/psanim-ffi/tests/smoke.c target/release/libpsanim_ffi.a $libs \
  -o "$out/smoke"
"$out/smoke" "$@"
