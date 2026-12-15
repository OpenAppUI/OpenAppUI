//! DevTools: a trace ring buffer, the inspector window and its workspaces,
//! the inspected-window overlays, and the `install_devtools` entry point.
//!
//! # The `devtools` feature gate
//!
//! Every public item in this crate is gated behind the `devtools` cargo
//! feature. A build without `--features devtools` links NO
//! `openapp_devtools::*` symbols.
//!
//! # Architecture
//!
//! - `DevToolsSubscriber` implements `openapp_trace::Subscriber` and owns a
//!   10000-record FIFO ring of `openapp_trace::TraceRecord`s, evicting the
//!   oldest record at capacity.
//! - `install_devtools` installs the subscriber into the global trace slot
//!   and arms the DevTools hotkey — Cmd+Shift+I on macOS, Ctrl+Shift+I on
//!   Windows and Linux. The chord opens the DevTools window from inside the
//!   app on every host; the OS-level registration also catches it while the
//!   app is in the background where the host allows it.
//!   `open_devtools_window` opens the same window programmatically.
//! - The DevTools window is a second window on the inspected app's own
//!   event loop. A rail selects one of five workspaces — Performance (frame
//!   flame graph, dirty diff, repaint chain, signal backtrace), Signals,
//!   Input (event log and hit testing), Environment and Accessibility. The
//!   panes are query-objects over the SAME ring buffer; no pane keeps its
//!   own copy.
//! - The overlays (`overlays::FpsOverlay` / `overlays::HitTestOverlay` and
//!   the dirty-region / focus toggles, plus the runtime's layout-bounds
//!   overlay that DevTools' Bounds chip toggles) paint into the
//!   **inspected** window as an extra paint pass.
//!
//! # No feedback loop
//!
//! DevTools panes read trace records from `DevToolsSubscriber`'s ring
//! buffer (owned by the DevTools scope), NOT from the inspected widget
//! arena directly.

#![deny(missing_docs)]
#![forbid(unsafe_code)]
#![cfg_attr(docsrs, feature(doc_cfg))]

// ─── The entire crate body is feature-gated. ────────────────────────────
//
// When `--features devtools` is OFF (the release default), this crate
// compiles to an empty rlib with NO public items. The
// `seam_p4_16_release_symbol_absence` test is the structural witness;
// nm / cargo-bloat against any binary built without `--features devtools`
// reports zero `openapp_devtools::*` symbols.
//
// When ON, the `inner` module is compiled and its public items are
// re-exported at the crate root so consumers reach
// `openapp_devtools::DevToolsSubscriber` etc. through a stable path.

#[cfg(feature = "devtools")]
mod inner;

// The memo-equality tier for this crate's public value types (findings N2/P1).
// `openapp::DevToolsWindowId` & co. are first-class umbrella exports under the
// shipping `devtools` feature, and `derived`'s bound is `T: Clone + MemoEq` —
// which an umbrella-only app cannot declare for them (orphan rule). Gated
// identically to `inner`: that is both where the types are and where the
// optional `openapp-geo` dep the traits are named through comes from.
#[cfg(feature = "devtools")]
mod memo_eq_impls;

#[cfg(feature = "devtools")]
pub use inner::{
    current_ring_epoch, current_subscriber_handle, current_subscriber_inspected_event_count,
    current_subscriber_len, devtools_opened_window_id, devtools_opened_window_raw,
    install_devtools, install_devtools_with, install_subscriber, installed_handle,
    open_devtools_window, overlays, panes, signal_hotkey, take_hotkey_request,
    with_current_subscriber, DevToolsConfig, DevToolsHotkey, DevToolsSubscriber, DevToolsWindowId,
    OpenError, TraceFilter,
};

// The install door with its test revert switch, and its refusal: test-support
// builds only (the shipping install doors cannot fail).
#[cfg(all(feature = "devtools", any(test, feature = "__test-support")))]
pub use inner::{try_install_devtools_with, DevToolsInstallRefused};

// P4.7c B3 — the test-only opened-window override setter is gated identically
// to its definition so it is absent from release-feature builds; integration
// witnesses reach it via `--features __test-support`.
#[cfg(all(feature = "devtools", any(test, feature = "__test-support")))]
pub use inner::__set_devtools_opened_window_raw_for_test;

// w5-68 — the canonical-record seam + fixture ingest (`doc(hidden)`): a
// DevTools golden never pins ids, lines or timestamps.
#[cfg(all(feature = "devtools", any(test, feature = "__test-support")))]
pub use inner::{push_record_for_test, ring_query_count_for_test, set_fixture_ring_for_test};

