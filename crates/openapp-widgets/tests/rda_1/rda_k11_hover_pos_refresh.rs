//! **K11 (G60) — `DocHoverTarget::pos` refreshes on every real pointer move,
//! not only on a classification change.**
//!
//! K9 gave the hover reporter a live `pos`, but the publish site keyed the
//! write on the model-vocabulary CLASSIFICATION alone: sliding the pointer
//! WITHIN one cell (or along one boundary band, between adjacent affordances)
//! left the classification unchanged, so no write fired and `pos` went STALE —
//! a consumer re-tinting the affordance under the cursor tracked a frozen
//! coordinate. G60 fixes the publish key to `(classification, pos)`: a real
//! pointer move republishes with the fresh `pos`, an UNCHANGED pointer (exact
//! same point) still publishes nothing, and each processed `MouseMove`
//! publishes AT MOST once.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observed through the reporter's REAL composed read AND a live subscriber's
//! run count (an `effect` re-runs iff a subscribed signal actually published):
//!
//! 1. **pos refreshes on an in-CLASSIFICATION move** — from cell (0,0)'s
//!    centre `p1` to `p2 = p1 + (2,0)` (same block, same cell, still off every
//!    edge band → BYTE-IDENTICAL classification) the published `pos` moves
//!    `p1 → p2`, in EXACTLY one subscriber run. A classification-only key
//!    (the HEAD bug) refreshes neither the `pos` nor the run count.
//! 2. **At most one publish per move** — the run count rises by exactly one
//!    across each single `MouseMove`, never two (no churn beyond the move).
//! 3. **Unchanged pointer publishes nothing** — re-injecting the EXACT same
//!    point runs the subscriber zero more times (the `(classification, pos)`
//!    exact-equality dedupe), and `pos` holds.
//! 4. **A classification change still publishes** — moving into column 0's
//!    boundary band flips `table_edge` to `Col { 0 }` in one more run, with a
//!    freshly-tracked `pos`.
//!
//! # AP#18 revert-replay
//!
//! Reverting the publish-key fix (back to the `same_classification`-only gate)
//! re-REDs arm 1 (the in-cell move refreshes neither `pos` nor the run count)
//! and arm 4's run-count leg where it depends on the prior in-band publishes.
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

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, WindowId};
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

/// Root == the RichDocArea (window origin `(0,0)` → widget-local == window, so
/// the published `pos` is the injected point exactly).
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

fn cell_rect(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Rect {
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

fn center(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

#[test]
fn hover_pos_refreshes_on_in_classification_move() {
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

        // ── Arm 1: land in cell (0,0)'s interior. ──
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
        assert_eq!(t.cell, Some(CellAddr::new(0, 0)));
        assert_eq!(t.table_edge, None, "the cell CENTRE is off every edge band");
        assert_eq!(
            (t.pos.x, t.pos.y),
            (p1.x, p1.y),
            "pos captured at the first classification"
        );
        let after_p1 = runs.get();

        // ── Arm 1 (cont.): move 2px INSIDE the same cell — byte-identical
        // classification, DIFFERENT point. G60: pos refreshes in one publish. ──
        let p2 = openapp_geo::space::Point::new(p1.x + 2.0, p1.y);
        // Precondition: p2 is still clear of the nearest (col-0 right) edge
        // band, so the classification genuinely does NOT change.
        assert!(
            (c00.origin.x + c00.size.width) - p2.x > 4.0,
            "p2 stays >EDGE_SLOP from the boundary → same classification"
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p2;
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
        let t = reporter.target().expect("a target still over cell (0,0)");
        assert_eq!(
            t.cell,
            Some(CellAddr::new(0, 0)),
            "classification unchanged: still cell (0,0)"
        );
        assert_eq!(
            t.table_edge, None,
            "classification unchanged: still no edge"
        );
        assert_eq!(
            (t.pos.x, t.pos.y),
            (p2.x, p2.y),
            "G60: pos REFRESHES on an in-classification pointer move \
             (a classification-only key would leave it frozen at p1)"
        );
        assert_eq!(
            runs.get(),
            after_p1 + 1,
            "the in-classification move published EXACTLY once (arm 2: never twice)"
        );

        // ── Arm 3: re-inject the EXACT same point → no publish, pos holds. ──
        let before_repeat = runs.get();
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p2;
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
            before_repeat,
            "an UNCHANGED pointer publishes nothing (exact (classification, pos) dedupe)"
        );
        assert_eq!(
            {
                let pos = reporter.target().expect("still a target").pos;
                (pos.x, pos.y)
            },
            (p2.x, p2.y),
            "pos holds across the no-op move"
        );

        // ── Arm 4: a classification change still publishes, pos fresh. ──
        let before_edge = runs.get();
        let near = openapp_geo::space::Point::new(c00.origin.x + c00.size.width - 1.0, p1.y);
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
        let t = reporter.target().expect("a target near the boundary");
        assert_eq!(
            t.table_edge,
            Some(DocTableEdge::Col { index: 0 }),
            "classification flipped: within column 0's right boundary band"
        );
        assert_eq!(t.block_kind, DocBlockKind::Table);
        assert_eq!(
            (t.pos.x, t.pos.y),
            (near.x, near.y),
            "pos tracked the classification-changing move"
        );
        assert_eq!(
            runs.get(),
            before_edge + 1,
            "the classification change published exactly once"
        );
    });
}
