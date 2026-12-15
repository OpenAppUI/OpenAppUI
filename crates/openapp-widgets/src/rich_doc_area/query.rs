// Existing RichDocArea query implementation.
use super::*;

/// Scroll-free, post-zoom page metrics. Slot lookup and nearest-page lookup
/// are distinct policies; both read this one page stack.
#[derive(Clone)]
pub(super) struct PagedStack {
    tops: Rc<[f32]>,
    heights: Rc<[f32]>,
    inset: f32,
    n: usize,
}
impl PagedStack {
    #[cfg(test)]
    fn new(page_h: f32, gap: f32, inset: f32, n: usize) -> Self {
        Self::from_heights(std::iter::repeat_n(page_h, n), gap, inset)
    }
    fn from_heights(heights: impl IntoIterator<Item = f32>, gap: f32, inset: f32) -> Self {
        let heights: Vec<_> = heights.into_iter().collect();
        let mut top = inset;
        let tops = heights
            .iter()
            .map(|height| {
                let here = top;
                top += *height + gap;
                here
            })
            .collect::<Vec<_>>();
        Self {
            n: heights.len(),
            tops: tops.into(),
            heights: heights.into(),
            inset,
        }
    }
    pub(super) fn card_top(&self, page: usize) -> f32 {
        self.tops.get(page).copied().unwrap_or(self.inset)
    }
    pub(super) fn extent(&self) -> f32 {
        self.tops
            .last()
            .zip(self.heights.last())
            .map_or(2.0 * self.inset, |(top, height)| top + height + self.inset)
    }
    fn page_at(&self, y: f32) -> Option<usize> {
        if self.n == 0 {
            return None;
        }
        Some(if !y.is_finite() {
            0
        } else {
            self.tops
                .partition_point(|top| *top <= y)
                .saturating_sub(1)
                .min(self.n - 1)
        })
    }
    fn nearest(&self, y: f32) -> Option<usize> {
        let slot = self.page_at(y)?;
        if !y.is_finite() {
            return Some(0);
        }
        (slot.saturating_sub(1)..=slot.saturating_add(1).min(self.n - 1)).min_by(|&a, &b| {
            let distance = |page: usize| {
                let top = self.card_top(page);
                if y < top {
                    top - y
                } else {
                    (y - top - self.heights[page]).max(0.0)
                }
            };
            distance(a).total_cmp(&distance(b)).then_with(|| a.cmp(&b))
        })
    }
    fn pages_in(&self, top: f32, bottom: f32) -> Option<(usize, usize)> {
        let mut pages = (0..self.n).filter(|&page| {
            self.card_top(page) < bottom && self.card_top(page) + self.heights[page] > top
        });
        let first = pages.next()?;
        Some((first, pages.next_back().unwrap_or(first)))
    }
    pub(super) fn touches(&self, page: usize, top: f32, bottom: f32) -> bool {
        self.heights.get(page).is_some_and(|height| {
            !(self.card_top(page) + height < top || self.card_top(page) > bottom)
        })
    }
}

/// A paged-mode receipt, with actual optional allocation. It owns no layout,
/// selection or cache; the existing DocQueryCore remains the query engine.
struct Paged {
    bounds: Option<Rect<Committed>>,
}

impl PagedSlice {
    pub(super) fn entry<'a>(&'a self, fallback: &'a BlockLayout) -> &'a BlockLayout {
        self.prepared.as_deref().unwrap_or(fallback)
    }
    pub(super) fn owns_caret(
        &self,
        shape: &LaidOutParagraph,
        pos: BytePos,
        affinity: openapp_text::Affinity,
    ) -> bool {
        openapp_text::doc_page_layout::native_caret_line_in_window(
            shape,
            self.first_line,
            self.line_count,
            pos.0,
            affinity,
        )
        .is_some()
    }
    /// Paragraph-local top of this fragment's first actual visual line.
    pub(super) fn text_top(&self, shaped: &LaidOutParagraph) -> f32 {
        if self.line_count == 0 {
            0.0
        } else {
            shaped.line_box(self.first_line).0
        }
    }

    pub(super) fn project_text_rect<S: Copy>(
        &self,
        column: Point<S>,
        indent: f32,
        shaped: &LaidOutParagraph,
        rect: Rect<Local>,
        zoom: f32,
    ) -> Rect<S> {
        Rect {
            origin: Point::new(
                column.x + (indent + rect.origin.x) * zoom,
                column.y + self.col_top + (rect.origin.y - self.text_top(shaped)) * zoom,
            ),
            size: Size {
                width: rect.size.width * zoom,
                height: rect.size.height * zoom,
            },
        }
    }
}

impl<S: Copy> PagedGeometry<S> {
    /// One prepared page rectangle for paint, picking and reveal admission.
    pub(super) fn paper_rect(&self, page: usize) -> Option<Rect<S>> {
        let view = self.pages.get(page)?;
        Some(Rect::new(
            view.card_left,
            self.card_top_window(page),
            view.setup.page_width,
            view.setup.page_height,
        ))
    }

    /// Project an actual unscaled paper-local native receipt into this view.
    /// Post-zoom body/column receipts must not be passed through this again.
    pub(super) fn native_page_rect_to_view(
        &self,
        page: usize,
        rect: Rect<Local>,
    ) -> Option<Rect<S>> {
        let prepared = self.pages.get(page)?;
        Some(Rect::new(
            prepared.card_left + rect.origin.x * self.zoom,
            self.card_top_window(page) + rect.origin.y * self.zoom,
            rect.size.width * self.zoom,
            rect.size.height * self.zoom,
        ))
    }

    /// The page's window-space top for page `p` (scroll-shifted).
    pub(super) fn card_top_window(&self, p: usize) -> f32 {
        self.bounds.origin.y + self.stack.card_top(p) - self.scroll_y
    }

    /// Nearest page for a window y, with the same earlier-page tie as hits.
    pub(super) fn nearest_page_at_window_y(&self, y: f32) -> Option<usize> {
        self.stack.nearest(y - self.bounds.origin.y + self.scroll_y)
    }

    /// The page whose CANVAS contains window point `pos`, with the point
    /// mapped into that page's LOCAL space — the space the paged
    /// [`BlockOverlayCtx`] / [`PageChromeCtx`] hooks paint in. `None` for a
    /// point in the workspace band / an inter-page gap. Press-time only (the
    /// [`DocDragRequest::page_pos`] resolver), so the linear page walk is fine.
    pub(super) fn page_at_window(&self, pos: Point<S>) -> Option<(usize, Point<Local>)> {
        (0..self.pages.len()).find_map(|p| {
            let left = self.pages[p].card_left;
            let top = self.card_top_window(p);
            let inside = pos.x >= left
                && pos.x < left + self.pages[p].setup.page_width
                && pos.y >= top
                && pos.y < top + self.pages[p].setup.page_height;
            inside.then_some((p, Point::new(pos.x - left, pos.y - top)))
        })
    }

    /// The window-space origin of column `col`'s content top on page `p`
    /// (page left/top + the page-local column rect origin). `None` for an
    /// out-of-range column.
    #[cfg(test)]
    pub(super) fn column_rect(&self, page: usize, column: u32) -> Option<Rect<Local>> {
        self.pages.get(page)?.columns.get(column as usize).copied()
    }
    #[cfg(test)]
    pub(super) fn column_window_origin(&self, p: usize, col: u32) -> Option<Point<S>> {
        let col_rect = self.column_rect(p, col)?;
        Some(Point::new(
            self.pages[p].card_left + col_rect.origin.x,
            self.card_top_window(p) + col_rect.origin.y,
        ))
    }

    pub(super) fn slice_window_origin(&self, slice: &PagedSlice) -> Option<Point<S>> {
        let page = self.pages.get(slice.page)?;
        Some(Point::new(
            page.card_left + slice.column_rect.origin.x,
            self.card_top_window(slice.page) + slice.column_rect.origin.y,
        ))
    }
    /// Window-space text origin (line-0 anchor) of a block's PRIMARY fragment
    /// — the block-keyed seam anchor. `indent` is the block's text indent.
    fn primary_window_origin(&self, block: BlockId, indent: f32) -> Option<Point<S>> {
        let s = self.primary.get(&block)?;
        let col = self.slice_window_origin(s)?;
        Some(Point::new(
            // `indent` is TEXT-space (a raw index length) crossing into the
            // post-zoom view — scale it; `col_top` is already scaled.
            col.x + indent * self.zoom,
            col.y + s.col_top,
        ))
    }

    /// Locate an original row without scanning all document pages for every cell.
    /// Page/slice order is original block order, then increasing assigned rows.
    pub(super) fn table_fragment_for_row(
        &self,
        entry: &BlockLayout,
        row: usize,
    ) -> Option<&PagedSlice> {
        let primary = self.primary.get(&entry.id)?;
        let precedes = |slice: &PagedSlice| {
            slice.block_index < primary.block_index
                || (slice.block_index == primary.block_index
                    && slice
                        .table_rows
                        .as_ref()
                        .is_some_and(|range| range.end <= row))
        };
        let pages = self.pages.get(primary.page..)?;
        let page =
            pages.get(pages.partition_point(|page| page.slices.last().is_some_and(&precedes)))?;
        let slice = page.slices.get(page.slices.partition_point(precedes))?;
        (slice.block_index == primary.block_index
            && slice
                .table_rows
                .as_ref()
                .is_some_and(|range| range.contains(&row)))
        .then_some(slice)
    }

    /// An atomic table target must occupy this physical fragment/column band.
    pub(super) fn table_fragment_contains(&self, slice: &PagedSlice, point: Point<S>) -> bool {
        let Some(origin) = self.slice_window_origin(slice) else {
            return false;
        };
        let Some(column) = Some(slice.column_rect) else {
            return false;
        };
        let rect = Rect::<S>::new(
            origin.x,
            origin.y + slice.col_top,
            column.size.width,
            slice.height,
        );
        let rect = slice.prepared.as_deref().map_or(rect, |entry| {
            super::content::table_fragment_clip(
                rect,
                slice.native_setup.clone(),
                slice.column,
                self.zoom,
                entry,
            )
        });
        point.x >= rect.origin.x
            && point.x <= rect.origin.x + rect.size.width
            && point.y >= rect.origin.y
            && point.y <= rect.origin.y + rect.size.height
    }

    /// The scroll-axis content band `(top, bottom)` of a block's primary
    /// fragment — the space the scroll-to-caret / find-scroll targets clamp in.
    fn primary_content_band(&self, block: BlockId) -> Option<(f32, f32)> {
        let s = self.primary.get(&block)?;
        let col_rect = Some(s.column_rect)?;
        let top = self.pages[s.page].card_content_top + col_rect.origin.y + s.col_top;
        Some((top, top + s.height))
    }

    /// Every placed fragment of `block_index`, in document order
    /// (page ascending, then the column-major push order within a page). Empty
    /// for an unplaced block. Unlike [`Self::primary`] (which anchors the
    /// block-keyed seam at the FIRST fragment) this reaches the tail fragments a
    /// split paragraph places on later columns / pages — the caret can sit on
    /// any of them.
    pub(super) fn fragments_of(
        &self,
        block_index: usize,
    ) -> impl Iterator<Item = &PagedSlice> + '_ {
        self.pages
            .iter()
            .flat_map(|p| p.slices.iter())
            .filter(move |s| s.block_index == block_index)
    }

    /// The CONTENT-space (scroll-axis) top of `s`'s column band —
    /// the page top + the page-local column-rect top + the fragment's
    /// gap-charged column top. The per-fragment analogue of
    /// [`Self::primary_content_band`]'s top. `None` for an out-of-range column.
    fn fragment_col_content_top(&self, s: &PagedSlice) -> Option<f32> {
        let col_rect = Some(s.column_rect)?;
        Some(self.pages[s.page].card_content_top + col_rect.origin.y + s.col_top)
    }

    /// **The PAGE-LOCAL rect of one fragment**: the column band the
    /// fragment occupies, origin the page's top-left `(0, 0)` (the same
    /// "paint from ZERO" frame the page chrome hooks receive). `x` / `width` span
    /// the WHOLE column (the page-local [`PageSetup::column_rect`], not the text
    /// indent — a diff wash / gutter bar / selection outline wants the column
    /// band); `y` is the fragment's gap-charged column top, `height` the
    /// fragment height. `None` for an out-of-range column.
    ///
    /// This is the ONE fragment-rect SSOT: the chrome layers'
    /// [`BlockOverlayCtx`] ([`RichDocArea::chrome_layer`]) carries this local rect, and [`Self::fragment_content_rect`] (hence
    /// [`RichDocAreaHandle::block_rects`]) derives the content-space rect from it by
    /// the page's placement, so the two can never drift.
    pub(super) fn fragment_local_rect(&self, s: &PagedSlice) -> Option<Rect<Local>> {
        let col_rect = Some(s.column_rect)?;
        Some(Rect {
            origin: Point::new(col_rect.origin.x, col_rect.origin.y + s.col_top),
            size: Size {
                width: col_rect.size.width,
                height: s.height,
            },
        })
    }

    /// **The CONTENT-space rect of one fragment** (the
    /// [`RichDocAreaHandle::page_rect`] / [`ScrollController`] `offset` space:
    /// widget-local x, content-space y), derived from the page-local
    /// [`Self::fragment_local_rect`] by the page's placement — i.e.
    /// `page_rect(page).origin + fragment_local_rect`. `None` for an
    /// out-of-range column.
    fn fragment_content_rect(&self, s: &PagedSlice) -> Option<Rect<Content>> {
        let local = self.fragment_local_rect(s)?;
        Some(Rect {
            origin: Point::new(
                self.pages[s.page].card_left - self.bounds.origin.x
                    + self.scroll_x
                    + local.origin.x,
                self.pages[s.page].card_content_top + local.origin.y,
            ),
            size: local.size,
        })
    }

    /// **Page-aware caret geometry.** The caret's WINDOW rect + its
    /// CONTENT-space scroll band, resolved onto the page/column of the fragment
    /// that actually holds the caret's visual line (a split paragraph places one
    /// fragment per column/page, so the block-keyed primary anchor is NOT enough
    /// — the caret can be on the page-2 tail).
    ///
    /// `doc_rect` is the caret bar in DOCUMENT space (x already indent-shifted,
    /// `y == its visual line's paragraph-local top + entry.y`, size the bar);
    /// `shaped` is that block's laid-out paragraph (the committed shape, or the
    /// temp preedit shape) whose line boxes place the fragment's first line.
    /// `None` when the block has no placed fragment (a pagination desync — the
    /// caller falls back to the linear map).
    pub(super) fn caret_window_and_band(
        &self,
        block_index: usize,
        entry: &BlockLayout,
        doc_rect: Rect<Content>,
        pos: BytePos,
        affinity: openapp_text::Affinity,
    ) -> Option<(Rect<S>, (f32, f32))> {
        for slice in self.fragments_of(block_index) {
            let actual = slice.entry(entry);
            let shape = actual.shaped()?.as_ref();
            if !slice.owns_caret(shape, pos, affinity) {
                continue;
            }
            let native = shape.caret_rect_at(pos, affinity);
            let (top, height) = shape
                .line_box_for_byte_at(pos, affinity)
                .unwrap_or((native.origin.y, native.size.height));
            let column = self.slice_window_origin(slice)?;
            let content_top =
                self.fragment_col_content_top(slice)? + (top - slice.text_top(shape)) * self.zoom;
            let rect = slice.project_text_rect(
                column,
                actual.indent,
                shape,
                Rect::new(native.origin.x, top, doc_rect.size.width, height),
                self.zoom,
            );
            return Some((rect, (content_top, content_top + height * self.zoom)));
        }
        None
    }

    /// Resolve a WINDOW point to `(page, column, column-local y, &fragment)`.
    /// A point in an inter-page gap resolves to the NEAREST page edge; a point
    /// off a column / in an inter-fragment gap resolves to the nearest
    /// fragment in that column (clamped) — the paged view is total over the
    /// widget's bounds, never `None` while any page exists.
    pub(super) fn resolve(&self, pos: Point<S>) -> Option<(usize, u32, f32, &PagedSlice)> {
        let page = self.nearest_page_at_window_y(pos.y)?;
        let distance = |slice: &PagedSlice| -> (f32, f32, f32) {
            let rect = slice.column_rect;
            let left = self.pages[slice.page].card_left + rect.origin.x;
            let band = Rect::<S>::new(
                left,
                self.card_top_window(slice.page) + rect.origin.y + slice.col_top,
                rect.size.width,
                slice.height,
            );
            let band = slice.prepared.as_deref().map_or(band, |entry| {
                super::content::table_fragment_clip(
                    band,
                    slice.native_setup.clone(),
                    slice.column,
                    self.zoom,
                    entry,
                )
            });
            let dx = if pos.x < band.origin.x {
                band.origin.x - pos.x
            } else {
                (pos.x - band.origin.x - band.size.width).max(0.0)
            };
            let local = pos.y - self.card_top_window(slice.page) - rect.origin.y;
            let dy = if local < slice.col_top {
                slice.col_top - local
            } else {
                (local - slice.col_top - slice.height).max(0.0)
            };
            (dx, dy, local)
        };
        let selected = self.pages[page]
            .slices
            .iter()
            .min_by(|a, b| {
                let (adx, ady, _) = distance(a);
                let (bdx, bdy, _) = distance(b);
                adx.total_cmp(&bdx).then_with(|| ady.total_cmp(&bdy))
            })
            .or_else(|| {
                self.pages
                    .iter()
                    .flat_map(|page| page.slices.iter())
                    .min_by(|a, b| {
                        let (_, ady, _) = distance(a);
                        let (_, bdy, _) = distance(b);
                        ady.total_cmp(&bdy)
                    })
            })?;
        let (_, _, local) = distance(selected);
        Some((selected.page, selected.column, local, selected))
    }
}

