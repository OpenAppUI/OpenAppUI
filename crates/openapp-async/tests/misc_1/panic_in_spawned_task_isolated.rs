//! P5.0.7 ACCEPTANCE TEST #5 (CRATES.md Crate 16 Test Strategy `:2693`) —
//! a panic in a spawned task is ISOLATED: the runtime stays alive AND an
//! `async::panic` is emitted with the panic payload + the spawn-site
//! `track_caller` location.
//! Card: P5.0.7 (docs/build/phase5.0/p5-0-07-v01-test-suite.md).
//! Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! Band-aid-immune observable (AP#15), TWO independent facts:
//!   (a) RUNTIME SURVIVES — a liveness `AtomicBool` set AFTER the panicking
//!       spawn's lifecycle PLUS a SUBSEQUENT successful `spawn_local` that runs
//!       to completion (its own aggregator flips). If the panic aborted, neither
//!       the liveness store nor the follow-up spawn would be reached.
//!   (b) `async::panic` EMITTED with the genuine field VALUES — `payload` =
//!       `Str("boom")` (string panic, verbatim, NOT Debug-quoted, NOT redacted —
//!       §15 redaction coupling) AND `spawn.file`/`spawn.line` equal to the
//!       USER's `spawn_local` call site in THIS test (`line!()`-anchored — the
//!       track_caller fact, guard (a)'s integration form).
//! Never a return value, never a "a trace event fired at all" proxy — the field
//! VALUES are compared to known ground truth.
//!
//! is_red = false — GREEN acceptance test of the finished surface (P5.0.5 emit
//! + P5.0.6 drain). Authored at execution against the real API.
//!
//! # Thread discipline (openapp-trace §15.2)
//!
//! As the P5.0.5 seam witnesses do: every subscriber-touching body
//! (`install_spawner` + `TestSubscriber::install` + `spawn_local` + drain +
//! capture) runs on a SINGLETON worker thread via [`with_main_thread`],
//! serialized by [`shared_lock`], because libtest spawns a fresh OS thread per
//! `#[test]` and openapp-trace requires `set_subscriber`/`dispatch` on one
//! consistent thread. The USER's `spawn_local` call site lives inside that
//! worker closure, so `Location::caller()` resolves to the in-file line
//! regardless of which OS thread runs it. Run with `--test-threads=1`.

use openapp_async::{
    drain_main_thread_queue, install_spawner, spawn_local, LocalBoxFuture, Spawner,
};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

// ----- in-test driving spawner + capture helpers ---------------------------

/// In-test `Spawner` that genuinely DRIVES the `!Send` future to completion on
/// the (worker) thread by polling with a no-op waker. The E3 `wrap_future` puts
/// `catch_unwind` INSIDE `poll`, so the inner `panic!("boom")` fires + is caught
/// during this poll and is marshaled home via `main_thread_post` (run later at
/// `drain_main_thread_queue`). A stub that DROPPED the future would never reach
/// the panic and the witness would observe nothing — so we genuinely poll.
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

fn noop_waker() -> Waker {
    fn no_op(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
    // SAFETY: every vtable fn is a no-op over the null data pointer — none
    // dereferences it — so the RawWaker contract is upheld.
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

fn field_str(rec: &TraceRecord, key: &str) -> String {
    match rec.fields.iter().find(|(k, _)| k == key) {
        Some((_, OwnedFieldValue::Str(v))) => v.clone(),
        other => panic!("field {key:?} not a Str (got {other:?})"),
    }
}

fn field_u64(rec: &TraceRecord, key: &str) -> u64 {
    match rec.fields.iter().find(|(k, _)| k == key) {
        Some((_, OwnedFieldValue::U64(v))) => *v,
        other => panic!("field {key:?} not a U64 (got {other:?})"),
    }
}

// ----- liveness spy ---------------------------------------------------------

/// Set ONLY if control returns past the panicking spawn (the process/worker was
/// NOT aborted). A static so it survives the worker-thread hop.
static STILL_ALIVE: AtomicBool = AtomicBool::new(false);

// ----- the witness ----------------------------------------------------------

#[test]
fn panicking_spawn_is_isolated_runtime_survives_and_async_panic_emitted() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    // Carry the captured field values + the post-panic liveness facts out of the
    // worker thread.
    static SPAWN_LINE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    let captured = with_main_thread(|| {
        let sub_guard = install_test_spawner_and_subscriber();

        // The USER spawn-site: `line!()` read on the line ABOVE so `expected`
        // names the EXACT source line of the panicking `spawn_local(..)` below.
        let expected_line = line!() + 1;
        drop(spawn_local(async { panic!("boom") })); // <-- THE user call site (track_caller seam)
        SPAWN_LINE.store(expected_line as u64, Ordering::SeqCst);

        // The emit was posted via main_thread_post; run it on this (main) thread.
        drain_main_thread_queue();

        // (a) Liveness #1: control RETURNED past the panicking spawn (the worker
        // was NOT aborted) — we are still executing.
        STILL_ALIVE.store(true, Ordering::SeqCst);

        // (a) Liveness #2: a SUBSEQUENT successful spawn runs to COMPLETION,
        // flipping its own aggregator. If the panic had aborted the runtime, this
        // follow-up would never run.
        let after = Rc::new(Cell::new(false));
        let after_in = after.clone();
        drop(spawn_local(async move {
            after_in.set(true);
        }));
        drain_main_thread_queue();
        let follow_up_ran = after.get();

        // (b) The emitted async::panic field set.
        let ev = captured_async_panic(sub_guard.subscriber());
        let payload = field_str(&ev, "payload");
        let spawn_file = field_str(&ev, "spawn.file");
        let spawn_line = field_u64(&ev, "spawn.line");

        (payload, spawn_file, spawn_line, follow_up_ran)
        // sub_guard drops here, on the worker thread (restores prior subscriber).
    });

    let (payload, spawn_file, spawn_line, follow_up_ran) = captured;
    let expected_line = SPAWN_LINE.load(Ordering::SeqCst);

    // (a) RUNTIME SURVIVES — both liveness facts.
    assert!(
        STILL_ALIVE.load(Ordering::SeqCst),
        "runtime survived the panic (control returned past the panicking spawn)"
    );
    assert!(
        follow_up_ran,
        "a subsequent spawn_local ran to completion (the runtime is still usable after the panic)"
    );

    // (b) async::panic EMITTED with the genuine field VALUES.
    // payload: Str("boom") — verbatim, NOT Debug-quoted, NOT redacted (§15).
    assert_eq!(
        payload, "boom",
        "string panic payload MUST be a verbatim Str(\"boom\") (not Debug-quoted, not redacted)"
    );
    // spawn-site track_caller: the USER's call site in THIS test file.
    assert_eq!(
        spawn_line, expected_line,
        "spawn.line MUST equal the user's spawn_local call site (track_caller), not the shim"
    );
    assert!(
        spawn_file.ends_with(file!()),
        "spawn.file MUST be the user's source file (this test), not the dispatch shim — got {spawn_file:?}"
    );
}
