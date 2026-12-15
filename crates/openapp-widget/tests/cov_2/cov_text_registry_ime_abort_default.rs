//! A registry without an explicit cancellation implementation refuses without mutation.
#![forbid(unsafe_code)]

use core::any::Any;
use core::cell::RefCell;
use core::ops::Range;

use openapp_widget::{NoopTextModelRegistry, TextModelRegistry, TextModelToken};

/// Mutation calls observed by the registry probe.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    Replace {
        token: u64,
        range: Range<usize>,
        with: String,
    },
    Commit {
        token: u64,
    },
}

/// Probe the shared operation contract without an explicit cancellation policy.
struct RecordingRegistry {
    /// What `ime_composition_range` reports (selects the arm).
    comp_range: Option<Range<usize>>,
    /// Whether the target accepts finalization.
    commit_result: bool,
    /// Ordered mutation log.
    calls: RefCell<Vec<Call>>,
    replace_result: Option<usize>,
}

impl RecordingRegistry {
    fn new(comp_range: Option<Range<usize>>, commit_result: bool) -> Self {
        Self {
            comp_range,
            commit_result,
            calls: RefCell::new(Vec::new()),
            replace_result: Some(3),
        }
    }
}

impl TextModelRegistry for RecordingRegistry {
    fn register_any(&mut self, _model: Box<dyn Any>) -> TextModelToken {
        TextModelToken::new(1)
    }

    fn unregister_any(&mut self, _token: TextModelToken) {}

    fn count(&self) -> usize {
        0
    }

    fn ime_set_composition(
        &mut self,
        _token: TextModelToken,
        _range: Range<usize>,
        _text: &str,
    ) -> bool {
        false
    }

    fn ime_commit_composition(&mut self, token: TextModelToken) -> bool {
        self.calls
            .borrow_mut()
            .push(Call::Commit { token: token.raw() });
        self.commit_result
    }

    fn ime_replace(
        &mut self,
        token: TextModelToken,
        range: Range<usize>,
        with: &str,
    ) -> Option<usize> {
        self.calls.borrow_mut().push(Call::Replace {
            token: token.raw(),
            range,
            with: with.to_string(),
        });
        self.replace_result
    }

    fn ime_composition_range(&self, _token: TextModelToken) -> Option<Range<usize>> {
        self.comp_range.clone()
    }

    fn ime_text_len(&self, _token: TextModelToken) -> Option<usize> {
        Some(10)
    }

    fn caret_pos_to_byte_for(&self, _token: TextModelToken, _usv: usize) -> Option<usize> {
        None
    }

    fn byte_to_caret_pos_for(&self, _token: TextModelToken, _byte: usize) -> Option<usize> {
        None
    }
}

#[test]
fn default_cancel_refuses_without_replacing_or_committing() {
    for range in [None, Some(2..7)] {
        for commit_result in [false, true] {
            let mut registry = RecordingRegistry::new(range.clone(), commit_result);
            assert!(!registry.ime_abort_composition(TextModelToken::new(1)));
            assert!(
                registry.calls.borrow().is_empty(),
                "refusal must not manufacture an undoable edit"
            );
        }
    }
}

#[test]
fn missing_registry_reports_missing_without_a_caret() {
    use openapp_widget::{ImeEditOutcome, ImeModelEdit};
    let mut registry = NoopTextModelRegistry;
    let result = registry.ime_apply(
        TextModelToken::new(1),
        ImeModelEdit::Commit {
            range: 0..0,
            text: "new",
        },
    );
    assert_eq!(result.outcome, ImeEditOutcome::Missing);
    assert_eq!(result.caret_byte, None);
}

#[test]
fn refused_replacement_never_finalizes_or_guesses_a_caret() {
    use openapp_widget::{ImeEditOutcome, ImeModelEdit};
    let mut registry = RecordingRegistry::new(Some(2..7), true);
    registry.replace_result = None;
    let result = registry.ime_apply(
        TextModelToken::new(1),
        ImeModelEdit::Commit {
            range: 2..7,
            text: "🙂",
        },
    );
    assert_eq!(result.outcome, ImeEditOutcome::Rejected);
    assert_eq!(result.caret_byte, None);
    assert_eq!(
        *registry.calls.borrow(),
        vec![Call::Replace {
            token: 1,
            range: 2..7,
            with: "🙂".into()
        }]
    );
    assert_eq!(registry.comp_range, Some(2..7));
}

