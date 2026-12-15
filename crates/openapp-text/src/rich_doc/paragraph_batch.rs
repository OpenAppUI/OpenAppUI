//! Closed paragraph plans share the existing story formatter and property gate.
use super::*;

/// Tab-source intent in one atomic paragraph-property Apply. Keep preserves
/// raw source, Set owns a complete or additive ruler, and Restore resumes
/// inheritance; the containing batch validates before any property is written.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub enum DocParagraphTabChange {
    /// Leave the existing raw source and inheritance untouched.
    #[default]
    Keep,
    /// Own this complete or additive tagged native ruler.
    Set(crate::ParagraphTabs),
    /// Remove the direct ruler and resume inherited tabs.
    Restore,
}
/// One validated paragraph-property publication over existing native stories.
/// Each field may occur once; whole groups conflict with their components.
/// Empty and same-source plans are quiet. Existing scalar normalization is
/// shared, while nonfinite/out-of-domain batch inputs refuse before any write.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct DocParagraphBatch {
    /// Changed fields only; unchanged UI values must not acquire ownership.
    pub edits: Vec<DocParagraphEdit>,
    /// Independent tab-source intent, including explicit inheritance restoration.
    pub tabs: DocParagraphTabChange,
}

impl DocParagraphBatch {
    /// This value with [`Self::edits`] set to `edits`.
    #[must_use]
    pub fn with_edits(mut self, edits: Vec<DocParagraphEdit>) -> Self {
        self.edits = edits;
        self
    }

    /// This value with [`Self::tabs`] set to `tabs`.
    #[must_use]
    pub fn with_tabs(mut self, tabs: DocParagraphTabChange) -> Self {
        self.tabs = tabs;
        self
    }
}
impl DocParagraphEdit {
    fn batch_fields(self) -> Option<u32> {
        use DocParagraphEdit::*;
        let finite = |value: f32| value.is_finite();
        Some(match self {
            OverflowWrap(_) => 1 << 16,
            ListMarkerGeometry(value) if value.is_none_or(|value| finite(value.offset)) => 1 << 17,
            Alignment(_) => 1 << 0,
            Heading(_) => 1 << 1,
            Indents(v) if finite(v.left) && finite(v.right) && finite(v.first_line) => {
                (1 << 2) | (1 << 3) | (1 << 4)
            }
            IndentLeft(v) if finite(v) => 1 << 2,
            IndentRight(v) if finite(v) => 1 << 3,
            IndentFirstLine(v) if finite(v) => 1 << 4,
            Spacing(v)
                if finite(v.before) && v.before >= 0.0 && finite(v.after) && v.after >= 0.0 =>
            {
                (1 << 5) | (1 << 6)
            }
            SpaceBefore(v) if finite(v) && v >= 0.0 => 1 << 5,
            SpaceAfter(v) if finite(v) && v >= 0.0 => 1 << 6,
            Pagination(v) if v.orphan_lines > 0 && v.widow_lines > 0 => {
                (1 << 7) | (1 << 8) | (1 << 9) | (1 << 10) | (1 << 11)
            }
            KeepWithNext(_) => 1 << 7,
            KeepTogether(_) => 1 << 8,
            OrphanLines(v) if v > 0 => 1 << 9,
            WidowLines(v) if v > 0 => 1 << 10,
            PageBreakBefore(_) => 1 << 11,
            LineSpacing(v) if finite(v) && v > 0.0 => 1 << 12,
            FontSize(v) if v.is_none_or(|v| finite(v) && v > 0.0) => 1 << 13,
            StepFontSize { delta, inherited }
                if finite(delta) && finite(inherited) && inherited > 0.0 =>
            {
                1 << 13
            }
            NumberStyle(_) => 1 << 14,
            ToggleList(_) | ClearList | IndentList | OutdentList => 1 << 15,
            _ => return None,
        })
    }
}
impl RichDocModel {
    /// Apply all paragraph properties and tabs to exact endpoints in one story.
    /// Invalid numeric values, overlapping fields and invalid/cross-story
    /// addresses return InvalidSelection before writing any property. The
    /// existing formatter owns normalization, components and original carriers.
    pub fn edit_paragraph_batch(
        &mut self,
        selection: DocSelection,
        plan: &DocParagraphBatch,
    ) -> Result<bool, DocFormatError> {
        story_edit::formatting::endpoints(self, selection)
            .ok_or(DocFormatError::InvalidSelection)?;
        let mut fields = 0;
        for edit in &plan.edits {
            let next = edit
                .batch_fields()
                .ok_or(DocFormatError::InvalidSelection)?;
            if fields & next != 0 {
                return Err(DocFormatError::InvalidSelection);
            }
            fields |= next;
        }
        let mut changed = false;
        for edit in &plan.edits {
            changed |= self.edit_paragraphs(selection, *edit);
        }
        match &plan.tabs {
            DocParagraphTabChange::Keep => {}
            DocParagraphTabChange::Set(tabs) => {
                changed |= self.set_paragraph_tabs(selection, Some(tabs.clone()))?
            }
            DocParagraphTabChange::Restore => {
                changed |= self.set_paragraph_tabs(selection, None)?
            }
        }
        Ok(changed)
    }
}
