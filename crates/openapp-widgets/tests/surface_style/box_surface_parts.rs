//! Surface-part content must consume border bands, not only their painter.
use openapp_geo::{Point, Size};
use openapp_paint::Color;
use openapp_signals::Signal;
use openapp_style::{Border, BorderStyle};
use openapp_widget::{Styled, SurfaceStyle};
use openapp_widgets::{container, dialog, number_field, time_picker, Time};
use openapp_widgets_testkit::{mount, on_main};

fn frame(width: f32) -> SurfaceStyle {
    SurfaceStyle::new().border(edge(width))
}

/// The same border as a field's own `Styled::border` (family 3 retired the
/// field controls' `frame_style` part: the frame is their primary surface).
fn edge(width: f32) -> Border {
    Border::new(width, BorderStyle::Solid, Color::rgb(190, 30, 40))
}

#[test]
fn number_field_child_is_inside_the_reserved_frame_band() {
    on_main(|| {
        let h = mount(
            Size {
                width: 180.0,
                height: 40.0,
            },
            || number_field(Signal::new(Some(1.0_f64))).border(edge(6.0)),
        );
        let bounds = h.annotations().bounds;
        assert!(
            bounds.iter().any(|(_, r)| r.origin.x >= 6.0
                && r.origin.y >= 6.0
                && r.origin.x + r.size.width <= 174.0
                && r.origin.y + r.size.height <= 34.0),
            "embedded field must fit within the frame: {bounds:?}"
        );
    });
}

#[test]
fn time_picker_border_is_not_a_scroll_segment_and_live_width_reprepares() {
    on_main(|| {
        let value = Signal::new(Time::from_hms(12, 30, 0));
        let edge = Signal::new(Border::new(
            6.0,
            BorderStyle::Solid,
            Color::rgb(190, 30, 40),
        ));
        let mut h = mount(
            Size {
                width: 100.0,
                height: 40.0,
            },
            || time_picker(value.clone()).border(edge.clone()),
        );
        h.scroll_at(Point::new(2.0, 20.0), 0.0, 1.0);
        assert_eq!(
            value.peek(),
            Time::from_hms(12, 30, 0),
            "frame border must not change a time segment"
        );
        h.scroll_at(Point::new(30.0, 20.0), 0.0, 1.0);
        assert_ne!(
            value.peek().hour,
            12,
            "content region must remain interactive"
        );
        let before = value.peek();
        edge.set(Border::new(
            16.0,
            BorderStyle::Solid,
            Color::rgb(190, 30, 40),
        ));
        h.scroll_at(Point::new(12.0, 20.0), 0.0, 1.0);
        assert_eq!(
            value.peek(),
            before,
            "live border change must reach interaction before repaint"
        );
    });
}

#[test]
fn dialog_card_reserves_its_border_in_addition_to_content_padding() {
    on_main(|| {
        let h = mount(
            Size {
                width: 200.0,
                height: 100.0,
            },
            || dialog(container()).card_style(frame(4.0)),
        );
        assert!(
            h.annotations()
                .bounds
                .iter()
                .any(|(_, r)| r.origin.x == 20.0 && r.origin.y == 20.0),
            "card border plus default padding must place the content: {:?}",
            h.annotations().bounds
        );
    });
}

#[test]
fn date_picker_natural_height_adds_the_frame_border() {
    on_main(|| {
        use openapp_widget::Widget;
        use openapp_widgets::{date_picker, CalendarDate};
        let theme = openapp_style::ComputedStyle::root_default();
        let plain =
            date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 9, 14)))).border(edge(0.0));
        let edged =
            date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 9, 14)))).border(edge(6.0));
        let a = plain
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(Some(160.0), None))
        .size;
        let b = edged
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(Some(160.0), None))
        .size;
        assert_eq!(
            b.width, a.width,
            "available width describes the complete control"
        );
        assert_eq!(
            b.height,
            a.height + 12.0,
            "natural height includes both border bands"
        );
    });
}

#[test]
fn calendar_natural_measurement_adds_its_panel_border() {
    on_main(|| {
        use openapp_widget::Widget;
        use openapp_widgets::{calendar_view, CalendarDate};
        let theme = openapp_style::ComputedStyle::root_default();
        let plain = calendar_view(Signal::new(CalendarDate::from_ymd(2026, 9, 14)));
        let edged =
            calendar_view(Signal::new(CalendarDate::from_ymd(2026, 9, 14))).panel_style(frame(6.0));
        let a = plain
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(None, None))
        .size;
        let b = edged
            .measure_context(&openapp_widget::MeasureCtx::new(
                &theme,
                openapp_geo::LayoutDirection::Ltr,
                1.0,
            ))
            .unwrap()(openapp_widget::MeasureInput::new(None, None))
        .size;
        assert_eq!(
            b,
            Size {
                width: a.width + 12.0,
                height: a.height + 12.0
            }
        );
    });
}

#[test]
fn form_card_reserves_border_before_its_wrapper_padding() {
    on_main(|| {
        use openapp_widget::{PaintCtx, Renderable, Widget};
        use openapp_widgets::{form_dialog, FormError, FormField, FormFields};
        struct Fields;
        impl Renderable for Fields {
            fn paint(
                &self,
                _: &mut PaintCtx<'_>,
                _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
            ) {
            }
        }
        impl Widget for Fields {
            fn intrinsic_size(
                &self,
                _: &openapp_widget::MeasureCtx<'_>,
            ) -> Option<openapp_widget::IntrinsicSize> {
                Some(openapp_widget::IntrinsicSize::new(Size {
                    width: 50.0,
                    height: 10.0,
                }))
            }
            fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
                None
            }
        }
        impl FormFields for Fields {
            type Values = ();
            fn fields(&self) -> Vec<FormField> {
                vec![]
            }
            fn values(&self) {}
            fn validate(&self) -> Result<(), FormError> {
                Ok(())
            }
        }
        let mut h = mount(
            Size {
                width: 200.0,
                height: 100.0,
            },
            || form_dialog(Signal::new(true), Fields).card_style(frame(4.0)),
        );
        // The card hugs its content, so where it starts is the face's. The
        // rule is the reservation — the wrapper starts border 4 + padding 8
        // inside the card's PAINTED left edge (the first pixel of the card's
        // red border on the window's middle row).
        let rgba = h.framebuffer_rgba();
        let scale = ((rgba.len() / 4) as f32 / (200.0 * 100.0)).sqrt();
        let row = (50.0 * scale) as usize;
        let width = (200.0 * scale) as usize;
        let card_left = (0..width)
            .find(|&x| {
                let i = (row * width + x) * 4;
                rgba[i] > 150 && rgba[i + 1] < 80 && rgba[i + 2] < 90
            })
            .expect("the card paints its red border on the middle row")
            as f32
            / scale;
        assert!(h.annotations().bounds.iter().any(|(_, r)| (r.origin.x - (card_left + 4.0 + 8.0)).abs() < 0.001),
            "the card reserves border 4 then padding 8: its wrapper starts at the card's painted left edge {card_left} + 12: {:?}", h.annotations().bounds);
    });
}
