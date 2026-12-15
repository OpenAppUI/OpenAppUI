#!/usr/bin/env bash
# Invoked only inside the local validation image with /evidence mounted writable.
set -euo pipefail
package=$1
print_binary=$2
cat /etc/os-release > /evidence/os-release.txt
ldd --version > /evidence/glibc.txt
sway --version > /evidence/sway-version.txt
for binary in "$package" "$print_binary"; do
    ldd "$binary"
    if ldd "$binary" | rg -q 'not found'; then exit 1; fi
done
if readelf --dynamic "$package" | rg 'NEEDED.*lib(X11|wayland|vulkan)'; then
    echo 'Unexpected hard-linked display/GPU library' >&2
    exit 1
fi
python3 scripts/glibc_floor.py "$package" > /evidence/runtime-floor.log
scripts/with_linux_test_fonts.sh scripts/with_headless_sway.sh dbus-run-session -- \
    env OPENAPP_LIVE_PRINT=1 OPENAPP_REQUIRE_PORTAL_PARENT=1 WAYLAND_DEBUG=1 \
    timeout 20s "$print_binary" > /evidence/wayland-print.log 2>&1
rg 'PASS responsive native printing' /evidence/wayland-print.log
for backend in x11 wayland; do
    wrapper=scripts/with_headless_x11.sh
    if [ "$backend" = wayland ]; then wrapper=scripts/with_headless_sway.sh; fi
    scripts/with_linux_test_fonts.sh "$wrapper" dbus-run-session -- \
        python3 scripts/check_linux_package_frame.py "$package" "/evidence/$backend.png" \
        > "/evidence/$backend-package.log" 2>&1
    cat "/evidence/$backend-package.log"
done
cmp /evidence/x11.png /evidence/wayland.png
echo 'PASS Ubuntu package: X11 and Wayland frame bytes match'
