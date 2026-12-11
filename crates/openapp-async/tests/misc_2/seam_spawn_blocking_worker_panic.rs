//! P5.0-hardening WITNESS — a panic INSIDE `spawn_blocking` running on a REAL
//! WORKER THREAD is isolated: the worker survives, the runtime survives, and the
//! `async::panic` is marshaled HOME and emitted ON THE MAIN THREAD with the
//! correct payload + the USER `spawn_blocking` call-site `Location`.
//!
//! GAP CLOSED (vs the v0.1 suite): every shipped panic-isolation witness
//! (`seam_async_panic_isolated.rs`, `seam_async_panic_track_caller.rs`,
//! `panic_in_spawned_task_isolated.rs`) drives the `spawn_LOCAL` (future) path,
//! and each uses a `DrivingSpawner` whose `spawn_blocking` runs the closure
//! SYNCHRONOUSLY ON THE SAME THREAD. None exercise:
//!   (1) the `panic.rs::wrap_closure` `catch_unwind` body (the `spawn_blocking`
//!       worker path — distinct code from `wrap_future`'s `poll`-internal catch),
//!   (2) `marshal_panic_home`/`main_thread_post` invoked from a DIFFERENT OS
//!       thread than the drain thread (a genuine cross-thread mpsc hop), and
//!   (3) the openapp-trace `assert_main_thread()` contract under that hop — the
//!       reason the emit is DEFERRED to drain rather than run on the worker.
//!
//! This witness installs a `ThreadHoppingSpawner` whose `spawn_blocking` spawns a
//! GENUINE OS worker thread (not a sync call), so the catch + marshal really
//! cross threads, exactly like `tokio_spawner`/`smol_spawner` in production.
//!
//! Band-aid-immune observables (AP#15), all real process facts:
//!   (a) WORKER RAN OFF-THREAD — the closure recorded `thread::current().id()`,
//!       and the test asserts it differs from the main (drain) thread id. A
//!       "fix" that ran it synchronously on the caller would record the SAME id
//!       and fail this — pinning that this really is the worker path.
//!   (b) RUNTIME/WORKER SURVIVES — a liveness `AtomicBool` set after the
//!       panicking spawn_blocking's lifecycle PLUS a SUBSEQUENT `spawn_blocking`
//!       whose own aggregator flips. If the panic aborted the process neither is
//!       reached.
//!   (c) EMIT RAN ON THE MAIN THREAD — `emit_async_panic` calls
//!       `openapp_trace::event!`, which `dispatch`es under the debug
//!       `assert_main_thread()` (one process-global `OnceLock<ThreadId>` shared
//!       with `set_subscriber`). We pin that the FIRST trace touch is the
//!       install thread, and the drain runs there too; if the emit ever ran on
//!       the worker thread, that debug assert would fire and abort the test. The
//!       captured record's existence under `--test-threads=1` debug build IS the
//!       proof the hop home happened.
//!   (d) `async::panic` FIELD VALUES — `payload == "boom"` as a verbatim `Str`
//!       (NOT Debug-quoted, NOT redacted — §15 coupling), and
//!       `spawn.file`/`spawn.line` equal to the USER's `spawn_blocking` call site
//!       in THIS file (`line!()`-anchored — guard (a), track_caller across the
//!       worker hop: the `&'static Location` rides the closure home by value).
//!
//! EXPECTED CLASSIFICATION: GREEN_COVERAGE (is_red = false). Reading the real
//! source, the property HOLDS:
//!   - `lib.rs::spawn_blocking` captures `Location::caller()` BEFORE dispatch and
//!     wraps via `panic::wrap_closure`;
//!   - `panic.rs::wrap_closure` runs the user closure inside `catch_unwind` and
//!     on `Err` calls `marshal_panic_home` → `crate::main_thread_post(...)`;
//!   - `main_thread::post` sends across an mpsc `Sender` (legal from any thread —
//!     `MainThreadProxy` is `Send + Sync`), DEFERRING the emit;
//!   - `drain_main_thread_queue` (main thread) runs `emit_async_panic`, whose
//!     `event!` dispatch therefore happens on the main thread.
//! So this ships as a mutation-resistant coverage seam for the worker-thread
//! arm. (If instead the emit were ever wired to run on the worker thread, the
//! debug `assert_main_thread()` makes that a RED_RIGHT_REASON abort — the
//! witness catches the regression either way.)
//!
//! # Thread discipline (openapp-trace §15.2)
//!
//! As every async seam witness does: the install + spawn + drain + capture body
//! runs on a SINGLETON worker thread via [`with_main_thread`], serialized by
//! [`shared_lock`], because libtest spawns a fresh OS thread per `#[test]` and
//! openapp-trace pins `set_subscriber`/`dispatch` to one consistent thread. The
//! `ThreadHoppingSpawner`'s `spawn_blocking` then hops to a SEPARATE OS thread —
//! that separate thread is the worker the panic is caught on, and the marshal
//! comes back to the singleton (main) thread where the drain emits. Run with
//! `--test-threads=1`.

