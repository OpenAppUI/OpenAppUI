use openapp_geo::{BoxInsets, Insets, Rect, Size};

#[test]
fn border_and_padding_remain_separate_but_expand_one_natural_box() {
    let b = BoxInsets::new(Insets::uniform(2.0), Insets::uniform(10.0));
    assert_eq!(
        b.expand(Size {
            width: 100.0,
            height: 30.0
        }),
        Size {
            width: 124.0,
            height: 54.0
        }
    );
    let outer = Rect::new(7.0, 9.0, 100.0, 50.0);
    assert_eq!(b.padding_rect(outer), Rect::new(9.0, 11.0, 96.0, 46.0));
    assert_eq!(b.content_rect(outer), Rect::new(19.0, 21.0, 76.0, 26.0));
    assert_eq!(b.border().edges(), Insets::uniform(2.0));
    assert_eq!(b.padding().edges(), Insets::uniform(10.0));
}

#[test]
fn insufficient_allocation_never_compresses_the_requested_padding() {
    let b = BoxInsets::new(Insets::uniform(2.0), Insets::uniform(10.0));
    assert_eq!(
        b.shortfall(Size {
            width: 18.0,
            height: 40.0
        }),
        Size {
            width: 6.0,
            height: 0.0
        }
    );
    assert_eq!(
        b.content_rect(Rect::new(0.0, 0.0, 18.0, 40.0)),
        Rect::new(12.0, 12.0, 0.0, 16.0)
    );
    assert_eq!(b.padding().edges(), Insets::uniform(10.0));
    assert_eq!(
        b.content_rect(Rect::new(0.0, 0.0, 1.0, 1.0)),
        Rect::new(1.0, 1.0, 0.0, 0.0)
    );
    assert_eq!(
        b.content_rect(Rect::new(0.0, 0.0, 100.0, 100.0)),
        Rect::new(12.0, 12.0, 76.0, 76.0)
    );
}

#[test]
fn asymmetric_edges_and_finite_overflow_are_shared_with_content_insets() {
    let b = BoxInsets::new(
        Insets {
            top: 1.0,
            right: 2.0,
            bottom: 3.0,
            left: 4.0,
        },
        Insets {
            top: 5.0,
            right: 6.0,
            bottom: 7.0,
            left: 8.0,
        },
    );
    assert_eq!(
        b.content_rect(Rect::new(10.0, 20.0, 80.0, 60.0)),
        Rect::new(22.0, 26.0, 60.0, 44.0)
    );
    let huge = BoxInsets::new(Insets::uniform(f32::MAX), Insets::uniform(f32::MAX));
    assert_eq!(
        huge.expand(Size::default()),
        Size {
            width: f32::MAX,
            height: f32::MAX
        }
    );
    let invalid = BoxInsets::new(Insets::uniform(f32::INFINITY), Insets::uniform(f32::NAN));
    assert_eq!(
        invalid.content_rect(Rect::new(0.0, 0.0, 4.0, 6.0)),
        Rect::new(0.0, 0.0, 4.0, 6.0)
    );
}
