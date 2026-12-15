#!/usr/bin/env bash
# scripts/check_docs_rs_build.sh — the docs.rs build of the published crates, on Linux.
#
# docs.rs builds without network, with DOCS_RS set: openapp-skia-bindings then
# builds no Skia and copies its bindings_docs.rs (the Linux archive's bindings)
# into place. This documents openapp-skia-safe as docs.rs does, a standalone
# package from its own manifest (it is not a workspace member) with the features
# of its [package.metadata.docs.rs] and no -D warnings, then the umbrella
# `openapp` with its defaults (which compiles every OpenApp crate it depends on
# against those bindings), in its own target directory, with no
# SKIA_BINARIES_URL. A crate that cannot compile there would have no docs.rs page.
#
# Exit code = the failing step's exit; never pipe this script through `tail`.
set -u
cd "$(dirname "$0")/.."
dir="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/openapp-docs-rs"
manifest=third_party/rust_skia_m158/skia-safe/Cargo.toml
features=$(python3 -c 'import sys,tomllib;print(",".join(tomllib.load(open(sys.argv[1],"rb"))["package"]["metadata"]["docs"]["rs"]["features"]))' "$manifest")
# No lockfile next to the copy: a fresh resolve, as docs.rs does (and no --locked).
env -u SKIA_BINARIES_URL -u RUSTDOCFLAGS DOCS_RS=1 CARGO_TARGET_DIR="$dir" \
    cargo doc --no-deps --manifest-path "$manifest" --features "$features"
rc=$?
if [ "$rc" -ne 0 ]; then
    echo "check_docs_rs_build: cargo doc of openapp-skia-safe (features $features) FAILED (exit $rc)" >&2
    exit "$rc"
fi
env -u SKIA_BINARIES_URL DOCS_RS=1 CARGO_TARGET_DIR="$dir" cargo doc --locked --no-deps -p openapp
rc=$?
if [ "$rc" -ne 0 ]; then
    echo "check_docs_rs_build: cargo doc -p openapp FAILED (exit $rc)" >&2
    exit "$rc"
fi
echo "check_docs_rs_build: OK (openapp-skia-safe, openapp)"
