//! SPEC-SURFACE WITNESS 6 — `SignalId` / `ScopeId` are OPAQUE and carry
//! the full `Copy + Debug + Hash + Eq` trait set (signal.rs:53;
//! scope.rs:12-13).
//!
//! Both ids are public newtypes over a `pub(crate)` slotmap key — user
//! code can OBTAIN one only via `Signal::id()` / `current_scope()`, never
//! construct one from a raw integer or read its internals. This pins:
//!
//!   - `Debug` is reachable + produces a non-empty rendering (the derive at
//!     signal.rs:53 / scope.rs:12 is part of the opaque public surface and
//!     is never otherwise exercised).
//!   - `Hash + Eq` are reachable: distinct ids occupy distinct `HashSet`
//!     slots; an equal id (a `Copy` of the same id) collapses.
//!   - `Copy` is reachable: an id used after a by-value move still works.
//!
//! Opacity itself is COMPILE-EVIDENCED by absence: there is no public
//! constructor (`SignalId(0)` / `SignalId::from_raw(..)` would not compile
//! because the inner field is `pub(crate)`). We document that here rather
//! than asserting it at runtime — the assertion below exercises only the
//! trait surface, which is what a band-aid-immune runtime witness can pin.
//!
//! BAND-AID-IMMUNITY (AP#15): the observables are (a) the real
//! `format!("{:?}", id)` string being non-empty, and (b) `HashSet<SignalId>`
//! / `HashSet<ScopeId>` CARDINALITY reflecting genuine identity (distinct
//! ids → 2 slots, an equal copy → 1) — real derived-trait behavior over an
//! opaque type, not a bool/return proxy.
//!
//! Multi-`#[test]` binary: bodies route through the singleton `on_main`
//! worker. Run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::collections::HashSet;

use openapp_signals::{current_scope, Signal, SignalScope};

use openapp_test_worker::on_main;

/// `SignalId` carries `Copy + Debug + Hash + Eq`.
#[test]
fn signal_id_full_trait_set() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);
            let b = Signal::new(0_i32);

            let id_a = a.id();
            // `Copy`: use `id_a` after a by-value move into `also_a`.
            let also_a = id_a;

            // `Debug`: reachable + non-empty.
            let rendered = format!("{id_a:?}");
            assert!(
                !rendered.is_empty(),
                "SignalId must have a reachable, non-empty Debug rendering \
                 (signal.rs:53 derive). Got: {rendered:?}"
            );

            // `Hash + Eq`: distinct ids → 2 slots; the Copy of id_a collapses.
            let set: HashSet<_> = [id_a, b.id(), also_a].into_iter().collect();
            assert_eq!(
                set.len(),
                2,
                "two distinct SignalIds plus a Copy of one must occupy \
                 exactly 2 HashSet slots (Hash + Eq + Copy reachable)."
            );
        });
    });
}

/// `ScopeId` carries `Copy + Debug + Hash + Eq`.
#[test]
fn scope_id_full_trait_set() {
    on_main(|| {
        let outer = SignalScope::new();
        let inner = SignalScope::new();

        outer.run(|| {
            let outer_id = current_scope().expect("inside outer.run");
            let also_outer = outer_id; // Copy

            let inner_id = inner.run(|| current_scope().expect("inside inner.run"));

            // Debug reachable + non-empty.
            let rendered = format!("{outer_id:?}");
            assert!(
                !rendered.is_empty(),
                "ScopeId must have a reachable, non-empty Debug rendering \
                 (scope.rs:12 derive). Got: {rendered:?}"
            );

            // Hash + Eq + Copy: outer != inner → 2 slots; the Copy collapses.
            let set: HashSet<_> = [outer_id, inner_id, also_outer].into_iter().collect();
            assert_eq!(
                set.len(),
                2,
                "two distinct ScopeIds plus a Copy of one must occupy \
                 exactly 2 HashSet slots (Hash + Eq + Copy reachable)."
            );
        });
    });
}
