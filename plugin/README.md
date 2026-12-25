# psanim plugin for Claude Code and Codex

Animation as code, from an agent: the plugin gives Claude Code or Codex
the psanim skill (how to write, check, judge and render a PostScript
movie) and the psanim MCP server, whose tools are the skill's loop:

| Tool | What it does |
|---|---|
| `check` | Loads a movie and renders a sample of frames small; returns the report as JSON: errors with a PostScript backtrace, blank frames, a movie that never moves, pops, a loop's seam, the heaviest frame. |
| `sheet` | Renders frames onto one labelled contact sheet and returns it as a PNG the agent looks at. |
| `frame` | Renders one frame at time `t` (or index `frame`) as a PNG, with its coverage, bounding box and what the program printed. |
| `api` | The vocabulary, or one word's stack effect and meaning. |
| `start_render`, `render_status`, `render_result`, `cancel_render` | A render to `.mp4`, `.webm`, `.gif`, `.apng` or `.webp` (or, with `format`, alpha WebM, ProRes or lossless FFV1; `gif_colors` and `gif_dither` for a GIF; `no_sounds` leaves out the sounds the movie makes; `sounds` names a sound map inside the read roots, whose files must be inside them too) as a background job, for films longer than one tool call. Needs `ffmpeg` on `PATH`. |

