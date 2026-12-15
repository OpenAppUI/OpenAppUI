//! C-10 WITNESSES (A4) — debug leak sentinel: per-call-site LIVE cell counts
//! for default-scope mints + a once-per-site threshold warning.
//!
//! The sentinel (`openapp_signals::leak_sentinel`) records every mint into the
//! **default scope** (`Signal::new` outside any explicit scope) AND every
//! default-scope effect registration (`root_effect` / `root_effect_forever`)
//! against its `#[track_caller]` `Location`. When one site's live count crosses
//! a threshold (default 100, overridable) it emits a ONE-PER-SITE loud warning
//! naming `file:line` + the fix. Mints with a declared scope owner (an explicit
//! `SignalScope`) are NOT tracked — no warning, no row.
//!
//! **V2 premise (the load-bearing difference from V1).** A default-scope cell
//! is NOT immortal: the `Signal<T>` handle owns it, and the last handle's drop
//! reclaims it. So the signal-side count is LIVE, not monotonic — it is
//! decremented by `SignalToken::drop`. A loop that mints and drops therefore
//! leaks nothing and must NEVER warn (pinned from the other side by
//! `adv_v2_soak_stress::s12_…`); what warns is a site whose handles are being
//! RETAINED, which is what the witnesses below build.
//!
//! - **W10-1b** — the threshold warning fires EXACTLY ONCE for a site whose
//!   handles are retained, and the site's `live_count` falls back to zero once
//!   they are dropped.
//! - **W10-2** — ZERO warnings for scoped churn (the path the sentinel must
//!   ignore).
//! - **W10-3** — compile-parity: in a `--release` build the tracking compiles
//!   OUT (zero captured warnings, empty `site_table()`); in `debug` it fires.
//!   The SAME source compiles + passes in both build modes.
//!
//! Harness: singleton `on_main` worker (mirrors `tests/disposable_signal_soak.rs`).
//! Run with `-- --test-threads=1`. Each test `reset_for_test()`s the sentinel
//! first (the thread-local accumulates across `#[test]` fns on the worker).

use openapp_signals::leak_sentinel;

// In a `--release` build (`debug_assertions` off) only the compile-parity arm
// (`w10_3`) runs; every other witness asserting the sentinel FIRES is
// `#[cfg(debug_assertions)]`. `Signal` is still used by `w10_3`
// (a bare default-scope `Signal::new`), but `effect` / `root_effect_forever` /
// `SignalScope` are only touched by the debug-gated witnesses — hence unused in
// release. Gate the lint there; in a debug build every import is used.
#[cfg_attr(not(debug_assertions), allow(unused_imports))]
use openapp_signals::{guarded_effect, root_effect, Signal, SignalScope};

use openapp_test_worker::on_main;

// W10-1 (`threshold_warning_fires_once_for_leaky_site`) DELETED in v2: its
// subject was the sentinel hook at the `Signal::new_process_global` mint-site,
// an API removed by the signals-v2 redesign. The bare-`Signal::new` tracking
// hook keeps its own witness (W10-1b below).

