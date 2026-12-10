#!/usr/bin/env bash
# Render every gallery piece: the film (MP4 and GIF), a poster frame, a contact sheet, and
# its metadata. The poster and the sheet come from the MP4's render (`psanim render
# --poster --contact-sheet`); for a film that renders on one thread, `psanim check` runs
# beside it. Output goes to site/gallery/<name>/ (ignored by git: every file there is
# reproducible from the source with the commands below).
#   scripts/build_gallery.sh [name ...]        # all pieces, or just the named ones
#   PREVIEW=1 scripts/build_gallery.sh         # half size, for a quick look
#   NOGIF=1 scripts/build_gallery.sh           # no GIFs (what the published site uses)
#   FORCE=1 scripts/build_gallery.sh           # render even what is up to date
#   KEYS=1 scripts/build_gallery.sh            # print "NAME fresh" or "NAME stale" per piece; render nothing
#   KEYS=hash scripts/build_gallery.sh         # print "NAME KEY" per piece (the key described below); render nothing
# KEYS=1 and KEYS=hash build nothing either. With GALLERY_ENCODER=FILE it takes the encoder's identity
# from FILE (what `ffmpeg -version` printed when it was saved) instead of running ffmpeg, so
# a machine without ffmpeg can tell which pieces need rendering (the Pages workflow's plan job).
# A piece is skipped when its outputs are there and were made from the same sources by the
# same tools: site/gallery/<name>/.key holds a hash of every file in gallery/<name>/ (or under
# its "% ReadRoot:" directory, for a piece that places other pieces), this
# script, the options above, the encoder (`ffmpeg -version`) and the engine (the binary's
# hash, or GALLERY_ENGINE_ID when that is set: the published site's build sets it to
# scripts/engine_id.py's hash of everything that can reach a film from the engine's side,
# which is stable across machines where a binary's bytes need not be).
# Nothing is skipped while PSCAT_LIB, PSCAT_HOME or PSCAT_ROOT is set: PSCat then reads
# libraries from disk, which no key here covers.
set -euo pipefail
self="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$0")/.."
keys=${KEYS:-}
# The encoder file stands in for ffmpeg only when listing keys: a piece rendered here is
# always keyed by the ffmpeg that encoded it.
encoder=
if [ -n "$keys" ]; then
  encoder=${GALLERY_ENCODER:-}
  # Without a record of the encoder, nothing can be known to be fresh.
  if [ -n "$encoder" ] && [ ! -s "$encoder" ]; then encoder=; keys=nokey; fi
fi
[ -n "$keys" ] && [ -n "${GALLERY_ENGINE_ID:-}" ] || cargo build --release -q -p psanim-cli
P=target/release/psanim
scale=${PREVIEW:+--scale 0.5}
# The key of one piece. Any file that cannot be read fails the build: a key made
# from part of the inputs would let a stale film pass as fresh.
film_key() {
  python3 - "$@" <<'PY'
import hashlib, os, subprocess, sys
engine, preview, nogif, script, piece, encoder = sys.argv[1:7]
h = hashlib.sha256()
def add(label, data):
    h.update(label.encode() + b"\0" + hashlib.sha256(data).digest())
add("engine", engine.encode()); add("preview", preview.encode()); add("nogif", nogif.encode())
add("encoder", open(encoder, "rb").read() if encoder else
    subprocess.run(["ffmpeg", "-version"], check=True, capture_output=True).stdout)
add("script", open(script, "rb").read())
files = sorted(os.path.join(d, f) for d, _, fs in os.walk(piece) for f in fs)
if not files:
    sys.exit(f"no files in {piece}")
for f in files:
    add(os.path.relpath(f, piece), open(f, "rb").read())
print(h.hexdigest())
PY
}
if [ -n "${GALLERY_ENGINE_ID:-}" ]; then
  engine=$GALLERY_ENGINE_ID
else
  engine=$(python3 -c 'import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],"rb").read()).hexdigest())' "$P")
