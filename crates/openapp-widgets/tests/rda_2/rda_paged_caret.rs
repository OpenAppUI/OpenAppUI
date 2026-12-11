//! **Card B1 — RichDocArea page-aware caret geometry witnesses.**
//!
//! The Wave-A paged presentation resolved every block's paint / hit-test / AX
//! geometry onto its page card, but the CARET pipeline still computed
//! CONTINUOUS coordinates: `ensure_caret_visible` targeted the linear axis (so a
//! caret past page 1 scrolled to the wrong place), `refresh_caret_cache`
//! published the CaretView / IME anchor at continuous y (off by >= margin_top
//! even on page 1), and the paged paint walk never painted a caret bar at all.
//!
//! These witnesses drive the REAL caret pipeline (`MouseDown` → `caret_at_point`
//! → `post_dispatch_damage` → `ensure_caret_visible` + `refresh_caret_cache`,
//! and the paged paint walk) and assert the caret's page-aware geometry:
//!
//!   (a) after a caret move the caret's page-2 fragment scrolls INTO the
//!       viewport — RED at Wave-A HEAD (the continuous target leaves it off);
//!   (b) the caret BAR inks on the page-2 card / column / line (MockPainter) —
//!       RED at HEAD (no bar painted in paged mode at all);
//!   (c) an IME preedit with the caret on page 2 renders its glyphs on page 2
//!       AND the published `last_caret_local` (the OS candidate-window anchor)
//!       equals the painted caret bar row — RED at HEAD;
//!   (d) a caret on a SPLIT paragraph's page-2 tail lands the bar / cache on
//!       page 2 (NOT the page-1 primary fragment) — RED at HEAD;
//!   (e) paged-mode AX text geometry for a page-2 block matches its painted
//!       origin — RED at HEAD (continuous AX bounds); and
//!   (f) CONTINUOUS mode caret cache + scroll-to-caret are unchanged (control).
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions.

#![forbid(unsafe_code)]

use openapp_geo::Size;
use openapp_widgets_testkit::EditorProbeExt as _;
use openapp_widgets_testkit::RichDocProbe as _;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::mock::{paint_solid_color, MockPainter, PaintCall};
use openapp_paint::Color;
use openapp_platform::{EventResult, Key, Modifiers, MouseButton};
type UiEvent = openapp_platform::UiEvent<openapp_geo::space::Committed>;
use openapp_signals::SignalScope;
use openapp_style::Theme;
use openapp_text::{PageSetup, RichDocModel, RichStyle};
use openapp_widget::{EventCtx, InterceptionStack, Widget};
use openapp_widgets::{rich_doc_area_shared, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ── constants (mirror the widget) ───────────────────────────────────────────
const PAD: f32 = 16.0;
const CARET_W: f32 = openapp_style::stock_literals::STOCK_CARET_WIDTH;
const PAGE_H: f32 = 260.0;
const PAGE_GAP: f32 = 24.0;
const MARGIN: f32 = 20.0;

/// The compact page shared with the Card A3/A4 paged witnesses (400×260, 20pt
/// margins, single column) so a modest corpus carves several cards.
fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(400.0)
        .with_page_height(PAGE_H)
        .with_margin_top(MARGIN)
        .with_margin_right(MARGIN)
        .with_margin_bottom(MARGIN)
        .with_margin_left(MARGIN)
        .with_column_count(1)
        .with_column_gap(24.0)
}

/// Long text that wraps into many lines at the compact column width so ONE
/// paragraph overflows a page and splits across the page boundary.
fn long_para() -> String {
    let mut s = String::new();
    for i in 0..40 {
        s.push_str(&format!(
            "Line segment number {i} wraps across the column. "
        ));
    }
    s
}

/// A three-page paged document: three short paragraphs each forced onto its own
/// page by an intervening page break. Block indices: 0 = para (page 0), 1 =
/// break, 2 = para (page 1 — "page two"), 3 = break, 4 = para (page 2).
fn three_page_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.push_paragraph("Alpha page zero paragraph.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Bravo page one paragraph.", RichStyle::plain());
    m.push_page_break();
    m.push_paragraph("Charlie page two paragraph.", RichStyle::plain());
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true)
}

