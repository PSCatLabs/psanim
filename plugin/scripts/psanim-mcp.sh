#!/bin/sh
# psanim plugin launcher: runs `psanim mcp` for Claude Code and Codex,
# downloading psanim first if it is missing. No Rust needed. Modelled on
# PSCat's pscat-mcp.sh.
#
#   sh psanim-mcp.sh [launcher args]   find or download psanim, exec `psanim mcp`
#   sh psanim-mcp.sh --locate          find or download psanim, print its path
#   sh psanim-mcp.sh --hook            SessionStart hook: report, never download
#
# Lookup, in order: $PSANIM_MCP_BIN (a psanim binary; accepted whatever its
# version, as long as it has the `mcp` command), then psanim on PATH,
# ~/.cargo/bin, /opt/homebrew/bin, /usr/local/bin, each accepted only if
# `psanim mcp --version` works and is at least the pinned release's version
# (../psanim-release, pre-release suffix dropped). Then the cached copy of
# the pinned release. Otherwise download that release's archive for this
# platform from GitHub, check it against the release's SHA256SUMS, unpack it
# into the cache and run it from there. If the download fails, an older
# psanim that has `mcp` is used, with a warning.
#
# Prebuilt archives exist for macOS on Apple silicon (aarch64-apple-darwin)
# and Linux on x86_64 with glibc 2.28 or newer (x86_64-unknown-linux-gnu).
# Anywhere else (an Intel Mac, Linux on arm64, a musl Linux such as Alpine,
# BSD) nothing is downloaded: install psanim from source and put it on PATH.
#
# Cache: $PSANIM_CACHE_DIR, else ~/Library/Caches/psanim/plugin (macOS) or
# ${XDG_CACHE_HOME:-~/.cache}/psanim/plugin. $PSANIM_RELEASE_BASE_URL replaces
# https://github.com/PSCatLabs/psanim/releases/download (the tests use file://).
#
# stdout is the MCP channel: everything this script says goes to stderr,
# except --locate's path and --hook's JSON.
set -u

REPO_URL=https://github.com/PSCatLabs/psanim
HERE=$(cd "$(dirname "$0")" 2>/dev/null && pwd -P) || HERE=.
PLUGIN_DIR=$(dirname "$HERE")

say() { printf 'psanim plugin: %s\n' "$*" >&2; }
die() { say "$*"; exit 1; }

[ -n "${PSANIM_PLUGIN_LAUNCHER:-}" ] && die "PSANIM_MCP_BIN must name the psanim binary, not this launcher"
PSANIM_PLUGIN_LAUNCHER=1
export PSANIM_PLUGIN_LAUNCHER

# --- the pinned release ------------------------------------------------------
TAG=
[ -r "$PLUGIN_DIR/psanim-release" ] && TAG=$(sed -n '/^[[:space:]]*#/d; s/[[:space:]]//g; /./{p;q;}' "$PLUGIN_DIR/psanim-release")
case "$TAG" in
  v[0-9]*.[0-9]*.[0-9]*) ;;
  *) TAG= ;;
esac
MIN_VERSION=$(printf '%s\n' "${TAG#v}" | sed 's/[-+].*//')
BASE_URL=${PSANIM_RELEASE_BASE_URL:-$REPO_URL/releases/download}
BASE_URL=${BASE_URL%/}

# --- platform ----------------------------------------------------------------
OS=$(uname -s 2>/dev/null)
ARCH=$(uname -m 2>/dev/null)
case "$ARCH" in
  arm64|aarch64) ARCH=aarch64 ;;
  x86_64|amd64) ARCH=x86_64 ;;
esac
TRIPLE=
WHY_NONE="there is no prebuilt psanim for $OS $ARCH"
case "$OS" in
  Darwin)
    # A Rosetta (x86_64) shell on Apple silicon still gets the native build.
    [ "$ARCH" = x86_64 ] && [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] && ARCH=aarch64
    [ "$ARCH" = aarch64 ] && TRIPLE=aarch64-apple-darwin ;;
  Linux)
    if [ "$ARCH" = x86_64 ]; then
      if ls /lib/ld-musl-* >/dev/null 2>&1 || ldd --version 2>&1 | grep -qi musl; then
        WHY_NONE="the prebuilt Linux psanim needs glibc, and this Linux uses musl"
      else
        TRIPLE=x86_64-unknown-linux-gnu
      fi
    fi ;;
