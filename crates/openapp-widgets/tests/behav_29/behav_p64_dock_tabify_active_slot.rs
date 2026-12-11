//! Phase 6.4 (p64-02) — BEHAVIORAL acceptance witness for the `DockArea`
//! tabified-active-slot mechanism, driven through the CONNECTED PRODUCTION solve
//! + the paint-armed nothing-dirty skip gate.
//!
//! # The gap this witness drives (the band-aid-immune OBSERVABLE)
//!
//! The source-presence guard `dock_tabify_active_slot.rs` pins the MECHANISM
//! (the `Tabbed { panels, active: Signal<usize> }` variant + the `active.get()`
//! read in the carve + the NO-`dynamic(`/`show(` anti-cheat). THIS witness pins
//! the genuine downstream acceptance the guard stands in for: the REAL resolved
//! per-panel arena `Rect`s — and the SWITCH on an external `active.set(i)`.
//!
//! A `DockArea` whose `DockLayout` has a `Tabbed` slot of TWO `DockPanel`s with
//! `active = Signal::new(0)` is mounted as a `Runtime` root via
//! `arena_mut().insert_dyn` + `set_root` + `runtime.layout(viewport)` (the
//! `tests/splitter_layout.rs:74-94` idiom). Each `DockPanel`'s resolved `Rect` is
//! read from `runtime.bounds_for_test_support()` in `children()` order:
//!
//!   (1) After the initial layout, the ACTIVE panel `panels[0]` has a NON-ZERO,
//!       slot-filling region rect (≈ the full viewport) and the INACTIVE
//!       `panels[1]` has a zero-size rect (no visible ink, no overlap).
//!   (2) EXTERNAL `active.set(1)` + a `paint(MockPainter)` to ARM the
//!       nothing-dirty skip gate (`splitter_layout.rs:358`) + re-layout → the
//!       visible (non-zero-rect) panel SWITCHED: `panels[1]` is now slot-filling
//!       and `panels[0]` is zero.
//!
//! These are real committed `WidgetBounds` rects through the connected solve +
//! the paint-armed skip gate — NOT a boolean, NOT a return value, NOT a trace /
//! `NextWake` proxy.
//!
//! # Why SELF-MANAGING (the P0 trap)
//!
//! `DockArea::structural_placement` reads `self.layout.get()`, and the carve of a
//! `Tabbed` slot reads `active.get()` IN-PLACE under the same per-widget
//! `push_widget_tracking(id, LayoutAffecting)` guard (the
//! `Splitter`/`DisclosureGroup` idiom), NEVER a `dynamic()`/`show` reactive
//! subtree-swap node (DEAD on the real prod mount; MEMORY react-gap P0). This
//! witness drives the REAL `Runtime` mount + the paint-armed skip gate, so it
//! cannot false-green a prod-dead path: the SWITCH (assertion 2) only happens if
//! `active.set(1)` re-flips a `layout_dirty` bit, which only happens if the carve
//! SUBSCRIBED to `active` via `.get()` (not `.peek()`).
//!
//! # AP#18 revert-replay (falsifiable)
//!
//! Reverting the `Tabbed` carve's `active.get()` → `active.peek()` removes the
//! subscription: `active.set(1)` marks nothing `layout_dirty`, the armed
//! nothing-dirty skip gate re-publishes the STALE rects, and assertion 2 ("the
//! visible panel SWITCHED") re-REDs — the exact `architectural_debt.md:1919`
//! skip-gate failure. Separately, deleting the `Tabbed` carve arm (so both panels
//! get a real rect, or none) re-REDs assertion 1 (the inactive panel is no longer
//! zero / the active panel no longer fills the slot). GREEN ⇔ exactly the active
//! panel fills the slot, the inactive is zero, and the switch tracks `active`.
//! DO NOT delete or `#[ignore]` this witness; do not weaken the assertions.
//! Registry: docs/build/phase6.4-ProAppStructural/INDEX.md (card p64-02).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_signals::Signal;
use openapp_widgets::{dock_area, dock_panel, DockLayout, DockNode};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, test_box};

/// Layout-rect tolerance. Taffy rounds to whole pixels by default, so a 2.5 px
/// window covers the placement assertions while staying tight enough to catch a
/// genuinely wrong (e.g. both-panels-full-box) distribution.
const EPS: f32 = 2.5;

/// Two stable panel ids — the `Tabbed` slot's tab order.
const PANEL_A: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("10");
const PANEL_B: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("20");

/// A rect is "degenerate" (an inactive tab) when BOTH axes are ≈0.
fn is_zero(r: Rect) -> bool {
    r.size.width.abs() <= EPS && r.size.height.abs() <= EPS
}

