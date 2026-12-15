//! **P3 — `reorderable_column` v0.2 drag-ANIMATION behavioral witnesses.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS BATTERY PROVES (behavioral; drives real dispatch + paint)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! v0.2 adds a native drag animation on top of the v0.1 reorder: the picked row
//! LIFTS (soft shadow + `paint_elevation` raise) and tracks the cursor 1:1 while
//! its neighbors slide to open an insertion gap, and on drop the moved row eases
//! into its final slot. All of it is driven from the container's erased
//! drop-target channel (`can_accept`/`on_drag_enter`/`on_drag_leave`) onto a
//! per-row `Animated<f32>` offset that each internal `ReorderRowSlot` applies as
//! a paint `transform()`.
//!
//! The observables are the runtime's own trace EVENTS captured through a
//! `TestSubscriber` while a real `WidgetApp` runs the production dispatch +
//! paint via `HeadlessHarness`:
//!   * `widget::transform` — one per non-identity paint transform, carrying the
//!     painted `widget` id + `ty` (the vertical offset). A row at rest
//!     (`offset == 0`) is IDENTITY and emits NONE.
//!   * `widget::paint` — one per painted widget, in paint order (the elevation
//!     witness reads the ORDER of the row slots).
//! `HeadlessHarness::advance(delta)` drives the animation clock deterministically.
//!
//! # AP#18 revert-replay
//!
//! Two independent mechanisms back these witnesses:
//!   1. The `AnimState::drive_over` call inside the erased `can_accept` closure
//!      (`reorderable_column.rs`) — comment it out and `picked_row_offset_*` /
//!      `neighbor_slides_*` / `offsets_reset_*` / cancel go RED (no offsets ever
//!      move); restore → GREEN.
//!   2. `ReorderRowSlot::paint_elevation` returning `1` while picked — force it
//!      to `0` and `picked_row_paints_above_neighbors` goes RED.
//! `animated_false_is_strict_noop` stays GREEN under BOTH reverts (it asserts the
//! ABSENCE of animation) — it pins the byte-identical v0.1 opt-out. DO NOT
//! delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use std::time::Duration;

