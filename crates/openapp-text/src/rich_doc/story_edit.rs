//! One paragraph-story algorithm over the existing body and cell carriers.
use super::*;
use openapp_geo::MemoEq as _;
pub(super) mod empty_defaults;
pub(super) mod formatting;
pub(super) mod run_formatting;
pub(super) mod run_query;
pub(super) mod transform;

pub(super) trait Storage {
    fn len(&self) -> usize;
    fn clamp(&self, caret: DocCaret) -> DocCaret;
    fn remove_atomic(&mut self, index: usize) {
        self.drain(index..index + 1);
    }
    fn text(&self, index: usize) -> Option<&StyledString>;
    fn text_mut(&mut self, index: usize) -> &mut StyledString;
    fn insertion_mode(&self, _at: DocCaret) -> BoundaryInsertionStyle {
        BoundaryInsertionStyle::Active
    }
    fn props(&self, index: usize) -> ParagraphProps;
    fn set_props(&mut self, index: usize, props: ParagraphProps);
    // Only body paragraphs can introduce whole physical-page counters.
    fn set_page_counter(&mut self, _index: usize, _counter: DocPageCounter) {}
    fn formatting(&self, index: usize) -> &ParagraphFormatting;
    fn set_formatting(&mut self, index: usize, formatting: ParagraphFormatting);
    fn insert(&mut self, index: usize, text: StyledString, props: ParagraphProps);
    fn drain(&mut self, range: Range<usize>);
    fn touch(&mut self, index: usize);
    fn ensure_paragraph(&mut self, index: usize);
    type DeleteAnchors;
    fn anchor_splice(&mut self, index: usize, removed: Range<BytePos>, inserted_bytes: usize);
    fn anchor_split(&mut self, left: usize, right: usize, at: BytePos);
    fn anchor_merge(&mut self, left: usize, right: usize, old_left_len: BytePos);
    fn anchor_prepare_delete(&mut self, start: DocCaret, end: DocCaret) -> Self::DeleteAnchors;
    fn anchor_finish_delete(&mut self, removed: Self::DeleteAnchors, at: DocCaret);
}

pub(super) struct Body<'a>(pub &'a mut RichDocModel);
impl Storage for Body<'_> {
    fn len(&self) -> usize {
        self.0.blocks.len()
    }
    fn clamp(&self, caret: DocCaret) -> DocCaret {
        self.0.clamp(caret)
    }
    fn remove_atomic(&mut self, index: usize) {
        self.0
            .transform_anchors(AnchorChange::RemoveBlock(self.0.blocks[index].id()));
        self.0.blocks.remove(index);
        self.0.version += 1;
    }
    fn text(&self, index: usize) -> Option<&StyledString> {
        self.0.blocks.get(index)?.as_paragraph().map(|p| &*p.text)
    }
    fn text_mut(&mut self, index: usize) -> &mut StyledString {
        self.0.para_mut(index).text.edit()
    }
    fn props(&self, index: usize) -> ParagraphProps {
        self.0.paragraph(index).props
    }
    fn set_props(&mut self, index: usize, props: ParagraphProps) {
        self.0.para_mut(index).props = props;
    }
    fn set_page_counter(&mut self, index: usize, counter: DocPageCounter) {
        let block = self.0.blocks[index].id();
        if self
            .0
            .page_numbering
            .restarts
            .iter()
            .any(|r| r.block == block && r.counter == counter)
        {
            return;
        }
        self.0.page_numbering.restarts.retain(|r| r.block != block);
        self.0
            .page_numbering
            .restarts
            .push(DocPageNumberRestart { block, counter });
        self.0.version += 1;
    }
    fn formatting(&self, index: usize) -> &ParagraphFormatting {
        &self.0.paragraph(index).formatting
    }
    fn set_formatting(&mut self, index: usize, formatting: ParagraphFormatting) {
        self.0.para_mut(index).formatting = formatting;
    }
    fn insert(&mut self, index: usize, text: StyledString, props: ParagraphProps) {
        let p = self.0.mint_paragraph_with(text, props);
        self.0.blocks.insert(index, DocBlock::Paragraph(p));
    }
    fn drain(&mut self, range: Range<usize>) {
        if !range.is_empty() {
            self.0.blocks.drain(range);
        }
    }
    fn touch(&mut self, index: usize) {
        self.0.touch(index);
    }
    fn ensure_paragraph(&mut self, index: usize) {
        if !self.0.blocks.iter().any(|b| b.as_paragraph().is_some()) {
            self.insert(
                index.min(self.len()),
                StyledString::new(),
                ParagraphProps::default(),
            );
        }
    }
    type DeleteAnchors = Vec<BlockId>;
    fn anchor_splice(&mut self, index: usize, removed: Range<BytePos>, inserted_bytes: usize) {
        self.0.transform_anchors(AnchorChange::Splice {
            owner: AnchorTextOwner::Body(self.0.blocks[index].id()),
            removed,
            inserted_bytes,
        });
    }
    fn anchor_split(&mut self, left: usize, right: usize, at: BytePos) {
        self.0.transform_anchors(AnchorChange::SplitParagraph {
            left: self.0.blocks[left].id(),
            right: self.0.blocks[right].id(),
            at,
        });
    }
    fn anchor_merge(&mut self, left: usize, right: usize, old_left_len: BytePos) {
        self.0.transform_anchors(AnchorChange::MergeParagraph {
            left: self.0.blocks[left].id(),
            right: self.0.blocks[right].id(),
            old_left_len,
        });
    }
    fn anchor_prepare_delete(&mut self, start: DocCaret, end: DocCaret) -> Vec<BlockId> {
        self.0
            .prepare_paragraph_anchor_delete(ParagraphAnchorStory::Body, start, end)
    }
    fn anchor_finish_delete(&mut self, removed: Vec<BlockId>, at: DocCaret) {
        self.0
            .finish_paragraph_anchor_delete(ParagraphAnchorStory::Body, removed, at);
    }
}

