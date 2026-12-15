//! Current primary body text consumes the same admitted native preparation.
use super::preedit_cache::{NativePreeditByteMap, PreeditPublication, PreparedPreeditScope};
use super::*;

struct Source {
    text: String,
    objects: Vec<SourceObject>,
    map: Option<NativePreeditByteMap>,
}
use super::field_text::ObjectTextInput as SourceObject;
impl RichDocArea {
    pub(super) fn current_body_ax_text(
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
        let fields = match publication {
            PreeditPublication::Accepted { prepared, .. } => prepared.resources.fields.clone(),
            PreeditPublication::Committed => self.index.borrow().prepared_fields(),
            PreeditPublication::Unavailable => None,
        };
        let region_active = self.session.region_edit_active();
        let selection = self.session.edit_state().selection;
        let preedit = (!region_active).then(|| self.preedit.snapshot()).flatten();
        let preedit = preedit.filter(|_| {
            super::preedit_cache::single_paragraph_replacement(
                &self.model.borrow_untracked(),
                selection,
            )
            .is_some()
        });
        let (model_sources, caret, anchor) = {
            let model = self.model.borrow_untracked();
            let count = model.block_count();
            let caret = self.session.body_caret();
            let at = model.clamp(caret.at);
            let caret = Placed::new(
                at,
                if at == caret.at {
                    caret.affinity
                } else {
                    openapp_text::Affinity::Downstream
                },
            );
            let anchor = self
                .session
                .body_anchor()
                .map(|at| Placed::down(model.clamp(at)))
                .unwrap_or(caret);
            let sources = model
                .blocks()
                .enumerate()
                .map(|(block, source)| {
                    let mut text = Self::ax_model_text(&model, block);
                    let mut objects: Vec<_> = source
                        .as_paragraph()
                        .map(|paragraph| {
                            paragraph
                                .text()
                                .objects()
                                .map(|(object, byte, payload)| {
                                    let address = model.address_of(
                                        openapp_text::ResolvedDocAddress::Document {
                                            caret: DocCaret { block, pos: byte },
                                            affinity: openapp_text::Affinity::Downstream,
                                        },
                                    );
                                    let field = address.and_then(|address| {
                                        super::field_text::FieldTextValue::from_original(
                                            &model,
                                            address,
                                            object,
                                            &payload,
                                            fields.as_ref(),
                                            None,
                                        )
                                    });
                                    SourceObject {
                                        byte: byte.0,
                                        payload,
                                        field,
                                    }
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    let map = if block == caret.at.block {
                        preedit.as_ref().and_then(|(marked, _)| {
                            source.as_paragraph().and_then(|paragraph| {
                                let range = super::preedit_cache::single_paragraph_replacement(
                                    &model, selection,
                                )?;
                                if !text.is_char_boundary(range.start)
                                    || !text.is_char_boundary(range.end)
                                {
                                    return None;
                                }
                                let map = NativePreeditByteMap::for_replacement(
                                    range.clone(),
                                    marked.len(),
                                    paragraph.len().0,
                                )?;
                                text.replace_range(range, marked);
                                objects.retain_mut(|object| {
                                    if let Some(byte) = map.current_byte(object.byte) {
                                        object.byte = byte;
                                        true
                                    } else {
                                        false
                                    }
                                });
                                Some(map)
                            })
                        })
                    } else {
                        None
                    };
                    // A body table contributes only its existing inter-block join.
                    debug_assert!(block + 1 == count || text.ends_with('\n'));
                    Source { text, objects, map }
                })
                .collect::<Vec<_>>();
            (sources, caret, anchor)
        };
        let window_rtl = self.layout_bounds.direction() == Some(openapp_geo::LayoutDirection::Rtl);
        let mut block_spans = Vec::new();
        let mut geometry = Vec::new();
        {
            let index = tx.as_ref().map(|_| self.index.borrow());
            for (block, source) in model_sources.iter().enumerate() {
                let entry = index.as_ref().and_then(|index| index.entries().get(block));
                let shaped =
                    entry
                        .and_then(|entry| entry.shaped())
                        .map(|shaped| match publication {
                            PreeditPublication::Accepted { prepared, .. }
                                if block == caret.at.block
                                    && matches!(prepared.scope, PreparedPreeditScope::Body) =>
                            {
                                prepared.shaped.as_ref()
                            }
                            _ => shaped.as_ref(),
                        });
                let mut rows = shaped.map_or_else(Vec::new, |shaped| {
                    crate::text_ax::row_starts(shaped, &source.text)
                });
                if let Some(DocViewTransform::Paged(geometry)) = tx.as_ref() {
                    rows.clear();
                    for slice in geometry.fragments_of(block) {
                        let Some(actual) =
                            slice.entry(entry.expect("prepared body source")).shaped()
                        else {
                            continue;
                        };
                        rows.extend(
                            (slice.first_line..slice.first_line + slice.line_count)
                                .map(|line| actual.line_range(line).start),
                        );
                    }
                    rows.sort_unstable();
                    rows.dedup();
                }
                let base = openapp_text::bidi::resolve_direction(
                    openapp_geo::LayoutDirection::Auto,
                    &source.text,
                    if window_rtl {
                        openapp_geo::LayoutDirection::Rtl
                    } else {
                        openapp_geo::LayoutDirection::Ltr
                    },
                ) == openapp_geo::LayoutDirection::Rtl;
                // A document join belongs to this paragraph's final row; unlike a
                // standalone multiline editor it must not synthesize an empty
                // trailing paragraph before the next original block.
                let spans = crate::text_ax::line_run_spans_rows(&source.text, base, &rows, 0)
                    .into_iter()
                    .map(
                        |(start, end, rtl, continues_line)| crate::text_ax::AxRunSpan {
                            range: (start, end),
                            rtl,
                            continues_line,
                        },
                    )
                    .collect();
                let field_bytes: Vec<_> = source
                    .objects
                    .iter()
                    .filter(|object| object.field.is_some())
                    .map(|object| object.byte)
                    .collect();
                let spans =
                    super::field_text::isolate_field_spans(&source.text, spans, &field_bytes)?;
                let legs = spans
                    .iter()
                    .map(|span| {
                        let tx = tx.as_ref()?;
                        let entry = entry?;
                        let text = &source.text[span.range.0..span.range.1];
                        let starts = crate::text_ax::character_starts(text);
                        let actual = if let DocViewTransform::Paged(geometry) = tx {
                            geometry.fragments_of(block).find_map(|slice| {
                                let shape = slice.entry(entry).shaped()?;
                                slice
                                    .owns_caret(
                                        shape,
                                        BytePos(span.range.0),
                                        openapp_text::Affinity::Downstream,
                                    )
                                    .then_some(shape.as_ref())
                            })
                        } else {
                            shaped
                        };
                        if let Some(shaped) = actual {
                            let geo = crate::text_ax::run_geometry_clipped(
                                shaped, span.range, text, &starts, span.rtl, 0.0, 0.0,
                            );
                            let (Some([x, y, width, height]), Some(positions), Some(widths)) =
                                (geo.bounds, geo.character_positions, geo.character_widths)
                            else {
                                return None;
                            };
                            let rectangle = current_body_rect(
                                tx,
                                entry,
                                block,
                                shaped,
                                span.range.0,
                                Rect::new(x, y, width, height),
                                matches!(publication, PreeditPublication::Accepted { .. }),
                            )?;
                            Some((
                                [
                                    rectangle.origin.x,
                                    rectangle.origin.y,
                                    rectangle.size.width.max(1.0),
                                    rectangle.size.height,
                                ],
                                positions
                                    .into_iter()
                                    .map(|x| x * tx.zoom())
                                    .collect::<Vec<_>>(),
                                widths
                                    .into_iter()
                                    .map(|width| (width * tx.zoom()).max(0.0))
                                    .collect::<Vec<_>>(),
                            ))
                        } else {
                            let origin = tx.entry_local_origin(entry);
                            let rectangle = Rect::<Local>::new(
                                origin.x - entry.indent * tx.zoom(),
                                origin.y,
                                1.0,
                                entry.height * tx.zoom(),
                            );
                            rectangle
                                .intersects(Rect::new(
                                    0.0,
                                    0.0,
                                    tx.bounds().size.width,
                                    tx.bounds().size.height,
                                ))
                                .then(|| {
                                    (
                                        [
                                            rectangle.origin.x,
                                            rectangle.origin.y,
                                            rectangle.size.width,
                                            rectangle.size.height,
                                        ],
                                        vec![0.0; starts.len()],
                                        vec![0.0; starts.len()],
                                    )
                                })
                        }
                    })
                    .collect::<Vec<_>>();
                block_spans.push(spans);
                geometry.push(legs);
            }
        }
        // No source/index/provider/cache borrow crosses the application door.
        let renderer = self.object_renderer.borrow().clone();
        let mut runs = Vec::new();
        let mut starts = Vec::new();
        for ((source, spans), geometry) in model_sources.iter().zip(&block_spans).zip(geometry) {
            starts.push(runs.len());
            let descriptions =
                super::field_text::object_descriptions(&source.objects, renderer.as_deref());
            for (span, geometry) in spans.iter().zip(geometry) {
                runs.push(super::field_text::package_run(
                    &source.text,
                    &source.objects,
                    &descriptions,
                    span,
                    geometry,
                ));
            }
        }
        let position = |placed: Placed<DocCaret>| {
            let source = model_sources.get(placed.at.block)?;
            let byte = source
                .map
                .and_then(|map| map.current_byte(placed.at.pos.0))
                .unwrap_or(placed.at.pos.0);
            let mut position = crate::text_ax::ax_caret_position(
                &source.text,
                &block_spans[placed.at.block],
                byte,
                placed.affinity,
            );
            position.run += starts[placed.at.block];
            Some(position)
        };
        let selection = if region_active {
            None
        } else if let Some((marked, cursor)) = preedit {
            let source = model_sources.get(caret.at.block)?;
            let byte = source
                .map
                .map_or(caret.at.pos.0, |map| map.marked_range().start)
                + crate::editor::DocumentPreedit::caret_end(&marked, cursor);
            let mut position = crate::text_ax::ax_caret_position(
                &source.text,
                &block_spans[caret.at.block],
                byte,
                openapp_text::Affinity::Downstream,
            );
            position.run += starts[caret.at.block];
            Some((position, position))
        } else {
            Some((position(anchor)?, position(caret)?))
        };
        *self.ax_published_runs.borrow_mut() = block_spans;
        Some(openapp_a11y::AxTextContent::new(runs).with_selection(selection))
    }
}
/// The same native source-line identity selects a fixed destination. Physical
/// clipping can suppress geometry without suppressing current logical text.
pub(super) fn current_body_rect(
    tx: &DocViewTransform,
    entry: &BlockLayout,
    block: usize,
    shaped: &LaidOutParagraph,
    byte: usize,
    native: Rect<Local>,
    _preview: bool,
) -> Option<Rect<Local>> {
    let (rectangle, clip, clip_body_bounds) = match tx {
        DocViewTransform::Continuous { .. } => {
            (tx.entry_rect_to_view(entry, native), tx.bounds(), false)
        }
        DocViewTransform::Paged(geometry) => {
            let slice = geometry.fragments_of(block).find(|slice| {
                let actual = slice.entry(entry).shaped().map(|shape| shape.as_ref());
                actual.is_some_and(|actual| {
                    slice.owns_caret(actual, BytePos(byte), openapp_text::Affinity::Downstream)
                })
            })?;
            let column = geometry.slice_window_origin(slice)?;
            let column_rect = Some(slice.column_rect)?;
            let rectangle =
                slice.project_text_rect(column, entry.indent, shaped, native, geometry.zoom);
            let page = geometry.pages.get(slice.page)?;
            let paper = Rect::new(
                page.card_left,
                geometry.card_top_window(slice.page),
                page.setup.page_width,
                page.setup.page_height,
            );
            let mut clip = Rect::new(
                column.x,
                column.y + slice.col_top,
                column_rect.size.width,
                slice.height,
            )
            .intersection(paper)?;
            if page.provisional_region {
                clip = clip.intersection(Rect::new(
                    paper.origin.x,
                    column.y,
                    paper.size.width,
                    column_rect.size.height,
                ))?;
            }
            (rectangle, clip, page.provisional_region)
        }
    };
    let visible = rectangle.intersection(clip)?;
    if !rectangle.intersects(tx.bounds()) {
        return None;
    }
    // The current Region protects a smaller fixed body destination. Publish
    // its visible vertical band, while retaining the native horizontal origin
    // used by the SAME character positions/widths. Other current paths keep
    // their established full-row geometry and visibility admission.
    let rectangle = if clip_body_bounds {
        Rect::new(
            rectangle.origin.x,
            visible.origin.y,
            rectangle.size.width,
            visible.size.height,
        )
    } else {
        rectangle
    };
    Some(Rect::new(
        rectangle.origin.x - tx.bounds().origin.x,
        rectangle.origin.y - tx.bounds().origin.y,
        rectangle.size.width,
        rectangle.size.height,
    ))
}
