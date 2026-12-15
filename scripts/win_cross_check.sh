#!/usr/bin/env bash
# scripts/win_cross_check.sh — Windows cross-check from macOS. CHECK-ONLY.
#
# Runs `cargo check` (default) or `cargo clippy -- -D warnings` for the WHOLE
# workspace (libs, bins, examples, tests, xtask) in one pass against
# `x86_64-pc-windows-msvc` without linking anything. Two tricks make that
# possible on a macOS host:
#
#   1. `SKIA_BINARIES_URL` points at a published SUPERSET prebuilt of
#      skia-bindings (jpegd+jpege+pdf+textlayout+vulkan — the Windows default
#      world asks for `skia-safe/vulkan` since plat-16a, ruling R13) so the
#      bindings exist without a from-source Skia build. Nothing is linked, so
#      the superset is harmless.
#   2. `ring`'s build script compiles C with the host clang in msvc-target mode
#      and needs `<assert.h>`; the freestanding stubs in
#      `scripts/win_stub_include/` plus a fake archiver let it succeed. See
#      that directory's README.md — this is why the script refuses every cargo
#      subcommand other than `check` / `clippy`.
#
# Usage:
#   scripts/win_cross_check.sh                 # cargo check, whole workspace
#   scripts/win_cross_check.sh clippy          # cargo clippy -- -D warnings
#   scripts/win_cross_check.sh check -p openapp-net   # extra cargo args pass through
#
# Exit code = cargo's exit; never pipe this script through `tail` when gating on it.
#
# Feature world: the DEFAULT one (`cargo check --workspace --all-targets`, the CI
# shape). The 2026-09-05/13 probes had to drop `net-ureq` (ring) and thereby
# every member's defaults; with the ring stubs that is no longer necessary, and
# a reduced world reports phantom dead code (test-support-only readers).
set -u
cd "$(dirname "$0")/.."

sub="${1:-check}"
[ $# -gt 0 ] && shift
case "$sub" in
    check|clippy) ;;
    *)
        echo "win_cross_check: refusing cargo subcommand '$sub' — this script is check-only by construction (check|clippy)" >&2
        exit 2
        ;;
esac

STUB="$PWD/scripts/win_stub_include"
TARGET=x86_64-pc-windows-msvc

export SKIA_BINARIES_URL="${SKIA_BINARIES_URL:-https://github.com/rust-skia/skia-binaries/releases/download/0.97.2/skia-binaries-da8fc6731fc439bc3b6a-x86_64-pc-windows-msvc-jpegd-jpege-pdf-textlayout-vulkan.tar.gz}"
# The C in build scripts (`ring`, `stacker`, `psm`) needs clang: it takes the msvc target, and gcc,
# the default `cc` on Linux, does not. On macOS `cc` is clang already.
export CC_x86_64_pc_windows_msvc="${CC_x86_64_pc_windows_msvc:-clang}"
export CFLAGS_x86_64_pc_windows_msvc="-ffreestanding -isystem $STUB -Wno-everything"
export AR_x86_64_pc_windows_msvc="$STUB/fakelib.sh"
# Check-only builds gain nothing from incremental compilation, and the
# incremental cache for the cross target grew to 13 GB on the shared disk
# (Wave 3); keep the pass non-incremental.
export CARGO_INCREMENTAL=0
# This script has already refused every linking subcommand above.
export OPENAPP_WINDOWS_CHECK_ONLY=1

if ! rustup target list --installed 2>/dev/null | grep -q "^$TARGET\$"; then
    echo "win_cross_check: installing rustup target $TARGET" >&2
    rustup target add "$TARGET" || exit 1
fi

lint=""
[ "$sub" = clippy ] && lint="-D warnings"

run() {
    echo "win_cross_check: cargo $sub $*" >&2
    if [ -n "$lint" ]; then
        cargo "$sub" --keep-going --target "$TARGET" "$@" -- $lint
    else
        cargo "$sub" --keep-going --target "$TARGET" "$@"
    fi
}

# ONE workspace pass, exactly the CI shape (`--workspace --all-targets`, default
# features). A separate `-p xtask` pass would resolve its own feature world (xtask
# is not an `openapp-*` member, so the drift gate does not align it) and report
# phantom dead code in libraries compiled without `__test-support`.
run --workspace --all-targets "$@"
rc=$?
if [ "$rc" -ne 0 ]; then
    echo "win_cross_check: $sub FAILED for $TARGET (exit $rc)" >&2
    exit "$rc"
fi
echo "win_cross_check: $sub OK for $TARGET (workspace, all targets)" >&2
exit 0