struct CellStory<'a> {
    cell: &'a mut StyledParagraphCell,
    changed: bool,
    splices: Vec<CellAnchorSplice>,
}
impl CellStory<'_> {
    fn flat(&self, caret: DocCaret) -> BytePos {
        BytePos(
            self.cell
                .paras
                .iter()
                .take(caret.block)
                .map(|p| p.text.len().0 + 1)
                .sum::<usize>()
                + caret.pos.0,
        )
    }
}
impl Storage for CellStory<'_> {
    fn len(&self) -> usize {
        self.cell.paras.len()
    }
    fn clamp(&self, caret: DocCaret) -> DocCaret {
        caret
    }
    fn text(&self, index: usize) -> Option<&StyledString> {
        self.cell.paras.get(index).map(|p| &p.text)
    }
    fn text_mut(&mut self, index: usize) -> &mut StyledString {
        &mut self.cell.paras[index].text
    }
    fn props(&self, index: usize) -> ParagraphProps {
        self.cell.paras[index].props
    }
    fn set_props(&mut self, index: usize, props: ParagraphProps) {
        self.cell.paras[index].props = props;
    }
    fn formatting(&self, index: usize) -> &ParagraphFormatting {
        &self.cell.paras[index].formatting
    }
    fn set_formatting(&mut self, index: usize, formatting: ParagraphFormatting) {
        self.cell.paras[index].formatting = formatting;
    }
    fn insert(&mut self, index: usize, text: StyledString, props: ParagraphProps) {
        self.cell.paras.insert(
            index,
            CellParagraph {
                formatting: Default::default(),
                text,
                props,
            },
        );
    }
    fn drain(&mut self, range: Range<usize>) {
        self.cell.paras.drain(range);
        self.changed = true;
    }
    fn touch(&mut self, _: usize) {
        self.changed = true;
    }
    fn ensure_paragraph(&mut self, _: usize) {
        if self.cell.paras.is_empty() {
            self.cell.paras.push(CellParagraph::default());
        }
    }
    type DeleteAnchors = ();
    fn anchor_splice(&mut self, index: usize, removed: Range<BytePos>, inserted_bytes: usize) {
        if removed.is_empty() && inserted_bytes == 0 {
            return;
        }
        let start = self.flat(DocCaret {
            block: index,
            pos: removed.start,
        });
        let end = self.flat(DocCaret {
            block: index,
            pos: removed.end,
        });
        self.splices.push(CellAnchorSplice {
            removed: start..end,
            inserted_bytes,
        });
    }
    fn anchor_split(&mut self, left: usize, _: usize, at: BytePos) {
        self.anchor_splice(left, at..at, 1);
    }
    fn anchor_merge(&mut self, left: usize, _: usize, old_left_len: BytePos) {
        let byte = self.flat(DocCaret {
            block: left,
            pos: old_left_len,
        });
        self.splices.push(CellAnchorSplice {
            removed: byte..BytePos(byte.0 + 1),
            inserted_bytes: 0,
        });
    }
    fn anchor_prepare_delete(&mut self, start: DocCaret, end: DocCaret) {
        self.splices.push(CellAnchorSplice {
            removed: self.flat(start)..self.flat(end),
            inserted_bytes: 0,
        });
    }
    fn anchor_finish_delete(&mut self, _: (), _: DocCaret) {}
}

// Copy text runs and object entries together; StyledString run iteration alone
// does not carry the payload table. Both split and merge use this one transfer.
fn fragment(source: &StyledString, range: Range<BytePos>) -> StyledString {
    source.source_fragment(range)
}
fn append(target: &mut StyledString, source: &StyledString) {
    target.append_source(source);
}

pub(super) fn region_insertion_mode(
    text: Option<&StyledString>,
    pos: BytePos,
    mode: BoundaryInsertionStyle,
) -> BoundaryInsertionStyle {
    if pos == BytePos(0)
        && matches!(mode, BoundaryInsertionStyle::Active)
        && text.is_some_and(|text| !text.as_str().is_empty())
    {
        BoundaryInsertionStyle::RightRun
    } else {
        mode
    }
}

pub(super) fn insert(s: &mut impl Storage, at: DocCaret, text: &str) -> DocCaret {
    s.anchor_splice(at.block, at.pos..at.pos, text.len());
    let mode = s.insertion_mode(at);
    let text_model = s.text_mut(at.block);
    let style = text_model.boundary_insertion_style(at.pos, mode);
    let end = text_model.replace_styled(at.pos..at.pos, text, style);
    s.touch(at.block);
    DocCaret { pos: end, ..at }
}

pub(super) fn split(s: &mut impl Storage, at: DocCaret) -> DocCaret {
    let end = s.text(at.block).expect("paragraph split").len();
    let tail = fragment(s.text(at.block).expect("paragraph split"), at.pos..end);
    let mut props = s.props(at.block);
    props.list_start = None;
    s.text_mut(at.block)
        .replace(at.pos..end, "")
        .expect("clamped split");
    let mut formatting = s.formatting(at.block).clone();
    // End/empty Enter adopts the captured native successor. A middle split
    // retains source paragraph formatting on both actual text halves.
    if at.pos == end {
        if let Some(next) = formatting
            .named_style
            .as_ref()
            .and_then(|binding| binding.successor())
        {
            props = ParagraphProps::default();
            formatting = ParagraphFormatting {
                named_style: Some(next),
                ..Default::default()
            };
        }
    }
    s.insert(at.block + 1, tail, props);
    s.set_formatting(at.block + 1, formatting);
    s.anchor_split(at.block, at.block + 1, at.pos);
    s.touch(at.block);
    s.touch(at.block + 1);
    DocCaret {
        block: at.block + 1,
        pos: BytePos(0),
    }
}

pub(super) fn merge(s: &mut impl Storage, index: usize) -> DocCaret {
    merge_inner(s, index, true)
}
fn merge_inner(s: &mut impl Storage, index: usize, anchors: bool) -> DocCaret {
    let text = s.text(index).expect("merge absorbs a paragraph").clone();
    let props = s.props(index);
    let before = index - 1;
    let join = s
        .text(before)
        .expect("merge destination is a paragraph")
        .len();
    if anchors {
        s.anchor_merge(before, index, join);
    }
    if join.0 == 0 {
        let formatting = s.formatting(index).clone();
        s.set_props(before, props);
        s.set_formatting(before, formatting);
    }
    append(s.text_mut(before), &text);
    s.drain(index..index + 1);
    s.touch(before);
    DocCaret {
        block: before,
        pos: join,
    }
}

pub(super) fn backward(s: &mut impl Storage, at: DocCaret) -> DocCaret {
    if at.pos.0 > 0 {
        let prev = s
            .text(at.block)
            .expect("paragraph caret")
            .prev_boundary(at.pos);
        s.anchor_splice(at.block, prev..at.pos, 0);
        s.text_mut(at.block)
            .replace(prev..at.pos, "")
            .expect("clamped backward delete");
        s.touch(at.block);
        DocCaret { pos: prev, ..at }
    } else if at.block == 0 {
        at
    } else if s.text(at.block - 1).is_none() {
        s.remove_atomic(at.block - 1);
        s.touch(at.block - 1);
        DocCaret {
            block: at.block - 1,
            ..at
        }
    } else {
        merge(s, at.block)
    }
}

pub(super) fn forward(s: &mut impl Storage, at: DocCaret) -> DocCaret {
    let text = s.text(at.block).expect("paragraph caret");
    if at.pos < text.len() {
        let next = text.next_boundary(at.pos);
        s.anchor_splice(at.block, at.pos..next, 0);
        s.text_mut(at.block)
            .replace(at.pos..next, "")
            .expect("clamped forward delete");
        s.touch(at.block);
        at
    } else if at.block + 1 == s.len() {
        at
    } else if s.text(at.block + 1).is_none() {
        s.remove_atomic(at.block + 1);
        s.touch(at.block);
        at
    } else {
        merge(s, at.block + 1)
    }
}

