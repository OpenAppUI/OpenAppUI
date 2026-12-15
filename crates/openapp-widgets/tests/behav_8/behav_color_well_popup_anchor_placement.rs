//! **ColorWell popup PLACEMENT ship-gate (G19).**
//!
//! The runtime's popup overlay pass resolves DIRECTIONAL anchors
//! (`PopupAnchor::Below`/`Above`/…) against the popup's `anchor_target`
//! widget's committed bounds; with NO target it falls back to a zero-size
//! rect at the VIEWPORT ORIGIN (`crates/openapp-widget/src/runtime.rs`,
//! overlay-pass anchor resolution). `MenuButton` (`menu_button.rs`) and
//! `Combobox` (`combobox.rs`) bind their trigger id via an `own_id` `Cell`
//! filled through [`Widget::widget_id_sink`] +
//! `popup.anchor_target(id)`, so their dropdowns drop below the LIVE
//! trigger rect. `ColorWell::build_picker_popup` (`color_picker.rs`)
//! shipped `Popup::new(content).anchor(PopupAnchor::below())` WITHOUT
//! binding an `anchor_target` — so in a live app the HSV panel painted at
//! (0,0) over the window chrome instead of below its swatch whenever the
//! swatch sat anywhere but the origin. This was dogfooded on CoWriter-on-
//! OpenApp (docs/GAPS.md G19): a highlight well + a text-color well both
//! opened their panels at the top-left corner instead of under the trigger.
//!
//! # Why the pre-existing sweep did not catch it
//!
//! `behav_popup_consumer_framedump_sweep.rs`'s ColorWell case diffs the
//! WHOLE window (`0,0,w,h`), so a panel that rasterizes ANYWHERE greens it —
//! including at the wrong corner. This gate instead partitions the frame:
//! the panel's non-background ink must land in the region UNDER the swatch,
//! and the window-origin corner (above the swatch) must stay untouched.
//!
//! # Shape (the picker-anchor witness idiom)
//!
//! The well is mounted BELOW a 100-tall solid filler so its committed rect
//! is genuinely NON-origin (`y == FILLER_H`) — the discriminator between
//! "anchored below the swatch" and the viewport-origin fallback. A primary
//! click on the swatch opens the panel through the REAL production path
//! (`Runtime::dispatch_event` → the well's own MouseDown arm →
//! `ctx.mount_popup`), the harness ticks so the overlay pass resolves the
//! anchor + rasterizes the panel, and the test asserts BOTH:
//!   1. the panel's committed rect resolves at the swatch's BOTTOM (the
//!      exact-rect gate, the `behav_picker_popup_anchor_target.rs` idiom),
//!      and
//!   2. in REAL pixels (pre-open vs post-open frame diff), the panel ink
//!      lands UNDER the swatch and the window-origin corner is flat.
//!
//! # AP#18 revert-replay
//!
//! Reverting the `popup.anchor_target(id)` bind in
//! `ColorWell::build_picker_popup` (or the `widget_id_sink` override feeding
//! `own_id`) drives this RED — the overlay pass falls back to the viewport
//! origin, the resolved rect's y collapses from the swatch bottom (~124) to
//! 0, thousands of panel pixels appear in the origin corner, and ZERO land
//! under the swatch.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! cargo nextest run -p openapp-widgets --features __test-support \
//!   --test behav_color_well_popup_anchor_placement
//! ```

#![forbid(unsafe_code)]

use openapp_widgets::Styled;
use std::any::Any;

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::headless::HeadlessHarness;
use openapp_platform::{Modifiers, MouseButton, WindowId};
use openapp_signals::Signal;
use openapp_widget::{Sizable, Widget, WidgetApp};
use openapp_widgets::{color_well, column, container, ColorWell, Container, Dimension};

#[allow(unused_imports)]
use crate::common;