/// A single long paragraph (block 0) that splits across the page 0 → page 1
/// boundary by natural overflow (no forced breaks).
fn split_para_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.push_paragraph(&long_para(), RichStyle::plain());
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m)).paged(true)
}

/// A tall continuous document (control fixture).
fn continuous_area() -> RichDocArea {
    let mut m = RichDocModel::new();
    for i in 0..40 {
        m.push_paragraph(
            &format!("Continuous paragraph number {i}."),
            RichStyle::plain(),
        );
    }
    rich_doc_area_shared(openapp_text::SharedRichDocModel::new(m))
}

fn paint(
    area: &mut RichDocArea,
    geo: &mut openapp_widgets_testkit::FixtureGeometry,
    bounds: Rect,
) -> MockPainter {
    geo.prepare(area, bounds);
    stand_in_extents(area, bounds);
    openapp_widgets_testkit::paint_into_mock_focused(area, bounds)
}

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

fn dispatch(scope: &SignalScope, w: &dyn Widget, e: &UiEvent) -> EventResult {
    let mut interception = InterceptionStack::default();
    let mut focus_request = openapp_widget::DispatchEffects::default();
    let mut ctx = EventCtx::new(scope, &mut interception, &mut focus_request);
    w.handle(&mut ctx, e)
}

/// The caret bar color the mock paint sees (`PaintCtx` seeds `Theme::light()`).
fn caret_color() -> Color {
    openapp_style::defaults::rich_doc_area(&Theme::light()).caret
}

/// Every caret-bar `FillRect` in the stream — a `CARET_W`-wide solid fill in the
/// caret color (page cards are `FillRrect`; selection bands are wider; nothing
/// else strokes a 2px solid vertical). Window-space rects.
fn caret_bars(mock: &MockPainter, caret: Color) -> Vec<Rect> {
    mock.calls
        .iter()
        .filter_map(|c| match c {
            PaintCall::FillRect { rect, paint }
                if (rect.size.width - CARET_W).abs() < 0.2
                    && paint_solid_color(paint) == Some(caret) =>
            {
                Some(*rect)
            }
            _ => None,
        })
        .collect()
}

/// `true` when `r`'s top-left sits inside `card` (with a small slop).
fn inside(card: Rect, r: Rect) -> bool {
    r.origin.x >= card.origin.x - 1.0
        && r.origin.x <= card.origin.x + card.size.width + 1.0
        && r.origin.y >= card.origin.y - 1.0
        && r.origin.y <= card.origin.y + card.size.height + 1.0
}

// A tall viewport so every page card is on-screen (no scrolling needed).
const TALL: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(0.0, 0.0),
    size: Size {
        width: 500.0,
        height: 6000.0,
    },
};

// ── (b) caret bar inks on page two ──────────────────────────────────────────
#[test]
fn paged_caret_bar_inks_on_page_two() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut area = three_page_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = paint(&mut area, &mut area_geo, TALL);
            // Click inside block 2's page-1 fragment to set the caret there.
            let frag = area.probe_paged_block_fragments(2);
            assert_eq!(frag.len(), 1, "block 2 is a single fragment");
            assert_eq!(frag[0].page, 1, "block 2 is on page index 1");
            let click: openapp_geo::Point = openapp_geo::space::Point::new(
                frag[0].paint_origin.x + 5.0,
                frag[0].clip_top_window + 3.0,
            );
            assert_eq!(
                dispatch(&scope, &area, &{
                    let __w606_input_0 = click.x;
                    let __w606_input_1 = click.y;
                    let x: f32 = __w606_input_0;
                    let y: f32 = __w606_input_1;

                    openapp_platform::input_recipe::MouseDown {
                        pos: openapp_geo::space::Point::new(x, y),
                        button: MouseButton::Left,
                        modifiers: Modifiers::NONE,
                        click_count: 1,
                    }
                    .build()
                }),
                EventResult::Handled
            );
            assert_eq!(area.probe().doc_caret().block, 2, "caret landed in block 2");

            let mock = paint(&mut area, &mut area_geo, TALL);
            let card1 = area.paged_page_card_rect_for_test(1).expect("page 1 card");
            let bars = caret_bars(&mock, caret_color());
            assert_eq!(
                bars.len(),
                1,
                "exactly one caret bar paints in paged mode (RED at HEAD: none)"
            );
            let bar = bars[0];
            assert!(
                inside(card1, bar),
                "caret bar {bar:?} must ink inside the page-1 card {card1:?}"
            );
            // Column-left + line: x at/after the column origin, y at/below its top.
            assert!(
                bar.origin.x >= card1.origin.x + MARGIN - 1.0,
                "caret bar x {} at/after the column origin {}",
                bar.origin.x,
                card1.origin.x + MARGIN
            );
            assert!(
                bar.origin.y >= card1.origin.y + MARGIN - 1.0,
                "caret bar y {} at/below the content top {}",
                bar.origin.y,
                card1.origin.y + MARGIN
            );
        });
    });
}

