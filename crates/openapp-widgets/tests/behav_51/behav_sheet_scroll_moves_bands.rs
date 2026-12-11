//! **A sheet scrolls by moving the pixels of its bands.**
//!
//! A sheet paints its own cells, in up to eight bands: the four quadrants a
//! frozen row and column make, and the pinned and scrolling part of each
//! header strip. Each band follows the scroll offset on the axes it is not
//! frozen on. Real stack: a `SheetView` in a `HeadlessHarness` window, its
//! offset written through its `ScrollController`, pixels read back from the
//! window's framebuffer. Every step holds one invariant: the frame it leaves
//! equals a full repaint of the same state, byte for byte. A step shorter
//! than about half a band must also repaint only a small part of the window,
//! along one axis or both, and whatever fraction of a pixel it is: banded
//! content sits on whole device pixels.

#![forbid(unsafe_code)]

use openapp_geo::space::{Content, Point};
use openapp_geo::{LayoutDirection, Size};
use openapp_grid::engine::{AxisMetrics, Frozen};
use openapp_model::{CellAddr, CellContent, CellValue, SparseGridModel};
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::{Sizable, WidgetApp};
use openapp_widgets::{ScrollController, SheetCellPresentation, SheetView};
use std::rc::Rc;

use crate::common::on_main;

const WIN: Size = Size {
    width: 480.0,
    height: 360.0,
};

/// A sheet with a frozen row and column, text in most cells, text that runs
/// over its empty neighbours, striped backgrounds and a wide selection of
/// nothing in particular: what a scroll step has to carry.
fn sheet(direction: LayoutDirection) -> (HeadlessHarness<WidgetApp>, ScrollController) {
    sheet_at(direction, 1.0)
}

/// [`sheet`] in a window of `scale` device pixels to the unit.
fn sheet_at(
    direction: LayoutDirection,
    scale: f32,
) -> (HeadlessHarness<WidgetApp>, ScrollController) {
    let model = Rc::new(SparseGridModel::new());
    for row in 0..120u32 {
        for col in 0..24u32 {
            let text = match (row % 7, col % 5) {
                // Runs over the empty cells after it.
                (3, 1) => format!("a long label that starts in row {row} and runs on"),
                (3, 2 | 3) => continue,
                _ => format!("r{row}c{col}"),
            };
            model.set_cell(
                CellAddr::new(row, col),
                CellContent::Value(CellValue::Text(text)),
            );
        }
    }
    let scroll = ScrollController::new();
    let (data, scrolling) = (model.clone(), scroll.clone());
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            SheetView::from_shared_model(data.clone())
                .row_axis(AxisMetrics::new(120, 32.0))
                .col_axis(AxisMetrics::new(24, 80.0))
                .frozen(Frozen::new(1, 1))
                .scroll(scrolling.clone())
                .text_overflow(true)
                .cell_presentation(|cell| {
                    let mut look = SheetCellPresentation::default();
                    if cell.addr().row % 2 == 1 {
                        look.background = Some(openapp_paint::Color::rgb(236, 240, 250).into());
                    }
                    if cell.addr().row % 9 == 4 && cell.addr().col % 4 == 2 {
                        look.background = Some(openapp_paint::Color::rgb(60, 40, 120).into());
                        look.color = Some(openapp_paint::Color::rgb(255, 255, 255).into());
                    }
                    look
                })
                .width(WIN.width)
                .height(WIN.height),
        )
    });
    let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
        .scale_factor(scale)
        .install(app);
    h.tick_until_idle();
    if direction.is_rtl() {
        h.app_mut()
            .set_layout_direction(openapp_platform::WindowId::MAIN, direction);
        h.tick_until_idle();
    }
    (h, scroll)
}

/// The share of the window the last frame repainted.
fn damage_share(h: &HeadlessHarness<WidgetApp>) -> f32 {
    let area: f32 = h
        .last_damage_rects()
        .iter()
        .map(|r| r.size.width * r.size.height)
        .sum();
    area / (WIN.width * WIN.height)
}

/// The shown frame must equal a full repaint of the same state. The full
/// repaint is also what the next step's move rests on.
#[track_caller]
fn assert_equals_full_repaint(h: &mut HeadlessHarness<WidgetApp>, what: &str) {
    let shown = h.framebuffer_rgba();
    h.faults().force_full_clear_next();
    let _ = h.tick();
    let full = h.framebuffer_rgba();
    let differing = shown.iter().zip(&full).filter(|(a, b)| a != b).count();
    assert_eq!(
        differing, 0,
        "{what}: {differing} bytes differ from a full repaint"
    );
}

/// Scroll to `to` and paint the frame that shows it.
#[track_caller]
fn scroll_to(h: &mut HeadlessHarness<WidgetApp>, scroll: &ScrollController, to: (f32, f32)) {
    let before = h.framebuffer_rgba();
    scroll.scroll_to(Point::<Content>::new(to.0, to.1));
    let _ = h.tick();
    assert_ne!(
        before,
        h.framebuffer_rgba(),
        "premise: scrolling to {to:?} changes the window"
    );
}

/// Steps along one axis by whole device pixels, each short enough that
/// moving the bands beats repainting them: every one must be a move.
const MOVES: [(f32, f32); 6] = [
    (0.0, 32.0),
    (0.0, 96.0),
    (0.0, 64.0),
    (80.0, 64.0),
    (160.0, 64.0),
    (80.0, 64.0),
];

