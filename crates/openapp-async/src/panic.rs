//! Panic isolation: `catch_unwind` wrappers + payload classify + the
//! `async::panic` emit on the main thread + the monotonic task id.
//!
//! This is the **free-fn layer** that makes the
//! `#[track_caller]` deferring shims load-bearing. The `Spawner` impls stay
//! DUMB (no panic-catching, no `Location`, no posting): the wrapper here runs
//! the user body inside `std::panic::catch_unwind`, and on `Err` marshals the
//! payload + the `Copy`/`&'static` spawn-site `Location` + a monotonic task id
//! home via [`crate::main_thread_post`], where [`emit_async_panic`] classifies
//! the payload and emits the `async::panic` trace event **on the main thread**
//! (the main-thread queue drain).
//!
//! # Redaction coupling (the `async::panic` payload) — load-bearing
//!
//! String panic payloads are emitted as `Str` (NOT `Debug`) precisely so the
//! message passes the trace redactor verbatim: `Str` fields are not
//! content-scanned, whereas a `Debug`-rendered payload IS subject to
//! `debug_rendering_looks_sensitive()` rewriting. Routing panic messages
//! uniformly through `Debug` would let a `"key:"`-like substring be silently
//! rewritten to `"<redacted>"` — an observability regression. So: **string
//! payloads → `Str`; only the opaque `<non-string panic payload>` sentinel →
//! `Debug`** (via the `From<&dyn fmt::Debug>` producer path).

use std::any::Any;
use std::future::Future;
use std::panic::{catch_unwind, AssertUnwindSafe, Location};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};

/// Monotonic spawn id source — disambiguates concurrent tasks in the emitted
/// `async::panic` (`task` field).
static TASK_ID: AtomicU64 = AtomicU64::new(0);

/// Mint the next monotonic task id. `Relaxed` is sufficient: the id only needs
/// to be unique (a single atomic counter), not ordered against other memory.
pub(crate) fn next_task_id() -> u64 {
    TASK_ID.fetch_add(1, Ordering::Relaxed)
}

/// Render a caught panic payload as a `&str` for a diagnostic log line.
///
/// `panic!("msg")` yields a `&'static str`; `panic!("{}", x)` a `String`; a
/// `panic_any(T)` of any other type is opaque and renders as the fixed
/// `<non-string panic payload>` sentinel (the same classification the
/// `async::panic` trace emit uses — see [`emit_async_panic`]). Borrows the
/// payload, so the returned `&str` lives as long as the borrow.
pub(crate) fn panic_payload_str(payload: &(dyn Any + Send)) -> &str {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.as_str()
    } else {
        "<non-string panic payload>"
    }
}

/// Wrap a `!Send` user future so a panic *during any poll* is caught and
/// marshaled home, and the task is dropped (the runtime survives).
///
/// The `catch_unwind` is **inside** [`Future::poll`] (around the inner future's
/// poll), so a panic that occurs *while the future is being driven* — not just
/// at construction — is caught. The inner future is held as a
/// [`crate::LocalBoxFuture`] (`Pin<Box<..>>`), which makes the wrapper `Unpin`
/// and lets us poll without any `unsafe` pin-projection.
///
/// `caller` is the USER's spawn-site `Location` (captured `#[track_caller]` at
/// the free fn BEFORE virtual dispatch — guard (a)); it is `Copy` + `&'static`
/// so it rides the worker→main hop by value into the emitted `spawn.*` fields.
pub(crate) fn wrap_future<F>(
    fut: F,
    caller: &'static Location<'static>,
    task: u64,
) -> impl Future<Output = ()>
where
    F: Future<Output = ()> + 'static,
{
    PanicCaughtFuture {
        inner: Box::pin(fut),
        caller,
        task,
    }
}

/// The wrapper future. `Unpin` (the inner future is `Pin<Box<_>>`), so its
/// `poll` needs no `unsafe`.
struct PanicCaughtFuture {
    inner: crate::LocalBoxFuture<'static, ()>,
    caller: &'static Location<'static>,
    task: u64,
}

impl Future for PanicCaughtFuture {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let caller = self.caller;
        let task = self.task;
        // catch_unwind INSIDE poll — a panic *during* the inner poll is caught
        // here (not merely at construction). `AssertUnwindSafe` is sound: on a
        // caught unwind we drop the (now poisoned) inner future and complete the
        // task; we never observe the inner future's state across the unwind.
        let inner = &mut self.inner;
        match catch_unwind(AssertUnwindSafe(|| inner.as_mut().poll(cx))) {
            Ok(poll) => poll,
            Err(payload) => {
                marshal_panic_home(payload, caller, task);
                // The panic is observable, NOT fatal: the task is dropped and
                // the runtime survives. Complete so the executor releases it.
                Poll::Ready(())
            }
        }
    }
}

