#!/usr/bin/env bash
# The rules of .github/workflows/ci-rerun.yml (#237, #547, #551), on
# recorded runs: its one `run: |` script, cut out of the workflow and run
# against real CI runs (scripts/ci_rerun_fixtures/, from `gh api
# .../runs/ID/attempts/N/jobs` and `.../check-runs/ID/annotations`, trimmed)
# and made-up variants of them, with a stand-in for gh. And the install
# scripts' "no Ubuntu apt sources" error (scripts/ci_install_ffmpeg.sh,
# scripts/ci_install_playwright.sh), on the apt output of run 48464197344,
# with stand-ins for sudo, timeout, apt-get and apt-cache; the errors they
# print become the annotations of the rerun cases that need them.
#
# The stand-ins fail closed: they answer only the calls the scripts make
# (gh for a repository that does not exist, example/none), and exit
# non-zero on anything else. The real gh, sudo and apt-get are never reached:
# each stand-in comes first on PATH (checked before each case), and no
# token or gh configuration is passed in. A rerun is a line written to a
# file; a wait is a line too (sleep is a stand-in). On a GitHub Ubuntu runner
# the scripts' sources check also reads the runner's real `apt-cache
# policy` (read only).
#
#   bash scripts/ci_rerun_test.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
fixtures="$root/scripts/ci_rerun_fixtures"
workflow="$root/.github/workflows/ci-rerun.yml"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The step's script: the lines after `run: |`, while indented deeper.
python3 - "$workflow" > "$work/step.sh" <<'EOF'
import sys
lines = open(sys.argv[1]).read().split("\n")
starts = [i for i, l in enumerate(lines) if l.strip() == "run: |"]
assert len(starts) == 1, f"expected one `run: |` block, found {len(starts)}"
key = len(lines[starts[0]]) - len(lines[starts[0]].lstrip())
body = []
for l in lines[starts[0] + 1:]:
    if l.strip() and len(l) - len(l.lstrip()) <= key:
        break
    body.append(l)
pad = min(len(l) - len(l.lstrip()) for l in body if l.strip())
print("\n".join(l[pad:] for l in body).rstrip())
EOF
grep -q 'gh run rerun' "$work/step.sh" || { echo "no rerun in the extracted step" >&2; exit 1; }
install_steps=$(python3 - "$workflow" <<'EOF'
import re, sys
m = re.search(r"^\s*INSTALL_STEPS: '(.*)'$", open(sys.argv[1]).read(), re.M)
print(m.group(1))
EOF
)
# The job's `if`, outside the step: a failed run's first or second attempt.
python3 - "$workflow" <<'EOF'
import re, sys
text = open(sys.argv[1]).read()
m = re.search(r"^    if: >-\n((?:      .*\n)+)", text, re.M)
cond = " ".join(m.group(1).split()) if m else ""
want = ("github.event.workflow_run.conclusion == 'failure' && "
        "github.event.workflow_run.run_attempt <= 2")
if cond != want:
    sys.exit(f"ci-rerun.yml's `if` is {cond!r}, expected {want!r}")
EOF

fail=0
n=0

# must_resolve DIR PATH NAME...: stop unless each NAME resolves to DIR/NAME.
must_resolve() {
  local dir=$1 path=$2 name found
  shift 2
  for name in "$@"; do
    found=$(PATH="$path" command -v "$name" || true)
    if [ "$found" != "$dir/$name" ]; then
      echo "$name resolves to '$found', not the stand-in; stopping" >&2
      exit 1
    fi
  done
}

# --- The install scripts on a runner with no Ubuntu apt sources ---------

