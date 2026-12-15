//! Proofing projects existing original sources; it owns no text or selection.
use super::*;
use crate::{SpellingLanguageSpan, SpellingText};
/// A document's proofing text as last built, with the version it was built
/// for.
///
/// A copy of the document starts without one: an undo history holds a copy
/// per step, and each would otherwise keep a whole document's text alive.
#[derive(Debug, Default)]
pub(super) struct KeptProofingText(
    core::cell::RefCell<Option<(u64, std::sync::Arc<SpellingText>)>>,
);
impl Clone for KeptProofingText {
    fn clone(&self) -> Self {
        Self::default()
    }
}
fn languages(
    text: &StyledString,
    props: ParagraphProps,
    format: &ParagraphFormatting,
    offset: usize,
    out: &mut Vec<SpellingLanguageSpan>,
) {
    for (range, raw) in text.source_runs_in(BytePos(0)..text.len()) {
        let effective = format.effective_run(props, raw);
        for (local, locale) in effective
            .languages
            .spans_with_fields(&text.as_str()[range.start.0..range.end.0], effective.direct)
        {
            if let Some(locale) = locale {
                out.push(SpellingLanguageSpan {
                    range: offset + range.start.0 + local.start..offset + range.start.0 + local.end,
                    locale: locale.clone(),
                });
            }
        }
    }
}
impl RichDocModel {
    /// [`Self::proofing_text`], kept until the document's version moves.
    ///
    /// Building it reads every paragraph and cell, and a spell-check pass
    /// asks for it several times an edit; on a long document that was a
    /// third of a keystroke. The answer is shared, not copied.
    ///
    /// # Panics
    ///
    /// As [`Self::proofing_text`].
    pub fn kept_proofing_text(&self) -> std::sync::Arc<SpellingText> {
        if let Some((version, kept)) = self.proofing.0.borrow().as_ref() {
            if *version == self.version {
                // Every unit test checks the kept answer against a fresh
                // one, so an edit that left the version alone cannot hide.
                #[cfg(test)]
                assert_eq!(
                    **kept,
                    self.proofing_text(),
                    "proofing text kept past an edit"
                );
                return std::sync::Arc::clone(kept);
            }
        }
        let fresh = std::sync::Arc::new(self.proofing_text());
        *self.proofing.0.borrow_mut() = Some((self.version, std::sync::Arc::clone(&fresh)));
        fresh
    }

