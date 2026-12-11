//! Stored formatting samples and explicit paste policies over one native story.
use super::*;

/// An immutable copy of one location's stored run and paragraph formatting.
/// Inherited values stay inherited; app base styles are not resolved here.
#[derive(Debug, Clone, PartialEq)]
pub struct DocFormat {
    style: RichStyle,
    paragraph: ParagraphProps,
    formatting: ParagraphFormatting,
}
impl DocFormat {
    /// All native stored run attributes and authored typography, including a link.
    pub fn style(&self) -> &RichStyle {
        &self.style
    }
    /// Preview ordered authored requests over this stored run and paragraph
    /// context. Relative toggles vote after each preceding request resolves
    /// through the existing paragraph/named cascade. Invalid requests return
    /// None; the sample, model, selection and native history remain unchanged.
    pub fn preview_run_edits(&self, edits: &[RunEdit]) -> Option<RichStyle> {
        let value = self.with_run_edits(edits)?;
        Some(
            value
                .formatting
                .effective_run(value.paragraph, &value.style),
        )
    }
    /// Return an immutable stored sample with ordered native run requests applied.
    /// Explicit automatic/inheritance intent remains in the raw field mask;
    /// this neither mutates source nor flattens inherited named/default values.
    pub fn with_run_edits(&self, edits: &[RunEdit]) -> Option<Self> {
        let mut raw = self.style.clone();
        for edit in edits {
            match edit {
                RunEdit::Toggle(format) => {
                    let effective = self.formatting.effective_run(self.paragraph, &raw);
                    RunEdit::Flag {
                        format: *format,
                        on: !format.get(&effective),
                    }
                    .apply(&mut raw)?;
                }
                other => {
                    other.apply(&mut raw)?;
                }
            }
        }
        Some(Self {
            style: raw,
            paragraph: self.paragraph,
            formatting: self.formatting.clone(),
        })
    }
    /// Stored paragraph properties, including semantic heading and list metadata.
    pub fn paragraph(&self) -> ParagraphProps {
        self.paragraph
    }
    /// The captured named paragraph definition and explicit property provenance.
    pub fn paragraph_formatting(&self) -> &ParagraphFormatting {
        &self.formatting
    }
}
/// Which stored formatting to copy to the addressed native selection.
/// Character, paragraph or combined scope determines which source formatting is copied while
/// addressed content and payload identities remain native.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocFormatScope {
    /// Text runs only; inline objects and collapsed carets are untouched.
    Character,
    /// Touched paragraph properties only.
    Paragraph,
    /// Both text runs and touched paragraph properties.
    Both,
}
/// Explicit in-process paste policy. Apps own clipboard transport and UI.
/// Source, destination and plain-text policies share the existing native splice; rich policies
/// retain supported object payload identities.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub enum DocPaste<'a> {
    /// Preserve the rich fragment's runs, objects and whole structural units,
    /// including explicit section boundaries and their captured region graph.
    /// A leading copied section uses a real native paragraph split when needed;
    /// partial edges do not synthesize an inherited section or terminal restore.
    Source(&'a DocClipSlice),
    /// Preserve complete copied source paragraph/list/counter intent at native
    /// paragraph starts, as well as runs and whole structural payloads.
    /// Partial source paragraphs retain the receiving paragraph's formatting.
    SourceParagraphs(&'a DocClipSlice),
    /// Use the receiving model's insertion run style, retaining rich payloads.
    /// Whole atomic payloads retain their own internal formatting.
    Destination(&'a DocClipSlice),
    /// Insert caller-supplied text using normal native typing rules.
    /// `DocClipSlice::to_plain_text` supplies app-defined object descriptions.
    Plain(&'a str),
}
/// A native formatting/paste command refused before publication.
/// Invalid or cross-story selections and busy composition are rejected before the shared formatting
/// or paste operation changes the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocFormatError {
    /// A source/target is deleted, clamped, unsupported or crosses stories.
    InvalidSelection,
    /// Finish live composition or pointer input before issuing the command.
    InputBusy,
}
impl std::fmt::Display for DocFormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::InvalidSelection => {
                "the selection is deleted, clamped, unsupported or crosses stories"
            }
            Self::InputBusy => "finish composition or pointer input first",
        })
    }
}
impl std::error::Error for DocFormatError {}
fn exact(model: &RichDocModel, address: DocAddress) -> Option<ResolvedDocAddress> {
    let target = model.resolve_address(address)?;
    (model.address_of(target) == Some(address)).then_some(target)
}
pub(in crate::rich_doc) fn endpoints(
    model: &RichDocModel,
    selection: DocSelection,
) -> Option<(ResolvedDocAddress, ResolvedDocAddress)> {
    let a = exact(model, selection.caret)?;
    let b = exact(model, selection.anchor.unwrap_or(selection.caret))?;
    match (a, b) {
        (
            ResolvedDocAddress::Region { region: a, .. },
            ResolvedDocAddress::Region { region: b, .. },
        ) if a == b => {}
        (ResolvedDocAddress::Cell { caret: a, .. }, ResolvedDocAddress::Cell { caret: b, .. })
            if (a.block, a.row, a.col) == (b.block, b.row, b.col) => {}
        (
            ResolvedDocAddress::Document { .. } | ResolvedDocAddress::Atomic { .. },
            ResolvedDocAddress::Document { .. } | ResolvedDocAddress::Atomic { .. },
        ) => {}
        _ => return None,
    }
    Some((a, b))
}
pub(in crate::rich_doc) fn read(
    model: &RichDocModel,
    address: DocAddress,
    mode: BoundaryInsertionStyle,
) -> Option<DocFormat> {
    let value = |text: &StyledString, paragraph, formatting: &ParagraphFormatting, pos| DocFormat {
        style: text.boundary_insertion_style(pos, mode),
        paragraph,
        formatting: formatting.clone(),
    };
    match exact(model, address)? {
        ResolvedDocAddress::Region {
            region,
            paragraph,
            pos,
            ..
        } => {
            let paragraph = model.region(region)?.paragraphs().get(paragraph)?;
            Some(DocFormat {
                style: paragraph.text().boundary_insertion_style(
                    pos,
                    super::region_insertion_mode(Some(paragraph.text()), pos, mode),
                ),
                paragraph: paragraph.props(),
                formatting: paragraph.formatting().clone(),
            })
        }
        ResolvedDocAddress::Document { caret, .. } => {
            let paragraph = model.paragraph(caret.block);
            Some(value(
                paragraph.text(),
                paragraph.props(),
                paragraph.formatting(),
                caret.pos,
            ))
        }
        ResolvedDocAddress::Cell { caret, .. } => {
            let cell = model
                .block(caret.block)
                .as_table()?
                .cell_or_default(caret.row, caret.col);
            if cell.paras.is_empty() {
                return Some(DocFormat {
                    style: RichStyle::plain(),
                    paragraph: ParagraphProps::default(),
                    formatting: ParagraphFormatting::default(),
                });
            }
            let (index, pos) = cell.resolve_flat(caret.pos.0);
            let paragraph = &cell.paras[index];
            Some(value(
                &paragraph.text,
                paragraph.props,
                &paragraph.formatting,
                pos,
            ))
        }
        ResolvedDocAddress::Atomic { .. } => None,
    }
}
pub(in crate::rich_doc) fn capture(model: &RichDocModel, address: DocAddress) -> Option<DocFormat> {
    let affinity = match address {
        DocAddress::Document { affinity, .. }
        | DocAddress::Cell { affinity, .. }
        | DocAddress::Region { affinity, .. } => affinity,
    };
    read(
        model,
        address,
        if affinity == Affinity::Upstream {
            BoundaryInsertionStyle::LeftRun
        } else {
            BoundaryInsertionStyle::RightRun
        },
    )
}
fn ordered(a: DocCaret, b: DocCaret) -> (DocCaret, DocCaret) {
    if (a.block, a.pos) <= (b.block, b.pos) {
        (a, b)
    } else {
        (b, a)
    }
}
fn format_story(
    s: &mut impl Storage,
    start: DocCaret,
    end: DocCaret,
    sample: &DocFormat,
    scope: DocFormatScope,
    adoption: &mut named_styles::StyleAdoption,
) -> bool {
    let mut props = sample.paragraph().normalized();
    adoption.props(&mut props);
    let mut changed = false;
    for index in start.block..=end.block.min(s.len().saturating_sub(1)) {
        let Some(text) = s.text(index) else {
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
        let eligible: Vec<_> = if scope == DocFormatScope::Paragraph || lo >= hi {
            Vec::new()
        } else {
            let objects = crate::rich_doc::fields::ordinary_object_positions(text);
            text.source_runs_in(lo..hi)
                .flat_map(|(range, raw)| {
                    text_subranges_excluding_objects(range.start, range.end, &objects)
                        .into_iter()
                        .map(move |range| (range, raw.clone()))
                })
                .collect()
        };
        // Object-only/collapsed character samples never reach the bank plan,
        // even when the same command also changes paragraph properties.
        let style = (!eligible.is_empty()).then(|| adoption.run(sample.style()));
        let spans: Vec<_> = eligible
            .into_iter()
            .filter_map(|(range, raw)| {
                (!raw.memo_eq(style.as_ref().expect("eligible run sample"))).then_some(range)
            })
            .collect();
        let formatting = (scope != DocFormatScope::Character)
            .then(|| adoption.formatting(sample.paragraph_formatting()));
        let paragraph_changed = formatting.as_ref().is_some_and(|formatting| {
            !s.props(index).memo_eq(&props) || !s.formatting(index).memo_eq(formatting)
        });
        if spans.is_empty() && !paragraph_changed {
            continue;
        }
        for range in spans {
            s.text_mut(index)
                .restyle_source(range, style.as_ref().expect("selected native run").clone());
        }
        if paragraph_changed {
            s.set_props(index, props);
            s.set_formatting(index, formatting.expect("paragraph scope"));
        }
        s.touch(index);
        changed = true;
    }
    changed
}
pub(in crate::rich_doc) fn apply(
    model: &mut RichDocModel,
    selection: DocSelection,
    sample: &DocFormat,
    scope: DocFormatScope,
) -> Option<bool> {
    let (focus, anchor) = endpoints(model, selection)?;
    let mut adoption = named_styles::StyleAdoption::new(&model.styles, &model.lists);
    if let ResolvedDocAddress::Region {
        region,
        paragraph,
        pos,
        ..
    } = focus
    {
        let ResolvedDocAddress::Region {
            region: other,
            paragraph: fixed,
            pos: byte,
            ..
        } = anchor
        else {
            unreachable!()
        };
        if region != other {
            return None;
        }
        let (start, end) = ordered(
            DocCaret {
                block: paragraph,
                pos,
            },
            DocCaret {
                block: fixed,
                pos: byte,
            },
        );
        let changed = {
            let mut storage = regions::RegionStory::new(model, region)?;
            format_story(&mut storage, start, end, sample, scope, &mut adoption)
        };
        if changed {
            adoption.commit(model);
        }
        Some(changed)
    } else if let ResolvedDocAddress::Cell { caret, .. } = focus {
        let ResolvedDocAddress::Cell { caret: fixed, .. } = anchor else {
            unreachable!()
        };
        let mut cell = model
            .block(caret.block)
            .as_table()?
            .cell_or_default(caret.row, caret.col);
        if cell.paras.is_empty() {
            if scope == DocFormatScope::Character
                || (sample
                    .paragraph()
                    .normalized()
                    .memo_eq(&ParagraphProps::default())
                    && sample
                        .paragraph_formatting()
                        .memo_eq(&ParagraphFormatting::default()))
            {
                return Some(false);
            }
            cell.paras.push(CellParagraph::default());
        }
        let (first, lo) = cell.resolve_flat(caret.pos.0.min(fixed.pos.0));
        let (last, hi) = cell.resolve_flat(caret.pos.0.max(fixed.pos.0));
        let changed = format_story(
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
            sample,
            scope,
            &mut adoption,
        );
        if changed {
            let wrote = model.write_cell(
                caret.block,
                CellAddr::new(caret.row, caret.col),
                cell,
                CellAnchorWrite::PreservePositions,
            );
            if !wrote {
                return Some(false);
            }
            adoption.commit(model);
        }
        Some(changed)
    } else {
        let (start, end) = ordered(focus.body_boundary()?, anchor.body_boundary()?);
        let changed = format_story(&mut Body(model), start, end, sample, scope, &mut adoption);
        if changed {
            adoption.commit(model);
        }
        Some(changed)
    }
}
pub(in crate::rich_doc) fn paste(
    model: &mut RichDocModel,
    selection: DocSelection,
    paste: DocPaste<'_>,
) -> Option<DocSelection> {
    let (focus, anchor) = endpoints(model, selection)?;
    match paste {
        DocPaste::Source(slice) => super::paste(model, selection, slice),
        DocPaste::SourceParagraphs(slice) => {
            let mut source = slice.clone();
            source.restore_paragraphs = true;
            super::paste(model, selection, &source)
        }
        DocPaste::Plain(text) => super::paste_plain(model, selection, text),
        DocPaste::Destination(slice) => {
            let first = match (focus, anchor) {
                (
                    ResolvedDocAddress::Region {
                        paragraph: a,
                        pos: x,
                        ..
                    },
                    ResolvedDocAddress::Region {
                        paragraph: b,
                        pos: y,
                        ..
                    },
                ) => {
                    if (a, x) <= (b, y) {
                        focus
                    } else {
                        anchor
                    }
                }
                (
                    ResolvedDocAddress::Cell { caret: a, .. },
                    ResolvedDocAddress::Cell { caret: b, .. },
                ) => {
                    if a.pos <= b.pos {
                        focus
                    } else {
                        anchor
                    }
                }
                _ => {
                    if focus.body_boundary()? <= anchor.body_boundary()? {
                        focus
                    } else {
                        anchor
                    }
                }
            };
            let style = read(
                model,
                model.address_of(first)?,
                BoundaryInsertionStyle::Active,
            )?
            .style;
            let mut receiving = slice.clone();
            receiving.runs = vec![(0, receiving.text.len(), style)];
            receiving.restore_paragraphs = false;
            receiving.paragraphs.clear();
            receiving.page_counters.clear();
            receiving.sections.clear();
            receiving.section_regions.clear();
            super::paste(model, selection, &receiving)
        }
    }
}

fn map_story(
    s: &mut impl Storage,
    start: DocCaret,
    end: DocCaret,
    map: &impl Fn(&RichStyle) -> RichStyle,
) -> bool {
    let mut changed = false;
    for index in start.block..=end.block.min(s.len().saturating_sub(1)) {
        let Some(text) = s.text(index) else {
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
        let runs: Vec<_> = text
            .source_runs_in(lo..hi)
            .filter_map(|(range, old)| {
                let new = map(old);
                (!old.memo_eq(&new)).then_some((range, new))
            })
            .collect();
        if runs.is_empty() {
            continue;
        }
        for (range, style) in runs {
            s.text_mut(index).restyle_source(range, style);
        }
        s.touch(index);
        changed = true;
    }
    changed
}
pub(in crate::rich_doc) fn map_character(
    model: &mut RichDocModel,
    selection: DocSelection,
    map: &impl Fn(&RichStyle) -> RichStyle,
) -> Option<bool> {
    let (focus, anchor) = endpoints(model, selection)?;
    if let ResolvedDocAddress::Region {
        region,
        paragraph,
        pos,
        ..
    } = focus
    {
        let ResolvedDocAddress::Region {
            region: other,
            paragraph: fixed,
            pos: byte,
            ..
        } = anchor
        else {
            unreachable!()
        };
        if region != other {
            return None;
        }
        let (start, end) = ordered(
            DocCaret {
                block: paragraph,
                pos,
            },
            DocCaret {
                block: fixed,
                pos: byte,
            },
        );
        let mut storage = regions::RegionStory::new(model, region)?;
        Some(map_story(&mut storage, start, end, map))
    } else if let ResolvedDocAddress::Cell { caret, .. } = focus {
        let ResolvedDocAddress::Cell { caret: fixed, .. } = anchor else {
            unreachable!()
        };
        let mut cell = model
            .block(caret.block)
            .as_table()?
            .cell_or_default(caret.row, caret.col);
        if cell.paras.is_empty() {
            return Some(false);
        }
        let (first, lo) = cell.resolve_flat(caret.pos.0.min(fixed.pos.0));
        let (last, hi) = cell.resolve_flat(caret.pos.0.max(fixed.pos.0));
        let changed = map_story(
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
            map,
        );
        if changed {
            model.write_cell(
                caret.block,
                CellAddr::new(caret.row, caret.col),
                cell,
                CellAnchorWrite::PreservePositions,
            );
        }
        Some(changed)
    } else {
        let (start, end) = ordered(focus.body_boundary()?, anchor.body_boundary()?);
        Some(map_story(&mut Body(model), start, end, map))
    }
}

openapp_geo::memo_eq_fields!(DocFormat {
    style,
    paragraph,
    formatting
});
openapp_geo::reflexive_eq!(DocFormatScope);
openapp_geo::reflexive_eq!(DocFormatError);

fn map_paragraph_story(
    s: &mut impl Storage,
    start: DocCaret,
    end: DocCaret,
    map: &impl Fn(ParagraphProps, &ParagraphFormatting) -> (ParagraphProps, ParagraphFormatting),
) -> bool {
    let mut changed = false;
    for index in start.block..=end.block.min(s.len().saturating_sub(1)) {
        if s.text(index).is_none() {
            continue;
        }
        let (props, formatting) = map(s.props(index), s.formatting(index));
        if s.props(index).memo_eq(&props) && s.formatting(index).memo_eq(&formatting) {
            continue;
        }
        s.set_props(index, props);
        s.set_formatting(index, formatting);
        s.touch(index);
        changed = true;
    }
    changed
}
pub(in crate::rich_doc) fn map_paragraph(
    model: &mut RichDocModel,
    selection: DocSelection,
    map: &impl Fn(ParagraphProps, &ParagraphFormatting) -> (ParagraphProps, ParagraphFormatting),
) -> Option<bool> {
    let (focus, anchor) = endpoints(model, selection)?;
    if let ResolvedDocAddress::Region {
        region,
        paragraph,
        pos,
        ..
    } = focus
    {
        let ResolvedDocAddress::Region {
            region: other,
            paragraph: fixed,
            pos: byte,
            ..
        } = anchor
        else {
            unreachable!()
        };
        if region != other {
            return None;
        }
        let (start, end) = ordered(
            DocCaret {
                block: paragraph,
                pos,
            },
            DocCaret {
                block: fixed,
                pos: byte,
            },
        );
        let mut storage = regions::RegionStory::new(model, region)?;
        Some(map_paragraph_story(&mut storage, start, end, map))
    } else if let ResolvedDocAddress::Cell { caret, .. } = focus {
        let ResolvedDocAddress::Cell { caret: fixed, .. } = anchor else {
            unreachable!()
        };
        let mut cell = model
            .block(caret.block)
            .as_table()?
            .cell_or_default(caret.row, caret.col);
        if cell.paras.is_empty() {
            cell.paras.push(CellParagraph::default());
        }
        let (first, lo) = cell.resolve_flat(caret.pos.0.min(fixed.pos.0));
        let (last, hi) = cell.resolve_flat(caret.pos.0.max(fixed.pos.0));
        let changed = map_paragraph_story(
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
            map,
        );
        if changed {
            model.write_cell(
                caret.block,
                CellAddr::new(caret.row, caret.col),
                cell,
                CellAnchorWrite::PreservePositions,
            );
        }
        Some(changed)
    } else {
        let (start, end) = ordered(focus.body_boundary()?, anchor.body_boundary()?);
        Some(map_paragraph_story(&mut Body(model), start, end, map))
    }
}