/// W10-1b — the FLAGSHIP leak vector under V2: a BARE `Signal::new` called
/// OUTSIDE any explicit `SignalScope`, looped at ONE site, whose HANDLES ARE
/// RETAINED. That — not the mint itself — is what makes cells accumulate now
/// that a handle owns its cell, and it is what the sentinel must catch: the
/// once-per-site warning fires and a `MintKind::Signal` row carries the live
/// count.
///
/// The second half is the V2 half, and it is why this witness was rewritten in
/// lockstep with the decrement-aware sentinel: dropping the retained handles
/// must return the site's `live_count` to ZERO. A monotonic mint counter passes
/// the first half and fails the second, so the two arms together pin the fix
/// rather than the symptom. (The pure-churn face of the same property — a
/// mint/drop loop must never warn AT ALL — is pinned from the other side by
/// `adv_v2_soak_stress::s12_leak_sentinel_does_not_report_reclaimed_default_scope_mints_as_live`.)
///
/// Threshold lowered to 5 via the test hook so the loop is short; 20 RETAINED
/// mints at the SAME source line cross it.
///
/// This is the ONLY witness that proxies through the `Signal::new` production
/// hook (`signal.rs` `record_signal_mint`) and its `SignalToken::drop`
/// counterpart (`note_signal_reclaimed`). AP#18 revert-replay: delete the
/// `record_signal_mint` call in `Signal::new` and the first arm goes RED (no
/// warning, empty table); delete the `note_signal_reclaimed` call in
/// `SignalToken::drop` and the second arm goes RED (`live_count` stuck at 20)
/// — while W10-2/W10-2b/W10-2c/W10-3/W10-4 stay GREEN.
///
/// Band-aid-immune behavior index: the CAPTURED warning text (which must
/// prescribe a LIVE v2 idiom, never the deleted `new_disposable`) + its
/// exactly-one cardinality + the `MintKind::Signal` row's `live_count` on BOTH
/// sides of the drop.
#[cfg(debug_assertions)]
#[test]
fn w10_1b_bare_default_scope_signal_new_is_tracked() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        leak_sentinel::set_threshold_for_test(5);
        leak_sentinel::begin_capture_for_test();

        // A single leaky site: a plain `Signal::new` OUTSIDE any `SignalScope`,
        // whose handle is RETAINED — the accidental-hot-path accumulation the
        // card targets. Every mint is at THIS source line.
        let mut retained: Vec<Signal<i32>> = Vec::new();
        for i in 0..20_i32 {
            let s = Signal::new(i);
            // Exercise the cell so it is not dead-code-eliminated.
            assert_eq!(s.peek(), i);
            retained.push(s);
        }

        let warnings = leak_sentinel::take_captured_warnings_for_test();
        assert_eq!(
            warnings.len(),
            1,
            "a retained default-scope `Signal::new` site must warn EXACTLY once \
             (once-per-site); got {} warnings: {warnings:?}",
            warnings.len()
        );
        let w = &warnings[0];
        assert!(
            w.contains(file!()),
            "the warning must name the file:line of the leaky mint site; got: {w}"
        );
        assert!(
            w.contains("WeakSignal") || w.contains("downgrade") || w.contains("SignalScope"),
            "the warning must prescribe a LIVE v2 idiom (drop the handles / \
             WeakSignal / a SignalScope); got: {w}"
        );
        assert!(
            !w.contains("new_disposable"),
            "the warning must NOT prescribe `Signal::new_disposable` — that API was \
             DELETED by the v2 redesign, so the advice is unfollowable; got: {w}"
        );

        // The per-site table records the site with a Signal-kind LIVE count.
        let rows = leak_sentinel::site_table();
        let leaky: Vec<_> = rows
            .iter()
            .filter(|r| r.kind == leak_sentinel::MintKind::Signal && r.live_count >= 20)
            .collect();
        assert_eq!(
            leaky.len(),
            1,
            "exactly one Signal site should hold >= 20 live cells; rows={rows:?}"
        );
        assert!(leaky[0].warned, "the crossed site must be flagged warned");

        // ── V2: the count is LIVE, so releasing the handles releases the count.
        // No flush, no `drain_graveyard` — the decrement is tied to the LAST
        // HANDLE'S DROP, which is the instant the cell stops being reachable.
        drop(retained);

        let rows = leak_sentinel::site_table();
        let signal_live: usize = rows
            .iter()
            .filter(|r| r.kind == leak_sentinel::MintKind::Signal && r.file.ends_with(file!()))
            .map(|r| r.live_count)
            .sum();
        assert_eq!(
            signal_live, 0,
            "after every handle dropped, this file's Signal sites hold ZERO live \
             cells — the sentinel's count must be decrement-aware, not a monotonic \
             mint counter; rows={rows:?}"
        );
        // Releasing (and re-crossing, were it to happen) must not re-warn.
        let after = leak_sentinel::take_captured_warnings_for_test();
        assert!(
            after.is_empty(),
            "reclaiming cells must emit no warning at all; got: {after:?}"
        );
    });
}

