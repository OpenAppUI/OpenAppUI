//! Explicit addressed navigation through the existing native text session.
use super::*;
use openapp_text::{AnchorId, DocAddress, DocSelection, ReferenceError, ResolvedDocAddress};

/// An exact native address captured by this view's existing model owner and
/// revision. It is a read-only receipt, not an anchor, selection or cached layout.
/// Foreign owners, stale source and unplaced addresses refuse quiet reveal.
#[derive(Clone)]
pub struct DocViewTarget {
    model: openapp_text::SharedRichDocModel,
    revision: u64,
    address: DocAddress,
}
impl DocViewTarget {
    /// Original source address at capture; re-query after source changes.
    pub fn address(&self) -> DocAddress {
        self.address
    }
    /// Native source revision at capture.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}
impl RichDocAreaHandle {
    /// Capture an exact source receipt without changing selection or history.
    /// Numeric source keys alone cannot authorize reveal in another model.
    pub fn view_target(&self, address: DocAddress) -> Result<DocViewTarget, ReferenceError> {
        let model = self
            .model
            .try_borrow_untracked()
            .map_err(|_| ReferenceError::Borrowed)?;
        let resolved = model
            .resolve_address(address)
            .ok_or(ReferenceError::DetachedTarget)?;
        if model.address_of(resolved) != Some(address) {
            return Err(ReferenceError::DetachedTarget);
        }
        Ok(DocViewTarget {
            model: self.model.clone(),
            revision: model.version(),
            address,
        })
    }
    /// Capture native outline entries with owner/revision-checked reveal receipts.
    /// A bare model outline is still a value query; it grants no view authority.
    pub fn outline_view_targets(
        &self,
    ) -> Result<Vec<(openapp_text::DocOutlineEntry, DocViewTarget)>, ReferenceError> {
        let model = self
            .model
            .try_borrow_untracked()
            .map_err(|_| ReferenceError::Borrowed)?;
        let outline = model.outline();
        Ok(outline
            .entries
            .into_iter()
            .map(|entry| {
                let target = DocViewTarget {
                    model: self.model.clone(),
                    revision: outline.revision,
                    address: entry.address,
                };
                (entry, target)
            })
            .collect())
    }
    /// Reveal an exact original source line while preserving native input,
    /// selection, body return, pending typing, grid, focus and Undo ownership.
    /// Composition may remain active for another original story when its
    /// accepted geometry can project the target. An address in the composing
    /// body paragraph, cell or region refuses until its provisional layout
    /// settles; original bytes must not be mistaken for temporary bytes.
    /// A pointer gesture, stale/foreign receipt, borrowed
    /// model, unmounted view or unavailable actual placement refuses intact.
    pub fn reveal_view_target(&self, target: &DocViewTarget) -> Result<(), ReferenceError> {
        if !self.model.ptr_eq(&target.model) {
            return Err(ReferenceError::UnknownTarget);
        }
        {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| ReferenceError::Borrowed)?;
            if model.version() != target.revision {
                return Err(ReferenceError::DetachedTarget);
            }
        }
        if !self
            .gesture
            .try_borrow()
            .is_ok_and(|gesture| gesture.is_none())
        {
            return Err(ReferenceError::InputBusy);
        }
        let node = self.mounted.get().ok_or(ReferenceError::UnavailableView)?;
        let band = self
            .addressed_view_band(target.address)
            .ok_or(ReferenceError::UnavailableView)?;
        // Resource/geometry admission can call an application provider. Recheck
        // source authority after that boundary and before publishing any reveal.
        {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| ReferenceError::Borrowed)?;
            if model.version() != target.revision {
                return Err(ReferenceError::DetachedTarget);
            }
        }
        if !self
            .gesture
            .try_borrow()
            .is_ok_and(|gesture| gesture.is_none())
        {
            return Err(ReferenceError::InputBusy);
        }

