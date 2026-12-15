//! Phase 7.4 · C2 WITNESS W8 — `fetch` emits redacted `net::request` /
//! `net::response` on the main thread (ARCHITECTURE.md §15.3).
//!
//! Driving `fetch` over `https://host/p?token=hunter2` (feature off → the
//! transfer resolves `NoClient`, zero sockets) must emit:
//!
//!   * `net::request` with `path == "/p"` (the query string EXCLUDED — the
//!     `path` field is built from `url::Url::path()`, so a `?token=…` can never
//!     reach the ring — and NO field of ANY record contains `hunter2`);
//!   * `net::response` joined to the request by the same `task` id, carrying
//!     `outcome == "error"` / `error == "NoClient"`.
//!
//! The redaction is STRUCTURAL, not a scan — that is what makes it airtight.
//! Emits + subscriber install + drive all run on ONE install thread (the
//! trace slot is main-thread-pinned). Singleton worker + `shared_lock`.
//!
//! This witness drives the zero-socket `NoClient` path, reachable ONLY with the
//! bundled reference client compiled out. With the `ureq` feature on (the
//! default) `resolve_client` engages the lazy default, which would attempt a
//! real transfer — so the witness is gated `cfg(not(feature = "ureq"))` and runs
//! under `--no-default-features`, keeping it hermetic (R4). The redaction it
//! pins is feature-agnostic (it lives in `fetch`'s emit, not the transport).
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::thread::{self};
use std::time::{Duration, Instant};

use openapp_async::{
    drain_main_thread_queue, install_spawner, spawn_local, LocalBoxFuture, Spawner,
};
use openapp_net::{fetch, Request};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceRecord};

// ----- thread + serialization harness ---------------------------------------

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
    // SAFETY: every vtable fn is a no-op over the null data pointer (none
    // dereferences it), so the RawWaker contract is upheld.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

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
                    panic!("fetch future never resumed within the deadline");
                }
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

// ----- field helpers ---------------------------------------------------------

fn record_named<'a>(records: &'a [TraceRecord], name: &str) -> &'a TraceRecord {
    records
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("no `{name}` record was emitted"))
}

fn field<'a>(record: &'a TraceRecord, key: &str) -> &'a OwnedFieldValue {
    record
        .fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("`{}` has no `{key}` field", record.name))
}

fn str_field(record: &TraceRecord, key: &str) -> String {
    match field(record, key) {
        OwnedFieldValue::Str(s) => s.clone(),
        other => panic!("`{}`.`{key}` expected Str, got {other:?}", record.name),
    }
}

fn u64_field(record: &TraceRecord, key: &str) -> u64 {
    match field(record, key) {
        OwnedFieldValue::U64(n) => *n,
        other => panic!("`{}`.`{key}` expected U64, got {other:?}", record.name),
    }
}

// ----- the witness -----------------------------------------------------------

#[test]
fn fetch_emits_are_redacted_and_task_joined() {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());

    let records = with_main_thread(|| {
        let sub = TestSubscriber::install();
        install_spawner(Arc::new(MainThreadDrivingSpawner));

        spawn_local(async move {
            // Feature off + no client installed → NoClient, zero sockets. The
            // query carries a secret that must NOT reach the ring.
            let _ = fetch(Request::get("https://host/p?token=hunter2")).await;
        });
        drive_pending_to_completion();

        sub.subscriber().records()
    });

    let req = record_named(&records, "net::request");
    assert_eq!(str_field(req, "method"), "GET");
    assert_eq!(str_field(req, "scheme"), "https");
    assert_eq!(str_field(req, "host"), "host");
    assert_eq!(
        str_field(req, "path"),
        "/p",
        "net::request.path must be the query-free path segment"
    );

    // The secret appears in NO field of ANY record (structural redaction).
    for r in &records {
        for (k, v) in &r.fields {
            let rendered = match v {
                OwnedFieldValue::Str(s) => s.clone(),
                OwnedFieldValue::Debug(s) => s.clone(),
                _ => continue,
            };
            assert!(
                !rendered.contains("hunter2"),
                "the query secret leaked into `{}`.`{k}` = {rendered:?}",
                r.name
            );
        }
    }

    // net::response joins the request on `task` and reports the error by name.
    let resp = record_named(&records, "net::response");
    assert_eq!(
        u64_field(resp, "task"),
        u64_field(req, "task"),
        "net::response must join net::request on the same task id"
    );
    assert_eq!(str_field(resp, "outcome"), "error");
    assert_eq!(str_field(resp, "error"), "NoClient");
}
