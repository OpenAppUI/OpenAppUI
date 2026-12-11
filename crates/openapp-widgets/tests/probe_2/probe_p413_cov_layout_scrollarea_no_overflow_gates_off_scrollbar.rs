//! **P4.13 coverage probe — ScrollArea no-overflow scrollbar gate.**
//!
//! POSITIVE-PATH / CORRECTNESS coverage for the visibility gate at
//! `crates/openapp-widgets/src/scroll.rs` `ScrollArea::paint` ~:501:
//!
//! ```ignore
//! // Step 6 — paint the scrollbar overlay.
//! if content.height > bounds.size.height {
//!     self.paint_scrollbar(ctx, bounds, offset_y, max_offset_y, content.height);
//! }
//! ```
//!
//! When the child content FITS inside the viewport
//! (`content.height <= bounds.size.height`) the scrollbar overlay must
//! NOT be painted: there is nothing to scroll, so the macOS-style
//! overlay scrollbar stays hidden. The overlay is drawn exclusively via
//! `Painter::fill_rrect` (track + thumb, `scroll.rs` ~:573,580 — radius
//! = `SCROLLBAR_WIDTH * 0.5`); the child fill uses `fill_rect`. So
//! "no scrollbar overlay" is observable as "zero `fill_rrect` calls
//! recorded for the no-overflow paint".
//!
//! # Why this is NOT vacuous / IS band-aid-immune
//!
//! `paint_scrollbar` is guarded by TWO independent conditions:
//!   1. the OVERFLOW gate at ~:501 (`content.height > bounds.height`),
//!      the gate under test; AND
//!   2. an internal VISIBILITY-window gate (`scroll.rs` ~:544 —
//!      `is_dragging || scrollbar_visible_until > now`).
//!
//! A freshly `build()`-ed `ScrollArea` arms the visibility window to
//! `now + SCROLLBAR_AUTOHIDE` (2 s) at construction (`scroll.rs` :426),
//! so on its FIRST paint the visibility gate is OPEN. That means the
//! ONLY thing suppressing the overlay in the content-fits case is the
//! overflow gate at ~:501. If that gate regressed to "always paint",
//! the armed visibility window would let the overlay through and this
//! test's `fill_rrect == 0` assertion would flip RED. So the assertion
//! is genuinely load-bearing on the ~:501 condition.
//!
//! To prove the apparatus is live (not silently broken into a vacuous
//! "nothing ever paints rrect"), the test ALSO paints an OVERFLOW
//! ScrollArea (content >> viewport) at the same bounds with the same
//! fresh-build visibility arming, and asserts that path DOES record
//! `fill_rrect` overlay calls. Same painter, same bounds, same arming —
//! only `content.height` differs — so the delta isolates the ~:501
//! gate.
//!
//! # DEDUP
//!
//! Every existing ScrollArea paint test exercises the OVERFLOW regime
//! only and never asserts the no-overflow side of the gate:
//!   - `scroll_area_basics.rs` — child height 5000 / 1000 (overflow);
//!     asserts clip ordering + child translate, ignores `fill_rrect`.
//!   - `seam_p3_7_10_scrollarea_offset_reactivity.rs` — child height
//!     1000 (overflow); `fill_rrect` is a no-op in its recorder.
//!   - `seam_p3_7_10_scrollarea_thumb_roi_pixel.rs` — child height 1000
//!     (overflow); pins thumb ROI pixels (overlay PRESENT).
//!   - `seam_p4_2_0c_*` / `seam_p4_theme_fix4_*` — overlay theme/contrast
//!     (overlay PRESENT).
//! A regression that ALWAYS painted the scrollbar would pass every one
//! of those. This probe is the first to pin the content-fits gate-OFF
//! branch.

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::scroll_area;

#[allow(unused_imports)]
use crate::common;
use common::on_main;
use openapp_paint::test_support::mock::{MockPainter, PaintCall, Recorded};

// ─── Test child: paints a single fill_rect at its bounds, of a fixed
//     extent. The child's reported layout size (= content_size) is what
//     drives the overflow gate. ──────────────────────────────────────────

struct FixedHeightChild {
    /// Natural (intrinsic) height the child reports from layout.
    height: f32,
}

impl Renderable for FixedHeightChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}

impl Widget for FixedHeightChild {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: VIEWPORT_W,
            height: self.height,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedHeightChild"
    }
}

const VIEWPORT_W: f32 = 200.0;
const VIEWPORT_H: f32 = 100.0;