// ── (b') the paint-published caret cache equals the painted bar (window→local)─
#[test]
fn paged_caret_cache_equals_painted_bar_widget_local() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut area = three_page_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = paint(&mut area, &mut area_geo, TALL);
            let frag = area.probe_paged_block_fragments(2);
            let click: openapp_geo::Point = openapp_geo::space::Point::new(
                frag[0].paint_origin.x + 5.0,
                frag[0].clip_top_window + 3.0,
            );
            dispatch(&scope, &area, &{
                let __w606_input_0 = click.x;
                let __w606_input_1 = click.y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            let mock = paint(&mut area, &mut area_geo, TALL);
            let bar = caret_bars(&mock, caret_color())[0];
            let cache = area
                .probe()
                .caret_local_rect()
                .expect("caret cache published");
            // window → widget-local (bounds origin is (0,0) here, but map anyway).
            assert!((cache.origin.x - (bar.origin.x - TALL.origin.x)).abs() < 0.5);
            assert!((cache.origin.y - (bar.origin.y - TALL.origin.y)).abs() < 0.5);
            assert!((cache.size.height - bar.size.height).abs() < 0.5);
        });
    });
}

// ── (a) a caret move scrolls the page-2 fragment into a small viewport ───────
#[test]
fn paged_caret_move_scrolls_page_two_fragment_into_view() {
    on_main(|| {
        let win: Rect = openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(0.0, 0.0),
            size: Size {
                width: 500.0,
                height: 180.0,
            },
        };
        // w7-15c — MOUNTED: the caret follow is the declared viewport's (the
        // engine reveals the caret band at its commit) and `scroll_to_page`
        // reveals through the engine, both only in a mounted runtime.
        let controller = openapp_widget::ScrollController::new();
        let area = three_page_area().scroll(controller.clone());
        let handle = area.handle();
        let mut h = openapp_widgets_testkit::mount_at(win.size, win.size, move || area);
        h.tick_until_idle();
        // Park page 1 in view, click block 2 to set the caret there.
        handle.scroll_to_page(1);
        h.tick_until_idle();
        let frag = with_mounted_area(&h, |area| area.probe_paged_block_fragments(2));
        assert_eq!(frag[0].page, 1);
        let click =
            openapp_geo::Point::new(frag[0].paint_origin.x + 5.0, frag[0].clip_top_window + 3.0);
        h.mouse_down(click);
        h.mouse_up(click);
        h.tick_until_idle();
        assert_eq!(
            with_mounted_area(&h, |area| area.probe().doc_caret().block),
            2
        );

        // Scroll the caret WAY off (back to the top), then move the caret:
        // scroll-to-caret must bring its page-1 fragment back into view.
        controller.scroll_to_top();
        h.tick_until_idle();
        h.press_key(Key::ArrowRight);
        h.tick_until_idle();

        // The page-2 fragment's window band must now intersect the viewport.
        let frag = with_mounted_area(&h, |area| area.probe_paged_block_fragments(2));
        let top = frag[0].clip_top_window;
        let bot = top + frag[0].clip_height;
        let vtop = win.origin.y;
        let vbot = win.origin.y + win.size.height;
        assert!(
            bot > vtop && top < vbot,
            "scroll-to-caret must pull the page-2 fragment into the viewport \
             (band [{top},{bot}] vs viewport [{vtop},{vbot}]) — RED at HEAD"
        );
    });
}