// The Chrome trace-JSON export: `install_chrome_json_file` and its handle. The
// subscriber lives in the `devtools`-gated `inner` tree (no `widget-body`
// needed — it writes its own `.json` artifact, has no pane/Widget).
#[cfg(feature = "devtools")]
pub use inner::{install_chrome_json_file, ChromeJsonFileHandle, ChromeJsonFileSubscriber};

// P4.7.11 — §15.8 programmatic dump API: `dump_recent_traces` /
// `dump_widget_tree` / `dump_signal_graph`. Read-only one-shot text helpers
// replaying the trace ring for bug reports (no pane/Widget, no `widget-body`).
#[cfg(feature = "devtools")]
pub use inner::{dump_recent_traces, dump_signal_graph, dump_widget_tree};

// P4.27d — DevTools overlay toggle accessors. Re-exported from the
// `overlays` module so consumers can flip the inspected-runtime
// overlay state without naming the `overlays::` path. The toggle
// Widgets on `FrameFlameGraphPane` / `HitTestPaneWidget` headers
// (P4.27d Sub-D) call `set_fps_overlay_enabled` /
// `set_hit_test_overlay_enabled`; tests + the staff verifier
// programmatically flip via these accessors too.
#[cfg(feature = "devtools")]
pub use inner::overlays::{
    fps_overlay_enabled, hit_test_overlay_enabled, set_fps_overlay_enabled,
    set_hit_test_overlay_enabled,
};

// P4.7.8 — §15.7 dirty-region/`DamageSet` overlay toggle accessors (the
// bounds overlay is the runtime's layout-bounds overlay,
// `openapp_widget::set_layout_bounds_overlay_enabled`). Same re-export shape as the FPS/HitTest pair above so test
// witnesses + the DevTools-side toggle Widgets can flip them.
#[cfg(feature = "devtools")]
pub use inner::overlays::{dirty_region_overlay_enabled, set_dirty_region_overlay_enabled};

// du-02 — §15.7 focus / tab-order overlay toggle accessors. Same
// re-export shape as the overlay pairs above. The du-03 status-bar
// `[Focus]` chip + Cmd+Shift+U flip `set_focus_overlay_enabled`; the
// du-02 witness + du-07 numbered draw read `focus_overlay_enabled`.
#[cfg(feature = "devtools")]
pub use inner::overlays::{focus_overlay_enabled, set_focus_overlay_enabled};

// P4.27a Sub-deliverable D — `DevToolsRoot` Widget body + factory.
// Gated under the `widget-body` feature (which itself requires
// `devtools`) so the `openapp-widget/devtools-test-support`
// activation path does NOT pull in the widget-tree deps that would
// otherwise form a cargo feature cycle.
#[cfg(feature = "widget-body")]
pub use inner::{build_devtools_root_widget, with_instrument_palette, DevToolsRoot};

// du-02 (Graphite Rail + Inspector) — the shared pane kit
// (header/row/kv_row/toggle_row/tree_row/section/empty_state + the reused
// paint_pane_surface/paint_chip). Re-exported as a module so panes + the
// du-02 pixel witness reach the whole vocabulary via one path
// (`openapp_devtools::pane_kit::*`). `widget-body`-gated like the module.
#[cfg(feature = "widget-body")]
pub use inner::pane_kit;

// du-02 — the DevTools instrument palette tokens (the design SSOT the pane
// kit + the du-08 contrast/golden gates paint with). Re-exported so the
// pixel witnesses can name the token a helper is expected to paint.
// `widget-body`-gated like the module.
#[cfg(feature = "widget-body")]
pub use inner::devtools_palette;

// P4.27b Sub-A/B/C — production pane Widget surfaces (per the
// Panes-as-Widgets MANDATE). The three MVP panes ship with this card;
// remaining five panes (HitTest, HitTestReplay, DirtyDiff, SignalGraph,
// FpsPane) land in P4.27c-1/-2.
#[cfg(feature = "widget-body")]
pub use inner::{accessibility_panes, AxInspectorPane, AxNodeView, AxRowData, AxTreePane};

#[cfg(feature = "widget-body")]
pub use inner::{
    EnvironmentPane, EventLogPane, FaultPane, FlameMode, FrameFlameGraphPane, FramePane,
    FrameRowData, PaintedBar, SignalBacktracePane,
};

