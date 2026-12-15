//! The outbound side of a transfer: [`Method`] + the [`Request`] builder.
//!
//! A `Request` is plain owned data — no borrows, no foreign types. The URL is a
//! `String` validated at dispatch (not at build), so the builder chain is
//! infallible: a malformed URL surfaces as [`NetError::InvalidUrl`](crate::NetError)
//! from `fetch`, never as a `Result` in the middle of a builder call.
//!
//! # Builder / accessor split
//!
//! The mutating builders take the frozen, app-facing names (`timeout`,
//! `redirect_limit`, `max_response_bytes`, `body`, `user_agent`). The borrowing
//! read accessors that a transport implementor reads through carry a
//! disambiguating suffix (`timeout_value`, `redirect_limit_value`,
//! `max_response_bytes_value`, `body_bytes`, `user_agent_str`) because a
//! same-named `&self` getter cannot coexist with a `self`-consuming builder of
//! the same name on one `impl`. The accessors are an implementor-facing surface
//! (a [`HttpClient`](crate::HttpClient) reads the built request), additive under
//! the crate's stability contract.

use std::time::Duration;

use crate::retry::RetryPolicy;

/// The HTTP verb of a [`Request`].
///
/// `#[non_exhaustive]` so a later verb (e.g. `Options`, `Trace`) lands without
/// a breaking change.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `GET` — retrieve a resource.
    Get,
    /// `POST` — submit an entity to a resource.
    Post,
    /// `PUT` — replace a resource.
    Put,
    /// `DELETE` — remove a resource.
    Delete,
    /// `HEAD` — retrieve headers only.
    Head,
    /// `PATCH` — apply a partial modification.
    Patch,
}

impl Method {
    /// The wire token for this verb (`"GET"`, `"POST"`, …). Crate-internal: the
    /// `net::request` emit carries the method as a static string field.
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Method::Get => "GET",
            Method::Post => "POST",
            Method::Put => "PUT",
            Method::Delete => "DELETE",
            Method::Head => "HEAD",
            Method::Patch => "PATCH",
        }
    }
}

/// Default whole-transfer timeout of a BUFFERED transfer: 30 seconds. A stream
/// has no default whole-transfer deadline (see [`Request::timeout`]).
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// Default redirect follow limit: 10 hops. `0` means "do not follow".
const DEFAULT_REDIRECT_LIMIT: u32 = 10;
/// Default response-body cap: 64 MiB, enforced during the read by the client.
const DEFAULT_MAX_RESPONSE_BYTES: u64 = 64 * 1024 * 1024;

/// A typed, owned HTTP request built through an infallible chained builder.
///
/// `Clone + Debug` and (structurally) `Send` — every field is owned, so a
/// request crosses to a worker thread with the transfer. Construct one with
/// [`Request::get`] / [`Request::post`] / [`Request::new`], chain the builders,
/// then hand it to [`fetch`](crate::fetch).
#[derive(Debug, Clone)]
pub struct Request {
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    /// The whole-transfer deadline the caller set; `None` = unset (a buffered
    /// transfer then applies [`DEFAULT_TIMEOUT`], a stream none).
    timeout: Option<Duration>,
    /// Per-phase timeouts (see [`Request::timeout_connect`]), applied on both
    /// the buffered and the streaming path. `None` = unset → on the streaming
    /// path the transport's default for the phase applies; on the buffered path
    /// the whole-transfer deadline alone bounds the phase.
    timeout_connect: Option<Duration>,
    timeout_recv_response: Option<Duration>,
    timeout_recv_body: Option<Duration>,
    redirect_limit: u32,
    max_response_bytes: u64,
    user_agent: String,
    block_private_hosts: bool,
    retry: RetryPolicy,
}

