//! Feature-gated DevTools crate body.
//!
//! Compiled only under `#[cfg(feature = "devtools")]`. All public items
//! re-exported from `crate::lib` for stable consumer paths.

/// **The direction of DevTools' text that has no strong character** — the
/// required `fallback` of openapp-text's fast path, passed BY
/// THIS NAME at every DevTools text site (never a literal; a source arm holds
/// that). DevTools is a developer tool with English-only chrome whose panes
/// are laid out left to right, and its readouts (numbers, ids, paths, times)
/// must not reorder with the direction of the app it inspects. Gated like
/// every DevTools text site: openapp-text is linked only under
/// `widget-body` (a `devtools`-only release build must compile — the release
/// symbol gate builds it).
#[cfg(feature = "widget-body")]
pub(crate) const DEVTOOLS_TEXT_DIRECTION: openapp_geo::LayoutDirection =
    openapp_geo::LayoutDirection::Ltr;

#[cfg(feature = "widget-body")]
pub mod chrome_fallback;

// LIVE-UI (Graphite refresh) — the DevTools self-contained dark tool palette.
#[cfg(feature = "widget-body")]
pub mod devtools_palette;

// du-02 (Graphite Rail + Inspector) — the shared HEADER/ROW/SECTION pane kit
// (the single migration target for every pane's chrome). `widget-body`-gated
// like `chrome_fallback` (it wraps the widget-tree Painter + LaidOutParagraph).
#[cfg(feature = "widget-body")]
pub mod pane_kit;

// P4.7.7 — the ChromeJson v0.1 surface (file subscriber + RAII installer).
// Lives under the `devtools`-gated `inner` tree; needs no `widget-body`
// (it has no pane/Widget — it writes its own `.json` artifact).
pub mod chrome_json;

// P4.7.11 — §15.8 programmatic dump API (read-only ring-replay text helpers).
// Sibling of `panes` / `overlays`; needs no `widget-body` (it produces text
// strings, no pane/Widget).
mod dump;

mod json_writer;
pub mod overlays;
pub mod panes;
#[cfg(feature = "widget-body")]
pub mod panes_widget;
mod redact;

// D-04 / D-05 / D-11 — the one Event Log projection + its human rendering.
pub(crate) mod event_log_view;

// D-15 — the flame graph's window of completed frames.
pub(crate) mod frame_history;

mod subscriber;
mod window;
#[cfg(feature = "widget-body")]
mod window_widget;

// P4.7.7 — re-export the ChromeJson v0.1 Public-API surface
// (`install_chrome_json_file` + `ChromeJsonFileHandle` +
// `ChromeJsonFileSubscriber`) at the `inner` root, matching the
// `window` / `subscriber` re-export convention.
pub use chrome_json::{install_chrome_json_file, ChromeJsonFileHandle, ChromeJsonFileSubscriber};

// P4.7.11 — re-export the §15.8 dump trio at the `inner` root, matching the
// `chrome_json` / `subscriber` re-export convention.
pub use dump::{dump_recent_traces, dump_signal_graph, dump_widget_tree};

pub use subscriber::{
    current_ring_epoch, current_subscriber_handle, current_subscriber_inspected_event_count,
    current_subscriber_len, with_current_subscriber, DevToolsSubscriber, TraceFilter,
};
pub use window::{
    devtools_opened_window_id, devtools_opened_window_raw, install_devtools, install_devtools_with,
    install_subscriber, installed_handle, open_devtools_window, signal_hotkey, take_hotkey_request,
    DevToolsConfig, DevToolsHotkey, DevToolsWindowId, OpenError,
};
#[cfg(any(test, feature = "__test-support"))]
pub use window::{try_install_devtools_with, DevToolsInstallRefused};

// P4.7c B3 — the test-only opened-window override setter is gated identically
// to its definition so it is absent from release-feature builds.
#[cfg(any(test, feature = "__test-support"))]
pub use window::__set_devtools_opened_window_raw_for_test;

// w5-68 — the canonical-record seam + fixture ingest, gated like the setter.
#[cfg(any(test, feature = "__test-support"))]
pub use subscriber::{push_record_for_test, ring_query_count_for_test, set_fixture_ring_for_test};

