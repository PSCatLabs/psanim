#!/usr/bin/env bash
# The rules of .github/workflows/ci-rerun.yml (#237, #547, #551), on
# recorded runs: its one `run: |` script, cut out of the workflow and run
# against real CI runs (scripts/ci_rerun_fixtures/, from `gh api
# .../runs/ID/attempts/N/jobs` and `.../check-runs/ID/annotations`, trimmed)
# and made-up variants of them, with a stand-in for gh. And the install
# scripts' handling of a runner with no Ubuntu apt sources
# (scripts/ci_install_ffmpeg.sh, scripts/ci_install_playwright.sh: the
# sources mended, #567, else the "no Ubuntu apt sources" error, #551), on
# the apt output of run 48464197344, with stand-ins for sudo, timeout, sleep,
# tee, dpkg, apt-get, apt-cache and ffmpeg; the errors they print become
# the annotations of the rerun cases that need them. The browser script's
# "package mirror refused" error (#685) is tested on the apt output of run
# 49171994568, and on variants of it written here.
#
# The stand-ins fail closed: they answer only the calls the scripts make
# (gh for a repository that does not exist, example/none), and exit
# non-zero on anything else. The real gh, sudo and apt-get are never reached:
# each stand-in comes first on PATH (checked before each case), and no
# token or gh configuration is passed in; the install scripts' /etc/apt is
# a folder of the case's (APT_ETC), and tee writes nowhere else. A rerun is a line written to a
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
# The stand-ins' runner is mended when the script added the Ubuntu archive
# (unless FALLBACK_BROKEN: the archive it added reads nothing either) or,
# with LATE_SOURCES, once the script has waited (sources written late).
cat > "$abin/mended" <<'EOF'
#!/usr/bin/env bash
# Exit 0 when the case's runner reads the Ubuntu archive now.
{ [ -f "$APT_ETC/sources.list.d/psanim-ubuntu-archive.sources" ] && [ -z "$FALLBACK_BROKEN" ]; } ||
  { [ -n "$LATE_SOURCES" ] && [ -f "$CASE/slept" ]; }
EOF
cat > "$abin/apt-get" <<'EOF'
#!/usr/bin/env bash
# Stand-in for apt-get: run 48464197344's update (it read only
# packages.microsoft.com; with UPDATE_FAILS set, an update that fails) and
# its install's answer (exit 100), or with UPDATE_SAYS or DOWNLOAD_SAYS an
# update or a download that prints that file and fails; on a mended runner, an update that reads
# the Ubuntu archive, a download and an install that work (with
# MENDED_UPDATE_FAILS or MENDED_DOWNLOAD_FAILS, an update or a download
# that fails there too).
echo "apt-get $*" >> "$CASE/calls.log"
case "$*" in
  "-q -o Dpkg::Use-Pty=0 update")
    [ -z "$UPDATE_SAYS" ] || { cat "$UPDATE_SAYS" >&2; exit 100; }
    [ -z "$UPDATE_FAILS" ] || { echo "E: Some index files failed to download." >&2; exit 100; }
    if mended && [ -n "$MENDED_UPDATE_FAILS" ]; then
      echo "E: The repository is not signed." >&2; exit 100
    fi
    cat "$FIXTURES/apt-update-48464197344.txt"
    ! mended || echo "Hit:9 http://archive.ubuntu.com/ubuntu resolute InRelease" ;;
  "-q -o Dpkg::Use-Pty=0 install -y --no-install-recommends --download-only "*)
    [ -z "$DOWNLOAD_SAYS" ] || { cat "$DOWNLOAD_SAYS" >&2; exit 100; }
    mended && [ -z "$MENDED_DOWNLOAD_FAILS" ] && exit 0
    cat "$FIXTURES/apt-install-48464197344.txt" >&2; exit 100 ;;
  "-q -o Dpkg::Use-Pty=0 install -y --no-install-recommends "*)
    mended || { echo "stub: install before a download that worked" >&2; exit 97; } ;;
  *)
    echo "stub: unexpected apt-get call: $*" >&2; exit 97 ;;
