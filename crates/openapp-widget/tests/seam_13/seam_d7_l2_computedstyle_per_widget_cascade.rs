//! **P3.3.7a — D7 × L2 ComputedStyle → per-widget-style cascade
//! continuity (CONTRACT PIN — GREEN).**
//!
//! Closes the D7×L2 cell of `docs/build/phase3.3/TEST_MATRIX.md`. Pre-
//! P3.3.7a the cell read ◐ Partial — Theme → ComputedStyle was covered
//! by `seam_p3_2_theme_signal_propagates_to_paint.rs` (Class E #23
//! closure) but the **ComputedStyle → per-widget-style cascade** was
//! NOT pinned at the semantic-value layer. Existing tests (e.g.
//! `seam_theme_to_widget.rs`, `button_pseudo_state_cascade.rs`) cover
//! the EXISTENCE of the cascade (a non-transparent fill is recorded; an
//! overlay arithmetic produces the expected opacity); none pin the
//! resolved [`openapp_style::ComputedStyle`] field values against the
//! canonical (theme × widget × pseudo-state) palette for the cells
//! widgets actually read at paint time.
//!
//! Per the card-spec "Key learning from P3.2.2 + P3.3.1-fix1": cascade
//! tests must assert **semantic value correctness**, not just "value-
//! propagation exists." Class E #23 + #25 both shipped past pure
//! signal-propagation tests because the tests asserted "value reaches
//! consumer" but NOT "value equals expected semantic color." This file
//! pins specific semantic field values for each (theme × widget ×
//! pseudo-state) triple so a future cascade arithmetic regression
//! (e.g., `cascade()` reverted to swallow `base.background.clone()`)
//! flips this file RED at the structural layer BEFORE the L5 paint
//! tests see a discontinuity.
//!
//! # Scope (L2 structural ONLY)
//!
//! L2 == openapp-style. The test calls [`openapp_style::cascade()`] +
//! [`openapp_style::apply_pseudo_states()`] directly with the
//! [`openapp_style::ButtonTheme`] / [`openapp_style::TextFieldTheme`] /
//! [`openapp_style::DialogTheme`] palette overlays and a cascade-root
//! [`openapp_style::ComputedStyle::from_theme`] parent. The
//! widget-runtime path (paint-body `cascade_with_accessibility`,
//! pseudo-state-bit arena reads, `PaintCtx` plumbing) lives at L3
//! (P3.3.7b) and L5 (P3.3.7d); this file does NOT exercise paint.
//!
//! # Cascade arithmetic refresher (ARCH §8.3 + §8.4)
//!
//! 1. **Cascade root.** `parent = ComputedStyle::from_theme(&theme)` —
//!    inherits `Theme::root_default` for every field EXCEPT
//!    `background = Paint::Solid(theme.background)`,
//!    `color = theme.on_background`, `font_family = theme.font_family`,
//!    `font_size = theme.font_size_body` (see `computed.rs:130-137`).
//! 2. **Per-widget base resolve.** `base_resolved = cascade(&parent,
//!    &widget_theme.base)`. `background` is a RESET field — `base`
//!    sets `Some(Paint::Solid(...))` so the widget surface paints with
//!    the per-widget palette color, not the theme.background.
//! 3. **Pseudo-state overlay.** `apply_pseudo_states(&base_resolved,
//!    hover, focus, active, None, disabled, states)` layers Style overlays
//!    in canonical order: hover → focus → active → disabled (last-wins
//!    for any field set by multiple overlays).
//!
//! The L2 cell-flip CONTRACT PIN: every assertion below pins a
//! SEMANTIC field value (color hex, opacity float, corner_radius float)
//! against the exact value the per-widget palette ships at that point
//! in the cascade. A future regression that swaps light/dark palettes,
//! drops the `base.background` cascade, or inverts the pseudo-state
//! ordering will fail at LEAST one of these assertions.
//!
//! # AP discipline
//!
//! - **AP#7.** This test + TEST_MATRIX.md amendment + impl doc land
//!   atomically in the same commit (the AP#7 contract for the cell-
//!   flip).
//! - **AP#11.** No new public API. The test consumes the existing
//!   `openapp-style` surface (`cascade`, `apply_pseudo_states`,
//!   `ButtonTheme::light/dark`, `TextFieldTheme::light/dark`,
//!   `DialogTheme::light/dark`, `Theme::light/dark`,
//!   `ComputedStyle::from_theme`, `PseudoStates`) — all stable.
//! - **AP#15.** GREEN contract pin. Class E #25 dark-mode-paint
//!   candidate is L5 (P3.3.7d's scope) and was closed by P3.3.1-fix1;
//!   L2 structural cascade is independent. No diagnostic-panic /
//!   waiver shape needed here.
//! - **AP#16 (V-22).** No widget paint-body edits; no `// v0.1 sketch`
//!   admission in this file's body.
//!
//! # Cross-references
//!
//! - **Producer at L2:** `openapp_style::cascade` /
//!   `openapp_style::apply_pseudo_states` /
//!   `openapp_style::ComputedStyle::from_theme`.
//! - **Per-widget palette source:**
//!   `crates/openapp-style/src/theme.rs:204-353` —
//!   `ButtonTheme::{light,dark}`, `TextFieldTheme::{light,dark}`,
//!   `DialogTheme::{light,dark}`.
//! - **Sibling cells:** P3.3.7b (D7×L3 widget-theme-signal cascade),
//!   P3.3.7c (D7×L4 font-size layout reflow), P3.3.7d (D7×L5 dark-mode
//!   pixel-color carrier — Class E #25), P3.3.7e (D7×L8 end-to-end
//!   user-binary).

