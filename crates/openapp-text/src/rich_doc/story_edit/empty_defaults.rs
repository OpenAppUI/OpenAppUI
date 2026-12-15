//! Durable empty insertion defaults over the existing paragraph-story carriers.
use super::*;
fn paragraph(
    story: &mut impl Storage,
    index: usize,
    edits: &[RunEdit],
) -> Result<bool, DocStyleError> {
    let text = story.text(index).ok_or(DocStyleError::InvalidSelection)?;
    if text.len() != BytePos(0) {
        return Err(DocStyleError::InvalidSelection);
    }
    let before = text.style_at(BytePos(0)).clone();
    let mut after = before.clone();
    let formatting = story.formatting(index);
    let props = story.props(index);
    for edit in edits {
        let absolute = match edit {
            RunEdit::Toggle(format) => RunEdit::Flag {
                format: *format,
                on: !format.get(&formatting.effective_run(props, &after)),
            },
            other => other.clone(),
        };
        // This operation authors durable insertion intent even before a named
        // binding exists. Explicit neutral values must survive later binding.
        absolute.apply_raw(&mut after, true);
    }
    if before.memo_eq(&after) {
        return Ok(false);
    }
    let changed = story.text_mut(index).map_current_styles(&|_| after.clone());
    if changed {
        story.touch(index);
    }
    Ok(changed)
}
pub(in crate::rich_doc) fn apply(
    model: &mut RichDocModel,
    address: DocAddress,
    edits: &[RunEdit],
) -> Result<bool, DocStyleError> {
    // Normalize the entire batch before any carrier/default sentinel is written.
    let edits = edits
        .iter()
        .map(RunEdit::normalized)
        .collect::<Option<Vec<_>>>()
        .ok_or(DocStyleError::InvalidDefinition)?;
    let (target, _) = super::formatting::endpoints(
        model,
        DocSelection {
            caret: address,
            anchor: None,
        },
    )
    .ok_or(DocStyleError::InvalidSelection)?;
    match target {
        ResolvedDocAddress::Document { caret, .. } => {
            paragraph(&mut Body(model), caret.block, &edits)
        }
        ResolvedDocAddress::Region {
            region,
            paragraph: index,
            ..
        } => paragraph(
            &mut regions::RegionStory::new(model, region).ok_or(DocStyleError::InvalidSelection)?,
            index,
            &edits,
        ),
        ResolvedDocAddress::Cell { caret, .. } => {
            if edits.iter().any(|edit| matches!(edit, RunEdit::Link(_))) {
                return Err(DocStyleError::InvalidSelection);
            }
            let mut cell = model
                .block(caret.block)
                .as_table()
                .ok_or(DocStyleError::InvalidSelection)?
                .cell_or_default(caret.row, caret.col);
            if cell.paras.is_empty() {
                cell.paras.push(CellParagraph::default());
            }
            let (index, _) = cell.resolve_flat(caret.pos.0);
            let changed = paragraph(
                &mut CellStory {
                    cell: &mut cell,
                    changed: false,
                    splices: Vec::new(),
                },
                index,
                &edits,
            )?;
            if changed
                && !model.write_cell(
                    caret.block,
                    CellAddr::new(caret.row, caret.col),
                    cell,
                    CellAnchorWrite::PreservePositions,
                )
            {
                return Err(DocStyleError::InvalidSelection);
            }
            Ok(changed)
        }
        ResolvedDocAddress::Atomic { .. } => Err(DocStyleError::InvalidSelection),
    }
}
