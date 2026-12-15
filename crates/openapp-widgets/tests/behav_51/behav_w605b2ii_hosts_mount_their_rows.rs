//! **w6-05b2-ii — TableView, Combobox and CommandPalette mint their rows
//! through stage i's row contract (`ItemRows`): mounted, keyed, laid out and
//! painted in the frame that minted them.**
//!
//! Measured on `87bac8c776` before this stage:
//! - TableView rebuilds every visible cell as `TemplateContent` in every
//!   `prepare_geometry` (`table_view.rs` `prepared_cells`) and paints it
//!   detached under `with_row_ink`; the table is a leaf (no row, no cell is a
//!   node), and its AX item names come from a detached template build.
//! - Combobox rebuilds its custom rows (`option_renderer`) per preparation
//!   (`combobox.rs` `prepared_rows`).
//! - CommandPalette calls `item_renderer` PER PAINT for every visible row.
//!
//! The rule (plan gate w6-05b2-ii, coordinator rulings 2026-10-11):
//! - TableView (F1 (b)): one `ItemRow` per row (key = the row key), its
//!   template a ROW of the columns' cells; the row's AX item has the mounted
//!   cells as its children; the selection wash is one band per row.
//! - Combobox / CommandPalette (F3–F5): a custom renderer's rows are mounted,
//!   keyed by the original option / item index; the palette's rows live in a
//!   rows host beside the search field, which a results scroll never moves.
//! - No host keeps a row cache or builds a row per paint (the source arm, all
//!   four sites).
//!
//! Every leg names its observable; the fixture row (`Probe`) records only its
//! mounts. Rects are the runtime's committed bounds.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::{ColumnSpec, ColumnWidth, Selection, TableModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{
    Accessible as _, MountCtx, PaintCtx, Renderable, Sizable as _, Widget, WidgetApp,
};
use openapp_widgets::{button, column, combobox, command_palette, table_view};

use crate::common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 360.0,
};
const ROW_H: f32 = 24.0;
const HOST_W: f32 = 300.0;
const HOST_H: f32 = 8.0 * ROW_H + 30.0;
const ROWS: usize = 200;
const COL_W: f32 = 120.0;

/// What the fixture rows report: `(label, id)` for every mount.
#[derive(Default)]
struct Log {
    mounts: RefCell<Vec<(String, WidgetId)>>,
}

impl Log {
    /// The live node of `label` (mounted, not since retired).
    fn live(&self, h: &HeadlessHarness<WidgetApp>, label: &str) -> Option<WidgetId> {
        self.mounts
            .borrow()
            .iter()
            .rev()
            .filter(|(l, _)| l == label)
            .map(|(_, id)| *id)
            .find(|id| h.widget_bounds(*id).is_some())
    }
    fn live_labels(&self, h: &HeadlessHarness<WidgetApp>) -> Vec<String> {
        let mut out: Vec<String> = self
            .mounts
            .borrow()
            .iter()
            .filter(|(_, id)| h.widget_bounds(*id).is_some_and(|r| r.size.height > 0.0))
            .map(|(l, _)| l.clone())
            .collect();
        out.sort();
        out.dedup();
        out
    }
}

/// A fixed-height row / cell that records its mounts.
struct Probe {
    label: String,
    log: Rc<Log>,
}

impl Renderable for Probe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for Probe {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(|input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height: ROW_H,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default().with_height(openapp_style::Dimension::Px(ROW_H))
    }
    fn mount(&self, mount: &MountCtx<'_>) {
        self.log
            .mounts
            .borrow_mut()
            .push((self.label.clone(), openapp_widgets_testkit::mount_id(mount)));
    }
    fn type_name(&self) -> &'static str {
        "W605b2iiProbe"
    }
}

fn tick(h: &mut HeadlessHarness<WidgetApp>) {
    let _ = h.now();
    let _ = h.tick();
}

fn rect_of_type(h: &HeadlessHarness<WidgetApp>, name: &str) -> openapp_geo::Rect {
    let rt = h.app().runtime(WindowId::MAIN).expect("MAIN");
    let id = *rt
        .find(openapp_platform::query::Query::type_name(name))
        .first()
        .unwrap_or_else(|| panic!("[w6-05b2-ii] no `{name}` node"));
    h.widget_bounds(id).expect("laid out")
}

