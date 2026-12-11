//! ══════════════════════════════════════════════════════════════════════════
//! Card C4 (GAPS G85) — a whole table can be SELECTED as one atomic unit.
//! ══════════════════════════════════════════════════════════════════════════
//!
//! Mirror of the CoWriterOA acceptance `a_table_can_be_selected_as_one_block`
//! (`tests/table_and_cursor_gaps_shipgate.rs`). Every OTHER atomic block —
//! rule / image / break / equation — selects on click and wears the block
//! outline the paint walk draws for `selected_atomic()`. A table could not:
//! the `MouseDown` table arm routed EVERY press either into a cell edit (the
//! clamping cell hit-test) or, below the grid, through to the document caret
//! (K2/G54). `selected_block.set(Some(..))` was reachable at exactly one site,
//! inside an `else if` a table can never enter.
//!
//! This card adds a TABLE-CHROME class — the grid's TOP outer border strip and
//! the horizontal slack beside the grid — that reaches the whole-block select
//! arm, WITHOUT disturbing cell entry (interior clicks), the below-grid caret
//! fall-through (K2/G54), or the G37 border-resize arm (which is checked first,
//! so a resize edge still beats the select). The handle gains the WRITE mirror
//! of G39(a)'s read-only `selected_block()` — `select_block(idx) -> bool` — so
//! an app's `.drag_policy` (G39(b)) policy has somewhere to seat a selection.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observables are the widget's REAL reads after REAL dispatched presses: the
//! validated `selected_block_for_test()` (== the paint's `selected_atomic`),
//! the GR3 `editing_cell` SSOT (cell entry did / did not happen), the document
//! `caret_for_test().block`, the E2 `DocHoverReporter` classification (the
//! border-resize arm's own SSOT), and the handle's reactive
//! `selected_block_signal()` observed through a live `effect`. No assertion
//! reads an implementation echo.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `table_chrome_select` guard in the `MouseDown` table arm
//! re-REDs `top_border_strip_selects_the_whole_table` +
//! `left_slack_beside_the_grid_selects_the_whole_table` (the press falls back
//! to cell entry / the document caret); reverting the handle `select_block`
//! write mirror re-REDs `handle_select_block_round_trips_and_repaints`.
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widgets_testkit::EditorProbeExt as _;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_text::{DocCaret, RichDocModel};

// CARD A9 (land-rebase) — `RichDocArea::font_size` is now the `Styled`
// trait builder, so the trait must be in scope at the call site.
use openapp_widget::Styled as _;

use openapp_widget::WidgetApp;
use openapp_widgets::{rich_doc_area_shared, DocHoverReporter, DocTableEdge, RichDocArea};

use common::on_main;
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

/// The stock table grid-line width: the doc layout index's input default
/// (hunt U5-19 — no public `TABLE_BORDER` constant).
fn table_rule() -> f32 {
    openapp_text::DocLayoutIndex::new().table_rule_width()
}

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

/// `RichDocModel::new` seeds paragraph 0; `insert_table_block` splices the
/// table (block 1) plus a trailing paragraph (block 2).
const TABLE_BLOCK: usize = 1;
const AFTER_TABLE: usize = 2;

fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(model: openapp_text::SharedRichDocModel) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new_once(move || {
        WidgetApp::root(rich_doc_area_shared(model.clone()).font_size(16.0))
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

/// Owner ruling #1 (A6-15): a claim-only chrome layer as a NAMED type —
/// `begin` claims every press it is offered while the shared flag is set.
/// w7-21b: a `DocChromeLayer` through `chrome_layer`. Its
/// rect is every fragment's band grown by a TEST-side reach — the presses here
/// include the table's G37 border slop, a few px outside the band; the reach
/// is this test's rect, not a notion of the layer API.
struct ClaimWhen(Rc<Cell<bool>>);
type LocalRect = openapp_geo::space::Rect<openapp_geo::space::Local>;
impl openapp_widgets::DocChromeLayer for ClaimWhen {
    fn z(&self) -> openapp_widgets::ChromeZ {
        openapp_widgets::ChromeZ::Overlay
    }
    fn rect(&self, ctx: &openapp_widgets::ChromeAnchor) -> Option<LocalRect> {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return None;
        };
        let r = ctx.rect;
        Some(LocalRect::new(
            r.origin.x - 24.0,
            r.origin.y - 24.0,
            r.size.width + 48.0,
            r.size.height + 48.0,
        ))
    }
    fn paint(
        &self,
        _painter: &mut openapp_paint::LocalPaintScope<'_>,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) {
    }
    fn begin(
        &self,
        _req: &openapp_widgets::DocDragRequest,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_) = _ctx else {
            return false;
        };
        self.0.get()
    }
}

