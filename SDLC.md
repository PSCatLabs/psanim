---
sdlcify_version: 1
repo: PSCatLabs/psanim
default_branch: main
generated: 2026-12-01
skills_source:
  repo: PSCatLabs/pscat
  commit: 416b9341
quality_gate: "cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && bash scripts/test.sh && bash scripts/ffi_smoke.sh"
toolchain: "1.100.1"
development_branch: main
release_branches:
  pattern: "release-X.Y"
  glob: "release-*"
  cut_from: main
  backport: cherry-pick-x
  ruleset: sdlcify
merge_policy:
  mode: agent-full
  owner_only:
    - "approve the release environment (publishes the GitHub Release, pre-releases included)"
    - "approve sending any announcement"
required_status_checks:
  - ci-ok
branch_protection:
  required_approving_review_count: 0
  require_up_to_date: false
  enforce_admins: false
  allow_force_pushes: false
  allow_deletions: false
merge_button:
  squash_merge: true
  merge_commit: false
  rebase_merge: false
  delete_branch_on_merge: true
independent_review:
  all_paths: true
  codex_timing: wave-batch
  deferred_label: codex-deferred
  max_rounds: 2
  wave_batch_max_prs: 5
  wave_batch_max_changed_lines: 2000
release:
  process_doc: docs/RELEASING.md
  environment: release
  tag_pattern: "v*"
  rc_policy: major-only
  tag_ruleset: true
  registries: ["npm", "crates.io"]
  site:
    workflow: .github/workflows/pages.yml
    deploys_on: release-tag
work_issue:
  branch_prefixes: {feature: feature, bug: fix}
  notes_dir: null
  references:
    rules_doc: CLAUDE.md
    merge_checklist: docs/merge-checklist.md
---

# SDLC — psanim

This file is generated and owned by the `sdlcify` skill. It's both the
human-readable description of how this repo's software development
lifecycle works *and* the config `sdlcify` and the `work-issue` skill read
on every run — edit the frontmatter above to change policy, then re-run
`sdlcify` to apply it to GitHub. Prose between `sdlc:repo-local` markers is
this repo's own and survives regeneration.
The `sdlcify` and `work-issue` skills here are copies of
`PSCatLabs/pscat` at `416b9341` (`skills_source`); a later
sync starts from that commit.

## Lifecycle

1. **Issue first.** Nontrivial work gets a `gh issue create` before any
   code — what and why, even a few sentences.
2. **Feature branch from `main`, not `main`
   directly.** `main` is the development branch: every PR
   targets it, including outside contributors' and bots'. `git checkout -b
   feature/<slug> origin/main` (`fix/<slug>`
   for bugs). There are no long-lived feature branches. A large epic may use
   a short-lived branch: bring `main` into it with a plain
   `git merge` pushed directly (never a squash PR, which loses the shared
   history), and land it on `main` once. The `work-issue`
   skill names the branch `feature/<N>-<slug>` (`fix/...` for a
   bug) and its worktree
   `../<repo folder>-issue-<N>`, and resumes a run by that suffix.
   A fix for a shipped release lands on `main` first and is
   cherry-picked to its release branch ("Release lifecycle").
3. **Plan, reviewed before implementation starts.** Write the approach
   down; get it reviewed (`advisor` or an equivalent second opinion)
   before writing code — catch a bad approach while it's still cheap to
   change.
4. **Implement**, commit at coherent checkpoints, not one giant commit.
5. **Quality gate clean before opening a PR**: `cargo fmt --all -- --check
   && cargo clippy --all-targets -- -D warnings && bash scripts/test.sh &&
   bash scripts/ffi_smoke.sh` —
   the same checks CI runs, so the PR isn't the first
   place a break shows up. The string is `quality_gate` in the frontmatter
   above.
   CI pins the toolchain to `1.100.1` (`toolchain`); the gate runs with
   the same version.
6. **Diff reviewed** before the PR is called done — a second look at the
   actual changes, not just the plan.
7. **Open the PR**, referencing the issue (`Closes #N`; `Refs #N` for
   partial or related work, since GitHub closes an issue on any closing
   keyword, even in "does not fix #N"), with a summary and a test plan.
