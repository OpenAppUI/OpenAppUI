//! The `Spawner` runtime-HANDLE seam and its main-thread-only `thread_local!`
//! slot.
//!
//! `Spawner` answers *"given this future/closure, where does it run?"*. It is
//! resolved **only on the main thread** — the installed `Arc<dyn Spawner>` lives
//! in a `thread_local!`, so the trait carries **no `Send + Sync`** bound. The
//! deliberate compile-contrast is `MainThreadProxy` (a `Send + Sync` concrete
//! type stored in a process-global `OnceLock`; see [`crate::main_thread`]).

use std::cell::RefCell;
use std::sync::{Arc, OnceLock};
use std::thread::{self, ThreadId};

/// Runtime-HANDLE seam: *"given this future/closure, where does it run?"*.
///
/// Resolved **only on the main thread** (the installed `Arc` lives in a
/// `thread_local!`), so it carries **no `Send`/`Sync`** bound — the trait
/// object never crosses a thread. Two required spawning methods, plus a
/// local-task capability query:
///
/// - [`spawn_local`](Spawner::spawn_local) takes a **non-Send** boxed future
///   (a `!Send` future that runs on the main thread);
/// - [`spawn_blocking`](Spawner::spawn_blocking) takes a `Send` closure — the
///   `Send` is on the **argument** (the closure that crosses to a worker
///   thread), **not** on `Self`.
///
/// Bringing worker results home is **not** a `Spawner` capability — that is the
/// `Send + Sync` [`MainThreadProxy`](crate::MainThreadProxy)'s job.
///
/// The trait is object-safe (both methods take `&self`) so the framework can
/// install an `Arc<dyn Spawner>`.
///
/// User-implementable: implement both `spawn_local` and `spawn_blocking`.
pub trait Spawner: 'static {
    /// Whether this executor can drive local futures. Synchronous/headless
    /// adapters override this to let consumers choose an explicit fallback.
    fn supports_local_tasks(&self) -> bool {
        true
    }

    /// Spawn a `!Send` future that runs on the main thread.
    fn spawn_local(&self, fut: crate::LocalBoxFuture<'static, ()>);

    /// Spawn a `Send` closure on a worker thread. The `Send` bound is on the
    /// **argument**, not on `Self`.
    fn spawn_blocking(&self, work: Box<dyn FnOnce() + Send + 'static>);
}

// One process runtime thread is bound, as the trace slot binds its own.
static RUNTIME_THREAD: OnceLock<ThreadId> = OnceLock::new();

fn assert_runtime_thread() {
    let current = thread::current().id();
    let owner = *RUNTIME_THREAD.get_or_init(|| current);
    assert_eq!(
        current, owner,
        "openapp-async: Spawner access must be on the runtime thread"
    );
}

thread_local! {
    static SPAWNER: RefCell<Option<Arc<dyn Spawner>>> = const { RefCell::new(None) };
}

/// Resolve on the runtime thread, releasing the registry borrow before user code.
pub(crate) fn with_spawner<R>(f: impl FnOnce(&Arc<dyn Spawner>) -> R) -> R {
    assert_runtime_thread();
    f(&current_spawner())
}

/// The installed spawner, outside [`with_spawner`]'s generic body (tests/misc_12/conf_tls_outside_hot_patches.rs).
#[cfg_attr(debug_assertions, inline(never))]
fn current_spawner() -> Arc<dyn Spawner> {
    SPAWNER.with(|slot| {
        slot.borrow()
            .as_ref()
            .expect("install_spawner not called")
            .clone()
    })
}

/// Both public install variants pass this one unconditional affinity check.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn install_spawner_slot(spawner: Arc<dyn Spawner>) {
    assert_runtime_thread();
    SPAWNER.with(|slot| *slot.borrow_mut() = Some(spawner));
}

/// Non-panicking probe: is a [`Spawner`] present in THIS thread's slot?
///
/// A pure `is_some` on the `thread_local!` slot — it never dereferences the
/// stored `Arc` (so it skips the runtime-thread dereference guard) and never
/// panics on an empty slot. Backs the public [`crate::spawner_installed`] free
/// fn.
#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn is_installed() -> bool {
    SPAWNER.with(|slot| slot.borrow().is_some())
}

#[cfg_attr(debug_assertions, inline(never))]
pub(crate) fn supports_local_tasks() -> bool {
    // Release the registry borrow before calling an application-owned adapter,
    // just as with_spawner does. A capability callback may replace the adapter.
    let Some(spawner) = SPAWNER.with(|slot| slot.borrow().clone()) else {
        return false;
    };
    assert_runtime_thread();
    spawner.supports_local_tasks()
}
