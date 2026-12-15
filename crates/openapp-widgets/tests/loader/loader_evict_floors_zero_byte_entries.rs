//! signal-lifetime capstone — P1-1 (zero-byte cost floor) + P2-2 (bounded
//! in-flight eviction exemption) for the URL-image bounded registry.
//!
//! The A2 byte-budget bound only counts an entry's DECODED pixel footprint.
//! `Loading` and `Failed` entries decode to ZERO bytes, so before this fix:
//!
//!  - **P1-1:** a stream of distinct FAILING URLs each reported 0 bytes, never
//!    raised the total, never tripped eviction — the registry (one
//!    `DisposableSignal` cell + `Entry` + map slot per URL) grew UNBOUNDED, a
//!    direct counterexample to the no-unbounded-leaks guarantee. The fix charges
//!    every entry a nominal `max(decoded_bytes, URL_IMAGE_ENTRY_COST_FLOOR)`, so
//!    zero-pixel entries create budget pressure too.
//!  - **P2-2:** an `in_flight` entry was PERMANENTLY exempt from auto eviction.
//!    If `arrive` never ran (a hung fetch with no timeout, or a torn-down
//!    spawner) the entry pinned its cell forever. The fix BOUNDS the exemption:
//!    an in-flight entry aged past `URL_IMAGE_IN_FLIGHT_EVICT_AGE` clock ticks
//!    (or with no spawner installed) rejoins the eviction-eligible set under the
//!    same zero-subscriber predicate.
//!
//! # RED-for-the-right-reason (AP#18 revert-replay — house source-presence idiom
//! # for a leak gate that needs new production seams)
//!
//! Both gates reference production constants/logic that DID NOT EXIST at the
//! parent HEAD (`URL_IMAGE_ENTRY_COST_FLOOR`, `URL_IMAGE_IN_FLIGHT_EVICT_AGE`,
//! the floored fold, and the bounded-exemption predicate), so RED is confirmed
//! by revert-replay, not compile-fail:
//!
//!  - Revert the `.max(URL_IMAGE_ENTRY_COST_FLOOR)` in `entry_budget_cost` →
//!    `distinct_failing_urls_are_bounded_by_the_cost_floor` climbs to `len == N`
//!    → RED. Restore → GREEN.
//!  - Revert `in_flight_evictable` to `!e.in_flight` →
//!    `stuck_in_flight_entries_age_out_of_the_exemption` climbs to `len == N` →
//!    RED. Restore → GREEN.
//!
//! Each gate reads the REAL registry length + the REAL signal-cell count, so a
//! band-aid that trims one index without freeing the other cannot green it.
//!
//! # Hermetic
//!
//! `file://` URLs to NON-EXISTENT paths route through `fetch_blocking`'s native
//! file scheme and resolve to `Failed` with NO network and NO `HttpClient`. The
//! aged-out gate never drains the arrival queue, so every entry stays `Loading`
//! + `in_flight` — modelling the "`arrive` never runs" hang exactly.

#[allow(unused_imports)]
use crate::loader_support;

use loader_support::on_main;
use openapp_paint::ImageSource;
use openapp_signals::SignalRuntime;
use openapp_widgets::url_image_loader::{
    set_byte_budget_for_test, url_image_clear, url_image_registry_len_for_test, url_image_state,
    URL_IMAGE_ENTRY_COST_FLOOR, URL_IMAGE_IN_FLIGHT_EVICT_AGE,
};

/// A distinct `file://` URL to a NON-EXISTENT path under `dir` (distinct key →
/// distinct entry; resolves to `Failed` since the file is absent).
fn missing_file_src(dir: &std::path::Path, i: usize) -> ImageSource {
    let path = dir.join(format!("missing-{i}.png"));
    ImageSource::Url(url::Url::from_file_path(&path).expect("temp path is absolute"))
}

