//! §3.9 ScrollArea — **wheel-scroll bounds hit-test + bubbling suite**
//! (robustness / breadth; all-GREEN except the w5-113 leg, which is RED until
//! w5-113 lands).
//!
//! Pins WHEN a wheel reaches a ScrollArea. Since w5-14a the wheel is the
//! runtime's declared-viewport step, and the containment gate is the runtime's
//! HIT PATH (the viewport is on the path only when the pointer is inside it —
//! the widget's own `bounds.contains(pos)` gate is gone):
//!
//! - Scroll INSIDE the viewport's committed rect → `Handled`, offset advances
//!   by `delta_y` (clamped).
//! - Scroll OUTSIDE → `Ignored`, offset UNCHANGED (it bubbles past).
//! - Half-open `Rect::contains` semantics (geo/src/rect.rs): the bottom/right
//!   EDGES are exclusive. A point exactly on the right / bottom edge is
//!   OUTSIDE; the origin is INSIDE.
//!
//! The fixture mounts a ScrollArea at an offset origin through the real
//! runtime; every oracle reads the rect the runtime COMMITTED for it.
//!
//! # Mutation value
//!
//! A hit test that includes the far edges, a viewport step that ignores the
//! path (a wheel reaching a viewport the pointer is not over), or a clamp
//! off by the viewport is killed by the edge-point assertions + the random
//! in/out classifier that compares the dispatched handling against an
//! independent `Rect::contains` oracle over the committed rect.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect, Size};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_widget::{EventResult, PaintCtx, Renderable, Sizable, Widget, WidgetApp};
use openapp_widgets::{column, container, row, scroll_area, spacer_of, ScrollController};
use proptest::prelude::*;
use proptest::test_runner::Config;

use crate::common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 700.0,
};

struct FixedSize {
    size: Size,
}
impl Renderable for FixedSize {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedSize {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedSize"
    }
}

/// Mount a `content_h`-tall ScrollArea at `bounds` (its origin offset by
/// spacers) through the real runtime. Returns the harness, the area's
/// controller and the rect the runtime committed for it.
fn mounted(bounds: Rect, content_h: f32) -> (HeadlessHarness<WidgetApp>, ScrollController, Rect) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = std::rc::Rc::clone(&slot);
    let mut h = openapp_widgets_testkit::mount(WIN, move || {
        let area = scroll_area(FixedSize {
            size: Size {
                width: bounds.size.width,
                height: content_h,
            },
        });
        *sink.borrow_mut() = Some(area.controller().clone());
        column().child(spacer_of(bounds.origin.y)).child(
            row().child(spacer_of(bounds.origin.x)).child(
                container()
                    .width(bounds.size.width)
                    .height(bounds.size.height)
                    .body(area),
            ),
        )
    });
    {
        let __w606_frame_count: u64 = 1;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let controller = slot.borrow_mut().take().expect("the area was built");
    let id = *h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .find(openapp_platform::query::Query::type_name("ScrollArea"))
        .first()
        .expect("the area is mounted");
    let rect = h.widget_bounds(id).expect("committed rect");
    (h, controller, rect)
}

fn dispatch_scroll(h: &mut HeadlessHarness<WidgetApp>, pos: Point, delta_y: f32) -> EventResult {
    openapp_widgets_testkit::wheel(h, pos, 0.0, delta_y)
}

// ───────────────────────── Concrete edge cases ────────────────────────

#[test]
fn scroll_at_top_left_origin_is_inside_and_handled() {
    on_main(|| {
        let (mut h, controller, rect) = mounted(Rect::new(10.0, 20.0, 200.0, 100.0), 1000.0);
        // The origin is INSIDE (>= origin, < far edge).
        let r = dispatch_scroll(&mut h, rect.origin, 50.0);
        assert!(matches!(r, EventResult::Handled));
        assert_eq!(controller.offset_signal().get().y, 50.0);
    });
}

#[test]
fn scroll_exactly_on_bottom_right_corner_is_outside_and_bubbles() {
    on_main(|| {
        let (mut h, controller, rect) = mounted(Rect::new(10.0, 20.0, 200.0, 100.0), 1000.0);
        // The far corner (origin + size) is EXCLUSIVE per half-open
        // Rect::contains → must bubble (Ignored), offset unchanged.
        let corner = Point::new(
            rect.origin.x + rect.size.width,
            rect.origin.y + rect.size.height,
        );
        let r = dispatch_scroll(&mut h, corner, 50.0);
        assert!(matches!(r, EventResult::Ignored));
        assert_eq!(controller.offset_signal().get().y, 0.0);
    });
}

