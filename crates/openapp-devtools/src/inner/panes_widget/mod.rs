//! DevTools pane Widgets.
//!
//! Every DevTools pane is a proper `impl Widget`, not a
//! query object that gets converted at the consumer site. The 8 query
//! objects in [`crate::panes`] stay as the underlying data
//! accessors; the Widgets in this module wrap them.
//!
//! # Event log, flame graph, signal backtrace
//!
//! - [`event_log::EventLogPane`] — Column of Text rows from
//!   [`crate::panes::EventLog::entries`].
//! - [`flame_graph::FrameFlameGraphPane`] — custom-paint horizontal
//!   stacked-bars histogram from
//!   [`crate::panes::FrameFlameGraph::collect`].
//! - [`signal_backtrace::SignalBacktracePane`] — Column of
//!   `file:line — was → now` rows from
//!   [`crate::panes::SignalBacktrace::entries`].
//!
//! # Hit test, hit-test replay, signal graph
//!
//! - [`hit_test::HitTestPaneWidget`] — Column of "span N — handled=t/f"
//!   rows from [`crate::panes::HitTestPane::dispatches`] (history_len=1).
//! - [`hit_test_replay::HitTestReplayPaneWidget`] — Column of
//!   one-line dispatch summaries from
//!   [`crate::panes::HitTestReplay::dispatches`] (last 50).
//! - [`signal_graph::SignalGraphPaneWidget`] — the signal dependency
//!   graph (nodes + edges) over the ring's signal writes
//!   ([`crate::panes::SignalGraph::writes`]).
//!
//! # Two stateful panes
//!
//! - [`dirty_diff::DirtyDiffPaneWidget`] — two-pivot attribution view
//!   over [`crate::panes::DirtyDiff::attributions`]. Carries a
//!   `Signal<DirtyDiffPivot>` (`ByWidget` vs `BySignal`) stored scope-
//!   locally in the Widget struct per BC #9. Custom-painted toggle
//!   chip strip matching `openapp_widgets::segmented_control::
//!   SegmentedControl`'s visual shape (custom-painted chips, not a mounted
//!   SegmentedControl child — see file rustdoc).
//! - [`repaint_chain::RepaintChainPaneWidget`] — parent-chain drill-
//!   down view over [`crate::panes::DirtyDiff`]'s ancestry data layer
//!   (the data layer is shared with DirtyDiff; the Widget surface is
//!   distinct). Carries a
//!   `Signal<Option<SpanId>>` (pinned target) stored scope-locally per
//!   BC #9. Auto-show-most-recent default; programmatic pin/unpin via
//!   the Widget's `pin()` / `unpin()` accessors.
//!
//! The DevTools Tabs shell hosts all 8 panes as real Widgets. The FPS +
//! HitTest overlays paint into the inspected window, not the DevTools
//! window.
//!
//! # Widget naming convention — `*PaneWidget` vs `*Pane`
//!
//! The event log, flame graph and signal backtrace widgets take the `*Pane`
//! suffix because their query objects have no `*Pane` suffix (`EventLog`,
//! `FrameFlameGraph`, `SignalBacktrace`). The hit-test and signal-graph query
//! objects already carry `*Pane` (`HitTestPane`, `HitTestReplay` —
//! the latter without `Pane` but distinct from a widget-ish name) or
//! `*Graph` (`SignalGraph`); to avoid name shadowing between the
//! query type and the Widget type, those widgets take the
//! `*PaneWidget` suffix (`HitTestPaneWidget`,
//! `HitTestReplayPaneWidget`, `SignalGraphPaneWidget`). The trait is
//! named `Widget` so the suffix is technically redundant, but the
//! suffix collision-avoidance trade-off favors explicit naming.
//!
//! # Module path
//!
//! `inner/panes.rs` is a *file* holding the query objects, so the per-pane
//! Widgets live beside it at `inner/panes_widget/`, named for the
//! user-facing taxonomy (`panes_widget::EventLogPane`, not
//! `panes::widget::EventLogWidget` — the `*Widget` suffix is redundant
//! given the trait is named `Widget`).
//!
//! # Theme witness shape
//!
//! Each pane reads `ctx.theme.color` (text rows) /
//! `ctx.theme.background` (flame-graph fills) per paint. The PNG
//! goldens at `crates/openapp-devtools/tests/goldens/p4_27b/` pin both
//! light + dark variants per pane × pseudo-state.

pub mod accessibility;
pub mod dirty_diff;

// P4.7.9a-2 — DirtyDiff pivot-grouping + cell-placement helper, extracted OUT
// of `dirty_diff.rs` (not in the C13 `const PANES` set; `pub(crate)`).
pub(crate) mod dirty_diff_layout;

pub mod environment;
pub mod event_log;
mod event_log_actions;
pub mod fault;
pub mod flame_graph;

// du-04 — the per-frame report table (Frame pane), a custom-paint leaf reading
// the `devtools_bridge` ring. NOT in the C13 `const PANES` set (that array is a
// fixed five-file budget; this is the sixth view pane).
pub mod frame;