#![forbid(unsafe_code)]

use openapp_paint::{Color, Paint};
use openapp_style::defaults::WashState;
use openapp_style::{
    apply_pseudo_states, cascade, defaults, palette, ButtonVariantKind, ComputedStyle, GroundRole,
    PseudoStates, Style, Theme,
};

// ── Helpers ───────────────────────────────────────────────────────────

// CARD B1 — the sub-theme ctors are gone; a widget's default appearance is the
// token-driven default pack (`openapp_style::defaults`). These pack builders
// reconstruct the per-slot `Style` values the retired ctors carried.
struct ButtonPack {
    base: Style,
    hover: Style,
    active: Style,
    focus: Style,
    disabled: Style,
}
fn button_pack(theme: &Theme) -> ButtonPack {
    let s = defaults::button_slots(theme, ButtonVariantKind::Primary);
    ButtonPack {
        base: s.base.expect("base"),
        hover: s.hover.expect("hover"),
        active: s.active.expect("active"),
        focus: s.focus.expect("focus"),
        disabled: s.disabled.expect("disabled"),
    }
}
struct TfPack {
    base: Style,
    focus: Style,
    disabled: Style,
}
fn tf_pack(theme: &Theme) -> TfPack {
    let s = defaults::text_field_slots(theme);
    TfPack {
        base: s.base.expect("base"),
        focus: s.focus.expect("focus"),
        disabled: s.disabled.expect("disabled"),
    }
}
fn dialog_style(theme: &Theme) -> Style {
    defaults::dialog_surface(theme)
}

/// Destructure a [`Paint::Solid`] into its [`Color`] or panic with a
/// diagnostic. The per-widget palette ships `Paint::Solid` for every
/// `background` in v0.1 — a non-`Solid` variant means the palette was
/// rewritten in a way that breaks the L2 structural cascade test's
/// contract (gradient / image variant equality would require bitwise
/// stop-list comparison out of scope for v0.1).
fn solid(p: &Paint, label: &str) -> Color {
    match p {
        Paint::Solid(c) => *c,
        other => panic!(
            "L2 cascade test: expected Paint::Solid for {}, got {:?}",
            label, other
        ),
    }
}

/// Build the cascade-root [`ComputedStyle`] for a given [`Theme`].
fn root_for(theme: &Theme) -> ComputedStyle {
    ComputedStyle::from_theme(theme)
}

/// Resolve `ButtonTheme.base` against a theme parent — mirrors the
/// Button widget paint-body's `cascade(ctx.theme, &self.base_style)`
/// arithmetic (sans pseudo-state overlay).
fn resolve_button_base(theme: &Theme) -> ComputedStyle {
    let parent = root_for(theme);
    let bt = button_pack(theme);
    cascade(&parent, &bt.base)
}

/// Resolve [`TextFieldTheme.base`] against a theme parent.
fn resolve_text_field_base(theme: &Theme) -> ComputedStyle {
    let parent = root_for(theme);
    let tf = tf_pack(theme);
    cascade(&parent, &tf.base)
}