impl<S: Copy> DocViewTransform<S> {
    pub(super) fn new(bounds: Rect<S>, scroll_y: f32) -> Self {
        DocViewTransform::Continuous { bounds, scroll_y }
    }

    /// The widget's window rect (both arms carry one).
    pub(super) fn bounds(&self) -> Rect<S> {
        match self {
            DocViewTransform::Continuous { bounds, .. } => *bounds,
            DocViewTransform::Paged(g) => g.bounds,
        }
    }

    /// The settled scroll offset (both arms carry one).
    pub(super) fn scroll_x(&self) -> f32 {
        match self {
            DocViewTransform::Continuous { .. } => 0.0,
            DocViewTransform::Paged(g) => g.scroll_x,
        }
    }

    pub(super) fn scroll_y(&self) -> f32 {
        match self {
            DocViewTransform::Continuous { scroll_y, .. } => *scroll_y,
            DocViewTransform::Paged(g) => g.scroll_y,
        }
    }

    /// **Zoom chip.** The view-scale factor this transform applies — `1.0` in
    /// the continuous arm (which never scales), the resolved paged factor
    /// otherwise. The multiplier every consumer applies when it adds a raw
    /// TEXT-space length (`entry.height`, a caret-rect x, a line-box top) to
    /// one of this seam's POST-zoom outputs.
    pub(super) fn zoom(&self) -> f32 {
        match self {
            DocViewTransform::Continuous { .. } => 1.0,
            DocViewTransform::Paged(g) => g.zoom,
        }
    }

    // ── window → content ────────────────────────────────────────────────

    /// A WINDOW-space y mapped to CONTINUOUS content space (0 = top of the
    /// document). The scalar backbone of the continuous window→doc hit-tests
    /// and the continuous paint's damage-band inverse. Paged hit-tests route
    /// through [`Self::hit`] / [`Self::block_at`] instead (page-piecewise), so
    /// this stays the linear map in both arms (harmless where unused).
    pub(super) fn content_y_at_window_y(&self, window_y: f32) -> f32 {
        continuous_view_insets()
            .outer_to_content(Point::<View>::new(0.0, window_y - self.bounds().origin.y))
            .y
            + self.scroll_y()
    }

    /// Resolve a WINDOW point to `(block index, block-local point)` — the raw,
    /// UNCLAMPED local offset from the block's text origin. `None` when no
    /// block covers the point. Callers clamp / guard per their own contract
    /// (caret clamps into the row; the cell grid rejects negatives).
    pub(super) fn prepared_entry_at<'a>(
        &'a self,
        entry: &'a BlockLayout,
        pos: Point<S>,
    ) -> &'a BlockLayout {
        if let Self::Paged(geometry) = self
            && let Some((_, _, _, slice)) = geometry.resolve(pos)
            && geometry
                .primary
                .get(&entry.id)
                .is_some_and(|primary| primary.block_index == slice.block_index)
        {
            return slice.entry(entry);
        }
        entry
    }
    pub(super) fn entry_at_point<'a>(
        &'a self,
        index: &'a DocLayoutIndex,
        block: usize,
        pos: Point<S>,
    ) -> Option<&'a BlockLayout> {
        Some(self.prepared_entry_at(index.entries().get(block)?, pos))
    }
    pub(super) fn hit(
        &self,
        index: &DocLayoutIndex,
        pos: Point<S>,
    ) -> Option<(usize, Point<Local>)> {
        match self {
            DocViewTransform::Continuous { .. } => {
                let content_y = self.content_y_at_window_y(pos.y);
                let block = index.block_at_y(content_y)?;
                let entry = index.entries().get(block)?;
                Some((block, self.entry_local_point(entry, pos)))
            }
            DocViewTransform::Paged(g) => {
                let (_, _, col_local_y, slice) = g.resolve(pos)?;
                let bi = slice.block_index;
                let col_origin = g.slice_window_origin(slice)?;
                let entry = slice.entry(index.entries().get(bi)?);
                if slice.table_rows.is_some() {
                    return g
                        .table_fragment_contains(slice, pos)
                        .then(|| (bi, self.entry_local_point(entry, pos)));
                }
                if slice.line_count == 0 {
                    // Atomic / weightless fragment: no line structure — the
                    // block-local point is the text origin (caller resolves
                    // atomic blocks to the block-start caret).
                    return Some((bi, Point::new(0.0, 0.0)));
                }
                // Paragraph fragment: map the column-local y back to a
                // PARAGRAPH-local y by adding the first-line top of THIS
                // fragment (so a click on the fragment's Nth visual line hits
                // the paragraph's true line N).
                let line_top = entry.shaped().map(|s| slice.text_top(s)).unwrap_or(0.0);
                // The fragment-relative offsets are POST-zoom view px; the
                // paragraph consumes TEXT-space — divide through the factor
                // before composing with the text-space line top / indent.
                let z = g.zoom;
                let local = Point::new(
                    (pos.x - col_origin.x) / z - entry.indent,
                    (col_local_y - slice.col_top) / z + line_top,
                );
                Some((bi, local))
            }
        }
    }

    /// The block whose row covers WINDOW point `pos` (no local point) — the
    /// pointer/object hit entry that needs only the block.
    pub(super) fn block_at(&self, index: &DocLayoutIndex, pos: Point<S>) -> Option<usize> {
        match self {
            DocViewTransform::Continuous { .. } => {
                index.block_at_y(self.content_y_at_window_y(pos.y))
            }
            DocViewTransform::Paged(g) => g.resolve(pos).and_then(|(_, _, _, slice)| {
                (slice.table_rows.is_none() || g.table_fragment_contains(slice, pos))
                    .then_some(slice.block_index)
            }),
        }
    }

    /// The raw, UNCLAMPED block-local point of WINDOW `pos` within an
    /// ALREADY-known block `entry` (text-origin relative). `cell_addr_in_block`
    /// pre-resolves the block, so this uses the block-keyed origin in both arms.
    pub(super) fn entry_local_point(&self, entry: &BlockLayout, pos: Point<S>) -> Point<Local> {
        match self {
            DocViewTransform::Continuous { .. } => {
                let local = continuous_view_insets().outer_to_content(self.window_to_view(pos));
                Point::new(local.x - entry.indent, local.y + self.scroll_y() - entry.y)
            }
            DocViewTransform::Paged(g) => {
                // Actual continuation cells invert their physical row fragment,
                // adding its original source top once after removing view zoom.
                if let Some((_, _, _, slice)) = g.resolve(pos) {
                    if slice.table_rows.is_some()
                        && g.primary
                            .get(&entry.id)
                            .is_some_and(|primary| primary.block_index == slice.block_index)
                    {
                        if let Some(origin) = g.slice_window_origin(slice) {
                            let y = (pos.y - origin.y - slice.col_top) / g.zoom;
                            if let Some(section) = slice.table_section_at(entry, y) {
                                return Point::new(
                                    (pos.x - origin.x) / g.zoom - entry.indent,
                                    section.original_y(y),
                                );
                            }
                        }
                    }
                }
                // Non-table and off-entry raw drag points retain the existing
                // primary-anchor fallback; real continuation hits never use it.
                let origin = self.entry_window_origin(entry);
                Point::new((pos.x - origin.x) / g.zoom, (pos.y - origin.y) / g.zoom)
            }
        }
    }

    // ── content / doc → window & widget-local ───────────────────────────

    /// WINDOW-absolute pos of a CONTINUOUS content-space point `p`. Places the
    /// continuous caret bar + paint-walk base (paged paint uses per-fragment
    /// origins, not this). Linear in both arms.
    pub(super) fn content_to_window(&self, p: Point<Content>) -> Point<S> {
        let origin = continuous_view_insets().content_to_outer(self.bounds().origin);
        Point::new(origin.x + p.x, origin.y + p.y - self.scroll_y())
    }

    /// WIDGET-local pos of a CONTINUOUS content-space point `p`. Linear in both
    /// arms (the continuous caret-cache mapping).
    pub(super) fn content_to_local(&self, p: Point<Content>) -> Point<Local> {
        let local = continuous_view_insets().content_to_outer(p);
        Point::new(local.x, local.y - self.scroll_y())
    }

    /// WINDOW-absolute text-origin (top-left of the block's text) of `entry` —
    /// the hit-test / embed / inline-object / resize-handle sites' base. Paged:
    /// the block's PRIMARY-fragment origin (falls back to the linear map for a
    /// not-yet-placed block, e.g. a break, which the paged paint never queries).
    pub(super) fn entry_window_origin(&self, entry: &BlockLayout) -> Point<S> {
        match self {
            DocViewTransform::Continuous { .. } => {
                self.content_to_window(Point::new(entry.indent, entry.y))
            }
            DocViewTransform::Paged(g) => g
                .primary_window_origin(entry.id, entry.indent)
                .unwrap_or_else(|| self.content_to_window(Point::new(entry.indent, entry.y))),
        }
    }

    /// WIDGET-local text-origin of `entry` — the table-cell / a11y-run base.
    pub(super) fn entry_local_origin(&self, entry: &BlockLayout) -> Point<Local> {
        match self {
            DocViewTransform::Continuous { .. } => {
                self.content_to_local(Point::new(entry.indent, entry.y))
            }
            DocViewTransform::Paged(_) => {
                self.entry_rect_to_local(entry, Rect::new(0.0, 0.0, 0.0, 0.0))
                    .origin
            }
        }
    }

    /// Original table row rectangles project through their actual fragment.
    /// Other atomics retain primary placement; callers supply source coordinates.
    pub(super) fn entry_rect_to_view(&self, entry: &BlockLayout, rect: Rect<Local>) -> Rect<S> {
        if let (Self::Paged(geometry), BlockLayoutKind::Table(rows)) = (self, &entry.kind) {
            let row = rows
                .partition_point(|row| row.top + row.height <= rect.origin.y)
                .min(rows.len().saturating_sub(1));
            if let Some((slice, section)) = geometry.table_projection_for_row(entry, row) {
                if let Some(column) = geometry.slice_window_origin(slice) {
                    return section.project(
                        column,
                        slice.col_top,
                        entry.indent,
                        rect,
                        geometry.zoom,
                    );
                }
            }
        }
        let origin = self.entry_window_origin(entry);
        let zoom = self.zoom();
        Rect {
            origin: Point::new(
                origin.x + rect.origin.x * zoom,
                origin.y + rect.origin.y * zoom,
            ),
            size: Size {
                width: rect.size.width * zoom,
                height: rect.size.height * zoom,
            },
        }
    }

    pub(super) fn entry_rect_to_local(
        &self,
        entry: &BlockLayout,
        rect: Rect<Local>,
    ) -> Rect<Local> {
        let rect = self.entry_rect_to_view(entry, rect);
        Rect {
            origin: Point::new(
                rect.origin.x - self.bounds().origin.x,
                rect.origin.y - self.bounds().origin.y,
            ),
            size: rect.size,
        }
    }

    /// Project paragraph-local rectangles through their actual page fragments.
    /// The same line shift drives caret placement, inverse hits and painting.
    pub(super) fn text_rects_to_view(
        &self,
        block: usize,
        entry: &BlockLayout,
        shaped: &LaidOutParagraph,
        rects: &[Rect<Local>],
    ) -> Vec<Rect<S>> {
        match self {
            Self::Continuous { .. } => rects
                .iter()
                .map(|&rect| self.entry_rect_to_view(entry, rect))
                .collect(),
            Self::Paged(geometry) => {
                let mut projected = Vec::new();
                for fragment in geometry.fragments_of(block) {
                    if fragment
                        .entry(entry)
                        .shaped()
                        .is_none_or(|actual| !std::ptr::eq(actual.as_ref(), shaped))
                    {
                        continue;
                    }
                    let Some(column) = geometry.slice_window_origin(fragment) else {
                        continue;
                    };
                    let Some(column_rect) = Some(fragment.column_rect) else {
                        continue;
                    };
                    let clip = Rect::new(
                        column.x,
                        column.y + fragment.col_top,
                        column_rect.size.width,
                        fragment.height,
                    );
                    for &rect in rects {
                        let placed = fragment.project_text_rect(
                            column,
                            entry.indent,
                            shaped,
                            rect,
                            geometry.zoom,
                        );
                        if let Some(rect) = placed.intersection(clip) {
                            projected.push(rect);
                        }
                    }
                }
                projected
            }
        }
    }

    /// Source-addressed damage/selection reads each destination's native shape.
    pub(super) fn text_range_to_view(
        &self,
        block: usize,
        entry: &BlockLayout,
        range: std::ops::Range<usize>,
        full_row: bool,
    ) -> Vec<Rect<S>> {
        match self {
            Self::Continuous { .. } => entry.shaped().map_or_else(Vec::new, |shape| {
                let rects = shape
                    .selection_rects(range)
                    .into_iter()
                    .map(|rect| {
                        if full_row {
                            Rect::new(
                                0.0,
                                rect.origin.y,
                                shape.intrinsic_size().width,
                                rect.size.height,
                            )
                        } else {
                            rect
                        }
                    })
                    .collect::<Vec<_>>();
                self.text_rects_to_view(block, entry, shape, &rects)
            }),
            Self::Paged(geometry) => geometry
                .fragments_of(block)
                .flat_map(|slice| {
                    let Some(column) = geometry.slice_window_origin(slice) else {
                        return Vec::new();
                    };
                    let actual = slice.entry(entry);
                    let Some(shape) = actual.shaped() else {
                        return Vec::new();
                    };
                    let end = slice
                        .first_line
                        .saturating_add(slice.line_count)
                        .min(shape.line_count());
                    if end <= slice.first_line {
                        return Vec::new();
                    }
                    let start = range.start.max(shape.line_range(slice.first_line).start);
                    let end = range.end.min(shape.line_range(end - 1).end);
                    if start >= end {
                        return Vec::new();
                    }
                    let clip = Rect::new(
                        column.x,
                        column.y + slice.col_top,
                        slice.column_rect.size.width,
                        slice.height,
                    );
                    shape
                        .selection_rects(start..end)
                        .into_iter()
                        .filter_map(|rect| {
                            let rect = if full_row {
                                Rect::new(
                                    -actual.indent,
                                    rect.origin.y,
                                    slice.column_rect.size.width / geometry.zoom,
                                    rect.size.height,
                                )
                            } else {
                                rect
                            };
                            slice
                                .project_text_rect(
                                    column,
                                    actual.indent,
                                    shape,
                                    rect,
                                    geometry.zoom,
                                )
                                .intersection(clip)
                        })
                        .collect::<Vec<_>>()
                })
                .collect(),
        }
    }

    #[cfg(test)]
    pub(super) fn text_rects_to_local(
        &self,
        block: usize,
        entry: &BlockLayout,
        shaped: &LaidOutParagraph,
        rects: &[Rect<Local>],
    ) -> Vec<Rect<Local>> {
        // Resolve continuous damage directly in the local frame, preserving
        // its established arithmetic under a translated ancestor.
        if matches!(self, Self::Continuous { .. }) {
            return DocViewTransform::<Local>::widget_local(self.scroll_y())
                .text_rects_to_view(block, entry, shaped, rects);
        }
        self.text_rects_to_view(block, entry, shaped, rects)
            .into_iter()
            .map(|rect| Rect {
                origin: Point::new(
                    rect.origin.x - self.bounds().origin.x,
                    rect.origin.y - self.bounds().origin.y,
                ),
                size: rect.size,
            })
            .collect()
    }

    /// WIDGET-local y of `entry`'s row TOP — the scalar the damage bands,
    /// selection cache, and a11y run bounds share.
    pub(super) fn entry_local_top(&self, entry: &BlockLayout) -> f32 {
        match self {
            DocViewTransform::Continuous { .. } => {
                self.content_to_local(Point::new(0.0, entry.y)).y
            }
            DocViewTransform::Paged(_) => self.entry_local_origin(entry).y,
        }
    }

    /// The block's SCROLL-AXIS vertical band `(top, bottom)` — the space
    /// scroll-to-caret / scroll-match-into-view clamp the scroll target in.
    /// Continuous: `PAD + entry.y`. Paged: the primary fragment's page /
    /// column-resolved band.
    pub(super) fn entry_content_band(&self, entry: &BlockLayout) -> (f32, f32) {
        match self {
            DocViewTransform::Continuous { .. } => (
                self.content_scroll_top(entry.y),
                self.content_scroll_top(entry.y + entry.height),
            ),
            DocViewTransform::Paged(g) => g.primary_content_band(entry.id).unwrap_or_else(|| {
                (
                    self.content_scroll_top(entry.y),
                    self.content_scroll_top(entry.y + entry.height),
                )
            }),
        }
    }

    /// A CONTINUOUS content-space y mapped onto the scroll axis (`PAD +
    /// content_y`). Linear in both arms.
    fn content_scroll_top(&self, content_y: f32) -> f32 {
        continuous_view_insets()
            .content_to_outer(Point::<Content>::new(0.0, content_y))
            .y
    }

    /// **Page-aware caret geometry.** The caret's WINDOW rect + its
    /// CONTENT-space scroll band, resolved through the CURRENT presentation.
    /// `doc_rect` is the caret bar in DOCUMENT space (from `caret_doc_rect`),
    /// `block_index` its block's absolute entry index. Paged line boxes come
    /// from the same accepted actual fragment, including current composition.
    ///
    /// Continuous: the linear `content_to_window` / `content_scroll_top` — the
    /// plain caret math. Paged: the fragment holding the caret's
    /// visual line (a caret past page 1 lands on the correct page / column /
    /// line, not the continuous axis). A caret whose block has no placed
    /// fragment falls back to the linear map (mirroring
    /// [`Self::entry_content_band`]'s unplaced-block fallback).
    pub(super) fn caret_geometry(
        &self,
        block_index: usize,
        entry: &BlockLayout,
        doc_rect: Rect<Content>,
        pos: BytePos,
        affinity: openapp_text::Affinity,
    ) -> (Rect<S>, (f32, f32)) {
        let linear = || {
            let win = Rect {
                origin: self.content_to_window(doc_rect.origin),
                size: doc_rect.size,
            };
            let top = self.content_scroll_top(doc_rect.origin.y);
            (win, (top, top + doc_rect.size.height))
        };
        match self {
            DocViewTransform::Continuous { .. } => linear(),
            DocViewTransform::Paged(g) => g
                .caret_window_and_band(block_index, entry, doc_rect, pos, affinity)
                .unwrap_or_else(linear),
        }
    }

    // ── frame shift, extent, culling ────────────────────────────────────

    /// A WINDOW-absolute point mapped into this transform's VIEW frame (the
    /// widget-local frame the transform was built over: subtract its window
    /// origin) — the caret-publish / resize-cursor frame shift, the inverse leg
    /// of [`Self::content_to_window`]'s frame algebra. Mode-independent.
    ///
    /// Not an event conversion: it is applied to rects the transform itself
    /// produced (caret, handle, fragment origins). Pointer events reach
    /// widget-local space through the one door, `GeometryBounds::to_local`
    /// (named `window_to_view` so `window_to_local` means
    /// nothing in a widget).
    pub(super) fn window_to_view(&self, p: Point<S>) -> Point<View> {
        Point::new(p.x - self.bounds().origin.x, p.y - self.bounds().origin.y)
    }

    /// The document's full painted extent — the scroll-range denominator every
    /// scrollbar / clamp site reads. Continuous: stacked content + 2·PAD.
    /// Paged: the precomputed `(n·page_height + (n−1)·page_gap + 2·inset) · zoom`.
    pub(super) fn content_extent(&self, index: &DocLayoutIndex) -> f32 {
        match self {
            DocViewTransform::Continuous { .. } => {
                continuous_view_insets()
                    .expand(Size {
                        width: 0.0,
                        height: index.total_height(),
                    })
                    .height
            }
            DocViewTransform::Paged(g) => g.stack.extent(),
        }
    }

    /// The contiguous range of block indices whose rows intersect the viewport
    /// (paint / a11y culling). Continuous: the index's `scroll_y − PAD` band.
    /// Paged: the block indices on the pages intersecting the viewport.
    pub(super) fn visible_blocks(
        &self,
        index: &DocLayoutIndex,
        viewport_h: f32,
    ) -> std::ops::Range<usize> {
        match self {
            DocViewTransform::Continuous { .. } => index.visible_blocks(
                self.content_y_at_window_y(self.bounds().origin.y),
                viewport_h,
            ),
            DocViewTransform::Paged(g) => {
                let vtop = g.scroll_y;
                let vbot = vtop + viewport_h;
                let mut lo = usize::MAX;
                let mut hi = 0usize;
                for p in 0..g.pages.len() {
                    if !g.stack.touches(p, vtop, vbot) {
                        continue;
                    }
                    for s in &g.pages[p].slices {
                        lo = lo.min(s.block_index);
                        hi = hi.max(s.block_index);
                    }
                }
                if lo == usize::MAX {
                    0..0
                } else {
                    lo..(hi + 1)
                }
            }
        }
    }
}

