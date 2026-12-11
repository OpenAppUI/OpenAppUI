#!/usr/bin/env bash
# Run inside with_headless_x11.sh dbus-run-session --; missing prerequisites fail.
set -euo pipefail
repo_root=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
test_root=$(mktemp -d "${TMPDIR:-/tmp}/openapp-ime.XXXXXX")
daemon_pid= engine_pid= xim_pid=
cleanup() {
    for pid in "$engine_pid" "$xim_pid" "$daemon_pid"; do
        if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
    done
    rm -rf -- "$test_root"
}
trap cleanup EXIT
export XMODIFIERS=@im=ibus
export XDG_CACHE_HOME="$test_root/cache"
export XDG_CONFIG_HOME="$test_root/config"
export XDG_DATA_HOME="$test_root/data"
mkdir -p "$XDG_CACHE_HOME" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME"
ibus-daemon --single --panel=disable --config=disable --emoji-extension=disable > "$test_root/daemon.log" 2>&1 &
daemon_pid=$!
for _ in {1..100}; do if ibus address >/dev/null 2>&1; then break; fi; sleep 0.05; done
# Override for an extracted package sysroot; normal installations use /usr/libexec.
"${OPENAPP_IBUS_X11:-/usr/libexec/ibus-x11}" > "$test_root/xim.log" 2>&1 &
xim_pid=$!
"${OPENAPP_IME_PYTHON:-python3}" "$repo_root/scripts/linux_ime_engine.py" > "$test_root/engine.log" 2>&1 &
engine_pid=$!
for _ in {1..100}; do
    if rg -q '^READY$' "$test_root/engine.log"; then "$@"; exit $?; fi
    if ! kill -0 "$engine_pid" 2>/dev/null; then cat "$test_root/engine.log" >&2; exit 1; fi
    sleep 0.05
done
cat "$test_root/daemon.log" "$test_root/xim.log" "$test_root/engine.log" >&2
exit 1
