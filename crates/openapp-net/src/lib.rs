//! First-class HTTP for OpenApp.
//!
//! An app-facing request layer built around the framework's threading model
//! (blocking work on a worker, results on the main thread). The one
//! async entry point is [`fetch`]:
//!
//! ```no_run
//! # async fn demo() -> Result<(), openapp_net::NetError> {
//! use openapp_net::{fetch, Request};
//! let response = fetch(Request::get("https://example.invalid/data")).await?;
//! if response.is_success() {
//!     let _bytes = response.body();
//! }
//! # Ok(()) }
//! ```
//!
//! `fetch` runs the transfer as a BLOCKING exchange on a `spawn_blocking`
//! worker (via [`openapp_async::unblock`]) and resumes on the MAIN thread, so a
//! `Signal` write after the await needs no channel-poll boilerplate. A blocking
//! socket owns its own OS-level timeouts, so the transport needs no reactor or
//! timer wheel and behaves identically under any `openapp-async` spawner.
//!
//! # Threading + `Send`
//!
//! The pieces split along the worker / main-thread line. [`Request`] / [`Response`] / [`NetError`]
//! are owned data that cross to the worker with the transfer. [`HttpClient`] is
//! `Send + Sync` because it runs ON the worker (the one place that bound is
//! load-bearing). `fetch`'s returned future is `!Send`: it resumes on the main
//! thread, where the caller's non-`Send` reactive state lives.
//!
//! # Transports
//!
//! `http`/`https` route through the installed [`HttpClient`]
//! ([`install_http_client`], first-install-wins). `file://` is served natively
//! (`std::fs::read` on the worker, no client). With the `ureq` feature (in the
//! umbrella's default set as `net-ureq`) the bundled `ureq` reference client
//! engages lazily the first time an `http`/`https` transfer finds nothing
//! installed; without the feature such a transfer resolves
//! [`NetError::NoClient`].
//!
//! # No foreign types, no `Signal` edge
//!
//! No `ureq`, `http`, or `url` type appears in any public signature (`url` is an
//! internal parsing detail). The crate has NO `openapp-signals` dependency — the
//! reactive shape composes ABOVE it in widget/app code.

#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]

mod client;
mod error;
mod file_scheme;
// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output.
mod memo_eq_impls;
mod request;
mod response;
mod retry;
mod ssrf;
// Canned `HttpClient` doubles (`MockClient` / `DenyNetworkClient`) for tests.
// NOT stable public API — gated behind `test`/`__test-support` exactly like the
// pure retry helpers below, so a downstream consumer opts in via a
// `[dev-dependencies]` `__test-support` edge and it is a no-op otherwise.
#[cfg(any(test, feature = "__test-support"))]
pub mod test_support;
#[cfg(feature = "ureq")]
mod ureq_client;

pub use client::{install_http_client, HttpClient, InstallRefused};
pub use error::NetError;
pub use request::{Method, Request};
pub use response::{Response, StreamOutcome};
pub use retry::RetryPolicy;
// `backoff_delay` / `effective_backoff` / `parse_retry_after` are NOT stable
// public API — the retry loop consults them internally. They are re-exported as
// `pub` ONLY under `test`/`__test-support` so the shape witness can drive the pure
// backoff + `Retry-After` parsing hermetically (see the `__test-support` feature).
#[cfg(any(test, feature = "__test-support"))]
pub use retry::{backoff_delay, effective_backoff, parse_retry_after};
pub use ssrf::is_blocked_ip;
// Apps engage the resolver through `Request::block_private_hosts()` and never
// name it; it is nameable ONLY for this crate's own witness
// (`tests/misc_1/sec4_filtering_resolver_rejects.rs`) under `__test-support`,
// the same gate as the retry helpers above.
#[cfg(all(feature = "ureq", any(test, feature = "__test-support")))]
pub use ssrf::FilteringResolver;
#[cfg(feature = "ureq")]
pub use ureq_client::ureq_client;

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime};

/// Monotonic per-fetch id. Joins each `net::request` to its `net::response`
/// (the same shape as the async `task` spawn id). Uniqueness — not
/// synchronization — is the contract, so `Relaxed` is sufficient.
static NEXT_TASK: AtomicU64 = AtomicU64::new(0);

/// Monotonic seed source for the transient-retry backoff jitter (SEC-6 GAP A).
/// Each transfer draws a fresh seed so concurrent fetches don't share a jitter
/// schedule. Uniqueness — not synchronization — is the contract, so `Relaxed` is
/// sufficient. NOT `rand`: [`backoff_delay`] is a deterministic pure function of
/// `(attempt, policy, seed)`; this only varies the seed across transfers.
static RETRY_SEED: AtomicU64 = AtomicU64::new(0);

