//! Edit-stable native locations, transformed by the document's actual edits.
//!
//! The containing model owns this store and its history snapshots. Text edits
//! update it at their primitive splice/split/merge boundaries; no query-time
//! text diff or independent publication/history owner is involved.
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

mod bookmarks;
mod target_graph;
pub use bookmarks::{BookmarkError, ReferenceError};
pub use target_graph::{
    DocReferenceProvenance, DocStoredAnchor, DocStoredReference, DocStoredReferenceTarget,
    DocStoredSection, DocTargetGraph, DocTargetGraphError, DocTargetMapping,
};

use super::{
    BlockId, ColId, DocAddress, DocCaret, RegionId, ResolvedDocAddress, RichDocModel, RowId,
};
use crate::BytePos;

/// Opaque identity of one anchor within its owning document.
/// Identities are never reused after removal or native snapshot restoration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnchorId(u64);
impl AnchorId {
    /// The opaque identity value, suitable for application-side keys.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// Which side of text inserted exactly at an anchor retains that anchor.
/// This is independent of the address's visual bidi/wrap affinity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorGravity {
    /// Remain before text inserted exactly at the anchor.
    Before,
    /// Follow text inserted exactly at the anchor.
    After,
}

/// Current native state of an existing anchor.
/// An attached record retains its source address and affinity; deletion detaches it so native Undo
/// can restore the prior story.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorState {
    /// The surviving exact location, including its original visual affinity.
    Attached(DocAddress),
    /// An edit-stable text extent in one native story. The anchor record's
    /// gravity belongs to start; end retains its own insertion gravity. Point
    /// queries use the current ordered start without discarding this extent.
    Range {
        /// Exact original start endpoint, including source affinity.
        start: DocAddress,
        /// Exact original end endpoint, including source affinity.
        end: DocAddress,
        /// Which side of text inserted at the end retains that endpoint.
        end_gravity: AnchorGravity,
    },
    /// Its owning story was deleted. Native Undo can restore its prior state.
    Detached,
}

/// Rejection of anchor creation; neither the model nor allocator is changed.
/// Invalid addresses and exhausted identity space are reported without consuming an identity or
/// partially creating an anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorError {
    /// The address is missing, atomic, out of bounds, or not a UTF-8 boundary.
    InvalidAddress,
    /// The document has exhausted its anchor identity space.
    IdExhausted,
}
impl fmt::Display for AnchorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidAddress => "anchor requires an exact surviving text address",
            Self::IdExhausted => "document anchor identities exhausted",
        })
    }
}
impl std::error::Error for AnchorError {}

#[derive(Debug, Clone)]
struct AnchorRecord {
    identity: std::rc::Rc<()>,
    state: AnchorState,
    gravity: AnchorGravity,
    bookmark_name: Option<String>,
}

/// Value-owned content of the one native document snapshot.
#[derive(Debug, Clone, Default)]
pub(super) struct AnchorStore {
    entries: BTreeMap<AnchorId, AnchorRecord>,
    next_id: u64,
}
impl AnchorStore {
    fn insert(
        &mut self,
        address: DocAddress,
        gravity: AnchorGravity,
    ) -> Result<AnchorId, AnchorError> {
        let next = self
            .next_id
            .checked_add(1)
            .ok_or(AnchorError::IdExhausted)?;
        let id = AnchorId(self.next_id);
        self.entries.insert(
            id,
            AnchorRecord {
                identity: std::rc::Rc::new(()),
                state: AnchorState::Attached(address),
                gravity,
                bookmark_name: None,
            },
        );
        self.next_id = next;
        Ok(id)
    }

    /// Original record identity cloned through this SAME native snapshot store.
    pub(super) fn reference_identity(&self, id: AnchorId) -> Option<std::rc::Rc<()>> {
        self.entries
            .get(&id)
            .map(|record| std::rc::Rc::clone(&record.identity))
    }

    /// Restore exact content while retaining the document's allocation highwater.
    pub(super) fn restore_from(&mut self, snapshot: &Self) {
        self.entries.clone_from(&snapshot.entries);
        self.next_id = self.next_id.max(snapshot.next_id);
    }

    fn apply(&mut self, change: AnchorChange<'_>) {
        for record in self.entries.values_mut() {
            record.state = match record.state {
                AnchorState::Attached(address) => transform(address, record.gravity, &change),
                AnchorState::Range {
                    start,
                    end,
                    end_gravity,
                } => match (
                    transform(start, record.gravity, &change),
                    transform(end, end_gravity, &change),
                ) {
                    (AnchorState::Attached(start), AnchorState::Attached(end)) if start == end => {
                        AnchorState::Attached(start)
                    }
                    (AnchorState::Attached(start), AnchorState::Attached(end)) => {
                        AnchorState::Range {
                            start,
                            end,
                            end_gravity,
                        }
                    }
                    _ => AnchorState::Detached,
                },
                AnchorState::Detached => AnchorState::Detached,
            };
        }
    }
}

/// Ordered exact text edits of one temporary native cell carrier.
#[derive(Debug, Clone)]
pub(super) struct CellAnchorSplice {
    pub(super) removed: Range<BytePos>,
    pub(super) inserted_bytes: usize,
}
pub(super) enum CellAnchorWrite<'a> {
    PreservePositions,
    ExactSplices(&'a [CellAnchorSplice]),
    ReplaceContent,
}

/// Stable text carrier captured at the real edit before positional mutation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum AnchorTextOwner {
    Body(BlockId),
    Region {
        region: RegionId,
        block: BlockId,
    },
    Cell {
        table: BlockId,
        row: RowId,
        col: ColId,
    },
}
impl AnchorTextOwner {
    pub(super) fn contains(self, address: DocAddress) -> bool {
        match (self, address) {
            (Self::Body(id), DocAddress::Document { block, .. }) => id == block,
            (
                Self::Region { region, block },
                DocAddress::Region {
                    region: r,
                    block: b,
                    ..
                },
            ) => (region, block) == (r, b),
            (
                Self::Cell { table, row, col },
                DocAddress::Cell {
                    table: t,
                    row: r,
                    col: c,
                    ..
                },
            ) => (table, row, col) == (t, r, c),
            _ => false,
        }
    }
}

