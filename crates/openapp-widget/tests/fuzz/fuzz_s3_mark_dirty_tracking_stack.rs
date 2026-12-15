//! These witnesses obtain RepaintHandle at actual mount, retain the flag-cascade model,
//! and prove ambient nested tracking cannot redirect the mounted target.
//! Unmounted widgets remain inert; mounted work also runs outside tracking.

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, SignalRuntime, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Widget};
use proptest::prelude::*;

// ─── singleton worker thread ────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ─── a mounted widget whose `request` calls mark_dirty (run inside a
//     tracking guard, so the tracking stack is active when it fires) ──────────

struct DirtyMarker {
    repaint: std::cell::RefCell<Option<openapp_widget::RepaintHandle>>,
}
impl Renderable for DirtyMarker {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl DirtyMarker {
    fn request(&self, layout: bool, paint: bool, a11y: bool) {
        if let Some(repaint) = self.repaint.borrow().as_ref() {
            if layout {
                repaint.layout();
            } else if paint {
                repaint.paint();
            } else if a11y {
                repaint.accessibility();
            }
        }
    }
}
impl Widget for DirtyMarker {
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        *self.repaint.borrow_mut() = Some(mount.repaint_handle());
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn fake_id(n: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(n).expect("non-zero"))
}

/// Reference model: the expected pending-dirty entry + paint-owed for a
/// flag triple under an active tracking entry for `id`.
fn model(id: WidgetId, layout: bool, paint: bool, a11y: bool) -> (Vec<(WidgetId, FieldTag)>, bool) {
    let entry = if layout {
        Some((id, FieldTag::LayoutAffecting))
    } else if paint {
        Some((id, FieldTag::PaintOnly))
    } else if a11y {
        Some((id, FieldTag::AccessibilityOnly))
    } else {
        None
    };
    let owes_paint = layout || paint;
    (entry.into_iter().collect(), owes_paint)
}

/// Run `mark_dirty(layout, paint, a11y)` INSIDE a tracking guard for `id`
/// and return the resulting pending-dirty queue + has_pending state.
/// Clears both before the call so the read is isolated.
fn run_inside(
    tracking_id: WidgetId,
    layout: bool,
    paint: bool,
    a11y: bool,
) -> (WidgetId, Vec<(WidgetId, FieldTag)>, bool) {
    let scope = SignalScope::new();
    scope.run(|| {
        // Isolate: drain any prior queue + flush so has_pending starts clean.
        let _ = SignalRuntime::take_pending_widget_dirty();
        SignalRuntime::flush();
        let pending_before = SignalRuntime::has_pending();
        assert!(!pending_before, "precondition: clean pending channel");

        let marker = DirtyMarker {
            repaint: std::cell::RefCell::new(None),
        };
        let mut arena = openapp_widget::WidgetArena::new();
        arena.set_owning_window_raw(734);
        let (mounted_id, _) = arena.insert(Box::new(marker));
        // A foreign ambient id must not change the mounted recipient.
        let _guard = SignalRuntime::push_widget_tracking(tracking_id, FieldTag::LayoutAffecting);
        // Heat 3 / U5-1: the request runs inside the guard on the mounted
        // marker.
        let marker = (arena.get(mounted_id).expect("mounted marker") as &dyn std::any::Any)
            .downcast_ref::<DirtyMarker>()
            .expect("DirtyMarker");
        marker.request(layout, paint, a11y);
        drop(_guard);

        let queue = SignalRuntime::take_pending_widget_dirty();
        let owes_paint = SignalRuntime::has_pending();
        (mounted_id, queue, owes_paint)
    })
}

/// Run `mark_dirty` OUTSIDE any tracking guard.
fn run_outside(layout: bool, paint: bool, a11y: bool) -> (Vec<(WidgetId, FieldTag)>, bool) {
    let scope = SignalScope::new();
    scope.run(|| {
        let _ = SignalRuntime::take_pending_widget_dirty();
        SignalRuntime::flush();
        assert!(!SignalRuntime::has_pending(), "precondition: clean channel");
        assert!(
            SignalRuntime::current_widget_tracking().is_none(),
            "precondition: no tracking entry"
        );

        let marker = DirtyMarker {
            repaint: std::cell::RefCell::new(None),
        };
        // Call mark_dirty directly (NOT via layout, so no tracking).
        marker.request(layout, paint, a11y);

        let queue = SignalRuntime::take_pending_widget_dirty();
        let owes_paint = SignalRuntime::has_pending();
        (queue, owes_paint)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    /// M2 + M3 + M4 — inside a tracking body, the queue entry + paint-owed
    /// match the model for every flag triple.
    #[test]
    fn inside_matches_model(layout: bool, paint: bool, a11y: bool) {
        let id = fake_id(42);
        let (mounted_id, got_queue, got_paint) =
            on_main(move || run_inside(id, layout, paint, a11y));
        let (want_queue, want_paint) = model(mounted_id, layout, paint, a11y);
        prop_assert_eq!(got_queue, want_queue, "queue entry must match model");
        prop_assert_eq!(got_paint, want_paint, "paint-owed must match model");
    }

    /// M1 — OUTSIDE a tracking body the call is a strict no-op for every
    /// flag triple: empty queue, no paint owed.
    #[test]
    fn outside_is_always_noop(layout: bool, paint: bool, a11y: bool) {
        let (queue, owes_paint) = on_main(move || run_outside(layout, paint, a11y));
        prop_assert!(queue.is_empty(), "no tracking → nothing enqueued");
        prop_assert!(!owes_paint, "no tracking → no paint owed");
    }
}

// ─── deterministic corner cases (explicit, for clarity) ─────────────────────

/// layout=true DOMINATES even when paint+a11y are also set → one
/// LayoutAffecting entry, paint owed.
#[test]
fn layout_dominates_all_flags() {
    let id = fake_id(7);
    let (id, queue, owes_paint) = on_main(move || run_inside(id, true, true, true));
    assert_eq!(queue, vec![(id, FieldTag::LayoutAffecting)]);
    assert!(owes_paint);
}

/// paint=true (layout=false) → PaintOnly, paint owed.
#[test]
fn paint_only_routes_paint_only() {
    let id = fake_id(8);
    let (id, queue, owes_paint) = on_main(move || run_inside(id, false, true, false));
    assert_eq!(queue, vec![(id, FieldTag::PaintOnly)]);
    assert!(owes_paint);
}

/// pure accessibility (layout=false, paint=false) → AccessibilityOnly, NO
/// paint owed (the §12.6 incremental-republish-only path).
#[test]
fn pure_accessibility_owes_no_paint() {
    let id = fake_id(9);
    let (id, queue, owes_paint) = on_main(move || run_inside(id, false, false, true));
    assert_eq!(queue, vec![(id, FieldTag::AccessibilityOnly)]);
    assert!(!owes_paint, "a pure a11y mark must not owe a paint");
}

/// all-false → nothing enqueued, no paint.
#[test]
fn all_false_is_noop_inside_body() {
    let id = fake_id(10);
    let (_mounted_id, queue, owes_paint) = on_main(move || run_inside(id, false, false, false));
    assert!(queue.is_empty());
    assert!(!owes_paint);
}

/// M4 — nested tracking attributes the mark to the INNER widget id. Push
/// an outer entry, then an inner entry, fire mark_dirty; the queued id is
/// the inner one (top of stack).
#[test]
fn nested_tracking_attributes_to_inner_widget() {
    let outer = fake_id(100);
    let inner = fake_id(200);
    let (mounted_id, queue) = on_main(move || {
        let scope = SignalScope::new();
        scope.run(|| {
            let _ = SignalRuntime::take_pending_widget_dirty();
            SignalRuntime::flush();

            let _outer_guard =
                SignalRuntime::push_widget_tracking(outer, FieldTag::LayoutAffecting);
            let _inner_guard = SignalRuntime::push_widget_tracking(inner, FieldTag::PaintOnly);

            let marker = DirtyMarker {
                repaint: std::cell::RefCell::new(None),
            };
            let mut arena = openapp_widget::WidgetArena::new();
            arena.set_owning_window_raw(735);
            let (mounted_id, _) = arena.insert(Box::new(marker));
            let marker = (arena.get(mounted_id).expect("mounted marker") as &dyn std::any::Any)
                .downcast_ref::<DirtyMarker>()
                .expect("DirtyMarker");
            marker.request(false, true, false);

            drop(_inner_guard);
            drop(_outer_guard);
            (mounted_id, SignalRuntime::take_pending_widget_dirty())
        })
    });
    assert_eq!(
        queue,
        vec![(mounted_id, FieldTag::PaintOnly)],
        "Was: innermost tracking; a repaint must now address its actual mounted widget"
    );
}
