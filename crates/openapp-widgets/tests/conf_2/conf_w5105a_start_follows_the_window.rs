//! **Every text a widget places starts where the window starts** (card
//! `w5-105a`, pair 2b — the roster sweep).
//!
//! Under a right-to-left window the text a widget paints lies where it lay
//! under a left-to-right window, mirrored: a label that starts at the left
//! edge under Ltr starts at the right edge under Rtl; a centred label stays
//! centred. ONE resolution of "start" against the window's direction serves
//! every widget.
//!
//! The oracle: each widget is the window's root at a fixed width, painted into
//! a recording painter under Ltr and under Rtl, with a Latin, an Arabic and a
//! neutral label. The set of painted paragraph boxes (x, width) under Rtl is
//! the Ltr set mirrored about the window (x ↦ W − x − w), within a pixel.
//!
//! What "start" is, per kind of text (the owner's ruling):
//! - a LABEL (every widget's text, `Text`) and a SINGLE-LINE FIELD
//!   (TextField, RichTextField, the pickers' triggers): the window's start,
//!   whatever the content;
//! - a MULTI-LINE EDITOR (TextArea, RichTextArea, RichDocArea): a paragraph
//!   with a strong character starts at its OWN start (a document's paragraph
//!   carries its direction); one with none — empty, digits, punctuation — at
//!   the window's (where an empty editor's caret starts).
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![deny(unsafe_code)]

use crate::native_paint_recorder;
use openapp_geo::{LayoutDirection, Size};
#[path = "../style_support/findbar_fixture.rs"]
mod findbar_fixture;
#[path = "../support/toast_fixture.rs"]
mod toast_fixture;
use crate::mounted_tooltip_fixture;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{Sizable as _, Widget, WidgetApp};

use openapp_widgets_testkit::on_main;

const W: f32 = 400.0;

type Build = fn(&'static str) -> Box<dyn Widget>;

/// A one-column table whose header and single cell carry the label.
#[derive(Clone)]
struct LabelTable {
    label: &'static str,
    columns: std::rc::Rc<Vec<openapp_model::ColumnSpec<u8>>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}
impl LabelTable {
    fn new(label: &'static str) -> Self {
        Self {
            label,
            columns: std::rc::Rc::new(vec![openapp_model::ColumnSpec::new(
                0u8,
                label,
                openapp_model::ColumnWidth::Fixed(W),
            )]),
            notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
        }
    }
}
impl openapp_model::TableModel for LabelTable {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        1
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: u8) -> Option<String> {
        (row == 0).then(|| self.label.to_owned())
    }
}

