//! **G39(b) — RichDocArea press/drag policy-seam witnesses (`on_drag`).**
//!
//! The door an app claims a pointer gesture through BEFORE the widget's own
//! press handling — what the CoWriter port's block-selection chrome (outline
//! + eight resize handles, painted app-side via `block_overlay`) drags its
//! handles with. The handle geometry belongs to the app, so the widget only
//! offers the door: `begin` gets the SAME model-vocabulary classification
//! the E2 hover reporter publishes plus the press point — widget-local
//! `pos` (the `step`/`finish` relay space), and in PAGED presentation
//! additionally `page_pos` (the page card + card-local point, the space the
//! paged `BlockOverlayCtx` hooks paint in); `true` claims the gesture (no caret, no
//! selection, no cell entry/exit, and the built-ins — embed grab, G37 border
//! drag — stay out), and the pointer's move/release relay to `step`/`finish`.
//!
//! # Band-aid immunity (AP#15)
//!
//! Observables are REAL policy-side logs (every request/point the policy
//! actually received) crossed with REAL widget state reads (`editing_cell`,
//! `caret_for_test`, the model's K3 column weights): a claim must SUPPRESS
//! the cell entry / caret / G37 resize, a decline must leave them
//! byte-identical to the no-policy behavior, and the relayed points must be
//! the dispatched ones (widget-local). The blanket closure impl is
//! witnessed by compiling `.drag_policy(<named claim-only policy>)` directly.
//!
//! w7-21b: the seam is the chrome list now — the recorder and the claim-only
//! policy are NAMED `DocChromeLayer`s installed through `chrome_layer`, whose
//! rect is every fragment's band grown by a test-side reach.
//!
//! # AP#18 revert-replay
//!
//! Reverting the outer-arm `consult_drag_policy` call re-REDs every claim
//! arm (the press would enter the cell / place the caret); reverting the
//! precedence (moving the consult AFTER the G37 arm) re-REDs the
//! border-press claim arm (the built-in would resize despite the claim);
//! reverting the whitelist relay re-REDs the during-edit steps; reverting
//! `policy_drag_finish`'s flag clear re-REDs the after-release re-consult
//! arm (the next press would relay instead of consulting).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widget::Styled as _;
use openapp_widgets_testkit::EditorProbeExt as _;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use openapp_geo::{Point, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_text::{DocCaret, PageSetup, RichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    rich_doc_area_shared, BlockOverlayCtx, ChromeZ, DocBlockKind, DocChromeLayer, DocDragRequest,
    DocTableEdge, RichDocArea,
};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WIN: Size = Size {
    width: 700.0,
    height: 500.0,
};

/// Block indices: seed paragraph 0, table 1, trailing paragraph 2.
const TABLE_BLOCK: usize = 1;

/// A recording policy: logs every `begin` request and every relayed
/// `step`/`finish` point; claims according to the test-controlled flag.
#[derive(Default)]
struct Recorder {
    claim: Cell<bool>,
    begins: RefCell<Vec<DocDragRequest>>,
    steps: RefCell<Vec<openapp_geo::space::Point<openapp_geo::space::Local>>>,
    finishes: RefCell<Vec<openapp_geo::space::Point<openapp_geo::space::Local>>>,
}

type LocalRect = openapp_geo::space::Rect<openapp_geo::space::Local>;

/// The TEST-side claim rect (w7-21b): a block fragment's band grown by
/// [`EDGE_REACH`] on every side — this suite drives presses on table borders
/// and outer edges, which a G37 slop accepts a few px outside the band. The
/// reach is a property of these tests' rects, not a notion of the layer API:
/// a layer's `rect` is whatever geometry the app's chrome has.
const EDGE_REACH: f32 = 24.0;

fn reach(ctx: &BlockOverlayCtx) -> LocalRect {
    let r = ctx.rect;
    LocalRect::new(
        r.origin.x - EDGE_REACH,
        r.origin.y - EDGE_REACH,
        r.size.width + 2.0 * EDGE_REACH,
        r.size.height + 2.0 * EDGE_REACH,
    )
}

/// w7-21b — the recorder as a NAMED claim-only chrome layer (empty paint;
/// its rect every fragment's reach).
struct RecorderPolicy(Rc<Recorder>);

impl DocChromeLayer for RecorderPolicy {
    fn z(&self) -> ChromeZ {
        ChromeZ::Overlay
    }
    fn rect(&self, ctx: &openapp_widgets::ChromeAnchor) -> Option<LocalRect> {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return None;
        };
        Some(reach(ctx))
    }
    fn paint(
        &self,
        _painter: &mut openapp_paint::LocalPaintScope<'_>,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return;
        };
    }
    fn begin(
        &self,
        req: &DocDragRequest,
        _ctx: &openapp_widgets::ChromeAnchor,
        _rect: LocalRect,
    ) -> bool {
        let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
            return false;
        };
        self.0.begins.borrow_mut().push(req.clone());
        self.0.claim.get()
    }
    fn step(&self, pos: openapp_geo::space::Point<openapp_geo::space::Local>) {
        self.0.steps.borrow_mut().push(pos);
    }
    fn finish(&self, pos: openapp_geo::space::Point<openapp_geo::space::Local>) {
        self.0.finishes.borrow_mut().push(pos);
    }
}