// P4.7.9a-2 — flame-graph helper modules (pure geometry/palette + the paint
// pass), extracted OUT of `flame_graph.rs` so the C13-panes-LOC-measured pane
// file stays within budget. NOT in the guard's `const PANES` set; `pub(crate)`
// (not re-exported outside the crate).
pub(crate) mod flame_graph_layout;

pub(crate) mod flame_graph_paint;
pub mod hit_test;
pub mod hit_test_replay;
pub mod record_replay;
pub mod repaint_chain;

// P4.7.9a-2 — RepaintChain row-render helper (chain rows + footer +
// preceding-writes band), extracted OUT of `repaint_chain.rs` (not in the C13
// `const PANES` set; `pub(crate)`).
pub(crate) mod repaint_chain_render;

// BUG #2 (phase4.7c) — the shared ring→VecModel row-buffer substrate
// (`RingRowBuffer`) the two scrollable console panes (EventLog + SignalBacktrace)
// share: the model + controller + cap + bounded follow-tail absorption,
// de-duplicated OUT of `event_log.rs`/`signal_backtrace.rs`. NOT in the C13
// `const PANES` set; `pub(crate)`.
pub(crate) mod scroll_rows;

pub mod signal_backtrace;
pub mod signal_graph;

// BUG #3 (phase4.7c) — the shared char-budget value-eliding helper
// (`elide_to_chars`) the two value-bearing panes route their unbounded `was →
// now` Debug payload through: `signal_graph.rs`'s node label + `signal_backtrace
// .rs`'s row text. De-duplicated OUT of both so the same overflow guard is
// single-sourced. NOT in the C13 `const PANES` set; `pub(crate)`.
pub(crate) mod text_elide;

// P4.7.SG-2b — Signal Graph dependency-render layout helper (pure node
// placement math), extracted OUT of `signal_graph.rs` so the C13-panes-LOC
// guard's measured pane file stays within budget (mirrors
// `flame_graph_layout`). NOT in the guard's `const PANES` set; `pub(crate)`.
pub(crate) mod signal_graph_layout;

pub use accessibility::{accessibility_panes, AxInspectorPane, AxNodeView, AxRowData, AxTreePane};
pub(crate) use accessibility::{accessibility_panes_sharing, AxPaneState};
pub use dirty_diff::{CellKind, DirtyDiffCell, DirtyDiffPaneWidget, DirtyDiffPivot};
pub use environment::EnvironmentPane;
pub use event_log::EventLogPane;
pub(crate) use event_log::EventLogSelection;
pub use fault::FaultPane;
pub use flame_graph::{FlameMode, FrameFlameGraphPane, PaintedBar};
pub use frame::{FramePane, FrameRowData};

// P4.15.17 / ruling #18 — the deterministic structural __test-support seam the
// `p4_9_1` flame cells assert against (the flame's structural re-scope surface;
// `#[doc(hidden)]`, not part of the supported render API).
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use flame_graph_layout::{structural_layout_for_test, StructuralFlameBar};

pub use hit_test::HitTestPaneWidget;
pub use hit_test_replay::HitTestReplayPaneWidget;
pub use record_replay::RecordReplayToolbar;
pub use repaint_chain::{
    PaintedChainRow, ReconstructEdge, ReconstructedRow, RepaintChainPaneWidget,
};
pub use signal_backtrace::SignalBacktracePane;
pub use signal_graph::{PaintedSignalEdge, PaintedSignalNode, SignalGraphPaneWidget};

/// **The panes' size doors.** A filling pane declares IntrinsicFill (a
/// flex parent grows it) AND the fill sizing (a structural parent — a `stack`,
/// a workspace slot — sizes a filling child to its box); a scrolling pane fills
/// its width and reports its true content height through the leaf-size door.
pub(crate) mod size_door {
    use openapp_widget::{
        Dimension, LayoutStyle, MeasureInput, Measured, SelfAlign, TaffyStyleContribution,
    };

    /// The fill-both-axes contribution.
    pub(crate) fn fill() -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::IntrinsicFill)
    }
    /// The declared fill on both axes: grow on the main axis, stretch on the
    /// cross axis (percent extents would pin the box and defeat the grow).
    pub(crate) fn fill_both() -> LayoutStyle {
        LayoutStyle::default()
            .with_flex_grow(1.0)
            .with_align_self(SelfAlign::Stretch)
    }
    /// The declared fill on the width only (the height is the content's).
    pub(crate) fn fill_width() -> LayoutStyle {
        LayoutStyle::default().with_width(Dimension::Percent(1.0))
    }
    /// Fills the proposed width (none at max-content) and answers `height()`,
    /// read at solve time.
    pub(crate) fn fill_width_measure(
        height: impl Fn() -> f32 + 'static,
    ) -> Option<Box<dyn Fn(MeasureInput) -> Measured>> {
        Some(Box::new(move |input| {
            Measured::new(openapp_geo::Size {
                width: input.width.unwrap_or(0.0),
                height: height(),
            })
        }))
    }
}

pub(crate) mod shortcuts;
