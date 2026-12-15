//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║  phase4.7c-integrate — regression witness for the MERGE-introduced       ║
//! ║  `present::pass` wake-loop regression (live-debug fix #2).               ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # The regression this pins
//!
//! The origin/main merge added a per-frame `present::pass` span to the platform
//! present path (the softbuffer `setContents` timing span,
//! `openapp-platform/src/app.rs`). That span is emitted on EVERY drawn frame —
//! pure render bookkeeping, no inspected-app semantics — but it was NOT in the
//! DevTools wake-trigger exclusion set, so each `present::pass` re-armed the
//! process-global ring-wake epoch every frame, pinning the DevTools-open window
//! in a `ControlFlow::Poll` busy-loop (the idle stutter the user observed).
//!
//! The fix added `"present::"` to `PER_FRAME_RENDER_PIPELINE_NAMESPACES` (the
//! single classifier `is_render_pipeline_instrumentation_name` consults), so a
//! `present::pass` record is RECORDED in the ring (the flame/repaint panes still
//! render it) but does NOT advance the activity epoch — exactly the loop-breaker
//! discipline `signal::flush` / `frame` / `widget::paint` / … already obey.
//!
//! # Idiom
//!
//! Mirrors `behav_p47c_idle_skip_ring_epoch::instrumentation_does_not_advance_
//! epoch_but_real_activity_does`: emit instrumentation via the production
//! `Subscriber::on_trace` path on a hand-built `DevToolsSubscriber`, assert
//! `current_ring_epoch()` did NOT move, and that a genuine activity record (a
//! `signal::set`) DOES move it by exactly 1. The epoch is process-global +
//! monotonic, so every assertion is on a DELTA (order-independent under the
//! shared test binary). The records are still pushed into the ring regardless —
//! we assert `len()` grew so the witness cannot be band-aided green by simply
//! dropping `present::` records (only the WAKE trigger is gated, not the record).

#![forbid(unsafe_code)]

use openapp_devtools::{current_ring_epoch, DevToolsSubscriber};
use openapp_trace::{Subscriber, Trace};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// SEAM-TEST-TAXONOMY: cell=subscriber/storm × L4; kind=behavioral-witness;
//   mechanism=DevToolsSubscriber::on_trace does NOT advance the activity epoch
//   for a `present::pass` per-frame render-pipeline record (the merge-introduced
//   softbuffer-present span), so the DevTools-open window is not re-armed into a
//   ControlFlow::Poll busy-loop every present; the record is still RECORDED in
//   the ring, and a genuine `signal::set` still advances the epoch by exactly 1.
#[test]
fn present_pass_records_do_not_advance_wake_epoch_but_real_activity_does() {
    on_main(|| {
        let mut sub = DevToolsSubscriber::with_capacity(64);

        // ── The regression arm: a burst of the EXACT per-frame present records
        //    the merge re-armed the wake on. Each must be RECORDED but must NOT
        //    advance the activity epoch. We cover the bare span name + the
        //    namespace-prefixed forms so a fix that pins only the literal
        //    `present::pass` (rather than the `present::` prefix the classifier
        //    uses) is still exercised across the family.
        let present_records = ["present::pass", "present::set_contents", "present::blit"];
        let before = current_ring_epoch();
        let len_before = sub.len();
        for (i, name) in present_records.iter().enumerate() {
            // Drive the SpanEnter/SpanExit pair (the present path is a span, not
            // a bare Event) so the witness exercises the real trace shape.
            let span_id = openapp_trace::__alloc_span_id();
            sub.on_trace(Trace::SpanEnter {
                id: span_id,
                parent: None,
                name,
                fields: &[],
                wall_time_ns: 100 + i as u64,
            });
            sub.on_trace(Trace::SpanExit {
                id: span_id,
                duration_ns: 13_800, // ~13.8ms — the vsync-blocked present cost
            });
        }
        let after = current_ring_epoch();
        assert_eq!(
            after, before,
            "a `present::` per-frame render-pipeline record must NOT advance the \
             activity epoch — the merge re-armed the ring-wake every present and \
             pinned the DevTools window in a ControlFlow::Poll busy-loop. The fix \
             adds `present::` to PER_FRAME_RENDER_PIPELINE_NAMESPACES so it is \
             gated like every other per-frame instrumentation span. REGRESSION: \
             dropping `present::` from the denylist flips this RED."
        );

        // The present records are still RECORDED in the ring (the flame/repaint
        // panes render them) — only the WAKE trigger is gated. A SpanEnter +
        // SpanExit each push one record, so the ring grew by 2× the burst.
        assert_eq!(
            sub.len(),
            len_before + present_records.len() * 2,
            "the `present::` records are still RECORDED in the ring (SpanEnter + \
             SpanExit per present); only the WAKE epoch is gated. A fix that \
             band-aids the loop by DROPPING present records (instead of gating the \
             epoch) flips this RED."
        );

        // ── The non-over-suppression arm: a GENUINE inspected-app record still
        //    advances the epoch by exactly 1 (real change ⇒ exactly one coalesced
        //    wake). The present-only cure must not blind the inspector.
        let e0 = current_ring_epoch();
        sub.on_trace(Trace::Event {
            name: "signal::set",
            parent: None,
            fields: &[],
            wall_time_ns: 200,
        });
        assert_eq!(
            current_ring_epoch().wrapping_sub(e0),
            1,
            "a genuine signal::set must still advance the activity epoch by \
             exactly 1 (real change ⇒ one wake) — the present:: gate must not \
             over-suppress genuine inspected-app activity."
        );
    });
}
