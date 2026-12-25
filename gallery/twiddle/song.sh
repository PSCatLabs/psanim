#!/usr/bin/env bash
# Make Twiddle's soundtrack, sunflower.ogg, from the recording it is cut from:
#   gallery/twiddle/song.sh sunflower_slow_drag.mp3 gallery/twiddle/sunflower.ogg
#   psanim analyze gallery/twiddle/sunflower.ogg     # writes sunflower.csv beside it
# The recording: "Sunflower Slow Drag" (Scott Joplin and Scott Hayden, 1901), arranged and
# conducted by Colonel John R. Bourgeois, "The President's Own" United States Marine Band,
# May 1994, public domain; README.md, "The song", has the sources. As the band published it:
#   https://web.archive.org/web/20121020073342im_/http://www.marineband.usmc.mil/downloads/audio/sunflower_slow_drag.mp3
# 51 beats of it, on the film's clock: silence while the set warms up and is tuned, then from
# 53.63 s, two bars before a quiet phrase ends, to 85.52 s, just after the loud strain comes
# home, where the set is switched off. 7 dB up and not limited: the excerpt peaks at -1.8 dBFS.
set -euo pipefail
want=2300839457bd8d89bd80528419508398be273953
got=$(shasum "$1" | cut -d' ' -f1)
[ "$got" = "$want" ] || { echo "$1 is not the recording this was cut from (sha1 $got, not $want)" >&2; exit 1; }
ffmpeg -v error -y -i "$1" -map 0:a -map_metadata -1 -af \
  "atrim=53.63:85.52,asetpts=PTS-STARTPTS,volume=7dB,afade=t=in:d=0.03,afade=t=out:st=31.85:d=0.04,adelay=2600:all=1" \
  -c:a libopus -b:a 80k "$2"
