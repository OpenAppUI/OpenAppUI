//! FRAMEDUMP RENDER WITNESS — Popup arena-content migration (Phase 7.3
//! straggler, closes architectural_debt Entry 2).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  WHY THIS EXISTS (the anti-blank / anti-misposition P0 gate the arena witness
//!  CANNOT catch)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! The structural fix has TWO inseparable halves (SPEC-popup-migration.md §CRUX):
//!   (1) arena-drain the popup content (so a DIRECT reactive body becomes a real
//!       insert_dyn'd node and its rebuild trigger installs), and
//!   (2) teach the overlay pass to DESCEND into the migrated content subtree with
//!       committed bounds (via `paint_subtree`).
//! Half (1) ALONE greens the arena-swap witness
//! (`behav_popup_reactive_content_severed`) while rendering a **BLANK** popup —
//! the reactive nodes (`Dynamic`) have a no-op `paint` and render ONLY through
//! `paint_subtree` over committed bounds. The arena witness reads `type_name()`
//! off the live arena and can NOT see a blank OR a mispositioned popup. Only
//! ACTUAL PIXELS can. This witness dumps real Skia framebuffers.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//!  WHAT THIS ASSERTS (real pixels, via `HeadlessHarness::dump_png` + region scan)
//!
//! - `reactive_popup_renders_initial_then_swapped_arm` (SUBJECT — GREEN):
//!     * arm A (key=0) = a RED filled box → the frame contains RED pixels and NO
//!       BLUE pixels (initial arm rendered NON-BLANK).
//!     * after `key.set(1)` + ticks, arm B = a BLUE filled box → the frame now
//!       contains BLUE pixels and NO RED pixels (the SWAPPED arm replaced arm A
//!       in real pixels — not just in the arena `type_name()`).
//!   This is the anti-BLANK proof of halves 1+2 (position-agnostic: it does not
//!   care WHERE the arm lands, only that the right color IS on screen and swaps).
//!   A BLANK popup (overlay descent reverted) shows NEITHER color → REDs it.
//!
//! - `reactive_popup_arm_paints_at_anchor_not_origin` (POSITIONING GATE —
//!     GREEN): the arm must paint at the `AtPoint` ANCHOR, not pinned to the
//!     window origin.
//! - `normal_menu_popup_paints_at_anchor` (PRODUCTION-WIDGET POSITIONING GATE —
//!     GREEN): a production `Menu` popup must paint its rows at its `AtPoint`
//!     anchor.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  P-1 OVERLAY-DESCENT DEFECT THESE POSITIONING GATES PIN (FIXED)
//! ════════════════════════════════════════════════════════════════════════════
//! HISTORY: as first landed (P-4 commit), the non-find-bar overlay arm derived
//! `popup_size` from the CONTENT ROOT's rect in the detached ephemeral
//! `ShadowTree` solve — but that solve FILLS its root to the solve dimensions,
//! so `popup_size` was ALWAYS `viewport` (probed: 320×240 for BOTH the reactive
//! `Dynamic` root and a `Menu` root, vs the true 140×90 intrinsic). With
//! `popup_size == viewport`, `resolve_anchor(AtPoint(x,y), .., viewport,
//! viewport)` overflowed → `clamp_to_viewport` pinned EVERY anchored popup to
//! (0,0) and the anchor was dead. These two gates landed RED as the merge gate
//! for that defect. FIXED by the intrinsic-sizing commit ("intrinsic sizing +
//! delegation + test migration"): `ShadowTree::measure_root_intrinsic` un-pins
//! the shadow root + solves MaxContent, combined per-axis with the content's
//! own `Renderable::layout`, so the popup is sized to its content's INTRINSIC
//! measure. Both gates are now GREEN and stay as anchored-placement regression
//! pins.
//!
//! AP#18 (SPEC §AP#18 half b): reverting the overlay descent (keeping the drain)
//! turns the reactive popup BLANK → the SUBJECT (color) assertions RE-RED.
//! Verified + restored by the P-4 agent (leaves no revert).
//!
//! P4.28 BINDING: painted-frame tests drive through `HeadlessHarness::tick`, never
//! a hand-built `PaintCtx`. macOS-gated (Skia raster surface).

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use std::path::PathBuf;

