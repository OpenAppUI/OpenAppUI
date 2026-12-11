use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paragraph};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable, Styled};
use openapp_widgets::{column, notification_banner};
use openapp_widgets_testkit::on_main;
use std::{cell::Cell, rc::Rc};
const VIEW: Size = Size {
    width: 500.0,
    height: 250.0,
};
const ACTION: &str = "Try again";
fn probe(mode: u8) {
    on_main(move || {
        let size = Signal::new(18.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            let banner = notification_banner("Message")
                .action(ACTION)
                .dismissible(true);
            let banner = if mode == 1 {
                banner.action_style(openapp_widget::InkFillStyle::new().font_size(size.clone()))
            } else {
                banner
            };
            let col = column().child(banner);
            if mode == 2 {
                col.font_size(size.clone())
            } else {
                col
            }
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        let mut ids = Vec::new();
        rt.arena().get(root).unwrap().children(&mut ids);
        for input in [18.0_f32, 48.0, 12.0, f32::NAN, 0.0, f32::INFINITY] {
            if mode != 1 && (!input.is_finite() || input <= 0.0) {
                continue;
            }
            let expected_size = if input.is_finite() && input > 0.0 {
                input
            } else {
                25.0
            };
            size.set(input);
            let mut t = Theme::light();
            t.type_scale.body = if mode == 0 { input } else { 25.0 };
            theme.set(t);
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            rt.tick(&[], VIEW, &mut painter);
            let visible: Vec<_> = painter
                .paragraph_records
                .iter()
                .filter(|paragraph| {
                    paragraph.intrinsic_size.width > 0.0 && paragraph.intrinsic_size.height > 0.0
                })
                .collect();
            assert_eq!(
                visible.len(),
                2,
                "message and action each paint once; native input overlays add no visible label"
            );
            let actual = visible.last().expect("visible action label");
            let expected = openapp_text::LaidOutParagraph::from_simple_string(
                ACTION,
                expected_size,
                Color::rgb(0, 0, 0),
                openapp_geo::LayoutDirection::Ltr,
            );
            assert_eq!(actual.intrinsic_size, expected.intrinsic_size());
            let pill = painter
                .calls
                .iter()
                .filter_map(|c| {
                    if let PaintCall::FillRrect { rect, .. } = c {
                        Some(*rect)
                    } else {
                        None
                    }
                })
                .nth(1)
                .unwrap();
            assert!(pill.size.width >= expected.intrinsic_size().width + 19.9);
            assert!(pill.size.height >= expected.intrinsic_size().height);
            let bounds = rt.bounds_for_test_support().get(ids[0]).unwrap();
            assert!(bounds.size.height >= expected.intrinsic_size().height);
            // w3-06 RE-POINT (not a weakening): the action label centres its
            // CAP BAND in its pill.
            let (trim_top, trim_bottom) = actual.trim_insets;
            let cap_centre = actual.origin.y
                + trim_top
                + (actual.intrinsic_size.height - trim_top - trim_bottom) * 0.5;
            assert!((cap_centre - pill.origin.y - pill.size.height * 0.5).abs() < 0.01);
        }
    });
}
#[test]
fn action_tracks_live_theme() {
    probe(0);
}
#[test]
fn action_tracks_explicit_and_invalid_sizes() {
    probe(1);
}
#[test]
fn action_inherits_ancestor_size() {
    probe(2);
}

#[test]
fn enlarged_action_is_clickable_before_first_paint() {
    on_main(|| {
        let hit = Rc::new(Cell::new(0));
        let mut rt = Runtime::new(WindowId::MAIN);
        let widget = rt.scope_run(|| {
            let banner = notification_banner("Message")
                .action(ACTION)
                .action_style(openapp_widget::InkFillStyle::new().font_size(40.0))
                .dismissible(true);
            let hit = hit.clone();
            banner
                .action_activated()
                .listen(move |_| hit.set(hit.get() + 1));
            column().child(banner)
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(widget));
        rt.set_root(root);
        rt.layout(VIEW);
        let mut ids = Vec::new();
        rt.arena().get(root).unwrap().children(&mut ids);
        let b = rt.bounds_for_test_support().get(ids[0]).unwrap();
        let w = openapp_text::LaidOutParagraph::from_simple_string(
            ACTION,
            40.0,
            Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width
            + 20.0;
        let p = Point::new(
            b.origin.x + b.size.width - 12.0 - 24.0 - 8.0 - w + 2.0,
            b.origin.y + b.size.height * 0.5,
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        SignalRuntime::flush();
        assert_eq!(
            hit.get(),
            0,
            "native Button activates on release, after its prepared leading edge accepts the press"
        );
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: p,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        SignalRuntime::flush();
        assert_eq!(
            hit.get(),
            1,
            "large label's leading edge is part of its prepared target"
        );
    });
}

#[test]
fn constrained_action_ink_stays_inside_band_and_clear_of_dismiss() {
    on_main(|| {
        let render = |label: &'static str| {
            let mut h = openapp_widgets_testkit::mount(
                Size {
                    width: 260.0,
                    height: 140.0,
                },
                move || {
                    openapp_widgets::container()
                        .background(openapp_paint::Paint::Solid(Color::rgb(255, 255, 255)))
                        .padding(openapp_geo::Insets::uniform(32.0))
                        .body(
                            notification_banner("")
                                .action(label)
                                .action_style(openapp_widget::InkFillStyle::new().font_size(48.0))
                                .dismissible(true)
                                .width(180.0)
                                .height(32.0),
                        )
                },
            );
            h.framebuffer_rgba().to_vec()
        };
        let short = render("M");
        let long = render("MMMMMMMMMMMMMMMM");
        let mut ink = 0;
        for (i, px) in long.chunks_exact(4).enumerate() {
            let x = i % 260;
            let y = i / 260;
            if !(31..=212).contains(&x) || !(31..=64).contains(&y) {
                assert_eq!(&px[..3], &[255, 255, 255], "ink escaped at {x},{y}");
            }
            if (176..212).contains(&x) && (32..64).contains(&y) {
                assert_eq!(
                    px,
                    &short[i * 4..i * 4 + 4],
                    "action overpainted dismiss region"
                );
            }
            if (42..168).contains(&x)
                && (36..60).contains(&y)
                && px[0] > 230
                && px[1] > 230
                && px[2] > 230
            {
                ink += 1;
            }
        }
        assert!(ink > 20, "large action must still have visible text");
    });
}
