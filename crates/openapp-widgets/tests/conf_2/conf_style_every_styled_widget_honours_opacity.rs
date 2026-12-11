//! ===========================================================================
//! **Every `Styled` widget honours `.opacity(..)`.**
//! ===========================================================================
//!
//! Card `container-opacity`. `Styled::opacity` is a PROPERTY every `Styled`
//! widget accepts (it is not a box property, so none rejects it), and group
//! opacity has ONE owner: the runtime reads the node's own
//! `StyleProps.opacity` and composites the node's subtree as ONE layer at that
//! alpha. Before the card only `Container` (an inherent builder feeding a
//! private `Style` overlay) and `Image` (its own leaf layer) honoured it; on
//! Text, Icon, LcdDisplay, Row, Column, the editors, … the builder stored the
//! value and nothing read it.
//!
//! Two arms, no exemption list:
//!
//! * **completeness** — every `impl Styled for T` in the widgets crate's
//!   production source has a probe below, and every probe names a live impl.
//!   A new `Styled` widget without a probe is a failure line, not a skip.
//! * **honoured** — each probe is mounted (real `Runtime`, recording painter)
//!   once plain and once with `.opacity(0.5)`. The 0.5 mount must record a
//!   `PushLayer { opacity: 0.5 }` whose matching `PopLayer` encloses the
//!   widget's ink, and nothing else may change: the plain mount records no
//!   0.5 layer and both mounts record the same number of drawing calls.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use openapp_geo::Size;
use openapp_paint::test_support::mock::{MockPainter, PaintCall, PaintOp};
use openapp_paint::{Color, ImageSource, Paint};
use openapp_platform::WindowId;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_text::{EditHistory, RichStyle, StyledString};
use openapp_widget::{Runtime, Sizable, Styled, Widget};
use openapp_widgets::{
    avatar, button, checkbox, code_area, column, combobox, container, font_picker, group_box, icon,
    image, lcd_display, menu_button, radio_group, rich_doc_area, rich_text_area, rich_text_field,
    row, scroll_area, segmented_control, split_button, switch, text, text_area, text_field,
    toggle_button, toolbar,
};

use crate::common::on_main;
use crate::style_support::roster::framed;

const VIEW: Size = Size {
    width: 640.0,
    height: 480.0,
};

const ALPHA: f32 = 0.5;

/// A 24×24 monochrome glyph.
fn glyph() -> openapp_paint::Icon {
    openapp_paint::Icon::template(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24"><rect x="2" y="2" width="20" height="20" fill="currentColor"/></svg>"##,
    )
    .expect("parse glyph")
}

/// Apply `.opacity(a)` when asked — through the `Styled` trait, the one path.
fn op<T: Styled>(w: T, alpha: Option<f32>) -> T {
    match alpha {
        Some(a) => Styled::opacity(w, a),
        None => w,
    }
}

/// One probe per `Styleable` implementor: the implementing type's name as the
/// source spells it, and a populated instance built with or without
/// `.opacity(..)`.
struct Probe {
    impl_type: &'static str,
    build: fn(Option<f32>) -> Box<dyn Widget>,
}