pub(super) fn delete_range(s: &mut impl Storage, start: DocCaret, end: DocCaret) -> DocCaret {
    if start == end {
        return start;
    }
    let removed_anchors = s.anchor_prepare_delete(start, end);
    let head = s.text(start.block).is_some();
    let tail = s.text(end.block).is_some();
    if start.block == end.block {
        s.text_mut(start.block)
            .replace_source_styled(start.pos..end.pos, "", RichStyle::plain());
        s.touch(start.block);
        s.anchor_finish_delete(removed_anchors, start);
        return start;
    }
    if head {
        let text = s.text_mut(start.block);
        text.replace_source_styled(start.pos..text.len(), "", RichStyle::plain());
    }
    if tail {
        s.text_mut(end.block)
            .replace_source_styled(BytePos(0)..end.pos, "", RichStyle::plain());
    }
    s.drain(start.block + usize::from(head)..end.block);
    s.ensure_paragraph(start.block);
    let index = start.block.min(s.len() - 1);
    s.touch(index);
    if head && tail {
        merge_inner(s, start.block + 1, false);
    }
    let at = DocCaret {
        block: index,
        pos: if head { start.pos } else { BytePos(0) },
    };
    s.anchor_finish_delete(removed_anchors, at);
    at
}

#[derive(Clone, Copy)]
enum Action<'a> {
    Text(DocTextEdit<'a>),
    Plain(&'a str),
    Paste(&'a DocClipSlice),
    AutoList,
}

fn apply(
    s: &mut impl Storage,
    caret: DocCaret,
    anchor: Option<DocCaret>,
    action: Action<'_>,
) -> DocCaret {
    let selected = anchor.is_some_and(|a| a != caret);
    // Words written over a selection look like the first character they replace.
    let inserted = match action {
        Action::Plain(text) | Action::Text(DocTextEdit::Insert(text)) => Some(text),
        _ => None,
    };
    let receiving = anchor
        .filter(|a| inserted.is_some() && *a != caret)
        .map(|a| a.min(caret))
        .and_then(|start| {
            let text = s.text(start.block)?;
            (start.pos < text.len())
                .then(|| text.boundary_insertion_style(start.pos, BoundaryInsertionStyle::RightRun))
        });
    let mut at = if let Some(a) = anchor.filter(|a| *a != caret) {
        delete_range(s, a.min(caret), a.max(caret))
    } else {
        caret
    };
    at = s.clamp(at);
    if let Some(text) = inserted {
        for (index, part) in text.split('\n').enumerate() {
            if index != 0 {
                at = split(s, at);
            }
            if !part.is_empty() {
                at = if let Some(style) = &receiving {
                    insert_styled(s, at, part, style)
                } else {
                    insert(s, at, part)
                };
            }
        }
        return at;
    }
    let edit = match action {
        Action::Text(edit) => edit,
        Action::Plain(_) => return at,
        Action::Paste(slice) => return insert_clip(s, at, slice),
        Action::AutoList => return convert_list(s, at),
    };
    match edit {
        DocTextEdit::Insert(_) => at,
        DocTextEdit::Split => split(s, at),
        DocTextEdit::DeleteBackward if !selected => backward(s, at),
        DocTextEdit::DeleteForward if !selected => forward(s, at),
        DocTextEdit::DeleteBackward | DocTextEdit::DeleteForward => at,
    }
}

pub(super) fn edit(
    model: &mut RichDocModel,
    selection: DocSelection,
    edit: DocTextEdit<'_>,
) -> Option<DocSelection> {
    apply_edit(model, selection, Action::Text(edit))
}

pub(super) fn paste_plain(
    model: &mut RichDocModel,
    selection: DocSelection,
    text: &str,
) -> Option<DocSelection> {
    apply_edit(model, selection, Action::Plain(text))
}

pub(super) fn paste(
    model: &mut RichDocModel,
    selection: DocSelection,
    slice: &DocClipSlice,
) -> Option<DocSelection> {
    if matches!(selection.caret, DocAddress::Region { .. }) && slice.has_notes() {
        return None;
    }
    apply_edit(model, selection, Action::Paste(slice))
}

/// Body text over a normalized range, which may begin or end at a structural
/// block.
pub(super) fn write_over(
    model: &mut RichDocModel,
    start: DocCaret,
    end: DocCaret,
    text: &str,
) -> DocCaret {
    apply(&mut Body(model), end, Some(start), Action::Plain(text))
}

fn apply_body(
    model: &mut RichDocModel,
    caret: DocCaret,
    anchor: Option<DocCaret>,
    action: Action<'_>,
) -> DocCaret {
    if let Action::Paste(slice) = action {
        if slice.has_atomic_blocks() || slice.has_breaks() {
            let at = anchor
                .filter(|a| *a != caret)
                .map_or(caret, |a| model.delete_range(a, caret));
            return model.insert_slice_prepared(at, slice);
        }
    }
    apply(&mut Body(model), caret, anchor, action)
}

fn apply_edit(
    model: &mut RichDocModel,
    selection: DocSelection,
    edit: Action<'_>,
) -> Option<DocSelection> {
    let focus = model.resolve_address(selection.caret)?;
    let anchor = match selection.anchor {
        Some(a) => Some(model.resolve_address(a)?),
        None => None,
    };
    // One native target preflight for ordinary edits and imported pastes.
    // Definitions are planned only after this exact story/topology check.
    match focus {
        ResolvedDocAddress::Region { region, .. } => {
            if matches!(edit,Action::Paste(slice)if slice.has_atomic_blocks()||slice.has_breaks()||slice.has_sections())
            {
                return None;
            }
            if anchor.is_some_and(
                |a| !matches!(a,ResolvedDocAddress::Region{region:other,..}if region==other),
            ) {
                return None;
            }
        }
        ResolvedDocAddress::Cell { caret, .. } => {
            if matches!(edit,Action::Paste(slice)if slice.has_atomic_blocks()||slice.has_breaks()||slice.has_sections())
            {
                return None;
            }
            if anchor.is_some_and(|a| {
                !matches!(a,ResolvedDocAddress::Cell{caret:a,..}
                if (a.block,a.row,a.col)==(caret.block,caret.row,caret.col))
            }) {
                return None;
            }
        }
        ResolvedDocAddress::Document { .. } => {
            if anchor.is_some_and(|a| a.body_boundary().is_none()) {
                return None;
            }
        }
        ResolvedDocAddress::Atomic { .. } => {
            let a = anchor?.body_boundary()?;
            if Some(a) == focus.body_boundary() {
                return None;
            }
        }
    }
    let mut adoption = matches!(edit, Action::Paste(_))
        .then(|| named_styles::StyleAdoption::new(&model.styles, &model.lists));
    let mut clipboard_origin = if matches!(edit, Action::Paste(_)) {
        model.clip_origin(selection)
    } else {
        None
    };
    let prepared = if let Action::Paste(slice) = edit {
        let mut prepared = slice.clone();
        adoption
            .as_mut()
            .expect("native paste plan")
            .clip(&mut prepared);
        // A capture equal to the actual receiving paragraph is redundant, not
        // another authored run axis. Reuse the existing canonical clip boundary;
        // foreign and historical values remain explicit when they differ.
        if !slice.restore_paragraphs
            && !slice.has_atomic_blocks()
            && !slice.has_breaks()
            && !slice.has_sections()
        {
            let receiving = clipboard_origin
                .and_then(|origin| {
                    origin
                        .story
                        .address(model, origin.start, Affinity::Downstream)
                })
                .and_then(|address| model.format_at(address))
                .map(|sample| {
                    sample
                        .paragraph_formatting()
                        .document_defaults
                        .clone()
                        .unwrap_or_else(|| model.capture_defaults_context())
                });
            if let Some(receiving) = receiving {
                for (_, _, raw) in &mut prepared.runs {
                    if raw.default_context.as_ref() == Some(&receiving) {
                        raw.default_context = None;
                    }
                }
            }
        }
        Some(prepared)
    } else {
        None
    };
    let edit = prepared.as_ref().map_or(edit, Action::Paste);
    let before = model.version;
    let target = match focus {
        ResolvedDocAddress::Region {
            region,
            paragraph,
            pos,
            affinity,
        } => {
            if matches!(edit, Action::Paste(slice) if slice.has_atomic_blocks() || slice.has_breaks())
            {
                return None;
            }
            let anchor = match anchor {
                Some(ResolvedDocAddress::Region {
                    region: other,
                    paragraph,
                    pos,
                    ..
                }) if other == region => Some(DocCaret {
                    block: paragraph,
                    pos,
                }),
                Some(_) => return None,
                None => None,
            };
            let after = apply(
                &mut regions::RegionStory::new(model, region)?,
                DocCaret {
                    block: paragraph,
                    pos,
                },
                anchor,
                edit,
            );
            ResolvedDocAddress::Region {
                region,
                paragraph: after.block,
                pos: after.pos,
                affinity,
            }
        }
        ResolvedDocAddress::Document { caret, affinity } => {
            let mut caret = caret;
            let mut anchor =
                anchor.map(|target| target.body_boundary().expect("validated body endpoint"));
            if let Action::Paste(slice) = edit
                && slice
                    .sections
                    .first()
                    .is_some_and(|section| section.offset == 0)
            {
                if let Some(fixed) = anchor.take().filter(|fixed| *fixed != caret) {
                    caret = model.delete_range(fixed, caret);
                }
                if caret.pos != BytePos(0) {
                    caret = model.split_paragraph(caret);
                }
                let at = model
                    .address_of(ResolvedDocAddress::Document {
                        caret,
                        affinity: Affinity::Downstream,
                    })
                    .expect("exact native receiving source");
                clipboard_origin = model.clip_origin(DocSelection {
                    caret: at,
                    anchor: None,
                });
            }
            let caret = apply_body(model, caret, anchor, edit);
            let caret = model.clamp(caret);
            ResolvedDocAddress::Document { caret, affinity }
        }
        ResolvedDocAddress::Cell { caret, affinity } => {
            let anchor_byte = anchor.map(|target| match target {
                ResolvedDocAddress::Cell { caret, .. } => caret.pos.0,
                _ => unreachable!("validated same-cell endpoint"),
            });
            let mut cell = model
                .block(caret.block)
                .as_table()?
                .cell_or_default(caret.row, caret.col);
            // An empty sparse cell is a virtual empty paragraph. A no-op delete
            // never materializes that paragraph or bumps the table revision.
            let empty_noop = cell.paras.is_empty()
                && match edit {
                    Action::Text(
                        DocTextEdit::DeleteBackward
                        | DocTextEdit::DeleteForward
                        | DocTextEdit::Insert(""),
                    )
                    | Action::Plain("") => true,
                    Action::Paste(slice) => slice.text.is_empty(),
                    _ => false,
                };
            let offset = if empty_noop {
                0
            } else {
                let mut storage = CellStory {
                    cell: &mut cell,
                    changed: false,
                    splices: Vec::new(),
                };
                storage.ensure_paragraph(0);
                let (block, pos) = storage.cell.resolve_flat(caret.pos.0);
                let anchor = anchor_byte.map(|a| {
                    let (block, pos) = storage.cell.resolve_flat(a);
                    DocCaret { block, pos }
                });
                let after = apply(&mut storage, DocCaret { block, pos }, anchor, edit);
                let offset = storage
                    .cell
                    .paras
                    .iter()
                    .take(after.block)
                    .map(|p| p.text.len().0 + 1)
                    .sum::<usize>()
                    + after.pos.0;
                if storage.changed {
                    let splices = std::mem::take(&mut storage.splices);
                    let wrote = model.write_cell(
                        caret.block,
                        CellAddr::new(caret.row, caret.col),
                        cell,
                        CellAnchorWrite::ExactSplices(&splices),
                    );
                    debug_assert!(wrote, "validated cell story");
                }
                offset
            };
            ResolvedDocAddress::Cell {
                caret: CellCaret {
                    pos: BytePos(offset),
                    ..caret
                },
                affinity,
            }
        }
        ResolvedDocAddress::Atomic { block, affinity } => {
            let anchor = anchor
                .and_then(ResolvedDocAddress::body_boundary)
                .expect("validated atomic anchor");
            let caret = ResolvedDocAddress::Atomic { block, affinity }
                .body_boundary()
                .expect("native atomic boundary");
            let caret = apply_body(model, caret, Some(anchor), edit);
            ResolvedDocAddress::Document { caret, affinity }
        }
    };
    let result = model.address_of(target).map(|caret| DocSelection {
        caret,
        anchor: None,
    });
    if model.version != before {
        if let Some(adoption) = adoption {
            adoption.commit(model);
        }
        if let (Action::Paste(slice), Some(origin)) = (edit, clipboard_origin) {
            model.adopt_clip_anchors(slice, origin);
        }
    }
    result
}

/// Ordinary rich paragraph insertion is shared by both storage carriers.
/// Body structural payloads remain whole through the existing body splice.
pub(super) fn apply_clip_paragraph(
    s: &mut impl Storage,
    at: DocCaret,
    slice: &DocClipSlice,
    offset: usize,
) {
    if !slice.restore_paragraphs || at.pos != BytePos(0) || s.text(at.block).is_none() {
        return;
    }
    if let Some((_, counter)) = slice.page_counters.iter().find(|(byte, _)| *byte == offset) {
        s.set_page_counter(at.block, *counter);
    }
    if let Some((_, props, formatting)) =
        slice.paragraphs.iter().find(|(byte, _, _)| *byte == offset)
    {
        if s.props(at.block) != *props || s.formatting(at.block) != formatting {
            s.set_props(at.block, *props);
            s.set_formatting(at.block, formatting.clone());
            s.touch(at.block);
        }
    }
}
pub(super) fn insert_clip(
    s: &mut impl Storage,
    mut at: DocCaret,
    slice: &DocClipSlice,
) -> DocCaret {
    apply_clip_paragraph(s, at, slice, 0);
    let mut objects = slice.objects.iter().peekable();
    let mut pending = String::new();
    let mut style = RichStyle::plain();
    fn flush(s: &mut impl Storage, at: &mut DocCaret, pending: &mut String, style: &RichStyle) {
        if !pending.is_empty() {
            s.anchor_splice(at.block, at.pos..at.pos, pending.len());
            at.pos = s
                .text_mut(at.block)
                .insert_source_styled(at.pos, pending, style.clone());
            s.touch(at.block);
            pending.clear();
        }
    }
    for (offset, ch) in slice.text.char_indices() {
        if ch == '\n' {
            flush(s, &mut at, &mut pending, &style);
            at = split(s, at);
            apply_clip_paragraph(s, at, slice, offset + 1);
        } else if ch == OBJECT_REPLACEMENT
            && objects.peek().is_some_and(|(byte, _)| *byte == offset)
        {
            flush(s, &mut at, &mut pending, &style);
            let (_, payload) = objects.next().expect("published object payload");
            s.anchor_splice(at.block, at.pos..at.pos, OBJECT_REPLACEMENT.len_utf8());
            s.text_mut(at.block)
                .insert_object(at.pos, Rc::clone(payload));
            at.pos.0 += OBJECT_REPLACEMENT.len_utf8();
            s.touch(at.block);
        } else {
            let next_style = slice_style_at(&slice.runs, offset);
            if next_style != style {
                flush(s, &mut at, &mut pending, &style);
                style = next_style;
            }
            pending.push(ch);
        }
    }
    flush(s, &mut at, &mut pending, &style);
    at
}

pub(super) fn insert_styled(
    s: &mut impl Storage,
    at: DocCaret,
    text: &str,
    style: &RichStyle,
) -> DocCaret {
    s.anchor_splice(at.block, at.pos..at.pos, text.len());
    let pos = s
        .text_mut(at.block)
        .insert_source_styled(at.pos, text, style.clone());
    s.touch(at.block);
    DocCaret { pos, ..at }
}

/// Capture runs and object payloads once for either paragraph carrier.
pub(super) type ClipObjectVisitor<'a> =
    dyn FnMut(usize, DocAddress, crate::ObjectId, &Rc<dyn Any>) + 'a;

// SAME flat whole-table object walk for original copy attribution and
// immutable-carrier fallback. Sparse cell separators and UTF8 paragraph
// prefixes are source bytes; no page/field values or identities are computed.
pub(super) fn visit_table_clip_objects(
    table: &DocTable,
    base: usize,
    mut visit: impl FnMut(usize, DocAddress, crate::ObjectId, &Rc<dyn Any>),
) {
    let mut cells = table.grid.occupied_cells();
    cells.sort_by_key(|(at, _)| (at.row, at.col));
    let mut occupied_bytes = 0usize;
    for (at, cell) in cells {
        let ordinal = (at.row as usize)
            .checked_mul(table.cols() as usize)
            .and_then(|row| row.checked_add(at.col as usize));
        if let (Some(ordinal), Some(row), Some(col)) =
            (ordinal, table.row_id(at.row), table.col_id(at.col))
        {
            let mut flat = 0;
            for paragraph in &cell.paras {
                for (object, pos, payload) in paragraph.text.objects() {
                    visit(
                        base + ordinal + occupied_bytes + flat + pos.0,
                        DocAddress::Cell {
                            table: table.id(),
                            row,
                            col,
                            pos: BytePos(flat + pos.0),
                            affinity: Affinity::Downstream,
                        },
                        object,
                        &payload,
                    );
                }
                flat += paragraph.text.as_str().len() + 1;
            }
        }
        occupied_bytes += cell.flat_len();
    }
}

pub(super) fn append_clip_region_with_objects(
    source: &StyledString,
    from: BytePos,
    to: BytePos,
    text: &mut String,
    objects: &mut Vec<(usize, Rc<dyn Any>)>,
    runs: &mut Vec<(usize, usize, RichStyle)>,
    mut visit: impl FnMut(crate::ObjectId, BytePos, usize, &Rc<dyn Any>),
) {
    let base = text.len();
    for (id, pos, payload) in source.objects() {
        if pos >= from && pos < to {
            let output = base + pos.0 - from.0;
            visit(id, pos, output, &payload);
            objects.push((output, payload));
        }
    }
    for (range, style) in source.source_runs_in(from..to) {
        let (lo, hi) = (range.start.0.max(from.0), range.end.0.min(to.0));
        if lo < hi {
            runs.push((base + lo - from.0, base + hi - from.0, style.clone()));
        }
    }
    text.push_str(&source.text_slice(from..to));
}

fn copy_paragraphs<'a>(
    model: &RichDocModel,
    first: DocCaret,
    last: DocCaret,
    paragraph: impl Fn(usize) -> Option<&'a StyledString>,
    formatting: impl Fn(usize) -> (ParagraphProps, ParagraphFormatting),
    address: impl Fn(usize, BytePos) -> DocAddress,
    mut visit: Option<&mut ClipObjectVisitor<'_>>,
) -> Option<DocClipSlice> {
    let mut slice = DocClipSlice {
        notes: Vec::new(),
        sections: Vec::new(),
        section_regions: Vec::new(),
        anchors: Vec::new(),
        list_definitions: Vec::new(),
        text: String::new(),
        objects: Vec::new(),
        runs: Vec::new(),
        atomics: Vec::new(),
        breaks: Vec::new(),
        paragraphs: Vec::new(),
        page_counters: Vec::new(),
        restore_paragraphs: false,
    };
    for index in first.block..=last.block {
        if index > first.block {
            slice.text.push('\n');
        }
        let text = paragraph(index)?;
        let (props, format) = formatting(index);
        let format = model.portable_paragraph_formatting(format);
        if (index != first.block || first.pos == BytePos(0))
            && (index != last.block || last.pos == text.len())
        {
            slice
                .paragraphs
                .push((slice.text.len(), props, format.clone()));
        }
        let first_run = slice.runs.len();
        append_clip_region_with_objects(
            text,
            if index == first.block {
                first.pos
            } else {
                BytePos(0)
            },
            if index == last.block {
                last.pos
            } else {
                text.len()
            },
            &mut slice.text,
            &mut slice.objects,
            &mut slice.runs,
            |id, pos, output, payload| {
                if let Some(observer) = visit.as_mut() {
                    observer(output, address(index, pos), id, payload);
                }
            },
        );
        let context = format
            .document_defaults
            .as_ref()
            .expect("portable paragraph context");
        for (_, _, raw) in &mut slice.runs[first_run..] {
            model.capture_run_default_context(raw, context);
        }
    }
    Some(slice)
}

pub(super) fn copy(model: &RichDocModel, selection: DocSelection) -> Option<DocClipSlice> {
    copy_attributed(model, selection, None)
}
/// Same exact native copy dispatch with an optional PRIVATE pure source visitor.
/// The native rich clipboard carrier is unchanged. No app callback runs here.
pub(super) fn copy_attributed(
    model: &RichDocModel,
    selection: DocSelection,
    visit: Option<&mut ClipObjectVisitor<'_>>,
) -> Option<DocClipSlice> {
    let focus = model.resolve_address(selection.caret)?;
    let anchor = model.resolve_address(selection.anchor?)?;
    let mut slice = match (focus, anchor) {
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
            if a == b {
                return None;
            }
            let source = model.region(region)?;
            copy_paragraphs(
                model,
                a.min(b),
                a.max(b),
                |i| source.paragraphs().get(i).map(|p| p.text()),
                |i| {
                    (
                        source.paragraphs()[i].props(),
                        source.paragraphs()[i].formatting().clone(),
                    )
                },
                |i, pos| DocAddress::Region {
                    region,
                    block: source.paragraphs()[i].id(),
                    pos,
                    affinity: Affinity::Downstream,
                },
                visit,
            )
        }
        (ResolvedDocAddress::Cell { caret, .. }, ResolvedDocAddress::Cell { caret: fixed, .. }) => {
            if (caret.block, caret.row, caret.col) != (fixed.block, fixed.row, fixed.col)
                || caret.pos == fixed.pos
            {
                return None;
            }
            let table = model.block(caret.block).as_table()?;
            let (row, col) = (table.row_id(caret.row)?, table.col_id(caret.col)?);
            let cell = table.cell_or_default(caret.row, caret.col);
            let ((first, from), (last, to)) = (
                cell.resolve_flat(caret.pos.0.min(fixed.pos.0)),
                cell.resolve_flat(caret.pos.0.max(fixed.pos.0)),
            );
            let mut flat = Vec::with_capacity(cell.paras.len());
            let mut byte = 0;
            for paragraph in &cell.paras {
                flat.push(byte);
                byte += paragraph.text.as_str().len() + 1;
            }
            copy_paragraphs(
                model,
                DocCaret {
                    block: first,
                    pos: from,
                },
                DocCaret {
                    block: last,
                    pos: to,
                },
                |i| cell.paras.get(i).map(|p| &p.text),
                |i| (cell.paras[i].props, cell.paras[i].formatting.clone()),
                |i, pos| DocAddress::Cell {
                    table: table.id(),
                    row,
                    col,
                    pos: BytePos(flat[i] + pos.0),
                    affinity: Affinity::Downstream,
                },
                visit,
            )
        }
        (focus, anchor) => {
            let (a, b) = (focus.body_boundary()?, anchor.body_boundary()?);
            (a != b).then(|| model.slice_in_range_attributed(a, b, visit))
        }
    }?;
    slice.list_definitions = model.lists.snapshot();
    model.capture_clip_anchors(selection, &mut slice);
    model.capture_clip_default_context(&mut slice);
    Some(slice)
}