#[test]
fn scroll_just_inside_far_edge_is_handled() {
    on_main(|| {
        let (mut h, controller, rect) = mounted(Rect::new(10.0, 20.0, 200.0, 100.0), 1000.0);
        // One epsilon inside the far edge → INSIDE → Handled.
        let pos = Point::new(
            rect.origin.x + rect.size.width - 0.01,
            rect.origin.y + rect.size.height - 0.01,
        );
        let r = dispatch_scroll(&mut h, pos, 50.0);
        assert!(matches!(r, EventResult::Handled));
        assert_eq!(controller.offset_signal().get().y, 50.0);
    });
}

#[test]
fn scroll_far_away_bubbles_unchanged() {
    on_main(|| {
        let (mut h, controller, _) = mounted(Rect::new(10.0, 20.0, 200.0, 100.0), 1000.0);
        let r = dispatch_scroll(&mut h, Point::new(650.0, 650.0), 50.0);
        assert!(matches!(r, EventResult::Ignored));
        assert_eq!(controller.offset_signal().get().y, 0.0);
    });
}

// ─────────────────────────── Property tests ───────────────────────────

#[test]
fn prop_handling_agrees_with_contains_oracle() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 96,
            ..Config::default()
        });
        runner
            .run(
                &(
                    0.0f32..50.0,     // bounds.x
                    0.0f32..50.0,     // bounds.y
                    50.0f32..400.0,   // bounds.w
                    50.0f32..400.0,   // bounds.h
                    -100.0f32..600.0, // pos.x
                    -100.0f32..600.0, // pos.y
                ),
                |(bx, by, bw, bh, px, py)| {
                    // Always scrollable.
                    let (mut h, controller, rect) = mounted(Rect::new(bx, by, bw, bh), bh * 10.0);
                    let pos = Point::new(px, py);
                    let r = dispatch_scroll(&mut h, pos, 25.0);
                    // Independent oracle over the committed rect.
                    if rect.contains(pos) {
                        prop_assert!(
                            matches!(r, EventResult::Handled),
                            "pos {:?} inside {:?} must be Handled",
                            pos,
                            rect
                        );
                        prop_assert!(controller.offset_signal().get().y > 0.0);
                    } else {
                        prop_assert!(
                            matches!(r, EventResult::Ignored),
                            "pos {:?} outside {:?} must be Ignored",
                            pos,
                            rect
                        );
                        prop_assert_eq!(controller.offset_signal().get().y, 0.0);
                    }
                    Ok(())
                },
            )
            .expect("prop_handling_agrees_with_contains_oracle failed");
    });
}

#[test]
fn prop_inside_scroll_advances_by_clamped_delta() {
    on_main(|| {
        let mut runner = crate::common::property_runner!(Config {
            cases: 64,
            ..Config::default()
        });
        runner
            .run(
                &(
                    50.0f32..400.0, // viewport_h (bounds.h)
                    // content_h — the w5-113 window (within 0.5 px above the
                    // window height) included since w5-113.
                    401.0f32..6000.0,
                    -2000.0f32..2000.0, // delta_y
                ),
                |(vh, ch, dy)| {
                    let (mut h, controller, rect) = mounted(Rect::new(0.0, 0.0, 100.0, vh), ch);
                    // A point guaranteed inside.
                    let pos =
                        Point::new(rect.origin.x + 50.0, rect.origin.y + rect.size.height * 0.5);
                    dispatch_scroll(&mut h, pos, dy);
                    let max_y = (ch - rect.size.height).max(0.0);
                    let got = controller.offset_signal().get().y;
                    let expected = (0.0_f32 + dy).clamp(0.0, max_y);
                    prop_assert!(
                        (got - expected).abs() < 1e-2,
                        "got {} expected {} for dy={dy} max={max_y}",
                        got,
                        expected
                    );
                    Ok(())
                },
            )
            .expect("prop_inside_scroll_advances_by_clamped_delta failed");
    });
}

/// The w5-113 window: a content height within 0.5 px ABOVE the window height.
/// A no-hook content leaf is first stamped under the window's constraint (its
/// `min_size` clamps to the window height); the scroll-content restamp
/// measures it unbounded, but its eps gate (0.5 px) keeps the clamped stamp.
fn in_w5113_window(content_h: f32) -> bool {
    content_h > WIN.height && content_h <= WIN.height + 0.5
}

