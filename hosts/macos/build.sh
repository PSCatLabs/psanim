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
# swift runs from the repository root with --package-path, never from
# inside hosts/macos/: with the Swift 6.4 command-line tools, a cold
# build started from a directory under one named `macos` fails its tests
# with "plugin for module 'TestingMacros' not found".
pkg="hosts/macos/menubar"
(cd "$root" && swift build -c release --package-path "$pkg")

if [ "${1:-}" = "test" ]; then
  (cd "$root" && swift test --package-path "$pkg")
  "$here/menubar/.build/release/psanim-menubar" "$here/examples/selftest.json" \
    --render-once "$root/target/menubar-selftest"
fi
