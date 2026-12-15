//! Disposable original-cell AX source and its accepted native geometry.
use super::preedit_cache::{NativePreeditByteMap, PreeditPublication, PreparedPreeditScope};
use super::*;

/// Captured before application alt-text callbacks. This is neither an edit
/// buffer nor a cache: it carries the one source's logical publication only.
pub(super) struct CellAxSource {
    pub(super) block: usize,
    pub(super) addr: CellAddr,
    pub(super) text: String,
    pub(super) paragraphs: Vec<core::ops::Range<usize>>,
    pub(super) byte_map: Option<NativePreeditByteMap>,
    pub(super) objects: Vec<super::field_text::ObjectTextInput>,
    selection: (Placed<usize>, Placed<usize>),
    composing_caret: Option<usize>,
}
impl RichDocArea {
    pub(super) fn cell_ax_source(&self, publication: &PreeditPublication) -> Option<CellAxSource> {
        let addr = self.session.editing_cell()?;
        let block = self.session.editing_table()?;
        let selection = self.session.edit_state().selection;
        let fields = match publication {
            PreeditPublication::Accepted { prepared, .. } => prepared.resources.fields.clone(),
            PreeditPublication::Committed => self.index.borrow().prepared_fields(),
            PreeditPublication::Unavailable => None,
        };
        let model = self.model.borrow_untracked();
        let original = model
            .block(block)
            .as_table()?
            .cell_or_default(addr.row, addr.col);
        let position = |address| {
            let openapp_text::ResolvedDocAddress::Cell { caret, affinity } =
                model.resolve_address(address)?
            else {
                return None;
            };
            (caret.block == block && caret.row == addr.row && caret.col == addr.col)
                .then_some(Placed::new(caret.pos.0, affinity))
        };
        let focus = position(selection.caret)?;
        let anchor = selection.anchor.and_then(position).unwrap_or(focus);
        let occurrence = self
            .presentation
            .get()
            .is_paged()
            .then(|| {
                self.table_occurrence.get().map(|hint| {
                    openapp_text::DocFieldOccurrence::new(hint.page).with_column(Some(hint.column))
                })
            })
            .flatten();
        let mut objects = super::field_text::cell_objects(
            &model,
            block,
            addr,
            &original,
            fields.as_ref(),
            occurrence,
        )?;
        drop(model);
        let mut text = original.flat_text();
        let original_len = text.len();
        let preedit = self.preedit.snapshot();
        let replacement = focus.at.min(anchor.at)..focus.at.max(anchor.at);
        let byte_map = preedit.as_ref().and_then(|(marked, _)| {
            NativePreeditByteMap::for_replacement(replacement.clone(), marked.len(), original_len)
        });
        let composing_caret = if let Some((marked, cursor)) = &preedit {
            if !text.is_char_boundary(replacement.start) || !text.is_char_boundary(replacement.end)
            {
                return None;
            }
            text.replace_range(replacement.clone(), marked);
            Some(replacement.start + crate::editor::DocumentPreedit::caret_end(marked, *cursor))
        } else {
            None
        };
        if let Some(map) = byte_map {
            objects.retain_mut(|object| {
                if let Some(byte) = map.current_byte(object.byte) {
                    object.byte = byte;
                    true
                } else {
                    false
                }
            });
        }
        let active = original.resolve_flat(replacement.start).0;
        let replacement_in_one_paragraph = active == original.resolve_flat(replacement.end).0;
        let mut start = 0usize;
        let mut paragraphs = Vec::new();
        for (index, paragraph) in original
            .paras
            .iter()
            .enumerate()
            .filter(|_| replacement_in_one_paragraph || preedit.is_none())
        {
            let extra = if index == active {
                preedit.as_ref().map_or(0, |(text, _)| text.len())
            } else {
                0
            };
            let removed = if index == active && preedit.is_some() {
                replacement.len()
            } else {
                0
            };
            let end = start
                .checked_add(paragraph.text.as_str().len())?
                .checked_add(extra)?
                .checked_sub(removed)?;
            paragraphs.push(start..end);
            start = end.checked_add(1)?;
        }
        if paragraphs.is_empty() {
            paragraphs.push(0..text.len());
        }
        Some(CellAxSource {
            block,
            addr,
            text,
            paragraphs,
            byte_map,
            objects,
            selection: (anchor, focus),
            composing_caret,
        })
    }

