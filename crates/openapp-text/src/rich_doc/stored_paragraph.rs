//! Complete body-paragraph imports preserve stored values and insertion defaults.
use super::*;
/// Explicit treatment of saved newline scalars inside one original paragraph.
/// Preserving them retains source bytes and native paragraph identity; it does
/// not turn saved line breaks into new source paragraphs or interactive edits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocStoredParagraphBreaks {
    /// Refuse the engine hard separators (LF, CR, U+2028 and U+2029).
    #[default]
    Reject,
    /// Retain CR, LF and CRLF verbatim in this one original paragraph. Native
    /// shaping consumes their line breaks; CRLF remains two saved bytes.
    Preserve,
}
openapp_geo::reflexive_eq!(DocStoredParagraphBreaks);
impl RichDocModel {
    /// Append one complete stored paragraph, replacing only the untouched seed.
    /// Raw inheritance/direct intent and the StyledString insertion default are
    /// retained. Reached foreign bindings are adopted through the native bank.
    /// Invalid numeric values or paragraph separators refuse before allocation.
    pub fn push_stored_paragraph(
        &mut self,
        text: StyledString,
        props: ParagraphProps,
        formatting: ParagraphFormatting,
    ) -> Result<BlockId, DocStyleError> {
        self.push_stored_paragraph_with_breaks(
            text,
            props,
            formatting,
            DocStoredParagraphBreaks::Reject,
        )
    }
    /// Restore complete original paragraph source with explicit separator intent.
    /// The same style-bank adoption and validation as push_stored_paragraph retain
    /// scalar attributes, typed payloads, raw paragraph overrides and defaults.
    /// No source splitting, normalization or construction Undo is performed.
    pub fn push_stored_paragraph_with_breaks(
        &mut self,
        mut text: StyledString,
        props: ParagraphProps,
        formatting: ParagraphFormatting,
        breaks: DocStoredParagraphBreaks,
    ) -> Result<BlockId, DocStyleError> {
        if !valid_paragraph_text(text.as_str(), breaks)
            || text.current_styles().any(|style| {
                style
                    .font_size
                    .is_some_and(|size| !size.is_finite() || size <= 0.0)
            })
        {
            return Err(DocStyleError::InvalidDefinition);
        }
        let props = props.admitted(super::ParagraphAdmission::OriginalSource)?;
        let mut adoption = named_styles::StyleAdoption::new(&self.styles, &self.lists);
        adoption.text(&mut text);
        let formatting = adoption.formatting(&formatting);
        let mut props = props;
        adoption.props(&mut props);
        let mut paragraph = self.mint_paragraph_with(text, props);
        paragraph.formatting = formatting;
        let id = paragraph.id;
        if self.last_is_pristine_original_seed() {
            let last = self.blocks.len() - 1;
            self.transform_anchors(AnchorChange::RemoveBlock(self.blocks[last].id()));
            self.blocks[last] = DocBlock::Paragraph(paragraph);
        } else {
            self.blocks.push(DocBlock::Paragraph(paragraph));
        }
        self.version += 1;
        adoption.commit(self);
        Ok(id)
    }
}
