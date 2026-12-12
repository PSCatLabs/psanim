#!/usr/bin/env bash
# Render every gallery film, widget and visualizer (at its panel size and its menu-bar size),
# every catalog element and the catalog sheet with two psanim binaries and compare the
# frames, pixel by pixel. The identity check of docs/merge-checklist.md (item 1 says which
# pieces a change needs: often a few PATTERNs, not all): "nothing moved" is every row
# identical, and a change that moves something shows which pieces, how many frames and how far.
#
#   scripts/compare_renders.sh OLD_BIN NEW_BIN [options] [PATTERN ...]
#
#   PATTERN        only the pieces whose name contains it (any of several). Names are
#                  gallery/NAME, widgets/NAME, widgets/visualizers/NAME,
#                  hosts/macos/widgets/NAME, catalog/NAME and catalog/sheet; a widget with a
#                  /Compact param also as NAME@menubar and NAME@menubar-1x (its menu-bar view:
#                  /Compact 1 at the macOS host's 20-point bar, 40 and 20 pixels high).
#                  `gallery/` is the films, `visualizers/` the visualizers, `@menubar` the
#                  menu-bar views, `trailer` one film.
#   -j N           pieces rendered at once (default: half the cores). Each render is one
#                  thread, so N is also the CPU it takes; the two binaries run one after the other.
#   --fps N        render at N frames a second instead of the declared rate (fewer frames, faster;
#                  a stateful widget then steps at N, so compare like with like).
#   --scale F      pixels per canvas unit (0.5 is a quarter of the pixels). Menu-bar views keep
#                  their height.
#   --seconds S    how long each widget and catalog element runs at most (default 40: widgets
#                  run for ever, and the visualizers' fixture is 38 s long). Films run their
#                  declared duration.
#   --head S       also render each piece's first S seconds at its declared rate (and the run's
#                  scale), compared as frames of their own (head_*.png): a piece whose change
#                  shows only in its first frames (a flash on the first beat) differs even at a
#                  low --fps. Not the catalog sheet (one frame). The frames column counts them.
#   --quick        a first pass: --fps 5 --scale 0.5 --decode-limit 3 --head 0.25 (unless
#                  given; --head 0 leaves the head out). A screen, not evidence: a DIFFERS row is
#                  real, but an identical table at a lower rate or scale does not show that
#                  nothing moved. Run without it for that.
#   --stop-after N stop once N pieces differ or fail: renders under way are stopped, pieces not
#                  started are not run, and the table has only the pieces compared.
#   --decode-limit N  in each piece, stop decoding once N frames are found to differ (a
#                  fully differing 1080x1920 frame takes about half a second): later frames
#                  whose bytes differ count as differing undecoded, an upper bound, and the row
#                  says so. The piece still differs. Identical bytes are never decoded.
#   --diff-dir DIR write a picture of each piece's first three differing frames, in
#                  DIR/NAME/FRAME.png: the new frame at a third of its brightness, each
#                  differing pixel from yellow (a difference of 1) to red (55 or more).
#   --keep DIR     keep the frames of every piece that differs, in DIR/NAME/{old,new}/.
#   --old-root DIR render OLD_BIN's side from this checkout of the old commit (`git worktree
#                  add DIR COMMIT`), not from this tree: a binary older than a source change
#                  (a new key a film uses) fails on this tree's films, and that row is FAILED.
#   --shard I/N    only every N-th of the pieces picked, starting at the I-th (1 to N): run N
#                  of these, one per machine, to split a sweep (the manual Compare renders
#                  workflow, .github/workflows/compare.yml, does); together they cover every piece.
#   --list         print the pieces, and stop.
#
# OLD_BIN is a frozen binary (CLAUDE.md, "Fresh-agent runs": copy one to out/bin/), never
# one that changes under the run. A piece is identical when every frame's pixels are; PNG
# files that differ only in how they are compressed count as identical. Frames are rendered
# to a temporary directory, removed on exit (and a piece's, as soon as it is compared).
#
# Which feed a widget is played with: a "% Signals: FILE.csv" line in its header (beside it,
# as for films; with --old-root, an old file without one takes this tree's). The macOS host's
# widgets read live feeds with no recording, so they are rendered without one. A film that
# places other films says "% ReadRoot: ..", as build_gallery.sh reads it. A catalog element
# is each binary's own source (`psanim catalog NAME`); one only a binary has differs in every
# frame (no frames on the other side); a binary whose `catalog` listing fails FAILS the
# element. A visualizer without a "% Signals:" line FAILS.
#
# Prints a table: frames compared, frames differing (or missing from one side), pixels
# differing (any channel), the largest difference in any channel, 0 to 255. Exit status:
# 0 every piece identical, 1 something differs, 2 a render failed or bad usage.
# Both binaries render this checkout's films and widgets: a change to a film or a widget is
# not measured by it (render the old sources with the old binary by hand).
# Needs python3 (standard library only). Not part of CI: it renders everything twice. The
# Compare renders workflow (.github/workflows/compare.yml, run by hand) builds two commits and
# runs it on GitHub's runners.
set -u

