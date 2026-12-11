//! **Input-method composition when focus leaves the field.**
//!
//! 1. One outcome for "focus left the field": an in-flight composition is
//!    COMMITTED when the window loses focus, exactly as when focus moves to
//!    another widget in the window.
//! 2. A custom editor that keeps its own text (no framework text model) is
//!    told that its composition ended: it receives `UiEvent::ImeDisabled`
//!    when the system disables the input method, and when focus moves away
//!    while it is composing.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::space::{Committed, Rect as SpaceRect};
use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::{EventResult, ImeState, UiEvent, WindowId};
use openapp_test_worker::on_main;
use openapp_text::caret::TextModelRegistryImpl;
use openapp_text::{Caret, TextModel};
use openapp_widget::{
    AlignItems, EventCtx, FlexDirection, PaintCtx, Renderable, Runtime, TaffyStyleContribution,
    TextModelRegistry, TextModelToken, Widget, WidgetArena, WidgetHandle,
};

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 300.0,
};

// ── 1. window focus loss commits ───────────────────────────────────────────

struct ModelField;
impl Renderable for ModelField {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for ModelField {
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accepts_text_input(&self) -> bool {
        true
    }
}

/// A runtime whose root is a focused field bound to a registered text model.
fn model_rig() -> (Runtime, TextModelToken) {
    let mut registry = TextModelRegistryImpl::new();
    let model: Box<dyn TextModel> = Box::new(openapp_text::GapBuffer::from(String::new()));
    let model_id = registry.register(model);
    let token = model_id.to_token();
    let boxed: Box<dyn TextModelRegistry> = Box::new(registry);
    let mut runtime = Runtime::new(WindowId::MAIN);
    let mut arena = WidgetArena::with_registry(boxed);
    std::mem::swap(&mut *runtime.arena_mut(), &mut arena);
    drop(arena);
    let caret = Caret::new(model_id);
    let (id, _) = runtime.arena_mut().insert_dyn(Box::new(ModelField));
    runtime
        .arena_mut()
        .register_caret_position(id, caret.placement_signal());
    runtime.arena_mut().register_ime_text_model(id, token);
    {
        let set_caret = caret.clone();
        runtime.arena_mut().register_caret_view(
            id,
            caret
                .caret_view(Rc::new(|| None))
                .with_set_position(openapp_widget::SyncWriter::new(move |usv| {
                    set_caret.set_position(openapp_text::CaretPos(usv))
                })),
        );
    }
    runtime.set_root(id);
    runtime
        .focus_mut()
        .focus(WidgetHandle::<dyn Widget>::from_id(id));
    (runtime, token)
}

#[test]
fn window_focus_loss_commits_an_in_flight_composition() {
    on_main(|| {
        let (mut rt, token) = model_rig();
        let _ = rt.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ka".to_string(),
            cursor: Some((2, 2)),
        });
        assert!(
            matches!(rt.ime_state(), ImeState::Composing { .. }),
            "fixture: composing"
        );
        let _ = rt.dispatch_event(&UiEvent::FocusLost);
        assert_eq!(
            rt.arena().text_registry().ime_text_len(token),
            Some(2),
            "window focus loss must COMMIT the composition (like an intra-window focus \
             move), not cancel it"
        );
        assert_eq!(
            rt.arena().text_registry().ime_composition_range(token),
            None,
            "no marked range survives"
        );
        assert_eq!(rt.ime_state(), ImeState::Idle);
    });
}

// ── 2. a custom editor hears the end of its composition ────────────────────

#[derive(Clone, Debug, PartialEq)]
enum Seen {
    Composition,
    Disabled,
    FocusLost,
}

struct CustomEditor {
    seen: Rc<RefCell<Vec<Seen>>>,
}
impl Renderable for CustomEditor {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for CustomEditor {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 100.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn accepts_text_input(&self) -> bool {
        true
    }
    fn handle(&self, _: &mut EventCtx<'_>, event: &UiEvent<Committed>) -> EventResult {
        let seen = match event {
            UiEvent::ImeComposition { .. } => Seen::Composition,
            UiEvent::ImeDisabled => Seen::Disabled,
            UiEvent::FocusLost => Seen::FocusLost,
            _ => return EventResult::Ignored,
        };
        self.seen.borrow_mut().push(seen);
        EventResult::Handled
    }
    fn type_name(&self) -> &'static str {
        "CustomEditor"
    }
}

struct Other;
impl Renderable for Other {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for Other {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 100.0,
            height: 30.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn is_focusable(&self) -> bool {
        true
    }
}

struct Column {
    inline: RefCell<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}
impl Renderable for Column {
    fn paint(&self, _: &mut PaintCtx<'_>, _: SpaceRect<Committed>) {}
}
impl Widget for Column {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut *self.inline.borrow_mut());
        for child in drained {
            let (id, _) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
}

fn custom_rig() -> (Runtime, WidgetId, WidgetId, Rc<RefCell<Vec<Seen>>>) {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut rt = Runtime::new(WindowId::MAIN);
    let (root, _) = rt.insert_dyn_scoped(Box::new(Column {
        inline: RefCell::new(vec![
            Box::new(CustomEditor {
                seen: Rc::clone(&seen),
            }),
            Box::new(Other),
        ]),
        ids: Vec::new(),
    }));
    rt.set_root(root);
    rt.tick(&[], VIEWPORT, &mut MockPainter::new());
    let mut kids = Vec::new();
    rt.arena().get(root).expect("root").children(&mut kids);
    let (editor, other) = (kids[0], kids[1]);
    rt.set_focus(Some(editor));
    rt.tick(&[], VIEWPORT, &mut MockPainter::new());
    seen.borrow_mut().clear();
    (rt, editor, other, seen)
}

#[test]
fn a_custom_editor_receives_ime_disabled_from_the_system() {
    on_main(|| {
        let (mut rt, _, _, seen) = custom_rig();
        let _ = rt.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ka".to_string(),
            cursor: Some((2, 2)),
        });
        assert_eq!(
            *seen.borrow(),
            [Seen::Composition],
            "fixture: raw composition"
        );
        let _ = rt.dispatch_event(&UiEvent::ImeDisabled);
        assert!(
            seen.borrow().contains(&Seen::Disabled),
            "a custom editor without a framework model is never told the system disabled \
             the input method: {:?}",
            seen.borrow()
        );
    });
}

#[test]
fn a_custom_editor_hears_its_composition_end_when_focus_moves_away() {
    on_main(|| {
        let (mut rt, _, other, seen) = custom_rig();
        let _ = rt.dispatch_event(&UiEvent::ImeComposition {
            preedit: "ka".to_string(),
            cursor: Some((2, 2)),
        });
        rt.set_focus(Some(other));
        rt.tick(&[], VIEWPORT, &mut MockPainter::new());
        let seen = seen.borrow().clone();
        let disabled = seen.iter().position(|s| *s == Seen::Disabled);
        let lost = seen.iter().position(|s| *s == Seen::FocusLost);
        assert!(
            disabled.is_some(),
            "focus moved away mid-composition and the custom editor was not told its \
             composition ended: {seen:?}"
        );
        assert!(
            lost.is_none_or(|lost| disabled < Some(lost)),
            "the end of composition arrives before the focus loss: {seen:?}"
        );
    });
}
