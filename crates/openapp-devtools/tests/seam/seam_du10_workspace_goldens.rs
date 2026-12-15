//! du-08 — **workspace PNG goldens + measured-contrast lockstep**.
//!
//! Two witness families, both reading the LIVE-rendered `DevToolsRoot`
//! framebuffer through the production runtime path (`WidgetApp` +
//! `HeadlessHarness`, the recipe the du-03..du-07 behav probes use):
//!
//!  1. **Workspace goldens** — every rail workspace rendered at 1000×650 AND
//!     600×400, plus three populated-state variants (Performance `[Frames]`
//!     with an expanded row, Accessibility with a selected node, Input while
//!     recording), each compared with the committed PNG under
//!     `tests/goldens/du/` via `openapp_paint::test_support::golden`
//!     (`GoldenMode::LocalChange`). RED until the PNGs exist; blessed
//!     with `UPDATE_GOLDENS=1` AFTER the maker LOOKED at every image. These pin
//!     the INVARIANT "which Graphite token paints where per workspace" — the
//!     whole-window chrome — not any single derived rect.
//!
//!  2. **Measured contrast** — for the same rendered framebuffer, sample the
//!     kit's text/surface zones (rail labels, a pane header title, the
//!     Environment section rows, the Accessibility tree rows) and assert each
//!     clears WCAG AA (≥ 4.5:1) FROM THE PIXELS. The du-02 unit arm proves the
//!     *tokens* clear AA; this proves the *rendered result* does — the same
//!     lockstep the P4.29 status-line witness pioneered, now over the refreshed
//!     chrome. This is the guard against the historical dark-on-dark defect
//!     class re-appearing anywhere in the Graphite chrome.
//!
//! The DevTools chrome paints its own Graphite palette (`devtools_palette`),
//! independent of the inspected app's `Theme`, so the contrast measurement is
//! theme-independent and taken once per surface.
//!
//! du-11 UPDATE: all goldens re-blessed after du-09 (Fault pane) + du-10 (pane
//! polish + overflow) changed the rendered chrome, and the
//! `environment_armed_1000x650` variant du-08 could not produce is now added
//! (`environment_armed_golden`). du-08 had OMITTED that variant because the
//! Fault pane was still a PLACEHOLDER then and no armed state was reachable;
//! du-09 shipped the pane + the live fault seams, so arming a fault through the
//! bridge now renders the WARN ARMED banner + status chip for the golden to pin.
//!
//! DO NOT delete this file. DO NOT `#[ignore]`. DO NOT weaken an assertion.
//! Registry: docs/build/devtools-upgrade/INDEX.md.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use std::time::{Duration, Instant};

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::test_support::contrast::{region_contrast_ratio, ContrastError};
use openapp_paint::test_support::golden::GoldenMode;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{
    DispatchedEvent, EventResult, FrameReport, Key, Modifiers, NextWake, WindowId,
};
use openapp_widget::devtools_bridge::{self, FaultRequest, FrameRecord, InspectRequest};
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Shell geometry (mirrors `window_widget.rs`; the contrast zones locate the
// text, the INVARIANT pinned is the measured ratio, never the rect) ──────────
const OUTER_PADDING: f32 = 6.0;
const STATUS_HEIGHT: f32 = 24.0;
const RAIL_ROW_H: f32 = 40.0;
const RAIL_WIDE: f32 = 168.0;

const WIN_WIDE: Size = Size {
    width: 1000.0,
    height: 650.0,
};
const WIN_SMALL: Size = Size {
    width: 600.0,
    height: 400.0,
};

/// WCAG AA floor for normal text.
const WCAG_AA_NORMAL_TEXT: f64 = 4.5;

/// Shared local-change policy for whole-window goldens, including AA rounding.
const GOLDEN_MODE: GoldenMode = GoldenMode::LocalChange;

/// The five workspaces, in rail-row order, and their `Cmd+Alt+<digit>` select
/// chord.
const WORKSPACES: [(&str, &str); 5] = [
    ("performance", "1"),
    ("signals", "2"),
    ("input", "3"),
    ("environment", "4"),
    ("accessibility", "5"),
];

// ─── Harness recipe (du-03's `mount`) ───────────────────────────────────────

// Frozen deterministic trace clock (the p4_9_1 data-bearing-golden idiom,
// ruling #16): the self-inspecting DevTools window records its own spans/events
// into the process-global ring as it ticks, and the ring-reading panes (EventLog
// / flame graph / signal graph) paint the `wall_time_ns` those carry. A frozen
// clock makes every emitted timestamp byte-identical across runs, so the
// live-data goldens are reproducible; a real (wall-clock) trace clock makes the
// EventLog rows drift and blows past the 0.01 MAE floor.
const FROZEN_CLOCK_START_NS: u64 = 500_000;
const FROZEN_CLOCK_STEP_NS: u64 = 250;

/// Mount a fresh `DevToolsRoot` at `size` under a frozen trace clock. Returns the
/// clock guard alongside the harness so it stays alive for the whole test (the
/// ring keeps recording deterministically while the harness lives).
fn mount(size: Size) -> (HeadlessHarness<WidgetApp>, openapp_trace::__TestClockGuard) {
    let clock = openapp_trace::__freeze_clock_for_test(FROZEN_CLOCK_START_NS, FROZEN_CLOCK_STEP_NS);
    let _ = install_devtools_with(DevToolsConfig::default());
    {
        let _ = openapp_widget::devtools_bridge::take_frame_records_for_test();
    };
    openapp_widget::clear_devtools_window_predicate();
    // The Cmd+K palette embeds a real TextField; install the default text-model
    // registry so the mount matches the live app's startup (du-03).
    openapp_text::install_default_text_model_registry_factory();
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_once(|| WidgetApp::root(root)));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = size;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, clock)
}

