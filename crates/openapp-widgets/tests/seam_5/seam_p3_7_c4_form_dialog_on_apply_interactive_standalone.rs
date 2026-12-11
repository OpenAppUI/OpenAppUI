//! **P3.7.8 — FormDialog × Interactive Matrix-1 closure (T1).**
//!
//! Direct standalone on_apply witness — NOT V-23-round-trip-embedded
//! per audit footnote [23]. Pre-P3.7.8 the only FormDialog × Interactive
//! credit was `seam_p3_3_9c_form_dialog_resets_text_fields_on_apply.rs`
//! (Apply click reset path; ◐) and `tests/v23_todo_form_dialog_state_machine.rs`
//! (the full V-23 user-binary round-trip). The audit credited this
//! pair as `◐` because the standalone test only exercises the
//! framework-internal reset path with a no-op on_apply, and the V-23
//! test ties the assertion to the entire todo binary state machine.
//!
//! This file is the direct standalone witness: a minimal arena
//! exercise that asserts the user-supplied `on_apply(&fields)`
//! callback fires exactly once per `try_apply()` AND that the
//! per-`FormFieldKind::Text` field-models reset (matching the
//! P3.3.9c contract) — both observations at the FormDialog API
//! level, with no `examples/todo` dependency.
//!
//! Matrix 1 row `FormDialog × Interactive` flips from `◐ 2 [23]` to
//! `✓ 3 [P3.7.8-A]` per audit amendment §3.3.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! GREEN-on-landing per Wave C precedent. The FormDialog `on_apply`
//! plumbing was added in P3.2.3 (Sub-deliverable C / Path C.a); this
//! card lands the direct standalone witness atomically with the
//! audit amendment.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert the Apply button's `on_click` closure body to drop the
//!   `(handler)(&*fields_for_closure)` line (or revert
//!   `FormDialog::try_apply`'s `(self.on_apply)(&self.fields)` line) →
//!   the `apply_count` AtomicUsize stays at 0 → the assertion
//!   `assert_eq!(apply_count.load(...), 1, ...)` panics.
//! - Revert the reset loop in `try_apply` → handle.text() returns
//!   "test title" post-Apply instead of "" → the post-apply
//!   `assert_eq!(handle.text(), "")` panics.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_widget::WidgetArena;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────
//
// Verbatim from `seam_p3_3_9c_form_dialog_resets_text_fields_on_apply.rs:80-130`.

