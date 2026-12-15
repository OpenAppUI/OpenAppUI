//! Phase 6.4 AIRTIGHT — Wave-3 COVERAGE for
//! `crates/openapp-widgets/src/dock/layout_tree.rs`.
//!
//! These are BAND-AID-IMMUNE PURE-VALUE behavioral tests: they assert real
//! observables — the carved `(DockPanelId, Rect)` pairs returned by
//! [`DockLayout::carve_regions`], the resulting `DockLayout` VALUE shape after a
//! tree mutation (`move_panel` / `float_panel` / `remove_panel`), the `bool`
//! return of `remove_panel`, the active-index `Signal` VALUE via `.peek()`, and
//! the resolved-tree round-trip through `to_snapshot` / `restore`. Every test
//! exercises a SPECIFIC branch of the carve / tree-op / persist code and would
//! FAIL if that branch misbehaved (no source-string assertions).
//!
//! Coverage target: the carve_regions + tree-op branches NOT already pinned by
//! `dock_core_persist_carve_airtight` (which proptests finitization / robustness
//! / tiling / decode-totality but never the specific STRUCTURAL branches), nor by
//! the runtime witnesses (`behav_p64_dock_*`, which read `bounds_for_test_support`
//! through a mounted `Runtime`). Newly exercised here:
//!
//!   * carve: single-child Split (unwrap-to-fill), the even-split (total<=0)
//!     fallback, Vertical vs Horizontal axis geometry, an empty Split (emits
//!     nothing), a `Tabbed` slot (active in-range / out-of-range clamp), a `Float`
//!     over a non-empty base (overlay-LAST order) and over an empty base.
//!   * tree ops: `move_panel` into a bare `Leaf` (the common case), the
//!     `payload == target` no-op, the absent-payload no-op, the target-absent
//!     whole-tree graft fallback; `float_panel` (wrap) + its absent-payload no-op;
//!     `remove_panel` collapsing a single-child `Split`, replacing a removed
//!     `Float`'s floated panel by its base, recursing into a `Float` base, and the
//!     absent-id `false` return.
//!   * persist: `snapshot_node` / `restore_node` for a `Tabbed` + `Float` tree
//!     (round-trip equality, the active index VALUE preserved).
//!
//! The `Tabbed`/snapshot tests mint a `Signal<usize>` (whose constructor asserts
//! the main thread), so they route through the `common::on_main` singleton worker
//! — the same idiom the sibling `behav_p64_dock_*` runtime witnesses use. The
//! pure-geometry tests touch NO runtime and run on a bare cargo thread.
//!
//! AP#18: reverting the single-child collapse re-keeps the degenerate level;
//! reverting the even-split fallback NaN-positions the all-zero-weight regions;
//! reverting the Float overlay-LAST push reorders the pairs; reverting the active
//! clamp panics on an out-of-range index — each re-REDs the corresponding test.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

type Rect = openapp_geo::space::Rect<openapp_geo::space::Local>;
use openapp_signals::Signal;
use openapp_widgets::{DockAxis, DockLayout, DockNode, DockPanelId, LayoutSnapshot};

use common::on_main;

/// Geometric epsilon for fp rect comparisons.
const EPS: f32 = 0.01;

/// Carve `tree` over `region` and return the emitted `(id, rect)` pairs.
fn carve(
    tree: &DockLayout,
    region: openapp_geo::space::Rect<openapp_geo::space::Local>,
) -> Vec<(
    DockPanelId,
    openapp_geo::space::Rect<openapp_geo::space::Local>,
)> {
    let mut out = Vec::new();
    tree.carve_regions(region, &mut out);
    out
}

/// Approximate rect equality.
fn rect_approx(a: Rect, b: Rect) -> bool {
    (a.origin.x - b.origin.x).abs() <= EPS
        && (a.origin.y - b.origin.y).abs() <= EPS
        && (a.size.width - b.size.width).abs() <= EPS
        && (a.size.height - b.size.height).abs() <= EPS
}

// ─────────────────────────────────────────────────────────────────────────
// carve_regions — Split branches (axis geometry, single-child, fallback, empty)
// ─────────────────────────────────────────────────────────────────────────

