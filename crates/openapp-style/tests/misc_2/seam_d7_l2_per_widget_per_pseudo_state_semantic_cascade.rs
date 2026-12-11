//! Card P3.3.7f — D7 × L2 per-widget × per-pseudo-state semantic-value cascade.
//!
//! Per `docs/build/phase3.3/cards/p3-3-7f-d7-l2-per-widget-per-pseudo-state-semantic-cascade.md`,
//! this file closes the remaining ◐ slice of the D7×L2 cell: the
//! per-widget × per-pseudo-state SEMANTIC VALUE arm.
//!
//! # Closure-arm split
//!
//! The D7×L2 cell sits at the intersection of (cascade continuity ×
//! style layer). Three witnesses cooperatively close it:
//!
//! - **P3.3.7a — EXISTENCE arm** (`crates/openapp-widget/tests/seam_13/seam_d7_l2_computedstyle_per_widget_cascade.rs`,
//!   15 tests). Pins that every widget READS its style from
//!   `ctx.theme.*` per paint through the `cascade()` +
//!   `apply_pseudo_states()` pipeline — no stale cache; cascade reaches
//!   every widget; RESET-vs-INHERITED field semantics correct.
//! - **P3.3.7f — SEMANTIC-VALUE arm** (this file). Pins that the
//!   sub-theme palettes — `ButtonTheme::{light, dark}()`,
//!   `TextFieldTheme::{light, dark}()`, `DialogTheme::{light, dark}()`
//!   — produce the documented per-pseudo-state RGB / opacity /
//!   corner-radius values. Pure value-pinning at the constructor
//!   surface.
//! - **P3.3.3a — Top-level Theme pin sibling**
//!   (`crates/openapp-style/tests/misc_3/seam_d3_l2_semantic_theme_color_pinning.rs`,
//!   11 tests). Pins the BASE-state values of each sub-theme + the
//!   top-level `Theme::{light, dark}()` palette + a cross-theme
//!   distinctness pin. Disjoint from this file's PSEUDO-STATE coverage.
//!
//! # Pin shape (per card spec example block)
//!
//! - **Per-pseudo-state field pins** — for each (sub-theme constructor
//!   × pseudo-state), assert each field of the overlay `Style` matches
//!   the canonical literal value (or `None` for fields intentionally
//!   left silent in v0.1).
//! - **Cross-theme distinctness** — `button_theme_light().base.background
//!   != button_theme_dark().base.background` (etc.) — forbids
//!   accidental "light = dark" copy-paste regressions.
//! - **Cross-pseudo-state distinctness** — `button_theme_light().hover
//!   .opacity != button_theme_light().active.opacity` — forbids
//!   degenerate equal-overlay sub-state regressions.
//! - **Cross-theme symmetry** — `button_theme_light().hover.opacity ==
//!   button_theme_dark().hover.opacity` — pins the v0.1 invariant
//!   that overlay opacity is theme-blind (a future design decision to
//!   theme-skin the overlays atomically updates this pin).
//!
//! # Forward pin policy (per card-spec Pitfall 5)
//!
//! If any future card adds a pseudo-state field to a sub-theme (e.g.,
//! `ButtonTheme::pressed_overlay`, `TextFieldTheme::error_state`,
//! `DialogTheme::overlay`) the maker MUST amend this file atomically
//! with the field addition. Until matrix-cell audit (P3.3.FINAL)
//! mechanizes the check, amendment discipline is staff-authored.
//!
//! # Pin source
//!
//! RGB / opacity / corner-radius values come from
//! `crates/openapp-style/src/theme.rs` `ButtonTheme::{light, dark}()`,
//! `TextFieldTheme::{light, dark}()`, `DialogTheme::{light, dark}()`
//! literals at this card's spawn time (main HEAD `23088c7`).
//!
//! # `Paint` extraction helper
//!
//! `Paint` does NOT impl `PartialEq` (P3.3.3a Pitfall 1). For every
//! sub-theme `Style.background`, the pin shape is "the background is a
//! solid color of value X" — extract via pattern-match and compare the
//! `Color`. Mirrors the `solid_bg` helper in P3.3.3a's pin file.

use openapp_paint::{Color, Paint};
use openapp_style::{defaults, ButtonVariantKind, Style, Theme};

