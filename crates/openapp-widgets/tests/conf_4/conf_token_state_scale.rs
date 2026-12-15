//! A state-slot declaration resolves before the one accessibility multiplier.
use openapp_style::{
    resolve_style_slots, resolve_style_slots_for_layout, AccessibilityPreferences, ComputedStyle,
    PseudoStates, Style, StyleProps, StyleSlots, Theme,
};

#[test]
fn every_active_font_slot_scales_once_in_measure_and_paint() {
    let parent = ComputedStyle::from_theme(&Theme::light());
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = 1.75;
    for slot in ["hover", "focus", "active", "selected", "disabled"] {
        let declaration: StyleProps = Style::default().with_font_size(20.0).into();
        let mut slots = StyleSlots::default();
        let mut state = PseudoStates::default();
        match slot {
            "hover" => {
                slots.hover = Some(declaration);
                state = state.with_hover(true);
            }
            "focus" => {
                slots.focus = Some(declaration);
                state = state.with_focus(true);
                state = state.with_focus_visible(true);
            }
            "active" => {
                slots.active = Some(declaration);
                state = state.with_active(true);
            }
            "selected" => {
                slots.selected = Some(declaration);
                state = state.with_selected(true);
            }
            "disabled" => {
                slots.disabled = Some(declaration);
                state = state.with_disabled(true);
            }
            _ => unreachable!(),
        }
        for (name, resolved) in [
            (
                "paint",
                resolve_style_slots(&parent, &slots, &StyleSlots::default(), prefs, state),
            ),
            (
                "measure",
                resolve_style_slots_for_layout(
                    &parent,
                    &slots,
                    &StyleSlots::default(),
                    prefs,
                    state,
                ),
            ),
        ] {
            assert_eq!(
                resolved.font_size,
                20.0 * prefs.text_scale,
                "{slot} {name}: state font values must not bypass the one scale step"
            );
        }
    }
}

#[test]
fn raw_style_finitizing_and_property_inheritance_keep_their_distinct_fallbacks() {
    let mut parent = ComputedStyle::from_theme(&Theme::light());
    parent.font_size = 32.0;
    let raw = Style::default().with_font_size(openapp_style::FontSize::Px(f32::NAN));
    assert_eq!(
        openapp_style::cascade(&parent, &raw).font_size,
        ComputedStyle::root_default().font_size,
        "raw Style keeps its existing finitize-to-default contract"
    );
    let slots = StyleSlots::default().with_base(raw.into());
    assert_eq!(
        resolve_style_slots(
            &parent,
            &slots,
            &StyleSlots::default(),
            Default::default(),
            Default::default()
        )
        .font_size,
        32.0,
        "invalid property declarations still inherit rather than replacing the parent"
    );
}
