#!/usr/bin/env bash
# Render every gallery film, widget and visualizer (and the catalog sheet) with two psanim
# binaries and compare the frames, pixel by pixel. The identity check of
# docs/merge-checklist.md: "nothing moved" is every row identical, and a change that moves
# something shows which pieces, how many frames and how far.
#
#   scripts/compare_renders.sh OLD_BIN NEW_BIN [options] [PATTERN ...]
#
#   PATTERN        only the pieces whose name contains it (any of several). Names are
#                  gallery/NAME, widgets/NAME, widgets/visualizers/NAME and catalog/sheet:
#                  `gallery/` is the films, `visualizers/` the visualizers, `trailer` one film.
#   -j N           pieces rendered at once (default: half the cores). Each render is one
#                  thread, so N is also the CPU it takes; the two binaries run one after the other.
#   --fps N        render at N frames a second instead of the declared rate (fewer frames, faster;
#                  a stateful widget then steps at N, so compare like with like).
#   --scale F      pixels per canvas unit (0.5 is a quarter of the pixels).
#   --seconds S    how long each widget runs (default 40: widgets run for ever, and the
#                  visualizers' fixture is 38 s long). Films run their declared duration.
#   --keep DIR     keep the frames of every piece that differs, in DIR/NAME/{old,new}/.
#   --old-root DIR render OLD_BIN's side from this checkout of the old commit (`git worktree
#                  add DIR COMMIT`), not from this tree: a binary older than a source change
#                  (a new key a film uses) fails on this tree's films, and that row is FAILED.
#   --list         print the pieces, and stop.
#
# OLD_BIN is a frozen binary (CLAUDE.md, "Fresh-agent runs": copy one to out/bin/), never
# one that changes under the run. A piece is identical when every frame's pixels are; PNG
# files that differ only in how they are compressed count as identical. Frames are rendered
# to a temporary directory, removed on exit (and a piece's, as soon as it is compared).
#
# Which feed a widget is played with: a "% Signals: FILE.csv" line in its header (beside it,
# as for films), else the first matching line of WIDGET_SIGNALS below. A film that places
# other films says "% ReadRoot: ..", as build_gallery.sh reads it.
#
# Prints a table: frames compared, frames differing (or missing from one side), pixels
# differing (any channel), the largest difference in any channel, 0 to 255. Exit status:
# 0 every piece identical, 1 something differs, 2 a render failed or bad usage.
# Both binaries render this checkout's films and widgets: a change to a film or a widget is
# not measured by it (render the old sources with the old binary by hand).
# Needs python3 (standard library only). Not part of CI: it renders everything twice.
set -u

# Widgets that read host data, by path (from the repo root), and the recorded feed they are
# played with. "% Signals:" in a file wins over this table.
WIDGET_SIGNALS=(
  "widgets/pachinko.ps widgets/pachinko-session.csv"
  "widgets/abyss.ps widgets/abyss-session.csv"
  "widgets/visualizers/*.ps widgets/visualizers/fixture/music.csv"
)

self="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
root="$(cd "$(dirname "$0")/.." && pwd)"
caller=$PWD   # relative paths in the arguments are the caller's
cd "$root" || exit 2

usage() { sed -n '2,/^set -u/{/^set -u/d;s/^# \{0,1\}//;p;}' "$self"; }

