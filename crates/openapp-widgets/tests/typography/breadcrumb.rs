use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paragraph};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable, Styled};
use openapp_widgets::{breadcrumb, column};
use openapp_widgets_testkit::on_main;
use std::{cell::Cell, rc::Rc};
const VIEW: Size = Size {
    width: 700.0,
    height: 400.0,
};
fn probe(explicit: bool) {
    on_main(move || {
        let size = Signal::new(18.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            let b = breadcrumb(
                Signal::new(vec!["WWWWWW".to_string(), "iiiiii".to_string()]),
                |s: &String| s.clone(),
            );
            column().child(if explicit {
                b.font_size(size.clone())
            } else {
                b
            })
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        for value in [18.0, 32.0, 13.0] {
            size.set(value);
            let mut t = Theme::light();
            t.type_scale.small = if explicit { 25.0 } else { value };
            theme.set(t);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            rt.tick(&[], VIEW, &mut p);
            let labels: Vec<_> = p
                .paragraph_records
                .iter()
                .filter(|p| p.glyph_count == 6)
                .collect();
            assert_eq!(labels.len(), 2);
            let chips: Vec<_> = p
                .calls
                .iter()
                .filter_map(|c| {
                    if let PaintCall::FillRrect { rect, radius, .. } = c {
                        (*radius == 4.0).then_some(*rect)
                    } else {
                        None
                    }
                })
                .collect();
            assert_eq!(chips.len(), 2);
            for (i, s) in ["WWWWWW", "iiiiii"].iter().enumerate() {
                let expected = openapp_text::LaidOutParagraph::from_simple_string(
                    s,
                    value,
                    Color::rgb(0, 0, 0),
                    openapp_geo::LayoutDirection::Ltr,
                )
                .intrinsic_size();
                assert_eq!(labels[i].intrinsic_size, expected);
                assert!(
                    (chips[i].size.width - (expected.width + 16.0).max(24.0)).abs() < 0.01,
                    "chip must use measured text width"
                );
                assert!(chips[i].size.height >= expected.height + 11.0);
            }
            assert!(
                chips[0].size.width > chips[1].size.width * 1.5,
                "equal character counts have unequal measured widths"
            );
        }
    });
}
#[test]
fn chips_track_live_small_role_and_measured_widths() {
    probe(false);
}
#[test]
fn chips_track_explicit_size_and_measured_widths() {
    probe(true);
}
#[test]
fn enlarged_chip_is_clickable_before_paint() {
    on_main(|| {
        let hit = Rc::new(Cell::new(false));
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            let b = breadcrumb(Signal::new(vec!["Wide label".to_string()]), |s: &String| {
                s.clone()
            })
            .font_size(32.0);
            let hit = hit.clone();
            b.clicked().listen(move |_| hit.set(true));
            openapp_widgets::container()
                .padding(openapp_geo::Insets::uniform(40.0))
                .body(column().child(b))
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        rt.layout(VIEW);
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(200.0, 70.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        SignalRuntime::flush();
        assert!(hit.get());
    });
}

#[test]
fn popup_labels_follow_source_while_open_and_after_reopening() {
    on_main(|| {
        let size = Signal::new(20.0);
        let selected = Rc::new(Cell::new(usize::MAX));
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            let b = breadcrumb(
                Signal::new(
                    vec!["Root", "HiddenOne", "HiddenTwo", "Parent", "Current"]
                        .into_iter()
                        .map(String::from)
                        .collect::<Vec<_>>(),
                ),
                |s: &String| s.clone(),
            )
            .font_size(size.clone());
            let selected = selected.clone();
            b.clicked().listen(move |(i, _)| selected.set(*i));
            column().child(b)
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        for opening_size in [20.0, 15.0] {
            size.set(opening_size);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            rt.tick(&[], VIEW, &mut p);
            let ellipse = p
                .calls
                .iter()
                .filter_map(|c| {
                    if let PaintCall::FillRrect { rect, radius, .. } = c {
                        (*radius == 4.0).then_some(*rect)
                    } else {
                        None
                    }
                })
                .nth(1)
                .unwrap();
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(
                        ellipse.origin.x + ellipse.size.width * 0.5,
                        ellipse.origin.y + 10.0,
                    ),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let mut last = openapp_geo::space::Point::ZERO;
            for value in [opening_size, 30.0] {
                size.set(value);
                SignalRuntime::flush();
                let mut painter = MockPainter::default();
                for _ in 0..2 {
                    rt.tick(&[], VIEW, &mut painter);
                }
                assert_eq!(rt.popup_stack_depth(), 1);
                let records: Vec<_> = painter
                    .paragraph_records
                    .iter()
                    .filter(|r| r.glyph_count == 9)
                    .collect();
                assert!(records.len() >= 2, "popup rows must paint");
                for row in &records {
                    assert_eq!(row.intrinsic_size.height, crate::line(value));
                }
                last = records.last().unwrap().origin;
            }
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: openapp_geo::space::Point::new(last.x + 2.0, last.y + 2.0),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            rt.tick(&[], VIEW, &mut p);
            assert_eq!(
                selected.get(),
                2,
                "second popup row routes to the original segment"
            );
            assert_eq!(rt.popup_stack_depth(), 0);
        }
    });
}

#[test]
fn constrained_chip_clips_large_text_to_allotted_bounds() {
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
                        breadcrumb(
                            Signal::new(vec!["A long large label".to_string()]),
                            |s: &String| s.clone(),
                        )
                        .font_size(32.0)
                        .width(110.0)
                        .height(20.0),
                    )
            },
        );
        let pixels = h.framebuffer_rgba();
        let mut ink = 0;
        for (i, px) in pixels.chunks_exact(4).enumerate() {
            let x = i % 240;
            let y = i / 240;
            if !(31..=142).contains(&x) || !(31..=52).contains(&y) {
                assert_eq!(&px[..3], &[255, 255, 255], "chip escaped at {x},{y}");
            } else if px[0] < 200 {
                ink += 1;
            }
        }
        assert!(ink > 20, "clipping must retain visible text");
    });
}
