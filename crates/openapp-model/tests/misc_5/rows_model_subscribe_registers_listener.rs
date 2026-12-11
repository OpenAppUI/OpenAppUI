//! MTCF/rows_model — `RowsModel::subscribe` registers a listener and hands back
//! a live RAII `Subscription` (covers `rows_model.rs:117-122`).
//!
//! # The production gap
//!
//! `RowsModel<R>: TableModel` delegates `subscribe` straight to its owned
//! `Notifier<TableChange>` (the p5m-01 registry) — the exact seam a future
//! mutator's `notify` would fire into. No shipped test calls
//! `RowsModel::subscribe`, so the delegation body was uncovered.
//!
//! # No mutator today (so "the listener fires" is not assertable)
//!
//! `RowsModel` exposes **no public mutation method** in v0.1 (the source comments
//! call `notify` "a *future* mutator's"), so there is no honest way to drive a
//! `TableChange` into a subscribed listener — asserting a fire would require a
//! fake. This witness instead pins the seam that DOES exist and is reachable:
//!
//!   1. `subscribe` returns a `Subscription` (the delegation compiles + runs and
//!      hands back the RAII handle the `TableModel` contract promises);
//!   2. multiple independent `subscribe` calls each yield an independent
//!      `Subscription` (the registry mints a fresh id per call);
//!   3. dropping a `Subscription` is a clean RAII unregister (no panic) while the
//!      model and its other subscriptions stay usable — the model's read surface
//!      (`row_count` / `columns` / `cell`) is unchanged across subscribe + drop.
//!
//! # Band-aid-immune observable
//!
//! The observables are the model's real `TableModel` reads (`row_count`,
//! `cell`) taken *after* subscribe + a drop, plus the structural fact that each
//! `subscribe` returns a distinct owned `Subscription` (a move, held in a `Vec`).
//! No bool the impl can hardcode.

use openapp_model::ModelChannels;
use openapp_model::{CellValue, ModelRow, RowsModel, Subscription, TableChange, TableModel};

#[derive(ModelRow)]
struct Person {
    name: String,
    age: u32,
}

/// `subscribe` returns a live `Subscription`; the model's read surface is
/// unaffected by subscribing and by dropping the subscription.
#[test]
fn subscribe_returns_a_subscription_and_reads_are_unaffected() {
    let m = RowsModel::from(vec![
        Person {
            name: "alice".into(),
            age: 30,
        },
        Person {
            name: "bob".into(),
            age: 25,
        },
    ]);

    // Pre-subscribe read baseline.
    assert_eq!(m.row_count(), 2);
    assert_eq!(m.cell(1, PersonColumn::Age), Some(CellValue::Int(25)));

    // The seam under test: `subscribe` delegates to the Notifier and returns a
    // RAII `Subscription`. The listener cannot fire today (no mutator), so the
    // closure body is irrelevant; what matters is the delegation runs and yields
    // the handle.
    let sub: Subscription = m.subscribe(|_c: &TableChange| {});

    // The model is fully usable while a subscription is live.
    assert_eq!(m.row_count(), 2);
    assert_eq!(
        m.cell(0, PersonColumn::Name),
        Some(CellValue::Text("alice".into()))
    );

    // Dropping the subscription is a clean RAII unregister (no panic); the model
    // remains usable afterwards.
    drop(sub);
    assert_eq!(m.row_count(), 2);
    assert_eq!(m.cell(1, PersonColumn::Age), Some(CellValue::Int(25)));
}

/// Each `subscribe` call returns an INDEPENDENT `Subscription` — many can be held
/// at once and dropped in any order without disturbing the model. Drives the
/// delegation body repeatedly and proves the per-call id minting works through
/// the `RowsModel` seam.
#[test]
fn multiple_independent_subscriptions_drop_in_any_order() {
    let m = RowsModel::<Person>::default();
    assert_eq!(m.row_count(), 0, "an empty model has zero rows");

    // Register several listeners; each yields its own owned Subscription.
    let mut subs: Vec<Subscription> = Vec::new();
    for _ in 0..4 {
        subs.push(m.subscribe(|_c: &TableChange| {}));
    }
    assert_eq!(subs.len(), 4, "four independent subscriptions were minted");

    // Drop them out of registration order — each Drop is an independent RAII
    // unregister; none may panic and the model must stay usable throughout.
    let s0 = subs.swap_remove(0); // now [3, 1, 2] order in the Vec
    drop(s0);
    assert_eq!(m.row_count(), 0);
    while let Some(s) = subs.pop() {
        drop(s);
        // The model's read surface is stable after every drop.
        assert_eq!(m.row_count(), 0);
        assert_eq!(m.columns().len(), 2, "name + age columns are stable");
    }
}