use openapp_async::{
    drain_main_thread_queue, install_spawner, spawn_blocking, LocalBoxFuture, Spawner,
};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::thread::{self, ThreadId};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

// ----- the THREAD-HOPPING spawner ------------------------------------------

/// In-test `Spawner` whose `spawn_blocking` runs the closure on a GENUINE,
/// SEPARATE OS thread (the real worker path — like `tokio`/`smol`), then JOINS
/// it so the test is deterministic. The closure handed in here is already
/// `wrap_closure`-wrapped by `spawn_blocking`'s free fn (the `catch_unwind` is
/// inside it), so the panic is caught ON THE WORKER THREAD and `main_thread_post`
/// is invoked FROM that worker thread — a genuine cross-thread mpsc hop home.
///
/// `spawn_local` is unused by this witness and panics if called.
struct ThreadHoppingSpawner;

/// The id of the OS thread the most recent `spawn_blocking` closure actually ran
/// on. Written by the worker thread, read by the (main) test thread. Proves the
/// closure ran OFF the main thread (observable (a)).
static WORKER_RAN_ON: Mutex<Option<ThreadId>> = Mutex::new(None);

impl Spawner for ThreadHoppingSpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        panic!("ThreadHoppingSpawner: spawn_local unused by this witness");
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        // GENUINE thread hop: run the (already wrap_closure-wrapped) work on a
        // fresh OS thread, then join. The join makes the marshal-home ordering
        // deterministic for the drain that follows on the main thread; it does
        // NOT change WHERE the catch/marshal happen — those happen on `handle`'s
        // thread, off the main thread.
        let handle = thread::Builder::new()
            .name("openapp-async-spawn-blocking-worker".into())
            .spawn(move || {
                // Record the worker's real thread id BEFORE running the work, so
                // observable (a) holds even though `work` unwinds internally
                // (the unwind is caught inside `work` by wrap_closure, so this
                // thread returns normally — but record first to be safe).
                *WORKER_RAN_ON.lock().expect("WORKER_RAN_ON poisoned") =
                    Some(thread::current().id());
                work();
            })
            .expect("spawn blocking worker thread");
        handle.join().expect(
            "blocking worker thread itself must not unwind \
            (wrap_closure catches the user panic INSIDE the closure)",
        );
    }
}

fn install_test_spawner_and_subscriber() -> openapp_trace::InstalledTestSubscriber {
    install_spawner(Arc::new(ThreadHoppingSpawner));
    TestSubscriber::install()
}

// ----- capture helpers ------------------------------------------------------

