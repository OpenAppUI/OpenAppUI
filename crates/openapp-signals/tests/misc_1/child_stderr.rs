//! Shared helper: run ONE test of this binary again in a child process and
//! return what it wrote to stderr.
//!
//! A framework stderr line is the observable of several witnesses here (a debug
//! build's loud path for a refused or lost request). libtest captures a test's
//! own output, so the witness re-runs itself as a child with `--nocapture` and
//! reads the child's real stderr. The child arm is selected by an environment
//! variable, so the parent never recurses.

use std::process::Command;

/// The child marker (read as a literal below; not a framework flag).
const CHILD_VAR: &str = "STDERR_WITNESS_CHILD";

/// `true` inside the child run.
pub fn in_child() -> bool {
    std::env::var("STDERR_WITNESS_CHILD").as_deref() == Ok("1")
}

/// Re-run the test named `test_path` (its path inside this binary, e.g.
/// `module::test_fn`) alone in a child process and return its stderr. Panics
/// when the child fails or runs anything but exactly that one test.
pub fn child_stderr(test_path: &str) -> String {
    let exe = std::env::current_exe().expect("the test binary path");
    let out = Command::new(exe)
        .args([test_path, "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD_VAR, "1")
        .output()
        .expect("spawn the child test run");
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        out.status.success(),
        "the child run of {test_path} failed\n--- stdout\n{stdout}\n--- stderr\n{stderr}"
    );
    assert!(
        stdout.contains("1 passed"),
        "the child run must execute exactly {test_path}\n--- stdout\n{stdout}"
    );
    stderr
}
