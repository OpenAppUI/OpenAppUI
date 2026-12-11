//! **G86 — RichDocArea table OUTER-border resize witnesses.**
//!
//! `docs/GAPS.md` G86. Three of a table's four outer borders misbehaved: the
//! LEFT and TOP outer edges armed nothing (`table_edge_near` knew only column
//! RIGHT edges and row BOTTOM edges), and the RIGHT outer edge armed a cursor
//! but its drag ZERO-SUMMED with the left neighbour (the pair-sum `resize_col`)
//! so the table's right edge never moved. This card:
//!
//!   1. NAMES the two missing outer edges ([`DocTableEdge::ColOuterLeading`] /
//!      [`DocTableEdge::RowOuterTop`]) and arms bands on the grid's left/top;
//!   2. gives the table an explicit width + `x_offset` (the model/layout leg,
//!      pinned by `openapp-text`'s `g86_table_explicit_width`);
//!   3. makes the OUTER drags do the ORIGINAL's thing — the RIGHT edge widens
//!      the table (only the last column grows), the LEFT edge resizes column 0
//!      and moves `x_offset` so the right edge stays PINNED, the TOP edge grows
//!      row 0 (inverted delta). The INTERIOR families are byte-identical.
//!
//! # Band-aid immunity (AP#15)
//!
//! Real composed reads: the painted block band from `block_rects` (now the
//! table's OWN span, mode-agnostic), the model's per-column px / `width()` /
//! `x_offset()`, and the E2 hover reporter's published `table_edge`
//! classification (validated BEFORE every drag press). The widen/left/top
//! witnesses assert RELATIONSHIPS (the right edge moved by the delta; only the
//! last column grew; the right edge stayed pinned) — never a baked coordinate.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `ColOuterLeading`/`RowOuterTop` bands in `table_edge_near` re-REDs
//! the arming matrix; reverting the OUTER arms in `apply_table_edge_drag_step`
//! re-REDs the widen / left-pinned / top-grow witnesses (the right edge stops
//! moving, `x_offset` stays 0, row 0 stops growing); reverting the table-aware
//! `block_rects` span re-REDs every band-width assertion (the band snaps back
//! to the full wrap).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use std::any::Any;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::{DocCaret, PageSetup, RichDocModel};

// CARD A9 (land-rebase) — `RichDocArea::font_size` is now the `Styled`
// trait builder, so the trait must be in scope at the call site.
use openapp_widget::Styled as _;

use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, DocHoverReporter, DocTableEdge, RichDocArea};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

const WIN: Size = Size {
    width: 700.0,
    height: 640.0,
};

/// Seed paragraph 0, table 1, trailing paragraph 2 (the `insert_table_block`
/// -at-start shape shared with the E2 seam suites).
const TABLE_BLOCK: usize = 1;

fn compact_setup() -> PageSetup {
    (PageSetup::default())
        .with_column_rule(None)
        .with_columns(Default::default())
        .with_page_width(420.0)
        .with_page_height(300.0)
        .with_margin_top(20.0)
        .with_margin_right(20.0)
        .with_margin_bottom(20.0)
        .with_margin_left(20.0)
        .with_column_count(1)
        .with_column_gap(24.0)
}

