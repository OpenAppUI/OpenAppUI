//! Shared checked editor preparation and accessible bounded form composition.
use crate::{column, text, Column};
use openapp_widget::{MaybeSignal, Widget};
use std::rc::Rc;

/// Why a field cannot be applied yet.
///
/// `Invalid` for a rejected spelling, `Composing` while a native composition is open and `Disabled` for a disabled field; returned by [`EditorPreparation::prepare`](crate::EditorPreparation::prepare).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorPreparationError {
    /// The editor rejected its pending spelling.
    Invalid,
    /// Finish or cancel native text composition first.
    Composing,
    /// The editor no longer accepts edits.
    Disabled,
}
impl std::fmt::Display for EditorPreparationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Shown in the form's error summary: the active locale's words.
        use crate::bundled_i18n::tr;
        f.write_str(&match self {
            Self::Invalid => tr!("editor-preparation-invalid"),
            Self::Composing => tr!("editor-preparation-composing"),
            Self::Disabled => tr!("editor-preparation-disabled"),
        })
    }
}
impl std::error::Error for EditorPreparationError {}
/// What an editor does when the form that contains it is about to apply or
/// to reload: the two operations of an [`EditorPreparation`].
///
/// A named operation, not a pair of closures: an editor's handle (or a small
/// type that holds it) implements this, and a form calls it.
///
/// User-implementable: required `prepare`; every other item has a default.
/// An application's own editor implements it for the type that holds its
/// draft, and hands it to a form as an [`EditorPreparation`].
pub trait PrepareEditor {
    /// Make the editor's draft ready for validation: commit pending text, and
    /// refuse while the draft cannot be applied. Forces no reactive flush and
    /// changes no application state of its own.
    ///
    /// # Errors
    /// The reason the draft is not ready ([`EditorPreparationError`]):
    /// `Composing` while a native composition is open, `Invalid` for a
    /// rejected spelling, and `Disabled` when the editor no longer accepts
    /// edits (a disabled number field refuses this way).
    fn prepare(&self) -> Result<(), EditorPreparationError>;
    /// Discard provisional spelling or native composition. An editor with
    /// nothing provisional keeps this default, which does nothing.
    fn cancel(&self) {}
}

/// A retained operation that makes an editor's draft ready for validation.
///
/// An editor hands it to its form, which calls [`EditorPreparation::prepare`](crate::EditorPreparation::prepare) before Apply and [`EditorPreparation::cancel`](crate::EditorPreparation::cancel) before a reload; see [`PrepareEditor`](crate::PrepareEditor).
#[derive(Clone)]
pub struct EditorPreparation {
    editor: Rc<dyn PrepareEditor>,
}
impl EditorPreparation {
    /// Retain an editor's preparation.
    pub fn new(editor: impl PrepareEditor + 'static) -> Self {
        Self {
            editor: Rc::new(editor),
        }
    }
    /// One preparation over several editors: each is prepared in order and the
    /// first refusal is the answer; a cancel reaches every one.
    pub fn all(parts: Vec<EditorPreparation>) -> Self {
        Self::new(AllEditors(parts))
    }
    /// Discard a provisional edit before reloading application state.
    pub fn cancel(&self) {
        self.editor.cancel();
    }
    /// Prepare without forcing a reactive flush or changing application state.
    ///
    /// # Errors
    /// The reason the draft is not ready ([`EditorPreparationError`]).
    pub fn prepare(&self) -> Result<(), EditorPreparationError> {
        self.editor.prepare()
    }
}
struct AllEditors(Vec<EditorPreparation>);
impl PrepareEditor for AllEditors {
    fn prepare(&self) -> Result<(), EditorPreparationError> {
        self.0.iter().try_for_each(EditorPreparation::prepare)
    }
    fn cancel(&self) {
        for part in &self.0 {
            part.cancel();
        }
    }
}
/// Build a real control with its name, optional help and accessible error text.
/// Errors remain visible paragraphs as well as relationships, including on
/// platforms whose native adapter does not speak error relationships.
pub fn form_field(
    label: impl Into<MaybeSignal<String>>,
    help: Option<MaybeSignal<String>>,
    error: impl Into<FieldValidation>,
    child: impl Widget + 'static,
) -> Column {
    // The control stays a direct child: a wrapper container would re-place it
    // (a non-root container cross-fills and centres its body), changing every
    // existing field. Invalid presentation is the visible error paragraph plus
    // the semantic invalid state `associate_form_row` publishes on the control.
    let validation = error.into();
    let label = text(label);
    let help = validation.help(help);
    let has_help = help.is_some();
    let help = help.map(text);
    let error = text(validation.message());
    let mut result = column()
        .gap(openapp_style::SpacingStep::Sm)
        .child(label)
        .child(child);
    if let Some(help) = help {
        result = result.child(help);
    }
    result = result.child(error);
    crate::labeled::associate_form_row(
        &mut result,
        crate::labeled::FormAssociation {
            label: 0,
            control: 1,
            help: has_help.then_some(2),
            error: Some(if has_help { 3 } else { 2 }),
            validation: Some(validation),
        },
    );
    result
}
/// Compose bounded keyed form rows through the existing reconciler. Surviving
/// keys preserve controls; drafts that survive removal belong to session state.
pub fn keyed_form<T: 'static, K: Eq + std::hash::Hash + Clone + 'static, W: Widget + 'static>(
    items: impl Fn() -> Vec<T> + 'static,
    key: impl Fn(&T) -> K + 'static,
    view: impl Fn(&T) -> W + 'static,
) -> openapp_widget::ForEach<K> {
    openapp_widget::for_each(items, key, view)
}
/// A visible, selectable validation summary, suitable for navigating with AT.
///
/// It is a [selectable](crate::Text::selectable) [`Text`](crate::Text): a Tab stop while it shows
/// a message, and none while the message is empty or only whitespace.
pub fn form_error_summary(error: impl Into<MaybeSignal<String>>) -> crate::Text {
    text(error).selectable(true)
}

#[path = "form_validation.rs"]
mod validation;
pub use validation::{
    focus_first_invalid, form_validation_summary, FieldTarget, FieldValidation, FormIssue,
    ValidationFocus, ValidationSeverity,
};
