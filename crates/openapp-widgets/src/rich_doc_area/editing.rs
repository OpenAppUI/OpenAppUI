// Existing RichDocArea editing implementation.
use super::*;

/// Immutable grab coordinates survive table reflow to another page/column.
/// View distances include scrolling and are unzoomed exactly once.
pub(super) struct TableEdgeFrame {
    start: Point<View>,
    scroll_x: f32,
    scroll_y: f32,
    zoom: f32,
}
impl TableEdgeFrame {
    pub(super) fn capture(tx: &DocViewTransform, pos: Point<Committed>) -> Self {
        Self {
            start: tx.window_to_view(pos),
            scroll_x: tx.scroll_x(),
            scroll_y: tx.scroll_y(),
            zoom: tx.zoom(),
        }
    }
    pub(super) fn delta(
        &self,
        tx: &DocViewTransform,
        pos: Point<Committed>,
    ) -> Option<Point<Local>> {
        // A presentation zoom change invalidates this drag's captured scale.
        if tx.zoom() != self.zoom {
            return None;
        }
        let now = tx.window_to_view(pos);
        Some(Point::new(
            (now.x - self.start.x + tx.scroll_x() - self.scroll_x) / self.zoom,
            (now.y - self.start.y + tx.scroll_y() - self.scroll_y) / self.zoom,
        ))
    }
}

/// Disposable coordinates for this dispatch, resolved from the one session.
/// Stable story identities are never ordered or stored here.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum DispatchTextPosition {
    Body(DocCaret),
    Cell(openapp_text::CellCaret),
    Region(openapp_text::RegionId, BlockId, BytePos),
}

pub(super) type DispatchTextSelection =
    (Placed<DispatchTextPosition>, Option<DispatchTextPosition>);

/// Press admission is independent of the geometric classification. In-cell
/// presses keep the explicit mutation-containment whitelist.
#[derive(Clone, Copy)]
pub(super) struct PressCtx {
    pub modifiers: Modifiers,
    pub cell_edit: bool,
}
pub(super) struct EmbedHit {
    block: usize,
    payload: Rc<dyn std::any::Any>,
    renderer: Rc<dyn DocEmbedRenderer>,
    rect: Rect<Committed>,
    local: Point<Local>,
}
/// Disposable native hit, carrying the one model's stable story address.
#[derive(Clone, Copy)]
pub(super) struct ObjectHit {
    // Body/cell compatibility projection only; native Region has no body index.
    pub(super) block: Option<usize>,
    pub(super) address: openapp_text::DocAddress,
    pub(super) id: ObjectId,
    pub(super) rect: Rect<Committed>,
}
pub(super) enum PointerRegion {
    Chrome {
        index: usize,
        context: ChromeAnchor,
        rect: Rect<Local>,
    },
    Region(openapp_text::DocAddress, openapp_text::RegionOccurrenceHint),
    Insert(DocTableInsert),
    Corner(usize, EmbedFrame, EmbedCorner),
    TableEdge(usize, DocTableEdge),
    Embed(EmbedHit),
    Object(ObjectHit),
    TableChrome(usize),
    Cell(usize, CellAddr, Placed<usize>),
    Atomic(usize),
    Caret(Placed<DocCaret>),
}
pub(super) struct PointerHit {
    source_revision: u64,
    request: Option<DocDragRequest>,
    regions: Vec<PointerRegion>,
    context: PressCtx,
    editable: bool,
}
impl PointerHit {
    /// All projections traverse this one order; only admission differs.
    pub(super) fn regions(&self) -> impl Iterator<Item = &PointerRegion> {
        self.regions.iter().filter(|region| match region {
            PointerRegion::Chrome { .. } | PointerRegion::Region(..) => true,
            PointerRegion::Insert(_) | PointerRegion::Corner(..) => {
                self.editable && !self.context.cell_edit
            }
            PointerRegion::TableEdge(..) => self.editable && !self.context.modifiers.shift,
            PointerRegion::Embed(_) => {
                self.editable && !self.context.cell_edit && !self.context.modifiers.shift
            }
            PointerRegion::Object(hit) => {
                !self.context.modifiers.shift
                    && (!self.context.cell_edit
                        || matches!(hit.address, openapp_text::DocAddress::Cell { .. }))
            }
            PointerRegion::TableChrome(_) | PointerRegion::Atomic(_) => {
                !self.context.cell_edit && !self.context.modifiers.shift
            }
            PointerRegion::Cell(..) => !self.context.modifiers.shift || self.context.cell_edit,
            PointerRegion::Caret(_) => !self.context.cell_edit,
        })
    }
    pub(super) fn region_target(
        &self,
    ) -> Option<(openapp_text::DocAddress, openapp_text::RegionOccurrenceHint)> {
        self.regions().find_map(|region| match region {
            PointerRegion::Region(address, hint) => Some((*address, *hint)),
            _ => None,
        })
    }
    pub(super) fn table_insert(&self) -> Option<DocTableInsert> {
        self.regions.iter().find_map(|region| match region {
            PointerRegion::Insert(insert) => Some(*insert),
            _ => None,
        })
    }
    pub(super) fn cursor(&self, area: &RichDocArea) -> CursorIcon {
        self.regions()
            .find_map(|region| match region {
                PointerRegion::Chrome {
                    index,
                    context,
                    rect,
                } => {
                    area.chrome_layers[*index]
                        .layer
                        .cursor(self.request.as_ref()?, context, *rect)
                }
                PointerRegion::Insert(_) => Some(CursorIcon::Pointer),
                PointerRegion::Corner(_, _, corner) => Some(corner.cursor()),
                PointerRegion::TableEdge(_, edge) => Some(match edge {
                    DocTableEdge::Col { .. } | DocTableEdge::ColOuterLeading => {
                        CursorIcon::EwResize
                    }
                    DocTableEdge::Row { .. } | DocTableEdge::RowOuterTop => CursorIcon::NsResize,
                }),
                PointerRegion::Embed(hit) => {
                    hit.renderer.cursor_at(hit.payload.as_ref(), hit.local)
                }
                _ => Some(CursorIcon::IBeam),
            })
            .unwrap_or(CursorIcon::IBeam)
    }
}

/// Out-of-document policy for the one document-y caret resolver.
#[derive(Clone, Copy)]
pub(super) enum CaretEdgePolicy {
    /// Arrow motion retains its current position beyond a document edge.
    Keep,
    /// Page motion lands at the start or end when it crosses an edge.
    DocumentEdge,
}

impl RichDocArea {
    /// **This editor's ONE edit document**: what its mount hands
    /// the runtime's caret view and what the test probe
    /// (`editor::probe::EditorProbeTarget`) reads. RichDocArea pushes:
    /// its preparation stamps the caret bar in content space into
    /// `caret_content_geometry` (the view retires it with the mount), read
    /// back widget-local under the live scroll; the selection band and the
    /// document-global caret byte.
    pub(crate) fn edit_document(&self) -> Rc<dyn crate::editor::caret::EditDocument> {
        let cache = self.caret_content_geometry.clone();
        let caret_scroll = self.controller.offset_signal().clone();
        let sel_cache = Rc::clone(&self.last_selection_local);
        let position_owner = self.handle();
        let hit_owner = self.handle();
        Rc::new(crate::editor::caret::PushDocument {
            spell_damage: self.squiggle_damage_mapper(),
            spelling: Rc::new(self.handle()),
            rows_at: Box::new(move |pos| hit_owner.query_core().proofing_at_point(pos)),
            actions: Rc::new(self.handle()),
            visible: self.caret_visible.clone(),
            stamp: self.caret_content_geometry.clone(),
            caret_rect: Box::new(move || {
                cache.peek().map(|rect| Rect {
                    origin: Point::new(rect.origin.x, rect.origin.y - caret_scroll.peek().y),
                    size: rect.size,
                })
            }),
            selection_rect: Box::new(move || sel_cache.get()),
            // Lane-A closer: the caret's placement in USV — with the stored
            // affinity (w5-141b2).
            position_source: {
                let owner = self.handle();
                openapp_signals::derived(move || {
                    let _ = owner.version.get();
                    owner.session.track();
                    owner.story_caret_placement()
                })
            },
            position: Box::new(move || position_owner.story_caret_placement().usv),
        })
    }

    /// Hand the window's direction to the layout index: a
    /// paragraph with no strong character (empty, digits, punctuation) takes
    /// it, a paragraph with a strong character keeps its own (the owner's
    /// rule for multi-line editors). The index reshapes only on a change.
    pub(super) fn take_window_direction(&self, direction: LayoutDirection) {
        let direction = if direction.is_rtl() {
            openapp_geo::LayoutDirection::Rtl
        } else {
            openapp_geo::LayoutDirection::Ltr
        };
        self.index.borrow_mut().set_window_direction(direction);
    }

    /// Extend a captured body selection. Crossing a vertical viewport edge
    /// means selecting to the corresponding document edge; other points use
    /// the ordinary drag projection. Raw hit testing and keyboard movement
    /// keep their existing geometry.
    pub(super) fn extend_pointer_selection(
        &self,
        selection: &crate::editor::selection::SelectionModel<DocCaret>,
        point: Point<Committed>,
    ) {
        let current = (
            self.session
                .body_anchor()
                .unwrap_or(self.session.body_caret().at),
            self.session.body_caret().at,
        );
        // w5-141b2 — the drag's placed hit, kept when it is the active end.
        let hit = Cell::new(None);
        let extended = selection.extend(
            point,
            current,
            || {
                let placed = match self.layout_bounds.get() {
                    Some(bounds)
                        if point.y < bounds.origin.y
                            || point.y >= bounds.origin.y + bounds.size.height =>
                    {
                        Placed::down(self.doc_edge_caret_by_y(point, bounds))
                    }
                    _ => self.drag_placed_at(point)?,
                };
                hit.set(Some(placed));
                Some(placed.at)
            },
            |caret, granularity| match granularity {
                crate::editor::selection::SelectGranularity::Word => self.word_span(caret),
                _ => self.paragraph_span(caret),
            },
        );
        if let Some((anchor, active)) = extended {
            self.session.set_body_anchor(Some(anchor));
            let placed = hit
                .get()
                .filter(|p| p.at == active)
                .unwrap_or(Placed::down(active));
            self.session.set_body_caret(placed);
        }
    }

    pub(super) fn word_span(&self, at: DocCaret) -> (DocCaret, DocCaret) {
        let m = self.model.borrow_untracked();
        let at = m.clamp(at);
        let text = m.paragraph(at.block).text().as_str().to_string();
        let r = openapp_text::word_range_for_click(&text, at.pos.0);
        (
            DocCaret {
                block: at.block,
                pos: BytePos(r.start),
            },
            DocCaret {
                block: at.block,
                pos: BytePos(r.end),
            },
        )
    }

    /// The whole-paragraph span containing `at`.
    pub(super) fn paragraph_span(&self, at: DocCaret) -> (DocCaret, DocCaret) {
        let m = self.model.borrow_untracked();
        let at = m.clamp(at);
        let len = m.paragraph(at.block).len();
        (
            DocCaret {
                block: at.block,
                pos: BytePos(0),
            },
            DocCaret {
                block: at.block,
                pos: len,
            },
        )
    }

    /// Resolve a window point to a caret for the LIVE selection
    /// drag, TOTAL over the painted widget so the drag can never *freeze*.
    ///
    /// The selection-drag `MouseMove` arm used to write a caret only when
    /// [`Self::caret_at_point`] resolved `Some`, silently skipping on `None`.
    /// The runtime holds a native pointer capture for the whole
    /// press→drag→release window, so every move reaches this widget even when
    /// the cursor is off the text, off the page, or outside the window; a
    /// skipped write there STRANDS the selection at the last tracked caret
    /// rather than tracking the pointer. Today `caret_at_point` happens to be
    /// total for a painted widget — continuous `block_at_y` clamps into the
    /// nearest block, paged `PagedGeometry::resolve` clamps into the nearest
    /// page / column / fragment, and the ≥1-paragraph model invariant plus the
    /// ≥1-page pagination floor keep both non-empty — but the drag arm must not
    /// *depend* on that emergent, non-local invariant (a new presentation mode
    /// or an empty page list would reintroduce the freeze). This resolver makes
    /// the totality LOCAL and explicit:
    ///
    /// 1. retain the direct native hit wherever it resolves;
    /// 2. on `None`, clamp the window point into the widget's content bounds
    ///    and re-resolve (the transform is total *inside* the bounds);
    /// 3. if it STILL fails to resolve (a degenerate / empty layout), anchor to
    ///    the document start or end chosen by the point's y — the pointer's
    ///    drag direction.
    ///
    /// Returns `None` only before the first paint (no bounds), matching the old
    /// early guard: the caller then leaves the selection untouched, exactly as
    /// before. Pointer capture is untouched — the runtime owns it.
    ///
    /// Placed: the caret with the hit's affinity; the
    /// document-edge fallback is Downstream.
    pub(super) fn drag_placed_at(&self, pos: Point<Committed>) -> Option<Placed<DocCaret>> {
        if let Some(caret) = self.placed_at_point(pos) {
            return Some(caret);
        }
        let bounds = self.layout_bounds.get()?;
        let clamped = Self::clamp_point_into_content(pos, bounds);
        if let Some(caret) = self.placed_at_point(clamped) {
            return Some(caret);
        }
        Some(Placed::down(self.doc_edge_caret_by_y(pos, bounds)))
    }