/// Exact transient edit facts, never a persistent journal or another revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AnchorChange<'a> {
    Splice {
        owner: AnchorTextOwner,
        removed: Range<BytePos>,
        inserted_bytes: usize,
    },
    SplitParagraph {
        left: BlockId,
        right: BlockId,
        at: BytePos,
    },
    MergeParagraph {
        left: BlockId,
        right: BlockId,
        old_left_len: BytePos,
    },
    CollapseParagraph {
        removed: Cow<'a, [BlockId]>,
        into: DocAddress,
    },
    RemoveBlock(BlockId),
    RemoveRow {
        table: BlockId,
        row: RowId,
    },
    RemoveCol {
        table: BlockId,
        col: ColId,
    },
}

impl AnchorChange<'_> {
    pub(super) fn to_owned_change(&self) -> AnchorChange<'static> {
        match self.clone() {
            Self::CollapseParagraph { removed, into } => AnchorChange::CollapseParagraph {
                removed: Cow::Owned(removed.into_owned()),
                into,
            },
            Self::Splice {
                owner,
                removed,
                inserted_bytes,
            } => AnchorChange::Splice {
                owner,
                removed,
                inserted_bytes,
            },
            Self::SplitParagraph { left, right, at } => {
                AnchorChange::SplitParagraph { left, right, at }
            }
            Self::MergeParagraph {
                left,
                right,
                old_left_len,
            } => AnchorChange::MergeParagraph {
                left,
                right,
                old_left_len,
            },
            Self::RemoveBlock(id) => AnchorChange::RemoveBlock(id),
            Self::RemoveRow { table, row } => AnchorChange::RemoveRow { table, row },
            Self::RemoveCol { table, col } => AnchorChange::RemoveCol { table, col },
        }
    }
}

fn position(address: DocAddress) -> BytePos {
    match address {
        DocAddress::Document { pos, .. }
        | DocAddress::Cell { pos, .. }
        | DocAddress::Region { pos, .. } => pos,
    }
}
fn with_position(mut address: DocAddress, next: BytePos) -> DocAddress {
    match &mut address {
        DocAddress::Document { pos, .. }
        | DocAddress::Cell { pos, .. }
        | DocAddress::Region { pos, .. } => *pos = next,
    }
    address
}
fn after_splice(
    pos: BytePos,
    gravity: AnchorGravity,
    removed: &Range<BytePos>,
    inserted: usize,
) -> BytePos {
    debug_assert!(
        removed.start <= removed.end,
        "native splice range is ordered"
    );
    BytePos(crate::position_through_splice(
        pos.0,
        removed.start.0,
        removed.end.0.saturating_sub(removed.start.0),
        inserted,
        gravity,
    ))
}
fn paragraph_position(address: DocAddress) -> Option<(BlockId, BytePos)> {
    match address {
        DocAddress::Document { block, pos, .. } | DocAddress::Region { block, pos, .. } => {
            Some((block, pos))
        }
        DocAddress::Cell { .. } => None,
    }
}
fn with_paragraph(mut address: DocAddress, target: BlockId, byte: BytePos) -> DocAddress {
    match &mut address {
        DocAddress::Document { block, pos, .. } | DocAddress::Region { block, pos, .. } => {
            *block = target;
            *pos = byte;
        }
        DocAddress::Cell { .. } => unreachable!("paragraph anchor fact cannot target a flat cell"),
    }
    address
}
fn same_paragraph_story(a: DocAddress, b: DocAddress) -> bool {
    match (a, b) {
        (DocAddress::Document { .. }, DocAddress::Document { .. }) => true,
        (DocAddress::Region { region: a, .. }, DocAddress::Region { region: b, .. }) => a == b,
        _ => false,
    }
}

pub(super) fn transform(
    address: DocAddress,
    gravity: AnchorGravity,
    change: &AnchorChange<'_>,
) -> AnchorState {
    match change {
        AnchorChange::Splice {
            owner,
            removed,
            inserted_bytes,
        } if owner.contains(address) => AnchorState::Attached(with_position(
            address,
            after_splice(position(address), gravity, removed, *inserted_bytes),
        )),
        AnchorChange::SplitParagraph { left, right, at } => {
            if let Some((block, pos)) = paragraph_position(address)
                && block == *left
                && (pos > *at || (pos == *at && gravity == AnchorGravity::After))
            {
                return AnchorState::Attached(with_paragraph(
                    address,
                    *right,
                    BytePos(pos.0 - at.0),
                ));
            }
            AnchorState::Attached(address)
        }
        AnchorChange::MergeParagraph {
            left,
            right,
            old_left_len,
        } => {
            if let Some((block, pos)) = paragraph_position(address)
                && block == *right
            {
                return AnchorState::Attached(with_paragraph(
                    address,
                    *left,
                    BytePos(old_left_len.0 + pos.0),
                ));
            }
            AnchorState::Attached(address)
        }
        AnchorChange::CollapseParagraph { removed, into } => {
            if let (Some((block, _)), Some((target, pos))) =
                (paragraph_position(address), paragraph_position(*into))
                && same_paragraph_story(address, *into)
                && removed.contains(&block)
            {
                return AnchorState::Attached(with_paragraph(address, target, pos));
            }
            AnchorState::Attached(address)
        }
        AnchorChange::RemoveBlock(id) => {
            let owner = match address {
                DocAddress::Document { block, .. } | DocAddress::Region { block, .. } => block,
                DocAddress::Cell { table, .. } => table,
            };
            if owner == *id {
                AnchorState::Detached
            } else {
                AnchorState::Attached(address)
            }
        }
        AnchorChange::RemoveRow { table, row } => {
            if matches!(address, DocAddress::Cell { table: t, row: r, .. } if (t,r) == (*table,*row))
            {
                AnchorState::Detached
            } else {
                AnchorState::Attached(address)
            }
        }
        AnchorChange::RemoveCol { table, col } => {
            if matches!(address, DocAddress::Cell { table: t, col: c, .. } if (t,c) == (*table,*col))
            {
                AnchorState::Detached
            } else {
                AnchorState::Attached(address)
            }
        }
        _ => AnchorState::Attached(address),
    }
}

