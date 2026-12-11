//! Native regional carrier for the one shared paragraph-story algorithm.
use super::{DocRegion, RegionId};
use crate::rich_doc::anchors::{AnchorChange, AnchorTextOwner, ParagraphAnchorStory};
use crate::rich_doc::story_edit::Storage;
use crate::{
    BlockId, BytePos, DocCaret, ParagraphFormatting, ParagraphProps, RichDocModel, StyledString,
};
use std::ops::Range;

pub(in crate::rich_doc) struct RegionStory<'a> {
    model: &'a mut RichDocModel,
    region: RegionId,
}
impl<'a> RegionStory<'a> {
    pub(in crate::rich_doc) fn new(model: &'a mut RichDocModel, region: RegionId) -> Option<Self> {
        model.region(region)?;
        Some(Self { model, region })
    }
    fn source(&self) -> &DocRegion {
        self.model
            .regions
            .entries
            .get(&self.region)
            .expect("validated native source")
    }
    fn source_mut(&mut self) -> &mut DocRegion {
        self.model
            .regions
            .entries
            .get_mut(&self.region)
            .expect("validated native source")
    }
}
impl Storage for RegionStory<'_> {
    fn len(&self) -> usize {
        self.source().paragraphs.len()
    }
    fn clamp(&self, caret: DocCaret) -> DocCaret {
        let block = caret.block.min(self.len().saturating_sub(1));
        let text = self.source().paragraphs[block].text.as_str();
        let mut byte = caret.pos.0.min(text.len());
        byte = crate::grapheme::floor_char_boundary(text, byte);
        DocCaret {
            block,
            pos: BytePos(byte),
        }
    }
    fn text(&self, index: usize) -> Option<&StyledString> {
        self.source()
            .paragraphs
            .get(index)
            .map(|paragraph| &*paragraph.text)
    }
    fn insertion_mode(&self, at: DocCaret) -> crate::BoundaryInsertionStyle {
        super::super::story_edit::region_insertion_mode(
            self.text(at.block),
            at.pos,
            crate::BoundaryInsertionStyle::Active,
        )
    }
    fn text_mut(&mut self, index: usize) -> &mut StyledString {
        self.source_mut().paragraphs[index].text.edit()
    }
    fn props(&self, index: usize) -> ParagraphProps {
        self.source().paragraphs[index].props
    }
    fn set_props(&mut self, index: usize, props: ParagraphProps) {
        self.source_mut().paragraphs[index].props = props;
    }
    fn formatting(&self, index: usize) -> &ParagraphFormatting {
        &self.source().paragraphs[index].formatting
    }
    fn set_formatting(&mut self, index: usize, formatting: ParagraphFormatting) {
        self.source_mut().paragraphs[index].formatting = formatting;
    }
    fn insert(&mut self, index: usize, text: StyledString, props: ParagraphProps) {
        let paragraph = self.model.mint_paragraph_with(text, props);
        self.source_mut().paragraphs.insert(index, paragraph);
    }
    fn drain(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.source_mut().paragraphs.drain(range);
        }
    }
    fn touch(&mut self, index: usize) {
        self.model.touch_region_paragraph(self.region, index);
    }
    fn ensure_paragraph(&mut self, _: usize) {
        if self.source().paragraphs.is_empty() {
            self.insert(0, StyledString::new(), ParagraphProps::default());
        }
    }
    type DeleteAnchors = Vec<BlockId>;
    fn anchor_splice(&mut self, index: usize, removed: Range<BytePos>, inserted_bytes: usize) {
        let block = self.source().paragraphs[index].id();
        self.model.transform_anchors(AnchorChange::Splice {
            owner: AnchorTextOwner::Region {
                region: self.region,
                block,
            },
            removed,
            inserted_bytes,
        });
    }
    fn anchor_split(&mut self, left: usize, right: usize, at: BytePos) {
        let (left, right) = (
            self.source().paragraphs[left].id(),
            self.source().paragraphs[right].id(),
        );
        self.model
            .transform_anchors(AnchorChange::SplitParagraph { left, right, at });
    }
    fn anchor_merge(&mut self, left: usize, right: usize, old_left_len: BytePos) {
        let (left, right) = (
            self.source().paragraphs[left].id(),
            self.source().paragraphs[right].id(),
        );
        self.model.transform_anchors(AnchorChange::MergeParagraph {
            left,
            right,
            old_left_len,
        });
    }
    fn anchor_prepare_delete(&mut self, start: DocCaret, end: DocCaret) -> Vec<BlockId> {
        self.model.prepare_paragraph_anchor_delete(
            ParagraphAnchorStory::Region(self.region),
            start,
            end,
        )
    }
    fn anchor_finish_delete(&mut self, removed: Vec<BlockId>, at: DocCaret) {
        self.model.finish_paragraph_anchor_delete(
            ParagraphAnchorStory::Region(self.region),
            removed,
            at,
        );
    }
}
