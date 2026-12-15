//! P4.7.9a — AP#15 RED structure-witness: the inspector lays out its
//! FIVE §15.5 core panes SIMULTANEOUSLY in one SplitView frame.
//!
//! # Whose card this proves (and why it lives with the P4.7.10 ship audit)
//!
//! This is the missing first witness named in the P4.7.10 ship-audit
//! card's §5 plan as
//! `witness_split_view_lays_out_five_core_regions_simultaneously`
//! (P4.7.10 card, §3 Step-1 first bullet + §5 re-run witness #1). P4.7.10
//! is the terminal Wave-4 ship card; its ACCEPTANCE is that the phase's
//! pixel/structure witnesses go GREEN at the dispatch HEAD — and the
//! single most load-bearing structural claim it must certify (INDEX
//! completion roster L505-547: "C7-views2/C38/C6 SplitView") is that the
//! five §15.5 panes render AT ONCE in a SplitView, NOT one active-tab
//! pane at a time. At the current HEAD that witness has NO authored test
//! file — the P4.7.9a SplitView mount has not landed, the inspector is
//! still the 8-tab single-active-body shell. This file is that witness:
//! the ship card cannot honestly return SHIP while this is RED, so the
//! ship card's own AP#15 obligation is to drive it.
//!
//! It is the structural complement of
//! `p4_7_9b_extra_surfaces_pixel_witness.rs` (which asserts the three
//! EXTRAS paint *alongside* the SplitView). 9b proves "extras not
//! dropped"; THIS file proves "the five CORE panes are laid out
//! simultaneously" — the SplitView's reason to exist.
//!
//! # Why this is a STRUCTURE/PIXEL WITNESS, not a mechanism witness
//!
//! It does NOT assert `TAB_LABELS.len() == 5` or "a `SplitView` symbol
//! exists" or "`active_tab` flipped" — those are the C7/C38/C6
//! source-presence conformance FLOORS the ship audit tabulates in its
//! Step 2, and per the Phase-4.4 BINDING a source-presence floor is
//! NEVER the acceptance proof. This drives a freshly-constructed
//! `DevToolsRoot` through the PRODUCTION runtime path (`App::draw →
//! Runtime::layout → Runtime::paint → paint_subtree` recursive
//! `Widget::children` walk) via the `HeadlessHarness`, then reads the
//! trace ring's per-widget `widget::paint` companion-Event records and
//! asserts WHICH panes actually drew pixels into the window body during
//! ONE frame. It reuses the exact production-shape harness shape of
//! `seam_devtools_root_paints_only_active_pane_through_runtime.rs` and
//! `p4_7_9b_extra_surfaces_pixel_witness.rs` (the
//! `PanePaint { type_name, fill_pixel_count }` shape, filtering
//! `widget::paint` Event records, resolving each `widget_id` through
//! `runtime.arena()`). No `open_secondary_window` (the documented
//! single-runtime blind spot).
//!
//! # The rendered fact it asserts
//!
//! In ONE production paint frame of a freshly-opened inspector, ALL FOUR
//! §15.5 core panes must paint real pixels into the window body
//! (`fill_pixel_count >= 1` each), because the flat 2D `Splitter` lays
//! them out at once for cross-referencing (Phase 5.4 4-core reconcile,
//! decision #1 — HitTestReplay rehomed to the Cmd+N popup):
//!
//!   1. `FrameFlameGraphPane`   (flame_graph.rs:1000)
//!   2. `DirtyDiffPaneWidget`   (dirty_diff.rs:544)
//!   3. `RepaintChainPaneWidget`(repaint_chain.rs:513)
//!   4. `SignalBacktracePane`   (signal_backtrace.rs:238)
//!
//! Each pane fills its body background unconditionally on paint, so a
//! live laid-out pane yields fill_pixel_count > 0. Asserting all four
//! in the SAME frame is exactly the "four split regions at once"
//! rendered geometry the card requires.
//!
//! # Why RED at HEAD for THIS card's documented spec-gap (not unrelated)
//!
//! At HEAD `DevToolsRoot::children` (`window_widget.rs:833-837`) yields
//! ONLY `active_pane_arena_id(self)` — the P4.27c-2 fix1 single-active-
//! body contract — and `__lay_out_children` (`:864-899`) returns a
//! single body rect for that one pane. So driving one production frame
//! paints EXACTLY ONE pane; at most one of the five `fill_for(...)`
//! reads is >= 1, the other four are 0. The "all five painted in one
//! frame" assertion FAILS. There is no `SplitView` to lay out five
//! regions at once: `TAB_LABELS` is still `[&str; 8]`
//! (`window_widget.rs:168`), the custom single-active-tab strip. This is
//! precisely the P4.7.9a gap (SplitView mount + `TAB_LABELS → [&str; 5]`)
//! the ship card must see closed; the test goes GREEN only when 9a lands
//! the SplitView that lays out the five core panes simultaneously.
//!
//! It is NOT RED for any unrelated reason: the harness path is the same
//! one the existing GREEN seam
//! `seam_devtools_root_paints_only_active_pane_through_runtime.rs` uses,
//! and the defensive "some surface painted" guard (below) is GREEN at
//! HEAD, so an absence/zero is a real rendered fact about the
//! single-active shell, not a broken harness.
//!
//! # Selection / drive note for the impl-card maker
//!
//! This file drives the freshly-constructed inspector and asserts the
//! five core panes paint AT ONCE — it deliberately does NOT call
//! `set_active_tab` to cycle panes (cycling one-at-a-time is exactly the
//! non-simultaneous shape the SplitView replaces). When 9a lands the
//! SplitView, the five core panes are children of the split and all
//! appear in the runtime walk of a single frame; the rendered assertion
//! (all five paint in one frame) stays fixed. Full RED-validation is
//! re-confirmed at impl-card start.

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

