//! **Adversarial-conformance card F, cell 3 — `ReorderableColumn` × C2
//! (mid-drag source mutation) TOP-UP arm.**
//!
//! `behav_p3b_reorderable_column_drag_edges.rs` case 8 already pins that an
//! EXTERNAL `Signal<Vec<T>>` mutation mid-drag does not PANIC and the list ends
//! at the shrunk length. The census flags that cell as PARTIAL: "the documented
//! drag settle/cancel + slot-`Animated` continuity under a mid-drag remove is
//! unproven". THIS file extends the no-panic arm to the two unproven
//! post-conditions:
//!
//!   1. **Documented settle** — after the mid-drag remove + drop, every row
//!      eases back to REST (`widget::transform` `ty` → ~0) and NO row stays
//!      paint-elevated (the drop clears the picked signal). A drag that leaves a
//!      row stuck-offset or stuck-elevated after a mid-drag shrink is the defect.
//!   2. **Slot-`Animated` continuity for the survivors** — the SURVIVING rows keep
//!      their `ReorderRowSlot` `WidgetId`s across the mutation + reorder (a keyed
//!      `for_each` permutation, NOT a teardown-rebuild), so the slot-owned
//!      `Animated<f32>` offset the settle glide rides is not discarded. A fresh
//!      mint for a survivor would snap instead of glide.
//!
//! # Oracle
//!
//! WIDGETS.md §69 documents the steady-state bucket math + the `from == to`
//! no-op but says nothing about a mid-drag external shrink — so post-conditions
//! (1)/(2) are the MOST DEFENSIBLE coherent behavior (NO_SPEC characterization):
//! the settle terminal + keyed-`for_each` continuity that the widget's OWN
//! non-adversarial witnesses (`behav_p3b` cases 1/2/6) already establish must
//! ALSO hold when the backing `Vec` shrinks under the drag. Observables are the
//! real `widget::transform` `ty` op-stream + arena `paint_elevation()` +
//! `ReorderRowSlot` `WidgetId` identity (the `behav_p3b` idiom) — band-aid-immune.
//!
//! FRAMEDUMPS (owner-mandated visual evidence) are written to
//! `scratchpad/adversarial_framedumps/F/` at rest / mid-drag-adversity / settled.
//!
//! DO NOT weaken or `#[ignore]`.

#![forbid(unsafe_code)]
#![allow(clippy::type_complexity)]

use openapp_widgets::Styled;
use std::path::PathBuf;
use std::time::Duration;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_trace::{OwnedFieldValue, TestSubscriber};
use openapp_widget::{Runtime, Sizable, WidgetApp};
use openapp_widgets::{container, reorderable_column};

// ── on_main serializer (signals are main-thread-pinned; own worker, NEVER two
//    live HeadlessHarnesses cross-thread — the process-global signal thread pin). ──
use openapp_widgets_testkit::on_main;

const RH: f32 = 40.0;
const PRESS_X: f32 = 20.0;
const EPS: f64 = 0.75;

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn colors() -> Vec<Color> {
    vec![
        Color::from_rgba_u32(0xE1_4B_4B_FF),
        Color::from_rgba_u32(0xE0_8A_2E_FF),
        Color::from_rgba_u32(0x3F_A9_5A_FF),
        Color::from_rgba_u32(0x3B_6F_C4_FF),
        Color::from_rgba_u32(0x8A_53_C6_FF),
    ]
}

/// Mount a colored-row reorderable column as root (colors keyed by the row's
/// ordinal in the ORIGINAL list so the framedump reads legibly).
fn mount(items: Signal<Vec<String>>) -> HeadlessHarness<WidgetApp> {
    let body = move || {
        let cols = colors();
        WidgetApp::root(
            reorderable_column(
                items,
                |s: &String| s.clone(),
                move |s: &String| {
                    // "A".."E" → 0..4 for a stable per-item color.
                    let idx = s
                        .as_bytes()
                        .first()
                        .map(|b| (b - b'A') as usize)
                        .unwrap_or(0);
                    container()
                        .width(560.0)
                        .background(Paint::Solid(cols[idx % cols.len()]))
                        .corner_radius(8.0)
                },
            )
            .row_height(RH)
            .animated(true),
        )
    };
    let app = WidgetApp::new_once(body);
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 640.0,
            height: 400.0,
        };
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
fn max_abs_offset(sub: &TestSubscriber) -> f64 {
    transform_offsets(sub)
        .into_iter()
        .map(|(_, ty)| ty.abs())
        .fold(0.0_f64, f64::max)
}

fn framedump_dir() -> PathBuf {
    openapp_platform::headless::dump_dir("adversarial_framedumps/F")
}

