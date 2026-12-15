//! SPEC WITNESS — Reactivity core / Gap G (W8): three effects subscribed
//! to ONE signal each run EXACTLY ONCE on a single `a.set` + flush.
//!
//! # Property
//!
//! `a = Signal::new(...)` with three effects, each reading `a.get()` and
//! tagging a shared ordered Vec with its own label. One `a.set` followed
//! by one `flush` must run each effect exactly once — the spec is "one
//! re-run per subscriber" (ARCH §4.3), i.e. a MULTISET where each tag
//! appears exactly once.
//!
//! # Band-aid immunity (AP#15) — AND the load-bearing non-assertion
//!
//! Observable is a shared ordered `Rc<RefCell<Vec<&'static str>>>` each
//! effect pushes its tag into. We assert:
//!   - length == 3 (each subscriber fired once, none twice, none skipped),
//!   - the MULTISET == {e1, e2, e3} (each tag present exactly once).
//!
//! We DELIBERATELY do NOT assert a fixed permutation. `flush_graph` runs
//! effects by iterating `g.computations` — a slotmap whose `iter()` is
//! documented "arbitrary order" (`slotmap-1.1.1/src/basic.rs:828`). A
//! fresh map without removals happens to yield ascending-key order today,
//! but that is an IMPLEMENTATION ARTIFACT, not a spec contract: ARCH §4.3
//! specifies "one re-run per subscriber," never an inter-effect ordering.
//! A sequence assert would be a brittle false-RED that would wrongly
//! pressure src into a sort it is not spec'd to provide.
//!
//! # Classification: GREEN-coverage (no src change).
//!
//! Harness: singleton `on_main` worker; run with `-- --test-threads=1`.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_signals::{guarded_effect, Signal, SignalRuntime, SignalScope};

use openapp_test_worker::on_main;

/// Count occurrences of `tag` in `log`.
fn count(log: &[&'static str], tag: &str) -> usize {
    log.iter().filter(|t| **t == tag).count()
}

#[test]
fn three_effects_on_one_signal_each_fire_exactly_once() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a = Signal::new(0_i32);

            let log: Rc<RefCell<Vec<&'static str>>> = Rc::new(RefCell::new(Vec::new()));

            let l1 = Rc::clone(&log);
            let _e1 = guarded_effect({
                let a = a.clone();
                move || {
                    let _ = a.get();
                    l1.borrow_mut().push("e1");
                }
            });
            let l2 = Rc::clone(&log);
            let _e2 = guarded_effect({
                let a = a.clone();
                move || {
                    let _ = a.get();
                    l2.borrow_mut().push("e2");
                }
            });
            let l3 = Rc::clone(&log);
            let _e3 = guarded_effect({
                let a = a.clone();
                move || {
                    let _ = a.get();
                    l3.borrow_mut().push("e3");
                }
            });

            SignalRuntime::flush();
            log.borrow_mut().clear();

            // ── One write + one flush. ──
            a.set(1);
            SignalRuntime::flush();

            let snap = log.borrow().clone();
            assert_eq!(
                snap.len(),
                3,
                "W8: three effects subscribed to one signal must EACH fire \
                 exactly once on a single a.set+flush — total 3 fires \
                 (none twice, none skipped); observed {:?}",
                snap
            );
            // Multiset assertion: each tag appears exactly once. NOT a
            // fixed permutation (slotmap iter order is arbitrary per spec).
            for tag in ["e1", "e2", "e3"] {
                assert_eq!(
                    count(&snap, tag),
                    1,
                    "W8: effect {} must fire EXACTLY once; multiset count {} \
                     in log {:?}",
                    tag,
                    count(&snap, tag),
                    snap
                );
            }
        });
    });
}
