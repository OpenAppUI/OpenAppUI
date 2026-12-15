//! Text interaction must consume prepared layout before any paint.
use crate::common::on_main;
use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_text::EditHistory;
use openapp_widget::Runtime;
use openapp_widgets::{text_field, TextField};
use openapp_widgets_testkit::EditorProbeExt as _;
use std::sync::Arc;

type Field = TextField<EditHistory<openapp_text::GapBuffer>>;

#[test]
fn text_field_prepares_paragraph_before_paint_and_paint_keeps_it() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let field = runtime.scope_run(|| {
            text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "prepared text".to_owned(),
            )))
            .build()
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(field));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 300.0,
            height: 40.0,
        });
        // Dispatch is a public preparation boundary even when no drawing occurs.
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(25.0, 15.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let before = runtime
            .widget::<Field>(root)
            .unwrap()
            .probe()
            .paragraph()
            .expect("committed text geometry must exist before first paint");
        runtime.paint(&mut MockPainter::new());
        let after = runtime
            .widget::<Field>(root)
            .unwrap()
            .probe()
            .paragraph()
            .unwrap();
        assert!(
            Arc::ptr_eq(&before, &after),
            "paint must reuse the prepared paragraph"
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(25.0, 15.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let warm = runtime
            .widget::<Field>(root)
            .unwrap()
            .probe()
            .paragraph()
            .unwrap();
        assert!(
            Arc::ptr_eq(&after, &warm),
            "unchanged preparation must reuse shaping"
        );
    });
}

macro_rules! prepared_field_gate {
    ($test:ident, $ty:ty, $build:expr) => {
        #[test]
        fn $test() {
            on_main(|| {
                openapp_text::caret::install_default_text_model_registry_factory();
                let mut runtime = Runtime::new(WindowId::MAIN);
                let field = runtime.scope_run(|| $build);
                let (root, _) = runtime.arena_mut().insert_dyn(Box::new(field));
                runtime.set_root(root);
                runtime.layout(Size {
                    width: 160.0,
                    height: 80.0,
                });
                runtime.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: Point::new(25.0, 15.0),
                        modifiers: Modifiers::NONE,
                    }
                    .build(),
                );
                let before = runtime
                    .widget::<$ty>(root)
                    .unwrap()
                    .probe()
                    .paragraph()
                    .expect("committed text geometry must exist before first paint");
                runtime.paint(&mut MockPainter::new());
                let after = runtime
                    .widget::<$ty>(root)
                    .unwrap()
                    .probe()
                    .paragraph()
                    .unwrap();
                assert!(
                    Arc::ptr_eq(&before, &after),
                    "paint must reuse prepared shaping"
                );
            });
        }
    };
}

prepared_field_gate!(
    text_area_prepares_before_paint,
    openapp_widgets::TextArea<EditHistory<openapp_text::GapBuffer>>,
    openapp_widgets::text_area(EditHistory::new(openapp_text::GapBuffer::from(
        "wrapped text\nsecond line".to_owned()
    )))
    .build()
);
prepared_field_gate!(
    rich_text_field_prepares_before_paint,
    openapp_widgets::RichTextField<openapp_text::StyledString>,
    openapp_widgets::rich_text_field(openapp_text::StyledString::with_text(
        "styled text",
        openapp_text::RichStyle::default()
    ))
    .build()
);
prepared_field_gate!(
    rich_text_area_prepares_before_paint,
    openapp_widgets::RichTextArea<openapp_text::StyledString>,
    openapp_widgets::rich_text_area(openapp_text::StyledString::with_text(
        "styled text\nsecond line",
        openapp_text::RichStyle::default()
    ))
    .build()
);

#[test]
fn selectable_text_accepts_selection_before_first_paint() {
    on_main(|| {
        use openapp_platform::MouseButton;
        let mut runtime = Runtime::new(WindowId::MAIN);
        let label =
            runtime.scope_run(|| openapp_widgets::text("select this text").selectable(true));
        let (root, _) = runtime.insert_dyn_scoped(Box::new(label));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 300.0,
            height: 40.0,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(1.0, 5.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(80.0, 5.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: Point::new(80.0, 5.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        let mut painter = MockPainter::new();
        runtime.paint(&mut painter);
        assert!(
            painter.calls.iter().any(|c| matches!(
                c,
                openapp_paint::test_support::mock::PaintCall::FillRect { .. }
            )),
            "selection initiated before paint must produce highlight ink"
        );
    });
}

#[test]
fn code_area_prepares_caret_geometry_before_paint() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let editor = runtime.scope_run(|| {
            openapp_widgets::code_area(EditHistory::new(openapp_text::GapBuffer::from(
                "code".to_owned(),
            )))
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(editor));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 300.0,
            height: 100.0,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(50.0, 10.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!(
            runtime
                .arena()
                .caret_view_for(root, |c| c.local_rect())
                .flatten()
                .is_some(),
            "caret geometry must be prepared without paint"
        );
    });
}

#[test]
fn rich_doc_area_prepares_caret_geometry_before_paint() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let editor = runtime.scope_run(openapp_widgets::rich_doc_area);
        let (root, _) = runtime.insert_dyn_scoped(Box::new(editor));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 300.0,
            height: 100.0,
        });
        runtime.dispatch_event(
            &openapp_platform::input_recipe::MouseMove {
                pos: Point::new(50.0, 10.0),
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        assert!(
            runtime
                .widget::<openapp_widgets::RichDocArea>(root)
                .unwrap()
                .probe()
                .caret_local_rect()
                .is_some(),
            "document caret geometry must be prepared without paint"
        );
    });
}

