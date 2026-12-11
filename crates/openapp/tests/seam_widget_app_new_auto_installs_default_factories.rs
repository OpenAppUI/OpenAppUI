//! Class E #24 diagnostic test — `openapp::WidgetApp::new` auto-installs
//! the default `TextModelRegistry` factory (w5-148: no findable factory).
//!
//! **Producer:** [`openapp::WidgetApp::new`] in
//! `crates/openapp/src/widget_app.rs`.
//! **Consumer:** every user binary built against the umbrella that
//! constructs a text-bearing widget (e.g., `TextField`, `TextArea`,
//! `FormDialog<F>`).
//!
//! # The pre-fix shape (Failure Mode B per `docs/test_failures.md`)
//!
//! Before this card, `pub use openapp_widget::WidgetApp;` re-exported
//! the lower-crate `WidgetApp` directly. User binaries that didn't
//! call `openapp::install_default_text_model_registry_factory()`
//! manually before `WidgetApp::new(body)` would panic at
//! `crates/openapp-text/src/caret.rs:107` during
//! `WidgetArena::insert_dyn`'s `__register_text_model` pass:
//!
//! ```text
//! TextModelId::from_token: token was 0 — likely registering against
//! a NoopTextModelRegistry; ensure openapp-text's factory is
//! installed via install_default_text_model_registry_factory()
//! ```
//!
//! `examples/todo` was the first binary to surface this defect live
//! after P3.2.3 made `FormDialog<F>` construct real `TextField`
//! children. The framework's rustdoc claim that "the per-window
//! runtime invokes this during construction"
//! (`crates/openapp-text/src/caret.rs:477-478`) was false.
//!
//! # What this test pins
//!
//! After Class E #24 closure, the umbrella `openapp::WidgetApp` is a
//! thin newtype around `openapp_widget::WidgetApp` whose `new`
//! constructor auto-installs both factories before forwarding to the
//! inner constructor. The test:
//!
//! 1. Constructs an `openapp::WidgetApp::new(body)` with a `TextField`
//!    nested inside the body (the same shape `examples/todo` reaches
//!    via `FormDialog`).
//! 2. Asserts no panic. Pre-fix this panicked at
//!    `WidgetArena::insert_dyn` time (inside the
//!    `TextField::__register_text_model` → `register.register_any` →
//!    `TextModelId::from_token` chain).
//!
//! The no-panic IS the mechanism pin: `from_token` panics on
//! `token == 0`, and `NoopTextModelRegistry::register_any` returns
//! `TextModelToken(0)` unconditionally. The ONLY way `WidgetApp::new(body)`
//! reaches the end without panicking is if the production
//! `TextModelRegistryImpl` (which returns non-zero tokens) is installed
//! as the factory.
//!
//! # Idempotency check
//!
//! A second `openapp::WidgetApp::new(body)` call (sequentially in the
//! same process) does NOT re-install — both install hooks are
//! `OnceLock`-backed. The test exercises this path by constructing
//! two `WidgetApp` instances back-to-back and asserting both succeed.
//!
//! # Cross-references
//!
//! - `docs/test_failures.md` — Failure Mode B canonical post-mortem
//!   (V-23 user-binary smoke recommendation).
//! - `docs/build/impl/classE24-widget-app-auto-install-default-factories.md`
//!   — implementation doc for this card.
//! - `crates/openapp/src/widget_app.rs` — the wrapper newtype.

#![forbid(unsafe_code)]

use openapp::{text_field, EditHistory, WidgetApp};

// ───────────────────────────────────────────────────────────────────────
// Single-threaded worker harness — mirrors
// `crates/openapp-widgets/tests/seam_9/seam_caret_clipboard_ops.rs` lines
// 52-88. `openapp-signals::SignalRuntime` asserts single-thread
// affinity per ARCH §4.3; cargo runs tests on multiple threads by
// default, so each test routes its body through a single worker
// thread to keep `WidgetApp::new` (which constructs a `SignalScope`
// transitively) on a stable thread.
// ───────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main as on_worker;

