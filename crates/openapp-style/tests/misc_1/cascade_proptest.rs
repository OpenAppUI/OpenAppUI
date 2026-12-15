//! Phase-1 Test #1 (PLAN §8.2 line 953) — inherited-vs-reset cascade
//! correctness via property test.
//!
//! Setup: 4-level Container nesting. Set `color` (inherited) and
//! `padding` (reset) at the root. Every leaf must inherit `color`; only
//! the root retains a non-default `padding`.
//!
//! The proptest randomizes:
//! - the depth of the tree (between 2 and 6 levels — 4 in expectation,
//!   with both ends covered);
//! - the initial root color (R/G/B in `0..=255`);
//! - the initial root padding (top/right/bottom/left in `0.0..=64.0`);
//! - whether intermediate levels override `color` (which would break
//!   the inheritance chain if their `Some(_)` values aren't honored).

use openapp_geo::Insets;
use openapp_paint::Color;
use openapp_style::{cascade, ComputedStyle, Style, Theme};
use proptest::prelude::*;

fn build_root(color: Color, padding: Insets) -> ComputedStyle {
    let mut root = openapp_style::cascade_inherited(
        &ComputedStyle::root_default(),
        &Style::default().with_color(color),
    );
    root.padding = padding;
    root
}

/// Walk a tree of `depth` levels deep, applying the per-level overlay.
/// Each level cascades from its parent. Returns every level's
/// `ComputedStyle` so the test can assert on intermediate values too.
fn walk(root: ComputedStyle, depth: usize, overlays: &[Style]) -> Vec<ComputedStyle> {
    assert!(overlays.len() == depth);
    let mut out = Vec::with_capacity(depth + 1);
    out.push(root);
    for ovr in overlays {
        let parent = out.last().unwrap();
        let next = cascade(parent, ovr);
        out.push(next);
    }
    out
}

proptest! {
    /// 4-level nesting, color inherited, padding reset. Validates
    /// ARCH §8.3 — bug class is "child silently inherits a padding
    /// it shouldn't have."
    #[test]
    fn inherited_vs_reset_cascade_correctness_proptest(
        // Depth 2..=6 — covers Phase-1 PLAN's "4-level" expectation
        // plus shallower / deeper trees.
        depth in 2usize..=6,
        // Root color — random R/G/B; alpha pinned to 0xFF.
        r in 0u8..=255,
        g in 0u8..=255,
        b in 0u8..=255,
        // Root padding — random non-zero top/right/bottom/left.
        pt in 1.0f32..=64.0,
        pr in 1.0f32..=64.0,
        pb in 1.0f32..=64.0,
        pl in 1.0f32..=64.0,
        // Whether each intermediate level explicitly sets
        // `padding = None` (default) vs leaves it as `..Default`.
        // (Default::default() sets it to None, so this is a no-op
        // semantically — left here for completeness if a future change
        // adds a non-default `..Default` for `padding`.)
        _intermediate_padding_none in any::<bool>(),
    ) {
        let root_color = Color::rgba(r, g, b, 0xFF);
        let root_padding = Insets { top: pt, right: pr, bottom: pb, left: pl };
        let root = build_root(root_color, root_padding);

        // All overlays are default — i.e. every intermediate level
        // sets nothing. Inherited fields must propagate; reset fields
        // must drop to their per-widget default.
        let overlays: Vec<Style> = (0..depth).map(|_| Style::default()).collect();
        let chain = walk(root, depth, &overlays);

        // The leaf — `chain[depth]` — and every intermediate level
        // must inherit `color` from the root.
        for (i, cs) in chain.iter().enumerate() {
            prop_assert_eq!(
                cs.ink(&Theme::light()),
                root_color,
                "color at level {} should equal root",
                i
            );
        }

        // The root retains its non-default padding (level 0).
        prop_assert_eq!(chain[0].padding, root_padding, "root must keep its padding");
        // Every level >= 1 must have reset padding to default (zero).
        for (i, cs) in chain.iter().enumerate().skip(1) {
            prop_assert_eq!(cs.padding, Insets::default(), "padding at level {} should be reset to default", i);
        }
    }

    /// When an intermediate level sets `color = Some(other)`, every
    /// level at-or-below it inherits the *new* color (not the root's).
    #[test]
    fn cascade_chain_picks_up_intermediate_color_overrides(
        depth in 3usize..=6,
        // Override-at level must be in [1, depth-1] so it's strictly
        // intermediate.
        override_at_raw in 1usize..=5,
    ) {
        let depth = depth.max(3);
        let override_at = (override_at_raw % (depth - 1)) + 1;

        let root_color = Color::rgb(0xFF, 0x00, 0x00);
        let alt_color = Color::rgb(0x00, 0xFF, 0x00);
        let root = build_root(root_color, Insets::default());

        let mut overlays: Vec<Style> = (0..depth).map(|_| Style::default()).collect();
        overlays[override_at - 1] = Style::default().with_color(alt_color);

        let chain = walk(root, depth, &overlays);

        // Levels 0..override_at carry root_color.
        for (i, cs) in chain.iter().enumerate().take(override_at) {
            prop_assert_eq!(
                cs.ink(&Theme::light()),
                root_color,
                "level {} should still be root_color",
                i
            );
        }
        // Levels >= override_at carry alt_color.
        for (i, cs) in chain.iter().enumerate().skip(override_at) {
            prop_assert_eq!(
                cs.ink(&Theme::light()),
                alt_color,
                "level {} should pick up alt_color from override at level {}",
                i, override_at
            );
        }
    }
}
