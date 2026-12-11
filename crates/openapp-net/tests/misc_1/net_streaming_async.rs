//! End-to-end smoke of the ASYNC `fetch_streaming` entry (the streaming analog
//! of `fetch`): it offloads via `unblock_cancellable`, streams to a `Send`
//! sink on the worker, and resolves with a `StreamOutcome`.
//!
//! Driven by a minimal bounded poll loop under the installed [`noop_spawner`],
//! whose `spawn_blocking` runs the offloaded transfer INLINE (synchronously on
//! the calling thread) — `fetch_streaming` uses only `spawn_blocking`, never the
//! `noop_spawner`'s panicking `spawn_local`, so this is safe. The transfer
//! therefore completes during the `unblock_cancellable` eager dispatch and the
//! future is Ready on the first poll; the 10 s deadline is a safety net against a
//! hang, never the happy path.

#[allow(unused_imports)]
use crate::common;

use std::future::Future;
use std::ops::ControlFlow;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::time::{Duration, Instant};

use common::LoopbackServer;
use openapp_async::{install_spawner, noop_spawner};
use openapp_net::{fetch_streaming, Request};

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

/// Poll `fut` to completion on THIS thread, spinning with a bounded deadline so a
/// non-resolving future fails loudly rather than hanging the suite.
fn block_on<F: Future>(fut: F) -> F::Output {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    let mut fut = pin!(fut);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Poll::Ready(v) = fut.as_mut().poll(&mut cx) {
            return v;
        }
        assert!(
            Instant::now() < deadline,
            "fetch_streaming future did not resolve within 10s"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn async_fetch_streaming_resolves_with_outcome() {
    // `unblock_cancellable` requires a spawner; the noop one runs `spawn_blocking`
    // inline (fetch_streaming never touches the panicking `spawn_local`).
    install_spawner(noop_spawner());

    let body: Vec<u8> = (0..100 * 1024).map(|i| (i % 251) as u8).collect();
    let server = LoopbackServer::canned(200, &[("x-kind", "stream")], &body);

    // The sink is `Send + 'static` (it crosses to the worker); it hands each
    // chunk to shared state the main thread reads after the await.
    let got = Arc::new(Mutex::new(Vec::<u8>::new()));
    let got_sink = Arc::clone(&got);
    let outcome = block_on(fetch_streaming(
        Request::get(server.base_url()),
        move |chunk| {
            got_sink.lock().expect("sink lock").extend_from_slice(chunk);
            ControlFlow::Continue(())
        },
    ))
    .expect("async streamed transfer resolves Ok");

    assert_eq!(outcome.status(), 200);
    assert_eq!(outcome.header("x-kind"), Some("stream"));
    assert_eq!(outcome.bytes_streamed(), body.len() as u64);
    assert_eq!(
        *got.lock().expect("sink lock"),
        body,
        "the worker sink received the whole body"
    );
}