# --- one piece: render with both binaries, compare, write one result line ---------------
# Each piece gets its own directories (made by mktemp, so no two pieces or sides can share a
# file name), each render's exit status is checked, and frames are read only after both exited.
if [ "${1:-}" = "--job" ]; then
  name=$2 src=$3
  result=$(mktemp "$TMP/results/row.XXXXXX") || result="$TMP/results/row.$$"
  dir=$(mktemp -d "$TMP/work/piece.XXXXXX") && mkdir "$dir/old" "$dir/new" || {
    printf '%s\t-\t-\t-\t-\tFAILED no work directory in %s\n' "$name" "$TMP" > "$result"; exit 0; }
  fail=""
  for side in old new; do
    bin=$OLD base=$root
    if [ $side = old ]; then
      [ -n "$OLD_ROOT" ] && base=$OLD_ROOT
    else
      bin=$NEW
    fi
    # The piece as the side's own checkout has it (the same relative path under its root).
    if ! [ "$src" = - ] && ! [ -f "$base/$src" ]; then fail="$side: $src is not in $base"; break; fi
    (
      cd "$base" || exit 1
      args=()
      if [ "$src" != - ]; then
        sdir=$(dirname "$src")
        for r in $(sed -n 's/^% *ReadRoot: *\([^ ]*\).*/\1/p' "$src"); do
          args+=(--read-root "$(cd "$sdir/$r" && pwd -P)")
        done
        sig=$(sed -n 's/^% *Signals: *\([^ ]*\).*/\1/p' "$src" | head -1)
        if [ -n "$sig" ]; then
          args+=(--signals "$sdir/$sig")
        else
          for row in "${WIDGET_SIGNALS[@]}"; do
            read -r glob csv <<< "$row"
            case $src in $glob) args+=(--signals "$csv"); break;; esac
          done
        fi
        case $src in widgets/*) args+=(--duration "$SECONDS_W");; esac
        [ -n "$FPS" ] && args+=(--fps "$FPS")
        [ -n "$SCALE" ] && args+=(--scale "$SCALE")
        "$bin" render "$src" ${args[@]+"${args[@]}"} -o "$dir/$side/" -q -j 1
      else
        "$bin" catalog --sheet -o "$dir/$side/frame_00000.png"
      fi
    ) > "$dir/$side.log" 2>&1 || { fail="$side: $(grep -m1 '^psanim:' "$dir/$side.log" || tail -1 "$dir/$side.log")"; break; }
  done
  if [ -n "$fail" ]; then
    printf '%s\t-\t-\t-\t-\tFAILED %s\n' "$name" "$fail" > "$result"
    echo "  $name: FAILED" >&2
  else
    # frames, differing, pixels, max, first-differing
    res=$(python3 -I "$root/scripts/compare_frames.py" "$dir/old" "$dir/new") || res=$'-\t-\t-\t-\tFAILED the comparison'
    printf '%s\t%s\n' "$name" "$res" > "$result"
    differing=$(printf '%s' "$res" | cut -f2)
    if [ "$differing" != 0 ] && [ -n "${KEEP:-}" ]; then
      mkdir -p "$KEEP/$name" && cp -R "$dir/old" "$dir/new" "$KEEP/$name/"
    fi
    echo "  $name: $([ "$differing" = 0 ] && echo identical || echo DIFFERS)" >&2
  fi
  rm -rf "$dir"
  exit 0
fi

# --- the run ------------------------------------------------------------------------------
ncpu=$(sysctl -n hw.ncpu 2>/dev/null || nproc 2>/dev/null || echo 2)
JOBS=$((ncpu / 2)); [ "$JOBS" -ge 1 ] || JOBS=1
FPS="" SCALE="" SECONDS_W=40 KEEP="" OLD_ROOT="" LIST=0
pos=() pats=()
while [ $# -gt 0 ]; do
  case $1 in
    -h|--help) usage; exit 0;;
    -j|--fps|--scale|--seconds|--keep|--old-root)
      [ $# -ge 2 ] || { echo "compare_renders: $1 needs a value" >&2; exit 2; }
      case $1 in
        -j) JOBS=$2;; --fps) FPS=$2;; --scale) SCALE=$2;; --seconds) SECONDS_W=$2;;
        --keep) KEEP=$2;; --old-root) OLD_ROOT=$2;;
      esac
      shift 2;;
    --list) LIST=1; shift;;
    -*) echo "compare_renders: unknown option $1 (see --help)" >&2; exit 2;;
    *) pos+=("$1"); shift;;
  esac
done
[ ${#pos[@]} -ge 2 ] || { usage >&2; exit 2; }
pats=("${pos[@]:2}")
abspath() { (cd "$caller" && cd "$(dirname "$1")" 2>/dev/null && printf '%s/%s' "$(pwd -P)" "$(basename "$1")"); }
OLD=$(abspath "${pos[0]}") NEW=$(abspath "${pos[1]}")
for b in "$OLD" "$NEW"; do [ -x "$b" ] || { echo "compare_renders: $b is not an executable" >&2; exit 2; }; done
case $JOBS in ''|*[!0-9]*|0) echo "compare_renders: -j needs a positive number" >&2; exit 2;; esac
[ -z "$KEEP" ] || KEEP=$(cd "$caller" && mkdir -p "$KEEP" && cd "$KEEP" && pwd -P)
if [ -n "$OLD_ROOT" ]; then
  OLD_ROOT=$(cd "$caller" && cd "$OLD_ROOT" 2>/dev/null && pwd -P) || { echo "compare_renders: --old-root is not a directory" >&2; exit 2; }
fi

T=$'\t'
# The pieces: "name<TAB>source" (the catalog sheet has no source).
pieces=()
for f in gallery/*/*.ps; do
  d=$(basename "$(dirname "$f")")
  [ "$(basename "$f" .ps)" = "$d" ] && pieces+=("gallery/$d$T$f")
