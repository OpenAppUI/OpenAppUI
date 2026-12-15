//! **w10 UNIT sweep (`with_theme` C1)** — `resolve_style_slots` composition
//! order + per-slot fallback (`with_theme` SPEC §Q9 / §Public API
//! `resolve_style_slots`). The per-widget golden parity arms of w10 land with
//! the D2 rewire (C3/C4); this file pins the pure resolver behavior C1 owns.
//!
//! Cases:
//!
//! - **canonical order** — base → hover → focus → active (the last-applied
//!   interactive overlay wins the `opacity` it sets; the base background is
//!   preserved throughout);
//! - **engaged two-phase (latched + pressed)** — the engaged overlay layers ON
//!   TOP of a transient press (`:active`), so its fields win over the press;
//! - **engaged + disabled ⇒ disabled wins** — the disabled overlay is applied
//!   LAST (ARCH §8.4), overriding the engaged overlay for the field it sets;
//! - **per-slot `slots.X.or(fallback.X)` replacement** — an explicit widget
//!   slot REPLACES the frame-palette slot; an unset slot falls back to it;
//! - **`Some(Style::default())` = explicit-none no-op** — replaces the palette
//!   overlay with an empty one, suppressing the themed overlay for that state;
//! - **text_scale once** — `cascade_with_accessibility` multiplies the font
//!   size exactly once inside the resolver.
//!
//! # RED-first evidence (AP#18 revert-replay)
//!
//! `resolve_style_slots` is NEW. RED confirmed by revert-replay:
//!
//! - Move the `:disabled` overlay from step (4) LAST into step (2) (pass
//!   `disabled` into the first `apply_pseudo_states`) ⇒
//!   `engaged_layers_over_press_then_disabled_wins` RED (engaged would win the
//!   opacity instead of disabled).
//! - Change the per-slot fallback from `slots.X.or(fallback.X)` to
//!   `fallback.X.or(slots.X)` ⇒ `explicit_slot_replaces_fallback` RED (the
//!   themed 0.9 hover would win over the explicit 0.3).
//! - Replace the engaged `apply_pseudo_states(active:true)` route with a plain
//!   pass-through (`after_press`) ⇒ `engaged_layers_over_press_then_disabled_wins`
//!   RED (the GREEN engaged background never appears).

use openapp_paint::{Color, Paint};
use openapp_style::Theme;
use openapp_style::{
    resolve_state_opacity, resolve_style_slots, AccessibilityPreferences, ComputedStyle,
    PseudoStates, Style, StyleProps, StyleSlots,
};

const RED: Color = Color::rgb(0xFF, 0x00, 0x00);
const GREEN: Color = Color::rgb(0x00, 0xFF, 0x00);

fn parent() -> ComputedStyle {
    ComputedStyle::root_default()
}

fn opacity_style(o: f32) -> Style {
    Style::default().with_opacity(o)
}

fn bg_opacity_style(c: Color, o: f32) -> Style {
    Style::default().with_background(c).with_opacity(o)
}

fn bg_color(cs: &ComputedStyle) -> Color {
    match cs.fill(&Theme::light()) {
        Paint::Solid(c) => c,
        other => panic!("expected a Solid background, got {other:?}"),
    }
}

/// A widget carrier whose base carries a recognizable RED background + distinct
/// opacities per interactive state.
fn widget_slots() -> openapp_style::StyleSlots<openapp_style::StyleProps> {
    StyleSlots::default()
        .with_base(bg_opacity_style(RED, 1.0))
        .with_hover(opacity_style(0.9))
        .with_focus(opacity_style(0.8))
        .with_active(opacity_style(0.7))
        .with_disabled(opacity_style(0.4))
        .into()
}

/// Card `w3-03`: a rung's opacity is the runtime's state LAYER — answered by
/// `resolve_state_opacity` over the SAME slots / fallback / states — and the
/// resolver keeps it OUT of `ComputedStyle::opacity`. Every arm reads both
/// halves: the rung that wins (`.1`) and the computed style (`.0`, opacity
/// pinned at the cascade's `1.0`).
fn resolve(
    slots: &StyleSlots<StyleProps>,
    fallback: &StyleSlots,
    states: PseudoStates,
) -> (ComputedStyle, f32) {
    let out = resolve_style_slots(
        &parent(),
        slots,
        fallback,
        AccessibilityPreferences::default(),
        states,
    );
    assert_eq!(
        out.opacity, 1.0,
        "the resolver keeps a rung's opacity out of ComputedStyle::opacity (it is the \
         runtime's state layer)"
    );
    (
        out,
        resolve_state_opacity(slots, fallback, states).unwrap_or(1.0),
    )
}

fn empty_fallback() -> StyleSlots {
    StyleSlots::default()
}

#[test]
fn canonical_order_base_hover_focus_active() {
    // hover + focus + active all active, no engaged, not disabled.
    let (out, rung) = resolve(
        &widget_slots(),
        &empty_fallback(),
        PseudoStates::new()
            .with_hover(true)
            .with_focus(true)
            .with_active(true),
    );
    // active is applied LAST of the three transient states → its 0.7 wins.
    assert_eq!(
        rung, 0.7,
        "active is applied after hover+focus in the canonical order"
    );
    // The base background is preserved through every (opacity-only) overlay.
    assert_eq!(
        bg_color(&out),
        RED,
        "opacity-only overlays must preserve the base background"
    );
}

