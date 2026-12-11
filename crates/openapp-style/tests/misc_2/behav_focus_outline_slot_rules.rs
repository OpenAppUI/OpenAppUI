//! **focus-outline** — the style-side rules of the focus ring.
//!
//! * **Keyboard-only ring (F2).** The `:focus` overlay's `outline` applies
//!   only while `PseudoStates::focus_visible` is set; every other field of
//!   the overlay applies on any focus.
//! * **The focus-ring exception to whole-slot replace (F4).** A user `focus`
//!   slot that leaves `outline` unset keeps the palette's ring; only
//!   `outline: Some(Outline::NONE)` removes it; a user outline replaces it.
//! * **Every stock control pack carries the ring** in its focus slot, and the
//!   ring follows the `focus_ring` tokens (ThemeSpec, theme diff,
//!   increase-contrast).

use openapp_paint::{Color, Paint};
use openapp_style::defaults::{self, focus_outline, ButtonVariantKind as V};
use openapp_style::{
    apply_pseudo_states, resolve_style_slots, theme_diff_tag, AccessibilityPreferences, ColorRole,
    ComputedStyle, FieldTag, FocusRing, Outline, PseudoStates, ResolvedOutline, Style, StyleSlots,
    Theme, ThemeSpec,
};

const FILL: Color = Color::rgb(0x12, 0x34, 0x56);

fn ring(c: Color) -> Outline {
    Outline::new(3.0, 1.0, c)
}

/// A node's ring, read through the ONE door under the theme these arms
/// resolve with.
fn ring_on(cs: &ComputedStyle) -> ResolvedOutline {
    cs.outline(&Theme::light())
}

/// A declared ring as that door paints it.
fn painted(o: Outline) -> ResolvedOutline {
    o.resolve(&Theme::light())
}

fn solid(p: &Paint) -> Option<Color> {
    match p {
        Paint::Solid(c) => Some(*c),
        _ => None,
    }
}

fn focused(visible: bool) -> PseudoStates {
    PseudoStates::new()
        .with_focus(true)
        .with_focus_visible(visible)
}

#[test]
fn the_focus_overlay_outline_is_keyboard_only_its_other_fields_are_not() {
    let overlay = Style::default()
        .with_background(FILL)
        .with_outline(ring(Color::rgb(0, 0, 0xFF)));
    let base = ComputedStyle::root_default();
    let pointer = apply_pseudo_states(
        &base,
        None,
        Some(&overlay),
        None,
        None,
        None,
        focused(false),
    );
    assert_eq!(
        solid(&pointer.fill(&Theme::light())),
        Some(FILL),
        "background on any focus"
    );
    assert_eq!(
        ring_on(&pointer),
        painted(Outline::NONE),
        "no ring for pointer focus"
    );
    let keyboard =
        apply_pseudo_states(&base, None, Some(&overlay), None, None, None, focused(true));
    assert_eq!(solid(&keyboard.fill(&Theme::light())), Some(FILL));
    assert_eq!(
        ring_on(&keyboard),
        painted(ring(Color::rgb(0, 0, 0xFF))),
        "ring for keyboard focus"
    );
    // focus_visible alone (no focus) applies nothing.
    let stray = apply_pseudo_states(
        &base,
        None,
        Some(&overlay),
        None,
        None,
        None,
        PseudoStates::new().with_focus_visible(true),
    );
    assert_eq!(ring_on(&stray), painted(Outline::NONE));
}

fn resolve(user_focus: Option<Style>, states: PseudoStates) -> ComputedStyle {
    let theme = Theme::light();
    let fallback = defaults::button_slots(&theme, V::Primary);
    let mut slots = StyleSlots::default();
    slots.focus = user_focus;
    let slots = openapp_style::StyleSlots::<openapp_style::StyleProps>::from(slots);
    resolve_style_slots(
        &ComputedStyle::from_theme(&theme),
        &slots,
        &fallback,
        AccessibilityPreferences::default(),
        states,
    )
}

#[test]
fn a_user_focus_slot_without_an_outline_keeps_the_stock_ring() {
    let stock = focus_outline(&Theme::light());
    let out = resolve(Some(Style::default().with_background(FILL)), focused(true));
    assert_eq!(
        solid(&out.fill(&Theme::light())),
        Some(FILL),
        "the user focus fill applies"
    );
    assert_eq!(
        ring_on(&out),
        painted(stock),
        "styling focus must not drop the keyboard ring"
    );
    // And it is still keyboard-only.
    let pointer = resolve(Some(Style::default().with_background(FILL)), focused(false));
    assert_eq!(ring_on(&pointer), painted(Outline::NONE));
}

