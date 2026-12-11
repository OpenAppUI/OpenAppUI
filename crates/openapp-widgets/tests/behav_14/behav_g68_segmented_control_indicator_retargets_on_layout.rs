//! G68 regression witnesses — the `SegmentedControl` active-segment
//! indicator must RE-TARGET when a pure LAYOUT change moves or resizes the
//! control, not only when the bound selection changes.
//!
//! # The bug this pins
//!
//! `SegmentedControl::paint` re-solves `target_rect` from the live per-segment
//! rects every frame, but the ONLY path that re-pointed the `Animated<Rect>`
//! indicator at it was the selection-change branch (`if !same_as_last`). A
//! frame where the control got wider (a rail drag) or moved down (a window-
//! height change) but the selection HELD matched `same_as_last`, so
//! `animate_to` was never called and the indicator kept painting at the rect
//! captured under the OLD geometry. It never converged — `settle` for a full
//! second left it stranded (consumer G68: a bare label-less white pill loose
//! in the panel; at larger displacements a clipped sliver, or the pill clipped
//! away entirely so the selected segment silently lost its marker).
//!
//! # Fix semantics (agreed with the consumer)
//!
//! Track the last indicator TARGET. Selection changed → `animate_to` (unchanged
//! ~150ms ease). Selection held but `target_rect` moved → `snap_to` (rigid,
//! native-style: a continuous drag must not accumulate ease lag, and a layout
//! change is not a user-visible transition). No target move → nothing (a static
//! control never re-snaps).
//!
//! # What is asserted (four arms)
//!
//! 1. `indicator_snaps_to_new_segment_rect_on_horizontal_relocation` — the
//!    horizontal consumer arm. Select a segment whose ORIGIN moves as the cells
//!    widen (index 2 of 3), then widen the window across THREE consecutive re-
//!    layouts and assert the indicator equals the selected segment's live rect
//!    ON THE SAME FRAME each time (a snap, no ease lag).
//! 2. `indicator_follows_control_after_vertical_relocation` — the vertical
//!    consumer arm. A spacer pins the control at the column's foot; growing the
//!    window height moves it DOWN, and the indicator must land inside the
//!    selected segment on the resize frame.
//!
//!    Re-pointed (S2, main-green R4 §8) per `docs/geometry-ownership.md:130`
//!    ("… segment regions are preparation outputs. … Segment indicator
//!    retargeting happens during preparation rather than painting.") and
//!    `docs/selection-controls-inventory.md:41` (dispatch "compared those
//!    coordinates directly with local prepared segment rectangles … now
//!    translates by its committed origin"): since b46801d00 the prepared
//!    segment bands + the indicator the two `*_handle_for_test` handles expose
//!    are widget-LOCAL (origin zero), and `paint` offsets them by the
//!    committed origin. A PURE relocation therefore moves the control's
//!    COMMITTED bounds (read through the harness) while the local bands are
//!    byte-stable — the arm now pins exactly that: the committed box moved
//!    down, the local band did not change, and the indicator still equals it.
//! 3. `selection_change_still_eases` — the ease path is untouched: a selection
//!    flip animates (indicator in flight mid-duration, not snapped).
//! 4. `static_frames_do_not_respin_the_indicator` — no layout change → no
//!    spurious re-snap: the indicator rect is byte-stable and never enters the
//!    animating state across many idle frames.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Visual>;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{animation::Animated, WidgetApp};
use openapp_widgets::{column, segmented_control, spacer, SegmentedControl};

const WINDOW: Size = Size {
    width: 480.0,
    height: 120.0,
};

/// Snapshot the shared indicator's current animated rect. `None` before the
/// first paint constructs the `Animated`.
fn indicator_rect(handle: &Rc<RefCell<Option<Animated<Rect>>>>) -> Option<Rect> {
    handle.borrow().as_ref().map(|a| a.value_signal().peek())
}

/// Snapshot segment `idx`'s live layout rect (the oracle the indicator must
/// track). `None` before the first layout pass, or if `idx` is out of range.
fn segment_rect(handle: &Rc<dyn Fn() -> Option<Rc<Vec<Rect>>>>, idx: usize) -> Option<Rect> {
    handle()?.get(idx).copied()
}

fn approx_eq<S>(a: openapp_geo::space::Rect<S>, b: openapp_geo::space::Rect<S>, tol: f32) -> bool {
    (a.origin.x - b.origin.x).abs() <= tol
        && (a.origin.y - b.origin.y).abs() <= tol
        && (a.size.width - b.size.width).abs() <= tol
        && (a.size.height - b.size.height).abs() <= tol
}