abin="$work/abin"
mkdir -p "$abin"
command -v node > /dev/null || { echo "node not found: the browser script's cases need it" >&2; exit 1; }
ln -s "$(command -v node)" "$abin/node"
cat > "$abin/sudo" <<'EOF'
#!/usr/bin/env bash
# Stand-in for sudo: runs the command as this user.
echo "sudo $*" >> "$CASE/calls.log"
exec "$@"
EOF
cat > "$abin/timeout" <<'EOF'
#!/usr/bin/env bash
# Stand-in for timeout: drops `-k N` and the limit, runs the command.
echo "timeout $*" >> "$CASE/calls.log"
[ "$1" = -k ] && shift 2
shift
exec "$@"
EOF
cat > "$abin/apt-get" <<'EOF'
#!/usr/bin/env bash
# Stand-in for apt-get: run 48464197344's update (it read only
# packages.microsoft.com; with UPDATE_FAILS set, an update that fails) and
# its install's answer (exit 100).
echo "apt-get $*" >> "$CASE/calls.log"
case "$*" in
  "-q -o Dpkg::Use-Pty=0 update")
    [ -z "$UPDATE_FAILS" ] || { echo "E: Some index files failed to download." >&2; exit 100; }
    cat "$FIXTURES/apt-update-48464197344.txt" ;;
  "-q -o Dpkg::Use-Pty=0 install -y --no-install-recommends --download-only "*)
    cat "$FIXTURES/apt-install-48464197344.txt" >&2; exit 100 ;;
  *)
    echo "stub: unexpected apt-get call: $*" >&2; exit 97 ;;
esac
EOF
cat > "$abin/apt-cache" <<'EOF'
#!/usr/bin/env bash
# Stand-in for apt-cache: `policy` prints $CASE/policy.txt, or fails when
# there is none.
echo "apt-cache $*" >> "$CASE/calls.log"
[ "$*" = policy ] || { echo "stub: unexpected apt-cache call: $*" >&2; exit 97; }
[ -f "$CASE/policy.txt" ] || { echo "stub: apt-cache cannot read the lists" >&2; exit 100; }
cat "$CASE/policy.txt"
EOF
# Playwright's cli.js: its dry run asks apt-get (the script's own stand-in)
# to simulate installing some of run 48464197344's missing font packages.
mkdir -p "$work/playwright"
cat > "$work/playwright/cli.js" <<'EOF'
const { execFileSync } = require("child_process");
const a = process.argv.slice(2);
if (a[0] === "install-deps" && a[1] === "--dry-run") {
  execFileSync("apt-get", ["install", "-s", "--no-install-recommends",
    "fonts-unifont", "xfonts-cyrillic", "fonts-freefont-ttf"], { stdio: "inherit" });
} else {
  console.error("stub: unexpected playwright call: " + a.join(" "));
  process.exit(97);
}
EOF
chmod +x "$abin/sudo" "$abin/timeout" "$abin/apt-get" "$abin/apt-cache"

# apt-cache policy, made up in apt's format: run 48464197344's lists
# (packages.microsoft.com only), and the same with the Ubuntu archive.
microsoft_only=' 100 /var/lib/dpkg/status
     release a=now
 500 https://packages.microsoft.com/ubuntu/26.04/prod resolute/main amd64 Packages
     release o=microsoft-ubuntu-resolute-prod resolute,a=resolute,n=resolute,l=microsoft-ubuntu-resolute-prod resolute,c=main,b=amd64
     origin packages.microsoft.com'
with_ubuntu="$microsoft_only
 500 http://azure.archive.ubuntu.com/ubuntu resolute/main amd64 Packages
     release v=26.04,o=Ubuntu,a=resolute,n=resolute,l=Ubuntu,c=main,b=amd64
     origin azure.archive.ubuntu.com"

# install_case NAME SCRIPT ERROR_PREFIX DOWNLOADS POLICY|- [ARGS...]: run an
# install script, which must fail with an error line that starts with the
# prefix after trying the download that many times (- for POLICY: apt-cache
# fails; from the environment, UPDATE_FAILS: apt-get update fails, DISTRO:
# the runner's os-release ID, ubuntu when unset). Its error
# line, without `::error::`, is left in $work/<script>.error.
printf 'NAME="Ubuntu"\nID=ubuntu\n' > "$work/os-release-ubuntu"
printf 'NAME="Debian GNU/Linux"\nID=debian\n' > "$work/os-release-debian"
install_case() {
  local name=$1 script=$2 want=$3 downloads=$4 policy=$5
  shift 5
  n=$((n + 1))
  local case_dir="$work/case$n"
  mkdir -p "$case_dir"
  [ "$policy" = - ] || printf '%s\n' "$policy" > "$case_dir/policy.txt"
  local path="$abin:/usr/bin:/bin"
  must_resolve "$abin" "$path" sudo timeout apt-get apt-cache node
  local status=0
  env -i PATH="$path" HOME="$work" CASE="$case_dir" FIXTURES="$fixtures" \
    PLAYWRIGHT_DIR="$work/playwright" UPDATE_FAILS="${UPDATE_FAILS:-}" \
    OS_RELEASE="$work/os-release-${DISTRO:-ubuntu}" \
    bash "$root/scripts/$script" "$@" > "$case_dir/out.log" 2>&1 || status=$?
  local error got
  error=$(grep '^::error::' "$case_dir/out.log" | tail -1 || true)
  got=$(grep -c '^apt-get .*--download-only' "$case_dir/calls.log" || true)
  if [ "$status" = 0 ] || [ "${error#"::error::$want"}" = "$error" ] || [ "$got" != "$downloads" ]; then
    echo "FAIL $name: expected an error starting '$want' after $downloads download(s);"
    echo "     got exit $status, $got download(s), error '${error:-none}'"
    sed 's/^/    /' "$case_dir/out.log"
    fail=1
  else
    echo "ok   $name: '${error:9:30}...' after $got download(s)"
  fi
  printf '%s\n' "${error#::error::}" > "$work/${script%.sh}.error"
}

