//! Phase 6.4 (p64-01) — BEHAVIORAL acceptance witness for the `DockArea` core's
//! N-region docking solve, driven through the CONNECTED PRODUCTION solve.
//!
//! # The gap this witness drives (the band-aid-immune OBSERVABLE)
//!
//! The source-presence guard `dock_layout_tree_regions.rs` pins the MECHANISM
//! (the `DockArea`/`DockPanel`/`DockLayout` types + the `Signal<DockLayout>`
//! field + `structural_placement` reading `self.layout.get()`). THIS witness
//! pins the genuine downstream acceptance the guard stands in for: the REAL
//! resolved per-panel arena `Rect`s.
//!
//! A `DockArea` whose `DockLayout` is a HORIZONTAL split of two leaves
//! (`Leaf(L) | Leaf(R)`) is mounted as a `Runtime` root via
//! `arena_mut().insert_dyn` + `set_root` + `runtime.layout(viewport)` (the
//! `tests/splitter_layout.rs:74-94` idiom). Each `DockPanel`'s resolved `Rect`
//! is read from `runtime.bounds_for_test_support()` in `children()` order and
//! the assertions pin:
//!
//!   (A) exactly N panel rects (TWO for a two-leaf split) — N-region;
//!   (B) the regions TRACK the dock tree — the LEFT-region panel at `x≈0`
//!       spanning the left half (`width≈VIEWPORT.w/2`), the RIGHT panel at
//!       `x≈VIEWPORT.w/2`, NON-OVERLAPPING (`left.x + left.width ≈ right.x`);
//!   (C) cross-axis FULL-FILL — both rects span the full height
//!       (`height≈VIEWPORT.h`).
//!
//! A vertical-split arm pins the same on the y axis (TOP / BOTTOM), so a maker
//! who hard-codes a horizontal carve (ignoring `DockAxis`) FAILS.
//!
//! This is NOT a return value / trace / `NextWake` proxy — it is the
//! connected-solve arena geometry (the regions are placed by the `DockArea`'s
//! `structural_placement` hook reading `self.layout.get()`, then re-stamped
//! `Absolute` by the post-solve structural-placement pass and re-solved).
//!
//! # Why SELF-MANAGING (the P0 trap)
//!
//! `DockArea` reads its `Signal<DockLayout>` IN-PLACE in its own
//! `structural_placement` (the `Splitter`/`DisclosureGroup` idiom), NEVER a
//! `dynamic()`/`show` reactive subtree-swap node (DEAD on the real prod mount;
//! MEMORY react-gap P0). This witness drives the REAL `Runtime` mount + reads the
//! connected arena, so it cannot false-green a prod-dead path.
//!
//! # AP#18 revert-replay (falsifiable)
//!
//! Reverting the `structural_placement` dock-tree walk — e.g. giving both panels
//! the SAME full-box rect, or dropping the `self.layout.get()` carve — makes the
//! two panels no longer occupy distinct non-overlapping halves, so the
//! region-position / N-count assertions re-RED. Separately, reverting the
//! `children()` registration makes `bounds_for_test_support` yield no panel rects
//! → the N-count assertion re-REDs. GREEN ⇔ the regions are N, half-split,
//! non-overlapping, full-fill — i.e. the recursive carve over `self.layout.get()`
//! ran. DO NOT delete or `#[ignore]` this witness; do not weaken the assertions.
//! Registry: docs/build/phase6.4-ProAppStructural/INDEX.md (card p64-01).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::Signal;
use openapp_widgets::{dock_area, dock_panel, DockArea, DockAxis, DockLayout, DockNode};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Layout-rect tolerance. Taffy rounds to whole pixels by default; each split
/// boundary can drift up to ~1.0 px, so a 2.5 px window covers the placement
/// assertions while staying tight enough to catch a genuinely wrong (e.g.
/// all-full-box / non-split) distribution.
const EPS: f32 = 2.5;

/// Two stable panel ids — the `DockLayout::Leaf` keys.
const PANEL_L: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
const PANEL_R: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");

/// Resolve a `DockArea`'s per-panel region rects through the CONNECTED PRODUCTION
/// solve. Mirrors `tests/splitter_layout.rs::lay_out_splitter`: mounts the
/// `DockArea` as a `Runtime` root, runs the connected solve at `viewport`, and
/// reads each declared child's resolved rect from `bounds_for_test_support` in
/// `Widget::children` (declaration) order.
fn lay_out_dock(dock: impl FnOnce() -> DockArea, viewport: Size) -> (Size, Vec<Rect>) {
    use openapp_platform::WindowId;
    let mut runtime = openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
    let dock = runtime.scope_run(dock);
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
    runtime.set_root(root_id);
    runtime.layout(viewport);

    let bounds = runtime.bounds_for_test_support();
    let size = bounds.get(root_id).map(|r| r.size).unwrap_or_default();
    let mut child_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("DockArea root present")
        .children(&mut child_ids);
    let rects = child_ids
        .iter()
        .map(|id| bounds.get(*id).unwrap_or_default())
        .collect();
    (size, rects)
}

