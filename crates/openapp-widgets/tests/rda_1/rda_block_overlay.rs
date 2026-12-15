//! **Card B3 — RichDocArea per-block rect query + per-block overlay paint hook
//! witnesses** (the consumer's AI-review-diff-diff substrate).
//!
//! Structural (MockPainter, its `ordered()` op stream + `PaintCtx::new`) probes of the
//! `block_rects` query and the `block_overlay` paint hook, pinning the ONE
//! fragment-rect SSOT the paint + query both read:
//!
//!   (a) `block_rects` for a paragraph split across pages returns one fragment
//!       per page (indices 0,1,…), each rect matching INDEPENDENTLY-derived
//!       engine geometry (page card top + column rect + gap-charged column top);
//!   (b) the hook fires once per VISIBLE fragment with a LOCAL rect that, mapped
//!       through `page_rect(page).origin`, equals the `block_rects` content rect;
//!       ink painted at that rect lands inside the fragment's page card and is
//!       clipped by the card (the active clip at wash time IS the card);
//!   (c) CONSUMER-shaped smoke: a green wash + a gutter bar on two 'changed'
//!       blocks + an accept/reject pill below the LAST changed block's LAST
//!       fragment (positioned via `block_rects`), all three inks present at the
//!       expected rects, the pill on the correct page;
//!   (d) CULLING: the hook never fires for an off-screen page;
//!   (e) CONTINUOUS mode: the hook fires with `page == None` and the entry-band
//!       rect; `block_rects` returns exactly one fragment (`page None`);
//!   (f) an unknown `BlockId` → an EMPTY vector, no panic (both presentations).
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint, Painter};
use openapp_text::{BlockId, PageSetup, RichDocModel, RichStyle};
use openapp_widget::WidgetArena;
use openapp_widgets::{
    rich_doc_area_shared, BlockOverlayCtx, ChromeZ, DocChromeLayer, DocDragRequest, RichDocArea,
};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter, PaintCall};
use openapp_paint::test_support::mock::{PaintOp, Recorded};

// Widget-private layout constants, mirrored here for independent derivation.
const PAD: f32 = 16.0;
const PAGE_GAP: f32 = 24.0; // PAGE_GAP_DEFAULT

/// A compact page so a modest paragraph splits across pages: 400×260 with 20pt
/// margins → 360×220 content, single column (mirrors the A3/A5 witnesses).
fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(260.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0)
}

type LocalRect = openapp_geo::space::Rect<openapp_geo::space::Local>;

/// The page card canvas in the paged chrome's LOCAL space (origin the card's
/// top-left) — the paged band's clip.
fn card() -> LocalRect {
    LocalRect::new(
        0.0,
        0.0,
        compact_setup().page_width,
        compact_setup().page_height,
    )
}

// w7-21b — the chrome below is installed through `chrome_layer` as NAMED
// paint-only `DocChromeLayer`s (A6-15 #1: no closure layer). Each layer's
// `rect` is
// the band's whole clip the test already knows (paged: the card canvas;
// continuous: the viewport) — so the layer's clip equals the clip the hook
// painted under, and its ink is exactly the hook's. A paint-only layer
// declines every press.

/// Records every fragment ctx and washes its band in `ink`.
struct Recorder {
    area: LocalRect,
    ink: Color,
    sink: Rc<RefCell<Vec<BlockOverlayCtx>>>,
}

impl DocChromeLayer for Recorder {
    fn z(&self) -> ChromeZ {
        ChromeZ::Overlay
    }
    fn rect(&self, _ctx: &openapp_widgets::ChromeAnchor) -> Option<LocalRect> {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return None;
        };
        Some(self.area)
    }
    fn paint(
        &self,
        painter: &mut openapp_paint::LocalPaintScope<'_>,
        ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return;
        };
        self.sink.borrow_mut().push(ctx.clone());
        painter.fill_rect(
            ctx.rect,
            &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(self.ink),
        );
    }
    fn begin(
        &self,
        _req: &DocDragRequest,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return false;
        };
        false
    }
}

/// Records the page of every fragment it is painted for.
struct PageLog {
    sink: Rc<RefCell<Vec<usize>>>,
}

