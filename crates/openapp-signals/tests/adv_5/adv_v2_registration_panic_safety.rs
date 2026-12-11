//! **Card A companions — owner-first registration + leak-sentinel parity for
//! `derived` output cells.**
//!
//! `tests/adv_break_v2.rs` `r1`-`r4` pin the headline F-A contract (a panic in
//! a `derived` / `effect` registration run leaks neither half) and
//! `tests/adv_break_v2_wave2.rs` `n3` pins the N3 increment (a default-scope
//! `derived` output cell gets a leak-sentinel row at all). This file pins the
//! parts of the same fix those two do NOT reach, each of which a plausible
//! "make the witness pass" edit would break:
//!
//!   * **A1** — the sentinel's `derived` count is DECREMENT-aware, exactly like
//!     `Signal::new`'s. `n3` alone is satisfied by a monotonic counter, which
//!     would libel every mint-and-drop `derived` site.
//!   * **A2** — the row is attributed to the USER's `derived(..)` call site,
//!     not to `derived.rs` / `signal.rs`. A recording hook without the
//!     `#[track_caller]` chain files every derived in the framework under one
//!     useless row.
//!   * **A3** — the default-scope FILTER still holds: a `derived` inside an
//!     explicit `SignalScope` has a declared owner and gets no row.
//!   * **A4** — F-A × N3: a registration panic must not leave a PHANTOM live
//!     count behind. This is the sharpest single statement of the fix — the
//!     sentinel's count only returns to zero if a real owning token existed to
//!     be dropped on the unwind path.
//!   * **A5** — reclaim/sweep composition in the ORDER `r1` does not exercise:
//!     the graveyard drain retires the panicked derived's computation via the
//!     producer back-link FIRST, and the owning scope's later sweep of the same
//!     (now-dead) key must be a clean no-op.
//!
//! Counting discipline is the house `adv_v2_*` idiom: deltas against a
//! per-test `settled()` baseline taken after a drain, both cell and computation
//! counts pinned.

use std::cell::Cell;
use std::panic::AssertUnwindSafe;
use std::rc::Rc;

use openapp_signals::leak_sentinel::{self, MintKind};
use openapp_signals::{derived, ReadSignal, Signal, SignalRuntime, SignalScope};

// =========================================================================
// Singleton `on_main` worker — pins the runtime to ONE thread (house idiom).
// =========================================================================

use openapp_test_worker::on_main;

/// `(signal cells, computation cells)` AFTER a graveyard drain.
fn settled() -> (usize, usize) {
    SignalRuntime::drain_graveyard();
    (
        SignalRuntime::signal_count(),
        SignalRuntime::computation_count(),
    )
}

/// Run `f`, swallowing an expected panic, with the default hook muted.
/// Returns `true` if `f` panicked.
fn expect_panic<F: FnOnce()>(f: F) -> bool {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let r = std::panic::catch_unwind(AssertUnwindSafe(f));
    std::panic::set_hook(prev);
    r.is_err()
}

/// Total `live_count` across every `MintKind::Signal` row this file minted.
/// Filtering by file keeps sibling crates' rows (and any pre-`reset` residue)
/// out of the sum.
fn live_signal_cells_from_this_file() -> usize {
    leak_sentinel::site_table()
        .iter()
        .filter(|r| r.kind == MintKind::Signal && r.file.ends_with(file!()))
        .map(|r| r.live_count)
        .sum()
}

// =========================================================================
// A1 — the sentinel's `derived` count is LIVE, not monotonic.
// =========================================================================
//
// N3 made `allocate_signal_cell` record its mint. The reclaim half must be
// symmetric: `SignalToken::drop` already calls `note_signal_reclaimed` for
// every cell it buries, so a `derived` output cell decrements the same row a
// `Signal::new` cell would. Without this arm, "record the mint" could ship as
// a monotonic counter that reports a healthy mint-and-drop `derived` site as a
// leak — the exact libel the D5 decrement-awareness redesign removed for
// `Signal::new`.
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). DEBUG-ONLY BY
// DESIGN: every observable below is a `leak_sentinel` row, and the sentinel is
// `#[cfg(debug_assertions)]` end to end — in a release build `site_table()` is
// a documented inert stub returning an empty `Vec` and the `record_*` hooks do
// not exist at all (`leak_sentinel.rs`, "Zero release cost — the
// `debug_assertions` gate"). Un-gated, this test asserted a debug diagnostic
// against a build that deliberately does not carry it. The RELEASE side of the
// same contract — the table is empty, and nothing warns — is pinned by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[cfg(debug_assertions)]
#[test]
fn a1_derived_output_cell_sentinel_count_is_decrement_aware() {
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
        let (sig0, comp0) = settled();
        assert_eq!(
            live_signal_cells_from_this_file(),
            0,
            "sentinel starts clean"
        );

        let src = Signal::new(1_i32);
        assert_eq!(
            live_signal_cells_from_this_file(),
            1,
            "the `Signal::new` control is recorded"
        );

        let mut kept = Vec::new();
        for i in 0..10_i32 {
            let src = src.clone();
            kept.push(derived(move || src.get() + i));
        }
        assert_eq!(
            live_signal_cells_from_this_file(),
            11,
            "N3 increment: src + 10 derived output cells"
        );

        // The decrement is tied to the LAST HANDLE'S DROP — no flush, no drain
        // required, exactly as for a `Signal::new` cell.
        drop(kept);
        assert_eq!(
            live_signal_cells_from_this_file(),
            1,
            "every `derived` handle dropped ⇒ its site's live count falls back \
             to zero, leaving only the `Signal::new` control. A monotonic \
             counter would still read 11 and would report a perfectly healthy \
             mint-and-drop `derived` site as a leak."
        );

        // The control's own clones live on inside the ten (not-yet-disposed)
        // recompute closures, so its row only clears once the drain retires
        // them — the drain being V2's single reclaim point.
        drop(src);
        assert_eq!(
            settled(),
            (sig0, comp0),
            "ground truth agrees: the graph is back to baseline"
        );
        assert_eq!(
            live_signal_cells_from_this_file(),
            0,
            "and the control decrements once the reclaimed computations release \
             the clones their closures captured"
        );
    });
}

