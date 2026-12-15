//! RED witness — `Selection::click(usize::MAX)` **aborts the process**.
//!
//! `click` takes a plain `usize` and documents no precondition and no panic.
//! `BitSet::insert` resizes its backing `Vec<u64>` to `idx / 64 + 1` words, so
//! `click(usize::MAX)` requests 2_305_843_009_213_693_952 bytes. That is below
//! `isize::MAX`, so `Vec` does NOT take the `capacity_overflow` panic path — it
//! attempts the allocation, `malloc` fails, and `handle_alloc_error` **aborts**:
//!
//! ```text
//! memory allocation of 2305843009213693952 bytes failed
//! ```
//!
//! An abort is strictly worse than a panic: `catch_unwind` cannot contain it, no
//! `Drop` runs, and the whole app dies. Since `Selection` is a plain value type
//! with no index-domain validation and no reference to a model, any caller
//! arithmetic that produces a wild `usize` (an underflowed `row - 1`, a hit-test
//! result against a stale viewport) kills the process rather than mis-selecting.
//!
//! The witness runs in a re-exec'd child so the abort cannot take the suite with
//! it, and asserts the child exits cleanly.

use std::process::{Command, Stdio};

use openapp_model::{Selection, SelectionMode};

/// The child half. Only runs when `OA_SELECTION_ABORT_PROBE` is set, so a normal
/// suite run treats it as a no-op.
#[test]
fn abort_probe_child() {
    // w6-11: the one boolean parser, not a presence check (unset or "0" → not the child).
    if !openapp_env::env_flag("OA_SELECTION_ABORT_PROBE", openapp_env::Default::Off) {
        return;
    }
    let mut sel: Selection<usize> = Selection::new(SelectionMode::Multiple);
    sel.click(usize::MAX);
    println!("SURVIVED len={}", sel.len());
}

/// **RED.** `click(usize::MAX)` must not abort the process.
#[test]
fn click_at_usize_max_must_not_abort_the_process() {
    let exe = std::env::current_exe().expect("current_exe");
    let out = Command::new(exe)
        .args(["abort_probe_child", "--exact", "--nocapture"])
        .env("OA_SELECTION_ABORT_PROBE", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("spawn child probe");

    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    println!(
        "child status = {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );

    assert!(
        !stderr.contains("memory allocation of"),
        "Selection::click(usize::MAX) requested an astronomical allocation and \
         aborted; `click` takes a plain usize and documents no precondition. \
         child stderr:\n{stderr}"
    );
    assert!(
        out.status.success(),
        "the child died on Selection::click(usize::MAX) (status {:?}); an \
         out-of-domain position must be rejected or bounded, never an abort",
        out.status
    );
}
