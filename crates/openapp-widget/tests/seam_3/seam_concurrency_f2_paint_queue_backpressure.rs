//! Concurrency-seam F2 (ARCH §3.10 row 59) — paint queue backpressure.
//!
//! **Producer:** rapid sequential signal writes via
//! [`openapp_signals::Signal::set`] between two paint passes (modeling
//! the "100ms paint stall" of the card spec — a stall under which the
//! state changes N times but the runtime owes the user a single repaint
//! that reflects the final state, not N separate replays).
//!
//! **Consumer:** the per-window [`openapp_widget::Runtime`]'s paint
//! pass invoked via [`openapp_widget::WidgetApp::draw`] AFTER the
//! signal writes have queued. The flush_signals → layout → paint
//! sequence collapses N queued invalidations into one paint output:
//! the read inside `paint()` observes the LATEST state, NOT N replays.
//!
//! **Post-condition observable:** after 6 signal writes (values 1 … 6)
//! between paints, the SINGLE paint that follows reads value `6`
//! exactly once — there is no 6-replay sequence.
//!
//! # The defect this seam guards against (P1.10.6 F2)
//!
//! The card spec at `docs/build/phase1.10/INDEX.md` lines 541-544
//! describes the regression target: if the runtime synthesized one
//! paint pass per queued invalidation, a paint stall (or simply a
//! batch of signal writes) would cascade into N painted frames — wasted
//! work AND visual glitches (intermediate states briefly rendered).
//! v0.1's `Runtime::flush_signals` is the canonical coalescer:
//! `Signal::set` writes the cell directly (so a subsequent `peek`
//! returns the LAST written value) and queues an invalidation;
//! `flush_signals` drains the queue ONCE per `draw` regardless of how
//! many sets occurred. This seam test pins that contract.
//!
//! # Mutation-resistance witness
//!
//! A regression that calls `Signal::set` synchronously through every
//! subscriber on every write (instead of queuing) turns this test RED
//! — the per-paint reader would record each intermediate value, not
//! just the final one. Reverting to the canonical queue-then-flush
//! shape turns it GREEN.

#![forbid(unsafe_code)]

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::Size;
use openapp_platform::{App, UiEvent, WindowId};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, PaintCtx, Renderable, Widget, WidgetApp};

// ── Singleton worker harness ────────────────────────────────────────

use openapp_test_worker::on_main;

// ── State-observing widget ──────────────────────────────────────────
//
// ObservingWidget's `paint` reads a Signal<i32> and pushes the observed
// value into a shared `Rc<RefCell<Vec<i32>>>`. The test asserts on the
// recorded sequence: 6 writes between paints must produce one paint
// observation of `6`, not six observations 1..=6.

struct ObservingWidget {
    state: Signal<i32>,
    observations: Rc<RefCell<Vec<i32>>>,
    paint_count: Rc<Cell<u32>>,
    _children: RefCell<Vec<openapp_geo::WidgetId>>,
}

impl Renderable for ObservingWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Read the signal at paint time. This is the canonical
        // "paint observes coalesced state" shape — the value read is
        // whatever the LAST write set.
        let v = self.state.get();
        self.observations.borrow_mut().push(v);
        self.paint_count.set(self.paint_count.get() + 1);
    }
}

impl Widget for ObservingWidget {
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
        _event: &UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_platform::EventResult {
        openapp_platform::EventResult::Ignored
    }
}

// ── Null painter ────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
/// **Concurrency seam F2 (ARCH §3.10 row 59).** Write a signal 6 times
/// between two paints; assert the post-burst paint reads exactly the
/// LATEST value once — NOT a 6-replay of intermediate states. Pins
/// the coalesce-on-flush contract.
#[test]
fn seam_concurrency_f2_paint_queue_merges_to_latest_state() {
    on_main(|| {
        // SignalScope is required so the Signal binds to an explicit
        // scope (any auto-default-scope fallback would still work, but
        // the explicit pattern matches the production widget body
        // discipline at `column().child(text(signal))`).
        let scope = SignalScope::new();
        let (state, observations, paint_count, mut app) = scope.run(|| {
            let state: Signal<i32> = Signal::new(0);
            let observations: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let paint_count = Rc::new(Cell::new(0_u32));

            let widget = ObservingWidget {
                state: state.clone(),
                observations: Rc::clone(&observations),
                paint_count: Rc::clone(&paint_count),
                _children: RefCell::new(Vec::new()),
            };
            let body = || WidgetApp::root(widget);
            let app = WidgetApp::new_once(body);
            (state, observations, paint_count, app)
        });

        let viewport = Size {
            width: 200.0,
            height: 200.0,
        };
        let mut painter = MockPainter::default();

        // Frame 1 — initial paint at state=0.
        app.draw(WindowId::MAIN, &mut painter, viewport);
        assert_eq!(
            paint_count.get(),
            1,
            "F2 PRE: one paint at state=0 (warmup)"
        );
        assert_eq!(
            observations.borrow().as_slice(),
            &[0_i32],
            "F2 PRE: warmup paint observes state=0"
        );

        // Backpressure burst: 6 writes (1, 2, 3, 4, 5, 6) WITHOUT a
        // `draw` between each. Each write queues an invalidation; in
        // a non-coalescing runtime, this would cascade to 6 painted
        // frames at intermediate states 1..=5 + a final 6.
        for v in 1..=6 {
            state.set(v);
        }

        // Frame 2 — single paint after the burst. Coalesced output:
        // ONE observation, value 6 (the latest state).
        let paints_before = paint_count.get();
        app.draw(WindowId::MAIN, &mut painter, viewport);

        let paints_after = paint_count.get();
        assert_eq!(
            paints_after - paints_before,
            1,
            "F2 BINDING: ONE paint per `draw` regardless of how many \
             signal writes queued. Got {} new paints (expected 1).",
            paints_after - paints_before
        );

        // The crucial assertion: the post-burst observation is 6
        // (the latest), and ONLY 6 — intermediate values 1..=5
        // never reach paint. Clone the snapshot then drop the borrow
        // before the next draw call to avoid colliding with paint's
        // `borrow_mut`.
        let snapshot_after_burst_1: Vec<i32> = observations.borrow().clone();
        let post_burst: Vec<i32> = snapshot_after_burst_1.iter().copied().skip(1).collect();
        assert_eq!(
            post_burst,
            vec![6_i32],
            "F2 BINDING: 6 queued writes (1..=6) must collapse to ONE \
             paint observation of the LATEST value (6). Got post-burst \
             observations: {:?}. Pre-fix shape (one paint per write) \
             would record [1, 2, 3, 4, 5, 6].",
            post_burst
        );

        // Extension: a second burst of 4 writes (10..=13) followed by
        // one draw produces ONE additional observation of 13. Pins the
        // invariant holds across repeated backpressure cycles.
        for v in 10..=13 {
            state.set(v);
        }
        app.draw(WindowId::MAIN, &mut painter, viewport);
        let snapshot_after_burst_2: Vec<i32> = observations.borrow().clone();
        assert_eq!(
            snapshot_after_burst_2,
            vec![0_i32, 6_i32, 13_i32],
            "F2 BINDING: each backpressure cycle collapses to ONE paint \
             at the latest state. Got full sequence: {:?}.",
            snapshot_after_burst_2
        );
    });
}
