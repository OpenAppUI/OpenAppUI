//! SPEC WITNESS W7 (gap G7) — re-entrant SAME-scope `run`
//! (`scope_a.run(|| scope_a.run(...))`) reports `scope_a` at BOTH depths,
//! and sequential SIBLING inner runs each restore the prior (outer) scope
//! on return. The floor file
//! (`harden_scope-lifecycle_current_scope_nesting.rs`) covers two DISTINCT
//! nested scopes only.
//!
//! `SignalScope::run` pushes `self.key` and pops via a `Pop` RAII guard
//! (src/scope.rs:61-81). The scope stack is a plain `Vec`, so pushing the
//! SAME key twice is well-defined: `current_scope()` reads the top
//! (src/scope.rs:196-203), which is `scope_a` at both depths, and each pop
//! restores the previous top. Across sibling inner runs the outer scope is
//! restored between each.
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is the REAL opaque `ScopeId`
//! (`Copy + Eq + Hash`, src/scope.rs:12-13) at each depth and after each
//! sibling inner `run` returns. `assert_eq!` of the inner-seen id against
//! the outer-seen id proves same-scope re-entrancy; `assert_eq!(after_inner,
//! outer_id)` after each sibling proves restoration. Identity comparisons of
//! a real registry-derived id, not proxies.
//!
//! Single-worker harness mirrors `tests/auto_scope.rs`. Run with
//! `-- --test-threads=1`.

use openapp_signals::{current_scope, ScopeId, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn reentrant_same_scope_run_reports_same_id_at_both_depths() {
    on_main(|| {
        let scope_a = SignalScope::new();

        let (outer_id, inner_id): (ScopeId, ScopeId) = scope_a.run(|| {
            let outer_id = current_scope().expect("inside outer scope_a.run");
            // Re-enter the SAME scope.
            let inner_id =
                scope_a.run(|| current_scope().expect("inside inner scope_a.run (same scope)"));
            // After the inner same-scope run returns, the top is STILL
            // scope_a — the pop restored the prior (also scope_a) entry.
            let after = current_scope().expect("after inner same-scope run");
            assert_eq!(
                after, outer_id,
                "after a re-entrant same-scope run returns, current_scope() \
                 is restored to scope_a (pop restores the prior stack entry, \
                 src/scope.rs:61-81)"
            );
            (outer_id, inner_id)
        });

        assert_eq!(
            outer_id, inner_id,
            "a re-entrant scope_a.run(|| scope_a.run(...)) reports the SAME \
             scope id at both depths — pushing the same key twice is \
             well-defined"
        );
        assert!(
            current_scope().is_none(),
            "back at top level after the outer run returns"
        );
    });
}

#[test]
fn sequential_sibling_inner_runs_restore_outer_each_time() {
    on_main(|| {
        let outer = SignalScope::new();
        let sib1 = SignalScope::new();
        let sib2 = SignalScope::new();

        outer.run(|| {
            let outer_id = current_scope().expect("inside outer.run");

            // First sibling inner run.
            let sib1_id = sib1.run(|| current_scope().expect("inside sib1.run"));
            assert_ne!(sib1_id, outer_id, "sib1 is a distinct scope");
            assert_eq!(
                current_scope().expect("after sib1.run"),
                outer_id,
                "after sib1.run returns, the OUTER scope is restored"
            );

            // Second sibling inner run, sequentially after the first.
            let sib2_id = sib2.run(|| current_scope().expect("inside sib2.run"));
            assert_ne!(sib2_id, outer_id, "sib2 is a distinct scope");
            assert_ne!(sib2_id, sib1_id, "sib2 is distinct from sib1");
            assert_eq!(
                current_scope().expect("after sib2.run"),
                outer_id,
                "after sib2.run returns, the OUTER scope is restored again — \
                 each sibling inner run restores the prior top independently"
            );
        });

        assert!(
            current_scope().is_none(),
            "back at top level after outer.run returns"
        );
    });
}
