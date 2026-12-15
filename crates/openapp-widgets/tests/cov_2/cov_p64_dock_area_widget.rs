//! Phase 6.4 AIRTIGHT — Wave-3 COVERAGE for the `DockArea`/`DockPanel` WIDGET
//! surface in `crates/openapp-widgets/src/dock/mod.rs` (NOT the `layout_tree`
//! carve, which the airtight/regions witnesses already drive). Pushes the WIDGET
//! half — the `Widget`/`Renderable` impls on `DockArea` +
//! `DockPanel` — from ~67% toward ~90% line.
//!
//! Every test here is band-aid-immune: it mounts a REAL `Runtime`, reads the
//! COMMITTED `WidgetBounds` (`bounds_for_test_support`), drives the PRODUCTION
//! `paint_subtree` (`Runtime::paint` into a `MockPainter`) / the PRODUCTION
//! `hit_test` over committed bounds + `children()` order, reads the published
//! `AccessKit` surface (`publish_full_ax_tree`), or reads `Widget::children`
//! enumeration directly. NO source-string assertions; each test would FAIL if
//! the targeted branch misbehaved.
//!
//! Uncovered regions newly exercised (all in `dock/mod.rs`):
//!
//!   * `DockArea::structural_placement` mapping for a THREE-way split → THREE
//!     committed `WidgetBounds` (the 3+ regions arm, beyond the 2-leaf witness).
//!   * `DockArea::children()` carve-ordered enumeration — a `Float`'s floated
//!     panel emitted LAST (carve order, not registration order), AND the
//!     defensive "append a REGISTERED panel whose `Leaf` is absent from the
//!     tree" fallback branch (mod.rs:279-283).
//!   * `paint_subtree` reaching the panel LEAVES — a `Container` content widget
//!     in each panel records its background fill at the panel's committed region
//!     rect through the production paint walk.
//!   * `DockArea` hit-test resolving the RIGHT panel for a multi-panel split
//!     (left point → left panel; right point → right panel) AND the float-on-top
//!     overlap (float content wins over the docked base it overlays).
//!   * Panel registration + `DockPanelId` stability — `panel_node_id_for_test_support`
//!     resolves a stable id for every registered panel and `None` for an
//!     unregistered id (`widget_id_for` miss).
//!   * `DockArea::accessibility()` + `DockPanel::accessibility()` opt-in → the
//!     published `AccessKit` tree carries the role/name (the `accessibility()`
//!     `?`-Some arms; default = NO node).
//!   * A degenerate `0×0` viewport — every committed panel rect is finite +
//!     non-negative (no panic, no NaN).
//!   * An EMPTY `DockLayout` (zero-child split, no panels) — `DockArea` lays out
//!     filling the box, commits its own root rect, and emits NO panel children
//!     (the `child_ids.is_empty()` early-returns in `taffy_style_contribution`
//!     / `structural_placement`).
//!
//! These are pure-coverage band-aid-immune tests (no AP#18 fix is gated on
//! them); they assert REAL observables so a broken impl reds them.
//! Registry: docs/build/phase6.4-ProAppStructural/INDEX.md (DOCK cluster).

#![forbid(unsafe_code)]

use openapp_widgets::Accessible as _;
use openapp_widgets::Styled;
use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::Runtime;
use openapp_widgets::{
    container, dock_area, dock_panel, Container, DockArea, DockLayout, DockNode,
};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Read a `DockPanel`'s resolved arena rect via the p64-03 __test-support accessor
/// (the band-aid-immune observable — the COMMITTED bounds the runtime published).
fn panel_rect(runtime: &Runtime, dock_id: WidgetId, panel: openapp_widgets::DockPanelId) -> Rect {
    let node = DockArea::panel_node_id_for_test_support(runtime, dock_id, panel)
        .expect("DockArea must record a WidgetId for each placed DockPanel");
    runtime
        .bounds_for_test_support()
        .get(node)
        .expect("placed DockPanel must have a resolved arena rect")
}