fn focus_root(h: &mut HeadlessHarness<WidgetApp>) {
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root mounted");
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_focus(Some(root));
    let _ = h.tick();
}

fn cmd_alt(digit: &str) -> (Key, Modifiers) {
    (
        Key::Character(digit.to_string()),
        Modifiers::NONE
            .with_cmd(true)
            .with_alt(true)
            .with_accelerator(true),
    )
}

fn cmd(ch: &str) -> (Key, Modifiers) {
    (
        Key::Character(ch.to_string()),
        Modifiers::NONE.with_accelerator(true),
    )
}

/// Select workspace `digit` (Cmd+Alt+digit) and settle geometry.
/// w5-68 — the ring every du golden renders: EMPTY for the plain workspace
/// (chrome) goldens, a checked-in producer scene for the populated states —
/// never the live ring, which in this single-window shell is the inspector
/// observing its own frames (every runtime edit re-drew those goldens).
fn fixture_ring(h: &mut HeadlessHarness<WidgetApp>, scene: Option<&str>) {
    let records = scene.map(common::ring_fixture::load).unwrap_or_default();
    common::ring_fixture::replay(&records);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// The producer scene the populated-state goldens render (captured by the
/// P4.9.1 data-bearing drive: a signal write in paint + a handled click).
const SCENE: Option<&str> = Some("p4_9_1_scene");

fn select_workspace(h: &mut HeadlessHarness<WidgetApp>, digit: &str) {
    focus_root(h);
    let (k, m) = cmd_alt(digit);
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = k;
        let __w606_input_2 = m;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let k: Key = __w606_input_1;
        let m: Modifiers = __w606_input_2;
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: k,
                modifiers: m,
                repeat: false,
            }
            .build(),
        );
    };
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// ─── 1. Plain workspace goldens (5 workspaces × 2 sizes) ────────────────────

// The ring is frozen, but this chrome recipe still reads actual runtime owners.
// Preserve the model/geometry with the frame before considering a golden update.
fn dump_signal_provenance(h: &HeadlessHarness<WidgetApp>, name: &str) {
    if !name.starts_with("signals_") {
        return;
    }
    let window = h.window_id();
    let mut owners = openapp_widget::devtools_bridge::window_signal_owners(window);
    owners.sort_by_key(|owner| owner.widget.raw().get());
    let rt = h.app().runtime(window).unwrap();
    let ids = rt.find(openapp_platform::query::Query::type_name(
        "SignalGraphPaneWidget",
    ));
    assert_eq!(
        ids.len(),
        1,
        "one actual Signals pane in the receiving window"
    );
    let pane = rt
        .widget::<openapp_devtools::SignalGraphPaneWidget>(ids[0])
        .unwrap();
    let source = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(source.status.success());
    let report = format!("source={}\nwindow={window:?}\nframe={}\nowners={owners:#?}\nnodes={:#?}\nedges={:#?}\npainted_nodes={:#?}\npainted_edges={:#?}\n",
        String::from_utf8_lossy(&source.stdout).trim(), h.frame_index(), pane.nodes(), pane.edges(), pane.painted_nodes(), pane.painted_edges());
    std::fs::write(
        openapp_env::dump_dir("devtools/du-08").join(format!("{name}.model.txt")),
        report,
    )
    .unwrap();
}