esac

if [ -n "${PSANIM_CACHE_DIR:-}" ]; then
  CACHE=$PSANIM_CACHE_DIR
elif [ "$OS" = Darwin ]; then
  CACHE=${HOME:-/tmp}/Library/Caches/psanim/plugin
else
  CACHE=${XDG_CACHE_HOME:-${HOME:-/tmp}/.cache}/psanim/plugin
fi
case "$CACHE" in /*) ;; *) CACHE=$PWD/$CACHE ;; esac
while :; do case "$CACHE" in */) CACHE=${CACHE%/} ;; *) break ;; esac; done

# --- version check -------------------------------------------------------------
# version_ok A B: true if version A (X.Y.Z, any suffix ignored) >= B.
version_ok() {
  [ -z "$2" ] && return 0
  printf '%s\n%s\n' "$1" "$2" | sed 's/[-+].*//' | awk -F. '
    NR == 1 { for (i = 1; i <= 3; i++) a[i] = $i + 0 }
    NR == 2 { for (i = 1; i <= 3; i++) b[i] = $i + 0 }
    END {
      for (i = 1; i <= 3; i++) {
        if (a[i] > b[i]) exit 0
        if (a[i] < b[i]) exit 1
      }
      exit 0
    }'
}

# mcp_version BIN: the version `BIN mcp --version` prints, or nothing (a
# psanim from before the MCP server, or not a psanim at all).
mcp_version() {
  "$1" mcp --version </dev/null 2>/dev/null | sed -n 's/^psanim-mcp \([0-9][0-9.]*[^ ]*\).*/\1/p' | head -n 1
}

FOUND=
FOUND_HOW=
OLD_SEEN=   # a psanim without mcp, or older than the pin: for the messages
OLD_OK=     # an older psanim that has mcp: the fallback when offline
try_candidate() { # try_candidate PATH HOW
  [ -n "$FOUND" ] && return 0
  [ -f "$1" ] && [ -x "$1" ] || return 1
  v=$(mcp_version "$1")
  if [ -z "$v" ]; then
    OLD_SEEN="$1 (no mcp command: older than psanim 0.3.0)"
    return 1
  fi
  if [ "$2" != PSANIM_MCP_BIN ] && ! version_ok "$v" "$MIN_VERSION"; then
    OLD_SEEN="$1 (psanim $v)"
    [ -z "$OLD_OK" ] && OLD_OK=$1
    return 1
  fi
  FOUND=$1
  FOUND_HOW=$2
}

cached_bin() {
  [ -n "$TAG" ] && [ -n "$TRIPLE" ] && [ -x "$CACHE/$TAG/$TRIPLE/psanim" ] &&
    printf '%s\n' "$CACHE/$TAG/$TRIPLE/psanim"
}

lookup() {
  FOUND=
  [ -n "${PSANIM_MCP_BIN:-}" ] && try_candidate "$PSANIM_MCP_BIN" PSANIM_MCP_BIN
  p=$(command -v psanim 2>/dev/null) && try_candidate "$p" PATH
  for d in "${HOME:-/nonexistent}/.cargo/bin" /opt/homebrew/bin /usr/local/bin; do
    try_candidate "$d/psanim" "$d"
  done
  if [ -z "$FOUND" ] && b=$(cached_bin); then
    FOUND=$b
    FOUND_HOW=cache
  fi
  [ -n "$FOUND" ]
}

