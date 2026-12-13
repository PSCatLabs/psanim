#!/usr/bin/env bash
# Build the menu-bar host: the static library with cargo, then the Swift
# package with SwiftPM (no Xcode needed). The binary is
# hosts/macos/menubar/.build/release/psanim-menubar, and beside it the same
# binary in an ad-hoc signed app bundle, psanim-menubar.app (#677): opened
# with `open`, macOS asks for and records System Audio Recording for the app
# itself, not for the terminal (hosts/macos/README.md, "Build").
#
#   hosts/macos/build.sh           build
#   hosts/macos/build.sh test      build, write the audio fixture to
#                                  target/audio-fixture/, run the Swift
#                                  tests, and render every widget of
#                                  examples/selftest.json once to
#                                  target/menubar-selftest/, then check
#                                  the app bundle and run its binary's
#                                  self-test to target/menubar-selftest-app/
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

# The app bundle: the binary, and an Info.plist made from the one the binary
# embeds (one source for the usage strings) with a bundle's keys added.
# LSUIElement: no Dock icon, as the code's .accessory policy. Signed ad hoc,
# so its code hash, and with it a permission granted to it, may change with
# every build (README.md, "Build").
bundle_id="com.pscatlabs.psanim-menubar"
version="$(sed -n 's/^version = "\(.*\)"$/\1/p' "$root/Cargo.toml" | head -1)"
app="$here/menubar/.build/release/psanim-menubar.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp "$bin" "$app/Contents/MacOS/psanim-menubar"
plist="$app/Contents/Info.plist"
plutil -convert xml1 -o "$plist" "$here/menubar/Info.plist"
plutil -insert CFBundleIdentifier -string "$bundle_id" "$plist"
plutil -insert CFBundleExecutable -string psanim-menubar "$plist"
plutil -insert CFBundlePackageType -string APPL "$plist"
plutil -insert CFBundleInfoDictionaryVersion -string 6.0 "$plist"
plutil -insert CFBundleShortVersionString -string "${version:?no version in Cargo.toml}" "$plist"
plutil -insert CFBundleVersion -string "$version" "$plist"
plutil -insert LSMinimumSystemVersion -string 14.0 "$plist"
plutil -insert LSUIElement -bool true "$plist"
xattr -cr "$app"
codesign --force --sign - "$app"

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

  # The app bundle: a valid plist with the keys macOS reads for the prompt,
  # a valid signature, and its binary running the same self-test. Run
  # directly, not with `open` (CI has no login session to open it in).
  plutil -lint "$plist"
  for key in CFBundleIdentifier CFBundleExecutable NSAudioCaptureUsageDescription NSMicrophoneUsageDescription; do
    [ -n "$(plutil -extract "$key" raw -o - "$plist")" ] || { echo "build.sh: $plist has no $key" >&2; exit 1; }
  done
  [ "$(plutil -extract CFBundleIdentifier raw -o - "$plist")" = "$bundle_id" ]
  [ "$(plutil -extract LSUIElement raw -o - "$plist")" = true ]
  codesign --verify --strict --verbose=1 "$app"
  # Captured first: `grep -q` stopping early would fail the pipe (pipefail).
  signed="$(codesign -dv "$app" 2>&1)"
  grep -qx "Identifier=$bundle_id" <<<"$signed" \
    || { echo "build.sh: $app is not signed as $bundle_id" >&2; exit 1; }
  rm -rf "$root/target/menubar-selftest-app"
  "$app/Contents/MacOS/psanim-menubar" "$here/examples/selftest.json" \
    --render-once "$root/target/menubar-selftest-app"
fi