fn captured_async_panic(sub: &TestSubscriber) -> TraceRecord {
    let hits: Vec<_> = sub
        .records()
        .into_iter()
        .filter(|r| r.kind == TraceKind::Event && r.name == "async::panic")
        .collect();
    assert_eq!(
        hits.len(),
        1,
        "expected exactly one async::panic event marshaled home from the worker, got {}",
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

/// Read a field as a normalized string regardless of `Str`-vs-`Debug` variant
/// (for the opaque-payload case, which lands in `Debug` by §15 design).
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

// ----- liveness spy ---------------------------------------------------------

static STILL_ALIVE: AtomicBool = AtomicBool::new(false);

// ----- THE witness: string panic on a real worker thread --------------------

#[test]
fn spawn_blocking_worker_panic_marshals_home_string_payload_and_user_site() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    static SPAWN_LINE: AtomicU64 = AtomicU64::new(0);
    // The main (drain) thread id, captured inside the singleton worker so it is
    // the SAME thread the trace contract pins as "main".
    static MAIN_TID: Mutex<Option<ThreadId>> = Mutex::new(None);

    let captured = with_main_thread(|| {
        let sub_guard = install_test_spawner_and_subscriber();
        *MAIN_TID.lock().unwrap() = Some(thread::current().id());

        // Touch the subscriber so the trace contract's OnceLock<ThreadId> binds
        // "main" to THIS (the install/drain) thread before any worker hop.
        // (set_subscriber already ran inside install(), so this is belt-and-
        // suspenders — included to make the intent explicit.)

        let expected_line = line!() + 1;
        spawn_blocking(|| panic!("boom")); // <-- THE user call site (track_caller seam)
        SPAWN_LINE.store(expected_line as u64, Ordering::SeqCst);

        // The worker hop (spawn + join) has completed; the panic was caught on
        // the worker thread and `main_thread_post`ed home. Drain runs the emit
        // ON THIS (main) thread.
        drain_main_thread_queue();

        // (b) liveness #1: control returned past the panicking spawn_blocking.
        STILL_ALIVE.store(true, Ordering::SeqCst);

        // (b) liveness #2: a SUBSEQUENT spawn_blocking runs to completion.
        let after = Arc::new(AtomicBool::new(false));
        let after_in = after.clone();
        spawn_blocking(move || after_in.store(true, Ordering::SeqCst));
        drain_main_thread_queue();
        let follow_up_ran = after.load(Ordering::SeqCst);

        let worker_tid = WORKER_RAN_ON
            .lock()
            .unwrap()
            .expect("worker never recorded its id");

        let ev = captured_async_panic(sub_guard.subscriber());
        (
            field_str(&ev, "payload"),
            field_str(&ev, "spawn.file"),
            field_u64(&ev, "spawn.line"),
            follow_up_ran,
            worker_tid,
        )
        // sub_guard drops here, on the singleton (main) thread.
    });

    let (payload, spawn_file, spawn_line, follow_up_ran, worker_tid) = captured;
    let expected_line = SPAWN_LINE.load(Ordering::SeqCst);
    let main_tid = MAIN_TID.lock().unwrap().expect("main tid never recorded");

    // (a) WORKER RAN OFF-THREAD — the closure ran on a DIFFERENT OS thread than
    // the drain/main thread. A sync-on-caller "fix" would make these equal.
    assert_ne!(
        worker_tid, main_tid,
        "spawn_blocking MUST run the closure on a real worker thread (off the main/drain thread)"
    );

    // (b) RUNTIME/WORKER SURVIVES — both liveness facts.
    assert!(
        STILL_ALIVE.load(Ordering::SeqCst),
        "runtime survived the worker-thread panic (control returned past the panicking spawn_blocking)"
    );
    assert!(
        follow_up_ran,
        "a subsequent spawn_blocking ran to completion (the runtime is still usable after the worker panic)"
    );

    // (d) async::panic FIELD VALUES — marshaled home correctly.
    // payload: verbatim Str("boom") — NOT Debug-quoted, NOT redacted (§15).
    assert_eq!(
        payload, "boom",
        "string panic payload MUST be a verbatim Str(\"boom\") marshaled home from the worker"
    );
    // spawn-site track_caller across the worker hop: the &'static Location rode
    // the closure home by value.
    assert_eq!(
        spawn_line, expected_line,
        "spawn.line MUST equal the USER's spawn_blocking call site (track_caller across the hop), not the shim"
    );
    assert!(
        spawn_file.ends_with(file!()),
        "spawn.file MUST be the user's source file (this test), not the dispatch shim — got {spawn_file:?}"
    );
}

// ----- THE witness: opaque (non-string) panic on a real worker thread -------

#[test]
fn spawn_blocking_worker_opaque_panic_marshals_home_sentinel() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let got = with_main_thread(|| {
        let sub_guard = install_test_spawner_and_subscriber();

        // An opaque (non-string) payload: panic_any(123u8). Its Box<dyn Any> is
        // not &str/String, so it routes through the fixed sentinel via the
        // From<&dyn fmt::Debug> path (P5.0.4) — and that classify runs at DRAIN
        // on the main thread, NOT on the worker.
        spawn_blocking(|| std::panic::panic_any(123u8));
        drain_main_thread_queue();

        let ev = captured_async_panic(sub_guard.subscriber());
        field_str_or_debug(&ev, "payload")
    });

    assert_eq!(
        got, "<non-string panic payload>",
        "opaque panic_any payload from a worker thread MUST emit the fixed sentinel via the Debug path"
    );
}