/// Resolve [`DialogTheme.base`] against a theme parent.
fn resolve_dialog_base(theme: &Theme) -> ComputedStyle {
    let parent = root_for(theme);
    let dt = dialog_style(theme);
    cascade(&parent, &dt)
}

// ── Sub-test family — Button × theme × pseudo-state ───────────────────

/// **D7 × L2 / Button × Light × default state.** The button's background
/// is the per-widget AA primary blue (`#0069DB`); foreground is
/// white (`#FFFFFF`); corner radius is 6.0 px; opacity is 1.0. The
/// theme's `background` (`#F5F5F7`) is the cascade-root background but
/// the per-widget `base.background = Some(Paint::Solid(#0069DB))`
/// overrides it (reset semantics — see ARCH §8.3:1429-1432).
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=ComputedStyle::from_theme resolves Button default-state under Theme::light to ButtonTheme.default AA primary blue background overriding cascade-root via reset semantics
#[test]
fn cascade_button_light_default_pins_palette_semantics() {
    let theme = Theme::light();
    let resolved = resolve_button_base(&theme);

    assert_eq!(
        solid(
            &resolved.fill(&Theme::light()),
            "Button light/default background"
        ),
        Color::rgb(0x00, 0x69, 0xDB),
        "Button light/default background must be the per-widget \
         AA primary blue (#0069DB) palette color — NOT the theme \
         background (#F5F5F7). A regression here would mean the \
         per-widget base.background cascade was dropped (reset-field \
         semantics broken)."
    );
    assert_eq!(
        resolved.ink(&theme),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Button light/default foreground must be white (palette \
         on_primary). A regression here means the inherited-field \
         color override was dropped."
    );
    assert!(
        (resolved.corner_radius - 6.0).abs() < f32::EPSILON,
        "Button light/default corner_radius must be 6.0px (palette \
         pin); got {}",
        resolved.corner_radius
    );
    assert!(
        (resolved.opacity - 1.0).abs() < f32::EPSILON,
        "Button light/default opacity must be 1.0 (no pseudo-state \
         overlays); got {}",
        resolved.opacity
    );
}

/// **D7 × L2 / Button × Dark × default state.** The button's background
/// flips to dark-palette AA primary blue (`#0070E8`); foreground stays
/// white; corner radius is 6.0; opacity is 1.0. This is the Class E #25
/// candidate's structural twin: pre-P3.3.1-fix1 the L5 paint missed the
/// dark-palette swap because the painter clear used a hardcoded
/// `#F5F5F7` — but at L2 the cascade arithmetic was already correct.
/// This test pins the L2-correct state so a future regression that
/// breaks the L2 cascade is caught BEFORE it propagates to L5.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=ComputedStyle::from_theme resolves Button default-state under Theme::dark to ButtonTheme::dark.default per-widget palette semantics
#[test]
fn cascade_button_dark_default_pins_palette_semantics() {
    let theme = Theme::dark();
    let resolved = resolve_button_base(&theme);

    assert_eq!(
        solid(
            &resolved.fill(&Theme::dark()),
            "Button dark/default background"
        ),
        Color::rgb(0x00, 0x70, 0xE8),
        "Button dark/default background must be the dark-palette \
         AA primary blue (#0070E8) — distinct from the light \
         palette's #0069DB. A regression here would mean ButtonTheme \
         palette swap is broken at the L2 cascade level."
    );
    assert_eq!(
        resolved.ink(&theme),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Button dark/default foreground must be white"
    );
    assert!(
        (resolved.corner_radius - 6.0).abs() < f32::EPSILON,
        "Button dark/default corner_radius must be 6.0px; got {}",
        resolved.corner_radius
    );
    assert!(
        (resolved.opacity - 1.0).abs() < f32::EPSILON,
        "Button dark/default opacity must be 1.0"
    );
}

/// **D7 × L2 / Button × {Light, Dark} backgrounds must differ.** This
/// is the inverse of the Class E #25 unobservability witness — at L2
/// the light- and dark-palette button backgrounds are KNOWN to differ
/// by construction. Pinning the distinction here means a future change
/// that merges the two palettes (e.g., "simplification" that drops
/// `ButtonTheme::dark`) cannot pass this file silently.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=Button default-state ComputedStyle.background differs across Theme::light vs Theme::dark — catches shared-palette regression at cascade root
#[test]
fn cascade_button_light_vs_dark_backgrounds_must_differ() {
    let l = resolve_button_base(&Theme::light());
    let d = resolve_button_base(&Theme::dark());
    let lc = solid(&l.fill(&Theme::light()), "Button light bg");
    let dc = solid(&d.fill(&Theme::dark()), "Button dark bg");
    assert_ne!(
        lc, dc,
        "Button light vs dark background colors must differ at the L2 \
         cascade. Light = {:?}, Dark = {:?}. A regression that merges \
         the two palettes would silently break the L2 contract that \
         feeds the L5 paint distinction (Class E #25 territory).",
        lc, dc
    );
}

