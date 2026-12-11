//! [`theme_diff_tag`] — classify the style-visible delta between two RESOLVED
//! [`Theme`]s as the strongest [`FieldTag`] any differing field carries, or
//! `None` when they are visually identical.
//!
//! A `with_theme` scope's effect calls this to decide dirty scope on a payload
//! change: `None` → dedup (no flip); `Some(PaintOnly)` → paint-dirty only;
//! `Some(LayoutAffecting)` → subtree re-measure. Since CARD B1 a `Theme` is
//! TOKENS ONLY, so this diffs every TOKEN role + ramp (color roles, the
//! `type_scale` / `spacing` / `radius` / `elevation` ramps — CARD B3) and the
//! [`ComputedStyle::from_theme`] projection, routing each differing field
//! through [`field_tag::classify`]. There are no per-widget-kind sub-theme
//! slots left to diff — a widget's default appearance is a pure function of the
//! tokens diffed here (`crate::defaults`), so a token change is the only thing
//! that can move a default and it is always caught.
//!
//! # Destructure-no-rest discipline
//!
//! [`theme_diff_tag`] destructures [`Theme`] with NO `..` rest pattern (the same
//! discipline as the hand-written `Style` `PartialEq`): a new field on `Theme`
//! is a COMPILE ERROR here, forcing an explicit diff decision for it rather than
//! silently dropping out of the comparison.

use crate::theme::Theme;
use crate::FieldTag;

/// **A theme scope's delivery of a theme change** (`with_theme`).
/// Classifies `old → new` with [`theme_diff_tag`] (the ONE classifier the
/// window's theme edge, `Runtime::subscribe_theme`, shares) and bumps
/// `paint_rev` on any visible change, `layout_rev` too on a layout-affecting
/// one. The revisions are Signals the scope's node reads under the runtime's
/// tracking guards, so a change dirties that node, moves the widget
/// invalidation clock (the geometry preparation gate reopens, and every node
/// whose resolved theme moved is prepared again) and, on `layout_rev`,
/// re-measures. `old == None` (the first resolve, a mount) delivers nothing:
/// a fresh subtree is dirty already.
pub fn deliver_theme_delta(
    old: Option<&Theme>,
    new: &Theme,
    paint_rev: &openapp_signals::Signal<u64>,
    layout_rev: &openapp_signals::Signal<u64>,
) {
    let Some(tag) = old.and_then(|old| theme_diff_tag(old, new)) else {
        return;
    };
    paint_rev.update(|v| *v = v.wrapping_add(1));
    if tag == FieldTag::LayoutAffecting {
        layout_rev.update(|v| *v = v.wrapping_add(1));
    }
}

/// Classify the style-visible delta between two RESOLVED [`Theme`]s.
///
/// Returns the STRONGEST [`FieldTag`] any differing style-visible field
/// carries (`LayoutAffecting` dominates `PaintOnly` dominates
/// `AccessibilityOnly`), or `None` when the two themes are visually identical.
///
/// Diffed (CARD B3 — first-class over EVERY token):
///
/// - every **color role** — `primary` / `secondary` / `on_primary` /
///   `background` / `surface` / `on_background` / `error` — each `PaintOnly`.
///   `primary` / `on_primary` also feed the cascade-root `accent` / `on_accent`
///   projection (CARD F), so they are caught even when the resolved `buttons`
///   set is overridden and does not move;
/// - every **token ramp** — the whole `type_scale` and `spacing` ramps are
///   `LayoutAffecting` (`from_theme` copies `type_scale` onto the cascade root
///   and the menu family reads `small` / `title` on the layout pass — CARD
///   A4/A5; `spacing` is a layout token by design), while `radius` (corner
///   radius) and `elevation` (shadows) are `PaintOnly`;
/// - `font_family` (`LayoutAffecting`).
///
/// NOT diffed: the `is_dark` mode metadata bit — it has no independent
/// style-visible field of its own (a real mode flip always co-changes the color
/// roles, which ARE diffed).
///
/// Where a token ramp has no cascade projection or `Style`-slot consumer YET
/// (`spacing`, `radius`, `elevation`), its classification is the *conservative
/// forward* direction: an over-classification only costs an identical
/// re-measure / re-paint, never a missed change, and a consumer landing in a
/// later wave is already correctly tagged.
///
/// [`ComputedStyle::from_theme`]: crate::ComputedStyle::from_theme
/// [`field_tag::classify`]: crate::field_tag::classify
pub fn theme_diff_tag(a: &Theme, b: &Theme) -> Option<FieldTag> {
    // Card w3-26 — every token's diff class is the `diff` column of its line in
    // the `theme_tokens!` table (`theme_tokens.rs`); the generated
    // `token_diff_tags` reports each changed token's class and this folds them
    // to the strongest. A new token cannot go undiffed: its line must name a
    // class.
    //
    // CARD B1 — `Theme` carries TOKENS ONLY: every widget's default appearance
    // is a pure function of the tokens diffed here (`crate::defaults`), so a
    // token change is the ONLY thing that can move a default.
    let mut tag: Option<FieldTag> = None;
    crate::theme_tokens::token_diff_tags(a, b, |changed| tag = strongest(tag, changed));
    tag
}

/// The strongest of two optional tags: `LayoutAffecting` dominates
/// `PaintOnly` dominates `AccessibilityOnly`; two `None`s are `None`.
fn strongest(a: Option<FieldTag>, b: Option<FieldTag>) -> Option<FieldTag> {
    match (a, b) {
        (Some(FieldTag::LayoutAffecting), _) | (_, Some(FieldTag::LayoutAffecting)) => {
            Some(FieldTag::LayoutAffecting)
        }
        // `InteractionState` (card `w3-05`) owes paint AND accessibility, so
        // it outranks either alone. Theme diffing never produces it (it is a
        // runtime read of a node's disabled input); the match stays total.
        (Some(FieldTag::InteractionState), _) | (_, Some(FieldTag::InteractionState)) => {
            Some(FieldTag::InteractionState)
        }
        (Some(FieldTag::PaintOnly), _) | (_, Some(FieldTag::PaintOnly)) => {
            Some(FieldTag::PaintOnly)
        }
        (Some(FieldTag::AccessibilityOnly), _) | (_, Some(FieldTag::AccessibilityOnly)) => {
            Some(FieldTag::AccessibilityOnly)
        }
        // `ContentScoped` is the weakest tag (re-preparation only, no dirty
        // bit). Theme diffing never produces it — style fields classify to
        // paint/layout/a11y — but the match must stay total; it ranks below
        // every real tag, so it only survives when it is the sole input.
        (Some(FieldTag::ContentScoped), _) | (_, Some(FieldTag::ContentScoped)) => {
            Some(FieldTag::ContentScoped)
        }
        (None, None) => None,
    }
}
