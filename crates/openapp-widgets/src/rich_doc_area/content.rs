//! Prepared document content and its closed local callback programs.
use super::*;
use openapp_text::PageAssignment;

// App document paint callbacks are local programs, not low-level renderers.
// The existing active page/scroll/export CTM stays in place. This transient
// allocation installs only the reserved fragment's origin, once, and inherits
// the current positive paint owner. No arena node, geometry source, preparation
// cache, or low-level renderer is introduced. The existing explicit-allocation
// body is shared with the fixture leaf entry.
struct DocFragmentPaint {
    sizing: openapp_widget::LayoutStyle,
    content: DocFragmentContent,
}
pub(super) enum DocFragmentContent {
    Embed {
        registry: Rc<EmbedRendererRegistry>,
        payload: Rc<dyn std::any::Any>,
    },
    Object {
        renderer: Rc<dyn openapp_text::DocObjectRenderer>,
        payload: Rc<dyn std::any::Any>,
        style: Option<Rc<openapp_text::ObjectPaintCtx>>,
    },
}

pub(super) fn paint_doc_fragment(
    ctx: &mut PaintCtx<'_>,
    content: DocFragmentContent,
    bounds: Rect<Committed>,
) {
    let fragment = DocFragmentPaint {
        sizing: openapp_widget::LayoutStyle::default(),
        content,
    };
    ctx.paint_explicit_allocation(&fragment, bounds);
}

impl Renderable for DocFragmentPaint {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        let local_bounds = Rect::<Local>::new(0.0, 0.0, bounds.size.width, bounds.size.height);
        ctx.with_detached_local_ctx(|local| match &self.content {
            DocFragmentContent::Embed { registry, payload } => registry
                .resolve(payload.as_ref())
                .expect("resolved document renderer disappeared during synchronous paint")
                .paint(payload.as_ref(), local, local_bounds),
            DocFragmentContent::Object {
                renderer,
                payload,
                style,
            } => match style {
                Some(style) => renderer.paint_styled(payload.as_ref(), local, local_bounds, style),
                None => renderer.paint(payload.as_ref(), local, local_bounds),
            },
        });
    }
}

impl openapp_widget::Sizable for DocFragmentPaint {
    fn sizing(&self) -> &openapp_widget::LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut openapp_widget::LayoutStyle {
        &mut self.sizing
    }
}

impl Widget for DocFragmentPaint {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::Sizable::into_layout_style(self)
    }
}

/// Registration slots are copied once; app renderer/payload Rc identity keeps
/// the same opaque callback contract as the native model and its undo snapshots.
pub(super) struct ContentRenderers {
    embeds: Rc<EmbedRendererRegistry>,
    objects: Option<Rc<dyn openapp_text::DocObjectRenderer>>,
}
impl ContentRenderers {
    pub(super) fn new(
        embeds: EmbedRendererRegistry,
        objects: Option<Rc<dyn openapp_text::DocObjectRenderer>>,
    ) -> Self {
        Self {
            embeds: Rc::new(embeds),
            objects,
        }
    }
}
#[path = "content/cell_borders.rs"]
pub(super) mod cell_borders;
#[path = "content/cell_piece_paint.rs"]
mod cell_piece_paint;
#[path = "content/resources.rs"]
mod resources;
use crate::rich_doc_area::cell_row_projection::CellRowProjections;
pub(super) use resources::ContentResources;
use resources::ObjectResource;
pub(super) struct PagedFragmentPaint<'a> {
    pub(super) entry: &'a BlockLayout,
    pub(super) slice: &'a PagedSlice,
    pub(super) column: Rect<Committed>,
    pub(super) setup: PageSetup,
    pub(super) preedit: Option<(&'a LaidOutParagraph, core::ops::Range<usize>)>,
    pub(super) find_band: Option<(DocCaret, DocCaret)>,
    pub(super) squiggles: &'a [openapp_text::MisspelledSpan],
    pub(super) block_flat_start: usize,
    pub(super) table_occurrence: Option<TablePresentation>,
}
pub(super) fn paint_paged_fragment_content(
    ctx: &mut PaintCtx<'_>,
    fragment: PagedFragmentPaint<'_>,
    inputs: &ContentPaintInputs<'_>,
) {
    let PagedFragmentPaint {
        entry,
        slice,
        column,
        setup,
        preedit,
        find_band,
        squiggles,
        block_flat_start,
        table_occurrence,
    } = fragment;
    if entry.shaped().is_some() && slice.line_count == 0 {
        return;
    }
    let line_top = entry.shaped().map_or(0.0, |shaped| {
        slice.text_top(
            preedit
                .as_ref()
                .map_or(shaped.as_ref(), |(paragraph, _)| *paragraph),
        )
    });
    let native_bounds = entry.shaped().and_then(|shaped| {
        paragraph_clip_bounds(
            entry,
            preedit
                .as_ref()
                .map_or(shaped.as_ref(), |(paragraph, _)| *paragraph),
            inputs.resources.paragraph_indents,
        )
    });
    paint_fragment_content(
        ctx,
        FragmentPaint {
            frame: ContentFrame {
                entry,
                source: ContentSource::Body(slice.block_index),
                origin: Point::new(column.origin.x + entry.indent, column.origin.y - line_top),
                width: column.size.width,
                height: column.size.height,
                show_break_markers: false,
            },
            clip: if entry.shaped().is_some() {
                Some(paragraph_fragment_clip(
                    column,
                    setup,
                    slice.column,
                    inputs.resources.paragraph_indents,
                    1.0,
                    native_bounds,
                ))
            } else {
                slice
                    .table_rows
                    .as_ref()
                    .map(|_| table_fragment_clip(column, setup, slice.column, 1.0, entry))
            },
            table_slice: slice.table_rows.as_ref().map(|_| TableFragment {
                slice,
                occurrence: table_occurrence,
            }),
            first_fragment: slice.first_line == 0 && slice.source_start == 0,
            native_lines: Some(slice.first_line..slice.first_line.saturating_add(slice.line_count)),
            marker_x: paragraph_marker_x(column.origin.x, entry.marker_origin_x()),
            preedit,
            paragraph_selection: None,
            find_band,
            squiggles,
            block_flat_start,
            spelling_color: None,
            // Existing paged committed-object input is retained through extraction.
            paint_objects: true,
        },
        inputs,
    );
}

pub(super) struct PreparedContentBlock {
    source: ContentSource,
    layout: BlockLayout,
    resources: ContentResources,
}
impl PreparedContentBlock {
    pub(super) fn original_block(&self) -> BlockId {
        self.layout.id
    }
}

/// Immutable prepared values only. It retains no widget, handle, reactive
/// model, layout owner or model borrow, and is paintable after their destruction.
pub(super) struct DocContentSnapshot {
    entries: Vec<PreparedContentBlock>,
    pages: Vec<PageAssignment>,
    // Original physical start of this already accepted request's frozen range.
    // Local thumbnail page zero must retain the source document's real page.
    // The field painter consumes this with its frozen accepted glyph receipt.
    page_start: usize,
    fields: Option<openapp_text::PreparedDocFields>,
    setup: PageSetup,
    direction: openapp_geo::LayoutDirection,
    theme: openapp_style::RichDocAreaTheme,
    renderers: ContentRenderers,
    page_blocks: Vec<Vec<Option<usize>>>,
    region_blocks: Vec<[Vec<usize>; 2]>,
    note_blocks: Vec<Vec<Vec<usize>>>,
    pub(super) page_labels: Vec<FrozenPageLabel>,
}
/// Optional print decoration in the same native paper frame as the content.
pub(super) struct FrozenPageLabel {
    pub(super) origin: Point<Local>,
    pub(super) paragraph: LaidOutParagraph,
}
// One current native paragraph resource carrier for live and detached replay.
// Callers freeze before any application paint callback; this owns no model borrow.
pub(super) fn prepare_region_blocks(
    model: &RichDocModel,
    region: openapp_text::RegionId,
    prepared: &[BlockLayout],
) -> Vec<PreparedContentBlock> {
    let source = model.region(region).expect("current native region source");
    prepared
        .iter()
        .map(|entry| {
            let paragraph = source
                .paragraphs()
                .iter()
                .find(|paragraph| paragraph.id() == entry.id)
                .expect("current native region paragraph");
            PreparedContentBlock {
                source: ContentSource::Region {
                    region,
                    block: entry.id,
                },
                layout: entry.clone(),
                resources: ContentResources::from_paragraph(model, region, paragraph, entry),
            }
        })
        .collect()
}

