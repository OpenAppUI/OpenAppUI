//! A mounted `RichTextArea` / `RichTextField` can be formatted by the app.
//!
//! The run-format commands (colour, highlight, family, run size, the format
//! flags) and a format read-back lived on the BUILT widget only, which mount
//! moves into the tree — so once a rich text editor was on screen an app had
//! no way to make the selection bold from a toolbar, nor to show the toolbar's
//! pressed state. The doors now live on the handles, with the same names and
//! read-back type as `RichDocAreaHandle`, and the widget-only copies are gone.
//!
//! The first test reads the public baseline (`api/openapp.txt`); the
//! behavioural tests drive a mounted editor through its handle.

use openapp_geo::Size;
use openapp_paint::Color;
use openapp_platform::headless::HeadlessHarness;
use openapp_signals::derived;
use openapp_text::{FormatState, RichStyle, RunFormat, StyledString};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    column, rich_text_area, rich_text_field, RichTextAreaHandle, RichTextFieldHandle,
};

fn baseline() -> String {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../api/openapp.txt");
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
}

const DOORS: [&str; 7] = [
    "toggle_format: fn(&self, fmt: openapp::RunFormat)",
    "set_format: fn(&self, fmt: openapp::RunFormat, on: bool) -> bool",
    "set_color: fn(&self, color: option::Option<openapp::Color>)",
    "set_highlight: fn(&self, color: option::Option<openapp::Color>)",
    "set_font_family: fn(&self, family: option::Option<string::String>)",
    "set_run_font_size: fn(&self, size: option::Option<f32>)",
    "caret_format: fn(&self) -> openapp::CaretFormat",
];

const WIDGET_ONLY: [&str; 6] = [
    "apply_color",
    "apply_highlight",
    "apply_font_family",
    "apply_run_font_size",
    "toggle_superscript",
    "toggle_subscript",
];

#[test]
fn the_rich_text_handles_carry_the_format_doors() {
    let api = baseline();
    let mut findings = Vec::new();
    for handle in ["RichTextAreaHandle", "RichTextFieldHandle"] {
        for door in DOORS {
            let line = format!("openapp::{handle}::{door}");
            if !api.lines().any(|l| l.starts_with(&line)) {
                findings.push(format!("missing `{line}`"));
            }
        }
    }
    for widget in ["RichTextArea", "RichTextField"] {
        for old in WIDGET_ONLY {
            let prefix = format!("openapp::{widget}::{old}: ");
            if api.lines().any(|l| l.starts_with(&prefix)) {
                findings.push(format!(
                    "`openapp::{widget}::{old}` still lives on the built widget only"
                ));
            }
        }
    }
    assert!(
        findings.is_empty(),
        "rich text formatting is not reachable from the handles:\n  {}",
        findings.join("\n  ")
    );
}

const RED: Color = Color::rgb(0xC0, 0x10, 0x10);

fn mounted_area(text: &str) -> (HeadlessHarness<WidgetApp>, RichTextAreaHandle<StyledString>) {
    openapp_text::install_default_text_model_registry_factory();
    let builder = rich_text_area(StyledString::with_text(text, RichStyle::plain()));
    let handle = builder.handle();
    let area = builder.build();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 500.0,
        height: 200.0,
    })
    .install(WidgetApp::new_once(move || {
        WidgetApp::root(column().child(area))
    }));
    h.tick_until_idle();
    (h, handle)
}

fn mounted_field(
    text: &str,
) -> (
    HeadlessHarness<WidgetApp>,
    RichTextFieldHandle<StyledString>,
) {
    openapp_text::install_default_text_model_registry_factory();
    let builder = rich_text_field(StyledString::with_text(text, RichStyle::plain()));
    let handle = builder.handle();
    let field = builder.build();
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 500.0,
        height: 200.0,
    })
    .install(WidgetApp::new_once(move || {
        WidgetApp::root(column().child(field))
    }));
    h.tick_until_idle();
    (h, handle)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=a mounted RichTextArea is formatted through its handle and the handle's caret_format reads the result back, tracked by a derived
#[test]
fn a_mounted_rich_text_area_formats_through_its_handle() {
    crate::common::on_main(|| {
        let (mut h, handle) = mounted_area("hello world");
        handle.select(0..5);
        h.tick_until_idle();
        let reader = handle.clone();
        let bold = derived(move || reader.caret_format().bold);
        assert_eq!(bold.get(), FormatState::Off);
        handle.toggle_format(RunFormat::Bold);
        handle.set_color(Some(RED));
        h.tick_until_idle();
        assert_eq!(
            bold.get(),
            FormatState::On,
            "the tracked read-back follows the toggle"
        );
        let format = handle.caret_format();
        assert_eq!(format.color, Some(RED));
        assert_eq!(
            format.align, None,
            "a rich text area has no paragraph properties"
        );
        assert!(handle.style_at_for_test(0).bold && !handle.style_at_for_test(6).bold);
        // A selection mixing bold and plain reads Mixed; set_format makes it uniform.
        handle.select(0..11);
        h.tick_until_idle();
        assert_eq!(handle.caret_format().bold, FormatState::Mixed);
        assert!(handle.set_format(RunFormat::Bold, true));
        assert_eq!(handle.caret_format().bold, FormatState::On);
        // A collapsed caret reads the character before it, and formats nothing.
        handle.select(3..3);
        h.tick_until_idle();
        assert_eq!(handle.caret_format().bold, FormatState::On);
        assert!(
            !handle.set_format(RunFormat::Italic, true),
            "a collapsed caret has nothing to format"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D9 × L3; kind=behavioural; mechanism=a mounted RichTextField is formatted through its handle (valued doors and super/subscript exclusivity) and reads back
#[test]
fn a_mounted_rich_text_field_formats_through_its_handle() {
    crate::common::on_main(|| {
        let (mut h, handle) = mounted_field("x2");
        handle.select(1..2);
        h.tick_until_idle();
        handle.toggle_format(RunFormat::Superscript);
        handle.set_highlight(Some(RED));
        handle.set_font_family(Some("Menlo".into()));
        handle.set_run_font_size(Some(11.0));
        h.tick_until_idle();
        let format = handle.caret_format();
        assert_eq!(format.superscript, FormatState::On);
        assert_eq!(format.highlight, Some(RED));
        assert_eq!(format.font_family.as_deref(), Some("Menlo"));
        assert_eq!(format.run_font_size, Some(11.0));
        handle.toggle_format(RunFormat::Subscript);
        let format = handle.caret_format();
        assert_eq!(
            (format.subscript, format.superscript),
            (FormatState::On, FormatState::Off),
            "the scripts exclude each other"
        );
        assert!(
            !handle.style_at_for_test(0).subscript,
            "only the selection changed"
        );
    });
}