impl DocChromeLayer for PageLog {
    fn z(&self) -> ChromeZ {
        ChromeZ::Overlay
    }
    fn rect(&self, _ctx: &openapp_widgets::ChromeAnchor) -> Option<LocalRect> {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return None;
        };
        Some(card())
    }
    fn paint(
        &self,
        _painter: &mut openapp_paint::LocalPaintScope<'_>,
        ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return;
        };
        if let Some(page) = ctx.page {
            self.sink.borrow_mut().push(page);
        }
    }
    fn begin(
        &self,
        _req: &DocDragRequest,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return false;
        };
        false
    }
}

/// The consumer's AI-review-diff chrome: a wash + a gutter bar on the changed
/// blocks, and an accept / reject pill under the last changed block's last
/// fragment.
struct ReviewDiff {
    changed: [BlockId; 2],
    last_changed: BlockId,
}

impl DocChromeLayer for ReviewDiff {
    fn z(&self) -> ChromeZ {
        ChromeZ::Overlay
    }
    fn rect(&self, _ctx: &openapp_widgets::ChromeAnchor) -> Option<LocalRect> {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return None;
        };
        Some(card())
    }
    fn paint(
        &self,
        painter: &mut openapp_paint::LocalPaintScope<'_>,
        ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return;
        };
        review_diff_paint(self.changed, self.last_changed, painter, ctx.clone());
    }
    fn begin(
        &self,
        _req: &DocDragRequest,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return false;
        };
        false
    }
}

/// Long text that wraps into many lines at the compact column width, so it
/// overflows one page and splits across several.
fn long_para() -> String {
    let mut s = String::new();
    for i in 0..40 {
        s.push_str(&format!(
            "Line segment number {i} wraps across the column. "
        ));
    }
    s
}

/// The widget-local x of a page card's left edge for a viewport of `vp_w`
/// (centered when wider than a page, else `PAD`) — the independent mirror of
/// `build_paged_geometry`'s `card_left` in widget-local space.
fn card_left_local(vp_w: f32, page_w: f32) -> f32 {
    if vp_w > page_w {
        (vp_w - page_w) / 2.0
    } else {
        PAD
    }
}

const TALL: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 500.0,
        height: 6000.0,
    },
};

fn paint_mock(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
) -> MockPainter {
    let mut painter = MockPainter::new();
    paint_into(area, geo, bounds, &mut painter as &mut dyn Painter);
    painter
}

fn paint_ops(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
) -> MockPainter {
    let mut rec = MockPainter::new();
    paint_into(area, geo, bounds, &mut rec as &mut dyn Painter);
    rec
}

// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping + caret/selection caches run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — detached fixtures "explicitly
// bind/prepare … before painting"; "paint-time geometry fallback was not
// restored to satisfy old fixtures"). Bind + prepare the interaction geometry
// through the sanctioned testkit helper before painting, as the sibling
// `rda_paged_caret.rs` fixture does. (The pre-first-paint fixture in
// `block_rects_unknown_block_is_empty` deliberately does NOT prepare/paint — it
// pins the empty-before-paint state — so it keeps its immutable binding.)
fn paint_into(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
    painter: &mut dyn Painter,
) {
    geo.prepare(area, bounds);
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx =
        openapp_widgets_testkit::themed_paint_ctx(painter, &theme, 1.0, widget_id, &arena);
    geo.paint(&mut ctx, area);
}

// Numeric fixture oracle: callers state the page/identity mapping being checked.
fn approx<A, B>(a: openapp_geo::space::Rect<A>, b: openapp_geo::space::Rect<B>) -> bool {
    (a.origin.x - b.origin.x).abs() < 0.5
        && (a.origin.y - b.origin.y).abs() < 0.5
        && (a.size.width - b.size.width).abs() < 0.5
        && (a.size.height - b.size.height).abs() < 0.5
}

fn within<S>(inner: openapp_geo::space::Rect<S>, outer: openapp_geo::space::Rect<S>) -> bool {
    inner.origin.x >= outer.origin.x - 0.5
        && inner.origin.y >= outer.origin.y - 0.5
        && inner.origin.x + inner.size.width <= outer.origin.x + outer.size.width + 0.5
        && inner.origin.y + inner.size.height <= outer.origin.y + outer.size.height + 0.5
}