/// Every component of `r` is finite and the size is non-negative.
fn finite_nonneg(r: Rect) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
        && r.size.width >= 0.0
        && r.size.height >= 0.0
}

/// A leaf content widget that paints a solid background fill so the production
/// `paint_subtree` walk records a `FillRect`/`FillRrect` at the panel's committed
/// region — the observable that proves paint reached the panel leaf.
fn painted_box(color: Color) -> Container {
    container().background(Paint::Solid(color))
}

/// Does the recorded call stream carry a solid fill whose rect's CENTER lands
/// inside `region` (the panel got painted at its committed placement)?
fn solid_fill_centered_in(painter: &MockPainter, region: Rect) -> bool {
    painter.calls.iter().any(|c| {
        let (rect, is_solid) = match c {
            PaintCall::FillRect {
                rect,
                paint: Paint::Solid(_),
            } => (*rect, true),
            PaintCall::FillRrect {
                rect,
                paint: Paint::Solid(_),
                ..
            } => (*rect, true),
            _ => return false,
        };
        if !is_solid || rect.size.width <= 0.5 || rect.size.height <= 0.5 {
            return false;
        }
        let cx = rect.origin.x + rect.size.width * 0.5;
        let cy = rect.origin.y + rect.size.height * 0.5;
        cx >= region.origin.x
            && cx <= region.origin.x + region.size.width
            && cy >= region.origin.y
            && cy <= region.origin.y + region.size.height
    })
}

// ── structural_placement: THREE-way split → THREE committed regions ───────────

/// A THREE-leaf horizontal split commits exactly THREE non-overlapping panel
/// rects spanning the viewport thirds — the N>2 region arm of
/// `DockArea::structural_placement` (the 2-leaf witness only covers N=2). A
/// broken mapping (all-full-box, or dropping a leaf) reds the third-region /
/// non-overlap assertions.
#[test]
fn three_way_split_commits_three_distinct_regions() {
    const A: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("11");
    const B: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("12");
    const C: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("13");

    let (ra, rb, rc) = on_main(|| {
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(A), 1.0),
            DockNode::new(DockLayout::leaf(B), 1.0),
            DockNode::new(DockLayout::leaf(C), 1.0),
        ]);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6431_0003).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(A, painted_box(Color::rgb(0x10, 0x20, 0x30))))
                .panel(dock_panel(B, painted_box(Color::rgb(0x40, 0x50, 0x60))))
                .panel(dock_panel(C, painted_box(Color::rgb(0x70, 0x80, 0x90))))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        (
            panel_rect(&runtime, dock_id, A),
            panel_rect(&runtime, dock_id, B),
            panel_rect(&runtime, dock_id, C),
        )
    });

    let third = VIEWPORT.width / 3.0;
    // Each region a finite third, in left→right order, non-overlapping.
    for r in [ra, rb, rc] {
        assert!(
            finite_nonneg(r),
            "every committed region must be finite: {r:?}"
        );
        assert!(
            (r.size.width - third).abs() < 4.0,
            "each of THREE equal regions must span a viewport third (≈{third}); got {r:?}"
        );
        assert!(
            (r.size.height - VIEWPORT.height).abs() < 2.0,
            "cross-axis full-fill: each region spans the full height; got {r:?}"
        );
    }
    assert!(
        ra.origin.x < rb.origin.x && rb.origin.x < rc.origin.x,
        "regions ordered left→right: A.x={} B.x={} C.x={}",
        ra.origin.x,
        rb.origin.x,
        rc.origin.x
    );
    assert!(
        ((ra.origin.x + ra.size.width) - rb.origin.x).abs() < 4.0
            && ((rb.origin.x + rb.size.width) - rc.origin.x).abs() < 4.0,
        "the THREE regions tile non-overlapping along x: {ra:?} {rb:?} {rc:?}"
    );
}

// ── children(): float emitted LAST + paint reaches leaves at committed regions ─