fn count_of_type(h: &HeadlessHarness<WidgetApp>, name: &str) -> usize {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN")
        .find(openapp_platform::query::Query::type_name(name))
        .len()
}

// ── TableView ────────────────────────────────────────────────────────────

/// A `ROWS` × 2 table of `r{row}c{col}` strings.
#[derive(Clone)]
struct Grid {
    columns: Rc<Vec<ColumnSpec<u8>>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}

impl Grid {
    fn new() -> Self {
        let spec =
            |id: u8, label: &str| ColumnSpec::new(id, label.to_string(), ColumnWidth::Fixed(COL_W));
        Self {
            columns: Rc::new(vec![spec(0, "A"), spec(1, "B")]),
            notifier: openapp_model::Notifier::new(),
        }
    }
}

impl TableModel for Grid {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        ROWS
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, col: u8) -> Option<String> {
        (row < ROWS).then(|| format!("r{row}c{col}"))
    }
}

impl openapp_model::ModelPublisher for Grid {
    type Change = openapp_model::TableChange;
    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

fn probe_table(log: &Rc<Log>) -> impl Widget + openapp_widget::Sizable + 'static {
    let log = Rc::clone(log);
    table_view(Grid::new())
        .cell_template(move |_, _, value: &String| Probe {
            label: value.clone(),
            log: Rc::clone(&log),
        })
        .row_height(ROW_H)
}

fn mount_table(log: &Rc<Log>) -> HeadlessHarness<WidgetApp> {
    let log = Rc::clone(log);
    let app = WidgetApp::new(move || {
        WidgetApp::root(column().child(probe_table(&log).width(HOST_W).height(HOST_H)))
    });
    openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app)
}

#[test]
fn a_tables_rows_and_cells_are_mounted_in_the_first_frame() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let mut h = mount_table(&log);
        tick(&mut h);
        let host = rect_of_type(&h, "TableView");
        let mut failures = Vec::new();
        for row in 0..3 {
            for col in 0..2 {
                let label = format!("r{row}c{col}");
                match log.live(&h, &label) {
                    None => {
                        failures.push(format!("{label}: no mounted cell after the first frame"))
                    }
                    Some(id) => {
                        let r = h.widget_bounds(id).expect("live");
                        if r.size.width <= 0.0
                            || !host.contains(Point::new(r.origin.x + 1.0, r.origin.y + 1.0))
                        {
                            failures.push(format!(
                                "{label}: cell not laid out inside the table ({r:?} in {host:?})"
                            ));
                        }
                    }
                }
            }
        }
        let rows = count_of_type(&h, "ItemRow");
        if rows < 8 {
            failures.push(format!(
                "{rows} mounted rows (ItemRow) — want at least the 8 visible rows, one per row"
            ));
        }
        assert!(
            failures.is_empty(),
            "[w6-05b2-ii] TableView's first frame:\n  {}",
            failures.join("\n  ")
        );
    })
}

#[test]
fn a_band_changing_table_scroll_paints_its_new_rows_in_that_frame() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let mut h = mount_table(&log);
        for _ in 0..3 {
            tick(&mut h);
        }
        let host = rect_of_type(&h, "TableView");
        let _ = h.scroll_at(
            Point::new(host.origin.x + 40.0, host.origin.y + host.size.height / 2.0),
            0.0,
            20.0 * ROW_H,
        );
        tick(&mut h);
        let wanted = "r24c1";
        let id = log.live(&h, wanted).unwrap_or_else(|| {
            panic!(
                "[w6-05b2-ii] {wanted} is not mounted in the frame of the scroll; live {:?}",
                log.live_labels(&h)
            )
        });
        let r = h.widget_bounds(id).expect("live");
        assert!(
            r.size.width > 0.0 && r.size.height > 0.0,
            "[w6-05b2-ii] {wanted} was minted by the scroll but not laid out in that frame: {r:?}"
        );
    })
}