fn table_model(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    assert!(m.set_page_setup(compact_setup()));
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(
    paged: bool,
    model: openapp_text::SharedRichDocModel,
    reporter: DocHoverReporter,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let mut area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .with_hover_reporter(reporter.clone());
        if paged {
            area = area.paged(true);
        }
        WidgetApp::root(area)
    });
    let mut h = {
        let __w606_mount_app = app;
        let __w606_mount_size = WIN;
        openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
            .unpainted()
            .install(__w606_mount_app)
    };
    {
        let __w606_frame_count: u64 = 3;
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

/// The table block's placed fragment rect (window coords, root at window
/// origin) — G86: now the table's OWN span, not the full column width.
fn table_band(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Rect {
    let id = with_area(h, root, |a| {
        a.model_rc_for_test().borrow().block(TABLE_BLOCK).id()
    });
    let rects = with_area(h, root, |a| a.handle().block_rects(id));
    assert_eq!(rects.len(), 1, "the table places one fragment ({rects:?})");
    // Root fixture has zero scroll and no transform; content coordinates are
    // the independent native input oracle under this verified placement.
    let owner = h.widget_bounds(root).expect("native editor allocation");
    assert_eq!((owner.origin.x, owner.origin.y), (0.0, 0.0));
    let band = rects[0].rect;
    Rect::new(
        band.origin.x,
        band.origin.y,
        band.size.width,
        band.size.height,
    )
}

/// The model's per-column px (after an explicit-width write these read back the
/// px; for an auto-fill table they are the weights).
fn cols_px(model: &openapp_text::SharedRichDocModel) -> Vec<f32> {
    let m = model.borrow();
    let t = m.block(TABLE_BLOCK).as_table().expect("a table at block 1");
    (0..t.cols()).map(|c| t.col_width(c)).collect()
}

fn table_x_offset(model: &openapp_text::SharedRichDocModel) -> f32 {
    model
        .borrow()
        .block(TABLE_BLOCK)
        .as_table()
        .expect("table")
        .x_offset()
}

fn row_min(model: &openapp_text::SharedRichDocModel, row: u32) -> f32 {
    model
        .borrow()
        .block(TABLE_BLOCK)
        .as_table()
        .expect("table")
        .row_min_height(row)
}

/// A press → move → release drag, validating the grab classification first.
fn drag_edge(
    h: &mut HeadlessHarness<WidgetApp>,
    reporter: &DocHoverReporter,
    grab: Point,
    want: DocTableEdge,
    to: Point,
) {
    {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = grab;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        SignalRuntime::flush();
    };
    assert_eq!(
        reporter.target().and_then(|t| t.table_edge),
        Some(want),
        "the grab point {grab:?} classifies {want:?}"
    );
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = grab;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick()
        };
    };
    let mid = openapp_geo::space::Point::new((grab.x + to.x) / 2.0, (grab.y + to.y) / 2.0);
    {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = mid;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        SignalRuntime::flush();
    };
    {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = to;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        SignalRuntime::flush();
    };
    {
        let __w606_input_0 = &mut *(h);
        let __w606_input_1 = to;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
    };
}

/// Classification at a window point through the E2 hover reporter.
fn edge_at(
    h: &mut HeadlessHarness<WidgetApp>,
    reporter: &DocHoverReporter,
    pos: Point,
) -> Option<DocTableEdge> {
    {
        let __w606_input_0 = &mut *h;
        let __w606_input_1 = pos;
        let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
        let pos: Point = __w606_input_1;

        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick()
        };
        SignalRuntime::flush();
    };
    reporter.target().and_then(|t| t.table_edge)
}

// ══════════════════════════════════════════════════════════════════════════
// 1 — the LEFT and TOP outer edges ARM (the whole named matrix), both modes.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn every_outer_and_interior_boundary_is_named() {
    on_main(|| {
        for paged in [false, true] {
            let reporter = DocHoverReporter::new();
            let (mut h, root) = harness(paged, table_model(3, 3), reporter.clone());
            let band = table_band(&h, root);
            let y_mid = band.origin.y + band.size.height * 0.15; // inside row 0
            let x_mid = band.origin.x + band.size.width * 0.15; // inside col 0
            let col_w = band.size.width / 3.0;

            // Verticals: LEFT outer, two interior, RIGHT outer.
            assert_eq!(
                edge_at(&mut h, &reporter, Point::new(band.origin.x, y_mid)),
                Some(DocTableEdge::ColOuterLeading),
                "paged={paged}: the LEFT outer edge arms (G86 — was nothing)"
            );
            assert_eq!(
                edge_at(&mut h, &reporter, Point::new(band.origin.x + col_w, y_mid)),
                Some(DocTableEdge::Col { index: 0 }),
                "paged={paged}: the first interior vertical"
            );
            assert_eq!(
                edge_at(
                    &mut h,
                    &reporter,
                    Point::new(band.origin.x + 2.0 * col_w, y_mid)
                ),
                Some(DocTableEdge::Col { index: 1 }),
                "paged={paged}: the second interior vertical"
            );
            assert_eq!(
                edge_at(
                    &mut h,
                    &reporter,
                    Point::new(band.origin.x + band.size.width, y_mid)
                ),
                Some(DocTableEdge::Col { index: 2 }),
                "paged={paged}: the RIGHT outer edge still names the last column"
            );

            // Horizontals: TOP outer + the bottom outer (last row's bottom).
            assert_eq!(
                edge_at(&mut h, &reporter, Point::new(x_mid, band.origin.y + 1.0)),
                Some(DocTableEdge::RowOuterTop),
                "paged={paged}: the TOP outer edge arms (G86 — was nothing)"
            );
            assert_eq!(
                edge_at(
                    &mut h,
                    &reporter,
                    Point::new(x_mid, band.origin.y + band.size.height)
                ),
                Some(DocTableEdge::Row { index: 2 }),
                "paged={paged}: the BOTTOM outer edge still names the last row"
            );
        }
    });
}

