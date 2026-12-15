//! **The TimePicker writes the locale's time** (card `w5-116`, pair 2: time).
//!
//! A TimePicker's painted segments are the fields of the formatted time in the
//! format locale's order with the locale's text (`time_parts`): a 12-hour locale
//! shows 1–12 and a day-period segment ("PM", "م"), a 24-hour locale 0–23. Its
//! spoken value is `format_time`. The edge hours read 12 AM / 12 PM; a
//! `-u-hc-h23` extension forces 24 hours; a wheel over the day-period segment
//! moves the time by 12 hours. A DateTimePicker's group value is
//! `format_date_time`.
//!
//! RED before the card: `{:02}` segments on a 24-hour value for every locale,
//! an `HH:MM` readout, and an ISO `YYYY-MM-DD HH:MM` group value.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::space::Point;
use openapp_geo::{Locale, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

use openapp_platform::Modifiers;
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{EventCtx, EventResult, InterceptionStack, Widget};
use openapp_widgets::{date_time_picker, time_picker, CalendarDate, DateTime, Time, TimePicker};

use crate::common;
use common::{on_main, paint_into_mock};

use door::date::{format_date_time, format_time, time_parts, DateStyle};

const SWEEP: &[&str] = &[
    "en-US", "ja", "ar", "de", "fr", "es", "it", "de-CH", "ar-EG", "en-CH",
];

fn bounds() -> Rect {
    Rect {
        origin: Point::ZERO,
        size: Size {
            width: 180.0,
            height: 28.0,
        },
    }
}

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// Bind the picker's geometry ONCE (a re-bind panics); keep the returned
/// source alive for the picker's life.
fn mount(tp: &mut TimePicker) -> Signal<Option<Rect>> {
    crate::common::prepare_widget_geometry(tp, bounds())
}

/// The texts a mounted picker paints, with their rects, in paint order (the
/// geometry refreshed first, so a changed value or locale re-lays the segments).
fn painted(tp: &TimePicker) -> Vec<(String, Rect)> {
    crate::common::refresh_widget_geometry(tp, bounds());
    paint_into_mock(tp, bounds())
        .paragraph_records()
        .iter()
        .filter_map(|r| {
            r.cache_key.as_ref().map(|k| {
                (
                    k.paragraph_inputs_for_test().0.to_owned(),
                    Rect {
                        origin: r.origin,
                        size: r.intrinsic_size,
                    },
                )
            })
        })
        .collect()
}

fn texts(p: &[(String, Rect)]) -> Vec<String> {
    p.iter().map(|(t, _)| t.clone()).collect()
}

fn value(tp: &TimePicker) -> String {
    tp.accessibility().and_then(|n| n.value).unwrap_or_default()
}

fn dispatch(scope: &SignalScope, tp: &TimePicker, event: UiEvent) -> EventResult {
    let mut interception = InterceptionStack::new();
    let mut effects = openapp_widget::DispatchEffects::default();
    scope.run(|| {
        let mut ctx = EventCtx::new(scope, &mut interception, &mut effects);
        tp.handle(&mut ctx, &event)
    })
}

fn wheel_over(scope: &SignalScope, tp: &TimePicker, r: Rect, dy: f32) -> EventResult {
    let pos = Point::new(
        r.origin.x + r.size.width * 0.5,
        r.origin.y + r.size.height * 0.5,
    );
    dispatch(
        scope,
        tp,
        UiEvent::Scroll {
            phase: openapp_platform::ScrollPhase::Moved,
            pos,
            delta_x: 0.0,
            delta_y: dy,
            modifiers: Modifiers::default(),
        },
    )
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a TimePicker paints the fields of the formatted time in the format locale's order with the locale's text and speaks format_time, over the bundled languages plus de-CH, ar-EG, en-CH, with and without seconds
#[test]
fn the_time_picker_paints_and_speaks_the_locales_time() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in SWEEP {
            let loc = locale(tag);
            for seconds in [None, Some(9u8)] {
                let scope = SignalScope::new();
                scope.run(|| {
                    let _service = openapp_i18n::install_locale_service(loc.clone());
                    let mut tp =
                        time_picker(Signal::new(Time::from_hms(14, 5, seconds.unwrap_or(0))))
                            .seconds(seconds.is_some());
                    let _geometry = mount(&mut tp);
                    let want: Vec<String> = time_parts(14, 5, seconds, &loc)
                        .into_iter()
                        .map(|p| p.text)
                        .collect();
                    let got = texts(&painted(&tp));
                    if got != want {
                        failures.push(format!(
                            "{tag} seconds={seconds:?}: paints {got:?}, want {want:?}"
                        ));
                    }
                    let spoken = value(&tp);
                    let want = format_time(14, 5, seconds, &loc);
                    if spoken != want {
                        failures.push(format!(
                            "{tag} seconds={seconds:?}: speaks {spoken:?}, want {want:?}"
                        ));
                    }
                });
                {
                    let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                    openapp_test_worker::reset_registry::declare(
                        registry,
                        openapp_i18n::__test_resets(),
                    )
                    .expect("register locale owner");
                    registry
                        .reset_selected(&["openapp_i18n::locale_service::signals"])
                        .expect("reset locale after teardown")
                };
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-116 time picker]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the edge hours of a 12-hour locale: a value set at 00:05 reads 12 … AM and at 12:05 reads 12 … PM, painted and spoken alike; -u-hc-h23 forces the 24-hour shape
#[test]
fn the_edge_hours_read_twelve() {
    on_main(|| {
        let mut failures = Vec::new();
        for (tag, hour, want_painted) in [
            ("en-US", 0u8, ["12", "05", "AM"].as_slice()),
            ("en-US", 12, ["12", "05", "PM"].as_slice()),
            ("en-US-u-hc-h23", 0, ["00", "05"].as_slice()),
            ("en-US-u-hc-h23", 14, ["14", "05"].as_slice()),
        ] {
            let loc = locale(tag);
            let scope = SignalScope::new();
            scope.run(|| {
                let _service = openapp_i18n::install_locale_service(loc.clone());
                let mut tp = time_picker(Signal::new(Time::from_hms(hour, 5, 0)));
                let _geometry = mount(&mut tp);
                let got = texts(&painted(&tp));
                if got != want_painted {
                    failures.push(format!(
                        "{tag} {hour:02}:05: paints {got:?}, want {want_painted:?}"
                    ));
                }
                let spoken = value(&tp);
                let want = format_time(hour, 5, None, &loc);
                if spoken != want {
                    failures.push(format!(
                        "{tag} {hour:02}:05: speaks {spoken:?}, want {want:?}"
                    ));
                }
            });
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
        }
        assert!(
            failures.is_empty(),
            "[w5-116 edge hours]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a wheel over the day-period segment moves the time by 12 hours (09:30 → 21:30 → 09:30); an hour wheel at 11:30 moves to 12:30, painted 12 … PM
#[test]
fn the_day_period_wheel_moves_twelve_hours() {
    on_main(|| {
        let mut failures = Vec::new();
        let scope = SignalScope::new();
        scope.run(|| {
            let _service = openapp_i18n::install_locale_service(locale("en-US"));
            let value_sig = Signal::new(Time::from_hms(9, 30, 0));
            let mut tp = time_picker(value_sig.clone());
            let _geometry = mount(&mut tp);
            let segs = painted(&tp);
            match segs.iter().find(|(t, _)| t == "AM") {
                Some((_, r)) => {
                    let _ = wheel_over(&scope, &tp, *r, 1.0);
                    if value_sig.peek().hour != 21 {
                        failures.push(format!("a wheel down over AM left the time at {:?}, want 21:30", value_sig.peek()));
                    }
                }
                None => failures.push(format!("no day-period segment is painted: {:?}", texts(&segs))),
            }
            let segs = painted(&tp);
            match segs.iter().find(|(t, _)| t == "PM") {
                Some((_, r)) => {
                    let _ = wheel_over(&scope, &tp, *r, -1.0);
                    if value_sig.peek().hour != 9 {
                        failures.push(format!("a wheel up over PM left the time at {:?}, want 09:30", value_sig.peek()));
                    }
                }
                None => failures.push(format!("after the wheel no PM segment is painted: {:?}", texts(&segs))),
            }
            value_sig.set(Time::from_hms(11, 30, 0));
            let segs = painted(&tp);
            match segs.iter().find(|(t, _)| t == "11") {
                Some((_, r)) => {
                    let _ = wheel_over(&scope, &tp, *r, 1.0);
                    let after = texts(&painted(&tp));
                    if value_sig.peek().hour != 12 || after != ["12", "30", "PM"] {
                        failures.push(format!("an hour wheel at 11:30 AM gave {:?}, painted {after:?}; want 12:30, [\"12\", \"30\", \"PM\"]", value_sig.peek()));
                    }
                }
                None => failures.push(format!("no hour segment \"11\" is painted: {:?}", texts(&segs))),
            }
        });
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_i18n::__test_resets())
                .expect("register locale owner");
            registry
                .reset_selected(&["openapp_i18n::locale_service::signals"])
                .expect("reset locale after teardown")
        };
        assert!(
            failures.is_empty(),
            "[w5-116 day-period wheel]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=a DateTimePicker's group value is format_date_time (the medium date with the time to the minute) over the bundled languages plus de-CH, ar-EG, en-CH
#[test]
fn the_date_time_picker_speaks_the_locales_date_and_time() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in SWEEP {
            let loc = locale(tag);
            let scope = SignalScope::new();
            scope.run(|| {
                let _service = openapp_i18n::install_locale_service(loc.clone());
                let sig = Signal::new(DateTime {
                    date: CalendarDate::from_ymd(2026, 4, 15),
                    time: Time::from_hms(9, 30, 0),
                });
                let dtp = openapp_widget::build_arena::paint_build(|| date_time_picker(sig));
                let spoken = dtp
                    .accessibility()
                    .and_then(|n| n.value)
                    .unwrap_or_default();
                let want = format_date_time(2026, 4, 15, 9, 30, &loc, DateStyle::Medium);
                if spoken != want {
                    failures.push(format!("{tag}: speaks {spoken:?}, want {want:?}"));
                }
            });
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
        }
        assert!(
            failures.is_empty(),
            "[w5-116 date-time picker]\n{}",
            failures.join("\n")
        );
    });
}

/// Mount a TimePicker bound to `value` in a headless app laid out `dir`.
fn mount_app(
    dir: openapp_geo::LayoutDirection,
    value: Signal<Time>,
) -> openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp> {
    let app = openapp_widget::WidgetApp::new(move || {
        openapp_widget::WidgetApp::root(time_picker(value.clone()))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: 180.0,
            height: 40.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut()
        .set_layout_direction(openapp_platform::WindowId::MAIN, dir);
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn picker_bounds(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
) -> openapp_geo::Rect {
    h.find(openapp_platform::query::Query::role(
        openapp_a11y::AxRole::SpinButton,
        None,
    ))
    .unique_ax()
    .and_then(|hit| hit.bounds)
    .expect("the TimePicker publishes a SpinButton with bounds")
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the segment order is visual: for ar-EG the day period sits at the RIGHT under LTR and at the LEFT under RTL (the digit run keeps its order, the runs swap sides) — a wheel at each edge moves the segment that is there
#[test]
fn the_segments_follow_the_reading_direction() {
    on_main(|| {
        let mut failures = Vec::new();
        for (dir, left_hour, right_time) in [
            // LTR [hour, minute, day period]: left = hour (+1), right = day period (+12).
            (openapp_geo::LayoutDirection::Ltr, 10u8, (21u8, 30u8)),
            // RTL [day period, hour, minute]: left = day period (+12), right = minute (+1).
            (openapp_geo::LayoutDirection::Rtl, 21, (9, 31)),
        ] {
            let _service = openapp_i18n::install_locale_service(locale("ar-EG"));
            let value = Signal::new(Time::from_hms(9, 30, 0));
            let mut h = mount_app(dir, value.clone());
            let b = picker_bounds(&h);
            let wheel =
                |h: &mut openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
                 x: f32| {
                    let _ = h.dispatch_event(&openapp_platform::UiEvent::Scroll {
                        phase: openapp_platform::ScrollPhase::Moved,
                        pos: Point::new(x, b.origin.y + b.size.height * 0.5),
                        delta_x: 0.0,
                        delta_y: 1.0,
                        modifiers: Modifiers::default(),
                    });
                    {
                        let __w606_frame_count: u64 = 1;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
            wheel(&mut h, b.origin.x + b.size.width * 0.12);
            if value.peek().hour != left_hour || value.peek().minute != 30 {
                failures.push(format!(
                    "{dir:?}: a wheel at the left edge gave {:?}, want {left_hour}:30",
                    value.peek()
                ));
            }
            value.set(Time::from_hms(9, 30, 0));
            {
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            wheel(&mut h, b.origin.x + b.size.width * 0.88);
            if (value.peek().hour, value.peek().minute) != right_time {
                failures.push(format!(
                    "{dir:?}: a wheel at the right edge gave {:?}, want {right_time:?}",
                    value.peek()
                ));
            }
            drop(h);
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_i18n::__test_resets(),
                )
                .expect("register locale owner");
                registry
                    .reset_selected(&["openapp_i18n::locale_service::signals"])
                    .expect("reset locale after teardown")
            };
        }
        assert!(
            failures.is_empty(),
            "[w5-116 segment order]\n{}",
            failures.join("\n")
        );
    });
}

/// Card `w7-05` — the per-kind formatters are private arms now; this test
/// reaches them through the ONE door (`openapp_i18n::format::value`), under
/// their old names so every assertion stays as it was.
#[allow(dead_code, unused_imports)]
mod door {
    pub mod number {
        pub use openapp_i18n::format::number::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, locale: &Locale, options: NumberOptions) -> String {
            value(&Value::number(v, options), locale)
        }
        pub fn format_integer(v: i128, locale: &Locale, grouping: bool) -> String {
            value(&Value::integer(v, grouping), locale)
        }
    }
    pub mod date {
        pub use openapp_i18n::format::date::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(dt: &DateTime, locale: &Locale, style: DateStyle) -> String {
            let (year, month, day) = (dt.date.year, dt.date.month, dt.date.day);
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_timestamp(
            unix: i64,
            tz: &str,
            locale: &Locale,
            style: DateStyle,
        ) -> Result<String, DateError> {
            zoned_date_time(unix, tz).map(|z| format(&z.date_time(), locale, style))
        }
        pub fn format_civil_date(
            year: i32,
            month: u8,
            day: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date(CalendarDate { year, month, day }, style),
                locale,
            )
        }
        pub fn format_year_month(year: i32, month: u8, locale: &Locale) -> String {
            value(
                &Value::year_month(CalendarDate {
                    year,
                    month,
                    day: 1,
                }),
                locale,
            )
        }
        pub fn format_time(hour: u8, minute: u8, second: Option<u8>, locale: &Locale) -> String {
            value(
                &Value::time(
                    Time::from_hms(hour, minute, second.unwrap_or(0)),
                    second.is_some(),
                ),
                locale,
            )
        }
        #[allow(clippy::too_many_arguments)]
        pub fn format_date_time(
            year: i32,
            month: u8,
            day: u8,
            hour: u8,
            minute: u8,
            locale: &Locale,
            style: DateStyle,
        ) -> String {
            value(
                &Value::date_time(
                    DateTime {
                        date: CalendarDate { year, month, day },
                        time: Time::from_hms(hour, minute, 0),
                    },
                    style,
                ),
                locale,
            )
        }
    }
    pub mod currency {
        pub use openapp_i18n::format::currency::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            code: CurrencyCode,
            locale: &Locale,
            options: CurrencyOptions,
        ) -> String {
            value(&Value::currency(v, code, options), locale)
        }
    }
    pub mod unit {
        pub use openapp_i18n::format::unit::*;
        use openapp_i18n::format::{try_value, value, Value};
        use openapp_i18n::Locale;
        pub fn format(v: f64, unit: &str, locale: &Locale, options: UnitOptions) -> String {
            value(&Value::unit(v, unit.to_owned(), options), locale)
        }
        pub fn try_format(
            v: f64,
            unit: &str,
            locale: &Locale,
            options: UnitOptions,
        ) -> Option<String> {
            try_value(&Value::unit(v, unit.to_owned(), options), locale)
        }
    }
    pub mod relative_time {
        pub use openapp_i18n::format::relative_time::*;
        use openapp_i18n::format::{value, Value};
        use openapp_i18n::Locale;
        pub fn format(
            v: f64,
            unit: RelativeTimeUnit,
            locale: &Locale,
            options: RelativeTimeOptions,
        ) -> String {
            value(&Value::relative(v, unit, options), locale)
        }
    }
}
