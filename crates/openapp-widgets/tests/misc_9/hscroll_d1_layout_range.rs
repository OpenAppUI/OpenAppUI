//! **hscroll-D1 acceptance witness — LAYOUT-RANGE (`.horizontal(true)`
//! unbounds the X axis).**
//!
//! Originally a RED-first witness for the reshaped-D1 §3.9 layout fix, this
//! acceptance witness now runs under the **scroll opt-in flip** (ARCH §3.9):
//! horizontal scroll is OPT-IN, so this fixture requests it via
//! `.horizontal(true)`. What it certifies is unchanged in spirit — that an
//! unbounded (`MaxContent`) content-root cross axis gives the X axis genuine
//! range — but the mechanism that SELECTS the unbounded cross axis moved from
//! "the universal default" to "the `.horizontal(true)` opt-in".
//!
//! Under the flip: the DEFAULT (`.horizontal(false)`) solves the content root
//! with a `Definite(viewport_width)` cross axis (the same pin the pre-hscroll-
//! D1 P4.15.10 contract used), so a wrapping column fills the width and
//! `max_x ≡ 0`. `.horizontal(true)` makes the cross axis `MaxContent`
//! (unbounded), so the content reports its full natural width.
//!
//! # Fixture — REAL constraint-respecting content (the discriminator)
//!
//! Content is a `Column` holding a single very-long UNBROKEN word (no break
//! opportunities) inside a `.horizontal(true)` ScrollArea. Under the
//! `MaxContent` cross axis that `.horizontal(true)` selects, the word cannot
//! wrap, so it measures its full UNWRAPPED width ≫ the viewport → `max_x > 0`.
//! (Were this a DEFAULT `.horizontal(false)` area, the `Definite(viewport_
//! width)` cross axis would wrap it to `content.width ≈ viewport.width` →
//! `max_x == 0`, the very default this file's `.horizontal(true)` opts out
//! of.) A naive leaf that IGNORES its width constraint would overflow under
//! EITHER cross axis and be a useless discriminator — the fixture MUST be real
//! wrapping content.
//!
//! # What it pins (behavioral, band-aid-immune)
//!
//! Drive the REAL arena path: `Runtime::layout` + a paint pass populate the
//! controller's `content_size` (committed by the connected scroll-content-
//! root solve's `commit_scroll_content_size`) and `viewport_size` (set by
//! the ScrollArea paint body). Then:
//!  - ASSERT-A: the solved `content.width` exceeds the viewport width → so
//!    `max_x = content.width − viewport.width > 0` (the `.horizontal(true)`
//!    MaxContent cross axis reported the word's full natural width).
//!  - ASSERT-B: `scroll_to(Point { x: 5000, y: 0 })` lands `offset.x` at
//!    `max_x` (> 0), proving the per-axis clamp HONORS the range.
//!
//! # Mutation resistance
//!
//! A "fix" that merely lets `offset.x` go non-zero in `clamp_offset` WITHOUT
//! solving a wider content is defeated by ASSERT-A (the solved `content.width`
//! itself — read off the controller, the production content_size producer —
//! must exceed the viewport). A "fix" that solves a wide content but never
//! threads it to the clamp is defeated by ASSERT-B (the positive landed
//! offset at exactly `max_x`). A flip that drops the `horizontal` threading
//! (so `.horizontal(true)` no longer unbounds the cross axis) RE-REDs
//! ASSERT-A.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-hscroll \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test hscroll_d1_layout_range
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Widget};
use openapp_widgets::{column, scroll_area, text, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

#[test]
fn content_wider_than_viewport_yields_positive_max_x_and_clamps_offset_x_above_zero() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            // A single very-long unbroken word — wraps to viewport width under
            // a Definite cross-axis pin (HEAD), measures its full unwrapped
            // width under MaxContent (the fix).
            let long_word = "M".repeat(400);
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0xD1_00_01).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(column().child(text(long_word)))
                    .with_controller(controller)
                    .horizontal(true)
            });

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            // Drive the REAL connected layout pass (the production
            // content_size producer: the change-guarded
            // commit_scroll_content_size commit off the connected
            // scroll-content-root solve) + a paint pass (so the ScrollArea
            // paint body commits viewport_size from the painted bounds).
            let info = skia_safe::ImageInfo::new_n32_premul(
                (VIEWPORT.width as i32, VIEWPORT.height as i32),
                None,
            );
            let mut surface =
                skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
            surface
                .canvas()
                .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
            let mut painter = openapp_paint::test_support::build_test_painter(surface);
            runtime.layout(VIEWPORT);
            runtime.paint(&mut painter);

            // Vacuity: viewport committed as expected.
            let vp = observer.viewport_size_signal().get();
            assert!(
                (vp.width - VIEWPORT.width).abs() < 1.0,
                "fixture/vacuity: the controller's viewport_size.width must be \
                 the viewport width ({}); got {}",
                VIEWPORT.width,
                vp.width,
            );

            let content = observer.content_size_signal().get();
            let max_x = (content.width - vp.width).max(0.0);

            // ── ASSERT-A — the SOLVED content width exceeds the viewport. ──
            // At HEAD the ScrollViewport pins the content-root cross axis to
            // viewport_width, so the unbroken word wraps and content.width ==
            // viewport.width == 200 → max_x == 0. RED.
            assert!(
                content.width > vp.width + 1.0,
                "hscroll-D1 LAYOUT-RANGE (ASSERT-A): the connected \
                 scroll-content-root solve must report the content's NATURAL \
                 (unwrapped) width, which exceeds the viewport width ({}), \
                 giving max_x = {} > 0. At HEAD the ScrollViewport contribution \
                 pins the content-root cross axis to viewport_width (shadow.rs \
                 Definite(viewport_width) × MaxContent), so the unbroken word \
                 wraps to content.width == viewport.width and max_x == 0 — \
                 horizontal scroll is structurally dead at the layout level. \
                 The fix is MaxContent × MaxContent (no cross-axis pin). Got \
                 content_size {:?}, max_x {}.",
                vp.width,
                max_x,
                content,
                max_x,
            );

            // ── ASSERT-B — the per-axis clamp HONORS the positive X range. ──
            // A direct scroll_to with a huge target must land offset.x at
            // max_x (> 0), proving clamp_offset's max_x is now live, not 0.
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(5000.0, 0.0),
            );
            let landed = observer.offset_signal().get();
            assert!(
                landed.x > 0.0,
                "hscroll-D1 LAYOUT-RANGE (ASSERT-B): after scroll_to(x=5000), \
                 the clamped offset.x must be positive (it lands at max_x = \
                 content.width − viewport.width = {}). At HEAD max_x == 0 so \
                 offset.x clamps back to 0. Got offset {:?}.",
                max_x,
                landed,
            );
            // It must land AT max_x (within tolerance) — the clamp upper bound
            // is genuinely max_x, not some other positive constant.
            assert!(
                (landed.x - max_x).abs() < 1.0,
                "hscroll-D1 LAYOUT-RANGE (ASSERT-B'): offset.x must clamp to \
                 exactly max_x = {}; got {}",
                max_x,
                landed.x,
            );
        });
    });
}
