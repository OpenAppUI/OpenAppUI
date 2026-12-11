//! Span / Event / Subscriber primitive that powers DevTools. Its one run-time
//! dependency is the `log` facade, used only by [`LogBridgeSubscriber`].
//!
//! `openapp-trace` ships the in-house instrumentation primitive used across
//! every other framework crate: a one-method [`Subscriber`] trait, a
//! borrow-form [`Trace`] enum, and a main-thread global subscriber slot. Three emit macros — [`span_enter!`], [`span_exit!`], [`event!`] —
//! let upstream crates instrument hot paths with one atomic-relaxed load +
//! branch when no subscriber is installed.
//!
//! # Quick start
//!
//! ```standalone_crate
//! use openapp_trace::{Subscriber, Trace, set_subscriber};
//!
//! struct PrintSub;
//! impl Subscriber for PrintSub {
//!     fn on_trace(&mut self, _trace: Trace<'_>) {
//!         // ... do something with the trace ...
//!     }
//! }
//!
//! let _prev = set_subscriber(Box::new(PrintSub));
//! openapp_trace::event!("hello", "answer" => 42_i64);
//! ```
//!
//! # `unsafe` audit
//!
//! The crate is `#![deny(unsafe_code)]` with one documented exception: the
//! test-support `test_env` module re-exposes Rust 2024's `unsafe fn`
//! `std::env::set_var` / `remove_var` pair (see its docs). The global
//! subscriber slot is a main-thread `thread_local!` `RefCell` — ordinary
//! ownership, no `unsafe`.
//!
//! # Running the soundness witnesses
//!
//! The two UB-detection witnesses that guard the subscriber slot —
//! `tests/miri_subscriber_dispatch_aliasing.rs` (dispatch aliasing) and
//! `tests/miri_swap_during_dispatch_soundness.rs` (swap-during-dispatch
//! use-after-free) — must run under the [Miri][miri] interpreter to do
//! their job; a normal `cargo test`/`nextest` run executes their bodies
//! but does NOT detect undefined behavior. The canonical gate is the miri
//! leg of `scripts/staff_test.sh --workspace`, which runs exactly:
//!
//! ```text
//! CARGO_TARGET_DIR=<isolated-miri-cache> \
//! MIRIFLAGS="-Zmiri-strict-provenance -Zmiri-tree-borrows" \
//! cargo +nightly miri test -p openapp-trace \
//!     --test miri_subscriber_dispatch_aliasing \
//!     --test miri_swap_during_dispatch_soundness -- --test-threads=1
//! ```
//!
//! The miri cache dir is deliberately separate from the shared workspace
//! `target/`: miri compiles to a different sysroot and would clobber the
//! non-miri artifacts. `scripts/staff_test.sh` refuses to *silently* skip
//! this leg — if nightly miri is absent it prints a prominent warning and
//! fails the gate (`OPENAPP_SKIP_MIRI=1` is a loud, documented override).
//!
//! [miri]: https://github.com/rust-lang/miri
//!
//! # Dependency posture
//!
//! The only runtime dependency is the `log` crate,
//! referenced ONLY from the
//! [`log_bridge`][crate::LogBridgeSubscriber] module — the built-in
//! [`LogBridgeSubscriber`] that converts each [`Trace`] into a `log::Record!`.
//! `log` lives entirely behind the installed-subscriber
//! dispatch, so the ~3ns no-subscriber emit budget is untouched: no
//! hot-path module references it. The `ChromeJsonFileSubscriber`
//! ships from `openapp-devtools`, not here.

#![deny(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

mod clock;
mod fanout;
mod field;
mod log_bridge;
mod macros;
mod perf_subscriber;
mod redact;
mod render_fields;
pub use redact::RedactedFieldValue;
mod span;
mod trace;

mod subscriber;

// A5-23 / trace-deficiency T5: the owned trace records (`TraceKind`,
// `OwnedFieldValue`, `TraceRecord`) are ungated — a subscriber that buffers
// records needs them regardless of the `testing` feature. Keeping them out
// of `test_subscriber` lets `openapp-devtools` depend on `openapp-trace`
// WITHOUT enabling the test-only `testing` feature in a release binary.
mod owned;

