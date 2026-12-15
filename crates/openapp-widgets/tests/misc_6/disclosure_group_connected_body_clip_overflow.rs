//! INTENTIONAL RED — DISCLOSURE-CLIP witness (bug #17).
//! ===================================================================
//! EXPECTED TO FAIL until the `[fix-all-58][DISCLOSURE-CLIP]` production
//! wiring lands: a first-class `Widget::clip_children(bounds) -> Option<Rect>`
//! hook (`crates/openapp-widget/src/widget.rs`), a `DisclosureGroup`
//! override returning the animated body band
//! (`crates/openapp-widgets/src/disclosure_group.rs`), and the runtime's
//! `paint_subtree` installing `save()` + `clip_rect(band)` + `restore()`
//! around the body child recursion
//! (`crates/openapp-widget/src/runtime.rs`).
//!
//! # The bug (connected / arena paint path ONLY)
//!
//! `DisclosureGroup::paint()` draws ONLY the header chrome and returns; the
//! arena-resident body is walked + painted by the runtime's `paint_subtree`
//! recursion (`children()` returns the body id). The INLINE __test-support
//! path clips correctly (`disclosure_group.rs` `save()` + `clip_rect(body_
//! rect[height=rendered_h])`), but the CONNECTED path installs a clip ONLY
//! for scroll viewports (`scroll_offset() == Some`). `DisclosureGroup`
//! returns `None`, so its body subtree is NOT clipped: whenever the body
//! paints TALLER than the committed band (a collapse/expand animation band
//! smaller than the body's content, OR a descendant that paints below its
//! committed rect) the body ink overflows the band and overdraws whatever
//! sits beneath the group.
//!
//! # The witness (band-aid-immune, real Skia pixels)
//!
//! A `DisclosureGroup` whose body is a `SolidBody` — a leaf that reports a
//! SHORT natural height (`BAND_H`) via `measure_context` + `layout` (so the
//! connected natural-measure pass commits the body band to `BAND_H`) but
//! whose `paint()` fills a TALL rect (`BODY_PAINT_H` >> `BAND_H`) anchored at
//! the band top. That overhang `[BAND_H, BODY_PAINT_H)` is the OVERFLOW the
//! band must clip — it is the same overflow a real arena-resident body
//! exhibits when its descendants are laid out at natural size while the band
//! is smaller (mid collapse/expand animation). The group is the sole child of
//! a `column`, so the overflow region directly below the band is EMPTY
//! background — any body ink there is a stale overdraw that would clobber
//! whatever the app placed beneath the group.
//!
//! The group is fully expanded via a production header-click toggle
//! (reduce-motion ON so the connected-path animation snaps to `BAND_H` in a
//! bounded number of ticks — the SAME path
//! `disclosure_group_painted_frame_fully_expanded_100_percent` exercises). A
//! probe pixel is sampled at a y BELOW the band but WITHIN the body's tall
//! paint extent. With the clip the probe is BACKGROUND (the body ink was
//! clipped to the band); without the clip the probe shows the BODY color
//! (overflow overdraw) → RED at HEAD.
//!
//! Drives the connected/arena path via `HeadlessHarness::tick` (the
//! production runtime `paint_subtree` walk), mirroring
//! `disclosure_group_painted_frame.rs`. macOS-gated real-Skia readback.
//!
//! # AP#18 REVERT-REPLAY
//!
//! With the fix landed + GREEN, reverting the `paint_subtree`
//! `clip_children` bracket (or the `DisclosureGroup::clip_children`
//! override) re-REDs this witness: the body overflow re-paints below the
//! band. DO NOT delete, `#[ignore]`, weaken, or invert while RED.

#![forbid(unsafe_code)]
#[allow(unused_imports)]
use crate::common;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::{Modifiers, MouseButton};
use openapp_signals::Signal;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetApp};
use openapp_widgets::{column, DisclosureGroup};

/// Logical-pixel size of the test window. Tall enough that the body's
/// overflow extent fits on screen with empty background below the band.
const WINDOW_SIZE: Size = Size {
    width: 320.0,
    height: 400.0,
};