impl Request {
    /// A `GET` request to `url`, with default transfer knobs.
    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }

    /// A `POST` request to `url`, with default transfer knobs.
    pub fn post(url: impl Into<String>) -> Self {
        Self::new(Method::Post, url)
    }

    /// A request with an explicit [`Method`] and default transfer knobs
    /// (a buffered transfer's timeout 30 s, redirect limit 10, cap 64 MiB, UA
    /// `openapp/{version}`).
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Request {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout: None,
            timeout_connect: None,
            timeout_recv_response: None,
            timeout_recv_body: None,
            redirect_limit: DEFAULT_REDIRECT_LIMIT,
            max_response_bytes: DEFAULT_MAX_RESPONSE_BYTES,
            user_agent: concat!("openapp/", env!("CARGO_PKG_VERSION")).to_string(),
            block_private_hosts: false,
            retry: RetryPolicy::default(),
        }
    }

    /// Append a header. Insertion order is preserved and duplicate names are
    /// kept (the transport decides how to serialize repeats).
    ///
    /// # Security — a header suppresses redirect-following (SEC-8)
    ///
    /// A request that carries a header other than `content-type`, `accept` or
    /// `accept-language` does not auto-follow redirects: the bundled transport
    /// caps it at zero and returns the `3xx` (with its `Location`) for the
    /// caller to act on. A header may be a credential (`x-api-key`,
    /// `x-auth-token`, a bearer token, …), and the underlying client would
    /// otherwise replay it verbatim across a cross-host redirect, handing the
    /// secret to a foreign origin — ureq scrubs only `Authorization` / `Cookie`
    /// / `Content-Length`, not custom headers. The transport cannot tell a
    /// credential header from an innocuous one, so it treats every header
    /// outside those three body / negotiation headers as sensitive (a request
    /// carrying only those three, or none, still follows redirects). To
    /// follow a redirect while sending a header, read the returned `Location` and
    /// re-issue against it deliberately — dropping the header if the target is a
    /// foreign host — or install a custom [`HttpClient`](crate::HttpClient) with
    /// your own redirect policy.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Set the request body.
    pub fn body(mut self, bytes: impl Into<Vec<u8>>) -> Self {
        self.body = bytes.into();
        self
    }

    /// Validate durations before the transport computes platform instants.
    pub(crate) fn validate_timeouts(&self) -> Result<(), crate::NetError> {
        let now = std::time::Instant::now();
        for timeout in [
            self.timeout,
            self.timeout_connect,
            self.timeout_recv_response,
            self.timeout_recv_body,
        ]
        .into_iter()
        .flatten()
        {
            if now.checked_add(timeout).is_none() {
                return Err(crate::NetError::InvalidRequest {
                    message: "timeout exceeds the platform clock range".into(),
                });
            }
        }
        Ok(())
    }

    /// Set the WHOLE-TRANSFER deadline: connect, headers and the whole body
    /// must finish within it, on every path.
    ///
    /// Durations beyond the platform clock range are rejected at dispatch with
    /// [`NetError::InvalidRequest`](crate::NetError::InvalidRequest).
    ///
    /// Unset, a buffered [`fetch`](crate::fetch) applies a 30 s default, and a
    /// [`fetch_streaming`](crate::fetch_streaming) applies NO whole-transfer
    /// deadline — a long stream is not cut short by a deadline nobody asked for;
    /// its per-phase [`timeout_connect`](Self::timeout_connect) /
    /// [`timeout_recv_response`](Self::timeout_recv_response) /
    /// [`timeout_recv_body`](Self::timeout_recv_body) knobs govern liveness
    /// instead. A deadline set here applies to a stream exactly as to a buffered
    /// transfer. The per-phase knobs bound their phase WITHIN this deadline (the
    /// effective bound is the smaller of the two), never extending it.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Set the connection-establishment timeout.
    ///
    /// Governs the connect phase on BOTH paths. On the streaming
    /// [`fetch_streaming`](crate::fetch_streaming) path it is one of the liveness
    /// bounds (no whole-transfer [`timeout`](Self::timeout) applies there unless
    /// the caller set one); an unset value defaults to the transport's streaming default —
    /// 10 s for the bundled client. On the buffered [`fetch`](crate::fetch) path
    /// it bounds connect WITHIN the whole-transfer [`timeout`](Self::timeout)
    /// deadline (effective bound = the smaller of the two); an unset value leaves
    /// connect bounded by the whole-transfer deadline alone, exactly as before.
    pub fn timeout_connect(mut self, timeout: Duration) -> Self {
        self.timeout_connect = Some(timeout);
        self
    }

    /// Set the response-header timeout — how long the status line + headers may
    /// take to arrive.
    ///
    /// Governs the receive-response phase on BOTH paths. On the streaming
    /// [`fetch_streaming`](crate::fetch_streaming) path an unset value defaults
    /// to the transport's streaming default — 30 s for the bundled client. On the
    /// buffered [`fetch`](crate::fetch) path it bounds the header wait WITHIN the
    /// whole-transfer [`timeout`](Self::timeout) deadline (effective bound = the
    /// smaller of the two); an unset value leaves the header wait bounded by the
    /// whole-transfer deadline alone, exactly as before.
    pub fn timeout_recv_response(mut self, timeout: Duration) -> Self {
        self.timeout_recv_response = Some(timeout);
        self
    }

    /// Set the body-receive backstop (default, if unset, is UNBOUNDED for the
    /// bundled client).
    ///
    /// A KNOWN SHARP EDGE: this is a TOTAL body-receive duration, NOT an
    /// idle/stall timeout — the underlying transport (ureq) has no idle timeout
    /// at all. A server that trickles bytes forever WILL park a worker until this
    /// fires, and an unset (unbounded) backstop parks it for the process
    /// lifetime. Set a generous finite value for any untrusted peer; a legitimate
    /// long generation needs it high enough not to truncate a valid reply
    /// mid-stream.
    ///
    /// Governs the receive-body phase on BOTH paths. On the streaming
    /// [`fetch_streaming`](crate::fetch_streaming) path an unset value is
    /// UNBOUNDED unless the request sets an explicit whole-transfer
    /// [`timeout`](Self::timeout) (a stream has no default whole-transfer
    /// deadline — hence the sharp edge above). On the buffered [`fetch`](crate::fetch)
    /// path it bounds the body drain WITHIN the whole-transfer
    /// [`timeout`](Self::timeout) deadline (effective bound = the smaller of the
    /// two); an unset value leaves the body drain bounded by the whole-transfer
    /// deadline alone, exactly as before.
    pub fn timeout_recv_body(mut self, timeout: Duration) -> Self {
        self.timeout_recv_body = Some(timeout);
        self
    }

    /// Set the redirect follow limit (default 10; `0` = do not follow).
    ///
    /// This limit applies only to a request whose caller headers are all
    /// body / negotiation headers (`content-type`, `accept`, `accept-language`)
    /// or absent. A request carrying any other header (via
    /// [`header`](Self::header)) does not auto-follow redirects regardless of
    /// this value — the credential-leak guard described on
    /// [`header`](Self::header) takes precedence.
    pub fn redirect_limit(mut self, limit: u32) -> Self {
        self.redirect_limit = limit;
        self
    }

    /// Set the response-body cap in bytes (default 64 MiB; enforced during the
    /// read by the transport).
    pub fn max_response_bytes(mut self, cap: u64) -> Self {
        self.max_response_bytes = cap;
        self
    }

    /// Set the `User-Agent` (default `openapp/{version}`).
    pub fn user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = ua.into();
        self
    }

    /// Engage the OPT-IN SSRF filter for this request (default OFF).
    ///
    /// When set, the transfer resolves the host through a DNS-rebinding-safe
    /// `FilteringResolver` (the crate-private `ssrf` resolver): the request is refused
    /// with [`NetError::BlockedByPolicy`](crate::NetError::BlockedByPolicy) if the
    /// host — on ANY connection or redirect hop — resolves to a loopback / private
    /// / link-local (incl. the `169.254.169.254` cloud-metadata endpoint) / CGNAT
    /// / ULA / unspecified address. Off by default because desktop apps
    /// legitimately reach `localhost` / LAN; opt in for fetches of untrusted URLs.
    pub fn block_private_hosts(mut self) -> Self {
        self.block_private_hosts = true;
        self
    }

    /// Set the bounded transient-[`RetryPolicy`] for this request (default the
    /// BINDING conservative [`RetryPolicy::default`]: 2 extra attempts,
    /// idempotent-only, transient-only, honoring `Retry-After`).
    ///
    /// A transient failure (a 5xx, a `Connect`/`Timeout`) on an idempotent method
    /// (GET/HEAD) is auto-retried up to the policy's budget with a short seeded
    /// backoff, executed on the worker inside the transfer. Opt out with
    /// [`RetryPolicy::none`]; set an explicit budget with [`RetryPolicy::bounded`].
    pub fn retry(mut self, policy: RetryPolicy) -> Self {
        self.retry = policy;
        self
    }

    /// The request verb.
    pub fn method(&self) -> Method {
        self.method
    }

    /// The target URL, verbatim as supplied (validated only at dispatch).
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The headers in insertion order.
    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    /// The request body bytes.
    pub fn body_bytes(&self) -> &[u8] {
        &self.body
    }

    /// The whole-transfer deadline the caller set, or `None` if unset (a
    /// buffered transfer then applies a 30 s deadline, a stream none). See
    /// [`timeout`](Self::timeout).
    pub fn timeout_value(&self) -> Option<Duration> {
        self.timeout
    }

    /// The whole-transfer deadline a BUFFERED transfer applies: the caller's,
    /// else the 30 s default.
    pub(crate) fn buffered_timeout(&self) -> Duration {
        self.timeout.unwrap_or(DEFAULT_TIMEOUT)
    }

    /// The connection-establishment timeout, or `None` if unset (the transport
    /// supplies its own bound — its streaming default on the streaming path, the
    /// whole-transfer deadline on the buffered path). See
    /// [`timeout_connect`](Self::timeout_connect).
    pub fn timeout_connect_value(&self) -> Option<Duration> {
        self.timeout_connect
    }

    /// The response-header timeout, or `None` if unset. See
    /// [`timeout_recv_response`](Self::timeout_recv_response).
    pub fn timeout_recv_response_value(&self) -> Option<Duration> {
        self.timeout_recv_response
    }

    /// The body-receive backstop, or `None` if unset (UNBOUNDED on the streaming
    /// path for the bundled client; the whole-transfer deadline still bounds the
    /// buffered path). See [`timeout_recv_body`](Self::timeout_recv_body).
    pub fn timeout_recv_body_value(&self) -> Option<Duration> {
        self.timeout_recv_body
    }

    /// The redirect follow limit (`0` = do not follow).
    pub fn redirect_limit_value(&self) -> u32 {
        self.redirect_limit
    }

    /// The response-body cap in bytes.
    pub fn max_response_bytes_value(&self) -> u64 {
        self.max_response_bytes
    }

    /// The `User-Agent` string.
    pub fn user_agent_str(&self) -> &str {
        &self.user_agent
    }

    /// Whether the OPT-IN SSRF filter is engaged for this request (default
    /// `false`). A transport reads this to decide whether to install the
    /// DNS-rebinding-safe `FilteringResolver` (the crate-private `ssrf` resolver).
    pub fn blocks_private_hosts(&self) -> bool {
        self.block_private_hosts
    }

    /// The bounded transient-[`RetryPolicy`] for this request. A transport reads
    /// this to decide whether — and how many times — to retry a transient failure
    /// on an idempotent method.
    pub fn retry_policy(&self) -> &RetryPolicy {
        &self.retry
    }
}