esac
EOF
cat > "$abin/apt-cache" <<'EOF'
#!/usr/bin/env bash
# Stand-in for apt-cache: `policy` prints $CASE/policy.txt (and the Ubuntu
# archive on a mended runner), or fails when there is none.
echo "apt-cache $*" >> "$CASE/calls.log"
[ "$*" = policy ] || { echo "stub: unexpected apt-cache call: $*" >&2; exit 97; }
[ -f "$CASE/policy.txt" ] || { echo "stub: apt-cache cannot read the lists" >&2; exit 100; }
cat "$CASE/policy.txt"
! mended || cat "$CASE/ubuntu-policy.txt"
EOF
cat > "$abin/sleep" <<'EOF'
#!/usr/bin/env bash
# Stand-in for sleep: a line, and no wait.
echo "sleep $*" >> "$CASE/calls.log"
touch "$CASE/slept"
EOF
cat > "$abin/tee" <<'EOF'
#!/usr/bin/env bash
# Stand-in for tee: writes one file, only inside the case's folder, or adds
# to the browser script's own log of what apt printed.
echo "tee $*" >> "$CASE/calls.log"
if [ "$#" = 2 ] && [ "$1" = -a ] && [ "${2##*/}" = apt.log ]; then exec /usr/bin/tee -a "$2"; fi
[ "$#" = 1 ] && [ "${1#"$CASE"/}" != "$1" ] || { echo "stub: tee outside the case: $*" >&2; exit 97; }
cat > "$1"
EOF
cat > "$abin/dpkg" <<'EOF'
#!/usr/bin/env bash
# Stand-in for dpkg: the architecture of the runners, amd64.
[ "$*" = --print-architecture ] || { echo "stub: unexpected dpkg call: $*" >&2; exit 97; }
echo amd64
EOF
cat > "$abin/ffmpeg" <<'EOF'
#!/usr/bin/env bash
# Stand-in for ffmpeg: `-version` only.
[ "$*" = -version ] || { echo "stub: unexpected ffmpeg call: $*" >&2; exit 97; }
echo "ffmpeg version stub"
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
} else if (a[0] === "install" && a.length > 1 && a.slice(1).every((b) => /^[a-z]+$/.test(b))) {
  console.log("browsers: stub install of " + a.slice(1).join(" "));
} else {
  console.error("stub: unexpected playwright call: " + a.join(" "));
  process.exit(97);
}
EOF
chmod +x "$abin/sudo" "$abin/timeout" "$abin/mended" "$abin/apt-get" "$abin/apt-cache" \
  "$abin/sleep" "$abin/tee" "$abin/dpkg" "$abin/ffmpeg"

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
ubuntu_policy=' 500 http://archive.ubuntu.com/ubuntu resolute/universe amd64 Packages
     release v=26.04,o=Ubuntu,a=resolute,n=resolute,l=Ubuntu,c=universe,b=amd64
     origin archive.ubuntu.com'