fn moved_paragraph<'a>(
    count: usize,
    at: DocCaret,
    motion: DocTextMove,
    text: impl Fn(usize) -> Option<&'a str>,
) -> DocCaret {
    let current = text(at.block).unwrap_or("");
    match motion {
        DocTextMove::Backward if at.pos.0 > 0 => DocCaret {
            pos: BytePos(crate::prev_boundary(current, at.pos.0)),
            ..at
        },
        DocTextMove::Forward if at.pos.0 < current.len() => DocCaret {
            pos: BytePos(crate::next_boundary(current, at.pos.0)),
            ..at
        },
        DocTextMove::WordBackward if at.pos.0 > 0 => DocCaret {
            pos: BytePos(crate::prev_word_boundary(current, at.pos.0)),
            ..at
        },
        DocTextMove::WordForward if at.pos.0 < current.len() => DocCaret {
            pos: BytePos(crate::next_word_boundary(current, at.pos.0)),
            ..at
        },
        DocTextMove::Backward | DocTextMove::WordBackward => (0..at.block)
            .rev()
            .find_map(|block| {
                text(block).map(|s| DocCaret {
                    block,
                    pos: BytePos(s.len()),
                })
            })
            .unwrap_or(at),
        DocTextMove::Forward | DocTextMove::WordForward => (at.block + 1..count)
            .find(|&block| text(block).is_some())
            .map_or(at, |block| DocCaret {
                block,
                pos: BytePos(0),
            }),
        DocTextMove::ParagraphStart => DocCaret {
            pos: BytePos(0),
            ..at
        },
        DocTextMove::ParagraphEnd => DocCaret {
            pos: BytePos(current.len()),
            ..at
        },
        DocTextMove::StoryStart => {
            (0..count)
                .find(|&block| text(block).is_some())
                .map_or(at, |block| DocCaret {
                    block,
                    pos: BytePos(0),
                })
        }
        DocTextMove::StoryEnd => (0..count)
            .rev()
            .find_map(|block| {
                text(block).map(|s| DocCaret {
                    block,
                    pos: BytePos(s.len()),
                })
            })
            .unwrap_or(at),
    }
}

