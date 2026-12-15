//! Handle-visible observations share the lifetime of an editor binding.
use openapp_signals::Signal;
use openapp_text::Caret;
use std::{ops::Range, rc::Rc};

pub(crate) struct EditorObservation {
    pub(crate) _model_changes: openapp_signals::EventSubscription,
    pub(crate) publication: openapp_text::TextObservations,
    pub(crate) selection: openapp_signals::ReadSignal<Option<Range<usize>>>,
    pub(crate) node_states: openapp_widget::MountBound<openapp_widget::PseudoBits>,
    pub(crate) has_focus: openapp_signals::ReadSignal<bool>,
}

impl EditorObservation {
    pub(crate) fn new(
        publication: openapp_text::TextObservations,
        caret: Signal<Option<Caret>>,
        model_changes: openapp_signals::EventSubscription,
    ) -> Rc<Self> {
        let node_states = openapp_widget::MountBound::new();
        Rc::new(Self {
            _model_changes: model_changes,
            publication,
            selection: openapp_signals::derived(move || {
                caret.get().and_then(|caret| caret.selection())
            }),
            has_focus: openapp_signals::derived({
                let states = node_states.clone();
                move || {
                    states
                        .get()
                        .is_some_and(|bits| bits & openapp_widget::pseudo::FOCUS != 0)
                }
            }),
            node_states,
        })
    }
}
