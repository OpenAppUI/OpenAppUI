//! INTENTIONAL RED — phase7.4-security · SEC-5 (cooperative mid-transfer cancel).
//!
//! EXPECTED TO FAIL until phase7.4-security SEC-5 (cards 05a + 05b together) makes
//! `fetch`'s worker offload cooperatively cancellable end-to-end, so a dropped
//! `Resource`/future stops leaking a `spawn_blocking` worker for the full timeout
//! (ARCHITECTURE.md §13.5 decision 7). This witness pins that behaviour as an
//! executable acceptance gate, not prose.
//!
//! ## Band-aid-immune observable
//! The SERVER-side settled truth of a REAL TCP teardown, read cross-thread off the
//! loopback peer — never a client return-value / trace / source-string proxy.
//!
//! A copied `MainThreadDrivingSpawner` runs `fetch`'s offload as a genuine
//! threaded `spawn_blocking`. An inline THROTTLED over-send server advertises a
//! huge `Content-Length` and drips ~64 KiB every ~2 ms, recording — under a
//! cross-thread `Mutex<OverSendState>` — exactly how many bytes crossed the wire
//! and whether the peer dropped the connection. Nothing is installed, so the lazy
//! `ureq` reference client engages. The request's response cap is set ENORMOUS
//! (`HUGE_CAP`), so `NetError::TooLarge` can NEVER be the teardown cause — the
//! only thing that can tear this transfer down early is a cooperative cancel.
//!
//! The test: `Box::pin(fetch(...))`, poll once (Pending — the worker is off-thread
//! mid-stream), wait until the server has pushed >128 KiB (worker genuinely
//! mid-body), then `drop(fut)`. The load-bearing assertion is the peer's settled
//! state:
//!   * `broken_pipe_observed == true`  — the loopback peer SAW the connection torn
//!     down mid-stream (the marquee arm), and
//!   * `bytes_written < total`         — it was cut off before finishing, and
//!   * `!finished`                     — it never wrote the whole advertised body.
//! A client that reads the dropped transfer to completion (today's behaviour)
//! finishes the body cleanly: `broken_pipe_observed == false`, `finished == true` —
//! so the marquee assertion fails. This cannot be band-aided by a client-side
//! return value: the observable is the peer's own byte counter + write-error.
//!
//! ## Why RED right now
//! `fetch` offloads its blocking transfer through the NON-cancellable
//! `openapp_async::unblock` at crates/openapp-net/src/lib.rs:104
//! (`unblock(move || fetch_blocking(&request)).await`), and the `ureq` reference
//! client's chunked read loop at crates/openapp-net/src/ureq_client.rs:178-189 has
//! NO between-chunk cancel check. Dropping the future therefore abandons only the
//! await (the `unblock` contract, unblock.rs:40-43: "the worker still runs to
//! completion"); the worker reads the whole 8 MiB body, the server writes it all,
//! and records `finished == true` / `broken_pipe_observed == false`. The witness
//! compiles TODAY on existing symbols only (`fetch` / `Request` / `install_spawner`
//! / `Spawner` — no new API) and fails at the GENUINE downstream assertion
//! (`broken_pipe_observed`), not a compile/setup/proxy error.
//!
//! ## Production mechanism it greens on (cards 05a + 05b)
//! Route `fetch`'s offload through a Drop-firing `unblock_cancellable`
//! (openapp-async, card 05a): the returned future, ON DROP, fires a `CancelFlag`
//! threaded into `fetch_blocking` → `UreqClient::execute_cancellable`
//! (openapp-net, card 05b) → the read loop's between-chunk `cancel.is_cancelled()`
//! bail, which drops `reader` (and the underlying connection) mid-stream. The
//! peer then observes the broken pipe with `bytes_written < total`.
//!
//! ## AP#18 revert-replay
//! After SEC-5 greens this: revert EITHER half and it goes RED again. Drop the
//! `unblock_cancellable` Drop→CancelFlag wiring (offload no longer cancels on drop)
//! OR remove the between-chunk `is_cancelled()` bail in `execute_cancellable` (the
//! worker reads to completion regardless), and the worker again runs the dropped
//! transfer to a clean finish → `broken_pipe_observed == false`, `finished == true`.
//! No band-aid that does not carry a genuine drop→cancel→bail path end-to-end can
//! satisfy the peer's cross-thread byte counter.
//!
//! ## DO NOT
//! DO NOT delete this file, DO NOT add `#[ignore]`, DO NOT comment it out, DO NOT
//! weaken/invert the assertions. Its RED status IS the SEC-5 acceptance gate; it
//! flips GREEN only when the production cooperative-cancel wiring lands. See the
//! RED-test registry:
//! $WORKTREE/docs/build/phase7.4-security/INDEX.md
use std::future::Future;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use openapp_async::{install_spawner, LocalBoxFuture, Spawner};
use openapp_net::{fetch, Request};