pub(super) fn move_selection(
    model: &RichDocModel,
    selection: DocSelection,
    motion: DocTextMove,
    extend: bool,
) -> Option<DocSelection> {
    let focus = model.resolve_address(selection.caret)?;
    let fixed = match selection.anchor {
        Some(address) => Some(model.resolve_address(address)?),
        None => None,
    };
    let affinity = if matches!(
        motion,
        DocTextMove::Forward
            | DocTextMove::WordForward
            | DocTextMove::ParagraphEnd
            | DocTextMove::StoryEnd
    ) {
        Affinity::Upstream
    } else {
        Affinity::Downstream
    };
    let horizontal = matches!(motion, DocTextMove::Backward | DocTextMove::Forward);
    let forward = motion == DocTextMove::Forward;
    let (target, collapsed) = if let ResolvedDocAddress::Region {
        region,
        paragraph,
        pos,
        ..
    } = focus
    {
        let anchor = match fixed {
            Some(ResolvedDocAddress::Region {
                region: other,
                paragraph,
                pos,
                ..
            }) if other == region => Some(DocCaret {
                block: paragraph,
                pos,
            }),
            Some(_) => return None,
            None => None,
        };
        let caret = DocCaret {
            block: paragraph,
            pos,
        };
        let source = model.region(region)?;
        let collapsed = !extend && horizontal && anchor.is_some_and(|a| a != caret);
        let at = if collapsed {
            let a = anchor.expect("noncollapsed native selection");
            if forward {
                a.max(caret)
            } else {
                a.min(caret)
            }
        } else {
            moved_paragraph(source.paragraphs().len(), caret, motion, |i| {
                source.paragraphs().get(i).map(|p| p.text().as_str())
            })
        };
        (
            ResolvedDocAddress::Region {
                region,
                paragraph: at.block,
                pos: at.pos,
                affinity,
            },
            collapsed,
        )
    } else if let ResolvedDocAddress::Cell { caret, .. } = focus {
        let anchor = match fixed {
            Some(ResolvedDocAddress::Cell { caret: a, .. })
                if (a.block, a.row, a.col) == (caret.block, caret.row, caret.col) =>
            {
                Some(a.pos)
            }
            Some(_) => return None,
            None => None,
        };
        let cell = model
            .block(caret.block)
            .as_table()?
            .cell_or_default(caret.row, caret.col);
        let collapsed = !extend && horizontal && anchor.is_some_and(|a| a != caret.pos);
        let byte = if collapsed {
            let a = anchor.expect("noncollapsed selection");
            if forward {
                a.max(caret.pos)
            } else {
                a.min(caret.pos)
            }
        } else {
            let (block, pos) = cell.resolve_flat(caret.pos.0);
            let after = moved_paragraph(
                cell.paras.len().max(1),
                DocCaret { block, pos },
                motion,
                |i| {
                    if cell.paras.is_empty() && i == 0 {
                        Some("")
                    } else {
                        cell.paras.get(i).map(|p| p.text.as_str())
                    }
                },
            );
            BytePos(
                cell.paras
                    .iter()
                    .take(after.block)
                    .map(|p| p.text.len().0 + 1)
                    .sum::<usize>()
                    + after.pos.0,
            )
        };
        (
            ResolvedDocAddress::Cell {
                caret: CellCaret { pos: byte, ..caret },
                affinity,
            },
            collapsed,
        )
    } else {
        let caret = focus.body_boundary()?;
        let anchor = match fixed {
            Some(a) => Some(a.body_boundary()?),
            None => None,
        };
        let collapsed = !extend && horizontal && anchor.is_some_and(|a| a != caret);
        let at = if collapsed {
            let a = anchor.expect("noncollapsed selection");
            model.clamp(if forward { a.max(caret) } else { a.min(caret) })
        } else {
            moved_paragraph(model.block_count(), model.clamp(caret), motion, |i| {
                model.blocks.get(i)?.as_paragraph().map(|p| p.text.as_str())
            })
        };
        (
            ResolvedDocAddress::Document {
                caret: at,
                affinity,
            },
            collapsed,
        )
    };
    let target = match target {
        ResolvedDocAddress::Region {
            region,
            paragraph,
            pos,
            ..
        } if collapsed => ResolvedDocAddress::Region {
            region,
            paragraph,
            pos,
            affinity: Affinity::Downstream,
        },
        ResolvedDocAddress::Document { caret, .. } if collapsed => ResolvedDocAddress::Document {
            caret,
            affinity: Affinity::Downstream,
        },
        ResolvedDocAddress::Cell { caret, .. } if collapsed => ResolvedDocAddress::Cell {
            caret,
            affinity: Affinity::Downstream,
        },
        target => target,
    };
    Some(DocSelection {
        caret: model.address_of(target)?,
        anchor: extend.then(|| selection.anchor.unwrap_or(selection.caret)),
    })
}