fi
ondisk=${PSCAT_LIB:-}${PSCAT_HOME:-}${PSCAT_ROOT:-}
rendered=0 kept=0
names=("$@")
if [ ${#names[@]} -eq 0 ]; then
  for d in gallery/*/; do names+=("$(basename "$d")"); done
fi
for name in "${names[@]}"; do
  src=gallery/$name/$name.ps
  [ -f "$src" ] || { echo "no $src" >&2; exit 1; }
  out=site/gallery/$name
  [ -n "$keys" ] || mkdir -p "$out"
  # A piece that places other pieces as components names the directory above them,
  # relative to itself: "% ReadRoot: ..". Its key then covers every file under that root.
  sig=() keydir=gallery/$name
  for r in $(sed -n 's/^% *ReadRoot: *\([^ ]*\).*/\1/p' "$src"); do
    keydir=$(cd "gallery/$name/$r" && pwd -P)
    sig+=(--read-root "$keydir")
  done
  if [ "$keys" = nokey ]; then echo "$name stale"; continue; fi
  # Every file of the piece (source, data, recordings), by name and content.
  key=$(film_key "$engine" "${PREVIEW:-}" "${NOGIF:-}" "$self" "$keydir" "$encoder")
  if [ "$keys" = hash ]; then echo "$name $key"; continue; fi
  want=("$out/$name.mp4" "$out/poster.png" "$out/sheet.png" "$out/info.json" "$out/check.json" "$out/render.json" "$out/$name.ps")
  [ -n "${NOGIF:-}" ] || want+=("$out/$name.gif")
  fresh=1
  if [ -n "${FORCE:-}" ] || [ -n "$ondisk" ] || [ ! -f "$out/.key" ] || [ "$(cat "$out/.key")" != "$key" ]; then
    fresh=0
  fi
  for f in "${want[@]}"; do [ -s "$f" ] || fresh=0; done
  if [ -n "$keys" ]; then
    echo "$name $([ "$fresh" = 1 ] && echo fresh || echo stale)"
    continue
  fi
  if [ "$fresh" = 1 ]; then
    echo "== $name (up to date)"
    kept=$((kept + 1))
    continue
  fi
  rm -f "$out/.key"
  echo "== $name"
  # A piece that reads host data names its recording: "% Signals: FILE.csv" (beside it).
  for f in $(sed -n 's/^% *Signals: *\([^ ]*\).*/\1/p' "$src"); do sig+=(--signals "gallery/$name/$f"); done
  $P info "$src" ${sig[@]+"${sig[@]}"} --json > "$out/info.json"
  # A film that renders on one thread (stateful or persistent: each frame needs the one
  # before) leaves cores idle, at least when it is built alone, so its check runs beside
  # the MP4's render (#417), in a process of its own: it is a pass through the whole film
  # at its own small size. `--sweep 8` takes the clock out of what it looks at (the look
  # around storyboard beat starts is otherwise cut at about 2 s), so its findings do not
  # depend on the render beside it. If the render fails or is interrupted, the check is
  # stopped; if the check fails, so does the build. A pure film's render keeps every
  # core busy, so its check runs first, on its own, as before.
  check_pid=
  mode=$(python3 -c "import json;print(json.load(open('$out/info.json'))['movie']['mode'])")
  if [ "$mode" = stateful ] || [ "$mode" = persistent ]; then
    $P check "$src" ${sig[@]+"${sig[@]}"} --sweep 8 --json > "$out/check.json" &
    check_pid=$!
    # `jobs -pr`: the check only while it still runs, so a finished one's PID (which
    # the system may have given to another process) is never signalled.
    trap 'kill $(jobs -pr) 2>/dev/null || true' EXIT
    trap 'kill $(jobs -pr) 2>/dev/null || true; exit 130' INT
    trap 'kill $(jobs -pr) 2>/dev/null || true; exit 143' TERM
  else
    $P check "$src" ${sig[@]+"${sig[@]}"} --json > "$out/check.json"
  fi
  # The poster: the frame named by a "% Poster: SECONDS" comment, else 60% through.
  at=$(sed -n 's/^% *Poster: *\([0-9.]*\).*/\1/p' "$src" | head -1)
  [ -n "$at" ] || at=$(python3 -c "import json;print(json.load(open('$out/info.json'))['movie']['duration']*0.6)")
  # A piece with a soundtrack names it: "% Audio: FILE" (beside it). Only the MP4 carries it.
  aud=()
  for f in $(sed -n 's/^% *Audio: *\([^ ]*\).*/\1/p' "$src"); do aud+=(--audio "gallery/$name/$f"); done
  # The MP4, with the poster and the contact sheet made in the same run (#403): the
  # poster is one of the video's own frames, so a film that cannot seek is not played
  # again for it, and the sheet renders at its own size on a thread beside the video.
  # They are the bytes `psanim frame --at` and `psanim sheet` would write (with PREVIEW
  # the poster is the half-size video's frame).
  $P render "$src" ${sig[@]+"${sig[@]}"} ${aud[@]+"${aud[@]}"} -o "$out/$name.mp4" $scale \
    --poster "$out/poster.png" --poster-at "$at" \
    --contact-sheet "$out/sheet.png" --count 12 --cols 4 --thumb 400 --json > "$out/render.json"
  if [ -n "$check_pid" ]; then
    wait "$check_pid"
    trap - EXIT INT TERM
  fi
  # A small still for docs/gallery.md, which is kept in git.
  mkdir -p docs/img/gallery
  ffmpeg -v error -y -i "$out/poster.png" -vf scale=480:-2 -q:v 4 "docs/img/gallery/$name.jpg"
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
[ -n "$keys" ] || echo "gallery: $rendered rendered, $kept up to date"
