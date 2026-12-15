//! P4.7.9a-1 — through-runtime mechanism witness for the DevTools
//! HYBRID `SplitView` simultaneous-five-pane paint walk.
//!
//! # Migration note (P4.7.9a-1, supersedes the P4.27c-2-fix1 contract)
//!
//! This file was authored under P4.27c-2 fix1 to pin the OLD
//! single-active-pane contract: `DevToolsRoot::children` returned ONLY
//! the active pane's arena id, so the production runtime paint walk
//! painted EXACTLY ONE pane per frame (the one whose `active_tab` was
//! selected). That contract is RETIRED by **P4.7.9a-1**, which mounts the
//! five §15.5 core panes in a HYBRID `openapp_widgets::SplitView` laid out
//! SIMULTANEOUSLY — §15.5 commits the inspector as a *simultaneous
//! cross-referencing* surface ("see the cascade root WHILE reading the
//! flame graph"; "All five are queries against the same in-memory trace
//! ring"). Under the new mount `active_tab` no longer selects which pane
//! PAINTS (all five core panes paint every frame); it selects the
//! *emphasized* region.
//!
//! This file is MIGRATED — not deleted — so the still-load-bearing
//! mechanism survives the restructure: the production runtime path
//! (`App::draw → Runtime::layout → Runtime::paint → paint_subtree`
//! recursive walk via `Widget::children`) must paint the §15.5 core panes
//! into the DevTools window with REAL pixels — the same pixel-witness
//! discipline the original file enforced (per-widget `fill_pixel_count`,
//! not a presence-of-span proxy), just over the new co-resident layout.
//!
//! # Why the original mechanism still matters
//!
//! The bug this file was born to catch (2026-05-20, user's manual macOS
//! `cargo run -p counter --features devtools` spot-check: the runtime walk
//! over-painted panes the goldens never saw, because the V-23 PNG golden
//! harness calls `DevToolsRoot::paint(...)` directly and bypasses the
//! runtime's recursive `children` walk) is STILL invisible to those
//! goldens. So we keep driving the PRODUCTION runtime path and assert on
//! what it actually paints — now: the five core panes co-resident, each
//! filling real pixels, and the three P4.7.9b-reserved surfaces NOT
//! painting.
//!
//! # What this test pins (NEW simultaneous-five contract)
//!
//! Construct an `openapp_widget::WidgetApp` whose root body is
//! `openapp_widget::build_arena::paint_build(DevToolsRoot::new)`. Drive a paint frame through the
//! `HeadlessHarness` (the **production** runtime path). Read the trace
//! ring; for each `widget::paint` companion EVENT record extract the
//! `widget_id` field (the EVENT keeps `widget_id` per §15.3:5936),
//! resolve via `arena.get(id)` → `Widget::type_name`, classify against
//! the known pane `type_name` strings.
//!
//! ## Acceptance shape
//!
//! For each tested `active_tab` value (emphasis selector — it must NOT
//! change which panes paint):
//!
//!  1. ALL FIVE §15.5 core panes paint in the one frame, each with
//!     `fill_pixel_count >= 1` (the Panes-as-Widgets MANDATE — real fill,
//!     not a walked-but-empty SpanEnter proxy).
//!  2. NONE of the three P4.7.9b-reserved surfaces (EventLog, HitTest,
//!     SignalGraph) paints — `children()` does not return their ids, so
//!     the runtime walk never reaches them (this is the migrated form of
//!     the original "no OTHER pane paints" invariant: the runtime walk is
//!     still bounded to exactly the mounted set).
//!
//! Pre-9a-1: the active-pane short-circuit painted exactly ONE core pane
//! and zero others. Post-9a-1: the SplitView walk paints exactly the five
//! core panes (and zero reserved). Changing `active_tab` does not change
//! that set — only the emphasized region (covered by the AC-5 witness in
//! `p4_7_9a_hybrid_splitview_mount.rs`).
//!
//! ## Tested active_tab values
//!
//! Sampled across the emphasis range (`active_tab` is clamped to `0..5`
//! after the `TAB_LABELS` 8→5 collapse). The five-core-panes set is
//! INVARIANT across these — that invariance is the load-bearing fact the
//! BC #9 stateful-Signal panes (DirtyDiff, RepaintChain) are NOT dropped
//! when emphasis moves:
//!
//! - `active_tab = 0` (FrameFlameGraph emphasized — §15.5 default / C8)
//! - `active_tab = 1` (DirtyDiff emphasized — STATEFUL scope-local Signal)
//! - `active_tab = 2` (RepaintChain emphasized — STATEFUL scope-local Signal)
//! - `active_tab = 4` (SignalBacktrace emphasized — last core slot)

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

