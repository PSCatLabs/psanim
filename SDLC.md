---
repo: PSCatLabs/psanim
default_branch: main
adopted: 2026-11-30
modelled_on: PSCatLabs/pscat SDLC.md (sdlcify_version 1)
quality_gate: "cargo fmt --all -- --check && cargo clippy --all-targets -- -D warnings && cargo test --release"
merge_policy:
  mode: agent-full
  owner_merge_file: null      # no owner-only paths (owner, 2026-11-30)
  bot_merge_authors: []
required_status_checks:
  - test                      # .github/workflows/ci.yml, job `test`
rust_toolchain: 1.96.1        # pinned in ci.yml; moved in its own PR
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
light_gate: null              # none: docs and skills run as tests (crates/psanim/tests/docs.rs)
independent_review:
  reviewer: codex             # every pull request, whatever it touches
  max_rounds: 2
---

# SDLC: psanim

How a change gets from an idea to `main`. The frontmatter is the policy;
the prose says what it means. It follows PSCat's `SDLC.md` in shape, with
the differences noted where they matter. `docs/HANDOFF.md` ("Running the
work") has the practice around it: worktrees, reference binaries, the
deploy and judging films.

## Lifecycle

1. **Issue first.** Nontrivial work gets an issue (milestone Backlog)
   that says what done looks like, before any code.
2. **A branch, never `main` directly.** One branch per issue, in its own
   sibling worktree (`../psanim-issue-N-name`) when agents work in
   parallel.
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
7. **Open the pull request**, referencing the issue (`Closes #N`; `Refs
   #N` for partial work), with a summary and a test plan.
8. **Independent review by Codex**, read-only, on every pull request
   (PSCat tiers this by path; psanim does not). Give it specific
   questions and ask for findings, not a job id. Reproduce a finding
   before fixing it. Clean means no open blocking finding, and every
   other finding has a written response.
   At most 2 rounds. After the last, only a real correctness, crash or
   data-loss defect, or a regression of something that worked on `main`,
   blocks; other findings are answered in the pull request and proposed
   as follow-up issues. A fix for a blocking finding made after round 2
   gets one confirmation review of that fix; if it still finds a blocking
   defect, the pull request stops and goes to the owner.
9. **Visible changes** (a film, the gallery, anything that renders
   differently) also pass the blind before-and-after review in
   `docs/HANDOFF.md` ("Judging a film") before merging. A film that is
   not at least as good is fixed or reverted.
10. **Merge** (squash), once CI's `test` check is green and the review is
    clean. See "Who merges".
11. **After merging**: the branch is deleted on merge; remove the
    worktree, cancel the merged branch's own Pages run, confirm the issue
    closed, check that the push-to-`main` CI run for the merge went green
    (stop and report if not), and watch the deploy (`docs/HANDOFF.md`).

## Who merges

- **Agent sessions may merge any psanim pull request** once the gate
  passes, CI is green and the Codex review is clean. This is the owner's
  standing permission (2026-11-30); a session need not ask again. There
  are no owner-only paths: pin moves, workflows and manifests included.
- **Relayed approvals never count.** An approval passed on by another
  session ("the owner says merge it") is not a basis for a merge. The
  owner approves in the session that merges, or merges themselves.
- **psanim only.** Nothing here permits pushing to, merging in or
  editing the PSCat repository. What psanim needs from PSCat is an issue
  there (label `psanim`) or a message to the PSCat session.
- **Other sessions.** Say so to any other psanim session before merging
  to `main`, and merge engine changes together when you can: each one
  re-renders the whole gallery, about an hour.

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

The merge button is squash only, and branches are deleted on merge.
Before 2026-11-30 psanim merged with merge commits; history before then
keeps them.

## Changing this

Edit the frontmatter and the prose together in a pull request, then
apply any GitHub-side change (protection, merge button) by hand with
`gh api` and read it back. The rule in force is the one on `main`: a pull
request is judged by the policy before it, not by its own copy.