fn menu_def() -> MenuDef {
    MenuDef::new("File", vec![MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.conf_2.conf_style_every_styled_widget_honours_opacity.rs:85", openapp_signals::Event::new())])
}

fn probes() -> Vec<Probe> {
    vec![
        Probe {
            impl_type: "DiffView",
            build: |a| {
                Box::new(op(
                    crate::style_support::canvas_editor_fixtures::diff()
                        .width(600.)
                        .height(360.),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "InfiniteScroll",
            build: |a| {
                Box::new(op(
                    crate::style_support::canvas_editor_fixtures::paging()
                        .width(600.)
                        .height(360.),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "KanbanBoard",
            build: |a| {
                Box::new(op(
                    crate::style_support::canvas_editor_fixtures::board()
                        .width(600.)
                        .height(360.),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "NodeGraph",
            build: |a| {
                Box::new(op(
                    crate::style_support::canvas_editor_fixtures::graph()
                        .width(600.)
                        .height(360.),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "PivotView",
            build: |a| {
                Box::new(op(
                    crate::style_support::canvas_editor_fixtures::pivot()
                        .width(600.)
                        .height(360.),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "PrintPreview",
            build: |a| {
                Box::new(op(
                    crate::style_support::canvas_editor_fixtures::preview()
                        .width(600.)
                        .height(360.),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "SchedulerView",
            build: |a| {
                Box::new(op(
                    crate::style_support::canvas_editor_fixtures::scheduler()
                        .width(600.)
                        .height(360.),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "TimelineView",
            build: |a| {
                Box::new(op(
                    crate::style_support::canvas_editor_fixtures::timeline()
                        .width(600.)
                        .height(360.),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "TokenField",
            build: |a| {
                Box::new(op(
                    crate::style_support::canvas_editor_fixtures::tokens()
                        .width(600.)
                        .height(360.),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "Slider",
            build: |a| Box::new(op(openapp_widgets::slider(Signal::new(0.35)), a)),
        },
        Probe {
            impl_type: "RangeSlider",
            build: |a| {
                Box::new(op(
                    openapp_widgets::range_slider(Signal::new((0.25, 0.75))),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "Dial",
            build: |a| Box::new(op(openapp_widgets::dial(Signal::new(0.35)), a)),
        },
        Probe {
            impl_type: "Button",
            build: |a| Box::new(op(button("OK"), a)),
        },
        Probe {
            impl_type: "ToggleButton",
            build: |a| Box::new(op(toggle_button("Bold", Signal::new(false)), a)),
        },
        Probe {
            impl_type: "Checkbox",
            build: |a| Box::new(op(checkbox("Enable", Signal::new(false)), a)),
        },
        Probe {
            impl_type: "Switch",
            build: |a| Box::new(op(switch(Signal::new(false)), a)),
        },
        // styleable-adoption family 1 — `RadioGroup` joined the axis. Its ink
        // is a GROUP of option cells (a ring, a lit dot and a label each), so
        // the layer has to enclose the whole set, not one row.
        Probe {
            impl_type: "RadioGroup",
            build: |a| {
                Box::new(op(
                    radio_group(Signal::new(0u8))
                        .option(0u8, "A")
                        .option(1u8, "B"),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "SegmentedControl",
            build: |a| {
                Box::new(op(
                    segmented_control(Signal::new(0u8))
                        .segment(0u8, "A")
                        .segment(1u8, "B"),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "Combobox",
            build: |a| Box::new(op(combobox::<String>(Signal::new("ap".to_string())), a)),
        },
        Probe {
            impl_type: "FontPicker",
            build: |a| Box::new(op(font_picker(Signal::new("Helvetica".to_string())), a)),
        },
        // Family 3 — the field controls whose primary surface is a box.
        Probe {
            impl_type: "Dropdown",
            build: |a| {
                Box::new(op(
                    openapp_widgets::dropdown(Signal::new("a")).option("a", "Apple"),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "NumberField",
            build: |a| {
                Box::new(op(
                    openapp_widgets::number_field(Signal::new(Some(5.0_f64))),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "SearchField",
            build: |a| {
                Box::new(op(
                    openapp_widgets::search_field(Signal::new("query".to_string())),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "TimePicker",
            build: |a| {
                Box::new(op(
                    openapp_widgets::time_picker(Signal::new(openapp_widgets::Time::from_hms(
                        10, 30, 0,
                    ))),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "ColorWell",
            build: |a| {
                Box::new(op(
                    openapp_widgets::color_well(Signal::new(Some(openapp_paint::Color::rgb(
                        0x33, 0x99, 0x66,
                    )))),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "MenuButton",
            build: |a| Box::new(op(menu_button(menu_def()), a)),
        },
        Probe {
            impl_type: "SplitButton",
            build: |a| Box::new(op(split_button(Signal::new(false), menu_def()), a)),
        },
        Probe {
            impl_type: "Text",
            build: |a| Box::new(op(text("Hello"), a)),
        },
        // badge-chip-styled — the three widgets that joined the axis.
        Probe {
            impl_type: "Badge",
            build: |a| Box::new(op(openapp_widgets::Badge::count(5u32), a)),
        },
        Probe {
            impl_type: "Chip",
            build: |a| Box::new(op(openapp_widgets::chip("Tag"), a)),
        },
        Probe {
            impl_type: "DatePicker",
            build: |a| {
                Box::new(op(
                    openapp_widgets::date_picker(Signal::new(Some(
                        openapp_widgets::CalendarDate {
                            year: 2026,
                            month: 9,
                            day: 20,
                        },
                    ))),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "Icon",
            build: |a| Box::new(op(icon(glyph()).width(24.0), a)),
        },
        Probe {
            // w5-65 — the disc (the runtime's node layer, like every box).
            impl_type: "Avatar",
            build: |a| Box::new(op(avatar("JS").size(40.0), a)),
        },
        Probe {
            impl_type: "LcdDisplay",
            build: |a| Box::new(op(lcd_display("42"), a)),
        },
        Probe {
            impl_type: "CalendarView",
            build: |a| {
                Box::new(op(
                    openapp_widgets::calendar_view(Signal::new(
                        openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
                    )),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "ColorPicker",
            build: |a| {
                Box::new(op(
                    openapp_widgets::color_picker(Signal::new(Color::rgb(0x33, 0x99, 0x66))),
                    a,
                ))
            },
        },
        Probe {
            // The composite's group layer carries the opacity over both halves.
            impl_type: "DateTimePicker",
            build: |a| {
                Box::new(op(
                    openapp_widgets::date_time_picker(Signal::new(openapp_widgets::DateTime::new(
                        openapp_widgets::CalendarDate::from_ymd(2026, 1, 15),
                        openapp_widgets::Time::from_hms(10, 30, 0),
                    ))),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "ImageWidget",
            build: |a| {
                let img = image(ImageSource::Bytes(Arc::from(&[0u8][..])))
                    .width(40.0)
                    .height(20.0)
                    .background(Paint::Solid(Color::rgb(0x30, 0x60, 0x90)));
                Box::new(op(img, a))
            },
        },
        Probe {
            impl_type: "Container",
            build: |a| {
                Box::new(op(
                    container()
                        .background(Paint::Solid(Color::rgb(0x30, 0x60, 0x90)))
                        .body(text("boxed")),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "ScrollArea",
            build: |a| {
                Box::new(op(
                    scroll_area(column().child(text("a")))
                        .background(Paint::Solid(Color::rgb(0x30, 0x60, 0x90))),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "Row",
            build: |a| Box::new(op(row().child(text("a")).child(text("b")), a)),
        },
        Probe {
            impl_type: "Column",
            build: |a| Box::new(op(column().child(text("a")).child(text("b")), a)),
        },
        Probe {
            impl_type: "GroupBox",
            build: |a| Box::new(op(group_box("Title").body(text("body")), a)),
        },
        Probe {
            impl_type: "Toolbar",
            build: |a| Box::new(op(toolbar().child(button("A")), a)),
        },
        // styleable-adoption family 4 — the node-backed widgets. An EXPANDED
        // group, so the layer has to enclose the body as well as the header; a
        // SELECTED row, so it paints its own box; a sidebar with content.
        Probe {
            impl_type: "DisclosureGroup",
            build: |a| {
                Box::new(op(
                    openapp_widgets::disclosure_group("More", Signal::new(true))
                        .animate(false)
                        .body(text("body")),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "SelectableRow",
            build: |a| {
                Box::new(op(
                    openapp_widgets::selectable_row(text("Row")).selected(Signal::new(true)),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "ListView",
            build: |a| {
                Box::new(op(
                    openapp_widgets::list_view(
                        openapp_model::VecModel::from(vec!["one".to_string(), "two".to_string()]),
                        |s: &String, _| text(s.clone()),
                    ),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "TableView",
            build: |a| {
                Box::new(op(
                    openapp_widgets::table_view(crate::style_support::roster::sweep_table_filled())
                        .cell_template(|row, _, _| text(format!("row {row}"))),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "Tree",
            build: |a| Box::new(op(crate::style_support::roster::sweep_tree_open(), a)),
        },
        Probe {
            impl_type: "ColumnView",
            build: |a| {
                Box::new(op(
                    openapp_widgets::column_view(
                        crate::style_support::roster::miller(),
                        openapp_widgets::TreeCell::display,
                    ),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "Menu",
            build: |a| {
                Box::new(op(
                    openapp_widgets::Menu::new(vec![
                        MenuItem::item("Open", None, "u48.fixture.crates.openapp-widgets.tests.conf_2.conf_style_every_styled_widget_honours_opacity.rs:314", openapp_signals::Event::new()),
                        MenuItem::item("Close", None, "u48.fixture.crates.openapp-widgets.tests.conf_2.conf_style_every_styled_widget_honours_opacity.rs:315", openapp_signals::Event::new()),
                    ]),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "CommandPalette",
            build: |a| {
                Box::new(op(
                    openapp_widgets::command_palette::<String>(Signal::new(true))
                        .items(Signal::new(vec!["Open".to_string(), "Close".to_string()])),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "Breadcrumb",
            build: |a| {
                Box::new(op(
                    openapp_widgets::breadcrumb(
                        Signal::new(vec!["Home".to_string(), "Docs".to_string()]),
                        |s: &String| s.clone(),
                    ),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "TabPanel",
            build: |a| {
                Box::new(op(
                    openapp_widgets::tab_panel(Signal::new(0u8))
                        .tab(0u8, "A", text("a"))
                        .tab(1u8, "B", text("b")),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "Sidebar",
            build: |a| Box::new(op(openapp_widgets::sidebar(column().child(text("nav"))), a)),
        },
        Probe {
            impl_type: "CodeArea",
            build: |a| {
                Box::new(op(
                    code_area(EditHistory::new(openapp_text::GapBuffer::from(
                        "fn main() {}".to_string(),
                    ))),
                    a,
                ))
            },
        },
        Probe {
            impl_type: "RichDocArea",
            build: |a| Box::new(op(rich_doc_area(), a)),
        },
        Probe {
            impl_type: "TextFieldBuilder",
            build: |a| {
                Box::new(
                    op(
                        text_field(EditHistory::new(openapp_text::GapBuffer::from(
                            "hello".to_string(),
                        ))),
                        a,
                    )
                    .build(),
                )
            },
        },
        Probe {
            impl_type: "TextAreaBuilder",
            build: |a| {
                Box::new(
                    op(
                        text_area(EditHistory::new(openapp_text::GapBuffer::from(
                            "hello".to_string(),
                        ))),
                        a,
                    )
                    .build(),
                )
            },
        },
        Probe {
            impl_type: "RichTextFieldBuilder",
            build: |a| {
                Box::new(
                    op(
                        rich_text_field(StyledString::with_text("hello", RichStyle::default())),
                        a,
                    )
                    .build(),
                )
            },
        },
        Probe {
            impl_type: "RichTextAreaBuilder",
            build: |a| {
                Box::new(
                    op(
                        rich_text_area(StyledString::with_text("hello", RichStyle::default())),
                        a,
                    )
                    .build(),
                )
            },
        },
    ]
}

// ── completeness ─────────────────────────────────────────────────────────────

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read src dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every `impl … Styleable for Name` in the widgets crate's production source
/// (line comments and doc comments stripped) — the widgets that carry the one
/// style storage, and therefore (through the blanket `impl<T: Styleable> Styled
/// for T`, card `style-one-storage`) the `.opacity(..)` property.
fn styled_impls_in_source() -> BTreeSet<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    let mut out = BTreeSet::new();
    for path in files {
        let src = fs::read_to_string(&path).expect("read source");
        for line in xtask::walk::lex(&src)
            .expect("source-presence input must lex")
            .without_comments()
            .lines()
        {
            let code = line.trim();
            if !code.starts_with("impl") {
                continue;
            }
            let Some(at) = code.find("Styleable for ") else {
                continue;
            };
            let before = &code[..at];
            if !(before.ends_with(' ') || before.ends_with("::")) {
                continue; // `NotStyleable for`, …
            }
            let name: String = code[at + "Styleable for ".len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                out.insert(name);
            }
        }
    }
    out
}

#[test]
fn every_styled_widget_has_an_opacity_probe() {
    let impls = styled_impls_in_source();
    assert!(
        impls.contains("Container") && impls.contains("Text") && impls.contains("Button"),
        "SANITY: the source scan found no `impl Styleable for Container/Text/Button` — the \
         scan is broken, not the widgets: {impls:?}"
    );
    let probed: BTreeSet<String> = probes().iter().map(|p| p.impl_type.to_string()).collect();
    let missing: Vec<_> = impls.difference(&probed).collect();
    let stale: Vec<_> = probed.difference(&impls).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "every `impl Styleable for T` needs an opacity probe in this file — the blanket \
         `Styled` gives every one of them `.opacity(..)` (and every probe needs a live \
         impl):\n  carries the style storage, no probe: {missing:?}\n  probe without an \
         impl: {stale:?}"
    );
}

// ── honoured ─────────────────────────────────────────────────────────────────

/// Mount `build()` framed in a fresh runtime and record its first frame.
fn first_frame(build: impl FnOnce() -> Box<dyn Widget>) -> Vec<PaintCall> {
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.subscribe_theme(Signal::new(Theme::light()));
    let root_widget = rt.scope_run(move || Box::new(framed(build())) as Box<dyn Widget>);
    let (root, _) = rt.insert_dyn_scoped(root_widget);
    rt.set_root(root);
    let mut p = MockPainter::default();
    rt.tick(&[], VIEW, &mut p);
    without_layer_confinement(&p)
}

fn is_layer(c: &PaintCall) -> bool {
    matches!(
        c,
        PaintCall::PushLayer { .. } | PaintCall::PopLayer | PaintCall::BeginOverlayPhase
    )
}

fn is_alpha(c: &PaintCall) -> bool {
    matches!(c, PaintCall::PushLayer { opacity } if (*opacity - ALPHA).abs() < 1e-6)
}

/// The calls enclosed by the first `ALPHA` layer, if there is one.
fn enclosed_by_alpha_layer(calls: &[PaintCall]) -> Option<&[PaintCall]> {
    let start = calls.iter().position(is_alpha)?;
    let mut depth = 0usize;
    for (i, c) in calls.iter().enumerate().skip(start) {
        match c {
            PaintCall::PushLayer { .. } => depth += 1,
            PaintCall::PopLayer => {
                depth -= 1;
                if depth == 0 {
                    return Some(&calls[start + 1..i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// `painter`'s calls without the bracket the runtime puts around a group
/// layer to confine it to the subtree's ink: the save and clip right before
/// the layer opens and the restore right after it closes. That bracket is
/// part of the composite, not of what the widget draws.
fn without_layer_confinement(painter: &MockPainter) -> Vec<PaintCall> {
    let calls = &painter.calls;
    let op_at = |index: usize| {
        painter
            .ops
            .iter()
            .find(|record| record.call_index == index)
            .map(|record| &record.op)
    };
    let mut dropped = BTreeSet::new();
    let mut open = Vec::new();
    for (index, call) in calls.iter().enumerate() {
        match call {
            PaintCall::PushLayer { .. } => open.push(index),
            PaintCall::PopLayer => {
                let Some(start) = open.pop() else { continue };
                if start >= 2
                    && matches!(op_at(start - 2), Some(PaintOp::Save))
                    && matches!(op_at(start - 1), Some(PaintOp::ClipRect(_)))
                    && matches!(op_at(index + 1), Some(PaintOp::Restore))
                {
                    dropped.extend([start - 2, start - 1, index + 1]);
                }
            }
            _ => {}
        }
    }
    calls
        .iter()
        .enumerate()
        .filter(|(index, _)| !dropped.contains(index))
        .map(|(_, call)| call.clone())
        .collect()
}

#[test]
fn every_styled_widget_honours_opacity() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        for p in probes() {
            let build = p.build;
            let plain = first_frame(move || build(None));
            let faded = first_frame(move || build(Some(ALPHA)));
            let ink = |calls: &[PaintCall]| calls.iter().filter(|c| !is_layer(c)).count();
            if plain.iter().any(is_alpha) {
                failures.push(format!(
                    "{}: records a {ALPHA} layer WITHOUT `.opacity` — the probe cannot tell",
                    p.impl_type
                ));
                continue;
            }
            match enclosed_by_alpha_layer(&faded) {
                None => failures.push(format!(
                    "{}: `.opacity({ALPHA})` recorded no balanced {ALPHA} layer — the value is \
                     stored and never composited",
                    p.impl_type
                )),
                Some(inside) if ink(inside) == 0 => failures.push(format!(
                    "{}: the {ALPHA} layer encloses none of the widget's drawing",
                    p.impl_type
                )),
                Some(_) if ink(&faded) != ink(&plain) => failures.push(format!(
                    "{}: `.opacity({ALPHA})` changed WHAT is drawn ({} drawing calls vs {} \
                     plain) — opacity must only composite",
                    p.impl_type,
                    ink(&faded),
                    ink(&plain)
                )),
                Some(_) => {}
            }
        }
        assert!(
            failures.is_empty(),
            "{} Styled widget(s) do not honour `.opacity(..)` (WIDGETS.md \"Convention — \
             Styling\": opacity is a property every Styled widget honours, as ONE group \
             layer owned by the runtime):\n  {}",
            failures.len(),
            failures.join("\n  ")
        );
    });
}