/// One property/list algorithm over the existing distinct carriers.
fn format(s: &mut impl Storage, first: usize, last: usize, edit: DocParagraphEdit) -> bool {
    use ParagraphStyleField as F;
    let last = last.min(s.len().saturating_sub(1));
    let all = if let DocParagraphEdit::ToggleList(style) = edit {
        (first..=last)
            .filter(|&i| s.text(i).is_some())
            .all(|i| s.formatting(i).effective(s.props(i)).list == style)
    } else {
        false
    };
    let mut changed = false;
    for i in first..=last {
        if s.text(i).is_none() {
            continue;
        }
        let before = s.props(i);
        let mut props = before;
        let mut formatting = s.formatting(i).clone();
        let effective = formatting.effective(before);
        let fields: &[F] = match edit {
            DocParagraphEdit::ListMarkerGeometry(value) => {
                props.list_marker = value.map(ListMarkerGeometry::normalized);
                &[F::ListMarkerGeometry]
            }
            DocParagraphEdit::OverflowWrap(value) => {
                props.overflow_wrap = value;
                &[F::OverflowWrap]
            }
            DocParagraphEdit::Alignment(value) => {
                props.align = value;
                &[F::Alignment]
            }
            DocParagraphEdit::Heading(value) => {
                props.heading = value;
                &[F::Heading]
            }
            DocParagraphEdit::Indents(value) => {
                props.indents = value.normalized();
                &[F::Indents]
            }
            DocParagraphEdit::Spacing(value) => {
                props.spacing = value.normalized();
                &[F::Spacing]
            }
            DocParagraphEdit::IndentLeft(value) => {
                formatting.direct.component_intent(before, F::IndentLeft);
                props.indents.left = ParagraphIndents {
                    left: value,
                    ..ParagraphIndents::default()
                }
                .normalized()
                .left;
                &[F::IndentLeft]
            }
            DocParagraphEdit::IndentRight(value) => {
                formatting.direct.component_intent(before, F::IndentRight);
                props.indents.right = ParagraphIndents {
                    right: value,
                    ..ParagraphIndents::default()
                }
                .normalized()
                .right;
                &[F::IndentRight]
            }
            DocParagraphEdit::IndentFirstLine(value) => {
                formatting
                    .direct
                    .component_intent(before, F::IndentFirstLine);
                props.indents.first_line = ParagraphIndents {
                    first_line: value,
                    ..ParagraphIndents::default()
                }
                .normalized()
                .first_line;
                &[F::IndentFirstLine]
            }
            DocParagraphEdit::SpaceBefore(value) => {
                formatting.direct.component_intent(before, F::SpaceBefore);
                props.spacing.before = ParagraphSpacing {
                    before: value,
                    ..ParagraphSpacing::default()
                }
                .normalized()
                .before;
                &[F::SpaceBefore]
            }
            DocParagraphEdit::SpaceAfter(value) => {
                formatting.direct.component_intent(before, F::SpaceAfter);
                props.spacing.after = ParagraphSpacing {
                    after: value,
                    ..ParagraphSpacing::default()
                }
                .normalized()
                .after;
                &[F::SpaceAfter]
            }
            DocParagraphEdit::Pagination(value) => {
                props.pagination = value.normalized();
                &[
                    F::KeepWithNext,
                    F::KeepTogether,
                    F::OrphanLines,
                    F::WidowLines,
                    F::PageBreakBefore,
                ]
            }
            DocParagraphEdit::KeepWithNext(value) => {
                props.pagination.keep_with_next = value;
                &[F::KeepWithNext]
            }
            DocParagraphEdit::KeepTogether(value) => {
                props.pagination.keep_together = value;
                &[F::KeepTogether]
            }
            DocParagraphEdit::OrphanLines(value) => {
                props.pagination.orphan_lines = value.max(1);
                &[F::OrphanLines]
            }
            DocParagraphEdit::WidowLines(value) => {
                props.pagination.widow_lines = value.max(1);
                &[F::WidowLines]
            }
            DocParagraphEdit::PageBreakBefore(value) => {
                props.pagination.page_break_before = value;
                &[F::PageBreakBefore]
            }
            DocParagraphEdit::LineSpacing(value) => {
                props.line_spacing = finite_positive_line_height(Some(value)).unwrap_or(1.0);
                &[F::LineSpacing]
            }
            DocParagraphEdit::FontSize(value) => {
                props.font_size = value;
                &[F::FontSize]
            }
            DocParagraphEdit::StepFontSize { delta, inherited } => {
                props.font_size =
                    Some((effective.font_size.unwrap_or(inherited) + delta).clamp(6.0, 96.0));
                &[F::FontSize]
            }
            DocParagraphEdit::NumberStyle(value) => {
                props.number_style = value;
                &[F::NumberStyle]
            }
            DocParagraphEdit::ToggleList(value) => {
                props.list = if all { ListStyle::None } else { value };
                if props.list == ListStyle::None {
                    props.list_level = 0;
                    &[F::List, F::ListLevel]
                } else {
                    &[F::List]
                }
            }
            DocParagraphEdit::ClearList => {
                props.list = ListStyle::None;
                props.list_level = 0;
                &[F::List, F::ListLevel]
            }
            DocParagraphEdit::IndentList
                if effective.list != ListStyle::None && effective.list_level < MAX_LIST_LEVEL =>
            {
                props.list_level = effective.list_level + 1;
                &[F::ListLevel]
            }
            DocParagraphEdit::OutdentList if effective.list != ListStyle::None => {
                if effective.list_level > 0 {
                    props.list_level = effective.list_level - 1;
                    &[F::ListLevel]
                } else {
                    props.list = ListStyle::None;
                    props.list_level = 0;
                    &[F::List, F::ListLevel]
                }
            }
            DocParagraphEdit::IndentList | DocParagraphEdit::OutdentList => &[],
        };
        for &field in fields {
            if field == F::Indents {
                formatting.direct.clear_component_group(F::Indents);
            }
            if field == F::Spacing {
                formatting.direct.clear_component_group(F::Spacing);
            }
            if formatting.named_style.is_some()
                || formatting.document_defaults.is_some()
                || matches!(
                    field,
                    F::IndentLeft
                        | F::IndentRight
                        | F::IndentFirstLine
                        | F::SpaceBefore
                        | F::SpaceAfter
                )
            {
                formatting.direct.insert(field);
            }
        }
        // Keep legacy per-property NaN/no-op behavior; unrelated raw values
        // cannot turn a property-only command into a paragraph rewrite.
        let differs = match edit {
            DocParagraphEdit::ListMarkerGeometry(_) => props.list_marker != before.list_marker,
            DocParagraphEdit::OverflowWrap(_) => props.overflow_wrap != before.overflow_wrap,
            DocParagraphEdit::Alignment(_) => props.align != before.align,
            DocParagraphEdit::Heading(_) => props.heading != before.heading,
            DocParagraphEdit::Indents(_) => props.indents != before.indents,
            DocParagraphEdit::Spacing(_) => props.spacing != before.spacing,
            DocParagraphEdit::IndentLeft(_) => props.indents.left != before.indents.left,
            DocParagraphEdit::IndentRight(_) => props.indents.right != before.indents.right,
            DocParagraphEdit::IndentFirstLine(_) => {
                props.indents.first_line != before.indents.first_line
            }
            DocParagraphEdit::SpaceBefore(_) => props.spacing.before != before.spacing.before,
            DocParagraphEdit::SpaceAfter(_) => props.spacing.after != before.spacing.after,
            DocParagraphEdit::Pagination(_) => props.pagination != before.pagination,
            DocParagraphEdit::KeepWithNext(_) => {
                props.pagination.keep_with_next != before.pagination.keep_with_next
            }
            DocParagraphEdit::KeepTogether(_) => {
                props.pagination.keep_together != before.pagination.keep_together
            }
            DocParagraphEdit::OrphanLines(_) => {
                props.pagination.orphan_lines != before.pagination.orphan_lines
            }
            DocParagraphEdit::WidowLines(_) => {
                props.pagination.widow_lines != before.pagination.widow_lines
            }
            DocParagraphEdit::PageBreakBefore(_) => {
                props.pagination.page_break_before != before.pagination.page_break_before
            }
            DocParagraphEdit::LineSpacing(_) => props.line_spacing != before.line_spacing,
            DocParagraphEdit::FontSize(_) | DocParagraphEdit::StepFontSize { .. } => {
                props.font_size != before.font_size
            }
            DocParagraphEdit::NumberStyle(_) => props.number_style != before.number_style,
            DocParagraphEdit::ToggleList(_)
            | DocParagraphEdit::ClearList
            | DocParagraphEdit::IndentList
            | DocParagraphEdit::OutdentList => {
                props.list != before.list || props.list_level != before.list_level
            }
        } || !formatting.memo_eq(s.formatting(i));
        if differs {
            s.set_props(i, props);
            s.set_formatting(i, formatting);
            s.touch(i);
            changed = true;
        }
    }
    changed
}

