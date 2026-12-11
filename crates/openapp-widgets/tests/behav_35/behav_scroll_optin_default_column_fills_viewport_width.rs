//! **scroll opt-in FLIP — DEFAULT column FILLS the viewport width (X pinned).**
//!
//! AP#15 behavioral witness for the opt-out → opt-in horizontal-scroll flip
//! (ARCH §3.9). Under the flip a DEFAULT `scroll_area(column(...))` — with NO
//! `.horizontal(true)` — solves its content root with the viewport width as
//! DEFINITE cross-axis available space, so the `column`'s constraint-
//! respecting `Text` leaf WRAPS to the viewport width and the content's solved
//! width equals the viewport width. `max_x = max(0, content.width −
//! viewport.width) ≡ 0` — horizontal scroll is inert by default; only Y
//! scrolls.
//!
//! # Fixture — REAL wrapping content (the discriminator)
//!
//! Content is a `Column` holding a LONG sentence with break opportunities
//! (spaces between words). This is the discriminator that separates the two
//! defaults:
//!  - PRE-FLIP HEAD (`MaxContent` cross axis): the sentence measures its full
//!    NATURAL one-line width, which far exceeds the 200px viewport →
//!    `content.width ≫ viewport.width` → ASSERT-A FAILS (content.width is not
//!    ≈ viewport.width) and ASSERT-B FAILS (max_x > 0).
//!  - POST-FLIP (`Definite(viewport.width)` cross axis): Taffy passes the
//!    definite width budget into the leaf's `measure_context`, the sentence
//!    wraps to the viewport width → `content.width == viewport.width` →
//!    max_x == 0. GREEN.
//!
//! A single unbreakable word would NOT discriminate the wrap (it overflows
//! under BOTH defaults), which is why this witness uses a wrappable sentence
//! (mirrors the plan's LONG_WRAPPING_SENTENCE). The complementary
//! `.horizontal(true)` witness uses the unbreakable word.
//!
//! # What it pins (band-aid-immune)
//!
//! Drives the REAL arena path: `Runtime::layout` + a paint pass populate the
//! controller's `content_size` (via the connected scroll-content-root solve's
//! `commit_scroll_content_size`) and `viewport_size` (set by the ScrollArea
//! paint body). Then:
//!  - ASSERT-A: `content.width == viewport.width` (± epsilon) — the definite
//!    cross axis makes the column fill (and its text wrap to) the viewport.
//!  - ASSERT-B: `max_x = max(0, content.width − viewport.width) == 0` — X is
//!    structurally inert by default.
//!
//! # Mutation resistance
//!
//! A "fix" that unbounds the cross axis but clamps `offset.x` is defeated by
//! ASSERT-A (the SOLVED content.width, read off the production content_size
//! producer, must equal the viewport width — not merely be clamped). A "fix"
//! that pins the cross axis but leaves a phantom X range is defeated by
//! ASSERT-B.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-scrollflip \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_scroll_optin_default_column_fills_viewport_width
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

/// A long sentence WITH break opportunities (spaces). Its full one-line
/// natural width far exceeds the 200px viewport, but it WRAPS to the viewport
/// width when the leaf receives a definite cross-axis budget.
const LONG_WRAPPING_SENTENCE: &str = "The quick brown fox jumps over the lazy \
     dog while the industrious beavers construct an elaborate dam across the \
     rushing mountain stream near the ancient forest clearing at dawn";

#[test]
fn default_scroll_area_column_fills_viewport_width_and_x_is_inert() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            // DEFAULT scroll_area — NO `.horizontal(true)` call.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xF100001).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(column().child(text(LONG_WRAPPING_SENTENCE)))
                    .with_controller(controller)
            });

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            // Drive the REAL connected layout + paint (content_size committed
            // by the connected scroll-content-root solve; viewport_size set by
            // the ScrollArea paint body).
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

            // ── ASSERT-A — the DEFAULT column FILLS the viewport width. ──
            // Under the flip the content root is solved with the viewport
            // width as DEFINITE cross-axis available space, so the wrapping
            // sentence reflows to content.width == viewport.width. At pre-flip
            // HEAD the MaxContent cross axis makes it report its full one-line
            // natural width ≫ 200 → RED.
            assert!(
                (content.width - vp.width).abs() < 1.0,
                "scroll opt-in FLIP (ASSERT-A): with NO `.horizontal(true)` \
                 the connected scroll-content-root solve must pin the cross \
                 (X) axis to Definite(viewport.width), so a `column(...)` child \
                 FILLS the viewport width ({}) and its wrapping Text reflows to \
                 it — content.width must equal the viewport width. At pre-flip \
                 HEAD the cross axis is MaxContent (unbounded), so the sentence \
                 reports its full one-line natural width ≫ the viewport. Got \
                 content_size {:?} (content.width − viewport.width = {}).",
                vp.width,
                content,
                content.width - vp.width,
            );

            // ── ASSERT-B — X is structurally inert by default. ──
            assert_eq!(
                max_x, 0.0,
                "scroll opt-in FLIP (ASSERT-B): the default definite cross axis \
                 makes max_x = max(0, content.width − viewport.width) ≡ 0 — \
                 horizontal scroll is inert by default (Y-only). At pre-flip \
                 HEAD content.width ≫ viewport.width gives max_x > 0. Got \
                 content_size {:?}, viewport {:?}, max_x {}.",
                content, vp, max_x,
            );
        });
    });
}
