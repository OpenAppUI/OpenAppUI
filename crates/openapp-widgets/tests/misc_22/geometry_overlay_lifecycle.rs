//! Popup geometry must commit independently of drawing, including teardown.
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Affine, Point, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent, WindowId};
use openapp_signals::Signal;
use openapp_widget::{
    EventCtx, GeometryBounds, PaintCtx, Popup, PopupAnchor, PopupDismissReason, PopupId,
    Renderable, Runtime, Widget,
};
use openapp_widgets_testkit::on_main;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};
const POPUP_SIZE: Size = Size {
    width: 80.0,
    height: 40.0,
};
type Receipts = Rc<RefCell<Vec<(u32, Rect)>>>;

struct Canvas(Affine);
impl Renderable for Canvas {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Canvas {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform({
            let input_0 = self.0;
            openapp_widget::MappingValue::computed(move |_bounds| input_0)
        })
    }
}
struct PopupContent {
    measures: Option<Rc<Cell<usize>>>,
    token: u32,
    bounds: GeometryBounds,
    received: Receipts,
}
impl Renderable for PopupContent {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for PopupContent {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        if let Some(measures) = &self.measures {
            measures.set(measures.get() + 1);
        }
        Some(openapp_widget::IntrinsicSize::rigid(POPUP_SIZE))
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.bounds))
    }
    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        if matches!(event, UiEvent::MouseDown { .. }) {
            self.received.borrow_mut().push((
                self.token,
                self.bounds
                    .get()
                    .expect("popup input needs prepared bounds"),
            ));
            EventResult::Handled
        } else {
            EventResult::Ignored
        }
    }
}
fn runtime(transform: Affine) -> Runtime {
    let mut runtime = Runtime::new(WindowId::MAIN);
    let (root, _) = runtime.insert_dyn_scoped(Box::new(Canvas(transform)));
    runtime.set_root(root);
    runtime.layout(VIEWPORT);
    runtime
}
fn open(
    runtime: &mut Runtime,
    token: u32,
    at: Point,
    received: &Receipts,
) -> (PopupId, Signal<PopupAnchor>) {
    // Bind the fixture's own anchor signal.
    let anchor = Signal::new(PopupAnchor::AtPoint(at));
    let popup = runtime.scope_run(|| {
        Popup::new(PopupContent {
            measures: None,
            token,
            bounds: GeometryBounds::default(),
            received: received.clone(),
        })
        .anchor(anchor.clone())
        .dismiss_on_outside_click(false)
    });
    (
        runtime.push_popup(popup, openapp_widget::OverlayOrigin::Window),
        anchor,
    )
}

fn approx_origin(rect: Rect, expected: Point) {
    assert!(
        (rect.origin.x - expected.x).abs() < 0.01 && (rect.origin.y - expected.y).abs() < 0.01,
        "expected origin {expected:?}, got {rect:?}"
    );
}