#[test]
fn workspace_goldens_wide() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let (mut h, _clock) = mount(WIN_WIDE);
        fixture_ring(&mut h, None);
        let mut failures = Vec::new();
        for (name, digit) in WORKSPACES {
            select_workspace(&mut h, digit);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = &format!("{name}_1000x650");
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let name: &str = __w606_input_1;

                openapp_widgets_testkit::dump(h, &format!("devtools/du-08/{name}"))
                    .expect("scenario dump");
                dump_signal_provenance(h, name);
                if let Err(e) = h.check_golden(&format!("du/{name}"), GOLDEN_MODE) {
                    failures.push(format!(
                        "[du-08] workspace golden `du/{name}` mismatch/missing — after LOOKING at \
             OPENAPP_DUMP_DIR/devtools/du-08/{name}.png regenerate with `UPDATE_GOLDENS=1 \
             cargo nextest run -p openapp-devtools --features devtools,widget-body \
             --test seam -E 'test(seam_du10_workspace_goldens::)'`. Error: {e}"
                    ));
                }
            };
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

#[test]
fn workspace_goldens_small() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let (mut h, _clock) = mount(WIN_SMALL);
        fixture_ring(&mut h, None);
        let mut failures = Vec::new();
        for (name, digit) in WORKSPACES {
            select_workspace(&mut h, digit);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = &format!("{name}_600x400");
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let name: &str = __w606_input_1;

                openapp_widgets_testkit::dump(h, &format!("devtools/du-08/{name}"))
                    .expect("scenario dump");
                dump_signal_provenance(h, name);
                if let Err(e) = h.check_golden(&format!("du/{name}"), GOLDEN_MODE) {
                    failures.push(format!(
                        "[du-08] workspace golden `du/{name}` mismatch/missing — after LOOKING at \
             OPENAPP_DUMP_DIR/devtools/du-08/{name}.png regenerate with `UPDATE_GOLDENS=1 \
             cargo nextest run -p openapp-devtools --features devtools,widget-body \
             --test seam -E 'test(seam_du10_workspace_goldens::)'`. Error: {e}"
                    ));
                }
            };
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    });
}

// ─── 2. Populated-state variant goldens ─────────────────────────────────────

/// A synthetic `FrameRecord` (a single mouse_down claimed by `claimed_by`,
/// `ms`-long) injected through the bridge PUBLISH path, so the Frame pane has
/// rows to render + expand without a second inspected harness.
fn inject_frame(frame_index: u64, ms: u64, claimed_by: Option<WidgetId>) {
    devtools_bridge::push_frame_record_for_test(FrameRecord {
        report: {
            let mut v = FrameReport::new(frame_index, NextWake::Idle);
            v.events = vec![DispatchedEvent::new(
                "mouse_down",
                claimed_by,
                EventResult::Handled,
            )];
            v.signal_writes = 3;
            v.effects_run = 2;
            v.layout_solved = 5;
            v.damage = Vec::new();
            v.paint_ops = 40;
            v.ax_builds = 0;
            v.full_clear = false;
            v.owes = openapp_platform::FrameDebt::default();
            v
        },
        duration: Duration::from_millis(ms),
        wall_time: Instant::now(),
    });
}

