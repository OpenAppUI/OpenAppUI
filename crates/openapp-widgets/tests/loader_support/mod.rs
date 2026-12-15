//! Shared hermetic helpers for the phase7.4 C5 URL image loader witnesses.
//!
//! Three pieces, all R4-hermetic (no external network, no real sockets):
//!
//! - [`on_main`] — routes a closure onto a singleton worker thread so the
//!   `openapp-signals` process-global `ThreadId` capture stays deterministic
//!   regardless of how the test runner threads the test (the P1.1 / P1.3 / P1.5
//!   pattern this crate's `tests/common/mod.rs` documents). Every loader witness
//!   touches the signals runtime (`Signal::new_process_global` / `get` / `set`),
//!   so it MUST run its body through here.
//! - [`FakeClient`] — an injected [`openapp_net::HttpClient`] that dispatches
//!   each request through a caller-supplied closure and counts every `execute`
//!   through a shared atomic. Drives the loader's `http(s)://` path with ZERO
//!   sockets.
//! - [`write_temp_png`] — writes a real solid-color PNG into a temp dir and

//!   returns its `file://` URL, for the native-`file://` arms.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use openapp_net::{HttpClient, NetError, Request, Response};

// ─── Singleton worker thread (P1.1 / P1.3 / P1.5 pattern) ──────────────

/// Run `f` on the singleton worker thread and propagate panics back.
///
/// Required for any body that touches the `openapp-signals` runtime OR installs
/// an `openapp-async` spawner (`install_spawner` records the caller `ThreadId`;
/// routing every install/kick/drain/signal op onto the one worker keeps them all
/// on a single, consistent thread). Panics inside `f` resurface at the call
/// site — the "did not panic" observable of the R8 arms is simply that this
/// returns.
pub use openapp_widgets_testkit::on_main;

// ─── Injected HttpClient (no sockets) ──────────────────────────────────

type Responder = Box<dyn Fn(&Request) -> Result<Response, NetError> + Send + Sync>;

/// A test [`HttpClient`] that dispatches each request through a closure and
/// counts every `execute` call through a shared `Arc<AtomicUsize>` — the
/// band-aid-immune dedup observable (a real atomic on the injected client, not a
/// return value or a trace proxy).
pub struct FakeClient {
    responder: Responder,
    calls: Arc<AtomicUsize>,
}

impl FakeClient {
    pub fn new(
        calls: Arc<AtomicUsize>,
        responder: impl Fn(&Request) -> Result<Response, NetError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            responder: Box::new(responder),
            calls,
        }
    }
}

impl HttpClient for FakeClient {
    fn execute(&self, request: &Request) -> Result<Response, NetError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        (self.responder)(request)
    }
}

/// Install a counting [`FakeClient`] driven by `responder`, returning the shared
/// execute-count so the witness can assert on it. Process-global,
/// first-install-wins (`install_http_client`) — call ONCE per test process.
pub fn install_fake_client(
    responder: impl Fn(&Request) -> Result<Response, NetError> + Send + Sync + 'static,
) -> Arc<AtomicUsize> {
    let calls = Arc::new(AtomicUsize::new(0));
    let client = FakeClient::new(Arc::clone(&calls), responder);
    let _ = openapp_net::install_http_client(Arc::new(client));
    calls
}

/// A `200 OK` response carrying `body`.
pub fn ok_body(body: Vec<u8>) -> Result<Response, NetError> {
    Ok(Response::new(200, Vec::new(), body))
}

// ─── file:// temp fixtures ─────────────────────────────────────────────

/// Write a `w`x`h` solid-`rgba` PNG to `dir/name` and return its `file://` URL.
pub fn write_temp_png(dir: &Path, name: &str, w: u32, h: u32, rgba: [u8; 4]) -> url::Url {
    let path = dir.join(name);
    let bytes = openapp_paint::test_support::fixtures::sample_png_bytes(w, h, rgba);
    std::fs::write(&path, bytes).expect("write temp png");
    url::Url::from_file_path(&path).expect("temp png path is absolute")
}
