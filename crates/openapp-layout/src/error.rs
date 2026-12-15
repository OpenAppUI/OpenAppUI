//! [`LayoutError`] — error type returned by layout-engine integration.
//!
//! Hand-written `Display` + `Error` impls, per the public API
//! discipline (`thiserror` is not in the dep tree).

use std::error::Error;
use std::fmt;

/// Errors produced by the `openapp-layout` integration layer.
///
/// These are surfaced through the CHECKED layout entry points —
/// `FlexBuilder::try_compute` / `GridBuilder::try_compute` (+ their
/// `try_compute_with_child_rects` twins) and `measure_text_checked` — which
/// return `Result<Size, LayoutError>`. A caller
/// that wants to OBSERVE a validation failure (a non-finite constraint, an
/// out-of-range grid cell / span) or an internal engine failure uses those
/// methods. The INFALLIBLE entry points (`compute` / `measure_text`) keep
/// their never-panic back-compat contract by delegating to the checked path
/// and SWALLOWING any `LayoutError` into `constraints.constrain(Size::default())`
/// (an out-of-range grid placement is instead CLAMPED on that path). The enum
/// is exhaustive (policy P1): a future variant (e.g. a `MeasureFunc` failure)
/// is a compile error in a downstream `match`, never a silent wildcard arm.
///
/// This enum NEVER embeds a foreign
/// type: there is deliberately NO `impl From<taffy::TaffyError>` — taffy
/// errors are wrapped internally via `format!("{e:?}")` into
/// [`LayoutError::Taffy`], exactly as the winit/`PlatformError` precedent
/// keeps `winit::*` out of the public surface.
#[derive(Debug)]
pub enum LayoutError {
    /// Taffy returned an internal error (cycle, malformed tree, etc.).
    /// The wrapped string is `format!("{e:?}")` of the underlying
    /// `taffy::TaffyError`; this crate does not expose that foreign
    /// type per Q38.
    Taffy(String),
    /// A child `WidgetId` was passed in that does not exist in the
    /// runtime arena. Indicates a builder/runtime invariant violation
    /// rather than user error.
    UnknownChild(String),
    /// The layout engine failed for a reason that is not a raw taffy
    /// error — e.g. a higher-level integration invariant. Carries an
    /// owned message (no foreign type).
    LayoutEngine {
        /// Human-readable description of the engine failure.
        message: String,
    },
    /// A resolved layout violated a constraint that the integration layer
    /// enforces (e.g. a computed size outside the supplied
    /// `BoxConstraints`). Carries an owned message.
    ConstraintViolation(String),
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Taffy(msg) => write!(f, "taffy layout failed: {msg}"),
            Self::UnknownChild(msg) => write!(f, "unknown child widget: {msg}"),
            Self::LayoutEngine { message } => {
                write!(f, "layout engine failed: {message}")
            }
            Self::ConstraintViolation(msg) => {
                write!(f, "layout constraint violated: {msg}")
            }
        }
    }
}

impl Error for LayoutError {}