# install_case NAME SCRIPT ERROR_PREFIX|ok DOWNLOADS POLICY|- STEPS [ARGS...]:
# run an install script, which must fail with an error line that starts
# with the prefix (ok: must install, with no error) after trying the
# download that many times (- for POLICY: apt-cache fails). STEPS is the
# order of its apt-get updates, downloads and installs and its waits, as
# `update download sleep ...`. From the environment, UPDATE_FAILS: apt-get
# update fails; UPDATE_SAYS, DOWNLOAD_SAYS: a file apt-get prints as its
# update or its download fails; DISTRO: the runner's os-release, ubuntu when unset;
# LATE_SOURCES, FALLBACK_BROKEN, MENDED_UPDATE_FAILS, MENDED_DOWNLOAD_FAILS:
# the mended runner above. The case's /etc/apt is $case_dir/etc/apt, with
# made-up files of the names run 48641583661's shard 1 listed.
# Its error line, without `::error::`, is left in $work/<script>.error.
printf 'NAME="Ubuntu"\nID=ubuntu\nVERSION_CODENAME=resolute\n' > "$work/os-release-ubuntu"
printf 'NAME="Ubuntu"\nID=ubuntu\n' > "$work/os-release-ubuntu-no-codename"
printf 'NAME="Debian GNU/Linux"\nID=debian\nVERSION_CODENAME=trixie\n' > "$work/os-release-debian"
install_case() {
  local name=$1 script=$2 want=$3 downloads=$4 policy=$5 steps=$6
  shift 6
  n=$((n + 1))
  local case_dir="$work/case$n"
  mkdir -p "$case_dir/etc/apt/sources.list.d"
  printf 'deb [arch=amd64,arm64,armhf] https://packages.microsoft.com/ubuntu/26.04/prod resolute main\n' \
    > "$case_dir/etc/apt/sources.list.d/microsoft-prod.list"
  printf 'Types: deb\nURIs: mirror+file:/etc/apt/apt-mirrors.txt\nSuites: resolute\n' \
    > "$case_dir/etc/apt/sources.list.d/ubuntu.sources"
  : > "$case_dir/calls.log"
  [ "$policy" = - ] || printf '%s\n' "$policy" > "$case_dir/policy.txt"
  printf '%s\n' "$ubuntu_policy" > "$case_dir/ubuntu-policy.txt"
  local path="$abin:/usr/bin:/bin"
  must_resolve "$abin" "$path" sudo timeout mended apt-get apt-cache sleep tee dpkg ffmpeg node
  local status=0
  env -i PATH="$path" HOME="$work" CASE="$case_dir" FIXTURES="$fixtures" \
    PLAYWRIGHT_DIR="$work/playwright" UPDATE_FAILS="${UPDATE_FAILS:-}" \
    UPDATE_SAYS="${UPDATE_SAYS:-}" DOWNLOAD_SAYS="${DOWNLOAD_SAYS:-}" \
    LATE_SOURCES="${LATE_SOURCES:-}" FALLBACK_BROKEN="${FALLBACK_BROKEN:-}" \
    MENDED_UPDATE_FAILS="${MENDED_UPDATE_FAILS:-}" MENDED_DOWNLOAD_FAILS="${MENDED_DOWNLOAD_FAILS:-}" \
    OS_RELEASE="$work/os-release-${DISTRO:-ubuntu}" APT_ETC="$case_dir/etc/apt" \
    bash "$root/scripts/$script" "$@" > "$case_dir/out.log" 2>&1 || status=$?
  local error got order
  error=$(grep '^::error::' "$case_dir/out.log" | tail -1 || true)
  got=$(grep -c '^apt-get .*--download-only' "$case_dir/calls.log" || true)
  order=$(sed -n -e 's/^apt-get .* update$/update/p' -e 's/^apt-get .*--download-only.*/download/p' \
    -e 's/^apt-get .* install -y.*/install/p' -e 's/^sleep .*/sleep/p' "$case_dir/calls.log" | paste -sd ' ' -)
  local wrong=
  if [ "$want" = ok ]; then
    [ "$status" = 0 ] && [ -z "$error" ] || wrong=1
  else
    [ "$status" != 0 ] && [ "${error#"::error::$want"}" != "$error" ] || wrong=1
  fi
  if [ -n "$wrong" ] || [ "$got" != "$downloads" ] || [ "$order" != "$steps" ]; then
    echo "FAIL $name: expected '$want' after $downloads download(s), steps '$steps';"
    echo "     got exit $status, $got download(s), steps '$order', error '${error:-none}'"
    sed 's/^/    /' "$case_dir/out.log"
    fail=1
  elif [ "$want" = ok ]; then
    echo "ok   $name: installed after $got download(s) ($order)"
  else
    echo "ok   $name: '${error:9:30}...' after $got download(s) ($order)"
  fi
  printf '%s\n' "${error#::error::}" > "$work/${script%.sh}.error"
  last_case=$case_dir
}

