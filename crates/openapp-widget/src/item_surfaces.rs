//! styleable-adoption family 4 — the ONE item resolver.
//!
//! An ITEM HOST (a segmented control, a tab bar, a list, a menu …) carries ONE
//! [`StyleSlots`] stack and paints several surfaces from it whose states
//! differ: its own box, the ONE item under the pointer, and the item(s) whose
//! persistent ON state is set. The runtime's pseudo-state bits land on the
//! HOST node (the items are host-painted), so a host that resolved its stack
//! once would wash the whole box on hover and paint every item selected. This
//! module is the one place that splits the host's live states per surface;
//! every host calls [`ItemSurfaces::resolve`] instead of assembling the split
//! itself (conformance arm
//! `every_item_host_resolves_its_items_through_the_one_item_resolver`).

use openapp_style::{
    resolve_style_slots, AccessibilityPreferences, ComputedStyle, PseudoStates, StyleProps,
    StyleSlots,
};

/// The surfaces an item host paints from its one slot stack, each resolved
/// once through [`resolve_style_slots`] (cascade < stock pack < declared base <
/// live states).
///
/// Every surface keeps the host's `focus` / `focus_visible` / `disabled` bits:
/// those belong to the whole widget. Pointer bits (`hover` / `active` /
/// `pressed`) reach [`Self::pointer`] only, and `selected` reaches
/// [`Self::selected`] only.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ItemSurfaces {
    /// The host's BOX — no pointer state, nothing selected: its fill, radius,
    /// focus ring, and (as `color`) the resting item ink.
    pub base: ComputedStyle,
    /// The item under the LIVE pointer, resolved through the `hover` / `active`
    /// slots; `None` while no pointer state is live on the host.
    pub pointer: Option<ComputedStyle>,
    /// The item(s) whose persistent ON state is set, resolved through the
    /// `selected` slot.
    pub selected: ComputedStyle,
}

impl ItemSurfaces {
    /// The three surfaces, already resolved by the host.
    pub fn new(
        base: ComputedStyle,
        pointer: Option<ComputedStyle>,
        selected: ComputedStyle,
    ) -> Self {
        Self {
            base,
            pointer,
            selected,
        }
    }

    /// Resolve the host's `slots` over `fallback` (its stock pack) for each
    /// surface, from the host node's live `states` (their `selected` bit is
    /// ignored: which items are ON is the host's model, not a node bit).
    pub fn resolve(
        parent: &ComputedStyle,
        slots: &StyleSlots<StyleProps>,
        fallback: &StyleSlots,
        prefs: AccessibilityPreferences,
        states: PseudoStates,
    ) -> Self {
        let at = |pointer: bool, selected: bool| {
            states
                .with_hover(pointer && states.hover())
                .with_active(pointer && states.active())
                .with_pressed(pointer && states.pressed())
                .with_selected(selected)
        };
        let resolve = |states| resolve_style_slots(parent, slots, fallback, prefs, states);
        Self {
            base: resolve(at(false, false)),
            pointer: (states.hover() || states.active() || states.pressed())
                .then(|| resolve(at(true, false))),
            selected: resolve(at(false, true)),
        }
    }
}
