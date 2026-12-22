//! The bundled blocking reference [`HttpClient`] — `ureq` over rustls/ring.
//!
//! `execute` runs on an `openapp-async` worker thread (the `spawn_blocking`
//! pool), so it is a pure function of `&Request`: it builds a per-call `Config`
//! and `Agent`, holds no shared mutable state, and never keeps a `!Send` handle
//! across the worker boundary. That statelessness is why the type is trivially
//! `Send + Sync` (the seam's one load-bearing bound). It does not pool
//! connections: each call builds its own agent.
//!
//! Four config choices realise the spec on ureq 3.3.0's knobs, each pinned by a
//! loopback witness:
//!
//! - `http_status_as_error(false)` — a 4xx/5xx is a COMPLETED exchange, so it
//!   comes back `Ok(Response)` with the real status. ureq defaults this to `true`.
//! - `max_redirects(n)` + `max_redirects_will_error(false)` — a redirect we
//!   choose not to follow (cap reached) is a completed exchange, returned as the
//!   last 3xx `Ok`, not `Err(TooManyRedirects)`. So is a 307 / 308 answer to a
//!   POST, PUT, PATCH or DELETE, which ureq never follows (see
//!   [`UreqClient::send`]).
//! - `timeout_global(..)` — the whole-transfer deadline (see
//!   `Request::timeout`); a stalling peer aborts near the deadline. A
//!   deadline the caller set applies on both paths; unset, the buffered path
//!   applies the 30 s default and a stream none. When the request carries a
//!   per-phase knob (`timeout_connect` / `timeout_recv_response` /
//!   `timeout_recv_body`) that phase is ADDITIONALLY bounded, composing with
//!   (never extending) the whole-transfer deadline.
//!
//! The 64 MiB (default) response cap is enforced by OUR own chunked read loop,
//! never `ureq`'s buffer-then-return convenience readers: the connection is torn
//! down the instant the running total crosses the cap.
//!
//! No `ureq` or `http` type appears in a public signature — `ureq_client.rs` is
//! a private module and `execute` speaks only the crate's owned types.
#![cfg(feature = "ureq")]

use std::io::{ErrorKind, Read};
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ureq::http;

use crate::client::HttpClient;
use crate::error::NetError;
use crate::request::{Method, Request};
use crate::response::{Response, StreamOutcome};

/// Streaming connect-timeout default when [`Request::timeout_connect`] is unset.
/// A stream has no whole-transfer deadline unless the caller set one, so
/// connect must be bounded on its own; 10 s matches the established streaming
/// example.
const DEFAULT_STREAM_CONNECT: Duration = Duration::from_secs(10);
/// Streaming response-header default when [`Request::timeout_recv_response`] is
/// unset — the status line + headers must arrive within 30 s.
const DEFAULT_STREAM_RECV_RESPONSE: Duration = Duration::from_secs(30);

/// The bundled reference transport. Stateless — a per-call `Config`/`Agent`.
pub(crate) struct UreqClient;

/// The bundled blocking reference client (`ureq`, rustls/ring TLS).
///
/// Used LAZILY by `fetch` when nothing else is installed (the first-install-wins
/// slot caches it), or install it explicitly with
/// [`install_http_client`](crate::install_http_client).
pub fn ureq_client() -> Arc<dyn HttpClient> {
    Arc::new(UreqClient)
}

/// Map the crate's [`Method`] to `ureq`'s `http::Method`. Total — a future verb
/// is a compile error here, not a silent fallthrough.
fn http_method(method: Method) -> http::Method {
    match method {
        Method::Get => http::Method::GET,
        Method::Post => http::Method::POST,
        Method::Put => http::Method::PUT,
        Method::Delete => http::Method::DELETE,
        Method::Head => http::Method::HEAD,
        Method::Patch => http::Method::PATCH,
    }
}

/// Connection-ESTABLISHMENT I/O failures classify as `Connect`; anything else
/// stays `Io`. ureq delivers a refused/unreachable connect as
/// `Error::Io(<kind>)`, so this is what distinguishes a connect failure from a
/// mid-transfer socket error.
fn is_connect_kind(kind: ErrorKind) -> bool {
    matches!(
        kind,
        ErrorKind::ConnectionRefused
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::AddrNotAvailable
    )
}