# added_archive NAME: the archive the last case added must be the Ubuntu
# archive for its release, -updates and -security, main and universe,
# signed with the archive key.
added_archive() {
  local f="$last_case/etc/apt/sources.list.d/psanim-ubuntu-archive.sources"
  n=$((n + 1))
  local want="Types: deb
URIs: http://archive.ubuntu.com/ubuntu/
Suites: resolute resolute-updates
Components: main universe
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg

Types: deb
URIs: http://security.ubuntu.com/ubuntu/
Suites: resolute-security
Components: main universe
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg"
  if [ -f "$f" ] && [ "$(cat "$f")" = "$want" ]; then
    echo "ok   $1: the source it added"
  else
    echo "FAIL $1: the source it added is not the Ubuntu archive for resolute"
    sed 's/^/    /' "$f" 2> /dev/null || echo "    (no file)"
    fail=1
  fi
}

# no_archive NAME: the last case added no source.
no_archive() {
  n=$((n + 1))
  if [ -e "$last_case/etc/apt/sources.list.d/psanim-ubuntu-archive.sources" ]; then
    echo "FAIL $1: added a source"
    fail=1
  else
    echo "ok   $1: added no source"
  fi
}

mended_steps="update download sleep update update download install"
install_case "ffmpeg, no Ubuntu sources (48464197344's apt): archive added" ci_install_ffmpeg.sh \
  ok 2 "$microsoft_only" "$mended_steps"
added_archive "ffmpeg, no Ubuntu sources"
LATE_SOURCES=1 install_case "ffmpeg, no Ubuntu sources until a wait: read again" ci_install_ffmpeg.sh \
  ok 2 "$microsoft_only" "update download sleep update download install"
no_archive "ffmpeg, no Ubuntu sources until a wait"
FALLBACK_BROKEN=1 install_case "ffmpeg, no Ubuntu sources even with the archive added" ci_install_ffmpeg.sh \
  "no Ubuntu apt sources:" 2 "$microsoft_only" "update download sleep update update download"
cp "$work/ci_install_ffmpeg.error" "$work/ffmpeg-no-sources.error"
MENDED_UPDATE_FAILS=1 install_case "ffmpeg, archive added, then its update fails: still the sources" \
  ci_install_ffmpeg.sh "no Ubuntu apt sources:" 1 "$microsoft_only" "update download sleep update update"
MENDED_DOWNLOAD_FAILS=1 install_case "ffmpeg, archive added, then the download fails: still the sources" \
  ci_install_ffmpeg.sh "no Ubuntu apt sources:" 2 "$microsoft_only" "update download sleep update update download"
DISTRO=ubuntu-no-codename install_case "ffmpeg, no Ubuntu sources, no release name: none added" ci_install_ffmpeg.sh \
  "no Ubuntu apt sources:" 1 "$microsoft_only" "update download sleep update"
no_archive "ffmpeg, no release name"
install_case "ffmpeg, Ubuntu sources, a fast failure: retried" ci_install_ffmpeg.sh \
  "apt could not fetch ffmpeg after two attempts" 2 "$with_ubuntu" "update download download"
install_case "ffmpeg, apt-cache cannot say: retried" ci_install_ffmpeg.sh \
  "apt could not fetch ffmpeg after two attempts" 2 - "update download download"
DISTRO=debian install_case "ffmpeg in Debian (release.yml), no o=Ubuntu: retried" ci_install_ffmpeg.sh \
  "apt could not fetch ffmpeg after two attempts" 2 "$microsoft_only" "update download download"
