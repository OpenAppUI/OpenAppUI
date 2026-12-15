//! **The DevTools hosts park nothing** (card `w5-68` (B)).
//!
//! A host that reports only its ACTIVE child through `children()` leaves the
//! others in the arena where no preparation walk reaches them; a signal write
//! to a parked child is then reported as `geometry::unreachable_invalidated`
//! (w5-68 (c)). The DevTools shell had two such hosts — `DevToolsRoot` (the
//! eight workspaces) and `PerformanceLeftSlot` (Flame vs Frames) — and a
//! workspace switch invalidates the workspace it leaves in the same dispatch.
//! Both now report every child and place the inactive ones HIDDEN, so a walk
//! through every workspace, both widths and both Performance views trips the
//! report zero times.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::Size;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_trace::TestSubscriber;
use openapp_widget::WidgetApp;

use crate::common::on_main;

const EVENT: &str = "geometry::unreachable_invalidated";

const WIDE: Size = Size {
    width: 1000.0,
    height: 650.0,
};
const SMALL: Size = Size {
    width: 600.0,
    height: 400.0,
};

fn mount(size: Size) -> HeadlessHarness<WidgetApp> {
    mount_at_scale(size, 1.0)
}

fn mount_at_scale(size: Size, scale: f32) -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    openapp_widget::clear_devtools_window_predicate();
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
            .scale_factor(scale)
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
    h
}

/// Cmd(+Alt)+`digit` on the focused DevTools root: Cmd+Alt+1..5 selects a
/// workspace, Cmd+9 flips the Performance slot between Flame and Frames.
fn chord(h: &mut HeadlessHarness<WidgetApp>, digit: &str, alt: bool) {
    let rt = h
        .app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime");
    let root = rt.root().expect("root mounted");
    rt.set_focus(Some(root));
    let _ = h.tick();
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character(digit.to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(alt)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

/// Whether a widget of `type_name` is ON SCREEN: a hit test at the centre of
/// its committed rect reaches it (a hidden child and its subtree are skipped
/// by hit-testing, paint and accessibility alike).
fn shown(h: &HeadlessHarness<WidgetApp>, type_name: &str) -> bool {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    rt.find(openapp_platform::query::Query::type_name(type_name))
        .into_iter()
        .any(|id| {
            rt.bounds_for_test_support().get(id).is_some_and(|r| {
                let centre = openapp_geo::Point::new(
                    r.origin.x + r.size.width * 0.5,
                    r.origin.y + r.size.height * 0.5,
                );
                rt.hit_chain(centre).iter().any(|entry| entry.widget == id)
            })
        })
}

/// The pane each workspace digit shows (and no other workspace does).
const SHOWN: [(&str, &str); 4] = [
    ("2", "SignalGraphPaneWidget"),
    ("3", "EventLogPane"),
    ("4", "EnvironmentPane"),
    ("5", "AxTreePane"),
];

/// Every workspace, both ways round, at both widths, and both Performance
/// views: no host parks a subtree.
#[test]
fn a_walk_through_every_workspace_parks_nothing() {
    on_main(|| {
        for size in [WIDE, SMALL] {
            let mut h = mount(size);
            let installed = TestSubscriber::install();
            for digit in ["2", "3", "4", "5", "1", "5", "4", "3", "2", "1"] {
                chord(&mut h, digit, true);
                // Non-vacuity: the switch happened — exactly the active
                // workspace's pane is on screen.
                for (d, pane) in SHOWN {
                    assert_eq!(
                        shown(&h, pane),
                        d == digit,
                        "{size:?}: after workspace {digit}, {pane} is on screen iff it is {d}'s"
                    );
                }
            }
            // Both Performance views, and back.
            for view in ["FramePane", "FrameFlameGraphPane"] {
                chord(&mut h, "9", false);
                assert!(shown(&h, view), "{size:?}: Cmd+9 shows {view}");
            }
            let warned = installed.subscriber().count_events_named(EVENT);
            drop(installed);
            assert_eq!(
                warned, 0,
                "{size:?}: a DevTools workspace switch left an invalidated subtree where no \
                 preparation walk reaches it (`{EVENT}` ×{warned}) — a host is parking a \
                 child instead of placing it hidden"
            );
        }
    });
}

/// W6-03b's required native Input-workspace LOOK. The existing workspace sweep
/// owns the consumer assertions; this recorder retains the complete captured frame.
#[test]
fn w603_native_input_workspace_four_scale_capture() {
    on_main(|| {
        for (name, size) in [
            ("devtools-input-wide", WIDE),
            ("devtools-input-narrow", SMALL),
        ] {
            let traces = TestSubscriber::install();
            let mut h = mount_at_scale(size, 4.0);
            chord(&mut h, "3", true);
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            }; // Continuous DevTools sampling has no idle frame.
               // Input disables the Performance consumer's report demand. The
               // recorder opts into the real receiving frame probe explicitly.
            h.app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .set_frame_probe(true);
            h.tick();
            let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                // Captures are ephemeral until explicitly reviewed.
                .join("../../target/style-axes-evidence/codex-batch6/w6-03b/frames")
                .join(name);
            openapp_widgets_testkit::dump::dump_with_traces(
                &mut h,
                &directory,
                Some(traces.subscriber()),
            )
            .expect("complete native Input workspace frame");
        }
    });
}