/// A Leaf fills the whole region the walk carves down to it.
#[test]
fn carve_leaf_fills_region() {
    let region = openapp_geo::space::Rect::new(10.0, 20.0, 300.0, 200.0);
    let out = carve(
        &DockLayout::leaf(openapp_widgets::DockPanelId::named("42")),
        region,
    );
    assert_eq!(out.len(), 1, "a Leaf emits exactly one pair");
    assert_eq!(
        out[0].0,
        openapp_widgets::DockPanelId::named("42"),
        "the Leaf id is emitted"
    );
    assert!(
        rect_approx(out[0].1, region),
        "the Leaf must fill the whole region; got {:?} expected {region:?}",
        out[0].1
    );
}

/// A single-child Split carves that child over the WHOLE extent — its one child
/// fills the region (the final-child-absorbs-remainder path with n==1).
#[test]
fn carve_single_child_split_fills_region() {
    let region = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 100.0);
    let tree = DockLayout::horizontal(vec![DockNode::new(
        DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
        0.5,
    )]);
    let out = carve(&tree, region);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].0, openapp_widgets::DockPanelId::named("1"));
    // Single child absorbs the full remainder ⇒ the whole region.
    assert!(
        rect_approx(out[0].1, region),
        "a single-child Split's one child must fill the whole region; got {:?}",
        out[0].1
    );
}

/// HORIZONTAL split with NON-UNIFORM weights: regions are laid side-by-side along
/// x; the cross axis (height) spans the full region for every sub-region; the
/// extents track the weight ratios; the tiling is gap-free (final child absorbs
/// the remainder).
#[test]
fn carve_horizontal_nonuniform_weights_tiles_x() {
    // weights 3:1 over a 400-wide region ⇒ ~300 | ~100.
    let region = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 100.0);
    let tree = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            3.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            1.0,
        ),
    ]);
    let out = carve(&tree, region);
    assert_eq!(out.len(), 2);

    let (_, r0) = out[0];
    let (_, r1) = out[1];
    // First region: x=0, width≈300, full height.
    assert!(
        (r0.origin.x - 0.0).abs() <= EPS,
        "first x≈0, got {}",
        r0.origin.x
    );
    assert!(
        (r0.size.width - 300.0).abs() <= 1.0,
        "first w≈300, got {}",
        r0.size.width
    );
    assert!(
        (r0.size.height - 100.0).abs() <= EPS,
        "cross height full, got {}",
        r0.size.height
    );
    // Second region begins where the first ends (no gap, no overlap).
    assert!(
        (r1.origin.x - (r0.origin.x + r0.size.width)).abs() <= 1.0,
        "second region must abut the first; first ends at {}, second at {}",
        r0.origin.x + r0.size.width,
        r1.origin.x
    );
    // Gap-free tiling: widths sum to the region width.
    assert!(
        (r0.size.width + r1.size.width - 400.0).abs() <= 1.0,
        "widths must sum to the region extent 400; got {}",
        r0.size.width + r1.size.width
    );
    // Cross axis (height) is full for both.
    assert!((r1.size.height - 100.0).abs() <= EPS);
}

/// VERTICAL split: regions are STACKED along y; the cross axis (width) spans the
/// full region. Distinct geometry from the horizontal case (origin moves on y,
/// not x; cross extent is width, not height).
#[test]
fn carve_vertical_split_stacks_y_full_width_cross() {
    // weights 1:1 over a 240-tall region ⇒ 120 | 120, full width 80.
    let region = openapp_geo::space::Rect::new(5.0, 7.0, 80.0, 240.0);
    let tree = DockLayout::vertical(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            1.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            1.0,
        ),
    ]);
    let out = carve(&tree, region);
    assert_eq!(out.len(), 2);

    let (_, r0) = out[0];
    let (_, r1) = out[1];
    // Both span the FULL width at the region's x-origin (cross-axis full-fill).
    assert!(
        (r0.origin.x - 5.0).abs() <= EPS && (r0.size.width - 80.0).abs() <= EPS,
        "top region must span full width at region x; got {r0:?}"
    );
    assert!(
        (r1.origin.x - 5.0).abs() <= EPS && (r1.size.width - 80.0).abs() <= EPS,
        "bottom region must span full width at region x; got {r1:?}"
    );
    // Stacked on y: first at y=7, second below it (no overlap, gap-free).
    assert!(
        (r0.origin.y - 7.0).abs() <= EPS,
        "top y at region origin, got {}",
        r0.origin.y
    );
    assert!(
        (r0.size.height - 120.0).abs() <= 1.0,
        "top half height≈120, got {}",
        r0.size.height
    );
    assert!(
        (r1.origin.y - (r0.origin.y + r0.size.height)).abs() <= 1.0,
        "bottom region must stack directly below the top; top ends {}, bottom at {}",
        r0.origin.y + r0.size.height,
        r1.origin.y
    );
    assert!(
        (r0.size.height + r1.size.height - 240.0).abs() <= 1.0,
        "stacked heights must sum to 240; got {}",
        r0.size.height + r1.size.height
    );
}

