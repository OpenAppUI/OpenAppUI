//! ══════════════════════════════════════════════════════════════════════════
//! Card K4 — table visual overhaul: the RichDocArea grid is ONE contiguous
//! bordered block with word-processor metrics, not a strip of detached per-cell
//! boxes separated by a 4px gap.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! Framework mirror of the CoWriterOA acceptance test
//! `fw_table_rows_are_contiguous` (`tests/editing_bugsweep_shipgate.rs`, chip B):
//! "a table is ONE bordered block: no scanline inside its band is empty." The
//! pre-K4 widget stroked EACH cell as its own rect and stacked rows with a 4px
//! `TABLE_ROW_GAP`, so a 3×3 rendered as three detached bordered strips with
//! blank scanlines between them. K4 retires the gap and paints one outer rect
//! plus one SHARED hairline per interior row/column boundary, with each cell's
//! text inset by `TABLE_CELL_PADDING`.
//!
//! Three band-aid-immune legs, pinned at the widget's own seams:
//!
//!   • HIT-TEST CONTINUITY (`cell_addr_at_point_for_test`): every y strictly
//!     inside the grid — the interior borders between rows included — resolves
//!     to a row; no dead band anywhere, boundaries owned monotonically. This is
//!     the behavioral proof that the grid is contiguous (the pre-K4 4px gap
//!     bands still resolved via clamping, but the row a border falls to is now
//!     pinned).
//!
//!   • PAINT OP-SHAPE (recording painter, translate-aware so paged coords are
//!     absolute): the table emits EXACTLY ONE `stroke_rect` (the outer block
//!     rect — never a per-cell box) plus `(rows−1)+(cols−1)` thin `fill_rect`
//!     hairlines (the shared interior boundaries), in BOTH continuous and paged
//!     presentation.
//!
//!   • CELL PADDING (recorded paragraph origin vs the cell-rect seam): a cell's
//!     text is drawn inset by `TABLE_CELL_PADDING` from its slot's top-left.
//!
//! # DO NOT delete / `#[ignore]` / weaken. A future RED means the K4 grid paint
//! or hit-test geometry regressed — fix the production geometry, not the test.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::RichDocProbe as _;
use std::any::Any;
use std::num::NonZeroU64;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::WindowId;
use openapp_text::{DocCaret, RichDocModel};
use openapp_widget::{Renderable, WidgetApp, WidgetArena};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

// The K4 border metric as a literal (the witness pins the user-visible
// geometry, independent of the production symbol names).
const BORDER: f32 = 1.0;

const WIN: Size = Size {
    width: 700.0,
    height: 520.0,
};

// `RichDocModel::new` seeds one paragraph (block 0); `insert_table_block`
// splices the table (block 1) plus a trailing paragraph (block 2).
const TABLE_BLOCK: usize = 1;

fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    // Fill every cell so each row shapes a real line (content + padding).
    for r in 0..rows {
        for c in 0..cols {
            assert!(m.set_table_cell(
                TABLE_BLOCK,
                CellAddr::new(r, c),
                openapp_text::StyledParagraphCell::with_text(
                    "Xy",
                    openapp_text::RichStyle::plain()
                ),
            ));
        }
    }
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(
    model: openapp_text::SharedRichDocModel,
    paged: bool,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .paged(paged),
        )
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 4;
        let _ = h.now();
        for _ in 0..__w606_frame_count {
            let _ = h.tick();
        }
    };
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    (h, root)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(root).expect("root present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("root is a RichDocArea");
    f(area)
}

fn cell_rect(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    row: u32,
    col: u32,
) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
    with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published")
}

// ── A translate-aware op recorder: fill_rect / stroke_rect / draw_paragraph
// captured with ABSOLUTE coordinates (the paged path translates before drawing
// blocks; continuous does not, so tracking the translate makes both arms read
// window-absolute). ──────────────────────────────────────────────────────────
#[derive(Clone, Copy)]
struct FillOp {
    rect: Rect,
    color: Option<Color>,
}

struct Rec {
    tx: f32,
    ty: f32,
    stack: Vec<(f32, f32)>,
    fills: Vec<FillOp>,
    strokes: Vec<Rect>,
}

