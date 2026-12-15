//! Owned payload bindings for actual prepared body and original cell paragraphs.
use super::*;
#[path = "cell_objects.rs"]
mod cell_objects;
use cell_objects::CellObjectMembership;
pub(super) struct EmbedResource {
    pub(super) payload: Option<Rc<dyn std::any::Any>>,
    pub(super) display: Option<Size>,
    pub(super) placement: openapp_text::DocEmbedPlacement,
}
pub(super) struct ObjectResource {
    /// Published original native object ordinal; never compact sparse slots.
    pub(super) ordinal: usize,
    pub(super) object: ObjectId,
    pub(super) original: Option<openapp_text::DocAddress>,
    pub(super) field: Option<openapp_text::DocFieldKind>,
    pub(super) payload: Option<Rc<dyn std::any::Any>>,
    pub(super) byte: Option<usize>,
}
pub(super) struct LinkResource {
    pub(super) range: core::ops::Range<usize>,
    pub(super) url: String,
}
fn paragraph_links(
    text: &StyledString,
    formatting: &openapp_text::ParagraphFormatting,
    props: openapp_text::ParagraphProps,
) -> Vec<LinkResource> {
    use openapp_text::StyledTextModel;
    text.runs_in(BytePos(0)..BytePos(text.as_str().len()))
        .filter_map(|(range, style)| {
            let url = formatting.effective_run(props, style).link?;
            (!url.is_empty()).then_some(LinkResource {
                range: range.start.0..range.end.0,
                url,
            })
        })
        .collect()
}
struct CellResources {
    spelling_start: Option<usize>,
    paragraphs: Vec<Vec<ObjectResource>>,
    links: Vec<Vec<LinkResource>>,
}
struct RowResources {
    cells: Vec<CellResources>,
}
struct TableResources {
    rows: std::collections::HashMap<usize, RowResources>,
}
pub(in crate::rich_doc_area) struct ContentResources {
    pub(super) embed: Option<EmbedResource>,
    pub(super) objects: Vec<ObjectResource>,
    pub(super) links: Vec<LinkResource>,
    pub(super) paragraph_indents: openapp_text::ParagraphIndents,
    table: Option<TableResources>,
}
fn paragraph_objects(
    text: Option<&StyledString>,
    ids: &[ObjectId],
    model: Option<&RichDocModel>,
    origin: Option<openapp_text::DocAddress>,
) -> Vec<ObjectResource> {
    paragraph_objects_selected(text, ids, model, origin, |_| true)
}
fn object_address(
    mut origin: openapp_text::DocAddress,
    byte: usize,
) -> Option<openapp_text::DocAddress> {
    let (pos, affinity) = match &mut origin {
        openapp_text::DocAddress::Document { pos, affinity, .. }
        | openapp_text::DocAddress::Cell { pos, affinity, .. }
        | openapp_text::DocAddress::Region { pos, affinity, .. } => (pos, affinity),
    };
    pos.0 = pos.0.checked_add(byte)?;
    *affinity = openapp_text::Affinity::Downstream;
    Some(origin)
}
fn paragraph_objects_selected(
    text: Option<&StyledString>,
    ids: &[ObjectId],
    model: Option<&RichDocModel>,
    origin: Option<openapp_text::DocAddress>,
    mut includes: impl FnMut(usize) -> bool,
) -> Vec<ObjectResource> {
    let bindings: std::collections::HashMap<_, _> = text
        .map(|text| {
            text.objects()
                .map(|(id, byte, payload)| (id, (payload, byte.0)))
                .collect()
        })
        .unwrap_or_default();
    // Filter BEFORE acquiring payload Rcs. Omission is not a missing-payload
    // resource and must never invoke native fallback paint.
    ids.iter()
        .enumerate()
        .filter(|(ordinal, _)| includes(*ordinal))
        .map(|(ordinal, id)| {
            let value = bindings.get(id);
            let original =
                origin.and_then(|origin| value.and_then(|(_, byte)| object_address(origin, *byte)));
            let field = original.and_then(|address| model?.field_at_address(address));
            ObjectResource {
                ordinal,
                object: *id,
                original,
                field,
                payload: value.map(|(payload, _)| Rc::clone(payload)),
                byte: value.map(|(_, byte)| *byte),
            }
        })
        .collect()
}
/// Validated original-row and object membership, independent of source ownership.
struct FragmentMembership {
    rows: std::collections::HashSet<usize>,
    objects: CellObjectMembership,
}
impl FragmentMembership {
    fn new() -> Self {
        Self {
            rows: Default::default(),
            objects: CellObjectMembership::new(),
        }
    }
    fn add(
        &mut self,
        entry: &BlockLayout,
        body: Option<&core::ops::Range<usize>>,
        prefix: Option<&core::ops::Range<usize>>,
        pieces: Option<&[openapp_text::doc_page_layout::TableRowPiece]>,
    ) -> Result<(), openapp_text::PageRegionLayoutError> {
        if let BlockLayoutKind::Table(rows) = &entry.kind {
            self.objects.add_slice(rows, body, prefix, pieces).ok_or(
                openapp_text::PageRegionLayoutError::InvalidTableProgress {
                    block: entry.id,
                    row: body.map_or(0, |rows| rows.start),
                },
            )?;
            for range in [body, prefix].into_iter().flatten() {
                let end = range.end.min(rows.len());
                self.rows.extend(range.start.min(end)..end);
            }
        }
        if let Some(pieces) = pieces {
            self.rows.extend(
                pieces
                    .iter()
                    .flat_map(|piece| piece.cells.iter().map(|cell| cell.cell.row as usize)),
            );
        }
        Ok(())
    }
    fn fragment(
        entry: &BlockLayout,
        slice: &PagedSlice,
    ) -> Result<Self, openapp_text::PageRegionLayoutError> {
        let mut plan = Self::new();
        plan.add(
            entry,
            slice.table_rows.as_ref(),
            slice.repeated_table_rows.as_ref(),
            slice.table_pieces.as_deref(),
        )?;
        Ok(plan)
    }
}
impl ContentResources {
    fn paragraph_bindings(
        model: &RichDocModel,
        origin: openapp_text::DocAddress,
        paragraph: &openapp_text::DocParagraph,
        entry: &BlockLayout,
    ) -> (Vec<ObjectResource>, openapp_text::ParagraphIndents) {
        (
            paragraph_objects(
                Some(paragraph.text()),
                &entry.object_ids,
                Some(model),
                Some(origin),
            ),
            paragraph.effective_props().indents.normalized(),
        )
    }
    pub(in crate::rich_doc_area) fn from_paragraph(
        model: &RichDocModel,
        region: openapp_text::RegionId,
        paragraph: &openapp_text::DocParagraph,
        entry: &BlockLayout,
    ) -> Self {
        let origin = openapp_text::DocAddress::Region {
            region,
            block: paragraph.id(),
            pos: BytePos(0),
            affinity: openapp_text::Affinity::Downstream,
        };
        let (objects, paragraph_indents) =
            Self::paragraph_bindings(model, origin, paragraph, entry);
        Self {
            embed: None,
            objects,
            links: paragraph_links(paragraph.text(), paragraph.formatting(), paragraph.props()),
            paragraph_indents,
            table: None,
        }
    }
    pub(in crate::rich_doc_area) fn from_model(
        model: &RichDocModel,
        block: usize,
        entry: &BlockLayout,
    ) -> Self {
        Self::from_model_for_rows(model, block, entry, None)
    }
    #[cfg(test)]
    pub(in crate::rich_doc_area) fn for_pages(
        model: &RichDocModel,
        block: usize,
        entry: &BlockLayout,
        pages: &[openapp_text::PageAssignment],
    ) -> Result<Self, openapp_text::PageRegionLayoutError> {
        let mut plan = FragmentMembership::new();
        for slice in pages
            .iter()
            .flat_map(|page| &page.slices)
            .filter(|slice| slice.block == entry.id)
        {
            plan.add(
                entry,
                slice.table_rows.as_ref(),
                slice.repeated_table_rows.as_ref(),
                slice.table_pieces.as_deref(),
            )?;
        }
        Ok(Self::from_model_for_membership(
            model,
            block,
            entry,
            Some(&plan.rows),
            Some(&plan.objects),
        ))
    }
    pub(in crate::rich_doc_area) fn for_fragment(
        model: &RichDocModel,
        block: usize,
        entry: &BlockLayout,
        slice: &PagedSlice,
    ) -> Result<Self, openapp_text::PageRegionLayoutError> {
        let plan = FragmentMembership::fragment(entry, slice)?;
        let mut resources = Self::from_model_for_membership(
            model,
            block,
            entry,
            Some(&plan.rows),
            Some(&plan.objects),
        );
        if let Some(shape) = entry.shaped()
            && slice.line_count > 0
        {
            let first = slice.first_line;
            let end = first.saturating_add(slice.line_count);
            if end <= shape.line_count() {
                let bytes = shape.line_range(first).start..shape.line_range(end - 1).end;
                resources
                    .objects
                    .retain(|object| object.byte.is_some_and(|byte| bytes.contains(&byte)));
            }
        }
        Ok(resources)
    }
    /// Live current windows replace only their original cell's membership.
    /// Detached snapshots continue to use the committed for_fragment/for_pages.
    pub(in crate::rich_doc_area) fn for_live_fragment(
        model: &RichDocModel,
        block: usize,
        entry: &BlockLayout,
        slice: &PagedSlice,
        prepared: Option<&super::super::preedit_cache::PreparedPreeditParagraph>,
    ) -> Result<Self, openapp_text::PageRegionLayoutError> {
        let Some(prepared) = prepared else {
            return Self::for_fragment(model, block, entry, slice);
        };
        let super::super::preedit_cache::PreparedPreeditScope::Cell(current) = &prepared.scope
        else {
            return Self::for_fragment(model, block, entry, slice);
        };
        let invalid = || openapp_text::PageRegionLayoutError::InvalidTableProgress {
            block: entry.id,
            row: current.addr.row as usize,
        };
        if current.block != entry.id {
            return Err(invalid());
        }
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return Err(invalid());
        };
        let mut plan = FragmentMembership::fragment(entry, slice).map_err(|_| invalid())?;
        let place = current.at(slice.page, slice.column).ok_or_else(invalid)?;
        let original = rows
            .get(current.addr.row as usize)
            .and_then(|row| row.cells.get(current.addr.col as usize))
            .ok_or_else(invalid)?;
        plan.objects
            .replace_current_cell(current.addr, original, &place.cell, place)
            .ok_or_else(invalid)?;
        let mut resources = Self::from_model_for_membership(
            model,
            block,
            entry,
            Some(&plan.rows),
            Some(&plan.objects),
        );
        resources.current_cell_bytes(current);
        Ok(resources)
    }
    /// Preserve original IDs/ordinals/missing binding fallbacks while the
    /// accepted native paragraph moves their source byte through one splice.
    pub(in crate::rich_doc_area) fn current_cell_bytes(
        &mut self,
        current: &super::super::current_cell_overlay::PreparedCurrentCell,
    ) {
        let Some(table) = self.table.as_mut() else {
            return;
        };
        let Some(cell) = table
            .rows
            .get_mut(&(current.addr.row as usize))
            .and_then(|row| row.cells.get_mut(current.addr.col as usize))
        else {
            return;
        };
        for (index, objects) in cell.paragraphs.iter_mut().enumerate() {
            let Some(paragraph) = current.cell.paras.get(index) else {
                continue;
            };
            let bindings = paragraph
                .object_ids
                .iter()
                .copied()
                .zip(paragraph.object_bytes.iter().copied())
                .collect::<Vec<_>>();
            project_object_resources(objects, &bindings);
        }
    }
    /// Current native slots keep original semantic/payload provenance while
    /// dropping selected objects and using retained objects' actual ordinals.
    pub(in crate::rich_doc_area) fn current_objects(&mut self, objects: &[(ObjectId, usize)]) {
        project_object_resources(&mut self.objects, objects);
    }

    pub(in crate::rich_doc_area) fn from_model_for_rows(
        model: &RichDocModel,
        block: usize,
        entry: &BlockLayout,
        assigned: Option<core::ops::Range<usize>>,
    ) -> Self {
        let count = match &entry.kind {
            BlockLayoutKind::Table(rows) => rows.len(),
            _ => 0,
        };
        let wanted = assigned.map(|rows| {
            let end = rows.end.min(count);
            (rows.start.min(end)..end).collect()
        });
        Self::from_model_for_membership(model, block, entry, wanted.as_ref(), None)
    }
    fn from_model_for_membership(
        model: &RichDocModel,
        block: usize,
        entry: &BlockLayout,
        wanted: Option<&std::collections::HashSet<usize>>,
        object_membership: Option<&CellObjectMembership>,
    ) -> Self {
        let source = model.block(block);
        let embed = source.as_embed().map(|value| EmbedResource {
            payload: Some(Rc::clone(value.payload())),
            display: value.display(),
            placement: value.placement(),
        });
        let paragraph = source.as_paragraph();
        let (objects, paragraph_indents) = paragraph.map_or_else(
            || {
                (
                    paragraph_objects(None, &entry.object_ids, None, None),
                    Default::default(),
                )
            },
            |paragraph| {
                Self::paragraph_bindings(
                    model,
                    openapp_text::DocAddress::Document {
                        block: paragraph.id(),
                        pos: BytePos(0),
                        affinity: openapp_text::Affinity::Downstream,
                    },
                    paragraph,
                    entry,
                )
            },
        );
        let table = if let BlockLayoutKind::Table(rows) = &entry.kind {
            let original = source.as_table();
            let mut spelling_starts = std::collections::HashMap::new();
            if let Some(table) = original {
                let first = table.row_id(0).zip(table.col_id(0)).and_then(|(row, col)| {
                    model.proofing_offset(openapp_text::DocAddress::Cell {
                        table: table.id(),
                        row,
                        col,
                        pos: BytePos(0),
                        affinity: openapp_text::Affinity::Downstream,
                    })
                });
                if let Some(mut at) = first {
                    for row in 0..table.rows() {
                        for col in 0..table.cols() {
                            spelling_starts.insert((row as usize, col as usize), at);
                            at += table.cell_or_default(row, col).flat_len() + 1;
                        }
                    }
                }
            }
            let rows = rows.iter().enumerate().filter(|(r, _)| wanted.is_none_or(|wanted| wanted.contains(r)))
                .map(|(r, row)| (r, RowResources {
                cells: row.cells.iter().enumerate().map(|(c, cell)| {
                    let original_table=original;
                    let original = original_table.filter(|_|!cell.is_covered()).map(|table| table.cell_or_default(r as u32, c as u32));
                    let mut flat=0usize;
                    let links=cell.paras.iter().enumerate().map(|(p,_)|original.as_ref()
                        .and_then(|cell|cell.paras.get(p)).map_or_else(Vec::new,|paragraph|
                            paragraph_links(&paragraph.text,&paragraph.formatting,paragraph.props))).collect();
                    CellResources { spelling_start:spelling_starts.get(&(r,c)).copied(),links, paragraphs: cell.paras.iter().enumerate().map(|(p, paragraph)| {
                        let text = original.as_ref().and_then(|cell| cell.paras.get(p)).map(|paragraph| &paragraph.text);
                        let origin=original_table.and_then(|table|table.row_id(r as u32).zip(table.col_id(c as u32))
                            .map(|(row,col)|openapp_text::DocAddress::Cell{table:table.id(),row,col,pos:BytePos(flat),affinity:openapp_text::Affinity::Downstream}));
                        flat+=text.map_or(0,|text|text.as_str().len())+1;
                        paragraph_objects_selected(text, &paragraph.object_ids,Some(model),origin, |ordinal|
                            object_membership.is_none_or(|wanted| wanted.includes(r,c,p,ordinal)))
                    }).collect() }
                }).collect(),
            })).collect();
            Some(TableResources { rows })
        } else {
            None
        };
        let links = paragraph.map_or_else(Vec::new, |paragraph| {
            paragraph_links(paragraph.text(), paragraph.formatting(), paragraph.props())
        });
        Self {
            embed,
            objects,
            links,
            paragraph_indents,
            table,
        }
    }
    pub(super) fn cell_spelling_start(&self, row: usize, column: usize) -> Option<usize> {
        self.table
            .as_ref()?
            .rows
            .get(&row)?
            .cells
            .get(column)?
            .spelling_start
    }
    pub(super) fn cell_links(
        &self,
        row: usize,
        column: usize,
        paragraph: usize,
    ) -> &[LinkResource] {
        self.table
            .as_ref()
            .and_then(|table| table.rows.get(&row))
            .and_then(|row| row.cells.get(column))
            .and_then(|cell| cell.links.get(paragraph))
            .map_or(&[], Vec::as_slice)
    }
    pub(super) fn cell_objects(
        &self,
        row: usize,
        column: usize,
        paragraph: usize,
    ) -> &[ObjectResource] {
        let Some(table) = &self.table else {
            return &[];
        };
        table
            .rows
            .get(&row)
            .and_then(|row| row.cells.get(column))
            .and_then(|cell| cell.paragraphs.get(paragraph))
            .map_or(&[], Vec::as_slice)
    }
}

