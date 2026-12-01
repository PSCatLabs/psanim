---
sdlcify_version: 1
repo: PSCatLabs/psanim
default_branch: main
generated: 2026-12-01
quality_gate: "cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test --release && bash scripts/ffi_smoke.sh"
development_branch: main
release_branches:
  pattern: "release-X.Y"
  glob: "release-*"
  cut_from: main
  backport: cherry-pick-x
merge_policy:
  mode: agent-full
  owner_only:
    - "approve the release environment (publishes the GitHub Release, pre-releases included)"
    - "approve sending any announcement"
required_status_checks:
  - test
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
  cross_family_paths: ["*"]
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
work_issue:
  branch_prefixes: {feature: feature, bug: fix}
  hooks:
    review_tier: "echo cross-family"
---

# SDLC — psanim

This file is generated and owned by the `sdlcify` skill. It's both the
human-readable description of how this repo's software development
lifecycle works *and* the config `sdlcify` and the `work-issue` skill read
on every run — edit the frontmatter above to change policy, then re-run
`sdlcify` to apply it to GitHub. Prose between `sdlc:repo-local` markers is
this repo's own and survives regeneration.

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
   history), and land it on `main` once.
   A fix for a shipped release lands on `main` first and is
   cherry-picked to its release branch ("Release lifecycle").
3. **Plan, reviewed before implementation starts.** Write the approach
   down; get it reviewed (`advisor` or an equivalent second opinion)
   before writing code — catch a bad approach while it's still cheap to
   change.
4. **Implement**, commit at coherent checkpoints, not one giant commit.
5. **Quality gate clean before opening a PR**: `cargo fmt --all -- --check
   && cargo clippy --all-targets -- -D warnings && cargo test --release &&
   bash scripts/ffi_smoke.sh` —
   the same checks CI runs, so the PR isn't the first
   place a break shows up. The string is `quality_gate` in the frontmatter
   above.
6. **Diff reviewed** before the PR is called done — a second look at the
   actual changes, not just the plan.
7. **Open the PR**, referencing the issue (`Closes #N`; `Refs #N` for
   partial or related work, since GitHub closes an issue on any closing
   keyword, even in "does not fix #N"), with a summary and a test plan.