#[test]
fn text_area_resize_and_model_change_refresh_geometry_without_paint() {
    on_main(|| {
        use openapp_paint::Paragraph as _;
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let (area, handle) = runtime.scope_run(|| {
            let builder =
                openapp_widgets::text_area(EditHistory::new(openapp_text::GapBuffer::from(
                    "one two three four five six seven eight nine ten".to_owned(),
                )));
            let handle = builder.handle();
            (builder.build(), handle)
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(area));
        runtime.set_root(root);
        let move_event = openapp_platform::input_recipe::MouseMove {
            pos: Point::new(20.0, 15.0),
            modifiers: Modifiers::NONE,
        }
        .build();
        runtime.layout(Size {
            width: 300.0,
            height: 200.0,
        });
        runtime.dispatch_event(&move_event);
        type Area = openapp_widgets::TextArea<EditHistory<openapp_text::GapBuffer>>;
        let wide = runtime
            .widget::<Area>(root)
            .unwrap()
            .probe()
            .paragraph()
            .expect("wide prepared paragraph");
        runtime.layout(Size {
            width: 110.0,
            height: 200.0,
        });
        runtime.dispatch_event(&move_event);
        let narrow = runtime
            .widget::<Area>(root)
            .unwrap()
            .probe()
            .paragraph()
            .expect("narrow prepared paragraph");
        assert!(
            narrow.intrinsic_size().height > wide.intrinsic_size().height,
            "narrowing must rewrap before paint"
        );
        handle.set_text("short");
        runtime.dispatch_event(&move_event);
        let edited = runtime
            .widget::<Area>(root)
            .unwrap()
            .probe()
            .paragraph()
            .expect("edited prepared paragraph");
        assert_eq!(edited.text_byte_len(), 5);
        assert!(edited.intrinsic_size().height < narrow.intrinsic_size().height);
        runtime.paint(&mut MockPainter::new());
        let painted = runtime
            .widget::<Area>(root)
            .unwrap()
            .probe()
            .paragraph()
            .unwrap();
        assert!(Arc::ptr_eq(&edited, &painted));
    });
}

#[test]
fn code_area_composition_width_survives_horizontal_scroll_before_paint() {
    on_main(|| {
        openapp_text::caret::install_default_text_model_registry_factory();
        let mut runtime = Runtime::new(WindowId::MAIN);
        let editor = runtime.scope_run(|| {
            openapp_widgets::code_area(EditHistory::new(openapp_text::GapBuffer::from(
                "a".to_owned(),
            )))
        });
        let (root, _) = runtime.insert_dyn_scoped(Box::new(editor));
        runtime.set_root(root);
        runtime.layout(Size {
            width: 160.0,
            height: 100.0,
        });
        runtime.set_focus(Some(root));
        let composed = "composition stretches well beyond the narrow viewport".to_owned();
        let len = composed.len();
        runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: composed,
            cursor: Some((len, len)),
        });
        runtime.prepare_geometry();
        let before = runtime
            .arena()
            .caret_view_for(root, |c| c.local_rect())
            .flatten()
            .expect("composed caret");
        assert!(
            before.origin.x <= 160.0,
            "composition follow must retain its prepared horizontal extent: {before:?}"
        );
        // Composition follows its caret to the right edge. Scroll LEFT from
        // that edge; a positive delta would validly clamp and test no movement.
        runtime.dispatch_event(&UiEvent::Scroll {
            pos: Point::new(60.0, 20.0),
            delta_x: -80.0,
            delta_y: 0.0,
            phase: openapp_platform::ScrollPhase::Moved,
            modifiers: Modifiers::NONE,
        });
        runtime.prepare_geometry();
        let after = runtime
            .arena()
            .caret_view_for(root, |c| c.local_rect())
            .flatten()
            .expect("scrolled composed caret");
        assert!(
            (after.origin.x - before.origin.x - 80.0).abs() < 0.1,
            "the composed paragraph must supply the horizontal extent before painting: {before:?} -> {after:?}"
        );
    });
}
