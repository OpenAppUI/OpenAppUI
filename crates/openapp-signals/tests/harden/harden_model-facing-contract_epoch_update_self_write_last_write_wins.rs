//! W6 (H2 footgun) — Model-facing integration contract: the
//! last-write-wins shape of `update`'s write-back when the closure ALSO
//! calls `set` on the SAME cell.
//!
//! `Signal::update` (signal.rs:370-425) clones the value OUT of the graph
//! borrow, runs the user closure on the LOCAL copy OUTSIDE any borrow,
//! then writes the LOCAL copy back (signal.rs:412-419). The atomicity
//! contract (documented signal.rs:328-338) is LAST-WRITE-WINS on
//! `update` return: if the closure ALSO calls `epoch.set(999)` mid-flight,
//! that inner `set` mutates the cell, but `update`'s final write-back of
//! its local copy SHADOWS it.
//!
//! A coalescer author who bumps via `update(|e| *e += 1)` and ALSO calls
//! `epoch.set(999)` inside that same closure will see `prev+1`, NOT 999.
//! The lesson: don't mix `set`-inside-`update` on the same cell; pick one
//! bump primitive.
//!
//! Band-aid immunity: the observable is `epoch.peek()` AFTER flush — the
//! REAL cell state — plus a downstream effect's pushed-Vec recording the
//! single coalesced value it observed. Neither is a return value or bool
//! proxy.
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// `update(|e| *e += 1)` whose closure ALSO calls `epoch.set(999)` ends
/// with `prev+1`, NOT 999 — `update`'s write-back of its local copy
/// shadows the inner `set` (last-write-wins on return, signal.rs:328-338).
#[test]
fn set_inside_update_is_shadowed_by_writeback() {
    let (prev, final_value, downstream_log) = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let epoch = Signal::new(0_u64);

            // Downstream coalescer effect records each observed epoch.
            let log: Rc<RefCell<Vec<u64>>> = Rc::new(RefCell::new(Vec::new()));
            let log_eff = Rc::clone(&log);
            let _e = guarded_effect({
                let epoch = epoch.clone();
                move || {
                    log_eff.borrow_mut().push(epoch.get());
                }
            });
            log.borrow_mut().clear(); // drop registration push

            let prev = epoch.peek(); // 0

            // The footgun: bump via update AND set the same cell to 999
            // from inside the same closure. The inner set mutates the cell
            // mid-flight, but update's write-back of `local` (= prev+1)
            // shadows it on return.
            epoch.update(|e| {
                *e += 1; // local copy -> prev+1
                epoch.set(999); // mutates the cell now; will be shadowed
            });

            SignalRuntime::flush();

            // REAL cell state after the frame.
            let final_value = epoch.peek();
            let downstream_log = log.borrow().clone();
            (prev, final_value, downstream_log)
        })
    });

    assert_eq!(
        final_value,
        prev + 1,
        "update's write-back (prev+1 == {}) must SHADOW the inner \
         set(999); observed {final_value}. If this is 999 the \
         last-write-wins atomicity contract (signal.rs:328-338) regressed.",
        prev + 1
    );
    assert_eq!(
        downstream_log.len(),
        1,
        "the frame coalesces to ONE downstream notification; observed {:?}",
        downstream_log
    );
    assert_eq!(
        downstream_log[0],
        prev + 1,
        "the downstream coalescer must observe the shadowed value \
         (prev+1), not the mid-flight set(999)"
    );
}

/// Control: the SAFE shape — bump via `set(prev+1)` alone, no nested
/// write — lands the expected value. Pins that the footgun is specifically
/// the `set`-inside-`update` mix, not `set` itself.
#[test]
fn plain_set_bump_lands_expected_value() {
    let final_value = on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let epoch = Signal::new(0_u64);
            let prev = epoch.peek();
            epoch.set(prev + 1);
            SignalRuntime::flush();
            epoch.peek()
        })
    });
    assert_eq!(
        final_value, 1,
        "a plain set(prev+1) bump lands cleanly (no shadowing)"
    );
}