/// **D7 × L2 / Button × Light × hover — pseudo-state RESET semantics.**
/// Hover overlays the `primary`-grounded wash LAYER on top of the base
/// (card `w3-13`; it overlaid `opacity: 0.85` — the history below describes
/// that era). CRITICAL
/// structural-cascade finding: per ARCH §8.3:1429-1432, `background`
/// is a RESET field — when a pseudo-state Style has `background: None`
/// (which `button_pack(&Theme::light()).hover` does), `apply_pseudo_states`'s
/// inner `cascade(&out, overlay)` call RESETS the background to
/// [`openapp_paint::Paint::TRANSPARENT`]. The visible hover effect in
/// production is folded through `paint_with_opacity` at
/// `crates/openapp-widgets/src/button.rs:581` — the alpha of the
/// (already-transparent) background gets multiplied by 0.85, producing
/// alpha=0 still. The hover overlay's USER-VISIBLE effect comes from
/// the BASE button background being painted at the lower opacity in
/// the PRE-hover frame and the TRANSPARENT result being painted in the
/// hover frame; the existing
/// `seam_button_paints_hover_overlay_via_arena_sidecar` test
/// (`crates/openapp-widget/tests/seam_widget_consumer_adoption.rs`)
/// pins the resulting alpha distinction WITHOUT pinning the cascade
/// background field directly. This L2 test pins the structural-cascade
/// behavior so a future refactor that swaps RESET vs INHERITED for
/// `background` (e.g., to "inherit base background when overlay
/// silent") is caught at the L2 layer — that change would BREAK the
/// hover-alpha-distinction in the L3 seam test.
///
/// **Inherited fields (color, font_*) DO fall through** because
/// they're inherited-not-reset.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=Button hover-state overlay under Theme::light produces ComputedStyle.opacity from ButtonTheme.hover overlay with cascade reset semantics
#[test]
fn cascade_button_light_hover_overlay_pins_opacity_and_reset_semantics() {
    let theme = Theme::light();
    let bt = button_pack(&Theme::light());
    let base_resolved = resolve_button_base(&theme);
    let with_hover = apply_pseudo_states(
        &base_resolved,
        Some(&bt.hover),
        Some(&bt.focus),
        Some(&bt.active),
        None,
        Some(&bt.disabled),
        PseudoStates::new().with_hover(true),
    );

    // Card `w3-13` re-point: the hover rung is a translucent LAYER that
    // composes over the preserved fill, and it declares NOTHING else — one
    // field per rung. It used to set `opacity: 0.85`, which dimmed the whole
    // control (label included) and, once `selected` resolved below the
    // pointer states, would have erased a latched look's own opacity. So the
    // load-bearing semantic is now: the base opacity SURVIVES the hover, and
    // the layer is the token's `primary`-grounded hover wash.
    assert!(
        (with_hover.opacity - 1.0).abs() < f32::EPSILON,
        "Button light/hover must not touch opacity (the hover is a layer, one \
         field per rung); got {}",
        with_hover.opacity
    );
    assert_eq!(
        with_hover.wash_ink(&theme),
        defaults::wash(&theme, GroundRole::Primary, WashState::Hover).resolve(&theme),
        "Button light/hover carries the primary-grounded hover layer from the \
         `Theme::wash` token"
    );

    // ── OVERRIDE-OR-PRESERVE overlay semantics pin (P3.7.21 F1) ──────
    //
    // RE-PINNED 2026-07-20. The original assertion expected the RESET
    // shape (overlay `background: None` → Paint::TRANSPARENT); the
    // P3.7.21 (F1) defect closure deliberately changed pseudo-state
    // overlay merges to OVERRIDE-OR-PRESERVE (`cascade.rs::merge_overlay`
    // — "a hover overlay that bumps opacity should NOT also erase
    // background"). The hover visual is carried by the wash LAYER over
    // the PRESERVED base fill (card `w3-13`; it was opacity 0.85 dimming
    // it); the L3 hover distinction is verified
    // behaviorally by
    // `seam_widget_consumer_adoption::seam_button_paints_hover_overlay_via_arena_sidecar`.
    let hover_bg_color = solid(
        &with_hover.fill(&Theme::light()),
        "Button light/hover background",
    );
    assert_eq!(
        hover_bg_color,
        palette::PRIMARY_FILL_LIGHT,
        "Button light/hover background must PRESERVE the base primary \
         fill (override-or-preserve overlay merge, P3.7.21 F1) — the \
         hover overlay's `background: None` leaves the base value \
         intact; the wash layer carries the visual change. Got color={:?}",
        hover_bg_color
    );

    // ── Inherited-field semantics pin ────────────────────────────────
    //
    // `color` is an INHERITED field. Hover overlay sets `color = None`
    // so the cascade INHERITS from the base-resolved parent (which got
    // it from button_pack(&Theme::light()).base.color = Some(white)).
    assert_eq!(
        with_hover.ink(&theme),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Button light/hover color must inherit base (white) — \
         inherited-field semantics"
    );
}

