//! A table's header sort is operable without a pointer, and an `Auto` column
//! is as wide as its content.
//!
//! - Every column header publishes as a `ColumnHeader` item under the table;
//!   a sortable header offers the Click action, which sorts like a header
//!   press (ascending, then reversed); a header that is not sortable offers
//!   no Click.
//! - Accelerator+N (N = 1..9, the same chord on every platform: Cmd on macOS,
//!   Ctrl on Windows and Linux) sorts by the N-th column like a press on its
//!   header; a column that is not sortable leaves the sort as it was.
//! - A `ColumnWidth::Auto` column is at least as wide as the natural width of
//!   its widest shown cell.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::rc::Rc;
use std::sync::Arc;

use openapp_geo::{Point, Size};
use openapp_model::{
    ColumnSort, ColumnSpec, ColumnWidth, Notifier, SortOrder, TableChange, TableModel,
};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{input_recipe, Key, Modifiers, WindowId};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::adapter_handle::{AdapterBackend, AdapterHandle};
use openapp_widget::{register_action_handler, ActionRequestRouter, WidgetApp};
use openapp_widgets::{table_view, text};
use openapp_widgets_testkit::runtime_probe::RuntimeProbe;

use crate::common::on_main;

const ROW_H: f32 = 22.0;
const COL_W: f32 = 100.0;

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    Name,
    Size,
    Kind,
}

/// Three columns: Name and Size sortable, Kind not; eight rows.
struct Model {
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}

impl Model {
    fn new() -> Self {
        let columns = vec![
            ColumnSpec::new(Col::Name, "Name", ColumnWidth::Fixed(COL_W)).with_sortable(true),
            ColumnSpec::new(Col::Size, "Size", ColumnWidth::Fixed(COL_W)).with_sortable(true),
            ColumnSpec::new(Col::Kind, "Kind", ColumnWidth::Fixed(COL_W)),
        ];
        Self {
            columns: Rc::new(columns),
            notifier: Notifier::new(),
        }
    }
}

impl TableModel for Model {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        8
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        (row < 8).then_some(row)
    }
}

impl openapp_model::ModelPublisher for Model {
    type Change = TableChange;
    fn notifier(&self) -> Notifier<TableChange> {
        self.notifier.clone()
    }
}

fn viewport() -> Size {
    Size {
        width: 3.0 * COL_W + 20.0,
        height: 28.0 + 8.0 * ROW_H,
    }
}

fn sorted(column: Col, order: SortOrder) -> Option<ColumnSort<Col>> {
    Some(ColumnSort::new(column, order))
}

fn mount_sorting_table(sort: &Signal<Option<ColumnSort<Col>>>) -> RuntimeProbe {
    let table = table_view(Model::new())
        .row_height(ROW_H)
        .sort(sort.clone())
        .cell_template(|_row, _col, item: &usize| text(item.to_string()));
    let mut probe = RuntimeProbe::mount(table, viewport(), Theme::light());
    probe.frames(2);
    probe
}

// ── The accessibility path ────────────────────────────────────────────────

struct NoopBackend;
impl openapp_widget::AdapterBackendSeal for NoopBackend {}
impl AdapterBackend for NoopBackend {
    fn update_if_active(&self, _update: openapp_widget::AxTreeUpdate) {}
}

fn install_at(h: &mut HeadlessHarness<WidgetApp>) -> Arc<ActionRequestRouter> {
    let router = Arc::new(register_action_handler(|_req| {}));
    let for_test = Arc::clone(&router);
    h.app_mut()
        .runtime_mut(WindowId::MAIN)
        .expect("MAIN runtime")
        .set_adapter_handle(AdapterHandle::new(Box::new(NoopBackend), router));
    for_test
}

fn full_tree(h: &HeadlessHarness<WidgetApp>) -> accesskit::TreeUpdate {
    h.app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .publish_full_ax_tree()
        .into_accesskit()
}

