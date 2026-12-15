//! ════════════════════════════════════════════════════════════════════════
//! G119 — `FormFieldKind::Note` read-only notice row.
//! ════════════════════════════════════════════════════════════════════════
//!
//! # What this pins (consumer brief G119)
//!
//! CoWriter's Settings dialog needs a **Fonts & licences** row — a read-only
//! list of "face — what it stands in for — licence" that SIL-OFL / Apache-2.0
//! require to accompany the redistributed typefaces. The pre-G119 form
//! vocabulary was `Text` / `Password` / `Toggle` / `Number` / `Select` — every
//! one COLLECTS a value — plus [`FormField::help_text`] (G62), which can only
//! ride UNDER a control; neither can BE a standalone notice. CoWriter shipped
//! the licence as a [`FormFieldKind::Select`] that commits nothing (a dropdown
//! that will not commit is not what a notice should look like).
//!
//! G119 adds [`FormFieldKind::Note`]`{ text: MaybeSignal<String> }`, reached
//! through the [`FormField::note`] constructor: secondary-prose text spanning
//! the field column, skipped by focus and by the Apply-time reset loop, an
//! AccessKit `Paragraph` node (not a control), with reactive text.
//!
//! # Arms (all through the PRODUCTION build path
//! `FormDialog::new` → `insert_dyn` → `register_children` → real layout)
//!
//!   (a) `note_row_is_not_in_the_tab_order` — a form with a `Text` field and a
//!       `Note` tab-cycles to the TextField but NEVER to the Note's `Text`
//!       leaf (a notice is not focusable).
//!   (b) `apply_ignores_the_note` — a successful `try_apply` resets the `Text`
//!       field's model (Apply ran) while the `Note`'s bound signal is
//!       UNCHANGED — the reset loop captured no handle for it, and `validate`
//!       never treated it as a collected field.
//!   (c) `note_text_updates_live_from_the_signal` — the `Note` renders the
//!       bound signal's value, and flipping the signal + ticking re-renders the
//!       prose (read back through the `Text` leaf's AX value).
//!   (d) `note_publishes_a_paragraph_ax_node` — the `Note`'s `Text` leaf
//!       publishes `AxRole::Paragraph` with the notice as its value, carries NO
//!       `labelled_by` edge (it is not a labelled control), and is not any
//!       control role.
//!
//! # Why RED pre-G119
//!
//! `FormField::note` / `FormFieldKind::Note` do not exist — the fixtures below
//! do not COMPILE against the pre-G119 surface (source-presence RED, AP#15).
//! Post-fix, reverting the build-loop `Note` dispatch (falling the notice into
//! the simple-field `_` arm) re-REDs the tab-order / reset / role arms.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::{Mutex, Once, OnceLock};

use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

// ─── Fixture ────────────────────────────────────────────────────────────────

/// A settings-style form: one collecting `Text` field plus a read-only `Note`
/// (the licence notice). The wrapper child order is therefore
/// `[label, input, error, NOTE, form-wide-error, action-row]`.
struct NoticeForm {
    api_key: Signal<String>,
    notice: Signal<String>,
}

impl FormFields for NoticeForm {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("API key", FormFieldKind::text(self.api_key.clone()), false),
            FormField::note(self.notice.clone()),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

// ─── Harness plumbing (mirrors behav_g101_form_dialog_structural_fields.rs) ──

const VIEWPORT: Size = Size {
    width: 900.0,
    height: 700.0,
};

fn fresh_runtime() -> Runtime {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(9190));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

fn mount<F: FormFields + 'static>(runtime: &mut Runtime, fields: F) -> WidgetId {
    let dialog = runtime.scope_run(|| FormDialog::new(Signal::new(true), fields));
    let (dialog_id, _h) = runtime.insert_dyn_scoped(Box::new(dialog));
    runtime.set_root(dialog_id);
    tick(runtime);
    dialog_id
}

fn child_ids(runtime: &Runtime, parent: WidgetId) -> Vec<WidgetId> {
    let arena = runtime.arena();
    let mut ids = Vec::new();
    if let Some(w) = arena.get(parent) {
        w.children(&mut ids);
    }
    ids
}

fn type_name_of(runtime: &Runtime, id: WidgetId) -> String {
    runtime
        .arena()
        .get(id)
        .map(|w| w.type_name().to_string())
        .unwrap_or_default()
}

/// The dialog's field-stack wrapper (its sole child — the fixtures are
/// untitled, so there is no title header).
fn wrapper_of(runtime: &Runtime, dialog_id: WidgetId) -> WidgetId {
    let kids = child_ids(runtime, dialog_id);
    assert_eq!(
        kids.len(),
        1,
        "untitled FormDialog exposes only its wrapper"
    );
    kids[0]
}

/// The AccessKit node published by the widget at `id`, if any.
fn ax_of(runtime: &Runtime, id: WidgetId) -> Option<openapp_widget::AccessibilityNode> {
    runtime.arena().get(id).and_then(|w| w.accessibility())
}

// ─── (a) not in the tab order ───────────────────────────────────────────────

