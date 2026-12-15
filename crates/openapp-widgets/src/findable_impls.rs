//! `Findable` implementations for [`TextField`](crate::TextField),
//! [`TextArea`](crate::TextArea) and [`Text`](crate::Text).
//!
//! The widget files do not carry these impl blocks; the impls live together
//! here, where the FindBar finds them.
//!
//! # Co-located here (not in `text_field.rs` / `text_area.rs` /
//! `text.rs`)
//!
//! The implementations share one search pipeline (`find_in`). Co-locating
//! them in one file:
//!
//! 1. Keeps the boundary explicit (a single grep for `findable_impls`
//!    yields the canonical site).
//! 2. Avoids forcing the widgets' own files to grow with helpers
//!    they don't need.
//! 3. Mirrors the way `openapp-paint` co-locates widget
//!    paint helpers under `paint_helpers.rs`.
//!
//! Widgets expose these implementations through `Widget::as_findable`.

use openapp_text::{
    FindMatch, FindOptions, Findable, ReplaceAllTransaction, StyledTextModel, TextModel,
};

use crate::editor::EditorCore;
use crate::rich_text_area::RichTextArea;
use crate::rich_text_field::RichTextField;
use crate::text::Text;
use crate::text_area::TextArea;
use crate::text_field::TextField;

/// findable-v2 boundary panic message: the text-widget `Findable` impls
/// ONLY ever mint [`FindMatch::bytes`] anchors in their `find`, and the
/// framework threads each anchor back to the SAME widget, so `byte_range`
/// is always `Some`. A `None` here would mean a foreign (index / keyed)
/// anchor reached a text widget — a framework contract violation.
const EXPECT_BYTE_ANCHOR: &str =
    "findable-v2: text widget received a non-byte FindMatch anchor (byte_range() == None)";

// ─────────────────────────────────────────────────────────────────────────
// Helpers
// ─────────────────────────────────────────────────────────────────────────

pub(crate) use crate::prepared_find_query::find_in;

