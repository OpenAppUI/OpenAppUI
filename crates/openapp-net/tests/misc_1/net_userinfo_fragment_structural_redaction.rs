//! Phase 7.4 · covA — trace-ring userinfo + fragment STRUCTURAL redaction
//! (ARCHITECTURE.md §15.3).
//!
//! W8 (`trace_redaction.rs`) pins that the URL QUERY never reaches the ring.
//! This pins the two sibling URL components that a future refactor could leak:
//!
//!   * USERINFO — `emit_request` reads `url::Url::host_str()`, which returns the
//!     bare host with the `user:pass@` credentials STRIPPED. Were it ever swapped
//!     for `url::Url::authority()` (which INCLUDES `user:pass@`), the password
//!     would land in the `host` field. This witness fails that swap.
//!   * FRAGMENT — `path` is built from `url::Url::path()`, which excludes the
//!     `#frag`. The fragment can never reach the ring.
//!
//! Driving `https://user:pass@host/p#frag` with the `ureq` feature OFF resolves
//! `NoClient` (zero sockets — the fully hermetic path), and asserts the `host`
//! field is EXACTLY `host` and that NO field of ANY record contains `pass`,
//! `frag`, or `user`. Gated `cfg(not(feature = "ureq"))`; run under
//! `--no-default-features`.
//!
//! Threading mirrors W8: the trace slot is MAIN-thread-pinned, so install +
//! drive run on ONE singleton install thread, serialized by `shared_lock`;
//! `noop_spawner` makes the offload synchronous (a single poll drives `fetch`).
use std::future::Future;
use std::sync::Mutex;
use std::sync::OnceLock;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

use openapp_async::{install_spawner, noop_spawner};
use openapp_net::{fetch, Request};
use openapp_trace::{OwnedFieldValue, TestSubscriber, TraceRecord};

// ----- singleton install thread + serialization ------------------------------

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

fn str_field(record: &TraceRecord, key: &str) -> String {
    let v = record
        .fields
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v)
        .unwrap_or_else(|| panic!("`{}` has no `{key}` field", record.name));
    match v {
        OwnedFieldValue::Str(s) => s.clone(),
        other => panic!("`{}`.`{key}` expected Str, got {other:?}", record.name),
    }
}

// ----- the witness -----------------------------------------------------------

#[test]
fn userinfo_and_fragment_never_reach_the_ring() {
    // Credentials in the userinfo, a fragment on the path. Feature off → NoClient,
    // zero sockets. `user`/`pass`/`frag` must appear in NO emitted field.
    let records = drive_fetch(Request::get("https://user:pass@host/p#frag"));

    let req = record_named(&records, "net::request");
    assert_eq!(
        str_field(req, "host"),
        "host",
        "host_str() strips the `user:pass@` userinfo — a swap to authority() would leak it",
    );
    assert_eq!(
        str_field(req, "path"),
        "/p",
        "path() excludes the `#frag` fragment",
    );
    assert_eq!(str_field(req, "scheme"), "https");

    // Non-vacuity: the fetch ran the error path to completion (NoClient), joined
    // on `task` — so the redaction below is over a REAL populated ring.
    let resp = record_named(&records, "net::response");
    assert_eq!(str_field(resp, "outcome"), "error");
    assert_eq!(
        str_field(resp, "error"),
        "NoClient",
        "feature off + nothing installed → the NoClient variant token (via variant_name)",
    );

    // No userinfo / fragment token in ANY field key or value of ANY record.
    for needle in ["pass", "frag", "user"] {
        for r in &records {
            for (k, v) in &r.fields {
                assert!(
                    !k.contains(needle),
                    "`{needle}` leaked into a field KEY of `{}`",
                    r.name,
                );
                let rendered = match v {
                    OwnedFieldValue::Str(s) => s.clone(),
                    OwnedFieldValue::Debug(s) => s.clone(),
                    _ => continue,
                };
                assert!(
                    !rendered.contains(needle),
                    "`{needle}` leaked into `{}`.`{k}` = {rendered:?}",
                    r.name,
                );
            }
        }
    }
}