/// **D7 × L2 / Button × Dark × active — pseudo-state RESET semantics.**
/// Active overlays the `primary`-grounded press LAYER on top of the base
/// (card `w3-13`; it overlaid `opacity: 0.7`). Same RESET-field
/// semantics as the hover sibling test: `button_pack(&Theme::dark()).active`
/// sets `background: None`, so the cascade resets `background` to
/// `Paint::TRANSPARENT`. Inherited fields (color) fall through.
/// Active is later in the cascade order
/// (`base → hover → focus → active → disabled`) than hover, so if
/// BOTH hover + active fire, the press layer wins over the hover layer.
/// This test isolates the active-only case.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=Button active-state overlay under Theme::dark produces ComputedStyle.opacity from ButtonTheme.active overlay with cascade reset semantics
#[test]
fn cascade_button_dark_active_overlay_pins_opacity_and_reset_semantics() {
    let theme = Theme::dark();
    let bt = button_pack(&Theme::dark());
    let base_resolved = resolve_button_base(&theme);
    let with_active = apply_pseudo_states(
        &base_resolved,
        Some(&bt.hover),
        Some(&bt.focus),
        Some(&bt.active),
        None,
        Some(&bt.disabled),
        PseudoStates::new().with_active(true),
    );

    // Card `w3-13` re-point (see the light/hover twin): the press is a LAYER,
    // not `opacity: 0.7`.
    assert!(
        (with_active.opacity - 1.0).abs() < f32::EPSILON,
        "Button dark/active must not touch opacity (the press is a layer, one \
         field per rung); got {}",
        with_active.opacity
    );
    assert_eq!(
        with_active.wash_ink(&theme),
        defaults::wash(&theme, GroundRole::Primary, WashState::Pressed).resolve(&theme),
        "Button dark/active carries the primary-grounded press layer from the \
         `Theme::wash` token"
    );

    // OVERRIDE-OR-PRESERVE overlay semantics (P3.7.21 F1; re-pinned
    // 2026-07-20, see the light/hover twin above): the active overlay's
    // `background: None` PRESERVES the base primary fill; the press layer
    // over it carries the pressed-visual change (card `w3-13`).
    let active_bg_color = solid(
        &with_active.fill(&Theme::dark()),
        "Button dark/active background",
    );
    assert_eq!(
        active_bg_color,
        palette::PRIMARY_FILL_DARK,
        "Button dark/active background must PRESERVE the base primary \
         fill (override-or-preserve overlay merge, P3.7.21 F1). Got {:?}",
        active_bg_color
    );

    // Inherited-field semantics — color falls through from base.
    assert_eq!(
        with_active.ink(&theme),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Button dark/active color must inherit base (white)"
    );
}

