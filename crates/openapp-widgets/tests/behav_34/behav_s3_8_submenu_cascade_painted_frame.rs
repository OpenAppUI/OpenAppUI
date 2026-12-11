//! ARCH §3.8 — v0.2 submenu cascade PAINTED-FRAME smoke (real Skia pixels).
//!
//! The through-runtime behavioural coverage
//! (`behav_s3_8_submenu_cascade.rs`) drives `Runtime::tick` with a
//! `MockPainter` and asserts the child popup's committed BOUNDS at the
//! pixel-exact cascade anchor. This companion honours the house
//! UI-verify idiom (render REAL pixels + LOOK): it mounts the parent
//! `Menu` as a real `Popup<Menu>` overlay (confined to the left of the
//! window), clicks the submenu row through the real `HeadlessHarness`
//! dispatch + Skia paint pipeline, and asserts the child menu paints
//! into the region to the RIGHT of the parent — where nothing painted
//! before the click.
//!
//! P4.28 BINDING: painted-frame widget tests drive through
//! `HeadlessHarness::tick`, never a hand-built `PaintCtx`. macOS-gated
//! (Skia raster surface).

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_widget::{PaintCtx, Popup, PopupAnchor, Renderable, Widget, WidgetApp};
use openapp_widgets::Menu;

/// Window big enough to hold the 200px parent menu AND its 200px child
/// cascading to the right.
const WINDOW_SIZE: Size = Size {
    width: 480.0,
    height: 160.0,
};

/// Deterministic background the root leaf fills — the "background" the
/// pixel assertions compare against.
const BG: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

const ROW_H: f32 = 24.0;
const MENU_W: f32 = 200.0;
/// Parent popup anchor (window-local).
const PARENT_X: f32 = 20.0;
const PARENT_Y: f32 = 20.0;

/// Root leaf that fills the whole viewport with `BG` so the framebuffer
/// background is deterministic (independent of partial-repaint clear
/// semantics).
struct BgLeaf;
impl Renderable for BgLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &Paint::Solid(Color::rgba(BG[0], BG[1], BG[2], BG[3])),
        );
    }
}
impl Widget for BgLeaf {
    fn taffy_style_contribution(&self) -> Option<openapp_widget::TaffyStyleContribution> {
        Some(openapp_widget::TaffyStyleContribution::IntrinsicFill)
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BgLeaf"
    }
}

fn parent_menu() -> Menu {
    Menu::new(vec![
        MenuItem::item("Top-Alpha", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_s3_8_submenu_cascade_painted_frame.rs:72", openapp_signals::Event::new()),
        MenuItem::submenu(MenuDef::new(
            "More",
            vec![
                MenuItem::item("Deep-One", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_s3_8_submenu_cascade_painted_frame.rs:76", openapp_signals::Event::new()),
                MenuItem::item("Deep-Two", None, "u48.fixture.crates.openapp-widgets.tests.behav_34.behav_s3_8_submenu_cascade_painted_frame.rs:77", openapp_signals::Event::new()),
            ],
        )),
    ])
}

#[test]
fn submenu_cascade_paints_child_menu_to_the_right() {
    common::on_main(|| {
        let app = WidgetApp::new(|| WidgetApp::root(BgLeaf));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Mount the parent menu as a real Popup<Menu> overlay anchored at
        // (20,20) — the production menu-dropdown shape (D4 BINDING).
        let parent: Popup = Popup::new(parent_menu())
            .anchor(PopupAnchor::AtPoint(Point::new(PARENT_X, PARENT_Y)))
            .dismiss_on_outside_click(true)
            .dismiss_on_escape(true);
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("main runtime")
            .push_popup(parent, openapp_widget::OverlayOrigin::Window);

        // Paint the parent overlay (records its last_paint_bounds).
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Region to the RIGHT of the parent menu, where the child will
        // cascade: child left = parent right (20 + 200 = 220), child top
        // = parent top + row 1 * 24 = 20 + 24 = 44, two child rows → 48.
        let right_x_min = (PARENT_X + MENU_W + 8.0) as u32; // 228
        let right_x_max = WINDOW_SIZE.width as u32; // 480
        let child_y_min = (PARENT_Y + ROW_H) as u32; // 44
        let child_y_max = (PARENT_Y + ROW_H * 3.0) as u32; // 92

        let before = harness.region_has_non_background_pixel(
            right_x_min,
            child_y_min,
            right_x_max,
            child_y_max,
            BG,
            8,
        );
        assert!(
            !before,
            "pre-click: the region right of the parent menu must be the \
             flat BG (no child cascade yet)"
        );

        // Click the submenu trigger row (parent row 1 → window-local y =
        // 20 + 24 + 12 = 56) inside the parent popup, through the REAL
        // dispatcher. The click lands inside the parent's content_bounds
        // and routes to the parent Menu::handle → open_submenu.
        let _ = harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: Point::new(PARENT_X + 10.0, PARENT_Y + ROW_H + ROW_H / 2.0),
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
                click_count: 1,
            }
            .build(),
        );
        // Drain the deferred popup mount + paint the overlay child.
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The child menu now paints to the right: its surface fill +
        // border + the dark "Deep-One"/"Deep-Two" glyphs are all distinct
        // from BG.
        let after = harness.region_has_non_background_pixel(
            right_x_min,
            child_y_min,
            right_x_max,
            child_y_max,
            BG,
            8,
        );
        assert!(
            after,
            "post-click: the child submenu must PAINT to the right of the \
             parent (region x=[{right_x_min},{right_x_max}], \
             y=[{child_y_min},{child_y_max}] must contain non-BG pixels — \
             surface fill + Deep-One/Deep-Two glyphs). If RED: open_submenu \
             did not mount/paint the child cascade."
        );
    });
}
