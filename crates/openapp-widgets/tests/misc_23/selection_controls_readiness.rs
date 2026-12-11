//! Selection ownership contracts: retain derived consumers across real mutation
//! paths, without rendering or rebuilding the consumer.
use openapp_signals::{derived, Signal, SignalRuntime};
use openapp_widgets::{
    CalendarDate, CalendarView, DatePicker, Dropdown, RadioGroup, SegmentedControl,
};
use openapp_widgets_testkit::on_main;
use openapp_widgets_testkit::TimePickerProbe as _;
use std::{cell::Cell, rc::Rc};

#[derive(Clone)]
struct Node;
impl Node {
    fn label(&self) -> &str {
        "Node"
    }
    fn is_expandable(&self) -> bool {
        false
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}
struct Model {
    node: Node,
    notifier: openapp_model::TreeNotifier,
}
impl openapp_model::TreeNavigation for Model {
    type NodeId = u32;
    fn root_untracked(&self) -> u32 {
        0
    }
    fn child_slots_untracked(&self, _: Self::NodeId) -> openapp_model::TreeChildren<Self::NodeId> {
        openapp_model::TreeChildren::dense(Vec::new())
    }
}

impl openapp_model::ModelPublisher for Model {
    type Change = openapp_model::TreeChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TreeChange> {
        self.notifier.clone()
    }
}

impl openapp_model::TreeModel for Model {
    type Item = Node;

    fn parent_untracked(&self, _id: u32) -> Option<u32> {
        openapp_widgets_testkit::tree_parent_by_search(self, _id)
    }

    fn item_untracked(&self, _id: u32) -> Option<Node> {
        if _id != 0 {
            return None;
        }
        let node: &Node = { &self.node };
        Some(node.clone())
    }

    fn is_expandable_untracked(&self, _id: u32) -> bool {
        if _id != 0 {
            return false;
        }
        let node: &Node = { &self.node };
        node.is_expandable()
    }
}

#[test]
fn tree_reselection_does_not_recompute_existing_consumer() {
    on_main(|| {
        let selected = Signal::new(openapp_model::Selection::default());
        let tree = openapp_widgets::Tree::new(
            Model {
                node: Node,
                notifier: Default::default(),
            },
            openapp_widgets::TreeCell::display,
        )
        .selection(selected.clone());
        let calls = Rc::new(Cell::new(0));
        let observed = derived({
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                selected.get().first().copied()
            }
        });
        assert_eq!(observed.get(), None);
        tree.select(Some(0));
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), Some(0));
        let count = calls.get();
        tree.select(Some(0));
        SignalRuntime::settle_derived();
        assert_eq!(calls.get(), count);
    });
}

fn choice_contract(build: impl FnOnce(Signal<i32>) -> Box<dyn Fn(usize)>) {
    let selected = Signal::new(0);
    let calls = Rc::new(Cell::new(0));
    let observed = derived({
        let selected = selected.clone();
        let calls = calls.clone();
        move || {
            calls.set(calls.get() + 1);
            selected.get()
        }
    });
    let select = build(selected.clone());
    assert_eq!(observed.get(), 0);
    select(1);
    SignalRuntime::settle_derived();
    assert_eq!(observed.get(), 1);
    let settled_calls = calls.get();
    select(1);
    SignalRuntime::settle_derived();
    assert_eq!(
        calls.get(),
        settled_calls,
        "reselecting must not publish a change"
    );
    selected.set(0);
    SignalRuntime::settle_derived();
    assert_eq!(observed.get(), 0);
    select(1);
    SignalRuntime::settle_derived();
    assert_eq!(observed.get(), 1, "widget must read current external state");
}

#[test]
fn radio_preserves_shared_selection_and_suppresses_reselection() {
    on_main(|| {
        choice_contract(|s| {
            let widget = RadioGroup::new(s).option(0, "Zero").option(1, "One");
            Box::new(move |index| widget.select_for_test(index))
        })
    });
}

#[test]
fn dropdown_preserves_shared_selection_and_suppresses_reselection() {
    on_main(|| {
        choice_contract(|s| {
            let widget = Dropdown::new(s).option(0, "Zero").option(1, "One");
            Box::new(move |index| widget.select_for_test(index))
        })
    });
}

#[test]
fn segmented_preserves_shared_selection_and_suppresses_reselection() {
    on_main(|| {
        choice_contract(|s| {
            let widget = SegmentedControl::new(s)
                .segment(0, "Zero")
                .segment(1, "One");
            Box::new(move |index| widget.select_for_test(index))
        })
    });
}

