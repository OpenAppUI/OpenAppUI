//! HARDENING WITNESS W7 — a panic inside `SignalScope::run(|| ...)` still
//! POPS the scope stack (RAII), so `current_scope()` returns `None`
//! afterwards. Pins the `struct Pop` Drop guard at scope.rs:59-68.
//!
//! `SignalScope::run` pushes `self.key` onto the scope stack, then relies
//! on a local `struct Pop` whose `Drop` pops it — so the pop happens even
//! if `f()` unwinds (scope.rs:57-69). Without that guard a panic would
//! leave the scope stack permanently corrupted (a stale key on top), and
//! every later `current_scope()` / default-scope resolution would see the
//! wrong scope.
//!
//! BAND-AID-IMMUNITY (AP#15): the observable is the REAL scope-stack state
//! read back through the PUBLIC `current_scope()` accessor (scope.rs:152),
//! after catching the panic — not a flag the code flips. This is a strong
//! mutation witness: replacing the `Pop` Drop guard with a plain post-`f()`
//! pop (which would NOT run on unwind) flips this RED.
//!
//! Single-worker harness mirrors `tests/auto_scope.rs`. Run with
//! `-- --test-threads=1`.

use openapp_signals::{current_scope, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn run_pops_scope_stack_even_on_panic() {
    on_main(|| {
        // Precondition: top level, no scope active.
        assert!(
            current_scope().is_none(),
            "precondition: no scope active at top level"
        );

        let scope = SignalScope::new();

        // Panic inside `scope.run`. The `Pop` Drop guard (scope.rs:59-68)
        // must still pop the stack during unwind.
        let prev_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            scope.run(|| {
                // Sanity: while inside run, current_scope() sees this scope.
                assert!(
                    current_scope().is_some(),
                    "inside run, current_scope() should be Some"
                );
                panic!("deliberate panic inside scope.run");
            });
        }));
        std::panic::set_hook(prev_hook);

        assert!(
            result.is_err(),
            "the deliberate panic must have propagated out of scope.run"
        );

        // THE WITNESS: the scope stack was popped despite the unwind.
        assert!(
            current_scope().is_none(),
            "after a panic inside scope.run, the scope stack MUST be popped \
             back to empty (the `struct Pop` Drop guard at scope.rs:59-68 \
             runs on unwind). A stale key here would mean a corrupted stack."
        );

        // Follow-up: a fresh run still works (stack is genuinely clean,
        // not just 'looks empty').
        scope.run(|| {
            assert!(
                current_scope().is_some(),
                "a subsequent scope.run must re-enter cleanly"
            );
        });
        assert!(
            current_scope().is_none(),
            "and pop cleanly on the normal-return path too"
        );
    });
}
