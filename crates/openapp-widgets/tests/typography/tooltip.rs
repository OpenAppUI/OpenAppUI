use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint, Paragraph};
use openapp_platform::{App, Modifiers, WindowConfig, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_widget::{InkSurfaceStyle, OverlayOrigin, Runtime, Sizable, WidgetApp};
use openapp_widgets::{button, TooltipOverlay};
use openapp_widgets_testkit::on_main;
use std::time::Duration;

#[test]
fn mounted_tooltip_tracks_small_role_and_measures_the_same_text() {
    on_main(|| {
        let marker = Color::rgb(37, 103, 151);
        let mut app = {
            let detached_app = WidgetApp::new(|| {
                WidgetApp::root(
                    button("Hover")
                        .width(180.0)
                        .tooltip("Typography follows theme"),
                )
            });
            let receiving_window = detached_app.primary_window();
            detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || {
                let mut overlay = TooltipOverlay::new()
                    .bubble_style(InkSurfaceStyle::new().background(Paint::Solid(marker)));
                overlay.set_delay(Duration::ZERO);
                overlay
            })
        };
        let rt = app.runtime_mut(WindowId::MAIN).unwrap();
        let mut theme = Theme::light();
        let theme_signal = Signal::new(theme.clone());
        rt.subscribe_theme(theme_signal.clone());
        SignalRuntime::flush();
        rt.layout(Size {
            width: 800.0,
            height: 400.0,
        });
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(10.0, 10.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let mut first_insets: Option<(f32, f32)> = None;
        // Small is an independent role: changing Body alone does not enlarge it.
        // All mutations happen after mounting; no reconstruction/manual layout.
        for (index, (body, small)) in [(14.0, 13.0), (28.0, 13.0), (28.0, 24.0), (14.0, 9.0)]
            .into_iter()
            .enumerate()
        {
            theme.type_scale.body = body;
            theme.type_scale.small = small;
            theme_signal.set(theme.clone());
            SignalRuntime::flush();
            rt.drain_pending_signal_dirty();
            if index > 0 {
                assert!(
                    rt.has_pending_theme_repaint(),
                    "theme write must invalidate mounted paint"
                );
            }
            let mut painter = MockPainter::default();
            rt.tick(
                &[],
                Size {
                    width: 800.0,
                    height: 400.0,
                },
                &mut painter,
            );
            let text = painter
                .paragraph_records
                .last()
                .expect("visible tooltip paragraph");
            let reference = openapp_text::LaidOutParagraph::from_simple_string(
                "Typography follows theme",
                small,
                Color::rgb(255, 255, 255),
                openapp_geo::LayoutDirection::Ltr,
            );
            assert_eq!(
                text.intrinsic_size,
                reference.intrinsic_size(),
                "tooltip must shape at the current Small role, independently of Body"
            );
            let bubble = painter
                .calls
                .iter()
                .find_map(|call| match call {
                    PaintCall::FillRrect {
                        rect,
                        paint: Paint::Solid(color),
                        ..
                    } if *color == marker => Some(*rect),
                    _ => None,
                })
                .expect("tooltip bubble is actually painted");
            let insets = (
                bubble.size.width - text.intrinsic_size.width,
                bubble.size.height - text.intrinsic_size.height,
            );
            if let Some(expected) = first_insets {
                // `(w + pad) - w` is `pad` only up to f32 rounding of `w`.
                let (dx, dy): (f32, f32) = (insets.0 - expected.0, insets.1 - expected.1);
                assert!(
                    dx.abs() < 1e-3 && dy.abs() < 1e-3,
                    "bubble must remeasure with its text: insets {insets:?} vs {expected:?}"
                );
            } else {
                first_insets = Some(insets);
            }
            assert!(bubble.origin.x >= 0.0 && bubble.origin.y >= 0.0);
            assert!(bubble.origin.x + bubble.size.width <= 800.0);
            assert!(bubble.origin.y + bubble.size.height <= 400.0);
        }
    });
}

// The primary and secondary fixtures both install through the same public
// receiving-window door, inside the real app-owned runtime scopes.
fn mounted_override_main(size: Signal<f32>) -> (WidgetApp, Signal<Theme>) {
    let mut app = {
        let detached_app = WidgetApp::new(|| {
            WidgetApp::root(
                button("Hover")
                    .width(180.0)
                    .tooltip("Independent typography"),
            )
        });
        let receiving_window = detached_app.primary_window();
        detached_app.with_detached(receiving_window, OverlayOrigin::Window, move || {
            let mut overlay =
                TooltipOverlay::new().bubble_style(InkSurfaceStyle::new().font_size(size));
            overlay.set_delay(Duration::ZERO);
            overlay
        })
    };
    let rt = app.runtime_mut(WindowId::MAIN).unwrap();
    let theme = Signal::new(Theme::light());
    rt.subscribe_theme(theme.clone());
    SignalRuntime::flush();
    rt.layout(Size {
        width: 800.0,
        height: 400.0,
    });
    rt.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(10.0, 10.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    (app, theme)
}

fn mounted_override(app: &mut WidgetApp, size: Signal<f32>, window: WindowId) -> Signal<Theme> {
    app.set_body(window, || {
        WidgetApp::root(
            button("Hover")
                .width(180.0)
                .tooltip("Independent typography"),
        )
    });
    app.window_created(
        window,
        &WindowConfig::default(),
        &openapp_platform::window::empty_window_handle_for_test_support(window),
    );
    app.draw(
        window,
        &mut MockPainter::default(),
        Size {
            width: 800.0,
            height: 400.0,
        },
    );
    app.install_detached(window, OverlayOrigin::Window, move || {
        let mut overlay =
            TooltipOverlay::new().bubble_style(InkSurfaceStyle::new().font_size(size));
        overlay.set_delay(Duration::ZERO);
        overlay
    });
    let rt = app.runtime_mut(window).unwrap();
    let theme = rt.scope_run(|| Signal::new(Theme::light()));
    rt.subscribe_theme(theme.clone());
    SignalRuntime::flush();
    rt.layout(Size {
        width: 800.0,
        height: 400.0,
    });
    rt.dispatch_event(
        &openapp_platform::input_recipe::MouseMove {
            pos: Point::new(10.0, 10.0),
            modifiers: Modifiers::NONE,
        }
        .build(),
    );
    theme
}

fn assert_size(rt: &mut Runtime, size: f32) {
    let mut painter = MockPainter::default();
    rt.tick(
        &[],
        Size {
            width: 800.0,
            height: 400.0,
        },
        &mut painter,
    );
    let actual = painter
        .paragraph_records
        .last()
        .expect("mounted tooltip text");
    let expected = openapp_text::LaidOutParagraph::from_simple_string(
        "Independent typography",
        size,
        Color::rgb(255, 255, 255),
        openapp_geo::LayoutDirection::Ltr,
    );
    assert_eq!(actual.intrinsic_size, expected.intrinsic_size());
}

#[test]
fn tooltip_size_is_independently_reactive_and_wins_over_theme() {
    on_main(|| {
        let size = Signal::new(17.0);
        let (mut app, theme) = mounted_override_main(size.clone());
        let rt = app.runtime_mut(WindowId::MAIN).unwrap();
        assert_size(rt, 17.0);
        rt.drain_pending_signal_dirty();
        assert_size(rt, 17.0);
        assert!(!rt.arena().has_dirty_widgets());
        size.set(23.0);
        SignalRuntime::flush();
        rt.drain_pending_signal_dirty();
        assert!(
            rt.arena().has_dirty_widgets(),
            "size write alone must request repaint"
        );
        assert_size(rt, 23.0);
        let mut next = Theme::light();
        next.type_scale.small = 31.0;
        next.type_scale.body = 28.0;
        theme.set(next);
        SignalRuntime::flush();
        assert_size(rt, 23.0);
    });
}

#[test]
fn tooltip_invalid_size_inherits_and_accessibility_scales_once() {
    on_main(|| {
        use openapp_style::AccessibilityPreferences;
        let prefs = AccessibilityPreferences::signal();
        struct Reset(AccessibilityPreferences);
        impl Drop for Reset {
            fn drop(&mut self) {
                openapp_style::AccessibilityPreferences::set_system_for_test(self.0);
            }
        }
        let _reset = Reset(prefs.peek());
        let size = Signal::new(20.0);
        let (mut app, theme) = mounted_override_main(size.clone());
        let rt = app.runtime_mut(WindowId::MAIN).unwrap();
        assert_size(rt, 20.0);
        for scale in [1.5, 2.0, f32::NAN, f32::INFINITY, 0.0] {
            let mut next = AccessibilityPreferences::default();
            next.text_scale = scale;
            AccessibilityPreferences::set_system_for_test(next);
            SignalRuntime::flush();
            rt.drain_pending_signal_dirty();
            assert_size(
                rt,
                if scale.is_finite() && scale > 0.0 {
                    20.0 * scale
                } else {
                    20.0
                },
            );
        }
        let mut next = AccessibilityPreferences::default();
        next.text_scale = 2.0;
        AccessibilityPreferences::set_system_for_test(next);
        let mut ramp = Theme::light();
        ramp.type_scale.small = 16.0;
        theme.set(ramp);
        for bad in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.0,
            -4.0,
            f32::MAX,
        ] {
            size.set(bad);
            SignalRuntime::flush();
            assert_size(rt, 32.0);
        }
        size.set(11.0);
        SignalRuntime::flush();
        assert_size(rt, 22.0);
    });
}

#[test]
fn tooltip_override_is_local_to_its_window() {
    on_main(|| {
        let a = Signal::new(17.0);
        let b = Signal::new(12.0);
        let mut app = WidgetApp::new(|| WidgetApp::root(button("primary")));
        let first = WindowId::from_raw(std::num::NonZeroU64::new(41).unwrap());
        let second = WindowId::from_raw(std::num::NonZeroU64::new(42).unwrap());
        let _ = mounted_override(&mut app, a.clone(), first);
        let _ = mounted_override(&mut app, b, second);
        assert_ne!(
            first, second,
            "font overrides belong to distinct app-owned windows"
        );
        assert_ne!(
            app.runtime(first).unwrap().root(),
            app.runtime(second).unwrap().root(),
            "live arenas mint process-unique ids, so the two windows never share a WidgetId"
        );
        assert_size(app.runtime_mut(first).unwrap(), 17.0);
        assert_size(app.runtime_mut(second).unwrap(), 12.0);
        a.set(22.0);
        SignalRuntime::flush();
        assert_size(app.runtime_mut(first).unwrap(), 22.0);
        assert_size(app.runtime_mut(second).unwrap(), 12.0);
    });
}

#[test]
fn oversized_tooltip_keeps_natural_fractional_size_and_clamps_only_its_origin() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        const TEXT: &str = "Typography follows theme";
        let view = Size {
            width: 80.0,
            height: 40.0,
        };
        let marker = Color::rgb(37, 103, 151);
        let theme = Theme::light();
        for direction in [
            openapp_geo::LayoutDirection::Ltr,
            openapp_geo::LayoutDirection::Rtl,
        ] {
            for font_size in [13.0, 96.0] {
                let mut app = WidgetApp::new(move || {
                    WidgetApp::root(
                        openapp_widgets::container()
                            .width(view.width)
                            .height(view.height)
                            .body(button("Hover").width(40.0).height(20.0).tooltip(TEXT)),
                    )
                })
                .theme(Signal::new(theme.clone()));
                let window = app.primary_window();
                app.install_detached(window, OverlayOrigin::Window, move || {
                    let mut tooltip = TooltipOverlay::new().bubble_style(
                        InkSurfaceStyle::new()
                            .background(Paint::Solid(marker))
                            .font_size(font_size),
                    );
                    tooltip.set_delay(Duration::ZERO);
                    tooltip
                });
                app.set_layout_direction(window, direction);
                let rt = app.runtime_mut(window).unwrap();
                rt.layout(view);
                let owner = rt
                    .ax_hits()
                    .into_iter()
                    .find(|hit| {
                        hit.node.role == openapp_a11y::AxRole::Button
                            && hit.announced_label.as_deref() == Some("Hover")
                    })
                    .expect("actual Tooltip owner is mounted");
                let bounds = owner.bounds.expect("the actual owner has committed bounds");
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: Point::new(
                            bounds.origin.x + bounds.size.width * 0.5,
                            bounds.origin.y + bounds.size.height * 0.5,
                        ),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let mut painter = MockPainter::default();
                rt.tick(&[], view, &mut painter);
                let actual_text = painter
                    .paragraph_records
                    .last()
                    .expect("the Tooltip really paints text");
                let reference = openapp_text::LaidOutParagraph::from_simple_string(
                    TEXT,
                    font_size,
                    Color::rgb(255, 255, 255),
                    openapp_geo::LayoutDirection::Ltr,
                );
                let text_size = reference.intrinsic_size();
                assert_eq!(actual_text.intrinsic_size, text_size);
                let padding = openapp_style::defaults::tooltip_padding(&theme.spacing);
                let natural = Size {
                    width: text_size.width + (padding.left + padding.right),
                    height: text_size.height + (padding.top + padding.bottom),
                };
                assert!(
                    natural.width > view.width,
                    "the fixture must exceed the viewport horizontally"
                );
                if font_size == 13.0 {
                    assert_ne!(
                        natural.width.fract(),
                        0.0,
                        "the fixture must distinguish natural width from ceil"
                    );
                } else {
                    assert!(
                        natural.height > view.height,
                        "the large-font fixture must exceed both viewport axes"
                    );
                }
                let bubble = painter
                    .calls
                    .iter()
                    .find_map(|call| match call {
                        PaintCall::FillRrect {
                            rect,
                            paint: Paint::Solid(color),
                            ..
                        } if *color == marker => Some(*rect),
                        _ => None,
                    })
                    .expect("the actual Tooltip bubble is painted");
                assert_eq!(bubble.size, natural,
                    "oversized single-line content keeps its natural box; no implicit max-width/height or ceil padding");
                assert_eq!(bubble.origin.x, 0.0, "an oversized bubble's horizontal origin clamps to the viewport in either direction");
                if natural.height > view.height {
                    assert_eq!(
                        bubble.origin.y, 0.0,
                        "an oversized vertical origin clamps without shrinking the content"
                    );
                } else {
                    assert!(
                        bubble.origin.y >= 0.0
                            && bubble.origin.y + bubble.size.height <= view.height
                    );
                }
            }
        }
    });
}

