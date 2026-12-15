//! **Card `w5-172` — one closed-field row.** Every closed field computes its
//! row in ONE place (`field_chrome::row_height`, ruling Q1(i)): the label's
//! line box plus the stock row's room around the Body line box, never under
//! the stock row. So six closed fields — TextField, RichTextField,
//! NumberField (its outer box), Dropdown, Combobox and MenuButton — report
//! the SAME row at every type step, and a label never outgrows its trigger.
//!
//! RED before the card: Dropdown, Combobox and MenuButton held a frozen
//! `TRIGGER_HEIGHT` / `INPUT_HEIGHT` of 28 at any label size, and NumberField's
//! outer box did not follow its hosted TextField, while a TextField grew with
//! its line (Title: 28 vs 30).
//!
//! The ink guard was GREEN before the card too: at the Heading step a frozen
//! 28 px trigger still held its label's INK (the 29 px line box overhung, the
//! glyphs did not) — measured, so no overflow is claimed; the guard keeps a
//! row change from ever clipping a label.

use openapp_geo::{Size, WidgetId};
use openapp_layout::AlignItems;
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_signals::{Signal, SignalRuntime};
use openapp_style::Theme;
use openapp_text::{RichStyle, StyledString};
use openapp_widget::{Runtime, Widget, WidgetApp};
use openapp_widgets::{
    combobox, dropdown, menu_button, number_field, rich_text_field, row, text_field_bound,
};
use openapp_widgets_testkit::on_main;

const WIN: Size = Size {
    width: 600.0,
    height: 300.0,
};

/// The label every trigger carries — ascenders AND descenders, so its ink is
/// the tallest a Latin label paints (its glyph count is the paint-record key).
const LABEL: &str = "Typography";

type Ctor = fn() -> Box<dyn Widget>;

