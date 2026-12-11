//! W5 (Q10 / H8) — Model-facing integration contract: the PartialEq
//! availability split between `derived` and `effect` coalescers.
//!
//! `derived` requires `T: Clone + PartialEq + 'static` (derived.rs:43) so
//! it can run the `==` memo gate. A model element type that is NOT
//! `PartialEq` therefore CANNOT drive a `derived` — the model author must
//! fall back to `effect` + a manual epoch. The effect-only coalescer still
//! fires exactly once per flushed epoch bump over a `Signal<Vec<NonEq>>`.
//!
//! Two arms:
//!   - COMPILE CONTRACT: mirroring `copy_ergonomics.rs`'s `requires_copy`
//!     trick, `requires_partial_eq::<T>()` instantiates only on PartialEq
//!     types. We call it on the PartialEq element (compiles) and document
//!     that the non-PartialEq element has no such call site / no `derived`
//!     path. (A `derived(move || vec_of_noneq.get())` would fail
//!     `derived`'s `T: PartialEq` bound at the Vec level.)
//!   - RUNTIME WITNESS: the effect-only coalescer over `Signal<Vec<NonEq>>`
//!     fires EXACTLY once per flushed epoch bump, asserted on an ordered
//!     Vec the effect pushes a derived summary into.
//!
//! Band-aid immunity: the runtime arm asserts on an ordered
//! `Rc<RefCell<Vec<usize>>>` (the observed Vec length per fire) — a real
//! notification record. The compile arm is a static-bound pin (the build
//! itself is the witness), exactly like `copy_ergonomics.rs`.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// A model row that is deliberately NOT `PartialEq`. It IS `Clone` (so it
/// can live in a `Signal`, which requires `Clone` for `peek`/`get`), but
/// carries no `PartialEq` impl — so a `Signal<Vec<NonEqRow>>` cannot drive
/// `derived` (whose bound is `T: Clone + PartialEq + 'static`).
#[derive(Clone)]
struct NonEqRow {
    #[allow(dead_code)]
    id: u64,
    #[allow(dead_code)]
    label: String,
}

/// A PartialEq sibling row, used only to exercise the compile-contract
/// `requires_partial_eq` static bound on the AVAILABLE-derived arm.
#[derive(Clone, PartialEq)]
struct EqRow {
    id: u64,
}

/// Compile-contract helper (mirrors `copy_ergonomics.rs::requires_copy`):
/// instantiates only for `PartialEq` types. Calling it on `Vec<EqRow>`
/// compiles; there is intentionally NO call on `Vec<NonEqRow>` because
/// that type lacks `PartialEq` — which is exactly why a `derived` over it
/// is impossible and the model must use an effect.
fn requires_partial_eq<T: PartialEq>(_: &T) {}

/// RUNTIME WITNESS — the effect-only coalescer over `Signal<Vec<NonEqRow>>`
/// fires EXACTLY once per flushed epoch bump. We bump M times in one frame
/// (push M rows) then flush once: the effect fires once, observing the
/// final Vec length (== M).
#[test]
fn effect_only_coalescer_over_non_partialeq_vec_fires_once_per_flush() {
    let log = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let rows: Signal<Vec<NonEqRow>> = Signal::new(Vec::new());

            // SD-3 (B5) FIXED: `Signal<T>` is now unconditionally `Copy`
            // (hand-written `impl<T: 'static> Copy for Signal<T>`, signal.rs),
            // so `Signal<Vec<NonEqRow>>` is `Copy` despite `Vec<NonEqRow>:
            // !Copy`. This matches the advertised "Signal<T> is Copy"
            // ergonomics (signal.rs:56-86). The `.clone()` below is now a
            // trivial copy retained only for clarity — a model author could
            // equally capture `rows` directly into both the closure and the
            // mutation loop.
            let rows_writer = rows.clone();

            // Observable: the effect records the Vec length it observed on
            // each fire (a real derived summary of actual signal state, not
            // a bool/count proxy).
            let log: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
            let log_eff = Rc::clone(&log);
            let _e = guarded_effect(move || {
                let snapshot = rows.get();
                log_eff.borrow_mut().push(snapshot.len());
            });
            log.borrow_mut().clear(); // drop registration push

            // Model emits a frame of M mutations on a NON-PartialEq Vec.
            // No `derived` could memoize these — `effect` is the only
            // coalescer path. NO flush between writes.
            for i in 0..5u64 {
                rows_writer.update(|v| {
                    v.push(NonEqRow {
                        id: i,
                        label: format!("row-{i}"),
                    })
                });
            }

            SignalRuntime::flush();

            log.borrow().clone()
        })
    });

    assert_eq!(
        log.len(),
        1,
        "the effect-only coalescer must fire EXACTLY once for 5 batched \
         non-PartialEq mutations + one flush; observed {:?}",
        log
    );
    assert_eq!(
        log[0], 5,
        "the single fire must observe the final coalesced Vec length (5)"
    );
}

/// COMPILE CONTRACT — the PartialEq sibling DOES satisfy `requires_partial_eq`
/// (so its element could drive a `derived`). This call site compiling is
/// the static pin; the absence of an analogous call on `Vec<NonEqRow>` is
/// the documented reason the non-PartialEq model must use `effect`.
#[test]
fn partial_eq_element_satisfies_derived_bound_compile_contract() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let eq_rows: Signal<Vec<EqRow>> = Signal::new(vec![EqRow { id: 1 }]);
            let snapshot: Vec<EqRow> = eq_rows.get();
            // Static bound: this compiles ONLY because Vec<EqRow>: PartialEq.
            // Vec<NonEqRow> would fail this exact call — and thus fail
            // `derived`'s identical `T: PartialEq` bound (derived.rs:43).
            requires_partial_eq(&snapshot);
            assert_eq!(snapshot.len(), 1);
        });
    });
}