impl RichDocModel {
    // Called only by the closed section command after exact source validation.
    // General text/bookmark creation keeps rejecting atomic addresses.
    // Only explicit inside-section insertion transfers this boundary. Ordinary
    // point/range targets retain their original source and identity.
    pub(super) fn starting_section_can_move(&self, original: BlockId) -> bool {
        let graph = self.target_graph();
        self.sections()
            .into_iter()
            .filter(|section| {
                matches!(section.start,
            DocAddress::Document { block, .. } if block == original)
            })
            .all(|section| {
                graph
                    .anchors
                    .iter()
                    .all(|anchor| anchor.key != section.id.get() || anchor.name.is_none())
                    && graph.references.iter().all(|field| {
                        !matches!(field.target,
                    super::DocStoredReferenceTarget::Anchor(key) if key == section.id.get())
                    })
            })
    }
    pub(super) fn move_starting_section(&mut self, original: BlockId, inserted: BlockId) {
        let anchors = self
            .sections()
            .into_iter()
            .filter_map(|section| match section.start {
                DocAddress::Document { block, .. } if block == original => Some(section.id.anchor),
                _ => None,
            })
            .collect::<Vec<_>>();
        for id in anchors {
            if let Some(record) = self.anchors.entries.get_mut(&id) {
                record.state = AnchorState::Attached(DocAddress::Document {
                    block: inserted,
                    pos: BytePos(0),
                    affinity: crate::Affinity::Downstream,
                });
            }
        }
    }
    pub(super) fn create_section_anchor(
        &mut self,
        address: DocAddress,
    ) -> Result<AnchorId, AnchorError> {
        self.section_boundary_index(address)
            .ok_or(AnchorError::InvalidAddress)?;
        let id = self.anchors.insert(address, AnchorGravity::Before)?;
        self.version += 1;
        Ok(id)
    }
    /// Create an edit-stable point in exact body or cell text.
    /// Atomic, deleted, clamped and non-UTF8 addresses reject without mutation.
    /// The caller uses the same native transaction/history protocol as text edits.
    pub fn create_anchor(
        &mut self,
        address: DocAddress,
        gravity: AnchorGravity,
    ) -> Result<AnchorId, AnchorError> {
        let resolved = self
            .resolve_address(address)
            .ok_or(AnchorError::InvalidAddress)?;
        if matches!(resolved, ResolvedDocAddress::Atomic { .. })
            || self.address_of(resolved) != Some(address)
        {
            return Err(AnchorError::InvalidAddress);
        }
        let id = self.anchors.insert(address, gravity)?;
        self.version += 1;
        Ok(id)
    }

    /// Read existing anchor state; an unknown or explicitly removed ID is None.
    /// Deleted owning stories remain explicitly Detached until native restoration.
    pub fn anchor(&self, id: AnchorId) -> Option<AnchorState> {
        self.anchors.entries.get(&id).map(|record| record.state)
    }

    /// Read the insertion gravity chosen when the anchor was created.
    pub fn anchor_gravity(&self, id: AnchorId) -> Option<AnchorGravity> {
        self.anchors.entries.get(&id).map(|record| record.gravity)
    }

    /// Remove an existing anchor through the native document version.
    /// An unknown or already removed ID is a version-silent no-op.
    pub fn remove_anchor(&mut self, id: AnchorId) -> bool {
        if self.anchors.entries.remove(&id).is_none() {
            return false;
        }
        self.sections.entries.remove(&id);
        self.version += 1;
        true
    }

