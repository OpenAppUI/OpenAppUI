//! **G37 — RichDocArea table border-resize JOIN witnesses.**
//!
//! Both ends existed before this card — the E2 `DocHoverTarget::table_edge`
//! classification (`Col { k }` IS the `resize_table_col` address) and the
//! FT-9-ungated resize ops with the original CoWriter semantics (col:
//! neighbor-scaling weight transfer, row: min-height set). This card joins
//! them to the pointer, BUILT-IN:
//!
//! 1. **Cursor** — `Widget::cursor_icon` consults the SAME edge
//!    classification: `EwResize` over a column's right edge, `NsResize` over
//!    a row's bottom edge, `IBeam` elsewhere; the axis cursor is HELD for the
//!    whole drag.
//! 2. **Drag** — a left press within `EDGE_SLOP` of a boundary arms a border
//!    drag INSTEAD of placing a caret / arming a selection / entering a cell
//!    edit; each move drives the resize op; the release closes the drag. One
//!    `Structural` undo snapshot per drag (lazy bracket — a no-change drag
//!    records nothing). A press during a LIVE cell edit arms too, WITHOUT
//!    exiting the edit (FT-9 proved the resize ops safe under a live edit).
//!
//! # Band-aid immunity (AP#15)
//!
//! Observables are REAL composed reads: the model's K3 column weights (pair
//! sum invariance — neighbor scaling, not whole-row growth), the painted
//! block band from `block_rects` (mode-agnostic geometry), `caret_for_test` /
//! `selection_for_test` / the GR3 `editing_cell` signal (the press must NOT
//! reach the caret/selection/cell-entry story), and the handle's `undo()`
//! return (`true` exactly once per changing drag — the single-undo bracket).
//! Edge points are validated through the E2 hover reporter BEFORE pressing,
//! so the drag witnesses can never drift from the published classification.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `arm_table_edge_drag` call in the outer MouseDown re-REDs
//! every drag arm (the press places a caret / enters the cell instead);
//! reverting the `handle_cell_edit_left_press` arm re-REDs the live-edit
//! drag; reverting the whitelist MouseMove/MouseUp routing re-REDs the
//! live-edit drag's steps; reverting the `cursor_icon` edge consult re-REDs
//! the cursor flips; reverting the lazy `table_drag_txn_open` bracket
//! re-REDs the exactly-one-undo arms (each step would snapshot); reverting
//! the px→weight scale re-REDs the paged col drag (window deltas applied as
//! raw weights).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use std::any::Any;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{CursorIcon, Key, Modifiers, MouseButton, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::{DocCaret, PageSetup, RichDocModel};
use openapp_widget::{Widget, WidgetApp};
use openapp_widgets::{rich_doc_area_shared, DocHoverReporter, DocTableEdge, RichDocArea};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 640.0,
};

/// Block indices: seed paragraph 0, table 1, trailing paragraph 2 — the
/// `insert_table_block`-at-start shape shared with the E2 seam suites.
const TABLE_BLOCK: usize = 1;

/// The compact page the paged arms carve (the `rda_mode_matrix` shape —
/// page 0 fully on-screen at scroll 0).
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

