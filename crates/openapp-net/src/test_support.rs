//! Canned [`HttpClient`] doubles for tests: [`MockClient`]
//! (a scripted, request-recording fake) and [`DenyNetworkClient`] (a panicking
//! strict-mode guard). Both plug into the process-global transport slot through
//! the existing [`install_http_client`](crate::install_http_client)
//! first-install-wins seam — no new transport method, no new cargo feature.
//!
//! # NOT stable public API
//!
//! This module exists ONLY to spare every consumer from re-writing the same
//! ~40-line fake `HttpClient` per test suite, and to make a forgotten
//! `install_http_client` a loud failure instead of a silent real-network call.
//! It is compiled behind the `__test-support` feature (mirroring the retry-helper
//! gating) and carries NO stability guarantee — its shape may change between
//! versions. Depend on it from `[dev-dependencies]` only.
//!
//! ```standalone_crate
//! use std::sync::Arc;
//! use openapp_net::test_support::MockClient;
//! use openapp_net::{fetch_blocking, Request};
//!
//! let mock = MockClient::new();
//! mock.push_response(200, Vec::new(), b"pong".to_vec());
//! // The kept `clone` shares the `Arc` inner with the installed copy, so it is
//! // the handle you assert the recorded requests through. This example runs
//! // as a standalone doctest because transport installation is process-global.
//! openapp_net::install_http_client(Arc::new(mock.clone())).unwrap();
//!
//! let resp = fetch_blocking(&Request::get("http://api.invalid/ping")).unwrap();
//! assert_eq!(resp.body(), b"pong");
//! assert_eq!(mock.recorded()[0].url, "http://api.invalid/ping");
//! ```

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use crate::client::HttpClient;
use crate::error::NetError;
use crate::request::{Method, Request};
use crate::response::Response;

/// An owned, replayable snapshot of a request a [`MockClient`] was handed.
///
/// The fields are public because this is a non-stable __test-support surface: a
/// test reads them directly to assert what the app actually sent.
#[derive(Debug, Clone)]
pub struct RecordedRequest {
    /// The request's HTTP verb.
    pub method: Method,
    /// The request's URL, exactly as the app built it.
    pub url: String,
    /// The request's headers, in insertion order (duplicates preserved).
    pub headers: Vec<(String, String)>,
    /// The request's body bytes.
    pub body: Vec<u8>,
}

/// Shared, `Send + Sync` interior of a [`MockClient`] — the canned-outcome queue
/// plus the recorded-request log, each behind its own `Mutex`.
#[derive(Debug, Default)]
struct Inner {
    /// Canned outcomes, popped front-to-back (FIFO) as requests arrive.
    outcomes: Mutex<VecDeque<Result<Response, NetError>>>,
    /// Every request the mock was handed, in arrival order.
    recorded: Mutex<Vec<RecordedRequest>>,
}

/// A scripted [`HttpClient`] that returns pre-loaded outcomes
/// and records every request it is handed.
///
/// `Clone` is a shallow `Arc` clone: the clone shares the SAME canned-outcome
/// queue and recorded-request log as the original, so the idiom is to install
/// one clone and keep the other as the assertion handle:
///
/// ```
/// # use std::sync::Arc;
/// # use openapp_net::test_support::MockClient;
/// let mock = MockClient::new();
/// mock.push_response(204, Vec::new(), Vec::new());
/// openapp_net::install_http_client(Arc::new(mock.clone())).unwrap();
/// // ... drive a fetch ...
/// // `mock` still sees what the installed clone recorded.
/// # let _ = mock.recorded();
/// ```
///
/// `MockClient` does NOT override
/// [`execute_streaming`](crate::HttpClient::execute_streaming): the trait's
/// buffered default replays a canned [`Response`] through the sink automatically,
/// so a streaming fetch drains the queue exactly like a buffered one.
#[derive(Debug, Clone, Default)]
pub struct MockClient {
    inner: Arc<Inner>,
}

impl MockClient {
    /// A fresh mock with an empty outcome queue and an empty recording log.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queue one canned outcome. Outcomes are consumed FIFO — the first pushed is
    /// the first returned.
    pub fn push(&self, outcome: Result<Response, NetError>) {
        self.inner
            .outcomes
            .lock()
            .expect("MockClient outcome queue poisoned")
            .push_back(outcome);
    }

    /// Convenience over [`push`](Self::push): queue a canned `Ok(Response)` from a
    /// status, headers, and body.
    pub fn push_response(&self, status: u16, headers: Vec<(String, String)>, body: Vec<u8>) {
        self.push(Ok(Response::new(status, headers, body)));
    }

    /// Convenience over [`push`](Self::push): queue a canned `Err(NetError)`.
    pub fn push_error(&self, error: NetError) {
        self.push(Err(error));
    }

    /// A snapshot of every request the mock has been handed, in arrival order.
    /// Clones out, so the returned `Vec` is decoupled from later requests.
    pub fn recorded(&self) -> Vec<RecordedRequest> {
        self.inner
            .recorded
            .lock()
            .expect("MockClient recording log poisoned")
            .clone()
    }

    /// How many canned outcomes are still queued (not yet consumed by a request).
    pub fn remaining(&self) -> usize {
        self.inner
            .outcomes
            .lock()
            .expect("MockClient outcome queue poisoned")
            .len()
    }
}

impl HttpClient for MockClient {
    fn execute(&self, request: &Request) -> Result<Response, NetError> {
        // Record first, so an exhausted-queue panic below still leaves the
        // request in the log for a post-mortem `recorded()` read.
        self.inner
            .recorded
            .lock()
            .expect("MockClient recording log poisoned")
            .push(RecordedRequest {
                method: request.method(),
                url: request.url().to_string(),
                headers: request.headers().to_vec(),
                body: request.body_bytes().to_vec(),
            });
        let popped = self
            .inner
            .outcomes
            .lock()
            .expect("MockClient outcome queue poisoned")
            .pop_front();
        match popped {
            Some(outcome) => outcome,
            // No silent fallthrough: an unscripted request is a test bug. Name
            // the request so the fix is obvious.
            None => panic!(
                "MockClient: unexpected request {} {} — the canned outcome queue is empty; \
                 push more canned outcomes (push / push_response / push_error) to cover it",
                request.method().as_str(),
                request.url(),
            ),
        }
    }
}

/// A strict-mode [`HttpClient`] that panics on ANY transfer.
///
/// Install it at the top of a test to turn a forgotten `MockClient` install from
/// a silent live network call into a loud failure — the request is named in the
/// panic. Deliberately reach the real network by installing
/// [`ureq_client`](crate::ureq_client) instead.
#[derive(Debug, Clone, Copy, Default)]
pub struct DenyNetworkClient;

impl HttpClient for DenyNetworkClient {
    fn execute(&self, request: &Request) -> Result<Response, NetError> {
        panic!(
            "DenyNetworkClient: a test issued {} {} without installing an HttpClient — \
             install a MockClient (openapp_net::test_support::MockClient) for a hermetic \
             double, or ureq_client() deliberately for a real-network test",
            request.method().as_str(),
            request.url(),
        );
    }
}