#[test]
fn bubble_ink_surface_color_and_size_are_independently_reactive() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        const TEXT: &str = "Bubble part typography";
        let font = Signal::new(17.0);
        let ink = Signal::new(openapp_style::ThemeColor::from(Color::rgb(139, 37, 71)));
        let marker = Color::rgb(31, 83, 149);
        let theme = Theme::light();
        let mut app =
            WidgetApp::new(|| WidgetApp::root(button("Hover part").width(180.0).tooltip(TEXT)))
                .theme(Signal::new(theme.clone()));
        let window = app.primary_window();
        let (part_font, part_ink) = (font.clone(), ink.clone());
        app.install_detached(window, OverlayOrigin::Window, move || {
            let mut tooltip = TooltipOverlay::new().bubble_style(
                InkSurfaceStyle::new()
                    .font_size(part_font)
                    .color(part_ink)
                    .background(Paint::Solid(marker)),
            );
            tooltip.set_delay(Duration::ZERO);
            tooltip
        });
        let rt = app.runtime_mut(window).unwrap();
        let view = Size {
            width: 800.0,
            height: 400.0,
        };
        rt.layout(view);
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(10.0, 10.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let mut prior_text_size = None;
        for (index, (size, color)) in [
            (17.0, Color::rgb(139, 37, 71)),
            (17.0, Color::rgb(37, 113, 61)), // colour alone
            (23.0, Color::rgb(37, 113, 61)), // size alone
        ]
        .into_iter()
        .enumerate()
        {
            if index > 0 {
                if index == 1 {
                    ink.set(color.into());
                } else {
                    font.set(size);
                }
                SignalRuntime::flush();
                rt.drain_pending_signal_dirty();
                assert!(
                    rt.arena().has_dirty_widgets(),
                    "each part input must invalidate its real mounted reader"
                );
            }
            let mut painter = MockPainter::default();
            rt.tick(&[], view, &mut painter);
            let actual = painter
                .paragraph_records
                .last()
                .expect("actual bubble text paint");
            let reference = openapp_text::LaidOutParagraph::from_simple_string(
                TEXT,
                size,
                color,
                openapp_geo::LayoutDirection::Ltr,
            );
            let key = reference
                .cache_key()
                .expect("the reference has a text-and-ink fingerprint");
            assert_eq!(
                actual.cache_key,
                Some(key),
                "the actual paragraph must consume both current part inputs"
            );
            assert_eq!(actual.intrinsic_size, reference.intrinsic_size());
            if index == 1 {
                assert_eq!(
                    Some(actual.intrinsic_size),
                    prior_text_size,
                    "colour cannot change measurement"
                );
            }
            if index == 2 {
                assert_ne!(
                    Some(actual.intrinsic_size),
                    prior_text_size,
                    "the size write must reshape text"
                );
            }
            prior_text_size = Some(actual.intrinsic_size);
            let bubble = painter
                .calls
                .iter()
                .find_map(|call| match call {
                    PaintCall::FillRrect {
                        rect,
                        paint: Paint::Solid(color),
                        ..
                    } if *color == marker => Some(*rect),
                    _ => None,
                })
                .expect("the same InkSurfaceStyle paints the real bubble surface");
            let padding = openapp_style::defaults::tooltip_padding(&theme.spacing);
            assert_eq!(
                bubble.size,
                Size {
                    width: actual.intrinsic_size.width + (padding.left + padding.right),
                    height: actual.intrinsic_size.height + (padding.top + padding.bottom),
                },
                "surface and text share the one committed natural box"
            );
        }
    });
}