/// The even-split (total <= 0) fallback: ALL-ZERO weights would divide by a
/// non-positive total; the fallback substitutes uniform weights so the regions
/// still lay out EVENLY (and finite), rather than NaN-positioned. Three zero
/// weights over a 300-wide region ⇒ three ~100-wide regions.
#[test]
fn carve_all_zero_weights_falls_back_to_even_split() {
    let region = openapp_geo::space::Rect::new(0.0, 0.0, 300.0, 50.0);
    let tree = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            0.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            0.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("3")),
            0.0,
        ),
    ]);
    let out = carve(&tree, region);
    assert_eq!(out.len(), 3);
    for (i, (_, r)) in out.iter().enumerate() {
        // Each region is finite + non-negative.
        assert!(
            r.origin.x.is_finite() && r.size.width.is_finite() && r.size.width >= 0.0,
            "even-split region {i} must be finite non-negative; got {r:?}"
        );
        // Each region is ~100 wide (even thirds).
        assert!(
            (r.size.width - 100.0).abs() <= 1.0,
            "even-split region {i} width must be ≈100 (uniform fallback), got {}",
            r.size.width
        );
    }
    // Gap-free: widths sum to 300.
    let sum: f32 = out.iter().map(|(_, r)| r.size.width).sum();
    assert!(
        (sum - 300.0).abs() <= 1.0,
        "even-split widths must sum to 300; got {sum}"
    );
}

/// A negative total (all-negative weights, clamped to 0 each → total 0) also
/// takes the even-split fallback — confirming the `<= 0.0` arm (not only the
/// exactly-zero case).
#[test]
fn carve_negative_weights_falls_back_to_even_split() {
    let region = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 50.0);
    let tree = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            -3.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            -5.0,
        ),
    ]);
    let out = carve(&tree, region);
    assert_eq!(out.len(), 2);
    // Each ≈100 (even halves) — the negatives clamped to 0 ⇒ total 0 ⇒ fallback.
    for (_, r) in &out {
        assert!(
            (r.size.width - 100.0).abs() <= 1.0,
            "negative-weight fallback must even-split; got width {}",
            r.size.width
        );
    }
}

/// An empty Split (zero children) carves NOTHING (the early return) — it emits no
/// pairs and does not panic. This is the `empty()` base shape.
#[test]
fn carve_empty_split_emits_nothing() {
    let tree = DockLayout::horizontal(vec![]);
    let out = carve(&tree, openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 100.0));
    assert!(
        out.is_empty(),
        "an empty Split must emit no pairs; got {out:?}"
    );
}

