#!/usr/bin/env bash
# release.sh X.Y.Z[-rc.N] [--dry-run]: open the release PR for psanim X.Y.Z.
#
#   scripts/release.sh 0.2.0-rc.1             # a release candidate
#   scripts/release.sh 0.2.0                  # the final release
#   scripts/release.sh 0.2.1                  # a patch
#   scripts/release.sh 0.2.0-rc.1 --dry-run   # everything up to the local commit
#
# Run it on a clean, up-to-date release-X.Y branch (docs/RELEASING.md says
# how to cut one). It:
#   1. refuses unless the branch is release-X.Y for this version, the version
#      is newer than every vX.Y.* tag and than the branch's own version once
#      that is tagged, the tag vX.Y.Z does not exist, and (for a final X.Y.0)
#      some vX.Y.0-rc.N tag does: every X.Y.0 gets at least one candidate;
#   2. creates the branch release/vX.Y.Z;
#   3. sets the workspace version in Cargo.toml (and the members' exact pin
#      on psanim, [workspace.dependencies]) and every workspace member's
#      entry in Cargo.lock, checks nothing else in the lock moved, and checks
#      the lock resolves under --locked, as the tag's build needs; and the
#      npm package's version (npm/package.json, one line), which moves with it;
#      and the plugin's version (plugin/plugin.json, plugin/.claude-plugin/plugin.json)
#      and the release its launcher downloads (plugin/psanim-release);
#   4. for a final version, prepends its section to CHANGELOG.md with
#      git-cliff (cliff.toml), over the commits since the previous final
#      release's fork point (tags live on release branches, so main's history
#      does not hold them); a candidate leaves CHANGELOG.md alone;
#   5. commits "release: X.Y.Z", pushes release/vX.Y.Z and opens a PR
#      against release-X.Y.
#
# --dry-run does steps 1 to 4 and the commit, then stops: nothing is pushed,
# no PR is opened, no tag is made. It also accepts a release-X.Y branch that
# is not on origin yet, so the script can be tried on a local throwaway
# branch. Discard the result with
#   git switch release-X.Y && git branch -D release/vX.Y.Z
#
# Merging the PR publishes nothing. The tag does, after the owner's approval:
#   git switch release-X.Y && git pull --ff-only
#   git tag -a vX.Y.Z -m "psanim X.Y.Z" && git push origin vX.Y.Z
# starts .github/workflows/release.yml (docs/RELEASING.md).
#
# Written for the bash 3.2 that macOS ships: no mapfile, no heredoc inside $(...).
set -euo pipefail

die() { echo "release.sh: $*" >&2; exit 1; }
usage="usage: scripts/release.sh X.Y.Z|X.Y.Z-rc.N [--dry-run]"

VERSION="${1:-}"
[[ -n "$VERSION" && "$VERSION" != -* ]] || die "$usage"
shift
DRY=0
for arg in "$@"; do
  case "$arg" in
    --dry-run) DRY=1 ;;
    *) die "unknown option $arg ($usage)" ;;
  esac
done

semver_re='^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-rc\.([1-9][0-9]*))?$'
[[ "$VERSION" =~ $semver_re ]] || die "$VERSION is not X.Y.Z or X.Y.Z-rc.N"
MAJOR=${BASH_REMATCH[1]} MINOR=${BASH_REMATCH[2]} PATCH=${BASH_REMATCH[3]}
PRERELEASE=0
[[ -n "${BASH_REMATCH[4]}" ]] && PRERELEASE=1
SERIES="$MAJOR.$MINOR"
TAG="v$VERSION"
BRANCH="release/$TAG"
BASE="release-$SERIES"

# key VERSION: a sortable key, so that 0.2.0-rc.1 < 0.2.0-rc.2 < 0.2.0 < 0.2.1.
key() {
  [[ "$1" =~ $semver_re ]] || return 1
  printf '%06d.%06d.%06d.%06d\n' "${BASH_REMATCH[1]}" "${BASH_REMATCH[2]}" "${BASH_REMATCH[3]}" \
    "${BASH_REMATCH[5]:-999999}"
}
# newer A B: A sorts after B.
newer() { [[ "$(key "$1")" > "$(key "$2")" ]]; }

ROOT=$(git rev-parse --show-toplevel)
cd "$ROOT"

