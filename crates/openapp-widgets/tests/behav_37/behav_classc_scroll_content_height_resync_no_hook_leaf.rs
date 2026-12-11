//! **Class C — COMPUTED ONCE, NEVER RE-SYNCED (lifecycle sweep).**
//!
//! Instance: the no-hook-leaf scroll-content-root re-measure change-gate in
//! `openapp-widget/src/shadow.rs` (`leaf_measured_at` / the "G13 Card B"
//! correction, ~`:5462`) is keyed on the ScrollArea VIEWPORT WIDTH only:
//!
//! ```text
//! let refire = self.leaf_measured_at.get(&content_id)
//!     .map(|&last| (vp_w - last).abs() > LEAF_REMEASURE_EPS)
//!     .unwrap_or(true);
//! ```
//!
//! A no-hook custom `Renderable` content-root LEAF (no `taffy_style_contribution`,
//! no `measure_context`, no children) is measured by `no_hook_leaf_measure`
//! (which calls `Renderable::layout`) and its result FROZEN into the taffy
//! node's `min_size`. `measure_node` returns `Size::ZERO` for such a leaf, so
//! the frozen `min_size` is the SOLE source of the content root's solved
//! extent — nothing re-measures it on an ordinary solve. The only two re-stamp
//! paths are (a) the reconcile fallback stamp (fires only when the leaf is in
//! the dirty VISIT set) and (b) the Card B correction (gated on `vp_w`).
//!
//! This is the SAME shape as **G69** (a `ScrollArea` content root not re-solved
//! on viewport GROWTH), which was fixed for the CROSS (width) axis. This module
//! pins the MAIN (height) axis analog for a NO-HOOK LEAF content root — the
//! exact widget shape the consumer ships (GAPS **G3**: "a leaf widget reporting
//! a tall content Size from `layout()` inside `scroll_area(...)`"). The
//! consumer named "scrollbar thumbs after content growth" as an open worry; no
//! dedicated framework witness pins it.
//!
//! # What RED means
//!
//! `content_root_height_resyncs_when_the_leaf_grows` is RED when, after the
//! leaf's reported natural height GROWS (settle → grow → settle) with the
//! viewport WIDTH unchanged, the committed `ScrollController::content_size_signal`
//! stays FROZEN at the pre-growth height — so the scrollable range
//! (`content − viewport`) never opens and the thumb cannot reach the new
//! content. GREEN means the content root re-solved to the taller extent, the
//! same frame an ordinary in-flow child would have.
//!
//! `oracle_a_width_nudge_reaches_the_tall_height` is the non-vacuity oracle: it
//! proves the SAME leaf, at the SAME tall signal value, DOES commit the tall
//! `content_size.height` once a viewport-WIDTH change forces Card B to re-fire.
//! So a frozen height in the first test is a genuine stale cache (Class C), not
//! an inability of the leaf to report the tall size.
//!
//! # DO NOT
//! DO NOT delete this test, add `#[ignore]`, comment it out, or weaken / invert
//! its assertions. A RED here is a real defect to fix at the seam (invalidate
//! the no-hook-leaf measure from the layout pass on ANY geometry change, not
//! only a `vp_w` delta), not a test to silence.

#![forbid(unsafe_code)]

use std::cell::Cell;
use std::num::NonZeroU64;
use std::rc::Rc;

use openapp_geo::{Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{scroll_area, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

const WINDOW: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// A NO-HOOK LEAF: no `taffy_style_contribution`, no `measure_context`, no
/// children. Its reported height is a `Signal<f32>` read inside
/// `Renderable::layout` — the ONLY channel `no_hook_leaf_measure` reads. This
/// is the faithful shape of the consumer's editor widget (GAPS G3): a custom
/// leaf reporting a tall content `Size` from `layout()` inside a `scroll_area`.
/// The width is a fixed narrow value so the CROSS axis never changes across the
/// growth — isolating the MAIN (height) axis.
struct HeightLeaf {
    height: Signal<f32>,
    /// Records the height most recently OBSERVED by `layout` — proves the leaf
    /// is (or is not) re-measured after the signal grows.
    last_layout_h: Rc<Cell<f32>>,
}

impl Renderable for HeightLeaf {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for HeightLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "HeightLeaf"
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn register_children(&mut self, _arena: &mut WidgetArena) {}
    // Heat 3 / U5-1 — the no-hook fallback (and its frozen `min_size`) is gone
    // with `Renderable::layout`; the leaf reports the same signal-driven size
    // through the one door, and the arms keep pinning the behaviour: the
    // content root re-syncs when the leaf's height grows.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let h = self.height.get();
        self.last_layout_h.set(h);
        // A fixed narrow width (never fills the viewport), so the cross axis
        // is constant across the growth — the growth is HEIGHT-only.
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: h,
        }))
    }
}

fn surface() -> skia_safe::Surface {
    let info =
        skia_safe::ImageInfo::new_n32_premul((WINDOW.width as i32, WINDOW.height as i32), None);
    let mut s = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    s.canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    s
}

/// One connected layout + paint pass at the CURRENT window size.
fn frame(runtime: &mut Runtime, win: Size) {
    let mut painter = openapp_paint::test_support::build_test_painter(surface());
    runtime.layout(win);
    runtime.paint(&mut painter);
}