        self.explicit_reveal.set(Some((
            target.revision,
            self.session.edit_state(),
            Some(DocQuietView::Address(target.address)),
        )));
        // Existing viewport engine clamps/reveals this native band. No direct
        // scroll arithmetic, new paginator, session mutation or focus request.
        node.reveal_content(band);
        crate::editor::caret::repaint(&self.editor_repaint);
        Ok(())
    }
    pub(super) fn addressed_view_band(&self, address: DocAddress) -> Option<Rect<Content>> {
        if self.model.try_borrow_untracked().is_err()
            || self.index.try_borrow_mut().is_err()
            || self.page_layout.try_borrow_mut().is_err()
        {
            return None;
        }
        // Receipts name committed source bytes. The existing current owner
        // uses a provisional byte/placement space while this story composes;
        // never silently project those original bytes through its new shape.
        if self.preedit.is_active() {
            let composing = self.session.edit_state().selection.caret;
            let same = match (address, composing) {
                (DocAddress::Document { block: a, .. }, DocAddress::Document { block: b, .. }) => {
                    a == b
                }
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
                (DocAddress::Region { region: a, .. }, DocAddress::Region { region: b, .. }) => {
                    a == b
                }
                _ => false,
            };
            if same {
                return None;
            }
        }
        let bounds = self.layout_bounds.get()?;
        self.with_geometry_query(|core| {
            core.sync_layout(bounds.size.width);
            let model = self.model.try_borrow_untracked().ok()?;
            let resolved = model.resolve_address(address)?;
            if model.address_of(resolved) != Some(address) {
                return None;
            }
            let mut tx = core.view_tx(bounds);
            // Quiet addressed source selects original cells, never the editing
            // session's preferred repeated-header copy on another paper.
            if let DocViewTransform::Paged(view) = &mut tx {
                view.occurrence = None;
            }
            if let ResolvedDocAddress::Atomic { block, .. } = resolved {
                let is_embed = model.block(block).as_embed().is_some();
                let id = model.block(block).id();
                drop(model);
                if !is_embed {
                    return core
                        .block_rects(id)
                        .into_iter()
                        .map(|fragment| fragment.rect)
                        .find(|r| r.size.width > 0.0 && r.size.height > 0.0);
                }
                let rect = core.embed_frame(block)?.rect;
                let local = tx.window_to_view(rect.origin);
                let band = Rect::new(
                    local.x + core.scroll_offset_x(),
                    local.y + core.scroll_offset_y(),
                    rect.size.width,
                    rect.size.height,
                );
                return [
                    band.origin.x,
                    band.origin.y,
                    band.size.width,
                    band.size.height,
                ]
                .iter()
                .all(|v| v.is_finite())
                .then_some(band)
                .filter(|r| r.size.width > 0.0 && r.size.height > 0.0);
            }
            let index = self.index.borrow();
            let rect = match resolved {
                ResolvedDocAddress::Document { caret, affinity } => {
                    let entry = index.entries().get(caret.block)?;
                    let shape = entry.shaped()?;
                    let native = shape.caret_rect_at(caret.pos, affinity);
                    let (top, height) = shape
                        .line_box_for_byte_at(caret.pos, affinity)
                        .unwrap_or((native.origin.y, native.size.height));
                    let native = Rect::new(
                        entry.indent + native.origin.x,
                        entry.y + top,
                        native.size.width,
                        height,
                    );
                    match &tx {
                        DocViewTransform::Paged(view) => {
                            view.caret_window_and_band(
                                caret.block,
                                entry,
                                native,
                                caret.pos,
                                affinity,
                            )?
                            .0
                        }
                        _ => {
                            tx.caret_geometry(caret.block, entry, native, caret.pos, affinity)
                                .0
                        }
                    }
                }
                ResolvedDocAddress::Cell { caret, affinity } => {
                    let entry = index.entries().get(caret.block)?;
                    let BlockLayoutKind::Table(rows) = &entry.kind else {
                        return None;
                    };
                    let addr = CellAddr::new(caret.row, caret.col);
                    let cell = rows
                        .get(caret.row as usize)?
                        .cells
                        .get(caret.col as usize)?;
                    let (paragraph, byte) = RichDocArea::cell_layout_resolve(cell, caret.pos.0);
                    let shape = tx.cell_native_paragraph(entry, addr, paragraph, byte, affinity)?;
                    let mut native = shape.caret_rect_at(BytePos(byte), affinity);
                    let (top, height) = shape
                        .line_box_for_byte_at(BytePos(byte), affinity)
                        .unwrap_or((native.origin.y, native.size.height));
                    native.origin.y = top;
                    native.size.height = height;
                    tx.cell_paragraph_rect_to_view(entry, addr, paragraph, byte, affinity, native)?
                }
                ResolvedDocAddress::Region { .. } => {
                    let DocViewTransform::Paged(view) = &tx else {
                        return None;
                    };
                    core.region_caret_geometry_prepared(address, None, None, &view.geometry)?
                        .0
                }
                ResolvedDocAddress::Atomic { .. } => return None,
            };
            let local = tx.window_to_view(rect.origin);
            let band = Rect::new(
                local.x + core.scroll_offset_x(),
                local.y + core.scroll_offset_y(),
                rect.size.width.max(1.0),
                rect.size.height.max(4.0),
            );
            [
                band.origin.x,
                band.origin.y,
                band.size.width,
                band.size.height,
            ]
            .iter()
            .all(|v| v.is_finite())
            .then_some(band)
        })
    }
}

