//! **P2 — `reorderable_column` drag-to-reorder behavioral witnesses.**
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHAT THIS BATTERY PROVES (behavioral; drives real dispatch + reorder)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `reorderable_column(items, key, view)` composes a `for_each` over a
//! `Signal<Vec<T>>` and registers its OWN `DragSource<usize>` +
//! `DropTarget<usize>` on the container id. A press on a descendant row leaf
//! must ORIGINATE a container-level drag (the P1 leaf→root drag-source walk —
//! this widget is a COMPOSED source whose hit leaf is never itself), and a drop
//! on another row's y-band must reorder the backing signal
//! (`remove(from) + insert(to)`, `to` = destination ROW index).
//!
//! Each test mounts a real `WidgetApp` through a `HeadlessHarness`, drives raw
//! `MouseDown → MouseMove(past the 4px threshold) → MouseUp` through the
//! PRODUCTION runtime dispatch path, and asserts the OBSERVABLE `items.get()`
//! after the drop (plus, for the composed-leaf arm, the `drag::start` trace
//! `source_id` == the container id while the press landed on a genuine
//! descendant). Not a return value / not a "closure ran" proxy.
//!
//! # RED at HEAD-with-P1-only
//!
//! Before `reorderable_column` exists these tests do not compile (the symbol is
//! absent) — the acknowledged RED-by-absence state. After the widget lands they
//! are GREEN.
//!
//! # AP#18 revert-replay
//!
//! The root-cause mutation is the `reorder` closure's `items.update(|v| { let
//! moved = v.remove(from); v.insert(to, moved); })` body in
//! `reorderable_column.rs`. Comment that `items.update(..)` call out (the drop
//! then resolves an index but mutates nothing) and the REORDER + INDEX-MATH arms
//! go RED (`items.get()` stays in its original order); restore it and they go
//! GREEN. DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use openapp_geo::{Point, WidgetId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{Runtime, Sizable, WidgetApp};
use openapp_widgets::{container, reorderable_column};

// ── `on_main` single-worker serializer (canonical template — signals are
//    main-thread-pinned, so every body runs on ONE worker thread to avoid the
//    thread-affinity flake task_7cb0d392). ─────────────────────────────────────

use openapp_widgets_testkit::on_main;