no_archive "ffmpeg in Debian"
UPDATE_FAILS=1 install_case "ffmpeg, apt-get update failed: retried, sources not asked" ci_install_ffmpeg.sh \
  "apt could not fetch ffmpeg after two attempts" 0 "$microsoft_only" "update update"
install_case "browsers, no Ubuntu sources (48464197344's apt): archive added" ci_install_playwright.sh \
  ok 2 "$microsoft_only" "$mended_steps" chromium
added_archive "browsers, no Ubuntu sources"
LATE_SOURCES=1 install_case "browsers, no Ubuntu sources until a wait: read again" ci_install_playwright.sh \
  ok 2 "$microsoft_only" "update download sleep update download install" chromium
FALLBACK_BROKEN=1 install_case "browsers, no Ubuntu sources even with the archive added" ci_install_playwright.sh \
  "no Ubuntu apt sources:" 2 "$microsoft_only" "update download sleep update update download" chromium
cp "$work/ci_install_playwright.error" "$work/browsers-no-sources.error"
MENDED_UPDATE_FAILS=1 install_case "browsers, archive added, then its update fails: still the sources" \
  ci_install_playwright.sh "no Ubuntu apt sources:" 1 "$microsoft_only" "update download sleep update update" chromium
MENDED_DOWNLOAD_FAILS=1 install_case "browsers, archive added, then the download fails: still the sources" \
  ci_install_playwright.sh "no Ubuntu apt sources:" 2 "$microsoft_only" \
  "update download sleep update update download" chromium
install_case "browsers, Ubuntu sources, a fast failure: retried" ci_install_playwright.sh \
  "apt could not fetch the browsers' system packages after two attempts" 2 "$with_ubuntu" \
  "update download download" chromium
UPDATE_FAILS=1 install_case "browsers, apt-get update failed: retried, sources not asked" ci_install_playwright.sh \
  "apt could not fetch the browsers' system packages after two attempts" 0 "$microsoft_only" \
  "update update" chromium

# A package mirror's 403 or 5xx (#685): run 49171994568's apt, then variants
# of its lines, made up.
refused_apt="$fixtures/apt-update-49171994568.txt"
generic="apt could not fetch the browsers' system packages after two attempts"
UPDATE_SAYS=$refused_apt install_case "browsers, a mirror's 403 (49171994568's apt)" ci_install_playwright.sh \
  "package mirror refused:" 0 "$with_ubuntu" "update update" chromium
cp "$work/ci_install_playwright.error" "$work/browsers-refused.error"
sed 's/  403  Forbidden/  503  Service Unavailable/' "$refused_apt" > "$work/apt-503.txt"
UPDATE_SAYS="$work/apt-503.txt" install_case "browsers, a mirror's 503" ci_install_playwright.sh \
  "package mirror refused:" 0 "$with_ubuntu" "update update" chromium
cat > "$work/apt-deb-502.txt" <<'EOF'
Err:7 http://azure.archive.ubuntu.com/ubuntu resolute/universe amd64 xfonts-cyrillic all 1:1.0.5
  502  Bad Gateway [IP: 20.106.104.242 80]
E: Failed to fetch http://azure.archive.ubuntu.com/ubuntu/pool/universe/x/xfonts-cyrillic/xfonts-cyrillic_1.0.5_all.deb  502  Bad Gateway [IP: 20.106.104.242 80]
E: Unable to fetch some archives, maybe run apt-get update or try with --fix-missing?
EOF
DOWNLOAD_SAYS="$work/apt-deb-502.txt" install_case "browsers, a mirror's 502 for a package" ci_install_playwright.sh \
  "package mirror refused:" 2 "$with_ubuntu" "update download download" chromium
sed 's/  502  Bad Gateway/  404  Not Found/' "$work/apt-deb-502.txt" > "$work/apt-deb-404.txt"
DOWNLOAD_SAYS="$work/apt-deb-404.txt" install_case "browsers, a 404 for a package" ci_install_playwright.sh \
  "$generic" 2 "$with_ubuntu" "update download download" chromium