/// W10-2 — ZERO warnings for SCOPED churn: the path the sentinel must IGNORE,
/// because the mint site declares its owner. It adds no row to the table and
/// never trips the threshold, even far past it.
///
/// RED at HEAD via source-presence. Band-aid-immune: a naive sentinel that
/// tracks EVERY mint (not just default-scope) would false-fire here.
///
/// Debug-only: asserts the (active) sentinel does NOT fire for reclaimable
/// churn — meaningful only when the tracking is compiled in.
#[cfg(debug_assertions)]
#[test]
fn w10_2_zero_warnings_for_scoped_and_disposable_churn() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        leak_sentinel::set_threshold_for_test(5);
        leak_sentinel::begin_capture_for_test();

        // Scoped churn: each SignalScope owns its mint and is swept on drop.
        for _ in 0..50_i32 {
            let scope = SignalScope::new();
            scope.run(|| {
                let s = Signal::new(0_i32);
                let _ = s.peek();
            });
            drop(scope);
        }
        // (v1's disposable-churn arm is gone with `Signal::new_disposable`; a
        // bare default-scope `Signal::new` is deliberately NOT substituted here
        // because that mint IS tracked — it is W10-1b's subject.)

        let warnings = leak_sentinel::take_captured_warnings_for_test();
        assert!(
            warnings.is_empty(),
            "scoped churn must NOT trip the sentinel (the mint site declares its \
             owner); got: {warnings:?}"
        );
        let rows = leak_sentinel::site_table();
        assert!(
            rows.is_empty(),
            "a scoped mint must not add any row to the default-scope table; rows={rows:?}"
        );
    });
}

/// W10-2 companion — a default-scope effect leak (`root_effect_forever` in a
/// loop) IS tracked (the C-4 class), and warns once. Debug-only (asserts the
/// tracking fires).
#[cfg(debug_assertions)]
#[test]
fn w10_2b_default_scope_effect_registrations_are_tracked() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        leak_sentinel::set_threshold_for_test(5);
        leak_sentinel::begin_capture_for_test();

        // (v2: plain `Signal::new` — the deleted `new_process_global` seam is
        // gone; a single mint stays below the threshold either way.)
        let src = Signal::new(0_i32);
        for _ in 0..20 {
            // Immortal default-scope effect at THIS site (the persisted /
            // fire-and-forget leak shape).
            root_effect({
                let src = src.clone();
                move || {
                    let _ = src.get();
                }
            });
        }

        let warnings = leak_sentinel::take_captured_warnings_for_test();
        assert_eq!(
            warnings.len(),
            1,
            "a default-scope effect leak site must warn once; got {warnings:?}"
        );
        let rows = leak_sentinel::site_table();
        assert!(
            rows.iter()
                .any(|r| r.kind == leak_sentinel::MintKind::Effect && r.live_count >= 20),
            "the effect leak site must be recorded in the table; rows={rows:?}"
        );
    });
}

