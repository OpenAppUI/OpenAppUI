//! Source order changes move original carriers; no paste, allocator or index.
use super::*;
/// Which side of the pre-edit destination receives the complete source range.
/// Both endpoints refer to original source carriers before any movement;
/// [`RichDocModel::reorder_blocks`] adjusts the destination after removal
/// while preserving the moved blocks and their source identities intact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocBoundarySide {
    /// Place immediately before the destination's complete original source.
    Before,
    /// Place immediately after the destination's complete original source.
    After,
}
openapp_geo::reflexive_eq!(DocBoundarySide);
// One kernel also owns legacy index-addressed single-block movement.
pub(super) fn reorder<T>(
    items: &mut Vec<T>,
    source: std::ops::Range<usize>,
    boundary: usize,
) -> Option<std::ops::Range<usize>> {
    if source.is_empty()
        || source.end > items.len()
        || boundary > items.len()
        || (source.start..=source.end).contains(&boundary)
    {
        return None;
    }
    let count = source.len();
    let at = if boundary > source.end {
        boundary - count
    } else {
        boundary
    };
    let moved = items.drain(source).collect::<Vec<_>>();
    items.splice(at..at, moved);
    Some(at..at + count)
}
impl RichDocModel {
    fn block_move_plan(
        &self,
        first: DocAddress,
        last: DocAddress,
        target: DocAddress,
        side: DocBoundarySide,
    ) -> Result<(Option<RegionId>, std::ops::Range<usize>, usize), DocBlockInsertError> {
        use DocBlockInsertError as Error;
        let exact = |at| {
            let resolved = self.resolve_address(at).ok_or(Error::InvalidSelection)?;
            if self.address_of(resolved) != Some(at) {
                return Err(Error::InvalidSelection);
            }
            match (at, resolved) {
                (
                    DocAddress::Document {
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                        ..
                    },
                    ResolvedDocAddress::Document { caret, .. },
                ) => Ok((None, caret.block)),
                (
                    DocAddress::Document {
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                        ..
                    },
                    ResolvedDocAddress::Atomic { block, .. },
                ) => Ok((None, block)),
                (
                    DocAddress::Region {
                        region,
                        pos: BytePos(0),
                        affinity: Affinity::Downstream,
                        ..
                    },
                    ResolvedDocAddress::Region { paragraph, .. },
                ) => Ok((Some(region), paragraph)),
                (DocAddress::Cell { .. }, _) => Err(Error::UnsupportedStory),
                _ => Err(Error::InvalidSelection),
            }
        };
        let (story, start) = exact(first)?;
        let (end_story, end) = exact(last)?;
        let (target_story, target) = exact(target)?;
        if story != end_story || story != target_story {
            return Err(Error::UnsupportedStory);
        }
        if end < start {
            return Err(Error::InvalidSelection);
        }
        Ok((
            story,
            start..end + 1,
            target + usize::from(side == DocBoundarySide::After),
        ))
    }
    /// Validate exact original body-block or region-paragraph boundaries without
    /// shaping, reading providers or publishing source. The first/last endpoints
    /// are inclusive leading boundaries, in source order. Cell paragraphs have
    /// no BlockIds and explicitly refuse this block-identity command.
    pub fn validate_block_move(
        &self,
        first: DocAddress,
        last: DocAddress,
        target: DocAddress,
        side: DocBoundarySide,
    ) -> Result<(), DocBlockInsertError> {
        self.block_move_plan(first, last, target, side).map(|_| ())
    }
    /// Reorder a complete contiguous range in its one original story. Source
    /// carriers, IDs, raw properties/defaults, payloads and source anchors move
    /// intact. Section boundaries follow their original anchored blocks. Inside
    /// and already-adjacent destinations are silent no-ops. Mounted callers use
    /// a source-owner/revision receipt and one native history/session finalizer.
    pub fn reorder_blocks(
        &mut self,
        first: DocAddress,
        last: DocAddress,
        target: DocAddress,
        side: DocBoundarySide,
    ) -> Result<bool, DocBlockInsertError> {
        let (region, source, boundary) = self.block_move_plan(first, last, target, side)?;
        if let Some(region) = region {
            return Ok(self.reorder_region_paragraphs(region, source, boundary));
        }
        let Some(moved) = reorder(&mut self.blocks, source, boundary) else {
            return Ok(false);
        };
        for index in moved {
            self.touch(index);
        }
        Ok(true)
    }
}