/// `DockArea::children()` emits panels in CARVE order — a `Float`'s floated
/// panel is yielded LAST (after the docked base it overlays), regardless of
/// registration order — AND the production `paint_subtree` walk paints each
/// panel's content at the panel's committed region rect. One test drives both
/// the `children()` ordering arm and the paint-reaches-leaves property.
#[test]
fn float_emitted_last_and_paint_reaches_each_panel_region() {
    // CRUX of the carve-order discrimination — register the FLOATER FIRST and
    // the docked base SECOND, so REGISTRATION order is [FLOATER, DOCKED] while
    // CARVE order is [DOCKED, FLOATER] (float-last). A `children()` body that
    // emitted raw registration order would put the floater FIRST and RED the
    // `docked_pos < floater_pos` assertion below; only the carve-ordered
    // (float-last) accessor greens it.
    const FLOATER: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("22"); // registered FIRST, floated overlay
    const DOCKED: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("21"); // registered SECOND, docked base

    let (children_order, floater_node, docked_node, painter, float_region, docked_region) =
        on_main(|| {
            // Float { panel=FLOATER, rect=overlay, base=Leaf(DOCKED) }.
            let float_rect = openapp_geo::space::Rect::new(120.0, 90.0, 300.0, 200.0);
            let tree = DockLayout::Float {
                panel: FLOATER,
                rect: float_rect,
                base: Box::new(DockLayout::leaf(DOCKED)),
            };
            // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
            let sig = Signal::new_shared_payload(tree.clone());
            // FLOATER registered FIRST; DOCKED SECOND (registration ≠ carve order).
            let window = WindowId::from_raw(NonZeroU64::new(0x6431_F100).unwrap());
            let mut runtime = Runtime::new(window);
            let dock = runtime.scope_run(|| {
                dock_area(tree)
                    .layout(sig)
                    .panel(dock_panel(
                        FLOATER,
                        painted_box(Color::rgb(0xEE, 0xEE, 0xEE)),
                    ))
                    .panel(dock_panel(
                        DOCKED,
                        painted_box(Color::rgb(0x22, 0x22, 0x22)),
                    ))
            });

            let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
            runtime.set_root(dock_id);
            runtime.layout(VIEWPORT);

            // children() enumeration order (the carve-ordered, float-last accessor).
            let mut kids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(dock_id)
                .expect("DockArea root present")
                .children(&mut kids);

            let floater_node =
                DockArea::panel_node_id_for_test_support(&runtime, dock_id, FLOATER).unwrap();
            let docked_node =
                DockArea::panel_node_id_for_test_support(&runtime, dock_id, DOCKED).unwrap();

            let float_region = panel_rect(&runtime, dock_id, FLOATER);
            let docked_region = panel_rect(&runtime, dock_id, DOCKED);

            // Production paint pass into a recording painter.
            let mut painter = MockPainter::new();
            runtime.paint(&mut painter as &mut dyn Painter);

            (
                kids,
                floater_node,
                docked_node,
                painter,
                float_region,
                docked_region,
            )
        });

    // children() carve order: the docked panel is emitted BEFORE the floated
    // overlay panel (float-last), even though both content-IDs may interleave —
    // assert the DOCKED panel's id precedes the FLOATER panel's id.
    let docked_pos = children_order.iter().position(|&id| id == docked_node);
    let floater_pos = children_order.iter().position(|&id| id == floater_node);
    assert!(
        docked_pos.is_some() && floater_pos.is_some(),
        "both panels must appear in children(): order={children_order:?}"
    );
    assert!(
        docked_pos < floater_pos,
        "DockArea::children() must emit the docked base BEFORE the floated \
         overlay (carve order, float-last) so the float wins paint/hit-test on \
         top — got docked at {docked_pos:?}, floater at {floater_pos:?}"
    );

    // paint_subtree reached BOTH panel leaves: each panel's content fill landed
    // at the panel's committed region.
    assert!(
        solid_fill_centered_in(&painter, docked_region),
        "paint_subtree must paint the DOCKED panel's content at its committed \
         region {docked_region:?}; recorded calls = {:?}",
        painter.calls
    );
    assert!(
        solid_fill_centered_in(&painter, float_region),
        "paint_subtree must paint the FLOATER panel's content at its committed \
         float region {float_region:?}; recorded calls = {:?}",
        painter.calls
    );
}

