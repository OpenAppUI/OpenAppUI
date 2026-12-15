//! D-09 (DevTools pending ledger) — the leak sentinel's EFFECT rows count LIVE
//! registrations, not cumulative ones, and an `Event`'s internal dispatcher is
//! not a mint without an owner.
//!
//! The DevTools rail foot paints `Leak N` = sites past the threshold that
//! still hold live registrations. With effect rows cumulative (never
//! decremented on dispose), a `root_effect` whose handle a widget owns and
//! drops climbed past the threshold by churn alone, and every `Event<T>`'s
//! dispatcher — one `root_effect` site inside `event.rs`, owned by the event —
//! aggregated every event in the process into one row. A fresh session of a
//! real app read `Leak 1` with nothing leaking.
//!
//! The guard arms pin the other side: an effect whose owner never disposes it
//! (`root_effect_forever`, a retained handle) still warns.
#![cfg(debug_assertions)]

use openapp_signals::leak_sentinel::{self, LeakSiteRow, MintKind};
use openapp_signals::{guarded_root_effect, root_effect, Event, Signal, SignalRuntime};
use openapp_test_worker::on_main;

fn reset_sentinel(threshold: usize) {
    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
    openapp_test_worker::reset_registry::declare(registry, openapp_signals::__test_resets())
        .expect("register reset owners");
    registry
        .reset_selected(&["openapp_signals::leak_sentinel"])
        .expect("reset the sentinel");
    leak_sentinel::set_threshold_for_test(threshold);
    leak_sentinel::begin_capture_for_test();
}

fn effect_rows() -> Vec<LeakSiteRow> {
    leak_sentinel::site_table()
        .into_iter()
        .filter(|row| row.kind == MintKind::Effect)
        .collect()
}

#[test]
fn a_disposed_root_effect_leaves_its_sites_live_count() {
    on_main(|| {
        reset_sentinel(5);
        let src = Signal::new(0_i32);
        for _ in 0..20 {
            let src = src.clone();
            // Owned and dropped with its work item: the effect is disposed.
            drop(guarded_root_effect(move || {
                let _ = src.get();
            }));
        }
        SignalRuntime::flush();
        let rows = effect_rows();
        assert!(
            rows.iter().all(|row| row.live_count == 0),
            "every one of those effects was disposed; the site must read 0 live \
             registrations: {rows:?}"
        );
        let warnings = leak_sentinel::take_captured_warnings_for_test();
        assert!(
            warnings.is_empty(),
            "mint-and-dispose churn is not a leak and must not warn: {warnings:?}"
        );
    });
}

#[test]
fn live_events_do_not_aggregate_into_one_leak_row() {
    // (The aggregation is the bug: a row per caller line is what the sentinel
    // is for, so an unscoped caller site holding many events still gets one.)
    on_main(|| {
        reset_sentinel(5);
        // Twenty live events from twenty different call sites (one per
        // widget type, say) — minted inside a scope, as a window body does.
        let scope = openapp_signals::SignalScope::new();
        let events: Vec<Event<u8>> = scope.run(|| {
            vec![
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
                Event::new(),
            ]
        });
        let rows: Vec<_> = leak_sentinel::site_table()
            .into_iter()
            .filter(|row| row.file.ends_with("event.rs"))
            .collect();
        assert!(
            rows.is_empty(),
            "an Event's dispatcher is owned by the event (disposed when the last \
             handle drops) and its backing cell belongs to the caller's line — \
             nothing may aggregate every event under one `event.rs` row: {rows:?}"
        );
        let warnings = leak_sentinel::take_captured_warnings_for_test();
        assert!(
            warnings.is_empty(),
            "{} live events must not warn: {warnings:?}",
            events.len()
        );
        drop(events);
        drop(scope);
    });
}

#[test]
fn an_effect_nobody_disposes_still_warns() {
    on_main(|| {
        reset_sentinel(5);
        let src = Signal::new(0_i32);
        let mut retained = Vec::new();
        for _ in 0..20 {
            let src = src.clone();
            retained.push(guarded_root_effect(move || {
                let _ = src.get();
            }));
        }
        for _ in 0..20 {
            let src = src.clone();
            root_effect(move || {
                let _ = src.get();
            });
        }
        let rows = effect_rows();
        assert_eq!(
            rows.iter()
                .filter(|row| row.warned && row.live_count == 20)
                .count(),
            2,
            "a retained-handle site and a never-disposed site each hold 20 live \
             registrations and warn: {rows:?}"
        );
        drop(retained);
        SignalRuntime::flush();
        let rows = effect_rows();
        assert_eq!(
            rows.iter().map(|row| row.live_count).collect::<Vec<_>>(),
            vec![0, 20],
            "dropping the retained handles disposes their effects; the \
             forever-effects stay: {rows:?}"
        );
    });
}
