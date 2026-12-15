//! **scroll-2 BEHAVIORAL witness — `.horizontal(false)` never translates the
//! content on the X axis, even when `offset.x` was written through the
//! axis-agnostic public `ScrollController` API.**
//!
//! Band-aid-immune regression for the scroll-2 defect: the p62-11 horizontal
//! gate suppresses the THREE X-axis input/paint sites (wheel-X delta, X-thumb
//! drag-start, bottom X-overlay strip) but did NOT zero `offset.x` in the
//! single render-time 2D translate reader, `Widget::scroll_offset()` — the one
//! value the runtime's `paint_subtree` recursion feeds into
//! `ctx.painter.translate(-off.x, -off.y)` (`runtime.rs`). `offset.x` is
//! reachable while horizontal scroll is DISABLED through the axis-agnostic
//! public [`ScrollController`] surface — `ensure_visible(wide_rect)`,
//! `scroll_to(Point{x>0,..})`, `scroll_by`, or a pre-loaded `with_controller`
//! controller — none of which consult `horizontal_enabled`. The buggy reader
//! then translated the child left by `offset.x`, clipping its left edge
//! off-screen with NO X scrollbar (suppressed) and NO X-wheel / X-drag
//! (gated off) to scroll it back: permanently clipped, unrecoverable content.
//!
//! # What it pins (the single 2D translate reader)
//!
//! `scroll_offset()` IS the value the runtime translates by. The witness mounts
//! a `.horizontal(false)` ScrollArea into a live `Runtime`, warms it up so the
//! committed `viewport_size` / `content_size` make the offset clamp live, then
//! drives `offset.x` POSITIVE through the controller API (the only path that
//! can — the gated input sites can't), and asserts the area-level
//! `scroll_offset()` the runtime reads:
//!
//! - **`.horizontal(false)`:** `scroll_offset().x == 0.0` regardless of the
//!   axis-agnostic write — so the runtime's `translate(-off.x, …)` is a 0-px
//!   X translate and the content is never shifted off-screen. The Y component
//!   is PRESERVED (the per-axis fix does not over-reach onto Y).
//! - **OPT-IN (`.horizontal(true)`, no-regression):** the SAME controller-API
//!   write DOES surface in `scroll_offset().x > 0` — the enabled translate
//!   path is unchanged, so the X-pin is disable-only. (Under the scroll opt-in
//!   flip, §3.9, this is opt-in — it was the pre-flip default arm.)
//!
//! # Why this is band-aid-immune
//!
//! It asserts the REAL render-time reader (`scroll_offset()`), not a getter on
//! `horizontal_enabled`, an inert flag, or the input-site gates the existing
//! `behav_p62_scrollarea_horizontal_gate` already covers (that file drives only
//! the WHEEL path, which is gated upstream — it never exercises the controller
//! API while horizontal is disabled, so this path was genuinely untested). A
//! "return the flag" stub cannot satisfy BOTH `scroll_offset().x == 0` under
//! `false` AND `scroll_offset().x > 0` under the default with the IDENTICAL
//! controller write — only zeroing X in the reader does. The Y-preserved +
//! default-on legs are the over-reach / no-regression fences.
//!
//! # AP#18 revert-replay
//!
//! Revert the `scroll_offset()` `if !horizontal_enabled { x = 0 }` guard → the
//! `.horizontal(false)` assertion RE-REDs: `scroll_offset().x` reports the
//! clamped 710 the controller wrote, proving the content would translate
//! 710px left. GREEN ⇔ the render-time reader pins X to 0 when disabled.
//! (NOTE, scroll opt-in flip §3.9: `horizontal_enabled` now ALSO drives the
//! content-root cross-axis solve — but THIS witness's leaf ignores its width
//! constraint, so its `content_size` is identical under either cross axis;
//! the observable this pins is exclusively the `scroll_offset()` X-pin, which
//! the revert target still isolates.)
//!
//! Run (single named target only):
//! ```text
//! CARGO_TARGET_DIR=/tmp/p62-target cargo test -p openapp-widgets \
//!   --features __test-support \
//!   --test behav_p62_scrollarea_horizontal_disabled_no_x_translate
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 300.0,
};
// Asymmetric natural extent → both axes overflow (max_x = 800, max_y = 600),
// so a per-axis fix is distinguishable from a both-axes one and there is real
// X range for the controller-API write to land in.
const NATURAL: Size = Size {
    width: 1000.0,
    height: 900.0,
};