cargo_version() {
  awk '/^\[workspace\.package\]/{p=1; next} /^\[/{p=0} p && /^version *=/{gsub(/.*= *"|".*/, ""); print; exit}' Cargo.toml
}
CURRENT=$(cargo_version)
[[ -n "$CURRENT" ]] || die "no version under [workspace.package] in Cargo.toml"

[[ -z "$(git status --porcelain --untracked-files=no)" ]] || die "the working tree has uncommitted changes"
[[ "$(git branch --show-current)" == "$BASE" ]] ||
  die "run this from $BASE (on $(git branch --show-current)); docs/RELEASING.md says how to cut it"

if [[ -z "${RELEASE_SKIP_FETCH:-}" ]]; then
  git fetch --quiet --tags origin
  if git rev-parse -q --verify "refs/remotes/origin/$BASE" >/dev/null; then
    git fetch --quiet origin "$BASE"
    [[ "$(git rev-parse HEAD)" == "$(git rev-parse "origin/$BASE")" ]] || die "$BASE is not up to date with origin/$BASE"
  elif [[ "$DRY" == 1 ]]; then
    echo "release.sh: origin has no $BASE; going on because this is a dry run" >&2
  else
    die "origin has no $BASE; push the release branch first (docs/RELEASING.md)"
  fi
  [[ -z "$(git ls-remote --tags origin "refs/tags/$TAG")" ]] || die "the tag $TAG already exists on origin"
fi
! git rev-parse -q --verify "refs/tags/$TAG" >/dev/null || die "the tag $TAG already exists"
! git rev-parse -q --verify "refs/heads/$BRANCH" >/dev/null || die "the branch $BRANCH already exists"

