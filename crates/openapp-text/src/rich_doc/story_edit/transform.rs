//! Mapped source case conversion over the one addressed story storage.
use super::*;
use openapp_style::TextTransform;
fn rewrite(
    story: &mut impl Storage,
    start: DocCaret,
    end: DocCaret,
    fold: crate::DocCaseEdit,
) -> (DocCaret, bool) {
    let mut end = end;
    let mut changed = false;
    // Reverse paragraph order keeps flattened cell anchors in original space.
    for index in (start.block..=end.block).rev() {
        let Some(text) = story.text(index) else {
            continue;
        };
        let lo = if index == start.block { start.pos.0 } else { 0 };
        let hi = if index == end.block {
            end.pos.0
        } else {
            text.len().0
        };
        let raw = text.as_str();
        let Some(selected) = raw.get(lo..hi) else {
            continue;
        };
        let mut plans = Vec::new();
        let mut segment = lo;
        // Atomic FFFC is a semantic boundary, never its alternative label.
        let barriers = text
            .objects()
            .map(|(_, pos, _)| pos.0)
            .filter(|p| *p >= lo && *p < hi)
            .chain(std::iter::once(hi));
        for barrier in barriers {
            let source = &raw[segment..barrier];
            let mut cuts = Vec::new();
            let out = crate::style::fold_case_request(source, fold, Some(&mut cuts), true);
            let (mut before, mut after) = (0, 0);
            for (source_end, output_end) in cuts {
                if source[before..source_end] != out[after..output_end] {
                    let at = segment + before;
                    let style = text
                        .source_runs_in(BytePos(at)..BytePos(segment + source_end))
                        .next()
                        .map(|(_, s)| s.clone())
                        .unwrap_or_else(RichStyle::plain);
                    plans.push((
                        BytePos(at)..BytePos(segment + source_end),
                        out[after..output_end].to_owned(),
                        style,
                    ));
                }
                before = source_end;
                after = output_end;
            }
            segment = barrier.saturating_add(3).min(hi);
        }
        let _ = selected;
        if !plans.is_empty() {
            for (range, out, _) in plans.iter().rev() {
                story.anchor_splice(index, range.clone(), out.len());
                if index == end.block {
                    end.pos = BytePos(end.pos.0 - (range.end.0 - range.start.0) + out.len());
                }
            }
            story.text_mut(index).apply_case_splices(&plans);
            story.touch(index);
            changed = true;
        }
    }
    (end, changed)
}
pub(in crate::rich_doc) fn selection(
    model: &mut RichDocModel,
    selection: DocSelection,
    fold: TextTransform,
) -> Option<DocSelection> {
    selection_with(model, selection, crate::DocCaseEdit::new(fold))
}
pub(in crate::rich_doc) fn selection_with(
    model: &mut RichDocModel,
    selection: DocSelection,
    fold: crate::DocCaseEdit,
) -> Option<DocSelection> {
    super::run_query::validate(model, selection)?;
    let (focus, anchor) = super::formatting::endpoints(model, selection)?;
    if matches!(focus, ResolvedDocAddress::Atomic { .. })
        || matches!(anchor, ResolvedDocAddress::Atomic { .. })
    {
        return None;
    }
    let (a, b) = match (focus, anchor) {
        (
            ResolvedDocAddress::Region {
                paragraph: a, pos, ..
            },
            ResolvedDocAddress::Region {
                paragraph: b,
                pos: other,
                ..
            },
        ) => (
            DocCaret { block: a, pos },
            DocCaret {
                block: b,
                pos: other,
            },
        ),
        (ResolvedDocAddress::Cell { caret: a, .. }, ResolvedDocAddress::Cell { caret: b, .. }) => (
            DocCaret {
                block: 0,
                pos: a.pos,
            },
            DocCaret {
                block: 0,
                pos: b.pos,
            },
        ),
        _ => (focus.body_boundary()?, anchor.body_boundary()?),
    };
    let reverse = a < b;
    let (start, end) = if a <= b { (a, b) } else { (b, a) };
    if start == end {
        return Some(selection);
    }
    let mapped = match focus {
        ResolvedDocAddress::Region { region, .. } => {
            rewrite(
                &mut regions::RegionStory::new(model, region)?,
                start,
                end,
                fold,
            )
            .0
        }
        ResolvedDocAddress::Cell { caret, .. } => {
            let mut cell = model
                .blocks
                .get(caret.block)?
                .as_table()?
                .cell_or_default(caret.row, caret.col);
            let (first, lo) = cell.resolve_flat(start.pos.0);
            let (last, hi) = cell.resolve_flat(end.pos.0);
            let mut story = CellStory {
                cell: &mut cell,
                changed: false,
                splices: Vec::new(),
            };
            let (mapped, changed) = rewrite(
                &mut story,
                DocCaret {
                    block: first,
                    pos: lo,
                },
                DocCaret {
                    block: last,
                    pos: hi,
                },
                fold,
            );
            let flat = story.flat(mapped);
            let splices = std::mem::take(&mut story.splices);
            if changed {
                model.write_cell(
                    caret.block,
                    CellAddr::new(caret.row, caret.col),
                    cell,
                    CellAnchorWrite::ExactSplices(&splices),
                );
            }
            DocCaret {
                block: 0,
                pos: flat,
            }
        }
        _ => rewrite(&mut Body(model), start, end, fold).0,
    };
    fn address(
        model: &RichDocModel,
        original: ResolvedDocAddress,
        at: DocCaret,
    ) -> Option<DocAddress> {
        model.address_of(match original {
            ResolvedDocAddress::Region {
                region, affinity, ..
            } => ResolvedDocAddress::Region {
                region,
                paragraph: at.block,
                pos: at.pos,
                affinity,
            },
            ResolvedDocAddress::Cell {
                mut caret,
                affinity,
            } => {
                caret.pos = at.pos;
                ResolvedDocAddress::Cell { caret, affinity }
            }
            ResolvedDocAddress::Document { affinity, .. } => ResolvedDocAddress::Document {
                caret: at,
                affinity,
            },
            _ => return None,
        })
    }
    Some(if reverse {
        DocSelection::new(address(model, focus, start)?)
            .with_anchor(Some(address(model, anchor, mapped)?))
    } else {
        DocSelection::new(address(model, focus, mapped)?)
            .with_anchor(Some(address(model, anchor, start)?))
    })
}