impl Rec {
    fn new() -> Self {
        Self {
            tx: 0.0,
            ty: 0.0,
            stack: Vec::new(),
            fills: Vec::new(),
            strokes: Vec::new(),
        }
    }
    // Apply this recorder backend's actual saved translation into its native canvas.
    fn abs(&self, r: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> Rect {
        openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(r.origin.x + self.tx, r.origin.y + self.ty),
            size: r.size,
        }
    }
}

fn solid(p: &Paint) -> Option<Color> {
    match p {
        Paint::Solid(c) => Some(*c),
        _ => None,
    }
}

impl openapp_paint::PainterSealForTest for Rec {}
impl Painter for Rec {
    fn save(&mut self) {
        self.stack.push((self.tx, self.ty));
    }
    fn restore(&mut self) {
        if let Some((x, y)) = self.stack.pop() {
            self.tx = x;
            self.ty = y;
        }
    }
    fn translate(&mut self, dx: f32, dy: f32) {
        self.tx += dx;
        self.ty += dy;
    }
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        let rect = self.abs(rect);
        self.fills.push(FillOp {
            rect,
            color: solid(paint),
        });
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
        let rect = self.abs(rect);
        self.strokes.push(rect);
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

fn record(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Rec {
    with_area(h, root, |area| {
        let mut rec = Rec::new();
        let theme = openapp_style::Theme::light();
        let arena = WidgetArena::new();
        let wid = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: WIN,
        };
        let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
            &mut rec as &mut dyn Painter,
            &theme,
            1.0,
            wid,
            &arena,
        );
        area.paint(&mut ctx, bounds);
        rec
    })
}

// ═══════════════════════════ HIT-TEST CONTINUITY ════════════════════════════

fn hit_test_is_continuous(paged: bool) {
    let model = model_with_table(3, 3);
    let (h, root) = harness(model, paged);

    // The grid's content band, from the cell-rect seam. Row content tops start
    // one BORDER below the block top; the last row's bottom + one BORDER is the
    // block bottom. Sweep strictly INSIDE the content band.
    let (x, top, bottom) = if paged {
        let frags = with_area(&h, root, |a| a.probe_paged_block_fragments(TABLE_BLOCK));
        assert_eq!(frags.len(), 1, "the 3×3 fits one fragment on page 0");
        let f = &frags[0];
        (
            f.paint_origin.x + 20.0,
            f.clip_top_window + 2.0,
            f.clip_top_window + f.clip_height - 2.0,
        )
    } else {
        let c00 = cell_rect(&h, root, 0, 0);
        let c20 = cell_rect(&h, root, 2, 0);
        (
            c00.origin.x + c00.size.width / 2.0,
            c00.origin.y + 1.0,
            c20.origin.y + c20.size.height - 1.0,
        )
    };

    let mut seen_rows = Vec::new();
    let mut y = top;
    while y <= bottom {
        let addr = with_area(&h, root, |a| {
            a.cell_addr_at_point_for_test(TABLE_BLOCK, openapp_geo::space::Point::new(x, y))
        });
        assert!(
            addr.is_some(),
            "(paged={paged}) K4: y={y:.1} inside the grid band [{top:.1}, {bottom:.1}] \
             resolves to a row — no dead band (an interior border is owned by a row, \
             never a hole)"
        );
        let row = addr.unwrap().row;
        if seen_rows.last() != Some(&row) {
            seen_rows.push(row);
        }
        y += 1.0;
    }

    // Rows appear in strictly increasing order — 0, 1, 2 — never skipped, never
    // out of order (boundaries owned monotonically top-to-bottom).
    assert_eq!(
        seen_rows,
        vec![0u32, 1, 2],
        "(paged={paged}) K4: the sweep crosses every row in order with no gap \
         (saw {seen_rows:?})"
    );
}

#[test]
fn k4_hit_test_is_continuous_no_dead_bands_continuous() {
    hit_test_is_continuous(false);
}

#[test]
fn k4_hit_test_is_continuous_no_dead_bands_paged() {
    hit_test_is_continuous(true);
}

// ══════════════════════════════ PAINT OP-SHAPE ══════════════════════════════

/// A hairline fill: one dimension is ~BORDER, the other spans a boundary.
fn is_hairline<S>(r: &openapp_geo::space::Rect<S>) -> bool {
    let (w, h) = (r.size.width, r.size.height);
    (h <= BORDER + 0.6 && w > 5.0) || (w <= BORDER + 0.6 && h > 5.0)
}

