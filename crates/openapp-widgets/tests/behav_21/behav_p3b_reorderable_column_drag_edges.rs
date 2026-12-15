//! **P3b — `reorderable_column` v0.2 drag-animation EDGE-CASE witnesses.**
//!
//! Hardens the v0.2 drag animation ([`behav_p3_reorderable_column_drag_animation`]
//! covers the happy path) against the directions + terminals the first battery
//! didn't reach:
//!   1. UPWARD drag — neighbors slide DOWN (+row_height), the `from > hover`
//!      gap branch + the `from > to` settle-rebase branch (the first battery only
//!      ever drags down).
//!   2. No row stays paint-elevated after a drop (no stuck z-raise).
//!   3. Two consecutive drags both reorder and both fully reset offsets.
//!   4. A self-drop (from == to) eases the picked row back to rest, mutates
//!      nothing, and un-elevates.
//!   5. reduce-motion still reorders (Animated::animate_to snaps under the
//!      accessibility pref; the reorder must not depend on the ease completing).
//!   6. A row's ReorderRowSlot WidgetId is STABLE across a reorder (the keyed
//!      `for_each` permutation the slot-owned `Animated` continuity relies on —
//!      a rebuild-instead-of-permute would silently break the settle).
//!   7. The COLUMN's own Phase 6.6 A-sizing (`.width()`/`.height()`) still
//!      applies through the v0.2 rewrite (distinct from the per-row sizing).
//!   8. An EXTERNAL list mutation mid-drag must not panic — the regression
//!      witness for the `for_each` per-item-scope footgun: v0.2 minted each
//!      row's offset `Animated` (an inner `Signal::new`) in the view closure's
//!      TRANSIENT scope, so removing a row mid-drag disposed a signal the
//!      animation registry + brain still touched → panic. Fixed by minting the
//!      `Animated` inside the brain's dedicated container-lifetime `SignalScope`.
//!
//! Observables + harness mirror the first battery: `widget::transform` `ty`
//! (per-row offset) + arena `paint_elevation()` reads, driven through the real
//! `HeadlessHarness` dispatch + `advance()` animation clock.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::time::Duration;