install_case "ffmpeg, no Ubuntu sources (48464197344's apt)" ci_install_ffmpeg.sh \
  "no Ubuntu apt sources:" 1 "$microsoft_only"
cp "$work/ci_install_ffmpeg.error" "$work/ffmpeg-no-sources.error"
install_case "ffmpeg, Ubuntu sources, a fast failure: retried" ci_install_ffmpeg.sh \
  "apt could not fetch ffmpeg after two attempts" 2 "$with_ubuntu"
install_case "ffmpeg, apt-cache cannot say: retried" ci_install_ffmpeg.sh \
  "apt could not fetch ffmpeg after two attempts" 2 -
DISTRO=debian install_case "ffmpeg in Debian (release.yml), no o=Ubuntu: retried" ci_install_ffmpeg.sh \
  "apt could not fetch ffmpeg after two attempts" 2 "$microsoft_only"
UPDATE_FAILS=1 install_case "ffmpeg, apt-get update failed: retried, sources not asked" ci_install_ffmpeg.sh \
  "apt could not fetch ffmpeg after two attempts" 0 "$microsoft_only"
install_case "browsers, no Ubuntu sources (48464197344's apt)" ci_install_playwright.sh \
  "no Ubuntu apt sources:" 1 "$microsoft_only" chromium
cp "$work/ci_install_playwright.error" "$work/browsers-no-sources.error"
install_case "browsers, Ubuntu sources, a fast failure: retried" ci_install_playwright.sh \
  "apt could not fetch the browsers' system packages after two attempts" 2 "$with_ubuntu" chromium
UPDATE_FAILS=1 install_case "browsers, apt-get update failed: retried, sources not asked" ci_install_playwright.sh \
  "apt could not fetch the browsers' system packages after two attempts" 0 "$microsoft_only" chromium

# On a GitHub Ubuntu runner (CI job `test`, after its ffmpeg step ran
# `apt-get update`), each script's own check against the real `apt-cache
# policy`, read only: it must find the Ubuntu archive.
if [ "${GITHUB_ACTIONS:-}" = true ] && grep -qx 'ID=ubuntu' /etc/os-release 2>/dev/null \
    && [ -x /usr/bin/apt-cache ]; then
  for script in ci_install_ffmpeg.sh ci_install_playwright.sh; do
    n=$((n + 1))
    check=$(sed -n '/^no_ubuntu_sources() {$/,/^}$/p' "$root/scripts/$script")
    if [ -n "$check" ] && ! bash -c "$check"$'\n''no_ubuntu_sources'; then
      echo "ok   $script's check on this runner's real apt-cache policy: an Ubuntu archive"
    else
      echo "FAIL $script's check on this runner's real apt-cache policy: no Ubuntu archive found"
      /usr/bin/apt-cache policy | sed 's/^/    /'
      fail=1
    fi
  done
else
  echo "--   the checks on a real apt-cache policy: not on a GitHub Ubuntu runner"
fi

# --- ci-rerun.yml's step ------------------------------------------------

