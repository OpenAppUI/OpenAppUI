//! Copy intent and live held cursor follow the gesture owner and final modifiers.
use openapp_a11y::AxRole;
use openapp_geo::{CursorIcon, Platform, Point, Size};
use openapp_grid::engine::{AxisMetrics, Selection2D};
use openapp_model::{CellAddr, CellContent, CellRect, SparseGridModel};
use openapp_platform::{headless::HeadlessHarness, query::Query, Key, Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{Sizable, Styled, WidgetApp};
use openapp_widgets::{
    button, row, SheetInteractionPolicy, SheetMoveCommand, SheetMoveMode, SheetView,
};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};
type Calls = Rc<RefCell<Vec<(CellAddr, SheetMoveMode)>>>;
struct Host {
    calls: Calls,
    initial: Rc<RefCell<Vec<SheetMoveMode>>>,
}
struct Command(Calls);
impl SheetMoveCommand for Command {
    fn commit(self: Box<Self>, at: CellAddr) {
        self.commit_with_mode(at, SheetMoveMode::Replace);
    }
    fn supports_mode(&self, _: SheetMoveMode) -> bool {
        true
    }
    fn commit_with_mode(self: Box<Self>, at: CellAddr, mode: SheetMoveMode) {
        self.0.borrow_mut().push((at, mode));
    }
}
impl SheetInteractionPolicy for Host {
    fn prepare_move_mode(
        &self,
        _: CellRect,
        mode: SheetMoveMode,
    ) -> Option<Box<dyn SheetMoveCommand>> {
        self.initial.borrow_mut().push(mode);
        Some(Box::new(Command(self.calls.clone())))
    }
}
fn cell(h: &mut HeadlessHarness<WidgetApp>, r: usize, c: usize) -> openapp_geo::Rect {
    h.find(Query::role(AxRole::Cell, None))
        .into_ax()
        .into_iter()
        .find(|n| n.node.state.row_index == Some(r) && n.node.state.col_index == Some(c))
        .unwrap()
        .bounds
        .unwrap()
}
fn down(h: &mut HeadlessHarness<WidgetApp>, pos: Point, modifiers: Modifiers) {
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseDown {
            pos,
            button: MouseButton::Left,
            modifiers,
            click_count: 1,
        }
        .build(),
    );
    h.tick_until_idle();
}
fn moved(h: &mut HeadlessHarness<WidgetApp>, pos: Point, modifiers: Modifiers) {
    h.dispatch_event(&openapp_platform::input_recipe::MouseMove { pos, modifiers }.build());
    h.tick_until_idle();
}
fn up(h: &mut HeadlessHarness<WidgetApp>, pos: Point, modifiers: Modifiers) {
    h.dispatch_event(
        &openapp_platform::input_recipe::MouseUp {
            pos,
            button: MouseButton::Left,
            modifiers,
        }
        .build(),
    );
    h.tick_until_idle();
}
#[test]
fn copy_and_insert_copy_are_typed_at_admission_and_final_release_with_a_live_owner_cursor() {
    on_main(|| {
        for explicit in [false, true] {
            let data = Rc::new(SparseGridModel::<CellContent>::new());
            let model = data.clone();
            let mut selected = Selection2D::default();
            selected.click(CellAddr::new(1, 1));
            let selection = Signal::new(selected.clone());
            let selected_root = selection.clone();
            let calls: Calls = Default::default();
            let initial = Rc::new(RefCell::new(Vec::new()));
            let root_calls = calls.clone();
            let root_initial = initial.clone();
            let app = WidgetApp::new(move || {
                let sheet = SheetView::from_shared_model(model.clone())
                    .selection(selected_root.clone())
                    .row_axis(AxisMetrics::new(100, 30.))
                    .col_axis(AxisMetrics::new(100, 80.))
                    .interaction_policy(Rc::new(Host {
                        calls: root_calls.clone(),
                        initial: root_initial.clone(),
                    }))
                    .drag_move(true)
                    .width(300.)
                    .height(250.);
                let parent = row()
                    .child(sheet)
                    .child(button("Other surface").width(300.).height(250.));
                // The sheet has no declared cursor slot. An ancestor's style
                // must not override the actual captured owner's intrinsic icon.
                WidgetApp::root(if explicit {
                    parent.cursor(CursorIcon::Crosshair)
                } else {
                    parent
                })
            });
            let mut h = openapp_widgets_testkit::MountSpec::new(Size {
                width: 600.,
                height: 300.,
            })
            .unpainted()
            .install(app);
            h.tick_until_idle();
            let b = cell(&mut h, 1, 1);
            let start = Point::new(b.origin.x + 12., b.origin.y + 2.);
            let end = Point::new(start.x + 80., start.y + 90.);
            let copy = if Platform::current() == Platform::MacOs {
                Modifiers::ALT
            } else {
                Modifiers::CTRL
            };
            // Establish pointer presentation authority as a real native hover
            // does. No pointer motion occurs after the following press.
            moved(&mut h, start, Modifiers::NONE);
            // A real modifier change without any pointer motion cannot cross
            // the drag threshold or turn a click into source-boundary insertion.
            down(&mut h, start, Modifiers::NONE);
            h.dispatch_event(
                &openapp_platform::input_recipe::ModifiersChanged {
                    modifiers: copy | Modifiers::SHIFT,
                }
                .build(),
            );
            h.tick_until_idle();
            assert_eq!(h.last_resolved_cursor(), CursorIcon::Copy);
            up(&mut h, start, copy | Modifiers::SHIFT);
            assert!(calls.borrow().is_empty());
            initial.borrow_mut().clear();
            for (mods, wanted) in [
                (Modifiers::NONE, SheetMoveMode::Replace),
                (copy, SheetMoveMode::Copy),
                (Modifiers::SHIFT, SheetMoveMode::InsertDown),
                (copy | Modifiers::SHIFT, SheetMoveMode::InsertCopyDown),
            ] {
                down(&mut h, start, mods);
                moved(&mut h, end, mods);
                assert!(calls.borrow().is_empty());
                assert_eq!(
                    h.last_resolved_cursor(),
                    if wanted.is_copy() {
                        CursorIcon::Copy
                    } else {
                        CursorIcon::Move
                    }
                );
                up(&mut h, end, mods);
                assert_eq!(calls.borrow_mut().pop().unwrap().1, wanted);
                assert_eq!(initial.borrow_mut().pop().unwrap(), wanted);
                assert_eq!(selection.peek(), selected);
                assert_eq!(data.occupied_cell_count(), 0);
            }
            // Inserting at the original boundary creates another block, even when
            // the threshold is crossed without entering a different physical cell.
            for rows in [true, false] {
                let within = Point::new(
                    start.x + if rows { 0. } else { 5. },
                    start.y + if rows { 5. } else { 0. },
                );
                down(&mut h, start, copy | Modifiers::SHIFT);
                moved(&mut h, within, copy | Modifiers::SHIFT);
                up(&mut h, within, copy | Modifiers::SHIFT);
                assert_eq!(
                    calls.borrow_mut().pop(),
                    Some((
                        CellAddr::new(1, 1),
                        if rows {
                            SheetMoveMode::InsertCopyDown
                        } else {
                            SheetMoveMode::InsertCopyRight
                        }
                    ))
                );
                assert_eq!(selection.peek(), selected);
            }
            // No MouseMove is emitted: real modifier state alone updates the same
            // held owner's preview/cursor, including outside its hit region.
            down(&mut h, start, Modifiers::NONE);
            moved(&mut h, end, Modifiers::NONE);
            h.dispatch_event(
                &openapp_platform::input_recipe::ModifiersChanged {
                    modifiers: copy | Modifiers::SHIFT,
                }
                .build(),
            );
            h.tick_until_idle();
            assert_eq!(h.last_resolved_cursor(), CursorIcon::Copy);
            up(&mut h, end, copy | Modifiers::SHIFT);
            assert_eq!(
                calls.borrow_mut().pop().unwrap().1,
                SheetMoveMode::InsertCopyDown
            );
            // The pointer is now over a sibling: the held owner's cursor still wins.
            down(&mut h, start, copy);
            moved(&mut h, Point::new(450., 100.), copy);
            assert_eq!(h.last_resolved_cursor(), CursorIcon::Copy);
            moved(&mut h, Point::new(460., 100.), Modifiers::NONE);
            assert_eq!(h.last_resolved_cursor(), CursorIcon::Move);
            up(&mut h, Point::new(460., 100.), copy | Modifiers::SHIFT);
            assert_eq!(
                calls.borrow_mut().pop().unwrap().1,
                SheetMoveMode::InsertCopyRight
            );
            down(&mut h, start, copy);
            moved(&mut h, end, copy);
            h.press_key(Key::Escape);
            up(&mut h, end, copy);
            assert!(calls.borrow().is_empty());
        }
    });
}
