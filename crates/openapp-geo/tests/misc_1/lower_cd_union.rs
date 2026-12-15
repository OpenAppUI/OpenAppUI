use openapp_geo::{Point, Rect};
#[test]
fn lower_cd_union_preserves_degenerate_origins_and_finite_components() {
    let a = Rect::new(10.0, 10.0, 5.0, 5.0);
    let b = Rect::new(-2.0, -3.0, 0.0, 0.0);
    assert_eq!(a.union(b), Rect::new(-2.0, -3.0, 17.0, 18.0));
    assert_eq!(Rect::union_all([a, b]), Some(a.union(b)));
    assert_eq!(Rect::union_all([]), None);
    assert!(a.union(b).contains(Point::new(10.0, 10.0)));
    let huge = Rect::new(-f32::MAX, -f32::MAX, f32::MAX, f32::MAX).union(Rect::new(
        f32::MAX,
        f32::MAX,
        f32::MAX,
        f32::MAX,
    ));
    for v in [
        huge.origin.x,
        huge.origin.y,
        huge.size.width,
        huge.size.height,
    ] {
        assert!(v.is_finite());
    }
    let invalid = a.union(Rect::new(f32::NAN, f32::INFINITY, -1.0, f32::NEG_INFINITY));
    for v in [
        invalid.origin.x,
        invalid.origin.y,
        invalid.size.width,
        invalid.size.height,
    ] {
        assert!(v.is_finite());
    }
}
