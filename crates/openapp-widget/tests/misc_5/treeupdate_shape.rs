//! P4.4 PLAN §8.5 #20 — `TreeUpdate` shape with 100 widgets / 5 dirty.
//!
//! # What this pins
//!
//! Per PLAN §8.5 #20 + the P4.4 card § Sub-deliverable I, the
//! step-10 publish must produce a `TreeUpdate` whose `nodes.len()`
//! equals the dirty-set size, NOT the arena size. Seeds 100 conceptual
//! widgets with 5 in the dirty set; asserts exactly 5 nodes in the
//! returned update. The shape pins the incremental contract per ARCH
//! §12.6:4795-4854.
//!
//! This test mirrors `seam_p4_4_ax_incremental_cost.rs` (diagnostic 1)
//! at a different shape (5 / 100 instead of 1 / 10000). Both pin the
//! same load-bearing invariant: publish emits one node per dirty
//! widget, never the full arena.

#![forbid(unsafe_code)]

use openapp_a11y::AccessibilityNode;

// Note: we use the `openapp_widget` re-export so this test exercises
// the same `pub use openapp_a11y::*` re-export shape that downstream
// consumers (the runtime step-10 site) take.
use openapp_geo::WidgetId;

use openapp_widget::{publish_ax_incremental_with_lookup, WindowAxState};
use std::num::NonZeroU64;

fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).expect("non-zero"))
}

// SEAM-TEST-TAXONOMY: cell=D3 × L8; kind=ship-gate; mechanism=publish_ax_incremental_with_lookup emits exactly state.ax_dirty_set.len() nodes (5 dirty out of 100 conceptual widgets) — NOT the full arena (PLAN §8.5 #20 + ARCH §12.6:4795-4854)
#[test]
fn treeupdate_emits_one_node_per_dirty_widget_at_5_of_100_shape() {
    let mut state = WindowAxState::new();
    // Conceptually 100 widgets exist; 5 are in the dirty set.
    for i in 1..=5_u64 {
        state.ax_dirty_set_mut().insert(wid(i));
    }
    // The lookup closure returns a valid AccessibilityNode for any
    // WidgetId the test seeds. Production code resolves via
    // `arena.get(id).and_then(|w| w.accessibility())`; the test stub
    // returns the same shape unconditionally for every dirty id.
    let update = publish_ax_incremental_with_lookup(
        &mut state,
        |_id| {
            Some(
                AccessibilityNode::new(openapp_a11y::AxRole::Button)
                    .with_name(Some("Test".to_string())),
            )
        },
        |_id| Vec::new(),
        |_id| None,
        |_id| openapp_widget::AxRelations::default(),
        None,
    );
    assert_eq!(
        update.nodes.len(),
        5,
        "TreeUpdate.nodes.len() must equal the dirty-set size (5), \
         not the conceptual arena size (100) — incremental publish \
         contract per ARCH §12.6:4812-4849"
    );
    assert!(
        state.ax_dirty_set().is_empty(),
        "dirty set cleared post-publish per PLAN §8.5 #50"
    );
    // Every dirty widget should now be published.
    assert_eq!(state.ax_published_nodes().len(), 5);
}