/// **Arm 1 — horizontal relocation (consumer's rail-drag arm).**
#[test]
fn indicator_snaps_to_new_segment_rect_on_horizontal_relocation() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(false);

        // Index 2 of 3: its left edge is TWO cell-widths in, so widening the
        // control both grows AND shifts the target rect — the case the old
        // code dropped (a left-anchored segment 0 would only mis-size, not
        // mis-place).
        let selected: Signal<u8> = Signal::new(2);
        let ctrl: SegmentedControl<u8> = segmented_control(selected.clone())
            .segment(0u8, "One")
            .segment(1u8, "Two")
            .segment(2u8, "Three");
        let indicator = ctrl.indicator_handle_for_test();
        let seg_rects = ctrl.segment_rects_handle_for_test();

        let app = WidgetApp::new_once(|| WidgetApp::root(ctrl));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Baseline: the indicator sits on segment 2 at the initial width.
        let base_seg = segment_rect(&seg_rects, 2).expect("segment 2 laid out");
        let base_ind = indicator_rect(&indicator).expect("indicator constructed");
        assert!(
            approx_eq(base_ind, base_seg, 1.0),
            "baseline: indicator {base_ind:?} must sit on segment 2 {base_seg:?}"
        );

        // Drive THREE consecutive widenings; after each, the indicator must
        // equal the freshly-relocated segment rect ON THE SAME FRAME (a snap,
        // no accumulated ease lag).
        let mut last_left = base_seg.origin.x;
        for (i, width) in [640.0_f32, 820.0, 1000.0].into_iter().enumerate() {
            harness.resize(Size {
                width,
                height: WINDOW.height,
            });
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };

            let seg = segment_rect(&seg_rects, 2).expect("segment 2 re-laid out");
            let ind = indicator_rect(&indicator).expect("indicator present");

            // Sanity: the segment genuinely moved right this frame (so the arm
            // is exercising the relocation path, not a no-op).
            assert!(
                seg.origin.x > last_left + 1.0,
                "step {i}: segment 2 must move right as the control widens \
                 (prev left {last_left}, now {})",
                seg.origin.x
            );
            last_left = seg.origin.x;

            assert!(
                approx_eq(ind, seg, 1.5),
                "step {i} (width {width}): the indicator must SNAP to the \
                 relocated segment 2 on the same frame — indicator {ind:?}, \
                 segment {seg:?}. A stale rect here is the G68 stranded pill."
            );
            // A layout re-target is a snap, not a slide: no animation in flight.
            let animating = indicator
                .borrow()
                .as_ref()
                .map(|a| a.is_animating())
                .unwrap_or(false);
            assert!(
                !animating,
                "step {i}: a layout relocation must SNAP, not slide — the \
                 indicator must not be animating after the resize frame"
            );
        }

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

