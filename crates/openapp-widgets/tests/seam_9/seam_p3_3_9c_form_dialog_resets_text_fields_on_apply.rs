//! **P3.3.9c diagnostic — D9×L8 FormDialog reset-on-Apply Class E
//! candidate carrier.**
//!
//! # Closes
//!
//! - **Class E candidate (FormDialog-reset):** the user-observed defect
//!   reported post-`phase-3.2-shipped` (2026-05-15): *"the text input
//!   field doesn't reset when I click Apply"* in `examples/todo`'s
//!   "Add Item" FormDialog. Symptom: open dialog → type "buy milk" →
//!   click Apply → dialog closes → re-open dialog → input shows "buy
//!   milk" still (should be blank).
//! - **Cell:** TEST_MATRIX.md §4 D9×L8 — application-layer state-
//!   machine transitions (`docs/build/phase3.3/p3-3-9c-d9-l8-formdialog-reset-class-e-closure.md`).
//!
//! # Mechanism (pre-P3.3.9c — what produced the user observation)
//!
//! `FormDialog<F>` constructs each `FormFieldKind::Text` child as a
//! real `TextField` widget whose model is an `EditHistory<openapp_text::GapBuffer>`
//! seeded from the caller's `Signal<String>::peek()` at the dialog's
//! `new` time. Edits in the field write through a one-way bridge
//! effect to the caller's signal. Crucially, the reverse direction
//! is NOT wired — writes to the caller's `Signal<String>` do NOT
//! propagate back to the field's model (per the
//! `text_field_for_signal` rustdoc at `form_dialog.rs:909`). Pre-
//! P3.3.9c, `FormDialog::try_apply` (and the Apply button's `on_click`
//! closure mirror) fired the user's `on_apply` callback then
//! flipped `visible.set(false)` — never touching the field's
//! `EditHistory<openapp_text::GapBuffer>`. Result: next dialog open painted the
//! previously-typed text from the model's still-populated content.
//!
//! In `examples/todo`'s case the user's `on_apply` body DID call
//! `pt_for_apply.set(String::new())` on the bound signal, but the
//! one-way bridge meant that signal write was a no-op on the field's
//! displayed content.
//!
//! # Fix (P3.3.9c — Option 1 disposition, reset-on-successful-Apply)
//!
//! `FormDialog::new` collects the per-text-field
//! `TextFieldHandle<EditHistory<openapp_text::GapBuffer>>` into a new
//! `text_field_reset_handles: Vec<...>` field on the struct. Both the
//! `Self::try_apply` body and the Apply button's `on_click` closure
//! call `handle.clear()` on each handle after a successful
//! `fields.validate()`. `TextFieldHandle::clear` calls
//! `set_text("")` which mutates the `EditHistory<openapp_text::GapBuffer>` model
//! through the `replace(0..len, "")` path + bumps the field's
//! observation signal; the writeback effect then propagates the
//! cleared state out to the caller's `Signal<String>` on the next
//! flush. Cancel does NOT reset (preserve user's typed text for
//! Cancel-and-restore mental model).
//!
//! # Test shape (AP#15 — atomic surface + fix per Class E #24 fix1
//! waiver framing)
//!
//! 1. Build a minimal `TestFields: FormFields` with one `Text` field
//!    + one `Toggle` field.
//! 2. Construct `FormDialog<TestFields>`; insert via
//!    `WidgetArena::insert_dyn` (registers all child widgets through
//!    the canonical path).
//! 3. Acquire the text field's `TextFieldHandle` via the
//!    `FormDialog::text_field_handles()` accessor.
//! 4. Pre-Apply assertion: simulate user typing — `handle.set_text("buy milk")`.
//!    Assert `handle.text() == "buy milk"`.
//! 5. Call `dialog.try_apply()` (the user's `on_apply` is a no-op
//!    closure — we are testing the framework's reset, not the user's
//!    callback).
//! 6. Post-Apply assertion: `handle.text() == ""`. This is the
//!    load-bearing assertion that pins the user observation closure.
//!
//! # Mechanism witness (Class E #24 fix1 waiver pattern)
//!
//! Per the spec § "Mechanism witness" gate: temporarily reverting
//! the production fix (commenting out the `for handle in
//! &self.text_field_reset_handles { handle.clear(); }` loop in
//! `FormDialog::try_apply`) causes this test to FAIL with a byte-
//! identical assertion message. Restoring the loop → PASS. The
//! diagnostic + fix are atomic per AP#15 BINDING (waiver framing per
//! Class E #24 fix1: user observation IS the witness; the test is
//! the documentation form).

