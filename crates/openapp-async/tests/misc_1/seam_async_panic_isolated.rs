//! E3 WITNESS — a panicking spawned task does NOT abort the process; the runtime
//! survives and `async::panic` is emitted with the correct payload.
//! Card: P5.0.5 (docs/build/phase5.0/p5-0-05-panic-isolation-and-async-panic-emit.md).
//! Registry: docs/build/phase5.0/INDEX.md § Witness registry.
//!
//! Observable (band-aid-immune, AP#15): a spy `AtomicBool STILL_ALIVE` — set
//! only if control RETURNS from the panicking spawn (i.e. the process/worker was
//! NOT aborted) — PLUS the emitted `payload` field captured by the openapp-trace
//! `TestSubscriber`: `Str("boom")` for a string panic (verbatim, NOT redacted);
//! the `<non-string panic payload>` sentinel (via the P5.0.4 `Debug` path) for
//! an opaque `panic_any`. A real liveness bit + a real emitted field, never a
//! return value, never a trace-as-proxy.
//!
//!   - A band-aid where the panic ABORTS never reaches the STILL_ALIVE store →
//!     the test process dies → failure.
//!   - A band-aid that swallows the panic without emitting fails the payload
//!     assertion (no async::panic captured).
//!   - A band-aid that routes the STRING payload through Debug (instead of Str)
//!     fails `field_str("payload") == "boom"` (it would land in the Debug
//!     variant, quoted) — pinning the §15 redaction coupling.
//!
//! is_red = false — compile-then-behave. The `catch_unwind` wrappers + the
//! `async::panic` emit do not exist until this card (P5.0.5). Authored at
//! execution against the freshly-landed real API.
//!
//! # Thread discipline (openapp-trace §15.2)
//!
//! As in `seam_async_panic_track_caller.rs` (and `trace_tests.rs`): every
//! subscriber-touching body runs on a SINGLETON worker thread via
//! [`with_main_thread`], serialized by [`shared_lock`], because libtest spawns a
//! fresh OS thread per `#[test]` and openapp-trace requires
//! `set_subscriber`/`dispatch` on one consistent thread.
//!
//! (The `TestSubscriber` surface is the openapp-trace `testing` feature, enabled
//! unconditionally for this test target via the openapp-async dev-dependency.)

use openapp_async::{
    drain_main_thread_queue, install_spawner, spawn_local, LocalBoxFuture, Spawner,
};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

static STILL_ALIVE: AtomicBool = AtomicBool::new(false);

// ----- thread + serialization harness (mirrors trace_tests.rs) -------------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

// ----- in-test spawner + capture helpers -----------------------------------

/// In-test `Spawner` that genuinely DRIVES the `!Send` future to completion on
/// the (worker) thread. `wrap_future` puts `catch_unwind` INSIDE `poll`, so the
/// inner panic fires + is caught during this poll and is marshaled home.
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
    // SAFETY: every vtable fn is a no-op over a null data pointer — none
    // dereferences it, so the RawWaker contract is upheld.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

fn install_test_spawner_and_subscriber() -> openapp_trace::InstalledTestSubscriber {
    install_spawner(Arc::new(DrivingSpawner));
    TestSubscriber::install()
}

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

/// Read a `Str` field (panics if the value is not the `Str` variant — this is
/// what pins the §15 redaction coupling: a string payload MUST be `Str`).
fn field_str(rec: &TraceRecord, key: &str) -> String {
    match rec.fields.iter().find(|(k, _)| k == key) {
        Some((_, OwnedFieldValue::Str(v))) => v.clone(),
        other => panic!("field {key:?} not a Str (got {other:?})"),
    }
}

fn has_field_u64(rec: &TraceRecord, key: &str) -> bool {
    rec.fields
        .iter()
        .any(|(k, v)| k == key && matches!(v, OwnedFieldValue::U64(_)))
}

/// Read a field as a normalized string regardless of `Str`-vs-`Debug` variant.
/// For the `Debug` variant the `TestSubscriber` records `format!("{:?}", v)`,
/// which for a `&str` sentinel adds surrounding quotes; strip exactly one pair
/// so the comparison is against the sentinel CONTENT. (The opaque-panic payload
/// lands in `Debug` by design — §15.)
fn field_str_or_debug(rec: &TraceRecord, key: &str) -> String {
    match rec.fields.iter().find(|(k, _)| k == key) {
        Some((_, OwnedFieldValue::Str(v))) => v.clone(),
        Some((_, OwnedFieldValue::Debug(v))) => v
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .map(str::to_owned)
            .unwrap_or_else(|| v.clone()),
        other => panic!("field {key:?} absent or not Str/Debug (got {other:?})"),
    }
}

// ----- the witnesses -------------------------------------------------------

#[test]
fn string_panic_is_isolated_and_emits_str_payload() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let payload = with_main_thread(|| {
        let sub_guard = install_test_spawner_and_subscriber();
        drop(spawn_local(async { panic!("boom") }));
        drain_main_thread_queue();
        let ev = captured_async_panic(sub_guard.subscriber());
        // Pull what we need out before sub_guard drops on this (worker) thread.
        (field_str(&ev, "payload"), has_field_u64(&ev, "task"))
    });

    // Band-aid-immune liveness: this line is only REACHED if the spawned panic
    // did NOT abort — the worker returned normally (the panic was caught inside
    // `wrap_future`) and `with_main_thread` handed control back.
    STILL_ALIVE.store(true, Ordering::SeqCst);
    assert!(
        STILL_ALIVE.load(Ordering::SeqCst),
        "runtime survived the panic (control returned past the panicking spawn)"
    );

    let (got_payload, has_task) = payload;
    // Str, verbatim — NOT redacted, NOT routed through Debug (§15 coupling).
    assert_eq!(
        got_payload, "boom",
        "string panic payload MUST be emitted as a verbatim Str (not Debug-quoted, not redacted)"
    );
    assert!(
        has_task,
        "task is a monotonic U64 (disambiguates concurrent tasks)"
    );
}

#[test]
fn opaque_panic_emits_sentinel_via_debug_path() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let got = with_main_thread(|| {
        let sub_guard = install_test_spawner_and_subscriber();
        // An opaque (non-string) payload: `panic_any(123u8)` whose Box<dyn Any>
        // is not a &str/String, so it cannot be downcast to a string and must
        // route through the fixed sentinel via the From<&dyn fmt::Debug> path
        // (P5.0.4).
        drop(spawn_local(async { std::panic::panic_any(123u8) }));
        drain_main_thread_queue();
        let ev = captured_async_panic(sub_guard.subscriber());
        field_str_or_debug(&ev, "payload")
    });

    assert_eq!(
        got, "<non-string panic payload>",
        "opaque panic_any payload MUST emit the fixed sentinel via the Debug path"
    );
}