use openapp_geo::{Point, WidgetId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{Runtime, Sizable, WidgetApp};
use openapp_widgets::{container, reorderable_column};

// ── on_main serializer (signals are main-thread-pinned). ──

use openapp_widgets_testkit::on_main;

const RH: f32 = 28.0;
const PRESS_X: f32 = 20.0;
const EPS: f64 = 0.75;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn mount(items: Signal<Vec<String>>, animated: bool) -> HeadlessHarness<WidgetApp> {
    let body = move || {
        WidgetApp::root(
            reorderable_column(
                items,
                |s: &String| s.clone(),
                |_s: &String| container().width(300.0),
            )
            .row_height(RH)
            .animated(animated),
        )
    };
    let app = WidgetApp::new_once(body);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn col_origin(h: &HeadlessHarness<WidgetApp>) -> (WidgetId, Point) {
    let id = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("rt")
        .root()
        .expect("root");
    (id, h.widget_bounds(id).expect("bounds").origin)
}
fn children_of(rt: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut v = Vec::new();
    if let Some(w) = rt.arena().get(id) {
        w.children(&mut v);
    }
    v
}
fn row_slot_ids(h: &HeadlessHarness<WidgetApp>) -> Vec<WidgetId> {
    let rt = h.app().runtime(WindowId::MAIN).expect("rt");
    let (col, _) = col_origin(h);
    let foreach = *children_of(rt, col).first().expect("for_each child");
    children_of(rt, foreach)
}
fn elevation_of(h: &HeadlessHarness<WidgetApp>, id: WidgetId) -> i32 {
    let rt = h.app().runtime(WindowId::MAIN).expect("rt");
    rt.arena()
        .get(id)
        .map(|w| w.paint_elevation())
        .unwrap_or(-99)
}

fn down(h: &mut HeadlessHarness<WidgetApp>, y: f32) {
    let (_c, o) = col_origin(h);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: Point::new(o.x + PRESS_X, o.y + y),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
}
fn mv(h: &mut HeadlessHarness<WidgetApp>, y: f32) {
    let (_c, o) = col_origin(h);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(o.x + PRESS_X, o.y + y),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}
fn up(h: &mut HeadlessHarness<WidgetApp>, y: f32) {
    let (_c, o) = col_origin(h);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: Point::new(o.x + PRESS_X, o.y + y),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}
fn center(i: usize) -> f32 {
    (i as f32 + 0.5) * RH
}

fn transform_offsets(sub: &TestSubscriber) -> Vec<(u64, f64)> {
    sub.find("widget::transform", &[])
        .into_iter()
        .filter_map(|rec| {
            let mut wid = None;
            let mut ty = None;
            for (k, v) in &rec.fields {
                match (k.as_str(), v) {
                    ("widget", OwnedFieldValue::U64(n)) => wid = Some(*n),
                    ("ty", OwnedFieldValue::F64(f)) => ty = Some(*f),
                    _ => {}
                }
            }
            Some((wid?, ty?))
        })
        .collect()
}
fn offset_of(sub: &TestSubscriber, id: WidgetId) -> f64 {
    transform_offsets(sub)
        .into_iter()
        .rfind(|(w, _)| *w == id.raw().get())
        .map(|(_, ty)| ty)
        .unwrap_or(0.0)
}
fn max_abs_offset(sub: &TestSubscriber) -> f64 {
    transform_offsets(sub)
        .into_iter()
        .map(|(_, ty)| ty.abs())
        .fold(0.0_f64, f64::max)
}

// ═══════════════════════════════════════════════════════════════════════════
// (1) UPWARD drag — neighbors slide DOWN (+row_height); reorder + settle land.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3b × L7; kind=mechanism-witness; mechanism=dragging row 3 UP onto row 1 slides rows 1 AND 2 DOWN by +row_height (the from>hover gap branch), reorders [A,B,C,D]→[A,D,B,C] on drop (the from>to settle branch), and leaves every row at rest — pins the upward direction the first battery never exercised.
#[test]
fn drag_up_slides_neighbors_down_and_reorders() {
    let (n0, n1, n2, n3, result, settled) = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone(), true);
        let slots = row_slot_ids(&h);

        // Pick up row 3 (D), drag UP to row 1's band.
        down(&mut h, center(3));
        mv(&mut h, center(1));
        let g = TestSubscriber::install();
        h.advance(Duration::from_millis(240));
        let (n0, n1, n2, n3) = (
            offset_of(g.subscriber(), slots[0]),
            offset_of(g.subscriber(), slots[1]),
            offset_of(g.subscriber(), slots[2]),
            offset_of(g.subscriber(), slots[3]),
        );
        drop(g);

        up(&mut h, center(1));
        h.advance(Duration::from_millis(1));
        let g2 = TestSubscriber::install();
        h.advance(Duration::from_millis(300));
        let settled = max_abs_offset(g2.subscriber());
        drop(g2);

        (n0, n1, n2, n3, items.get(), settled)
    });

    assert!(
        n0.abs() < EPS,
        "row 0 (above the range) must stay at rest; ty={n0}"
    );
    assert!(
        (n1 - RH as f64).abs() < EPS,
        "row 1 (in [hover=1, from=3)) must slide DOWN one row (ty≈+28); got {n1}"
    );
    assert!(
        (n2 - RH as f64).abs() < EPS,
        "row 2 (in [hover=1, from=3)) must slide DOWN one row (ty≈+28); got {n2}"
    );
    assert!(
        n3 < -1.0,
        "the picked row 3 must be lifted UPWARD (negative offset); got {n3}"
    );
    assert_eq!(
        result,
        strings(&["A", "D", "B", "C"]),
        "dragging D (row 3) onto row 1 must reorder to [A,D,B,C]"
    );
    assert!(
        settled < EPS,
        "after the settle glide every row must be back at rest; max residual {settled}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (2) No row stays paint-elevated after a drop.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3b × L7; kind=invariant-witness; mechanism=after a full drag-reorder every row's paint_elevation() is back to 0 — pins that the drop clears the picked signal so no row is left z-raised (a stuck lift over its neighbors).
#[test]
fn no_row_stays_elevated_after_drop() {
    let elevations = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items, true);

        down(&mut h, center(0));
        mv(&mut h, center(2));
        h.advance(Duration::from_millis(120));
        up(&mut h, center(2));
        h.advance(Duration::from_millis(300));

        // Every current row slot's elevation.
        row_slot_ids(&h)
            .into_iter()
            .map(|s| elevation_of(&h, s))
            .collect::<Vec<_>>()
    });
    assert!(
        elevations.iter().all(|&e| e == 0),
        "no row may stay paint-elevated after a drop; got {elevations:?}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (3) Two consecutive drags both reorder and both reset offsets.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3b × L7; kind=mechanism-witness; mechanism=a second drag after a first both reorders correctly and resets all offsets — pins that the terminal (settle + collapse) clears the shared AnimState (picked/targets) so no stale offset from drag N leaks into drag N+1.
#[test]
fn consecutive_drags_reorder_and_reset() {
    let (mid, result, settled) = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone(), true);

        // Drag 1: A(0) → row 2  ⇒ [B,C,A,D].
        down(&mut h, center(0));
        mv(&mut h, center(2));
        h.advance(Duration::from_millis(120));
        up(&mut h, center(2));
        h.advance(Duration::from_millis(300));
        let mid = items.get();

        // Drag 2: new row 0 (B) → row 1  ⇒ [C,B,A,D].
        down(&mut h, center(0));
        mv(&mut h, center(1));
        h.advance(Duration::from_millis(120));
        up(&mut h, center(1));
        h.advance(Duration::from_millis(1));
        let g = TestSubscriber::install();
        h.advance(Duration::from_millis(300));
        let settled = max_abs_offset(g.subscriber());
        drop(g);

        (mid, items.get(), settled)
    });
    assert_eq!(
        mid,
        strings(&["B", "C", "A", "D"]),
        "drag 1 must give [B,C,A,D]"
    );
    assert_eq!(
        result,
        strings(&["C", "B", "A", "D"]),
        "drag 2 (B row0→row1) must give [C,B,A,D]"
    );
    assert!(
        settled < EPS,
        "after the second drag every row must reset to rest; max residual {settled}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (4) Self-drop eases the picked row back to rest, mutates nothing, un-elevates.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3b × L7; kind=mechanism-witness; mechanism=pressing a row and releasing within its own band (from==to) leaves the list unchanged, eases the lifted row back to rest, and un-elevates it — pins the from==to no-op path through the animated terminal.
#[test]
fn self_drop_returns_to_rest_no_mutation() {
    let (result, settled, any_elevated) = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone(), true);

        // Press row 1, nudge within row 1's band (past threshold), release there.
        down(&mut h, center(1));
        mv(&mut h, center(1) + 6.0);
        h.advance(Duration::from_millis(60));
        up(&mut h, center(1) + 6.0);
        h.advance(Duration::from_millis(1));
        let g = TestSubscriber::install();
        h.advance(Duration::from_millis(300));
        let settled = max_abs_offset(g.subscriber());
        drop(g);

        let any_elevated = row_slot_ids(&h)
            .into_iter()
            .any(|s| elevation_of(&h, s) != 0);
        (items.get(), settled, any_elevated)
    });
    assert_eq!(
        result,
        strings(&["A", "B", "C", "D"]),
        "a self-drop (from==to) must not reorder"
    );
    assert!(
        settled < EPS,
        "the lifted row must ease back to rest; max residual {settled}"
    );
    assert!(!any_elevated, "no row may stay elevated after a self-drop");
}