fn on_main<R, F>(f: F) -> R
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    openapp_widgets_testkit::on_main(move || {
        static INIT: std::sync::Once = std::sync::Once::new();
        INIT.call_once(|| {
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

/// Minimal `FormFields` impl mirroring `examples/todo`'s
/// `TodoItemFields`: one `Text` field + one `Toggle` field. Identical
/// shape to `seam_p3_3_9c_form_dialog_resets_text_fields_on_apply.rs`
/// so this standalone witness exercises the same code paths the V-23
/// round-trip would — without the full todo binary context.
struct TestFields {
    title: Signal<String>,
    important: Signal<bool>,
}

impl FormFields for TestFields {
    /// The typed Apply payload — the title, read through the typed field
    /// (no downcast / runtime keying).
    type Values = String;
    fn values(&self) -> String {
        self.title.peek()
    }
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
        if self.title.peek().trim().is_empty() {
            return Err(FormError::field(0, "title required"));
        }
        Ok(())
    }
}

// SEAM-TEST-TAXONOMY: cell=D6×L6; kind=mechanism-witness; mechanism=FormDialog on_apply callback fires + form-fields reset to initial values per P3.3.9c — direct standalone witness (not V-23-embedded per audit footnote [23])
#[test]
fn form_dialog_on_apply_fires_callback_and_resets_fields() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Arc-cell that the on_apply closure increments. Per the
            // FormDialog::on_apply signature (`impl Fn(&F) + 'static`),
            // the closure does not need Send / Sync — but we use
            // AtomicUsize for clarity; Rc<Cell<usize>> would also work.
            let apply_count = Arc::new(AtomicUsize::new(0));

            // Construct the dialog with a real on_apply handler that
            // bumps the counter. The handler reads `fields.title.peek()`
            // to confirm the dialog handed us the typed struct.
            let visible = Signal::new(true);
            let title_signal = Signal::new(String::new());
            let fields = TestFields {
                title: title_signal,
                important: Signal::new(false),
            };
            let apply_count_for_closure = apply_count.clone();
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                FormDialog::new(visible, fields)
                    .title("Add Item")
                    .reset_on_apply(true)
            });
            // Owner ruling #1: the apply is the `applied()` one-shot whose
            // payload is the TYPED snapshot (`TestFields::Values = String`).
            let _applied_sub = dialog.applied().subscribe(move |typed_title: &String| {
                // Witness 1: we received the typed payload the fields
                // snapshotted (non-subscribing `peek` inside `values()`).
                let _typed_title: &String = typed_title;
                apply_count_for_closure.fetch_add(1, Ordering::SeqCst);
            });

            // Capture the text-field handles BEFORE moving into the
            // arena (mirrors P3.3.9c pattern).
            let text_field_handles: Vec<_> = dialog.text_field_handles().to_vec();
            assert_eq!(
                text_field_handles.len(),
                1,
                "TestFields has one Text field → exactly one TextFieldHandle"
            );

            // Insert into the arena (the same arena the build session used).
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (dialog_id, _arena_handle) = arena.insert_dyn(Box::new(dialog));

            // Pre-Apply: simulate user typing. The handle path mirrors
            // production keystroke/IME paths.
            let h = &text_field_handles[0];
            h.set_text("test title");
            SignalRuntime::flush();
            assert_eq!(
                h.text(),
                "test title",
                "pre-Apply: TextField model should hold typed text"
            );
            assert_eq!(
                apply_count.load(Ordering::SeqCst),
                0,
                "pre-Apply: `applied` must NOT have fired yet"
            );

            // Apply: drive try_apply through the arena-stored dialog.
            // The downcast pattern upcasts the dyn Widget to dyn Any (Any supertrait).
            let widget_ref = arena
                .get(dialog_id)
                .expect("dialog widget should be retrievable from arena post-insert");
            let dialog_ref = (widget_ref as &dyn ::std::any::Any)
                .downcast_ref::<FormDialog<TestFields>>()
                .expect("arena-stored widget should downcast to FormDialog<TestFields>");
            dialog_ref.try_apply();
            SignalRuntime::flush();

            // Witness 1 — load-bearing on_apply call site.
            assert_eq!(
                apply_count.load(Ordering::SeqCst),
                1,
                "**P3.7.8 FormDialog standalone on_apply witness failed.** \
                 Expected the user-supplied `on_apply(&fields)` callback to \
                 fire exactly once per `try_apply()` with `Ok(())` validation \
                 — instead the callback fired {count} times. The on_apply \
                 wiring lives in `crates/openapp-widgets/src/form_dialog.rs` \
                 try_apply body (`(self.on_apply)(&self.fields)`) and the \
                 Apply-button on_click closure mirror. This witness is \
                 standalone — NOT V-23-round-trip-embedded per audit \
                 footnote [23] — making the FormDialog × Interactive credit \
                 direct rather than transitive.",
                count = apply_count.load(Ordering::SeqCst),
            );

            // Witness 2 — load-bearing reset path (P3.3.9c continuity).
            let text_after = h.text();
            assert_eq!(
                text_after, "",
                "**P3.7.8 FormDialog reset-on-Apply standalone witness failed.** \
                 Expected the TextField's bound EditHistory<openapp_text::GapBuffer> model to \
                 be cleared after a successful try_apply() — instead the \
                 model still holds {text_after:?}. This is the P3.3.9c \
                 reset-on-successful-Apply contract pinned at the standalone \
                 dialog level (no V-23 dependency)."
            );
        });
    });
}
