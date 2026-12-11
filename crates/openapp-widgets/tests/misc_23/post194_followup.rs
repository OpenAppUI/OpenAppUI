use openapp_geo::space::{Committed, Rect};
use openapp_text::{FindMatch, FindOptions, Findable};
use openapp_widget::{FindScope, PaintCtx, Renderable, Widget, WidgetArena, WidgetInternals};
use std::{cell::RefCell, rc::Rc};
struct Target(Rc<RefCell<Option<FindMatch>>>);
impl Renderable for Target {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Target {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn as_findable(&self) -> Option<&dyn Findable> {
        Some(self)
    }
}
impl Findable for Target {
    fn find(&self, q: &str, _: FindOptions) -> Vec<FindMatch> {
        if q == "foo" {
            vec![FindMatch::bytes(0..3)]
        } else {
            vec![]
        }
    }
    fn highlight_match(&self, m: FindMatch) {
        *self.0.borrow_mut() = Some(m);
    }
    fn clear_find_highlights(&self) {
        *self.0.borrow_mut() = None;
    }
}
#[test]
fn focused_target_retires_highlight() {
    openapp_test_worker::on_main(|| {
        for scope in [FindScope::FocusedTarget, FindScope::Page] {
            let active = Rc::new(RefCell::new(None));
            let mut arena = WidgetArena::new();
            let (id, _) = arena.insert(Box::new(Target(active.clone())));
            arena.set_window_root(Some(id));
            let mut owner = openapp_widgets::find_bar_surface(&arena, Some(id));
            let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
                owner.as_mut().as_find_bar_overlay_mut().unwrap(),
            );
            bar.set_find_scope(scope);
            bar.set_search_query(&arena, "foo");
            assert!(active.borrow().is_some());
            bar.set_search_query(&arena, "bar");
            assert_eq!(bar.match_count_for_test(), 0);
            assert!(
                active.borrow().is_none(),
                "no-match queries retire the previous highlight"
            );
            bar.set_search_query(&arena, "");
            assert!(
                active.borrow().is_none(),
                "empty queries retire the previous highlight"
            );
            bar.set_search_query(&arena, "foo");
            assert!(active.borrow().is_some());
            bar.dismiss(&arena);
            assert!(active.borrow().is_none());
        }
    });
}

struct Node(Rc<RefCell<Vec<&'static str>>>);
impl Renderable for Node {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Node {
    fn cancel_pointer_gesture(&self) {
        self.0.borrow_mut().push("cancel");
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl openapp_scene::SceneNode for Node {
    fn scene_bounds(&self) -> Rect<openapp_geo::space::Local> {
        Rect::new(0.0, 0.0, 20.0, 20.0)
    }
    fn paint_scene(
        &self,
        _: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _: Rect<openapp_geo::space::Local>,
    ) {
    }
    fn handle_scene(
        &self,
        _: &mut openapp_widget::EventCtx<'_>,
        e: &openapp_platform::UiEvent<openapp_geo::space::Local>,
    ) -> openapp_platform::EventResult {
        let tag = match e {
            openapp_platform::UiEvent::MouseDown { .. } => "down",
            openapp_platform::UiEvent::MouseMove { .. } => "move",
            openapp_platform::UiEvent::MouseUp { .. } => "up",
            _ => "other",
        };
        self.0.borrow_mut().push(tag);
        openapp_platform::EventResult::Handled
    }
}
#[test]
fn runtime_delivers_each_button_through_capture() {
    openapp_test_worker::on_main(|| {
        use openapp_geo::{space::Point, Size};
        use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
        for button in [MouseButton::Left, MouseButton::Right, MouseButton::Middle] {
            let events = Rc::new(RefCell::new(Vec::new()));
            let mut rt = openapp_widget::Runtime::new(WindowId::MAIN);
            let scene =
                rt.scope_run(|| openapp_scene::SceneView::with_nodes(vec![Node(events.clone())]));
            let (id, _) = rt.insert_dyn_scoped(Box::new(scene));
            rt.set_root(id);
            rt.layout(Size {
                width: 100.0,
                height: 100.0,
            });
            rt.prepare_geometry();
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: Point::new(5.0, 5.0),
                    button,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(200.0, 200.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: Point::new(200.0, 200.0),
                    button,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );

            assert_eq!(&*events.borrow(), &["down", "move", "up"]);
            // Matching release retires capture; later outside movement is ignored.
            events.borrow_mut().clear();
            rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: Point::new(200.0, 200.0),
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            assert!(events.borrow().is_empty());
            for cancellation in [UiEvent::PointerCancelled, UiEvent::FocusLost] {
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: Point::new(5.0, 5.0),
                        button,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build(),
                );
                rt.dispatch_event(&cancellation);
                rt.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: Point::new(200.0, 200.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                assert_eq!(&*events.borrow(), &["down", "cancel"]);
                events.borrow_mut().clear();
            }
        }
    });
}

#[test]
fn sheet_rejects_duplicate_owners_and_allows_reuse_after_drop() {
    openapp_test_worker::on_main(|| {
        use openapp_grid::{ReactiveCells, ReactiveSheetModel};
        use openapp_model::{CellAddr, CellContent, CellValue};
        use openapp_signals::SignalRuntime;
        let cells = Rc::new(ReactiveCells::default());
        let make = || {
            ReactiveSheetModel::new(cells.clone(), |cells, addr, text| {
                cells.set_cell(addr, CellValue::from(text))
            })
            .unwrap()
        };
        let a = Rc::new(make());
        let view = a.clone();
        let second = std::panic::catch_unwind(std::panic::AssertUnwindSafe(make));
        assert!(second.is_err(), "a second structural owner must be refused");
        let at = CellAddr::new(0, 0);
        a.set_input(at, "old");
        a.model().insert_rows(0, 1);
        view.set_input(at, "new");
        SignalRuntime::flush();
        assert_eq!(
            view.model().cell(at),
            Some(CellContent::Value(CellValue::from("new")))
        );
        drop(view);
        drop(a);
        let replacement = make();
        replacement.set_input(at, "replacement");
        SignalRuntime::flush();
        assert_eq!(replacement.source(at).as_deref(), Some("replacement"));
    });
}
