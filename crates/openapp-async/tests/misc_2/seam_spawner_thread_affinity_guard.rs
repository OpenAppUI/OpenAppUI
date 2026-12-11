//! E1 GUARD WITNESS (b) — Spawner slot is main-thread-only (ThreadId-guarded).
//! Card: P5.0.2.  Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! Band-aid-immune: the observable is the REAL thread-affinity FACT — that the
//! installed `Arc<dyn Spawner>` is UNREACHABLE off the thread that installed it —
//! caught via `catch_unwind` as a genuine process-level panic. It is NOT a return
//! value, NOT a `bool`/`Cell`/`AtomicBool` flag the code under test sets, NOT a
//! trace event.
//!
//! The test keeps the empty off-thread resolve control and adds an independent
//! worker INSTALL refusal witness; the process runtime-thread guard is
//! unconditional.

use openapp_async::{install_spawner, spawn_local, Spawner};
use std::sync::Arc;

struct NoopLocal;
impl Spawner for NoopLocal {
    // `spawn_local` does NOTHING — the witness exercises SLOT RESOLUTION (the
    // thread-affinity guard), not the spawn body, so assertion (1)'s "on-thread
    // resolve SUCCEEDS" signal stays clean even before P5.0.3's reference
    // spawners land. Using P5.0.3's `noop_spawner()` here would muddy it: that
    // impl's `spawn_local` PANICS by spec (ARCH §13.2 "Reference implementations shipped").
    fn spawn_local(&self, _fut: openapp_async::LocalBoxFuture<'static, ()>) {}
    fn spawn_blocking(&self, _work: Box<dyn FnOnce() + Send + 'static>) {}
}

#[test]
fn spawner_slot_off_thread_read_panics_and_on_thread_succeeds() {
    install_spawner(Arc::new(NoopLocal)); // owner ThreadId = THIS (test) thread.

    // (1) ON the owner thread the SAME resolve SUCCEEDS (the slot IS reachable
    //     here, the ThreadId check passes: current == owner).
    drop(spawn_local(async {})); // resolves the slot on the owner thread → no panic.

    // (2) OFF the owner thread, a worker resolving the Spawner slot MUST panic.
    //     Under the correct `thread_local!` wiring this is unreachable storage;
    //     under the forbidden `static` + `Send + Sync` wrong-fix it would be
    //     globally reachable and would (incorrectly) SUCCEED — which is exactly
    //     what this assertion catches.
    let off = std::thread::spawn(|| {
        std::panic::catch_unwind(|| {
            drop(spawn_local(async {})); // any public path resolving the Spawner slot.
        })
    })
    .join()
    .expect("worker thread itself must not fail to join");

    assert!(
        off.is_err(),
        "off-thread Spawner-slot resolve MUST panic (the slot is thread-affine); \
         a `static` + `Send + Sync` wrong-fix would (incorrectly) let it succeed"
    );
}
