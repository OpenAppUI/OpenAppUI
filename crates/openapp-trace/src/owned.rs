//! Ungated owned trace records (`TraceKind`, `OwnedFieldValue`,
//! `TraceRecord`).
//!
//! These are the owned, `'static` forms of the borrowed emission types
//! (`Trace<'_>` / `FieldValue<'_>`). They carry no test-only behaviour — a
//! subscriber that wants to buffer records past the borrow needs them — so
//! they live in an **ungated** module rather than behind the `testing`
//! feature. `openapp-devtools` consumes them in its production (`--features
//! devtools`) build to shape the owned trace it stores; keeping them ungated
//! lets that edge depend on `openapp-trace` WITHOUT enabling the test-only
//! `testing` feature in a release binary.
//!
//! The `from_borrowed` constructors are the one test/subscriber-recording
//! concern here — they walk a live `Trace<'_>` and clone it — so they stay
//! gated behind `testing` (the only in-crate caller is `TestSubscriber`).
//! `openapp-devtools` owns traces via its own `trace_to_owned_record`, so it
//! does not need them.

use crate::span::SpanId;
use crate::TraceOrigin;
#[cfg(feature = "testing")]
use crate::{field::FieldValue, subscriber::current_trace_origin, trace::Trace};

/// Distinguishes `SpanEnter`, `SpanExit`, and `Event` records when stored
/// in the test ring. Consumers use this tag to pair span boundaries separately
/// from standalone events when inspecting the owned trace sequence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TraceKind {
    /// Span entry record.
    SpanEnter,
    /// Span exit record.
    SpanExit,
    /// One-shot event record.
    Event,
}

/// Owned form of `FieldValue<'_>`. Strings are cloned at capture time; the
/// `Debug` variant is rendered via `format!("{:?}", v)` so subscribers
/// retain a representation rather than a dangling reference.
#[derive(Clone, Debug, PartialEq)]
pub enum OwnedFieldValue {
    /// Signed 64-bit integer.
    I64(i64),
    /// Unsigned 64-bit integer.
    U64(u64),
    /// Double-precision floating point.
    F64(f64),
    /// Boolean.
    Bool(bool),
    /// Owned UTF-8 string (copy of the borrowed [`FieldValue::Str`](crate::FieldValue::Str)).
    Str(String),
    /// `format!("{:?}", v)` rendering of the borrowed
    /// [`FieldValue::Debug`](crate::FieldValue::Debug).
    Debug(String),
}

#[cfg(feature = "testing")]
impl OwnedFieldValue {
    fn from_borrowed(v: &FieldValue<'_>) -> Self {
        match v {
            FieldValue::I64(n) => OwnedFieldValue::I64(*n),
            FieldValue::U64(n) => OwnedFieldValue::U64(*n),
            FieldValue::F64(n) => OwnedFieldValue::F64(*n),
            FieldValue::Bool(b) => OwnedFieldValue::Bool(*b),
            FieldValue::Str(s) => OwnedFieldValue::Str((*s).to_string()),
            FieldValue::Debug(d) => OwnedFieldValue::Debug(format!("{d:?}")),
        }
    }
}

/// Owned form of `Trace<'_>`. `String` for the name, `Vec` for fields,
/// `Option<u64>` for duration (only set on `SpanExit`).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct TraceRecord {
    /// Whether this record originated as a `SpanEnter`, `SpanExit`, or
    /// `Event`.
    pub kind: TraceKind,
    /// Span id; populated for `SpanEnter` and `SpanExit`. `Event` carries
    /// its parent in [`Self::parent`] but has no id of its own.
    pub id: Option<SpanId>,
    /// Parent span on the emission thread when the record was captured.
    pub parent: Option<SpanId>,
    /// Owned copy of the static span/event name.
    pub name: String,
    /// Captured fields. Names are owned `String`s (copies of the
    /// `&'static str` keys); values are owned via [`OwnedFieldValue`].
    pub fields: Vec<(String, OwnedFieldValue)>,
    /// Wall-time of capture, in nanoseconds.
    pub wall_time_ns: u64,
    /// Span duration, only populated for `TraceKind::SpanExit`.
    pub duration_ns: Option<u64>,
    /// The window whose frame/dispatch was on the stack
    /// when this record was captured, or [`TraceOrigin::UNATTRIBUTED`] when
    /// emitted outside any [`TraceOriginScope`](crate::TraceOriginScope).
    /// Stamped at capture time from
    /// [`current_trace_origin`](crate::current_trace_origin), so a sink can
    /// attribute a record to its EMITTING window without the instrumentation
    /// name carrying a `window_id`.
    pub origin_window: TraceOrigin,
}

