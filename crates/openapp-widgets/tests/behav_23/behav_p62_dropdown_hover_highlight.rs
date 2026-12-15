//! Phase 6.2 — Dropdown popup **pointer-hover row highlight** + the distinct
//! **selected-row checkmark** (interaction GAP + visual-clarity ENHANCEMENT).
//!
//! While the option list is open, the row UNDER THE MOUSE POINTER washes with a
//! highlight — the affordance every native pop-up button paints so you can see
//! what a click will select. Pre-fix the open list highlighted ONLY the
//! currently-selected row (a static mark) and `DropdownBody::handle` had no
//! `MouseMove` arm, so moving the pointer over the options highlighted nothing.
//!
//! The selected-option mark and the pointer-hover mark must READ DISTINCTLY.
//! The row FILL is now the pointer-hover affordance EXCLUSIVELY; the
//! currently-SELECTED option carries a persistent TRAILING CHECKMARK glyph
//! (the macOS pop-up-button / NSMenu convention) instead of its former
//! translucent background wash — which was indistinguishable from the hover
//! wash. A hovered row that is ALSO selected shows BOTH: the wash and the
//! checkmark.
//!
//! Band-aid-immune BEHAVIORAL witnesses: every assertion reads a GENUINE
//! observable — the `MockPainter` fill-op stream (which row washes, at which
//! alpha), the trailing-column `DrawParagraph` marking the selected row, the
//! `hovered_row_for_test()` pointer→row mapping, and the `EventResult` — NEVER
//! source text.
//!
//! Card `w6-05b1` RE-POINT (not a weakening): the option rows are the body's
//! ITEMS — the RUNTIME resolves the row under the pointer (its item host) and
//! clears it when the pointer leaves the rows — so every arm mounts the body as
//! a popup on a runtime (`PopupOnARuntime`) and moves the pointer through the
//! runtime's dispatch.
//!
//! AP#18 revert-replay:
//! - Drop the body's item host (`MountCtx::item_host`) → no row is ever
//!   hovered → NO hover wash ever paints (`hover_wash_paints_the_pointed_row…`
//!   and `hover_dominates_over_selected…` re-RED).
//! - Paint a fill on the committed row instead of the cursor's → the hover
//!   arms re-RED (two rows lit).
//! - Restore the selected-row background wash (revert the checkmark) → the
//!   `selected_row_is_marked_by_a_trailing_checkmark_not_a_wash` and
//!   `hover_wash_paints_the_pointed_row_distinct_from_selected` witnesses re-RED
//!   (a selected-row fill reappears / the trailing checkmark vanishes).
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_paint::test_support::mock::paint_solid_color;
use openapp_paint::Color;
use openapp_signals::Signal;
use openapp_widget::EventResult;
use openapp_widgets::DropdownBody;

use crate::common::{on_main, MockPainter, PaintCall};

#[path = "../support/popup_on_a_runtime.rs"]
mod popup_on_a_runtime;
use openapp_widgets_testkit::runtime_input;
use popup_on_a_runtime::{far_away, PopupOnARuntime};

type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

/// The stock Small row (the Small row type × the density).
fn row_height() -> f32 {
    openapp_widgets_testkit::stock_small_row()
}

/// The panel's top content inset (its 1 px border + the stock list padding):
/// row `i` spans `[INSET + i*h, INSET + (i+1)*h)` below the panel's top.
const INSET: f32 = 5.0;

/// The pointer-HOVER row fill: since card `w3-03` the highlighted row is the
/// SELECTION pair (the `selection` role, its label inked `on_selection`), no
/// longer a private alpha wash. The selected row does not fill — it carries a
/// trailing checkmark glyph instead.
fn highlight_fill() -> Color {
    openapp_style::Theme::light().selection
}

fn opts(n: usize) -> Vec<(usize, String)> {
    (0..n).map(|i| (i, format!("Option {i}"))).collect()
}

/// An open 3-option list with option `selected` committed, mounted as a popup
/// at the window's top-left corner.
fn mounted(seed: u64, selected: usize) -> PopupOnARuntime {
    PopupOnARuntime::mount(
        seed,
        DropdownBody::new_for_test(opts(3), Signal::new(selected)),
        popup_on_a_runtime::Point::new(0.0, 0.0),
    )
}

/// The window point at the centre of row `row`'s band.
fn row_point(m: &PopupOnARuntime, row: usize) -> popup_on_a_runtime::Point {
    m.at(100.0, INSET + row_height() * (row as f32 + 0.5))
}

