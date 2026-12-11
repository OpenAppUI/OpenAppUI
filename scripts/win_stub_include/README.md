# Freestanding stub headers for the macOS→Windows cross-CHECK

`scripts/win_cross_check.sh` compiles the workspace for `x86_64-pc-windows-msvc`
from a macOS host with `cargo check` / `cargo clippy` only. One dependency
(`ring`, via `ureq` → `rustls`) has a build script that compiles C with the
host clang in `--target=x86_64-pc-windows-msvc` mode; without an MSVC SDK the
compile dies on `#include <assert.h>`. These four headers plus the fake
archiver let that build script SUCCEED for a check-only run: the objects are
never linked (`fakelib.sh` writes an empty archive at `-out:PATH`).

`windows.h` is for `stacker`, whose build script compiles one C file that calls
`GetCurrentFiber`; the stub declares that function and nothing else.

They are a cross-host convenience and nothing else. NEVER use them for a real
build or test — the script refuses any cargo subcommand other than `check` /
`clippy` for exactly that reason. On a real Windows box `ring` builds natively
with `cl.exe` and needs neither NASM nor these files (its packaged build uses
pregenerated objects).
