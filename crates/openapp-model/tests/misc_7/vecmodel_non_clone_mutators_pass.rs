//! MTB/vec_model W (compile-PASS fixture) — the `VecModel` struct,
//! constructors, and FIVE mutators are available for ANY `T`, NOT gated on
//! `Clone`. The `ListModel` read surface (`len`/`item`) is the only thing gated
//! on `T: Clone + 'static` (`vec_model.rs:50-53`).
//!
//! Driven by `t.pass(...)` in `tests/ui_vecmodel.rs`. The band-aid-immune
//! observable is a REAL compiler outcome: this standalone program — which
//! constructs a `VecModel<NoClone>` (a type with NO `Clone` derive) and runs
//! every mutator (`push` / `insert` / `remove` / `update` / `clear`) — must
//! COMPILE and run. The EXISTENCE of a compiling binary is the oracle.
//!
//! Kills the mutant named in the gap-map: tightening `impl<T> VecModel<T>` to
//! `impl<T: Clone> VecModel<T>` (or adding a `Clone` bound to any mutator). That
//! mutant still passes every existing `i32` / `&str` test (both are `Clone`) but
//! breaks THIS documented non-`Clone` contract — `trybuild` would then fail this
//! `.pass` as an unexpected COMPILE-FAIL.
//!
//! We deliberately do NOT call `len()` / `item()` (which require `Clone`): the
//! mutators must be reachable on a non-`Clone` `T` with no read-surface help.
//! `remove` returns the removed `T`; we bind it and `drop` it to consume the
//! value (no `Clone`, no `Debug` needed).

use openapp_model::VecModel;

/// A type with NO `Clone` (and no `Debug`/`PartialEq`) — the strictest possible
/// witness that the mutators are bound-free.
struct NoClone {
    _payload: u32,
}

/// Card `w5-58`: this was a trybuild compile-PASS fixture (a nested cargo
/// build per loop). It compiles with this family target and runs in-process,
/// so "it compiles and runs" is true by construction.
#[test]
fn vecmodel_non_clone_mutators_compiles_and_runs() {
    // Construct via `From<Vec<T>>` — available for any `T` (not gated on Clone).
    let model: VecModel<NoClone> =
        VecModel::from(vec![NoClone { _payload: 1 }, NoClone { _payload: 2 }]);

    // Every mutator must be callable on a non-`Clone` `T`.
    model.push(NoClone { _payload: 3 }); // tail append
    model.insert(0, NoClone { _payload: 0 }); // interior insert
    model.update(1, NoClone { _payload: 9 }); // in-place replace
    let removed: NoClone = model.remove(0); // returns the removed T
    assert_eq!(removed._payload, 0); // the interior insert's value, moved out without Clone/Debug
    model.clear(); // empty the model

    // `Default` is likewise available for any `T`.
    let empty: VecModel<NoClone> = VecModel::default();
    empty.push(NoClone { _payload: 7 });
}