#[test]
fn a_taller_window_mints_the_rows_it_shows_in_that_frame() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let l2 = Rc::clone(&log);
        let app = WidgetApp::new(move || WidgetApp::root(probe_table(&l2)));
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: WIN.width,
            height: 200.0,
        })
        .unpainted()
        .install(app);
        for _ in 0..3 {
            tick(&mut h);
        }
        h.resize(Size {
            width: WIN.width,
            height: 600.0,
        });
        tick(&mut h);
        let wanted = "r18c0";
        let id = log.live(&h, wanted).unwrap_or_else(|| {
            panic!(
                "[w6-05b2-ii] {wanted} is not mounted in the frame of the resize; live {:?}",
                log.live_labels(&h)
            )
        });
        assert!(
            h.widget_bounds(id).is_some_and(|r| r.size.height > 0.0),
            "[w6-05b2-ii] {wanted} minted by the resize but not laid out in that frame"
        );
    })
}

#[test]
fn a_button_in_a_table_cell_takes_its_own_press() {
    on_main(|| {
        let app = WidgetApp::new(|| {
            WidgetApp::root(
                column().child(
                    table_view(Grid::new())
                        .cell_template(|_, _, value: &String| button(value.clone()))
                        .row_height(ROW_H)
                        .width(HOST_W)
                        .height(HOST_H),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        for _ in 0..3 {
            tick(&mut h);
        }
        let host = rect_of_type(&h, "TableView");
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN");
        let button = rt
            .find(openapp_platform::query::Query::type_name("Button"))
            .into_iter()
            .filter(|id| {
                h.widget_bounds(*id)
                    .is_some_and(|r| host.contains(Point::new(r.origin.x + 1.0, r.origin.y + 1.0)))
            })
            .nth(3)
            .expect("[w6-05b2-ii] the table's cell Buttons are nodes");
        let b = h.widget_bounds(button).expect("laid out");
        let at = Point::new(
            b.origin.x + b.size.width / 2.0,
            b.origin.y + b.size.height / 2.0,
        );
        let _ = h.mouse_move(at);
        let _ = h.mouse_down(at);
        tick(&mut h);
        let bits = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN")
            .arena()
            .pseudo_state_bits(button);
        assert_ne!(
            bits & openapp_widget::pseudo::ACTIVE,
            0,
            "[w6-05b2-ii] the Button in a table cell does not hold its own press"
        );
        let _ = h.mouse_up(at);
    })
}

#[test]
fn a_tables_row_item_has_its_cells_as_ax_children() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
        let mut rt = openapp_widget::Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(605_221).unwrap()));
        let table = table_view(Grid::new())
            .cell_template(|_, _, value: &String| openapp_widgets::text(value.clone()))
            .row_height(ROW_H)
            .height(HOST_H);
        let root = rt.insert_dyn_scoped(Box::new(table)).0;
        rt.set_root(root);
        let mut painter = openapp_paint::test_support::mock::MockPainter::new();
        for _ in 0..3 { rt.tick(&[], WIN, &mut painter as &mut dyn openapp_paint::Painter); }
        let tree = rt.publish_full_ax_tree().into_accesskit();
        // The cells are found by their own names; each walks up to its item
        // (F7: the item carries no name of its own — its cells name it).
        let parent_of = |child: &accesskit::NodeId| tree.nodes.iter()
            .find(|(_, n)| n.children().contains(child)).map(|(id, _)| *id);
        let role_of = |id: &accesskit::NodeId| tree.nodes.iter().find(|(nid, _)| nid == id).map(|(_, n)| n.role());
        let item_of = |label: &str| -> Option<accesskit::NodeId> {
            let mut cursor = tree.nodes.iter().find(|(_, n)| n.label() == Some(label)).map(|(id, _)| *id)?;
            loop {
                cursor = parent_of(&cursor)?;
                if role_of(&cursor) == Some(accesskit::Role::ListBoxOption) { return Some(cursor); }
            }
        };
        let (a, b) = (item_of("r3c0"), item_of("r3c1"));
        assert!(a.is_some() && a == b,
            "[w6-05b2-ii] row 3's cells are not children of one row item: r3c0 under {a:?}, r3c1 under {b:?}");
        let other = item_of("r4c0");
        assert!(other.is_some() && other != a,
            "control: row 4's cells sit under their own item ({other:?} vs row 3's {a:?})");
    });
    })
}

