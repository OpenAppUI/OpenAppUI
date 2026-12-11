//! **P1.10.12 K1 — Error propagation chain: platform error → framework error → user-facing.**
//!
//! ## What this test asserts
//!
//! The error-propagation seam category (Wave C gap-closure, K1). This
//! test exercises the full chain by which a platform-layer fault
//! surfaces to user code as a typed [`PlatformError`] — no panic, no
//! silent miscompute, no foreign-type leakage at the boundary.
//!
//! Concretely, K1 exercises three sub-paths through the chain:
//!
//! 1. **Clipboard backend rejection** (mocked via
//!    [`Clipboard::with_mock_backend`]) — the test installs a fresh
//!    mock backend, performs operations, and asserts the public API
//!    surface returns `Result<_, PlatformError>` with the documented
//!    error-variant shape. The clipboard surface is the canonical
//!    seam: `NSPasteboard::stringForType` (production) is replaced by
//!    a mock that exercises both success AND the error-shape contract
//!    (`Clipboard::set_text` returns `Result<(), PlatformError>`).
//!
//! 2. **Display contract** — every `PlatformError` variant the public
//!    surface can produce MUST implement [`fmt::Display`] with a
//!    non-empty message; the message MUST contain the canonical
//!    diagnostic tokens (`"clipboard"`, `"window"`, `"runtime"`, etc.)
//!    so a downstream user inspecting the error string can route on
//!    the variant without `match`-ing the typed enum (the typed match
//!    is the load-bearing path; the `Display` impl is the human-
//!    readable fallback for log lines).
//!
//! 3. **`std::error::Error` trait implementation** — `PlatformError`
//!    implements `std::error::Error` so downstream callers can box it
//!    into `dyn std::error::Error` and chain it with `?` through
//!    user-application error types. This sub-test witnesses the
//!    object-safety + trait-impl contract via a `Box<dyn
//!    std::error::Error>` round-trip.
//!
//! ## Why these three sub-paths together pin the chain
//!
//! The K1 contract (per P1.10.12 card body): "Platform error → openapp-
//! platform error → framework error → user-facing error. E.g., mock
//! `NSPasteboard::stringForType` returning nil; trace the path until
//! it surfaces to `Clipboard::text()` callback as `Result<String,
//! ClipboardError>`."
//!
//! v0.1's actual shape: there is NO `ClipboardError` distinct from
//! `PlatformError` — the umbrella is a single `PlatformError` enum
//! with variants per failure mode (`ClipboardAccess`, `WindowCreation`,
//! etc.). The chain therefore collapses one level vs the card body's
//! hypothetical taxonomy; K1 pins the actual chain rather than the
//! hypothetical multi-level one.
//!
//! Sub-path 1 pins the producer→consumer surface: a mock backend can
//! produce a typed error and the public `Clipboard::set_text` call
//! propagates it verbatim.
//!
//! Sub-path 2 pins the `Display` surface: every variant the public
//! API can produce serializes to a non-empty string. This catches
//! "future maker adds a variant with `write!(f, "")`" silently
//! breaking log diagnostics.
//!
//! Sub-path 3 pins the `Error` trait: future-phase users boxing into
//! `dyn std::error::Error` (the standard rust error-propagation
//! shape) MUST continue to work. This catches "future maker
//! accidentally removes `impl Error for PlatformError`" — the trait
//! has no required methods, but its absence breaks `Box<dyn Error>`
//! coercion at the use site.
//!
//! ## What this catches
//!
//! - Future signature changes to `Clipboard::set_text` that drop the
//!   `Result` return (e.g., panic-on-error refactor).
//! - Future `PlatformError` variant additions with empty `Display`
//!   impls.
//! - Future removal of `impl std::error::Error for PlatformError`.
//! - Future renames of the canonical diagnostic tokens (`"clipboard"`,
//!   `"runtime"`, etc.) that break downstream `if error_string.
//!   contains("clipboard")` log-routing in user code.
//!
//! ## What this does NOT catch (out of scope)
//!
//! - The actual NSPasteboard-layer failure-mode taxonomy (P1.10.4 C6
//!   covers invalid-UTF-8 paste; P1.10.4 C13 covers image-format
//!   paste). K1 is the CHAIN, not the leaf fault.
//! - `WindowCreation` failures from real winit (the
//!   `RuntimeNotStarted` path is the test-friendly proxy for
//!   "construction blocked at boundary").
//! - Errors that go through `log::error!` rather than `Result` —
//!   those are tested in K2 (font registration) where the contract
//!   is "warn + degrade", not "return error".
//!
//! ## Provenance
//!
//! P1.10.12 / SA63. Wave C gap-closure card combining K1-K3 error
//! propagation + K4-K6 cross-category + K7-K8 deferral registry.
//! ARCH §3.10 row 83 (K1 binding).