/// True iff the request URL's scheme is `https` — the discriminator for SEC-3's
/// downgrade guard. Robust to case/malformed input via `url::Url` (`Url::scheme`
/// is normalised to lowercase). An unparseable URL is treated as non-https →
/// permissive, matching the `http`-origin path; dispatch already validated the
/// URL upstream (`fetch_blocking` in `lib.rs`), so this parse is a total,
/// side-effect-free scheme read.
fn is_https(url: &str) -> bool {
    url::Url::parse(url)
        .map(|u| u.scheme() == "https")
        .unwrap_or(false)
}

/// `url` as it goes on the wire. Dispatch accepts whatever `url::Url` parses,
/// which includes an address with a space, quotes or non-ASCII characters;
/// `http::Uri` refuses most of those and would send the rest unescaped.
/// Serializing the parsed URL percent-encodes them and gives an international
/// host its ASCII name. An unparseable URL is passed on for ureq to refuse.
fn wire_url(url: &str) -> String {
    url::Url::parse(url).map_or_else(|_| url.to_string(), String::from)
}

/// Whether ureq repeats a request of this method when it follows a redirect.
/// For the others it fails the whole call on a 307 / 308, and turns the request
/// into a GET on a 301 / 302 / 303.
fn ureq_repeats(method: Method) -> bool {
    matches!(method, Method::Get | Method::Head)
}

/// The redirect-follow limit the transport will actually honor for `request` —
/// the SEC-8 credential-header redirect guard.
///
/// ureq follows redirects up to the configured cap and REPLAYS every caller-
/// supplied header verbatim on each hop, including a host-changing hop. Its own
/// redirect scrubber removes only `Authorization` / `Cookie` / `Content-Length`
/// (`ureq-proto` `client/redirect.rs`), so a CUSTOM credential header —
/// `x-api-key`, `x-auth-token`, a bearer in a non-standard header — is forwarded
/// to the redirect target; on a cross-origin hop that hands the caller's secret
/// to a foreign host. ureq exposes no per-hop header hook, so the transport
/// cannot strip the header mid-chain, and following redirects ourselves would
/// mean owning a redirect engine (relative-URL resolution, per-status method/body
/// rules, per-hop deadline apportioning, per-hop SSRF / https-only) — the exact
/// security surface `openapp-net` delegates to an audited transport.
///
/// The guard owns NO credential-classification of an unknown header: a request
/// carrying any caller header outside a short ALLOW-list does not auto-follow
/// redirects (cap 0). The transport cannot tell a credential header from an
/// innocuous one, and a name-denylist that misses one leaks silently, so every
/// header it does not know makes the request credential-sensitive; the capped
/// `3xx` returns as `Ok` (`max_redirects_will_error(false)`) for the caller to
/// inspect its `Location` and re-issue deliberately. The allow-list is the
/// standard headers that describe the body or negotiate the response
/// ([`NON_CREDENTIAL_HEADERS`]) — no secret travels in them, and `json()` adds
/// one to every JSON request. A request with no other header carries nothing to
/// leak (only the IP the peer sees regardless), so it follows redirects
/// normally, cross-host CDN hops included — this is what keeps run-of-the-mill
/// image loading and JSON calls working. A consumer that must follow a
/// redirect WHILE carrying a credential brings its own [`HttpClient`] with its own
/// ureq redirect / auth policy through the seam.
///
/// `request.headers()` is exactly the caller-supplied set: the `User-Agent` is
/// applied to the ureq `Config` separately (never pushed into this vec).
fn effective_redirect_limit(request: &Request) -> u32 {
    let carries_credential_candidate = request.headers().iter().any(|(name, _)| {
        !NON_CREDENTIAL_HEADERS
            .iter()
            .any(|safe| name.trim().eq_ignore_ascii_case(safe))
    });
    if carries_credential_candidate {
        0
    } else {
        request.redirect_limit_value()
    }
}

/// Headers that never carry a credential: they describe the request body or
/// negotiate the response representation (RFC 9110 §8.3, §12.5). A request
/// whose caller headers are all in this list keeps following redirects.
const NON_CREDENTIAL_HEADERS: &[&str] = &["content-type", "accept", "accept-language"];

