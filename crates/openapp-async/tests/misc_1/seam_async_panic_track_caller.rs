//! E3 GUARD WITNESS (a) — the emitted `async::panic` spawn.file/spawn.line/
//! spawn.col EQUAL the USER's `spawn_local` call site, NOT the dispatch shim.
//! Card: P5.0.5 (docs/build/phase5.0/p5-0-05-panic-isolation-and-async-panic-emit.md).
//! Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! Observable (band-aid-immune, AP#15): the EMITTED `spawn.file`/`spawn.line`/
//! `spawn.col` FIELD VALUES — captured into an openapp-trace `TestSubscriber` —
//! compared to the test-KNOWN user call site (`line!()`). It is a process fact
//! (where `Location::caller()` resolved), NOT a return value, NOT a bool the
//! code-under-test flips, NOT a trace-as-proxy: the asserted thing IS the
//! emitted location.
//!
//! is_red = true (conceptual). GREEN under correct wiring (`#[track_caller]` on
//! the FREE fn + `Location::caller()` read at the TOP, before `with_spawner`
//! dispatches into `dyn Spawner`). It goes RED under the specific wrong-fix the
//! guard forbids: `#[track_caller]` on the *trait method* (or capturing
//! `Location` AFTER dispatch) → `spawn.line` resolves to the dispatch shim, not
//! the user line → the `assert_eq!` FIRES. `#[track_caller]` does not survive
//! virtual dispatch (§13.2 "Panic isolation").
//!
//! # Thread discipline (openapp-trace §15.2)
//!
//! `set_subscriber`/`dispatch` must run on the SAME OS thread (the
//! `assert_main_thread` debug-check), but libtest spawns a fresh OS thread per
//! `#[test]` even under `--test-threads=1`. So — exactly as
//! `openapp-trace/tests/trace_tests.rs` does — every subscriber-touching body
//! (install_spawner + TestSubscriber::install + spawn_local + drain + the
//! capture) runs on a SINGLETON worker thread via [`with_main_thread`],
//! serialized by [`shared_lock`]. The USER's `spawn_local` call site lives
//! inside that worker closure, so `Location::caller()` resolves to the in-file
//! line regardless of which OS thread runs it.
//!
//! (The `TestSubscriber` surface is the openapp-trace `testing` feature, enabled
//! unconditionally for this test target via the openapp-async dev-dependency — so
//! no per-crate `cfg(feature = "testing")` gate is needed here.)

use openapp_async::{
    drain_main_thread_queue, install_spawner, spawn_local, LocalBoxFuture, Spawner,
};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

// ----- thread + serialization harness (mirrors trace_tests.rs) -------------

/// Process-wide lock serializing the subscriber-touching tests (shared global
/// slots: the trace subscriber, the `MainThreadProxy` OnceLock, the `Spawner`
/// thread_local on the worker thread).
fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Run `f` on the singleton worker thread; propagate its panic back so test
/// failures still surface as failures.
use openapp_test_worker::on_main as with_main_thread;

// ----- in-test spawner + capture helpers -----------------------------------

/// In-test `Spawner` that genuinely DRIVES the `!Send` future to completion on
/// the (worker) thread by polling it with a no-op waker. The E3 `wrap_future`
/// puts `catch_unwind` INSIDE `poll`, so the inner `panic!("boom")` fires during
/// THIS poll, is caught, and is marshaled home via `main_thread_post` (run later
/// at `drain_main_thread_queue`). We must genuinely poll — a stub that drops the
/// future would never reach the panic and the witness would observe nothing.
struct DrivingSpawner;

impl Spawner for DrivingSpawner {
    fn spawn_local(&self, mut fut: LocalBoxFuture<'static, ()>) {
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        loop {
            if let Poll::Ready(()) = fut.as_mut().poll(&mut cx) {
                break;
            }
        }
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        work();
    }
}

/// A `Waker` whose every vtable fn is a no-op over a null data pointer.
fn noop_waker() -> Waker {
    fn no_op(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
    // SAFETY: none of the vtable fns dereference the null data pointer — they
    // are all no-ops — so the RawWaker contract is upheld.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

fn install_test_spawner_and_subscriber() -> openapp_trace::InstalledTestSubscriber {
    install_spawner(Arc::new(DrivingSpawner));
    TestSubscriber::install()
}

/// The single captured `async::panic` event. Panics unless there is exactly one.
fn captured_async_panic(sub: &TestSubscriber) -> TraceRecord {
    let hits: Vec<_> = sub
        .records()
        .into_iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "async::panic")
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "expected exactly one async::panic event, got {}",
        hits.len()
    );
    hits.into_iter().next().unwrap()
}

fn field_u64(rec: &TraceRecord, key: &str) -> u64 {
    match rec.fields.iter().find(|(k, _)| k == key) {
        Some((_, OwnedFieldValue::U64(v))) => *v,
        other => panic!("field {key:?} not a U64 (got {other:?})"),
    }
}

fn field_str(rec: &TraceRecord, key: &str) -> String {
    match rec.fields.iter().find(|(k, _)| k == key) {
        Some((_, OwnedFieldValue::Str(v))) => v.clone(),
        other => panic!("field {key:?} not a Str (got {other:?})"),
    }
}

// ----- the witness ---------------------------------------------------------

#[test]
fn async_panic_spawn_site_is_user_call_site_not_shim() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // Carry the (expected user line, emitted spawn.*) out of the worker thread
    // for the assertions. The spawn_local call site MUST live on the worker
    // thread (same OS thread as set_subscriber/dispatch); `Location::caller()`
    // still resolves to the in-file source line wherever it runs.
    static SPAWN_LINE: AtomicU64 = AtomicU64::new(0);

    let (got_line, got_file, got_col) = with_main_thread(|| {
        let sub_guard = install_test_spawner_and_subscriber();

        // `line!()` is read on the line ABOVE the spawn so `expected` names the
        // EXACT source line of the `spawn_local(..)` call below.
        let expected_line = line!() + 1;
        drop(spawn_local(async { panic!("boom") })); // <-- THE user call site (guard-(a) seam)
        SPAWN_LINE.store(expected_line as u64, Ordering::SeqCst);

        // The emit was posted via main_thread_post; run it on this (main) thread.
        drain_main_thread_queue();

        let ev = captured_async_panic(sub_guard.subscriber());
        (
            field_u64(&ev, "spawn.line"),
            field_str(&ev, "spawn.file"),
            field_u64(&ev, "spawn.col"),
        )
        // sub_guard drops here, on the worker thread (restores prior subscriber).
    });

    let expected_line = SPAWN_LINE.load(Ordering::SeqCst);

    // Band-aid-immune: the EMITTED spawn.line MUST equal the user's call site.
    // Under #[track_caller]-on-the-trait-method, Location::caller() resolves to
    // the dispatch shim and this assertion FIRES (guard (a) RED).
    assert_eq!(
        got_line, expected_line,
        "spawn.line MUST equal the user's spawn_local call site, not the dispatch shim"
    );
    assert!(
        got_file.ends_with(file!()),
        "spawn.file MUST be the user's source file (this test), not the shim's — got {got_file:?}"
    );
    assert!(
        got_col > 0,
        "spawn.col is captured (U64, 1-based column of the user call)"
    );
}