// ══════════════════════════════════════════════════════════════════════════
// 2 — the RIGHT outer drag WIDENS the table; only the last column grows.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn right_outer_drag_widens_the_table_and_only_the_last_column_grows() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = table_model(2, 3);
        // Start NARROWER than the wrap so there is room to widen (three 80px
        // columns, left-aligned) — the explicit-width setup the model op writes.
        assert!(model
            .borrow_mut()
            .set_table_columns_px(TABLE_BLOCK, &[80.0, 80.0, 80.0], 0.0));
        let (mut h, root) = harness(false, model.clone(), reporter.clone());

        let before = table_band(&h, root);
        let right_before = before.origin.x + before.size.width;
        assert!(
            (before.size.width - 240.0).abs() < 1.0,
            "the narrowed table spans its own 240px, got {}",
            before.size.width
        );

        let grab = openapp_geo::space::Point::new(
            right_before,
            before.origin.y + before.size.height * 0.5,
        );
        drag_edge(
            &mut h,
            &reporter,
            grab,
            DocTableEdge::Col { index: 2 },
            openapp_geo::space::Point::new(grab.x + 80.0, grab.y),
        );

        let after = table_band(&h, root);
        let right_after = after.origin.x + after.size.width;
        assert!(
            (after.size.width - (before.size.width + 80.0)).abs() < 2.0,
            "the table WIDENS by the drag delta ({} → {})",
            before.size.width,
            after.size.width
        );
        assert!(
            (right_after - (right_before + 80.0)).abs() < 2.0,
            "the table's RIGHT edge moves by the delta ({right_before} → {right_after})"
        );
        assert!(
            (after.origin.x - before.origin.x).abs() < 1.0,
            "the LEFT edge stays put on a right-outer drag"
        );

        let cols = cols_px(&model);
        assert!(
            (cols[0] - 80.0).abs() < 1.0 && (cols[1] - 80.0).abs() < 1.0,
            "the other columns are UNCHANGED — only the last grows ({cols:?})"
        );
        assert!(
            (cols[2] - 160.0).abs() < 2.0,
            "the LAST column absorbs the whole delta (80 → 160), got {}",
            cols[2]
        );

        // The whole drag is ONE undo step, restoring the pre-drag width.
        let handle = with_area(&h, root, |a| a.handle());
        assert!(handle.undo(), "the drag left one undo step");
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert!(
            (cols_px(&model)[2] - 80.0).abs() < 1.0,
            "one undo restores the pre-drag last column"
        );
        assert!(!handle.undo(), "no second entry — the drag was ONE step");
    });
}

/// Its opposite: dragging the right outer edge LEFT NARROWS the table (the
/// consumer's measured direction) — the right edge moves in by the delta.
#[test]
fn right_outer_drag_left_narrows_the_table() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = table_model(2, 3);
        let (mut h, root) = harness(false, model.clone(), reporter.clone());

        let before = table_band(&h, root);
        let right_before = before.origin.x + before.size.width;
        let grab = openapp_geo::space::Point::new(
            right_before,
            before.origin.y + before.size.height * 0.5,
        );
        drag_edge(
            &mut h,
            &reporter,
            grab,
            DocTableEdge::Col { index: 2 },
            openapp_geo::space::Point::new(grab.x - 120.0, grab.y),
        );

        let after = table_band(&h, root);
        assert!(
            after.size.width < before.size.width - 60.0,
            "dragging the right outer edge LEFT narrows the table ({} → {})",
            before.size.width,
            after.size.width
        );
    });
}

