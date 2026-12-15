use openapp_signals::Signal;
#[test]
fn quantization_preserves_finite_endpoint_increment() {
    openapp_test_worker::on_main(|| {
        let value = Signal::new(0.0f32);
        let slider = openapp_widgets::slider(value.clone())
            .range(-100_000_000.0, 1.0)
            .step(1.0);
        slider.step_by_for_test(1);
        assert_eq!(value.peek(), 1.0, "increment reaches one");
        let value = Signal::new(0.0f32);
        let dial = openapp_widgets::dial(value.clone())
            .range(-100_000_000.0, 1.0)
            .step(1.0);
        dial.step_by_for_test(1);
        assert_eq!(value.peek(), 1.0, "same quantizer in Dial");
        let range = openapp_widgets::range_slider(Signal::new((0.0, 1.0)))
            .range(-100_000_000.0, 1.0)
            .step(1.0);
        assert_eq!(
            range.clamp_quantize_for_test(1.0),
            1.0,
            "valid finite max is retained"
        );
    });
}
#[test]
fn gap_clamping_preserves_step_grid() {
    openapp_test_worker::on_main(|| {
        let value = Signal::new((20.0, 40.0));
        let slider = openapp_widgets::range_slider(value.clone())
            .range(0.0, 100.0)
            .step(10.0)
            .min_distance(15.0);
        slider.focus_thumb_for_test(true);
        slider.key_step_for_test(1);
        assert_eq!(value.peek(), (20.0, 40.0), "lower thumb stays on its grid");
    });
}

