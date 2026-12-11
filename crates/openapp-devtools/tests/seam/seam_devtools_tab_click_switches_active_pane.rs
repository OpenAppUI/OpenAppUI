//! du-03 re-home — through-runtime navigation witnesses for the Graphite Rail
//! shell, migrated off the removed tab-strip click / Cmd+1..5 tab affordance.
//!
//! ─────────────────────────────────────────────────────────────────────────
//! # What du-03 removed, and what these witnesses now pin
//! ─────────────────────────────────────────────────────────────────────────
//!
//! Pre-du-03 this file pinned the tab-strip: a `MouseDown` at a tab-cell
//! coordinate (y≈40) and a `Cmd+1..5` accelerator flipped `active_tab`, the
//! single-active-pane selector. The du-03 Graphite Rail shell **deletes the tab
//! strip** (`HEADER_HEIGHT` / `TAB_LABELS` / `tab_index_at_x` are gone) and
//! replaces it with a left **rail of five workspace GROUPS**. So the affordances
//! this file pinned are re-homed onto the shell's surviving mechanisms:
//!
//!   * a **rail-row click** (MouseDown+MouseUp, press/release latch) flips the
//!     workspace `active_group` — the target workspace's panes paint through
//!     the runtime walk and the previous workspace's panes leave it;
//!   * **Cmd+1..4** still flips `active_tab` (kept as the Performance
//!     core-emphasis index) — read back from the LIVE arena root.
//!
//! Sibling reconciliations in the same du-03 blast radius: the one-state
//! signal-write axes live in `seam_devtools_active_tab_signal_repaint` (rail-click →
//! `active_group` write; Cmd → `active_tab` write). The broad shell IA is
//! pinned by `behav_du03_shell_ia`; THIS file keeps the distinct **`widget::paint`
//! trace-companion** observable (a record proves a pane actually painted its
//! body through the runtime walk, not merely that it is walk-reachable).
//!
//! ─────────────────────────────────────────────────────────────────────────
//! # The observable (mutation-resistant, band-aid-immune)
//! ─────────────────────────────────────────────────────────────────────────
//!
//! Each test drives the production runtime path
//! (`HeadlessHarness::dispatch_event` → `Runtime::dispatch_event` →
//! three-phase dispatcher → `DevToolsRoot::Widget::handle` / `handle_key`),
//! ticks, then asserts the genuine downstream effect via the post-paint-body
//! `widget::paint` companion Event (the panes that painted this frame) plus,
//! for the keyboard core-emphasis, the `active_tab()` state read from the live
//! arena root. AP#18: reverting `set_active_group` / `set_active_tab` to a
//! no-op re-REDs the matching assertion.
//!
//! # P4.28 BINDING (compositional-widget-through-runtime test pattern)
//!
//! These tests drive the production `Runtime::dispatch_event` + `Runtime::tick`
//! paths via `HeadlessHarness`. Direct-paint
//! `PaintCtx::new(...) → DevToolsRoot::paint(...)` would not exercise the
//! dispatch arm at all — the anti-pattern P4.28's doctrine closes.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::{Point, WidgetId};
use openapp_platform::headless::{HeadlessHarness, DEFAULT_SIZE};
use openapp_platform::{Key, Modifiers, MouseButton, WindowId};
use openapp_trace::{OwnedFieldValue, TraceKind};
use openapp_widget::WidgetApp;
use std::num::NonZeroU64;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The FOUR §15.5 core pane `type_name` strings the Performance workspace
/// mounts (post-du-03 4-core reconcile; mirrors `behav_du03_shell_ia::CORE`).
const CORE_PANE_TYPE_NAMES: [&str; 4] = [
    "FrameFlameGraphPane",    // 0 — Performance default (Cmd+1)
    "DirtyDiffPaneWidget",    // 1 — Cmd+2
    "RepaintChainPaneWidget", // 2 — Cmd+3
    "SignalBacktracePane",    // 3 — Cmd+4
];

/// The Input workspace's two primary panes (mounted by a rail-row click on the
/// Input group).
const INPUT_PANE_TYPE_NAMES: [&str; 2] = ["EventLogPane", "HitTestPaneWidget"];

// ─── Rail geometry (mirrors the du-03 shell constants in window_widget.rs) ──
const OUTER_PADDING: f32 = 6.0;
const STATUS_HEIGHT: f32 = 24.0;
const RAIL_ROW_H: f32 = 40.0;
/// Wide rail width (width ≥ 768; DEFAULT_SIZE is 800 wide → wide rail).
const RAIL_WIDE: f32 = 168.0;

/// Rail row order: 0 Performance, 1 Signals, 2 Input, 3 Environment, 4 A11y.
const RAIL_ROW_INPUT: usize = 2;