# --- download and install ------------------------------------------------------
# HTTP_ERROR is set when the server answered with an error status (the
# release or the file is missing), as opposed to no answer at all. curl's
# own exit status for that varies by version (22, or 56 after retries), so
# the status code decides.
HTTP_ERROR=
fetch() { # fetch URL FILE
  HTTP_ERROR=
  if command -v curl >/dev/null 2>&1; then
    code=$(curl -sSL --retry 2 --connect-timeout 20 -o "$2" -w '%{http_code}' "$1")
    rc=$?
    case "$code" in
      2??|000) ;;
      *) HTTP_ERROR=$code; rc=22 ;;
    esac
    # file:// (the tests): a missing file is curl's 37.
    [ "$rc" = 37 ] && HTTP_ERROR=404
    return $rc
  elif command -v wget >/dev/null 2>&1; then
    wget -q -T 20 -O "$2" "$1"
    rc=$?
    [ "$rc" = 8 ] && HTTP_ERROR=error
    return $rc
  else
    say "neither curl nor wget is installed, so psanim cannot be downloaded"
    return 1
  fi
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | awk '{print $1}'
  elif command -v openssl >/dev/null 2>&1; then openssl dgst -sha256 -r "$1" | awk '{print $1}'
  else return 1
  fi
}

source_help() {
  say "install psanim yourself instead: build it from $REPO_URL (cargo build --release -p psanim-cli) and put target/release/psanim on PATH, or set PSANIM_MCP_BIN to it; then restart your agent"
}

WORK=
LOCK=
cleanup() {
  [ -n "$WORK" ] && rm -rf "$WORK"
  [ -n "$LOCK" ] && rm -rf "$LOCK"
  WORK=
  LOCK=
}

# One download at a time; the publish step is safe without it.
take_lock() {
  LOCK=$CACHE/.lock-$TAG-$TRIPLE
  waited=0
  while ! mkdir "$LOCK" 2>/dev/null; do
    [ -n "$(cached_bin)" ] && { LOCK=; return 0; }
    pid=$(cat "$LOCK/pid" 2>/dev/null)
    if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
      say "removing a stale download lock (process $pid is gone)"
      rm -rf "$LOCK"
      continue
    fi
    [ "$waited" = 0 ] && say "another psanim download is running; waiting for it"
    waited=$((waited + 1))
    [ "$waited" -ge 600 ] && { say "gave up waiting for the download lock $LOCK"; LOCK=; return 1; }
    sleep 1
  done
  echo $$ > "$LOCK/pid"
}

