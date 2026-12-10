#!/usr/bin/env bash
# The rules of .github/workflows/ci-rerun.yml (#237, #547), on recorded
# runs: its one `run: |` script, cut out of the workflow and run against
# the first attempts of real CI runs (scripts/ci_rerun_fixtures/, from
# `gh api .../runs/ID/attempts/1/jobs` and `.../check-runs/ID/annotations`,
# trimmed) and made-up variants of them, with a stand-in for gh.
#
# The stand-in fails closed: it answers only the calls the script makes,
# for a repository that does not exist (example/none), and exits non-zero
# on anything else. The real gh is never reached: the stand-in comes first
# on PATH (checked before each case), and no token or gh configuration is
# passed in. A rerun is a line written to a file.
#
#   bash scripts/ci_rerun_test.sh
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
fixtures="$root/scripts/ci_rerun_fixtures"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# The step's script: the lines after `run: |`, while indented deeper.
python3 - "$root/.github/workflows/ci-rerun.yml" > "$work/step.sh" <<'EOF'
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
install_steps=$(python3 - "$root/.github/workflows/ci-rerun.yml" <<'EOF'
import re, sys
m = re.search(r"^\s*INSTALL_STEPS: '(.*)'$", open(sys.argv[1]).read(), re.M)
print(m.group(1))
EOF
)

mkdir -p "$work/bin" "$work/ghconfig"
ln -s "$(command -v jq)" "$work/bin/jq"
cat > "$work/bin/gh" <<'EOF'
#!/usr/bin/env bash
# Stand-in for gh: the calls ci-rerun.yml makes, for example/none only.
echo "gh $*" >> "$CASE/calls.log"
case "$*" in
  "api repos/example/none/actions/runs/1/attempts/1/jobs?per_page=100")
    cat "$CASE/jobs.json" ;;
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
chmod +x "$work/bin/gh"

fail=0
n=0
# case NAME EXPECT(rerun|none) JOBS_JSON [ANNOTATION_FILES...]; EVENT,
# NEWEST_SHA and RUN_NOW from the environment of the call.
run_case() {
  local name=$1 expect=$2 jobs=$3
  shift 3
  n=$((n + 1))
  local case_dir="$work/case$n"
  mkdir -p "$case_dir/cwd"
  cp "$jobs" "$case_dir/jobs.json"
  local a
  for a in "$@"; do cp "$a" "$case_dir/$(basename "$a")"; done
  local found
  found=$(PATH="$work/bin:/usr/bin:/bin" command -v gh)
  if [ "$found" != "$work/bin/gh" ]; then
    echo "gh resolves to $found, not the stand-in; stopping" >&2
    exit 1
  fi
  local status=0
  (
    cd "$case_dir/cwd"
    env -i PATH="$work/bin:/usr/bin:/bin" HOME="$work" GH_CONFIG_DIR="$work/ghconfig" \
      GH_HOST=invalid.example CASE="$case_dir" \
      REPO=example/none RUN_ID=1 EVENT="${EVENT:-push}" BRANCH=feature/x HEAD_SHA=aaaa \
      NEWEST_SHA="${NEWEST_SHA:-aaaa}" RUN_NOW="${RUN_NOW:-1 completed failure}" \
      INSTALL_STEPS="$install_steps" \
      bash "$work/step.sh"
  ) > "$case_dir/out.log" 2>&1 || status=$?
  local got=none
  [ -f "$case_dir/rerun.log" ] && got=rerun
  if [ "$status" != 0 ] || [ "$got" != "$expect" ]; then
    echo "FAIL $name: expected $expect, got $got (exit $status)"
    sed 's/^/    /' "$case_dir/out.log"
    fail=1
  else
    echo "ok   $name: $got"
  fi
}

hang=$fixtures/jobs-48579311632.json         # ffi-macos starved, wasm-smoke ran to the job's limit installing
fast=$fixtures/jobs-48518305039.json         # ffi-macos starved, wasm-smoke's install failed in 2 s
starved=$fixtures/jobs-48535909778.json      # ffi-macos starved, nothing else
hang_ann=$fixtures/ann-149268405551.json
fast_ann=$fixtures/ann-149054141048.json

