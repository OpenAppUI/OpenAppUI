//! Pixel gate for modal card sizing — proves the declared `Sizing` shrinks the
//! painted CARD CHROME (scrim + rounded card surface), not just the child
//! placement asserted numerically in `behav_modal_dialog_sizing.rs`. Renders
//! through the real Skia `HeadlessHarness` (full `Runtime::tick` — modal anchor
//! + overlay paint) and samples the framebuffer.
//!
//! The discriminator point `(185, 300)` lies INSIDE the default 60% card
//! (`x ∈ [160, 640]` in an 800×600 window) but OUTSIDE the compact 360×200
//! sized card (`x ∈ [220, 580]`). So it is card-white on the DEFAULT modal and
//! dim scrim on the SIZED modal — the card chrome tracks the declared size.
//! On failure each test dumps a PNG to `/tmp` for a human LOOK.

#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{modal_dialog, text, Button};

const WINDOW: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// Center of the window — inside BOTH the 60% and the compact card (the
/// non-vacuous "the card is here at all" control).
const CENTER: (u32, u32) = (400, 300);
/// Inside the 60% default card but OUTSIDE the compact 360×200 card.
const DEAD_MARGIN: (u32, u32) = (185, 300);

/// A near-white card-surface pixel (the dialog card is `#FAFAFC`-ish).
fn is_card_surface(px: [u8; 4]) -> bool {
    px[0] > 200 && px[1] > 200 && px[2] > 200
}

/// A dim scrim / window pixel (the modal scrim is semi-transparent black).
fn is_scrim(px: [u8; 4]) -> bool {
    px[0] < 140 && px[1] < 140 && px[2] < 140
}

#[test]
fn sized_modal_card_chrome_is_compact() {
    common::on_main(|| {
        let build = || {
            WidgetApp::root(
                modal_dialog(Signal::new(true), text("Compact settings body"))
                    .title("Settings")
                    .action(Button::new("OK"))
                    .width(360.0)
                    .height(200.0),
            )
        };
        let mut harness = {
            let __w606_mount_app = WidgetApp::new(build);
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let center = harness.pixel_at(CENTER.0, CENTER.1);
        let margin = harness.pixel_at(DEAD_MARGIN.0, DEAD_MARGIN.1);
        assert!(
            is_card_surface(center),
            "sized modal: window center must be card surface; got {center:?}"
        );
        assert!(
            is_scrim(margin),
            "sized modal: {DEAD_MARGIN:?} (inside the old 60% card, outside the 360×200 card) \
             must be SCRIM — the card chrome must NOT extend there; got {margin:?}"
        );
    });
}

/// w5-62 (R1): an unsized card FITS its content; the 60 % card is the
/// caller's opt-in through the size door (`min_*` Percent 0.6), and its chrome
/// must still paint at that declared extent.
#[test]
fn default_modal_card_chrome_still_60_percent() {
    common::on_main(|| {
        let build = || {
            WidgetApp::root(
                modal_dialog(Signal::new(true), text("Default settings body"))
                    .title("Settings")
                    .action(Button::new("OK"))
                    .min_width(openapp_style::Dimension::Percent(0.6))
                    .min_height(openapp_style::Dimension::Percent(0.6)),
            )
        };
        let mut harness = {
            let __w606_mount_app = WidgetApp::new(build);
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let center = harness.pixel_at(CENTER.0, CENTER.1);
        let margin = harness.pixel_at(DEAD_MARGIN.0, DEAD_MARGIN.1);
        assert!(
            is_card_surface(center),
            "default modal: window center must be card surface; got {center:?}"
        );
        assert!(
            is_card_surface(margin),
            "default modal: {DEAD_MARGIN:?} must be inside the 60% card (card surface) — \
             the declared 60 % card's chrome; got {margin:?}"
        );
    });
}