// ═══════════════════════════════════════════════════════════════════════════
// TOP-UP (settle) — an external mid-drag remove, then continue + drop, must
// SETTLE every row to rest and leave NO row paint-elevated (not merely no-panic).
// Framedumps captured at rest / mid-drag-adversity / settled.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn external_remove_mid_drag_settles_to_rest_and_unelevates() {
    let (settled, any_elevated, len, dir) = on_main(|| {
        let dir = framedump_dir();
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone());

        // (framedump A) REST.
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        openapp_widgets_testkit::dump(&mut h, "adversarial_framedumps/F/F_reorder_1_rest")
            .expect("scenario dump");

        // Pick up row 0, start dragging down.
        down(&mut h, center(0));
        mv(&mut h, center(2));
        h.advance(Duration::from_millis(60));

        // ADVERSITY — external remove of the LAST item mid-drag (the case-8
        // condition), then let the animation clock advance.
        items.update(|v| {
            v.pop();
        });
        h.advance(Duration::from_millis(60));
        openapp_widgets_testkit::dump(
            &mut // (framedump B) MID-DRAG under the shrink — row lifted, gap open, D gone.
        h,
            "adversarial_framedumps/F/F_reorder_2_mid_drag_shrink",
        )
        .expect("scenario dump");

        // Continue the gesture + release onto a now-valid band; let it settle.
        mv(&mut h, center(1));
        h.advance(Duration::from_millis(60));
        up(&mut h, center(1));
        h.advance(Duration::from_millis(1));

        // Measure the SETTLE glide: the max residual per-row transform offset
        // after the settle window must decay to ~0 (documented settle).
        let g = TestSubscriber::install();
        h.advance(Duration::from_millis(400));
        let settled = max_abs_offset(g.subscriber());
        drop(g);

        openapp_widgets_testkit::dump(
            &mut // (framedump C) SETTLED.
        h,
            "adversarial_framedumps/F/F_reorder_3_settled",
        )
        .expect("scenario dump");

        let any_elevated = row_slot_ids(&h)
            .into_iter()
            .any(|s| elevation_of(&h, s) != 0);
        (settled, any_elevated, items.get().len(), dir)
    });

    assert_eq!(len, 3, "the external remove must stick (shrunk length 3)");
    assert!(
        settled < EPS,
        "TOP-UP: after a mid-drag remove + drop every row must EASE BACK TO REST \
         (documented settle) — max residual transform offset {settled} exceeds {EPS}"
    );
    assert!(
        !any_elevated,
        "TOP-UP: no row may stay paint-elevated after a mid-drag remove + drop \
         (the drop must clear the picked signal)"
    );
    eprintln!("card-F reorderable framedumps written to {}", dir.display());
}

// ═══════════════════════════════════════════════════════════════════════════
// TOP-UP (slot-Animated continuity) — the SURVIVING rows keep their slot
// WidgetIds across the mid-drag remove + reorder (keyed permutation, NOT a
// rebuild), so the slot-owned Animated<f32> the settle rides is not discarded.
// ═══════════════════════════════════════════════════════════════════════════
#[test]
fn surviving_slots_keep_ids_across_mid_drag_remove() {
    let (ids_before, ids_after, removed_present_after) = on_main(|| {
        let items = Signal::new(strings(&["A", "B", "C", "D"]));
        let mut h = mount(items.clone());

        // Slot ids BEFORE any interaction: [A,B,C,D] → 4 slots.
        let ids_before = row_slot_ids(&h);
        let d_slot = ids_before[3]; // D is the row we remove mid-drag.

        // Begin dragging row 0.
        down(&mut h, center(0));
        mv(&mut h, center(2));
        h.advance(Duration::from_millis(60));

        // ADVERSITY — remove the LAST item (D) mid-drag.
        items.update(|v| {
            v.pop();
        });
        h.advance(Duration::from_millis(60));

        // Continue + drop + settle.
        mv(&mut h, center(1));
        h.advance(Duration::from_millis(60));
        up(&mut h, center(1));
        h.advance(Duration::from_millis(300));

        let ids_after = row_slot_ids(&h);
        let removed_present_after = ids_after.contains(&d_slot);
        (ids_before, ids_after, removed_present_after)
    });

    // Exactly the 3 survivors remain.
    assert_eq!(
        ids_after.len(),
        3,
        "after the mid-drag remove exactly 3 row slots remain, got {}",
        ids_after.len()
    );
    // D's slot is gone (its item was removed).
    assert!(
        !removed_present_after,
        "the removed row D's slot WidgetId must be torn down (D left the list)"
    );
    // Every surviving slot id was present BEFORE the mutation — no survivor got a
    // fresh mint (that would discard its slot-owned Animated offset and snap the
    // settle instead of gliding). This is the keyed-for_each continuity.
    let before_set: std::collections::HashSet<u64> =
        ids_before.iter().map(|id| id.raw().get()).collect();
    for id in &ids_after {
        assert!(
            before_set.contains(&id.raw().get()),
            "surviving slot {id:?} must reuse its pre-mutation WidgetId (keyed \
             for_each permutation, NOT a rebuild) — a fresh mint discards the \
             slot-owned Animated<f32> the settle rides"
        );
    }
    // And the survivors are all distinct (a real permutation, no duplication).
    let after_set: std::collections::HashSet<u64> =
        ids_after.iter().map(|id| id.raw().get()).collect();
    assert_eq!(
        after_set.len(),
        ids_after.len(),
        "surviving slot ids must be distinct (no duplicated slot), got {ids_after:?}"
    );
}
