//! **BT2 (B18, p5-3-16 slice) — `TableView` sticky header render.** Phase 5.3
//! p5-3-16. INDEX behavioral registry row B18 ("columns/headers (TableView)").
//!
//! ## What this pins (band-aid-immune)
//!
//! The header label paragraphs paint in the sticky band at `bounds.origin.y`
//! (NOT below it, NOT scrolled). After `scroll.offset.set(Point{x:0,y:200})` +
//! ≥2 pumps, the header paragraph origins are UNCHANGED (sticky) while the body
//! cell content shifted UP (the body window scrolled). The observables are
//! REAL painted paragraph origins (header) + REAL painted cell-fill rect Y
//! (body), read off the mock buffer — NOT a return value.
//!
//! ## AP#18 revert-replay
//!
//! Reverting the sticky-header `bounds.origin.y` anchoring — making the header
//! scroll with `offset.y` (e.g. subtracting `offset.y` from the header origin)
//! — moves the header paragraph origins under scroll → re-RED. Do NOT weaken,
//! ignore, invert, or delete this witness to pass.

#![forbid(unsafe_code)]

use std::rc::Rc;

use openapp_geo::Size;
use openapp_model::{ColumnSpec, ColumnWidth, Notifier, TableChange, TableModel};
use openapp_paint::{Color, Paint};
use openapp_signals::SignalScope;
use openapp_widget::Renderable;
use openapp_widgets::{table_view, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};

const ROW_H: f32 = 22.0;
/// The TableView sticky header band: the Small label's R15 line box + 15, never
/// under 28 (`table_view.rs` `table_header_height`; public reader `TableView::header_height`).
fn header_h() -> f32 {
    28.0_f32.max(crate::common::line_box(openapp_style::Theme::light().type_scale.small) + 15.0)
}

#[derive(Copy, Clone, Eq, PartialEq, Hash, Debug)]
enum Col {
    A,
    B,
}

#[derive(Clone)]
struct HdrModel {
    rows: usize,
    columns: Rc<Vec<ColumnSpec<Col>>>,
    notifier: Notifier<TableChange>,
}
impl HdrModel {
    fn new(rows: usize) -> Self {
        let columns = vec![
            ColumnSpec::new(Col::A, "Alpha", ColumnWidth::Fixed(100.0)),
            ColumnSpec::new(Col::B, "Beta", ColumnWidth::Fixed(100.0)),
        ];
        Self {
            rows,
            columns: Rc::new(columns),
            notifier: Notifier::<TableChange>::new(),
        }
    }
}
impl TableModel for HdrModel {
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

impl openapp_model::ModelPublisher for HdrModel {
    type Change = openapp_model::TableChange;

    fn notifier(&self) -> openapp_model::Notifier<openapp_model::TableChange> {
        self.notifier.clone()
    }
}

// A cell that paints a row-encoded fill so a SPECIFIC body row's Y position is
// trackable across frames. The fill color encodes the row index in its low
// bytes (row N → Color(0x80_00_00_00 | N)), so the witness can find row 9's
// painted cell in both the pre-scroll and post-scroll frames.
struct RowCell {
    row: usize,
    /// w6-05b2-ii — where the cell mounted (a scrolled row's place is the
    /// runtime's geometry; the mock records rects before the translate).
    log: openapp_widgets_testkit::RowMounts,
}
fn row_fill(row: usize) -> Color {
    // High bit set to keep alpha opaque-ish + a distinguishable family; the
    // row index lives in the low 16 bits (rows < 200 fit easily).
    Color::from_rgba_u32(0x80_00_00_00 | (row as u32 & 0xFFFF))
}
impl Renderable for RowCell {
    fn paint(
        &self,
        ctx: &mut openapp_widget::PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(row_fill(self.row)));
    }
}
impl openapp_widget::Widget for RowCell {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.log
            .record(self.row, openapp_widgets_testkit::mount_id(mount));
    }
}

// Collect every DrawParagraph origin (header labels) from a painted frame.
fn header_origins(
    mock: &MockPainter,
) -> Vec<openapp_geo::space::Point<openapp_geo::space::Committed>> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::DrawParagraph { origin, .. } => Some(*origin),
            _ => None,
        })
        .collect()
}

// The on-screen top of a SPECIFIC body row's cell — the runtime's window
// rect of the mounted cell — if that row's cell also reached PAINT this frame
// (its row-encoded fill is in the mock).
fn body_row_top(
    probe: &mut openapp_widgets_testkit::runtime_probe::RuntimeProbe,
    log: &openapp_widgets_testkit::RowMounts,
    mock: &MockPainter,
    row: usize,
) -> Option<f32> {
    let want = row_fill(row);
    let painted = mock.calls.iter().any(|c| {
        matches!(c,
        PaintCall::FillRect { paint: Paint::Solid(color), .. } if *color == want)
    });
    let table = probe.root_id();
    painted
        .then(|| {
            log.live(probe.harness_mut(), table)
                .into_iter()
                .find(|(r, _)| *r == row)
                .map(|(_, rect)| rect.origin.y)
        })
        .flatten()
}

