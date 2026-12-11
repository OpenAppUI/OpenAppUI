//! **The editors' ONE __test-support caret door.**
//!
//! The six editors answer their caret facts to tests through ONE target,
//! [`EditorProbeTarget`], read by the testkit's `EditorProbe::of(&editor)` —
//! its only caller. The caret's rect comes from the editor's ONE
//! `edit_document()`, the document its mount hands the runtime's caret view,
//! so a detached fixture probes the answers the mounted view gives.
//!
//! An operation an editor does not have panics LOUDLY, naming the editor and
//! the operation — there is no empty default to make an assertion vacuous.

use std::{rc::Rc, sync::Arc};

use openapp_geo::space::{Local, Rect};
use openapp_text::{Caret, DocCaret, LaidOutParagraph};

/// The editors' caret face for tests (doc-hidden; `__test-support`). Read it
/// through the testkit's `EditorProbe::of(&editor)`.
pub trait EditorProbeTarget {
    /// Identity of the single-line field's prepared caret-follow publication.
    fn probe_caret_follow_source(&self) -> u64 {
        not_this_editors_op(self.probe_editor_name(), "caret_follow_source")
    }
    /// Changed word rows from the exact prepared document geometry.
    fn probe_spell_damage(
        &self,
        _before: &[openapp_text::MisspelledSpan],
        _after: &[openapp_text::MisspelledSpan],
    ) -> Vec<Rect<Local>> {
        not_this_editors_op(self.probe_editor_name(), "spell_damage")
    }
    /// Current canonical spelling ranges.
    fn probe_spell_spans(&self) -> Vec<openapp_text::MisspelledSpan> {
        not_this_editors_op(self.probe_editor_name(), "spell_spans")
    }
    /// Execute a deterministic pass through the production spelling session.
    fn probe_spell_pass(
        &self,
        _provider: std::sync::Arc<dyn openapp_text::SpellCheckProvider + Send + Sync>,
        _locale: &openapp_geo::Locale,
    ) {
        not_this_editors_op(self.probe_editor_name(), "spell_pass")
    }

    /// Install the optional correction-store override through the testkit.
    fn probe_install_spell_store(
        &self,
        _store: Rc<std::cell::RefCell<dyn openapp_text::SpellCheckStore>>,
    ) {
        not_this_editors_op(self.probe_editor_name(), "install_spell_store")
    }
    /// The editor's name, for the loud "not this editor's op" panic.
    fn probe_editor_name(&self) -> &'static str;
    /// The owned mount declaration for an explicitly detached model fixture.
    /// Register the exact production factory for a detached model fixture.
    fn probe_register_model(&self, registry: &mut dyn openapp_widget::TextModelRegistry) {
        self.probe_ime_binding().register_for_test(registry);
    }
    /// The owned mount declaration used by detached model fixtures.
    fn probe_ime_binding(&self) -> openapp_widget::ImeBinding {
        not_this_editors_op(self.probe_editor_name(), "register_model")
    }
    /// The editor's caret (a clone sharing its Signal cells); `None` before
    /// one is installed.
    fn probe_caret(&self) -> Option<Caret>;
    /// RichDocArea's document caret.
    fn probe_doc_caret(&self) -> DocCaret;
    /// Install `caret` on a detached editor (the production path installs it
    /// at text-model registration).
    fn probe_install_caret(&self, caret: Caret);
    /// The paragraph the last preparation shaped (the one the paint drew and
    /// every caret / hit query measures).
    fn probe_paragraph(&self) -> Option<Arc<LaidOutParagraph>>;
    /// The caret bar's widget-local rect — the editor's edit document's
    /// answer (the same the runtime's caret view gives).
    fn probe_caret_local_rect(&self) -> Option<Rect<Local>>;
    /// The reserved line box the caret bar falls back to.
    fn probe_caret_height(&self) -> f32;
    /// Where a visual-line Down from `pos` in `text` lands over `para` — the
    /// production `caret_edit::visual_line_move` an area's ArrowDown runs.
    fn probe_move_caret_down_with_layout(
        &self,
        para: &LaidOutParagraph,
        text: &str,
        pos: usize,
    ) -> usize;
}

/// The loud answer to an operation an editor does not have.
pub(crate) fn not_this_editors_op(editor: &str, op: &str) -> ! {
    panic!("EditorProbe: {editor} has no `{op}` (not this editor's op)")
}