/// Perform an HTTP transfer, resuming on the main thread.
///
/// The returned future is `!Send`. `fetch` is called on the main thread; it
/// emits `net::request` BEFORE offloading the blocking transfer EAGERLY
/// to a `spawn_blocking` worker via [`openapp_async::unblock`], then resumes on
/// the main thread at a drain and emits `net::response`. Both emits exclude the
/// URL's query string by construction.
///
/// Scheme routing: `http`/`https` → the installed [`HttpClient`] (the
/// bundled client when none is installed and the `ureq` feature is on,
/// [`NetError::NoClient`] otherwise); `file` → a native `std::fs::read` (status
/// 200, body = bytes); anything else → [`NetError::UnsupportedScheme`]. Any
/// completed HTTP exchange resolves `Ok` — 4xx/5xx included.
///
/// The offload is cooperatively cancellable:
/// dropping the future fires the [`openapp_async::unblock_cancellable`]
/// `CancelFlag`, and the `http`/`https` client bails between streamed chunks
/// (dropping the connection mid-stream) — so a disposed `Resource` no longer
/// leaks its `spawn_blocking` worker for the full timeout. `file://` is served
/// natively and is not cancellable (its unboundedness is bounded elsewhere).
/// Under `noop_spawner`, `fetch` degrades synchronous, like `unblock`.
pub async fn fetch(request: Request) -> Result<Response, NetError> {
    // §15.3 guardrail, compiler-enforced: `fetch` resumes on the MAIN thread,
    // where the caller's non-`Send` reactive state (`Signal`s) lives. A non-`Send`
    // marker held ACROSS the await pins this future to one thread — no executor
    // can `Send`-move it to a worker between poll and resume. This makes the
    // "`fetch`'s returned future is `!Send`" contract (rustdoc above + CRATES.md
    // Crate 23) a fact the type system checks, not prose. `PhantomData<Rc<()>>`
    // is a zero-size, `!Send` marker (`Rc<()>` is `!Send`), so it costs nothing.
    let not_send = std::marker::PhantomData::<std::rc::Rc<()>>;

    // MAIN THREAD: assign the join id and emit `net::request` before the offload.
    let task = NEXT_TASK.fetch_add(1, Ordering::Relaxed);
    emit_request(&request, task);
    let start = Instant::now();

    // EAGER offload of the blocking transport (dispatched at THIS call, not at
    // first poll). The `!Send` future resumes on the main thread at a drain.
    // Routed through `unblock_cancellable`: the worker receives a `CancelFlag`
    // that the returned future fires ON DROP, so a disposed fetch tears the
    // transfer down mid-stream (SEC-5, §13.5 dec 7) instead of leaking the worker.
    let result = openapp_async::unblock_cancellable(move |cancel| {
        fetch_blocking_cancellable(&request, &cancel)
    })
    .await;

    // MAIN THREAD again: emit `net::response`, joined to the request by `task`.
    let duration_ms = start.elapsed().as_millis() as u64;
    emit_response(task, &result, duration_ms);

    // Keep the `!Send` marker live ACROSS the await above so it is captured in
    // the future's saved state (the auto-trait analysis then infers `!Send`).
    let _ = &not_send;
    result
}

