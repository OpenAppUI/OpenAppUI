//! **A fitted modal holds its content exactly** (card `w5-63`, owner G106).
//!
//! A fitted `ModalDialog` sizes its card from its content's height and then
//! places the content SNUG in that card, above the action band. The two walks
//! must agree on that one height. They computed it twice: the fit read the
//! content's height from the dialog's intrinsic row solve (where taffy sizes
//! a nested item whose width is only resolved by stretch through its
//! min-content contribution — a label measured at width 0, wrapped to two
//! lines), the placement lays the same subtree into a definite rect (the label
//! on one line). So purely horizontal padding, or a child that exactly fills
//! the content width, changed the card's height: too short (the content runs
//! into the action band) or too tall (an empty band above the buttons).
//!
//! Invariant, per shape: the content's placed box is as tall as the content
//! lays out in it (its lowest descendant) — up to the fit's whole-pixel ceil,
//! under one pixel — and nothing in the content reaches the action row.
//! Shapes: the minimal case (a label and a Combobox that exactly fills an
//! unpadded fixed-width column); the owner's Page Setup shape × {flat,
//! grouped} × {horizontal padding, none}; control: single-level content.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use openapp_geo::{Insets, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable, Styled, Widget, WidgetApp};
use openapp_widgets::{
    button, column, modal_dialog, row, text, text_field_bound, Column, Combobox,
};

use crate::common::on_main;

const WIN: Size = Size {
    width: 900.0,
    height: 700.0,
};
/// The content column's declared width (the owner's `CONTENT_W`).
const CONTENT_W: f32 = 392.0;

fn group(label: &str, control: impl Widget + 'static) -> Column {
    column().gap(4.0).child(text(label)).child(control)
}

fn combo(width: f32) -> Combobox<String> {
    Combobox::new(Signal::new("Letter".to_string()))
        .options(Signal::new(vec!["Letter".to_string(), "A4".to_string()]))
        .option_label(|s: &String| s.clone())
        .width(width)
}

fn field(width: f32) -> impl Widget {
    text_field_bound(Signal::new("1.00".to_string()))
        .build()
        .width(width)
}

fn margin_row(a: &str, b: &str) -> impl Widget {
    row()
        .gap(12.0)
        .child(group(a, field(190.0)))
        .child(group(b, field(190.0)))
}

fn content_column(padded: bool) -> Column {
    let c = column();
    let c = if padded {
        c.padding(Insets {
            top: 0.0,
            right: 8.0,
            bottom: 0.0,
            left: 8.0,
        })
    } else {
        c
    };
    c.width(CONTENT_W)
}

/// The owner's Page Setup card body (GAPS G106), from framework parts.
fn page_setup(grouped: bool, padded: bool) -> Column {
    let hint = text("A preset other than Custom overrides the four values below.");
    let preset = group("Margin preset", combo(CONTENT_W));
    let margins = column().gap(12.0);
    let margins = if grouped {
        margins.child(column().gap(4.0).child(preset).child(hint))
    } else {
        margins.child(preset).child(hint)
    };
    let margins = margins
        .child(margin_row("Top", "Bottom"))
        .child(margin_row("Left", "Right"));
    let paper = row()
        .gap(12.0)
        .child(group("Page size", combo(190.0)))
        .child(group("Orientation", combo(190.0)));
    content_column(padded)
        .gap(20.0)
        .child(text("Paper, margins and columns for this document."))
        .child(column().gap(8.0).child(text("PAPER")).child(paper))
        .child(
            column()
                .gap(8.0)
                .child(text("MARGINS (INCHES)"))
                .child(margins),
        )
}

/// A named content shape.
type Shape = (&'static str, fn() -> Column);

/// Mount a titled, fitted modal over `build()`'s content.
fn mount(build: fn() -> Column) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            column().child(text("page")).child(
                modal_dialog(Signal::new(true), build())
                    .title("Page Setup")
                    .action(button("Cancel"))
                    .action(button("Apply")),
            ),
        )
    })
    .theme(Signal::new(Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h
}

fn bounds_of(h: &HeadlessHarness<WidgetApp>, type_name: &str) -> Vec<Rect> {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    rt.find(openapp_platform::query::Query::type_name(type_name))
        .into_iter()
        .filter_map(|id| h.widget_bounds(id))
        .collect()
}

/// `(placed content box, lowest content descendant bottom, action row top)`.
fn measure(h: &HeadlessHarness<WidgetApp>) -> (Rect, f32, f32) {
    let content = bounds_of(h, "Column")
        .into_iter()
        .find(|r| (r.size.width - CONTENT_W).abs() < 0.5)
        .expect("premise: the content column is placed");
    let lowest = ["Text", "TextField", "Combobox"]
        .iter()
        .flat_map(|t| bounds_of(h, t))
        .filter(|r| {
            r.origin.x >= content.origin.x - 0.5
                && r.origin.x < content.origin.x + content.size.width
                && r.origin.y >= content.origin.y - 0.5
        })
        .map(|r| r.origin.y + r.size.height)
        .fold(0.0_f32, f32::max);
    let action_top = bounds_of(h, "Button")
        .into_iter()
        .map(|r| r.origin.y)
        .fold(f32::MAX, f32::min);
    (content, lowest, action_top)
}

fn check(shape: &str, build: fn() -> Column, failures: &mut Vec<String>) {
    let h = mount(build);
    let (content, lowest, action_top) = measure(&h);
    let placed = content.size.height;
    let laid_out = lowest - content.origin.y;
    // The fitted card is whole-pixel (the fit ceils its size), so the
    // reserved box may exceed the laid-out content by under one pixel — never
    // fall short of it, never exceed it by a pixel or more.
    let excess = placed - laid_out;
    if !(-0.01..1.0).contains(&excess) {
        failures.push(format!(
            "{shape}: the fit reserved {placed:.1} px for the content, which lays out \
             {laid_out:.1} px tall in it ({:+.1})",
            placed - laid_out
        ));
    }
    if lowest > action_top {
        failures.push(format!(
            "{shape}: the content reaches y {lowest:.1}, past the action row's top {action_top:.1}"
        ));
    }
}

// SEAM-TEST-TAXONOMY: cell=D6 × L4; kind=layout-invariant; mechanism=the fit walk and the placement walk read ONE content height (the re-solve at the placed width)
#[test]
fn a_fitted_modal_holds_its_content_exactly() {
    on_main(|| {
        let shapes: [Shape; 6] = [
            ("control: single-level content", || {
                content_column(false)
                    .gap(20.0)
                    .child(text("PAPER"))
                    .child(field(190.0))
            }),
            ("minimal: a label + a Combobox that exactly fills", || {
                content_column(false).child(group("Margin preset", combo(CONTENT_W)))
            }),
            ("Page Setup, flat, padded", || page_setup(false, true)),
            ("Page Setup, grouped, padded", || page_setup(true, true)),
            ("Page Setup, flat, unpadded", || page_setup(false, false)),
            ("Page Setup, grouped, unpadded", || page_setup(true, false)),
        ];
        let mut failures = Vec::new();
        for (shape, build) in shapes {
            check(shape, build, &mut failures);
        }
        assert!(
            failures.is_empty(),
            "[w5-63 / G106]\n{}",
            failures.join("\n")
        );
    });
}