// =========================================================================
// A2 — the row names the USER's `derived(..)` site, not the crate's internals.
// =========================================================================
//
// The diagnostic's entire value is "which line of YOUR code accumulates cells".
// A recording hook that files the location of `allocate_signal_cell`'s call
// inside `derived.rs` — or of the `Location::caller()` inside `signal.rs` —
// gives every `derived` in the framework one shared, useless row. The
// attribution rides a `#[track_caller]` chain (`derived` → `allocate_signal_cell`),
// which this pins from the outside.
// RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). DEBUG-ONLY BY
// DESIGN: every observable below is a `leak_sentinel` row, and the sentinel is
// `#[cfg(debug_assertions)]` end to end — in a release build `site_table()` is
// a documented inert stub returning an empty `Vec` and the `record_*` hooks do
// not exist at all (`leak_sentinel.rs`, "Zero release cost — the
// `debug_assertions` gate"). Un-gated, this test asserted a debug diagnostic
// against a build that deliberately does not carry it. The RELEASE side of the
// same contract — the table is empty, and nothing warns — is pinned by
// `spec_release-profile_debug_only_diagnostics_are_absent_by_design.rs`.
#[cfg(debug_assertions)]
#[test]
fn a2_derived_sentinel_row_is_attributed_to_the_callers_source_line() {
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
        let src = Signal::new(1_i32);

        let src_for_derived = src.clone();
        // Keep the call on ONE line directly under the `line!()` so the
        // expected location is unambiguous.
        let call_line = line!() + 1;
        let d = derived(move || src_for_derived.get() * 3);

        let rows = leak_sentinel::site_table();
        let mine: Vec<_> = rows
            .iter()
            .filter(|r| {
                r.kind == MintKind::Signal && r.file.ends_with(file!()) && r.line == call_line
            })
            .collect();
        assert_eq!(
            mine.len(),
            1,
            "the derived output cell must be filed against THIS file's \
             `derived(..)` call at line {call_line}; rows={rows:?}"
        );
        assert_eq!(mine[0].live_count, 1, "and it holds exactly that one cell");
        assert!(
            !rows
                .iter()
                .any(|r| r.kind == MintKind::Signal && r.file.ends_with("derived.rs"))
                && !rows
                    .iter()
                    .any(|r| r.kind == MintKind::Signal && r.file.ends_with("signal.rs")),
            "no row may be attributed to the crate's own source — that is the \
             shape a missing `#[track_caller]` link produces; rows={rows:?}"
        );

        drop(d);
        drop(src);
    });
}

// =========================================================================
// A3 — the default-scope FILTER still holds for `derived`.
// =========================================================================
//
// The sentinel is a diagnostic for mints whose owner is NOT declared at the
// mint site. A `derived` inside an explicit `SignalScope` has one, so it must
// add no row — same rule `Signal::new` has always followed. Recording
// unconditionally would drown the table in rows that are by construction fine.
#[test]
fn a3_scoped_derived_adds_no_sentinel_row() {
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
        let (sig0, comp0) = settled();

        let src = Signal::new(1_i32);
        let before = live_signal_cells_from_this_file();

        {
            let scope = SignalScope::new();
            let kept: Vec<ReadSignal<i32>> = scope.run(|| {
                (0..10_i32)
                    .map(|i| {
                        let src = src.clone();
                        derived(move || src.get() + i)
                    })
                    .collect()
            });
            assert_eq!(
                SignalRuntime::signal_count(),
                sig0 + 11,
                "the 10 scoped derived cells really exist"
            );
            assert_eq!(
                live_signal_cells_from_this_file(),
                before,
                "a `derived` inside an explicit `SignalScope` has a declared \
                 owner and must add NO sentinel row"
            );
            drop(kept);
        }

        drop(src);
        assert_eq!(settled(), (sig0, comp0));
    });
}