// P4.15.17 / ruling #18 — the deterministic structural __test-support seam the
// `p4_9_1` flame cells assert against (the flame's structural re-scope surface,
// replacing the timing-derived pixel-MAE golden; `#[doc(hidden)]`).
#[cfg(feature = "widget-body")]
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use inner::{structural_layout_for_test, StructuralFlameBar};

// w6-05a — a pane card's geometry (card rect, corner radius, widest border
// stroke) for the witness that a pane's scrolled rows stay inside its card.
#[cfg(feature = "widget-body")]
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use inner::chrome_fallback::pane_card_for_test;

// w5-128 — the signal graph's label-box minimum, the floor of the chip-label
// witnesses.
#[cfg(feature = "widget-body")]
#[doc(hidden)]
#[cfg(any(test, feature = "__test-support"))]
pub use inner::panes_widget::signal_graph::signal_graph_label_box_min_width_for_test;

// w5-117 — a pane fixture's instrument palette (test builds only).
#[cfg(all(feature = "widget-body", any(test, feature = "__test-support")))]
pub use inner::chrome_fallback::{in_instrument_palette, InstrumentPaletteTarget};

// P4.27c-1 Sub-A/B/C — tabular pane Widget surfaces (HitTest,
// HitTestReplay, SignalGraph). The `*PaneWidget` suffix avoids the
// name collision with the P4.16 query objects under
// `openapp_devtools::panes`.
#[cfg(feature = "widget-body")]
pub use inner::{HitTestPaneWidget, HitTestReplayPaneWidget, SignalGraphPaneWidget};

// P4.7.SG-2a — the Signal Graph dependency-graph MODEL types (node +
// directed edge), the return-element types of
// `SignalGraphPaneWidget::nodes()` / `edges()`. Re-exported at the crate
// root alongside `SignalGraphPaneWidget` for the SG-2a model witness +
// the SG-2b paint card.
#[cfg(feature = "widget-body")]
pub use inner::{SignalGraphEdge, SignalGraphNode};

// P4.7.SG-2b — the Signal Graph PAINTED-geometry record types (one node
// rect + one directed edge connector), the return-element types of
// `SignalGraphPaneWidget::painted_nodes()` / `painted_edges()` (mirroring
// `PaintedBar`). Re-exported at the crate root for the SG-2b paint witness —
// the single source of truth a future click hit-test (Phase 5) resolves
// against (AP#15 — recorded, never re-derived).
#[cfg(feature = "widget-body")]
pub use inner::{PaintedSignalEdge, PaintedSignalNode};

// P4.27c-2 Sub-A/B — stateful pane Widget surfaces (DirtyDiff,
// RepaintChain). Each carries a `Signal<T>` constructed scope-locally
// per BC #9 (no process-globals). `DirtyDiffPivot` is the public
// pivot-mode enum.
#[cfg(feature = "widget-body")]
pub use inner::{DirtyDiffPaneWidget, DirtyDiffPivot, RepaintChainPaneWidget};

// P4.7.5 — the Dirty Diff right-column painted-cell readback surface
// (the AC-2/AC-3 structure-witness types): `painted_cells_snapshot()`
// returns `Vec<DirtyDiffCell>`, each carrying its `CellKind` + painted
// `rect` so a structure witness can assert the signal cell's x-origin is
// strictly greater than its paired widget cell's on the same row.
#[cfg(feature = "widget-body")]
pub use inner::{CellKind, DirtyDiffCell};

// P4.7.4 — the Repaint Chain correlation-reconstruction structural
// accessors' return types (the AC-1/AC-3 witness surface): the
// reconstructed-chain row + painted-row readback + the edge-role enum.
#[cfg(feature = "widget-body")]
pub use inner::{PaintedChainRow, ReconstructEdge, ReconstructedRow};

// P4.26a — __test-support surface for the
// `crates/openapp/tests/seam/seam_runtime_polls_devtools_hotkey.rs`
// seam test. Gated identically to the inner module's `test_support`
// re-export.
#[cfg(all(feature = "devtools", any(test, feature = "__test-support")))]
pub use inner::test_support;

/// Declare this crate's owned test-state resets as std-only data (workspace-only,
/// outside semver); `openapp_test_worker::reset_registry::declare` composes them.
#[doc(hidden)]
#[cfg(all(feature = "devtools", any(test, feature = "__test-support")))]
pub fn __test_resets() -> openapp_trace::__test_reset::Declarations {
    openapp_trace::__test_reset::declarations(inner::register_resets)
}

#[cfg(all(
    feature = "devtools",
    feature = "widget-body",
    feature = "__test-support"
))]
pub use inner::chrome_fallback::{capture_chip_paints_for_test, ChipPaintForTest};