    /// Geometric up/down caret motion: aim one caret-height above/below
    /// the current caret in document space and hit-test whatever block
    /// is there (crossing block gaps naturally).
    pub(super) fn move_vertical(&self, down: bool) {
        if self.presentation.get().is_paged() {
            let Some(bounds) = self.layout_bounds.get() else {
                return;
            };
            self.sync_layout(bounds.size.width);
            let view = self.view_tx(bounds);
            let index = self.index.borrow();
            let DocViewTransform::Paged(geometry) = view else {
                return;
            };
            let current = self.session.body_caret();
            let mut lines = Vec::new();
            for slice in geometry.pages.iter().flat_map(|page| &page.slices) {
                let Some(entry) = index.entries().get(slice.block_index) else {
                    continue;
                };
                let actual = slice.entry(entry);
                let Some(shape) = actual.shaped() else {
                    continue;
                };
                lines.extend(
                    (slice.first_line..slice.first_line + slice.line_count)
                        .map(|line| (slice, actual, shape, line)),
                );
            }
            let Some(at) = lines.iter().position(|(slice, _, shape, line)| {
                slice.block_index == current.at.block
                    && openapp_text::doc_page_layout::native_caret_line_in_window(
                        shape,
                        *line,
                        1,
                        current.at.pos.0,
                        current.affinity,
                    )
                    .is_some()
            }) else {
                return;
            };
            let next = if down {
                at.checked_add(1)
            } else {
                at.checked_sub(1)
            };
            let Some((slice, entry, shape, line)) = next.and_then(|next| lines.get(next)) else {
                return;
            };
            let (_, old_entry, old_shape, _) = lines[at];
            let aim = self.session.vertical_aim(
                old_shape
                    .caret_rect_at(current.at.pos, current.affinity)
                    .origin
                    .x
                    + old_entry.indent,
            );
            let (top, height) = shape.line_box(*line);
            let (byte, affinity) = openapp_text::hit_test_paragraph_placed(
                shape,
                Point::new(aim - entry.indent, top + height * 0.5),
            );
            self.session.set_body_caret_aiming(
                Placed::new(
                    DocCaret {
                        block: slice.block_index,
                        pos: BytePos(byte),
                    },
                    affinity,
                ),
                aim,
            );
            return;
        }
        let Some(rect) = self.caret_doc_rect() else {
            return;
        };
        let step = rect.size.height.max(4.0);
        let target_y = if down {
            rect.origin.y + rect.size.height + step * 0.5
        } else {
            rect.origin.y - step * 0.5
        };
        let aim = self.session.vertical_aim(rect.origin.x);
        if let Some(caret) = self.caret_at_doc_y(aim, target_y, down, CaretEdgePolicy::Keep) {
            self.session.set_body_caret_aiming(caret, aim);
        }
    }

    /// PgUp/PgDn — jump the caret one viewport height, preserving x.
    ///
    /// In PAGED mode a page jump steps one PAGE (not one
    /// viewport height — a viewport smaller / larger than the page would
    /// otherwise under- / over-shoot the page): see [`Self::move_page_paged`].
    pub(super) fn move_page(&self, down: bool) {
        let Some(bounds) = self.layout_bounds.get() else {
            return;
        };
        if self.presentation.get().is_paged() {
            self.move_page_paged(bounds, down);
            return;
        }
        let Some(rect) = self.caret_doc_rect() else {
            return;
        };
        let step = (bounds.size.height - rect.size.height).max(rect.size.height);
        let target_y = if down {
            rect.origin.y + step
        } else {
            rect.origin.y - step
        };
        let aim = self.session.vertical_aim(rect.origin.x);
        if let Some(caret) = self.caret_at_doc_y(aim, target_y, down, CaretEdgePolicy::DocumentEdge)
        {
            if caret != self.session.body_caret() {
                self.session.set_body_caret_aiming(caret, aim);
            }
        }
    }

    /// **PgUp/PgDn in PAGED mode.** Step ONE page: land the
    /// caret at the SAME position relative to the adjacent page's top-left
    /// (all pages share `card_left` + `page_height`, so the offset transfers
    /// 1:1), clamped to the document ends. Resolution runs through the total
    /// [`PagedGeometry::resolve`] (via [`Self::caret_at_point`]), so a target
    /// point in a margin / gutter still lands a caret on the target page rather
    /// than dead-ending. The page-aware [`Self::publish_caret_band`] then
    /// scrolls the target page into view.
    fn move_page_paged(&self, bounds: Rect<Committed>, down: bool) {
        self.sync_layout(bounds.size.width);
        // The caret's current WINDOW rect (page-aware — B1).
        let Some((caret_win, _)) = self.caret_view_geometry(bounds) else {
            return;
        };
        let geom = self.build_paged_geometry(bounds, self.presentation.get().page_gap());
        let n = geom.pages.len();
        if n == 0 {
            return;
        }
        // Navigation uses the shared nearest-card policy, including gaps.
        let Some(cur_p) = geom.nearest_page_at_window_y(caret_win.origin.y) else {
            return;
        };
        // PgDn on the last card / PgUp on the first: clamp to the document edge
        // (the continuous `caret_at_doc_y` out-of-range convention — a page jump
        // past the last card parks at the document end, past the first at the
        // start).
        if down && cur_p + 1 >= n {
            let target = {
                let m = self.model.borrow_untracked();
                match m.prev_paragraph(m.block_count()) {
                    Some(p) => DocCaret {
                        block: p,
                        pos: m.paragraph(p).len(),
                    },
                    None => return,
                }
            };
            if target != self.session.body_caret().at {
                self.session.set_body_caret(Placed::down(target));
            }
            return;
        }
        if !down && cur_p == 0 {
            let target = self.model.borrow_untracked().clamp(DocCaret::start());
            if target != self.session.body_caret().at {
                self.session.set_body_caret(Placed::down(target));
            }
            return;
        }
        let target_p = if down { cur_p + 1 } else { cur_p - 1 };
        // The caret's offset from ITS card top-left, transferred onto the target
        // card's top-left.
        let dx = caret_win.origin.x - geom.pages[cur_p].card_left;
        let dy = caret_win.origin.y - geom.card_top_window(cur_p);
        let target_pt = Point::new(
            geom.pages[target_p].card_left + dx,
            geom.card_top_window(target_p) + dy,
        );
        if let Some(caret) = self.placed_at_point(target_pt) {
            if caret != self.session.body_caret() {
                self.session.set_body_caret(caret);
            }
        }
    }

    /// The live selection as a normalized (start, end) pair, `None`
    /// when collapsed.
    pub(super) fn selection(&self) -> Option<(DocCaret, DocCaret)> {
        let anchor = self.session.body_anchor()?;
        let caret = self.session.body_caret().at;
        let (a, b) = self.model.borrow_untracked().selection_range(anchor, caret);
        (a != b).then_some((a, b))
    }

    /// The selected block, RE-VALIDATED against the current model:
    /// `None` when nothing is selected or the stored index went stale
    /// (undo/restore reshapes the block list under it) or no longer
    /// addresses an atomic block.
    pub(super) fn selected_atomic(&self) -> Option<usize> {
        let block = self.session.selected_block()?;
        let m = self.model.borrow_untracked();
        (block < m.block_count() && m.block(block).is_atomic()).then_some(block)
    }