// SEAM-TEST-TAXONOMY: kind=ship-gate mechanism=structure-witness:painted-pane-set
// surface=devtools-splitview owner=P4.7.9a re-run-by=P4.7.10
// asserts=five-core-§15.5-panes-paint-in-one-production-frame

/// The FOUR §15.5 core panes the flat 2D `Splitter` lays out
/// simultaneously (ARCH §15.5 — Phase 5.4 4-core reconcile, decision #1).
/// Source of truth for each `type_name`:
///   FrameFlameGraphPane   — flame_graph.rs:1000
///   DirtyDiffPaneWidget   — dirty_diff.rs:544
///   RepaintChainPaneWidget— repaint_chain.rs:513
///   SignalBacktracePane   — signal_backtrace.rs:238
/// (HitTestReplay is NOT a core pane — it was rehomed to the Cmd+N popup.)
const FIVE_CORE_PANES: [&str; 4] = [
    "FrameFlameGraphPane",
    "DirtyDiffPaneWidget",
    "RepaintChainPaneWidget",
    "SignalBacktracePane",
];

/// All 8 canonical surface `type_name`s present at HEAD (five core +
/// three extras), so the defensive "some surface painted" guard
/// recognizes a live paint robustly and cannot pass vacuously.
const ALL_SURFACE_TYPE_NAMES: [&str; 8] = [
    "EventLogPane",
    "FrameFlameGraphPane",
    "SignalBacktracePane",
    "HitTestPaneWidget",
    "HitTestReplayPaneWidget",
    "DirtyDiffPaneWidget",
    "SignalGraphPaneWidget",
    "RepaintChainPaneWidget",
];

/// One painted-surface observation extracted from the trace ring for a
/// single frame: the surface's resolved `type_name` plus the real pixel
/// work (`fill_pixel_count`) the runtime attributed to that surface's
/// `paint()` body during the frame.
struct PanePaint {
    type_name: String,
    fill_pixel_count: u64,
}

