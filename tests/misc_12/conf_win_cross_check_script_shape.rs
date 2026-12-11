//! Windows-port Wave 0 (build-07): `scripts/win_cross_check.sh` is the
//! macOS-side instrument that proves the workspace still compiles for
//! `x86_64-pc-windows-msvc` — the ONLY such signal until the windows-latest CI
//! job (build-05) exists. Its usefulness rests on two properties that a careless
//! edit can silently remove, so this file pins them from the tree itself:
//!
//! 1. it is CHECK-ONLY by construction: the `ring` stub headers it exports would
//!    corrupt a real build, so the script must refuse every cargo subcommand
//!    other than `check` / `clippy` (behavioural arm below runs the script with
//!    `build` and expects the refusal exit code, no cargo involved);
//! 2. it exports the three environment variables the recipe depends on
//!    (`SKIA_BINARIES_URL`, `CFLAGS_x86_64_pc_windows_msvc`,
//!    `AR_x86_64_pc_windows_msvc`) and ships the stub include directory with the
//!    four headers plus the fake archiver.
//!
//! Plan: `docs/build/windows-port/INDEX.md` (Wave 0, build-07).

use std::path::{Path, PathBuf};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn script() -> PathBuf {
    workspace_root().join("scripts").join("win_cross_check.sh")
}

fn read(p: &Path) -> String {
    std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

#[test]
fn cross_check_script_exports_the_recipe_env_and_stub_dir() {
    let text = read(&script());
    for needle in [
        "SKIA_BINARIES_URL",
        "CFLAGS_x86_64_pc_windows_msvc",
        "AR_x86_64_pc_windows_msvc",
        "--target",
        "x86_64-pc-windows-msvc",
    ] {
        assert!(
            text.contains(needle),
            "win_cross_check.sh must mention `{needle}`"
        );
    }
    let stub = workspace_root().join("scripts").join("win_stub_include");
    for f in [
        "assert.h",
        "stdio.h",
        "stdlib.h",
        "string.h",
        "fakelib.sh",
        "README.md",
    ] {
        assert!(
            stub.join(f).is_file(),
            "missing stub file scripts/win_stub_include/{f}"
        );
    }
}

#[test]
fn cross_check_script_never_invokes_a_linking_cargo_subcommand() {
    let text = read(&script());
    for forbidden in [
        "cargo build",
        "cargo test",
        "cargo run",
        "cargo nextest",
        "cargo bench",
    ] {
        assert!(
            !text.contains(forbidden),
            "win_cross_check.sh must stay check-only; found `{forbidden}`"
        );
    }
}

/// Behavioural arm: the refusal is enforced at runtime, not only documented.
/// Runs the script with a forbidden subcommand; it must exit 2 BEFORE touching
/// cargo (no target dir traffic, sub-second).
#[cfg(unix)]
#[test]
fn cross_check_script_refuses_build_at_runtime() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;
    let mode = std::fs::metadata(script())
        .expect("script metadata")
        .permissions()
        .mode();
    assert!(
        mode & 0o111 != 0,
        "scripts/win_cross_check.sh must be executable (mode {mode:o})"
    );
    let out = Command::new("bash")
        .arg(script())
        .arg("build")
        .output()
        .expect("spawn bash");
    assert_eq!(
        out.status.code(),
        Some(2),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("check-only"),
        "refusal message must say why: {err}"
    );
}