// ═══════════════════════════════════════════════════════════════════════════
// (5) reduce-motion still reorders (the reorder cannot depend on the ease).
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3b × L7; kind=invariant-witness; mechanism=with the reduce-motion accessibility pref set, a full drag-reorder still lands [B,C,A,D] (Animated::animate_to snaps to target rather than easing) — pins that the reorder mutation is independent of the animation completing.
#[test]
fn reduce_motion_still_reorders() {
    let result = on_main(|| {
        set_reduce_motion_for_test(true);
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone(), true);
        down(&mut h, center(0));
        mv(&mut h, center(2));
        h.advance(Duration::from_millis(16));
        up(&mut h, center(2));
        h.advance(Duration::from_millis(16));
        let r = items.get();
        set_reduce_motion_for_test(false); // restore process-global for sibling tests
        r
    });
    assert_eq!(
        result,
        strings(&["B", "C", "A", "D"]),
        "reduce-motion must not change the reorder outcome (only the ease)"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (6) A row's slot WidgetId is STABLE across a reorder (keyed permutation).
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3b × L7; kind=mechanism-witness; mechanism=the moved row's ReorderRowSlot keeps the SAME WidgetId before and after a reorder (a pure for_each permutation, not a teardown+rebuild) — pins the slot-instance reuse the slot-owned Animated<f32> settle continuity depends on.
#[test]
fn slot_widget_id_stable_across_reorder() {
    on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone(), true);

        // Before: order [A,B,C,D] ⇒ ids[0]=A's slot.
        let ids_before = row_slot_ids(&h);
        let a_slot_before = ids_before[0];

        // Drag A(0) → row 2 ⇒ [B,C,A,D]; A is now at index 2.
        down(&mut h, center(0));
        mv(&mut h, center(2));
        h.advance(Duration::from_millis(120));
        up(&mut h, center(2));
        h.advance(Duration::from_millis(300));

        assert_eq!(
            items.get(),
            strings(&["B", "C", "A", "D"]),
            "precondition: the reorder landed [B,C,A,D]"
        );
        let ids_after = row_slot_ids(&h);
        let a_slot_after = ids_after[2]; // A is now index 2

        assert_eq!(
            a_slot_before, a_slot_after,
            "A's row slot must keep the SAME WidgetId across the reorder (keyed \
             for_each permutation, NOT a rebuild) — else the slot-owned Animated \
             offset would be discarded and the settle would snap"
        );
        // And the id SET is preserved (a permutation, no mints/removals).
        let mut b: Vec<u64> = ids_before.iter().map(|id| id.raw().get()).collect();
        let mut a: Vec<u64> = ids_after.iter().map(|id| id.raw().get()).collect();
        b.sort_unstable();
        a.sort_unstable();
        assert_eq!(
            b, a,
            "the reorder must be a pure permutation of the same slot ids"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (7) The COLUMN's own Phase 6.6 A-sizing (.width()/.height()) takes effect —
//     preserved through the v0.2 rewrite; distinct from the per-ROW sizing.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3b × L7; kind=invariant-witness; mechanism=reorderable_column(..).width(200).height(120) lays the COLUMN node out at 200x120 even though its ROWS are 300px wide — pins that the column-level Sizable/layout_style (Phase 6.6 A-sizing, re-added when v0.2 landed on origin/main) survives the v0.2 rewrite and is independent of the per-row ReorderRowSlot sizing.
#[test]
fn column_level_sizing_applies() {
    let (w, h_) = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        // ROWS are 300px wide; the COLUMN is pinned to 200x120 via its own
        // Sizing. Mount inside a Container (a FillContainer parent) so the
        // column's declared size is honored rather than root-stretched.
        let body = move || {
            WidgetApp::root(
                container().body(
                    reorderable_column(
                        items,
                        |s: &String| s.clone(),
                        |_s: &String| container().width(300.0),
                    )
                    .row_height(RH)
                    .width(200.0)
                    .height(120.0),
                ),
            )
        };
        let app = WidgetApp::new_once(body);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // root(container) -> child = the reorderable_column.
        let rt = harness.app().runtime(WindowId::MAIN).expect("rt");
        let root = rt.root().expect("root");
        let col = *children_of(rt, root).first().expect("column child");
        let b = harness.widget_bounds(col).expect("column bounds");
        (b.size.width, b.size.height)
    });
    assert!(
        (w - 200.0).abs() < 1.0,
        "the column's own .width(200) must size the COLUMN node to 200 (rows are \
         300 wide); got width {w}"
    );
    assert!(
        (h_ - 120.0).abs() < 1.0,
        "the column's own .height(120) must size the COLUMN node to 120; got {h_}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (8) ROBUSTNESS — an EXTERNAL list mutation mid-drag must not panic.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3b × L7; kind=boundary-witness; mechanism=removing an item from the backing Signal WHILE a drag is in flight, then continuing the move + dropping, must not panic and leaves the list at the shrunk length — pins that the live drive_over/on_drop index math (from.min(n-1), from<n && to<n guards, slots.get) stays total when the backing Vec changes under the drag.
#[test]
fn external_list_mutation_mid_drag_does_not_panic() {
    let result = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone(), true);

        // Pick up row 0, start dragging.
        down(&mut h, center(0));
        mv(&mut h, center(2));
        h.advance(Duration::from_millis(60));

        // EXTERNAL mutation mid-drag: drop the last item off the backing signal.
        items.update(|v| {
            v.pop();
        });
        h.advance(Duration::from_millis(60));

        // Continue the gesture + release — must not panic on the shrunk list.
        mv(&mut h, center(1));
        h.advance(Duration::from_millis(60));
        up(&mut h, center(1));
        h.advance(Duration::from_millis(300));

        items.get()
    });
    // The externally-removed D is gone; the surviving three items remain (in
    // whatever order the drop resolved) — the point is NO PANIC + shrunk length.
    assert_eq!(
        result.len(),
        3,
        "the external removal must stick and the drag must not resurrect it"
    );
    assert!(
        !result.contains(&"D".to_string()),
        "the externally-popped item D must not reappear; got {result:?}"
    );
    let mut sorted = result.clone();
    sorted.sort();
    assert_eq!(
        sorted,
        strings(&["A", "B", "C"]),
        "the surviving items must be exactly {{A,B,C}} (no duplication/loss); got {result:?}"
    );
}
