//! **The pointer-within producers**: the one place the arena's
//! HOVER_WITHIN and ACTIVE_WITHIN bits are written.
//!
//! "The pointer is inside my subtree" is the hover twin of FOCUS_WITHIN. A
//! container whose content child is the leaf-most hit, and a popup's trigger
//! while the pointer is over the popup, read it. The runtime produces the fact
//! once, next to the leaf `HOVER` bit, on the same DECLARING chain
//! ([`Runtime::declaring_chains`]) the focus-within producer uses.

use super::*;

impl Runtime {
    /// Recompute `HOVER_WITHIN` for this window: clear it on the nodes the last
    /// pass stamped, and stamp it on the hovered node's strict declaring
    /// ancestors.
    ///
    /// Called at the hover choke point ([`Self::publish_physical_hover`], every
    /// hover re-resolution: pointer move, wheel, reconcile, leave), at the end
    /// of every dispatch completion, and once per real frame. A popup that
    /// mounts or dismisses, or a subtree that is hidden or reparented, moves
    /// the chain without a pointer move. An unchanged chain writes nothing, so
    /// an idle frame stays idle.
    ///
    /// **Hidden nodes.** The one hidden gate is the hit test: it never enters
    /// a node its container placed hidden ([`WidgetArena::is_hidden`]), so the
    /// hovered node is never inside a hidden subtree once the pointer is
    /// resolved. A hide re-resolves it in the same tick (`reconcile_pointer`
    /// runs on the new geometry), so the call from `layout` that runs between
    /// the hide and that re-resolution stamps a chain that is overwritten
    /// before anything reads the bits (the e2e_2 W3 guard pins every tick).
    ///
    /// A flip marks NOTHING dirty, as with FOCUS_WITHIN: every ancestor of the
    /// hovered node flips on a move, the window root included. A consumer
    /// holds its node's [`WidgetArena::pseudo_state_source`] and repaints from
    /// its write.
    pub(crate) fn produce_hover_within_bits(&self) {
        let hovered = self.hovered_widget.get();
        let chain: Vec<WidgetId> = match hovered {
            Some(id) => {
                let arena = self.arena.borrow();
                self.declaring_chains(&arena, crate::OverlayOrigin::Node(id))
                    .into_iter()
                    .flatten()
                    .skip(1)
                    .collect()
            }
            None => Vec::new(),
        };
        if *self.hover_within_nodes.borrow() == chain {
            return;
        }
        let previous = std::mem::replace(&mut *self.hover_within_nodes.borrow_mut(), chain.clone());
        let arena = self.arena.borrow();
        for id in previous.iter().filter(|id| !chain.contains(id)) {
            arena.set_pseudo_state_bit(*id, pseudo::HOVER_WITHIN, false);
        }
        for id in &chain {
            arena.set_pseudo_state_bit(*id, pseudo::HOVER_WITHIN, true);
        }
    }
    /// Derived chain cache, never a second press authority. The sole
    /// press holder is mouse_down_target; publish only to subscribed consumers.
    pub(crate) fn produce_active_within_bits(&self) {
        let pressed = self.mouse_down_target.get();
        let chain: Vec<WidgetId> = match pressed {
            Some(id) => {
                let arena = self.arena.borrow();
                self.declaring_chains(&arena, crate::OverlayOrigin::Node(id))
                    .into_iter()
                    .flatten()
                    .skip(1)
                    .collect()
            }
            None => Vec::new(),
        };
        if *self.active_within_nodes.borrow() == chain {
            return;
        }
        let previous =
            std::mem::replace(&mut *self.active_within_nodes.borrow_mut(), chain.clone());
        let arena = self.arena.borrow();
        for id in previous.iter().filter(|id| !chain.contains(id)) {
            arena.set_pseudo_state_bit(*id, pseudo::ACTIVE_WITHIN, false);
        }
        for id in &chain {
            arena.set_pseudo_state_bit(*id, pseudo::ACTIVE_WITHIN, true);
        }
    }
}
