//! K12 / G62 — `FormField::help_text` witnesses.
//!
//! # What this pins
//!
//! A field may carry subordinate help / description text
//! ([`FormField::help_text`]). When set, `FormDialog` renders it as a small
//! secondary-colored `Text` directly BELOW the field input (above any
//! validation error) and publishes it as the input's AccessKit
//! `described_by` hint. When UNSET the field's row is byte-identical to the
//! pre-v0.2 shape — no extra child, no reserved empty row.
//!
//! Arms:
//!   (a) RENDER — a help-bearing Text field appends a help `Text` child
//!       directly after its input (index = input + 1), BELOW the input +
//!       label in committed geometry, and SMALLER than the 14px label
//!       (subordinate style: `HELP_TEXT_FONT_SIZE` = 11px → smaller line box).
//!   (b) AX — the input carries a `described_by` edge to its help `Text`, and
//!       the REAL publish path emits the `described_by` relation (help Text is
//!       non-empty ⇒ present ⇒ un-gated).
//!   (c) BYTE-IDENTICAL — a field WITHOUT help_text appends NO help child
//!       (row is `[label, input, error]`, not `[label, input, _, error]`) and
//!       carries NO `described_by` edge.
//!   (d) COEXIST / STACKING — with help_text AND an active validation error,
//!       BOTH the help `Text` and the error `Text` render non-empty, the help
//!       child stacks ABOVE the error child (help index < error index), and
//!       the input carries BOTH the `described_by` (help) and `error_message`
//!       (error) relations — published together.
//!   (e) TOGGLE — a Toggle field with help_text wires `described_by` onto the
//!       Checkbox (which owns its label, so there is no standalone label
//!       child): row is `[checkbox, help, error]`.
//!
//! ## Why RED pre-K12
//!
//! Pre-fix `FormField` has no `help_text` slot at all — the arms that call
//! `.help_text(..)` do not compile, and once the slot exists but the render
//! + wiring are reverted (AP#18), (a)/(b)/(d)/(e) fail on their
//! child-presence / `described_by` assertions while (c) stays green.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::any::Any;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::Runtime;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 480.0,
    height: 400.0,
};

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

fn install_text_registry() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
}

fn tick(runtime: &mut Runtime) {
    let mut painter = MockPainter::new();
    runtime.tick(&[], VIEWPORT, &mut painter);
}

fn bounds_of(
    runtime: &Runtime,
    id: WidgetId,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    runtime
        .bounds_snapshot_for_test()
        .into_iter()
        .find(|(wid, _)| *wid == id)
        .map(|(_, r)| r)
}

/// Read a widget's published-AX name (post-G14j a non-empty `Text` names
/// itself with its content; an empty `Text` publishes `None`).
fn ax_name(runtime: &Runtime, id: WidgetId) -> Option<String> {
    runtime
        .arena()
        .get(id)
        .and_then(|w| w.accessibility())
        .and_then(|n| n.name)
}

// ─── Form shapes ────────────────────────────────────────────────────────────

/// Single Text field WITH help text. `validate` optionally fails on the
/// field so the coexistence arm can drive an active error.
struct KeyForm {
    key: Signal<String>,
    fail: bool,
}

const KEY_LABEL: &str = "Anthropic API key";
// Short enough to lay out on ONE line inside the card (so the 11px help line
// box is unambiguously shorter than the 14px label line box).
const KEY_HELP: &str = "On this Mac only.";
const KEY_ERR: &str = "Key must not be empty.";

impl FormFields for KeyForm {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new(KEY_LABEL, FormFieldKind::text(self.key.clone()), true)
                .help_text(KEY_HELP),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        if self.fail {
            Err(FormError::field(0, KEY_ERR))
        } else {
            Ok(())
        }
    }
}

