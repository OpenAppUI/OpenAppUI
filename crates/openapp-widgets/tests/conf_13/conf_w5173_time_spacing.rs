//! w5-173: token insets and gaps reserve the same space in measure and segment layout.
use openapp_geo::space::{Committed, Rect};
use openapp_geo::{BoxConstraints, LayoutDirection, Size};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widgets::{time_picker, Locale, Time, TimePicker};

fn picker(seconds: bool, framed: bool, locale: &str) -> TimePicker {
    let w = time_picker(Signal::new(Time::from_hms(13, 5, 0)))
        .seconds(seconds)
        .locale(locale.parse::<Locale>().unwrap());
    if framed {
        w
    } else {
        w.frameless()
    }
}
fn size(w: impl FnOnce() -> TimePicker, theme: &Theme) -> Size {
    let style = openapp_style::ComputedStyle::from_theme(theme);
    openapp_widgets_testkit::Solve::new(BoxConstraints {
        min: Size::default(),
        max: Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
    })
    .theme(&style)
    .size(w)
}
/// The picker's answer through its one size door — the width the
/// DateTimePicker band composes (the solve reports a door-measured leaf at a
/// whole-pixel width, so [`size`] can sit up to a pixel above it).
fn door(w: TimePicker, theme: &Theme) -> Size {
    use openapp_widget::Widget;
    let style = openapp_style::ComputedStyle::from_theme(theme);
    w.intrinsic_size(&openapp_widget::MeasureCtx::new(
        &style,
        openapp_geo::LayoutDirection::Ltr,
        1.0,
    ))
    .unwrap()
    .size()
}
fn larger_spacing() -> Theme {
    let mut theme = Theme::light();
    theme.spacing.xs *= 1.5;
    theme.spacing.sm *= 1.5;
    theme.spacing.md *= 1.5;
    theme.spacing.lg *= 1.5;
    theme.spacing.xl *= 1.5;
    theme
}
#[test]
fn width_grows_by_each_segment_inset_and_each_gap() {
    crate::common::on_main(|| {
        let a = Theme::light();
        let b = larger_spacing();
        for locale in ["en-US-u-hc-h23", "en-US", "ar-EG", "ja-JP"] {
            for seconds in [false, true] {
                for framed in [false, true] {
                    let w = || picker(seconds, framed, locale);
                    let n = openapp_i18n::format::date::time_parts(
                        13,
                        5,
                        seconds.then_some(0),
                        &locale.parse().unwrap(),
                    )
                    .len() as f32;
                    let before = size(w, &a);
                    let after = size(w, &b);
                    let expected = 2.0 * n * (b.spacing.xs - a.spacing.xs)
                        + (n - 1.0) * (b.spacing.sm - a.spacing.sm);
                    assert!((after.width - before.width - expected).abs() < 0.001,
                    "w5-173: {locale} seconds={seconds} framed={framed}: width delta {}, token-derived delta {expected}", after.width - before.width);
                    assert_eq!(
                        before.height, after.height,
                        "spacing does not change the closed-field height"
                    );
                }
            }
        }
    });
}
#[test]
fn seconds_reserve_an_additional_digit_segment() {
    crate::common::on_main(|| {
        for locale in ["en-US-u-hc-h23", "en-US", "ar-EG", "ja-JP"] {
            let theme = Theme::light();
            let short = size(|| picker(false, true, locale), &theme);
            let long = size(|| picker(true, true, locale), &theme);
            assert!(
                long.width > short.width,
                "w5-173: {locale}: adding seconds reserves its segment, {short:?} -> {long:?}"
            );
            assert_eq!(short.height, long.height);
        }
    });
}
#[test]
fn prepared_digit_segments_leave_the_token_gap() {
    crate::common::on_main(|| {
        for theme in [Theme::light(), larger_spacing()] {
            let w_build = || picker(true, true, "en-US-u-hc-h23");
            let w = w_build();
            let natural = size(w_build, &theme);
            let bounds = Rect::<Committed>::new(17.0, 31.0, natural.width, natural.height);
            let style = openapp_style::ComputedStyle::from_theme(&theme);
            let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
            geometry.publish_with_theme(
                &w,
                bounds,
                style,
                std::rc::Rc::new(theme.clone()),
                LayoutDirection::Ltr,
                0,
            );
            openapp_signals::SignalRuntime::settle_derived();
            let hour = w.hour_segment_rect_for_test();
            let minute = w.minute_segment_rect_for_test();
            let actual = minute.origin.x - (hour.origin.x + hour.size.width);
            assert!(
                (actual - theme.spacing.sm).abs() < 0.001,
                "w5-173: prepared gap {actual}, token gap {}",
                theme.spacing.sm
            );
        }
    });
}