#[cfg(feature = "testing")]
mod test_subscriber;

pub use fanout::FanOutSubscriber;
pub use field::{Field, FieldValue};
pub use log_bridge::LogBridgeSubscriber;
pub use perf_subscriber::PerfTraceSubscriber;
pub use span::SpanId;
pub use subscriber::{
    clear_subscriber, current_trace_origin, is_active, off_thread_dropped_traces, set_subscriber,
    take_subscriber_if_current, DevToolsScopeGuard, Subscriber, SubscriberIdentity, TraceOrigin,
    TraceOriginScope,
};
pub use trace::Trace;

// Ungated owned records — see the `mod owned` note above (A5-23).
pub use owned::{OwnedFieldValue, TraceKind, TraceRecord};

#[cfg(feature = "testing")]
pub use test_subscriber::{InstalledTestSubscriber, TestSubscriber};

// ----- macro internals: pub + #[doc(hidden)] -----------------------------
//
// The emit macros expand to fully-qualified `$crate::__name` paths. These
// shims forward to the real implementations in `span.rs`, `clock.rs`, and
// `subscriber.rs`. They are `pub` so macro-expanded code can reach them
// from any consuming crate, and `#[doc(hidden)]` so they don't appear on
// the public API surface.

#[doc(hidden)]
pub use clock::now_ns as __now_ns;

// A3 (card P4.7.3): the documented `wall_time_ns` alias, re-exported
// alongside `__now_ns` for symmetry. Doc-hidden like its sibling.
#[doc(hidden)]
pub use clock::wall_time_ns as __wall_time_ns;

// D-04: place an `Instant` from a record's value on the trace timeline
// (the DevTools Event Log shows such values as session-relative times).
#[doc(hidden)]
pub use clock::__instant_ns;

// P4.15.17 (ruling #16): test-only deterministic clock freeze. A golden
// witness wraps its producer drive in `__freeze_clock_for_test(start, step)`
// so every emitted `wall_time_ns` is byte-identical run-to-run, fixing the
// event_log `[<ns>]` digit-count reflow flake. NO production caller — the
// override is `None` unless a test installs it. Doc-hidden like its siblings.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use clock::{freeze_for_test as __freeze_clock_for_test, TestClockGuard as __TestClockGuard};

// Edition-2024 __test-support seam: the workspace's single sanctioned
// `std::env::set_var` / `remove_var` path for tests (`unsafe fn` pair whose
// rustdoc carries the nextest process-per-test soundness contract). Lives here
// because every env-mutating test crate — `openapp-paint` included — already
// depends on `openapp-trace`; see the module docs.
#[cfg(any(test, feature = "__test-support"))]
pub mod test_env;

#[doc(hidden)]
pub use span::{
    __parent_depth, __truncate_parent_stack, alloc_span_id as __alloc_span_id,
    current_parent as __current_parent, inactive_span_id as __inactive_span_id,
    is_inactive_placeholder as __is_inactive_placeholder,
    pop_parent_with_start as __pop_parent_with_start, push_parent as __push_parent,
};

#[doc(hidden)]
pub use subscriber::dispatch as __dispatch;

// w5-67: the dispatch-entry count the perf witnesses pin emit work with.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use subscriber::take_dispatches_for_test;

// ----- emit macros -------------------------------------------------------

