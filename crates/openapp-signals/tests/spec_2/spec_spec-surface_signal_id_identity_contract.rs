//! SPEC-SURFACE WITNESS 1 — `Signal::id() -> SignalId` IDENTITY contract
//! (P3.10 promotion; signal.rs:543-586, SignalId at signal.rs:53-54).
//!
//! The load-bearing P3.10 contract (used by
//! `openapp-style`'s `seam_hot_reload_signal_scope_preserved.rs`) is:
//!
//!   1. Two `Copy` clones of the SAME `Signal<T>` handle return EQUAL
//!      `SignalId`s. (`Signal<T>: Copy`, signal.rs:114 — every copy is
//!      by definition the same signal cell.)
//!   2. Two separate `Signal::new` allocations return DISTINCT `SignalId`s,
//!      EVEN when they carry the same type and value.
//!   3. `id()` is STABLE across `.set(...)` — a write to the cell does NOT
//!      mint a fresh id (the hot-reload `signal.set(new_theme)` shape pins
//!      that subscribers attached pre-write stay attached: the id is the
//!      cell identity, not a value snapshot).
//!
//! This is the FIRST dedicated witness of the `.id()` identity contract —
//! the thread-affinity suite (`harden_thread-affinity_every_entry_point_trips`)
//! only touches `.id()` to trip the main-thread assert; nothing pins
//! equal/distinct/stable.
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is the equality / inequality
//! of the REAL opaque `SignalId` (a `pub Eq + Hash` newtype, signal.rs:53)
//! evaluated structurally AND via a `HashSet<SignalId>` cardinality. We
//! never inspect a bool the code flips or a return-value proxy — `SignalId`
//! is opaque (no public raw-int constructor), so the only way these
//! assertions hold is if the runtime registry truly hands back the same /
//! distinct slotmap key.
//!
//! Multi-`#[test]` binary: bodies route through the singleton `on_main`
//! worker (the runtime is pinned to the first thread that touches it via a
//! process-global OnceLock, src/runtime.rs:47). Run with
//! `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::collections::HashSet;

use openapp_signals::{Signal, SignalScope};

use openapp_test_worker::on_main;

/// (1) Two `Copy` clones of the SAME handle return EQUAL ids.
#[test]
fn copy_clones_share_id() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(7_i32);
            // `Signal<T>` is `Copy` — `b` is a bit-copy of the same handle.
            let b = a.clone();
            assert_eq!(
                a.id(),
                b.id(),
                "two Copy clones of the same Signal<T> handle MUST return \
                 equal SignalId (signal.rs:114 Copy + signal.rs:583 \
                 id() = SignalId(self.id))."
            );
            // And to itself across calls.
            assert_eq!(a.id(), a.id(), "id() must be idempotent on a handle.");
        });
    });
}

/// (2) Two separate `Signal::new` allocations carrying the SAME type +
/// value return DISTINCT ids. Distinctness is checked structurally AND
/// via a `HashSet<SignalId>` (real opaque-id cardinality, not a bool).
#[test]
fn distinct_allocations_have_distinct_ids() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);
            let b = Signal::new(0_i32); // same type + value as `a`
            let c = Signal::new(0_i32);
            assert_ne!(
                a.id(),
                b.id(),
                "two SEPARATE Signal::new(0) allocations must have DISTINCT \
                 SignalId even though both carry i32 value 0 — id is cell \
                 identity, not value (signal.rs:25-31)."
            );

            let set: HashSet<_> = [a.id(), b.id(), c.id()].into_iter().collect();
            assert_eq!(
                set.len(),
                3,
                "three distinct Signal::new allocations must yield three \
                 distinct SignalId keys in a HashSet (real opaque-id \
                 cardinality)."
            );
        });
    });
}

/// (3) `id()` is STABLE across `.set(...)`: a write does NOT mint a fresh
/// id. This is the hot-reload `signal.set(new_theme)` shape — the cell
/// identity is preserved so pre-write subscribers stay attached.
#[test]
fn id_is_stable_across_set() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let sig = Signal::new(1_i32);
            let id_before = sig.id();

            sig.set(42);
            assert_eq!(
                sig.id(),
                id_before,
                "Signal::id() must be STABLE across set() — a write reuses \
                 the same cell, it does not allocate a fresh signal \
                 (P3.10 hot-reload contract, signal.rs:554-564)."
            );

            // And stable across update(...) too.
            sig.update(|v| *v += 1);
            assert_eq!(
                sig.id(),
                id_before,
                "Signal::id() must be STABLE across update() as well."
            );
        });
    });
}