use openapp_geo::{Point, Size};
use openapp_paint::{Color, Paint};
use openapp_platform::App;
use openapp_platform::WindowId;
use openapp_platform_services::MenuItem;
use openapp_signals::Signal;
use openapp_widget::{
    dynamic, Dynamic, PaintCtx, Popup, PopupAnchor, Renderable, Widget, WidgetApp,
};
use openapp_widgets::Menu;

// ── Deterministic colors (all mutually distinct, distinct from BG) ───────────
const BG: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];
const ARM_A_RED: [u8; 4] = [0xDC, 0x28, 0x28, 0xFF]; // key=0 arm
const ARM_B_BLUE: [u8; 4] = [0x28, 0x3C, 0xDC, 0xFF]; // key!=0 arm

const BOX_W: f32 = 140.0;
const BOX_H: f32 = 90.0;
/// Reactive popup anchor point (window-local).
const ANCHOR: Point = Point::new(80.0, 60.0);
/// Menu popup anchor point (window-local).
const MENU_ANCHOR: Point = Point::new(40.0, 40.0);

const WINDOW: Size = Size {
    width: 320.0,
    height: 240.0,
};

/// Fixed-size colored leaf — the visually-DISTINCT reactive arm. `layout`
/// returns a fixed box so the arm has a deterministic intrinsic size; `paint`
/// fills its committed bounds with a solid color so the framebuffer
/// unambiguously shows WHICH arm rendered (and WHERE).
struct ColorBox {
    color: [u8; 4],
    size: Size,
}
impl ColorBox {
    fn new(color: [u8; 4], w: f32, h: f32) -> Self {
        Self {
            color,
            size: Size {
                width: w,
                height: h,
            },
        }
    }
}
impl Renderable for ColorBox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter.fill_rect(
            bounds,
            &Paint::Solid(Color::rgba(
                self.color[0],
                self.color[1],
                self.color[2],
                self.color[3],
            )),
        );
    }
}
impl Widget for ColorBox {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ColorBox"
    }
}

/// Root leaf filling the viewport with `BG` so the framebuffer background is
/// deterministic (independent of partial-repaint clear semantics).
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

/// The reactive body used DIRECTLY as popup content (no container wrapper) — the
/// exact direct-content shape Entry 2 severed. key=0 → RED box, key!=0 → BLUE
/// box.
fn reactive_arms(key: Signal<i32>) -> Dynamic<i32> {
    dynamic(key, (), |k: &i32, _| -> Box<dyn Widget> {
        match *k {
            0 => Box::new(ColorBox::new(ARM_A_RED, BOX_W, BOX_H)),
            _ => Box::new(ColorBox::new(ARM_B_BLUE, BOX_W, BOX_H)),
        }
    })
}

fn app() -> WidgetApp {
    WidgetApp::new(|| WidgetApp::root(BgLeaf))
}

fn render_dir() -> PathBuf {
    openapp_platform::headless::dump_dir("framedumps/render")
}

/// Count framebuffer pixels within `tol` (per-channel) of `target`.
fn count_color<A: App>(
    harness: &mut openapp_platform::headless::HeadlessHarness<A>,
    target: [u8; 4],
    tol: u8,
) -> u64 {
    let (w, h) = harness.physical_size();
    let rgba = harness.framebuffer_rgba();
    let row = (w as usize) * 4;
    let mut n = 0u64;
    for y in 0..h as usize {
        for x in 0..w as usize {
            let o = y * row + x * 4;
            let d0 = rgba[o].abs_diff(target[0]);
            let d1 = rgba[o + 1].abs_diff(target[1]);
            let d2 = rgba[o + 2].abs_diff(target[2]);
            if d0 <= tol && d1 <= tol && d2 <= tol {
                n += 1;
            }
        }
    }
    n
}

