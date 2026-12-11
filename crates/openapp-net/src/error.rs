//! [`NetError`] — the transport-only error taxonomy.
//!
//! Every variant carries OWNED payloads (`String`, `u64`) — no `ureq`, `http`,
//! or `url` type reaches the public surface. A completed HTTP exchange is
//! ALWAYS `Ok(Response)`, 4xx/5xx included: status is application logic, not a
//! transport failure. `NetError` therefore names only the ways a transfer can
//! fail to complete (plus the one decode failure [`Response::text`] can raise).

/// A transport-level failure of a [`fetch`](crate::fetch).
///
/// Exhaustive: a new failure mode is a compile error in the caller's match,
/// never a silent wildcard arm. The `net::response` trace event reports the
/// variant NAME only, so no payload string reaches the trace ring.
#[derive(Debug, Clone)]
pub enum NetError {
    /// The URL string did not parse as an absolute URL.
    InvalidUrl {
        /// The offending URL, verbatim.
        url: String,
        /// The parser's message.
        message: String,
    },
    /// The outbound request could not be assembled: a header name or value that
    /// the HTTP layer rejects (an empty name, or a `\r`/`\n`-bearing value that
    /// would smuggle a second header/request line). The offending request is
    /// NEVER transmitted — this failure surfaces before any connection is made,
    /// so header injection is structurally impossible, not merely detected.
    InvalidRequest {
        /// A human-readable description of what made the request unassemblable.
        message: String,
    },
    /// The scheme is neither `http`, `https`, nor `file`.
    UnsupportedScheme {
        /// The rejected scheme (e.g. `"ftp"`).
        scheme: String,
    },
    /// Connection ESTABLISHMENT failed: DNS resolution, the TCP connect
    /// (refused / host- or network-unreachable / address-unavailable), or a
    /// TLS-SETUP failure that the transport names as such (ureq's own
    /// `Tls`/`TlsRequired`: a missing/misconfigured TLS layer).
    ///
    /// TAXONOMY CAVEAT: this does NOT capture every TLS failure. A rustls
    /// handshake or certificate rejection surfaces as an `io::Error` of kind
    /// `InvalidData`, which — being indistinguishable at this layer from a
    /// mid-transfer decode fault — classifies as [`NetError::Io`], not
    /// `Connect`; the transport witnesses pin this contract.
    Connect {
        /// A human-readable description of the failure.
        message: String,
    },
    /// The [`Request::timeout`](crate::Request::timeout) elapsed before the
    /// transfer completed.
    Timeout,
    /// A mid-transfer I/O failure, or a `file://` read failure (missing file,
    /// a directory, a permission error, a malformed file URL).
    Io {
        /// A human-readable description of the failure.
        message: String,
    },
    /// The response body exceeded
    /// [`Request::max_response_bytes`](crate::Request::max_response_bytes):
    /// for an `http`/`https` transfer, detected during the read (the connection
    /// is dropped mid-stream); for a `file://` read, when the file's size
    /// exceeds the cap (rejected up-front by the stat and authoritatively
    /// during the capped read).
    TooLarge {
        /// The configured cap in bytes.
        limit: u64,
    },
    /// The peer sent malformed HTTP.
    Protocol {
        /// A human-readable description of the malformation.
        message: String,
    },
    /// An `http`/`https` transfer was requested but no [`HttpClient`](crate::HttpClient)
    /// is installed and the bundled reference client is not compiled in.
    NoClient,
    /// [`Response::text`](crate::Response::text) was called on a body that is
    /// not valid UTF-8.
    Encoding {
        /// A human-readable description of the decode failure.
        message: String,
    },
    /// A redirect attempted to downgrade an `https` request to plaintext `http`.
    ///
    /// SEC-3: an https-origin request sets ureq's `https_only`, so the instant a
    /// 3xx points at an `http://` target the hop is refused BEFORE any plaintext
    /// socket opens — the downgrade never reaches the wire. http-origin requests
    /// are unaffected (their scheme keeps `https_only=false`, so they stay
    /// permissive).
    InsecureRedirect {
        /// A human-readable description of the refused downgrade.
        message: String,
    },
    /// The transfer was cooperatively cancelled mid-stream — the awaiting future
    /// was dropped. Dropping a
    /// [`fetch`](crate::fetch) fires the offload's `CancelFlag`, and the
    /// `http`/`https` read loop checks it between streamed chunks and bails,
    /// dropping the connection so the leaked worker no longer runs to the timeout.
    /// On the drop path the value is never observed (the future's `Result` is
    /// discarded), but it is the honest internal outcome and the reported result
    /// for any non-drop cancel / retry-abort.
    Cancelled,
    /// The OPT-IN SSRF filter refused the transfer: the host resolved — on some
    /// connection or redirect hop — to a private / loopback / link-local (incl.
    /// the `169.254.169.254` cloud-metadata endpoint) / CGNAT / ULA / unspecified
    /// address. SEC-4: engaged only when the request called
    /// [`Request::block_private_hosts`](crate::Request::block_private_hosts); the
    /// RESOLVED IP is validated per hop, so DNS-rebinding cannot smuggle a private
    /// target past the check. Only the host is carried — never the resolved IP.
    BlockedByPolicy {
        /// The host whose resolved address the policy refused.
        host: String,
    },
}