#[test]
fn two_calendars_share_selection_without_paint_or_observer_recreation() {
    on_main(|| {
        let initial = CalendarDate {
            year: 2026,
            month: 9,
            day: 10,
        };
        let next = CalendarDate { day: 11, ..initial };
        let selected = Signal::new(initial);
        let first = CalendarView::new(selected.clone());
        let second = CalendarView::new(selected.clone());
        let activations = Rc::new(Cell::new(0));
        let _subscription = second.day_activated().subscribe({
            let activations = activations.clone();
            move |_| activations.set(activations.get() + 1)
        });
        let calls = Rc::new(Cell::new(0));
        let observed = derived({
            let selected = selected.clone();
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                selected.get().day
            }
        });
        assert_eq!(observed.get(), 10);
        first.select_for_test(next);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), 11);
        let count = calls.get();
        second.select_for_test(next);
        SignalRuntime::flush();
        assert_eq!(calls.get(), count);
        assert_eq!(activations.get(), 1, "unchanged selection still activates");
        second.select_for_test(initial);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), 10);
    });
}

#[test]
fn retained_date_label_observer_tracks_external_selection_without_paint() {
    on_main(|| {
        let initial = CalendarDate {
            year: 2026,
            month: 9,
            day: 10,
        };
        // w7-11: "no date" is `None`.
        let selected = Signal::new(None::<CalendarDate>);
        let picker = Rc::new(DatePicker::new(selected.clone()).placeholder("Choose date"));
        let label = derived(move || picker.trigger_label_for_test());
        assert!(label.get().is_empty());
        selected.set(Some(CalendarDate { day: 11, ..initial }));
        SignalRuntime::settle_derived();
        assert!(!label.get().is_empty());
    });
}

#[test]
fn column_path_reselection_is_quiet_and_external_path_is_authoritative() {
    on_main(|| {
        let mut model = openapp_model::MapTreeModel::new(0_u32, "Root".to_string());
        model.insert_child(0, 1, "Child".to_string()).unwrap();
        // w7-18a: the app binds the selection it writes.
        let selected = Signal::new(openapp_model::Selection::default());
        let widget = openapp_widgets::column_view(model, openapp_widgets::TreeCell::display)
            .selection(selected.clone());
        let calls = Rc::new(Cell::new(0));
        let observed = derived({
            let selected = selected.clone();
            let calls = calls.clone();
            move || {
                calls.set(calls.get() + 1);
                selected.get()
            }
        });
        assert!(observed.get().is_empty());
        widget.select_row_for_test(0, 0);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get().first().copied(), Some(1));
        let count = calls.get();
        widget.select_row_for_test(0, 0);
        SignalRuntime::settle_derived();
        assert_eq!(calls.get(), count);
        selected.set(openapp_model::Selection::default());
        SignalRuntime::settle_derived();
        assert!(observed.get().is_empty());
    });
}

/// The AX key a keyed collection publishes for the row keyed `key`: the row
/// key hashed (card `w5-24`, `collection_a11y::stable_item_key` — std's
/// `DefaultHasher`).
fn ax_key<K: std::hash::Hash>(key: &K) -> u64 {
    use std::hash::Hasher;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

#[test]
fn list_selection_binding_is_shared_with_retained_consumer() {
    on_main(|| {
        // Card `w5-24`: the binding IS the app's signal (keyed by the item) —
        // the widget writes its selection into it, and a retained consumer of
        // that signal observes the widget's own write.
        let selected = Signal::new(openapp_model::Selection::<&'static str>::default());
        let widget =
            openapp_widgets::ListView::new(openapp_model::VecModel::from(vec!["A"]), |item, _| {
                openapp_widgets::text(*item)
            })
            .selection(selected.clone(), |item: &&str| *item);
        let handle = selected.clone();
        let observed = derived(move || handle.get().contains(&"A"));
        assert!(!observed.get());
        let mut fixture = openapp_widgets_testkit::AxFixture::new(widget);
        fixture.item(ax_key(&"A"), accesskit::Action::Click);
        SignalRuntime::settle_derived();
        assert!(
            observed.get(),
            "the widget's own click lands in the bound signal"
        );
    });
}

struct TableModel(openapp_model::Notifier<openapp_model::TableChange>);
impl openapp_model::TableModel for TableModel {
    type Item = String;
    type ColumnId = u32;
    fn row_count_untracked(&self) -> usize {
        2
    }
    fn columns_untracked(&self) -> &[openapp_model::ColumnSpec<u32>] {
        &[]
    }
    fn cell_untracked(&self, _: usize, _: u32) -> Option<String> {
        None
    }
}

impl openapp_model::ModelPublisher for TableModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.0.clone()
    }
}