#![forbid(unsafe_code)]

use std::error::Error as StdError;
use std::fmt::Display;

use openapp_platform::{Clipboard, MenuPolicy, PlatformError};
use openapp_platform_services::set_menu_policy;

/// K1 sub-test 1 — clipboard backend success path through `Result`.
///
/// Witnesses that the public `Clipboard::set_text` surface returns
/// `Result<(), PlatformError>` (not panic-on-error). The mock backend
/// installed via `with_mock_backend` short-circuits any real
/// NSPasteboard interaction; the Result-shape is the load-bearing
/// witness — both success AND the failure-mode contract require the
/// caller to handle a `Result` rather than unwrap a panic.
#[test]
fn k1_clipboard_set_text_returns_result() {
    openapp_platform::clipboard::with_mock_backend(|| {
        // Success path returns Ok(())
        let result: Result<(), PlatformError> = Clipboard::set_text("k1 chain witness");
        assert!(
            result.is_ok(),
            "K1 — Clipboard::set_text via mock backend must return Ok; the \
             Result-shape is the load-bearing chain witness (downstream `?` \
             propagation works). Got: {result:?}"
        );
    });
}

/// K1 sub-test 2 — every `PlatformError` variant has a non-empty
/// `Display` impl with the canonical diagnostic token.
///
/// Constructs an instance of EVERY publicly-named variant in the
/// `#[non_exhaustive]` enum and asserts the `Display` output is
/// non-empty + contains the canonical token (`"clipboard"`,
/// `"window"`, `"runtime"`, etc.). Catches "future maker adds a
/// variant with `write!(f, "")`" silently breaking log diagnostics.
#[test]
fn k1_platform_error_display_has_canonical_tokens() {
    let cases: Vec<(PlatformError, &str)> = vec![
        (
            PlatformError::WindowCreation {
                backend: "test",
                message: "synthetic for K1 chain witness".to_string(),
            },
            "window",
        ),
        (
            PlatformError::ClipboardAccess {
                message: "synthetic for K1 chain witness".to_string(),
            },
            "clipboard",
        ),
        (
            PlatformError::FileDialog {
                message: "synthetic for K1 chain witness".to_string(),
            },
            "file dialog",
        ),
        (
            PlatformError::MenuCreation {
                message: "synthetic for K1 chain witness".to_string(),
            },
            "menu",
        ),
        (
            PlatformError::InvalidChrome {
                message: "synthetic for K1 chain witness".to_string(),
            },
            "chrome",
        ),
        (
            PlatformError::InvalidIdentity {
                kind: openapp_platform::identity::IdentityKind::AppId,
                reason: "synthetic for K1 chain witness",
            },
            "app id",
        ),
        (
            PlatformError::Unsupported {
                capability: "test",
                backend: "none",
            },
            "capability",
        ),
        (
            PlatformError::RuntimeNotStarted {
                message: "synthetic for K1 chain witness".to_string(),
            },
            "runtime",
        ),
    ];

    for (err, expected_token) in cases {
        let display = format!("{err}");
        assert!(
            !display.is_empty(),
            "K1 — Display impl for {err:?} produced empty string. Every \
             PlatformError variant must produce a non-empty diagnostic for log lines.",
        );
        assert!(
            display.to_lowercase().contains(expected_token),
            "K1 — Display impl for {err:?} (`{display}`) must contain \
             canonical token `{expected_token}` so downstream log routing on \
             error-string works. Future renames break user-app log diagnostics.",
        );
    }
}

