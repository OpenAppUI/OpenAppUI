# scripts/lib/target_dir.sh — resolve the effective cargo target directory.
#
# Source this file, then call `openapp_target_dir`. It prints, in order:
#   1. `$CARGO_TARGET_DIR` when set (cargo's own precedence), else
#   2. the `target_directory` cargo itself reports (`cargo metadata`), which
#      honours a `[build] target-dir` from any cargo config (the user-level
#      `~/.cargo/config.toml` included), else
#   3. `<repo root>/target`.
# `openapp_configured_target_dir` prints (2)/(3) regardless of the environment.
#
# The repository's own `.cargo/config.toml` sets no target directory: a shared
# target for several checkouts belongs in the user-level cargo config.

openapp_configured_target_dir() {
    # What cargo would use with no CARGO_TARGET_DIR: a cargo config, else <root>/target.
    local root dir
    root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
    dir="$(cd "${root}" && env -u CARGO_TARGET_DIR cargo metadata --format-version 1 --no-deps 2>/dev/null \
        | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])' 2>/dev/null)" || dir=""
    printf '%s\n' "${dir:-${root}/target}"
}

openapp_target_dir() {
    if [ -n "${CARGO_TARGET_DIR:-}" ]; then
        printf '%s\n' "${CARGO_TARGET_DIR}"
    else
        openapp_configured_target_dir
    fi
}