/// The response-cap predicate: would appending `n` more bytes to an `acc`-byte
/// running total cross `cap`? The cap is STRICT (`>`), so `acc + n == cap` is
/// still accepted — the loop returns [`NetError::TooLarge`] only when the total
/// truly exceeds the limit. `saturating_add` makes the sum total over the whole
/// `u64` domain: a running total near `u64::MAX` cannot overflow-panic here, it
/// simply saturates and (for any `cap < u64::MAX`) reports "exceeded".
fn would_exceed(acc: u64, n: usize, cap: u64) -> bool {
    acc.saturating_add(n as u64) > cap
}

/// Classify an `io::Error` raised by OUR chunked body-read loop.
///
/// `ureq` returns `Ok(Response)` as soon as the response headers parse — the
/// body is a lazy reader — so a `timeout_global` that fires WHILE we drain the
/// body surfaces here, not on the `agent.run()` header path. `ureq` delivers
/// that as an `io::Error` that WRAPS `ureq::Error::Timeout` (its `BodyHandler`
/// reader maps the deadline via `Error::into_io`, i.e. `io::Error::other`). A
/// bare `Io` classification (the pre-fix default) mislabels that whole-transfer
/// deadline as a generic I/O fault, so recover the wrapped timeout first; any
/// other read failure is a genuine mid-transfer socket error → `Io`.
fn read_error_to_net_error(io_err: std::io::Error) -> NetError {
    match io_err
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<ureq::Error>())
    {
        // A `timeout_global` (buffered) or a per-phase `recv_body` (streaming)
        // deadline that fired WHILE draining the body.
        Some(ureq::Error::Timeout(_)) => NetError::Timeout,
        // STREAMING cap: the streaming reader is built with
        // `.limit(max_response_bytes)`, so ureq's `LimitReader` errors mid-read
        // once the cap is crossed. (Unreachable on the buffered path, whose
        // reader is `.limit(u64::MAX)` and whose cap is enforced by
        // `would_exceed` before this could fire.)
        Some(ureq::Error::BodyExceedsLimit(limit)) => NetError::TooLarge { limit: *limit },
        _ => NetError::Io {
            message: io_err.to_string(),
        },
    }
}

/// Map every reachable `ureq::Error` into an owned [`NetError`] — no foreign
/// type crosses the seam (payloads are `to_string()`ed). `ureq::Error` is
/// `#[non_exhaustive]` with feature-gated variants, so a forward-safe catch-all
/// absorbs the escape-hatch / off-by-default cases (proxy, https-only, cookies,
/// json, native-tls, gzip decompress, `Other`, …).
fn map_ureq_error(err: ureq::Error, url: &str) -> NetError {
    use ureq::Error as E;
    let message = err.to_string();
    match err {
        // DNS / TCP connect / TLS establishment.
        E::HostNotFound | E::ConnectionFailed | E::Tls(_) | E::TlsRequired => {
            NetError::Connect { message }
        }
        // Whole-transfer deadline.
        E::Timeout(_) => NetError::Timeout,
        // A socket error — connect-establishment kinds are `Connect`, the rest
        // (mid-transfer) are `Io`.
        E::Io(io_err) => {
            let message = io_err.to_string();
            if is_connect_kind(io_err.kind()) {
                NetError::Connect { message }
            } else {
                NetError::Io { message }
            }
        }
        // Malformed HTTP from the peer. `StatusCode` / `TooManyRedirects` are
        // unreachable in our config (status-as-error off, will-error off) — kept
        // as defensive protocol failures.
        E::Protocol(_)
        | E::LargeResponseHeader(_, _)
        | E::RedirectFailed
        | E::StatusCode(_)
        | E::TooManyRedirects => NetError::Protocol { message },
        // A URL ureq itself rejects (dispatch already validated it in C2; this is
        // the transport-level fallback).
        E::BadUri(_) | E::Http(_) => NetError::InvalidUrl {
            url: url.to_string(),
            message,
        },
        // Defensive: our loop caps first (ureq's own limit is `u64::MAX`).
        E::BodyExceedsLimit(limit) => NetError::TooLarge { limit },
        // SEC-3: an https-only request refused to downgrade to http on a redirect
        // hop — surfaced distinctly instead of the opaque `Io` catch-all.
        E::RequireHttpsOnly(_) => NetError::InsecureRedirect { message },
        // SEC-4: the opt-in filtering resolver boxed its policy rejection into
        // `Error::Other`. Downcast the carrier to surface a distinguishable
        // `BlockedByPolicy` (host only); any OTHER `Other` payload stays `Io`.
        E::Other(b) => match b.downcast::<crate::ssrf::SsrfBlocked>() {
            Ok(bp) => NetError::BlockedByPolicy { host: bp.host },
            Err(b) => NetError::Io {
                message: b.to_string(),
            },
        },
        // Forward-safe fallback for `#[non_exhaustive]` + feature-gated variants.
        _ => NetError::Io { message },
    }
}