// Artifact/control: capture the same mounted scene before and twice after the fix.
#[test]
fn mounted_time_and_datetime_frames_for_geometry_review() {
    crate::common::on_main(|| {
        use openapp_widget::{Accessible, Styled, WidgetApp};
        for (name, theme, rtl) in [
            ("light", Theme::light(), false),
            ("grown", larger_spacing(), false),
            ("dark", Theme::dark(), false),
            ("rtl", Theme::light(), true),
        ] {
            let app = WidgetApp::new(|| {
                WidgetApp::root(
                    openapp_widgets::column()
                        .align(openapp_layout::AlignItems::Start)
                        .padding(8.0)
                        .gap(8.0)
                        .child(
                            time_picker(Signal::new(Time::from_hms(10, 30, 50)))
                                .locale("en-US-u-hc-h23".parse().unwrap())
                                .accessibility_label("hours minutes"),
                        )
                        .child(
                            time_picker(Signal::new(Time::from_hms(10, 30, 50)))
                                .locale("en-US-u-hc-h23".parse().unwrap())
                                .seconds(true)
                                .accessibility_label("seconds"),
                        )
                        .child(openapp_widgets::date_time_picker(Signal::new(
                            openapp_widgets::DateTime::new(
                                openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
                                Time::from_hms(10, 30, 0),
                            ),
                        ))),
                )
            })
            .theme(Signal::new(theme));
            let mut h = {
                let __w606_mount_app = app;
                let __w606_mount_size = Size {
                    width: 460.0,
                    height: 160.0,
                };
                openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                    .unpainted()
                    .install(__w606_mount_app)
            };
            if rtl {
                let window = h.window_id();
                h.app_mut()
                    .set_layout_direction(window, LayoutDirection::Rtl);
            }
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            for label in ["hours minutes", "seconds"] {
                assert!(
                    h.find(openapp_platform::query::Query::label(label))
                        .unique_ax()
                        .unwrap()
                        .bounds
                        .unwrap()
                        .size
                        .width
                        > 0.0
                );
            }
            openapp_widgets_testkit::dump(&mut h, &format!("w5173-frames/{name}"))
                .expect("scenario dump");
        }
    });
}

#[test]
fn datetime_band_and_prepared_time_half_use_the_childs_locale_and_metric() {
    crate::common::on_main(|| {
        use openapp_widget::Widget;
        for tag in ["en-US-u-hc-h23", "en-US", "ar-EG", "ja-JP"] {
            let locale: Locale = tag.parse().unwrap();
            let mut widths = Vec::new();
            for theme in [Theme::light(), larger_spacing()] {
                let dtp = openapp_widget::build_arena::paint_build(|| {
                    openapp_widgets::date_time_picker(Signal::new(openapp_widgets::DateTime::new(
                        openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
                        Time::from_hms(13, 5, 0),
                    )))
                    .locale(locale.clone())
                });
                let style = openapp_style::ComputedStyle::from_theme(&theme);
                // Heat 3 / U5-1 c — the door's width, which the band composes.
                let time = door(picker(false, true, tag), &theme).width;
                let gap = openapp_style::defaults::date_time_picker_gap(&theme.spacing);
                let measure = dtp
                    .measure_context(&openapp_widget::MeasureCtx::new(
                        &style,
                        openapp_geo::LayoutDirection::Ltr,
                        1.0,
                    ))
                    .unwrap();
                let preferred = measure(openapp_widget::MeasureInput::new(None, None)).size;
                assert!(
                    (preferred.width - (220.0 + gap + time)).abs() < 0.001,
                    "{tag}: preferred band uses its own locale's time width"
                );
                assert!(
                    (measure(openapp_widget::MeasureInput::new(Some(0.0), None))
                        .size
                        .width
                        - (120.0 + gap + time))
                        .abs()
                        < 0.001,
                    "{tag}: minimum band uses the same recipe"
                );
                let mut geometry = openapp_widgets_testkit::FixtureGeometry::default();
                geometry.publish_with_theme(
                    &dtp,
                    Rect::<Committed>::new(17.0, 31.0, preferred.width, preferred.height),
                    style,
                    std::rc::Rc::new(theme),
                    LayoutDirection::Ltr,
                    0,
                );
                openapp_signals::SignalRuntime::settle_derived();
                assert!(
                    (dtp.time_half_rect_for_test().size.width - time).abs() < 0.001,
                    "{tag}: committed half and child intrinsic width agree"
                );
                widths.push(preferred.width);
            }
            let n = openapp_i18n::format::date::time_parts(13, 5, None, &locale).len() as f32;
            let a = Theme::light();
            let b = larger_spacing();
            let expected = 2.0 * n * (b.spacing.xs - a.spacing.xs)
                + (n - 1.0) * (b.spacing.sm - a.spacing.sm)
                + openapp_style::defaults::date_time_picker_gap(&b.spacing)
                - openapp_style::defaults::date_time_picker_gap(&a.spacing);
            assert!(
                (widths[1] - widths[0] - expected).abs() < 0.001,
                "{tag}: composite grows by exactly its child insets/gaps plus half gap"
            );
        }
    });
}
