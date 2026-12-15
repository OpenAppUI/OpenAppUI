//! **BT5 (p5-3-16 slice) — `TableView` sticky-header click does NOT leak into
//! the body once the table is scrolled.** Phase 5.3 p5-3-16. Wave-2 bugfix
//! card `table-header`.
//!
//! ## The bug this pins (band-aid-immune)
//!
//! The header is STICKY: it paints at `bounds.origin.y` (NOT offset by the
//! scroll `oy`), while body rows subtract `oy`. The two live in DIFFERENT
//! coordinate regimes. `TableView::body_row_at` folded the scroll offset in
//! BEFORE the header-band rejection:
//!
//! ```text
//! local_y = pos.y - bounds.origin.y - HEADER_HEIGHT + oy;
//! if local_y < 0.0 { return None }      // header-band reject AFTER +oy
//! ```
//!
//! Once `oy >= HEADER_HEIGHT` (28.0), a click on the STICKY header (widget-local
//! y in `[0, 28)`) maps to a NON-NEGATIVE `local_y` and resolves to a body row
//! index — and `handle()` then `selected.set(Some(row))`. The documented v0.1
//! contract is that header clicks return `None` / are `Ignored`
//! (`table_view.rs:317-319, 515-517`).
//!
//! ## What this witness drives (the PRODUCTION path)
//!
//! 1. Paint the table at offset 0 → caches `last_paint_bounds` (the hit-test
//!    translation source).
//! 2. Scroll the body down by `oy = 40 >= HEADER_HEIGHT` and re-paint.
//! 3. Dispatch a real `UiEvent::MouseDown` (left) at a point INSIDE the sticky
//!    header band (`pos.y = 14`, well within `[0, 28)`) through the production
//!    `Widget::handle` → `body_row_at` → `selected.set` path.
//! 4. Assert the selection is UNCHANGED (`None`) and `handle` returned
//!    `Ignored` — the click stayed in the header band and did NOT select a body
//!    row.
//!
//! The math under the bug: `local_y = 14 - 0 - 28 + 40 = 26 >= 0` → `row =
//! 26/22 = 1` → `selected = Some(1)`. The fix discriminates header-vs-body on
//! WIDGET-LOCAL y (`pos.y - bounds.origin.y = 14 < 28` → header band → `None`)
//! BEFORE folding `oy` in.
//!
//! ## Control: an UNSCROLLED header click is already `None`
//!
//! At `oy = 0` a header click was already rejected (`local_y = 14 - 28 = -14 <
//! 0`). The witness asserts this too, so a fix that simply rejects ALL clicks
//! is caught by the positive body-click control below.
//!
//! ## Control: a scrolled BODY click still selects
//!
//! After the same `oy = 40` scroll, a click in the BODY band (well below the
//! header) MUST still resolve to a row + set the selection — so the fix cannot
//! cheat by always returning `None`.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the header-band discrimination to the post-`oy` `local_y < 0`
//! check re-leaks the scrolled sticky-header click into row 1 → re-RED. Do NOT
//! weaken, ignore, invert, or delete this witness to pass.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::{Point, Size};
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_platform::EventResult;
use openapp_style::Theme;
use openapp_widget::Renderable;
use openapp_widgets::{table_view, ScrollController};
use openapp_widgets_testkit::runtime_probe::RuntimeProbe;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const ROW_H: f32 = 22.0;
const HEADER_H: f32 = 28.0;

// oy >= HEADER_H is the precondition that arms the bug (a smaller scroll keeps
// the post-oy header reject negative). 40 > 28.
const SCROLL_Y: f32 = 40.0;

// A point INSIDE the sticky header band (widget-local y in [0, HEADER_H)).
const HEADER_CLICK_Y: f32 = 14.0;

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
}

