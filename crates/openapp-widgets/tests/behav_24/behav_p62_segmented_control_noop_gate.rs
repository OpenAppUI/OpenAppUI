//! REGRESSION witness — segmented_control-1: re-selecting the
//! already-selected segment must be a NO-OP (the RadioGroup §6 convention).
//!
//! # Defect (pre-fix)
//!
//! Both interaction paths —
//! [`SegmentedControl::select_for_test`] and the production
//! `Widget::handle` (`MouseUp`) — unconditionally called
//! `self.selected.set(new_val)` then `cb(&new_val)` with NO
//! `if current == new_val { return }` guard. The plain `Signal::set`
//! path does NOT memoize (`set_write` always `enqueue_write` +
//! `propagate_signal_write_to_widget_dirty`), so re-tapping the
//! CURRENTLY-selected segment:
//!
//!   (a) re-fired the user's `on_change` handler with the unchanged value
//!       (duplicate side-effects), and
//!   (b) re-enqueued a per-widget paint-dirty (one wasted repaint frame).
//!
//! The sibling `RadioGroup::select` (`radio.rs:300-306`) gates this with
//! `if self.selected.peek() == opt.value { return; }` and documents it as
//! "the §6 convention" — SegmentedControl diverged from it.
//!
//! # Band-aid-immune observables
//!
//!  * **(A) `on_change` count** — an effectful `on_change` handler bumps a
//!    counter. After painting with `sel == 0`, re-selecting segment 0 `N`
//!    times (via `select_for_test` AND the production `MouseUp` dispatch)
//!    must leave the counter at `0`. A real change (segment 1) bumps it to
//!    exactly `1`, and re-tapping the NEW current (1) is again a no-op.
//!
//!  * **(B) per-widget paint-dirty** — under the exact `(widget_id,
//!    PaintOnly)` tracking entry `paint_subtree` pushes, a quiescent paint
//!    establishes the `selected` subscriber; the dirty queue is then
//!    drained + flushed; re-selecting the CURRENT segment must enqueue
//!    NOTHING for this widget (the signal is never written). A real change
//!    DOES enqueue it (so the queue check is meaningful, not a dead probe).
//!
//! # AP#18 REVERT-REPLAY
//!
//! Removing either no-op gate (`select_for_test` at mod.rs / the `handle`
//! `MouseUp` arm) re-REDs: the `on_change` counter climbs on every
//! redundant tap and the per-widget dirty queue carries a spurious
//! `(widget_id, PaintOnly)` entry after a same-value re-select. Do NOT
//! delete, `#[ignore]`, weaken, or invert these assertions.
//!
//! Run (single named target only — never the whole-crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=/tmp/p62-target
//! cargo test -p openapp-widgets --features __test-support \
//!     --test behav_p62_segmented_control_noop_gate
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};
use openapp_widget::{Runtime, WidgetArena};
use openapp_widgets::{segmented_control, SegmentedControl};

// ── Singleton main-thread worker (signal thread-affinity, P1.1) ───────

use openapp_widgets_testkit::on_main;

const BOUNDS: openapp_geo::space::Rect<openapp_geo::space::Committed> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 240.0,
        height: 28.0,
    },
};

// Synthetic widget id matching the production `paint_subtree` shape.
fn paint_widget_id() -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(9182).unwrap())
}

/// Drive `SegmentedControl::paint` under a `(widget_id, PaintOnly)` tracking
/// entry — the exact shape `paint_subtree` produces — so the `selected`
/// `.get()` read attributes a subscription edge to `widget_id`.
fn paint_under_tracking(ctrl: &SegmentedControl<i32>, widget_id: WidgetId) {
    crate::common::refresh_widget_geometry(ctrl, BOUNDS);
    let _guard = SignalRuntime::push_widget_tracking(widget_id, FieldTag::PaintOnly);
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let mut painter = MockPainter::new();
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter as &mut dyn Painter,
        &theme,
        1.0,
        widget_id,
        &arena,
    );
    openapp_widgets_testkit::paint_node(&mut ctx, ctrl, BOUNDS);
}

fn woke(wid: WidgetId) -> bool {
    SignalRuntime::peek_pending_widget_dirty()
        .iter()
        .any(|&(id, tag)| id == wid && tag == FieldTag::PaintOnly)
}

