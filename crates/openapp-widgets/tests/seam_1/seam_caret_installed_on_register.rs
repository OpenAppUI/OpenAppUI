//! SA49 boundary test — production `register_text_model` allocates
//! the bound [`openapp_text::Caret`] from the just-minted token.
//!
//! **Producer:** [`openapp_widget::Widget::register_text_model`] on
//! `TextField` / `TextArea` (post-SA49 — allocates `Caret::new(model_id)`
//! after `registry.register_any(...)` returns).
//!
//! **Consumer:** the widget's paint body (`text_field.rs:895` /
//! `text_area.rs` paint), gated `if let Some(caret) = self.caret.borrow()`,
//! and the four `Widget::__ime_*` IME hooks (likewise gated). Pre-SA49
//! the slot stayed `None` post-registration so paint silently
//! short-circuited and IME methods returned `None` / no-oped — typing
//! into a TextField rendered no caret at all.
//!
//! # The defect this seam guards against (SA49 / Class E #13)
//!
//! Pre-SA49 main shipped a TextField + TextArea that registered their
//! `TextModel` with the per-window registry but NEVER allocated a
//! `Caret` on the production path. Only the test shims
//! `install_caret_for_test` / `__test_bind_caret` ever populated the
//! slot. AP#11 case #4 — canonical "shipped-but-unwired infrastructure":
//! `Caret::new`, `caret.visible_signal()`, the rendered caret rect,
//! `EventCtx::request_focus` all existed and were tested in isolation
//! pre-Phase-1.9, but no production caller ever flipped the install
//! switch.
//!
//! # No-shortcut discipline (BINDING per P1.9.4 card AC #10)
//!
//! These tests drive ONLY the production-path
//! `Widget::register_text_model` — they do NOT call
//! `install_caret_for_test` or `__test_bind_caret`. The whole point is
//! to prove the production path installs the caret without test shims.
//! Reverting the SA49 fix turns both sub-tests RED (post-register
//! `caret_for_test()` / `__test_caret()` returns `None`).

#![forbid(unsafe_code)]

use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::EditHistory;
use openapp_widgets::{text_area, text_field};
use openapp_widgets_testkit::EditorProbeExt as _;

// ── Singleton-worker harness ────────────────────────────────────────
//
// The `openapp_signals` per-process runtime is thread-affinity-bound;
// routing every test body through one dedicated worker thread prevents
// `assert_main_thread` from firing when `cargo test` parallelizes.
// Mirrors `text_field_observation.rs` / every other openapp-widgets
// integration test that touches the signal runtime.

use openapp_widgets_testkit::on_main;

/// **SA49 sub-test 1 — TextField.** Build a TextField widget, drive
/// the production [`openapp_widget::Widget::register_text_model`]
/// hook against a fresh [`TextModelRegistryImpl`], and assert the
/// widget's `caret_for_test()` accessor returns `Some(_)` afterwards.
///
/// Pre-SA49 main: `caret_for_test()` returns `None` (only test shims
/// installed it). Post-SA49 main: the production path allocates
/// `Caret::new(TextModelId::from_token(token))` and writes it into
/// `self.caret`.
#[test]
fn seam_textfield_caret_installed_after_registry_pass() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let field = text_field(model).build();

        // Pre-condition: caret slot is empty (the builder constructs
        // `Rc::new(RefCell::new(None))`; production registration is
        // the only writer).
        assert!(
            field.probe().caret().is_none(),
            "PRE: TextField caret slot must be empty before \
             register_text_model fires (SA49 contract)"
        );

        // Drive the production registration path. NO `install_caret_
        // for_test` call — the whole point is to prove the production
        // path installs the caret without test shims.
        let mut registry = TextModelRegistryImpl::new();
        field.probe().register_model(&mut registry);

        // Post-condition: the production path allocated the Caret and
        // wrote it into the slot.
        assert!(
            field.probe().caret().is_some(),
            "POST: TextField caret must be Some(_) after \
             register_text_model (SA49 BINDING — pre-fix this stayed \
             None and paint silently short-circuited)"
        );

        // Sanity: the bound caret's model_id matches the token's id
        // (closes the loop — caret really is bound to THIS model).
        let caret = field.probe().caret().unwrap();
        let token = field.token_for_test();
        assert_eq!(
            caret.model_id().to_token(),
            token,
            "SA49: caret.model_id() must round-trip to the registry \
             token written into self.token"
        );
    });
}

/// **SA49 sub-test 2 — TextArea.** Sibling of sub-test 1. Build a
/// TextArea widget, drive the production registration hook, and assert
/// the widget's existing `__test_caret()` accessor returns `Some(_)`
/// afterwards.
#[test]
fn seam_textarea_caret_installed_after_registry_pass() {
    on_main(|| {
        let model = EditHistory::new(openapp_text::GapBuffer::new());
        let area = text_area(model).build();

        // Pre-condition: caret slot is empty.
        assert!(
            area.probe().caret().is_none(),
            "PRE: TextArea caret slot must be empty before \
             register_text_model fires (SA49 contract)"
        );

        let mut registry = TextModelRegistryImpl::new();
        area.probe().register_model(&mut registry);

        // Post-condition: the production path allocated the Caret +
        // wrote BOTH `self.caret` AND `self.model_id` (TextArea has
        // both slots; pre-SA49 production wrote neither).
        assert!(
            area.probe().caret().is_some(),
            "POST: TextArea caret must be Some(_) after \
             register_text_model (SA49 BINDING — pre-fix this stayed \
             None and paint + IME silently short-circuited)"
        );
    });
}