/// Scalar prepared placement: hit admission uses the paint clip, while native
/// object callbacks receive their full reserved box and original ordinal.
pub(super) struct ReservedPlacement {
    pub(super) origin: Point<Committed>,
    pub(super) zoom: f32,
    pub(super) clip: Rect<Committed>,
}
impl ReservedPlacement {
    pub(super) fn hit(
        &self,
        rects: &[Option<Rect<Local>>],
        offset: Point<Local>,
        pos: Point<Committed>,
    ) -> Option<(usize, Rect<Committed>)> {
        if !self.clip.contains(pos) {
            return None;
        }
        let origin = Point::<Committed>::new(
            self.origin.x + offset.x * self.zoom,
            self.origin.y + offset.y * self.zoom,
        );
        rects.iter().enumerate().rev().find_map(|(ordinal, rect)| {
            let rect = rect.as_ref()?;
            let placed = Rect::new(
                origin.x + rect.origin.x * self.zoom,
                origin.y + rect.origin.y * self.zoom,
                rect.size.width * self.zoom,
                rect.size.height * self.zoom,
            );
            placed.contains(pos).then_some((ordinal, placed))
        })
    }
}

impl DocViewTransform<Committed> {
    /// Resolve painted hanging text before the ordinary nearest-column policy.
    /// Native character boxes and the shared paint clip determine its owner.
    pub(super) fn hanging_text_at<'a>(
        &'a self,
        index: &'a DocLayoutIndex,
        model: &RichDocModel,
        pos: Point<Committed>,
    ) -> Option<(usize, Point<Local>, &'a BlockLayout)> {
        if !self.bounds().contains(pos) {
            return None;
        }
        let Self::Paged(geometry) = self else {
            return None;
        };
        let (page, _) = geometry.page_at_window(pos)?;
        for slice in geometry.pages[page].slices.iter().rev() {
            if slice.line_count == 0 || slice.table_rows.is_some() {
                continue;
            }
            let Some(base) = index.entries().get(slice.block_index) else {
                continue;
            };
            let entry = slice.entry(base);
            let Some(shaped) = entry.shaped() else {
                continue;
            };
            let Some(paragraph) = model.block(slice.block_index).as_paragraph() else {
                continue;
            };
            let indents = paragraph.effective_props().indents.normalized();
            if indents.first_line == 0.0 && indents.left >= 0.0 && indents.right >= 0.0 {
                continue;
            }
            let Some(column) = geometry.slice_window_origin(slice) else {
                continue;
            };
            let Some(rect) = Some(slice.column_rect) else {
                continue;
            };
            if pos.x >= column.x && pos.x <= column.x + rect.size.width {
                continue;
            }
            let fragment = Rect::new(
                column.x,
                column.y + slice.col_top,
                rect.size.width,
                slice.height,
            );
            let clip = super::content::paragraph_fragment_clip(
                fragment,
                model.page_setup(),
                slice.column,
                indents,
                geometry.zoom,
                super::content::paragraph_clip_bounds(entry, shaped, indents),
            );
            if !clip.contains(pos) {
                continue;
            }
            let local = Point::new(
                (pos.x - column.x) / geometry.zoom - entry.indent,
                (pos.y - column.y - slice.col_top) / geometry.zoom + slice.text_top(shaped),
            );
            let start = shaped.line_range(slice.first_line).start;
            let end = shaped
                .line_range(slice.first_line + slice.line_count - 1)
                .end;
            if shaped
                .selection_rects(start..end)
                .iter()
                .any(|rect| rect.contains(local))
            {
                return Some((slice.block_index, local, entry));
            }
        }
        None
    }

    /// Opaque body objects use actual page paint order, including the farther
    /// half of a shared gutter. Generic nearest-column caret clamping is separate.
    pub(super) fn body_placeholder_at(
        &self,
        index: &DocLayoutIndex,
        model: &RichDocModel,
        pos: Point<Committed>,
        preview: Option<(usize, &LaidOutParagraph)>,
    ) -> Option<(usize, usize, Rect<Committed>)> {
        if !self.bounds().contains(pos) {
            return None;
        }
        match self {
            Self::Continuous { .. } => {
                // Search the paint walk in reverse, including its one active
                // preview owner outside the committed viewport range.
                let visible = self.visible_blocks(index, self.bounds().size.height);
                let before = preview
                    .filter(|(owner, _)| *owner < visible.start)
                    .map(|(owner, _)| owner);
                let after = preview
                    .filter(|(owner, _)| *owner >= visible.end)
                    .map(|(owner, _)| owner);
                for block in after.into_iter().chain(visible.rev()).chain(before) {
                    let Some(entry) = index.entries().get(block) else {
                        continue;
                    };
                    if entry.object_ids.is_empty() {
                        continue;
                    }
                    let Some(shaped) = entry.shaped() else {
                        continue;
                    };
                    let shaped = preview
                        .filter(|(owner, _)| *owner == block)
                        .map_or(shaped.as_ref(), |(_, shaped)| shaped);
                    let placement = ReservedPlacement {
                        origin: self.entry_window_origin(entry),
                        zoom: 1.0,
                        clip: self.bounds(),
                    };
                    if let Some((ordinal, rect)) = placement.hit(
                        &shaped.authored_placeholder_rects(),
                        Point::new(0.0, 0.0),
                        pos,
                    ) {
                        return Some((block, ordinal, rect));
                    }
                }
                None
            }
            Self::Paged(geometry) => {
                let (page, _) = geometry.page_at_window(pos)?;
                for slice in geometry.pages[page].slices.iter().rev() {
                    if slice.line_count == 0 {
                        continue;
                    }
                    let Some(base) = index.entries().get(slice.block_index) else {
                        continue;
                    };
                    let entry = slice.entry(base);
                    if entry.object_ids.is_empty() {
                        continue;
                    }
                    let Some(shaped) = entry.shaped() else {
                        continue;
                    };
                    let shaped = shaped.as_ref();
                    let Some(column) = geometry.slice_window_origin(slice) else {
                        continue;
                    };
                    let Some(column_rect) = Some(slice.column_rect) else {
                        continue;
                    };
                    let Some(paragraph) = model.block(slice.block_index).as_paragraph() else {
                        continue;
                    };
                    let fragment = Rect::new(
                        column.x,
                        column.y + slice.col_top,
                        column_rect.size.width,
                        slice.height,
                    );
                    let clip = super::content::paragraph_fragment_clip(
                        fragment,
                        slice.native_setup.clone(),
                        slice.column,
                        paragraph.effective_props().indents,
                        geometry.zoom,
                        super::content::paragraph_clip_bounds(
                            entry,
                            shaped,
                            paragraph.effective_props().indents,
                        ),
                    );
                    if !clip.contains(pos) {
                        continue;
                    }
                    let origin = slice
                        .project_text_rect(
                            column,
                            entry.indent,
                            shaped,
                            Rect::new(0.0, 0.0, 0.0, 0.0),
                            geometry.zoom,
                        )
                        .origin;
                    let placement = ReservedPlacement {
                        origin,
                        zoom: geometry.zoom,
                        clip,
                    };
                    if let Some((ordinal, rect)) = placement.hit(
                        &shaped.authored_placeholder_rects(),
                        Point::new(0.0, 0.0),
                        pos,
                    ) {
                        let object = *entry.object_ids.get(ordinal)?;
                        let original = paragraph
                            .text()
                            .objects()
                            .position(|(id, _, _)| id == object)?;
                        return Some((slice.block_index, original, rect));
                    }
                }
                None
            }
        }
    }

    /// Resolve this table's physical fragment once, then use actual reverse
    /// row/cell/paragraph paint order. The existing table clip allows a reserved
    /// object to spill out of its original cell, whose address is returned here.
    pub(super) fn cell_placeholder_at(
        &self,
        entry: &BlockLayout,
        pos: Point<Committed>,
        preview: Option<(CellAddr, usize, &LaidOutParagraph)>,
    ) -> Option<(CellAddr, usize, usize, Rect<Committed>)> {
        if !self.bounds().contains(pos) {
            return None;
        }
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        let original_entry = entry;
        let (entry, column, slice_top, indent, zoom, clip, sections, preview) = match self {
            Self::Continuous { .. } => (
                entry,
                self.entry_window_origin(entry),
                0.0,
                0.0,
                1.0,
                self.bounds(),
                [Some(TableSection::whole(rows, entry.table_rule)), None],
                preview,
            ),
            Self::Paged(geometry) => {
                let (page, _) = geometry.page_at_window(pos)?;
                let block = geometry.primary.get(&entry.id)?.block_index;
                let mut chosen = None;
                for slice in geometry.pages[page]
                    .slices
                    .iter()
                    .rev()
                    .filter(|slice| slice.block_index == block)
                {
                    let Some(column) = geometry.slice_window_origin(slice) else {
                        continue;
                    };
                    let Some(column_rect) = Some(slice.column_rect) else {
                        continue;
                    };
                    let clip = Rect::new(
                        column.x,
                        column.y + slice.col_top,
                        column_rect.size.width,
                        slice.height,
                    );
                    let clip = super::content::table_fragment_clip(
                        clip,
                        slice.native_setup.clone(),
                        slice.column,
                        geometry.zoom,
                        slice.entry(entry),
                    );
                    if !clip.contains(pos) {
                        continue;
                    }
                    let actual = slice.entry(entry);
                    let mut sections = slice.table_sections(actual);
                    // Hit only the provisional shape actually painted on this copy.
                    let preview = preview.filter(|(owner, _, _)| {
                        slice.table_overlay_at(entry, owner.row as usize, geometry.occurrence)
                    });
                    chosen = Some((
                        actual,
                        column,
                        slice.col_top,
                        actual.indent,
                        geometry.zoom,
                        clip,
                        [sections.next(), sections.next()],
                        preview,
                    ));
                    break;
                }
                chosen?
            }
        };
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        for section in sections.into_iter().flatten().rev() {
            let origin = section
                .project(
                    column,
                    slice_top,
                    indent,
                    Rect::new(0.0, 0.0, 0.0, 0.0),
                    zoom,
                )
                .origin;
            let placement = ReservedPlacement { origin, zoom, clip };
            for (relative_row, row) in rows
                .get(section.original_rows.clone())?
                .iter()
                .enumerate()
                .rev()
            {
                let original_row = section.original_rows.start + relative_row;
                for (column, cell) in row.cells.iter().enumerate().rev() {
                    if cell.is_covered() {
                        continue;
                    }
                    let addr = CellAddr::new(original_row as u32, column as u32);
                    let padded = super::content::cell_padded_origin(
                        Point::<Local>::new(0.0, 0.0),
                        row.top,
                        cell,
                    );
                    let preview = preview.filter(|(owner, _, _)| *owner == addr);
                    let delta = preview
                        .and_then(|(_, paragraph, shaped)| {
                            cell.paras
                                .get(paragraph)
                                .map(|prepared| shaped.height() - prepared.shaped.height())
                        })
                        .unwrap_or(0.0);
                    for (paragraph, prepared) in cell.paras.iter().enumerate().rev() {
                        let shaped = preview
                            .filter(|(_, active, _)| *active == paragraph)
                            .map_or(prepared.shaped.as_ref(), |(_, _, shaped)| shaped);
                        let shift = if preview.is_some_and(|(_, active, _)| paragraph > active) {
                            delta
                        } else {
                            0.0
                        };
                        let offset = super::content::cell_paragraph_origin(padded, prepared, shift);
                        if let Some((ordinal, rect)) =
                            placement.hit(&shaped.authored_placeholder_rects(), offset, pos)
                        {
                            let id = cell.paras.get(paragraph)?.object_ids.get(ordinal)?;
                            let BlockLayoutKind::Table(originals) = &original_entry.kind else {
                                return None;
                            };
                            let original = originals
                                .get(addr.row as usize)?
                                .cells
                                .get(addr.col as usize)?
                                .paras
                                .get(paragraph)?
                                .object_ids
                                .iter()
                                .position(|original| original == id)?;
                            return Some((addr, paragraph, original, rect));
                        }
                    }
                    // This cell's fill was painted after all earlier cells.
                    // Only an opaque cover erases their object admission.
                    let face =
                        cell.face_rect(row.top, cell.display_height(row.height), (true, true));
                    let slot = Rect::new(
                        origin.x + face.origin.x * zoom,
                        origin.y + face.origin.y * zoom,
                        face.size.width * zoom,
                        face.size.height * zoom,
                    );
                    if cell.props.fill.is_some_and(|color| color.a() == 255) && slot.contains(pos) {
                        return None;
                    }
                }
            }
        }
        None
    }
}