impl HttpClient for UreqClient {
    fn execute(&self, request: &Request) -> Result<Response, NetError> {
        // No cancel channel — behaviorally identical to the pre-SEC-5 body.
        request.validate_timeouts()?;
        self.run_transfer(request, None)
    }

    fn execute_cancellable(
        &self,
        request: &Request,
        cancel: &openapp_async::CancelFlag,
    ) -> Result<Response, NetError> {
        request.validate_timeouts()?;
        self.run_transfer(request, Some(cancel))
    }

    fn execute_streaming(
        &self,
        request: &Request,
        cancel: Option<&openapp_async::CancelFlag>,
        sink: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<StreamOutcome, NetError> {
        request.validate_timeouts()?;
        self.run_stream(request, cancel, sink)
    }
}

impl UreqClient {
    /// Build the per-call ureq `Config`. `streaming` selects the timeout regime:
    /// the buffered path keeps a whole-transfer `timeout_global` (the caller's
    /// `Request::timeout`, else 30 s) and ADDITIONALLY applies whichever
    /// per-phase knobs the request carries (composing with, never extending,
    /// that deadline); the streaming path applies a whole-transfer deadline only
    /// when the caller set one (a default would guillotine a long-lived body
    /// mid-stream) and bounds liveness with the per-phase timeouts (defaulting
    /// connect/recv-response when unset). Every OTHER
    /// knob — the SEC-8 redirect cap, the
    /// SEC-3 https-only guard, the UA, status-as-error — is identical across the
    /// two, so a streamed request carrying an `x-api-key` still refuses every
    /// redirect exactly as the buffered path does.
    ///
    /// `max_redirects` is this call's share of `effective_redirect_limit`, and
    /// `spent` what an earlier hop already used of the whole-transfer deadline.
    fn build_config(
        request: &Request,
        streaming: bool,
        max_redirects: u32,
        spent: Duration,
    ) -> ureq::config::Config {
        let builder = ureq::config::Config::builder()
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            // §13.5 decision 2: a completed 4xx/5xx is Ok, not an error.
            .http_status_as_error(false)
            // Follow up to the cap; reaching it returns the last 3xx as Ok…
            // SEC-8: `effective_redirect_limit` forces the cap to 0 when the
            // request carries any caller header, so a custom credential header is
            // never replayed to a redirect target (see the helper's doc).
            .max_redirects(max_redirects)
            // …rather than Err(TooManyRedirects).
            .max_redirects_will_error(false)
            .user_agent(request.user_agent_str())
            // SEC-3: refuse an https→http downgrade on any redirect hop. Scheme-
            // conditioned so http origins (local dev) stay permissive — an
            // unconditional `true` would trip ureq's per-hop guard on the first
            // plain-http request.
            .https_only(is_https(request.url()));
        let builder = if streaming {
            // No DEFAULT whole-transfer deadline — it would truncate a
            // long-lived stream mid-body — but the caller's own deadline
            // applies. Bound each PHASE as well. NOTE: ureq has NO idle/stall
            // timeout; `timeout_recv_body` is a TOTAL body duration, so with
            // neither it nor `Request::timeout` set a trickling peer can park
            // the worker for the process lifetime — documented on
            // `fetch_streaming` / `Request::timeout_recv_body`.
            builder
                .timeout_global(request.timeout_value().map(|t| t.saturating_sub(spent)))
                .timeout_connect(Some(
                    request
                        .timeout_connect_value()
                        .unwrap_or(DEFAULT_STREAM_CONNECT),
                ))
                .timeout_recv_response(Some(
                    request
                        .timeout_recv_response_value()
                        .unwrap_or(DEFAULT_STREAM_RECV_RESPONSE),
                ))
                .timeout_recv_body(request.timeout_recv_body_value())
        } else {
            // Whole-transfer deadline (Request::timeout) — the buffered path's
            // only DEFAULT bound. ADDITIONALLY honor each per-phase knob the
            // caller actually set: they compose with (never extend) the whole-
            // transfer deadline, so the effective per-phase bound is
            // min(phase deadline, remaining global). An UNSET knob stays a
            // transport default exactly as before — no new default bound is
            // introduced on the buffered path. A fired phase deadline surfaces as
            // `ureq::Error::Timeout` (recv-response on the `agent.run()` header
            // path via `map_ureq_error`, recv-body mid-drain via
            // `read_error_to_net_error`), so it classifies as `NetError::Timeout`
            // just like the whole-transfer deadline.
            let mut builder =
                builder.timeout_global(Some(request.buffered_timeout().saturating_sub(spent)));
            if let Some(connect) = request.timeout_connect_value() {
                builder = builder.timeout_connect(Some(connect));
            }
            if let Some(recv_response) = request.timeout_recv_response_value() {
                builder = builder.timeout_recv_response(Some(recv_response));
            }
            if let Some(recv_body) = request.timeout_recv_body_value() {
                builder = builder.timeout_recv_body(Some(recv_body));
            }
            builder
        };
        builder.build()
    }

