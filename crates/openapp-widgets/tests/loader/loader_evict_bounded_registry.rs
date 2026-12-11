//! signal-lifetime refactor C-3 — the url_image bounded registry witnesses.
//!
//! The v0.1 loader minted one immortal `Signal::new_process_global` per distinct
//! URL and NEVER evicted, so a long-lived app that cycled through many images
//! (a feed, a gallery, avatar rotation) leaked one cell + its decoded pixels per
//! URL forever. C-3 makes each cell a reclaimable `DisposableSignal` owned solely
//! by the registry and bounds the registry by a DECODED-BYTE budget (owner
//! amendment A2 — the memory guarantee is a number the owner picks, not a
//! function of image dimensions), evicting the least-recently-touched
//! zero-widget-subscriber entries under pressure via SET-THEN-DISPOSE.
//!
//! # RED-for-the-right-reason (AP#18, not compile-fail — house source-presence
//! idiom for a leak gate that needs new __test-support seams)
//!
//! The leak gate [`evict_soak_bounds_decoded_bytes_and_cells`] asserts the REAL
//! byte + cell bound. It cannot compile at HEAD (the eviction seams are this
//! card's delta), so RED is confirmed by AP#18 revert-replay: neuter the two
//! `evict_to_budget()` call sites in `url_image_loader.rs` (make eviction a
//! no-op) and the byte total climbs to `250 * decoded_bytes` while
//! `signal_count` climbs by ~250 → RED on both the byte index AND the cell
//! index. Restore → GREEN. The assertion reads the true decoded-byte total (not
//! an entry count), so a band-aid that trims entry count without freeing pixels
//! cannot green it.
//!
//! # One binary, one HTTP client
//!
//! All `#[test]` fns share this file's process, and
//! `openapp_net::install_http_client` is FIRST-install-wins, so the injected
//! client (fixed [`IMG_W`]×[`IMG_H`] PNG + a shared execute counter) is installed
//! exactly ONCE via [`shared_client`] and each test resets the counter. Every
//! entry therefore decodes to the same known [`BYTES_PER`] footprint regardless
//! of test order.

#[allow(unused_imports)]
use crate::loader_support;

use std::num::NonZeroU64;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

use loader_support::{install_fake_client, ok_body, on_main};
use openapp_geo::WidgetId;
use openapp_paint::test_support::fixtures::sample_png_bytes;
use openapp_paint::ImageSource;
use openapp_signals::{FieldTag, SignalRuntime};
use openapp_widgets::url_image_loader::{
    invalidate, set_byte_budget_for_test, url_image_clear, url_image_decoded_bytes_for_test,
    url_image_evict, url_image_registry_len_for_test, url_image_state, UrlImageState,
};

/// Fixed decoded dimensions for the shared injected client: 8×8 RGBA.
const IMG_W: u32 = 8;
const IMG_H: u32 = 8;
/// Decoded footprint per entry (`w * h * 4`).
const BYTES_PER: usize = (IMG_W as usize) * (IMG_H as usize) * 4; // 256

static CLIENT_CALLS: OnceLock<Arc<AtomicUsize>> = OnceLock::new();

/// Install the process-singleton injected client (idempotent; first-install
/// wins) and return its shared execute counter. Every URL gets the same
/// [`IMG_W`]×[`IMG_H`] PNG, so all entries share the [`BYTES_PER`] footprint.
/// Must be called on the `on_main` worker thread (installs the process-global
/// client + touches the signals runtime).
fn shared_client() -> Arc<AtomicUsize> {
    CLIENT_CALLS
        .get_or_init(|| {
            let png = sample_png_bytes(IMG_W, IMG_H, [200, 40, 40, 255]);
            install_fake_client(move |_req| ok_body(png.clone()))
        })
        .clone()
}

/// Reset the registry + the shared execute counter for a clean per-test start.
fn reset() -> Arc<AtomicUsize> {
    {
        let registry = &mut openapp_test_worker::reset_registry::Registry::new();
        openapp_test_worker::reset_registry::declare(registry, openapp_widgets::__test_resets())
            .expect("register reset owners");
        registry
            .reset_selected(&["openapp_widgets::url_image_loader"])
            .expect("reset after fixture teardown")
    };
    openapp_async::install_spawner(openapp_async::noop_spawner());
    let calls = shared_client();
    calls.store(0, Ordering::SeqCst);
    calls
}

