#!/usr/bin/env bash
# Install ffmpeg with apt on a CI runner, with a time limit and one retry
# (#527). On Ubuntu runners the step takes 15 s at the median, but the
# Azure mirror sometimes serves packages at tens of kB/s and the step took
# up to 34 minutes (docs/benchmarks.md, "apt").
#
# Only the network part is timed: `apt-get update` and the download
# (`install --download-only`), which can be killed at any point and leave
# nothing half done (on a runner a partial .deb resumes on the retry). The
# update runs again on the retry: an update can exit 0 with lists missing,
# and then the download finds no package (#547). The install
# itself, dpkg working from the downloaded files, is never killed: a dpkg
# stopped half way would leave the system for the next step to trip on.
# An attempt that runs out of time or fails is retried once; a second
# failure fails the step; when the last attempt ran out of time the error
# starts "install timed out:", which ci-rerun.yml reads as a reason to
# rerun the run once (#547). Runs as root (a container) or through sudo.
#
#   bash scripts/ci_install_ffmpeg.sh
#
# APT_UPDATE_SECONDS and APT_DOWNLOAD_SECONDS change the limits (90 and
# 240 by default).
set -uo pipefail

update_s=${APT_UPDATE_SECONDS:-90}
download_s=${APT_DOWNLOAD_SECONDS:-240}
packages=(ffmpeg)
sudo=()
[ "$(id -u)" = 0 ] || sudo=(sudo)
apt=(apt-get -q -o Dpkg::Use-Pty=0)

fetch() {
  "${sudo[@]}" env DEBIAN_FRONTEND=noninteractive \
    timeout -k 10 "$update_s" "${apt[@]}" update || return
  "${sudo[@]}" env DEBIAN_FRONTEND=noninteractive \
    timeout -k 10 "$download_s" "${apt[@]}" install -y --no-install-recommends --download-only \
    "${packages[@]}"
}

rc=1
for attempt in 1 2; do
  start=$SECONDS
  fetch
  rc=$?
  if [ "$rc" = 0 ]; then
    echo "ffmpeg: fetched in $((SECONDS - start)) s (attempt $attempt)"
    "${sudo[@]}" env DEBIAN_FRONTEND=noninteractive \
      "${apt[@]}" install -y --no-install-recommends "${packages[@]}" || exit 1
    ffmpeg -version | head -1
    exit 0
  fi
  echo "::warning::apt could not fetch ffmpeg (attempt $attempt, $((SECONDS - start)) s, exit $rc; limits ${update_s} s update, ${download_s} s download)"
done
# Ran out of time: timeout's 124, or 137 when it had to kill (-k).
if [ "$rc" = 124 ] || [ "$rc" = 137 ]; then
  echo "::error::install timed out: apt could not fetch ffmpeg in two attempts, the last out of time"
else
  echo "::error::apt could not fetch ffmpeg after two attempts"
fi
exit 1
