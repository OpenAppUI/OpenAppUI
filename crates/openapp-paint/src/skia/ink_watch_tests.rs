//! The ink log's geometry: what each operation is recorded as touching,
//! leaving alone and covering.

use super::*;
use crate::ink::{DeviceRect, InkEvent, InkPhase};

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(x, y, w, h)
}

/// A 2x watch over a 400 x 300 device store.
fn watch() -> InkWatch {
    InkWatch::new([2.0, 0.0, 0.0, 2.0, 0.0, 0.0], 400, 300, 2.0)
}

fn only_op(watch: &mut InkWatch) -> (DeviceRect, Option<DeviceRect>, Option<DeviceRect>) {
    let events = watch.take();
    let ops: Vec<_> = events
        .iter()
        .filter_map(|event| match *event {
            InkEvent::Op {
                outer, hole, cover, ..
            } => Some((outer, hole, cover)),
            _ => None,
        })
        .collect();
    assert_eq!(ops.len(), 1, "one operation expected in {events:?}");
    ops[0]
}

#[test]
fn an_opaque_square_fill_covers_exactly_its_pixels() {
    let mut watch = watch();
    watch.op(
        InkShape::Fill {
            rect: rect(10.0, 20.0, 50.0, 30.0),
            radius: 0.0,
            opaque: true,
        },
        true,
    );
    let (outer, hole, cover) = only_op(&mut watch);
    assert_eq!(outer, DeviceRect::new(20, 40, 120, 100));
    assert_eq!(hole, None);
    assert_eq!(cover, Some(DeviceRect::new(20, 40, 120, 100)));
}

#[test]
fn a_fill_on_partial_pixels_covers_only_the_whole_ones() {
    let mut watch = watch();
    watch.op(
        InkShape::Fill {
            rect: rect(10.25, 20.25, 50.0, 30.0),
            radius: 0.0,
            opaque: true,
        },
        true,
    );
    let (outer, _, cover) = only_op(&mut watch);
    assert_eq!(outer, DeviceRect::new(20, 40, 121, 101));
    assert_eq!(cover, Some(DeviceRect::new(21, 41, 120, 100)));
}

#[test]
fn a_rounded_fill_covers_only_inside_its_corners() {
    let mut watch = watch();
    watch.op(
        InkShape::Fill {
            rect: rect(10.0, 20.0, 50.0, 30.0),
            radius: 4.0,
            opaque: true,
        },
        true,
    );
    let (outer, _, cover) = only_op(&mut watch);
    assert_eq!(outer, DeviceRect::new(20, 40, 120, 100));
    // 4 units of radius at 2x, plus a pixel of antialiasing.
    assert_eq!(cover, Some(DeviceRect::new(29, 49, 111, 91)));
}

#[test]
fn nothing_is_covered_unless_the_fill_is_opaque_direct_and_squarely_clipped() {
    let fill = |opaque| InkShape::Fill {
        rect: rect(0.0, 0.0, 50.0, 50.0),
        radius: 0.0,
        opaque,
    };
    // Translucent.
    let mut translucent = watch();
    translucent.op(fill(false), true);
    assert_eq!(only_op(&mut translucent).2, None);
    // Drawn into an offscreen layer.
    let mut layered = watch();
    layered.op(fill(true), false);
    assert_eq!(only_op(&mut layered).2, None);
    // Under a rounded clip.
    let mut rounded = watch();
    rounded.save();
    rounded.clip_rrect(rect(0.0, 0.0, 50.0, 50.0), 6.0);
    rounded.op(fill(true), true);
    assert_eq!(only_op(&mut rounded).2, None);
    // Under a rotation.
    let mut turned = watch();
    turned.save();
    let (sin, cos) = 0.3f32.sin_cos();
    turned.concat([cos, sin, -sin, cos, 0.0, 0.0]);
    turned.op(fill(true), true);
    let (outer, hole, cover) = only_op(&mut turned);
    assert_eq!((hole, cover), (None, None));
    assert!(
        outer.height() > 100,
        "a turned fill is bounded by the box around it, got {outer:?}"
    );
}