impl NetError {
    /// The variant name as a static string (`"InvalidUrl"`, `"Timeout"`, …).
    ///
    /// Crate-internal: the `net::response` emit reports the failure by NAME
    /// only, never the payload — the redaction contract keeps request/response
    /// bodies and error details out of the trace ring. `Display` (which carries
    /// the payload) is for app-side `to_string()`, not the emit.
    pub(crate) fn variant_name(&self) -> &'static str {
        match self {
            NetError::InvalidUrl { .. } => "InvalidUrl",
            NetError::InvalidRequest { .. } => "InvalidRequest",
            NetError::UnsupportedScheme { .. } => "UnsupportedScheme",
            NetError::Connect { .. } => "Connect",
            NetError::Timeout => "Timeout",
            NetError::Io { .. } => "Io",
            NetError::TooLarge { .. } => "TooLarge",
            NetError::Protocol { .. } => "Protocol",
            NetError::NoClient => "NoClient",
            NetError::Encoding { .. } => "Encoding",
            NetError::InsecureRedirect { .. } => "InsecureRedirect",
            NetError::Cancelled => "Cancelled",
            NetError::BlockedByPolicy { .. } => "BlockedByPolicy",
        }
    }
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetError::InvalidUrl { url, message } => {
                write!(f, "invalid url `{url}`: {message}")
            }
            NetError::InvalidRequest { message } => {
                write!(f, "invalid request: {message}")
            }
            NetError::UnsupportedScheme { scheme } => {
                write!(f, "unsupported scheme `{scheme}`")
            }
            NetError::Connect { message } => write!(f, "connect failed: {message}"),
            NetError::Timeout => write!(f, "transfer timed out"),
            NetError::Io { message } => write!(f, "i/o error: {message}"),
            NetError::TooLarge { limit } => {
                write!(f, "response exceeded the {limit}-byte cap")
            }
            NetError::Protocol { message } => write!(f, "protocol error: {message}"),
            NetError::NoClient => {
                write!(
                    f,
                    "no http client installed (and the `ureq` feature is off)"
                )
            }
            NetError::Encoding { message } => write!(f, "encoding error: {message}"),
            NetError::InsecureRedirect { message } => {
                write!(f, "insecure redirect refused: {message}")
            }
            NetError::Cancelled => write!(f, "transfer cancelled"),
            NetError::BlockedByPolicy { host } => {
                write!(
                    f,
                    "blocked by policy: host `{host}` resolves to a private/loopback address"
                )
            }
        }
    }
}

impl std::error::Error for NetError {}
