//! **w5-68 K-thumb — a DevTools pane's scrollbar thumb reads on the
//! inspector's own surface, under either host theme.**
//!
//! The DevTools chrome paints its own Graphite palette under both host themes
//! (tests/goldens/README.md). Its scroll engines painted their thumb and track
//! in the HOST theme's `on_background` role (`defaults::scroll_thumb`), so
//! under a light host the thumb was dark ink on the dark pane — about 1.2:1,
//! invisible — and the SignalGraph pane, whose scrollbar is `Always`, showed
//! no thumb at all while its node list overflowed.
//!
//! Invariant: in an overflowing pane, the scrollbar strip holds a vertical run
//! at least the thumb's minimum length whose pixels clear 3:1 against the pane
//! surface ([`devtools_palette::SURFACE`]) — under the light AND the dark host
//! theme. Non-vacuity: the pane overflows (its scroll content is taller than
//! its viewport, read from the rendered scene), and the strip is searched only
//! inside the pane's own solved rect.

#![forbid(unsafe_code)]
#![cfg(all(feature = "devtools", feature = "widget-body"))]

use openapp_devtools::{
    devtools_palette as dp, install_devtools_with, DevToolsConfig, DevToolsRoot,
    SignalGraphPaneWidget,
};
use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{App as _, Key, Modifiers, WindowId};
use openapp_style::Theme;
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 1000.0,
    height: 650.0,
};

/// The scrollbar thumb's minimum length (logical px, `scroll.rs`).
const THUMB_MIN_LEN: f32 = 24.0;
/// The scrollbar strip's width (logical px, `scroll.rs` `SCROLLBAR_WIDTH`).
const STRIP: f32 = 12.0;
/// The non-text UI contrast floor (WCAG 1.4.11).
const UI_CONTRAST: f64 = 3.0;

fn luminance(c: [u8; 3]) -> f64 {
    let ch = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn surface() -> [u8; 3] {
    let c: Color = dp::SURFACE;
    [c.r(), c.g(), c.b()]
}

fn mount(
    theme: Theme,
) -> (
    HeadlessHarness<WidgetApp>,
    openapp_style::platform_bridge::ForceSystemThemeGuard,
) {
    let host_dark = theme.is_dark();
    let guard = openapp_style::platform_bridge::force_system_theme_for_test(theme);
    let _ = install_devtools_with(DevToolsConfig::default());
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(
            openapp_platform::WindowId::MAIN,
            openapp_platform::WindowId::MAIN,
        )
    });
    // w5-117: mounted the way the tool is, through the door, in a window whose
    // theme follows the host.
    let mut app =
        WidgetApp::new_once(|| WidgetApp::root(openapp_devtools::with_instrument_palette(root)));
    // The window is created, so its theme follows the host (without it the
    // window keeps the default light theme in either host).
    app.window_created(
        WindowId::MAIN,
        &openapp_platform::WindowConfig::default(),
        &openapp_platform::window::empty_window_handle_for_test_support(WindowId::MAIN),
    );
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    assert_eq!(
        h.app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .app_theme_for_test()
            .is_dark(),
        host_dark,
        "precondition: the window's theme is the host's"
    );
    // The Signals workspace (Cmd+Alt+2) over the P4.9.1 producer scene.
    let root = *h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .find(openapp_platform::query::Query::type_name("DevToolsRoot"))
        .first()
        .expect("the shell inside its palette scope");
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_focus(Some(root));
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("2".into()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_alt(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    common::ring_fixture::replay(&common::ring_fixture::load("p4_9_1_scene"));
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .arm_fault_force_full_clear();
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    (h, guard)
}

/// The longest vertical run, in any column of the pane's right-edge scrollbar
/// strip, of pixels clearing [`UI_CONTRAST`] against the pane surface —
/// returned in logical px.
fn longest_legible_strip_run(h: &mut HeadlessHarness<WidgetApp>) -> f32 {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let id = *rt
        .find(openapp_platform::query::Query::type_name(
            "SignalGraphPaneWidget",
        ))
        .first()
        .expect("the Signals workspace shows the SignalGraph pane");
    let pane = h.widget_bounds(id).expect("SignalGraph pane bounds");
    let (viewport, lowest) = {
        let arena = rt.arena();
        let graph = (arena.get(id).expect("pane id resolves") as &dyn std::any::Any)
            .downcast_ref::<SignalGraphPaneWidget>()
            .expect("the shown pane is a SignalGraphPaneWidget");
        let lowest = graph
            .painted_nodes()
            .iter()
            .map(|n| n.rect.origin.y + n.rect.size.height)
            .fold(0.0_f32, f32::max);
        (graph.painted_viewport(), lowest)
    };
    assert!(
        lowest > viewport.origin.y + viewport.size.height,
        "premise: the scene overflows the SignalGraph viewport ({viewport:?}, lowest node \
         bottom {lowest})"
    );
    let (pw, ph) = h.physical_size();
    let sf = pw as f32 / h.size().width;
    let rgba = h.framebuffer_rgba().to_vec();
    let x1 = (((pane.origin.x + pane.size.width) * sf) as u32).min(pw);
    let x0 = x1.saturating_sub(((STRIP + 6.0) * sf) as u32);
    let y0 = (pane.origin.y * sf) as u32;
    let y1 = (((pane.origin.y + pane.size.height) * sf) as u32).min(ph);
    let ground = surface();
    let mut best = 0u32;
    for x in x0..x1 {
        let mut run = 0u32;
        for y in y0..y1 {
            let o = ((y * pw + x) * 4) as usize;
            if contrast([rgba[o], rgba[o + 1], rgba[o + 2]], ground) >= UI_CONTRAST {
                run += 1;
                best = best.max(run);
            } else {
                run = 0;
            }
        }
    }
    best as f32 / sf
}

// SEAM-TEST-TAXONOMY: kind=production-shape-pixel-witness; mechanism=devtools_scroll_thumb_reads_devtools_palette_not_host_theme
#[test]
fn an_overflowing_devtools_pane_shows_a_legible_thumb_under_both_host_themes() {
    on_main(|| {
        for (theme, name) in [(Theme::light(), "light"), (Theme::dark(), "dark")] {
            let (mut h, _guard) = mount(theme);
            let run = longest_legible_strip_run(&mut h);
            assert!(
                run >= THUMB_MIN_LEN,
                "{name} host theme: the SignalGraph pane overflows but its scrollbar strip holds \
                 no thumb clearing {UI_CONTRAST}:1 against the DevTools surface (longest legible \
                 run {run:.1} px < {THUMB_MIN_LEN} px) — the thumb reads the HOST theme's ink"
            );
        }
    });
}