/// Same original payload/native resource carrier for the ONE active copy.
/// The common accepted scope projects resolved original entries; existing byte
/// mapping moves original object offsets without changing object ordinal/ID/Rc.
pub(super) fn prepare_region_blocks_current(
    model: &RichDocModel,
    region: openapp_text::RegionId,
    entries: &[BlockLayout],
    accepted: &super::preedit_cache::PreparedPreeditParagraph,
) -> Option<Vec<PreparedContentBlock>> {
    let super::preedit_cache::PreparedPreeditScope::Region(scope) = &accepted.scope else {
        return None;
    };
    if scope.source != region {
        return None;
    }
    let projected = scope.project_entries(entries, &accepted.shaped, &accepted.objects)?;
    let mut blocks = prepare_region_blocks(model, region, &projected);
    for block in &mut blocks {
        if block.layout.id != scope.paragraph {
            continue;
        }
        block.resources.current_objects(&accepted.objects);
    }
    Some(blocks)
}

pub(super) fn prepare_note_blocks_current(
    model: &RichDocModel,
    note: &openapp_text::DocNoteFragment,
    prepared: &super::preedit_cache::PreparedPreeditParagraph,
) -> Option<Vec<PreparedContentBlock>> {
    let projected =
        super::region_geometry::project_note_current_entries(note.entries(), note, prepared)?;
    let mut blocks = prepare_region_blocks(model, note.source().region_id(), &projected);
    let super::preedit_cache::PreparedPreeditScope::Region(scope) = &prepared.scope else {
        return None;
    };
    for block in &mut blocks {
        if block.layout.id == scope.paragraph {
            block.resources.current_objects(&prepared.objects);
        }
    }
    Some(blocks)
}

fn region_block_band(
    block: &PreparedContentBlock,
    rect: Rect<Local>,
    preview: Option<&LaidOutParagraph>,
) -> Rect<Local> {
    Rect::new(
        rect.origin.x,
        rect.origin.y + block.layout.y,
        rect.size.width,
        preview.map_or(block.layout.height, LaidOutParagraph::height),
    )
}

pub(super) fn region_block_clip(
    block: &PreparedContentBlock,
    rect: Rect<Local>,
    setup: PageSetup,
    preview: Option<&LaidOutParagraph>,
) -> Rect<Local> {
    let shape = preview.or_else(|| block.layout.shaped().map(|shape| shape.as_ref()));
    let native_bounds = shape.and_then(|shape| {
        paragraph_clip_bounds(&block.layout, shape, block.resources.paragraph_indents)
    });
    paragraph_region_clip(
        region_block_band(block, rect, preview),
        setup,
        block.resources.paragraph_indents,
        1.0,
        native_bounds,
    )
}