#[test]
fn table_selection_binding_is_shared_with_retained_consumer() {
    on_main(|| {
        // Card `w5-24`: the binding IS the app's signal — the widget writes its
        // selection into it, and its accessor hands out the same signal, so a
        // retained consumer of either observes the widget's own write.
        let selected = Signal::new(openapp_model::Selection::<usize>::default());
        let widget = openapp_widgets::TableView::new(TableModel(openapp_model::Notifier::<
            openapp_model::TableChange,
        >::new()))
        .selection(selected.clone(), |table_row| table_row.index());
        let handle = widget.selection_signal().clone();
        let observed = derived(move || handle.get().first().copied());
        assert_eq!(observed.get(), None);
        let mut fixture = openapp_widgets_testkit::AxFixture::new(widget);
        fixture.item(ax_key(&1usize), accesskit::Action::Click);
        SignalRuntime::settle_derived();
        assert_eq!(
            observed.get(),
            Some(1),
            "the widget's own click lands in the bound signal"
        );
        assert_eq!(
            selected.get().first().copied(),
            Some(1),
            "…which is the app's signal"
        );
    });
}

#[test]
fn tab_selection_binding_is_shared_with_retained_consumer() {
    on_main(|| {
        let selected = Signal::new(0_i32);
        let widget = openapp_widgets::TabPanel::new(selected.clone());
        let handle = widget.selection_signal();
        let observed = derived(move || handle.get());
        selected.set(1);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), 1);
    });
}

#[test]
fn time_selection_ticks_publish_to_retained_consumer_without_paint() {
    on_main(|| {
        let selected = Signal::new(openapp_widgets::Time::from_hms(23, 0, 0));
        let widget = openapp_widgets::TimePicker::new(selected);
        let handle = widget.selection_signal();
        let observed = derived(move || handle.get().hour);
        assert_eq!(observed.get(), 23);
        widget.probe_hour_tick(1.0);
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), 0);
    });
}

#[test]
fn font_selection_observes_caller_cell() {
    on_main(|| {
        let selected = Signal::new("Helvetica".to_string());
        let widget = openapp_widgets::FontPicker::new(selected.clone());
        let handle = widget.selection_signal();
        let observed = derived(move || handle.get());
        selected.set("Courier".to_string());
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), "Courier");
    });
}

#[test]
fn file_selection_accessor_observes_existing_authoritative_cell() {
    on_main(|| {
        let widget = openapp_widgets::InlineFilePicker::new(std::path::PathBuf::from("/"));
        let handle = widget.selection_signal().clone();
        let observed = derived(move || handle.get());
        widget.set_selection_for_test(std::path::PathBuf::from("/selection-contract"));
        SignalRuntime::settle_derived();
        assert_eq!(
            observed.get(),
            std::path::PathBuf::from("/selection-contract")
        );
    });
}

#[test]
fn presentation_widgets_observe_owner_selection_without_owning_a_copy() {
    on_main(|| {
        let runtime = openapp_widget::Runtime::new(openapp_platform::WindowId::MAIN);
        runtime.scope_run(|| {
            let selected = Signal::new(false);
            let row = openapp_widgets::SelectableRow::new(openapp_widgets::text("Row"))
                .selected(selected.read_only());
            let chip = openapp_widgets::Chip::new("Chip").value(selected.clone());
            let row_state = row.selection_signal();
            let chip_state = chip.selection_signal().expect("a value-bound chip");
            let observed = derived(move || (row_state.get(), chip_state.get()));
            assert_eq!(observed.get(), (false, false));
            selected.set(true);
            SignalRuntime::settle_derived();
            assert_eq!(observed.get(), (true, true));
        });
    });
}

#[test]
fn selectable_text_exposes_bound_range_to_retained_consumer() {
    on_main(|| {
        let selected = Signal::new(None);
        let widget = openapp_widgets::text("hello").selection(selected.clone());
        let handle = widget.selection_signal().unwrap();
        let observed = derived(move || handle.get());
        assert_eq!(observed.get(), None);
        // Hunt U6-7: the editors' normalized model-USV range.
        selected.set(Some(1..4));
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), Some(1..4));
    });
}

#[test]
fn navigation_observers_share_the_live_highlight_state() {
    on_main(|| {
        let menu = openapp_widgets::Menu::new(Vec::new());
        let combo = openapp_widgets::Combobox::<String>::new(Signal::new(String::new()));
        let palette = openapp_widgets::CommandPalette::<String>::new(Signal::new(false));
        let menu_read = menu.cursor_signal();
        let combo_read = combo.cursor_signal();
        let palette_read = palette.cursor_signal();
        let observed = derived(move || (menu_read.get(), combo_read.get(), palette_read.get()));
        assert_eq!(observed.get(), (None, None, None));
        menu.set_highlighted_for_test(Some(1));
        combo.set_highlighted_index_for_test(Some(2));
        palette.set_selected_index_for_test(Some(3));
        SignalRuntime::settle_derived();
        assert_eq!(observed.get(), (Some(1), Some(2), Some(3)));
    });
}