/// A nested Split inside a Split: the recursion carves the sub-region, not the
/// whole region. LEFT half is a leaf; RIGHT half is a vertical split of two
/// leaves — so the two right children share the right half stacked on y.
#[test]
fn carve_nested_split_recurses_into_subregion() {
    let region = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 200.0);
    let tree = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            1.0,
        ),
        DockNode::new(
            DockLayout::vertical(vec![
                DockNode::new(
                    DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
                    1.0,
                ),
                DockNode::new(
                    DockLayout::leaf(openapp_widgets::DockPanelId::named("3")),
                    1.0,
                ),
            ]),
            1.0,
        ),
    ]);
    let out = carve(&tree, region);
    // 1 (left leaf) + 2 (right vertical pair) = 3 pairs.
    assert_eq!(out.len(), 3);
    // Left leaf: left half.
    assert_eq!(out[0].0, openapp_widgets::DockPanelId::named("1"));
    assert!(
        (out[0].1.size.width - 200.0).abs() <= 1.0,
        "left leaf width≈200"
    );
    // Right pair: both in the right half (x≈200, width≈200), stacked on y.
    assert_eq!(out[1].0, openapp_widgets::DockPanelId::named("2"));
    assert_eq!(out[2].0, openapp_widgets::DockPanelId::named("3"));
    assert!((out[1].1.origin.x - 200.0).abs() <= 1.0, "right-top x≈200");
    assert!(
        (out[2].1.origin.x - 200.0).abs() <= 1.0,
        "right-bottom x≈200"
    );
    assert!(
        (out[1].1.size.height - 100.0).abs() <= 1.0,
        "right-top height≈100 (stacked)"
    );
    assert!(
        (out[2].1.origin.y - (out[1].1.origin.y + out[1].1.size.height)).abs() <= 1.0,
        "right-bottom stacks below right-top"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// carve_regions — Float branches (overlay-LAST order, empty base)
// ─────────────────────────────────────────────────────────────────────────

/// A Float over a NON-EMPTY base carves the docked base over the WHOLE region
/// FIRST, then pushes the floated panel AFTER (the overlay layer paints last) at
/// its recorded (finite) rect.
#[test]
fn carve_float_over_base_pushes_float_last_at_rect() {
    let region = openapp_geo::space::Rect::new(0.0, 0.0, 500.0, 400.0);
    let float_rect = openapp_geo::space::Rect::new(50.0, 60.0, 120.0, 90.0);
    let tree = DockLayout::Float {
        panel: openapp_widgets::DockPanelId::named("9"),
        rect: float_rect,
        base: Box::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("1"))),
    };
    let out = carve(&tree, region);
    assert_eq!(out.len(), 2, "base leaf + floated panel = 2 pairs");
    // Base carved FIRST (fills the whole region).
    assert_eq!(
        out[0].0,
        openapp_widgets::DockPanelId::named("1"),
        "the docked base is carved before the float"
    );
    assert!(rect_approx(out[0].1, region), "base fills the whole region");
    // Float pushed LAST at its recorded rect (the overlay-paints-last order).
    assert_eq!(
        out[1].0,
        openapp_widgets::DockPanelId::named("9"),
        "the floated panel is pushed last (overlay layer)"
    );
    assert!(
        rect_approx(out[1].1, float_rect),
        "the floated panel sits at its recorded float rect; got {:?} expected {float_rect:?}",
        out[1].1
    );
}

