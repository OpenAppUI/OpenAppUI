//! **One number formatter** (card `w5-88`).
//!
//! A NumberField and a label beside it show the same number the same way: the
//! field formats through `openapp_i18n::format::number` — the one formatter — for
//! its locale, region included (de-CH, de-AT, fr-CH, ar-EG), floats and integers
//! alike. The field's own policy (ruled): it GROUPS at rest and shows the number
//! UNGROUPED while it is being edited. What the field shows can be typed back and
//! yields the same value — parsing reads the locale's own symbols, so the grouped
//! German "1.234" is one thousand two hundred thirty-four, not 1.234.
//!
//! RED before the card: NumberField shaped an ungrouped ASCII body through its
//! own `number::cldr` probe, narrowed to the language (de-CH wrote a `,` decimal),
//! forced Arabic-Indic digits for every `ar`, and its INTEGER impls ignored the
//! locale; and its parser read an ASCII `.` as the decimal point under de.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;
use openapp_widgets::Accessible as _;
use openapp_widgets_testkit::EditorProbeExt as _;

use door::number::{format, NumberOptions};
use openapp_geo::{Locale, Point, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Key, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_text::caret::install_default_text_model_registry_factory;
use openapp_text::EditHistory;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{
    column, number_field, Number, NumberField, TextField, BUNDLED_WIDGET_CATALOGS,
};

use common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 240.0,
};

/// Every bundled language, and the regions whose number symbols differ from
/// their language's.
fn locales() -> Vec<String> {
    let mut tags: Vec<String> = BUNDLED_WIDGET_CATALOGS
        .iter()
        .map(|(tag, _)| (*tag).to_owned())
        .collect();
    tags.extend(["de-CH", "de-AT", "fr-CH", "ar-EG"].map(str::to_owned));
    tags
}

fn locale(tag: &str) -> Locale {
    tag.parse()
        .unwrap_or_else(|_| panic!("{tag} is a valid BCP-47 tag"))
}

/// What a label shows for `value` at `digits` fraction digits: the one formatter.
fn label(value: f64, loc: &Locale, digits: u8) -> String {
    format(value, loc, NumberOptions::frac(digits, digits))
}

fn mount<T: Number>(field: NumberField<T>) -> HeadlessHarness<WidgetApp> {
    install_default_text_model_registry_factory();
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(column().child(field.accessibility_label("N").width(320.0)))
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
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
    h
}

/// The field's accessible value — what it shows at rest.
fn shown(h: &HeadlessHarness<WidgetApp>) -> String {
    h.find(openapp_platform::query::Query::label("N"))
        .unique_ax()
        .and_then(|n| n.node.value)
        .unwrap_or_default()
}

/// The field's edit text (the embedded text field's content).
fn edit_text<T: Number>(h: &HeadlessHarness<WidgetApp>) -> String {
    let rt = common::main_runtime(h);
    let root = rt.root().expect("mounted");
    let arena = rt.arena();
    let field = rt
        .find(openapp_platform::query::Query::of::<NumberField<T>>().in_subtree(root))
        .first()
        .and_then(|id| arena.get(*id))
        .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<NumberField<T>>())
        .expect("the NumberField is mounted");
    field.text_signal_for_test().peek()
}

fn field_point(h: &HeadlessHarness<WidgetApp>) -> Point {
    let b = h
        .find(openapp_platform::query::Query::label("N"))
        .unique_ax()
        .and_then(|n| n.bounds)
        .expect("the field has bounds");
    Point::new(b.origin.x + 30.0, b.origin.y + b.size.height * 0.5)
}