const ROW_HEIGHT: f32 = 28.0;
/// A comfortably-inside-a-row x that lands on the fixed-width row descendant
/// (the `view` produces a 300px-wide leaf), so hit-testing walks INTO a row.
const PRESS_X: f32 = 20.0;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Mount a `reorderable_column` over `items` with 300px-wide rows at
/// [`ROW_HEIGHT`]. The `view` is a fixed-WIDTH container so each row is a
/// genuinely-hittable DESCENDANT of the column (exercising the P1 ancestor
/// walk); the widget wraps it to the fixed HEIGHT internally.
fn mount(items: Signal<Vec<String>>) -> HeadlessHarness<WidgetApp> {
    let body = move || {
        WidgetApp::root(
            reorderable_column(
                items,
                |s: &String| s.clone(),
                |_s: &String| container().width(300.0),
            )
            .row_height(ROW_HEIGHT),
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
    // Mount + layout + reactive settle so `widget_bounds` is populated.
    {
        let __w606_frame_count: u64 = 2;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    harness
}

/// The column (root) id + its window-space origin — the origin the runtime
/// subtracts to make a press/drop position column-LOCAL.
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

/// Drive a full drag: press over `press_local` (column-local), move past the
/// 4px threshold to `release_local`, release there. Coordinates are given
/// column-LOCAL; the origin is added so the raw window events land right.
fn drag(harness: &mut HeadlessHarness<WidgetApp>, press_local: Point, release_local: Point) {
    let (_col, origin) = col_id_and_origin(harness);
    let press = Point::new(origin.x + press_local.x, origin.y + press_local.y);
    let release = Point::new(origin.x + release_local.x, origin.y + release_local.y);
    {
        let __w606_input_0 = &mut *(harness);
        let __w606_input_1 = press;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let p: Point = __w606_input_1;
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(harness);
        let __w606_input_1 = release;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let p: Point = __w606_input_1;
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: p,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    {
        let __w606_input_0 = &mut *(harness);
        let __w606_input_1 = release;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let p: Point = __w606_input_1;
        h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
    };
    // Settle the reorder-driven `for_each` rebuild (the permutation) so the full
    // reorder-then-rebuild path is exercised (and any panic surfaces).
    {
        let __w606_frame_count: u64 = 1;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
}

/// Column-local center y of row `i` (rows start at local y=0, uniform height).
fn row_center_y(i: usize) -> f32 {
    (i as f32 + 0.5) * ROW_HEIGHT
}

/// The deepest widget under `p` (window-space), walking `id`'s subtree by bounds
/// containment. Used to prove a press landed on a genuine DESCENDANT leaf.
fn deepest_at(
    harness: &HeadlessHarness<WidgetApp>,
    rt: &Runtime,
    id: WidgetId,
    p: Point,
) -> WidgetId {
    let mut kids = Vec::new();
    if let Some(w) = rt.arena().get(id) {
        w.children(&mut kids);
    }
    for k in kids {
        if let Some(b) = harness.widget_bounds(k) {
            if b.contains(p) {
                return deepest_at(harness, rt, k, p);
            }
        }
    }
    id
}

/// The `source_id` of the sole `drag::start` record (the runtime records it as
/// `pending.widget_id.raw().get()` ⇒ `U64`).
fn sole_drag_start_source_id(subscriber: &TestSubscriber) -> u64 {
    let starts = subscriber.find("drag::start", &[]);
    assert_eq!(
        starts.len(),
        1,
        "expected exactly one drag::start record; got {}",
        starts.len()
    );
    starts[0]
        .fields
        .iter()
        .find(|(k, _)| k == "source_id")
        .and_then(|(_, v)| match v {
            OwnedFieldValue::U64(n) => Some(*n),
            _ => None,
        })
        .expect("drag::start must carry a U64 source_id")
}

// ═══════════════════════════════════════════════════════════════════════════
// (a) REORDER REACHABILITY — drag row 0 onto row 2 ⇒ [B, C, A].
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P2 × L7; kind=mechanism-witness; mechanism=a full press→move→release drag of row 0 onto row 2's y-band reorders the backing Signal<Vec<T>> to [B,C,A] through the production runtime dispatch — pins that reorderable_column's composed DragSource+DropTarget wire an end-to-end reorder.
#[test]
fn reorder_drag_row0_onto_row2_gives_bca() {
    let result = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C"]));
        let mut harness = mount(items.clone());
        drag(
            &mut harness,
            Point::new(PRESS_X, row_center_y(0)),
            Point::new(PRESS_X, row_center_y(2)),
        );
        items.get()
    });
    assert_eq!(
        result,
        strings(&["B", "C", "A"]),
        "dragging A (row 0) onto row 2 must move_item(0,2) ⇒ [B,C,A]"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (b) INDEX MATH — drag row 2 onto row 0 ⇒ [C, A, B].
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P2 × L7; kind=mechanism-witness; mechanism=dragging row 2 onto row 0 reorders to [C,A,B] — pins the destination-ROW-index semantics (to = row index, NOT an off-by-one insertion slot).
#[test]
fn reorder_drag_row2_onto_row0_gives_cab() {
    let result = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C"]));
        let mut harness = mount(items.clone());
        drag(
            &mut harness,
            Point::new(PRESS_X, row_center_y(2)),
            Point::new(PRESS_X, row_center_y(0)),
        );
        items.get()
    });
    assert_eq!(
        result,
        strings(&["C", "A", "B"]),
        "dragging C (row 2) onto row 0 must move_item(2,0) ⇒ [C,A,B]"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (b') INDEX MATH — drop BELOW the last row clamps `to` to len-1 (no panic).
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P2 × L7; kind=boundary-witness; mechanism=releasing far BELOW the last row (a y whose raw bucket is >= len) clamps the destination to len-1 (moves to the last position) instead of panicking on an out-of-range Vec::insert — pins the [0,len-1] drop clamp.
#[test]
fn drop_below_last_row_clamps_to_len_minus_one() {
    let result = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C"]));
        let mut harness = mount(items.clone());
        // Press row 1 (B, from=1); release WAY below the last row — raw bucket
        // floor(500/28)=17, which MUST clamp to len-1=2, not panic on insert(17).
        drag(
            &mut harness,
            Point::new(PRESS_X, row_center_y(1)),
            Point::new(PRESS_X, 500.0),
        );
        items.get()
    });
    assert_eq!(
        result,
        strings(&["A", "C", "B"]),
        "dropping B (row 1) far below the last row must clamp to len-1=2 ⇒ move_item(1,2) ⇒ [A,C,B]"
    );
}

// ═══════════════════════════════════════════════════════════════════════════
// (c) SOURCE-THROUGH-COMPOSED-LEAF — the drag ORIGINATES from the container
//     even though the press lands on a descendant row leaf (P1 integration).
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P2 × L7; kind=mechanism-witness; mechanism=a press over a DESCENDANT row leaf originates a drag whose drag::start source_id is the CONTAINER (reorderable_column) id — pins that the composed source is reached via the P1 leaf→root drag-source walk (the hit leaf carries no drag-source registration).
#[test]
fn drag_originates_from_container_when_press_on_descendant_row() {
    on_main(|| {
        let guard = TestSubscriber::install();
        let subscriber = guard.subscriber();

        let items = Signal::new(strings(&["A", "B", "C"]));
        let mut harness = mount(items);
        let (col_id, origin) = col_id_and_origin(&harness);

        let press = Point::new(origin.x + PRESS_X, origin.y + row_center_y(0));

        // NON-VACUITY: the press must land on a genuine DESCENDANT of the column
        // (a `for_each` row wrapper), NOT the column itself — otherwise the
        // ancestor walk would be trivially satisfied.
        {
            let rt = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let leaf = deepest_at(&harness, rt, col_id, press);
            assert_ne!(
                leaf, col_id,
                "the press must land on a DESCENDANT row leaf (not the column \
                 itself) so the P1 leaf→root drag-source walk is genuinely \
                 exercised; got the column as the hit leaf"
            );
        }

        // Press over the descendant + move past the 4px threshold.
        {
            let __w606_input_0 = &mut harness;
            let __w606_input_1 = press;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        {
            let __w606_input_0 = &mut harness;
            let __w606_input_1 = Point::new(press.x, press.y + 40.0);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let p: Point = __w606_input_1;
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        assert_eq!(
            subscriber.count_events_named("drag::start"),
            1,
            "a press on a composed row descendant must ORIGINATE exactly one drag"
        );
        assert_eq!(
            sole_drag_start_source_id(subscriber),
            col_id.raw().get(),
            "the armed source must be the reorderable_column CONTAINER (its own \
             id), reached by the P1 leaf→root walk from the non-source descendant \
             leaf — NOT the leaf"
        );
    });
}

// ═══════════════════════════════════════════════════════════════════════════
// (d) NO-OP / DEGENERATE — self-drop leaves order unchanged; empty + 1-item
//     lists never panic.
// ═══════════════════════════════════════════════════════════════════════════

// SEAM-TEST-TAXONOMY: cell=P2 × L7; kind=boundary-witness; mechanism=dropping a row on ITSELF (from==to) leaves the backing signal unchanged and does not panic — pins the from==to no-op guard.
#[test]
fn self_drop_is_noop() {
    let result = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C"]));
        let mut harness = mount(items.clone());
        // Press row 1, release still within row 1 (past threshold via the move).
        drag(
            &mut harness,
            Point::new(PRESS_X, row_center_y(1)),
            Point::new(PRESS_X, row_center_y(1)),
        );
        items.get()
    });
    assert_eq!(
        result,
        strings(&["A", "B", "C"]),
        "dropping a row on itself (from==to) must leave the order unchanged"
    );
}

// SEAM-TEST-TAXONOMY: cell=P2 × L7; kind=boundary-witness; mechanism=a drag+drop over a 0-item and a 1-item reorderable_column never panics and leaves the (empty / single) list unchanged — pins the empty/len-1 degenerate guards (snapshot returns a usize, drop no-ops).
#[test]
fn empty_and_single_item_lists_never_panic() {
    let (empty_after, single_after) = on_main(|| {
        // Empty list: a drag+drop must not panic; list stays empty.
        let empty = Signal::new(Vec::<String>::new());
        let mut h0 = mount(empty.clone());
        drag(
            &mut h0,
            Point::new(PRESS_X, row_center_y(0)),
            Point::new(PRESS_X, 200.0),
        );
        let empty_after = empty.get();

        // Single-item list: drag row 0, drop far below — clamps to 0, from==to
        // no-op; must not panic.
        let single = Signal::new(strings(&["X"]));
        let mut h1 = mount(single.clone());
        drag(
            &mut h1,
            Point::new(PRESS_X, row_center_y(0)),
            Point::new(PRESS_X, 500.0),
        );
        let single_after = single.get();

        (empty_after, single_after)
    });
    assert!(
        empty_after.is_empty(),
        "an empty reorderable_column must survive a drag+drop unchanged (no panic)"
    );
    assert_eq!(
        single_after,
        strings(&["X"]),
        "a single-item reorderable_column must survive a drag+drop unchanged (no panic)"
    );
}
