//! **scroll opt-in FLIP — DEFAULT scrolls Y ONLY (X inert on a huge target).**
//!
//! AP#15 behavioral witness for the opt-out → opt-in horizontal-scroll flip
//! (ARCH §3.9). Under the flip a DEFAULT vertical `scroll_area` over tall,
//! width-fitting content scrolls Y (its content is taller than the viewport)
//! but NOT X: even a deliberately-huge `scroll_to({x: 5000, y: 5000})` lands
//! `offset.x == 0` (the definite cross axis makes `max_x ≡ 0`) while
//! `offset.y` advances to `max_y = max(0, content.height − viewport.height) >
//! 0`.
//!
//! # Fixture — a tall column of short (width-fitting) items
//!
//! A `Column` of N short single-line texts, each narrower than the viewport,
//! stacked far past the viewport height. Y is genuinely scrollable; X has no
//! range regardless of the default because every child fits the width.
//!
//! # What it pins (band-aid-immune)
//!
//! - ASSERT-Y-RANGE: `content.height > viewport.height` (the column is taller
//!   than the viewport → genuine Y range).
//! - ASSERT-X-INERT: after `scroll_to({x: 5000, y: 5000})`, `offset.x == 0`.
//! - ASSERT-Y-LANDS: the same scroll lands `offset.y == max_y > 0`.
//!
//! This is primarily a GREEN no-regression PIN for Y (the flip must not touch
//! the Y axis) plus a direct proof that X is inert by default — the X-inert
//! leg goes RED at pre-flip HEAD only if the fixture's content were wider than
//! the viewport; here it is width-fitting, so the leg is a robust GREEN pin
//! across the flip (the value of this witness is that it can never regress Y
//! and it documents the X-inert default). The layout-RED discriminator lives
//! in `behav_scroll_optin_default_column_fills_viewport_width` (wrapping
//! sentence) — this file is the Y-preservation companion.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=/tmp/openapp-tgt-scrollflip \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_scroll_optin_default_scrolls_y_only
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
    width: 300.0,
    height: 120.0,
};

#[test]
fn default_scroll_area_scrolls_y_and_leaves_x_inert() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            // A tall column of short, width-fitting items — genuine Y range,
            // no X range (every child narrower than the 300px viewport).
            let mut inner = column().gap(4.0);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(0xF100002).unwrap()));
            for i in 0..30 {
                inner = runtime.scope_run(|| inner.child(text(format!("Row {i:02}"))));
            }
            // DEFAULT scroll_area — NO `.horizontal(true)`.
            let area = runtime.scope_run(|| scroll_area(inner).with_controller(controller));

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
            let content = observer.content_size_signal().get();
            let max_y = (content.height - vp.height).max(0.0);

            // ── ASSERT-Y-RANGE — the column is taller than the viewport. ──
            assert!(
                content.height > vp.height + 1.0 && max_y > 0.0,
                "fixture/vacuity: the tall column must exceed the viewport \
                 height ({}) so Y is genuinely scrollable; got content {:?}, \
                 max_y {}.",
                vp.height,
                content,
                max_y,
            );

            // Drive a huge 2D target through the axis-agnostic controller API.
            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(5000.0, 5000.0),
            );
            let landed = observer.offset_signal().get();

            // ── ASSERT-X-INERT — X does not scroll by default. ──
            assert_eq!(
                landed.x, 0.0,
                "scroll opt-in FLIP: a DEFAULT scroll_area must NOT scroll X — \
                 even scroll_to(x=5000) lands offset.x == 0 (the definite cross \
                 axis makes max_x ≡ 0, and scroll_offset() belt-and-braces pins \
                 offset.x = 0 when horizontal is disabled). Got offset {:?}.",
                landed,
            );

            // ── ASSERT-Y-LANDS — Y scroll is unaffected (lands at max_y). ──
            assert!(
                landed.y > 0.0 && (landed.y - max_y).abs() < 1.0,
                "scroll opt-in FLIP: Y scroll must be UNAFFECTED — scroll_to(y=\
                 5000) must land offset.y at max_y = content.height − \
                 viewport.height = {}. Got offset {:?}.",
                max_y,
                landed,
            );
        });
    });
}
