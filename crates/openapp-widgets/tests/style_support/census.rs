//! One canonical population with typed geometry/theme fixture adapters.
//! Existing suite inputs are retained as keyed fixture overrides; overrides
//! cannot add or remove population members. Every canonical variant is driven.
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Sizable, Styled, Widget};
use openapp_widgets::{
    avatar, badge, breadcrumb, button, calendar_view, checkbox, chip, color_well, column, combobox,
    date_picker, dial, divider, dropdown, lcd_display, menu_button, number_field, progress_bar,
    radio_group, range_slider, rich_text_field, segmented_control, slider, split_button, switch,
    tab_panel, text_area, text_field, time_picker, toggle_button, toolbar, CalendarDate, Time,
};
use std::collections::BTreeSet;

type Build = fn() -> Box<dyn Widget>;

pub(crate) struct GeometryCase {
    pub(crate) raster_placement: super::roster::RasterPlacement,
    pub(crate) nonempty_companion: Option<Build>,
    pub(crate) name: &'static str,
    pub(crate) fixture_contract: super::new_fixture_support::Contract,
    pub(crate) type_segment: &'static str,
    pub(crate) build: Build,
}
#[derive(Clone, Copy, Debug)]
pub(crate) enum ThemeObservation {
    RolePixels,
    ReferencePixels {
        keyboard_focus: bool,
        image_content: bool,
    },
}

pub(crate) struct ThemeCase {
    pub(crate) observation: ThemeObservation,
    pub(crate) nonempty_companion: Option<Build>,
    pub(crate) type_segment: &'static str,
    pub(crate) name: &'static str,
    pub(crate) fixture_contract: super::new_fixture_support::Contract,
    pub(crate) build: Build,
}

fn menu_def() -> MenuDef {
    MenuDef::new(
        "File",
        vec![MenuItem::item(
            "New",
            None,
            "u48.fixture.crates.openapp-widgets.tests.style_support.census.rs:43",
            openapp_signals::Event::new(),
        )],
    )
}