/// Emit a `Trace::SpanEnter` and push the new span onto the thread-local
/// parent stack. Returns the [`SpanId`] of the new span.
///
/// Short-circuits when [`is_active`] is false (no subscriber installed) —
/// in that case the cost is one atomic-relaxed load + branch and the
/// macro returns a placeholder `SpanId` from
/// [`__inactive_span_id`][crate::__inactive_span_id]. The placeholder is
/// minted from a reserved range that real allocations never reach, and
/// the matching `span_exit!` recognizes and drops it — so the
/// placeholder is never observed by a subscriber, even when a
/// subscriber is installed BETWEEN the enter and the exit
/// (install-mid-span; audit-fix 2026-06-10).
///
/// Synthesizes two well-known fields automatically: `("file",
/// FieldValue::Str(file!()))` and `("line", FieldValue::U64(line!()))` —
/// captured at the call site via the standard library's `file!()` /
/// `line!()` macros.
///
/// # Form
///
/// ```ignore
/// let id = span_enter!("frame", "frame_no" => 7_u64);
/// // ... work ...
/// span_exit!(id);
/// ```
///
/// # Doctest — emit one span pair and observe it
///
/// ```standalone_crate
/// use std::sync::atomic::{AtomicUsize, Ordering};
/// use std::sync::Arc;
/// use openapp_trace::{set_subscriber, span_enter, span_exit, Subscriber, Trace};
///
/// // A counting subscriber that bumps separate counters for enter/exit.
/// struct Counts {
///     enters: Arc<AtomicUsize>,
///     exits: Arc<AtomicUsize>,
/// }
/// impl Subscriber for Counts {
///     fn on_trace(&mut self, trace: Trace<'_>) {
///         match trace {
///             Trace::SpanEnter { .. } => { self.enters.fetch_add(1, Ordering::Relaxed); }
///             Trace::SpanExit { .. }  => { self.exits.fetch_add(1, Ordering::Relaxed); }
///             _ => {}
///         }
///     }
/// }
///
/// let enters = Arc::new(AtomicUsize::new(0));
/// let exits = Arc::new(AtomicUsize::new(0));
/// let _prev = set_subscriber(Box::new(Counts {
///     enters: Arc::clone(&enters),
///     exits: Arc::clone(&exits),
/// }));
///
/// let id = span_enter!("doctest::frame", "frame_no" => 7_u64);
/// span_exit!(id);
///
/// assert_eq!(enters.load(Ordering::Relaxed), 1);
/// assert_eq!(exits.load(Ordering::Relaxed), 1);
/// ```
#[cfg(feature = "instrumentation")]
#[macro_export]
macro_rules! span_enter {
    ($name:literal $(, $key:literal => $val:expr)* $(,)?) => {{
        if $crate::is_active() {
            let id = $crate::__alloc_span_id();
            let parent = $crate::__current_parent();
            let now = $crate::__now_ns();
            let fields: &[$crate::Field<'_>] = &[
                ("file", $crate::FieldValue::Str(file!())),
                ("line", $crate::FieldValue::U64(line!() as u64)),
                $( ($key, $crate::FieldValue::from($val)) ),*
            ];
            $crate::__dispatch($crate::Trace::SpanEnter {
                id,
                parent,
                name: $name,
                fields,
                wall_time_ns: now,
            });
            $crate::__push_parent(id, now);
            id
        } else {
            $crate::__inactive_span_id()
        }
    }};
}

/// Emit a `Trace::SpanEnter` (no-op form when the `instrumentation`
/// feature is disabled — returns a placeholder [`SpanId`]).
#[cfg(not(feature = "instrumentation"))]
#[macro_export]
macro_rules! span_enter {
    ($name:literal $(, $key:literal => $val:expr)* $(,)?) => {{
        // Suppress "unused" warnings on the literal name and any user
        // field expressions while keeping the macro as close to a
        // total no-op as possible.
        let _ = $name;
        $( let _ = &$val; )*
        $crate::__inactive_span_id()
    }};
}

