# psanim: notes for an agent picking this up

Read `docs/DEVELOPMENT.md` first: what is in the tree, how work goes,
the decisions. The current state is not in git: open milestones, issues
and pull requests, and your memory (`docs/DEVELOPMENT.md`, "Where the
current state lives"). Never commit a status or handoff note.

- **What this is**: an animation engine for PostScript programs, built on
  the PSCat interpreter as a Rust library. `README.md` has the map.
- **PSCat is a crates.io dependency**: `pscat` 0.8.0, with
  `default-features = false`, recorded in `Cargo.lock`
  (`docs/pscat-integration.md` says how to move the version or build
  against a local checkout). A git source for it would stop psanim
  being published: crates.io refuses a crate with one (#4). A change psanim needs in
  PSCat is an issue there (label `psanim`), not an edit from here. Do
  not push to PSCat, merge there, or touch a PSCat checkout without
  being asked.
- **An issue ships with `/work-issue <N>`** (`.claude/skills/work-issue/`),
  never straight onto `main`; "Development process" below says where the
  policy is. The skill reads `SDLC.md`'s frontmatter, this file as the
  repo rules, and `docs/merge-checklist.md` before every merge (the blind
  before-and-after review of a visible change, cancelling the merged
  branch's Pages run). Follow by hand only what is in neither: telling
  any other psanim session before merging to `main` (and merging engine
  changes together). Merging covers psanim only, never PSCat.
  `/sdlcify` (`.claude/skills/sdlcify/`) regenerates `SDLC.md` from its
  frontmatter.
- **Build and test**: `cargo build --release`, `bash scripts/test.sh`
  (cargo-nextest when installed, else `cargo test --release`),
  `cargo clippy --all-targets -- -D warnings`, `cargo fmt --all`,
  `bash scripts/ffi_smoke.sh` (after the tests). CI
  (`.github/workflows/ci.yml`) runs the same, with `fmt --check`, in its
  job `test`: `quality_gate` in `SDLC.md`. The required check is the
  aggregate job `ci-ok`, which needs `test` and every other CI job: add a
  new job to its `needs`.
- **To author or debug a movie**, use the skill in `skills/psanim/`
  (also linked at `.claude/skills/psanim`). Always `psanim check`, then
  look at a `psanim sheet`.
- **One vocabulary table**: `crates/psanim/src/api.rs`, for the core and
  for the libraries. After changing it run `scripts/gen_reference.sh`.
  Tests fail if the table, the interpreter, the prelude and the
  libraries disagree, or if a PSCat library already uses a name.
- **The pk libraries** are PostScript in `crates/psanim/lib/`, compiled
  into the binary and loaded by a movie with `/pkmotion use`; their
  native halves are in `src/vocab.rs`, `src/motion.rs`, `src/code.rs`,
  `src/listen.rs` (pkaudio's beat and silence rules), `src/physics.rs`
  (pkphysics's step, which keeps no state between calls).
  `docs/vocabulary-design.md` says why they are shaped as they are.
  Library words that run a caller's procedure must not leave a
  dictionary open around it, nor leave their gsave or clip in force when
  it fails under a `stopped`: run it through the prelude's `.mguard`
  (`.motiondepth? { grestore } .mguard grestore`), and add the word to
  `PROC_WORDS` in `tests/libraries.rs` (by hand for a procedure carried
  in a dictionary, a skin or a stroke, which the API check cannot see).
- **Fresh-agent runs** need a binary that does not change under them:
  copy `target/release/psanim` to `out/bin/psanim` and point them there.
- **Docs are tested**: every `postscript` fence in `skills/` and `docs/`
  runs as a movie (`crates/psanim/tests/docs.rs`). Mark a fragment that
  cannot run alone as `postscript partial`.
- **The plugin** (`plugin/`, `psanim mcp` in `src/mcp.rs` of the CLI):
  `plugin/skills/psanim/` is a committed copy of `skills/psanim/`. After
  editing the skill, run `scripts/sync_plugin_skill.sh`; a test fails
  until you do. `plugin/README.md` says the rest.
- **Generated, not committed**: `site/` (docs site and rendered films),
  `web/psanim.wasm`, `out/`. Rebuild with `scripts/build_gallery.sh`,
  `scripts/build_wasm.sh`, `scripts/build_site.py`.
- Do not claim a format, platform or number that was not run. The
  benchmarks and platform notes say what was measured and where.

<!-- sdlcify:managed:start -->
## Development process

This repo's lifecycle (issue → branch from `main` → PR →
review → merge → cleanup), who may merge, and the release process are in
`SDLC.md` (the authoritative source). Day-to-day issue work uses
the `work-issue` skill.
<!-- sdlcify:managed:end -->
