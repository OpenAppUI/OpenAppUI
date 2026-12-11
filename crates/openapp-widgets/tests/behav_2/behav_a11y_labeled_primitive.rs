//! a11y-default-names Card C — `labeled(..)` form-row behavioral witnesses.
//!
//! # What this pins
//!
//! `labeled("Email", text_field(..))` is the campaign's ergonomic
//! load-bearer: the visually-obvious form row IS the accessible one. It
//! must (1) render label-above-control, (2) wire the control's
//! `labelled_by` edge, (3) carry that edge through the REAL publish path as
//! an AccessKit node relation, and (4) satisfy `a11y_audit` — a labeled
//! field is named, a bare one stays flagged (non-vacuity).
//!
//! Arms:
//!   (a) structure: the row mounts [label Text, control] in order;
//!   (b) the edge: the control's `accessibility_labelled_by()` is the
//!       label Text's WidgetId;
//!   (c) publish: `publish_full_ax_tree` emits the control node with
//!       `labelled_by == [label NodeId]` (the activation snapshot VoiceOver
//!       resolves names from);
//!   (d) audit: `a11y_audit` does NOT flag the labeled field, and DOES
//!       flag an identical bare field in the same tree (non-vacuity).
//!
//! ## Why RED pre-Card-C
//!
//! `labeled` does not exist (compile) / the edge is never wired — (b)/(c)
//! fail on their assertions, (d) fails on the not-flagged arm.
//!
//! ## AP#18 revert-replay
//!
//! Dropping the `set_accessibility_labelled_by` wiring in `labeled()`
//! re-REDs (b)/(c)/(d)-not-flagged while (a) stays green (isolating the
//! edge from the layout sugar).
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Size};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::EditHistory;
use openapp_widget::{a11y_audit, Runtime};
use openapp_widgets::{column, labeled, text_field};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// Mount `labeled("Email", field)` beside a BARE field; return
/// `(runtime, label_id, labeled_field_id, bare_field_id)`.
fn mount_form(
    window_id: WindowId,
) -> (
    Runtime,
    openapp_geo::WidgetId,
    openapp_geo::WidgetId,
    openapp_geo::WidgetId,
) {
    // TextField registration needs the REAL text-model registry.
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
    });
    let mut runtime = Runtime::new(window_id);
    let root = runtime.scope_run(|| {
        column()
            .child(labeled(
                "Email",
                text_field(EditHistory::new(openapp_text::GapBuffer::new())).build(),
            ))
            .child(text_field(EditHistory::new(openapp_text::GapBuffer::new())).build())
    });
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(root));
    runtime.set_root(root_id);
    runtime.layout(Size {
        width: 400.0,
        height: 200.0,
    });
    let arena = runtime.arena();
    let mut top = Vec::new();
    arena.get(root_id).expect("root").children(&mut top);
    assert_eq!(top.len(), 2, "outer column: [labeled row, bare field]");
    let (row_id, bare_id) = (top[0], top[1]);
    let mut row_kids = Vec::new();
    arena
        .get(row_id)
        .expect("labeled row")
        .children(&mut row_kids);
    assert_eq!(row_kids.len(), 2, "labeled row: [label Text, control]");
    let (label_id, field_id) = (row_kids[0], row_kids[1]);
    drop(arena);
    (runtime, label_id, field_id, bare_id)
}

/// (a)+(b) — structure + the wired edge.
#[test]
fn labeled_mounts_label_above_control_and_wires_the_edge() {
    on_main(|| {
        let (runtime, label_id, field_id, _bare) = mount_form(wid(4301));
        let arena = runtime.arena();
        // (a) the first row child is the label Text carrying the caption.
        let label_node = arena
            .get(label_id)
            .expect("label in arena")
            .accessibility()
            .expect("post-G14j a Text names itself");
        assert_eq!(label_node.name.as_deref(), Some("Email"));
        // (b) the control's association edge points at the label.
        assert_eq!(
            arena.accessibility_labelled_by_of(field_id),
            Some(label_id),
            "labeled(..) must wire the control's labelled_by edge to the \
             label Text (web <label for> parity)"
        );
    });
}

/// (c) — the REAL publish path carries the relation.
#[test]
fn publish_carries_the_labelled_by_relation() {
    on_main(|| {
        let (runtime, label_id, field_id, _bare) = mount_form(wid(4302));
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let field_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == accesskit::NodeId(field_id.raw().get()))
            .map(|(_, n)| n)
            .expect("labeled field publishes (Card B default)");
        assert_eq!(
            field_node.labelled_by(),
            &[accesskit::NodeId(label_id.raw().get())],
            "the activation snapshot must relation-link the field to its \
             label node — the consumer computes the announced name from it"
        );
    });
}

/// (d) — a labeled field satisfies the audit; a bare one stays flagged.
#[test]
fn audit_passes_labeled_field_and_still_flags_bare_field() {
    on_main(|| {
        let (runtime, _label, field_id, bare_id) = mount_form(wid(4303));
        let flagged = a11y_audit(&runtime);
        let flagged_ids: Vec<_> = flagged.iter().map(|(id, _)| *id).collect();
        assert!(
            !flagged_ids.contains(&field_id),
            "a labeled(..) field is NAMED (via the relation) — the audit \
             must not flag it"
        );
        assert!(
            flagged_ids.contains(&bare_id),
            "NON-VACUITY: the bare unlabeled field in the same tree IS \
             flagged — the audit still has teeth"
        );
    });
}

/// (e) Card I — the web `<label>` CLICK behavior: a click on the label
/// Text focuses the associated control (the association edge driving a
/// sighted-user win). The control's own clicks never reach the row's
/// bubble handler, so caret behavior is untouched.
#[test]
fn clicking_the_label_focuses_the_control() {
    on_main(|| {
        let (mut runtime, label_id, field_id, _bare) = mount_form(wid(4304));
        assert_ne!(
            runtime.focus().focused().map(|h| h.id()),
            Some(field_id),
            "control not focused before the click"
        );
        let label_rect = runtime
            .bounds_for_test_support()
            .get(label_id)
            .expect("label is bounds-registered post-layout");
        let p = Point::new(
            label_rect.origin.x + label_rect.size.width / 2.0,
            label_rect.origin.y + label_rect.size.height / 2.0,
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            runtime.focus().focused().map(|h| h.id()),
            Some(field_id),
            "clicking the LABEL must focus the associated control — the \
             labeled(..) row's bubble handler routes unhandled left-clicks \
             to the field (web <label> parity)"
        );
    });
}
