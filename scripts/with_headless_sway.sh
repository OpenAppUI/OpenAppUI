#!/usr/bin/env bash
# Headless wlroots compositor with xdg-foreign, for portal-parent witnesses.
set -euo pipefail
if ! command -v sway >/dev/null; then
    echo 'with_headless_sway: sway is required' >&2
    exit 2
fi
runtime=$(mktemp -d /tmp/openapp-sway.XXXXXX)
chmod 700 "$runtime"
cat > "$runtime/config" <<'CONFIG'
output * resolution 1920x1200
seat seat0 fallback true
# Keep client-requested sizes, matching the X11/Weston pixel fixtures.
for_window [app_id=".*"] floating enable
CONFIG
XDG_RUNTIME_DIR="$runtime" WLR_BACKENDS=headless WLR_RENDERER=pixman \
    WLR_HEADLESS_OUTPUTS=1 WLR_LIBINPUT_NO_DEVICES=1 \
    sway --config "$runtime/config" > "$runtime/sway.log" 2>&1 &
compositor=$!
cleanup() {
    kill "$compositor" 2>/dev/null || true
    wait "$compositor" 2>/dev/null || true
    rm -rf "$runtime"
}
trap cleanup EXIT
socket=
for _ in $(seq 100); do
    for candidate in "$runtime"/wayland-*; do
        if [ -S "$candidate" ]; then socket=${candidate##*/}; break; fi
    done
    if [ -n "$socket" ]; then break; fi
    if ! kill -0 "$compositor" 2>/dev/null; then
        cat "$runtime/sway.log" >&2
        exit 2
    fi
    sleep 0.1
done
if [ -z "$socket" ]; then
    cat "$runtime/sway.log" >&2
    echo 'with_headless_sway: no Wayland socket after 10 seconds' >&2
    exit 2
fi
env -u DISPLAY -u WAYLAND_SOCKET XDG_RUNTIME_DIR="$runtime" WAYLAND_DISPLAY="$socket" "$@"
