//! SPEC WITNESS — Reactivity core / Gap I (W10): a full multi-hop memo
//! truth-table across the chain
//! `a → b = derived(|| a.get().min(1)) → c = derived(|| b.get() * 10)`.
//! Extends the single G8 case
//! (`harden_reactivity-core_derived_chain_memo_halts_cascade.rs`) to a
//! scripted sequence that spans the whole truth table — no new src.
//!
//! # Property — the truth table
//!
//! `b = a.min(1)`, `c = b*10`. An effect on `c` records every observed
//! value. The clamp at `b` means many distinct `a` values collapse to the
//! same `b` (any `a >= 1` → `b == 1`), which is what makes the truth
//! table interesting:
//!
//! | step | a.set | b = min(a,1) | b changed? | c = b*10 | effect fires? |
//! |------|-------|--------------|------------|----------|---------------|
//! | reg  | 1     | 1            | —          | 10       | yes (init)    |
//! | 1    | 5     | 1            | NO  (memo) | 10       | NO            |
//! | 2    | 8     | 1            | NO  (memo) | 10       | NO            |
//! | 3    | 0     | 0            | YES        | 0        | yes           |
//! | 4    | -3    | -3           | YES        | -30      | yes           |
//! | 5    | 9     | 1            | YES        | 10       | yes           |
//! | 6    | 12    | 1            | NO  (memo) | 10       | NO            |
//!
//! Three truth-table arms exercised:
//!   - **equal@b halts** (steps 1, 2, 6): `a` changes but `b` clamps to an
//!     unchanged value → memo gate (`src/signal.rs:469-497`, equal branch
//!     `:484`) suppresses → `c` never re-marked → effect silent.
//!   - **unequal@b fires** (steps 3, 4): `b` changes → `c` changes →
//!     effect fires.
//!   - **unequal@a-but-equal-result-at-b still fires when b actually moves
//!     vs halts when it doesn't** (step 5 vs 6): step 5 `a` 12-ish→9 still
//!     keeps b==1 BUT b moved from the prior step-4 value -3 up to 1, so it
//!     fires; step 6 `a` 9→12 keeps b==1 unchanged → halts.
//!
//! # Band-aid immunity (AP#15)
//!
//! A single ordered `Rc<RefCell<Vec<i32>>>` of REAL `c` values the effect
//! read. We assert the EXACT observed sequence matches the truth table's
//! "effect fires" column projected onto `c` values. A memo regression
//! (suppressing a real change, or failing to suppress an equal recompute)
//! changes the sequence. Not a count, not a flag.
//!
//! # Classification: GREEN-coverage (extends G8; no new src).
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{derived, guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

#[test]
fn multihop_memo_truth_table_exact_c_sequence() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(1_i32);
            let b = derived({
                let a = a.clone();
                move || a.get().min(1)
            });
            let c = derived({
                let b = b.clone();
                move || b.get() * 10
            });

            let seen: Rc<RefCell<Vec<i32>>> = Rc::new(RefCell::new(Vec::new()));
            let seen_eff = Rc::clone(&seen);
            let _eff = guarded_effect({
                let c = c.clone();
                move || {
                    seen_eff.borrow_mut().push(c.get());
                }
            });

            SignalRuntime::flush();
            // reg: c = 10.
            assert_eq!(*seen.borrow(), vec![10], "registration: c = 10");

            // Scripted write sequence (the truth-table rows).
            for v in [5, 8, 0, -3, 9, 12] {
                a.set(v);
                SignalRuntime::flush();
            }

            // Expected `c` log: only the FIRES rows append.
            //   reg → 10
            //   a=5  → b 1 (==) halt              → (no append)
            //   a=8  → b 1 (==) halt              → (no append)
            //   a=0  → b 0 changed → c 0          → append 0
            //   a=-3 → b -3 changed → c -30       → append -30
            //   a=9  → b 1 changed → c 10         → append 10
            //   a=12 → b 1 (==) halt              → (no append)
            let expected = vec![10, 0, -30, 10];
            assert_eq!(
                *seen.borrow(),
                expected,
                "W10: the effect's observed `c` sequence must match the \
                 multi-hop memo truth table exactly. equal@b recomputes \
                 (a=5,8,12) must be suppressed by the memo gate; \
                 b-changing writes (a=0,-3,9) must each append one `c`. \
                 Expected {:?}, observed {:?}",
                expected,
                *seen.borrow()
            );

            // Independent convergence checks.
            assert_eq!(b.peek(), 1, "final b = min(12,1) = 1");
            assert_eq!(c.peek(), 10, "final c = 1*10 = 10");
        });
    });
}
