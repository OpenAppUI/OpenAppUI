//! One direct capability serves cold page find and focused find for every editor.
use openapp_geo::{Size, WidgetId};
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_text::{EditHistory, FindOptions, RichStyle, StyledString};
use openapp_widget::WidgetInternals;
use openapp_widget::{FindScope, Runtime, Widget, WidgetHandle};
use openapp_widgets_testkit::on_main;

#[derive(Clone, Copy)]
enum Editor {
    Field,
    Area,
    RichField,
    RichArea,
    Code,
    Document,
}
fn widget(kind: Editor) -> Box<dyn Widget> {
    use openapp_widgets::*;
    match kind {
        Editor::Field => Box::new(
            text_field(EditHistory::new(openapp_text::GapBuffer::from(
                "alpha beta alpha".to_string(),
            )))
            .build(),
        ),
        Editor::Area => Box::new(
            text_area(EditHistory::new(openapp_text::GapBuffer::from(
                "alpha beta alpha".to_string(),
            )))
            .build(),
        ),
        Editor::RichField => Box::new(
            rich_text_field(StyledString::with_text(
                "alpha beta alpha",
                RichStyle::plain(),
            ))
            .build(),
        ),
        Editor::RichArea => Box::new(
            rich_text_area(StyledString::with_text(
                "alpha beta alpha",
                RichStyle::plain(),
            ))
            .build(),
        ),
        Editor::Code => Box::new(code_area(EditHistory::new(openapp_text::GapBuffer::from(
            "alpha beta alpha".to_string(),
        )))),
        Editor::Document => {
            let mut model = openapp_text::RichDocModel::new();
            model.push_paragraph("alpha beta alpha", RichStyle::plain());
            Box::new(rich_doc_area_shared(openapp_text::SharedRichDocModel::new(
                model,
            )))
        }
    }
}
fn fixture(kind: Editor) -> (Runtime, WidgetId) {
    openapp_text::caret::install_default_text_model_registry_factory();
    let mut rt = Runtime::new(WindowId::MAIN);
    rt.set_find_bar(openapp_widgets::find_bar_surface);
    let editor = rt.scope_run(|| widget(kind));
    let id = rt.insert_dyn_scoped(editor).0;
    rt.set_root(id);
    rt.layout(Size {
        width: 640.0,
        height: 360.0,
    });
    (rt, id)
}

fn count(rt: &Runtime, id: WidgetId, query: &str) -> usize {
    rt.arena()
        .get(id)
        .unwrap()
        .as_findable()
        .unwrap()
        .find(query, FindOptions::default())
        .len()
}
fn indexed_and_removed(kind: Editor) {
    on_main(move || {
        let (mut rt, id) = fixture(kind);
        assert!(rt.focus().focused().is_none());
        assert_eq!(count(&rt, id, "alpha"), 2);
        assert!(rt.arena().findable_registry().findable_id_for(id).is_some());
        drop(rt.arena_mut().remove(id));
        assert!(rt.arena().findable_registry().findable_id_for(id).is_none());
        assert_eq!(rt.arena().findable_registry().count(), 0);
    });
}
fn cold_page(kind: Editor) {
    on_main(move || {
        let (mut rt, id) = fixture(kind);
        assert!(rt.focus().focused().is_none());
        rt.dispatch_event(&{
            let __w606_input_0 = "f";
            let key: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(key.to_string()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        {
            let mut bar = rt.find_bar_view().expect("cold Cmd+F surfaces page find");
            bar.set_search_query("alpha");
            assert_eq!(bar.match_count_for_test(), 2);
            bar.find_next();
            assert_eq!(bar.current_match_index_for_test(), Some(1));
            bar.find_next();
            assert_eq!(bar.current_match_index_for_test(), Some(0));
            bar.find_previous();
            assert_eq!(bar.current_match_index_for_test(), Some(1));
            assert_eq!(bar.replace_all("alpha", "omega"), 2);
        }
        assert_eq!(count(&rt, id, "alpha"), 0);
        assert_eq!(count(&rt, id, "omega"), 2);
    });
}
fn focused_cold_replace(kind: Editor) {
    on_main(move || {
        let (mut rt, id) = fixture(kind);
        rt.focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(id));
        // The registry factory receives the same anchor recorded by focus dispatch;
        // no search query or selected match has been prepared yet.
        rt.set_find_target_id_for_test(Some(id));
        rt.dispatch_event(&{
            let __w606_input_0 = "f";
            let key: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(key.to_string()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        rt.find_bar_view()
            .unwrap()
            .set_find_scope_for_test(FindScope::FocusedTarget);
        assert_eq!(rt.find_bar_view().unwrap().replace_all("alpha", "omega"), 2);
        assert_eq!(count(&rt, id, "omega"), 2);
    });
}
fn replace_all_undo(kind: Editor) {
    on_main(move || {
        let (mut rt, id) = fixture(kind);
        // Exercise the production registry-created overlay without stealing editor
        // focus, then send undo through the runtime's ordinary editor dispatch.
        let mut owner = openapp_widgets::find_bar_surface(&rt.arena(), Some(id));
        // api-plumbing-drop: the hook returns an opaque handle; the fixture opens it through `__private`.
        let bar = openapp_widget::__private::find_bar_overlay_mut_inner(
            owner
                .as_mut()
                .as_find_bar_overlay_mut()
                .expect("factory widget exposes its controller"),
        );
        assert_eq!(bar.replace_all(&rt.arena(), "alpha", "omega"), 2);
        assert_eq!(count(&rt, id, "omega"), 2);
        rt.focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(id));
        rt.dispatch_event(&{
            let __w606_input_0 = "z";
            let key: &str = __w606_input_0;
            openapp_platform::input_recipe::KeyDown {
                key: Key::Character(key.to_string()),
                modifiers: primary(),
                repeat: false,
            }
            .build()
        });
        assert_eq!(
            count(&rt, id, "alpha"),
            2,
            "one undo restores the entire replace-all"
        );
        assert_eq!(count(&rt, id, "omega"), 0);
    });
}
macro_rules! editor {
    ($module:ident, $kind:ident) => {
        mod $module {
            use super::*;
            #[test]
            fn capability_is_cold_and_retires() {
                indexed_and_removed(Editor::$kind);
            }
            #[test]
            fn cold_page_search_wraps_and_replaces() {
                cold_page(Editor::$kind);
            }
            #[test]
            fn focused_replace_before_first_query() {
                focused_cold_replace(Editor::$kind);
            }
            #[test]
            fn replace_all_is_one_undo() {
                replace_all_undo(Editor::$kind);
            }
        }
    };
}
editor!(field, Field);
editor!(area, Area);
editor!(rich_field, RichField);
editor!(rich_area, RichArea);
editor!(code, Code);
editor!(document, Document);

/// The primary-accelerator chord a real keypress produces on this host: the
/// virtual accelerator bit plus the concrete key, ⌘ on macOS and Ctrl
/// elsewhere (linux-port lplat-09). A bare `cmd: true` is not an accelerator
/// off macOS, so a hand-built ⌘ chord would test nothing there.
fn primary() -> Modifiers {
    Modifiers::ACCELERATOR | Modifiers::accelerator_concrete(openapp_geo::Platform::current())
}