/// Emit a `Trace::SpanExit` and pop the matching span from the thread-
/// local parent stack. Computes the duration via the monotonic clock.
///
/// Short-circuits when [`is_active`] is false, AND when `$id` is the
/// inactive placeholder (audit-fix 2026-06-10): a span whose
/// `span_enter!` ran while no subscriber was installed carries the
/// reserved placeholder id, and its exit is dropped outright even if a
/// subscriber has been installed since — the subscriber never saw the
/// matching `SpanEnter`, so dispatching the exit would produce an orphan
/// `SpanExit` with a colliding id and a garbage duration.
///
/// # Doctest — span_exit fires exactly one SpanExit per matching SpanId
///
/// ```standalone_crate
/// use std::sync::atomic::{AtomicUsize, Ordering};
/// use std::sync::{Arc, Mutex};
/// use openapp_trace::{set_subscriber, span_enter, span_exit, SpanId, Subscriber, Trace};
///
/// /// Records the SpanId of every SpanExit it sees.
/// struct ExitRecorder {
///     ids: Arc<Mutex<Vec<SpanId>>>,
/// }
/// impl Subscriber for ExitRecorder {
///     fn on_trace(&mut self, trace: Trace<'_>) {
///         if let Trace::SpanExit { id, .. } = trace {
///             self.ids.lock().expect("lock").push(id);
///         }
///     }
/// }
///
/// let ids = Arc::new(Mutex::new(Vec::new()));
/// let _prev = set_subscriber(Box::new(ExitRecorder { ids: Arc::clone(&ids) }));
///
/// let id = span_enter!("doctest::exit_span");
/// span_exit!(id);
///
/// let got = ids.lock().expect("lock").clone();
/// assert_eq!(got.len(), 1, "exactly one SpanExit must be observed");
/// assert_eq!(got[0], id, "the SpanExit must carry the span_enter's id");
/// # let _ = AtomicUsize::new(0); // silence unused-import on AtomicUsize
/// ```
#[cfg(feature = "instrumentation")]
#[macro_export]
macro_rules! span_exit {
    ($id:expr) => {{
        if $crate::is_active() {
            let id: $crate::SpanId = $id;
            // Skip the reserved inactive placeholder: its enter ran while
            // no subscriber was installed (nothing was pushed, nothing
            // was observed), so there is nothing to pop or dispatch even
            // though a subscriber exists NOW (install-mid-span).
            if !$crate::__is_inactive_placeholder(id) {
                let started_at = $crate::__pop_parent_with_start(id);
                let dur = $crate::__now_ns().saturating_sub(started_at);
                $crate::__dispatch($crate::Trace::SpanExit {
                    id,
                    duration_ns: dur,
                });
            }
        } else {
            // Bind the expression so warning-on-unused-variable doesn't
            // fire at the call site.
            let _: $crate::SpanId = $id;
        }
    }};
}

/// Emit a `Trace::SpanExit` (no-op form when the `instrumentation`
/// feature is disabled).
#[cfg(not(feature = "instrumentation"))]
#[macro_export]
macro_rules! span_exit {
    ($id:expr) => {{
        let _: $crate::SpanId = $id;
    }};
}

/// Emit a one-shot `Trace::Event`. Carries the current parent span (if
/// any) for attribution. Synthesizes `("file", ...)` + `("line", ...)`
/// fields automatically (see [`span_enter!`] for the convention).
///
/// Short-circuits when [`is_active`] is false.
///
/// # Doctest — emit an event and observe its name + auto-synthesized fields
///
/// ```standalone_crate
/// use std::sync::atomic::{AtomicUsize, Ordering};
/// use std::sync::{Arc, Mutex};
/// use openapp_trace::{event, set_subscriber, FieldValue, Subscriber, Trace};
///
/// /// Records the name + field-count of every Event it sees.
/// struct EventRecorder {
///     events: Arc<Mutex<Vec<(String, usize, Option<String>)>>>,
/// }
/// impl Subscriber for EventRecorder {
///     fn on_trace(&mut self, trace: Trace<'_>) {
///         if let Trace::Event { name, fields, .. } = trace {
///             // Look for the auto-synthesized "file" field.
///             let file = fields.iter()
///                 .find(|(k, _)| *k == "file")
///                 .and_then(|(_, v)| if let FieldValue::Str(s) = v { Some((*s).to_string()) } else { None });
///             self.events.lock().expect("lock")
///                 .push((name.to_string(), fields.len(), file));
///         }
///     }
/// }
///
/// let events = Arc::new(Mutex::new(Vec::new()));
/// let _prev = set_subscriber(Box::new(EventRecorder {
///     events: Arc::clone(&events),
/// }));
///
/// event!("doctest::ev", "answer" => 42_i64);
///
/// let got = events.lock().expect("lock").clone();
/// assert_eq!(got.len(), 1);
/// assert_eq!(got[0].0, "doctest::ev");
/// // 2 auto-synthesized fields (file, line) + 1 user field (answer) = 3.
/// assert_eq!(got[0].1, 3);
/// // The "file" field, if present, MUST contain a string with .rs in it
/// // (the file!() macro resolves to the source path at expansion).
/// assert!(got[0].2.as_deref().map(|s| s.contains(".rs")).unwrap_or(false),
///         "auto-synthesized 'file' field must contain a .rs path, got {:?}", got[0].2);
/// # let _ = AtomicUsize::new(0); // silence unused-import
/// ```
#[cfg(feature = "instrumentation")]
#[macro_export]
macro_rules! event {
    ($name:literal $(, $key:literal => $val:expr)* $(,)?) => {{
        if $crate::is_active() {
            let parent = $crate::__current_parent();
            let now = $crate::__now_ns();
            let fields: &[$crate::Field<'_>] = &[
                ("file", $crate::FieldValue::Str(file!())),
                ("line", $crate::FieldValue::U64(line!() as u64)),
                $( ($key, $crate::FieldValue::from($val)) ),*
            ];
            $crate::__dispatch($crate::Trace::Event {
                name: $name,
                parent,
                fields,
                wall_time_ns: now,
            });
        } else {
            $( let _ = &$val; )*
        }
    }};
}

