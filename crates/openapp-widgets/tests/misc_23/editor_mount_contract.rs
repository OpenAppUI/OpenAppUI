//! The shared declaration preserves the supplied observations and operations.
use openapp_signals::Signal;
use openapp_widget::{
    CaretView, EditorMount, ImeBinding, MountCtx, PaintCtx, Renderable, TextModelToken, Widget,
    WidgetArena,
};
use openapp_widgets_testkit::on_main;
use std::{cell::RefCell, rc::Rc};

/// Lane-A closer: the declared caret observation is the caret's PLACEMENT
/// (USV + affinity).
fn at(usv: usize) -> openapp_widget::CaretPlacement {
    openapp_widget::CaretPlacement::new(usv, openapp_widget::Affinity::Downstream)
}

struct Editor(RefCell<Option<EditorMount>>);
impl Renderable for Editor {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Editor {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, ctx: &MountCtx<'_>) {
        ctx.editor(self.0.borrow_mut().take().unwrap());
    }
}
fn check(erased: bool, ime: bool) {
    on_main(move || {
        let mut arena =
            WidgetArena::with_registry(Box::new(openapp_text::caret::TextModelRegistryImpl::new()));
        let position = Signal::new(at(2));
        let visible = Signal::new(true);
        let rect = openapp_geo::space::Rect::new(2.0, 4.0, 1.0, 16.0);
        let observation = position.clone();
        let setter = position.clone();
        let view = CaretView::new(visible.clone(), Rc::new(move || Some(rect)))
            .with_position_reader(Rc::new(move || observation.peek().usv))
            .with_set_position(openapp_widget::SyncWriter::new(move |p| setter.set(at(p))))
            .with_selection_rect(Rc::new(move || Some(rect)))
            .with_selection_byte_range(Rc::new(|| Some(1..4)));
        // The receiving registry mints its first token (1) from an owned payload.
        let declaration = if ime {
            let payload =
                openapp_text::caret::pack_text_model(Box::new(openapp_text::GapBuffer::new()));
            let position = position.clone();
            EditorMount::ime(ImeBinding::model(payload, move |_| (position.into(), view)))
        } else {
            EditorMount::new(position.clone(), view)
        };
        let widget = Editor(RefCell::new(Some(declaration)));
        let id = if erased {
            arena.insert_dyn(Box::new(widget)).0
        } else {
            arena.insert(Box::new(widget)).0
        };
        assert_eq!(
            arena.ime_text_model_for(id),
            ime.then_some(TextModelToken::new(1))
        );
        assert_eq!(arena.text_registry().count(), usize::from(ime));
        position.set(at(8));
        assert_eq!(arena.caret_position_signal(id).unwrap().peek().usv, 8);
        arena
            .caret_view_for(id, |v| {
                assert_eq!(v.current_position(), Some(8));
                assert_eq!(v.local_rect(), Some(rect));
                assert_eq!(v.selection_rect(), Some(rect));
                assert_eq!(v.selection_byte_range(), Some(1..4));
                v.set_position(13);
            })
            .unwrap();
        assert_eq!(position.peek().usv, 13);
        visible.set(false);
        assert!(!arena
            .caret_view_for(id, |v| v.visible_signal().peek())
            .unwrap());
        let weak = position.downgrade();
        drop(position);
        assert!(weak.upgrade().is_some());
        drop(arena.remove(id));
        assert!(weak.upgrade().is_none());
        assert!(arena.caret_position_signal(id).is_none());
        assert!(arena.caret_view_for(id, |_| ()).is_none());
        assert!(arena.ime_text_model_for(id).is_none());
        assert_eq!(arena.text_registry().count(), 0);
    });
}
#[test]
fn typed_editor_without_native_model() {
    check(false, false);
}
#[test]
fn erased_editor_without_native_model() {
    check(true, false);
}
#[test]
fn typed_editor_with_native_model() {
    check(false, true);
}
#[test]
fn erased_editor_with_native_model() {
    check(true, true);
}

#[test]
fn independent_arenas_keep_editor_observations_separate() {
    on_main(|| {
        let mut a = WidgetArena::new();
        let mut b = WidgetArena::new();
        let make = |n| {
            Box::new(Editor(RefCell::new(Some(EditorMount::new(
                Signal::new(at(n)),
                CaretView::new(Signal::new(true), Rc::new(|| None)),
            )))))
        };
        let x = a.insert(make(3)).0;
        let y = b.insert(make(7)).0;
        assert_ne!(x, y, "live arenas mint process-unique ids");
        drop(a.remove(x));
        assert!(a.caret_position_signal(x).is_none());
        assert_eq!(b.caret_position_signal(y).unwrap().peek().usv, 7);
        assert!(b.caret_view_for(y, |_| ()).is_some());
    });
}

#[path = "../support/editor_delegation.rs"]
mod editor_delegation;

macro_rules! builtin {
    ($name:ident, $file:literal) => {
        #[test]
        fn $name() {
            let source = include_str!(concat!("../../src/", $file, ".rs"));
            let mount = source
                .split("fn mount(&self, mount:")
                .nth(1)
                .unwrap()
                .split("\n    fn ")
                .next()
                .unwrap();
            assert!(
                mount.contains("mount.editor(")
                    || mount.contains("editor::caret::mount(")
                    || editor_delegation::shared_model_ime_mount(
                        source,
                        include_str!("../../src/editor/construction.rs")
                    )
            );
            assert!(!mount.contains("mount.caret_position("));
            assert!(!mount.contains("mount.caret_view("));
            assert!(!mount.contains("mount.ime_text_model("));
        }
    };
}
builtin!(plain_field_uses_shared_declaration, "text_field");
builtin!(plain_area_uses_shared_declaration, "text_area");
builtin!(styled_field_uses_shared_declaration, "rich_text_field");
builtin!(styled_area_uses_shared_declaration, "rich_text_area");
builtin!(code_uses_shared_declaration, "code_area");
builtin!(document_uses_shared_declaration, "rich_doc_area/widget");

/// w6-04a2a — the ONE caret mount the four pull editors call declares the
/// shared editor mount and none of the retired per-field doors.
#[test]
fn the_one_caret_mount_uses_shared_declaration() {
    let source = include_str!("../../src/editor/caret.rs");
    // The owned factory consumes the sole caret declaration; the six builtin
    // arms above pin their one receiving mount.editor call.
    let mount = source
        .split("pub(crate) fn declaration(")
        .nth(1)
        .unwrap()
        .split("\n}\n")
        .next()
        .unwrap();
    assert_eq!(mount.matches("doc.caret_view(").count(), 1);
    assert!(!mount.contains("mount.caret_position("));
    assert!(!mount.contains("mount.caret_view("));
    assert!(!mount.contains("mount.ime_text_model("));
}