/// Stream an HTTP transfer, handing each body chunk to `sink` as it arrives and
/// resolving on the MAIN thread with the response's status + headers + total
/// streamed byte count.
///
/// The streaming analog of [`fetch`]: it emits `net::request` on the main thread,
/// EAGERLY offloads a BLOCKING streamed transfer to a `spawn_blocking` worker via
/// [`openapp_async::unblock_cancellable`], then resumes on the main thread to emit
/// `net::response` (its `bytes` field is the total streamed). The returned future
/// is `!Send`.
///
/// `sink` runs on the WORKER thread — once per body chunk, in arrival order — so
/// it must be `Send + 'static` and must NOT touch a `Signal` (main-thread-only).
/// To drive reactive state from a stream, marshal each chunk to the main thread
/// (a channel / `MainThreadProxy`), exactly as the URL image loader and
/// spell-check worker do. Returning [`ControlFlow::Break`] stops the stream
/// early: the reader is dropped, closing the connection mid-stream.
///
/// Scheme routing matches [`fetch`]: `http`/`https` → the installed
/// [`HttpClient`]'s [`execute_streaming`](HttpClient::execute_streaming)
/// (the bundled client when none is installed and the `ureq` feature is on,
/// [`NetError::NoClient`] otherwise); `file` → a native chunked read; anything
/// else → [`NetError::UnsupportedScheme`]. Any completed HTTP exchange resolves
/// `Ok(StreamOutcome)` — 4xx/5xx included. Dropping the future fires the
/// cooperative `CancelFlag`, tearing the transfer down between chunks.
///
/// # How streaming differs from [`fetch`] (the honest contract)
///
/// - **Timeouts.** A stream has no DEFAULT whole-transfer deadline (the
///   buffered path's 30 s would guillotine a long-lived stream mid-body); a
///   [`Request::timeout`] the caller sets applies here exactly as on [`fetch`].
///   The per-phase [`Request::timeout_connect`] /
///   [`timeout_recv_response`](Request::timeout_recv_response) /
///   [`timeout_recv_body`](Request::timeout_recv_body) knobs bound their phase
///   on both paths, within that deadline when one is set. The bundled client
///   has NO idle timeout, so with neither `timeout` nor `timeout_recv_body` set
///   a trickling peer parks the worker — set one for an untrusted peer.
/// - **No auto-retry.** The transient-[`RetryPolicy`] is NOT run: a body already
///   handed to `sink` cannot be replayed, so a streaming transfer is a single
///   attempt.
/// - **Partial delivery on error.** A failure PART-WAY through the body still
///   resolves `Err`; the bytes `sink` already saw are not rewound.
///
/// The cap ([`Request::max_response_bytes`]) and the opt-in SSRF filter
/// ([`Request::block_private_hosts`]) apply unchanged, and a request carrying any
/// header other than `Content-Type`, `Accept` and `Accept-Language` still
/// refuses every redirect (the credential-leak guard).
pub async fn fetch_streaming(
    request: Request,
    sink: impl FnMut(&[u8]) -> ControlFlow<()> + Send + 'static,
) -> Result<StreamOutcome, NetError> {
    // Same `!Send` discipline as `fetch`: the RETURNED future resumes on the main
    // thread (where the caller's post-stream `Signal` writes live), even though
    // the sink itself runs on the worker.
    let not_send = std::marker::PhantomData::<std::rc::Rc<()>>;

    let task = NEXT_TASK.fetch_add(1, Ordering::Relaxed);
    emit_request(&request, task);
    let start = Instant::now();

    // The sink crosses to the worker inside the `move` offload closure (it is
    // `Send + 'static`). Passing `&mut sink` — not `sink` — means the closure
    // never moves it out, so it is valid whether the offload treats it as FnOnce
    // or FnMut.
    let mut sink = sink;
    let result = openapp_async::unblock_cancellable(move |cancel| {
        fetch_streaming_dispatch(&request, Some(&cancel), &mut sink)
    })
    .await;

    let duration_ms = start.elapsed().as_millis() as u64;
    emit_stream_response(task, &result, duration_ms);

    let _ = &not_send;
    result
}

/// The synchronous transport body [`fetch`] offloads.
///
/// For callers ALREADY on a worker (inside their own `spawn_blocking`) or in
/// headless / test harnesses. NEVER call this on the main thread in a live app:
/// it blocks for the whole transfer, stalling the UI — the async [`fetch`] is
/// the main-thread form. Emits NO trace events (it may run off-main; the emits
/// ride the async wrapper).
pub fn fetch_blocking(request: &Request) -> Result<Response, NetError> {
    let parsed = url::Url::parse(request.url()).map_err(|e| NetError::InvalidUrl {
        url: request.url().to_string(),
        message: e.to_string(),
    })?;
    match parsed.scheme() {
        "file" => file_scheme::read(&parsed, request.max_response_bytes_value()),
        "http" | "https" => {
            let client = client::resolve_client().ok_or(NetError::NoClient)?;
            run_with_retry(request, None, || client.execute(request))
        }
        other => Err(NetError::UnsupportedScheme {
            scheme: other.to_string(),
        }),
    }
}