    /// Build logical text BEFORE carving, so every run uses actual current
    /// native rows, including a newline within ONE original cell paragraph.
    pub(super) fn cell_edit_ax_text_for(
        &self,
        publication: &PreeditPublication,
    ) -> Option<openapp_a11y::AxTextContent> {
        let bounds = self.layout_bounds.get();
        let tx = match (publication, bounds) {
            (PreeditPublication::Accepted { prepared, .. }, Some(bounds)) => {
                self.query_core().view_tx_for_preedit(bounds, prepared)
            }
            (PreeditPublication::Committed, Some(bounds)) => {
                self.sync_layout(bounds.size.width);
                Some(self.view_tx(bounds))
            }
            _ => None,
        };
        let mut source = self.cell_ax_source(publication)?;
        // Copy native owners/metadata, then release every index/model/provider
        // borrow before invoking application descriptions or a nested AX reader.
        let native = if tx.is_some() {
            let index = self.index.borrow();
            index.entries().get(source.block).and_then(|entry| {
                let BlockLayoutKind::Table(rows) = &entry.kind else {
                    return None;
                };
                let cell = match publication {
                    PreeditPublication::Accepted { prepared, .. } => match &prepared.scope {
                        PreparedPreeditScope::Cell(current)
                            if current.block == entry.id && current.addr == source.addr =>
                        {
                            source.byte_map = prepared.cell_byte_map();
                            Some(current.cell.clone())
                        }
                        _ => None,
                    },
                    PreeditPublication::Committed => rows
                        .get(source.addr.row as usize)
                        .and_then(|row| row.cells.get(source.addr.col as usize))
                        .cloned(),
                    PreeditPublication::Unavailable => None,
                }?;
                (cell.paras.len() == source.paragraphs.len()
                    && cell
                        .paras
                        .iter()
                        .zip(&source.paragraphs)
                        .all(|(para, text)| para.shaped.text_byte_len() == text.len()))
                .then(|| (entry.clone(), cell))
            })
        } else {
            None
        };
        let mut rows: Vec<_> = native.as_ref().map_or_else(Vec::new, |(_, cell)| {
            cell.paras
                .iter()
                .zip(&source.paragraphs)
                .flat_map(|(paragraph, range)| {
                    crate::text_ax::row_starts(&paragraph.shaped, &source.text[range.clone()])
                        .into_iter()
                        .map(|byte| range.start + byte)
                })
                .collect()
        });
        if matches!(publication, PreeditPublication::Committed)
            && let (Some((entry, _)), Some(DocViewTransform::Paged(geometry))) =
                (native.as_ref(), tx.as_ref())
        {
            rows.clear();
            let header = source.addr.row < entry.table_header_rows;
            let block = geometry
                .primary
                .get(&entry.id)
                .map(|slice| slice.block_index);
            let mut copies = geometry
                .pages
                .iter()
                .flat_map(|page| &page.slices)
                .filter(|slice| Some(slice.block_index) == block)
                .filter(|slice| {
                    !header
                        || geometry
                            .occurrence
                            .filter(|hint| {
                                hint.table == entry.id && hint.row == source.addr.row as usize
                            })
                            .is_none_or(|hint| {
                                slice.page == hint.page && slice.column == hint.column
                            })
                });
            for slice in &mut copies {
                let Some(physical) = slice.cell_rows(entry) else {
                    continue;
                };
                let mut present = false;
                for cell in physical
                    .flat_map(|row| row.cells())
                    .filter(|cell| cell.addr == source.addr)
                {
                    present = true;
                    for paragraph in cell.paragraphs() {
                        if let Some(range) = source.paragraphs.get(paragraph.paragraph) {
                            rows.extend(
                                paragraph.lines.clone().map(|line| {
                                    range.start + paragraph.shaped.line_range(line).start
                                }),
                            );
                        }
                    }
                }
                if header && present {
                    break;
                }
            }
            rows.sort_unstable();
            rows.dedup();
        }
        if let PreeditPublication::Accepted { prepared, .. } = publication
            && let PreparedPreeditScope::Cell(current) = &prepared.scope
            && !current.placements.is_empty()
        {
            rows.clear();
            let preferred = tx.as_ref().and_then(|tx| match tx {
                DocViewTransform::Paged(geometry) => geometry.occurrence,
                _ => None,
            });
            let header =
                current.addr.row < self.index.borrow().entries()[source.block].table_header_rows;
            let chosen = preferred.map(|at| (at.page, at.column)).or_else(|| {
                current
                    .placements
                    .iter()
                    .find(|place| !place.repeated_prefix)
                    .map(|place| (place.page, place.column))
            });
            for place in &current.placements {
                if header {
                    if chosen != Some((place.page, place.column)) {
                        continue;
                    }
                } else if place.repeated_prefix {
                    continue;
                }
                for window in &place.paragraphs {
                    let Some(paragraph) = place.cell.paras.get(window.paragraph) else {
                        continue;
                    };
                    let Some(range) = source.paragraphs.get(window.paragraph) else {
                        continue;
                    };
                    rows.extend(
                        (window.first_line..window.first_line + window.line_count)
                            .map(|line| range.start + paragraph.shaped.line_range(line).start),
                    );
                }
            }
            rows.sort_unstable();
            rows.dedup();
        }
        let window_rtl = self.layout_bounds.direction() == Some(openapp_geo::LayoutDirection::Rtl);
        let spans = crate::text_ax::ax_run_spans_rows(
            &source.text,
            |line| {
                openapp_text::bidi::resolve_direction(
                    openapp_geo::LayoutDirection::Auto,
                    line,
                    if window_rtl {
                        openapp_geo::LayoutDirection::Rtl
                    } else {
                        openapp_geo::LayoutDirection::Ltr
                    },
                ) == openapp_geo::LayoutDirection::Rtl
            },
            &rows,
        );
        let field_bytes: Vec<_> = source
            .objects
            .iter()
            .filter(|object| object.field.is_some())
            .map(|object| object.byte)
            .collect();
        let spans = super::field_text::isolate_field_spans(&source.text, spans, &field_bytes)?;
        let zoom = tx.as_ref().map_or(1.0, DocViewTransform::zoom);
        let geometry: Vec<_> = spans
            .iter()
            .map(|span| {
                let (entry, cell) = native.as_ref()?;
                let tx = tx.as_ref()?;
                let paragraph = source
                    .paragraphs
                    .iter()
                    .rposition(|range| range.start <= span.range.0)?;
                let start = source.paragraphs[paragraph].start;
                let shaped = if matches!(publication, PreeditPublication::Committed) {
                    tx.cell_native_paragraph(
                        entry,
                        source.addr,
                        paragraph,
                        span.range.0 - start,
                        openapp_text::Affinity::Downstream,
                    )?
                } else if let PreeditPublication::Accepted { prepared, .. } = publication
                    && let PreparedPreeditScope::Cell(current) = &prepared.scope
                    && let DocViewTransform::Paged(geometry) = tx
                {
                    current
                        .paragraph_caret(
                            paragraph,
                            span.range.0 - start,
                            openapp_text::Affinity::Downstream,
                            geometry.occurrence,
                        )?
                        .1
                        .shaped
                } else {
                    &cell.paras.get(paragraph)?.shaped
                };
                let text = &source.text[span.range.0..span.range.1];
                let boundaries = crate::text_ax::character_starts(text);
                let geo = crate::text_ax::run_geometry_clipped(
                    shaped,
                    (span.range.0 - start, span.range.1 - start),
                    text,
                    &boundaries,
                    span.rtl,
                    0.0,
                    0.0,
                );
                let (Some([x, y, width, height]), Some(positions), Some(widths)) =
                    (geo.bounds, geo.character_positions, geo.character_widths)
                else {
                    return None;
                };
                let native = Rect::new(x, y, width, height);
                let rect = match publication {
                    PreeditPublication::Accepted { prepared, .. } => {
                        let PreparedPreeditScope::Cell(current) = &prepared.scope else {
                            return None;
                        };
                        let (rect, clip) = tx.current_cell_native_rect_local(
                            entry,
                            current,
                            paragraph,
                            span.range.0 - start,
                            openapp_text::Affinity::Downstream,
                            native,
                        )?;
                        if self.presentation.get().is_paged()
                            && clip.and_then(|clip| rect.intersection(clip)).is_none()
                        {
                            return None;
                        }
                        rect
                    }
                    PreeditPublication::Committed => tx.cell_paragraph_rect_to_local(
                        entry,
                        source.addr,
                        paragraph,
                        span.range.0 - start,
                        openapp_text::Affinity::Downstream,
                        native,
                    )?,
                    PreeditPublication::Unavailable => return None,
                };
                if let Some(bounds) = bounds {
                    if !rect.intersects(Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height))
                    {
                        return None;
                    }
                }
                Some((
                    [
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ],
                    positions.into_iter().map(|x| x * zoom).collect::<Vec<_>>(),
                    widths
                        .into_iter()
                        .map(|width| width * zoom)
                        .collect::<Vec<_>>(),
                ))
            })
            .collect();
        let selection = if let Some(caret) = source.composing_caret {
            let at = crate::text_ax::ax_caret_position(
                &source.text,
                &spans,
                caret,
                openapp_text::Affinity::Downstream,
            );
            Some((at, at))
        } else {
            let position = |placed: Placed<usize>| {
                crate::text_ax::ax_caret_position(&source.text, &spans, placed.at, placed.affinity)
            };
            Some((position(source.selection.0), position(source.selection.1)))
        };
        let renderer = self.object_renderer.borrow().clone();
        let object_descriptions =
            super::field_text::object_descriptions(&source.objects, renderer.as_deref());
        let runs = spans
            .iter()
            .zip(geometry)
            .map(|(span, geo)| {
                super::field_text::package_run(
                    &source.text,
                    &source.objects,
                    &object_descriptions,
                    span,
                    geo,
                )
            })
            .collect();
        *self.ax_published_cell_runs.borrow_mut() = spans;
        Some(openapp_a11y::AxTextContent::new(runs).with_selection(selection))
    }
}