/// W10-2c companion — a BARE default-scope `effect()` (registered OUTSIDE any
/// explicit `SignalScope`) is the C-4 `persisted_signal` recurrence class and IS
/// tracked: looped at one site it warns once and adds a `MintKind::Effect` row.
///
/// This is the ONLY witness that proxies through the `effect()` production hook
/// (`effect.rs` `record_effect_registration` on the default-resolved path), NOT
/// the `root_effect` / `root_effect_forever` seam (a SEPARATE hook + hunk that
/// W10-2b exercises). AP#18 revert-replay: delete the
/// `record_effect_registration` call in `effect()` and THIS test goes RED (no
/// warning, no Effect row) while W10-2b stays GREEN — proving the hunk is
/// independently witnessed. Debug-only (asserts the tracking fires).
///
/// The `effect()` handles are RETAINED: `MintKind::Effect` is a LIVE count
/// (decremented when an effect is disposed — D-09), so what climbs past the
/// threshold is a site whose effects nothing disposes.
#[cfg(debug_assertions)]
#[test]
fn w10_2c_bare_default_scope_effect_is_tracked() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        leak_sentinel::set_threshold_for_test(5);
        leak_sentinel::begin_capture_for_test();

        // (v2: plain `Signal::new` — the deleted `new_process_global` seam is
        // gone; a single mint stays below the threshold either way.)
        let src = Signal::new(0_i32);
        // A single leaky site: a plain `effect()` OUTSIDE any `SignalScope`
        // resolves to the immortal default scope (the C-4 recurrence shape).
        let mut retained = Vec::new();
        for _ in 0..20 {
            retained.push(guarded_effect({
                let src = src.clone();
                move || {
                    let _ = src.get();
                }
            }));
        }

        let warnings = leak_sentinel::take_captured_warnings_for_test();
        assert_eq!(
            warnings.len(),
            1,
            "a bare default-scope `effect()` leak site must warn once; got {warnings:?}"
        );
        let w = &warnings[0];
        assert!(
            w.contains(file!()),
            "the effect warning must name the file:line of the leaky site; got: {w}"
        );
        // The one warning must be the EFFECT-kind site (the single
        // `new_process_global` above is below threshold and never warns).
        let rows = leak_sentinel::site_table();
        assert!(
            rows.iter()
                .any(|r| r.kind == leak_sentinel::MintKind::Effect && r.live_count >= 20),
            "the bare-`effect()` leak site must be recorded as a MintKind::Effect row; rows={rows:?}"
        );
        drop(retained);
    });
}

/// W10-3 — compile-parity arm. The SAME source compiles + passes under BOTH
/// `debug` and `--release`. Under `debug` the sentinel fires; under `--release`
/// (`debug_assertions` off) the tracking is COMPILED OUT — the capture buffer
/// is never populated and `site_table()` is empty (zero release cost).
///
/// Run BOTH ways:
///   cargo test  -p openapp-signals --test leak_sentinel            (debug: fires)
///   cargo test --release -p openapp-signals --test leak_sentinel   (release: inert)
#[test]
fn w10_3_release_build_compiles_tracking_out() {
    on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(
                registry,
                openapp_signals::__test_resets(),
            )
            .expect("register reset owners");
            registry
                .reset_selected(&["openapp_signals::leak_sentinel"])
                .expect("reset after fixture teardown")
        };
        leak_sentinel::set_threshold_for_test(5);
        leak_sentinel::begin_capture_for_test();

        // (v2: a bare default-scope `Signal::new` is the tracked mint — the
        // deleted `new_process_global` seam this arm formerly exercised is
        // gone; the compile-parity subject is the tracking itself.)
        //
        // The handles are RETAINED: under v2 the count is LIVE, so a
        // mint-and-drop loop nets to zero and would never cross the threshold —
        // this arm needs the debug build to actually FIRE for its parity claim
        // to mean anything.
        let mut retained: Vec<Signal<i32>> = Vec::new();
        for i in 0..20_i32 {
            let s = Signal::new(i);
            let _ = s.peek();
            retained.push(s);
        }

        let warnings = leak_sentinel::take_captured_warnings_for_test();
        let rows = leak_sentinel::site_table();
        drop(retained);

        #[cfg(debug_assertions)]
        {
            assert_eq!(
                warnings.len(),
                1,
                "debug build: the sentinel must fire once for the leaky site"
            );
            assert!(
                !rows.is_empty(),
                "debug build: the site table must record the leaky mint site"
            );
        }
        #[cfg(not(debug_assertions))]
        {
            assert!(
                warnings.is_empty(),
                "release build: the tracking must be COMPILED OUT — zero warnings, \
                 zero release cost; got: {warnings:?}"
            );
            assert!(
                rows.is_empty(),
                "release build: site_table() must be empty (tracking compiled out); rows={rows:?}"
            );
        }
    });
}