/// (A)+(B)+(C) — a HORIZONTAL two-leaf `DockArea` lays out exactly TWO regions
/// that are non-overlapping along x, full-fill the cross axis (y), and split the
/// parent width into halves (LEFT at x≈0, RIGHT at x≈w/2).
#[test]
fn horizontal_two_leaf_regions_split_left_right() {
    let viewport = Size {
        width: 400.0,
        height: 300.0,
    };

    let rects = on_main(move || {
        // A horizontal split of two equal-weight leaves: Leaf(L) | Leaf(R).
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(PANEL_L), 1.0),
            DockNode::new(DockLayout::leaf(PANEL_R), 1.0),
        ]);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let dock = move || {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(PANEL_L, test_box(50.0, 50.0)))
                .panel(dock_panel(PANEL_R, test_box(50.0, 50.0)))
        };
        let (_size, rects) = lay_out_dock(dock, viewport);
        rects
    });

    // (A) exactly TWO region rects (declaration order: L, then R).
    assert_eq!(
        rects.len(),
        2,
        "p64-01 dock: a two-leaf horizontal split must resolve exactly TWO \
         DockPanel region rects; got {} — {rects:?}",
        rects.len()
    );
    let left = rects[0];
    let right = rects[1];

    // (B) regions TRACK the tree: LEFT at x≈0 spanning the left half; RIGHT at
    // x≈w/2; non-overlapping.
    let half = viewport.width / 2.0;
    assert!(
        (left.origin.x - 0.0).abs() <= EPS,
        "p64-01 dock: LEFT region must start at x≈0; got x={} — {rects:?}",
        left.origin.x
    );
    assert!(
        (left.size.width - half).abs() <= EPS,
        "p64-01 dock: LEFT region must span the left half (width≈{half}); got \
         width={} — a maker who placed both panels at the full box (no carve) \
         FAILS here. {rects:?}",
        left.size.width
    );
    assert!(
        (right.origin.x - half).abs() <= EPS,
        "p64-01 dock: RIGHT region must start at x≈{half}; got x={} — {rects:?}",
        right.origin.x
    );
    assert!(
        ((left.origin.x + left.size.width) - right.origin.x).abs() <= EPS,
        "p64-01 dock: the two regions must be NON-OVERLAPPING along x \
         (left.x+left.width ≈ right.x); left ends at {}, right starts at {} — \
         {rects:?}",
        left.origin.x + left.size.width,
        right.origin.x
    );

    // (C) cross-axis FULL-FILL: both regions span the full height.
    assert!(
        (left.size.height - viewport.height).abs() <= EPS,
        "p64-01 dock: LEFT region must full-fill the cross axis \
         (height≈{}); got {} — {rects:?}",
        viewport.height,
        left.size.height
    );
    assert!(
        (right.size.height - viewport.height).abs() <= EPS,
        "p64-01 dock: RIGHT region must full-fill the cross axis \
         (height≈{}); got {} — {rects:?}",
        viewport.height,
        right.size.height
    );
}

/// The AXIS anti-cheat — a VERTICAL two-leaf split carves the SAME tree on the y
/// axis (TOP / BOTTOM), so a maker who hard-codes the horizontal carve (ignoring
/// `DockAxis`) FAILS. TOP at y≈0 spanning the top half; BOTTOM at y≈h/2; both
/// full-fill the width.
#[test]
fn vertical_two_leaf_regions_split_top_bottom() {
    let viewport = Size {
        width: 400.0,
        height: 300.0,
    };

    let rects = on_main(move || {
        let tree = DockLayout::Split {
            axis: DockAxis::Vertical,
            children: vec![
                DockNode::new(DockLayout::leaf(PANEL_L), 1.0),
                DockNode::new(DockLayout::leaf(PANEL_R), 1.0),
            ],
        };
        let dock = move || {
            dock_area(tree.clone())
                // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
                .layout(Signal::new_shared_payload(tree))
                .panel(dock_panel(PANEL_L, test_box(50.0, 50.0)))
                .panel(dock_panel(PANEL_R, test_box(50.0, 50.0)))
        };
        let (_size, rects) = lay_out_dock(dock, viewport);
        rects
    });

    assert_eq!(rects.len(), 2, "p64-01 dock: vertical split → 2 regions");
    let top = rects[0];
    let bottom = rects[1];
    let half = viewport.height / 2.0;

    assert!(
        (top.origin.y - 0.0).abs() <= EPS && (top.size.height - half).abs() <= EPS,
        "p64-01 dock: TOP region must start at y≈0 and span the top half \
         (height≈{half}); got y={}, height={} — a horizontal-only carve FAILS \
         here. {rects:?}",
        top.origin.y,
        top.size.height
    );
    assert!(
        (bottom.origin.y - half).abs() <= EPS,
        "p64-01 dock: BOTTOM region must start at y≈{half}; got y={} — {rects:?}",
        bottom.origin.y
    );
    assert!(
        ((top.origin.y + top.size.height) - bottom.origin.y).abs() <= EPS,
        "p64-01 dock: TOP/BOTTOM must be non-overlapping along y; {rects:?}"
    );
    // Cross-axis (width) full-fill on the vertical split.
    assert!(
        (top.size.width - viewport.width).abs() <= EPS
            && (bottom.size.width - viewport.width).abs() <= EPS,
        "p64-01 dock: both regions must full-fill the cross axis (width≈{}); \
         {rects:?}",
        viewport.width
    );
}