/// `true` iff the pixel at `(x,y)` is within `tol` of `target`.
fn px_is<A: App>(
    harness: &mut openapp_platform::headless::HeadlessHarness<A>,
    x: u32,
    y: u32,
    target: [u8; 4],
    tol: u8,
) -> bool {
    let p = harness.pixel_at(x, y);
    p[0].abs_diff(target[0]) <= tol
        && p[1].abs_diff(target[1]) <= tol
        && p[2].abs_diff(target[2]) <= tol
}

// ────────────────────────────────────────────────────────────────────────────
// SUBJECT (GREEN) — reactive popup renders its INITIAL arm, then the SWAPPED
// arm, in REAL pixels. Position-agnostic: the anti-BLANK + swap proof.
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn reactive_popup_renders_initial_then_swapped_arm() {
    let dir = render_dir();
    let _ = std::fs::create_dir_all(&dir);
    let (red_i, blue_i, red_s, blue_s, key_now) = common::on_main(move || {
        let key = Signal::new(0i32);
        let mut harness = openapp_platform::headless::HeadlessHarness::new(app(), WINDOW);
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // DIRECT reactive content (no container) anchored at an explicit point.
        let popup = Popup::new(reactive_arms(key.clone())).anchor(PopupAnchor::AtPoint(ANCHOR));
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .push_popup(popup, openapp_widget::OverlayOrigin::Window);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // INITIAL arm — expect RED, no BLUE.
        let red_i = count_color(&mut harness, ARM_A_RED, 40);
        let blue_i = count_color(&mut harness, ARM_B_BLUE, 40);
        openapp_widgets_testkit::dump(
            &mut harness,
            "framedumps/render/reactive_popup_initial_arm_red",
        )
        .expect("scenario dump");

        // Flip the key + pump real frames.
        key.set(1);
        {
            let __w606_frame_count: u64 = 6;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // SWAPPED arm — expect BLUE, no RED.
        let red_s = count_color(&mut harness, ARM_A_RED, 40);
        let blue_s = count_color(&mut harness, ARM_B_BLUE, 40);
        openapp_widgets_testkit::dump(
            &mut harness,
            "framedumps/render/reactive_popup_swapped_arm_blue",
        )
        .expect("scenario dump");

        (red_i, blue_i, red_s, blue_s, key.get())
    });

    eprintln!(
        "[framedump] initial: red={red_i} blue={blue_i} | swapped: red={red_s} blue={blue_s}"
    );
    assert_eq!(key_now, 1, "Signal::set(1) must have taken effect");

    // (i) INITIAL arm rendered NON-BLANK (RED present, BLUE absent).
    assert!(
        red_i > 500,
        "INITIAL arm BLANK/missing: expected a RED filled box (arm A) but found \
         only {red_i} red px. If ~0, the overlay descent did not paint the \
         migrated content subtree (half-2 incomplete) — a Fix blocker, not a \
         test bug."
    );
    assert_eq!(
        blue_i, 0,
        "INITIAL arm must NOT contain the swapped (BLUE) color yet"
    );

    // (ii) after the flip the SWAPPED arm rendered (BLUE present, RED gone).
    assert!(
        blue_s > 500,
        "SWAPPED arm not rendered: expected a BLUE filled box (arm B) after the \
         key flip but found only {blue_s} blue px."
    );
    assert_eq!(
        red_s, 0,
        "after the swap the OLD (RED) arm must be gone from the framebuffer"
    );
}

// ────────────────────────────────────────────────────────────────────────────
// POSITIONING GATE (landed RED as the merge gate for the P-1 sizing defect;
// GREEN since the intrinsic-sizing fix — see the header HISTORY) — the
// reactive arm must paint at the ANCHOR, not pinned to the window origin.
//
// Anchored at (80,60) with an intrinsic 140×90 box → the arm's expected rect is
// [80,220]×[60,150]. A pixel at (200,140) is INSIDE that anchored rect but
// OUTSIDE the origin-pinned rect [0,140]×[0,90]; a pixel at (20,20) is INSIDE
// the origin-pinned rect but OUTSIDE the anchored rect. So:
//   * anchored (correct): px(200,140)=RED, px(20,20)=BG
//   * origin-pinned (P-1 bug, FIXED): px(200,140)=BG, px(20,20)=RED
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn reactive_popup_arm_paints_at_anchor_not_origin() {
    let (at_anchor_red, at_origin_red) = common::on_main(|| {
        let key = Signal::new(0i32);
        let mut harness = openapp_platform::headless::HeadlessHarness::new(app(), WINDOW);
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let popup = Popup::new(reactive_arms(key.clone())).anchor(PopupAnchor::AtPoint(ANCHOR));
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .push_popup(popup, openapp_widget::OverlayOrigin::Window);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        // (200,140) is inside the anchored rect only; (20,20) inside origin only.
        (
            px_is(&mut harness, 200, 140, ARM_A_RED, 40),
            px_is(&mut harness, 20, 20, ARM_A_RED, 40),
        )
    });

    assert!(
        at_anchor_red,
        "POSITIONING REGRESSION (P-1 overlay descent): the reactive arm must \
         paint at its AtPoint(80,60) anchor — pixel (200,140) (inside the \
         anchored 140×90 rect) is not RED. Root cause: `popup_size` is read from \
         the content ROOT's rect in the detached ShadowTree solve, which FILLS \
         the viewport (320×240), so `resolve_anchor` clamps the popup to (0,0). \
         Fix: size the popup to the content's INTRINSIC measured size."
    );
    assert!(
        !at_origin_red,
        "POSITIONING REGRESSION: the reactive arm is pinned to the window ORIGIN \
         — pixel (20,20) is RED but must be BG once the AtPoint(80,60) anchor is \
         honored."
    );
}

// ────────────────────────────────────────────────────────────────────────────
// PRODUCTION-WIDGET POSITIONING GATE (landed RED; GREEN since the
// intrinsic-sizing fix — see the header HISTORY) — a normal Menu popup must
// paint its rows at its AtPoint anchor, non-blank. This is the "normal popup
// unregressed" gate: under the (fixed) P-1 defect the Menu rendered non-blank
// (glyphs present) but mispositioned to the origin.
// ────────────────────────────────────────────────────────────────────────────

#[test]
fn normal_menu_popup_paints_at_anchor() {
    let dir = render_dir();
    let _ = std::fs::create_dir_all(&dir);
    let at_anchor = common::on_main(move || {
        let mut harness = openapp_platform::headless::HeadlessHarness::new(app(), WINDOW);
        {
            let __w606_frame_count: u64 = 2;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        let menu = Menu::new(vec![
            MenuItem::item("Alpha-Item", None, "u48.fixture.crates.openapp-widgets.tests.behav_32.behav_popup_reactive_content_renders.rs:368", openapp_signals::Event::new()),
            MenuItem::item("Beta-Item", None, "u48.fixture.crates.openapp-widgets.tests.behav_32.behav_popup_reactive_content_renders.rs:369", openapp_signals::Event::new()),
        ]);
        let popup = Popup::new(menu).anchor(PopupAnchor::AtPoint(MENU_ANCHOR));
        harness
            .app_mut()
            .runtime_mut(WindowId::MAIN)
            .expect("MAIN runtime")
            .push_popup(popup, openapp_widget::OverlayOrigin::Window);
        {
            let __w606_frame_count: u64 = 3;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };
        // At the anchor (40,40) the menu rows/glyphs land ~(48,48)+. A menu
        // pinned to the origin leaves this region flat BG.
        let has = harness.region_has_non_background_pixel(
            (MENU_ANCHOR.x + 8.0) as u32, // 48
            (MENU_ANCHOR.y + 4.0) as u32, // 44
            (MENU_ANCHOR.x + 200.0) as u32,
            (MENU_ANCHOR.y + 60.0) as u32,
            BG,
            8,
        );
        openapp_widgets_testkit::dump(&mut harness, "framedumps/render/normal_menu_popup")
            .expect("scenario dump");
        has
    });

    assert!(
        at_anchor,
        "POSITIONING REGRESSION (P-1 overlay descent): a normal Menu popup must \
         paint its rows at its AtPoint(40,40) anchor — the region right of/below \
         the anchor is flat BG because the same `popup_size == viewport` clamp \
         pins the menu to the window origin. Fix: intrinsic popup sizing."
    );
}
