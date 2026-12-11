//! `LogBridgeSubscriber` — a built-in [`Subscriber`] that converts each
//! [`Trace`] into a `log::Record!`.
//!
//! Users who have already wired the [`log`] crate get textual structured
//! output for free: install this subscriber via
//! [`set_subscriber`][crate::set_subscriber] and every emitted span/event
//! lands on the `log` facade. Cost: ~100ns per event — paid
//! ONLY inside [`on_trace`][LogBridgeSubscriber::on_trace], i.e. only when the
//! bridge IS the installed subscriber. When no subscriber (or a non-bridge
//! subscriber) is installed, no bridge code and no `log` code runs, so the
//! ~3ns no-subscriber emit budget is untouched by construction.
//!
//! # Field encoding
//!
//! The workspace `log` pin is `default-features = false, features = ["std"]`,
//! which excludes the `kv` (key-values) feature. So fields are rendered into
//! the record **message** as space-separated `key=value` pairs rather than as
//! `log` KV metadata. Value forms mirror the `OwnedFieldValue` capture
//! contract in `test_subscriber.rs`: strings verbatim, numerics as numbers,
//! and the `Debug` variant via `format!("{:?}", v)`.
//!
//! # Level / target mapping
//!
//! The bridge converts each `Trace` to a `log::Record!` but no
//! level/target policy table is fixed, so the mapping here is a documented default and
//! is NOT a stable contract:
//!
//! - **target** ← the span/event `name` (the trace wire identity), so a
//!   downstream `log` filter can select by trace name. `SpanExit` carries no
//!   name, so it targets the fixed `"span::exit"`.
//! - **level** ← deterministic by variant: `Event` → [`Level::Debug`];
//!   `SpanEnter` / `SpanExit` → [`Level::Trace`].

#[cfg(test)]
use crate::field::FieldValue;
use crate::subscriber::Subscriber;
use crate::trace::Trace;

/// Built-in [`Subscriber`] that converts each [`Trace`] into a `log::Record!`
/// on the [`log`] facade.
///
/// Install it like any other subscriber:
///
/// ```standalone_crate
/// use openapp_trace::{set_subscriber, LogBridgeSubscriber};
///
/// let _prev = set_subscriber(Box::new(LogBridgeSubscriber::new()));
/// // emitted traces now land on the `log` facade as `log::Record`s.
/// ```
#[derive(Debug, Default, Clone, Copy)]
pub struct LogBridgeSubscriber {
    // Zero-field: the default level/target mapping is fixed (see module docs).
    // A configurable level floor / target prefix is intentionally out of scope
    // (the ~30-LOC budget + the "no spec'd policy table" non-goal in the card).
    _private: (),
}

impl LogBridgeSubscriber {
    /// Construct a bridge with the default level/target mapping.
    #[must_use]
    pub fn new() -> Self {
        Self { _private: () }
    }
}

/// Render the field slice into a space-separated `key=value` message string.
///
/// Mirrors the `OwnedFieldValue` value forms (`test_subscriber.rs`): strings
/// verbatim, numerics as numbers, `Debug` via `{:?}`. Used as the `log`
/// record message because the workspace `log` pin excludes the `kv` feature.
use crate::render_fields::render_fields;

impl Subscriber for LogBridgeSubscriber {
    fn on_trace(&mut self, trace: Trace<'_>) {
        // `Trace` is exhaustive (policy P1): a future variant is a compile
        // error here until the bridge maps it.
        match trace {
            Trace::SpanEnter { name, fields, .. } => {
                let msg = render_fields(fields);
                log::log!(target: name, log::Level::Trace, "{msg}");
            }
            Trace::SpanExit { id, duration_ns } => {
                log::log!(
                    target: "span::exit",
                    log::Level::Trace,
                    "id={id:?} duration_ns={duration_ns}"
                );
            }
            Trace::Event { name, fields, .. } => {
                let msg = render_fields(fields);
                log::log!(target: name, log::Level::Debug, "{msg}");
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/misc_3/lower_crates_l28_log.rs"]
mod lower_crates_l28;