    /// Build the per-call `Agent` from `cfg`, installing the SEC-4 DNS-rebinding-
    /// safe filtering resolver ONLY when the request opts in
    /// (`block_private_hosts`); otherwise the default path is byte-identical to
    /// before. The filter runs in `Resolver::resolve`, which ureq consults per
    /// connection / redirect hop, so it validates the RESOLVED IP on every hop —
    /// buffered or streaming alike.
    fn build_agent(request: &Request, cfg: ureq::config::Config) -> ureq::Agent {
        if request.blocks_private_hosts() {
            ureq::Agent::with_parts(
                cfg,
                ureq::unversioned::transport::DefaultConnector::default(),
                crate::ssrf::FilteringResolver::with_default(),
            )
        } else {
            ureq::Agent::new_with_config(cfg)
        }
    }

    /// Assemble the outbound `http::Request` (method + url + headers + body).
    ///
    /// Header/body assembly validation surfaces HERE (the `http` builder defers
    /// name/value checks to `.body()`). A `\r`/`\n`-bearing value or an empty
    /// name is rejected as `InvalidRequest`, NOT `InvalidUrl` (the URL parsed
    /// fine) — and the `?` returns BEFORE `agent.run()`, so an injected header
    /// can never reach the wire (smuggling is structurally impossible, not merely
    /// filtered).
    fn build_http_request(request: &Request) -> Result<http::Request<Vec<u8>>, NetError> {
        // ureq's config User-Agent bypasses the request builder and unwraps
        // HeaderValue conversion during dispatch. Validate it through the same
        // HTTP parser as ordinary headers before either transfer can connect.
        http::HeaderValue::from_str(request.user_agent_str()).map_err(|e| {
            NetError::InvalidRequest {
                message: e.to_string(),
            }
        })?;
        let mut builder = http::Request::builder()
            .method(http_method(request.method()))
            .uri(wire_url(request.url()));
        for (name, value) in request.headers() {
            builder = builder.header(name, value);
        }
        builder
            .body(request.body_bytes().to_vec())
            .map_err(|e| NetError::InvalidRequest {
                message: e.to_string(),
            })
    }

