//! **fix-all-58 / VLIST-FLOOR (bug #18) — `row_at` must floor the scroll
//! offset the SAME way `paint` does.**
//!
//! ## What this pins (band-aid-immune)
//!
//! `VirtualList::paint` floors the scroll offset at `0.0`
//! (`virtual_list/widget.rs:292`, `oy = offset.get().y.max(0.0)`) before
//! computing the visible-row window, so a NEGATIVE offset — reachable via the
//! documented *unclamped* direct `controller.offset.set(...)` write
//! (`scroll.rs:96`) — renders the SAME pixels as offset `0.0`.
//!
//! `VirtualList::row_at` (`virtual_list/widget.rs:224`), however, adds the RAW
//! offset (`content_y = widget_local_y + offset.get().y`) and only rejects
//! `content_y < 0` afterward. For a small negative `offset.y` the two paths
//! disagree by `|offset.y|` — a one-row shift between WHERE paint draws a row
//! and WHICH row hit-test resolves under the same window-local coordinate.
//!
//! The observable is REAL paint output, not `row_at`'s internals: each row's
//! `SpyRow::paint` records `(built_index, painted_row_rect)`. "The row paint
//! renders at `local_y`" is then derived purely from production paint geometry
//! — the row whose painted rect vertically contains `local_y`. The witness
//! asserts `row_at(local_y)` returns THAT row. The only way to make the two
//! agree under a negative offset is to floor `row_at`'s offset at `0.0` to
//! mirror paint.
//!
//! `ListView::row_at_pos` (`list_view.rs:280`) delegates straight to
//! `VirtualList::row_at`, and `ListView::paint`'s selection-overlay window also
//! floors at `0.0` (`list_view.rs:348`) — so the inner fix repairs both
//! widgets. A second test pins the `ListView` hit-test path via the same
//! mechanism (a click-driven selection at a window-local Y).
//!
//! ## AP#18 revert-replay
//!
//! Reverting the `.max(0.0)` floor on `row_at`'s offset add (back to the raw
//! `content_y = widget_local_y + self.scroll.offset.get().y`) re-REDs the
//! `row_at == paint_rendered_row` assertion: for the negative offset the raw
//! add shifts `row_at`'s result one row off the row paint actually drew there.
//! Do NOT weaken, ignore, invert, or delete this witness to pass.
//!
//! **Card `w6-05a` re-point.** `VirtualList::row_at` is retired (the runtime
//! resolves the row under the pointer through the list's item host). The
//! witnesses below read `VirtualList::item_at_for_test` — the SAME keys and
//! geometry the list declares at mount — wherever their prose says `row_at`.

#![forbid(unsafe_code)]

use openapp_geo::space::Point;
use openapp_geo::Size;

use openapp_model::RangeModel;
use openapp_widgets::{list_view, virtual_list, ListView, ScrollController, VirtualList};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 22.0;
const VISIBLE_ROWS: usize = 10;
const N: usize = 1000;

// A leaf row widget that fills its rect with a colour that NAMES its built
// index (red channel = index, green / blue = the spy's tag). The runtime paints
// it at its mounted rect under the list's real scroll translate, so the pixel
// under a window point is the ground truth for "which row does paint draw
// there".
//
// Card `w6-05b2-i` re-point. A list's rows are mounted nodes now: a detached
// list
// mounts none, and a mounted row's paint bounds are its offset-free content
// rect (the scroll translate is in the canvas). The runtime-painted pixel.
const SPY_G: u8 = 0x5A;
const SPY_B: u8 = 0xA5;

struct SpyRow {
    index: usize,
}
impl openapp_widget::Renderable for SpyRow {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let red = u8::try_from(self.index).expect("the probed window's rows are below 256");
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgba(red, SPY_G, SPY_B, 0xFF)),
        );
    }
}
impl openapp_widget::Widget for SpyRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}

/// The row a runtime-painted pixel names (`None`: no spy row painted there).
fn spy_row_of(rgba: [u8; 4]) -> Option<usize> {
    (rgba[1] == SPY_G && rgba[2] == SPY_B).then_some(usize::from(rgba[0]))
}