/// **D7 × L2 / Button × Light × disabled.** Disabled overlays
/// `opacity: 0.4` and is applied LAST in cascade order, so it wins
/// over any earlier overlay. This pins the "disabled-last-wins"
/// invariant from ARCH §8.4:1481 at the structural layer.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=Button disabled-state overlay wins over both hover and active in ComputedStyle::from_theme cascade resolution under Theme::light
#[test]
fn cascade_button_light_disabled_overlay_wins_over_hover_and_active() {
    let theme = Theme::light();
    let bt = button_pack(&Theme::light());
    let base_resolved = resolve_button_base(&theme);
    let with_disabled = apply_pseudo_states(
        &base_resolved,
        Some(&bt.hover),
        Some(&bt.focus),
        Some(&bt.active),
        None,
        Some(&bt.disabled),
        PseudoStates::new()
            .with_hover(true)
            .with_focus(true)
            .with_focus_visible(true)
            .with_active(true)
            .with_disabled(true),
    );

    // Card `w3-03`: the disabled rung declares THE one theme token (Button's
    // own 0.4 is gone), read through its one reader.
    let dim = openapp_style::defaults::disabled_opacity(&theme);
    assert!(
        (with_disabled.opacity - dim).abs() < f32::EPSILON,
        "Button light/disabled opacity must be the theme's disabled dim {dim} \
         (overlay-last-wins over hover + active); got {}",
        with_disabled.opacity
    );
}

// ── Sub-test family — TextField × theme × pseudo-state ────────────────

/// **D7 × L2 / TextField × Light × default state.** TextField light
/// palette: white background (`#FFFFFF`), black text (`#000000`), 4.0px
/// corner radius. Note the foreground is the per-widget pin, NOT the
/// inherited theme `on_background` — TextFieldTheme overrides because
/// the on-surface contrast requirement differs from a button label.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=ComputedStyle::from_theme resolves TextField default-state under Theme::light to TextFieldTheme::light.default palette semantics
#[test]
fn cascade_text_field_light_default_pins_palette_semantics() {
    let theme = Theme::light();
    let resolved = resolve_text_field_base(&theme);

    assert_eq!(
        solid(
            &resolved.fill(&Theme::light()),
            "TextField light/default background"
        ),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "TextField light/default background must be white \
         (tf_pack(&Theme::light()).base.background)"
    );
    assert_eq!(
        resolved.ink(&theme),
        Color::rgb(0x00, 0x00, 0x00),
        "TextField light/default foreground must be black"
    );
    assert!(
        (resolved.corner_radius - 4.0).abs() < f32::EPSILON,
        "TextField light/default corner_radius must be 4.0px; got {}",
        resolved.corner_radius
    );
}

/// **D7 × L2 / TextField × Dark × default state.** TextField dark
/// palette: surface-grey background (`#2C2C2E`), white text, 4.0px
/// corner radius.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=ComputedStyle::from_theme resolves TextField default-state under Theme::dark to TextFieldTheme::dark.default palette semantics
#[test]
fn cascade_text_field_dark_default_pins_palette_semantics() {
    let theme = Theme::dark();
    let resolved = resolve_text_field_base(&theme);

    assert_eq!(
        solid(
            &resolved.fill(&Theme::dark()),
            "TextField dark/default background"
        ),
        Color::rgb(0x2C, 0x2C, 0x2E),
        "TextField dark/default background must be surface-grey \
         (#2C2C2E)"
    );
    assert_eq!(
        resolved.ink(&theme),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "TextField dark/default foreground must be white"
    );
    assert!(
        (resolved.corner_radius - 4.0).abs() < f32::EPSILON,
        "TextField dark/default corner_radius must be 4.0px"
    );
}

/// **D7 × L2 / TextField × {Light, Dark} backgrounds must differ.**
/// Same shape as the Button distinction test — pins the palette swap
/// for the TextField sub-theme.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=TextField default-state ComputedStyle.background differs across Theme::light vs Theme::dark — catches shared-palette regression for input field
#[test]
fn cascade_text_field_light_vs_dark_backgrounds_must_differ() {
    let l = resolve_text_field_base(&Theme::light());
    let d = resolve_text_field_base(&Theme::dark());
    let lc = solid(&l.fill(&Theme::light()), "TextField light bg");
    let dc = solid(&d.fill(&Theme::dark()), "TextField dark bg");
    assert_ne!(
        lc, dc,
        "TextField light vs dark background colors must differ. \
         Light = {:?}, Dark = {:?}",
        lc, dc
    );
}

