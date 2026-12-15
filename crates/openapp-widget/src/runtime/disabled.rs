//! **The DISABLED producer** — the one place the arena's
//! `pseudo::DISABLED` / `pseudo::DISABLED_INHERITED` bits are written.
//!
//! Every widget that can be disabled declares ONE input,
//! [`crate::Widget::disabled_source`]; a layout container's `.disabled(..)`
//! declares it for its whole subtree. This pass walks the window's trees
//! top-down and writes, per node:
//!
//! - `DISABLED` = own input OR any ancestor's — the bit focus, input routing,
//!   the cursor, accessibility and paint all read;
//! - `DISABLED_INHERITED` = an ANCESTOR is disabled — so the dimming look can
//!   be applied once, at the subtree root, instead of compounding per level.
//!
//! It runs before the tab ring is rebuilt, so the ring, the hit-test consumers
//! and the first paint all see this frame's value. Before this pass the bit was
//! written inside `paint`, so nothing that ran earlier could see it.

use super::*;

impl Runtime {
    /// Recompute `DISABLED` / `DISABLED_INHERITED` for every node of this
    /// window.
    ///
    /// Uses the shared State root snapshot and arena `children()` to read
    /// every eligible node once, including a retained root when the main tree
    /// is absent. A non-main root inherits from its actual arena parent; its
    /// cascade origin is not an interaction-state parent. Ancestors are visited
    /// first; the connected root keeps its boundary even when it is a modal.
    ///
    /// Each node's own input is read inside that node's tracking scope under
    /// [`FieldTag::InteractionState`], so flipping a `.disabled(..)` signal
    /// requests a frame (paint + accessibility, never a relayout) and this pass
    /// picks the new value up on it.
    ///
    /// A bit that changes marks the node paint-dirty and accessibility-dirty,
    /// the same way a focus transition does. A subtree queued for removal is
    /// skipped (its build scope may already be gone).
    pub(crate) fn produce_disabled_bits(&self) {
        let roots = self.live_roots(RootPurpose::State);
        let _owner_scope = SignalRuntime::push_subscription_owner(self.window_id.raw().get());

        let mut changed: Vec<WidgetId> = Vec::new();
        {
            let arena = self.arena.borrow();
            let mut stack: Vec<(WidgetId, bool)> = Vec::new();
            let mut child_buf: Vec<WidgetId> = Vec::with_capacity(16);
            let mut visited = std::collections::HashSet::new();
            for root in roots {
                let inherited = Some(root.id) != self.root
                    && arena
                        .parent_of(root.id)
                        .is_some_and(|parent| node_is_disabled(&arena, parent));
                stack.push((root.id, inherited));
                while let Some((id, inherited)) = stack.pop() {
                    if arena.state(id) == crate::NodeState::Dropping || !visited.insert(id) {
                        continue;
                    }
                    let Some(widget) = arena.get(id) else {
                        continue;
                    };
                    let own = widget.disabled_source().is_some_and(|source| {
                        let _tracking =
                            SignalRuntime::push_widget_tracking(id, FieldTag::InteractionState);
                        source.get()
                    });
                    let combined = own || inherited;
                    let flipped_disabled =
                        arena.set_pseudo_state_bit(id, pseudo::DISABLED, combined);
                    let flipped_inherited =
                        arena.set_pseudo_state_bit(id, pseudo::DISABLED_INHERITED, inherited);
                    if flipped_disabled || flipped_inherited {
                        changed.push(id);
                    }
                    child_buf.clear();
                    arena.structural_children(id, &mut child_buf);
                    // Reversed so `pop` visits children in document order.
                    stack.extend(child_buf.iter().rev().map(|child| (*child, combined)));
                }
            }
        }

        if changed.is_empty() {
            return;
        }
        let ax_inactive = self.ax_demand_inactive();
        for id in changed {
            openapp_trace::event!(
                "runtime::disabled_changed",
                "widget" => id.raw().get(),
            );
            self.mark_paint_dirty(id);
            self.arena
                .borrow()
                .with_dirty_bits(id, |bits| bits.mark_accessibility());
            if !ax_inactive {
                self.ax_state.borrow_mut().ax_dirty_set.insert(id);
            }
        }
    }
}
