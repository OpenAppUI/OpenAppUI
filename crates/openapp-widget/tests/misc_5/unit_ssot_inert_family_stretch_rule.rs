//! UNIT witness — **sizing-ssot-43, the inert-family-stretch rule** in the ONE
//! composition point [`openapp_widget::resolve_child_sizing`].
//!
//! # The rule
//!
//! A FAMILY-default `align_self: Stretch` (the fill family's cross-fill base
//! from [`openapp_widget::family_sizing_defaults`]) exists to cross-FILL a
//! child whose cross size is `auto`. When the child DECLARES a definite
//! (`Px`/`Percent`) extent on its parent's CROSS axis, CSS/taffy stretch can do
//! no work and degenerates to flex-start — silently defeating a parent's
//! declared `align_items: Center`/`End` (the Sonata top-bar divider discovery:
//! a 1×20 divider glued to the bar's top edge under `.align(Center)`). The
//! resolver therefore DROPS the family default to `None` in exactly that case,
//! so the child inherits the parent's `align_items` — the CSS `align-self:
//! auto` behavior a definite-size child gets on the web.
//!
//! # What is deliberately NOT dropped
//!
//! * A DECLARED `.align_self(Stretch)` — a declaration always wins, even where
//!   it degenerates (that is standard CSS and an explicit author choice).
//! * A min/max-only cross clamp — stretch still does real work there (the
//!   stretched extent is clamped, not replaced), per CSS Flexbox §9.4 which
//!   stretches any `auto` cross size regardless of clamps.
//! * `Dimension::Auto` — the SA-ARM-2 no-op declaration.
//! * A node with NO flex-line parent — `align_self` is inert there; the base
//!   is kept for byte-stability.
//! * A non-`Stretch` family base — the rule keys on `Stretch` specifically
//!   (dropping a hypothetical family `Center` would change placement).
//!
//! Pure-function arms over the taffy-free resolver — the SAME route both the
//! arena reconciler (W1b overlay + `ScrollViewport`/`StructuralContainer`
//! arms) and the detached ephemeral solve (`flex_helper`) take, so these arms
//! pin BOTH paths at once (the CARD-B lockstep contract).
//!
//! Run:
//! ```text
//! cargo test -p openapp-widget --test unit_ssot_inert_family_stretch_rule
//! ```

#![forbid(unsafe_code)]

use openapp_style::Dimension;
use openapp_widget::{
    resolve_child_sizing, Csz1Policy, FamilySizingDefaults, FlexDirection, LayoutStyle, SelfAlign,
};

/// The fill-family base row (`FillContainer`/`ScrollViewport`/`IntrinsicFill`,
/// non-root): grow 1, shrink 1, family `Stretch`.
fn fill_family() -> FamilySizingDefaults {
    FamilySizingDefaults {
        grow: 1.0,
        shrink: 1.0,
        align_self: Some(SelfAlign::Stretch),
    }
}

// ── The rule itself: definite declared CROSS extent drops the family Stretch. ─

#[test]
fn row_parent_definite_height_drops_family_stretch() {
    let declared = LayoutStyle::default().with_height(Dimension::Px(20.0));
    let r = resolve_child_sizing(
        fill_family(),
        &declared,
        Some(FlexDirection::Row),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        r.align_self, None,
        "sizing-ssot-43: a definite `.height(..)` under a Row parent makes the \
         family `Stretch` INERT (CSS stretches only an auto cross size) — the \
         resolver must drop it to `None` so the child inherits the parent's \
         `align_items` instead of degenerating to flex-start"
    );
}

#[test]
fn column_parent_definite_width_drops_family_stretch() {
    let declared = LayoutStyle::default().with_width(Dimension::Px(120.0));
    let r = resolve_child_sizing(
        fill_family(),
        &declared,
        Some(FlexDirection::Column),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        r.align_self, None,
        "sizing-ssot-43: a definite `.width(..)` under a Column parent is the \
         cross axis — the inert family `Stretch` must drop to `None`"
    );
}

#[test]
fn percent_cross_extent_drops_family_stretch() {
    let declared = LayoutStyle::default().with_height(Dimension::Percent(0.5));
    let r = resolve_child_sizing(
        fill_family(),
        &declared,
        Some(FlexDirection::Row),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        r.align_self, None,
        "sizing-ssot-43: a `Percent` cross extent is definite (resolves against \
         the parent box) — the family `Stretch` is equally inert and must drop"
    );
}

// ── The keep-arms: everything the rule must NOT touch. ────────────────────────