/// Single Text field WITHOUT help text (the byte-identical control).
struct NameForm {
    name: Signal<String>,
}
impl FormFields for NameForm {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![FormField::new(
            "Name",
            FormFieldKind::text(self.name.clone()),
            false,
        )]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// Single Toggle field WITH help text (the Checkbox owns its label).
struct ToggleForm {
    on: Signal<bool>,
}
impl FormFields for ToggleForm {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("Subscribe", FormFieldKind::toggle(self.on.clone()), false)
                .help_text("We email at most once a month."),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// Mount a form dialog (visible) as root, tick it to a committed frame, and
/// return `(runtime, dialog_id, wrapper_kids)`.
fn mount<F: FormFields + 'static>(
    window_id: WindowId,
    fields: F,
) -> (Runtime, WidgetId, Vec<WidgetId>) {
    install_text_registry();
    let mut runtime = Runtime::new(window_id);
    let dialog = runtime.scope_run(|| FormDialog::new(Signal::new(true), fields));
    let (dialog_id, _h) = runtime.insert_dyn_scoped(Box::new(dialog));
    runtime.set_root(dialog_id);
    // Two ticks: the first commits the connected solve + structural
    // placement, the second lets any reactive error derivation settle.
    tick(&mut runtime);
    tick(&mut runtime);
    let mut dialog_kids = Vec::new();
    runtime
        .arena()
        .get(dialog_id)
        .expect("dialog in arena")
        .children(&mut dialog_kids);
    assert_eq!(
        dialog_kids.len(),
        1,
        "untitled FormDialog exposes its wrapper"
    );
    let mut wrapper_kids = Vec::new();
    runtime
        .arena()
        .get(dialog_kids[0])
        .expect("wrapper in arena")
        .children(&mut wrapper_kids);
    (runtime, dialog_id, wrapper_kids)
}

// ─── (a) RENDER — present, below, subordinate ───────────────────────────────

#[test]
fn help_text_renders_below_input_and_subordinate() {
    on_main(|| {
        let (runtime, _id, kids) = mount(
            wid(5501),
            KeyForm {
                key: Signal::new(String::new()),
                fail: false,
            },
        );
        // Row shape with help: [label, input, help, error, form_wide, action].
        assert!(
            kids.len() >= 4,
            "help-bearing Text field row: [label, input, help, error, …]"
        );
        let (label_row, input, help) = (kids[0], kids[1], kids[2]);
        // A required field wraps its original label and decorative mark in
        // a transparent row: follow the input's real label association, not
        // an arbitrary named child.
        let label = runtime
            .arena()
            .resolved_labelled_by(input)
            .expect("input retains its original label edge");
        let mut descendants = vec![label_row];
        let mut found = false;
        while let Some(id) = descendants.pop() {
            if id == label {
                found = true;
                break;
            }
            runtime
                .arena()
                .get(id)
                .expect("live label-row descendant")
                .children(&mut descendants);
        }
        assert!(
            found,
            "the input label must belong to its visible label row"
        );

        // Present: the help child at index input+1 names itself with the help
        // string (post-G14j a non-empty Text names itself).
        assert_eq!(
            ax_name(&runtime, help).as_deref(),
            Some(KEY_HELP),
            "the child directly after the input is the help Text"
        );
        // Sanity: index 0 is the label, index 1 the input (unnamed TextField
        // has no content name — it is labelled_by the label instead).
        assert_eq!(ax_name(&runtime, label).as_deref(), Some(KEY_LABEL));

        // Below: committed geometry places the help under BOTH the label and
        // the input (the Column stacks top-to-bottom).
        let lb = bounds_of(&runtime, label).expect("label committed");
        let ib = bounds_of(&runtime, input).expect("input committed");
        let hb = bounds_of(&runtime, help).expect("help committed");
        assert!(
            hb.origin.y > ib.origin.y,
            "help ({}) must sit BELOW the input ({})",
            hb.origin.y,
            ib.origin.y
        );
        assert!(hb.origin.y > lb.origin.y, "help must sit below the label");

        // Subordinate: 11px help text lays out a SMALLER line box than the
        // 14px body label — a band-aid rendering the help at body size fails.
        assert!(
            hb.size.height < lb.size.height,
            "help line box ({}) must be smaller than the 14px label line box ({})",
            hb.size.height,
            lb.size.height
        );
    });
}

// ─── (b) AX — described_by wired + published ────────────────────────────────

#[test]
fn help_text_publishes_as_described_by() {
    on_main(|| {
        let (runtime, _id, kids) = mount(
            wid(5502),
            KeyForm {
                key: Signal::new(String::new()),
                fail: false,
            },
        );
        let (input, help) = (kids[1], kids[2]);
        assert_eq!(
            runtime.arena().accessibility_described_by_of(input),
            Some(help),
            "the input's described_by edge targets its help Text"
        );
        // Real publish path emits the relation (help Text is non-empty ⇒
        // present ⇒ NOT gated off).
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let input_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == accesskit::NodeId(input.raw().get()))
            .map(|(_, n)| n)
            .expect("the input publishes");
        assert_eq!(
            input_node.described_by(),
            &[accesskit::NodeId(help.raw().get())],
            "the activation snapshot links the input to its help Text via described_by"
        );
    });
}

// ─── (c) BYTE-IDENTICAL — no help_text ⇒ no extra child, no edge ─────────────