    /// Send `request`, following redirects, and return once the final response's
    /// headers are in.
    ///
    /// A 307 or 308 asks for the same request, body included, at another
    /// address. ureq does not resend a body: it fails the call, and the answer
    /// with its `Location` is lost. So a method ureq would not repeat goes out
    /// with no redirects allowed. Its 307 / 308 then comes back as the completed
    /// exchange it is, and a 301 / 302 / 303 continues as a GET, on what is left
    /// of the redirect limit and of the deadline.
    fn send(request: &Request, streaming: bool) -> Result<http::Response<ureq::Body>, NetError> {
        let started = Instant::now();
        let limit = effective_redirect_limit(request);
        let first_limit = if ureq_repeats(request.method()) {
            limit
        } else {
            0
        };
        let run = |http_req, max_redirects, spent: Duration| {
            let cfg = Self::build_config(request, streaming, max_redirects, spent);
            Self::build_agent(request, cfg)
                .run(http_req)
                .map_err(|e| map_ureq_error(e, request.url()))
        };
        let resp = run(
            Self::build_http_request(request)?,
            first_limit,
            Duration::ZERO,
        )?;
        if first_limit == limit || !matches!(resp.status().as_u16(), 301..=303) {
            return Ok(resp);
        }
        let Some(target) = Self::redirect_target(request, &resp) else {
            return Ok(resp);
        };
        drop(resp);
        let mut next = Self::build_http_request(request)?.map(|_| Vec::new());
        *next.method_mut() = http::Method::GET;
        *next.uri_mut() = target;
        run(next, limit - 1, started.elapsed())
    }

    /// The address a redirect answer points to, or `None` when it names no usable
    /// one, which leaves the answer itself as the result.
    fn redirect_target<B>(request: &Request, resp: &http::Response<B>) -> Option<http::Uri> {
        let location = resp.headers().get(http::header::LOCATION)?;
        let base = url::Url::parse(request.url()).ok()?;
        let target = base.join(location.to_str().ok()?).ok()?;
        matches!(target.scheme(), "http" | "https")
            .then(|| target.as_str().parse().ok())
            .flatten()
    }

    /// Transfer the response headers — LOSSY-RECOVER, never drop.
    /// `HeaderValue::to_str()` returns `Err` for any byte outside visible ASCII,
    /// so a `filter_map(to_str)` would silently drop an ENTIRE (name, value) pair
    /// for a valid-UTF-8 obs-text value (e.g. `X-Note: café`). Decoding the raw
    /// value bytes with `from_utf8_lossy` preserves the pair's shape and its
    /// recoverable UTF-8 content; genuinely non-UTF-8 bytes degrade to U+FFFD
    /// rather than deleting the header. A response header is ALWAYS surfaced;
    /// only individually-undecodable bytes within a value are replaced.
    fn extract_headers<B>(resp: &http::Response<B>) -> Vec<(String, String)> {
        resp.headers()
            .iter()
            .map(|(k, v)| {
                (
                    k.as_str().to_string(),
                    String::from_utf8_lossy(v.as_bytes()).into_owned(),
                )
            })
            .collect()
    }

    /// The shared BUFFERED transfer body. `cancel == None` is byte-identical to
    /// the pre-SEC-5 `execute`; `cancel == Some(_)` adds a between-chunk
    /// cooperative bail so a dropped `fetch` tears the connection down mid-stream
    /// (the dropped-fetch cancellation rule). The cap / EOF / `TooLarge` semantics
    /// are unchanged — `would_exceed` (in `drain_body`) is the sole cap enforcer
    /// and the reader limit stays `u64::MAX`.
    fn run_transfer(
        &self,
        request: &Request,
        cancel: Option<&openapp_async::CancelFlag>,
    ) -> Result<Response, NetError> {
        let resp = Self::send(request, false)?;

        let status = resp.status().as_u16();
        let headers = Self::extract_headers(&resp);

        // §13.5 decision 8 — enforce the cap DURING the read. ureq's own reader
        // limit is `u64::MAX` so `drain_body`/`would_exceed` is the sole enforcer:
        // the instant the running total crosses `cap` it returns, dropping the
        // reader (and the connection) mid-stream — never buffer-then-check.
        let cap = request.max_response_bytes_value();
        let reader = resp.into_body().into_with_config().limit(u64::MAX).reader();
        let mut body: Vec<u8> = Vec::new();
        drain_body(reader, cap, cancel, |chunk| {
            body.extend_from_slice(chunk);
            ControlFlow::Continue(())
        })?;

        Ok(Response::new(status, headers, body))
    }

