//! **w-unit (`with_theme` C1)** — `theme_diff_tag` classification
//! (`with_theme` SPEC §Q5 / §Public API `theme_diff.rs`).
//!
//! Pins:
//!
//! - **None (dedup)** — two identical resolved themes diff to `None` (the
//!   payload-dedup path: a value-equal rewrite is a no-op);
//! - **PaintOnly** — a token color / radius / elevation change (`on_background`,
//!   `radius`, `elevation`, the color roles) diffs to `PaintOnly`;
//! - **LayoutAffecting** — a token type/spacing change (`type_scale`,
//!   `spacing`, `font_family`) diffs to `LayoutAffecting`;
//! - **strongest dominates** — a theme differing in BOTH a paint-only AND a
//!   layout token diffs to `LayoutAffecting`.
//!
//! CARD B1: a `Theme` is TOKENS ONLY, so `theme_diff_tag` diffs the token roles
//! + ramps and nothing else (a widget's default appearance is a pure function of
//! those tokens). The former per-widget sub-theme `Style`-slot diff arms are
//! gone; the tests that exercised them are deleted.
//!
//! # RED-first evidence (AP#18 revert-replay)
//!
//! - Revert the `font_size_body` diff line to a no-op ⇒
//!   `font_size_body_change_is_layout_affecting` RED.
//! - Revert `strongest` to `|a, _| a` ⇒ `layout_dominates_paint` RED (a
//!   paint-first then layout accumulation would report PaintOnly).

use openapp_paint::Color;
use openapp_style::{theme_diff_tag, FieldTag, Theme};

const MAGENTA: Color = Color::rgb(0xFF, 0x00, 0xFF);

#[test]
fn identical_themes_diff_to_none() {
    assert_eq!(
        theme_diff_tag(&Theme::light(), &Theme::light()),
        None,
        "two identical resolved themes are visually identical → None (dedup)"
    );
    assert_eq!(
        theme_diff_tag(&Theme::dark(), &Theme::dark()),
        None,
        "identical dark themes → None"
    );
}

#[test]
fn on_background_color_change_is_paint_only() {
    let a = Theme::light();
    let mut b = Theme::light();
    b.on_background = MAGENTA;
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::PaintOnly),
        "on_background is a from_theme color (PaintOnly), no layout field changed"
    );
}

#[test]
fn font_size_body_change_is_layout_affecting() {
    let a = Theme::light();
    let mut b = Theme::light();
    b.type_scale.body += 6.0;
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::LayoutAffecting),
        "body font size is a LayoutAffecting from_theme field"
    );
}

// CARD B1: `theme_diff_tag` no longer diffs per-widget sub-theme `Style` slots
// — a `Theme` is TOKENS ONLY, and every widget's default appearance is a pure
// function of the tokens (resolved on read by `openapp_style::defaults`), so a
// token change is the only thing that can move a default and it is caught by the
// token arms below. The four ex-`sub_theme_slot_*` tests (which mutated a stored
// `buttons.primary.base` slot field) are deleted with this rationale — that
// independently-mutable slot no longer exists.

#[test]
fn layout_dominates_paint() {
    // Differ in BOTH a paint-only color AND a layout font size → the strongest
    // tag (LayoutAffecting) dominates.
    let a = Theme::light();
    let mut b = Theme::light();
    b.on_background = MAGENTA; // PaintOnly
    b.type_scale.body += 4.0; // LayoutAffecting
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::LayoutAffecting),
        "LayoutAffecting dominates PaintOnly when both differ"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// CARD B3 — theme_diff is FIRST-CLASS OVER TOKENS.
//
// Wave-A `theme_diff_tag` diffed the from_theme projection + the resolved
// sub-theme `Style` slots, but IGNORED most of the token ramps: only
// `type_scale.body` was compared, and `primary` / `secondary` / `on_primary`
// plus the whole `spacing` / `radius` / `elevation` ramps were destructured to
// `_`. That left two real gaps a `with_theme` scope could hit —
//   (1) a `type_scale.small` / `.title` change (menu-row / palette-search band —
//       LAYOUT via CARD A4's cascade read) was deduped to `None`;
//   (2) a `primary` role change whose button palette is OVERRIDDEN (so the
//       resolved `buttons` set does not move) still shifts the cascade-root
//       `accent`/`on_accent` projection (CARD F) but was invisible to the diff.
// B3 diffs every token role directly. Each witness below is band-aid-immune:
// the differing field is caught ONLY by its own new arm (the resolved sub-theme
// slots are byte-equal in each case), so dropping that arm flips the test RED.
// ─────────────────────────────────────────────────────────────────────────

