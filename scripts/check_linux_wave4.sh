#!/usr/bin/env bash
# Wave 4/P2 witnesses on the local host. No GitHub workflow is dispatched.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
output=${1:-"$repo/target/linux-wave4"}
mkdir -p "$output"
output=$(cd "$output" && pwd)
scripts/with_linux_test_fonts.sh cargo test -p openapp-platform-services \
    --test linux_live_services --features __test-support --locked > "$output/services.log" 2>&1
scripts/with_linux_test_fonts.sh cargo test -p openapp-widgets \
    --test behav_39 linux_input_backlog --locked -- --test-threads=1 > "$output/input.log" 2>&1
scripts/with_linux_test_fonts.sh cargo test -p disk-treemap --locked > "$output/scanner.log" 2>&1
cargo test -p openapp-net --test linux_native_ca --locked > "$output/tls.log" 2>&1
cargo build -p xtask --features probes -p hello-window --locked > "$output/build.log" 2>&1
# Workspace audits can rebuild target/debug/xtask without `probes` while this
# suite re-executes it. Keep this suite's feature-enabled executable immutable.
install -m 755 target/debug/xtask "$output/xtask"
for layout in us de; do
    scripts/with_linux_test_fonts.sh scripts/with_headless_x11.sh \
        dbus-run-session -- "$output/xtask" test-real-winit --layout="$layout" \
        > "$output/x11-$layout.log" 2>&1
done
scripts/with_linux_test_fonts.sh scripts/with_headless_weston.sh \
    dbus-run-session -- "$output/xtask" test-real-winit --linux-probe wayland_extensions \
    > "$output/wayland-extensions.log" 2>&1
# A real IBus daemon and XIM bridge are required; absence fails this gate.
scripts/with_linux_test_fonts.sh scripts/with_headless_x11.sh dbus-run-session -- \
    scripts/with_linux_ime.sh "$output/xtask" test-real-winit --linux-probe ime \
    > "$output/ibus.log" 2>&1
"$output/xtask" package-linux-deb --output "$output/package" > "$output/package.log" 2>&1
desktop-file-validate "$output/package/usr/share/applications/com.openapp.HelloWindow.desktop"
appstreamcli validate --no-net "$output/package/usr/share/metainfo/com.openapp.HelloWindow.metainfo.xml"
lintian "$output/package.deb" > "$output/lintian.log" 2>&1
printf 'Linux Wave 4/P2 automated witnesses PASS: %s\n' "$output"
