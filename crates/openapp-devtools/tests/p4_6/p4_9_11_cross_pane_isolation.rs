//! **P4.9.11 / dt-xpane-6 — cross-pane state-isolation e2e (MIGRATED to the
//! P4.7.9a-1 HYBRID `SplitView` simultaneous-five layout).**
//!
//! # Migration note (P4.7.9a-1)
//!
//! This file was authored for the P4.27c-2-fix1 single-active-pane contract
//! (`DevToolsRoot::children` yields only the active pane; one pane paints per
//! frame). **P4.7.9a-1** mounts the five §15.5 core panes in a
//! `openapp_widgets::SplitView` laid out SIMULTANEOUSLY — all five paint every
//! frame; `active_tab` is now the EMPHASIS selector, not the paint selector.
//! Both halves are MIGRATED to that contract; the load-bearing invariants are
//! PRESERVED, not weakened:
//!
//! **D1 — every emphasis lights the right panes.** Pre-9a-1: one pane per
//! tab. Post-9a-1: the core panes are co-resident every frame and the three
//! P4.7.9b-reserved surfaces (EventLog / HitTest / SignalGraph) do NOT paint.
//! (w5-68: emphasis moves through Cmd+1..4 — du-03 retired the tab strip — and
//! each frame is painted with full damage, since partial repaint skips a clean
//! pane's paint record.)
//! D1 now asserts that exact set across the full emphasis range, each core pane
//! with `fill_pixel_count >= 1` (the SAME real-fill witness, now over the
//! simultaneous layout) and zero reserved panes.
//!
//! **D2 — a stateful pane's scope-local Signal survives an emphasis round-trip.**
//! `DirtyDiffPaneWidget` + `RepaintChainPaneWidget` carry scope-local Signals
//! (the pivot / the pinned-span). BC #9 of P4.27c-2 requires these to NOT be
//! dropped/reconstructed as the user navigates. Under the SplitView the panes
//! are owned by the SplitView subtree and always painted; D2 sets the
//! scope-local state, moves EMPHASIS away (Cmd+1) and back (Cmd+N) through the
//! production `Runtime::dispatch_event` path, and asserts the state SURVIVED —
//! observed through the same pane instance the arena retains.
//!
//! # Through-runtime drive (cites P4.9.7 dispatch harness, D4)
//!
//! Both halves drive the production `HeadlessHarness::dispatch_event` +
//! `tick()` path. No hand-built `PaintCtx::new`.

#![forbid(unsafe_code)]

