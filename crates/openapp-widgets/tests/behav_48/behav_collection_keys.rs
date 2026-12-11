//! The keyboard set a list and a table share: Select All respects the
//! selection's mode, and a table answers Enter, Space, Select All, Shift+arrow
//! and a double click the way a list does.

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_model::{ColumnSpec, ColumnWidth, Selection, SelectionMode, TableModel, VecModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{AxTarget, Key, Modifiers};
use openapp_signals::Signal;
use openapp_style::Theme;
use openapp_widget::{Sizable as _, Widget, WidgetApp};
use openapp_widgets::{column, list_view, table_view, text};

use crate::common::on_main;

const WIN: Size = Size {
    width: 360.0,
    height: 320.0,
};
const ROW_H: f32 = 24.0;

fn mount(build: impl Fn() -> Box<dyn Widget> + 'static) -> HeadlessHarness<WidgetApp> {
    openapp_widgets::install_bundled_widget_catalog_if_absent();
    openapp_text::install_default_text_model_registry_factory();
    let app = WidgetApp::new(move || WidgetApp::root(column().child(build())))
        .theme(Signal::new(Theme::light()));
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .unpainted()
        .install(app);
    frames(&mut h, 3);
    h
}

fn frames(h: &mut HeadlessHarness<WidgetApp>, count: usize) {
    for _ in 0..count {
        let _ = h.tick();
    }
}

fn centre_of(h: &HeadlessHarness<WidgetApp>, label: &str) -> Point {
    let bounds = h
        .ax_hits()
        .into_iter()
        .find(|hit| {
            matches!(hit.target, AxTarget::Widget(_)) && hit.node.name.as_deref() == Some(label)
        })
        .and_then(|hit| hit.bounds)
        .unwrap_or_else(|| panic!("a row content labelled {label:?} is published with bounds"));
    Point::new(
        bounds.origin.x + bounds.size.width / 2.0,
        bounds.origin.y + bounds.size.height / 2.0,
    )
}

fn select_all(h: &mut HeadlessHarness<WidgetApp>) {
    let _ = h.chord(Modifiers::ACCELERATOR, Key::Character("a".into()));
    frames(h, 2);
}

fn chosen(selection: &Signal<Selection<String>>, rows: &[&str]) -> Vec<String> {
    let selection = selection.peek();
    rows.iter()
        .filter(|row| selection.contains(&row.to_string()))
        .map(|row| row.to_string())
        .collect()
}

const ROWS: [&str; 4] = ["A", "B", "C", "D"];

fn mount_list(selection: &Signal<Selection<String>>) -> HeadlessHarness<WidgetApp> {
    let model: Rc<VecModel<String>> = Rc::new(
        ROWS.iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>()
            .into(),
    );
    let selection = selection.clone();
    mount(move || {
        Box::new(
            list_view(Rc::clone(&model), |s: &String, _| text(s.clone()))
                .selection(selection.clone(), |s: &String| s.clone())
                .row_height(ROW_H)
                .height(8.0 * ROW_H),
        )
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct NameCol;

#[derive(Clone)]
struct Names {
    rows: Rc<RefCell<Vec<String>>>,
    columns: Rc<Vec<ColumnSpec<NameCol>>>,
    notifier: openapp_model::Notifier<openapp_model::TableChange>,
}

impl Names {
    fn new(items: &[&str]) -> Self {
        Self {
            rows: Rc::new(RefCell::new(items.iter().map(|s| s.to_string()).collect())),
            columns: Rc::new(vec![ColumnSpec::new(
                NameCol,
                "Name".to_string(),
                ColumnWidth::Fixed(200.0),
            )]),
            notifier: openapp_model::Notifier::<openapp_model::TableChange>::new(),
        }
    }
}

impl TableModel for Names {
    type Item = String;
    type ColumnId = NameCol;
    fn row_count_untracked(&self) -> usize {
        self.rows.borrow().len()
    }
    fn columns_untracked(&self) -> &[ColumnSpec<NameCol>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: NameCol) -> Option<String> {
        self.rows.borrow().get(row).cloned()
    }
}

impl openapp_model::ModelPublisher for Names {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

/// A mounted table over [`ROWS`] and the keys its `activated` event fired.
fn mount_table(
    selection: &Signal<Selection<String>>,
) -> (HeadlessHarness<WidgetApp>, Rc<RefCell<Vec<String>>>) {
    let model = Names::new(&ROWS);
    let selection = selection.clone();
    let activated = Rc::new(RefCell::new(Vec::new()));
    let sink = activated.clone();
    let h = mount(move || {
        let table = table_view(model.clone())
            .selection(selection.clone(), |row| {
                row.cell(NameCol).unwrap_or_default()
            })
            .cell_template(|_row, _col, name: &String| text(name.clone()))
            .row_height(ROW_H)
            .height(8.0 * ROW_H);
        let sink = sink.clone();
        table
            .activated()
            .listen(move |key: &String| sink.borrow_mut().push(key.clone()));
        Box::new(table)
    });
    (h, activated)
}

#[test]
fn select_all_leaves_a_single_selection_alone() {
    on_main(|| {
        let selection = Signal::new(Selection::new(SelectionMode::Single));
        let mut h = mount_list(&selection);
        let _ = h.click_at(centre_of(&h, "B"));
        frames(&mut h, 2);
        assert_eq!(
            chosen(&selection, &ROWS),
            ["B"],
            "control: the click selects B"
        );
        select_all(&mut h);
        assert_eq!(
            chosen(&selection, &ROWS),
            ["B"],
            "Select All in a single-selection list must not move the selection"
        );
    });
}

#[test]
fn select_all_selects_every_row_of_a_multiple_selection_list() {
    on_main(|| {
        let selection = Signal::new(Selection::new(SelectionMode::MultipleWithModifier));
        let mut h = mount_list(&selection);
        let _ = h.click_at(centre_of(&h, "B"));
        frames(&mut h, 2);
        select_all(&mut h);
        assert_eq!(chosen(&selection, &ROWS), ROWS);
    });
}

#[test]
fn a_table_answers_select_all_and_keeps_a_single_selection() {
    on_main(|| {
        let selection = Signal::new(Selection::new(SelectionMode::MultipleWithModifier));
        let (mut h, _) = mount_table(&selection);
        let _ = h.click_at(centre_of(&h, "B"));
        frames(&mut h, 2);
        select_all(&mut h);
        assert_eq!(
            chosen(&selection, &ROWS),
            ROWS,
            "Select All selects every row"
        );

        let single = Signal::new(Selection::new(SelectionMode::Single));
        let (mut h, _) = mount_table(&single);
        let _ = h.click_at(centre_of(&h, "C"));
        frames(&mut h, 2);
        select_all(&mut h);
        assert_eq!(
            chosen(&single, &ROWS),
            ["C"],
            "Select All leaves a single-selection table alone"
        );
    });
}

#[test]
fn shift_arrow_extends_a_table_selection() {
    on_main(|| {
        let selection = Signal::new(Selection::new(SelectionMode::MultipleWithModifier));
        let (mut h, _) = mount_table(&selection);
        let _ = h.click_at(centre_of(&h, "B"));
        frames(&mut h, 2);
        let _ = h.chord(Modifiers::SHIFT, Key::ArrowDown);
        frames(&mut h, 2);
        assert_eq!(chosen(&selection, &ROWS), ["B", "C"]);
        let _ = h.chord(Modifiers::SHIFT, Key::ArrowDown);
        frames(&mut h, 2);
        assert_eq!(chosen(&selection, &ROWS), ["B", "C", "D"]);
        let _ = h.press_key(Key::ArrowUp);
        frames(&mut h, 2);
        assert_eq!(
            chosen(&selection, &ROWS),
            ["C"],
            "a plain arrow replaces the selection with the row it lands on"
        );
    });
}

#[test]
fn space_toggles_the_current_table_row() {
    on_main(|| {
        let selection = Signal::new(Selection::new(SelectionMode::MultipleWithModifier));
        let (mut h, _) = mount_table(&selection);
        let _ = h.click_at(centre_of(&h, "B"));
        frames(&mut h, 2);
        let _ = h.press_key(Key::Space);
        frames(&mut h, 2);
        assert!(chosen(&selection, &ROWS).is_empty(), "Space deselects B");
        let _ = h.press_key(Key::Space);
        frames(&mut h, 2);
        assert_eq!(chosen(&selection, &ROWS), ["B"], "Space selects B again");
    });
}

#[test]
fn enter_and_a_double_click_activate_a_table_row() {
    on_main(|| {
        let selection = Signal::new(Selection::new(SelectionMode::Single));
        let (mut h, activated) = mount_table(&selection);
        let _ = h.click_at(centre_of(&h, "B"));
        frames(&mut h, 2);
        assert!(
            activated.borrow().is_empty(),
            "a single click activates nothing"
        );
        let _ = h.press_key(Key::Enter);
        frames(&mut h, 2);
        assert_eq!(
            *activated.borrow(),
            ["B"],
            "Enter activates the current row"
        );
        let point = centre_of(&h, "D");
        let _ = h.double_click_at(point);
        frames(&mut h, 2);
        assert_eq!(
            *activated.borrow(),
            ["B", "D"],
            "a double click activates the row under the pointer"
        );
        assert_eq!(chosen(&selection, &ROWS), ["D"]);
    });
}

#[test]
fn a_retaining_list_takes_a_checked_selection_binding() {
    on_main(|| {
        let selection = Signal::new(Selection::<String>::new(SelectionMode::Multiple));
        let refused = Rc::new(std::cell::Cell::new(0usize));
        let model: Rc<VecModel<String>> = Rc::new(
            ROWS.iter()
                .map(|s| s.to_string())
                .collect::<Vec<_>>()
                .into(),
        );
        let (source, count) = (selection.clone(), Rc::clone(&refused));
        let mut h = mount(move || {
            let (target, count) = (source.clone(), Rc::clone(&count));
            // The application's writer refuses any selection that holds "C".
            let binding = openapp_signals::SignalBinding::with_writer(
                source.read_only(),
                move |next: Selection<String>| {
                    if next.contains(&"C".to_string()) {
                        count.set(count.get() + 1);
                        return false;
                    }
                    target.set(next);
                    true
                },
            );
            Box::new(
                list_view(Rc::clone(&model), |s: &String, _| text(s.clone()))
                    .selection_retaining_rows(binding, |s: &String| s.clone())
                    .row_height(ROW_H)
                    .height(8.0 * ROW_H),
            )
        });

        let _ = h.click_at(centre_of(&h, "B"));
        frames(&mut h, 2);
        assert_eq!(chosen(&selection, &ROWS), ["B"]);
        let _ = h.click_at(centre_of(&h, "C"));
        frames(&mut h, 2);
        assert_eq!(
            chosen(&selection, &ROWS),
            ["B"],
            "the writer's refusal keeps the selection the application holds"
        );
        assert!(refused.get() >= 1, "the click went through the writer");
    });
}