impl DocViewTransform<Local> {
    /// Continuous document mapping into the widget-local frame. No committed
    /// or native-window capability is manufactured for local-only queries.
    pub(super) fn widget_local(scroll_y: f32) -> Self {
        Self::new(
            Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: 0.0,
                    height: 0.0,
                },
            },
            scroll_y,
        )
    }
}

impl DocQueryCore<'_> {
    pub(super) fn ordinary_layout_allowed(&self) -> bool {
        self.accepted_query_view.is_some()
            || self.preparation_owner
            || !self.preedit_cache.borrow().busy()
    }
    pub(super) fn preparation_owner(mut self, admission: &PreeditAdmission) -> Self {
        assert!(admission.belongs_to(self.preedit_cache) && admission.is_preparing());
        self.preparation_owner = true;
        self
    }
    fn paged(&self) -> Option<Paged> {
        if !self.ordinary_layout_allowed() {
            return None;
        }
        if !self.presentation.get().is_paged() {
            return None;
        }
        let bounds = self.layout_bounds.get();
        if let Some(bounds) = bounds {
            self.sync_layout(bounds.size.width);
        }
        Some(Paged { bounds })
    }

    fn page_stack(&self) -> PagedStack {
        let zoom = self.view_zoom();
        PagedStack::from_heights(
            self.page_layout
                .borrow()
                .pages()
                .iter()
                .map(|page| page.page_setup().page_height * zoom),
            self.presentation.get().page_gap() * zoom,
            self.presentation.get().page_inset() * zoom,
        )
    }

    pub(super) fn spell_damage(
        &self,
        before: &[openapp_text::MisspelledSpan],
        after: &[openapp_text::MisspelledSpan],
    ) -> Vec<Rect<Local>> {
        if !self.ordinary_layout_allowed() {
            return Vec::new();
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return Vec::new();
        };
        self.sync_layout(bounds.size.width);
        let view = self.view_tx(bounds);
        let index = self.index.borrow();
        let model = self.model.borrow_untracked();
        let mut rects = Vec::new();
        for span in before
            .iter()
            .filter(|s| !after.contains(s))
            .chain(after.iter().filter(|s| !before.contains(s)))
        {
            if span.end > model.full_text().len() || model.cell_caret_at_flat(span.start).is_some()
            {
                return vec![Rect::new(0.0, 0.0, bounds.size.width, bounds.size.height)];
            }
            let (first, _) = model.flat_block_at(span.start);
            let (last, _) = model.flat_block_at(span.end);
            for block in first..=last.min(index.entries().len().saturating_sub(1)) {
                let entry = &index.entries()[block];
                let Some(para) = entry.shaped() else {
                    continue;
                };
                let flat = flat_offset_of(
                    &model,
                    DocCaret {
                        block,
                        pos: BytePos(0),
                    },
                );
                let start = span.start.saturating_sub(flat).min(para.text_byte_len());
                let end = span.end.saturating_sub(flat).min(para.text_byte_len());
                if start >= end {
                    continue;
                }
                for rect in view.text_range_to_view(block, entry, start..end, true) {
                    let rect = Rect::new(
                        rect.origin.x - bounds.origin.x,
                        rect.origin.y - bounds.origin.y,
                        rect.size.width,
                        rect.size.height,
                    );
                    if rect.origin.y + rect.size.height > 0.0
                        && rect.origin.y < bounds.size.height
                        && !rects.contains(&rect)
                    {
                        rects.push(rect);
                    }
                }
            }
        }
        rects
    }

    pub(super) fn caret_at_point(&self, pos: Point<Committed>) -> Option<DocCaret> {
        self.placed_at_point(pos).map(|p| p.at)
    }

    /// **The PLACED doc hit**: the caret a point resolves to, and
    /// the side of a direction boundary / soft wrap it stands on.
    pub(super) fn placed_at_point(&self, pos: Point<Committed>) -> Option<Placed<DocCaret>> {
        if !self.ordinary_layout_allowed() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        self.sync_layout(bounds.size.width);
        let index = self.index.borrow();
        let tx = self.view_tx(bounds);
        let hanging = tx.hanging_text_at(&index, &self.model.borrow_untracked(), pos);
        let (block, raw, entry) = hanging.or_else(|| {
            let (block, raw) = tx.hit(&index, pos)?;
            Some((block, raw, tx.entry_at_point(&index, block, pos)?))
        })?;
        let Some(shaped) = entry.shaped() else {
            // A structural row (rule): the model clamp resolves to the
            // nearest paragraph (forward first) — a click ON a rule
            // lands the caret at the start of the paragraph after it.
            drop(index);
            let m = self.model.borrow_untracked();
            return Some(Placed::down(m.clamp(DocCaret {
                block,
                pos: BytePos(0),
            })));
        };
        let local = Point::new(
            raw.x, // Native hanging lines can legitimately begin before zero.
            raw.y.clamp(0.0, entry.height.max(0.0)),
        );
        let (byte, affinity) = openapp_text::hit_test_paragraph_placed(shaped, local);
        Some(Placed::new(
            DocCaret {
                block,
                pos: BytePos(byte.min(shaped.text_byte_len())),
            },
            affinity,
        ))
    }
    /// The document's base style: content text, the reading scale applied
    /// once to the base and to every own (run / paragraph) size.
    pub(super) fn text_style(&self) -> TextStyle {
        crate::typography::content_text_style(self.font_size, self.theme_cache.borrow().foreground)
    }

    /// Resolve the applied factor before reading the reactive zoom. Continuous
    /// views never subscribe to a pending paged factor, even in preparation.
    pub(super) fn applied_zoom(&self, tracked: bool) -> f32 {
        if !self.presentation.get().is_paged() {
            return 1.0;
        }
        if tracked {
            self.zoom.get()
        } else {
            self.zoom.peek()
        }
    }

    pub(super) fn view_zoom(&self) -> f32 {
        self.applied_zoom(false)
    }

    pub(super) fn wrap_width(&self, outer_width: f32) -> f32 {
        if self.presentation.get().is_paged() {
            self.model.borrow_untracked().page_setup().column_width()
        } else {
            continuous_wrap_width(outer_width)
        }
    }

    pub(super) fn scroll_offset_y(&self) -> f32 {
        self.controller.offset_signal().peek().y
    }

    pub(super) fn scroll_offset_x(&self) -> f32 {
        if self.presentation.get().is_paged() {
            self.controller.offset_signal().peek().x
        } else {
            0.0
        }
    }

    /// Bring the shared layout index (and, while paged, the shared pagination)
    /// up to date for `width` — the SSOT sync both tiers call before every read.
    pub(super) fn sync_layout(&self, width: f32) {
        if self.accepted_query_view.is_some() || !self.ordinary_layout_allowed() {
            return;
        }
        let wrap = self.wrap_width(width);
        let text_style = self.text_style();
        // Freeze the current existing translator BEFORE source/provider loans.
        let labels = super::field_text::current_labels();
        let objects = self.object_renderer.borrow().clone();
        let embeds = self.embeds.borrow();
        let model = self.model.borrow_untracked();
        let mut index = self.index.borrow_mut();
        index.set_field_labels(labels);
        if self.presentation.get().is_paged() {
            let accepted = index
                .prepare_pages(
                    &model,
                    &text_style,
                    &mut self.page_layout.borrow_mut(),
                    model.page_setup(),
                    embeds.seam(),
                    objects.as_deref(),
                )
                .unwrap_or(false);
            if !accepted {
                self.paged_geom_cache.borrow_mut().take();
            }
        } else {
            index.relayout_with_renderers(
                &model,
                &text_style,
                wrap,
                embeds.seam(),
                objects.as_deref(),
            );
        }
    }

    /// Validate stable row identity and its CURRENT physical receipt for every query.
    pub(super) fn current_table_presentation(
        &self,
        geometry: &PagedGeometry,
    ) -> Option<TablePresentation> {
        let at = self.table_occurrence.get()?;
        let (active_block, active) = self.active_cell.peek()?;
        let model = self.model.borrow_untracked();
        let block = model.blocks().nth(active_block)?;
        if block.id() != at.table {
            return None;
        }
        let table = block.as_table()?;
        let row = table.row_index(at.row)? as usize;
        if row != active.row as usize {
            return None;
        }
        let index = self.index.borrow();
        let entry = index.entries().get(active_block)?;
        if entry.id != at.table {
            return None;
        }
        let slice = geometry.pages.get(at.page)?.slices.iter().find(|slice| {
            slice.block_index == active_block
                && slice.column == at.column
                && slice
                    .table_sections(entry)
                    .any(|section| section.original_rows.contains(&row))
        })?;
        Some(TablePresentation {
            table: at.table,
            row,
            page: slice.page,
            column: slice.column,
        })
    }

    pub(super) fn view_tx(&self, bounds: Rect<Committed>) -> DocViewTransform {
        if let Some(view) = &self.accepted_query_view {
            return match view {
                DocViewTransform::Continuous { bounds, scroll_y } => DocViewTransform::Continuous {
                    bounds: *bounds,
                    scroll_y: *scroll_y,
                },
                DocViewTransform::Paged(view) => DocViewTransform::Paged(PagedView {
                    geometry: Rc::clone(&view.geometry),
                    occurrence: view.occurrence,
                }),
            };
        }
        match self.presentation.get() {
            Presentation::Paged { page_gap, .. } => {
                let geometry = self.build_paged_geometry(bounds, page_gap);
                let occurrence = self.current_table_presentation(&geometry);
                DocViewTransform::Paged(PagedView {
                    geometry,
                    occurrence,
                })
            }
            Presentation::Continuous { .. } => {
                DocViewTransform::new(bounds, self.scroll_offset_y())
            }
        }
    }

    /// Resolve the per-frame [`PagedGeometry`] — through the SHARED
    /// frame-keyed cache: `view_tx` runs many times per keystroke frame
    /// (caret cache, damage, AX text, paint, the handle mirrors), and the
    /// resolve walks every page × slice + builds two block-keyed maps, so
    /// rebuilding it per call was a dominant per-keystroke cost at book
    /// scale. The [`PagedGeomKey`] fingerprints EVERY input the build reads
    /// (see its doc); an equal key returns the same `Rc` — byte-identical
    /// by construction.
    pub(super) fn build_paged_geometry(
        &self,
        bounds: Rect<Committed>,
        page_gap: f32,
    ) -> Rc<PagedGeometry> {
        if let Some(DocViewTransform::Paged(view)) = &self.accepted_query_view {
            return Rc::clone(&view.geometry);
        }
        let font_generation = openapp_text::font_install_generation();
        let object_layout = self.object_renderer.borrow().as_deref().map(|provider| {
            let (kind, configuration) = provider.layout_key();
            (
                provider as *const dyn openapp_text::DocObjectRenderer as *const () as usize,
                kind,
                configuration,
            )
        });
        let embed_layout = self.embeds.borrow().seam().map(|provider| {
            let (kind, configuration) = provider.layout_key();
            (
                provider as *const dyn openapp_text::DocEmbedRenderer as *const () as usize,
                kind,
                configuration,
            )
        });
        self.build_paged_geometry_for_inputs(
            bounds,
            page_gap,
            super::preedit_resources::PreparedGeometryResources {
                font_generation,
                object_layout,
                embed_layout,
            },
            false,
            None,
        )
    }

    /// The SAME geometry/cache owner with resources from an admitted immutable
    /// current preparation. This projection performs no application callbacks,
    /// native synchronization, shape, measure or new pagination.
    pub(super) fn build_paged_geometry_for_inputs(
        &self,
        bounds: Rect<Committed>,
        page_gap: f32,
        resources: super::preedit_resources::PreparedGeometryResources,
        accepted_preedit: bool,
        region_projection: Option<super::region_geometry::CurrentRegionGeometryInput>,
    ) -> Rc<PagedGeometry> {
        let scroll_y = self.scroll_offset_y();
        let scroll_x = self.scroll_offset_x();
        let z = self.view_zoom();
        let super::preedit_resources::PreparedGeometryResources {
            font_generation,
            object_layout,
            embed_layout,
        } = resources;
        let reuse_resources = font_generation != u64::MAX
            && object_layout.is_none_or(|(_, _, configuration)| configuration != u64::MAX)
            && embed_layout.is_none_or(|(_, _, configuration)| configuration != u64::MAX);
        let preparation_failed = self.page_layout.borrow().preparation_error().is_some();
        let prepared_generation = self.page_layout.borrow().prepared_generation();
        if preparation_failed {
            *self.paged_geom_cache.borrow_mut() = None;
        }
        let key = PagedGeomKey {
            base_style: self.text_style(),
            bounds,
            scroll_y,
            scroll_x,
            zoom: z,
            doc_version: self.model.borrow_untracked().version(),
            layout_width: self.index.borrow().layout_width(),
            block_gap: self.index.borrow().block_gap(),
            page_gap,
            inset: self.presentation.get().page_inset(),
            font_generation,
            object_layout,
            embed_layout,
            prepared_generation,
            region_projection,
        };
        if let Some((k, g)) = &*self.paged_geom_cache.borrow() {
            if !preparation_failed
                && (accepted_preedit || (reuse_resources && prepared_generation != u64::MAX))
                && *k == key
            {
                return Rc::clone(g);
            }
        }
        let page_gap = page_gap * z;
        let pad = self.presentation.get().page_inset() * z;
        let index = self.index.borrow();
        // BlockId -> absolute entry index.
        let id_of: std::collections::HashMap<BlockId, usize> = index
            .entries()
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id, i))
            .collect();
        let page_layout = self.page_layout.borrow();
        let n = page_layout.pages().len();
        let mut pages: Vec<PagedPage> = Vec::with_capacity(n);
        let mut primary: std::collections::HashMap<BlockId, PagedSlice> =
            std::collections::HashMap::new();
        let stack = PagedStack::from_heights(
            page_layout
                .pages()
                .iter()
                .map(|page| page.page_setup().page_height * z),
            page_gap,
            pad,
        );
        for (p, page) in page_layout.pages().iter().enumerate() {
            let projected = region_projection
                .filter(|input| input.occurrence.page == p)
                .map(|input| {
                    input
                        .project(page, page_layout.setup())
                        .expect("accepted original region height projection")
                });
            let provisional_region = projected.is_some();
            let page = projected.as_ref().unwrap_or(page);
            let page_setup = scale_page_setup(page.page_setup().clone(), z);
            let card_left = if bounds.size.width >= page_setup.page_width + 2.0 * pad {
                bounds.origin.x + (bounds.size.width - page_setup.page_width) / 2.0 - scroll_x
            } else {
                bounds.origin.x + pad - scroll_x
            };
            let card_content_top = stack.card_top(p);
            let mut resolved: Vec<PagedSlice> = Vec::with_capacity(page.slices.len());
            for (s, col_top) in page.placed_slices() {
                let Some(&block_index) = id_of.get(&s.block) else {
                    continue;
                };
                let ps = PagedSlice {
                    block_index,
                    prepared: page.prepared_layout_shared(s).cloned(),
                    source_start: s.source_start,
                    column_rect: {
                        let rect = page.slice_column_rect(s).expect("actual native frame");
                        Rect::new(
                            rect.origin.x * z,
                            rect.origin.y * z,
                            rect.size.width * z,
                            rect.size.height * z,
                        )
                    },
                    native_setup: page
                        .slice_page_setup(s)
                        .expect("native frame setup")
                        .clone(),
                    page: p,
                    column: s.column,
                    col_top: col_top * z,
                    height: s.height * z,
                    first_line: s.first_line,
                    line_count: s.line_count,
                    table_rows: s.table_rows.clone(),
                    repeated_table_rows: s.repeated_table_rows.clone(),
                    table_pieces: s.table_pieces.clone(),
                };
                primary.entry(s.block).or_insert_with(|| ps.clone());
                resolved.push(ps);
            }
            let scale_rect = |rect: Rect<Local>| {
                Rect::new(
                    rect.origin.x * z,
                    rect.origin.y * z,
                    rect.size.width * z,
                    rect.size.height * z,
                )
            };
            pages.push(PagedPage {
                card_content_top,
                setup: page_setup.clone(),
                card_left,
                body_rect: scale_rect(page.body_rect()),
                provisional_region,
                columns: (0..page_setup.effective_column_count())
                    .map(|column| {
                        scale_rect(page.column_rect(column).expect("prepared authored column"))
                    })
                    .collect(),
                slices: resolved,
            });
        }
        let geom = Rc::new(PagedGeometry {
            prepared_generation,
            bounds,
            scroll_y,
            scroll_x,
            zoom: z,
            pages,
            primary,
            stack,
        });
        if !preparation_failed {
            *self.paged_geom_cache.borrow_mut() = Some((key, Rc::clone(&geom)));
        }
        geom
    }

    pub(super) fn page_layout_status(
        &self,
    ) -> Option<Result<(), openapp_text::DocPreparationError>> {
        if !self.ordinary_layout_allowed() {
            return None;
        }
        if !self.presentation.get().is_paged() {
            return None;
        }
        let width = self.layout_bounds.get().map_or_else(
            || self.model.borrow_untracked().page_setup().column_width(),
            |bounds| bounds.size.width,
        );
        self.sync_layout(width);
        Some(
            self.page_layout
                .borrow()
                .preparation_error()
                .copied()
                .map_or(Ok(()), Err),
        )
    }

    pub(super) fn page_count(&self) -> Option<usize> {
        self.paged()?;
        Some(self.page_layout.borrow().pages().len())
    }

    fn mounted_paged_geometry(&self) -> Option<Rc<PagedGeometry>> {
        let bounds = self.paged()?.bounds?;
        Some(self.build_paged_geometry(bounds, self.presentation.get().page_gap()))
    }

    pub(super) fn page_rect(&self, page: usize) -> Option<Rect<Content>> {
        let geometry = self.mounted_paged_geometry()?;
        self.page_rect_in_geometry(&geometry, page)
    }

    fn page_rect_in_geometry(&self, geom: &PagedGeometry, page: usize) -> Option<Rect<Content>> {
        let p = geom.pages.get(page)?;
        Some(Rect {
            origin: Point::new(
                self.layout_bounds
                    .to_local(Point::new(p.card_left + geom.scroll_x, 0.0))
                    .x,
                p.card_content_top,
            ),
            size: Size {
                width: p.setup.page_width,
                height: p.setup.page_height,
            },
        })
    }

    /// a laid-out TABLE entry's `(grid_left, grid_width)` in entry-local
    /// text space: the column tiling's physical left edge (the bands' min — the
    /// table's `x_offset` sits on its LEADING side) and its total
    /// width (`Σ col widths`). `None` for
    /// a non-table or empty entry. An AUTO-FILL table returns `(0, wrap)`, so a
    /// caller that narrows a fragment rect by this span is a no-op for the
    /// full-width case.
    fn table_grid_span(entry: &BlockLayout) -> Option<(f32, f32)> {
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        // The extent is direction-free (w5-184): the column geometry's min/max.
        let (left, right) = TableColumns::new(rows, openapp_geo::LayoutDirection::Ltr)?.extent();
        Some((left, (right - left).max(0.0)))
    }

    pub(super) fn block_rects(&self, block: BlockId) -> Vec<BlockFragmentRect> {
        if !self.ordinary_layout_allowed() {
            return Vec::new();
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return Vec::new();
        };
        self.sync_layout(bounds.size.width);
        match self.presentation.get() {
            Presentation::Paged { page_gap, .. } => {
                let geom = self.build_paged_geometry(bounds, page_gap);
                // BlockId → absolute entry index (fragments key on the index).
                let index = self.index.borrow();
                let Some(block_index) = index.entries().iter().position(|e| e.id == block) else {
                    return Vec::new();
                };
                // G86: a table reports its OWN span, not the full column width.
                let original = &index.entries()[block_index];
                geom.fragments_of(block_index)
                    .filter_map(|s| {
                        geom.fragment_content_rect(s).map(|mut rect| {
                            if let Some((left, width)) = Self::table_grid_span(s.entry(original)) {
                                // The native table span enters the post-zoom fragment once.
                                rect.origin.x += left * geom.zoom;
                                rect.size.width = width * geom.zoom;
                            }
                            BlockFragmentRect {
                                page: Some(s.page),
                                rect,
                            }
                        })
                    })
                    .collect()
            }
            Presentation::Continuous { .. } => {
                let index = self.index.borrow();
                let Some(entry) = index.entries().iter().find(|e| e.id == block) else {
                    return Vec::new();
                };
                let tx = self.view_tx(bounds);
                let (top, bottom) = tx.entry_content_band(entry);
                let wrap = self.wrap_width(bounds.size.width);
                // G86: a table reports its OWN span (auto-fill → `(0, wrap)`).
                let (x, width) = match Self::table_grid_span(entry) {
                    Some((left, w)) => (PAD + left, w),
                    None => (PAD, wrap),
                };
                vec![BlockFragmentRect {
                    page: None,
                    rect: Rect {
                        origin: Point::new(x, top),
                        size: Size {
                            width,
                            height: (bottom - top).max(0.0),
                        },
                    },
                }]
            }
        }
    }

    /// Capture a paper-local reading point using the same native page geometry
    /// as picking, painting and page queries. The leading viewport point may be
    /// in a page gap; retaining that signed position avoids a snap to page top.
    pub(super) fn reading_anchor(&self) -> Option<(usize, Point<Local>)> {
        let geometry = self.mounted_paged_geometry()?;
        let page = geometry.stack.nearest(geometry.scroll_y)?;
        let rect = self.page_rect_in_geometry(&geometry, page)?;
        Some((
            page,
            Point::new(
                (geometry.scroll_x - rect.origin.x) / geometry.zoom,
                (geometry.scroll_y - rect.origin.y) / geometry.zoom,
            ),
        ))
    }

    pub(super) fn reading_anchor_offset(
        &self,
        page: usize,
        point: Point<Local>,
    ) -> Option<Point<Content>> {
        let geometry = self.mounted_paged_geometry()?;
        let rect = self.page_rect_in_geometry(&geometry, page)?;
        Some(Point::new(
            rect.origin.x + point.x * geometry.zoom,
            rect.origin.y + point.y * geometry.zoom,
        ))
    }

    pub(super) fn current_page(&self) -> Option<usize> {
        let bounds = self.paged()?.bounds?;
        self.page_stack()
            .page_at(self.scroll_offset_y() + bounds.size.height / 2.0)
    }

    /// The inclusive 0-based `(lo, hi)` range of pages whose
    /// band intersects the viewport in POST-zoom content space, or `None` in
    /// continuous mode / before the first paint / with zero pages.
    ///
    /// Page `i`'s band is `[inset·z + i·(page_h+gap)·z, +page_h·z)` — the SAME
    /// metrics [`Self::current_page`] uses (no forked arithmetic) — tested for
    /// strict intersection against the viewport `[offset.y, offset.y+height)`.
    /// If no page band strictly intersects (a pathological giant gap, or a
    /// degenerate step), it falls back to the clamp-to-nearest singleton of
    /// [`Self::current_page`]'s answer. The reported range is finally widened to
    /// include `current_page` unconditionally, so the guaranteed invariants hold:
    /// `lo <= hi`, both `< page_count`, and `current_page()` is inside `[lo, hi]`.
    pub(super) fn visible_page_range(&self) -> Option<(usize, usize)> {
        let bounds = self.paged()?.bounds?;
        let stack = self.page_stack();
        let top = self.scroll_offset_y();
        let current = stack.page_at(top + bounds.size.height / 2.0)?;
        Some(match stack.pages_in(top, top + bounds.size.height) {
            Some((lo, hi)) => (lo.min(current), hi.max(current)),
            None => (current, current),
        })
    }

    pub(super) fn scroll_to_page(&self, page: usize) -> bool {
        let Some(band) = self.page_view_band(page) else {
            return false;
        };
        if let Some(node) = self.mounted.get() {
            node.reveal_content(band);
            true
        } else {
            false
        }
    }

    pub(super) fn page_view_band(&self, page: usize) -> Option<Rect<Content>> {
        self.paged()?;
        let stack = self.page_stack();
        if stack.n == 0 {
            return None;
        }
        // Preserve the leading inset in the viewport; all card metrics come
        // from the same stack. C11's RED d4e1ce617e attributes the retired
        // unconditional note_scroll_activity; the reveal engine reports moves.
        let target = stack.card_top(page.min(stack.n - 1)) - stack.inset;
        let viewport = self.controller.viewport_size_signal().peek();
        Some(Rect::<Content>::new(
            0.0,
            target,
            viewport.width,
            viewport.height,
        ))
    }

    pub(super) fn with_page_layout<R>(&self, f: impl FnOnce(&DocPageLayout) -> R) -> Option<R> {
        self.paged()?;
        Some(f(&self.page_layout.borrow()))
    }

    /// **replay one carved page's CONTENT into `dst`.** The engine behind
    /// [`RichDocAreaHandle::paint_page`]. Content only: glyphs, list markers,
    /// inline objects, rules, embeds and table cell text — NO page paper, NO
    /// chrome hooks, NO selection / find band, NO caret (document or in-cell), NO
    /// squiggle, NO block-selection outline. `false` in continuous mode, before
    /// the first layout (`layout_bounds` unset), for an out-of-range page, or a
    /// degenerate page/`dst` size.
    #[cfg(any(test, feature = "__test-support"))]
    pub(super) fn paint_page(
        &self,
        ctx: &mut PaintCtx<'_>,
        page: usize,
        dst: Rect<Committed>,
    ) -> bool {
        if !(dst.size.width > 0.0 && dst.size.height > 0.0) {
            return false;
        }
        self.page_content_snapshot(page)
            .is_some_and(|snapshot| snapshot.paint_page(ctx, 0, dst))
    }
    pub(super) fn page_content_snapshot(
        &self,
        page: usize,
    ) -> Option<super::content::DocContentSnapshot> {
        let paged = self.paged()?;
        let bounds = paged.bounds?;
        let geometry = self.build_paged_geometry(bounds, self.presentation.get().page_gap());
        let placed = geometry.pages.get(page)?;
        let selected: Vec<_> = placed
            .slices
            .iter()
            .map(|slice| slice.block_index)
            .collect();
        let snapshot = {
            let model = self.model.try_borrow_untracked().ok()?;
            let index = self.index.try_borrow().ok()?;
            let layout = self.page_layout.try_borrow().ok()?;
            if page >= layout.pages().len() {
                return None;
            }
            super::content::DocContentSnapshot::from_prepared(
                &model,
                &index,
                &layout,
                page..page + 1,
                Some(&selected),
                &self.theme_cache.borrow(),
                &self.embeds.borrow(),
                self.object_renderer.borrow().clone(),
            )
            .ok()?
        };
        Some(snapshot)
    }

    /// **a fingerprint of page `page`'s painted CONTENT.** Equal versions
    /// ⇒ [`Self::paint_page`] would emit the identical picture (into an equal
    /// `dst`). Folds every input the replay reads that the rail's geometry-only
    /// repaint fingerprint `(column, height, line_count)` structurally cannot
    /// see: the page's slice list, each sliced block's `para_version` (a
    /// glyph-only edit bumps it) and its rendered list-marker text, plus the
    /// `PageSetup` and the inter-block `block_gap`. `None` in continuous mode or
    /// for an out-of-range page.
    pub(super) fn page_content_version(&self, page: usize) -> Option<u64> {
        use std::hash::{Hash, Hasher};
        let bands = self.page_content_bands(page)?;
        let mut h = std::collections::hash_map::DefaultHasher::new();
        bands.frame.hash(&mut h);
        for slice in &bands.slices {
            slice.top.to_bits().hash(&mut h);
            slice.bottom.to_bits().hash(&mut h);
            slice.content.hash(&mut h);
        }
        Some(h.finish())
    }

    /// What [`Self::page_content_version`] is made of, kept apart: everything
    /// about the page that is not one of its body slices, and each slice with
    /// where it sits on the paper. Two of these tell which part of the
    /// picture an edit changed ([`PageContentBands::changed`]).
    pub(super) fn page_content_bands(&self, page: usize) -> Option<PageContentBands> {
        use openapp_paint::Paragraph as _;
        use std::hash::{Hash, Hasher};
        fn hash_rect<H: Hasher>(rect: Rect<Local>, hash: &mut H) {
            for value in [
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            ] {
                value.to_bits().hash(hash);
            }
        }
        fn hash_shape<H: Hasher>(shape: &LaidOutParagraph, hash: &mut H) -> bool {
            let size = shape.intrinsic_size();
            if !size.width.is_finite()
                || !size.height.is_finite()
                || size.width < 0.0
                || size.height < 0.0
            {
                return false;
            }
            let lines = shape.line_count();
            if shape.text_byte_len() != 0 && lines == 0 {
                return false;
            }
            // A painter-LRU bypass is a supported rich shaping path. Its
            // source version is owned by hash_entry; native resources and the
            // full base style are already hashed by the preparing owner.
            // Frozen dynamic field labels get their own range-local input.
            shape.cache_key().hash(hash);
            shape.text_byte_len().hash(hash);
            lines.hash(hash);
            size.width.to_bits().hash(hash);
            size.height.to_bits().hash(hash);
            true
        }
        fn hash_entry<H: Hasher>(entry: &BlockLayout, hash: &mut H) -> bool {
            entry.id.hash(hash);
            entry.para_version.hash(hash);
            std::mem::discriminant(&entry.kind).hash(hash);
            for value in [entry.y, entry.height, entry.indent] {
                value.to_bits().hash(hash);
            }
            if let Some(shape) = entry.shaped() {
                if !hash_shape(shape, hash) {
                    return false;
                }
            }
            if let Some((text, shape)) = &entry.marker {
                true.hash(hash);
                text.hash(hash);
                if !hash_shape(shape, hash) {
                    return false;
                }
            } else {
                false.hash(hash);
            }
            if let BlockLayoutKind::Table(rows) = &entry.kind {
                rows.len().hash(hash);
                for row in rows {
                    for value in [row.top, row.height] {
                        value.to_bits().hash(hash);
                    }
                    row.cells.len().hash(hash);
                    for cell in &row.cells {
                        for value in [
                            cell.x,
                            cell.width,
                            cell.content_height,
                            cell.content_origin,
                            cell.spacing.left,
                            cell.spacing.right,
                            cell.spacing.top,
                            cell.spacing.bottom,
                        ] {
                            value.to_bits().hash(hash);
                        }
                        cell.paras.len().hash(hash);
                        for paragraph in &cell.paras {
                            paragraph.y.to_bits().hash(hash);
                            paragraph.indent.to_bits().hash(hash);
                            if !hash_shape(&paragraph.shaped, hash) {
                                return false;
                            }
                            if let Some((text, shape)) = &paragraph.marker {
                                true.hash(hash);
                                text.hash(hash);
                                if !hash_shape(shape, hash) {
                                    return false;
                                }
                            } else {
                                false.hash(hash);
                            }
                        }
                    }
                }
            }
            true
        }
        let paged = self.paged()?;
        let width = paged.bounds.map_or_else(
            || self.model.borrow_untracked().page_setup().column_width(),
            |bounds| bounds.size.width,
        );
        self.sync_layout(width);
        let index = self.index.borrow();
        let page_layout = self.page_layout.borrow();
        if page_layout.preparation_error().is_some() {
            return None;
        }
        let pa = page_layout.pages().get(page)?;
        let setup = pa.page_setup();

        let mut h = std::collections::hash_map::DefaultHasher::new();
        // A document-wide preparation generation moves on unrelated edits.
        // Hash only accepted native resource inputs and this page's output.
        index.prepared_resource_fingerprint()?.hash(&mut h);
        index.window_direction().hash(&mut h);
        let theme = self.theme_cache.borrow();
        theme.rule.to_rgba_u32().hash(&mut h);
        theme.embed_placeholder.to_rgba_u32().hash(&mut h);
        hash_rect(pa.body_rect(), &mut h);
        for column in 0..setup.effective_column_count() {
            if let Some(rect) = pa.column_rect(column) {
                hash_rect(rect, &mut h);
            }
        }
        for role in [
            openapp_text::PageRegionRole::Header,
            openapp_text::PageRegionRole::Footer,
        ] {
            if let Some((region, rect, entries)) = pa.region_layout(role) {
                true.hash(&mut h);
                region.hash(&mut h);
                hash_rect(rect, &mut h);
                for entry in entries {
                    if !hash_entry(entry, &mut h) {
                        return None;
                    }
                }
            } else {
                false.hash(&mut h);
            }
        }
        if let Some(fields) = page_layout.prepared_fields(page..page + 1) {
            fields.resolved_text_fingerprint().hash(&mut h);
            let mut cacheable = true;
            fields.for_each_paragraph(|shape| {
                cacheable &= hash_shape(shape, &mut h);
            });
            if !cacheable {
                return None;
            }
        }
        // PageSetup geometry (breaks / wrap-width → the whole picture).
        setup.page_width.to_bits().hash(&mut h);
        setup.page_height.to_bits().hash(&mut h);
        setup.margin_top.to_bits().hash(&mut h);
        setup.margin_right.to_bits().hash(&mut h);
        setup.margin_bottom.to_bits().hash(&mut h);
        setup.margin_left.to_bits().hash(&mut h);
        setup.column_count.hash(&mut h);
        setup.column_gap.to_bits().hash(&mut h);
        for (band, color) in pa.column_rule_bands() {
            hash_rect(band, &mut h);
            color.to_rgba_u32().hash(&mut h);
        }
        index.block_gap().to_bits().hash(&mut h);
        let frame = h.finish();
        // Per-slice content identity, in document (paint) order.
        let mut slices = Vec::with_capacity(pa.slices.len());
        for (s, top) in pa.placed_slices() {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            let column = pa.slice_column_rect(s)?;
            let top = column.origin.y + top;
            s.source_start.hash(&mut h);
            hash_rect(column, &mut h);
            s.column.hash(&mut h);
            s.first_line.hash(&mut h);
            s.line_count.hash(&mut h);
            s.table_rows.hash(&mut h);
            s.repeated_table_rows.hash(&mut h);
            if let Some(pieces) = &s.table_pieces {
                true.hash(&mut h);
                pieces.len().hash(&mut h);
                for piece in pieces {
                    piece.row.hash(&mut h);
                    piece.source_y.to_bits().hash(&mut h);
                    piece.top.to_bits().hash(&mut h);
                    piece.height.to_bits().hash(&mut h);
                    piece.first.hash(&mut h);
                    piece.last.hash(&mut h);
                    piece.cells.len().hash(&mut h);
                    for cell in &piece.cells {
                        cell.cell.row.hash(&mut h);
                        cell.cell.col.hash(&mut h);
                        if let Some(band) = cell.band {
                            true.hash(&mut h);
                            band.source_y.to_bits().hash(&mut h);
                            band.top.to_bits().hash(&mut h);
                            band.height.to_bits().hash(&mut h);
                        } else {
                            false.hash(&mut h);
                        }
                        cell.paragraphs.len().hash(&mut h);
                        for paragraph in &cell.paragraphs {
                            paragraph.paragraph.hash(&mut h);
                            paragraph.first_line.hash(&mut h);
                            paragraph.line_count.hash(&mut h);
                            paragraph.destination_y.to_bits().hash(&mut h);
                        }
                    }
                }
            } else {
                false.hash(&mut h);
            }
            s.height.to_bits().hash(&mut h);
            s.leading.to_bits().hash(&mut h);
            s.trailing.to_bits().hash(&mut h);
            match index.entries().iter().find(|e| e.id == s.block) {
                Some(entry) => {
                    let entry = pa.prepared_layout(s).unwrap_or(entry);
                    if !hash_entry(entry, &mut h) {
                        return None;
                    }
                    // The rendered list-marker glyphs (`•` / `2.`): a sibling
                    // insert renumbers a follower's marker without touching its
                    // own `para_version`, so fold the marker TEXT in too.
                    match &entry.marker {
                        Some((text, _)) => {
                            1u8.hash(&mut h);
                            text.hash(&mut h);
                        }
                        None => 0u8.hash(&mut h),
                    }
                }
                // A slice whose block vanished from the index is a pagination
                // desync — fold a stable sentinel so the version still moves.
                None => u64::MAX.hash(&mut h),
            }
            slices.push(PageSliceBand {
                top,
                bottom: top + s.height,
                content: h.finish(),
            });
        }
        Some(PageContentBands {
            frame,
            page_height: setup.page_height,
            slices,
        })
    }
}