use openapp_devtools::{
    install_devtools_with, DevToolsConfig, DevToolsRoot, DirtyDiffPaneWidget, DirtyDiffPivot,
    RepaintChainPaneWidget,
};
use openapp_geo::{Point, WidgetId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::WidgetApp;
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The FOUR §15.5 core pane `type_name` strings the flat 2D `Splitter` mounts
/// and the runtime walk paints SIMULTANEOUSLY every frame — LOCK-STEP with
/// `DevToolsRoot::TAB_LABELS` (Phase 5.4 4-core reconcile, decision #1), and
/// with the sibling seam files. (HitTestReplay is NOT a core pane — it was
/// rehomed to the Cmd+N popup.)
const CORE_PANE_TYPE_NAMES: [&str; 4] = [
    "FrameFlameGraphPane",    // 0 — §15.5 #1 (default emphasis / C8)
    "DirtyDiffPaneWidget",    // 1 — §15.5 #2 (STATEFUL — pivot Signal)
    "RepaintChainPaneWidget", // 2 — §15.5 #3 (STATEFUL — pinned-span Signal)
    "SignalBacktracePane",    // 3 — §15.5 #4 (HitTestReplay rehomed → Cmd+N popup)
];

/// The THREE P4.7.9b-reserved surfaces: arena-registered but NOT in the
/// SplitView paint tree, so the runtime walk must never paint them.
const RESERVED_PANE_TYPE_NAMES: [&str; 3] =
    ["EventLogPane", "HitTestPaneWidget", "SignalGraphPaneWidget"];

const N_TABS: usize = CORE_PANE_TYPE_NAMES.len();

/// One painted-pane observation: the pane's resolved `type_name` + the real
/// pixel work (`fill_pixel_count`) the runtime attributed to its paint body.
struct PanePaint {
    type_name: String,
    fill_pixel_count: u64,
}

/// Read the trace ring's current record count (baseline for delta scoping).
fn paint_record_baseline() -> usize {
    openapp_devtools::with_current_subscriber(|sub| sub.records().count()).unwrap_or(0)
}

/// Collect the pane paints (type_name + fill_pixel_count) the runtime emitted
/// SINCE `baseline`, resolving each `widget::paint` companion Event's
/// `widget_id` field through the arena (the Event record carries the per-widget
/// fill delta, witnessing real drawing, not just an arena walk). Returns both
/// core and reserved panes (callers classify).
fn pane_paints_since(harness: &HeadlessHarness<WidgetApp>, baseline: usize) -> Vec<PanePaint> {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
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
                let widget = arena.get(WidgetId::from_raw(widget_id_field))?;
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

/// Move emphasis to core pane `idx` through the production door (Cmd+`idx+1`;
/// du-03 retired the tab strip this used to click), then paint ONE frame with
/// the runtime's full-viewport damage and collect every pane that painted.
/// Under partial repaint a clean pane is damage-skipped and emits no
/// `widget::paint` record, so "the set that paints" is a full-damage question
/// (w5-68).
fn emphasize_tab_and_collect(
    harness: &mut HeadlessHarness<WidgetApp>,
    idx: usize,
) -> Vec<PanePaint> {
    cmd_n(harness, idx + 1);
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .arm_fault_force_full_clear();
    let baseline = paint_record_baseline();
    let _ = harness.tick();
    pane_paints_since(harness, baseline)
}

// ════════════════════════════════════════════════════════════════════════
//  D1 — the simultaneous-five layout paints exactly the five core panes
//       across the full emphasis range, and zero reserved panes
// ════════════════════════════════════════════════════════════════════════

// SEAM-WITNESS-REVERT-ARM: revert DevToolsRoot::children to the single-active-pane short-circuit (active_pane_arena_id) → only ONE core pane paints per frame → D1 RED for every emphasis index (the other four core panes have fill_pixel_count==0). Re-mounting the SplitView re-GREENs.
// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=ship-gate; mechanism=across the full emphasis range, the HYBRID SplitView paint walk paints all FIVE §15.5 core panes SIMULTANEOUSLY (each fill_pixel_count >= 1) and ZERO of the three P4.7.9b-reserved surfaces — driven through Runtime::dispatch_event tab clicks; the simultaneous-five set is INVARIANT under active_tab (which is now the emphasis selector) (dt-xpane-6 D1, migrated for P4.7.9a-1, cites P4.9.7 dispatch harness D4)
#[test]
fn split_view_paints_five_core_panes_across_emphasis_range() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let app = openapp_devtools::in_instrument_palette(WidgetApp::new(|| {
            WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        }));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        // First tick populates WidgetBounds + DevToolsRoot::last_painted_bounds
        // so the click handler has geometry to hit-test against.
        let _ = harness.tick();

        // Drive every emphasis index (0..5). The painted SET must be invariant:
        // all five core panes paint, none of the reserved surfaces.
        for idx in 0..N_TABS {
            let painted = emphasize_tab_and_collect(&mut harness, idx);
            let names: Vec<&str> = painted.iter().map(|p| p.type_name.as_str()).collect();

            // Each core pane PAINTS PIXELS (fill_pixel_count >= 1) this frame.
            for core in CORE_PANE_TYPE_NAMES {
                let fill: u64 = painted
                    .iter()
                    .filter(|p| p.type_name == core)
                    .map(|p| p.fill_pixel_count)
                    .sum();
                assert!(
                    fill >= 1,
                    "[dt-xpane-6 D1] core pane {core} must PAINT pixels in the \
                     simultaneous-five layout (emphasis idx={idx}): \
                     fill_pixel_count={fill}. Full paint list: {names:?}"
                );
            }

            // ZERO reserved panes paint (the walk is bounded to the SplitView).
            let reserved: Vec<&str> = names
                .iter()
                .copied()
                .filter(|n| RESERVED_PANE_TYPE_NAMES.contains(n))
                .collect();
            assert!(
                reserved.is_empty(),
                "[dt-xpane-6 D1] emphasis idx={idx}: the three P4.7.9b-reserved \
                 surfaces must NOT paint (children() returns only the SplitView \
                 id). Reserved painted: {reserved:?} (full list: {names:?})."
            );
        }
    });
}

