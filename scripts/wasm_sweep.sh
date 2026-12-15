#!/usr/bin/env bash
# WASM compile-parity sweep (campaign 2026-07-20/21).
#
# Checks every workspace crate against `wasm32-unknown-unknown` with the arm
# that crate's parity contract prescribes:
#   - DEFAULT  — the crate's default features compile on wasm as-is.
#   - NODEFAULT — the crate has a default-on NATIVE feature (skia / tokio /
#     layout-ctx / bidi / ureq / fs-watch …) whose off-switch lives at the
#     WORKSPACE dependency spec; the wasm arm is `--no-default-features`.
#
# The sweep uses an ISOLATED target dir (target-wasm-sweep/) so it never
# contends with (or poisons) the shared native target's lock, and so the
# wasm cache stays warm between runs.
#
# Exit: non-zero if ANY crate fails its arm — wire as a CI gate.
set -u

cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target-wasm-sweep}"
TARGET=wasm32-unknown-unknown

if ! rustup target list --installed | grep -q "$TARGET"; then
    echo "error: rustup target $TARGET is not installed (rustup target add $TARGET)" >&2
    exit 2
fi

# crate<TAB>arm. Keep in sync with the campaign scoreboard in
# docs/WEB_PORT.md — a crate moving arms is a contract change.
CRATES="
openapp-geo	DEFAULT
openapp-trace	DEFAULT
openapp-signals	DEFAULT
openapp-model	DEFAULT
openapp-model-derive	DEFAULT
openapp-i18n-macros	DEFAULT
openapp-macros	DEFAULT
openapp-style	DEFAULT
openapp-a11y	DEFAULT
openapp-icons	DEFAULT
openapp-paint	DEFAULT
openapp-devtools	DEFAULT
openapp-layout	DEFAULT
openapp-async	NODEFAULT
openapp-net	NODEFAULT
openapp-i18n	NODEFAULT
openapp-platform	NODEFAULT
openapp-platform-services	NODEFAULT
openapp-widget	NODEFAULT
openapp-scene	NODEFAULT
openapp-text	NODEFAULT
openapp-widgets	NODEFAULT
openapp	NODEFAULT
"

fail=0
pass=0
while IFS=$'\t' read -r crate arm; do
    [ -z "$crate" ] && continue
    case "$arm" in
        DEFAULT)   flags="" ;;
        NODEFAULT) flags="--no-default-features" ;;
        *) echo "bad arm '$arm' for $crate" >&2; exit 2 ;;
    esac
    if cargo check -p "$crate" --target "$TARGET" $flags >/dev/null 2>&1; then
        echo "OK   $crate ($arm)"
        pass=$((pass + 1))
    else
        echo "FAIL $crate ($arm)"
        # Re-run loudly so the CI log carries the errors.
        cargo check -p "$crate" --target "$TARGET" $flags 2>&1 | tail -40
        fail=$((fail + 1))
    fi
done <<EOF
$CRATES
EOF

echo "wasm sweep: $pass passed, $fail failed"
[ "$fail" -eq 0 ]