fn geometry_fixture(name: &str) -> Option<Build> {
    match name {
        "Button" => Some(|| Box::new(button("OK"))),
        "ToggleButton" => Some(|| Box::new(toggle_button("Bold", Signal::new(false)))),
        "Checkbox" => Some(|| Box::new(checkbox("Enable", Signal::new(false)))),
        "Switch" => Some(|| Box::new(switch(Signal::new(false)))),
        "RadioGroup" => Some(|| {
            Box::new(
                radio_group(Signal::new(0u8))
                    .option(0u8, "A")
                    .option(1u8, "B"),
            )
        }),
        "Slider" => Some(|| Box::new(slider(Signal::new(0.5_f32)))),
        "RangeSlider" => Some(|| Box::new(range_slider(Signal::new((0.2_f32, 0.8_f32))))),
        "Dial" => Some(|| Box::new(dial(Signal::new(5.0_f32)))),
        "ProgressBar" => Some(|| Box::new(progress_bar(Signal::new(0.5_f32)))),
        "NumberField" => Some(|| Box::new(number_field(Signal::new(Some(5.0_f64))))),
        "TextField" => Some(|| {
            Box::new(
                text_field(EditHistory::new(openapp_text::GapBuffer::from(
                    "hello".to_string(),
                )))
                .build(),
            )
        }),
        "TextArea" => Some(|| {
            Box::new(
                text_area(EditHistory::new(openapp_text::GapBuffer::from(
                    "hello".to_string(),
                )))
                .build(),
            )
        }),
        "RichTextField" => Some(|| {
            Box::new(rich_text_field(StyledString::with_text("hi", RichStyle::default())).build())
        }),
        "Combobox" => Some(|| Box::new(combobox::<String>(Signal::new("ap".to_string())))),
        "Dropdown" => Some(|| {
            Box::new(
                dropdown(Signal::new("a"))
                    .option("a", "Apple")
                    .option("b", "Banana"),
            )
        }),
        "MenuButton" => Some(|| Box::new(menu_button(menu_def()))),
        "SplitButton" => Some(|| Box::new(split_button(Signal::new(false), menu_def()))),
        "SegmentedControl" => Some(|| {
            Box::new(
                segmented_control(Signal::new(0u8))
                    .segment(0u8, "A")
                    .segment(1u8, "B"),
            )
        }),
        "TabPanel" => Some(|| {
            Box::new(tab_panel(Signal::new(0u8)).tab(0u8, "One", column()).tab(
                1u8,
                "Two",
                column(),
            ))
        }),
        "Badge" => Some(|| Box::new(badge(3u32))),
        "Chip" => Some(|| Box::new(chip("Tag"))),
        "Avatar" => Some(|| Box::new(avatar("JS"))),
        "Breadcrumb" => Some(|| {
            Box::new(breadcrumb(
                Signal::new(vec!["Home".to_string(), "Docs".to_string()]),
                |s: &String| s.clone(),
            ))
        }),
        "Divider" => Some(|| Box::new(divider())),
        "Toolbar" => Some(|| Box::new(toolbar().child(button("A")))),
        "LcdDisplay" => Some(|| Box::new(lcd_display("42"))),
        "CalendarView" => Some(|| {
            Box::new(calendar_view(Signal::new(CalendarDate::from_ymd(
                2026, 1, 1,
            ))))
        }),
        "DatePicker" => Some(|| {
            Box::new(date_picker(Signal::new(Some(CalendarDate::from_ymd(
                2026, 1, 1,
            )))))
        }),
        "TimePicker" => Some(|| Box::new(time_picker(Signal::new(Time::from_hms(10, 30, 0))))),
        "ColorWell" => Some(|| Box::new(color_well(Signal::new(None)))),
        _ => None,
    }
}