/// Construct a body containing a `TextField` — the simplest shape
/// that exercises `__register_text_model` through the production
/// `WidgetArena::insert_dyn` path during `WidgetApp::new`.
///
/// Pre-fix this would panic at `TextModelId::from_token` because the
/// `WidgetArena::new` fallback registry is `NoopTextModelRegistry`
/// when no factory has been installed.
fn body_with_text_field() -> Box<dyn openapp::Widget> {
    let model = EditHistory::new(openapp::GapBuffer::from("class E #24 diagnostic"));
    Box::new(text_field(model).build())
}

// SEAM-WITNESS-REVERT-ENV: OPENAPP_DISABLE_AUTO_INSTALL_DEFAULT_FACTORIES=1
// SEAM-TEST-TAXONOMY: cell=D14 × L1; kind=mechanism-witness; mechanism=WidgetApp::new auto-installs default TextModelRegistry factory before WidgetArena::insert_dyn walks the body
#[test]
fn widget_app_new_auto_installs_default_factories() {
    on_worker(|| {
        // The act-under-test: constructing `WidgetApp::new(body)` with
        // a text-bearing body must NOT panic. Pre-fix this panicked at
        // `TextModelId::from_token` during the inner
        // `WidgetArena::insert_dyn` call
        // (`crates/openapp-text/src/caret.rs:107`). Post-fix the
        // umbrella's `WidgetApp::new` calls `install_default_factories()`
        // first, so the production `TextModelRegistryImpl` is the registry
        // the body's `TextField` registers against.
        //
        // The no-panic IS the mechanism pin: `from_token` panics on
        // `token == 0`, and `NoopTextModelRegistry::register_any` returns
        // `TextModelToken(0)` unconditionally. Reaching the end without
        // panicking PROVES the production registry is wired.
        let _app = WidgetApp::new(|| WidgetApp::root(body_with_text_field()));

        // Idempotency check — construct a SECOND WidgetApp back-to-back.
        // The OnceLock-backed factory hook ignores the second install
        // call. Pre-fix BOTH constructions would have panicked; post-fix
        // both succeed because the production registry is sticky.
        let _app2 = WidgetApp::new(|| WidgetApp::root(body_with_text_field()));
    });
}

// SEAM-TEST-TAXONOMY: cell=D14 × L1; kind=diagnostic; mechanism=idempotent OnceLock-backed install hook ignores subsequent set calls (Class E #24 fix1 historical sibling — masking carrier per AP#15 case #1)
#[test]
fn install_default_factories_is_idempotent() {
    on_worker(|| {
        // Idempotency contract: the OnceLock-first-wins semantics in
        // `set_text_model_registry_factory` (w5-148: the findable factory is
        // gone) means subsequent installs are silently dropped, NOT panicking.
        // We exercise the path by constructing TWO `WidgetApp`s in
        // succession — each `::new` calls `install_default_factories()`
        // internally; the second call is a silent no-op. If a future
        // refactor flipped the install hook to panic-on-second-set, this
        // test would fail.
        //
        // Important: we deliberately do NOT call
        // `openapp::install_default_factories()` directly here. Doing so
        // would contaminate the `OnceLock` state before the wrapper's
        // auto-install runs — and would mask a regression in
        // `WidgetApp::new`'s auto-install. Under cargo's default
        // alphabetical test ordering, this test runs BEFORE
        // `widget_app_new_auto_installs_default_factories`; a direct
        // install call here would populate the `OnceLock` factory and
        // the sibling diagnostic would then PASS even if the wrapper's
        // install line were removed. The test must be order-independent
        // so the diagnostic mechanism witness holds under any ordering
        // (Class E #24 fix1 advisory — cold verifier agent
        // `a0c3b3e124441c244`).
        let _app_a = WidgetApp::new(|| WidgetApp::root(body_with_text_field()));
        let _app_b = WidgetApp::new(|| WidgetApp::root(body_with_text_field()));
    });
}
