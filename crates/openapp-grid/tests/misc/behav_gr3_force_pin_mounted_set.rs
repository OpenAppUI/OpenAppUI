//! # BEHAVIORAL — phase7.7 GR3-c edit force-pin (`p7-7-32`)
//!
//! The band-aid-immune, AP#18-observable proof of the engine half of the
//! editing-cell force-pin. It complements the SOURCE-PRESENCE gate in
//! `crates/openapp-widgets/tests/behav_40/behav_gr3_editing_cell_pinned_in_window.rs`
//! (which pins the `pinned` slot / `compute_with_edit_pin` / `contains`
//! signatures off disk): THIS file drives the REAL production values through
//! [`GridWindow::compute_with_edit_pin`] +
//! [`VisibleGrid::contains`](openapp_grid::engine::VisibleGrid::contains) and
//! asserts the mounted-set membership an out-of-window editing cell reports.
//!
//! ## The load-bearing observable
//!
//! With an edit live in a cell that has scrolled BEYOND the 2D window, the
//! mounted-set membership the host consults per candidate cell
//! (`VisibleGrid::contains`) must still report the editing cell MOUNTED — so the
//! host does not tear its in-cell editor down mid-edit (INDEX D8: commit-on-
//! scroll-out is rejected as surprising silent data loss). A non-pinned cell in
//! the same out-of-window position must report NOT mounted.
//!
//! ## AP#18 revert-replay
//!
//! Narrowing `contains` back to a `rows`×`cols`-only test (dropping
//! `|| self.pinned == Some(addr)`), or dropping `compute_with_edit_pin`'s
//! `editing` arg so `pinned` is always `None`, makes
//! [`force_pinned_cell_is_mounted_when_scrolled_out`] and
//! [`force_pin_holds_when_cell_scrolls_out_on_both_axes`] re-RED (the editing
//! cell reports NOT mounted). Restore → GREEN.

#![forbid(unsafe_code)]

use openapp_geo::{Point, Rect};
use openapp_grid::engine::{AxisMetrics, GridWindow};
use openapp_model::CellAddr;

/// A 20px-uniform 1000×1000 grid, a 100×100 viewport scrolled to `(210, 210)`,
/// so the 2D window is `rows 10..16 × cols 10..16` — the shared oracle fixture.
fn scrolled_window() -> (AxisMetrics, AxisMetrics, Rect, Point) {
    let rows = AxisMetrics::new(1000, 20.0);
    let cols = AxisMetrics::new(1000, 20.0);
    let viewport = Rect::new(0.0, 0.0, 100.0, 100.0);
    let offset = Point::new(210.0, 210.0);
    (rows, cols, viewport, offset)
}

// ════════════════════════════════════════════════════════════════════════════
// The core force-pin: an editing cell scrolled OUT of the window is still a
// mounted-set member ONLY because it is pinned; a non-pinned cell in the same
// position is not. This is the `|| self.pinned == Some(addr)` disjunct.
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn force_pinned_cell_is_mounted_when_scrolled_out() {
    let (rows, cols, viewport, offset) = scrolled_window();

    // The editing cell sits ABOVE-LEFT of the window (row 3, col 3) — well
    // outside `rows 10..16 × cols 10..16`.
    let editing = CellAddr::new(3, 3);
    let visible = GridWindow::compute_with_edit_pin(&rows, &cols, viewport, offset, Some(editing));

    // The 2D window is unchanged from `compute` — the pin does not perturb it.
    assert_eq!(visible.rows, 10..16);
    assert_eq!(visible.cols, 10..16);
    assert_eq!(visible.pinned, Some(editing));

    // The editing cell reports MOUNTED even though it is outside both ranges —
    // the force-pin. Reverting the pinned disjunct re-REDs this.
    assert!(
        visible.contains(editing),
        "the force-pinned editing cell must be a mounted-set member when scrolled out"
    );

    // A DIFFERENT cell in the same out-of-window region is NOT mounted — the pin
    // holds exactly one cell, not the whole off-window region.
    assert!(
        !visible.contains(CellAddr::new(2, 2)),
        "a non-pinned out-of-window cell must NOT be a mounted-set member"
    );

    // A cell inside the window is mounted the ordinary way (range test).
    assert!(visible.contains(CellAddr::new(11, 11)));
}

// ════════════════════════════════════════════════════════════════════════════
// The pin test is axis-independent: a cell scrolled out on BOTH axes is still
// force-pinned (a row-only or col-only pin cheat is caught).
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn force_pin_holds_when_cell_scrolls_out_on_both_axes() {
    let (rows, cols, viewport, offset) = scrolled_window();
    // Cell (0, 0): out of the window on the row axis AND the col axis.
    let editing = CellAddr::new(0, 0);
    let visible = GridWindow::compute_with_edit_pin(&rows, &cols, viewport, offset, Some(editing));
    assert!(
        visible.contains(editing),
        "the pin must hold regardless of which axis (or both) scrolled the cell out"
    );
}

// ════════════════════════════════════════════════════════════════════════════
// A cell that is BOTH inside the window AND pinned is a single member — the
// range test already includes it; the pin does not double-report. (The host
// keys its mount diff on `CellAddr`, so a windowed+pinned cell mounts once.)
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn pinned_cell_inside_window_is_mounted_once() {
    let (rows, cols, viewport, offset) = scrolled_window();
    let editing = CellAddr::new(12, 12); // inside `rows 10..16 × cols 10..16`
    let visible = GridWindow::compute_with_edit_pin(&rows, &cols, viewport, offset, Some(editing));
    assert!(visible.contains(editing));
    assert_eq!(visible.pinned, Some(editing));
}

// ════════════════════════════════════════════════════════════════════════════
// Pin cleared on commit/cancel: `compute_with_edit_pin(.., None)` yields
// `pinned == None`, so a previously-pinned, now-out-of-window cell correctly
// reports NOT mounted (the pin is not sticky) — and the whole result equals
// `compute` (the non-editing frame path is unchanged).
// ════════════════════════════════════════════════════════════════════════════
#[test]
fn cleared_pin_unmounts_out_of_window_cell_and_equals_compute() {
    let (rows, cols, viewport, offset) = scrolled_window();
    let was_editing = CellAddr::new(3, 3);

    let none_pin = GridWindow::compute_with_edit_pin(&rows, &cols, viewport, offset, None);
    assert_eq!(none_pin.pinned, None);
    assert!(
        !none_pin.contains(was_editing),
        "with the pin cleared, the out-of-window cell must unmount"
    );

    // The non-editing path is identical to the plain 2D window.
    let plain = GridWindow::compute(&rows, &cols, viewport, offset);
    assert_eq!(none_pin, plain);
}