/// The selection wash is ONE band across the row (F1 (b)): no ground pixel
/// between two cells of the selected row.
#[test]
fn a_selected_rows_wash_is_one_band_across_its_cells() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let l2 = Rc::clone(&log);
        let selection = Signal::new(Selection::default());
        let s2 = selection.clone();
        let app = WidgetApp::new(move || {
            let l3 = Rc::clone(&l2);
            WidgetApp::root(
                column().child(
                    table_view(Grid::new())
                        .selection(s2.clone(), |row| row.index())
                        .cell_template(move |_, _, value: &String| Probe {
                            label: value.clone(),
                            log: Rc::clone(&l3),
                        })
                        .row_height(ROW_H)
                        .width(HOST_W)
                        .height(HOST_H),
                ),
            )
        });
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(app);
        for _ in 0..3 {
            tick(&mut h);
        }
        selection.set(Selection::single(2usize));
        for _ in 0..2 {
            tick(&mut h);
        }
        let a = h
            .widget_bounds(log.live(&h, "r2c0").expect("[w6-05b2-ii] r2c0 mounted"))
            .expect("live");
        let b = h
            .widget_bounds(log.live(&h, "r2c1").expect("[w6-05b2-ii] r2c1 mounted"))
            .expect("live");
        let y = a.origin.y + a.size.height / 2.0;
        let (from, to) = (
            a.origin.x.min(b.origin.x) + 2.0,
            (a.origin.x + a.size.width).max(b.origin.x + b.size.width) - 2.0,
        );
        let first = h.pixel_at_logical(from, y);
        let mut x = from;
        let mut off = Vec::new();
        while x < to {
            let px = h.pixel_at_logical(x, y);
            if px != first {
                off.push((x, px));
            }
            x += 2.0;
        }
        let unselected = h.pixel_at_logical(from, y + 3.0 * ROW_H);
        assert_ne!(
            first, unselected,
            "control: the selected row is washed ({first:?} vs an unselected row's {unselected:?})"
        );
        assert!(off.is_empty(), "[w6-05b2-ii] the selected row's wash is not one band across its cells: {first:?} at {from}, then {off:?}");
    })
}

// ── Combobox ─────────────────────────────────────────────────────────────

fn mount_combobox(log: &Rc<Log>, text: Signal<String>) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let log = Rc::clone(log);
    let app = WidgetApp::new(move || {
        let log = Rc::clone(&log);
        WidgetApp::root(
            column().child(
                combobox::<String>(text.clone())
                    .options(Signal::new(
                        (0..ROWS).map(|i| format!("option {i}")).collect(),
                    ))
                    .option_label(|s: &String| s.clone())
                    .option_renderer(move |s: &String, _| {
                        Box::new(Probe {
                            label: s.clone(),
                            log: Rc::clone(&log),
                        })
                    })
                    .min_chars_to_open(0)
                    .accessibility_label("Find"),
            ),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        tick(&mut h);
    }
    h.click_label("Find");
    h
}

#[test]
fn a_combobox_rows_are_mounted_in_the_frame_the_list_opens() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let mut h = mount_combobox(&log, Signal::new(String::new()));
        tick(&mut h);
        tick(&mut h);
        let live = log.live_labels(&h);
        assert!(live.iter().any(|l| l == "option 0") && live.iter().any(|l| l == "option 3"),
        "[w6-05b2-ii] the open combobox list's custom rows are not mounted nodes: live {live:?}");
    })
}

#[test]
fn a_band_changing_combobox_scroll_paints_its_new_rows_in_that_frame() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let mut h = mount_combobox(&log, Signal::new(String::new()));
        for _ in 0..3 {
            tick(&mut h);
        }
        let first = log
            .live(&h, "option 0")
            .and_then(|id| h.widget_bounds(id))
            .unwrap_or_else(|| {
                panic!(
                    "[w6-05b2-ii] precondition: option 0 is mounted; live {:?}",
                    log.live_labels(&h)
                )
            });
        let _ = h.scroll_at(
            Point::new(first.origin.x + 10.0, first.origin.y + 2.0 * ROW_H),
            0.0,
            20.0 * ROW_H,
        );
        tick(&mut h);
        let wanted = "option 22";
        let id = log.live(&h, wanted).unwrap_or_else(|| {
            panic!(
                "[w6-05b2-ii] {wanted} is not mounted in the frame of the scroll; live {:?}",
                log.live_labels(&h)
            )
        });
        assert!(
            h.widget_bounds(id).is_some_and(|r| r.size.height > 0.0),
            "[w6-05b2-ii] {wanted} minted by the scroll but not laid out in that frame"
        );
    })
}

