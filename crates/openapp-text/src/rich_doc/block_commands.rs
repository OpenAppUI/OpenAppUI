//! Closed block splices over the existing native block and anchor owners.
use super::*;
/// Block content inserted by one admitted native editing command. The native
/// splice and history owners publish the selected kind atomically; callers keep
/// table presets and opaque embed payload interpretation in their own policy.
#[derive(Clone)]
pub enum DocBlockInsert {
    /// A horizontal rule.
    Rule,
    /// A forced physical page break.
    PageBreak,
    /// A forced column break.
    ColumnBreak,
    /// A nonempty native table. Content/presets remain caller policy.
    Table {
        /// Number of original rows.
        rows: u32,
        /// Number of original columns.
        columns: u32,
    },
    /// An immutable app payload interpreted by the registered native renderer.
    Embed(Rc<dyn Any>),
}
/// Explicit placement intent for a native body block command. AtSelection
/// replaces the admitted text range and splits at that cut; After retains the
/// complete target block. Legacy after-block insertion never becomes a caret split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocBlockPlacement {
    /// Replace a body text selection, split its paragraph and insert at the cut.
    AtSelection,
    /// Insert after this original block, keeping its complete source unchanged.
    After(BlockId),
    /// Insert before this complete original block, outside a section starting
    /// there. Source and ordinary anchors stay on the surviving original block.
    Before(BlockId),
    /// Insert before the block but inside its starting section. Only that
    /// section's native boundary moves to the inserted block; other targets stay.
    /// A section anchor also used by a named/reference target refuses unchanged.
    BeforeInSection(BlockId),
    /// Replace a body range and preserve a complete paragraph at a start cut.
    /// Interior cuts retain the legacy split. A section beginning at the cut
    /// remains on the surviving original paragraph (the new block is outside).
    AtSelectionPreserveBoundary,
    /// Replace an admitted original body range and keep an insertion at its
    /// start cut inside that starting section. Independent original targets
    /// remain on surviving source; shared section targets refuse atomically.
    AtSelectionInsideSection,
}
/// Typed refusal of a closed block command before source publication. Invalid
/// original addresses, unsupported stories and busy native input leave source
/// unchanged; mounted callers also check revision, disabled and read-only state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocBlockInsertError {
    /// Selection is invalid, retired or not a supported body text range.
    InvalidSelection,
    /// Requested original block no longer exists.
    InvalidBlock,
    /// Table dimensions are zero.
    InvalidSize,
    /// Visible composition or a gesture owns native input.
    InputBusy,
    /// Original cells, running stories and notes do not accept block insertion.
    UnsupportedStory,
}
impl std::fmt::Display for DocBlockInsertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidSelection => "block insertion selection is invalid or retired",
            Self::InvalidBlock => "block insertion target no longer exists",
            Self::InvalidSize => "table dimensions must be nonzero",
            Self::InputBusy => "native composition or gesture owns input",
            Self::UnsupportedStory => "this story does not support block insertion",
        })
    }
}
impl std::error::Error for DocBlockInsertError {}

