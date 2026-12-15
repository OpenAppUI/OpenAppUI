//! Closed review formatting uses the canonical range query/rewrite. Projection
//! proves correspondence, without an inverse text journal or callback replay.
use super::*;
fn interval_ids(first: DocCaret, last: DocCaret, ids: &[BlockId]) -> Option<&[BlockId]> {
    let end = if last.pos == BytePos(0) && last.block > first.block {
        last.block - 1
    } else {
        last.block
    };
    ids.get(first.block..=end)
}
impl RichDocModel {
    pub(crate) fn review_run_edit_in(
        &self,
        selection: DocSelection,
        edit: RunEdit,
        scope: DocCharacterScope,
    ) -> Option<RunEdit> {
        story_edit::run_query::validate(self, selection)?;
        let edit = edit.normalized()?;
        Some(match edit {
            RunEdit::Toggle(format) => RunEdit::Flag {
                format,
                on: !story_edit::run_query::all_set_in(self, selection, format, scope)?,
            },
            other => other,
        })
    }
    /// Full-story intent projects to that same original story. Other ranges
    /// require identical covered paragraph identities/order; partial paragraph
    /// bytes must be unchanged. Atomic body units remain opaque and untouched.
    pub(crate) fn project_review_range(
        &self,
        target: &Self,
        selection: DocSelection,
    ) -> Option<DocSelection> {
        let (focus, fixed) = story_edit::formatting::endpoints(self, selection)?;
        let anchor = selection.anchor.unwrap_or(selection.caret);
        let ordered = |a, b| if a <= b { (a, b) } else { (b, a) };
        if let (
            DocAddress::Document { affinity: fa, .. },
            DocAddress::Document { affinity: aa, .. },
        ) = (selection.caret, anchor)
        {
            let (x, y) = (focus.body_boundary()?, fixed.body_boundary()?);
            let (lo, hi) = ordered(x, y);
            let last = self.blocks.last()?;
            let end = last.as_paragraph().map_or(
                DocCaret {
                    block: self.block_count(),
                    pos: BytePos(0),
                },
                |p| DocCaret {
                    block: self.block_count() - 1,
                    pos: p.len(),
                },
            );
            if lo == DocCaret::start() && hi == end {
                let first = target.blocks.first()?;
                let last = target.blocks.last()?;
                let start = |affinity| DocAddress::Document {
                    block: first.id(),
                    pos: BytePos(0),
                    affinity: if first.is_atomic() {
                        Affinity::Downstream
                    } else {
                        affinity
                    },
                };
                let end = |affinity| DocAddress::Document {
                    block: last.id(),
                    pos: last.as_paragraph().map_or(BytePos(0), DocParagraph::len),
                    affinity: if last.is_atomic() {
                        Affinity::Upstream
                    } else {
                        affinity
                    },
                };
                return Some(if x <= y {
                    DocSelection {
                        caret: start(fa),
                        anchor: Some(end(aa)),
                    }
                } else {
                    DocSelection {
                        caret: end(fa),
                        anchor: Some(start(aa)),
                    }
                });
            }
        }
        if let (
            ResolvedDocAddress::Region {
                region,
                paragraph: p,
                pos: x,
                affinity: fa,
            },
            ResolvedDocAddress::Region {
                region: other,
                paragraph: q,
                pos: y,
                affinity: aa,
            },
        ) = (focus, fixed)
        {
            if region != other {
                return None;
            }
            let source = self.region(region)?.paragraphs();
            let (lo, hi) = ordered(DocCaret { block: p, pos: x }, DocCaret { block: q, pos: y });
            if lo == DocCaret::start()
                && hi
                    == (DocCaret {
                        block: source.len() - 1,
                        pos: source.last()?.len(),
                    })
            {
                let original = target.region(region)?.paragraphs();
                let first = original.first()?;
                let last = original.last()?;
                let start = |affinity| DocAddress::Region {
                    region,
                    block: first.id(),
                    pos: BytePos(0),
                    affinity,
                };
                let end = |affinity| DocAddress::Region {
                    region,
                    block: last.id(),
                    pos: last.len(),
                    affinity,
                };
                return Some(if (p, x) <= (q, y) {
                    DocSelection {
                        caret: start(fa),
                        anchor: Some(end(aa)),
                    }
                } else {
                    DocSelection {
                        caret: end(fa),
                        anchor: Some(start(aa)),
                    }
                });
            }
        }
        fn byte(source: &str, target: &str, pos: BytePos) -> Option<BytePos> {
            if pos.0 == 0 {
                Some(BytePos(0))
            } else if pos.0 == source.len() {
                Some(BytePos(target.len()))
            } else {
                (source == target).then_some(pos)
            }
        }
        let map = |address: DocAddress| -> Option<DocAddress> {
            Some(match address {
                DocAddress::Document {
                    block,
                    pos,
                    affinity,
                } => {
                    let source = self.blocks.iter().find(|p| p.id() == block)?;
                    let dest = target.blocks.iter().find(|p| p.id() == block)?;
                    if source.is_atomic() && dest.is_atomic() && pos == BytePos(0) {
                        address
                    } else {
                        DocAddress::Document {
                            block,
                            pos: byte(
                                source.as_paragraph()?.text().as_str(),
                                dest.as_paragraph()?.text().as_str(),
                                pos,
                            )?,
                            affinity,
                        }
                    }
                }
                DocAddress::Cell {
                    table,
                    row,
                    col,
                    pos,
                    affinity,
                } => {
                    let source = self.blocks.iter().find(|p| p.id() == table)?.as_table()?;
                    let dest = target.blocks.iter().find(|p| p.id() == table)?.as_table()?;
                    let source =
                        source.cell_or_default(source.row_index(row)?, source.col_index(col)?);
                    let dest = dest.cell_or_default(dest.row_index(row)?, dest.col_index(col)?);
                    DocAddress::Cell {
                        table,
                        row,
                        col,
                        pos: byte(&source.flat_text(), &dest.flat_text(), pos)?,
                        affinity,
                    }
                }
                DocAddress::Region {
                    region,
                    block,
                    pos,
                    affinity,
                } => {
                    let source = self
                        .region(region)?
                        .paragraphs()
                        .iter()
                        .find(|p| p.id() == block)?;
                    let dest = target
                        .region(region)?
                        .paragraphs()
                        .iter()
                        .find(|p| p.id() == block)?;
                    DocAddress::Region {
                        region,
                        block,
                        pos: byte(source.text().as_str(), dest.text().as_str(), pos)?,
                        affinity,
                    }
                }
            })
        };
        let projected = DocSelection {
            caret: map(selection.caret)?,
            anchor: if selection.anchor.is_some() {
                Some(map(anchor)?)
            } else {
                None
            },
        };
        story_edit::run_query::validate(target, projected)?;
        let (mapped, mapped_fixed) = story_edit::formatting::endpoints(target, projected)?;
        if matches!(
            (selection.caret, anchor),
            (DocAddress::Document { .. }, DocAddress::Document { .. })
        ) {
            let (a, b) = ordered(focus.body_boundary()?, fixed.body_boundary()?);
            let (x, y) = ordered(mapped.body_boundary()?, mapped_fixed.body_boundary()?);
            let ids: Vec<_> = self.blocks.iter().map(DocBlock::id).collect();
            let original: Vec<_> = target.blocks.iter().map(DocBlock::id).collect();
            if interval_ids(a, b, &ids)? != interval_ids(x, y, &original)? {
                return None;
            }
        }
        if let (
            ResolvedDocAddress::Region {
                region,
                paragraph: p,
                pos: a,
                ..
            },
            ResolvedDocAddress::Region {
                paragraph: q,
                pos: b,
                ..
            },
            ResolvedDocAddress::Region {
                paragraph: x,
                pos: c,
                ..
            },
            ResolvedDocAddress::Region {
                paragraph: y,
                pos: d,
                ..
            },
        ) = (focus, fixed, mapped, mapped_fixed)
        {
            let (a, b) = ordered(DocCaret { block: p, pos: a }, DocCaret { block: q, pos: b });
            let (x, y) = ordered(DocCaret { block: x, pos: c }, DocCaret { block: y, pos: d });
            let ids: Vec<_> = self
                .region(region)?
                .paragraphs()
                .iter()
                .map(DocParagraph::id)
                .collect();
            let original: Vec<_> = target
                .region(region)?
                .paragraphs()
                .iter()
                .map(DocParagraph::id)
                .collect();
            if interval_ids(a, b, &ids)? != interval_ids(x, y, &original)? {
                return None;
            }
        }
        Some(projected)
    }
}