// ══════════════════════════════════════════════════════════════════════════
// 3 — the LEFT outer drag resizes col 0 + moves x_offset; RIGHT edge PINNED.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn left_outer_drag_moves_col0_and_offset_with_the_right_edge_pinned() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = table_model(2, 3);
        let (mut h, root) = harness(false, model.clone(), reporter.clone());

        let before = table_band(&h, root);
        let right_before = before.origin.x + before.size.width;
        assert_eq!(table_x_offset(&model), 0.0, "starts left-aligned");

        // Drag the LEFT outer edge to the RIGHT: col 0 shrinks, the left edge
        // follows the pointer, the right edge stays pinned.
        let grab = openapp_geo::space::Point::new(
            before.origin.x,
            before.origin.y + before.size.height * 0.5,
        );
        drag_edge(
            &mut h,
            &reporter,
            grab,
            DocTableEdge::ColOuterLeading,
            openapp_geo::space::Point::new(grab.x + 60.0, grab.y),
        );

        let after = table_band(&h, root);
        let right_after = after.origin.x + after.size.width;
        assert!(
            (right_after - right_before).abs() < 2.0,
            "the RIGHT edge stays PINNED ({right_before} → {right_after})"
        );
        assert!(
            after.origin.x > before.origin.x + 40.0,
            "the LEFT edge follows the pointer right ({} → {})",
            before.origin.x,
            after.origin.x
        );
        assert!(
            table_x_offset(&model) > 40.0,
            "the table's x_offset moved right, got {}",
            table_x_offset(&model)
        );
        let cols = cols_px(&model);
        assert!(
            cols[0] < cols[1] - 40.0,
            "column 0 shrank while its neighbour did not ({cols:?})"
        );

        // ONE undo step restores the original geometry.
        let handle = with_area(&h, root, |a| a.handle());
        assert!(handle.undo(), "the drag left one undo step");
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(
            table_x_offset(&model),
            0.0,
            "one undo restores the pre-drag offset"
        );
        assert!(!handle.undo(), "the drag was ONE step");
    });
}

// ══════════════════════════════════════════════════════════════════════════
// 4 — the TOP outer drag grows row 0 (inverted delta); the table gets taller.
// ══════════════════════════════════════════════════════════════════════════

#[test]
fn top_outer_drag_grows_row_zero() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = table_model(3, 2);
        let (mut h, root) = harness(false, model.clone(), reporter.clone());

        let before = table_band(&h, root);
        assert_eq!(row_min(&model, 0), 0.0, "row 0 starts content-sized");

        // Grab the TOP outer edge and drag UP: the table's top is placed by
        // flow (fixed), so row 0 grows DOWNWARD (inverted delta) — the table
        // gets taller.
        let grab = openapp_geo::space::Point::new(
            before.origin.x + before.size.width * 0.25,
            before.origin.y + 1.0,
        );
        drag_edge(
            &mut h,
            &reporter,
            grab,
            DocTableEdge::RowOuterTop,
            openapp_geo::space::Point::new(grab.x, grab.y - 40.0),
        );

        let after = table_band(&h, root);
        assert!(
            after.size.height > before.size.height + 30.0,
            "the top-outer drag grows the table taller ({} → {})",
            before.size.height,
            after.size.height
        );
        assert!(
            row_min(&model, 0) > 30.0,
            "…via ROW 0's minimum height, got {}",
            row_min(&model, 0)
        );
        assert_eq!(
            row_min(&model, 1),
            0.0,
            "only row 0 grew — the other rows are untouched"
        );

        let handle = with_area(&h, root, |a| a.handle());
        assert!(handle.undo(), "the drag left one undo step");
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(row_min(&model, 0), 0.0, "one undo restores row 0");
        assert!(!handle.undo(), "the drag was ONE step");
    });
}
