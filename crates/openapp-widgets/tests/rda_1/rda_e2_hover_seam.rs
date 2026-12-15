//! **E2 enabler — RichDocArea hover seam witnesses (`with_hover_reporter`).**
//!
//! The document tier's opt-in hover classification: as the pointer moves,
//! the attached [`DocHoverReporter`]'s `target()` tracks WHAT it is over in
//! model vocabulary — block index + stable id + kind, table cell address,
//! table-boundary proximity — publishing only on actual classification
//! changes (the rate-limit contract).
//!
//! # Band-aid immunity (AP#15)
//!
//! The observables are the reporter's REAL composed reads plus a live
//! subscriber's run count (an `effect` re-runs iff a subscribed signal
//! actually published — a re-set of an unchanged value would still re-run
//! it, so "no run" == "no write", the rate-limit's true observable):
//!
//! 1. **Classification** — hovering the center of cell (0,0) reports the
//!    table block (index + stable id + `Table` kind) and `cell == (0,0)`
//!    with NO edge proximity; the paragraph above reports `Paragraph`.
//! 2. **pos refresh (G60)** — a second move 1.5px away INSIDE the same
//!    classification keeps every classification field but refreshes `pos`,
//!    so it runs the subscriber EXACTLY once more (a real pointer move
//!    publishes; only re-injecting the IDENTICAL point would not).
//! 3. **Edge classification, once per move** — moving to within slop of
//!    column 0's right boundary reports `Col { 0 }` in ONE subscriber run;
//!    an in-band wiggle (moved `pos`) is ONE more run with the
//!    classification retained; CROSSING the boundary into cell (0,1) (still
//!    edge-near) is ONE more run with `cell == (0,1)`, `Col { 0 }` retained;
//!    leaving the band into the cell interior is one more
//!    (`table_edge == None`).
//! 4. **Leave → `None`** — a window `MouseLeave` flips the composed read
//!    to `None` (the runtime hover-within tracking, not a widget event).
//!
//! # AP#18 revert-replay
//!
//! Reverting the `publish_hover` MouseMove hook re-REDs 1-4 (the target
//! never publishes); reverting the `(classification, pos)` value gate back to
//! a classification-only key re-REDs 2/3's in-classification refresh runs;
//! reverting the `register_hover_reporter` registration re-REDs 1-4 (the
//! composed read stays `None` — `within` never flips).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, UiEvent, WindowId};
use openapp_signals::{guarded_effect, SignalRuntime};
use openapp_text::{DocCaret, RichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    rich_doc_area_shared, DocBlockKind, DocHoverReporter, DocTableEdge, RichDocArea,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

/// The table block index (seed paragraph 0, table 1, trailing paragraph 2).
const TABLE_BLOCK: usize = 1;

fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

fn harness(
    model: openapp_text::SharedRichDocModel,
    reporter: DocHoverReporter,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .with_hover_reporter(reporter.clone());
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

/// Window rect of table cell (row, col).
fn cell_rect(
    h: &HeadlessHarness<WidgetApp>,
    root: WidgetId,
    row: u32,
    col: u32,
) -> openapp_geo::Rect {
    let local = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    let owner = h.widget_bounds(root).expect("native editor allocation");
    // These fixtures use translation-only widget placement (including PAD).
    openapp_geo::Rect::new(
        owner.origin.x + local.origin.x,
        owner.origin.y + local.origin.y,
        local.size.width,
        local.size.height,
    )
}

fn center(r: openapp_geo::Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

#[test]
fn hover_classifies_and_publishes_per_move_across_a_col_boundary() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model.clone(), reporter.clone());

        // Live subscriber: re-runs iff a subscribed signal PUBLISHED.
        let runs = Rc::new(Cell::new(0_u32));
        let runs_c = Rc::clone(&runs);
        let rep_c = reporter.clone();
        let _sub = guarded_effect(move || {
            let _ = rep_c.target();
            runs_c.set(runs_c.get() + 1);
        });
        SignalRuntime::flush();
        assert_eq!(reporter.target(), None, "no target before any move");

        // ── Observable 1: cell (0,0) interior classification. ──
        let c00 = cell_rect(&h, root, 0, 0);
        let p1 = center(c00);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p1;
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
        let t = reporter.target().expect("a target over the table");
        assert_eq!(t.block_index, TABLE_BLOCK);
        assert_eq!(t.block_kind, DocBlockKind::Table);
        assert_eq!(t.block_id, model.borrow().block(TABLE_BLOCK).id());
        assert_eq!(t.cell, Some(CellAddr::new(0, 0)));
        assert_eq!(t.object, None);
        assert_eq!(
            t.table_edge, None,
            "the cell CENTER is outside every boundary slop band"
        );
        assert_eq!(t.resize_corner, None);

        // ── Observable 2 (G60): a same-classification move REFRESHES pos in
        // exactly one publish. ──
        let baseline = runs.get();
        let p1_wiggle = openapp_geo::space::Point::new(p1.x + 1.5, p1.y);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p1_wiggle;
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
        let t = reporter.target().expect("still a target over cell (0,0)");
        assert_eq!(t.cell, Some(CellAddr::new(0, 0)), "still the same cell");
        assert_eq!(t.table_edge, None, "classification unchanged");
        assert_eq!(
            (t.pos.x, t.pos.y),
            (p1_wiggle.x, p1_wiggle.y),
            "G60: pos tracks the real pointer move"
        );
        assert_eq!(
            runs.get(),
            baseline + 1,
            "a real pointer move publishes exactly once (pos refresh)"
        );

        // ── Observable 3: boundary approach / in-band wiggle / crossing. ──
        // Column 0's right boundary x (== cell (0,0)'s right edge).
        let boundary_x = c00.origin.x + c00.size.width;
        let near = openapp_geo::space::Point::new(boundary_x - 1.0, p1.y);
        let before = runs.get();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = near;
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
        let t = reporter.target().expect("target near the boundary");
        assert_eq!(
            t.table_edge,
            Some(DocTableEdge::Col { index: 0 }),
            "within slop of column 0's right edge"
        );
        assert_eq!(t.cell, Some(CellAddr::new(0, 0)), "still cell (0,0)");
        assert_eq!(
            runs.get(),
            before + 1,
            "the edge classification published EXACTLY once"
        );

        // In-band wiggle: still Col{0}, still cell (0,0), moved `pos` → G60
        // refreshes in exactly one publish.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(boundary_x - 2.5, p1.y);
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
            runs.get(),
            before + 2,
            "an in-band pointer move refreshes pos in exactly one publish (G60)"
        );

        // Crossing into cell (0,1), still within the boundary band: ONE
        // publish (the cell flips; the edge classification is retained).
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(boundary_x + 1.0, p1.y);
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
        let t = reporter.target().expect("target just past the boundary");
        assert_eq!(t.cell, Some(CellAddr::new(0, 1)), "now cell (0,1)");
        assert_eq!(
            t.table_edge,
            Some(DocTableEdge::Col { index: 0 }),
            "still within column 0's boundary band"
        );
        assert_eq!(
            runs.get(),
            before + 3,
            "crossing the boundary published exactly once more"
        );

        // Leaving the band into the (0,1) interior: edge clears.
        let p01 = center(cell_rect(&h, root, 0, 1));
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p01;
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
        let t = reporter.target().expect("target in the (0,1) interior");
        assert_eq!(t.cell, Some(CellAddr::new(0, 1)));
        assert_eq!(t.table_edge, None, "outside every boundary band again");
        assert_eq!(runs.get(), before + 4, "one publish for the band exit");
    });
}

#[test]
fn hover_over_paragraph_reports_paragraph_kind() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = model_with_table(2, 2);
        let (mut h, _root) = harness(model, reporter.clone());

        // The seed paragraph band starts at PAD (16): a point in its first
        // line, above the table.
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = openapp_geo::space::Point::new(30.0, 20.0);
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
        let t = reporter.target().expect("a target over the paragraph");
        assert_eq!(t.block_index, 0);
        assert_eq!(t.block_kind, DocBlockKind::Paragraph);
        assert_eq!(t.cell, None);
        assert_eq!(t.table_edge, None);
    });
}

#[test]
fn window_leave_reads_none_through_hover_within() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = model_with_table(2, 2);
        let (mut h, root) = harness(model, reporter.clone());

        let p00 = center(cell_rect(&h, root, 0, 0));
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p00;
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
        assert!(
            reporter.target().is_some(),
            "precondition: a live target while the pointer is inside"
        );

        {
            let _ = h.dispatch_event(&UiEvent::MouseLeave);
            h.tick()
        };
        SignalRuntime::flush();
        assert_eq!(
            reporter.target(),
            None,
            "the window leave flips the composed read to None (runtime \
             hover-within tracking — no widget-delivered event needed)"
        );
    });
}