8. **Independent review** — a reviewer with no context from
   implementation checks the diff cold. Must come back clean to proceed:
   **clean** means no open blocking finding, and every other finding has a
   written response.
   Which reviewer depends on risk, not size (`independent_review` in the
   frontmatter; the work-issue skill's `review_tier` hook, or its by-hand
   rule, decides, and an error means cross-family):
   - **Cross-family** (a reviewer from another model family, e.g. Codex)
     when the diff touches a `cross_family_paths` entry (`*`: every path,
     so every psanim PR). The dispatcher may also ask for it on any PR. A
     `bot_merge_authors` PR is exempt: green CI is its review.
   - **Agent** (a same-family, blank-context reviewer) for everything else.
     A visible change still gets the perceptual review when
     `visible_change_review` is set.
   **Batched per wave** (`codex_timing: wave-batch`): the dispatcher runs one
   cross-family review for a batch of PRs, before any of them merges.
   **When the cross-family reviewer is unavailable** (a quota or usage
   limit, an auth failure, or its runtime down after the stale-runtime
   checks), its review is **deferred**, never a reason to stop: the PR gets
   an independent blank-context agent review instead (for limits code,
   checked against the repo's limits checklist), merges on green CI plus
   that review, says "Codex review deferred (unavailable), batch review
   pending" in its body, and is labelled `codex-deferred`
   (`independent_review.deferred_label`). When the reviewer is back, the
   dispatcher batch-reviews every merged PR with that label, grouped by area
   as in the pre-release pass; findings become fix PRs and the label comes
   off each PR once it is reviewed. No release candidate is tagged while a
   merged PR in its range still carries the label.

   **At most `max_rounds` (2) review rounds**, counting from 1.
   After the last round, only a finding that is a real correctness,
   security or data-loss defect blocks the merge. Every other open finding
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
   difference. What still blocks: wrong output on realistic input, a crash
   or panic, an exploitable security or data-loss defect, or a regression of
   behaviour that worked before for realistic input. The agent proposes each
   nitpick as a follow-up marked `codex-nitpick` with the reviewer's repro,
   and may instead fix one whose fix is one line and pinned by a test.
   <!-- sdlc:repo-local:start review-detail -->
   **psanim specifics.**
   - **Codex reviews every pull request before the merge**, whatever it
     touches, as the owner put it: "merge after codex reviews"
     (`cross_family_paths: ["*"]`, and the `review_tier` hook answers
     `cross-family` for any diff). PSCat moved most of its pull requests to
     review after merge, with a daily batched Codex review of the new
     commits on `main`; the owner has not chosen that for psanim, and
     changing to it is a change to this file.
   - **How to ask.** Read-only, with specific questions, asking for
     findings, not a job id. Reproduce a finding before fixing it.
   - **The wave batch.** When several pull requests are ready together,
     the session that dispatches them merges them into one local
     integration branch off `origin/main`, runs the full gate on it, and
     runs **one** combined Codex review over it: batches of up to 5 pull
     requests or 2000 changed lines (`wave_batch_max_prs`,
     `wave_batch_max_changed_lines`), grouped by area (engine, libraries,
     gallery, docs, workflows). It records the round on each pull request
     (a comment: the batch, the findings that concern this pull request and
     what was done about them), fixes on the pull requests' own branches,
     and then merges them one by one. A single pull request is reviewed on
     its own.
   - **Rounds.** Round 2 reviews only the fix diff. psanim adopts PSCat's
     "nitpicks don't block" rule above as written (owner, 2026-12-01): from
     round 2 on a nitpick never blocks, even one that is technically a
     correctness defect; a crash or panic, a security or data-loss defect,
     wrong output on realistic input and a regression of something that
     worked on `main` for realistic input still block.
   - **A full pass before each release candidate.** Codex reviews the
     release branch's diff against the previous release (the whole tree for
     the first release), grouped by area, before `-rc.N` is tagged. Its
     blocking findings are fixed on `main` and cherry-picked, like any fix.
   - **Repeat findings become checks.** Each round tallies its findings by
     category. A category that turns up a third time gets a lint, a test or
     a checklist entry, so it stops costing a review.
   - **Codex unavailable**: the deferred path above, decided by the owner on
     2026-12-01.
   <!-- sdlc:repo-local:end review-detail -->
9. **Merge**, per `merge_policy.mode` (`agent-full`).
   `agent-full`: an agent merges any PR once CI is green and independent
   review is clean, regardless of diff size or which files it touches.
   The only steps an agent never takes are the owner's
   (`merge_policy.owner_only`): approving the `release` environment, and
   approving sending any announcement. If
   `agent-full` turns out to be too permissive, tighten `merge_policy.mode`
   to `size-and-risk-bar` and re-run `sdlcify`.
10. **Post-merge cleanup**: delete the remote branch, remove the local
    worktree if one was used, confirm the issue auto-closed, and check that
    CI on `main` went green for the merge commit.

## Branch protection (enforced on GitHub, not just convention)

`main` requires: a PR before merging, the `test`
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

- **(a) No visible change.** A change that cannot alter what a user sees,
  or one a mechanical check proves does not: the agent merges it per
  `merge_policy.mode`, once CI is green and the independent review is clean.