#[test]
fn a_query_change_mounts_the_filtered_combobox_rows() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let text = Signal::new(String::new());
        let mut h = mount_combobox(&log, text.clone());
        for _ in 0..3 {
            tick(&mut h);
        }
        h.type_str("17");
        for _ in 0..3 {
            tick(&mut h);
        }
        let live = log.live_labels(&h);
        assert!(
            live.iter().any(|l| l == "option 17"),
            "[w6-05b2-ii] the filtered combobox row is not mounted: live {live:?}"
        );
        assert!(
            live.iter()
                .all(|l| l.contains("17") || l.contains('1') || l.contains('7')),
            "[w6-05b2-ii] rows the query filtered out are still mounted: live {live:?}"
        );
    })
}

// ── CommandPalette ───────────────────────────────────────────────────────

fn mount_palette(log: &Rc<Log>) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let log = Rc::clone(log);
    let app = WidgetApp::new(move || {
        let log = Rc::clone(&log);
        WidgetApp::root(
            column().child(
                command_palette::<String>(Signal::new(true))
                    .items(Signal::new(
                        (0..ROWS).map(|i| format!("item {i}")).collect(),
                    ))
                    .item_renderer(move |s: &String, _| {
                        Box::new(Probe {
                            label: s.clone(),
                            log: Rc::clone(&log),
                        })
                    }),
            ),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    for _ in 0..3 {
        tick(&mut h);
    }
    h
}

#[test]
fn a_palettes_rows_are_mounted_in_its_first_frame() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let h = mount_palette(&log);
        let live = log.live_labels(&h);
        assert!(
            live.iter().any(|l| l == "item 0") && live.iter().any(|l| l == "item 2"),
            "[w6-05b2-ii] the palette's custom rows are not mounted nodes: live {live:?}"
        );
    })
}

#[test]
fn a_band_changing_palette_scroll_paints_its_new_rows_in_that_frame_and_keeps_its_field() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let mut h = mount_palette(&log);
        let first = log
            .live(&h, "item 0")
            .and_then(|id| h.widget_bounds(id))
            .unwrap_or_else(|| {
                panic!(
                    "[w6-05b2-ii] precondition: item 0 is mounted; live {:?}",
                    log.live_labels(&h)
                )
            });
        let field_before = rect_of_type(&h, "TextField");
        let _ = h.scroll_at(
            Point::new(first.origin.x + 10.0, first.origin.y + 2.0 * ROW_H),
            0.0,
            20.0 * ROW_H,
        );
        tick(&mut h);
        let mounted_late: Vec<String> = log
            .live_labels(&h)
            .into_iter()
            .filter(|l| {
                l.strip_prefix("item ")
                    .and_then(|n| n.parse::<usize>().ok())
                    .is_some_and(|n| n >= 15)
            })
            .collect();
        assert!(!mounted_late.is_empty(),
        "[w6-05b2-ii] no row past the first window is mounted in the frame of the scroll; live {:?}", log.live_labels(&h));
        // The scroll moves the ROWS (the results viewport declares `.children()`
        // on the results host): a late row stands inside the results region.
        let results = rect_of_type(&h, "PaletteRows");
        let shown_late: Vec<&String> = mounted_late
            .iter()
            .filter(|label| {
                log.live(&h, label)
                    .and_then(|id| h.widget_bounds(id))
                    .is_some_and(|r| {
                        results.contains(Point::new(
                            r.origin.x + 1.0,
                            r.origin.y + r.size.height / 2.0,
                        ))
                    })
            })
            .collect();
        assert!(!shown_late.is_empty(),
        "[w6-05b2-ii] the scroll mounted late rows {mounted_late:?} but none stands inside the results \
         region {results:?} — the results viewport does not translate its rows");
        assert_eq!(
            rect_of_type(&h, "TextField"),
            field_before,
            "[w6-05b2-ii] a results scroll moved the palette's search field"
        );
    })
}

#[test]
fn a_query_change_mounts_the_filtered_palette_rows() {
    on_main(|| {
        let log = Rc::new(Log::default());
        let mut h = mount_palette(&log);
        h.type_str("item 17");
        for _ in 0..3 {
            tick(&mut h);
        }
        let live = log.live_labels(&h);
        assert!(
            live.iter().any(|l| l == "item 17"),
            "[w6-05b2-ii] the filtered palette row is not mounted: live {live:?}"
        );
    })
}