// ── Scene geometry ─────────────────────────────────────────────────────────
const WINDOW: Size = Size {
    width: 320.0,
    height: 400.0,
};
/// A tall solid filler sits ABOVE the well so the swatch's committed rect is
/// genuinely non-origin (y == FILLER_H) — the discriminator between
/// "anchored below the swatch" and the viewport-origin fallback.
const FILLER_H: f32 = 100.0;
/// Deterministic filler ink (a saturated green, distinct from any panel
/// gradient) so a panel wrongly painted at the origin CORNER genuinely
/// changes those pixels frame-over-frame.
const FILLER_INK: Color = Color::rgba(0x20, 0x80, 0x30, 0xFF);

/// Fixed-size solid Container filler (the `behav_picker_popup_anchor_target`
/// `filler` idiom).
fn filler() -> Container {
    container()
        .width(Dimension::Px(WINDOW.width))
        .height(Dimension::Px(FILLER_H))
        .background(Paint::Solid(FILLER_INK))
}

/// Count pixels inside `[x0,x1)×[y0,y1)` that DIFFER (any RGB channel by more
/// than `tol`) between two full-frame RGBA snapshots of physical width `w`.
/// The frame DIFF isolates the popup's contribution — the static filler and
/// window chrome do not change between the pre-open and post-open frames, so
/// only the newly-painted panel registers.
// Eight arguments: the frame pair + the probed rect corners — a params
// struct for a test-local pixel probe would be pure ceremony.
#[allow(clippy::too_many_arguments)]
fn changed_in_region(
    pre: &[u8],
    post: &[u8],
    w: u32,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    tol: u8,
) -> u64 {
    let row = (w as usize) * 4;
    let mut n = 0u64;
    for y in y0..y1 {
        for x in x0..x1 {
            let o = (y as usize) * row + (x as usize) * 4;
            if pre[o].abs_diff(post[o]) > tol
                || pre[o + 1].abs_diff(post[o + 1]) > tol
                || pre[o + 2].abs_diff(post[o + 2]) > tol
            {
                n += 1;
            }
        }
    }
    n
}

/// The well's cached swatch rect after the warmup paint (the g9 downcast
/// idiom), and the well's armed ink reach below it (`paint_overflow().bottom`,
/// its focus ring — card `w3-37`: the panel drops past it). The well is the
/// SECOND column child (`[filler, well]`).
fn swatch_rect(
    harness: &HeadlessHarness<WidgetApp>,
) -> (openapp_geo::space::Rect<openapp_geo::space::Committed>, f32) {
    let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
    let root = runtime.root().expect("root set");
    let arena_ref = runtime.arena();
    let mut kids = Vec::new();
    arena_ref
        .get(root)
        .expect("root present")
        .children(&mut kids);
    let well_id = *kids.get(1).expect("column hosts [filler, ColorWell]");
    let well = (arena_ref.get(well_id).expect("well present") as &dyn Any)
        .downcast_ref::<ColorWell>()
        .expect("second column child is a ColorWell");
    let rect = well
        .trigger_bounds_for_test()
        .expect("swatch trigger_bounds populated after the warmup paint");
    (rect, Widget::paint_overflow(well).bottom)
}

