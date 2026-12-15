//! Candidate immutable traversal over original body, cell and Region carriers.
//! Native story queries preserve original source bytes and object identity.
use super::*;
use std::ops::ControlFlow;

/// Source characters eligible for a native character query and matching edit.
/// Semantic field typography keeps its existing behavior in both policies.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocCharacterScope {
    /// Existing text/field behavior; ordinary inline objects do not vote or change.
    #[default]
    TextOnly,
    /// Include ordinary object characters without changing their ID or payload.
    TextAndOrdinaryObjects,
}
openapp_geo::reflexive_eq!(DocCharacterScope);

/// An owned toolbar query; stored format samples remain the separate DocFormat.
/// Named defaults are resolved for display. Fully unbound runs keep raw clones.
#[derive(Debug, Clone, PartialEq)]
pub struct DocRunFormat {
    styles: Vec<RichStyle>,
    paragraphs: Vec<ParagraphProps>,
    insertion: Option<RichStyle>,
    sources: Vec<RichStyle>,
    insertion_source: Option<DocFormat>,
}
openapp_geo::memo_eq_fields!(DocRunFormat {
    styles,
    paragraphs,
    insertion,
    sources,
    insertion_source
});
/// Agreement of one native formatting property, without conflating mixed values
/// with a uniformly absent/automatic value. The payload retains its own ownership.
#[derive(Debug, Clone, PartialEq)]
pub enum DocFormatValue<T> {
    /// No eligible text sample exists at this target.
    Unavailable,
    /// Every eligible sample agrees, including a uniform None or explicit reset.
    Uniform(T),
    /// Eligible text samples disagree.
    Mixed,
}
impl DocRunFormat {
    /// Voting text runs, excluding ordinary objects. Empty for a collapsed range.
    pub fn styles(&self) -> &[RichStyle] {
        &self.styles
    }
    /// Effective touched paragraph properties, including an empty caret paragraph.
    pub fn paragraphs(&self) -> &[ParagraphProps] {
        &self.paragraphs
    }
    /// Effective Active-boundary typing style only for a collapsed text selection.
    /// This is distinct from voting a zero-length selection.
    pub fn insertion_style(&self) -> Option<&RichStyle> {
        self.insertion.as_ref()
    }
    /// Stored voting runs before named/default resolution; original ownership
    /// is retained separately from the effective styles used for display.
    pub fn source_styles(&self) -> &[RichStyle] {
        &self.sources
    }
    /// Complete stored Active-boundary sample, including pending edits when the
    /// query came from the mounted handle. This is not another pending owner.
    pub fn insertion_source(&self) -> Option<&DocFormat> {
        self.insertion_source.as_ref()
    }
    /// Apply an immutable ordered insertion preview through the normal native
    /// run edit evaluator. Noncollapsed queries have no insertion to modify.
    pub fn with_insertion_edits(mut self, edits: &[RunEdit]) -> Option<Self> {
        if let Some(source) = self.insertion_source.as_ref() {
            let source = source.with_run_edits(edits)?;
            self.insertion = Some(source.preview_run_edits(&[])?);
            self.insertion_source = Some(source);
        }
        Some(self)
    }
    /// Vote one property of effective text or collapsed insertion formatting.
    /// A caller may include field ownership in T; None is a real uniform value.
    pub fn sample<T: PartialEq>(&self, read: impl Fn(&RichStyle) -> T) -> DocFormatValue<T> {
        Self::vote(self.styles.iter().chain(self.insertion.iter()), read)
    }
    /// Vote stored source, including explicit neutral/automatic field masks.
    /// This never infers authored ownership from an effective value.
    pub fn sample_source<T: PartialEq>(&self, read: impl Fn(&RichStyle) -> T) -> DocFormatValue<T> {
        Self::vote(
            self.sources
                .iter()
                .chain(self.insertion_source.iter().map(DocFormat::style)),
            read,
        )
    }
    fn vote<'a, T: PartialEq>(
        mut styles: impl Iterator<Item = &'a RichStyle>,
        read: impl Fn(&RichStyle) -> T,
    ) -> DocFormatValue<T> {
        let Some(first) = styles.next() else {
            return DocFormatValue::Unavailable;
        };
        let value = read(first);
        if styles.any(|style| read(style) != value) {
            DocFormatValue::Mixed
        } else {
            DocFormatValue::Uniform(value)
        }
    }
}
#[derive(Clone, Copy)]
pub(in crate::rich_doc) struct ParagraphView<'a> {
    text: Option<&'a StyledString>,
    props: ParagraphProps,
    formatting: Option<&'a ParagraphFormatting>,
}
impl ParagraphView<'_> {
    fn len(self) -> BytePos {
        self.text.map_or(BytePos(0), StyledString::len)
    }
    fn effective_props(self) -> ParagraphProps {
        self.formatting
            .map_or(self.props, |f| f.effective(self.props))
    }
    fn projected(self, raw: &RichStyle) -> RichStyle {
        match self.formatting {
            Some(f)
                if f.table_context.is_some()
                    || raw.named_style.is_some()
                    || raw.default_context.is_some()
                    || f.named_style.is_some()
                    || f.document_defaults.is_some() =>
            {
                f.effective_run(self.props, raw)
            }
            _ => raw.clone(),
        }
    }
}
/// Borrowed projections have no document content/revision/session authority.
/// A sparse cell uses its existing disposable cell_or_default projection.
enum ReadStory<'a> {
    Body(&'a RichDocModel),
    Cell(StyledParagraphCell),
    Region(&'a DocRegion),
}
impl ReadStory<'_> {
    fn len(&self) -> usize {
        match self {
            Self::Body(m) => m.block_count(),
            Self::Cell(c) => c.paras.len().max(1),
            Self::Region(r) => r.paragraphs().len(),
        }
    }
    fn paragraph(&self, index: usize) -> Option<ParagraphView<'_>> {
        match self {
            Self::Body(m) => {
                let p = m.blocks.get(index)?.as_paragraph()?;
                Some(ParagraphView {
                    text: Some(p.text()),
                    props: p.props(),
                    formatting: Some(p.formatting()),
                })
            }
            Self::Region(r) => {
                let p = r.paragraphs().get(index)?;
                Some(ParagraphView {
                    text: Some(p.text()),
                    props: p.props(),
                    formatting: Some(p.formatting()),
                })
            }
            Self::Cell(c) => {
                if c.paras.is_empty() && index == 0 {
                    return Some(ParagraphView {
                        text: None,
                        props: ParagraphProps::default(),
                        formatting: None,
                    });
                }
                let p = c.paras.get(index)?;
                Some(ParagraphView {
                    text: Some(&p.text),
                    props: p.props,
                    formatting: Some(&p.formatting),
                })
            }
        }
    }
}
struct ReadRange<'a> {
    story: ReadStory<'a>,
    start: DocCaret,
    end: DocCaret,
}
fn order(a: DocCaret, b: DocCaret) -> (DocCaret, DocCaret) {
    if a <= b {
        (a, b)
    } else {
        (b, a)
    }
}
impl<'a> ReadRange<'a> {
    fn body(model: &'a RichDocModel, a: DocCaret, b: DocCaret) -> Self {
        let (start, end) = order(model.clamp(a), model.clamp(b));
        Self {
            story: ReadStory::Body(model),
            start,
            end,
        }
    }
    fn cell(
        model: &RichDocModel,
        table: usize,
        addr: CellAddr,
        lo: usize,
        hi: usize,
    ) -> Option<ReadRange<'static>> {
        let t = model.blocks.get(table)?.as_table()?;
        if addr.row >= t.rows || addr.col >= t.cols {
            return None;
        }
        let cell = t.cell_or_default(addr.row, addr.col);
        let lo = lo.min(cell.flat_len());
        let hi = hi.min(cell.flat_len());
        // Preserve the existing public cell_run_styles ordered/empty contract.
        if lo >= hi || cell.paras.is_empty() {
            return None;
        }
        let (first, from) = cell.resolve_flat(lo);
        let (last, to) = cell.resolve_flat(hi);
        Some(ReadRange {
            story: ReadStory::Cell(cell),
            start: DocCaret {
                block: first,
                pos: from,
            },
            end: DocCaret {
                block: last,
                pos: to,
            },
        })
    }
    fn addressed(model: &'a RichDocModel, selection: DocSelection) -> Option<Self> {
        let (focus, anchor) = super::formatting::endpoints(model, selection)?;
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
                let (start, end) = order(
                    DocCaret {
                        block: paragraph,
                        pos,
                    },
                    DocCaret {
                        block: fixed,
                        pos: byte,
                    },
                );
                Some(Self {
                    story: ReadStory::Region(model.region(region)?),
                    start,
                    end,
                })
            }
            (
                ResolvedDocAddress::Cell { caret, .. },
                ResolvedDocAddress::Cell { caret: fixed, .. },
            ) => {
                let cell = model
                    .block(caret.block)
                    .as_table()?
                    .cell_or_default(caret.row, caret.col);
                let (a, b) = (caret.pos.0.min(fixed.pos.0), caret.pos.0.max(fixed.pos.0));
                let (first, from) = cell.resolve_flat(a);
                let (last, to) = cell.resolve_flat(b);
                Some(Self {
                    story: ReadStory::Cell(cell),
                    start: DocCaret {
                        block: first,
                        pos: from,
                    },
                    end: DocCaret {
                        block: last,
                        pos: to,
                    },
                })
            }
            (focus, anchor) => {
                let (start, end) = order(focus.body_boundary()?, anchor.body_boundary()?);
                if start == end && model.blocks.get(start.block)?.as_paragraph().is_none() {
                    return None;
                }
                Some(Self {
                    story: ReadStory::Body(model),
                    start,
                    end,
                })
            }
        }
    }
}
#[derive(Clone, Copy)]
pub(in crate::rich_doc) enum Sample<'a> {
    Paragraph(ParagraphView<'a>),
    Run {
        paragraph: ParagraphView<'a>,
        raw: &'a RichStyle,
    },
}
impl Sample<'_> {
    pub(in crate::rich_doc) fn projected(self) -> Option<RichStyle> {
        match self {
            Self::Run { paragraph, raw } => Some(paragraph.projected(raw)),
            Self::Paragraph(_) => None,
        }
    }
}
/// One immutable paragraph/run/object-exclusion walk. Legacy vote callbacks can
/// stop on Mixed without allocating a document-sized vector or losing early exit.
fn visit<B>(
    range: ReadRange<'_>,
    observer: impl FnMut(Sample<'_>) -> ControlFlow<B>,
) -> ControlFlow<B> {
    visit_in(range, DocCharacterScope::TextOnly, observer)
}
fn visit_in<B>(
    range: ReadRange<'_>,
    scope: DocCharacterScope,
    mut observer: impl FnMut(Sample<'_>) -> ControlFlow<B>,
) -> ControlFlow<B> {
    for index in range.start.block..=range.end.block.min(range.story.len().saturating_sub(1)) {
        let Some(paragraph) = range.story.paragraph(index) else {
            continue;
        };
        if let ControlFlow::Break(value) = observer(Sample::Paragraph(paragraph)) {
            return ControlFlow::Break(value);
        }
        let Some(text) = paragraph.text else {
            continue;
        };
        let lo = if index == range.start.block {
            range.start.pos
        } else {
            BytePos(0)
        };
        let hi = if index == range.end.block {
            range.end.pos
        } else {
            paragraph.len()
        };
        if lo >= hi {
            continue;
        }
        let objects = if scope == DocCharacterScope::TextOnly {
            crate::rich_doc::fields::ordinary_object_positions(text)
        } else {
            Vec::new()
        };
        for (span, raw) in text.source_runs_in(lo..hi) {
            if text_subranges_excluding_objects(span.start, span.end, &objects).is_empty() {
                continue;
            }
            if let ControlFlow::Break(value) = observer(Sample::Run { paragraph, raw }) {
                return ControlFlow::Break(value);
            }
        }
    }
    ControlFlow::Continue(())
}
pub(in crate::rich_doc) fn legacy_body<B>(
    model: &RichDocModel,
    a: DocCaret,
    b: DocCaret,
    observer: impl FnMut(Sample<'_>) -> ControlFlow<B>,
) -> ControlFlow<B> {
    visit(ReadRange::body(model, a, b), observer)
}
pub(in crate::rich_doc) fn legacy_cell<B>(
    model: &RichDocModel,
    table: usize,
    addr: CellAddr,
    lo: usize,
    hi: usize,
    observer: impl FnMut(Sample<'_>) -> ControlFlow<B>,
) -> Option<ControlFlow<B>> {
    Some(visit(
        ReadRange::cell(model, table, addr, lo, hi)?,
        observer,
    ))
}
pub(in crate::rich_doc) fn query(
    model: &RichDocModel,
    selection: DocSelection,
) -> Option<DocRunFormat> {
    query_in(model, selection, DocCharacterScope::TextOnly)
}
pub(in crate::rich_doc) fn query_in(
    model: &RichDocModel,
    selection: DocSelection,
    scope: DocCharacterScope,
) -> Option<DocRunFormat> {
    let range = ReadRange::addressed(model, selection)?;
    let collapsed = range.start == range.end;
    let mut result = DocRunFormat {
        styles: Vec::new(),
        paragraphs: Vec::new(),
        insertion: None,
        sources: Vec::new(),
        insertion_source: None,
    };
    let _: ControlFlow<()> = visit_in(range, scope, |sample| {
        match sample {
            Sample::Paragraph(p) => result.paragraphs.push(p.effective_props()),
            Sample::Run { paragraph, raw } => {
                result.sources.push(raw.clone());
                result.styles.push(paragraph.projected(raw));
            }
        }
        ControlFlow::Continue(())
    });
    if collapsed {
        let at = model.insertion_format(selection.caret)?;
        result.insertion = Some(
            at.paragraph_formatting()
                .effective_run(at.paragraph(), at.style()),
        );
        result.insertion_source = Some(at);
    }
    Some(result)
}
pub(in crate::rich_doc) fn all_set_in(
    model: &RichDocModel,
    selection: DocSelection,
    format: RunFormat,
    scope: DocCharacterScope,
) -> Option<bool> {
    let range = ReadRange::addressed(model, selection)?;
    Some(
        !visit_in(range, scope, |sample| {
            if let Some(style) = sample.projected()
                && !format.get(&style)
            {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .is_break(),
    )
}

pub(in crate::rich_doc) fn validate(model: &RichDocModel, selection: DocSelection) -> Option<()> {
    ReadRange::addressed(model, selection).map(|_| ())
}

#[cfg(test)]
mod tests;

/// Immutable committed hyperlink range. Equal adjacent destinations form one
/// target inside one paragraph; objects, fields and story boundaries split it.
/// This query never interprets pending insertion formatting as stored text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocLinkTarget {
    selection: DocSelection,
    destination: String,
    revision: u64,
}
impl DocLinkTarget {
    /// Exact original addressed range, independent of the editor selection.
    pub fn selection(&self) -> DocSelection {
        self.selection
    }
    /// Committed effective destination; URL interpretation belongs to the host.
    pub fn destination(&self) -> &str {
        &self.destination
    }
    /// Source revision at query time. Mounted mutation also checks storage identity.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}
impl RichDocModel {
    /// Query the whole committed link at an exact point using its affinity at
    /// boundaries. The maximal same-destination text range can cross run styles,
    /// but never paragraphs, original cells, regions or object placeholders.
    pub fn committed_link_at(&self, address: DocAddress) -> Option<DocLinkTarget> {
        let range = ReadRange::addressed(
            self,
            DocSelection {
                caret: address,
                anchor: None,
            },
        )?;
        if range.start != range.end {
            return None;
        }
        let paragraph = range.story.paragraph(range.start.block)?;
        let text = paragraph.text?;
        let objects: Vec<_> = text.objects().map(|(_, byte, _)| byte.0).collect();
        let mut spans: Vec<(Range<BytePos>, String)> = Vec::new();
        for (span, raw) in text.runs_in(BytePos(0)..text.len()) {
            let Some(destination) = paragraph.projected(raw).link else {
                continue;
            };
            for sub in text_subranges_excluding_objects(span.start, span.end, &objects) {
                if let Some((previous, url)) = spans.last_mut() {
                    if previous.end == sub.start && *url == destination {
                        previous.end = sub.end;
                        continue;
                    }
                }
                spans.push((sub, destination.clone()));
            }
        }
        let (affinity, absolute) = match address {
            DocAddress::Document { affinity, pos, .. }
            | DocAddress::Region { affinity, pos, .. }
            | DocAddress::Cell { affinity, pos, .. } => (affinity, pos),
        };
        let pos = range.start.pos;
        let (span, destination) = spans.into_iter().find(|(s, _)| match affinity {
            Affinity::Downstream => s.start <= pos && pos < s.end,
            Affinity::Upstream => s.start < pos && pos <= s.end,
        })?;
        let map = |p: BytePos| {
            let p = BytePos(absolute.0 - pos.0 + p.0);
            match address {
                DocAddress::Document { block, .. } => DocAddress::Document {
                    block,
                    pos: p,
                    affinity: Affinity::Downstream,
                },
                DocAddress::Cell {
                    table, row, col, ..
                } => DocAddress::Cell {
                    table,
                    row,
                    col,
                    pos: p,
                    affinity: Affinity::Downstream,
                },
                DocAddress::Region { region, block, .. } => DocAddress::Region {
                    region,
                    block,
                    pos: p,
                    affinity: Affinity::Downstream,
                },
            }
        };
        Some(DocLinkTarget {
            selection: DocSelection {
                anchor: Some(map(span.start)),
                caret: map(span.end),
            },
            destination,
            revision: self.version(),
        })
    }
}