/// One body slice of a page: where it sits on the paper, top to bottom, and
/// a fingerprint of everything drawn for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PageSliceBand {
    top: f32,
    bottom: f32,
    content: u64,
}

/// See [`DocQueryCore::page_content_bands`].
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PageContentBands {
    /// Everything that is not a body slice: paper, regions, fields, rules.
    frame: u64,
    pub(super) page_height: f32,
    slices: Vec<PageSliceBand>,
}

/// What differs between two pictures of a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PageChange {
    /// The same picture.
    None,
    /// Only the slices inside this stretch of the paper, top to bottom.
    Band(f32, f32),
    /// Anything else.
    Whole,
}

impl PageContentBands {
    /// How `after` differs from this picture. Slices that are the same at
    /// the same place before the first difference and after the last are
    /// left alone; the stretch between covers every slice that changed,
    /// moved, appeared or went away.
    pub(super) fn changed(&self, after: &Self) -> PageChange {
        let same_bits = |a: &PageSliceBand, b: &PageSliceBand| {
            a.top.to_bits() == b.top.to_bits()
                && a.bottom.to_bits() == b.bottom.to_bits()
                && a.content == b.content
        };
        if self.frame != after.frame || self.page_height.to_bits() != after.page_height.to_bits() {
            return PageChange::Whole;
        }
        let (old, new) = (&self.slices, &after.slices);
        let prefix = old
            .iter()
            .zip(new)
            .take_while(|(a, b)| same_bits(a, b))
            .count();
        if prefix == old.len() && prefix == new.len() {
            return PageChange::None;
        }
        let suffix = old[prefix..]
            .iter()
            .rev()
            .zip(new[prefix..].iter().rev())
            .take_while(|(a, b)| same_bits(a, b))
            .count();
        let differing = old[prefix..old.len() - suffix]
            .iter()
            .chain(&new[prefix..new.len() - suffix]);
        let (mut top, mut bottom) = (f32::INFINITY, f32::NEG_INFINITY);
        for slice in differing {
            top = top.min(slice.top);
            bottom = bottom.max(slice.bottom);
        }
        if top.is_finite() && bottom.is_finite() && top <= bottom {
            PageChange::Band(top, bottom)
        } else {
            PageChange::Whole
        }
    }
}

