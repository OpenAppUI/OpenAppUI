//! **Adversarial-conformance card F, cell 1 — `DockArea` × C2
//! (mid-interaction source mutation of a live drag).**
//!
//! The condition class C2 (mid-interaction MODEL mutation): begin an in-flight
//! panel drag, then mutate the SAME `Signal<DockLayout>` the drag targets —
//! `move_panel` / `float_panel` / `remove_panel` on the DRAGGED id — WHILE the
//! drag is live, then continue + terminate the drag through the real production
//! `dispatch_drag_event` pipeline. The census flags this as "the phase-6.4
//! process-crash class under adversarial timing".
//!
//! # The oracle (documented behavior — band-aid-immune observables)
//!
//! There is no WIDGETS.md §59 sentence spelling out mid-drag mutation, so the
//! oracle is the `DockLayout` mutator rustdoc contract, which IS specific:
//!   * `move_panel` — "A no-op (returns without mutating) when `payload ==
//!     target` … or when either id is absent."
//!   * `float_panel` — "A no-op when `payload` is absent."
//!   * `remove_panel` — returns `true` iff a leaf/panel reference was found.
//!   * `carve_regions` (DOCK-CORE #10) — finitizes every committed extent, so
//!     every resolved panel rect is finite + non-negative REGARDLESS of the tree.
//!
//! From those the defensible post-conditions under an external mid-drag mutation
//! of the dragged id are:
//!   1. **No crash / no key-not-found** — the Drop hit-test + `invoke_drop_target`
//!      run against the MUTATED arena/tree without panicking.
//!   2. **Every resolved panel rect stays finite + non-negative** — the carve's
//!      finitize SSOT holds after the mutation re-solves.
//!   3. **Idempotent settle** — the terminal Drop re-issuing the same
//!      `move_panel`/`float_panel` for a payload that was ALREADY moved/floated/
//!      removed does not duplicate, lose, or corrupt a panel: each surviving
//!      panel resolves to exactly one finite rect, and a removed-mid-drag panel
//!      is not resurrected into two live regions.
//!
//! These are band-aid-immune: the observable is the REAL resolved arena rect read
//! from `Runtime::bounds_for_test_support()` after `flush_signals` + re-`layout`
//! (the `behav_p64_dock_float_and_rearrange.rs` idiom), never a dispatch return
//! value. A no-crash-only assertion would NOT be the oracle — we assert geometry
//! coherence.
//!
//! DO NOT weaken or `#[ignore]` — a RED here is a real defect in the mid-drag
//! source-mutation path.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::drag::DragEvent;
use openapp_widget::Runtime;
use openapp_widgets::{dock_area, dock_panel, DockArea, DockAxis, DockLayout, DockNode};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

const PANEL_L: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
const PANEL_R: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");

/// Every component of `r` is finite and the size is non-negative (the DOCK-CORE
/// #10 committed-rect invariant).
fn finite_nonneg<S>(r: openapp_geo::space::Rect<S>) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
        && r.size.width >= 0.0
        && r.size.height >= 0.0
}

/// A panel's resolved arena rect if it currently HAS a placement, else `None`
/// (a panel absent from the live tree gets no `structural_placement` child, so
/// its bounds entry may be missing — this must never `expect`-panic).
fn panel_rect_opt(
    runtime: &Runtime,
    dock_id: WidgetId,
    panel: openapp_widgets::DockPanelId,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let node = DockArea::panel_node_id_for_test_support(runtime, dock_id, panel)?;
    runtime.bounds_for_test_support().get(node)
}