// 64 KiB drip chunk — the same granularity the client's read loop uses.
const CHUNK: usize = 64 * 1024;
// The advertised + streamed body. "Huge" relative to the ~128 KiB the worker sees
// before the drop: today it reads all of this; a cooperative cancel cuts it off
// far short (so `bytes_written < total` is a strong, non-vacuous assertion).
const TOTAL: u64 = 8 * 1024 * 1024;
// Drop the future once the server has pushed at least this much (worker mid-body).
const THRESHOLD: u64 = 128 * 1024;
// The response cap — set ENORMOUS so `NetError::TooLarge` is NEVER the teardown
// cause. Only a cooperative cancel can tear this transfer down early.
const HUGE_CAP: u64 = 1 << 40; // 1 TiB
                               // Throttle: ~2 ms per 64 KiB chunk keeps the worker genuinely mid-stream at drop.
const DRIP: Duration = Duration::from_millis(2);

// ----- inline THROTTLED over-send loopback server ---------------------------

/// Cross-thread record of what the throttled over-send responder actually did —
/// the band-aid-immune observable. A real byte counter + write-error seen by the
/// loopback peer, not a client-side return-value proxy.
#[derive(Default, Debug, Clone)]
struct OverSendState {
    /// Bytes the server pushed onto the socket before it stopped.
    bytes_written: u64,
    /// The server saw the peer drop the connection mid-stream (a write error).
    broken_pipe_observed: bool,
    /// The server wrote all `TOTAL` bytes with a clean EOF (peer read it all).
    finished: bool,
}

/// A single-connection `127.0.0.1` HTTP/1.1 server that advertises `total` bytes
/// and drips them throttled, recording the settled outcome.
struct ThrottledOverSend {
    addr: SocketAddr,
    running: Arc<AtomicBool>,
    state: Arc<Mutex<OverSendState>>,
    handle: Option<JoinHandle<()>>,
}

impl ThrottledOverSend {
    fn start(total: u64) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let addr = listener.local_addr().expect("local_addr");
        let running = Arc::new(AtomicBool::new(true));
        let state = Arc::new(Mutex::new(OverSendState::default()));

        let running_thread = Arc::clone(&running);
        let state_thread = Arc::clone(&state);
        let handle = thread::Builder::new()
            .name("sec5-throttled-oversend".into())
            .spawn(move || {
                // Serve exactly one connection (the single fetch worker).
                let Some(Ok(mut stream)) = listener.incoming().next() else {
                    return;
                };
                drain_request_head(&mut stream);

                let head = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {total}\r\n\r\n"
                );
                if stream.write_all(head.as_bytes()).is_err() {
                    state_thread.lock().unwrap().broken_pipe_observed = true;
                    return;
                }

                let chunk = [0u8; CHUNK];
                let mut sent: u64 = 0;
                while sent < total && running_thread.load(Ordering::SeqCst) {
                    let remaining = (total - sent).min(chunk.len() as u64) as usize;
                    match stream.write(&chunk[..remaining]) {
                        Ok(0) => {
                            state_thread.lock().unwrap().broken_pipe_observed = true;
                            break;
                        }
                        Ok(n) => {
                            sent += n as u64;
                            state_thread.lock().unwrap().bytes_written = sent;
                            // Throttle so the worker is genuinely mid-stream at drop.
                            thread::sleep(DRIP);
                        }
                        Err(_) => {
                            // Peer dropped the connection mid-stream (EPIPE/ECONNRESET):
                            // the band-aid-immune signal the SEC-5 wiring produces.
                            state_thread.lock().unwrap().broken_pipe_observed = true;
                            break;
                        }
                    }
                }
                if sent >= total {
                    let mut s = state_thread.lock().unwrap();
                    s.bytes_written = sent;
                    s.finished = true;
                }
                let _ = stream.flush();
            })
            .expect("spawn throttled over-send server");

        ThrottledOverSend {
            addr,
            running,
            state,
            handle: Some(handle),
        }
    }

    fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    fn state_handle(&self) -> Arc<Mutex<OverSendState>> {
        Arc::clone(&self.state)
    }
}

impl Drop for ThrottledOverSend {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        // Wake a still-blocked `accept()` (if the worker never connected) so the
        // server thread re-checks `running` and exits.
        let _ = TcpStream::connect(self.addr);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Read the request head (up to `\r\n\r\n`) so the client's write completes before
/// we respond. Bounded — never buffers an unbounded head.
fn drain_request_head(stream: &mut TcpStream) {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 512];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16 * 1024 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
}

// ----- copied MainThreadDrivingSpawner (real threaded spawn_blocking) --------

/// Runs `spawn_blocking` as a REAL thread hop so `fetch`'s transfer runs genuinely
/// off the install thread (mirrors the C2 W7 resume witness). `spawn_local` is
/// unused here — this witness drives the `fetch` future by hand.
struct MainThreadDrivingSpawner;