/// **D7 × L2 / TextField × Light × disabled.** Disabled overlay sets
/// `opacity: 0.5` (tf_pack(&Theme::light()).disabled). Focus overlay
/// is a no-op in v0.1 (empty Style) so the focus+disabled case still
/// pins disabled's 0.5.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=TextField disabled-state overlay under Theme::light pins ComputedStyle.opacity from TextFieldTheme.disabled overlay
#[test]
fn cascade_text_field_light_disabled_overlay_pins_opacity() {
    let theme = Theme::light();
    let tf = tf_pack(&Theme::light());
    let base_resolved = resolve_text_field_base(&theme);
    let with_disabled = apply_pseudo_states(
        &base_resolved,
        None, // TextField has no hover overlay
        Some(&tf.focus),
        None,
        None, // TextField has no active overlay
        Some(&tf.disabled),
        PseudoStates::new()
            .with_focus(true)
            .with_focus_visible(true)
            .with_disabled(true),
    );

    let dim = openapp_style::defaults::disabled_opacity(&openapp_style::Theme::light());
    assert!(
        (with_disabled.opacity - dim).abs() < f32::EPSILON,
        "TextField light/disabled opacity must be the light theme's disabled \
         dim {dim} (card w3-03); got {}",
        with_disabled.opacity
    );
}

// ── Sub-test family — Dialog × theme ──────────────────────────────────

/// **D7 × L2 / Dialog × Light × default state.** Dialog light palette:
/// white surface (`#FFFFFF`), 8.0px corner radius. v0.1's
/// `DialogTheme` is single-state (no hover/active/focus/disabled — see
/// `theme.rs:323-353`); only the base resolved cascade is asserted.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=ComputedStyle::from_theme resolves Dialog default-state under Theme::light to DialogTheme::light.default palette semantics
#[test]
fn cascade_dialog_light_default_pins_palette_semantics() {
    let theme = Theme::light();
    let resolved = resolve_dialog_base(&theme);

    assert_eq!(
        solid(
            &resolved.fill(&Theme::light()),
            "Dialog light/default background"
        ),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Dialog light/default background must be white"
    );
    assert!(
        (resolved.corner_radius - 8.0).abs() < f32::EPSILON,
        "Dialog light/default corner_radius must be 8.0px; got {}",
        resolved.corner_radius
    );
}

/// **D7 × L2 / Dialog × Dark × default state.** Dialog dark palette:
/// surface-grey (`#2C2C2E`), 8.0px corner radius.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=ComputedStyle::from_theme resolves Dialog default-state under Theme::dark to DialogTheme::dark.default palette semantics
#[test]
fn cascade_dialog_dark_default_pins_palette_semantics() {
    let theme = Theme::dark();
    let resolved = resolve_dialog_base(&theme);

    assert_eq!(
        solid(
            &resolved.fill(&Theme::dark()),
            "Dialog dark/default background"
        ),
        Color::rgb(0x2C, 0x2C, 0x2E),
        "Dialog dark/default background must be surface-grey \
         (#2C2C2E)"
    );
    assert!(
        (resolved.corner_radius - 8.0).abs() < f32::EPSILON,
        "Dialog dark/default corner_radius must be 8.0px"
    );
}

// ── No-stale-cache regression pin ─────────────────────────────────────

/// **D7 × L2 / no stale cache — re-resolving with a fresh theme
/// produces a fresh ComputedStyle.** This is the load-bearing
/// regression target for Class E #23: pre-P3.2.2 the
/// `Runtime.theme` field was constructed once at `Runtime::new`
/// time and never re-resolved against the latest `Signal<Theme>`
/// value. At L2 the analogue is: calling `cascade()` twice with two
/// distinct theme parents must produce two distinct results.
///
/// This is a STRUCTURAL pin — the cascade function takes the parent
/// by reference and CANNOT cache (it's a pure function). The pin
/// guards against a future "optimization" that interns the result
/// against a static key and returns the wrong cached entry.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=ComputedStyle re-resolves fresh from Theme on parent theme change — no stale cached cascade output across Theme::light→Theme::dark flip
#[test]
fn cascade_no_stale_cache_when_theme_parent_changes() {
    let light_resolved = resolve_button_base(&Theme::light());
    let dark_resolved = resolve_button_base(&Theme::dark());

    let lc = solid(
        &light_resolved.fill(&Theme::light()),
        "stale-cache pin / light",
    );
    let dc = solid(
        &dark_resolved.fill(&Theme::dark()),
        "stale-cache pin / dark",
    );

    assert_ne!(
        lc, dc,
        "Resolving ButtonTheme.base against light vs dark theme \
         parents must produce distinct backgrounds — a stale-cache \
         regression would return the same color for both. Light = \
         {:?}, Dark = {:?}",
        lc, dc
    );

    // Also assert the foreground inheritance distinguishes correctly.
    // Button base.color is `Some(white)` for both palettes so the
    // foreground is white in both cases (palette-pinned, not theme-
    // inherited). But the test still resolves correctly without
    // crossing the wires.
    assert_eq!(
        light_resolved.ink(&Theme::light()),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Light-theme button foreground stays palette-white"
    );
    assert_eq!(
        dark_resolved.ink(&Theme::dark()),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "Dark-theme button foreground stays palette-white"
    );
}