fn moves_stay_exact_and_small(direction: LayoutDirection) {
    let (mut h, scroll) = sheet(direction);
    // A full repaint first: it records what each band holds.
    assert_equals_full_repaint(&mut h, "at rest");
    for to in MOVES {
        scroll_to(&mut h, &scroll, to);
        let share = damage_share(&h);
        assert!(
            share < 0.4,
            "{direction:?}: the step to {to:?} repainted {:.0}% of the window; it should move \
             the bands and repaint what that exposed",
            share * 100.0
        );
        assert_equals_full_repaint(&mut h, &format!("{direction:?}, after the step to {to:?}"));
    }
}

#[test]
fn a_step_along_one_axis_moves_the_bands_that_follow_it() {
    on_main(|| moves_stay_exact_and_small(LayoutDirection::Ltr));
}

#[test]
fn a_mirrored_sheet_moves_its_bands_the_other_way() {
    on_main(|| moves_stay_exact_and_small(LayoutDirection::Rtl));
}

#[test]
fn steps_that_are_no_plain_move_stay_exact() {
    on_main(|| {
        let (mut h, scroll) = sheet(LayoutDirection::Ltr);
        assert_equals_full_repaint(&mut h, "at rest");
        // Both axes at once, a part of a device pixel, a jump past the
        // window, and back to the start: moved or repainted, the frame is
        // the one a full repaint gives.
        for to in [
            (80.0, 32.0),
            (80.0, 45.25),
            (1200.0, 2600.0),
            (1040.0, 2600.0),
            (0.0, 0.0),
        ] {
            scroll_to(&mut h, &scroll, to);
            assert_equals_full_repaint(&mut h, &format!("after the step to {to:?}"));
        }
    });
}

#[test]
fn steps_that_build_on_moved_frames_stay_exact() {
    on_main(|| {
        let (mut h, scroll) = sheet(LayoutDirection::Ltr);
        assert_equals_full_repaint(&mut h, "at rest");
        // No full repaint in between: each move starts from the pixels the
        // last one left.
        for step in 1..=12u32 {
            scroll_to(&mut h, &scroll, (0.0, 32.0 * step as f32));
        }
        for step in 1..=4u32 {
            scroll_to(&mut h, &scroll, (80.0 * step as f32, 384.0));
        }
        assert!(
            damage_share(&h) < 0.4,
            "the last of a run of steps still moves the bands"
        );
        assert_equals_full_repaint(&mut h, "after a run of moves");
    });
}

/// Take each step, which must repaint less than `most` of the window and
/// leave the frame a full repaint gives.
#[track_caller]
fn steps_stay_small(
    h: &mut HeadlessHarness<WidgetApp>,
    scroll: &ScrollController,
    steps: &[(f32, f32)],
    most: f32,
    what: &str,
) {
    for &to in steps {
        scroll.scroll_to(Point::<Content>::new(to.0, to.1));
        let _ = h.tick();
        let share = damage_share(h);
        assert!(
            share < most,
            "{what}: the step to {to:?} repainted {:.0}% of the window",
            share * 100.0
        );
        assert_equals_full_repaint(h, &format!("{what}, after the step to {to:?}"));
    }
}

#[test]
fn a_step_along_both_axes_moves_the_bands() {
    on_main(|| {
        for direction in [LayoutDirection::Ltr, LayoutDirection::Rtl] {
            let (mut h, scroll) = sheet(direction);
            assert_equals_full_repaint(&mut h, "at rest");
            // What a finger on a trackpad sends: mostly down, a little
            // across, and back again.
            steps_stay_small(
                &mut h,
                &scroll,
                &[
                    (3.0, 39.0),
                    (5.0, 60.0),
                    (40.0, 100.0),
                    (33.0, 71.0),
                    (64.0, 40.0),
                ],
                0.4,
                &format!("{direction:?}"),
            );
        }
    });
}

#[test]
fn a_step_of_part_of_a_pixel_moves_whole_pixels_or_nothing() {
    on_main(|| {
        let (mut h, scroll) = sheet(LayoutDirection::Ltr);
        assert_equals_full_repaint(&mut h, "at rest");
        // Each lands between two pixels and crosses at least one.
        steps_stay_small(
            &mut h,
            &scroll,
            &[(0.0, 10.4), (0.0, 22.75), (7.5, 30.2), (6.3, 41.9)],
            0.4,
            "part of a pixel",
        );
        // These reach no other pixel on either axis: nothing of the cells
        // is repainted, only the strips the bars' thumbs run in.
        steps_stay_small(
            &mut h,
            &scroll,
            &[(6.1, 42.2), (6.4, 41.6)],
            0.12,
            "less than a pixel",
        );
    });
}

#[test]
fn a_denser_window_moves_by_its_own_pixels() {
    on_main(|| {
        // At 2 every band edge is on a device pixel and every step moves.
        // At the others the bands' own edges fall between pixels, so there
        // is no block of pixels to move: the frame only has to be right.
        for (scale, most) in [(2.0_f32, 0.4), (1.25, 1.01), (1.5, 1.01)] {
            let (mut h, scroll) = sheet_at(LayoutDirection::Ltr, scale);
            assert_equals_full_repaint(&mut h, "at rest");
            // Half a unit is one device pixel at 2; at the others the steps
            // land between pixels.
            steps_stay_small(
                &mut h,
                &scroll,
                &[
                    (0.0, 0.5),
                    (0.0, 16.5),
                    (2.5, 30.0),
                    (10.3, 47.7),
                    (4.0, 20.8),
                    (0.0, 64.0),
                ],
                most,
                &format!("at {scale}"),
            );
        }
    });
}