#[test]
fn the_press_layers_over_selected_then_disabled_wins() {
    // ── Two-phase: SELECTED (the persistent ON state) + pressed. ──
    // The `selected` SLOT (GREEN, opacity 0.5) resolves FIRST, then the
    // `:active` overlay (opacity 0.7) layers on top → 0.7 wins for the field
    // they share, and GREEN survives because `:active` declares no background.
    //
    // Card `styleable-adoption` made the engaged overlay a slot ABOVE
    // `:active`; card `w3-13` moved it BELOW, because a pointer state is now a
    // translucent layer over whatever is beneath and the ON look is the
    // surface it lands on. This arm pins the rung, so it is re-pointed with
    // the ladder rather than deleted.
    let mut slots = widget_slots();
    slots.selected = Some(bg_opacity_style(GREEN, 0.5).into());
    let (out, rung) = resolve(
        &slots,
        &empty_fallback(),
        PseudoStates::new().with_pressed(true).with_selected(true),
    );
    assert_eq!(
        rung, 0.7,
        "the transient press layers AFTER the selected slot (0.5) → 0.7 wins"
    );
    assert_eq!(
        bg_color(&out),
        GREEN,
        "`:active` declares no background, so the selected fill it lands on survives \
         — which is the whole point of the reorder"
    );

    // ── selected + disabled ⇒ disabled wins (applied LAST, ARCH §8.4). ──
    let (out, rung) = resolve(
        &slots,
        &empty_fallback(),
        PseudoStates::new().with_disabled(true).with_selected(true),
    );
    assert_eq!(
        rung, 0.4,
        "disabled is applied LAST and overrides the selected slot's opacity"
    );
    // The disabled overlay sets only opacity, so the selected GREEN background
    // is preserved beneath the disabled dim.
    assert_eq!(
        bg_color(&out),
        GREEN,
        "disabled dims (opacity) but does not erase the engaged background"
    );
}

#[test]
fn explicit_slot_replaces_fallback() {
    // fallback carries a themed hover of 0.9; the widget explicitly overrides
    // hover to 0.3 → the explicit slot REPLACES the fallback for that state.
    let fallback = StyleSlots::default().with_hover(opacity_style(0.9));
    let slots = StyleSlots::default()
        .with_base(bg_opacity_style(RED, 1.0))
        .with_hover(opacity_style(0.3));
    let slots = openapp_style::StyleSlots::<openapp_style::StyleProps>::from(slots);
    let (_, rung) = resolve(&slots, &fallback, PseudoStates::new().with_hover(true));
    assert_eq!(
        rung, 0.3,
        "an explicit hover slot REPLACES the themed fallback hover"
    );

    // Complement: an UNSET slot falls back to the palette. Drop the explicit
    // hover; the fallback 0.9 now applies.
    let slots_unset = StyleSlots::default().with_base(bg_opacity_style(RED, 1.0));
    let slots_unset = openapp_style::StyleSlots::<openapp_style::StyleProps>::from(slots_unset);
    let (_, rung) = resolve(
        &slots_unset,
        &fallback,
        PseudoStates::new().with_hover(true),
    );
    assert_eq!(
        rung, 0.9,
        "an UNSET hover slot falls back to the themed fallback hover"
    );
}

#[test]
fn explicit_none_field_suppresses_themed_overlay() {
    // fallback hover 0.9; the widget's hover slot sets opacity to its explicit
    // none (1.0). A user slot overlays the themed one PER FIELD (state-slot-
    // overlay), so the themed dim is removed field-wise → opacity stays 1.0.
    // (`Some(Style::default())` sets no field: a no-op overlay, pinned by
    // misc_4 `an_empty_user_slot_is_a_no_op_overlay`.)
    let fallback = StyleSlots::default().with_hover(opacity_style(0.9));
    let slots = StyleSlots::default()
        .with_base(bg_opacity_style(RED, 1.0))
        .with_hover(opacity_style(1.0));
    let slots = openapp_style::StyleSlots::<openapp_style::StyleProps>::from(slots);
    let (_, rung) = resolve(&slots, &fallback, PseudoStates::new().with_hover(true));
    assert_eq!(
        rung, 1.0,
        "an explicit opacity none (1.0) in the hover slot removes the themed hover dim"
    );
    // No-vacuous-pass: without the explicit-none, the fallback 0.9 would apply
    // (proven by the `explicit_slot_replaces_fallback` unset arm above).
}

#[test]
fn text_scale_multiplies_font_size_exactly_once() {
    // parent (root_default) font_size = 14; base slot leaves it unset so the
    // cascade inherits 14; text_scale 2.0 → exactly 28 (one multiply, in the
    // single `cascade_with_accessibility` call inside the resolver).
    let mut prefs = AccessibilityPreferences::default();
    prefs.text_scale = 2.0;
    let slots = StyleSlots::default().with_base(bg_opacity_style(RED, 1.0));
    let slots = openapp_style::StyleSlots::<openapp_style::StyleProps>::from(slots);
    let out = resolve_style_slots(
        &parent(),
        &slots,
        &empty_fallback(),
        prefs,
        PseudoStates::default(),
    );
    assert_eq!(
        out.font_size, 28.0,
        "text_scale must multiply the font size exactly once (14 × 2.0)"
    );
}
