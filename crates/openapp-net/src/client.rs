//! [`HttpClient`] — the pluggable transport seam — and its process-global,
//! first-install-wins slot.
//!
//! The client is invoked on `openapp-async` WORKER threads (the `spawn_blocking`
//! pool), so it is `Send + Sync`: this is the one place that bound is
//! load-bearing. It contrasts deliberately with the main-thread-only `Spawner`
//! seam — the `Spawner` never leaves the main thread and carries no `Send`
//! bound, while the client crosses to a worker and lives in a `Send + Sync`
//! global slot, exactly as the `MainThreadProxy` does.
//!
//! The slot mirrors the `MainThreadProxy` install discipline: a `OnceLock`
//! whose first `set` wins and whose later `set`s are quiet no-ops. Pick one
//! client at startup, before the first fetch.

use std::ops::ControlFlow;
use std::sync::{Arc, OnceLock};

use crate::error::NetError;
use crate::request::Request;
use crate::response::{Response, StreamOutcome};

/// The transport seam: a blocking [`execute`](HttpClient::execute), invoked on a
/// worker thread.
///
/// Every CONFIGURATION knob lives on [`Request`]'s additive builder fields — the
/// trait does not grow a method per option. The one exception is a runtime
/// SIGNAL, not a config value: cooperative cancel arrives out-of-band as a
/// [`CancelFlag`](openapp_async::CancelFlag), so it is a DEFAULTED capability
/// method ([`execute_cancellable`](HttpClient::execute_cancellable), default →
/// `execute`) rather than a `Request` field — additive and non-breaking, so an
/// existing client that defines only `execute` keeps working unchanged. Not
/// asked to handle `file://` (fetch serves that scheme natively before the
/// client is consulted).
///
/// User-implementable: required `execute`; every other item has a default.
pub trait HttpClient: Send + Sync + 'static {
    /// Perform the transfer described by `request`, blocking until it completes.
    ///
    /// Returns `Ok(Response)` for ANY completed exchange (4xx/5xx included);
    /// only a transport failure yields `Err`.
    fn execute(&self, request: &Request) -> Result<Response, NetError>;

    /// Cooperatively cancellable transfer: identical to [`execute`], but the
    /// client MAY poll `cancel.is_cancelled()` (e.g. between streamed chunks) and
    /// bail early with [`NetError::Cancelled`] when the awaiting future is dropped.
    /// The DEFAULT ignores `cancel` and
    /// delegates to [`execute`] — cancel is a runtime signal, not a [`Request`]
    /// config knob, so a defaulted capability method (not a new required method)
    /// is the non-breaking way to add it: every existing `impl HttpClient` that
    /// defines only `execute` inherits this unchanged.
    ///
    /// [`execute`]: HttpClient::execute
    fn execute_cancellable(
        &self,
        request: &Request,
        _cancel: &openapp_async::CancelFlag,
    ) -> Result<Response, NetError> {
        self.execute(request)
    }

    /// Perform the transfer, handing each body chunk to `sink` as it arrives and
    /// returning the response's status + headers + total streamed byte count.
    ///
    /// `sink` is invoked once per chunk, in arrival order; returning
    /// [`ControlFlow::Break`] asks the client to stop early (dropping the reader,
    /// which closes the connection mid-stream). When `cancel` is `Some`, the
    /// client MAY poll `cancel.is_cancelled()` between chunks and bail with
    /// [`NetError::Cancelled`]; `None` (the
    /// public [`fetch_streaming_blocking`](crate::fetch_streaming_blocking) entry)
    /// is a never-cancelled transfer.
    ///
    /// The DEFAULT provides the capability atop the buffered [`execute`] /
    /// [`execute_cancellable`]: it runs the (fully buffered) transfer, then
    /// replays the whole body through `sink` in a single call. So an existing
    /// client that only implements [`execute`] still WORKS through
    /// [`fetch_streaming`](crate::fetch_streaming) — it simply does not stream
    /// incrementally. The bundled `ureq` client overrides this to stream for
    /// real. This is the same additive, defaulted capability-method pattern as
    /// [`execute_cancellable`]: every existing
    /// `impl HttpClient` inherits it unchanged.
    ///
    /// [`execute`]: HttpClient::execute
    /// [`execute_cancellable`]: HttpClient::execute_cancellable
    fn execute_streaming(
        &self,
        request: &Request,
        cancel: Option<&openapp_async::CancelFlag>,
        sink: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<StreamOutcome, NetError> {
        // Route through the cancel-aware buffered transfer when a flag is present,
        // the plain one otherwise — so the fallback still honors a cooperative
        // cancel exactly as the buffered path does.
        let resp = match cancel {
            Some(c) => self.execute_cancellable(request, c)?,
            None => self.execute(request)?,
        };
        // Replay the buffered body in one shot; honor an early Break. `bytes` is
        // the full body length regardless of the sink's flow signal — the whole
        // body was already received (this is a non-streaming fallback), so the
        // byte count is not truncated by a late Break.
        let bytes = resp.body().len() as u64;
        if !resp.body().is_empty() {
            let _ = sink(resp.body());
        }
        Ok(StreamOutcome::new(
            resp.status(),
            resp.headers().to_vec(),
            bytes,
        ))
    }
}