// ── hit_test: resolves the correct panel per region + float-on-top overlap ─────

/// `DockArea` hit-test (the production `hit_test` over committed bounds +
/// `children()` order) resolves the LEFT panel for a left point and the RIGHT
/// panel for a right point in a two-leaf split; AND for a `Float`, a point in
/// the float overlay resolves to the FLOATER (z-promoted), while a point in the
/// docked base OUTSIDE the float resolves to the docked panel.
#[test]
fn hit_test_resolves_correct_panel_per_region_and_float_on_top() {
    const LEFT: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("31");
    const RIGHT: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("32");
    const F_DOCKED: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("41");
    const F_FLOAT: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("42");

    let (left_hits_left, right_hits_right, float_pt_hits_float, base_pt_hits_docked) =
        on_main(|| {
            // ── Two-leaf split: left vs right resolution.
            let split_tree = DockLayout::horizontal(vec![
                DockNode::new(DockLayout::leaf(LEFT), 1.0),
                DockNode::new(DockLayout::leaf(RIGHT), 1.0),
            ]);
            // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
            let split_sig = Signal::new_shared_payload(split_tree.clone());
            let mut rt1 = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x6431_5917).unwrap()));
            let split_dock = rt1.scope_run(|| {
                dock_area(split_tree)
                    .layout(split_sig)
                    .panel(dock_panel(LEFT, painted_box(Color::rgb(0x11, 0x11, 0x11))))
                    .panel(dock_panel(RIGHT, painted_box(Color::rgb(0x99, 0x99, 0x99))))
            });

            let (sd_id, _h) = rt1.insert_dyn_scoped(Box::new(split_dock));
            rt1.set_root(sd_id);
            rt1.layout(VIEWPORT);

            let left_node = DockArea::panel_node_id_for_test_support(&rt1, sd_id, LEFT).unwrap();
            let right_node = DockArea::panel_node_id_for_test_support(&rt1, sd_id, RIGHT).unwrap();
            let left_pt =
                openapp_geo::space::Point::new(VIEWPORT.width * 0.25, VIEWPORT.height * 0.5);
            let right_pt =
                openapp_geo::space::Point::new(VIEWPORT.width * 0.75, VIEWPORT.height * 0.5);
            let left_path = openapp_widget::test_support::hit_test(
                &rt1.arena(),
                rt1.bounds_for_test_support(),
                sd_id,
                left_pt,
            );
            let right_path = openapp_widget::test_support::hit_test(
                &rt1.arena(),
                rt1.bounds_for_test_support(),
                sd_id,
                right_pt,
            );
            let left_hits_left = left_path.contains(&left_node) && !left_path.contains(&right_node);
            let right_hits_right =
                right_path.contains(&right_node) && !right_path.contains(&left_node);

            // ── Float overlay: float-on-top vs base-only resolution.
            let float_rect = openapp_geo::space::Rect::new(250.0, 180.0, 200.0, 160.0);
            let float_tree = DockLayout::Float {
                panel: F_FLOAT,
                rect: float_rect,
                base: Box::new(DockLayout::leaf(F_DOCKED)),
            };
            // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
            let float_sig = Signal::new_shared_payload(float_tree.clone());
            // Register the FLOATER FIRST and the docked base SECOND so that under
            // raw registration order the docked base (later) would win the
            // reverse-iteration hit-test — only the carve-ordered (float-last)
            // children() lets the float win the overlap. This makes the
            // `float_pt_hits_float` assertion discriminate the z-promotion branch.
            let mut rt2 = Runtime::new(WindowId::from_raw(NonZeroU64::new(0x6431_F102).unwrap()));
            let float_dock = rt2.scope_run(|| {
                dock_area(float_tree)
                    .layout(float_sig)
                    .panel(dock_panel(
                        F_FLOAT,
                        painted_box(Color::rgb(0xCC, 0xCC, 0xCC)),
                    ))
                    .panel(dock_panel(
                        F_DOCKED,
                        painted_box(Color::rgb(0x33, 0x33, 0x33)),
                    ))
            });

            let (fd_id, _h) = rt2.insert_dyn_scoped(Box::new(float_dock));
            rt2.set_root(fd_id);
            rt2.layout(VIEWPORT);

            let float_node =
                DockArea::panel_node_id_for_test_support(&rt2, fd_id, F_FLOAT).unwrap();
            let docked_node =
                DockArea::panel_node_id_for_test_support(&rt2, fd_id, F_DOCKED).unwrap();
            let f_region = panel_rect(&rt2, fd_id, F_FLOAT);
            // Point inside the float overlay.
            let inside_float = openapp_geo::space::Point::new(
                f_region.origin.x + f_region.size.width * 0.5,
                f_region.origin.y + f_region.size.height * 0.5,
            );
            // Point in the docked base but OUTSIDE the float overlay (top-left corner
            // of the viewport — well clear of the float rect at (250,180)).
            let outside_float = openapp_geo::space::Point::new(20.0, 20.0);
            let float_path = openapp_widget::test_support::hit_test(
                &rt2.arena(),
                rt2.bounds_for_test_support(),
                fd_id,
                inside_float,
            );
            let base_path = openapp_widget::test_support::hit_test(
                &rt2.arena(),
                rt2.bounds_for_test_support(),
                fd_id,
                outside_float,
            );
            let float_pt_hits_float =
                float_path.contains(&float_node) && !float_path.contains(&docked_node);
            let base_pt_hits_docked =
                base_path.contains(&docked_node) && !base_path.contains(&float_node);

            (
                left_hits_left,
                right_hits_right,
                float_pt_hits_float,
                base_pt_hits_docked,
            )
        });

    assert!(
        left_hits_left,
        "hit-test in the LEFT half must resolve to the LEFT panel, not the right"
    );
    assert!(
        right_hits_right,
        "hit-test in the RIGHT half must resolve to the RIGHT panel, not the left"
    );
    assert!(
        float_pt_hits_float,
        "hit-test inside the float overlay must resolve to the FLOATER (z-promoted \
         on top), not the docked base underneath"
    );
    assert!(
        base_pt_hits_docked,
        "hit-test in the docked base OUTSIDE the float overlay must resolve to the \
         docked panel (the float does not capture the whole base region)"
    );
}

