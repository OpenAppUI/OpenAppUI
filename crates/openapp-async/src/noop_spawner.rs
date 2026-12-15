//! The `noop_spawner()` reference impl — for tests + headless (no-async) apps.
//!
//! A DUMB 2-method `Arc<dyn Spawner>` adapter (no panic-catching, no `Location`,
//! no posting — those are the free-fn / `catch_unwind` layer):
//!
//! - [`NoopSpawner::spawn_local`] **panics** — it cannot drive a `!Send` future
//!   without a real executor; it does NOT silently drop the
//!   future on the floor.
//! - [`NoopSpawner::spawn_blocking`] runs the closure **synchronously on the
//!   caller thread** (no thread hop).
//!
//! This is the one reference impl with explicit documented semantics that needs
//! no running runtime to verify — its contract is pinned by the witness
//! `tests/seam_noop_spawner_panics_and_runs_sync.rs`.

use crate::{LocalBoxFuture, Spawner};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The no-op / synchronous reference `Spawner` (see the module docs).
struct NoopSpawner;

/// One-shot (process-global) diagnostic for the silent-footgun class:
/// [`NoopSpawner::spawn_blocking`] runs the closure **inline on the calling
/// thread**, so an app that offloads long-running I/O through
/// [`spawn_blocking`](crate::spawn_blocking) without a real executor installed
/// gets NO concurrency — the work runs synchronously and, on the UI thread,
/// freezes the window for its full duration. There is no panic and no other
/// signal, so the failure is invisible; this prints once (naming the remedy) so
/// it is not.
///
/// Deliberately an `eprintln!`, NOT an `openapp_trace::event!`: a trace event is
/// only visible if the app has wired a printing subscriber (a plain `cargo run`
/// has not), and `openapp-trace`'s dispatch asserts the main thread — a
/// diagnostic must never be able to turn into a panic. `eprintln!` is visible
/// from any thread with no subscriber setup and no coupling.
fn warn_spawn_blocking_ran_inline() {
    static WARNED: AtomicBool = AtomicBool::new(false);
    // `swap` returns the PRIOR value: `false` on the first call (we warn), `true`
    // thereafter (we're silent). Relaxed is sufficient — this is a best-effort
    // "at least once, at most a small number of times under a race" diagnostic,
    // not a synchronization edge.
    if WARNED.swap(true, Ordering::Relaxed) {
        return;
    }
    eprintln!(
        "[openapp] async: `spawn_blocking` ran the closure INLINE on the calling thread \
         because the installed Spawner is the no-op/synchronous reference — no async \
         runtime is installed. The work is NOT concurrent; long-running work blocks this \
         thread (on the UI thread, that freezes the window for its whole duration). \
         Install a real executor: enable the `async-tokio` feature of the `openapp` \
         umbrella (or `openapp-async`'s `tokio`/`smol` feature), or install one \
         explicitly with `WidgetApp::with_spawner` / `openapp_async::install_spawner`. \
         (This warning is shown once per process.)"
    );
}

impl Spawner for NoopSpawner {
    fn supports_local_tasks(&self) -> bool {
        false
    }
    fn spawn_local(&self, _fut: LocalBoxFuture<'static, ()>) {
        // No executor exists to drive a !Send future. Per ARCH §13.2
        // "Reference implementations shipped" this PANICS
        // rather than silently dropping the future on the floor — a dropped
        // future would never run, masking the missing-spawner programming error.
        panic!("noop_spawner cannot drive a !Send future; enable openapp async-tokio or async-smol, or install a real spawner");
    }

    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>) {
        // ARCH §13.2 "Reference implementations shipped": run SYNCHRONOUSLY on
        // the caller thread (no thread hop). The
        // closure has flipped its effect BEFORE this method returns, on the
        // caller's ThreadId — the band-aid-immune observable the witness reads.
        //
        // Warn ONCE first: this synchronous-inline behaviour is the sanctioned
        // no-async fallback, but it fails silently for apps that expected
        // off-thread execution (see `warn_spawn_blocking_ran_inline`). The warn
        // precedes `work()` so the diagnostic reaches stderr even if `work`
        // itself blocks for a long time (the very symptom being explained).
        warn_spawn_blocking_ran_inline();
        work();
    }
}

/// A reference [`Spawner`] for tests + headless apps that don't use async.
///
/// `spawn_local` **panics** (it cannot drive a `!Send` future without a real
/// executor); `spawn_blocking` runs the closure
/// **synchronously on the caller thread** (no thread hop). Always compiled (it
/// needs no `tokio`/`smol` feature).
pub fn noop_spawner() -> Arc<dyn Spawner> {
    Arc::new(NoopSpawner)
}