/// The process-global transport slot. First install wins.
static CLIENT: OnceLock<Arc<dyn HttpClient>> = OnceLock::new();

/// Returned by [`install_http_client`] when a transport was ALREADY engaged —
/// either a prior `install_http_client`, or the lazy `ureq` default that an
/// earlier [`fetch`](crate::fetch) resolved into the first-install-wins slot.
/// The already-installed client stays in place; this install had no effect.
///
/// This is an observable `Err` AND a `log::warn!`, not a silent no-op: a caller
/// that installed too late (after the first fetch pinned the bundled transport)
/// learns that its security-relevant client was ignored.
///
/// A refusal by design (first install wins), so it is named `*Refused`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallRefused;

impl std::fmt::Display for InstallRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "an HTTP client is already installed (a prior install_http_client, or the \
             lazy ureq default engaged by an earlier fetch); the existing transport \
             stays in place",
        )
    }
}

impl std::error::Error for InstallRefused {}

/// Install the process-global [`HttpClient`], first-install-wins.
///
/// The first call sets the transport for the whole process and returns `Ok(())`.
/// A later call — or a call AFTER a lazy default engaged because an earlier
/// [`fetch`](crate::fetch) already resolved the bundled `ureq` client into the
/// slot — leaves the installed client in place and returns
/// [`Err(InstallRefused)`](InstallRefused), also emitting a `log::warn!`.
/// Install exactly one client at startup, BEFORE the first `fetch`, and check
/// the result if the choice of transport is security-relevant.
#[must_use = "a returned Err means the install was IGNORED — the already-installed transport (possibly the bundled ureq default) stays in place"]
pub fn install_http_client(client: Arc<dyn HttpClient>) -> Result<(), InstallRefused> {
    // First-install-wins: a second `set` returns `Err` carrying the rejected
    // client. Surface that as an observable Err + a warn (A5-19) rather than
    // silently dropping it — a late install of a security-relevant transport
    // must not be invisibly ignored.
    match CLIENT.set(client) {
        Ok(()) => Ok(()),
        Err(_rejected) => {
            log::warn!(
                "openapp-net: install_http_client called after a transport was already \
                 engaged (a prior install, or the lazy ureq default resolved by an \
                 earlier fetch); the existing client stays in place and THIS install \
                 was ignored"
            );
            Err(InstallRefused)
        }
    }
}

/// Resolve the transport for an `http`/`https` transfer.
///
/// Returns the installed client; with nothing installed, the behaviour splits on
/// the `ureq` feature. With the bundled reference client compiled in (the
/// default), it engages LAZILY: the client is minted once and cached in the
/// same first-install-wins slot, so `fetch` works out of the box and every later
/// call — including a subsequent [`install_http_client`] — is a quiet no-op.
/// With the feature off, an uninstalled process resolves `None`, which
/// `fetch_blocking` maps to [`NetError::NoClient`].
pub(crate) fn resolve_client() -> Option<Arc<dyn HttpClient>> {
    if let Some(client) = CLIENT.get() {
        return Some(client.clone());
    }
    #[cfg(feature = "ureq")]
    {
        // Nothing installed: engage the bundled reference client and cache it in
        // the slot (first-install-wins), so later fetches reuse the same `Arc`.
        let _ = CLIENT.set(crate::ureq_client::ureq_client());
        CLIENT.get().cloned()
    }
    #[cfg(not(feature = "ureq"))]
    {
        None
    }
}
