//! Responsive packing over the existing axis/window and item-geometry owners.
use openapp_geo::{
    space::{Committed, Content, Point, Rect},
    Size,
};
use openapp_grid::engine::{AxisMetrics, GridWindow};
use openapp_widget::{GridAxis, GridGeometry};
use std::{ops::Range, rc::Rc, sync::Arc};

#[derive(Clone, Copy)]
pub(crate) struct Tiles {
    pub width: f32,
    pub height: f32,
    pub gap: f32,
}
pub(crate) struct Packing {
    pub columns: usize,
    pub rows: Arc<AxisMetrics>,
    pub cols: Arc<AxisMetrics>,
    count: usize,
    width: f32,
    gap: f32,
}
struct Axis(Arc<AxisMetrics>);
impl GridAxis for Axis {
    fn count(&self) -> usize {
        self.0.count()
    }
    fn offset_of(&self, i: usize) -> f32 {
        self.0.offset_of(i)
    }
    fn extent_of(&self, i: usize) -> f32 {
        self.0.extent_of(i)
    }
    fn index_at(&self, px: f32) -> usize {
        self.0.index_at(px)
    }
}
impl Tiles {
    pub fn packing(self, width: f32, count: usize) -> Packing {
        let width = openapp_geo::finite_or(width, self.width).max(1.0);
        let columns = (((f64::from(width) + f64::from(self.gap))
            / (f64::from(self.width) + f64::from(self.gap)))
        .floor() as usize)
            .max(1)
            .min(count.max(1));
        let row_count = count / columns + usize::from(count % columns != 0);
        Packing {
            columns,
            rows: Arc::new(AxisMetrics::new(row_count, self.height + self.gap)),
            cols: Arc::new(AxisMetrics::new(
                columns,
                (width + self.gap) / columns as f32,
            )),
            count,
            width,
            gap: self.gap,
        }
    }
}
impl Packing {
    pub fn extent(&self) -> Size {
        Size {
            width: self.width,
            height: if self.count == 0 {
                0.0
            } else {
                (self.rows.total_extent() - self.gap).max(0.0)
            },
        }
    }
    pub fn visible(&self, offset: Point<Content>, viewport: Size) -> Range<usize> {
        let height = openapp_geo::finite_or(viewport.height, 0.0).max(0.0);
        if height <= 0.0 {
            return 0..0;
        }
        let top = openapp_geo::finite_or(offset.y, 0.0).max(0.0);
        let mut range = GridWindow::compute(
            &self.rows,
            &self.cols,
            Rect::<Content>::new(0.0, 0.0, viewport.width, viewport.height),
            openapp_geo::Point::new(offset.x, offset.y),
        )
        .rows;
        // GridWindow conservatively includes the track touching the trailing
        // edge. Collection visibility excludes zero-area intersections and a
        // leading gutter, using the same axis rectangles (no second inverse).
        if range.start < range.end
            && self.rows.offset_of(range.start) + self.rows.extent_of(range.start) - self.gap <= top
        {
            range.start += 1;
        }
        if range.start < range.end && self.rows.offset_of(range.end - 1) >= top + height {
            range.end -= 1;
        }
        range.start.saturating_mul(self.columns).min(self.count)
            ..range.end.saturating_mul(self.columns).min(self.count)
    }
    pub fn band(&self, offset: Point<Content>, viewport: Size) -> Range<usize> {
        let visible = self.visible(offset, viewport);
        let pad = self.columns.saturating_mul(2);
        visible.start.saturating_sub(pad)..visible.end.saturating_add(pad).min(self.count)
    }

    pub fn geometry(
        &self,
        frame: Rect<Committed>,
        offset: Point<Content>,
        rtl: bool,
    ) -> GridGeometry {
        GridGeometry::new(
            frame,
            Rc::new(Axis(self.rows.clone())),
            Rc::new(Axis(self.cols.clone())),
        )
        .with_offset(offset)
        .with_rtl(rtl)
        .with_gaps(self.gap, self.gap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_grid_inverse_rejects_gutters_and_partial_last_row_is_bounded() {
        let packing = Tiles {
            width: 100.0,
            height: 80.0,
            gap: 10.0,
        }
        .packing(320.0, 8);
        assert_eq!(packing.columns, 3);
        assert_eq!(packing.extent().height, 260.0);
        for rtl in [false, true] {
            let grid = packing.geometry(Rect::new(0.0, 0.0, 320.0, 260.0), Point::ZERO, rtl);
            assert_ne!(grid, grid.clone().with_gaps(0.0, 0.0));
            for i in 0..8 {
                let rect = grid.cell_rect(i / 3, i % 3);
                let mid = Point::<Committed>::new(rect.origin.x + 5.0, rect.origin.y + 5.0);
                assert_eq!(grid.cell_at(mid), Some((i / 3, i % 3)));
            }
            assert!(grid.cell_at(Point::<Committed>::new(105.0, 20.0)).is_none());
            assert!(grid.cell_at(Point::<Committed>::new(20.0, 85.0)).is_none());
        }
        assert_eq!(
            packing.visible(
                Point::new(0.0, 90.0),
                Size {
                    width: 320.0,
                    height: 80.0
                }
            ),
            3..6
        );
    }
    #[test]
    fn uniform_large_collection_allocates_no_per_item_geometry() {
        let tiles = Tiles {
            width: 100.0,
            height: 80.0,
            gap: 10.0,
        };
        let p = tiles.packing(320.0, 100_000_000);
        let visible = p.visible(
            Point::new(0.0, 90_000.0),
            Size {
                width: 320.0,
                height: 180.0,
            },
        );
        assert_eq!(visible, 3000..3006);
        let empty = tiles.packing(1.0, 0);
        assert_eq!(empty.extent().height, 0.0);
        assert_eq!(
            empty.visible(
                Point::ZERO,
                Size {
                    width: 1.0,
                    height: 100.0
                }
            ),
            0..0
        );
    }
}