8. **Independent review** — a reviewer with no context from
   implementation checks the diff cold. Must come back clean to proceed:
   **clean** means no open blocking finding, and every other finding has a
   written response.
   Every PR gets the same reviewer, whatever it touches
   (`independent_review.all_paths: true`):
   - **Cross-family** (a reviewer from another model family, e.g. Codex)
     on every PR. A visible change still gets the perceptual review when
     `visible_change_review` is set.
   **Batched per wave** (`codex_timing: wave-batch`): when several PRs are
   ready together, the session that dispatched them merges them into one
   local integration branch off `main`, runs the full gate
   on it, and runs **one** combined cross-family review over it, before any
   of them merges. A batch holds up to `wave_batch_max_prs`
   (5) PRs or `wave_batch_max_changed_lines`
   (2000) changed lines, whichever comes first,
   grouped by area so the reviewer has context. Each round is recorded on
   every PR in the batch (the findings that concern it and what was done),
   fixes go on the PRs' own branches, and then the PRs merge one by one. A
   PR that is ready alone is reviewed on its own, as under `before-merge`.
   **Under every timing**: a full cross-family pass over each release
   branch's diff against the previous release runs before every release
   candidate. A finding category that appears a third time gets a lint, a
   test or a checklist entry.
   **When the cross-family reviewer is unavailable** (a quota or usage
   limit, an auth failure, or its runtime down after the stale-runtime
   checks), its review is **deferred**, never a reason to stop: the PR gets
   an independent blank-context agent review instead, merges on green CI plus
   that review, says "Codex review deferred (unavailable), batch review
   pending" in its body, and is labelled `codex-deferred`
   (`independent_review.deferred_label`). When the reviewer is back, the
   dispatcher batch-reviews every merged PR with that label, grouped by area
   as in the pre-release pass; findings become fix PRs and the label comes
   off each PR once it is reviewed. No release candidate is tagged while a
   merged PR in its range still carries the label.

   **At most `max_rounds` (2) review rounds**, counting from 1.
   After the last round, only a **blocking defect** blocks the merge: wrong
   output on realistic input, a crash or panic, an exploitable security or
   data-loss defect, or a regression of behaviour that worked before for
   realistic input. Every other open finding
   is answered in the round's table and listed as a proposed follow-up. A
   fix for a blocking finding made after the last round is pushed, and gets
   one confirmation review limited to that fix; if that one still finds a
   blocking defect, the PR stops without merging and goes to the owner.
   When a finding turns on how a reference implementation behaves, run it
   and quote the output in the response instead of arguing it over another
   round.
   **Nitpicks don't block.** From round 2 on, a finding the agent doing the
   work judges a nitpick does not block, even if it is technically a
   correctness defect the PR introduced. A nitpick is an edge case that only
   crafted input reaches and does no harm beyond a small, bounded
   difference. What still blocks is a blocking defect, the list above. The
   agent proposes each
   nitpick as a follow-up marked `codex-nitpick` with the reviewer's repro,
   and may instead fix one whose fix is one line and pinned by a test.
   <!-- sdlc:repo-local:start review-detail -->
   **psanim specifics.**
   - **Codex reviews every pull request before the merge**, whatever it
     touches, as the owner put it: "merge after codex reviews"
     (`all_paths: true`, with `codex_timing: wave-batch`). PSCat moved most
     of its pull requests to review after merge, with a daily batched Codex
     review of the new commits on `main`; the owner has not chosen that for
     psanim, and changing to it is a change to this file. The deferred
     path for an unavailable Codex and the "nitpicks don't block" rule, as
     written above, are the owner's decisions of 2026-12-01.
   - **How to ask.** Read-only, with specific questions, asking for
     findings, not a job id. Reproduce a finding before fixing it.
   - **Areas.** A wave batch, a deferred batch and the pass before a
     release candidate group by area: engine, libraries, gallery, docs,
     workflows.
   - **Rounds.** Round 2 reviews only the fix diff. Each round tallies its
     findings by category, which is how a third repeat is noticed.
   - **The pass before a candidate** covers the whole tree for the first
     release, and its blocking findings are fixed on `main` and
     cherry-picked (`docs/RELEASING.md`, "The review before a candidate").
   <!-- sdlc:repo-local:end review-detail -->
9. **Merge**, per `merge_policy.mode` (`agent-full`).
   `agent-full`: an agent merges any PR once CI is green and independent
   review is clean, regardless of diff size or which files it touches.
   Every merge also follows `docs/merge-checklist.md`
   (`work_issue.references.merge_checklist`): its items are done before the
   merge, an item it says goes to the owner makes the PR tier (c), and its
   after-merge items run right after the merge.
   The only steps an agent never takes are the owner's
   (`merge_policy.owner_only`): approving the `release` environment, and
   approving sending any announcement. If
   `agent-full` turns out to be too permissive, tighten `merge_policy.mode`
   to `size-and-risk-bar` and re-run `sdlcify`.
