use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paragraph};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable, Styled};
use openapp_widgets::Accessible as _;
use openapp_widgets::{column, date_picker, CalendarDate};
use openapp_widgets_testkit::on_main;
const VIEW: Size = Size {
    width: 600.0,
    height: 300.0,
};

fn probe(mode: u8, placeholder: bool) {
    on_main(move || {
        let size = Signal::new(18.0);
        let date = Signal::new(Some(CalendarDate::from_ymd(2026, 9, 13)));
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            let field = date_picker(date.clone())
                .width(220.0)
                .accessibility_label("Date");
            let field = if placeholder {
                field.placeholder("Choose date")
            } else {
                field
            };
            let field = if mode == 1 {
                field.font_size(size.clone())
            } else {
                field
            };
            let parent = column().child(field);
            if mode == 2 {
                parent.font_size(size.clone())
            } else {
                parent
            }
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        let mut children = Vec::new();
        rt.arena().get(root).unwrap().children(&mut children);
        let id = children[0];
        for (input, value) in [
            (18.0_f32, 18.0),
            (28.0, 28.0),
            (12.0, 12.0),
            (0.0, 25.0),
            (f32::NAN, 25.0),
            (f32::INFINITY, 25.0),
        ] {
            if mode != 1 && (!input.is_finite() || input <= 0.0) {
                continue;
            }
            size.set(input);
            let mut next = Theme::light();
            next.type_scale.body = if mode == 0 { value } else { 25.0 };
            theme.set(next);
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            rt.tick(&[], VIEW, &mut painter);
            let label = rt
                .arena()
                .get(id)
                .unwrap()
                .accessibility()
                .unwrap()
                .value
                .unwrap();
            let label = if label.is_empty() {
                "Choose date".to_string()
            } else {
                label
            };
            let expected = openapp_text::LaidOutParagraph::from_simple_string(
                &label,
                value,
                Color::rgb(0, 0, 0),
                openapp_geo::LayoutDirection::Ltr,
            );
            let actual = painter
                .paragraph_records
                .first()
                .expect("field text is painted");
            assert_eq!(actual.intrinsic_size, expected.intrinsic_size());
            let frame = painter
                .calls
                .iter()
                .find_map(|c| match c {
                    PaintCall::FillRrect { rect, .. } => Some(*rect),
                    _ => None,
                })
                .unwrap();
            let bounds = rt.bounds_for_test_support().get(id).unwrap();
            assert!(bounds.size.height >= value + 14.0);
            assert_eq!(frame.size.height, bounds.size.height);
            // w3-06 RE-POINT (not a weakening): the field's value is centred
            // by its CAP BAND, not by the leading-inflated line box — the same
            // assertion, stated about the band the reader sees.
            let (trim_top, trim_bottom) = expected.text_box_trim_insets();
            let cap_top = actual.origin.y + trim_top;
            let cap_bottom = actual.origin.y + actual.intrinsic_size.height - trim_bottom;
            assert!(
                ((cap_top + cap_bottom) * 0.5 - frame.origin.y - frame.size.height * 0.5).abs()
                    < 0.01,
                "the value's cap band [{cap_top}, {cap_bottom}] must centre in the frame \
                 [{}, {}]",
                frame.origin.y,
                frame.origin.y + frame.size.height
            );
            assert_eq!(rt.popup_stack_depth(), 0);
        }
    });
}
#[test]
fn date_value_tracks_theme() {
    probe(0, false);
}
#[test]
fn date_placeholder_tracks_theme() {
    probe(0, true);
}
#[test]
fn date_value_tracks_explicit_size() {
    probe(1, false);
}
#[test]
fn date_placeholder_tracks_explicit_size() {
    probe(1, true);
}
#[test]
fn date_value_inherits_parent_size() {
    probe(2, false);
}

#[test]
fn date_full_allotted_area_remains_clickable_with_large_text() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 9, 13))))
                .font_size(24.0)
                .height(160.0)
                .width(220.0)
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        let mut painter = MockPainter::default();
        rt.tick(&[], VIEW, &mut painter);
        let frame = painter
            .calls
            .iter()
            .find_map(|c| match c {
                PaintCall::FillRrect { rect, .. } => Some(*rect),
                _ => None,
            })
            .unwrap();
        let bounds = rt.bounds_for_test_support().get(root).unwrap();
        let point = Point::new(
            bounds.origin.x + bounds.size.width * 0.5,
            bounds.origin.y + bounds.size.height * 0.75,
        );
        assert!(point.y > frame.origin.y + frame.size.height);
        rt.tick(
            &[openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()],
            VIEW,
            &mut MockPainter::default(),
        );
        assert_eq!(rt.popup_stack_depth(), 1);
    });
}

#[test]
fn constrained_date_text_is_clipped_to_its_frame() {
    on_main(|| {
        let mut h = openapp_widgets_testkit::mount(
            Size {
                width: 240.0,
                height: 140.0,
            },
            || {
                openapp_widgets::container()
                    .background(openapp_paint::Paint::Solid(Color::rgb(255, 255, 255)))
                    .padding(openapp_geo::Insets::uniform(32.0))
                    .body(
                        date_picker(Signal::new(Some(CalendarDate::from_ymd(2026, 9, 13))))
                            .placeholder("Long date placeholder")
                            .font_size(32.0)
                            // w3-34b: the trigger's text height is its minimum
                            // — a frame shorter than its text is the author's
                            // explicit override, `.min_height(..)`.
                            .min_height(20.0)
                            .height(20.0)
                            .width(120.0),
                    )
            },
        );
        let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
        let frame = rt
            .bounds_snapshot_for_test()
            .into_iter()
            .find_map(|(id, rect)| {
                (rt.arena().get(id).unwrap().type_name() == "DatePicker").then_some(rect)
            })
            .unwrap();
        assert_eq!(frame.size.height, 20.0);
        let pixels = h.framebuffer_rgba();
        let mut dark_inside = 0;
        for (i, px) in pixels.chunks_exact(4).enumerate() {
            let x = (i % 240) as f32;
            let y = (i / 240) as f32;
            let in_frame = x >= frame.origin.x - 1.0
                && x <= frame.origin.x + frame.size.width + 1.0
                && y >= frame.origin.y - 1.0
                && y <= frame.origin.y + frame.size.height + 1.0;
            if in_frame {
                if px[0] < 160 {
                    dark_inside += 1;
                }
            } else {
                assert_eq!(
                    &px[..3],
                    &[255, 255, 255],
                    "text leaked outside constrained frame at ({x},{y})"
                );
            }
        }
        assert!(
            dark_inside > 100,
            "clipping must retain visible text, not remove the label"
        );
    });
}