    /// Immutable authored proofing input over original body/cell sources, then
    /// each original region once in native order. Body offsets retain the
    /// existing full_text convention; repeated headers are not duplicated.
    ///
    /// # Panics
    ///
    /// Only on a broken internal invariant: native runs that produce unordered locale spans or spans off UTF-8 boundaries.
    pub fn proofing_text(&self) -> SpellingText {
        let mut text = self.full_text();
        let mut spans = Vec::new();
        let mut offset = 0;
        for (index, block) in self.blocks.iter().enumerate() {
            if index > 0 {
                offset += 1;
            }
            match block {
                DocBlock::Paragraph(p) => {
                    languages(p.text(), p.props(), p.formatting(), offset, &mut spans)
                }
                DocBlock::Table(table) => {
                    let mut first = true;
                    let mut at = offset;
                    for row in 0..table.rows {
                        for col in 0..table.cols {
                            if !first {
                                at += 1;
                            }
                            first = false;
                            let cell = table.cell_or_default(row, col);
                            for (i, p) in cell.paras.iter().enumerate() {
                                if i > 0 {
                                    at += 1;
                                }
                                languages(&p.text, p.props, &p.formatting, at, &mut spans);
                                at += p.text.len().0;
                            }
                        }
                    }
                }
                _ => {}
            }
            offset += self.block_flat_text_len(index);
        }
        for region in self.all_region_sources() {
            let Some(source) = self.region(region) else {
                continue;
            };
            text.push('\n');
            for (i, p) in source.paragraphs().iter().enumerate() {
                if i > 0 {
                    text.push('\n');
                }
                let offset = text.len();
                text.push_str(p.text().as_str());
                languages(p.text(), p.props(), p.formatting(), offset, &mut spans);
            }
        }
        SpellingText::new(text, spans).expect("native runs produce ordered UTF-8 locale spans")
    }
    /// Map one original body/cell/region address to proofing bytes. Native
    /// geometry can feed this projection without another editor text buffer.
    pub fn proofing_offset(&self, address: DocAddress) -> Option<usize> {
        let resolved = self.resolve_address(address)?;
        if self.address_of(resolved)? != address {
            return None;
        }
        match resolved {
            ResolvedDocAddress::Document { caret, .. } => Some(
                (0..caret.block)
                    .map(|i| self.block_flat_text_len(i) + 1)
                    .sum::<usize>()
                    + caret.pos.0,
            ),
            ResolvedDocAddress::Cell { caret, .. } => {
                let table = self.block(caret.block).as_table()?;
                let mut offset = (0..caret.block)
                    .map(|i| self.block_flat_text_len(i) + 1)
                    .sum::<usize>();
                for row in 0..table.rows {
                    for col in 0..table.cols {
                        if row == caret.row && col == caret.col {
                            return Some(offset + caret.pos.0);
                        }
                        offset += table.cell_or_default(row, col).flat_len() + 1;
                    }
                }
                None
            }
            ResolvedDocAddress::Region {
                region,
                paragraph,
                pos,
                ..
            } => {
                let mut offset = self.full_text().len();
                for id in self.all_region_sources() {
                    offset += 1;
                    let source = self.region(id)?;
                    if id == region {
                        return Some(
                            offset
                                + source
                                    .paragraphs()
                                    .iter()
                                    .take(paragraph)
                                    .map(|p| p.text().len().0 + 1)
                                    .sum::<usize>()
                                + pos.0,
                        );
                    }
                    offset += source
                        .paragraphs()
                        .iter()
                        .map(|p| p.text().len().0)
                        .sum::<usize>()
                        + source.paragraphs().len().saturating_sub(1);
                }
                None
            }
            ResolvedDocAddress::Atomic { .. } => None,
        }
    }
    fn proofing_address(&self, offset: usize) -> Option<DocAddress> {
        let body_len = self.full_text().len();
        let affinity = Affinity::Downstream;
        if offset <= body_len {
            if let Some(caret) = self.cell_caret_at_flat(offset) {
                return self.address_of(ResolvedDocAddress::Cell { caret, affinity });
            }
            let (block, local) = self.flat_block_at(offset);
            let paragraph = self.blocks.get(block)?.as_paragraph()?;
            if !paragraph.text().as_str().is_char_boundary(local) {
                return None;
            }
            return self.address_of(ResolvedDocAddress::Document {
                caret: DocCaret {
                    block,
                    pos: BytePos(local),
                },
                affinity,
            });
        }
        let mut at = body_len;
        for region in self.all_region_sources() {
            at += 1;
            let source = self.region(region)?;
            for (index, p) in source.paragraphs().iter().enumerate() {
                if index > 0 {
                    at += 1;
                }
                if offset >= at && offset <= at + p.text().len().0 {
                    let pos = offset - at;
                    if !p.text().as_str().is_char_boundary(pos) {
                        return None;
                    }
                    return self.address_of(ResolvedDocAddress::Region {
                        region,
                        paragraph: index,
                        pos: BytePos(pos),
                        affinity,
                    });
                }
                at += p.text().len().0;
            }
        }
        None
    }
    /// Exact source selection for a proofing range; cross-story or invalid
    /// UTF-8 ranges refuse before native correction/history can change anything.
    pub fn proofing_selection(&self, range: std::ops::Range<usize>) -> Option<DocSelection> {
        if range.start >= range.end {
            return None;
        }
        let selection = DocSelection {
            anchor: Some(self.proofing_address(range.start)?),
            caret: self.proofing_address(range.end)?,
        };
        story_edit::formatting::endpoints(self, selection)?;
        Some(selection)
    }
}

