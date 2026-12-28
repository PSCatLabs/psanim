#!/usr/bin/env bash
# play-visualizer.sh [-v NAME] [-f] SONG: play a song aloud with a psanim
# audio visualizer following it, in the menu bar and in its open panel, or
# full screen (macOS).
#
#   ./play-visualizer.sh ~/Music/x.m4a              # the bars
#   ./play-visualizer.sh -v bars ~/Music/x.m4a      # a visualizer by name
#   ./play-visualizer.sh -f -v neon ~/Music/x.m4a   # full screen; Escape closes it
#   ./play-visualizer.sh --list                     # the visualizers there are
#
# SONG is any file AVAudioFile reads: m4a, wav, aiff, mp3 (first 6 minutes).
# The repository has no music in it: bring your own. The visualizers are the
# files in widgets/visualizers/ (docs/widgets-guide/writing.md, "Writing a
# visualizer"). Ctrl-C to stop. Builds the macOS host first if it is not built.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
DIR="$ROOT/widgets/visualizers"
NAME=bars
FULL=0
usage() { sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//' >&2; exit "${1:-2}"; }
list() { for f in "$DIR"/*.ps; do basename "$f" .ps; done; }

SONG=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -v) [[ $# -ge 2 ]] || usage; NAME="$2"; shift 2 ;;
    -f) FULL=1; shift ;;
    --list) list; exit 0 ;;
    -h|--help) usage 0 ;;
    -*) echo "play-visualizer: unknown option $1" >&2; usage ;;
    *) [[ -z "$SONG" ]] || usage; SONG="$1"; shift ;;
  esac
done

SOURCE="$DIR/$NAME.ps"
if [[ ! -f "$SOURCE" ]]; then
  echo "play-visualizer: no visualizer named $NAME; there are:" >&2
  list | sed 's/^/  /' >&2
  exit 1
fi
if [[ -z "$SONG" ]]; then
  echo "play-visualizer: pass a song to play (m4a, wav, aiff or mp3): ./play-visualizer.sh [-v $NAME] SONG" >&2
  exit 2
fi
[[ -f "$SONG" ]] || { echo "play-visualizer: no such file: $SONG" >&2; exit 1; }
SONG="$(cd "$(dirname "$SONG")" && pwd)/$(basename "$SONG")"

HOST="$ROOT/hosts/macos/menubar/.build/release/psanim-menubar"
[[ -x "$HOST" ]] || "$ROOT/hosts/macos/build.sh"

# In the menu bar a visualizer is as bright as it draws itself, so soft music
# looks soft. The ridgelines keep each frame's brightest line solid: their
# height shows the loudness, and their lines read better so (#607).
BRIGHTNESS=drawn
[[ "$NAME" == ridgelines ]] && BRIGHTNESS=normalized

CONFIG="$(mktemp -t psanim-visualizer).json"
trap 'rm -f "$CONFIG"' EXIT
# Paths go into JSON: escape backslashes and quotes.
json() { local s="${1//\\/\\\\}"; printf '%s' "${s//\"/\\\"}"; }
cat >"$CONFIG" <<JSON
{
  "widgets": [
    {
      "name": "visualizer",
      "source": "$(json "$SOURCE")",
      "fps": 30,
      "menubar": { "template": true, "brightness": "$BRIGHTNESS", "params": { "Compact": 1 } },
      "panel": { "height": 180 },
      "signals": { "audio": { "feed": "audio", "file": "$(json "$SONG")", "play": true, "loop": true } }
    }
  ]
}
JSON

if [[ $FULL == 1 ]]; then
  echo "Playing $(basename "$SONG") with $NAME full screen; Escape closes the window, Ctrl-C stops the song."
  "$HOST" "$CONFIG" --full-screen visualizer
else
  echo "Playing $(basename "$SONG") with $NAME; the panel opens under the menu-bar view. Ctrl-C to stop."
  "$HOST" "$CONFIG" --open-panel visualizer
fi