/// Light-theme window-clear color (mirrors the platform default; the empty
/// background the overflow region shows when the body is correctly clipped).
const WINDOW_CLEAR: [u8; 4] = [0xF5, 0xF5, 0xF7, 0xFF];

/// The DisclosureGroup header band height (mirrors `HEADER_HEIGHT` in
/// `disclosure_group.rs`; not re-exported, so pinned here as the layout
/// constant the body band sits below).
const HEADER_H: f32 = 32.0;

/// The body's NATURAL (measured) height — the committed band at full
/// expansion. The body PAINTS taller than this (the overflow).
const BAND_H: f32 = 40.0;

/// How tall the body actually paints, anchored at the band top. The overhang
/// `[BAND_H, BODY_PAINT_H)` is the overflow the band must clip.
const BODY_PAINT_H: f32 = 160.0;

/// The body's solid fill color (the overflow ink).
const BODY_COLOR: Color = Color::rgba(0xE0, 0x20, 0x20, 0xFF);

/// A leaf that reports a SHORT natural height (`BAND_H`) via `measure_context`
/// + `layout` (so the connected natural-measure pass commits the body band to
/// `BAND_H`), and whose `paint()` fills a TALL `BODY_PAINT_H` rect anchored at
/// the band top — painting OUTSIDE the committed band, exactly the overflow a
/// real arena-resident body exhibits when its descendants ink below the band.
struct SolidBody;
impl Renderable for SolidBody {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Paint TALLER than the committed band, anchored at the band top —
        // this is the overflow: ink lands from `bounds.origin.y` down to
        // `bounds.origin.y + BODY_PAINT_H`, well below the `BAND_H` band.
        let overflow_rect = openapp_geo::space::Rect {
            origin: bounds.origin,
            size: Size {
                width: bounds.size.width,
                height: BODY_PAINT_H,
            },
        };
        ctx.painter
            .fill_rect(overflow_rect, &Paint::Solid(BODY_COLOR));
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
                    // Fill the offered width; fall back to the window width (never 0,
                    // which would collapse the group + miss the header click).
                    width: width.unwrap_or(WINDOW_SIZE.width),
                    height: BAND_H,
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

// SEAM-TEST-TAXONOMY: cell=D2 × L8; kind=painted-frame; mechanism=connected/arena DisclosureGroup clips its body band (Widget::clip_children) so the body's descendants do NOT paint below the band and overdraw whatever sits beneath the group — the connected paint path, NOT the inline __test-support path
#[test]
fn connected_disclosure_body_overflow_is_clipped_to_band() {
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

        // Build: column { DisclosureGroup{ body: SolidBody } }. The DG is the
        // sole child, so the overflow region below the band is empty
        // background — the canvas any body ink there would clobber.
        let expanded: Signal<bool> = Signal::new(false);
        let dg = openapp_widget::build_arena::paint_build(|| {
            DisclosureGroup::new("Section", expanded.clone()).body(SolidBody)
        });

        let root = || WidgetApp::root(column().child(dg));
        let app = WidgetApp::new_once(root);
        let mut harness = {
            let __w606_mount_app = app;
            let __w606_mount_size = WINDOW_SIZE;
            openapp_widgets_testkit::MountSpec::new(__w606_mount_size)
                .unpainted()
                .install(__w606_mount_app)
        };

        // Warm-up: register the body in the arena + run the connected
        // natural-measure pass (re-homes `measured_body_height = BAND_H`) +
        // capture the header bounds for the click hit-test.
        {
            let __w606_frame_count: u64 = 4;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        // Drive the production header-click toggle (collapsed → expanded). The
        // header is the top `HEADER_H` band of the DisclosureGroup, which sits
        // at the top of the window (the root column places the DG first).
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseDown {
                pos: openapp_geo::space::Point::new(40.0, 16.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
                click_count: 1,
            }
            .build(),
        );
        harness.dispatch_event(
            &openapp_platform::input_recipe::MouseUp {
                pos: openapp_geo::space::Point::new(40.0, 16.0),
                button: MouseButton::Left,
                modifiers: Modifiers::NONE,
            }
            .build(),
        );
        // Settle: the toggle re-solves (Fix A subscribed the body placement to
        // `expanded` + the animated value as LayoutAffecting); reduce-motion
        // snaps the animation to `BAND_H`, the natural-measure re-home lands.
        {
            let __w606_frame_count: u64 = 6;
            let _ = harness.now();
            for _ in 0..__w606_frame_count {
                let _ = harness.tick();
            }
        };

        assert!(
            expanded.peek(),
            "[setup] the header click must toggle expanded=true (if false the \
             click missed the header — the group geometry drifted)."
        );

        // ── Geometry of the probe. ──
        //
        // The DisclosureGroup is the first child of the root column, anchored
        // at the window top-left. Its body band starts at y = HEADER_H and is
        // `BAND_H` tall → band = [HEADER_H, HEADER_H + BAND_H). The body PAINTS
        // to y = HEADER_H + BODY_PAINT_H. The OVERFLOW region is [HEADER_H +
        // BAND_H, HEADER_H + BODY_PAINT_H). Probe a pixel well inside the
        // overflow region (below the band) but inside the body's x-extent.
        let band_bottom = HEADER_H + BAND_H; // 72
        let probe_x = (WINDOW_SIZE.width as u32) / 2; // 160
        let probe_y = (band_bottom + 30.0) as u32; // 102 — 30px below the band

        let body_raw = [BODY_COLOR.r(), BODY_COLOR.g(), BODY_COLOR.b(), 0xFF];

        // Non-vacuity sanity: the band ITSELF (inside [HEADER_H, band_bottom))
        // must actually show the body color — proving the body painted through
        // the connected runtime walk (so the overflow clip is the only
        // variable). Probe the vertical middle of the band.
        let in_band_y = (HEADER_H + BAND_H * 0.5) as u32; // 52
        let in_band = harness.pixel_at(probe_x, in_band_y);
        assert!(
            rgb_within(in_band, body_raw, 8),
            "non-vacuity: the body must paint its color INSIDE the band (probe \
             at ({probe_x},{in_band_y}) = {in_band:?}, expected ~{body_raw:?}). \
             If this fails the body never painted via the connected runtime \
             walk and the overflow-clip gate below would be vacuous."
        );

        let probe = harness.pixel_at(probe_x, probe_y);

        assert!(
            !rgb_within(probe, body_raw, 8),
            "bug #17 (DISCLOSURE-CLIP): the DisclosureGroup body overflowed its \
             band on the CONNECTED/arena paint path — the probe at \
             ({probe_x},{probe_y}), which is {} px BELOW the band bottom \
             (y={band_bottom}) but within the body's paint extent, shows the \
             BODY color {body_raw:?} (got {probe:?}). The body's descendants \
             must be CLIPPED to the body band [{HEADER_H}, {band_bottom}) — any \
             ink below the band stale-overdraws whatever the app placed beneath \
             the group. Fix: add `Widget::clip_children(bounds) -> Option<Rect>`, \
             return the body band from `DisclosureGroup`, and install \
             `save()`+`clip_rect(band)`+`restore()` around the body child \
             recursion in `paint_subtree` (mirroring the scroll-viewport clip).",
            probe_y as f32 - band_bottom
        );

        // Stronger pin: with the clip the overflow region is the bare window
        // background (not merely "not the exact body color"). Asserted at a
        // small tolerance so AA fringe at the band edge does not flake (the
        // probe is 30px below the band edge, well clear of any fringe).
        assert!(
            rgb_within(probe, WINDOW_CLEAR, 8),
            "the overflow region 30px below the band must be the bare window \
             background {WINDOW_CLEAR:?} once the body is clipped to its band; \
             got {probe:?}."
        );

        openapp_widget::animation::set_reduce_motion_for_test(false);
        let _ = expanded;
    });
}
