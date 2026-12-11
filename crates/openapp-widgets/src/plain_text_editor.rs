//! A common handle for application tools shared by single and multiline editors.
use crate::{TextAreaHandle, TextFieldHandle};
use openapp_geo::WidgetId;
use openapp_signals::ReadSignal;
use openapp_text::{Caret, TextError, TextModel};
use std::ops::Range;

/// The existing field or area's canonical model, caret, selection and history.
/// This handle does not create another editing buffer.
pub enum PlainTextEditorHandle<M: TextModel + 'static> {
    /// Single-line editor.
    Field(TextFieldHandle<M>),
    /// Multiline editor.
    Area(TextAreaHandle<M>),
}
impl<M: TextModel + 'static> Clone for PlainTextEditorHandle<M> {
    fn clone(&self) -> Self {
        match self {
            Self::Field(h) => Self::Field(h.clone()),
            Self::Area(h) => Self::Area(h.clone()),
        }
    }
}
impl<M: TextModel + 'static> From<TextFieldHandle<M>> for PlainTextEditorHandle<M> {
    fn from(value: TextFieldHandle<M>) -> Self {
        Self::Field(value)
    }
}
impl<M: TextModel + 'static> From<TextAreaHandle<M>> for PlainTextEditorHandle<M> {
    fn from(value: TextAreaHandle<M>) -> Self {
        Self::Area(value)
    }
}
macro_rules! forward {
    ($this:expr, $method:ident $(, $arg:expr)*) => {
        match $this { Self::Field(h) => h.$method($($arg),*), Self::Area(h) => h.$method($($arg),*) }
    };
}
impl<M: TextModel + 'static> PlainTextEditorHandle<M> {
    /// Read the full canonical source.
    pub fn text(&self) -> String {
        forward!(self, text).to_string()
    }
    /// Replace the source through the editor's existing local history.
    pub fn set_text(&self, text: &str) {
        forward!(self, set_text, text);
    }
    /// Replace a byte range, retaining the editor's composition safeguards.
    pub fn replace(&self, range: Range<usize>, text: &str) -> Result<usize, TextError> {
        forward!(self, replace, range, text)
    }
    /// Select a range in Unicode scalar units.
    pub fn select(&self, range: Range<usize>) {
        forward!(self, select, range);
    }
    /// Place the caret at the end of the canonical source.
    pub fn caret_to_end(&self) {
        let n = self.text().chars().count();
        self.select(n..n);
    }
    /// Read the active composition's marked byte range.
    pub fn composition_range(&self) -> Option<Range<usize>> {
        forward!(self, composition_range)
    }
    /// Observe the source.
    pub fn text_signal(&self) -> ReadSignal<String> {
        let source = forward!(self, text_signal);
        openapp_signals::derived(move || source.get().to_string())
    }
    /// Observe registration of the canonical caret.
    pub fn caret_signal(&self) -> ReadSignal<Option<Caret>> {
        forward!(self, caret_signal)
    }
    /// Observe the primary selection in Unicode scalar units.
    pub fn selection_signal(&self) -> ReadSignal<Option<Range<usize>>> {
        forward!(self, selection_signal)
    }
    /// Observe native focus.
    pub fn has_focus_signal(&self) -> ReadSignal<bool> {
        forward!(self, has_focus_signal)
    }
    /// The editor's registered widget identity.
    pub fn widget_id(&self) -> Option<WidgetId> {
        forward!(self, widget_id)
    }
}
