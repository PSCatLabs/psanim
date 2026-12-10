#!/usr/bin/env bash
# Install Playwright's browsers and their system libraries on a CI runner,
# with time limits and one retry (#547), as scripts/ci_install_ffmpeg.sh
# installs ffmpeg (#527). `playwright install --with-deps` took 23 s at the
# median over a week, but once it ran until the job's 30-minute limit: the
# Azure Ubuntu mirror served the system libraries at tens of kB/s
# (docs/benchmarks.md, "apt").
#
# Three parts:
# 1. The system packages, from Playwright's own list for this Ubuntu
#    release: its `install-deps --dry-run` asks apt-get to simulate
#    installing them, and a stand-in apt-get first on PATH writes their
#    names down instead. No list (a Playwright that no longer asks that
#    way) fails the step.
# 2. Those packages through apt, as the ffmpeg script does: `apt-get
#    update` and the download (`install --download-only`) are timed and can
#    be killed at any point; dpkg's install from the downloaded files is
#    never killed, and an update that succeeded is not run again.
# 3. The browsers (`playwright install`, a no-op when the cache restored
#    them), timed.
# An attempt that runs out of time or fails is tried once more; a second
# failure fails the step. When the last attempt ran out of time the error
# starts "install timed out:", which ci-rerun.yml reads as a reason to rerun
# the run once. A fetch of the system packages that failed fast on a runner
# whose apt reads no Ubuntu archive (only packages.microsoft.com: runs
# 48464197344 and 48518305039, #551) is not retried, since a retry here reads
# the same sources: the step fails at once with an error that starts "no
# Ubuntu apt sources:", which ci-rerun.yml also reruns once.
#
#   PLAYWRIGHT_DIR=<the playwright package> bash scripts/ci_install_playwright.sh chromium webkit
#
# APT_UPDATE_SECONDS, APT_DOWNLOAD_SECONDS and BROWSER_DOWNLOAD_SECONDS
# change the limits (60, 240 and 150 by default; at most about 15 minutes
# in all, under the step's own limit in ci.yml).
set -uo pipefail

cli="${PLAYWRIGHT_DIR:?PLAYWRIGHT_DIR names the playwright package}/cli.js"
[ "$#" -gt 0 ] || { echo "usage: $0 BROWSER..." >&2; exit 2; }
browsers=("$@")
update_s=${APT_UPDATE_SECONDS:-60}
download_s=${APT_DOWNLOAD_SECONDS:-240}
browsers_s=${BROWSER_DOWNLOAD_SECONDS:-150}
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

# 1. The package list.
fake=$(mktemp -d)
trap 'rm -rf "$fake"' EXIT
cat > "$fake/apt-get" <<'EOF'
#!/bin/sh
# Stand-in for `apt-get install -s --no-install-recommends PACKAGE...`.
[ "$1" = install ] && [ "$2" = -s ] || { echo "unexpected apt-get call: $*" >&2; exit 1; }
shift 2
for a in "$@"; do
  case $a in -*) ;; *) echo "$a" ;; esac
done > "$PACKAGE_LIST"
EOF
chmod +x "$fake/apt-get"
if ! PACKAGE_LIST="$fake/packages" PATH="$fake:$PATH" \
    node "$cli" install-deps --dry-run "${browsers[@]}" > "$fake/dry-run.log" 2>&1; then
  cat "$fake/dry-run.log"
  echo "::error::playwright install-deps --dry-run failed"
  exit 1
fi
packages=()
[ -f "$fake/packages" ] && while IFS= read -r p; do [ -n "$p" ] && packages+=("$p"); done < "$fake/packages"
if [ "${#packages[@]}" = 0 ]; then
  cat "$fake/dry-run.log"
  echo "::error::Playwright named no system packages for ${browsers[*]} (did its dry run change?)"
  exit 1
fi
echo "Playwright ${PLAYWRIGHT_VERSION:-} asks for ${#packages[@]} system packages for ${browsers[*]}"

# A command with a time limit, through sudo when not root.
apt_timed() {
  local s=$1
  shift
  "${sudo[@]}" env DEBIAN_FRONTEND=noninteractive timeout -k 10 "$s" "${apt[@]}" "$@"
}

# 2. The system packages.
updated=
fetch() {
  if [ -z "$updated" ]; then
    apt_timed "$update_s" update || return
    updated=1
  fi
  apt_timed "$download_s" install -y --no-install-recommends --download-only "${packages[@]}"
}
rc=1
for attempt in 1 2; do
  start=$SECONDS
  fetch
  rc=$?
  if [ "$rc" = 0 ]; then
    echo "system packages: fetched in $((SECONDS - start)) s (attempt $attempt)"
    break
  fi
  echo "::warning::apt could not fetch the browsers' system packages (attempt $attempt, $((SECONDS - start)) s, exit $rc; limits ${update_s} s update, ${download_s} s download)"
  if [ -n "$updated" ] && ! timed_out "$rc" && no_ubuntu_sources; then
    echo "apt's source lists:" /etc/apt/sources.list /etc/apt/sources.list.d/*
    echo "::error::no Ubuntu apt sources: apt on this runner reads no Ubuntu archive, so it finds none of the browsers' system packages; not retried on this runner"
    exit 1
  fi
done
if [ "$rc" != 0 ]; then
  if timed_out "$rc"; then
    echo "::error::install timed out: apt could not fetch the browsers' system packages in two attempts, the last out of time"
  else
    echo "::error::apt could not fetch the browsers' system packages after two attempts"
  fi
  exit 1
fi
start=$SECONDS
"${sudo[@]}" env DEBIAN_FRONTEND=noninteractive \
  "${apt[@]}" install -y --no-install-recommends "${packages[@]}" || exit 1
echo "system packages: installed in $((SECONDS - start)) s"

# 3. The browsers. Without --foreground, timeout signals the whole process
# group, so Playwright's download child goes with it.
for attempt in 1 2; do
  start=$SECONDS
  timeout -k 10 "$browsers_s" node "$cli" install "${browsers[@]}"
  rc=$?
  if [ "$rc" = 0 ]; then
    echo "browsers: ready in $((SECONDS - start)) s (attempt $attempt)"
    exit 0
  fi
  echo "::warning::Playwright could not install ${browsers[*]} (attempt $attempt, $((SECONDS - start)) s, exit $rc; limit ${browsers_s} s)"
done
if timed_out "$rc"; then
  echo "::error::install timed out: Playwright could not download ${browsers[*]} in two attempts, the last out of time"
else
  echo "::error::Playwright could not install ${browsers[*]} after two attempts"
fi
exit 1