fn harness_with_policy(
    model: openapp_text::SharedRichDocModel,
    reporter: DocHoverReporter,
    claim_all: Rc<Cell<bool>>,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new_once(move || {
        let claim = Rc::clone(&claim_all);
        WidgetApp::root(
            rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .with_hover_reporter(reporter.clone())
                .chrome_layer(ClaimWhen(claim)),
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

fn cell_rect(h: &HeadlessHarness<WidgetApp>, root: WidgetId, r: u32, c: u32) -> Rect {
    let local = with_area(h, root, |a| a.table_cell_rect_for_test(TABLE_BLOCK, r, c))
        .expect("table cell rect published");
    let owner = h.widget_bounds(root).expect("native editor allocation");
    Rect::new(
        owner.origin.x + local.origin.x,
        owner.origin.y + local.origin.y,
        local.size.width,
        local.size.height,
    )
}

fn selected(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Option<usize> {
    with_area(h, root, |a| a.selected_block_for_test())
}

fn editing_cell(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Option<CellAddr> {
    with_area(h, root, |a| a.editing_cell_for_test().peek())
}

fn caret_block(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> usize {
    with_area(h, root, |a| a.probe().doc_caret().block)
}

/// The grid's outer geometry from the published cell rects (window space, root
/// at scroll 0). The outer border sits one `TABLE_BORDER` outside cell (0,0).
struct Grid {
    left: f32,
    top: f32,
    /// x-centre of the first column.
    col0_cx: f32,
    /// y-centre of the first row.
    row0_cy: f32,
}

fn grid_of(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Grid {
    let c00 = cell_rect(h, root, 0, 0);
    Grid {
        left: c00.origin.x - table_rule(),
        top: c00.origin.y - table_rule(),
        col0_cx: c00.origin.x + c00.size.width * 0.5,
        row0_cy: c00.origin.y + c00.size.height * 0.5,
    }
}

// ──────────────────────────────────────────────────────────────────────────
// Chrome targets SELECT the whole table.
// ──────────────────────────────────────────────────────────────────────────

/// **C4→C5 supersession.** Pre-G86 the grid's TOP outer border strip armed
/// nothing, so a press there fell through to the whole-table select. G86 (C5)
/// gave that strip a resize band (dragging it grows row 0), and the MouseDown
/// order runs the border-resize arm BEFORE the chrome select — the same
/// resize-beats-select precedence `border_resize_beats_whole_table_select`
/// pins for the bottom edge. So a bare press on the top strip now arms a
/// resize (inert without a move) rather than selecting; the whole-table select
/// lives on in the horizontal slack (the two slack tests below). Pins that the
/// top strip is no longer a select target — the positive resize proof is
/// `rda_g86_table_outer_borders::top_outer_drag_grows_row_zero`.
#[test]
fn top_border_strip_arms_a_resize_not_a_select_after_g86() {
    on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);
        let g = grid_of(&h, root);

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(g.col0_cx, g.top);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
        };

        assert_eq!(
            selected(&h, root),
            None,
            "the top strip now arms a G86 resize edge — a bare press does NOT select"
        );
        assert_eq!(
            editing_cell(&h, root),
            None,
            "…and does NOT open a cell edit either (an inert armed resize)"
        );
    });
}

/// **RED.** The horizontal slack beside the grid (the left outer margin, which
/// the cell hit-test resolves to NO cell) also selects the whole table rather
/// than dropping the document caret into the block after it.
///
/// G86 (C5) gave the grid's LEFT OUTER edge an `EDGE_SLOP` resize band; per
/// G86's own note the select target "sits beside" it — so this click is BEYOND
/// the band, in the slack proper, where the whole-table select still lives
/// (`g.left - 3` would now land inside the resize band and arm a left-outer
/// drag).
#[test]
fn left_slack_beside_the_grid_selects_the_whole_table() {
    on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);
        let g = grid_of(&h, root);

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(g.left - 6.0, g.row0_cy);
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
        };

        assert_eq!(
            selected(&h, root),
            Some(TABLE_BLOCK),
            "a press in the slack left of the grid selects the whole table"
        );
        assert_eq!(
            editing_cell(&h, root),
            None,
            "the slack press did NOT open a cell edit"
        );
    });
}