#[test]
fn no_help_text_is_byte_identical() {
    on_main(|| {
        let (runtime, _id, kids) = mount(
            wid(5503),
            NameForm {
                name: Signal::new(String::new()),
            },
        );
        // Row shape WITHOUT help: [label, input, error, form_wide, action] — 5.
        assert_eq!(
            kids.len(),
            5,
            "a help-less field appends NO help child (no reserved empty row): \
             [label, input, error, form_wide_error, action_row]"
        );
        let (input, third) = (kids[1], kids[2]);
        // The child right after the input is the (empty) ERROR Text, not a help
        // Text — proven by it publishing NO name (empty Text) AND carrying the
        // error_message edge.
        assert_eq!(
            ax_name(&runtime, third),
            None,
            "index 2 is the empty error Text (no help child was inserted)"
        );
        assert_eq!(
            runtime.arena().accessibility_error_message_of(input),
            Some(third),
            "the error edge targets index 2 directly — no help child shifted it"
        );
        assert_eq!(
            runtime.arena().accessibility_described_by_of(input),
            None,
            "a help-less input carries NO described_by edge"
        );
    });
}

// ─── (d) COEXIST / STACKING — help + validation error together ──────────────

#[test]
fn help_and_validation_error_coexist_and_stack() {
    on_main(|| {
        let (mut runtime, _id, kids) = mount(
            wid(5504),
            KeyForm {
                key: Signal::new(String::new()),
                fail: true,
            },
        );
        let (input, help, error) = (kids[1], kids[2], kids[3]);
        // Drive an active field-scoped validation error through the real Apply
        // path (`KeyForm { fail: true }` ⇒ `validate` returns `Err`, so
        // `try_apply` populates `last_error` and the dialog STAYS OPEN).
        drive_apply_error(&runtime, _id);
        SignalRuntime::flush();
        tick(&mut runtime);
        tick(&mut runtime);

        // Both render non-empty: help (persistent) AND error (on failure).
        assert_eq!(
            ax_name(&runtime, help).as_deref(),
            Some(KEY_HELP),
            "the persistent help line still renders under an active error"
        );
        assert_eq!(
            ax_name(&runtime, error).as_deref(),
            Some(KEY_ERR),
            "the validation error renders below the help line"
        );
        // Stacking: help ABOVE error (help child precedes error child).
        let hb = bounds_of(&runtime, help).expect("help committed");
        let eb = bounds_of(&runtime, error).expect("error committed");
        assert!(
            hb.origin.y < eb.origin.y,
            "help ({}) stacks ABOVE the error ({}) — persistent hint over the failure",
            hb.origin.y,
            eb.origin.y
        );
        // Both relations coexist on the input, and publish together.
        assert_eq!(
            runtime.arena().accessibility_described_by_of(input),
            Some(help)
        );
        assert_eq!(
            runtime.arena().accessibility_error_message_of(input),
            Some(error)
        );
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let input_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == accesskit::NodeId(input.raw().get()))
            .map(|(_, n)| n)
            .expect("input publishes");
        assert_eq!(
            input_node.described_by(),
            &[accesskit::NodeId(help.raw().get())],
            "described_by (help) survives alongside an active error"
        );
        assert_eq!(input_node.invalid(), Some(accesskit::Invalid::True));
        assert_eq!(
            input_node.error_message(),
            Some(accesskit::NodeId(error.raw().get())),
            "error_message (validation) publishes together with the help hint"
        );
    });
}

/// Drive an active field-scoped validation error into the mounted dialog by
/// invoking its Apply path (which calls `validate()` → `Err` for `KeyForm`
/// with `fail = true`, populating `last_error`). Reached through the arena's
/// `&dyn Any` downcast idiom.
fn drive_apply_error(runtime: &Runtime, dialog_id: WidgetId) {
    let arena = runtime.arena();
    let dlg = (arena.get(dialog_id).expect("dialog retrievable") as &dyn Any)
        .downcast_ref::<FormDialog<KeyForm>>()
        .expect("arena widget downcasts to FormDialog<KeyForm>");
    dlg.try_apply();
}

// ─── (e) TOGGLE — described_by on the Checkbox ──────────────────────────────

#[test]
fn toggle_help_text_wires_described_by_on_checkbox() {
    on_main(|| {
        let (runtime, _id, kids) = mount(
            wid(5505),
            ToggleForm {
                on: Signal::new(false),
            },
        );
        // Toggle row with help: [checkbox, help, error, form_wide, action].
        assert!(kids.len() >= 3, "toggle row: [checkbox, help, error, …]");
        let (checkbox, help) = (kids[0], kids[1]);
        assert_eq!(
            ax_name(&runtime, help).as_deref(),
            Some("We email at most once a month."),
            "the child after the checkbox is the help Text"
        );
        assert_eq!(
            runtime.arena().accessibility_described_by_of(checkbox),
            Some(help),
            "a Toggle's Checkbox carries the described_by edge to its help Text"
        );
    });
}