impl openapp_model::ModelPublisher for LabelTable {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

/// A tree whose root has two children labelled `l`.
fn labelled_tree(l: &str) -> openapp_model::MapTreeModel<u64, String> {
    let mut m = openapp_model::MapTreeModel::<u64, String>::new(0, l.to_owned());
    m.insert_child(0, 1, l.to_owned()).unwrap();
    m.insert_child(0, 2, l.to_owned()).unwrap();
    m
}

/// (name, the src file that places its text, builder). Rows marked by a name
/// ending in "(value)" show a value of their own; the label is not theirs.
fn roster() -> Vec<(&'static str, &'static str, Build)> {
    vec![
        // Chart heat lane A: the title takes the label; the tick labels sit in
        // the mirrored gutter and under mirrored ticks.
        ("Chart", "chart/cartesian.rs", |l| {
            Box::new(
                openapp_widgets::Chart::from(
                    openapp_widgets::line_chart(vec![1.0, 3.0, 2.0]).title(l.to_owned()),
                )
                .width(W),
            )
        }),
        // Chart heat lane C: the legend (top, two series) names a series by the
        // label; its entries flow from the window's start.
        ("Chart legend", "chart/legend.rs", |l| {
            Box::new(
                openapp_widgets::Chart::from(
                    openapp_widgets::line_chart(vec![
                        (0.0, 1.0, 0u8),
                        (1.0, 3.0, 0),
                        (0.0, 2.0, 1),
                        (1.0, 2.5, 1),
                    ])
                    .x(|r: &(f64, f64, u8)| r.0)
                    .y(|r: &(f64, f64, u8)| r.1)
                    .series(move |r: &(f64, f64, u8)| if r.2 == 0 { l } else { "Q" }),
                )
                .width(W),
            )
        }),
        ("Chart state (value)", "chart/states.rs", |_| {
            Box::new(
                openapp_widgets::Chart::from(openapp_widgets::line_chart(Vec::<f64>::new()))
                    .width(W),
            )
        }),
        ("Button", "button.rs", |l| {
            Box::new(openapp_widgets::button(l.to_owned()).width(W))
        }),
        ("Checkbox", "checkbox.rs", |l| {
            Box::new(openapp_widgets::checkbox(l.to_owned(), Signal::new(false)).width(W))
        }),
        ("Switch", "switch.rs", |l| {
            Box::new(
                openapp_widgets::switch(Signal::new(false))
                    .label(l.to_owned())
                    .width(W),
            )
        }),
        ("Chip", "chip/chip_widget.rs", |l| {
            Box::new(openapp_widgets::chip(l.to_owned()).width(W))
        }),
        ("GroupBox", "group_box.rs", |l| {
            Box::new(openapp_widgets::group_box(l.to_owned()).width(W))
        }),
        ("DisclosureGroup", "disclosure_group.rs", |l| {
            Box::new(openapp_widgets::disclosure_group(l.to_owned(), Signal::new(false)).width(W))
        }),
        ("NotificationBanner", "notification_banner.rs", |l| {
            Box::new(openapp_widgets::notification_banner(l.to_owned()).width(W))
        }),
        ("RadioGroup", "radio.rs", |l| {
            Box::new(
                openapp_widgets::radio_group(Signal::new(0u8))
                    .option(0u8, l)
                    .option(1u8, l)
                    .width(W),
            )
        }),
        ("SegmentedControl", "segmented_control/mod.rs", |l| {
            Box::new(
                openapp_widgets::segmented_control(Signal::new(0u8))
                    .segment(0u8, l)
                    .segment(1u8, l)
                    .width(W),
            )
        }),
        ("Dropdown", "dropdown.rs", |l| {
            Box::new(
                openapp_widgets::dropdown(Signal::new(0u8))
                    .option(0u8, l)
                    .width(W),
            )
        }),
        ("Badge", "badge.rs", |l| {
            Box::new(openapp_widgets::Badge::label(l.to_owned()).width(W))
        }),
        ("Avatar", "avatar.rs", |l| {
            Box::new(openapp_widgets::avatar(l.to_owned()).width(W))
        }),
        ("TabPanel", "tab_panel.rs", |l| {
            Box::new(
                openapp_widgets::tab_panel(Signal::new(0u8))
                    .tab(0u8, l, openapp_widgets::Column::new())
                    .tab(1u8, l, openapp_widgets::Column::new())
                    .width(W),
            )
        }),
        ("Breadcrumb", "breadcrumb.rs", |l| {
            Box::new(
                openapp_widgets::breadcrumb(Signal::new(vec![l, l]), |s| s.to_string()).width(W),
            )
        }),
        // Card `w7-01b1`: the step header paints the active page's title.
        ("Wizard", "wizard.rs", |l| {
            Box::new(
                openapp_widgets::wizard(Signal::new(0usize))
                    .page(openapp_widgets::WizardPage::new(
                        l.to_owned(),
                        openapp_widgets::spacer(),
                    ))
                    .width(W),
            )
        }),
        ("MenuButton", "menu_button.rs", |l| {
            Box::new(
                openapp_widgets::menu_button(openapp_platform_services::MenuDef::new(
                    l,
                    vec![openapp_platform_services::MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.conf_2.conf_w5105a_start_follows_the_window.rs:135", openapp_signals::Event::new())],
                ))
                .width(W),
            )
        }),
        ("ColumnView", "column_view.rs", |l| {
            Box::new(
                openapp_widgets::column_view(labelled_tree(l), openapp_widgets::TreeCell::display)
                    .width(W),
            )
        }),
        ("Tree", "tree/widget.rs", |l| {
            Box::new(
                openapp_widgets::tree(labelled_tree(l), openapp_widgets::TreeCell::display)
                    .width(W),
            )
        }),
        // The header is the table's own text. A cell is its template's widget
        // (a `Text` cell follows the Text rule, read by the ink leg: a Text
        // paints its paragraph at its box origin and aligns inside, so a box
        // records nothing of its alignment) — the cells here paint no text.
        ("TableView (header)", "table_view.rs", |l| {
            Box::new(
                openapp_widgets::table_view(LabelTable::new(l))
                    .cell_template(|_, _, _: &String| openapp_widgets::Column::new())
                    .width(W),
            )
        }),
        ("DatePicker (value)", "date_picker.rs", |_| {
            Box::new(
                openapp_widgets::date_picker(Signal::new(Some(
                    openapp_widgets::CalendarDate::from_ymd(2026, 3, 4),
                )))
                .width(W),
            )
        }),
        ("NumberField (value)", "number/mod.rs", |_| {
            Box::new(openapp_widgets::number_field(Signal::new(Some(1234i64))).width(W))
        }),
        // COMPOSITE: the time's segments are ONE text ordered by UAX-9 in the
        // window's base — "2:05 PM" in a right-to-left window stands "PM 2:05"
        // (the number on the right, its digits left-to-right), not item-mirrored.
        // Its order is pinned by w5-116 / w5-122's right-to-left legs; the sweep
        // checks only that it paints.
        ("TimePicker (value, composite)", "time_picker.rs", |_| {
            Box::new(
                openapp_widgets::time_picker(Signal::new(openapp_widgets::Time::from_hms(
                    14, 5, 0,
                )))
                .width(W),
            )
        }),
        ("CalendarView (value)", "calendar_view.rs", |_| {
            Box::new(
                openapp_widgets::calendar_view(Signal::new(
                    openapp_widgets::CalendarDate::from_ymd(2026, 3, 4),
                ))
                .width(W),
            )
        }),
        ("Menu", "menu_widget.rs", |l| {
            Box::new(
                openapp_widgets::menu(vec![
                    openapp_platform_services::MenuItem::item(l, None, "u48.fixture.crates.openapp-widgets.tests.conf_2.conf_w5105a_start_follows_the_window.rs:177", openapp_signals::Event::new()),
                    openapp_platform_services::MenuItem::item(l, None, "u48.fixture.crates.openapp-widgets.tests.conf_2.conf_w5105a_start_follows_the_window.rs:178", openapp_signals::Event::new()),
                ])
                .width(W),
            )
        }),
        // The combobox's popup rows (its field is an editor: the editors' leg).
        ("ComboboxBody (popup rows)", "combobox.rs", |l| {
            Box::new(openapp_widgets::ComboboxBody::<String>::new_for_test(
                vec![l.to_owned(), l.to_owned()],
                10,
            ))
        }),
        ("SheetView", "sheet_view.rs", |l| {
            let model = openapp_model::SparseGridModel::new();
            model.set_cell(
                openapp_model::CellAddr::new(0, 0),
                openapp_model::CellContent::Value(openapp_model::CellValue::Text(l.to_owned())),
            );
            Box::new(openapp_widgets::sheet_view(model).width(W))
        }),
        ("SheetView overflow", "sheet_view/sheet_overflow.rs", |l| {
            let model = openapp_model::SparseGridModel::new();
            model.set_cell(
                openapp_model::CellAddr::new(0, 0),
                openapp_model::CellContent::Value(openapp_model::CellValue::Text(l.to_owned())),
            );
            Box::new(openapp_widgets::sheet_view(model).width(W))
        }),
        ("CommandPalette", "command_palette.rs", |l| {
            Box::new(
                // Give the controller's detached popup a real receiving host, as
                // the mounted API does.
                openapp_widgets::container().width(W).height(200.0).body(
                    openapp_widgets::command_palette::<String>(Signal::new(true))
                        .items(Signal::new(vec![l.to_owned(), l.to_owned()])),
                ),
            )
        }),
        ("ColorWell (glyph)", "color_picker.rs", |l| {
            Box::new(
                openapp_widgets::color_well(Signal::new(None))
                    .glyph(l)
                    .width(W),
            )
        }),
        ("Slider (value)", "slider.rs", |_| {
            Box::new(
                openapp_widgets::slider(Signal::new(0.5f32))
                    .show_value(true)
                    .width(W),
            )
        }),
        // Chart heat lane B: one slice, so its one label sits centred under the
        // disc; the legend (lane C's own row) is hidden so the slice label is
        // what this row reads.
        ("PieChart (slice label)", "chart/pie.rs", |l| {
            let pie = openapp_widgets::Chart::from(openapp_widgets::pie_chart(vec![(l, 1.0)]));
            Box::new(
                pie.legend(openapp_widgets::LegendPlacement::Hidden)
                    .width(W)
                    .height(W),
            )
        }),
    ]
}

/// The paragraph boxes (x, width) the root paints in a window of `dir`.
fn boxes(build: Build, label: &'static str, dir: LayoutDirection) -> Vec<(f32, f32)> {
    let app = WidgetApp::new(move || WidgetApp::root(build(label)));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: W,
            height: 200.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    // Mount in the OTHER direction, then switch: a direction change repaints
    // the whole (mounted) window, which the recording painter takes.
    let other = if dir.is_rtl() {
        LayoutDirection::Ltr
    } else {
        LayoutDirection::Rtl
    };
    let window = h.app().primary_window();
    h.app_mut().set_layout_direction(window, other);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    h.app_mut().set_layout_direction(window, dir);
    // Finish the real popup/layout/focus frame before observing its drawing.
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let rt = h
        .app_mut()
        .runtime_mut(window)
        .expect("receiving window runtime");
    rt.layout(Size {
        width: W,
        height: 200.0,
    });
    if !rt
        .find(openapp_platform::query::Query::type_name("CommandPalette"))
        .is_empty()
    {
        assert_eq!(
            rt.popup_stack_depth(),
            1,
            "actual palette body must be installed"
        );
    }
    assert!(
        rt.mark_root_paint_dirty_window_scoped(),
        "capture needs an actual full owner frame"
    );
    let mut painter = native_paint_recorder::NativePaintRecorder::new();
    rt.paint(&mut painter);
    let mut out: Vec<(f32, f32)> = painter
        .paragraph_rectangles
        .iter()
        .map(|rect| (rect.origin.x, rect.size.width))
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Whether every Ltr box has its own Rtl box at its mirror (x ↦ W − x − w;
/// within 3 px — a pixel-snapping widget rounds each side, and a glyph centred
/// optically in a cell carries its ink offset to both sides of the mirror:
/// measured up to 2.6 px, the calendar's day digits; a misplaced text is tens
/// of pixels off, measured 290–300 px for the fixed-left labels), or — a box
/// centred in the window,
/// whose optical centring is not a direction — at the same place.
fn mirrors(ltr: &[(f32, f32)], rtl: &[(f32, f32)]) -> bool {
    mirrors_about(ltr, rtl, W)
}

/// [`mirrors`] about a vertical axis at `span / 2` (the window's, or a card's
/// that is wider than the window and centred elsewhere).
fn mirrors_about(ltr: &[(f32, f32)], rtl: &[(f32, f32)], span: f32) -> bool {
    if ltr.len() != rtl.len() {
        return false;
    }
    let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() <= 3.0 && (a.1 - b.1).abs() <= 1.0;
    let mut used = vec![false; rtl.len()];
    ltr.iter().all(|&l| {
        let mirror = (span - l.0 - l.1, l.1);
        let centred = (l.0 + l.1 / 2.0 - span / 2.0).abs() <= 2.0;
        let hit = rtl
            .iter()
            .enumerate()
            .find(|&(i, &r)| !used[i] && (near(mirror, r) || (centred && near(l, r))));
        hit.map(|(i, _)| used[i] = true).is_some()
    })
}

/// Every presenter uses its actual owner; the native recorder observes the
/// backend transforms.
type Direct = fn(&'static str, LayoutDirection) -> Vec<(f32, f32)>;

fn record(paint: impl FnOnce(&mut dyn openapp_paint::Painter)) -> Vec<(f32, f32)> {
    let mut painter = native_paint_recorder::NativePaintRecorder::new();
    paint(&mut painter);
    let mut out: Vec<_> = painter
        .paragraph_rectangles
        .iter()
        .map(|rect| (rect.origin.x, rect.size.width))
        .collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

fn viewport() -> openapp_geo::Rect {
    openapp_geo::Rect::new(0.0, 0.0, W, 200.0)
}

/// (name, the src file that places its text, owner-backed painter).
fn direct_rows() -> Vec<(&'static str, &'static str, Direct)> {
    vec![
        ("FindBar", "find_bar.rs", |l, dir| {
            openapp_widgets::install_bundled_widget_catalog();
            let bar = findbar_fixture::FindBarFixture::new(
                openapp_widgets::find_bar().query(l).build(),
                openapp_geo::space::Rect::new(0.0, 0.0, W, 200.0),
            );
            bar.install_match_snapshot_for_test((0..7).map(|i| i * 4..i * 4 + 3).collect());
            record(|painter| bar.paint_in_direction(painter, &openapp_style::Theme::light(), dir))
        }),
        ("MenuBar strip", "menu_bar.rs", |l, dir| {
            let def = openapp_platform_services::MenuDef::new(
                "App",
                vec![
                    openapp_platform_services::MenuItem::item(l, None, "u48.fixture.crates.openapp-widgets.tests.conf_2.conf_w5105a_start_follows_the_window.rs:297", openapp_signals::Event::new()),
                    openapp_platform_services::MenuItem::item(l, None, "u48.fixture.crates.openapp-widgets.tests.conf_2.conf_w5105a_start_follows_the_window.rs:298", openapp_signals::Event::new()),
                ],
            );
            // The real per-window factory owns the strip; observe its ordinary
            // arena paint in the same receiving direction as every other row.
            let app = WidgetApp::new(|| WidgetApp::root(openapp_widgets::container()))
                .menu_bar_presentation(openapp_widget::MenuBarPresentation::Custom(
                    openapp_widget::MenuBarFactory::new(|_, _| {
                        Box::new(openapp_widgets::MenuBar::auto())
                    }),
                ))
                .with_menu_bar(def);
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: W,
                height: 200.0,
            })
            .unpainted()
            .install(app);
            h.app_mut().set_layout_direction(WindowId::MAIN, dir);
            h.tick_until_idle();
            let result = record(|painter| {
                let rt = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
                assert!(rt.mark_root_paint_dirty_window_scoped());
                rt.paint(painter);
            });
            openapp_platform_services::menu::registry::clear_menu_bar(WindowId::MAIN);
            result
        }),
        ("Toast", "toast.rs", |l, dir| {
            let _clock = openapp_platform::clock_scope::ClockOwner::new();
            let queue = openapp_widgets::ToastQueue::new();
            queue.push(openapp_widgets::Toast::message(l));
            let mut fixture =
                toast_fixture::ToastFixture::new(queue, viewport(), &openapp_style::Theme::light());
            fixture.direction(dir);
            fixture.frame();
            fixture.advance_animation(std::time::Duration::from_secs(1));
            record(|painter| fixture.draw(painter))
        }),
        ("Tooltip", "tooltip.rs", |l, dir| {
            let mut fixture = mounted_tooltip_fixture::MountedTooltipFixture::new(
                viewport().size,
                std::time::Duration::ZERO,
                vec![(openapp_geo::space::Rect::new(0.0, 0.0, W, 30.0), l)],
            );
            let window = fixture.app.primary_window();
            fixture.app.set_layout_direction(window, dir);
            fixture.hover(Some(openapp_geo::Point::new(W * 0.5, 15.0)));
            fixture.advance(openapp_platform::clock::now());
            fixture.runtime().layout(viewport().size);
            record(|painter| fixture.runtime().paint(painter))
        }),
    ]
}

const LABELS: [(&str, &str); 3] = [
    ("Latin", "Save changes"),
    ("Arabic", "حفظ التغييرات"),
    ("neutral", "1 \u{2013} 2"),
];

/// The two sweeps measure a rule the font must not decide — the ink columns in
/// a right-to-left window are the left-to-right ones mirrored — so they shape
/// over the host fonts, not ldev-04's bundled faces (origin/main, 2026-10-02):
/// under the bundled Noto a neutral "1 – 2" reorders to "2 – 1" with a
/// different side bearing on the "1" (TextField / RichTextField miss the 2 px
/// band by 1 px) and CalendarView's digit boxes drift the same way — the
/// font's metrics, not the start rule. Coordinator's cross-platform ruling:
/// this hatch only where the witness measures direction / mirroring.
#[allow(unsafe_code)]
fn on_the_host_fonts() {
    // SAFETY: nextest is process-per-test — no concurrent env readers, and the
    // variable cannot leak into a sibling test (main's documented escape hatch,
    // openapp-text conf_bundled_test_font_metrics). Set before the first layout.
    unsafe { std::env::set_var("OPENAPP_TEST_FONT", "system") };
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=roster sweep — every widget that places text paints, in a right-to-left window, the paragraph boxes it paints in a left-to-right window mirrored about the window, for a Latin, an Arabic and a neutral label
#[test]
fn every_placed_text_starts_where_the_window_starts() {
    on_the_host_fonts();
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let mut table = Vec::new();
        let mut failures = Vec::new();
        for (name, _file, build) in roster() {
            for (kind, label) in LABELS {
                let ltr = boxes(build, label, LayoutDirection::Ltr);
                let rtl = boxes(build, label, LayoutDirection::Rtl);
                let mut mirrored: Vec<(f32, f32)> =
                    ltr.iter().map(|&(x, w)| (W - x - w, w)).collect();
                mirrored.sort_by(|a, b| a.0.total_cmp(&b.0));
                let composite = name.contains("composite");
                // The palette's real detached root belongs to this same
                // 400px native window.
                let span = W;
                let ok = !ltr.is_empty()
                    && !rtl.is_empty()
                    && (composite || mirrors_about(&ltr, &rtl, span));
                table.push(format!(
                    "{name:<20} {kind:<8} {}",
                    if ok { "mirrors" } else { "DOES NOT MIRROR" }
                ));
                if !ok {
                    failures.push(format!("{name} ({kind}): Ltr boxes {ltr:?}, mirrored {mirrored:?}, Rtl boxes {rtl:?}"));
                }
            }
        }
        for (name, _file, paint) in direct_rows() {
            for (kind, label) in LABELS {
                let ltr = paint(label, LayoutDirection::Ltr);
                let rtl = paint(label, LayoutDirection::Rtl);
                let ok = !ltr.is_empty() && mirrors(&ltr, &rtl);
                table.push(format!(
                    "{name:<20} {kind:<8} {}",
                    if ok { "mirrors" } else { "DOES NOT MIRROR" }
                ));
                if !ok {
                    failures.push(format!(
                        "{name} ({kind}): Ltr boxes {ltr:?}, Rtl boxes {rtl:?}"
                    ));
                }
            }
        }
        eprintln!("[w5-105a sweep]\n{}", table.join("\n"));
        assert!(
            failures.is_empty(),
            "[w5-105a start]\n{}",
            failures.join("\n")
        );
    });
}

// ── Text and the editors: the ink itself ─────────────────────────────────────
//
// `Text` lays its paragraph out at its box width and aligns inside it; a
// single-line editor offsets its line inside the field. Neither paints a box
// the recording painter could mirror, so these legs read the INK: the columns
// where the frame with the text differs from the frame without it.

type Frame = fn(&'static str) -> Box<dyn Widget>;

/// The frame of `build(content)` in a window of `dir`; `focused` clicks into
/// it first (an editor then paints its caret).
fn frame_rgba_focused(
    build: Frame,
    content: &'static str,
    dir: LayoutDirection,
    focused: bool,
) -> Vec<u8> {
    frame_and_caret(build, content, dir, focused).0
}

thread_local! {
    /// The caret a row's editor REPORTS (its handle's `caret_rect`, widget-local
    /// — the editor is the window's root, at the origin), registered by the row's
    /// builder; `None` for a row that registers none.
    static REPORTED_CARET: std::cell::RefCell<Option<openapp_signals::ReadSignal<Option<openapp_geo::space::Rect<openapp_geo::space::Content>>>>> =
        const { std::cell::RefCell::new(None) };
}

/// [`frame_rgba_focused`] and the caret bar the editor reports painting in it.
fn frame_and_caret(
    build: Frame,
    content: &'static str,
    dir: LayoutDirection,
    focused: bool,
) -> (
    Vec<u8>,
    Option<openapp_geo::space::Rect<openapp_geo::space::Content>>,
) {
    let (rgba, caret, _) = frame_with_field_paint(build, content, dir, focused, false);
    (rgba, caret)
}

fn frame_with_field_paint(
    build: Frame,
    content: &'static str,
    dir: LayoutDirection,
    focused: bool,
    observe_field: bool,
) -> (
    Vec<u8>,
    Option<openapp_geo::space::Rect<openapp_geo::space::Content>>,
    Option<FieldPaint>,
) {
    REPORTED_CARET.with(|c| *c.borrow_mut() = None);
    let app = WidgetApp::new(move || WidgetApp::root(build(content)))
        .theme(Signal::new(openapp_style::Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: W,
            height: 80.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, dir);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    if focused {
        // A click into the (empty) editor focuses it; its caret goes to the
        // only place it can — the start.
        let pos = openapp_geo::Point::new(W / 2.0, 14.0);
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        let _ = h.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
            }
            .build(),
        );
    }
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let caret = REPORTED_CARET.with(|c| c.borrow().as_ref().and_then(|s| s.peek()));
    let rgba = h.framebuffer_rgba();
    let paint = observe_field.then(|| {
        let window = h.app().primary_window();
        let runtime = h.app_mut().runtime_mut(window).expect("receiving runtime");
        let root = runtime.root().expect("the actual field root");
        assert!(
            runtime.mark_root_paint_dirty_window_scoped(),
            "observe a full owned field paint"
        );
        let mut recorder = native_paint_recorder::NativePaintRecorder::new();
        runtime.paint(&mut recorder);
        assert_eq!(
            recorder.paragraph_rectangles.len(),
            1,
            "each single-line Field row paints exactly one paragraph"
        );
        assert_eq!(
            recorder.paragraph_owners,
            [Some(root)],
            "the paragraph belongs to this actual mounted field"
        );
        assert_eq!(
            recorder.logical().paragraph_records[0].glyph_count as usize,
            content.chars().count(),
            "the mounted field paints the entire label"
        );
        FieldPaint {
            advance: recorder.paragraph_rectangles[0],
            ink: recorder.paragraph_ink_rectangles[0],
            clip: recorder.paragraph_clips[0],
            replay_rgba: recorder.paragraph_rasters[0].pixels(
                Size {
                    width: W,
                    height: 80.0,
                },
                true,
            ),
        }
    });
    (rgba, caret, paint)
}

/// The columns (min, max) where frame `a` differs from frame `b`.
fn diff_span(a: &[u8], b: &[u8]) -> Option<(usize, usize)> {
    let w = W as usize;
    let mut span: Option<(usize, usize)> = None;
    for (i, (pa, pb)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if pa.iter().zip(pb).take(3).any(|(x, y)| x.abs_diff(*y) > 40) {
            let x = i % w;
            span = Some(span.map_or((x, x), |(l, r)| (l.min(x), r.max(x))));
        }
    }
    span
}

/// The columns (min, max) where `a` is DARKER than `b` — the ink `a` adds over
/// `b` on a light page — leaving out the pixels `skip` covers (grown by half a
/// pixel for the bar's anti-aliased edge).
fn added_span_outside(
    a: &[u8],
    b: &[u8],
    skip: &[openapp_geo::space::Rect<openapp_geo::space::Content>],
) -> Option<(usize, usize)> {
    let w = W as usize;
    let mut span: Option<(usize, usize)> = None;
    for (i, (pa, pb)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        let (px, py) = ((i % w) as f32, (i / w) as f32);
        let skipped = skip.iter().any(|r| {
            px + 1.0 > r.origin.x - 0.5
                && px < r.origin.x + r.size.width + 0.5
                && py + 1.0 > r.origin.y - 0.5
                && py < r.origin.y + r.size.height + 0.5
        });
        if !skipped
            && pa
                .iter()
                .zip(pb)
                .take(3)
                .any(|(x, y)| u16::from(*x) + 40 < u16::from(*y))
        {
            let x = i % w;
            span = Some(span.map_or((x, x), |(l, r)| (l.min(x), r.max(x))));
        }
    }
    span
}

/// The columns (min, max) of the ink the frame of `content` adds over the
/// frame of `empty` — the text's ink.
///
/// A document editor paints its caret at the paragraph's start; with a strong
/// character that start is the paragraph's own, with none (the empty
/// reference) the window's — so in a right-to-left window the EMPTY frame's
/// caret stands on the right, the Latin frame's on the left, and a two-sided
/// diff would count both carets as the text. The caret's place has its own
/// leg (`an_empty_editors_caret_starts_where_the_window_starts`); this leg
/// reads the text.
///
/// A row whose editor reports its caret through its handle (RichDocArea) has
/// the bar taken out of BOTH frames, so this leg reads the text alone. The
/// caret's own place in a
/// right-to-left run is card w5-141 (finding F2: `caret_rect` stands on a
/// character's LEFT edge whatever the run's direction).
fn ink_span(
    build: Frame,
    content: &'static str,
    empty: &'static str,
    dir: LayoutDirection,
) -> Option<(usize, usize)> {
    let (text, text_caret) = frame_and_caret(build, content, dir, false);
    let (bare, bare_caret) = frame_and_caret(build, empty, dir, false);
    let skip: Vec<openapp_geo::space::Rect<openapp_geo::space::Content>> =
        text_caret.into_iter().chain(bare_caret).collect();
    added_span_outside(&text, &bare, &skip)
}

/// A single-line field's actual receiving paint, retained beside its original
/// framebuffer. Advance placement and glyph bearings are separate quantities.
#[derive(Clone, Debug)]
struct FieldPaint {
    advance: openapp_geo::space::Rect<openapp_geo::space::Window>,
    ink: openapp_geo::space::Rect<openapp_geo::space::Window>,
    clip: Option<openapp_geo::space::Rect<openapp_geo::space::Window>>,
    replay_rgba: Vec<u8>,
}

#[derive(Clone, Debug)]
struct FieldObservation {
    paint: FieldPaint,
    raster_span: Option<(usize, usize)>,
    replay_span: Option<(usize, usize)>,
}

fn field_observation(
    build: Frame,
    content: &'static str,
    empty: &'static str,
    dir: LayoutDirection,
) -> FieldObservation {
    let (text, _, paint) = frame_with_field_paint(build, content, dir, false, true);
    let paint = paint.expect("a field observation retains its actual paragraph");
    let bare = frame_and_caret(build, empty, dir, false).0;
    assert_eq!(text.len(), bare.len());
    assert_eq!(paint.replay_rgba.len(), bare.len());
    // Replay exactly the paragraph resource received by this runtime, including
    // its actual transform and clip, over the independently rendered bare field.
    // ParagraphRaster returns premultiplied RGBA on a transparent canvas.
    let mut replay = bare.clone();
    for ((out, base), glyph) in replay
        .chunks_exact_mut(4)
        .zip(bare.chunks_exact(4))
        .zip(paint.replay_rgba.chunks_exact(4))
    {
        let alpha = u16::from(glyph[3]);
        for channel in 0..3 {
            out[channel] = (u16::from(glyph[channel])
                + (u16::from(base[channel]) * (255 - alpha) + 127) / 255)
                .min(255) as u8;
        }
        out[3] = 255;
    }
    FieldObservation {
        raster_span: added_span_outside(&text, &bare, &[]),
        replay_span: added_span_outside(&replay, &bare, &[]),
        paint,
    }
}

/// Independent stock-fixture content edges. These rows have no style overrides:
/// TextField owns the stock frame border; RichTextField has its stock padding.
/// No production alignment helper or observed origin supplies this expectation.
fn field_start_inset(name: &str) -> f32 {
    let theme = openapp_style::Theme::light();
    let padding = openapp_style::defaults::field_padding(&theme.spacing).left;
    match name {
        "TextField (value)" | "TextField (placeholder, empty)" => {
            padding + openapp_style::stock_literals::TEXT_FIELD_BORDER_WIDTH
        }
        "RichTextField (value)" => padding,
        _ => panic!("a new Field row needs its declared fixture content edges: {name}"),
    }
}

fn field_starts_and_renders(
    observation: &FieldObservation,
    dir: LayoutDirection,
    inset: f32,
) -> Result<(), String> {
    let FieldPaint {
        advance, ink, clip, ..
    } = &observation.paint;
    let finite = [
        advance.origin.x,
        advance.origin.y,
        advance.size.width,
        advance.size.height,
        ink.origin.x,
        ink.origin.y,
        ink.size.width,
        ink.size.height,
    ]
    .into_iter()
    .all(f32::is_finite);
    if !finite
        || advance.size.width <= 0.0
        || advance.size.height <= 0.0
        || ink.size.width <= 0.0
        || ink.size.height <= 0.0
    {
        return Err(
            "the actual owned paragraph must have finite nonempty advance and glyph ink".into(),
        );
    }
    let caret = openapp_style::defaults::caret_width(&openapp_style::Theme::light());
    let expected_origin = if dir == LayoutDirection::Ltr {
        inset
    } else {
        W - inset - caret - advance.size.width
    };
    if (advance.origin.x - expected_origin).abs() > 1.0 {
        return Err(format!("advance starts at {}, expected window-start {expected_origin} (advance {}, inset {inset}, caret {caret})", advance.origin.x, advance.size.width));
    }
    let canvas = openapp_geo::space::Rect::new(0.0, 0.0, W, 80.0);
    let clip = clip.unwrap_or(canvas);
    let right = |r: openapp_geo::space::Rect<openapp_geo::space::Window>| r.origin.x + r.size.width;
    let bottom =
        |r: openapp_geo::space::Rect<openapp_geo::space::Window>| r.origin.y + r.size.height;
    if ![
        clip.origin.x,
        clip.origin.y,
        clip.size.width,
        clip.size.height,
    ]
    .into_iter()
    .all(f32::is_finite)
        || clip.size.width <= 0.0
        || clip.size.height <= 0.0
        || ink.origin.x < clip.origin.x - 0.01
        || ink.origin.y < clip.origin.y - 0.01
        || right(*ink) > right(clip) + 0.01
        || bottom(*ink) > bottom(clip) + 0.01
        || ink.origin.x < 0.0
        || ink.origin.y < 0.0
        || right(*ink) > W
        || bottom(*ink) > 80.0
    {
        return Err(format!("the fitting field's real glyph ink must survive its clip/canvas: ink {ink:?}, clip {clip:?}"));
    }
    match (observation.raster_span, observation.replay_span) {
        (Some((actual_left, actual_right)), Some((replay_left, replay_right))) => {
            // Preserve the existing two-pixel raster tolerance. Each direction
            // uses its own glyph bearings and muted/normal ink, rather than
            // treating bidi-reordered, unreflected glyphs as mirrored images.
            if actual_left.abs_diff(replay_left) > 2
                || actual_right.abs_diff(replay_right) > 2
                || (actual_left as f32 - ink.origin.x).abs() > 2.0
                || ((actual_right + 1) as f32 - right(*ink)).abs() > 2.0
            {
                return Err(format!("real raster {:?} differs from actual clipped paragraph replay {:?} or ink {ink:?}", observation.raster_span, observation.replay_span));
            }
        }
        _ => return Err(
            "both real framebuffer and clipped paragraph replay must contain visible added text"
                .into(),
        ),
    }
    Ok(())
}

fn field_oracle_rejects_mutants(good: &FieldObservation, inset: f32) {
    assert!(field_starts_and_renders(good, LayoutDirection::Ltr, inset).is_ok());
    let mut shifted = good.clone();
    shifted.paint.advance.origin.x += 8.0;
    shifted.paint.ink.origin.x += 8.0;
    shifted.raster_span = shifted
        .raster_span
        .map(|(left, right)| (left + 8, right + 8));
    shifted.replay_span = shifted
        .replay_span
        .map(|(left, right)| (left + 8, right + 8));
    // Geometry and both independent raster observations move coherently inside
    // the original full clip: only the external window-start anchor rejects it.
    assert!(
        field_starts_and_renders(&shifted, LayoutDirection::Ltr, inset).is_err(),
        "a misplaced actual paragraph must fail"
    );
    let mut unpainted = good.clone();
    unpainted.raster_span = None;
    assert!(
        field_starts_and_renders(&unpainted, LayoutDirection::Ltr, inset).is_err(),
        "recorded commands cannot replace physical rendering"
    );
    let mut no_glyphs = good.clone();
    no_glyphs.paint.ink.size.width = 0.0;
    assert!(
        field_starts_and_renders(&no_glyphs, LayoutDirection::Ltr, inset).is_err(),
        "an empty glyph observation must fail"
    );
    let mut no_replay = good.clone();
    no_replay.replay_span = None;
    assert!(
        field_starts_and_renders(&no_replay, LayoutDirection::Ltr, inset).is_err(),
        "an empty clipped resource must fail"
    );
    let mut clipped = good.clone();
    clipped.paint.clip = Some(openapp_geo::space::Rect::new(
        good.paint.ink.origin.x + good.paint.ink.size.width / 2.0,
        0.0,
        W / 2.0,
        80.0,
    ));
    assert!(
        field_starts_and_renders(&clipped, LayoutDirection::Ltr, inset).is_err(),
        "clipping away part of the actual glyphs must fail"
    );
}

/// What "start" is for a kind of text (the owner's ruling, card w5-105a).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// CodeArea::text_style explicitly pins TextLayoutDirection::Ltr: code columns
    /// stay left anchored, including empty/neutral lines, in either window.
    Code,
    /// A label: the window's start, whatever the content.
    Label,
    /// A single-line field (a control): the window's start, whatever the
    /// content.
    Field,
    /// A multi-line editor (a document): a paragraph with a strong character
    /// starts at ITS OWN start; one with none (empty, digits, punctuation) at
    /// the window's.
    Document,
}

/// (name, the src file that places its text, kind, builder, the empty content).
fn ink_rows() -> [(&'static str, &'static str, Kind, Frame, &'static str); 9] {
    [
        (
            "Text",
            "text.rs",
            Kind::Label,
            |c| Box::new(openapp_widgets::text(c.to_owned()).width(W)),
            "",
        ),
        (
            "CodeArea (value)",
            "code_area.rs",
            Kind::Code,
            |c| {
                Box::new(
                    openapp_widgets::code_area(openapp_text::EditHistory::new(
                        openapp_text::GapBuffer::from(c),
                    ))
                    .gutter(false)
                    .width(W),
                )
            },
            "",
        ),
        (
            "TextField (value)",
            "text_field.rs",
            Kind::Field,
            |c| {
                Box::new(
                    openapp_widgets::text_field(openapp_text::EditHistory::new(
                        openapp_text::GapBuffer::from(c.to_owned()),
                    ))
                    .build()
                    .width(W),
                )
            },
            "",
        ),
        (
            "TextField (placeholder, empty)",
            "text_field.rs",
            Kind::Field,
            |c| {
                Box::new(
                    openapp_widgets::text_field(openapp_text::EditHistory::new(
                        openapp_text::GapBuffer::new(),
                    ))
                    .placeholder(c.to_owned())
                    .build()
                    .width(W),
                )
            },
            "",
        ),
        (
            "RichTextField (value)",
            "rich_text_field.rs",
            Kind::Field,
            |c| {
                Box::new(
                    openapp_widgets::rich_text_field_bound(Signal::new(c.to_owned()))
                        .build()
                        .width(W),
                )
            },
            "",
        ),
        (
            "TextArea (value)",
            "text_area.rs",
            Kind::Document,
            |c| {
                Box::new(
                    openapp_widgets::text_area(openapp_text::EditHistory::new(
                        openapp_text::GapBuffer::from(c.to_owned()),
                    ))
                    .build()
                    .width(W),
                )
            },
            "",
        ),
        (
            "RichDocArea (value)",
            "rich_doc_area/paint.rs",
            Kind::Document,
            |c| {
                let mut m = openapp_text::RichDocModel::new();
                m.push_paragraph(c, openapp_text::RichStyle::plain());
                let area =
                    openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m));
                let caret = area.handle().caret_rect_signal();
                REPORTED_CARET.with(|c| *c.borrow_mut() = Some(caret));
                Box::new(area.width(W))
            },
            "",
        ),
        (
            "RichDocArea prepared content (value)",
            "rich_doc_area/content.rs",
            Kind::Document,
            |c| {
                let mut m = openapp_text::RichDocModel::new();
                m.push_paragraph(c, openapp_text::RichStyle::plain());
                let area =
                    openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m));
                let caret = area.handle().caret_rect_signal();
                REPORTED_CARET.with(|c| *c.borrow_mut() = Some(caret));
                Box::new(area.width(W))
            },
            "",
        ),
        (
            "RichTextArea (value)",
            "rich_text_area.rs",
            Kind::Document,
            |c| {
                Box::new(
                    openapp_widgets::rich_text_area_bound(Signal::new(c.to_owned()))
                        .build()
                        .width(W),
                )
            },
            "",
        ),
    ]
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=single-line value and placeholder advance starts at the window content edge with actual owned clipped glyph replay matching nonempty framebuffer ink; Code/Document/Label preserve their raster-direction legs, for every Latin/Arabic/neutral row (owner ruling Q2)
#[test]
fn text_and_the_editors_start_where_the_window_starts() {
    on_the_host_fonts();
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let rows = ink_rows();
        let mut table = Vec::new();
        let mut failures = Vec::new();
        let mut field_control = None;
        for (name, _file, rule, build, empty) in rows {
            for (kind, label) in LABELS {
                let (ltr, rtl, ok) = if rule == Kind::Field {
                    let left = field_observation(build, label, empty, LayoutDirection::Ltr);
                    let right = field_observation(build, label, empty, LayoutDirection::Rtl);
                    let inset = field_start_inset(name);
                    let left_result = field_starts_and_renders(&left, LayoutDirection::Ltr, inset);
                    let right_result =
                        field_starts_and_renders(&right, LayoutDirection::Rtl, inset);
                    if field_control.is_none() {
                        field_control = Some((left.clone(), inset));
                    }
                    if let Err(error) = &left_result {
                        failures.push(format!("{name} ({kind}, Ltr): {error}"));
                    }
                    if let Err(error) = &right_result {
                        failures.push(format!("{name} ({kind}, Rtl): {error}"));
                    }
                    (
                        left.raster_span,
                        right.raster_span,
                        left_result.is_ok() && right_result.is_ok(),
                    )
                } else {
                    let ltr = ink_span(build, label, empty, LayoutDirection::Ltr);
                    let rtl = ink_span(build, label, empty, LayoutDirection::Rtl);
                    // A document's strong paragraph keeps its own start; the
                    // Code/Document/Label legs retain their original raster oracle.
                    let keeps_own =
                        rule == Kind::Code || (rule == Kind::Document && label != "1 \u{2013} 2");
                    let ok = match (ltr, rtl) {
                        (Some((l0, l1)), Some((r0, r1))) if keeps_own => {
                            l0.abs_diff(r0) <= 2 && l1.abs_diff(r1) <= 2
                        }
                        (Some((l0, l1)), Some((r0, r1))) => {
                            let (m0, m1) = (W as usize - 1 - l1, W as usize - 1 - l0);
                            m0.abs_diff(r0) <= 2 && m1.abs_diff(r1) <= 2
                        }
                        _ => false,
                    };
                    (ltr, rtl, ok)
                };
                table.push(format!(
                    "{name:<32} {kind:<8} {:<16} Ltr {ltr:?}, Rtl {rtl:?}",
                    if ok { "mirrors" } else { "DOES NOT MIRROR" }
                ));
                if !ok {
                    failures.push(format!(
                        "{name} ({kind}): ink columns Ltr {ltr:?}, Rtl {rtl:?}"
                    ));
                }
            }
        }
        let (control, inset) =
            field_control.expect("the Field roster has a real rendering control");
        field_oracle_rejects_mutants(&control, inset);
        eprintln!("[w5-105a text sweep]\n{}", table.join("\n"));
        assert!(
            failures.is_empty(),
            "[w5-105a text start]\n{}",
            failures.join("\n")
        );
    });
}