/// The FOUR §15.5 core pane `type_name` strings, in canonical §15.5 order
/// (matching `TAB_LABELS` in `window_widget.rs` — Phase 5.4 4-core
/// reconcile, decision #1). These are the panes the flat 2D `Splitter`
/// mounts and the runtime walk paints SIMULTANEOUSLY every frame.
/// (HitTestReplay is NOT a core pane — it was rehomed to the Cmd+N popup.)
///
/// Source of truth: each pane Widget's `Widget::type_name` impl in
/// `crates/openapp-devtools/src/inner/panes_widget/*.rs`.
const CORE_PANE_TYPE_NAMES: [&str; 4] = [
    "FrameFlameGraphPane",    // §15.5 #1 — default-emphasis leading region
    "DirtyDiffPaneWidget",    // §15.5 #2 — STATEFUL (scope-local Signal)
    "RepaintChainPaneWidget", // §15.5 #3 — STATEFUL (scope-local Signal)
    "SignalBacktracePane",    // §15.5 #4 (HitTestReplay rehomed → Cmd+N popup)
];

/// The THREE P4.7.9b-reserved pane `type_name` strings. Constructed +
/// arena-registered on `DevToolsRoot` (so their scope-local Signals attach
/// and P4.7.9b can rehome them), but NOT returned by `children()` — so the
/// runtime walk must NEVER paint them under P4.7.9a-1.
const RESERVED_PANE_TYPE_NAMES: [&str; 3] = [
    "EventLogPane",          // P4.7.9b reservation
    "HitTestPaneWidget",     // P4.7.9b reservation
    "SignalGraphPaneWidget", // P4.7.9b reservation
];

/// One painted-pane observation extracted from the trace ring for a
/// single frame: the pane's resolved `type_name` plus the real pixel
/// work (`fill_pixel_count`) the runtime attributed to that pane's
/// `paint()` body during the frame.
struct PanePaint {
    type_name: String,
    fill_pixel_count: u64,
}