fn theme_fixture(name: &str) -> Option<Build> {
    match name {
        "Button" => Some(|| Box::new(button("OK"))),
        "ToggleButton" => Some(|| Box::new(toggle_button("Bold", Signal::new(false)))),
        "Checkbox" => Some(|| Box::new(checkbox("Enable", Signal::new(false)))),
        // The canonical Switch case is ON: its selected track consumes the
        // primary role. An OFF-only override lost that meaningful state.
        "Switch" => Some(|| Box::new(switch(Signal::new(true)))),
        "Slider" => Some(|| Box::new(slider(Signal::new(0.5_f32)))),
        "RangeSlider" => Some(|| Box::new(range_slider(Signal::new((0.2_f32, 0.8_f32))))),
        "Dial" => Some(|| Box::new(dial(Signal::new(5.0_f32)))),
        "ProgressBar" => Some(|| Box::new(progress_bar(Signal::new(0.5_f32)))),
        "NumberField" => Some(|| Box::new(number_field(Signal::new(Some(5.0_f64))))),
        "TextField" => Some(|| {
            Box::new(
                text_field(EditHistory::new(openapp_text::GapBuffer::from(
                    "hello".to_string(),
                )))
                .build(),
            )
        }),
        "TextArea" => Some(|| {
            Box::new(
                text_area(EditHistory::new(openapp_text::GapBuffer::from(
                    "hello".to_string(),
                )))
                .build(),
            )
        }),
        "RichTextField" => Some(|| {
            Box::new(rich_text_field(StyledString::with_text("hi", RichStyle::default())).build())
        }),
        "Combobox" => Some(|| Box::new(combobox::<String>(Signal::new("ap".to_string())))),
        "Dropdown" => Some(|| {
            Box::new(
                dropdown(Signal::new("a"))
                    .option("a", "Apple")
                    .option("b", "Banana"),
            )
        }),
        "MenuButton" => Some(|| Box::new(menu_button(menu_def()))),
        "SplitButton" => Some(|| Box::new(split_button(Signal::new(false), menu_def()))),
        "SegmentedControl" => Some(|| {
            Box::new(
                segmented_control(Signal::new(0u8))
                    .segment(0u8, "A")
                    .segment(1u8, "B"),
            )
        }),
        "Badge" => Some(|| Box::new(badge(3u32))),
        "Chip" => Some(|| Box::new(chip("Tag"))),
        // Main merge 2026-10-02: under ldev-04's bundled Noto the default
        // 32-px avatar's initials (12.8 px) never reach a fully covered,
        // role-exact pixel; at 48 px (19.2-px initials) they do on every host.
        // The fixture measures the scope, not the face.
        "Avatar" => Some(|| Box::new(avatar("JS").size(48.0))),
        "Breadcrumb" => Some(|| {
            Box::new(breadcrumb(
                Signal::new(vec!["Home".to_string(), "Docs".to_string()]),
                |s: &String| s.clone(),
            ))
        }),
        "Divider" => Some(|| Box::new(divider())),
        "Toolbar" => Some(|| Box::new(toolbar().child(button("A")))),
        "LcdDisplay" => Some(|| Box::new(lcd_display("42"))),
        "CalendarView" => Some(|| {
            Box::new(calendar_view(Signal::new(CalendarDate::from_ymd(
                2026, 1, 1,
            ))))
        }),
        "DatePicker" => Some(|| {
            Box::new(date_picker(Signal::new(Some(CalendarDate::from_ymd(
                2026, 1, 1,
            )))))
        }),
        "TimePicker" => Some(|| Box::new(time_picker(Signal::new(Time::from_hms(10, 30, 0))))),
        // Both brand instances must be visible in the 420px paired canvas.
        // Keep real overflowing content and scrolling; bound only the viewport.
        "ScrollArea" => Some(|| {
            Box::new(
                openapp_widgets::scroll_area(
                    column()
                        .child(openapp_widgets::text("a"))
                        .child(openapp_widgets::spacer_of(900.0))
                        .child(openapp_widgets::text("z")),
                )
                .height(120.0),
            )
        }),
        "VirtualList" => Some(|| {
            Box::new(
                openapp_widgets::virtual_list(
                    openapp_model::RangeModel::new(0..20),
                    |i: &usize, _| openapp_widgets::text(format!("row {i}")),
                )
                .height(120.0),
            )
        }),
        "InlineFilePicker" => Some(|| Box::new(super::new_fixture_support::files().height(120.0))),
        // Default image bytes are caller content. The role-valued frame
        // exercises the real image chrome reader; interior artwork is checked
        // independently for presence and invariance by the reference adapter.
        "ImageWidget" => Some(|| {
            Box::new(
                openapp_widgets::image(openapp_paint::ImageSource::Bytes(std::sync::Arc::from(
                    include_bytes!("image_witness_48x24.png").as_slice(),
                )))
                .border(openapp_style::Border::new(
                    3.0,
                    openapp_style::BorderStyle::Solid,
                    openapp_style::ColorRole::Primary,
                ))
                .width(48.0)
                .height(24.0),
            )
        }),
        _ => None,
    }
}

pub(crate) fn geometry() -> Vec<GeometryCase> {
    let cases = super::roster::roster();
    census_identities::assert_live_fixture_overrides(
        include_str!("census.rs"),
        "geometry_fixture",
        cases.iter().map(|case| case.name),
    );
    cases
        .into_iter()
        .map(|case| GeometryCase {
            raster_placement: case.raster_placement,
            nonempty_companion: case.nonempty_companion,
            name: case.name,
            fixture_contract: case.fixture_contract,
            type_segment: match case.fixture_contract {
                super::new_fixture_support::Contract::PopupBody { observed, .. } => observed,
                _ => case.type_name,
            },
            build: geometry_fixture(case.name).unwrap_or(case.build),
        })
        .collect()
}