impl TraceRecord {
    /// A record of `kind` named `name`, with no span ids, no fields, zero
    /// times and no origin window; the `with_*` setters fill in the rest.
    pub fn new(kind: TraceKind, name: impl Into<String>) -> Self {
        TraceRecord {
            kind,
            id: None,
            parent: None,
            name: name.into(),
            fields: Vec::new(),
            wall_time_ns: 0,
            duration_ns: None,
            origin_window: TraceOrigin::UNATTRIBUTED,
        }
    }

    /// The span id.
    pub fn with_id(mut self, id: impl Into<Option<SpanId>>) -> Self {
        self.id = id.into();
        self
    }

    /// The parent span.
    pub fn with_parent(mut self, parent: impl Into<Option<SpanId>>) -> Self {
        self.parent = parent.into();
        self
    }

    /// The captured fields.
    pub fn with_fields(mut self, fields: Vec<(String, OwnedFieldValue)>) -> Self {
        self.fields = fields;
        self
    }

    /// The wall time of capture, in nanoseconds.
    pub const fn with_wall_time_ns(mut self, wall_time_ns: u64) -> Self {
        self.wall_time_ns = wall_time_ns;
        self
    }

    /// The span duration, in nanoseconds.
    pub fn with_duration_ns(mut self, duration_ns: impl Into<Option<u64>>) -> Self {
        self.duration_ns = duration_ns.into();
        self
    }

    /// The emitting window ([`TraceOrigin::UNATTRIBUTED`] by default). A
    /// subscriber building a record inside
    /// [`Subscriber::on_trace`](crate::Subscriber::on_trace) passes
    /// [`current_trace_origin`](crate::current_trace_origin)`()`.
    pub const fn with_origin_window(mut self, origin_window: TraceOrigin) -> Self {
        self.origin_window = origin_window;
        self
    }
}

#[cfg(feature = "testing")]
impl TraceRecord {
    pub(crate) fn from_borrowed(trace: &Trace<'_>) -> Self {
        // P4.7c (Option B): stamp the emitting window once, read at capture
        // time. Unattributed when no `TraceOriginScope` is active.
        let origin_window = current_trace_origin();
        match trace {
            Trace::SpanEnter {
                id,
                parent,
                name,
                fields,
                wall_time_ns,
            } => TraceRecord {
                kind: TraceKind::SpanEnter,
                id: Some(*id),
                parent: *parent,
                name: (*name).to_string(),
                fields: fields
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), OwnedFieldValue::from_borrowed(v)))
                    .collect(),
                wall_time_ns: *wall_time_ns,
                duration_ns: None,
                origin_window,
            },
            Trace::SpanExit { id, duration_ns } => TraceRecord {
                kind: TraceKind::SpanExit,
                id: Some(*id),
                parent: None,
                name: String::new(),
                fields: Vec::new(),
                wall_time_ns: 0,
                duration_ns: Some(*duration_ns),
                origin_window,
            },
            Trace::Event {
                name,
                parent,
                fields,
                wall_time_ns,
            } => TraceRecord {
                kind: TraceKind::Event,
                id: None,
                parent: *parent,
                name: (*name).to_string(),
                fields: fields
                    .iter()
                    .map(|(k, v)| ((*k).to_string(), OwnedFieldValue::from_borrowed(v)))
                    .collect(),
                wall_time_ns: *wall_time_ns,
                duration_ns: None,
                origin_window,
            },
        }
    }
}