/// Emit a one-shot `Trace::Event` (no-op form when the `instrumentation`
/// feature is disabled).
#[cfg(not(feature = "instrumentation"))]
#[macro_export]
macro_rules! event {
    ($name:literal $(, $key:literal => $val:expr)* $(,)?) => {{
        let _ = $name;
        $( let _ = &$val; )*
    }};
}

/// Emit a one-shot `Trace::Event` whose synthesized `("file", ...)` +
/// `("line", ...)` fields are taken from a **caller-supplied
/// [`core::panic::Location`]** rather than from `file!()` / `line!()` at the
/// expansion site.
///
/// This is the caller-aware sibling of [`event!`]. A `#[track_caller]`
/// function emits through this macro after reading
/// `core::panic::Location::caller()`, so the `file`/`line` carried in the
/// event resolve to the **application code that called the function**, not
/// to the source line where this macro expands. `openapp_signals::Signal::set` uses it
/// so the Signal Backtrace pane renders the
/// site that wrote the signal ("who keeps writing this") instead of
/// `signal.rs`.
///
/// Exactly **one** `file`/`line` pair is emitted (the caller's) — unlike
/// passing override fields after [`event!`]'s auto-synthesized pair, which
/// would leave both in the field slice. The budget short-circuit is
/// identical to [`event!`]: when [`is_active`] is false the entire body is
/// skipped (one atomic-relaxed load + branch) and every `$val` expression
/// is bound under the `else` arm so no Debug formatting / capture runs.
///
/// # Form
///
/// ```ignore
/// let loc = core::panic::Location::caller(); // inside a #[track_caller] fn
/// event_at!(loc, "signal::set", "signal" => id);
/// ```
///
/// # Doctest — the emitted `file`/`line` resolve to the CALLER, exactly once
///
/// This doctest is attached to the `#[cfg(feature = "instrumentation")]`
/// macro item, so — like the [`span_enter!`] / [`span_exit!`] / [`event!`]
/// doctests — it is only compiled (and only runnable) in the default
/// instrumentation-on config; under `--no-default-features` the item, and
/// therefore this doctest, does not exist. No `cfg!(...)` branch is needed
/// in the body: when this code compiles, instrumentation is on and the emit
/// genuinely dispatches. (Verified: `cargo test --doc` reports this in the
/// default tally and zero macro doctests under `--no-default-features`.)
///
/// ```standalone_crate
/// use std::sync::{Arc, Mutex};
/// use openapp_trace::{event_at, set_subscriber, FieldValue, Subscriber, Trace};
///
/// /// Records each Event's (name, file, line, file_count, line_count). The
/// /// two counts re-derive the "exactly one pair" contract straight from the
/// /// raw field slice — a band-aid that synthesized TWO file/line pairs (e.g.
/// /// the caller's plus a stray `file!()`/`line!()`) would push a count of 2
/// /// and fail the assertions below.
/// struct LocRecorder {
///     seen: Arc<Mutex<Vec<(String, Option<String>, Option<u64>, usize, usize)>>>,
/// }
/// impl Subscriber for LocRecorder {
///     fn on_trace(&mut self, trace: Trace<'_>) {
///         if let Trace::Event { name, fields, .. } = trace {
///             let file = fields.iter()
///                 .find(|(k, _)| *k == "file")
///                 .and_then(|(_, v)| if let FieldValue::Str(s) = v { Some((*s).to_string()) } else { None });
///             let line = fields.iter()
///                 .find(|(k, _)| *k == "line")
///                 .and_then(|(_, v)| if let FieldValue::U64(n) = v { Some(*n) } else { None });
///             let file_count = fields.iter().filter(|(k, _)| *k == "file").count();
///             let line_count = fields.iter().filter(|(k, _)| *k == "line").count();
///             self.seen.lock().expect("lock").push((name.to_string(), file, line, file_count, line_count));
///         }
///     }
/// }
///
/// // A #[track_caller] helper: it reads its OWN caller's Location and emits
/// // through event_at!. The file/line carried in the event must therefore
/// // resolve to wherever `emit_from_caller` is CALLED, not to this fn body.
/// // It returns the caller Location so the test can compare against it.
/// #[track_caller]
/// fn emit_from_caller() -> &'static core::panic::Location<'static> {
///     let loc = core::panic::Location::caller();
///     event_at!(loc, "doctest::event_at", "k" => 1_i64);
///     loc
/// }
///
/// let seen = Arc::new(Mutex::new(Vec::new()));
/// let _prev = set_subscriber(Box::new(LocRecorder { seen: Arc::clone(&seen) }));
///
/// let caller_loc = emit_from_caller(); // <- THIS line's file/line is what the event must carry
///
/// let got = seen.lock().expect("lock").clone();
/// assert_eq!(got.len(), 1, "exactly one event must be observed");
/// let (name, file, line, file_count, line_count) = &got[0];
/// assert_eq!(name, "doctest::event_at");
/// // The synthesized `file` MUST equal the CALLER's Location.file(), not this
/// // macro's expansion site — that is the entire point of event_at!.
/// assert_eq!(file.as_deref(), Some(caller_loc.file()),
///            "event_at! must carry the caller's file, got {file:?}");
/// assert_eq!(*line, Some(u64::from(caller_loc.line())),
///            "event_at! must carry the caller's line as u64, got {line:?}");
/// // The documented exactly-ONE contract (lib.rs:389-395): event_at!
/// // synthesizes a SINGLE file/line pair, never two. Counted from the raw
/// // field slice inside the subscriber, not inferred from a .find().
/// assert_eq!(*file_count, 1, "exactly one `file` field must be present, got {file_count}");
/// assert_eq!(*line_count, 1, "exactly one `line` field must be present, got {line_count}");
/// ```
#[cfg(feature = "instrumentation")]
#[macro_export]
macro_rules! event_at {
    ($loc:expr, $name:literal $(, $key:literal => $val:expr)* $(,)?) => {{
        if $crate::is_active() {
            let __loc: &::core::panic::Location<'_> = $loc;
            let parent = $crate::__current_parent();
            let now = $crate::__now_ns();
            let fields: &[$crate::Field<'_>] = &[
                ("file", $crate::FieldValue::Str(__loc.file())),
                ("line", $crate::FieldValue::U64(__loc.line() as u64)),
                $( ($key, $crate::FieldValue::from($val)) ),*
            ];
            $crate::__dispatch($crate::Trace::Event {
                name: $name,
                parent,
                fields,
                wall_time_ns: now,
            });
        } else {
            let _: &::core::panic::Location<'_> = $loc;
            $( let _ = &$val; )*
        }
    }};
}

/// Emit a caller-aware one-shot `Trace::Event` (no-op form when the
/// `instrumentation` feature is disabled).
#[cfg(not(feature = "instrumentation"))]
#[macro_export]
macro_rules! event_at {
    ($loc:expr, $name:literal $(, $key:literal => $val:expr)* $(,)?) => {{
        let _: &::core::panic::Location<'_> = $loc;
        let _ = $name;
        $( let _ = &$val; )*
    }};
}

/// Std-only test-reset declarations every reset-owning crate fills (audit A1);
/// workspace-only and outside semver (P10).
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
#[path = "test_reset.rs"]
pub mod __test_reset;

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub fn __test_resets() -> crate::__test_reset::Declarations {
    crate::__test_reset::declarations(|registry| {
        subscriber::register_resets(registry)?;
        Ok(())
    })
}
