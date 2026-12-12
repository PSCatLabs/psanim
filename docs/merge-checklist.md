# Merge checklist

psanim's own merge rules, which no `SDLC.md` field covers. The
`work-issue` skill reads this file (`work_issue.references.merge_checklist`)
at step 8.10, from `main`, before every merge, and does the before-merge
items; it runs the after-merge items right after the merge. A session that
merges by hand follows it too. The policy around it is `SDLC.md`.

## Before merge

1. **Decide whether the change is visible**: a film, the gallery,
   anything that renders differently. Byte-identical renders from the old
   and the new binary are evidence that nothing moved (as for a PSCat
   version move: `docs/DEVELOPMENT.md`, "Moving the PSCat version"). Run
   `scripts/compare_renders.sh OLD_BIN NEW_BIN -j 4` for it, with the
   frozen binary as OLD_BIN: every film, widget and visualizer (one with a
   `/Compact` param also at its menu-bar size), the macOS host's widgets and every catalog element
   rendered by both and compared frame by frame, with a table of the
   frames, pixels and largest channel difference that moved (`--help` for
   a subset, `--fps`, `--scale`; put the table in the pull request body; it
   exits 1 when anything differs). Not in CI. To find out fast whether
   anything moves, `--quick --stop-after 1` (a lower rate and scale, and
   it stops at the first piece that differs; `--diff-dir DIR` shows where):
   a DIFFERS row from it is real, but its identical table is not the
   evidence that nothing moved, which only the full run is.
   **The full run for an engine change, a PSCat move or a toolchain move
   goes to the Compare renders workflow** (`.github/workflows/compare.yml`,
   run by hand: `gh workflow run compare.yml --ref <branch>`), not a
   laptop: it builds `main` and the branch, each on its own toolchain pin,
   renders the base from its own checkout (`--old-root`), splits the pieces
   over four runners and puts one table in the run's summary and in the
   `compare-renders` artifact, with the `--diff-dir` pictures. Green is
   every piece identical; red is something differs or failed. `-f
   base=<ref>`, `-f head=<ref>` (a tag, a commit, `refs/pull/N/head`), `-f
   patterns="gallery/ catalog/"` and `-f quick=true` narrow it. Link the
   run and paste its table in the pull request body.
2. **A visible change gets the blind before-and-after review** in
   `docs/DEVELOPMENT.md`, "Judging a film". Render "before" with the frozen
   reference binary in `out/bin/` (built from `main`; see `CLAUDE.md`,
   "Fresh-agent runs"), never a binary that changes under you, and
   "after" with the branch's. Put each film's two versions in folders
   `one` and `two`, shuffled, and give them to a reviewer with no
   implementation context; keep the key where it cannot read it. The rule
   is set in advance: a film that is not at least as good is fixed (or the
   change reverted) and reviewed again.