/// Focus the field, replace its text with `typed`, commit with Enter.
fn type_in(h: &mut HeadlessHarness<WidgetApp>, typed: &str) {
    let at = field_point(h);
    {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = at;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Character("a".to_owned()),
            modifiers: Modifiers::ACCELERATOR,
            repeat: false,
        }
        .build(),
    );
    for ch in typed.chars() {
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::TextInput {
                text: ch.to_string(),
            }
            .build(),
        );
    }
    let _ = h.dispatch_event(
        &openapp_platform::input_recipe::KeyDown {
            key: Key::Enter,
            modifiers: Modifiers::NONE,
            repeat: false,
        }
        .build(),
    );
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural-matrix; mechanism=a NumberField at rest shows what a label formatting the same value shows — the one formatter, region, grouping and digits included, floats and integers
#[test]
fn a_number_field_at_rest_shows_what_a_label_shows() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in locales() {
            let loc = locale(&tag);
            let h = mount(
                number_field(Signal::new(Some(1_234_567.891_f64)))
                    .precision(2)
                    .locale(loc.clone()),
            );
            let (got, want) = (shown(&h), label(1_234_567.891, &loc, 2));
            if got != want {
                failures.push(format!(
                    "{tag} f64: the field shows {got:?}, a label {want:?}"
                ));
            }
            let h = mount(number_field(Signal::new(Some(1_234_567_i64))).locale(loc.clone()));
            let (got, want) = (shown(&h), label(1_234_567.0, &loc, 0));
            if got != want {
                failures.push(format!(
                    "{tag} i64: the field shows {got:?}, a label {want:?}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-88 at rest]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural-matrix; mechanism=what a NumberField shows can be typed back and yields the same value: parsing reads the locale's own symbols, so another locale's decimal mark in a grouped form is a group mark
#[test]
fn typing_the_shown_number_back_yields_the_same_value() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in locales() {
            let loc = locale(&tag);
            let value = Signal::new(Some(1_234_567.891_f64));
            let mut h = mount(number_field(value.clone()).precision(2).locale(loc.clone()));
            let typed = shown(&h);
            value.set(Some(0.0));
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            type_in(&mut h, &typed);
            let got = value.peek().unwrap();
            if (got - 1_234_567.89).abs() > 1e-6 {
                failures.push(format!(
                    "{tag}: typing back {typed:?} gave {got}, want 1234567.89"
                ));
            }
        }
        // The grouped German "1.234" is 1234; the English "1.234" is 1.234.
        for (tag, typed, want) in [
            ("de", "1.234", 1234.0),
            ("en-US", "1.234", 1.234),
            ("de-CH", "1'234.5", 1234.5),
            ("fr", "1\u{202F}234,5", 1234.5),
        ] {
            let value = Signal::new(Some(0.0_f64));
            let mut h = mount(number_field(value.clone()).precision(3).locale(locale(tag)));
            type_in(&mut h, typed);
            let got = value.peek().unwrap();
            if (got - want).abs() > 1e-9 {
                failures.push(format!("{tag}: typing {typed:?} gave {got}, want {want}"));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-88 round trip]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=the ruled field policy on the one formatter: grouped at rest, ungrouped while it is being edited, grouped again after the commit
#[test]
fn a_number_field_ungroups_while_it_is_edited() {
    on_main(|| {
        let loc = locale("de");
        install_default_text_model_registry_factory();
        // A second field, the blur's focus target.
        let (l1, l2) = (loc.clone(), loc.clone());
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(
                column()
                    .child(
                        number_field(Signal::new(Some(1_234_567.891_f64)))
                            .precision(2)
                            .locale(l1)
                            .accessibility_label("N")
                            .width(320.0),
                    )
                    .child(
                        number_field(Signal::new(Some(0.0_f64)))
                            .locale(l2)
                            .accessibility_label("Other")
                            .width(320.0),
                    ),
            )
        });
        let mut h = {
            let __w606_mount_app = app;
            let __w606_mount_size = WIN;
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
        let grouped = label(1_234_567.891, &loc, 2);
        let ungrouped = format(
            1_234_567.891,
            &loc,
            NumberOptions::frac(2, 2).with_grouping(false),
        );
        let mut failures = Vec::new();
        let rest = edit_text::<f64>(&h);
        if rest != grouped {
            failures.push(format!(
                "at rest the field's text is {rest:?}, want the grouped {grouped:?}"
            ));
        }
        let at = field_point(&h);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = at;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let editing = edit_text::<f64>(&h);
        if editing != ungrouped {
            failures.push(format!(
                "while edited the field's text is {editing:?}, want the ungrouped {ungrouped:?}"
            ));
        }
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::NONE,
                repeat: false,
            }
            .build(),
        );
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        // Enter commits; the field stays focused — move the focus to the other
        // field to reach rest.
        let other = h
            .find(openapp_platform::query::Query::label("Other"))
            .unique_ax()
            .and_then(|n| n.bounds)
            .expect("the other field has bounds");
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = Point::new(
                other.origin.x + 30.0,
                other.origin.y + other.size.height * 0.5,
            );
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        let after = edit_text::<f64>(&h);
        if after != grouped {
            failures.push(format!(
                "after the commit and blur the text is {after:?}, want the grouped {grouped:?}"
            ));
        }
        assert!(
            failures.is_empty(),
            "[w5-88 edit policy]\n{}",
            failures.join("\n")
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural-matrix; mechanism=the click that starts an edit swaps the grouped text for the ungrouped one under the pointer; the caret lands collapsed before the same digit the click hit in the grouped text
#[test]
fn a_click_into_a_grouped_field_leaves_a_collapsed_caret_at_the_clicked_digit() {
    on_main(|| {
        let mut failures = Vec::new();
        for tag in ["en-US", "de", "de-CH", "fr", "ar-EG"] {
            let loc = locale(tag);
            let group = door::number::symbols(&loc)
                .group
                .expect("these locales group");
            for dx in [6.0, 14.0, 22.0, 30.0, 38.0, 46.0, 54.0, 62.0, 70.0, 78.0] {
                let mut h = mount(
                    number_field(Signal::new(Some(1_234_567.891_f64)))
                        .precision(2)
                        .locale(loc.clone()),
                );
                let b = h
                    .find(openapp_platform::query::Query::label("N"))
                    .unique_ax()
                    .and_then(|n| n.bounds)
                    .expect("the field has bounds");
                let at = Point::new(b.origin.x + dx, b.origin.y + b.size.height * 0.5);
                // Where the click lands in the GROUPED text: the field's own hit test at rest.
                let (grouped, hit) = {
                    let rt = common::main_runtime(&h);
                    let root = rt.root().expect("mounted");
                    let arena = rt.arena();
                    let field_id = std::iter::once(root)
                        .chain(rt.descendants(root))
                        .find(|id| {
                            arena.get(*id).is_some_and(|widget| {
                                (widget as &dyn std::any::Any)
                                    .is::<TextField<EditHistory<openapp_text::GapBuffer>>>()
                            })
                        })
                        .expect("the embedded field owner");
                    let field = (arena.get(field_id).expect("the embedded field")
                        as &dyn std::any::Any)
                        .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
                        .expect("TextField");
                    let committed_at = rt
                        .with_geometry_frame_for_test(field_id, |frame| {
                            frame.window_to_committed(at)
                        })
                        .flatten()
                        .expect("the native click projects through the actual field owner");
                    field.place_caret_at_for_test(committed_at);
                    let caret = field.probe().caret().expect("a caret at rest");
                    (edit_text::<f64>(&h), caret.peek_position().0)
                };
                {
                    let __w606_input_0 = &mut h;
                    let __w606_input_1 = at;
                    let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
                    let pos: Point = __w606_input_1;

                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                            click_count: 1,
                        }
                        .build(),
                    );
                    let _ = h.dispatch_event(
                        &openapp_platform::input_recipe::MouseUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::NONE,
                        }
                        .build(),
                    );
                    {
                        let __w606_frame_count: u64 = 2;
                        let _ = h.now();
                        for _ in 0..__w606_frame_count {
                            let _ = h.tick();
                        }
                    };
                };
                let ungrouped = edit_text::<f64>(&h);
                let rt = common::main_runtime(&h);
                let root = rt.root().expect("mounted");
                let arena = rt.arena();
                let field = rt
                    .find(
                        openapp_platform::query::Query::of::<
                            TextField<EditHistory<openapp_text::GapBuffer>>,
                        >()
                        .in_subtree(root),
                    )
                    .first()
                    .and_then(|id| arena.get(*id))
                    .and_then(|widget| {
                        (widget as &dyn std::any::Any)
                            .downcast_ref::<TextField<EditHistory<openapp_text::GapBuffer>>>()
                    })
                    .expect("the embedded field");
                let caret = field.probe().caret().expect("a caret while edited");
                let digits_before: String =
                    grouped.chars().take(hit).filter(|c| *c != group).collect();
                let shown_before: String =
                    ungrouped.chars().take(caret.peek_position().0).collect();
                if let Some(sel) = caret.peek_selection().filter(|r| !r.is_empty()) {
                    failures.push(format!(
                        "{tag} +{dx}: one click selected {sel:?} of {ungrouped:?}"
                    ));
                } else if shown_before != digits_before {
                    failures.push(format!(
                        "{tag} +{dx}: the click hit {grouped:?} after {digits_before:?}, the caret sits in {ungrouped:?} after {shown_before:?}"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-88 caret at the clicked digit]\n{}",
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
