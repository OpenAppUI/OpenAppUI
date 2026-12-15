//! Prepared regions remain the interaction source before any paint.
use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Color;
use openapp_signals::Signal;
use openapp_widgets::*;
use openapp_widgets_testkit::{on_main, prepare_widget_geometry, refresh_widget_geometry};

fn inside(parent: Rect, child: Rect) {
    assert!(child.origin.x >= parent.origin.x && child.origin.y >= parent.origin.y);
    assert!(child.size.width >= 0.0 && child.size.height >= 0.0);
    assert!(child.origin.x + child.size.width <= parent.origin.x + parent.size.width + 0.001);
    assert!(child.origin.y + child.size.height <= parent.origin.y + parent.size.height + 0.001);
}
fn color_regions(alpha: bool, tiny: bool) {
    on_main(move || {
        let mut picker = color_picker(Signal::new(Color::rgb(20, 80, 160))).alpha(alpha);
        let source = prepare_widget_geometry(&mut picker, Rect::new(17.0, 23.0, 300.0, 0.0));
        let owner = openapp_widget::GeometryBounds::default();
        owner.bind(source.read_only());
        for h in if tiny {
            vec![0.0, 1.0, 8.0, 17.0, 30.0]
        } else {
            vec![50.0, 180.0, 300.0]
        } {
            let b = openapp_geo::space::Rect::new(17.0, 23.0, 300.0, h);
            source.set(Some(b));
            refresh_widget_geometry(&picker, b);
            let sv = owner.to_committed_rect_with_offset(picker.sv_rect_for_test(), 0.0, 0.0);
            let hue = owner.to_committed_rect_with_offset(picker.hue_rect_for_test(), 0.0, 0.0);
            inside(b, sv);
            inside(b, hue);
            assert!(hue.origin.y >= sv.origin.y + sv.size.height);
            if alpha {
                let a = owner.to_committed_rect_with_offset(picker.alpha_rect_for_test(), 0.0, 0.0);
                inside(b, a);
                assert!(a.origin.y >= hue.origin.y + hue.size.height);
            } else {
                assert_eq!(
                    picker.alpha_rect_for_test(),
                    openapp_geo::space::Rect::<openapp_geo::space::Local>::default()
                );
            }
        }
    });
}
#[test]
fn direct_region_color_default() {
    color_regions(false, false);
}
#[test]
fn direct_region_color_alpha() {
    color_regions(true, false);
}
#[test]
fn direct_region_color_tiny() {
    color_regions(false, true);
}
#[test]
fn direct_region_color_alpha_tiny() {
    color_regions(true, true);
}
fn time_regions(seconds: bool) {
    on_main(move || {
        let locale = openapp_i18n::format_locale_signal()
            .map(|signal| signal.peek())
            .unwrap_or_default();
        let count =
            openapp_i18n::format::date::time_parts(0, 0, seconds.then_some(0), &locale).len();
        let mut picker = time_picker(Signal::new(Time::default())).seconds(seconds);
        let source = prepare_widget_geometry(&mut picker, Rect::new(0.0, 0.0, 0.0, 28.0));
        let owner = openapp_widget::GeometryBounds::default();
        owner.bind(source.read_only());
        for w in [0.0, 1.0, 132.0, 300.0] {
            let b = openapp_geo::space::Rect::new(0.0, 0.0, w, 28.0);
            source.set(Some(b));
            refresh_widget_geometry(&picker, b);
            let h =
                owner.to_committed_rect_with_offset(picker.hour_segment_rect_for_test(), 0.0, 0.0);
            let m = owner.to_committed_rect_with_offset(
                picker.minute_segment_rect_for_test(),
                0.0,
                0.0,
            );
            inside(b, h);
            inside(b, m);
            let inner = openapp_geo::BoxInsets::new(
                openapp_geo::Insets::uniform(1.0),
                openapp_geo::Insets::ZERO,
            )
            .content_rect(b);
            assert_eq!(h.origin, inner.origin);
            // A token gap separates adjoining segments, clamped to the
            // content width on tiny definite surfaces.
            let gap = openapp_style::Theme::light()
                .spacing
                .sm
                .min(inner.size.width / (count - 1) as f32);
            assert_eq!(m.origin.x, h.origin.x + (h.size.width + gap));
            assert_eq!(m.size, h.size);
            let s = owner.to_committed_rect_with_offset(
                picker.second_segment_rect_for_test(),
                0.0,
                0.0,
            );
            if seconds {
                inside(b, s);
                assert_eq!(s.origin.x, m.origin.x + (m.size.width + gap));
            } else {
                assert_eq!(
                    s,
                    Rect {
                        origin: inner.origin,
                        size: Size::default()
                    }
                );
            }
        }
    });
}
#[test]
fn direct_region_time_two_segments() {
    time_regions(false);
}
#[test]
fn direct_region_time_three_segments() {
    time_regions(true);
}
#[test]
fn direct_region_calendar_days_before_paint() {
    on_main(|| {
        let date = CalendarDate {
            year: 2024,
            month: 2,
            day: 1,
        };
        let mut calendar = calendar_view(Signal::new(date));
        let b = openapp_geo::space::Rect::new(0.0, 0.0, 280.0, 240.0);
        let source = prepare_widget_geometry(&mut calendar, b);
        let owner = openapp_widget::GeometryBounds::default();
        owner.bind(source.read_only());
        let mut previous = None;
        for day in 1..=29 {
            let cell = calendar
                .day_cell_rect_for_test(CalendarDate { day, ..date })
                .unwrap();
            let cell = owner.to_committed_rect_with_offset(cell, 0.0, 0.0);
            inside(b, cell);
            assert_eq!(cell.size.width, 40.0);
            assert_eq!(cell.size.height, 30.0);
            assert!(cell.origin.y >= 60.0);
            if let Some(p) = previous {
                let p: Rect = p;
                assert!(cell.origin.y > p.origin.y || cell.origin.x > p.origin.x);
            }
            previous = Some(cell);
        }
        assert!(calendar
            .day_cell_rect_for_test(CalendarDate { day: 30, ..date })
            .is_none());
    });
}