/// Content that keeps its own orientation (`Widget::content_direction`), unlike
/// labels and prose paragraphs. Code editor lines have structural origins:
/// CodeArea::text_style pins the base to LTR even for Arabic or neutral
/// source; their embedded BiDi runs still shape normally. The number gutter is
/// hidden so the ink observation measures the source line alone;
/// misc_4::code_area_scaffold_shipgate independently checks the gutter ink. A
/// label inside a pan/zoom canvas stands at its scene position: the canvas is
/// physical, so the label keeps its place within the canvas while the canvas's
/// box follows the mirrored layout.
fn structural_code_rows() -> [(&'static str, &'static str, Frame); 2] {
    [
        ("CodeArea (source line)", "code_area.rs", |c| {
            Box::new(
                openapp_widgets::code_area(openapp_text::GapBuffer::from(c))
                    .gutter(false)
                    .width(W),
            )
        }),
        ("NodeGraph (node label)", "canvas_editor.rs", |c| {
            // Taller than the 80 px window: the canvas keeps room for the
            // label under the toolbar (the canvas cuts its scene at its box).
            Box::new(
                openapp_widgets::column().child(
                    openapp_widgets::NodeGraph::new(Signal::new(
                        openapp_widgets::GraphDocument::new(
                            vec![openapp_widgets::GraphNode::new(
                                openapp_widgets::GraphNodeId::new(1),
                                c,
                                0.,
                                0.,
                            )],
                            Vec::new(),
                            Vec::new(),
                        )
                        .revision(1),
                    ))
                    .expect("a one-node graph is a valid document")
                    .width(W)
                    .height(240.),
                ),
            )
        }),
    ]
}