#[test]
fn activating_the_cursor_day_of_an_empty_picker_commits_it_without_trigger_paint() {
    on_main(|| {
        use openapp_geo::{Point, Size};
        use openapp_platform::{Modifiers, MouseButton, WindowId};
        use openapp_widget::{Popup, Runtime};
        let mut runtime = Runtime::new(WindowId::MAIN);
        // w7-11: an EMPTY picker opens its calendar on today; activating that
        // cursor day must commit `Some(day)` even though the calendar's own
        // write of an unchanged cursor is suppressed.
        let (picker, selected, calls, observed) = runtime.scope_run(|| {
            let selected = Signal::new(None::<CalendarDate>);
            let calls = Rc::new(Cell::new(0));
            let observed = derived({
                let selected = selected.clone();
                let calls = calls.clone();
                move || {
                    calls.set(calls.get() + 1);
                    selected.get()
                }
            });
            (
                DatePicker::new(selected.clone()).placeholder("Choose"),
                selected,
                calls,
                observed,
            )
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(picker));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 360.0,
            height: 420.0,
        });
        assert_eq!(observed.get(), None);
        let count = calls.get();
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(10.0, 10.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        // Receive popup mounting first; selection below still commits before
        // event delivery and without any subsequent trigger paint.
        runtime.flush_signals();
        runtime.layout(Size {
            width: 360.0,
            height: 420.0,
        });
        let popup_id = runtime
            .popup_stack_topmost_id()
            .expect("calendar opened")
            .widget_id();
        let cursor = {
            let arena = runtime.arena();
            assert!((arena.get(popup_id).unwrap() as &dyn std::any::Any).is::<Popup>());
            // w3-38 — the calendar sits inside the popup's panel, not as its child.
            let calendar = runtime
                .find(openapp_platform::query::Query::of::<CalendarView>().in_subtree(popup_id))
                .first()
                .and_then(|id| arena.get(*id))
                .and_then(|widget| (widget as &dyn std::any::Any).downcast_ref::<CalendarView>())
                .expect("the popup hosts a CalendarView");
            let cursor = calendar.selection_signal().peek();
            calendar.select_for_test(cursor);
            cursor
        };
        SignalRuntime::flush();
        assert_eq!(
            selected.peek(),
            Some(cursor),
            "activating the cursor day commits it"
        );
        assert_eq!(observed.get(), Some(cursor));
        assert_eq!(calls.get(), count + 1, "one commit, one notification");
        let arena = runtime.arena();
        let picker = (arena.get(root).unwrap() as &dyn std::any::Any)
            .downcast_ref::<DatePicker>()
            .unwrap();
        assert!(
            !picker.trigger_label_for_test().is_empty(),
            "the committed day is labelled before any paint"
        );
    });
}

#[test]
fn nested_calendar_pointer_uses_committed_origin_before_local_day_lookup() {
    on_main(|| {
        use openapp_geo::{Insets, Point, Size};
        use openapp_platform::{Modifiers, MouseButton, WindowId};
        use openapp_widget::{Runtime, Styled};
        let mut runtime = Runtime::new(WindowId::MAIN);
        let initial = CalendarDate::from_ymd(2026, 9, 10);
        let next = CalendarDate::from_ymd(2026, 9, 11);
        let (widget, selected) = runtime.scope_run(|| {
            let selected = Signal::new(initial);
            let widget = openapp_widgets::container()
                .padding(Insets::uniform(80.0))
                .body(CalendarView::new(selected.clone()));
            (widget, selected)
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(widget));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 500.0,
            height: 500.0,
        });
        runtime.prepare_geometry();
        let (id, cell) = {
            let arena = runtime.arena();
            let mut children = Vec::new();
            arena.get(root).unwrap().children(&mut children);
            let id = children[0];
            let calendar = (arena.get(id).unwrap() as &dyn std::any::Any)
                .downcast_ref::<CalendarView>()
                .unwrap();
            (id, calendar.day_cell_rect_for_test(next).unwrap())
        };
        let bounds = runtime.bounds_for_test_support().get(id).unwrap();
        assert!(bounds.origin.x > 0.0 && bounds.origin.y > 0.0);
        let pos = Point::new(
            bounds.origin.x + cell.origin.x + cell.size.width * 0.5,
            bounds.origin.y + cell.origin.y + cell.size.height * 0.5,
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(selected.peek(), next);
    });
}
