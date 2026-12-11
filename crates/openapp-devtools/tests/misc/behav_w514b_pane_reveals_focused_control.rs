//! **w5-14b — a scroll viewport that is not a ScrollArea reveals a focused
//! descendant.**
//!
//! Measured on sniff f3eaa9d48: the runtime's focus-change reveal walks to the
//! nearest viewport (a node publishing a child scroll translation) and asks IT to
//! reveal. The Environment and Fault panes publish one (their controls are real
//! arena children, placed offset-free by row), so the walk FINDS them — and stops
//! at their inherited no-op. Focusing a control below the fold of a small window
//! leaves it off screen.
//!
//! The invariant: focusing a pane control that is below the fold scrolls the
//! pane until the control is fully inside the pane — for every pane that scrolls
//! its children, through the declaration, with no reveal code in the pane.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use openapp_devtools::{
    install_devtools_with, DevToolsConfig, DevToolsRoot, FlameMode, FrameFlameGraphPane,
};
use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, ScrollPhase, UiEvent, WindowId};
use openapp_text::install_default_text_model_registry_factory;
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN_SMALL: Size = Size {
    width: 600.0,
    height: 400.0,
};

const DEVTOOLS_RAW: u64 = 7;

fn devtools_window() -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(DEVTOOLS_RAW).expect("non-zero"))
}

fn is_devtools_window(window: WindowId) -> bool {
    window.raw().get() == DEVTOOLS_RAW
}

fn mount_devtools(size: Size) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    install_default_text_model_registry_factory();
    let _ = openapp_widget::set_devtools_window_predicate(is_devtools_window);
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(openapp_platform::WindowId::MAIN, devtools_window())
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(devtools_window(), || {
            WidgetApp::root(root)
        }));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = size;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}
fn set_focus(h: &mut HeadlessHarness<WidgetApp>, id: WidgetId) {
    let window = h.window_id();
    h.app_mut()
        .runtime_mut(window)
        .expect("the harness's runtime")
        .set_focus(Some(id));
}

/// Switch the rail to the Environment workspace (Cmd+Alt+4), which hosts both
/// the Environment pane (left) and the Fault pane (right).
fn goto_environment(h: &mut HeadlessHarness<WidgetApp>) {
    let root = h
        .app()
        .runtime(h.window_id())
        .and_then(|r| r.root())
        .expect("root mounted");
    set_focus(h, root);
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("4".to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

fn inside(control: Rect, pane: Rect) -> bool {
    control.origin.y >= pane.origin.y - 0.5
        && control.origin.y + control.size.height <= pane.origin.y + pane.size.height + 0.5
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-REVEAL × L8; kind=mechanism-witness; mechanism=a devtools pane (a scroll viewport whose content is its arena children, not a ScrollArea) reveals a focused control that is below the fold: after the focus change the control's published bounds lie inside the pane — Environment ("2x", the scale segment) and Fault ("Delay async", the delay slider)
#[test]
fn a_pane_scrolls_a_focused_control_below_the_fold_into_view() {
    on_main(|| {
        let mut h = mount_devtools(WIN_SMALL);
        goto_environment(&mut h);
        let mut failures = Vec::new();
        // (pane type, the control's AX label, the pane child slot that holds it —
        // `C_SCALE_SEG` in environment.rs, `C_DELAY` in fault.rs).
        for (pane_type, label, slot) in [
            ("EnvironmentPane", "2x", 6usize),
            ("FaultPane", "Delay async", 5usize),
        ] {
            let pane_id = h
                .app()
                .runtime(h.window_id())
                .and_then(|runtime| {
                    runtime
                        .find(openapp_platform::query::Query::type_name(pane_type))
                        .first()
                        .copied()
                })
                .unwrap_or_else(|| panic!("{pane_type} is mounted"));
            let pane = h.widget_bounds(pane_id).expect("the pane's committed rect");
            let control_id = {
                let runtime = h.app().runtime(h.window_id()).expect("runtime");
                let arena = runtime.arena();
                let mut kids = Vec::new();
                arena.get(pane_id).expect("the pane").children(&mut kids);
                kids[slot]
            };
            let before = h
                .find(openapp_platform::query::Query::label(label))
                .unique_ax()
                .and_then(|hit| hit.bounds)
                .expect("the control is published");
            if inside(before, pane) {
                failures.push(format!(
                    "{pane_type}: precondition — `{label}` is already visible ({before:?} in {pane:?}); the window must hide it"
                ));
                continue;
            }
            set_focus(&mut h, control_id);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let after = h
                .find(openapp_platform::query::Query::label(label))
                .unique_ax()
                .and_then(|hit| hit.bounds)
                .expect("the control is published");
            if !inside(after, pane) {
                failures.push(format!(
                    "{pane_type}: focusing `{label}` below the fold left it at {after:?}, outside the pane {pane:?} — \
                     the pane must scroll it into view"
                ));
            }
        }
        assert!(failures.is_empty(), "[w5-14b]\n{}", failures.join("\n"));
    });
}

/// Read the root [`FrameFlameGraphPane`] of a `new_pane_harness` app.
fn with_flame<R>(h: &HeadlessHarness<WidgetApp>, f: impl FnOnce(&FrameFlameGraphPane) -> R) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let root = runtime.root().expect("root");
    f(
        (arena.get(root).expect("root widget") as &dyn std::any::Any)
            .downcast_ref::<FrameFlameGraphPane>()
            .expect("the root is the flame pane"),
    )
}

/// The right edge of the newest painted frame-root bar.
fn newest_root_right(h: &HeadlessHarness<WidgetApp>) -> f32 {
    with_flame(h, |pane| {
        pane.painted_bars_detailed()
            .iter()
            .filter(|bar| bar.depth == 0 && bar.name == "frame")
            .map(|bar| bar.rect.origin.x + bar.rect.size.width)
            .fold(f32::MIN, f32::max)
    })
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-EXTENT × L8; kind=mechanism-witness; mechanism=an immediate-mode pane (it paints from the NON-signal trace ring and asks to repaint as it grows) re-commits its declared content extent every frame it repaints: the Timeline flame graph widens by 48 px per frame root as frames arrive, and a far wheel to the right brings the NEWEST root into the window — the extent grew with the ring although no signal the extent reads changed
#[test]
fn an_immediate_mode_pane_recommits_its_extent_as_the_ring_grows() {
    on_main(|| {
        let mut h = common::flame_witness::new_pane_harness(64);
        with_flame(&h, |pane| pane.set_flame_mode(FlameMode::Timeline));
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Frames arrive: each tick records a frame root into the live ring.
        for _ in 0..30 {
            let _ = h.tick();
        }
        let width = h.size().width;
        let before = newest_root_right(&h);
        assert!(
            before > width,
            "[w5-14b] precondition: 30 frame roots at 48 px overflow the window ({before} ≤ {width})"
        );
        let _ = h.dispatch_event(&UiEvent::Scroll {
            pos: Point::new(width * 0.5, 200.0),
            delta_x: 100_000.0,
            delta_y: 0.0,
            modifiers: Modifiers::NONE,
            phase: ScrollPhase::Moved,
        });
        let _ = h.tick();
        let after = newest_root_right(&h);
        assert!(
            after <= width + 0.5,
            "[w5-14b] after a far wheel right the newest frame root must be inside the window (right edge \
             {after} > {width}): the pane's declared extent must grow with the ring it paints (was {before})"
        );
    });
}