// ── Panel registration + DockPanelId stability ────────────────────────────────

/// Every registered `DockPanelId` resolves to a stable arena `WidgetId` via
/// `panel_node_id_for_test_support`, the ids are DISTINCT per panel, and an
/// UNREGISTERED id resolves to `None` (the `widget_id_for` miss arm). Drives the
/// `panel_ids ↔ child_ids` map directly.
#[test]
fn panel_ids_resolve_stably_and_unknown_id_is_none() {
    const P1: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("51");
    const P2: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("52");
    const ABSENT: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("999");

    let (id1a, id1b, id2, absent_is_none) = on_main(|| {
        let tree = DockLayout::vertical(vec![
            DockNode::new(DockLayout::leaf(P1), 1.0),
            DockNode::new(DockLayout::leaf(P2), 1.0),
        ]);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6431_1D5A).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(P1, painted_box(Color::rgb(0x12, 0x34, 0x56))))
                .panel(dock_panel(P2, painted_box(Color::rgb(0x65, 0x43, 0x21))))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        // Two lookups of P1 must return the SAME id (stable mapping).
        let id1a = DockArea::panel_node_id_for_test_support(&runtime, dock_id, P1);
        let id1b = DockArea::panel_node_id_for_test_support(&runtime, dock_id, P1);
        let id2 = DockArea::panel_node_id_for_test_support(&runtime, dock_id, P2);
        let absent = DockArea::panel_node_id_for_test_support(&runtime, dock_id, ABSENT);
        (id1a, id1b, id2, absent.is_none())
    });

    assert!(
        id1a.is_some() && id2.is_some(),
        "both registered panels resolve to an id"
    );
    assert_eq!(
        id1a, id1b,
        "the DockPanelId→WidgetId map is STABLE: two lookups of the same panel id \
         return the same arena WidgetId"
    );
    assert_ne!(
        id1a, id2,
        "distinct panels resolve to DISTINCT arena WidgetIds"
    );
    assert!(
        absent_is_none,
        "an UNREGISTERED DockPanelId resolves to None (widget_id_for miss arm)"
    );
}

