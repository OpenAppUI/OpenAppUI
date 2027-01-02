//! The text a document paragraph owns.
use crate::StyledString;
use std::rc::Rc;

/// A paragraph's styled text, shared between copies of the paragraph.
///
/// The document history records a step by cloning the document, and layout
/// keeps its own copy of what it shaped. Sharing makes such a copy cost a
/// pointer per paragraph; the text is copied only for a paragraph that is
/// edited while another copy still holds it.
///
/// The string records no undo steps of its own: the document history is the
/// only undo a document has.
#[derive(Debug, Clone)]
pub(crate) struct ParagraphText(Rc<StyledString>);

impl ParagraphText {
    pub(crate) fn new(mut text: StyledString) -> Self {
        text.stop_recording_history();
        Self(Rc::new(text))
    }

    /// The text for editing. Copies it first when another copy of the
    /// paragraph still shares it.
    pub(crate) fn edit(&mut self) -> &mut StyledString {
        let text = Rc::make_mut(&mut self.0);
        // A string assigned through this reference may have been recording.
        text.stop_recording_history();
        text
    }

    /// Whether both hold equal text; a shared allocation answers at once.
    pub(super) fn same_text(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0) || self.as_str() == other.as_str()
    }

    /// Whether `self` and `other` hold the same allocation.
    #[cfg(test)]
    pub(crate) fn shares_with(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for ParagraphText {
    type Target = StyledString;
    fn deref(&self) -> &StyledString {
        &self.0
    }
}

impl From<StyledString> for ParagraphText {
    fn from(text: StyledString) -> Self {
        Self::new(text)
    }
}

impl Default for ParagraphText {
    fn default() -> Self {
        Self::new(StyledString::default())
    }
}