/// A rect is "slot-filling" (the active tab) when it spans ≈ the full viewport
/// on both axes (the `Tabbed` slot is the whole `DockArea` box here).
fn fills(r: Rect, viewport: Size) -> bool {
    (r.size.width - viewport.width).abs() <= EPS && (r.size.height - viewport.height).abs() <= EPS
}

/// Read the per-panel region rects of a mounted `DockArea` `Runtime` root in
/// `Widget::children` (declaration) order. Mirrors `behav_p64_dock_layout_tree_regions.rs`.
fn panel_rects(runtime: &openapp_widget::Runtime, root_id: WidgetId) -> Vec<Rect> {
    let bounds = runtime.bounds_for_test_support();
    let mut child_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("DockArea root present")
        .children(&mut child_ids);
    child_ids
        .iter()
        .map(|id| bounds.get(*id).unwrap_or_default())
        .collect()
}

/// (1)+(2) — a `Tabbed` slot of two panels shows ONLY the active one, and an
/// EXTERNAL `active.set(1)` (after a paint that arms the nothing-dirty skip gate)
/// SWITCHES the visible panel: panel B becomes slot-filling and panel A goes
/// zero. The switch is the band-aid-immune proof that the carve READS
/// `active.get()` under the LayoutAffecting guard (not `peek()`, not a dead
/// reactive node).
#[test]
fn tabbed_slot_shows_active_panel_and_switches_on_set() {
    use openapp_paint::test_support::mock::MockPainter;
    use openapp_platform::WindowId;

    let viewport = Size {
        width: 400.0,
        height: 300.0,
    };

    let (before, after) = on_main(move || {
        // A single `Tabbed` slot grouping two panels; active starts at index 0.
        let active: Signal<usize> = Signal::new(0);
        let tree = DockLayout::tabbed(vec![PANEL_A, PANEL_B], active.clone());
        let mut runtime =
            openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let dock = runtime.scope_run(|| {
            dock_area(tree.clone())
                // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
                .layout(Signal::new_shared_payload(tree))
                .panel(dock_panel(PANEL_A, test_box(50.0, 50.0)))
                .panel(dock_panel(PANEL_B, test_box(50.0, 50.0)))
        });

        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(root_id);

        // (a) Initial solve at `active == 0`.
        runtime.layout(viewport);
        // (b) Paint to clear the per-widget dirty bits → ARM the nothing-dirty
        //     skip gate (the `splitter_layout.rs:358` idiom — without this step,
        //     the skip gate is never armed and the test cannot distinguish a
        //     subscribing `.get()` from a non-subscribing `.peek()`).
        let mut mock = MockPainter::new();
        runtime.paint(&mut mock);
        let before = panel_rects(&runtime, root_id);

        // (c) EXTERNAL set — switch the active tab to panel B. This re-solves
        //     ONLY via the `active.get()` LayoutAffecting subscription.
        active.set(1);
        // (d) re-layout.
        runtime.layout(viewport);
        let after = panel_rects(&runtime, root_id);

        (before, after)
    });

    // (1) BEFORE: exactly TWO panel rects; panel A (active) fills the slot,
    //     panel B (inactive) is zero.
    assert_eq!(
        before.len(),
        2,
        "p64-02 tabify: a two-panel Tabbed slot must resolve exactly TWO \
         DockPanel rects; got {} — {before:?}",
        before.len()
    );
    assert!(
        fills(before[0], viewport),
        "p64-02 tabify: the ACTIVE panel (index 0) must fill the slot \
         (≈{viewport:?}); got {:?} — {before:?}",
        before[0]
    );
    assert!(
        is_zero(before[1]),
        "p64-02 tabify: the INACTIVE panel (index 1) must get a DEGENERATE \
         (zero-size) rect so it paints at zero extent (no overlap with the \
         active panel); got {:?} — a maker who gives both panels a real rect \
         FAILS here. {before:?}",
        before[1]
    );

    // (2) AFTER `active.set(1)` (with the skip gate armed): the visible panel
    //     SWITCHED — panel B fills the slot, panel A is now zero.
    assert_eq!(
        after.len(),
        2,
        "p64-02 tabify: still two rects after the switch"
    );
    assert!(
        fills(after[1], viewport),
        "p64-02 tabify: after `active.set(1)` the panel at index 1 must become \
         the slot-filling (visible) panel (≈{viewport:?}); got {:?} — the \
         `active.get()` LayoutAffecting subscription is missing, so the \
         nothing-dirty skip gate re-published the stale rects \
         (architectural_debt.md:1919). {after:?}",
        after[1]
    );
    assert!(
        is_zero(after[0]),
        "p64-02 tabify: after `active.set(1)` the previously-active panel at \
         index 0 must go to a zero-size rect (the visible panel SWITCHED); got \
         {:?} — {after:?}",
        after[0]
    );
}