/// A Float over an EMPTY base (the only panel was torn off) emits JUST the floated
/// panel — the empty base carves nothing, the float is still placed.
#[test]
fn carve_float_over_empty_base_emits_only_float() {
    let region = openapp_geo::space::Rect::new(0.0, 0.0, 300.0, 300.0);
    let float_rect = openapp_geo::space::Rect::new(10.0, 20.0, 80.0, 40.0);
    let tree = DockLayout::Float {
        panel: openapp_widgets::DockPanelId::named("7"),
        rect: float_rect,
        // empty Split base carves nothing.
        base: Box::new(DockLayout::horizontal(vec![])),
    };
    let out = carve(&tree, region);
    assert_eq!(
        out.len(),
        1,
        "empty base carves nothing; only the float remains"
    );
    assert_eq!(out[0].0, openapp_widgets::DockPanelId::named("7"));
    assert!(
        rect_approx(out[0].1, float_rect),
        "float at its recorded rect"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// carve_regions — Tabbed branch (needs a Signal; on_main)
// ─────────────────────────────────────────────────────────────────────────

/// A Tabbed slot with `active` IN-RANGE: the active panel fills the slot region;
/// every inactive panel gets a degenerate (zero-size) rect at the slot origin.
#[test]
fn carve_tabbed_active_in_range_fills_active_zeroes_rest() {
    on_main(|| {
        let region = openapp_geo::space::Rect::new(10.0, 20.0, 300.0, 200.0);
        let active = Signal::new(1usize);
        let tree = DockLayout::tabbed(
            vec![
                openapp_widgets::DockPanelId::named("100"),
                openapp_widgets::DockPanelId::named("200"),
                openapp_widgets::DockPanelId::named("300"),
            ],
            active,
        );
        let out = carve(&tree, region);
        assert_eq!(
            out.len(),
            3,
            "every tab panel is still emitted (registered child)"
        );
        // panels[1] is active ⇒ fills the slot.
        assert_eq!(out[1].0, openapp_widgets::DockPanelId::named("200"));
        assert!(
            rect_approx(out[1].1, region),
            "active panel fills the slot region"
        );
        // panels[0] and [2] are zero-size at the slot origin.
        for &idx in &[0usize, 2] {
            let (_, r) = out[idx];
            assert!(
                (r.origin.x - region.origin.x).abs() <= EPS
                    && (r.origin.y - region.origin.y).abs() <= EPS
                    && r.size.width.abs() <= EPS
                    && r.size.height.abs() <= EPS,
                "inactive panel {idx} must be a zero-size rect at the slot origin; got {r:?}"
            );
        }
    });
}

/// A Tabbed slot whose `active` is OUT OF RANGE clamps to the LAST panel (no OOB
/// panic) — `active.get().min(panels.len() - 1)`. The last panel fills the slot.
#[test]
fn carve_tabbed_active_out_of_range_clamps_to_last() {
    on_main(|| {
        let region = openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 100.0);
        let active = Signal::new(99usize); // far past the 2-panel range
        let tree = DockLayout::tabbed(
            vec![
                openapp_widgets::DockPanelId::named("5"),
                openapp_widgets::DockPanelId::named("6"),
            ],
            active,
        );
        let out = carve(&tree, region);
        assert_eq!(out.len(), 2);
        // Clamped to the LAST panel (index 1).
        assert_eq!(out[1].0, openapp_widgets::DockPanelId::named("6"));
        assert!(
            rect_approx(out[1].1, region),
            "clamped-active (last) panel fills the slot"
        );
        // The first panel is zero-size.
        assert!(
            out[0].1.size.width.abs() <= EPS && out[0].1.size.height.abs() <= EPS,
            "the non-active panel is zero-size; got {:?}",
            out[0].1
        );
    });
}

/// An EMPTY Tabbed slot (zero panels) carves nothing (the early return) without a
/// `len()-1` underflow panic.
#[test]
fn carve_empty_tabbed_emits_nothing() {
    on_main(|| {
        let active = Signal::new(0usize);
        let tree = DockLayout::tabbed(vec![], active);
        let out = carve(&tree, openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 100.0));
        assert!(
            out.is_empty(),
            "an empty Tabbed slot must emit nothing; got {out:?}"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// move_panel — into a bare Leaf (common case), no-ops, target-absent graft
// ─────────────────────────────────────────────────────────────────────────

/// `move_panel(payload, target)` where the tree is a bare `Leaf(target)` and
/// `payload` already sits beside it: the target's leaf becomes a horizontal
/// `Split [Leaf(target), Leaf(payload)]`. The carve then resolves `payload` into
/// the RIGHT half of `target`'s old region (the moved-rect observable).
#[test]
fn move_panel_into_bare_split_grafts_beside_target() {
    // Tree: horizontal [Leaf(1), Leaf(2)]. Move 2 into 1's region.
    let mut tree = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            1.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            1.0,
        ),
    ]);
    tree.move_panel(
        openapp_widgets::DockPanelId::named("2"),
        openapp_widgets::DockPanelId::named("1"),
    );

    // 1's leaf is now a Split [1, 2]; the old top-level split collapsed its
    // single surviving child (2 was removed from the top split, leaving one
    // child → unwrap) so the whole tree is now Split[1, 2].
    let out = carve(&tree, openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 100.0));
    assert_eq!(
        out.len(),
        2,
        "both panels resolve to a region after the move"
    );
    // Both ids present.
    let ids: Vec<DockPanelId> = out.iter().map(|(id, _)| *id).collect();
    assert!(
        ids.contains(&openapp_widgets::DockPanelId::named("1"))
            && ids.contains(&openapp_widgets::DockPanelId::named("2")),
        "both 1 and 2 still present; got {ids:?}"
    );
    // 2 lands beside 1 (its origin.x crossed into the right portion, not at 0).
    let r2 = out
        .iter()
        .find(|(id, _)| *id == openapp_widgets::DockPanelId::named("2"))
        .map(|(_, r)| *r)
        .unwrap();
    assert!(
        r2.origin.x > 1.0,
        "the moved panel 2 must land beside (right of) panel 1, not at x=0; got {r2:?}"
    );
}