#[test]
fn accepted_replacement_returns_the_actual_end_not_the_input_length() {
    use openapp_widget::{ImeEditOutcome, ImeModelEdit};
    let mut registry = RecordingRegistry::new(Some(2..7), true);
    let result = registry.ime_apply(
        TextModelToken::new(1),
        ImeModelEdit::Commit {
            range: 2..7,
            text: "🙂very long input",
        },
    );
    assert_eq!(result.outcome, ImeEditOutcome::Applied);
    assert_eq!(result.caret_byte, Some(3));
    assert_eq!(
        registry.calls.borrow().last(),
        Some(&Call::Commit { token: 1 })
    );
}

#[test]
fn document_refusal_preserves_preedit_and_boxed_cancel_is_explicit() {
    use openapp_widget::{
        EventCtx, EventResult, ImeDocumentAdapter, ImeDocumentEdit, ImeEditOutcome, PaintCtx,
        Renderable, Widget,
    };
    use std::{cell::Cell, rc::Rc};
    #[derive(Clone)]
    struct Document {
        preedit: Rc<RefCell<Option<String>>>,
        cancels: Rc<Cell<usize>>,
    }
    impl ImeDocumentAdapter for Document {
        fn preedit(&self) -> Option<String> {
            self.preedit.borrow().clone()
        }
        fn can_commit_input(&self) -> bool {
            false
        }
        fn edit(
            &self,
            _: &dyn Widget,
            _: &mut EventCtx<'_>,
            edit: ImeDocumentEdit<'_>,
        ) -> ImeEditOutcome {
            assert!(
                matches!(edit, ImeDocumentEdit::Cancel),
                "refused commit never reaches the recipient"
            );
            self.cancels.set(self.cancels.get() + 1);
            self.preedit.borrow_mut().take();
            ImeEditOutcome::Applied
        }
    }
    /// An adapter with the default edit: preedit and commit become IME events
    /// for the recipient's `handle`; cancellation is rejected, never encoded.
    struct EventAdapter;
    impl ImeDocumentAdapter for EventAdapter {
        fn preedit(&self) -> Option<String> {
            Some("🙂".into())
        }
    }
    impl Renderable for Document {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for Document {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
    }
    struct EventOnly;
    impl Renderable for EventOnly {
        fn paint(
            &self,
            _: &mut PaintCtx<'_>,
            _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        ) {
        }
    }
    impl Widget for EventOnly {
        fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
            None
        }
        fn handle(
            &self,
            _: &mut EventCtx<'_>,
            _: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
        ) -> EventResult {
            panic!("cancellation must never be encoded as a commit event")
        }
    }
    openapp_test_worker::on_main(|| {
        let document = Document {
            preedit: Rc::new(RefCell::new(Some("🙂".into()))),
            cancels: Rc::new(Cell::new(0)),
        };
        let boxed: Box<dyn Widget> = Box::new(document.clone());
        let scope = openapp_signals::SignalScope::new();
        let mut interception = openapp_widget::InterceptionStack::new();
        let mut effects = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut effects);
        assert_eq!(
            document.apply(&boxed, &mut ctx, ImeDocumentEdit::Commit("confirmed")),
            ImeEditOutcome::Rejected
        );
        assert_eq!(document.preedit().as_deref(), Some("🙂"));
        assert_eq!(
            EventAdapter.apply(&EventOnly, &mut ctx, ImeDocumentEdit::Cancel),
            ImeEditOutcome::Rejected
        );
        assert_eq!(document.preedit().as_deref(), Some("🙂"));
        assert_eq!(
            document.apply(&boxed, &mut ctx, ImeDocumentEdit::Cancel),
            ImeEditOutcome::Applied
        );
        assert_eq!(document.preedit(), None);
        assert_eq!(document.cancels.get(), 1);
        assert_eq!(
            document.apply(&boxed, &mut ctx, ImeDocumentEdit::Cancel),
            ImeEditOutcome::Unchanged
        );
        assert_eq!(document.cancels.get(), 1);
    });
}
