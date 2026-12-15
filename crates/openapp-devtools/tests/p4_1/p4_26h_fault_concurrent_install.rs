//! P4.26h Sub-deliverable I — concurrent install race.
//!
//! Per `docs/build/phase4/p4-26h-fault-tolerance-chaos.md` § Sub-
//! deliverable I: spawn 4 threads simultaneously calling
//! [`openapp_devtools::install_devtools`]; assert exactly one wins (per
//! the `OnceLock` semantics in `inner/window.rs`'s `INSTALLED`
//! `OnceLock<DevToolsWindowId>`), all 4 return the same handle.
//!
//! # Why this is a fault test
//!
//! Production callers should call `install_devtools` once at startup
//! (per the rustdoc). If a buggy AP#11 consumer (e.g., a future
//! hot-reload trigger) accidentally invokes the install from N threads
//! simultaneously, DevTools MUST NOT panic, double-install, or return
//! divergent handles. Each caller MUST receive the same canonical
//! `DevToolsWindowId` — the idempotency contract holds under contention.
//!
//! # Two valid outcomes (per card § Binding contract #2)
//!
//! - (a) — DevTools survives + every caller gets the canonical handle.
//! - (b) — Not applicable: install_devtools doesn't have a "degrade
//!   gracefully" path for contention; the OnceLock is the survival
//!   mechanism. The test pins outcome (a).
//!
//! # Reproducibility (per card § Binding contract #4)
//!
//! Uses `std::sync::Barrier` to synchronize the 4 threads at the
//! install-call site so all four enter `install_devtools` as close to
//! simultaneously as possible. No `sleep`.
//!
//! # Main-thread contract
//!
//! `install_devtools` calls `openapp_trace::set_subscriber` which
//! debug-asserts main-thread on the FIRST install. The 4 threads here
//! race for the OnceLock; the winner installs the subscriber from its
//! thread, becoming the "main thread" for the openapp-trace slot from
//! that point on. Subsequent threads observe the OnceLock already set
//! and bypass `set_subscriber`. The test runs in an isolated binary,
//! so no cross-test contention.

use std::sync::{Arc, Barrier};

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsWindowId};

// SEAM-WITNESS-REVERT-ENV: OPENAPP_P4_26H_CONCURRENT_INSTALL_REVERT=1
// SEAM-TEST-TAXONOMY: cell=D8 × L1; kind=fault-tolerance-witness; mechanism=DevTools survives concurrent install_devtools calls from 4 threads and reports outcome-a: all 4 receive the same canonical DevToolsWindowId per the INSTALLED OnceLock idempotency contract; flake-tolerated=fault-injection
#[test]
fn concurrent_install_from_four_threads_returns_identical_handle() {
    if std::env::var("OPENAPP_P4_26H_CONCURRENT_INSTALL_REVERT").as_deref() == Ok("1") {
        panic!("OPENAPP_P4_26H_CONCURRENT_INSTALL_REVERT=1 — concurrent-install revert active");
    }

    const N_THREADS: usize = 4;
    let barrier = Arc::new(Barrier::new(N_THREADS));

    let handles: Vec<_> = (0..N_THREADS)
        .map(|_| {
            let b = Arc::clone(&barrier);
            std::thread::spawn(move || -> DevToolsWindowId {
                // All threads block here until every thread has reached
                // the barrier. The release fires all 4 wakes
                // simultaneously, maximizing the chance of contention on
                // the `INSTALLED` OnceLock.
                b.wait();
                install_devtools_with(DevToolsConfig::default())
            })
        })
        .collect();

    let ids: Vec<DevToolsWindowId> = handles
        .into_iter()
        .map(|h| h.join().expect("worker thread must not panic"))
        .collect();

    assert_eq!(
        ids.len(),
        N_THREADS,
        "all 4 worker threads returned a DevToolsWindowId"
    );

    // The canonical idempotency witness: every returned id is the
    // same. Per the `OnceLock<DevToolsWindowId>` in
    // `inner/window.rs`, only the first install allocates a fresh id;
    // all subsequent calls (including those that race for the slot)
    // observe the same canonical value.
    let canonical = ids[0];
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(
            *id, canonical,
            "thread {i} returned divergent handle {id:?} — expected canonical {canonical:?}; \
             the OnceLock idempotency contract MUST hold under concurrent install"
        );
    }

    // Inspected-app survival witness (per card § Binding contract #3):
    // after the 4-thread install race, subsequent `install_devtools`
    // calls from the test thread MUST also return the same canonical
    // id. DevTools' presence must not corrupt the slot for later
    // callers.
    let post_race = install_devtools_with(DevToolsConfig::default());
    assert_eq!(
        post_race, canonical,
        "post-race install on the test thread returns the same canonical id — \
         DevTools' OnceLock survival under contention is permanent, not a one-shot"
    );
}
