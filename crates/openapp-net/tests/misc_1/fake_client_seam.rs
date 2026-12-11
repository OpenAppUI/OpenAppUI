//! Phase 7.4 · C2 WITNESS W5 — the `HttpClient` seam dispatches the EXACT
//! `Request` to the installed client, with zero sockets.
//!
//! An injected `FakeClient` records the method / url / headers / body it was
//! handed and returns a canned `Response`. Driving `fetch_blocking` over an
//! `http` URL must route through `client.execute` — the fake's observed cell
//! fills and the canned status/body come back. No `TcpListener`, no `ureq`. Its
//! own test binary → a fresh client `OnceLock`.

use std::sync::{Arc, Mutex};

use openapp_net::{fetch_blocking, HttpClient, Method, NetError, Request, Response};

#[derive(Debug, Clone, PartialEq)]
struct Observed {
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

struct FakeClient {
    observed: Arc<Mutex<Option<Observed>>>,
    canned: Response,
}

impl HttpClient for FakeClient {
    fn execute(&self, request: &Request) -> Result<Response, NetError> {
        *self.observed.lock().expect("observed poisoned") = Some(Observed {
            method: request.method(),
            url: request.url().to_string(),
            headers: request.headers().to_vec(),
            body: request.body_bytes().to_vec(),
        });
        Ok(self.canned.clone())
    }
}

#[test]
fn fetch_dispatches_the_exact_request_to_the_installed_client() {
    let observed = Arc::new(Mutex::new(None));
    let canned = Response::new(
        201,
        vec![("Content-Type".to_string(), "text/plain".to_string())],
        b"created".to_vec(),
    );
    let _ = openapp_net::install_http_client(Arc::new(FakeClient {
        observed: Arc::clone(&observed),
        canned,
    }));

    let resp = fetch_blocking(
        &Request::post("http://api.invalid/things")
            .header("X-Key", "abc")
            .body(b"payload".to_vec()),
    )
    .expect("fake client returns Ok");

    // The canned response came back through the seam.
    assert_eq!(resp.status(), 201);
    assert_eq!(resp.body(), b"created");
    assert_eq!(resp.header("content-type"), Some("text/plain"));

    // The fake observed the EXACT request the app built.
    let seen = observed
        .lock()
        .expect("observed poisoned")
        .clone()
        .expect("client.execute was never called — the http arm bypassed the seam");
    assert_eq!(
        seen,
        Observed {
            method: Method::Post,
            url: "http://api.invalid/things".to_string(),
            headers: vec![("X-Key".to_string(), "abc".to_string())],
            body: b"payload".to_vec(),
        }
    );
}