Every movie tool takes the program as `source` (its text) or `path` (a
file), with optional `params`, `seed`, `signals` (CSV files), `audio`
with `audio_offset` ("Films with a soundtrack", below) and `texts`
(text signals for `textsignal` by name, as the command line's `--text
NAME=VALUE`: `{"now.playing": "Maple Leaf Rag"}`).

The server is `psanim mcp`, a command of the psanim binary itself (see
"Design" below). Registered by hand it is
`claude mcp add psanim -- psanim mcp` or `codex mcp add psanim -- psanim mcp`.

## Films with a soundtrack

`audio` names the film's sound file, and `audio_offset` the movie time its
first sample plays at. `check`, `sheet`, `frame` and `start_render` all
take them, as the command line's `--audio` and `--audio-offset`: the movie
reads the sound's analysis as the `audio.*` signals (unless `signals`
gives them), so a still is a frame of the film the render makes.
`start_render` also muxes the file.

With `audio`, a `sheet` shows the sound under each row of frames, its
beats, onsets and the movie's `/Cues` marked. `events` (`audio.beat`, say)
picks the frame at each event and the one before it, and `sync` on `check`
measures how many frames early or late the picture changes
(`docs/cli.md`, "The sound under a sheet" and "Sync").

- **The first call analyses the sound**, inside that call's time limit; a
  cancel or the limit stops the ffmpeg that decodes it too. The analysis
  is kept, so later calls read it: in the user's cache folder, as the
  command line keeps it (`docs/cli.md`, "`psanim analyze`", has the
  folders). With no home folder nothing is kept, and each call analyses
  again (twice for all but `check`, which need the movie's size first). A
  10-minute stereo file took 1.5 s as a WAV and 2.3 s as Opus the first
  time, 0.1 s from the cache (Apple M4, one run each). For a sound too long
  for one call, run `psanim analyze FILE` in a shell once: the CSV it
  writes beside the sound is read first.
- **The analysis must fit in the memory limit** (`--max-memory`, 1024 MiB
  by default), or the call fails and says so. The sound is read a part at a
  time: an hour fits in 320 MiB. The copy of the signals that the rendering
  threads share comes on top and is not counted (0.4 GB in all for an hour,
  on 1 thread or 4).
- **A WAV file needs no ffmpeg**; anything else needs `ffmpeg` and
  `ffprobe` on the server's `PATH`. Without them, or when the file holds
  no audio, the call fails and says so: it does not return a still drawn
  in silence.

## Install in Claude Code

```text
/plugin marketplace add PSCatLabs/psanim
/plugin install psanim@psanim
```

From a shell: `claude plugin marketplace add PSCatLabs/psanim`, then
`claude plugin install psanim@psanim`. Restart Claude Code (or run
`/reload-plugins`). From a checkout, `claude plugin marketplace add
/path/to/psanim` works the same way, and `claude --plugin-dir
/path/to/psanim/plugin` loads the plugin for one session without
installing it.

Adding the marketplace clones the repository; only `plugin/` is copied
into the plugin cache. A sparse clone fetches just what the plugin needs:
`claude plugin marketplace add PSCatLabs/psanim --sparse .claude-plugin plugin`.

## Install in Codex

```sh
codex plugin marketplace add PSCatLabs/psanim
codex plugin add psanim@psanim
```

The first command reads `.agents/plugins/marketplace.json`; the second
copies `plugin/` into Codex's plugin cache. Start a new session: the skill
appears as `psanim:psanim`, with the `psanim` MCP server's tools.
Depending on your approval settings, Codex asks before it calls an MCP
tool. Codex runs a plugin's hooks only after you trust them in `/hooks`.

## Where psanim comes from

The launcher (`scripts/psanim-mcp`) runs `psanim mcp` from the first of:

1. `$PSANIM_MCP_BIN`, a psanim binary you name (any version with the
   `mcp` command: a build from source, say);
2. `psanim` on `PATH`, then in `~/.cargo/bin`, `/opt/homebrew/bin` and
   `/usr/local/bin`, if its `psanim mcp --version` is at least the
   plugin's version;
3. the cached download of the pinned release (`psanim-release`, which
   equals the plugin's version);
4. a download of that release's archive for this machine from
   [GitHub Releases](https://github.com/PSCatLabs/psanim/releases),
   checked against the release's `SHA256SUMS` before it is unpacked into
   the cache: `~/Library/Caches/psanim/plugin` on macOS,
   `${XDG_CACHE_HOME:-~/.cache}/psanim/plugin` on Linux, or
   `$PSANIM_CACHE_DIR`. It happens once; delete the directory to remove it.

If the download fails (offline, or the release is not published yet), an
older psanim that has `mcp` is used with a warning; otherwise the server
does not start and its log says why. A SessionStart hook (`--hook`, which
never downloads) tells you when psanim is missing and what will happen.

**Platforms.** Releases carry prebuilt psanim for **macOS on Apple
silicon** (`aarch64-apple-darwin`) and **Linux on x86_64 with glibc 2.28
or newer** (`x86_64-unknown-linux-gnu`, Debian 10 and later). Only there
does the launcher download. On an Intel Mac, Linux on arm64, a musl Linux
(Alpine), a Linux with an older glibc, BSD or Windows it says so and
starts nothing: build psanim from this repository (`cargo build --release
-p psanim-cli`) and put `target/release/psanim` on `PATH`, or set
`PSANIM_MCP_BIN`. On Windows the hosts run `scripts/psanim-mcp.cmd`, which
finds `psanim.exe` that way; CI tests the Windows launcher (`.cmd` and
`.ps1`), but psanim has no prebuilt Windows binary.

`psanim mcp` first ships in psanim 0.3.0. Until that release is published
the download has nothing to fetch, so build psanim from source.

## Where files are saved, and what movies may read

The tools write a file only when a call names an `out_path`, and only
inside one directory, the **output root**, fixed when the server starts.
(The one exception is the analysis of an `audio` file: numbers made from
the sound, named by its hash, kept in `analysis/` in psanim's cache folder
so the next call need not make them again. It keeps at most 256 MiB,
dropping those not used for longest, and is safe to delete.)
The launcher picks the first of these that is an existing directory, not
`/`, and not inside the installed plugin:

1. Claude Code's plugin option **Render output folder** (`output_dir`;
   `/plugin configure psanim@psanim`);
2. `out-root = DIR` in `~/.config/psanim/plugin.conf` (or under
   `$XDG_CONFIG_HOME`; on Windows `%APPDATA%\psanim\plugin.conf`): every
   host, and the way to set it under Codex, which passes a plugin's
   server no arguments;
3. the project Claude Code names;
4. the directory the host starts the server in;
5. `renders/` in psanim's data directory (`~/Library/Application
   Support/psanim/renders`, `~/.local/share/psanim/renders`), created.

Codex starts a plugin's server inside the installed plugin, so without
`out-root` its files go to (5).

The output root is also where movies read files: a program (`run`,
`file`, images, components) and the files a call names (`path`, `audio`,
`signals`) are confined to it and to each `allow-read = DIR` line in the
same file. Relative names in a program start at the output root, with
one exception kept from the command line: a movie given as `path` finds
the components it loads by a relative name beside its own file. Symlinks out are refused. A soundtrack (`audio`) must also be a
self-contained file (WAV, AIFF, FLAC, Ogg, MP3, AAC, MP4/M4A or WebM, known
by its first bytes): ffmpeg picks its reader by content, and a playlist
would read files the server never checked. The analysis beside it
(`song.csv` for `song.ogg`), read when it is current, may not be a symlink
out either. Cancelling a call or a job,
or reaching its time limit, kills its process group: psanim and the
ffprobe and ffmpeg it started.

`out_path` must end in the tool's extension (`.png` for `sheet` and
`frame`; `.mp4`, `.webm`, `.gif`, `.apng`, `.webp`, `.mov` or, with
`format` `ffv1`, `.mkv` for a render), may not use `..` or a
dot-directory, and is written by rename from a temporary file beside it,
so a symlink at the destination is replaced, not followed. A cancelled
or failed render leaves nothing at its `out_path`.

## Limits

Each tool call has 60 s; a render job 3600 s. Frames are bounded to
40 million pixels (8000 a side), a sheet's frames to the same total, a
source to 1 MiB, an inline PNG to 3.75 MB (pass `out_path` for larger),
and each program runs under psanim's `--untrusted` budget with 1 GiB of
heap. Two render jobs run at once. `psanim mcp --help` lists the options;
each numeric one also reads an environment variable
(`PSANIM_MCP_TIMEOUT`, `PSANIM_MCP_JOB_TIMEOUT`, `PSANIM_MCP_MAX_PIXELS`,
...). Under Claude Code set them in `~/.claude/settings.json` (`{"env":
{"PSANIM_MCP_TIMEOUT": "300"}}`) and restart. Codex starts a plugin's
server with a fixed environment, so there register `psanim mcp --timeout
SECS` by hand instead. The client's own tool-call timeout (Codex's
default is 60 s) can also cut a call off: use the render jobs for long
renders.

The `--untrusted` budget each program runs under allows 30 s and 400
million interpreter steps for setup, and 20 s and 200 million steps per
frame (`--max-steps` lowers or raises the step caps). Run through the
server, `check` and `sheet` (six frames) passed on every gallery film,
every skill template, the pachinko widget and every visualizer without
touching it. The call limit is what a heavy film meets: `check` on the
gallery's Chalk Proof and Murmuration takes about a minute (as long as
on the command line, where a stateful film renders every frame up to
each sample), so give those `count`, `from` and `to`, or a longer
`PSANIM_MCP_TIMEOUT`.

## Design

- **A command, not a second binary.** The server runs each tool as a
  child process of its own executable (`psanim check --json ...`), so the
  tools and the commands are always the same version, the release
  archives need nothing new, and the launcher has one binary to find.
  A child also keeps the program's output off the JSON-RPC channel, turns
  a hang into a kill at the deadline, and makes cancel a kill.
- **No MCP crate.** Like PSCat's `pscat-mcp`, the server is newline-
  delimited JSON-RPC written on `serde_json`, which the CLI already
  uses. It speaks protocol revisions 2025-11-25 (what Claude Code
  2.1.337 asks for) and 2025-06-18 (Codex 0.170), and offers the newer
  one to a client asking for any other.
- **One skill source.** `skills/psanim/` in the repository is the skill;
  `plugin/skills/psanim/` is a copy made by `scripts/sync_plugin_skill.sh`,
  committed because the plugin is installed straight from the repository
  and Codex skips symlinks in a plugin. A test fails when they differ.

## Versions

The plugin's version is the psanim release it runs: both manifests and
`psanim-release` carry it, and `scripts/release.sh` sets them with the
workspace version (`docs/RELEASING.md`, "The plugin").
`/plugin update psanim@psanim` (Claude Code) or `codex plugin marketplace
upgrade psanim` then `codex plugin add psanim@psanim` picks up a new one.

## Layout

`plugin/` is the plugin for both agents: `.claude-plugin/plugin.json`
(Claude Code: the MCP server inline, the `output_dir` option),
`plugin.json` and `mcp.json` (Codex, with the `com.openai` interface
block), `hooks/hooks.json` (both), `skills/psanim/` (the copy), the
launcher (`scripts/psanim-mcp` for every host, `psanim-mcp.sh` on macOS
and Linux, `psanim-mcp.cmd` and `psanim-mcp.ps1` on Windows) and its pin
`psanim-release`. The marketplaces are `.claude-plugin/marketplace.json`
and `.agents/plugins/marketplace.json` at the repository root.

## Privacy

Everything runs on your machine. The plugin's one network request is the
download above, from this project's GitHub releases, once. The server
reads and writes only the directories described above and makes no
network requests.
