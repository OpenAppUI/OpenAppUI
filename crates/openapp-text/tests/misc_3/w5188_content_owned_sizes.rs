//! w5-188: model sizes scale once; the already scaled base is the fallback.
use openapp_geo::MemoEq;
use openapp_paint::Color;
use openapp_text::TextStyle;

#[test]
fn model_overrides_scale_once_and_do_not_scale_the_base_again() {
    let mut base = TextStyle::plain(21.0, Color::rgb(0, 0, 0));
    base.content_scale = 1.5;
    assert_eq!(base.own_size(Some(30.0)), 45.0);
    for invalid in [
        None,
        Some(0.0),
        Some(-1.0),
        Some(f32::NAN),
        Some(f32::INFINITY),
    ] {
        assert_eq!(base.own_size(invalid), 21.0);
    }
    assert_eq!(
        base.own_size(Some(f32::MAX)),
        21.0,
        "overflow cannot reach shaping"
    );
    for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        base.content_scale = invalid;
        assert_eq!(base.own_size(Some(30.0)), 30.0);
    }
}

#[test]
fn reading_scale_participates_in_total_style_equality() {
    let base = TextStyle::plain(21.0, Color::rgb(0, 0, 0));
    let mut scaled = base.clone();
    scaled.content_scale = 1.5;
    assert!(
        !base.memo_eq(&scaled),
        "a changed run scale invalidates the style"
    );
    scaled.content_scale = f32::NAN;
    assert!(
        scaled.memo_eq(&scaled.clone()),
        "total equality remains reflexive"
    );
}