// ════════════════════════════════════════════════════════════════════════
//  D2 — scope-local Signal survives an emphasis round-trip
// ════════════════════════════════════════════════════════════════════════

/// Resolve the arena `WidgetId` of the core pane whose `type_name` is
/// `expected`. Request a complete paint so this lookup observes every mounted
/// pane even when the preceding frame left only a subset dirty.
fn core_pane_id(harness: &mut HeadlessHarness<WidgetApp>, expected: &str) -> WidgetId {
    harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .mark_root_paint_dirty_window_scoped();
    let baseline = paint_record_baseline();
    let _ = harness.tick();
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    openapp_devtools::with_current_subscriber(|sub| {
        sub.records()
            .skip(baseline)
            .filter(|r| r.kind == TraceKind::Event && r.name == "widget::paint")
            .find_map(|r| {
                let id_field = r.fields.iter().find_map(|(k, v)| {
                    if k == "widget_id" {
                        if let OwnedFieldValue::U64(n) = v {
                            return NonZeroU64::new(*n);
                        }
                    }
                    None
                })?;
                let id = WidgetId::from_raw(id_field);
                let w = arena.get(id)?;
                if w.type_name() == expected {
                    Some(id)
                } else {
                    None
                }
            })
    })
    .flatten()
    .unwrap_or_else(|| {
        panic!("[dt-xpane-6 D2] could not resolve arena id for core pane {expected}")
    })
}

/// Move emphasis to tab `digit-1` via the production Cmd+`digit` accelerator
/// path (the keyboard navigation P4.30/P4.7.9a-1 wired), then tick.
fn cmd_n(harness: &mut HeadlessHarness<WidgetApp>, digit: usize) {
    let keydown = openapp_platform::input_recipe::KeyDown {
        key: Key::Character(digit.to_string()),
        modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
        repeat: false,
    }
    .build();
    let _ = harness.dispatch_event(&keydown);
    let _ = harness.tick();
}

