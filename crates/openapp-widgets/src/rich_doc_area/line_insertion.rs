//! Revision-valid boundaries over the existing native shape and view owners.
use super::*;
use openapp_text::{DocBlock, DocSelection, DocTransactionError, DocTransactionOutcome};
use std::rc::Weak;

/// An immutable boundary in an actual placed native body paragraph.
/// It retains neither the editor nor its shaped paragraph or page geometry.
#[derive(Clone)]
pub struct DocLineTarget {
    owner: Weak<session::DocEditSession>,
    revision: u64,
    block: BlockId,
    byte: BytePos,
    line: usize,
    rect: Rect<Committed>,
    page_column: Option<(usize, u32)>,
    shape: Weak<LaidOutParagraph>,
    view: LineViewReceipt,
}
impl DocLineTarget {
    /// Original paragraph identity, independent of its current block index.
    pub fn block(&self) -> BlockId {
        self.block
    }
    /// UTF-8 boundary supplied by the native visual line range.
    pub fn byte(&self) -> BytePos {
        self.byte
    }
    /// Actual placed line band in window coordinates.
    pub fn line_rect(&self) -> Rect<Committed> {
        self.rect
    }
    /// Physical page and column, or None for continuous presentation.
    pub fn page_column(&self) -> Option<(usize, u32)> {
        self.page_column
    }
}

#[derive(Clone)]
enum LineViewReceipt {
    Continuous {
        bounds: Rect<Committed>,
        scroll_y: f32,
        style: TextStyle,
        wrap: f32,
    },
    Paged(Weak<PagedGeometry>),
}
impl LineViewReceipt {
    fn capture(view: &DocViewTransform, core: &DocQueryCore<'_>) -> Self {
        match view {
            DocViewTransform::Continuous { bounds, scroll_y } => Self::Continuous {
                bounds: *bounds,
                scroll_y: *scroll_y,
                style: core.text_style(),
                wrap: core.wrap_width(bounds.size.width),
            },
            DocViewTransform::Paged(geometry) => Self::Paged(Rc::downgrade(&geometry.geometry)),
        }
    }
    fn matches(&self, view: &DocViewTransform, core: &DocQueryCore<'_>) -> bool {
        match (self, view) {
            (
                Self::Continuous {
                    bounds,
                    scroll_y,
                    style,
                    wrap,
                },
                DocViewTransform::Continuous {
                    bounds: current,
                    scroll_y: offset,
                },
            ) => {
                bounds == current
                    && scroll_y == offset
                    && *style == core.text_style()
                    && *wrap == core.wrap_width(current.size.width)
            }
            (Self::Paged(old), DocViewTransform::Paged(current)) => {
                old.ptr_eq(&Rc::downgrade(&current.geometry))
            }
            _ => false,
        }
    }
}

/// Refusals specific to native line insertion; normal edit gates and revision
/// errors retain the existing DocTransactionError vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DocLineTargetError {
    /// The target belongs to another editor or its current layout changed.
    StaleLayout,
    /// The source is missing or is neither an embed nor a table.
    InvalidSource,
    /// Composition or a pointer operation is in progress.
    InputBusy,
    /// Whole-cell grid selection cannot be restored by addressed text history.
    InvalidSelection,
}

impl std::fmt::Display for DocLineTargetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::StaleLayout => "the line target belongs to another editor or a changed layout",
            Self::InvalidSource => "the source is missing or is neither an embed nor a table",
            Self::InputBusy => "finish composition or pointer input first",
            Self::InvalidSelection => {
                "a whole-cell grid selection cannot be restored by text history"
            }
        })
    }
}

impl std::error::Error for DocLineTargetError {}

fn contains(rect: Rect<Committed>, point: Point<Committed>) -> bool {
    point.x >= rect.origin.x
        && point.x < rect.origin.x + rect.size.width
        && point.y >= rect.origin.y
        && point.y < rect.origin.y + rect.size.height
}

