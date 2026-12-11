//! Construction and mount ownership for the four model editor views.
use openapp_signals::Signal;
use openapp_signals::SignalBinding;
use openapp_text::{Caret, SharedTextModel, TextModel};
use std::{cell::RefCell, rc::Rc};

/// Observation and caret subscription are installed exactly once per view.
pub(crate) struct ObservedModel<M: TextModel + 'static> {
    pub(crate) model: SharedTextModel<M>,
    pub(crate) caret: Signal<Option<Caret>>,
    pub(crate) observation: Rc<super::observation::EditorObservation>,
}
pub(crate) fn observe<M: TextModel + 'static>(model: SharedTextModel<M>) -> ObservedModel<M> {
    let model = model.bind_view();
    let caret = Signal::new_shared_payload(None);
    let changes = super::caret_edit::observe_shared_text(&model, caret.clone());
    let observation =
        super::observation::EditorObservation::new(model.publication(), caret.clone(), changes);
    ObservedModel {
        model,
        caret,
        observation,
    }
}

/// A model view has its own caret and gate even when the model is shared.
pub(crate) struct ModelView<M: TextModel + 'static> {
    pub(crate) model: SharedTextModel<M>,
    pub(crate) caret: Signal<Option<Caret>>,
    pub(crate) gate: Rc<super::EditGate>,
}
pub(crate) struct EditPolicy {
    pub(crate) password: bool,
    pub(crate) single_line: bool,
    pub(crate) max_length: Option<usize>,
}
/// Own all common state before publishing it to pre-build handles and menus.
pub(crate) struct ModelState<M: TextModel + 'static>(super::ModelEditor<M>);
impl<M: TextModel + 'static> ModelState<M> {
    pub(crate) fn new(
        view: ModelView<M>,
        policy: EditPolicy,
        transform: openapp_style::TextTransform,
        enabled: crate::spell_runner::SpellcheckConfig,
    ) -> Self {
        let spell =
            crate::spell_runner::SpellRunner::new(super::spell::model_source(view.model.clone()));
        spell.configure_enabled(enabled.into_binding(), !policy.password);
        Self(super::ModelEditor {
            model: view.model,
            caret: view.caret,
            gate: view.gate,
            cache: Rc::new(crate::field_paragraph_cache::FieldParagraphCache::new(
                policy.password,
                transform,
            )),
            spell,
            document_view: Rc::new(RefCell::new(None)),
            repaint: RefCell::new(None),
            bound_value: None,
            edit_revision: None,
            password: policy.password,
            single_line: policy.single_line,
            max_length: policy.max_length,
            extraction: super::clipboard::plain_selection,
            styled_paste: None,
        })
    }
    pub(crate) fn bound(
        mut self,
        value: Option<SignalBinding<String>>,
        revision: Option<Signal<u64>>,
    ) -> Self {
        self.0.bound_value = value;
        self.0.edit_revision = revision;
        self
    }
    pub(crate) fn finish(self, slot: &super::ActionsSlot<M>) -> Rc<super::ModelEditor<M>> {
        let actions = Rc::new(self.0);
        let _ = slot.set(Rc::clone(&actions));
        actions
    }
}
impl<M: openapp_text::StyledTextModel<Style = openapp_text::RichStyle> + 'static> ModelState<M> {
    pub(crate) fn styled(mut self) -> Self {
        self.0.extraction = super::clipboard::styled_selection;
        self.0.styled_paste = Some(super::clipboard::replace_styled);
        self
    }
}
pub(crate) fn default_menu<M: TextModel + 'static>(
    actions: &Rc<super::ModelEditor<M>>,
) -> Option<Box<dyn crate::context_menu::ContextMenuSource>> {
    Some(Box::new(
        crate::context_menu::DefaultTextContextMenu::new()
            .with_ops(Rc::clone(actions) as Rc<dyn crate::context_menu::TextEditOps>),
    ))
}

/// Publish the same weak document used by caret, clipboard and spelling reads.
pub(crate) fn document_factory<M: TextModel + 'static>(
    actions: Rc<super::ModelEditor<M>>,
    bounds: Rc<openapp_widget::GeometryBounds>,
    shape: crate::typography::EditorShape,
    frame: Box<dyn Fn() -> Option<super::caret::CaretFrame>>,
) -> impl FnOnce(Caret) -> Rc<dyn super::caret::EditDocument> {
    move |mounted| {
        let document: Rc<dyn super::caret::EditDocument> = Rc::new(super::caret::PullDocument {
            model: actions.model.clone(),
            caret: actions.caret.clone(),
            cache: Rc::clone(&actions.cache),
            actions: Rc::clone(&actions),
            bounds,
            mounted,
            shape,
            frame,
        });
        *actions.document_view.borrow_mut() = Some(Rc::downgrade(&document));
        document
    }
}

/// Common mount tail after the host declares its viewport and pseudo-state.
pub(crate) fn mount<M: TextModel + 'static>(
    actions: &Rc<super::ModelEditor<M>>,
    mount: &openapp_widget::MountCtx<'_>,
    id: openapp_signals::ReadSignal<Option<openapp_geo::WidgetId>>,
    ime: openapp_widget::ImeBinding,
    auto_focus: bool,
) {
    actions.spell.attach_mounted(
        mount,
        id,
        super::spell::mounted_damage(&actions.document_view),
    );
    mount.editor(openapp_widget::EditorMount::ime(ime));
    if auto_focus && actions.gate.permits_input() {
        mount.initial_focus();
    }
    actions.spell.kick();
}
