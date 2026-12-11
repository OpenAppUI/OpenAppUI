//! Original grid semantics captured before ANY aggregate descriptions run.
use super::preedit_cache::PreeditPublication;
use super::*;

struct GridCellSource {
    key: u64,
    column: usize,
    span: Option<openapp_model::Span>,
    text: String,
    rect: Option<[f32; 4]>,
    objects: Vec<super::field_text::ObjectTextInput>,
}
struct GridRowSource {
    key: u64,
    cells: Vec<GridCellSource>,
}
struct GridSource {
    key: u64,
    columns: usize,
    rows: Vec<GridRowSource>,
}
/// Disposable inputs to the SAME aggregate publisher, never another cache or
/// editable model. Source/field/native geometry is frozen before describe.
pub(super) struct FrozenGrids {
    sources: Vec<GridSource>,
    renderer: Option<Rc<dyn DocObjectRenderer>>,
}
impl RichDocArea {
    /// Every sibling receives the compound publisher's SAME current context.
    pub(super) fn freeze_grids_for_publication(
        &self,
        publication: &PreeditPublication,
    ) -> FrozenGrids {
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
        let active = self.cell_ax_source(publication);
        let fields = match publication {
            PreeditPublication::Accepted { prepared, .. } => prepared.resources.fields.clone(),
            PreeditPublication::Committed => self.index.borrow().prepared_fields(),
            PreeditPublication::Unavailable => None,
        };
        let renderer = self.object_renderer.borrow().clone();
        let sources = {
            let model = self.model.borrow_untracked();
            let index = tx.as_ref().map(|_| self.index.borrow());
            model
                .blocks()
                .enumerate()
                .filter_map(|(block, source)| {
                    let table = source.as_table()?;
                    let rows = (0..table.rows())
                        .map(|row| {
                            let key = openapp_widget::ax_key(&(source.id(), table.row_id(row)?));
                            let cells = (0..table.cols())
                                .filter(|&column| {
                                    let addr = CellAddr::new(row, column);
                                    table.span_at(addr).is_none_or(|span| span.anchor == addr)
                                })
                                .map(|column| {
                                    let key = openapp_widget::ax_key(&(
                                        source.id(),
                                        table.row_id(row)?,
                                        table.col_id(column)?,
                                    ));
                                    let cell = table.cell_or_default(row, column);
                                    let addr = CellAddr::new(row, column);
                                    let current = active.as_ref().filter(|source| {
                                        source.block == block && source.addr == addr
                                    });
                                    let text = current.map_or_else(
                                        || cell.flat_text(),
                                        |source| source.text.clone(),
                                    );
                                    let objects = match current {
                                        Some(source) => source.objects.clone(),
                                        None => super::field_text::cell_objects(
                                            &model,
                                            block,
                                            addr,
                                            &cell,
                                            fields.as_ref(),
                                            None,
                                        )?,
                                    };
                                    let rect =
                                        tx.as_ref().zip(index.as_ref()).and_then(|(tx, index)| {
                                            Self::table_cell_local_rect(
                                                index,
                                                tx,
                                                block,
                                                row as usize,
                                                column as usize,
                                            )
                                        });
                                    Some(GridCellSource {
                                        key,
                                        column: column as usize,
                                        span: table.span_at(addr),
                                        text,
                                        rect,
                                        objects,
                                    })
                                })
                                .collect::<Option<Vec<_>>>()?;
                            Some(GridRowSource { key, cells })
                        })
                        .collect::<Option<Vec<_>>>()?;
                    Some(GridSource {
                        key: openapp_widget::ax_key(&source.id()),
                        columns: table.cols() as usize,
                        rows,
                    })
                })
                .collect()
        };
        FrozenGrids { sources, renderer }
    }
}
impl FrozenGrids {
    /// Application metadata reads only the already frozen aggregate operands.
    pub(super) fn publish(self) -> Vec<(u64, openapp_a11y::AxGrid)> {
        let renderer = self.renderer;
        self.sources
            .into_iter()
            .map(|source| {
                let GridSource { key, columns, rows } = source;
                let count = rows.len();
                let rows = rows
                    .into_iter()
                    .enumerate()
                    .map(|(row, source)| {
                        let cells = source
                            .cells
                            .into_iter()
                            .map(|cell| {
                                let column = cell.column;
                                let objects = super::field_text::object_descriptions(
                                    &cell.objects,
                                    renderer.as_deref(),
                                );
                                let text = if objects.is_empty() {
                                    cell.text
                                } else {
                                    build_ax_text_with_objects(
                                        &cell.text,
                                        &crate::text_ax::character_starts(&cell.text),
                                        &objects,
                                    )
                                    .0
                                };
                                crate::collection_a11y::grid_cell(
                                    cell.key,
                                    column,
                                    crate::collection_a11y::GridPlace {
                                        row,
                                        col: column,
                                        col_count: columns,
                                        span: cell
                                            .span
                                            .map(|span| (span.rows as usize, span.cols as usize)),
                                    },
                                    (!text.is_empty()).then_some(text),
                                    cell.rect,
                                )
                            })
                            .collect();
                        crate::collection_a11y::grid_row(
                            source.key,
                            Some((row, count)),
                            columns,
                            cells,
                        )
                    })
                    .collect();
                (key, crate::collection_a11y::grid(count, rows))
            })
            .collect()
    }
}