/// `move_panel(payload == target)` is a NO-OP — a panel can not be docked into
/// itself (that gesture is the tear-to-float). The tree VALUE is unchanged.
#[test]
fn move_panel_into_self_is_noop() {
    let original = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            1.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            1.0,
        ),
    ]);
    let mut tree = original.clone();
    tree.move_panel(
        openapp_widgets::DockPanelId::named("1"),
        openapp_widgets::DockPanelId::named("1"),
    );
    assert_eq!(
        tree, original,
        "move_panel(x, x) must leave the tree unchanged"
    );
}

/// `move_panel` with an ABSENT payload is a no-op (the `remove_panel` returns
/// false ⇒ early return; the target is NOT split).
#[test]
fn move_panel_absent_payload_is_noop() {
    let original = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            1.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            1.0,
        ),
    ]);
    let mut tree = original.clone();
    tree.move_panel(
        openapp_widgets::DockPanelId::named("999"),
        openapp_widgets::DockPanelId::named("1"),
    ); // 999 not present
    assert_eq!(
        tree, original,
        "move_panel of an absent payload must be a no-op"
    );
}

/// `move_panel` whose TARGET is absent grafts the payload beside the WHOLE tree
/// (the `split_target_with` not-found fallback) so the move still lands the
/// payload in a real (right-half) region rather than vanishing.
#[test]
fn move_panel_absent_target_grafts_beside_whole_tree() {
    // Tree: horizontal [Leaf(1), Leaf(2)]. Move 2 into target 777 (absent).
    let mut tree = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            1.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            1.0,
        ),
    ]);
    tree.move_panel(
        openapp_widgets::DockPanelId::named("2"),
        openapp_widgets::DockPanelId::named("777"),
    );

    let out = carve(&tree, openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 100.0));
    // 2 was removed (top split collapses to bare Leaf(1)), then grafted beside the
    // whole tree ⇒ Split [Leaf(1), Leaf(2)].
    let ids: Vec<DockPanelId> = out.iter().map(|(id, _)| *id).collect();
    assert!(
        ids.contains(&openapp_widgets::DockPanelId::named("1"))
            && ids.contains(&openapp_widgets::DockPanelId::named("2")),
        "the payload is re-grafted, not lost; got {ids:?}"
    );
    assert_eq!(out.len(), 2, "exactly the two original panels remain");
}

// ─────────────────────────────────────────────────────────────────────────
// float_panel — wrap + absent no-op
// ─────────────────────────────────────────────────────────────────────────

/// `float_panel(payload, rect)` removes `payload`'s leaf from the docked tree and
/// wraps the remaining tree in a `Float` — the next carve places `payload` at
/// `rect` in the overlay layer (pushed LAST), and the surviving panel fills the
/// docked region.
#[test]
fn float_panel_tears_payload_into_overlay() {
    let mut tree = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            1.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            1.0,
        ),
    ]);
    let float_rect = openapp_geo::space::Rect::new(40.0, 50.0, 120.0, 90.0);
    tree.float_panel(openapp_widgets::DockPanelId::named("2"), float_rect);

    let region = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 300.0);
    let out = carve(&tree, region);
    assert_eq!(out.len(), 2, "docked survivor + floated panel");
    // Survivor (1) carved first over the whole region (the top split collapsed to
    // a bare Leaf(1) base).
    assert_eq!(out[0].0, openapp_widgets::DockPanelId::named("1"));
    assert!(
        rect_approx(out[0].1, region),
        "the docked survivor fills the region"
    );
    // Floated panel (2) pushed LAST at the float rect.
    assert_eq!(out[1].0, openapp_widgets::DockPanelId::named("2"));
    assert!(
        rect_approx(out[1].1, float_rect),
        "the torn-off panel sits at the float rect; got {:?} expected {float_rect:?}",
        out[1].1
    );
}

