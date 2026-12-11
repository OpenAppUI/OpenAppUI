//! **Ship-gate — an open menu dropdown panel is OPAQUE under the default
//! (un-themed) app.**
//!
//! # The bug this locks out
//!
//! `Menu::paint` (`menu_widget.rs`) fills the dropdown panel from the
//! cascaded `ctx.app_theme().surface`. A real themed cascade
//! (`ComputedStyle::from_theme`) makes that `Paint::Solid(theme.surface)`
//! — opaque `NEUTRAL_SURFACE_WHITE` (#FFFFFF) in light mode. But whenever
//! the window's `ComputedStyle` cell is still `root_default()` — the
//! `.no_theme()` / `ThemeIntent::Disabled` opt-out world AND any context
//! where the per-window theme subscription has not seeded the cascade
//! (e.g. a bare `HeadlessHarness` that never drove `App::window_created`,
//! or the very first frame of a `ThemeIntent::FollowSystem` window before
//! its theme-signal effect flushes) — `ctx.app_theme().surface` is
//! `Paint::TRANSPARENT` (alpha 0). A panel filled with a transparent
//! surface renders SEE-THROUGH: the window content bleeds straight through
//! the open dropdown.
//!
//! The fix routes the panel fill through
//! `solid_or_fallback(&ctx.app_theme().surface, FALLBACK_MENU_SURFACE)` — the
//! same guard `MenuBar` / `FindBar` already apply — so the panel falls
//! back to the opaque `FALLBACK_MENU_SURFACE` (#FFFFFF) legibility floor
//! instead of rendering see-through.
//!
//! # Two complementary witnesses
//!
//! - [`menu_panel_pixel_opaque_under_default_untheme_app`] — the
//!   end-to-end REAL-SKIA pixel gate: a `Popup<Menu>` dropdown (the D4
//!   BINDING production menu-dropdown shape a `MenuButton` mounts) opened
//!   over a deterministic red background in the default un-themed
//!   `HeadlessHarness`; a pixel probe inside the panel must read an opaque
//!   panel color, NEVER the red bleed-through.
//! - [`menu_button_dropdown_panel_fill_is_opaque`] — the deterministic
//!   op-stream witness: a REAL `menu_button` opened through the live
//!   `Runtime` dispatch → `mount_popup` → overlay-paint pipeline; the
//!   panel-background `fill_rect` op must carry an opaque `Paint::Solid`
//!   (alpha 255), never `Paint::TRANSPARENT`.
//!
//! # AP#18 revert-replay
//!
//! Revert `menu_widget.rs`'s panel fill to the bare
//! `ctx.painter.fill_rect(bounds, &ctx.app_theme().surface)` → under the
//! `root_default` cascade the panel fills `Paint::TRANSPARENT`: the pixel
//! gate sees the red bleed, the op-stream gate sees an alpha-0 fill —
//! both RED. Restore the `solid_or_fallback` guard → GREEN.
//!
//! macOS-gated (the pixel test drives the Skia raster `HeadlessHarness`).

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use std::num::NonZeroU64;

use openapp_geo::{Point, Size};
use openapp_paint::test_support::mock::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_platform_services::{MenuDef, MenuItem};
use openapp_widget::{PaintCtx, Popup, PopupAnchor, Renderable, Runtime, Widget, WidgetApp};
use openapp_widgets::{menu_button, Menu};

/// Deterministic bright-red background — the color a SEE-THROUGH panel
/// would leak. Far from every menu-chrome color (surface white / black
/// text / subtle border) so a bleed is unambiguous.
const BG: [u8; 4] = [0xFF, 0x00, 0x00, 0xFF];

/// The menu row height (`menu_widget.rs` `MENU_ITEM_ROW_HEIGHT`).
const MENU_ROW_HEIGHT: f32 = 24.0;
/// The dropdown panel width (`menu_widget.rs` `Menu::layout` default).
const MENU_WIDTH: f32 = 200.0;
/// The trigger control height (`menu_button.rs` `TRIGGER_HEIGHT`).
const TRIGGER_HEIGHT: f32 = 28.0;

/// A separator-free two-action fixture so the dropdown panel's background
/// fill is the SOLE `fill_rect` op (the `MenuItem::Separator` arm draws a
/// hairline `fill_rect`; omitting it keeps the op-stream witness's panel
/// identification unambiguous — the label rows draw only paragraphs).
fn fixture_def() -> MenuDef {
    MenuDef::new(
        "File",
        vec![
            MenuItem::item("New", None, "u48.fixture.crates.openapp-widgets.tests.seam_3.seam_menu_panel_opaque_under_default_theme.rs:85", openapp_signals::Event::new()),
            MenuItem::item("Open", None, "u48.fixture.crates.openapp-widgets.tests.seam_3.seam_menu_panel_opaque_under_default_theme.rs:86", openapp_signals::Event::new()),
        ],
    )
}

// ── Witness 1 — real-Skia pixel gate ──────────────────────────────────

/// Full-viewport leaf that fills its bounds with `BG`, so the framebuffer
/// behind the dropdown is a deterministic red (independent of the
/// window-clear semantics). Mirrors `behav_s3_8_submenu_cascade_painted_frame`.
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