/// Mount a `DockArea` over `tree` bound to the caller-owned `sig`, with a
/// `DockPanel` for each id in `panels`, as the runtime root; solve once.
fn mount(
    window_raw: u64,
    tree: DockLayout,
    sig: Signal<DockLayout>,
    panels: &[openapp_widgets::DockPanelId],
) -> (Runtime, WidgetId) {
    let window = WindowId::from_raw(NonZeroU64::new(window_raw).unwrap());
    let mut runtime = Runtime::new(window);
    let panels: Vec<openapp_widgets::DockPanelId> = panels.to_vec();
    let dock = runtime.scope_run(|| {
        let mut d = dock_area(tree).layout(sig);
        for &p in &panels {
            d = d.panel(dock_panel(p, test_box(50.0, 50.0)));
        }
        d
    });
    let (dock_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
    runtime.set_root(dock_id);
    runtime.layout(VIEWPORT);
    (runtime, dock_id)
}

// ═══════════════════════════════════════════════════════════════════════════
// (1) move_panel on the DRAGGED id mid-drag, then a Drop re-issuing move_panel.
//     Idempotent settle — the panel resolves to exactly one finite rect.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn external_move_panel_of_dragged_id_mid_drag_settles_finite() {
    on_main(|| {
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(PANEL_L), 1.0),
            DockNode::new(DockLayout::leaf(PANEL_R), 1.0),
        ]);
        // `DockLayout::Tabbed` carries a `Signal<usize>`, so `DockLayout` is
        // `!Send` and cannot go through the `T: Send` payload rule on
        // `Signal::new`. The dock's deliberate reactive-structure payload uses
        // the sanctioned escape — the same one production `DockArea::new` takes
        // (`dock/mod.rs`) and every other p64 dock witness.
        let sig = Signal::new_shared_payload(tree.clone());
        let (mut runtime, dock_id) = mount(0xADF0_0001, tree, sig.clone(), &[PANEL_L, PANEL_R]);

        // Premise: L starts in the LEFT half.
        let before = panel_rect_opt(&runtime, dock_id, PANEL_L).expect("L placed");
        assert!(
            before.origin.x < VIEWPORT.width * 0.5,
            "premise: L left half"
        );

        let right_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.75, VIEWPORT.height * 0.5);
        // Begin the drag of L.
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: WidgetId::from_raw(NonZeroU64::new(7).unwrap()),
            payload: PANEL_L,
            cursor: right_cursor,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Over {
            cursor: right_cursor,
        });

        // ADVERSITY — external mutation of the DRAGGED id WHILE the drag is live:
        // move L into R's region out from under the drag, then re-solve.
        sig.update(|l| l.move_panel(PANEL_L, PANEL_R));
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // Terminate the drag: the Drop's on_drop re-issues move_panel(L, R) on the
        // ALREADY-mutated tree.
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: right_cursor,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // POST: both panels resolve to exactly one finite rect; L is NOT lost and
        // NOT duplicated. (The terminal Drop lands on the dragged panel's OWN
        // moved region, which legitimately routes through tear-to-float; the
        // band-aid-immune invariant is finite geometry + distinct non-collapsed
        // regions, NOT a specific final home for L.)
        let l_rect = panel_rect_opt(&runtime, dock_id, PANEL_L)
            .expect("L must resolve to exactly one region after the mid-drag move");
        let r_rect = panel_rect_opt(&runtime, dock_id, PANEL_R).expect("R must resolve");
        assert!(
            finite_nonneg(l_rect),
            "L rect finite/non-negative: {l_rect:?}"
        );
        assert!(
            finite_nonneg(r_rect),
            "R rect finite/non-negative: {r_rect:?}"
        );
        assert!(
            l_rect.size.width > 0.0 && l_rect.size.height > 0.0,
            "L must resolve to a non-degenerate region (not lost to a zero rect), \
             got {l_rect:?}"
        );
        // The two panels must not overlap-collapse to the identical rect (a
        // lost/duplicated panel).
        assert!(
            (l_rect.origin.x - r_rect.origin.x).abs() > 1.0
                || (l_rect.origin.y - r_rect.origin.y).abs() > 1.0
                || (l_rect.size.width - r_rect.size.width).abs() > 1.0
                || (l_rect.size.height - r_rect.size.height).abs() > 1.0,
            "L and R must occupy distinct regions (no lost/duplicated panel), \
             got L={l_rect:?} R={r_rect:?}"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (2) remove_panel of the DRAGGED id mid-drag — the dragged panel vanishes from
//     the live tree. The Drop hit-tests + invokes against the mutated arena; the
//     surviving panel is finite + full-region; no key-not-found; the removed
//     panel is not resurrected.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn external_remove_panel_of_dragged_id_mid_drag_no_resurrect_finite() {
    on_main(|| {
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(PANEL_L), 1.0),
            DockNode::new(DockLayout::leaf(PANEL_R), 1.0),
        ]);
        // `new_shared_payload` — see the note on the first cell.
        let sig = Signal::new_shared_payload(tree.clone());
        let (mut runtime, dock_id) = mount(0xADF0_0002, tree, sig.clone(), &[PANEL_L, PANEL_R]);

        let right_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.75, VIEWPORT.height * 0.5);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: WidgetId::from_raw(NonZeroU64::new(8).unwrap()),
            payload: PANEL_L,
            cursor: right_cursor,
        });
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Over {
            cursor: right_cursor,
        });

        // ADVERSITY — remove the DRAGGED id from the live tree mid-drag. L's
        // WidgetId stays registered in the arena (children() defensively keeps
        // it) but no Leaf(L) exists, so the carve produces no rect for L.
        // (`Signal::update` discards the closure's `bool`; L is a leaf in the
        // constructed tree, so the removal is guaranteed.)
        sig.update(|l| {
            let _removed = l.remove_panel(PANEL_L);
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // Terminate: Drop hit-tests the (mutated) arena; on_drop re-issues
        // move_panel(L, ...) for a payload that is now ABSENT → documented no-op.
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: right_cursor,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // POST: the surviving panel R fills the whole box (the split collapsed to
        // its sole child) with a finite rect. R must resolve exactly once.
        let r_rect = panel_rect_opt(&runtime, dock_id, PANEL_R)
            .expect("surviving R must resolve to a region");
        assert!(
            finite_nonneg(r_rect),
            "R rect finite/non-negative: {r_rect:?}"
        );
        assert!(
            (r_rect.size.width - VIEWPORT.width).abs() <= 2.0
                && (r_rect.size.height - VIEWPORT.height).abs() <= 2.0,
            "after L's removal R must fill the whole box (single-child collapse), \
             got {r_rect:?}"
        );
        // The removed L must NOT be resurrected into a live full-region rect. If a
        // stale bounds entry lingers it must at least be finite (never corrupt).
        if let Some(l_rect) = panel_rect_opt(&runtime, dock_id, PANEL_L) {
            assert!(
                finite_nonneg(l_rect),
                "a lingering rect for the removed L must still be finite/non-neg, \
                 got {l_rect:?}"
            );
            // It must not occupy the same full-region placement as the survivor
            // (that would be a resurrected duplicate of the sole live panel).
            let same_full = (l_rect.origin.x - r_rect.origin.x).abs() < 1.0
                && (l_rect.origin.y - r_rect.origin.y).abs() < 1.0
                && (l_rect.size.width - r_rect.size.width).abs() < 1.0
                && (l_rect.size.height - r_rect.size.height).abs() < 1.0;
            assert!(
                !same_full,
                "the removed L must not be resurrected onto the survivor's \
                 full-region rect (lost-update duplicate), L={l_rect:?} R={r_rect:?}"
            );
        }
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (3) float_panel of the DRAGGED id mid-drag (tear), then a Drop re-issuing the
//     tear float. Idempotent settle — L resolves to a single finite overlay rect.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn external_float_panel_of_dragged_id_mid_drag_settles_finite() {
    on_main(|| {
        // Single leaf — L fills the box; its interior is the tear/float zone.
        let tree = DockLayout::leaf(PANEL_L);
        // `new_shared_payload` — see the note on the first cell.
        let sig = Signal::new_shared_payload(tree.clone());
        let (mut runtime, dock_id) = mount(0xADF0_0003, tree, sig.clone(), &[PANEL_L]);

        let docked = panel_rect_opt(&runtime, dock_id, PANEL_L).expect("L docked");
        assert!(
            (docked.size.width - VIEWPORT.width).abs() <= 2.0,
            "premise: L fills the box, got {docked:?}"
        );

        let tear_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.5, VIEWPORT.height * 0.4);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: WidgetId::from_raw(NonZeroU64::new(9).unwrap()),
            payload: PANEL_L,
            cursor: tear_cursor,
        });

        // ADVERSITY — float the DRAGGED id mid-drag (an app-driven tear racing the
        // gesture), then re-solve.
        let float_rect = openapp_geo::space::Rect::new(120.0, 90.0, 300.0, 200.0);
        sig.update(|l| l.float_panel(PANEL_L, float_rect));
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // Terminate: the Drop re-issues float_panel(L, DEFAULT_FLOAT_RECT) on a
        // tree where L is ALREADY floated (remove_panel finds+re-homes it).
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: tear_cursor,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // POST: L resolves to a single finite overlay rect materially smaller than
        // the full box (it is floated, not re-docked full-region).
        let floated = panel_rect_opt(&runtime, dock_id, PANEL_L)
            .expect("floated L must resolve to a single overlay rect");
        assert!(finite_nonneg(floated), "floated L rect finite: {floated:?}");
        assert!(
            floated.size.width < VIEWPORT.width - 1.0
                && floated.size.height < VIEWPORT.height - 1.0,
            "the floated L must occupy a sub-region overlay rect (not the full \
             box), got {floated:?}"
        );
        assert!(
            (floated.origin.x - docked.origin.x).abs() > 1.0
                || (floated.origin.y - docked.origin.y).abs() > 1.0
                || (floated.size.width - docked.size.width).abs() > 1.0,
            "the tear must have moved L off its docked full-box placement, \
             {docked:?} → {floated:?}"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (4) The Drop fires with the source mutated but NO intervening re-layout — the
//     hit-test runs against STALE bounds while the signal tree is already
//     mutated (the arena-live/tree-moved window). Must not panic; the final
//     re-solve yields finite geometry.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn drop_after_source_mutation_without_relayout_is_finite() {
    on_main(|| {
        let tree = DockLayout::Split {
            axis: DockAxis::Vertical,
            children: vec![
                DockNode::new(DockLayout::leaf(PANEL_L), 1.0),
                DockNode::new(DockLayout::leaf(PANEL_R), 1.0),
            ],
        };
        // `new_shared_payload` — see the note on the first cell.
        let sig = Signal::new_shared_payload(tree.clone());
        let (mut runtime, dock_id) = mount(0xADF0_0004, tree, sig.clone(), &[PANEL_L, PANEL_R]);

        let bottom_cursor =
            openapp_geo::space::Point::new(VIEWPORT.width * 0.5, VIEWPORT.height * 0.75);
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Start {
            source_id: WidgetId::from_raw(NonZeroU64::new(11).unwrap()),
            payload: PANEL_L,
            cursor: bottom_cursor,
        });

        // ADVERSITY — mutate the source (remove the DRAGGED id) but do NOT flush
        // or re-layout: the arena bounds are stale, the signal tree is mutated.
        sig.update(|l| {
            let _removed = l.remove_panel(PANEL_L);
        });

        // Drop against the stale-bounds arena / mutated tree — must not panic.
        runtime.dispatch_drag_event::<openapp_widgets::DockPanelId>(DragEvent::Drop {
            cursor: bottom_cursor,
        });
        let _ = runtime.flush_signals();
        runtime.layout(VIEWPORT);

        // POST: the surviving panel resolves to a finite full-box rect.
        let r_rect = panel_rect_opt(&runtime, dock_id, PANEL_R).expect("R survives");
        assert!(finite_nonneg(r_rect), "R rect finite: {r_rect:?}");
        assert!(
            (r_rect.size.height - VIEWPORT.height).abs() <= 2.0,
            "R fills the box after L removed (vertical single-child collapse), \
             got {r_rect:?}"
        );
    });
}