pub(super) struct RegionPaintContext<'a> {
    pub(super) native_lines: Option<core::ops::Range<usize>>,
    pub(super) spelling: Option<(&'a [openapp_text::MisspelledSpan], usize)>,
    pub(super) theme: &'a openapp_style::RichDocAreaTheme,
    pub(super) renderers: &'a ContentRenderers,
    pub(super) direction: openapp_geo::LayoutDirection,
    pub(super) paragraph_selection: Option<core::ops::Range<usize>>,
    pub(super) preedit: Option<(&'a LaidOutParagraph, core::ops::Range<usize>)>,
    pub(super) fields: Option<&'a openapp_text::PreparedDocFields>,
    pub(super) physical_page: Option<usize>,
    pub(super) region_role: Option<openapp_text::PageRegionRole>,
    pub(super) field_column: Option<u32>,
    pub(super) preedit_map: Option<super::preedit_cache::NativePreeditByteMap>,
}

pub(super) fn paint_region_block(
    ctx: &mut PaintCtx<'_>,
    region: openapp_text::RegionId,
    rect: Rect<Local>,
    block: &PreparedContentBlock,
    setup: PageSetup,
    paint: RegionPaintContext<'_>,
) {
    let RegionPaintContext {
        native_lines,
        spelling,
        theme,
        renderers,
        direction,
        paragraph_selection,
        preedit,
        fields,
        physical_page,
        region_role,
        field_column,
        preedit_map,
    } = paint;
    let ContentSource::Region {
        region: owner,
        block: id,
    } = block.source
    else {
        unreachable!("region source carrier")
    };
    assert!(
        owner == region && id == block.layout.id,
        "native occurrence/source identity"
    );
    let entry = &block.layout;
    let native = region_block_band(block, rect, preedit.as_ref().map(|(shape, _)| *shape));
    let band = Rect::new(
        native.origin.x,
        native.origin.y,
        native.size.width,
        native.size.height,
    );
    let native_bounds = entry.shaped().and_then(|shape| {
        paragraph_clip_bounds(entry, shape.as_ref(), block.resources.paragraph_indents)
    });
    let inputs = ContentPaintInputs {
        theme,
        parts: None,
        renderers,
        resources: &block.resources,
        selection: None,
        selected_block: None,
        outline: None,
        in_cell_edit: None,
        cell_preedit: None,
        cell_selection: None,
        find_cell_band: None,
        direction,
        fields,
        physical_page,
        region_role,
        field_column,
        preedit_map,
    };
    let clip = paragraph_region_clip(
        band,
        setup,
        block.resources.paragraph_indents,
        1.0,
        native_bounds,
    );
    let clip = if let Some(lines) = &native_lines {
        let Some(shape) = entry.shaped() else {
            return;
        };
        if lines.is_empty() || lines.end > shape.line_count() {
            return;
        }
        let top = band.origin.y + shape.line_box(lines.start).0;
        let (last, height) = shape.line_box(lines.end - 1);
        let Some(clip) = clip.intersection(Rect::new(
            clip.origin.x,
            top,
            clip.size.width,
            band.origin.y + last + height - top,
        )) else {
            return;
        };
        clip
    } else {
        clip
    };
    paint_fragment_content(
        ctx,
        FragmentPaint {
            frame: ContentFrame {
                entry,
                source: block.source,
                origin: Point::new(band.origin.x + entry.indent, band.origin.y),
                width: band.size.width,
                height: band.size.height,
                show_break_markers: false,
            },
            clip: Some(clip),
            table_slice: None,
            first_fragment: native_lines.as_ref().is_none_or(|lines| lines.start == 0),
            native_lines,
            marker_x: paragraph_marker_x(band.origin.x, entry.marker_origin_x()),
            preedit,
            paragraph_selection,
            find_band: None,
            squiggles: spelling.map_or(&[], |value| value.0),
            block_flat_start: spelling.map_or(0, |value| value.1),
            spelling_color: None,
            paint_objects: true,
        },
        &inputs,
    );
}

impl DocContentSnapshot {
    /// Freeze only requested pages and their referenced blocks. A thumbnail
    /// never clones the rest of the document; a full capture requests all pages.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn from_prepared(
        model: &RichDocModel,
        index: &DocLayoutIndex,
        layout: &DocPageLayout,
        range: core::ops::Range<usize>,
        selected_entries: Option<&[usize]>,
        theme: &openapp_style::RichDocAreaTheme,
        embeds: &EmbedRendererRegistry,
        objects: Option<Rc<dyn openapp_text::DocObjectRenderer>>,
    ) -> Result<Self, openapp_text::DocPreparationError> {
        if let Some(error) = layout.preparation_error() {
            return Err(*error);
        }
        let start = range.start.min(layout.pages().len());
        let end = range.end.min(layout.pages().len()).max(start);
        let pages = layout.pages()[start..end].to_vec();
        let allowed = selected_entries.map(|selected| {
            selected
                .iter()
                .copied()
                .collect::<std::collections::HashSet<_>>()
        });
        let original: std::collections::HashMap<_, _> = index
            .entries()
            .iter()
            .enumerate()
            .map(|(i, entry)| (entry.id, (i, entry)))
            .collect();
        let mut entries = Vec::new();
        let mut page_blocks = Vec::new();
        let mut region_blocks = Vec::new();
        let mut note_blocks = Vec::new();
        for (ordinal, page) in pages.iter().enumerate() {
            let mut selected = Vec::new();
            for (slice, top) in page.placed_slices() {
                let Some(&(source_index, base)) = original.get(&slice.block) else {
                    selected.push(None);
                    continue;
                };
                if allowed
                    .as_ref()
                    .is_some_and(|allowed| !allowed.contains(&source_index))
                {
                    selected.push(None);
                    continue;
                }
                let entry = page.prepared_layout(slice).unwrap_or(base);
                let placed = PagedSlice {
                    block_index: source_index,
                    prepared: page.prepared_layout_shared(slice).cloned(),
                    source_start: slice.source_start,
                    column_rect: page
                        .slice_column_rect(slice)
                        .expect("native fragment frame"),
                    native_setup: page
                        .slice_page_setup(slice)
                        .expect("native frame setup")
                        .clone(),
                    page: ordinal,
                    column: slice.column,
                    col_top: top,
                    height: slice.height,
                    first_line: slice.first_line,
                    line_count: slice.line_count,
                    table_rows: slice.table_rows.clone(),
                    repeated_table_rows: slice.repeated_table_rows.clone(),
                    table_pieces: slice.table_pieces.clone(),
                };
                let resources =
                    ContentResources::for_fragment(model, source_index, entry, &placed)?;
                selected.push(Some(entries.len()));
                entries.push(PreparedContentBlock {
                    source: ContentSource::Body(source_index),
                    layout: entry.clone(),
                    resources,
                });
            }
            page_blocks.push(selected);
            let mut roles: [Vec<usize>; 2] = Default::default();
            for (slot, role) in [
                openapp_text::PageRegionRole::Header,
                openapp_text::PageRegionRole::Footer,
            ]
            .into_iter()
            .enumerate()
            {
                if let Some((region, _, prepared)) = page.region_layout(role) {
                    let blocks = prepare_region_blocks(model, region, prepared);
                    roles[slot] = (entries.len()..entries.len() + blocks.len()).collect();
                    entries.extend(blocks);
                }
            }
            region_blocks.push(roles);
            let mut placed = Vec::new();
            for note in page.notes() {
                let blocks =
                    prepare_region_blocks(model, note.source().region_id(), note.entries());
                placed.push((entries.len()..entries.len() + blocks.len()).collect());
                entries.extend(blocks);
            }
            note_blocks.push(placed);
        }
        Ok(Self {
            entries,
            pages,
            page_start: start,
            fields: layout.prepared_fields(start..end),
            setup: layout.setup(),
            direction: index.window_direction(),
            theme: theme.clone(),
            renderers: ContentRenderers::new(embeds.clone(), objects),
            page_blocks,
            region_blocks,
            note_blocks,
            page_labels: Vec::new(),
        })
    }

    pub(super) fn page_assignments(&self) -> &[PageAssignment] {
        &self.pages
    }
    pub(super) fn physical_page_size(&self) -> Size {
        self.physical_page_size_at(0).unwrap_or(Size {
            width: self.setup.page_width,
            height: self.setup.page_height,
        })
    }
    pub(super) fn physical_page_size_at(&self, page: usize) -> Option<Size> {
        let setup = self.pages.get(page)?.page_setup();
        Some(Size {
            width: setup.page_width,
            height: setup.page_height,
        })
    }
    fn for_each_paragraph(&self, mut add: impl FnMut(&openapp_text::LaidOutParagraph)) {
        if let Some(fields) = &self.fields {
            fields.for_each_paragraph(&mut add);
        }
        for label in &self.page_labels {
            add(&label.paragraph);
        }
        for page in &self.pages {
            for note in page.notes() {
                if let Some(shape) = note.label().and_then(|label| label.paragraph()) {
                    add(shape);
                }
            }
        }
        for block in &self.entries {
            if let Some(shape) = block.layout.shaped() {
                add(shape);
            }
            if let Some((_, shape)) = &block.layout.marker {
                add(shape);
            }
            if let BlockLayoutKind::Table(rows) = &block.layout.kind {
                for row in rows {
                    for cell in &row.cells {
                        for paragraph in &cell.paras {
                            add(&paragraph.shaped);
                            if let Some((_, shape)) = &paragraph.marker {
                                add(shape);
                            }
                        }
                    }
                }
            }
        }
    }
    pub(super) fn unresolved_codepoints(&self) -> Vec<char> {
        let mut result = Vec::new();
        self.for_each_paragraph(|shape| result.extend_from_slice(shape.unresolved_codepoints()));
        result.sort_unstable();
        result.dedup();
        result
    }
    pub(super) fn font_families(&self) -> Vec<String> {
        let mut result = Vec::new();
        self.for_each_paragraph(|shape| result.extend(shape.font_families()));
        result.sort_unstable();
        result.dedup();
        result
    }

    // Reuse native clipboard/field/inline-object semantics for the source-text
    // alternative. Capture only sources retained by this range, once per block.
    pub(super) fn source_text(&self, model: &RichDocModel) -> String {
        use openapp_text::{Affinity, DocAddress, DocBlock, DocSelection};
        let mut seen = std::collections::HashSet::new();
        let mut lines = Vec::new();
        for entry in &self.entries {
            let key = match entry.source {
                ContentSource::Body(i) => (None, model.block(i).id()),
                ContentSource::Region { region, block } => (Some(region), block),
            };
            if !seen.insert(key) {
                continue;
            }
            let selection = match entry.source {
                ContentSource::Body(i) => match model.block(i) {
                    DocBlock::Paragraph(p) => {
                        let address = |byte| DocAddress::Document {
                            block: p.id(),
                            pos: BytePos(byte),
                            affinity: Affinity::Downstream,
                        };
                        Some(
                            DocSelection::new(address(p.text().as_str().len()))
                                .with_anchor(Some(address(0))),
                        )
                    }
                    DocBlock::Embed(embed) => {
                        if let Some(node) = self
                            .renderers
                            .embeds
                            .resolve(embed.payload().as_ref())
                            .and_then(|renderer| renderer.accessibility(embed.payload().as_ref()))
                        {
                            if let Some(name) = node.name {
                                lines.push(name);
                            }
                            if let Some(value) = node.value {
                                lines.push(value);
                            }
                        }
                        None
                    }
                    DocBlock::Table(table) => {
                        for row in 0..table.rows() {
                            for col in 0..table.cols() {
                                let cell = table.cell_or_default(row, col);
                                let address = |byte| DocAddress::Cell {
                                    table: table.id(),
                                    row: table.row_id(row).expect("source row"),
                                    col: table.col_id(col).expect("source column"),
                                    pos: BytePos(byte),
                                    affinity: Affinity::Downstream,
                                };
                                let selection = DocSelection::new(address(cell.flat_text().len()))
                                    .with_anchor(Some(address(0)));
                                if let Some(clip) = model.slice_selection_with_fields(
                                    selection,
                                    self.fields.as_ref(),
                                    Some(self.page_start),
                                ) {
                                    lines.push(
                                        clip.transfer(|payload| {
                                            object_alt_text(
                                                self.renderers.objects.as_deref(),
                                                payload,
                                            )
                                        })
                                        .plain,
                                    );
                                }
                            }
                        }
                        None
                    }
                    _ => {
                        lines.push(model.block_flat_text(i));
                        None
                    }
                },
                ContentSource::Region { region, block } => model
                    .region(region)
                    .and_then(|source| source.paragraphs().iter().find(|p| p.id() == block))
                    .map(|p| {
                        let address = |byte| DocAddress::Region {
                            region,
                            block,
                            pos: BytePos(byte),
                            affinity: Affinity::Downstream,
                        };
                        DocSelection::new(address(p.text().as_str().len()))
                            .with_anchor(Some(address(0)))
                    }),
            };
            if let Some(clip) = selection.and_then(|selection| {
                model.slice_selection_with_fields(
                    selection,
                    self.fields.as_ref(),
                    Some(self.page_start),
                )
            }) {
                lines.push(
                    clip.transfer(|payload| {
                        object_alt_text(self.renderers.objects.as_deref(), payload)
                    })
                    .plain,
                );
            }
        }
        lines.join("\n")
    }

    pub(super) fn paint_page(
        &self,
        ctx: &mut PaintCtx<'_>,
        page: usize,
        dst: Rect<Committed>,
    ) -> bool {
        let Some(assignment) = self.pages.get(page) else {
            return false;
        };
        let setup = assignment.page_setup();
        if !(dst.size.width > 0.0
            && dst.size.height > 0.0
            && setup.page_width > 0.0
            && setup.page_height > 0.0)
        {
            return false;
        }
        ctx.painter.save();
        ctx.painter.translate(dst.origin.x, dst.origin.y);
        ctx.painter.scale(
            dst.size.width / setup.page_width,
            dst.size.height / setup.page_height,
        );
        ctx.painter
            .clip_rect(Rect::new(0.0, 0.0, setup.page_width, setup.page_height));
        if ctx.target == openapp_widget::PaintTarget::Print
            && let Some(fields) = &self.fields
        {
            fields.for_each_destination(|destination| {
                if destination.page() == self.page_start + page {
                    let point = destination.point();
                    ctx.painter
                        .annotate_destination(Point::new(point.x, point.y), destination.key());
                }
            });
        }
        paint_column_rules(ctx, &assignment.column_rule_bands());
        for (slot, role) in [
            openapp_text::PageRegionRole::Header,
            openapp_text::PageRegionRole::Footer,
        ]
        .into_iter()
        .enumerate()
        {
            if let Some((region, rect, _)) = assignment.region_layout(role) {
                for &index in &self.region_blocks[page][slot] {
                    paint_region_block(
                        ctx,
                        region,
                        rect,
                        &self.entries[index],
                        setup.clone(),
                        RegionPaintContext {
                            native_lines: None,
                            spelling: None,
                            theme: &self.theme,
                            renderers: &self.renderers,
                            direction: self.direction,
                            paragraph_selection: None,
                            preedit: None,
                            fields: self.fields.as_ref(),
                            physical_page: Some(self.page_start + page),
                            region_role: Some(role),
                            field_column: None,
                            preedit_map: None,
                        },
                    );
                }
            }
        }
        for (ordinal, (slice, top)) in assignment.placed_slices().enumerate() {
            let Some(index) = self.page_blocks[page][ordinal] else {
                continue;
            };
            let block = &self.entries[index];
            let Some(column) = assignment.slice_column_rect(slice) else {
                continue;
            };
            let Some(source_index) = block.source.body_index() else {
                continue;
            };
            let placed = PagedSlice {
                block_index: source_index,
                prepared: assignment.prepared_layout_shared(slice).cloned(),
                source_start: slice.source_start,
                column_rect: column,
                native_setup: assignment
                    .slice_page_setup(slice)
                    .expect("native frame setup")
                    .clone(),
                page,
                column: slice.column,
                col_top: top,
                height: slice.height,
                first_line: slice.first_line,
                line_count: slice.line_count,
                table_rows: slice.table_rows.clone(),
                repeated_table_rows: slice.repeated_table_rows.clone(),
                table_pieces: slice.table_pieces.clone(),
            };
            let inputs = ContentPaintInputs {
                theme: &self.theme,
                parts: None,
                renderers: &self.renderers,
                resources: &block.resources,
                selection: None,
                selected_block: None,
                outline: None,
                in_cell_edit: None,
                cell_preedit: None,
                cell_selection: None,
                find_cell_band: None,
                direction: self.direction,
                fields: self.fields.as_ref(),
                physical_page: Some(self.page_start + page),
                region_role: None,
                field_column: Some(slice.column),
                preedit_map: None,
            };
            paint_paged_fragment_content(
                ctx,
                PagedFragmentPaint {
                    entry: &block.layout,
                    slice: &placed,
                    setup: placed.native_setup.clone(),
                    column: Rect::new(
                        column.origin.x,
                        column.origin.y + top,
                        column.size.width,
                        slice.height,
                    ),
                    preedit: None,
                    find_band: None,
                    squiggles: &[],
                    block_flat_start: 0,
                    table_occurrence: None,
                },
                &inputs,
            );
        }
        for (ordinal, note) in assignment.notes().iter().enumerate() {
            paint_note_marks(ctx, note, self.theme.rule);
            for (&index, window) in self.note_blocks[page][ordinal].iter().zip(note.windows()) {
                paint_region_block(
                    ctx,
                    note.source().region_id(),
                    note.rect(),
                    &self.entries[index],
                    setup.clone(),
                    RegionPaintContext {
                        native_lines: Some(
                            window.first_line..window.first_line + window.line_count,
                        ),
                        spelling: None,
                        theme: &self.theme,
                        renderers: &self.renderers,
                        direction: self.direction,
                        paragraph_selection: None,
                        preedit: None,
                        fields: self.fields.as_ref(),
                        physical_page: Some(self.page_start + page),
                        region_role: None,
                        field_column: None,
                        preedit_map: None,
                    },
                );
            }
        }
        if let Some(label) = self.page_labels.get(page) {
            ctx.painter
                .draw_paragraph(&label.paragraph, Point::new(label.origin.x, label.origin.y));
        }
        ctx.painter.restore();
        true
    }
}