#[test]
fn open_dismiss_and_replace_excludes_stale_popup_before_paint() {
    on_main(|| {
        let mut runtime = runtime(Affine::IDENTITY);
        let received = Rc::new(RefCell::new(Vec::new()));
        let origin = openapp_geo::space::Point::new(20.0, 20.0);
        let point = openapp_geo::space::Point::new(30.0, 30.0);
        let (first, _) = open(&mut runtime, 1, origin, &received);
        // First input itself must prepare the newly mounted popup.
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = point;
            let runtime: &mut Runtime = __w606_input_0;
            let at: Point = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        assert_eq!(received.borrow().len(), 1);
        assert_eq!(received.borrow()[0].0, 1);
        approx_origin(received.borrow()[0].1, origin);
        let mut first_children = Vec::new();
        runtime
            .arena()
            .get(first.widget_id())
            .unwrap()
            .children(&mut first_children);
        assert!(
            !first_children.is_empty(),
            "fixture contains real popup content"
        );
        assert!(runtime.dismiss_popup(first, PopupDismissReason::Programmatic));
        let (second, _) = open(&mut runtime, 2, origin, &received);
        assert_ne!(first, second);
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = point;
            let runtime: &mut Runtime = __w606_input_0;
            let at: Point = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        assert_eq!(
            received.borrow().iter().map(|r| r.0).collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert!(
            runtime
                .bounds_for_test_support()
                .get(first.widget_id())
                .is_none(),
            "removed popup cannot retain queryable geometry"
        );
        for child in first_children {
            assert!(
                runtime.bounds_for_test_support().get(child).is_none(),
                "removed content cannot retain queryable geometry"
            );
        }
        assert_eq!(runtime.popup_stack_topmost_id(), Some(second));
        assert!(runtime.dismiss_popup(second, PopupDismissReason::Programmatic));
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = point;
            let runtime: &mut Runtime = __w606_input_0;
            let at: Point = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        assert_eq!(
            received.borrow().len(),
            2,
            "dismissed popup must never receive later input"
        );
    });
}

#[test]
fn changing_anchor_repositions_popup_before_next_input_without_paint() {
    on_main(|| {
        let mut runtime = runtime(Affine::IDENTITY);
        let received = Rc::new(RefCell::new(Vec::new()));
        let (popup, anchor) = open(
            &mut runtime,
            1,
            openapp_geo::space::Point::new(20.0, 20.0),
            &received,
        );
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = openapp_geo::space::Point::new(30.0, 30.0);
            let runtime: &mut Runtime = __w606_input_0;
            let at: Point = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        assert_eq!(received.borrow().len(), 1);
        let moved = openapp_geo::space::Point::new(180.0, 70.0);
        anchor.set(PopupAnchor::AtPoint(moved));
        // No explicit preparation, layout, tick or paint between write and input.
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = openapp_geo::space::Point::new(190.0, 80.0);
            let runtime: &mut Runtime = __w606_input_0;
            let at: Point = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        assert_eq!(
            received.borrow().len(),
            2,
            "new anchor must be hittable immediately"
        );
        approx_origin(received.borrow()[1].1, moved);
        approx_origin(
            runtime
                .bounds_for_test_support()
                .get(popup.widget_id())
                .unwrap(),
            moved,
        );
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = openapp_geo::space::Point::new(30.0, 30.0);
            let runtime: &mut Runtime = __w606_input_0;
            let at: Point = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        assert_eq!(
            received.borrow().len(),
            2,
            "vacated anchor must no longer hit popup content"
        );
    });
}

#[test]
fn detached_popup_does_not_inherit_document_root_transform() {
    on_main(|| {
        let mut runtime = runtime(Affine::scale(2.0, 3.0));
        let received = Rc::new(RefCell::new(Vec::new()));
        let origin = openapp_geo::space::Point::new(160.0, 60.0);
        let (_popup, _) = open(&mut runtime, 1, origin, &received);
        {
            let __w606_input_0 = &mut runtime;
            let __w606_input_1 = openapp_geo::space::Point::new(170.0, 70.0);
            let runtime: &mut Runtime = __w606_input_0;
            let at: Point = __w606_input_1;

            runtime.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: at,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
        };
        assert_eq!(
            received.borrow().len(),
            1,
            "popup is an independent window-space interaction root"
        );
        approx_origin(received.borrow()[0].1, origin);
        assert_eq!(received.borrow()[0].1.size, POPUP_SIZE);
    });
}

#[test]
fn unchanged_popup_preparation_does_not_repeat_measurement_before_paint() {
    on_main(|| {
        let mut rt = runtime(Affine::IDENTITY);
        let measures = Rc::new(Cell::new(0));
        let popup = rt.scope_run(|| {
            Popup::new(PopupContent {
                measures: Some(measures.clone()),
                token: 1,
                bounds: GeometryBounds::default(),
                received: Rc::new(RefCell::new(Vec::new())),
            })
            .anchor(PopupAnchor::AtPoint(openapp_geo::space::Point::new(
                20.0, 20.0,
            )))
        });
        rt.push_popup(popup, openapp_widget::OverlayOrigin::Window);
        rt.prepare_geometry();
        let initial = measures.get();
        assert!(initial > 0, "initial popup measurement must run");
        rt.prepare_geometry();
        rt.prepare_geometry();
        assert_eq!(
            measures.get(),
            initial,
            "unpainted dirty bits must not repeat served layout work"
        );
    });
}