    /// The STREAMING transfer body: hand each body chunk to `sink` as it arrives
    /// rather than buffering it. Shares the whole prologue with `run_transfer`
    /// (config sans the whole-transfer deadline, SEC-4 agent, request assembly,
    /// header extraction); the ONLY differences are the per-phase timeout regime,
    /// the cap living authoritatively in ureq's `LimitReader` (`.limit(cap)`)
    /// alongside `would_exceed` as a backstop, and the sink destination.
    ///
    /// `cancel` is `Some` when reached via the async `fetch_streaming` →
    /// `unblock_cancellable` (a dropped future fires the flag), `None` via the
    /// never-cancelled public `fetch_streaming_blocking`. A `sink` returning
    /// `ControlFlow::Break` stops the drain and drops the reader, closing the
    /// connection mid-stream. A failure PART-WAY through the body still returns
    /// `Err` — the bytes already handed to `sink` are not rewound (documented on
    /// `fetch_streaming`).
    fn run_stream(
        &self,
        request: &Request,
        cancel: Option<&openapp_async::CancelFlag>,
        sink: &mut dyn FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<StreamOutcome, NetError> {
        let resp = Self::send(request, true)?;

        let status = resp.status().as_u16();
        let headers = Self::extract_headers(&resp);

        // The cap lives authoritatively INSIDE ureq's `LimitReader` (`.limit(cap)`):
        // it errors mid-read with `BodyExceedsLimit` (→ `TooLarge`, via
        // `read_error_to_net_error`) once the cap is crossed, so an over-cap byte
        // never reaches the sink. `would_exceed` in `drain_body` is the redundant
        // backstop that keeps the invariant even if the reader limit ever drifts.
        let cap = request.max_response_bytes_value();
        let reader = resp.into_body().into_with_config().limit(cap).reader();
        let bytes = drain_body(reader, cap, cancel, |chunk| sink(chunk))?;

        Ok(StreamOutcome::new(status, headers, bytes))
    }
}

/// The shared body-drain loop for the buffered AND streaming transfers.
///
/// Reads the body in 64 KiB chunks and hands each to `on_chunk` — which
/// accumulates into a `Vec` (buffered) or invokes the caller's sink (streaming).
/// Returns the total number of bytes delivered.
///
/// Enforcement order per chunk: (1) the SEC-5 cooperative cancel check BEFORE the
/// blocking read, so a cancel raised while the worker is parked in `read` is
/// honored at the next iteration (returning drops `reader` + the TCP connection
/// mid-stream, so a dropped fetch does not leak its worker); (2) the
/// `would_exceed` cap check BEFORE delivery, so an over-cap chunk is NEVER handed
/// to `on_chunk` (strict `>`: a running total exactly equal to the cap is still
/// delivered); (3) `on_chunk`, whose `ControlFlow::Break` stops the drain (a
/// caller-requested early stop). A read error is classified by
/// `read_error_to_net_error` (recovering a wrapped `Timeout` / `BodyExceedsLimit`).
fn drain_body<R: Read>(
    mut reader: R,
    cap: u64,
    cancel: Option<&openapp_async::CancelFlag>,
    mut on_chunk: impl FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<u64, NetError> {
    let mut total: u64 = 0;
    let mut chunk = [0u8; 64 * 1024];
    loop {
        if let Some(c) = cancel {
            if c.is_cancelled() {
                return Err(NetError::Cancelled);
            }
        }
        let n = match reader.read(&mut chunk) {
            Ok(n) => n,
            Err(io_err) => return Err(read_error_to_net_error(io_err)),
        };
        if n == 0 {
            break; // clean EOF — the whole body fit under the cap
        }
        if would_exceed(total, n, cap) {
            return Err(NetError::TooLarge { limit: cap });
        }
        total += n as u64;
        if on_chunk(&chunk[..n]).is_break() {
            break; // caller (sink) asked to stop — drop the reader, close the conn
        }
    }
    Ok(total)
}

// Pure-compute property / fuzz suite for `is_connect_kind`, `would_exceed`,
// `NetError::variant_name`, and `Response::is_success`. Compiled in-crate so it
// reaches the real (private / pub(crate)) production symbols above.
#[cfg(test)]
#[path = "net_transport_proptests.rs"]
mod net_transport_proptests;