// ─────────────────────────────────────────────────────────────────────────
// (A1) `select_for_test`: re-selecting the CURRENT segment fires no
//      on_change and enqueues no per-widget paint-dirty; a real change does.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn select_for_test_reselect_current_is_a_noop() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let selected: Signal<i32> = Signal::new(0);
            // Owner ruling #1: count the bound Signal's writes with an effect
            // (there is no `on_change`); flush before each count assertion.
            let (fires, _watch) = openapp_widgets_testkit::count_changes(&selected);
            let ctrl: SegmentedControl<i32> = segmented_control(selected.clone())
                .segment(0, "All")
                .segment(1, "Active")
                .segment(2, "Done");

            let wid = paint_widget_id();
            // Establish the paint-side `selected` subscriber.
            paint_under_tracking(&ctrl, wid);
            SignalRuntime::clear_pending_widget_dirty();
            SignalRuntime::flush();

            // Re-select the ALREADY-selected segment 0, five times.
            for _ in 0..5 {
                ctrl.select_for_test(0);
                openapp_signals::SignalRuntime::flush();
            }
            SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                0,
                "segmented_control-1: re-selecting the already-selected segment \
                 (0) must NOT fire on_change. Got {} fire(s). Pre-fix \
                 `select_for_test` unconditionally `self.selected.set(..)` + \
                 `cb(..)` with no `peek() == new` no-op gate. AP#18: \
                 remove the gate → this RE-REDs.",
                fires.get()
            );
            assert!(
                !woke(wid),
                "segmented_control-1: re-selecting the current segment must NOT \
                 enqueue a per-widget paint-dirty (the signal is never written). \
                 Queue = {:?}",
                SignalRuntime::peek_pending_widget_dirty()
            );

            // A REAL change DOES fire + enqueue (so the no-op assertions above
            // are meaningful, not a dead probe).
            ctrl.select_for_test(1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "a genuine selection change (0 → 1) fires on_change exactly once"
            );
            assert!(
                woke(wid),
                "a genuine selection change enqueues the per-widget paint-dirty"
            );
            assert_eq!(selected.peek(), 1, "the bound signal reflects the change");

            // Re-tapping the NEW current (1) is again a no-op.
            SignalRuntime::clear_pending_widget_dirty();
            SignalRuntime::flush();
            ctrl.select_for_test(1);
            openapp_signals::SignalRuntime::flush();
            assert_eq!(
                fires.get(),
                1,
                "re-selecting the new current segment (1) is again a no-op — \
                 on_change stays at 1"
            );
            assert!(
                !woke(wid),
                "re-selecting the new current segment (1) enqueues no paint-dirty"
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (A2) production `Widget::handle` (MouseUp) path: clicking the
//      already-selected segment through the REAL three-phase runtime
//      dispatch fires no on_change and writes nothing.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn mouseup_click_on_current_segment_is_a_noop() {
    on_main(|| {
        let runtime_seed = NonZeroU64::new(4242).unwrap();
        let mut runtime = Runtime::new(WindowId::from_raw(runtime_seed));

        let (ctrl, selected, fires, _watch) = runtime.scope_run(|| {
            let selected: Signal<i32> = Signal::new(0);
            let (fires, watch) = openapp_widgets_testkit::count_changes(&selected);
            let ctrl: SegmentedControl<i32> = segmented_control(selected.clone())
                .segment(0, "All")
                .segment(1, "Active")
                .segment(2, "Done");
            (ctrl, selected, fires, watch)
        });
        let (id, _h) = runtime.insert_dyn_scoped(Box::new(ctrl));
        runtime.set_root(id);
        runtime.layout(Size {
            width: 240.0,
            height: 28.0,
        });
        // Paint to populate `cached_bounds` + `segment_rects` (hit-test reads
        // them). `selected == 0` so segment 0 is current.
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter as &mut dyn Painter);

        // Click squarely inside segment 0 (current). seg_width = 240/3 = 80,
        // so x ∈ [0, 80) is segment 0; pick x = 40, y = 14.
        let p = openapp_geo::space::Point::new(40.0, 14.0);
        let click = |rt: &mut Runtime| {
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            openapp_signals::SignalRuntime::flush();
        };

        // Three redundant clicks on the already-selected segment 0.
        for _ in 0..3 {
            click(&mut runtime);
        }
        assert_eq!(
            fires.get(),
            0,
            "segmented_control-1: clicking the already-selected segment via the \
             production MouseUp path must NOT fire on_change. Got {} fire(s). \
             Pre-fix the `handle` MouseUp arm `self.selected.set(..)` + `cb(..)` \
             unconditionally. AP#18: remove the gate → this RE-REDs.",
            fires.get()
        );
        assert_eq!(
            selected.peek(),
            0,
            "the bound signal stays 0 after redundant clicks on segment 0"
        );

        // A click on a DIFFERENT segment DOES select it (so the no-op
        // assertion is meaningful). Segment 2 is x ∈ [160, 240); pick x = 200.
        let p2 = openapp_geo::space::Point::new(200.0, 14.0);
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: p2,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p2,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        let _ = runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p2,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            fires.get(),
            1,
            "a click on a DIFFERENT segment (2) fires on_change exactly once"
        );
        assert_eq!(
            selected.peek(),
            2,
            "the bound signal reflects the new click"
        );
    });
}
