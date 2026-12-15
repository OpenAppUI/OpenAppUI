//! **state-slot-overlay — a padding-only base slot keeps the stock fill.**
//!
//! `button("OK").style(Style { padding, .. })` sets ONLY a padding in the
//! `base` state slot. A user state slot overlays the stock slot PER FIELD, so
//! one call follows one rule:
//!
//! * the padding is HONOURED — the button grows;
//! * every stock field the slot leaves `None` SURVIVES — the primary
//!   background stays (and with it the `on_primary` ink and the radius).
//!
//! This was the characterization of the retired whole-slot replace (the
//! padding honoured through a side-read while the stock fill fell to the reset
//! default, a transparent button); state-slot-overlay flipped it.

#![forbid(unsafe_code)]

use openapp_geo::{Insets, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable, Theme};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{button, column, spacer_of};

use crate::common::on_main;

fn mount(build: fn() -> Box<dyn Widget>) -> (HeadlessHarness<WidgetApp>, Rect) {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column()
                .child(spacer_of(24.0))
                .child(openapp_widgets::row().child(spacer_of(24.0)).child(build())),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 320.0,
            height: 200.0,
        };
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
    let id = h.tab_order()[0];
    let r = h.widget_bounds(id).expect("button bounds");
    (h, r)
}

/// The pixel 3 px inside the button's left edge at its vertical middle —
/// inside the fill, left of the label.
fn fill_px(h: &mut HeadlessHarness<WidgetApp>, r: Rect) -> [u8; 3] {
    let (w, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let x = r.origin.x.floor() as usize + 3;
    let y = (r.origin.y + r.size.height * 0.5).floor() as usize;
    let o = (y * w as usize + x) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2]]
}

#[test]
fn base_slot_padding_is_honoured_and_the_stock_fill_survives() {
    on_main(|| {
        let (mut stock_h, stock) = mount(|| Box::new(button("OK")));
        let (mut padded_h, padded) = mount(|| {
            Box::new(button("OK").style(Style::default().with_padding(Insets::uniform(20.0))))
        });
        let primary = Theme::light().primary;
        let primary = [primary.r(), primary.g(), primary.b()];

        // Padding honoured.
        assert!(
            padded.size.width > stock.size.width && padded.size.height > stock.size.height,
            "the base-slot padding reaches layout: stock {stock:?}, padded {padded:?}"
        );
        // Control: the stock button IS filled with primary there.
        assert_eq!(fill_px(&mut stock_h, stock), primary, "setup: stock fill");

        // The stock fill survives the padding-only base slot (per-field overlay).
        assert_eq!(
            fill_px(&mut padded_h, padded),
            primary,
            "`.style(Style {{ padding }})` sets only the padding: the stock primary \
             fill must survive (a user state slot overlays the stock slot per field)"
        );
    });
}