fn project_object_resources(resources: &mut Vec<ObjectResource>, objects: &[(ObjectId, usize)]) {
    let native: std::collections::HashMap<_, _> = objects
        .iter()
        .enumerate()
        .map(|(ordinal, (id, byte))| (*id, (ordinal, *byte)))
        .collect();
    resources.retain_mut(|resource| {
        let Some(&(ordinal, byte)) = native.get(&resource.object) else {
            return false;
        };
        resource.ordinal = ordinal;
        if resource.byte.is_some() {
            resource.byte = Some(byte);
        }
        true
    });
}

#[cfg(test)]
mod membership_plan_tests {
    use super::*;
    #[test]
    fn validated_plan_accumulates_original_rows_and_rejects_malformed_pieces() {
        crate::test_worker::on_main(|| {
            let mut model = RichDocModel::new();
            model.push_table(3, 1);
            assert!(model.set_table_cell(
                0,
                openapp_model::CellAddr::new(0, 0),
                openapp_text::StyledParagraphCell::with_text_and_breaks(
                    "native row\n".repeat(100),
                    openapp_text::RichStyle::plain(),
                    openapp_text::DocStoredParagraphBreaks::Preserve
                )
            ));
            let mut index = DocLayoutIndex::new();
            index.relayout_with_renderers(
                &model,
                &openapp_text::TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0)),
                model.page_setup().column_width(),
                None,
                None,
            );
            let entry = &index.entries()[0];
            let mut plan = FragmentMembership::new();
            plan.add(entry, Some(&(1..3)), Some(&(0..1)), None).unwrap();
            assert_eq!(plan.rows, [0, 1, 2].into_iter().collect());
            plan.add(entry, Some(&(1..2)), None, None).unwrap();
            assert_eq!(
                plan.rows.len(),
                3,
                "repeated headers and repeated rows retain original membership"
            );
            // Native membership validation must refuse an original cell address
            // outside the real table instead of manufacturing fallback payloads.
            let mut pages = DocPageLayout::new();
            pages.try_paginate(&index, model.page_setup()).unwrap();
            let mut actual = pages.pages()[0].slices[0].clone();
            let cell = actual
                .table_pieces
                .as_mut()
                .expect("oversized original row has native pieces")[0]
                .cells
                .first_mut()
                .unwrap();
            cell.cell.col = 500;
            assert!(FragmentMembership::new()
                .add(
                    entry,
                    actual.table_rows.as_ref(),
                    actual.repeated_table_rows.as_ref(),
                    actual.table_pieces.as_deref()
                )
                .is_err());
        });
    }
}
