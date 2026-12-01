# Merge checklist

psanim's own merge rules, which no `SDLC.md` field covers. The
`work-issue` skill reads this file (`work_issue.references.merge_checklist`)
at step 8.10, from `main`, before every merge, and does the before-merge
items; it runs the after-merge items right after the merge. A session that
merges by hand follows it too. The policy around it is `SDLC.md`.

## Before merge

1. **Decide whether the change is visible.** A change is visible when a
   gallery film, a doc page's picture or anything else psanim renders
   could come out different: the engine, the pk libraries, the catalog,
   a film's source, the PSCat pin, the site's styles. A change that only
   touches tests, workflows, scripts that render nothing, or prose is not.
   When you cannot rule it out, render the films the change could reach
   with both binaries and compare the files: byte-identical output means
   no visible change.
2. **A visible change gets the blind before-and-after review** in
   `docs/HANDOFF.md`, "Judging a film". Render "before" with the frozen
   reference binary in `out/bin/` (built from `main`; see `CLAUDE.md`,
   "Fresh-agent runs"), never a binary that changes under you, and
   "after" with the branch's. Put each film's two versions in folders
   `one` and `two`, shuffled, and give them to a reviewer with no
   implementation context; keep the key where it cannot read it. The rule
   is set in advance: a film that is not at least as good is fixed (or the
   change reverted) and reviewed again.
3. **Two fails go to the owner.** A pull request whose visible change
   fails the blind review twice does not merge: it is tier (c). Write the
   Decision block at the top of its body (what changed, both reviews'
   verdicts, the before and after frames pinned to the head commit, a
   recommendation), wait for green CI, and stop. A pass merges as tier (a).
   psanim keeps no taste doc or review log, so `SDLC.md` leaves
   `merge_policy.visible_change_review` unset and this item is how a
   visible change is reviewed.

## After merge

1. **Cancel the merged branch's own Pages run.** `pages.yml` renders the
   gallery for every pull request, up to an hour after an engine change,
   and once the pull request has merged that run is wasted. Cancel only a
   run for the merged branch that is still queued or running, never one
   for `main` (the nightly run keeps the film cache current) or for a tag
   (a release):

   ```sh
   for s in queued in_progress; do
     gh run list --workflow pages.yml --branch "$BRANCH" --event pull_request \
       --status "$s" --json databaseId --jq '.[].databaseId'
   done | while read -r id; do gh run cancel "$id"; done
   ```

   Nothing listed means the run had already finished; say so in the
   report. A merge does not deploy the site: the site deploys on a final
   release tag and on a manual run (`SDLC.md`, "Release lifecycle"), and
   the nightly run on `main` renders what the merge changed
   (`docs/HANDOFF.md`, "The deploy and its cache").