#[test]
fn color_well_popup_anchors_under_swatch_not_window_origin() {
    common::on_main(move || {
        let color = Signal::new(Some(Color::rgb(0x20, 0x80, 0xC0)));
        // Well BELOW a tall filler so its committed rect is non-origin. gap(0)
        // keeps the swatch flush under the filler (swatch top == FILLER_H).
        let app = WidgetApp::new_once(move || {
            WidgetApp::root(column().gap(0.0).child(filler()).child(color_well(color)))
        });
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // The swatch is genuinely below the filler (non-vacuity: below-the-
        // swatch and the origin fallback are ~124px apart, so a pass requires
        // the anchor_target bind, not a coincidence).
        let (swatch, reach) = swatch_rect(&harness);
        let swatch_bottom = swatch.origin.y + swatch.size.height;
        let panel_top = swatch_bottom + reach;
        assert!(
            swatch.origin.y > 1.0 && swatch_bottom > 1.0,
            "fixture non-vacuity: the swatch must sit below the filler \
             (committed y ≈ {FILLER_H}); got {swatch:?}",
        );

        let (w, _h) = harness.physical_size();
        let pre = harness.framebuffer_rgba();

        // Open through the production path (the well opens on MouseDown).
        let _ = harness.dispatch_event(&{
            let __w606_input_0 = openapp_geo::space::Point::new(
                swatch.origin.x + swatch.size.width * 0.5,
                swatch.origin.y + swatch.size.height * 0.5,
            );
            let pos: Point = __w606_input_0;

            openapp_platform::input_recipe::MouseDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build()
        });
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        let runtime = harness.app().runtime(WindowId::MAIN).expect("MAIN runtime");
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "G19: a swatch click must mount exactly one ColorPicker popup \
             (depth 0 → 1)."
        );
        let popup_id = runtime
            .popup_stack_topmost_id()
            .expect("topmost popup id present at depth 1")
            .widget_id();

        // ── (1) Exact-rect gate — the panel's committed rect resolves at the
        //    swatch BOTTOM (the behav_picker_popup_anchor_target idiom). ──
        let resolved = harness
            .widget_bounds(popup_id)
            .expect("the overlay pass must commit the panel's resolved rect");
        assert!(
            (resolved.origin.y - panel_top).abs() < 2.0,
            "G19 (anchor-target bind): the Below-anchored HSV panel must \
             resolve at the swatch's committed BOTTOM past its ring reach \
             (y ≈ {panel_top}); \
             got resolved.origin.y = {}. Without `popup.anchor_target(id)` the \
             overlay pass falls back to a zero rect at the VIEWPORT ORIGIN and \
             the panel paints at (0,0). Fix: fill an `own_id` Cell via \
             `Widget::widget_id_sink` and bind `popup.anchor_target(id)` in \
             `ColorWell::build_picker_popup` (the MenuButton/Combobox pattern).",
            resolved.origin.y,
        );
        assert!(
            (resolved.origin.x - swatch.origin.x).abs() < 2.0,
            "G19: a Below anchor keeps x == swatch.x ({}); got {}",
            swatch.origin.x,
            resolved.origin.x,
        );

        // ── (2) Pixel-placement gate — the panel ink lands UNDER the swatch,
        //    and the window-origin corner (above the swatch) stays flat. ──
        let post = harness.framebuffer_rgba();
        openapp_widgets_testkit::dump(
            &mut harness,
            "behav_color_well_popup_anchor_placement/color_well_anchor_placement",
        )
        .expect("scenario dump");

        // UNDER the swatch: a band solidly inside the resolved panel. The SV
        // gradient + hue strip fill it densely.
        let under_x0 = swatch.origin.x as u32;
        let under_x1 = (swatch.origin.x + 120.0) as u32;
        let under_y0 = (swatch_bottom + 10.0) as u32;
        let under_y1 = (swatch_bottom + 120.0) as u32;
        let under = changed_in_region(&pre, &post, w, under_x0, under_y0, under_x1, under_y1, 4);
        assert!(
            under > 1000,
            "G19: opening the panel must rasterize the SV field + hue strip \
             UNDER the swatch (region x[{under_x0},{under_x1}) y[{under_y0},\
             {under_y1})); only {under} pixels changed. At HEAD the panel \
             anchors at the origin instead, leaving this region flat.",
        );

        // The WINDOW-ORIGIN corner sits ABOVE the swatch top — a correctly
        // anchored panel never reaches it, so the frame diff there is ~0.
        // Under the origin-fallback bug the panel lands here and floods it.
        let origin_x1 = 120u32;
        let origin_y1 = (swatch.origin.y - 8.0) as u32;
        let origin = changed_in_region(&pre, &post, w, 0, 4, origin_x1, origin_y1, 4);
        assert!(
            origin < 50,
            "G19: the window-origin corner (x[0,{origin_x1}) y[4,{origin_y1}), \
             ABOVE the swatch) must stay flat — a correctly anchored panel \
             never paints there. {origin} pixels changed, so the panel is \
             mis-anchored at the viewport origin (the G19 symptom: ~3300 panel \
             pixels in the top-left corner with none under the trigger).",
        );
    });
}
