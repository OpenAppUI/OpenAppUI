//! Derived membership acceleration for large rectangle unions; geometry stays authoritative.
use super::{covers, CellAddr, CellRect};
use std::sync::{Arc, OnceLock};
#[derive(Clone, Default)]
pub(super) struct Cache(Arc<OnceLock<Index>>);
impl std::fmt::Debug for Cache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MembershipCache")
            .field("built", &self.0.get().is_some())
            .finish()
    }
}
impl PartialEq for Cache {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl Eq for Cache {}
impl openapp_geo::MemoEq for Cache {
    fn memo_eq(&self, _: &Self) -> bool {
        true
    }
}
impl Cache {
    pub(super) fn contains(&self, rects: &[CellRect], cell: CellAddr) -> bool {
        if rects.len() < 32 {
            return rects.iter().any(|r| covers(r, cell));
        }
        self.0.get_or_init(|| Index::new(rects)).contains(cell)
    }
    pub(super) fn invalidate(&mut self) {
        if self.0.get().is_some() || Arc::strong_count(&self.0) > 1 {
            *self = Self::default();
        }
    }
}
#[derive(Debug)]
enum Node {
    Leaf(CellRect),
    Branch {
        bounds: CellRect,
        left: usize,
        right: usize,
    },
}
#[derive(Debug)]
struct Index {
    nodes: Vec<Node>,
    root: usize,
    #[cfg(test)]
    visits: std::sync::atomic::AtomicUsize,
}
impl Index {
    fn new(rects: &[CellRect]) -> Self {
        let mut index = Self {
            nodes: Vec::with_capacity(rects.len().saturating_mul(2)),
            root: 0,
            #[cfg(test)]
            visits: Default::default(),
        };
        let mut items = rects.to_vec();
        index.root = index.build(&mut items);
        index
    }
    fn build(&mut self, items: &mut [CellRect]) -> usize {
        if items.len() == 1 {
            let id = self.nodes.len();
            self.nodes.push(Node::Leaf(items[0]));
            return id;
        }
        let mut bounds = items[0];
        for r in &items[1..] {
            bounds = bounds.union(r);
        }
        let midpoint = |a: usize, b: usize| a / 2 + b / 2 + usize::from(a % 2 == 1 && b % 2 == 1);
        let mut row = (usize::MAX, 0usize);
        let mut col = (usize::MAX, 0usize);
        for r in items.iter() {
            let x = midpoint(r.r0 as usize, r.r1.map_or(usize::MAX, |x| x as usize));
            let y = midpoint(r.c0 as usize, r.c1.map_or(usize::MAX, |x| x as usize));
            row.0 = row.0.min(x);
            row.1 = row.1.max(x);
            col.0 = col.0.min(y);
            col.1 = col.1.max(y);
        }
        let rows = row.1 - row.0 >= col.1 - col.0;
        let center = |r: &CellRect| {
            if rows {
                midpoint(r.r0 as usize, r.r1.map_or(usize::MAX, |x| x as usize))
            } else {
                midpoint(r.c0 as usize, r.c1.map_or(usize::MAX, |x| x as usize))
            }
        };
        let mid = items.len() / 2;
        items.select_nth_unstable_by_key(mid, center);
        let (a, b) = items.split_at_mut(mid);
        let left = self.build(a);
        let right = self.build(b);
        let id = self.nodes.len();
        self.nodes.push(Node::Branch {
            bounds,
            left,
            right,
        });
        id
    }
    fn contains(&self, cell: CellAddr) -> bool {
        self.find(self.root, cell)
    }
    fn find(&self, id: usize, cell: CellAddr) -> bool {
        #[cfg(test)]
        self.visits
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        match &self.nodes[id] {
            Node::Leaf(r) => covers(r, cell),
            Node::Branch {
                bounds,
                left,
                right,
            } => covers(bounds, cell) && (self.find(*left, cell) || self.find(*right, cell)),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn indexed_membership_matches_overlaps_axes_and_random_queries() {
        let mut seed = 9823u64;
        let mut rects = Vec::new();
        for _ in 0..2000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let r = seed as usize % 1000;
            let c = (seed >> 32) as usize % 1000;
            rects.push(CellRect::new(
                (r) as u32,
                (c) as u32,
                (r + seed as usize % 20) as u32,
                (c + (seed >> 20) as usize % 20) as u32,
            ));
        }
        rects.push(CellRect {
            r0: 0,
            c0: 1100,
            r1: None,
            c1: Some(1100),
        });
        let cache = Cache::default();
        for _ in 0..5000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let cell = CellAddr {
                row: u32::try_from(seed as usize % 1200).unwrap_or(u32::MAX),
                col: u32::try_from((seed >> 32) as usize % 1200).unwrap_or(u32::MAX),
            };
            let want = rects.iter().any(|r| covers(r, cell));
            assert_eq!(cache.contains(&rects, cell), want);
        }
        assert!(cache.contains(
            &rects,
            CellAddr {
                row: u32::try_from(usize::MAX).unwrap_or(u32::MAX),
                col: 1100
            }
        ));
    }
    #[test]
    fn warmed_clones_are_value_equal_and_geometry_mutation_invalidates_without_changing_snapshot() {
        use super::super::Selection2D;
        let mut s = Selection2D::default();
        for n in 0..100 {
            s.add_disjoint(CellAddr {
                row: n * 2,
                col: n % 10,
            });
        }
        let cold = s.clone();
        assert!(s.contains(CellAddr { row: 50, col: 5 }));
        assert_eq!(s, cold);
        assert!(openapp_geo::MemoEq::memo_eq(&s, &cold));
        let original = s.clone();
        s.click(CellAddr { row: 0, col: 999 });
        assert!(!s.contains(CellAddr { row: 50, col: 5 }));
        assert!(original.contains(CellAddr { row: 50, col: 5 }));
    }
    #[test]
    fn hundred_thousand_fragmented_cells_are_indexed_once() {
        let mut s = super::super::Selection2D::default();
        for r in 0..1000 {
            for c in (r % 2..200).step_by(2) {
                s.add_disjoint(CellAddr { row: r, col: c });
            }
        }
        for r in 0..1000 {
            assert!(s.contains(CellAddr { row: r, col: r % 2 }));
            assert!(!s.contains(CellAddr {
                row: r,
                col: 1 - r % 2
            }));
        }
        let index = s.membership.0.get().unwrap();
        index.visits.store(0, std::sync::atomic::Ordering::Relaxed);
        assert!(!s.contains(CellAddr { row: 501, col: 100 }));
        assert!(
            index.visits.load(std::sync::atomic::Ordering::Relaxed) < 128,
            "a fragmented-grid miss must prune the bulk of 100,000 rectangles"
        );
    }
    #[test]
    fn whole_axis_stripes_prune_and_merged_expansion_preserves_last_duplicate_order() {
        let mut s = super::super::Selection2D::default();
        for c in (0..2000).step_by(2) {
            s.select_col(c);
        }
        assert!(!s.contains(CellAddr {
            row: u32::try_from(usize::MAX).unwrap_or(u32::MAX),
            col: 501
        }));
        let index = s.membership.0.get().unwrap();
        index.visits.store(0, std::sync::atomic::Ordering::Relaxed);
        assert!(!s.contains(CellAddr { row: 100, col: 501 }));
        assert!(index.visits.load(std::sync::atomic::Ordering::Relaxed) < 128);
        let mut s = super::super::Selection2D::default();
        for r in 0..10000 {
            s.add_disjoint(CellAddr { row: r, col: 0 });
        }
        let old = s.clone();
        assert!(s.contains(CellAddr { row: 99, col: 0 }));
        assert!(s.include_intersecting_rect(CellRect::new(0, 0, 9999, 2)));
        assert_eq!(s.rects().len(), 1);
        assert!(s.contains(CellAddr { row: 99, col: 2 }));
        assert!(!old.contains(CellAddr { row: 99, col: 2 }));
    }
}