// =========================================================================
// A4 — F-A × N3: a registration panic leaves no PHANTOM live count.
// =========================================================================
//
// The two findings meet here. Now that a default-scope `derived` increments a
// sentinel row at allocation, the row's decrement depends on a real owning
// token existing to be dropped. Under the pre-fix ordering the token was minted
// AFTER the tracked run, so a panic in that run left the row pinned at 1
// forever — the diagnostic would have reported a permanent leak that no user
// action could clear (correctly, in fact: the cell WAS immortal). Owner-first
// ordering is what makes both the graph count and the sentinel count return to
// baseline.
#[test]
fn a4_registration_panic_leaves_no_phantom_sentinel_count() {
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
        let (sig0, comp0) = settled();

        let src = Signal::new(1_i32);
        // RELEASE-PROFILE CLASSIFICATION (open-ledger card 7 fix-tail). The
        // SENTINEL half of this test — and only that half — is
        // `#[cfg(debug_assertions)]` machinery: `site_table()` is a documented
        // inert stub returning an empty `Vec` in release, so `base` is 0 there
        // and the control fails. It is gated per-assertion rather than
        // per-test because the GRAPH half below (`panicked`, `calls == 2`, and
        // `settled() == (sig0 + 1, comp0)`) is the F-A owner-first ordering
        // property, has no profile dependence, and is what makes the release
        // profile's coverage of a panicking registration non-empty.
        #[cfg(debug_assertions)]
        let base = live_signal_cells_from_this_file();
        #[cfg(debug_assertions)]
        assert_eq!(base, 1, "the `Signal::new` control");

        let calls = Rc::new(Cell::new(0_u32));
        let panicked = expect_panic(|| {
            let src = src.clone();
            let calls = Rc::clone(&calls);
            let _d = derived(move || {
                let v = src.get();
                calls.set(calls.get() + 1);
                // Panic on the TRACKED run only (run 2) — the window between
                // cell allocation and, pre-fix, the token mint.
                assert!(calls.get() != 2, "adv: derived body panics on tracked run");
                v * 2
            });
        });
        assert!(panicked, "the panic must still propagate to the caller");
        assert_eq!(calls.get(), 2, "both registration runs were entered");

        #[cfg(debug_assertions)]
        assert_eq!(
            live_signal_cells_from_this_file(),
            base,
            "the stranded-then-reclaimed output cell must not leave a live \
             count behind. The row is incremented at allocation and can only be \
             decremented by an owning token's `Drop` — so this holds iff the \
             token was minted BEFORE the user code that panicked."
        );
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "and the graph agrees: only `src` survives"
        );

        drop(src);
        assert_eq!(settled(), (sig0, comp0));
        assert_eq!(live_signal_cells_from_this_file(), 0);
    });
}

// =========================================================================
// A5 — drain-then-scope-sweep: the double retire of one computation is a
//      clean no-op, in the order `r1` does not exercise.
// =========================================================================
//
// A panicked scoped `derived` leaves its computation reachable from TWO
// retirees: the graveyard entry's producer back-link (the owning token dropped
// on the unwind path) and the owning `SignalScope`'s sweep. `r1` happens to run
// the scope sweep first. This runs the drain first, so the scope later sweeps
// an already-removed, versioned SlotMap key — which must neither panic nor
// collaterally dispose whatever now occupies the recycled slot.
#[test]
fn a5_drain_before_scope_sweep_retires_a_panicked_derived_exactly_once() {
    on_main(|| {
        let (sig0, comp0) = settled();
        let src = Signal::new(1_i32);
        let calls = Rc::new(Cell::new(0_u32));

        let scope = SignalScope::new();
        let panicked = expect_panic(|| {
            let src = src.clone();
            let calls = Rc::clone(&calls);
            scope.run(|| {
                let _d = derived(move || {
                    let v = src.get();
                    calls.set(calls.get() + 1);
                    assert!(calls.get() < 2, "adv: derived body panics on tracked run");
                    v * 2
                });
            });
        });
        assert!(panicked);

        // DRAIN FIRST — the producer back-link retires the computation while
        // the scope still lists its key.
        assert_eq!(
            settled(),
            (sig0 + 1, comp0),
            "the drain alone retires BOTH halves, before the scope is touched"
        );

        // A fresh derived now recycles the freed computation slot; the scope's
        // sweep below must not take it down with the stale key.
        let survivor = {
            let src = src.clone();
            derived(move || src.get() * 100)
        };
        SignalRuntime::flush();
        assert_eq!(survivor.peek(), 100);
        let with_survivor = (
            SignalRuntime::signal_count(),
            SignalRuntime::computation_count(),
        );

        // NOW sweep the scope: it still holds the dead computation key.
        drop(scope);

        assert_eq!(
            (
                SignalRuntime::signal_count(),
                SignalRuntime::computation_count()
            ),
            with_survivor,
            "sweeping a scope whose computation was already retired by the \
             graveyard must dispose nothing — versioned SlotMap keys mean the \
             recycled slot is not mistaken for it"
        );
        src.set(4);
        SignalRuntime::flush();
        assert_eq!(
            survivor.peek(),
            400,
            "and the survivor occupying the recycled slot is still live"
        );

        drop(survivor);
        drop(src);
        assert_eq!(
            settled(),
            (sig0, comp0),
            "full teardown returns to baseline"
        );
    });
}
