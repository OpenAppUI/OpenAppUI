//! HARDENING WITNESS W8 — `current_scope()` reports the INNERMOST active
//! scope during nested `run`, restores the OUTER on inner-`run` return,
//! and is `None` at top level even with default-scope signals live. First
//! integration coverage of the public `current_scope()` accessor
//! (scope.rs:152-159), with the "default scope is opaque to current_scope"
//! contract (scope.rs:143-151).
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is the REAL registry-derived
//! scope identity (`ScopeId`, a `pub` `Eq`/`Hash` newtype, scope.rs:10-11)
//! compared at outer/inner/post-inner/top. `assert_ne!(outer, inner)`
//! proves nesting changed the active scope; `assert_eq!(post_inner,
//! outer)` proves the inner `run` restored the outer. These are identity
//! comparisons of a real opaque id, not a proxy bool or count.
//!
//! Single-worker harness mirrors `tests/auto_scope.rs`. Run with
//! `-- --test-threads=1`.

use openapp_signals::{current_scope, Signal, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn current_scope_tracks_nesting() {
    on_main(|| {
        // Top level: None.
        assert!(
            current_scope().is_none(),
            "top level: current_scope() is None"
        );

        let outer = SignalScope::new();
        let inner = SignalScope::new();

        outer.run(|| {
            let outer_id = current_scope().expect("inside outer.run, current_scope() is Some");

            let inner_id = inner.run(|| {
                let inner_id = current_scope().expect("inside inner.run, current_scope() is Some");
                // Nesting changed the active scope.
                assert_ne!(
                    outer_id, inner_id,
                    "the innermost scope must be reported during nested run"
                );
                inner_id
            });

            // After inner.run returns, the outer scope is restored.
            let post_inner = current_scope().expect("after inner.run, current_scope() is Some");
            assert_eq!(
                post_inner, outer_id,
                "inner.run must RESTORE the outer scope on return \
                 (scope.rs:50-70 push/pop)"
            );
            // And it is not the inner scope.
            assert_ne!(
                post_inner, inner_id,
                "restored scope must be the outer, not the inner"
            );
        });

        // Back at top level: None again.
        assert!(
            current_scope().is_none(),
            "after outer.run returns, current_scope() is None"
        );

        // Default-scope opacity: creating a default-scope signal does NOT
        // make current_scope() report anything (scope.rs:143-151).
        let _leaked = Signal::new(0_i32);
        assert!(
            current_scope().is_none(),
            "current_scope() stays None even with a live default-scope \
             signal — the default scope is opaque to current_scope() \
             (scope.rs:143-151)"
        );
    });
}