done
for f in widgets/*.ps widgets/visualizers/*.ps; do
  pieces+=("${f%.ps}$T$f")
done
pieces+=("catalog/sheet${T}-")
picked=()
for p in "${pieces[@]}"; do
  name=${p%%"$T"*}
  if [ ${#pats[@]} -eq 0 ]; then picked+=("$p"); continue; fi
  for pat in "${pats[@]}"; do
    case $name in *"$pat"*) picked+=("$p"); break;; esac
  done
done
[ ${#picked[@]} -gt 0 ] || { echo "compare_renders: no piece matches ${pats[*]}" >&2; exit 2; }
if [ $LIST = 1 ]; then
  for p in "${picked[@]}"; do printf '%s\n' "$p"; done
  exit 0
fi

TMP=$(mktemp -d "${TMPDIR:-/tmp}/compare_renders.XXXXXX") || exit 2
mkdir "$TMP/results" "$TMP/work"
XPID=""
cleanup() {
  [ -n "$XPID" ] && kill -TERM -- "-$XPID" 2>/dev/null   # the job pool's own process group
  rm -rf "$TMP"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
export TMP OLD NEW FPS SCALE SECONDS_W KEEP OLD_ROOT root

echo "compare_renders: ${#picked[@]} pieces, -j $JOBS, old $OLD, new $NEW" >&2
t0=$(date +%s)
set -m   # the pool gets its own process group, so an interrupt can stop every render
for p in "${picked[@]}"; do printf '%s\0%s\0' "${p%%"$T"*}" "${p#*"$T"}"; done > "$TMP/list"
xargs -0 -n 2 -P "$JOBS" bash "$self" --job < "$TMP/list" &
XPID=$!   # xargs leads its own process group, so one kill stops it and every render
wait "$XPID"
XPID=""
set +m
elapsed=$(( $(date +%s) - t0 ))

# --- the table --------------------------------------------------------------------------
status=0
printf '\n%-34s %7s %9s %12s %6s  %s\n' piece frames differing pixels maxdiff first-differing
total=0 ndiff=0 nfail=0 nsame=0 rows=0
while IFS=$'\t' read -r name frames diff pixels max rest; do
  rows=$((rows + 1))
  note=$rest
  if [ "$frames" = - ] || [ "$frames" = 0 ]; then
    nfail=$((nfail + 1)); note=${note:-no frames compared}   # a render or the comparison failed
  else
    total=$((total + frames))
    if [ "$diff" = 0 ]; then nsame=$((nsame + 1)); else ndiff=$((ndiff + 1)); fi
  fi
  printf '%-34s %7s %9s %12s %6s  %s\n' "$name" "$frames" "$diff" "$pixels" "$max" "$note"
done < <(sort -t$'\t' -k1,1 "$TMP/results"/* 2>/dev/null)
echo
echo "$rows pieces, $total frames compared: $nsame identical, $ndiff differ, $nfail failed, in ${elapsed}s"
if [ "$rows" -lt ${#picked[@]} ]; then echo "compare_renders: only $rows of ${#picked[@]} pieces reported" >&2; status=2; fi
[ "$nfail" -gt 0 ] && status=2
[ "$status" = 0 ] && [ "$ndiff" -gt 0 ] && status=1
exit $status