/// An immutable ordinary-text segment in one original native paragraph/story.
/// Semantic inline objects are explicit barriers; generated labels have their
/// own accepted-preparation projection. This is a query, never a source mirror.
#[derive(Clone, Debug)]
pub struct DocSearchSegment {
    text: String,
    start: DocAddress,
}
impl DocSearchSegment {
    /// Original text, without an object's alternative/generated description.
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Map a matcher range to original native addresses. Invalid UTF-8/empty
    /// ranges refuse, retaining the standard Find zero-width policy.
    pub fn selection(&self, range: Range<usize>) -> Option<DocSelection> {
        if range.start >= range.end || self.text.get(range.clone()).is_none() {
            return None;
        }
        fn at(mut address: DocAddress, n: usize) -> DocAddress {
            match &mut address {
                DocAddress::Document { pos, .. }
                | DocAddress::Cell { pos, .. }
                | DocAddress::Region { pos, .. } => pos.0 += n,
            }
            address
        }
        Some(
            DocSelection::new(at(self.start, range.end))
                .with_anchor(Some(at(self.start, range.start))),
        )
    }
}
impl RichDocModel {
    /// Enumerate original body/cell text in document order, followed by each
    /// original region once. Repeated printed occurrences stay layout values.
    /// The common Find matcher searches each segment; no joined app byte model.
    ///
    /// # Panics
    /// Only if an internal table axis lacks its original native ID. Public
    /// table factories and validated structural edits preserve that invariant.
    pub fn search_segments(&self) -> Vec<DocSearchSegment> {
        let mut out = Vec::new();
        let mut add = |text: &StyledString, mut address: DocAddress| {
            let mut start = 0;
            for barrier in text
                .objects()
                .map(|(_, pos, _)| pos.0)
                .chain(std::iter::once(text.len().0))
            {
                if start < barrier {
                    let mut base = address;
                    match &mut base {
                        DocAddress::Document { pos, .. }
                        | DocAddress::Cell { pos, .. }
                        | DocAddress::Region { pos, .. } => pos.0 += start,
                    }
                    out.push(DocSearchSegment {
                        text: text.as_str()[start..barrier].to_owned(),
                        start: base,
                    });
                }
                start = barrier.saturating_add(3);
            }
            let _ = &mut address;
        };
        for block in &self.blocks {
            match block {
                DocBlock::Paragraph(p) => add(
                    &p.text,
                    DocAddress::Document {
                        block: p.id(),
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                    },
                ),
                DocBlock::Table(t) => {
                    for row in 0..t.rows {
                        for col in 0..t.cols {
                            let cell = t.cell_or_default(row, col);
                            let mut offset = 0;
                            for p in &cell.paras {
                                add(
                                    &p.text,
                                    DocAddress::Cell {
                                        table: t.id(),
                                        row: t.row_id(row).unwrap(),
                                        col: t.col_id(col).unwrap(),
                                        pos: BytePos(offset),
                                        affinity: Affinity::Downstream,
                                    },
                                );
                                offset += p.text.len().0 + 1;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        for region in self.all_region_sources() {
            if let Some(source) = self.region(region) {
                for p in source.paragraphs() {
                    add(
                        p.text(),
                        DocAddress::Region {
                            region,
                            block: p.id(),
                            pos: BytePos(0),
                            affinity: Affinity::Downstream,
                        },
                    );
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod kept_proofing_text_checks {
    use super::*;

    /// The proofing text is built once a version and shared; an edit, a
    /// restore and a copy each answer for their own content, and a copy does
    /// not hold on to the text it was copied with.
    #[test]
    fn proofing_text_is_built_once_a_version() {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "first");
        let kept = model.kept_proofing_text();
        assert_eq!(kept.text(), "first");
        assert!(
            std::sync::Arc::ptr_eq(&kept, &model.kept_proofing_text()),
            "asking again shares the text already built"
        );

        let snapshot = model.clone();
        assert!(
            snapshot.proofing.0.borrow().is_none(),
            "a copy starts without the text its original kept"
        );
        assert_eq!(std::sync::Arc::strong_count(&kept), 2);

        model.insert_text(DocCaret::start(), "then ");
        let edited = model.kept_proofing_text();
        assert_eq!(edited.text(), "then first", "the edit is seen");
        assert_eq!(snapshot.kept_proofing_text().text(), "first");

        model.restore(&snapshot);
        assert_eq!(
            model.kept_proofing_text().text(),
            "first",
            "the restore is seen"
        );
    }
}