fn hovered_row(m: &PopupOnARuntime) -> Option<usize> {
    m.with_body(|body: &DropdownBody<usize>| body.hovered_row_for_test())
}

/// The per-row wash rects a paint pass emitted, as `(row_index, color)` pairs.
///
/// A row wash spans the interior width (`bounds.width - 10`) and one row's
/// height; its `origin.y` maps to a row via the `top + INSET + i*ROW_HEIGHT`
/// layout (no scroll — every list here fits). Card `w6-05b1`: the row fill is
/// painted by the one item paint door (`paint_item`), a SQUARE rounded fill
/// (radius 0).
fn row_washes(mock: &MockPainter, bounds: Rect) -> Vec<(usize, Color)> {
    let interior_w = bounds.size.width - 10.0;
    let top = bounds.origin.y;
    let mut out = Vec::new();
    for call in &mock.calls {
        let (rect, paint) = match call {
            PaintCall::FillRect { rect, paint } => (rect, paint),
            PaintCall::FillRrect {
                rect,
                radius,
                paint,
            } if *radius == 0.0 => (rect, paint),
            _ => continue,
        };
        if (rect.size.width - interior_w).abs() < 0.5
            && (rect.size.height - row_height()).abs() < 0.5
        {
            let idx = ((rect.origin.y - top - INSET) / row_height()).round() as i64;
            let color = paint_solid_color(paint).expect("row wash must be a solid paint");
            assert!(idx >= 0, "row wash mapped to a negative index: {rect:?}");
            out.push((idx as usize, color));
        }
    }
    out.sort_by_key(|(i, _)| *i);
    out
}

/// The row indices carrying a TRAILING-column image — the persistent
/// selected-row checkmark (a template icon since card glyph-icons).
///
/// Each visible row draws its label at the LEADING inset and, when selected, a
/// checkmark flush against the row's TRAILING edge. A checkmark is thus any
/// `draw_image` whose destination centre lands in the row's trailing half
/// (`> bounds.mid_x`); its centre y maps to a row via the same layout the
/// label/wash use (no scroll — every list here fits).
fn checkmarked_rows(mock: &MockPainter, bounds: Rect) -> Vec<usize> {
    let mid_x = bounds.origin.x + bounds.size.width * 0.5;
    let top = bounds.origin.y;
    let mut out = Vec::new();
    for dest in &mock.image_rects {
        let (cx, cy) = (
            dest.origin.x + dest.size.width * 0.5,
            dest.origin.y + dest.size.height * 0.5,
        );
        if cx > mid_x {
            let idx = ((cy - top - INSET - row_height() * 0.5) / row_height()).round() as i64;
            assert!(idx >= 0, "checkmark mapped to a negative row: {dest:?}");
            out.push(idx as usize);
        }
    }
    out.sort_unstable();
    out
}

