# Stability policy

What psanim promises to keep working between releases, what it does not,
and how a change that breaks something is announced. It holds for every
form a release takes (the archives, the crates `psanim` and `psanim-cli`,
the npm package and the plugin): they are one version
([RELEASING.md](RELEASING.md)). The release process refers to the
headings below by name, so they are stable too.

## Starting point

These promises begin with **0.3.0**: the first release with the MCP
server (`psanim mcp`) and the first published to crates.io and npm.
0.2.0 was a GitHub Release only, and its command line and vocabulary were
still moving; nothing here is a guarantee about 0.2.x or about `main`.

## Pre-1.0 versioning

psanim follows [semantic versioning](https://semver.org/) with the usual
pre-1.0 reading (Cargo's for `0.x`):

- `0.MINOR.PATCH`. A **patch** release (0.3.0 to 0.3.1) fixes bugs, may
  add, and never breaks a Stable surface.
- A **minor** release (0.3 to 0.4) may break a Stable surface, **but only
  after the deprecation period below**, and its `CHANGELOG.md` section says
  what broke and how to move.
- `1.0.0` is a promise that a breaking change waits for `2.0.0`. It is not
  scheduled.

Tags are `v<version>`. A **release candidate** (`v0.4.0-rc.1`) is a
GitHub pre-release for testing: it may still change before its final
release, and it is never published to crates.io or npm
([RELEASING.md](RELEASING.md), "Release candidates").

"Breaking" means a program, script or host that worked stops working or
changes meaning. Adding is not breaking: a new word, a new command or
flag, a new key in a JSON object, a new MCP tool or optional argument, a
new C function. So read JSON by key, ignore keys you do not know, and do
not define names of your own that psanim might one day add: a later
release may add a word whose name a movie already uses for its own.

## Stability levels

| Level | Meaning |
|---|---|
| **Stable** | Kept working across patch releases, and across minor releases unless deprecated first. |
| **Experimental** | May change or vanish in any release, with no deprecation period. Marked as such in its docs. |
| **Internal** | Not a surface. Do not depend on it. |

## Surfaces

### Stable (from 0.3.0)

- **The vocabulary.** Every word in the table in
  `crates/psanim/src/api.rs`, which `psanim api` prints and
  [the reference](../skills/psanim/references/vocabulary.md) is generated
  from, core and pk libraries alike: its name, its stack effect and what it
  does. The library names that `use` loads (`/pkmotion use`), and the
  declaration keys of `animation` that the reference lists. A test fails if
  the table, the interpreter, the prelude and the libraries disagree, so the
  table is what is defined.
- **The command line.** The commands, their flags and exit statuses
  ([cli.md](cli.md)), and the shape of every `--json` result: its keys,
  their types and meanings, `"ok": false` with an error on failure. New
  keys may appear in any release. Text meant for people (messages, error
  wording and suggestions, `--help`, the plain output of every command) is
  not part of it and may be reworded: match on JSON keys and error kinds,
  not on text.
- **MCP tool names and input schemas.** The tools that `psanim mcp`
  serves (and the plugin starts): `check`, `sheet`, `frame`, `api`,
  `start_render`, `render_status`, `render_result` and `cancel_render`,
  their argument names, types and enumerations. A new optional argument
  or a new tool is not a break; renaming or removing one, or making an
  optional argument required, is. The tools refuse an argument they do
  not know, so a new argument is always optional.

### Experimental

- **The `psanim` crate's Rust API** ([rust.md](rust.md)): `Movie`,
  `Options` and the rest. The release pipeline compares it with the last
  release, types and the PSCat version included: a patch in which it finds
  a break is refused, and so is a minor with one that was neither
  deprecated in the release before nor recorded with its reason in
  [rust-api-breaks.toml](rust-api-breaks.toml)
  ([RELEASING.md](RELEASING.md#the-rust-api-check)). A recorded break needs
  no [deprecation](#deprecation) while the API is Experimental. Before any
  of it can be Stable: a decision on which items are the API (every public
  module counts today, the engine's helpers included), and whether the
  PSCat types it uses belong in it.
- **The C ABI** of `psanim-ffi` (`crates/psanim-ffi/include/psanim.h`):
  the functions, constants, `psanim_options` and the error kinds may
  change in any release until it has users outside this repository. It
  is built from the repository, not published.
- **The browser API and the npm package** ([wasm.md](wasm.md)): versioned
  with the rest and changed with care, but Experimental until a release
  lists them as Stable here.
- **Rendered pixels.** Exact rendered bytes change between versions:
  anti-aliasing, font rasterising, colour handling and PSCat version
  moves all touch them. A film looks the same; it is not byte-identical.
  Compare renders by eye or with a tolerance, never by hash, across
  versions. What is kept: within one build, the same movie with the
  same options, parameters, seed and inputs (audio, clock and events)
  gives the same frame for the same time.
- **What `check` judges.** Its findings and their thresholds (blank,
  still, pop, loop seam) are heuristics and are tuned; the JSON keys that
  carry them are Stable, the verdict for a given movie is not.
- **The gallery and the catalog**: the gallery films are examples, not an
  API, and `psanim catalog` entries, their parameters, the values they
  publish (`componentvalue`) and their drawing
  are polished freely. The website too.
- **Timings and the defaults of limits**: speed, step counts, the default
  budgets. Set a limit explicitly when a host relies on it.
- **The lines `psanim watch --json` writes** ([cli.md](cli.md), "`watch`,
  in detail").
- **The results of the MCP tools** (their fields), and **anything the docs
  mark experimental**.

### Internal

- Repository scripts (`scripts/`), CI workflows, and the contributor
  tooling in `.claude/`.
- **Library internals**: a library's internal procedures and
  dictionaries, and anything the prelude defines that the vocabulary
  table does not list. A movie that relies on one may break in any
  release.
- **What the page of `psanim watch` asks its server for**: the addresses
  and the answers.
- `psanim-wasm`'s Rust API, the Rust modules, and the repository's file
  layout.

## Deprecation

A Stable surface is removed or changed incompatibly only in a **minor**
release that comes **at least one minor release after** it was
deprecated:

1. In release `0.N`, the surface still works and says it is deprecated
   and what replaces it: a warning on stderr for a command or flag, a
   `deprecated` note in the description of an MCP tool or argument and in
   the vocabulary reference for a word, and an entry under "Deprecated" in
   the release's `CHANGELOG.md` section.
2. In release `0.N+1` or later, it may be removed. The `CHANGELOG.md`
   section lists it under "Removed".

A deprecation is never first announced in the same release that removes
the surface.

### Exceptions

- **Security.** A fix may change or remove a surface immediately, with
  the reason in the release notes ([security.md](security.md)).
- **Bugs that contradict the reference.** A word that does not do what
  [the reference](../skills/psanim/references/vocabulary.md) says is
  fixed in a patch release.
- **An option the reference does not list.** It may become an error in a
  minor release without being deprecated first, and so may a value the
  reference does not list for an option that takes one of a few names.
  Until then psanim passed over it, and nearly always it is a misspelling:
  `/at 5` for `/At 5` in the options of `place` left the part at its
  default start. The release's `CHANGELOG.md` section lists the change as
  breaking.
- **Experimental and Internal** surfaces, as above.

## Reporting a break

If a patch release broke something marked Stable, that is a bug: please
[open an issue](https://github.com/PSCatLabs/psanim/issues/new).
