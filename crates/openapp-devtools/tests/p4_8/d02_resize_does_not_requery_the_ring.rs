//! D-02 — live-resizing the DevTools window must not re-query the trace ring
//! on every measure call.
//!
//! A CPU profile of the owner's Ledger run put ~90% of each resize frame in
//! LAYOUT: the scrolling panes' measure closures (`fill_width_measure(
//! natural_height)` in the HitTest / HitTest-replay / Dirty-diff panes) each
//! re-ran a whole-ring query — a snapshot copy of the ring plus `HashMap`s
//! over every record — on EVERY measure call, several per node per pass.
//! With the ring unchanged, the panes' content heights cannot change, so the
//! ring-query count across layout passes must not grow with the number of
//! passes.
use openapp_geo::Size;

use crate::common::lifecycle::{Inspector, SIZE};

/// Ring queries spent by `passes` layout passes of the DevTools window, each
/// at a different size (a live resize), with the ring held unchanged.
fn ring_queries_over(inspector: &mut Inspector, passes: usize) -> usize {
    // The production frame holds this guard for the DevTools window, so its
    // own layout leaves the ring untouched; hold it around the direct passes.
    let _quiet = openapp_trace::DevToolsScopeGuard::new();
    let ring_before = openapp_devtools::current_subscriber_len();
    let before = openapp_devtools::ring_query_count_for_test();
    for i in 0..passes {
        let size = Size {
            width: 900.0 + 17.0 * i as f32,
            height: 600.0 + 9.0 * i as f32,
        };
        inspector
            .app
            .runtime_mut(inspector.window)
            .expect("inspector runtime")
            .layout(size);
    }
    let spent = openapp_devtools::ring_query_count_for_test() - before;
    assert_eq!(
        openapp_devtools::current_subscriber_len(),
        ring_before,
        "precondition: the ring must stay unchanged across the passes"
    );
    spent
}

#[test]
fn resizing_the_devtools_window_does_not_requery_an_unchanged_ring_per_pass() {
    crate::common::on_main(|| {
        let mut inspector = Inspector::new();
        // Give the input panes a real pointer dispatch to measure.
        let mut painter = openapp_paint::test_support::MockPainter::new();
        openapp_platform::App::draw(
            &mut inspector.app,
            openapp_platform::WindowId::MAIN,
            &mut painter,
            SIZE,
        );
        let mut costs = Vec::new();
        for group in 0..5 {
            inspector.with_root(|root| root.set_active_group(group));
            inspector.paint(SIZE);
            // Warm: the first pass after a mount may read the ring once.
            ring_queries_over(&mut inspector, 1);
            let four = ring_queries_over(&mut inspector, 4);
            let sixteen = ring_queries_over(&mut inspector, 16);
            costs.push((group, four, sixteen));
        }
        let scaling: Vec<_> = costs
            .iter()
            .filter(|(_, four, sixteen)| sixteen > four)
            .collect();
        assert!(
            scaling.is_empty(),
            "ring queries must not grow with the number of layout passes over an \
             unchanged ring (D-02: every measure call re-queried the whole ring). \
             (group, queries over 4 passes, over 16 passes): {costs:?}"
        );
    });
}