/// **w5-113** — found by `prop_inside_scroll_advances_by_clamped_delta`
/// (shrunk: viewport 50, content 700.33264, dy 1987.9352 → offset 650, want
/// 650.33264). A content just above the window height must scroll its full
/// extent. The controls just outside the window prove the fixture carries a
/// fractional extent to the offset, so the in-window rows can fail only for the
/// window's own reason.
#[test]
fn a_content_just_above_the_window_height_scrolls_its_full_extent() {
    on_main(|| {
        const VIEW_H: f32 = 50.0;
        const DY: f32 = 1987.9352;
        let scroll_to_end = |content_h: f32| {
            let (mut h, controller, rect) = mounted(Rect::new(0.0, 0.0, 100.0, VIEW_H), content_h);
            let pos = Point::new(rect.origin.x + 50.0, rect.origin.y + rect.size.height * 0.5);
            dispatch_scroll(&mut h, pos, DY);
            (
                controller.offset_signal().get().y,
                content_h - rect.size.height,
            )
        };
        let mut preconditions = Vec::new();
        for control in [WIN.height - 0.5, WIN.height + 0.9, WIN.height + 1.5] {
            assert!(
                !in_w5113_window(control),
                "a control lies outside the window"
            );
            let (got, want) = scroll_to_end(control);
            if (got - want).abs() >= 1e-2 {
                preconditions.push(format!("control {control}: offset {got}, want {want}"));
            }
        }
        assert!(
            preconditions.is_empty(),
            "precondition — a fractional content extent reaches the offset outside the window:\n{}",
            preconditions.join("\n")
        );
        let mut short = Vec::new();
        for content_h in [WIN.height + 0.1, 700.33264, WIN.height + 0.5] {
            assert!(
                in_w5113_window(content_h),
                "an in-window row lies inside the window"
            );
            let (got, want) = scroll_to_end(content_h);
            if (got - want).abs() >= 1e-2 {
                short.push(format!("{content_h} → offset {got}, want {want}"));
            }
        }
        assert!(
            short.is_empty(),
            "[w5-113] a content within 0.5 px above the window height scrolls short: {}",
            short.join("; ")
        );
    });
}

/// A rail whose width is a signal: moving it moves the width of the
/// ScrollArea that fills the rest of its row, and nothing else — the
/// scroll-content leaf is not re-reconciled, so only the Card B re-measure's
/// own gate (the viewport width, 0.5 px) decides.
struct Rail {
    width: openapp_signals::Signal<f32>,
}
impl Renderable for Rail {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Rail {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.width.get(),
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "Rail"
    }
}

