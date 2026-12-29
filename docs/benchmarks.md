# Benchmarks

Measured on 2026-11-23 on one machine: Apple M4 (10 cores), 16 GB,
macOS, rustc 1.96.1, release build, ffmpeg 9.0. Wall-clock, one run
each; treat differences under 10% as noise. Repeat them with the commands
shown.

## The gallery, at full size

`scripts/bench_gallery.sh` (36 frames per piece, spread over a pure
movie; the first 36 in order for a stateful or persistent one):

| Piece | Mode | Size | Frames | Load ms | Median ms/frame | p95 | 1 thread fps | Threads | All-core fps |
|---|---|---|---|---|---|---|---|---|---|
| one-frame | pure | 1280x720 | 1215 | 1.0 | 3.4 | 16.7 | 205.5 | 10 | 629.4 |
| epicycles | pure | 1280x720 | 660 | 0.9 | 11.9 | 22.5 | 78.2 | 10 | 368.1 |
| afterglow | pure | 1280x720 | 597 | 1.6 | 19.3 | 22.2 | 57.1 | 10 | 280.6 |
| paper-boat | pure | 1280x720 | 999 | 1.4 | 29.2 | 59.6 | 32.0 | 10 | 146.9 |
| orrery | pure | 1080x1080 | 360 | 1.5 | 76.3 | 77.9 | 13.1 | 10 | 57.5 |
| taiji | pure | 1080x1080 | 720 | 0.8 | 55.5 | 57.3 | 18.0 | 10 | 78.4 |
| tesseract | pure | 1080x1080 | 840 | 1.0 | 20.0 | 24.9 | 48.7 | 10 | 224.7 |
| lissajous | pure | 1080x1080 | 480 | 1.0 | 68.0 | 70.2 | 14.7 | 10 | 70.1 |
| neon | pure | 1280x720 | 360 | 1.1 | 45.0 | 45.8 | 23.9 | 10 | 119.1 |
| ripple | pure | 1280x720 | 300 | 9.1 | 53.4 | 55.2 | 18.7 | 10 | 82.7 |
| letter | pure | 1280x720 | 750 | 12.7 | 97.1 | 117.4 | 12.2 | 10 | 56.7 |
| halftone | pure | 1280x720 | 480 | 1.1 | 255.7 | 268.7 | 4.2 | 10 | 21.9 |
| tidewater | persistent | 1280x720 | 576 | 6.7 | 36.6 | 73.4 | 37.9 | 1 | 37.7 |
| murmuration | stateful | 1280x720 | 780 | 8.2 | 92.4 | 95.5 | 10.9 | 1 | 11.1 |

Reading it:

- **Pure movies scale with cores**: 3 to 5 times on this 10-core machine
  (4 performance cores, 6 efficiency cores, and the figure includes each
  worker loading the program). Every pure piece but Halftone renders
  faster than it plays: Halftone gives 21.9 frames a second for a film of
  30.
- **Stateful and persistent movies use one thread.** Murmuration spends
  its time in the simulation (a 1,200-bird flock in interpreted
  PostScript, two ticks a frame, about 30 ms a tick); Tidewater in paintkit's watercolour washes.
- **What a frame costs** is mostly layers. One-frame has almost none.
  Orrery has two full-canvas ones (a blurred star field and a glow),
  about two thirds of its 76 ms.

## Whole films, encoded

`scripts/build_gallery.sh`: render every frame and encode H.264 through
ffmpeg, time from first frame to finished file.

| Piece | Frames | Wall time | Threads | Frames/s | File |
|---|---|---|---|---|---|
| one-frame | 1215 | 3.7 s | 10 | 331 | 1.1 MB |
| epicycles | 660 | 3.0 s | 10 | 225 | 3.6 MB |
| afterglow | 597 | 5.6 s | 10 | 114 | 4.6 MB |
| paper-boat | 999 | 13.4 s | 10 | 77 | 14.6 MB |
| orrery | 360 | 9.4 s | 10 | 40 | 40.9 MB |
| taiji | 720 | 10.9 s | 10 | 67 | 3.5 MB |
| tesseract | 840 | 6.5 s | 10 | 131 | 8.8 MB |
| lissajous | 480 | 9.0 s | 10 | 55 | 8.5 MB |
| neon | 360 | 3.3 s | 10 | 111 | 0.3 MB |
| ripple | 300 | 4.8 s | 10 | 65 | 9.3 MB |
| letter | 750 | 13.3 s | 10 | 57 | 1.2 MB |
| halftone | 480 | 23.5 s | 10 | 21 | 39.8 MB |
| tidewater | 576 | 21.7 s | 1 | 27 | 0.8 MB |
| chalk-proof | 1110 | 57.9 s | 1 | 19 | 0.9 MB |
| murmuration | 780 | 91.9 s | 1 | 8.5 | 12.8 MB |

A 40-second 720p film in 13 seconds; a 12-second 1080-square loop of
3,300 marks a frame in under 10.

## The Pages gallery render (#151)

The "Render the gallery" step of `.github/workflows/pages.yml`, every
film rendered (`gh workflow run pages.yml --ref <branch> -f force=true`),
46 films, on GitHub's hosted `ubuntu-latest` runners (4 vCPUs), measured
2026-12-03. A run's per-film table is in its job summary and in
`site/gallery/timings.json` (`scripts/render_gallery.py`).

Hosted runners are not one machine. The same commit drew an AMD EPYC
7763, an AMD EPYC 9V74 and an Intel Xeon 6975P-C, and the same films
took half as long again on one as on another. Compare only runs on the
same CPU, which `timings.json` and the step's first line now name.

One commit, four runs started together; the lanes are the
most films of each kind at once:

| Run | Lanes | CPU | Render step | Cores busy |
|---|---|---|---|---|
| [47208977810](https://github.com/PSCatLabs/psanim/actions/runs/47208977810) | one film at a time (`GALLERY_JOBS=1`) | EPYC 9V74 | 2698 s (45.0 min) | 0.57 |
| [47209011936](https://github.com/PSCatLabs/psanim/actions/runs/47209011936) | 1 pure + 3 single-threaded (the default) | EPYC 9V74 | 1786 s (29.8 min) | 0.96 |
| [47208988449](https://github.com/PSCatLabs/psanim/actions/runs/47208988449) | 1 pure + 1 single-threaded | EPYC 7763 | 2291 s (38.2 min) | 0.92 |
| [47209000814](https://github.com/PSCatLabs/psanim/actions/runs/47209000814) | 1 pure + 2 single-threaded | Xeon 6975P-C | 1528 s (25.5 min) | 0.96 |

On the same CPU, films side by side cut the render by a third (2698 s
to 1786 s). One at a time, the six single-threaded films took 1383 s of
the 2698 with three of the four cores idle; side by side they run beside
the pure films. On the EPYC 7763 the default lanes took 2221 s and
2244 s (runs 47197453452 and 47222694291) against 2291 s with one
single-threaded lane: fewer lanes keep the cores busy too, and gain
less. Main's `build_gallery.sh` alone (run 47197123423, the "before"
run) took 2082 s on a CPU it did not record (not an EPYC 7763: its MP4s
match the other CPUs', below), so it compares runners, not schedules.

With the cores busy 96% of the run, more lanes cannot help. What is left
is less work (a stateful film's contact sheet and poster replayed it from
the start: murmuration's whole build was 2.5 times its video render,
chalk-proof's 3.9; since #403 the poster comes from the video's run and
the sheet renders beside it, "The poster and sheet in the video's run",
below) or more runners.

The films are the same. `scripts/build_gallery.sh` is unchanged, so
every film's cache key is too. Every key, poster, contact sheet and
source matched across the six runs of one main (all of the above but
47222694291, which rendered a later main), for all 46 films. The MP4s
follow the CPU, not the schedule: the EPYC 9V74 and Xeon runs (one at a
time or side by side) and main's script alone made every MP4 byte for
byte the same, and the two EPYC 7763 runs agree with each other but differ
from those in 35 of 46 MP4s. The stills match; x264 writes different
bytes on that CPU.

### Across runners

Since #151's second part the films render on up to four runners at
once (`.github/workflows/pages.yml`: plan, shards, assemble). Measured
on pull request #399, 2026-12-08, every film rendered (the PR changed
`build_gallery.sh`, which every key hashes):

| Shard | CPU | Films | Render step | CPU s | Cores busy |
|--:|---|--:|--:|--:|--:|
| 1 | EPYC 9V74 | murmuration alone | 491 s | 516 | 0.26 |
| 2 | EPYC 9V74 | 15 | 507 s | 1867 | 0.92 |
| 3 | Xeon Platinum 8370C | 15 | 679 s | 2570 | 0.95 |
| 4 | EPYC 7763 | 15 | 615 s | 2261 | 0.92 |

The whole run ([48170933418](https://github.com/PSCatLabs/psanim/actions/runs/48170933418))
took 14.2 minutes from start to the Pages artifact: about one minute
before the shards render (plan 8 s; a shard's ffmpeg about 15 s and its
CLI build about 30 s from the shared Rust cache), the slowest shard's
11.3 minutes of render, and 1.8 minutes to assemble and build the site.
The last single-runner run of the same main, the nightly
[48109159392](https://github.com/PSCatLabs/psanim/actions/runs/48109159392)
on an EPYC 9V74, took 34 minutes, 28.4 of them rendering (1701 s).

The floor is the slowest shard: hosted runners differ by half again in
speed, and the plan shares films by the previous run's CPU seconds, not
by the CPU a shard draws. Murmuration alone took 491 s; since #403 (below) the other shards are
the tail.

With nothing to render (run
[48173690976](https://github.com/PSCatLabs/psanim/actions/runs/48173690976),
the same films from the cache), no shard starts and the run takes 3.4
minutes, the assemble job's site build most of it.

### The poster and sheet in the video's run

Since #403 `build_gallery.sh` makes a film's poster and contact sheet in
the MP4's `psanim render` (`--poster`, `--contact-sheet`): the poster is
the video's own frame, and the sheet renders at its 400-px size on a
second thread beside the video. Before, `frame` and `sheet` each played a
stateful or persistent film from the start, one after the other.
`check` was still its own pass (until #417, below). Murmuration's shard, every film rendered:

| Run | CPU | Video render | Whole build, wall | CPU s | Whole / video |
|---|---|--:|--:|--:|--:|
| [48194902541](https://github.com/PSCatLabs/psanim/actions/runs/48194902541) (before) | EPYC 9V74 | 211.9 s | 532 s | 557 | 2.51 |
| [48193635126](https://github.com/PSCatLabs/psanim/actions/runs/48193635126) (before) | EPYC 9V45 | 150.9 s | 353 s | 374 | 2.34 |
| [48201591135](https://github.com/PSCatLabs/psanim/actions/runs/48201591135) (after, PR #412) | EPYC 7763 | 245.4 s | 391 s | 572 | 1.59 |

The runners drew different CPUs, so the ratio is the comparison: the
build went from about 2.4 times the video to 1.6. What is left beyond the
video is mostly `check`: on an Apple M4 with main's binary, murmuration's
`check` took 77.6 s, `frame` 35.1 s, `sheet` 77.4 s and the video 200.6 s,
one after another. The
CPU seconds do not fall, since the sheet is still a pass through the
film; the wall time does. In that run murmuration's shard was no longer
the slowest: the tail was a 15-film shard on a Xeon Platinum 8370C (647 s
of render). The other shards took 437 s (16 films) and 440 s (14 films),
both on a Xeon 6975P-C.

### `check` beside a one-threaded render

Since #417 a stateful or persistent film's `check` runs in a second
process beside the MP4's render, with `--sweep 8`, which takes the clock
out of what it looks at (with `--sweep` the look around storyboard beat
starts has no time limit either), so a busy machine does not change its
findings. A pure film's `check` still runs first, on its own: its render
keeps every core busy, and `--sweep 8` would cost the slowest pure films
much more than their time-sized scan (on an Apple M4, halftone's `check`
7.9 s against 57.0 s with `--sweep 8`, trailer's 8.9 s against 32.1 s).

Murmuration alone, `FORCE=1 NOGIF=1 scripts/build_gallery.sh murmuration`
on an Apple M4 (10 cores, shared with other work), main's script and this
one alternated with the same binary:

| Run | Script | Video render | Whole build, wall | CPU s | Whole / video |
|--:|---|--:|--:|--:|--:|
| 1 | main | 97.6 s | 155.2 s | 228 | 1.59 |
| 2 | #417 | 100.3 s | 101.1 s | 237 | 1.01 |
| 3 | #417 | 100.5 s | 101.3 s | 239 | 1.01 |
| 4 | main | 97.8 s | 155.4 s | 228 | 1.59 |

The build is now the video's length: 54 s less wall time, about 4% more
CPU, from three passes at once. `check.json` is
the same but for `pop_scan.sized_by` ("flag" for "time"), and the same
as a standalone `check --sweep 8`.

## CI wall time (#237)

Every completed run of `ci.yml`, `pages.yml`, `release.yml` and
`compare.yml` from 2026-12-03 to 2026-12-10 (466, 220, 32 and 5 runs),
per job and per step from `gh api .../actions/runs/ID/jobs?filter=all`,
on GitHub's hosted runners. Wall time is from the run's creation to the
end of `ci-ok`, for runs that finished (not those a newer push replaced),
so it starts with #397's `ci-ok`, 2026-12-08. "Since #448" is the last
day and a half, after the sharded Pages build, the finer engine id, the
per-SHA push groups and the browser checks had all landed.

A pull request's kind is the jobs its `changes` job started: **engine**
when `msrv` ran (a Rust source, manifest or widget changed), **host**
when `ffi-macos` or `wasm-smoke` ran but not `msrv` (web/, hosts/,
npm/, their scripts), **docs** when only the platform jobs ran.

| Kind | Runs | Median | p90 | Runs since #448 | Median | p90 |
|---|--:|--:|--:|--:|--:|--:|
| PR, docs | 17 | 8.6 min | 16.9 min | 6 | 9.2 min | 10.3 min |
| PR, host | 15 | 10.5 min | 23.1 min | 5 | 10.1 min | 10.6 min |
| PR, engine | 47 | 9.4 min | 11.0 min | 26 | 8.6 min | 14.5 min |
| push to main | 59 | 9.8 min | 12.6 min | 27 | 9.8 min | 12.5 min |

The kinds take the same time because they wait on the same jobs: the
platform jobs run for every change a test reads, and `test-windows` is
the longest. Per job, pull requests since #448, final attempts
(minutes; 23 to 38 runs each):

| Job | Queue, median / p90 | Run, median / p90 |
|---|--:|--:|
| `test` (Linux) | 0.0 / 0.1 | 6.1 / 6.7 |
| `test-macos` | 0.1 / 0.3 | 6.2 / 7.3 |
| `test-windows` | 0.0 / 0.1 | 7.9 / 10.1 |
| `ffi-macos` | 0.1 / 0.1 | 4.4 / 5.7 |
| `wasm-smoke` | 0.0 / 0.0 | 1.4 / 2.0 |
| `msrv` | 0.0 / 0.0 | 0.5 / 0.5 |

Over the week, of the 84 successful pull-request runs that started
`test-windows`, it finished last in 62. In each platform job the `Test`
step is nearly all of it (medians since #448: Linux 298 s, macOS 308 s,
Windows 372 s), in two halves:
compiling the workspace in release (rust-cache restores the
dependencies, not the workspace's own crates: 83 s, 118 s and 164 s in
run 48469830968) and then some forty test binaries, one after another
(238 s, 210 s and 284 s). The longest binaries are `templates` (40 to
52 s), the CLI's `visualizers` (39 to 44 s), `docs` (25 to 29 s),
`pachinko` (17 to 23 s) and `check` (14 to 23 s). Sharing one release
build between jobs cannot help here: each platform job builds for its
own OS, and a Pages shard's CLI build from the shared cache (about 30 s)
is shorter than waiting for another job's.

Nor does less debug information. PR #523 tried
`CARGO_PROFILE_RELEASE_DEBUG=line-tables-only` (line tables in place of
Cargo.toml's `debug = 1`) in the jobs that build the tests. On its warm
run (48526006918, dependencies restored with a full match) the
workspace's release compile took 87 s on Linux and 172 s on Windows,
against 83 s and 164 s with full debug info in 48469830968, and the test
binaries 265 s and 295 s against 238 s and 284 s: no gain beyond the
noise between runners. It was not kept.

**The test binaries side by side (#528).** Since #528 the platform jobs
run the suite with cargo-nextest (`scripts/test.sh`): every test in a
process of its own, tests from every binary at once, then the 7 doctests.
The run phase below is from the release build's `Finished` line to the
last `test result:` line of the job, from the jobs' logs (the median of
an even count is the mean of the middle two). Before: the 15 green
`ci.yml` runs on 2026-12-10 just before PR #531's first (48519889102 to
48542479619, pull requests and pushes to main), less 48526006918, PR
#523's line-tables experiment: 14 runs. After: the three runs of PR
#531 (48542817038, 48544194269, 48546021011). Seconds:

| Job | Before: median (range), n=14 | After: runs 1, 2, 3 |
|---|--:|--:|
| `test` (Linux) | 205 (164 to 269) | 197, 154, 115 |
| `test-macos` | 259 (174 to 274) | 199, 157, 186 |
| `test-windows` | 265 (182 to 310) | 170, 176, 133 |

The whole `Test` step (the release compile, 58 to 127 s on these runs,
plus the run phase) took 284, 220 and 173 s on Linux, 313, 260 and 312
on macOS, 298, 304 and 238 on Windows, against medians of 288, 366 and
426 s over the 30 green runs before. Three runs are a small sample
beside runners whose run phase varies by 100 s: every one is below the
median before, on Windows, the job that finishes last, by 90 to 130 s
and below every one of the 14; on macOS by 60 to 100 s; on Linux by 10
to 90 s, one of them inside the range before.

That is not the 3 to 4 minutes #528 hoped for. The binaries did not
leave the cores as idle as their one-after-another order suggested: each
runs its own tests in parallel, and the suite is CPU-bound. On run 1 the
tests' own times add up to 686 s on Linux, 510 on macOS and 591 on
Windows, run in 196, 196 and 169 s: 2.6 to 3.5 tests running at any
moment on average. What nextest most likely removes is each binary's
tail, where its last long test ran alone (`templates`, the CLI's
`visualizers`, `docs`); the slowest single test, `visualizers`' check of
every visualizer (37 to 45 s), now overlaps the rest. Less work or more
cores is what would shorten the run phase further.

**The macOS queue** is no longer the problem #237 was filed for: the
median wait over the week is 0.1 min and the p90 under 3. What remains
is a job that never gets a runner: 12 macOS jobs (`ffi-macos` 10,
`test-macos` 2) in 9 runs that week waited 15 to 25 minutes and were
cancelled with no runner assigned and no step run, the last on
2026-12-08; 242 other cancelled jobs were in runs a newer push replaced.
Two of those runs starved again on their second attempt and passed on
the third. Since #237 `ci-rerun.yml` reruns such a run once by itself,
and since #551 a second attempt that starved again once more.

**apt.** The `ffmpeg` step on Ubuntu (`apt-get update && apt-get
install ffmpeg`) takes 15 s at the median, but 15 of 705 took over two
minutes and the worst 34: the Azure Ubuntu mirror served the packages
at tens of kB/s (run 47269587855's `test`; nightly 48379931223's shard
2, which made that run 36 minutes instead of about 13). In `test` it
lands on the critical path. Since #527 every such step runs
`scripts/ci_install_ffmpeg.sh`, which gives `apt-get update` 90 s and the
download 240 s and tries once more when either runs out, so a slow mirror
costs at most about 12 minutes before the step fails; not yet measured on
a slow run.

The same mirror held `wasm-smoke`'s browser install (`playwright install
--with-deps chromium webkit`, which runs apt for the browsers' system
libraries) to the job's 30-minute limit once (#547). Of the 116 runs of
that step from 2026-12-09 06:34, when the browser checks landed, to
2026-12-10 16:00 (its first name, "Chromium and its system libraries",
included; not the six installs of a one-off trial run), 113 passed: 24 s
at the median, 44 s at p90, 62 s at p95, 261 s at the most, 2 over two
minutes. Three failed. Run 48579311632 (main at e4cbfe2) fetched packages
at tens of kB/s for 29 minutes until the job's limit cancelled it.
48464197344 and 48518305039 failed in 2 s: their `apt-get update` read
no Ubuntu source at all (no mirror list, only packages.microsoft.com), so
apt found none of the packages; both ran on runner image ubuntu-26.04
20261207.23.1, which other runs that day used without trouble. All three
passed on a second attempt, on another runner. Installing the
`playwright` package itself took 1 to 3 s in all 116 runs. Since #547 the
step runs `scripts/ci_install_playwright.sh`: Playwright's package list
for the runner's Ubuntu, `apt-get update` in 60 s and the download in
240 s, then the browsers (a no-op when the cache has them; 16 to 20 s
each cold in PR #503's runs) in 150 s, each tried once more; at most
about 15 minutes before it fails. And `ci-rerun.yml` reruns a run once
when the only thing wrong besides a job that never started is an install
step whose last attempt ran out of time (this one, or `test`'s
`ffmpeg`): 48579311632 would have been rerun. Since #551 the scripts
tell the fast failure apart: a retry on the same runner reads the same
sources, so after an `apt-get update` that succeeded and a download that
failed fast they ask `apt-cache policy` whether any Ubuntu archive is
listed, and when none is they fail at once with "no Ubuntu apt sources:",
which `ci-rerun.yml` also reruns once (another runner). Since #685 it also
reruns once when a package mirror answered 403 or 5xx while the browsers'
system packages were fetched, and apt reports nothing else wrong: run
49171994568 got a 403 from packages.microsoft.com twice in 9 s, and passed
when rerun by hand. Any other fast install failure, a 404 included, is
still left alone. The check has run on the recorded
apt output of 48464197344 with stand-ins, and on a healthy runner's real
`apt-cache policy` (CI job `test`); not yet on a runner that lacks the
sources.

The same failure hit the Pages workflow, which `ci-rerun.yml` does not
watch: PR #565's run 48641583661 failed on it in shard 1 and, rerun by
hand, in shard 2, and passed on a third attempt (#567). Every run that
found no Ubuntu sources so far (those two shards, Pages 48474942924's
shard 3, and the two `wasm-smoke` runs above) was on an AWS-hosted runner
(us-west-2 or us-east-1); its `ubuntu.sources` file was there, but
`apt-get update` read no mirror list. AWS runners usually work: 10 of 80
`test`, `wasm-smoke` and Pages shard jobs sampled on 2026-12-10 ran on
AWS, all on the image the failures had (ubuntu-26.04 20261207.23.1),
all reading the mirror list (`us-east-1.ec2.archive.ubuntu.com` or
`us-west-2.ec2.archive.ubuntu.com`), and all passed. The three Pages
failures ran `apt-get update` 5 or 6 s into the job, the two `wasm-smoke`
ones 54 s in, so the sources are not just written a few seconds late. Since #567 both install scripts mend such a runner
before their second attempt: they print its source files, wait 15 s and
run `apt-get update` again, and if there is still no Ubuntu archive they
add one (`archive.ubuntu.com` and `security.ubuntu.com`, or
`ports.ubuntu.com` on other architectures; the release, -updates and
-security, main and universe) in a file of their own. Only when that
fails too do they fail with "no Ubuntu apt sources:". This has run with
stand-ins (`scripts/ci_rerun_test.sh`) and, in throwaway run 48661044284,
on three Azure runners with `ubuntu.sources` moved aside, which made
`apt-get update` read only packages.microsoft.com as on the failing
runners: ffmpeg on ubuntu-26.04 (amd64, the archive added) and
ubuntu-24.04-arm (`ports.ubuntu.com`, noble), and the browsers' system
packages on ubuntu-26.04, each installed on its second attempt (its
fetch took 7 to 24 s after the 15 s wait). Not yet on an AWS runner that lacks the
sources.

**Caches.** Swatinem/rust-cache restored an exact key nearly every time
(the sampled logs say "full match: true"): its post-job step, which
saves only under a new key, took 3 s or more in 39 of 1273 CI jobs (3%). The
Playwright browsers and the build cache the Pages jobs share hit too.
On 2026-12-10 the repository's caches took 10.47 GB of the 10 GB GitHub
keeps before it evicts the least recently used: 5.3 GB of rust-cache on
main, a third of it keys from 2026-12-02 that no job restores any more,
3.0 GB on pull requests' refs (1.7 of rust-cache, 1.2 of Playwright),
four gallery entries of 339 MB and five Playwright entries. `scripts/cache_hygiene.py --dry-run` lists 24 of the
49 entries, 4.61 GB, as ones no run would restore again; since #237
`cache-hygiene.yml` deletes such entries daily.

**Pages on a pull request.** Sharded (#151, #399), a pull request's
Pages run took a median of 14.0 min (34 runs) against 41.3 min (19 runs)
on one runner before: plan 0.1 to 0.6 min, the slowest of four shards 8
to 12 min, assemble about 2. But 33 of those 34 runs started all four
shards, and the three plans read (runs 48460137186, 48497965671,
48509443361) all said "46 of 46 films to render": the cache they
restored, the 2026-12-09 nightly's, was keyed by an engine id that no
pull request's matched (48509443361: engine `3742e677...`, cache
`7c91b65a...`). Only two of the 34 ran after #509 (keyed by what each
film read) merged on 2026-12-10 08:24, both before any nightly had saved
films under it, so how often a pull request renders nothing now is not
measured yet. What can keep it from paying: main merges engine changes
many times a day, and only the nightly run saves main's films, so a pull
request whose base moved past the last nightly still renders every film.
The one run with nothing to render (48173690976) took 3.4 min.

**A release.** The tag's Pages run is the same build. Before sharding,
v0.2.0's took 59.3 min (run 47410045446) and the two candidates' 48.1
and 59.6; no tag has run since. A forced render of every film on four
runners stands in for it: 14.2 min (48170933418) and 12.7 min
(48193635126). `release.yml` took 20 to 39 min on the three tags:
`verify` about 5 min, then the macOS binary waited 8 to 17 min in the
queue on 2026-12-03 and 12-04 for a 2-minute build.

Not adopted, for the owner: **larger runners**. A Pages shard keeps its
4 vCPUs about 95% busy, so 8- or 16-core Linux runners would shorten
the render about in proportion; the platform jobs' tests keep their
cores busy too (above, #528), so a bigger runner would shorten both their
compile and their tests.
GitHub bills larger runners by the minute even for a public repository,
which the standard runners are not. Nothing here moved to one.

## The cost of the model

Measured while choosing the design (a small scene, 1280x720, one thread):

| What | Cost |
|---|---|
| Creating an interpreter | 1.4 ms |
| Loading artkit / paintkit into it | 4 ms / 10 ms |
| A frame with no rollback (erase, draw) | 1.2 ms |
| The same frame with `restore` / `save` around it | 0.9 ms |
| Copying a 1280x720 canvas | 0.26 ms |
| PNG-encoding it | 7 ms |

Rolling the interpreter back before every frame is free at this
resolution of measurement, which is what made "purity by rollback" the
design rather than an option. Workers that each load the program pay
milliseconds.

## PSCat's interpreter, before and after the host API

`cargo bench --bench perf` in the PSCat branch (best of three; four runs
each side):

| Workload | Before | After |
|---|---|---|
| fib 27 (procedure calls) | 88 to 90 ms | 89 to 90 ms |
| defloop 200k (dictionary writes) | 13 ms | 12 to 13 ms |
| fern (48k small fills) | 154 to 156 ms | 153 to 155 ms |

The only change on the interpreter's hot path is keeping the
last-popped procedure body for the error backtrace instead of dropping
it.

## The browser

Chromium, one thread, `scripts/wasm_smoke.mjs` and the playground:

| Movie | Size | Per frame |
|---|---|---|
| examples/hello.ps | 640x360 | 0.9 to 1.1 ms |
| the playground's pointer example (300 strokes) | 640x360 | 2.5 ms |
| gallery/epicycles | 640x360 | 14 ms |

## Pachinko in a browser (#392)

#363 asked that about 30 balls stay at about 4 ms a frame in Chrome. PR
#379 had measured only natively (Starfall 2.59 ms, Abyss 3.60 ms, the
default held stream). `scripts/bench_chrome.mjs` measures both games in
a browser and runs `psanim bench` on the same programs beside it.

Conditions, all of them:

- **Machine and tools.** Apple M4 (4 performance and 6 efficiency
  cores), 16 GB, macOS 27.2.1, measured 2026-12-08 on a shared
  machine (the 1-minute load average read 6 to 17 at the start of a run).
  Rust 1.100.1 (the toolchain `SDLC.md` pins), `main` at `6e26c0a`,
  `scripts/build_wasm.sh` (a 17.4 MB module) and `cargo build --release`.
  Browser: Playwright 1.65.2's headless Chromium, "Chrome Headless Shell"
  159.0.8154.6 (the browser CI runs), never a desktop Chrome. Its
  animation frames follow a 60 Hz timer, not a display's vsync.
- **The page.** `<psanim-widget time="run" fps="30" scale="1">` with the
  engine in the widget's Worker (the default), 300x420 pixels, in a
  headless page of its own, one per run. The site's pachinko page puts
  the widget in a slot up to 400 pixels wide, which the widget scales to
  about 1.33 pixels a unit on a 1x display and 2 on a 2x one: between
  this table and the next. The script wraps the driver's
  `frame` call and records, for every frame the widget draws, the
  `ms` the Worker reports: the engine's time for the steps and the
  render, and the conversion of the frame to straight RGBA that the
  wasm's `render` does and native `render_frame` does not (a 300x420
  frame: not measured apart), and not the
  `putImageData`. It also records the page's side of the call (the round
  trip) and the gaps between the page's own animation frames. The
  Worker's clock reads in steps of 0.1 ms.
- **The stream.** `Auto=1`, the knob held for ever. Frames from movie
  second 10 on are timed: 600 of them, 20 seconds, the same window in
  both arms (the one run in which the widget skipped a frame times the
  next frame in its place) (native: `--from 10 --count 600 -j 1 --scale 1`, the same
  program text). The widget skips no frame in 11 of 12 runs (the other
  skipped one in 600), so each run times every frame of its window.
- **The balls.** The world's count, measured over the same 600 frames in
  the browser and natively, which agree in every statistic (minimum,
  median, mean, p95, maximum) of the world's, the hand's and the tray's
  count, as a deterministic replay should. The widgets' default stream is about 13 balls
  on Starfall's board and 10 on Abyss's, so the 30-ball stream is a
  denser one: `Interval=0.1` on Starfall; on Abyss, which has no such
  param, a copy with its `/Launcher` `/Interval` at 0.07 and `Start=1000`,
  or the 100 balls in hand run out inside the window.

| Stream | Balls on the board, median (min to max) | In hand, median | Tray balls, median |
|---|---|---|---|
| Starfall, default | 13 (10 to 17) | 117 | 117 |
| Starfall, 30 balls | 29 (26 to 34) | 93 | 93 |
| Abyss, default | 10 (7 to 13) | 77 | 77 |
| Abyss, 30 balls | 33 (29 to 38) | 898 | 185 (the cap is 180) |

Median engine ms a frame over 600 frames, at scale 1, three interleaved
rounds (Chrome, then native, for each stream in turn; the three runs'
figures are shown, in round order):

| Stream | Chrome median | Chrome p95 | Chrome max | Native median | Native p95 | Chrome / native |
|---|---|---|---|---|---|---|
| Starfall, default | 4.8, 4.7, 4.8 | 5.3, 5.3, 5.4 | 20.7, 6.0, 14.6 | 3.24, 3.81, 3.27 | 5.7, 6.3, 5.7 | 1.48, 1.23, 1.47 |
| **Starfall, 30 balls** | **5.1, 5.1, 5.1** | 6.0, 6.0, 6.1 | 17.4, 6.3, 6.5 | 3.64, 3.71, 3.63 | 6.0, 6.2, 6.1 | 1.40, 1.37, 1.40 |
| Abyss, default | 6.0, 6.0, 6.0 | 6.3, 6.3, 6.3 | 7.0, 10.8, 25.1 | 4.17, 4.29, 4.15 | 8.0, 8.0, 7.1 | 1.44, 1.40, 1.44 |
| **Abyss, 30 balls** | **8.0, 8.0, 8.0** | 8.3, 8.4, 8.3 | 43.7, 12.9, 15.7 | 5.59, 5.56, 5.54 | 9.6, 9.2, 9.0 | 1.43, 1.44, 1.45 |

The page's animation-frame gaps over the same windows: median 16.7 ms,
p95 16.7 to 16.8 ms in every run. One gap in a run was 33 ms (a dropped
frame) in 5 of the 12 runs, none longer, so the engine in its Worker
did not stall the page at this size. The round trip the page sees (the
call, the Worker, the `putImageData`) is 0.1 ms more than the engine's
time.

**The 4 ms target is not met in the browser** (restated as measured in
the next section, #465). At 30 balls Starfall
takes 5.1 ms a frame in Chrome and Abyss 8.0, a frame budget of 33 ms
used about 15% and 24%. Native, on this machine and now, is 3.6 and 5.6
ms: the browser costs 1.4 to 1.5 times the native frame, close to the
1.5 to 2 times `docs/wasm.md` gives for a movie, and the native frame
alone is already near 4 ms. The same native bench read 2.59 ms and 3.60
ms for the default stream in #379 (on an M4; its load and frame window
are not recorded), and reads 3.2 to 3.8 and 4.2 to 4.3 ms today: compare
the ratios, not the absolute times. Thirty balls instead of 13 add 0.3 ms
in Chrome on Starfall (3.2 to 3.6 ms native), so the balls are not most of
that frame. Abyss gains 2.0 ms (1.4 native) from 10 balls to 33, and its
tray goes from 77 to 185 balls too. A native-only check separates them:
the default stream with `--param Start=1000` (a full tray, still 10 balls on the
board) took 4.96, 4.79 and 4.85 ms against 4.12, 4.01 and 3.98 with the
default `Start=100`, so about 0.8 of that 1.4 ms is the tray. Where the
rest of either frame goes was not measured.

At scale 2 (what a page on a 2x display asks for, 600x840 pixels), the
same script, three rounds:

| Stream | Chrome median | Native median | Chrome / native |
|---|---|---|---|
| Starfall, default | 7.9, 7.9, 7.9 | 4.92, 5.00, 4.94 | 1.61, 1.58, 1.60 |
| Starfall, 30 balls | 8.2, 8.2, 8.3 | 5.66, 5.55, 5.66 | 1.45, 1.48, 1.47 |
| Abyss, default | 12.1, 12.1, 12.1 | 8.27, 8.35, 8.43 | 1.46, 1.45, 1.44 |
| Abyss, 30 balls | 14.8, 14.7, 14.8 | 10.35, 10.16, 10.32 | 1.43, 1.45, 1.43 |

The same frame takes 1.6 to 2 times as long at four times the pixels. Abyss at
30 balls is the one stream where the page's animation frames began to
drop: 17, 216 and 126 gaps of more than 20 ms in the three runs (the
others had at most 2).

Reading it, and what this is not:

- **Spread.** The Chrome medians agree to 0.1 ms across the rounds
  though the load average ran from 6 to 17; the native medians moved
  more (Starfall's second round read 3.81 against 3.24 and 3.27 for the
  default stream), so the ratio moves with the native arm. A first
  build with Rust 1.96.1 gave the same Chrome medians to 0.1 ms.
- **The ratio is the page as played against `psanim bench` flat out.**
  The widget asks for a frame 30 times a second, so its engine rests
  between frames; `bench` renders back to back. The 1.4 to 1.5 times is
  everything that differs (wasm against native code, the pixel
  conversion, and a paced Worker against a hot loop), not the wasm's cost alone.
- **One machine, one browser.** An M4 is a fast machine; the figures say
  nothing of a phone or an x86 laptop, of Firefox or Safari, or of a
  page with a visible window and a GPU compositor. The Chromium here is
  the headless shell.
- **Timer.** `performance.now` in a Worker reads in 0.1 ms steps, so a
  median is good to about that.
- **Repeat it.** `scripts/build_wasm.sh && cargo build --release -p
  psanim-cli`, then `PLAYWRIGHT_DIR=<the playwright package> node
  scripts/bench_chrome.mjs --runs 3 --json out.json` (`--scale 2` for the
  second table; the script's header lists the rest).

### Where the frame goes, SIMD, the tray, and the target (#465)

Measured 2026-12-10 on the same M4 (macOS 27.2.1, Rust 1.100.1, the same
Playwright and Chromium), `main` at `511e12d`, which has Starfall's whip
(#524) and Abyss's kings and Kraken (#526, #534). Only one machine was
run. The streams still put 29 balls (26 to 34) on Starfall's board and 33
(29 to 38) on Abyss's, in the browser and natively alike.

**Where a 30-ball frame goes.** A copy of the module built with its
function names (`CARGO_PROFILE_WASM_STRIP=false`), driven from Node 24 as
the Worker drives it (a render every 1/30 s from 0, run mode), under
`node --cpu-prof`, the samples inside `pa_render` sorted by the first
frame of each stack that is one of these. The samples cover the 300 frames
from 0 to 10 s, when the board fills, as well as the 600 timed ones:

| Stream | Drawing (fill, stroke, arc, layers: PSCat's coverage and tiny-skia) | Interpreter and the rest | pkphysics (`worldstep`) | Straight-RGBA conversion |
|---|---|---|---|---|
| Starfall, 30 balls | 69% | 22% | 6% | 2.6% |
| Abyss, 30 balls | 77% | 16% | 6% | 1.3% |

The frame is drawing. The physics step is about a sixteenth of it; the
conversion to straight RGBA about 0.1 ms. A version of the conversion that
reuses its buffer and divides only pixels neither opaque nor clear read
the same to 0.02 ms in Node (three rounds of 300 frames each side) and was
not kept.

**The tray.** Natively, Abyss's default stream at `Start=1000` (a full
tray of 180, about 10 balls on the board), three rounds of `psanim bench
--from 10 --count 600 -j 1`: 4.29 to 4.32 ms a frame; with the tray's
balls not drawn (a `/tray { pop }` skin) 3.25 to 3.27; with no tray at all
(`/Tray false`) 3.01 to 3.02; at `Start=100` (77 balls in the tray) 3.60
to 3.63. Of the tray's 1.3 ms, 1.0 ms is drawing its balls (three discs a
pearl) and 0.25 ms everything else. The library already stops stepping
the tray 3 s after it last changed, and pkphysics already sleeps a settled
ball (#354), so sleeping more of the tray could save at most that 0.25
ms; it was not done. Drawing the tray more cheaply (fewer discs, or a kept
picture with `cachedlayer`) changes the picture, which `cachedlayer` does
too (it rounds differently from drawing straight onto the board): a
change for a blind review, not this issue. In play the tray takes or
gives a ball often (a launch, a payout, the feeder), so a kept picture
would likely be reused little; that was not counted.

**SIMD: kept.** `scripts/build_wasm.sh` now builds with `-C
target-feature=+simd128`, which turns on tiny-skia's SIMD pipelines. The
module is 17.32 MB (7.47 MB gzipped by Node's zlib), 0.12 MB smaller than
without. The pixels are the same byte for byte: every widget, visualizer,
catalog entry and gallery film the browser can open (95 of 97; two read
files) rendered at seven times by both modules in Node, and the two
30-ball streams over 300 frames each, hash the same. Chromium and WebKit
(`scripts/browser_smoke.mjs --playground ... chromium webkit`, the CI
browsers) pass every check with it. In Node, three rounds of 300 frames:
Starfall 4.93 to 4.97 ms without, 4.55 to 4.61 with; Abyss 7.61 to 7.63
without, 6.99 to 7.01 with.

In Chromium, `scripts/bench_chrome.mjs --wasm old,new` runs each
configuration with each module in turn in the same browser, then
natively, three rounds (these ran the module without SIMD first in every
round; the script now turns the order about each round). Median engine ms a frame over 600 frames, each
round's figure:

| Scale 1, two cores busy | Without SIMD | With SIMD | p95 without | p95 with | Native | Chrome (SIMD) / native |
|---|---|---|---|---|---|---|
| Starfall, default | 4.5, 4.4, 4.5 | 4.1, 4.1, 4.5 | 4.8, 4.8, 4.8 | 4.5, 4.5, 4.8 | 2.91, 2.91, 3.24 | 1.41, 1.41, 1.39 |
| **Starfall, 30 balls** | 5.0, 5.0, 5.3 | **4.6, 4.6, 4.6** | 5.9, 6.0, 5.9 | 5.5, 5.5, 5.6 | 3.27, 3.27, 3.47 | 1.41, 1.41, 1.32 |
| Abyss, default | 5.7, 5.7, 5.7 | 5.1, 5.1, 5.0 | 5.9, 5.9, 6.0 | 5.3, 5.4, 5.2 | 3.74, 3.73, 3.70 | 1.37, 1.37, 1.35 |
| **Abyss, 30 balls** | 7.5, 7.5, 7.5 | **6.8, 6.8, 6.8** | 7.8, 7.8, 7.8 | 7.2, 7.1, 7.1 | 5.11, 5.10, 5.10 | 1.33, 1.33, 1.33 |

| Scale 2, two cores busy | Without SIMD | With SIMD | Native | Chrome (SIMD) / native |
|---|---|---|---|---|
| Starfall, default | 7.6, 7.3, 7.9 | 7.0, 6.8, 6.7 | 5.34, 4.48, 4.52 | 1.31, 1.52, 1.48 |
| Starfall, 30 balls | 8.7, 8.0, 8.4 | 7.5, 7.6, 7.6 | 7.16, 6.46, 6.71 | 1.05, 1.18, 1.13 |
| Abyss, default | 11.4, 11.9, 11.5 | 9.7, 9.8, 9.8 | 7.37, 7.41, 7.37 | 1.32, 1.32, 1.33 |
| Abyss, 30 balls | 13.8, 14.4, 13.8 | 12.2, 12.9, 12.2 | 9.27, 11.13, 9.30 | 1.32, 1.16, 1.31 |

SIMD takes 7 to 13% off a frame at scale 1 (in every round but one:
Starfall's default stream read 4.5 both ways in round 3) and 5 to 18% at
scale 2. The p95 moves with the median.

**"Two cores busy"**: the runs above had two CPU hogs running beside them
(`.claude/skills/work-issue/scripts/load-run.sh -n 2`; load average 2 to
6). Without them, on this machine with nothing else to do (load average 2
to 4), the same script read medians of 8.2 to 10.8 ms in most runs, where
the busy runs read 4.1 to 7.5, in both arms, flipping between the two within a round
(Starfall at 30 balls without SIMD: 9.1, 5.4, 9.3). The Worker renders 5
ms in every 33 and rests, and macOS then seems to run it slower, on a
lower clock or an efficiency core: `psanim bench` and Node, which render
back to back, did not slow down, and Chromium's `--js-flags=--no-liftoff`
and `--disable-renderer-backgrounding` did not change it. That is what a
visitor's otherwise idle Mac may do, so a frame can take twice the scale-1
figures above (headless Chromium only: a page in a visible window was not run);
it is still under a third of the 33 ms a frame at 30 fps. The
measurements of #392 above had a load average of 6 to 17 and read like
the busy runs. The two-module comparison is only read from the busy runs.

**wasm-opt: not kept.** Binaryen's `wasm-opt -O3` (version 132, from npm)
on either module made it 0.4 to 0.5 MB smaller and no faster in Node:
Starfall 4.93 to 4.98 ms without SIMD, 4.54 to 4.63 with; Abyss 7.58 to
7.61 and 6.94 to 7.15, against the figures above; the pixels hash the
same. It would add a tool to every build of the module for nothing
measured.

**The target, restated.** #363 asked for about 30 balls at about 4 ms a
frame in Chrome. Natively the frame alone is 3.3 ms (Starfall) and 5.1
ms (Abyss), and the browser costs 1.3 to 1.4 times that (Starfall about
4.4 ms), so 4 ms is not met by the browser build. As
measured, on an Apple M4 in headless Chromium at scale 1 with the cores
awake: **with about 30 balls a frame takes under 5 ms on Starfall's board
and under 7 ms on Abyss's, 1.3 to 1.4 times the native frame**, and under
8 and 13 ms at scale 2. At scale 1 that is a fifth of the 33 ms frame at
30 fps, or up to twice as much on a quiet machine as above.

Repeat the comparison: build the old module, copy it aside, build the new
one (paths are from the repository's root), then `PLAYWRIGHT_DIR=... bash
.claude/skills/work-issue/scripts/load-run.sh -n 2 -- node
scripts/bench_chrome.mjs --runs 3 --no-balls --wasm old.wasm,web/psanim.wasm
--json out.json`.

## Particles

`particles` at 1280x720 on one core, `psanim bench` (median ms a frame,
best of three runs), measured on 2026-11-25 on the same M4 while other
jobs were running (load average about 15), so treat these as upper
bounds. A continuous emitter keeps about n particles alive (`/Rate n/4
/Life 4 /From -4`) with gravity and drag; "gust" adds a `/Gust`, which
integrates each particle through 1/60 s cells from its birth.

| Particles | Procedure | Median ms/frame | All-core fps |
|---|---|---|---|
| 1,000 | empty `{ }` (the physics and the loop) | 0.4 | 1466 |
| 1,000 | fade and a 2-unit disc (`setalpha`, `arc fill`) | 2.0 | 1247 |
| 1,000 | the same, with `/Gust` | 2.7 | 1196 |
| 10,000 | empty `{ }` | 2.3 | 1498 |
| 10,000 | fade and a 2-unit disc | 17.1 | 271 |
| 10,000 | the same, with `/Gust` | 19.8 | 243 |

Reading it: the native half (birth, flight, the gust cells) and the
loop together cost about 0.2 microseconds a particle; what costs is the PostScript procedure run
for each one, about 1.5 to 2 microseconds for a fade and a disc. Ten
thousand particles a frame render faster than real time on one core.
A `glowing` around the whole call adds one layer (a few ms), not one per
particle.

## Transparency groups against `faded`

A PSCat group (`<< /Alpha 0.5 >> begingroup ... endgroup`) against psanim's
layer (`0.5 { ... } faded`) around the same drawing, at 1280x720, `psanim
bench` (median ms a frame, three runs each, all shown), measured on
2026-11-27 on the same M4 while other jobs were running (load average
about 42), so the numbers are loose and only their ratios mean much.
The last column is a `faded` inside a group, which runs as a group of its
own; it was measured with the first version of #109 and not again since
psanim began asking PSCat whether a group is open.

| The drawing | Bare | `faded` | Group | `faded` inside a group |
|---|---|---|---|---|
| nothing | | 0.68 to 0.73 | 0.42 to 0.44 | |
| one full-canvas `rectfill` | | 1.9 to 2.4 | 4.1 to 5.6 | |
| one full-canvas `rectfill` at `0.5 setalpha` inside | | | 7.5 to 8.1 | |
| 24 discs of radius 150, overlapping | 3.5 to 5.4 | 6.6 to 11.9 | 24.6 to 29.5 | 20.3 to 32.3 |

Reading it: an empty group is cheaper than an empty layer (PSCat skips
the rows the layer left transparent), but painting inside a group costs
more than painting on a psanim layer, about twice for one fill and
three times for two dozen large overlapping ones. PSCat measured why
afterwards (PSCatLabs/pscat#1495): the cost is the composite at
`endgroup`, about 3 to 4.5 ms for a full 1280x720 group on its machine;
painting inside a group costs what painting on the page does, and the
group's 16-bit shadow is not the cause. Since then PSCat composites only
the painted span of each row (groups that cover part of the frame, 13
to 19% faster by its measurement; a full-canvas group, no faster). The
table above was measured before that change and not again. So
for a fade alone `faded` stays the cheaper choice in a movie; a group is
for what `faded` cannot do. The probes are one-line movies; to repeat,
write the scene and run `psanim bench`.

What #109 costs a movie that uses no groups (the checks it adds: one
`groups_open` call per layer open and close, `.framedone` per frame, a
look at the hint slots per native operator call), main's binary against
the branch's, alternating, one at a time, on 2026-11-27 (load average 16
to 58, so loose):

| Probe | main | #109 |
|---|---|---|
| Afterglow, 4 s (120 frames) rendered to PNGs on one thread, user CPU s | 23.4, 23.7, 30.3 | 22.4, 28.3, 28.7 |
| Neon, the same | 13.9, 10.4, 12.0 | 11.4, 13.8, 13.5 |
| 200,000 calls of `now` in one frame, `psanim bench` median ms | 11.40, 11.45, 10.87 | 11.90, 11.48, 11.18 |

No difference shows through the noise; the last probe bounds the
per-operator cost at a few nanoseconds a call at most.

## PSCat 0.8.0 and the chalk films (#1, #187)

Moving from PSCat `dbc1f1d` (0.7.1, git) to 0.8.0 from crates.io brought
drykit's native catch and knuckles (PSCatLabs/pscat#1587, #1604, #1608),
byte-identical output, and halved the chalk films' cost. Measured on
2026-12-07 with `psanim bench gallery/<film>/<film>.ps` (defaults: 48
frames at 1280x720, persistent), "before" built from `main` at
`5a8e8bc` and "after" from the #1 branch (the same engine source but for
the PNG encoder and a warning's wording), both on Rust 1.100.1, three rounds with before and after interleaved,
on the Apple M4 (10 cores, 16 GB) above under macOS 27.2. **Not a quiet
machine**: other sessions were building and rendering (load average about
14), so read the ratios, not the absolute times.

| Film | | Before (3 rounds) | After (3 rounds) | Ratio |
|---|---|---|---|---|
| chalk-proof | load | 728, 848, 829 ms | 399, 355, 344 ms | about 2.2x |
| | heaviest frame | 832, 924, 711 ms | 376, 342, 336 ms | about 2.3x |
| | mean frame | 22.7, 26.7, 19.9 ms | 10.8, 10.1, 9.9 ms | about 2.2x |
| chalk-lecture | load | 556, 561, 566 ms | 300, 302, 307 ms | about 1.85x |
| | heaviest frame | 553, 568, 563 ms | 287, 293, 296 ms | about 1.9x |
| | mean frame | 15.5, 15.8, 15.8 ms | 8.8, 8.5, 8.5 ms | about 1.8x |

The median frame (about 0.2 ms either way) is a frame that adds no
stroke: a persistent movie draws each stroke once, so the cost sits in
the load and the frames where strokes appear. The drychalk row of
"PSCat's libraries, per frame" below predates this move.

## Kept stroke rasters: `cachedlayer` (#171)

Chalk Proof reveals a stroke that spans several frames by drawing it
whole on each of them, clipped to what the chalk covered. Since #171 it
wraps that drawing in `cachedlayer`: the chalk is built once and its
pixels are put down through each later frame's clip. Measured on
2026-12-07 with `psanim bench <film> --count 1110` (every frame,
persistent, one thread), "before" being `main` at `6913e11` with its own
Chalk Proof and "after" being the #171 branch with the edited film.
Machine: Apple M4 (10 cores, 16 GB), macOS 27.2, Rust 1.100.1. The
machine was shared, with load averages 12 to 23 while gallery renders
ran. Read the ratios, not the absolute times.

| Chalk Proof | Mean frame | Whole film (mean x 1110) |
|---|---|---|
| before, three runs (1 alone, 2 alternated with after) | 29.8, 32.7, 34.5 ms | 33 to 38 s |
| after, three runs | 3.76, 3.82, 3.93 ms | 4.2 to 4.4 s |
| floor: each stroke drawn once, on its last frame (wrong picture) | 3.48 ms | 3.9 s |

That is about 8 to 9 times faster, close to the floor, where the only
cost left is the strokes themselves and the board. The film is not byte
for byte the same: chalk drawn on a transparent layer and put down
rounds differently from chalk laid straight on the board. On the last
frame 16,483 of 921,600 pixels differ, by at most 24 levels, along stroke
grain. Two blind before-and-after reviews, labels swapped, scored the
versions the same (6.5 of 10 each) and saw no difference at normal size.
No other film uses the word, and the whole gallery's other films hash
the same frame for frame.

## `cachedlayer` in Heron and Evening Harbour (#394)

Heron wraps its pen and wash bodies in `cachedlayer`; Evening Harbour
gives its revealed and swept strokes paintplan's `/Cache`. Measured on
2026-12-13 with `psanim bench <film> --count <every frame> -j 3`, "before"
being `main` at `51d1d82` with its own films and "after" the #394 branch
with the edited films. Apple M4 (10 cores, 16 GB), macOS 27.2, Rust
1.100.1; load averages 2.4 to 3.6. User CPU is for the whole bench run
(`/usr/bin/time -l`).

| Film | Mean frame before | after | floor | User CPU before | after |
|---|---|---|---|---|---|
| Heron (1380 frames) | 11.21 ms | 1.13 ms | | 30.9 s | 3.2 s |
| Evening Harbour (1260 frames) | 13.36 ms | 0.81 ms | 0.61 ms | 33.8 s | 2.1 s |

The Evening Harbour floor leaves `plan paintlive` out: the strokes in
progress are not drawn at all (a wrong picture). Both films change by a
few levels where a stroke is put down from a layer, and were reviewed
blind.

## What these numbers are not

- Not a comparison with other animation systems: none was run.
- Not GPU numbers: there is no GPU path.
- One machine, one run. p95 above the median in a reel (paper-boat,
  one-frame) is real: scenes differ in cost.

## An optimisation the gallery paid for

Blur and glow first processed the whole canvas whatever was drawn. An
agent's report measured a mostly empty blurred layer at 22 to 34 ms.
They now process only the box around what was drawn, grown by the
kernel's reach (bit-identical output, checked by a test). Afterglow went
from 41 ms to 19 ms a frame.

## Layers bounded to what is painted on them (#76)

Every `faded`, `blurred` and `glowing` used to clear, composite and (for
a glow) copy a whole canvas-sized layer, however little was drawn on it,
and each `blurred` or `glowing` paid that twice, once more for the layer
that captures its clip. Now a layer's end finds the box of what was
painted on it, and blur, glow, clip and composite touch only that box
grown by the spread and cut to the component's box; the page stays
canvas-sized (PSCat paints only onto one), is kept for the next layer
with the box it is dirty in, and the next layer clears only that box.
The output is byte for byte what it was: every gallery film's 16-frame
sheet, at the default size and at full size, and the catalog sheet, are
identical before and after.

Measured on 2026-12-01 on the same M4, on a machine other jobs were
loading: the 1-minute load average, read after each run, ranged from 4
to 103 (median 8, above 40 for 18 of the 120 runs).
`psanim bench <movie> -j 1 --count 48`, main's binary (`2a1c532`), the
branch's, and a second copy of main's as a control, interleaved, five
rounds. The first figures are the median ms a frame `bench` reports
(wall clock, so loaded), best of five and the middle run. The CPU
column is the user and system time of the whole run (loading the
movie, the 48 frames one by one, then the same 48 again on one worker),
best of five. Main against its own copy shows the noise
floor: within 5% at best of five. The fire, fireworks and terminal probes place the catalog entry
in a 1280x720 movie: fire in a 400 by 400 box, fireworks over the
whole frame, the terminal in an 800 by 500 box. The last four are
one-line probes with an 80 by 40 rectangle.

| Movie | main ms/frame | #76 ms/frame | control ms/frame | main CPU s | #76 CPU s |
|---|---|---|---|---|---|
| fire, placed | 8.9, 9.4 | 7.2, 7.6 | 9.2, 9.5 | 0.86 | 0.69 |
| fireworks, whole frame | 41.4, 44.3 | 37.0, 42.6 | 40.5, 48.3 | 3.44 | 3.07 |
| terminal, placed | 26.6, 29.3 | 21.3, 27.5 | 26.1, 33.0 | 2.53 | 2.05 |
| News Sign | 59.7, 73.1 | 54.5, 77.6 | 59.9, 62.5 | 5.71 | 5.22 |
| a small `faded` | 0.64, 0.68 | 0.24, 0.27 | 0.65, 0.84 | 0.06 | 0.02 |
| a small `blurred` | 2.08, 2.85 | 0.78, 0.86 | 2.08, 2.24 | 0.20 | 0.08 |
| a small `glowing` | 2.67, 2.95 | 0.79, 0.82 | 2.64, 3.65 | 0.26 | 0.08 |
| the same inside a `rectclip` | 3.02, 4.01 | 0.74, 0.82 | 3.01, 4.59 | 0.29 | 0.07 |

Reading it:

- **A small layer is now cheap.** A small `blurred` or `glowing` went
  from 2 to 4 ms a frame to under 1 ms. What is left was not measured
  piece by piece; it likely includes `.clipmask` painting the clip on a
  layer of its own (a full-canvas rectangle when nothing is clipped) and
  one read of the layer to find what was painted.
- **Placed components gain a few ms a frame**: the fire about 20%, the
  terminal about 20% at best of five.
- **A large layer gains little.** The fireworks glow over the whole frame
  and News Sign's radius-60 blurs reach most of its width, so their
  layers were already as big as the canvas; they move by about 10%, at
  the edge of the noise. Their remaining cost was not broken down; the
  blur of a large area and the drawing itself are the likely bulk.

## PSCat's libraries, per frame

What one typical use of each library costs when it is redrawn on every
frame of a pure movie, at 1280x720 on one core (`psanim bench` on a
one-line probe movie for each; the same M4):

| Library | The probe | Median ms/frame |
|---|---|---|
| dataviz | an 8-bar chart | 0.3 |
| fonts/neon | a 9-letter sign at 150 units | 1.5 |
| mathkit | two formulas at 70 units, stroked | 1.8 |
| artkit | a depth-6 L-system plant, stroked | 2.3 |
| hatchkit | a hatched disc, radius 300 | 3.5 |
| artkit | a 32x18 truchet `grid` | 6.3 |
| graph | a 40x40 `plotsurface` wireframe | 7.5 |
| qr | encode and draw a short URL | 12.7 |
| typewriter | 170 characters with the ink model | 25 |
| halftonekit | one full-canvas dot screen with a tone procedure | 69 |
| stipplekit | the full canvas stippled to a density gradient | 539 |
| drychalk | a whole board (Chalk Proof) | about 60,000 in all |

Reading it:

- **Vector libraries are cheap.** Fonts, formulas, plots, charts,
  L-systems, tilings and hatching cost a few milliseconds; a pure movie
  can redraw them every frame and still render faster than it plays.
- **Per-cell and per-character libraries are affordable.** Halftone
  screens and the typewriter's ink cost tens of milliseconds per layer
  or paragraph: fine on all cores (Halftone, five screens a frame,
  renders at 21 frames a second), not real time on one.
- **The texture libraries are too slow to redraw.** Stippling at this
  density is half a second a frame, and the dry media (chalk, crayon,
  charcoal) and paintkit are thousands of small fills a stroke. Use
  them the way Chalk Proof and Tidewater do: a persistent canvas, each
  stroke drawn once, so the cost of the picture is paid once over the
  whole film instead of once a frame. Anything computed that does not
  change (a QR code, a scatter, an L-system string) belongs in setup.