/// **RED — the consumer's exhaustive-negative twin, as a POSITIVE matrix.** The
/// chrome targets select under every non-range modifier (⇧ stays with the
/// text-selection story and is excluded, matching the widget's other atomic
/// arms). Pins the fix as a fact rather than an anecdote.
///
/// Probed at the LEFT slack beside the grid (the chrome target G86 leaves for
/// select — the top strip is now a resize band, see
/// `top_border_strip_arms_a_resize_not_a_select_after_g86`).
#[test]
fn chrome_targets_select_under_every_plain_modifier() {
    on_main(|| {
        for m in [
            Modifiers::default(),
            Modifiers::NONE.with_cmd(true),
            Modifiers::NONE.with_alt(true),
        ] {
            let model = model_with_table(2, 2);
            let (mut h, root) = harness(model);
            let g = grid_of(&h, root);
            let p = openapp_geo::space::Point::new(g.left - 6.0, g.row0_cy);
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: m,
                        click_count: 1,
                    }
                    .build(),
                );
                h.tick()
            };
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: m,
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
            assert_eq!(
                selected(&h, root),
                Some(TABLE_BLOCK),
                "the slack press selects the table under modifiers {m:?}"
            );
        }
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Guards — the fix must not disturb the surrounding classes.
// ──────────────────────────────────────────────────────────────────────────

/// **Guard (positive).** An interior cell click STILL begins a TEXT-mode cell
/// edit — the chrome class did not swallow the grid interior.
#[test]
fn an_interior_cell_click_still_enters_edit() {
    on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);
        let c = cell_rect(&h, root, 0, 0);

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(
                c.origin.x + c.size.width * 0.5,
                c.origin.y + c.size.height * 0.5,
            );
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
        };

        assert!(
            editing_cell(&h, root).is_some(),
            "an interior cell click still enters a cell edit"
        );
        assert_eq!(
            selected(&h, root),
            None,
            "an interior cell click does NOT select the whole table"
        );
    });
}

/// **Guard (K2/G54).** A click clearly BELOW the grid still lands the document
/// caret in the block after the table — never a whole-table select, never a
/// cell edit.
#[test]
fn a_click_below_the_grid_still_lands_after_the_table() {
    on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);
        let c10 = cell_rect(&h, root, 1, 0);
        let below = openapp_geo::space::Point::new(
            c10.origin.x + c10.size.width * 0.5,
            c10.origin.y + c10.size.height + table_rule() + 40.0,
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = below;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
        };

        assert_eq!(
            selected(&h, root),
            None,
            "a click below the grid does NOT select the table (K2/G54)"
        );
        assert_eq!(
            editing_cell(&h, root),
            None,
            "a click below the grid opens no cell edit"
        );
        assert_eq!(
            caret_block(&h, root),
            AFTER_TABLE,
            "a click below the grid lands the caret after the table"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Press order.
// ──────────────────────────────────────────────────────────────────────────

/// **Press order — border-resize BEATS whole-table select.** A press within
/// `EDGE_SLOP` of the bottom outer edge (a boundary the E2 reporter classifies
/// `Row {{ last }}`) arms the G37 border-resize drag and a drag GROWS the last
/// row; it does NOT select the table. Border-resize is checked before the
/// block-selection story, so the resize edge is never stolen by the new chrome
/// class.
#[test]
fn border_resize_beats_whole_table_select() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = model_with_table(2, 2);
        let app = WidgetApp::new_once({
            let model = model.clone();
            let reporter = reporter.clone();
            move || {
                WidgetApp::root(
                    rich_doc_area_shared(model.clone())
                        .font_size(16.0)
                        .with_hover_reporter(reporter.clone()),
                )
            }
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

        let c10 = cell_rect(&h, root, 1, 0);
        let x = c10.origin.x + c10.size.width * 0.25;
        // The bottom outer edge sits one TABLE_BORDER below the last row's
        // content bottom; scan the slop band for the point the reporter agrees
        // classifies the last row's boundary (never a hard-coded y).
        let bottom = c10.origin.y + c10.size.height;
        let mut edge = None;
        for dy in [1.0f32, 2.0, 0.0, 3.0, -1.0, 4.0] {
            let p = openapp_geo::space::Point::new(x, bottom + dy);
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: p,
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
            SignalRuntime::flush();
            if reporter.target().and_then(|t| t.table_edge) == Some(DocTableEdge::Row { index: 1 })
            {
                edge = Some(p);
                break;
            }
        }
        let edge = edge.expect("the bottom outer edge classifies Row{1} within the slop band");

        let id = with_area(&h, root, |a| {
            a.model_rc_for_test().borrow().block(TABLE_BLOCK).id()
        });
        let h_before = with_area(&h, root, |a| a.handle().block_rects(id))[0]
            .rect
            .size
            .height;

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = edge;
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
        for dy in [20.0f32, 40.0] {
            {
                let _ = h.dispatch_event(
                    &openapp_platform::input_recipe::MouseMove {
                        pos: openapp_geo::space::Point::new(edge.x, edge.y + dy),
                        modifiers: Modifiers::default(),
                    }
                    .build(),
                );
                h.tick()
            };
        }
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(edge.x, edge.y + 40.0);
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

        assert_eq!(
            selected(&h, root),
            None,
            "a press on the bottom outer edge armed a resize, NOT a whole-table select"
        );
        let h_after = with_area(&h, root, |a| a.handle().block_rects(id))[0]
            .rect
            .size
            .height;
        assert!(
            h_after > h_before + 1.0,
            "the border-resize drag grew the table ({h_before} -> {h_after})"
        );
    });
}