// ── (a) block_rects: one fragment per page, rects == engine geometry ─────────
#[test]
fn block_rects_split_paragraph_matches_engine_geometry() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        let bid = m.push_paragraph(&long_para(), RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true);
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let _ = paint_mock(&mut area, &mut area_geo, TALL);
        let frags = area.handle().block_rects(bid);
        assert!(
            frags.len() >= 2,
            "the long paragraph must split across pages, got {} fragment(s)",
            frags.len()
        );

        // Independent engine derivation: page card top + page-local column rect +
        // the engine's gap-charged column top, per placed slice.
        let setup = compact_setup();
        let cl = card_left_local(TALL.size.width, setup.page_width);
        let expected: Vec<(usize, openapp_geo::space::Rect<openapp_geo::space::Content>)> = area
            .handle()
            .with_page_layout(|pl| {
                pl.slices_for_block(bid)
                    .iter()
                    .map(|(p, s)| {
                        let col_rect = setup.column_rect(s.column).expect("column in range");
                        let col_top = pl.pages()[*p]
                            .y_offset_for_block(bid)
                            .expect("block present on its page");
                        let card_content_top = PAD + *p as f32 * (setup.page_height + PAGE_GAP);
                        (
                            *p,
                            openapp_geo::space::Rect {
                                origin: openapp_geo::space::Point::new(
                                    cl + col_rect.origin.x,
                                    card_content_top + col_rect.origin.y + col_top,
                                ),
                                size: Size {
                                    width: col_rect.size.width,
                                    height: s.height,
                                },
                            },
                        )
                    })
                    .collect()
            })
            .expect("paged");

        assert_eq!(
            frags.len(),
            expected.len(),
            "block_rects fragment count == engine slice count"
        );
        for (i, (f, (ep, er))) in frags.iter().zip(expected.iter()).enumerate() {
            assert_eq!(
                f.page,
                Some(*ep),
                "fragment {i} page index == engine page (ascending 0,1,…)"
            );
            // A single-paragraph document places one fragment per page it spans,
            // so the ordinal IS the page index.
            assert_eq!(f.page, Some(i), "fragment {i} sits on page {i}");
            assert!(
                approx(f.rect, *er),
                "fragment {i} rect {:?} == engine geometry {:?}",
                f.rect,
                er
            );
        }
    });
}

// ── (b) hook fires per visible fragment; SSOT + clipped-to-card ──────────────
const WASH: Color = Color::from_rgba_u32(0x22_88_44_66);