impl RichDocAreaHandle {
    /// Navigate to a registered native point in body, cell or mounted region text.
    /// Active IME/pointer input refuses with InputBusy; an exclusive model writer
    /// refuses with Borrowed. Neither refusal changes input/session ownership.
    /// Quiet read-only navigation is allowed. Missing/deleted targets refuse
    /// without changing content, revision or history. A successful jump breaks
    /// typing coalescing but adds no Undo step; native frames settle/reveal caret.
    pub fn go_to_reference(&self, target: AnchorId) -> Result<(), ReferenceError> {
        self.navigate_reference(target, false)
    }
    /// Select a target's complete native range using the existing addressed
    /// session and reveal policy. A point collapses the selection. Busy input
    /// refuses intact; successful read-only navigation creates no Undo step.
    pub fn select_reference(&self, target: AnchorId) -> Result<(), ReferenceError> {
        self.navigate_reference(target, true)
    }
    /// Activate the exact original native hyperlink field. Retained reference
    /// provenance is checked before navigation; Plain/foreign/deleted fields
    /// refuse. Quiet read-only navigation uses the same session and reveal path.
    pub fn activate_page_reference(
        &self,
        address: DocAddress,
        object: openapp_text::ObjectId,
    ) -> Result<(), ReferenceError> {
        self.activate_field_reference(address, object)
    }
    /// Activate a proven original note or page-reference field through the same
    /// quiet native navigation boundary. Source identity and interaction intent
    /// are revalidated at dispatch; plain/detached/foreign fields refuse intact.
    pub fn activate_field_reference(
        &self,
        address: DocAddress,
        object: openapp_text::ObjectId,
    ) -> Result<(), ReferenceError> {
        let selection = {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| ReferenceError::Borrowed)?;
            if model
                .object_at_address(address)
                .is_none_or(|(id, _)| id != object)
                || !model.field_reference_is_interactive(address)
            {
                return Err(ReferenceError::UnknownTarget);
            }
            let target = model
                .field_reference_target(address)
                .ok_or(ReferenceError::UnknownTarget)??;
            DocSelection::new(target)
        };
        self.navigate_selection(selection)
    }
    fn navigate_reference(&self, target: AnchorId, select: bool) -> Result<(), ReferenceError> {
        let selection = {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| ReferenceError::Borrowed)?;
            let range = model.reference_selection(target)?;
            if select {
                range
            } else {
                DocSelection::new(range.anchor.unwrap_or(range.caret))
            }
        };
        self.navigate_selection(selection)
    }
    pub(super) fn navigate_selection(&self, selection: DocSelection) -> Result<(), ReferenceError> {
        if self.preedit.is_active()
            || self
                .gesture
                .try_borrow()
                .map_or(true, |gesture| gesture.is_some())
        {
            return Err(ReferenceError::InputBusy);
        }
        let mut state = {
            let model = self
                .model
                .try_borrow_untracked()
                .map_err(|_| ReferenceError::Borrowed)?;
            let address = selection.caret;
            let mut state = self.session.edit_state();
            if matches!(address, DocAddress::Document { .. }) {
                state.body_return = address;
            } else {
                let in_source = matches!(
                    model.resolve_address(state.selection.caret),
                    Some(ResolvedDocAddress::Cell { .. } | ResolvedDocAddress::Region { .. })
                );
                let valid_return =
                    model
                        .resolve_address(state.body_return)
                        .is_some_and(|resolved| {
                            matches!(resolved, ResolvedDocAddress::Document { .. })
                                && model.address_of(resolved) == Some(state.body_return)
                        });
                if !in_source || !valid_return {
                    // The SAME native projection handles selected/atomic body
                    // endpoints and the deleted-return fallback. Only this
                    // parked body point is clamped; never the registered target.
                    let projected = self.session.body_caret();
                    state.body_return = model
                        .address_of(ResolvedDocAddress::Document {
                            caret: model.clamp(projected.at),
                            affinity: projected.affinity,
                        })
                        .ok_or(ReferenceError::DetachedTarget)?;
                }
            }
            state.selection = selection;
            state.selected_atomic = None;
            state.region_occurrence = None;
            if !state.is_valid_in(&model) {
                return Err(ReferenceError::DetachedTarget);
            }
            state
        };
        if let DocAddress::Region { region, .. } = state.selection.caret {
            if self.mounted.get().is_none() {
                return Err(ReferenceError::UnavailableView);
            }
            let bounds = self
                .layout_bounds
                .get()
                .ok_or(ReferenceError::UnavailableView)?;
            let previous = self.session.edit_state();
            let preferred=matches!(previous.selection.caret,DocAddress::Region{region:source,..}if source==region)
                .then_some(previous.region_occurrence).flatten();
            let (_, hint) = self
                .query_core()
                .region_caret_geometry(bounds, state.selection.caret, preferred, None)
                .ok_or(ReferenceError::UnavailableView)?;
            state.region_occurrence = Some(hint);
        }
        self.finish_region_edit();
        self.history.borrow_mut().break_run();
        self.session.restore(state);
        self.explicit_reveal
            .set(Some((self.model.revision(), state, None)));
        self.pending_format.borrow_mut().take();
        self.cell_selection.set_if_changed(Selection2D::default());
        self.refresh_caret_cache();
        self.refresh_selection_cache();
        crate::editor::caret::repaint(&self.editor_repaint);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_cell_with_deleted_parked_body_uses_native_projection_fallback() {
        let mut doc = RichDocModel::new();
        for text in ["head", "retired", "tail"] {
            doc.push_paragraph(text, RichStyle::plain());
        }
        doc.push_table(2, 1);
        assert!(doc.set_table_cell(
            3,
            openapp_model::CellAddr::new(1, 0),
            openapp_text::StyledParagraphCell::with_text("cell", RichStyle::plain())
        ));
        let target = doc
            .address_of(ResolvedDocAddress::Cell {
                caret: openapp_text::CellCaret::new(3, 1, 0, BytePos(2)),
                affinity: openapp_text::Affinity::Upstream,
            })
            .unwrap();
        let id = doc.create_bookmark("cell", target).unwrap();
        let handle = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(doc)).handle();
        handle.set_caret(DocCaret {
            block: 1,
            pos: BytePos(2),
        });
        handle.go_to_reference(id).unwrap();
        let previous_return = handle.edit_state().body_return;
        // Real managed mutation on this SAME view connection: no foreign-view
        // dismissal repairs the session before the navigation command sees it.
        handle.model.borrow_mut().delete_range(
            DocCaret {
                block: 0,
                pos: BytePos(4),
            },
            DocCaret {
                block: 2,
                pos: BytePos(0),
            },
        );
        assert!(handle
            .model
            .borrow_untracked()
            .resolve_address(previous_return)
            .is_none());
        assert!(matches!(
            handle.edit_state().selection.caret,
            DocAddress::Cell { .. }
        ));
        handle.go_to_reference(id).unwrap();
        let model = handle.model.borrow_untracked();
        let state = handle.edit_state();
        assert_eq!(state.selection.caret, target);
        assert!(state.is_valid_in(&model));
        assert_eq!(
            state.body_return,
            model
                .address_of(ResolvedDocAddress::Document {
                    caret: model.clamp(DocCaret::start()),
                    affinity: openapp_text::Affinity::Downstream,
                })
                .unwrap()
        );
    }
    // Registered native references preserve original selection ownership.
    fn reference_after_selected_atomic(cell: bool) {
        let mut model = RichDocModel::new();
        model.insert_text(DocCaret::start(), "body target");
        let atomic = model.push_rule();
        let address = if cell {
            model.push_table(1, 1);
            assert!(model.set_table_cell(
                2,
                openapp_model::CellAddr::new(0, 0),
                openapp_text::StyledParagraphCell::with_text("cell target", RichStyle::plain())
            ));
            model
                .address_of(ResolvedDocAddress::Cell {
                    caret: openapp_text::CellCaret::new(2, 0, 0, BytePos(1)),
                    affinity: openapp_text::Affinity::Downstream,
                })
                .unwrap()
        } else {
            model
                .address_of(ResolvedDocAddress::Document {
                    caret: DocCaret {
                        block: 0,
                        pos: BytePos(1),
                    },
                    affinity: openapp_text::Affinity::Downstream,
                })
                .unwrap()
        };
        let target = model
            .create_bookmark("live registered target", address)
            .unwrap();
        let shared = openapp_text::SharedRichDocModel::new(model);
        let version = shared.revision();
        let handle = rich_doc_area_shared(shared.clone()).handle();
        handle.session.set_selected(Some(1));
        assert_eq!(handle.edit_state().selected_atomic, Some(atomic));
        assert_eq!(
            shared.borrow_untracked().reference_target(target),
            Ok(address),
            "native target is attached before navigation"
        );
        handle
            .go_to_reference(target)
            .expect("a selected atomic body unit must not detach a real body/cell reference");
        assert_eq!(handle.edit_state().selection.caret, address);
        assert_eq!(
            handle.edit_state().selected_atomic,
            None,
            "explicit point navigation leaves the old structural selection"
        );
        assert!(handle.edit_state().is_valid_in(&shared.borrow_untracked()));
        assert_eq!(shared.revision(), version);
        assert!(!handle.undo());
    }
    #[test]
    fn registered_body_navigation_clears_the_native_selected_atomic_owner() {
        reference_after_selected_atomic(false);
    }
    #[test]
    fn registered_cell_navigation_from_selected_atomic_is_not_a_detached_target() {
        reference_after_selected_atomic(true);
    }
}