// ─────────────────────────────────────────────────────────────────────────
// impl Findable for TextField<M>
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> Findable for TextField<M> {
    fn query_status(&self, query: &str, opts: FindOptions) -> openapp_platform::FindQueryStatus {
        crate::prepared_find_query::query_status(query, opts)
    }
    fn find_revision(&self) -> Option<u64> {
        Some(self.revision_for_findable())
    }
    fn find_text_len(&self) -> Option<usize> {
        Some(self.plaintext_for_findable().len())
    }

    fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch> {
        let haystack = self.plaintext_for_findable();
        // findable-v2: wrap each byte range as an opaque FindMatch anchor at
        // this widget's own boundary.
        find_in(&haystack, query, opts)
            .into_iter()
            .map(FindMatch::bytes)
            .collect()
    }

    fn highlight_match(&self, m: FindMatch) {
        // v0.1: store the highlighted range so the paint body can
        // render it later. The TextField widget already exposes a
        // `caret`-driven selection mechanism; we route the highlight
        // through the caret as a one-shot selection. Storage path
        // lives on the TextField itself. findable-v2: unwrap the opaque
        // anchor at this widget's own boundary.
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        self.set_find_highlight_for_findable(Some(range));
    }

    fn scroll_to(&self, _m: FindMatch) {
        // Single-line TextField: horizontal scroll for over-wide
        // content is a Phase-2 minimum; v0.1 no-ops.
    }

    fn replace(&self, m: FindMatch, with: &str) -> bool {
        // SA18 #1 + SA19 #1 binding: TextModel::replace returns
        // Result<usize, TextError>; Findable::replace flattens to
        // `bool` via `is_ok()`. findable-v2: unwrap the opaque anchor at
        // this widget's own boundary.
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        if !self.editor_gate().permits_edit() {
            return false;
        }
        self.replace_for_findable(range, with).is_ok()
    }

    fn clear_find_highlights(&self) {
        self.set_find_highlight_for_findable(None);
    }

    fn begin_replace_all_transaction(&self) -> ReplaceAllTransaction {
        if !self.editor_gate().permits_edit() {
            return ReplaceAllTransaction::noop();
        }
        // A4-12 — atomic Replace All for any history-bearing model. Open the
        // undo bracket through the object-safe `TextModel::try_begin_transaction`
        // funnel (the G16 seam) so the FindBar's right-to-left replace loop
        // pushes ONE undo entry rather than N. A bare-`String`-bound widget
        // returns `false` (no history) and falls through to `Noop`.
        //
        // Supersedes the concrete `downcast_mut::<EditHistory<openapp_text::GapBuffer>>()`, which
        // opened NO transaction for any other inner buffer (witness:
        // `EditHistory<GapBuffer>` under `CodeArea` → 3 undo steps for a
        // 3-match Replace-All instead of 1).
        if self.begin_undo_transaction_for_findable() {
            ReplaceAllTransaction::with_edit_history_token(1)
        } else {
            ReplaceAllTransaction::noop()
        }
    }

    fn commit_replace_all_transaction(&self, txn: ReplaceAllTransaction) {
        // Pair with `begin_replace_all_transaction` only when the
        // handle records a real transaction; the no-op handle
        // (history-less model) drops without side effects.
        if txn.edit_history_token().is_some_and(|t| t != 0) {
            self.commit_undo_transaction_for_findable();
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// impl Findable for RichTextField<M>
//
// A4-22 — RichTextField joins the ⌘F pipeline as a first-class Findable,
// exactly like the plain `TextField` it mirrors (ARCH §9.9). The styled run
// model is irrelevant to find / replace (both operate on the plaintext + the
// byte-domain `TextModel::replace` supertrait), so this mirrors `TextField`'s
// single-line impl: `scroll_to` is a no-op (a single-line field has no
// vertical scroll), and the Replace-All undo bracket rides the object-safe
// `TextModel::try_begin_transaction` funnel (the framework-default
// `StyledString` accepts it → one undo step for an N-match Replace All).
// ─────────────────────────────────────────────────────────────────────────

impl<M: StyledTextModel + 'static> Findable for RichTextField<M> {
    fn query_status(&self, query: &str, opts: FindOptions) -> openapp_platform::FindQueryStatus {
        crate::prepared_find_query::query_status(query, opts)
    }
    fn find_revision(&self) -> Option<u64> {
        Some(self.revision_for_findable())
    }
    fn find_text_len(&self) -> Option<usize> {
        Some(self.plaintext_for_findable().len())
    }

    fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch> {
        let haystack = self.plaintext_for_findable();
        // findable-v2: wrap each byte range as an opaque FindMatch anchor at
        // this widget's own boundary.
        find_in(&haystack, query, opts)
            .into_iter()
            .map(FindMatch::bytes)
            .collect()
    }

    fn highlight_match(&self, m: FindMatch) {
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        self.set_find_highlight_for_findable(Some(range));
    }

    fn scroll_to(&self, _m: FindMatch) {
        // Single-line RichTextField: horizontal scroll for over-wide content is
        // a Phase-2 minimum; v0.1 no-ops (mirrors `TextField`).
    }

    fn replace(&self, m: FindMatch, with: &str) -> bool {
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        if !self.editor_gate().permits_edit() {
            return false;
        }
        self.replace_for_findable(range, with).is_ok()
    }

    fn clear_find_highlights(&self) {
        self.set_find_highlight_for_findable(None);
    }

    fn begin_replace_all_transaction(&self) -> ReplaceAllTransaction {
        if !self.editor_gate().permits_edit() {
            return ReplaceAllTransaction::noop();
        }
        // A4-22 — object-safe undo bracket via the `TextModel::try_begin_
        // transaction` funnel (the G16 seam). The framework-default
        // `StyledString` accepts it (begin/commit collapse the N replaces into
        // one undo step); a history-less model returns `false` → `Noop`.
        // Mirrors `TextField` / `RichTextArea`.
        if self.begin_undo_transaction_for_findable() {
            ReplaceAllTransaction::with_edit_history_token(1)
        } else {
            ReplaceAllTransaction::noop()
        }
    }

    fn commit_replace_all_transaction(&self, txn: ReplaceAllTransaction) {
        if txn.edit_history_token().is_some_and(|t| t != 0) {
            self.commit_undo_transaction_for_findable();
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// impl Findable for TextArea<M>
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> Findable for TextArea<M> {
    fn query_status(&self, query: &str, opts: FindOptions) -> openapp_platform::FindQueryStatus {
        crate::prepared_find_query::query_status(query, opts)
    }
    fn find_revision(&self) -> Option<u64> {
        Some(self.revision_for_findable())
    }
    fn find_text_len(&self) -> Option<usize> {
        Some(self.plaintext_for_findable().len())
    }

    fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch> {
        let haystack = self.plaintext_for_findable();
        // findable-v2: wrap each byte range as an opaque FindMatch anchor at
        // this widget's own boundary.
        find_in(&haystack, query, opts)
            .into_iter()
            .map(FindMatch::bytes)
            .collect()
    }

    fn highlight_match(&self, m: FindMatch) {
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        self.set_find_highlight_for_findable(Some(range));
    }

    fn scroll_to(&self, m: FindMatch) {
        // A4-11: bring the match's line into the `.max_rows`-capped viewport
        // (mirrors CodeArea/RichDocArea). The caret is not moved.
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        self.scroll_match_into_view_for_findable(range.start);
    }

    fn replace(&self, m: FindMatch, with: &str) -> bool {
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        if !self.editor_gate().permits_edit() {
            return false;
        }
        self.replace_for_findable(range, with).is_ok()
    }

    fn clear_find_highlights(&self) {
        self.set_find_highlight_for_findable(None);
    }

    fn begin_replace_all_transaction(&self) -> ReplaceAllTransaction {
        if !self.editor_gate().permits_edit() {
            return ReplaceAllTransaction::noop();
        }
        // A4-12 — object-safe undo bracket via the `TextModel::try_begin_
        // transaction` funnel (the G16 seam). The prior
        // `downcast_mut::<EditHistory<openapp_text::GapBuffer>>()` opened NO transaction for any
        // other inner buffer (witness: `EditHistory<GapBuffer>` → N undo steps
        // for an N-match Replace-All instead of one). Mirrors TextField/CodeArea.
        if self.begin_undo_transaction_for_findable() {
            ReplaceAllTransaction::with_edit_history_token(1)
        } else {
            ReplaceAllTransaction::noop()
        }
    }

    fn commit_replace_all_transaction(&self, txn: ReplaceAllTransaction) {
        if txn.edit_history_token().is_some_and(|t| t != 0) {
            self.commit_undo_transaction_for_findable();
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// impl Findable for CodeArea<M>
//
// The code-editor tier joins the ⌘F pipeline: plaintext find over the
// coherent snapshot, the CURRENT match painted as a find-yellow band,
// real scroll-to-match (vertical — the widget owns its own virtualized
// scroll, unlike TextArea's recorded-request v0.1), replace through the
// caret-recording path, and the Replace-All undo bracket via the same
// EditHistory<openapp_text::GapBuffer> downcast as the sibling widgets.
// ─────────────────────────────────────────────────────────────────────────

impl<M: TextModel + 'static> Findable for crate::code_area::CodeArea<M> {
    fn query_status(&self, query: &str, opts: FindOptions) -> openapp_platform::FindQueryStatus {
        crate::prepared_find_query::query_status(query, opts)
    }
    fn find_revision(&self) -> Option<u64> {
        Some(self.revision_for_findable())
    }
    fn find_text_len(&self) -> Option<usize> {
        Some(self.plaintext_for_findable().len())
    }

    fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch> {
        let haystack = self.plaintext_for_findable();
        find_in(&haystack, query, opts)
            .into_iter()
            .map(FindMatch::bytes)
            .collect()
    }

    fn highlight_match(&self, m: FindMatch) {
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        self.set_find_highlight_for_findable(Some(range));
    }

    fn scroll_to(&self, m: FindMatch) {
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        self.scroll_match_into_view_for_findable(range.start);
    }

    fn replace(&self, m: FindMatch, with: &str) -> bool {
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        self.replace_for_findable(range, with).is_ok()
    }

    fn clear_find_highlights(&self) {
        self.set_find_highlight_for_findable(None);
    }

    fn begin_replace_all_transaction(&self) -> ReplaceAllTransaction {
        // A4-12 — object-safe undo bracket via the `TextModel::try_begin_
        // transaction` funnel (the G16 seam). The prior
        // `downcast_mut::<EditHistory<openapp_text::GapBuffer>>()` opened NO transaction for the
        // CodeArea ship-gate model `EditHistory<GapBuffer>`, so a 3-match
        // Replace-All recorded 3 undo steps instead of one.
        if self.begin_undo_transaction_for_findable() {
            ReplaceAllTransaction::with_edit_history_token(1)
        } else {
            ReplaceAllTransaction::noop()
        }
    }

    fn commit_replace_all_transaction(&self, txn: ReplaceAllTransaction) {
        if txn.edit_history_token().is_some_and(|t| t != 0) {
            self.commit_undo_transaction_for_findable();
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// impl Findable for RichTextArea<M>
//
// Restores the find-pipeline reachability the cloned-from TextArea carries
// (clone-drift had dropped it). The styled run model is irrelevant to find /
// replace (both operate on the plaintext + the byte-domain TextModel::replace
// supertrait), so the impl mirrors TextArea's; the Replace-All transaction
// bracket downcasts to the framework-default StyledString (which implements a
// real UndoableTextModel transaction) so a Replace All is ONE undo step.
// ─────────────────────────────────────────────────────────────────────────

impl<M: StyledTextModel + 'static> Findable for RichTextArea<M> {
    fn query_status(&self, query: &str, opts: FindOptions) -> openapp_platform::FindQueryStatus {
        crate::prepared_find_query::query_status(query, opts)
    }
    fn find_revision(&self) -> Option<u64> {
        Some(self.revision_for_findable())
    }
    fn find_text_len(&self) -> Option<usize> {
        Some(self.plaintext_for_findable().len())
    }

    fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch> {
        let haystack = self.plaintext_for_findable();
        // findable-v2: wrap each byte range as an opaque FindMatch anchor at
        // this widget's own boundary.
        find_in(&haystack, query, opts)
            .into_iter()
            .map(FindMatch::bytes)
            .collect()
    }

    fn highlight_match(&self, m: FindMatch) {
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        self.set_find_highlight_for_findable(Some(range));
    }

    fn scroll_to(&self, m: FindMatch) {
        // A4-11: bring the match's line into the `.max_rows`-capped viewport
        // (mirrors TextArea/CodeArea/RichDocArea). The caret is not moved.
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        self.scroll_match_into_view_for_findable(range.start);
    }

    fn replace(&self, m: FindMatch, with: &str) -> bool {
        let range = m.byte_range().expect(EXPECT_BYTE_ANCHOR);
        if !self.editor_gate().permits_edit() {
            return false;
        }
        self.replace_for_findable(range, with).is_ok()
    }

    fn clear_find_highlights(&self) {
        self.set_find_highlight_for_findable(None);
    }

    fn begin_replace_all_transaction(&self) -> ReplaceAllTransaction {
        if !self.editor_gate().permits_edit() {
            return ReplaceAllTransaction::noop();
        }
        // A4-12 — object-safe undo bracket via the `TextModel::try_begin_
        // transaction` funnel (the G16 seam). The framework-default
        // `StyledString` accepts it (begin/commit collapse the N replaces into
        // one undo step); a history-less model returns `false` → `Noop`.
        // Supersedes the concrete `downcast_mut::<StyledString>()` /
        // `<EditHistory<openapp_text::GapBuffer>>()` chain. Mirrors TextField/CodeArea.
        if self.begin_undo_transaction_for_findable() {
            ReplaceAllTransaction::with_edit_history_token(1)
        } else {
            ReplaceAllTransaction::noop()
        }
    }

    fn commit_replace_all_transaction(&self, txn: ReplaceAllTransaction) {
        if txn.edit_history_token().is_some_and(|t| t != 0) {
            self.commit_undo_transaction_for_findable();
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// impl Findable for RichDocArea
//
// The document tier joins the ⌘F pipeline: plaintext find over the
// FLATTENED block snapshot (`RichDocModel::full_text`'s `\n`-join —
// paragraphs contribute their text, atomic blocks only the join), the
// CURRENT match painted as a find band under the glyphs, real vertical
// scroll-to-match through the block layout index, replace through the
// document's own `DocHistory` (one ⌘Z each), and Replace-All as ONE
// undo step via the widget's snapshot bracket (`DocHistory` is
// snapshot-based, so the bracket is the widget's — no model downcast).
// ─────────────────────────────────────────────────────────────────────────

impl Findable for crate::rich_doc_area::RichDocArea {
    fn query_status(&self, query: &str, opts: FindOptions) -> openapp_platform::FindQueryStatus {
        crate::prepared_find_query::query_status(query, opts)
    }
    fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch> {
        self.addressed_matches(query, opts)
    }
    fn highlight_match(&self, m: FindMatch) {
        self.addressed_highlight(m.data_ref::<crate::rich_doc_area::DocFindMatch>().cloned());
    }
    fn scroll_to(&self, m: FindMatch) {
        if let Some(m) = m.data_ref::<crate::rich_doc_area::DocFindMatch>() {
            self.addressed_reveal(m);
        }
    }
    fn replace(&self, m: FindMatch, with: &str) -> bool {
        m.data_ref::<crate::rich_doc_area::DocFindMatch>()
            .is_some_and(|m| self.addressed_replace(m, with))
    }
    fn clear_find_highlights(&self) {
        self.addressed_highlight(None);
    }
    fn begin_replace_all_transaction(&self) -> ReplaceAllTransaction {
        if self.begin_addressed_replace() {
            ReplaceAllTransaction::with_edit_history_token(1)
        } else {
            ReplaceAllTransaction::noop()
        }
    }
    fn commit_replace_all_transaction(&self, txn: ReplaceAllTransaction) {
        if txn.edit_history_token().is_some_and(|t| t != 0) {
            self.finish_addressed_replace();
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────
// impl Findable for Text
// ─────────────────────────────────────────────────────────────────────────

impl Findable for Text {
    fn query_status(&self, query: &str, opts: FindOptions) -> openapp_platform::FindQueryStatus {
        crate::prepared_find_query::query_status(query, opts)
    }
    fn find(&self, query: &str, opts: FindOptions) -> Vec<FindMatch> {
        let haystack = self.content_for_findable();
        find_in(&haystack, query, opts)
            .into_iter()
            .map(FindMatch::bytes)
            .collect()
    }

    fn highlight_match(&self, _m: FindMatch) {
        // Text is read-only and v0.1 has no painted highlight surface.
        // v0.2 may add a `find_highlight_color` paint hook.
    }

    fn scroll_to(&self, _m: FindMatch) {
        // Text widget has no scroll; no-op.
    }

    // Default `replace` returns `false` — Text is read-only per
    // ARCH §9.9 default.

    fn clear_find_highlights(&self) {
        // No-op; Text v0.1 has no highlight surface.
    }

    // Default transaction methods — Text is read-only so the
    // bracket pair is harmless.
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapp_text::EditHistory;

    /// Route through the cross-test singleton worker — every test
    /// here constructs a widget that allocates a `Signal<u64>`
    /// (`version`), which captures the first thread that touches the
    /// `openapp-signals` runtime. Without this routing, parallel
    /// tests race on the `OnceLock<ThreadId>` thread-affinity
    /// invariant. Mirrors the discipline established in
    /// `text_field::tests` + `text_area::tests`.
    fn on_main<R, F>(f: F) -> R
    where
        F: FnOnce() -> R + Send + 'static,
        R: Send + 'static,
    {
        crate::test_worker::on_main(f)
    }

    /// AC #26 binding: TextField<M>'s Findable impl performs
    /// substring search, returning all occurrences.
    #[test]
    fn text_field_findable_substring_search_finds_all_occurrences() {
        on_main(|| {
            let model = EditHistory::new(openapp_text::GapBuffer::from(
                "foo bar foo bar foo".to_string(),
            ));
            let widget: TextField<EditHistory<openapp_text::GapBuffer>> =
                crate::text_field::text_field(model).build();
            let matches = widget.find("foo", FindOptions::default());
            assert_eq!(matches.len(), 3);
            assert_eq!(matches[0], FindMatch::bytes(0..3));
            assert_eq!(matches[1], FindMatch::bytes(8..11));
            assert_eq!(matches[2], FindMatch::bytes(16..19));
            // Empty-needle production path: TextField::find routes
            // through find_in, whose empty-query guard returns an empty Vec.
            // Removing that guard yields N+1 zero-width matches for an
            // N-byte haystack; this assertion fails RED in that case.
            let empty = widget.find("", FindOptions::default());
            assert!(
                empty.is_empty(),
                "empty needle must return empty Vec, not a zero-width \
                 match per byte (production empty-query guard)"
            );
        });
    }

    /// AC #27 binding: TextArea<M>'s Findable impl honors
    /// `whole_word`, excluding partial matches.
    #[test]
    fn text_area_findable_whole_word_excludes_partial_matches() {
        on_main(|| {
            let model = EditHistory::new(openapp_text::GapBuffer::from(
                "foo bar foobar baz foo".to_string(),
            ));
            let widget: TextArea<EditHistory<openapp_text::GapBuffer>> =
                crate::text_area::text_area(model).build();
            let opts = FindOptions::default().with_whole_word(true);
            let matches = widget.find("foo", opts);
            // "foo" at position 0 (whole word)
            // "foobar" rejected (not whole word)
            // "foo" at end (whole word)
            assert_eq!(matches.len(), 2);
            assert_eq!(matches[0], FindMatch::bytes(0..3));
            assert_eq!(matches[1], FindMatch::bytes(19..22));
        });
    }

    /// AC #28 binding: Text widget's Findable impl is read-only;
    /// `replace` returns `false`.
    #[test]
    fn text_findable_replace_returns_false_for_read_only_widget() {
        on_main(|| {
            let widget = crate::text::text("hello world");
            // Replace returns false (default impl).
            assert!(!widget.replace(FindMatch::bytes(0..5), "HELLO"));
            // But find still works.
            let matches = widget.find("world", FindOptions::default());
            assert_eq!(matches.len(), 1);
            assert_eq!(matches[0], FindMatch::bytes(6..11));
        });
    }

    /// AC #38 binding: `replace` propagates `Result<usize, TextError>`
    /// from `TextModel::replace` to `bool` via `is_ok()`. Invalid
    /// byte ranges yield `false`.
    #[test]
    fn text_field_findable_replace_propagates_text_error_as_false() {
        on_main(|| {
            let model = EditHistory::new(openapp_text::GapBuffer::from("hello".to_string()));
            let widget: TextField<EditHistory<openapp_text::GapBuffer>> =
                crate::text_field::text_field(model).build();
            // Range past end of model — TextModel::replace returns
            // Err(InvalidByteRange); Findable::replace flattens to false.
            let invalid = 100..200;
            assert!(!widget.replace(FindMatch::bytes(invalid), "x"));
            // Valid range — replace succeeds.
            let valid = 0..5;
            assert!(widget.replace(FindMatch::bytes(valid), "world"));
        });
    }

    // ─────────────────────────────────────────────────────────────────
    // A4-10 — Unicode case-insensitive find + UAX-29 whole-word bounds.
    //
    // These pin the INVARIANT (a non-ASCII letter case-folds; a word
    // boundary respects non-ASCII letters + combining marks) directly on
    // the pure `find_in` compute — no widget mount needed. Pre-fix (ASCII
    // `to_ascii_lowercase` + `is_ascii_alphanumeric`) every one is RED.
    // ─────────────────────────────────────────────────────────────────

    #[test]
    fn find_options_compose_for_literal_and_regex_at_original_offsets() {
        for regex in [false, true] {
            for case_sensitive in [false, true] {
                for whole_word in [false, true] {
                    let opts = FindOptions::default()
                        .with_regex(regex)
                        .with_case_sensitive(case_sensitive)
                        .with_whole_word(whole_word);
                    for (hay, query) in [
                        ("前 Über über Überschall", "über"),
                        ("前 ABC abc xabcx", "abc"),
                    ] {
                        // Compute offsets from the original UTF-8 text for each case.
                        let words: Vec<_> = if case_sensitive {
                            if whole_word {
                                vec![hay.find(query).unwrap()]
                            } else {
                                hay.match_indices(query).map(|(start, _)| start).collect()
                            }
                        } else {
                            vec![
                                4,
                                4 + hay[4..].find(' ').unwrap() + 1,
                                hay.rfind(' ').unwrap() + 1 + usize::from(query == "abc"),
                            ]
                        };
                        let count = if whole_word {
                            if case_sensitive {
                                1
                            } else {
                                2
                            }
                        } else {
                            words.len()
                        };
                        let expected: Vec<_> = words
                            .into_iter()
                            .take(count)
                            .map(|start| start..start + query.len())
                            .collect();
                        assert_eq!(find_in(hay, query, opts), expected, "{hay:?}, {opts:?}");
                    }
                }
            }
        }
    }

    fn ci() -> FindOptions {
        FindOptions::default().with_case_sensitive(false)
    }

    #[test]
    fn ci_find_matches_uppercase_umlaut_against_lowercase_query() {
        // ⌘F for "über" must find "Über" — the audited regression.
        let hay = "Die Über-App";
        let hits = find_in(hay, "über", ci());
        assert_eq!(hits.len(), 1, "case-insensitive `über` must find `Über`");
        assert_eq!(&hay[hits[0].clone()], "Über");
    }

    #[test]
    fn ci_find_matches_lowercase_umlaut_against_uppercase_query() {
        // Symmetric: query "ÜBER" finds "über".
        let hay = "grüße über alle";
        let hits = find_in(hay, "ÜBER", ci());
        assert_eq!(hits.len(), 1);
        assert_eq!(&hay[hits[0].clone()], "über");
    }

    #[test]
    fn ci_find_matches_capital_sharp_s_against_lowercase_sharp_s() {
        // ẞ (U+1E9E, 3 bytes) folds to ß (U+00DF, 2 bytes) — a
        // length-CHANGING fold the ASCII path could never handle, and
        // which a naive byte-offset reuse would mis-map.
        let hay = "STRAẞE frei";
        let hits = find_in(hay, "straße", ci());
        assert_eq!(hits.len(), 1, "`straße` must match `STRAẞE`");
        assert_eq!(&hay[hits[0].clone()], "STRAẞE");
    }

    #[test]
    fn ci_find_matches_cyrillic_case() {
        // Cyrillic П (U+041F) ↔ п (U+043F).
        let hay = "Привет мир";
        let hits = find_in(hay, "привет", ci());
        assert_eq!(hits.len(), 1);
        assert_eq!(&hay[hits[0].clone()], "Привет");
    }

    #[test]
    fn ci_find_matches_cjk_verbatim() {
        // CJK is caseless — folding must leave it matchable and the
        // multi-byte offsets intact.
        let hay = "日本語のテスト日本語";
        let hits = find_in(hay, "日本語", ci());
        assert_eq!(hits.len(), 2);
        assert_eq!(&hay[hits[0].clone()], "日本語");
        assert_eq!(&hay[hits[1].clone()], "日本語");
    }

    #[test]
    fn whole_word_excludes_non_ascii_letter_continuation() {
        // `caf` inside `café` is NOT a whole word: `é` continues the
        // UAX-29 word segment. The ASCII heuristic wrongly ACCEPTED it
        // (é's lead byte 0xC3 is not ASCII-alphanumeric).
        let hay = "un café serré";
        let hits = find_in(hay, "caf", FindOptions::default().with_whole_word(true));
        assert_eq!(hits.len(), 0, "`caf` must not match inside `café`");
    }

    #[test]
    fn whole_word_matches_full_non_ascii_word() {
        // The full word `café` IS a whole-word match (both ends on
        // UAX-29 boundaries).
        let hay = "un café serré";
        let hits = find_in(hay, "café", FindOptions::default().with_whole_word(true));
        assert_eq!(hits.len(), 1);
        assert_eq!(&hay[hits[0].clone()], "café");
    }

    #[test]
    fn whole_word_keeps_combining_mark_attached_to_base_letter() {
        // "cafe\u{0301}" — a base `e` + combining acute. A whole-word
        // query for "cafe" must NOT match the `cafe` prefix, because the
        // combining mark keeps `cafe´` one UAX-29 word (the ASCII byte
        // heuristic saw the combining mark's 0xCC lead byte as a
        // non-word byte and wrongly accepted the split).
        let hay = "cafe\u{0301} noir";
        let hits = find_in(hay, "cafe", FindOptions::default().with_whole_word(true));
        assert_eq!(
            hits.len(),
            0,
            "a combining mark must keep `cafe´` one word — `cafe` is not whole"
        );
    }

    #[test]
    fn whole_word_composes_with_unicode_case_fold() {
        // Whole-word + case-insensitive together: `über` matches the
        // standalone `Über` word but not `Überschall`.
        let hay = "Über und Überschall";
        let opts = ci().with_whole_word(true);
        let hits = find_in(hay, "über", opts);
        assert_eq!(hits.len(), 1, "only the standalone `Über` word matches");
        assert_eq!(&hay[hits[0].clone()], "Über");
    }
}