// ---------------------------------------------------------------------
// CARD B1 — the sub-theme ctors are gone; a widget's default appearance is the
// token-driven default pack resolved on read by `openapp_style::defaults`. These
// local pack builders reconstruct the exact per-slot `Style` values the retired
// `ButtonTheme` / `TextFieldTheme` / `DialogTheme` ctors carried, so the pins
// below are unchanged in intent (they now read the default packs).
// ---------------------------------------------------------------------

struct ButtonPack {
    base: Style,
    hover: Style,
    active: Style,
    focus: Style,
    disabled: Style,
}
fn button_pack(t: &Theme) -> ButtonPack {
    let s = defaults::button_slots(t, ButtonVariantKind::Primary);
    ButtonPack {
        base: s.base.expect("base"),
        hover: s.hover.expect("hover"),
        active: s.active.expect("active"),
        focus: s.focus.expect("focus"),
        disabled: s.disabled.expect("disabled"),
    }
}
fn button_theme_light() -> ButtonPack {
    button_pack(&Theme::light())
}
fn button_theme_dark() -> ButtonPack {
    button_pack(&Theme::dark())
}

struct TfPack {
    base: Style,
    focus: Style,
    disabled: Style,
}
fn tf_pack(t: &Theme) -> TfPack {
    let s = defaults::text_field_slots(t);
    TfPack {
        base: s.base.expect("base"),
        focus: s.focus.expect("focus"),
        disabled: s.disabled.expect("disabled"),
    }
}
fn text_field_theme_light() -> TfPack {
    tf_pack(&Theme::light())
}
fn text_field_theme_dark() -> TfPack {
    tf_pack(&Theme::dark())
}

struct DlgPack {
    base: Style,
}
fn dialog_theme_light() -> DlgPack {
    DlgPack {
        base: defaults::dialog_surface(&Theme::light()),
    }
}
fn dialog_theme_dark() -> DlgPack {
    DlgPack {
        base: defaults::dialog_surface(&Theme::dark()),
    }
}

// ---------------------------------------------------------------------
// Helper — extract the `Color` from a `Style.background` (Paint::Solid)
// ---------------------------------------------------------------------

/// A pack's declared ink, RESOLVED against the theme the pack came from — the
/// pin is on the colour a user sees, which stays right when a pack later
/// declares a `ColorRole` instead of a literal.
fn ink(style: &Style, t: &Theme) -> Option<Color> {
    style.color.map(|c| c.resolve(t))
}

fn solid_bg(style: &Style) -> Color {
    let paint = style
        .background
        .as_ref()
        .expect("style has Some(background)")
        .literal()
        .expect("a stock pack background is stated, not a role");
    match paint {
        Paint::Solid(c) => c,
        other => panic!(
            "expected Paint::Solid(_) background; got non-solid variant: {:?}",
            other
        ),
    }
}

// ---------------------------------------------------------------------
// Helper — assert a pseudo-state Style overlay is "silent" on every
// field except those passed to the closure. Defends against silent
// field additions on overlay states.
// ---------------------------------------------------------------------

/// A POINTER rung declares its state LAYER and nothing else (card `w3-13`).
///
/// The sibling of [`assert_overlay_silent_except_opacity`] for the two rungs
/// that stopped being opacity dims. It is not cosmetic: with `selected`
/// resolving BENEATH the pointer states, any second field a pointer rung
/// declared would erase the same field of the ON look, and a latched control
/// would drop its latch the moment a pointer crossed it.
fn assert_overlay_is_only_a_layer(style: &Style, label: &str) {
    assert!(
        style.wash.is_some(),
        "{label}: a stock pointer rung must declare its state layer"
    );
    assert!(
        style.opacity.is_none(),
        "{label}: a pointer rung must NOT declare opacity — `selected` uses that field"
    );
    assert!(
        style.background.is_none(),
        "{label}: a pointer rung must NOT replace the fill — it lays a layer OVER it"
    );
    assert!(
        style.color.is_none() && style.corner_radius.is_none() && style.border.is_none(),
        "{label}: a pointer rung declares its layer and nothing else"
    );
}