#[test]
fn a_square_clip_trims_what_an_operation_touches_and_covers() {
    let mut watch = watch();
    watch.save();
    watch.clip_rect(rect(20.0, 0.0, 20.0, 100.0));
    watch.op(
        InkShape::Fill {
            rect: rect(0.0, 10.0, 100.0, 10.0),
            radius: 0.0,
            opaque: true,
        },
        true,
    );
    let (outer, _, cover) = only_op(&mut watch);
    assert_eq!(outer, DeviceRect::new(40, 20, 80, 40));
    assert_eq!(cover, Some(DeviceRect::new(40, 20, 80, 40)));
    // Outside the clip nothing is logged at all.
    watch.op(
        InkShape::Fill {
            rect: rect(60.0, 10.0, 20.0, 10.0),
            radius: 0.0,
            opaque: true,
        },
        true,
    );
    assert!(watch.take().is_empty());
    // And the clip ends with its save.
    watch.restore();
    watch.op(
        InkShape::Fill {
            rect: rect(60.0, 10.0, 20.0, 10.0),
            radius: 0.0,
            opaque: true,
        },
        true,
    );
    assert_eq!(only_op(&mut watch).0, DeviceRect::new(120, 20, 160, 40));
}

#[test]
fn a_stroke_leaves_its_inside_alone() {
    let mut watch = watch();
    watch.op(
        InkShape::Stroke {
            rect: rect(10.0, 10.0, 100.0, 80.0),
            radius: 5.0,
            width: 2.0,
        },
        true,
    );
    let (outer, hole, cover) = only_op(&mut watch);
    assert_eq!(outer, DeviceRect::new(16, 16, 224, 184));
    // Width and radius at 2x, plus a pixel of antialiasing, on every side.
    assert_eq!(hole, Some(DeviceRect::new(35, 35, 205, 165)));
    assert_eq!(cover, None);
}

#[test]
fn an_unbounded_operation_takes_its_owners_declared_ink() {
    let mut watch = watch();
    watch.owner(7, InkPhase::Body, Some(rect(10.0, 10.0, 30.0, 30.0)));
    watch.op(InkShape::Unknown, true);
    let events = watch.take();
    assert_eq!(
        events,
        vec![
            InkEvent::Dispatch {
                owner: 7,
                phase: InkPhase::Body
            },
            InkEvent::Op {
                owner: 7,
                phase: InkPhase::Body,
                outer: DeviceRect::new(19, 19, 81, 81),
                hole: None,
                cover: None,
            },
        ]
    );
    // With nobody named, it can be anywhere in the store.
    watch.owner(0, InkPhase::Body, None);
    watch.op(InkShape::Unknown, true);
    assert_eq!(only_op(&mut watch).0, DeviceRect::new(0, 0, 400, 300));
}

#[test]
fn an_unbounded_operation_can_still_name_what_it_leaves_alone() {
    let mut watch = watch();
    watch.owner(7, InkPhase::Body, Some(rect(0.0, 0.0, 100.0, 100.0)));
    watch.op(InkShape::Around(rect(20.0, 20.0, 40.0, 40.0)), true);
    let (outer, hole, cover) = only_op(&mut watch);
    assert_eq!(outer, DeviceRect::new(0, 0, 201, 201));
    assert_eq!(hole, Some(DeviceRect::new(41, 41, 119, 119)));
    assert_eq!(cover, None);
}

fn scope_clip(watch: &mut InkWatch, direct: bool) -> Option<DeviceRect> {
    watch.scope_begin(9, direct);
    watch.scope_end();
    let events = watch.take();
    assert_eq!(events.len(), 2);
    assert_eq!(events[1], InkEvent::ScopeEnd);
    match events[0] {
        InkEvent::ScopeBegin { key: 9, clip } => clip,
        other => panic!("scope begin expected, got {other:?}"),
    }
}