install() {
  [ -n "$TRIPLE" ] || { say "$WHY_NONE"; source_help; return 1; }
  [ -n "$TAG" ] || { say "no release pinned in $PLUGIN_DIR/psanim-release"; source_help; return 1; }
  mkdir -p "$CACHE/$TAG" || { say "cannot create the cache directory $CACHE/$TAG"; return 1; }
  trap 'cleanup; exit 1' INT TERM HUP
  take_lock || return 1
  if [ -n "$(cached_bin)" ]; then cleanup; return 0; fi
  find "$CACHE/$TAG" -maxdepth 1 -name '.dl.*' ! -name '*.d' -mmin +60 -exec rm -rf {} + 2>/dev/null

  WORK=$(mktemp -d "$CACHE/$TAG/.dl.XXXXXX") || { say "cannot create a temporary directory in $CACHE/$TAG"; cleanup; return 1; }
  sums_url=$BASE_URL/$TAG/SHA256SUMS
  if ! fetch "$sums_url" "$WORK/SHA256SUMS"; then
    say "could not download $sums_url${HTTP_ERROR:+ (HTTP $HTTP_ERROR)}"
    if [ -n "$HTTP_ERROR" ]; then
      say "release $TAG has no SHA256SUMS there: it is not published yet (or is a draft), or the tag in $PLUGIN_DIR/psanim-release is wrong"
    else
      say "this computer seems to be offline (or GitHub is unreachable); connect and restart your agent"
    fi
    source_help
    cleanup
    return 1
  fi
  want_name=psanim-${TAG#v}-$TRIPLE.tar.gz
  want=$(awk -v n="$want_name" '{ f = $2; sub(/^\*/, "", f); if (f == n) { print $1; exit } }' "$WORK/SHA256SUMS")
  [ -n "$want" ] || { say "release $TAG lists no $want_name in its SHA256SUMS"; source_help; cleanup; return 1; }
  url=$BASE_URL/$TAG/$want_name
  say "downloading $want_name from $BASE_URL/$TAG; this happens once"
  if ! fetch "$url" "$WORK/$want_name"; then
    say "could not download $url (offline, or GitHub is unreachable); connect and restart your agent"
    source_help
    cleanup
    return 1
  fi
  got=$(sha256_of "$WORK/$want_name") || { say "no sha256sum, shasum or openssl to check the download with"; cleanup; return 1; }
  if [ "$got" != "$want" ]; then
    say "checksum mismatch for $want_name: SHA256SUMS says $want, the download is $got; not installing it"
    cleanup
    return 1
  fi
  { mkdir "$WORK/x" && tar -xzf "$WORK/$want_name" -C "$WORK/x"; } || { say "could not unpack $want_name"; cleanup; return 1; }
  rm -f "$WORK/$want_name"
  bundle=${want_name%.tar.gz}
  [ -x "$WORK/x/$bundle/psanim" ] || { say "$want_name holds no $bundle/psanim"; cleanup; return 1; }
  if [ -z "$(mcp_version "$WORK/x/$bundle/psanim")" ]; then
    if [ "$OS" = Linux ]; then
      say "the downloaded psanim does not run here (it needs glibc 2.28 or newer: $(ldd --version 2>&1 | head -n 1)), or release $TAG predates the MCP server"
    else
      say "the downloaded psanim does not run here, or release $TAG predates the MCP server"
    fi
    source_help
    cleanup
    return 1
  fi
  # Publish with one symlink: `ln -sn` fails if the name exists, so two
  # racing installers cannot both win, and a reader sees a whole bundle.
  keep=$(basename "$WORK")
  mv "$WORK/x" "$CACHE/$TAG/$keep.d" || { say "could not move the bundle into $CACHE/$TAG"; cleanup; return 1; }
  if ln -sn "$keep.d/$bundle" "$CACHE/$TAG/$TRIPLE" 2>/dev/null; then
    say "installed psanim $TAG in $CACHE/$TAG/$TRIPLE"
  else
    rm -rf "$CACHE/$TAG/$keep.d"
  fi
  cleanup
  trap - INT TERM HUP
  [ -n "$(cached_bin)" ]
}

ensure() {
  lookup && return 0
  [ -n "$OLD_SEEN" ] && say "ignoring $OLD_SEEN: this plugin wants psanim $MIN_VERSION or newer"
  if install && lookup; then return 0; fi
  if [ -n "$OLD_OK" ]; then
    FOUND=$OLD_OK
    FOUND_HOW=older
    say "using the older $OLD_OK instead; some tools may be missing"
    return 0
  fi
  return 1
}

# --- SessionStart hook -----------------------------------------------------------
json_str() {
  printf '"%s"' "$(printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g' | tr '\n\t' '  ')"
}

hook() {
  if lookup; then
    exit 0 # found: nothing to say
  fi
  if [ -z "$TRIPLE" ]; then
    msg="psanim plugin: psanim is not installed, and $WHY_NONE, so the psanim MCP tools will not start. Build psanim from $REPO_URL, put it on PATH (or set PSANIM_MCP_BIN), and restart your agent."
  else
    msg="psanim plugin: psanim is not installed yet. The psanim MCP server downloads release ${TAG:-?} (checked against its SHA256SUMS) from $REPO_URL the first time it starts, into $CACHE. If the psanim tools do not appear, check the connection and restart."
    [ -n "$OLD_SEEN" ] && msg="$msg (Found $OLD_SEEN, older than the $MIN_VERSION this plugin wants.)"
  fi
  printf '{"systemMessage": %s, "hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": %s}}\n' \
    "$(json_str "$msg")" "$(json_str "$msg")"
  exit 0
}

# --- output root and read roots --------------------------------------------------
# Where out_path may write, chosen here and never by a tool call. Hosts start
# the server in different places (Claude Code in the project, Codex inside
# the installed plugin), so the first usable of:
#   1. --plugin-out-root=DIR: Claude Code's `output_dir` plugin option;
#   2. `out-root = DIR` in ~/.config/psanim/plugin.conf (every host; the only
#      way under Codex, which passes a plugin's server no arguments);
#   3. --plugin-project-dir=DIR: the project Claude Code names;
#   4. the working directory;
#   5. renders/ in psanim's per-user data directory, created if need be.
# Usable: an absolute path (or ~/...) to an existing directory that is not /
# and not inside this plugin. The output root is also the first read root;
# `allow-read = DIR` lines in the same file add more.
CONF_FILE=${XDG_CONFIG_HOME:-${HOME:-/nonexistent}/.config}/psanim/plugin.conf

usable_root() { # usable_root VALUE [WHAT]
  v=$1
  # shellcheck disable=SC2016,SC2088
  case "$v" in
    ''|*'${'*) return 1 ;;
    '~') v=${HOME:-} ;;
    '~/'*) v=${HOME:-}/${v#'~/'} ;;
  esac
  why=
  case "$v" in
    /*) d=$(cd "$v" 2>/dev/null && pwd -P) || why="not an existing directory" ;;
    *) why="not an absolute path" ;;
  esac
  if [ -z "$why" ]; then
    if [ "$d" = / ]; then
      why="the filesystem root"
    else
      case "$d/" in "$PLUGIN_DIR"/*) why="inside the plugin's own directory" ;; esac
    fi
  fi
  if [ -n "$why" ]; then
    [ -n "${2:-}" ] && say "ignoring $2 $1: $why"
    return 1
  fi
  printf '%s\n' "$d"
}

conf_values() { # conf_values KEY: each value of `KEY = VALUE` lines
  [ -r "$CONF_FILE" ] || return 0
  sed -n "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*//p" "$CONF_FILE" |
    sed 's/[[:space:]]*$//; s/^"\(.*\)"$/\1/'
}

