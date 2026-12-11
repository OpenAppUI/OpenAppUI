//! a11y-default-names Card J — `SelectableRow` CHILD-DERIVED naming.
//!
//! # What this pins
//!
//! A list row's name is its content — `selectable_row(text("Inbox"))` must
//! announce "Inbox" with zero a11y calls. Mechanism: the row publishes by
//! default (ListItem + selected state) and its `labelled_by` DEFAULTS to
//! the content child; the consumer computes the row's announced name from
//! the content node's own label (own-label-first, so an explicit
//! `.accessibility_label` still wins).
//!
//! Arms:
//!   (a) `selectable_row(text("Inbox"))` → ListItem node + the publish path
//!       carries `labelled_by == [content Text NodeId]`; the audit does NOT
//!       flag the row;
//!   (b) selected state survives the flip (regression);
//!   (c) an explicit `.accessibility_label` still names the row directly
//!       (own-label-first at the consumer; the node carries the name).
//!
//! ## Why RED pre-Card-J
//!
//! The row gated `None` without an a11y builder — (a) fails on
//! `expect("publishes by default")`.
//!
//! ## AP#18 revert-replay
//!
//! Dropping the `.or(self.content_id)` default in the row's
//! `accessibility_labelled_by` re-REDs (a)'s relation + audit arms while
//! (b)/(c) stay green.
//!
//! ## DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_widget::{a11y_audit, Runtime};
use openapp_widgets::Accessible as _;
use openapp_widgets::{selectable_row, text};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

fn wid(n: u64) -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(n).unwrap())
}

/// (a) — child-derived naming end to end.
#[test]
fn row_names_itself_from_its_content_text() {
    on_main(|| {
        let mut runtime = Runtime::new(wid(4601));
        let row = runtime.scope_run(|| selectable_row(text("Inbox")));
        let (row_id, _h) = runtime.insert_dyn_scoped(Box::new(row));
        runtime.set_root(row_id);
        runtime.layout(Size {
            width: 300.0,
            height: 40.0,
        });
        let arena = runtime.arena();
        let node = arena
            .get(row_id)
            .expect("row in arena")
            .accessibility()
            .expect("rows publish by default (Card J)");
        assert_eq!(node.role, openapp_a11y::AxRole::ListItem);
        let mut kids = Vec::new();
        arena.get(row_id).expect("row").children(&mut kids);
        assert_eq!(kids.len(), 1, "the content Text is the row's child");
        let content_id = kids[0];
        assert_eq!(
            arena.accessibility_labelled_by_of(row_id),
            Some(content_id),
            "the row's labelled_by DEFAULTS to its content child"
        );
        drop(arena);
        let update = runtime.publish_full_ax_tree().into_accesskit();
        let row_node = update
            .nodes
            .iter()
            .find(|(id, _)| *id == accesskit::NodeId(row_id.raw().get()))
            .map(|(_, n)| n)
            .expect("row publishes");
        assert_eq!(
            row_node.labelled_by(),
            &[accesskit::NodeId(content_id.raw().get())],
            "the publish path carries the content relation — the consumer \
             announces the row as its content text"
        );
        assert!(
            !a11y_audit(&runtime).iter().any(|(id, _)| *id == row_id),
            "a content-named row is NAMED — the audit must not flag it"
        );
    });
}

/// (b) — the selected-state carry survives the flip.
#[test]
fn selected_state_survives_the_default_publish_flip() {
    on_main(|| {
        let mut runtime = Runtime::new(wid(4602));
        let row = runtime.scope_run(|| selectable_row(text("Inbox")));
        let (row_id, _h) = runtime.insert_dyn_scoped(Box::new(row));
        runtime.set_root(row_id);
        let arena = runtime.arena();
        let node = arena
            .get(row_id)
            .expect("row")
            .accessibility()
            .expect("publishes");
        assert!(
            !node.state.selected,
            "unselected by default; the state slot rides the node unchanged"
        );
    });
}

/// (c) — an explicit label still wins (own-label-first at the consumer).
#[test]
fn explicit_label_still_names_the_row_directly() {
    on_main(|| {
        let mut runtime = Runtime::new(wid(4603));
        let row = runtime
            .scope_run(|| selectable_row(text("Inbox")).accessibility_label("Primary inbox"));
        let (row_id, _h) = runtime.insert_dyn_scoped(Box::new(row));
        runtime.set_root(row_id);
        // The node AS PUBLISHED (w5-160: the declared name is folded in by the
        // runtime).
        let node = crate::common::published_node(&runtime, row_id).expect("publishes");
        assert_eq!(
            node.name.as_deref(),
            Some("Primary inbox"),
            "the explicit label rides the node's OWN name — the consumer's \
             own-label-first computation makes it win over the relation"
        );
    });
}
