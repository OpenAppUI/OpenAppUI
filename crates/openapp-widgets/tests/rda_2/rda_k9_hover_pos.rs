//! **K9 (Chip B3) — `DocHoverTarget::pos` carries the pointer position.**
//!
//! The E2 hover reporter classifies WHAT the pointer is over (block / cell /
//! table-edge). Before this card it carried no coordinate, so a consumer
//! painting table hover-affordance buttons (add-column / add-row chrome) could
//! not re-tint the button UNDER the cursor — it knew the boundary band was hot
//! but not where along it the pointer sat. `DocHoverTarget::pos` closes that:
//! the pointer position in the SAME widget-LOCAL space as
//! [`DocDragRequest::target`], refreshed on every real pointer move (G60).
//!
//! # Band-aid immunity (AP#15)
//!
//! 1. **Tracks the pointer** — sweeping the cursor rightward across the table
//!    (each step a distinct classification: cell centre → boundary band →
//!    next cell) makes the published `pos.x` MONOTONE, and — at a widget whose
//!    window origin is `(0,0)`, where widget-local == window — EXACTLY the
//!    injected window x (the space conversion is the identity there).
//! 2. **Widget-local space, not window space** — at a widget OFFSET from the
//!    window origin (wrapped in a padded container), the published `pos` for a
//!    point equals the point MINUS the widget's window origin, i.e. it AGREES
//!    with the coordinate a [`DocDragRequest`] reports for the SAME press
//!    point (the proven widget-local seam), and DISAGREES with the raw window
//!    point. A lazy "store the window position" greens neither arm.
//! 3. **Classification untouched** — adding `pos` perturbs none of the
//!    model-vocabulary fields: a cell-centre hover still reports the table
//!    block + `cell == (0,0)` + no edge + no resize handle.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `pos` field / its fill re-REDs 1-3 at the compile step (the
//! field vanishes); with the field present but filled from the raw window
//! `pos` (skipping the `- bounds.origin` widget-local map), arm 2 re-REDs
//! (the offset harness disagrees with `DocDragRequest::target`).
//!
//! # DO NOT
//!
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken /
//! invert its assertions.

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use openapp_geo::{Insets, Point, Rect, Size, WidgetId};
use openapp_model::CellAddr;
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::SignalRuntime;
use openapp_text::{BlockId, DocCaret, RichDocModel};
use openapp_widget::WidgetApp;
use openapp_widgets::{
    container, rich_doc_area_shared, ChromeZ, DocBlockKind, DocChromeLayer, DocDragRequest,
    DocHoverReporter, RichDocArea,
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

fn model_with_table(rows: u32, cols: u32) -> openapp_text::SharedRichDocModel {
    let mut m = RichDocModel::new();
    m.insert_table_block(DocCaret::start(), rows, cols);
    openapp_text::SharedRichDocModel::new(m)
}

/// A claim-only chrome layer that records every `begin` request and DECLINES
/// (so the press runs its normal course — we only read the recorded
/// widget-local point). w7-21b: a NAMED `DocChromeLayer` through
/// `chrome_layer`. Its rect is
/// the original table's fragment band grown by a TEST-side reach (presses here
/// land on rows and edges). Neighboring paragraph instances are not this layer.
#[derive(Default)]
struct Recorder {
    begins: RefCell<Vec<DocDragRequest>>,
}
struct RecorderPolicy {
    recorder: Rc<Recorder>,
    table: BlockId,
}
type LocalRect = openapp_geo::space::Rect<openapp_geo::space::Local>;
impl DocChromeLayer for RecorderPolicy {
    fn z(&self) -> ChromeZ {
        ChromeZ::Overlay
    }
    fn rect(&self, ctx: &openapp_widgets::ChromeAnchor) -> Option<LocalRect> {
        let openapp_widgets::ChromeAnchor::Fragment(ctx) = ctx else {
            return None;
        };
        if ctx.block != self.table {
            return None;
        }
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
        self.recorder.begins.borrow_mut().push(req.clone());
        false
    }
}

/// Root == the RichDocArea (window origin `(0,0)` → widget-local == window).
fn harness_at_origin(
    model: openapp_text::SharedRichDocModel,
    reporter: DocHoverReporter,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let app = WidgetApp::new(move || {
        WidgetApp::root(
            rich_doc_area_shared(model.clone())
                .font_size(16.0)
                .with_hover_reporter(reporter.clone()),
        )
    });
    boot(app)
}

/// Root == a container with `pad` uniform padding → the RichDocArea's window
/// origin is `(pad, pad)`, so widget-local ≠ window.
fn harness_offset(
    model: openapp_text::SharedRichDocModel,
    reporter: DocHoverReporter,
    recorder: Rc<Recorder>,
    pad: f32,
) -> (HeadlessHarness<WidgetApp>, WidgetId) {
    let table = model.borrow_untracked().block(TABLE_BLOCK).id();
    let app = WidgetApp::new(move || {
        let area = rich_doc_area_shared(model.clone())
            .font_size(16.0)
            .with_hover_reporter(reporter.clone())
            .chrome_layer(RecorderPolicy {
                recorder: Rc::clone(&recorder),
                table,
            });
        WidgetApp::root(container().padding(Insets::uniform(pad)).body(area))
    });
    boot(app)
}

fn boot(app: WidgetApp) -> (HeadlessHarness<WidgetApp>, WidgetId) {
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
    // The RichDocArea is the deepest RichDocArea in the tree — walk to it.
    let root = h
        .app()
        .runtime(WindowId::MAIN)
        .expect("MAIN runtime")
        .root()
        .expect("root set");
    let rda = {
        h.app()
            .runtime(h.window_id())
            .expect("receiving runtime")
            .find(openapp_platform::query::Query::of::<RichDocArea>().in_subtree(root))
            .first()
            .copied()
    }
    .expect("a RichDocArea in the tree");
    (h, rda)
}

fn with_area<R>(
    h: &HeadlessHarness<WidgetApp>,
    rda: WidgetId,
    f: impl FnOnce(&RichDocArea) -> R,
) -> R {
    let runtime = h.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let arena = runtime.arena();
    let area = (arena.get(rda).expect("rda present") as &dyn Any)
        .downcast_ref::<RichDocArea>()
        .expect("id is a RichDocArea");
    f(area)
}

/// Window-absolute rect of table cell (row, col).
fn cell_rect(h: &HeadlessHarness<WidgetApp>, rda: WidgetId, row: u32, col: u32) -> Rect {
    let rect = with_area(h, rda, |a| {
        a.table_cell_rect_for_test(TABLE_BLOCK, row, col)
    })
    .expect("table cell rect published");
    // The existing accessor already stamps bounds.origin into these values.
    // This translation-only native fixture must not add the owner origin twice.
    openapp_geo::Rect::new(
        rect.origin.x,
        rect.origin.y,
        rect.size.width,
        rect.size.height,
    )
}

fn center(r: Rect) -> Point {
    openapp_geo::space::Point::new(
        r.origin.x + r.size.width / 2.0,
        r.origin.y + r.size.height / 2.0,
    )
}

fn press(h: &mut HeadlessHarness<WidgetApp>, pos: Point) {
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
    SignalRuntime::flush();
}

// ─────────────────────────────────────────────────────────────────────────
// Witness 1 — pos tracks the pointer (monotone; exact under the identity map).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn hover_pos_tracks_pointer_across_horizontal_sweep() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = model_with_table(2, 2);
        let (mut h, rda) = harness_at_origin(model, reporter.clone());

        let c00 = cell_rect(&h, rda, 0, 0);
        let y = center(c00).y;
        let boundary_x = c00.origin.x + c00.size.width;
        // Three window points, each a DISTINCT classification, strictly
        // increasing in x: cell (0,0) interior → column-0 boundary band →
        // cell (0,1) interior.
        let sweep = [
            openapp_geo::space::Point::new(c00.origin.x + c00.size.width / 2.0, y),
            openapp_geo::space::Point::new(boundary_x - 1.0, y),
            openapp_geo::space::Point::new(center(cell_rect(&h, rda, 0, 1)).x, y),
        ];

        let mut last_x = f32::NEG_INFINITY;
        for p in sweep {
            {
                let __w606_input_0 = &mut h;
                let __w606_input_1 = p;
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
            let t = reporter.target().expect("a live target over the table");
            // Identity space (widget origin (0,0)): pos == the injected point.
            assert_eq!(
                (t.pos.x, t.pos.y),
                (p.x, p.y),
                "at a widget rooted at the window origin, pos is the injected \
                 window point exactly (the space conversion is the identity)"
            );
            assert!(
                t.pos.x > last_x,
                "pos.x is monotone across the rightward sweep (was {last_x}, \
                 now {})",
                t.pos.x
            );
            last_x = t.pos.x;
        }
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Witness 2 — pos is WIDGET-LOCAL: it agrees with DocDragRequest::target for the
// same press point, and disagrees with the raw window point (offset harness).
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn hover_pos_is_widget_local_and_matches_drag_request() {
    on_main(|| {
        const PAD: f32 = 40.0;
        let reporter = DocHoverReporter::new();
        let recorder = Rc::new(Recorder::default());
        let model = model_with_table(2, 2);
        let (mut h, rda) = harness_offset(model, reporter.clone(), Rc::clone(&recorder), PAD);

        // A window-absolute cell centre (well clear of PAD, so window ≠ local).
        let p = center(cell_rect(&h, rda, 0, 0));
        assert!(
            p.x > PAD + 1.0 && p.y > PAD + 1.0,
            "precondition: the press point is offset from the window origin"
        );

        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p;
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
        let target = reporter.target().expect("a live target");
        assert_eq!(
            target.cell,
            Some(CellAddr::new(0, 0)),
            "offset fixture really points at the requested native cell"
        );
        let hover_pos = target.pos;
        let owner = h.widget_bounds(rda).expect("native editor allocation");
        assert_eq!(
            (hover_pos.x, hover_pos.y),
            (p.x - owner.origin.x, p.y - owner.origin.y),
            "the actual owner translation is applied once"
        );

        press(&mut h, p);
        let drag_pos = {
            let begins = recorder.begins.borrow();
            assert_eq!(begins.len(), 1, "the drag policy was consulted once");
            begins[0].target.pos
        };

        // The space cross-check: both seams speak the SAME widget-local point.
        assert_eq!(
            hover_pos, drag_pos,
            "DocHoverTarget::pos agrees with DocDragRequest::target for the same \
             point — one widget-local convention"
        );
        // And it is NOT the raw window point (PAD ≠ 0).
        assert_ne!(
            (hover_pos.x, hover_pos.y),
            (p.x, p.y),
            "pos is widget-LOCAL, not the window point (a window-space store \
             would fail this)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────────
// Witness 3 — regression: the classification fields are untouched by `pos`.
// ─────────────────────────────────────────────────────────────────────────
#[test]
fn hover_pos_leaves_cell_classification_unchanged() {
    on_main(|| {
        let reporter = DocHoverReporter::new();
        let model = model_with_table(2, 2);
        let (mut h, rda) = harness_at_origin(model.clone(), reporter.clone());

        let p = center(cell_rect(&h, rda, 0, 0));
        {
            let __w606_input_0 = &mut h;
            let __w606_input_1 = p;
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
        let t = reporter.target().expect("a live target over the table");
        assert_eq!(t.block_index, TABLE_BLOCK);
        assert_eq!(t.block_kind, DocBlockKind::Table);
        assert_eq!(t.block_id, model.borrow().block(TABLE_BLOCK).id());
        assert_eq!(t.cell, Some(CellAddr::new(0, 0)));
        assert_eq!(t.object, None);
        assert_eq!(t.table_edge, None, "a cell CENTRE is off every edge band");
        assert_eq!(t.block_edge, None);
        assert_eq!(t.resize_corner, None);
        // pos rides along at the identity space.
        assert_eq!((t.pos.x, t.pos.y), (p.x, p.y));
    });
}
