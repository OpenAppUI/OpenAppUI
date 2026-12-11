//! Read facets of accepted native preparation, never another layout cache.
use super::*;
/// Original cell allocation in one physical fragment, in the receipt's local
/// coordinate space. Repeated headers and source-disjoint pieces keep addresses.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PreparedTableCell {
    /// Original row/column address; covered merged slots do not allocate new cells.
    pub address: CellAddr,
    /// Stable original row and column; native-produced receipts always retain
    /// these, including repeated headers, covered-source anchors and splits.
    pub original: Option<(openapp_text::RowId, openapp_text::ColId)>,
    /// Native physical allocation, before the receipt's explicit clip.
    pub rect: Rect<Local>,
}
/// Immutable shared table preparation for a single physical occurrence. It owns
/// only this accepted layout/slice and cannot authorize source mutation. Retain
/// for inspection; a later view/source must supply a new receipt for painting.
#[derive(Clone)]
pub struct PreparedTableFragment {
    layout: Rc<BlockLayout>,
    slice: Option<PagedSlice>,
    origin: Point<Local>,
    /// Cosmetic view scale applied exactly once to native source geometry.
    pub zoom: f32,
    /// Accepted physical clip in the callback's local coordinate system.
    pub clip: Rect<Local>,
    /// Actual native layout direction.
    pub direction: openapp_geo::LayoutDirection,
    /// Original block damage revision selected by this preparation.
    pub source_version: u64,
    /// Whole document revision selected by the existing preparing owner.
    pub source_revision: u64,
    /// Existing native page-preparation epoch; None in continuous presentation.
    pub preparation_epoch: Option<u64>,
    /// Existing observed font/provider/base fingerprint; None refuses cache reuse.
    pub resource_fingerprint: Option<u64>,
    /// Actual table grid allocation, distinct from the legacy full-column rect.
    pub rect: Rect<Local>,
}
impl std::fmt::Debug for PreparedTableFragment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedTableFragment")
            .field("block", &self.layout.id)
            .field("source_version", &self.source_version)
            .field("rect", &self.rect)
            .finish()
    }
}
impl PartialEq for PreparedTableFragment {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.layout, &other.layout)
            && self.origin == other.origin
            && self.zoom == other.zoom
            && self.clip == other.clip
            && self.rect == other.rect
            && self.source_revision == other.source_revision
            && self.preparation_epoch == other.preparation_epoch
            && self.resource_fingerprint == other.resource_fingerprint
            && self.page() == other.page()
    }
}
impl PreparedTableFragment {
    pub(super) fn capture(
        entry: &BlockLayout,
        slice: Option<PagedSlice>,
        origin: Point<Local>,
        zoom: f32,
        clip: Rect<Local>,
        direction: openapp_geo::LayoutDirection,
        stamp: (u64, Option<u64>, Option<u64>),
    ) -> Option<Rc<Self>> {
        let (source_revision, preparation_epoch, resource_fingerprint) = stamp;
        let BlockLayoutKind::Table(rows) = &entry.kind else {
            return None;
        };
        let (left, right) = TableColumns::new(rows, direction)?.extent();
        let height = slice
            .as_ref()
            .map_or(entry.height, |slice| slice.height / zoom);
        Some(Rc::new(Self {
            source_revision,
            preparation_epoch,
            resource_fingerprint,
            layout: slice
                .as_ref()
                .and_then(|s| s.prepared.clone())
                .unwrap_or_else(|| Rc::new(entry.clone())),
            slice,
            origin,
            zoom,
            clip,
            direction,
            source_version: entry.para_version,
            rect: Rect::new(
                origin.x + left * zoom,
                origin.y,
                (right - left) * zoom,
                height * zoom,
            ),
        }))
    }
    /// Original prepared rows, canonical border segments and native paragraph
    /// windows selected for this receipt. Reading them invokes no provider/query.
    pub fn layout(&self) -> &BlockLayout {
        &self.layout
    }
    /// Physical original-cell allocations from the sole native piece projector.
    pub fn cells(&self) -> Vec<PreparedTableCell> {
        use openapp_text::doc_page_layout::CellRowProjections;
        let BlockLayoutKind::Table(rows) = &self.layout.kind else {
            return Vec::new();
        };
        let projected = match &self.slice {
            Some(slice) => CellRowProjections::fragment(&self.layout, slice),
            None => Some(CellRowProjections::whole(rows, self.layout.table_rule)),
        };
        projected
            .into_iter()
            .flatten()
            .flat_map(|row| row.cells())
            .map(|cell| {
                let r = cell.slot();
                PreparedTableCell {
                    address: cell.addr,
                    original: cell.source.original,
                    rect: Rect::new(
                        self.origin.x + r.origin.x * self.zoom,
                        self.origin.y + r.origin.y * self.zoom,
                        r.size.width * self.zoom,
                        r.size.height * self.zoom,
                    ),
                }
            })
            .collect()
    }
}