/// **Press order — a MOVE policy BEATS cell entry.** With an `.drag_policy`
/// (G39(b)) policy that claims the press, a press on a cell is consumed by the
/// policy and does NOT enter a cell edit — the seam an app uses to move an
/// already-selected block instead of editing it.
#[test]
fn a_drag_policy_beats_cell_entry() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let claim = Rc::new(Cell::new(true));
        let model = model_with_table(2, 2);
        let (mut h, root) = harness_with_policy(model, reporter, Rc::clone(&claim));
        let c = cell_rect(&h, root, 0, 0);
        let centre = openapp_geo::space::Point::new(
            c.origin.x + c.size.width * 0.5,
            c.origin.y + c.size.height * 0.5,
        );

        // Policy claims → cell entry is skipped.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = centre;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
        };
        assert_eq!(
            editing_cell(&h, root),
            None,
            "the drag policy claimed the press before cell entry"
        );

        // Policy declines → cell entry resumes (the built-in is intact).
        claim.set(false);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = centre;
            let h: &mut HeadlessHarness<WidgetApp> = __w606_input_0;
            let pos: Point = __w606_input_1;

            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
            {
                let __w606_input_0 = &mut *(h);
                let __w606_input_1 = pos;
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
        };
        assert!(
            editing_cell(&h, root).is_some(),
            "with the policy declining, the interior press enters a cell edit"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Handle WRITE mirror — select_block(idx) -> bool.
// ──────────────────────────────────────────────────────────────────────────

/// **RED — the write mirror of G39(a).** `RichDocAreaHandle::select_block`
/// seats a whole-block selection an app can drive from an `.drag_policy` policy:
/// it round-trips through the reactive `selected_block_signal()` (a live effect
/// observes the change) and repaints; a non-atomic (paragraph) index and an
/// out-of-range index are rejected (`false`, selection untouched).
#[test]
fn handle_select_block_round_trips_and_repaints() {
    on_main(|| {
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model);
        let handle = with_area(&h, root, |a| a.handle());
        let sig = handle.selected_block_signal();

        let seen: Rc<RefCell<Vec<Option<usize>>>> = Rc::default();
        let (seen_c, sig_c) = (Rc::clone(&seen), sig.clone());
        let _sub = guarded_effect(move || {
            seen_c.borrow_mut().push(sig_c.get());
        });
        SignalRuntime::flush();
        assert_eq!(seen.borrow().last(), Some(&None), "initially None");

        let before = h.framebuffer_rgba();
        assert!(
            handle.select_block(handle.block_id_for_test(TABLE_BLOCK)),
            "select_block(table) succeeds — a table is atomic"
        );
        SignalRuntime::flush();
        assert_eq!(
            sig.get(),
            Some(TABLE_BLOCK),
            "the reactive signal reports the seated table selection"
        );
        assert_eq!(
            seen.borrow().last(),
            Some(&Some(TABLE_BLOCK)),
            "the live effect observed the selection round-trip"
        );
        assert_eq!(
            with_area(&h, root, |a| a.selected_block_for_test()),
            Some(TABLE_BLOCK),
            "the widget's validated read agrees with the handle write"
        );
        let _ = h.tick();
        let damage = h
            .app()
            .runtime(WindowId::MAIN)
            .expect("MAIN runtime")
            .last_damage_rects_for_test();
        assert!(
            damage
                .iter()
                .any(|rect| rect.size.width >= WIN.width - 2.0
                    && rect.size.height >= WIN.height - 2.0),
            "the handle write must repaint the widget's complete allocation: {damage:?}"
        );
        assert_ne!(
            before,
            h.framebuffer_rgba(),
            "the actual table-selection outline must reach the framebuffer"
        );

        // A paragraph index is rejected (a text block is not selected as a unit).
        assert!(
            !handle.select_block(handle.block_id_for_test(AFTER_TABLE)),
            "select_block(paragraph) is rejected"
        );
        assert_eq!(
            handle.selected_block(),
            Some(TABLE_BLOCK),
            "a rejected write leaves the prior selection untouched"
        );

        // An out-of-range index is rejected.
        assert!(
            !handle.select_block(handle.block_id_for_test(9999)),
            "select_block(out-of-range) is rejected"
        );
        assert_eq!(
            handle.selected_block(),
            Some(TABLE_BLOCK),
            "the out-of-range write left the selection untouched"
        );
    });
}