bin="$work/bin"
mkdir -p "$bin" "$work/ghconfig"
ln -s "$(command -v jq)" "$bin/jq"
cat > "$bin/gh" <<'EOF'
#!/usr/bin/env bash
# Stand-in for gh: the calls ci-rerun.yml makes, for example/none only.
# The jobs: jobs.json, or from the second read on then-jobs.json if the
# case has one.
echo "gh $*" >> "$CASE/calls.log"
case "$*" in
  "api repos/example/none/actions/runs/1/attempts/$ATTEMPT/jobs?per_page=100")
    echo read >> "$CASE/reads.log"
    if [ "$(wc -l < "$CASE/reads.log")" -gt 1 ] && [ -f "$CASE/then-jobs.json" ]; then
      cat "$CASE/then-jobs.json"
    else
      cat "$CASE/jobs.json"
    fi ;;
  "api repos/example/none/check-runs/"*"/annotations?per_page=100")
    id=${2#repos/example/none/check-runs/}; id=${id%%/*}
    [ -f "$CASE/ann-$id.json" ] || { echo "stub: no annotations for $id" >&2; exit 1; }
    cat "$CASE/ann-$id.json" ;;
  "run list -R example/none --workflow ci.yml --branch feature/x --event pull_request --limit 1 --json headSha --jq .[0].headSha")
    echo "$NEWEST_SHA" ;;
  "api repos/example/none/actions/runs/1 --jq \"\\(.run_attempt) \\(.status) \\(.conclusion)\"")
    echo "$RUN_NOW" ;;
  "run rerun 1 --failed -R example/none")
    echo rerun >> "$CASE/rerun.log" ;;
  *)
    echo "stub: unexpected gh call: $*" >&2; exit 97 ;;
esac
EOF
cat > "$bin/sleep" <<'EOF'
#!/usr/bin/env bash
# Stand-in for sleep: a line, no wait.
echo "sleep $*" >> "$CASE/sleep.log"
EOF
chmod +x "$bin/gh" "$bin/sleep"

# run_case NAME EXPECT(rerun|none) JOBS_JSON [ANNOTATION_FILES...]; from the
# environment of the call: ATTEMPT (1 when unset), EVENT, NEWEST_SHA,
# RUN_NOW (the attempt, completed, failure), THEN_JOBS (the jobs from the
# second read on), READS (the number of jobs reads expected, when set).
run_case() {
  local name=$1 expect=$2 jobs=$3
  shift 3
  n=$((n + 1))
  local case_dir="$work/case$n"
  mkdir -p "$case_dir/cwd"
  cp "$jobs" "$case_dir/jobs.json"
  [ -z "${THEN_JOBS:-}" ] || cp "$THEN_JOBS" "$case_dir/then-jobs.json"
  local a
  for a in "$@"; do cp "$a" "$case_dir/$(basename "$a")"; done
  local path="$bin:/usr/bin:/bin"
  must_resolve "$bin" "$path" gh sleep
  local attempt=${ATTEMPT-1}
  local status=0
  (
    cd "$case_dir/cwd"
    env -i PATH="$path" HOME="$work" GH_CONFIG_DIR="$work/ghconfig" \
      GH_HOST=invalid.example CASE="$case_dir" \
      REPO=example/none RUN_ID=1 ATTEMPT="$attempt" EVENT="${EVENT:-push}" \
      BRANCH=feature/x HEAD_SHA=aaaa NEWEST_SHA="${NEWEST_SHA:-aaaa}" \
      RUN_NOW="${RUN_NOW:-$attempt completed failure}" \
      INSTALL_STEPS="$install_steps" \
      bash "$work/step.sh"
  ) > "$case_dir/out.log" 2>&1 || status=$?
  local reruns=0 reads=0 sleeps=0 got
  [ -f "$case_dir/rerun.log" ] && reruns=$(wc -l < "$case_dir/rerun.log" | tr -d ' ')
  [ -f "$case_dir/reads.log" ] && reads=$(wc -l < "$case_dir/reads.log" | tr -d ' ')
  # A wait of 10 s between reads, none after the last.
  [ -f "$case_dir/sleep.log" ] && sleeps=$(grep -cx 'sleep 10' "$case_dir/sleep.log" || true)
  local want_sleeps=$((reads > 0 ? reads - 1 : 0)) all_sleeps=0
  [ -f "$case_dir/sleep.log" ] && all_sleeps=$(wc -l < "$case_dir/sleep.log" | tr -d ' ')
  case $reruns in 0) got=none ;; 1) got=rerun ;; *) got="$reruns reruns" ;; esac
  if [ "$status" != 0 ] || [ "$got" != "$expect" ] || { [ -n "${READS:-}" ] && [ "$reads" != "$READS" ]; } \
      || [ "$sleeps" != "$want_sleeps" ] || [ "$all_sleeps" != "$want_sleeps" ]; then
    echo "FAIL $name: expected $expect${READS:+ after $READS read(s)}, got $got after $reads read(s)," \
      "$all_sleeps wait(s) ($sleeps of 10 s) (exit $status)"
    sed 's/^/    /' "$case_dir/out.log"
    fail=1
  else
    echo "ok   $name: $got"
  fi
}