/// Centre of rail row `i` (0-based) in LOGICAL px.
fn rail_row_center(i: usize) -> Point {
    Point::new(
        OUTER_PADDING + RAIL_WIDE * 0.5,
        OUTER_PADDING + STATUS_HEIGHT + (i as f32) * RAIL_ROW_H + RAIL_ROW_H * 0.5,
    )
}

/// A point well inside the workspace BODY (right of the rail, below the status
/// bar, clear of every chrome target) — used by the negative test.
fn workspace_body_point() -> Point {
    Point::new(RAIL_WIDE + 200.0, OUTER_PADDING + STATUS_HEIGHT + 120.0)
}

/// Mount a fresh `DevToolsRoot` through the production runtime path and settle
/// a frame so the rail + workspace have solved geometry.
fn mount() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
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
    let _ = harness.tick();
    harness
}

/// Focus the DevToolsRoot so subsequent non-spatial KeyDowns route to it (the
/// shipped contract: keyboard events go to the focused widget). Mirrors
/// `behav_du03_shell_ia::focus_root`.
fn focus_root(harness: &mut HeadlessHarness<WidgetApp>) {
    let root = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root mounted");
    harness
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_focus(Some(root));
    let _ = harness.tick();
}

/// Read `DevToolsRoot::active_tab()` from the LIVE arena root — resolved
/// through the production runtime (`runtime.root()` + `arena.get(...)` +
/// downcast), NOT a directly-held struct, so the read sees the SAME
/// `active_tab` `Signal` the dispatched Cmd arm wrote.
fn live_active_tab(harness: &HeadlessHarness<WidgetApp>) -> usize {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("WidgetApp::new always pins a root");
    let dev_root = (arena.get(root).expect("root id resolves") as &dyn ::std::any::Any)
        .downcast_ref::<DevToolsRoot>()
        .expect("the harness root IS a DevToolsRoot");
    dev_root.active_tab()
}

/// Read the trace ring's current record count for use as a baseline.
fn paint_record_baseline() -> usize {
    openapp_devtools::with_current_subscriber(|sub| sub.records().count()).unwrap_or(0)
}

