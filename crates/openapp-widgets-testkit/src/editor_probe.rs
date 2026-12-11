//! **The ONE editor caret door for tests.**
//!
//! `EditorProbe::of(&editor)` reads an editor's caret face through the
//! editors' one __test-support target (`openapp_widgets::EditorProbeTarget`):
//! its caret, its document caret (RichDocArea), installing a caret on a
//! detached editor, the paragraph its last preparation shaped, the caret
//! bar's widget-local rect (the editor's ONE edit document — the answer the
//! mounted runtime's caret view gives), its reserved line box, and an area's
//! visual-line Down. An operation the editor does not have panics loudly,
//! naming the editor and the operation.

use std::sync::Arc;

use openapp_geo::space::{Local, Rect};
use openapp_text::{Caret, DocCaret, LaidOutParagraph};
use openapp_widgets::EditorProbeTarget;

/// An editor's caret face for a test (TextField, TextArea, RichTextField,
/// RichTextArea, CodeArea, RichDocArea).
#[derive(Clone, Copy)]
pub struct EditorProbe<'a> {
    editor: &'a dyn EditorProbeTarget,
}

impl<'a> EditorProbe<'a> {
    /// The field's actual prepared caret-follow signal identity, for exact trace fan-out assertions.
    pub fn caret_follow_source(&self) -> u64 {
        self.editor.probe_caret_follow_source()
    }

    /// Changed word rows from the editor's production damage resolver.
    pub fn spell_damage(
        &self,
        before: &[openapp_text::MisspelledSpan],
        after: &[openapp_text::MisspelledSpan],
    ) -> Vec<Rect<Local>> {
        self.editor.probe_spell_damage(before, after)
    }

    /// Read the editor's canonical spelling ranges.
    pub fn spell_spans(&self) -> Vec<openapp_text::MisspelledSpan> {
        self.editor.probe_spell_spans()
    }
    /// Drive the production session with a deterministic provider.
    pub fn spell_pass<P: openapp_text::SpellCheckProvider + Send + Sync + 'static>(
        &self,
        provider: P,
        locale: &openapp_geo::Locale,
    ) {
        self.editor
            .probe_spell_pass(std::sync::Arc::new(provider), locale);
    }

    /// Install the optional dictionary/ignore override on the real editor owner.
    pub fn install_spell_store_for_test(
        &self,
        store: std::rc::Rc<std::cell::RefCell<dyn openapp_text::SpellCheckStore>>,
    ) {
        self.editor.probe_install_spell_store(store);
    }

    /// The probe of `editor`.
    pub fn of(editor: &'a dyn EditorProbeTarget) -> Self {
        Self { editor }
    }

    /// Consume the production owned model factory for a detached fixture.
    pub fn register_model(&self, registry: &mut dyn openapp_widget::TextModelRegistry) {
        self.editor.probe_register_model(registry);
    }

    /// The editor's caret (a clone sharing its Signal cells); `None` before
    /// one is installed.
    pub fn caret(&self) -> Option<Caret> {
        self.editor.probe_caret()
    }

    /// RichDocArea's document caret.
    pub fn doc_caret(&self) -> DocCaret {
        self.editor.probe_doc_caret()
    }

    /// Install `caret` on a detached editor.
    pub fn install_caret(&self, caret: Caret) {
        self.editor.probe_install_caret(caret);
    }

    /// Bind a detached fixture to its registered model identity.
    pub fn bind_caret(
        &self,
        caret: Caret,
        token: openapp_widget::TextModelToken,
        model_id: openapp_text::TextModelId,
    ) {
        assert_eq!(caret.model_id(), model_id);
        assert_eq!(model_id.to_token(), token);
        self.install_caret(caret);
    }
    /// Observe all cursors through their canonical caret state.
    pub fn cursors(&self) -> Option<openapp_signals::ReadSignal<Vec<openapp_text::CursorPos>>> {
        self.caret().map(|caret| caret.cursors_signal())
    }
    /// Add a cursor to the canonical caret.
    pub fn add_cursor(&self, position: usize, make_primary: bool) {
        self.caret()
            .expect("installed caret")
            .add_cursor(position, make_primary);
    }
    /// Clear secondary cursors through the canonical caret.
    pub fn clear_secondary_cursors(&self) {
        self.caret()
            .expect("installed caret")
            .clear_secondary_cursors();
    }
    /// Drive the existing multi-cursor fixture protocol against its registry.
    pub fn multi_cursor_type(
        &self,
        registry: &mut openapp_text::caret::TextModelRegistryImpl,
        ch: char,
    ) -> Option<()> {
        let caret = self.caret()?;
        let typed = ch.to_string();
        let original = caret.cursors_value();
        let mut sorted = original.clone();
        sorted.sort_by_key(|cursor| std::cmp::Reverse(cursor.position));
        for cursor in &sorted {
            let _ = registry.with_mut(caret.model_id(), |model| {
                let at = openapp_text::BytePos(cursor.position);
                let _ = model.replace(at..at, &typed);
            });
        }
        let positions: Vec<_> = original
            .iter()
            .map(|cursor| openapp_text::CursorPos::point(cursor.position + typed.len()))
            .collect();
        caret.for_each_cursor(|index, old| positions.get(index).copied().unwrap_or(old));
        Some(())
    }

    /// The paragraph the editor's last preparation shaped.
    pub fn paragraph(&self) -> Option<Arc<LaidOutParagraph>> {
        self.editor.probe_paragraph()
    }

    /// The caret bar's widget-local rect (the editor's edit document's answer).
    pub fn caret_local_rect(&self) -> Option<Rect<Local>> {
        self.editor.probe_caret_local_rect()
    }

    /// The reserved line box the caret bar falls back to.
    pub fn caret_height(&self) -> f32 {
        self.editor.probe_caret_height()
    }

    /// Where an area's visual-line Down from `pos` in `text` lands over `para`.
    pub fn move_caret_down_with_layout(
        &self,
        para: &LaidOutParagraph,
        text: &str,
        pos: usize,
    ) -> usize {
        self.editor
            .probe_move_caret_down_with_layout(para, text, pos)
    }
}

/// `editor.probe()` — [`EditorProbe::of`] in method position, so a probe
/// reads at the end of the editor expression (a builder chain, a borrow, a
/// downcast) that produced the editor.
pub trait EditorProbeExt {
    /// The editor's [`EditorProbe`].
    fn probe(&self) -> EditorProbe<'_>;
}

impl<T: EditorProbeTarget> EditorProbeExt for T {
    fn probe(&self) -> EditorProbe<'_> {
        EditorProbe::of(self)
    }
}