/// The `Popup<Menu>` dropdown (D4 BINDING — the exact overlay a
/// `MenuButton` mounts) opened at a FIXED anchor over the red leaf, in the
/// default un-themed `WidgetApp` (NO `.theme(..)`, NO `window_created`, so
/// the per-window cascade stays at the transparent `root_default`). The
/// panel must OCCLUDE the red BG.
#[test]
fn menu_panel_pixel_opaque_under_default_untheme_app() {
    common::on_main(|| {
        let window = Size {
            width: 320.0,
            height: 200.0,
        };
        let app = WidgetApp::new(|| WidgetApp::root(BgLeaf));
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = window;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Anchor the dropdown at a fixed window-local point so the panel
        // rect is deterministic: x=[20,220], rows at y=20 / 44.
        const ANCHOR: Point = Point::new(20.0, 20.0);
        let popup: Popup =
            Popup::new(Menu::from_def(fixture_def())).anchor(PopupAnchor::AtPoint(ANCHOR));
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("main runtime")
            .push_popup(popup, openapp_widget::OverlayOrigin::Window);

        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Probe a pure-surface pixel: right column of row 0, mid-row, clear
        // of the left-aligned "New" glyphs. Panel x=[20,220], row0 y=[20,44].
        let px = harness.pixel_at_logical(
            ANCHOR.x + MENU_WIDTH - 20.0,
            ANCHOR.y + MENU_ROW_HEIGHT * 0.5,
        );
        assert_ne!(
            px, BG,
            "SHIP-GATE: the open menu dropdown panel must OCCLUDE the content \
             behind it — the panel probe still reads the red BG {BG:?}, so the \
             panel painted SEE-THROUGH. `Menu::paint` filled the panel from a \
             `Paint::TRANSPARENT` `ctx.app_theme().surface` (the un-themed \
             `root_default` cascade) with no opaque fallback. AP#18: restore \
             the `solid_or_fallback(&ctx.app_theme().surface, FALLBACK_MENU_SURFACE)` \
             guard → GREEN."
        );
        assert_eq!(
            px[3], 0xFF,
            "SHIP-GATE: the open menu dropdown panel must be FULLY OPAQUE \
             (alpha 255); got {px:?}."
        );
    });
}

// ── Witness 2 — real MenuButton, op-stream gate ───────────────────────

/// Open a REAL `menu_button` through the live `Runtime` (arena → hit-test
/// → dispatch → `mount_popup` → overlay paint) in the default un-themed
/// state (a bare `Runtime` never seeds its `ComputedStyle` cascade — it
/// stays at the transparent `root_default`), then capture the overlay
/// paint into a `MockPainter` and assert the dropdown panel's background
/// `fill_rect` op is OPAQUE.
#[test]
fn menu_button_dropdown_panel_fill_is_opaque() {
    common::on_main(|| {
        let surface = Size {
            width: 360.0,
            height: 240.0,
        };
        let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xB7_02).unwrap()));
        // A column gives the trigger its INTRINSIC rect (not the whole
        // viewport), so `PopupAnchor::below()` resolves a real trigger rect.
        // Build inside the runtime's scope (the build-arena session the
        // widget constructors require).
        let root = rt.scope_run(|| openapp_widgets::column().child(menu_button(fixture_def())));
        let (id, _h) = rt.insert_dyn_scoped(Box::new(root));
        rt.set_root(id);
        {
            let mut warm = MockPainter::new();
            rt.tick(&[], surface, &mut warm);
        }

        // Click the trigger (top-left, ~(14,14) is inside the "File" trigger
        // at [0,0]-[w,28]).
        {
            let __w606_input_0 = &mut rt;
            let __w606_input_1 = Point::new(14.0, TRIGGER_HEIGHT / 2.0);
            let __w606_input_2 = surface;
            let rt: &mut Runtime = __w606_input_0;
            let p: Point = __w606_input_1;
            let surface: Size = __w606_input_2;

            let mut sink = MockPainter::new();
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseMove {
                    pos: p,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            let _ = rt.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos: p,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
            // Settle one frame so the just-mounted popup lays out + paints.
            rt.tick(&[], surface, &mut sink);
        };
        assert_eq!(
            rt.popup_stack_depth(),
            1,
            "harness: the trigger click must mount the dropdown (depth → 1)."
        );

        // Capture a fresh frame's op-stream with the panel open.
        let mut mock = MockPainter::new();
        rt.tick(&[], surface, &mut mock);

        // The dropdown panel's background is the sole MENU-WIDTH fill op
        // (the trigger pill is narrower; the separator-free rows draw only
        // paragraphs). GAPS G83 — the panel surface is now a ROUNDED fill
        // (`menu.panel.corner_radius`), so match `fill_rrect` as well as
        // `fill_rect`: the ship-gate is about the fill's OPACITY, never about
        // which rounding primitive draws it.
        let panel_fill = mock.calls.iter().find_map(|c| match c {
            PaintCall::FillRect { rect, paint } | PaintCall::FillRrect { rect, paint, .. }
                if rect.size.width >= MENU_WIDTH - 0.5 =>
            {
                Some(paint.clone())
            }
            _ => None,
        });
        let paint = panel_fill.unwrap_or_else(|| {
            panic!(
                "SHIP-GATE: expected the open dropdown panel's background fill \
                 (width ≥ {MENU_WIDTH}) in the op-stream; recorded calls: {:?}",
                mock.calls
            )
        });
        match paint {
            Paint::Solid(c) => assert_eq!(
                c.a(),
                0xFF,
                "SHIP-GATE: the open `MenuButton` dropdown panel's background \
                 fill must be FULLY OPAQUE (alpha 255). Got {c:?} — a \
                 transparent (alpha 0) fill means `Menu::paint` bare-read a \
                 `Paint::TRANSPARENT` `ctx.app_theme().surface` (the un-themed \
                 `root_default` cascade) with no `solid_or_fallback` guard \
                 (AP#18)."
            ),
            other => panic!(
                "SHIP-GATE: the dropdown panel background must be a \
                 `Paint::Solid` opaque fill; got {other:?}."
            ),
        }
    });
}
