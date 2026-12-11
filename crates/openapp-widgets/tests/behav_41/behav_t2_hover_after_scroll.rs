//! **Card T2 · Auditor 5 — after a wheel Scroll with the pointer STILL,
//! exactly one row carries HOVER and it is the row now under the cursor.**
//! Pins A1-13 (`hovered_widget` is re-resolved only on MouseMove/MouseLeave;
//! the wheel-Scroll arm never re-hit-tests, so HOVER sticks to the
//! scrolled-away row).
//!
//! Real stack: a `scroll_area` of hoverable rows in a short window; the
//! observable is the arena HOVER pseudo-bit on each row, read through the
//! runtime after a `MouseMove` and again after a pointer-still `Scroll`.
//!
//! ## Expected at bd20dafc7
//! * `hover_resolves_on_mousemove` GREEN — a MouseMove sets HOVER on exactly
//!   the row under the cursor (proves the harness hover path + the observable
//!   work; it is the auditor's teeth control).
//! * `hover_re_resolves_after_wheel_scroll` **RED** — after the viewport
//!   scrolls a different row under the still cursor, HOVER stays on the
//!   scrolled-away row instead of moving to the row now under the cursor.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_widget::{pseudo, WidgetApp};
use openapp_widgets::{button, column, scroll_area};

use crate::behav_t2_common::*;

/// A deliberately short viewport so even a divisor-collapsed row count
/// overflows and scrolls.
const WIN_SHORT: Size = Size {
    width: 320.0,
    height: 120.0,
};

/// Build a scroll_area of `n` hoverable rows (buttons) as the root.
fn rooted_rows(n: usize) -> HeadlessHarness<WidgetApp> {
    openapp_widget::build_arena::paint_build(|| {
        let root = move || {
            let mut col = column();
            for i in 0..n {
                col = col.child(button(format!("Row {i}")));
            }
            WidgetApp::root(scroll_area(col))
        };
        let mut h = {
            let __w606_mount_app = WidgetApp::new(root);
            let __w606_mount_size = WIN_SHORT;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        let _ = h.advance(std::time::Duration::from_millis(16));
        h
    })
}

/// Document-ordered row ids (the buttons).
fn row_ids(h: &HeadlessHarness<WidgetApp>) -> Vec<WidgetId> {
    find_all_by_type(h, "Button")
}

/// Count rows carrying the HOVER bit.
fn hovered_rows(h: &HeadlessHarness<WidgetApp>, rows: &[WidgetId]) -> Vec<WidgetId> {
    rows.iter()
        .copied()
        .filter(|&id| has_bit(h, id, pseudo::HOVER))
        .collect()
}

/// Rows scaled down by the divisor but floored high enough that the list
/// overflows the short viewport and can scroll.
fn n_rows() -> usize {
    n_scaled(N_ROWS_FULL).max(6)
}

// ── GREEN: hover resolves on MouseMove ────────────────────────────────────

#[test]
fn hover_resolves_on_mousemove() {
    on_main(|| {
        let mut h = rooted_rows(n_rows());
        let rows = row_ids(&h);
        // A cursor in the middle of the viewport.
        let cursor = Point::new(WIN_SHORT.width / 2.0, WIN_SHORT.height / 2.0);
        move_to(&mut h, cursor);
        let hov = hovered_rows(&h, &rows);
        assert_eq!(
            hov.len(),
            1,
            "after a MouseMove exactly one row (the one under the cursor) carries HOVER; \
             got {hov:?}"
        );
    });
}

// ── A1-13 — hover must re-resolve after a pointer-still wheel scroll ───────

#[test]
fn hover_re_resolves_after_wheel_scroll() {
    on_main(|| {
        let mut h = rooted_rows(n_rows());
        let rows = row_ids(&h);
        let cursor = Point::new(WIN_SHORT.width / 2.0, WIN_SHORT.height / 2.0);
        let row_h = h.widget_bounds(rows[0]).unwrap().size.height.max(1.0);

        // Establish HOVER on the row under the cursor via a MouseMove.
        move_to(&mut h, cursor);
        let before = one_hovered(&h, &rows);
        assert_eq!(
            hovered_rows(&h, &rows),
            vec![before],
            "precondition: MouseMove put HOVER on exactly one row under the cursor"
        );

        // Scroll down ~2 rows with the pointer STILL (no MouseMove). This is the
        // arm A1-13 says never re-hit-tests.
        scroll_at(&mut h, cursor, row_h * 2.0);
        let hover_after_scroll = hovered_rows(&h, &rows);

        // GROUND TRUTH for "which row is under the cursor now": a real MouseMove
        // to the SAME point re-resolves hover through the proven-working path.
        move_to(&mut h, cursor);
        let truth = one_hovered(&h, &rows);
        assert_ne!(
            truth, before,
            "the scroll must bring a DIFFERENT row under the still cursor (a MouseMove \
             re-resolves to it); if equal the list did not overflow/scroll — misconfigured"
        );

        // The invariant (RED at HEAD): the pointer-still Scroll should already
        // have moved HOVER to `truth` and off `before`. Instead it stayed on the
        // scrolled-away `before`.
        assert_eq!(
            hover_after_scroll,
            vec![truth],
            "after a pointer-still wheel Scroll, HOVER must re-resolve to the row now \
             under the cursor ({truth:?}) and no other (A1-13). It stayed on the \
             scrolled-away row {before:?}: hovered set right after the scroll was \
             {hover_after_scroll:?}"
        );
    });
}

/// Exactly one row must carry HOVER; return it.
fn one_hovered(h: &HeadlessHarness<WidgetApp>, rows: &[WidgetId]) -> WidgetId {
    let hov = hovered_rows(h, rows);
    assert_eq!(
        hov.len(),
        1,
        "expected exactly one hovered row, got {hov:?}"
    );
    hov[0]
}
