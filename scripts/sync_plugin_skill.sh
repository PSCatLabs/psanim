#!/bin/sh
# Copy the psanim skill into the plugin: skills/psanim/ is the one source,
# plugin/skills/psanim/ a generated copy, committed because a plugin is
# installed straight from the repository and Codex skips symlinks in a
# plugin. Run it after editing anything in skills/psanim/; the test
# `plugin_skill_is_a_copy_of_the_skill` (crates/psanim-cli/tests/plugin.rs)
# fails until you do.
#
#   scripts/sync_plugin_skill.sh
set -eu
root=$(cd "$(dirname "$0")/.." && pwd -P)
src=$root/skills/psanim
dst=$root/plugin/skills/psanim
[ -f "$src/SKILL.md" ] || { echo "sync_plugin_skill: no $src/SKILL.md" >&2; exit 1; }
rm -rf "$dst"
mkdir -p "$dst"
# -L: copy what a link points at, so the plugin holds no symlink.
cp -RL "$src/." "$dst/"
echo "copied skills/psanim into plugin/skills/psanim"