# Newer than everything already released in this series, and than the
# branch's version if that was released. (An untagged version, such as the
# 0.1.0 psanim started with, was never released, so it does not count.)
for t in $(git tag -l "v$SERIES.*"); do
  v=${t#v}
  key "$v" >/dev/null || continue
  newer "$VERSION" "$v" || die "$VERSION is not newer than the existing release $t"
done
if git rev-parse -q --verify "refs/tags/v$CURRENT" >/dev/null; then
  newer "$VERSION" "$CURRENT" || die "$VERSION is not newer than the current version $CURRENT"
fi
if [[ "$PRERELEASE" == 0 && "$PATCH" == 0 && -z "$(git tag -l "v$SERIES.0-rc.*")" ]]; then
  die "$VERSION needs a release candidate first: scripts/release.sh $SERIES.0-rc.1 (SDLC.md, \"Release lifecycle\")"
fi

HAVE_CLIFF=1
command -v git-cliff >/dev/null || HAVE_CLIFF=0
if [[ "$PRERELEASE" == 0 && "$HAVE_CLIFF" == 0 && "$DRY" == 0 ]]; then
  die "git-cliff is not installed, and a release needs it for CHANGELOG.md (brew install git-cliff, or cargo install git-cliff)"
fi

# Every workspace member inherits the workspace version, so each has an entry
# in Cargo.lock to move. Listed before the bump, while the lock is good.
MEMBERS=$(cargo metadata --format-version 1 --no-deps --locked |
  python3 -c 'import json,sys; print(" ".join(p["name"] for p in json.load(sys.stdin)["packages"]))') ||
  die "cannot list the workspace members (cargo metadata)"
NMEMBERS=$(echo "$MEMBERS" | wc -w | tr -d ' ')
[[ "$NMEMBERS" -gt 0 ]] || die "cargo metadata listed no workspace members"

git switch --quiet -c "$BRANCH"
CHANGED="Cargo.toml Cargo.lock"

echo "==> Setting the version to $VERSION (was $CURRENT)"
if [[ "$VERSION" != "$CURRENT" ]]; then
  awk -v v="$VERSION" '
    /^\[workspace\.package\]/ {p=1; print; next}
    /^\[/ {p=0}
    p && !done && /^version *=/ {print "version = \"" v "\""; done=1; next}
    {print}' Cargo.toml >Cargo.toml.new && mv Cargo.toml.new Cargo.toml
  # The members' exact pin on the engine ([workspace.dependencies], #4), so
  # the published psanim-cli X.Y.Z depends on psanim X.Y.Z.
  PIN_RE='^psanim = \{ path = "crates/psanim", version = "=[^"]*" \}$'
  [[ "$(grep -cE "$PIN_RE" Cargo.toml)" == 1 ]] || die "Cargo.toml has not exactly one psanim pin line ($PIN_RE)"
  awk -v v="$VERSION" '
    /^psanim = \{ path = "crates\/psanim", version = "=[^"]*" \}$/ {print "psanim = { path = \"crates/psanim\", version = \"=" v "\" }"; next}
    {print}' Cargo.toml >Cargo.toml.new && mv Cargo.toml.new Cargo.toml
  grep -qx "psanim = { path = \"crates/psanim\", version = \"=$VERSION\" }" Cargo.toml || die "Cargo.toml's psanim pin did not take =$VERSION"
  awk -v v="$VERSION" -v members="$MEMBERS" '
    BEGIN {n = split(members, m, " "); for (i = 1; i <= n; i++) member["name = \"" m[i] "\""] = 1}
    $0 in member {print; want=1; next}
    want && /^version = / {print "version = \"" v "\""; want=0; next}
    {want=0; print}' Cargo.lock >Cargo.lock.new && mv Cargo.lock.new Cargo.lock
  [[ "$(cargo_version)" == "$VERSION" ]] || die "Cargo.toml did not take the new version"
  # Exactly the workspace version line and the psanim pin in Cargo.toml, and
  # one line per member in Cargo.lock: nothing else (the pscat version above
  # all) moves.
  [[ "$(git diff --numstat -- Cargo.toml)" == $'2\t2\tCargo.toml' ]] || die "Cargo.toml changed in more than its version line and the psanim pin"
  [[ "$(git diff --numstat -- Cargo.lock)" == "$NMEMBERS"$'\t'"$NMEMBERS"$'\tCargo.lock' ]] ||
    die "Cargo.lock changed in other than the $NMEMBERS workspace entries ($MEMBERS)"
  # A full resolve, as the tag's `cargo ... --locked` does: --no-deps would
  # not notice a member left at the old version.
  cargo metadata --format-version 1 --locked >/dev/null || die "Cargo.lock does not match Cargo.toml (cargo metadata --locked)"
fi

# The npm package's version is the workspace's (#205): one line of
# npm/package.json, as for Cargo.toml.
NPM_JSON=npm/package.json
if [[ -f "$NPM_JSON" ]]; then
  [[ "$(grep -c '^  "version": ' "$NPM_JSON")" == 1 ]] || die "$NPM_JSON has not exactly one top-level version line"
  if ! grep -q "^  \"version\": \"$VERSION\",\$" "$NPM_JSON"; then
    echo "==> Setting $NPM_JSON's version to $VERSION"
    awk -v v="$VERSION" '/^  "version": / && !done {print "  \"version\": \"" v "\","; done=1; next} {print}' "$NPM_JSON" >"$NPM_JSON.new" &&
      mv "$NPM_JSON.new" "$NPM_JSON"
    [[ "$(git diff --numstat -- "$NPM_JSON")" == $'1\t1\t'"$NPM_JSON" ]] || die "$NPM_JSON changed in more than its version line"
  fi
  CHANGED="$CHANGED $NPM_JSON"
fi

# The plugin (plugin/, docs/RELEASING.md "The plugin"): its version in both
# manifests and the tag its launcher downloads follow the release, so the
# plugin installed from this tag runs this release's binary.
# crates/psanim-cli/tests/plugin.rs checks the three agree.
if [[ -f plugin/psanim-release ]]; then
  echo "==> plugin/: version $VERSION, downloads v$VERSION"
  for f in plugin/plugin.json plugin/.claude-plugin/plugin.json; do
    awk -v v="$VERSION" '
      !done && /^  "version": "[^"]*",$/ {print "  \"version\": \"" v "\","; done=1; next}
      {print}' "$f" >"$f.new" && mv "$f.new" "$f"
    grep -q "^  \"version\": \"$VERSION\",\$" "$f" || die "$f did not take the version $VERSION"
  done
  awk -v t="v$VERSION" '
    !done && !/^[[:space:]]*#/ && NF {print t; done=1; next}
    {print}' plugin/psanim-release >plugin/psanim-release.new && mv plugin/psanim-release.new plugin/psanim-release
  [[ "$(grep -v '^[[:space:]]*#' plugin/psanim-release | grep .)" == "v$VERSION" ]] || die "plugin/psanim-release did not take v$VERSION"
  CHANGED="$CHANGED plugin/plugin.json plugin/.claude-plugin/plugin.json plugin/psanim-release"
fi

if [[ "$PRERELEASE" == 1 ]]; then
  echo "==> CHANGELOG.md: unchanged for a release candidate"
