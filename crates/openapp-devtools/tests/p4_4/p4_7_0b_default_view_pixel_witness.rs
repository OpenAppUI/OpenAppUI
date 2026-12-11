//! P4.7.0b — AP#15 RED pixel-witness: the Frame Flame Graph is the
//! DEFAULT DevTools view (ARCH §15.5, live L6077 — "**Frame Flame
//! Graph.** The default view.").
//!
//! # The card this proves
//!
//! P4.7.0b corrects `openapp_widget::build_arena::paint_build(DevToolsRoot::new)` so a freshly-opened DevTools
//! window opens on the **Frame Flame Graph** pane (`TAB_LABELS[1]`),
//! the §15.5-mandated default view — NOT the Event Log (`TAB_LABELS[0]`,
//! the value `active_tab` is initialized to at HEAD,
//! `window_widget.rs:400`).
//!
//! # Why this is a PIXEL WITNESS, not a mechanism witness
//!
//! The behavioral C8 guard
//! `arch_s15_c8_frame_flame_graph_is_default_view`
//! (`spec_red_arch-s15-devtools-window-views_2.rs:242`) asserts the
//! accessor `openapp_widget::build_arena::paint_build(DevToolsRoot::new).active_tab() == 1`. That is the
//! conformance floor — it proves the index is right, but NOT that the
//! right index maps to painted output. Per the Phase-4.4 Panes-as-
//! Widgets BINDING, a pane whose only evidence is an accessor guard
//! MUST still ship a rendered-output witness alongside.
//!
//! This test is that rendered-output witness. It drives a freshly-
//! constructed `DevToolsRoot` through the **production runtime path**
//! (`App::draw → Runtime::layout → Runtime::paint → paint_subtree`
//! recursive `Widget::children` walk) via the `HeadlessHarness`, then
//! reads the trace ring's per-widget `widget::paint` companion-Event
//! records and asserts WHICH pane actually drew pixels into the window
//! body:
//!
//!   1. `"FrameFlameGraphPane"` painted with `fill_pixel_count >= 1`
//!      (it fills its body background unconditionally at
//!      `flame_graph.rs:471`, so a live default paint yields > 0).
//!   2. `"EventLogPane"` does NOT appear in the frame's painted-pane
//!      records — the window does not open on Event Log.
//!
//! The `DevToolsRoot::children` "only the active pane paints" contract
//! (P4.27c-2 fix1) guarantees exactly one pane paints per frame, so the
//! ABSENCE of `EventLogPane` is a real rendered fact, not an inference.
//!
//! # The load-bearing difference from the existing seam
//!
//! `seam_devtools_root_paints_only_active_pane_through_runtime.rs`
//! calls `root.set_active_tab(idx)` BEFORE the tick — it exercises an
//! EXPLICITLY-SET tab. This witness deliberately NEVER calls
//! `set_active_tab`: it exercises the CONSTRUCTED DEFAULT, which is
//! exactly the user-visible "what pane does a freshly-opened DevTools
//! window show" question §15.5 answers.
//!
//! # Why RED at HEAD (the documented spec-gap, INDEX finding F6)
//!
//! At HEAD `openapp_widget::build_arena::paint_build(DevToolsRoot::new)` initializes
//! `active_tab: openapp_signals::Signal::new(0)`
//! (`window_widget.rs:400`); `0` is `TAB_LABELS[0] = "EventLog"`. So the
//! freshly-constructed root paints `EventLogPane` and NEVER
//! `FrameFlameGraphPane`:
//!   - assertion (1) FAILS: `FrameFlameGraphPane` is absent /
//!     `fill_pixel_count == 0`.
//!   - assertion (2) FAILS: `EventLogPane` is present.
//!     It goes GREEN only when the default index is corrected to `1` per
//!     §15.5 L6077 — i.e., it cannot pass while the user-visible default is
//!     still the Event Log. Diagnostic-first AP#15 shape.
//!
//! No `open_secondary_window` is used (documented blind spot): the
//! witness rides the in-process production paint walk through the
//! `HeadlessHarness`, the same proven shape as the Phase-4.4 seam.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::WidgetId;
use openapp_platform::headless::DEFAULT_SIZE;
use openapp_platform::WindowId;
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::WidgetApp;
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The two pane `type_name` strings this witness discriminates between.
///
/// Source of truth: each pane Widget's `Widget::type_name` impl —
/// `FrameFlameGraphPane` at `flame_graph.rs:1000`, `EventLogPane` at
/// `event_log.rs:196`. These are the `TAB_LABELS[1]` (the §15.5 default
/// we expect) and `TAB_LABELS[0]` (the HEAD default we expect to be
/// gone) panes respectively.
const FRAME_FLAME_GRAPH_PANE: &str = "FrameFlameGraphPane";
const EVENT_LOG_PANE: &str = "EventLogPane";