/// The document parts a mounted editor paints with (the rule and the embed
/// placeholder); a detached content snapshot paints their stock look.
pub(super) struct DocPaintParts {
    /// [`RichDocArea::rule_style`].
    pub(super) rule: HairlineStyle,
    /// [`RichDocArea::embed_placeholder_style`], as the surface it paints.
    pub(super) embed_placeholder: openapp_widget::SurfaceStyle,
}

/// The horizontal rule's stock thickness (logical px).
pub(super) const RULE_THICKNESS: f32 = 1.5;

pub(super) struct ContentPaintInputs<'a> {
    pub(super) theme: &'a openapp_style::RichDocAreaTheme,
    /// The mounted editor's parts; `None` paints the stock look.
    pub(super) parts: Option<&'a DocPaintParts>,
    pub(super) renderers: &'a ContentRenderers,
    pub(super) resources: &'a ContentResources,
    pub(super) selection: Option<(DocCaret, DocCaret)>,
    pub(super) selected_block: Option<usize>,
    pub(super) outline: Option<BlockOutline>,
    pub(super) in_cell_edit: InCellEditPaint,
    pub(super) cell_preedit: Option<super::paint::CellPreeditInput<'a>>,
    pub(super) cell_selection: Option<&'a Selection2D>,
    pub(super) find_cell_band: Option<(usize, u32, u32, usize, usize)>,
    pub(super) direction: openapp_geo::LayoutDirection,
    pub(super) fields: Option<&'a openapp_text::PreparedDocFields>,
    pub(super) physical_page: Option<usize>,
    pub(super) region_role: Option<openapp_text::PageRegionRole>,
    pub(super) field_column: Option<u32>,
    pub(super) preedit_map: Option<super::preedit_cache::NativePreeditByteMap>,
}

#[derive(Clone, Copy)]
pub(super) enum ContentSource {
    Body(usize),
    Region {
        region: openapp_text::RegionId,
        block: BlockId,
    },
}
impl ContentSource {
    fn body_index(self) -> Option<usize> {
        match self {
            Self::Body(block) => Some(block),
            Self::Region { .. } => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ContentFrame<'a> {
    pub(super) entry: &'a BlockLayout,
    pub(super) source: ContentSource,
    pub(super) origin: Point<Committed>,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) show_break_markers: bool,
}

/// Prepared paragraph overlays. The host supplies its existing clip and ink
/// inputs; this transient value owns no session, model or geometry cache.
#[derive(Clone, Copy)]
pub(super) struct TableFragment<'a> {
    slice: &'a PagedSlice,
    occurrence: Option<TablePresentation>,
}
pub(super) struct FragmentPaint<'a> {
    pub(super) frame: ContentFrame<'a>,
    pub(super) clip: Option<Rect<Committed>>,
    /// Assigned original rows only; absent on continuous content/paragraphs.
    pub(super) table_slice: Option<TableFragment<'a>>,
    pub(super) first_fragment: bool,
    pub(super) native_lines: Option<core::ops::Range<usize>>,
    pub(super) marker_x: f32,
    pub(super) preedit: Option<(&'a LaidOutParagraph, core::ops::Range<usize>)>,
    pub(super) paragraph_selection: Option<core::ops::Range<usize>>,
    pub(super) find_band: Option<(DocCaret, DocCaret)>,
    pub(super) squiggles: &'a [openapp_text::MisspelledSpan],
    pub(super) block_flat_start: usize,
    pub(super) spelling_color: Option<Color>,
    pub(super) paint_objects: bool,
}

/// One signed marker projection for continuous, paged and cell content.
pub(super) fn paragraph_marker_x(content_x: f32, marker_x: f32) -> f32 {
    content_x + marker_x
}

/// Signed paragraph ink may use the gutter, bounded by paper and neighboring
/// column content. Live dirty-band admission and detached replay share this
/// projection; the vertical fragment clip and table clips remain exact.
pub(super) fn paragraph_clip_bounds(
    entry: &BlockLayout,
    shaped: &LaidOutParagraph,
    indents: openapp_text::ParagraphIndents,
) -> Option<(f32, f32)> {
    let project = |origin: f32, (left, right): (f32, f32)| {
        let shift = |x| {
            (f64::from(origin) + f64::from(x)).clamp(-f64::from(f32::MAX), f64::from(f32::MAX))
                as f32
        };
        (shift(left), shift(right))
    };
    let text = (indents.normalized().first_line != 0.0)
        .then(|| project(entry.indent, shaped.content_horizontal_bounds()));
    // Custom labels may hang into the free margin. Extend the same signed
    // clip used by paragraph ink; paper and neighboring columns still bound it.
    if entry.list_marker.is_some()
        && let Some((_, marker)) = &entry.marker
    {
        let (left, right) = project(entry.marker_origin_x(), marker.content_horizontal_bounds());
        Some(text.map_or((left, right), |(l, r)| (left.min(l), right.max(r))))
    } else {
        text
    }
}

/// `column` is in view coordinates; `setup` and `native_bounds` are unscaled
/// paragraph/page points. Apply the view scale exactly once.
pub(super) fn table_fragment_clip<S: Copy>(
    column: Rect<S>,
    setup: PageSetup,
    column_index: u32,
    scale: f32,
    entry: &BlockLayout,
) -> Rect<S> {
    let BlockLayoutKind::Table(rows) = &entry.kind else {
        return column;
    };
    let Some((left, right)) =
        TableColumns::new(rows, openapp_geo::LayoutDirection::Ltr).map(|columns| columns.extent())
    else {
        return column;
    };
    let Some(source) = setup.column_rect(column_index) else {
        return column;
    };
    let previous = column_index
        .checked_sub(1)
        .and_then(|i| setup.column_rect(i))
        .map_or(0.0, |r| r.origin.x + r.size.width);
    let next = column_index
        .checked_add(1)
        .and_then(|i| setup.column_rect(i))
        .map_or(setup.page_width, |r| r.origin.x);
    signed_paragraph_clip(
        column,
        source,
        previous,
        next,
        openapp_text::ParagraphIndents::default(),
        scale,
        Some((left, right)),
    )
}

