//! §3.10 CONFORMANCE — Seam-map rows 83 (K1) + 85 (K3): error propagation
//! across the `openapp-platform` boundary as a typed [`PlatformError`].
//!
//! NORMATIVE SOURCE: docs/ARCHITECTURE.md §3.10 "Seam map (v0.1)".
//!
//! These are CONFORMANCE tests for the DOC-CLAIMED producer→consumer
//! contract, NOT a rubber-stamp of current code. They assert the exact
//! cross-crate contract the seam matrix binds:
//!
//!   Row 83 (K1): "Public `Clipboard::set_text` → `Result<(),
//!   PlatformError>`; every `PlatformError` variant constructible at
//!   the boundary ... `std::error::Error` trait implemented (boxable as
//!   `Box<dyn Error>`); chain propagates through user
//!   `fn() -> Result<_, PlatformError>` via `?` operator."
//!
//!   Row 85 (K3): "`WindowHandle::open(config)` from thread without
//!   runtime dispatcher returns `RuntimeNotStarted`; ... Both paths
//!   return typed `Err(PlatformError::*)` cleanly through the boundary
//!   (no panic, no foreign-type leakage)."
//!
//! Each test asserts a real behavioral consequence of the contract, so
//! a future maker who (a) changes `set_text` to panic-on-error, (b)
//! drops the `std::error::Error` impl, or (c) removes the
//! `RuntimeNotStarted` guard would turn the relevant test RED.
//!
//! Crate boundary crossed: this file lives in the workspace-root cross-
//! crate test host (`openapp-workspace-tests`) and consumes the
//! `openapp-platform` public surface — the seam matrix files these at
//! `tests/seam_error_propagation_k{1,3}_*.rs` precisely because they
//! cross the platform-crate boundary.

use openapp_platform::clipboard::{with_mock_backend, Clipboard};
use openapp_platform::error::PlatformError;
use openapp_platform::{WindowConfig, WindowHandle};

/// K1 sub-contract 1 — DOC FEATURE: "Public `Clipboard::set_text` →
/// `Result<(), PlatformError>`". The producer surface returns a typed
/// `Result` (NOT panic-on-error), and the happy path round-trips
/// through the mock backend.
///
/// CONFORMANT → GREEN. The signature at `clipboard.rs:58` is
/// `pub fn set_text(text: &str) -> Result<(), PlatformError>`.
#[test]
fn k1_clipboard_set_text_returns_result_not_panic() {
    with_mock_backend(|| {
        // The producer returns a Result that the consumer can `?` on.
        let outcome: Result<(), PlatformError> = Clipboard::set_text("conf-s3-3-10");
        assert!(
            outcome.is_ok(),
            "ARCH §3.10 row 83 (K1): Clipboard::set_text MUST return Ok \
             on the mock backend happy path (Result-typed, not panic). Got {outcome:?}"
        );
        // Consumer reads it back across the same boundary.
        assert_eq!(
            Clipboard::get_text().as_deref(),
            Some("conf-s3-3-10"),
            "ARCH §3.10 row 83 (K1): get_text MUST surface the value set_text wrote"
        );
    });
}