# annotation FILE MESSAGE: a check run's annotations, one failure.
annotation() {
  jq -n --arg m "$2" '[{annotation_level: "failure", message: $m}]' > "$1"
}
# check_run JOBS_JSON JOB: the job's check run id.
check_run() {
  jq -r --arg n "$2" '.jobs[] | select(.name == $n) | .check_run_url | split("/") | last' "$1"
}

hang=$fixtures/jobs-48579311632.json         # ffi-macos starved, wasm-smoke ran to the job's limit installing
fast=$fixtures/jobs-48518305039.json         # ffi-macos starved, wasm-smoke's install failed in 2 s (no Ubuntu sources)
starved=$fixtures/jobs-48535909778.json      # ffi-macos starved, nothing else
late=$fixtures/jobs-48599034463.json         # ffi-macos starved (read as null 9 s after the run completed)
nosrc=$fixtures/jobs-48464197344.json        # wasm-smoke's install failed in 2 s (no Ubuntu sources), before the scripts
hang_ann=$fixtures/ann-149268405551.json
# wasm-smoke of PR #549's run with a 1 s download limit, by the script's own
# "install timed out:" error (only it and `changes` kept from that run).
marker=$fixtures/jobs-48592460258-wasm-smoke.json
marker_ann=$fixtures/ann-149315951982.json
fast_ann=$fixtures/ann-149054141048.json
nosrc_ann=$fixtures/ann-148872088143.json

# Made-up variants.
jq '(.jobs[] | select(.name == "test")) |= (.conclusion = "failure"
    | .steps = [.steps[] | if .name == "Test" then .conclusion = "failure" else . end])' \
  "$hang" > "$work/hang-and-test.json"
jq '(.jobs[] | select(.name == "wasm-smoke")) |= (.steps = [.steps[]
    | if .name == "Page checks and playground in headless Chromium" then .conclusion = "failure" else . end])' \
  "$hang" > "$work/hang-and-page.json"
jq '(.jobs[] | select(.name == "ffi-macos")) |= (.conclusion = "success" | .runner_name = "GitHub Actions 1")' \
  "$fast" > "$work/install-only.json"
jq '(.jobs[] | select(.name == "test")) |= (.conclusion = "failure"
    | .steps = [.steps[] | if .name == "ffmpeg" then .conclusion = "failure" else . end])
    | (.jobs[] | select(.name == "ffi-macos")) |= (.conclusion = "success" | .runner_name = "GitHub Actions 1")
    | (.jobs[] | select(.name == "wasm-smoke")) |= (.conclusion = "success")' \
  "$hang" > "$work/ffmpeg.json"
test_id=$(check_run "$hang" test)
mkdir -p "$work/ffmpeg-ann" "$work/ffmpeg-nosrc-ann"
annotation "$work/ffmpeg-ann/ann-$test_id.json" \
  "install timed out: apt could not fetch ffmpeg in two attempts, the last out of time"
annotation "$work/ffmpeg-nosrc-ann/ann-$test_id.json" "$(cat "$work/ffmpeg-no-sources.error")"
jq '(.jobs[] | select(.name == "test-macos")) |= (.conclusion = "failure"
    | .steps = [.steps[] | if .name == "ffmpeg" then .conclusion = "failure" else . end])
    | (.jobs[] | select(.name == "ffi-macos")) |= (.conclusion = "success" | .runner_name = "GitHub Actions 1")
    | (.jobs[] | select(.name == "wasm-smoke")) |= (.conclusion = "success")' \
  "$hang" > "$work/brew.json"
macos_id=$(check_run "$hang" test-macos)
mkdir -p "$work/brew-ann"
annotation "$work/brew-ann/ann-$macos_id.json" "The job has exceeded the maximum execution time of 45m0s"
# The no-sources runs as the scripts now fail them: the step's current
# name, and the browser script's error (from the case above) as the
# annotation.
jq '(.jobs[] | select(.name == "wasm-smoke")) |= (.steps = [.steps[]
    | if .name == "Chromium and its system libraries" then .name = "Browsers and their system libraries" else . end])' \
  "$nosrc" > "$work/nosrc-now.json"
