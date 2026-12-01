#!/usr/bin/env bash
# Build the menu-bar host: the static library with cargo, then the Swift
# package with SwiftPM (no Xcode needed). The binary is
# hosts/macos/menubar/.build/release/psanim-menubar.
#
#   hosts/macos/build.sh           build
#   hosts/macos/build.sh test      build, run the Swift tests, and render
#                                  every widget of examples/selftest.json
#                                  once to target/menubar-selftest/
#
# Run it after `cargo test`, not alongside it: both use target/release.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"

(cd "$root" && cargo build --release -p psanim-ffi)
# SwiftPM does not see the library (an unsafeFlags input) change, so a
# newer library would not be relinked: touch a source to make it relink.
bin="$here/menubar/.build/release/psanim-menubar"
if [ -e "$bin" ] && [ "$root/target/release/libpsanim_ffi.a" -nt "$bin" ]; then
  touch "$here/menubar/Sources/psanim-menubar/main.swift"
fi
(cd "$here/menubar" && swift build -c release)

if [ "${1:-}" = "test" ]; then
  # The Swift 6.4 command-line tools sometimes fail an incremental test
  # build with "plugin for module 'TestingMacros' not found"; a clean
  # build passes. Retry once from clean when that is the failure.
  log=$(mktemp)
  if ! (cd "$here/menubar" && swift test 2>&1 | tee "$log"; exit "${PIPESTATUS[0]}"); then
    if grep -q "TestingMacros" "$log"; then
      echo "build.sh: retrying swift test from a clean build (TestingMacros not found)" >&2
      rm -rf "$here/menubar/.build"
      (cd "$here/menubar" && swift build -c release && swift test)
    else
      rm -f "$log"
      exit 1
    fi
  fi
  rm -f "$log"
  "$here/menubar/.build/release/psanim-menubar" "$here/examples/selftest.json" \
    --render-once "$root/target/menubar-selftest"
fi
