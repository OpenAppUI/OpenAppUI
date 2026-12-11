//! Prepared caret observations update without painting or pointer motion.
use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_text::{BytePos, DocCaret, EditHistory, RichStyle, StyledString};
use openapp_widget::{Runtime, Widget};
use openapp_widgets_testkit::on_main;

#[derive(Clone, Copy)]
enum Kind {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
}
fn make(kind: Kind) -> Box<dyn Widget> {
    use openapp_widgets::*;
    match kind {
        Kind::Field => Box::new(
            text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "abcdefghij".to_string(),
            )))
            .build(),
        ),
        Kind::Area => Box::new(
            text_area(EditHistory::new(openapp_text::GapBuffer::from(
                "abcdefghij".to_string(),
            )))
            .build(),
        ),
        Kind::RichField => Box::new(
            rich_text_field(StyledString::with_text("abcdefghij", RichStyle::plain())).build(),
        ),
        Kind::RichArea => Box::new(
            rich_text_area(StyledString::with_text("abcdefghij", RichStyle::plain())).build(),
        ),
        Kind::Code => Box::new(code_area(EditHistory::new(openapp_text::GapBuffer::from(
            "abcdefghij".to_string(),
        )))),
    }
}
fn runtime() -> Runtime {
    openapp_text::caret::install_default_text_model_registry_factory();
    Runtime::new(WindowId::MAIN)
}
fn local(
    rt: &Runtime,
    id: WidgetId,
) -> Option<openapp_geo::space::Rect<openapp_geo::space::Local>> {
    rt.arena().caret_view_for(id, |v| v.local_rect()).flatten()
}
fn position(rt: &Runtime, id: WidgetId, pos: usize) {
    {
        let arena = rt.arena();
        let widget = arena.get(id).unwrap();
        if let Some(code) = (widget as &dyn std::any::Any)
            .downcast_ref::<openapp_widgets::CodeArea<EditHistory<openapp_text::GapBuffer>>>()
        {
            code.handle().set_caret(pos);
        } else {
            arena
                .caret_view_for(id, |view| view.set_position(pos))
                .unwrap();
        }
    }
    // Derived caret observations settle at the normal reactive boundary;
    // publication must then complete in one existing preparation pass.
    openapp_signals::SignalRuntime::flush();
    // Lane-A closer: the observation is the placement; its USV offset.
    assert_eq!(
        rt.arena().caret_position_signal(id).unwrap().peek().usv,
        pos
    );
}

fn movement(kind: Kind, published: bool) {
    on_main(move || {
        let mut rt = runtime();
        let widget = rt.scope_run(|| make(kind));
        let id = rt.insert_dyn_scoped(widget).0;
        let observation = rt
            .arena()
            .caret_view_for(id, |v| v.prepared_geometry_signal())
            .flatten();
        if published {
            assert_eq!(observation.as_ref().unwrap().peek(), None);
        }
        rt.set_root(id);
        rt.layout(Size {
            width: 500.0,
            height: 220.0,
        });
        position(&rt, id, 1);
        rt.prepare_geometry();
        let before = local(&rt, id).expect("prepared caret without paint");
        if let Some(source) = &observation {
            assert_eq!(source.peek(), Some(before));
        }
        position(&rt, id, 8);
        let walks = rt.geometry_walk_count_for_test();
        let flushes = rt.boundary_flush_count_for_test();
        rt.prepare_geometry();
        let after = local(&rt, id).expect("moved caret without paint");
        assert!(after.origin.x > before.origin.x);
        assert_eq!(rt.geometry_walk_count_for_test(), walks + 1);
        assert_eq!(rt.boundary_flush_count_for_test(), flushes);
        if let Some(source) = &observation {
            assert_eq!(source.peek(), Some(after));
        }
        // Repeating an unchanged preparation cannot demand an additional pass.
        let settled = rt.geometry_walk_count_for_test();
        rt.prepare_geometry();
        assert_eq!(rt.geometry_walk_count_for_test(), settled);
        drop(rt.arena_mut().remove(id));
        assert!(rt.arena().caret_view_for(id, |v| v.local_rect()).is_none());
        if let Some(source) = &observation {
            assert_eq!(source.peek(), None);
        }
    });
}
#[test]
fn field_publication_moves_without_paint() {
    movement(Kind::Field, true);
}
#[test]
fn area_publication_moves_without_paint() {
    movement(Kind::Area, true);
}
#[test]
fn rich_field_publication_moves_without_paint() {
    movement(Kind::RichField, true);
}
#[test]
fn rich_area_publication_moves_without_paint() {
    movement(Kind::RichArea, true);
}
#[test]
fn code_publication_moves_without_paint() {
    movement(Kind::Code, false);
}

#[test]
fn document_content_observation_maps_to_local_and_retires() {
    on_main(|| {
        let mut rt = runtime();
        let widget = rt.scope_run(|| {
            let mut model = openapp_text::RichDocModel::new();
            for _ in 0..30 {
                model.push_paragraph("abcdefghij", RichStyle::plain());
            }
            openapp_widgets::rich_doc_area_shared(openapp_text::SharedRichDocModel::new(model))
        });
        let handle = widget.handle();
        let source = handle.caret_rect_signal();
        let controller = widget.controller().clone();
        assert_eq!(source.peek(), None);
        let id = rt.insert_dyn_scoped(Box::new(widget)).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 500.0,
            height: 180.0,
        });
        handle.set_caret(DocCaret {
            block: 1,
            pos: BytePos(4),
        });
        rt.prepare_geometry();
        let content = source.peek().expect("document content caret without paint");
        let first_local = local(&rt, id).unwrap();
        assert_eq!(content.origin.x, first_local.origin.x);
        assert_eq!(
            content.origin.y,
            first_local.origin.y + controller.offset_signal().peek().y
        );
        controller.scroll_to(openapp_geo::space::Point::new(0.0, 5.0));
        rt.prepare_geometry();
        let scrolled = source
            .peek()
            .expect("caret stays visible after short scroll");
        let mapped = local(&rt, id).unwrap();
        assert_eq!(scrolled, content, "content geometry is scroll-independent");
        assert_eq!(
            mapped.origin.y + controller.offset_signal().peek().y,
            scrolled.origin.y
        );
        drop(rt.arena_mut().remove(id));
        assert_eq!(source.peek(), None);
    });
}