elif [[ "$HAVE_CLIFF" == 0 ]]; then
  echo "==> CHANGELOG.md: NOT WRITTEN, git-cliff is not installed (brew install git-cliff); a real run refuses" >&2
else
  # The previous final release: the newest final vA.B.C below this one. Its
  # tag is on a release branch, so the range starts where that branch left
  # this history (for a patch, the tag itself).
  PREV=""
  for t in $(git tag -l 'v*'); do
    v=${t#v}
    [[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || continue
    newer "$VERSION" "$v" || continue
    [[ -z "$PREV" ]] || newer "$v" "${PREV#v}" || continue
    PREV=$t
  done
  if [[ -n "$PREV" ]]; then
    RANGE="$(git merge-base HEAD "$PREV")..HEAD"
    echo "==> CHANGELOG.md: the commits since $PREV ($RANGE)"
  else
    RANGE=""
    echo "==> CHANGELOG.md: the first release, every commit"
  fi
  CLIFF_OUT=(--output CHANGELOG.md)
  [[ -f CHANGELOG.md ]] && CLIFF_OUT=(--prepend CHANGELOG.md)
  if [[ -n "$RANGE" ]]; then
    git cliff --tag "$TAG" "${CLIFF_OUT[@]}" "$RANGE"
  else
    git cliff --tag "$TAG" "${CLIFF_OUT[@]}"
  fi
  grep -q "^## \[$VERSION\]" CHANGELOG.md || die "git-cliff wrote no section for $VERSION"
  CHANGED="$CHANGED CHANGELOG.md"
fi

# shellcheck disable=SC2086 # CHANGED is a list of plain file names
git add -- $CHANGED
git diff --cached --quiet && die "nothing changed: $VERSION is already the version and no changelog was written"
git commit --quiet -m "release: $VERSION"
echo "==> Committed \"release: $VERSION\" on $BRANCH"

if [[ "$DRY" == 1 ]]; then
  echo "Dry run: nothing pushed, no PR, no tag. Review with: git show --stat HEAD"
  echo "Discard with: git switch $BASE && git branch -D $BRANCH"
  exit 0
fi

git push -u origin "$BRANCH"
if [[ "$PRERELEASE" == 1 ]]; then
  TITLE="release: $VERSION (release candidate)"
  WHAT="This PR sets the version (Cargo.toml, Cargo.lock, npm/package.json) only; a release candidate adds no CHANGELOG.md section."
  AFTER="a GitHub **pre-release** with the CLI archives, the browser player and the npm package, for testing; the npm package, under the \`next\` tag once npm is set up; and the crates \`psanim\` and \`psanim-cli\` as the pre-release $VERSION on crates.io once that is set up (\`cargo install psanim-cli --locked --version $VERSION\`). It never becomes the latest release."
else
  TITLE="release: $VERSION"
  WHAT="This PR sets the version (Cargo.toml, Cargo.lock, npm/package.json) and adds the CHANGELOG.md section; polish the wording here."
  AFTER="the GitHub Release with the CLI archives and the browser player, the npm package is published to npm and the crates \`psanim\` and \`psanim-cli\` to crates.io (each once the owner has set it up), and the site deploys from the tag."
fi
# read, not $(cat <<EOF): macOS /bin/bash 3.2 misparses an apostrophe in a
# heredoc inside $(...).
read -r -d '' BODY <<EOF || true
Release psanim $VERSION, opened by \`scripts/release.sh $VERSION\` on \`$BASE\`.
The procedure is [docs/RELEASING.md](docs/RELEASING.md).

$WHAT
**Merging publishes nothing.** After the merge, push the tag \`$TAG\` on
\`$BASE\`. That builds and drafts; when the owner approves the \`release\`
environment, it publishes $AFTER

## Checklist

- [ ] CI is green
- [ ] For an X.Y.0 candidate: the full Codex pass over the release branch is done and its blocking findings fixed (SDLC.md, Lifecycle step 8)
- [ ] After merging: tag on \`$BASE\`, watch \`release.yml\`, review the draft release
- [ ] The owner approves the \`release\` environment (only the owner; a relayed approval does not count)
- [ ] After a final release: bring CHANGELOG.md (and the version, for X.Y.0) forward to main (docs/RELEASING.md)
EOF
gh pr create --base "$BASE" --head "$BRANCH" --title "$TITLE" --body "$BODY"
