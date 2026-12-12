#!/usr/bin/env bash
# ldev-04: isolate fonts and writable app state for the Linux test process.
set -euo pipefail
if [[ "$(uname -s)" != Linux ]]; then
    echo 'with_linux_test_fonts.sh requires Linux' >&2
    exit 2
fi
if [[ $# -eq 0 ]]; then
    echo 'usage: scripts/with_linux_test_fonts.sh COMMAND [ARG...]' >&2
    exit 2
fi
repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
test_root=$(mktemp -d "${TMPDIR:-/tmp}/openapp-test-fonts.XXXXXX")
trap 'rm -rf -- "$test_root"' EXIT
export FONTCONFIG_FILE="$repo_root/tests/fonts/fonts.conf"
export FONTCONFIG_PATH="$repo_root/tests/fonts"
# Registered TTFs bypass fontconfig's font pattern. Tell the test-only Skia
# style translation to use the same unhinted policy for those faces too.
export OPENAPP_TEST_FONT_HINTING=none
export XDG_CACHE_HOME="$test_root/cache"
# Persistence witnesses exercise the real host helpers. Keep their writes
# private too, including on cloud machines with a read-only home directory.
export XDG_DATA_HOME="$test_root/data"
export XDG_CONFIG_HOME="$test_root/config"
mkdir -p -- "$XDG_CACHE_HOME" "$XDG_DATA_HOME" "$XDG_CONFIG_HOME"
# glibc raises its threshold for returning freed memory while a process runs,
# so resident memory after the same work swings from 2 MB to 29 MB between
# runs. Hold the threshold at its documented default (128 KiB): the memory
# witnesses then measure what is still in use (a steady 6.6 MB for the find-bar
# replace-all, measured on GitHub's runners; another allocator reads 4.3 MB).
export GLIBC_TUNABLES="${GLIBC_TUNABLES:+$GLIBC_TUNABLES:}glibc.malloc.trim_threshold=131072"
"$@"
