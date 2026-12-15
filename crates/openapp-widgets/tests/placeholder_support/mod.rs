//! **The PLACEHOLDER PAINTERS — one shared case list (not a test module).**
//!
//! Every widget in `openapp-widgets` that takes a `.placeholder(..)` builder,
//! mountable EMPTY so its placeholder paints. Two witnesses read this one list:
//!
//! * `behav_46::behav_placeholder_display_fold` — the placeholder shapes
//!   through the same display fold as the content (inherited `text_transform`
//!   and `text_decoration`; a secure field's placeholder is transformed, never
//!   bulleted);
//! * `v22_1::v22_p4_22_combobox_placeholder_contrast` — the placeholder ink IS
//!   the painting theme's `on_background_muted` role.
//!
//! [`covered_sources`] is checked against the production source by the fold
//! witness (`every_placeholder_builder_has_a_case`): a file that grows a
//! `pub fn placeholder(` without a case here fails it, naming the file. No
//! exemption list.

#![allow(dead_code)]

use openapp_platform::headless::HeadlessHarness;
use openapp_signals::Signal;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{
    combobox, command_palette, date_picker, dropdown, number_field, rich_text_area,
    rich_text_field, text_area, text_field, CalendarDate,
};

/// One placeholder painter.
pub struct PlaceholderCase {
    /// Human label for failure messages.
    pub name: &'static str,
    /// The production file (relative to `openapp-widgets/src`) whose
    /// `pub fn placeholder(` this case covers.
    pub source: &'static str,
    /// Build the widget EMPTY, showing `placeholder`. `secure` builds the
    /// masked (password) twin; only called when [`Self::secure`] is `true`.
    pub build: fn(placeholder: &'static str, secure: bool) -> Box<dyn Widget>,
    /// The kind has a masked (password) mode.
    pub secure: bool,
    /// Drive the mounted harness into the state that shows the placeholder
    /// (every kind shows it at rest, including an absent number).
    pub prepare: fn(&mut HeadlessHarness<WidgetApp>),
}

fn at_rest(_: &mut HeadlessHarness<WidgetApp>) {}

// w5-198: the local `clear_text` wrapper is gone — the testkit's `harness_input::clear_focused_text` is that gesture.

fn empty_text() -> EditHistory<openapp_text::GapBuffer> {
    EditHistory::new(openapp_text::GapBuffer::new())
}

fn empty_rich() -> StyledString {
    StyledString::with_text("", RichStyle::default())
}

/// Every placeholder painter. See the module doc.
pub fn placeholder_cases() -> Vec<PlaceholderCase> {
    vec![
        PlaceholderCase {
            name: "TextField",
            source: "text_field.rs",
            build: |p, secure| {
                Box::new(
                    text_field(empty_text())
                        .placeholder(p)
                        .password(secure)
                        .build(),
                )
            },
            secure: true,
            prepare: at_rest,
        },
        PlaceholderCase {
            name: "TextArea",
            source: "text_area.rs",
            build: |p, _| Box::new(text_area(empty_text()).placeholder(p).build()),
            secure: false,
            prepare: at_rest,
        },
        PlaceholderCase {
            name: "RichTextField",
            source: "rich_text_field.rs",
            build: |p, secure| {
                Box::new(
                    rich_text_field(empty_rich())
                        .placeholder(p)
                        .password(secure)
                        .build(),
                )
            },
            secure: true,
            prepare: at_rest,
        },
        PlaceholderCase {
            name: "RichTextArea",
            source: "rich_text_area.rs",
            build: |p, _| Box::new(rich_text_area(empty_rich()).placeholder(p).build()),
            secure: false,
            prepare: at_rest,
        },
        PlaceholderCase {
            name: "Combobox",
            source: "combobox.rs",
            build: |p, _| {
                Box::new(
                    combobox::<String>(Signal::new(String::new()))
                        .options(Signal::new(vec!["apple".to_string()]))
                        .option_label(|s: &String| s.clone())
                        .placeholder(p),
                )
            },
            secure: false,
            prepare: at_rest,
        },
        PlaceholderCase {
            name: "CommandPalette",
            source: "command_palette.rs",
            build: |p, _| {
                Box::new(
                    command_palette::<String>(Signal::new(true))
                        .items(Signal::new(Vec::new()))
                        .placeholder(p),
                )
            },
            secure: false,
            prepare: at_rest,
        },
        PlaceholderCase {
            name: "NumberField",
            source: "number/mod.rs",
            build: |p, _| Box::new(number_field(Signal::new(None::<f64>)).placeholder(p)),
            secure: false,
            prepare: at_rest,
        },
        PlaceholderCase {
            name: "SearchField",
            source: "search_field.rs",
            build: |p, _| {
                Box::new(openapp_widgets::search_field(Signal::new(String::new())).placeholder(p))
            },
            secure: false,
            prepare: at_rest,
        },
        PlaceholderCase {
            name: "Dropdown",
            source: "dropdown.rs",
            build: |p, _| {
                Box::new(
                    dropdown(Signal::new("none"))
                        .option("a", "Apple")
                        .placeholder(p),
                )
            },
            secure: false,
            prepare: at_rest,
        },
        PlaceholderCase {
            name: "DatePicker",
            source: "date_picker.rs",
            build: |p, _| Box::new(date_picker(Signal::new(None::<CalendarDate>)).placeholder(p)),
            secure: false,
            prepare: at_rest,
        },
    ]
}

/// The production files the list covers.
pub fn covered_sources() -> Vec<&'static str> {
    placeholder_cases().iter().map(|c| c.source).collect()
}
