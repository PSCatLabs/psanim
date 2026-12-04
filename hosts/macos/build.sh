#!/usr/bin/env bash
# Build the menu-bar host: the static library with cargo, then the Swift
# package with SwiftPM (no Xcode needed). The binary is
# hosts/macos/menubar/.build/release/psanim-menubar.
#
#   hosts/macos/build.sh           build
#   hosts/macos/build.sh test      build, write the audio fixture to
#                                  target/audio-fixture/, run the Swift
#                                  tests, and render every widget of
#                                  examples/selftest.json once to
#                                  target/menubar-selftest/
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
pkg="hosts/macos/menubar"
(cd "$root" && swift build -c release --package-path "$pkg")

if [ "${1:-}" = "test" ]; then
  # The audio contract's fixture (docs/audio.md): the sweep and click files
  # and the reference producer's CSVs, which the Swift tests and the
  # self-test's visualizer read from target/audio-fixture.
  (cd "$root" && PSANIM_AUDIO_FIXTURE="$root/target/audio-fixture" \
    cargo test --release -p psanim --test audio a_sixteen_bar_movie_shows_the_sweep_moving_left_to_right)
  # With the Swift 6.4 command-line tools, the first `swift test` of this
  # package at a path where it was never built fails with "plugin for
  # module 'TestingMacros' not found"; later runs pass. Naming the
  # toolchain's Testing macro plugin directory makes the first run pass.
  plugins="$(dirname "$(xcrun --find swift 2>/dev/null || command -v swift)")/../lib/swift/host/plugins/testing"
  extra=()
  if [ -e "$plugins/libTestingMacros.dylib" ]; then
    extra=(-Xswiftc -plugin-path -Xswiftc "$plugins")
  fi
  (cd "$root" && swift test --package-path "$pkg" ${extra[@]+"${extra[@]}"})
  "$here/menubar/.build/release/psanim-menubar" "$here/examples/selftest.json" \
    --render-once "$root/target/menubar-selftest"
fi
