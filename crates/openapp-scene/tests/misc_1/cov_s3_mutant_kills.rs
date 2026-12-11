//! §3.3 MUTATION-KILL witnesses for `scene_view.rs`.
//!
//! Authored to KILL specific surviving mutants found by a scoped
//! `cargo mutants --file crates/openapp-scene/src/scene_view.rs` run.
//! Each test is pure-logic (no Skia / no pixel readback) so it runs in
//! the fast baseline subset, and each pins a behavior a real-world bug
//! would break — not just the mutant. All GREEN at HEAD.
//!
//! Survivors targeted here:
//!   - `with_nodes -> Default::default()`            (138:9)
//!   - `pan_by with ()`                              (241:9)
//!   - `zoom_at with ()`                             (250:9)
//!   - `delete - in zoom_at` (focal negation, ×2)   (252:40, 252:50)
//!   - `* -> + | /` in clamp_zoom's rebuild (b,c,d)  (341:39, :51, :63)
//!   - `layout -> Default::default()`                (356:9)
//!   - `is_focusable -> false`                       (483:9)
//!   - `children -> ()`                              (498:9)
//!   - `type_name -> "" | "xyzzy"`                   (502:9)

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use common::{on_main, RectNode};

use std::cell::Cell;
use std::rc::Rc;

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size, WidgetId};
use openapp_platform::{EventResult, Modifiers, MouseButton, UiEvent};
use openapp_scene::{SceneNode, SceneView};
use openapp_signals::SignalScope;
use openapp_widget::{EventCtx, InterceptionStack, PaintCtx, Renderable, Widget, WidgetArena};

const TOL: f32 = 1e-4;

// ─────────────────────────────────────────────────────────────────────
// with_nodes — KILL `with_nodes -> Default::default()` (138:9)
//
// `Default::default()` (== `SceneView::new()`) yields an EMPTY view, so
// node_count would be 0 and the hit-test would miss. We assert the
// passed-in nodes actually populate the view.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mutation-kill; mechanism=with_nodes-stores-the-passed-nodes
#[test]
fn with_nodes_actually_stores_the_nodes() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::with_nodes(vec![
                RectNode::rect(0.0, 0.0, 10.0, 10.0),
                RectNode::rect(100.0, 100.0, 10.0, 10.0),
            ]),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert_eq!(
            view.node_count(),
            2,
            "with_nodes must populate the inline buffer with the 2 nodes; \
             Default::default() would yield an empty SceneView"
        );
        // And the nodes are the REAL ones (hit-test reaches the second).
        assert_eq!(
            view.hit_test_window_point(Point::new(105.0, 105.0)),
            Some(1),
            "the second supplied node must be present and hit-testable"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// pan_by — KILL `pan_by with ()` (241:9)
//
// Replacing the body with `()` leaves the viewport at identity. We pin
// that pan_by composes the requested translation onto the translation
// columns (e, f) and leaves the scale untouched.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mutation-kill; mechanism=pan_by-mutates-translation
#[test]
fn pan_by_translates_the_viewport() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        let before = view.viewport_peek().to_affine().as_array();
        assert_eq!(before[4], 0.0);
        assert_eq!(before[5], 0.0);

        view.pan_by(37.0, -11.0);

        let after = view.viewport_peek().to_affine().as_array();
        // Identity viewport ∘ translate(37,-11) → e=37, f=-11.
        assert!(
            (after[4] - 37.0).abs() <= TOL,
            "pan_by(37,-11) must move the e (x-translate) column to 37; got {}",
            after[4]
        );
        assert!(
            (after[5] - (-11.0)).abs() <= TOL,
            "pan_by(37,-11) must move the f (y-translate) column to -11; got {}",
            after[5]
        );
        // Scale unchanged (still identity 1.0).
        assert!((after[0] - 1.0).abs() <= TOL && (after[3] - 1.0).abs() <= TOL);
    });
}

