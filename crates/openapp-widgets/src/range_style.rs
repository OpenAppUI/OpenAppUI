//! Shared range-control style resolution. Geometry and values remain with each control.
use openapp_geo::{ContentInsets, Insets};
use openapp_style::{
    AccessibilityPreferences, ComputedStyle, PseudoStates, StyleProps, StyleSlots, StyleTarget,
    Theme,
};
use openapp_widget::{ResolvedSurface, SurfacePaintState, SurfaceStyle};

pub(crate) fn supports(target: StyleTarget) -> bool {
    matches!(
        target,
        StyleTarget::Background
            | StyleTarget::Padding
            | StyleTarget::Border
            | StyleTarget::Shadow
            | StyleTarget::Outline
            | StyleTarget::Hover
            | StyleTarget::Focus
            | StyleTarget::Active
            | StyleTarget::Disabled
    )
}
pub(crate) fn states(read: crate::pseudo_state_paint::PseudoStateRead) -> PseudoStates {
    read.states()
}
pub(crate) fn resolve(
    parent: &ComputedStyle,
    slots: &StyleSlots<StyleProps>,
    fallback: &StyleSlots,
    states: PseudoStates,
) -> ComputedStyle {
    openapp_style::resolve_style_slots(
        parent,
        slots,
        fallback,
        AccessibilityPreferences::signal().get(),
        states,
    )
}
/// Resting padding defines the reservation, as in family 1's button content box.
pub(crate) fn padding(parent: &ComputedStyle, slots: &StyleSlots<StyleProps>) -> ContentInsets {
    ContentInsets::new(
        openapp_style::resolve_style_slots_for_layout(
            parent,
            slots,
            &StyleSlots::default(),
            AccessibilityPreferences::default(),
            PseudoStates::default(),
        )
        .padding,
    )
}
/// A kind-typed part overrides the primary surface's resolved property/state values.
pub(crate) fn surface(
    style: &ComputedStyle,
    part: &SurfaceStyle,
    theme: &Theme,
) -> ResolvedSurface {
    ResolvedSurface::new(
        part.resolve_background(style.fill(theme), theme),
        style.wash_ink(theme),
        part.resolve_border(style.declared_border().clone())
            .resolve(theme),
        part.resolve_shadow(*style.declared_shadow(), theme),
    )
}
pub(crate) fn disc<S>(
    center: openapp_geo::space::Point<S>,
    radius: f32,
) -> openapp_geo::space::Rect<S> {
    openapp_geo::space::Rect::new(
        center.x - radius,
        center.y - radius,
        radius * 2.0,
        radius * 2.0,
    )
}
/// Reserve every declared state shadow before the frame that first paints it.
pub(crate) fn overflow(
    effects: &[&SurfacePaintState],
    slots: &StyleSlots<StyleProps>,
    parts: &[&SurfaceStyle],
) -> Insets {
    let mut result = Insets::ZERO;
    for effect in effects {
        result = openapp_widget::union_overflow(result, effect.outline_reach());
        result = openapp_widget::union_overflow(result, effect.ink_reach());
        for shadow in slots.declared_shadows() {
            result = openapp_widget::union_overflow(result, effect.shadow_reach(&shadow));
        }
        for part in parts {
            if let Some(shadow) = &part.shadow {
                result = openapp_widget::union_overflow(result, effect.shadow_reach(&shadow.get()));
            }
        }
    }
    result
}
