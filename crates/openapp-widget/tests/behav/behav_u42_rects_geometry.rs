//! U4-2 a: exact half-open rectangles and deterministic nearest-item clamping.
#![forbid(unsafe_code)]
use openapp_geo::space::{Committed, Point, Rect};
use openapp_widget::ItemGeometry;
use std::rc::Rc;

fn rects(rects: &[Rect<Committed>]) -> ItemGeometry {
    ItemGeometry::rects(Rc::from(rects))
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=behavioural-matrix; mechanism=rectangle item hits are half-open, skip empty bands, clear in gaps and choose display-order-first on overlap across horizontal, vertical and wrapped strips
#[test]
fn exact_hits_cover_edges_gaps_overlaps_and_both_axes() {
    let g = rects(&[
        Rect::new(0.0, 0.0, 10.0, 10.0),
        Rect::new(10.0, 0.0, 10.0, 10.0),
        Rect::new(30.0, 0.0, 10.0, 10.0),
        Rect::new(0.0, 20.0, 10.0, 10.0),
        Rect::new(5.0, 5.0, 10.0, 10.0),
        Rect::new(50.0, 0.0, 0.0, 10.0),
    ]);
    for (p, want) in [
        (Point::new(0.0, 0.0), Some(0)),
        (Point::new(9.99, 9.99), Some(0)),
        (Point::new(10.0, 0.0), Some(1)),
        (Point::new(20.0, 0.0), None),
        (Point::new(25.0, 5.0), None),
        (Point::new(0.0, 10.0), None),
        (Point::new(0.0, 20.0), Some(3)),
        (Point::new(7.0, 7.0), Some(0)),
        (Point::new(12.0, 12.0), Some(4)),
        (Point::new(50.0, 5.0), None),
        (Point::new(f32::NAN, 5.0), None),
        (Point::new(f32::INFINITY, 5.0), None),
    ] {
        assert_eq!(g.position_at(p), want, "point {p:?}");
    }
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=behavioural-matrix; mechanism=the forward rectangle retains each display-order item's actual committed frame even in RTL or wrapped order, and its interior returns the same identity
#[test]
fn rectangles_keep_their_committed_frame_and_display_order() {
    let bands = [
        Rect::new(90.0, 20.0, 10.0, 12.0),
        Rect::new(60.0, 20.0, 20.0, 12.0),
        Rect::new(90.0, 40.0, 10.0, 12.0),
    ];
    let g = rects(&bands);
    let region = Rect::new(5.0, 8.0, 200.0, 100.0);
    for (i, band) in bands.iter().enumerate() {
        assert_eq!(g.rect_of(i, region), *band);
        assert_eq!(
            g.position_at(Point::new(
                band.origin.x + band.size.width / 2.0,
                band.origin.y + band.size.height / 2.0
            )),
            Some(i)
        );
    }
    assert_eq!(g.rect_of(3, region), Rect::new(5.0, 8.0, 0.0, 0.0));
}

// SEAM-TEST-TAXONOMY: cell=ITEM-POINTER × L6; kind=behavioural-matrix; mechanism=clamping selects the nearest live rectangle in two dimensions, ties retain display order, count limits the candidates and empty/invalid rectangles have no item
#[test]
fn clamping_is_nearest_live_rectangle_with_stable_ties() {
    let g = rects(&[
        Rect::new(0.0, 0.0, 10.0, 10.0),
        Rect::new(30.0, 0.0, 10.0, 10.0),
        Rect::new(30.0, 30.0, 10.0, 10.0),
    ]);
    for (p, want) in [
        (Point::new(-10.0, 5.0), 0),
        (Point::new(19.0, 5.0), 0),
        (Point::new(20.0, 5.0), 0),
        (Point::new(21.0, 5.0), 1),
        (Point::new(35.0, 25.0), 2),
        (Point::new(35.0, 20.0), 1),
        (Point::new(f32::NAN, 5.0), 0),
        (Point::new(f32::INFINITY, 5.0), 1),
        (Point::new(35.0, f32::INFINITY), 2),
        (Point::new(f32::NEG_INFINITY, 5.0), 0),
    ] {
        assert_eq!(g.position_clamped(p, 3), Some(want), "point {p:?}");
    }
    assert_eq!(g.position_clamped(Point::new(35.0, 35.0), 1), Some(0));
    assert_eq!(g.position_clamped(Point::new(5.0, 5.0), 0), None);
    let empty = rects(&[]);
    assert_eq!(empty.position_clamped(Point::new(5.0, 5.0), 3), None);
    let invalid = rects(&[
        Rect::new(0.0, 0.0, 0.0, 10.0),
        Rect::new(f32::NAN, 0.0, 10.0, 10.0),
        Rect::new(0.0, 0.0, -1.0, 10.0),
    ]);
    assert_eq!(invalid.position_at(Point::new(0.0, 0.0)), None);
    assert_eq!(invalid.position_clamped(Point::new(5.0, 5.0), 3), None);
}
