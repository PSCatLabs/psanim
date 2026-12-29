# Security: running programs you did not write

A psanim movie is a program in a Turing-complete language. This page says
what the engine does about that, and what it does not.

## What a program can never do

- **Write files.** The engine never enables PSCat's write roots, so
  `(path) (w) file`, `renamefile` and `deletefile` fail with
  `invalidfileaccess`. There is no option to turn this on.
- **Use the network or start processes.** The interpreter has no
  operators for either.
- **Run a parameter.** A host's `--param` literal (`[1 2 3]`, `/sym`,
  `<< ... >>`), a page's JSON `params`, and every text value are read
  as data by a scanner of psanim's own, never by the interpreter: a
  procedure, `//name` or a word to run is refused, and a value is
  capped at 1 MiB, 32 levels of nesting and 100 000 elements. What the
  program then does with a value (`load exec` on a name it was given)
  is the program's business. The catalog's entries and the pk libraries
  never run one: a name a host gives them is looked up in their own
  table, and a name not there gives the default or an error, so
  `/Style /quit` on `/fire` draws its default flame.
- **Read the wall clock.** `realtime` and `usertime` return the movie
  time.

## What is bounded when the host asks

| Risk | Control | Default (library) | `--untrusted` |
|---|---|---|---|
| Reading files | `Options::read_roots` (PSCat read roots: `..` and symlink escapes refused) | open | built-in libraries only |
| | | CLI default: the program's own directory | |
| Endless or heavy setup, its `/Publish` included | `Budget::setup` steps and time | none | 400 M steps, 30 s |
| Endless or heavy frame (all its motion-blur samples together) or tick | `Budget::frame` steps and time | none | 200 M steps, 20 s |
| Memory | `Limits::max_memory` (needs `pscat::TrackingAllocator`; the CLI installs it) | none | 1 GiB of heap growth |
| A render that must stop now | `Options::interrupt` flag | unset | Ctrl-C raises it while `frame`, `sheet`, `render` or `catalog --sheet` writes; a second Ctrl-C kills the process (tested on Unix with SIGINT, SIGTERM and SIGHUP, on Windows with Ctrl-Break) |
| Huge canvases | 8000 pixels a side, enforced by PSCat | always | always |
| Layer and scope depth | 16 layers, 256 nested time scopes | always | always |

A limit error cannot be caught by the program (`stopped` does not see
it), and the movie remains usable: the next frame starts from the
checkpoint as usual.

```sh
psanim render stranger.ps -o out.mp4 --untrusted
psanim check  stranger.ps --max-steps 5e7 --max-seconds 5 --max-memory-mb 512
```

## The page of `psanim watch`

`watch` serves its page over HTTP, and any site open in the browser can
send requests to this machine. So:

- It listens on `127.0.0.1` only: nothing on the network reaches it.
- A request must name that address (or `localhost`) and the port as its
  `Host`, so a site whose name is made to point at this machine (DNS
  rebinding) is refused.
- One a browser marks as another site's (`Origin`, `Sec-Fetch-Site`) is
  refused, except to open the page. No answer allows another origin to
  read it, and none may be framed or embedded.
- A path is compared with the few names the server has. Nothing in a
  request reaches the file system, and nothing it can ask for changes
  anything but which frame is drawn.
- The page loads nothing from elsewhere, and shows the program's text
  (titles, errors, output) as text.

Every program on this machine, and every user of it, can open the page
while `watch` runs. The program itself runs under the same limits as with
the other commands: give `--untrusted` for one you did not write. The files
it names are looked at for changes only where it may read them.

## What is not guaranteed

Be precise about these before hosting psanim for others:

- **Limits are looked at between interpreter steps.** One long-running
  operator (a single enormous `fill`, a huge `image`) finishes before the
  step or time limit is checked. PSCat bounds the worst of these
  internally, but a single step can still take well over the nominal
  time. For a hard deadline, run the render in a process you can kill.
- **So is memory, with one step's work on top.** The heap can be past the
  limit until the operator at work is done. Where a short program could
  make a great deal in one step, psanim asks for the room before it starts:
  `taperpath`, the strokes of a `/Write` in `paintplan`, `splitlines`,
  `splitwords`, and text read by its characters. 41 lines tapered over
  60,000 widths would take 5 GB; under a limit of 64 MB they stop
  with the peak under 20 MB. Others are only noticed after: under the same limit,
  `projectpath` on 20,000 large curves peaked at 537 MB, and `typingplan`
  on a text of a million characters at 343 MB, before the error came
  (macOS, one thread). Leave room above the limit, or cap the process as
  well.
- **The memory limit counts the process heap**, not one movie's share.
  With several worker threads the cap is on the total. Each open layer is
  a full canvas (4 bytes a pixel); the limit of 16 layers bounds that at
  16 canvases per interpreter.
- **Total work is frames × per-frame budget.** A program may declare a
  long duration; bound `Options::duration` and the output size yourself.
- **In the browser** (`psanim-wasm`) there is no clock, so inside the
  engine only the step limit applies. `<psanim-player>` and
  `<psanim-widget>` run it in a Worker of their own and terminate the
  Worker when an open or a frame runs past their `timeout` (5000 ms unless
  set); with `thread="main"`, or `PsAnim` used directly, the module shares
  a thread with the page and a frame that takes long blocks it, bounded
  only by the step limit (the elements set 50 M a frame, which all the
  samples of a motion-blurred frame share).
- **Not a sandbox.** These are resource and access controls inside one
  process, built on PSCat's (see PSCat's `SECURITY.md`). They have not had
  an adversarial audit. For hostile input, add an operating-system
  boundary: a container or a `wasm` runtime, with its own memory and time
  caps.

## For embedders

```rust
use psanim::{Budget, Movie, Options, Scale};

let options = Options {
    scale: Scale::Width(640),
    duration: Some(20.0),                 // do not let the program choose
    budget: Budget::untrusted(),
    read_roots: Some(vec![]),             // built-in libraries only
    ..Options::default()
};
let movie = Movie::load(untrusted_source, &options)?;
```