#[test]
fn bt2_header_paints_in_sticky_band_and_is_invariant_under_scroll() {
    // 200 rows so a y=200 scroll has plenty of body below the window. Viewport
    // ~10 body rows.
    let body_viewport = 10.0 * ROW_H;
    let bounds: openapp_geo::space::Rect<openapp_geo::space::Committed> =
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 200.0,
                height: header_h() + body_viewport,
            },
        };

    // Track ROW 9 specifically — it is visible in BOTH frames: at offset 0 its
    // top is HEADER_H + 9*ROW_H = 28 + 198 = 226 (< 238, inside the viewport);
    // at offset 198 (a clean 9-row scroll) its top is 28 + 198 - 198 = 28.
    const TRACKED_ROW: usize = 9;
    const SCROLL_Y: f32 = 9.0 * ROW_H; // 198 — a clean 9-row body scroll

    let (header_origins_pre, body_top_pre, header_origins_post, body_top_post) =
        on_main(move || {
            let scope = SignalScope::new();
            scope.run(|| {
                let controller = ScrollController::new();
                let log = openapp_widgets_testkit::RowMounts::new();
                let cells = log.clone();
                let tv = table_view(HdrModel::new(200))
                    .row_height(ROW_H)
                    .scroll(controller.clone())
                    .cell_template(move |row, _col, _item: &usize| RowCell {
                        row,
                        log: cells.clone(),
                    });

                // ── Frame at offset 0 ────────────────────────────────────────
                // The mounted table in the production runtime, scrolled by
                // its controller — the cells are the mounted rows' children.
                let mut probe = openapp_widgets_testkit::runtime_probe::RuntimeProbe::mount(
                    tv,
                    bounds.size,
                    openapp_style::Theme::light(),
                );
                probe.frames(2);
                let mock_pre: MockPainter = probe.paint_mock();
                let header_origins_pre = header_origins(&mock_pre);
                let body_top_pre = body_row_top(&mut probe, &log, &mock_pre, TRACKED_ROW);

                // ── Scroll the body down by 9 rows + ≥2 frames ───────────────
                controller.scroll_to(openapp_geo::space::Point::new(0.0, SCROLL_Y));
                probe.frames(2);
                let mock_post: MockPainter = probe.paint_mock();
                let header_origins_post = header_origins(&mock_post);
                let body_top_post = body_row_top(&mut probe, &log, &mock_post, TRACKED_ROW);

                (
                    header_origins_pre,
                    body_top_pre,
                    header_origins_post,
                    body_top_post,
                )
            })
        });

    // ── Header is in the sticky band: every header paragraph origin.y sits
    //    inside [bounds.origin.y, bounds.origin.y + HEADER_H). ─────────────
    assert!(
        !header_origins_pre.is_empty(),
        "BT2: the header labels must reach PAINT (≥1 DrawParagraph) at offset 0."
    );
    for o in &header_origins_pre {
        assert!(
            o.y >= 0.0 && o.y < header_h(),
            "BT2: a header label paragraph must paint in the sticky band [0, {}) at \
             bounds.origin.y, but one painted at y={}.",
            header_h(),
            o.y
        );
    }

    // ── Header is invariant under scroll: the SAME origins after y=200. ───
    assert_eq!(
        header_origins_pre.len(),
        header_origins_post.len(),
        "BT2: the header must paint the same number of labels before/after scroll."
    );
    for (pre, post) in header_origins_pre.iter().zip(header_origins_post.iter()) {
        assert!(
            (pre.x - post.x).abs() < 0.5 && (pre.y - post.y).abs() < 0.5,
            "BT2: the header is STICKY — its paragraph origins must be UNCHANGED after a \
             scroll write (pre={pre:?} post={post:?}). Reverting the sticky-header \
             bounds.origin.y anchoring (making it scroll with offset.y) moves these → re-RED."
        );
    }

    // ── The BODY shifted up: ROW 9's cell moved from y=226 (offset 0) to
    //    y=28 (offset 198) — a clean 198px shift = the scroll write. This
    //    proves the header sticky claim is NOT moot (the body DID scroll). ──
    let body_top_pre = body_top_pre.expect("BT2: row 9's cell must paint at offset 0");
    let body_top_post = body_top_post.expect("BT2: row 9's cell must paint after scroll");
    assert!(
        (body_top_pre - (header_h() + TRACKED_ROW as f32 * ROW_H)).abs() < 0.5,
        "BT2 setup: row {TRACKED_ROW}'s cell top at offset 0 must be HEADER_H + row*ROW_H = {}, \
         got {body_top_pre}.",
        header_h() + TRACKED_ROW as f32 * ROW_H
    );
    let header = header_h();
    assert!(
        (body_top_post - header).abs() < 0.5,
        "BT2: row {TRACKED_ROW}'s cell must scroll UP to the top of the body band (y=HEADER_H={header}) \
         after a {SCROLL_Y}px scroll, got {body_top_post}. The body subtracts scroll_offset.y \
         while the header does not — if the body did not scroll, the header sticky claim is moot."
    );
    assert!(
        (body_top_pre - body_top_post - SCROLL_Y).abs() < 0.5,
        "BT2: row {TRACKED_ROW}'s cell must shift by exactly the scroll delta ({SCROLL_Y}px): \
         pre={body_top_pre} post={body_top_post}."
    );
}
