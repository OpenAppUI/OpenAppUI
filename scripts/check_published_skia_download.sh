#!/usr/bin/env bash
# scripts/check_published_skia_download.sh — the Skia an application gets from crates.io.
#
# Builds openapp-skia-bindings the way an application's build does: no
# SKIA_BINARIES_URL, so its build script downloads the prebuilt archive from the
# OpenAppUI release (build_support/binary_cache/env.rs) and installs it only when
# the archive's SHA-256 is pinned in skia-binaries.sha256. Fails unless the build
# succeeds AND the build script reports the pinned-hash match, so a CI run that
# silently used a hand-set URL cannot pass. Own target directory: the download
# and the check happen on every run.
#
# Exit code = the failing step's exit; never pipe this script through `tail`.
set -u
cd "$(dirname "$0")/.."
dir="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/openapp-skia-default-download"
rm -rf "$dir"
env -u SKIA_BINARIES_URL CARGO_TARGET_DIR="$dir" cargo build --locked -p openapp-skia-bindings
rc=$?
if [ "$rc" -ne 0 ]; then
    echo "check_published_skia_download: the build failed (exit $rc)" >&2
    exit "$rc"
fi
out=$(ls -t "$dir"/debug/build/openapp-skia-bindings-*/output 2>/dev/null | head -1)
if [ -z "$out" ] || ! grep -q "SHA-256 MATCHES THE PINNED" "$out"; then
    echo "check_published_skia_download: the archive was not checked against skia-binaries.sha256" >&2
    [ -n "$out" ] && grep -E "TRYING|FROM|SHA-256|PINNED|DOWNLOAD" "$out" >&2
    exit 1
fi
grep -E "TRYING|FROM|SHA-256" "$out"
echo "check_published_skia_download: OK (default URL, pinned SHA-256)"
