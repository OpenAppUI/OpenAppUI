use openapp_geo::{Insets, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Paragraph};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{Runtime, Sizable, Styled};
use openapp_widgets::{column, container, Badge, WidgetBadge};
use openapp_widgets_testkit::on_main;
fn probe(explicit: bool, overlay: bool) {
    on_main(move || {
        let font = Signal::new(18.0);
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            let b = Badge::label("WWii");
            let b = if explicit {
                b.font_size(font.clone())
            } else {
                b
            };
            let child: Box<dyn openapp_widget::Widget> = if overlay {
                Box::new(openapp_widgets_testkit::test_box(120.0, 80.0).badge(b))
            } else {
                Box::new(b)
            };
            column().child(child)
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        let theme = Signal::new(Theme::light());
        rt.subscribe_theme(theme.clone());
        for value in [18.0, 32.0, 11.0] {
            font.set(value);
            let mut t = Theme::light();
            t.type_scale.caption = if explicit { 25.0 } else { value };
            theme.set(t);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            rt.tick(
                &[],
                Size {
                    width: 500.0,
                    height: 300.0,
                },
                &mut p,
            );
            let text = p.paragraph_records.last().unwrap();
            let shaped = openapp_text::LaidOutParagraph::from_simple_string(
                "WWii",
                value,
                Color::rgb(0, 0, 0),
                openapp_geo::LayoutDirection::Ltr,
            );
            let expected = shaped.intrinsic_size();
            let ink = shaped.ink_bounds();
            assert_eq!(text.intrinsic_size, expected);
            let pill = p
                .calls
                .iter()
                .find_map(|c| {
                    if let PaintCall::FillRrect { rect, radius, .. } = c {
                        Some((*rect, *radius))
                    } else {
                        None
                    }
                })
                .unwrap();
            assert!(
                (pill.0.size.width - (expected.width + stock_badge_padding_x() * 2.0)).abs() < 0.01,
                "badge must reserve measured glyph width"
            );
            assert!(pill.0.size.height >= expected.height + 5.0);
            assert_eq!(pill.1, pill.0.size.height * 0.5);
            // badge-chip-styled: a badge label is centred by its INK box on
            // both axes.
            assert!(
                (text.origin.x + ink.origin.x + ink.size.width * 0.5
                    - pill.0.origin.x
                    - pill.0.size.width * 0.5)
                    .abs()
                    < 0.01
            );
            assert!(
                (text.origin.y + ink.origin.y + ink.size.height * 0.5
                    - pill.0.origin.y
                    - pill.0.size.height * 0.5)
                    .abs()
                    < 0.01
            );
        }
    });
}
#[test]
fn label_tracks_caption() {
    probe(false, false);
}
#[test]
fn label_tracks_explicit() {
    probe(true, false);
}
#[test]
fn overlay_tracks_caption() {
    probe(false, true);
}
#[test]
fn overlay_tracks_explicit() {
    probe(true, true);
}
#[test]
fn resized_overlay_clears_previous_overhang() {
    on_main(|| {
        let font = Signal::new(11.0);
        let count = Signal::new(99u32);
        let mut h = openapp_widgets_testkit::mount(
            Size {
                width: 340.0,
                height: 220.0,
            },
            || {
                container()
                    .background(Paint::Solid(Color::rgb(255, 255, 255)))
                    .padding(Insets::uniform(70.0))
                    .body(
                        openapp_widgets_testkit::test_box(120.0, 60.0)
                            .badge(Badge::count(count.clone()).font_size(font.clone())),
                    )
            },
        );
        let initial = h.framebuffer_rgba();
        font.set(36.0);
        h.tick_until_idle();
        assert!(
            initial != h.framebuffer_rgba(),
            "font update must change pixels"
        );
        font.set(11.0);
        h.tick_until_idle();
        assert!(!h.last_frame_was_full_clear());
        let partial = h.framebuffer_rgba();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped();
        h.faults().force_full_clear_next();
        h.tick();
        assert!(
            partial == h.framebuffer_rgba(),
            "old overhang must clear on shrink"
        );
        count.set(0);
        h.tick_until_idle();
        let partial = h.framebuffer_rgba();
        h.app_mut()
            .runtime_mut(WindowId::MAIN)
            .unwrap()
            .mark_root_paint_dirty_window_scoped();
        h.faults().force_full_clear_next();
        h.tick();
        assert!(
            partial == h.framebuffer_rgba(),
            "hidden badge must clear its overhang"
        );
    });
}