/// `scroll_area(HeightLeaf)` mounted as the window root. Returns the runtime,
/// the height `Signal`, the observed-layout-height cell, and a cloned
/// `ScrollController` OBSERVER for reading committed `content_size`.
fn harness(tag: u64, initial_h: f32) -> (Runtime, Signal<f32>, Rc<Cell<f32>>, ScrollController) {
    let controller = ScrollController::new();
    let observer = controller.clone();
    let height = Signal::new(initial_h);
    let last_layout_h = Rc::new(Cell::new(0.0));

    let leaf = HeightLeaf {
        height: height.clone(),
        last_layout_h: last_layout_h.clone(),
    };

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(tag).unwrap()));
    let area = runtime.scope_run(|| scroll_area(leaf).with_controller(controller));
    let (id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
    runtime.set_root(id);
    (runtime, height, last_layout_h, observer)
}

// ════════════════════════════════════════════════════════════════════════
// Core Class-C witness — a HEIGHT-only content growth must re-sync content_size.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn content_root_height_resyncs_when_the_leaf_grows() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Start SHORT: 100px content in a 300px viewport → fits, no scroll.
            let (mut runtime, height, seen, obs) = harness(0xC001_0001, 100.0);

            frame(&mut runtime, WINDOW);
            let short_c = obs.content_size_signal().get();
            let vp = obs.viewport_size_signal().get();
            // Vacuity: the short content committed a small extent that fits.
            assert!(
                short_c.height <= vp.height + 1.0,
                "fixture: short content ({}) should fit the {}px viewport.",
                short_c.height,
                vp.height
            );

            // GROW the content height 100 → 1200 (>> the 300px viewport).
            // ONLY the leaf's `layout` output changes; the viewport WIDTH is
            // untouched. Then settle (flush + re-solve).
            height.set(1200.0);
            let _ = runtime.flush_signals();
            frame(&mut runtime, WINDOW);
            frame(&mut runtime, WINDOW);

            let grown_c = obs.content_size_signal().get();
            let max_y = (grown_c.height - vp.height).max(0.0);

            // Load-bearing guard: the leaf's `layout` was actually RE-INVOKED at
            // the grown height (the invalidation fired). Without a re-measure
            // this would still read the pre-growth 100 — and the `content_size`
            // assertion below would then be pinning a value that never updated,
            // i.e. proving nothing. Tied to the real re-measure, not geometry.
            assert!(
                (seen.get() - 1200.0).abs() < 0.5,
                "load-bearing: after the height grew, the no-hook leaf's layout \
                 must have been re-measured at the new height (observed {}). A \
                 stale observation means the invalidation never fired.",
                seen.get()
            );

            // CORE: the committed content height must track the grown extent, so
            // the scrollable range opens (the thumb can reach the new content).
            // RED when it stays frozen at the pre-growth ~100px (the vp_w-gated
            // no-hook-leaf re-measure never re-fired on a height-only change).
            assert!(
                grown_c.height > vp.height + 100.0,
                "Class C (no-hook-leaf scroll content, height axis): after the \
                 leaf's reported height GREW to 1200 with the viewport width \
                 unchanged, the committed content_size.height ({}) must exceed \
                 the {}px viewport so the scroll range opens — it is frozen at \
                 the pre-growth extent (short was {}). The no-hook-leaf measure \
                 is re-stamped only on a viewport-WIDTH delta (Card B) or when \
                 the leaf is in the dirty visit set; a pure height growth is \
                 dropped — the main-axis analog of G69.",
                grown_c.height,
                vp.height,
                short_c.height
            );
            assert!(
                max_y > 100.0,
                "Class C: the scrollable range (content − viewport = {}) must \
                 open after the content grew; a ~0 range means the thumb cannot \
                 reach the new content.",
                max_y
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════
// Non-vacuity ORACLE — the tall height IS reachable via a width nudge.
// ════════════════════════════════════════════════════════════════════════
#[test]
fn oracle_a_width_nudge_reaches_the_tall_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let (mut runtime, height, _seen, obs) = harness(0xC001_0002, 100.0);

            frame(&mut runtime, WINDOW);

            // Grow the height AND nudge the window WIDTH (which we KNOW re-fires
            // the Card B no-hook-leaf re-measure via its vp_w change-gate).
            height.set(1200.0);
            let _ = runtime.flush_signals();
            let wider = Size {
                width: WINDOW.width + 40.0,
                height: WINDOW.height,
            };
            frame(&mut runtime, wider);
            frame(&mut runtime, wider);

            let c = obs.content_size_signal().get();
            let vp = obs.viewport_size_signal().get();
            // The leaf CAN report the tall height — a width change forced the
            // re-measure. This isolates the core test's failure (if any) to the
            // MISSING invalidation on a height-only change, i.e. Class C.
            assert!(
                c.height > vp.height + 100.0,
                "oracle: with the SAME tall signal, a viewport-WIDTH nudge must \
                 commit the tall content_size.height ({} > viewport {}). If this \
                 also fails the fixture is wrong (the leaf cannot report tall); \
                 if only the core test fails, the defect is the height-axis \
                 stale cache.",
                c.height,
                vp.height
            );
        });
    });
}