#[test]
fn main_axis_extent_keeps_family_stretch_and_trips_csz1() {
    let declared = LayoutStyle::default().with_width(Dimension::Px(120.0));
    let r = resolve_child_sizing(
        fill_family(),
        &declared,
        Some(FlexDirection::Row),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        r.align_self,
        Some(SelfAlign::Stretch),
        "a MAIN-axis-only declaration leaves the cross-axis family `Stretch` \
         intact — `.width(248)` in a Row stays the full-height sidebar \
         (WIDGETS.md §49.6)"
    );
    assert_eq!(
        (r.grow, r.shrink),
        (0.0, 0.0),
        "the SAME declaration trips CSZ-1 on the main axis — the two rules are \
         orthogonal and axis-disjoint"
    );
}

#[test]
fn min_max_cross_clamps_keep_family_stretch() {
    let declared = LayoutStyle::default()
        .with_min_height(Dimension::Px(10.0))
        .with_max_height(Dimension::Px(300.0));
    let r = resolve_child_sizing(
        fill_family(),
        &declared,
        Some(FlexDirection::Row),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        r.align_self,
        Some(SelfAlign::Stretch),
        "min/max-only cross clamps keep the family `Stretch` — stretch still \
         does real work there (the stretched extent is clamped, not replaced)"
    );
}

#[test]
fn auto_cross_dimension_keeps_family_stretch() {
    let declared = LayoutStyle::default().with_height(Dimension::Auto);
    let r = resolve_child_sizing(
        fill_family(),
        &declared,
        Some(FlexDirection::Row),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        r.align_self,
        Some(SelfAlign::Stretch),
        "`Dimension::Auto` is the SA-ARM-2 no-op declaration — it must not \
         trip the inert-stretch drop any more than it trips CSZ-1"
    );
}

#[test]
fn declared_stretch_survives_definite_cross_extent() {
    let declared = LayoutStyle::default()
        .with_height(Dimension::Px(20.0))
        .with_align_self(SelfAlign::Stretch);
    let r = resolve_child_sizing(
        fill_family(),
        &declared,
        Some(FlexDirection::Row),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        r.align_self,
        Some(SelfAlign::Stretch),
        "a DECLARED `.align_self(Stretch)` always wins — the rule strips only \
         the FAMILY default, never an author declaration (even a degenerate one)"
    );
}

#[test]
fn declared_center_wins_as_before() {
    let declared = LayoutStyle::default()
        .with_height(Dimension::Px(20.0))
        .with_align_self(SelfAlign::Center);
    let r = resolve_child_sizing(
        fill_family(),
        &declared,
        Some(FlexDirection::Row),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        r.align_self,
        Some(SelfAlign::Center),
        "the documented escape hatch (declared `align_self`) composes exactly \
         as before the rule"
    );
}

#[test]
fn no_flex_parent_keeps_family_stretch() {
    let declared = LayoutStyle::default().with_height(Dimension::Px(20.0));
    let r = resolve_child_sizing(fill_family(), &declared, None, Csz1Policy::Suppress);
    assert_eq!(
        r.align_self,
        Some(SelfAlign::Stretch),
        "with NO flex-line parent `align_self` is inert — the base is kept \
         (byte-stability; mirrors CSZ-1's `None`-parent no-fire)"
    );
}

#[test]
fn non_stretch_family_align_is_never_stripped() {
    let family = FamilySizingDefaults {
        grow: 0.0,
        shrink: 1.0,
        align_self: Some(SelfAlign::Center),
    };
    let declared = LayoutStyle::default().with_height(Dimension::Px(20.0));
    let r = resolve_child_sizing(
        family,
        &declared,
        Some(FlexDirection::Row),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        r.align_self,
        Some(SelfAlign::Center),
        "the rule keys on `Stretch` SPECIFICALLY — a (hypothetical) non-Stretch \
         family base is placement-meaningful with a definite cross size and \
         must never be dropped"
    );
}

#[test]
fn cross_declaration_leaves_grow_shrink_untouched() {
    let declared = LayoutStyle::default().with_height(Dimension::Px(20.0));
    let r = resolve_child_sizing(
        fill_family(),
        &declared,
        Some(FlexDirection::Row),
        Csz1Policy::Suppress,
    );
    assert_eq!(
        (r.grow, r.shrink),
        (1.0, 1.0),
        "a CROSS-axis-only declaration must not trip CSZ-1 — the fill family's \
         main-axis grow/shrink base survives (SA-ARM-1)"
    );
}
