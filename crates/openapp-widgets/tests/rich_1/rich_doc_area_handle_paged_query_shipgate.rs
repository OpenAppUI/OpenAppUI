//! These eleven handle-only contracts keep independent carve/geometry, freshness,
//! mode, prelayout, scrolling and visible-range checks.
#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::Painter;
use openapp_text::{DocPageLayout, PageSetup, RichDocModel, RichStyle, SnapshotSource};
use openapp_widget::{Renderable, Styled as _, WidgetArena};
use openapp_widgets::{rich_doc_area_shared, BlockFragmentRect, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, MockPainter};

/// Compact page: 400×260, 20pt margins → 360×220 content, single column.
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

fn long_para() -> String {
    let mut s = String::new();
    for i in 0..40 {
        s.push_str(&format!(
            "Line segment number {i} wraps across the column. "
        ));
    }
    s
}

/// A many-paragraph corpus that carves several pages.
fn many_paras_model(n: usize) -> RichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    for i in 0..n {
        m.push_paragraph(
            &format!("Short paragraph {i} in the corpus."),
            RichStyle::plain(),
        );
    }
    m
}

/// A leading long paragraph (spans pages/columns) + two short tails — so at
/// least one block splits across a page boundary (>1 fragment).
fn split_model() -> RichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.push_paragraph(&long_para(), RichStyle::plain());
    m.push_paragraph("Tail paragraph one.", RichStyle::plain());
    m.push_paragraph("Tail paragraph two.", RichStyle::plain());
    m
}

/// A NARROW viewport (narrower than a page) so cards left-align at the inset.
const NARROW: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 300.0,
        height: 6000.0,
    },
};

/// A SHORT viewport used for the current_page arm — smaller than a page so the
/// viewport center lands cleanly inside one page's band.
const SHORT: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 300.0,
        height: 300.0,
    },
};

// Detached-fixture paint: since `b46801d00` the pagination carve + block
// shaping run in `prepare_geometry`, NOT in `paint`
// (`geometry-implementation-report.md:66-68` — detached fixtures "explicitly
// bind/prepare … before painting"; "paint-time geometry fallback was not
// restored to satisfy old fixtures"). Bind + prepare the interaction geometry
// through the sanctioned testkit helper before painting/querying, as the
// sibling `rda_paged_caret.rs` fixture does.
/// w5-14b — a DETACHED area declares no viewport (that is registered at
/// mount): the fixture stands in for the runtime's extent commit (the bounds;
/// the area's page-aware content extent).
fn stand_in_extents(area: &RichDocArea, bounds: Rect) {
    area.controller().set_viewport_size_for_test(bounds.size);
    area.controller().set_content_size_for_test(Size {
        width: bounds.size.width,
        height: area.scroll_extent_for_test(),
    });
}

fn mock_paint(area: &mut RichDocArea, bounds: Rect) -> MockPainter {
    let _bounds_source = common::prepare_widget_geometry(area, bounds);
    stand_in_extents(area, bounds);
    let mut painter = MockPainter::new();
    let theme = openapp_style::Theme::light();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    let mut ctx = openapp_widgets_testkit::themed_paint_ctx(
        &mut painter as &mut dyn Painter,
        &theme,
        1.0,
        widget_id,
        &arena,
    );
    area.paint(&mut ctx, bounds);
    painter
}

/// The per-page slice identity tuple — `(first_line, line_count, column,
/// height-as-px)` per slice — the carve fingerprint (fn item so it can be
/// compared with an independently prepared engine carve).
type PageSignature = Vec<(usize, usize, u32, u32)>;
fn sig_of(pl: &DocPageLayout) -> Vec<PageSignature> {
    pl.pages()
        .iter()
        .map(|p| {
            p.slices
                .iter()
                .map(|s| (s.first_line, s.line_count, s.column, s.height as u32))
                .collect()
        })
        .collect()
}

