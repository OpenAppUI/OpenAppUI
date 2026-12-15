//! BEHAVIORAL WITNESS — DisclosureGroup natural-body-height on the
//! connected/arena paint path: an expanded group commits its body band to the
//! body's real natural content height (not 0, not the `__lay_out_children` cap).
//!
//! Uses a `SolidBody` leaf of a KNOWN natural height (`BODY_H`) that fills its
//! committed bounds with a distinctive color, driven through the PRODUCTION
//! path (header MouseUp click, reduce-motion ON so the connected-path expand
//! animation snaps in a bounded number of headless ticks), and asserts real
//! composited Skia pixels:
//!
//!   1. Collapsed: the body region below the header is BACKGROUND (no body).
//!   2. Expanded: the body fills EXACTLY `[HEADER_H, HEADER_H + BODY_H)` —
//!      body color at the top of the band AND near the bottom of the natural
//!      height (proving it reaches natural height, not 0), and BACKGROUND
//!      below `HEADER_H + BODY_H` (proving it stops at the natural height,
//!      not the 10,000-px `__lay_out_children` cap).
//!   3. Re-collapsed: toggling closed removes the body pixels again.
//!
//! Real-Skia readback ⇒ macOS-gated, mirroring
//! `disclosure_group_painted_frame.rs` / `disclosure_group_connected_body_clip_overflow.rs`.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{column, DisclosureGroup};

const WINDOW_SIZE: Size = Size {
    width: 320.0,
    height: 400.0,
};

/// Light-theme window-clear (the background the body region shows when the
/// group is collapsed or below the fully-expanded band).
const WINDOW_CLEAR: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

/// DisclosureGroup header band height (mirrors `HEADER_HEIGHT` in
/// `disclosure_group.rs`, not re-exported).
const HEADER_H: u32 = 32;

/// The body's KNOWN natural (measured) content height. A fully-expanded
/// group must commit its body band to exactly this.
const BODY_H: u32 = 120;

/// The body's solid fill color.
const BODY_COLOR: Color = Color::rgba(0xE0, 0x20, 0x20, 0xFF);
const BODY_RGBA: [u8; 4] = [0xE0, 0x20, 0x20, 0xFF];

/// Horizontal probe column — window centre, clear of the chevron/label.
const PROBE_X: u32 = 160;

/// A leaf reporting a FIXED natural height `BODY_H` (no flex-grow, so the
/// connected natural-measure pass commits the body band to `BODY_H`, not the
/// `__lay_out_children` cap) and filling its committed bounds with
/// `BODY_COLOR`. The runtime clips the body subtree to the animated band, so
/// the VISIBLE body extent == the committed band height == the animation value.
struct SolidBody;
impl Renderable for SolidBody {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Fill the committed bounds exactly — the visible extent is then the
        // runtime's clip band (the animated height), so the painted region
        // directly reveals the committed body height.
        ctx.painter.fill_rect(bounds, &Paint::Solid(BODY_COLOR));
    }
}
impl Widget for SolidBody {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "SolidBody"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let width = input.width;
            let size = {
                Size {
                    width: width.unwrap_or(WINDOW_SIZE.width),
                    height: BODY_H as f32,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

fn rgb_within(a: [u8; 4], b: [u8; 4], tol: u8) -> bool {
    a[0].abs_diff(b[0]) <= tol && a[1].abs_diff(b[1]) <= tol && a[2].abs_diff(b[2]) <= tol
}

fn build_app() -> (WidgetApp, Signal<bool>) {
    let expanded: Signal<bool> = Signal::new(false);
    let dg = openapp_widget::build_arena::paint_build(|| {
        DisclosureGroup::new("Section", expanded.clone()).body(SolidBody)
    });
    let root = move || WidgetApp::root(column().child(dg));
    let app = WidgetApp::new_once(root);
    (app, expanded)
}

#[test]
fn disclosure_body_expands_to_exactly_its_natural_height() {
    common::on_main(|| {
        {
            let registry = &mut openapp_test_worker::reset_registry::Registry::new();
            openapp_test_worker::reset_registry::declare(registry, openapp_style::__test_resets())
                .expect("register reset owners");
            registry
                .reset_selected(&["openapp_style::accessibility"])
                .expect("reset after fixture teardown")
        };
        openapp_widget::animation::set_reduce_motion_for_test(true);

        let (app, expanded) = build_app();
        let mut harness = HeadlessHarness::new(app, WINDOW_SIZE);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // ── (1) COLLAPSED: body region below the header is background. ──
        assert!(!expanded.peek(), "starts collapsed");
        let collapsed_mid = harness.pixel_at(PROBE_X, HEADER_H + BODY_H / 2);
        assert!(
            rgb_within(collapsed_mid, WINDOW_CLEAR, 8),
            "[collapsed] body region (y={}) must be BACKGROUND {:?}, got {:?}",
            HEADER_H + BODY_H / 2,
            WINDOW_CLEAR,
            collapsed_mid
        );

        // ── (2) EXPAND via production header click. ──
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

            let pos = Point::new(40.0, 16.0);
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 6;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(expanded.peek(), "header click expanded the group");

        // (2a) body painted just below the header — it reached non-zero height
        // (this is exactly what a lagging/clobbered write would fail: body=0).
        let top = harness.pixel_at(PROBE_X, HEADER_H + 6);
        assert!(
            rgb_within(top, BODY_RGBA, 8),
            "[expanded] body TOP (y={}) must be BODY color {:?} — the body must \
             render at its natural height, not collapse to 0. got {:?}",
            HEADER_H + 6,
            BODY_RGBA,
            top
        );

        // (2b) body still painted NEAR THE BOTTOM of its natural height —
        // proving it committed the FULL BODY_H, not a truncated band.
        let near_bottom = harness.pixel_at(PROBE_X, HEADER_H + BODY_H - 6);
        assert!(
            rgb_within(near_bottom, BODY_RGBA, 8),
            "[expanded] body NEAR-BOTTOM (y={}) must be BODY color {:?} — the band \
             must reach the full natural height BODY_H={}. got {:?}",
            HEADER_H + BODY_H - 6,
            BODY_RGBA,
            BODY_H,
            near_bottom
        );

        // (2c) BACKGROUND below the natural height — the body stops at BODY_H,
        // it does NOT overshoot to the 10,000-px cap.
        let below = harness.pixel_at(PROBE_X, HEADER_H + BODY_H + 24);
        assert!(
            rgb_within(below, WINDOW_CLEAR, 8),
            "[expanded] region BELOW the natural height (y={}) must be BACKGROUND \
             {:?} — the body must not overshoot BODY_H. got {:?}",
            HEADER_H + BODY_H + 24,
            WINDOW_CLEAR,
            below
        );

        // ── (3) RE-COLLAPSE: body pixels disappear again. ──
        {
            let __w606_input_0 = &mut harness;
            let harness: &mut HeadlessHarness<WidgetApp> = __w606_input_0;

            let pos = Point::new(40.0, 16.0);
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build(),
            );
            harness.dispatch_event(
                &openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build(),
            );
        };
        {
            let __w606_frame_count: u64 = 6;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        assert!(!expanded.peek(), "second header click collapsed the group");
        let recollapsed = harness.pixel_at(PROBE_X, HEADER_H + BODY_H / 2);
        assert!(
            rgb_within(recollapsed, WINDOW_CLEAR, 8),
            "[re-collapsed] body region (y={}) must return to BACKGROUND {:?}, got {:?}",
            HEADER_H + BODY_H / 2,
            WINDOW_CLEAR,
            recollapsed
        );
    });
}