#[test]
fn outline_none_removes_the_stock_ring_and_a_user_outline_replaces_it() {
    let removed = resolve(
        Some(Style::default().with_outline(Outline::NONE)),
        focused(true),
    );
    assert_eq!(
        ring_on(&removed),
        painted(Outline::NONE),
        "explicit removal"
    );
    let custom = ring(Color::rgb(0xFF, 0, 0));
    let replaced = resolve(Some(Style::default().with_outline(custom)), focused(true));
    assert_eq!(ring_on(&replaced), painted(custom));
    // No user slot: the stock slot applies whole.
    assert_eq!(
        ring_on(&resolve(None, focused(true))),
        painted(focus_outline(&Theme::light()))
    );
    // Not focused: no ring from any source.
    assert_eq!(
        ring_on(&resolve(None, PseudoStates::default())),
        painted(Outline::NONE)
    );
}

/// role-valued-colors: a ring declared with a colour ROLE reaches the painter
/// as the role resolved against the theme that READS it — the door's whole
/// point. Two themes, one resolved style, two different rings; and the same
/// ring declared as the light theme's literal stays put under the dark one,
/// so the arm cannot pass on a door that ignores its theme.
#[test]
fn a_role_valued_ring_resolves_at_the_door_against_the_reading_theme() {
    let (light, dark) = (Theme::light(), Theme::dark());
    let out = resolve(
        Some(Style::default().with_outline(Outline::new(3.0, 1.0, ColorRole::OnBackground))),
        focused(true),
    );
    assert_eq!(out.outline(&light).color, light.on_background);
    assert_eq!(out.outline(&dark).color, dark.on_background);
    assert_ne!(
        light.on_background, dark.on_background,
        "the stock themes must differ for this arm to bite"
    );
    let literal = resolve(
        Some(Style::default().with_outline(Outline::new(3.0, 1.0, light.on_background))),
        focused(true),
    );
    assert_eq!(
        literal.outline(&dark).color,
        light.on_background,
        "a literal ignores the theme"
    );
}

#[test]
fn every_stock_button_pack_focus_slot_is_the_ring() {
    for theme in [Theme::light(), Theme::dark(), Theme::devtools_graphite()] {
        for v in [V::Primary, V::Secondary, V::Destructive, V::Toolbar] {
            let focus = defaults::button_slots(&theme, v).focus.expect("focus slot");
            assert_eq!(focus.outline, Some(focus_outline(&theme)), "{v:?}");
        }
    }
}

#[test]
fn the_ring_follows_the_focus_ring_tokens_and_primary() {
    let stock = Theme::light();
    assert_eq!(stock.focus_ring, FocusRing::baseline());
    assert_eq!(
        (stock.focus_ring.width, stock.focus_ring.offset),
        (2.0, 2.0)
    );

    let spec = ThemeSpec::from_roles(stock.clone(), false)
        .with_focus_ring(FocusRing::baseline().with_width(4.0).with_offset(-1.0));
    let moved = spec.resolve();
    let o = focus_outline(&moved);
    assert_eq!((o.width, o.offset), (4.0, -1.0));
    assert_eq!(
        theme_diff_tag(&stock, &moved),
        Some(FieldTag::PaintOnly),
        "the ring never moves layout"
    );

    let mut branded = stock.clone();
    branded.primary = Color::rgb(0x00, 0x66, 0x33);
    assert_eq!(
        focus_outline(&branded).resolve(&branded).color,
        branded.primary
    );
}

#[test]
fn increase_contrast_widens_the_ring_to_at_least_three_pixels() {
    let mut prefs = AccessibilityPreferences::default();
    prefs.increase_contrast = true;
    for theme in [Theme::light(), Theme::dark()] {
        let adapted = theme.adapted_for_accessibility(&prefs);
        assert_eq!(adapted.focus_ring.width, 3.0, "one wider than stock");
        assert_eq!(adapted.focus_ring.offset, theme.focus_ring.offset);
        // A floor, not an increment: adapting twice changes nothing.
        let twice = adapted.adapted_for_accessibility(&prefs);
        assert_eq!(twice.focus_ring, adapted.focus_ring);
    }
    // An already-wider ring is kept.
    let mut wide = Theme::light();
    wide.focus_ring.width = 5.0;
    assert_eq!(wide.adapted_for_accessibility(&prefs).focus_ring.width, 5.0);
    // A hostile width is left alone (the ring hardens it to "none").
    let mut hostile = Theme::light();
    hostile.focus_ring.width = f32::NAN;
    let adapted = hostile.adapted_for_accessibility(&prefs);
    assert!(adapted.focus_ring.width.is_nan());
    assert!(!focus_outline(&adapted).resolve(&adapted).is_visible());
}
