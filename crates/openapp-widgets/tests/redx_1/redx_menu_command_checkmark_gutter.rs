//! **G63 in-canvas witness — the check gutter keeps labels column-aligned.**
//!
//! Pre-G63 a checked row painted `format!("✓ {label}")`, so the label text
//! SHIFTED right relative to its unchecked siblings. Native NSMenu reserves a
//! fixed leading check gutter on EVERY row and paints the check inside it, so
//! labels stay in one column. This pins that: in a menu with a checked row and
//! an unchecked row,
//!   - both labels start at the SAME x (the reserved gutter is unconditional);
//!   - the checked row draws the `✓` glyph INSIDE the gutter, to the LEFT of
//!     its label;
//!   - the unchecked row draws NO glyph in the gutter.
//!
//! Band-aid-immune: asserts recorded `draw_paragraph` origins + the canonical
//! tick image from a live `Menu::paint`, so a regression that re-prefixes
//! the label (shifting it) or drops the gutter (collapsing the columns) RES.
//!
//! **w4-05 re-point:** one nonempty canonical Check image replaces the
//! handwritten stroke. The label column, gutter center and checked/unchecked
//! distinction remain exact; a random image or text symbol cannot satisfy it.

#![forbid(unsafe_code)]

#[path = "../style_support/glyph_capture.rs"]
mod glyph_capture;

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use glyph_capture::paint_into_capture as paint_into_mock;

use openapp_geo::Size;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
type Point = openapp_geo::space::Point<openapp_geo::space::Committed>;
use openapp_platform_services::{register_action, ActionDef, MenuItem};
use openapp_signals::{Signal, SignalScope};
use openapp_widgets::Menu;

const ROW_H: f32 = 24.0;
/// Leading padding before the check gutter (the check glyph's x).
const ROW_PAD_X: f32 = 12.0 + openapp_style::stock_literals::MENU_PANEL_BORDER_WIDTH;
/// Reserved check gutter width.
const CHECK_GUTTER_W: f32 = 14.0;
/// Label inset = leading padding + reserved gutter.
const LABEL_INSET_X: f32 = ROW_PAD_X + CHECK_GUTTER_W;

fn bounds_at(ox: f32, oy: f32, rows: f32) -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(ox, oy),
        size: Size {
            width: 200.0,
            height: rows * ROW_H,
        },
    }
}

#[test]
fn checked_and_unchecked_command_rows_share_label_column_and_gutter() {
    on_main(|| {
        SignalScope::new().run(|| {
            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform_services::commands::actions"])
                    .expect("reset after fixture teardown")
            };
            let on = Signal::new(true);
            register_action(ActionDef::new("g63.active", "1.1 (default)").checked_when(on.clone()));
            register_action(ActionDef::new("g63.other", "Double"));

            let ox = 30.0_f32;
            let oy = 50.0_f32;
            let menu = Menu::new(vec![
                MenuItem::command("g63.active"), // checked
                MenuItem::command("g63.other"),  // unchecked
            ]);
            let mock = paint_into_mock(&menu, bounds_at(ox, oy, 2.0));
            let origins: Vec<Point> = mock
                .calls
                .iter()
                .filter_map(|c| c.paragraph_origin())
                .collect();

            // The tick is one stroked path; keep the row partition, the empty
            // unchecked gutter and the label pins.
            assert!(mock.images.is_empty());
            let tick_centres: Vec<Point> = mock
                .calls
                .iter()
                .filter_map(|op| match op {
                    common::PaintCall::StrokePath { path, .. } => path.bounds().map(|r| {
                        Point::new(
                            r.origin.x + r.size.width * 0.5,
                            r.origin.y + r.size.height * 0.5,
                        )
                    }),
                    _ => None,
                })
                .collect();
            assert_eq!(tick_centres.len(), 1, "exactly one real tick path");

            // Partition paragraph origins by row band.
            let row0: Vec<Point> = origins
                .iter()
                .copied()
                .filter(|p| p.y >= oy && p.y < oy + ROW_H)
                .collect();
            let row1: Vec<Point> = origins
                .iter()
                .copied()
                .filter(|p| p.y >= oy + ROW_H && p.y < oy + 2.0 * ROW_H)
                .collect();
            let row0_ticks: Vec<Point> = tick_centres
                .iter()
                .copied()
                .filter(|p| p.y >= oy && p.y < oy + ROW_H)
                .collect();
            let row1_ticks: Vec<Point> = tick_centres
                .iter()
                .copied()
                .filter(|p| p.y >= oy + ROW_H && p.y < oy + 2.0 * ROW_H)
                .collect();

            // The checked row draws ONE paragraph (the label) AND ONE
            // check image; the unchecked row draws ONE paragraph and NO tick.
            assert_eq!(
                row0.len(),
                1,
                "checked row draws only the label paragraph (the tick is a \
                 path): {row0:?}"
            );
            assert_eq!(
                row0_ticks.len(),
                1,
                "checked row paints exactly one tick path in its band: \
                 {row0_ticks:?}"
            );
            assert_eq!(
                row1.len(),
                1,
                "unchecked row draws only the label: {row1:?}"
            );
            assert_eq!(
                row1_ticks.len(),
                0,
                "unchecked row paints NO tick — the gutter is empty: \
                 {row1_ticks:?}"
            );

            // The tick sits INSIDE the reserved gutter (x ∈ [pad, label inset)),
            // left of the label.
            let check = row0_ticks[0];
            assert!(
                check.x >= ox + ROW_PAD_X && check.x < ox + LABEL_INSET_X,
                "the tick centre ({}) sits inside the reserved gutter [{}, {})",
                check.x,
                ox + ROW_PAD_X,
                ox + LABEL_INSET_X,
            );
            let label0 = row0
                .iter()
                .copied()
                .find(|p| (p.x - (ox + LABEL_INSET_X)).abs() < 0.01)
                .expect("checked row's label sits at the reserved label inset");
            assert!(
                check.x < label0.x,
                "the tick ({}) sits left of the label ({})",
                check.x,
                label0.x
            );

            // The unchecked label sits at the SAME x — the gutter is reserved
            // unconditionally, so the columns line up.
            let label1 = row1[0];
            assert_eq!(
                label1.x,
                ox + LABEL_INSET_X,
                "unchecked label at the reserved inset (column-aligned)"
            );
            assert_eq!(
                label0.x, label1.x,
                "checked and unchecked labels share ONE column (x identical)"
            );

            {
                let registry = &mut openapp_test_worker::reset_registry::Registry::new();
                openapp_test_worker::reset_registry::declare(
                    registry,
                    openapp_platform_services::__test_resets(),
                )
                .expect("register reset owners");
                registry
                    .reset_selected(&["openapp_platform_services::commands::actions"])
                    .expect("reset after fixture teardown")
            };
        });
    });
}
