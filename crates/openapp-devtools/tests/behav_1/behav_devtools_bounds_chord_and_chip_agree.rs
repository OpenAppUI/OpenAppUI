//! One bounds overlay: the accelerator+Shift+B chord and the status-bar
//! Bounds chip drive the same flag.
//!
//! The widget runtime intercepts accelerator+Shift+B in every window
//! (DevTools' own included) and flips the layout-bounds overlay. The Bounds
//! chip must read and write that same flag; a chip bound to a second,
//! DevTools-local "bounds" flag stays dark after the chord and enables a
//! different overlay when clicked.
//!
//! Observables: the chip's active paint (its accent outline, read from the
//! framebuffer) and the runtime's `layout_bounds_overlay_enabled()`.

#![forbid(unsafe_code)]

use openapp_devtools::{install_devtools_with, DevToolsConfig, DevToolsRoot};
use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_widget::WidgetApp;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const DEVTOOLS_RAW: u64 = 7;
const WIN: Size = Size {
    width: 1000.0,
    height: 650.0,
};
// Status-bar chip layout contract (mirrors `window_widget::overlay_chip_rect`).
const OUTER_PADDING: f32 = 6.0;
const STATUS_HEIGHT: f32 = 24.0;
const CHIP_WIDTH: f32 = 30.0;
const CMDK_W: f32 = 46.0;
const CHIP_GAP: f32 = 6.0;
const CHIP_HEIGHT: f32 = 18.0;

fn devtools_window() -> WindowId {
    WindowId::from_raw(std::num::NonZeroU64::new(DEVTOOLS_RAW).expect("non-zero"))
}

fn is_devtools_window(window: WindowId) -> bool {
    window.raw().get() == DEVTOOLS_RAW
}

fn mount() -> HeadlessHarness<WidgetApp> {
    let _ = install_devtools_with(DevToolsConfig::default());
    let _ = openapp_widget::set_devtools_window_predicate(is_devtools_window);
    openapp_text::install_default_text_model_registry_factory();
    let root = openapp_widget::build_arena::paint_build(|| {
        DevToolsRoot::new_for_test(WindowId::MAIN, devtools_window())
    });
    let app =
        openapp_devtools::in_instrument_palette(WidgetApp::new_as_once(devtools_window(), || {
            WidgetApp::root(root)
        }));
    let mut harness = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    let _ = harness.tick();
    let _ = harness.tick();
    let root = harness
        .app()
        .runtime(devtools_window())
        .expect("DevTools runtime")
        .root()
        .expect("root mounted");
    harness
        .app_mut()
        .runtime_mut(devtools_window())
        .expect("DevTools runtime")
        .set_focus(Some(root));
    let _ = harness.tick();
    harness
}

/// The Bounds chip (overlay chip 0, left-most of the five).
fn bounds_chip() -> Rect {
    let bar_w = WIN.width - 2.0 * OUTER_PADDING;
    let right = OUTER_PADDING + bar_w - 8.0;
    let cmdk_left = right - CMDK_W;
    let slot_from_right = 4.0;
    let x = cmdk_left - CHIP_GAP - (slot_from_right + 1.0) * (CHIP_WIDTH + CHIP_GAP) + CHIP_GAP;
    Rect {
        origin: Point::new(x, OUTER_PADDING + (STATUS_HEIGHT - CHIP_HEIGHT) * 0.5),
        size: Size {
            width: CHIP_WIDTH,
            height: CHIP_HEIGHT,
        },
    }
}

/// The active chip paints a strongly blue accent outline; no inactive chip
/// element does (blue minus red stays under 20 there).
fn chip_is_active(h: &mut HeadlessHarness<WidgetApp>, rect: Rect) -> bool {
    let x0 = rect.origin.x as u32;
    let x1 = (rect.origin.x + rect.size.width) as u32;
    let y0 = rect.origin.y as u32;
    let y1 = (rect.origin.y + rect.size.height) as u32;
    let mut max_br = i32::MIN;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let px = h.pixel_at(x, y);
            max_br = max_br.max(i32::from(px[2]) - i32::from(px[0]));
        }
    }
    max_br > 100
}

fn accel_shift_b(h: &mut HeadlessHarness<WidgetApp>) {
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("b".to_string()),
            modifiers: Modifiers::NONE
                .with_cmd(true)
                .with_shift(true)
                .with_accelerator(true),
            repeat: false,
        }
        .build(),
    );
    let _ = h.tick();
    let _ = h.tick();
}

/// The point the harness clicks for a chip: its centre.
fn center(rect: Rect) -> Point {
    Point::new(
        rect.origin.x + rect.size.width * 0.5,
        rect.origin.y + rect.size.height * 0.5,
    )
}

#[test]
fn bounds_chord_lights_the_bounds_chip() {
    on_main(|| {
        let mut h = mount();
        let chip = bounds_chip();
        assert!(
            !openapp_widget::layout_bounds_overlay_enabled() && !chip_is_active(&mut h, chip),
            "premise: the layout-bounds overlay starts off and the Bounds chip dark"
        );
        accel_shift_b(&mut h);
        assert!(
            openapp_widget::layout_bounds_overlay_enabled(),
            "premise: accelerator+Shift+B flips the runtime's layout-bounds overlay"
        );
        assert!(
            chip_is_active(&mut h, chip),
            "accelerator+Shift+B turned the bounds overlay on, but the Bounds chip still \
             reads a different flag and paints inactive"
        );
    });
}

#[test]
fn bounds_chip_click_enables_the_runtime_overlay() {
    on_main(|| {
        let mut h = mount();
        let chip = bounds_chip();
        let _ = h.click_at(center(chip));
        let _ = h.tick();
        assert!(
            chip_is_active(&mut h, chip),
            "premise: clicking the Bounds chip turns it active"
        );
        assert!(
            openapp_widget::layout_bounds_overlay_enabled(),
            "the Bounds chip turned on a DevTools-local flag, not the layout-bounds overlay \
             accelerator+Shift+B toggles: two bounds overlays, one chord"
        );
        let _ = h.click_at(center(chip));
        let _ = h.tick();
        assert!(
            !openapp_widget::layout_bounds_overlay_enabled() && !chip_is_active(&mut h, chip),
            "a second click turns the same overlay off"
        );
    });
}