/// All 8 canonical pane `type_name` strings, in `active_tab` order, so
/// we can recognize "some pane painted" robustly (defensive guard
/// against a silently-broken harness/filter that would otherwise make
/// the EventLog-absent assertion pass vacuously).
const PANE_TYPE_NAMES: [&str; 8] = [
    "EventLogPane",            // 0 — EventLog (P4.27b)
    "FrameFlameGraphPane",     // 1 — FrameFlameGraph (P4.27b) — §15.5 default
    "SignalBacktracePane",     // 2 — SignalBacktrace (P4.27b)
    "HitTestPaneWidget",       // 3 — HitTest (P4.27c-1)
    "HitTestReplayPaneWidget", // 4 — HitTestReplay (P4.27c-1)
    "DirtyDiffPaneWidget",     // 5 — DirtyDiff (P4.27c-2)
    "SignalGraphPaneWidget",   // 6 — SignalGraph (P4.27c-1)
    "RepaintChainPaneWidget",  // 7 — RepaintChain (P4.27c-2)
];

/// One painted-pane observation extracted from the trace ring for a
/// single frame: the pane's resolved `type_name` plus the real pixel
/// work (`fill_pixel_count`) the runtime attributed to that pane's
/// `paint()` body during the frame.
struct PanePaint {
    type_name: String,
    fill_pixel_count: u64,
}

/// Drive ONE paint frame through the production runtime path for a
/// freshly-constructed `DevToolsRoot` — WITHOUT calling
/// `set_active_tab` — and return the list of pane paints the trace ring
/// shows occurred during this frame (post-`baseline` records).
///
/// This mirrors `pane_paints_for_active_tab` in
/// `seam_devtools_root_paints_only_active_pane_through_runtime.rs`
/// EXCEPT it never sets the active tab: it exercises the CONSTRUCTED
/// DEFAULT, which is the entire point of P4.7.0b.
///
/// Each returned `PanePaint` is one `widget::paint` companion-Event
/// record (`TraceKind::Event`, emitted at `runtime.rs:7878-7883` AFTER
/// the widget's `paint()` body) whose resolved `widget_id` maps through
/// `runtime.arena()` to a known pane `type_name`. The companion Event
/// (not the unconditional SpanEnter) is used so `fill_pixel_count`
/// witnesses REAL drawing — a pane that is merely WALKED but renders
/// zero pixels shows `fill_pixel_count == 0`.
fn default_view_pane_paints() -> Vec<PanePaint> {
    // Construct DevToolsRoot inside the on_main scope so its scope-local
    // Signals attach to the signals runtime correctly. NOTE: no
    // `set_active_tab` — we test the constructed default.
    let root = || {
        WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
            DevToolsRoot::new_for_test(
                openapp_platform::WindowId::MAIN,
                openapp_platform::WindowId::MAIN,
            )
        }))
    };
    let app = openapp_devtools::in_instrument_palette(WidgetApp::new(root));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };

    // Snapshot the trace ring's record count BEFORE the frame so we
    // compute the delta caused by THIS tick (the shared subscriber
    // accumulates records across all tests in the same process —
    // install_devtools' OnceLock idempotency).
    let baseline =
        openapp_devtools::with_current_subscriber(|sub| sub.records().count()).unwrap_or(0);

    // Drive one production frame:
    //   App::draw(MAIN, ...) → Runtime::layout → Runtime::paint →
    //   paint_subtree(root) → paint_subtree(active_pane via children()).
    let _ = harness.tick();

    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();

    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            // COMPANION Event record (runtime.rs:7878-7883), NOT the
            // SpanEnter (runtime.rs:7836-7840) which is emitted
            // unconditionally before the paint body and before the
            // skip_self check — that would prove only "walked", not
            // "painted pixels". The Event carries the per-widget
            // fill_pixel_count delta.
            .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
            .filter_map(|r| {
                let widget_id_field = r.fields.iter().find_map(|(k, v)| {
                    if k == "widget_id" {
                        if let OwnedFieldValue::U64(n) = v {
                            return NonZeroU64::new(*n);
                        }
                    }
                    None
                })?;
                let fill_pixel_count = r
                    .fields
                    .iter()
                    .find_map(|(k, v)| {
                        if k == "fill_pixel_count" {
                            if let OwnedFieldValue::U64(n) = v {
                                return Some(*n);
                            }
                        }
                        None
                    })
                    .unwrap_or(0);
                let widget_id = WidgetId::from_raw(widget_id_field);
                let widget = arena.get(widget_id)?;
                let name = widget.type_name();
                if PANE_TYPE_NAMES.contains(&name) {
                    Some(PanePaint {
                        type_name: name.to_string(),
                        fill_pixel_count,
                    })
                } else {
                    None
                }
            })
            .collect::<Vec<PanePaint>>()
    })
    .unwrap_or_default()
}