#![forbid(unsafe_code)]

use openapp_signals::{Signal, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Verbatim from `seam_p3_2_form_dialog_renders_child_widgets.rs:80-130`;
// the distinct thread name keeps this binary's singleton separate from
// every other test crate's.

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            // Phase 3.2 P3.2.3 worker-init: install the
            // openapp-text TextModelRegistryImpl factory so
            // FormDialog's real `TextField` child widgets can
            // register their text models during
            // `arena.insert_dyn`. The factory hook is process-
            // wide and idempotent.
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

/// Minimal `FormFields` impl mirroring `examples/todo`'s
/// `TodoItemFields`: one `Text` field ("Title") + one `Toggle` field
/// ("Important"). The shapes match the AP#11 production caller so the
/// diagnostic exercises the SAME code paths the user observed
/// breaking.
struct TestFields {
    title: Signal<String>,
    important: Signal<bool>,
}

impl FormFields for TestFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("Title", FormFieldKind::text(self.title.clone()), true),
            FormField::new(
                "Important",
                FormFieldKind::toggle(self.important.clone()),
                false,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        // Mirrors `examples/todo`'s TodoItemFields::validate — non-
        // empty title required. The diagnostic seeds a non-empty
        // title pre-Apply so validation passes and the reset path
        // fires.
        if self.title.peek().trim().is_empty() {
            return Err(FormError::field(0, "title required"));
        }
        Ok(())
    }
}

