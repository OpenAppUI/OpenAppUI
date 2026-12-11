//! [`WidgetError`] — minimal hand-written error type for the widget
//! runtime.
//!
//! The surface is small; `WidgetError` is `#[non_exhaustive]`, so variants
//! can be added without breaking callers.

use std::fmt;

/// Errors produced by the widget runtime.
///
/// `#[non_exhaustive]` so later phases can add variants without breaking
/// downstream `match`es. Hand-written `Display` / `Error` impls — the
/// crate does not pull `thiserror` per `docs/Dependency_Roadmap.md` and
/// the README's public-API discipline.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum WidgetError {
    /// A [`crate::WidgetId`] was looked up in the arena but no widget
    /// exists at that slot — already removed, or generation mismatch.
    NotFound,
    /// A widget tree operation produced a cycle (parent re-added as a
    /// descendant of itself). The operation is rejected.
    Cycle,
}

impl fmt::Display for WidgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => write!(f, "widget not found in arena"),
            Self::Cycle => write!(f, "widget tree contains a cycle"),
        }
    }
}

impl std::error::Error for WidgetError {}
