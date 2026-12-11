//! SPEC-SURFACE WITNESS 4 — union-by-strongest propagation on `signal.set`
//! (ARCH §12.3:4297-4307; runtime.rs:444-489
//! `propagate_signal_write_to_widget_dirty`).
//!
//! A widget with BOTH a `PaintOnly` edge AND a `LayoutAffecting` edge to
//! the SAME signal must, after `signal.set(...)`, produce EXACTLY ONE
//! `(widget_id, LayoutAffecting)` entry in the pending-widget-dirty queue —
//! the `PaintOnly` branch is subsumed (LayoutAffecting dominates). The
//! single-tag baseline (only `PaintOnly`) must yield exactly one
//! `(widget_id, PaintOnly)` entry — proving the strongest-collect is
//! genuinely picking the stronger of the two, not always emitting one
//! hard-coded tag.
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is the ORDERED
//! `Vec<(WidgetId, FieldTag)>` DRAINED from the real thread-local
//! `PENDING_WIDGET_DIRTY` queue via `take_pending_widget_dirty`
//! (runtime.rs:512). Immunity is two-sided: (a) the absence of a duplicate
//! / `PaintOnly` entry when both edges exist is observable (subsumption
//! must really happen), and (b) the `PaintOnly`-only baseline confirms the
//! propagator is not just always emitting `LayoutAffecting`. We never read
//! a bool or a return-value proxy — only the genuine queue contents.
//!
//! Multi-`#[test]` binary: bodies route through the singleton `on_main`
//! worker; the pending queue is process-global thread-local state so this
//! MUST run with `-- --test-threads=1` (the queue is drained at the top of
//! each trial to isolate it).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// BOTH PaintOnly + LayoutAffecting edges → ONE (W, LayoutAffecting) entry.
/// The PaintOnly branch is subsumed (must be observably ABSENT).
#[test]
fn both_edges_collapse_to_single_layout_affecting() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Isolate: clear any leftover pending entries from prior trials.
            SignalRuntime::clear_pending_widget_dirty();

            let s = Signal::new(0_i32);
            let w = WidgetId::from_raw(NonZeroU64::new(0x5700_0001).unwrap());

            // Two distinct edges from W to S (e.g. reads in both paint() and
            // layout() bodies).
            SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
            SignalRuntime::subscribe_widget(w, &s, FieldTag::LayoutAffecting);

            // Drain any propagation accumulated during subscribe (there is
            // none — only set/update propagate — but be defensive).
            let _ = SignalRuntime::take_pending_widget_dirty();

            // The write triggers propagation.
            s.set(1);

            let drained: Vec<(WidgetId, FieldTag)> = SignalRuntime::take_pending_widget_dirty();

            assert_eq!(
                drained,
                vec![(w, FieldTag::LayoutAffecting)],
                "a widget with BOTH PaintOnly AND LayoutAffecting edges to \
                 the written signal must yield EXACTLY ONE \
                 (W, LayoutAffecting) entry — the PaintOnly branch is \
                 subsumed (union-by-strongest, ARCH §12.3:4297-4307, \
                 runtime.rs:472-489). A duplicate entry or a PaintOnly entry \
                 here would mean the strongest-collect regressed. Observed: \
                 {drained:?}"
            );
        });
    });
}

/// Baseline: ONLY a PaintOnly edge → ONE (W, PaintOnly) entry. Confirms the
/// propagator picks the genuinely-present strongest tag, not a hard-coded
/// LayoutAffecting.
#[test]
fn single_paint_only_edge_yields_paint_only() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            SignalRuntime::clear_pending_widget_dirty();

            let s = Signal::new(0_i32);
            let w = WidgetId::from_raw(NonZeroU64::new(0x5700_0002).unwrap());

            SignalRuntime::subscribe_widget(w, &s, FieldTag::PaintOnly);
            let _ = SignalRuntime::take_pending_widget_dirty();

            s.set(1);

            let drained: Vec<(WidgetId, FieldTag)> = SignalRuntime::take_pending_widget_dirty();

            assert_eq!(
                drained,
                vec![(w, FieldTag::PaintOnly)],
                "a PaintOnly-ONLY widget must yield a PaintOnly entry — the \
                 propagator emits the actual strongest tag present, not a \
                 hard-coded LayoutAffecting. Observed: {drained:?}"
            );
        });
    });
}
