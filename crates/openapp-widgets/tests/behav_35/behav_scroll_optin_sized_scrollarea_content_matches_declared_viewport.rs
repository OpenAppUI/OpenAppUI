//! **scroll opt-in FLIP — a SIZED ScrollArea's content matches the DECLARED
//! viewport width (owner_solved_width idiom).**
//!
//! AP#15 behavioral, risk-driven witness for the opt-out → opt-in
//! horizontal-scroll flip (ARCH §3.9). The flip's default cross-axis budget is
//! the VIEWPORT NODE's SOLVED width — read via the `owner_solved_width` idiom
//! (`shadow.rs`), NOT the window/viewport ARGUMENT. This witness guards the
//! Phase 6.6 A7 sized-ScrollArea interaction (Risk: "Sized-ScrollArea
//! interaction") and the reorder-timing risk ("Viewport-width read timing").
//!
//! # Fixture — a `.width(250)` ScrollArea in a WIDER window
//!
//! `scroll_area(column(text(LONG_WRAPPING_SENTENCE))).width(250.0)` mounted in
//! a 640px-wide window, with NO `.horizontal(true)`. The viewport NODE solves
//! to 250 (its declared width, honored by the `C::ScrollViewport` reconciler
//! arm). The default cross-axis budget for the content root must therefore be
//! `Definite(250)` — so the wrapping sentence reflows to 250, giving
//! `content.width == 250` (the DECLARED viewport width), NOT 640 (the window
//! width).
//!
//! # What it pins (band-aid-immune)
//!
//! - ASSERT-DECLARED: `content.width == 250.0` (± epsilon) — the content solve
//!   read the viewport NODE's solved width, not the window arg. A solve that
//!   reads the viewport ARGUMENT (640) would give content.width ≈ 640 (the
//!   sentence wraps to the WINDOW width). A solve that reorders the
//!   content-root loop BEFORE the window-root solve reads 0 and
//!   `unwrap_or(viewport.width)` falls back to 640 — also caught here.
//! - ASSERT-X-INERT: `max_x = max(0, content.width − 250) == 0` — the sized
//!   viewport's X is inert by default (the sentence fills exactly 250).
//!
//! This is the RISK witness: it fails RED at pre-flip HEAD (MaxContent cross
//! axis → content.width == the sentence's full natural width ≫ 250) and GREENs
//! only when the default reads Definite(viewport-NODE width) = 250.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-scrollflip \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_scroll_optin_sized_scrollarea_content_matches_declared_viewport
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{column, scroll_area, text, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// The WINDOW is wider than the DECLARED ScrollArea width — so a solve that
/// reads the window instead of the viewport node is distinguishable.
const WINDOW: Size = Size {
    width: 640.0,
    height: 400.0,
};
const DECLARED_W: f32 = 250.0;

/// A long sentence with break opportunities — wraps to whatever definite
/// cross-axis width the content solve receives. Its full one-line natural
/// width exceeds BOTH 250 and 640.
const LONG_WRAPPING_SENTENCE: &str = "The quick brown fox jumps over the lazy \
     dog while the industrious beavers construct an elaborate dam across the \
     rushing mountain stream near the ancient forest clearing at dawn";

#[test]
fn sized_scroll_area_content_width_matches_declared_viewport_not_window() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            // A `.width(250)` ScrollArea in a 640px window — NO `.horizontal`.
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xF100005).unwrap()));
            let area = runtime.scope_run(|| {
                scroll_area(column().child(text(LONG_WRAPPING_SENTENCE)))
                    .with_controller(controller)
                    .width(DECLARED_W)
            });

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            let info = skia_safe::ImageInfo::new_n32_premul(
                (WINDOW.width as i32, WINDOW.height as i32),
                None,
            );
            let mut surface =
                skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
            surface
                .canvas()
                .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
            let mut painter = openapp_paint::test_support::build_test_painter(surface);
            runtime.layout(WINDOW);
            runtime.paint(&mut painter);

            let content = observer.content_size_signal().get();
            let max_x = (content.width - DECLARED_W).max(0.0);

            // ── ASSERT-DECLARED — content fills the DECLARED viewport width. ──
            assert!(
                (content.width - DECLARED_W).abs() < 2.0,
                "scroll opt-in FLIP (sized): the default cross-axis budget must \
                 be the VIEWPORT NODE's solved width ({DECLARED_W}, the declared \
                 `.width(250)`), read via the owner_solved_width idiom — NOT the \
                 window width ({}). The wrapping sentence must reflow to {DECLARED_W}, \
                 giving content.width == {DECLARED_W}. A solve reading the window \
                 arg would give ≈ {} (wrapped to the window), and a pre-flip \
                 MaxContent cross axis gives the sentence's full natural width. \
                 Got content_size {:?}.",
                WINDOW.width,
                WINDOW.width,
                content,
            );

            // ── ASSERT-X-INERT — the sized viewport's X is inert. ──
            assert_eq!(
                max_x, 0.0,
                "scroll opt-in FLIP (sized): a default sized ScrollArea gives \
                 max_x == 0 (content fills exactly the declared {DECLARED_W}). \
                 Got content {:?}, max_x {}.",
                content, max_x,
            );
        });
    });
}