impl RichDocArea {
    /// Build the shared [`DocQueryCore`] over this widget's own
    /// `Rc`-held query ingredients — the ONE engine the widget's inherent paged
    /// queries, its `view_tx` / `build_paged_geometry` / `sync_layout`
    /// delegators, and (through the shared cells) the handle mirrors all run.
    pub(super) fn query_core(&self) -> DocQueryCore<'_> {
        DocQueryCore::new(DocQueryInputs::from(self), self.content_font_size())
    }

    pub(super) fn text_style(&self) -> TextStyle {
        self.query_core().text_style()
    }

    /// Bring the layout index up to date for the given content width.
    ///
    /// In PAGED mode the wrap width is the PAGE column width
    /// ([`PageSetup::column_width`]) — the widget's own `width` must NOT
    /// influence how text wraps (a page is a fixed canvas) — and the layout is
    /// then repaginated into the cached [`DocPageLayout`], which sources the
    /// inter-block gap from the index it is handed
    /// ([`DocLayoutIndex::block_gap`]) — the engine takes no gap argument, so a
    /// per-call value cannot disagree with the measured index.
    ///
    /// The body lives in [`DocQueryCore::sync_layout`] — the ONE
    /// engine the handle mirrors share — so the handle's sync-first freshness and
    /// the widget's paint sync are byte-identical.
    pub(super) fn sync_layout(&self, width: f32) {
        self.query_core().sync_layout(width)
    }

    /// The settled vertical scroll offset — the ONE untracked
    /// read of the [`ScrollController`]'s `offset.y` every event-time
    /// coordinate site uses (the seam builders, the a11y / cell-rect walks).
    /// Paint reads it via a TRACKED `get` instead (see [`Self::paint`]) so the
    /// scroll subtree re-subscribes to scroll; this `peek` never subscribes.
    pub(super) fn scroll_offset_y(&self) -> f32 {
        self.query_core().scroll_offset_y()
    }

    /// The [`DocViewTransform`] for the current frame (window `bounds` +
    /// the settled `scroll_y`) — the one place every coordinate site builds
    /// the seam it maps through. In PAGED mode this resolves the current page
    /// geometry; continuous mode is the linear seam.
    ///
    /// Delegates to the shared [`DocQueryCore::view_tx`] so widget
    /// paint and the handle's block-rect mirror map through the SAME seam.
    pub(super) fn view_tx(&self, bounds: Rect<Committed>) -> DocViewTransform {
        self.query_core().view_tx(bounds)
    }

    /// Resolve the current frame's [`PagedGeometry`] from the
    /// cached [`DocPageLayout`] + the model's [`PageSetup`]. Owned by value so
    /// the returned transform outlives the index / page-layout borrows.
    ///
    /// The body lives in [`DocQueryCore::build_paged_geometry`] so
    /// paint and every paged query resolve identical page / column geometry.
    pub(super) fn build_paged_geometry(
        &self,
        bounds: Rect<Committed>,
        page_gap: f32,
    ) -> Rc<PagedGeometry> {
        self.query_core().build_paged_geometry(bounds, page_gap)
    }

    /// Map a window-space point to a document caret (nearest block,
    /// hit-tested within it). `None` before the first paint.
    pub(super) fn caret_at_point(&self, pos: Point<Committed>) -> Option<DocCaret> {
        self.query_core().caret_at_point(pos)
    }

    /// The placed doc hit — see `DocQueryCore::placed_at_point`.
    pub(super) fn placed_at_point(&self, pos: Point<Committed>) -> Option<Placed<DocCaret>> {
        self.query_core().placed_at_point(pos)
    }

    /// **`at` standing at `affinity`, normalised** against its
    /// painted paragraph: [`openapp_text::Affinity::Upstream`] only where it
    /// is a different place than downstream (a direction boundary, a soft
    /// wrap). The keyboard's placed writes (→, End) go through it.
    pub(super) fn placed_doc(
        &self,
        at: DocCaret,
        affinity: openapp_text::Affinity,
    ) -> Placed<DocCaret> {
        if affinity == openapp_text::Affinity::Downstream {
            return Placed::down(at);
        }
        let geometry = self
            .layout_bounds
            .get()
            .filter(|_| self.presentation.get().is_paged())
            .map(|bounds| self.build_paged_geometry(bounds, self.presentation.get().page_gap()));
        let index = self.index.borrow();
        let original = index.entries().get(at.block);
        let actual = geometry
            .as_ref()
            .and_then(|geometry| {
                geometry.fragments_of(at.block).find_map(|slice| {
                    let entry = slice.entry(original?);
                    let shape = entry.shaped()?;
                    slice.owns_caret(shape, at.pos, affinity).then_some(entry)
                })
            })
            .or(original);
        let Some(shaped) = actual.and_then(|entry| entry.shaped()) else {
            return Placed::down(at);
        };
        Placed::new(
            at,
            shaped.placed_affinity(BytePos(at.pos.0.min(shaped.text_byte_len())), affinity),
        )
    }

    /// Clamp a WINDOW point strictly inside the widget's `bounds` (a half-pixel
    /// inset, so the clamped point lands on the content the transform maps
    /// rather than exactly on the bounding edge). Used by [`Self::drag_placed_at`]
    /// to pull an off-widget drag point back onto the resolvable content band.
    pub(super) fn clamp_point_into_content(
        pos: Point<Committed>,
        bounds: Rect<Committed>,
    ) -> Point<Committed> {
        let inset = 0.5_f32
            .min(bounds.size.width * 0.5)
            .min(bounds.size.height * 0.5);
        Point::new(
            pos.x.clamp(
                bounds.origin.x + inset,
                bounds.origin.x + bounds.size.width - inset,
            ),
            pos.y.clamp(
                bounds.origin.y + inset,
                bounds.origin.y + bounds.size.height - inset,
            ),
        )
    }

    /// The document-EDGE caret the pointer's `y` is dragging toward: the
    /// document START when the point is in the top half of `bounds`, else the
    /// document END. Total by construction — the ≥1-paragraph model invariant
    /// guarantees [`RichDocModel::clamp`] resolves a real paragraph position
    /// even for an atomic-block boundary or an over-long byte offset. The last
    /// resort of [`Self::drag_placed_at`] when even a bounds-clamped point does
    /// not resolve (an empty / degenerate layout).
    pub(super) fn doc_edge_caret_by_y(
        &self,
        pos: Point<Committed>,
        bounds: Rect<Committed>,
    ) -> DocCaret {
        let m = self.model.borrow_untracked();
        let toward_start = pos.y < bounds.origin.y + bounds.size.height * 0.5;
        if toward_start {
            m.clamp(DocCaret {
                block: 0,
                pos: BytePos(0),
            })
        } else {
            m.clamp(DocCaret {
                block: m.block_count().saturating_sub(1),
                pos: BytePos(usize::MAX),
            })
        }
    }

    /// The caret's rect in DOCUMENT space (pre-scroll, pre-padding).
    pub(super) fn caret_doc_rect(&self) -> Option<Rect<Content>> {
        self.caret_doc_rect_blocked().map(|(_, r)| r)
    }

    /// [`Self::caret_doc_rect`] paired with the caret's BLOCK index — the B1
    /// caret-geometry pipeline needs the block to resolve the paged fragment
    /// (the block-keyed seam anchors at the primary fragment, but a caret can
    /// sit on a split paragraph's page-2 tail).
    fn caret_doc_rect_blocked(&self) -> Option<(usize, Rect<Content>)> {
        self.handle()
            .caret_doc_rect_blocked_at(self.session.body_caret())
    }

    /// The committed caret's WINDOW rect + CONTENT-space scroll
    /// band through the CURRENT presentation transform — page-aware in paged
    /// mode (resolves the fragment the caret's visual line sits on). `None`
    /// before layout / when the caret block is absent or unshaped. The scroll-
    /// to-caret target and the CaretView / IME-anchor cache both read this.
    pub(super) fn caret_view_geometry(
        &self,
        bounds: Rect<Committed>,
    ) -> Option<(Rect<Committed>, (f32, f32))> {
        self.handle().caret_view_geometry(bounds)
    }

    /// The color bundle and the layout index for this frame's width — the
    /// input of every geometry read, resolved from the node's cascade.
    /// Idempotent: the declared viewport's extent (committed before the
    /// preparation) and the preparation both run it.
    pub(super) fn prepare_layout_index(
        &self,
        ctx: &openapp_widget::GeometryCtx<'_>,
        bounds: Rect<Committed>,
    ) {
        self.font_size.set_type_scale(&ctx.theme.type_scale);
        // Resolve the RichDocArea color bundle for this frame — BEFORE the
        // relayout below (text_style reads the cache; a palette change
        // flips the glyph color into every reshaped block). Card w3-04: every
        // field is a role of the painting node's theme (resolved on read by
        // `defaults::rich_doc_area`); increase-contrast reaches the document
        // through the adapted `surface` / `on_background` roles themselves.
        let mut theme = openapp_style::defaults::rich_doc_area(ctx.app_theme);
        // The block-outline PART's `color` wins over the theme-derived
        // default. Applied HERE, once, on top of the resolved bundle before it
        // is cached: every `th.block_outline` read (paint + event geometry)
        // then sees the resolved value. A bound `Signal` subscribes in THIS
        // preparation scope, so a retint re-prepares + repaints.
        theme.block_outline = self
            .block_outline_style
            .resolve_color(theme.block_outline, ctx.app_theme);
        // U5-19 — the table grid-line PART: its ink folds into the bundle the
        // same way, and its width is the doc layout index's ONE table-rule
        // input (every table relays out when it changes; each laid-out table
        // carries it to pagination, paint and hit-test).
        theme.table_rule = self
            .table_rule_style
            .resolve_color(theme.table_rule, ctx.app_theme);
        // The editor-ink PART folds the same way: every caret, selection and
        // find-band read of the bundle (body, cells, regions) sees it.
        theme.caret = self.ink_style.resolve_caret(theme.caret, ctx.app_theme);
        theme.selection = self
            .ink_style
            .resolve_selection(theme.selection, ctx.app_theme);
        theme.find_highlight = self
            .ink_style
            .resolve_find_highlight(theme.find_highlight, ctx.app_theme);
        self.index
            .borrow_mut()
            .set_table_rule_width(self.table_rule_style.resolve_thickness(TABLE_RULE_W));
        if *self.theme_cache.borrow() != theme {
            // A palette flip recolors the base style, which is a
            // layout-index GENERATION input — the next relayout
            // wholesale-flushes and reshapes every block.
            *self.theme_cache.borrow_mut() = theme;
        }
        self.take_window_direction(ctx.direction);
        self.sync_layout(bounds.size.width);
    }

    /// Page metrics share the same scroll-free stack as queries and paint.
    pub(super) fn content_extent(&self) -> f32 {
        if self.presentation.get().is_paged() {
            self.query_core().page_stack().extent()
        } else {
            DocViewTransform::widget_local(self.scroll_offset_y())
                .content_extent(&self.index.borrow())
        }
    }

    /// Keep the caret in view (scroll-to-caret): after a caret move,
    /// nudge `scroll_y` the minimal distance that brings the caret's
    /// row fully inside the viewport (with a one-caret-height margin at
    /// the bottom). Runs BEFORE the CaretView cache refresh — the cache
    /// reads the settled scroll.
    pub(super) fn caret_band(&self) -> Option<Rect<Content>> {
        self.handle().caret_band()
    }

    pub(super) fn publish_caret_band(&self) {
        crate::editor::reveal::reveal_caret(
            self.mounted.get(),
            &self.caret_follow,
            self.caret_band(),
            true,
        );
    }

    /// Hit-test a document-space point into a caret, hopping structural
    /// rows in the motion's direction — the shared tail of
    /// [`Self::move_vertical`] and the page jumps.
    pub(super) fn caret_at_doc_y(
        &self,
        x: f32,
        target_y: f32,
        down: bool,
        policy: editing::CaretEdgePolicy,
    ) -> Option<Placed<DocCaret>> {
        let index = self.index.borrow();
        let m = self.model.borrow_untracked();
        let total = index.total_height();
        if (target_y < 0.0 || target_y > total) && matches!(policy, editing::CaretEdgePolicy::Keep)
        {
            return None;
        }
        if target_y < 0.0 {
            return Some(Placed::down(m.clamp(DocCaret::start())));
        }
        if target_y > total {
            let p = m.prev_paragraph(m.block_count())?;
            return Some(Placed::down(DocCaret {
                block: p,
                pos: m.paragraph(p).len(),
            }));
        }
        let block = index.block_at_y(target_y)?;
        let entry = &index.entries()[block];
        Some(match entry.shaped() {
            Some(shaped) => {
                let local = Point::new(
                    x - entry.indent, // Preserve native negative coordinates during drag fallback.
                    (target_y - entry.y).clamp(0.0, entry.height.max(0.0)),
                );
                // w5-141b2 — the placed hit.
                let (byte, affinity) = openapp_text::hit_test_paragraph_placed(shaped, local);
                Placed::new(
                    DocCaret {
                        block,
                        pos: BytePos(byte),
                    },
                    affinity,
                )
            }
            None => match if down {
                m.next_paragraph(block)
            } else {
                m.prev_paragraph(block)
            } {
                Some(p) => Placed::down(DocCaret {
                    block: p,
                    pos: if down {
                        BytePos(0)
                    } else {
                        m.paragraph(p).len()
                    },
                }),
                None => return None,
            },
        })
    }

    /// **The ONE display-box geometry of embed `block`** (see
    /// [`EmbedFrame`]): the window-space box the view paints, the band its
    /// row laid out in, and the zoom. Continuous: the block's window origin
    /// and the continuous wrap. Paged: the primary fragment's column band
    /// divided back by the zoom into text units (the band the paged paint
    /// hands [`embed_box`]) and the text box scaled out from the fragment's
    /// window origin. `None` for a non-embed or unplaced block.
    pub(super) fn embed_frame(&self, block: usize) -> Option<EmbedFrame> {
        self.handle()
            .with_geometry_query(|core| core.embed_frame(block))
    }

    /// Test-support observation of the retained prepared composition paragraph.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn preedit_paragraph_for_test(&self) -> Option<Rc<LaidOutParagraph>> {
        self.preedit_cache
            .borrow()
            .last_value()
            .map(|value| Rc::clone(&value.shaped))
    }

    /// Shared-model accessor for tests.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn model_rc_for_test(&self) -> openapp_text::SharedRichDocModel {
        self.model.external_handle()
    }

    /// The number of undo steps currently recorded (asserts a committed
    /// cell-edit session is exactly ONE step, and a no-mutation session none).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn undo_len_for_test(&self) -> usize {
        self.history.borrow().undo_len()
    }

    /// The shared story-anchored IME preedit `(text, cursor)`, or `None`.
    /// Body and live-cell editing use this one off-model composition owner;
    /// the current stable session determines its text projection and caret,
    /// so a cell composition cannot leave a ghost at the parked body caret.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn preedit_for_test(&self) -> Option<(String, Option<(usize, usize)>)> {
        self.preedit.snapshot()
    }

    /// Current (validated) atomic-block selection for tests.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selected_block_for_test(&self) -> Option<usize> {
        self.selected_atomic()
    }

    // The former full_damage counter accessor is retired. Repaint tests
    // observe the actual Runtime damage and framebuffer through the mount.

    /// The live text selection as a normalized `(start, end)` pair for
    /// tests (`None` when the caret is collapsed) — the observable that
    /// pins the select-as-unit convention: a click on an
    /// inline object leaves a selection spanning exactly its `U+FFFC`
    /// char.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn selection_for_test(&self) -> Option<(DocCaret, DocCaret)> {
        self.selection()
    }

    /// Test-support: the content extent the declared viewport
    /// commits (`content_extent`, page-aware), for a DETACHED fixture that
    /// stands in for the runtime's extent commit.
    #[doc(hidden)]
    #[cfg(any(test, feature = "__test-support"))]
    pub fn scroll_extent_for_test(&self) -> f32 {
        if !self.query_core().ordinary_layout_allowed() {
            return 0.0;
        }
        self.content_extent()
    }

    /// **Test surface.** A snapshot of the `DocViewTransform` seam's
    /// outputs for `block` — its window-absolute + widget-local text origins
    /// and its scroll-independent content band — paired with the raw index
    /// geometry (`entry.y` / `height` / `indent`), the settled `scroll_y`, and
    /// the window `bounds` they were derived from, so a parity witness can
    /// assert the seam equals the legacy linear formula WITHOUT reaching the
    /// private struct. `None` before geometry preparation or for an out-of-range
    /// block.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn view_transform_probe_for_test(&self, block: usize) -> Option<ViewTransformProbe> {
        if !self.query_core().ordinary_layout_allowed() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        self.sync_layout(bounds.size.width);
        let index = self.index.borrow();
        let entry = index.entries().get(block)?;
        let tx = self.view_tx(bounds);
        let window_origin = tx.entry_window_origin(entry);
        let local_origin = tx.entry_local_origin(entry);
        let (content_top, content_bottom) = tx.entry_content_band(entry);
        Some(ViewTransformProbe {
            window_origin,
            local_origin,
            content_top,
            content_bottom,
            entry_y: entry.y,
            entry_height: entry.height,
            entry_indent: entry.indent,
            scroll_y: self.scroll_offset_y(),
            bounds,
        })
    }

    /// **Test surface.** The seam's window→doc hit resolution: the
    /// `(block, raw block-local point)` a WINDOW point maps to. `None` before
    /// the first paint or when no block's row covers the point.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn view_hit_for_test(&self, pos: Point<Committed>) -> Option<(usize, Point<Local>)> {
        if !self.query_core().ordinary_layout_allowed() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        self.sync_layout(bounds.size.width);
        let index = self.index.borrow();
        self.view_tx(bounds).hit(&index, pos)
    }

    /// **Test surface.** The seam's full painted extent (content + top
    /// & bottom padding) — the scroll-range denominator.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn view_content_extent_for_test(&self) -> f32 {
        if !self.query_core().ordinary_layout_allowed() {
            return 0.0;
        }
        self.content_extent()
    }

    /// **Test surface.** The seam's visible-block cull range for a
    /// viewport of height `viewport_h` (the `scroll_y − PAD` content band paint
    /// + a11y geometry walk). Empty before the first paint.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn view_visible_blocks_for_test(&self, viewport_h: f32) -> std::ops::Range<usize> {
        if !self.query_core().ordinary_layout_allowed() {
            return 0..0;
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return 0..0;
        };
        self.sync_layout(bounds.size.width);
        let index = self.index.borrow();
        self.view_tx(bounds).visible_blocks(&index, viewport_h)
    }

    /// **Test surface.** Whether the widget is in PAGED presentation.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn presentation_is_paged_for_test(&self) -> bool {
        self.presentation.get().is_paged()
    }

    /// **Test surface.** Resolve a WINDOW point to a document caret
    /// through the SAME `caret_at_point` a `MouseDown` runs (paged or
    /// continuous). `None` before the first paint.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn caret_at_point_for_test(&self, pos: Point<Committed>) -> Option<DocCaret> {
        self.caret_at_point(pos)
    }

    /// **Test surface.** Resolve a WINDOW point through the TOTAL
    /// selection-drag resolver `Self::drag_placed_at` — the exact path the
    /// dragging `MouseMove` arm runs. `Some` for every point once the widget
    /// has painted (clamping an off-widget point into the content band, then to
    /// the document edge as a last resort); `None` only before the first paint.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn drag_caret_at_for_test(&self, pos: Point<Committed>) -> Option<DocCaret> {
        if !self.query_core().ordinary_layout_allowed() {
            return None;
        }
        self.drag_placed_at(pos).map(|p| p.at)
    }

    /// **Test surface.** The document-edge caret the drag resolver's
    /// last-resort fallback returns for `pos` (start in the top half of the
    /// last painted bounds, end below it). `None` before the first paint.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn doc_edge_caret_by_y_for_test(&self, pos: Point<Committed>) -> Option<DocCaret> {
        if !self.query_core().ordinary_layout_allowed() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        Some(self.doc_edge_caret_by_y(pos, bounds))
    }

    /// The table cell a WINDOW point resolves to inside table `block`, or `None`
    /// (a click more than `EDGE_SLOP` below the grid's bottom edge, or
    /// off the block entirely). The exact seam the below-table hit-test bound
    /// lives on — a test reads it directly so the never-a-dead-zone /
    /// reject-the-overshoot contract is pinned without racing the pointer-event
    /// routing (edge-drag arming, block-band attribution) around it.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn cell_addr_at_point_for_test(
        &self,
        block: usize,
        pos: Point<Committed>,
    ) -> Option<CellAddr> {
        if !self.query_core().ordinary_layout_allowed() {
            return None;
        }
        self.cell_addr_in_block(block, pos)
    }

    /// **Test surface.** The cell-flat byte offset a WINDOW point
    /// resolves to inside cell `addr` of table `block` — the SAME hit-test the
    /// in-cell caret seat / text drag runs (`Self::cell_offset_at_point`). A
    /// test scans for the pixel that maps to a given offset so its drag targets
    /// a real character boundary without hard-coding shaped geometry.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn cell_offset_at_point_for_test(
        &self,
        block: usize,
        addr: CellAddr,
        pos: Point<Committed>,
    ) -> usize {
        if !self.query_core().ordinary_layout_allowed() {
            return 0;
        }
        self.cell_offset_at_point(block, addr, pos)
    }

    /// **Test surface.** The number of carved pages (PAGED mode);
    /// `0` before the first paint / in continuous mode.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn paged_page_count_for_test(&self) -> usize {
        if !self.query_core().ordinary_layout_allowed() {
            return 0;
        }
        if let Some(bounds) = self.layout_bounds.get() {
            self.sync_layout(bounds.size.width);
        }
        self.page_layout.borrow().pages().len()
    }

    /// **Test surface.** The window-space rect of page `page`
    /// (centered / left-padded, scroll-shifted) — the geometry the paged paint
    /// fills. `None` before geometry preparation or for an out-of-range page.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn paged_page_card_rect_for_test(&self, page: usize) -> Option<Rect<Committed>> {
        if !self.query_core().ordinary_layout_allowed() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        self.sync_layout(bounds.size.width);
        let geom = self.build_paged_geometry(bounds, self.presentation.get().page_gap());
        if page >= geom.pages.len() {
            return None;
        }
        Some(Rect {
            origin: Point::new(geom.pages[page].card_left, geom.card_top_window(page)),
            size: Size {
                width: geom.pages[page].setup.page_width,
                height: geom.pages[page].setup.page_height,
            },
        })
    }

    /// Test-only access to the actual canonical paragraph projection.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn projected_text_rects_for_test(
        &self,
        block: usize,
        rects: &[Rect<Local>],
    ) -> Vec<Rect<Committed>> {
        if !self.query_core().ordinary_layout_allowed() {
            return Vec::new();
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return Vec::new();
        };
        self.sync_layout(bounds.size.width);
        let index = self.index.borrow();
        let Some(entry) = index.entries().get(block) else {
            return Vec::new();
        };
        let Some(shaped) = entry.shaped() else {
            return Vec::new();
        };
        self.view_tx(bounds)
            .text_rects_to_view(block, entry, shaped, rects)
    }

    /// Test-only access to the atomic entry affine and its local-frame result.
    #[cfg(any(test, feature = "__test-support"))]
    pub fn projected_entry_rect_for_test(
        &self,
        block: usize,
        rect: Rect<Local>,
    ) -> Option<(Rect<Committed>, Rect<Local>)> {
        if !self.query_core().ordinary_layout_allowed() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        self.sync_layout(bounds.size.width);
        let index = self.index.borrow();
        let entry = index.entries().get(block)?;
        let view = self.view_tx(bounds);
        Some((
            view.entry_rect_to_view(entry, rect),
            view.entry_rect_to_local(entry, rect),
        ))
    }

    /// **Test surface.** Every placed fragment of `block`, in document
    /// order (page/column ascending), with its window paint geometry — the
    /// substrate for the paged placement / continuation-alignment witnesses.
    /// Empty before the first paint, in continuous mode, or for an unplaced
    /// block (e.g. a break).
    #[cfg(any(test, feature = "__test-support"))]
    pub fn paged_block_fragments_for_test(&self, block: usize) -> Vec<PagedFragmentProbe> {
        if !self.query_core().ordinary_layout_allowed() {
            return Vec::new();
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return Vec::new();
        };
        if !self.presentation.get().is_paged() {
            return Vec::new();
        }
        self.sync_layout(bounds.size.width);
        let geom = self.build_paged_geometry(bounds, self.presentation.get().page_gap());
        let index = self.index.borrow();
        let mut out = Vec::new();
        for (p, page) in geom.pages.iter().enumerate() {
            for slice in page.slices.iter().filter(|s| s.block_index == block) {
                let Some(col_origin) = geom.slice_window_origin(slice) else {
                    continue;
                };
                let entry = match index.entries().get(block) {
                    Some(e) => slice.entry(e),
                    None => continue,
                };
                let slice_top_win = col_origin.y + slice.col_top;
                // Mirror the production `hit()` guard: a `line_count == 0`
                // fragment (atomic block / weightless empty paragraph) has NO
                // line structure — `line_box(0)` asserts on a zero-line shaped
                // paragraph, so introspecting a weightless slice must NOT call
                // it (__test-support hardening, A3 verifier finding).
                let first_line_top = entry
                    .shaped()
                    .map(|shape| slice.text_top(shape))
                    .unwrap_or(0.0);
                // Zoom chip: `indent` / `first_line_top` are TEXT-space —
                // scale into the post-zoom window frame the probe reports
                // (mirrors the production canvas transform).
                let z = geom.zoom;
                let first_line_top = first_line_top * z;
                let paint_origin = Point::new(
                    col_origin.x + entry.indent * z,
                    slice_top_win - first_line_top,
                );
                out.push(PagedFragmentProbe {
                    page: p,
                    column: slice.column,
                    first_line: slice.first_line,
                    line_count: slice.line_count,
                    paint_origin,
                    clip_top_window: slice_top_win,
                    clip_height: slice.height,
                    first_line_top,
                });
            }
        }
        out
    }

    /// The live document base font (logical px, before the reading scale).
    ///
    /// Its store is the handle-shared source [`Self::font_size`]; that source
    /// is the widget's DECLARED `font_size` — the base slot the `Styled`
    /// builder writes — mirrored into it as the same reactive handle (never a
    /// copied value) before every read.
    pub(super) fn content_font_size(&self) -> f32 {
        if let Some(declared) = self.style_properties().and_then(|p| p.font_size.clone()) {
            self.font_size.set_source(declared);
        }
        self.font_size.get()
    }
}