pub(super) fn paragraph_fragment_clip(
    column: Rect<Committed>,
    setup: PageSetup,
    column_index: u32,
    indents: openapp_text::ParagraphIndents,
    scale: f32,
    native_bounds: Option<(f32, f32)>,
) -> Rect<Committed> {
    let Some(source) = setup.column_rect(column_index) else {
        return column;
    };
    let previous_right = column_index
        .checked_sub(1)
        .and_then(|i| setup.column_rect(i))
        .map_or(0.0, |rect| rect.origin.x + rect.size.width);
    let next_left = column_index
        .checked_add(1)
        .and_then(|i| setup.column_rect(i))
        .map_or(setup.page_width, |rect| rect.origin.x);
    signed_paragraph_clip(
        column,
        source,
        previous_right,
        next_left,
        indents,
        scale,
        native_bounds,
    )
}

pub(super) fn paragraph_region_clip<S: Copy>(
    column: Rect<S>,
    setup: PageSetup,
    indents: openapp_text::ParagraphIndents,
    scale: f32,
    native_bounds: Option<(f32, f32)>,
) -> Rect<S> {
    let source = Rect::new(setup.margin_left, 0.0, setup.content_width(), 0.0);
    signed_paragraph_clip(
        column,
        source,
        0.0,
        setup.page_width,
        indents,
        scale,
        native_bounds,
    )
}

fn signed_paragraph_clip<S: Copy>(
    column: Rect<S>,
    source: Rect<Local>,
    previous_right: f32,
    next_left: f32,
    indents: openapp_text::ParagraphIndents,
    scale: f32,
    native_bounds: Option<(f32, f32)>,
) -> Rect<S> {
    let indents = indents.normalized();
    let scale = f64::from(scale);
    let native_left = native_bounds.map_or(0.0, |(left, _)| -f64::from(left));
    let native_right = native_bounds.map_or(0.0, |(_, right)| {
        f64::from(right) - f64::from(source.size.width)
    });
    let left = (-f64::from(indents.left)).max(native_left).max(0.0) * scale;
    let right = (-f64::from(indents.right)).max(native_right).max(0.0) * scale;
    // Both requested overflow and paper/neighbor limits use the same view scale.
    let left = left.min((f64::from(source.origin.x) - f64::from(previous_right)).max(0.0) * scale);
    let right = right.min(
        (f64::from(next_left) - f64::from(source.origin.x) - f64::from(source.size.width)).max(0.0)
            * scale,
    );
    if left == 0.0 && right == 0.0 {
        return column;
    }
    Rect::new(
        (column.origin.x as f64 - left).clamp(-(f32::MAX as f64), f32::MAX as f64) as f32,
        column.origin.y,
        (column.size.width as f64 + left + right).min(f32::MAX as f64) as f32,
        column.size.height,
    )
}

/// One cell text origin for common paint and native placeholder hit placement.
pub(super) fn cell_padded_origin<S: Copy>(
    table: Point<S>,
    row_top: f32,
    cell: &openapp_text::TableCellLayout,
) -> Point<S> {
    Point::new(
        table.x + cell.display_x() + cell.content_insets().left,
        table.y + row_top + cell.content_insets().top + cell.content_origin,
    )
}
pub(super) fn cell_paragraph_origin<S: Copy>(
    padded: Point<S>,
    paragraph: &openapp_text::TableCellParaLayout,
    provisional_shift: f32,
) -> Point<S> {
    Point::new(
        padded.x + paragraph.indent,
        padded.y + paragraph.y + provisional_shift,
    )
}

/// Body and cell stories paint the same prepared marker shape.
fn paint_native_lines(
    ctx: &mut PaintCtx<'_>,
    shape: &LaidOutParagraph,
    origin: Point<Committed>,
    lines: core::ops::Range<usize>,
) {
    for line in lines {
        if let Some(program) = shape.recorded_line(line) {
            ctx.painter.draw_recorded_paragraph(&program, origin);
        }
    }
}
fn native_line_bytes(
    shape: &LaidOutParagraph,
    lines: core::ops::Range<usize>,
) -> Option<core::ops::Range<usize>> {
    let end = lines.end.min(shape.line_count());
    (lines.start < end).then(|| shape.line_range(lines.start).start..shape.line_range(end - 1).end)
}
fn paint_links(
    ctx: &mut PaintCtx<'_>,
    shape: &LaidOutParagraph,
    origin: Point<Committed>,
    links: &[resources::LinkResource],
) {
    paint_links_in_range(ctx, shape, origin, links, None);
}
fn paint_links_in_range(
    ctx: &mut PaintCtx<'_>,
    shape: &LaidOutParagraph,
    origin: Point<Committed>,
    links: &[resources::LinkResource],
    owned: Option<core::ops::Range<usize>>,
) {
    if ctx.target != openapp_widget::PaintTarget::Print {
        return;
    }
    for link in links {
        let range = owned.as_ref().map_or_else(
            || link.range.clone(),
            |owned| link.range.start.max(owned.start)..link.range.end.min(owned.end),
        );
        if range.start >= range.end {
            continue;
        }
        for rect in shape.selection_rects(range) {
            if rect.size.width > 0.0 && rect.size.height > 0.0 {
                ctx.painter.annotate_link(
                    Rect::new(
                        origin.x + rect.origin.x,
                        origin.y + rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ),
                    &link.url,
                );
            }
        }
    }
}

fn paint_list_marker(
    ctx: &mut PaintCtx<'_>,
    marker: Option<&(String, Rc<LaidOutParagraph>)>,
    origin: Point<Committed>,
) {
    if let Some((_, shaped)) = marker {
        ctx.painter.draw_paragraph(shaped.as_ref(), origin);
    }
}

/// The content walk for a real page fragment or a continuous entry (no clip).
/// Live chrome remains in the callers, outside this content receiver.
pub(super) fn paint_fragment_content(
    ctx: &mut PaintCtx<'_>,
    fragment: FragmentPaint<'_>,
    inputs: &ContentPaintInputs<'_>,
) {
    let frame = fragment.frame;
    let entry = frame.entry;
    let block = frame.source.body_index();
    let origin = frame.origin;
    let th = inputs.theme;
    if let Some(clip) = fragment.clip {
        ctx.painter.save();
        ctx.painter.clip_rect(clip);
    }
    if fragment.first_fragment {
        paint_list_marker(
            ctx,
            entry.marker.as_ref(),
            Point::new(fragment.marker_x, origin.y),
        );
    }
    let mut object_outline = None;
    if let Some(shaped) = entry.shaped() {
        let glyph_shaped = fragment
            .preedit
            .as_ref()
            .map_or(shaped.as_ref(), |(paragraph, _)| *paragraph);
        let selection = fragment
            .preedit
            .is_none()
            .then(|| {
                fragment.paragraph_selection.clone().or_else(|| {
                    let (block, (start, end)) = (block?, inputs.selection?);
                    if block < start.block || block > end.block {
                        return None;
                    }
                    let lo = if block == start.block { start.pos.0 } else { 0 };
                    let hi = if block == end.block {
                        end.pos.0
                    } else {
                        shaped.text_byte_len()
                    };
                    (lo < hi).then_some(lo..hi)
                })
            })
            .flatten();
        if let Some(range) = selection {
            crate::editor::paint_editing_layers(
                ctx,
                crate::editor::EditingLayer::Selection(shaped, range, origin, th.selection),
            );
        }
        if let (Some(block), Some((start, end))) = (block, fragment.find_band) {
            if block >= start.block && block <= end.block {
                let lo = if block == start.block { start.pos.0 } else { 0 };
                let hi = if block == end.block {
                    end.pos.0
                } else {
                    shaped.text_byte_len()
                };
                if lo < hi {
                    let ranges = inputs
                        .preedit_map
                        .map_or([Some(lo..hi), None], |map| map.current_ranges(lo..hi));
                    for range in ranges.into_iter().flatten() {
                        crate::editor::paint_editing_layers(
                            ctx,
                            crate::editor::EditingLayer::Band(
                                glyph_shaped,
                                range,
                                origin,
                                th.find_highlight,
                            ),
                        );
                    }
                }
            }
        }
        let owned_bytes = fragment
            .native_lines
            .as_ref()
            .and_then(|lines| native_line_bytes(glyph_shaped, lines.clone()));
        if let Some(lines) = &fragment.native_lines {
            paint_native_lines(ctx, glyph_shaped, origin, lines.clone());
            paint_links_in_range(
                ctx,
                glyph_shaped,
                origin,
                &inputs.resources.links,
                owned_bytes.clone(),
            );
        } else {
            ctx.painter.draw_paragraph(glyph_shaped, origin);
            paint_links(ctx, glyph_shaped, origin, &inputs.resources.links);
        }
        if let Some((_, range)) = &fragment.preedit {
            crate::editor::paint_editing_layers(
                ctx,
                crate::editor::EditingLayer::Preedit(
                    glyph_shaped,
                    origin,
                    range.clone(),
                    th.foreground,
                ),
            );
        }
        if !fragment.squiggles.is_empty() && fragment.preedit.is_none() {
            let start = fragment.block_flat_start;
            let len = shaped.text_byte_len();
            let local: Vec<core::ops::Range<usize>> = fragment
                .squiggles
                .iter()
                .filter_map(|span| {
                    if span.end <= start || span.start >= start + len {
                        return None;
                    }
                    let lo = span.start.saturating_sub(start);
                    let hi = (span.end - start).min(len);
                    (lo < hi).then_some(lo..hi)
                })
                .collect();
            if !local.is_empty() {
                let color = fragment.spelling_color.unwrap_or_else(|| {
                    openapp_style::defaults::error_graphic(ctx.app_theme(), th.background)
                });
                crate::editor::paint_editing_layers(
                    ctx,
                    crate::editor::EditingLayer::Spelling(shaped, origin, &local, color),
                );
            }
        }
        if fragment.paint_objects && !entry.object_ids.is_empty() {
            object_outline = paint_inline_object_content(
                ctx,
                frame,
                inputs,
                glyph_shaped,
                fragment.clip.is_some(),
                owned_bytes,
            );
        }
    } else {
        paint_atomic_content(ctx, frame, inputs, fragment.table_slice, fragment.squiggles);
    }
    if let Some(clip) = fragment.clip {
        ctx.painter.restore();
        if let Some((rect, outline)) = object_outline {
            // The outside cue belongs only to the fragment carrying the object.
            if rect.intersects(clip) {
                outline.paint(ctx, rect);
            }
        }
    }
}