/// The published `ColumnHeader` node labelled `name`.
fn header(update: &accesskit::TreeUpdate, name: &str) -> Option<(accesskit::NodeId, bool)> {
    update
        .nodes
        .iter()
        .find(|(_, n)| n.role() == accesskit::Role::ColumnHeader && n.label() == Some(name))
        .map(|(id, n)| (*id, n.supports_action(accesskit::Action::Click)))
}

fn click(probe: &mut RuntimeProbe, router: &ActionRequestRouter, target: accesskit::NodeId) {
    router.at_thread_send(accesskit::ActionRequest {
        action: accesskit::Action::Click,
        target_tree: accesskit::TreeId::ROOT,
        target_node: target,
        data: None,
    });
    probe.frames(2);
}

/// An assistive-technology press on a sortable header sorts by its column and
/// a second one reverses; a header that is not sortable offers no press.
#[test]
fn an_ax_click_on_a_sortable_header_sorts_and_reverses() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let sort: Signal<Option<ColumnSort<Col>>> = Signal::new(None);
        let mut probe = mount_sorting_table(&sort);
        let router = install_at(probe.harness_mut());
        probe.frames(1);
        let tree = full_tree(probe.harness_mut());
        let Some((name, name_clicks)) = header(&tree, "Name") else {
            panic!(
                "the table publishes no `ColumnHeader` item named \"Name\": its header \
                 sort is reachable by pointer only"
            );
        };
        assert!(name_clicks, "a sortable header offers the Click action");
        let (_, kind_clicks) = header(&tree, "Kind").expect("every header is published");
        assert!(
            !kind_clicks,
            "a header that is not sortable offers no Click"
        );

        click(&mut probe, &router, name);
        assert_eq!(sort.get(), sorted(Col::Name, SortOrder::Ascending));
        let tree = full_tree(probe.harness_mut());
        let (name, _) = header(&tree, "Name").expect("the header survives the sort");
        click(&mut probe, &router, name);
        assert_eq!(
            sort.get(),
            sorted(Col::Name, SortOrder::Descending),
            "a second press on the sorted header reverses it"
        );
        let tree = full_tree(probe.harness_mut());
        let sorted_value = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::ColumnHeader && n.label() == Some("Name"))
            .and_then(|(_, n)| n.value().map(str::to_owned));
        let unsorted_value = tree
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::ColumnHeader && n.label() == Some("Size"))
            .and_then(|(_, n)| n.value().map(str::to_owned));
        assert!(
            sorted_value.is_some() && unsorted_value.is_none(),
            "the sorted header speaks its order, an unsorted one none: \
             sorted {sorted_value:?}, unsorted {unsorted_value:?}"
        );
    });
}

fn chord(probe: &mut RuntimeProbe, digit: &str) {
    let platform = openapp_geo::Platform::current();
    let _ = probe.harness_mut().dispatch_event(
        &input_recipe::KeyDown {
            key: Key::Character(digit.into()),
            modifiers: Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(platform),
            repeat: false,
        }
        .build(),
    );
    probe.frames(1);
}

/// Accelerator+N sorts by the N-th column like a header press.
#[test]
fn the_accelerator_digit_chord_sorts_by_that_column() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        let sort: Signal<Option<ColumnSort<Col>>> = Signal::new(None);
        let mut probe = mount_sorting_table(&sort);
        // Focus the table: a press on a body row.
        let pos = Point::new(COL_W * 0.5, 28.0 + 1.5 * ROW_H);
        let _ = probe.harness_mut().mouse_down(pos);
        let _ = probe.harness_mut().mouse_up(pos);
        probe.frames(1);

        chord(&mut probe, "2");
        assert_eq!(
            sort.get(),
            sorted(Col::Size, SortOrder::Ascending),
            "Accelerator+2 sorts by the second column"
        );
        chord(&mut probe, "2");
        assert_eq!(
            sort.get(),
            sorted(Col::Size, SortOrder::Descending),
            "Accelerator+2 again reverses it"
        );
        chord(&mut probe, "3");
        assert_eq!(
            sort.get(),
            sorted(Col::Size, SortOrder::Descending),
            "Accelerator+3 names a column that is not sortable: the sort stays"
        );
        chord(&mut probe, "1");
        assert_eq!(sort.get(), sorted(Col::Name, SortOrder::Ascending));
    });
}

