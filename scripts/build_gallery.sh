#!/usr/bin/env bash
# Render every gallery piece: the film (MP4 and GIF), a poster frame, a contact sheet, and
# its metadata. Output goes to site/gallery/<name>/ (ignored by git: every
# file there is reproducible from the source with the commands below).
#   scripts/build_gallery.sh [name ...]        # all pieces, or just the named ones
#   PREVIEW=1 scripts/build_gallery.sh         # half size, for a quick look
#   NOGIF=1 scripts/build_gallery.sh           # no GIFs (what the published site uses)
#   FORCE=1 scripts/build_gallery.sh           # render even what is up to date
# A piece is skipped when its outputs are there and were made from the same sources by the
# same engine: site/gallery/<name>/.key holds a hash of every file in gallery/<name>/, this
# script, the options above, and the engine (the binary's hash, or GALLERY_ENGINE_ID when that is set:
# the published site's build sets it from the engine's sources, which is stable across
# machines where a binary's bytes need not be).
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release -q -p psanim-cli
P=target/release/psanim
scale=${PREVIEW:+--scale 0.5}
sha() { if command -v sha256sum >/dev/null 2>&1; then sha256sum "$@"; else shasum -a 256 "$@"; fi; }
engine=${GALLERY_ENGINE_ID:-$(sha "$P" | cut -d' ' -f1)}
rendered=0 kept=0
names=("$@")
if [ ${#names[@]} -eq 0 ]; then
  for d in gallery/*/; do names+=("$(basename "$d")"); done
fi
for name in "${names[@]}"; do
  src=gallery/$name/$name.ps
  [ -f "$src" ] || { echo "no $src" >&2; exit 1; }
  out=site/gallery/$name
  mkdir -p "$out"
  # Every file of the piece (source, data, recordings), by name and content.
  key=$( { echo "engine $engine preview ${PREVIEW:-} nogif ${NOGIF:-}"
           sha "$0"
           find "gallery/$name" -type f | LC_ALL=C sort | while read -r f; do sha "$f"; done; } | sha | cut -d' ' -f1)
  want=("$out/$name.mp4" "$out/poster.png" "$out/sheet.png" "$out/info.json" "$out/check.json" "$out/render.json" "$out/$name.ps")
  [ -n "${NOGIF:-}" ] || want+=("$out/$name.gif")
  fresh=1
  [ -z "${FORCE:-}" ] && [ -f "$out/.key" ] && [ "$(cat "$out/.key")" = "$key" ] || fresh=0
  for f in "${want[@]}"; do [ -s "$f" ] || fresh=0; done
  if [ "$fresh" = 1 ]; then
    echo "== $name (up to date)"
    kept=$((kept + 1))
    continue
  fi
  rm -f "$out/.key"
  echo "== $name"
  # A piece that reads host data names its recording: "% Signals: FILE.csv" (beside it).
  sig=()
  for f in $(sed -n 's/^% *Signals: *\([^ ]*\).*/\1/p' "$src"); do sig+=(--signals "gallery/$name/$f"); done
  $P info "$src" --json > "$out/info.json"
  $P check "$src" ${sig[@]+"${sig[@]}"} --json > "$out/check.json"
  # The poster: the frame named by a "% Poster: SECONDS" comment, else 60% through.
  at=$(sed -n 's/^% *Poster: *\([0-9.]*\).*/\1/p' "$src" | head -1)
  [ -n "$at" ] || at=$(python3 -c "import json;print(json.load(open('$out/info.json'))['movie']['duration']*0.6)")
  $P frame "$src" ${sig[@]+"${sig[@]}"} --at "$at" -o "$out/poster.png" -q
  # A small still for docs/gallery.md, which is kept in git.
  mkdir -p docs/img/gallery
  ffmpeg -v error -y -i "$out/poster.png" -vf scale=480:-2 -q:v 4 "docs/img/gallery/$name.jpg"
  $P sheet "$src" ${sig[@]+"${sig[@]}"} -o "$out/sheet.png" --count 12 --cols 4 --thumb 400 -q
  $P render "$src" ${sig[@]+"${sig[@]}"} -o "$out/$name.mp4" $scale --json > "$out/render.json"
  # An animated GIF too: 480 wide at 20 fps keeps it a few megabytes. NOGIF=1 leaves it out
  # (the published site does: the GIFs are about half its size).
  if [ -z "${NOGIF:-}" ]; then
    $P render "$src" ${sig[@]+"${sig[@]}"} -o "$out/$name.gif" --width 480 --fps 20 -q
  fi
  cp "$src" "$out/$name.ps"
  python3 -c "import json;r=json.load(open('$out/render.json'));print('   %d frames %dx%d in %.1fs on %d threads (%.1f fps), %.1f MB' % (r['frames'],r['width'],r['height'],r['total_seconds'],r['threads'],r['frames_per_second'],r['bytes']/1e6))"
  echo "$key" > "$out/.key"
  rendered=$((rendered + 1))
done
echo "gallery: $rendered rendered, $kept up to date"