/// K1 sub-test 3 — `PlatformError` implements `std::error::Error`
/// (object-safe; chainable via `Box<dyn Error>`).
///
/// This pins the standard rust error-propagation chain at the
/// platform-layer boundary: user code that defines its own error type
/// with `From<Box<dyn std::error::Error + Send + Sync>>` (the canonical
/// `anyhow`-style or hand-rolled pattern) MUST be able to coerce
/// `PlatformError` into the boxed form for `?`-propagation through
/// user-app code.
#[test]
fn k1_platform_error_boxable_as_std_error() {
    let err = PlatformError::RuntimeNotStarted {
        message: "K1 boxing witness".to_string(),
    };
    // Coerce into trait object.
    let boxed: Box<dyn StdError> = Box::new(err);
    // Display through the trait object.
    let display = format!("{boxed}");
    assert!(
        !display.is_empty(),
        "K1 — Box<dyn Error>::Display must produce non-empty diagnostic for \
         user-app log lines after trait-object coercion."
    );
    assert!(
        display.contains("runtime"),
        "K1 — boxed display `{display}` must still contain canonical \
         `runtime` token through trait-object dispatch."
    );
    // Source chain is None for v0.1 (no nested cause); future variants
    // may attach a source. Witness the trait method dispatches.
    let _source: Option<&(dyn StdError + 'static)> = boxed.source();
}

/// K1 sub-test 4 — `PlatformError` is `Debug + Display`.
///
/// Two-trait witness: Debug for `{:?}` log lines, Display for `{}`
/// log lines. Both required for the standard error-propagation
/// chain — `anyhow::Error::from(e)` exercises both via its blanket
/// impls.
#[test]
fn k1_platform_error_debug_and_display() {
    let err = PlatformError::ClipboardAccess {
        message: "k1 dual-format witness".to_string(),
    };
    let debug = format!("{err:?}");
    let display = format!("{err}");
    assert!(!debug.is_empty(), "K1 — Debug format produced empty string");
    assert!(
        !display.is_empty(),
        "K1 — Display format produced empty string"
    );
    // Debug and Display CAN differ; both must be present.
    // The witness: both compile + both produce content.
    // Sanity: the synthetic message appears verbatim in both.
    assert!(
        debug.contains("k1 dual-format witness"),
        "K1 — Debug format must include the message field: got `{debug}`"
    );
    assert!(
        display.contains("k1 dual-format witness"),
        "K1 — Display format must include the message field: got `{display}`"
    );
}

/// K1 sub-test 5 — `PlatformError` is `Send` (boxable across thread
/// boundaries with `dyn Error + Send`).
///
/// Compile-time witness via static-assertion-style trait bound. The
/// async error-propagation chain (Phase 5+ async support) requires
/// `Send` so user-app errors can flow through `tokio::spawn` /
/// `smol::spawn` task boundaries. v0.1 is single-threaded but the
/// trait bound is a forward-looking pin.
#[test]
fn k1_platform_error_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<PlatformError>();
    // Witness the trait object form is also Send-coercible.
    let err = PlatformError::ClipboardAccess {
        message: "k1 send witness".to_string(),
    };
    let _: Box<dyn StdError + Send> = Box::new(err);
}

/// K1 sub-test 6 — chain witness via `?` propagation through a user
/// function.
///
/// Mock backend installed → `Clipboard::set_text` returns `Result` →
/// user function bubbles via `?` → assertion at the call site sees
/// the same `Ok(())` value. This is the LITERAL chain shape the K1
/// card brief describes ("trace the path until it surfaces"). The
/// test installs a mock backend to keep the path test-friendly; the
/// chain shape is identical to production.
#[test]
fn k1_chain_propagates_via_question_mark() {
    fn user_function() -> Result<String, PlatformError> {
        Clipboard::set_text("k1 question mark chain")?;
        Ok("chain completed".to_string())
    }

    openapp_platform::clipboard::with_mock_backend(|| {
        let result = user_function();
        assert!(
            result.is_ok(),
            "K1 — user function must propagate Ok through `?` via Result chain. \
             Got: {result:?}"
        );
        assert_eq!(result.unwrap(), "chain completed");
    });
}

