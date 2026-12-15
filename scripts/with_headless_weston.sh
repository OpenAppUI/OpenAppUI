#!/usr/bin/env bash
# scripts/with_headless_weston.sh — run a command against a headless Wayland
# compositor (linux-port lplat-20 / ldev-05 / ldev-07; the Wayland twin of
# `xvfb-run -a`).
#
#   scripts/with_headless_weston.sh cargo nextest run -p openapp-platform --run-ignored all -E '...'
#   scripts/with_headless_weston.sh python3 scripts/example_smoke.py --all
#
# Starts `weston --backend=headless --renderer=pixman` on a SHORT socket name in
# a private runtime dir (a Wayland socket path over 108 bytes is unreachable —
# winit then reports "no display server"), waits for the socket, runs the
# command with WAYLAND_DISPLAY set and DISPLAY unset (so winit picks Wayland, not
# X11), stops the compositor, and exits with the command's status.
set -u

if ! command -v weston >/dev/null; then
    echo "with_headless_weston: weston is not installed (apt-get install weston)" >&2
    exit 2
fi

runtime="$(mktemp -d /tmp/wl.XXXXXX)"
chmod 700 "$runtime"
export XDG_RUNTIME_DIR="$runtime"
socket="wl-oa"

weston_args=()
if [ "${OPENAPP_WESTON_CAPTURE:-0}" = 1 ]; then weston_args+=("--debug"); fi
if [ -n "${OPENAPP_WESTON_SHELL:-}" ]; then weston_args+=("--shell=$OPENAPP_WESTON_SHELL"); fi
if [ -n "${OPENAPP_WESTON_CONFIG:-}" ]; then weston_args+=("--config=$OPENAPP_WESTON_CONFIG"); fi
if [ -n "${OPENAPP_WESTON_SCALE:-}" ]; then
    case "$OPENAPP_WESTON_SCALE" in [1-8]) weston_args+=("--scale=$OPENAPP_WESTON_SCALE");; *) echo "with_headless_weston: scale must be an integer from 1 to 8" >&2; exit 2;; esac
fi
for dimension in WIDTH HEIGHT; do
    variable="OPENAPP_WESTON_$dimension"
    value=${!variable:-}
    if [ -n "$value" ]; then
        if [[ "$value" =~ ^[1-9][0-9]*$ ]]; then
            weston_args+=("--${dimension,,}=$value")
        else
            echo "with_headless_weston: $variable must be a positive integer" >&2
            exit 2
        fi
    fi
done

weston --backend=headless --renderer=pixman --socket="$socket" --idle-time=0 "${weston_args[@]}" \
    >"$runtime/weston.log" 2>&1 &
weston_pid=$!
cleanup() {
    kill "$weston_pid" 2>/dev/null
    wait "$weston_pid" 2>/dev/null
    rm -rf "$runtime"
}
trap cleanup EXIT

for _ in $(seq 100); do
    [ -S "$runtime/$socket" ] && break
    if ! kill -0 "$weston_pid" 2>/dev/null; then
        echo "with_headless_weston: weston exited early:" >&2
        cat "$runtime/weston.log" >&2
        exit 2
    fi
    sleep 0.1
done
if [ ! -S "$runtime/$socket" ]; then
    echo "with_headless_weston: no Wayland socket after 10 s:" >&2
    cat "$runtime/weston.log" >&2
    exit 2
fi

env -u DISPLAY WAYLAND_DISPLAY="$socket" "$@"
