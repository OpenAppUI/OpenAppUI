//! SPEC WITNESS (area: Thread-affinity & Send/Sync — exhaustive).
//! Gap G-E: the debug-asserts-vs-release-no-op matrix is pinned per-build
//! only for `flush`/`has_pending` (W1 debug / W3 release). No witness pins,
//! for the FULL no-`Signal`-arg entry-point set, that the SAME call which
//! PANICS on a foreign thread in debug RETURNS OK on a foreign thread in
//! release. This file completes that matrix.
//!
//! The contract (runtime.rs:40-58): in debug `assert_main_thread()` is a
//! live `debug_assert_eq!` against the seated `OnceLock<ThreadId>`; in
//! release it compiles to an empty `#[inline(always)]` no-op, so the SAME
//! foreign-thread call does not panic. The compile-time `!Send` wall (W4 /
//! the const pins) is the only enforcement that survives `--release`.
//!
//! Entry-point set: the same no-`Signal`-arg statics as
//! `spec_thread-affinity_no_signal_arg_trampolines_each_trip.rs` (the
//! subset behaviorally probe-able in isolation on a foreign thread because
//! none needs a `!Send` `&Signal<T>`).
//!
//! Release-arm safety note: in release each call ALSO seats thread B's own
//! per-thread `thread_local!` arena (the W7 independence property), which is
//! fine — the observable here is strictly "no AFFINITY panic." Every static
//! in the set is read-only / queue-only / idempotent on a PRISTINE arena
//! (`take`/`peek`/`clear`/`enqueue` touch only the thread-local queue;
//! `widget_subscription_count`/`unregister_widget_subscriptions` are no-ops
//! on an unknown WidgetId; `push_widget_tracking`/`current_widget_tracking`
//! touch only the thread-local stack), so none can raise a CONFOUNDING
//! non-affinity panic on a fresh arena.
//!
//! Band-aid immunity (AP#15): both arms produce an ORDERED
//! `Vec<(name, bool)>` from `catch_unwind` issued on a genuinely SEPARATE
//! thread B AFTER thread A seated the runtime — the exact W1/W3 scenario.
//! Debug arm: assert EVERY entry panicked (`is_err`). Release arm: assert
//! EVERY entry did NOT panic (`is_ok`). The per-build `cfg` selects which
//! invariant has teeth; the other build compiles the opposite arm. A
//! regression that made the debug guard a no-op (or the release stand-in
//! live) flips the relevant arm RED. No flipped bool / return value /
//! trace proxy.
//!
//! Classification: GREEN_COVERAGE. No `src/` change.
//!
//! Run debug:   `cargo test -p openapp-signals --test \
//!   spec_thread-affinity_debug_release_matrix_full -- --test-threads=1`
//! Run release: `cargo test -p openapp-signals --release --test \
//!   spec_thread-affinity_debug_release_matrix_full -- --test-threads=1`

use std::num::NonZeroU64;

use openapp_geo::WidgetId;
use openapp_signals::{FieldTag, SignalRuntime, SignalScope};

/// Run `probe` inside `catch_unwind`; return `true` iff it panicked.
fn panicked(probe: impl FnOnce() + std::panic::UnwindSafe) -> bool {
    std::panic::catch_unwind(probe).is_err()
}

/// Spawn thread B (after thread A seated the runtime) and run each
/// no-`Signal`-arg static standalone, returning an ordered
/// `Vec<(name, panicked)>`.
fn probe_report_on_thread_b() -> Vec<(&'static str, bool)> {
    std::thread::Builder::new()
        .name("thread-B-matrix-probe".into())
        .spawn(|| {
            let w = WidgetId::from_raw(NonZeroU64::new(0xBADC0DE).unwrap());
            vec![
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
                        let _g = SignalRuntime::push_widget_tracking(w, FieldTag::PaintOnly);
                    }),
                ),
                (
                    "current_widget_tracking",
                    panicked(|| {
                        let _ = SignalRuntime::current_widget_tracking();
                    }),
                ),
            ]
        })
        .expect("spawn thread B")
        .join()
        .expect("thread B join")
}

const EXPECTED_PROBES: usize = 8;

#[cfg(debug_assertions)]
#[test]
fn debug_arm_every_static_panics_on_foreign_thread() {
    // Thread A seats the process-global OnceLock<ThreadId> sentinel.
    let _scope = SignalScope::new();
    let report = probe_report_on_thread_b();

    let did_not_panic: Vec<&str> = report
        .iter()
        .filter(|(_, p)| !*p)
        .map(|(name, _)| *name)
        .collect();
    assert!(
        did_not_panic.is_empty(),
        "DEBUG build: these statics did NOT trip the affinity assert on a \
         foreign thread (the debug guard was weakened to a no-op for them): \
         {did_not_panic:?}\nfull report: {report:?}"
    );
    assert_eq!(
        report.len(),
        EXPECTED_PROBES,
        "expected {EXPECTED_PROBES} probes; report was {report:?}"
    );
}

#[cfg(not(debug_assertions))]
#[test]
fn release_arm_every_static_is_noop_on_foreign_thread() {
    // Thread A touches the runtime first. In release the seating codepath
    // is compiled out entirely (runtime.rs:56-58 no-op stand-in).
    let _scope = SignalScope::new();
    let report = probe_report_on_thread_b();

    let panicked_in_release: Vec<&str> = report
        .iter()
        .filter(|(_, p)| *p)
        .map(|(name, _)| *name)
        .collect();
    assert!(
        panicked_in_release.is_empty(),
        "RELEASE build: these statics PANICKED on a foreign thread (the \
         release stand-in at runtime.rs:56-58 was expected to be a no-op, \
         so the same call that panics under debug must return Ok here): \
         {panicked_in_release:?}\nfull report: {report:?}"
    );
    assert_eq!(
        report.len(),
        EXPECTED_PROBES,
        "expected {EXPECTED_PROBES} probes; report was {report:?}"
    );
}
