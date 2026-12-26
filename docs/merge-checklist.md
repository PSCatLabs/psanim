# Merge checklist

psanim's own merge rules, which no `SDLC.md` field covers. The
`work-issue` skill reads this file (`work_issue.references.merge_checklist`)
at step 8.10, from `main`, before every merge, and does the before-merge
items; it runs the after-merge items right after the merge. A session that
merges by hand follows it too. The policy around it is `SDLC.md`.

## Before merge

1. **Compare renders only where the change can move them, and only the
   pieces it can move** (#595). Byte-identical frames from the old and the
   new binary are the evidence that nothing moved; a piece whose source and
   engine did not change is identical by construction, so it is not
   rendered again. By what the pull request changes:

   | The change | Render comparison |
   |---|---|
   | The engine (`crates/psanim/src`, the prelude, or `pkstage`, `pkmotion` or `pktype`, which most libraries load), a PSCat move, a toolchain move | The Compare renders workflow, every piece, **once, on the final head**: not per review round |
   | One or a few films, widgets, visualizers or catalog elements (`hosts/macos/widgets/` included) | Only those pieces: `-f patterns="widgets/NAME catalog/NAME"` (a visualizer is `visualizers/NAME`, a film `gallery/NAME`). A pattern matches by substring, so `widgets/NAME` also takes `NAME@menubar` and `NAME@menubar-1x`, the `/Compact` menu-bar sizes. Add what draws them: for a catalog element `catalog/sheet` and the pieces that place it (`grep -rlw /NAME gallery widgets hosts/macos/widgets`), for a visualizer those that place `/viz-NAME` and `visualizers/showcase` (it builds every `/viz-` name), for a film that `trailer` places `gallery/trailer` |
   | Any other pk library | The pieces that load it or a library that loads it: `grep -rl -e '/pkNAME use' -e '/pkUSER use' gallery widgets hosts/macos/widgets crates/psanim/catalog`, named as pieces (`gallery/X`, `widgets/X`, `catalog/X`; pkUSER: `pkchart` for `pkdiagram`, `pkpachinko` for `pkphysics`), and for each catalog element or visualizer among them what the row above adds, such as `catalog/sheet` and the pieces that place it (a `pkpixel` change reaches `gallery/news-sign` through `/ledmatrix`) |
   | Docs, tests, CI, scripts, host code, `web/` only | None |

   A change the table does not name (the CLI, the FFI, the wasm crate)
   takes the row of what it can change in a rendered frame: nothing, the
   pieces it reaches, or every piece.

   Never run a full sweep again because a rebase or a merge of `main`
   brought in other pull requests' changes: those were compared where they
   merged. The work-issue skill's general rule to redo base comparisons after
   such a rebase (pitfalls.md, "Rebase and merge rules") does not apply here.

   **How.** The Compare renders workflow (`.github/workflows/compare.yml`,
   run by hand: `gh workflow run compare.yml --ref <branch>`, with `-f
   patterns="..."` for a subset) builds `main` and the branch, each on its
   own toolchain pin, renders the base from its own checkout, so a changed
   film or widget is measured too, and puts one table in the run's summary
   and the `compare-renders` artifact, with pictures of what differs. Link
   the run and paste its table in the pull request body. Green is every
   piece identical; red is something differs (expected for a visible change:
   the table says where, and item 2 judges it) or failed. A small subset may
   run locally instead: `scripts/compare_renders.sh OLD_BIN NEW_BIN -j 4
   PATTERN ...` with a frozen OLD_BIN (`CLAUDE.md`, "Fresh-agent runs"),
   and, for a changed film or widget, `--old-root DIR` with DIR a worktree of
   the base: without it both binaries render this tree's sources and the
   table is identical whatever changed (`--help` has the rest). `--quick`
   (`-f quick=true`) is a screen: a DIFFERS row from it is real, but only a
   run without it is evidence that nothing moved.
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
   `test-windows`, `ffi-macos`, `wasm-smoke`, `watch-smoke` and `msrv` (and
   every CI job added later), so all of them must pass;
   `test-macos` and `test-windows` show as skipped on a pull request that
   changes only files no test reads (the Pages and release workflows,
   `SDLC.md` unless it moves the toolchain pin, `hosts/macos/menubar/`, `.claude/`), `ffi-macos` on
   a pull request that cannot change the FFI, the macOS host or the
   engine, `wasm-smoke` on one that cannot change the wasm crate, the
   engine, `web/` or its scripts, `watch-smoke` (`psanim watch` in a
   headless browser, #748) on one that cannot change the command line, the
   engine or its script, `msrv` (`cargo check` on the `rust-version`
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
   (the browsers of `wasm-smoke` and `watch-smoke`, the `ffmpeg` of those
   and of `test`) whose last attempt ran out
   of time (#547) or that found no Ubuntu apt sources on its runner (the
   error starts "no Ubuntu apt sources:", #551), or a browser install that
   a package mirror answered with a 403 or a 5xx ("package mirror
   refused:", #685); any other install that failed fast is not rerun.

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