/// **D7 × L2 / cascade-root vs per-widget background distinction.**
/// The cascade root (`ComputedStyle::from_theme(&theme)`) carries the
/// theme.background as `Paint::Solid(theme.background)`. The
/// per-widget resolve (`cascade(&root, &button_base)`) OVERRIDES this
/// because `background` is a RESET field and `button_base.background`
/// is `Some(Paint::Solid(palette_button_color))`. This test pins the
/// distinction — a future regression where `cascade` accidentally
/// inherits background (treating it as an inherited field) would
/// produce theme.background instead of the per-widget palette color
/// and fail this assertion.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=ComputedStyle distinguishes cascade-root background from per-widget background via reset semantics — root Theme.background does not leak into widget that overrides via Paint::Solid
#[test]
fn cascade_root_vs_per_widget_background_distinction() {
    let theme = Theme::dark();
    let root = root_for(&theme);
    let button = resolve_button_base(&theme);

    let root_bg = solid(&root.fill(&theme), "cascade-root background");
    let button_bg = solid(&button.fill(&theme), "Button base background");

    assert_eq!(
        root_bg,
        Color::rgb(0x1E, 0x1E, 0x1E),
        "Cascade-root background carries Theme::dark().background \
         (#1E1E1E)"
    );
    assert_eq!(
        button_bg,
        Color::rgb(0x00, 0x70, 0xE8),
        "Per-widget Button background OVERRIDES cascade-root with \
         palette button color (#0070E8)"
    );
    assert_ne!(
        root_bg, button_bg,
        "Cascade-root and per-widget-resolved Button backgrounds MUST \
         differ — a reset-field semantics regression would merge them"
    );
}

/// **D7 × L2 / inherited fields fall through when widget Style is
/// silent.** The per-widget palette overlays do NOT set `font_family`
/// or `font_size` in their `base` Style — the cascade should inherit
/// these from the theme-derived parent. This pins the inheritance
/// direction so a future regression where inherited fields are
/// accidentally reset cannot pass silently.
// SEAM-TEST-TAXONOMY: cell=D7 × L2; kind=mechanism-witness; mechanism=ComputedStyle inherits Theme.font_family + font_size_body when widget Style does not override — cascade inheritance for typography fields
#[test]
fn cascade_inherits_theme_typography_when_widget_style_silent() {
    let theme = Theme::dark();
    let parent = root_for(&theme);
    let resolved_button = resolve_button_base(&theme);
    let resolved_field = resolve_text_field_base(&theme);
    let resolved_dialog = resolve_dialog_base(&theme);

    // font_family and font_size are inherited fields. The widget
    // palettes (ButtonTheme / TextFieldTheme / DialogTheme) do NOT
    // override them in v0.1, so they should fall through from the
    // theme-derived parent (which sourced them from Theme).
    assert_eq!(
        resolved_button.font_family, parent.font_family,
        "Button base inherits font_family from theme parent"
    );
    assert!(
        (resolved_button.font_size - parent.font_size).abs() < f32::EPSILON,
        "Button base inherits font_size from theme parent"
    );
    assert_eq!(
        resolved_field.font_family, parent.font_family,
        "TextField base inherits font_family"
    );
    assert!(
        (resolved_field.font_size - parent.font_size).abs() < f32::EPSILON,
        "TextField base inherits font_size"
    );
    assert_eq!(
        resolved_dialog.font_family, parent.font_family,
        "Dialog base inherits font_family"
    );
    assert!(
        (resolved_dialog.font_size - parent.font_size).abs() < f32::EPSILON,
        "Dialog base inherits font_size"
    );

    // Per Theme::dark() pin: font_family = "system-ui",
    // font_size_body = 14.0. The cascade root captures these via
    // ComputedStyle::from_theme.
    assert_eq!(
        parent.font_family, "system-ui",
        "Theme::dark()-derived cascade-root font_family pin"
    );
    assert!(
        (parent.font_size - 14.0).abs() < f32::EPSILON,
        "Theme::dark()-derived cascade-root font_size pin (14.0pt)"
    );
}