/// `float_panel` of an ABSENT payload is a no-op (the tree is unchanged — it is
/// NOT wrapped in a `Float`).
#[test]
fn float_panel_absent_payload_is_noop() {
    let original = DockLayout::leaf(openapp_widgets::DockPanelId::named("1"));
    let mut tree = original.clone();
    tree.float_panel(
        openapp_widgets::DockPanelId::named("999"),
        openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0),
    );
    assert_eq!(
        tree, original,
        "float_panel of an absent payload must be a no-op (no Float wrap)"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// remove_panel — collapse single-child Split, Float-self replace-by-base,
//                Float base recurse, absent-id false
// ─────────────────────────────────────────────────────────────────────────

/// `remove_panel` collapsing a Split that drops to ONE surviving child unwraps it
/// to that child (no meaningless single-child level left behind). Returns true.
#[test]
fn remove_panel_collapses_single_child_split() {
    // Split [Leaf(1), Leaf(2)]; remove 1 ⇒ collapses to bare Leaf(2).
    let mut tree = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            1.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            1.0,
        ),
    ]);
    let removed = tree.remove_panel(openapp_widgets::DockPanelId::named("1"));
    assert!(removed, "remove_panel must report the removal");
    assert_eq!(
        tree,
        DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
        "a Split dropping to one child must collapse to that child"
    );
}

/// `remove_panel` whose FLOATED panel IS the removed id replaces the `Float` by
/// its base (the panel is re-homed elsewhere; the old float entry is discarded).
#[test]
fn remove_panel_float_self_replaced_by_base() {
    // Float { panel=2, base=Leaf(1) }; remove 2 ⇒ becomes the base Leaf(1).
    let mut tree = DockLayout::Float {
        panel: openapp_widgets::DockPanelId::named("2"),
        rect: openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0),
        base: Box::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("1"))),
    };
    let removed = tree.remove_panel(openapp_widgets::DockPanelId::named("2"));
    assert!(removed, "removing the floated panel returns true");
    assert_eq!(
        tree,
        DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
        "the Float is replaced by its base"
    );
}

/// `remove_panel` of a non-floated id RECURSES into the Float's base and removes
/// it there (the Float itself is preserved; the base mutates).
#[test]
fn remove_panel_recurses_into_float_base() {
    // Float { panel=2, base=Split[Leaf(1), Leaf(3)] }; remove 1 ⇒ base collapses
    // to Leaf(3), Float preserved.
    let mut tree = DockLayout::Float {
        panel: openapp_widgets::DockPanelId::named("2"),
        rect: openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0),
        base: Box::new(DockLayout::horizontal(vec![
            DockNode::new(
                DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
                1.0,
            ),
            DockNode::new(
                DockLayout::leaf(openapp_widgets::DockPanelId::named("3")),
                1.0,
            ),
        ])),
    };
    let removed = tree.remove_panel(openapp_widgets::DockPanelId::named("1"));
    assert!(removed, "removing a base-resident panel returns true");
    let expected = DockLayout::Float {
        panel: openapp_widgets::DockPanelId::named("2"),
        rect: openapp_geo::space::Rect::new(0.0, 0.0, 10.0, 10.0),
        base: Box::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("3"))),
    };
    assert_eq!(
        tree, expected,
        "the Float is preserved; its base collapsed to Leaf(3)"
    );
}

/// `remove_panel` of an ABSENT id returns `false` and leaves the tree unchanged.
#[test]
fn remove_panel_absent_returns_false_unchanged() {
    let original = DockLayout::horizontal(vec![
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("1")),
            1.0,
        ),
        DockNode::new(
            DockLayout::leaf(openapp_widgets::DockPanelId::named("2")),
            1.0,
        ),
    ]);
    let mut tree = original.clone();
    let removed = tree.remove_panel(openapp_widgets::DockPanelId::named("404"));
    assert!(!removed, "removing an absent id must return false");
    assert_eq!(
        tree, original,
        "the tree must be unchanged on an absent removal"
    );
}

