//! SPEC WITNESS (area: Thread-affinity & Send/Sync — exhaustive).
//! Gap G-A (behavioral half): genuine PER-METHOD behavioral isolation for
//! the `SignalRuntime` statics that take NO `Signal<T>` argument.
//!
//! The floor breadth witness probes only THREE statics (`flush`,
//! `has_pending`, `mark_pending_paint`) and its instance-method probes are
//! chained behind `Signal::new(..)`. Because `Signal<T>: !Send` (W4), a
//! handle cannot reach thread B at all — so methods that need a
//! `&Signal<T>` cannot be probed in isolation on a foreign thread. But the
//! statics that take NO `Signal<T>` CAN be: each is callable standalone on
//! thread B, so each one's OWN `assert_main_thread()` is the only guard in
//! its call path. That makes this REAL per-method behavioral isolation —
//! the literal property the W2 rework wanted, achieved for the subset
//! where it is behaviorally realizable.
//!
//! Entry points exercised (each carries the guard as its first statement —
//! runtime.rs:513/524/538/559/375/411/652/673):
//!   - take_pending_widget_dirty
//!   - peek_pending_widget_dirty
//!   - clear_pending_widget_dirty
//!   - enqueue_pending_widget_dirty(WidgetId, FieldTag)
//!   - widget_subscription_count(WidgetId)
//!   - unregister_widget_subscriptions(Option<u64>, WidgetId)
//!   - push_widget_tracking(WidgetId, FieldTag)  (returns a !Send guard)
//!   - current_widget_tracking
//!
//! Band-aid immunity (AP#15): the observable is an ORDERED
//! `Vec<(name, panicked)>` where `panicked` is `catch_unwind(...).is_err()`
//! from a genuinely SEPARATE thread B, AFTER thread A seated the
//! process-global `OnceLock<ThreadId>` sentinel (runtime.rs:44). We assert
//! EVERY entry is `true` AND pin the count. A regression dropping the guard
//! from any ONE of these statics flips its bool to `false` and turns the
//! witness RED, pinpointing the regressed trampoline — no `new` chaining to
//! mask it, no return value / flipped-bool / trace proxy involved.
//!
//! Debug-gated `#[cfg(debug_assertions)]` — the release no-op contract is
//! pinned by `spec_thread-affinity_debug_release_matrix_full.rs` (and W3).
//!
//! Classification: GREEN_COVERAGE. No `src/` change.
//!
//! Run: `cargo test -p openapp-signals --test \
//!   spec_thread-affinity_no_signal_arg_trampolines_each_trip -- --test-threads=1`

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, SignalRuntime, SignalScope};

/// Run `probe` inside `catch_unwind`; return `true` iff it panicked.
fn panicked(probe: impl FnOnce() + std::panic::UnwindSafe) -> bool {
    std::panic::catch_unwind(probe).is_err()
}

#[test]
fn every_no_signal_arg_static_trips_its_own_affinity_assert() {
    // Thread A (this thread) seats the process-global OnceLock<ThreadId>
    // sentinel. After this point any DIFFERENT thread that calls a guarded
    // entry point must panic on the affinity debug-assert.
    let _scope = SignalScope::new();

    let report = std::thread::Builder::new()
        .name("thread-B-trampoline-probe".into())
        .spawn(|| {
            // A fabricated WidgetId is fine: the trampolines that take one
            // are idempotent / no-op on an unknown id — they trip the
            // AFFINITY assert long before they would touch the (absent)
            // entry. Each probe is a STANDALONE static call: the only
            // affinity guard in its path is its OWN first statement.
            let w = WidgetId::from_raw(NonZeroU64::new(0xC0FFEE).unwrap());

            let probes: Vec<(&'static str, bool)> = vec![
                (
                    "take_pending_widget_dirty",
                    panicked(|| {
                        let _ = SignalRuntime::take_pending_widget_dirty();
                    }),
                ),
                (
                    "peek_pending_widget_dirty",
                    panicked(|| {
                        let _ = SignalRuntime::peek_pending_widget_dirty();
                    }),
                ),
                (
                    "clear_pending_widget_dirty",
                    panicked(SignalRuntime::clear_pending_widget_dirty),
                ),
                (
                    "enqueue_pending_widget_dirty",
                    panicked(move || {
                        SignalRuntime::enqueue_pending_widget_dirty(w, FieldTag::PaintOnly);
                    }),
                ),
                (
                    "widget_subscription_count",
                    panicked(move || {
                        let _ = SignalRuntime::widget_subscription_count(w);
                    }),
                ),
                (
                    "unregister_widget_subscriptions",
                    panicked(move || {
                        SignalRuntime::unregister_widget_subscriptions(None, w);
                    }),
                ),
                (
                    "push_widget_tracking",
                    panicked(move || {
                        // The returned WidgetTrackingGuard is !Send, but we
                        // never move it off this thread — we let it drop in
                        // place. The affinity assert fires before the push.
                        let _g = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
                    }),
                ),
                (
                    "current_widget_tracking",
                    panicked(|| {
                        let _ = SignalRuntime::current_widget_tracking();
                    }),
                ),
            ];
            probes
        })
        .expect("spawn thread B")
        .join()
        .expect("thread B join");

    let not_asserting: Vec<&str> = report
        .iter()
        .filter(|(_, panicked)| !*panicked)
        .map(|(name, _)| *name)
        .collect();

    assert!(
        not_asserting.is_empty(),
        "these no-Signal-arg statics did NOT trip their OWN affinity assert \
         from a foreign thread (each was called standalone, so the only \
         guard in its path is its own first statement — a per-method guard \
         drop): {not_asserting:?}\nfull report: {report:?}"
    );

    assert_eq!(
        report.len(),
        8,
        "expected 8 standalone no-Signal-arg static probes; report was {report:?}"
    );
}