nosrc_id=$(check_run "$nosrc" wasm-smoke)
fast_id=$(check_run "$fast" wasm-smoke)
mkdir -p "$work/nosrc-ann" "$work/fast-nosrc-ann"
annotation "$work/nosrc-ann/ann-$nosrc_id.json" "$(cat "$work/browsers-no-sources.error")"
annotation "$work/fast-nosrc-ann/ann-$fast_id.json" "$(cat "$work/browsers-no-sources.error")"
# 48599034463 as the first read after it completed saw it (made up from the
# ci-rerun log, "other failures: ffi-macos (null)"): ffi-macos with no
# conclusion yet.
jq '(.jobs[] | select(.name == "ffi-macos")) |= (.status = "in_progress" | .conclusion = null)' \
  "$late" > "$work/late-null.json"

run_case "starved only (48535909778)" rerun "$starved"
run_case "starved, and an install at the job's limit (48579311632)" rerun "$hang" "$hang_ann"
run_case "starved, and an install that failed fast, as recorded (48518305039)" none "$fast" "$fast_ann"
run_case "install out of time, by the script's error (48592460258)" rerun "$marker" "$marker_ann"
run_case "install failed fast, nothing else" none "$work/install-only.json" "$fast_ann"
run_case "ffmpeg out of time in test" rerun "$work/ffmpeg.json" "$work/ffmpeg-ann/ann-$test_id.json"
run_case "an ffmpeg step not named (test-macos's Homebrew)" none "$work/brew.json" "$work/brew-ann/ann-$macos_id.json"
run_case "install out of time, and a real failure in another job" none "$work/hang-and-test.json" "$hang_ann"
run_case "install out of time, and another step of its job failed" none "$work/hang-and-page.json" "$hang_ann"
run_case "install annotations unreadable" none "$hang"
EVENT=pull_request NEWEST_SHA=bbbb run_case "a newer push replaced the run" none "$hang" "$hang_ann"
EVENT=pull_request run_case "pull request, still the newest" rerun "$hang" "$hang_ann"
RUN_NOW="2 in_progress null" run_case "the run was rerun since" none "$hang" "$hang_ann"

# No Ubuntu apt sources (#551).
run_case "no Ubuntu sources, as recorded before the scripts (48464197344)" none "$nosrc" "$nosrc_ann"
run_case "no Ubuntu sources, by the browser script's error" rerun "$work/nosrc-now.json" \
  "$work/nosrc-ann/ann-$nosrc_id.json"
run_case "starved, and no Ubuntu sources by the script's error (48518305039)" rerun "$fast" \
  "$work/fast-nosrc-ann/ann-$fast_id.json"
run_case "no Ubuntu sources in test's ffmpeg, by its script's error" rerun "$work/ffmpeg.json" \
  "$work/ffmpeg-nosrc-ann/ann-$test_id.json"

# Conclusions that arrive late (#551).
THEN_JOBS=$late READS=2 run_case "a conclusion null at first, then filled (48599034463)" rerun "$work/late-null.json"
READS=12 run_case "a conclusion that never arrives" none "$work/late-null.json"
READS=1 run_case "every conclusion there at once: one read" rerun "$late"

# A second attempt reruns for starved jobs only; a third reruns nothing (#551).
ATTEMPT=2 run_case "second attempt, starved again" rerun "$starved"
ATTEMPT=2 run_case "second attempt, an install out of time" none "$work/ffmpeg.json" "$work/ffmpeg-ann/ann-$test_id.json"
ATTEMPT=2 run_case "second attempt, starved and no Ubuntu sources" none "$fast" "$work/fast-nosrc-ann/ann-$fast_id.json"
ATTEMPT=2 RUN_NOW="3 queued null" run_case "second attempt, rerun since" none "$starved"
ATTEMPT=3 READS=0 run_case "third attempt" none "$starved"
ATTEMPT='' READS=0 run_case "no attempt number" none "$starved"

if [ "$fail" != 0 ]; then
  echo "ci-rerun rules: some cases failed"
  exit 1
fi
echo "ci-rerun rules: all $n cases passed"