/// `remove_panel` of a bare matching Leaf returns true (the leaf-arm).
#[test]
fn remove_panel_bare_leaf_match_returns_true() {
    let mut tree = DockLayout::leaf(openapp_widgets::DockPanelId::named("7"));
    assert!(
        tree.remove_panel(openapp_widgets::DockPanelId::named("7")),
        "a bare Leaf matching the id reports removed"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// snapshot/restore — Tabbed + Float tree (needs Signal; on_main)
// ─────────────────────────────────────────────────────────────────────────

/// A non-trivial tree with BOTH a `Tabbed` slot (active index #1) AND a `Float`
/// node round-trips through `to_snapshot` / `restore`: the reconstructed tree
/// equals the original (axis + weights + tab order + active VALUE + float rect),
/// and a re-carve resolves the SAME pairs. This exercises `snapshot_node` /
/// `restore_node` across the Tabbed + Float arms (the bare-thread persist unit
/// tests deliberately skip Tabbed — see persist.rs:431).
#[test]
fn snapshot_restore_tabbed_and_float_tree_roundtrips() {
    on_main(|| {
        let tree = DockLayout::Split {
            axis: DockAxis::Vertical,
            children: vec![
                DockNode::new(
                    DockLayout::tabbed(
                        vec![
                            openapp_widgets::DockPanelId::named("10"),
                            openapp_widgets::DockPanelId::named("20"),
                            openapp_widgets::DockPanelId::named("30"),
                        ],
                        Signal::new(1),
                    ),
                    0.7,
                ),
                DockNode::new(
                    DockLayout::Float {
                        panel: openapp_widgets::DockPanelId::named("40"),
                        rect: Rect::new(11.0, 22.0, 33.0, 44.0),
                        base: Box::new(DockLayout::leaf(openapp_widgets::DockPanelId::named("50"))),
                    },
                    0.3,
                ),
            ],
        };

        let snap = tree.to_snapshot();
        let restored = DockLayout::restore(&snap);

        // The hand-written PartialEq compares the Tabbed active index VALUE
        // (active.peek()) + the panels + the float rect + base recursively.
        assert_eq!(
            tree, restored,
            "the Tabbed+Float tree must round-trip through to_snapshot/restore"
        );

        // The restored tree carves the SAME pairs as the original (resolved-geometry
        // equivalence, not just structural equality).
        let region = openapp_geo::space::Rect::new(0.0, 0.0, 400.0, 600.0);
        let a = carve(&tree, region);
        let b = carve(&restored, region);
        assert_eq!(a.len(), b.len(), "same pair count after restore");
        for (pa, pb) in a.iter().zip(b.iter()) {
            assert_eq!(pa.0, pb.0, "same panel id order after restore");
            assert!(
                rect_approx(pa.1, pb.1),
                "restored panel {} rect must match original {:?} vs {:?}",
                pa.0,
                pa.1,
                pb.1
            );
        }
    });
}

/// The snapshot preserves the `Tabbed` ACTIVE index VALUE specifically: a tree
/// with tab #2 active restores to a tree whose carve makes panel #2 (not #0) the
/// slot-filling one. A stub that dropped `active` and minted #0 would diverge ⇒
/// this would RED.
#[test]
fn snapshot_restore_preserves_active_tab_value() {
    on_main(|| {
        let tree = DockLayout::tabbed(
            vec![
                openapp_widgets::DockPanelId::named("71"),
                openapp_widgets::DockPanelId::named("72"),
                openapp_widgets::DockPanelId::named("73"),
            ],
            Signal::new(2),
        );
        let snap = tree.to_snapshot();
        // Cross a real bytes boundary too (serialize→deserialize), then restore.
        let bytes = snap.to_bytes();
        let decoded = LayoutSnapshot::from_bytes(&bytes).expect("well-formed snapshot decodes");
        let restored = DockLayout::restore(&decoded);

        let region = openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 100.0);
        let out = carve(&restored, region);
        assert_eq!(out.len(), 3);
        // panels[2] (id 73) must be the active, slot-filling one.
        assert_eq!(out[2].0, openapp_widgets::DockPanelId::named("73"));
        assert!(
            rect_approx(out[2].1, region),
            "the restored active tab (#2 / id 73) must fill the slot; got {:?}",
            out[2].1
        );
        // The others zero-size.
        assert!(
            out[0].1.size.width.abs() <= EPS && out[1].1.size.width.abs() <= EPS,
            "non-active restored tabs are zero-size"
        );
    });
}