// ── children(): defensive append of a registered-but-not-in-tree panel ────────

/// A panel REGISTERED on the `DockArea` but whose `Leaf` is ABSENT from the
/// current tree is still enumerated by `children()` (the defensive
/// append-registered-not-referenced fallback, mod.rs:279-283) — so no child is
/// dropped from the paint/hit-test walk. Tree references only P_IN; P_EXTRA is
/// registered but unreferenced.
#[test]
fn registered_panel_absent_from_tree_still_enumerated() {
    const P_IN: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("61");
    const P_EXTRA: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("62");

    let (extra_in_children, extra_node, total_panel_nodes) = on_main(|| {
        // The tree is a single leaf referencing ONLY P_IN; P_EXTRA is registered
        // as a panel but its leaf is absent from the tree.
        let tree = DockLayout::leaf(P_IN);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6431_E47A).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(P_IN, painted_box(Color::rgb(0x0A, 0x0B, 0x0C))))
                .panel(dock_panel(
                    P_EXTRA,
                    painted_box(Color::rgb(0x0D, 0x0E, 0x0F)),
                ))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        let mut kids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(dock_id)
            .expect("DockArea root present")
            .children(&mut kids);

        let in_node = DockArea::panel_node_id_for_test_support(&runtime, dock_id, P_IN).unwrap();
        let extra_node =
            DockArea::panel_node_id_for_test_support(&runtime, dock_id, P_EXTRA).unwrap();
        // How many of the two registered panel nodes appear in children()?
        let total = kids
            .iter()
            .filter(|&&id| id == in_node || id == extra_node)
            .count();
        (kids.contains(&extra_node), extra_node, total)
    });

    let _ = extra_node;
    assert!(
        extra_in_children,
        "DOCK children(): a panel registered but ABSENT from the current tree \
         must STILL be enumerated (the defensive append branch) so it is not \
         dropped from the walk"
    );
    assert_eq!(
        total_panel_nodes, 2,
        "both registered panels (the in-tree leaf AND the unreferenced extra) \
         must appear in children(); got {total_panel_nodes}"
    );
}

// ── accessibility(): opt-in role/name reach the published AccessKit tree ───────

/// `DockArea::accessibility()` + `DockPanel::accessibility()` publish their
/// role/name to the AccessKit tree (`publish_full_ax_tree`) — the `?`-Some arms
/// of both `accessibility()` impls. A DockArea/panel with NO `accessibility()`
/// call publishes no such labeled node (the `None` default arm is exercised by
/// every other test here that omits it).
#[test]
fn accessibility_opt_in_reaches_published_ax_tree() {
    use openapp_a11y::AxRole;

    const P_A: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("71");
    const P_B: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("72");
    let area_name = "Workspace dock";
    let panel_name = "Inspector panel";

    let labels = on_main(move || {
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(P_A), 1.0),
            DockNode::new(DockLayout::leaf(P_B), 1.0),
        ]);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6431_A11C).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .accessibility_role(AxRole::Generic)
                .accessibility_label(area_name)
                .panel(
                    dock_panel(P_A, painted_box(Color::rgb(0x01, 0x02, 0x03)))
                        .accessibility_role(AxRole::Generic)
                        .accessibility_label(panel_name),
                )
                .panel(dock_panel(P_B, painted_box(Color::rgb(0x04, 0x05, 0x06))))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        let update = runtime.publish_full_ax_tree().into_accesskit();
        let labels: Vec<String> = update
            .nodes
            .iter()
            .filter_map(|(_, node)| node.label().map(|s| s.to_string()))
            .collect();

        drop(runtime);
        labels
    });

    assert!(
        labels.iter().any(|l| l == area_name),
        "DockArea::accessibility() must publish its name {area_name:?} to the \
         AccessKit tree; published labels = {labels:?}"
    );
    assert!(
        labels.iter().any(|l| l == panel_name),
        "DockPanel::accessibility() must publish its name {panel_name:?} to the \
         AccessKit tree; published labels = {labels:?}"
    );
}

