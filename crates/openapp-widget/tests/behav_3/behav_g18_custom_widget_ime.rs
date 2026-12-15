//! CoWriterOA G18 — OPT-OUT IME delivery.
//!
//! A focused CUSTOM widget that owns its own document model (no framework
//! `TextModel`, so `arena.ime_text_model_for(id)` is `None`) must receive raw
//! `UiEvent::ImeComposition` / `UiEvent::ImeCommit` through its normal
//! `Widget::handle` — exactly like `KeyDown` / `TextInput` already do. IME is
//! just another focused text event; registering a framework `TextModel` is the
//! opt-OUT (that widget gets the framework model path instead of the raw event).
//!
//! Before the opt-out fix the IME pre-dispatch arm intercepted every
//! `ImeComposition` / `ImeCommit` and returned `Handled` WITHOUT ever routing to
//! the focused widget's `handle` — so a custom editor never saw the composed
//! glyph (the exact defect found dogfooding CoWriterOA's `DocumentEditor`).
//!
//! Witnesses:
//!   - a focused no-`TextModel` widget receives BOTH the preedit and the commit
//!     in `handle`, and the framework `ImeStateMachine` stays `Idle` (the widget
//!     owns its own composition state),
//!   - IME delivery is focus-gated: an inserted-but-unfocused custom widget
//!     receives nothing.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::WidgetId;
use openapp_platform::{CursorIcon, EventResult, ImeState, UiEvent, WindowId};
use openapp_widget::{
    AccessibilityNode, EventCtx, PaintCtx, Renderable, Runtime, Widget, WidgetHandle,
};

// ── Singleton-worker harness (main-thread pin; task_7cb0d392 class) ──────────
// The signal runtime + arena are main-thread-pinned; every test body runs on
// one shared worker thread.

use openapp_test_worker::on_main;

// ── A custom widget with its own "document model" — NO framework TextModel. ───
// It records every IME payload its `handle` receives so the test can assert
// delivery. `is_focusable` so it can hold focus; it registers no token and no
// caret, so `arena.ime_text_model_for(id)` is `None` (it is NOT a framework IME
// model target).

struct DocEditorStub {
    /// Records `"preedit:<s>"` / `"commit:<s>"` per IME event handled.
    received: Rc<RefCell<Vec<String>>>,
}

impl Renderable for DocEditorStub {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for DocEditorStub {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut EventCtx<'_>,
        event: &UiEvent<openapp_geo::space::Committed>,
    ) -> EventResult {
        match event {
            UiEvent::ImeComposition { preedit, .. } => {
                self.received
                    .borrow_mut()
                    .push(format!("preedit:{preedit}"));
                EventResult::Handled
            }
            UiEvent::ImeCommit { text } => {
                self.received.borrow_mut().push(format!("commit:{text}"));
                EventResult::Handled
            }
            _ => EventResult::Ignored,
        }
    }
    fn cursor_icon(
        &self,
        _local_pos: openapp_geo::space::Point<openapp_geo::space::Local>,
    ) -> Option<CursorIcon> {
        Some(CursorIcon::IBeam)
    }
    fn is_focusable(&self) -> bool {
        true
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

/// The headline G18 witness: a focused custom editor with no framework
/// `TextModel` receives the raw preedit AND commit in `handle`, and the
/// framework IME model path never runs (`ImeStateMachine` stays `Idle`).
#[test]
fn focused_custom_widget_receives_raw_ime() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let mut runtime = Runtime::new(WindowId::MAIN);
        let received: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let widget = DocEditorStub {
            received: Rc::clone(&received),
        };
        let (id, _h) = runtime.arena_mut().insert_dyn(Box::new(widget));
        runtime.set_root(id);
        runtime
            .focus_mut()
            .focus(WidgetHandle::<dyn Widget>::from_id(id));

        // Compose "あ" then commit it through the REAL public dispatch path.
        let r_preedit = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "\u{3042}".to_string(),
            cursor: Some((0, 3)),
        });
        let r_commit = runtime.dispatch_event(&UiEvent::ImeCommit {
            text: "\u{3042}".to_string(),
        });

        // Both raw IME events reached the custom widget's `handle`.
        assert_eq!(
            *received.borrow(),
            vec![
                "preedit:\u{3042}".to_string(),
                "commit:\u{3042}".to_string(),
            ],
            "a focused custom widget (no framework TextModel) must receive the \
             raw ImeComposition + ImeCommit through handle()"
        );
        // The widget claimed them (its handle returned Handled), so the
        // dispatcher reports Handled.
        assert_eq!(r_preedit, EventResult::Handled);
        assert_eq!(r_commit, EventResult::Handled);
        // The framework model path did NOT run: the ImeStateMachine stays Idle
        // because the focused widget is not a framework TextModel target. The
        // custom widget owns its own composition state.
        assert_eq!(
            runtime.ime_state(),
            ImeState::Idle,
            "the framework IME state machine must not run for a non-model \
             target; got {:?}",
            runtime.ime_state()
        );
    });
}

/// Control: IME delivery is focus-gated. A custom widget that is inserted but
/// NOT focused receives no IME — proving the fall-through routes to the FOCUSED
/// widget, not broadcast.
#[test]
fn unfocused_custom_widget_receives_no_ime() {
    on_main(|| {
        openapp_text::install_default_text_model_registry_factory();

        let mut runtime = Runtime::new(WindowId::MAIN);
        let received: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));
        let widget = DocEditorStub {
            received: Rc::clone(&received),
        };
        let (id, _h) = runtime.arena_mut().insert_dyn(Box::new(widget));
        runtime.set_root(id);
        // Deliberately do NOT focus the widget — focus stays `None`.
        assert!(runtime.focus().focused().is_none());

        let r = runtime.dispatch_event(&UiEvent::ImeComposition {
            preedit: "\u{3042}".to_string(),
            cursor: Some((0, 3)),
        });

        assert!(
            received.borrow().is_empty(),
            "an unfocused widget must not receive IME (delivery is focus-gated)"
        );
        // Nothing focused ⇒ empty target path ⇒ Ignored.
        assert_eq!(r, EventResult::Ignored);
        let _ = id;
    });
}