self="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
root="$(cd "$(dirname "$0")/.." && pwd)"
caller=$PWD   # relative paths in the arguments are the caller's
cd "$root" || exit 2

usage() { sed -n '2,/^set -u/{/^set -u/d;s/^# \{0,1\}//;p;}' "$self"; }

# --- one piece: render with both binaries, compare, write one result line ---------------
# Each piece gets its own directories (made by mktemp, so no two pieces or sides can share a
# file name), each render's exit status is checked, and frames are read only after both exited.
# A piece is "name source kind": kind is film, widget, menubar (40 pixels high), menubar1x
# (20), element (a catalog entry; source is its name) or sheet (the catalog sheet).
if [ "${1:-}" = "--job" ]; then
  name=$2 src=$3 kind=$4
  [ -e "$TMP/stop" ] && exit 0   # --stop-after: enough pieces differ already
  result=$(mktemp "$TMP/results/row.XXXXXX") || result="$TMP/results/row.$$"
  dir=$(mktemp -d "$TMP/work/piece.XXXXXX") && mkdir "$dir/old" "$dir/new" || {
    printf '%s\t-\t-\t-\t-\tFAILED no work directory in %s\n' "$name" "$TMP" > "$result"; exit 0; }
  fail="" stopped=""
  for side in old new; do
    bin=$OLD base=$root
    if [ $side = old ]; then
      [ -n "$OLD_ROOT" ] && base=$OLD_ROOT
    else
      bin=$NEW
    fi
    # The piece as the side's own checkout has it (the same relative path under its root).
    case $kind in element|sheet) ;; *)
      if ! [ -f "$base/$src" ]; then fail="$side: $src is not in $base"; break; fi;;
    esac
    (
      cd "$base" || exit 1
      args=()
      # One render at a time, in the background so that --stop-after's kill of this
      # subshell stops the render too.
      run() { "$@" & rp=$!; trap 'kill "$rp" 2>/dev/null; exit 143' TERM; wait "$rp"; }
      # file: render it with args (and --fps), then, with --head, its first HEAD seconds at
      # the declared rate, kept beside the others as head_*.png.
      render() {
        run "$bin" render "$1" ${args[@]+"${args[@]}"} ${FPS:+--fps "$FPS"} -o "$dir/$side/" -q -j 1 ||
          return
        [ -n "$HEAD" ] || return 0
        run "$bin" render "$1" ${args[@]+"${args[@]}"} --to "$HEAD" -o "$dir/${side}_head/" -q -j 1 ||
          return
        for f in "$dir/${side}_head"/*.png; do
          [ -e "$f" ] && mv "$f" "$dir/$side/head_${f##*/}"
        done
        rm -rf "$dir/${side}_head"
      }
      case $kind in
        sheet) exec "$bin" catalog --sheet -o "$dir/$side/frame_00000.png";;
        element)
          # An element this binary does not have renders no frames: its row differs.
          # A listing that fails is a failure, not an element it does not have.
          list=$("$bin" catalog) || { echo "psanim: the catalog listing failed (exit $?)"; exit 1; }
          printf '%s\n' "$list" | grep -q "^  /$src " || exit 0
          "$bin" catalog "$src" > "$dir/$side.ps" || exit 1
          args+=(--to "$SECONDS_W")
          [ -n "$SCALE" ] && args+=(--scale "$SCALE")
          render "$dir/$side.ps"; exit;;
      esac
      sdir=$(dirname "$src")
      for r in $(sed -n 's/^% *ReadRoot: *\([^ ]*\).*/\1/p' "$src"); do
        args+=(--read-root "$(cd "$sdir/$r" && pwd -P)")
      done
      sig=$(sed -n 's/^% *Signals: *\([^ ]*\).*/\1/p' "$src" | head -1)
      [ -n "$sig" ] || sig=$(sed -n 's/^% *Signals: *\([^ ]*\).*/\1/p' "$root/$src" | head -1)
      [ -n "$sig" ] && args+=(--signals "$sdir/$sig")
      case $src in widgets/visualizers/*)   # without its feed a visualizer rests: no test
        [ -n "$sig" ] || { echo "psanim: $src has no % Signals: line"; exit 1; };;
      esac
      case $kind in widget|menubar*) args+=(--duration "$SECONDS_W");; esac
      case $kind in
        menubar) args+=(--param Compact=1 --height 40);;
        menubar1x) args+=(--param Compact=1 --height 20);;
        *) [ -n "$SCALE" ] && args+=(--scale "$SCALE");;
      esac
      render "$src"
    ) > "$dir/$side.log" 2>&1 &
    pid=$!
    if [ -n "$STOP_AFTER" ]; then
      while kill -0 "$pid" 2>/dev/null; do
        if [ -e "$TMP/stop" ]; then kill "$pid" 2>/dev/null; stopped=1; break; fi
        sleep 0.2
      done
    fi
    { wait "$pid"; } 2>/dev/null || [ -n "$stopped" ] || {
      fail="$side: $(grep -m1 '^psanim:' "$dir/$side.log" || tail -1 "$dir/$side.log")"; break; }
    [ -z "$stopped" ] || break
  done
  if [ -n "$stopped" ]; then
    rm -rf "$dir" "$result"   # stopped part way: not compared, not reported
    exit 0
  fi
  if [ -n "$fail" ]; then
    printf '%s\t-\t-\t-\t-\tFAILED %s\n' "$name" "$fail" > "$result"
    echo "  $name: FAILED" >&2
    differing=failed
  else
    # frames, differing, pixels, max, first-differing
    opts=()
    [ -n "$DECODE_LIMIT" ] && opts+=(--decode-limit "$DECODE_LIMIT")
    [ -n "$DIFF" ] && rm -rf "${DIFF:?}/$name" && opts+=(--diff-dir "$DIFF/$name")
    res=$(python3 -I "$root/scripts/compare_frames.py" "$dir/old" "$dir/new" ${opts[@]+"${opts[@]}"}) ||
      res=$'-\t-\t-\t-\tFAILED the comparison'
    printf '%s\t%s\n' "$name" "$res" > "$result"
    differing=$(printf '%s' "$res" | cut -f2)
    if [ "$differing" != 0 ] && [ -n "${KEEP:-}" ]; then
      mkdir -p "$KEEP/$name" && cp -R "$dir/old" "$dir/new" "$KEEP/$name/"
    fi
    echo "  $name: $([ "$differing" = 0 ] && echo identical || echo DIFFERS)" >&2
  fi
  if [ -n "$STOP_AFTER" ] && { [ "$differing" != 0 ] || [ "$(cut -f2 "$result")" = 0 ]; }; then
    mktemp "$TMP/hits/hit.XXXXXX" > /dev/null
    [ "$(ls "$TMP/hits" | wc -l)" -ge "$STOP_AFTER" ] && touch "$TMP/stop"
  fi
  rm -rf "$dir"
  exit 0
fi

# --- the run ------------------------------------------------------------------------------
ncpu=$(sysctl -n hw.ncpu 2>/dev/null || nproc 2>/dev/null || echo 2)
JOBS=$((ncpu / 2)); [ "$JOBS" -ge 1 ] || JOBS=1
FPS="" SCALE="" SECONDS_W=40 KEEP="" OLD_ROOT="" LIST=0 QUICK=0 STOP_AFTER="" DECODE_LIMIT="" DIFF=""
HEAD=""
SHARD=""
pos=() pats=()
while [ $# -gt 0 ]; do
  case $1 in
    -h|--help) usage; exit 0;;
    -j|--fps|--scale|--seconds|--keep|--old-root|--stop-after|--decode-limit|--diff-dir|--shard|--head)
      [ $# -ge 2 ] || { echo "compare_renders: $1 needs a value" >&2; exit 2; }
      case $1 in
        -j) JOBS=$2;; --fps) FPS=$2;; --scale) SCALE=$2;; --seconds) SECONDS_W=$2;;
        --keep) KEEP=$2;; --old-root) OLD_ROOT=$2;; --stop-after) STOP_AFTER=$2;;
        --decode-limit) DECODE_LIMIT=$2;; --diff-dir) DIFF=$2;; --shard) SHARD=$2;; --head) HEAD=$2;;
      esac
      shift 2;;
    --quick) QUICK=1; shift;;
    --list) LIST=1; shift;;
    -*) echo "compare_renders: unknown option $1 (see --help)" >&2; exit 2;;
    *) pos+=("$1"); shift;;
  esac
done
if [ $QUICK = 1 ]; then
  FPS=${FPS:-5} SCALE=${SCALE:-0.5} DECODE_LIMIT=${DECODE_LIMIT:-3} HEAD=${HEAD:-0.25}
fi
case $HEAD in
  ''|*[!0-9.]*|*.*.*|.) [ -z "$HEAD" ] || { echo "compare_renders: --head needs a number of seconds" >&2; exit 2; };;
esac
case $HEAD in *[1-9]*) ;; *) HEAD="";; esac   # 0 (or 0.0): no head
[ ${#pos[@]} -ge 2 ] || { usage >&2; exit 2; }
pats=("${pos[@]:2}")
abspath() { (cd "$caller" && cd "$(dirname "$1")" 2>/dev/null && printf '%s/%s' "$(pwd -P)" "$(basename "$1")"); }
OLD=$(abspath "${pos[0]}") NEW=$(abspath "${pos[1]}")
for b in "$OLD" "$NEW"; do [ -x "$b" ] || { echo "compare_renders: $b is not an executable" >&2; exit 2; }; done
case $JOBS in ''|*[!0-9]*|0) echo "compare_renders: -j needs a positive number" >&2; exit 2;; esac
case $STOP_AFTER in *[!0-9]*|0|0*) echo "compare_renders: --stop-after needs a positive number" >&2; exit 2;; esac
case $DECODE_LIMIT in *[!0-9]*|0|0*) echo "compare_renders: --decode-limit needs a positive number" >&2; exit 2;; esac
SHARD_I=1 SHARD_N=1
if [ -n "$SHARD" ]; then
  SHARD_I=${SHARD%%/*} SHARD_N=${SHARD#*/}
  case $SHARD in
    [1-9]*/[1-9]*) case $SHARD_I$SHARD_N in *[!0-9]*) SHARD_N=0;; esac;;   # one slash, digits
    *) SHARD_N=0;;
  esac
  [ "$SHARD_N" -ge 1 ] && [ "$SHARD_I" -le "$SHARD_N" ] ||
    { echo "compare_renders: --shard needs I/N, 1 <= I <= N" >&2; exit 2; }