use openapp_geo::{
    space::{Committed, Local, Point, Rect},
    Size,
};
use openapp_platform::{Modifiers, MouseButton, UiEvent, WindowId};
use openapp_widget::{EventCtx, EventResult, PaintCtx, Renderable, Runtime, Widget};
use std::{cell::RefCell, rc::Rc};
struct Node(Rc<RefCell<Vec<&'static str>>>);
impl Renderable for Node {
    fn paint(&self, _: &mut PaintCtx<'_>, _: Rect<Committed>) {}
}
impl Widget for Node {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn cancel_pointer_gesture(&self) {
        self.0.borrow_mut().push("cancel");
    }
}
impl openapp_scene::SceneNode for Node {
    fn scene_bounds(&self) -> Rect<Local> {
        Rect::new(0.0, 0.0, 20.0, 20.0)
    }
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
    fn handle_scene(&self, _: &mut EventCtx<'_>, event: &UiEvent<Local>) -> EventResult {
        self.0.borrow_mut().push(match event {
            UiEvent::MouseDown { .. } => "down",
            UiEvent::MouseMove { .. } => "move",
            UiEvent::MouseUp { .. } => "up",
            _ => "other",
        });
        EventResult::Handled
    }
}
struct Projection {
    view: openapp_scene::SceneView<Node>,
    node: Rc<Node>,
}
impl Renderable for Projection {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.view.paint_nodes(ctx, bounds, vec![self.node.clone()]);
    }
}
impl Widget for Projection {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(
            Size {
                width: 100.0,
                height: 100.0,
            }
            .into(),
        )
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.view.geometry()
    }
    fn mount(&self, ctx: &openapp_widget::MountCtx<'_>) {
        self.view.mount(ctx);
    }
    fn prepare_geometry(&self, ctx: &openapp_widget::GeometryCtx<'_>, bounds: Rect<Committed>) {
        self.view.prepare_geometry(ctx, bounds);
    }
    fn handle(&self, ctx: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        self.view.handle(ctx, event)
    }
    fn cancel_pointer_gesture(&self) {
        self.view.cancel_pointer_gesture();
    }
}
#[test]
fn scene_projection_repaint_preserves_active_drag() {
    openapp_test_worker::on_main(|| {
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut rt = Runtime::new(WindowId::MAIN);
        let projection = rt.scope_run(|| Projection {
            view: openapp_scene::SceneView::new(),
            node: Rc::new(Node(events.clone())),
        });
        let (id, _) = rt.insert_dyn_scoped(Box::new(projection));
        rt.set_root(id);
        rt.layout(Size {
            width: 100.0,
            height: 100.0,
        });
        let mut painter = openapp_paint::test_support::MockPainter::new().retains_content(false);
        rt.paint(&mut painter);
        rt.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(5.0, 5.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        assert_eq!(&*events.borrow(), &["down"]);
        rt.paint(&mut painter);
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
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert_eq!(
            &*events.borrow(),
            &["down", "move", "up"],
            "repainting retained nodes preserves capture"
        );
    });
}

use openapp_model::{OrderSnapshot, Selection, SelectionMode};

#[test]
fn sparse_range_counts_keys_and_toggle_preserves_tail() {
    let mut selection = Selection::new(SelectionMode::MultipleWithModifier);
    selection.select_only(1u32);
    selection.shift_click(2, OrderSnapshot::indexed(vec![Some(1), None, Some(2)]));
    assert_eq!(selection.iter().collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(selection.len(), 2, "holes are not selected keys");
    selection.modifier_click(1);
    assert!(selection.contains(&2), "toggling 1 preserves selected 2");
    assert_eq!(selection.len(), 1);
    assert_eq!(selection.first(), Some(&2));
}

#[test]
fn pruning_clears_vanished_unselected_anchor() {
    openapp_test_worker::on_main(|| {
        let mut selection = Selection::new(SelectionMode::MultipleWithModifier);
        selection.select_only(1u32);
        selection.modifier_click(2);
        selection.modifier_click(2);
        assert_eq!(selection.iter().collect::<Vec<_>>(), vec![1]);
        let selection = Signal::new(selection);
        assert!(Selection::retain_present(&selection, |key: &u32| *key == 1));
        assert_eq!(selection.peek().anchor(), None, "absent anchor is pruned");
    });
}

#[test]
fn replacing_options_clears_combobox_highlight() {
    openapp_test_worker::on_main(|| {
        let text = Signal::new(String::new());
        let options = Signal::new(vec!["Alice".to_string(), "Bob".to_string()]);
        let combo = openapp_widgets::combobox(text.clone())
            .options(options.clone())
            .option_label(|s: &String| s.clone());
        combo.set_highlighted_index_for_test(Some(0));
        options.set(vec!["Carol".to_string(), "Bob".to_string()]);
        combo.__dispatch_enter_for_test();
        assert_eq!(
            text.peek(),
            "",
            "Enter cannot commit a replacement candidate"
        );
        assert_eq!(combo.cursor_signal().peek(), None);
        combo.set_highlighted_index_for_test(Some(0));
        combo.__dispatch_enter_for_test();
        assert_eq!(
            text.peek(),
            "Carol",
            "explicitly selecting the new pool works"
        );
    });
}

#[test]
fn range_gap_rounds_upper_thumb_outward_and_keeps_domain_endpoint() {
    openapp_test_worker::on_main(|| {
        let value = Signal::new((20.0, 40.0));
        let slider = openapp_widgets::range_slider(value.clone())
            .range(0.0, 95.0)
            .step(10.0)
            .min_distance(15.0);
        slider.focus_thumb_for_test(false);
        slider.key_step_for_test(-1);
        assert_eq!(value.peek(), (20.0, 40.0));
        for _ in 0..8 {
            slider.key_step_for_test(1);
        }
        assert_eq!(value.peek(), (20.0, 95.0));
    });
}

#[test]
fn sparse_pruning_preserves_keys_past_consecutive_holes() {
    openapp_test_worker::on_main(|| {
        let mut selection = Selection::new(SelectionMode::MultipleWithModifier);
        selection.select_only(1u32);
        selection.shift_click(
            3,
            OrderSnapshot::indexed(vec![Some(1), None, None, Some(2), None, Some(3)]),
        );
        let selection = Signal::new(selection);
        assert!(Selection::retain_present(&selection, |key: &u32| *key != 1));
        assert_eq!(selection.peek().iter().collect::<Vec<_>>(), vec![2, 3]);
        assert_eq!(selection.peek().len(), 2);
        assert_eq!(selection.peek().first(), Some(&2));
        assert_eq!(selection.peek().anchor(), None);
    });
}

#[test]
fn query_filtering_keeps_candidate_identity_without_enter_fallback() {
    openapp_test_worker::on_main(|| {
        let text = Signal::new(String::new());
        let options = Signal::new(vec!["Alice".to_string(), "Carol".to_string()]);
        let combo = openapp_widgets::combobox(text.clone())
            .options(options)
            .option_label(|s: &String| s.clone());
        let selections = Rc::new(RefCell::new(Vec::new()));
        let selected = selections.clone();
        let _subscription = combo
            .selected()
            .subscribe(move |value: &String| selected.borrow_mut().push(value.clone()));
        combo.set_highlighted_index_for_test(Some(0));
        text.set("Al".into());
        combo.filtered_for_test();
        assert_eq!(combo.cursor_signal().peek(), Some(0));
        combo.__dispatch_enter_for_test();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(&*selections.borrow(), &["Alice"]);
        combo.set_highlighted_index_for_test(Some(0));
        text.set("Carol".into());
        combo.__dispatch_enter_for_test();
        openapp_signals::SignalRuntime::flush();
        assert_eq!(
            &*selections.borrow(),
            &["Alice"],
            "retired highlight must not fall through to exact match"
        );
    });
}