/// K1 sub-contract 2 — DOC FEATURE: "`std::error::Error` trait
/// implemented (boxable as `Box<dyn Error>`); `Debug + Display + Send`
/// trait bounds". Pin the trait-object coercion + the canonical
/// Display token for each variant the public surface can produce.
///
/// CONFORMANT → GREEN. `impl std::error::Error for PlatformError` at
/// `error.rs:174`; Display arms at `error.rs:131-171`.
#[test]
fn k1_platform_error_is_boxable_std_error_with_canonical_display_tokens() {
    // Boxability witness: the chain must coerce into `Box<dyn Error>`.
    let boxed: Box<dyn std::error::Error> = Box::new(PlatformError::ClipboardAccess {
        message: "boundary-converted".to_string(),
    });
    assert!(
        format!("{boxed}").contains("clipboard"),
        "ARCH §3.10 row 83 (K1): boxed PlatformError Display MUST carry the \
         canonical `clipboard` routing token. Got `{boxed}`"
    );

    // Per-variant canonical-token contract (row 83: tokens "clipboard"
    // / "window" / "runtime" / "chrome" / "capability" / "menu" / "file
    // dialog"). A variant whose Display drops its token would break
    // log-routing — assert the token reaches the rendered string.
    let cases: &[(PlatformError, &str)] = &[
        (
            PlatformError::ClipboardAccess {
                message: "m".into(),
            },
            "clipboard",
        ),
        (
            PlatformError::WindowCreation {
                backend: "appkit",
                message: "m".into(),
            },
            "window",
        ),
        (
            PlatformError::RuntimeNotStarted {
                message: "m".into(),
            },
            "runtime",
        ),
        (
            PlatformError::InvalidChrome {
                message: "m".into(),
            },
            "chrome",
        ),
        (
            PlatformError::FileDialog {
                message: "m".into(),
            },
            "file dialog",
        ),
        (
            PlatformError::MenuCreation {
                message: "m".into(),
            },
            "menu",
        ),
    ];
    for (err, token) in cases {
        let rendered = format!("{err}");
        assert!(
            rendered.contains(token),
            "ARCH §3.10 row 83 (K1): Display for {err:?} MUST contain the \
             canonical token `{token}` for log routing. Got `{rendered}`"
        );
        assert!(
            !rendered.is_empty(),
            "ARCH §3.10 row 83 (K1): every PlatformError Display MUST be non-empty"
        );
    }
}

/// K1 sub-contract 3 — DOC FEATURE: "chain propagates through user
/// `fn() -> Result<_, PlatformError>` via `?` operator". Witness the
/// `?`-propagation across the boundary in a user-shaped function.
///
/// CONFORMANT → GREEN.
#[test]
fn k1_platform_error_propagates_through_question_mark() {
    fn user_op() -> Result<(), PlatformError> {
        // A real boundary call `?`-propagates; if it returned a foreign
        // error type this would not compile.
        with_mock_backend(|| Clipboard::set_text("via-?"))?;
        Ok(())
    }
    assert!(
        user_op().is_ok(),
        "ARCH §3.10 row 83 (K1): PlatformError MUST `?`-propagate through a \
         user fn() -> Result<_, PlatformError>"
    );
}

/// K3 — DOC FEATURE (row 85): "`WindowHandle::open(config)` from thread
/// without runtime dispatcher ... returns `RuntimeNotStarted`. Both
/// paths return typed `Err(PlatformError::*)` cleanly through the
/// boundary (no panic, no foreign-type leakage)."
///
/// This test runs on a fresh thread WITHOUT any installed dispatcher,
/// so the contract demands `Err(RuntimeNotStarted)` — a typed boundary
/// error, never a panic.
///
/// CONFORMANT → GREEN. `WindowHandle::open` at `window.rs:549` returns
/// `Result<WindowHandle, PlatformError>`.
#[test]
fn k3_window_open_without_dispatcher_returns_typed_runtime_not_started() {
    // This test thread has NO production dispatcher bound (the test-
    // support installer is thread-local and we never install it here),
    // so the contract demands Err(RuntimeNotStarted) — a typed boundary
    // error, never a panic. `WindowHandle` is !Send and !Debug, so we
    // inspect the Result by ref on this thread without crossing a thread
    // boundary or Debug-formatting the Ok payload.
    let result = WindowHandle::open(WindowConfig::default());
    match &result {
        Err(PlatformError::RuntimeNotStarted { message }) => {
            assert!(
                !message.is_empty(),
                "ARCH §3.10 row 85 (K3): RuntimeNotStarted MUST carry a non-empty diagnostic"
            );
        }
        Err(other) => panic!(
            "ARCH §3.10 row 85 (K3): WindowHandle::open with no dispatcher MUST return \
             Err(PlatformError::RuntimeNotStarted), got Err({other:?})"
        ),
        Ok(_) => panic!(
            "ARCH §3.10 row 85 (K3): WindowHandle::open with no dispatcher MUST return \
             Err(PlatformError::RuntimeNotStarted), got Ok(WindowHandle)"
        ),
    }
}
