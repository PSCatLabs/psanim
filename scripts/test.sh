#!/usr/bin/env bash
# The whole test suite, in release (#528): the quality gate's test step
# (SDLC.md, `quality_gate`) and what CI's `test`, `test-macos` and
# `test-windows` jobs run.
#
# With cargo-nextest installed it runs the tests with it: each test in a
# process of its own and the test binaries side by side, which took
# minutes off each CI job (docs/benchmarks.md, "CI wall time"). nextest
# does not run doctests, so `cargo test --doc` runs them after. Without
# nextest it runs `cargo test --release --no-fail-fast`, the same tests one
# binary after another. PSANIM_REQUIRE_NEXTEST=1 (CI sets it) fails
# instead of falling back. Settings: .config/nextest.toml
# (NEXTEST_PROFILE=ci is CI's).
#
#   scripts/test.sh                       # everything
#   scripts/test.sh -p psanim --test docs # one binary: arguments go to the
#                                         # runner, and the doctests are
#                                         # left out
#
# Run scripts/ffi_smoke.sh after it, never alongside: both use
# target/release.
set -euo pipefail
cd "$(dirname "$0")/.."

if cargo nextest --version >/dev/null 2>&1; then
  echo "scripts/test.sh: cargo nextest ($(cargo nextest --version | head -n 1)), then the doctests" >&2
  # Every workspace member unless the arguments pick (`-p psanim`), as
  # with `cargo test`. With any argument the doctests are left out: run
  # `cargo test --release --doc` for them.
  # The doctests run even when a test failed, so one run reports both.
  status=0
  cargo nextest run --release --no-fail-fast "$@" || status=$?
  if [ "$#" -eq 0 ]; then
    cargo test --release --doc || status=$?
  fi
  exit "$status"
elif [ "${PSANIM_REQUIRE_NEXTEST:-}" = 1 ]; then
  echo "scripts/test.sh: PSANIM_REQUIRE_NEXTEST=1 and cargo-nextest is not installed" >&2
  exit 1
else
  echo "scripts/test.sh: cargo-nextest not installed; cargo test, one binary at a time" >&2
  cargo test --release --no-fail-fast "$@"
fi