/// A distinct `https://` source per index (distinct key → distinct entry).
fn src(i: usize) -> ImageSource {
    ImageSource::Url(url::Url::parse(&format!("https://img.example/{i}.png")).expect("url"))
}

fn wid(raw: u64) -> WidgetId {
    WidgetId::from_raw(NonZeroU64::new(raw).unwrap())
}

/// Subscribe `widget` to `s`'s loader cell exactly as a widget paint would: read
/// [`url_image_state`] under a widget-tracking scope. The `.get()` inside
/// registers the `(widget, PaintOnly)` signal-side edge that the eviction
/// predicate counts. Returns the current state.
fn paint_subscribe(widget: WidgetId, s: &ImageSource) -> UrlImageState {
    let _g = SignalRuntime::push_widget_tracking(widget, FieldTag::PaintOnly);
    url_image_state(s)
}

// ─────────────────────────────────────────────────────────────────────────
// W3-1 — THE LEAK GATE. Byte-budget bound + cell bound + subscribed entry
//        survives. (byte index + cell index + behavior index)
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn evict_soak_bounds_decoded_bytes_and_cells() {
    on_main(|| {
        let _calls = reset();

        // Budget = 4 images' worth of decoded bytes.
        const SLOTS: usize = 4;
        let budget = SLOTS * BYTES_PER; // 1024
        set_byte_budget_for_test(budget);

        let baseline_cells = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };

        // One entry gets a PERMANENT widget subscription (index 0) — it must
        // never be auto-evicted and must stay Ready across the whole soak.
        let sub = src(0);
        let _ = paint_subscribe(wid(1), &sub);
        openapp_async::drain_main_thread_queue();
        assert!(
            matches!(url_image_state(&sub), UrlImageState::Ready(_)),
            "the subscribed entry decodes to Ready before the soak"
        );

        // Drive 250 DISTINCT further URLs to terminal, each mint+kick+drain.
        const N: usize = 250;
        for i in 1..=N {
            let s = src(i);
            let _ = url_image_state(&s); // mint + kick
            openapp_async::drain_main_thread_queue(); // arrive → Ready → evict
        }

        // (byte index) — the REAL guarantee: decoded bytes never exceed budget.
        let bytes = url_image_decoded_bytes_for_test();
        assert!(
            bytes <= budget,
            "decoded-byte total must stay within the byte budget: {bytes} > {budget} \
             (unbounded would be ~{})",
            (N + 1) * BYTES_PER
        );

        // (cell index) — cells are reclaimed, not leaked. Unbounded would be
        // ~N+1 new cells; bounded is at most the surviving working set.
        let grown = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        } - baseline_cells;
        assert!(
            grown < 32,
            "signal cells must be bounded by the working set, not +{N}: grew by {grown}"
        );
        // Every entry here is Ready (256 B), so the byte budget also bounds the
        // entry count near budget/BYTES_PER (A2: entry-count is NOT the cap —
        // this holds only because there are no 0-byte entries in this soak).
        assert!(
            url_image_registry_len_for_test() <= SLOTS + 2,
            "with all-Ready entries the byte budget bounds the entry count too: {}",
            url_image_registry_len_for_test()
        );

        // (behavior index) — the still-subscribed entry was NEVER auto-evicted:
        // it is still Ready (a cell-count-only gate would false-green if this
        // painting entry had been thrown out).
        assert!(
            matches!(url_image_state(&sub), UrlImageState::Ready(_)),
            "the live-subscribed entry must never be auto-evicted — still Ready"
        );

        SignalRuntime::unregister_widget_subscriptions(None, wid(1));
        url_image_clear();
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W3-2 — evicted mid-flight: a late `arrive` for an evicted key is a strict
//        no-op (REORDER lookup-before-decode). No panic, no resurrection.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn evicted_mid_flight_arrival_is_noop() {
    on_main(|| {
        let _calls = reset();

        let baseline_cells = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };
        let s = src(1);
        let _ = url_image_state(&s); // mint + kick; `arrive` is queued, not run
        assert_eq!(url_image_registry_len_for_test(), 1);

        // Evict BEFORE draining the queued arrival.
        assert!(
            url_image_evict(&s),
            "evict removes the present in-flight entry"
        );
        assert_eq!(url_image_registry_len_for_test(), 0);

        // Drain: the queued `arrive` finds the key ABSENT → returns, no decode,
        // no resurrection, no panic.
        openapp_async::drain_main_thread_queue();
        assert_eq!(
            url_image_registry_len_for_test(),
            0,
            "an arrival for an evicted key must not resurrect the entry"
        );
        assert_eq!(
            {
                SignalRuntime::drain_graveyard();
                SignalRuntime::signal_count()
            },
            baseline_cells,
            "the evicted cell is reclaimed and never re-minted by the late arrival"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W3-3 — re-request after evict re-fetches on a fresh cell (dedup not poisoned).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn rerequest_after_evict_refetches() {
    on_main(|| {
        let calls = reset();

        let s = src(1);
        let _ = url_image_state(&s);
        openapp_async::drain_main_thread_queue();
        assert!(matches!(url_image_state(&s), UrlImageState::Ready(_)));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        assert!(url_image_evict(&s));

        // Re-resolve: a FRESH Loading cell (evict removed the terminal one), so a
        // NEW fetch is kicked — the dedup-by-presence is not poisoned.
        assert!(
            matches!(url_image_state(&s), UrlImageState::Loading),
            "a re-request after evict starts from a fresh Loading cell"
        );
        openapp_async::drain_main_thread_queue();
        assert!(matches!(url_image_state(&s), UrlImageState::Ready(_)));
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "the re-request kicked a SECOND real fetch (dedup not poisoned by the evict)"
        );

        url_image_clear();
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W3-4 / W3-6 — explicit evict of a LIVE-subscribed entry is SET-THEN-DISPOSE:
//   the subscriber wake lands on PENDING_WIDGET_DIRTY (so a repaint self-heals),
//   and the disposed cell is NOT left in the computation-side dirty_signals
//   queue (the wake rides the widget queue exclusively).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn explicit_evict_of_subscribed_entry_sets_then_disposes() {
    on_main(|| {
        let calls = reset();

        let s = src(1);
        let w = wid(7);
        let _ = paint_subscribe(w, &s); // subscribe the widget to the cell
        openapp_async::drain_main_thread_queue();
        assert!(matches!(url_image_state(&s), UrlImageState::Ready(_)));

        // Start from a clean widget-dirty queue so only the evict's wake shows.
        SignalRuntime::clear_pending_widget_dirty();
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        assert!(url_image_evict(&s), "evict removes the subscribed entry");

        // V2: evict drops the registry's owning handle, which QUEUES the cell
        // on the graveyard — the dispose (and its dirty_signals scrub) lands at
        // the next drain, where v1's guard disposed synchronously inside evict.
        // Drain now so the assertions below observe the post-dispose state the
        // contract is actually about; the transient pre-drain dirty entry is
        // harmless (the cell is still live until the drain).
        SignalRuntime::drain_graveyard();

        // SET-THEN-DISPOSE ordering: the `set(Loading)` BEFORE dispose enqueued
        // the subscriber's wake onto PENDING_WIDGET_DIRTY, and the dispose (which
        // never touches that queue) left it intact.
        let dirty = SignalRuntime::peek_pending_widget_dirty();
        assert!(
            dirty.iter().any(|(id, _)| *id == w),
            "the subscriber wake must survive the dispose on PENDING_WIDGET_DIRTY: {dirty:?}"
        );
        // Contract (W3-6): the wake rides the WIDGET queue exclusively — the
        // disposed cell is not stranded in the computation-side dirty_signals.
        assert!(
            SignalRuntime::dirty_signals_detail_for_test().is_empty(),
            "no computation-side dirty entry for the disposed cell (wake rides \
             PENDING_WIDGET_DIRTY exclusively)"
        );

        // Self-heal: the entry is gone; a repaint re-resolves → re-mints → re-kicks.
        SignalRuntime::clear_pending_widget_dirty();
        assert_eq!(url_image_registry_len_for_test(), 0);
        assert!(matches!(url_image_state(&s), UrlImageState::Loading));
        openapp_async::drain_main_thread_queue();
        assert!(matches!(url_image_state(&s), UrlImageState::Ready(_)));
        assert_eq!(
            calls.load(Ordering::SeqCst),
            2,
            "the self-heal re-kicked exactly one fresh fetch"
        );

        SignalRuntime::unregister_widget_subscriptions(None, w);
        url_image_clear();
    });
}

// ─────────────────────────────────────────────────────────────────────────
// W3-5 — live subscribers are NEVER auto-evicted (no refetch, no thrash);
//        only after their subscriptions drop do the dead entries age out.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn live_subscribers_never_auto_evicted_dead_entries_do() {
    on_main(|| {
        let calls = reset();

        // Budget only fits 4 images, but 8 are painted+subscribed.
        set_byte_budget_for_test(4 * BYTES_PER);

        // 8 distinct paint-subscribed images, distinct widget ids.
        for i in 0..8usize {
            let _ = paint_subscribe(wid(100 + i as u64), &src(i));
            openapp_async::drain_main_thread_queue();
        }

        // ALL 8 survive despite the byte total (8 images) being double the
        // budget — a live-subscribed entry is never auto-evicted.
        assert_eq!(
            url_image_registry_len_for_test(),
            8,
            "no live-subscribed entry may be auto-evicted even over budget"
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            8,
            "exactly one fetch per image — no eviction/refetch thrash"
        );
        for i in 0..8usize {
            assert!(
                matches!(url_image_state(&src(i)), UrlImageState::Ready(_)),
                "subscribed image {i} stays Ready (no thrash)"
            );
        }

        // Drop 4 subscriptions → those 4 become dead (zero widget subscribers).
        for i in 0..4usize {
            SignalRuntime::unregister_widget_subscriptions(None, wid(100 + i as u64));
        }
        // Insert a 9th image, pushing further over budget → the 4 DEAD entries
        // age out; the 4 still-subscribed ones stay.
        let _ = paint_subscribe(wid(200), &src(8));
        openapp_async::drain_main_thread_queue();

        for i in 4..8usize {
            assert!(
                matches!(url_image_state(&src(i)), UrlImageState::Ready(_)),
                "still-subscribed image {i} must survive eviction"
            );
        }
        // The 4 dead entries evicted, so the registry shrank from 9.
        assert!(
            url_image_registry_len_for_test() < 9,
            "the 4 dead (unsubscribed) entries must age out under budget pressure: {}",
            url_image_registry_len_for_test()
        );
        assert_eq!(
            calls.load(Ordering::SeqCst),
            9,
            "the 9th image fetched once; the 4 survivors did NOT refetch"
        );

        // Cleanup.
        for i in 4..8usize {
            SignalRuntime::unregister_widget_subscriptions(None, wid(100 + i as u64));
        }
        SignalRuntime::unregister_widget_subscriptions(None, wid(200));
        url_image_clear();
    });
}

// ─────────────────────────────────────────────────────────────────────────
// url_image_clear purges every entry (app-level logout / rotation).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn clear_purges_all_entries_and_reclaims_cells() {
    on_main(|| {
        let _calls = reset();

        let baseline = {
            SignalRuntime::drain_graveyard();
            SignalRuntime::signal_count()
        };
        for i in 0..6usize {
            let _ = url_image_state(&src(i));
            openapp_async::drain_main_thread_queue();
        }
        assert_eq!(url_image_registry_len_for_test(), 6);

        url_image_clear();
        assert_eq!(
            url_image_registry_len_for_test(),
            0,
            "clear empties the registry"
        );
        assert_eq!(
            {
                SignalRuntime::drain_graveyard();
                SignalRuntime::signal_count()
            },
            baseline,
            "clear reclaims every cell (no leaked immortal signals)"
        );
        // total no-op safety: invalidate after clear re-mints (absent-arm).
        invalidate(&src(0));
        assert_eq!(url_image_registry_len_for_test(), 1);
        url_image_clear();
    });
}
