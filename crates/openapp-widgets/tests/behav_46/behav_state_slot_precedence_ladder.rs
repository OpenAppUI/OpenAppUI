//! **state-slot-overlay — one precedence ladder, per field, end to end.**
//!
//! For a RESET chrome field (`background`) on a widget with both axes
//! (TextField): stock pack < `Styled` property < `Styleable` base slot <
//! the slot of the live pseudo-state. Each layer overlays only the field it
//! sets, so a layer that sets something ELSE leaves the lower layer's fill in
//! place. Pixels, real focus (Tab).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Rect, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::event::Key;
use openapp_signals::Signal;
use openapp_style::{Style, Styleable, Theme};
use openapp_text::EditHistory;
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{column, spacer_of, text_field, Styled};

use crate::common::on_main;

const PROP: Color = Color::rgb(0xC0, 0x20, 0x20);
const BASE: Color = Color::rgb(0x20, 0xC0, 0x20);
const FOCUS: Color = Color::rgb(0x20, 0x20, 0xC0);

fn mount(build: fn() -> Box<dyn Widget>, focus: bool) -> [u8; 3] {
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
            height: 160.0,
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
    if focus {
        let _ = h.press_key(Key::Tab);
        {
            let __w606_frame_count: u64 = 4;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    }
    let r: Rect = h.widget_bounds(id).expect("field bounds");
    // Inside the fill, clear of the border, the text and the ring.
    let (x, y) = (
        (r.origin.x + r.size.width - 12.0) as usize,
        (r.origin.y + r.size.height * 0.5) as usize,
    );
    let (w, _) = h.physical_size();
    let rgba = h.framebuffer_rgba();
    let o = (y * w as usize + x) * 4;
    [rgba[o], rgba[o + 1], rgba[o + 2]]
}

fn rgb(c: Color) -> [u8; 3] {
    [c.r(), c.g(), c.b()]
}

fn bg(c: Color) -> Style {
    Style::default().with_background(c)
}

fn empty() -> EditHistory<openapp_text::GapBuffer> {
    EditHistory::new(openapp_text::GapBuffer::new())
}

#[test]
fn background_ladder_stock_property_base_slot_state_slot() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let surface = Theme::light().surface;

        // Stock.
        assert_eq!(
            mount(|| Box::new(text_field(empty()).build()), false),
            rgb(surface)
        );
        // Property over stock.
        assert_eq!(
            mount(
                || Box::new(text_field(empty()).background(Paint::Solid(PROP)).build()),
                false
            ),
            rgb(PROP),
            "a `.background(..)` property beats the stock fill"
        );
        // Base slot over property.
        assert_eq!(
            mount(
                || {
                    Box::new(
                        text_field(empty())
                            .background(Paint::Solid(PROP))
                            .style(bg(BASE))
                            .build(),
                    )
                },
                false
            ),
            rgb(BASE),
            "the `.style(..)` base slot beats the property"
        );
        // A base slot setting ANOTHER field leaves the property's fill.
        assert_eq!(
            mount(
                || {
                    Box::new(
                        text_field(empty())
                            .background(Paint::Solid(PROP))
                            .style(Style::default().with_corner_radius(2.0))
                            .build(),
                    )
                },
                false
            ),
            rgb(PROP),
            "a base slot that sets only the radius keeps the property's fill"
        );
        // The live state's slot over the base slot…
        let focused = || {
            Box::new(
                text_field(empty())
                    .background(Paint::Solid(PROP))
                    .style(bg(BASE))
                    .focus_style(bg(FOCUS))
                    .build(),
            ) as Box<dyn Widget>
        };
        assert_eq!(
            mount(focused, true),
            rgb(FOCUS),
            "focused: the focus slot wins"
        );
        // …only while that state is live.
        assert_eq!(
            mount(focused, false),
            rgb(BASE),
            "unfocused: the base slot stands"
        );
    });
}
