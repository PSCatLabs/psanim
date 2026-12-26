# Releasing psanim

The policy is `SDLC.md` ("Release lifecycle", "Who merges"); this is the
procedure. A release is a GitHub Release with:

| Asset | What it is |
|---|---|
| `psanim-X.Y.Z-aarch64-apple-darwin.tar.gz` | the CLI for macOS on Apple silicon, built on `macos-latest` |
| `psanim-X.Y.Z-x86_64-unknown-linux-gnu.tar.gz` | the CLI for Linux on x86_64, needing glibc 2.28 or newer: built on `ubuntu-latest` with `cargo zigbuild` against glibc 2.28, checked to need no newer symbol, and run in Debian 10 (glibc 2.28) and Debian 12 |
| `psanim-web-X.Y.Z.zip` | the browser engine `psanim.wasm` and the player (`player.js`, `psanim.js`, `drivers.js`, the widget files), with `docs/wasm.md` and `docs/widgets.md` |
| `psanim-X.Y.Z.tgz` | the npm package (`npm/`, [below](#the-npm-package)): the same engine and elements, flat, with TypeScript declarations; the file `publish` sends to npm. Named for `name` in `npm/package.json` (`<name>-X.Y.Z.tgz`) |
| `SHA256SUMS` | the SHA-256 of each of the above |

Each archive also carries `README.md`, psanim's two licences, and under
`third-party/pscat/` PSCat's licences and notices: the engine compiles in
PSCat's fonts (Liberation, TeX Gyre and others), which have their own
licences.

The same approval also publishes a final release to two registries, each
once the owner has set it up: the npm package ([The npm
package](#the-npm-package)) and the crates `psanim` and `psanim-cli` on
crates.io ([crates.io](#cratesio)). A **release candidate**,
`vX.Y.Z-rc.N`, goes through the same steps but publishes only a GitHub
pre-release with every asset, for testers to try before anything reaches
crates.io or npm ([Release candidates](#release-candidates)).
There is no announcement unless the owner sends one. What a release
promises to keep stable is [STABILITY.md](STABILITY.md).

After the one-time setup below (whose npm trusted publisher is added on
the day of the first final release, not ahead of it: [4. The final
release](#4-the-final-release)), a release is: cut or update
`release-X.Y`, run `scripts/release.sh`, merge the pull request it opens,
push the tag, and the owner approves the `release` environment. Agents may do every step
except the approval (and any announcement). Agents act under the owner's
GitHub account, so GitHub would let one approve the environment through
the API: it never does, whatever another session relays.

## The pipeline

`scripts/release.sh X.Y.Z[-rc.N]` opens the release pull request. Run it
on a clean `release-X.Y` that is up to date with `origin`. It refuses:

- on any branch but `release-X.Y` for that version;
- a version that is not newer than every `vX.Y.*` tag, or than the
  branch's own version once that is tagged. In semver order,
  `0.2.0-rc.1` < `0.2.0-rc.2` < `0.2.0` < `0.2.1`;
- a tag that already exists, locally or on `origin`;
- a final `X.Y.0` when no `vX.Y.0-rc.N` tag exists (every `X.Y.0` has a
  candidate);
- a final release when `git-cliff` is not installed (`brew install
  git-cliff` or `cargo install git-cliff`).

It creates `release/vX.Y.Z`, sets the workspace version in `Cargo.toml`
and every workspace member's entry in `Cargo.lock` (and checks that
nothing else in the lock moved and that the lock resolves with `--locked`),
and the version line of `npm/package.json` (one line, checked), and for a final version prepends the release's
section to `CHANGELOG.md` with git-cliff (`cliff.toml`). The section covers
the commits since the previous final release left this history: for a
patch, since the last tag on this branch; for `X.Y.0`, since the previous
release branch was cut. A fix that was cherry-picked into that previous
release is listed again; strike it in the pull request. A candidate leaves
`CHANGELOG.md` alone. It commits `release: X.Y.Z`, pushes, and opens the
pull request against `release-X.Y`. Merging it publishes nothing.

`scripts/release.sh X.Y.Z --dry-run` does everything up to the local
commit and stops: no push, no pull request, no tag. It accepts a
`release-X.Y` that is only local, so it can be tried on a throwaway
branch. It prints how to discard what it made.

Pushing the tag starts `.github/workflows/release.yml`:

| Job | What it does | Permissions |
|---|---|---|
| `verify` | The tag equals `v` + `Cargo.toml`'s version, and the commit is on `origin/release-X.Y`. The `release` environment exists and has a required reviewer (a real release stops if not; a dry run reports it). The quality gate with the pinned toolchain (1.100.1; `SDLC.md`'s `toolchain`, which `verify` reads with `scripts/toolchain.py`, after its `--check`, and hands the later jobs as `RELEASE_TOOLCHAIN`; and `docs/DEVELOPMENT.md`, "Moving the toolchain", says how to move it). `scripts/semver_check.py`: the Rust API against the last version on crates.io ([below](#the-rust-api-check)). Then `cargo publish --dry-run -p psanim -p psanim-cli`: both crates packed, each built from its package (`psanim-cli` against the packed `psanim`), nothing uploaded; their SHA-256s go to `publish`. | `contents: read`, `actions: read` |
| `binaries` | Builds the CLI for each target, checks `psanim --version` prints the version and `psanim check` runs, and packs the archive. For Linux it also fails if any symbol needs a glibc newer than 2.28, and runs the binary in Debian 10 (`--version`, `check`) and Debian 12 (the same, and a GIF render with ffmpeg). | read |
| `wasm` | `scripts/build_wasm.sh`, then `scripts/wasm_smoke.mjs` in Node (which also fails past the module's size budget, or when `docs/wasm.md`, `docs/widgets-guide/web.md` or `npm/README.md` gives a size more than 0.5 MB off, or 0.3 MB gzipped), then the zip. Then the npm package: `scripts/build_npm.sh --no-build --pack npm-pack` (its version equals `Cargo.toml`'s, its files are exactly the expected ones, its size within budget), `scripts/npm_smoke.mjs` (installs the tarball into a fresh project and renders a catalog clock from it in Node), and `npm publish --dry-run`. Packed here, not in `verify`, because this job builds the engine. | read |
| `assemble` | `SHA256SUMS` over the assets, the npm tarball included. | read |
| `draft` | A **draft** GitHub Release with the assets; a pre-release for `-rc.N`. The notes are the version's `CHANGELOG.md` section (a short testing note for a candidate). | `contents: write` |
| `publish` | Runs in the **`release` environment**, so it waits for the owner. Downloads the draft, checks every asset against `SHA256SUMS`, publishes the npm package (below), makes the release public, then publishes `psanim` and `psanim-cli` to crates.io ([below](#cratesio)). For a release candidate it only checks the assets and makes the draft a public pre-release ([Release candidates](#release-candidates)). | `contents: write`, `id-token: write` (npm and crates.io trusted publishing; no candidate step asks for a token) |

`draft` and `publish` run only for a pushed tag, and only while the
repository variable `RELEASE_ENABLED` is `true`. Anything else is a **dry
run** that stops after `assemble`: a manual "Run workflow" on a branch, or
a pull request that changes the pipeline (`release.yml`,
`scripts/release.sh`, `scripts/build_wasm.sh`, `scripts/build_npm.sh`,
`scripts/npm_smoke.mjs`, `npm/`, `cliff.toml`, the workspace `Cargo.toml`
and the two published crates' manifests). A dry run
reports the tag checks without enforcing them.

The draft exists before the approval prompt, so review it (assets, notes,
checksums) before approving.

The final tag also deploys the site (`.github/workflows/pages.yml`): it
renders the gallery from the tag (the version is not part of the film
cache's key, so it can reuse the films main's cache holds and render only
those whose sources differ, when a nightly run on `main` saved films under
the tag's engine id: `docs/DEVELOPMENT.md`, "The deploy and its cache";
not yet seen on a tag) and deploys it, if the
tag is the newest final release (a patch to an older series does not
roll the site back). That deploy does not wait for the `release`
approval. A candidate's tag builds the site as a check and deploys
nothing.

## The plugin

The Claude Code and Codex plugin (`plugin/`, `plugin/README.md`) is
installed straight from the repository's default branch, `main`, through
the marketplaces in `.claude-plugin/` and `.agents/plugins/`. It ships no
binary of its own: its launcher downloads the CLI archive of one release,
the tag in `plugin/psanim-release`, checks it against that release's
`SHA256SUMS`, and runs `psanim mcp` from it. So:

- **The plugin's version is the release it runs.** `plugin/plugin.json`
  (Codex), `plugin/.claude-plugin/plugin.json` (Claude Code) and the pin
  `plugin/psanim-release` say the same version; `scripts/release.sh` sets
  all three with the workspace version, and
  `crates/psanim-cli/tests/plugin.rs` fails if they disagree, if the
  workspace is newer than the plugin, or if the pin names a release older
  than 0.3.0, the first with `psanim mcp`.
- **`release.yml` checks the server**: in `binaries`, each built
  `psanim` must print `psanim-mcp X.Y.Z` for `psanim mcp --version` and
  answer an MCP `initialize`. The archives are unchanged: the server is a
  command of the same binary.
- **`main` must carry the pin forward** (step 5 below), since the
  marketplace reads `main`, not the release branch. Until it does, a new
  install keeps downloading the previous release. A candidate's pin stays
  on its release branch; `main` names finals only.
- Between a release and that step, `main` may name a release that is not
  published yet (it did for 0.3.0, the first with the server): the
  launcher then says the release has no `SHA256SUMS` and that psanim can
  be built from source.

Prebuilt archives exist for macOS on Apple silicon and Linux x86_64 with
glibc 2.28 or newer, so the plugin downloads only there; on any other
platform its launcher says to build psanim and put it on `PATH`.

## Cutting a release

### 1. The release branch

When `main` holds what the release should, cut the branch from it and push
it (`release-*` is protected once, by sdlcify; below):

```sh
git switch main && git pull --ff-only
git switch -c release-X.Y && git push -u origin release-X.Y
```

The first release is **0.2.0** (owner, 2026-12-01), matching the 0.2
milestone: cut `release-0.2` and start at `0.2.0-rc.1`. 0.1.0 is skipped;
`Cargo.toml` said 0.1.0 from the start but it was never released. The
branch is cut when milestone 0.2 is done (its remaining item: #43,
the gallery epic), unless the owner asks for it earlier; the Widgets
milestone (#58) continues independently. The first
final release's `CHANGELOG.md` section lists every commit since the
start, including the branch commits from before squash merges: replace it
by hand in the release pull request with a short summary.

### 2. The review before a candidate

Before each `-rc.N` of an `X.Y.0`, Codex reviews the release branch's diff
against the previous release (the previous final tag, or the whole tree
for the first release), grouped by area (`SDLC.md`, Lifecycle step 8).
Blocking findings are fixed on `main` and cherry-picked.

### 3. A candidate

```sh
git switch release-X.Y && git pull --ff-only
scripts/release.sh X.Y.0-rc.1
```

When CI is green on the pull request, merge it (squash), then tag the
merge commit on the release branch:

```sh
git switch release-X.Y && git pull --ff-only
git tag -a vX.Y.0-rc.1 -m "psanim X.Y.0-rc.1" && git push origin vX.Y.0-rc.1
```

Watch the `release` run (Actions). The `verify` summary says "Real
release candidate ... GitHub pre-release only". When `draft` is done, the
Releases page has a draft marked **Pre-release**; the owner reviews it
and approves the `release` environment. Testers download from
`https://github.com/PSCatLabs/psanim/releases/download/vX.Y.0-rc.1/`
([Testing a candidate](#testing-a-candidate)). Nothing goes to crates.io
or npm.

A problem found in the candidate: fix on `main`, cherry-pick (below), and
cut `-rc.2`.

### 4. The final release

The same, without the suffix: `scripts/release.sh X.Y.0` writes the
`CHANGELOG.md` section (edit its wording in the pull request), the merge
is tagged `vX.Y.0`, the owner approves. The release becomes "latest" and
the site deploys from the tag.

The first final release only: before approving it, while `publish` waits,
the owner adds npm's trusted publisher and closes npm's other ways in
([The npm package](#the-npm-package), "One-time setup", steps 4 and 5;
the configuration expires unless it publishes within 2 days), and checks
that crates.io's `CARGO_REGISTRY_TOKEN` has not expired
([crates.io](#cratesio), "One-time setup", step 2).

### 5. Bring the release forward to main

Tags and release commits live on `release-X.Y`, so `main` does not see
them. After a final release, open a pull request against `main` that
adds the release's own `CHANGELOG.md` section to `main`'s, so the next
release's section starts after it. Bring that one section, never the
release branch's whole file: after a patch to an older series, the
branch's file lacks the newer releases' sections that `main` has, and
taking it would delete them. The section goes above the first older one,
so the file stays newest first. A cherry-pick of the release commit does
not apply either: its version hunks start from the candidate's version,
which `main` never had. After an `X.Y.0`, also set `main`'s version to
`X.Y.0`, so a binary built from `main` does not call itself an older
version.

```sh
V=X.Y.Z
git fetch origin
git switch -c "forward-v$V" origin/main
# The release's section, from its heading to the next one.
git show "origin/release-${V%.*}:CHANGELOG.md" | awk -v v="$V" '
  index($0, "## [" v "]") == 1 {on=1; print; next}
  on && /^## \[/ {exit}
  on {print}' > section.md
# Into main's CHANGELOG.md above the first older section (the first
# release: the release branch's file is the whole of it).
if [ -f CHANGELOG.md ]; then
  awk -v v="$V" '
    function key(s,  a) { split(s, a, "."); return sprintf("%06d%06d%06d", a[1], a[2], a[3]) }
    FNR == NR {sec = sec $0 "\n"; next}
    !done && /^## \[/ { w = $0; sub(/^## \[/, "", w); sub(/\].*/, "", w); if (key(w) < key(v)) {printf "%s", sec; done = 1} }
    {print}
    END {if (!done) printf "%s", sec}' section.md CHANGELOG.md > CHANGELOG.new && mv CHANGELOG.new CHANGELOG.md
else
  git show "origin/release-${V%.*}:CHANGELOG.md" > CHANGELOG.md
fi
rm section.md
# The plugin installs from main: point it at this release (any final, a
# patch included, unless main already names a newer one).
sed -i.bak "s/^  \"version\": \".*\",\$/  \"version\": \"$V\",/" plugin/plugin.json plugin/.claude-plugin/plugin.json
sed -i.bak "s/^v[0-9].*/v$V/" plugin/psanim-release
rm plugin/plugin.json.bak plugin/.claude-plugin/plugin.json.bak plugin/psanim-release.bak
# After X.Y.0 only: the version line under [workspace.package] and the
# members' exact pin on psanim, then the lock, and the npm package's version
# line (a test checks they agree).
sed -i.bak -e '/^\[workspace.package\]/,/^\[/ s/^version = ".*"/version = "X.Y.0"/' \
  -e 's/^psanim = { path = "crates\/psanim", version = "=.*" }$/psanim = { path = "crates\/psanim", version = "=X.Y.0" }/' Cargo.toml && rm Cargo.toml.bak
cargo update --workspace     # rewrites only the workspace members' entries in Cargo.lock
awk -v v="X.Y.0" '/^  "version": / && !done {print "  \"version\": \"" v "\","; done=1; next} {print}' npm/package.json > npm/package.json.new && mv npm/package.json.new npm/package.json
git add CHANGELOG.md Cargo.toml Cargo.lock npm/package.json plugin/plugin.json plugin/.claude-plugin/plugin.json plugin/psanim-release
git commit -m "release: $V, brought forward to main"
```

Read the diff before opening the pull request: `CHANGELOG.md` gains one
section and loses nothing, and the plugin's three files name `$V`. Keep the title: `cliff.toml` skips `release:
X.Y.Z` commits, so the next changelog does not list it.

## Fixes and patches

A fix lands on `main` first, through the usual pull request. Then copy it
to the release branch through a pull request against it:

```sh
git switch -c pick-123 origin/release-X.Y
git cherry-pick -x <the fix's commit on main>
git push -u origin pick-123
gh pr create --base release-X.Y --title "<the fix's title> (from #123)" --body "Cherry-picked from main (#123)."
```

If it does not apply, make the fix on the release branch and bring it
forward to `main` in a pull request of its own.

A patch (`X.Y.Z`, Z > 0) is `scripts/release.sh X.Y.Z` on the branch, with
no candidate unless the patch is risky; then step 5.

## Release candidates

A release candidate puts the CLI, the browser player and the npm package
in testers' hands before the release is published anywhere permanent. It
has to be a public release (Actions artifacts need a GitHub login), so it
is a GitHub **pre-release**, as in PSCat:

| | Release `vX.Y.Z` | Release candidate `vX.Y.Z-rc.N` |
|---|---|---|
| `Cargo.toml`, `Cargo.lock`, `npm/package.json`, the plugin's files | `X.Y.Z` | `X.Y.Z-rc.N` |
| `CHANGELOG.md` | new section | unchanged |
| Gates in `verify` (quality gate, the Rust API check, `cargo publish --dry-run`) and the smoke tests in `binaries` and `wasm` | run | run, the same |
| The archives, the web zip, the npm tarball, `SHA256SUMS` | GitHub Release | GitHub **pre-release** |
| `release` environment approval | yes | yes |
| crates.io, npm | published (once set up) | **never** |
| "Latest" on the Releases page | becomes latest | **never** |
| The site | deploys from the tag | built as a check, not deployed |

The rc version goes in `Cargo.toml` because everything keys on it:
`verify` requires the tag to equal `v` + that version, the archives are
named for it, and `psanim --version` must print it. A candidate built
from an `X.Y.0` `Cargo.toml` would ship binaries that call themselves
`X.Y.0`, under the final's file names with other bytes. `main` never
carries an rc version: the candidate is made on `release-X.Y`.

It still needs the owner's approval because it publishes public binaries
under the project's name.

**What keeps it off crates.io and npm.** Three things in
`.github/workflows/release.yml`'s `publish` job:

- Every registry step (setting up npm, the npm publish, the crates.io
  checkout and toolchain, the index check, the crates.io token and the
  crates' publish) has `if:` on `verify`'s `prerelease` output, so for a
  candidate none runs: no registry token is asked for. A step that does
  run says in the summary that the candidate is a pre-release only.
- Each of those scripts also refuses, before it calls npm or crates.io,
  when the pushed tag or the version (for npm, the tarball's own
  `package.json`) has a pre-release suffix.
- The draft is made with `--prerelease --latest=false`, and publishing
  sends both again, so a candidate never becomes "latest".

Only `-rc.N` (N ≥ 1) is accepted (`scripts/release.sh` and `verify`).
`-beta`, `-alpha` and other semver pre-releases are refused.

### Testing a candidate

The pre-release carries everything a tester needs; the registries are
checked after the first final release.

- **The CLI**: the archive for the platform, checked against
  `SHA256SUMS`:

  ```sh
  B=https://github.com/PSCatLabs/psanim/releases/download/vX.Y.Z-rc.N
  curl -fLO "$B/psanim-X.Y.Z-rc.N-aarch64-apple-darwin.tar.gz" && curl -fLO "$B/SHA256SUMS"
  shasum -a 256 -c SHA256SUMS --ignore-missing     # sha256sum on Linux
  ```

- **The npm package**: the tarball on the pre-release is the exact file
  the `wasm` job smoke-tested. A project installs it from its URL, and npm
  records the URL and the tarball's integrity in `package.json` and the
  lock file until it is changed to the next candidate or the released
  version:

  ```sh
  npm install https://github.com/PSCatLabs/psanim/releases/download/vX.Y.Z-rc.N/psanim-X.Y.Z-rc.N.tgz
  ```

- **The crates**: from the tag's source, which is what `verify` packed.
  `psanim-cli` pins `psanim = "=X.Y.Z-rc.N"`, which is not on crates.io,
  so install it from the tag or from a checkout of it, where the pin
  resolves to the workspace's own `psanim`:

  ```sh
  cargo install --locked --git https://github.com/PSCatLabs/psanim --tag vX.Y.Z-rc.N psanim-cli
  # or, in a checkout of the tag:
  cargo install --locked --path crates/psanim-cli
  ```

  A Rust project tries the library the same way:
  `psanim = { git = "https://github.com/PSCatLabs/psanim", tag = "vX.Y.Z-rc.N" }`.

**The acceptance check for a candidate** (#4, as in PSCat): on a clean
machine, it installs from its pre-release (the archive, `npm install`
of the tarball URL, and `cargo install` from the tag), and `psanim
--version` prints `X.Y.Z-rc.N`. That `crates.io` and npm serve the
release is checked after the first final release
([crates.io](#cratesio), "One-time setup", step 4; [The npm
package](#the-npm-package), "One-time setup").

A fix found in testing merges to `main` as usual, is cherry-picked onto
`release-X.Y`, and becomes `-rc.N+1`. A candidate's pre-release stays up
afterwards, like every release ([Yanking and
deprecating](#yanking-and-deprecating)).

## The npm package

`npm/` builds one package, `psanim` (#205): the wasm engine, its loader,
`<psanim-player>` and `<psanim-widget>` with the Worker they use, TypeScript
declarations and a README. `scripts/build_npm.sh` stages it flat in
`out/npm/package` (the files of `npm/` and `web/`, with the licences and
PSCat's notices) and `--pack DIR` writes `DIR/<name>-X.Y.Z.tgz`. About
7.6 MB packed and 17.7 MB unpacked (7.2 MiB and 16.9 MiB): `scripts/build_npm.sh
--no-build --pack DIR` at `511e12d` (10 December 2026; Rust 1.100.1, Node 24,
npm 11.9 on macOS) wrote 7,561,596 bytes packed and 17,674,355 unpacked, 25
files, and the `wasm-smoke` job on Linux 7,561,636 and 17,673,522 at
`c9c8b1e`. No release's tarball has been measured: 0.2.0 shipped no npm
package. The script fails past a budget (9 MiB and 20 MiB) so growth is a
decision. `docs/wasm.md` says how to use it.

**The name is one setting**: `name` in `npm/package.json`. The scripts and
`release.yml` read it from there (the tarball is `<name>-X.Y.Z.tgz`, with a
scope's `@` dropped and `/` made `-`). The docs' `npm install` and import
lines carry it too, and `crates/psanim/tests/npm_package.rs` fails if one
disagrees. `psanim` was free on npm on 2026-12-07 (`npm view psanim` said
404), so that is the name. To use `@pscatlabs/psanim` instead (the
organisation `pscatlabs` must exist on npm), change `name`, run
`grep -rn 'psanim/widget\|npm install psanim' README.md docs npm` and fix the
lines the test names.

**Versions.** The package's version is the workspace's; `scripts/release.sh`
sets it (and `build_npm.sh` and a test refuse a mismatch). A candidate
`X.Y.0-rc.N` is never published to npm: its tarball is a pre-release
asset ([Testing a candidate](#testing-a-candidate)). A patch to an older
series (0.2.1 once 0.3.0 is out) goes under the npm tag `release-0.2`, so
`latest` never moves back.

**What `publish` does.** Before the release goes public, the `publish` job
sends exactly the tarball the `wasm` job smoke-tested (it is a release asset
under `SHA256SUMS`, which the job has just checked against the draft) with
`npm publish --provenance --access public`, through npm trusted publishing:
no token, the job's OIDC identity. It first asks npm for `name@version`: the
same integrity means a re-run, which skips; another integrity fails (never
replaced); only a definite "not found" publishes. Until the owner has done
the setup below and set the repository variable `NPM_PUBLISH_ENABLED` to
`true`, the step does nothing but print a notice that npm is not set up,
and the tarball is still on the release, installable with
`npm install https://github.com/PSCatLabs/psanim/releases/download/vX.Y.Z/<name>-X.Y.Z.tgz`.

### One-time setup (owner)

Steps 1 to 3 can be done any time before the first final release; steps 4
and 5 belong on the day of that release, because **a new trusted-publisher
configuration expires unless its first publish succeeds within 2 days**.

1. **An npm account with two-factor authentication** (and, for a scoped
   name, the organisation).
2. **Bootstrap the package, once.** npm attaches a trusted publisher only to a
   package that exists (as for PSCat's `pscat`, `PSCatLabs/pscat`'s RELEASING),
   so the first version cannot go through the workflow. Reserve the name with a
   placeholder, and deprecate it:

   ```sh
   mkdir psanim-placeholder && cd psanim-placeholder
   cat > package.json <<'EOF'
   {
     "name": "psanim",
     "version": "0.0.0",
     "description": "Placeholder. The package is published from github.com/PSCatLabs/psanim.",
     "license": "MIT OR Apache-2.0",
     "repository": {"type": "git", "url": "git+https://github.com/PSCatLabs/psanim.git"}
   }
   EOF
   npm login
   npm publish --access public          # npm 11.5.1 or newer
   npm deprecate psanim@0.0.0 "placeholder, not the package"
   ```

   (Use the same `name` as `npm/package.json`.) npm may refuse a name too
   close to an existing package; if it does, that is the reason to choose the
   scoped name.
3. **Turn the npm stage on**, after the `release` environment exists (One-time
   setup, step 1):

   ```sh
   gh variable set NPM_PUBLISH_ENABLED --body true -R PSCatLabs/psanim
   ```

   This is safe ahead of step 4: a release candidate never reaches the npm
   step, and a final release's `publish` job waits for the owner's approval.

On the day of the first final release, once the `vX.Y.0` tag's run has
built the draft and `publish` is waiting for approval, and before approving
it:

4. **Add the trusted publisher**: npmjs.com, the package, Settings, Trusted
   Publisher, GitHub Actions: organisation or user `PSCatLabs`, repository
   `psanim`, workflow filename `release.yml`, environment `release`. Under
   **"Allowed actions (optional)"** tick direct `npm publish`: `npm stage
   publish` is always allowed, and only it is unless this is ticked, but
   `release.yml` runs `npm publish`. npm does not check the configuration
   when it is saved; a mistake shows at the publish. `npm/package.json`'s
   `repository.url` must name the repository exactly (it does:
   `git+https://github.com/PSCatLabs/psanim.git`), and trusted publishing
   needs npm 11.5.1 or newer on Node 22.14.0 or newer (`release.yml` uses
   Node 24).
5. **Close the other ways in**: on the same Settings page, under
   "Publishing access", choose "Require two-factor authentication and
   disallow tokens", so the trusted publisher is the only way in.

Then approve the `release` environment: the release publishes through the
workflow like everything else. Check `npm view <name> dist-tags` (`latest`
is the release; candidates never appear) and that the package's npm page
shows the provenance badge.

If the npm step fails (an option not ticked, a field mistyped), it fails
before the release goes public and before crates.io: fix the configuration
and use "Re-run failed jobs" on the same run. If 2 days pass without a
successful publish, the configuration has expired: add it again (step 4)
and re-run.

A bad npm version is never unpublished: `npm deprecate <name>@X.Y.Z "use
X.Y.Z+1 (reason)"` and ship the fix as the next version, as for a release
(below).

## crates.io

Two crates publish (#4), at the same version as the release:

| Crate | What it is | Install |
|---|---|---|
| [`psanim`](https://crates.io/crates/psanim) | the engine, a library (`docs/rust.md`); it compiles in the pk libraries and the catalog, the visualizers included | `cargo add psanim` |
| [`psanim-cli`](https://crates.io/crates/psanim-cli) | the command-line tool; its binary is `psanim` | `cargo install psanim-cli --locked` |

**The minimum Rust.** Both crates declare `rust-version = "1.88"` (the
workspace `Cargo.toml`), and `cargo install psanim-cli --locked` needs a
Rust that new. CI's `msrv` job (#244) runs `cargo check --locked --workspace`
on that version on every pull request that can change what it checks,
so the release does not find out: `verify` builds with the pinned
1.100.1 and would not notice. A dependency or language feature that
needs a newer Rust fails `msrv`; raise `rust-version` deliberately, in a
pull request that says why, or pick a dependency version that fits. The
README ("Build") and the tester announcements quote the number.

**The toolchain.** The release builds with the toolchain `SDLC.md` pins
(`toolchain`, which `release.yml` reads, #454; `scripts/toolchain.py
--check` fails when a workflow installs any other), and so does the
Pages build, so a new Rust release changes nothing about either. Moving
the pin (`docs/DEVELOPMENT.md`, "Moving the toolchain") renders every film
again, because the compiler is part of the engine id: do it in a pull
request of its own and not in the days before a release, so a nightly run
on `main` has saved the films under the new compiler before a final tag's
Pages run needs them. A candidate and a final release are built with the
same pin.

The binary's crate is `psanim-cli` because `psanim` is the library's name:
`cargo install psanim` fails (a library has no binary to install). Both
names were free on crates.io on 2026-12-07 (its API answered 404 for
`psanim`, `psanim-cli`, `psanim-ffi` and `psanim-wasm`). `psanim-ffi` and
`psanim-wasm` are `publish = false`: a native host builds the static library
from the repository, and the browser engine ships as the web zip and the
npm package, so neither has a crates.io user.

**What a crate carries.** Each `Cargo.toml` has an `include` list: the
code, the licences (symlinks to the repository's), the repository's
`README.md`, and for `psanim` the pk libraries (`lib/`) and the catalog
(`catalog/`, with the visualizers through the symlink
`catalog/visualizers` to `widgets/visualizers/`, but not their audio
fixture) and `build.rs`, which finds the visualizers when a checkout has
no symlinks. The tests stay out: they read the gallery, the docs and fixtures
from the whole repository, so they run from a checkout. About 490 KiB
(`psanim`) and 60 KiB (`psanim-cli`) compressed, far below crates.io's
10 MB limit. `cargo package --list -p psanim` shows the files.

**Versions.** The members depend on the engine through
`[workspace.dependencies]` with an exact version, `psanim = { path =
"crates/psanim", version = "=X.Y.Z" }`, so `psanim-cli` X.Y.Z always builds
with `psanim` X.Y.Z; `scripts/release.sh` moves it with the workspace
version (and checks that `Cargo.toml` changed in exactly those two lines).
**A candidate is never published** to crates.io, as in PSCat: testers
install it from the tag ([Testing a candidate](#testing-a-candidate)).
The publish itself is first exercised by the first final release, and
checked then (One-time setup, step 4).

**What `verify` and `publish` do.** `verify` runs `cargo publish --dry-run
--locked -p psanim -p psanim-cli`: cargo packs both, builds each from its
package (`psanim-cli` against the packed `psanim`, through a local
registry, since it is not on crates.io yet) and uploads nothing. A pull
request that changes the pipeline or the manifests runs the same dry run.
`cargo package` makes the same bytes from the same commit, so `verify`
records each `.crate`'s SHA-256 and `publish` packs again and refuses to
upload anything else. After the release is public, `publish` asks
crates.io's index about each crate: the same checksum at this version
means a re-run, which skips; another checksum fails (never replaced); only
an absent version publishes. With both to go, `publish` runs the one
`cargo publish --no-verify -p psanim -p psanim-cli` that `verify` dry-ran
(`--no-verify`, since `verify` built both from these packages): cargo
uploads `psanim`, waits for the index, then `psanim-cli`. It then waits
until the index lists each with the checksum `verify` recorded. A failed
`psanim-cli` after `psanim` went out: "Re-run failed jobs"; the re-run
skips what is out (the asset check, npm, the release, `psanim`) and
publishes the rest (`psanim-cli` alone, packed against the `psanim` now in
the index; its packed `Cargo.lock` records `psanim`'s checksum, which is the
same). Should the index ever show a version this job uploaded with another
checksum than `verify`'s, the version is fine to use (cargo built it), but
re-runs fail on the mismatch: finish that release by hand, and fix the
packing before the next. Until the owner has done the setup below and set the
repository variable `CRATES_PUBLISH_ENABLED` to `true`, these steps do
nothing but print a notice that crates.io is not set up.

**Credentials.** crates.io trusted publishing: the job trades its OIDC
identity for a token that lasts 30 minutes and is revoked when the job
ends ([`rust-lang/crates-io-auth-action`](https://github.com/rust-lang/crates-io-auth-action)).
crates.io attaches a trusted publisher only to a crate that exists, so the
first release needs an API token instead, as the `release` environment's
secret `CARGO_REGISTRY_TOKEN`; while that secret is set it is used, and
trusted publishing otherwise. Only the `publish` job, in the `release`
environment, can read it.

### The Rust API check

`verify` runs `scripts/semver_check.py` (#406, #773). It compares the
public API of each published crate that has a library with the last version
on crates.io, the highest final one below the version being released (a
patch to an older series is compared with that series), in three ways:

- `cargo semver-checks`, for removed and renamed items, new fields and
  variants that break callers, and the like;
- the two APIs as `cargo public-api` lists them, item by item with their
  types: it shows a function that returns `Box<[u8]>` instead of `Vec<u8>`,
  which the first passes;
- the versions asked for of the crates whose types the API uses (PSCat:
  `pscat::page::Page`, `pscat::host::Value`). Moving to an incompatible one
  breaks callers that name those types.

A yanked version is skipped, since a break may be why it was yanked, unless
it is the only one of its series: `0.4.1` is compared with a yanked `0.4.0`.
`psanim-cli` is only a binary, so it has no Rust API and the script says
so; its commands and flags are reviewed by hand ([STABILITY.md](STABILITY.md)).
What a break does depends on the version, by Cargo's rules for `0.x`:

| Release | A break in the API |
|---|---|
| a patch, `0.3.0` to `0.3.1` (and from 1.0 a minor, `1.2.0` to `1.3.0`) | fails `verify` |
| a minor of `0.x`, `0.3.1` to `0.4.0` (and from 1.0 a major) | passes if the item was `#[deprecated]` in the version compared with, or if the break is recorded; any other fails `verify`. `CHANGELOG.md` must name them all |
| a dry run whose version is already on crates.io (`main` between two releases) | reported only, with the entries still to record: the next version is not chosen yet |

A project that depends on `psanim = "0.3"` gets `0.3.1` from `cargo update`
but never `0.4.0`: that is why the two differ.

**Recording a break.** A break that a minor makes on purpose, without a
deprecation in the release before, goes in
[`rust-api-breaks.toml`](rust-api-breaks.toml), best in the pull request
that makes it. The check prints the entry; add the reason:

```toml
[[break]]
release = "0.4.0"
item = "psanim::Movie::last_frame_ticks"
why = "What replaces it, and why it was not deprecated first."
```

An entry counts for its release only, and stays in the file as the record.
One that matches no break is named in the output and fails nothing. The
listing now and then shows a change that breaks no caller (a bound that was
loosened). Such an entry says `compatible = true`, and is the
only kind a patch release takes; what `cargo semver-checks` finds, or an
incompatible PSCat, cannot be recorded that way.

A candidate `X.Y.Z-rc.N` is judged as `X.Y.Z`, so a break shows at the
first candidate. The release pull request's dry run judges the new version
too, before there is a tag. A check that could not be made (crates.io does
not answer, or a crate does not build) fails: re-run it.

It reads the API with every feature on; `cargo semver-checks` leaves out
those it takes for unstable by name. So `psanim`'s `test-panic`, which is
for tests, counts: its `#[doc(hidden)]` function may change, but removing or
renaming the feature is a break.

What it does not see, so a pass is not a proof:

- a change in what a function does;
- a deprecation, for what is not removed: a new field in a struct or a new
  variant in an enum cannot be announced by one, so in a minor each needs an
  entry;
- derived and automatic trait impls (`Clone`, `Send`), beyond what `cargo
  semver-checks` follows;
- the types of a dependency whose library is named otherwise than its
  package (none today);
- code for another target: it reads the API of the Linux runner's build;
- from 1.0, an addition in a patch release: it looks for breaks only.

To run it by hand: `cargo install --locked cargo-semver-checks --version
0.52.0` and `cargo install --locked cargo-public-api --version 0.53.0`, then
`RUSTUP_TOOLCHAIN=$(python3 scripts/toolchain.py) python3
scripts/semver_check.py` (`--release` to judge the version in `Cargo.toml`
as one being released). No nightly toolchain is needed.

### One-time setup (owner)

Steps 1 to 3 can be done any time before the first final release; step 4
is that release, and steps 5 and 6 follow it.

1. **A crates.io account** (log in with GitHub at crates.io) with a
   verified email address; crates.io refuses a publish without one.
2. **A token for the first publish.** crates.io, Account Settings, API
   Tokens, New Token: name `psanim release bootstrap`, an expiry date that
   covers the planned day of the first final release with a few days to
   spare (made before the first candidate, it must outlive the candidates
   too; if the release slips past it, make a new token and set the secret
   again), scope `publish-new` and `publish-update`, crates `psanim` and
   `psanim-cli` (the pattern `psanim*` would also match). Store it in the
   `release` environment, not as a repository secret:

   ```sh
   gh secret set CARGO_REGISTRY_TOKEN --env release -R PSCatLabs/psanim   # paste the token
   ```
3. **Turn the crates.io stage on**, after the `release` environment exists
   (One-time setup, step 1):

   ```sh
   gh variable set CRATES_PUBLISH_ENABLED --body true -R PSCatLabs/psanim
   ```
4. **The first final release** publishes both crates with that token at
   the owner's approval (a candidate never publishes, so the token waits
   for the final). Check `cargo install psanim-cli --locked --version
   X.Y.Z` on a clean machine.
5. **Add the trusted publishers**: on crates.io, for each of `psanim` and
   `psanim-cli`, Settings, Trusted Publishing, Add, GitHub: repository
   owner `PSCatLabs`, repository `psanim`, workflow filename `release.yml`,
   environment `release`.
6. **Remove the token**: `gh secret delete CARGO_REGISTRY_TOKEN --env
   release -R PSCatLabs/psanim`, and revoke it on crates.io. From then on
   each release publishes through trusted publishing.

A crate owner added later (`cargo owner --add`) can publish too; keep the
owners to the owner's account.

**A bad crate version is never replaced**: crates.io refuses a version that
was ever published, even yanked. Yank it (`cargo yank --version X.Y.Z
psanim-cli`, and `psanim` if it is the broken one): existing lock files keep
working, new resolutions skip it. Then ship the fix as the next version, as
for a release (below). A publish that failed halfway (`psanim` out,
`psanim-cli` not) is not bad: re-run the failed job.

## Yanking and deprecating

Nothing published is deleted or replaced. Tags are never moved or deleted.

- **A bad release**: edit its notes to start with "**Deprecated:** use
  X.Y.Z+1 (reason)", and ship the fix as the next version. Do not delete
  the release or its assets: `SHA256SUMS` and anyone's pinned download
  refer to them.
- **A release published by mistake** is deprecated the same way.
- **A registry version** (npm, crates.io) cannot be reused or replaced:
  deprecate it on npm, yank it on crates.io ([crates.io](#cratesio)), and
  release the next version.
- **A failed run**: use "Re-run failed jobs" on the same run. `draft`
  refreshes a draft it made before; it never touches a published
  release, and fails if one exists for the tag. A tag that points at the
  wrong commit is not moved: release the next version.
- **The site** after a bad release: run Pages by hand from the last good
  release tag ("Use workflow from" → the tag).

## One-time setup (owner)

These change repository settings. Steps 1 to 3 and 5 are the owner's
(1081450 is `gh api users/jeromebanks --jq .id`); step 4 is applied by the
`sdlcify` skill, which an agent may run.

1. **The `release` environment**, with the owner as its required
   reviewer. Self-review is allowed (the owner may push the tag and
   approve it; this is a single-maintainer repository); admins cannot
   bypass it; only `v*` tags may deploy to it.

   ```sh
   gh api -X PUT repos/PSCatLabs/psanim/environments/release --input - <<'EOF'
   {
     "reviewers": [{"type": "User", "id": 1081450}],
     "prevent_self_review": false,
     "can_admins_bypass": false,
     "deployment_branch_policy": {"protected_branches": false, "custom_branch_policies": true}
   }
   EOF
   gh api -X POST repos/PSCatLabs/psanim/environments/release/deployment-branch-policies -f name='v*' -f type=tag
   ```

2. **Let the site deploy from release tags.** The `github-pages`
   environment admits only `main` today, so a tag's deploy would be
   refused. Add the tag rule (keep `main`, for a manual deploy from it):

   ```sh
   gh api -X POST repos/PSCatLabs/psanim/environments/github-pages/deployment-branch-policies -f name='v*' -f type=tag
   ```

3. **Turn the pipeline on**, after step 1 and never before it. A job
   that names an environment which does not exist makes it, with no
   protection, so `publish` would run without an approval; `verify`
   refuses a real release when the environment has no required reviewer,
   but do the steps in order. Until this variable is `true`, a tag runs a
   dry run only:

   ```sh
   gh variable set RELEASE_ENABLED --body true -R PSCatLabs/psanim
   ```

4. **Protect the release branches** like `main`: a pull request and the
   `ci-ok` check, no approvals, no force-pushes, no deletions, admins may
   bypass. `sdlcify` applies this ruleset (its Phase 4, item 8, because
   `SDLC.md` sets `release_branches.glob`) whenever it runs, and reads it
   back; it is not an owner step. The payload it sends is this one:

   ```sh
   gh api -X POST repos/PSCatLabs/psanim/rulesets --input - <<'EOF'
   {
     "name": "release branches",
     "target": "branch",
     "enforcement": "active",
     "conditions": {"ref_name": {"include": ["refs/heads/release-*"], "exclude": []}},
     "rules": [
       {"type": "deletion"},
       {"type": "non_fast_forward"},
       {"type": "pull_request", "parameters": {"required_approving_review_count": 0, "dismiss_stale_reviews_on_push": false, "require_code_owner_review": false, "require_last_push_approval": false, "required_review_thread_resolution": false}},
       {"type": "required_status_checks", "parameters": {"strict_required_status_checks_policy": false, "required_status_checks": [{"context": "ci-ok"}]}}
     ],
     "bypass_actors": [{"actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always"}]
   }
   EOF
   ```

   Admins bypass it, as they do `main`'s protection. Agents act under the
   owner's account, so the rule that keeps their changes to a release
   branch in pull requests is `SDLC.md`, not this ruleset.

5. **Release tags cannot be moved or deleted** (optional, recommended):

   ```sh
   gh api -X POST repos/PSCatLabs/psanim/rulesets --input - <<'EOF'
   {
     "name": "release tags",
     "target": "tag",
     "enforcement": "active",
     "conditions": {"ref_name": {"include": ["refs/tags/v*"], "exclude": []}},
     "rules": [{"type": "deletion"}, {"type": "non_fast_forward"}, {"type": "update"}],
     "bypass_actors": []
   }
   EOF
   ```

Read each back (`gh api repos/PSCatLabs/psanim/environments/release`,
`gh api repos/PSCatLabs/psanim/rulesets`) after applying it.