fn paint_atomic_content(
    ctx: &mut PaintCtx<'_>,
    frame: ContentFrame<'_>,
    inputs: &ContentPaintInputs<'_>,
    table_slice: Option<TableFragment<'_>>,
    squiggles: &[openapp_text::MisspelledSpan],
) {
    let ContentFrame {
        entry,
        source,
        origin: block_origin,
        width: wrap,
        height,
        show_break_markers,
    } = frame;
    let Some(block) = source.body_index() else {
        return;
    };
    let th = inputs.theme;
    let selection = inputs.selection;
    let selected_block = inputs.selected_block;
    let find_cell_band = inputs.find_cell_band;
    // Atomic row (rule / embed): selection cover when
    // strictly inside the selection, then the row content.
    if let Some((start, end)) = selection {
        if block > start.block && block < end.block {
            ctx.painter.fill_rect(
                Rect {
                    origin: block_origin,
                    size: Size {
                        width: wrap,
                        height,
                    },
                },
                &Paint::Solid(th.selection),
            );
        }
    }
    // The atomic row's content box: an embed with a model
    // display size honours it (Card R5); a Rule / Table / None
    // embed fills the full wrap row. The outline + handle below
    // frame THIS box, so paint and hit geometry agree.
    let mut content_box = Rect {
        origin: block_origin,
        size: Size {
            width: wrap,
            height,
        },
    };
    match &entry.kind {
        BlockLayoutKind::Rule => {
            // The rule part (thickness, inset, colour) over the stock 1.5 px
            // bar, centred in the block through the one hairline geometry.
            // Snapped like every hairline (`HairlineStyle::fill_rule`): the
            // block height is fractional under the 1.2 em line box, and an
            // unsnapped bar straddles two device rows at half ink.
            let (thickness, inset, color) = match inputs.parts {
                Some(parts) => (
                    parts.rule.resolve_thickness(RULE_THICKNESS),
                    parts.rule.resolve_inset(0.0),
                    parts.rule.resolve_color(th.rule, ctx.app_theme()),
                ),
                None => (RULE_THICKNESS, 0.0, th.rule),
            };
            let line = HairlineStyle::rule_rect(
                Rect {
                    origin: block_origin,
                    size: Size {
                        width: wrap,
                        height,
                    },
                },
                openapp_geo::Orientation::Horizontal,
                thickness,
                inset,
            );
            HairlineStyle::fill_rule(ctx, line, color);
        }
        // Pagination P1: a forced break's placeholder row in the
        // continuous view — a subtle dashed hairline (vs the
        // rule's solid 1.5px bar) so a break reads as a marker,
        // not content. A PAGE break dashes the full wrap width; a
        // COLUMN break a centered 40% of it — enough to tell the
        // two apart at a glance without competing with text. The
        // paginated view (P2) consumes the break instead of
        // painting this row.
        BlockLayoutKind::PageBreak | BlockLayoutKind::ColumnBreak => {
            if show_break_markers {
                let full = matches!(entry.kind, BlockLayoutKind::PageBreak);
                let line_w = if full {
                    wrap
                } else {
                    (wrap * 0.4).max(24.0).min(wrap)
                };
                let x0 = block_origin.x + (wrap - line_w) / 2.0;
                let line_y = block_origin.y + height / 2.0 - 0.5;
                const DASH: f32 = 5.0;
                const GAP: f32 = 4.0;
                let mut x = x0;
                while x < x0 + line_w {
                    let w = DASH.min(x0 + line_w - x);
                    ctx.painter.fill_rect(
                        Rect {
                            origin: Point::new(x, line_y),
                            size: Size {
                                width: w,
                                height: 1.0,
                            },
                        },
                        &Paint::Solid(th.rule),
                    );
                    x += DASH + GAP;
                }
            }
        }
        BlockLayoutKind::Embed => {
            let embed = inputs.resources.embed.as_ref();
            let display = entry
                .embed_size
                .or_else(|| embed.and_then(|value| value.display));
            let width = display.map_or(wrap, |size| size.width.min(wrap).max(1.0));
            let x_offset = embed.map_or(0.0, |value| {
                value
                    .placement
                    .resolved_offset(wrap, width, inputs.direction)
            });
            content_box = embed_box(block_origin, wrap, display, x_offset, height);
            let payload = embed.and_then(|value| value.payload.as_ref());
            match payload
                .filter(|payload| inputs.renderers.embeds.resolve(payload.as_ref()).is_some())
            {
                Some(payload) => paint_doc_fragment(
                    ctx,
                    DocFragmentContent::Embed {
                        registry: Rc::clone(&inputs.renderers.embeds),
                        payload: Rc::clone(payload),
                    },
                    content_box,
                ),
                None => paint_embed_placeholder(ctx, inputs, content_box),
            }
        }
        // Phase 7.7 GR5 (p7-7-27) / K4 word-processor overhaul:
        // render the content-sized grid as ONE contiguous bordered
        // block — a single outer rect plus one SHARED hairline per
        // interior row and column boundary (never a per-cell box, so
        // there are no detached strips) — with each cell's shaped
        // paragraphs inset by [`TABLE_CELL_PADDING`], highlighting the
        // live TEXT-mode cell OR the CELL-mode selection. Row content
        // tops start one [`TABLE_BORDER`] in and accumulate
        // `row height + `[`TABLE_BORDER`], the exact inverse of the
        // click hit-test (`cell_addr_in_block`).
        BlockLayoutKind::Table(rows) => {
            let editing = inputs.in_cell_edit.map(|(addr, _)| addr);
            let cell_text_sel = inputs.in_cell_edit.and_then(|(_, selection)| selection);
            let cell_sel = inputs.cell_selection;
            // U5-19 — the grid line is the `table_rule_style` part: its ink
            // (folded into the bundle at preparation) and the ONE width the
            // rows were laid out with.
            let line = Paint::Solid(th.table_rule);
            let rule = entry.table_rule;
            // The grid's painted extent — the outer rect. G86: the
            // grid's physical LEFT edge is the bands' min (the
            // `x_offset` sits on the leading side) and its WIDTH is
            // the column tiling
            // (`right − left`, no per-column border reserve); height
            // is `Σ row heights + TABLE_BORDER × (rows + 1)` (the
            // block-height SSOT).
            // w5-184 — the ONE column geometry (mirrored under Rtl).
            let columns = TableColumns::new(rows, inputs.direction);
            let (grid_left, grid_right) = columns.map(|c| c.extent()).unwrap_or((0.0, 0.0));
            let grid_width = grid_right - grid_left;
            let sections = table_slice.map_or_else(
                || [Some(TableSection::whole(rows, rule)), None],
                |fragment| {
                    let mut sections = fragment.slice.table_sections(entry);
                    [sections.next(), sections.next()]
                },
            );
            let physical = match table_slice {
                Some(fragment) => CellRowProjections::fragment(entry, fragment.slice),
                None => Some(CellRowProjections::whole(rows, rule)),
            };
            let Some(physical) = physical else {
                return;
            };
            let visible: Vec<_> = physical.collect();
            // The actual native fragment allocation is already unscaled here.
            // Retain the legacy operation order on the unchanged whole route.
            let block_height =
                if table_slice.is_some_and(|fragment| fragment.slice.table_pieces.is_some()) {
                    height
                } else {
                    sections
                        .iter()
                        .flatten()
                        .next_back()
                        .map_or(0.0, |section| section.fragment_top + section.height)
                };
            let authored_edges = rows
                .iter()
                .flat_map(|row| &row.cells)
                .any(|cell| cell.span.is_some())
                || cell_borders::has_authored_edges(rows, &visible);
            for (physical_index, physical) in visible.iter().copied().enumerate() {
                let row_top = physical.top;
                for projected in physical.cells() {
                    let r = projected.addr.row as usize;
                    let c = projected.addr.col as usize;
                    let cell = projected.source;
                    let row_top = projected.row_top;
                    let overlay = table_slice.is_none_or(|fragment| {
                        fragment
                            .slice
                            .table_overlay_at(entry, r, fragment.occurrence)
                    });
                    let slot = projected.slot();
                    // The FULL cell slot (the column's x/width, the
                    // row's content band) — highlight + find bounds.
                    let cell_rect = Rect {
                        origin: Point::new(
                            block_origin.x + slot.origin.x,
                            block_origin.y + slot.origin.y,
                        ),
                        size: Size {
                            width: slot.size.width,
                            height: slot.size.height,
                        },
                    };
                    // The padded text origin — the slot inset by
                    // TABLE_CELL_PADDING on the left and top (the cell
                    // shaped at `width − 2·PAD`).
                    if let Some(shading) = cell.props.shading {
                        let original = projected.shading_origin();
                        let origin =
                            Point::new(block_origin.x + original.x, block_origin.y + original.y);
                        ctx.painter.fill_rect(
                            cell_rect,
                            &shading.paint(
                                origin,
                                inputs.theme.foreground,
                                inputs.theme.background,
                            ),
                        );
                    } else if let Some(fill) = cell.props.fill {
                        ctx.painter.fill_rect(cell_rect, &Paint::Solid(fill));
                    }
                    let padded = cell_padded_origin(block_origin, row_top, cell);
                    let text_x = padded.x;
                    let addr = CellAddr::new(r as u32, c as u32);
                    let current = inputs
                        .cell_preedit
                        .filter(|preview| preview.addr == addr && overlay);
                    if current.is_some_and(|preview| preview.prepared.is_none()) {
                        continue;
                    }
                    let prepared = current.and_then(|preview| preview.prepared);
                    let projected = if let Some(prepared) = prepared {
                        let super::preedit_cache::PreparedPreeditScope::Cell(current) =
                            &prepared.scope
                        else {
                            continue;
                        };
                        let (source, windows) = match table_slice {
                            Some(fragment) => {
                                let Some(place) =
                                    current.at(fragment.slice.page, fragment.slice.column)
                                else {
                                    continue;
                                };
                                (&place.cell, Some(place.paragraphs.as_slice()))
                            }
                            None => (&current.cell, None),
                        };
                        projected.with_source(source, windows)
                    } else {
                        projected
                    };
                    if projected.windowed() || prepared.is_some() {
                        cell_piece_paint::paint_cell_piece(
                            ctx,
                            cell_piece_paint::PiecePaint {
                                cell: projected,
                                table: block_origin,
                                slot: cell_rect,
                                block,
                                overlay,
                                spelling: inputs
                                    .resources
                                    .cell_spelling_start(r, c)
                                    .map(|start| (squiggles, start)),
                                preedit: prepared,
                                clip_to_row: table_slice.is_some(),
                                // Same column allocation supplied by the current
                                // common native/frozen ContentFrame; no cell-width
                                // crop may narrow existing signed-inset/object spill.
                                parent_clip: Rect::new(
                                    block_origin.x - entry.indent,
                                    block_origin.y,
                                    wrap,
                                    height,
                                ),
                            },
                            inputs,
                        );
                        continue;
                    }
                    // ICS: the live cell paints its OWN text
                    // selection as per-paragraph selection rects (the
                    // SAME path the document + the ⌘F band use). The
                    // whole-cell "active cell" wash is SUPPRESSED
                    // while a text selection is live so the sub-range
                    // shows through; a collapsed caret keeps the wash.
                    let mut painted_cell_text_sel = false;
                    if overlay && editing == Some(addr) {
                        if let Some((lo, hi)) = cell_text_sel {
                            let mut pstart = 0usize;
                            for para in cell.paras.iter() {
                                let plen = para.shaped.text_byte_len();
                                let l = lo.saturating_sub(pstart).min(plen);
                                let h = hi.saturating_sub(pstart).min(plen);
                                if hi > pstart && lo < pstart + plen && l < h {
                                    crate::editor::paint_editing_layers(
                                        ctx,
                                        crate::editor::EditingLayer::Selection(
                                            &para.shaped,
                                            l..h,
                                            cell_paragraph_origin(padded, para, 0.0),
                                            th.selection,
                                        ),
                                    );
                                }
                                // +1 for the intra-cell `\n` join.
                                pstart += plen + 1;
                            }
                            painted_cell_text_sel = true;
                        }
                    }
                    // TEXT mode highlights the live cell; CELL mode
                    // (editing_cell cleared) highlights the GR2
                    // selection.
                    let highlighted = overlay
                        && !painted_cell_text_sel
                        && (editing == Some(addr)
                            || (editing.is_none()
                                && cell_sel.is_some_and(|selection| selection.contains(addr))));
                    if highlighted {
                        ctx.painter
                            .fill_rect(cell_rect, &Paint::Solid(th.selection));
                    }
                    // CURRENT ⌘F match band INSIDE this cell (Phase
                    // 7.7 GR5, p7-7-28, observable (a) step 4): the
                    // cell-local (JOINED flat) byte range's selection
                    // rects, offset by the PADDED text origin — the
                    // SAME layering as the paragraph find band, but
                    // resolved to the p7-7-26 cell rect rather than a
                    // clamped neighbour paragraph. `lo`/`hi` index the
                    // cell's joined flat text, so each paragraph draws
                    // the slice overlapping its own flat span (offset
                    // by the paragraph's `y`).
                    if let Some((fb, fr, fc, lo, hi)) = find_cell_band {
                        if overlay && fb == block && fr == r as u32 && fc == c as u32 {
                            let mut pstart = 0usize;
                            for para in cell.paras.iter() {
                                let plen = para.shaped.text_byte_len();
                                let l = lo.saturating_sub(pstart).min(plen);
                                let h = hi.saturating_sub(pstart).min(plen);
                                if hi > pstart && lo < pstart + plen && l < h {
                                    crate::editor::paint_editing_layers(
                                        ctx,
                                        crate::editor::EditingLayer::Band(
                                            &para.shaped,
                                            l..h,
                                            cell_paragraph_origin(padded, para, 0.0),
                                            th.find_highlight,
                                        ),
                                    );
                                }
                                // +1 for the intra-cell `\n` join.
                                pstart += plen + 1;
                            }
                        }
                    }
                    // Paint each stacked paragraph at its `y` offset
                    // within the cell's PADDED content box (no
                    // intra-cell gap — the layout convention).
                    let mut flat_start = 0usize;
                    for (paragraph, para) in cell.paras.iter().enumerate() {
                        let shaped = para.shaped.as_ref();
                        let origin = cell_paragraph_origin(padded, para, 0.0);
                        paint_list_marker(
                            ctx,
                            para.marker.as_ref(),
                            Point::new(
                                paragraph_marker_x(text_x, para.marker_origin_x()),
                                origin.y,
                            ),
                        );
                        ctx.painter.draw_paragraph(shaped, origin);
                        if let Some(start) = inputs.resources.cell_spelling_start(r, c) {
                            paint_spelling(
                                ctx,
                                shaped,
                                origin,
                                squiggles,
                                start + flat_start,
                                th.background,
                            );
                        }
                        paint_links(
                            ctx,
                            shaped,
                            origin,
                            inputs.resources.cell_links(r, c, paragraph),
                        );
                        let selection = cell_text_sel
                            .filter(|(lo, hi)| {
                                overlay
                                    && editing == Some(addr)
                                    && *lo >= flat_start
                                    && *hi <= flat_start + para.shaped.text_byte_len()
                            })
                            .map(|(lo, hi)| lo - flat_start..hi - flat_start);
                        let objects = inputs.resources.cell_objects(r, c, paragraph);
                        let _ = paint_object_placeholders(
                            ctx, origin, inputs, objects, shaped, selection, false,
                        );
                        flat_start += para.shaped.text_byte_len() + 1;
                    }
                }
                // Shared interior hairline at this row's BOTTOM
                // boundary (every row but the last) — one full-width
                // line, not a per-cell edge.
                if !authored_edges && physical_index + 1 < visible.len() {
                    ctx.painter.fill_rect(
                        Rect {
                            origin: Point::new(
                                block_origin.x + grid_left,
                                block_origin.y + row_top + physical.height,
                            ),
                            size: Size {
                                width: grid_width,
                                height: rule,
                            },
                        },
                        &line,
                    );
                }
            }
            if !authored_edges {
                // Shared interior column hairlines — one full-height line
                // per interior column boundary (centred on the boundary),
                // uniform across every row.
                if let Some(columns) = columns {
                    for k in 1..columns.cells.len() {
                        let cx = block_origin.x + columns.boundary(k);
                        ctx.painter.fill_rect(
                            Rect {
                                origin: Point::new(cx - rule * 0.5, block_origin.y),
                                size: Size {
                                    width: rule,
                                    height: block_height,
                                },
                            },
                            &line,
                        );
                    }
                }
                // Each assigned fragment has one leading/trailing border inside
                // its clip; continuous whole-grid raster placement stays unchanged.
                let border_inset = if table_slice.is_some() {
                    rule * 0.5
                } else {
                    0.0
                };
                ctx.painter.stroke_rect(
                    Rect {
                        origin: Point::new(
                            block_origin.x + grid_left + border_inset,
                            block_origin.y + border_inset,
                        ),
                        size: Size {
                            width: (grid_width - 2.0 * border_inset).max(0.0),
                            height: (block_height - 2.0 * border_inset).max(0.0),
                        },
                    },
                    &line,
                    &Stroke::default().with_width(rule),
                );
            } else {
                cell_borders::paint_authored_edges(
                    ctx,
                    cell_borders::BorderFrame {
                        rows,
                        visible: &visible,
                        origin: block_origin,
                        grid_left,
                        width: grid_width,
                        height: block_height,
                        fragmented: table_slice.is_some(),
                        rule: th.table_rule,
                        rule_width: rule,
                    },
                );
            }
        }
        BlockLayoutKind::Paragraph(_) => unreachable!("shaped() was None"),
    }
    // Block-selection outline, sitting just OUTSIDE the
    // content box (the display box for a sized embed, else the
    // full row) so it never occludes the content it frames.
    if selected_block == Some(block) {
        if let Some(outline) = inputs.outline {
            outline.paint(ctx, content_box);
        }
        // The corner resize handles paint after the document,
        // in both view modes (`paint_resize_handles`, w5-177).
    }
}