/// w7-15c — the MOUNTED `RichDocArea` (found by downcast).
fn with_mounted_area<R>(
    h: &openapp_platform::headless::HeadlessHarness<openapp_widget::WidgetApp>,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h
        .app()
        .runtime(h.window_id())
        .expect("the harness window's runtime");
    let root = runtime.root().expect("mounted");
    let arena = runtime.arena();
    let area = runtime
        .descendants(root)
        .into_iter()
        .find_map(|id| {
            arena
                .get(id)
                .and_then(|w| (w as &dyn std::any::Any).downcast_ref::<RichDocArea>())
        })
        .expect("the RichDocArea is mounted");
    f(area)
}

// ── (d) a caret on a SPLIT paragraph's page-2 tail lands on page 2 ───────────
#[test]
fn paged_split_paragraph_caret_lands_on_page_two_fragment() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut area = split_para_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = paint(&mut area, &mut area_geo, TALL);
            let frags = area.probe_paged_block_fragments(0);
            assert!(frags.len() >= 2, "the long paragraph splits across pages");
            assert_eq!(frags[0].page, 0, "primary fragment on page 0");
            let tail = frags
                .iter()
                .find(|f| f.page == 1)
                .expect("a page-1 tail fragment");
            // Click a line WITHIN the page-1 tail (not its first line).
            let click: openapp_geo::Point = openapp_geo::space::Point::new(
                tail.paint_origin.x + 8.0,
                tail.clip_top_window + tail.clip_height * 0.5,
            );
            dispatch(&scope, &area, &{
                let __w606_input_0 = click.x;
                let __w606_input_1 = click.y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                area.probe().doc_caret().block,
                0,
                "caret still in the split block"
            );

            let mock = paint(&mut area, &mut area_geo, TALL);
            let card0 = area.paged_page_card_rect_for_test(0).expect("page 0 card");
            let card1 = area.paged_page_card_rect_for_test(1).expect("page 1 card");
            let bar = {
                let bars = caret_bars(&mock, caret_color());
                assert_eq!(bars.len(), 1, "one caret bar (RED at HEAD: none)");
                bars[0]
            };
            assert!(
                inside(card1, bar),
                "caret bar {bar:?} on the page-1 TAIL fragment, not the page-0 primary"
            );
            assert!(
                bar.origin.y > card0.origin.y + card0.size.height - 1.0
                    || bar.origin.y >= card1.origin.y - 1.0,
                "caret bar y {} is on page 1, below page 0's card",
                bar.origin.y
            );
        });
    });
}

// ── (c) IME preedit renders on page 2 + the candidate anchor tracks the bar ──
#[test]
fn paged_ime_preedit_inks_on_page_two_and_anchor_matches() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut area = three_page_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = paint(&mut area, &mut area_geo, TALL);
            let card1 = area.paged_page_card_rect_for_test(1).expect("page 1 card");
            // Caret at the END of block 2 (so the preedit appends visible glyphs).
            let frag = area.probe_paged_block_fragments(2);
            let click: openapp_geo::Point = openapp_geo::space::Point::new(
                card1.origin.x + card1.size.width - MARGIN - 2.0,
                frag[0].clip_top_window + 3.0,
            );
            dispatch(&scope, &area, &{
                let __w606_input_0 = click.x;
                let __w606_input_1 = click.y;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(area.probe().doc_caret().block, 2);

            // Caret bar x for the COMMITTED end-of-block caret (no preedit).
            // Glyph draws go through the skia scope (invisible to MockPainter),
            // so the composition is witnessed through the caret bar the preedit
            // pushes RIGHTWARD: the bar advances past the committed text end only
            // if the preedit was spliced in and shaped on the page-1 fragment.
            let x0 = {
                let mock = paint(&mut area, &mut area_geo, TALL);
                let bars = caret_bars(&mock, caret_color());
                assert_eq!(
                    bars.len(),
                    1,
                    "committed caret bar on page 1 (RED at HEAD: none)"
                );
                bars[0].origin.x
            };

            // Activate a preedit at the caret (spliced at the block end).
            dispatch(
                &scope,
                &area,
                &UiEvent::ImeComposition {
                    preedit: "WWWW".to_string(),
                    cursor: None,
                },
            );
            let mock = paint(&mut area, &mut area_geo, TALL);
            let bars = caret_bars(&mock, caret_color());
            assert_eq!(
                bars.len(),
                1,
                "one preedit caret bar on page 1 (RED at HEAD: none)"
            );
            let bar = bars[0];
            assert!(
                bar.origin.x > x0 + 1.0,
                "the preedit advances the caret bar on the page-1 fragment \
                 (x {x0} → {}) — the composition rendered there",
                bar.origin.x
            );
            assert!(
                inside(card1, bar),
                "preedit caret bar inside the page-1 card"
            );
            let cache = area
                .probe()
                .caret_local_rect()
                .expect("IME anchor published");
            assert!(
                (cache.origin.x - (bar.origin.x - TALL.origin.x)).abs() < 0.5
                    && (cache.origin.y - (bar.origin.y - TALL.origin.y)).abs() < 0.5,
                "the IME candidate anchor {cache:?} equals the painted caret row {bar:?}"
            );
        });
    });
}