sed 's/  403  Forbidden/  404  Not Found/' "$refused_apt" > "$work/apt-404.txt"
UPDATE_SAYS="$work/apt-404.txt" install_case "browsers, a 404 for a list" ci_install_playwright.sh \
  "$generic" 0 "$with_ubuntu" "update update" chromium
cat "$refused_apt" "$work/apt-deb-404.txt" > "$work/apt-403-404.txt"
UPDATE_SAYS="$work/apt-403-404.txt" install_case "browsers, a 403 and a 404" ci_install_playwright.sh \
  "$generic" 0 "$with_ubuntu" "update update" chromium
{ cat "$refused_apt"; echo "E: Unable to locate package fonts-unifont"; } > "$work/apt-403-locate.txt"
UPDATE_SAYS="$work/apt-403-locate.txt" install_case "browsers, a 403 and a package that is not there" \
  ci_install_playwright.sh "$generic" 0 "$with_ubuntu" "update update" chromium
# 403 and 503 where apt does not mean an answer: a size, a port, a warning.
cat > "$work/apt-no-refusal.txt" <<'EOF'
Get:3 http://azure.archive.ubuntu.com/ubuntu resolute/main amd64 Packages [403 kB]
W: Failed to fetch http://azure.archive.ubuntu.com/ubuntu/dists/resolute/InRelease  503  Service Unavailable [IP: 20.106.104.242 80]
E: Failed to fetch http://azure.archive.ubuntu.com/ubuntu/dists/resolute/main/403  Hash Sum mismatch [IP: 20.106.104.242 503]
EOF
UPDATE_SAYS="$work/apt-no-refusal.txt" install_case "browsers, a 403 that is no answer" ci_install_playwright.sh \
  "$generic" 0 "$with_ubuntu" "update update" chromium
UPDATE_SAYS=$refused_apt install_case "ffmpeg, a mirror's 403: not told apart" ci_install_ffmpeg.sh \
  "apt could not fetch ffmpeg after two attempts" 0 "$with_ubuntu" "update update"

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
# watch-smoke installs with the same two scripts (#748).
jq '(.jobs[] | select(.name == "wasm-smoke")).name = "watch-smoke"' "$marker" > "$work/watch.json"
run_case "install out of time in watch-smoke" rerun "$work/watch.json" "$marker_ann"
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

# A package mirror's 403 or 5xx (#685), by the browser script's error (from
# the case above).
refused=$fixtures/jobs-49171994568.json      # wasm-smoke's install failed in 9 s (a 403), before the script said so
refused_ann=$fixtures/ann-151265543600.json
refused_id=$(check_run "$refused" wasm-smoke)
mkdir -p "$work/refused-ann"
annotation "$work/refused-ann/ann-$refused_id.json" "$(cat "$work/browsers-refused.error")"
refused_now="$work/refused-ann/ann-$refused_id.json"
jq '(.jobs[] | select(.name == "test")) |= (.conclusion = "failure"
    | .steps = [.steps[] | if .name == "Test" then .conclusion = "failure" else . end])' \
  "$refused" > "$work/refused-and-test.json"
jq '(.jobs[] | select(.name == "wasm-smoke")) |= (.steps = [.steps[]
    | if .name == "Page checks and playground in headless Chromium" then .conclusion = "failure" else . end])' \
  "$refused" > "$work/refused-and-page.json"
run_case "a mirror's 403, as recorded before the script said so (49171994568)" none "$refused" "$refused_ann"
run_case "a mirror's 403, by the script's error" rerun "$refused" "$refused_now"
run_case "a mirror's 403, and a real failure in another job" none "$work/refused-and-test.json" "$refused_now"
run_case "a mirror's 403, and another step of its job failed" none "$work/refused-and-page.json" "$refused_now"
ATTEMPT=2 run_case "second attempt, a mirror's 403" none "$refused" "$refused_now"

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
