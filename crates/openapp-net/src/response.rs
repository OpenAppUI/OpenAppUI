//! [`Response`] — the inbound side of a completed transfer.
//!
//! A `Response` is plain owned data: a status code, headers, and a body buffer.
//! Any completed HTTP exchange produces one — 404 and 500 included — because
//! status is application logic, not a transport failure. The only place a
//! `Response` produces a [`NetError`] is [`Response::text`] on a non-UTF-8 body.

use crate::error::NetError;

/// The result of a completed transfer: status + headers + body.
///
/// `Clone + Debug` and (structurally) `Send`. Construct one with
/// [`Response::new`] when implementing [`HttpClient`](crate::HttpClient) or the
/// native `file://` handler.
#[derive(Debug, Clone)]
pub struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    /// Build a response from a status, headers, and body.
    ///
    /// Required by the transport seam: [`HttpClient::execute`](crate::HttpClient::execute)
    /// returns `Result<Response, NetError>`, so every implementor (the bundled
    /// reference client, the native `file://` handler, an injected test client)
    /// must be able to construct one. Additive struct growth under the crate's
    /// stability contract.
    pub fn new(status: u16, headers: Vec<(String, String)>, body: Vec<u8>) -> Self {
        Response {
            status,
            headers,
            body,
        }
    }

    /// The HTTP status code.
    pub fn status(&self) -> u16 {
        self.status
    }

    /// Whether the status is in the 2xx success range.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The first header value matching `name`, ASCII-case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// All response headers, in the order the transport surfaced them
    /// (duplicates preserved). Additive accessor under the crate's stability
    /// contract; the streaming path builds a [`StreamOutcome`] from these when
    /// falling back to a buffered client.
    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    /// The response body bytes.
    pub fn body(&self) -> &[u8] {
        &self.body
    }

    /// Consume the response, returning the owned body buffer.
    pub fn into_body(self) -> Vec<u8> {
        self.body
    }

    /// A strict UTF-8 view of the body, or [`NetError::Encoding`] if the body
    /// is not valid UTF-8.
    pub fn text(&self) -> Result<&str, NetError> {
        std::str::from_utf8(&self.body).map_err(|e| NetError::Encoding {
            message: e.to_string(),
        })
    }
}

/// The terminal result of a STREAMING transfer
/// ([`fetch_streaming`](crate::fetch_streaming)): everything about the response
/// EXCEPT the body, which was delivered incrementally to the caller's sink as it
/// arrived rather than buffered here.
///
/// A `StreamOutcome` is plain owned data — status, headers, and the total number
/// of body bytes that reached the sink. Like [`Response`], any completed HTTP
/// exchange produces one (4xx/5xx included); a transport failure yields
/// [`NetError`] instead. When a streaming transfer fails PART-WAY through the
/// body, the sink has already seen a prefix and the call resolves `Err` — the
/// bytes delivered before the failure are not rewound.
#[derive(Debug, Clone)]
pub struct StreamOutcome {
    status: u16,
    headers: Vec<(String, String)>,
    bytes_streamed: u64,
}

impl StreamOutcome {
    /// Build a streaming outcome from a status, headers, and the total body byte
    /// count delivered to the sink. Required by the transport seam
    /// ([`HttpClient::execute_streaming`](crate::HttpClient::execute_streaming)),
    /// so every implementor can construct one.
    pub fn new(status: u16, headers: Vec<(String, String)>, bytes_streamed: u64) -> Self {
        StreamOutcome {
            status,
            headers,
            bytes_streamed,
        }
    }

    /// The HTTP status code.
    pub fn status(&self) -> u16 {
        self.status
    }

    /// Whether the status is in the 2xx success range.
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// The first header value matching `name`, ASCII-case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// All response headers, in the order the transport surfaced them.
    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }

    /// The total number of body bytes handed to the sink before the stream
    /// ended (clean EOF, a caller-requested stop, or — for an `Err` — the point
    /// of failure).
    pub fn bytes_streamed(&self) -> u64 {
        self.bytes_streamed
    }
}
