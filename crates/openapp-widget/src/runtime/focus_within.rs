//! **The FOCUS_WITHIN producer** — the one
//! place the arena's `pseudo::FOCUS_WITHIN` bit is written.
//!
//! A composite whose keyboard focus holder is an internal part (NumberField's
//! embedded field, a picker whose open popup holds the search field) shows its
//! own focus look while that part holds focus. Before this pass each such
//! composite kept a PRIVATE mirror of its part's focus; the runtime now
//! produces the fact once, the way it produces `FOCUS` and `DISABLED`.
//!
//! The bit sits on every STRICT ancestor of the focused node along its
//! DECLARING chain ([`Runtime::declaring_chains`]): the arena ancestors, and
//! across an overlay root the node that declared the overlay and its
//! ancestors — the same climb the overlay's style cascade takes, so a popup
//! reports focus to the trigger it inherits its style from.

use super::*;

impl Runtime {
    /// Recompute `FOCUS_WITHIN` for this window: clear it on the nodes the last
    /// pass stamped, stamp it on the focused node's strict declaring
    /// ancestors, with the focused node's `FOCUS_POINTER` (the acquisition
    /// modality) mirrored alongside.
    ///
    /// Called at the focus-transition choke point
    /// ([`Self::apply_focus_transition_pseudo_state`]), at the end of every
    /// dispatch completion (after its popup mounts / dismissals settle) and
    /// once per real frame after the tab ring is rebuilt — a popup that mounts
    /// or dismisses, or a subtree that is reparented, moves the chain without
    /// a focus transition. An unchanged chain writes nothing, so an idle frame
    /// stays idle.
    ///
    /// A flip marks NOTHING dirty by itself. Every ancestor of the focused node
    /// flips on a focus move, the window root included, and marking them would
    /// repaint the whole window on every Tab. A consumer subscribes instead: it
    /// holds its node's [`WidgetArena::pseudo_state_source`] (taken at mount)
    /// and reads it in paint, so the source's write repaints exactly the nodes
    /// that paint from the bit. Accessibility is untouched: AT announces the
    /// focused node itself.
    pub(crate) fn produce_focus_within_bits(&self) {
        let focused = self.focus.focused().map(|h| h.id());
        let chain: Vec<WidgetId> = match focused {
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
        let previous = std::mem::replace(&mut *self.focus_within_nodes.borrow_mut(), chain.clone());
        let arena = self.arena.borrow();
        // The focus inside keeps its ACQUISITION MODALITY: the focused node's
        // `FOCUS_POINTER` is mirrored onto the chain, so a composite that folds
        // focus inside into its own focus look keeps the focus-visible
        // discipline (a click-opened picker shows no ring, a keyboard-opened
        // one does). Unambiguous: a chain node never holds `FOCUS` itself.
        let pointer =
            focused.is_some_and(|id| arena.pseudo_state_bits(id) & pseudo::FOCUS_POINTER != 0);
        for id in previous.iter().filter(|id| !chain.contains(id)) {
            arena.set_pseudo_state_bit(*id, pseudo::FOCUS_WITHIN, false);
            // A node that LEFT the chain because it now holds focus itself
            // (Esc hands focus back to the trigger) keeps the modality the
            // focus transition stamped on it.
            if arena.pseudo_state_bits(*id) & pseudo::FOCUS == 0 {
                arena.set_pseudo_state_bit(*id, pseudo::FOCUS_POINTER, false);
            }
        }
        // Every pass re-applies (the writes are dedup-gated): the chain can stay
        // the same while the modality changes (a click inside an open popup).
        for id in &chain {
            arena.set_pseudo_state_bit(*id, pseudo::FOCUS_WITHIN, true);
            arena.set_pseudo_state_bit(*id, pseudo::FOCUS_POINTER, pointer);
        }
    }
}