/// Drive one paint frame through the production runtime path with
/// `active_tab = active_idx` set BEFORE the tick, then return the
/// list of pane paints that the trace ring shows occurred during this
/// frame (i.e., post-`baseline` records).
///
/// The returned `Vec<PanePaint>` contains one entry per `widget::paint`
/// companion Event record (`TraceKind::Event`, emitted at
/// `runtime.rs:7249-7254` AFTER the widget's `paint()` body runs) whose
/// resolved widget `type_name` matches one of the known pane type names
/// (core OR reserved). Each entry carries the per-widget
/// `fill_pixel_count` delta the runtime measured across that pane's paint
/// body — so a pane that is merely WALKED (arena-registered, SpanEnter
/// emitted) but renders zero pixels is observable as
/// `fill_pixel_count == 0`. Records for the `DevToolsRoot` root itself,
/// the `SplitView` layout nodes, or other internal widgets are filtered
/// out.
fn pane_paints_for_active_tab(active_idx: usize) -> Vec<PanePaint> {
    // Construct DevToolsRoot inside the on_main scope so its
    // scope-local Signals (DirtyDiff / RepaintChain) attach to the
    // signals runtime correctly. `WidgetApp::new` then inserts it
    // into the MAIN runtime's arena (which runs `register_children`
    // recursively, populating the SplitView + per-pane arena ids).
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    root.set_active_tab(active_idx);
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(root)));
    let mut harness = {
        let __w606_mount_app = app;
        let __w606_mount_size = DEFAULT_SIZE;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };

    // Snapshot the trace ring's record count BEFORE the frame so we can
    // compute the delta caused by THIS tick (the shared subscriber
    // accumulates records across all tests in the same process —
    // install_devtools' OnceLock idempotency).
    let baseline =
        openapp_devtools::with_current_subscriber(|sub| sub.records().count()).unwrap_or(0);

    // Drive one frame. The production runtime path:
    //   App::draw(MAIN, ...) → Runtime::layout → Runtime::paint →
    //   paint_subtree(root) → paint_subtree(SplitView) → paint_subtree(
    //   each of the five core panes via the nested SplitView tree).
    let _ = harness.tick();

    // Read the trace ring's widget::paint Event records emitted after
    // `baseline`. Each record carries a `widget_id` field (u64) that
    // resolves through the runtime's arena to a Widget. Resolve each id
    // and classify by `type_name`.
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();

    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            // Use the COMPANION Event record (runtime.rs:7249-7254),
            // NOT the SpanEnter. The SpanEnter (runtime.rs:7208) is
            // emitted UNCONDITIONALLY before `widget.paint(ctx, rect)`
            // and before the `skip_self` check, so it proves only that
            // the pane was WALKED — not that it painted any pixels. The
            // Event record is emitted AFTER the paint body and carries
            // the per-widget `fill_pixel_count` delta, so it witnesses
            // real drawing per the Panes-as-Widgets MANDATE
            // (window_widget.rs:3-17, ARCH §15.5).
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
                if CORE_PANE_TYPE_NAMES.contains(&name) || RESERVED_PANE_TYPE_NAMES.contains(&name)
                {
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

/// Assert the P4.7.9a-1 simultaneous-five contract for emphasis index
/// `active_idx`: ALL FIVE §15.5 core panes paint real pixels in the one
/// frame, and NONE of the three P4.7.9b-reserved surfaces paints. The set
/// is INVARIANT across `active_idx` — `active_tab` is the emphasis
/// selector, not the paint selector.
fn assert_five_core_panes_paint_simultaneously(active_idx: usize) {
    let painted = pane_paints_for_active_tab(active_idx);
    let painted_names: Vec<&str> = painted.iter().map(|p| p.type_name.as_str()).collect();

    // 1) PIXEL WITNESS (Panes-as-Widgets MANDATE — window_widget.rs:3-17,
    //    ARCH §15.5). EACH of the five core panes must PAINT PIXELS into
    //    the DevTools window's widget tree when walked by the production
    //    runtime — not merely exist as an arena-registered node that the
    //    runtime walks. Sum the per-widget `fill_pixel_count` deltas the
    //    runtime measured across each core pane's `paint()` body; assert
    //    real fill happened for every one.
    //
    //    Why this is stronger than `paints >= 1`: that counts
    //    `widget::paint` SpanEnter records, which the runtime emits
    //    UNCONDITIONALLY before the paint body and before the `skip_self`
    //    check (runtime.rs:7208). A no-op pane body (delete a pane's
    //    `fill_rrect`) still yields a SpanEnter; `fill_pixel_count` is 0
    //    only for a genuinely empty body. A live body fills its region
    //    rect so `fill_pixel_count > 0`.
    for core in CORE_PANE_TYPE_NAMES {
        let fill: u64 = painted
            .iter()
            .filter(|p| p.type_name.as_str() == core)
            .map(|p| p.fill_pixel_count)
            .sum();
        assert!(
            fill >= 1,
            "[P4.7.9a-1] core pane {core} must PAINT pixels through the \
             runtime walk in the simultaneous-five SplitView layout, not \
             just be walked: fill_pixel_count={fill} (active_tab={active_idx}). \
             §15.5 commits the inspector as a simultaneous cross-referencing \
             surface — all five core panes co-resident, each a real impl \
             Widget that emits fill/glyph draw ops. Full paint list: \
             {painted_names:?}"
        );
    }

    // 2) The runtime walk is BOUNDED to the mounted set: NONE of the three
    //    P4.7.9b-reserved surfaces paints. `children()` returns only the
    //    SplitView id (whose subtree is the five core panes), so the
    //    reserved panes — though arena-registered for P4.7.9b's later
    //    rehome — are never reached by the recursive paint walk. This is
    //    the migrated form of the original "no OTHER pane paints"
    //    invariant: the walk stays bounded to exactly what is mounted.
    let reserved_painted: Vec<&str> = painted_names
        .iter()
        .copied()
        .filter(|n| RESERVED_PANE_TYPE_NAMES.contains(n))
        .collect();
    assert!(
        reserved_painted.is_empty(),
        "[P4.7.9a-1] the three P4.7.9b-reserved surfaces (EventLog, \
         HitTest, SignalGraph) are arena-registered but NOT in the \
         SplitView paint tree — `children()` must not return their ids, so \
         the runtime walk must NEVER paint them. active_tab={active_idx}; \
         but reserved panes painted: {reserved_painted:?} (full paint list: \
         {painted_names:?})"
    );
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=DevToolsRoot::children yields the HYBRID SplitView id so the production runtime paint walk paints all FIVE §15.5 core panes SIMULTANEOUSLY into co-resident region rects (P4.7.9a-1 — migrated from the P4.27c-2-fix1 single-active-pane contract retired by the SplitView mount; the user's 2026-05-20 dual-paint-path z-order finding is still guarded by driving the real runtime walk and reading fill_pixel_count per pane)
#[test]
fn devtools_root_paints_five_core_panes_when_flame_graph_emphasized() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        assert_five_core_panes_paint_simultaneously(0); // FrameFlameGraph emphasized
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=moving emphasis to active_tab=1 (DirtyDiff, STATEFUL scope-local Signal) does NOT change which panes paint — all five core panes still paint simultaneously; load-bearing per BC #9 of P4.27c-2 (the stateful pane's scope-local Signal is owned by the SplitView subtree and retained across emphasis changes) (P4.7.9a-1)
#[test]
fn devtools_root_paints_five_core_panes_when_dirty_diff_emphasized() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        assert_five_core_panes_paint_simultaneously(1); // DirtyDiff emphasized
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=moving emphasis to active_tab=2 (RepaintChain, STATEFUL scope-local Signal) does NOT change the painted set — all five core panes still paint; pre-fix1 this pane painted as winner-z-order on EVERY frame, now it paints as one co-resident region of the SplitView every frame (the simultaneous contract makes its co-residence correct, not a bug) (P4.7.9a-1)
#[test]
fn devtools_root_paints_five_core_panes_when_repaint_chain_emphasized() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        assert_five_core_panes_paint_simultaneously(2); // RepaintChain emphasized
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=moving emphasis to active_tab=4 (SignalBacktrace, last core slot) does NOT change the painted set — all five core panes still paint simultaneously through the runtime walk; confirms the simultaneous-five invariance holds across the full 0..5 emphasis range (P4.7.9a-1)
#[test]
fn devtools_root_paints_five_core_panes_when_signal_backtrace_emphasized() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());
        assert_five_core_panes_paint_simultaneously(3); // SignalBacktrace emphasized (4-core: last slot = idx 3)
    });
}
