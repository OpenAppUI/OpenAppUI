#!/usr/bin/env bash
# Private-bus protocols plus native X11/Wayland integration; no GitHub CI.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
output=${1:-"$repo/target/linux-native-services"}
mkdir -p "$output"
output=$(cd "$output" && pwd)
python3 - "$output" <<'PY'
import json, pathlib, subprocess, sys
output = pathlib.Path(sys.argv[1])
metadata = subprocess.check_output([
    "cargo", "metadata", "--format-version", "1", "--locked",
    "--filter-platform", "x86_64-unknown-linux-gnu"], text=True)
(output / "dependencies.json").write_text(metadata)
packages = json.loads(metadata)["packages"]
for name, expected in [("accesskit_consumer", "0.37.0"), ("accesskit_unix", "0.22.0"),
                       ("accesskit_atspi_common", "0.19.0")]:
    versions = {p["version"] for p in packages if p["name"] == name}
    assert versions == {expected}, (name, versions)
assert len({p["version"] for p in packages if p["name"] == "zbus"}) == 1
for package in ["openapp-widget", "openapp-platform-services"]:
    tree = subprocess.check_output([
        "cargo", "tree", "-p", package, "--target", "x86_64-unknown-linux-gnu",
        "--no-default-features", "-e", "normal", "--locked", "--prefix", "none"], text=True)
    assert not any(line.startswith(("tokio v", "gtk v", "gtk-sys v", "libdbus-sys v"))
                   for line in tree.splitlines()), package
print("Linux service dependency pins/executor PASS")
PY
scripts/with_linux_test_fonts.sh cargo test -p openapp-platform \
    --test linux_clipboard --test linux_file_dialog --locked > "$output/platform.log" 2>&1
scripts/with_linux_test_fonts.sh cargo test -p openapp-platform-services \
    --test seam_skia_linux_native_services --test linux_live_services \
    --features __test-support --locked > "$output/services.log" 2>&1
cargo test -p openapp-widgets --test linux_atspi_native --features __test-support \
    --locked --no-run --message-format json > "$output/atspi-build.jsonl"
cargo test -p openapp-platform --test linux_file_dialog_native --features __test-support \
    --locked --no-run --message-format json > "$output/dialog-build.jsonl"
binary() {
    python3 - "$1" "$2" <<'PY'
import json, sys
paths = [e["executable"] for line in open(sys.argv[1])
         if (e := json.loads(line)).get("reason") == "compiler-artifact"
         and e.get("target", {}).get("name") == sys.argv[2]
         and e.get("executable")]
assert len(paths) == 1, paths
print(paths[0])
PY
}
atspi=$(binary "$output/atspi-build.jsonl" linux_atspi_native)
dialog=$(binary "$output/dialog-build.jsonl" linux_file_dialog_native)
export OPENAPP_LIVE_ATSPI=1 OPENAPP_LIVE_DIALOG=1
for backend in x11 wayland; do
    wrapper="$repo/scripts/with_headless_x11.sh"
    if [ "$backend" = wayland ]; then
        wrapper="$repo/scripts/with_headless_weston.sh"
        export OPENAPP_WESTON_SHELL=${OPENAPP_WESTON_SHELL:-desktop-shell.so}
        export OPENAPP_WESTON_WIDTH=${OPENAPP_WESTON_WIDTH:-1920}
        export OPENAPP_WESTON_HEIGHT=${OPENAPP_WESTON_HEIGHT:-1200}
    fi
    for scale in 1 2; do
        export OPENAPP_EXPECT_SCALE=$scale WINIT_X11_SCALE_FACTOR=$scale OPENAPP_WESTON_SCALE=$scale
        for probe in atspi dialog; do
            executable="$atspi"
            if [ "$probe" = dialog ]; then executable="$dialog"; fi
            "$repo/scripts/with_linux_test_fonts.sh" "$wrapper" \
                dbus-run-session -- timeout 30s "$executable" > "$output/$backend-$scale-$probe.log" 2>&1
            rg 'PASS|parent export' "$output/$backend-$scale-$probe.log"
        done
    done
done
printf 'Linux native services gates PASS: %s\n' "$output"