#[test]
fn note_row_is_not_in_the_tab_order() {
    on_main(|| {
        let mut rt = fresh_runtime();
        let dialog = mount(
            &mut rt,
            NoticeForm {
                api_key: Signal::new(String::new()),
                notice: Signal::new("Bundled under the SIL Open Font License.".into()),
            },
        );
        let wrapper_kids = child_ids(&rt, wrapper_of(&rt, dialog));
        // [0] "API key" label, [1] TextField input, [2] error Text, [3] NOTE
        // Text, [4] form-wide error Text, [5] action Row.
        let input = wrapper_kids[1];
        let note = wrapper_kids[3];
        assert_eq!(type_name_of(&rt, input), "TextField", "field input");
        assert_eq!(type_name_of(&rt, note), "Text", "the notice is a Text leaf");
        // Distinguish the note from the sibling label/error Texts by content.
        assert_eq!(
            ax_of(&rt, note).and_then(|n| n.value).as_deref(),
            Some("Bundled under the SIL Open Font License."),
            "wrapper_kids[3] is the NOTE row"
        );

        let order = rt.tab_order();
        assert!(
            order.contains(&input),
            "the collecting field must be in the tab ring {order:?}"
        );
        assert!(
            !order.contains(&note),
            "the Note row must NOT be focusable — it must be skipped by the tab \
             order (ring {order:?} unexpectedly contains the notice {note:?})"
        );
    });
}

// ─── (b) apply / validate ignore the note ───────────────────────────────────

#[test]
fn apply_ignores_the_note() {
    on_main(|| {
        let mut rt = fresh_runtime();
        let api_key = Signal::new(String::new());
        let notice = Signal::new("Bundled under the SIL Open Font License.".to_string());
        let fields = NoticeForm {
            api_key: api_key.clone(),
            notice: notice.clone(),
        };
        // Build the dialog, grab the text-field handle BEFORE `insert_dyn`
        // consumes it (the handle survives the move — a shared model handle).
        let dialog =
            rt.scope_run(|| FormDialog::new(Signal::new(true), fields).reset_on_apply(true));
        let handles = dialog.text_field_handles().to_vec();
        assert_eq!(
            handles.len(),
            1,
            "exactly ONE reset handle — the single Text field. The Note must \
             capture NO reset handle (got {} handles)",
            handles.len()
        );
        let (dialog_id, _h) = rt.insert_dyn_scoped(Box::new(dialog));
        rt.set_root(dialog_id);
        tick(&mut rt);

        // Simulate the user typing into the collecting field.
        handles[0].set_text("secret-token");
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            handles[0].text(),
            "secret-token",
            "pre-Apply: field holds text"
        );

        // Drive a successful Apply through the arena-stored dialog.
        let arena = rt.arena();
        let dialog_ref = (arena.get(dialog_id).expect("dialog in arena") as &dyn std::any::Any)
            .downcast_ref::<FormDialog<NoticeForm>>()
            .expect("downcast to FormDialog<NoticeForm>");
        dialog_ref.try_apply();
        openapp_signals::SignalRuntime::flush();

        // Apply RAN — the collecting field's model reset to empty.
        assert_eq!(
            handles[0].text(),
            "",
            "the collecting Text field must reset on a successful Apply"
        );
        // …and the Note's bound signal is UNTOUCHED — the reset loop skipped it,
        // and `validate` never treated it as a field.
        assert_eq!(
            notice.get(),
            "Bundled under the SIL Open Font License.",
            "the Note's bound signal must NOT be reset / cleared by Apply — a \
             notice is display-only, not a collected value"
        );
    });
}

// ─── (c) live update from the signal ────────────────────────────────────────

#[test]
fn note_text_updates_live_from_the_signal() {
    on_main(|| {
        let mut rt = fresh_runtime();
        let notice = Signal::new("Version 1.0 licence.".to_string());
        let dialog = mount(
            &mut rt,
            NoticeForm {
                api_key: Signal::new(String::new()),
                notice: notice.clone(),
            },
        );
        let note = child_ids(&rt, wrapper_of(&rt, dialog))[3];
        assert_eq!(
            ax_of(&rt, note).and_then(|n| n.value).as_deref(),
            Some("Version 1.0 licence."),
            "the Note renders its bound signal's initial value"
        );

        // Flip the bound signal — the notice must re-render live.
        notice.set("Version 2.0 licence — updated terms.".to_string());
        openapp_signals::SignalRuntime::flush();
        tick(&mut rt);
        assert_eq!(
            ax_of(&rt, note).and_then(|n| n.value).as_deref(),
            Some("Version 2.0 licence — updated terms."),
            "the Note must re-render live when its bound signal flips (reactive \
             MaybeSignal<String> text)"
        );
    });
}

// ─── (d) publishes a Paragraph AX node, not a control ───────────────────────

#[test]
fn note_publishes_a_paragraph_ax_node() {
    on_main(|| {
        let mut rt = fresh_runtime();
        let dialog = mount(
            &mut rt,
            NoticeForm {
                api_key: Signal::new(String::new()),
                notice: Signal::new("Read-only licence notice.".into()),
            },
        );
        let note = child_ids(&rt, wrapper_of(&rt, dialog))[3];
        let node = ax_of(&rt, note).expect("the Note must publish an AX node");

        assert_eq!(
            node.role,
            AxRole::Paragraph,
            "the Note must publish role Paragraph — a paragraph, not a control \
             (got {:?})",
            node.role
        );
        assert_eq!(
            node.value.as_deref(),
            Some("Read-only licence notice."),
            "the notice text must be the AX node's value"
        );
        // It is NOT a control: no interactive role, and no labelled_by edge (it
        // labels nothing and is labelled by nothing).
        assert_ne!(node.role, AxRole::TextField, "a notice is not a text field");
        assert_ne!(node.role, AxRole::ComboBox, "a notice is not a combobox");
        assert_eq!(
            rt.arena().accessibility_labelled_by_of(note),
            None,
            "the Note carries no labelled_by edge — it is standalone prose"
        );
    });
}