/// Drive the REAL arena path: register a freshly-built ScrollArea (child of
/// `content_h` natural height) as the runtime root, layout + paint at a
/// `VIEWPORT_W × VIEWPORT_H` viewport into an `MockPainter`, and return
/// (child fill_rect count, overlay fill_rrect count). The arena recursion
/// paints the registered child (fill_rect) inside the scroll scope and the
/// scrollbar overlay (fill_rrect) via `paint_over_children` afterwards. A
/// fresh `build()` arms the visibility window to `now + 2s`, so the
/// visibility gate is OPEN for both regimes — isolating the vertical-overflow
/// gate as the sole overlay differentiator.
fn paint_counts(content_h: f32, raw: u64) -> (usize, usize) {
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let area = runtime.scope_run(|| scroll_area(FixedHeightChild { height: content_h }));
    let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(scroll_id);
    let mut painter = MockPainter::new();
    runtime.layout(Size {
        width: VIEWPORT_W,
        height: VIEWPORT_H,
    });
    runtime.paint(&mut painter);

    let child_fills = painter
        .ordered()
        .iter()
        .filter(|op| matches!(op, Recorded::Call(PaintCall::FillRect { rect: _, .. })))
        .count();
    let overlays = painter
        .ordered()
        .iter()
        .filter(|op| {
            matches!(
                op,
                Recorded::Call(PaintCall::FillRrect {
                    rect: _,
                    radius: _,
                    ..
                })
            )
        })
        .count();
    (child_fills, overlays)
}

/// CORE: content (80) fits inside the viewport (100) → the child fill
/// IS recorded but ZERO scrollbar overlay `fill_rrect` calls are made.
/// The overflow gate at scroll.rs ~:501 suppresses the overlay. With a
/// freshly-built area the visibility window is armed, so this asserts
/// the OVERFLOW gate specifically (band-aid-immune).
///
/// COVERAGE-PROBE: dimension=layout/paint; case=ScrollArea content-fits
/// no-scrollbar gate-OFF branch (content.height <= viewport.height).
#[test]
fn scrollarea_content_fits_paints_child_but_no_scrollbar_overlay() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Positive control: OVERFLOW regime DOES paint the overlay.
            //    Same bounds (viewport 100), same fresh-build visibility
            //    arming — only content.height differs (400 > 100). Proves
            //    the apparatus is live and the visibility gate is OPEN, so
            //    a no-overflow zero-overlay result is attributable solely
            //    to the ~:501 overflow gate, not to a dead/closed path.
            let (overflow_child_fills, overflow_overlays) = paint_counts(400.0, 0xD1_0F_01);
            assert!(
                overflow_child_fills >= 1,
                "control: overflow ScrollArea must paint its child fill_rect; got {overflow_child_fills}"
            );
            assert!(
                overflow_overlays >= 1,
                "control: overflow ScrollArea (content 400 > viewport 100, visibility \
                 window armed by fresh build) MUST paint the scrollbar overlay via \
                 fill_rrect — if this is 0 the apparatus cannot witness the gate and \
                 the no-overflow assertion below would be vacuous. got {overflow_overlays}"
            );

            // ── Under test: content (80) FITS the viewport (100).
            //    content.height (80) <= bounds.size.height (100) → the
            //    ~:501 gate is FALSE → paint_scrollbar is NOT called →
            //    zero overlay fill_rrect ops, while the child body still
            //    paints (child fill_rect recorded).
            let (fits_child_fills, fits_overlays) = paint_counts(80.0, 0xD1_0F_02);

            assert!(
                fits_child_fills >= 1,
                "content-fits ScrollArea must still paint its child body (fill_rect); \
                 got {fits_child_fills} — the child path must run so the zero-overlay \
                 result reflects the gate, not a no-paint short-circuit"
            );

            assert_eq!(
                fits_overlays, 0,
                "content-fits ScrollArea (content 80 <= viewport 100) MUST NOT paint \
                 the scrollbar overlay: there is nothing to scroll, so the macOS \
                 overlay scrollbar stays hidden. The overflow gate at scroll.rs ~:501 \
                 (`if content.height > bounds.size.height`) must suppress paint_scrollbar. \
                 Recorded {fits_overlays} fill_rrect overlay op(s) — a regression to \
                 always-paint (the visibility window is armed on a fresh build, so the \
                 ~:501 gate is the sole suppressor) would land here."
            );
        });
    });
}
