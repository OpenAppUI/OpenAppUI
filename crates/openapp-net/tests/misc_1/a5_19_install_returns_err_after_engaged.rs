//! audit-2026-09 A5-19 WITNESS — `install_http_client` is no longer a SILENT
//! no-op once a transport is engaged: a late install returns
//! `Err(InstallRefused)` (and warns), while the already-installed client
//! stays in place.
//!
//! THE BUG (pre-fix): `install_http_client` returned `()` and dropped the
//! `OnceLock::set` `Err` on the floor. A caller that installed its transport
//! too late — after a prior install, or after the first `fetch` pinned the
//! bundled `ureq` default — got NO signal that its (possibly security-relevant)
//! client had been ignored.
//!
//! THE FIX: the fn returns `Result<(), InstallRefused>` and emits a
//! `log::warn!` on the rejected path. The first install wins and returns
//! `Ok(())`; every later install returns `Err(InstallRefused)` and leaves the
//! installed client untouched.
//!
//! Band-aid-immune observables (AP#15), real process facts:
//!   (1) the FIRST install returns `Ok(())`;
//!   (2) the SECOND install returns `Err(InstallRefused)` — the observable a
//!       late caller can branch on (pre-fix this did not even TYPE-CHECK: the
//!       return was `()`, so `assert_eq!(_, Err(..))` is a compile RED);
//!   (3) the FIRST-installed client still handles the fetch (the slot is
//!       unchanged — the second install truly had no effect).
//!
//! AP#18 revert-replay: revert `install_http_client` to `-> ()` / `let _ =
//! CLIENT.set(client)` → assertions (1)/(2) no longer compile (the Err is gone)
//! → RED.
//!
//! The "after the lazy `ureq` default engaged" case shares the IDENTICAL
//! first-install-wins `OnceLock` mechanism (a fetch resolves the default into
//! the same slot, after which `set` rejects), so this install-after-install
//! witness pins the contract without any real network I/O.
//!
//! Its own test binary → a fresh client `OnceLock` (nextest process-per-test).

use std::sync::{Arc, Mutex};

use openapp_net::{fetch_blocking, HttpClient, InstallRefused, NetError, Request, Response};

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
fn install_after_engaged_returns_err_and_keeps_first_client() {
    let a_seen: Arc<Mutex<Option<&'static str>>> = Arc::new(Mutex::new(None));
    let b_seen: Arc<Mutex<Option<&'static str>>> = Arc::new(Mutex::new(None));

    // (1) The FIRST install wins → Ok(()).
    let first = openapp_net::install_http_client(Arc::new(Tagged {
        tag: "A",
        observed: Arc::clone(&a_seen),
    }));
    assert_eq!(
        first,
        Ok(()),
        "the first install_http_client must succeed with Ok(())"
    );

    // (2) The SECOND install must NOT be a silent no-op — it returns
    //     Err(InstallRefused), the observable a late caller can branch on.
    let second = openapp_net::install_http_client(Arc::new(Tagged {
        tag: "B",
        observed: Arc::clone(&b_seen),
    }));
    assert_eq!(
        second,
        Err(InstallRefused),
        "A5-19: install_http_client AFTER a transport is engaged must return \
         Err(InstallRefused), never a silent no-op"
    );

    // (3) The already-installed client A still handles the fetch — the rejected
    //     install truly had no effect on the slot.
    let resp = fetch_blocking(&Request::get("http://host/path")).expect("client A returns Ok");
    assert_eq!(resp.status(), 200);
    assert_eq!(
        *a_seen.lock().expect("a_seen poisoned"),
        Some("A"),
        "the first-installed client A must still handle the request"
    );
    assert_eq!(
        *b_seen.lock().expect("b_seen poisoned"),
        None,
        "the rejected second install's client B must never run"
    );
}
