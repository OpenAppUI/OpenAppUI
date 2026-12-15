//! audit-2026-09 A5-13 WITNESS — a caught panic is OBSERVABLE via the `log`
//! facade, without a trace subscriber installed.
//!
//! TWO SILENT-SWALLOW gaps the fix closes:
//!   A. `main_thread_post` job panic — the drain's per-job `catch_unwind`
//!      ISOLATES a panicking posted closure, but pre-fix it was swallowed with
//!      NO diagnostic at all (`main_thread.rs::drain` did `let _ = catch_unwind`).
//!      The fix makes `main_thread_post` `#[track_caller]` and LOG the panic —
//!      naming the POST site — before re-raising into the drain's isolator.
//!   B. `spawn_local` / `spawn_blocking` panic — the caught panic emits an
//!      `async::panic` TRACE event, but with NO trace subscriber installed that
//!      event is dropped and the panic is invisible. The fix emits a
//!      `log::error!` alongside (`panic.rs::emit_async_panic`) so it is
//!      observable via the `log` facade regardless of the trace stream.
//!
//! Band-aid-immune observable (AP#15): a real capturing `log::Log` records every
//! emitted line into a shared buffer; the assertions inspect the actual captured
//! text (the panic message + the source location), NOT a return value or a flag
//! production code flips. NO trace subscriber is installed in EITHER test, so the
//! only way the panic reaches the buffer is the new `log::error!` calls.
//!
//! AP#18 revert-replay:
//!   A — drop the log+reraise wrapper in `main_thread_post` → the job panic is
//!       silently isolated by the drain, the buffer has no matching line → RED.
//!   B — drop the `log::error!` in `emit_async_panic` → the spawn panic surfaces
//!       only on the (unsubscribed) trace stream, the buffer is empty → RED.
//!
//! SINGLE TEST PER PROCESS: `install_spawner*` pins a process-global proxy and
//! the capturing logger is a process-global `log` sink; nextest's
//! process-per-test isolation keeps each `#[test]` clean. Under libtest run with
//! `--test-threads=1`.

use openapp_async::{
    drain_main_thread_queue, install_spawner, main_thread_post, spawn_blocking, LocalBoxFuture,
    Spawner,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, Once};

// ─── capturing logger ────────────────────────────────────────────────────
static CAPTURED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static INSTALL: Once = Once::new();

struct CapturingLogger;
impl log::Log for CapturingLogger {
    fn enabled(&self, _m: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        if record.level() <= log::Level::Error {
            CAPTURED.lock().unwrap().push(format!("{}", record.args()));
        }
    }
    fn flush(&self) {}
}

/// Install the capturing logger once per process and clear the buffer for this
/// test. `set_boxed_logger` succeeds at most once per process; `.ok()` tolerates
/// a logger some other dependency may have installed first (the assertions then
/// simply find no captured line and the test would fail loudly rather than
/// silently pass — but under nextest process isolation this install wins).
fn install_and_reset_capture() {
    INSTALL.call_once(|| {
        let _ = log::set_boxed_logger(Box::new(CapturingLogger));
        log::set_max_level(log::LevelFilter::Error);
    });
    CAPTURED.lock().unwrap().clear();
}

fn captured() -> Vec<String> {
    CAPTURED.lock().unwrap().clone()
}

/// A `Spawner` whose `spawn_blocking` runs the closure INLINE (synchronously on
/// the caller). Enough to drive `panic.rs::wrap_closure`'s catch → marshal →
/// `main_thread_post` path without a real worker thread.
struct SyncSpawner;
impl Spawner for SyncSpawner {
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        unreachable!("A5-13 diagnostics witness never spawns a future");
    }
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        work();
    }
}

// ─── Arm A — main-thread job panic is LOGGED (naming the post site) ───────
#[test]
fn main_thread_post_panic_is_logged_not_silently_swallowed() {
    install_and_reset_capture();
    install_spawner(std::sync::Arc::new(SyncSpawner));

    // A liveness marker proving the runtime survived the isolated panic.
    static SURVIVED: AtomicBool = AtomicBool::new(false);

    main_thread_post(|| panic!("boom-in-a-main-thread-job"));
    main_thread_post(|| SURVIVED.store(true, Ordering::SeqCst));

    // The drain isolates the panicking job (it must NOT unwind out of drain).
    let drained = std::panic::catch_unwind(drain_main_thread_queue);
    assert!(
        drained.is_ok(),
        "the drain must still isolate the panicking job (catch_unwind per job)"
    );
    assert!(
        SURVIVED.load(Ordering::SeqCst),
        "the job posted AFTER the panicker must still run — isolation preserved"
    );

    // THE NEW DIAGNOSTIC: the swallow is no longer silent. A captured error line
    // names the post site (THIS file, via `#[track_caller]`) and the payload.
    let lines = captured();
    assert!(
        lines.iter().any(|l| {
            l.contains("main-thread job")
                && l.contains("boom-in-a-main-thread-job")
                && l.contains(file!())
        }),
        "A5-13(A): a panicking main-thread job must be LOGGED (post site + \
         payload), not silently swallowed. Captured: {lines:?}"
    );
}

// ─── Arm B — spawn panic is observable via `log` with NO trace subscriber ─
#[test]
fn spawn_blocking_panic_is_logged_without_trace_subscriber() {
    install_and_reset_capture();
    install_spawner(std::sync::Arc::new(SyncSpawner));

    // NO trace subscriber is installed. The spawn panic's `async::panic` trace
    // event is therefore dropped; the ONLY surviving diagnostic is the new
    // `log::error!` in `emit_async_panic`.
    let spawn_line = line!() + 1;
    spawn_blocking(|| panic!("boom-in-spawn-blocking"));

    // Run the marshaled `emit_async_panic` (posted home) on this thread.
    drain_main_thread_queue();

    let lines = captured();
    assert!(
        lines.iter().any(|l| {
            l.contains("spawned task")
                && l.contains("boom-in-spawn-blocking")
                && l.contains(file!())
        }),
        "A5-13(B): a caught spawn_blocking panic must be observable via `log` \
         even with no trace subscriber. Captured: {lines:?}"
    );
    // Sanity: the logged location is the USER spawn site in THIS file.
    assert!(
        lines.iter().any(|l| l.contains(&format!(":{spawn_line}:"))),
        "the logged spawn location must be the spawn_blocking call site \
         (line {spawn_line}). Captured: {lines:?}"
    );
}
