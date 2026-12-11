//! D-08 — the Accessibility tree's rows end before its vertical scrollbar.
//!
//! The owner's live run (Ledger): the right-aligned bounds column ran under
//! the always-shown vertical scrollbar (`862×26` read clipped). The bar paints
//! over the body's trailing strip, so a row laid out to the body's full width
//! put its last column under it.
//!
//! OBSERVABLE: with the tree overflowing (the bar shown), the bar's strip over
//! each row shows no row ink — every strip column reads the same down the
//! row's text band as on the row's top line (the track over the row's
//! background), never glyphs of the bounds column. The strip's rect is the runtime's own resolved bar (the one it
//! paints and hit-tests), not a copied constant.

use openapp_devtools::pane_kit;
use openapp_geo::{Rect, Size};
use openapp_widget::WidgetApp;
use openapp_widgets::{button, column};

use super::ax_workspace_fixture::{devtools_window, AxWorkspace};
use crate::common::on_main;

/// Forty top-level buttons: more rows than the tree's body shows.
fn inspected() -> WidgetApp {
    WidgetApp::new(|| {
        let mut col = column();
        for i in 0..40 {
            col = col.child(button(format!("Item {i}")));
        }
        WidgetApp::root(col)
    })
}

#[test]
fn d08_the_bounds_column_ends_before_the_vertical_scrollbar() {
    on_main(|| {
        let mut ws = AxWorkspace::new(
            inspected(),
            Size {
                width: 1000.0,
                height: 650.0,
            },
        );
        let _ = ws.hd.tick();
        let _ = ws.hd.tick();
        let (track, thumb) = {
            let runtime = ws
                .hd
                .app()
                .runtime(devtools_window())
                .expect("DevTools runtime");
            let id = *runtime
                .find(openapp_platform::query::Query::type_name("AxTreePane"))
                .first()
                .expect("AxTreePane");
            let allocation = runtime
                .bounds_for_test_support()
                .get(id)
                .expect("tree allocation");
            let (shown, bars) = runtime
                .scroll_viewport_bars_for_test(id, allocation)
                .expect("the tree declares a bar");
            assert!(
                shown,
                "precondition: the tree's vertical bar is shown (ScrollbarMode::Always)"
            );
            let (track, thumb) =
                bars[0].expect("precondition: forty rows overflow the tree's body");
            let to_window = |r| {
                runtime
                    .committed_rect_to_window_for_test(id, r)
                    .expect("live tree")
            };
            (to_window(track), to_window(thumb))
        };
        openapp_widgets_testkit::dump(&mut ws.hd, "devtools/d-08/rows_and_scrollbar")
            .expect("dump");

        let rows = ws.with_pane("AxTreePane", |t: &openapp_devtools::AxTreePane| {
            t.rows().len()
        });
        let clear_of =
            |r: Rect, y0: f32, y1: f32| y1 < r.origin.y || y0 > r.origin.y + r.size.height;
        let mut checked = 0;
        let mut covered: Vec<String> = Vec::new();
        for i in 0..rows {
            let Some(local) = ws.with_pane("AxTreePane", |t: &openapp_devtools::AxTreePane| {
                t.row_center_for_test(i)
            }) else {
                continue;
            };
            let cy = ws.window_point("AxTreePane", local).y;
            let (y0, y1) = (cy - 5.0, cy + 5.0);
            // Whole rows on the track's straight run (clear of its rounded
            // ends and the card's corner under them), away from the thumb.
            let row_top = cy - pane_kit::TREE_ROW_HEIGHT * 0.5;
            let row_bottom = cy + pane_kit::TREE_ROW_HEIGHT * 0.5;
            let straight = row_top > track.origin.y + 8.0
                && row_bottom < track.origin.y + track.size.height - 8.0;
            if !straight || !clear_of(thumb, y0 - 2.0, y1 + 2.0) {
                continue;
            }
            checked += 1;
            // Each strip column over the row's text band against the same
            // column on the row's top line (above any glyph): the bar's own
            // track and the card's edge run straight down, row ink does not.
            let top = cy - 9.0;
            let mut x = track.origin.x + 0.5;
            while x < track.origin.x + track.size.width {
                let reference = ws.hd.pixel_at_logical(x, top);
                let mut y = y0;
                while y <= y1 {
                    if ws.hd.pixel_at_logical(x, y) != reference {
                        covered.push(format!("row {i} at ({x:.1},{y:.1})"));
                        break;
                    }
                    y += 1.0;
                }
                x += 1.0;
            }
        }
        assert!(
            checked >= 5,
            "precondition: at least five rows sit on the bar's straight run; got {checked}"
        );
        // The row the pane lays out (its columns end inside it) stops at the
        // strip the runtime paints the bar in.
        let first = ws
            .with_pane("AxTreePane", |t: &openapp_devtools::AxTreePane| {
                t.row_rect_for_test(0)
            })
            .expect("row 0 laid out");
        let right = ws.window_point(
            "AxTreePane",
            openapp_geo::space::Point::new(first.origin.x + first.size.width, first.origin.y),
        );
        assert!(
            right.x <= track.origin.x + 0.5,
            "D-08: a row's right edge ({}) runs past the scrollbar strip's left edge ({})",
            right.x,
            track.origin.x
        );
        assert!(
            covered.is_empty(),
            "D-08: the vertical scrollbar's strip covers row ink (the bounds column runs under the \
             bar, `862×26` clipped in the owner's run): {covered:?}"
        );
    });
}

/// Verifier V2: in the forty-row tree the next row's glyph tops showed below
/// the pane's rounded bottom border, outside the card — the scrolled body ran
/// to the pane's edge, not the card's. Below the card's border (the margin
/// strip around the card) every pixel is the window ground, as it is left of
/// the card.
#[test]
fn d08_no_row_ink_below_the_card() {
    on_main(|| {
        let mut ws = AxWorkspace::new(
            inspected(),
            Size {
                width: 1000.0,
                height: 650.0,
            },
        );
        let _ = ws.hd.tick();
        let _ = ws.hd.tick();
        let pane = {
            let runtime = ws
                .hd
                .app()
                .runtime(devtools_window())
                .expect("DevTools runtime");
            let id = *runtime
                .find(openapp_platform::query::Query::type_name("AxTreePane"))
                .first()
                .expect("AxTreePane");
            runtime.native_bounds_for_test(id).expect("tree laid out")
        };
        let (card, radius, stroke) = openapp_devtools::pane_card_for_test(pane);
        let card_bottom = card.origin.y + card.size.height;
        let mut ink = Vec::new();
        let mut y = card_bottom + stroke + 0.5;
        while y < pane.origin.y + pane.size.height {
            let ground = ws.hd.pixel_at_logical(pane.origin.x + 1.0, y);
            let mut x = card.origin.x + radius;
            while x < card.origin.x + card.size.width - radius {
                if ws.hd.pixel_at_logical(x, y) != ground {
                    ink.push(format!("({x:.0},{y:.1})"));
                }
                x += 1.0;
            }
            y += 1.0;
        }
        assert!(
            ink.is_empty(),
            "D-08: row ink below the tree's card (bottom border at y={card_bottom:.1}, pane ends at {:.1}): {} px, e.g. {:?}",
            pane.origin.y + pane.size.height,
            ink.len(),
            &ink[..ink.len().min(8)]
        );
    });
}
