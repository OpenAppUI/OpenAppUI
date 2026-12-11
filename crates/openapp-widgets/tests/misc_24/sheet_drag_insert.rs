//! Native insertion intent uses the release-time chord and one frozen host command.
use openapp_a11y::AxRole;
use openapp_geo::{Point, Size};
use openapp_grid::engine::{AxisMetrics, Selection2D};
use openapp_model::{CellAddr, CellContent, CellRect, CellValue, SparseGridModel};
use openapp_platform::{headless::HeadlessHarness, query::Query, Key, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{SheetInteractionPolicy, SheetMoveCommand, SheetMoveMode, SheetView};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};
type Calls = Rc<RefCell<Vec<(CellAddr, SheetMoveMode)>>>;
struct Host(Calls);
struct Command(Calls);
impl SheetMoveCommand for Command {
    fn commit(self: Box<Self>, target: CellAddr) {
        self.commit_with_mode(target, SheetMoveMode::Replace);
    }
    fn supports_mode(&self, _: SheetMoveMode) -> bool {
        true
    }
    fn commit_with_mode(self: Box<Self>, target: CellAddr, mode: SheetMoveMode) {
        self.0.borrow_mut().push((target, mode));
    }
}
impl SheetInteractionPolicy for Host {
    fn prepare_move(&self, _: CellRect) -> Option<Box<dyn SheetMoveCommand>> {
        Some(Box::new(Command(self.0.clone())))
    }
}
fn bounds(h: &mut HeadlessHarness<WidgetApp>, row: usize, col: usize) -> openapp_geo::Rect {
    h.find(Query::role(AxRole::Cell, None))
        .into_ax()
        .into_iter()
        .find(|n| n.node.state.row_index == Some(row) && n.node.state.col_index == Some(col))
        .unwrap()
        .bounds
        .unwrap()
}
#[test]
fn insertion_modes_preserve_whole_axis_and_obey_final_modifiers_without_clipboard_or_model_writes()
{
    on_main(|| {
        for axis in [None, Some(true), Some(false)] {
            let data = Rc::new(SparseGridModel::new());
            data.set_cell(
                CellAddr::new(1, 1),
                CellContent::Value(CellValue::Text("kept".into())),
            );
            let model = data.clone();
            let mut selected = Selection2D::default();
            match axis {
                Some(true) => selected.select_row(1),
                Some(false) => selected.select_col(1),
                None => selected.click(CellAddr::new(1, 1)),
            }
            let selection = Signal::new(selected.clone());
            let selection_root = selection.clone();
            let calls: Calls = Default::default();
            let root_calls = calls.clone();
            let app = WidgetApp::new(move || {
                WidgetApp::root(
                    SheetView::from_shared_model(model.clone())
                        .row_axis(AxisMetrics::new(100, 30.))
                        .col_axis(AxisMetrics::new(100, 80.))
                        .selection(selection_root.clone())
                        .interaction_policy(Rc::new(Host(root_calls.clone())))
                        .drag_move(true)
                        .width(500.)
                        .height(300.),
                )
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 500.,
                height: 300.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            let cell = bounds(&mut h, 1, 1);
            let start = if axis == Some(false) {
                Point::new(cell.origin.x + 2., cell.origin.y + 12.)
            } else {
                Point::new(cell.origin.x + 12., cell.origin.y + 2.)
            };
            let down = Point::new(start.x + 80., start.y + 90.);
            let right = Point::new(start.x + 160., start.y + 60.);
            for (end, expected) in [
                (down, SheetMoveMode::InsertDown),
                (right, SheetMoveMode::InsertRight),
            ] {
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: start,
                        button: MouseButton::Left,
                        modifiers: Modifiers::SHIFT,
                        click_count: 1,
                    }
                    .build(),
                );
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: end,
                        modifiers: Modifiers::SHIFT,
                    }
                    .build(),
                );
                assert!(calls.borrow().is_empty());
                h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: end,
                        button: MouseButton::Left,
                        modifiers: Modifiers::SHIFT,
                    }
                    .build(),
                );
                h.tick_until_idle();
                let calls_now = std::mem::take(&mut *calls.borrow_mut());
                assert_eq!(calls_now.len(), 1, "axis {axis:?}");
                assert_eq!(
                    calls_now[0].1,
                    axis.map_or(expected, |rows| if rows {
                        SheetMoveMode::InsertDown
                    } else {
                        SheetMoveMode::InsertRight
                    })
                );
                assert_eq!(selection.peek(), selected);
                assert_eq!(data.occupied_cell_count(), 1);
            }
            // No pointer move after changing Shift: release itself is authoritative.
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: start,
                    button: MouseButton::Left,
                    modifiers: Modifiers::SHIFT,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: down,
                    modifiers: Modifiers::SHIFT,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: down,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.tick_until_idle();
            assert_eq!(calls.borrow_mut().pop().unwrap().1, SheetMoveMode::Replace);
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: start,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: down,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: down,
                    button: MouseButton::Left,
                    modifiers: Modifiers::SHIFT,
                }
                .build(),
            );
            h.tick_until_idle();
            assert_ne!(calls.borrow_mut().pop().unwrap().1, SheetMoveMode::Replace);
            // Unsupported chords must never degrade into a destructive move.
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: start,
                    button: MouseButton::Left,
                    modifiers: Modifiers::SHIFT,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: down,
                    modifiers: Modifiers::SHIFT,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: down,
                    button: MouseButton::Left,
                    modifiers: Modifiers::CMD,
                }
                .build(),
            );
            h.tick_until_idle();
            assert!(calls.borrow().is_empty());
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: start,
                    button: MouseButton::Left,
                    modifiers: Modifiers::SHIFT,
                    click_count: 1,
                }
                .build(),
            );
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: down,
                    modifiers: Modifiers::SHIFT,
                }
                .build(),
            );
            h.press_key(Key::Escape);
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: down,
                    button: MouseButton::Left,
                    modifiers: Modifiers::SHIFT,
                }
                .build(),
            );
            h.tick_until_idle();
            assert!(calls.borrow().is_empty());
            assert_eq!(selection.peek(), selected);
        }
    });
}

#[test]
fn existing_commands_only_support_replacement_and_insertion_never_falls_back_to_commit() {
    struct Legacy(Calls);
    impl SheetMoveCommand for Legacy {
        fn commit(self: Box<Self>, target: CellAddr) {
            self.0.borrow_mut().push((target, SheetMoveMode::Replace));
        }
    }
    let calls: Calls = Default::default();
    assert!(!Legacy(calls.clone()).supports_mode(SheetMoveMode::InsertDown));
    assert!(!Legacy(calls.clone()).supports_mode(SheetMoveMode::InsertRight));
    assert!(Legacy(calls.clone()).supports_mode(SheetMoveMode::Replace));
    for mode in [
        SheetMoveMode::Copy,
        SheetMoveMode::InsertCopyDown,
        SheetMoveMode::InsertCopyRight,
    ] {
        assert!(!Legacy(calls.clone()).supports_mode(mode));
    }
    Box::new(Legacy(calls.clone()))
        .commit_with_mode(CellAddr::new(1, 1), SheetMoveMode::InsertDown);
    assert!(calls.borrow().is_empty());
    Box::new(Legacy(calls.clone())).commit_with_mode(CellAddr::new(1, 1), SheetMoveMode::Replace);
    assert_eq!(
        *calls.borrow(),
        vec![(CellAddr::new(1, 1), SheetMoveMode::Replace)]
    );
}
