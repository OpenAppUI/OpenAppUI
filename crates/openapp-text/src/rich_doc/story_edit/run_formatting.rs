//! One native run rewrite over the existing body/cell story storage.
use super::*;
pub(in crate::rich_doc) struct RunRewrite {
    pub(in crate::rich_doc) edit: RunEdit,
    pub(in crate::rich_doc) scope: DocCharacterScope,
    pub(in crate::rich_doc) authored: bool,
}
impl RunRewrite {
    fn needs_change(
        &self,
        raw: &RichStyle,
        formatting: &ParagraphFormatting,
        props: ParagraphProps,
    ) -> bool {
        if matches!(self.edit, RunEdit::Inherit(_)) {
            return self.edit.differs(raw);
        }
        self.edit.field().map_or_else(
            || self.edit.differs(raw),
            |field| {
                self.edit.differs(&formatting.effective_run(props, raw))
                    || ((self.authored
                        || raw.named_style.is_some()
                        || formatting.named_style.is_some()
                        || (raw.link.is_some()
                            && matches!(
                                self.edit,
                                RunEdit::Flag {
                                    format: RunFormat::Underline,
                                    on: false
                                }
                            )))
                        && !raw.direct.contains(field))
            },
        )
    }
    fn apply_to(&self, raw: &mut RichStyle, paragraph_bound: bool) {
        self.edit.apply_raw(raw, paragraph_bound || self.authored);
    }
}
pub(in crate::rich_doc) fn rewrite(
    story: &mut impl Storage,
    start: DocCaret,
    end: DocCaret,
    op: &RunRewrite,
) -> bool {
    if story.len() == 0 {
        return false;
    }
    let Some(edit) = op.edit.normalized() else {
        return false;
    };
    let op = RunRewrite {
        edit,
        authored: op.authored,
        scope: op.scope,
    };
    let mut changed = false;
    for index in start.block..=end.block.min(story.len() - 1) {
        let (objects, runs, bound) = {
            let Some(text) = story.text(index) else {
                continue;
            };
            let lo = if index == start.block {
                start.pos
            } else {
                BytePos(0)
            };
            let hi = if index == end.block {
                end.pos
            } else {
                text.len()
            };
            if lo >= hi {
                continue;
            }
            let formatting = story.formatting(index);
            let props = story.props(index);
            let runs: Vec<_> = text
                .source_runs_in(lo..hi)
                .filter(|(_, raw)| op.needs_change(raw, formatting, props))
                .map(|(range, raw)| (range, raw.clone()))
                .collect();
            (
                if op.scope == DocCharacterScope::TextOnly {
                    crate::rich_doc::fields::ordinary_object_positions(text)
                } else {
                    Vec::new()
                },
                runs,
                formatting.named_style.is_some(),
            )
        };
        let mut touched = false;
        for (range, mut raw) in runs {
            op.apply_to(&mut raw, bound);
            for sub in text_subranges_excluding_objects(range.start, range.end, &objects) {
                story.text_mut(index).restyle_source(sub, raw.clone());
                touched = true;
            }
        }
        if touched {
            story.touch(index);
            changed = true;
        }
    }
    changed
}
pub(in crate::rich_doc) fn body(
    model: &mut RichDocModel,
    start: DocCaret,
    end: DocCaret,
    op: RunRewrite,
) {
    rewrite(&mut Body(model), start, end, &op);
}
pub(in crate::rich_doc) fn cell(
    model: &mut RichDocModel,
    table: usize,
    addr: CellAddr,
    lo: usize,
    hi: usize,
    op: RunRewrite,
) -> bool {
    let mut cell = match model.blocks.get(table).and_then(DocBlock::as_table) {
        Some(t) if addr.row < t.rows && addr.col < t.cols => t.cell_or_default(addr.row, addr.col),
        _ => return false,
    };
    if cell.paras.is_empty() {
        cell.paras.push(CellParagraph::default());
    }
    let len = cell.flat_len();
    let lo = lo.min(len);
    let hi = hi.min(len);
    if lo >= hi {
        return false;
    }
    let (first, lo) = cell.resolve_flat(lo);
    let (last, hi) = cell.resolve_flat(hi);
    let changed = rewrite(
        &mut CellStory {
            cell: &mut cell,
            changed: false,
            splices: Vec::new(),
        },
        DocCaret {
            block: first,
            pos: lo,
        },
        DocCaret {
            block: last,
            pos: hi,
        },
        &op,
    );
    if changed {
        let wrote = model.write_cell(table, addr, cell, CellAnchorWrite::PreservePositions);
        debug_assert!(wrote, "native live cell resolved before shared rewrite");
    }
    changed
}

/// Exact addressed entry to the SAME rewrite. Legacy wrappers retain their
/// existing clamp, normalization, authority and return contracts above.
pub(in crate::rich_doc) fn selection(
    model: &mut RichDocModel,
    selection: DocSelection,
    edit: RunEdit,
    authored: bool,
) -> Option<bool> {
    selection_in(
        model,
        selection,
        edit,
        authored,
        DocCharacterScope::TextOnly,
    )
}
pub(in crate::rich_doc) fn selection_in(
    model: &mut RichDocModel,
    selection: DocSelection,
    edit: RunEdit,
    authored: bool,
    scope: DocCharacterScope,
) -> Option<bool> {
    super::run_query::validate(model, selection)?;
    let edit = edit.normalized()?;
    let (focus, anchor) = super::formatting::endpoints(model, selection)?;
    let edit = match edit {
        RunEdit::Toggle(format) => RunEdit::Flag {
            format,
            on: !super::run_query::all_set_in(model, selection, format, scope)?,
        },
        other => other,
    };
    let op = RunRewrite {
        edit,
        authored,
        scope,
    };
    match (focus, anchor) {
        (
            ResolvedDocAddress::Region {
                region,
                paragraph,
                pos,
                ..
            },
            ResolvedDocAddress::Region {
                region: other,
                paragraph: fixed,
                pos: byte,
                ..
            },
        ) if region == other => {
            let (a, b) = (
                DocCaret {
                    block: paragraph,
                    pos,
                },
                DocCaret {
                    block: fixed,
                    pos: byte,
                },
            );
            let (start, end) = if a <= b { (a, b) } else { (b, a) };
            Some(rewrite(
                &mut regions::RegionStory::new(model, region)?,
                start,
                end,
                &op,
            ))
        }
        (ResolvedDocAddress::Cell { caret, .. }, ResolvedDocAddress::Cell { caret: fixed, .. }) => {
            Some(cell(
                model,
                caret.block,
                CellAddr::new(caret.row, caret.col),
                caret.pos.0.min(fixed.pos.0),
                caret.pos.0.max(fixed.pos.0),
                op,
            ))
        }
        (focus, anchor) => {
            let (a, b) = (focus.body_boundary()?, anchor.body_boundary()?);
            let (start, end) = if a <= b { (a, b) } else { (b, a) };
            Some(rewrite(&mut Body(model), start, end, &op))
        }
    }
}
