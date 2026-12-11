//! **Public-API next-wave card nw5-rtl-segmented** — `SegmentedControl<T>`
//! must MIRROR its segment bands AND its selection indicator under an RTL base
//! layout direction, and its hit-test must agree with what it painted.
//!
//! # The behavior pinned
//!
//! `SegmentedControl::paint` computes one `segment_rects` band vector that BOTH
//! the label paint, the sliding indicator, and the pointer/keyboard hit-test all
//! flow from. Pre-fix that vector is laid out left-to-right unconditionally —
//! `ctx.direction` is ignored — so under an RTL window:
//!
//!   * the FIRST segment still paints at the LEFT edge (should be the trailing /
//!     right edge), and
//!   * clicking the visually-LEFT segment selects the FIRST value (should select
//!     the value painted there — the LAST segment).
//!
//! The fix mirrors every band about the control's horizontal center when
//! `ctx.direction.is_rtl()`. Because paint, indicator, and hit-test share the ONE
//! band vector, mirroring it once makes all three agree.
//!
//! # What is asserted (band-aid-immune — public API + framebuffer + Signal)
//!
//! Everything is driven through the REAL `WidgetApp::draw` → `Runtime::tick` →
//! paint / event pipeline via `HeadlessHarness` under
//! `set_layout_direction(Rtl)`; the observables are:
//!
//!   1. `first_selected_segment_indicator_sits_at_trailing_edge_under_rtl` — with
//!      the FIRST segment selected, the animated indicator rect (read through the
//!      shared `Rc` handle the paint path drives) sits in the RIGHT half of the
//!      control under RTL and the LEFT half under LTR; a framebuffer probe
//!      confirms the white indicator pill actually paints on the right.
//!   2. `indicator_tracks_the_mirrored_rect_of_the_selected_segment` — the RTL
//!      indicator position for a given selected index equals the LTR indicator
//!      position for the MIRRORED index (`count-1-i`), proving the indicator
//!      tracks the mirrored band of whichever segment is selected — with a
//!      non-degenerate cross-check that the mirror actually moved it.
//!   3. `rtl_hit_test_agrees_with_paint_visual_left_click_selects_last` — a real
//!      pointer click at a visually-LEFT coordinate under RTL writes the LAST
//!      segment's value into the bound `Signal` (the segment painted there),
//!      and a visually-RIGHT click writes the FIRST value; under LTR the same
//!      left click selects the FIRST value. Pure event→Signal observable.
//!
//! AP#18: neutering the RTL band-mirror in `segmented_control/mod.rs::paint`
//! re-REDs all three (indicator stays left, pill stays left, left click selects
//! the first value).

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{LayoutDirection, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Visual>;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_signals::Signal;
use openapp_widget::{animation::Animated, WidgetApp};
use openapp_widgets::{segmented_control, SegmentedControl};

const WINDOW: Size = Size {
    width: 480.0,
    height: 120.0,
};
const COUNT: usize = 3;

/// Snapshot the shared indicator's current animated rect. `None` before the
/// first paint constructs the `Animated`.
fn indicator_rect(handle: &Rc<RefCell<Option<Animated<Rect>>>>) -> Option<Rect> {
    handle.borrow().as_ref().map(|a| a.value_signal().peek())
}

/// Build a 3-segment `u8`-bound control starting on `selected_init`, mounted in
/// a fresh `HeadlessHarness` under `direction`, warmed up so layout converges +
/// the first paint snaps the indicator. Returns the harness, the shared
/// indicator handle, and the retained bound `Signal`.
/// `(harness, shared indicator handle, retained bound signal)`.
type Mounted = (
    HeadlessHarness<WidgetApp>,
    Rc<RefCell<Option<Animated<Rect>>>>,
    Signal<u8>,
);

fn mount(selected_init: u8, direction: LayoutDirection) -> Mounted {
    let selected: Signal<u8> = Signal::new(selected_init);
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
    harness
        .app_mut()
        .set_layout_direction(WindowId::MAIN, direction);
    // Converge layout + construct/snap the indicator on the first paint.
    {
        let __w606_frame_count: u64 = 3;
        let _ = harness.now();
        for _ in 0..__w606_frame_count {
            let _ = harness.tick();
        }
    };
    (harness, indicator, selected)
}

/// The control's laid-out geometry, recovered from the indicator band so the
/// witness makes NO assumption about the root anchor / stretch: `left` = the
/// control's left edge, `cell` = one equal segment width.
struct Geom {
    left: f32,
    cell: f32,
}

/// Recover `Geom` from the indicator rect, given which DECLARATION index is
/// currently selected and the base `direction` — inverting the band-mirror math
/// so the witness does not hardcode where the control lands in the window.
fn geom_from_indicator(ind: Rect, selected_idx: usize, direction: LayoutDirection) -> Geom {
    let cell = ind.size.width;
    // In LTR the selected band's left edge is `left + selected_idx*cell`; in RTL
    // it is `left + (count-1-selected_idx)*cell`.
    let visual_pos = if direction.is_rtl() {
        (COUNT - 1 - selected_idx) as f32
    } else {
        selected_idx as f32
    };
    Geom {
        left: ind.origin.x - visual_pos * cell,
        cell,
    }
}

/// Center-x of the `p`-th VISUAL cell (0 = leftmost on screen).
fn visual_cell_center_x(g: &Geom, p: usize) -> f32 {
    g.left + (p as f32 + 0.5) * g.cell
}

// ── Arm 1 — first segment paints at the trailing (right) edge under RTL ──────

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioral-witness; mechanism=the
// selection indicator (== the first/selected segment's painted band) mirrors to
// the RIGHT half of the control under an RTL base direction.
#[test]
fn first_selected_segment_indicator_sits_at_trailing_edge_under_rtl() {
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

        // First segment (index 0) selected under both bases.
        let (mut ltr_h, ltr_ind, _ls) = mount(0, LayoutDirection::Ltr);
        let (mut rtl_h, rtl_ind, _rs) = mount(0, LayoutDirection::Rtl);

        let ltr = indicator_rect(&ltr_ind).expect("LTR indicator constructed");
        let rtl = indicator_rect(&rtl_ind).expect("RTL indicator constructed");

        // Same control, same selection ⇒ same cell width + same control span; the
        // ONLY difference is which end the first band lands on.
        assert!(
            ltr.size.width > 1.0 && rtl.size.width > 1.0,
            "positive cells"
        );
        let g = geom_from_indicator(ltr, 0, LayoutDirection::Ltr);
        let control_center = g.left + (COUNT as f32 * g.cell) * 0.5;

        // LTR: first segment's band is LEFT of center.
        let ltr_mid = ltr.origin.x + ltr.size.width * 0.5;
        assert!(
            ltr_mid < control_center,
            "LTR baseline: the first (selected) segment band must sit LEFT of the \
             control center ({control_center:.1}); band mid = {ltr_mid:.1}"
        );
        // RTL: first segment's band is RIGHT of center (the trailing edge).
        let rtl_mid = rtl.origin.x + rtl.size.width * 0.5;
        assert!(
            rtl_mid > control_center,
            "RTL: the FIRST segment must paint at the TRAILING (right) edge — its \
             selection-indicator band must sit RIGHT of the control center \
             ({control_center:.1}); band mid = {rtl_mid:.1}. If this is still LEFT, \
             `SegmentedControl::paint` ignored `ctx.direction` and did not mirror \
             the segment bands under RTL."
        );

        // Framebuffer truth — the white indicator pill actually paints on the
        // right under RTL (light mode: `defaults::raised_surface` = white).
        // Probe the left-quarter of the RTL indicator band (clear of the centered
        // label glyph) — must be white; and the far LEFT cell — must NOT be white
        // (it is an unselected segment now).
        let y = rtl.origin.y + rtl.size.height * 0.5;
        let pill_probe_x = rtl.origin.x + rtl.size.width * 0.20;
        let rtl_g = geom_from_indicator(rtl, 0, LayoutDirection::Rtl);
        let left_cell_x = visual_cell_center_x(&rtl_g, 0); // leftmost visual = last segment
        let is_white = |px: [u8; 4]| px[0] > 240 && px[1] > 240 && px[2] > 240;

        let pill_px = rtl_h.pixel_at_logical(pill_probe_x, y);
        assert!(
            is_white(pill_px),
            "framedump(RTL): the white indicator pill must paint over the trailing \
             (right) band where the FIRST segment now lives; probe \
             ({pill_probe_x:.0},{y:.0}) got rgba={pill_px:?}"
        );
        let left_px = rtl_h.pixel_at_logical(left_cell_x, y);
        assert!(
            !is_white(left_px),
            "framedump(RTL): the far-LEFT cell holds an UNSELECTED segment (the last \
             one) — the white pill must NOT be there; probe ({left_cell_x:.0},{y:.0}) \
             got rgba={left_px:?} (still white ⇒ the pill never mirrored right)"
        );

        // And in LTR the pill is on the LEFT (sanity that the probe logic is sound).
        let ltr_pill_x = ltr.origin.x + ltr.size.width * 0.20;
        let ltr_pill_px = ltr_h.pixel_at_logical(ltr_pill_x, ltr.origin.y + ltr.size.height * 0.5);
        assert!(
            is_white(ltr_pill_px),
            "framedump(LTR): the white pill must be over the LEFT band where the first \
             segment lives; probe got rgba={ltr_pill_px:?}"
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

// ── Arm 2 — the indicator tracks the MIRRORED rect of the selected segment ───

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=mechanism-witness; mechanism=the RTL
// indicator position for selected index i equals the LTR position for the
// mirrored index (count-1-i).
#[test]
fn indicator_tracks_the_mirrored_rect_of_the_selected_segment() {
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

        // Read the settled indicator origin.x for (direction, selected index).
        let ind_x = |sel: u8, dir: LayoutDirection| -> Rect {
            let (_h, ind, _s) = mount(sel, dir);
            indicator_rect(&ind).expect("indicator constructed")
        };

        let ltr0 = ind_x(0, LayoutDirection::Ltr); // leftmost band
        let ltr2 = ind_x(2, LayoutDirection::Ltr); // rightmost band
        let rtl0 = ind_x(0, LayoutDirection::Rtl); // mirrored ⇒ rightmost band
        let rtl2 = ind_x(2, LayoutDirection::Rtl); // mirrored ⇒ leftmost band

        // Mirror identity: selecting segment 0 under RTL lands the indicator on
        // the SAME band as selecting segment 2 (count-1-0) under LTR, and vice
        // versa. Tolerance covers sub-pixel snap only.
        assert!(
            (rtl0.origin.x - ltr2.origin.x).abs() < 1.0,
            "RTL selected=0 must track the MIRRORED band = LTR selected=2 \
             (rightmost). rtl0.x={:.2}, ltr2.x={:.2}",
            rtl0.origin.x,
            ltr2.origin.x
        );
        assert!(
            (rtl2.origin.x - ltr0.origin.x).abs() < 1.0,
            "RTL selected=2 must track the MIRRORED band = LTR selected=0 \
             (leftmost). rtl2.x={:.2}, ltr0.x={:.2}",
            rtl2.origin.x,
            ltr0.origin.x
        );

        // Non-degenerate: the mirror actually MOVED the indicator (the two bands
        // are more than a cell apart), so the equalities above are not the trivial
        // "everything is at the same x" pass.
        assert!(
            (ltr0.origin.x - ltr2.origin.x).abs() > ltr0.size.width * 0.5,
            "guard: LTR segment 0 and segment 2 bands must be genuinely distinct \
             (>{:.1} apart); got {:.2} vs {:.2}",
            ltr0.size.width * 0.5,
            ltr0.origin.x,
            ltr2.origin.x
        );
        // And RTL selected=0 must NOT coincide with LTR selected=0 — proof the
        // mirror fired rather than being a no-op.
        assert!(
            (rtl0.origin.x - ltr0.origin.x).abs() > ltr0.size.width * 0.5,
            "the RTL mirror must MOVE the first-segment indicator off its LTR \
             position; rtl0.x={:.2} vs ltr0.x={:.2} (unchanged ⇒ mirror never fired)",
            rtl0.origin.x,
            ltr0.origin.x
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}

// ── Arm 3 — hit-test agrees with paint (click the visually-left segment) ─────

// SEAM-TEST-TAXONOMY: cell=D2 × L4; kind=behavioral-witness; mechanism=a real
// pointer click at a visually-left coordinate under RTL selects the segment
// PAINTED there (the last one), proving hit-test consumes the same mirrored
// band vector paint drew.
#[test]
fn rtl_hit_test_agrees_with_paint_visual_left_click_selects_last() {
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

        // ── RTL: click the visually-LEFT cell ⇒ selects the LAST segment. ──
        let (mut h, ind, selected) = mount(1, LayoutDirection::Rtl);
        let band = indicator_rect(&ind).expect("indicator constructed");
        // selected_init = 1 ⇒ middle band is unchanged by the mirror; recover geom
        // from it (middle stays middle, mirror of index 1 in a 3-set is index 1).
        let g = geom_from_indicator(band, 1, LayoutDirection::Rtl);
        let y = band.origin.y + band.size.height * 0.5;

        let left_x = visual_cell_center_x(&g, 0); // leftmost VISUAL cell
        let right_x = visual_cell_center_x(&g, COUNT - 1); // rightmost VISUAL cell

        h.click_at(openapp_geo::space::Point::new(left_x, y));
        assert_eq!(
            selected.peek(),
            2u8,
            "RTL hit-test: clicking the visually-LEFT cell (x={left_x:.0}) must select \
             the segment PAINTED there — the LAST one (value 2). Got {}. If it is 0, \
             the hit-test read an UN-mirrored band vector while paint mirrored (or \
             neither mirrored) — paint and hit-test disagree.",
            selected.peek()
        );

        h.click_at(openapp_geo::space::Point::new(right_x, y));
        assert_eq!(
            selected.peek(),
            0u8,
            "RTL hit-test: clicking the visually-RIGHT cell (x={right_x:.0}) must select \
             the FIRST segment (value 0), which mirrors to the trailing edge. Got {}.",
            selected.peek()
        );

        // ── LTR contrast: the SAME visually-left click selects the FIRST value. ──
        let (mut lh, lind, lsel) = mount(1, LayoutDirection::Ltr);
        let lband = indicator_rect(&lind).expect("indicator constructed");
        let lg = geom_from_indicator(lband, 1, LayoutDirection::Ltr);
        let ly = lband.origin.y + lband.size.height * 0.5;
        lh.click_at(openapp_geo::space::Point::new(
            visual_cell_center_x(&lg, 0),
            ly,
        ));
        assert_eq!(
            lsel.peek(),
            0u8,
            "LTR baseline: clicking the visually-LEFT cell must select the FIRST \
             segment (value 0). Got {}.",
            lsel.peek()
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}
