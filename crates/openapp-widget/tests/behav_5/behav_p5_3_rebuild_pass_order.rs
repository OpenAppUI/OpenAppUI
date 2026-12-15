//! phase5.3 p5-3-05 — **B2: rebuild-pass trace ORDERING** (PLAN §4.1 / §8 #2).
//!
//! ## What this pins (band-aid-immune — read off REAL recorded spans)
//!
//! Install a [`TestSubscriber`] (the `ax_publish_after_present.rs` idiom), pump
//! ONE frame that contains a real reactive swap (driven through the
//! [`RebuildProbe`]), read `installed.subscriber().records()`, and assert the
//! recorded span ENTRY indices satisfy:
//!
//!   `signal::flush`  <  `rebuild::pass`  <  `layout::pass`
//!
//! read off the actual emitted spans — NEVER a return value / `NextWake` proxy.
//! The `signal::flush` span is emitted by `flush_signals()` (inside
//! `openapp-signals`), `rebuild::pass` wraps the Step-5 `drain_reactive_rebuilds`
//! (p5-3-04), and `layout::pass` wraps the layout pass — so the strict ordering
//! is the consequence of the drain sitting STRICTLY between flush and layout.
//!
//! ## Mechanism it greens on
//!
//! The `rebuild::pass` span + `drain_reactive_rebuilds()` placement between
//! `flush_signals` and `layout::pass` (p5-3-04). Reverting that placement (moving
//! the drain out from between the anchors, or dropping the span) re-REDs this.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_trace::TestSubscriber;
use openapp_widget::{RebuildProbe, Runtime, WidgetId};

use openapp_test_worker::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

fn with_probe_ro<R>(
    rt: &Runtime,
    probe_id: WidgetId,
    f: impl FnOnce(&RebuildProbe) -> R,
) -> Option<R> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(probe_id)?;
    let probe = (w as &dyn ::std::any::Any).downcast_ref::<RebuildProbe>()?;
    Some(f(probe))
}

#[test]
fn behav_p5_3_rebuild_pass_order() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let installed = TestSubscriber::install();

            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();

            let probe = RebuildProbe::new();
            let (probe_id, _h) = rt.arena_mut().insert_dyn(Box::new(probe));
            rt.set_root(probe_id);
            let queue = rt.reactive_rebuild_queue_clone_for_test();
            with_probe_ro(&rt, probe_id, |p| {
                p.capture_queue_and_request_initial_build(queue.clone())
            });

            // Settle the initial build (its drain ran on tick 1; tick 2 lays it
            // out). We do NOT assert on these frames' spans.
            rt.tick(&[], VIEWPORT, &mut painter);
            rt.tick(&[], VIEWPORT, &mut painter);

            // Enqueue a swap, then pump ONE frame whose spans we read.
            with_probe_ro(&rt, probe_id, |p| p.request_swap());
            // Snapshot the record count BEFORE the measured tick so we read only
            // THIS frame's spans (the records buffer is cumulative).
            let pre = installed.subscriber().records().len();
            rt.tick(&[], VIEWPORT, &mut painter);

            let records = installed.subscriber().records();
            let frame: Vec<_> = records[pre..].to_vec();

            // Find the FIRST occurrence of each span name in THIS frame.
            let idx = |name: &str| frame.iter().position(|r| r.name == name);
            let flush_idx = idx("signal::flush").expect(
                "B2: `signal::flush` span must be emitted by `flush_signals()` in the \
                 measured frame (Step 4). Absent ⇒ the flush did not run / the span \
                 name drifted.",
            );
            let rebuild_idx = idx("rebuild::pass").expect(
                "B2: `rebuild::pass` span must wrap the Step-5 `drain_reactive_rebuilds` \
                 (p5-3-04) in the measured frame. Absent ⇒ the drain is not wrapped in \
                 the span / the drain did not run.",
            );
            let layout_idx = idx("layout::pass").expect(
                "B2: `layout::pass` span must be emitted by the layout pass (Step 6) in \
                 the measured frame. Absent ⇒ no layout ran (the swap must force-dirty).",
            );

            assert!(
                flush_idx < rebuild_idx,
                "B2 ORDER: `signal::flush` (idx {flush_idx}) must STRICTLY precede \
                 `rebuild::pass` (idx {rebuild_idx}) — the drain runs AFTER the flush \
                 populates the queue (PLAN §4.1). frame={frame:?}"
            );
            assert!(
                rebuild_idx < layout_idx,
                "B2 ORDER: `rebuild::pass` (idx {rebuild_idx}) must STRICTLY precede \
                 `layout::pass` (idx {layout_idx}) — the swapped-in topology must lay \
                 out the SAME frame (PLAN §4.1). frame={frame:?}"
            );
        });
    });
}