// ─────────────────────────────────────────────────────────────────────
// zoom_at — KILL `zoom_at with ()` (250:9) and the two focal negations
// `delete - in zoom_at` (252:40 = -focal.x, 252:50 = -focal.y).
//
// (1) The "() body" mutant leaves identity → scale stays 1.0. We zoom by
//     2.0 about the ORIGIN (focal = (0,0)) so the focal negations are
//     immaterial here and only the scale-change is asserted → kills 250.
// (2) The negation mutants change `translate(-focal) ` to `translate(focal)`.
//     The defining property of zoom-about-a-point is that the SCREEN focal
//     point is the FIXED point of the resulting transform. With a non-origin
//     focal, dropping a negation moves the fixed point, so the focal no
//     longer maps to itself → kills 252:40 / 252:50.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mutation-kill; mechanism=zoom_at-changes-scale
#[test]
fn zoom_at_origin_changes_scale() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert!((view.viewport_peek().to_affine().as_array()[0] - 1.0).abs() <= TOL);
        // Zoom in by 2.0 about the origin (well within [0.1, 10]).
        view.zoom_at(Point::new(0.0, 0.0), 2.0);
        let s = view.viewport_peek().to_affine().as_array()[0];
        assert!(
            (s - 2.0).abs() <= TOL,
            "zoom_at(origin, 2.0) must set the scale to 2.0; a no-op body would \
             leave it at 1.0; got {s}"
        );
    });
}

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mutation-kill; mechanism=zoom_at-keeps-nonorigin-focal-fixed
#[test]
fn zoom_at_keeps_nonorigin_focal_point_fixed() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        let focal = Point::new(80.0, 40.0);
        // Factor 2.0 from identity → result scale 2.0, in-band (no clamp).
        view.zoom_at(focal, 2.0);

        let aff = view.viewport_peek().to_affine();
        // The focal screen point maps to itself under the new transform —
        // i.e. it is the FIXED point of the zoom. Drop either focal
        // negation and the fixed point shifts off `focal`.
        let mapped = aff.transform_point(
            aff.invert()
                .expect("non-singular post-zoom viewport")
                .transform_point(focal),
        );
        // The above is a trivial round-trip; the load-bearing check is that
        // the focal is the fixed point of the *scale-about-focal* transform.
        // Construct the expected screen position of the focal directly: for a
        // correct zoom-about-focal, screen(focal) == focal.
        let arr = aff.as_array();
        // screen = scale * focal + translate; for zoom-about-focal the
        // translate column must be (1-scale)*focal so the focal is fixed.
        let expect_e = (1.0 - arr[0]) * focal.x;
        let expect_f = (1.0 - arr[3]) * focal.y;
        assert!(
            (arr[4] - expect_e).abs() <= 1e-2,
            "zoom_at must translate by (1-scale)*focal.x so the focal x stays \
             fixed; dropping the -focal.x negation breaks this. got e={}, want {}",
            arr[4],
            expect_e
        );
        assert!(
            (arr[5] - expect_f).abs() <= 1e-2,
            "zoom_at must translate by (1-scale)*focal.y so the focal y stays \
             fixed; dropping the -focal.y negation breaks this. got f={}, want {}",
            arr[5],
            expect_f
        );
        // Sanity: the round-trip identity holds (guards a degenerate vp).
        assert!((mapped.x - focal.x).abs() <= 1e-2 && (mapped.y - focal.y).abs() <= 1e-2);
    });
}

// NOTE: the former `clamp_zoom_scales_b_c_d_columns_by_factor` mutation-kill
// test was removed in the viewport collapse — it fed `set_viewport` an
// anisotropic, sheared `Affine` to exercise `clamp_zoom`'s column rebuild.
// Both are gone: `set_viewport` takes a typed `Viewport` (no anisotropy/shear
// can be expressed) and `clamp_zoom` no longer exists. The zoom clamp is now
// `Zoom::new`, covered by `viewport.rs` unit tests.

// NOTE: `layout -> Default::default()` (356:9) is NOT killed here. Killing
// it requires constructing a `LayoutCtx`, which takes a `&mut
// taffy::TaffyTree` — and `taffy` is `pub(crate)` in `openapp-widget`,
// reachable only by adding a dev-dep this task forbids. The mutant is a
// benign sizing default (Size::ZERO vs the offered max) and is left as a
// documented survivor rather than expand the dependency surface.