/// Collect the `type_name`s of panes whose `widget::paint` Event record was
/// emitted since `baseline` and whose `type_name` is in `wanted`. Uses the
/// EVENT companion (post-paint-body), so a record witnesses a real paint, not
/// a mere walk.
fn pane_type_names_painted_since(
    harness: &HeadlessHarness<WidgetApp>,
    baseline: usize,
    wanted: &[&str],
) -> Vec<String> {
    let runtime = harness
        .app()
        .runtime(WindowId::MAIN)
        .expect("WidgetApp::new always seeds the MAIN runtime");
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
                let widget = arena.get(WidgetId::from_raw(widget_id_field))?;
                let name = widget.type_name();
                if wanted.contains(&name) {
                    Some(name.to_string())
                } else {
                    None
                }
            })
            .collect::<Vec<String>>()
    })
    .unwrap_or_default()
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=through-runtime-navigation-witness; mechanism=a rail-row MouseDown+MouseUp on the Input group flips active_group via the press/release latch (set_active_group) so the Input workspace's panes (EventLog + HitTest) paint through the runtime walk and the Performance core panes leave it; du-03 re-home of the removed tab-strip click axis
#[test]
fn rail_row_click_switches_workspace_via_runtime_walk() {
    on_main(|| {
        let mut harness = mount();

        // Premise: default workspace is Performance — the four core panes paint.
        // A full-viewport repaint: under partial repaint a clean pane is
        // damage-skipped and emits no `widget::paint` record, so "painted this
        // frame" needs the runtime's full damage (w5-68 — the premise read one
        // tick's dirty subset; the harness surface full-clear alone does not
        // widen the runtime's damage).
        harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .arm_fault_force_full_clear();
        let base0 = paint_record_baseline();
        let _ = harness.tick();
        let core_default = pane_type_names_painted_since(&harness, base0, &CORE_PANE_TYPE_NAMES);
        for core in CORE_PANE_TYPE_NAMES {
            assert!(
                core_default.iter().any(|n| n == core),
                "[du-03 re-home] premise: the default Performance workspace must paint core pane \
                 {core}; painted: {core_default:?}"
            );
        }

        // Click the Input rail row (MouseDown+MouseUp latch → set_active_group).
        {
            let __w606_input_0 = &mut harness;
            let __w606_input_1 = rail_row_center(RAIL_ROW_INPUT);
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        let baseline = paint_record_baseline();
        let _ = harness.tick();

        // The Input workspace's panes now paint through the runtime walk.
        let input_painted =
            pane_type_names_painted_since(&harness, baseline, &INPUT_PANE_TYPE_NAMES);
        for input in INPUT_PANE_TYPE_NAMES {
            assert!(
                input_painted.iter().any(|n| n == input),
                "[du-03 re-home] after the Input rail-row click, the Input workspace pane {input} \
                 must paint through the runtime walk; painted: {input_painted:?}"
            );
        }
        // …and the Performance core panes have left the walk (they no longer paint).
        let core_after = pane_type_names_painted_since(&harness, baseline, &CORE_PANE_TYPE_NAMES);
        assert!(
            core_after.is_empty(),
            "[du-03 re-home] switching to Input must unmount the Performance core panes from the \
             walk — none may paint; still painting: {core_after:?}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=through-runtime-navigation-witness; mechanism=Cmd+3 (Character("3") with accelerator+cmd) flips the canonical active_tab Signal to 2 via the retained set_active_tab, read back from the live arena root, while the four Performance core panes still all paint (the workspace layout is invariant under active_tab); du-03 re-home of the removed Cmd+1..5 tab axis onto the Cmd+1..4 core-emphasis map
#[test]
fn cmd_core_emphasis_keyboard_sets_active_tab_via_runtime_walk() {
    on_main(|| {
        let mut harness = mount();
        focus_root(&mut harness);

        // Default active_tab is FrameFlameGraph (index 0).
        assert_eq!(
            live_active_tab(&harness),
            0,
            "[du-03 re-home] premise: default active_tab is the FrameFlameGraph core index 0"
        );

        // Cmd+3 → active_tab = 2 (RepaintChain emphasis).
        let target_idx = 2usize;
        let keydown = openapp_platform::input_recipe::KeyDown {
            key: Key::Character((target_idx + 1).to_string()),
            modifiers: Modifiers::NONE.with_cmd(true).with_accelerator(true),
            repeat: false,
        }
        .build();
        let result = harness.dispatch_event(&keydown);
        assert_eq!(
            result,
            openapp_platform::EventResult::Handled,
            "[du-03 re-home] DevToolsRoot::handle_key must return Handled for Cmd+{} (core \
             emphasis). Got {result:?}",
            target_idx + 1
        );

        // Emphasis may dirty only part of the tree. Explicitly request a full
        // paint for the separate assertion that all core panes remain mounted
        // and visible; do not depend on an inspector self-wake to repaint them.
        harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .mark_root_paint_dirty_window_scoped();
        let baseline = paint_record_baseline();
        let _ = harness.tick();

        // Mutation-resistant STATE seam: active_tab moved to the targeted index.
        assert_eq!(
            live_active_tab(&harness),
            target_idx,
            "[du-03 re-home] Cmd+{} must move the canonical active_tab Signal to {target_idx} via \
             the retained set_active_tab",
            target_idx + 1
        );
        // Vacuity guard: the Performance workspace layout is invariant under
        // active_tab — all four core panes still paint (so the state read above
        // is not passing against a dead / all-blank frame).
        let core_painted = pane_type_names_painted_since(&harness, baseline, &CORE_PANE_TYPE_NAMES);
        for core in CORE_PANE_TYPE_NAMES {
            assert!(
                core_painted.iter().any(|n| n == core),
                "[du-03 re-home] core pane {core} must STILL paint after a Cmd core-emphasis \
                 keystroke (the Performance layout is invariant under active_tab); painted: \
                 {core_painted:?}"
            );
        }
    });
}

// SEAM-TEST-TAXONOMY: cell=D8 × L4; kind=through-runtime-navigation-witness; mechanism=a MouseDown+MouseUp inside the workspace BODY (not a rail row / chip) resolves to NO chrome press target (press_target_at → None), so no workspace swap occurs — the Performance core panes keep painting and no Input pane appears; pins the negative case so a future refactor cannot make the whole body a giant rail
#[test]
fn mouse_down_in_workspace_body_does_not_switch_workspace() {
    on_main(|| {
        let mut harness = mount();

        // Click deep in the workspace body — not on a rail row or a status-bar
        // chip.
        {
            let __w606_input_0 = &mut harness;
            let __w606_input_1 = workspace_body_point();
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };

        let baseline = paint_record_baseline();
        let _ = harness.tick();

        // Still Performance: the four core panes paint, and no Input pane appeared.
        let core_painted = pane_type_names_painted_since(&harness, baseline, &CORE_PANE_TYPE_NAMES);
        for core in CORE_PANE_TYPE_NAMES {
            assert!(
                core_painted.iter().any(|n| n == core),
                "[du-03 re-home] a workspace-body click must NOT switch away from Performance — \
                 core pane {core} must still paint; painted: {core_painted:?}"
            );
        }
        let input_painted =
            pane_type_names_painted_since(&harness, baseline, &INPUT_PANE_TYPE_NAMES);
        assert!(
            input_painted.is_empty(),
            "[du-03 re-home] a workspace-body click must NOT mount the Input workspace; Input panes \
             painting: {input_painted:?}"
        );
    });
}
