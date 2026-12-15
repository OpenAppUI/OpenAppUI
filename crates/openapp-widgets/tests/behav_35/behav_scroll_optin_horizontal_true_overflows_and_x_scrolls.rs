//! **scroll opt-in FLIP — `.horizontal(true)` STILL overflows + X-scrolls.**
//!
//! AP#15 behavioral witness for the opt-out → opt-in horizontal-scroll flip
//! (ARCH §3.9). This certifies that after the flag MOVES INTO the solve,
//! `.horizontal(true)` STILL delivers genuine 2D scroll: the content root is
//! solved with `MaxContent` on the cross (X) axis, so wide/unwrappable content
//! reports its full natural width, overflows the viewport (`max_x > 0`), and
//! the X translate is live.
//!
//! # Fixture — a single very-long UNBREAKABLE word (no break opportunities)
//!
//! Mirrors `hscroll_d1_layout_range`'s discriminator. Under a `MaxContent`
//! cross axis (`.horizontal(true)`) the word cannot wrap, so it measures its
//! full unwrapped width ≫ the viewport → `content.width > viewport.width` →
//! `max_x > 0`. (Note: this fixture ALSO overflows under the pre-flip HEAD
//! default, so this file is GREEN both before and after the flip — its job is
//! the POST-flip regression pin that opt-in 2D survives the flag's move into
//! the solve, NOT to be RED at HEAD.)
//!
//! # What it pins (band-aid-immune)
//!
//! - ASSERT-A: `content.width > viewport.width + 1.0` — the unwrappable word
//!   measured its full natural width under the now-`MaxContent` cross axis, so
//!   `max_x > 0`. Defeats a fix that flips the default but forgets that
//!   `.horizontal(true)` must UNBOUND the cross axis.
//! - ASSERT-B: `scroll_to({x: HUGE, y: 0})` (a target that OVERSHOOTS max_x)
//!   lands `offset.x == max_x (> 0)` — the X translate is live under
//!   `.horizontal(true)` and clamps to exactly max_x. Defeats a fix that
//!   unbounds width but leaves the X-pin (`scroll_offset` forcing offset.x=0),
//!   and a clamp-only fix (caught by ASSERT-A).
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-scrollflip \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_scroll_optin_horizontal_true_overflows_and_x_scrolls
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
fn horizontal_true_content_overflows_and_x_offset_advances() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            // A single very-long unbreakable word (no break opportunities) —
            // measures its full unwrapped width under the MaxContent cross axis
            // that `.horizontal(true)` selects.
            let long_word = "W".repeat(400);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xF100003).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(column().child(text(long_word)))
                    .with_controller(controller)
                    .horizontal(true)
            });

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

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

            let vp = observer.viewport_size_signal().get();
            assert!(
                (vp.width - VIEWPORT.width).abs() < 1.0,
                "fixture/vacuity: viewport_size.width must be {}; got {}",
                VIEWPORT.width,
                vp.width,
            );

            let content = observer.content_size_signal().get();
            let max_x = (content.width - vp.width).max(0.0);

            // ── ASSERT-A — `.horizontal(true)` unbounds the cross axis. ──
            assert!(
                content.width > vp.width + 1.0,
                "scroll opt-in FLIP (ASSERT-A): with `.horizontal(true)` the \
                 connected scroll-content-root solve must make the cross (X) \
                 axis MaxContent (unbounded), so the unbreakable word reports \
                 its full natural width ≫ the viewport width ({}) → max_x = {} \
                 > 0. A flip that forgets to unbound the cross axis under \
                 `.horizontal(true)` would wrap/pin content.width to the \
                 viewport. Got content_size {:?}, max_x {}.",
                vp.width,
                max_x,
                content,
                max_x,
            );

            // ── ASSERT-B — the X translate is LIVE under `.horizontal(true)`. ──
            // Overshoot max_x deliberately (50000 ≫ any plausible content
            // width) so the offset clamps to EXACTLY max_x — proving the clamp
            // ceiling is the genuine X range, not the raw target.
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(50_000.0, 0.0),
            );
            let landed = observer.offset_signal().get();
            assert!(
                landed.x > 0.0 && (landed.x - max_x).abs() < 1.0,
                "scroll opt-in FLIP (ASSERT-B): after scroll_to(x=50000) the \
                 clamped offset.x must land at max_x = {} (> 0), proving the X \
                 translate is live under `.horizontal(true)` (scroll_offset \
                 does NOT pin offset.x = 0 when horizontal is enabled). Got \
                 offset {:?}.",
                max_x,
                landed,
            );
        });
    });
}
