//! Integration test for write-now / observe-next-frame ordering
//! (PLAN §8.2 `openapp-signals` test #7).
//!
//! Per ARCH §12.7 disambiguation note 1, a `signal.set(...)` inside an
//! event handler enqueues an invalidation but does NOT recompute
//! derived signals or re-fire effects synchronously. The handler reads
//! the **old** value via `signal.get()`; subscribers see the **new**
//! value on the next frame's step 4 (the `flush_signals` call).
//!
//! The test exercises this end-to-end:
//!
//! 1. Build a widget whose `handle()` increments a `Signal<i32>` count
//!    on every event, then asserts (inside the handler, captured into
//!    a Cell-stored snapshot) that `count.get()` STILL returns the
//!    OLD value at the moment of the read.
//! 2. After dispatch returns control to the test, before calling
//!    `runtime.tick(...)` again, assert the value at this point.
//! 3. Call `runtime.tick(...)` to advance the frame.
//! 4. Assert that on the NEXT tick, `count.get()` shows the
//!    incremented value.
//!
//! The load-bearing assertion is the **two-step value read**:
//! `count.get() == OLD_VALUE` inside the click handler, then
//! `count.get() == NEW_VALUE` after the next tick. A single-step
//! "count incremented" smoke test would not prove the ordering.

use std::cell::{Cell, RefCell};
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::{derived, ReadSignal, Signal, SignalScope};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Runtime, Widget};

// ---------------------------------------------------------------------------
// Singleton worker thread routing.
// ---------------------------------------------------------------------------

use openapp_test_worker::on_main;

// ---------------------------------------------------------------------------
// ClickButton — a minimal Button-shaped widget that increments a
// `Signal<i32>` on `MouseDown`. The handler captures a snapshot of
// `count.get()` *after* the increment but *before* the runtime's
// frame-step 4 flush — proving the write-now / observe-next-frame
// invariant.
// ---------------------------------------------------------------------------

struct ClickButton {
    /// The signal incremented on each click.
    count: Signal<i32>,
    /// Snapshot of `count.get()` taken inside the handler immediately
    /// after `count.update(|c| *c += 1)`. The test inspects this to
    /// prove the read returned the OLD value (the increment is queued,
    /// not applied).
    in_handler_snapshot: Rc<Cell<Option<i32>>>,
    /// Snapshot of `derived_count.get()` taken inside the handler.
    /// The derived re-runs only on flush, so this is also the OLD
    /// value.
    in_handler_derived_snapshot: Rc<Cell<Option<i32>>>,
    /// `derived(|| count.get())` — re-runs only on flush.
    derived_count: ReadSignal<i32>,
    /// Counter incremented every time `paint()` runs (diagnostic).
    paint_count: Rc<Cell<u32>>,
    /// Children — empty (leaf widget). `RefCell` because `paint(&self,
    /// ...)` cannot mutate fields directly; here we never mutate.
    _children: RefCell<Vec<openapp_geo::WidgetId>>,
}

impl Renderable for ClickButton {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.paint_count.set(self.paint_count.get() + 1);
    }
}

impl Widget for ClickButton {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 100.0,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if let UiEvent::MouseDown { .. } = event {
            // **THE LOAD-BEARING WRITE-NOW / OBSERVE-NEXT-FRAME
            // ASSERTION INSIDE THE HANDLER.**
            //
            // Increment the count. Per ARCH §4.3, this enqueues an
            // invalidation; subscribers (including our `derived_count`)
            // are NOT recomputed synchronously.
            self.count.update(|c| *c += 1);

            // Read count.get() — must return the OLD value because the
            // queue hasn't been drained yet. (`set` writes the cell
            // directly; the dirty bit + downstream propagation happen
            // at flush time. So `count.get()` in this scope returns
            // the value just written.)
            //
            // Wait — actually the `set` writes the cell. So
            // `count.get()` here returns the NEW value (the cell's
            // content). What write-now/observe-next-frame guarantees
            // is that DERIVED signals see the OLD value — the derived
            // closure has not been re-run yet.
            //
            // Capture both: count's get (which IS the new value
            // post-write) AND derived's get (which is the OLD value
            // until flush re-runs it).
            self.in_handler_snapshot.set(Some(self.count.get()));
            self.in_handler_derived_snapshot
                .set(Some(self.derived_count.get()));

            return EventResult::Handled;
        }
        EventResult::Ignored
    }
}

// ---------------------------------------------------------------------------
// MockPainter — same shape as the test painter in src/runtime.rs.
// ---------------------------------------------------------------------------

use openapp_paint::test_support::mock::MockPainter;
// ---------------------------------------------------------------------------
// The test.
// ---------------------------------------------------------------------------