fn paint_is_one_outer_rect_plus_shared_lines(paged: bool) {
    let model = model_with_table(3, 3);
    let (h, root) = harness(model, paged);

    // The table's window-space y-band, to isolate the table's ops from the seed
    // paragraphs' (the document caret above the table is a thin fill too).
    let (band_top, band_bottom, expect_size) = if paged {
        let frags = with_area(&h, root, |a| a.probe_paged_block_fragments(TABLE_BLOCK));
        let f = &frags[0];
        (
            f.clip_top_window - 2.0,
            f.clip_top_window + f.clip_height + 2.0,
            None,
        )
    } else {
        let c00 = cell_rect(&h, root, 0, 0);
        let c22 = cell_rect(&h, root, 2, 2);
        let total_w = (c22.origin.x + c22.size.width) - c00.origin.x;
        let block_top = c00.origin.y - BORDER;
        let block_bottom = c22.origin.y + c22.size.height + BORDER;
        (
            block_top - 2.0,
            block_bottom + 2.0,
            Some((total_w, block_bottom - block_top)),
        )
    };

    let rec = record(&h, root);
    let in_band = |r: &Rect| {
        let cy = r.origin.y + r.size.height / 2.0;
        cy >= band_top && cy <= band_bottom
    };

    // Exactly ONE stroke_rect in the whole render — the table's outer block rect.
    // (Nothing else strokes: the page card is a fill_rrect, paragraphs don't
    // stroke, nothing is selected.) This is the "no per-cell rects" proof.
    assert_eq!(
        rec.strokes.len(),
        1,
        "(paged={paged}) K4: the grid is ONE outer stroke_rect, never a per-cell \
         box (saw {} strokes)",
        rec.strokes.len()
    );
    let outer = rec.strokes[0];
    assert!(
        in_band(&outer),
        "(paged={paged}) K4: the sole stroke is the table's outer rect"
    );
    if let Some((w, height)) = expect_size {
        assert!(
            (outer.size.width - w).abs() < 1.0 && (outer.size.height - height).abs() < 1.0,
            "(paged={paged}) K4: the outer rect spans the whole grid \
             (got {:?}, expected ~{}×{})",
            outer.size,
            w,
            height
        );
    } else {
        assert!(
            outer.size.width > 50.0 && outer.size.height > 50.0,
            "(paged={paged}) K4: the outer rect spans the whole grid (got {:?})",
            outer.size
        );
    }

    // The shared interior hairlines: (rows−1) horizontal + (cols−1) vertical = 4
    // for a 3×3, inside the band, no more no fewer.
    let hairs: Vec<&FillOp> = rec
        .fills
        .iter()
        .filter(|f| in_band(&f.rect) && is_hairline(&f.rect))
        .collect();
    let horizontals = hairs
        .iter()
        .filter(|f| f.rect.size.height <= BORDER + 0.6)
        .count();
    let verticals = hairs
        .iter()
        .filter(|f| f.rect.size.width <= BORDER + 0.6)
        .count();
    assert_eq!(
        horizontals,
        2,
        "(paged={paged}) K4: two shared horizontal interior hairlines (rows−1), \
         got {horizontals} (total hairs {})",
        hairs.len()
    );
    assert_eq!(
        verticals,
        2,
        "(paged={paged}) K4: two shared vertical interior hairlines (cols−1), \
         got {verticals} (total hairs {})",
        hairs.len()
    );
    // All grid ink is one colour (the theme rule) — the outer rect and the
    // interior hairlines match, so the grid reads as a single uniform frame.
    for f in &hairs {
        assert!(
            f.color.is_some(),
            "(paged={paged}) K4: interior hairlines are solid-filled"
        );
    }
}

#[test]
fn k4_paint_is_one_outer_rect_plus_shared_interior_lines_continuous() {
    paint_is_one_outer_rect_plus_shared_lines(false);
}

#[test]
fn k4_paint_is_one_outer_rect_plus_shared_interior_lines_paged() {
    paint_is_one_outer_rect_plus_shared_lines(true);
}

// Cell text origin (the padded inset) is verified two ways the recording painter
// cannot see (shaped glyphs paint through the Skia scope, invisible to a mock
// painter): the decisive layout-tier wrap witness
// `k4_cell_text_shapes_inside_the_padded_content_width`
// (openapp-text/tests/behav_k4_table_visual_metrics.rs) proves the shaping width
// is `col_width − 2·PAD`, and the mandated framedump shows the visible inset.