/// The left edge of the region whose content keeps its own orientation in the
/// row's window (the widgets' own declaration), `None` when the row mounts
/// none.
fn content_region_start(build: Frame, content: &'static str, dir: LayoutDirection) -> Option<f32> {
    let app = WidgetApp::new(move || WidgetApp::root(build(content)))
        .theme(Signal::new(openapp_style::Theme::light()));
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = Size {
            width: W,
            height: 80.0,
        };
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    h.app_mut().set_layout_direction(WindowId::MAIN, dir);
    {
        let __w606_frame_count: u64 = 2;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    crate::style_support::roster::content_regions(&h)
        .first()
        .map(|region| region.origin.x)
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=content that keeps its own orientation (a code editor's source line, a label inside a pan/zoom canvas) keeps its origin within its content region under either window direction, observed as nonempty real-Skia ink for Latin, Arabic and neutral source
#[test]
fn code_editor_lines_keep_their_structural_origin_in_both_window_directions() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut failures = Vec::new();
        for (name, _file, build) in structural_code_rows() {
            for (kind, label) in LABELS {
                let ltr = ink_span(build, label, "", LayoutDirection::Ltr);
                let rtl = ink_span(build, label, "", LayoutDirection::Rtl);
                // Columns are read from the content region's own left edge:
                // the region's box may move with the mirrored layout, the
                // content inside it does not.
                let ltr_start = content_region_start(build, label, LayoutDirection::Ltr);
                let rtl_start = content_region_start(build, label, LayoutDirection::Rtl);
                let within =
                    |column: usize, start: Option<f32>| start.map(|start| column as f32 - start);
                let ok = match (ltr, rtl) {
                    (Some((l0, l1)), Some((r0, r1))) => {
                        match (
                            within(l0, ltr_start),
                            within(r0, rtl_start),
                            within(l1, ltr_start),
                            within(r1, rtl_start),
                        ) {
                            (Some(l0), Some(r0), Some(l1), Some(r1)) => {
                                (l0 - r0).abs() <= 2.0 && (l1 - r1).abs() <= 2.0
                            }
                            _ => false,
                        }
                    }
                    _ => false,
                };
                if !ok {
                    failures.push(format!(
                        "{name} ({kind}): structural ink columns Ltr {ltr:?} from {ltr_start:?}, Rtl {rtl:?} from {rtl_start:?}"
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "[code editor structural start]\n{}",
            failures.join("\n")
        );
    });
}

/// A shared editor painter counts only through a live edge from the actual
/// host's Renderable::paint and a real draw in the shared content function.
fn editor_draw_delegation(host: &str, host_type: &str, helper: &str) -> bool {
    use syn::visit::Visit;
    #[derive(Default)]
    struct Calls {
        delegate: bool,
        draw: bool,
    }
    impl<'ast> Visit<'ast> for Calls {
        fn visit_expr_call(&mut self, expression: &'ast syn::ExprCall) {
            if let syn::Expr::Path(path) = expression.func.as_ref() {
                self.delegate |= path
                    .path
                    .segments
                    .iter()
                    .map(|segment| segment.ident.to_string())
                    .collect::<Vec<_>>()
                    .join("::")
                    == "crate::editor::paint::paint_content";
            }
            syn::visit::visit_expr_call(self, expression);
        }
        fn visit_expr_method_call(&mut self, expression: &'ast syn::ExprMethodCall) {
            self.draw |= expression.method == "draw_paragraph"
                || expression.method == "draw_paragraph_cached";
            syn::visit::visit_expr_method_call(self, expression);
        }
    }
    let file = syn::parse_file(host).expect("valid host source");
    let mut host_calls = Calls::default();
    for item in file.items {
        let syn::Item::Impl(item) = item else {
            continue;
        };
        if !matches!(item.self_ty.as_ref(), syn::Type::Path(path) if path.path.segments.last().is_some_and(|segment| segment.ident == host_type))
            || item.trait_.as_ref().is_none_or(|(_, path, _)| {
                path.segments
                    .last()
                    .is_none_or(|segment| segment.ident != "Renderable")
            })
        {
            continue;
        }
        for member in item.items {
            if let syn::ImplItem::Fn(method) = member
                && method.sig.ident == "paint"
            {
                host_calls.visit_block(&method.block);
            }
        }
    }
    let mut helper_calls = Calls::default();
    for item in syn::parse_file(helper)
        .expect("valid shared painter source")
        .items
    {
        if let syn::Item::Fn(function) = item
            && function.sig.ident == "paint_content"
        {
            helper_calls.visit_block(&function.block);
        }
    }
    host_calls.delegate && helper_calls.draw
}

#[test]
fn editor_drawing_delegate_reader_rejects_decoys_and_missing_owner_draws() {
    let host = "impl Renderable for TextArea { fn paint(&self) { crate::editor::paint::paint_content(); } }";
    let helper = "fn paint_content() { ctx.painter.draw_paragraph_cached(); }";
    assert!(editor_draw_delegation(host, "TextArea", helper));
    for decoy in [
        "impl Other for TextArea { fn paint(&self) { crate::editor::paint::paint_content(); } }",
        "impl Renderable for Other { fn paint(&self) { crate::editor::paint::paint_content(); } }",
        "impl Renderable for TextArea { fn other(&self) { crate::editor::paint::paint_content(); } }",
        "impl Renderable for TextArea { fn paint(&self) { /* crate::editor::paint::paint_content(); */ } }",
        "impl Renderable for TextArea { fn paint(&self) { other::content(); } }",
    ] { assert!(!editor_draw_delegation(decoy, "TextArea", helper)); }
    assert!(!editor_draw_delegation(
        host,
        "TextArea",
        "fn paint_content() {} fn other() { ctx.painter.draw_paragraph_cached(); }"
    ));
    assert!(!editor_draw_delegation(
        host,
        "TextArea",
        r#"fn paint_content() { let _ = "draw_paragraph_cached()"; }"#
    ));
}

// SEAM-TEST-TAXONOMY: cell=D9 × L1; kind=source-arm; mechanism=the sweep is closed both ways — every openapp-widgets production file that draws a paragraph is on a row (root, direct or ink), and every row's file draws one
#[test]
fn the_sweep_covers_every_file_that_places_text() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut drawing = std::collections::BTreeSet::new();
    let mut cached_label_hosts = std::collections::BTreeSet::new();
    let mut stack = vec![src.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("read src").flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            if crate::rda_source::is_test_only_module(&path) {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("read source");
            let lines: Vec<&str> = text.lines().collect();
            let stop = (0..lines.len())
                .find(|&i| {
                    lines[i].trim() == "#[cfg(test)]"
                        && lines[i + 1..(i + 4).min(lines.len())]
                            .iter()
                            .any(|l| l.trim_start().starts_with("mod "))
                })
                .unwrap_or(lines.len());
            let lexed = xtask::walk::lex(&text).expect("source-presence input must lex");
            let code: String = lexed
                .without_comments()
                .lines()
                .take(stop)
                .collect::<Vec<_>>()
                .join("\n");
            // Whitespace-free, so a call reads the same whatever rustfmt's line split.
            let flat: String = code.split_whitespace().collect();
            let syntax = syn::parse_file(&text).expect("text-placement source must parse");
            let delegates_label = syntax
                .items
                .iter()
                .filter_map(|item| match item {
                    syn::Item::Struct(item) => Some(&item.fields),
                    _ => None,
                })
                .flatten()
                .any(|field| {
                    let syn::Type::Path(ty) = &field.ty else {
                        return false;
                    };
                    ty.path
                        .segments
                        .last()
                        .is_some_and(|segment| segment.ident == "LabelCache")
                        && field
                            .ident
                            .as_ref()
                            .is_some_and(|name| flat.contains(&format!(".{name}.paint(")))
                });
            if delegates_label {
                cached_label_hosts.insert(
                    path.strip_prefix(&src)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
            if flat.contains(".draw_paragraph(") || flat.contains(".draw_paragraph_cached(") {
                drawing.insert(
                    path.strip_prefix(&src)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
    }
    // LabelCache owns the actual draw, but every delegating widget retains its
    // rendering row. A new caller still needs a row; a new draw owner still
    // needs a witnessed delegation edge.
    drawing.extend(cached_label_hosts.iter().cloned());
    let mut covered = std::collections::BTreeSet::new();
    if !cached_label_hosts.is_empty() {
        assert!(
            drawing.contains("typography.rs"),
            "LabelCache's painter owner must remain in the census"
        );
        covered.insert("typography.rs".to_owned());
    }
    covered.extend(roster().into_iter().map(|(_, f, _)| f.to_owned()));
    covered.extend(direct_rows().into_iter().map(|(_, f, _)| f.to_owned()));
    covered.extend(ink_rows().into_iter().map(|(_, f, _, _, _)| f.to_owned()));
    // Keep all four runtime editor rows; project their verified content edge
    // to the physical drawing owner for the closed source census.
    let helper = std::fs::read_to_string(src.join("editor/paint.rs")).unwrap();
    for (file, host_type) in [
        ("text_field.rs", "TextField"),
        ("text_area.rs", "TextArea"),
        ("rich_text_field.rs", "RichTextField"),
        ("rich_text_area.rs", "RichTextArea"),
    ] {
        assert!(
            covered.contains(file),
            "delegating editor must retain its behavioral row: {file}"
        );
        assert!(
            editor_draw_delegation(
                &std::fs::read_to_string(src.join(file)).unwrap(),
                host_type,
                &helper
            ),
            "{file}: actual paint must reach the shared content drawing owner"
        );
        covered.insert("editor/paint.rs".to_owned());
        if !drawing.contains(file) {
            covered.remove(file);
        }
    }
    covered.extend(
        structural_code_rows()
            .into_iter()
            .map(|(_, f, _)| f.to_owned()),
    );
    let missing: Vec<_> = drawing.difference(&covered).collect();
    let stale: Vec<_> = covered.difference(&drawing).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "[w5-105a sweep roster] files that draw a paragraph with no row: {missing:?}; rows whose file draws none: {stale:?}"
    );
}

// SEAM-TEST-TAXONOMY: cell=D9 × L5; kind=behavioural; mechanism=an EMPTY editor, focused, paints its caret at the window's start — a single-line field (Q2) and a multi-line editor alike (an empty paragraph has no strong character): the caret's columns in a right-to-left window are the left-to-right ones mirrored
#[test]
fn an_empty_editors_caret_starts_where_the_window_starts() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut table = Vec::new();
        let mut failures = Vec::new();
        for (name, _file, kind, build, _) in ink_rows() {
            // w6-04a2b (G2): every editor paints its caret iff focused, empty or
            // not, so every editor row reads its caret as the focused frame's
            // difference from the unfocused one.
            // The placeholder row shows the placeholder "Search": the empty
            // field's caret stands at the EMPTY line's start, not at its
            // placeholder's (in a right-to-left window the Latin placeholder
            // starts on the right too, but its first letter is its LEFT end).
            if kind == Kind::Label {
                continue;
            }
            let content = if name.contains("placeholder") {
                "Search"
            } else {
                ""
            };
            let caret = |dir| {
                diff_span(
                    &frame_rgba_focused(build, content, dir, true),
                    &frame_rgba_focused(build, content, dir, false),
                )
            };
            let (ltr, rtl) = (caret(LayoutDirection::Ltr), caret(LayoutDirection::Rtl));
            let ok = match (ltr, rtl) {
                (Some((l0, l1)), Some((r0, r1))) if kind == Kind::Code => l0 == r0 && l1 == r1,
                (Some((l0, l1)), Some((r0, r1))) => {
                    let (m0, m1) = (W as usize - 1 - l1, W as usize - 1 - l0);
                    m0.abs_diff(r0) <= 2 && m1.abs_diff(r1) <= 2
                }
                _ => false,
            };
            table.push(format!(
                "{name:<24} {}",
                if ok { "mirrors" } else { "DOES NOT MIRROR" }
            ));
            if !ok {
                failures.push(format!(
                    "{name}: the focused empty editor's caret columns: Ltr {ltr:?}, Rtl {rtl:?}"
                ));
            }
        }
        eprintln!("[w5-105a caret sweep]\n{}", table.join("\n"));
        assert!(
            failures.is_empty(),
            "[w5-105a empty caret]\n{}",
            failures.join("\n")
        );
    });
}