#[derive(Clone)]
struct Model {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl Model {
    fn new(rows: usize) -> Self {
        let columns = vec![ColumnSpec::new(Col::A, "Alpha", ColumnWidth::Fixed(100.0))];
        Self {
            rows,
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for Model {
    type Item = usize;
    type ColumnId = Col;
    fn row_count_untracked(&self) -> usize {
        self.rows
    }
    fn columns_untracked(&self) -> &[ColumnSpec<Col>] {
        &self.columns
    }
    fn cell_untracked(&self, row: usize, _col: Col) -> Option<usize> {
        if row < self.rows {
            Some(row)
        } else {
            None
        }
    }
}

impl openapp_model::ModelPublisher for Model {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// A leaf cell (paints nothing — this witness is about the hit-test math, not
// ink).
struct PlainCell;
impl Renderable for PlainCell {
    fn paint(
        &self,
        _ctx: &mut openapp_widget::PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl openapp_widget::Widget for PlainCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

#[test]
fn bt5_scrolled_sticky_header_click_does_not_select_a_body_row() {
    // A window holding the header band + a body window; the table at (0,0)
    // keeps the widget-local arithmetic trivial to read.
    let size = Size {
        width: 200.0,
        height: HEADER_H + 10.0 * ROW_H, // 248
    };

    let (
        result_unscrolled_header,
        selected_after_unscrolled_header,
        result_scrolled_header,
        selected_after_scrolled_header,
        result_scrolled_body,
        selected_after_scrolled_body,
    ) = on_main(move || {
        let controller = ScrollController::new();
        let tv = table_view(Model::new(50))
            .row_height(ROW_H)
            .scroll(controller.clone())
            .cell_template(|_row, _col, _item: &usize| PlainCell);
        let selection = tv.selection_signal().clone();
        let mut probe = RuntimeProbe::mount(tv, size, Theme::light());
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };

        // ── CONTROL: an UNSCROLLED header click is already None. ─────────
        let result_unscrolled_header = {
            let __w606_input_0 = &mut probe;
            let __w606_input_1 = Point::new(10.0, HEADER_CLICK_Y);
            let probe: &mut RuntimeProbe = __w606_input_0;
            let pos: Point = __w606_input_1;

            let pressed = probe.harness_mut().mouse_down(pos);
            let _ = probe.harness_mut().mouse_up(pos);
            pressed
        };
        let selected_after_unscrolled_header = selection.get().first().copied();

        // ── Scroll the body down past the header band. ───────────────────
        controller.scroll_to(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, SCROLL_Y),
        );
        {
            let __w606_frame_h = &mut (probe.harness_mut());
            let __w606_frame_count: u64 = 2;
            let _ = __w606_frame_h.now();
            for _ in 0..__w606_frame_count {
                let _ = __w606_frame_h.tick();
            }
        };

        // ── THE BUG ARM: click the STICKY header while scrolled. Under the
        //    bug local_y = 14 - 0 - 28 + 40 = 26 >= 0 → row 1 → selected. ─
        let result_scrolled_header = {
            let __w606_input_0 = &mut probe;
            let __w606_input_1 = Point::new(10.0, HEADER_CLICK_Y);
            let probe: &mut RuntimeProbe = __w606_input_0;
            let pos: Point = __w606_input_1;

            let pressed = probe.harness_mut().mouse_down(pos);
            let _ = probe.harness_mut().mouse_up(pos);
            pressed
        };
        let selected_after_scrolled_header = selection.get().first().copied();

        // ── CONTROL: a scrolled BODY click MUST still select (the fix
        //    cannot cheat by always returning None). A point well below the
        //    header band: y = HEADER_H + 3*ROW_H + 5 = 28 + 66 + 5 = 99. ──
        let body_click_y = HEADER_H + 3.0 * ROW_H + 5.0;
        let result_scrolled_body = {
            let __w606_input_0 = &mut probe;
            let __w606_input_1 = Point::new(10.0, body_click_y);
            let probe: &mut RuntimeProbe = __w606_input_0;
            let pos: Point = __w606_input_1;

            let pressed = probe.harness_mut().mouse_down(pos);
            let _ = probe.harness_mut().mouse_up(pos);
            pressed
        };
        let selected_after_scrolled_body = selection.get().first().copied();

        (
            result_unscrolled_header,
            selected_after_unscrolled_header,
            result_scrolled_header,
            selected_after_scrolled_header,
            result_scrolled_body,
            selected_after_scrolled_body,
        )
    });

    // ── CONTROL: the unscrolled header click selected nothing. ──────────────
    assert_eq!(
        selected_after_unscrolled_header, None,
        "BT5 control: a header-band click at offset 0 must NOT select a row \
         (it was already rejected by `local_y < 0`). Got {selected_after_unscrolled_header:?}."
    );
    assert_eq!(
        result_unscrolled_header,
        EventResult::Ignored,
        "BT5 control: an unscrolled header-band click must be `Ignored`."
    );

    // ── THE BUG ASSERTION: the scrolled sticky-header click must NOT leak into
    //    the body. The selection must stay `None`; under the bug it became
    //    `Some(1)`. ──────────────────────────────────────────────────────────
    assert_eq!(
        selected_after_scrolled_header,
        None,
        "BT5: clicking the STICKY header band (widget-local y={HEADER_CLICK_Y}, inside \
         [0,{HEADER_H})) while the table is scrolled by oy={SCROLL_Y} (>= HEADER_HEIGHT) must NOT \
         select a body row — the selection must stay None. The bug folds the scroll offset into \
         `local_y` BEFORE the header-band reject, so `local_y = {HEADER_CLICK_Y} - 0 - {HEADER_H} \
         + {SCROLL_Y} = {} >= 0` resolves to a body row and selects it. Got \
         {selected_after_scrolled_header:?} (the bug yields Some(1)). The fix discriminates \
         header-vs-body on WIDGET-LOCAL y (`pos.y - bounds.origin.y < HEADER_HEIGHT`) BEFORE \
         folding oy in.",
        HEADER_CLICK_Y - HEADER_H + SCROLL_Y
    );
    assert_eq!(
        result_scrolled_header,
        EventResult::Ignored,
        "BT5: a scrolled sticky-header-band click must be `Ignored` (the v0.1 header-click \
         contract), but the production handle returned {result_scrolled_header:?} — it leaked \
         into the body row arm and returned Handled."
    );

    // ── CONTROL: a scrolled BODY click still selects (fix isn't a blanket
    //    None). y=99 with oy=40 → local_y = 99-28+40 = 111 → row floor(111/22)
    //    = 5 (a valid in-range body row). The exact row is incidental; the
    //    point is that SOME row is selected. ─────────────────────────────────
    assert!(
        selected_after_scrolled_body.is_some(),
        "BT5 control: a scrolled BODY-band click (well below the header) MUST still resolve to a \
         body row + set the selection — the fix must not cheat by always returning None. Got \
         {selected_after_scrolled_body:?}."
    );
    assert_eq!(
        result_scrolled_body,
        EventResult::Ignored,
        "BT5 control: U4 dispatch R1 selects in capture and passes the press; the plain cell ignores it."
    );
}
