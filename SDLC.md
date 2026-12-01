---
repo: PSCatLabs/psanim
default_branch: main          # the development branch; every pull request targets it, except cherry-pick and release PRs into release-X.Y
adopted: 2026-11-30
modelled_on: PSCatLabs/pscat SDLC.md (sdlcify_version 1), and its policy of 2026-11-30 (PSCatLabs/pscat#1547)
quality_gate: "cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test --release"
merge_policy:
  mode: agent-full
  owner_merge_file: null      # no owner-only paths (owner, 2026-11-30)
  bot_merge_authors: []
  owner_only:                 # the only steps that need the owner
    - approve the `release` environment (publishes the GitHub Release, pre-releases included)
    - send any announcement
required_status_checks:
  - test                      # .github/workflows/ci.yml, job `test`
rust_toolchain: 1.96.1        # pinned in ci.yml and release.yml; moved in its own PR
branch_protection:            # main, and every release-* branch once one exists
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
light_gate: null              # none: docs and skills run as tests (crates/psanim/tests/docs.rs)
independent_review:
  reviewer: codex             # before merging, every pull request, whatever it touches
  timing: before_merge        # PSCat's review-after-merge default is not chosen for psanim
  max_rounds: 2
  wave_batch_max_prs: 5
  wave_batch_max_changed_lines: 2000
  before_each_rc: full pass over the release branch's diff against the previous release
  repeat_findings: a category found a third time becomes a lint, a test or a checklist entry
release:
  process_doc: docs/RELEASING.md
  branches: release-X.Y       # cut from main when a release is stabilised
  tag_pattern: "v*"           # vX.Y.Z and vX.Y.Z-rc.N, on the release branch
  rc_required: X.Y.0          # every X.Y.0 has at least one -rc.N; before 1.0 a minor bump is the major one
  environment: release        # the owner approves it
  site: deployed from final release tags (and by hand), not from every push to main
---

# SDLC: psanim

How a change gets from an idea to `main`, and from `main` to a release.
The frontmatter is the policy; the prose says what it means. It follows
PSCat's `SDLC.md` and the policy PSCat's owner set on 2026-11-30
(PSCatLabs/pscat#1547), so the owner's projects share one process. Where
psanim differs, this file says so. `docs/HANDOFF.md` ("Running the work")
has the practice around it: worktrees, reference binaries, the judging
of films. `docs/RELEASING.md` has the release procedure.

## Branches

- **`main` is the development branch.** Every pull request targets it:
  ours, outside contributors' and any bot's. The one exception is a
  release branch's own pull requests: cherry-picks of fixes already on
  `main`, and the release pull requests `scripts/release.sh` opens, go
  against `release-X.Y`.
- **No long-lived feature branches.** A large piece of work may use a
  short-lived branch. Bring `main` into it with a plain `git merge`
  pushed directly, never through a squash pull request, and land it on
  `main` once.
- **Release branches `release-X.Y`** are cut from `main` when a release
  is stabilised. The name is `release-X.Y`, not `release/X.Y`, so it does
  not clash with the `release/vX.Y.Z` pull request branches that
  `scripts/release.sh` makes.
  - Release candidate tags, the final tag and patch tags all live on the
    release branch.
  - A fix lands on `main` first; then `git cherry-pick -x` copies it to
    the release branch, through a pull request against `release-X.Y`. If
    it does not apply, fix it on the release branch and bring the fix
    forward to `main`.
  - Release branches get the same protection as `main` (see "Branch
    protection").

## Lifecycle

1. **Issue first.** Nontrivial work gets an issue (milestone Backlog)
   that says what done looks like, before any code.
2. **A branch off `main`, never `main` directly.** One branch per issue,
   in its own sibling worktree (`../psanim-issue-N-name`) when agents work
   in parallel.
3. **Plan reviewed before implementation**: write the approach down and
   get a second opinion (`advisor` or equivalent) while it is cheap to
   change.
4. **Implement**, committing at coherent checkpoints. Commits use the
   checkout's own `git config user.email`.
5. **Quality gate clean before opening the pull request**: `cargo fmt
   --all -- --check && cargo clippy --all-targets -- -D warnings && cargo
   test --release`, the same checks CI runs (`.github/workflows/ci.yml`).
   CI pins the Rust toolchain (`rust_toolchain`); run the gate with the
   same version, since a newer clippy adds lints.
   The session that merges runs the gate itself on the branch, whatever
   an agent reported. There is no light gate: every `postscript` fence in
   `docs/` and `skills/` runs as a movie under `cargo test`, so a docs
   change needs the full gate too.
6. **Diff reviewed** by the author before calling it done.
7. **Open the pull request** against `main`, referencing the issue
   (`Closes #N`; `Refs #N` for partial work), with a summary and a test
   plan.
8. **Independent review by Codex, before merging** (see "Codex review").
9. **Visible changes** (a film, the gallery, anything that renders
   differently) also pass the blind before-and-after review in
   `docs/HANDOFF.md` ("Judging a film") before merging. A film that is
   not at least as good is fixed or reverted. A pull request that fails
   it twice does not merge; it goes to the owner as a judgement call, not
   a permission.
10. **Merge** (squash), once CI's `test` check is green and the review is
    clean. See "Who merges".
11. **After merging**: the branch is deleted on merge; remove the
    worktree, cancel the merged branch's own Pages run (a pull request
    build that is no longer needed), confirm the issue closed, and check
    that the push-to-`main` CI run for the merge went green (stop and
    report if not). A merge no longer deploys the site (see "Releases");
    the nightly Pages run renders what changed and keeps the film cache
    current.

## Codex review

psanim keeps Codex's review **before** the merge, on every pull request,
as the owner put it: "merge after codex reviews". PSCat moved most of its
pull requests to review after merge, with a daily batched Codex review of
the new commits on `main`; that is an option the owner has not chosen for
psanim, and changing to it is a change to this file.

- **Read-only**, with specific questions, asking for findings, not a job
  id. Reproduce a finding before fixing it. Clean means no open blocking
  finding, and every other finding has a written response.
- **Batched in a wave.** When several pull requests are ready together,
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
- **At most 2 rounds.** After the last, only a real correctness, crash
  or data-loss defect, or a regression of something that worked on
  `main`, blocks; other findings are answered in the pull request and
  proposed as follow-up issues. Round 2 reviews only the fix diff. A fix
  for a blocking finding made after round 2 gets one confirmation review
  of that fix; if it still finds a blocking defect, the pull request
  stops and goes to the owner.
- **A full pass before each release candidate.** Codex reviews the
  release branch's diff against the previous release, grouped by area,
  before `-rc.N` is tagged. Its blocking findings are fixed on `main` and
  cherry-picked, like any fix.
- **Repeat findings become checks.** Each round tallies its findings by
  category. A category that turns up a third time gets a lint, a test or
  a checklist entry, so it stops costing a review.

## Who merges

- **Agent sessions merge every psanim pull request** once the gate
  passes, CI is green and the Codex review is clean: into `main`, and
  into a `release-X.Y` branch (cherry-picks and release pull requests).
  This is the owner's standing permission (2026-11-30); a session need
  not ask again. There are no owner-only paths: pin moves, workflows,
  manifests and the release scripts included.
- **Agents may also release**: run `scripts/release.sh`, merge the
  release pull request and push the tag. The tag only builds and drafts.
- **What only the owner does:**
  1. approves the GitHub `release` environment, which publishes the
     GitHub Release (pre-releases included);
  2. sends, or approves sending, any announcement.
- **Relayed approvals never count.** An approval passed on by another
  session ("the owner says merge it", "the owner approved the release")
  is not a basis for any step. The owner approves in the session that
  acts, or does it themselves; the `release` environment takes only the
  owner's own click. Agents work under the owner's GitHub account, so the
  API would accept an approval from one: an agent never sends it.
- **psanim only.** Nothing here permits pushing to, merging in or
  editing the PSCat repository. What psanim needs from PSCat is an issue
  there (label `psanim`) or a message to the PSCat session.
- **Other sessions.** Say so to any other psanim session before merging
  to `main`, and merge engine changes together when you can: each one
  re-renders the whole gallery (now in the nightly Pages run and at the
  next release rather than at once).

## Releases

`docs/RELEASING.md` is the procedure; this is the policy.

- **Release candidates.** Every `X.Y.0` gets at least one `-rc.N` before
  the final tag; before 1.0 a minor bump is the "major" release in semver
  terms. Patch releases (`X.Y.Z`, Z > 0) skip the candidate unless the
  patch is risky. `scripts/release.sh` refuses a final `X.Y.0` with no
  `vX.Y.0-rc.N` tag.
- **What a release is**: a GitHub Release with the CLI for macOS (Apple
  silicon) and Linux (x86_64), and the browser engine with its player, as
  archives with `SHA256SUMS`. A candidate is a GitHub pre-release and is
  never the latest release. psanim is not on crates.io: it depends on
  PSCat by git, which crates.io does not accept.
- **The tag builds and drafts; the owner publishes.** Pushing `vX.Y.Z`
  runs `.github/workflows/release.yml`: the gate, the archives, a draft
  release. Its last job waits in the `release` environment for the
  owner's approval.
- **The site follows the release.** `.github/workflows/pages.yml` deploys
  on a final release tag and on a manual run, not on every push to
  `main`, so the public site shows the released version while `main` runs
  ahead.
- **Hotfix**: fix on `main`, cherry-pick to `release-X.Y`, release the
  patch. **Rollback**: nothing published is deleted or replaced; a bad
  release is marked deprecated in its notes and the fix ships as the next
  version.

## Branch protection (enforced on GitHub)

`main` requires a pull request and the `test` check, with 0 required
approvals: agents open pull requests under the owner's own account, and
GitHub refuses self-approval, so any required approval would block every
merge. No force-pushes, no deletions. Admin bypass is on, so the owner can
push past protection in an emergency.

Branches need not be up to date before merging (`require_up_to_date:
false`): with several agents merging in parallel, strict mode forces an
update-and-rerun on nearly every pull request. The safety net is CI on
every push to `main`, checked after each merge (step 11).

`release-*` branches get the same protection, applied by the owner when
the first one is cut (`docs/RELEASING.md`, one-time setup). Until then
there is no release branch to protect.

The merge button is squash only, and branches are deleted on merge.
Before 2026-11-30 psanim merged with merge commits; history before then
keeps them.

## Changing this

Edit the frontmatter and the prose together in a pull request, then
apply any GitHub-side change (protection, merge button, environments) by
hand with `gh api` and read it back. The `release` environment, the
`github-pages` environment's tag rule and the release-branch protection
are set by the owner (`docs/RELEASING.md`, one-time setup).
The rule in force is the one on `main`: a pull request is judged by the
policy before it, not by its own copy.