impl RichDocAreaHandle {
    fn line_query_ready(&self) -> bool {
        self.query_core().ordinary_layout_allowed()
            && self.index.try_borrow_mut().is_ok()
            && self.page_layout.try_borrow_mut().is_ok()
            && self.paged_geom_cache.try_borrow_mut().is_ok()
            && self.embeds.try_borrow().is_ok()
            && self.object_renderer.try_borrow().is_ok()
    }
    /// Resolve the nearest top/bottom boundary within an occupied native line
    /// band. Gaps, atomics, tables and points outside the viewport return None.
    /// An equal distance chooses the leading boundary. Newlines stay in the
    /// prefix when the selected boundary is the line's trailing edge.
    pub fn line_insertion_target_at(&self, point: Point<Committed>) -> Option<DocLineTarget> {
        if self.session.region_edit_active() {
            return None;
        }
        if !point.x.is_finite() || !point.y.is_finite() {
            return None;
        }
        if !self.line_query_ready() {
            return None;
        }
        let bounds = self.layout_bounds.get()?;
        if !contains(bounds, point) {
            return None;
        }
        let model = self.model.try_borrow_untracked().ok()?;
        let revision = model.version();
        let core = self.query_core();
        core.sync_layout(bounds.size.width);
        let view = core.view_tx(bounds);
        let index = self.index.borrow();
        let block = view.block_at(&index, point)?;
        let original = index.entries().get(block)?;
        let entry = match &view {
            DocViewTransform::Paged(geometry) => geometry.resolve(point)?.3.entry(original),
            _ => original,
        };
        let shape = entry.shaped()?;
        if model
            .block(block)
            .as_paragraph()
            .is_none_or(|p| p.id() != entry.id)
        {
            return None;
        }
        let (lines, physical) = match &view {
            DocViewTransform::Continuous { .. } => (0..shape.line_count(), None),
            DocViewTransform::Paged(geometry) => {
                let (page, column, _, fragment) = geometry.resolve(point)?;
                let origin = geometry.slice_window_origin(fragment)?;
                let column_rect = fragment.column_rect;
                let band = Rect::new(
                    origin.x,
                    origin.y + fragment.col_top,
                    column_rect.size.width,
                    fragment.height,
                );
                if fragment.block_index != block
                    || fragment.line_count == 0
                    || !contains(band, point)
                {
                    return None;
                }
                (
                    fragment.first_line..fragment.first_line + fragment.line_count,
                    Some((page, column)),
                )
            }
        };
        // Native line boxes own vertical boundaries. The existing view seam
        // supplies the projection and fragment clipping, including RTL/zoom.
        for line in lines {
            let (top, height) = shape.line_box(line);
            let width = match (&view, physical) {
                (DocViewTransform::Paged(geometry), Some((page, column))) => {
                    geometry.pages[page]
                        .slices
                        .iter()
                        .find(|slice| slice.block_index == block && slice.column == column)?
                        .column_rect
                        .size
                        .width
                        / geometry.zoom
                }
                _ => core.wrap_width(bounds.size.width),
            };
            let native = Rect::new(-entry.indent, top, width, height);
            for rect in view.text_rects_to_view(block, entry, shape, &[native]) {
                if !contains(rect, point) {
                    continue;
                }
                let bytes = shape.line_range(line);
                let byte = if point.y - rect.origin.y <= rect.size.height * 0.5 {
                    bytes.start
                } else {
                    bytes.end
                };
                return Some(DocLineTarget {
                    owner: Rc::downgrade(&self.session),
                    revision,
                    block: entry.id,
                    byte: BytePos(byte),
                    line,
                    rect,
                    page_column: physical,
                    shape: Rc::downgrade(shape),
                    view: LineViewReceipt::capture(&view, &core),
                });
            }
        }
        None
    }

