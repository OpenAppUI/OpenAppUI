//! True current caret/AX geometry with a separate physical ink clip.
use super::current_cell_overlay::PreparedCurrentCell;
use super::*;

impl<S: Copy> DocViewTransform<S> {
    /// The native rectangle remains valid when every physical pixel is clipped.
    /// Its separate clip is used for caret ink/reveal; never turn that genuine
    /// native position into None, a fake on-paper point or a new physical page.
    pub(super) fn current_cell_native_rect(
        &self,
        entry: &BlockLayout,
        current: &PreparedCurrentCell,
        paragraph: usize,
        byte: usize,
        affinity: openapp_text::Affinity,
        native: Rect<Local>,
    ) -> Option<(Rect<S>, Option<Rect<S>>)> {
        if current.block != entry.id {
            return None;
        }
        match self {
            Self::Paged(geometry) => {
                let (place, projection) =
                    current.paragraph_caret(paragraph, byte, affinity, geometry.occurrence)?;
                let block = geometry.primary.get(&entry.id)?.block_index;
                let slice = geometry
                    .pages
                    .get(place.page)?
                    .slices
                    .iter()
                    .find(|slice| slice.block_index == block && slice.column == place.column)?;
                let column = geometry.slice_window_origin(slice)?;
                let column_rect = Some(slice.column_rect)?;
                let rectangle =
                    projection.to_view(column, slice.col_top, entry.indent, native, geometry.zoom);
                // Coordinate overflow is an unavailable projection, distinct
                // from a valid native rect whose physical ink clip is empty.
                if !finite_native_rectangle(rectangle) {
                    return None;
                }
                let parent = Rect::new(
                    column.x,
                    column.y + slice.col_top,
                    column_rect.size.width,
                    slice.height,
                );
                let parent = super::content::table_fragment_clip(
                    parent,
                    slice.native_setup.clone(),
                    slice.column,
                    geometry.zoom,
                    slice.entry(entry),
                );
                let table = Point::new(
                    column.x + entry.indent * geometry.zoom,
                    column.y + slice.col_top,
                );
                let page = geometry.pages.get(place.page)?;
                let paper = Rect::new(
                    page.card_left,
                    geometry.card_top_window(place.page),
                    page.setup.page_width,
                    page.setup.page_height,
                );
                let clip = projection
                    .physical_row_clip(parent, table, geometry.zoom)
                    .and_then(|band| band.intersection(paper));
                Some((rectangle, clip))
            }
            Self::Continuous { .. } => {
                let BlockLayoutKind::Table(rows) = &entry.kind else {
                    return None;
                };
                let original = rows.get(current.addr.row as usize)?;
                let source = &current.cell;
                let paragraph = source.paras.get(paragraph)?;
                let slot = self.entry_rect_to_view(
                    entry,
                    Rect::new(
                        source.display_x(),
                        original.top,
                        source.display_width(),
                        source.display_height(original.height),
                    ),
                );
                let zoom = self.zoom();
                let rectangle = Rect::new(
                    slot.origin.x
                        + (source.content_insets().left + (paragraph.indent + native.origin.x))
                            * zoom,
                    slot.origin.y
                        + (source.content_insets().top
                            + (source.content_origin + paragraph.y + native.origin.y))
                            * zoom,
                    native.size.width * zoom,
                    native.size.height * zoom,
                );
                finite_native_rectangle(rectangle).then_some((rectangle, Some(self.bounds())))
            }
        }
    }
    pub(super) fn current_cell_native_rect_local(
        &self,
        entry: &BlockLayout,
        current: &PreparedCurrentCell,
        paragraph: usize,
        byte: usize,
        affinity: openapp_text::Affinity,
        native: Rect<Local>,
    ) -> Option<(Rect<Local>, Option<Rect<Local>>)> {
        let (rectangle, clip) =
            self.current_cell_native_rect(entry, current, paragraph, byte, affinity, native)?;
        let local = |rect: Rect<S>| {
            Rect::new(
                rect.origin.x - self.bounds().origin.x,
                rect.origin.y - self.bounds().origin.y,
                rect.size.width,
                rect.size.height,
            )
        };
        Some((local(rectangle), clip.map(local)))
    }
}
/// Quiet reveal is distinct from CaretView/IME validity. Apply only in paged
/// current-cell reveal: a caret still on its real paper but outside the
/// viewport must retain ordinary reveal, so clip never includes viewport crop.
pub(super) fn current_caret_fits_paper<S: Copy>(rectangle: Rect<S>, clip: Option<Rect<S>>) -> bool {
    clip.is_some_and(|clip| {
        rectangle.origin.x >= clip.origin.x
            && rectangle.origin.y >= clip.origin.y
            && rectangle.origin.x + rectangle.size.width <= clip.origin.x + clip.size.width
            && rectangle.origin.y + rectangle.size.height <= clip.origin.y + clip.size.height
    })
}

fn finite_native_rectangle<S: Copy>(rectangle: Rect<S>) -> bool {
    [
        rectangle.origin.x,
        rectangle.origin.y,
        rectangle.size.width,
        rectangle.size.height,
    ]
    .iter()
    .all(|value| value.is_finite())
        && rectangle.size.width >= 0.0
        && rectangle.size.height >= 0.0
}

impl RichDocAreaHandle {
    /// Project one already admitted native value. No metadata callback,
    /// ordinary resync, shape or object measure is permitted in this helper.
    pub(super) fn prepared_cell_caret_local(
        &self,
        bounds: Rect<Committed>,
        prepared: &super::preedit_cache::PreparedPreeditParagraph,
        caret: usize,
    ) -> Option<(Rect<Local>, Option<Rect<Local>>)> {
        let super::preedit_cache::PreparedPreeditScope::Cell(current) = &prepared.scope else {
            return None;
        };
        let tx = self.query_core().view_tx_for_preedit(bounds, prepared)?;
        let index = self.index.borrow();
        let entry = index
            .entries()
            .iter()
            .find(|entry| entry.id == current.block)?;
        let actual = if self.presentation.get().is_paged() {
            let DocViewTransform::Paged(geometry) = &tx else {
                return None;
            };
            Some(
                current
                    .paragraph_caret(
                        current.paragraph,
                        caret,
                        openapp_text::Affinity::Downstream,
                        geometry.occurrence,
                    )?
                    .1,
            )
        } else {
            None
        };
        let shaped = actual
            .as_ref()
            .map_or(prepared.shaped.as_ref(), |projection| projection.shaped);
        let pos = BytePos(caret.min(shaped.text_byte_len()));
        let affinity = openapp_text::Affinity::Downstream;
        let mut native = shaped.caret_rect_at(pos, affinity);
        let (top, height) = shaped
            .line_box_for_byte_at(pos, affinity)
            .unwrap_or((native.origin.y, native.size.height));
        native.origin.y = top;
        native.size.height = height.max(4.0);
        native.size.width = self.caret_width.get()?;
        tx.current_cell_native_rect_local(
            entry,
            current,
            current.paragraph,
            caret,
            affinity,
            native,
        )
    }
    pub(super) fn cell_local_to_content(&self, rectangle: Rect<Local>) -> Rect<Content> {
        Rect::new(
            rectangle.origin.x + self.query_core().scroll_offset_x(),
            rectangle.origin.y + self.query_core().scroll_offset_y(),
            rectangle.size.width,
            rectangle.size.height,
        )
    }
}