macro_rules! external_edit {
    ($name:ident, $initial:expr, $build:expr) => {
        #[test]
        fn $name() {
            on_main(|| {
                let mut rt = runtime();
                let model = openapp_text::SharedTextModel::new($initial);
                let widget = rt.scope_run(|| ($build)(model.clone()));
                let id = rt.arena_mut().insert_dyn(Box::new(widget)).0;
                rt.set_root(id);
                rt.layout(Size {
                    width: 500.0,
                    height: 220.0,
                });
                position(&rt, id, 8);
                rt.prepare_geometry();
                let before = local(&rt, id).unwrap();
                model.replace(BytePos(0)..BytePos(10), "ab").unwrap();
                // External publication settles through the existing signal boundary,
                // then layout/preparation refresh the caret without any paint.
                openapp_signals::SignalRuntime::flush();
                rt.layout(Size {
                    width: 500.0,
                    height: 220.0,
                });
                rt.prepare_geometry();
                let after = local(&rt, id).unwrap();
                assert!(
                    after.origin.x < before.origin.x,
                    "caret clamps to shortened model geometry"
                );
            });
        }
    };
}
external_edit!(
    field_external_model_edit_refreshes_geometry,
    EditHistory::new(openapp_text::GapBuffer::from("abcdefghij".to_string())),
    |m| openapp_widgets::text_field_shared(m).build()
);
external_edit!(
    area_external_model_edit_refreshes_geometry,
    EditHistory::new(openapp_text::GapBuffer::from("abcdefghij".to_string())),
    |m| openapp_widgets::text_area_shared(m).build()
);
external_edit!(
    rich_field_external_model_edit_refreshes_geometry,
    StyledString::with_text("abcdefghij", RichStyle::plain()),
    |m| openapp_widgets::rich_text_field_shared(m).build()
);
external_edit!(
    rich_area_external_model_edit_refreshes_geometry,
    StyledString::with_text("abcdefghij", RichStyle::plain()),
    |m| openapp_widgets::rich_text_area_shared(m).build()
);
external_edit!(
    code_external_model_edit_refreshes_geometry,
    EditHistory::new(openapp_text::GapBuffer::from("abcdefghij".to_string())),
    openapp_widgets::code_area_shared
);

#[test]
fn retained_publication_clears_when_runtime_is_dropped() {
    on_main(|| {
        let mut rt = runtime();
        let widget = rt.scope_run(|| make(Kind::Field));
        let id = rt.insert_dyn_scoped(widget).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 500.0,
            height: 220.0,
        });
        rt.prepare_geometry();
        let source = rt
            .arena()
            .caret_view_for(id, |view| view.prepared_geometry_signal())
            .flatten()
            .unwrap();
        assert!(source.peek().is_some());
        drop(rt);
        assert_eq!(
            source.peek(),
            None,
            "retained observation cannot outlive its mount"
        );
    });
}
#[test]
fn replacing_caret_view_retires_previous_publication() {
    on_main(|| {
        let mut rt = runtime();
        let widget = rt.scope_run(|| make(Kind::Field));
        let id = rt.insert_dyn_scoped(widget).0;
        rt.set_root(id);
        rt.layout(Size {
            width: 500.0,
            height: 220.0,
        });
        rt.prepare_geometry();
        let source = rt
            .arena()
            .caret_view_for(id, |view| view.prepared_geometry_signal())
            .flatten()
            .unwrap();
        assert!(source.peek().is_some());
        rt.arena().register_caret_view(
            id,
            openapp_widget::CaretView::new(
                openapp_signals::Signal::new(true),
                std::rc::Rc::new(|| None),
            ),
        );
        assert_eq!(source.peek(), None);
    });
}

#[test]
fn direct_arena_drop_retires_editor_owned_geometry() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut arena = openapp_widget::WidgetArena::new();
        let id = arena.insert_dyn(make(Kind::Field)).0;
        let source = openapp_signals::Signal::new(Some(openapp_geo::space::Rect::<
            openapp_geo::space::Local,
        >::new(1.0, 2.0, 1.0, 14.0)));
        arena.register_caret_view(
            id,
            openapp_widget::CaretView::new(
                openapp_signals::Signal::new(true),
                std::rc::Rc::new(|| None),
            )
            .with_geometry_lifetime(source.clone()),
        );
        drop(arena);
        assert_eq!(source.peek(), None);
    });
}
#[test]
fn replacing_mapping_with_same_geometry_source_preserves_publication() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut arena = openapp_widget::WidgetArena::new();
        let id = arena.insert_dyn(make(Kind::Field)).0;
        let rect = openapp_geo::space::Rect::<openapp_geo::space::Local>::new(1.0, 2.0, 1.0, 14.0);
        let source = openapp_signals::Signal::new(Some(rect));
        let view = || {
            openapp_widget::CaretView::new(
                openapp_signals::Signal::new(true),
                std::rc::Rc::new(|| None),
            )
            .with_geometry_lifetime(source.clone())
        };
        arena.register_caret_view(id, view());
        arena.register_caret_view(id, view());
        assert_eq!(source.peek(), Some(rect));
        drop(arena.remove(id));
        assert_eq!(source.peek(), None);
    });
}