pub(super) fn format_body(
    model: &mut RichDocModel,
    a: DocCaret,
    b: DocCaret,
    edit: DocParagraphEdit,
) -> bool {
    let (a, b) = (model.clamp(a), model.clamp(b));
    format(
        &mut Body(model),
        a.block.min(b.block),
        a.block.max(b.block),
        edit,
    )
}

pub(super) fn edit_paragraphs(
    model: &mut RichDocModel,
    selection: DocSelection,
    edit: DocParagraphEdit,
) -> bool {
    let Some(focus) = model.resolve_address(selection.caret) else {
        return false;
    };
    let anchor = match selection.anchor {
        Some(address) => {
            let Some(anchor) = model.resolve_address(address) else {
                return false;
            };
            anchor
        }
        None => focus,
    };
    if let ResolvedDocAddress::Region {
        region, paragraph, ..
    } = focus
    {
        let ResolvedDocAddress::Region {
            region: other,
            paragraph: fixed,
            ..
        } = anchor
        else {
            return false;
        };
        if region != other {
            return false;
        }
        let Some(mut storage) = regions::RegionStory::new(model, region) else {
            return false;
        };
        format(
            &mut storage,
            paragraph.min(fixed),
            paragraph.max(fixed),
            edit,
        )
    } else if let ResolvedDocAddress::Cell { caret, .. } = focus {
        let ResolvedDocAddress::Cell { caret: fixed, .. } = anchor else {
            return false;
        };
        if (caret.block, caret.row, caret.col) != (fixed.block, fixed.row, fixed.col) {
            return false;
        }
        let mut cell = model
            .block(caret.block)
            .as_table()
            .expect("resolved cell")
            .cell_or_default(caret.row, caret.col);
        let ((first, _), (last, _)) = (
            cell.resolve_flat(caret.pos.0.min(fixed.pos.0)),
            cell.resolve_flat(caret.pos.0.max(fixed.pos.0)),
        );
        let mut storage = CellStory {
            cell: &mut cell,
            changed: false,
            splices: Vec::new(),
        };
        storage.ensure_paragraph(0);
        if !format(&mut storage, first, last, edit) {
            return false;
        }
        model.write_cell(
            caret.block,
            CellAddr::new(caret.row, caret.col),
            cell,
            CellAnchorWrite::PreservePositions,
        )
    } else {
        let (Some(a), Some(b)) = (focus.body_boundary(), anchor.body_boundary()) else {
            return false;
        };
        if matches!(focus, ResolvedDocAddress::Atomic { .. }) && a == b {
            return false;
        }
        format_body(model, a, b, edit)
    }
}

