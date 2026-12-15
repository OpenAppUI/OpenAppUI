//! Layout primitives: Taffy integration, the `BoxConstraints` re-export, the
//! grid track vocabulary, and pane and row geometry.
//!
//! `openapp-layout` is the seam between the framework's widget tree and the
//! [Taffy](https://docs.rs/taffy) layout engine. The crate keeps Taffy's
//! *vocabulary* (flex direction, grid tracks, alignment) but hides its
//! *types*: no `taffy::*` type appears in a public signature, field or
//! `pub use`.
//!
//! # Public surface
//!
//! - [`BoxConstraints`] — re-exported from `openapp-geo`.
//! - [`LayoutError`] — error returned by the layout-engine integration.
//! - [`FlexDirection`] / [`AlignItems`] / [`JustifyContent`] — the flex
//!   vocabulary, re-exported from `openapp-geo` (their canonical home).
//! - [`GridTrack`] — the track vocabulary of `Grid::columns` / `rows`.
//! - [`measure_text`] / [`TextMeasure`] / [`MeasureCtx`] — text as a Taffy
//!   measure function: a text leaf reflows to its constrained width through a
//!   per-leaf node-context callback, driven by Taffy's
//!   `compute_layout_with_measure`.
//! - [`panes`] / [`rows`] — resizable-pane allocation and fixed-pitch row
//!   geometry.
//!
//! The widget crate runs the per-window solve; this crate builds exactly one
//! Taffy tree itself, the text-measure tree behind [`measure_text`].
//!
//! Pagination (page assignment, block slicing) is not a layout-engine concern:
//! it lives with the document model in `openapp-text` (`PageAssignment`,
//! `BlockSlice`).

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![cfg_attr(docsrs, feature(doc_cfg))]

/// Workspace-only plumbing — OUTSIDE semver (see the module docs).
#[doc(hidden)]
pub mod __private;
mod constraints;
mod error;
mod grid_track;
mod measure;
/// Shared resizable-pane allocation and placement contracts.
pub mod panes;
/// Fixed-pitch content-row and viewport geometry.
pub mod rows;
// `MemoEq` / `ReflexiveEq` declarations for this crate's public value types —
// what makes them usable as an `openapp_signals::derived` output.
mod memo_eq_impls;
mod taffy_integration;

pub use constraints::BoxConstraints;
pub use error::LayoutError;
pub use grid_track::GridTrack;
pub use measure::{measure_text, measure_text_checked, MeasureCtx, TextMeasure};
pub use taffy_integration::{AlignItems, FlexDirection, JustifyContent};