/// Immutable printed-page map captured from this editor's accepted native
/// pagination. Each target belongs to that owner, source revision and native
/// preparation generation. Re-query after reflow or source/resource changes.
#[derive(Clone)]
pub struct DocPrintedPageMap {
    entries: Vec<(openapp_text::DocPrintedPage, DocPageViewTarget)>,
}
impl DocPrintedPageMap {
    /// Physical-order values and their quiet-view receipts.
    pub fn entries(&self) -> &[(openapp_text::DocPrintedPage, DocPageViewTarget)] {
        &self.entries
    }
    /// All physical occurrences of a printed label; the app owns ambiguity UI.
    pub fn matching(&self, label: &str) -> Vec<&DocPageViewTarget> {
        self.entries
            .iter()
            .filter(|(entry, _)| entry.value.label() == label)
            .map(|(_, target)| target)
            .collect()
    }
}
/// A physical-page view receipt, never a source address or persistent page ID.
/// Use it with [`RichDocAreaHandle::reveal_page_target`] to move the view while
/// retaining native input, selection and history. The receipt is bound to its
/// editor, source revision and accepted preparation; re-query the map after
/// edits or reflow rather than persisting or fabricating page identities.
#[derive(Clone)]
pub struct DocPageViewTarget {
    model: openapp_text::SharedRichDocModel,
    revision: u64,
    generation: openapp_text::DocPreparationToken,
    page: usize,
}
impl DocPageViewTarget {
    /// Zero-based native physical page ordinal.
    pub fn page(&self) -> usize {
        self.page
    }
}
impl RichDocAreaHandle {
    /// Capture native printed counters even in documents containing no fields.
    /// Continuous, unmounted, borrowed, composing or unavailable layouts refuse.
    pub fn printed_page_map(&self) -> Result<DocPrintedPageMap, ReferenceError> {
        if self.preedit.is_active() {
            return Err(ReferenceError::InputBusy);
        }
        let bounds = self
            .layout_bounds
            .get()
            .ok_or(ReferenceError::UnavailableView)?;
        self.with_geometry_query(|core| {
            Some((|| {
                core.sync_layout(bounds.size.width);
                let model = self
                    .model
                    .try_borrow_untracked()
                    .map_err(|_| ReferenceError::Borrowed)?;
                let pages = self
                    .page_layout
                    .try_borrow()
                    .map_err(|_| ReferenceError::Borrowed)?;
                if !self.presentation.get().is_paged() || pages.prepared_generation() == u64::MAX {
                    return Err(ReferenceError::UnavailableView);
                }
                let index = self
                    .index
                    .try_borrow()
                    .map_err(|_| ReferenceError::Borrowed)?;
                let entries = pages
                    .printed_pages(&model, &index)
                    .ok_or(ReferenceError::UnavailableView)?;
                Ok(DocPrintedPageMap {
                    entries: entries
                        .into_iter()
                        .map(|entry| {
                            let target = DocPageViewTarget {
                                model: self.model.clone(),
                                revision: model.version(),
                                generation: pages.preparation_token(),
                                page: entry.page,
                            };
                            (entry, target)
                        })
                        .collect(),
                })
            })())
        })
        .unwrap_or(Err(ReferenceError::UnavailableView))
    }
    /// Reveal a current page receipt without moving selection/focus/history.
    /// Read-only view is permitted; stale/foreign/reflowed/borrowed targets refuse.
    pub fn reveal_page_target(&self, target: &DocPageViewTarget) -> Result<(), ReferenceError> {
        if !self.model.ptr_eq(&target.model) {
            return Err(ReferenceError::UnknownTarget);
        }
        if self
            .model
            .try_borrow_untracked()
            .map_err(|_| ReferenceError::Borrowed)?
            .version()
            != target.revision
        {
            return Err(ReferenceError::DetachedTarget);
        }
        if !self.gesture.try_borrow().is_ok_and(|g| g.is_none()) {
            return Err(ReferenceError::InputBusy);
        }
        let current = self.printed_page_map()?;
        if !current.entries.iter().any(|(_, t)| {
            t.generation == target.generation
                && t.revision == target.revision
                && t.page == target.page
        }) {
            return Err(ReferenceError::DetachedTarget);
        }
        if self.query_core().scroll_to_page(target.page) {
            self.explicit_reveal.set(Some((
                target.revision,
                self.session.edit_state(),
                Some(DocQuietView::Page(target.page)),
            )));
            Ok(())
        } else {
            Err(ReferenceError::UnavailableView)
        }
    }
}
