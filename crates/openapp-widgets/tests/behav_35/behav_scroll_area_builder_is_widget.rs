//! **Direct-`Widget` ergonomic — `scroll_area(child)` returns a `ScrollArea<C>`
//! directly (NO builder, NO terminal `.build()`), and it scrolls.**
//!
//! AP#15 behavioral witness for the `ScrollAreaBuilder` deletion (CARD SA,
//! `crates/openapp-widgets/src/scroll.rs`). `scroll_area()` used to return a
//! thin `ScrollAreaBuilder<C>` wrapper finalized via `.build()`; that wrapper
//! is DELETED. The free fn now returns the finalized `ScrollArea<C>` and every
//! former builder setter (`with_controller` / `horizontal` / `show_scrollbar` /
//! `accessibility`, plus the `Sizable` size builders) is a `self`-consuming
//! method on `ScrollArea<C>` itself.
//!
//! # What it pins (band-aid-immune)
//!
//! - **DIRECT-AS-CHILD** — `column().child(scroll_area(tall).width(200.0))`
//!   type-checks: the value `scroll_area(...).width(...)` is a `ScrollArea<C>`
//!   (a `Widget`) accepted by `Container::child(impl Widget)` with NO `.build()`.
//! - **CONTROLLER-NO-BUILD** — `.controller()` is reachable directly off the
//!   `scroll_area(child).width(200.0)` value (no `.build()` step) and returns a
//!   live `&ScrollController`.
//! - **TYPE-NAME** — `<ScrollArea<_> as Widget>::type_name()` returns
//!   `"ScrollArea"`.
//! - **NO-BUILDER (source-absence)** — the `ScrollAreaBuilder` struct no longer
//!   exists in `src/scroll.rs` (the redundant wrapper is deleted).
//! - **SCROLLS-LIVE** — the `scroll_area(...)` value inserted as the arena root
//!   drives a real layout/paint pass (the `layout` / `taffy_style_contribution`
//!   / `commit_scroll_content_size` / `scroll_offset` hooks fire), reports a
//!   genuine Y range, and a `scroll_to` lands `offset.y == max_y > 0`.
//!
//! Run (single named target only — never a workspace sweep):
//! ```text
//! CARGO_TARGET_DIR=$REPO/target \
//!   cargo test -p openapp-widgets --features __test-support \
//!   --test behav_scroll_area_builder_is_widget
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
type Point = openapp_geo::space::Point<openapp_geo::space::Content>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Sizable, Widget};
use openapp_widgets::{column, scroll_area, text, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const VIEWPORT: Size = Size {
    width: 300.0,
    height: 120.0,
};

/// DIRECT-AS-CHILD + CONTROLLER-NO-BUILD + TYPE-NAME — the pure construction /
/// type-level guarantees, no runtime needed.
#[test]
fn scroll_area_is_usable_as_a_widget_child_without_build() {
    // Route through the singleton main worker: constructing a `scroll_area`
    // mints Signals (`Signal::new`), so the body must run on the same thread
    // every other test uses (ARCH §4.3 thread affinity).
    on_main(|| {
        openapp_widget::build_arena::detached_build(|| {
            // ── DIRECT-AS-CHILD ── pass `scroll_area(...).width(200.0)` DIRECTLY to
            // `.child(...)` with NO `.build()`. `.width(..)` is the `Sizable` trait
            // builder on `ScrollArea<C>`; the result is a `Widget`. This only
            // type-checks if `scroll_area` returns a `ScrollArea<C>` (a `Widget`)
            // directly.
            let mut tall = column().gap(4.0);
            for i in 0..30 {
                tall = tall.child(text(format!("Row {i:02}")));
            }
            let _root = column().child(scroll_area(tall).width(200.0));

            // ── CONTROLLER-NO-BUILD ── `.controller()` is reachable off the sized
            // value with no `.build()`, and returns a live controller.
            let probe = scroll_area(text("x")).width(200.0);
            let _c: &ScrollController = probe.controller();
            assert_eq!(
                probe.controller().offset_signal().get(),
                Point::ZERO,
                "the ScrollArea's default-owned controller is reachable directly \
             (no .build()) and starts at offset 0.",
            );

            // ── TYPE-NAME ──
            assert_eq!(
                <_ as Widget>::type_name(&probe),
                "ScrollArea",
                "scroll_area(child) is a ScrollArea whose Widget::type_name() is \
             \"ScrollArea\".",
            );
        });
    });
}

/// NO-BUILDER — the `ScrollAreaBuilder` struct is DELETED from the source. A
/// source-absence assertion (fails-when-run): if the redundant wrapper were
/// reintroduced, `struct ScrollAreaBuilder` would reappear in scroll.rs.
#[test]
fn scroll_area_builder_struct_no_longer_exists() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/scroll.rs"))
        .expect("read src/scroll.rs");
    assert!(
        !src.contains("struct ScrollAreaBuilder"),
        "the redundant `ScrollAreaBuilder` wrapper must be DELETED — no \
         `struct ScrollAreaBuilder` may remain in \
         crates/openapp-widgets/src/scroll.rs (scroll_area() returns \
         ScrollArea<C> directly).",
    );
    assert!(
        !src.contains("fn build(self)"),
        "the builder's `fn build(self) -> ScrollArea<C>` finalizer must be \
         DELETED — scroll_area() needs no `.build()`.",
    );
}

/// SCROLLS-LIVE — the `scroll_area(...)` value inserted as the arena root (NO
/// `.build()`) drives a genuine layout/paint pass through its hooks and
/// scrolls Y.
#[test]
fn scroll_area_as_root_scrolls_through_its_hooks() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let controller = ScrollController::new();
            let observer = controller.clone();

            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0xF10_0BADu64).unwrap()));
            // A tall column of short, width-fitting items — genuine Y range.
            let area = runtime.scope_run(|| {
                let mut inner = column().gap(4.0);
                for i in 0..30 {
                    inner = inner.child(text(format!("Row {i:02}")));
                }
                // DIRECT — the ScrollArea itself is the root Widget. NO `.build()`.
                scroll_area(inner).with_controller(controller)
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
            let content = observer.content_size_signal().get();
            let max_y = (content.height - vp.height).max(0.0);

            // The viewport hooks must have run, producing a genuine Y range.
            assert!(
                content.height > vp.height + 1.0 && max_y > 0.0,
                "scroll_area-as-root: the viewport hooks must have driven a real \
                 layout pass — the tall column must exceed the viewport height \
                 ({}) so Y is genuinely scrollable; got content {:?}, max_y {}.",
                vp.height,
                content,
                max_y,
            );

            observer.scroll_to(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 5000.0),
            );
            let landed = observer.offset_signal().get();

            assert!(
                landed.y > 0.0 && (landed.y - max_y).abs() < 1.0,
                "scroll_area-as-root: scroll_to(y=5000) must land offset.y at \
                 max_y = content.height − viewport.height = {} — proving the \
                 direct value is a functioning viewport (the scroll_offset hook \
                 is live). Got offset {:?}.",
                max_y,
                landed,
            );
        });
    });
}
