//! Integration test for the SCRIPTED file-dialog backend (G51 / card K4).
//!
//! The capture-only `MockFileDialogBackend` always returns `None` (user
//! cancel), which stops every "user picks a path" end-to-end gate
//! (`insert.image`, exports, Save As) dead at the dialog boundary. The
//! scripted responder closes that gap: a queue of
//! [`ScriptedDialogResponse`] entries is consumed front-to-back, one per
//! `open_file`/`save_file` call, so a test can drive the app THROUGH the
//! picker and assert on what it did with the returned path — while the
//! configs are STILL captured so filter/title assertions compose.
//!
//! Run via:
//!
//! ```bash
//! cargo test -p openapp-platform --features __test-mock-os
//! ```
//!
//! Without the feature the whole file is a no-op shim (the `__test_only`
//! module path is `cfg`-gated).

use openapp_platform::dialog::__test_only::{
    with_mock_backend_captures, with_scripted_backend, DialogKind, ScriptedDialogResponse,
};
use openapp_platform::FileDialog;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

/// The load-bearing witness: a script of `[Path(a), Cancel, Path(b)]` is
/// returned to three dialog invocations IN ORDER — `Some(a)`, `None`,
/// `Some(b)` — and all three configs are captured. Strict on the returned
/// values, so a responder that ignores the script and always cancels
/// (three `None`s) fails.
#[test]
fn scripted_backend_returns_paths_and_cancels_in_order() {
    let a = PathBuf::from("/tmp/scripted/a.txt");
    let b = PathBuf::from("/tmp/scripted/b.png");

    let mut returned: Vec<Option<PathBuf>> = Vec::new();
    let captures = with_scripted_backend(
        vec![
            ScriptedDialogResponse::Path(a.clone()),
            ScriptedDialogResponse::Cancel,
            ScriptedDialogResponse::Path(b.clone()),
        ],
        || {
            returned.push(FileDialog::new().title("open-first").open_file());
            returned.push(FileDialog::new().title("save-second").save_file());
            returned.push(FileDialog::new().title("open-third").open_file());
        },
    );

    // 1. Return values match the script POSITIONALLY. This is the arm that
    //    an always-cancel responder cannot green.
    assert_eq!(
        returned,
        vec![Some(a.clone()), None, Some(b.clone())],
        "scripted responses must be returned in queue order (Path, Cancel, Path)"
    );

    // 2. Every invocation is captured, in order, with the right config +
    //    open-vs-save discriminator — captures compose with scripted returns.
    assert_eq!(captures.len(), 3, "all three invocations must be captured");
    assert_eq!(captures[0].title.as_deref(), Some("open-first"));
    assert_eq!(captures[0].kind, DialogKind::Open);
    assert_eq!(captures[1].title.as_deref(), Some("save-second"));
    assert_eq!(captures[1].kind, DialogKind::Save);
    assert_eq!(captures[2].title.as_deref(), Some("open-third"));
    assert_eq!(captures[2].kind, DialogKind::Open);
}

/// An EXHAUSTED queue must PANIC loudly — a silent implicit cancel would
/// reintroduce the exact dialog-boundary blindness this card fixes. The
/// script holds one `Cancel`; the second dialog call drains past the end
/// and must panic with a legible, request-naming message.
#[test]
#[should_panic(expected = "scripted response queue is empty")]
fn scripted_backend_panics_when_queue_exhausted() {
    let _ = with_scripted_backend(vec![ScriptedDialogResponse::Cancel], || {
        // Consumes the single Cancel.
        let _ = FileDialog::new().open_file();
        // Queue empty — this second call must panic, not silently cancel.
        let _ = FileDialog::new().open_file();
    });
}

/// A panic INSIDE the scripted closure must still restore the previously
/// installed backend (RAII guard on unwind). Nested inside a capture-only
/// mock so the post-panic probe is HERMETIC — restoration is observed by a
/// dialog call that must hit the restored mock (returns `None`, captured),
/// never the leaked scripted backend (which would return the scripted path)
/// and never the real platform NSOpenPanel.
#[test]
fn scripted_backend_restores_previous_backend_after_panic() {
    let mut post_panic_return: Option<PathBuf> = Some(PathBuf::from("sentinel-unset"));

    let outer_captures = with_mock_backend_captures(|| {
        let panicked = catch_unwind(AssertUnwindSafe(|| {
            let _ = with_scripted_backend(
                vec![ScriptedDialogResponse::Path(PathBuf::from("/tmp/leak.txt"))],
                || {
                    panic!("intentional panic before consuming the scripted queue");
                },
            );
        }));
        assert!(panicked.is_err(), "the closure panic must propagate out");

        // If the scripted guard failed to restore, this call would hit the
        // leaked scripted backend and return Some("/tmp/leak.txt"). Restored,
        // it hits the outer capture-only mock: None, and one capture recorded.
        post_panic_return = FileDialog::new().title("after-panic").open_file();
    });

    assert_eq!(
        post_panic_return, None,
        "post-panic call must hit the restored mock (None), not the leaked scripted backend"
    );
    assert_eq!(
        outer_captures.len(),
        1,
        "only the post-panic call is captured — the scripted scope recorded nothing"
    );
    assert_eq!(outer_captures[0].title.as_deref(), Some("after-panic"));
    assert_eq!(outer_captures[0].kind, DialogKind::Open);
}