// Observe the actual persistent content owner and its real no-hook measure.
struct CountedScrollLeaf {
    size: Size,
    calls: std::rc::Rc<std::cell::Cell<u64>>,
}
impl Renderable for CountedScrollLeaf {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CountedScrollLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "CountedScrollLeaf"
    }
    // The leaf counts the measures the solve actually runs.
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (size, calls) = (self.size, self.calls.clone());
        Some(Box::new(move |_| {
            calls.set(calls.get() + 1);
            openapp_widget::Measured::new(size)
        }))
    }
}
fn leaf_work(h: &HeadlessHarness<WidgetApp>, calls: &std::cell::Cell<u64>) -> (u64, u64) {
    let runtime = h.app().runtime(h.window_id()).expect("receiving runtime");
    let ids = runtime.find(openapp_platform::query::Query::type_name(
        "CountedScrollLeaf",
    ));
    assert_eq!(ids.len(), 1, "one real content leaf");
    let root = runtime
        .root_solve_work_for_test()
        .into_iter()
        .find(|row| row.0 == ids[0])
        .expect("leaf has its own persistent ScrollContent solve");
    (root.3, calls.get())
}
fn beside_a_rail(
    content_h: f32,
    width: &openapp_signals::Signal<f32>,
) -> (
    HeadlessHarness<WidgetApp>,
    ScrollController,
    std::rc::Rc<std::cell::Cell<u64>>,
) {
    let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = std::rc::Rc::clone(&slot);
    let w = width.clone();
    let calls = std::rc::Rc::new(std::cell::Cell::new(0));
    let measure_calls = calls.clone();
    let mut h = openapp_widgets_testkit::mount(WIN, move || {
        let area = scroll_area(CountedScrollLeaf {
            size: Size {
                width: 100.0,
                height: content_h,
            },
            calls: measure_calls,
        });
        *sink.borrow_mut() = Some(area.controller().clone());
        row()
            .child(Rail { width: w.clone() })
            .child(area.height(WIN.height))
    });
    {
        let __w606_frame_count: u64 = 3;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let controller = slot.borrow_mut().take().expect("the area was built");
    (h, controller, calls)
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-EXTENT × L7; kind=work-count; mechanism=persistent content owner commits exact unbounded extent matching a cold owner and performs zero solve or measure work over 100 idle frames
#[test]
fn an_in_window_content_leaf_is_restamped_once_to_its_unbounded_measure() {
    on_main(|| {
        let width = openapp_signals::Signal::new(200.0f32);
        let (mut h, controller, calls) = beside_a_rail(700.33264, &width);
        let settled = leaf_work(&h, &calls);
        assert!(
            settled.0 > 0 && settled.1 > 0,
            "real content solve and measure both execute"
        );
        assert_eq!(
            controller.content_size_signal().get().height.to_bits(),
            700.33264f32.to_bits(),
            "unbounded content precision is retained without a second window-tree stamp"
        );
        {
            let __w606_frame_count: u64 = 100;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            leaf_work(&h, &calls),
            settled,
            "100 idle frames do no solve or measure"
        );
        let warm_extent = controller.content_size_signal().peek();
        drop(h);
        let cold_width = openapp_signals::Signal::new(200.0f32);
        let (cold, cold_controller, cold_calls) = beside_a_rail(700.33264, &cold_width);
        assert!(
            leaf_work(&cold, &cold_calls).1 > 0,
            "independent cold owner measures"
        );
        assert_eq!(
            cold_controller.content_size_signal().peek(),
            warm_extent,
            "persistent extent matches a fresh independent owner exactly"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-EXTENT × L7; kind=work-count; mechanism=exact changed viewport constraints trigger one actual owned solve and measure while equal publication is idle
#[test]
fn a_viewport_width_move_re_measures_past_half_a_pixel_and_restamps_only_a_change() {
    on_main(|| {
        let width = openapp_signals::Signal::new(200.0f32);
        let (mut h, controller, calls) = beside_a_rail(1500.37, &width);
        let settled = leaf_work(&h, &calls);
        let extent = controller.content_size_signal().peek().height.to_bits();
        width.set(200.3);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let small = leaf_work(&h, &calls);
        // RootSolve owns exact constraints; the former half-pixel gate belonged
        // to the deleted secondary scroll pass, not to this real solve. Heat 3 /
        // U5-1: the leaf measures through its measure door, which the solve asks
        // a fixed number of times per solve (`per_solve`), not once.
        let per_solve = small.1 - settled.1;
        assert!(
            per_solve > 0,
            "the changed constraint really re-measured the leaf"
        );
        assert_eq!(
            small.0,
            settled.0 + 1,
            "one actual changed-constraint solve"
        );
        assert_eq!(
            controller.content_size_signal().peek().height.to_bits(),
            extent,
            "width-independent content stays bit-equal"
        );
        width.set(230.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(leaf_work(&h, &calls), (small.0 + 1, small.1 + per_solve));
        assert_eq!(
            controller.content_size_signal().peek().height.to_bits(),
            extent
        );
        {
            let __w606_frame_count: u64 = 100;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(leaf_work(&h, &calls), (small.0 + 1, small.1 + per_solve));
    });
}

// SEAM-TEST-TAXONOMY: cell=SCROLL-EXTENT × L7; kind=work-count; mechanism=six alternating width changes produce six actual solves and measures and retain bit-equal extent
#[test]
fn the_same_leaf_measured_again_is_bit_equal_so_the_exact_compare_restamps_nothing() {
    on_main(|| {
        let width = openapp_signals::Signal::new(200.0f32);
        let (mut h, controller, calls) = beside_a_rail(1500.37, &width);
        let settled = leaf_work(&h, &calls);
        let extent = controller.content_size_signal().peek().height.to_bits();
        // Heat 3 / U5-1: measures per changed solve are a fixed `per_solve`.
        width.set(230.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let one = leaf_work(&h, &calls);
        let per_solve = one.1 - settled.1;
        assert!(
            per_solve > 0 && one.0 == settled.0 + 1,
            "one changed solve re-measured the leaf"
        );
        width.set(200.0);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        let settled = leaf_work(&h, &calls);
        for _ in 0..3 {
            width.set(230.0);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                controller.content_size_signal().peek().height.to_bits(),
                extent
            );
            width.set(200.0);
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                controller.content_size_signal().peek().height.to_bits(),
                extent
            );
        }
        assert_eq!(leaf_work(&h, &calls), (settled.0+6, settled.1+6*per_solve),
            "six actual constraint changes cause six content solves/measures, no duplicate pipeline");
        {
            let __w606_frame_count: u64 = 100;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            leaf_work(&h, &calls),
            (settled.0 + 6, settled.1 + 6 * per_solve)
        );
    });
}