10. **Post-merge cleanup**: delete the remote branch, remove the local
    worktree if one was used, confirm the issue auto-closed, and check that
    CI on `main` went green for the merge commit.

## Branch protection (enforced on GitHub, not just convention)

`main` requires: a PR before merging, the `ci-ok`
check(s) passing, 0 approving review(s), no force-pushes, no
deletions. Admin bypass is on (`enforce_admins: false`).
Release branches (`release-*`) get the same protection, as a
ruleset sdlcify applies (Phase 4).
See the frontmatter above for the exact values currently applied; this
prose is a summary, not the source of truth.

**Up-to-date branches are not required** (`require_up_to_date: false`,
GitHub's `required_status_checks.strict`). A PR may merge while it is
behind `main`, so a PR's last green CI run is not re-run
against a moving branch. Strict mode forces an update-branch-and-rerun
cycle on almost every PR when several agents merge in parallel. The safety
net is CI on every push to `main`: after merging, the merger
checks that the push run for its merge commit went green and stops and
reports if it did not. The intended long-term replacement is a merge queue,
which needs an organization-owned repo; when this repo moves to one, switch
to the queue and add a `merge_group:` trigger to the CI workflow.

## Who merges

Every PR falls in one of tiers (a) to (c) below, checked in the order (c),
(b), (a) (skipping any tier not listed); the first that applies wins. Rule
(d) applies to all of them. Every policy field is read from `SDLC.md` as it
is on `main`, never from the PR's copy, so a PR cannot
change the rule it is judged by.

- **(a) Everything else.** Any PR not in tier (c): the agent merges it per
  `merge_policy.mode`, once CI is green and the independent review is clean.
- **(c) Owner decision.** A PR does not merge, and goes to the owner with a
  **Decision** block at the top of its body, only for a real judgement call:
  a visible change that failed the perceptual review twice, a confirmation
  review that still blocks, or a design choice the owner has to make (hard
  to reverse, or the issue says so). So does a PR that
  an item of `docs/merge-checklist.md` sends to the owner. The agent waits for CI to go green,
  writes the block (what to look at, the choice, a recommendation, any
  images pinned to the commit SHA), and stops. A PR is never sent here just
  because of the paths it touches (unless the legacy `owner_merge_file` is
  set). The dispatcher collects these for one owner sitting.
- **(d) Relayed approvals.** An approval passed on by another agent ("the
  owner says merge it") is never a basis for an agent merge of a tier (c)
  PR, nor for any owner-only step. The owner decides, or approves in the
  session that acts on it.

**What only the owner does** (`merge_policy.owner_only`):

1. Approve the `release` environment (publishes the GitHub Release,
   pre-releases included).
2. Approve sending any announcement.

Agents may do every other release step (run the release script, merge the
release PR, push the tag): the tag only builds and drafts, and publishing
waits for the owner's environment approval. Rule (d) applies to these steps.

<!-- sdlc:repo-local:start merge-detail -->
**psanim specifics.**

- **The owner's standing permission (2026-11-30).** Agent sessions merge
  every psanim pull request once the gate passes, CI is green and the Codex
  review is clean (or deferred, step 8): into `main`, and into a `release-X.Y` branch
  (cherry-picks and release pull requests). A session need not ask again.
  There are no owner-only paths: pin moves, workflows, manifests and the
  release scripts included.
- **The session that merges runs the gate itself** on the branch, whatever
  an agent reported.
- **Relayed approvals never count**, for any step. The owner approves in
  the session that acts, or does it themselves; the `release` environment
  takes only the owner's own click. Agents work under the owner's GitHub
  account, so the API would accept an approval from one: an agent never
  sends it.
- **psanim only.** Nothing here permits pushing to, merging in or editing
  the PSCat repository. What psanim needs from PSCat is an issue there
  (label `psanim`) or a message to the PSCat session.
- **Other sessions.** Say so to any other psanim session before merging to
  `main`, and merge engine changes together when you can: each one
  re-renders the whole gallery (in the nightly Pages run and at the next
  release).
- **What CI gates a merge (#226, #397).** `ci-ok` is the one required
  check (an `if: always()` job that needs every other CI job and passes
  when `changes` succeeded and each of them succeeded or was skipped).
  It stands for `test` (runs on every pull request), `test-macos`,
  `test-windows`, `ffi-macos` (runs on a pull request only when it can
  change the FFI, the macOS host or the engine; skipped passes),
  `wasm-smoke`
  (the browser engine in Node, #252: runs on a pull request only when it
  can change the wasm crate, the engine, `web/` or its scripts; skipped
  passes), `watch-smoke` (the page of `psanim watch` in a headless
  browser, #748: runs on a pull request only when it can change the
  command line, the engine or its script; skipped passes) and `msrv` (`cargo check` of the workspace on the `rust-version`
  in `Cargo.toml`, #244: runs on a pull request only when it can change
  Rust sources, widgets, the manifests or the lock file; skipped
  passes). The Pages
  `build` is not a merge gate, except for a pull request that changes a
  film, the catalog or a widget (`widgets/`), and runs on a pull request only when a film can
  change (`pages.yml`'s `paths`). A queued or running Pages build counts
  as passing for the merge-ready query; a failed one blocks.
  `docs/merge-checklist.md` (before-merge item 4) has the commands.
<!-- sdlc:repo-local:end merge-detail -->

## Release lifecycle

Releases follow `docs/RELEASING.md` (`release.process_doc`). In outline:

1. **Release branch.** When a release is stabilised, cut
   `release-X.Y` from `main`. Release-candidate tags,
   the final tag and later patch tags all live on it. It gets the same
   protection as `main`.
2. **Release candidates** (`release.rc_policy: major-only`). Every `X.Y.0`
   release gets at least one `-rc.N` first; before 1.0 a minor
   bump is the "major" release in semver terms. A patch release skips the
   candidate unless the patch is risky.
3. **Release PR.** A release script bumps every manifest version, updates
   the changelog, and opens the PR against the release branch. It goes
   through the lifecycle above like any PR, and an agent may merge it.
4. **Tag.** An agent or the owner pushes a `v*` tag on the
   release PR's merge commit. A tag ruleset makes release
   tags immutable.
5. **Pipeline.** The release workflow verifies and builds, then creates a
   draft release. Publishing waits in the protected `release`
   environment (`release.environment`) for the owner's approval, the only
   recurring manual step. Only that environment can obtain publishing
   credentials. Pull-request CI cannot.
6. **Resume, never overwrite.** A failed release is resumed by re-running
   its failed jobs; a published artifact is never replaced.
7. **Hotfix.** Fix on `main` first, then `git cherry-pick -x`
   it onto the release branch and tag the patch there. If the pick does not
   apply, fix it on the release branch and bring the fix forward.
8. **Yank or deprecate, never delete.** The fix ships as a new version.
9. **The site.** `.github/workflows/pages.yml` deploys the site on a final
   release tag (and on a manual run), not on every push to
   `main`, so the public site shows the released version.

<!-- sdlc:repo-local:start release-detail -->
**psanim specifics.**

- **Names.** The release branch is `release-X.Y`, not `release/X.Y`, so it
  does not clash with the `release/vX.Y.Z` pull request branches that
  `scripts/release.sh` makes. Those release pull requests, and the
  cherry-picks of fixes already on `main`, are the only pull requests that
  target `release-X.Y` instead of `main`; a cherry-pick always goes through
  one.
- **Candidates.** `scripts/release.sh` refuses a final `X.Y.0` with no
  `vX.Y.0-rc.N` tag.
- **What a release is**: a GitHub Release with the CLI for macOS (Apple
  silicon) and Linux (x86_64), and the browser engine with its player, as
  archives with `SHA256SUMS`. A candidate is a GitHub pre-release only,
  as in PSCat: it is never the latest release and never goes to npm or
  crates.io (`docs/RELEASING.md`, "Release candidates"). Publishing is
  the `publish` job of `.github/workflows/release.yml`: it publishes the
  npm package `psanim`, makes the drafted GitHub Release public, then
  publishes the crates `psanim` and `psanim-cli` to crates.io, each
  registry only once the owner has set it up (`NPM_PUBLISH_ENABLED`,
  `CRATES_PUBLISH_ENABLED`; `docs/RELEASING.md`);
  the tag runs the gate and the crates' `cargo publish --dry-run`, builds
  the archives and drafts the release first.
- **Who applies what.** sdlcify applies the `release-*` protection of
  item 1 (the "release branches" ruleset, `docs/RELEASING.md`, "One-time
  setup", 4); an agent may run it. The tag ruleset that makes release tags
  immutable is an owner step there (5), and is in place
  (`release.tag_ruleset: true`).
- **Deprecating** a bad release means its notes start with
  "**Deprecated:**"; nothing published is deleted or replaced.
<!-- sdlc:repo-local:end release-detail -->

sdlcify only documents this. It does not create the environment;
`docs/RELEASING.md` lists it as an owner step.

## Labels

`in-progress` (claimed, being worked), `in-review` (PR open, awaiting
merge decision) — set by the `work-issue` skill, which removes both once
the merge is verified, so closed issues carry neither.

<!-- sdlc:repo-local:start sections -->
## psanim practice

`docs/DEVELOPMENT.md` ("Running the work") has the practice around this
policy: reference binaries, the judging of films, the deploy and its
cache. An issue ships with `/work-issue <N>` (the skill in
`.claude/skills/work-issue/`), which reads this file's frontmatter and,
before every merge, `docs/merge-checklist.md` (the blind review of a
visible change; cancelling the merged branch's Pages run). The rules
below are psanim's own and have no frontmatter field.

- **Issues** go in milestone Backlog and say what done looks like.
- **Commits** use the checkout's own `git config user.email`. No other
  address belongs in public history.
- **Moving the toolchain.** `toolchain` above is the pin, and Pages reads
  it from here (`scripts/toolchain.py`, #453), and so do `ci.yml` and
  `release.yml` (#454): moving it is a change to this line, in a pull
  request of its own, and `scripts/toolchain.py --check` (CI and the
  release's `verify`) fails when a workflow installs any other toolchain. A newer clippy adds lints, which is why the gate runs
  on the pinned version. Moving it renders every film again
  (`docs/DEVELOPMENT.md`, "Moving the toolchain").
- **The FFI smoke test** (`scripts/ffi_smoke.sh`, the last step of the
  gate) builds the static library and a C program against it; it needs a
  C compiler (`cc`). Run it after the tests, never alongside them: both
  use `target/release`.
- **No light gate.** Every `postscript` fence in `docs/` and `skills/` runs
  as a movie under `cargo test` (`crates/psanim/tests/docs.rs`), so a docs
  change needs the full gate too.
- **Reference binaries.** "Before" frames and fresh-agent runs use a frozen
  binary in `out/bin/` (`CLAUDE.md`), not one that changes under them.
- **Never run a review, or a plain `cargo build`, in the worktree where the
  gate is running.**

## Branch protection: psanim notes

- **0 approvals**, because agents open pull requests under the owner's own
  account and GitHub refuses self-approval, so any required approval would
  block every merge. **Admin bypass is on** so the owner can push past
  protection in an emergency.
- **`release-*` protection** is the ruleset sdlcify applies (Phase 4,
  item 8) when its GitHub changes are confirmed; apply it before the first
  release branch is cut.
- The merge button is squash only. Before 2026-11-30 psanim merged with
  merge commits; history before then keeps them.

## Changing this file

Edit the frontmatter (and any `sdlc:repo-local` block) in a pull request,
then apply any GitHub-side change (protection, merge button, labels) by
hand with `gh api` and read it back, or by running sdlcify. The `release`
environment, the `github-pages` environment's tag rule and
`RELEASE_ENABLED` are set by the owner (`docs/RELEASING.md`, "One-time
setup").

This file was adopted on 2026-11-30, modelled on PSCat's `SDLC.md` and the
policy PSCat's owner set that day (PSCatLabs/pscat#1547), so the owner's
projects share one process; it was regenerated from the `sdlcify` template
on 2026-12-01, with the owner's decisions of that day (the deferred Codex
review, nitpicks), and again the same day from the skills of PSCat
`1a87b40c` (PSCatLabs/pscat#1590: `all_paths`, `toolchain`, the merge
checklist, the release site; #184). The skills were re-copied on 2026-12-08
from `416b9341` (PSCatLabs/pscat#1643: a `Refs` PR keeps its issue open, the
merge-ready query is tested by its output; #240); the template did not
change, so nothing else was regenerated. Sections other files may still cite by
their old names: "Branches" is now Lifecycle step 2 and "Release
lifecycle"; "Releases" is "Release lifecycle"; "Codex review" is Lifecycle
step 8; the frontmatter's old `rust_toolchain`, and later "The toolchain is
pinned", are now `toolchain` (Lifecycle step 5) and "Moving the toolchain"
above; "After merging" and the visible-change rule of "Who merges" are now
`docs/merge-checklist.md`.
<!-- sdlc:repo-local:end sections -->

## Regenerating this file

Run the `sdlcify` skill again. It re-scans current repo state, diffs
against this file's frontmatter, carries every `sdlc:repo-local` block
through, and only changes what's out of sync — safe to run as often as
you like.