/// A `type_scale.small` change (the menu-row ramp — read via CARD A4's cascade
/// on the LAYOUT pass) is LayoutAffecting. Pre-B3 only `type_scale.body` was
/// diffed, so this deduped to `None` (a themed menu that never re-laid-out).
#[test]
fn type_scale_small_change_is_layout_affecting() {
    let a = Theme::light();
    let mut b = Theme::light();
    b.type_scale.small += 3.0;
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::LayoutAffecting),
        "type_scale.small feeds the menu-row band on the layout pass (A4/A5) → \
         LayoutAffecting; pre-B3 this was silently deduped to None"
    );
}

/// A `type_scale.title` change (the command-palette search face) is likewise
/// LayoutAffecting.
#[test]
fn type_scale_title_change_is_layout_affecting() {
    let a = Theme::light();
    let mut b = Theme::light();
    b.type_scale.title += 3.0;
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::LayoutAffecting),
        "type_scale.title feeds the palette search face on the layout pass → \
         LayoutAffecting"
    );
}

/// A `spacing` ramp change is LayoutAffecting (spacing is a layout token by
/// design — the safe/conservative direction: a spacing consumer landing in a
/// later wave is already correctly classified, and an over-classification only
/// costs an identical re-measure, never a missed change).
#[test]
fn spacing_change_is_layout_affecting() {
    let a = Theme::light();
    let mut b = Theme::light();
    b.spacing.md += 4.0;
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::LayoutAffecting),
        "the spacing ramp is a layout token → LayoutAffecting"
    );
}

/// A `radius` ramp change is PaintOnly (corner radius is a paint field —
/// `FieldTag::classify(CornerRadius)` is PaintOnly).
#[test]
fn radius_change_is_paint_only() {
    let a = Theme::light();
    let mut b = Theme::light();
    b.radius.lg += 4.0;
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::PaintOnly),
        "the radius ramp is a paint token → PaintOnly"
    );
}

/// An `elevation` preset change is PaintOnly (shadows are a paint field —
/// `FieldTag::classify(Shadow)` is PaintOnly).
#[test]
fn elevation_change_is_paint_only() {
    let a = Theme::light();
    let mut b = Theme::light();
    b.elevation.menu.blur += 4.0;
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::PaintOnly),
        "the elevation ramp is a paint token → PaintOnly"
    );
}

/// A `secondary` role change is PaintOnly. `secondary` drives no resolved
/// button palette (D2: the Secondary variant is a baked neutral) and is not in
/// the from_theme projection, so pre-B3 a secondary-only change was invisible
/// (`None`). This pins the "every color role is diffed" contract: dropping the
/// `secondary` arm flips it RED.
#[test]
fn secondary_role_change_is_paint_only() {
    let a = Theme::light();
    let mut b = Theme::light();
    b.secondary = MAGENTA;
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::PaintOnly),
        "every color role is diffed directly (PaintOnly); secondary flows to no \
         other diffed datum, so only its own arm can catch it"
    );
}

/// A `primary` role change diffs to `PaintOnly`. CARD B1: there is no stored
/// resolved button set at all now — `primary` feeds the cascade-root `accent`
/// projection (CARD F) AND every Primary button pack derives its fill from it on
/// read, so the diff catches it via the direct `primary` token arm.
#[test]
fn primary_role_change_is_caught() {
    let a = Theme::light();
    let mut b = Theme::light();
    b.primary = MAGENTA;
    assert_eq!(
        theme_diff_tag(&a, &b),
        Some(FieldTag::PaintOnly),
        "primary feeds the cascade-root accent projection (CARD F) → PaintOnly"
    );
}
