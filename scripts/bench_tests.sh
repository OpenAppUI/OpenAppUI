#!/usr/bin/env bash
# scripts/bench_tests.sh — measure full-suite test wallclock + per-test timing.
#
# Phase 4.1 follow-on. The "procure a benchmark that measures how long each
# test takes to run" deliverable. Wraps `cargo nextest run` (the canonical
# test path from scripts/staff_test.sh), captures total wallclock with
# /usr/bin/time, and saves nextest's machine-readable per-test stream
# (`--message-format libtest-json-plus`, which reports `exec_time` per
# test) to a JSONL file that scripts/bench_report.py parses into a sorted
# slow-test report.
#
# # Why a dedicated benchmark
#
# Phase 4.1 measured the warm full-suite at 793s and *projected* the
# dialed-down inner loop at ~150-200s but never measured it. The goal is
# the inner loop under 5 min (300s). You cannot optimize what you do not
# measure per-test; this script makes "which tests own the wallclock"
# answerable in one command, reproducibly, on every run.
#
# # Usage
#
#   scripts/bench_tests.sh                       # inner-loop config (dial-downs ON), whole workspace
#   scripts/bench_tests.sh --full                # full-fidelity (ship-gate counts), whole workspace
#   scripts/bench_tests.sh -p openapp-widgets    # scope to one crate
#   scripts/bench_tests.sh --top 50              # show 50 slowest (passthrough to report)
#
# All args after an optional leading `--full` are passed verbatim to
# `cargo nextest run`. The `--full` flag mirrors scripts/staff_test.sh:
# it clears the Phase 4.1 [env] dial-downs for a full-fidelity run.
#
# # Output
#
# Two artifacts:
#   - $TARGET/bench-timing.jsonl        (per-test timing + status, machine-readable)
#   - stdout report: total wall, serial test-time, parallel speedup, and
#     the N slowest tests with cumulative %.
#
# # Exit code
#
# This script is also a LANDING GATE, not only a stopwatch. After the report it
# adjudicates the run through scripts/known_red_gate.py: it exits 0 when nextest
# exited 0, or when every failing test is an entry in scripts/known_red_tests.txt
# (the two load-sensitive p99 budgets) and their count matches the run's own
# per-suite failure totals. Any other outcome — including a non-zero exit with no
# attributable test failure — exits non-zero. The timing report is printed either
# way, so a red run still yields its measurements.

set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=scripts/lib/target_dir.sh
. "${HERE}/lib/target_dir.sh"

# Honour the same canonical-shared-target policy as staff_test.sh: unset any
# inherited CARGO_TARGET_DIR unless an explicit isolation target was asked for.
if [ -n "${OPENAPP_STAFF_TARGET:-}" ]; then
    export CARGO_TARGET_DIR="${OPENAPP_STAFF_TARGET}"
elif [ -n "${CARGO_TARGET_DIR:-}" ] \
    && ! mkdir -p "$(openapp_configured_target_dir)" 2>/dev/null; then
    : # configured shared target not creatable here: keep the caller's (lbuild-04)
else
    unset CARGO_TARGET_DIR
fi
# Resolved AFTER the policy above, so it is the directory cargo will really use.
TARGET_DIR="$(openapp_target_dir)"
JSONL="${TARGET_DIR}/bench-timing.jsonl"

# --full: opt out of the Phase 4.1 inner-loop dial-downs (see staff_test.sh).
LABEL="inner-loop (dial-downs ON: STRESS_DIVISOR=10, PROPTEST_CASES=32)"
if [ "${1:-}" = "--full" ]; then
    shift
    export OPENAPP_STRESS_DIVISOR=1
    export PROPTEST_CASES=256
    LABEL="full-fidelity (--full: STRESS_DIVISOR=1, PROPTEST_CASES=256)"
fi

# Separate report-only passthrough args (--top N, --json) and the
# total-loop knob (--edit PATH) from nextest args.
#
# --edit PATH measures the TOTAL edit→green loop, not just warm test-exec:
# it `touch`es PATH (mtime bump = "I edited this file"; no content change,
# git stays clean) BEFORE the timed run, so the measured wall includes the
# incremental recompile that edit forces plus the test run. That is the
# number that actually matters for the 10x/day workflow — "warm test-exec"
# alone understates the loop because every real iteration edits something.
# Pick PATH to match the edit you care about: a leaf crate / single test
# (cheap) vs. a foundational crate like crates/openapp-geo/src/lib.rs
# (worst case: relinks the downstream test binaries). Without --edit, the
# build is a no-op and the run is warm test-exec only.
NEXTEST_ARGS=()
REPORT_ARGS=()
EDIT_PATH=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --top)  REPORT_ARGS+=("--top" "$2"); shift 2 ;;
        --json) REPORT_ARGS+=("--json"); shift ;;
        --edit) EDIT_PATH="$2"; shift 2 ;;
        *)      NEXTEST_ARGS+=("$1"); shift ;;
    esac
done
# Default scope: whole workspace, if the caller gave no scoping flag.
if [ "${#NEXTEST_ARGS[@]}" -eq 0 ]; then
    NEXTEST_ARGS=(--workspace)
fi

if ! command -v cargo-nextest >/dev/null 2>&1; then
    echo "[bench] cargo-nextest is required (the per-test JSON timing source)." >&2
    echo "[bench] install: cargo install cargo-nextest --locked" >&2
    exit 1