# Made-up variants.
jq '(.jobs[] | select(.name == "test")) |= (.conclusion = "failure"
    | .steps = [.steps[] | if .name == "Test" then .conclusion = "failure" else . end])' \
  "$hang" > "$work/hang-and-test.json"
jq '(.jobs[] | select(.name == "wasm-smoke")) |= (.steps = [.steps[]
    | if .name == "Page checks and playground in headless Chromium" then .conclusion = "failure" else . end])' \
  "$hang" > "$work/hang-and-page.json"
jq '(.jobs[] | select(.name == "ffi-macos")) |= (.conclusion = "success" | .runner_name = "GitHub Actions 1")' \
  "$fast" > "$work/install-only.json"
mkdir -p "$work/marker"
jq '[.[] | if .message == "Process completed with exit code 1." then .message = "install timed out: apt could not fetch the browsers'"'"' system packages in two attempts, the last out of time" else . end]' \
  "$fast_ann" > "$work/marker/ann-149054141048.json"
jq '(.jobs[] | select(.name == "test")) |= (.conclusion = "failure"
    | .steps = [.steps[] | if .name == "ffmpeg" then .conclusion = "failure" else . end])
    | (.jobs[] | select(.name == "ffi-macos")) |= (.conclusion = "success" | .runner_name = "GitHub Actions 1")
    | (.jobs[] | select(.name == "wasm-smoke")) |= (.conclusion = "success")' \
  "$hang" > "$work/ffmpeg.json"
test_id=$(jq -r '.jobs[] | select(.name == "test") | .check_run_url | split("/") | last' "$hang")
mkdir -p "$work/ffmpeg-ann"
printf '[{"annotation_level":"failure","message":"install timed out: apt could not fetch ffmpeg in two attempts, the last out of time"}]\n' \
  > "$work/ffmpeg-ann/ann-$test_id.json"

run_case "starved only (48535909778)" rerun "$starved"
run_case "starved, and an install at the job's limit (48579311632)" rerun "$hang" "$hang_ann"
run_case "starved, and an install that failed fast (48518305039)" none "$fast" "$fast_ann"
run_case "install out of time, by the script's error" rerun "$work/install-only.json" "$work/marker/ann-149054141048.json"
run_case "install failed fast, nothing else" none "$work/install-only.json" "$fast_ann"
run_case "ffmpeg out of time in test" rerun "$work/ffmpeg.json" "$work/ffmpeg-ann/ann-$test_id.json"
jq '(.jobs[] | select(.name == "test-macos")) |= (.conclusion = "failure"
    | .steps = [.steps[] | if .name == "ffmpeg" then .conclusion = "failure" else . end])
    | (.jobs[] | select(.name == "ffi-macos")) |= (.conclusion = "success" | .runner_name = "GitHub Actions 1")
    | (.jobs[] | select(.name == "wasm-smoke")) |= (.conclusion = "success")' \
  "$hang" > "$work/brew.json"
macos_id=$(jq -r '.jobs[] | select(.name == "test-macos") | .check_run_url | split("/") | last' "$hang")
mkdir -p "$work/brew-ann"
printf '[{"annotation_level":"failure","message":"The job has exceeded the maximum execution time of 45m0s"}]\n' \
  > "$work/brew-ann/ann-$macos_id.json"
run_case "an ffmpeg step not named (test-macos's Homebrew)" none "$work/brew.json" "$work/brew-ann/ann-$macos_id.json"
run_case "install out of time, and a real failure in another job" none "$work/hang-and-test.json" "$hang_ann"
run_case "install out of time, and another step of its job failed" none "$work/hang-and-page.json" "$hang_ann"
run_case "install annotations unreadable" none "$hang"
EVENT=pull_request NEWEST_SHA=bbbb run_case "a newer push replaced the run" none "$hang" "$hang_ann"
EVENT=pull_request run_case "pull request, still the newest" rerun "$hang" "$hang_ann"
RUN_NOW="2 in_progress null" run_case "the run was rerun since" none "$hang" "$hang_ann"

if [ "$fail" != 0 ]; then
  echo "ci-rerun rules: some cases failed"
  exit 1
fi
echo "ci-rerun rules: all $n cases passed"
