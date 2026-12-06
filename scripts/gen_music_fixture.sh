#!/usr/bin/env bash
# Regenerate the visualizers' fixture, widgets/visualizers/fixture/music.csv:
# synthetic music (after twiddle's viz/signals.py Music: a kick at
# 120 bpm, chords every two bars, off-beat hats; remixed with a quieter pad
# and lead and a louder hat, so the producers' onset rule finds the kicks
# and hats: `music` says why), the same 24 dB down,
# silence, and the music again (in stereo: the waveform banks, #289, are
# both channels'; level and bands the left's), analyzed by the audio
# contract's reference producer (crates/psanim/tests/audio_fixture/mod.rs, `music` and
# `music_csv`). The test `the_fixture_is_what_its_generator_writes` fails
# when the committed file and the generator disagree.
#   scripts/gen_music_fixture.sh
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test --release -q -p psanim --test visualizers -- --ignored write_music_fixture
f=widgets/visualizers/fixture/music.csv
echo "wrote $f ($(( $(grep -vc "^#" "$f") - 1 )) rows, $(awk -F, '$20 == "x"' "$f" | wc -l | tr -d ' ') onsets, $(awk -F, 'NF > 20' "$f" | grep -vc '^t,') with waveform banks)"