/// **Arm 2 — vertical relocation (consumer's window-height arm).**
#[test]
fn indicator_follows_control_after_vertical_relocation() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(false);

        let selected: Signal<u8> = Signal::new(1);
        let ctrl: SegmentedControl<u8> = segmented_control(selected.clone())
            .segment(0u8, "Auto")
            .segment(1u8, "Review");
        let indicator = ctrl.indicator_handle_for_test();
        let seg_rects = ctrl.segment_rects_handle_for_test();

        // A flex spacer pins the control at the column's FOOT, so growing the
        // window height pushes the control DOWN — the vertical analog of the
        // rail drag.
        let app = WidgetApp::new_once(|| WidgetApp::root(column().child(spacer()).child(ctrl)));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = Size {
                width: 300.0,
                height: 400.0,
            };
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The control's COMMITTED (window-space) box — the origin `paint`
        // offsets the local bands by. Read through the harness, independent
        // of the widget's own caches.
        let seg_id = *harness
            .app()
            .runtime(WindowId::MAIN)
            .expect("the MAIN window runtime exists")
            .find(openapp_platform::query::Query::of::<SegmentedControl<u8>>())
            .first()
            .expect("the segmented control is mounted");
        let committed = |h: &HeadlessHarness<WidgetApp>| {
            h.widget_bounds(seg_id)
                .expect("the segmented control has committed bounds")
        };
        let base_box = committed(&harness);

        let base_seg = segment_rect(&seg_rects, 1).expect("Review segment laid out");
        let base_ind = indicator_rect(&indicator).expect("indicator constructed");
        assert!(
            approx_eq(base_ind, base_seg, 1.0),
            "baseline: indicator {base_ind:?} on Review segment {base_seg:?}"
        );
        // The prepared band is widget-local: it tiles the committed box from
        // origin zero (index 1 of 2 ⇒ its left edge is one cell in).
        assert!(
            base_seg.origin.y.abs() < 1e-3
                && (base_seg.origin.x - base_box.size.width * 0.5).abs() < 1.0,
            "baseline: the prepared Review band {base_seg:?} is widget-local \
             within the committed box {base_box:?}"
        );

        // Grow the window by 8px — the deterministic small-displacement case
        // from the consumer brief: enough to move the control, small enough
        // that a stranded pill is still on-screen (a failure reads as "wrong
        // place", not "absent").
        harness.resize(Size {
            width: 300.0,
            height: 408.0,
        });
        harness.settle(Duration::from_millis(16), 20);

        let after_box = committed(&harness);
        let seg = segment_rect(&seg_rects, 1).expect("Review segment re-laid out");
        let ind = indicator_rect(&indicator).expect("indicator present");
        assert!(
            after_box.origin.y > base_box.origin.y + 1.0,
            "the control must move DOWN when the window grows (committed y {} → {})",
            base_box.origin.y,
            after_box.origin.y
        );
        assert!(
            (after_box.size.height - base_box.size.height).abs() < 1e-3
                && approx_eq(seg, base_seg, 1e-3),
            "a pure relocation is not a resize: the widget-local Review band \
             must be byte-stable ({base_seg:?} → {seg:?}; box {base_box:?} → \
             {after_box:?})"
        );
        assert!(
            approx_eq(ind, seg, 1.5),
            "the indicator must still target the Review band after the \
             relocation frame — indicator {ind:?}, segment {seg:?}. A stale \
             band here is the G68 pill stranded off its segment."
        );
        // Window-space: the pill paints at `committed + local`, inside the
        // relocated box and moved down by the same displacement as the box.
        let pill_top = after_box.origin.y + ind.origin.y;
        assert!(
            (pill_top
                - (base_box.origin.y + base_ind.origin.y)
                - (after_box.origin.y - base_box.origin.y))
                .abs()
                < 1.5
                && pill_top >= after_box.origin.y - 1e-3
                && pill_top + ind.size.height <= after_box.origin.y + after_box.size.height + 1e-3,
            "the painted pill (committed + local = y {pill_top}) must follow the \
             control down by the box displacement and stay inside {after_box:?}"
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

/// **Arm 3 — selection change still EASES.** The layout-snap path must not
/// have cannibalised the selection-change slide.
#[test]
fn selection_change_still_eases() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(false);

        let selected: Signal<u8> = Signal::new(0);
        let ctrl: SegmentedControl<u8> = segmented_control(selected.clone())
            .segment(0u8, "One")
            .segment(1u8, "Two")
            .segment(2u8, "Three");
        let indicator = ctrl.indicator_handle_for_test();
        let seg_rects = ctrl.segment_rects_handle_for_test();

        let app = WidgetApp::new_once(|| WidgetApp::root(ctrl));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let seg0 = segment_rect(&seg_rects, 0).expect("segment 0");
        let seg2 = segment_rect(&seg_rects, 2).expect("segment 2");

        // Flip to segment 2. A bare `tick` computes a ~0 wall-clock animation
        // delta in the fast headless loop, so drive the slide with EXPLICIT
        // deltas: the first `advance` kicks `animate_to` (paint fires the
        // change), the second moves the in-flight track ~40ms into its ~150ms
        // duration — a deterministic mid-point.
        selected.set(2u8);
        harness.advance(Duration::from_millis(1));
        harness.advance(Duration::from_millis(40));

        let mid = indicator_rect(&indicator).expect("indicator present");
        assert!(
            mid.origin.x > seg0.origin.x + 1.0 && mid.origin.x < seg2.origin.x - 1.0,
            "selection change must EASE: mid-flight indicator origin.x {} must \
             sit strictly between segment 0 ({}) and segment 2 ({}). If it is \
             already at the target the slide was replaced by a snap.",
            mid.origin.x,
            seg0.origin.x,
            seg2.origin.x
        );

        // And it settles onto the target.
        harness.settle(Duration::from_millis(16), 64);
        {
            let __w606_frame_count: u64 = 1;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let done = indicator_rect(&indicator).expect("indicator present");
        assert!(
            approx_eq(done, seg2, 1.5),
            "the slide must land on segment 2 — indicator {done:?}, segment {seg2:?}"
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

/// **Arm 4 — no spurious re-snap when nothing moves.** A static control's
/// indicator is byte-stable and never animates across many idle frames — the
/// `target_moved` guard must suppress redundant snaps.
#[test]
fn static_frames_do_not_respin_the_indicator() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(false);

        let selected: Signal<u8> = Signal::new(1);
        let ctrl: SegmentedControl<u8> = segmented_control(selected.clone())
            .segment(0u8, "One")
            .segment(1u8, "Two")
            .segment(2u8, "Three");
        let indicator = ctrl.indicator_handle_for_test();

        let app = WidgetApp::new_once(|| WidgetApp::root(ctrl));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let settled = indicator_rect(&indicator).expect("indicator constructed");
        for i in 0..30 {
            {
                let __w606_frame_count: u64 = 1;
                let _ = harness.now();
                for _ in 0..__w606_frame_count {
                    let _ = harness.tick();
                }
            };
            let now = indicator_rect(&indicator).expect("indicator present");
            assert_eq!(
                now, settled,
                "frame {i}: a static control's indicator must not drift — \
                 a spurious snap would perturb {settled:?} to {now:?}"
            );
        }

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}