#[cfg(test)]
#[path = "query_tests.rs"]
mod rda_wave_b_7b_core_runtime;

impl DocQueryCore<'_> {
    /// Proofing uses the same native region/table/body hit projections as input.
    pub(super) fn proofing_at_point(&self, pos: Point<Committed>) -> Option<usize> {
        if !self.ordinary_layout_allowed() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        if !bounds.contains(pos) {
            return None;
        }
        if let Some((address, _)) = self.region_hit(
            bounds,
            pos,
            &super::preedit_cache::PreeditPublication::Committed,
            None,
        ) {
            return self.model.borrow_untracked().proofing_offset(address);
        }
        self.sync_layout(bounds.size.width);
        {
            let index = self.index.borrow();
            let tx = self.view_tx(bounds);
            if let Some(block) = tx.block_at(&index, pos) {
                let entry = index.entries().get(block)?;
                if let Some(addr) = tx.cell_addr(entry, pos, index.window_direction()) {
                    let placed = tx.cell_placed(entry, addr, pos);
                    let model = self.model.borrow_untracked();
                    let address = model.address_of(openapp_text::ResolvedDocAddress::Cell {
                        caret: openapp_text::CellCaret::new(
                            block,
                            addr.row,
                            addr.col,
                            BytePos(placed.at),
                        ),
                        affinity: placed.affinity,
                    })?;
                    return model.proofing_offset(address);
                }
            }
        }
        let caret = self.caret_at_point(pos)?;
        let model = self.model.borrow_untracked();
        let address = model.address_of(openapp_text::ResolvedDocAddress::Document {
            caret,
            affinity: openapp_text::Affinity::Downstream,
        })?;
        model.proofing_offset(address)
    }
}

