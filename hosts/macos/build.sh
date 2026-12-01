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
(cd "$here/menubar" && swift build -c release)

if [ "${1:-}" = "test" ]; then
  (cd "$here/menubar" && swift test)
  "$here/menubar/.build/release/psanim-menubar" "$here/examples/selftest.json" \
    --render-once "$root/target/menubar-selftest"
fi