impl RichDocModel {
    /// Apply a validated native body splice using the same split/atomic owner.
    /// Mounted callers additionally enforce revision and input admission.
    ///
    /// # Panics
    ///
    /// Only if internal block dispatch routes an already handled table kind
    /// into the non-table constructor. Invalid size, story and address inputs
    /// return the typed insertion error before source publication.
    pub fn insert_block_selection(
        &mut self,
        selection: DocSelection,
        placement: DocBlockPlacement,
        kind: DocBlockInsert,
    ) -> Result<(BlockId, DocSelection), DocBlockInsertError> {
        use DocBlockInsertError as Error;
        if matches!(
            kind,
            DocBlockInsert::Table { rows: 0, .. } | DocBlockInsert::Table { columns: 0, .. }
        ) {
            return Err(Error::InvalidSize);
        }
        let focus = self
            .resolve_address(selection.caret)
            .ok_or(Error::InvalidSelection)?;
        if !matches!(focus, ResolvedDocAddress::Document { .. }) {
            return Err(Error::UnsupportedStory);
        }
        let anchor = selection
            .anchor
            .map(|at| self.resolve_address(at).ok_or(Error::InvalidSelection))
            .transpose()?;
        if self.address_of(focus) != Some(selection.caret)
            || anchor
                .zip(selection.anchor)
                .is_some_and(|(resolved, original)| self.address_of(resolved) != Some(original))
        {
            return Err(Error::InvalidSelection);
        }
        if anchor.is_some_and(|a| !matches!(a, ResolvedDocAddress::Document { .. })) {
            return Err(Error::UnsupportedStory);
        }
        let mut range_section = None;
        if matches!(placement, DocBlockPlacement::AtSelectionInsideSection) {
            let focus = focus.body_boundary().ok_or(Error::InvalidSelection)?;
            let anchor = anchor
                .map(|a| a.body_boundary().ok_or(Error::InvalidSelection))
                .transpose()?
                .unwrap_or(focus);
            let (start, end) = if focus <= anchor {
                (focus, anchor)
            } else {
                (anchor, focus)
            };
            // Existing boundary ownership is checked before deleting any byte.
            if start.pos == BytePos(0) {
                let original = self.blocks[start.block].id();
                if !self.starting_section_can_move(original) {
                    return Err(Error::InvalidSelection);
                }
                range_section = Some(original);
            }
            if self.sections().iter().any(|section| {
                self.resolve_address(section.start)
                    .and_then(|a| a.body_boundary())
                    .is_some_and(|at| at > start && at <= end)
            }) {
                return Err(Error::InvalidSelection);
            }
        }
        let mut before = false;
        let mut section_boundary = range_section;
        let index = match placement {
            DocBlockPlacement::After(id) => self
                .blocks
                .iter()
                .position(|b| b.id() == id)
                .ok_or(Error::InvalidBlock)?,
            DocBlockPlacement::Before(id) | DocBlockPlacement::BeforeInSection(id) => {
                let index = self
                    .blocks
                    .iter()
                    .position(|block| block.id() == id)
                    .ok_or(Error::InvalidBlock)?;
                before = true;
                if matches!(placement, DocBlockPlacement::BeforeInSection(_)) {
                    if !self.starting_section_can_move(id) {
                        return Err(Error::InvalidSelection);
                    }
                    section_boundary = Some(id);
                }
                index
            }
            DocBlockPlacement::AtSelection
            | DocBlockPlacement::AtSelectionPreserveBoundary
            | DocBlockPlacement::AtSelectionInsideSection => {
                let at = focus.body_boundary().ok_or(Error::InvalidSelection)?;
                let at = if let Some(a) = anchor {
                    self.delete_range(a.body_boundary().ok_or(Error::InvalidSelection)?, at)
                } else {
                    at
                };
                // split_paragraph owns all raw source and exact anchor transforms.
                if matches!(
                    placement,
                    DocBlockPlacement::AtSelectionPreserveBoundary
                        | DocBlockPlacement::AtSelectionInsideSection
                ) && at.pos == BytePos(0)
                {
                    before = true;
                } else {
                    self.split_paragraph(at);
                }
                at.block
            }
        };
        let at = if before { index } else { index + 1 };
        let block = match kind {
            DocBlockInsert::Table { rows, columns } => {
                DocBlock::Table(self.mint_table(rows, columns))
            }
            kind => {
                let id = self.mint_id();
                match kind {
                    DocBlockInsert::Rule => DocBlock::Rule(DocRule { id, version: 0 }),
                    DocBlockInsert::PageBreak => DocBlock::PageBreak(DocBreak { id, version: 0 }),
                    DocBlockInsert::ColumnBreak => {
                        DocBlock::ColumnBreak(DocBreak { id, version: 0 })
                    }
                    DocBlockInsert::Embed(payload) => DocBlock::Embed(DocEmbed {
                        id,
                        version: 0,
                        payload,
                        sizing: DocEmbedSizing::Measured,
                        placement: DocEmbedPlacement::Offset(0.0),
                    }),
                    DocBlockInsert::Table { .. } => {
                        unreachable!("table already constructed by its native owner")
                    }
                }
            }
        };
        let id = block.id();
        let after = self.insert_atomic_at_index(at, block);
        if let Some(original) = section_boundary {
            self.move_starting_section(original, id);
        }
        let address = self
            .address_of(ResolvedDocAddress::Document {
                caret: after,
                affinity: crate::Affinity::Downstream,
            })
            .ok_or(Error::InvalidSelection)?;
        Ok((id, DocSelection::new(address)))
    }
}
