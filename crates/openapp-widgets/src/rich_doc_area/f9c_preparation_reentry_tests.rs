//! Mounted producer control: ordinary public queries refuse native measure reentry.
use super::*;
use openapp_platform::WindowId;
use openapp_text::{DocObjectRenderer, ObjectMeasureCtx};
use openapp_widget::{Styled as _, WidgetApp};
use std::any::Any;

type Probe = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
#[derive(Clone, Default)]
struct Object {
    probe: Probe,
    measures: Rc<Cell<usize>>,
    configuration: Rc<Cell<u64>>,
}
impl DocObjectRenderer for Object {
    fn layout_key(&self) -> (std::any::TypeId, u64) {
        (std::any::TypeId::of::<Self>(), self.configuration.get())
    }
    fn measure(&self, _: &dyn Any, _: &ObjectMeasureCtx) -> Size {
        self.measures.set(self.measures.get() + 1);
        let probe = self.probe.borrow().clone();
        if let Some(probe) = probe {
            probe();
        }
        Size {
            width: 40.0,
            height: 10.0,
        }
    }
    fn paint(
        &self,
        _: &dyn Any,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: Rect<Local>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgb(170, 31, 223)));
    }
    fn describe(&self, _: &dyn Any) -> String {
        "producer native object".into()
    }
}
#[test]
fn native_preedit_measure_refuses_reentrant_public_layout_queries_and_completes_its_outer_owner() {
    openapp_widgets_testkit::on_main(|| {
        openapp_text::install_default_text_model_registry_factory();
        let mut model = RichDocModel::new();
        let table = model.push_table(1, 1);
        let mut text = StyledString::with_text("MMMM MMMM ", RichStyle::plain());
        text.insert_object(BytePos(text.as_str().len()), Rc::new(7_u64));
        let mut cell = openapp_text::StyledParagraphCell::default();
        cell.paras[0].text = text;
        let source_len = cell.flat_text().len();
        assert!(model.set_table_cell(0, CellAddr::new(0, 0), cell));
        assert!(model.set_page_setup(
            (PageSetup::default())
                .with_column_rule(None)
                .with_columns(Default::default())
                .with_page_width(300.0)
                .with_page_height(160.0)
                .with_margin_top(20.0)
                .with_margin_bottom(20.0)
                .with_margin_left(20.0)
                .with_margin_right(20.0)
                .with_column_count(1)
                .with_column_gap(0.0)
        ));
        let source = openapp_text::SharedRichDocModel::new(model);
        let object = Object::default();
        let area = rich_doc_area_shared(source.clone())
            .font_size(16.0)
            .paged(true)
            .object_renderer(object.clone());
        let handle = area.handle();
        handle.set_spellcheck(false);
        let cache = area.preedit_cache.clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(Size {
            width: 700.0,
            height: 400.0,
        })
        .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        let cell = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let tree = runtime.publish_full_ax_tree();
            tree.nodes
                .iter()
                .find(|(_, node)| node.role() == accesskit::Role::Cell)
                .unwrap()
                .1
                .bounds()
                .unwrap()
        };
        h.click_at(Point::new(
            cell.x0 as f32 + TABLE_CELL_PADDING + 0.1,
            cell.y0 as f32 + TABLE_CELL_PADDING + 8.0,
        ));
        h.tick_until_idle();
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(0), CellAddr::new(0, 0)))
        );
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: "first ".into(),
            cursor: Some((6, 6)),
        });
        h.tick_until_idle();
        assert!(handle.caret_rect_signal().peek().is_some());
        assert!(cache.borrow().last_value().is_some());
        let version = source.revision();
        let probes = Rc::new(Cell::new(0));
        let nested = Rc::new(Cell::new(0));
        let observed = probes.clone();
        let called = nested.clone();
        let public = handle.clone();
        let measurements = object.measures.clone();
        let busy = cache.clone();
        *object.probe.borrow_mut() = Some(Rc::new(move || {
            // Initial ordinary preparation is outside this contract. Exercise
            // callbacks inside the native preedit producer and its restore.
            if !busy.borrow().busy() {
                return;
            }
            let before = measurements.get();
            observed.set(observed.get() + 1);
            assert_eq!(public.page_count(), None);
            assert!(public.block_rects(table).is_empty());
            assert!(public
                .with_page_layout(|_| called.set(called.get() + 1))
                .is_none());
            assert_eq!(public.page_layout_status(), None);
            assert_eq!(
                measurements.get(),
                before,
                "ordinary reentry cannot start nested native measure"
            );
        }));
        object.configuration.set(u64::MAX);
        let marked = "WWWW WWWW WWWW ";
        h.dispatch_event(&UiEvent::ImeComposition {
            preedit: marked.into(),
            cursor: Some((marked.len(), marked.len())),
        });
        h.tick_until_idle();
        object.probe.borrow_mut().take();
        assert!(
            probes.get() > 0,
            "real native measure callback must reach the Busy producer"
        );
        assert_eq!(
            nested.get(),
            0,
            "refused public page callback cannot execute"
        );
        assert!(!cache.borrow().busy());
        let native = {
            let runtime = h.app().runtime(WindowId::MAIN).unwrap();
            let arena = runtime.arena();
            let area = (arena.get(runtime.root().unwrap()).unwrap() as &dyn Any)
                .downcast_ref::<RichDocArea>()
                .unwrap();
            area.preedit_paragraph_for_test()
                .expect("outer producer publishes actual native paragraph")
        };
        assert_eq!(native.text_byte_len(), source_len + marked.len());
        assert!(native.line_count() > 0);
        assert!(handle.caret_rect_signal().peek().is_some());
        assert_eq!(
            source.revision(),
            version,
            "composition and refused queries cannot edit the source"
        );
        assert!(
            handle.page_count().is_some(),
            "ordinary public geometry resumes after preparation"
        );
        object.configuration.set(0);
        openapp_widgets_testkit::dump(&mut h, "f9c-native-producer-query-reentry").unwrap();
    });
}
