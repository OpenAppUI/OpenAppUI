//! ╔══════════════════════════════════════════════════════════════════════════╗
//! ║  INTENTIONAL RED — release-candidate review (2026-10-29),                ║
//! ║  `SceneView::set_nodes` inside a paint body spins a frame per frame.     ║
//! ╚══════════════════════════════════════════════════════════════════════════╝
//!
//! Gap: `SceneView::set_nodes` now requests the mounted view's own repaint
//! (`request_self_repaint`). The wrapper pattern the P4.17-fix1 rustdoc taught
//! — project the model into `Vec<N>` in the wrapper's `paint` and call
//! `set_nodes` before forwarding to `SceneView::paint` — therefore owes a NEW
//! frame from inside every frame: a steady-state app with one such wrapper
//! never idles. The new `paint_nodes` door avoids it, but nothing stops the
//! old pattern, and no in-repo caller pins it.
//!
//! What this pins: a `set_nodes` performed while the view is being painted
//! marks nothing dirty for the next frame (the mounted canvas owes no paint
//! after a paint-time projection), while the projection itself still paints.
//!
//! Greens when a paint-time `set_nodes` no longer requests a frame (fix plan:
//! "SceneView paint-time projection"). DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::space::Rect;
use openapp_geo::Size;
use openapp_scene::SceneView;
use openapp_signals::SignalRuntime;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

#[allow(unused_imports)]
use crate::common;
use common::{on_main, RectNode};

/// The documented wrapper shape: projects the "model" in paint, then forwards.
struct ProjectingWrapper {
    view: Rc<SceneView<RectNode>>,
    paints: Rc<Cell<u32>>,
}

impl Renderable for ProjectingWrapper {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<openapp_geo::space::Committed>) {
        self.paints.set(self.paints.get() + 1);
        self.view
            .set_nodes(vec![RectNode::rect(10.0, 10.0, 40.0, 40.0)]);
        self.view.paint(ctx, bounds);
    }
}

impl Widget for ProjectingWrapper {
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.view.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.view.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.view.taffy_style_contribution()
    }
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.view.geometry()
    }
    fn mount(&self, ctx: &openapp_widget::MountCtx<'_>) {
        self.view.mount(ctx);
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

const RAW_WINDOW: u64 = 0x5CE9;
const SIZE: Size = Size {
    width: 200.0,
    height: 200.0,
};

fn tick(runtime: &mut Runtime) {
    let mut painter = openapp_paint::test_support::MockPainter::default();
    runtime.tick(&[], SIZE, &mut painter);
}

#[test]
fn a_paint_time_set_nodes_projection_owes_no_further_frame() {
    on_main(|| {
        let window = openapp_platform::WindowId::from_raw(NonZeroU64::new(RAW_WINDOW).unwrap());
        let mut runtime = Runtime::new(window);
        let view = Rc::new(SceneView::new());
        let paints = Rc::new(Cell::new(0));
        let (id, _) = runtime.arena_mut().insert(Box::new(ProjectingWrapper {
            view: view.clone(),
            paints: paints.clone(),
        }));
        runtime.set_root(id);
        let _ = SignalRuntime::take_pending_widget_dirty_for(RAW_WINDOW);

        tick(&mut runtime);
        assert!(
            paints.get() >= 1,
            "non-vacuity: the wrapper painted (and projected) on the first frame"
        );
        assert_eq!(
            view.node_count(),
            1,
            "non-vacuity: the paint-time projection reached the view"
        );

        let owed: Vec<_> = SignalRuntime::take_pending_widget_dirty_for(RAW_WINDOW)
            .into_iter()
            .filter(|(widget, _)| *widget == id)
            .collect();
        assert!(
            owed.is_empty(),
            "a set_nodes performed INSIDE paint must not mark the canvas dirty for the next frame \
             (RED at HEAD: set_nodes requests a self-repaint, so the projecting wrapper never idles); owed {owed:?}"
        );
        assert!(
            !SignalRuntime::owner_has_pending_paint(RAW_WINDOW),
            "the window owes no paint after a paint-time projection"
        );
    });
}
