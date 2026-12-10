#!/usr/bin/env bash
# Install ffmpeg with apt on a CI runner, with a time limit and one retry
# (#527). On Ubuntu runners the step takes 15 s at the median, but the
# Azure mirror sometimes serves packages at tens of kB/s and the step took
# up to 34 minutes (docs/benchmarks.md, "apt").
#
# Only the network part is timed: `apt-get update` and the download
# (`install --download-only`), which can be killed at any point and leave
# nothing half done (on a runner a partial .deb resumes on the retry; an
# update that succeeded is not run again). The install
# itself, dpkg working from the downloaded files, is never killed: a dpkg
# stopped half way would leave the system for the next step to trip on.
# An attempt that runs out of time or fails is retried once; a second
# failure fails the step; when the last attempt ran out of time the error
# starts "install timed out:", which ci-rerun.yml reads as a reason to
# rerun the run once (#547). An attempt that failed fast on a runner whose
# apt reads no Ubuntu archive at all (only packages.microsoft.com: runs
# 48464197344 and 48518305039, #551) is not retried, since a retry here reads the same
# sources: the step fails at once with an error that starts "no Ubuntu apt
# sources:", which ci-rerun.yml also reruns once. Runs as root (a
# container) or through sudo.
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

# Ran out of time: timeout's 124, or 137 when it had to kill (-k).
timed_out() { [ "$1" = 124 ] || [ "$1" = 137 ]; }

# True when apt's package lists name no Ubuntu archive (a release whose
# origin is Ubuntu). Asked only after `apt-get update` succeeded and the
# download then failed fast, so a wrong answer cannot fail a good install;
# when apt-cache cannot say, false. Only on Ubuntu: release.yml runs the
# ffmpeg script in a Debian container too, whose archive is o=Debian.
# (OS_RELEASE: another os-release file, for scripts/ci_rerun_test.sh.)
no_ubuntu_sources() {
  local policy
  grep -qx 'ID=ubuntu' "${OS_RELEASE:-/etc/os-release}" 2>/dev/null || return 1
  policy=$(apt-cache policy 2>/dev/null) || return 1
  ! grep -Eq '(^|[ ,])o=Ubuntu(,|$)' <<< "$policy"
}

updated=
fetch() {
  if [ -z "$updated" ]; then
    "${sudo[@]}" env DEBIAN_FRONTEND=noninteractive \
      timeout -k 10 "$update_s" "${apt[@]}" update || return
    updated=1
  fi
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
  if [ -n "$updated" ] && ! timed_out "$rc" && no_ubuntu_sources; then
    echo "apt's source lists:" /etc/apt/sources.list /etc/apt/sources.list.d/*
    echo "::error::no Ubuntu apt sources: apt on this runner reads no Ubuntu archive, so it finds no ffmpeg; not retried on this runner"
    exit 1
  fi
done
if timed_out "$rc"; then
  echo "::error::install timed out: apt could not fetch ffmpeg in two attempts, the last out of time"
else
  echo "::error::apt could not fetch ffmpeg after two attempts"
fi
exit 1