#[test]
fn block_overlay_ssot_and_card_clip() {
    on_main(|| {
        let recorded: Rc<RefCell<Vec<BlockOverlayCtx>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&recorded);
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        let bid = m.push_paragraph(&long_para(), RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
            .paged(true)
            .chrome_layer(Recorder {
                area: card(),
                ink: WASH,
                sink,
            });
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let _ = paint_mock(&mut area, &mut area_geo, TALL); // stamp bounds, carve pages
        let frags = area.handle().block_rects(bid);
        assert!(frags.len() >= 2, "must split across pages");

        // Re-paint now that geometry is settled and capture the ctxs.
        recorded.borrow_mut().clear();
        let _ = paint_mock(&mut area, &mut area_geo, TALL);
        let ctxs = recorded.borrow();

        // Fires exactly once per placed fragment (TALL shows every page).
        assert_eq!(
            ctxs.len(),
            frags.len(),
            "hook fires once per visible fragment"
        );

        let card_local = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: compact_setup().page_width,
                height: compact_setup().page_height,
            },
        };
        for (i, c) in ctxs.iter().enumerate() {
            assert_eq!(c.block, bid, "ctx block id");
            let page = c.page.expect("paged ctx carries a page");
            // SSOT: local rect mapped through page_rect(page) == block_rects rect.
            let pr = area.handle().page_rect(page).expect("page rect");
            let mapped: openapp_geo::space::Rect<openapp_geo::space::Content> =
                openapp_geo::space::Rect {
                    origin: openapp_geo::space::Point::new(
                        c.rect.origin.x + pr.origin.x,
                        c.rect.origin.y + pr.origin.y,
                    ),
                    size: c.rect.size,
                };
            assert!(
                approx(mapped, frags[i].rect),
                "fragment {i}: hook local {:?} + page_rect {:?} == block_rects {:?}",
                c.rect,
                pr.origin,
                frags[i].rect
            );
            // Local rect lies inside the card canvas.
            assert!(
                within(c.rect, card_local),
                "fragment {i} local rect {:?} inside card {:?}",
                c.rect,
                card_local
            );
            // fragment ordinal / count.
            assert_eq!(c.fragment_index, i, "fragment ordinal counts up");
            assert_eq!(c.fragment_count, frags.len(), "fragment count == total");
            // content_rect == the page's margin-inset band.
            assert!(
                approx(c.content_rect, compact_setup().content_rect()),
                "content_rect == PageSetup::content_rect()"
            );
        }
        drop(ctxs);

        // Clip proof: replay the op stream with a clip stack; every wash fill's
        // ACTIVE clip must be the card canvas (so the wash can never bleed past
        // the page).
        let ops = paint_ops(&mut area, &mut area_geo, TALL);
        let mut clip_stack: Vec<Option<Rect>> = vec![None];
        let mut wash_fills = 0usize;
        for op in &ops.ordered() {
            match op {
                Recorded::Op(PaintOp::Save) => {
                    let top = *clip_stack.last().unwrap();
                    clip_stack.push(top);
                }
                Recorded::Op(PaintOp::Restore) => {
                    clip_stack.pop();
                    if clip_stack.is_empty() {
                        clip_stack.push(None);
                    }
                }
                Recorded::Op(PaintOp::ClipRect(r)) => {
                    *clip_stack.last_mut().unwrap() = Some(*r);
                }
                Recorded::Call(PaintCall::FillRect { rect: r, .. }) => {
                    // A wash fill is a fragment-sized fill at a column-band x.
                    let is_wash =
                        frags.iter().any(|f| {
                            (f.rect.size.height - r.size.height).abs() < 0.5
                                && (f.rect.size.width - r.size.width).abs() < 0.5
                        }) && (r.origin.x - compact_setup().content_rect().origin.x).abs() < 0.5;
                    if is_wash {
                        wash_fills += 1;
                        let clip = clip_stack.last().unwrap().expect("wash under a clip");
                        assert!(
                            approx(clip, card_local),
                            "wash fill {r:?} active clip {clip:?} must be the card {card_local:?}"
                        );
                    }
                }
                _ => {}
            }
        }
        assert_eq!(
            wash_fills,
            frags.len(),
            "one card-clipped wash fill per fragment"
        );
    });
}

// ── (c) consumer-shaped smoke: wash + gutter bar + pill via block_rects ──────
const C_WASH: Color = Color::from_rgba_u32(0x11_AA_55_55);
const C_GUTTER: Color = Color::from_rgba_u32(0x22_44_CC_FF);
const C_PILL: Color = Color::from_rgba_u32(0xEE_33_33_FF);
const GUTTER_W: f32 = 6.0;
const PILL: Size = Size {
    width: 80.0,
    height: 16.0,
};

/// The review-diff paint body.
fn review_diff_paint(
    changed: [BlockId; 2],
    last_changed: BlockId,
    painter: &mut openapp_paint::LocalPaintScope<'_>,
    ctx: BlockOverlayCtx,
) {
    if !changed.contains(&ctx.block) {
        return;
    }
    // Green wash over the whole fragment band.
    painter.fill_rect(
        ctx.rect,
        &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(C_WASH),
    );
    // Gutter bar just LEFT of the column, kept within the card.
    let gx = (ctx.rect.origin.x - GUTTER_W).max(0.0);
    painter.fill_rect(
        openapp_geo::space::Rect::<openapp_geo::space::Local> {
            origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                gx,
                ctx.rect.origin.y,
            ),
            size: Size {
                width: GUTTER_W,
                height: ctx.rect.size.height,
            },
        },
        &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(C_GUTTER),
    );
    // One accept/reject pill below the LAST changed block's LAST
    // fragment, positioned off the fragment rect (block_rects space).
    if ctx.block == last_changed && ctx.fragment_index + 1 == ctx.fragment_count {
        painter.fill_rect(
            openapp_geo::space::Rect::<openapp_geo::space::Local> {
                origin: openapp_geo::space::Point::<openapp_geo::space::Local>::new(
                    ctx.rect.origin.x,
                    ctx.rect.origin.y + ctx.rect.size.height + 4.0,
                ),
                size: PILL,
            },
            &openapp_paint::Paint::<openapp_geo::space::Local>::Solid(C_PILL),
        );
    }
}

