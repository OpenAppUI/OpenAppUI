//! **P3.2.0 AP#15 diagnostic — Symptom A / Class E #21: FormDialog<F>
//! is a v0.1 sketch; the field widgets never enter the arena.**
//!
//! # Closes
//!
//! - **Class E carrier:** Class E #21 (`FormDialog<F>` paint body at
//!   `crates/openapp-widgets/src/form_dialog.rs:402-430` paints only a
//!   background rectangle. `register_children` at `form_dialog.rs:447-456`
//!   is empty. No `TextField` / `Checkbox` / `Button` (Apply / Cancel)
//!   children ever enter the arena. The rustdoc at `form_dialog.rs:419-427`
//!   explicitly admits: *"this is presentation-only v0.1 sketch."*).
//! - **Forensic evidence:** investigator agent `a709a967af6bb4285`
//!   identified that `FormDialog::register_children(&mut self,
//!   _arena: &mut WidgetArena) {}` is body-less and the paint body
//!   only fills the dialog content rect — no per-field widget paint
//!   loop, no Apply/Cancel button construction, no arena registration.
//!   Per WIDGETS.md §22, `FormFields` fields are **fixed at
//!   construction** (the trait's `fields(&self) -> Vec<FormField>`
//!   accessor is read at construction time once, NOT per-frame), so a
//!   correct v0.1 FormDialog can snapshot fields ONCE in
//!   `FormDialog::new` and build real child widgets eagerly.
//! - **Fix card that un-`#[ignore]`s this test:** **P3.2.3** — per
//!   `docs/build/phase3.2/INDEX.md` D3 BINDING:
//!     1. `FormDialog::new(visible, fields)` snapshots
//!        `fields.fields()` once at construction (storing the
//!        resulting `Vec<FormField>` on the dialog).
//!     2. The dialog builds real child widgets eagerly per field:
//!        `TextField` for each `FormFieldKind::Text`; `Checkbox` for
//!        each `FormFieldKind::Toggle`; plus a fixed pair of `Button`s
//!        (Apply + Cancel) whose `on_click` handlers route to
//!        `self.try_apply()` and `self.trigger_cancel()` respectively.
//!     3. `register_children` migrates every constructed child into
//!        the arena via `arena.insert_dyn(...)` and stores the
//!        resulting `WidgetId`s in a private `Vec<WidgetId>` field.
//!     4. `Widget::children(&self, out)` pushes every stored id so the
//!        runtime's `paint_subtree` walk reaches each field widget.
//!
//! # Test shape (AP#15 — CONTRACT PIN)
//!
//! 1. Define a minimal `TestFields: FormFields` with one
//!    `FormFieldKind::Text` and one `FormFieldKind::Toggle`.
//! 2. Build a `FormDialog<TestFields>` and register it through a
//!    `WidgetArena` via `insert_dyn`.
//! 3. Walk the registered dialog's descendants via `Widget::children`
//!    (the canonical arena traversal API the runtime's `paint_subtree`
//!    consumes).
//! 4. Assert: the descendants set contains at least four widgets — a
//!    `TextField` for the Text field, a `Checkbox` for the Toggle
//!    field, and two `Button`s (Apply + Cancel).
//!
//! # Why this is a Class E ship-defect
//!
//! `FormDialog::paint` at `form_dialog.rs:402-430` reads `fields_meta`
//! via `let _fields_meta = self.fields.fields();` (line 428) — and then
//! ignores it. No field rendering. No Apply/Cancel button rendering.
//! The dialog's user-visible surface in `examples/todo` is a flat grey
//! rectangle with no interactable elements. The P3.13 ship-gate test
//! `tests/phase3_todo_e2e.rs` exercises the production path via
//! signal-level Apply / Cancel routing (`dialog.try_apply()` directly,
//! NOT via a Button widget the test had to click); the painted pixels
//! ship-gate gap closes via Phase 3.2 V-22 BINDING.

#![forbid(unsafe_code)]

use openapp_geo::WidgetId;
use openapp_signals::{Signal, SignalScope};

// `WidgetArena::get` returns `Option<&dyn Widget>`; the `children`
// call dispatches via the trait object's vtable, no explicit `use
// openapp_widget::Widget` needed.
use openapp_widget::WidgetArena;

use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

// ─── Singleton main-thread worker (P1.1 thread-affinity pattern) ───────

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
            // wide and idempotent (the underlying `OnceLock`
            // accepts only the first install). Without this
            // line, `TextField::__register_text_model` would
            // see the no-op fallback registry and `Caret::new`
            // would panic with "token was 0 — likely
            // registering against a NoopTextModelRegistry."
            // Every TextField-using test in the workspace
            // performs this same one-line setup (e.g.,
            // `tests/seam_caret_clipboard_ops.rs:179`,
            // `tests/text_field_trace_shape.rs:121`).
            openapp_text::install_default_text_model_registry_factory();
        });
        f()
    })
}

/// Recursively collect every `WidgetId` reachable from `root` via the
/// canonical `Widget::children` traversal — mirrors the runtime's
/// `paint_subtree` walk (`runtime.rs:2929`) so the test exercises the
/// production-reachable surface, not a test-only shortcut.
fn collect_descendants(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = arena.get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        out.push(child_id);
        collect_descendants(arena, child_id, out);
    }
}