/// Drive ONE paint frame of a freshly-constructed inspector through the
/// production runtime path, returning the list of surface paints the
/// trace ring shows occurred during this frame (post-`baseline`
/// records).
///
/// Mirrors `pane_paints_for_active_tab` in
/// `seam_devtools_root_paints_only_active_pane_through_runtime.rs` and
/// `select_extra_and_frame` in `p4_7_9b_extra_surfaces_pixel_witness.rs`.
fn paints_in_one_frame() -> Vec<PanePaint> {
    // A freshly-constructed inspector — no set_active_tab cycling. With
    // the SplitView (9a) this lays out all five core panes; at HEAD it
    // is the single-active-body shell.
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
    //   paint_subtree(root) → paint_subtree(each laid-out pane via children()).
    let _ = harness.tick();

    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();

    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            // COMPANION Event record (runtime.rs widget::paint Event), NOT
            // the SpanEnter which is emitted unconditionally before the
            // paint body — that would prove only "walked", not "painted
            // pixels". The Event carries the per-widget fill_pixel_count.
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
                if ALL_SURFACE_TYPE_NAMES.contains(&name) {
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

/// Sum the per-widget fill_pixel_count the runtime measured across the
/// named surface's paint body during the frame.
fn fill_for(painted: &[PanePaint], type_name: &str) -> u64 {
    painted
        .iter()
        .filter(|p| p.type_name.as_str() == type_name)
        .map(|p| p.fill_pixel_count)
        .sum()
}

/// AP#15 RED structure-witness for P4.7.9a (re-run by the P4.7.10 ship
/// audit, §5 witness #1): the SplitView lays out all FIVE §15.5 core
/// panes SIMULTANEOUSLY in one production frame.
///
/// RED at HEAD: `DevToolsRoot::children` (window_widget.rs:833-837)
/// yields only the single active pane, so one frame paints exactly one
/// pane — at most one of the five fills is >= 1. GREEN only when 9a
/// lands the SplitView that lays out the five core regions at once.
#[test]
fn devtools_split_view_lays_out_five_core_regions_simultaneously_through_runtime() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let painted = paints_in_one_frame();
        let painted_names: Vec<&str> = painted.iter().map(|p| p.type_name.as_str()).collect();

        // Defensive guard against a vacuously-passing test: SOME surface
        // must have painted through the runtime walk. If zero surfaces
        // are recorded, the harness/filter is broken and the assertion
        // below would not exercise the card's real RED reason. This guard
        // is GREEN at HEAD already (the single active pane paints), so it
        // does not mask the card's RED reason.
        assert!(
            !painted.is_empty(),
            "no DevTools surface painted through the production runtime walk — \
             the harness/filter is broken, not the SplitView layout. \
             Painted: {painted_names:?}"
        );

        // THE RENDERED FACT: all five §15.5 core panes paint pixels into
        // the window body in the SAME production frame — the SplitView's
        // "five split regions laid out at once" geometry. RED at HEAD:
        // the single-active-body children() contract
        // (window_widget.rs:833-837) paints exactly ONE pane per frame,
        // so four of the five fills are 0.
        let mut painted_core: Vec<&str> = Vec::new();
        let mut missing_core: Vec<&str> = Vec::new();
        for pane in FIVE_CORE_PANES {
            if fill_for(&painted, pane) >= 1 {
                painted_core.push(pane);
            } else {
                missing_core.push(pane);
            }
        }

        assert!(
            missing_core.is_empty(),
            "[P4.7.9a SplitView — ARCH §15.5 L6075-6087, INDEX completion \
             roster L505-547 'C7-views2/C38/C6 SplitView'; re-run by the \
             P4.7.10 ship audit, §5 witness #1] the inspector must lay out \
             ALL FIVE §15.5 core panes SIMULTANEOUSLY in one production \
             frame (each painting fill_pixel_count >= 1). \
             Painted core panes this frame: {painted_core:?}. \
             MISSING (fill == 0): {missing_core:?}. \
             At HEAD the single-active-body children() contract \
             (window_widget.rs:833-837) paints EXACTLY ONE pane per frame \
             and TAB_LABELS is still [&str; 8] (window_widget.rs:168) — \
             there is no SplitView, so five regions cannot be laid out at \
             once. All painted surfaces this frame: {painted_names:?}."
        );
    });
}