// ===========================================================================
// !! INTENTIONAL RED — AP#15 pixel-witness !!
//
// EXPECTED TO FAIL until Phase 4.7 card P4.7.0b lands.
//
// GAP: crates/openapp-devtools/src/inner/window_widget.rs:400 —
//   `active_tab: openapp_signals::Signal::new(0)` initializes a freshly-
//   constructed `DevToolsRoot` to tab 0 (`TAB_LABELS[0] = "EventLog"`).
//   ARCH §15.5 (live L6077, "**Frame Flame Graph.** The default view.")
//   mandates the Frame Flame Graph (`TAB_LABELS[1]`) as the default.
//
// WHY RED: a freshly-constructed `DevToolsRoot` (no `set_active_tab`)
//   driven through the production paint walk (App::draw → Runtime::tick)
//   paints `EventLogPane` and never `FrameFlameGraphPane`. The companion
//   `widget::paint` Event (runtime.rs:7878-7883) therefore records
//   fill_pixel_count for `EventLogPane`, not `FrameFlameGraphPane` →
//   assertion (1) FAILS (`FrameFlameGraphPane` fill == 0) and assertion
//   (2) FAILS (`EventLogPane` present). This is a REAL rendered observable
//   (per-widget `fill_pixel_count` from the runtime paint body), NOT a
//   return-value / trace-fired / NextWake proxy. It goes GREEN only when
//   `window_widget.rs:400` is corrected to default tab index 1 per §15.5.
//
// AP#18 REVERT-REPLAY: after P4.7.0b greens this, reverting the one-line
//   `window_widget.rs:400` default-index fix MUST turn this witness RED
//   again (the EventLog-default frame returns). If it stays GREEN after
//   revert, the witness has decoupled from the production default and must
//   be repaired, not the production code.
//
// DO NOT delete or `#[ignore]` this test. It is a frozen AP#15 witness.
//   Removing or ignoring it silently drops the §15.5 default-view contract.
//
// REGISTRY: docs/build/phase4.7/INDEX.md (card P4.7.0b).
// ===========================================================================
#[test]
fn devtools_default_view_paints_frame_flame_graph_through_runtime() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let painted = default_view_pane_paints();
        let painted_names: Vec<&str> = painted.iter().map(|p| p.type_name.as_str()).collect();

        // Defensive guard against a vacuously-passing test: SOME pane
        // must have painted through the runtime walk. If zero panes are
        // recorded, the harness/filter is broken and the EventLog-absent
        // assertion below would pass for the wrong reason. This guard is
        // GREEN at HEAD already (EventLogPane paints), so it does not
        // mask the card's real RED reason.
        assert!(
            !painted.is_empty(),
            "no DevTools pane painted through the production runtime walk — \
             the harness/filter is broken, not the default-view behavior. \
             Painted list: {painted_names:?}"
        );

        // (1) The §15.5 default view is the pane actually DRAWING PIXELS
        //     into a freshly-opened DevTools window body. Sum the
        //     per-widget fill_pixel_count the runtime measured across the
        //     FrameFlameGraphPane paint body; assert real fill happened.
        let flame_fill: u64 = painted
            .iter()
            .filter(|p| p.type_name.as_str() == FRAME_FLAME_GRAPH_PANE)
            .map(|p| p.fill_pixel_count)
            .sum();
        assert!(
            flame_fill >= 1,
            "[ARCH §15.5 L6077 — the default view] a freshly-constructed \
             DevToolsRoot (no set_active_tab) must PAINT the Frame Flame \
             Graph pane into the window body: expected \
             {FRAME_FLAME_GRAPH_PANE} with fill_pixel_count >= 1, got \
             fill={flame_fill}. At HEAD openapp_widget::build_arena::paint_build(|| DevToolsRoot::new_for_test(openapp_platform::WindowId::MAIN, openapp_platform::WindowId::MAIN)) defaults \
             active_tab to 0 (EventLog, window_widget.rs:400), so the \
             window opens on the Event Log and the Frame Flame Graph never \
             paints. Painted list: {painted_names:?}"
        );

        // (2) The window does NOT open on Event Log. With the P4.27c-2
        //     fix1 "only the active pane paints" contract, the ABSENCE of
        //     EventLogPane in the frame's painted-pane records is a real
        //     rendered fact.
        let event_log_painted = painted
            .iter()
            .any(|p| p.type_name.as_str() == EVENT_LOG_PANE);
        assert!(
            !event_log_painted,
            "[ARCH §15.5 L6077 — the default view] a freshly-opened \
             DevTools window must NOT open on the Event Log: \
             {EVENT_LOG_PANE} painted into the window body on the default \
             frame. §15.5 mandates the Frame Flame Graph (TAB_LABELS[1]) \
             as the default view, but at HEAD active_tab defaults to 0 = \
             EventLog (window_widget.rs:400). Painted list: {painted_names:?}"
        );
    });
}