#[test]
fn consumer_ai_review_diff_smoke() {
    on_main(|| {
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        // Several paragraphs so the doc carves multiple pages and the last
        // 'changed' block lands beyond page 0.
        let mut ids = Vec::new();
        for _ in 0..6 {
            ids.push(m.push_paragraph(&long_para(), RichStyle::plain()));
        }
        // Two 'changed' blocks: an early one and a late one.
        let changed_a = ids[0];
        let changed_b = ids[5];
        let last_changed = changed_b;
        let changed = [changed_a, changed_b];

        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
            .paged(true)
            .chrome_layer(ReviewDiff {
                changed,
                last_changed,
            });
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let _ = paint_mock(&mut area, &mut area_geo, TALL);
        // The viewport shows EVERY page: its height is the last page's bottom,
        // read from the carved layout.
        let pages = area.handle().page_count().expect("paged");
        let doc_bottom = (0..pages)
            .filter_map(|p| area.handle().page_rect(p))
            .map(|r| r.origin.y + r.size.height)
            .fold(0.0_f32, f32::max);
        let whole = openapp_geo::space::Rect::new(
            0.0,
            0.0,
            TALL.size.width,
            TALL.size.height.max(doc_bottom.ceil()),
        );
        let _ = paint_mock(&mut area, &mut area_geo, whole);
        let mock = paint_mock(&mut area, &mut area_geo, whole);

        let count = |col: Color| {
            mock.calls
                .iter()
                .filter(|c| matches!(c, PaintCall::FillRect { paint: Paint::Solid(x), .. } if *x == col))
                .count()
        };
        // The two changed blocks; count their visible fragments via block_rects.
        let frags_a = area.handle().block_rects(changed_a);
        let frags_b = area.handle().block_rects(changed_b);
        let total_changed_frags = frags_a.len() + frags_b.len();
        assert_eq!(
            count(C_WASH),
            total_changed_frags,
            "one wash per changed fragment"
        );
        assert_eq!(
            count(C_GUTTER),
            total_changed_frags,
            "one gutter bar per changed fragment"
        );
        assert_eq!(count(C_PILL), 1, "exactly one pill");

        // The pill sits below the LAST changed block's LAST fragment, on that
        // fragment's page — verified by mapping the painted (card-local) pill
        // through page_rect(page) and comparing to the block_rects-derived spot.
        let last_frag = *frags_b.last().expect("changed_b has a fragment");
        let last_page = last_frag.page.expect("paged");
        assert!(last_page >= 1, "the late changed block lands beyond page 0");
        let pill_local = mock
            .calls
            .iter()
            .find_map(|c| match c {
                PaintCall::FillRect {
                    rect,
                    paint: Paint::Solid(x),
                } if *x == C_PILL => Some(*rect),
                _ => None,
            })
            .expect("pill ink");
        let pr = area.handle().page_rect(last_page).expect("page rect");
        let pill_content: openapp_geo::space::Rect<openapp_geo::space::Content> =
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(
                    pill_local.origin.x + pr.origin.x,
                    pill_local.origin.y + pr.origin.y,
                ),
                size: pill_local.size,
            };
        let want_pill: openapp_geo::space::Rect<openapp_geo::space::Content> =
            openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(
                    last_frag.rect.origin.x,
                    last_frag.rect.origin.y + last_frag.rect.size.height + 4.0,
                ),
                size: PILL,
            };
        assert!(
            approx(pill_content, want_pill),
            "pill (mapped to content) {pill_content:?} sits below the last fragment {want_pill:?}"
        );
    });
}

// ── (d) culling: the hook never fires for an off-screen page ─────────────────
#[test]
fn block_overlay_culls_offscreen_pages() {
    on_main(|| {
        let seen: Rc<RefCell<Vec<usize>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&seen);
        let mut m = RichDocModel::new();
        assert!(m.set_page_setup(compact_setup()));
        m.push_paragraph(&long_para(), RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
            .paged(true)
            .chrome_layer(PageLog { sink });
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let _ = paint_mock(&mut area, &mut area_geo, TALL);
        let n = area.handle().page_count().expect("paged");
        assert!(n >= 3, "need >= 3 pages to prove culling, got {n}");

        seen.borrow_mut().clear();
        let short = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 200.0,
            },
        };
        let _ = paint_mock(&mut area, &mut area_geo, short);
        let pages = seen.borrow();
        assert!(
            pages.iter().all(|&p| p == 0),
            "only page 0 is visible in a 200px viewport, saw {pages:?}"
        );
        assert!(
            !pages.contains(&(n - 1)),
            "the last page (far off-screen) must be culled"
        );
    });
}