#[test]
fn a_scroll_scope_is_movable_only_as_one_whole_pixel_rectangle() {
    // Whole pixels, scrolled by a translation: movable.
    let mut plain = watch();
    plain.save();
    plain.clip_rect(rect(10.0, 20.0, 100.0, 60.0));
    plain.concat([1.0, 0.0, 0.0, 1.0, 0.0, -37.0]);
    assert_eq!(
        scope_clip(&mut plain, true),
        Some(DeviceRect::new(20, 40, 220, 160))
    );
    // A clip edge on half a device pixel.
    let mut partial = watch();
    partial.save();
    partial.clip_rect(rect(10.25, 20.0, 100.0, 60.0));
    assert_eq!(scope_clip(&mut partial, true), None);
    // A rounded clip above it.
    let mut rounded = watch();
    rounded.save();
    rounded.clip_rrect(rect(0.0, 0.0, 150.0, 150.0), 8.0);
    rounded.clip_rect(rect(10.0, 20.0, 100.0, 60.0));
    assert_eq!(scope_clip(&mut rounded, true), None);
    // Content scaled beyond the frame's own scale.
    let mut scaled = watch();
    scaled.save();
    scaled.clip_rect(rect(10.0, 20.0, 100.0, 60.0));
    scaled.concat([1.5, 0.0, 0.0, 1.5, 0.0, 0.0]);
    assert_eq!(scope_clip(&mut scaled, true), None);
    // Drawn into an offscreen layer.
    let mut layered = watch();
    layered.save();
    layered.clip_rect(rect(10.0, 20.0, 100.0, 60.0));
    assert_eq!(scope_clip(&mut layered, false), None);
    // A rounded clip that ended before the scope does not count.
    let mut ended = watch();
    ended.save();
    ended.clip_rrect(rect(0.0, 0.0, 150.0, 150.0), 8.0);
    ended.restore();
    ended.save();
    ended.clip_rect(rect(10.0, 20.0, 100.0, 60.0));
    assert_eq!(
        scope_clip(&mut ended, true),
        Some(DeviceRect::new(20, 40, 220, 160))
    );
}

#[test]
fn an_empty_pinned_bracket_is_not_logged() {
    let mut watch = watch();
    watch.pinned(true);
    watch.pinned(false);
    assert!(watch.take().is_empty());
    watch.pinned(true);
    watch.op(InkShape::Unknown, true);
    watch.pinned(false);
    let events = watch.take();
    assert_eq!(events.first(), Some(&InkEvent::Pinned(true)));
    assert_eq!(events.last(), Some(&InkEvent::Pinned(false)));
    assert_eq!(events.len(), 3);
}

#[test]
fn device_rects_intersect_contain_and_move() {
    let a = DeviceRect::new(0, 0, 10, 10);
    let b = DeviceRect::new(5, 5, 20, 8);
    assert_eq!(a.intersection(b), Some(DeviceRect::new(5, 5, 10, 8)));
    assert_eq!(a.intersection(DeviceRect::new(10, 0, 20, 10)), None);
    assert!(a.contains(DeviceRect::new(2, 2, 10, 10)));
    assert!(!a.contains(b));
    assert!(a.contains(DeviceRect::new(50, 50, 50, 60)), "empty");
    assert_eq!(a.translated(3, -4), DeviceRect::new(3, -4, 13, 6));
    assert_eq!((b.width(), b.height()), (15, 3));
    assert_eq!(DeviceRect::new(5, 5, 5, 9).width(), 0);
}

#[test]
fn measured_drawing_reaches_its_rectangle_and_no_further() {
    let mut watch = watch();
    // Whatever its owner declared: the measure is what counts.
    watch.owner(7, InkPhase::Body, Some(rect(100.0, 100.0, 5.0, 5.0)));
    let reach = watch.op(InkShape::Within(rect(10.0, 10.0, 30.0, 30.0)), true);
    let (outer, hole, cover) = only_op(&mut watch);
    // Two pixels of slack around the mapped rectangle.
    assert_eq!(outer, DeviceRect::new(18, 18, 82, 82));
    assert_eq!((hole, cover), (None, None));
    assert_eq!(reach, Some((outer, None, None)));
}
