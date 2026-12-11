//! Additional native current-object original, child of current_native fixtures.
//! Outside/unregistered/uncompiled/unexecuted; requires checked C2a first.
use super::*;
use openapp_geo::space::Local;
use openapp_paint::{Color, Paint};
use openapp_text::{
    DocEmbedEvent, DocObjectRenderer, ObjectId, ObjectMeasureCtx, StyledString, StyledTextModel,
};
use std::cell::Cell;

#[derive(Clone, Default)]
struct ObjectRecorder {
    measures: Rc<Cell<usize>>,
    configuration: Rc<Cell<u64>>,
    handles: Rc<Cell<usize>>,
    bounds: Rc<Cell<Option<Rect<Committed>>>>,
    hover: openapp_widgets::DocHoverReporter,
}
impl DocObjectRenderer for ObjectRecorder {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), self.configuration.get())
    }
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        Size {
            width: 40.0,
            height: 10.0,
        }
    }
    fn paint(
        &self,
        payload: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        assert_eq!(*payload.downcast_ref::<u64>().unwrap(), 7);
        assert_eq!(bounds, Rect::new(0.0, 0.0, 40.0, 10.0));
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(170, 31, 223)));
    }
    fn handle(
        &self,
        payload: &dyn Any,
        _: &mut openapp_widget::EventCtx<'_>,
        event: &UiEvent<Committed>,
        bounds: Rect<Committed>,
    ) -> DocEmbedEvent {
        if !matches!(event, UiEvent::MouseDown { .. }) {
            return DocEmbedEvent::Ignored;
        }
        assert_eq!(*payload.downcast_ref::<u64>().unwrap(), 7);
        self.handles.set(self.handles.get() + 1);
        self.bounds.set(Some(bounds));
        DocEmbedEvent::Handled
    }
}
fn object_scene() -> (Scene, ObjectRecorder, ObjectId, usize) {
    openapp_text::install_default_text_model_registry_factory();
    let mut story = StyledString::with_text("MMMM ".repeat(16), RichStyle::plain());
    let object_byte = story.as_str().len();
    let id = story.insert_object(BytePos(object_byte), Rc::new(7_u64));
    let end = story.as_str().len();
    story.replace_styled(
        BytePos(end)..BytePos(end),
        &" MMMM".repeat(40),
        RichStyle::plain(),
    );
    let source = story.as_str().to_owned();
    let mut model = RichDocModel::new();
    let table = model.push_table(1, 1);
    let mut cell = StyledParagraphCell::default();
    cell.paras[0].text = story;
    assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
    assert!(model.set_page_setup(
        (openapp_text::PageSetup::default())
            .with_column_rule(None)
            .with_columns(Default::default())
            .with_page_width(300.0)
            .with_page_height(140.0)
            .with_margin_top(20.0)
            .with_margin_bottom(20.0)
            .with_margin_left(20.0)
            .with_margin_right(20.0)
            .with_column_count(1)
            .with_column_gap(0.0)
    ));
    model.push_paragraph("parked body", RichStyle::plain());
    let model = SharedRichDocModel::new(model);
    let recorder = ObjectRecorder::default();
    let area = rich_doc_area_shared(model.clone())
        .font_size(16.0)
        .paged(true)
        .object_renderer(recorder.clone())
        .with_hover_reporter(recorder.hover.clone());
    let controller = area.controller().clone();
    let handle = area.handle();
    handle.set_spellcheck(false);
    let mut h = openapp_widgets_testkit::MountSpec::new(Size {
        width: 700.0,
        height: 240.0,
    })
    .install(WidgetApp::new_once(move || WidgetApp::root(area)));
    assert!(handle.page_count().unwrap() > 3);
    let bounds = {
        let runtime = h.app().runtime(WindowId::MAIN).unwrap();
        let tree = runtime.publish_full_ax_tree();
        tree.nodes
            .iter()
            .find(|(_, node)| {
                node.role() == accesskit::Role::Cell
                    && node.row_index() == Some(0)
                    && node.column_index() == Some(0)
            })
            .unwrap()
            .1
            .bounds()
            .unwrap()
    };
    h.click_at(Point::new(
        bounds.x0 as f32 + 20.0,
        bounds.y0 as f32 + TABLE_CELL_PADDING + 8.0,
    ));
    h.tick_until_idle();
    assert_eq!(
        handle.active_cell(),
        Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
    );
    let runtime = h.app_mut().runtime_mut(WindowId::MAIN).unwrap();
    let root = runtime.root().unwrap();
    let start = openapp_a11y::AxTextPosition::new(0, 0);
    queue_ax_selection(runtime, root, start, start);
    h.tick_until_idle();
    assert!(matches!(handle.edit_state().selection.caret,DocAddress::Cell {pos,..}if pos.0==0));
    (
        Scene {
            h,
            model,
            handle,
            controller,
            table,
            source,
            ime: Rc::new(RefCell::new(Vec::new())),
        },
        recorder,
        id,
        object_byte,
    )
}
#[test]
fn current_original_object_hover_and_dispatch_share_its_later_fixed_native_window() {
    on_main(|| {
        let (mut scene, recorder, id, object_byte) = object_scene();
        let before = committed(&scene);
        let fixed = destinations(&scene);
        let version = scene.model.revision();
        let parked = scene.handle.caret();
        let marked = "WWWW ".repeat(6);
        scene.h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.clone(),
            cursor: Some((marked.len(), marked.len())),
        });
        scene.h.tick_until_idle();
        let shape = current(&scene);
        let height = shape.line_box(0).1;
        assert!(height > 0.0);
        assert!(
            (0..shape.line_count()).all(|line| (shape.line_box(line).1 - height).abs() < 0.01),
            "actual small native object retains the uniform published native line advance"
        );
        for destination in fixed.iter().take(fixed.len() - 1) {
            assert!(
                (destination.height - 2.0 * TABLE_CELL_PADDING - destination.count as f32 * height)
                    .abs()
                    < 0.01
            );
        }
        let byte = object_byte + marked.len();
        let line = (0..shape.line_count())
            .find(|line| shape.line_range(*line).contains(&byte))
            .unwrap();
        let destination = fixed
            .iter()
            .rev()
            .find(|destination| destination.first <= line)
            .unwrap();
        assert!(destination.page>0&&destination.page+1<scene.handle.page_count().unwrap(),
            "actual current object lies in a real later fixed destination, away from terminal overflow");
        scene.handle.scroll_to_page(destination.page);
        scene.h.tick_until_idle();
        let native = shape.placeholder_rects()[0];
        assert_eq!(
            native.size,
            Size {
                width: 40.0,
                height: 10.0
            }
        );
        let page = card(&scene, destination.page);
        let bounds = Rect::<Committed>::new(
            page.origin.x + destination.x + native.origin.x,
            page.origin.y + destination.y + native.origin.y - shape.line_box(destination.first).0,
            40.0,
            10.0,
        );
        let point = Point::new(bounds.origin.x + 20.0, bounds.origin.y + 5.0);
        assert!(point.y >= 0.0 && point.y < 240.0);
        let measures = recorder.measures.get();
        scene
            .h
            .dispatch_event(&openapp_platform::input_recipe::MouseMove::new(point).build());
        scene.h.tick_until_idle();
        openapp_widgets_testkit::dump(
            &mut scene.h,
            "f9c-current-object-later-native-window-original",
        )
        .unwrap();
        let target = recorder.hover.target();
        assert!(target.as_ref().is_some_and(|target|target.object==Some(id)&&target.cell==Some(CellAddr::new(0,0))),
            "current original object hover must use its later fixed native destination; actual={target:?}");
        assert_eq!(
            recorder.measures.get(),
            measures,
            "hover only borrows accepted current native geometry"
        );
        assert_eq!(committed(&scene), before);
        assert_eq!(scene.model.revision(), version);
        assert_eq!(scene.handle.caret(), parked);
        scene.h.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: point,
                button: openapp_platform::MouseButton::Left,
                modifiers: openapp_platform::Modifiers::NONE,
                click_count: 2,
            }
            .build(),
        );
        scene
            .h
            .dispatch_event(&openapp_platform::input_recipe::MouseUp::new(point).build());
        scene.h.tick_until_idle();
        assert_eq!(
            recorder.handles.get(),
            1,
            "ordinary commit barrier then exact original object dispatch"
        );
        let actual = recorder.bounds.get().unwrap();
        assert!(
            (actual.origin.x - bounds.origin.x).abs() < 0.5
                && (actual.origin.y - bounds.origin.y).abs() < 0.5
                && actual.size == bounds.size
        );
        let current = scene
            .model
            .borrow_untracked()
            .block(0)
            .as_table()
            .unwrap()
            .cell_or_default(0, 0);
        assert_eq!(current.flat_text(), marked.clone() + &scene.source);
        assert_eq!(current.paras[0].text.objects().next().unwrap().0, id);
        drop(current);
        assert!(scene.handle.undo());
        scene.h.tick_until_idle();
        assert!(!scene.handle.undo());
        assert_eq!(
            scene
                .model
                .borrow_untracked()
                .block(0)
                .as_table()
                .unwrap()
                .cell_or_default(0, 0)
                .flat_text(),
            scene.source
        );
        assert_eq!(scene.handle.caret(), parked);
    });
}

#[path = "f9c_current_max_originals.rs"]
mod max_native;

#[path = "f9c_current_edge_originals.rs"]
mod edges;