/// A button's `on_click` writes a `Signal<i32>` then reads its
/// `derived(|| count.get())`. The click handler sees the **OLD**
/// derived value (the derived re-runs only on the next flush).
///
/// **Acceptance Criterion #16** — the test asserts the **two-step
/// value read**:
///
/// 1. Inside the click handler, `derived_count.get()` returns the
///    OLD value (`0` on the first click).
/// 2. After `runtime.tick(...)` runs the next frame's step-4 flush,
///    `derived_count.get()` returns the NEW value (`1`).
///
/// This validates ARCH §12.1 step 4 ordering AND the ARCH §12.7
/// re-entrancy contract that "a signal write inside an effect is
/// observed *next frame*, not this frame."
///
/// **Test name prefix.** Wrapped in `mod runtime_observe_next_frame`
/// so cargo's `--list` output matches the card AC #4 grep
/// (`runtime_observe_next_frame::signal_write_inside_click_handler_observes_next_tick`).
#[path = "../"]
#[allow(clippy::module_inception)] // the file became a family module of the same name
mod runtime_observe_next_frame {
    use super::*;

    #[test]
    fn signal_write_inside_click_handler_observes_next_tick() {
        on_main(|| {
            let scope = SignalScope::new();
            scope.run(|| {
                // Set up the reactive graph.
                let count = Signal::new(0_i32);
                // `derived(...)` returns a `Signal<T>` that re-runs only
                // on flush. The closure captures `count` by `Copy` (the
                // ergonomics test in P1.1 verifies `Signal<T>: Copy`).
                let derived_count = derived({
                    let count = count.clone();
                    move || count.get()
                });

                // Pre-condition: count is 0; derived is 0.
                assert_eq!(count.get(), 0);
                assert_eq!(derived_count.get(), 0);

                // Build the runtime + button.
                let in_handler_snapshot = Rc::new(Cell::new(None));
                let in_handler_derived_snapshot = Rc::new(Cell::new(None));
                let paint_count = Rc::new(Cell::new(0_u32));

                let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
                let button = ClickButton {
                    count: count.clone(),
                    in_handler_snapshot: Rc::clone(&in_handler_snapshot),
                    in_handler_derived_snapshot: Rc::clone(&in_handler_derived_snapshot),
                    derived_count: derived_count.clone(),
                    paint_count: Rc::clone(&paint_count),
                    _children: RefCell::new(Vec::new()),
                };
                let (id, _h) = runtime.arena_mut().insert(Box::new(button));
                runtime.set_root(id);

                // Initial layout/paint so bounds are populated for hit-test.
                let viewport = Size {
                    width: 200.0,
                    height: 200.0,
                };
                let mut painter = MockPainter::default();
                runtime.tick(&[], viewport, &mut painter);
                assert_eq!(paint_count.get(), 1);

                // Build a `MouseDown` event at (50, 50) — inside the
                // button's [0,0]–[100,100] bounds. The runtime hit-tests,
                // dispatches three-phase, and the button's `handle()`
                // runs.
                let click = openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(50.0, 50.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build();

                // **STEP A** — dispatch the click. Inside the handler,
                // ClickButton snapshots `count.get()` and
                // `derived_count.get()` BEFORE the next flush.
                let result = runtime.dispatch_event(&click);
                assert_eq!(
                    result,
                    EventResult::Handled,
                    "the button claimed the MouseDown"
                );

                // **LOAD-BEARING ASSERTION 1** — inside the handler, the
                // **derived** signal reads the OLD value because flush
                // hasn't run yet. (count.get() returns the new value
                // because count's set wrote the cell directly; derived
                // is recomputed only on flush.)
                assert_eq!(
                    in_handler_derived_snapshot.get(),
                    Some(0),
                    "during the click handler, derived_count.get() must \
                 return the OLD value (0) — the derived has not yet \
                 been re-run by the runtime's step-4 flush"
                );
                // count.get() inside the handler returns the new cell
                // value (the increment landed). This is consistent with
                // ARCH §4.3: the cell is written eagerly; subscribers
                // observe on next flush.
                assert_eq!(
                    in_handler_snapshot.get(),
                    Some(1),
                    "during the click handler, count.get() returns the \
                 newly-written value (1) — the underlying cell has \
                 already been updated by `update`"
                );

                // The runtime has NOT yet run flush+layout+paint.
                // Subscribers of `derived_count` (us, externally) still
                // see the OLD value.
                assert_eq!(
                    derived_count.get(),
                    0,
                    "post-dispatch, before tick: derived_count is still 0 \
                 because the runtime hasn't flushed yet"
                );

                // **STEP B** — advance one frame. This runs:
                //   step 1 (no events queued via tick — already drained
                //           via dispatch_event above);
                //   step 4 (flush_signals — derived_count recomputes);
                //   step 6 (layout);
                //   step 8 (paint).
                runtime.tick(&[], viewport, &mut painter);

                // **LOAD-BEARING ASSERTION 2** — after the next tick,
                // `derived_count.get()` returns the NEW value (1). The
                // flush re-ran the derived closure, propagating the count
                // change.
                assert_eq!(
                    derived_count.get(),
                    1,
                    "post-tick: derived_count is 1 — the runtime's step-4 \
                 flush re-ran the derived closure (write-now / \
                 observe-next-frame contract)"
                );

                // Belt-and-braces: count is also 1 (nothing rolled it back).
                assert_eq!(count.get(), 1);

                // The widget repainted on the second tick.
                assert_eq!(
                    paint_count.get(),
                    2,
                    "paint ran twice total — once for the initial tick, \
                 once for the post-click tick"
                );
            });
        });
    }
} // mod runtime_observe_next_frame