/// Native collapsed border ink, preserving inherited outline joins rather than
/// approximating a stroked perimeter with four independent rectangles.
#[derive(Clone, Debug, PartialEq)]
pub enum PreparedTableBorder {
    /// Exact cosmetic solid band in the receipt coordinate system.
    Fill {
        /// Accepted native rectangle.
        rect: Rect<Local>,
        /// Resolved native solid color.
        color: openapp_paint::Color,
    },
    /// Native inherited outline, using the same default rectangular stroke.
    Stroke {
        /// Accepted native rectangle.
        rect: Rect<Local>,
        /// Native fallback color.
        color: openapp_paint::Color,
        /// Logical width after this receipt's zoom.
        width: f32,
    },
}
impl PreparedTableFragment {
    /// Replay the sole native collapsed-edge resolver as immutable ink. Supply
    /// the native fallback rule color used by the host theme; authored Solid/None
    /// and continuation-cut policies remain owned by the captured preparation.
    pub fn border_ink(&self, rule: openapp_paint::Color) -> Vec<PreparedTableBorder> {
        use super::content::cell_borders::{emit_authored_edges, BorderFrame, BorderInk};
        use openapp_text::doc_page_layout::CellRowProjections;
        let BlockLayoutKind::Table(rows) = &self.layout.kind else {
            return Vec::new();
        };
        let projected = match &self.slice {
            Some(slice) => CellRowProjections::fragment(&self.layout, slice),
            None => Some(CellRowProjections::whole(rows, self.layout.table_rule)),
        };
        let visible: Vec<_> = projected.into_iter().flatten().collect();
        let Some((left, right)) = TableColumns::new(rows, self.direction).map(|c| c.extent())
        else {
            return Vec::new();
        };
        struct Ink<'a> {
            receipt: &'a PreparedTableFragment,
            values: Vec<PreparedTableBorder>,
        }
        impl Ink<'_> {
            fn rect(&self, r: Rect<Committed>) -> Rect<Local> {
                Rect::new(
                    self.receipt.origin.x + r.origin.x * self.receipt.zoom,
                    self.receipt.origin.y + r.origin.y * self.receipt.zoom,
                    r.size.width * self.receipt.zoom,
                    r.size.height * self.receipt.zoom,
                )
            }
        }
        impl BorderInk for Ink<'_> {
            fn fill_rect(&mut self, r: Rect<Committed>, p: &Paint) {
                if let Paint::Solid(color) = p {
                    self.values.push(PreparedTableBorder::Fill {
                        rect: self.rect(r),
                        color: *color,
                    });
                }
            }
            fn stroke_rect(&mut self, r: Rect<Committed>, p: &Paint, s: &Stroke) {
                if let Paint::Solid(color) = p {
                    self.values.push(PreparedTableBorder::Stroke {
                        rect: self.rect(r),
                        color: *color,
                        width: s.width * self.receipt.zoom,
                    });
                }
            }
        }
        let mut ink = Ink {
            receipt: self,
            values: Vec::new(),
        };
        emit_authored_edges(
            &mut ink,
            BorderFrame {
                rows,
                visible: &visible,
                origin: Point::new(0.0, 0.0),
                grid_left: left,
                width: right - left,
                height: self.rect.size.height / self.zoom,
                fragmented: self.slice.as_ref().is_some_and(|slice| {
                    slice
                        .table_rows
                        .as_ref()
                        .is_some_and(|assigned| assigned.start > 0 || assigned.end < rows.len())
                        || slice.table_pieces.is_some()
                }),
                rule,
                rule_width: self.layout.table_rule,
            },
        );
        ink.values
    }
}

impl PreparedTableFragment {
    /// Physical page for this occurrence; None denotes the continuous view.
    pub fn page(&self) -> Option<usize> {
        self.slice.as_ref().map(|s| s.page)
    }
    /// Original source identity, shared by every generated fragment.
    pub fn table(&self) -> BlockId {
        self.layout.id
    }
}