#[test]
fn performance_frames_expanded_golden() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let (mut h, _clock) = mount(WIN_WIDE);
        fixture_ring(&mut h, SCENE);
        focus_root(&mut h);
        // Cmd+9 flips the Performance `[Flame | Frames]` selector to Frames.
        let (k, m) = cmd("9");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            let m: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: m,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Turn the DevTools window's OWN self-probe back off + seed a small,
        // deterministic set of records spanning the ms token thresholds
        // (normal / WARN / DANGER) so the table shows content.
        devtools_bridge::request(InspectRequest::FrameReports {
            window: WindowId::MAIN,
            enabled: false,
        });
        {
            let __w606_frame_count: u64 = 1;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        {
            let _ = openapp_widget::devtools_bridge::take_frame_records_for_test();
        };
        inject_frame(101, 4, None);
        inject_frame(102, 13, None);
        inject_frame(103, 25, None);
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        // Focus the Frame pane and expand the top row (Down selects, Space
        // expands into the SURFACE_SUNKEN detail band — the du-04 recipe).
        let id = *h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .find(openapp_platform::query::Query::type_name("FramePane"))
            .first()
            .expect("du-08: the Frames view mounts a FramePane");
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .set_focus(Some(id));
        let _ = h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::ArrowDown;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            let m: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: m,
                    repeat: false,
                }
                .build(),
            );
        };
        let _ = h.tick();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Key::Space;
            let __w606_input_2 = Modifiers::NONE;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            let m: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: m,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "performance_frames_expanded_1000x650";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let name: &str = __w606_input_1;

            openapp_widgets_testkit::dump(h, &format!("devtools/du-08/{name}"))
                .expect("scenario dump");
            if let Err(e) = h.check_golden(&format!("du/{name}"), GOLDEN_MODE) {
                panic!(
                    "[du-08] workspace golden `du/{name}` mismatch/missing — after LOOKING at \
             OPENAPP_DUMP_DIR/devtools/du-08/{name}.png regenerate with `UPDATE_GOLDENS=1 \
             cargo nextest run -p openapp-devtools --features devtools,widget-body \
             --test seam -E 'test(seam_du10_workspace_goldens::)'`. Error: {e}"
                );
            }
        };
    });
}

#[test]
fn accessibility_selection_golden() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let (mut h, _clock) = mount(WIN_WIDE);
        fixture_ring(&mut h, SCENE);
        // Accessibility workspace — in the single-window headless shell the tree
        // pane demands the AX snapshot of MAIN, i.e. the DevTools window's OWN
        // published tree, so the tree is populated without a second harness.
        select_workspace(&mut h, "5");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Focus the tree pane and rove the selection onto the first row (Down),
        // so the inspector on the right shows a node — the "with selection" state.
        let shown = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .find(openapp_platform::query::Query::type_name("AxTreePane"));
        assert_eq!(
            shown.len(),
            1,
            "Accessibility selection golden requires one shown owning AX pane"
        );
        let id = shown[0];
        {
            h.app_mut()
                .runtime_mut(WindowId::MAIN)
                .expect("MAIN runtime")
                .set_focus(Some(id));
            let _ = h.tick();
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = Key::ArrowDown;
                let __w606_input_2 = Modifiers::NONE;
                let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                let k: Key = __w606_input_1;
                let m: Modifiers = __w606_input_2;
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::KeyDown {
                        key: k,
                        modifiers: m,
                        repeat: false,
                    }
                    .build(),
                );
            };
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        }
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "accessibility_selection_1000x650";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let name: &str = __w606_input_1;

            openapp_widgets_testkit::dump(h, &format!("devtools/du-08/{name}"))
                .expect("scenario dump");
            if let Err(e) = h.check_golden(&format!("du/{name}"), GOLDEN_MODE) {
                panic!(
                    "[du-08] workspace golden `du/{name}` mismatch/missing — after LOOKING at \
             OPENAPP_DUMP_DIR/devtools/du-08/{name}.png regenerate with `UPDATE_GOLDENS=1 \
             cargo nextest run -p openapp-devtools --features devtools,widget-body \
             --test seam -E 'test(seam_du10_workspace_goldens::)'`. Error: {e}"
                );
            }
        };
    });
}