fn convert_list(s: &mut impl Storage, at: DocCaret) -> DocCaret {
    if s.props(at.block).list != ListStyle::None {
        return at;
    }
    let text = s.text(at.block).expect("text story paragraph");
    let (style, number) = match text.as_str().trim() {
        "-" | "*" | "\u{2022}" => (ListStyle::Bullet, None),
        "1." => (ListStyle::Numbered, Some(NumberStyle::Decimal)),
        "a." => (ListStyle::Numbered, Some(NumberStyle::LowerAlpha)),
        "A." => (ListStyle::Numbered, Some(NumberStyle::UpperAlpha)),
        "i." => (ListStyle::Numbered, Some(NumberStyle::LowerRoman)),
        _ => return at,
    };
    let end = text.len();
    s.anchor_splice(at.block, BytePos(0)..end, 0);
    s.text_mut(at.block)
        .replace(BytePos(0)..end, "")
        .expect("whole paragraph trigger");
    s.touch(at.block);
    format(s, at.block, at.block, DocParagraphEdit::ToggleList(style));
    if let Some(number) = number {
        format(s, at.block, at.block, DocParagraphEdit::NumberStyle(number));
    }
    DocCaret {
        pos: BytePos(0),
        ..at
    }
}

pub(super) fn auto_list(model: &mut RichDocModel, selection: DocSelection) -> Option<DocSelection> {
    // Conversion is a continuation of the preceding text insertion, never a
    // replacement command over a selection.
    if selection
        .anchor
        .is_some_and(|anchor| anchor != selection.caret)
    {
        return None;
    }
    apply_edit(model, selection, Action::AutoList)
}