impl Spawner for MainThreadDrivingSpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        // Unused — the witness polls the fetch future directly.
    }
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        thread::spawn(work);
    }
}

fn noop_waker() -> Waker {
    fn no_op(_: *const ()) {}
    fn clone(_: *const ()) -> RawWaker {
        RawWaker::new(std::ptr::null(), &VTABLE)
    }
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, no_op, no_op, no_op);
    // SAFETY: every vtable fn is a no-op over the null data pointer (none
    // dereferences it), so the RawWaker contract is upheld.
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

// ----- settle helpers (bounded polls on a real condition, never fixed sleeps) --

/// Poll until the server has pushed more than `threshold` bytes (worker mid-body).
fn wait_until_bytes(state: &Arc<Mutex<OverSendState>>, threshold: u64, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        if state.lock().unwrap().bytes_written > threshold {
            return;
        }
        if Instant::now() >= deadline {
            panic!(
                "setup error: server never pushed >{threshold} bytes — the worker never engaged mid-stream"
            );
        }
        thread::sleep(Duration::from_millis(1));
    }
}

/// Poll the over-send record until it settles (peer dropped OR a clean finish) or
/// `timeout` elapses. Immune to green-by-hang: on timeout it returns the last
/// state (still un-settled), which fails the marquee assertion just the same.
fn wait_settled(state: &Arc<Mutex<OverSendState>>, timeout: Duration) -> OverSendState {
    let deadline = Instant::now() + timeout;
    loop {
        {
            let s = state.lock().unwrap();
            if s.broken_pipe_observed || s.finished {
                return s.clone();
            }
        }
        if Instant::now() >= deadline {
            return state.lock().unwrap().clone();
        }
        thread::sleep(Duration::from_millis(5));
    }
}

// ----- the witness ----------------------------------------------------------

/// Install + poll + drop all run on ONE dedicated thread: the `Spawner` slot is
/// thread-affine (§13.2), so `fetch`'s first poll (which resolves the slot to
/// offload) MUST run on the thread that installed it.
fn run_witness() -> OverSendState {
    let server = ThrottledOverSend::start(TOTAL);
    let state = server.state_handle();
    let base = server.base_url();

    // Real threaded spawn_blocking so the transfer runs OFF this thread.
    install_spawner(Arc::new(MainThreadDrivingSpawner));

    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);

    // Cap set ENORMOUS: TooLarge can never be the teardown cause.
    let mut fut = Box::pin(fetch(Request::get(base).max_response_bytes(HUGE_CAP)));

    // First poll: `fetch` EAGERLY offloads the blocking transfer to the worker
    // (a genuine thread hop) and parks. It cannot be Ready — the worker is
    // mid-stream on a throttled 8 MiB body.
    match fut.as_mut().poll(&mut cx) {
        Poll::Pending => {}
        Poll::Ready(_) => panic!(
            "setup error: fetch resolved before the worker could stream (throttle too fast?)"
        ),
    }

    // Wait until the worker is genuinely MID-STREAM (server pushed >128 KiB).
    wait_until_bytes(&state, THRESHOLD, Duration::from_secs(5));

    // THE ACT — drop the future. Under the SEC-5 wiring this fires the CancelFlag,
    // the read loop bails between chunks, and the connection is torn down. TODAY
    // it abandons only the await; the worker reads the body to completion.
    drop(fut);

    // Observe the SERVER-side settled truth (the band-aid-immune observable).
    let settled = wait_settled(&state, Duration::from_secs(15));

    // `server` stays live through `wait_settled` (dropping it early would stop the
    // drip and corrupt the observation); it tears down at scope end, after we have
    // captured `settled`.
    settled
}

/// Dropping the fetch future must cooperatively STOP the worker's transfer — the
/// loopback peer sees the connection torn down mid-stream, not read to completion.
#[test]
fn dropping_the_fetch_future_tears_down_the_transfer() {
    let total = TOTAL;
    let settled = thread::spawn(run_witness)
        .join()
        .expect("witness thread panicked");

    // MARQUEE (the genuine RED assertion) — the peer SAW a real TCP teardown.
    assert!(
        settled.broken_pipe_observed,
        "dropping the fetch future must tear the transfer down mid-stream — the \
         loopback peer must observe a broken pipe, but it read to a clean finish \
         (settled = {settled:?})"
    );
    // The peer was cut off BEFORE finishing the advertised body.
    assert!(
        settled.bytes_written < total,
        "the transfer must be cut off before finishing ({} of {total} bytes written)",
        settled.bytes_written
    );
    // The full body was never written (no read-to-completion leak).
    assert!(
        !settled.finished,
        "the worker must NOT have read the dropped transfer to completion \
         (leaked spawn_blocking worker for the full timeout)"
    );
}