/// The table block's placed fragment rect (window coordinates for a root
/// widget at scroll 0) — the mode-agnostic geometry SSOT both presentations
/// publish (the `rda_e2_seams_mode_parity_e2e` idiom).
fn table_band(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Rect {
    let id = with_area(h, root, |a| {
        a.model_rc_for_test().borrow().block(TABLE_BLOCK).id()
    });
    let rects = with_area(h, root, |a| a.handle().block_rects(id));
    assert_eq!(rects.len(), 1, "the table places one fragment ({rects:?})");
    // These root fixtures have no scrolling: the published content band is
    // an independent native input oracle under this verified identity placement.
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

/// Validate through the E2 hover reporter that `pos` classifies `want` — the
/// drag witnesses press only points the PUBLISHED classification stands
/// behind, so they can never drift from the hover/cursor/arm SSOT.
fn assert_classifies(
    h: &mut HeadlessHarness<WidgetApp>,
    reporter: &DocHoverReporter,
    pos: Point,
    want: DocTableEdge,
) {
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
    assert_eq!(
        reporter.target().and_then(|t| t.table_edge),
        Some(want),
        "point {pos:?} must classify {want:?}"
    );
}

/// A y-offset near the band bottom that classifies `Row {{ 0 }}` on a 1-row
/// table — scanned (not hard-coded) so the witness holds in both view modes
/// regardless of zoom / entry padding.
fn find_row_edge_point(
    h: &mut HeadlessHarness<WidgetApp>,
    reporter: &DocHoverReporter,
    band: Rect,
) -> Point {
    let x = band.origin.x + band.size.width * 0.25;
    for dy in [1.0, 2.0, 3.0, 0.0, 4.0, 5.0] {
        let pos = openapp_geo::space::Point::new(x, band.origin.y + band.size.height - dy);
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
        if reporter.target().and_then(|t| t.table_edge) == Some(DocTableEdge::Row { index: 0 }) {
            return pos;
        }
    }
    panic!("no scanned point near the band bottom classifies Row {{ 0 }}");
}

/// The K3 column weights of the table block.
fn col_weights(model: &openapp_text::SharedRichDocModel) -> Vec<f32> {
    let m = model.borrow();
    let t = m.block(TABLE_BLOCK).as_table().expect("a table at block 1");
    (0..t.cols()).map(|c| t.col_width(c)).collect()
}

fn cursor_at(h: &HeadlessHarness<WidgetApp>, root: WidgetId, pos: Point) -> Option<CursorIcon> {
    // The root widget sits at the window origin, so window == widget-local.
    let owner = h.widget_bounds(root).expect("native editor allocation");
    let local = openapp_geo::space::Point::new(pos.x - owner.origin.x, pos.y - owner.origin.y);
    with_area(h, root, |a| <RichDocArea as Widget>::cursor_icon(a, local))
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 — the cursor flips to the axis resize over a boundary and
// back off it, in BOTH view modes.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn cursor_flips_to_resize_over_table_edges_and_back() {
    on_main(|| {
        for paged in [false, true] {
            let reporter = DocHoverReporter::new();
            let (mut h, root) = harness(paged, table_model(1, 2), reporter.clone());
            let band = table_band(&h, root);

            // Column boundary of the equal split: 1px past the midline —
            // robustly in the slop band (the parity-suite point).
            let col_edge = openapp_geo::space::Point::new(
                band.origin.x + band.size.width * 0.5 + 1.0,
                band.origin.y + band.size.height * 0.35,
            );
            assert_classifies(&mut h, &reporter, col_edge, DocTableEdge::Col { index: 0 });
            assert_eq!(
                cursor_at(&h, root, col_edge),
                Some(CursorIcon::EwResize),
                "paged={paged}: a column edge shows the horizontal resize cursor"
            );

            // Row 0's bottom edge (scanned, mode-agnostic).
            let row_edge = find_row_edge_point(&mut h, &reporter, band);
            assert_eq!(
                cursor_at(&h, root, row_edge),
                Some(CursorIcon::NsResize),
                "paged={paged}: a row edge shows the vertical resize cursor"
            );

            // Off every band: the interior of cell (0,0) — back to IBeam.
            let interior = openapp_geo::space::Point::new(
                band.origin.x + band.size.width * 0.25,
                band.origin.y + band.size.height * 0.35,
            );
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = interior;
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
                None,
                "paged={paged}: the interior is outside every slop band"
            );
            assert_eq!(
                cursor_at(&h, root, interior),
                Some(CursorIcon::IBeam),
                "paged={paged}: off the boundary the text I-beam returns"
            );
        }
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 2 — a column border drag: neighbor-scaling weight transfer,
// exactly ONE undo entry, NO caret/selection/cell-entry from the press, the
// axis cursor held mid-drag. Both view modes.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn col_border_drag_neighbor_scales_with_one_undo_and_no_caret() {
    on_main(|| {
        for paged in [false, true] {
            let reporter = DocHoverReporter::new();
            let model = table_model(2, 2);
            let (mut h, root) = harness(paged, model.clone(), reporter.clone());
            let band = table_band(&h, root);

            let before = col_weights(&model);
            let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

            let grab = openapp_geo::space::Point::new(
                band.origin.x + band.size.width * 0.5 + 1.0,
                band.origin.y + band.size.height * 0.25,
            );
            assert_classifies(&mut h, &reporter, grab, DocTableEdge::Col { index: 0 });

            {
                let __w606_input_0 = &mut h;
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
            let step = openapp_geo::space::Point::new(grab.x + 40.0, grab.y);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = step;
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
            // The runtime owns the accepted gesture cursor throughout the drag.
            assert_eq!(
                Some(
                    h.app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .last_resolved_cursor()
                ),
                Some(CursorIcon::EwResize),
                "paged={paged}: the drag holds the resize cursor"
            );
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = step;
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

            let after = col_weights(&model);
            assert!(
                after[0] > before[0] + 1.0,
                "paged={paged}: dragging right grows column 0 ({before:?} → {after:?})"
            );
            assert!(
                (after[0] + after[1] - (before[0] + before[1])).abs() < 1e-2,
                "paged={paged}: NEIGHBOR SCALING — the pair sum is invariant \
                 ({before:?} → {after:?})"
            );
            assert_eq!(
                with_area(&h, root, |a| a.probe().doc_caret()),
                caret_before,
                "paged={paged}: the border press moves NO caret"
            );
            assert_eq!(
                with_area(&h, root, |a| a.selection_for_test()),
                None,
                "paged={paged}: the border press arms NO selection"
            );
            assert_eq!(
                with_area(&h, root, |a| a.editing_cell_for_test().peek()),
                None,
                "paged={paged}: the border press enters NO cell edit"
            );

            // Exactly ONE undo entry for the whole drag.
            let handle = with_area(&h, root, |a| a.handle());
            assert!(handle.undo(), "paged={paged}: the drag left one undo step");
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            assert_eq!(
                col_weights(&model),
                before,
                "paged={paged}: ONE undo restores the pre-drag widths"
            );
            assert!(
                !handle.undo(),
                "paged={paged}: no second entry — the drag was ONE step"
            );
        }
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 3 — a row border drag sets the row min-height (the band grows
// by the drag) and undoes in one step.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn row_border_drag_sets_min_height_with_one_undo() {
    on_main(|| {
        for paged in [false, true] {
            let reporter = DocHoverReporter::new();
            let model = table_model(1, 2);
            let (mut h, root) = harness(paged, model.clone(), reporter.clone());
            let band = table_band(&h, root);

            let grab = find_row_edge_point(&mut h, &reporter, band);
            {
                let __w606_input_0 = &mut h;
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
            let step = openapp_geo::space::Point::new(grab.x, grab.y + 30.0);
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = step;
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
                Some(
                    h.app()
                        .runtime(WindowId::MAIN)
                        .unwrap()
                        .last_resolved_cursor()
                ),
                Some(CursorIcon::NsResize),
                "paged={paged}: the row drag holds the vertical resize cursor"
            );
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = step;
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
            {
                let __w606_frame_count: u64 = 2;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };

            let grown = table_band(&h, root);
            assert!(
                grown.size.height > band.size.height + 10.0,
                "paged={paged}: dragging the row edge down grows the band \
                 ({} → {})",
                band.size.height,
                grown.size.height
            );

            let handle = with_area(&h, root, |a| a.handle());
            assert!(handle.undo(), "paged={paged}: the drag left one undo step");
            {
                let __w606_frame_count: u64 = 3;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
            let restored = table_band(&h, root);
            assert!(
                (restored.size.height - band.size.height).abs() < 0.5,
                "paged={paged}: ONE undo restores the pre-drag row height \
                 ({} → {})",
                band.size.height,
                restored.size.height
            );
            assert!(!handle.undo(), "paged={paged}: the drag was ONE undo step");
        }
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 4 — a press+release on the boundary WITHOUT a move is inert:
// no caret, no cell edit, no undo entry (the lazy bracket records nothing).
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn edge_press_without_move_is_inert() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = table_model(2, 2);
        let (mut h, root) = harness(false, model.clone(), reporter.clone());
        let band = table_band(&h, root);

        let before = col_weights(&model);
        let caret_before = with_area(&h, root, |a| a.probe().doc_caret());
        let grab = openapp_geo::space::Point::new(
            band.origin.x + band.size.width * 0.5 + 1.0,
            band.origin.y + band.size.height * 0.25,
        );
        assert_classifies(&mut h, &reporter, grab, DocTableEdge::Col { index: 0 });

        {
            let __w606_input_0 = &mut h;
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
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = grab;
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

        assert_eq!(col_weights(&model), before, "no move — no resize");
        assert_eq!(
            with_area(&h, root, |a| a.probe().doc_caret()),
            caret_before,
            "the claimed press places no caret"
        );
        assert_eq!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            None,
            "the claimed press enters no cell edit"
        );
        let handle = with_area(&h, root, |a| a.handle());
        assert!(
            !handle.undo(),
            "a no-change drag records NO undo entry (lazy bracket)"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 5 — regression: a plain press in a cell INTERIOR still enters
// the cell edit exactly as before the join.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn plain_in_cell_press_still_enters_cell_edit() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let (mut h, root) = harness(false, table_model(2, 2), reporter.clone());
        let band = table_band(&h, root);

        // Deep inside cell (0,0) — outside every slop band.
        let interior = openapp_geo::space::Point::new(
            band.origin.x + band.size.width * 0.25,
            band.origin.y + band.size.height * 0.25,
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = interior;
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
            None,
            "the interior point is off every boundary"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = interior;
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
            let __w606_input_0 = &mut h;
            let __w606_input_1 = interior;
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
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            Some(CellAddr::new(0, 0)),
            "an interior press still enters the cell edit (no regression)"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 6 — a border drag DURING a live cell edit (the common case:
// any click into a table starts one) resizes, keeps the edit live, and
// still brackets into one undo step.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn border_drag_during_live_cell_edit_resizes_and_keeps_the_edit() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = table_model(2, 2);
        let (mut h, root) = harness(false, model.clone(), reporter.clone());
        let band = table_band(&h, root);

        // Enter the cell edit first (cell (0,0) interior).
        let interior = openapp_geo::space::Point::new(
            band.origin.x + band.size.width * 0.25,
            band.origin.y + band.size.height * 0.25,
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = interior;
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
            let __w606_input_0 = &mut h;
            let __w606_input_1 = interior;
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
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            Some(CellAddr::new(0, 0)),
            "precondition: a live cell edit"
        );

        let before = col_weights(&model);
        let grab = openapp_geo::space::Point::new(
            band.origin.x + band.size.width * 0.5 + 1.0,
            band.origin.y + band.size.height * 0.25,
        );
        {
            let __w606_input_0 = &mut h;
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
        let step = openapp_geo::space::Point::new(grab.x + 35.0, grab.y);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = step;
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
            let __w606_input_0 = &mut h;
            let __w606_input_1 = step;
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

        let after = col_weights(&model);
        assert!(
            after[0] > before[0] + 1.0,
            "the drag resizes during the live edit ({before:?} → {after:?})"
        );
        assert!(
            (after[0] + after[1] - (before[0] + before[1])).abs() < 1e-2,
            "neighbor scaling holds during the live edit"
        );
        assert_eq!(
            with_area(&h, root, |a| a.editing_cell_for_test().peek()),
            Some(CellAddr::new(0, 0)),
            "the border drag does NOT exit the live cell edit"
        );

        // Leave TEXT mode (undo is FT-9-refused while the edit is live),
        // then the drag's ONE bracketed entry undoes cleanly.
        {
            let _ = h.dispatch_event(
                &openapp_platform::input_recipe::KeyDown {
                    key: Key::Escape,
                    modifiers: Modifiers::default(),
                    repeat: false,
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
            col_weights(&model),
            before,
            "one undo restores the pre-drag widths"
        );
    });
}

#[test]
fn stationary_table_edge_cursor_follows_document_width_without_mousemove() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let (mut h, root) = harness(false, table_model(1, 2), reporter.clone());
        let band = table_band(&h, root);
        let point = openapp_geo::space::Point::new(
            band.origin.x + band.size.width * 0.5 + 1.0,
            band.origin.y + band.size.height * 0.35,
        );
        assert_classifies(&mut h, &reporter, point, DocTableEdge::Col { index: 0 });
        let cursor = |h: &HeadlessHarness<WidgetApp>| {
            h.app()
                .runtime(WindowId::MAIN)
                .unwrap()
                .last_resolved_cursor()
        };
        assert_eq!(cursor(&h), CursorIcon::EwResize);
        h.resize(Size {
            width: WIN.width + 160.0,
            height: WIN.height,
        });
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(cursor(&h), CursorIcon::IBeam);
        h.resize(WIN);
        {
            let __w606_frame_count: u64 = 2;
            let _ = h.now();
            for _ in 0..__w606_frame_count {
                let _ = h.tick();
            }
        };
        assert_eq!(cursor(&h), CursorIcon::EwResize);
    });
}