- **(c) Owner decision.** A PR does not merge, and goes to the owner with a
  **Decision** block at the top of its body, only for a real judgement call:
  a visible change that failed the perceptual review twice, a confirmation
  review that still blocks, or a design choice the owner has to make (hard
  to reverse, or the issue says so). The agent waits for CI to go green,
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
- **Visible changes** (a film, the gallery, anything that renders
  differently) pass the blind before-and-after review in `docs/HANDOFF.md`
  ("Judging a film") before merging. A film that is not at least as good is
  fixed or reverted. A pull request that fails it twice does not merge; it
  goes to the owner as a judgement call (tier (c)), not a permission; one
  that passes it merges as tier (a). This
  is psanim's visible-change review: `visible_change_review` is not set,
  since psanim keeps no taste doc or review log, so the work-issue skill
  does not run this review by itself; the agent does it before merging.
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
   release PR's merge commit. A tag ruleset makes release tags immutable.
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
  archives with `SHA256SUMS`. A candidate is a GitHub pre-release and is
  never the latest release. psanim is not on crates.io or any other
  registry: it depends on PSCat by git, which crates.io does not accept.
  Publishing is the `publish` job of `.github/workflows/release.yml`
  making the drafted GitHub Release public; the tag runs the gate, builds
  the archives and drafts the release first.
- **The site follows the release.** `.github/workflows/pages.yml` deploys
  on a final release tag and on a manual run, not on every push to `main`,
  so the public site shows the released version while `main` runs ahead.
- **Who applies what.** sdlcify applies the `release-*` protection of
  item 1 (the "release branches" ruleset, `docs/RELEASING.md`, "One-time
  setup", 4); an agent may run it. The tag ruleset of item 4 is an
  optional owner step there (5) and is not in place yet.
- **Deprecating** a bad release means its notes start with
  "**Deprecated:**"; nothing published is deleted or replaced.
<!-- sdlc:repo-local:end release-detail -->

sdlcify only documents this. It does not create the environment, the tag
ruleset or the registry trusted publishers; `docs/RELEASING.md` lists those as
owner steps.

## Labels

`in-progress` (claimed, being worked), `in-review` (PR open, awaiting
merge decision) — set by the `work-issue` skill, which removes both once
the merge is verified, so closed issues carry neither.

<!-- sdlc:repo-local:start sections -->
## psanim practice

`docs/HANDOFF.md` ("Running the work") has the practice around this
policy: worktrees, reference binaries, the judging of films, the deploy and
its cache. An issue ships with `/work-issue <N>` (the skill in
`.claude/skills/work-issue/`), which reads this file's frontmatter. The
rules below are psanim's own and have no frontmatter field.

- **Issues** go in milestone Backlog and say what done looks like.
- **One worktree per issue**, a sibling of the checkout
  (`../psanim-issue-<N>`, as `/work-issue` makes it), when agents work in
  parallel.
- **Commits** use the checkout's own `git config user.email`. No other
  address belongs in public history.
- **The toolchain is pinned.** CI pins Rust 1.100.1 (`ci.yml` and
  `release.yml`, moved together in a pull request of their own). Run the
  gate with the same version, since a newer clippy adds lints.
- **Repo rules live in `CLAUDE.md`.** Where the skills say `AGENTS.md`
  (the code quality bar, the docs a change updates), read `CLAUDE.md`;
  `AGENTS.md` only points there.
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
- **After merging**, also cancel the merged branch's own Pages run (a pull
  request build that is no longer needed). A merge does not deploy the
  site; the nightly Pages run renders what changed and keeps the film cache
  current (`docs/HANDOFF.md`, "The deploy and its cache").

## Branch protection: psanim notes

- **0 approvals**, because agents open pull requests under the owner's own
  account and GitHub refuses self-approval, so any required approval would
  block every merge. **Admin bypass is on** so the owner can push past
  protection in an emergency.
- **`release-*` protection** is the ruleset sdlcify applies (Phase 4,
  item 8), whenever it runs; it covers release branches before the first
  one is cut.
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
review, nitpicks). Sections other files may still cite by their old names:
"Branches" is now Lifecycle step 2 and "Release lifecycle"; "Releases" is
"Release lifecycle"; "Codex review" is Lifecycle step 8; the frontmatter's
old `rust_toolchain` is "The toolchain is pinned" above.
<!-- sdlc:repo-local:end sections -->

## Regenerating this file

Run the `sdlcify` skill again. It re-scans current repo state, diffs
against this file's frontmatter, carries every `sdlc:repo-local` block
through, and only changes what's out of sync — safe to run as often as
you like.
