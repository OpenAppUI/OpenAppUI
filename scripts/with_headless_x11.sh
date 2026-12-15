#!/usr/bin/env bash
# ldev-05: private Xvfb + a window manager, with deterministic focus policy.
set -euo pipefail
if [[ "${1:-}" != --inside ]]; then
    if [[ $# -eq 0 ]]; then
        echo 'usage: scripts/with_headless_x11.sh COMMAND [ARG...]' >&2
        exit 2
    fi
    unset WAYLAND_DISPLAY WAYLAND_SOCKET
    exec xvfb-run -a -s '-screen 0 1920x1200x24' "$0" --inside "$@"
fi
shift
repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
test_root=$(mktemp -d "${TMPDIR:-/tmp}/openapp-x11-tests.XXXXXX")
export XDG_DATA_DIRS="$repo_root/tests/display:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
export XDG_CACHE_HOME="${XDG_CACHE_HOME:-$test_root/cache}"
mkdir -p -- "$XDG_CACHE_HOME"
wm_pid=''
cleanup() {
    if [[ -n "$wm_pid" ]]; then
        kill "$wm_pid" 2>/dev/null || true
        wait "$wm_pid" 2>/dev/null || true
    fi
    rm -rf -- "$test_root"
}
trap cleanup EXIT
openbox --config-file "$repo_root/tests/display/openbox.xml" >"$test_root/openbox.log" 2>&1 &
wm_pid=$!
ready=0
for ((attempt=0; attempt<100; attempt++)); do
    if ! kill -0 "$wm_pid" 2>/dev/null; then
        cat "$test_root/openbox.log" >&2
        echo 'X11 test window manager exited before startup' >&2
        exit 1
    fi
    if xprop -root _NET_SUPPORTING_WM_CHECK 2>/dev/null | rg -q 'window id # 0x[0-9a-f]*[1-9a-f]'; then
        ready=1
        break
    fi
    sleep 0.05
done
if [[ "$ready" != 1 ]]; then
    cat "$test_root/openbox.log" >&2
    echo 'X11 test window manager did not become ready within 5 seconds' >&2
    exit 1
fi
"$@"