    /// Move one original embed/table to a still-current visual-line boundary.
    /// An interior boundary splits through the existing native primitive; the
    /// complete change uses one revision-checked transaction and one Undo step.
    pub fn move_block_to_line(
        &self,
        source: BlockId,
        target: &DocLineTarget,
    ) -> Result<DocTransactionOutcome<()>, DocTransactionError<DocLineTargetError>> {
        use DocLineTargetError::{InputBusy, InvalidSelection, InvalidSource, StaleLayout};
        use DocTransactionError::{Borrowed, EditDenied, Rejected, StaleRevision};
        if !self.edit_gate.permits_edit() {
            return Err(EditDenied);
        }
        if self.preedit.is_active() || !self.gesture.try_borrow().is_ok_and(|g| g.is_none()) {
            return Err(Rejected(InputBusy));
        }
        // Observe the same session owner without borrowing parked text.
        if self.session.region_edit_active() || self.session.has_grid_target() {
            return Err(Rejected(InvalidSelection));
        }
        if !target.owner.ptr_eq(&Rc::downgrade(&self.session)) {
            return Err(Rejected(StaleLayout));
        }
        {
            let model = self.model.try_borrow_untracked().map_err(|_| Borrowed)?;
            if model.version() != target.revision {
                return Err(StaleRevision {
                    expected: target.revision,
                    actual: model.version(),
                });
            }
            if !model
                .blocks()
                .any(|b| b.id() == source && matches!(b, DocBlock::Embed(_) | DocBlock::Table(_)))
            {
                return Err(Rejected(InvalidSource));
            }
            if !self.line_query_ready() {
                return Err(Rejected(StaleLayout));
            }
            let bounds = self.layout_bounds.get().ok_or(Rejected(StaleLayout))?;
            let core = self.query_core();
            core.sync_layout(bounds.size.width);
            let view = core.view_tx(bounds);
            let index = self.index.borrow();
            let block = index
                .entries()
                .iter()
                .position(|e| e.id == target.block)
                .ok_or(Rejected(StaleLayout))?;
            let original = &index.entries()[block];
            let entry = match (&view, target.page_column) {
                (DocViewTransform::Paged(geometry), Some((page, column))) => geometry
                    .pages
                    .get(page)
                    .and_then(|page| {
                        page.slices
                            .iter()
                            .find(|slice| slice.block_index == block && slice.column == column)
                    })
                    .map(|slice| slice.entry(original))
                    .ok_or(Rejected(StaleLayout))?,
                (DocViewTransform::Continuous { .. }, None) => original,
                _ => return Err(Rejected(StaleLayout)),
            };
            let shape = entry.shaped().ok_or(Rejected(StaleLayout))?;
            if !target.shape.ptr_eq(&Rc::downgrade(shape)) || !target.view.matches(&view, &core) {
                return Err(Rejected(StaleLayout));
            }
            // A preceding row/gap can move this still-reused shape. Validate
            // its actual placed line band as well as paragraph identity.
            let (top, height) = shape.line_box(target.line);
            let width = match (&view, target.page_column) {
                (DocViewTransform::Paged(geometry), Some((page, column))) => {
                    geometry.pages[page]
                        .slices
                        .iter()
                        .find(|slice| slice.block_index == block && slice.column == column)
                        .ok_or(Rejected(StaleLayout))?
                        .column_rect
                        .size
                        .width
                        / geometry.zoom
                }
                _ => core.wrap_width(bounds.size.width),
            };
            let native = Rect::new(-entry.indent, top, width, height);
            if !view
                .text_rects_to_view(block, entry, shape, &[native])
                .contains(&target.rect)
            {
                return Err(Rejected(StaleLayout));
            }
        }
        self.transaction(target.revision, |draft, state| {
            let block = draft
                .blocks()
                .position(|b| b.id() == target.block)
                .ok_or(StaleLayout)?;
            let length = draft
                .block(block)
                .as_paragraph()
                .ok_or(StaleLayout)?
                .text()
                .len();
            let boundary = if target.byte == BytePos(0) {
                block
            } else if target.byte == length {
                block + 1
            } else {
                draft
                    .split_paragraph(DocCaret {
                        block,
                        pos: target.byte,
                    })
                    .block
            };
            let from = draft
                .blocks()
                .position(|b| b.id() == source)
                .ok_or(InvalidSource)?;
            let landing = boundary - usize::from(from < boundary);
            if draft.move_block(from, landing) {
                let caret = draft.clamp(DocCaret {
                    block: landing + 1,
                    pos: BytePos(0),
                });
                let address = draft
                    .address_of(openapp_text::ResolvedDocAddress::Document {
                        caret,
                        affinity: openapp_text::Affinity::Downstream,
                    })
                    .ok_or(InvalidSelection)?;
                state.selection = DocSelection::new(address);
                state.body_return = address;
                state.selected_atomic = Some(source);
            }
            Ok(())
        })
    }
}
