//! **P5.0H-02 (async half) — miri model of the `spawner.rs` `thread_local!`
//! accessor + the `main_thread.rs` post/drain `Box<dyn FnOnce>` lifecycle.**
//!
//! ## Status: RUNNABLE under miri (nightly). The body is GREEN under a normal
//! `cargo test` too; only miri exercises the UB / leak / thread-local-discipline
//! detection that is the POINT.
//!
//! ## Why miri here even though `openapp-async` has ZERO `unsafe`
//!
//! `openapp-async/src/{spawner.rs, main_thread.rs, panic.rs}` contain NO
//! `unsafe` block (verified: the only `unsafe` in the async substrate's
//! dependency closure is `openapp-trace/src/subscriber.rs`, covered by the
//! sibling miri witness). But miri still earns its keep on the async crate:
//!
//!   - **`thread_local!` discipline (spawner.rs:40-66).** `with_spawner`
//!     `RefCell::borrow()`s the per-thread `SPAWNER` slot and asserts the owner
//!     `ThreadId`. miri models `thread_local!` initialization/teardown order
//!     and `RefCell` dynamic-borrow correctness; it catches a borrow held
//!     across a re-entrant `with_spawner` (a `RefCell` double-borrow panic is a
//!     real defect miri surfaces deterministically) and any thread-local
//!     teardown-order UB.
//!   - **`Box<dyn FnOnce() + Send>` job lifecycle (main_thread.rs:88-116).**
//!     `post` `Box`es the closure into the mpsc FIFO; `drain` `pop`s and runs
//!     it. miri's leak detector audits that every posted-but-undrained job is
//!     freed (the channel + receiver drop path), and that no job is run twice
//!     or after free across the worker→main hop. A captured `Arc` that leaks
//!     (a missed `drop`) is a miri leak error.
//!
//! ## Observable (band-aid-immune)
//!
//! miri's own UB/leak verdict (non-zero exit + diagnostic) is the
//! band-aid-immune teeth. The in-test asserts pin the FUNCTIONAL effects
//! (the off-thread resolve panics; the drained closures run on the main thread
//! FIFO; the captured `Arc` strong-count returns to baseline after drain — a
//! real refcount, not a return value / bool / trace proxy) so the witness is
//! meaningful under plain `cargo test` as well.
//!
//! ## Invocation (card §"Invocation")
//!
//! ```text
//! rustup toolchain install nightly --component miri
//! cd $WORKTREE
//! export CARGO_TARGET_DIR=$REPO/.claude/p50h-cache-miri  # SEPARATE miri target dir
//! # `-Zmiri-ignore-leaks` is NOT set — we WANT the leak detector on. The
//! # off-thread-resolve sub-check spawns a thread that PANICS by design; miri
//! # needs `-Zmiri-disable-isolation` only if the test reads the clock/env (it
//! # does not), so the base flags suffice:
//! MIRIFLAGS="-Zmiri-strict-provenance -Zmiri-tree-borrows" \
//!   cargo +nightly miri test -p openapp-async \
//!   --test miri_spawner_threadlocal_and_queue -- --test-threads=1
//! ```
//!
//! SEPARATE target dir (miri rebuilds std; do not poison the normal cache).
//! `--test-threads=1` keeps the process-global `MainThreadProxy` `OnceLock`
//! single-installer (first-install-wins) and the `SPAWNER` thread-local owned
//! by the one test thread.
//!
//! ## Hygiene
//!
//! DO NOT `#[ignore]`. DO NOT weaken the panic/FIFO/refcount asserts.

use std::sync::{Arc, Mutex};

use openapp_async::{
    drain_main_thread_queue, install_spawner, main_thread_post, spawn_local, LocalBoxFuture,
    Spawner,
};

/// Minimal in-test spawner. `spawn_local` does nothing (the witness exercises
/// SLOT RESOLUTION + the queue, not the spawn body); `spawn_blocking` is
/// unreachable here.
struct NoopLocal;
impl Spawner for NoopLocal {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {}
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {
        unreachable!("this witness never spawn_blocking");
    }
}

/// SINGLE `#[test]` for the whole binary — `install_spawner` writes the
/// process-global `MainThreadProxy` `OnceLock` (first-install-wins) AND the
/// `SPAWNER` thread-local is owned by the installing thread; running both
/// sub-checks in one fn keeps the owner ThreadId stable for the resolve path.
#[test]
fn spawner_threadlocal_and_queue_are_sound_under_miri() {
    install_spawner(Arc::new(NoopLocal)); // owner = THIS thread; installs the proxy
    let main_id = std::thread::current().id();

    // ── Sub-check 1: the `thread_local!` SPAWNER accessor. ON the owner thread
    // the resolve SUCCEEDS (no panic, no RefCell double-borrow under miri).
    drop(spawn_local(async {})); // resolves SPAWNER via with_spawner on the owner thread

    // OFF the owner thread the resolve MUST panic — the worker has its OWN
    // empty `thread_local!` slot (the install never reached it). miri models
    // the per-thread slot init so this is the genuine thread-local-affinity
    // FACT, caught as a process-level panic.
    let off = std::thread::spawn(|| {
        std::panic::catch_unwind(|| {
            drop(spawn_local(async {}));
        })
    })
    .join()
    .expect("worker thread must join");
    assert!(
        off.is_err(),
        "off-thread Spawner thread_local resolve MUST panic (slot is thread-affine)"
    );

    // ── Sub-check 2: the `Box<dyn FnOnce> ` queue lifecycle. Post N closures
    // each capturing a clone of a shared `Arc`; drain runs them FIFO on the
    // main thread. The OBSERVABLE is (a) the FIFO buffer, (b) the per-closure
    // ThreadId, and (c) the `Arc` strong count returning to BASELINE after the
    // drained closures are dropped — a real refcount miri audits for leaks.
    let log = Arc::new(Mutex::new(Vec::<u32>::new()));
    let token = Arc::new(()); // refcount sentinel: each posted closure clones it
    let baseline = Arc::strong_count(&token);

    for i in 0..5u32 {
        let log = Arc::clone(&log);
        let captured = Arc::clone(&token); // rides into the Box<dyn FnOnce>
        main_thread_post(move || {
            assert_eq!(
                std::thread::current().id(),
                main_id,
                "drained closure must run on the main thread"
            );
            let _hold = captured; // moved-in clone dropped when the closure runs
            log.lock().unwrap().push(i);
        });
    }

    // Post DEFERS: nothing ran yet, and the 5 captured clones are alive in the
    // queued boxes (strong count is baseline + 5).
    assert!(
        log.lock().unwrap().is_empty(),
        "post must DEFER (no inline run)"
    );
    assert_eq!(
        Arc::strong_count(&token),
        baseline + 5,
        "5 queued closures each hold a captured Arc clone before drain"
    );

    drain_main_thread_queue(); // run all 5 FIFO on the main thread

    assert_eq!(
        *log.lock().unwrap(),
        vec![0, 1, 2, 3, 4],
        "drained closures run FIFO on the main thread"
    );
    // After drain, every closure (and its captured clone) is dropped — the
    // strong count returns to baseline. A leaked closure box (a job freed
    // incorrectly, or never run/dropped) leaves the count high → a real
    // refcount regression miri's leak detector ALSO traps.
    assert_eq!(
        Arc::strong_count(&token),
        baseline,
        "after drain every closure box (and its captured Arc) is dropped — no leak"
    );
}
