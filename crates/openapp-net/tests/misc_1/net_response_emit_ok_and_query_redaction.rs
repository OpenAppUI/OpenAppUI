//! Phase 7.4 · covA — the `net::response` OK-arm emit + structural query
//! redaction (ARCHITECTURE.md §15.3).
//!
//! The redaction witness W8 (`trace_redaction.rs`) pins the ERROR arm
//! (`outcome == "error"` / `error == "NoClient"`). Its dual — the SUCCESS arm —
//! was unpinned. This closes it:
//!
//!   * `ok_arm_emit_carries_status_bytes_and_duration` drives a REAL `Ok` fetch
//!     over a `file://` temp file through the async `fetch` (the drive seam) and
//!     asserts the emitted `net::response` carries `outcome == "status"`,
//!     `status == 200`, `bytes == body.len()`, a present `duration_ms`, and joins
//!     its `net::request` on the same `task`.
//!   * `query_token_reaches_no_emitted_field` drives `https://host/p?token=SECRET`
//!     through a FAKE `HttpClient` returning `Ok` and asserts the secret appears
//!     in NO field of ANY record — the query is excluded STRUCTURALLY (the emit
//!     reads `url::Url::path()`, never `query()`), and the OK arm is exercised
//!     (`outcome == "status"`), proving the redaction holds on the success path
//!     too, not just the zero-socket error path.
//!
//! Hermetic (R4): `file://` temp file + a FAKE client (zero sockets). The fake is
//! installed BEFORE any `http`/`https` fetch, so with the `ureq` feature on it
//! wins the first-install-wins slot and the lazy default never engages — the test
//! is feature-agnostic and never touches the network.
//!
//! Threading: the trace slot + spawner are process-global and MAIN-thread-pinned
//! (`openapp-trace`'s `assert_main_thread`). Every test body therefore runs on ONE
//! singleton install thread, serialized by `shared_lock`; `noop_spawner` makes the
//! offload synchronous so a single poll drives `fetch` to completion on that
//! thread (the `unblock` degradation contract).

use std::future::Future;
use std::io::Write;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

use openapp_async::{install_spawner, noop_spawner};
use openapp_net::{fetch, HttpClient, NetError, Request, Response};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceRecord};

// ----- singleton install thread + serialization ------------------------------

fn shared_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

/// Run `f` on the one pinned install thread and marshal its result back.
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

/// Drive `fetch(request)` to completion and return the emitted records. Under
/// `noop_spawner` the `unblock` offload runs synchronously, so the future is
/// `Ready` on its first poll — no runtime, no thread hop, no drain.
fn drive_fetch(request: Request) -> Vec<TraceRecord> {
    let _guard = shared_lock().lock().unwrap_or_else(|e| e.into_inner());
    with_main_thread(move || {
        let sub = TestSubscriber::install();
        install_spawner(noop_spawner());

        let mut fut = Box::pin(fetch(request));
        let waker = noop_waker();
        let mut cx = Context::from_waker(&waker);
        match fut.as_mut().poll(&mut cx) {
            Poll::Ready(_) => {}
            Poll::Pending => {
                panic!("under noop_spawner fetch must be Ready on its first poll")
            }
        }

        sub.subscriber().records()
    })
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

// ----- OK-arm emit witness (file://, no client) ------------------------------

#[test]
fn ok_arm_emit_carries_status_bytes_and_duration() {
    let body = b"ok-arm-body-1234"; // 16 bytes
    let mut tmp = tempfile::NamedTempFile::new().expect("temp file");
    tmp.write_all(body).expect("write temp bytes");
    let url = url::Url::from_file_path(tmp.path())
        .expect("absolute path -> file url")
        .to_string();

    let records = drive_fetch(Request::get(url));

    // The request emit joins the response on `task`; scheme proves the fetch ran.
    let req = record_named(&records, "net::request");
    assert_eq!(str_field(req, "scheme"), "file");

    let resp = record_named(&records, "net::response");
    assert_eq!(
        str_field(resp, "outcome"),
        "status",
        "a completed Ok fetch must emit the status (success) arm, not the error arm",
    );
    assert_eq!(
        u64_field(resp, "status"),
        200,
        "a native file:// read resolves status 200",
    );
    assert_eq!(
        u64_field(resp, "bytes"),
        body.len() as u64,
        "the emitted byte count must equal the response body length",
    );
    // `duration_ms` is present and typed (a timing field always rides the OK arm;
    // value is wall-clock so we assert presence + type, never a magnitude).
    match field(resp, "duration_ms") {
        OwnedFieldValue::U64(_) => {}
        other => panic!("net::response.duration_ms must be U64, got {other:?}"),
    }
    // The success arm carries NEITHER an `error` field NOR the error outcome.
    assert!(
        resp.fields.iter().all(|(k, _)| k != "error"),
        "the OK arm must not carry an `error` field",
    );
    assert_eq!(
        u64_field(resp, "task"),
        u64_field(req, "task"),
        "net::response must join net::request on the same task id",
    );
}

// ----- query-token structural redaction on the OK path -----------------------

/// A fake transport that returns a canned `Ok` for ANY request, with zero
/// sockets. It SEES the query-bearing URL but never emits — the redaction under
/// test lives in `fetch`'s structural emit, not the client.
struct CannedOkClient;

impl HttpClient for CannedOkClient {
    fn execute(&self, _request: &Request) -> Result<Response, NetError> {
        Ok(Response::new(200, Vec::new(), b"canned".to_vec()))
    }
}

#[test]
fn query_token_reaches_no_emitted_field() {
    const SECRET: &str = "SECRET_QUERY_TOKEN_5f3e";

    // Install the fake FIRST (first-install-wins) so the lazy `ureq` default can
    // never engage under the default feature set — the fetch stays hermetic.
    let _ = openapp_net::install_http_client(Arc::new(CannedOkClient));

    let url = format!("https://host/p?token={SECRET}");
    let records = drive_fetch(Request::get(url));

    // Non-vacuity: the fetch actually ran the OK path (request + response emitted).
    let req = record_named(&records, "net::request");
    assert_eq!(str_field(req, "host"), "host", "host_str() must be `host`");
    assert_eq!(
        str_field(req, "path"),
        "/p",
        "path must be the query-free segment (structural redaction)",
    );
    let resp = record_named(&records, "net::response");
    assert_eq!(
        str_field(resp, "outcome"),
        "status",
        "the fake client returns Ok → the success arm is exercised",
    );

    // The secret appears in NO field key OR value of ANY record.
    for r in &records {
        for (k, v) in &r.fields {
            assert!(
                !k.contains(SECRET),
                "the query secret leaked into a field KEY of `{}`",
                r.name,
            );
            let rendered = match v {
                OwnedFieldValue::Str(s) => s.clone(),
                OwnedFieldValue::Debug(s) => s.clone(),
                _ => continue,
            };
            assert!(
                !rendered.contains(SECRET),
                "the query secret leaked into `{}`.`{k}` = {rendered:?}",
                r.name,
            );
        }
    }
}