// SEAM-WITNESS-REVERT-ARM: mutate the SplitView mount / register_children to RECONSTRUCT a stateful pane (dropping its scope-local Signal) on each emphasis change → the pivot/pinned-span resets after the round-trip → D2 RED. Under the shipped SplitView the panes are owned by the subtree and retained, so the state survives.
// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=mechanism-witness; mechanism=DirtyDiff's pivot Signal + RepaintChain's pinned-span Signal — set, then move EMPHASIS away (Cmd+1) and back (Cmd+2/Cmd+N) through Runtime::dispatch_event, and the scope-local state SURVIVES the round-trip (the SplitView subtree owns the panes; emphasis change must NOT drop their scope-local Signals — BC #9 of P4.27c-2) (dt-xpane-6 D2, migrated for P4.7.9a-1)
#[test]
fn pane_scope_local_state_survives_emphasis_round_trip() {
    on_main(|| {
        let _ = install_devtools_with(DevToolsConfig::default());

        let app = openapp_devtools::in_instrument_palette(WidgetApp::new(|| {
            WidgetApp::root(openapp_widget::build_arena::paint_build(|| {
                DevToolsRoot::new_for_test(
                    openapp_platform::WindowId::MAIN,
                    openapp_platform::WindowId::MAIN,
                )
            }))
        }));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = DEFAULT_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = harness.tick();

        // Both stateful panes paint every frame now — resolve their ids directly.
        let dirty_id = core_pane_id(&mut harness, "DirtyDiffPaneWidget");
        let repaint_id = core_pane_id(&mut harness, "RepaintChainPaneWidget");

        // ── Set RepaintChain's scope-local pinned-span via the public setter ──
        {
            let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let arena = runtime.arena();
            let repaint = arena
                .get(repaint_id)
                .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<RepaintChainPaneWidget>())
                .expect("RepaintChainPaneWidget downcast");
            assert_eq!(
                repaint.pinned(),
                None,
                "[dt-xpane-6 D2] RepaintChain pin starts at None (default)."
            );
            repaint.pin(openapp_trace::SpanId::synthetic(424242));
            assert_eq!(
                repaint.pinned(),
                Some(openapp_trace::SpanId::synthetic(424242)),
                "[dt-xpane-6 D2] RepaintChain pin was set."
            );
        }

        // ── Set DirtyDiff's pivot to BySignal via the PRODUCTION chip-strip
        //    click, computed from the pane's REAL absolute bounds (the runtime
        //    records them in the WidgetBounds sidecar after the tick). This is
        //    robust to the SplitView region geometry — no hard-coded body rect. ─
        let dirty_bounds = harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .bounds_prev_for_test_support(dirty_id)
            .expect("[dt-xpane-6 D2] DirtyDiff pane must have recorded bounds after a tick");
        // Chip strip geometry (dirty_diff.rs: PADDING=8, HEADER_HEIGHT=22,
        // TOGGLE_HEIGHT=24, TOGGLE_TOTAL_WIDTH=240). The "By signal" (right)
        // chip center is at strip.x + 0.75*240, strip.y + (24-4)/2.
        const DD_PADDING: f32 = 8.0;
        const DD_HEADER_HEIGHT: f32 = 22.0;
        const DD_TOGGLE_HEIGHT: f32 = 24.0;
        const DD_TOGGLE_TOTAL_WIDTH: f32 = 240.0;
        let chip_click = Point::new(
            dirty_bounds.origin.x + DD_PADDING + DD_TOGGLE_TOTAL_WIDTH * 0.75,
            dirty_bounds.origin.y + DD_PADDING + DD_HEADER_HEIGHT + (DD_TOGGLE_HEIGHT - 4.0) / 2.0,
        );
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: chip_click,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = harness.tick();
        {
            let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
            let arena = runtime.arena();
            let dirty = arena
                .get(dirty_id)
                .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<DirtyDiffPaneWidget>())
                .expect("DirtyDiffPaneWidget downcast");
            assert_eq!(
                dirty.pivot(),
                DirtyDiffPivot::BySignal,
                "[dt-xpane-6 D2] precondition: the chip-strip click must flip the \
                 DirtyDiff pivot to BySignal through the production dispatch path \
                 before the round-trip (click computed from the pane's real \
                 SplitView bounds {dirty_bounds:?}). Got {:?}.",
                dirty.pivot()
            );
        }

        // ── Emphasis round-trip: Cmd+1 (FrameFlameGraph) → Cmd+2 (DirtyDiff) →
        //    Cmd+3 (RepaintChain), all through the production accelerator path ──
        cmd_n(&mut harness, 1); // emphasis away to FrameFlameGraph
        cmd_n(&mut harness, 2); // back toward DirtyDiff
        cmd_n(&mut harness, 3); // and RepaintChain

        // ── Assert BOTH scope-local Signals SURVIVED the round-trip ────────
        let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        let arena = runtime.arena();

        let dirty = arena
            .get(dirty_id)
            .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<DirtyDiffPaneWidget>())
            .expect("DirtyDiffPaneWidget still in arena after round-trip");
        assert_eq!(
            dirty.pivot(),
            DirtyDiffPivot::BySignal,
            "[dt-xpane-6 D2] the DirtyDiff pivot scope-local Signal must SURVIVE the \
             emphasis round-trip (set BySignal → Cmd+1 away → Cmd+2 back). It reset \
             to {:?} — the SplitView mount dropped/reconstructed the pane's \
             scope-local Signal (BC #9 violation).",
            dirty.pivot()
        );

        let repaint = arena
            .get(repaint_id)
            .and_then(|w| (w as &dyn ::std::any::Any).downcast_ref::<RepaintChainPaneWidget>())
            .expect("RepaintChainPaneWidget still in arena after round-trip");
        assert_eq!(
            repaint.pinned(),
            Some(openapp_trace::SpanId::synthetic(424242)),
            "[dt-xpane-6 D2] the RepaintChain pinned-span scope-local Signal must \
             SURVIVE the emphasis round-trip. It reset to {:?} — the scope-local \
             Signal was dropped across the navigation (BC #9 violation).",
            repaint.pinned()
        );
    });
}