// ─────────────────────────────────────────────────────────────────────────
// The pointer → hovered-row mapping (the runtime's item producer).
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn mousemove_maps_pointer_to_hovered_row_and_is_passive() {
    on_main(|| {
        let mut m = mounted(23_6101, 0);
        assert_eq!(
            hovered_row(&m),
            None,
            "no row is hovered before any MouseMove"
        );

        let at = row_point(&m, 1);
        let r = runtime_input::hover(&mut m.rt, at);
        assert_eq!(
            r,
            EventResult::Ignored,
            "hover tracking is passive — a MouseMove must not be consumed"
        );
        assert_eq!(
            hovered_row(&m),
            Some(1),
            "pointer over row 1's band maps to hovered_row = Some(1)"
        );

        let at = row_point(&m, 2);
        runtime_input::hover(&mut m.rt, at);
        assert_eq!(
            hovered_row(&m),
            Some(2),
            "moving down to row 2's band re-maps hovered_row = Some(2)"
        );

        // The top inset (above row 0) is not any row → the hover clears.
        let inset = m.at(100.0, 2.0);
        runtime_input::hover(&mut m.rt, inset);
        assert_eq!(
            hovered_row(&m),
            None,
            "the panel's inset is not a row — hovered_row clears to None"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// The hover WASH paints the pointed row, distinct from + dominant over the
// selected-row mark.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn hover_wash_paints_the_pointed_row_distinct_from_selected() {
    on_main(|| {
        // Option 0 selected; pointer will hover a DIFFERENT row (2).
        let mut m = mounted(23_6102, 0);
        let at = row_point(&m, 2);
        runtime_input::hover(&mut m.rt, at);
        let bounds = m.bounds();
        let mock = m.frame();
        let washes = row_washes(&mock, bounds);
        // EXACTLY ONE wash: the hovered row 2. The selected row (0) no longer
        // washes — its mark is the trailing checkmark, so the fill is the
        // pointer-hover affordance ALONE (no ambiguous double-fill).
        assert_eq!(
            washes,
            vec![(2, highlight_fill())],
            "only the pointed row (2) washes; the selected row (0) carries a \
             checkmark, not a fill, and the un-hovered/un-selected row (1) has \
             neither. RED if no row is hovered (no hover wash at all); RED if the \
             selected-row wash is restored. Got {washes:?}"
        );
        assert_eq!(
            checkmarked_rows(&mock, bounds),
            vec![0],
            "the selected row (0) — and ONLY it — draws a trailing checkmark"
        );
    });
}

#[test]
fn hover_dominates_over_selected_on_the_same_row() {
    on_main(|| {
        // Option 1 selected; the pointer hovers that SAME row 1.
        let mut m = mounted(23_6103, 1);
        let at = row_point(&m, 1);
        runtime_input::hover(&mut m.rt, at);
        let bounds = m.bounds();
        let mock = m.frame();
        let washes = row_washes(&mock, bounds);
        // The hovered+selected row 1 shows BOTH marks, cleanly separated: the
        // hover WASH (a fill) AND the selected CHECKMARK (a trailing glyph).
        assert_eq!(
            washes,
            vec![(1, highlight_fill())],
            "the hovered row 1 fills with the selection role. Got {washes:?}"
        );
        assert_eq!(
            checkmarked_rows(&mock, bounds),
            vec![1],
            "row 1 is ALSO the selected row — it keeps its trailing checkmark \
             on top of the hover wash (the two states never collapse)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// LEAVE — the hover wash vanishes when the pointer leaves the popup.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn hover_wash_clears_when_pointer_leaves_popup() {
    on_main(|| {
        let mut m = mounted(23_6104, 0);
        // Pointer was over row 2 while inside the popup.
        let at = row_point(&m, 2);
        runtime_input::hover(&mut m.rt, at);
        assert_eq!(
            hovered_row(&m),
            Some(2),
            "precondition: the last in-popup move left hovered_row = Some(2)"
        );

        // The pointer leaves the popup: the runtime clears the row it resolved
        // (card `w6-05b1` — the item producer).
        runtime_input::hover(&mut m.rt, far_away());
        assert_eq!(
            hovered_row(&m),
            None,
            "the pointer left the rows — no row is hovered"
        );
        let bounds = m.bounds();
        let mock = m.frame();
        let washes = row_washes(&mock, bounds);
        assert_eq!(
            washes,
            Vec::<(usize, Color)>::new(),
            "with the pointer gone from the popup, NO row washes at all — the \
             row-2 hover highlight is gone, and the selected row (0) carries a \
             checkmark, not a fill. Got {washes:?}"
        );
        // The selected row's persistent checkmark is UNAFFECTED by the pointer
        // leaving — it marks the selection whether or not the popup is hovered.
        assert_eq!(
            checkmarked_rows(&mock, bounds),
            vec![0],
            "the selected row (0) keeps its trailing checkmark after the pointer leaves the popup"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Open state: the committed option is the cursor's seed — it is LIT (a native
// pop-up highlights its current item) and it keeps its trailing checkmark.
// ─────────────────────────────────────────────────────────────────────────

// Card `w6-05b1` CONTRACT CHANGE (ruling F9, named in the card report): the
// highlight IS the cursor (F1), and an open list seeds the cursor with the
// committed option, so a freshly-opened, un-hovered list lights that row. The
// checkmark contract is unchanged.
#[test]
fn an_open_list_lights_its_committed_option_and_checkmarks_it() {
    on_main(|| {
        // Option 1 selected; the pointer is nowhere — a freshly-opened,
        // un-hovered list.
        let mut m = mounted(23_6105, 1);
        let bounds = m.bounds();
        let mock = m.frame();
        assert_eq!(
            row_washes(&mock, bounds),
            vec![(1, highlight_fill())],
            "an open list lights its committed option (the cursor's seed) and no other row. Got {:?}",
            row_washes(&mock, bounds)
        );
        assert_eq!(
            checkmarked_rows(&mock, bounds),
            vec![1],
            "exactly the selected row (1) draws a trailing-column checkmark glyph"
        );
    });
}
