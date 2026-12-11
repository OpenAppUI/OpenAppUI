#!/usr/bin/env bash
# scripts/mac_cross_check.sh — macOS cross-check from a Linux (or any) host. CHECK-ONLY.
#
# Runs `cargo check` (default), `cargo clippy -- -D warnings` or `cargo doc` for
# the WHOLE workspace against `aarch64-apple-darwin` without linking anything, so
# the cfg(target_os = "macos") code is type-checked, linted and documented on
# 1x-minute Linux CI instead of a 10x macOS runner. The sibling of
# scripts/win_cross_check.sh, with the same two tricks:
#
#   1. `SKIA_BINARIES_URL` points at a published SUPERSET prebuilt of
#      skia-bindings for the Mac (jpegd+jpege+metal+pdf+textlayout — the metal
#      superset, so a `--features gpu-metal` pass finds its bindings too).
#      Nothing is linked, so the superset is harmless.
#   2. `ring`'s build script compiles C with clang in darwin-target mode and
#      needs SDK headers (<TargetConditionals.h>, <assert.h>, ...), which only
#      the macOS SDK ships; the freestanding stubs in `scripts/mac_stub_include/`
#      and `scripts/win_stub_include/` satisfy it for a check-only run (see
#      scripts/mac_stub_include/README.md). The objects are never
#      linked — this is why the script refuses every subcommand but
#      check / clippy / doc.
#
# Usage:
#   scripts/mac_cross_check.sh                   # cargo check, whole workspace
#   scripts/mac_cross_check.sh clippy            # cargo clippy -- -D warnings
#   scripts/mac_cross_check.sh doc               # cargo doc --workspace --no-deps
#   scripts/mac_cross_check.sh check -p openapp-platform --features gpu-metal
#
# Exit code = cargo's exit; never pipe this script through `tail` when gating on it.
set -u
cd "$(dirname "$0")/.."

sub="${1:-check}"
[ $# -gt 0 ] && shift
case "$sub" in
    check|clippy|doc) ;;
    *)
        echo "mac_cross_check: refusing cargo subcommand '$sub' — this script is check-only by construction (check|clippy|doc)" >&2
        exit 2
        ;;
esac

MAC_STUB="$PWD/scripts/mac_stub_include"
STUB="$PWD/scripts/win_stub_include"
TARGET=aarch64-apple-darwin

export SKIA_BINARIES_URL="${SKIA_BINARIES_URL:-https://github.com/rust-skia/skia-binaries/releases/download/0.97.2/skia-binaries-da8fc6731fc439bc3b6a-aarch64-apple-darwin-jpegd-jpege-metal-pdf-textlayout.tar.gz}"
export CC_aarch64_apple_darwin="${CC_aarch64_apple_darwin:-clang}"
export CFLAGS_aarch64_apple_darwin="-ffreestanding -isystem $MAC_STUB -isystem $STUB -Wno-everything"
# Check-only builds gain nothing from incremental compilation (see win_cross_check.sh).
export CARGO_INCREMENTAL=0

if ! rustup target list --installed 2>/dev/null | grep -q "^$TARGET\$"; then
    echo "mac_cross_check: installing rustup target $TARGET" >&2
    rustup target add "$TARGET" || exit 1
fi

echo "mac_cross_check: cargo $sub --target $TARGET $*" >&2
case "$sub" in
    clippy) cargo clippy --keep-going --target "$TARGET" --workspace --all-targets "$@" -- -D warnings ;;
    check)  cargo check  --keep-going --target "$TARGET" --workspace --all-targets "$@" ;;
    doc)    cargo doc    --keep-going --target "$TARGET" --workspace --no-deps "$@" ;;
esac
rc=$?
if [ "$rc" -ne 0 ]; then
    echo "mac_cross_check: $sub FAILED for $TARGET (exit $rc)" >&2
    exit "$rc"
fi
echo "mac_cross_check: $sub OK for $TARGET (workspace)" >&2
exit 0