impl DocQueryCore<'_> {
    pub(super) fn prepared_table_fragments(
        &self,
        block: BlockId,
    ) -> Vec<Rc<PreparedTableFragment>> {
        if self.model.try_borrow_untracked().is_err()
            || self.index.try_borrow_mut().is_err()
            || self.page_layout.try_borrow_mut().is_err()
        {
            return Vec::new();
        }
        if !self.ordinary_layout_allowed() {
            return Vec::new();
        }
        let Some(bounds) = self.layout_bounds.get() else {
            return Vec::new();
        };
        self.sync_layout(bounds.size.width);
        let tx = self.view_tx(bounds);
        let index = self.index.borrow();
        let Some((at, entry)) = index
            .entries()
            .iter()
            .enumerate()
            .find(|(_, e)| e.id == block)
        else {
            return Vec::new();
        };
        match tx {
            DocViewTransform::Paged(view) => {
                let geom = &view.geometry;
                geom.fragments_of(at)
                    .filter_map(|slice| {
                        let rect = geom.fragment_local_rect(slice)?;
                        let clip = super::content::table_fragment_clip(
                            rect,
                            slice.native_setup.clone(),
                            slice.column,
                            geom.zoom,
                            slice.entry(entry),
                        );
                        PreparedTableFragment::capture(
                            slice.entry(entry),
                            Some(slice.clone()),
                            rect.origin,
                            geom.zoom,
                            clip,
                            index.window_direction(),
                            (
                                self.model.revision(),
                                Some(geom.prepared_generation),
                                index.prepared_resource_fingerprint(),
                            ),
                        )
                    })
                    .collect()
            }
            DocViewTransform::Continuous { .. } => {
                let (top, _bottom) = tx.entry_content_band(entry);
                PreparedTableFragment::capture(
                    entry,
                    None,
                    Point::new(PAD, top - tx.scroll_y()),
                    1.0,
                    Rect::new(
                        PAD,
                        0.0,
                        self.wrap_width(bounds.size.width),
                        bounds.size.height,
                    ),
                    index.window_direction(),
                    (
                        self.model.revision(),
                        None,
                        index.prepared_resource_fingerprint(),
                    ),
                )
                .into_iter()
                .collect()
            }
        }
    }
}

impl DocQueryCore<'_> {
    pub(super) fn embed_frame(&self, block: usize) -> Option<EmbedFrame> {
        let bounds = self.layout_bounds.get()?;
        let (display, placement) = {
            let m = self.model.borrow_untracked();
            let e = m.blocks().nth(block)?.as_embed()?;
            (e.display(), e.placement())
        };
        if !self.ordinary_layout_allowed() {
            return None;
        }
        self.sync_layout(bounds.size.width);
        let tx = self.view_tx(bounds);
        let index = self.index.borrow();
        let entry = index.entries().get(block)?;
        let origin = tx.entry_window_origin(entry);
        let (wrap, height, zoom) = match &tx {
            DocViewTransform::Continuous { .. } => {
                (self.wrap_width(bounds.size.width), entry.height, 1.0)
            }
            DocViewTransform::Paged(g) => {
                let slice = g.primary.get(&entry.id)?;
                let col = Some(slice.column_rect)?;
                (col.size.width / g.zoom, slice.height / g.zoom, g.zoom)
            }
        };
        let prepared = match &tx {
            DocViewTransform::Paged(g) => g.primary.get(&entry.id).map(|slice| slice.entry(entry)),
            _ => Some(entry),
        }?;
        let display = prepared.embed_size.or(display);
        let width = display.map_or(wrap, |size| size.width.min(wrap).max(1.0));
        let x_offset = placement.resolved_offset(wrap, width, index.window_direction());
        let text: Rect<Committed> =
            embed_box(Point::new(0.0, 0.0), wrap, display, x_offset, height);
        Some(EmbedFrame {
            rect: Rect {
                origin: Point::new(
                    origin.x + text.origin.x * zoom,
                    origin.y + text.origin.y * zoom,
                ),
                size: Size {
                    width: text.size.width * zoom,
                    height: text.size.height * zoom,
                },
            },
            origin_x: origin.x,
            wrap,
            zoom,
        })
    }
}

#[cfg(test)]
mod query_inputs_tests {
    use super::*;
    #[test]
    fn detached_widget_and_handle_share_dependencies_but_keep_lexical_query_ownership() {
        crate::test_worker::on_main(|| {
            use openapp_widget::Styled as _;
            let area = crate::rich_doc_area().font_size(27.0);
            let handle = area.handle();
            let widget = area.query_core();
            let mut query = handle.query_core();
            assert_eq!(widget.font_size, query.font_size);
            assert!(Rc::ptr_eq(widget.index, query.index));
            assert!(Rc::ptr_eq(widget.page_layout, query.page_layout));
            assert!(Rc::ptr_eq(widget.preedit_cache, query.preedit_cache));
            assert!(Rc::ptr_eq(widget.table_occurrence, query.table_occurrence));
            assert!(Rc::ptr_eq(widget.object_renderer, query.object_renderer));
            query.preparation_owner = true;
            assert!(!widget.preparation_owner);
            assert!(
                !handle.query_core().preparation_owner,
                "preparation ownership belongs to the lexical query"
            );
            assert!(query.accepted_query_view.is_none());
        });
    }
}
