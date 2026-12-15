//! **Card `w6-05b1` — a Menu's rows are its ITEMS: the RUNTIME resolves the
//! row under a press** (`openapp_widget::items`; the menu reads the item the
//! press landed on). A fixture that pressed a DETACHED Menu's own `handle`
//! (nothing resolves a row there) presses it on a runtime instead: the Menu
//! mounted as a popup at an explicit window point, a frame run (layout, the
//! preparation pass, paint), and the pointer moved onto the target before it
//! presses — the order real input arrives in.
//!
//! Input goes through the testkit's `runtime_input` door (keys reach the menu
//! through the popup body route), so a test can mix presses, arrows and Enter
//! on one mounted menu; this fixture only mounts and looks up.

#![allow(dead_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::{test_support::mock::MockPainter, Painter};
use openapp_platform::WindowId;
use openapp_widget::{OverlayOrigin, Popup, PopupAnchor, Runtime, Widget};
use openapp_widgets::Menu;

/// A window-local point (what the runtime's input takes).
pub(crate) type Point = openapp_geo::Point;
pub(crate) type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;

/// The window the menu is mounted in.
pub(crate) const VIEWPORT: Size = Size {
    width: 800.0,
    height: 600.0,
};

/// A Menu mounted as a popup on a fresh runtime.
pub(crate) struct MenuOnARuntime {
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

impl MenuOnARuntime {
    /// Mount `menu` with its panel's top-left corner at the window point
    /// `origin`, on a runtime whose window id is `seed`, and run one frame.
    pub(crate) fn mount(seed: u64, menu: Menu, origin: Point) -> Self {
        Self::mount_popup(seed, Popup::new(menu).anchor(PopupAnchor::AtPoint(origin)))
    }

    /// Mount `menu` at `origin` and run ONLY layout and the preparation pass
    /// — no painter is ever created (the runtime prepares interaction
    /// geometry before it dispatches; paint is a later, skippable pass).
    pub(crate) fn mount_unpainted(seed: u64, menu: Menu, origin: Point) -> Self {
        let mut rt = Runtime::new(WindowId::from_raw(
            NonZeroU64::new(seed).expect("a non-zero window id"),
        ));
        let root = rt.insert_dyn_scoped(Box::new(InertRoot)).0;
        rt.set_root(root);
        let _ = rt.push_popup(
            Popup::new(menu).anchor(PopupAnchor::AtPoint(origin)),
            OverlayOrigin::Window,
        );
        rt.layout(VIEWPORT);
        rt.prepare_geometry();
        Self { rt }
    }

    /// Mount an already-built popup holding a Menu (a context menu's own
    /// popup, with its dismiss policy), and run one frame.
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

    /// The topmost popup's Menu (its drained content node).
    pub(crate) fn menu_id(&self) -> WidgetId {
        let popup = self
            .rt
            .popup_stack_topmost_id()
            .expect("a popup is mounted")
            .widget_id();
        let arena = self.rt.arena();
        let mut kids = Vec::new();
        Widget::children(
            arena.get(popup).expect("the popup is in the arena"),
            &mut kids,
        );
        *kids.first().expect("the popup holds its Menu")
    }

    /// Read the topmost Menu.
    pub(crate) fn with_menu<R>(&self, f: impl FnOnce(&Menu) -> R) -> R {
        let arena = self.rt.arena();
        let menu = (arena.get(self.menu_id()).expect("the Menu is in the arena")
            as &dyn std::any::Any)
            .downcast_ref::<Menu>()
            .expect("the popup's content is a Menu");
        f(menu)
    }

    /// The Menu's committed window-local rect.
    pub(crate) fn bounds(&self) -> Rect {
        self.rt
            .bounds_for_test_support()
            .get(self.menu_id())
            .expect("the Menu is laid out")
    }

    /// The centre of row `row`'s band (`Menu::row_anchor_rect`, the menu's
    /// one row geometry) in window coordinates.
    pub(crate) fn row_center(&self, row: usize) -> Point {
        let bounds = self.bounds();
        let band = self
            .with_menu(|m| m.row_anchor_rect(row))
            .unwrap_or_else(|| panic!("the menu has no row {row}"));
        Point::new(
            bounds.origin.x + band.origin.x + band.size.width / 2.0,
            bounds.origin.y + band.origin.y + band.size.height / 2.0,
        )
    }

    // w6-05b1 (the w6-06b4 ruling): input goes through the testkit's
    // `runtime_input` door (`hover`, `press`, `press_button`, `key`).
}