// Authored view metrics plus an independently prepared engine carve, never a
// second widget/query projection, supply the handle-only behavioral oracles.
fn independent(model: &RichDocModel, paged: bool) -> (openapp_text::DocLayoutIndex, DocPageLayout) {
    let mut index = openapp_text::DocLayoutIndex::new();
    index.relayout(
        model,
        &openapp_text::TextStyle::plain(16.0, openapp_paint::Color::rgb(0, 0, 0)),
        if paged {
            compact_setup().column_width()
        } else {
            NARROW.size.width - 32.0
        },
    );
    let mut pages = DocPageLayout::new();
    if paged {
        pages.paginate(&index, compact_setup());
    }
    (index, pages)
}
fn card(page: usize, zoom: f32) -> openapp_geo::space::Rect<openapp_geo::space::Content> {
    openapp_geo::space::Rect::new(
        16.0 * zoom,
        (16.0 + page as f32 * 284.0) * zoom,
        400.0 * zoom,
        260.0 * zoom,
    )
}
fn current(n: usize, top: f32, height: f32, zoom: f32) -> Option<usize> {
    (n > 0).then(|| {
        ((top + height * 0.5 - 16.0 * zoom) / (284.0 * zoom))
            .floor()
            .clamp(0.0, (n - 1) as f32) as usize
    })
}
fn visible(n: usize, top: f32, height: f32, zoom: f32) -> Option<(usize, usize)> {
    let cp = current(n, top, height, zoom)?;
    let cards: Vec<_> = (0..n)
        .filter(|&page| {
            let r = card(page, zoom);
            r.origin.y < top + height && r.origin.y + r.size.height > top
        })
        .collect();
    Some((
        cards.first().copied().unwrap_or(cp).min(cp),
        cards.last().copied().unwrap_or(cp).max(cp),
    ))
}
fn fragments(model: &RichDocModel, id: openapp_text::BlockId) -> Vec<BlockFragmentRect> {
    let (_, pages) = independent(model, true);
    pages
        .pages()
        .iter()
        .enumerate()
        .flat_map(|(page, assignment)| {
            assignment
                .placed_slices()
                .filter(move |(slice, _)| slice.block == id)
                .map(move |(slice, top)| {
                    let column = compact_setup().column_rect(slice.column).unwrap();
                    BlockFragmentRect::new(
                        Some(page),
                        openapp_geo::space::Rect::new(
                            16.0 + column.origin.x,
                            16.0 + page as f32 * 284.0 + column.origin.y + top,
                            column.size.width,
                            slice.height,
                        ),
                    )
                })
        })
        .collect()
}
#[test]
fn handle_queries_publish_independent_page_and_fragment_geometry() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let mut widget = rich_doc_area_shared(model.clone())
            .paged(true)
            .font_size(16.0);
        let handle = widget.handle();
        let _ = mock_paint(&mut widget, NARROW);
        let (_, pages) = independent(&model.borrow(), true);
        let n = pages.pages().len();
        assert!(n >= 2);
        assert_eq!(handle.page_count(), Some(n));
        for page in 0..n {
            assert_eq!(handle.page_rect(page), Some(card(page, 1.0)));
        }
        assert_eq!(handle.page_rect(n), None);
        assert_eq!(handle.page_rect(9999), None);
        assert_eq!(
            handle.current_page(),
            current(n, 0.0, NARROW.size.height, 1.0)
        );
        for block in 0..3 {
            let id = model.borrow().block(block).id();
            assert_eq!(handle.block_rects(id), fragments(&model.borrow(), id));
            assert!(!handle.block_rects(id).is_empty());
        }
        assert!(handle.block_rects(model.borrow().block(0).id()).len() >= 2);
        assert_eq!(handle.with_page_layout(sig_of), Some(sig_of(&pages)));
    });
}
#[test]
fn handle_queries_are_sync_first_after_a_handle_edit() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(many_paras_model(20));
        let mut widget = rich_doc_area_shared(model.clone())
            .paged(true)
            .font_size(16.0);
        let handle = widget.handle();
        let _ = mock_paint(&mut widget, NARROW);
        let before = handle.page_count().unwrap();
        let (_, old) = independent(&model.borrow(), true);
        assert_eq!(before, old.pages().len());
        handle
            .with_history(SnapshotSource::Structural, |m| {
                for i in 0..40 {
                    m.push_paragraph(
                        &format!("Appended paragraph {i} extends the document."),
                        RichStyle::plain(),
                    );
                }
            })
            .expect("history commits");
        // Deliberately no paint: each public query must synchronize the existing layout.
        let (_, pages) = independent(&model.borrow(), true);
        assert!(pages.pages().len() > before);
        assert_eq!(handle.page_count(), Some(pages.pages().len()));
        assert_eq!(handle.page_rect(before), Some(card(before, 1.0)));
        let last = {
            let m = model.borrow();
            m.block(m.block_count() - 1).id()
        };
        assert_eq!(handle.block_rects(last), fragments(&model.borrow(), last));
        assert!(!handle.block_rects(last).is_empty());
        assert_eq!(handle.with_page_layout(sig_of), Some(sig_of(&pages)));
    });
}
#[test]
fn scroll_to_page_drives_the_shared_controller_and_clamps_to_authored_extent() {
    on_main(|| {
        // Reveal requests are settled by the real mounted runtime.
        let controller = openapp_widgets::ScrollController::new();
        let widget =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(40)))
                .paged(true)
                .font_size(16.0)
                .scroll(controller.clone());
        let handle = widget.handle();
        let mut h = openapp_widgets_testkit::mount_at(SHORT.size, SHORT.size, move || widget);
        h.tick_until_idle();
        let n = handle.page_count().unwrap();
        assert!(n >= 3);
        let max = (n as f32 * 260.0 + (n - 1) as f32 * 24.0 + 32.0
            - controller.viewport_size_signal().peek().height)
            .max(0.0);
        for target in [0, n / 2, n - 1, n + 5] {
            handle.scroll_to_page(target);
            h.tick_until_idle();
            let expected = (target.min(n - 1) as f32 * 284.0).min(max);
            assert!((controller.offset_signal().peek().y - expected).abs() < 0.01);
            assert_eq!(
                handle.current_page(),
                current(n, expected, SHORT.size.height, 1.0)
            );
        }
        handle.scroll_to_page(0);
        h.tick_until_idle();
        assert_eq!(controller.offset_signal().peek().y, 0.0);
        let continuous_controller = openapp_widgets::ScrollController::new();
        let cont =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(40)))
                .font_size(16.0)
                .scroll(continuous_controller.clone());
        let ch = cont.handle();
        let mut continuous =
            openapp_widgets_testkit::mount_at(SHORT.size, SHORT.size, move || cont);
        continuous.tick_until_idle();
        let before = continuous_controller.offset_signal().peek();
        ch.scroll_to_page(2);
        continuous.tick_until_idle();
        assert_eq!(continuous_controller.offset_signal().peek(), before);
    });
}
#[test]
fn continuous_mode_has_one_content_fragment_and_no_paged_queries() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let mut widget = rich_doc_area_shared(model.clone()).font_size(16.0);
        let handle = widget.handle();
        let _ = mock_paint(&mut widget, NARROW);
        assert_eq!(handle.page_count(), None);
        assert_eq!(handle.page_rect(0), None);
        assert_eq!(handle.current_page(), None);
        assert_eq!(handle.with_page_layout(sig_of), None);
        assert_eq!(handle.visible_page_range(), None);
        let (index, _) = independent(&model.borrow(), false);
        let entry = &index.entries()[0];
        let actual = handle.block_rects(entry.id);
        assert_eq!(actual.len(), 1);
        assert_eq!(actual[0].page, None);
        assert_eq!(
            actual[0].rect,
            openapp_geo::space::Rect::new(16.0, 16.0 + entry.y, 268.0, entry.height)
        );
        let before = widget.controller().offset_signal().peek();
        handle.scroll_to_page(1);
        assert_eq!(widget.controller().offset_signal().peek(), before);
    });
}
#[test]
fn pre_paint_queries_are_empty_and_no_op() {
    on_main(|| {
        let model = openapp_text::SharedRichDocModel::new(split_model());
        let widget = rich_doc_area_shared(model.clone()).paged(true);
        let handle = widget.handle();
        assert_eq!(handle.page_count(), Some(0));
        assert_eq!(handle.page_rect(0), None);
        assert_eq!(handle.current_page(), None);
        assert!(handle.block_rects(model.borrow().block(0).id()).is_empty());
        assert_eq!(handle.with_page_layout(|pl| pl.pages().len()), Some(0));
        assert_eq!(handle.visible_page_range(), None);
        handle.scroll_to_page(3);
        assert_eq!(widget.controller().offset_signal().peek().y, 0.0);
    });
}
#[test]
fn current_page_tracks_the_shared_controller() {
    on_main(|| {
        let mut widget =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(40)))
                .paged(true)
                .font_size(16.0);
        let handle = widget.handle();
        let _ = mock_paint(&mut widget, SHORT);
        let n = handle.page_count().unwrap();
        assert!(n >= 4);
        for k in [0, 1, n / 2] {
            let top = card(k, 1.0).origin.y;
            widget
                .controller()
                .scroll_to(openapp_geo::space::Point::new(0.0, top));
            let actual = widget.controller().offset_signal().peek().y;
            if (actual - top).abs() < 0.01 {
                assert_eq!(handle.current_page(), Some(k));
            }
            assert_eq!(
                handle.current_page(),
                current(n, actual, SHORT.size.height, 1.0)
            );
        }
    });
}
const TALL: Rect = openapp_geo::space::Rect::new(0.0, 0.0, 300.0, 900.0);
#[test]
fn visible_page_range_contains_current_page_and_matches_authored_cards() {
    on_main(|| {
        let mut widget =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(40)))
                .paged(true)
                .font_size(16.0);
        let handle = widget.handle();
        let _ = mock_paint(&mut widget, SHORT);
        let n = handle.page_count().unwrap();
        assert!(n >= 5);
        for k in [0, 1, n / 3, n / 2, n - 1] {
            widget
                .controller()
                .scroll_to(openapp_geo::space::Point::new(0.0, card(k, 1.0).origin.y));
            let top = widget.controller().offset_signal().peek().y;
            let (lo, hi) = handle.visible_page_range().unwrap();
            assert!(lo <= hi && hi < n);
            let cp = handle.current_page().unwrap();
            assert!(lo <= cp && cp <= hi);
            assert_eq!(Some((lo, hi)), visible(n, top, SHORT.size.height, 1.0));
        }
    });
}
#[test]
fn visible_page_range_spans_two_pages_at_a_boundary() {
    on_main(|| {
        let mut widget =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(40)))
                .paged(true)
                .font_size(16.0);
        let handle = widget.handle();
        let _ = mock_paint(&mut widget, SHORT);
        let n = handle.page_count().unwrap();
        assert!(n >= 5);
        let k = n / 2;
        let target = card(k + 1, 1.0).origin.y - 150.0;
        widget
            .controller()
            .scroll_to(openapp_geo::space::Point::new(0.0, target));
        assert!(
            (widget.controller().offset_signal().peek().y - target).abs() < 0.01,
            "fixture must reach actual boundary"
        );
        assert_eq!(handle.visible_page_range(), Some((k, k + 1)));
        let cp = handle.current_page().unwrap();
        assert!(k <= cp && cp <= k + 1);
    });
}
#[test]
fn visible_page_range_narrows_and_tracks_authored_zoomed_cards() {
    on_main(|| {
        let mut a =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(40)))
                .paged(true)
                .font_size(16.0);
        let mut b =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(40)))
                .paged(true)
                .page_zoom(2.0)
                .font_size(16.0);
        let ha = a.handle();
        let hb = b.handle();
        let _ = mock_paint(&mut a, TALL);
        let _ = mock_paint(&mut b, TALL);
        let n = ha.page_count().unwrap();
        assert_eq!(hb.page_count(), Some(n));
        assert!(n >= 4);
        let r1 = ha.visible_page_range().unwrap();
        let r2 = hb.visible_page_range().unwrap();
        assert_eq!(Some(r1), visible(n, 0.0, TALL.size.height, 1.0));
        assert_eq!(Some(r2), visible(n, 0.0, TALL.size.height, 2.0));
        assert!(r2.1 - r2.0 < r1.1 - r1.0);
        for page in 0..n {
            assert_eq!(ha.page_rect(page), Some(card(page, 1.0)));
            assert_eq!(hb.page_rect(page), Some(card(page, 2.0)));
        }
    });
}
#[test]
fn visible_page_range_is_none_continuous_and_pre_paint() {
    on_main(|| {
        let mut cont =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(20)));
        let ch = cont.handle();
        let _ = mock_paint(&mut cont, SHORT);
        assert_eq!(ch.visible_page_range(), None);
        let paged =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(20)))
                .paged(true);
        assert_eq!(paged.handle().visible_page_range(), None);
    });
}
#[test]
fn visible_page_range_clamps_at_both_ends() {
    on_main(|| {
        let mut widget =
            rich_doc_area_shared(openapp_text::SharedRichDocModel::new(many_paras_model(40)))
                .paged(true)
                .font_size(16.0);
        let handle = widget.handle();
        let _ = mock_paint(&mut widget, SHORT);
        let n = handle.page_count().unwrap();
        assert!(n >= 5);
        widget
            .controller()
            .scroll_to(openapp_geo::space::Point::new(0.0, 0.0));
        assert_eq!(handle.visible_page_range().unwrap().0, 0);
        widget
            .controller()
            .scroll_to(openapp_geo::space::Point::new(0.0, 1.0e9));
        let top = widget.controller().offset_signal().peek().y;
        assert_eq!(handle.visible_page_range().unwrap().1, n - 1);
        assert_eq!(
            handle.visible_page_range(),
            visible(n, top, SHORT.size.height, 1.0)
        );
    });
}