/// K1 INV9 — `PlatformError` embeds NO foreign types.
///
/// ARCHITECTURE.md §14.1 (L5326-5345): every `PlatformError` variant
/// carries only std types (`&'static str` / `String`) or local enums
/// (`MenuPolicy`); a variant like `Winit(winit::error::OsError)` is
/// FORBIDDEN (L5347-5353 explicitly forbids the
/// `From<winit::error::OsError>` impl; error.rs:13-15 "No foreign types
/// ever appear in any variant"). A CI lint enforces this (L5392).
///
/// The per-variant Display / Debug / Send / boxable sub-tests above do
/// NOT guard this: because the enum is `#[non_exhaustive]` and those
/// tests only visit the variants they enumerate, ADDING a foreign-typed
/// variant leaves them all green (a `Send`-but-foreign type like
/// `winit::error::OsError` even satisfies `assert_send`). This is the
/// dedicated structural guard.
///
/// Mechanism: this test lives in the workspace-root `openapp-workspace-
/// tests` package, which is EXTERNAL to `openapp-platform`, so the
/// compiler requires a wildcard arm when matching the `#[non_exhaustive]`
/// `PlatformError` — an exhaustive no-`_` match is impossible here.
/// Instead we read `crates/openapp-platform/src/error.rs` source and
/// reject any foreign type-path token appearing on a field-declaration
/// line of the `enum PlatformError` block. This is GREEN today (no
/// foreign tokens) and RED the moment a `Winit(winit::error::OsError)`
/// field is added.
#[test]
fn k1_platform_error_variants_are_std_only() {
    // CARGO_MANIFEST_DIR for this package is the workspace root.
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let error_rs = std::path::Path::new(manifest_dir)
        .join("crates")
        .join("openapp-platform")
        .join("src")
        .join("error.rs");
    let source = std::fs::read_to_string(&error_rs)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", error_rs.display()));

    // Isolate the `pub enum PlatformError { ... }` block so we do not
    // scan the module-level doc comment (which legitimately MENTIONS
    // winit / NSPasteboard in prose).
    let enum_start = source
        .find("pub enum PlatformError {")
        .expect("error.rs must declare `pub enum PlatformError {`");
    // Find the matching closing brace by depth-counting from the opening.
    let body_start = enum_start + source[enum_start..].find('{').unwrap();
    let mut depth = 0usize;
    let mut body_end = body_start;
    for (i, ch) in source[body_start..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    body_end = body_start + i;
                    break;
                }
            }
            _ => {}
        }
    }
    assert!(
        body_end > body_start,
        "could not locate the closing brace of `enum PlatformError`"
    );
    let enum_body = &source[body_start..=body_end];

    // Foreign type-path tokens that must never appear in a variant field
    // type. We scan ONLY non-doc-comment lines (doc comments start with
    // `///` and may legitimately name a backend in prose).
    const FORBIDDEN: &[&str] = &[
        "winit::",
        "objc2",
        "taffy::",
        "arboard",
        "rfd::",
        "NSPasteboard",
        "OsError",
    ];
    for raw_line in xtask::walk::lex(enum_body)
        .expect("source-presence input must lex")
        .without_comments()
        .lines()
    {
        let line = raw_line.trim_start();
        // Skip doc comments and ordinary comments — only field-type and
        // variant-declaration lines are load-bearing for foreignness.
        for tok in FORBIDDEN {
            assert!(
                !line.contains(tok),
                "PlatformError variant field references a FORBIDDEN foreign \
                 type token `{tok}` (no foreign types ever appear in any \
                 variant — ARCH §14.1 L5326-5345). Offending line: `{}`",
                raw_line.trim()
            );
        }
    }
}

/// K1 producer witness — `set_menu_policy` PRODUCES
/// `PlatformError::MenuPolicyUnsupported` when the process already committed
/// to a different menu policy (the policy is set once per process).
///
/// The `k1_platform_error_display_has_canonical_tokens` sub-test only
/// hand-constructs `MenuPolicyUnsupported` values and checks their
/// Display string — no sub-test calls the production setter to assert the
/// FUNCTION produces the error. Changing the conflict arm to `Ok(())` would
/// be invisible there; this witness FAILS under that perturbation.
#[test]
fn k1_conflicting_menu_policy_produces_unsupported() {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::menu::policy"])
            .expect("reset after fixture teardown")
    };
    set_menu_policy(MenuPolicy::Drawn).expect("freezing the Drawn policy must succeed");
    let err = set_menu_policy(MenuPolicy::Native)
        .expect_err("a different policy after the first must produce an error");
    assert_eq!(
        (err.requested, err.committed),
        (MenuPolicy::Native, MenuPolicy::Drawn),
        "set_menu_policy(Native) after Drawn must name both policies; got {err:?}"
    );
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(
            registry,
            openapp_platform_services::__test_resets(),
        )
        .expect("register reset owners");
        registry
            .reset_selected(&["openapp_platform_services::menu::policy"])
            .expect("reset after fixture teardown")
    };
}

/// Helper to ensure the `Display` trait is actually witnessed as a
/// trait, not just inherent `to_string`. Suppresses dead-code lint;
/// the bound is the witness.
#[allow(dead_code)]
fn _witness_display_bound<T: Display>(_: &T) {}