/// Intrinsically wide+tall leaf (reports its natural extent verbatim so both
/// axes have scroll range). Mirrors the `behav_p62_scrollarea_horizontal_gate`
/// `BigLeaf` fixture.
struct BigLeaf {
    natural: Size,
}

impl Renderable for BigLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}

impl Widget for BigLeaf {
    // The natural size whatever the constraints, floored so the content
    // stays wider than the viewport.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.natural))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_min_width(openapp_widget::Dimension::Px(self.natural.width))
            .with_min_height(openapp_widget::Dimension::Px(self.natural.height))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BigLeaf"
    }
}

/// Mount a fresh ScrollArea (configured by `configure`) into a live Runtime,
/// warm it up (so the committed viewport_size / content_size make the offset
/// clamp live), then write `offset` POSITIVE via the axis-agnostic controller
/// API and return the area-level `scroll_offset()` the runtime's
/// `paint_subtree` translate reader consumes.
///
/// `write_offset(&controller)` is the axis-agnostic public-API write under test
/// (e.g. `ensure_visible(wide_rect)` / `scroll_to(...)`) — the ONLY path that
/// can advance `offset.x` while horizontal scroll is disabled (the wheel-X /
/// X-drag input sites are gated off).
fn translate_after_controller_write(
    configure: impl FnOnce(openapp_widgets::ScrollArea<BigLeaf>) -> openapp_widgets::ScrollArea<BigLeaf>,
    write_offset: impl FnOnce(&ScrollController),
    window_tag: u64,
) -> openapp_geo::space::Point<openapp_geo::space::Content> {
    let controller = ScrollController::new();
    let observer = controller.clone();
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_tag).unwrap()));
    let builder =
        runtime.scope_run(|| scroll_area(BigLeaf { natural: NATURAL }).with_controller(controller));
    let area = configure(builder);

    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);

    // Warmup tick — layout + paint commit viewport_size / content_size so the
    // offset clamp in `scroll_offset()` is live for the write below.
    {
        let mut warm = MockPainter::new();
        runtime.tick(&[], VIEWPORT, &mut warm);
    }

    // Drive the offset POSITIVE through the axis-agnostic controller API — the
    // path the input gates can't suppress (the heart of scroll-2).
    write_offset(&observer);
    // The frame the runtime paints after the write publishes the translation.
    {
        let mut frame = MockPainter::new();
        runtime.tick(&[], VIEWPORT, &mut frame);
    }

    // Read the SINGLE 2D translate reader the runtime's `paint_subtree` feeds
    // into `translate(-off.x, -off.y)`. Reading it via the arena is exactly
    // how the runtime consumes it.
    // The `Ref` guard is a tail-expression temporary; since edition 2024 it
    // drops before the fn-local `runtime` (the p7-3-01b `let` binding that
    // used to force that order is no longer needed).
    // w5-14b: the declared viewport's PUBLISHED child translation.
    runtime
        .published_child_scroll_for_test(scroll_id)
        .expect("a declared ScrollArea publishes a child scroll translation")
}

