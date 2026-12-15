#!/usr/bin/env bash
# Local portal printing, parent lifetime, and responsive UI. No GitHub CI.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
cd "$repo"
output=${1:-"$repo/target/linux-print"}
mkdir -p "$output"
output=$(cd "$output" && pwd)
scripts/with_linux_test_fonts.sh cargo test -p openapp-platform-services \
    --test linux_live_services --locked > "$output/services.log" 2>&1
cargo test -p openapp-platform-services --test linux_print_native \
    --features __test-support --locked --no-run --message-format json \
    > "$output/build.jsonl" 2> "$output/build.log"
binary=$(python3 - "$output/build.jsonl" <<'PY'
import json, sys
paths = [event["executable"] for line in open(sys.argv[1])
         if (event := json.loads(line)).get("reason") == "compiler-artifact"
         and event.get("target", {}).get("name") == "linux_print_native"
         and event.get("executable")]
assert len(paths) == 1, paths
print(paths[0])
PY
)
wayland=${OPENAPP_PRINT_WAYLAND_WRAPPER:-"$repo/scripts/with_headless_weston.sh"}
for backend in x11 wayland; do
    wrapper="$repo/scripts/with_headless_x11.sh"
    if [ "$backend" = wayland ]; then wrapper="$wayland"; fi
    scripts/with_linux_test_fonts.sh "$wrapper" dbus-run-session -- \
        env OPENAPP_LIVE_PRINT=1 timeout 20s "$binary" > "$output/$backend.log" 2>&1
    rg 'PASS responsive native printing' "$output/$backend.log"
done
printf 'Linux native printing PASS: %s\n' "$output"
