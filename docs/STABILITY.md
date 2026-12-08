# Stability

What a psanim release promises to keep, and what it does not. It holds for
the crates on crates.io (`psanim`, `psanim-cli`), the release archives, the
npm package and the plugin alike: they are one version
(`docs/RELEASING.md`).

## The rule

psanim is before 1.0, so it follows Cargo's reading of semver for `0.x`:

- **A patch (0.3.0 to 0.3.1) breaks nothing below.** It fixes bugs, and
  may add.
- **A minor version (0.3 to 0.4) may break** what is stable below, and
  its `CHANGELOG.md` section says what broke and how to move.
- **A release candidate** (`0.4.0-rc.1`) may still change before its final
  release. Cargo and npm never pick one unless asked by its exact version
  (npm: the `next` tag).

"Breaking" means a program, script or host that worked stops working or
changes meaning. Adding is not breaking: a new word, a new command or
flag, a new key in a JSON object, a new MCP tool or optional argument, a
new C function. So read JSON by key, ignore keys you do not know, and do
not define names of your own that psanim might one day add (see below).

## Stable

- **The vocabulary.** Every word in the table in
  `crates/psanim/src/api.rs`, which `psanim api` prints and
  [the reference](../skills/psanim/references/vocabulary.md) is generated
  from, core and pk libraries alike: its name, its stack effect and what it
  does. The library names that `use` loads (`/pkmotion use`), and the
  declaration keys of `animation` that the reference lists. A test fails if
  the table, the interpreter, the prelude and the libraries disagree, so the
  table is what is defined.
- **The command line.** The commands, their flags and exit statuses
  ([docs/cli.md](cli.md)), and the shape of every `--json` result: its keys,
  their types and meanings, `"ok": false` with an error on failure. New keys
  may appear in any release.
- **The C ABI** of `psanim-ffi`: the functions, constants and
  `psanim_options` in `crates/psanim-ffi/include/psanim.h`, their
  signatures, return codes, error kinds and the lifetime rules the header
  states. `psanim_options` is passed by pointer with no size field, so a new
  field in it is a breaking change and comes only in a minor version.
  `psanim-ffi` is built from the repository, not published.
- **The MCP server** that `psanim mcp` serves (and the plugin starts): the
  tool names (`check`, `sheet`, `frame`, `api`, `start_render`,
  `render_status`, `render_result`, `cancel_render`), their required
  arguments, and the fields of their results. Since the tools refuse an
  argument they do not know, a new argument is always optional. The
  sandbox (`plugin/README.md`) only ever tightens in a patch for security.
- **The `psanim` crate's public Rust API** ([docs/rust.md](rust.md)), under
  the same semver rule, which cargo enforces for `psanim = "0.3"`.

## Not stable

- **Pixels.** Exact rendered bytes change between versions: anti-aliasing,
  font rasterising, colour handling and PSCat version moves all touch
  them. A film looks the same; it is not byte-identical. Compare renders
  by eye or with a tolerance, never by hash, across versions.
- **What `check` judges.** Its findings and their thresholds (blank,
  still, pop, loop seam) are heuristics and are tuned; the JSON keys that
  carry them are stable, the verdict for a given movie is not.
- **Text meant for people**: messages, error wording and suggestions,
  `--help`, the plain (not `--json`) output of every command. Match on JSON
  keys and error kinds, not on text.
- **Timings and limits' defaults**: speed, step counts, the default
  budgets. Set a limit explicitly when a host relies on it.
- **Names outside the table.** A library's internal procedures and
  dictionaries, and anything the prelude defines that the table does not
  list: a movie that relies on one may break in any release. A later
  release may also add a word whose name a movie already uses for its own.
- **The catalog's and the gallery's looks**: `psanim catalog` entries keep
  their names and parameters within a minor series, but their drawing is
  polished freely; the gallery films are examples, not an API.
- **The browser API and the npm package** (`docs/wasm.md`): versioned with
  the rest and changed with care, but young; until this page lists them as
  stable, a minor version may change them without a migration path beyond
  the changelog.
- **`psanim-wasm`'s Rust API** and anything else not listed under Stable,
  including the repository's scripts and file layout.