/// `.horizontal(false)`: an `ensure_visible(wide_rect)` write advances the raw
/// controller `offset.x` to 710 (clamped to content), but the render-time
/// translate reader the runtime consumes pins X to 0 — so the content is never
/// shifted off-screen — WHILE the Y component is preserved (no over-reach).
#[test]
fn horizontal_false_pins_x_translate_to_zero_after_controller_write_keeps_y() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ensure_visible on a rect off the RIGHT edge AND below the top →
            // forces offset.x = 900+10-200 = 710 and offset.y = 500+10-300 =
            // 210 in the raw controller (both axes written through the
            // axis-agnostic API). Verify the raw write first (vacuity).
            let off = translate_after_controller_write(
                |b| b.horizontal(false),
                |c| {
                    c.ensure_visible(openapp_geo::space::Rect {
                        origin: openapp_geo::space::Point::new(900.0, 500.0),
                        size: Size {
                            width: 10.0,
                            height: 10.0,
                        },
                    });
                    // Vacuity: the axis-agnostic API DID advance the RAW offset
                    // on both axes (so the X-zeroing below is meaningful).
                    let raw = c.offset_signal().get();
                    assert!(
                        (raw.x - 710.0).abs() < 0.5 && (raw.y - 210.0).abs() < 0.5,
                        "vacuity: ensure_visible(wide rect) must write raw \
                         offset ≈ (710, 210); got {raw:?}",
                    );
                },
                0x62_5c_01,
            );

            // ── ASSERT-X-PINNED — the translate reader zeroes X. ──
            assert_eq!(
                off.x, 0.0,
                "scroll-2 `.horizontal(false)`: `scroll_offset()` (the single 2D \
                 translate reader the runtime feeds into `translate(-off.x, …)`) \
                 must pin X to 0 even when `offset.x` was written to 710 through \
                 the axis-agnostic controller API. At the unfixed HEAD it returned \
                 the clamped 710, translating the content 710px left off-screen \
                 with no X scrollbar and no way to scroll it back. Got {off:?}.",
            );

            // ── ASSERT-Y-PRESERVED — the per-axis fix does not over-reach. ──
            assert!(
                (off.y - 210.0).abs() < 0.5,
                "scroll-2 `.horizontal(false)`: the X-pin must NOT touch the Y \
                 translate — `scroll_offset().y` must still carry the controller's \
                 Y write (≈210). Got {off:?}. (If RED, the fix over-reached onto \
                 the Y axis.)",
            );
        });
    });
}

/// `.horizontal(false)` + `scroll_to`: a DIFFERENT axis-agnostic entry point
/// (direct `scroll_to(Point{x>0,..})`) is also pinned — proves the fix lives in
/// the render-time reader, not in any one controller method.
#[test]
fn horizontal_false_pins_x_translate_to_zero_after_scroll_to() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let off = translate_after_controller_write(
                |b| b.horizontal(false),
                |c| c.scroll_to(openapp_geo::space::Point::new(500.0, 400.0)),
                0x62_5c_02,
            );

            assert_eq!(
                off.x, 0.0,
                "scroll-2 `.horizontal(false)`: `scroll_to(Point{{x:500,..}})` must \
                 not translate the content on X — `scroll_offset().x` must be 0. \
                 Got {off:?}.",
            );
            assert!(
                (off.y - 400.0).abs() < 0.5,
                "scroll-2 `.horizontal(false)`: `scroll_to` Y must be preserved \
                 (≈400). Got {off:?}.",
            );
        });
    });
}

/// DEFAULT (`.horizontal(true)`, no-regression): the IDENTICAL controller-API
/// write DOES surface in the translate reader's X — so the fix is X-disable-only
/// and the back-compat 2D translate path is byte-identical.
#[test]
fn default_horizontal_still_translates_x_after_controller_write() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // w5-115 — the reveal's window is the controller's scroll viewport
            // (the body less the band the overflowing horizontal axis's
            // Interactive strip reserves), read at the write.
            let viewport_h = std::cell::Cell::new(0.0_f32);
            let off = translate_after_controller_write(
                |b| b.horizontal(true), // scroll opt-in (§3.9): request 2D explicitly
                |c| {
                    viewport_h.set(c.viewport_size_signal().peek().height);
                    c.ensure_visible(openapp_geo::space::Rect::<openapp_geo::space::Content> {
                        origin: openapp_geo::space::Point::new(900.0, 500.0),
                        size: Size {
                            width: 10.0,
                            height: 10.0,
                        },
                    });
                },
                0x62_5c_03,
            );

            // ── ASSERT-X-KEPT — default-on still translates X. ──
            assert!(
                (off.x - 710.0).abs() < 0.5,
                "scroll-2 DEFAULT (`.horizontal(true)`): the SAME `ensure_visible` \
                 write must STILL surface in `scroll_offset().x` (≈710) — the fix \
                 is X-disable-only and the back-compat translate path is \
                 byte-identical. Got {off:?}.",
            );
            // The rect's bottom (510) at the scroll viewport's bottom.
            let want_y = 510.0 - viewport_h.get();
            assert!(
                (off.y - want_y).abs() < 0.5,
                "scroll-2 DEFAULT: Y translate must also be carried (the rect's bottom 510 at the scroll \
                 viewport's bottom: ≈{want_y}). Got {off:?}.",
            );
        });
    });
}
