//! Emit macros — `span_enter!`, `span_exit!`, `event!` (plus the
//! caller-aware `event_at!`).
//!
//! The canonical `macro_rules!` arms below are the
//! documented emit bodies.
//!
//! ## Default-features form (instrumentation enabled)
//!
//! Each macro short-circuits on `is_active()` — when no subscriber is
//! installed, the cost is one atomic-relaxed load + branch (~3 ns). When a
//! subscriber IS installed, the macro:
//!
//! - allocates a `SpanId` (for `span_enter!`),
//! - looks up the current parent on the thread-local stack,
//! - stamps `wall_time_ns` from the monotonic clock,
//! - builds a stack-allocated `&[Field]` slice with `("file", file!())`
//!   and `("line", line!())` synthesized fields followed by user-supplied
//!   key/value pairs,
//! - dispatches through the global subscriber slot.
//!
//! ## `--no-default-features` form (instrumentation disabled)
//!
//! Without the `instrumentation` feature, every macro expands to a no-op
//! block. `span_enter!` returns `crate::__inactive_span_id()` so the
//! caller's `let id = span_enter!(...)` still binds to a valid `SpanId`;
//! `span_exit!` and `event!` evaluate to `()`. Callers may also use the
//! emit macros without binding the return; both forms compile.
//!
//! ## File / line capture
//!
//! `file!()` and `line!()` resolve
//! to the call-site (correct macro hygiene; no `#[track_caller]` needed).
//! These appear in the fields slice as `("file", FieldValue::Str(...))`
//! and `("line", FieldValue::U64(...))`. The test
//! (`tests::macro_captures_file_line`) asserts on these.

// Module body intentionally empty — the macros themselves are declared at
// the crate root via `#[macro_export]` so they are reachable as
// `openapp_trace::span_enter!`, etc.