/// **P3.3.9c CONTRACT PIN — FormDialog resets each text-field model
/// after a successful Apply.**
///
/// Pre-fix this test FAILED with:
///
/// ```text
/// **P3.3.9c FormDialog reset-on-Apply contract pin failed.** Expected
/// the TextField's bound EditHistory<openapp_text::GapBuffer> model to be cleared after
/// a successful try_apply() — instead the model still holds "buy milk".
/// ```
///
/// Post-fix the assertion passes. The user observation (text input
/// retains the previously-submitted value across dialog
/// open / Apply / re-open cycles) is closed atomically.
///
/// # Test shape — pre-insertion handle capture
///
/// `FormDialog::text_field_handles()` populates at `new`
/// time (the handles are collected during the field-snapshot loop in
/// `FormDialog::new`). The test captures clones of the handles
/// BEFORE `arena.insert_dyn(...)` consumes the dialog by value. The
/// cloned handles share the same `Rc<RefCell<EditHistory<openapp_text::GapBuffer>>>`
/// as the registered TextField widget — mutations through the clone
/// are visible to the registered widget and vice versa.
///
/// Arena insertion is still required: the TextField's text-model
/// registration runs in `__register_text_model`, which fires from
/// `arena.insert_dyn`'s path. The diagnostic exercises the SAME
/// arena-registered FormDialog the production binary uses.
///
/// **P3.7.E2 ship-gate promotion (Matrix-4 L3 ZERO-skew closure).**
///
/// Promoted from `kind=mechanism-witness` to `kind=ship-gate` per
/// P3.7.E2 (`docs/build/phase3.7/p3-7-e2-l3-ship-gate-promotions.md`).
/// Ship-gate selection rationale:
///
/// 1. **Load-bearing — Class E #26 bug closure.** This test pins the
///    fix for a USER-REPORTED post-Phase-3.2-ship defect: "the text
///    input doesn't reset after Apply." Reverting `FormDialog::
///    try_apply` to skip the per-text-field-handle `clear()` loop
///    (or removing the `for handle in &self.text_field_handles { ... }`
///    iteration in the apply path) flips the `text_after == ""`
///    assertion RED. AP#18 load-bearing audit: PASS. This is the
///    canonical example of "would silently ship if not gated" —
///    Class E #26 already shipped once.
///
/// 2. **Architectural pin against handle-snapshot regression.** The
///    `text_field_handles()` snapshot is collected at
///    `FormDialog::new` time, NOT lazily. A future refactor that
///    rebuilt the handle slice per-apply would risk handle staleness;
///    this test pins the existing snapshot-at-construction discipline.
///
/// 3. **Stable across runs.** Synchronous SignalScope-driven test —
///    no timing, no animation. The `on_main` worker handles thread
///    affinity. Zero flake history since the P3.3.9c fix landed.
// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=ship-gate; mechanism=FormDialog::try_apply iterates per-text-field TextFieldHandle<EditHistory<openapp_text::GapBuffer>> handles and calls clear after on_apply callback — Class E #26 closure — P3.7.E2 ship-gate promotion (Matrix-4 L3 ZERO-skew closure)
#[test]
fn form_dialog_resets_text_fields_on_apply() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Build the dialog and capture handles BEFORE moving into
            // the arena. `text_field_handles()` returns the
            // borrowed slice from the struct; we clone each handle
            // (refcount bump per `TextFieldHandle: Clone`) so the
            // clones survive past the `arena.insert_dyn` move.
            let visible = Signal::new(true);
            let title_signal = Signal::new(String::new());
            let fields = TestFields {
                title: title_signal,
                important: Signal::new(false),
            };
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                FormDialog::new(visible, fields)
                    .title("Add Item")
                    .reset_on_apply(true)
            });

            // Pre-insertion: snapshot the text-field handles.
            // `TestFields` has ONE `FormFieldKind::Text` field so the
            // slice has length 1.
            let text_field_handles: Vec<_> = dialog.text_field_handles().to_vec();
            assert_eq!(
                text_field_handles.len(),
                1,
                "TestFields has one Text field → exactly one TextFieldHandle. \
                 If this fails, the FormDialog::new snapshot path regressed."
            );

            // Insert into the arena (drives TextField text-model
            // registration via register_children → __register_text_model).
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (dialog_id, _arena_handle) = arena.insert_dyn(Box::new(dialog));
            // Quiet the unused-warning — `dialog_id` is retained for
            // potential downcast diagnostics on a future test
            // extension (e.g., asserting the FormDialog is reachable
            // post-Apply with `visible == false`).
            let _ = dialog_id;

            // ── Pre-Apply: simulate user typing into the field. The
            //    handle's `set_text` mirrors what the keystroke /
            //    paste / IME paths do — mutates `EditHistory<openapp_text::GapBuffer>`
            //    + bumps observation signals + propagates to the bound
            //    user signal via the writeback effect.
            let h = &text_field_handles[0];
            h.set_text("buy milk");
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                h.text(),
                "buy milk",
                "pre-Apply: TextField model should hold typed text. \
                 If this fails, the TextFieldHandle::set_text path itself \
                 regressed (orthogonal to P3.3.9c)."
            );

            // ── Apply: drive `try_apply` via the arena-stored
            //    dialog. The trait-object downcast pattern below
            //    mirrors `(.. as &dyn Any).downcast_ref` (canonical
            //    path via the `Any` supertrait upcast). The dialog is
            //    at `dialog_id` post-insertion.
            //
            // The user's `on_apply` defaulted to the no-op installed
            // by `FormDialog::new` (no `.on_apply(...)` builder call
            // above). The framework's reset path runs unconditionally
            // after the user callback regardless.
            let widget_ref = arena
                .get(dialog_id)
                .expect("dialog widget should be retrievable from arena post-insert");
            let dialog_ref = (widget_ref as &dyn ::std::any::Any)
                .downcast_ref::<FormDialog<TestFields>>()
                .expect(
                    "arena-stored widget at dialog_id should downcast to FormDialog<TestFields> \
                     (the type used in insert_dyn above)",
                );
            dialog_ref.try_apply();
            openapp_signals::SignalRuntime::flush();

            // ── Post-Apply: the load-bearing assertion. The
            //    TextField's model should be empty.
            let text_after = h.text();
            assert_eq!(
                text_after, "",
                "**P3.3.9c FormDialog reset-on-Apply contract pin failed.** \
                 Expected the TextField's bound EditHistory<openapp_text::GapBuffer> model to be \
                 cleared after a successful try_apply() — instead the model \
                 still holds {text_after:?}. This is the user-observed defect \
                 reported post-phase-3.2-shipped: 'the text input doesn't reset \
                 when I click Apply'. The fix lives in \
                 crates/openapp-widgets/src/form_dialog.rs (try_apply + Apply \
                 button on_click closure) — both paths must call \
                 `handle.clear()` on each entry of `text_field_reset_handles` \
                 after a successful `fields.validate()`. See \
                 docs/build/impl/p3-3-9c-d9-l8-formdialog-reset-class-e-closure.md \
                 for the mechanism witness."
            );
        });
    });
}