fn assert_overlay_silent_except_opacity(style: &Style, label: &str) {
    assert!(
        style.background.is_none(),
        "{label}: background is None on a silent-overlay pseudo-state"
    );
    assert!(
        style.color.is_none(),
        "{label}: color is None on a silent-overlay pseudo-state"
    );
    assert!(
        style.corner_radius.is_none(),
        "{label}: corner_radius is None on a silent-overlay pseudo-state"
    );
    assert!(
        style.font_family.is_none(),
        "{label}: font_family is None on a silent-overlay pseudo-state"
    );
    assert!(
        style.font_size.is_none(),
        "{label}: font_size is None on a silent-overlay pseudo-state"
    );
    assert!(
        style.padding.is_none(),
        "{label}: padding is None on a silent-overlay pseudo-state"
    );
    assert!(
        style.border.is_none(),
        "{label}: border is None on a silent-overlay pseudo-state"
    );
    assert!(
        style.shadow.is_none(),
        "{label}: shadow is None on a silent-overlay pseudo-state"
    );
}

fn assert_overlay_fully_default(style: &Style, label: &str) {
    assert!(
        style.background.is_none(),
        "{label}: background is None on a fully-default pseudo-state"
    );
    assert!(
        style.color.is_none(),
        "{label}: color is None on a fully-default pseudo-state"
    );
    assert!(
        style.corner_radius.is_none(),
        "{label}: corner_radius is None on a fully-default pseudo-state"
    );
    assert!(
        style.opacity.is_none(),
        "{label}: opacity is None on a fully-default pseudo-state"
    );
    assert!(
        style.font_family.is_none(),
        "{label}: font_family is None on a fully-default pseudo-state"
    );
    assert!(
        style.font_size.is_none(),
        "{label}: font_size is None on a fully-default pseudo-state"
    );
    assert!(
        style.border.is_none(),
        "{label}: border is None on a fully-default pseudo-state"
    );
}