// ── Source arm (AP#15): the four sites ───────────────────────────────────

/// The source without comments (a comment may name what left).
fn code(src: &str) -> String {
    // Heat 3 / U5-4: the one source view (`xtask::walk`).
    xtask::walk::lex(src)
        .expect("source-presence input must lex")
        .without_comments()
        .to_owned()
}

#[test]
fn the_four_sites_keep_no_row_cache_and_build_no_row_per_paint() {
    let sites = [
        (
            "virtual_list/widget.rs",
            include_str!("../../src/virtual_list/widget.rs"),
        ),
        ("list_view.rs", include_str!("../../src/list_view.rs")),
        ("table_view.rs", include_str!("../../src/table_view.rs")),
        ("combobox.rs", include_str!("../../src/combobox.rs")),
        (
            "command_palette.rs",
            include_str!("../../src/command_palette.rs"),
        ),
    ];
    let helpers = [(
        "pseudo_state_paint.rs",
        include_str!("../../src/pseudo_state_paint.rs"),
    )];
    let mut failures = Vec::new();
    for (file, src) in sites {
        let code = code(src);
        // A row cache, or a DETACHED template build — per paint, per
        // preparation or per accessibility publish (coordinator ruling 3:
        // a renderer call outside mount is the class this card retires).
        for needle in [
            "prepared_cells",
            "prepared_rows",
            "TemplateContent",
            "accessible_name(||",
            "with_row_ink",
            "prepare_with_row_ink",
            "paint_content(",
        ] {
            if code.contains(needle) {
                failures.push(format!(
                    "{file}: `{needle}` — a host-local row cache, or a detached template build (per paint, \
                     per preparation or per accessibility publish)"
                ));
            }
        }
    }
    for file in ["table_view.rs", "combobox.rs", "command_palette.rs"] {
        let src = sites.iter().find(|(f, _)| *f == file).expect("site").1;
        if !code(src).contains("ItemRows") {
            failures.push(format!(
                "{file}: no `ItemRows` — its rows are not minted through stage i's contract"
            ));
        }
    }
    for (file, src) in helpers {
        let code = code(src);
        for needle in [
            "fn with_row_ink",
            "fn prepare_with_row_ink",
            "fn row_ink_style",
        ] {
            if code.contains(needle) {
                failures.push(format!(
                    "{file}: `{needle}` — a row's ink is resolved once by RowInks and reaches a mounted row \
                     through ItemInks; a detached-content ink bracket is the retired path"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w6-05b2-ii] the four sites:\n  {}",
        failures.join("\n  ")
    );
}

/// AP#15 (coordinator ruling 3) — the detached-template seam is gone: no
/// thread-local template scope, no content doors, no `TemplateContent`, and
/// `Text` falls back to no detached host's policy. A collection's template is
/// a mounted node (`ItemRows`) that takes its host's text kind through its
/// row's cascade.
#[test]
fn the_detached_template_scope_is_gone() {
    let sources = [
        (
            "openapp-widget/src/build_arena.rs",
            include_str!("../../../openapp-widget/src/build_arena.rs"),
            &[
                "TEMPLATE_CONTENT_KIND",
                "TemplateContentScope",
                "struct TemplateContent",
                "fn in_template_content",
                "fn template_text_kind",
            ][..],
        ),
        (
            "openapp-widget/src/paint.rs",
            include_str!("../../../openapp-widget/src/paint.rs"),
            &["fn paint_content"][..],
        ),
        (
            "openapp-widget/src/geometry.rs",
            include_str!("../../../openapp-widget/src/geometry.rs"),
            &["fn prepare_content"][..],
        ),
        (
            "openapp-widgets/src/text.rs",
            include_str!("../../src/text.rs"),
            &["template_text_kind"][..],
        ),
        (
            "openapp-widgets/src/pseudo_state_paint.rs",
            include_str!("../../src/pseudo_state_paint.rs"),
            &["in_template_content"][..],
        ),
        (
            "openapp/src/lib.rs",
            include_str!("../../../openapp/src/lib.rs"),
            &[
                "TemplateContent",
                "in_template_content",
                "template_text_kind",
            ][..],
        ),
    ];
    let mut failures = Vec::new();
    for (file, src, needles) in sources {
        let code = code(src);
        for needle in needles {
            if code.contains(needle) {
                failures.push(format!(
                    "{file}: `{needle}` — the detached-template seam (a template painted / prepared outside \
                     its own node, under a thread-local host scope) outlives its last caller"
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "[w6-05b2-ii] the detached-template seam:\n  {}",
        failures.join("\n  ")
    );
}

/// F3 — the Combobox's custom rows are re-minted when the QUERY changes, also
/// for a candidate that stays (its renderer reads the new `MatchScore`). The
/// results body mounted as the root (no popup), laid out by the runtime.
#[test]
fn a_query_change_re_renders_a_kept_combobox_row_with_its_new_score() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
        // (option label, its matched character indices) per render.
        type Renders = Rc<RefCell<Vec<(String, Vec<usize>)>>>;
        let renders: Renders = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&renders);
        let text = Signal::new(String::new());
        let body = combobox(text.clone())
            .options(Signal::new(vec!["alpha".to_string(), "alphabet".to_string()]))
            .option_label(|s: &String| s.clone())
            .option_renderer(move |s: &String, score: &openapp_widgets::MatchScore| {
                sink.borrow_mut().push((s.clone(), score.matched_indices.clone()));
                Box::new(openapp_widgets::text(s.clone()))
            })
            .fresh_body_for_test();
        body.set_open_for_test(true);
        let mut rt = openapp_widget::Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(605_231).unwrap()));
        let (id, _) = rt.insert_dyn_scoped(Box::new(body));
        rt.set_root(id);
        rt.layout(Size { width: 200.0, height: 120.0 });
        let first = renders.borrow().iter().find(|(s, _)| s == "alpha").cloned();
        assert_eq!(first.map(|(_, m)| m), Some(Vec::new()),
            "[w6-05b2-ii] setup: `alpha` mounts under the empty query with no matched characters");
        renders.borrow_mut().clear();
        text.set("al".to_string());
        // The event boundary flushes before it lays out (ARCH D1): the
        // revision memo reads the write as a frame does.
        openapp_signals::SignalRuntime::flush();
        rt.layout(Size { width: 200.0, height: 120.0 });
        let latest = renders.borrow().iter().rev().find(|(s, _)| s == "alpha").cloned();
        assert!(latest.as_ref().is_some_and(|(_, m)| !m.is_empty()),
            "[w6-05b2-ii] the query `al` keeps `alpha` but its row was not re-rendered with its new \
             score (latest render: {latest:?}) — the content revision did not move with the query");
    });
    })
}

