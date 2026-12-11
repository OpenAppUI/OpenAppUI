//! Addressed receipts ride the existing FindMatch and native preparation.
use super::*;
use openapp_text::{DocAddress, DocFieldOccurrence, DocSelection, ObjectId, ResolvedDocAddress};
type FindProjection = (DocFindMatch, Vec<Rect<Content>>);
/// One derived geometry publication for the two existing native requests.
#[derive(Default)]
pub(super) struct PreparedFind {
    highlight: Option<FindProjection>,
    reveal: Option<FindProjection>,
}
/// How repeated physical uses of one original source appear in native Find.
/// Source mode searches authored body, cell and original region text once;
/// occurrence mode preserves each actual prepared page use. Generated labels
/// are read-only receipts and require fresh enumeration after reflow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DocFindMode {
    /// Ordinary source once; generated labels retain each distinct printed value.
    #[default]
    SourceOnce,
    /// Each actual prepared occurrence, including repeated header/cell text.
    PhysicalOccurrences,
}
/// Immutable owner/revision/address/occurrence receipt carried by FindMatch.
/// Generated labels are read-only and bound to their exact native preparation.
#[derive(Clone)]
pub struct DocFindMatch {
    model: openapp_text::DocSourceToken,
    revision: u64,
    selection: DocSelection,
    occurrence: Option<DocFieldOccurrence>,
    field: Option<(ObjectId, core::ops::Range<usize>)>,
    generation: Option<openapp_text::DocPreparationToken>,
}
impl std::fmt::Debug for DocFindMatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocFindMatch")
            .field("revision", &self.revision)
            .field("selection", &self.selection)
            .field("occurrence", &self.occurrence)
            .finish()
    }
}
impl PartialEq for DocFindMatch {
    fn eq(&self, o: &Self) -> bool {
        self.model == o.model
            && self.revision == o.revision
            && self.selection == o.selection
            && self.occurrence == o.occurrence
            && self.field == o.field
            && self.generation == o.generation
    }
}
impl Eq for DocFindMatch {}
impl DocFindMatch {
    /// Original native source selection. A generated field covers its atom;
    /// its separate label range never authorizes editing generated text.
    pub fn selection(&self) -> DocSelection {
        self.selection
    }
    /// Physical use when this match is occurrence-qualified.
    pub fn occurrence(&self) -> Option<DocFieldOccurrence> {
        self.occurrence
    }
    /// True for generated labels; native replacement always refuses them.
    pub fn is_generated(&self) -> bool {
        self.field.is_some()
    }
    /// Source revision captured by this receipt.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}
pub(super) struct FindBatch {
    original: u64,
    current: u64,
    before: Option<openapp_text::DocHistorySnapshot>,
    replaced: Vec<DocSelection>,
    cell_scope: Option<DocAddress>,
}
fn end_of(mut at: DocAddress, bytes: usize) -> DocAddress {
    match &mut at {
        DocAddress::Document { pos, .. }
        | DocAddress::Cell { pos, .. }
        | DocAddress::Region { pos, .. } => pos.0 += bytes,
    }
    at
}
impl RichDocArea {
    /// Configure repeated-occurrence Find policy. This is native story reach;
    /// it does not redefine FindScope::Page (the window's widget reach).
    #[must_use]
    pub fn find_mode(self, mode: DocFindMode) -> Self {
        self.find_mode.set(mode);
        self
    }
    pub(crate) fn addressed_matches(
        &self,
        query: &str,
        options: openapp_widget::FindOptions,
    ) -> Vec<openapp_widget::FindMatch> {
        if self.model.try_borrow_untracked().is_err() {
            return Vec::new();
        }
        let handle = self.handle();
        let bounds = self.layout_bounds.get();
        let geometry_ready = if let Some(bounds) = bounds {
            handle
                .with_geometry_query(|core| {
                    core.sync_layout(bounds.size.width);
                    Some(())
                })
                .is_some()
        } else {
            false
        };
        let model = self.model.borrow_untracked();
        let mut out = Vec::new();
        let mode = self.find_mode.get();
        for segment in model.search_segments() {
            for range in crate::findable_impls::find_in(segment.text(), query, options) {
                let Some(selection) = segment.selection(range) else {
                    continue;
                };
                let mut occurrences = Vec::new();
                if mode == DocFindMode::PhysicalOccurrences && self.presentation.get().is_paged() {
                    if !geometry_ready {
                        continue;
                    }
                    if let Some(rects) = self.page_layout.borrow().source_selection_rects(
                        &model,
                        &self.index.borrow(),
                        selection,
                    ) {
                        for (o, _) in rects {
                            if !occurrences.contains(&Some(o)) {
                                occurrences.push(Some(o));
                            }
                        }
                    }
                } else {
                    occurrences.push(None);
                }
                for occurrence in occurrences {
                    out.push(DocFindMatch {
                        model: self.model.source_token(),
                        revision: model.version(),
                        selection,
                        occurrence,
                        field: None,
                        generation: occurrence
                            .map(|_| self.page_layout.borrow().preparation_token()),
                    });
                }
            }
        }
        if geometry_ready
            && let Some(fields) = self
                .index
                .borrow()
                .prepared_fields()
                .filter(|fields| fields.is_for_source(&model))
        {
            let mut seen = Vec::new();
            fields.for_each_label(|at, object, occurrence, field| {
                if mode == DocFindMode::SourceOnce {
                    let key = (at, object, field.label().to_owned());
                    if seen.contains(&key) {
                        return;
                    }
                    seen.push(key);
                }
                for range in crate::findable_impls::find_in(field.label(), query, options) {
                    out.push(DocFindMatch {
                        model: self.model.source_token(),
                        revision: model.version(),
                        selection: DocSelection::new(end_of(at, 3)).with_anchor(Some(at)),
                        occurrence: Some(occurrence),
                        generation: Some(self.page_layout.borrow().preparation_token()),
                        field: Some((object, range)),
                    });
                }
            });
        }
        // Replace-All walks the existing vector right-to-left. Keep original
        // source order even when physical occurrences have a different order.
        out.sort_by_key(|m| {
            model
                .proofing_offset(m.selection.anchor.unwrap_or(m.selection.caret))
                .unwrap_or(usize::MAX)
        });
        out.into_iter()
            .map(|m| {
                let bytes = m
                    .field
                    .is_none()
                    .then(|| {
                        model
                            .proofing_offset(m.selection.anchor?)
                            .zip(model.proofing_offset(m.selection.caret))
                    })
                    .flatten();
                if let Some((lo, hi)) = bytes {
                    openapp_widget::FindMatch::data_in_bytes(m, lo..hi)
                } else {
                    openapp_widget::FindMatch::data(m)
                }
            })
            .collect()
    }
    fn current_match(&self, m: &DocFindMatch) -> bool {
        if self.model.source_token() != m.model
            || self.model.revision() != m.revision
            || self.preedit.is_active()
        {
            return false;
        }
        if let Some(generation) = &m.generation {
            let Some(bounds) = self.layout_bounds.get() else {
                return false;
            };
            if self
                .handle()
                .with_geometry_query(|core| {
                    core.sync_layout(bounds.size.width);
                    Some(())
                })
                .is_none()
            {
                return false;
            }
            if &self.page_layout.borrow().preparation_token() != generation {
                return false;
            }
        }
        self.model.revision() == m.revision && !self.preedit.is_active()
    }
    pub(crate) fn addressed_highlight(&self, m: Option<DocFindMatch>) {
        self.find_reveal.set_if_changed(None);
        self.addressed_find
            .set_if_changed(m.filter(|m| self.current_match(m)));
        crate::editor::caret::repaint(&self.editor_repaint);
    }
    pub(crate) fn addressed_reveal(&self, m: &DocFindMatch) {
        if !self.current_match(m) || self.mounted.get().is_none() {
            return;
        }
        // Keep the existing explicit view lifetime and typed Find request.
        // The declared viewport follow consumes fresh content geometry after
        // extent commit and reports activity only when it actually moves.
        self.explicit_reveal.set(Some((
            m.revision,
            self.session.edit_state(),
            Some(DocQuietView::Find),
        )));
        self.find_reveal.set(Some(m.clone()));
    }
    pub(crate) fn addressed_replace(&self, m: &DocFindMatch, with: &str) -> bool {
        if m.is_generated()
            || self.model.source_token() != m.model
            || !self.edit_gate.permits_edit()
            || self.preedit.is_active()
            || !self.gesture.try_borrow().is_ok_and(|g| g.is_none())
        {
            return false;
        }
        let cell_scope = self.find_batch.borrow().as_ref().map_or_else(
            || {
                self.cell_edit_active()
                    .then(|| self.session.edit_state().selection.caret)
            },
            |batch| batch.cell_scope,
        );
        if let Some(current) = cell_scope {
            let same = match (current, m.selection.caret) {
                (
                    DocAddress::Cell {
                        table: a,
                        row: ar,
                        col: ac,
                        ..
                    },
                    DocAddress::Cell {
                        table: b,
                        row: br,
                        col: bc,
                        ..
                    },
                ) => a == b && ar == br && ac == bc,
                _ => false,
            };
            if !same {
                return false;
            }
        }
        let mut batch = self.find_batch.borrow_mut();
        let expected = batch.as_ref().map_or(m.revision, |b| b.current);
        if self.model.revision() != expected
            || batch
                .as_ref()
                .is_some_and(|b| b.original != m.revision || b.replaced.contains(&m.selection))
        {
            return false;
        }
        let state = self.session.edit_state();
        let Ok(model) = self.model.try_borrow_untracked() else {
            return false;
        };
        let before = DocHistory::capture_grid(&model, state, self.handle().grid_history());
        let Ok(pending) = self.pending_format.try_borrow() else {
            return false;
        };
        let pending_after = pending.as_ref().and_then(|(at, patch)| {
            model
                .point_after_text_replacement(m.selection, with, *at)
                .map(|at| (at, patch.clone()))
        });
        drop(pending);
        drop(model);
        let mut next = None;
        let outcome = self.model.transaction(expected, |draft| {
            // Plain receiving semantics capture the original ordered match-start
            // raw style BEFORE deletion. This is the same shared story action,
            // not clipboard IO, a second source map or post-replacement styling.
            next = draft.paste_special(m.selection, openapp_text::DocPaste::Plain(with));
            next.ok_or(())
        });
        let Ok(outcome) = outcome else {
            return false;
        };
        if !outcome.changed {
            return false;
        }
        if let Some(batch) = batch.as_mut() {
            if let Some(before) = batch.before.take() {
                self.history
                    .borrow_mut()
                    .record_capture(before, SnapshotSource::Structural);
            }
            batch.current = self.model.revision();
            batch.replaced.push(m.selection);
        } else {
            self.history
                .borrow_mut()
                .record_capture(before, SnapshotSource::Structural);
        }
        let mut state = state;
        state.selection = next.unwrap();
        state.selected_atomic = None;
        if matches!(state.selection.caret, DocAddress::Document { .. }) {
            state.body_return = state.selection.caret;
        }
        drop(batch);
        self.session.restore(state);
        *self.pending_format.borrow_mut() = pending_after;
        self.handle().commit();
        true
    }
    pub(crate) fn begin_addressed_replace(&self) -> bool {
        if self.find_batch.borrow().is_some()
            || !self.edit_gate.permits_edit()
            || self.preedit.is_active()
        {
            return false;
        }
        let Ok(model) = self.model.try_borrow_untracked() else {
            return false;
        };
        let before = DocHistory::capture_grid(
            &model,
            self.session.edit_state(),
            self.handle().grid_history(),
        );
        *self.find_batch.borrow_mut() = Some(FindBatch {
            original: model.version(),
            current: model.version(),
            before: Some(before),
            replaced: Vec::new(),
            cell_scope: self
                .cell_edit_active()
                .then(|| self.session.edit_state().selection.caret),
        });
        true
    }
    pub(crate) fn finish_addressed_replace(&self) {
        self.find_batch.borrow_mut().take();
    }
    #[cfg(test)]
    pub(super) fn addressed_match_band(&self) -> Option<Rect<Content>> {
        let matched = self.addressed_find.peek()?;
        self.prepared_band(&matched, self.prepared_find.borrow().highlight.as_ref())
    }
    pub(super) fn addressed_reveal_band(&self) -> Option<Rect<Content>> {
        let matched = self.find_reveal.peek()?;
        self.prepared_band(&matched, self.prepared_find.borrow().reveal.as_ref())
    }
    fn prepared_band(
        &self,
        matched: &DocFindMatch,
        projected: Option<&FindProjection>,
    ) -> Option<Rect<Content>> {
        let (receipt, rects) = projected?;
        (receipt == matched && self.prepared_match_current(receipt))
            .then(|| rects.first().copied())
            .flatten()
    }
    fn addressed_match_rects(&self, m: &DocFindMatch) -> Vec<Rect<Committed>> {
        if !self.current_match(m) {
            return Vec::new();
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return Vec::new();
        };
        self.handle()
            .with_geometry_query(|core| {
                Some((|| {
                    let tx = core.view_tx(bounds);
                    let model = self.model.borrow_untracked();
                    let index = self.index.borrow();
                    if let DocViewTransform::Paged(view) = &tx {
                        let Some(rects) = self.page_layout.borrow().source_selection_rects(
                            &model,
                            &index,
                            m.selection,
                        ) else {
                            return Vec::new();
                        };
                        rects
                            .into_iter()
                            .filter(|(o, _)| m.occurrence.is_none_or(|wanted| wanted == *o))
                            .flat_map(|(o, rect)| {
                                let rects = if let Some((object, range)) = &m.field {
                                    let Some(fields) = index.prepared_fields() else {
                                        return Vec::new();
                                    };
                                    let mut actual = Vec::new();
                                    fields.for_each_label(|at, id, occ, field| {
                                        if id == *object
                                            && Some(at) == m.selection.anchor
                                            && occ == o
                                            && let (Some(shape), Some(offset)) =
                                                (field.paragraph(), field.offset())
                                        {
                                            for native in shape.selection_rects(range.clone()) {
                                                actual.push(Rect::new(
                                                    rect.origin.x + offset.x + native.origin.x,
                                                    rect.origin.y + offset.y + native.origin.y,
                                                    native.size.width,
                                                    native.size.height,
                                                ));
                                            }
                                        }
                                    });
                                    actual
                                } else {
                                    vec![rect]
                                };
                                rects
                                    .into_iter()
                                    .filter_map(|rect| {
                                        view.geometry.native_page_rect_to_view(o.page, rect)
                                    })
                                    .collect::<Vec<_>>()
                            })
                            .collect()
                    } else {
                        match (
                            model.resolve_address(m.selection.anchor.unwrap()),
                            model.resolve_address(m.selection.caret),
                        ) {
                            (
                                Some(ResolvedDocAddress::Document { caret: a, .. }),
                                Some(ResolvedDocAddress::Document { caret: b, .. }),
                            ) if a.block == b.block => {
                                index.entries().get(a.block).map_or_else(Vec::new, |entry| {
                                    tx.text_range_to_view(a.block, entry, a.pos.0..b.pos.0, false)
                                })
                            }
                            (
                                Some(ResolvedDocAddress::Cell { caret: a, affinity }),
                                Some(ResolvedDocAddress::Cell { caret: b, .. }),
                            ) if (a.block, a.row, a.col) == (b.block, b.row, b.col) => {
                                let Some(entry) = index.entries().get(a.block) else {
                                    return Vec::new();
                                };
                                let Some(table) = model.block(a.block).as_table() else {
                                    return Vec::new();
                                };
                                let source = table.cell_or_default(a.row, a.col);
                                let (pa, lo) = source.resolve_flat(a.pos.0);
                                let (pb, hi) = source.resolve_flat(b.pos.0);
                                if pa != pb {
                                    return Vec::new();
                                }
                                let addr = CellAddr::new(a.row, a.col);
                                let Some(shape) =
                                    tx.cell_native_paragraph(entry, addr, pa, lo.0, affinity)
                                else {
                                    return Vec::new();
                                };
                                shape
                                    .selection_rects(lo.0..hi.0)
                                    .into_iter()
                                    .filter_map(|rect| {
                                        tx.cell_paragraph_rect_to_view(
                                            entry, addr, pa, lo.0, affinity, rect,
                                        )
                                    })
                                    .collect()
                            }
                            _ => Vec::new(),
                        }
                    }
                })())
            })
            .unwrap_or_default()
    }
    // Native geometry preparation is the only producer. Paint never queries
    // layout or calls resource providers while holding the frozen index.
    pub(super) fn prepare_addressed_find(&self) {
        let highlight = self.addressed_find.get();
        let reveal = self.find_reveal.get();
        let project = |m: DocFindMatch| {
            let bounds = self.layout_bounds.get()?;
            let core = self.query_core();
            let rects: Vec<Rect<Content>> = self
                .addressed_match_rects(&m)
                .into_iter()
                .map(|rect| {
                    Rect::new(
                        rect.origin.x - bounds.origin.x + core.scroll_offset_x(),
                        rect.origin.y - bounds.origin.y + core.scroll_offset_y(),
                        rect.size.width,
                        rect.size.height,
                    )
                })
                .collect();
            self.prepared_match_current(&m).then_some((m, rects))
        };
        let highlight = highlight.and_then(project);
        let reveal = match (reveal, highlight.as_ref()) {
            (Some(m), Some((shown, rects))) if &m == shown => Some((m, rects.clone())),
            (Some(m), _) => project(m),
            (None, _) => None,
        };
        *self.prepared_find.borrow_mut() = PreparedFind { highlight, reveal };
    }
    fn prepared_match_current(&self, m: &DocFindMatch) -> bool {
        self.model.source_token() == m.model
            && self.model.revision() == m.revision
            && !self.preedit.is_active()
            && m.generation
                .as_ref()
                .is_none_or(|token| &self.page_layout.borrow().preparation_token() == token)
    }
    pub(super) fn paint_addressed_find(&self, ctx: &mut PaintCtx<'_>, color: Color) {
        let Some(matched) = self.addressed_find.peek() else {
            return;
        };
        let prepared = self.prepared_find.borrow();
        let Some((receipt, rects)) = prepared.highlight.as_ref() else {
            return;
        };
        if receipt != &matched || !self.prepared_match_current(receipt) {
            return;
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return;
        };
        let core = self.query_core();
        for rect in rects {
            let view = Rect::<Committed>::new(
                rect.origin.x + bounds.origin.x - core.scroll_offset_x(),
                rect.origin.y + bounds.origin.y - core.scroll_offset_y(),
                rect.size.width,
                rect.size.height,
            );
            ctx.painter.fill_rect(view, &Paint::Solid(color));
        }
    }
}

openapp_geo::reflexive_eq!(DocFindMode, DocFindMatch);
