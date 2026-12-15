//! **w5-140 row e — a programmatic `set_viewport` marks the SceneView of the
//! window it lives in, never another window's widget of the same id.**
//!
//! `SceneView::set_viewport` requests a self-repaint through the pending
//! widget-dirty queue from OUTSIDE any widget body (a "reset view" button, an
//! animation tick), so on `c207395f4` the entry carries no owner and every
//! window that applies the queue treats it as its own: window B's widget whose
//! id collides with the SceneView's is marked.
//!
//! # DO NOT delete / `#[ignore]` / weaken.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::space::{Committed, Local, Rect};
use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_scene::{SceneNode, SceneView, Viewport};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};

use openapp_test_worker::on_main;

/// The scene's (empty) node type.
struct Dot;

impl Renderable for Dot {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: Rect<Committed>) {}
}

impl Widget for Dot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 4.0,
            height: 4.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

impl SceneNode for Dot {
    fn paint_scene(&self, _: &mut openapp_widget::LocalPaintCtx<'_, '_>, _: Rect<Local>) {}
    fn scene_bounds(&self) -> Rect<Local> {
        Rect::new(0.0, 0.0, 4.0, 4.0)
    }
}

/// The documented wrapper shape: the arena binds the WRAPPER's id into the
/// shared SceneView (`widget_id_sink`), and the wrapper paints the view.
struct Wrap(Rc<SceneView<Dot>>);

impl Renderable for Wrap {
    fn paint(&self, ctx: &mut PaintCtx<'_>, bounds: Rect<Committed>) {
        self.0.paint(ctx, bounds);
    }
}

impl Widget for Wrap {
    // The wrapper answers its inner widget's size doors.
    fn intrinsic_size(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        self.0.intrinsic_size(ctx)
    }
    fn measure_context(
        &self,
        ctx: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        self.0.measure_context(ctx)
    }
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        self.0.taffy_style_contribution()
    }
    // The wrapper owns the same scene canvas allocation and live binding.
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        self.0.geometry()
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        self.0.mount(mount);
    }
}

/// B's widget: reads B's own signal in paint (B owns its id).
struct Reader(Signal<i32>);

impl Renderable for Reader {
    fn paint(&self, _ctx: &mut PaintCtx<'_>, _bounds: Rect<Committed>) {
        let _ = self.0.get();
    }
}

impl Widget for Reader {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 50.0,
            height: 50.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

fn tick(rt: &mut Runtime) {
    let mut spy = openapp_paint::test_support::MockPainter::default();
    rt.tick(&[], VIEWPORT, &mut spy);
}

// SEAM-TEST-TAXONOMY: cell=SIGNALS × L8; kind=finding; mechanism=a SceneView in window A (wrapper-bound id) pans programmatically, outside any widget body; window B holds its own root widget and applies the queue: B's widget stays clean; RED before w5-140 — the self-repaint enqueue carries no owner, so every applying window takes it — closed by the owner-keyed pending queue
#[test]
fn a_programmatic_pan_in_one_window_does_not_mark_another_windows_widget() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let view = Rc::new(SceneView::<Dot>::new());
            let mut rt_a = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let mut rt_b = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));
            let (id_a, _) = rt_a.arena_mut().insert(Box::new(Wrap(view.clone())));
            rt_a.set_root(id_a);
            let s_b = Signal::new(0);
            let (id_b, _) = rt_b.arena_mut().insert(Box::new(Reader(s_b.clone())));
            rt_b.set_root(id_b);
            assert_ne!(
                id_a, id_b,
                "precondition: live arenas mint process-unique ids, so the two windows' roots differ"
            );
            assert!(rt_a.arena().get(id_a).is_some(), "precondition: A's wrapper is mounted");
            tick(&mut rt_a);
            tick(&mut rt_b);
            // A programmatic pan, outside any widget body.
            view.set_viewport(Viewport::IDENTITY.panned_by(30.0, 0.0));
            openapp_signals::SignalRuntime::flush();
            rt_b.apply_pending_signal_dirty();
            let bits_b = rt_b.arena().dirty_bits_for(id_b).expect("B's root has a sidecar");
            let marked = bits_b.paint_dirty() || bits_b.layout_dirty();
            Runtime::clear_pending_signal_dirty();
            assert!(
                !marked,
                "[w5-140] a programmatic pan of window A's SceneView marked window B's widget: the \
                 self-repaint enqueue carries no owner"
            );
        });
    });
}