/// `ItemRows::with_text_kind` — a picker's custom candidates are its own text,
/// in the picker's kind (the Combobox's default `Label`), not model text. The
/// results body mounted as the root (no popup), painted by the runtime.
#[test]
fn a_combobox_custom_row_text_takes_the_pickers_kind() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let scope = openapp_signals::SignalScope::new();
        scope.run(|| {
        let body = combobox(Signal::new(String::new()))
            .options(Signal::new(vec!["alpha".to_string()]))
            .option_label(|s: &String| s.clone())
            .option_renderer(|s: &String, _| Box::new(openapp_widgets::text(s.clone())))
            .fresh_body_for_test();
        body.set_open_for_test(true);
        let mut rt = openapp_widget::Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(605_232).unwrap()));
        let (id, _) = rt.insert_dyn_scoped(Box::new(body));
        rt.set_root(id);
        let mut painter = openapp_paint::test_support::mock::MockPainter::new();
        for _ in 0..2 { rt.tick(&[], Size { width: 200.0, height: 120.0 }, &mut painter as &mut dyn openapp_paint::Painter); }
        rt.mark_root_paint_dirty_window_scoped();
        let mut painter = openapp_paint::test_support::mock::MockPainter::new();
        rt.paint(&mut painter);
        let kinds: Vec<openapp_paint::TextKind> = painter.paragraph_records().iter()
            .filter_map(|record| record.cache_key.as_ref())
            .filter(|key| key.paragraph_inputs_for_test().0 == "alpha")
            .map(|key| key.paragraph_text_kind_for_test())
            .collect();
        assert!(!kinds.is_empty(), "[w6-05b2-ii] precondition: the custom row `alpha` paints a paragraph");
        assert!(kinds.iter().all(|k| *k == openapp_paint::TextKind::Label),
            "[w6-05b2-ii] the Combobox's custom row text is not in the picker's kind (Label): {kinds:?}");
    });
    })
}