3. **Two fails go to the owner.** A pull request whose visible change
   fails the blind review twice does not merge: it is tier (c), a judgement
   call for the owner, not a permission. Write the Decision block at the
   top of its body (the work-issue skill's `perceptual-review.md`, "The
   Decision block"), wait for green CI, and stop. A pass merges as tier (a).
   psanim keeps no taste doc or review log, so `SDLC.md` leaves
   `merge_policy.visible_change_review` unset and this item is how a
   visible change is reviewed.

4. **What CI gates the merge (#226, #252, #2, #397).** The `ci-ok` job is the
   one required check: it needs `changes`, `test`, `test-macos`,
   `test-windows`, `ffi-macos`, `wasm-smoke` and `msrv` (and every CI job added
   later), so all of them must pass;
   `test-macos` and `test-windows` show as skipped on a pull request that
   changes only files no test reads (the Pages and release workflows,
   `SDLC.md` unless it moves the toolchain pin, `hosts/macos/menubar/`, `.claude/`), `ffi-macos` on
   a pull request that cannot change the FFI, the macOS host or the
   engine, `wasm-smoke` on one that cannot change the wasm crate, the
   engine, `web/` or its scripts, `msrv` (`cargo check` on the `rust-version`
   in `Cargo.toml`, #244) on one that changes no Rust source, manifest,
   lock file or widget, and skipped passes. **The Pages checks (`plan`, `shard N`, `tools`, `assemble`) are not a merge gate**, except for a
   pull request that changes a film, the catalog or a widget (`gallery/`,
   `crates/psanim/catalog/`, `widgets/`; the catalog reaches the
   visualizers through a symlink into `widgets/`, which a path filter does
   not follow, so `pages.yml` lists `widgets/**` itself, #443): that one
   waits for the Pages build, unless the blind review (item 2) rendered
   every changed film with the branch's binary, which stands in for it (a
   change under `widgets/` alone changes no film: the site build is what
   it waits for). Everywhere else, treat a
   queued or running Pages build as passing for the work-issue skill's
   step 8.12 query, so do not wait on it with `gh pr checks --watch`
   (that watches every check). A Pages build that has already **failed**
   still blocks: it found a film or the site that no longer builds.
   Watch the CI run for the pull request's head instead (a run listed
   right after a push can be the previous head's, so match the SHA):

   ```sh
   HEAD_SHA=$(gh pr view "${PR:?}" --json headRefOid --jq .headRefOid)
   RUN=$(gh run list --workflow ci.yml --branch "${BRANCH:?}" --event pull_request \
     --json databaseId,headSha --jq "[.[] | select(.headSha == \"$HEAD_SHA\")][0].databaseId")
   gh run watch "${RUN:?no CI run for the head yet; list again in a minute}" --exit-status
   ```

   then use this in place of the step 8.12 merge-ready query (the same
   query, with a Pages check that has not completed left out):

   ```sh
   gh pr view "${PR:?}" --json mergeable,mergeStateStatus,statusCheckRollup --jq '(.mergeable == "MERGEABLE" and .mergeStateStatus != "DIRTY") and ([.statusCheckRollup[] | select((.workflowName == "Pages" and .status != "COMPLETED") | not) | {n: (.name // .context // ""), c: (.conclusion // .state)}] as $r | ($r | length > 0) and all($r[]; .c == "SUCCESS" or .c == "SKIPPED" or (.n == "CodeQL" and .c == "NEUTRAL" and ([$r[] | select(.n | startswith("Analyze ("))] | (length > 0 and all(.c == "SUCCESS"))))))'
   ```

   `mergeStateStatus` reads `UNSTABLE` while the Pages build runs; that
   is expected and does not block. An `ffi-macos` or `test-macos` cancelled after
   a long queue with no step run is the macOS runner, not the change: the
   CI rerun workflow (`.github/workflows/ci-rerun.yml`, #237) reruns such a
   run by itself, a minute or a few after it fails (it first waits, up to
   about two minutes, until the jobs API shows every job's conclusion,
   #551), so watch for its second attempt. A second attempt that starved
   again it reruns once more, for a third and last attempt: at most two
   automatic reruns per run, the second for starved jobs only. Rerun by
   hand (`gh run rerun <run id> --failed`) only when the third attempt
   starved too, or when the workflow's log says it did not rerun (a
   conclusion still missing after its wait, for one). On the first attempt
   it also reruns a run whose only other failure is an install step
   (`wasm-smoke`'s browsers, `test`'s `ffmpeg`) whose last attempt ran out
   of time (#547) or that found no Ubuntu apt sources on its runner (the
   error starts "no Ubuntu apt sources:", #551); any other install that
   failed fast is not rerun.

## After merge

1. **Cancel the merged branch's own Pages run.** `pages.yml` renders the
   gallery for a pull request that can change a film (its `paths`
   filter), up to an hour after an engine change, and since the merge
   does not wait for it (before-merge item 4), once the pull request has
   merged that run is wasted. Cancel only a
   run for the merged branch that is still queued or running, never one
   for `main` (the nightly run keeps the film cache current) or for a tag
   (a release):

   ```sh
   for s in queued in_progress; do
     gh run list --workflow pages.yml --branch "${BRANCH:?}" --event pull_request \
       --status "$s" --json databaseId --jq '.[].databaseId'
   done | while read -r id; do gh run cancel "$id"; done
   ```

   Nothing listed means the run had already finished, or the pull
   request started none (it touched no path in the filter); say which in
   the report. A merge does not deploy the site: the site deploys on a final
   release tag and on a manual run (`SDLC.md`, "Release lifecycle"), and
   the nightly run on `main` renders what the merge changed
   (`docs/DEVELOPMENT.md`, "The deploy and its cache").