// ── (e) continuous mode: page None + entry band; one fragment ────────────────
const CONT_WASH: Color = Color::from_rgba_u32(0x55_66_77_88);

#[test]
fn block_overlay_continuous_entry_band() {
    on_main(|| {
        let recorded: Rc<RefCell<Vec<BlockOverlayCtx>>> = Rc::new(RefCell::new(Vec::new()));
        let sink = Rc::clone(&recorded);
        let mut m = RichDocModel::new();
        // The first push REPLACES the pristine seed in place; the second appends.
        let b0 = m.push_paragraph("First continuous paragraph.", RichStyle::plain());
        let b1 = m.push_paragraph("A second continuous paragraph.", RichStyle::plain());
        let mut area = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
            .paged(false)
            // The continuous band's clip is the viewport (the `bounds` below).
            .chrome_layer(Recorder {
                area: LocalRect::new(0.0, 0.0, 500.0, 800.0),
                ink: CONT_WASH,
                sink,
            });
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();

        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 800.0,
            },
        };
        let _ = paint_mock(&mut area, &mut area_geo, bounds);
        recorded.borrow_mut().clear();
        let _ = paint_mock(&mut area, &mut area_geo, bounds);
        let ctxs = recorded.borrow();

        // block_rects: exactly one fragment, page None, for each block.
        for bid in [b0, b1] {
            let frags = area.handle().block_rects(bid);
            assert_eq!(frags.len(), 1, "continuous → one fragment");
            assert_eq!(frags[0].page, None, "continuous fragment has no page");
        }

        // Every ctx: page None; local rect + (0, scroll_y=0) == block_rects rect.
        assert!(ctxs.len() >= 2, "hook fires for the visible blocks");
        for c in ctxs.iter() {
            assert_eq!(c.page, None, "continuous ctx page is None");
            assert_eq!(c.fragment_index, 0, "one fragment → ordinal 0");
            assert_eq!(c.fragment_count, 1, "one fragment → count 1");
            let frags = area.handle().block_rects(c.block);
            assert_eq!(frags.len(), 1);
            // No scroll: content y == local y.
            assert!(
                approx(c.rect, frags[0].rect),
                "continuous local rect {:?} == block_rects content rect {:?}",
                c.rect,
                frags[0].rect
            );
        }
    });
}

// ── (f) unknown BlockId → empty, no panic ────────────────────────────────────
#[test]
fn block_rects_unknown_block_is_empty() {
    on_main(|| {
        let unknown = BlockId::new(9_999_999);

        // Paged.
        let mut mp = RichDocModel::new();
        assert!(mp.set_page_setup(compact_setup()));
        mp.push_paragraph(&long_para(), RichStyle::plain());
        let mut paged = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(mp)).paged(true);
        let mut paged_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = paint_mock(&mut paged, &mut paged_geo, TALL);
        assert!(
            paged.handle().block_rects(unknown).is_empty(),
            "unknown block → empty (paged)"
        );

        // Continuous.
        let mut mc = RichDocModel::new();
        mc.push_paragraph("Continuous body.", RichStyle::plain());
        let mut cont = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(mc)).paged(false);
        let mut cont_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let bounds = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 400.0,
            },
        };
        let _ = paint_mock(&mut cont, &mut cont_geo, bounds);
        assert!(
            cont.handle().block_rects(unknown).is_empty(),
            "unknown block → empty (continuous)"
        );

        // Before the first paint → empty, no panic.
        let mut mb = RichDocModel::new();
        let bid = mb.push_paragraph("Body.", RichStyle::plain());
        let fresh = rich_doc_area_shared(openapp_text::SharedRichDocModel::new(mb)).paged(true);
        assert!(
            fresh.handle().block_rects(bid).is_empty(),
            "before first paint → empty"
        );
    });
}