/// The six closed fields, by the short type name their laid-out box is found
/// under.
fn roster() -> Vec<(&'static str, Ctor)> {
    vec![
        ("TextField", || {
            Box::new(text_field_bound(Signal::new(LABEL.to_owned())).build())
        }),
        ("RichTextField", || {
            Box::new(rich_text_field(StyledString::with_text(LABEL, RichStyle::plain())).build())
        }),
        ("NumberField", || {
            Box::new(number_field(Signal::new(Some(1.0f64))))
        }),
        ("Dropdown", || {
            Box::new(dropdown(Signal::new(0u32)).options(vec![(0, LABEL.into())]))
        }),
        ("Combobox", || {
            Box::new(combobox::<String>(Signal::new(LABEL.to_owned())))
        }),
        ("MenuButton", || {
            Box::new(menu_button(MenuDef::new(LABEL, vec![MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.typography.one_closed_field_row.rs:52", openapp_signals::Event::new())])))
        }),
    ]
}

/// A theme whose Body step — the size every closed field's label takes — is
/// `body`.
fn theme_at(body: f32) -> Theme {
    let mut theme = Theme::light();
    theme.type_scale.body = body;
    theme
}

thread_local! {
    static CASE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The laid-out box of the first widget under `root` whose short type name is
/// `segment`.
fn box_of(
    rt: &Runtime,
    segment: &str,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let bounds: std::collections::HashMap<WidgetId, _> =
        rt.bounds_snapshot_for_test().into_iter().collect();
    let arena = rt.arena();
    let mut stack = vec![rt.root()?];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        let short = w.type_name().rsplit("::").next().unwrap_or(w.type_name());
        if short.split('<').next().unwrap_or(short) == segment {
            return bounds.get(&id).copied();
        }
        let mut kids = Vec::new();
        w.children(&mut kids);
        stack.extend(kids.into_iter().rev());
    }
    None
}

/// The height `ty` (roster entry `index`) lays out at in a top-aligned row
/// (the parent gives no height) under a Body step of `body`.
fn row_height_of(index: usize, ty: &str, body: f32) -> f32 {
    CASE.with(|c| c.set(index));
    let build = || {
        let ctor = roster()[CASE.with(|c| c.get())].1;
        WidgetApp::root(row().align(AlignItems::Start).child(ctor()))
    };
    let app = WidgetApp::new(build).theme(Signal::new(theme_at(body)));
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
    let rt = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("main window runtime");
    box_of(rt, ty)
        .unwrap_or_else(|| panic!("{ty}: not laid out"))
        .size
        .height
}

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=behavioural; mechanism=one closed-field row — TextField, RichTextField, NumberField, Dropdown, Combobox and MenuButton lay out at the SAME height at the Small, Body and Title steps (equality, no literal), and the row grows from Body to Title (card w5-172, ruling Q1(i))
#[test]
fn every_closed_field_reports_one_row_at_every_step() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let scale = Theme::light().type_scale;
        let mut failures = Vec::new();
        let mut rows = Vec::new();
        for (step, body) in [
            ("Small", scale.small),
            ("Body", scale.body),
            ("Title", scale.title),
        ] {
            let heights: Vec<(&str, f32)> = roster()
                .iter()
                .enumerate()
                .map(|(i, (ty, _))| (*ty, row_height_of(i, ty, body)))
                .collect();
            let (first_ty, first) = heights[0];
            for (ty, h) in &heights[1..] {
                if (h - first).abs() > 0.01 {
                    failures.push(format!(
                        "{step} ({body}px): {ty} lays out at {h}, {first_ty} at {first}"
                    ));
                }
            }
            rows.push((step, first));
        }
        assert!(
            failures.is_empty(),
            "[w5-172] the closed fields do not share one row\n{}\nrows: {rows:?}",
            failures.join("\n")
        );
        // Non-vacuity: the row is a function of the line, not a constant.
        let (body, title) = (rows[1].1, rows[2].1);
        assert!(
            title > body,
            "[w5-172] the Title row ({title}) must outgrow the Body row ({body})"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D3 × L2; kind=behavioural; mechanism=a Heading-sized trigger label's INK (ascenders and descenders) lies inside its trigger's laid-out band — Dropdown, Combobox and MenuButton (card w5-172; a guard: green before the card as well, see the module doc)
#[test]
fn a_heading_sized_trigger_label_lies_inside_its_trigger() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let heading = Theme::light().type_scale.heading;
        let mut failures = Vec::new();
        for (ty, ctor) in roster() {
            if !matches!(ty, "Dropdown" | "Combobox" | "MenuButton") {
                continue;
            }
            let mut rt = Runtime::new(WindowId::MAIN);
            let root = rt.scope_run(|| row().align(AlignItems::Start).child(ctor()));
            let (root, _) = rt.insert_dyn_scoped(Box::new(root));
            rt.set_root(root);
            let theme = Signal::new(theme_at(heading));
            rt.subscribe_theme(theme.clone());
            SignalRuntime::flush();
            let mut painter = MockPainter::default();
            for _ in 0..3 {
                rt.tick(&[], WIN, &mut painter);
            }
            let band = box_of(&rt, ty).unwrap_or_else(|| panic!("{ty}: not laid out"));
            let Some(label) = painter
                .paragraph_records
                .iter()
                .find(|p| p.glyph_count == LABEL.len() as u32)
            else {
                failures.push(format!("{ty}: its {LABEL:?} label was not painted"));
                continue;
            };
            let top = label.origin.y + label.ink_bounds.origin.y;
            let bottom = top + label.ink_bounds.size.height;
            let (band_top, band_bottom) = (band.origin.y, band.origin.y + band.size.height);
            if top < band_top - 0.5 || bottom > band_bottom + 0.5 {
                failures.push(format!(
                    "{ty}: its {heading}px label ink spans {top:.1}..{bottom:.1}, outside its trigger band {band_top:.1}..{band_bottom:.1}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "[w5-172] a trigger label outgrows its trigger\n{}",
            failures.join("\n")
        );
    });
}