// ── Degenerate 0×0 viewport — finite, non-negative, no panic ───────────────────

/// Laying out a `DockArea` into a `0×0` viewport commits only finite,
/// non-negative panel rects (and does not panic) — the carve over a zero-extent
/// region in `structural_placement`. Mirrors the airtight finiteness contract
/// for the degenerate-viewport input.
#[test]
fn degenerate_zero_viewport_commits_finite_nonneg_rects() {
    const A: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("81");
    const B: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("82");

    let rects = on_main(|| {
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(A), 1.0),
            DockNode::new(DockLayout::leaf(B), 2.0),
        ]);
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let window = WindowId::from_raw(NonZeroU64::new(0x6431_0000).unwrap());
        let mut runtime = Runtime::new(window);
        let dock = runtime.scope_run(|| {
            dock_area(tree)
                .layout(sig)
                .panel(dock_panel(A, painted_box(Color::rgb(0x00, 0x00, 0x00))))
                .panel(dock_panel(B, painted_box(Color::rgb(0xFF, 0xFF, 0xFF))))
        });

        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(Size {
            width: 0.0,
            height: 0.0,
        });

        [A, B]
            .iter()
            .map(|&p| panel_rect(&runtime, dock_id, p))
            .collect::<Vec<_>>()
    });

    for r in &rects {
        assert!(
            finite_nonneg(*r),
            "a 0×0 viewport must still commit a finite, non-negative panel rect; \
             got {r:?}"
        );
        // Degenerate extent: the region collapses (≈0 width/height), not negative
        // or NaN.
        assert!(
            r.size.width <= 1.0 && r.size.height <= 1.0,
            "in a 0×0 viewport the region collapses to ≈0 extent; got {r:?}"
        );
    }
}

// ── Empty DockLayout — DockArea lays out, emits NO panel children ──────────────

/// A `DockArea` with NO panels (an empty zero-child split) lays out filling the
/// box, commits its OWN root rect, and emits NO panel children — the
/// `child_ids.is_empty()` early-return arms in `taffy_style_contribution` /
/// `structural_placement` (both return `None`) plus the empty `children()`.
#[test]
fn empty_dock_layout_lays_out_and_has_no_panel_children() {
    let (root_rect, child_count) = on_main(|| {
        // An empty horizontal split, no panels added.
        let tree = DockLayout::horizontal(Vec::new());
        // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
        let sig = Signal::new_shared_payload(tree.clone());
        let dock: DockArea = dock_area(tree).layout(sig);

        let window = WindowId::from_raw(NonZeroU64::new(0x6431_E467).unwrap());
        let mut runtime = Runtime::new(window);
        let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(dock_id);
        runtime.layout(VIEWPORT);

        let root_rect = runtime
            .bounds_for_test_support()
            .get(dock_id)
            .expect("the empty DockArea root must still have a committed rect");

        let mut kids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(dock_id)
            .expect("DockArea root present")
            .children(&mut kids);
        (root_rect, kids.len())
    });

    // The DockArea fills the box its parent assigned (own size = viewport).
    assert!(
        finite_nonneg(root_rect),
        "empty DockArea root rect finite: {root_rect:?}"
    );
    assert!(
        (root_rect.size.width - VIEWPORT.width).abs() < 2.0
            && (root_rect.size.height - VIEWPORT.height).abs() < 2.0,
        "an empty DockArea fills the box its parent assigns (≈viewport); got {root_rect:?}"
    );
    assert_eq!(
        child_count, 0,
        "an empty DockLayout (no panels) emits NO panel children; got {child_count}"
    );
}