/// Paged callers defer the outside-object cue until their fragment clip is
/// restored; continuous callers retain the existing inline paint order.
fn paint_inline_object_content(
    ctx: &mut PaintCtx<'_>,
    frame: ContentFrame<'_>,
    inputs: &ContentPaintInputs<'_>,
    shaped: &LaidOutParagraph,
    defer_outline: bool,
    owned_bytes: Option<core::ops::Range<usize>>,
) -> Option<(Rect<Committed>, BlockOutline)> {
    let selection = frame
        .source
        .body_index()
        .and_then(|block| {
            inputs
                .selection
                .filter(|(start, end)| start.block == block && end.block == block)
        })
        .map(|(start, end)| start.pos.0..end.pos.0);
    paint_object_placeholders(
        ctx,
        frame.origin,
        inputs,
        inputs.resources.objects.iter().filter(|object| {
            owned_bytes
                .as_ref()
                .is_none_or(|range| object.byte.is_none_or(|byte| range.contains(&byte)))
        }),
        shaped,
        selection,
        defer_outline,
    )
}

/// Original IDs/payloads stay bound while the actual cached paragraph supplies
/// this frame's native placeholder rectangles, including live composition.
fn paint_object_placeholders<'objects>(
    ctx: &mut PaintCtx<'_>,
    origin: Point<Committed>,
    inputs: &ContentPaintInputs<'_>,
    objects: impl IntoIterator<Item = &'objects ObjectResource>,
    shaped: &LaidOutParagraph,
    selection: Option<core::ops::Range<usize>>,
    defer_outline: bool,
) -> Option<(Rect<Committed>, BlockOutline)> {
    let mut deferred = None;
    let rects = shaped.authored_placeholder_rects();
    let obj_len = OBJECT_REPLACEMENT.len_utf8();
    for object in objects {
        let Some(Some(rect)) = rects.get(object.ordinal) else {
            continue;
        };
        let win = Rect {
            origin: Point::new(origin.x + rect.origin.x, origin.y + rect.origin.y),
            size: rect.size,
        };
        if object.field.is_some() {
            // Native semantic fields consume ONLY the accepted glyph receipt.
            // Keep the actual fragment/paper clip; do not add an opaque slot
            // allocation/clip that would cut script/italic glyph overhang.
            if let (Some(fields), Some(original), Some(payload)) =
                (inputs.fields, object.original, object.payload.as_ref())
                && let Some(field) = match inputs.physical_page {
                    Some(page) => fields.original_field_at(
                        original,
                        object.object,
                        payload,
                        openapp_text::DocFieldOccurrence::new(page)
                            .with_region_role(inputs.region_role)
                            .with_column(inputs.field_column),
                    ),
                    None => fields.unpaged_original_field(original, object.object, payload),
                }
                && let (Some(paragraph), Some(offset)) = (field.paragraph(), field.offset())
            {
                ctx.painter.draw_paragraph(
                    paragraph.as_ref(),
                    Point::new(win.origin.x + offset.x, win.origin.y + offset.y),
                );
                if ctx.target == openapp_widget::PaintTarget::Print
                    && let Some(destination) = field.destination()
                {
                    ctx.painter
                        .annotate_destination_link(win, destination.key());
                }
            }
        } else {
            match (inputs.renderers.objects.as_ref(), object.payload.as_ref()) {
                (Some(renderer), Some(payload)) => paint_doc_fragment(
                    ctx,
                    DocFragmentContent::Object {
                        renderer: Rc::clone(renderer),
                        payload: Rc::clone(payload),
                        style: shaped.object_paint_context(object.ordinal),
                    },
                    win,
                ),
                _ => paint_embed_placeholder(ctx, inputs, win),
            }
        }
        if let (Some(start), Some(selection), Some(outline)) =
            (object.byte, selection.as_ref(), inputs.outline)
            && selection.start == start
            && selection.end == start + obj_len
        {
            if defer_outline {
                deferred = Some((win, outline));
            } else {
                outline.paint(ctx, win);
            }
        }
    }
    deferred
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod rda_wave_b_2c_snapshot_runtime;
#[cfg(all(test, feature = "pdf"))]
pub(super) use rda_wave_b_2c_snapshot_runtime::tests::render_snapshot_for_test;

#[cfg(test)]
#[path = "content_object_tests.rs"]
mod object_content_runtime;

#[cfg(test)]
#[path = "content/f9c_piece_resource_originals.rs"]
mod f9c_piece_resource_originals;

#[cfg(test)]
#[path = "content/f9c_piece_native_controls.rs"]
mod f9c_piece_native_controls;

pub(super) fn paint_spelling(
    ctx: &mut PaintCtx<'_>,
    shape: &LaidOutParagraph,
    origin: Point<Committed>,
    spans: &[openapp_text::MisspelledSpan],
    start: usize,
    background: Color,
) {
    let len = shape.text_byte_len();
    let ranges: Vec<_> = spans
        .iter()
        .filter_map(|span| {
            let lo = span.start.saturating_sub(start).min(len);
            let hi = span.end.saturating_sub(start).min(len);
            (lo < hi).then_some(lo..hi)
        })
        .collect();
    if !ranges.is_empty() {
        let color = openapp_style::defaults::error_graphic(ctx.app_theme(), background);
        crate::editor::paint_editing_layers(
            ctx,
            crate::editor::EditingLayer::Spelling(shape, origin, &ranges, color),
        );
    }
}

// Live view and immutable page/PDF/Print share this one paper-local ink path.
pub(super) fn paint_column_rules(
    ctx: &mut PaintCtx<'_>,
    bands: &[(Rect<Local>, openapp_paint::Color)],
) {
    for (rect, color) in bands {
        ctx.painter.fill_rect(
            Rect::new(
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ),
            &Paint::Solid(*color),
        );
    }
}

// The same immutable accepted marks are used by live screen, snapshot, PDF
// and print. No numbering, layout or application callback occurs during replay.
pub(super) fn paint_note_marks(
    ctx: &mut PaintCtx<'_>,
    note: &openapp_text::DocNoteFragment,
    color: openapp_paint::Color,
) {
    if let Some((a, b, width)) = note.separator() {
        ctx.painter.fill_rect(
            Rect::new(a.x, a.y - width / 2.0, (b.x - a.x).max(0.0), width),
            &Paint::Solid(color),
        );
    }
    if let Some(label) = note.label()
        && let Some(shape) = label.paragraph()
    {
        let origin = label.origin();
        ctx.painter
            .draw_paragraph(shape, Point::new(origin.x, origin.y));
    }
}

/// An embed or inline object with no renderer: the embed-placeholder part's
/// box (fill, border, corner radius, shadow) over the theme's placeholder fill;
/// a detached snapshot paints the stock fill.
fn paint_embed_placeholder(
    ctx: &mut PaintCtx<'_>,
    inputs: &ContentPaintInputs<'_>,
    rect: Rect<Committed>,
) {
    match inputs.parts {
        Some(parts) => {
            let fill = parts
                .embed_placeholder
                .resolve_background(inputs.theme.embed_placeholder, ctx.app_theme());
            parts.embed_placeholder.paint_box(ctx, rect, &fill, 0.0);
        }
        None => ctx
            .painter
            .fill_rect(rect, &Paint::Solid(inputs.theme.embed_placeholder)),
    }
}
