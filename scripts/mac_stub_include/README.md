# Freestanding stub headers for the Linux→macOS cross-CHECK

`scripts/mac_cross_check.sh` type-checks, lints and documents the workspace for
`aarch64-apple-darwin` from a Linux host with `cargo check` / `clippy` / `doc`
only. One dependency (`ring`, via `ureq` → `rustls`) has a build script that
compiles C with clang in darwin-target mode; without the macOS SDK the compile
dies on SDK headers. `TargetConditionals.h` here, plus the C-library stubs in
`scripts/win_stub_include/`, let that build script succeed for a check-only
run: nothing is ever linked.

NEVER use these for a real build or test — the script refuses every cargo
subcommand other than `check` / `clippy` / `doc` for exactly that reason. On a
Mac, `ring` builds natively against the real SDK and needs none of this.