// =====================================================================
// ButtonTheme — per-pseudo-state pins (light)
// =====================================================================

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_light_base_pins_palette_semantics() {
    let bt = button_theme_light();
    assert_eq!(
        solid_bg(&bt.base),
        Color::rgb(0x00, 0x69, 0xDB),
        "button_theme_light().base.background == Paint::Solid(#0069DB) (AA primary blue light)"
    );
    assert_eq!(
        ink(&bt.base, &Theme::light()),
        Some(Color::rgb(0xFF, 0xFF, 0xFF)),
        "button_theme_light().base.color == Some(#FFFFFF) (white label)"
    );
    assert_eq!(
        bt.base.corner_radius,
        Some(6.0.into()),
        "button_theme_light().base.corner_radius == Some(6.0)"
    );
    assert!(
        bt.base.opacity.is_none(),
        "button_theme_light().base.opacity stays None (no overlay on base)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_light_hover_pseudo_state_pins() {
    let bt = button_theme_light();
    assert_eq!(
        bt.hover.wash,
        Some(openapp_style::defaults::wash(
            &Theme::light(),
            openapp_style::GroundRole::Primary,
            openapp_style::defaults::WashState::Hover,
        )),
        "button_theme_light().hover carries THE stock state layer — computed from \
         `theme.wash.hover` through the same public token the painter \
         reads, so retuning the alpha retunes this pin instead of reddening it"
    );
    assert_overlay_is_only_a_layer(&bt.hover, "button_theme_light().hover");
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_light_active_pseudo_state_pins() {
    let bt = button_theme_light();
    assert_eq!(
        bt.active.wash,
        Some(openapp_style::defaults::wash(
            &Theme::light(),
            openapp_style::GroundRole::Primary,
            openapp_style::defaults::WashState::Pressed,
        )),
        "button_theme_light().active carries THE stock state layer — computed from \
         `theme.wash.pressed` through the same public token the painter \
         reads, so retuning the alpha retunes this pin instead of reddening it"
    );
    assert_overlay_is_only_a_layer(&bt.active, "button_theme_light().active");
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_light_focus_pseudo_state_pins() {
    // v0.1 invariant: focus is intentionally Style::default() (full
    // pixel-perfect tuning is a Phase 3 visual-regression task per
    // theme.rs:236-240). Pin positively so a future maker silently
    // adding a focus override fails THIS test, not a downstream
    // pixel-color test.
    let bt = button_theme_light();
    assert_overlay_fully_default(
        &bt.focus,
        "button_theme_light().focus (v0.1: Style::default())",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_light_disabled_pseudo_state_pins() {
    let bt = button_theme_light();
    assert_eq!(
        bt.disabled.opacity,
        Some(openapp_style::defaults::disabled_opacity(
            &openapp_style::Theme::light()
        )),
        "button_theme_light().disabled.opacity == the theme's ONE disabled dim (card \
         w3-03) — applied last, overrides interactive states per ARCH §8.4:1481"
    );
    assert_overlay_silent_except_opacity(&bt.disabled, "button_theme_light().disabled");
}

// =====================================================================
// ButtonTheme — per-pseudo-state pins (dark)
// =====================================================================

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_dark_base_pins_palette_semantics() {
    let bt = button_theme_dark();
    assert_eq!(
        solid_bg(&bt.base),
        Color::rgb(0x00, 0x70, 0xE8),
        "button_theme_dark().base.background == Paint::Solid(#0070E8) (AA primary blue dark)"
    );
    assert_eq!(
        ink(&bt.base, &Theme::dark()),
        Some(Color::rgb(0xFF, 0xFF, 0xFF)),
        "button_theme_dark().base.color == Some(#FFFFFF) (white label)"
    );
    assert_eq!(
        bt.base.corner_radius,
        Some(6.0.into()),
        "button_theme_dark().base.corner_radius == Some(6.0)"
    );
    assert!(
        bt.base.opacity.is_none(),
        "button_theme_dark().base.opacity stays None"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_dark_hover_pseudo_state_pins() {
    let bt = button_theme_dark();
    assert_eq!(
        bt.hover.wash,
        Some(openapp_style::defaults::wash(
            &Theme::dark(),
            openapp_style::GroundRole::Primary,
            openapp_style::defaults::WashState::Hover,
        )),
        "button_theme_dark().hover carries THE stock state layer, from `theme.wash.hover`"
    );
    assert_overlay_is_only_a_layer(&bt.hover, "button_theme_dark().hover");
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_dark_active_pseudo_state_pins() {
    let bt = button_theme_dark();
    assert_eq!(
        bt.active.wash,
        Some(openapp_style::defaults::wash(
            &Theme::dark(),
            openapp_style::GroundRole::Primary,
            openapp_style::defaults::WashState::Pressed,
        )),
        "button_theme_dark().active carries THE stock state layer, from `theme.wash.pressed`"
    );
    assert_overlay_is_only_a_layer(&bt.active, "button_theme_dark().active");
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_dark_focus_pseudo_state_pins() {
    let bt = button_theme_dark();
    assert_overlay_fully_default(
        &bt.focus,
        "button_theme_dark().focus (v0.1: Style::default())",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_dark_disabled_pseudo_state_pins() {
    let bt = button_theme_dark();
    assert_eq!(
        bt.disabled.opacity,
        Some(openapp_style::defaults::disabled_opacity(
            &openapp_style::Theme::dark()
        )),
        "button_theme_dark().disabled.opacity == the theme's ONE disabled dim (card w3-03)"
    );
    assert_overlay_silent_except_opacity(&bt.disabled, "button_theme_dark().disabled");
}

// =====================================================================
// TextFieldTheme — per-pseudo-state pins (light + dark)
// =====================================================================

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_text_field_theme_light_base_pins_palette_semantics() {
    let tf = text_field_theme_light();
    assert_eq!(
        solid_bg(&tf.base),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "text_field_theme_light().base.background == Paint::Solid(#FFFFFF) (white input surface)"
    );
    assert_eq!(
        ink(&tf.base, &Theme::light()),
        Some(Color::rgb(0x00, 0x00, 0x00)),
        "text_field_theme_light().base.color == Some(#000000) (black text)"
    );
    assert_eq!(
        tf.base.corner_radius,
        Some(4.0.into()),
        "text_field_theme_light().base.corner_radius == Some(4.0) — narrower than Button's 6.0"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_text_field_theme_light_focus_pseudo_state_pins() {
    let tf = text_field_theme_light();
    assert_overlay_fully_default(
        &tf.focus,
        "text_field_theme_light().focus (v0.1: Style::default())",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_text_field_theme_light_disabled_pseudo_state_pins() {
    let tf = text_field_theme_light();
    assert_eq!(
        tf.disabled.opacity,
        Some(Theme::light().derived_disabled_opacity()),
        "text_field_theme_light().disabled.opacity == the light theme's derived dim \
         (card w3-03) — applied last per ARCH §8.4:1481"
    );
    assert_overlay_silent_except_opacity(&tf.disabled, "text_field_theme_light().disabled");
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_text_field_theme_dark_base_pins_palette_semantics() {
    let tf = text_field_theme_dark();
    assert_eq!(
        solid_bg(&tf.base),
        Color::rgb(0x2C, 0x2C, 0x2E),
        "text_field_theme_dark().base.background == Paint::Solid(#2C2C2E) (surface dark)"
    );
    assert_eq!(
        ink(&tf.base, &Theme::dark()),
        Some(Color::rgb(0xFF, 0xFF, 0xFF)),
        "text_field_theme_dark().base.color == Some(#FFFFFF) (white text)"
    );
    assert_eq!(
        tf.base.corner_radius,
        Some(4.0.into()),
        "text_field_theme_dark().base.corner_radius == Some(4.0)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_text_field_theme_dark_focus_pseudo_state_pins() {
    let tf = text_field_theme_dark();
    assert_overlay_fully_default(
        &tf.focus,
        "text_field_theme_dark().focus (v0.1: Style::default())",
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_text_field_theme_dark_disabled_pseudo_state_pins() {
    let tf = text_field_theme_dark();
    assert_eq!(
        tf.disabled.opacity,
        Some(Theme::dark().derived_disabled_opacity()),
        "text_field_theme_dark().disabled.opacity == the dark theme's derived dim (card w3-03)"
    );
    assert_overlay_silent_except_opacity(&tf.disabled, "text_field_theme_dark().disabled");
}

// =====================================================================
// DialogTheme — per-state pins (light + dark)
// =====================================================================

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_dialog_theme_light_base_pins_palette_semantics() {
    let d = dialog_theme_light();
    assert_eq!(
        solid_bg(&d.base),
        Color::rgb(0xFF, 0xFF, 0xFF),
        "dialog_theme_light().base.background == Paint::Solid(#FFFFFF) (white dialog surface)"
    );
    assert_eq!(
        d.base.corner_radius,
        Some(8.0.into()),
        "dialog_theme_light().base.corner_radius == Some(8.0) — wider than Button's 6.0 + TextField's 4.0"
    );
    // v0.1 invariant per Q32: DialogTheme stays single-state — no
    // pseudo-state overlay sub-fields. The `overlay` styling joins in
    // Phase 3 (theme.rs:323-325). Pin positively that no overlay has
    // been silently added.
    assert!(
        d.base.opacity.is_none(),
        "dialog_theme_light().base.opacity stays None (no overlay on base)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_dialog_theme_dark_base_pins_palette_semantics() {
    let d = dialog_theme_dark();
    assert_eq!(
        solid_bg(&d.base),
        Color::rgb(0x2C, 0x2C, 0x2E),
        "dialog_theme_dark().base.background == Paint::Solid(#2C2C2E) (surface dark — same hex as TextField dark surface)"
    );
    assert_eq!(
        d.base.corner_radius,
        Some(8.0.into()),
        "dialog_theme_dark().base.corner_radius == Some(8.0)"
    );
    assert!(
        d.base.opacity.is_none(),
        "dialog_theme_dark().base.opacity stays None"
    );
}

// =====================================================================
// Cross-theme distinctness pins — forbid light=dark copy-paste
// =====================================================================

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_light_vs_dark_base_background_distinct() {
    // Per card-spec sub-deliverable A "cross-theme-distinctness pin":
    // button_theme_light().base.background != button_theme_dark().base.background.
    // Forbids accidental "light = dark" copy-paste regression on the
    // load-bearing button-fill cascade.
    let l = button_theme_light();
    let d = button_theme_dark();
    let l_bg = solid_bg(&l.base);
    let d_bg = solid_bg(&d.base);
    assert_ne!(
        l_bg, d_bg,
        "button_theme_light().base.background ({l_bg:?}) MUST differ from button_theme_dark().base.background ({d_bg:?})"
    );
    // Belt-and-suspenders: pin the actual delta (light is #0069DB;
    // dark is #0070E8; differ in green+blue channels).
    assert_eq!(
        l_bg,
        Color::rgb(0x00, 0x69, 0xDB),
        "button_theme_light().base.background literal pin"
    );
    assert_eq!(
        d_bg,
        Color::rgb(0x00, 0x70, 0xE8),
        "button_theme_dark().base.background literal pin"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_text_field_theme_light_vs_dark_base_background_distinct() {
    let l = text_field_theme_light();
    let d = text_field_theme_dark();
    let l_bg = solid_bg(&l.base);
    let d_bg = solid_bg(&d.base);
    assert_ne!(
        l_bg, d_bg,
        "text_field_theme_light().base.background ({l_bg:?}) MUST differ from text_field_theme_dark().base.background ({d_bg:?})"
    );
    // Also pin the cross-theme color distinctness (black-on-white vs
    // white-on-dark — the fundamental input-readability invariant).
    // RESOLVED, not declared: two packs naming different roles that happen to
    // land on the same ink would satisfy an unresolved comparison while the
    // readability invariant this pins is broken on screen.
    assert_ne!(
        ink(&l.base, &Theme::light()),
        ink(&d.base, &Theme::dark()),
        "TextFieldTheme::{{light,dark}}().base.color MUST differ (readability invariant)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_dialog_theme_light_vs_dark_base_background_distinct() {
    let l = dialog_theme_light();
    let d = dialog_theme_dark();
    let l_bg = solid_bg(&l.base);
    let d_bg = solid_bg(&d.base);
    assert_ne!(
        l_bg, d_bg,
        "dialog_theme_light().base.background ({l_bg:?}) MUST differ from dialog_theme_dark().base.background ({d_bg:?})"
    );
}

// =====================================================================
// Cross-pseudo-state distinctness pins — forbid degenerate equal-overlay
// =====================================================================

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_light_hover_vs_active_opacity_distinct() {
    // Per card-spec sub-deliverable A "cross-pseudo-state-distinctness
    // pin": `button_theme_light().hover.opacity != button_theme_light().active.opacity`.
    // Forbids degenerate equal-overlay sub-state regressions (hover
    // and active must produce VISIBLY distinct feedback per HIG).
    let bt = button_theme_light();
    assert_ne!(
        bt.hover.wash, bt.active.wash,
        "button_theme_light().hover layer ({:?}) MUST differ from .active ({:?}) — \
         distinct pseudo-state feedback per HIG. Card `w3-13` moved the magnitude into \
         `theme.wash.{{hover,pressed}}`, so this pin now forbids a RETUNE that collapses \
         the two alphas onto each other — which is the regression it always meant",
        bt.hover.wash, bt.active.wash
    );
    // Same pin for dark mode (overlay opacities are theme-blind in
    // v0.1 — see seam_d7_l2_button_theme_hover_opacity_symmetric_across_themes).
    let btd = button_theme_dark();
    assert_ne!(
        btd.hover.wash, btd.active.wash,
        "button_theme_dark().hover layer ({:?}) MUST differ from .active ({:?})",
        btd.hover.wash, btd.active.wash
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_light_hover_vs_disabled_opacity_distinct() {
    // hover (0.85) vs disabled (0.4) — these MUST differ; hover is
    // the lightest overlay; disabled is the heaviest. A regression
    // making them equal would mean "hovered button looks disabled"
    // (a v0.1 ship-blocker UX bug).
    let bt = button_theme_light();
    assert_ne!(
        bt.hover.opacity, bt.disabled.opacity,
        "button_theme_light().hover.opacity ({:?}) MUST differ from .disabled.opacity ({:?})",
        bt.hover.opacity, bt.disabled.opacity
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_light_active_vs_disabled_opacity_distinct() {
    // active (0.7) vs disabled (0.4) — these MUST differ; pressing
    // an enabled button must NOT look like a disabled button.
    let bt = button_theme_light();
    assert_ne!(
        bt.active.opacity, bt.disabled.opacity,
        "button_theme_light().active.opacity ({:?}) MUST differ from .disabled.opacity ({:?})",
        bt.active.opacity, bt.disabled.opacity
    );
}

// =====================================================================
// Cross-theme symmetry pins — the pointer overlays are theme-blind; the
// DISABLED dim is theme-skinned since card `w3-03` (each theme's derivation
// at the owner's T = 3.0), the atomic update this block asked for.
// =====================================================================

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_button_theme_hover_opacity_symmetric_across_themes() {
    // v0.1 invariant: pseudo-state opacity overlays are theme-blind
    // (same magnitude in light + dark). A future card that
    // theme-skins the overlays (e.g., "dark mode hover = 0.92,
    // light mode hover = 0.85") atomically updates BOTH this pin
    // and the per-state pins above. The pin makes the design
    // decision explicit at the test-file layer.
    assert_eq!(
        button_theme_light().hover.opacity,
        button_theme_dark().hover.opacity,
        "ButtonTheme hover.opacity v0.1 invariant: theme-blind across light/dark"
    );
    assert_eq!(
        button_theme_light().active.opacity,
        button_theme_dark().active.opacity,
        "ButtonTheme active.opacity v0.1 invariant: theme-blind"
    );
    assert_eq!(
        button_theme_light().disabled.opacity,
        Some(Theme::light().derived_disabled_opacity()),
        "ButtonTheme disabled.opacity: the light theme's derived dim (card w3-03)"
    );
    assert_eq!(
        button_theme_dark().disabled.opacity,
        Some(Theme::dark().derived_disabled_opacity()),
        "ButtonTheme disabled.opacity: the dark theme's derived dim (card w3-03)"
    );
}

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_text_field_theme_disabled_opacity_is_each_themes_derivation() {
    // Card `w3-03`: the disabled overlay is theme-SKINNED — each theme's
    // body ink over its surface at the owner's T = 3.0 — so light and dark
    // differ (the retired v0.1 pin had them equal).
    let (light, dark) = (
        text_field_theme_light().disabled.opacity,
        text_field_theme_dark().disabled.opacity,
    );
    assert_eq!(light, Some(Theme::light().derived_disabled_opacity()));
    assert_eq!(dark, Some(Theme::dark().derived_disabled_opacity()));
    assert_ne!(light, dark, "the dim is per theme");
}

// =====================================================================
// Sub-theme corner_radius cross-distinctness — widget-shape pin
// =====================================================================

// SEAM-TEST-TAXONOMY: cell=D7×L2; kind=ship-gate; mechanism=rgb-literal-comparison
#[test]
fn seam_d7_l2_sub_theme_corner_radius_widget_shape_pins() {
    // The three sub-themes have DIFFERENT corner-radius magnitudes
    // by design (Button=6.0, TextField=4.0, Dialog=8.0). A regression
    // homogenizing them would lose the visual hierarchy. Pin all
    // three explicitly + assert pairwise distinctness.
    let button_r = button_theme_light().base.corner_radius;
    let text_field_r = text_field_theme_light().base.corner_radius;
    let dialog_r = dialog_theme_light().base.corner_radius;

    assert_eq!(
        button_r,
        Some(6.0.into()),
        "ButtonTheme corner_radius == 6.0"
    );
    assert_eq!(
        text_field_r,
        Some(4.0.into()),
        "TextFieldTheme corner_radius == 4.0"
    );
    assert_eq!(
        dialog_r,
        Some(8.0.into()),
        "DialogTheme corner_radius == 8.0"
    );

    assert_ne!(button_r, text_field_r, "Button != TextField corner_radius");
    assert_ne!(button_r, dialog_r, "Button != Dialog corner_radius");
    assert_ne!(text_field_r, dialog_r, "TextField != Dialog corner_radius");

    // And the same shape in dark mode (corner_radius is theme-blind).
    assert_eq!(
        button_theme_dark().base.corner_radius,
        button_r,
        "ButtonTheme corner_radius theme-blind"
    );
    assert_eq!(
        text_field_theme_dark().base.corner_radius,
        text_field_r,
        "TextFieldTheme corner_radius theme-blind"
    );
    assert_eq!(
        dialog_theme_dark().base.corner_radius,
        dialog_r,
        "DialogTheme corner_radius theme-blind"
    );
}