#[test]
fn count_override_fallback_scaling_and_dot_independence() {
    on_main(|| {
        let font = Signal::new(20.0);
        let count = Signal::new(7u32);
        let prefs = openapp_style::AccessibilityPreferences::signal();
        let old = prefs.peek();
        let mut next = old;
        next.text_scale = 1.5;
        openapp_style::AccessibilityPreferences::set_system_for_test(next);
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            column()
                .child(
                    Badge::count(count.clone())
                        .max_count(9)
                        .font_size(font.clone()),
                )
                .child(Badge::dot().font_size(font.clone()))
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        let mut theme = Theme::light();
        theme.type_scale.caption = 17.0;
        rt.subscribe_theme(Signal::new(theme));
        let mut ids = Vec::new();
        rt.arena().get(root).unwrap().children(&mut ids);
        for (n, input, label, expected_font) in [
            (7, 20.0, "7", 30.0),
            (123, f32::NAN, "9+", 25.5),
            (0, 40.0, "", 60.0),
        ] {
            count.set(n);
            font.set(input);
            SignalRuntime::flush();
            let mut p = MockPainter::default();
            rt.tick(
                &[],
                Size {
                    width: 300.0,
                    height: 200.0,
                },
                &mut p,
            );
            let dot = rt.bounds_for_test_support().get(ids[1]).unwrap();
            assert_eq!(
                dot.size,
                Size {
                    width: 8.0,
                    height: 8.0
                }
            );
            if n == 0 {
                assert!(p.paragraph_records.is_empty());
                assert_eq!(
                    rt.bounds_for_test_support().get(ids[0]).unwrap().size,
                    Size::default()
                );
            } else {
                let expected = openapp_text::LaidOutParagraph::from_simple_string(
                    label,
                    expected_font,
                    Color::rgb(0, 0, 0),
                    openapp_geo::LayoutDirection::Ltr,
                )
                .intrinsic_size();
                assert_eq!(p.paragraph_records[0].intrinsic_size, expected);
            }
        }
        openapp_style::AccessibilityPreferences::set_system_for_test(old);
    });
}

#[test]
fn badge_keeps_nonshrinking_intrinsic_default() {
    on_main(|| {
        let mut rt = Runtime::new(WindowId::MAIN);
        let w = rt.scope_run(|| {
            column().child(
                openapp_widgets::row()
                    .width(40.0)
                    .child(Badge::label("99999").font_size(20.0)),
            )
        });
        let (root, _) = rt.insert_dyn_scoped(Box::new(w));
        rt.set_root(root);
        let mut p = MockPainter::default();
        rt.tick(
            &[],
            Size {
                width: 300.0,
                height: 200.0,
            },
            &mut p,
        );
        let pill = p
            .calls
            .iter()
            .find_map(|c| {
                if let PaintCall::FillRrect { rect, .. } = c {
                    Some(*rect)
                } else {
                    None
                }
            })
            .unwrap();
        let expected = openapp_text::LaidOutParagraph::from_simple_string(
            "99999",
            20.0,
            Color::rgb(0, 0, 0),
            openapp_geo::LayoutDirection::Ltr,
        )
        .intrinsic_size()
        .width
            + stock_badge_padding_x() * 2.0;
        assert!(
            (pill.size.width - expected).abs() < 0.01,
            "natural badge width must not shrink with its row: {} vs {expected}",
            pill.size.width
        );
    });
}

/// The badge pill's stock horizontal padding at the stock spacing ramp (card
/// `padding-defaults`: the spacing pack, `sm`).
fn stock_badge_padding_x() -> f32 {
    openapp_style::defaults::badge_padding_x(&openapp_style::SpacingScale::baseline())
}