// ── Auto width ────────────────────────────────────────────────────────────

const LONG: &str = "A cell whose text is far wider than one hundred and twenty pixels";

/// An id column and an `Auto` column holding `LONG` in its third row.
struct AutoModel {
    columns: Vec<ColumnSpec<u8>>,
    notifier: Notifier<TableChange>,
}

impl TableModel for AutoModel {
    type Item = String;
    type ColumnId = u8;
    fn row_count_untracked(&self) -> usize {
        4
    }
    fn columns_untracked(&self) -> &[ColumnSpec<u8>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, col: u8) -> Option<String> {
        (row < 4).then(|| match (col, row) {
            (1, 2) => LONG.to_owned(),
            (1, _) => format!("short {row}"),
            _ => row.to_string(),
        })
    }
}

impl openapp_model::ModelPublisher for AutoModel {
    type Change = TableChange;
    fn notifier(&self) -> Notifier<TableChange> {
        self.notifier.clone()
    }
}

/// The committed width of the first mounted `Text` whose content is `LONG`
/// (a text names itself by its content).
fn long_text_width(probe: &mut RuntimeProbe) -> Option<f32> {
    let root = probe.root_id();
    let h = probe.harness_mut();
    let ids: Vec<_> = {
        let rt = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        std::iter::once(root)
            .chain(rt.descendants(root))
            .filter(|id| {
                rt.arena().get(*id).is_some_and(|w| {
                    (w as &dyn std::any::Any).is::<openapp_widgets::Text>()
                        && w.accessibility().and_then(|n| n.name).as_deref() == Some(LONG)
                })
            })
            .collect()
    };
    ids.first()
        .and_then(|id| h.widget_bounds(*id))
        .map(|r| r.size.width)
}

/// An `Auto` column is at least as wide as its widest shown cell's natural
/// width (here far past the old fixed 120 px).
#[test]
fn an_auto_column_is_as_wide_as_its_widest_cell() {
    on_main(|| {
        openapp_widgets::install_bundled_widget_catalog_if_absent();
        openapp_text::install_default_text_model_registry_factory();
        let window = Size {
            width: 900.0,
            height: 240.0,
        };
        // The natural width: the text's own unconstrained measure.
        let cascade = openapp_style::ComputedStyle::from_theme(&Theme::light());
        let natural = {
            use openapp_widget::Widget as _;
            let measure = text(LONG)
                .measure_context(&openapp_widget::MeasureCtx::new(
                    &cascade,
                    openapp_geo::LayoutDirection::Ltr,
                    1.0,
                ))
                .expect("a text measures");
            measure(openapp_widget::MeasureInput::new(None, None))
                .size
                .width
        };
        assert!(
            natural > 120.0,
            "setup: the text is wider than 120 px ({natural})"
        );

        let model = AutoModel {
            columns: vec![
                ColumnSpec::new(0u8, "Id", ColumnWidth::Fixed(40.0)),
                ColumnSpec::new(1u8, "Description", ColumnWidth::Auto),
            ],
            notifier: Notifier::new(),
        };
        let table = table_view(model)
            .row_height(ROW_H)
            .cell_template(|_row, _col, item: &String| text(item.clone()));
        let mut probe = RuntimeProbe::mount(table, window, Theme::light());
        probe.frames(4);
        let width = long_text_width(&mut probe).expect("the long cell is mounted");
        assert!(
            width + 0.5 >= natural,
            "the Auto column ({width} px) is narrower than its widest cell's natural \
             width ({natural} px): Auto does not measure its content"
        );
    });
}