// ─────────────────────────────────────────────────────────────────────
// is_focusable — KILL `is_focusable -> false` (483:9)
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mutation-kill; mechanism=sceneview-is-focusable
#[test]
fn sceneview_is_focusable() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert!(
            view.is_focusable(),
            "SceneView accepts keyboard focus (arrow-pan / +/- zoom routing)"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// type_name — KILL `type_name -> "" | "xyzzy"` (502:9)
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mutation-kill; mechanism=sceneview-type-name
#[test]
fn sceneview_type_name_is_stable() {
    on_main(|| {
        let view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        assert_eq!(
            view.type_name(),
            "SceneView",
            "Widget::type_name must report the canonical \"SceneView\" string"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// children / register_children — the canvas contract (leaf at the arena
// layer). The historical mutation-kill here asserted `children` yields
// the drained node ids; under the collapsed single-shape contract an
// empty `children` IS the correct body (the `ListView`/`Tree` idiom),
// so that kill retired with the drain. The load-bearing replacement:
// registration must contribute ZERO arena nodes — a resurrected drain
// (the old `insert_dyn`-per-node body) is killed by the arena staying
// empty.
// ─────────────────────────────────────────────────────────────────────

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mutation-kill; mechanism=registration-contributes-zero-arena-nodes
#[test]
fn registration_contributes_zero_arena_nodes() {
    on_main(|| {
        let mut view: crate::common::SceneFixture<RectNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RectNode::rect(0.0, 0.0, 10.0, 10.0));
        view.push(RectNode::rect(20.0, 20.0, 10.0, 10.0));

        // Drive arena registration directly (the runtime would do this via
        // insert_dyn → register_children).
        let mut arena = WidgetArena::new();
        view.register_children(&mut arena);

        let mut out: Vec<WidgetId> = Vec::new();
        view.children(&mut out);
        assert!(
            out.is_empty(),
            "SceneView is a leaf at the arena layer: children() must stay \
             empty — a resurrected node drain would report drained ids here"
        );
        assert_eq!(
            view.node_count(),
            2,
            "the inline buffer must survive registration intact"
        );
    });
}

// ─────────────────────────────────────────────────────────────────────
// handle MouseDown arm — KILL `delete match arm UiEvent::MouseDown{..}`
// (437:13).
//
// Deleting the arm makes `handle` fall through to `_ => Ignored` and
// NEVER forward. A node that records it ran + returns a distinctive
// result pins both the forward AND the propagation. (Mirrors the
// existing seam-gate #11 file, replicated here so this kill lands in
// THIS file's target set.)
// ─────────────────────────────────────────────────────────────────────

struct RecordingNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    handled: Rc<Cell<bool>>,
    result: EventResult,
}

impl Renderable for RecordingNode {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RecordingNode {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.bounds.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}
impl SceneNode for RecordingNode {
    fn handle_scene(
        &self,
        _ctx: &mut EventCtx<'_>,
        _ev: &UiEvent<openapp_geo::space::Local>,
    ) -> EventResult {
        self.handled.set(true);
        self.result
    }

    fn paint_scene(
        &self,
        _ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
    }

    fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        self.bounds
    }
    fn scene_transform(&self) -> Affine {
        Affine::IDENTITY
    }
}

// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mutation-kill; mechanism=handle-forwards-mousedown-to-hit-node
#[test]
fn handle_forwards_left_mousedown_to_hit_node() {
    on_main(|| {
        let handled = Rc::new(Cell::new(false));
        let view: crate::common::SceneFixture<RecordingNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RecordingNode {
            bounds: Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: 50.0,
                    height: 50.0,
                },
            },
            handled: Rc::clone(&handled),
            // Distinctive: Handled, so the `_ => Ignored` fall-through would
            // also be caught — but the load-bearing kill is the arm itself.
            result: EventResult::Handled,
        });

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let ev = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(25.0, 25.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let result = view.handle(&mut ctx, &ev);

        assert!(
            handled.get(),
            "the Left MouseDown arm must forward to the hit node's handle; \
             deleting the arm falls through to `_ => Ignored` and never forwards"
        );
        assert_eq!(
            result,
            EventResult::Handled,
            "handle must propagate the hit node's EventResult (Handled here)"
        );
    });
}

// Belt-and-suspenders: a MouseDown that MISSES every node returns Ignored
// (the arm still runs but yields Ignored on a miss — also exercises the arm).
// SEAM-TEST-TAXONOMY: cell=D1×L6; kind=mutation-kill; mechanism=handle-miss-returns-ignored
#[test]
fn handle_miss_returns_ignored() {
    on_main(|| {
        let handled = Rc::new(Cell::new(false));
        let view: crate::common::SceneFixture<RecordingNode> = crate::common::SceneFixture::new(
            SceneView::new(),
            openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
        );
        view.push(RecordingNode {
            bounds: Rect {
                origin: Point::new(0.0, 0.0),
                size: Size {
                    width: 10.0,
                    height: 10.0,
                },
            },
            handled: Rc::clone(&handled),
            result: EventResult::Handled,
        });

        let scope = SignalScope::new();
        let mut interception = InterceptionStack::new();
        let mut focus_request = openapp_widget::DispatchEffects::default();
        let mut ctx = EventCtx::new(&scope, &mut interception, &mut focus_request);
        let ev = openapp_platform::input_recipe::MouseDown {
            pos: Point::new(500.0, 500.0),
            button: MouseButton::Left,
            modifiers: Modifiers::NONE,
            click_count: 1,
        }
        .build();
        let result = view.handle(&mut ctx, &ev);

        assert_eq!(
            result,
            EventResult::Ignored,
            "a missing MouseDown is Ignored"
        );
        assert!(
            !handled.get(),
            "no node was hit, so none should have handled"
        );
    });
}
