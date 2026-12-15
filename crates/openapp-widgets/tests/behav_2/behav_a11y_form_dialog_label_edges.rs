//! a11y-default-names Card D — `FormDialog` label-edge wiring witnesses.
//!
//! # What this pins
//!
//! `FormDialog` already renders a label `Text` above every non-Toggle field
//! (the structural association has existed since Phase 3.2) — Card D wires
//! that association into the a11y tree: each non-Toggle input's
//! `labelled_by` edge points at its rendered label `Text`, so **every form
//! dialog ever written announces its field labels with ZERO caller a11y
//! calls** (the campaign's free-correctness tier).
//!
//! Arms (one mounted dialog: Text field + Number field + Toggle):
//!   (a) the Text-kind input's edge points at its "Email" label Text;
//!   (b) the Number-kind input's edge points at its "Quantity" label Text;
//!   (c) the Toggle row's Checkbox has NO edge (it paints its OWN label —
//!       wiring one would double-announce);
//!   (d) the REAL publish path emits the relation for (a) (spot-check
//!       through `publish_full_ax_tree`).
//!
//! ## Why RED pre-Card-D
//!
//! `register_children` never called any wiring — (a)/(b)/(d) fail on
//! their edge/relation assertions; (c) is a regression guard.
//!
//! ## AP#18 revert-replay
//!
//! Dropping the `wire_label_edges` call in
//! `FormDialog::register_children` re-REDs (a)/(b)/(d) while (c) stays
//! green (isolating the wiring from the pre-existing row structure).
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{FormDialog, FormError, FormField, FormFieldKind, FormFields};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

struct ThreeKinds {
    email: Signal<String>,
    qty: Signal<Option<f64>>,
    subscribed: Signal<bool>,
}

impl FormFields for ThreeKinds {
    type Values = ();
    fn values(&self) {}
    fn fields(&self) -> Vec<FormField> {
        vec![
            FormField::new("Email", FormFieldKind::text(self.email.clone()), false),
            FormField::new(
                "Quantity",
                FormFieldKind::number(self.qty.clone())
                    .with_min(0.0)
                    .with_max(100.0)
                    .with_step(1.0),
                false,
            ),
            FormField::new(
                "Subscribed",
                FormFieldKind::toggle(self.subscribed.clone()),
                false,
            ),
        ]
    }
    fn validate(&self) -> Result<(), FormError> {
        Ok(())
    }
}

/// Mount the dialog; return `(runtime, wrapper_kids)` — the wrapper's
/// ordered children (`[label, input, err, label, input, err, checkbox,
/// err, …]` per the `new()` build loop).
fn mount_dialog(window_id: WindowId) -> (Runtime, Vec<WidgetId>) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
    let mut runtime = Runtime::new(window_id);
    let dialog = runtime.scope_run(|| {
        let fields = ThreeKinds {
            email: Signal::new(String::new()),
            qty: Signal::new(Some(3.0)),
            subscribed: Signal::new(false),
        };
        // Intentionally UNtitled — a rendered title adds a header child, so the
        // FormDialog would expose [title, wrapper] and this label-edge witness
        // (which reaches the wrapper as the sole child) isolates the field
        // label→input edges. Title rendering is covered by behav_form_dialog_title.rs.
        FormDialog::new(Signal::new(true), fields)
    });
    let (dialog_id, _h) = runtime.insert_dyn_scoped(Box::new(dialog));
    runtime.set_root(dialog_id);
    runtime.layout(Size {
        width: 480.0,
        height: 400.0,
    });
    let arena = runtime.arena();
    let mut dialog_kids = Vec::new();
    arena
        .get(dialog_id)
        .expect("dialog in arena")
        .children(&mut dialog_kids);
    assert_eq!(
        dialog_kids.len(),
        1,
        "FormDialog exposes its wrapper Column"
    );
    let mut wrapper_kids = Vec::new();
    arena
        .get(dialog_kids[0])
        .expect("wrapper in arena")
        .children(&mut wrapper_kids);
    drop(arena);
    (runtime, wrapper_kids)
}

