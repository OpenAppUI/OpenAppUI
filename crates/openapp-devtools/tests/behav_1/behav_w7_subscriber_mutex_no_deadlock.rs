//! Audit W7 / A5-16 — `with_current_subscriber` must NOT hold the shared
//! subscriber `Mutex` while running the caller closure.
//!
//! The DevTools trace subscriber is installed as a `ForwardingShim` whose
//! `on_trace` locks a shared `Mutex<DevToolsSubscriber>`. `with_current_subscriber`
//! locks that SAME mutex. If it runs the caller closure while holding the lock,
//! a trace emitted inside the closure re-enters `ForwardingShim::on_trace`,
//! tries to lock the already-held (non-reentrant `std`) mutex, and DEADLOCKS
//! the main thread. This path is reached from the inspected window's overlay
//! paint, where a future `span!`/`event!` inside a pane closure would hang the
//! whole app.
//!
//! ── Why a re-exec subprocess + timeout guard ──────────────────────────────
//!
//! A deadlock cannot be observed in-process without hanging the test binary
//! itself (a wedged main thread never returns). So the witness RE-EXECS this
//! same test binary as a child that performs the emit-inside-closure, and the
//! PARENT waits on the child with a timeout: a clean child exit proves the
//! closure returned (no deadlock); a timeout proves the deadlock. The subprocess
//! also isolates the process-global `set_subscriber` / `SHARED_SUBSCRIBER`
//! install from the rest of the suite.
//!
//! RED on the pre-fix tree (closure runs under the lock): the child wedges in
//! `with_current_subscriber`; the parent times out and panics.
//! GREEN post-fix (closure runs on a snapshot after the lock is released): the
//! child records the emitted trace and exits 0.
//!
//! The timeout is a DEADLOCK GUARD, not a perf assertion — GREEN exits in
//! well under a second; only a genuine hang consumes it.
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken to an in-process call
//! (that would hang this binary on a regression). Run named:
//! `cargo nextest run -p openapp-devtools --features devtools \
//!    -E 'test(behav_w7_subscriber_mutex_no_deadlock::)'`

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use openapp_devtools::{install_devtools_with, with_current_subscriber, DevToolsConfig};
use openapp_trace::{Field, FieldValue, Trace};

/// Marker env var switching this test between PARENT (spawn + watch) and CHILD
/// (do the emit-inside-closure) roles.
const CHILD_ENV: &str = "OPENAPP_W7_A5_16_CHILD";

/// The libtest `--exact` filter that re-runs THIS test in the child.
const TEST_NAME: &str = "behav_w7_subscriber_mutex_no_deadlock::emit_trace_inside_closure_returns";

/// Generous deadlock guard. A non-deadlocked child returns in milliseconds;
/// this bound only ever elapses on a genuine hang.
const TIMEOUT: Duration = Duration::from_secs(20);

#[test]
fn emit_trace_inside_closure_returns() {
    if std::env::var(CHILD_ENV).as_deref() == Ok("1") {
        run_child(); // installs the shim, emits inside the closure, exits 0 (or hangs pre-fix)
    }

    // ── PARENT ─────────────────────────────────────────────────────────────
    let exe = std::env::current_exe().expect("current_exe lookup");
    let mut child = Command::new(&exe)
        .args([TEST_NAME, "--exact", "--test-threads=1"])
        .env(CHILD_ENV, "1")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn re-exec child test process");

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                assert!(
                    status.success(),
                    "child (emit-inside-closure) exited unsuccessfully ({status:?}) — the \
                     closure did not complete cleanly; the shim install or return value failed"
                );
                return; // GREEN: closure returned without deadlock
            }
            Ok(None) => {
                if start.elapsed() > TIMEOUT {
                    // Our own child (recorded handle) — killing it is allowed.
                    let _ = child.kill();
                    let _ = child.wait();
                    panic!(
                        "DEADLOCK (A5-16): with_current_subscriber held the shared subscriber \
                         mutex while running its closure; a trace emitted inside the closure \
                         re-locked the same mutex via ForwardingShim and hung. Child did not \
                         return within {TIMEOUT:?}."
                    );
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => panic!("try_wait on child failed: {e}"),
        }
    }
}

/// CHILD role: install the forwarding shim, then emit a trace from INSIDE the
/// `with_current_subscriber` closure and exit 0. Never returns (either exits or,
/// on the pre-fix tree, deadlocks).
fn run_child() -> ! {
    // Installing DevTools puts the `ForwardingShim` into the trace slot and the
    // shared `Mutex<DevToolsSubscriber>` behind `SHARED_SUBSCRIBER`, so an
    // emitted trace routes back through the shim and re-locks that same mutex.
    install_devtools_with(DevToolsConfig::default());

    let out = with_current_subscriber(|_sub| {
        // Emit through the trace dispatch path from INSIDE the closure. Pre-fix,
        // the mutex is still held here; dispatch -> ForwardingShim::on_trace ->
        // lock() on the SAME non-reentrant mutex deadlocks the thread. Post-fix,
        // the closure runs against a snapshot on a released lock, so this records
        // and returns.
        let fields: [Field<'_>; 1] = [("probe", FieldValue::U64(1))];
        openapp_trace::__dispatch(Trace::Event {
            name: "w7::probe_inside_closure",
            parent: None,
            fields: &fields,
            wall_time_ns: 0,
        });
        42_u32
    });

    assert_eq!(
        out,
        Some(42),
        "the closure must run and return; Some(_) confirms the shim was installed and reachable"
    );
    std::process::exit(0);
}