fi
[ -z "$KEEP" ] || KEEP=$(cd "$caller" && mkdir -p "$KEEP" && cd "$KEEP" && pwd -P)
[ -z "$DIFF" ] || DIFF=$(cd "$caller" && mkdir -p "$DIFF" && cd "$DIFF" && pwd -P)
if [ -n "$OLD_ROOT" ]; then
  OLD_ROOT=$(cd "$caller" && cd "$OLD_ROOT" 2>/dev/null && pwd -P) || { echo "compare_renders: --old-root is not a directory" >&2; exit 2; }
fi

T=$'\t'
# The pieces: "name<TAB>source<TAB>kind".
pieces=()
for f in gallery/*/*.ps; do
  d=$(basename "$(dirname "$f")")
  [ "$(basename "$f" .ps)" = "$d" ] && pieces+=("gallery/$d$T$f${T}film")
done
for f in widgets/*.ps widgets/visualizers/*.ps hosts/macos/widgets/*.ps; do
  pieces+=("${f%.ps}$T$f${T}widget")
  if grep -q '^/Compact .*param' "$f"; then
    pieces+=("${f%.ps}@menubar$T$f${T}menubar" "${f%.ps}@menubar-1x$T$f${T}menubar1x")
  fi
done
for e in $({ "$OLD" catalog; "$NEW" catalog; } 2>/dev/null | sed -n 's|^  /\([^ ]*\) .*|\1|p' | sort -u); do
  pieces+=("catalog/$e$T$e${T}element")
done
pieces+=("catalog/sheet${T}-${T}sheet")
picked=()
for p in "${pieces[@]}"; do
  name=${p%%"$T"*}
  if [ ${#pats[@]} -eq 0 ]; then picked+=("$p"); continue; fi
  for pat in "${pats[@]}"; do
    case $name in *"$pat"*) picked+=("$p"); break;; esac
  done
done
[ ${#picked[@]} -gt 0 ] || { echo "compare_renders: no piece matches ${pats[*]}" >&2; exit 2; }
if [ "$SHARD_N" -gt 1 ]; then
  mine=() k=0
  for p in "${picked[@]}"; do
    [ $((k % SHARD_N + 1)) = "$SHARD_I" ] && mine+=("$p")
    k=$((k + 1))
  done
  [ ${#mine[@]} -gt 0 ] || { echo "compare_renders: shard $SHARD has no pieces (only ${#picked[@]} picked)" >&2; exit 0; }
  picked=("${mine[@]}")
fi
if [ $LIST = 1 ]; then
  for p in "${picked[@]}"; do printf '%s\n' "${p%"$T"*}"; done
  exit 0
fi

TMP=$(mktemp -d "${TMPDIR:-/tmp}/compare_renders.XXXXXX") || exit 2
mkdir "$TMP/results" "$TMP/work" "$TMP/hits"
XPID=""
cleanup() {
  [ -n "$XPID" ] && kill -TERM -- "-$XPID" 2>/dev/null   # the job pool's own process group
  rm -rf "$TMP"
}
trap cleanup EXIT
trap 'exit 130' INT TERM
export TMP OLD NEW FPS SCALE SECONDS_W KEEP OLD_ROOT STOP_AFTER DECODE_LIMIT DIFF HEAD root

echo "compare_renders: ${#picked[@]} pieces, -j $JOBS, old $OLD, new $NEW" >&2
quick=""
[ $QUICK = 1 ] && quick="quick pass (--fps $FPS --scale $SCALE${HEAD:+ --head $HEAD}): a screen, not evidence that nothing moved"
[ -z "$quick" ] || echo "compare_renders: $quick" >&2
t0=$(date +%s)
set -m   # the pool gets its own process group, so an interrupt can stop every render
for p in "${picked[@]}"; do
  rest=${p#*"$T"}
  printf '%s\0%s\0%s\0' "${p%%"$T"*}" "${rest%"$T"*}" "${rest#*"$T"}"
done > "$TMP/list"
xargs -0 -n 3 -P "$JOBS" bash "$self" --job < "$TMP/list" &
XPID=$!   # xargs leads its own process group, so one kill stops it and every render
wait "$XPID"
XPID=""
set +m
elapsed=$(( $(date +%s) - t0 ))

# --- the table --------------------------------------------------------------------------
status=0
w=34   # the piece column: wider only when a name is longer
for f in "$TMP/results"/*; do
  [ -e "$f" ] || continue
  n=$(cut -f1 "$f"); [ ${#n} -lt $w ] || w=$((${#n} + 1))
done
printf "\n%-${w}s %7s %9s %12s %6s  %s\n" piece frames differing pixels maxdiff first-differing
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
  printf "%-${w}s %7s %9s %12s %6s  %s\n" "$name" "$frames" "$diff" "$pixels" "$max" "$note"
done < <(sort -t$'\t' -k1,1 "$TMP/results"/* 2>/dev/null)
echo
echo "$rows pieces, $total frames compared: $nsame identical, $ndiff differ, $nfail failed, in ${elapsed}s"
[ -z "$quick" ] || echo "$quick"
if [ -e "$TMP/stop" ]; then
  echo "stopped at --stop-after $STOP_AFTER (pieces that differ or fail): $((${#picked[@]} - rows)) of ${#picked[@]} pieces not compared"
elif [ "$rows" -lt ${#picked[@]} ]; then
  echo "compare_renders: only $rows of ${#picked[@]} pieces reported" >&2; status=2
fi
[ "$nfail" -gt 0 ] && status=2
[ "$status" = 0 ] && [ "$ndiff" -gt 0 ] && status=1
exit $status