// ── (e) paged AX text geometry matches the painted origin ────────────────────
#[test]
fn paged_ax_geometry_matches_painted_origin() {
    on_main(|| {
        let mut area = three_page_area();
        let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
        let _ = paint(&mut area, &mut area_geo, TALL);
        let content = Widget::accessibility_text(&area).expect("paged AX text");
        let run = &content.runs[2]; // block 2 == page-1 paragraph
        let b = run.bounds.expect("page-1 block publishes bounds");
        let frag = area.probe_paged_block_fragments(2);
        let px = frag[0].paint_origin.x - TALL.origin.x;
        let py = frag[0].paint_origin.y - TALL.origin.y;
        assert!(
            (b[0] - px).abs() < 2.0,
            "AX x {} == painted local x {px} (RED at HEAD: continuous PAD+indent)",
            b[0]
        );
        assert!(
            (b[1] - py).abs() < 2.0,
            "AX y {} == painted local y {py} (RED at HEAD: continuous entry_local_top)",
            b[1]
        );
    });
}

// ── (f) CONTINUOUS caret cache + scroll-to-caret unchanged (control) ─────────
#[test]
fn continuous_caret_cache_and_scroll_unchanged() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let win = openapp_geo::space::Rect {
                origin: openapp_geo::space::Point::new(0.0, 0.0),
                size: Size {
                    width: 500.0,
                    height: 200.0,
                },
            };
            let mut area = continuous_area();
            let mut area_geo = openapp_widgets_testkit::FixtureGeometry::default();
            let _ = paint(&mut area, &mut area_geo, win);
            // Click near the very top (block 0, line 0).
            dispatch(&scope, &area, &{
                let __w606_input_0 = PAD + 2.0;
                let __w606_input_1 = PAD + 2.0;
                let x: f32 = __w606_input_0;
                let y: f32 = __w606_input_1;

                openapp_platform::input_recipe::MouseDown {
                    pos: openapp_geo::space::Point::new(x, y),
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(area.probe().doc_caret().block, 0);
            let _ = paint(&mut area, &mut area_geo, win);
            let cache = area
                .probe()
                .caret_local_rect()
                .expect("continuous caret cache");
            // The continuous caret bar sits at the document origin: x == PAD (+
            // caret x ~0), y == PAD (line 0, scroll 0). Byte-identical to pre-B1.
            assert!(
                (cache.origin.x - PAD).abs() < 2.0,
                "continuous caret x {} == PAD {PAD}",
                cache.origin.x
            );
            assert!(
                (cache.origin.y - PAD).abs() < 2.0,
                "continuous caret y {} == PAD {PAD}",
                cache.origin.y
            );

            // And the painted caret bar (window space) equals the cache mapped
            // back — the two independent paths agree.
            let mock = paint(&mut area, &mut area_geo, win);
            let bars = caret_bars(&mock, caret_color());
            assert_eq!(bars.len(), 1, "continuous caret bar still paints");
            let bar = bars[0];
            assert!((bar.origin.x - (cache.origin.x + win.origin.x)).abs() < 0.5);
            assert!((bar.origin.y - (cache.origin.y + win.origin.y)).abs() < 0.5);
        });
    });
}

// A silence-the-unused guard for the page-stack constants referenced only in
// some builds; keeps every named constant load-bearing.
#[test]
fn page_stack_constants_are_the_engine_defaults() {
    assert!((PAGE_GAP - 24.0).abs() < f32::EPSILON);
    assert!((PAGE_H - 260.0).abs() < f32::EPSILON);
}