pub(crate) fn theme() -> Vec<ThemeCase> {
    let cases = super::roster::roster();
    census_identities::assert_live_fixture_overrides(
        include_str!("census.rs"),
        "theme_fixture",
        cases.iter().map(|case| case.name),
    );
    cases
        .into_iter()
        .map(|case| ThemeCase {
            observation: match case.name {
                // Small caption glyphs and translucent badge fills need not emit
                // a fully covered role-exact pixel under FreeType. Likewise, a
                // resting ScrollArea exposes its theme through antialiased content.
                // Compare actual brand-A/brand-B/reference captures: require a
                // positive pixel change and exact scoped-brand-B parity, including
                // the existing wrong-scope and removed-target negative controls.
                "Badge" | "Badge (Success)" | "Badge (Warning)" | "Badge (Info)"
                | "Badge (Error)" | "ScrollArea" => ThemeObservation::ReferencePixels {
                    keyboard_focus: false,
                    image_content: false,
                },
                "Divider" | "ColorWell" | "TooltipOverlay" => ThemeObservation::ReferencePixels {
                    keyboard_focus: false,
                    image_content: false,
                },
                "ColorPicker" => ThemeObservation::ReferencePixels {
                    keyboard_focus: true,
                    image_content: false,
                },
                "ImageWidget" => ThemeObservation::ReferencePixels {
                    keyboard_focus: false,
                    image_content: true,
                },
                _ => ThemeObservation::RolePixels,
            },
            nonempty_companion: case.nonempty_companion,
            type_segment: case.type_name,
            name: case.name,
            fixture_contract: case.fixture_contract,
            build: theme_fixture(case.name).unwrap_or(case.build),
        })
        .collect()
}

pub(crate) fn assert_observed(suite: &str, observed: impl IntoIterator<Item = &'static str>) {
    let expected: Vec<_> = super::roster::roster()
        .into_iter()
        .map(|case| case.name)
        .collect();
    let observed: Vec<_> = observed.into_iter().collect();
    let expected_set: BTreeSet<_> = expected.iter().copied().collect();
    let observed_set: BTreeSet<_> = observed.iter().copied().collect();
    assert!(!expected.is_empty(), "{suite}: empty canonical census");
    assert_eq!(
        expected.len(),
        expected_set.len(),
        "{suite}: duplicate canonical variant"
    );
    assert_eq!(
        observed.len(),
        observed_set.len(),
        "{suite}: duplicate observation"
    );
    assert_eq!(
        observed_set, expected_set,
        "{suite}: missing/stale observed cases"
    );
}

pub(crate) fn slots() -> Vec<super::slot_fixtures::Case> {
    let cases = super::slot_fixtures::fixtures();
    let implemented = census_identities::styleable();
    let represented = cases
        .iter()
        .map(|case| slot_identity(case.name).to_owned())
        .collect();
    let findings = super::source_census::reconcile(&implemented, &represented);
    assert!(findings.is_empty(), "slot fixture census: {findings:?}");
    cases
}

fn slot_identity(mounted: &str) -> &str {
    match mounted {
        "TextField" => "TextFieldBuilder",
        "TextArea" => "TextAreaBuilder",
        "RichTextField" => "RichTextFieldBuilder",
        "RichTextArea" => "RichTextAreaBuilder",
        other => other,
    }
}

pub(crate) fn assert_slots_observed(observed: impl IntoIterator<Item = &'static str>) {
    let expected: BTreeSet<_> = slots().into_iter().map(|case| case.name).collect();
    let observed: Vec<_> = observed.into_iter().collect();
    let observed_set: BTreeSet<_> = observed.iter().copied().collect();
    assert_eq!(
        observed.len(),
        observed_set.len(),
        "duplicate slot observations"
    );
    assert_eq!(observed_set, expected, "missing/stale slot observations");
}

use super::census_identities;
