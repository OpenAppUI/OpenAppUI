//! Error vocabulary for the xtask test runner.
//!
//! Mirrors `crates/openapp-platform/src/error.rs`'s discipline: hand-
//! written `Display` + `std::error::Error` impls (no `thiserror` per
//! ARCH §14.1).

use std::fmt;

/// Errors a test function may return (or the harness may surface).
///
/// Each variant carries a free-form `String` payload because xtask's
/// callers are humans reading stderr, not other Rust code matching on
/// the variant. (Test code MAY match on the variant — e.g.,
/// distinguishing `TestError::Timeout` from `TestError::Assertion`
/// — and the variant identity is preserved across the boundary.)
#[derive(Debug, Clone)]
pub enum TestError {
    /// `EventLoop::new()` failed (e.g., not on the main thread, or the
    /// per-process event loop has already been consumed).
    EventLoopInit(String),
    /// `NSApp.postEvent_atStart_` returned without delivering — usually
    /// indicates the AppKit run loop isn't running, or the event was
    /// constructed with an invalid type / window number.
    PostEventFailed(String),
    /// `crate::runner::RealWinitHarness::pump_events` exhausted its
    /// tick budget without seeing the expected event. Tests use this
    /// variant to detect "stuck" composition or window-open races.
    Timeout {
        /// Human-readable description of what the test was waiting for.
        expected: String,
        /// Number of pump ticks consumed before timing out.
        after_ticks: u32,
    },
    /// The test asserted something that didn't hold.
    Assertion(String),
    /// Wrapped error or unexpected state (objc2 panic catch, lock
    /// poisoning, etc.). Stringly-typed because the callers are humans.
    Other(String),
}

impl fmt::Display for TestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EventLoopInit(s) => write!(f, "EventLoop init failed: {s}"),
            Self::PostEventFailed(s) => write!(f, "postEvent failed: {s}"),
            Self::Timeout {
                expected,
                after_ticks,
            } => write!(
                f,
                "timeout after {after_ticks} pump ticks waiting for: {expected}"
            ),
            Self::Assertion(s) => write!(f, "assertion failed: {s}"),
            Self::Other(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for TestError {}
