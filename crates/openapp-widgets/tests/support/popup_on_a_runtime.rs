//! **Card `w6-05b1` — a popup list's rows are its ITEMS: the RUNTIME resolves
//! the row under the pointer** (`openapp_widget::items`; the list reads the
//! item the pointer is on). A fixture that moved the pointer through a
//! DETACHED list body's own `handle` (nothing resolves a row there) drives it
//! on a runtime instead: the body mounted as a popup at an explicit window
//! point and a frame run (layout, the preparation pass, paint); the pointer
//! moves, presses and releases through the testkit's `runtime_input` door.
//! (`menu_on_a_runtime` is the Menu's own sibling.)

#![allow(dead_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_widget::{OverlayOrigin, Popup, PopupAnchor, Runtime, Widget};

/// A window-local point (what the runtime's input takes).
pub(crate) type Point = openapp_geo::Point;
pub(crate) type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

/// The window the popup is mounted in.
pub(crate) const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// A window point well outside any popup this fixture mounts near the
/// window's top-left corner.
pub(crate) fn far_away() -> Point {
    Point::new(780.0, 580.0)
}

/// A popup body mounted on a fresh runtime.
pub(crate) struct PopupOnARuntime {
    pub(crate) rt: Runtime,
}

/// Inert root so the runtime has a connected tree under the popup.
struct InertRoot;
impl openapp_widget::Renderable for InertRoot {
    fn paint(&self, _ctx: &mut openapp_widget::PaintCtx<'_>, _bounds: Rect) {}
}
impl Widget for InertRoot {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(VIEWPORT))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "InertRoot"
    }
}

impl PopupOnARuntime {
    /// Mount `body` as a popup with its top-left corner at the window point
    /// `origin`, on a runtime whose window id is `seed`, and run one frame.
    pub(crate) fn mount<W: Widget + 'static>(seed: u64, body: W, origin: Point) -> Self {
        Self::mount_popup(seed, Popup::new(body).anchor(PopupAnchor::AtPoint(origin)))
    }

    /// Mount an already-built popup, and run one frame.
    pub(crate) fn mount_popup(seed: u64, popup: Popup) -> Self {
        let mut rt = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(seed).expect("a non-zero window id"),
        ));
        let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
        rt.set_root(root);
        let _ = rt.push_popup(popup, OverlayOrigin::Window);
        let mut me = Self { rt };
        me.frame();
        me
    }

    /// One full frame (no events): reconciles, layout, preparation, paint.
    /// Returns the frame's recorded paint.
    pub(crate) fn frame(&mut self) -> MockPainter {
        let mut painter = MockPainter::new();
        self.rt
            .tick(&[], VIEWPORT, &mut painter as &mut dyn Painter);
        painter
    }

    /// The topmost popup's body (its drained content node).
    pub(crate) fn body_id(&self) -> WidgetId {
        let popup = self
            .rt
            .popup_stack_topmost_id()
            .expect("a popup is mounted")
            .widget_id();
        let mut kids = Vec::new();
        Widget::children(
            self.rt
                .arena()
                .get(popup)
                .expect("the popup is in the arena"),
            &mut kids,
        );
        *kids.first().expect("the popup holds its body")
    }

    /// Read the topmost popup's body as a `W`.
    pub(crate) fn with_body<W: 'static, R>(&self, f: impl FnOnce(&W) -> R) -> R {
        let arena = self.rt.arena();
        let body = (arena.get(self.body_id()).expect("the body is in the arena")
            as &dyn std::any::Any)
            .downcast_ref::<W>()
            .expect("the popup's content is the requested type");
        f(body)
    }

    /// The body's committed window-local rect.
    pub(crate) fn bounds(&self) -> Rect {
        self.rt
            .bounds_for_test_support()
            .get(self.body_id())
            .expect("the body is laid out")
    }

    /// The window point `(dx, dy)` from the body's top-left corner.
    pub(crate) fn at(&self, dx: f32, dy: f32) -> Point {
        let b = self.bounds();
        Point::new(b.origin.x + dx, b.origin.y + dy)
    }

    // w6-05b1 (the w6-06b4 ruling): input goes through the testkit's
    // `runtime_input` door.
}