/// A `Tabbed` slot nested INSIDE a `Split` still shows only its active panel in
/// its sub-region (the carve recurses into `Tabbed` correctly). The left half is
/// a plain leaf; the right half is a `Tabbed` slot of two panels — only the
/// active one fills the RIGHT sub-region, the inactive is zero. A maker who only
/// handled a top-level `Tabbed` (not the recursive case) FAILS here.
#[test]
fn tabbed_slot_nested_in_split_carves_only_active_in_subregion() {
    let viewport = Size {
        width: 400.0,
        height: 300.0,
    };
    const LEFT: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("1");
    const TAB_A: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("2");
    const TAB_B: openapp_widgets::DockPanelId = openapp_widgets::DockPanelId::named("3");

    let rects = on_main(move || {
        let active: Signal<usize> = Signal::new(0);
        // LEFT leaf | (Tabbed{ TAB_A, TAB_B } active=0)
        let tree = DockLayout::horizontal(vec![
            DockNode::new(DockLayout::leaf(LEFT), 1.0),
            DockNode::new(DockLayout::tabbed(vec![TAB_A, TAB_B], active.clone()), 1.0),
        ]);
        let mut runtime =
            openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let dock = runtime.scope_run(|| {
            dock_area(tree.clone())
                // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
                .layout(Signal::new_shared_payload(tree))
                .panel(dock_panel(LEFT, test_box(50.0, 50.0)))
                .panel(dock_panel(TAB_A, test_box(50.0, 50.0)))
                .panel(dock_panel(TAB_B, test_box(50.0, 50.0)))
        });

        use openapp_platform::WindowId;
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(root_id);
        runtime.layout(viewport);
        panel_rects(&runtime, root_id)
    });

    // Declaration order: LEFT, TAB_A, TAB_B.
    assert_eq!(
        rects.len(),
        3,
        "p64-02 tabify: 3 panels declared — {rects:?}"
    );
    let half = viewport.width / 2.0;

    // LEFT leaf fills the left half.
    assert!(
        (rects[0].origin.x - 0.0).abs() <= EPS
            && (rects[0].size.width - half).abs() <= EPS
            && (rects[0].size.height - viewport.height).abs() <= EPS,
        "p64-02 tabify: the LEFT leaf must fill the left half; got {:?} — {rects:?}",
        rects[0]
    );

    // TAB_A (active) fills the RIGHT sub-region (x≈half, width≈half, full height).
    assert!(
        (rects[1].origin.x - half).abs() <= EPS
            && (rects[1].size.width - half).abs() <= EPS
            && (rects[1].size.height - viewport.height).abs() <= EPS,
        "p64-02 tabify: the ACTIVE tab (TAB_A) must fill the RIGHT sub-region \
         (x≈{half}, width≈{half}); got {:?} — a non-recursive carve FAILS here. \
         {rects:?}",
        rects[1]
    );

    // TAB_B (inactive) is zero.
    assert!(
        is_zero(rects[2]),
        "p64-02 tabify: the INACTIVE tab (TAB_B) must be zero-size in the nested \
         slot; got {:?} — {rects:?}",
        rects[2]
    );
}

/// Bounded-input discipline: an OUT-OF-RANGE `active` index clamps to the LAST
/// panel rather than panicking or indexing OOB. `active = 99` on a 2-panel slot
/// shows panel index 1 (the last), panel 0 is zero.
#[test]
fn tabbed_slot_out_of_range_active_clamps_to_last() {
    let viewport = Size {
        width: 400.0,
        height: 300.0,
    };

    let rects = on_main(move || {
        let active: Signal<usize> = Signal::new(99); // out of range
        let tree = DockLayout::tabbed(vec![PANEL_A, PANEL_B], active.clone());
        let mut runtime =
            openapp_widget::Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let dock = runtime.scope_run(|| {
            dock_area(tree.clone())
                // V2-AUDIT: DockLayout carries Signal divider handles (!Send) — mirrors production DockArea::new.
                .layout(Signal::new_shared_payload(tree))
                .panel(dock_panel(PANEL_A, test_box(50.0, 50.0)))
                .panel(dock_panel(PANEL_B, test_box(50.0, 50.0)))
        });

        use openapp_platform::WindowId;
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(dock));
        runtime.set_root(root_id);
        runtime.layout(viewport);
        panel_rects(&runtime, root_id)
    });

    assert_eq!(rects.len(), 2, "p64-02 tabify: two panels — {rects:?}");
    assert!(
        is_zero(rects[0]),
        "p64-02 tabify: with an out-of-range `active`, panel 0 (not last) must \
         be zero; got {:?} — {rects:?}",
        rects[0]
    );
    assert!(
        fills(rects[1], viewport),
        "p64-02 tabify: an out-of-range `active` must CLAMP to the LAST panel \
         (index 1), which fills the slot; got {:?} — {rects:?}",
        rects[1]
    );
}