#[test]
fn input_recording_golden() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let (mut h, _clock) = mount(WIN_WIDE);
        fixture_ring(&mut h, SCENE);
        // Input workspace, then arm Record (Cmd+R) so the toolbar shows the
        // live recording state.
        select_workspace(&mut h, "3");
        assert!(
            !h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .find(openapp_platform::query::Query::type_name(
                    "RecordReplayToolbar"
                ))
                .is_empty(),
            "du-08: the Input workspace must mount the Record/Replay toolbar"
        );
        focus_root(&mut h);
        let (k, m) = cmd("r");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            let m: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: m,
                    repeat: false,
                }
                .build(),
            );
        };
        // While armed the recorder taps every self-inspected frame, so the
        // toolbar's step counter repaints continuously and the window never
        // idles — settle a FIXED, deterministic tick count instead (the headless
        // zero-clock makes `tick_n` reproducible run-to-run).
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            devtools_bridge::recording().is_some(),
            "du-08: Cmd+R must arm recording (recording() is Some) so the golden \
             captures the armed toolbar"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "input_recording_1000x650";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let name: &str = __w606_input_1;

            openapp_widgets_testkit::dump(h, &format!("devtools/du-08/{name}"))
                .expect("scenario dump");
            if let Err(e) = h.check_golden(&format!("du/{name}"), GOLDEN_MODE) {
                panic!(
                    "[du-08] workspace golden `du/{name}` mismatch/missing — after LOOKING at \
             OPENAPP_DUMP_DIR/devtools/du-08/{name}.png regenerate with `UPDATE_GOLDENS=1 \
             cargo nextest run -p openapp-devtools --features devtools,widget-body \
             --test seam -E 'test(seam_du10_workspace_goldens::)'`. Error: {e}"
                );
            }
        };
        // Disarm so the process-global recording state does not leak to a
        // sibling test on this worker thread.
        focus_root(&mut h);
        let (k, m) = cmd("r");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = k;
            let __w606_input_2 = m;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let k: Key = __w606_input_1;
            let m: Modifiers = __w606_input_2;
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: k,
                    modifiers: m,
                    repeat: false,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    });
}

/// du-11 — the Environment workspace with a fault ARMED, the variant du-08 could
/// not produce (the Fault pane was a placeholder then; du-09 shipped it). Arming
/// a fault through the `Fault` bridge request makes `armed_faults()` non-default,
/// so the Environment workspace's RIGHT-slot `FaultPane` paints its `WARN` ARMED
/// banner + per-knob `DANGER` dots and du-03's status-bar armed chip lights. The
/// golden pins that whole armed-chrome INVARIANT (which Graphite token paints
/// where when a fault is armed), the one look du-08 left unblessed.
#[test]
fn environment_armed_golden() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let (mut h, _clock) = mount(WIN_WIDE);
        fixture_ring(&mut h, SCENE);
        select_workspace(&mut h, "4");
        assert!(
            !h.app()
                .runtime(WindowId::MAIN)
                .expect("MAIN runtime")
                .find(openapp_platform::query::Query::type_name("FaultPane"))
                .is_empty(),
            "du-11: the Environment workspace must mount the FaultPane (RIGHT slot)"
        );
        // Arm a Slow-paint fault through the bridge (the du-09 recipe): the
        // ARMED banner reads `armed_faults()`, not a control's own state, so a
        // bridge-side arm is enough to render the armed chrome.
        devtools_bridge::request(InspectRequest::Fault {
            window: WindowId::MAIN,
            fault: FaultRequest::SlowPaint(Some(Duration::from_millis(22))),
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            devtools_bridge::armed_faults().is_armed(),
            "du-11: arming a fault must make armed_faults() non-default so the ARMED \
             banner + status chip render for this golden"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = "environment_armed_1000x650";
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let name: &str = __w606_input_1;

            openapp_widgets_testkit::dump(h, &format!("devtools/du-08/{name}"))
                .expect("scenario dump");
            if let Err(e) = h.check_golden(&format!("du/{name}"), GOLDEN_MODE) {
                panic!(
                    "[du-08] workspace golden `du/{name}` mismatch/missing — after LOOKING at \
             OPENAPP_DUMP_DIR/devtools/du-08/{name}.png regenerate with `UPDATE_GOLDENS=1 \
             cargo nextest run -p openapp-devtools --features devtools,widget-body \
             --test seam -E 'test(seam_du10_workspace_goldens::)'`. Error: {e}"
                );
            }
        };
        // Disarm so the process-global armed state does not leak to a sibling
        // test on this worker thread (mirrors input_recording_golden's cleanup).
        devtools_bridge::request(InspectRequest::Fault {
            window: WindowId::MAIN,
            fault: FaultRequest::DisarmAll,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    });
}

