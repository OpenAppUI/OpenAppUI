//! Phase 7.4 · C1 WITNESS W4 — a panic in `unblock`'s `work` is caught on the
//! worker and RE-RAISED (`resume_unwind`) at the await site on the main thread,
//! where `spawn_local`'s isolation emits `async::panic` — the runtime survives
//! (ARCHITECTURE.md §13.3; §15 `async::panic` payload binding).
//!
//! `spawn_local(async move { let _ = unblock(|| panic!("boom")).await; REACHED = true })`
//! under the real-hop `MainThreadDrivingSpawner`. The worker catches its own
//! panic and stores it in the cell; the returned future re-raises it in `poll`,
//! which unwinds through the awaiting task and is caught by that task's
//! `wrap_future` isolation → marshaled home → emitted on the main thread at
//! drain.
//!
//! Band-aid-immune observables (AP#15), all real trace facts:
//!   - EXACTLY one `async::panic` record (the await-site re-raise, not the
//!     worker — the worker's inner catch means its outer `wrap_closure` returns
//!     normally, so no worker-attributed emit);
//!   - `payload == "boom"` — a verbatim `Str` (NOT Debug-quoted, NOT redacted —
//!     §15 coupling);
//!   - `spawn.file` ends with THIS file and `spawn.line` == the `spawn_local`
//!     call site — attributed to the AWAITING task, not the offload site;
//!   - `REACHED == false` — code after `.await` never ran (the await unwinds);
//!   - a subsequent `spawn_blocking` still runs (the runtime survives).
//!
//! is_red = false after the fix (worker-side catch + await-site `resume_unwind`).
//! Singleton worker + `shared_lock` (openapp-trace pins one thread;
//! `--test-threads=1`).

use openapp_async::{
    drain_main_thread_queue, install_spawner, spawn_blocking, spawn_local, unblock, LocalBoxFuture,
    Spawner,
};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceKind, TraceRecord};
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::thread;
use std::time::{Duration, Instant};

// ----- thread + serialization harness (mirrors the seam witnesses) ---------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

use openapp_test_worker::on_main as with_main_thread;

fn noop_waker() -> Waker {
    fn no_op(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
    // SAFETY: every vtable fn is a no-op over the null data pointer.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

// ----- the enqueuing spawner (the test drives on the install thread) --------

thread_local! {
    static PENDING: RefCell<Vec<LocalBoxFuture<'static, ()>>> = const { RefCell::new(Vec::new()) };
}

struct MainThreadDrivingSpawner;

impl Spawner for MainThreadDrivingSpawner {
    fn spawn_local(&self, fut: LocalBoxFuture<'static, ()>) {
        PENDING.with(|q| q.borrow_mut().push(fut));
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        thread::spawn(work);
    }
}

/// Drive the pending future until it completes (or the awaiting task's
/// `wrap_future` converts a re-raised panic into `Ready(())`), bounded.
fn drive_pending_to_completion() {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        drain_main_thread_queue();
        let mut fut = match PENDING.with(|q| q.borrow_mut().pop()) {
            Some(f) => f,
            None => return,
        };
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(()) => return,
            Poll::Pending => {
                PENDING.with(|q| q.borrow_mut().push(fut));
                if Instant::now() >= deadline {
                    panic!("the awaiting task never resolved within the deadline");
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

// ----- capture helpers ------------------------------------------------------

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

// ----- the witness ----------------------------------------------------------

#[test]
fn worker_panic_reraises_as_async_panic_at_await_site_runtime_survives() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let (record_count, payload, spawn_file, spawn_line, reached, follow_up_ran, expected_line) =
        with_main_thread(|| {
            install_spawner(Arc::new(MainThreadDrivingSpawner));
            let sub_guard = TestSubscriber::install();

            let reached = Arc::new(AtomicBool::new(false));
            let rc = reached.clone();

            let expected_line = line!() + 1;
            drop(spawn_local(async move {
                let _ = unblock(|| panic!("boom")).await;
                // MUST be unreachable — the `.await` re-raises and unwinds.
                rc.store(true, Ordering::SeqCst);
            }));

            // Drive the awaiting task until the re-raise unwinds through it (its
            // `wrap_future` converts the panic into a completed task + a
            // marshaled emit).
            drive_pending_to_completion();
            // Run the marshaled `emit_async_panic` on THIS (main) thread.
            drain_main_thread_queue();

            // Runtime survives: a subsequent spawn_blocking runs to completion.
            let after = Arc::new(AtomicBool::new(false));
            let ai = after.clone();
            spawn_blocking(move || ai.store(true, Ordering::SeqCst));
            let d = Instant::now() + Duration::from_secs(5);
            while !after.load(Ordering::SeqCst) && Instant::now() < d {
                thread::sleep(Duration::from_millis(1));
            }
            let follow_up_ran = after.load(Ordering::SeqCst);

            let recs: Vec<TraceRecord> = sub_guard
                .subscriber()
                .records()
                .into_iter()
                .filter(|r| r.kind == TraceKind::Event && r.name == "async::panic")
                .collect();
            let count = recs.len();
            let (payload, file, line) = if count == 1 {
                let ev = &recs[0];
                (
                    field_str(ev, "payload"),
                    field_str(ev, "spawn.file"),
                    field_u64(ev, "spawn.line"),
                )
            } else {
                (String::new(), String::new(), 0)
            };

            (
                count,
                payload,
                file,
                line,
                reached.load(Ordering::SeqCst),
                follow_up_ran,
                expected_line as u64,
            )
            // sub_guard drops here, on the singleton (main) thread.
        });

    assert_eq!(
        record_count, 1,
        "EXACTLY one async::panic must be emitted (the await-site re-raise); got {record_count}"
    );
    assert_eq!(
        payload, "boom",
        "the payload MUST be a verbatim Str(\"boom\") re-raised from the worker (§15 coupling)"
    );
    assert!(
        spawn_file.ends_with(file!()),
        "spawn.file MUST be the AWAITING task's site (this test), not the offload site — got {spawn_file:?}"
    );
    assert_eq!(
        spawn_line, expected_line,
        "spawn.line MUST equal the spawn_local call site (the failure is attributed to the awaiting task)"
    );
    assert!(
        !reached,
        "code after .await MUST NOT run — the await re-raises and unwinds the task"
    );
    assert!(
        follow_up_ran,
        "the runtime MUST survive — a subsequent spawn_blocking runs to completion"
    );
}
