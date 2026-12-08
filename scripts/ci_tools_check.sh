#!/usr/bin/env bash
# Fail unless the tools the test suite needs are here: ffmpeg and ffprobe
# with the encoders the renders use (H.264, VP9, GIF; AAC and Opus for a
# soundtrack), and node. The tests that need them pass by skipping when
# they are missing, so a CI job that ran without them would claim what it
# did not test (#2). CI runs this before the tests on macOS and Windows.
set -euo pipefail

ffmpeg -hide_banner -version | sed -n 1p
ffprobe -hide_banner -version | sed -n 1p
node --version

encoders=$(ffmpeg -hide_banner -encoders)
missing=
for e in libx264 libvpx-vp9 gif aac libopus; do
  grep -Eq "^ [A-Z.]{6} $e( |$)" <<<"$encoders" || missing="$missing $e"
done
if [ -n "$missing" ]; then
  echo "ffmpeg lacks encoders the tests use:$missing" >&2
  exit 1
fi
echo "ffmpeg encoders: libx264 libvpx-vp9 gif aac libopus"