    /// Resolve one prepared ordered hit. No press handler is called here.
    pub(super) fn pointer_hit(
        &self,
        pos: Point<Committed>,
        context: PressCtx,
    ) -> Option<PointerHit> {
        let source_revision = self.model.revision();
        if !self.query_core().ordinary_layout_allowed() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        if !bounds.contains(pos) {
            return None;
        }
        let publication = self
            .handle()
            .current_preedit_read(self.preedit_wrap_width(bounds.size.width));
        let tx = match &publication {
            super::preedit_cache::PreeditPublication::Unavailable => return None,
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                self.query_core().view_tx_for_preedit(bounds, prepared)?
            }
            super::preedit_cache::PreeditPublication::Committed => {
                self.sync_layout(bounds.size.width);
                self.view_tx(bounds)
            }
        };
        let page_pos = match &tx {
            DocViewTransform::Paged(geometry) => geometry.page_at_window(pos),
            DocViewTransform::Continuous { .. } => None,
        };
        let inside_paper = match &tx {
            DocViewTransform::Continuous { .. } => true,
            DocViewTransform::Paged(geometry) => page_pos.is_some_and(|(page, _)| {
                self.page_radius.get().is_some_and(|radius| {
                    geometry.paper_rect(page).is_some_and(|card| {
                        openapp_widget::ChildClip::rounded(card, radius).contains(pos)
                    })
                })
            }),
        };
        let block = {
            let index = self.index.borrow();
            tx.block_at(&index, pos)
        }
        .or_else(|| {
            // Cell/object admission stays inside the actual fragment. Chrome
            // may also occupy horizontal paper slack beside that same band.
            if !inside_paper {
                return None;
            }
            let DocViewTransform::Paged(geometry) = &tx else {
                return None;
            };
            let (_, _, _, slice) = geometry.resolve(pos)?;
            slice.table_rows.as_ref()?;
            let origin = geometry.slice_window_origin(slice)?;
            let column = Some(slice.column_rect)?;
            let band_point = Point::new(origin.x + column.size.width * 0.5, pos.y);
            (geometry.table_fragment_contains(slice, band_point)
                && self.table_chrome_select(slice.block_index, pos))
            .then_some(slice.block_index)
        });
        let cell = block.and_then(|block| {
            self.cell_addr_in_block(block, pos)
                .map(|addr| (block, addr))
        });
        let object = inside_paper
            .then(|| self.object_at_point(block, pos))
            .flatten();
        let edge =
            block.and_then(|block| self.table_edge_near(block, pos).map(|edge| (block, edge)));
        let corner = self.resize_corner_at(pos);
        let insert = self.table_insert_at(pos).map(|(insert, _)| insert);
        let target = object
            .and_then(|hit| hit.block)
            .or(block)
            .and_then(|block_index| {
                let (block_id, block_kind, cell) = {
                    let model = self.model.borrow_untracked();
                    let block = model.blocks().nth(block_index)?;
                    let cell = object
                        .and_then(|hit| model.resolve_address(hit.address))
                        .and_then(|at| match at {
                            openapp_text::ResolvedDocAddress::Cell { caret, .. } => {
                                Some(CellAddr::new(caret.row, caret.col))
                            }
                            _ => None,
                        })
                        .or_else(|| {
                            cell.filter(|(owner, _)| *owner == block_index)
                                .map(|(_, addr)| addr)
                        });
                    (block.id(), block.kind(), cell)
                };
                // Subsequent geometry helpers can call application metadata.
                // Keep the original identity, never the model loan, across them.
                Some(DocHoverTarget {
                    block_index,
                    block_id,
                    block_kind,
                    cell,
                    object: object
                        .filter(|hit| hit.block == Some(block_index))
                        .map(|hit| hit.id),
                    table_edge: edge.map(|(_, edge)| edge),
                    table_insert: insert,
                    block_edge: self.block_edge_near(block_index, pos),
                    resize_corner: corner.map(|(_, _, corner)| corner),
                    pos: self.layout_bounds.to_local(pos),
                })
            });
        let request = target.map(|target| DocDragRequest {
            target,
            modifiers: context.modifiers,
            page_pos,
        });
        let mut regions = Vec::new();
        if !self.chrome_layers.is_empty()
            && let Some(request) = &request
        {
            let (contexts, at) = {
                let index = self.index.borrow();
                match &tx {
                    DocViewTransform::Continuous { .. } => {
                        let visible = tx.visible_blocks(&index, bounds.size.height);
                        let frame = ChromeFrame::Continuous {
                            tx: &tx,
                            visible,
                            wrap: self.query_core().wrap_width(bounds.size.width),
                            viewport_h: bounds.size.height,
                            cull: None,
                        };
                        (
                            Self::chrome_ctxs(&index, self.model.revision(), frame),
                            Some(request.target.pos),
                        )
                    }
                    DocViewTransform::Paged(geometry) => match page_pos {
                        Some((page, at)) => {
                            let fragments = paged_fragment_ordinals(geometry);
                            (
                                Self::chrome_ctxs(
                                    &index,
                                    self.model.revision(),
                                    ChromeFrame::Paged {
                                        geom: geometry,
                                        page,
                                        frags: &fragments,
                                    },
                                ),
                                Some(at),
                            )
                        }
                        None => (Vec::new(), None),
                    },
                }
            };
            if let Some(at) = at.filter(|_| inside_paper) {
                for band in [ChromeZ::Overlay, ChromeZ::Underlay] {
                    for (index, context) in
                        self.chrome_band_order(band, &contexts).into_iter().rev()
                    {
                        if let Some(rect) = self.chrome_layers[index]
                            .layer
                            .rect(&context)
                            .filter(|rect| rect.contains(at))
                        {
                            regions.push(PointerRegion::Chrome {
                                index,
                                context,
                                rect,
                            });
                        }
                    }
                }
            }
        }
        // The same ordered receipt exposes regional text after app chrome.
        // No body/table built-in may claim the margin behind that source.
        let regional_geometry = match &tx {
            DocViewTransform::Paged(view) => Some(view.geometry.as_ref()),
            _ => None,
        };
        if inside_paper
            && let Some((address, hint)) =
                self.query_core()
                    .region_hit(bounds, pos, &publication, regional_geometry)
        {
            if let Some(hit) =
                object.filter(|hit| matches!(hit.address, openapp_text::DocAddress::Region { .. }))
            {
                regions.push(PointerRegion::Object(hit));
            }
            regions.push(PointerRegion::Region(address, hint));
            return Some(PointerHit {
                source_revision,
                request,
                regions,
                context,
                editable: self.edit_gate.permits_edit(),
            });
        }
        if let Some(insert) = insert {
            regions.push(PointerRegion::Insert(insert));
        }
        if let Some((block, frame, corner)) = corner {
            regions.push(PointerRegion::Corner(block, frame, corner));
        }
        if let Some((block, edge)) = edge {
            regions.push(PointerRegion::TableEdge(block, edge));
        }
        if let Some(embed) = block.and_then(|block| self.embed_at(block, pos)) {
            regions.push(PointerRegion::Embed(embed));
        }
        if let Some(hit) = object {
            regions.push(PointerRegion::Object(hit));
        }
        if let Some(block) = block {
            if self.table_chrome_select(block, pos) {
                regions.push(PointerRegion::TableChrome(block));
            }
            if let Some((_, addr)) = cell {
                regions.push(PointerRegion::Cell(
                    block,
                    addr,
                    self.cell_placed_at_point(block, addr, pos),
                ));
            }
            let model = self.model.borrow_untracked();
            if let Some(block_data) = model.blocks().nth(block)
                && block_data.is_atomic()
                && block_data.as_table().is_none()
            {
                regions.push(PointerRegion::Atomic(block));
            }
        }
        if !context.cell_edit {
            if let Some(caret) = self.placed_at_point_in(&tx, &publication, pos) {
                regions.push(PointerRegion::Caret(caret));
            }
        }
        if let super::preedit_cache::PreeditPublication::Accepted { prepared, caret } = &publication
        {
            match self
                .handle()
                .current_preedit_read(self.preedit_wrap_width(bounds.size.width))
            {
                super::preedit_cache::PreeditPublication::Accepted {
                    prepared: after,
                    caret: after_caret,
                } if Rc::ptr_eq(prepared, &after) && *caret == after_caret => {}
                _ => return None,
            }
        } else if self.preedit.is_active() {
            return None;
        }
        Some(PointerHit {
            source_revision,
            request,
            regions,
            context,
            editable: self.edit_gate.permits_edit(),
        })
    }

    /// Payload, owning renderer and display geometry are resolved once for
    /// both event forwarding and the pure cursor projection.
    fn embed_at(&self, block: usize, pos: Point<Committed>) -> Option<EmbedHit> {
        let (payload, display) = {
            let model = self.model.borrow_untracked();
            let embed = model.block(block).as_embed()?;
            (Rc::clone(embed.payload()), embed.display())
        };
        let bindings = self.embeds.borrow().provider_bindings();
        let renderer = bindings
            .providers()
            .find(|(kind, _)| *kind == Some(payload.as_ref().type_id()))
            .or_else(|| bindings.providers().find(|(kind, _)| kind.is_none()))
            .map(|(_, renderer)| Rc::clone(renderer))?;
        let rect = self.embed_frame(block)?.rect;
        if display.is_some() && !rect.contains(pos) {
            return None;
        }
        let local = Point::new(pos.x - rect.origin.x, pos.y - rect.origin.y);
        Some(EmbedHit {
            block,
            payload,
            renderer,
            rect,
            local,
        })
    }

    pub(super) fn forward_to_embed(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
        hit: &EmbedHit,
    ) -> Option<EventResult> {
        if !self.edit_gate.permits_edit() {
            return None;
        }
        match hit
            .renderer
            .handle(hit.payload.as_ref(), ctx, event, hit.rect)
        {
            DocEmbedEvent::Ignored => None,
            DocEmbedEvent::Handled => Some(EventResult::Handled),
            DocEmbedEvent::Changed => {
                let touched = self.model.borrow_mut().touch_embed(hit.block);
                debug_assert!(touched, "Changed embed resolved from live layout");
                let caret = self
                    .model
                    .borrow_untracked()
                    .clamp(self.session.body_caret().at);
                self.handle().commit_edit_at(caret);
                self.damage_block_band(ctx, hit.block, true);
                Some(EventResult::Handled)
            }
        }
    }

    /// Bind prepared full-box/actual-clip hits to the original stable story.
    /// Query owns placement; native dispatch owns original identity and events.
    pub(super) fn object_at_point(
        &self,
        block: Option<usize>,
        pos: Point<Committed>,
    ) -> Option<ObjectHit> {
        let bounds = self.layout_bounds.get()?;
        let current = self
            .handle()
            .current_preedit_read(self.preedit_wrap_width(bounds.size.width));
        let tx = match &current {
            super::preedit_cache::PreeditPublication::Unavailable => return None,
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => {
                self.query_core().view_tx_for_preedit(bounds, prepared)?
            }
            super::preedit_cache::PreeditPublication::Committed => self.view_tx(bounds),
        };
        let regional_geometry = match &tx {
            DocViewTransform::Paged(view) => Some(view.geometry.as_ref()),
            _ => None,
        };
        if let Some((hit, _)) =
            self.query_core()
                .region_object_at(bounds, pos, &current, regional_geometry)
        {
            return Some(hit);
        }
        let index = self.index.borrow();
        let model = self.model.borrow_untracked();
        let body_preview = match &current {
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. }
                if matches!(
                    prepared.scope,
                    super::preedit_cache::PreparedPreeditScope::Body
                ) =>
            {
                Some((
                    model.clamp(self.session.body_caret().at).block,
                    prepared.as_ref(),
                ))
            }
            _ => None,
        };
        let cell_preview = match &current {
            super::preedit_cache::PreeditPublication::Accepted { prepared, .. } => match &prepared
                .scope
            {
                super::preedit_cache::PreparedPreeditScope::Cell(current) => Some(current.as_ref()),
                _ => None,
            },
            _ => None,
        };
        if let Some((block, ordinal, rect)) = tx.body_placeholder_at(
            &index,
            &model,
            pos,
            body_preview.map(|(block, prepared)| (block, prepared.shaped.as_ref())),
        ) {
            let entry = tx.entry_at_point(&index, block, pos)?;
            let (id, original_ordinal) =
                if let Some((_, prepared)) = body_preview.filter(|(owner, _)| *owner == block) {
                    let id = prepared.objects.get(ordinal)?.0;
                    (
                        id,
                        entry
                            .object_ids
                            .iter()
                            .position(|original| *original == id)?,
                    )
                } else {
                    (*entry.object_ids.get(ordinal)?, ordinal)
                };
            let (model_id, byte, _) = model
                .block(block)
                .as_paragraph()?
                .text()
                .objects()
                .nth(original_ordinal)?;
            if id != model_id {
                return None;
            }
            let address = model.address_of(openapp_text::ResolvedDocAddress::Document {
                caret: DocCaret { block, pos: byte },
                affinity: openapp_text::Affinity::Downstream,
            })?;
            return Some(ObjectHit {
                block: Some(block),
                address,
                id,
                rect,
            });
        }
        let resolve_cell = |block| {
            let entry = tx.entry_at_point(&index, block, pos)?;
            let (addr, paragraph, ordinal, rect) =
                match tx.cell_piece_placeholder_at(entry, pos, cell_preview) {
                    Some(result) => result?,
                    None => tx.cell_placeholder_at(entry, pos, None)?,
                };
            let BlockLayoutKind::Table(rows) = &entry.kind else {
                return None;
            };
            let prepared = rows
                .get(addr.row as usize)?
                .cells
                .get(addr.col as usize)?
                .paras
                .get(paragraph)?;
            let id = *prepared.object_ids.get(ordinal)?;
            let original = model
                .block(block)
                .as_table()?
                .cell_or_default(addr.row, addr.col);
            let (model_id, byte, _) = original.paras.get(paragraph)?.text.objects().nth(ordinal)?;
            if id != model_id {
                return None;
            }
            let flat_start: usize = original
                .paras
                .iter()
                .take(paragraph)
                .map(|p| p.text.as_str().len() + 1)
                .sum();
            let address = model.address_of(openapp_text::ResolvedDocAddress::Cell {
                caret: openapp_text::CellCaret::new(
                    block,
                    addr.row,
                    addr.col,
                    BytePos(flat_start + byte.0),
                ),
                affinity: openapp_text::Affinity::Downstream,
            })?;
            Some(ObjectHit {
                block: Some(block),
                address,
                id,
                rect,
            })
        };
        block.and_then(&resolve_cell).or_else(|| {
            // Actual cached cell ink can extend below its committed table.
            // Reuse that one active original table only after the ordinary
            // receiver misses; the existing placement still owns its clip.
            let active = self.session.editing_table()?;
            if block == Some(active) || cell_preview?.block != index.entries().get(active)?.id {
                return None;
            }
            resolve_cell(active)
        })
    }

    /// Cell objects join the native cell story before dispatch. A live cell
    /// still excludes body objects/embeds; the parked body caret never acts.
    pub(super) fn handle_object_press(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
        hit: &ObjectHit,
        click_count: u8,
    ) -> EventResult {
        let target = self.model.borrow_untracked().object_at_address(hit.address);
        if target.is_none_or(|(id, _)| id != hit.id) {
            return EventResult::Ignored;
        }
        let occurrence = if let UiEvent::MouseDown { pos, .. } = event {
            let address = { self.model.borrow_untracked().resolve_address(hit.address) };
            match address {
                Some(openapp_text::ResolvedDocAddress::Cell { caret, .. }) => {
                    self.table_occurrence_at(caret.block, CellAddr::new(caret.row, caret.col), *pos)
                }
                _ => None,
            }
        } else {
            None
        };
        self.history.borrow_mut().break_run();
        if matches!(hit.address, openapp_text::DocAddress::Cell { .. })
            && !self.activate_cell_object(hit.address)
        {
            return EventResult::Ignored;
        }
        let occurrence_changed =
            occurrence.is_some_and(|next| self.table_occurrence.replace(next) != next);
        if click_count >= 2
            && let Some(result) = self.forward_to_object(ctx, event, hit)
        {
            self.finish_table_occurrence(ctx, occurrence_changed);
            return result;
        }
        self.deselect_block(ctx);
        self.select_object(ctx, hit.address);
        self.finish_table_occurrence(ctx, occurrence_changed);
        EventResult::Handled
    }

    /// Forward only the exact original object; Changed republishes the current
    /// canonical story without projecting it through the parked body caret.
    pub(super) fn forward_to_object(
        &self,
        ctx: &mut EventCtx<'_>,
        event: &UiEvent<Committed>,
        hit: &ObjectHit,
    ) -> Option<EventResult> {
        if !self.edit_gate.permits_edit() {
            return None;
        }
        // Built-in semantic fields retain native character selection. An
        // application's opaque-object handler never owns their private payload.
        if self
            .model
            .borrow_untracked()
            .field_at_address(hit.address)
            .is_some()
        {
            return None;
        }
        let renderer = self.object_renderer.borrow().clone()?;
        let (id, payload) = self
            .model
            .borrow_untracked()
            .object_at_address(hit.address)?;
        if id != hit.id {
            return None;
        }
        match renderer.handle(payload.as_ref(), ctx, event, hit.rect) {
            DocEmbedEvent::Ignored => None,
            DocEmbedEvent::Handled => Some(EventResult::Handled),
            DocEmbedEvent::Changed => {
                if self
                    .model
                    .borrow_mut()
                    .touch_object_at_address(hit.address, hit.id)
                {
                    self.handle().commit();
                    let block = match self.model.borrow_untracked().resolve_address(hit.address)? {
                        openapp_text::ResolvedDocAddress::Document { caret, .. } => caret.block,
                        openapp_text::ResolvedDocAddress::Cell { caret, .. } => caret.block,
                        openapp_text::ResolvedDocAddress::Region { .. } => {
                            self.damage_region_source_edit(ctx);
                            return Some(EventResult::Handled);
                        }
                        _ => return Some(EventResult::Handled),
                    };
                    self.damage_block_band(ctx, block, true);
                }
                Some(EventResult::Handled)
            }
        }
    }

    /// A single original object is the existing three-byte/one-character story
    /// selection. Native typing/delete/history consume that canonical selection.
    pub(super) fn select_object(&self, ctx: &mut EventCtx<'_>, address: openapp_text::DocAddress) {
        let mut end = address;
        match &mut end {
            openapp_text::DocAddress::Document { pos, affinity, .. }
            | openapp_text::DocAddress::Cell { pos, affinity, .. }
            | openapp_text::DocAddress::Region { pos, affinity, .. } => {
                pos.0 += OBJECT_REPLACEMENT.len_utf8();
                *affinity = openapp_text::Affinity::Downstream;
            }
        }
        let resolved = self.model.borrow_untracked().resolve_address(address);
        let block = match resolved {
            Some(openapp_text::ResolvedDocAddress::Document { caret, .. }) => {
                self.session.set_body_anchor(Some(caret));
                self.session.set_body_caret(Placed::down(DocCaret {
                    pos: BytePos(caret.pos.0 + OBJECT_REPLACEMENT.len_utf8()),
                    ..caret
                }));
                Some(caret.block)
            }
            Some(openapp_text::ResolvedDocAddress::Cell { caret, .. }) => {
                self.session
                    .set_selection(openapp_text::DocSelection::new(end).with_anchor(Some(address)));
                Some(caret.block)
            }
            Some(openapp_text::ResolvedDocAddress::Region { .. }) => {
                self.session
                    .set_selection(openapp_text::DocSelection::new(end).with_anchor(Some(address)));
                None
            }
            _ => return,
        };
        gestures::retire(&self.gesture);
        if let Some(block) = block {
            self.damage_block_band(ctx, block, false);
        } else {
            ctx.damage_caret();
            ctx.damage_selection();
        }
        crate::editor::caret::repaint(&self.editor_repaint);
    }

    /// Whether the installed renderer offers its built-in resize handles for
    /// embed `block` ([`DocEmbedRenderer::offers_resize_handles`]).
    fn offers_resize_handles(&self, block: usize) -> bool {
        let Some(payload) = self
            .model
            .borrow()
            .block(block)
            .as_embed()
            .map(|e| Rc::clone(e.payload()))
        else {
            return false;
        };
        // Resolve the owning renderer by payload type; unknown-type (no
        // typed renderer, no fallback) offers none — the no-renderer path.
        let bindings = self.embeds.borrow().provider_bindings();
        let renderer = bindings
            .providers()
            .find(|(kind, _)| *kind == Some(payload.as_ref().type_id()))
            .or_else(|| bindings.providers().find(|(kind, _)| kind.is_none()))
            .map(|(_, renderer)| Rc::clone(renderer));
        renderer.is_some_and(|renderer| renderer.offers_resize_handles(payload.as_ref()))
    }

    /// **The ONE source of the built-in resize handles**: the
    /// selected embed's block, its [`EmbedFrame`], and one
    /// [`RESIZE_HANDLE`] square centred on each corner of the display box
    /// (window space), or `None` when the selection is no embed whose
    /// renderer offers handles. Paint (both view modes), the hover / press
    /// classification and the cursor all read it, so a handle grabs exactly
    /// where it is painted.
    ///
    /// The handles are the box's four corners because the clamp
    /// ([`DocEmbedRenderer::resize`]) is two-dimensional. The vertical anchor
    /// of every drag is the box's flow top — a document flow fixes where a
    /// block starts, so a top-corner drag grows the box downward from it;
    /// the horizontal anchor is the opposite edge (see [`EmbedCorner`]).
    fn resize_handles(&self) -> Option<(usize, EmbedFrame, CornerHandles)> {
        let block = self.selected_atomic()?;
        if !self.offers_resize_handles(block) {
            return None;
        }
        let frame = self.embed_frame(block)?;
        let square = |corner: EmbedCorner| {
            let c = corner.of(frame.rect);
            (
                corner,
                Rect {
                    origin: Point::new(c.x - RESIZE_HANDLE / 2.0, c.y - RESIZE_HANDLE / 2.0),
                    size: Size {
                        width: RESIZE_HANDLE,
                        height: RESIZE_HANDLE,
                    },
                },
            )
        };
        Some((block, frame, EmbedCorner::CORNERS.map(square)))
    }

    /// The corner handle (+ [`RESIZE_SLOP`]) under window point `pos`, with
    /// its block and frame — the one hit test the hover target, the press and
    /// the cursor share.
    pub(super) fn resize_corner_at(
        &self,
        pos: Point<Committed>,
    ) -> Option<(usize, EmbedFrame, EmbedCorner)> {
        let (block, frame, handles) = self.resize_handles()?;
        handles.into_iter().find_map(|(corner, r)| {
            let grab = Rect {
                origin: Point::new(r.origin.x - RESIZE_SLOP, r.origin.y - RESIZE_SLOP),
                size: Size {
                    width: r.size.width + 2.0 * RESIZE_SLOP,
                    height: r.size.height + 2.0 * RESIZE_SLOP,
                },
            };
            grab.contains(pos).then_some((block, frame, corner))
        })
    }

    /// **The ONE geometry of the table insert "+"s**: for each laid
    /// out table, one [`INSERT_PLUS`] square per row boundary (rows `0..=rows`,
    /// centred on the boundary, in the gutter on the grid's leading side) and
    /// per column boundary (cols `0..=cols`, centred on the boundary AND on the
    /// grid's top outer edge — never over the previous block's text), window
    /// space, both view modes (the grid's text
    /// geometry scaled by the zoom from the block's window origin; the "+"
    /// itself keeps its window size). The boundaries are the SAME the border
    /// drag classifies (`table_edge_near`'s row stack / column edges). Paint,
    /// hover, press and cursor read it.
    pub(super) fn table_insert_at(
        &self,
        pos: Point<Committed>,
    ) -> Option<(DocTableInsert, Rect<Committed>)> {
        let bounds = self.layout_bounds.get()?;
        if !bounds.contains(pos) {
            return None;
        }
        self.table_insert_rects(bounds, |r| r.contains(pos))
            .into_iter()
            .next()
    }

    /// The window rect of one table insert "+", if its table is laid out.
    fn table_insert_rect(&self, ins: DocTableInsert) -> Option<Rect<Committed>> {
        let bounds = self.layout_bounds.get()?;
        self.table_insert_rects(bounds, |_| true)
            .into_iter()
            .find(|(i, _)| *i == ins)
            .map(|(_, r)| r)
    }

    /// Every table insert "+" whose square passes `keep`.
    fn table_insert_rects(
        &self,
        bounds: Rect<Committed>,
        keep: impl Fn(&Rect<Committed>) -> bool,
    ) -> Vec<(DocTableInsert, Rect<Committed>)> {
        let Some(tx) = self.current_query_view(bounds) else {
            return Vec::new();
        };
        let zoom = tx.zoom();
        let index = self.index.borrow();
        let square = |cx: f32, cy: f32| Rect {
            origin: Point::new(cx - INSERT_PLUS / 2.0, cy - INSERT_PLUS / 2.0),
            size: Size {
                width: INSERT_PLUS,
                height: INSERT_PLUS,
            },
        };
        let mut out = Vec::new();
        for (block, entry) in index.entries().iter().enumerate() {
            let BlockLayoutKind::Table(rows) = &entry.kind else {
                continue;
            };
            let Some(table) = self
                .model
                .borrow_untracked()
                .blocks()
                .nth(block)
                .map(|b| b.id())
            else {
                continue;
            };
            if rows.is_empty() || rows[0].cells.is_empty() {
                continue;
            }
            // Project original ROW bands, not one primary table origin.
            // A boundary has one canonical affordance (the previous row's
            // bottom; row0 also owns the table's leading boundary), so hover
            // identity does not alias occurrences on two physical pages.
            let row_rect = |row: &openapp_text::TableRowLayout| {
                tx.entry_rect_to_view(entry, Rect::new(0.0, row.top, 0.0, row.height))
            };
            let head = row_rect(&rows[0]);
            let origin = head.origin;
            // The ONE column geometry (w5-184: mirrored under Rtl).
            let Some(columns) = TableColumns::new(rows, index.window_direction()) else {
                continue;
            };
            let (grid_left, grid_right) = columns.extent();
            let grid_top = origin.y - entry.table_rule * zoom;
            // Rows: the top outer edge, then the bottom of each row in the
            // border-charged stack (the border drag's own accounting).
            // The row "+" sits in the gutter on the grid's LEADING side.
            let row_x = |x: f32| {
                if columns.is_rtl() {
                    x + grid_right * zoom + INSERT_PLUS_GAP + INSERT_PLUS / 2.0
                } else {
                    x + grid_left * zoom - INSERT_PLUS_GAP - INSERT_PLUS / 2.0
                }
            };
            let first = square(row_x(head.origin.x), head.origin.y);
            if keep(&first) {
                out.push((DocTableInsert::Row { table, at: 0 }, first));
            }
            for (row, layout) in rows.iter().enumerate() {
                let band = row_rect(layout);
                let r = square(row_x(band.origin.x), band.origin.y + band.size.height);
                if keep(&r) {
                    out.push((
                        DocTableInsert::Row {
                            table,
                            at: row as u32 + 1,
                        },
                        r,
                    ));
                }
            }
            // Columns: the leading outer edge, then the trailing edge of each
            // column (`TableColumns::boundary`, mirrored under Rtl — w5-184),
            // centred ON the top outer border — so the square never reaches the
            // previous block's line box (the block gap sits between them) and a
            // click on that text never lands on a "+". Within its square the
            // "+" takes precedence over the border's resize band (G86).
            let col_y = grid_top;
            for at in 0..=columns.cells.len() {
                let r = square(origin.x + columns.boundary(at) * zoom, col_y);
                if keep(&r) {
                    out.push((
                        DocTableInsert::Col {
                            table,
                            at: at as u32,
                        },
                        r,
                    ));
                }
            }
        }
        out
    }

    /// Track the "+" under the pointer, writing only on a change
    /// (paint subscribes the signal, so a reveal / hide repaints once).
    pub(super) fn set_table_insert_hover(&self, next: Option<DocTableInsert>) {
        if self.table_insert_hover.peek() != next {
            self.table_insert_hover.set(next);
        }
    }

    /// Paint the hovered table insert "+" — the template `Plus` icon
    /// in the editor's secondary ink, in its [`Self::table_insert_rects`]
    /// square, window space, after the document (both view modes).
    pub(super) fn paint_table_insert(&self, ctx: &mut PaintCtx<'_>) {
        // TRACKED read — the reveal / hide repaint subscription.
        let Some(ins) = self.table_insert_hover.get() else {
            return;
        };
        let Some(r) = self.table_insert_rect(ins) else {
            return;
        };
        let ink =
            openapp_style::defaults::muted_ink(ctx.app_theme(), openapp_style::GroundRole::Surface)
                .resolve(ctx.app_theme());
        crate::glyph_icon::draw_glyph_icon(
            ctx.painter,
            ctx.scale_factor,
            TABLE_INSERT_GLYPH,
            Point::new(
                r.origin.x + r.size.width / 2.0,
                r.origin.y + r.size.height / 2.0,
            ),
            INSERT_PLUS,
            ink,
            false,
        );
    }

    /// Paint the built-in corner handles of the selected embed —
    /// window space, after the document, in both view modes, read from
    /// [`Self::resize_handles`] (the same rects the press and cursor hit).
    pub(super) fn paint_resize_handles(
        &self,
        ctx: &mut PaintCtx<'_>,
        th: &openapp_style::RichDocAreaTheme,
    ) {
        if let Some((_, _, handles)) = self.resize_handles() {
            for (_, r) in handles {
                ctx.painter.fill_rect(r, &Paint::Solid(th.block_outline));
            }
        }
    }

    /// One two-dimensional resize-drag step: build
    /// the `requested` display box from the box at the grab grown by BOTH
    /// pointer deltas (window deltas ÷ zoom, signed by the grabbed corner —
    /// left / up grows from a left / top corner), ask the app to CLAMP it
    /// ([`DocEmbedRenderer::resize`], a pure hook that stores nothing — it
    /// alone decides aspect, min, max) against the SAME `wrap` the row laid
    /// out at, and — on `Some(accepted)` — write the box into the MODEL via
    /// [`RichDocModel::set_embed_display`](openapp_text::RichDocModel::set_embed_display).
    /// A LEFT-corner step also moves the box's `x_offset` so its right edge
    /// stays (the opposite edge is the horizontal anchor), inside the same
    /// undo bracket. The first accepted step of the drag records the ONE
    /// pre-drag undo snapshot through the shared gesture bracket; a refused
    /// (`None`) step changes nothing.
    pub(super) fn apply_resize_step(
        &self,
        ctx: &mut EventCtx<'_>,
        drag: ResizeDrag,
        pointer: Point<Committed>,
    ) {
        if !self.edit_gate.permits_edit() {
            return;
        }
        let payload = {
            let m = self.model.borrow_untracked();
            m.block(drag.block)
                .as_embed()
                .map(|e| Rc::clone(e.payload()))
        };
        let Some(payload) = payload else { return };
        // The renderer that owns this payload type clamps the step (typed →
        // fallback); an unknown type resolves to nothing and refuses.
        let embeds = self.embeds.borrow();
        let Some(renderer) = embeds.resolve(payload.as_ref()) else {
            return;
        };
        let dx = (pointer.x - drag.start.x) / drag.zoom;
        let dy = (pointer.y - drag.start.y) / drag.zoom;
        let grow_x = if drag.corner.is_left() { -dx } else { dx };
        let grow_y = if drag.corner.is_top() { -dy } else { dy };
        let requested = Size {
            width: (drag.start_size.width + grow_x).max(1.0),
            height: (drag.start_size.height + grow_y).max(4.0),
        };
        let Some(accepted) = renderer.resize(payload.as_ref(), requested, drag.wrap) else {
            return;
        };
        // A left corner: the RIGHT edge stays, so the box's left moves by the
        // width change (floored at the band's left edge).
        let x_offset = drag
            .corner
            .is_left()
            .then(|| (drag.start_x_offset + drag.start_size.width - accepted.width).max(0.0));
        {
            let mut m = self.model.borrow_mut();
            let stored = m.set_embed_display(drag.block, Some(accepted));
            debug_assert!(stored, "resize-drag target validated at drag start");
            if let Some(x) = x_offset {
                let moved = m.set_embed_x_offset(drag.block, x);
                debug_assert!(moved, "resize-drag target validated at drag start");
            }
        }
        let caret = self
            .model
            .borrow_untracked()
            .clamp(self.session.body_caret().at);
        self.handle().commit_edit_at(caret);
        self.damage_block_band(ctx, drag.block, true);
    }

    /// Drop a live block selection (if any), repainting its outlined
    /// row.
    pub(super) fn deselect_block(&self, ctx: &mut EventCtx<'_>) {
        if let Some(block) = self.session.selected_block() {
            self.session.set_selected(None);
            self.damage_block_band(ctx, block, false);
        }
    }

    // ── Findable seam (P2.10, document tier) ────────────────────────
    // The ⌘F pipeline anchors matches as byte ranges over the
    // FLATTENED document — `RichDocModel::full_text`'s `\n`-join
    // (paragraph text; atomic blocks contribute only the join), the
    // a11y publication's exact convention.
    //
    // Phase 7.7 GR5 (p7-7-28): a `DocBlock::Table` participates in ⌘F
    // find / spellcheck ROW-MAJOR through its cells — `full_text` lays
    // cells down `(row, col)` lexicographic (contiguous flat offsets, NO
    // new offset space), so cell matches enumerate row-major, and
    // `flat_to_cell_caret` resolves an in-table match offset back to its
    // `(BlockId, row, col, byte)` cell caret.

    /// Resolve a FLAT find offset that lands inside a [`DocBlock::Table`](openapp_text::DocBlock::Table) to its
    /// `(block, row, col, byte)` [`CellCaret`](openapp_text::CellCaret) — the `(row, col)`-keyed address
    /// the row-major ⌘F find / spellcheck convention exposes for a table cell.
    /// `None` for a paragraph /
    /// caret-free-atomic offset (those resolve through the model-tier original-source resolver).
    /// Delegates to the model-tier inverse of `full_text`'s row-major cell
    /// layout ([`RichDocModel::cell_caret_at_flat`]) — NO new offset space.
    pub fn flat_to_cell_caret(&self, offset: usize) -> Option<openapp_text::CellCaret> {
        self.model.borrow_untracked().cell_caret_at_flat(offset)
    }

    /// Current addressed cell match, derived from the one opaque receipt.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn find_cell_band_for_test(&self) -> Option<(usize, u32, u32, usize, usize)> {
        let m = self.addressed_find.peek()?;
        if m.revision() != self.model.revision() {
            return None;
        }
        let model = self.model.borrow_untracked();
        let openapp_text::ResolvedDocAddress::Cell { caret: a, .. } =
            model.resolve_address(m.selection().anchor?)?
        else {
            return None;
        };
        let openapp_text::ResolvedDocAddress::Cell { caret: b, .. } =
            model.resolve_address(m.selection().caret)?
        else {
            return None;
        };
        Some((a.block, a.row, a.col, a.pos.0, b.pos.0))
    }

    // ── Spell-check (p6-08/p6-09 at the document tier) ──────────────
    // The pass scans the FLATTENED document (`full_text`'s \n-join — the
    // findable/a11y offset convention), so spans land in flat offsets;
    // paint maps them back per block. The pass ITSELF (worker round-trip,
    // generation guard, in-flight coalescing, main-thread landing) belongs
    // to `spell_runner::SpellRunner`; the widget only says WHEN
    // (`commit_edit` / handle mutators) and WITH WHAT (the installed
    // provider).

    /// **Install the spell-check provider** — the production seam that makes
    /// squiggles + the right-click correction menu real.
    ///
    /// With `--features spellcheck` this is already done for you: the host's
    /// system checker, `openapp::SystemSpellCheckerProvider::shared()` — the
    /// one door on every host (`NSSpellChecker` on macOS, Hunspell on Linux,
    /// `ISpellChecker` on Windows), honoring the user's learned + ignored
    /// words — is installed by default. Call this to override it with your
    /// own dictionary or a domain word list; call it on any platform to bring
    /// your own backend where the host has none (`shared()` is `None` there).
    ///
    /// The provider must be `Send + Sync`: a pass runs it OFF the main thread
    /// (one scan per edit burst, coalesced), and the same handle answers the
    /// correction menu's `suggestions` call on the main thread. Installing
    /// scans the current document immediately — no first edit required.
    ///
    /// ```ignore
    /// use openapp::{rich_doc_area, SystemSpellCheckerProvider};
    ///
    /// // A per-document checker (its own ignore scope on macOS):
    /// let mut editor = rich_doc_area();
    /// if let Some(checker) = SystemSpellCheckerProvider::new() {
    ///     editor = editor.spell_provider(checker);
    /// }
    /// ```
    #[must_use]
    pub fn spell_provider<P>(self, provider: P) -> Self
    where
        P: openapp_text::SpellCheckProvider + Send + Sync + 'static,
    {
        self.install_spell_provider(provider);
        self
    }

    /// The `&self` form of [`Self::spell_provider`] — install (or swap) the
    /// provider on a live widget, e.g. when the document's language changes or
    /// the user picks a different dictionary. Rescans immediately.
    pub fn install_spell_provider<P>(&self, provider: P)
    where
        P: openapp_text::SpellCheckProvider + Send + Sync + 'static,
    {
        self.spell.install_provider(std::sync::Arc::new(provider));
    }

    /// **Install an app dictionary store** — the optional override for the
    /// correction menu's "Add to Dictionary" / "Ignore" rows.
    ///
    /// Without one, Add/Ignore route to the OS delegate (system-wide
    /// `learnWord:` / session `ignoreWord:` on macOS), which is the right
    /// default for a document app. Install a store to keep the words in the
    /// app's own storage instead (a project word list, a synced dictionary).
    #[must_use]
    pub fn spell_store<S>(self, store: S) -> Self
    where
        S: openapp_text::SpellCheckStore + 'static,
    {
        let store: crate::correction_menu::SharedStore = Rc::new(RefCell::new(store));
        self.spell.install_store(store);
        self
    }

    /// **The span-change → repaint-bands mapper** the runner damages through
    /// (see [`crate::spell_runner::SquiggleDamageMapper`]).
    ///
    /// A landed spell-check pass must NOT repaint the whole editor. It returns
    /// the widget-LOCAL rect of every block whose squiggles actually changed
    /// AND that is currently on screen:
    ///
    /// * **Changed** = the symmetric difference of the two span sets. A span
    ///   present in both sets is at the same flat offsets over the same bytes,
    ///   so its bristles are already correct on screen.
    /// * **On screen** = intersecting the viewport. An off-screen block's
    ///   squiggles paint nothing; scrolling it into view repaints it anyway
    ///   (paint reads the spans untracked, so it always reads the CURRENT set).
    /// * **Over the cap** = one rect covering the whole visible box. When an
    ///   edit shifts many visible blocks' spans at once, the honest answer IS
    ///   most of the viewport — and the damage set coalesces to that anyway
    ///   (its rect capacity is 8), so saying it directly beats emitting a
    ///   fan of rects that merge with gaps.
    ///
    /// Empty before the first layout (`layout_bounds` unset): nothing is painted,
    /// so nothing needs damaging.
    fn squiggle_damage_mapper(&self) -> crate::spell_runner::SquiggleDamageMapper {
        let handle = self.handle();
        Rc::new(move |before, after| handle.query_core().spell_damage(before, after))
    }

    /// Build the spell-specific rows for a right-click at `pos`, or
    /// `None` when the click is outside a flagged word / no provider is
    /// installed / `spellcheck(false)`. The replace closure revalidates
    /// its FLAT range against the LIVE document (the RTA stale-range
    /// degrade) before mutating, and lands as ONE undo step.
    pub(super) fn spell_rows(
        &self,
        pos: Point<Committed>,
    ) -> Option<crate::correction_menu::SpellRows> {
        crate::editor::spell::misspelled_rows_at(
            self.edit_document(),
            pos,
            &self.spell,
            self.spell.store(),
        )
    }

    /// E2 — resolve WHAT sits at window point `pos` into the shared model
    /// vocabulary (block index, stable id, kind, table cell, inline object)
    /// both the menu request and the hover classification are built from.
    /// `None` before the first paint / off every block row.
    #[allow(clippy::type_complexity)]
    fn doc_target_at(
        &self,
        pos: Point<Committed>,
    ) -> Option<(
        usize,
        BlockId,
        DocBlockKind,
        Option<CellAddr>,
        Option<ObjectId>,
    )> {
        let hit = self.pointer_hit(
            pos,
            PressCtx {
                modifiers: Modifiers::NONE,
                cell_edit: self.cell_edit_active(),
            },
        )?;
        let target = hit.request?.target;
        Some((
            target.block_index,
            target.block_id,
            target.block_kind,
            target.cell,
            target.object,
        ))
    }

    /// E2 — what a right-click at `pos` hit, the request's
    /// [`crate::MenuTarget::Document`] arm. `None` when no
    /// block resolves under the click (pre-paint) — the caller consumes the
    /// click without consulting the policy.
    fn menu_target_at(&self, pos: Point<Committed>) -> Option<DocMenuTarget> {
        let (block_index, block_id, block_kind, cell, object) = self.doc_target_at(pos)?;
        let caret = self.caret_at_point(pos)?;
        // In-selection: within the document text selection's normalized
        // span (endpoint-inclusive), or on the selected atomic block.
        let in_selection = self
            .selection()
            .is_some_and(|(a, f)| a <= caret && caret <= f)
            || self.selected_atomic() == Some(block_index);
        Some(DocMenuTarget {
            caret,
            block_index,
            block_id,
            block_kind,
            cell,
            object,
            in_selection,
        })
    }

    /// E2 — the table grid boundary within [`EDGE_SLOP`] of `pos` inside
    /// table block `block`, or `None` (not a table / not near a boundary).
    /// Classification runs in TEXT space (the [`DocViewTransform`] local
    /// frame), so paged zoom scales the band on screen. The nearest
    /// boundary wins; a row/col distance tie prefers the COLUMN.
    fn table_edge_near(&self, block: usize, pos: Point<Committed>) -> Option<DocTableEdge> {
        let bounds = self.layout_bounds.get()?;
        let tx = self.current_query_view(bounds)?;
        let index = self.index.borrow();
        let entry = tx.entry_at_point(&index, block, pos)?;
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        if rows.is_empty() || rows[0].cells.is_empty() {
            return None;
        }
        let local = tx.entry_local_point(entry, pos);
        let visible_rows = match &tx {
            DocViewTransform::Continuous { .. } => 0..rows.len(),
            DocViewTransform::Paged(geometry) => {
                let (_, _, _, slice) = geometry.resolve(pos)?;
                if slice.block_index != block {
                    return None;
                }
                let column = geometry.slice_window_origin(slice)?;
                let y = (pos.y - column.y - slice.col_top) / geometry.zoom;
                slice.table_section_at(entry, y)?.original_rows
            }
        };
        let first = rows.get(visible_rows.start)?;
        let last = rows.get(visible_rows.end.checked_sub(1)?)?;
        if local.y < first.top - entry.table_rule - EDGE_SLOP
            || local.y > last.top + last.height + entry.table_rule + EDGE_SLOP
        {
            return None;
        }
        let mut best: Option<(f32, DocTableEdge)> = None;
        let mut consider = |d: f32, edge: DocTableEdge| {
            let closer = match &best {
                Some((bd, _)) => d < *bd,
                None => true,
            };
            if d <= EDGE_SLOP && closer {
                best = Some((d, edge));
            }
        };
        // Column boundaries — the TRAILING edge of each column, through the ONE
        // column geometry (w5-184: mirrored under Rtl). Column x-bands are
        // uniform across rows (K4 resolves one `col_widths` vector for the
        // whole grid), so row 0 carries the geometry. Considered FIRST so the
        // strictly-closer replacement rule leaves a tie on the col.
        let columns = TableColumns::new(rows, index.window_direction())?;
        // A FitContent table's interior boundaries are borders: the drag turns
        // autofit off (`arm_table_edge_drag` converts the table to Fixed).
        for c in 0..columns.cells.len() {
            consider(
                (local.x - columns.boundary(c + 1)).abs(),
                DocTableEdge::Col { index: c as u32 },
            );
        }
        // G86 — the LEADING OUTER edge: the grid's leading side, wherever it
        // sits (it carries the table's `x_offset`). It arms nothing in the
        // trailing-edge vocabulary above, so it gets its own class. Considered
        // AFTER the interior boundaries so an interior tie never flips to it.
        consider(
            (local.x - columns.boundary(0)).abs(),
            DocTableEdge::ColOuterLeading,
        );
        // Row boundaries — the BOTTOM edge of each row in the border-charged
        // vertical stack (the `cell_addr_in_block` walk's accounting): the row
        // content tops start one `TABLE_BORDER` in (the top outer edge), and
        // each interior row boundary is one `TABLE_BORDER` past the row it ends.
        // A boundary arms a resize within [`EDGE_SLOP`] (4px) on each side — an
        // 8px band. Against the K4 20px row floor (`TABLE_ROW_MIN_HEIGHT`) that
        // is 4/20 = 20% of a minimum row reached from EACH of its two
        // boundaries, so at most 40% of a minimum row lies inside a resize
        // affordance — the interior 60% is unambiguously text, never armed.
        for r in visible_rows.clone() {
            let row = &rows[r];
            consider(
                (local.y - (row.top + row.height)).abs(),
                DocTableEdge::Row { index: r as u32 },
            );
        }
        // G86 — the TOP OUTER edge: the grid's top border line (at
        // `TABLE_BORDER`, where row 0's content begins — the same reference the
        // paint fold and `cell_addr_in_block` treat as the top outer edge). It
        // arms nothing in the bottom-edge vocabulary above, so it gets its own
        // class. Considered AFTER the interior boundaries.
        if visible_rows.start == 0 {
            consider((local.y - rows[0].top).abs(), DocTableEdge::RowOuterTop);
        }
        best.map(|(_, edge)| edge)
    }

    /// try to arm a table border-resize drag from a left press at window
    /// point `pos`. Returns `true` (press claimed — the caller consumes the
    /// event WITHOUT placing a caret, arming a selection, or entering/exiting
    /// a cell edit) when `pos` classifies a [`DocTableEdge`].
    ///
    /// Captures the drag's fixed inputs: immutable view grab/scroll/zoom
    /// coordinates (stable across table reflow); for an INTERIOR column the weight + the
    /// layout-px→weight scale, for a row the painted height, and for the
    /// OUTER column edges (last column's right edge / [`DocTableEdge::ColOuterLeading`])
    /// the painted per-column px vector + `x_offset` + the wrap; plus the
    /// pre-drag model clone for the lazy single-undo bracket
    /// (pushed by the shared gesture bracket on the first version-changing
    /// step).
    pub(super) fn arm_table_edge_drag(
        &self,
        block: usize,
        edge: DocTableEdge,
        pos: Point<Committed>,
    ) -> bool {
        if !self.edit_gate.permits_edit() {
            return false;
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return false;
        };
        let armed = {
            let index = self.index.borrow();
            let Some(entry) = index.entries().get(block) else {
                return false;
            };
            let BlockLayoutKind::Table(rows) = &entry.kind else {
                return false;
            };
            if rows.is_empty() || rows[0].cells.is_empty() {
                return false;
            }
            let frame = TableEdgeFrame::capture(&self.view_tx(bounds), pos);
            // The painted per-column px + the document wrap — the OUTER column
            // arms need both (interior/row arms leave them empty/0).
            let painted_cols: Vec<f32> = rows[0].cells.iter().map(|cl| cl.width).collect();
            let wrap = self.query_core().wrap_width(bounds.size.width);
            let (base, px_to_weight, base_cols_px, base_x_offset) = match edge {
                DocTableEdge::Col { index: c } => {
                    let m = self.model.borrow_untracked();
                    let Some(t) = m.block(block).as_table() else {
                        return false;
                    };
                    // G86 — the LAST column's right edge is the RIGHT OUTER edge:
                    // it widens the table (absolute px), not a weight trade.
                    // Item 3 (heat-3 follow-up, Word's AutoFit): an INTERIOR
                    // edge of a FitContent table arms on the painted px too —
                    // its first step converts the table to Fixed at them and
                    // pair-trades (`apply_table_edge_drag_step`).
                    if c + 1 == t.cols() || t.sizing() == openapp_text::TableSizing::FitContent {
                        (0.0, 1.0, painted_cols.clone(), t.x_offset())
                    } else {
                        let total: f32 = (0..t.cols()).map(|i| t.col_width(i)).sum();
                        let painted: f32 = painted_cols.iter().sum();
                        // Weight-space delta: painted = table_w·w/Σw, so one
                        // layout px is Σweights/Σpainted in weight units —
                        // stable across the drag (neighbor scaling preserves the
                        // sum).
                        let scale = if painted > 0.0 && total.is_finite() && total > 0.0 {
                            total / painted
                        } else {
                            1.0
                        };
                        (t.col_width(c), scale, Vec::new(), 0.0)
                    }
                }
                DocTableEdge::ColOuterLeading => {
                    let m = self.model.borrow_untracked();
                    let Some(t) = m.block(block).as_table() else {
                        return false;
                    };
                    (0.0, 1.0, painted_cols.clone(), t.x_offset())
                }
                DocTableEdge::Row { index: r } => {
                    let Some(row) = rows.get(r as usize) else {
                        return false;
                    };
                    (row.height, 1.0, Vec::new(), 0.0)
                }
                DocTableEdge::RowOuterTop => {
                    // The TOP outer edge grows ROW 0's minimum height (inverted
                    // delta), so the base is row 0's painted height.
                    (rows[0].height, 1.0, Vec::new(), 0.0)
                }
            };
            TableEdgeDrag {
                block,
                edge,
                frame,
                base,
                px_to_weight,
                base_cols_px,
                base_x_offset,
                wrap,
            }
        };
        // A border press keeps the BODY caret parked. Reuse the existing
        // pointer-follow guard so focus/model preparation cannot reveal that
        // unrelated caret and turn its scroll jump into resize distance.
        self.pressed_caret.set(Some(self.session.body_caret().at));
        self.caret_follow.set_if_changed(None);
        gestures::replace(
            &self.gesture,
            gestures::DocGesture::TableEdge(armed, gestures::DragUndoBracket::capture(self)),
        );
        true
    }

    /// one border-drag step: re-derive the pointer in entry-local
    /// text space, map the delta into the grabbed edge's op, and drive the ONE
    /// table-op body UNRECORDED — this drag's own bracket records the
    /// single undo step. Six edge classes:
    ///
    /// * INTERIOR column — a weight target via the captured scale →
    ///   the column resize ([`RichDocAreaHandle::resize_table_col`]'s body;
    ///   neighbor-scaling pair-sum trade, unchanged). On a FitContent table
    ///   (item 3, Word's AutoFit) the same pair trade runs on the painted px
    ///   and is written as explicit pixel columns — autofit off (Fixed).
    /// * RIGHT-OUTER column (the last column's right edge) — the last
    ///   column grows by Δx (clamped to the measure), the table WIDENS →
    ///   explicit pixel columns ([`RichDocModel::set_table_columns_px`]).
    /// * LEFT-OUTER column ([`DocTableEdge::ColOuterLeading`]) — the first
    ///   column resizes by −Δx and `x_offset` moves the opposite way, so the
    ///   table's RIGHT edge stays pinned → explicit pixel columns.
    /// * INTERIOR / BOTTOM-OUTER row — min-height = painted height + Δy →
    ///   the row resize ([`RichDocAreaHandle::resize_table_row`]'s body).
    /// * TOP-OUTER row ([`DocTableEdge::RowOuterTop`]) — row 0's min-height
    ///   = painted height − Δy (INVERTED: the table's top is placed by flow, so
    ///   dragging up grows row 0 downward) → the row resize.
    ///
    /// The first step that actually bumps the model version pushes the ONE
    /// pre-drag `Structural` snapshot; later steps ride the open bracket, so the
    /// whole drag is a single undo step.
    pub(super) fn apply_table_edge_drag_step(&self, drag: &TableEdgeDrag, pos: Point<Committed>) {
        if !self.edit_gate.permits_edit() {
            return;
        }
        /// The operation resolved from the captured press frame.
        enum StepOp {
            Col { index: u32, target: f32 },
            Row { index: u32, target: f32 },
            Cols { widths: Vec<f32>, x_offset: f32 },
        }
        let (block, op) = {
            let Some(bounds) = self.layout_bounds.get() else {
                return;
            };
            let (delta, rtl) = {
                let index = self.index.borrow();
                if index.entries().get(drag.block).is_none() {
                    return;
                }
                let Some(delta) = drag.frame.delta(&self.view_tx(bounds), pos) else {
                    return;
                };
                (delta, index.window_direction())
            };
            // w5-184 — the pointer delta read in LOGICAL direction (toward the
            // trailing side), the ONE place the border drag mirrors.
            let logical = TableColumns {
                cells: &[],
                rtl: rtl == openapp_geo::LayoutDirection::Rtl,
            };
            let dx = logical.logical_dx(delta.x);
            let dy = delta.y;
            if !dx.is_finite() || !dy.is_finite() {
                return;
            }
            let op = match drag.edge {
                // INTERIOR column: weight target (the OUTER right arm carries a
                // non-empty `base_cols_px`, so an empty one is always interior).
                DocTableEdge::Col { index } if drag.base_cols_px.is_empty() => StepOp::Col {
                    index,
                    target: drag.base + dx * drag.px_to_weight,
                },
                // Item 3 — an INTERIOR edge armed on painted px (a FitContent
                // table): G86's pair trade in px, written as explicit columns
                // (which puts the table in Fixed — autofit off).
                DocTableEdge::Col { index } if (index as usize) + 1 < drag.base_cols_px.len() => {
                    let (c, n) = (index as usize, index as usize + 1);
                    let mut widths = drag.base_cols_px.clone();
                    let pair = widths[c] + widths[n];
                    let new_c = (widths[c] + dx)
                        .max(TABLE_COL_MIN_WIDTH)
                        .min(pair - TABLE_COL_MIN_WIDTH);
                    widths[c] = new_c;
                    widths[n] = pair - new_c;
                    StepOp::Cols {
                        widths,
                        x_offset: drag.base_x_offset,
                    }
                }
                // RIGHT-OUTER column: the last column absorbs the whole Δx and
                // the table widens; clamp its growth so the grid never exceeds
                // the measure (`x_offset + Σcols <= wrap`).
                DocTableEdge::Col { .. } => {
                    let mut widths = drag.base_cols_px.clone();
                    let last = widths.len() - 1;
                    let others: f32 = widths[..last].iter().sum();
                    let max_last =
                        (drag.wrap - drag.base_x_offset - others).max(TABLE_COL_MIN_WIDTH);
                    widths[last] = (drag.base_cols_px[last] + dx)
                        .max(TABLE_COL_MIN_WIDTH)
                        .min(max_last);
                    StepOp::Cols {
                        widths,
                        x_offset: drag.base_x_offset,
                    }
                }
                // LEFT-OUTER column: col 0 resizes by −Δx; `x_offset` moves the
                // opposite way so the RIGHT edge stays pinned. Cap the growth so
                // `x_offset` never goes negative (i.e. Δ out of col 0 never
                // exceeds the available left inset).
                DocTableEdge::ColOuterLeading => {
                    let mut widths = drag.base_cols_px.clone();
                    let base0 = drag.base_cols_px[0];
                    // new0 in [MIN, base0 + base_x_offset]: the upper cap keeps
                    // `x_offset = base_x_offset - (new0 - base0) >= 0`.
                    let new0 = (base0 - dx)
                        .max(TABLE_COL_MIN_WIDTH)
                        .min(base0 + drag.base_x_offset);
                    widths[0] = new0;
                    let x_offset = drag.base_x_offset - (new0 - base0);
                    StepOp::Cols { widths, x_offset }
                }
                // INTERIOR / BOTTOM-OUTER row: min-height set.
                DocTableEdge::Row { index } => StepOp::Row {
                    index,
                    target: (drag.base + dy).max(0.0),
                },
                // TOP-OUTER row: row 0's min-height with an INVERTED delta.
                DocTableEdge::RowOuterTop => StepOp::Row {
                    index: 0,
                    target: (drag.base - dy).max(0.0),
                },
            };
            (drag.block, op)
        };
        // w6-04d — the ONE table-op body, unrecorded: this drag's bracket below
        // records the single pre-drag snapshot.
        let handle = self.handle();
        let _ = match op {
            StepOp::Col { index, target } => {
                handle.apply_table_op(block, TableOp::ResizeCol(index, target))
            }
            StepOp::Row { index, target } => {
                handle.apply_table_op(block, TableOp::ResizeRow(index, target))
            }
            StepOp::Cols { widths, x_offset } => {
                handle.apply_table_op(block, TableOp::ColumnsPx(&widths, x_offset))
            }
        };
    }

    /// **Offer a left press at window `pos` to the chrome
    /// list** (before every built-in). Builds the
    /// [`DocDragRequest`] from the SAME classification the E2 hover reporter
    /// publishes ([`Self::hover_target_at`]); a press that classifies onto no
    /// block offers nothing. The entries are asked in REVERSE paint order —
    /// the Overlay band last-registered first, then the Underlay band the same
    /// way. A layer is asked only when its `rect` on a fragment under the
    /// press (built by [`Self::chrome_ctxs`], the paint's builder) contains
    /// the press point in that fragment's paint space.
    /// Returns `true` when an entry claimed — the caller consumes the press,
    /// and move / release route to that entry.
    pub(super) fn consult_chrome(&self, hit: &PointerHit) -> bool {
        let Some(request) = &hit.request else {
            return false;
        };
        for region in hit.regions() {
            if let PointerRegion::Chrome {
                index,
                context,
                rect,
            } = region
            {
                if self.chrome_layers[*index]
                    .layer
                    .table_move(request, context, *rect)
                    && let ChromeAnchor::Fragment(fragment) = context
                    && fragment.table.as_ref().is_some_and(|table| {
                        self.arm_table_move(
                            fragment.block,
                            request,
                            table.source_version,
                            hit.source_revision,
                            hit.cursor(self),
                        )
                    })
                {
                    return true;
                }
            }
            if let PointerRegion::Chrome {
                index,
                context,
                rect,
            } = region
                && self.chrome_layers[*index]
                    .layer
                    .begin(request, context, *rect)
            {
                let chrome =
                    gestures::ChromeGesture::new(Rc::clone(&self.chrome_layers[*index].layer));
                if self.model.revision() != hit.source_revision
                    || !self.edit_gate.permits_edit()
                    || self.layout_bounds.get().is_none()
                    || self.gesture.borrow().is_some()
                {
                    chrome.cancel();
                } else {
                    gestures::replace(
                        &self.gesture,
                        gestures::DocGesture::Chrome(chrome, hit.cursor(self)),
                    );
                }
                return true;
            }
        }
        false
    }

    /// The press order over [`Self::chrome_layers`]: the reverse paint order —
    /// the Overlay band from its last entry to its first, then the Underlay
    /// band the same way.
    /// The actual forward layer-instance order, shared by paint and picking.
    /// Reverse this receipt for press/cursor; do not rebuild a second policy.
    fn chrome_band_order(
        &self,
        z: ChromeZ,
        anchors: &[ChromeAnchor],
    ) -> Vec<(usize, ChromeAnchor)> {
        let mut order = Vec::new();
        for page in [true, false] {
            for (index, _) in self
                .chrome_layers
                .iter()
                .enumerate()
                .filter(|(_, entry)| entry.z == z)
            {
                for anchor in anchors
                    .iter()
                    .filter(|anchor| matches!(anchor, ChromeAnchor::Page(_)) == page)
                {
                    order.push((index, anchor.clone()));
                }
            }
        }
        order
    }

    /// The chrome anchors: one Page anchor per page (paged mode), followed by its
    /// Fragment anchors in document order; continuous frames have no Page. The
    /// paint of both bands and the press build them here — so a layer's
    /// painted rect and its hit rect are the same function of the same ctx.
    pub(super) fn chrome_ctxs(
        index: &DocLayoutIndex,
        revision: u64,
        frame: ChromeFrame<'_>,
    ) -> Vec<ChromeAnchor> {
        let mut out = match &frame {
            ChromeFrame::Continuous { .. } => Vec::new(),
            ChromeFrame::Paged { geom, page, .. } => vec![ChromeAnchor::Page(PageChromeCtx {
                page_index: *page,
                page_count: geom.pages.len(),
                card_rect: Rect::new(
                    0.0,
                    0.0,
                    geom.pages[*page].setup.page_width,
                    geom.pages[*page].setup.page_height,
                ),
                content_rect: geom.pages[*page].body_rect,
                setup: geom.pages[*page].setup.clone(),
            })],
        };
        let mut push = |block: BlockId,
                        rect: Rect<Local>,
                        page: Option<usize>,
                        fragment_index: usize,
                        fragment_count: usize,
                        content_rect: Rect<Local>,
                        table| {
            out.push(ChromeAnchor::Fragment(BlockOverlayCtx {
                table,
                block,
                rect,
                page,
                fragment_index,
                fragment_count,
                content_rect,
            }));
        };
        match frame {
            ChromeFrame::Continuous {
                tx,
                visible,
                wrap,
                viewport_h,
                cull,
            } => {
                // Each block is one fragment (page `None`); the local rect is the
                // block's content band mapped through the scroll offset — the
                // exact inverse of `block_rects`' content rect.
                let scroll_y = tx.scroll_y();
                let content_rect = Rect {
                    origin: Point::new(PAD, 0.0),
                    size: Size {
                        width: wrap,
                        height: viewport_h,
                    },
                };
                for entry in index.entries()[visible].iter() {
                    if let Some((top, bot)) = cull {
                        if entry.y + entry.height < top || entry.y > bot {
                            continue;
                        }
                    }
                    let (ctop, cbot) = tx.entry_content_band(entry);
                    let rect = Rect {
                        origin: Point::new(PAD, ctop - scroll_y),
                        size: Size {
                            width: wrap,
                            height: (cbot - ctop).max(0.0),
                        },
                    };
                    let table = PreparedTableFragment::capture(
                        entry,
                        None,
                        Point::new(rect.origin.x, rect.origin.y),
                        1.0,
                        content_rect,
                        index.window_direction(),
                        (revision, None, index.prepared_resource_fingerprint()),
                    );
                    push(entry.id, rect, None, 0, 1, content_rect, table);
                }
            }
            ChromeFrame::Paged { geom, page, frags } => {
                let content_local = geom.pages[page].body_rect;
                for slice in &geom.pages[page].slices {
                    let Some(rect) = geom.fragment_local_rect(slice) else {
                        continue;
                    };
                    let Some(entry) = index.entries().get(slice.block_index) else {
                        continue;
                    };
                    let mine = frags
                        .get(&slice.block_index)
                        .map(|v| v.as_slice())
                        .unwrap_or(&[]);
                    let fragment_count = mine.len().max(1);
                    let fragment_index = mine
                        .iter()
                        .position(|&(pg, c, fl)| {
                            pg == slice.page && c == slice.column && fl == slice.first_line
                        })
                        .unwrap_or(0);
                    let prepared = slice.entry(entry);
                    let table = PreparedTableFragment::capture(
                        prepared,
                        Some(slice.clone()),
                        Point::new(rect.origin.x, rect.origin.y),
                        geom.zoom,
                        content_local,
                        index.window_direction(),
                        (
                            revision,
                            Some(geom.prepared_generation),
                            index.prepared_resource_fingerprint(),
                        ),
                    );
                    push(
                        entry.id,
                        rect,
                        Some(page),
                        fragment_index,
                        fragment_count,
                        content_local,
                        table,
                    );
                }
            }
        }
        out
    }

    /// **Paint one band of the chrome list** over `ctxs`, in
    /// registration order: a layer once per fragment where its `rect` answers,
    /// clipped to that rect; a forwarded hook once per fragment, as before.
    pub(super) fn paint_chrome_band(
        &self,
        painter: &mut openapp_paint::LocalPaintScope<'_>,
        z: ChromeZ,
        ctxs: &[ChromeAnchor],
    ) {
        for (index, anchor) in self.chrome_band_order(z, ctxs) {
            let layer = &self.chrome_layers[index].layer;
            if let Some(rect) = layer.rect(&anchor) {
                painter.with_save(|p| {
                    p.clip_rect(rect);
                    layer.paint(p, &anchor, rect);
                });
            }
        }
    }

    /// Whether the chrome list paints anything in band `z`.
    pub(super) fn chrome_paints(&self, z: ChromeZ) -> bool {
        self.chrome_layers.iter().any(|e| e.z == z)
    }

    /// E2 — which of block `block`'s own row edges `pos` is within
    /// [`EDGE_SLOP`] of, or `None` (interior). Resolved against the
    /// block's PRIMARY fragment in the paged view (a paragraph split
    /// across pages classifies against its first fragment's frame — the
    /// affordance a reorder grip anchors to).
    fn block_edge_near(&self, block: usize, pos: Point<Committed>) -> Option<DocBlockEdge> {
        let bounds = self.layout_bounds.get()?;
        let tx = self.current_query_view(bounds)?;
        let index = self.index.borrow();
        let entry = tx.entry_at_point(&index, block, pos)?;
        let local = tx.entry_local_point(entry, pos);
        if local.y <= EDGE_SLOP {
            return Some(DocBlockEdge::Top);
        }
        if local.y >= entry.height - EDGE_SLOP {
            return Some(DocBlockEdge::Bottom);
        }
        None
    }

    /// E2 — classify what the pointer at window point `pos` is over. `None`
    /// outside the widget bounds / before the first paint / off every row.
    fn hover_target_at(&self, hit: &PointerHit) -> Option<DocHoverTarget> {
        if hit.region_target().is_some() {
            return None;
        }
        hit.request.as_ref().map(|request| request.target.clone())
    }

    /// E2 — re-classify at `pos` and publish into the attached
    /// [`DocHoverReporter`], WRITING only on an actual change (the
    /// rate-limit: subscribers re-run once per classification change, not
    /// per mouse-move). No-op without a reporter.
    pub(super) fn publish_hover(&self, hit: Option<&PointerHit>) {
        let Some(rep) = self.hover_reporter.as_ref() else {
            return;
        };
        let next = hit.and_then(|hit| self.hover_target_at(hit));
        // Publish key = the WHOLE value `(classification, pos)` (G60): a real
        // pointer move refreshes the live `pos` so an app re-tinting the
        // affordance UNDER the cursor never tracks a stale point, while an
        // UNCHANGED pointer (byte-identical value, incl. `pos`) still writes
        // nothing. `DocHoverTarget` is `PartialEq` over every field including
        // `pos`, so `Option`'s derived `PartialEq` is the whole dedupe: a
        // None↔Some transition always differs, a same-classification wiggle
        // differs only in `pos` (→ one write), a re-injected identical point
        // compares equal (→ no write). `publish_hover` runs once per processed
        // `MouseMove`, so this is at most one write per move. `Signal::set`
        // has no value-equality dedupe of its own, so the compare lives here.
        if rep.target.peek() != next {
            rep.target.set(next);
        }
    }

    /// Right-click: mount the context menu. With an E2 [`crate::WidgetContextMenu::context_menu`]
    /// policy installed, the policy owns the menu (its `None` = deliberate
    /// suppression); otherwise the family default (text rows + the
    /// correction rows when the click lands in a flagged word).
    pub(super) fn open_context_menu(
        &self,
        ctx: &mut EventCtx<'_>,
        pos: Point<Committed>,
        modifiers: Modifiers,
    ) -> EventResult {
        let regional = self.session.region_edit_active();
        let has_selection = if regional {
            self.session.has_selection()
        } else {
            self.selection().is_some()
        };
        let content_empty = {
            let m = self.model.borrow_untracked();
            if let openapp_text::DocAddress::Region { region, .. } =
                self.session.edit_state().selection.caret
            {
                m.region(region).is_some_and(|source| {
                    source.paragraphs().len() == 1 && source.paragraphs()[0].is_empty()
                })
            } else {
                m.block_count() == 1 && m.paragraph(0).is_empty()
            }
        };
        // Card `w5-192` — the one door: the request's target is what the
        // click hit. A pre-paint click that resolves to no block consumes the
        // right-click without consulting a policy (as before); with no policy
        // the default rows still open, and nothing reads the target there.
        // The Document menu target describes only BODY block indices. A native
        // Region uses the public Host target; its actions read the same
        // current addressed editor selection.
        let target = if regional {
            crate::MenuTarget::Host
        } else {
            match self.menu_target_at(pos) {
                Some(target) => crate::MenuTarget::Document(target),
                None if matches!(
                    self.context_menu_binding.choice(),
                    crate::editor::caret_edit::ContextMenuChoice::Custom(_)
                ) =>
                {
                    return EventResult::Handled;
                }
                None => crate::MenuTarget::Host,
            }
        };
        crate::correction_menu::text_menu(
            ctx,
            pos,
            modifiers,
            crate::correction_menu::TextMenuState {
                binding: &self.context_menu_binding,
                default: Some(self.context_menu.as_ref()),
                target,
                has_selection,
                content_empty,
                gate: &self.edit_gate,
                spelling: !regional && self.spell.enabled(),
                clipboard: crate::correction_menu::live_rich_ctx,
            },
            || self.spell_rows(pos),
        )
    }

    // ── Test-support shims (the sibling widgets' exact surface) ─────

    /// __test-support: drive ONE pass with an injected provider,
    /// SYNCHRONOUSLY — the spans are readable the instant this returns (no
    /// worker, no main-thread drain), so a witness never races the executor.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn run_spellcheck_pass_for_test<P>(&self, provider: P, locale: openapp_geo::Locale)
    where
        P: openapp_text::SpellCheckProvider + Send + Sync + 'static,
    {
        self.spell.scan_blocking(&provider, &locale);
    }

    /// __test-support: read the current squiggle-span set.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn squiggle_spans_for_test(&self) -> Vec<openapp_text::MisspelledSpan> {
        self.spell.spans()
    }

    /// **Test instrument.** Read and RESET the
    /// per-grapheme `caret_rect` call counter the AX text-run geometry loop in
    /// [`Self::accessibility_text`] maintains — the returned value is the number
    /// of `caret_rect` queries issued since the previous call (or process
    /// start). Process-global (thread-local), so a witness resets it, drives one
    /// keystroke's publish, and reads the count the publish incurred. Proves the
    /// geometry recomputation is scoped to the CHANGED region: a one-character
    /// edit in a 300-paragraph book issues roughly the same count as the same
    /// edit in a two-paragraph doc, not one that scales with block count.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn ax_caret_rect_calls_for_test() -> u64 {
        AX_CARET_RECT_CALLS.with(|c| c.replace(0))
    }

    /// **__test-support.** Seed the squiggle overlay directly with a set
    /// of flat-document-byte spans, bypassing the async spell-check worker (the
    /// `spellcheck` feature + main-thread drain). The squiggle `Signal` is
    /// feature-free (allocated eagerly like `version`) and the squiggle PAINT is
    /// feature-free, so this lets the paged squiggle-geometry witness run under
    /// the default gate. Mirrors the value a landed pass writes.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn set_squiggle_spans_for_test(&self, spans: Vec<openapp_text::MisspelledSpan>) {
        self.spell.set_spans(spans);
    }

    /// Raise a widget-local damage band over block `from`'s row (with
    /// half-gap overscan) — `to_bottom` extends to the viewport bottom
    /// (splits/merges/rewraps shift everything below). Unknown geometry
    /// (never painted, block not in the index) falls back to the honest
    /// mounted whole-widget repaint.
    pub(super) fn damage_block_band(&self, ctx: &mut EventCtx<'_>, from: usize, to_bottom: bool) {
        let Some(bounds) = self.layout_bounds.get() else {
            crate::editor::caret::repaint(&self.editor_repaint);
            return;
        };
        let index = self.index.borrow();
        let Some(entry) = index.entries().get(from) else {
            drop(index);
            ctx.damage_rect(Rect {
                origin: Point::new(0.0, 0.0),
                size: bounds.size,
            });
            return;
        };
        let tx = self.view_tx(bounds);
        let local_top = tx.entry_local_top(entry);
        let top = (local_top - 6.0).max(0.0);
        let bottom = if to_bottom {
            bounds.size.height
        } else {
            // `entry.height` is TEXT-space — scale it into the seam's
            // post-zoom band (zoom chip; `1.0` in continuous mode).
            (local_top + entry.height * tx.zoom() + 6.0).min(bounds.size.height)
        };
        drop(index);
        if bottom > top {
            ctx.damage_rect(Rect {
                origin: Point::new(0.0, top),
                size: Size {
                    width: bounds.size.width,
                    height: bottom - top,
                },
            });
        }
    }

    /// Seam-#4 damage tail for a SINGLE-block text edit at `block`:
    /// event-time relayout, then compare the block's height against
    /// `pre_height` — unchanged wrap keeps the narrow band, a rewrap
    /// (or unknown pre-state) shifts everything below and goes
    /// to-bottom.
    pub(super) fn damage_edit_tail(
        &self,
        ctx: &mut EventCtx<'_>,
        block: usize,
        pre_height: Option<f32>,
    ) {
        let Some(bounds) = self.layout_bounds.get() else {
            crate::editor::caret::repaint(&self.editor_repaint);
            return;
        };
        self.sync_layout(bounds.size.width);
        let post_height = self.index.borrow().entries().get(block).map(|e| e.height);
        let to_bottom = match (pre_height, post_height) {
            (Some(a), Some(b)) => (a - b).abs() > 0.5,
            _ => true,
        };
        self.damage_block_band(ctx, block, to_bottom);
    }

    /// The height block `block` currently occupies on screen (pre-edit
    /// index state), for the [`Self::damage_edit_tail`] comparison.
    pub(super) fn block_height(&self, block: usize) -> Option<f32> {
        self.index.borrow().entries().get(block).map(|e| e.height)
    }

    /// Recompute the widget-LOCAL caret bar rect into `caret_content_geometry`
    /// (the CaretView resolver's backing cell) from the CURRENT
    /// index/caret/scroll. Native Region geometry stays available off-paper for
    /// IME; paper paint and reveal admission are separate. Composition uses
    /// the same prepared caret query as painting and candidate-window placement.
    pub(super) fn published_caret_local_rect(&self) -> Option<Rect<Local>> {
        if self.presentation.get().is_paged()
            && self.page_layout.borrow().preparation_error().is_some()
        {
            return None;
        }
        self.caret_content_geometry.peek().map(|rect| Rect {
            origin: Point::new(rect.origin.x, rect.origin.y - self.scroll_offset_y()),
            size: rect.size,
        })
    }
    pub(super) fn refresh_caret_cache(&self) {
        self.handle().refresh_caret_cache();
    }

    /// Recompute the widget-LOCAL selection BOUNDING band into
    /// `last_selection_local`: full text width over the selection's
    /// block span (an over-approximation — it is a damage bound).
    pub(super) fn refresh_selection_cache(&self) {
        self.handle().refresh_selection_cache();
    }

    /// Resolve active body/cell endpoints before or after the real dispatch.
    pub(super) fn dispatch_text_selection(&self) -> Option<DispatchTextSelection> {
        let selection = self.session.edit_state().selection;
        let model = self.model.borrow_untracked();
        let position = |address| {
            let resolved = model.resolve_address(address)?;
            let (at, affinity) = match resolved {
                openapp_text::ResolvedDocAddress::Document { caret, affinity } => {
                    (DispatchTextPosition::Body(caret), affinity)
                }
                openapp_text::ResolvedDocAddress::Cell { caret, affinity } => {
                    (DispatchTextPosition::Cell(caret), affinity)
                }
                openapp_text::ResolvedDocAddress::Atomic { affinity, .. } => (
                    DispatchTextPosition::Body(resolved.body_boundary()?),
                    affinity,
                ),
                openapp_text::ResolvedDocAddress::Region {
                    region,
                    paragraph,
                    pos,
                    affinity,
                } => {
                    let block = model.region(region)?.paragraphs().get(paragraph)?.id();
                    (DispatchTextPosition::Region(region, block, pos), affinity)
                }
            };
            Some(Placed::new(at, affinity))
        };
        Some((
            position(selection.caret)?,
            selection.anchor.and_then(position).map(|anchor| anchor.at),
        ))
    }

    /// Apply RDA pointer-follow policy, then finish both text stories through
    /// the common editor channel. Geometry is refreshed before damage drains.
    pub(super) fn post_dispatch_damage(
        &self,
        ctx: &mut EventCtx<'_>,
        before: Option<DispatchTextSelection>,
        pressed: bool,
    ) {
        let (Some((pre_caret, pre_anchor)), Some((caret, anchor))) =
            (before, self.dispatch_text_selection())
        else {
            self.refresh_caret_cache();
            self.refresh_selection_cache();
            if let Some(bounds) = self.layout_bounds.get() {
                ctx.damage_rect(Rect {
                    origin: Point::new(0.0, 0.0),
                    size: bounds.size,
                });
            } else {
                crate::editor::caret::repaint(&self.editor_repaint);
            }
            return;
        };
        if caret != pre_caret {
            if pressed {
                self.pressed_caret.set(match caret.at {
                    DispatchTextPosition::Body(caret) => Some(caret),
                    DispatchTextPosition::Cell(_) | DispatchTextPosition::Region(..) => None,
                });
                self.caret_follow.set_if_changed(None);
            } else {
                self.publish_caret_band();
            }
        }
        crate::editor::caret::post_dispatch(ctx, pre_caret, pre_anchor, caret, anchor, || {
            self.refresh_caret_cache();
            self.refresh_selection_cache();
        });
    }

    pub(super) fn preedit_wrap_width(&self, width: f32) -> f32 {
        self.handle().preedit_wrap_width(width)
    }

    /// Temp-shape the caret block with the live preedit spliced in
    /// (underlined) at the caret. Returns the shaped paragraph + the
    /// caret byte WITHIN it (caret pos + composition cursor). The
    /// scratch engine keeps composition frames out of the version-keyed
    /// block cache.
    pub(super) fn preedit_shape(&self, wrap: f32) -> Option<(Rc<LaidOutParagraph>, usize)> {
        self.handle().preedit_shape(wrap)
    }
}
