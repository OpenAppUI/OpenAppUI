//! Heat 3 lane C — hunt U5-19 (RED-first, compile-gated until the part lands).
//!
//! RichDocArea's table grid line is a `HairlineStyle` PART
//! (`table_rule_style`), and the painted line, the row stride and the hit-test
//! read ONE resolved width. A 2×2 table under a `table_rule_style` of 3 px in
//! an unpaintable probe ink:
//! 1. the gap the layout reserves between row 0's box and row 1's box is 3 px
//!    (the stride), and 1 px under the stock part;
//! 2. the horizontal grid line between them paints exactly that gap: a run of
//!    3 probe-ink pixels down a column through the cells, inside the gap;
//! 3. a click 1 px below the gap lands in row 1, 1 px above it in row 0.
//!
//! RED at base: there is no `table_rule_style` part (the width is the bare
//! `TABLE_BORDER` constant) — this module does not compile until the U5-19
//! commit registers it.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

use openapp_geo::space::{Committed, Point as SpacePoint};
use openapp_geo::Size;
use openapp_model::CellAddr;
use openapp_paint::Color;
use openapp_text::{DocCaret, RichDocModel, SharedRichDocModel};
use openapp_widget::{HairlineStyle, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

const WIN: Size = Size {
    width: 400.0,
    height: 260.0,
};
/// An ink no stock surface paints, and its RGB bytes in the framebuffer.
const PROBE: Color = Color::rgb(0x13, 0xE7, 0x5B);
const PROBE_RGB: [u8; 3] = [0x13, 0xE7, 0x5B];

/// `(row 0 box bottom, row 1 box top, probe-ink pixel rows down the column
/// through cell (0,0)'s centre, hit row just above / below the gap)` for a
/// 2×2 table under `style`.
fn measure(
    style: Option<HairlineStyle>,
) -> (f32, f32, Vec<usize>, Option<CellAddr>, Option<CellAddr>) {
    let mut model = RichDocModel::new();
    model.insert_table_block(DocCaret::start(), 2, 2);
    let model = SharedRichDocModel::new(model);
    let area = rich_doc_area_shared(model);
    let area = match style {
        Some(style) => area.table_rule_style(style),
        None => area,
    };
    let mut h = openapp_widgets_testkit::mount(WIN, move || area);
    for _ in 0..3 {
        let _ = h.tick();
    }
    let w = h.window_id();
    let root = h.app().runtime(w).unwrap().root().unwrap();
    let with_area = |h: &openapp_platform::headless::HeadlessHarness<WidgetApp>,
                     read: &mut dyn FnMut(&RichDocArea)| {
        let runtime = h.app().runtime(w).unwrap();
        let arena = runtime.arena();
        read(
            (arena.get(root).unwrap() as &dyn std::any::Any)
                .downcast_ref::<RichDocArea>()
                .unwrap(),
        );
    };
    let mut rects = None;
    with_area(&h, &mut |area| {
        rects = Some((
            area.table_cell_rect_for_test(1, 0, 0)
                .expect("row 0 laid out"),
            area.table_cell_rect_for_test(1, 1, 0)
                .expect("row 1 laid out"),
        ));
    });
    let (r0, r1) = rects.unwrap();
    let (bottom0, top1) = (r0.origin.y + r0.size.height, r1.origin.y);
    let cx = r0.origin.x + r0.size.width / 2.0;
    let x = cx.round() as usize;
    let fb = h.framebuffer_rgba();
    let width = WIN.width as usize;
    let probe_rows: Vec<usize> = (0..WIN.height as usize)
        .filter(|y| {
            let i = (y * width + x) * 4;
            fb[i..i + 3] == PROBE_RGB
        })
        .collect();
    let (mut above, mut below) = (None, None);
    with_area(&h, &mut |area| {
        above =
            area.cell_addr_at_point_for_test(1, SpacePoint::<Committed>::new(cx, bottom0 - 1.0));
        below = area.cell_addr_at_point_for_test(1, SpacePoint::<Committed>::new(cx, top1 + 1.0));
    });
    (bottom0, top1, probe_rows, above, below)
}

#[test]
fn a_three_px_table_rule_moves_the_line_the_stride_and_the_hit_test_together() {
    openapp_widgets_testkit::on_main(|| {
        let (bottom0, top1, _, _, _) = measure(None);
        assert_eq!(
            top1 - bottom0,
            1.0,
            "the stock table rule is 1 px: the row stride between row boxes"
        );

        let (bottom0, top1, probe_rows, above, below) =
            measure(Some(HairlineStyle::new().thickness(3.0).color(PROBE)));
        assert_eq!(
            top1 - bottom0,
            3.0,
            "a 3 px rule part reserves a 3 px row stride (one resolved width)"
        );
        let band: Vec<usize> = probe_rows
            .iter()
            .copied()
            .filter(|y| (*y as f32) >= bottom0 && (*y as f32) < top1)
            .collect();
        assert_eq!(
            band.len(),
            3,
            "the painted grid line fills the reserved 3 px gap with the part's ink: {probe_rows:?}"
        );
        assert_eq!(
            above,
            Some(CellAddr::new(0, 0)),
            "1 px above the gap hits row 0"
        );
        assert_eq!(
            below,
            Some(CellAddr::new(1, 0)),
            "1 px below the gap hits row 1"
        );
    });
}