// Consumer G85 reports a six-pixel margin miss in paged mode. This uses the
// native public fragment/cell geometry and real input, with no hit-test echo.
#[test]
fn paged_table_slack_selects_the_original_block_without_stealing_cell_or_below_grid_input() {
    on_main(|| {
        let model = model_with_table(2, 2);
        let table = model.borrow_untracked().block(TABLE_BLOCK).id();
        assert!(model.borrow_mut().set_page_setup(
            openapp_text::PageSetup::default()
                .with_page_width(500.0)
                .with_page_height(400.0)
                .with_margin_left(50.0)
                .with_margin_right(50.0)
                .with_margin_top(50.0)
                .with_margin_bottom(50.0)
        ));
        let reporter = DocHoverReporter::new();
        let area = rich_doc_area_shared(model)
            .font_size(16.0)
            .paged(true)
            .page_zoom(1.0)
            .with_hover_reporter(reporter.clone());
        let handle = area.handle();
        let controller = area.controller().clone();
        let mut h = openapp_widgets_testkit::MountSpec::new(WIN)
            .unpainted()
            .install(WidgetApp::new_once(move || WidgetApp::root(area)));
        for _ in 0..4 {
            h.tick();
        }
        let root = h.app().runtime(WindowId::MAIN).unwrap().root().unwrap();
        assert_eq!(
            h.widget_bounds(root).unwrap().origin,
            Point::ZERO,
            "fixture root/content origins coincide"
        );
        assert_eq!(controller.offset_signal().peek().y, 0.0);
        let fragment = handle
            .block_rects(table)
            .into_iter()
            .next()
            .expect("actual paged table fragment");
        let cell = cell_rect(&h, root, 0, 0);
        let slack = Point::new(
            fragment.rect.origin.x - 6.0,
            cell.origin.y + cell.size.height / 2.0,
        );
        assert!(
            h.hit_chain(slack).iter().any(|entry| entry.widget == root),
            "native margin point really hits the document allocation"
        );
        h.dispatch_event(&openapp_platform::input_recipe::MouseMove::new(slack).build());
        h.tick();
        assert_eq!(
            reporter.target().map(|target| target.block_index),
            Some(TABLE_BLOCK),
            "the actual hover receipt retains the original table at its paged margin"
        );
        assert!(
            reporter.target().and_then(|target| target.cell).is_none(),
            "margin chrome is not a clamped cell"
        );
        let click = |h: &mut HeadlessHarness<WidgetApp>, point: Point| {
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: point,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                    click_count: 1,
                }
                .build(),
            );
            h.tick();
            h.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: point,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                }
                .build(),
            );
            h.tick();
        };
        click(&mut h, slack);
        assert_eq!(
            handle.selected_block(),
            Some(TABLE_BLOCK),
            "the real margin press selects the whole original table"
        );
        assert_eq!(handle.active_cell(), None);
        let last = cell_rect(&h, root, 1, 0);
        click(
            &mut h,
            Point::new(
                cell.origin.x + 20.0,
                last.origin.y + last.size.height + 20.0,
            ),
        );
        assert_eq!(
            handle.selected_block(),
            None,
            "below-grid input must not become table chrome"
        );
        assert_eq!(
            handle.caret().block,
            AFTER_TABLE,
            "below-grid input retains the document-caret fall-through"
        );
        click(
            &mut h,
            Point::new(
                cell.origin.x + cell.size.width / 2.0,
                cell.origin.y + cell.size.height / 2.0,
            ),
        );
        assert_eq!(handle.selected_block(), None);
        assert_eq!(
            handle.active_cell(),
            Some((handle.block_id_for_test(TABLE_BLOCK), CellAddr::new(0, 0))),
            "the real cell interior still enters its original source"
        );
    });
}