#[cfg(feature = "widget-body")]
pub use window_widget::{build_devtools_root_widget, with_instrument_palette, DevToolsRoot};

// P4.27b — re-export the three production pane Widgets from the
// `panes_widget` module so the canonical consumer paths
// (`openapp_devtools::EventLogPane` etc.) stay short.
#[cfg(feature = "widget-body")]
pub use panes_widget::{accessibility_panes, AxInspectorPane, AxNodeView, AxRowData, AxTreePane};

#[cfg(feature = "widget-body")]
pub use panes_widget::{
    EnvironmentPane, EventLogPane, FaultPane, FlameMode, FrameFlameGraphPane, FramePane,
    FrameRowData, PaintedBar, SignalBacktracePane,
};

// P4.15.17 / ruling #18 — the deterministic structural __test-support seam the
// `p4_9_1` flame cells assert against (`#[doc(hidden)]`; `widget-body`-gated
// like the pane re-exports above — `panes_widget` is `widget-body`-only).
#[cfg(feature = "widget-body")]
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use panes_widget::{structural_layout_for_test, StructuralFlameBar};

// P4.27c-1 — re-export the three tabular pane Widgets (HitTest,
// HitTestReplay, SignalGraph). The `*PaneWidget` suffix avoids the
// name collision with the P4.16 query objects (`panes::HitTestPane`,
// `panes::HitTestReplay`, `panes::SignalGraph`); see
// `panes_widget/mod.rs` § "Widget naming convention" for the per-
// maker decision.
#[cfg(feature = "widget-body")]
pub use panes_widget::{HitTestPaneWidget, HitTestReplayPaneWidget, SignalGraphPaneWidget};

// P4.7.SG-2b — re-export the painted-geometry record types (node rect +
// directed edge connector) at the crate root alongside `SignalGraphPaneWidget`.
// These are the return-element types of `SignalGraphPaneWidget::painted_nodes()`
// / `painted_edges()` (mirroring `PaintedBar` for the flame pane), consumed by
// the SG-2b paint witness.
#[cfg(feature = "widget-body")]
pub use panes_widget::{PaintedSignalEdge, PaintedSignalNode};

// P4.7.SG-2a — re-export the Signal Graph MODEL types (node + directed
// edge) at the crate root alongside `SignalGraphPaneWidget`. These are
// the return-element types of `SignalGraphPaneWidget::nodes()` /
// `edges()` (and `panes::SignalGraph::nodes` / `edges`), consumed by the
// SG-2a model witness + the SG-2b paint card.
#[cfg(feature = "widget-body")]
pub use panes::{SignalGraphEdge, SignalGraphNode};

// P4.27c-2 — re-export the two stateful pane Widgets (DirtyDiff,
// RepaintChain). Same `*PaneWidget` naming convention as P4.27c-1
// (avoids collision with `panes::DirtyDiff`). `DirtyDiffPivot` is the
// public pivot-mode enum consumed by tests + the staff verifier when
// reading back `DirtyDiffPaneWidget::pivot` after a click-to-toggle.
#[cfg(feature = "widget-body")]
pub use panes_widget::{
    CellKind, DirtyDiffCell, DirtyDiffPaneWidget, DirtyDiffPivot, PaintedChainRow, ReconstructEdge,
    ReconstructedRow, RepaintChainPaneWidget,
};

// P4.26a — re-export `test_support` (poll-counter probe consumed by
// `crates/openapp/tests/seam/seam_runtime_polls_devtools_hotkey.rs`).
// Gated identically to the module definition in `window.rs`.
#[cfg(any(test, feature = "__test-support"))]
pub use window::test_support;

#[cfg(any(test, feature = "__test-support"))]
pub(crate) fn register_resets(
    registry: &mut openapp_trace::__test_reset::Resets,
) -> Result<(), openapp_trace::__test_reset::Refused> {
    window::register_resets(registry)?;
    #[cfg(feature = "widget-body")]
    chrome_fallback::register_resets(registry)?;
    Ok(())
}