default_root() {
  [ -n "${HOME:-}" ] || return 1
  if [ "$OS" = Darwin ]; then
    d="$HOME/Library/Application Support/psanim/renders"
  else
    d=${XDG_DATA_HOME:-$HOME/.local/share}/psanim/renders
  fi
  mkdir -p "$d" 2>/dev/null || { say "cannot create $d for renders"; return 1; }
  usable_root "$d" "the default output directory"
}

OUT_ROOT=
choose_out_root() {
  OUT_ROOT=$(usable_root "$PLUGIN_OUT_ROOT" "the plugin's output_dir setting") && return 0
  OUT_ROOT=$(usable_root "$(conf_values out-root | tail -n 1)" "out-root in $CONF_FILE") && return 0
  OUT_ROOT=$(usable_root "$PLUGIN_PROJECT_DIR") && return 0
  OUT_ROOT=$(usable_root "$(pwd)") && return 0
  OUT_ROOT=$(default_root) && return 0
  OUT_ROOT=
}

case "${1:-}" in
  --hook) hook ;;
  --locate)
    ensure || exit 1
    printf '%s\n' "$FOUND"
    exit 0 ;;
esac

PLUGIN_OUT_ROOT=
PLUGIN_PROJECT_DIR=
n=$#
while [ "$n" -gt 0 ]; do
  a=$1
  shift
  n=$((n - 1))
  case "$a" in
    --plugin-out-root=*) PLUGIN_OUT_ROOT=${a#*=} ;;
    --plugin-project-dir=*) PLUGIN_PROJECT_DIR=${a#*=} ;;
    *) set -- "$@" "$a" ;;
  esac
done

if ! ensure; then
  say "psanim is not available, so the psanim tools cannot start"
  exit 1
fi
[ "$FOUND_HOW" = cache ] || say "using $FOUND"

choose_out_root
if [ -n "$OUT_ROOT" ]; then
  set -- --out-root "$OUT_ROOT" "$@"
else
  say "no usable output directory, so out_path is off; set out-root in $CONF_FILE"
  case "$FOUND" in /*) ;; *) FOUND=$(pwd)/$FOUND ;; esac
  cd / || exit 1 # the server turns out_path off when started in /
fi
# Extra read roots from the config file, one `allow-read = DIR` line each.
EXTRA=$(conf_values allow-read)
if [ -n "$EXTRA" ]; then
  OLDIFS=$IFS
  IFS='
'
  for r in $EXTRA; do
    if d=$(usable_root "$r" "allow-read in $CONF_FILE"); then
      set -- "$@" --allow-read "$d"
    fi
  done
  IFS=$OLDIFS
fi
unset PSANIM_PLUGIN_LAUNCHER
exec "$FOUND" mcp "$@"