fn table_model() -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), 2, 2);
    openapp_text::SharedRichDocModel::new(m)
}

fn harness_with_recorder(
    model: openapp_text::SharedRichDocModel,
) -> (HeadlessHarness<WidgetApp>, WidgetId, Rc<Recorder>) {
    let rec = Rc::new(Recorder::default());
    let rec_for_policy = Rc::clone(&rec);
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .chrome_layer(RecorderPolicy(Rc::clone(&rec_for_policy))),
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
    (h, root, rec)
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

fn cell_center(h: &HeadlessHarness<WidgetApp>, root: WidgetId, row: u32, col: u32) -> Point {
    let r = with_area(h, root, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("cell rect published");
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

fn editing_cell(h: &HeadlessHarness<WidgetApp>, root: WidgetId) -> Option<CellAddr> {
    with_area(h, root, |a| a.editing_cell_for_test().peek())
}

fn col_weights(model: &openapp_text::SharedRichDocModel) -> Vec<f32> {
    let m = model.borrow();
    let t = m.block(TABLE_BLOCK).as_table().expect("a table at block 1");
    (0..t.cols()).map(|c| t.col_width(c)).collect()
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 1 — a claim consumes the press whole (no cell entry, no caret)
// and relays the gesture; the request speaks the hover vocabulary with the
// point in widget-local space; after the release the NEXT press re-consults.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn a_claim_consumes_the_press_and_relays_the_gesture() {
    on_main(|| {
        let model = table_model();
        let (mut h, root, rec) = harness_with_recorder(model.clone());
        rec.claim.set(true);
        let caret_before = with_area(&h, root, |a| a.probe().doc_caret());

        let grab = cell_center(&h, root, 0, 0);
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
        assert_eq!(rec.begins.borrow().len(), 1, "the policy was consulted");
        {
            let begins = rec.begins.borrow();
            let req = &begins[0];
            assert_eq!(req.target.block_index, TABLE_BLOCK);
            assert_eq!(req.target.block_kind, DocBlockKind::Table);
            assert_eq!(req.target.cell, Some(CellAddr::new(0, 0)));
            assert_eq!(
                req.target.table_edge, None,
                "a cell CENTER is off every edge"
            );
            // Root widget at the window origin: local == window.
            assert_eq!(
                (req.target.pos.x, req.target.pos.y),
                (grab.x, grab.y),
                "the request point is widget-local"
            );
            assert!(
                req.page_pos.is_none(),
                "CONTINUOUS presentation carries no page-local point \
                 (`pos` already IS the BlockOverlayCtx space)"
            );
        }
        assert_eq!(
            editing_cell(&h, root),
            None,
            "the claimed press enters NO cell edit"
        );
        assert_eq!(
            with_area(&h, root, |a| a.probe().doc_caret()),
            caret_before,
            "the claimed press moves NO caret"
        );

        let p1 = openapp_geo::space::Point::new(grab.x + 12.0, grab.y + 3.0);
        let p2 = openapp_geo::space::Point::new(grab.x + 25.0, grab.y + 7.0);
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
        };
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
        };
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p2;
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
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            rec.steps
                .borrow()
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
            vec![(p1.x, p1.y), (p2.x, p2.y)],
            "every move relayed to the policy, widget-local"
        );
        assert_eq!(
            rec.finishes
                .borrow()
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
            vec![(p2.x, p2.y)],
            "the release relayed to finish"
        );

        // The gesture is over: the next press CONSULTS again (flag cleared),
        // and a decline falls through to the built-in cell entry.
        rec.claim.set(false);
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
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(rec.begins.borrow().len(), 2, "re-consulted after release");
        assert_eq!(
            editing_cell(&h, root),
            Some(CellAddr::new(0, 0)),
            "a DECLINED press behaves exactly as without a policy"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 2 — precedence over the G37 built-in: a claimed border press
// runs NO built-in resize; the request still carries the edge classification.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn a_claimed_border_press_suppresses_the_builtin_resize() {
    on_main(|| {
        let model = table_model();
        let (mut h, root, rec) = harness_with_recorder(model.clone());
        rec.claim.set(true);
        let before = col_weights(&model);

        let c00 = with_area(&h, root, |a| a.table_cell_rect_for_test(TABLE_BLOCK, 0, 0))
            .expect("cell rect");
        let grab = openapp_geo::space::Point::new(
            c00.origin.x + c00.size.width + 1.0,
            c00.origin.y + c00.size.height / 2.0,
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
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        assert_eq!(
            rec.begins.borrow().last().map(|r| r.target.table_edge),
            Some(Some(DocTableEdge::Col { index: 0 })),
            "the request carries the edge classification"
        );
        assert_eq!(
            col_weights(&model),
            before,
            "the claim SUPPRESSES the built-in border resize"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 3 — a decline leaves the built-ins intact: the same border
// press resizes through the G37 drag exactly as without a policy.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn a_declined_border_press_reaches_the_builtin_resize() {
    on_main(|| {
        let model = table_model();
        let (mut h, root, rec) = harness_with_recorder(model.clone());
        rec.claim.set(false);
        let before = col_weights(&model);

        let c00 = with_area(&h, root, |a| a.table_cell_rect_for_test(TABLE_BLOCK, 0, 0))
            .expect("cell rect");
        let grab = openapp_geo::space::Point::new(
            c00.origin.x + c00.size.width + 1.0,
            c00.origin.y + c00.size.height / 2.0,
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
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        assert!(!rec.begins.borrow().is_empty(), "the policy WAS consulted");
        let after = col_weights(&model);
        assert!(
            after[0] > before[0] + 1.0,
            "declined: the G37 built-in resizes as without a policy \
             ({before:?} → {after:?})"
        );
        assert!(
            rec.steps.borrow().is_empty(),
            "a declined press relays nothing to the policy"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 4 — a claim during a LIVE cell edit keeps the edit and relays
// through the FT-7 whitelist.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn a_claim_during_a_live_cell_edit_keeps_the_edit_and_relays() {
    on_main(|| {
        let model = table_model();
        let (mut h, root, rec) = harness_with_recorder(model.clone());

        // Enter the cell edit with a DECLINED press (the no-policy path).
        rec.claim.set(false);
        let c00 = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = c00;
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
            let __w606_input_1 = c00;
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
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            editing_cell(&h, root),
            Some(CellAddr::new(0, 0)),
            "precondition: a live cell edit"
        );

        // A CLAIMED press elsewhere in the table: the edit survives, the
        // gesture relays (the whitelist route).
        rec.claim.set(true);
        let c11 = cell_center(&h, root, 1, 1);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = c11;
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
        let step = openapp_geo::space::Point::new(c11.x + 15.0, c11.y);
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
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };

        assert_eq!(
            editing_cell(&h, root),
            Some(CellAddr::new(0, 0)),
            "the claimed press neither switches the cell nor exits the edit"
        );
        assert_eq!(
            rec.steps
                .borrow()
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
            vec![(step.x, step.y)],
            "the move relayed through the FT-7 whitelist"
        );
        assert_eq!(
            rec.finishes
                .borrow()
                .iter()
                .map(|p| (p.x, p.y))
                .collect::<Vec<_>>(),
            vec![(step.x, step.y)],
            "so did the release"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 5 — a claim-only policy: a NAMED unit type whose `begin` decides
// and whose `step` / `finish` keep their no-op defaults (compiles +
// suppresses). Owner ruling #1: there is NO blanket closure impl — a bare
// `Fn(&DocDragRequest) -> bool` would be a callback in a trait coat.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn a_claim_only_policy_claims_by_predicate() {
    // w7-21b: a claim-only chrome layer.
    struct TablesOnly;
    impl DocChromeLayer for TablesOnly {
        fn z(&self) -> ChromeZ {
            ChromeZ::Overlay
        }
        fn rect(&self, ctx: &openapp_widgets::ChromeAnchor) -> Option<LocalRect> {
            let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
                return None;
            };
            Some(reach(ctx))
        }
        fn paint(
            &self,
            _painter: &mut openapp_paint::LocalPaintScope<'_>,
            _ctx: &openapp_widgets::ChromeAnchor,
            _rect: LocalRect,
        ) {
            let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
                return;
            };
        }
        fn begin(
            &self,
            req: &DocDragRequest,
            _ctx: &openapp_widgets::ChromeAnchor,
            _rect: LocalRect,
        ) -> bool {
            let openapp_widgets::ChromeAnchor::Fragment(_ctx) = _ctx else {
                return false;
            };
            req.target.block_kind == DocBlockKind::Table
        }
    }
    on_main(|| {
        let model = table_model();
        let model_for_app = model.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                rich_doc_area_shared(model_for_app.clone())
                    .font_size(16.0)
                    .chrome_layer(TablesOnly),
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

        // A press in the table is claimed → no cell entry.
        let c00 = cell_center(&h, root, 0, 0);
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = c00;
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
            let __w606_input_1 = c00;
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
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            editing_cell(&h, root),
            None,
            "the closure claimed the table press"
        );

        // A press in the seed paragraph declines → the caret lands there.
        let id = with_area(&h, root, |a| a.model_rc_for_test().borrow().block(0).id());
        let rects = with_area(&h, root, |a| a.handle().block_rects(id));
        let band = rects.first().expect("paragraph band").rect;
        let p = openapp_geo::space::Point::new(
            band.origin.x + band.size.width * 0.5,
            band.origin.y + band.size.height * 0.5,
        );
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p;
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
            let __w606_input_1 = p;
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
                let __w606_frame_count: u64 = 1;
                let _ = h.now();
                for _ in 0..__w606_frame_count {
                    let _ = h.tick();
                }
            };
        };
        assert_eq!(
            with_area(&h, root, |a| a.probe().doc_caret()).block,
            0,
            "the paragraph press declined — the caret placed normally"
        );
    });
}

// ──────────────────────────────────────────────────────────────────────────
// Observable 6 — PAGED presentation: the request carries `page_pos` (the
// page card + the press point in that card's LOCAL space, the space the
// paged `BlockOverlayCtx` hooks paint in), consistent with `page_rect`;
// `pos` stays widget-local (the `step`/`finish` relay space). Composed with
// zoom 2.0 so the card-local mapping is exercised post-zoom.
// ──────────────────────────────────────────────────────────────────────────
#[test]
fn a_paged_press_reports_the_page_card_local_point() {
    on_main(|| {
        /// Compact page: 400×260, 20pt margins → 360×220 content, 1 column.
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
        let model = table_model();
        assert!(model.borrow_mut().set_page_setup(compact_setup()));
        let rec = Rc::new(Recorder::default());
        let rec_for_policy = Rc::clone(&rec);
        let model_for_app = model.clone();
        let app = WidgetApp::new(move || {
            WidgetApp::root(
                rich_doc_area_shared(model_for_app.clone())
                    .font_size(16.0)
                    .paged(true)
                    .page_zoom(2.0)
                    .chrome_layer(RecorderPolicy(Rc::clone(&rec_for_policy))),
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
        rec.claim.set(true);

        // Press inside the TABLE's primary fragment (widget-local: the
        // fragment rect's content-space y equals the window y at scroll 0).
        let table_id = model.borrow().block(TABLE_BLOCK).id();
        let frag = {
            let rects = with_area(&h, root, |a| a.handle().block_rects(table_id));
            *rects.first().expect("the table placed a fragment")
        };
        let frag_page = frag.page.expect("a PAGED fragment carries its page");
        let grab =
            openapp_geo::space::Point::new(frag.rect.origin.x + 12.0, frag.rect.origin.y + 12.0);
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

        let begins = rec.begins.borrow();
        let req = begins.last().expect("the policy was consulted");
        assert_eq!(
            req.target.block_index, TABLE_BLOCK,
            "the press classified onto the table"
        );
        // Root widget at the window origin: local == window.
        assert_eq!(
            (req.target.pos.x, req.target.pos.y),
            (grab.x, grab.y),
            "`pos` stays widget-local in PAGED mode"
        );
        let (page, local) = req
            .page_pos
            .expect("a PAGED press on a card carries the card-local point");
        assert_eq!(page, frag_page, "the reported page is the fragment's page");

        // Cross-check against the widget's own card geometry: at scroll 0 the
        // card's widget-local origin IS `page_rect(page).origin`, so the
        // card-local point is exactly the press minus that origin — and it
        // lies on the (post-zoom) card canvas.
        let card = with_area(&h, root, |a| a.handle().page_rect(page).expect("card rect"));
        assert!(
            (local.x - (grab.x - card.origin.x)).abs() < 0.001
                && (local.y - (grab.y - card.origin.y)).abs() < 0.001,
            "`page_pos` is the press mapped through `page_rect(page).origin` \
             (got {local:?}, card origin {:?}, press {grab:?})",
            card.origin
        );
        assert!(
            local.x >= 0.0
                && local.x < card.size.width
                && local.y >= 0.0
                && local.y < card.size.height,
            "the card-local point lies on the post-zoom card canvas"
        );
    });
}
