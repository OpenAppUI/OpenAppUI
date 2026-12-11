//! Phase 7.4 · C2 WITNESS W6 — `install_http_client` is first-install-wins.
//!
//! Two clients are installed in sequence; the SECOND install is a quiet no-op
//! (the `OnceLock` slot discipline). Driving `fetch_blocking` over `http` must
//! route to client A — A's observed cell fills, B's stays empty. Its own test
//! binary → a fresh client `OnceLock`.

use std::sync::{Arc, Mutex};

use openapp_net::{fetch_blocking, HttpClient, NetError, Request, Response};

struct Tagged {
    tag: &'static str,
    observed: Arc<Mutex<Option<&'static str>>>,
}

impl HttpClient for Tagged {
    fn execute(&self, _request: &Request) -> Result<Response, NetError> {
        *self.observed.lock().expect("observed poisoned") = Some(self.tag);
        Ok(Response::new(200, Vec::new(), Vec::new()))
    }
}

#[test]
fn second_install_is_a_quiet_no_op() {
    let a_seen: Arc<Mutex<Option<&'static str>>> = Arc::new(Mutex::new(None));
    let b_seen: Arc<Mutex<Option<&'static str>>> = Arc::new(Mutex::new(None));

    let _ = openapp_net::install_http_client(Arc::new(Tagged {
        tag: "A",
        observed: Arc::clone(&a_seen),
    }));
    // The second install must NOT replace A.
    let _ = openapp_net::install_http_client(Arc::new(Tagged {
        tag: "B",
        observed: Arc::clone(&b_seen),
    }));

    let resp = fetch_blocking(&Request::get("http://host/path")).expect("client A returns Ok");
    assert_eq!(resp.status(), 200);

    assert_eq!(
        *a_seen.lock().expect("a_seen poisoned"),
        Some("A"),
        "the first-installed client A must have handled the request"
    );
    assert_eq!(
        *b_seen.lock().expect("b_seen poisoned"),
        None,
        "the second install must be a no-op — client B must never run"
    );
}