// ─── 3. Measured-contrast lockstep (from the rendered pixels) ───────────────

/// Encode the harness framebuffer to PNG bytes (the format the contrast helper
/// decodes), measure the fg/bg cluster contrast inside `region` (PHYSICAL px;
/// scale factor is 1.0 so physical == logical), and assert it clears WCAG AA.
/// A `SingleClusterRegion` result means the zone held no text (or fg==bg) — the
/// dark-on-dark defect class — and fails loudly.
fn assert_zone_aa(h: &mut HeadlessHarness<WidgetApp>, region: Rect, zone: &str) {
    let (w, ht) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let png = encode_png(&rgba, w, ht);
    match region_contrast_ratio(&png, region) {
        Ok(ratio) => assert!(
            ratio >= WCAG_AA_NORMAL_TEXT,
            "[du-08] the rendered `{zone}` zone must clear WCAG AA (≥{WCAG_AA_NORMAL_TEXT}:1) \
             from the PIXELS; got {ratio:.2}:1. This is the dark-on-dark defect class — do \
             NOT lower the threshold."
        ),
        Err(ContrastError::SingleClusterRegion { mean_luminance }) => panic!(
            "[du-08] the `{zone}` zone is a single luminance cluster (mean L={mean_luminance:.3}): \
             either no text rendered there OR fg==bg (contrast 1.0:1). Dark-on-dark defect class."
        ),
        Err(e) => panic!("[du-08] contrast helper failed unexpectedly on `{zone}`: {e}"),
    }
}

fn encode_png(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    let mut buf = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut buf, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().expect("png header");
        writer.write_image_data(rgba).expect("png write");
    }
    buf
}

/// The rail-label zone: the label column of the five rail rows, right of the
/// 2px ACCENT active bar + the icon. Light `TEXT_PRIMARY` labels on the dark
/// `RAIL` fill — the exact pair the historical status-line defect broke.
fn rail_label_zone() -> Rect {
    Rect {
        origin: Point::new(OUTER_PADDING + 44.0, OUTER_PADDING + STATUS_HEIGHT + 4.0),
        size: Size {
            width: RAIL_WIDE - 52.0,
            height: 5.0 * RAIL_ROW_H - 8.0,
        },
    }
}

/// A pane header title strip in the workspace body (right of the rail): the
/// pane's 13px `TEXT_PRIMARY` title on its dark card surface.
fn pane_header_zone() -> Rect {
    Rect {
        origin: Point::new(
            OUTER_PADDING + RAIL_WIDE + 8.0,
            OUTER_PADDING + STATUS_HEIGHT + 4.0,
        ),
        size: Size {
            width: 260.0,
            height: 22.0,
        },
    }
}

#[test]
fn performance_chrome_contrast_wcag_aa() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let (mut h, _clock) = mount(WIN_WIDE);
        select_workspace(&mut h, "1");
        assert_zone_aa(&mut h, rail_label_zone(), "Performance rail labels");
        assert_zone_aa(&mut h, pane_header_zone(), "Performance pane header title");
    });
}

#[test]
fn environment_chrome_contrast_wcag_aa() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let (mut h, _clock) = mount(WIN_WIDE);
        select_workspace(&mut h, "4");
        // The rail labels are workspace-independent (same rail), re-confirmed
        // here on the Environment render; the pane header covers the
        // EnvironmentPane's title on its card surface.
        assert_zone_aa(&mut h, rail_label_zone(), "Environment rail labels");
        assert_zone_aa(&mut h, pane_header_zone(), "Environment pane header title");
    });
}

#[test]
fn accessibility_chrome_contrast_wcag_aa() {
    on_main(|| {
        openapp_text::test_font::install_test_font(); // dev-05: OS-independent text metrics
        let (mut h, _clock) = mount(WIN_WIDE);
        select_workspace(&mut h, "5");
        {
            let __w606_frame_count: u64 = 3;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_zone_aa(&mut h, rail_label_zone(), "Accessibility rail labels");
        assert_zone_aa(
            &mut h,
            pane_header_zone(),
            "Accessibility pane header title",
        );
    });
}