fi

echo "[bench] profile: ${LABEL}"
# One-time cleanup for targets created before split-debuginfo=off (2026-09-03): the
# profile stops PRODUCING per-target .o files but does not delete old ones, and every
# test process pays CoreText's directory scan of deps/ while they are there.
# `TARGET_DIR` (resolved above) — never a relative `target`, which does not exist
# inside a worktree and silently made this cleanup a no-op there.
python3 "$(dirname "$0")/prune_stale_test_binaries.py" --target "${TARGET_DIR}" --drop-objects --sweep-hours 12 > /dev/null 2>&1 || true
echo "[bench] cmd:     cargo nextest run ${NEXTEST_ARGS[*]}"
echo "[bench] stream:  ${JSONL}"

now_ns() { /usr/bin/python3 -c 'import time; print(time.time_ns())'; }
secs_between() { /usr/bin/python3 -c "print(f'{(${2}-${1})/1e9:.3f}')"; }

# --edit: measure the TOTAL loop. Touch the file (mtime bump, no content
# change), then time the incremental COMPILE (`--no-run`) and the TEST run
# separately so the report can attribute the loop cost to each phase.
BUILD_WALL=0
if [ -n "${EDIT_PATH}" ]; then
    if [ ! -f "${EDIT_PATH}" ]; then
        echo "[bench] --edit path not found: ${EDIT_PATH}" >&2
        exit 1
    fi
    echo "[bench] edit:    touch ${EDIT_PATH}  (measures incremental compile + test)"
    echo
    touch "${EDIT_PATH}"
    echo "[bench] ── phase 1/2: incremental compile (cargo nextest run --no-run) ──"
    B0=$( now_ns )
    set +e
    /usr/bin/time -p cargo nextest run --no-run "${NEXTEST_ARGS[@]}"
    set -e
    B1=$( now_ns )
    BUILD_WALL=$( secs_between "${B0}" "${B1}" )
    echo "[bench] compile wall: ${BUILD_WALL}s"
    echo "[bench] ── phase 2/2: test run (build now warm) ──"
else
    echo
fi

# Time the test run. --no-fail-fast is already the profile default, but be
# explicit: a failing test must not abort the measurement. We swallow a
# non-zero exit (test failures) so the report still prints.
#
# `--message-format libtest-json-plus` streams one JSON line per test to
# stdout (captured to ${JSONL}); nextest's human-readable progress + the
# failure transcripts still go to stderr (shown live). The experimental
# gate env var is required for the libtest-json formats.
START_NS=$( now_ns )
set +e
NEXTEST_EXPERIMENTAL_LIBTEST_JSON=1 /usr/bin/time -p \
    cargo nextest run --message-format libtest-json-plus "${NEXTEST_ARGS[@]}" \
    >"${JSONL}"
RC=$?
set -e
END_NS=$( now_ns )
WALL=$( secs_between "${START_NS}" "${END_NS}" )

echo
echo "[bench] nextest exit code: ${RC} (non-zero = some tests failed; report still valid)"
if [ -n "${EDIT_PATH}" ]; then
    TOTAL=$( /usr/bin/python3 -c "print(f'{${BUILD_WALL}+${WALL}:.1f}')" )
    echo "[bench] ───────────────────────────────────────────────────────────"
    echo "[bench] TOTAL edit→green loop after touching ${EDIT_PATH}:"
    echo "[bench]   incremental compile : ${BUILD_WALL}s"
    echo "[bench]   test run            : ${WALL}s"
    echo "[bench]   TOTAL               : ${TOTAL}s"
    echo "[bench] ───────────────────────────────────────────────────────────"
fi
# bash 3.2 (macOS system bash) treats "${arr[@]}" on an empty array as an
# unbound-variable error under `set -u`; guard with the +alt-value form.
"${HERE}/bench_report.py" "${JSONL}" --wall "${WALL}" ${REPORT_ARGS[@]+"${REPORT_ARGS[@]}"}

# ── The verdict ─────────────────────────────────────────────────────────────
#
# `RC` above is nextest's OWN status: the run is not piped, and `/usr/bin/time
# -p` exits with its child's status, so `RC=$?` on the line after the invocation
# is nextest's. It is never a pipeline's (`cmd | tail` would report tail's 0
# however the suite went) and never inferred from a count of FAIL lines (two
# DIFFERENT failures pass a count check). The gate turns it into a landing answer against the checked-in
# allowed-red registry; `--jsonl` feeds it the same machine-readable stream the
# timing report reads, so the failure identities come from nextest's structured
# output rather than from scraped text.
#
# `--full-run` is passed only when the run was workspace-wide: on a scoped run a
# registry entry that did not fail may simply never have been executed, and
# reporting it as "did not fail" would invite deleting a live entry.
BENCH_FULL_RUN=""
for __arg in ${NEXTEST_ARGS[@]+"${NEXTEST_ARGS[@]}"}; do
    if [ "${__arg}" = "--workspace" ]; then BENCH_FULL_RUN=1; break; fi
done
echo
"${HERE}/known_red_gate.py" --exit-code "${RC}" --jsonl "${JSONL}" \
    --label "bench known-red gate" ${BENCH_FULL_RUN:+--full-run}