/// (a)+(b)+(c) — per-row edges: Text + Number wired, Toggle untouched.
#[test]
fn non_toggle_inputs_are_labelled_by_their_rendered_labels() {
    on_main(|| {
        let (runtime, kids) = mount_dialog(wid(4401));
        // Row shape per the build loop: Email [0,1,2] Quantity [3,4,5]
        // Toggle [6,7] then form-wide error + buttons.
        assert!(kids.len() >= 8, "wrapper carries the three field rows");
        let arena = runtime.arena();
        // (a) Text-kind input labelled by the "Email" Text.
        assert_eq!(
            arena.accessibility_labelled_by_of(kids[1]),
            Some(kids[0]),
            "the Text-kind input must be labelled_by its rendered label Text"
        );
        assert_eq!(
            arena
                .get(kids[0])
                .expect("email label")
                .accessibility()
                .expect("post-G14j a Text names itself")
                .name
                .as_deref(),
            Some("Email")
        );
        // (b) Number-kind input labelled by the "Quantity" Text.
        assert_eq!(
            arena.accessibility_labelled_by_of(kids[4]),
            Some(kids[3]),
            "the Number-kind input must be labelled_by its rendered label Text"
        );
        // (c) the Toggle Checkbox owns its label — NO edge.
        assert_eq!(
            arena.accessibility_labelled_by_of(kids[6]),
            None,
            "a Toggle row's Checkbox paints its OWN label — wiring an edge \
             would double-announce"
        );
    });
}

/// (e) Card G — every field row's ERROR EDGE is wired (input → its error
/// Text; Toggle checkbox → its error Text), and the publish DANGLING GATE
/// keeps the relation OFF the wire while the error Text is empty (an empty
/// Text publishes None post-G14j) — the relation appears exactly while a
/// validation error renders.
#[test]
fn error_edges_are_wired_and_gated_by_error_visibility() {
    on_main(|| {
        let (runtime, kids) = mount_dialog(wid(4403));
        let arena = runtime.arena();
        // Wired: Text row input → kids[2]; Number row input → kids[5];
        // Toggle checkbox → kids[7].
        assert_eq!(
            arena.accessibility_error_message_of(kids[1]),
            Some(kids[2]),
            "the Text-kind input's error edge targets its error Text"
        );
        assert_eq!(
            arena.accessibility_error_message_of(kids[4]),
            Some(kids[5]),
            "the Number-kind input's error edge targets its error Text"
        );
        assert_eq!(
            arena.accessibility_error_message_of(kids[6]),
            Some(kids[7]),
            "the Toggle Checkbox's error edge targets its error Text"
        );
        drop(arena);
        // Gate: no validation error yet ⇒ the error Texts are EMPTY ⇒ they
        // publish None ⇒ the relation must NOT reach the wire.
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let input_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == accesskit::NodeId(kids[1].raw().get()))
            .map(|(_, n)| n)
            .expect("input publishes");
        assert!(input_node.invalid().is_none());
        assert!(
            input_node.error_message().is_none(),
            "with no active validation error the error Text is empty (not \
             publishing), so the error_message relation must be GATED OFF \
             the wire — it appears exactly while an error renders"
        );
    });
}

/// (d) — the REAL publish path emits the relation for the Text field.
#[test]
fn publish_carries_the_form_field_relation() {
    on_main(|| {
        let (runtime, kids) = mount_dialog(wid(4402));
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let input_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == accesskit::NodeId(kids[1].raw().get()))
            .map(|(_, n)| n)
            .expect("the dialog's text input publishes (Card B default)");
        assert_eq!(
            input_node.labelled_by(),
            &[accesskit::NodeId(kids[0].raw().get())],
            "the activation snapshot must relation-link the form field to \
             its rendered label"
        );
    });
}
