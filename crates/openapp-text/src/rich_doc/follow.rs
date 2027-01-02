//! How another view's caret follows an edit: the edit facts of one managed
//! write, kept only while a second view is bound.
use super::anchors::{transform, AnchorChange};
use super::{AnchorGravity, AnchorState, BlockId, DocAddress, DocBlock, DocCaret, RichDocModel};
use crate::{Affinity, BytePos, CaretSplice};

/// What one managed write did to text positions, in order.
#[doc(hidden)]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocMoves(Vec<Move>);

#[derive(Debug, Clone, PartialEq, Eq)]
enum Move {
    Change(AnchorChange<'static>),
    /// A removed block and where it stood.
    Remove(BlockId, usize),
    Restore(Restore),
}

/// The differing middle of a restored document, as one text on each side.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Restore {
    before: Vec<(BlockId, usize, usize)>,
    after: Vec<(BlockId, usize, usize)>,
    splice: CaretSplice,
}

impl Restore {
    fn between(old: &[DocBlock], new: &[DocBlock]) -> Option<Self> {
        let same = |a: &DocBlock, b: &DocBlock| {
            a.id() == b.id()
                && match (a, b) {
                    (DocBlock::Paragraph(a), DocBlock::Paragraph(b)) => a.text.same_text(&b.text),
                    (DocBlock::Paragraph(_), _) | (_, DocBlock::Paragraph(_)) => false,
                    _ => true,
                }
        };
        let start = old.iter().zip(new).take_while(|(a, b)| same(a, b)).count();
        let (old, new) = (&old[start..], &new[start..]);
        let end = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take_while(|(a, b)| same(a, b))
            .count();
        let flat = |blocks: &[DocBlock]| {
            let mut text = String::new();
            let mut spans = Vec::with_capacity(blocks.len());
            for block in blocks {
                let from = text.len();
                match block {
                    DocBlock::Paragraph(p) => text.push_str(p.text().as_str()),
                    _ => text.push('\u{FFFC}'),
                }
                spans.push((block.id(), from, text.len()));
                text.push('\n');
            }
            (text, spans)
        };
        let (old_text, before) = flat(&old[..old.len() - end]);
        let (new_text, after) = flat(&new[..new.len() - end]);
        let splice = CaretSplice::between(&old_text, &new_text)?;
        Some(Self {
            before,
            after,
            splice,
        })
    }
    fn follow(
        &self,
        block: BlockId,
        pos: usize,
        gravity: AnchorGravity,
    ) -> Option<(BlockId, usize)> {
        let (_, from, to) = *self.before.iter().find(|(id, ..)| *id == block)?;
        let (range, inserted) = &self.splice.bytes;
        let at = (from + pos).min(to);
        let follows = gravity == AnchorGravity::After;
        let at = crate::offset_through_splice(at, follows, range, *inserted);
        let (id, from, to) = *self.after.iter().rev().find(|(_, from, _)| *from <= at)?;
        Some((id, at.min(to) - from))
    }
}

impl DocMoves {
    fn through(
        &self,
        model: &RichDocModel,
        address: DocAddress,
        gravity: AnchorGravity,
    ) -> DocAddress {
        self.0.iter().fold(address, |address, step| match step {
            Move::Change(change) => match transform(address, gravity, change) {
                AnchorState::Attached(address) => address,
                _ => address,
            },
            Move::Remove(id, index) => match address {
                DocAddress::Document { block, .. } if block == *id => model
                    .address_of(super::ResolvedDocAddress::Document {
                        caret: model.clamp(DocCaret {
                            block: *index,
                            pos: BytePos(0),
                        }),
                        affinity: Affinity::Downstream,
                    })
                    .unwrap_or(address),
                _ => address,
            },
            Move::Restore(restore) => match address {
                DocAddress::Document {
                    block,
                    pos,
                    affinity,
                } => restore
                    .follow(block, pos.0, gravity)
                    .map_or(address, |(block, pos)| DocAddress::Document {
                        block,
                        pos: BytePos(pos),
                        affinity,
                    }),
                _ => address,
            },
        })
    }
    /// Where a caret and its selection anchor are after this write. Text
    /// inserted exactly at a caret or a selection edge stays outside it.
    pub fn follow(
        &self,
        model: &RichDocModel,
        caret: DocAddress,
        anchor: Option<(DocAddress, bool)>,
    ) -> (DocAddress, Option<DocAddress>) {
        let side = |first: bool| {
            if first {
                AnchorGravity::After
            } else {
                AnchorGravity::Before
            }
        };
        // `anchor` carries whether it comes before the caret in the document.
        (
            self.through(model, caret, side(anchor.is_some_and(|(_, first)| !first))),
            anchor.map(|(anchor, first)| self.through(model, anchor, side(first))),
        )
    }
}

impl RichDocModel {
    pub(crate) fn start_moves(&mut self, keep: bool) {
        self.moves = keep.then(DocMoves::default);
    }
    pub(crate) fn take_moves(&mut self) -> DocMoves {
        self.moves.take().unwrap_or_default()
    }
    pub(super) fn keep_move(&mut self, change: &AnchorChange<'_>) {
        if self.moves.is_none() {
            return;
        }
        let step = match change {
            AnchorChange::RemoveBlock(id) => {
                let Some(index) = self.blocks.iter().position(|block| block.id() == *id) else {
                    return;
                };
                Move::Remove(*id, index)
            }
            change => Move::Change(change.to_owned_change()),
        };
        self.moves.as_mut().expect("checked above").0.push(step);
    }
    pub(super) fn keep_restore(&mut self, next: &[DocBlock]) {
        if self.moves.is_none() {
            return;
        }
        let restore = Restore::between(&self.blocks, next);
        let moves = self.moves.as_mut().expect("checked above");
        moves.0.extend(restore.map(Move::Restore));
    }
}