    /// Called exactly once for each admitted native mutation primitive.
    pub(super) fn transform_anchors(&mut self, change: AnchorChange<'_>) {
        // Printed counter boundaries share the same original body identities.
        // Removed boundaries cease to be current instructions; the existing
        // document snapshot restores both source and policy on native Undo.
        match &change {
            AnchorChange::RemoveBlock(id) | AnchorChange::MergeParagraph { right: id, .. } => self
                .page_numbering
                .restarts
                .retain(|restart| restart.block != *id),
            AnchorChange::CollapseParagraph { removed, .. } => self
                .page_numbering
                .restarts
                .retain(|restart| !removed.contains(&restart.block)),
            _ => {}
        }
        // A deleted/merged original boundary retires its section instruction;
        // unrelated bookmark/reference uses of the anchor still transform once.
        let anchors = &self.anchors;
        self.sections.entries.retain(|id, _| {
            let Some(record) = anchors.entries.get(id) else {
                return false;
            };
            let AnchorState::Attached(DocAddress::Document { block, .. }) = record.state else {
                return true;
            };
            !match &change {
                AnchorChange::RemoveBlock(removed)
                | AnchorChange::MergeParagraph { right: removed, .. } => block == *removed,
                AnchorChange::CollapseParagraph { removed, .. } => removed.contains(&block),
                _ => false,
            }
        });
        self.keep_move(&change);
        self.anchors.apply(change);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Affinity;

    #[test]
    fn exhausted_identity_space_rejects_without_store_mutation() {
        let mut store = AnchorStore {
            next_id: u64::MAX,
            ..AnchorStore::default()
        };
        let address = DocAddress::Document {
            block: BlockId(0),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        assert_eq!(
            store.insert(address, AnchorGravity::After),
            Err(AnchorError::IdExhausted)
        );
        assert!(store.entries.is_empty());
        assert_eq!(store.next_id, u64::MAX);
    }
}

#[derive(Clone, Copy)]
pub(super) enum ParagraphAnchorStory {
    Body,
    Region(RegionId),
}
impl ParagraphAnchorStory {
    fn descriptor(self, model: &RichDocModel, index: usize) -> Option<(BlockId, Option<BytePos>)> {
        match self {
            Self::Body => {
                let block = model.blocks.get(index)?;
                Some((block.id(), block.as_paragraph().map(|p| p.len())))
            }
            Self::Region(region) => {
                let p = model.region(region)?.paragraphs().get(index)?;
                Some((p.id(), Some(p.len())))
            }
        }
    }
    fn owner(self, block: BlockId) -> AnchorTextOwner {
        match self {
            Self::Body => AnchorTextOwner::Body(block),
            Self::Region(region) => AnchorTextOwner::Region { region, block },
        }
    }
    fn address(self, model: &RichDocModel, at: DocCaret) -> DocAddress {
        match self {
            Self::Body => model
                .address_of(ResolvedDocAddress::Document {
                    caret: model.clamp(at),
                    affinity: crate::Affinity::Downstream,
                })
                .expect("surviving native body paragraph"),
            Self::Region(region) => {
                let source = model.region(region).expect("surviving native source");
                let paragraph = at.block.min(source.paragraphs().len().saturating_sub(1));
                model
                    .address_of(ResolvedDocAddress::Region {
                        region,
                        paragraph,
                        pos: at.pos,
                        affinity: crate::Affinity::Downstream,
                    })
                    .expect("surviving native regional paragraph")
            }
        }
    }
}
impl RichDocModel {
    pub(super) fn prepare_paragraph_anchor_delete(
        &mut self,
        story: ParagraphAnchorStory,
        start: DocCaret,
        end: DocCaret,
    ) -> Vec<BlockId> {
        let head = story.descriptor(self, start.block);
        let tail = story.descriptor(self, end.block);
        if start.block == end.block {
            let (block, _) = head.expect("native selection source");
            self.transform_anchors(AnchorChange::Splice {
                owner: story.owner(block),
                removed: start.pos..end.pos,
                inserted_bytes: 0,
            });
            return Vec::new();
        }
        if let Some((block, Some(len))) = head {
            self.transform_anchors(AnchorChange::Splice {
                owner: story.owner(block),
                removed: start.pos..len,
                inserted_bytes: 0,
            });
        }
        if let Some((block, Some(_))) = tail {
            self.transform_anchors(AnchorChange::Splice {
                owner: story.owner(block),
                removed: BytePos(0)..end.pos,
                inserted_bytes: 0,
            });
        }
        if let (Some((left, Some(_))), Some((right, Some(_)))) = (head, tail) {
            self.transform_anchors(AnchorChange::MergeParagraph {
                left,
                right,
                old_left_len: start.pos,
            });
        }
        let mut removed = Vec::new();
        let is_head_paragraph = head.is_some_and(|(_, len)| len.is_some());
        for index in start.block + usize::from(is_head_paragraph)..end.block {
            let (block, paragraph) = story
                .descriptor(self, index)
                .expect("native selection interior");
            if paragraph.is_some() {
                removed.push(block);
            } else {
                self.transform_anchors(AnchorChange::RemoveBlock(block));
            }
        }
        removed
    }
    pub(super) fn finish_paragraph_anchor_delete(
        &mut self,
        story: ParagraphAnchorStory,
        removed: Vec<BlockId>,
        at: DocCaret,
    ) {
        if removed.is_empty() {
            return;
        }
        let into = story.address(self, at);
        self.transform_anchors(AnchorChange::CollapseParagraph {
            removed: Cow::Borrowed(&removed),
            into,
        });
    }
}

// Immutable attribution inside the SAME native rich clipboard fragment. These
// offsets are captured once; no source text, model, edit journal or live mirror.
#[derive(Clone)]
pub(super) struct DocClipAnchor {
    source: AnchorId,
    identity: std::rc::Rc<()>,
    name: Option<String>,
    start: usize,
    end: Option<usize>,
    start_affinity: crate::Affinity,
    end_affinity: crate::Affinity,
    gravity: AnchorGravity,
    end_gravity: AnchorGravity,
}
#[derive(Clone, Copy)]
pub(super) enum ClipStory {
    Body,
    Cell {
        table: BlockId,
        row: RowId,
        col: ColId,
    },
    Region(RegionId),
}
pub(super) type TargetAdoption = (AnchorId, std::rc::Rc<()>, AnchorId, std::rc::Rc<()>);
#[derive(Clone, Copy)]
pub(super) struct ClipOrigin {
    pub(super) story: ClipStory,
    pub(super) start: usize,
}
fn address_affinity(address: DocAddress) -> crate::Affinity {
    match address {
        DocAddress::Document { affinity, .. }
        | DocAddress::Cell { affinity, .. }
        | DocAddress::Region { affinity, .. } => affinity,
    }
}
impl ClipStory {
    fn for_address(address: DocAddress) -> Self {
        match address {
            DocAddress::Document { .. } => Self::Body,
            DocAddress::Cell {
                table, row, col, ..
            } => Self::Cell { table, row, col },
            DocAddress::Region { region, .. } => Self::Region(region),
        }
    }
    // Reuse the native full_text/cell paragraph join algebra. The derived
    // clipboard coordinate never becomes an editable address or another index.
    pub(super) fn offset(self, model: &RichDocModel, address: DocAddress) -> Option<usize> {
        let target = model.resolve_address(address)?;
        if model.address_of(target) != Some(address) {
            return None;
        }
        match (self, target) {
            (
                Self::Body,
                ResolvedDocAddress::Document { .. } | ResolvedDocAddress::Atomic { .. },
            ) => {
                let caret = target.body_boundary()?;
                Some(
                    (0..caret.block)
                        .map(|block| model.block_flat_text_len(block) + 1)
                        .sum::<usize>()
                        + caret.pos.0,
                )
            }
            (Self::Body, ResolvedDocAddress::Cell { caret, .. }) => {
                let table = model.block(caret.block).as_table()?;
                let mut offset = (0..caret.block)
                    .map(|block| model.block_flat_text_len(block) + 1)
                    .sum::<usize>();
                for row in 0..table.rows() {
                    for col in 0..table.cols() {
                        if (row, col) == (caret.row, caret.col) {
                            return Some(offset + caret.pos.0);
                        }
                        offset += table.cell_or_default(row, col).flat_len() + 1;
                    }
                }
                None
            }
            (Self::Cell { table, row, col }, ResolvedDocAddress::Cell { caret, .. }) => {
                let owner = model.block(caret.block).as_table()?;
                (owner.id() == table
                    && owner.row_id(caret.row) == Some(row)
                    && owner.col_id(caret.col) == Some(col))
                .then_some(caret.pos.0)
            }
            (
                Self::Region(region),
                ResolvedDocAddress::Region {
                    region: other,
                    paragraph,
                    pos,
                    ..
                },
            ) if region == other => Some(
                model
                    .region(region)?
                    .paragraphs()
                    .iter()
                    .take(paragraph)
                    .map(|p| p.len().0 + 1)
                    .sum::<usize>()
                    + pos.0,
            ),
            _ => None,
        }
    }
    pub(super) fn address(
        self,
        model: &RichDocModel,
        offset: usize,
        affinity: crate::Affinity,
    ) -> Option<DocAddress> {
        let address = match self {
            Self::Body => {
                let (block, local) = model.flat_block_at(offset);
                if model.block(block).as_paragraph().is_some() {
                    model.address_of(ResolvedDocAddress::Document {
                        caret: DocCaret {
                            block,
                            pos: BytePos(local),
                        },
                        affinity,
                    })?
                } else {
                    model.address_of(ResolvedDocAddress::Cell {
                        caret: model.cell_caret_at_flat(offset)?,
                        affinity,
                    })?
                }
            }
            Self::Cell { table, row, col } => DocAddress::Cell {
                table,
                row,
                col,
                pos: BytePos(offset),
                affinity,
            },
            Self::Region(region) => {
                let mut byte = offset;
                let mut found = None;
                for (index, p) in model.region(region)?.paragraphs().iter().enumerate() {
                    if byte <= p.len().0 {
                        found = model.address_of(ResolvedDocAddress::Region {
                            region,
                            paragraph: index,
                            pos: BytePos(byte),
                            affinity,
                        });
                        break;
                    }
                    byte = byte.checked_sub(p.len().0 + 1)?;
                }
                found?
            }
        };
        (self.offset(model, address) == Some(offset)).then_some(address)
    }
}
impl RichDocModel {
    pub(super) fn clip_origin(&self, selection: crate::DocSelection) -> Option<ClipOrigin> {
        let story = ClipStory::for_address(selection.caret);
        let start = story
            .offset(self, selection.caret)?
            .min(story.offset(self, selection.anchor.unwrap_or(selection.caret))?);
        Some(ClipOrigin { story, start })
    }
    pub(super) fn capture_clip_anchors(
        &self,
        selection: crate::DocSelection,
        slice: &mut super::DocClipSlice,
    ) {
        slice.anchors.clear();
        slice.sections.clear();
        slice.section_regions.clear();
        let Some(origin) = self.clip_origin(selection) else {
            return;
        };
        for (&source, record) in &self.anchors.entries {
            let (start, end, end_gravity) = match record.state {
                // Preserve the established point-reference clipboard scope:
                // only complete range extents opt into target reconstruction.
                AnchorState::Attached(_) | AnchorState::Detached => continue,
                AnchorState::Range {
                    start,
                    end,
                    end_gravity,
                } => (start, Some(end), end_gravity),
            };
            let relative = |address| {
                origin
                    .story
                    .offset(self, address)?
                    .checked_sub(origin.start)
                    .filter(|offset| *offset <= slice.text.len())
            };
            let Some(first) = relative(start) else {
                continue;
            };
            let last = match end {
                Some(end) => {
                    let Some(offset) = relative(end) else {
                        continue;
                    };
                    Some(offset)
                }
                None => None,
            };
            slice.anchors.push(DocClipAnchor {
                source,
                identity: record.identity.clone(),
                name: record.bookmark_name.clone(),
                start: first,
                end: last,
                start_affinity: address_affinity(start),
                end_affinity: end.map_or(address_affinity(start), address_affinity),
                gravity: record.gravity,
                end_gravity,
            });
        }
        self.capture_clip_sections(selection, slice);
    }
    fn adopt_native_target(
        &mut self,
        captured: &DocClipAnchor,
        start: DocAddress,
        end: Option<DocAddress>,
    ) -> Result<(AnchorId, std::rc::Rc<()>, AnchorId, std::rc::Rc<()>), AnchorError> {
        let id = if let Some(name) = &captured.name {
            let mut name = name.clone();
            let original = name.clone();
            let mut suffix = 1_u64;
            while self.bookmark(&name).is_some() {
                name = format!("{original} (copy {suffix})");
                suffix += 1;
            }
            self.create_bookmark(&name, start)
                .map_err(|error| match error {
                    BookmarkError::Anchor(error) => error,
                    _ => AnchorError::InvalidAddress,
                })?
        } else {
            self.create_anchor(start, captured.gravity)?
        };
        let record = self
            .anchors
            .entries
            .get_mut(&id)
            .expect("new adopted target");
        record.gravity = captured.gravity;
        if let Some(end) = end {
            record.state = AnchorState::Range {
                start,
                end,
                end_gravity: captured.end_gravity,
            };
        }
        Ok((
            captured.source,
            captured.identity.clone(),
            id,
            record.identity.clone(),
        ))
    }
    /// Clone only targets wholly owned by this original story, through the
    /// same native target adoption/remapping used by rich clipboard insertion.
    pub(super) fn clone_region_targets(
        &mut self,
        source: super::RegionId,
        destination: super::RegionId,
    ) -> Result<(), AnchorError> {
        let captured = self.capture_region_targets(source);
        let mapping = self.adopt_region_targets(&captured, destination)?;
        self.remap_region_targets(destination, &mapping);
        Ok(())
    }
    pub(super) fn capture_region_targets(&self, source: RegionId) -> Vec<DocClipAnchor> {
        let story = ClipStory::Region(source);
        self.anchors
            .entries
            .iter()
            .filter_map(|(&id, record)| {
                let (start, end, end_gravity) = match record.state {
                    AnchorState::Attached(start) => (start, None, record.gravity),
                    AnchorState::Range {
                        start,
                        end,
                        end_gravity,
                    } => (start, Some(end), end_gravity),
                    AnchorState::Detached => return None,
                };
                Some(DocClipAnchor {
                    source: id,
                    identity: record.identity.clone(),
                    name: record.bookmark_name.clone(),
                    start: story.offset(self, start)?,
                    end: match end {
                        Some(end) => Some(story.offset(self, end)?),
                        None => None,
                    },
                    start_affinity: address_affinity(start),
                    end_affinity: end.map_or(address_affinity(start), address_affinity),
                    gravity: record.gravity,
                    end_gravity,
                })
            })
            .collect()
    }
    pub(super) fn adopt_region_targets(
        &mut self,
        captured: &[DocClipAnchor],
        destination: RegionId,
    ) -> Result<Vec<TargetAdoption>, AnchorError> {
        let target = ClipStory::Region(destination);
        let mut mapping = Vec::new();
        for anchor in captured {
            let start = target
                .address(self, anchor.start, anchor.start_affinity)
                .ok_or(AnchorError::InvalidAddress)?;
            let end = match anchor.end {
                Some(byte) => Some(
                    target
                        .address(self, byte, anchor.end_affinity)
                        .ok_or(AnchorError::InvalidAddress)?,
                ),
                None => None,
            };
            mapping.push(self.adopt_native_target(anchor, start, end)?);
        }
        Ok(mapping)
    }
    pub(super) fn remap_region_targets(
        &mut self,
        destination: RegionId,
        mapping: &[TargetAdoption],
    ) {
        let target = ClipStory::Region(destination);
        for field in self.all_native_field_sources() {
            if target.offset(self, field.address).is_none() {
                continue;
            }
            if let Some(payload) = field.source.remap_copied_reference(mapping) {
                assert!(
                    self.replace_native_reference_payload(field.address, std::rc::Rc::new(payload))
                );
            }
        }
    }
    pub(super) fn adopt_clip_anchors(&mut self, slice: &super::DocClipSlice, origin: ClipOrigin) {
        if slice.anchors.is_empty() && slice.notes.is_empty() {
            self.adopt_clip_sections(slice, origin, &[]);
            return;
        }
        let mut mapping = Vec::new();
        for captured in &slice.anchors {
            let start = origin
                .story
                .address(self, origin.start + captured.start, captured.start_affinity)
                .expect("native rich clipboard start retains its original byte boundary");
            let end = captured.end.map(|byte| {
                origin
                    .story
                    .address(self, origin.start + byte, captured.end_affinity)
                    .expect("native rich clipboard end retains its original byte boundary")
            });
            mapping.push(
                self.adopt_native_target(captured, start, end)
                    .expect("captured native target fits allocator"),
            );
        }
        self.adopt_clip_sections(slice, origin, &mapping);
        self.adopt_clip_notes(slice, origin, &mut mapping);
        let end = origin.start + slice.text.len();
        let sources = self.all_native_field_sources();
        for field in sources {
            if !origin
                .story
                .offset(self, field.address)
                .is_some_and(|byte| byte >= origin.start && byte < end)
            {
                continue;
            }
            if let Some(source) = field.source.remap_copied_reference(&mapping) {
                assert!(
                    self.replace_native_reference_payload(field.address, std::rc::Rc::new(source)),
                    "native pasted reference source remains exact"
                );
            }
        }
    }
}

#[cfg(test)]
mod cowriter_range_checks {
    use super::*;
    use crate::{
        Affinity, DocFieldKind, DocPaste, DocReferenceProvenance, DocSelection, DocTextEdit,
        RegionParagraphContent, RichStyle, StyledString,
    };
    fn at(model: &RichDocModel, block: usize, byte: usize) -> DocAddress {
        DocAddress::Document {
            block: model.block(block).id(),
            pos: BytePos(byte),
            affinity: Affinity::Downstream,
        }
    }
    fn range(a: DocAddress, b: DocAddress) -> DocSelection {
        DocSelection {
            caret: b,
            anchor: Some(a),
        }
    }
    fn model() -> RichDocModel {
        let mut model = RichDocModel::new();
        model.push_paragraph("abcdef", RichStyle::plain());
        model
    }
    #[test]
    fn range_endpoints_share_actual_splice_split_merge_and_snapshot_transforms() {
        let mut m = model();
        let id = m
            .create_bookmark_range(
                "extent",
                range(at(&m, 0, 1), at(&m, 0, 4)),
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap();
        m.edit_text(
            DocSelection {
                caret: at(&m, 0, 1),
                anchor: None,
            },
            DocTextEdit::Insert("X"),
        )
        .unwrap();
        assert_eq!(
            m.slice_selection(m.reference_selection(id).unwrap())
                .unwrap()
                .text(),
            "bcd"
        );
        m.edit_text(
            DocSelection {
                caret: at(&m, 0, 5),
                anchor: None,
            },
            DocTextEdit::Insert("Y"),
        )
        .unwrap();
        assert_eq!(
            m.slice_selection(m.reference_selection(id).unwrap())
                .unwrap()
                .text(),
            "bcd"
        );
        let before = m.clone();
        let selection = m.reference_selection(id).unwrap();
        m.edit_text(selection, DocTextEdit::DeleteBackward).unwrap();
        assert!(matches!(m.anchor(id), Some(AnchorState::Attached(_))));
        assert_eq!(m.reference_selection(id).unwrap().anchor, None);
        m.restore(&before);
        assert_eq!(
            m.slice_selection(m.reference_selection(id).unwrap())
                .unwrap()
                .text(),
            "bcd"
        );
        m.edit_text(
            DocSelection {
                caret: at(&m, 0, 3),
                anchor: None,
            },
            DocTextEdit::Split,
        )
        .unwrap();
        assert_eq!(
            m.slice_selection(m.reference_selection(id).unwrap())
                .unwrap()
                .text(),
            "b\ncd"
        );
        m.edit_text(
            DocSelection {
                caret: at(&m, 1, 0),
                anchor: None,
            },
            DocTextEdit::DeleteBackward,
        )
        .unwrap();
        assert_eq!(
            m.slice_selection(m.reference_selection(id).unwrap())
                .unwrap()
                .text(),
            "bcd"
        );
    }
    #[test]
    fn range_graph_restoration_uses_fresh_identities_and_retains_extent() {
        let mut m = model();
        let id = m
            .create_bookmark_range(
                "extent",
                range(at(&m, 0, 1), at(&m, 0, 4)),
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap();
        m.insert_field_selection(
            DocSelection {
                caret: at(&m, 0, 6),
                anchor: None,
            },
            DocFieldKind::PageReference(id),
        )
        .unwrap();
        let graph = m.target_graph();
        let mapping = m.restore_target_graph(&graph).unwrap();
        let restored = mapping.anchors[&id.get()];
        assert_ne!(restored, id);
        assert_eq!(m.bookmark("extent"), Some(restored));
        assert_eq!(
            m.slice_selection(m.reference_selection(restored).unwrap())
                .unwrap()
                .text(),
            "bcd"
        );
        assert_eq!(
            m.field_reference_target(at(&m, 0, 6)),
            Some(Ok(at(&m, 0, 1)))
        );
        assert!(m.remove_bookmark(restored));
        assert!(m.field_reference_target(at(&m, 0, 6)).unwrap().is_err());
    }
    #[test]
    fn original_cell_and_region_ranges_keep_one_story_and_detach_on_source_deletion() {
        let mut m = model();
        m.push_table(1, 2);
        let table = m.blocks().position(|b| b.as_table().is_some()).unwrap();
        assert!(m.set_table_cell(
            table,
            openapp_model::CellAddr::new(0, 0),
            crate::StyledParagraphCell::with_text("cell", RichStyle::plain())
        ));
        let t = m.block(table).as_table().unwrap();
        let cell = |col, pos| DocAddress::Cell {
            table: t.id(),
            row: t.row_id(0).unwrap(),
            col: t.col_id(col).unwrap(),
            pos: BytePos(pos),
            affinity: Affinity::Downstream,
        };
        let (first, last, other) = (cell(0, 0), cell(0, 4), cell(1, 0));
        let version = m.version();
        assert_eq!(
            m.create_bookmark_range(
                "bad",
                range(first, other),
                AnchorGravity::After,
                AnchorGravity::Before
            ),
            Err(BookmarkError::UnsupportedScope)
        );
        assert_eq!(m.version(), version);
        let cell_id = m
            .create_bookmark_range(
                "cell",
                range(first, last),
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap();
        m.edit_text(
            DocSelection {
                caret: first,
                anchor: None,
            },
            DocTextEdit::Insert("Z"),
        )
        .unwrap();
        assert_eq!(
            m.slice_selection(m.reference_selection(cell_id).unwrap())
                .unwrap()
                .text(),
            "cell"
        );
        let region = m
            .create_region(vec![RegionParagraphContent {
                text: StyledString::with_text("regional", RichStyle::plain()),
                ..Default::default()
            }])
            .unwrap();
        let block = m.region(region).unwrap().paragraphs()[0].id();
        let address = |pos| DocAddress::Region {
            region,
            block,
            pos: BytePos(pos),
            affinity: Affinity::Downstream,
        };
        let regional = m
            .create_bookmark_range(
                "region",
                range(address(1), address(6)),
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap();
        let before = m.clone();
        assert!(m.remove_region(region));
        assert_eq!(m.anchor(regional), Some(AnchorState::Detached));
        m.restore(&before);
        assert_eq!(
            m.slice_selection(m.reference_selection(regional).unwrap())
                .unwrap()
                .text(),
            "egion"
        );
    }
    #[test]
    fn rich_paste_remaps_copied_ranges_and_references_without_retargeting_earlier_pastes() {
        let mut source = model();
        let id = source
            .create_bookmark_range(
                "extent",
                range(at(&source, 0, 1), at(&source, 0, 4)),
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap();
        source
            .insert_field_selection(
                DocSelection {
                    caret: at(&source, 0, 6),
                    anchor: None,
                },
                DocFieldKind::PageReference(id),
            )
            .unwrap();
        let foreign =
            RichDocModel::stored_page_reference_payload(id.get(), DocReferenceProvenance::Foreign);
        source
            .insert_object_selection(
                DocSelection {
                    caret: at(&source, 0, 9),
                    anchor: None,
                },
                foreign,
            )
            .unwrap();
        let clip = source.slice_in_range(
            DocCaret::start(),
            DocCaret {
                block: 0,
                pos: BytePos(12),
            },
        );
        drop(source);
        let mut target = RichDocModel::new();
        let point = DocSelection {
            caret: at(&target, 0, 0),
            anchor: None,
        };
        target
            .paste_special(point, DocPaste::SourceParagraphs(&clip))
            .unwrap();
        let first = target.bookmark("extent").unwrap();
        assert_eq!(
            target
                .slice_selection(target.reference_selection(first).unwrap())
                .unwrap()
                .text(),
            "bcd"
        );
        assert_eq!(
            target.field_reference_target(at(&target, 0, 6)),
            Some(Ok(at(&target, 0, 1)))
        );
        assert!(target
            .field_reference_target(at(&target, 0, 9))
            .unwrap()
            .is_err());
        let before = target.clone();
        let point = DocSelection {
            caret: at(&target, 0, 12),
            anchor: None,
        };
        target
            .paste_special(point, DocPaste::SourceParagraphs(&clip))
            .unwrap();
        let second = target.bookmark("extent (copy 1)").unwrap();
        assert_ne!(first, second);
        assert_eq!(
            target.field_reference_target(at(&target, 0, 6)),
            Some(Ok(at(&target, 0, 1)))
        );
        assert_eq!(
            target.field_reference_target(at(&target, 0, 18)),
            Some(Ok(at(&target, 0, 13)))
        );
        assert!(target
            .field_reference_target(at(&target, 0, 21))
            .unwrap()
            .is_err());
        target.restore(&before);
        assert_eq!(target.bookmark("extent (copy 1)"), None);
        assert_eq!(
            target.field_reference_target(at(&target, 0, 6)),
            Some(Ok(at(&target, 0, 1)))
        );
    }
    #[test]
    fn whole_table_clipboard_reconstructs_ranges_on_original_cells() {
        let mut source = model();
        source.push_table(1, 1);
        let table = source
            .blocks()
            .position(|b| b.as_table().is_some())
            .unwrap();
        assert!(source.set_table_cell(
            table,
            openapp_model::CellAddr::new(0, 0),
            crate::StyledParagraphCell::with_text("cell", RichStyle::plain())
        ));
        source.push_paragraph("tail", RichStyle::plain());
        let t = source.block(table).as_table().unwrap();
        let cell = |pos| DocAddress::Cell {
            table: t.id(),
            row: t.row_id(0).unwrap(),
            col: t.col_id(0).unwrap(),
            pos: BytePos(pos),
            affinity: Affinity::Downstream,
        };
        source
            .create_bookmark_range(
                "cell range",
                range(cell(0), cell(4)),
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap();
        let end = source.block_count() - 1;
        let clip = source.slice_in_range(
            DocCaret::start(),
            DocCaret {
                block: end,
                pos: source.paragraph(end).len(),
            },
        );
        let mut target = RichDocModel::new();
        let point = DocSelection {
            caret: at(&target, 0, 0),
            anchor: None,
        };
        target
            .paste_special(point, DocPaste::SourceParagraphs(&clip))
            .unwrap();
        let id = target.bookmark("cell range").unwrap();
        let selection = target.reference_selection(id).unwrap();
        assert!(matches!(selection.caret, DocAddress::Cell { .. }));
        assert_eq!(target.slice_selection(selection).unwrap().text(), "cell");
    }
    #[test]
    fn one_rich_carrier_transfers_region_ranges_into_original_cells_and_back() {
        let mut source = RichDocModel::new();
        let region = source
            .create_region(vec![
                RegionParagraphContent {
                    text: StyledString::with_text("first", RichStyle::plain()),
                    ..Default::default()
                },
                RegionParagraphContent {
                    text: StyledString::with_text("second", RichStyle::plain()),
                    ..Default::default()
                },
            ])
            .unwrap();
        let point = |paragraph: usize, byte: usize| DocAddress::Region {
            region,
            block: source.region(region).unwrap().paragraphs()[paragraph].id(),
            pos: BytePos(byte),
            affinity: Affinity::Downstream,
        };
        let (first, last, begin, end) = (point(0, 1), point(1, 3), point(0, 0), point(1, 6));
        source
            .create_bookmark_range(
                "shared range",
                range(first, last),
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap();
        let clip = source.slice_selection(range(begin, end)).unwrap();
        let mut target = RichDocModel::new();
        target.push_table(1, 1);
        let table = target
            .blocks()
            .position(|b| b.as_table().is_some())
            .unwrap();
        let t = target.block(table).as_table().unwrap();
        let cell = DocAddress::Cell {
            table: t.id(),
            row: t.row_id(0).unwrap(),
            col: t.col_id(0).unwrap(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        target
            .paste_special(
                DocSelection {
                    caret: cell,
                    anchor: None,
                },
                DocPaste::SourceParagraphs(&clip),
            )
            .unwrap();
        let id = target.bookmark("shared range").unwrap();
        let selected = target.reference_selection(id).unwrap();
        assert!(matches!(selected.caret, DocAddress::Cell { .. }));
        assert_eq!(
            target.slice_selection(selected).unwrap().text(),
            "irst\nsec"
        );
        let clip = target.slice_selection(selected).unwrap();
        let region = target
            .create_region(vec![RegionParagraphContent::default()])
            .unwrap();
        let address = DocAddress::Region {
            region,
            block: target.region(region).unwrap().paragraphs()[0].id(),
            pos: BytePos(0),
            affinity: Affinity::Downstream,
        };
        target
            .paste_special(
                DocSelection {
                    caret: address,
                    anchor: None,
                },
                DocPaste::SourceParagraphs(&clip),
            )
            .unwrap();
        let second = target.bookmark("shared range (copy 1)").unwrap();
        let selection = target.reference_selection(second).unwrap();
        assert!(matches!(selection.caret, DocAddress::Region { .. }));
        assert_eq!(
            target.slice_selection(selection).unwrap().text(),
            "irst\nsec"
        );
    }
    #[test]
    fn invalid_range_graph_refuses_without_consuming_anchor_allocation() {
        let mut m = model();
        let id = m
            .create_bookmark_range(
                "extent",
                range(at(&m, 0, 1), at(&m, 0, 4)),
                AnchorGravity::After,
                AnchorGravity::Before,
            )
            .unwrap();
        let before = m.target_graph();
        let version = m.version();
        let mut control = m.clone();
        let mut bad = before.clone();
        bad.anchors[0].state = AnchorState::Range {
            start: at(&m, 0, 1),
            end: at(&m, 0, 999),
            end_gravity: AnchorGravity::Before,
        };
        assert!(m.restore_target_graph(&bad).is_err());
        assert_eq!(m.target_graph(), before);
        assert_eq!(m.version(), version);
        assert_eq!(
            m.create_anchor(at(&m, 0, 0), AnchorGravity::After),
            control.create_anchor(at(&control, 0, 0), AnchorGravity::After)
        );
        assert_eq!(m.bookmark("extent"), Some(id));
    }
}