#[test]
fn virtual_list_row_at_floors_negative_offset_like_paint() {
    // A small NEGATIVE offset: half a row above the top. paint() floors this to
    // 0.0 (it draws rows starting at row 0 at the viewport top); a raw-add
    // row_at would shift its resolved row by |offset| (here ~half a row, enough
    // to cross a row boundary at the chosen probe Y).
    let neg_offset_y = -ROW_H * 0.8;

    let size = Size {
        width: 300.0,
        height: VISIBLE_ROWS as f32 * ROW_H,
    };
    // Probe at the vertical center of the SECOND painted row. With a floored
    // (0.0) offset, paint draws row 0 at [0, ROW_H) and row 1 at
    // [ROW_H, 2*ROW_H); so probe_y (= 1.5*ROW_H) lands squarely inside row 1's
    // painted rect. A raw-add row_at (offset = -0.8*ROW_H) maps probe_y to
    // content_y = 1.5*ROW_H - 0.8*ROW_H = 0.7*ROW_H, which floors to row 0 —
    // the one-row divergence this witness pins.
    let probe_y = ROW_H + ROW_H * 0.5;

    let (pixel, row_at_result, paint_row) = on_main(move || {
        // RangeModel(0..N): item(i) == i, so the built VALUE is the index.
        let model = RangeModel::new(0..N);
        let controller = ScrollController::new();
        let vlist = virtual_list(model, move |value: &usize, _| SpyRow { index: *value })
            .row_height(ROW_H)
            .scroll(controller.clone());
        let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
            vlist,
            size,
            openapp_style::Theme::light(),
        );
        let tick = |probe: &mut crate::common::runtime_probe::RuntimeProbe| {
            let h = probe.harness_mut();
            for _ in 0..2 {
                let _ = h.now();
                let _ = h.tick();
            }
        };
        tick(&mut probe);
        // Direct UNCLAMPED negative set (the scroll.rs:96 documented bypass).
        controller.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, neg_offset_y),
        );
        tick(&mut probe);

        let scale = probe.physical_size().0 as f32 / size.width;
        let pixel = probe.pixel_at((10.0 * scale) as u32, (probe_y * scale) as u32);
        let id = probe.find("VirtualList").expect("the list is mounted");
        let row_at_result = probe.with_widget(id, |list: &VirtualList<RangeModel, SpyRow>| {
            list.item_at_for_test(probe_y)
        });
        (pixel, row_at_result, spy_row_of(pixel))
    });

    // Sanity: paint actually rendered a row under the probe (floored window
    // draws rows 0.. at the top), and it is row 1.
    assert_eq!(
        paint_row,
        Some(1),
        "fix-58/VLIST-FLOOR: with the offset floored at 0.0, paint must draw \
         row 1 covering window-local y={probe_y}; the pixel there is {pixel:?}"
    );

    // The contract: row_at(local_y) resolves the SAME row paint rendered there.
    assert_eq!(
        row_at_result, paint_row,
        "fix-58/VLIST-FLOOR: row_at({probe_y}) returned {row_at_result:?}, but \
         paint rendered row {paint_row:?} at that same window-local y under a \
         NEGATIVE scroll offset ({neg_offset_y}). row_at must floor the offset \
         at 0.0 to mirror paint (virtual_list/widget.rs:292); a raw offset add \
         shifts hit-test one row off the painted row."
    );
}

// A leaf row for the ListView path — paints a fill so the visible window is
// exercised; the row geometry we probe is the one ListView's `row_at_pos`
// (→ `VirtualList::row_at`) resolves under a real click.
struct PlainRow;
impl openapp_widget::Renderable for PlainRow {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &openapp_paint::Paint::Solid(openapp_paint::Color::rgba(0x20, 0x20, 0x20, 0xFF)),
        );
    }
}
impl openapp_widget::Widget for PlainRow {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn handle(
        &self,
        _ctx: &mut openapp_widget::EventCtx<'_>,
        _e: &openapp_widget::UiEvent<openapp_geo::space::Committed>,
    ) -> openapp_widget::EventResult {
        openapp_widget::EventResult::Ignored
    }
}

#[test]
fn list_view_hit_test_floors_negative_offset_like_paint() {
    // Card `w6-05a` re-point: the ListView is the window's root in the
    // production runtime, and the click's row is the one the runtime resolves
    // through the list's item host — whose geometry is the inner VirtualList's
    // row rect (the SAME floored expression paint places the rows with).
    let neg_offset_y = -ROW_H * 0.8;
    let size = Size {
        width: 300.0,
        height: VISIBLE_ROWS as f32 * ROW_H,
    };
    // Probe at the center of the SECOND painted row (floored window → row 1).
    let probe_y = ROW_H + ROW_H * 0.5;

    let (sel_row_1, sel_row_0) = on_main(move || {
        let model = RangeModel::new(0..N);
        let controller = ScrollController::new();
        let lv_sel = openapp_signals::Signal::new(openapp_model::Selection::default());
        let lv: ListView<_, PlainRow> = list_view(model, |_v: &usize, _| PlainRow)
            .selection(lv_sel.clone(), |v: &usize| *v)
            .row_height(ROW_H)
            .scroll(controller.clone());
        let mut probe = crate::common::runtime_probe::RuntimeProbe::mount(
            lv,
            size,
            openapp_style::Theme::light(),
        );
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        // Direct UNCLAMPED negative set (the scroll.rs:96 documented bypass).
        controller.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, neg_offset_y),
        );
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };
        // The harness's click.
        let _ = probe.harness_mut().click_at(Point::new(10.0, probe_y));
        let sel = lv_sel.get();
        (sel.contains(&1), sel.contains(&0))
    });

    assert!(
        sel_row_1 && !sel_row_0,
        "fix-58/VLIST-FLOOR: a ListView MouseDown at window-local y={probe_y} \
         under a NEGATIVE scroll offset ({neg_offset_y}) must select row 1 (the \
         row paint draws there once the offset is floored at 0.0, \
         list_view.rs:348) and NOT row 0. The delegated VirtualList::row_at must \
         floor the offset the same way; a raw add selects row 0 (the one-row \
         divergence). Got is_selected(1)={sel_row_1}, is_selected(0)={sel_row_0}."
    );
}