use openapp_geo::{Point, WidgetId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{Runtime, Sizable, WidgetApp};
use openapp_widgets::{container, reorderable_column};

// ── `on_main` single-worker serializer (signals are main-thread-pinned). ──

use openapp_widgets_testkit::on_main;

const ROW_HEIGHT: f32 = 28.0;
const PRESS_X: f32 = 20.0;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Mount a `reorderable_column` over `items` (4 rows at [`ROW_HEIGHT`]).
/// `animated` toggles the v0.2 animation (default-on when `true`).
fn mount(items: Signal<Vec<String>>, animated: bool) -> HeadlessHarness<WidgetApp> {
    let body = move || {
        WidgetApp::root(
            reorderable_column(
                items,
                |s: &String| s.clone(),
                |_s: &String| container().width(300.0),
            )
            .row_height(ROW_HEIGHT)
            .animated(animated),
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
    harness
}

fn col_id_and_origin(harness: &HeadlessHarness<WidgetApp>) -> (WidgetId, Point) {
    let col_id = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root mounted");
    let bounds = harness.widget_bounds(col_id).expect("column bounds");
    (col_id, bounds.origin)
}

fn children_of(rt: &Runtime, id: WidgetId) -> Vec<WidgetId> {
    let mut v = Vec::new();
    if let Some(w) = rt.arena().get(id) {
        w.children(&mut v);
    }
    v
}

/// The per-row `ReorderRowSlot` ids in CURRENT `Vec` order: column → the single
/// composed `for_each` node → its row children. Read this BEFORE a reorder to map
/// trace `widget` ids back to row 0/1/2/3.
fn row_slot_ids(harness: &HeadlessHarness<WidgetApp>) -> Vec<WidgetId> {
    let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let (col, _) = col_id_and_origin(harness);
    let foreach = children_of(rt, col);
    let foreach = *foreach.first().expect("column has a for_each child");
    children_of(rt, foreach)
}

// ── raw event drivers (coordinates are column-LOCAL; origin added). ──

fn down_local(h: &mut HeadlessHarness<WidgetApp>, local: Point) {
    let (_c, o) = col_id_and_origin(h);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos: Point::new(o.x + local.x, o.y + local.y),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build(),
    );
}
fn move_local(h: &mut HeadlessHarness<WidgetApp>, local: Point) {
    let (_c, o) = col_id_and_origin(h);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(o.x + local.x, o.y + local.y),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}
fn up_local(h: &mut HeadlessHarness<WidgetApp>, local: Point) {
    let (_c, o) = col_id_and_origin(h);
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos: Point::new(o.x + local.x, o.y + local.y),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
}

fn row_center_y(i: usize) -> f32 {
    (i as f32 + 0.5) * ROW_HEIGHT
}

/// `(widget_id, ty)` for every `widget::transform` EVENT captured — the set of
/// non-identity vertical paint offsets this frame batch produced.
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

/// The LAST vertical offset recorded for `id` (the most recent `widget::transform`
/// this batch), or `0.0` if the widget emitted none (identity == at rest).
fn offset_of(sub: &TestSubscriber, id: WidgetId) -> f64 {
    transform_offsets(sub)
        .into_iter()
        .rfind(|(w, _)| *w == id.raw().get())
        .map(|(_, ty)| ty)
        .unwrap_or(0.0)
}

/// Ordered `widget_id`s from the `widget::paint` EVENTS (paint order).
fn paint_order(sub: &TestSubscriber) -> Vec<u64> {
    sub.find("widget::paint", &[])
        .into_iter()
        .filter_map(|rec| {
            rec.fields.iter().find_map(|(k, v)| match (k.as_str(), v) {
                ("widget_id", OwnedFieldValue::U64(n)) => Some(*n),
                _ => None,
            })
        })
        .collect()
}

fn paint_pos(order: &[u64], id: WidgetId) -> usize {
    order
        .iter()
        .position(|&n| n == id.raw().get())
        .unwrap_or_else(|| panic!("row slot {id:?} was not painted this frame"))
}

const EPS: f64 = 0.75;

// ═══════════════════════════════════════════════════════════════════════════
// (1) PICKED FOLLOW — the picked row's offset tracks the cursor 1:1 on `Over`.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3 × L7; kind=mechanism-witness; mechanism=after pressing row 0 and moving the cursor down 20px WITHIN row 0's band, the row-0 slot paints with a transform ty≈+20 (the picked row snaps to the cursor delta) while every other row stays at rest — pins the live can_accept→drive_over follow channel.
#[test]
fn picked_row_offset_tracks_cursor_on_over() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let sub = guard.subscriber();

        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut harness = mount(items, true);
        let slots = row_slot_ids(&harness);

        // Press near the TOP of row 0, then move down 20px — still inside row 0's
        // band (hover stays 0) so NO gap opens and the picked follow is isolated.
        down_local(&mut harness, Point::new(PRESS_X, 4.0));
        move_local(&mut harness, Point::new(PRESS_X, 24.0));
        harness.advance(Duration::from_millis(16));

        let picked = offset_of(sub, slots[0]);
        assert!(
            (picked - 20.0).abs() < EPS,
            "the picked row (row 0) must snap to the cursor delta ≈ +20; got ty={picked}"
        );
        // No gap yet — the other rows stay at rest.
        for (i, s) in slots.iter().enumerate().skip(1) {
            let off = offset_of(sub, *s);
            assert!(
                off.abs() < EPS,
                "row {i} must stay at rest while the cursor is inside row 0's band; got ty={off}"
            );
        }
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (2) GAP OPENS — neighbors between `from` and the hover row slide ∓one row.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3 × L7; kind=mechanism-witness; mechanism=dragging row 0 down to row 2's band slides rows 1 AND 2 UP by exactly one row_height (ty≈-28 each) to open the insertion gap at index 2, while row 3 stays put — pins the drive_over neighbor gap math + the EaseOut settle onto the target.
#[test]
fn neighbor_slides_to_open_gap_when_crossing_midpoint() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let sub = guard.subscriber();

        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut harness = mount(items, true);
        let slots = row_slot_ids(&harness);

        down_local(&mut harness, Point::new(PRESS_X, row_center_y(0)));
        move_local(&mut harness, Point::new(PRESS_X, row_center_y(2)));
        // Let the neighbor EaseOut settle onto its ±row_height target.
        harness.advance(Duration::from_millis(240));

        let n1 = offset_of(sub, slots[1]);
        let n2 = offset_of(sub, slots[2]);
        assert!(
            (n1 + ROW_HEIGHT as f64).abs() < EPS,
            "row 1 (between from=0 and hover=2) must slide UP one row (ty≈-28); got ty={n1}"
        );
        assert!(
            (n2 + ROW_HEIGHT as f64).abs() < EPS,
            "row 2 (== hover) must slide UP one row (ty≈-28); got ty={n2}"
        );
        let n3 = offset_of(sub, slots[3]);
        assert!(
            n3.abs() < EPS,
            "row 3 (past the hover) must stay at rest; got ty={n3}"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (3) Z-ELEVATION — the picked row paints AFTER (on top of) its neighbors.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3 × L7; kind=mechanism-witness; mechanism=while dragging row 0, its slot's widget::paint EVENT lands LAST among the four row slots in paint order (composites over the rows it crosses) via paint_elevation — pins the drag-lift z-raise through the framework paint_subtree stable sort.
#[test]
fn picked_row_paints_above_neighbors() {
    on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut harness = mount(items, true);
        let slots = row_slot_ids(&harness);

        // Pick up row 0 and drag it over row 1 (still in flight — no drop).
        down_local(&mut harness, Point::new(PRESS_X, row_center_y(0)));
        move_local(&mut harness, Point::new(PRESS_X, row_center_y(1)));
        // Observe ONLY the drag frame's paint order (a fresh subscriber, so the
        // mount frames — where `picked` was None and rows painted in declaration
        // order — do not pollute the ordering).
        let guard = TestSubscriber::install();
        let sub = guard.subscriber();
        harness.advance(Duration::from_millis(16));

        let order = paint_order(sub);
        let picked_pos = paint_pos(&order, slots[0]);
        for (i, s) in slots.iter().enumerate().skip(1) {
            assert!(
                picked_pos > paint_pos(&order, *s),
                "the picked row 0 must paint AFTER row {i} (composites on top); \
                 picked_pos={picked_pos}, row{i}_pos={}",
                paint_pos(&order, *s)
            );
        }
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (4) SETTLE + RESET — after the drop the moved row eases in and ALL offsets
//     return to rest (0), and the reorder landed.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3 × L7; kind=mechanism-witness; mechanism=a full press→drag→release of row 0 onto row 2 reorders to [B,C,A,D] AND, after the settle glide completes, every row slot is back at IDENTITY (no widget::transform events) — pins the on_drop reorder + settle-rebase + full offset reset.
#[test]
fn settle_glides_then_all_offsets_reset_after_drop() {
    let (result, settled_offsets) = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut harness = mount(items.clone(), true);

        // Press row 0, drag to an OFF-CENTRE point inside row 2 (so the settle
        // has a non-zero residual to glide away), release there.
        down_local(&mut harness, Point::new(PRESS_X, row_center_y(0)));
        move_local(&mut harness, Point::new(PRESS_X, 63.0));
        up_local(&mut harness, Point::new(PRESS_X, 63.0));

        // Flush the reorder-driven `for_each` permutation (one small step).
        harness.advance(Duration::from_millis(1));

        // NOW observe the FINAL settled frame only.
        let guard = TestSubscriber::install();
        let sub = guard.subscriber();
        harness.advance(Duration::from_millis(300));

        let max_off = transform_offsets(sub)
            .into_iter()
            .map(|(_, ty)| ty.abs())
            .fold(0.0_f64, f64::max);
        (items.get(), max_off)
    });

    assert_eq!(
        result,
        strings(&["B", "C", "A", "D"]),
        "dragging A (row 0) onto row 2 must reorder to [B,C,A,D]"
    );
    assert!(
        settled_offsets < EPS,
        "after the settle glide completes every row must be back at rest \
         (identity, no transform); largest residual offset was {settled_offsets}"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (5) OPT-OUT — `.animated(false)` is a strict behavioral no-op: NO transform
//     ever, NO `ReorderRowSlot` in the tree, and the v0.1 reorder still lands.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3 × L7; kind=invariant-witness; mechanism=with .animated(false) a full drag-reorder produces ZERO widget::transform events and paints NO ReorderRowSlot yet still reorders to [B,C,A,D] — pins that the opt-out is byte-identical to the v0.1 snap (no per-row transform slot, every anim hook early-returns).
#[test]
fn animated_false_is_strict_noop() {
    let (result, transform_count, painted_a_slot) = on_main(|| {
        let guard = TestSubscriber::install();
        let sub = guard.subscriber();

        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut harness = mount(items.clone(), false);

        down_local(&mut harness, Point::new(PRESS_X, row_center_y(0)));
        move_local(&mut harness, Point::new(PRESS_X, row_center_y(2)));
        harness.advance(Duration::from_millis(240));
        up_local(&mut harness, Point::new(PRESS_X, row_center_y(2)));
        harness.advance(Duration::from_millis(240));

        let transform_count = sub.count_events_named("widget::transform");
        // No `ReorderRowSlot` should ever be constructed/painted on the opt-out
        // path (the row wrapper is the plain v0.1 container).
        let painted_a_slot = sub.find("widget::paint", &[]).into_iter().any(|rec| {
            rec.fields.iter().any(|(k, v)| {
                k == "type_name" && matches!(v, OwnedFieldValue::Str(s) if s == "ReorderRowSlot")
            })
        });
        (items.get(), transform_count, painted_a_slot)
    });

    assert_eq!(
        transform_count, 0,
        ".animated(false) must emit ZERO paint transforms across a full drag"
    );
    assert!(
        !painted_a_slot,
        ".animated(false) must NOT build a ReorderRowSlot (byte-identical v0.1 tree)"
    );
    assert_eq!(
        result,
        strings(&["B", "C", "A", "D"]),
        ".animated(false) must still reorder on drop (the v0.1 snap)"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (6) CANCEL — releasing OUTSIDE the column collapses every offset back to rest
//     and mutates NOTHING.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P3 × L7; kind=mechanism-witness; mechanism=after lifting row 0 and opening a gap, RELEASING far outside the column (no drop target) leaves the backing list UNCHANGED and eases every row back to rest (no residual transform) via on_drag_leave collapse — pins the cancel/terminal path (no on_drop, no mutation).
#[test]
fn cancel_release_outside_restores_rest_and_does_not_mutate() {
    let (mid_drag_lifted, after_cancel_max_off, result) = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut harness = mount(items.clone(), true);
        let slots = row_slot_ids(&harness);

        // Lift row 0 + open a gap.
        down_local(&mut harness, Point::new(PRESS_X, row_center_y(0)));
        move_local(&mut harness, Point::new(PRESS_X, row_center_y(2)));
        let g1 = TestSubscriber::install();
        harness.advance(Duration::from_millis(240));
        let mid_drag_lifted = offset_of(g1.subscriber(), slots[0]).abs();
        drop(g1);

        // Release FAR to the right — outside the column, so no drop target
        // resolves (no on_drop); only the terminal on_drag_leave collapse fires.
        up_local(&mut harness, Point::new(5000.0, row_center_y(2)));

        let g2 = TestSubscriber::install();
        harness.advance(Duration::from_millis(300));
        let after = transform_offsets(g2.subscriber())
            .into_iter()
            .map(|(_, ty)| ty.abs())
            .fold(0.0_f64, f64::max);
        drop(g2);

        (mid_drag_lifted, after, items.get())
    });

    assert!(
        mid_drag_lifted > 1.0,
        "sanity: the picked row must actually be lifted mid-drag before the \
         cancel (got offset {mid_drag_lifted})"
    );
    assert!(
        after_cancel_max_off < EPS,
        "releasing outside the column must ease every row back to rest; largest \
         residual offset was {after_cancel_max_off}"
    );
    assert_eq!(
        result,
        strings(&["A", "B", "C", "D"]),
        "a cancel (release outside) must NOT reorder the backing list"
    );
}