/// Minimal `FormFields` impl for the diagnostic test — one
/// `FormFieldKind::Text` field + one `FormFieldKind::Toggle` field. The
/// shape mirrors the `examples/todo`'s `TodoItemFields` (the AP#11
/// production caller), shrunk to two fields so the descendants
/// assertion has a precise expected count.
struct TestFields {
    title: Signal<String>,
    important: Signal<bool>,
}

impl FormFields for TestFields {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        // `Signal<String>` is NOT `Copy` (the inner `String` is owned),
        // but the `Signal` handle itself is just a slotmap key + scope
        // pair — cloning is constant-time. The framework's
        // `FormFieldKind::Text { value: Signal<String>, .. }` takes
        // ownership; `.clone()` is the canonical way to fan a single
        // `Signal<String>` into a `FormField` without surrendering the
        // outer struct's handle (mirrors `examples/todo`'s pattern).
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
        if self.title.peek().is_empty() {
            return Err(FormError::field(0, "title required"));
        }
        Ok(())
    }
}

/// **Symptom A / Class E #21 — FormDialog<F> child-widget arena
/// reachability contract pin.**
///
/// **Pre-P3.2.3 state (today):** `FormDialog::register_children` is
/// empty (`form_dialog.rs:454-456`). The dialog's paint body is a
/// background-only sketch (`form_dialog.rs:402-430`). No
/// `TextField` / `Checkbox` / `Button` children ever exist — the field
/// metadata is `peek`'d at paint time but not rendered as widgets.
/// `Widget::children(out)` on the registered dialog returns an empty
/// list → `collect_descendants` returns an empty `Vec` → the assertion
/// below fails RED with a diagnostic message reporting the empty arena
/// reach.
///
/// **Post-P3.2.3 state:** `FormDialog::new(visible, fields)` snapshots
/// `fields.fields()` and constructs real child widgets for each field +
/// the fixed Apply / Cancel button pair. `register_children` migrates
/// every constructed child into the arena. The descendants set has
/// length >= 4 (1 TextField + 1 Checkbox + 2 Buttons).
///
/// **AP#15 mechanism witness — GREEN post-P3.2.3.** Was
/// `#[ignore]`'d at landing (P3.2.0); un-ignored atomically with the
/// P3.2.3 production change per `docs/build/phase3.2/INDEX.md` D4
/// BINDING. The pre-P3.2.3 state would fail this contract pin
/// (descendants empty); the post-P3.2.3 state passes it (descendants
/// contain the wrapper id + its per-field children + the Apply/Cancel
/// pair).
#[test]
fn seam_p3_2_form_dialog_renders_child_widgets() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let visible = Signal::new(true);
            let fields = TestFields {
                title: Signal::new(String::new()),
                important: Signal::new(false),
            };
            let arena_rc = std::rc::Rc::new(std::cell::RefCell::new(WidgetArena::new()));
            let dialog = openapp_widget::build_arena::with_build_arena_scope(&arena_rc, || {
                FormDialog::new(visible, fields).title("Add Item")
            });

            // Register the FormDialog through the canonical insertion
            // path. A correct FormDialog implementation calls
            // `arena.insert_dyn(...)` on each constructed child inside
            // `register_children`, before the parent's slot is
            // minted.
            let mut arena = match std::rc::Rc::try_unwrap(arena_rc) {
                Ok(cell) => cell.into_inner(),
                Err(_) => panic!("build scope popped; sole owner expected"),
            };
            let (dialog_id, _handle) = arena.insert_dyn(Box::new(dialog));

            // Walk the arena from the FormDialog's id via the
            // canonical `Widget::children` traversal.
            let mut descendants: Vec<WidgetId> = Vec::new();
            collect_descendants(&arena, dialog_id, &mut descendants);

            // Contract pin: the FormDialog's arena reach contains at
            // least 4 widgets (1 TextField + 1 Checkbox + 2 Buttons).
            // Pre-P3.2.3 this is 0; post-P3.2.3 this is at least 4
            // (subject to the maker's exact choice for additional
            // structural containers like a Column to lay out the
            // fields — extra structural children only INCREASE the
            // count, so the inequality is robust).
            assert!(
                descendants.len() >= 4,
                "Class E #21: FormDialog<F> renders no child widgets. \
                 Expected at least 4 descendants reachable from dialog_id \
                 via Widget::children traversal (1 TextField for the Text field, \
                 1 Checkbox for the Toggle field, 2 Buttons for Apply + Cancel), \
                 but found {}. Investigator agent a709a967af6bb4285 root-cause: \
                 form_dialog.rs:447-456 FormDialog::register_children is empty \
                 + form_dialog.rs:402-430 paint body is a v0.1 background-only \
                 sketch with admitted rustdoc 'this is presentation-only v0.1 \
                 sketch'. P3.2.3 (per docs/build/phase3.2/INDEX.md D3 BINDING) \
                 snapshots fields.fields() once at construction, builds real \
                 TextField/Checkbox/Button widgets per field + Apply/Cancel pair, \
                 and registers all through register_children. Apply button \
                 routes to self.try_apply() (typed); Cancel routes to \
                 self.trigger_cancel().",
                descendants.len()
            );
        });
    });
}