/// Wrap a `Send` `spawn_blocking` closure so a panic in it is caught and
/// marshaled home (the worker thread survives; the runtime survives).
///
/// Yields an `FnOnce() + Send` the `Spawner` impl runs on a worker thread; the
/// `catch_unwind` is **inside** that closure, around the user `work`.
pub(crate) fn wrap_closure<F>(
    work: F,
    caller: &'static Location<'static>,
    task: u64,
) -> impl FnOnce() + Send + 'static
where
    F: FnOnce() + Send + 'static,
{
    move || match catch_unwind(AssertUnwindSafe(work)) {
        Ok(()) => {}
        Err(payload) => marshal_panic_home(payload, caller, task),
    }
}

/// Marshal a caught panic home: post [`emit_async_panic`] onto the main-thread
/// FIFO queue via [`crate::main_thread_post`]. The `Location` is a
/// `Copy`/`&'static` handle, so it crosses the worker→main hop by value; the
/// payload (`Box<dyn Any + Send>`) is `Send` so it rides the channel.
///
/// `post` DEFERS — the classify + emit run on the MAIN thread inside
/// [`crate::drain_main_thread_queue`], which satisfies the openapp-trace
/// main-thread emission contract even when the panic was caught on a
/// worker thread.
fn marshal_panic_home(payload: Box<dyn Any + Send>, caller: &'static Location<'static>, task: u64) {
    crate::main_thread_post(move || emit_async_panic(payload, caller, task));
}

/// Classify the caught panic payload and emit the `async::panic` trace event.
///
/// Runs on the MAIN thread (posted via [`crate::main_thread_post`], run at
/// [`crate::drain_main_thread_queue`]). Classification of the
/// `async::panic` payload:
///
/// - a `&str` / `String` payload (the `panic!("msg")` shape) → `Str(msg)`,
///   emitted **verbatim** (NOT content-scanned — the redaction coupling above);
/// - any other (opaque) payload (`panic_any(T)` whose `Box<dyn Any>` is not a
///   string) → the fixed `<non-string panic payload>` sentinel, emitted through
///   the `From<&dyn fmt::Debug>` producer path.
pub(crate) fn emit_async_panic(
    payload: Box<dyn Any + Send>,
    loc: &'static Location<'static>,
    task: u64,
) {
    // A5-13: a caught spawn panic emits `async::panic` on the trace stream, but
    // with NO trace subscriber installed that event is dropped and the panic is
    // invisible. Emit a `log::error!` alongside so the panic is observable via
    // the `log` facade even when nothing is subscribed to the trace stream. The
    // message is the SAME classification the trace event carries below (string
    // payload verbatim, else the opaque sentinel).
    log::error!(
        "openapp-async: spawned task {task} panicked at {}:{}:{}: {}",
        loc.file(),
        loc.line(),
        loc.column(),
        panic_payload_str(&*payload),
    );
    // String payloads → Str (verbatim; NOT content-scanned — §15 redaction
    // coupling). `panic!("..")` produces a `&'static str`; `panic!("{}", x)`
    // produces a `String`. Cover both.
    if let Some(s) = payload.downcast_ref::<&str>() {
        emit_str(s, loc, task);
    } else if let Some(s) = payload.downcast_ref::<String>() {
        emit_str(s.as_str(), loc, task);
    } else {
        // Opaque panic_any → the fixed sentinel via the From<&dyn Debug> path
        // (P5.0.4). A `&str` literal is itself `Debug`, but coercing it to
        // `&dyn fmt::Debug` selects `From<&dyn fmt::Debug>` → `FieldValue::Debug`
        // (a `dyn fmt::Debug` is a DISTINCT concrete type from `str`/`String`,
        // so the string From-impls do NOT shadow it). This is the ONLY field on
        // this path that routes through `Debug`.
        let sentinel: &dyn std::fmt::Debug = &"<non-string panic payload>";
        emit_debug(sentinel, loc, task);
    }
}

/// Emit `async::panic` with a `Str` payload (string panics — verbatim, not
/// content-scanned). Field set of the `async::panic` payload.
fn emit_str(msg: &str, loc: &'static Location<'static>, task: u64) {
    openapp_trace::event!(
        "async::panic",
        "payload"    => msg,                 // Str — passes the redactor verbatim
        "spawn.file" => loc.file(),          // Str — the USER's spawn-site file
        "spawn.line" => loc.line() as u64,   // U64 — the USER's spawn-site line
        "spawn.col"  => loc.column() as u64, // U64 — the USER's spawn-site column
        "task"       => task,                // U64 — monotonic spawn id
    );
}

/// Emit `async::panic` with a `Debug` payload (the opaque sentinel only — the
/// redaction coupling). Identical field set to [`emit_str`], but `payload`
/// routes through the `From<&dyn fmt::Debug>` producer path.
fn emit_debug(payload: &dyn std::fmt::Debug, loc: &'static Location<'static>, task: u64) {
    openapp_trace::event!(
        "async::panic",
        "payload"    => payload,             // Debug — the opaque sentinel ONLY
        "spawn.file" => loc.file(),
        "spawn.line" => loc.line() as u64,
        "spawn.col"  => loc.column() as u64,
        "task"       => task,
    );
}
