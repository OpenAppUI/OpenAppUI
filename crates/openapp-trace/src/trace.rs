//! The `Trace<'a>` enum — the unit of work the dispatcher hands subscribers.
//!
//! Marked `#[non_exhaustive]` so a new variant does not break
//! subscribers.

use crate::field::Field;
use crate::span::SpanId;

/// A single trace event. Subscribers receive these via
/// [`crate::Subscriber::on_trace`].
///
/// Exhaustive (policy P1): a variant a future 0.x release adds is a compile
/// error in every subscriber's match, never a silent wildcard arm.
///
/// `Copy` (every field is `Copy` — ids, a `&'static str` name, a borrowed
/// `&[Field]` slice, and `u64` timestamps): the dispatcher hands the same event
/// to one subscriber by move today, and a [`crate::FanOutSubscriber`] hands it
/// to several by copy. Copying a `Trace` does NOT copy the borrowed field data —
/// the slice reference is shared, exactly as the single-subscriber path already
/// relies on (a subscriber that retains a value still copies it at capture).
#[derive(Clone, Copy)]
pub enum Trace<'a> {
    /// Emitted when a span begins. The dispatcher pushes this onto the
    /// thread-local parent stack so subsequent emits attribute against it.
    SpanEnter {
        /// Unique id of this span.
        id: SpanId,
        /// Parent span on the current thread, if any.
        parent: Option<SpanId>,
        /// Static span name. Tests grep against this verbatim.
        name: &'static str,
        /// Borrowed field slice. The slice lives on the emitter's stack;
        /// subscribers that retain it must copy.
        fields: &'a [Field<'a>],
        /// Wall clock at span entry, in nanoseconds since process start.
        wall_time_ns: u64,
    },
    /// Emitted when a span ends. Carries the duration so subscribers
    /// don't need to track start times.
    SpanExit {
        /// Id of the span being closed (matches the `SpanEnter` that
        /// opened it).
        id: SpanId,
        /// Span duration in nanoseconds.
        duration_ns: u64,
    },
    /// One-shot event with no enter/exit pair.
    Event {
        /// Static event name.
        name: &'static str,
        /// Parent span on the current thread, if any.
        parent: Option<SpanId>,
        /// Borrowed field slice. The slice lives on the emitter's stack;
        /// subscribers that retain it must copy.
        fields: &'a [Field<'a>],
        /// Wall clock at event emission, in nanoseconds since process
        /// start.
        wall_time_ns: u64,
    },
}