/// The cooperatively-cancellable sibling of [`fetch_blocking`] that [`fetch`]
/// offloads.
///
/// Identical dispatch to [`fetch_blocking`], but the `http`/`https` client is
/// asked to honor `cancel`: it MAY poll `cancel.is_cancelled()` between streamed
/// chunks and bail with [`NetError::Cancelled`] once the flag fires (which
/// [`openapp_async::unblock_cancellable`] does on the future's `Drop`), tearing
/// the connection down mid-stream. `file://` is served natively and ignores
/// `cancel` (out of SEC-5's scope). [`fetch_blocking`] stays the never-cancelled
/// synchronous convenience.
pub(crate) fn fetch_blocking_cancellable(
    request: &Request,
    cancel: &openapp_async::CancelFlag,
) -> Result<Response, NetError> {
    let parsed = url::Url::parse(request.url()).map_err(|e| NetError::InvalidUrl {
        url: request.url().to_string(),
        message: e.to_string(),
    })?;
    match parsed.scheme() {
        "file" => file_scheme::read(&parsed, request.max_response_bytes_value()),
        "http" | "https" => {
            let client = client::resolve_client().ok_or(NetError::NoClient)?;
            run_with_retry(request, Some(cancel), || {
                client.execute_cancellable(request, cancel)
            })
        }
        other => Err(NetError::UnsupportedScheme {
            scheme: other.to_string(),
        }),
    }
}

