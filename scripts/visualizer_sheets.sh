#!/usr/bin/env bash
# One contact sheet per visualizer in widgets/visualizers/, over the
# visualizers' fixture (music, a quiet passage, silence, music again), in
# both sizes: out/visualizers/NAME-panel.png and NAME-compact.png.
#   scripts/visualizer_sheets.sh            # every visualizer
#   scripts/visualizer_sheets.sh bars       # one, by name
# Set PSANIM to use another binary (default target/release/psanim, built
# if missing) and COUNT for the frames per sheet (default 24).
set -euo pipefail
cd "$(dirname "$0")/.."
P="${PSANIM:-target/release/psanim}"
[[ -x "$P" ]] || cargo build --release -q -p psanim-cli
dir=widgets/visualizers
fixture=$dir/fixture/music.csv
out=out/visualizers
mkdir -p "$out"
if [[ $# -gt 0 ]]; then names=("$@"); else
  names=(); for f in "$dir"/*.ps; do names+=("$(basename "$f" .ps)"); done
fi
for name in "${names[@]}"; do
  src="$dir/$name.ps"
  [[ -f "$src" ]] || { echo "no visualizer $src" >&2; exit 1; }
  "$P" sheet "$src" --signals "$fixture" --param Compact=0 --to 38 --count "${COUNT:-24}" -o "$out/$name-panel.png"
  "$P" sheet "$src" --signals "$fixture" --param Compact=1 --to 38 --count "${COUNT:-24}" -o "$out/$name-compact.png"
done