// ─────────────────────────────────────────────────────────────────────────
// P1-1 — distinct FAILING urls are bounded by the per-entry cost floor.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn distinct_failing_urls_are_bounded_by_the_cost_floor() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        openapp_async::install_spawner(openapp_async::noop_spawner());

        // Budget = a handful of entries' worth of the per-entry FLOOR. Each
        // Failed entry decodes to 0 bytes but is charged FLOOR, so eviction
        // bounds the registry near budget/FLOOR. (Without the floor the total
        // would stay 0 and the registry would grow to N.)
        const SLOTS: usize = 8;
        set_byte_budget_for_test(SLOTS * URL_IMAGE_ENTRY_COST_FLOOR);

        let dir = tempfile::tempdir().expect("tempdir");
        let baseline = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        const N: usize = 300;
        for i in 0..N {
            let src = missing_file_src(dir.path(), i);
            let _ = url_image_state(&src); // mint + kick (noop: sync fetch → Err → queued)
            openapp_async::drain_main_thread_queue(); // arrive → Failed → evict
        }

        // Sanity: the URLs really did resolve to Failed (0 decoded bytes), so
        // the bound below is enforced by the FLOOR, not by decoded pixels.
        let last = missing_file_src(dir.path(), N - 1);
        assert!(
            matches!(
                url_image_state(&last),
                openapp_widgets::url_image_loader::UrlImageState::Failed(_)
                    | openapp_widgets::url_image_loader::UrlImageState::Loading
            ),
            "the missing-file urls resolve to Failed (never Ready)"
        );

        let len = url_image_registry_len_for_test();
        assert!(
            len <= SLOTS + 4,
            "distinct FAILING urls must be bounded by the byte-cost floor, not \
             grow to N={N}: len={len}"
        );
        let grown = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        } - baseline;
        assert!(
            grown < 32,
            "signal cells for failing urls must be reclaimed, not leaked +{N}: grew by {grown}"
        );

        url_image_clear();
        drop(dir);
    });
}

// ─────────────────────────────────────────────────────────────────────────
// P2-2 — stuck in-flight entries age out of the exemption (registry bounded
//        by the age window, NOT by N, even though `arrive` never runs).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn stuck_in_flight_entries_age_out_of_the_exemption() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_widgets::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_widgets::url_image_loader"])
                .expect("reset after fixture teardown")
        };
        openapp_async::install_spawner(openapp_async::noop_spawner());

        // One-slot budget → constant eviction pressure.
        set_byte_budget_for_test(URL_IMAGE_ENTRY_COST_FLOOR);

        let dir = tempfile::tempdir().expect("tempdir");
        let baseline = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        // Mint many distinct entries but NEVER drain — every `arrive` stays
        // queued, so every entry is permanently `Loading` + `in_flight`. Under
        // the permanent exemption NONE would be evictable and the registry would
        // grow to N; the bounded exemption ages the oldest ones out.
        const N: usize = 1200;
        for i in 0..N {
            let src = missing_file_src(dir.path(), i);
            let _ = url_image_state(&src); // mint + kick; arrive queued, NOT drained
        }

        let len = url_image_registry_len_for_test();
        assert!(
            len < N / 2,
            "aged-out in-flight entries must bound the registry well below N={N}: len={len}"
        );
        // Steady-state retention tracks the age window (~AGE/2 entries), a
        // constant independent of N.
        assert!(
            len <= URL_IMAGE_IN_FLIGHT_EVICT_AGE as usize,
            "in-flight retention tracks the age window, not N: len={len} \
             (age window = {URL_IMAGE_IN_FLIGHT_EVICT_AGE})"
        );
        let grown = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        } - baseline;
        assert!(
            grown <= URL_IMAGE_IN_FLIGHT_EVICT_AGE as usize + 8,
            "in-flight cells reclaimed once aged out, not leaked +{N}: grew by {grown}"
        );

        // Drain the queued-arrival backlog: each arrive for an already-evicted
        // key is a strict no-op (REORDER). Leaves a clean process.
        openapp_async::drain_main_thread_queue();
        url_image_clear();
        drop(dir);
    });
}