/// The synchronous, never-cancelled streamed transfer — the streaming analog of
/// [`fetch_blocking`]. For callers ALREADY on a worker, or headless / test
/// harnesses. NEVER call it on the main thread in a live app: it blocks for the
/// whole transfer, stalling the UI (the async [`fetch_streaming`] is the
/// main-thread form, and the ONLY one that is cooperatively cancellable — its
/// future's `Drop` fires the flag). Emits NO trace events (the emits ride the
/// async wrapper).
///
/// Routes `http`/`https` to the installed client's
/// [`execute_streaming`](HttpClient::execute_streaming) and `file` to a native
/// chunked read; both honor a `sink` [`ControlFlow::Break`]. Unlike
/// [`fetch_blocking`], streaming does NOT run the transient-[`RetryPolicy`] — a
/// body handed to `sink` cannot be replayed.
pub fn fetch_streaming_blocking(
    request: &Request,
    sink: impl FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<StreamOutcome, NetError> {
    let mut sink = sink;
    fetch_streaming_dispatch(request, None, &mut sink)
}

/// Shared streaming dispatch for [`fetch_streaming`] (with a drop-fired
/// `CancelFlag` → `Some`) and [`fetch_streaming_blocking`] (never-cancelled →
/// `None`). Routes `http`/`https` to the installed client's
/// [`execute_streaming`](HttpClient::execute_streaming) and `file` to a native
/// chunked read; both honor a present `cancel` between chunks and a `sink`
/// [`ControlFlow::Break`]. Streaming does NOT run the transient-[`RetryPolicy`] —
/// a body handed to `sink` cannot be replayed.
fn fetch_streaming_dispatch(
    request: &Request,
    cancel: Option<&openapp_async::CancelFlag>,
    sink: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<StreamOutcome, NetError> {
    let parsed = url::Url::parse(request.url()).map_err(|e| NetError::InvalidUrl {
        url: request.url().to_string(),
        message: e.to_string(),
    })?;
    match parsed.scheme() {
        "file" => {
            file_scheme::read_streaming(&parsed, request.max_response_bytes_value(), cancel, sink)
        }
        "http" | "https" => {
            let client = client::resolve_client().ok_or(NetError::NoClient)?;
            client.execute_streaming(request, cancel, sink)
        }
        other => Err(NetError::UnsupportedScheme {
            scheme: other.to_string(),
        }),
    }
}

/// Drive `execute` under `request`'s bounded transient-[`RetryPolicy`](crate::RetryPolicy)
/// (SEC-6 GAP A), retrying above the [`HttpClient`] seam.
///
/// Calls `execute` (one transport attempt) up to `1 + policy.max_extra_attempts()`
/// times, retrying ONLY a transient outcome (`Connect`/`Timeout`/5xx) on an
/// idempotent method (GET/HEAD). Between tries it sleeps the seeded
/// `effective_backoff` — a present, parseable `Retry-After` (delta-seconds OR an
/// RFC 9110 HTTP-date) REPLACES the computed value — on the WORKER (this runs
/// off-main inside the offload).
///
/// Wall-time bounding is PER-ATTEMPT, not a single total budget:
/// [`Request::timeout`](crate::Request::timeout) is applied as ureq's
/// `timeout_global`, so EACH transport attempt gets a FRESH whole-transfer
/// deadline — plus, on that same attempt, whichever per-phase knobs
/// ([`timeout_connect`](crate::Request::timeout_connect) /
/// [`timeout_recv_response`](crate::Request::timeout_recv_response) /
/// [`timeout_recv_body`](crate::Request::timeout_recv_body)) the request carries,
/// each bounding its phase within that fresh deadline. Only the backoff SLEEPS
/// are gated — against a single deadline
/// computed once at loop entry (`now + timeout`): if the next backoff would cross
/// it, the last outcome is returned instead of sleeping. The total elapsed time
/// can therefore exceed `timeout` (up to roughly `1 + max_extra_attempts` transfer
/// deadlines plus the deadline-gated backoffs); the guarantee is that no BACKOFF
/// extends the wait past that one deadline, not that the whole sequence fits
/// within it.
///
/// A present `cancel` (SEC-5) aborts pending retries: a dropped
/// [`fetch`](crate::fetch) fires the flag, so the loop bails with
/// [`NetError::Cancelled`] before re-executing rather than lingering through the
/// backoff. A non-idempotent method, a non-transient outcome, or a
/// [`RetryPolicy::none`](crate::RetryPolicy::none) budget all resolve in exactly
/// one `execute` — byte-identical to the pre-SEC-6 single-execute path.
fn run_with_retry(
    request: &Request,
    cancel: Option<&openapp_async::CancelFlag>,
    mut execute: impl FnMut() -> Result<Response, NetError>,
) -> Result<Response, NetError> {
    let policy = request.retry_policy();
    let method = request.method();
    request.validate_timeouts()?;
    let deadline = Instant::now()
        .checked_add(request.buffered_timeout())
        .ok_or_else(|| NetError::InvalidRequest {
            message: "timeout exceeds the platform clock range".into(),
        })?;
    let seed = RETRY_SEED.fetch_add(1, Ordering::Relaxed);
    let mut attempt: u32 = 0;
    loop {
        // A cancel fired between attempts aborts the retry (SEC-5, §13.5 dec 7).
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(NetError::Cancelled);
        }
        let outcome = execute();
        if attempt >= policy.max_extra_attempts() || !policy.should_retry(method, &outcome) {
            return outcome;
        }
        // A present, parseable `Retry-After` (delta-seconds OR an HTTP-date)
        // REPLACES the backoff.
        let retry_after = match &outcome {
            Ok(resp) => retry::parse_retry_after(resp.header("Retry-After"), SystemTime::now()),
            Err(_) => None,
        };
        let delay = retry::effective_backoff(attempt, policy, seed, retry_after);
        if delay >= deadline.saturating_duration_since(Instant::now()) {
            // Deadline-gate the SLEEP only: this backoff would cross the
            // loop-entry deadline, so return the last outcome instead of
            // sleeping. (Each `execute` above has its own `timeout_global`, so
            // this is not a total wall-time bound — see the fn doc.)
            return outcome;
        }
        // Don't linger through the backoff if a cancel arrived meanwhile.
        if cancel.is_some_and(|c| c.is_cancelled()) {
            return Err(NetError::Cancelled);
        }
        let waiting = std::time::Instant::now();
        while let Some(remaining) = delay.checked_sub(waiting.elapsed()) {
            if remaining.is_zero() {
                break;
            }
            if cancel.is_some_and(|flag| flag.is_cancelled()) {
                return Err(NetError::Cancelled);
            }
            // Bounded cooperative wait: dropping fetch releases a backoff worker
            // within one polling interval, even for long Retry-After delays.
            std::thread::sleep(remaining.min(std::time::Duration::from_millis(10)));
        }
        attempt += 1;
    }
}

/// Emit `net::request` on the main thread, before the offload.
///
/// The query string is excluded STRUCTURALLY, not by a filter: the `path` field
/// is built from `url::Url::path()`, which returns only the path segment. The
/// query lives in `url::Url::query()`, which is never read into a field, so a
/// `?token=…` can never reach the trace ring. An unparseable URL still emits
/// (empty scheme/host/path) so its `net::response` error still joins on `task`.
fn emit_request(request: &Request, task: u64) {
    let (scheme, host, path) = match url::Url::parse(request.url()) {
        Ok(u) => (
            u.scheme().to_string(),
            u.host_str().unwrap_or("").to_string(),
            u.path().to_string(),
        ),
        Err(_) => (String::new(), String::new(), String::new()),
    };
    openapp_trace::event!(
        "net::request",
        "method" => request.method().as_str(),
        "scheme" => scheme.as_str(),
        "host" => host.as_str(),
        "path" => path.as_str(),
        "task" => task,
    );
}

/// Emit `net::response` on the main thread, after the await resumes. The error
/// arm reports the [`NetError`] variant NAME only — never the payload.
fn emit_response(task: u64, result: &Result<Response, NetError>, duration_ms: u64) {
    match result {
        Ok(resp) => openapp_trace::event!(
            "net::response",
            "task" => task,
            "outcome" => "status",
            "status" => resp.status() as u64,
            "bytes" => resp.body().len() as u64,
            "duration_ms" => duration_ms,
        ),
        Err(err) => openapp_trace::event!(
            "net::response",
            "task" => task,
            "outcome" => "error",
            "error" => err.variant_name(),
            "duration_ms" => duration_ms,
        ),
    }
}

/// Emit `net::response` for a STREAMED transfer, after the await resumes. Mirrors
/// [`emit_response`]: the `bytes` field is the total STREAMED byte count (what
/// reached the sink), and the error arm reports the [`NetError`] variant NAME
/// only — never the payload.
fn emit_stream_response(task: u64, result: &Result<StreamOutcome, NetError>, duration_ms: u64) {
    match result {
        Ok(outcome) => openapp_trace::event!(
            "net::response",
            "task" => task,
            "outcome" => "status",
            "status" => outcome.status() as u64,
            "bytes" => outcome.bytes_streamed(),
            "duration_ms" => duration_ms,
        ),
        Err(err) => openapp_trace::event!(
            "net::response",
            "task" => task,
            "outcome" => "error",
            "error" => err.variant_name(),
            "duration_ms" => duration_ms,
        ),
    }
}

#[cfg(test)]
mod audit_regressions {
    use super::*;
    use std::time::Duration;

    #[test]
    fn cancellation_interrupts_a_long_retry_after_without_another_transfer() {
        use std::sync::mpsc;
        openapp_async::install_spawner(openapp_async::noop_spawner());
        let cancel = openapp_async::spawn_blocking_cancellable(|_| {});
        let worker_cancel = cancel.clone();
        let (entered_tx, entered_rx) = mpsc::channel();
        let (done_tx, done_rx) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            let request = Request::get("https://example.invalid");
            let result = run_with_retry(&request, Some(&worker_cancel), || {
                entered_tx.send(()).unwrap();
                Ok(Response::new(
                    503,
                    vec![("Retry-After".into(), "10".into())],
                    vec![],
                ))
            });
            done_tx.send(result).unwrap();
        });
        entered_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        cancel.cancel();
        assert!(matches!(
            done_rx.recv_timeout(Duration::from_secs(1)).unwrap(),
            Err(NetError::Cancelled)
        ));
        worker.join().unwrap();
        assert!(
            entered_rx.try_recv().is_err(),
            "cancellation must prevent another transfer"
        );
    }

    #[test]
    fn oversized_retry_after_returns_the_last_response_without_retrying() {
        let request = Request::get("https://example.com");
        let mut calls = 0;
        let response = run_with_retry(&request, None, || {
            calls += 1;
            Ok(Response::new(
                503,
                vec![("Retry-After".into(), u64::MAX.to_string())],
                vec![],
            ))
        })
        .unwrap();
        assert_eq!(response.status(), 503);
        assert_eq!(calls, 1);
    }

    #[test]
    fn oversized_timeout_is_an_invalid_request_before_dispatch() {
        let request = Request::get("https://example.com").timeout(Duration::MAX);
        let result = run_with_retry(&request, None, || panic!("must reject before executing"));
        assert!(matches!(result, Err(NetError::InvalidRequest { .. })));
    }

    #[cfg(feature = "ureq")]
    #[test]
    fn direct_transport_rejects_oversized_buffered_and_streaming_timeouts() {
        let client = ureq_client();
        // An invalid URL ensures even a broken validation path cannot send I/O.
        let request = Request::get("invalid URL");
        let phases = [
            request.clone().timeout_connect(Duration::MAX),
            request.clone().timeout_recv_response(Duration::MAX),
            request.clone().timeout_recv_body(Duration::MAX),
        ];
        for request in phases
            .iter()
            .chain(std::iter::once(&request.clone().timeout(Duration::MAX)))
        {
            assert!(matches!(
                client.execute(request),
                Err(NetError::InvalidRequest { .. })
            ));
        }
        for request in phases
            .iter()
            .chain(std::iter::once(&request.clone().timeout(Duration::MAX)))
        {
            assert!(matches!(
                client.execute_streaming(request, None, &mut |_| panic!("no response expected")),
                Err(NetError::InvalidRequest { .. })
            ));
        }
    }
}
