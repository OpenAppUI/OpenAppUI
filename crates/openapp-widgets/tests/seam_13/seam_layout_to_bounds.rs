//! Seam #1 — Layout → Bounds boundary test (P1.8.7).
//!
//! **Producer:** `Renderable::layout()` (the trait method that returns
//! a `Size` + the parent's placement law (the connected solve; formerly
//! the retired `__lay_out_children` hook) that
//! assigns per-child rects).
//! **Consumer:** `WidgetBounds::insert` reached via
//! `crates/openapp-widget/src/runtime.rs::layout_subtree` (line ~1421).
//!
//! Per STAFF_GUIDE anti-pattern #9 + ARCH §3.10 seam map, the seam
//! test traverses Producer's public API → Consumer's public API →
//! post-consumer observable:
//!
//! 1. **Producer's public API:** `column().child(text(...)).build()` —
//!    user-facing widget construction.
//! 2. **Consumer's public API:** `Runtime::layout(viewport)` — the
//!    canonical entry point user code or the platform handler invokes.
//! 3. **Post-consumer observable:** the per-runtime
//!    `test_support::WidgetBounds` sidecar — readable via the runtime's
//!    arena traversal of `child_ids` plus
//!    `WidgetBounds::get(id)` (a `pub fn` on the sidecar).
//!
//! ## SA32 regression target
//!
//! The load-bearing assertion is that `bounds.get(child_n).origin.y`
//! is **strictly increasing** across siblings of a vertical Column.
//! Pre-SA32 production layout placed every child at `parent.origin`
//! (stacked at (0, 0)) while the test-only
//! `compute_with_child_rects_for_test` knew the right answer. This
//! assertion fails on pre-SA32 main and passes on post-SA32 main —
//! the canonical Class E ship-defect this card binds against.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{test_support::WidgetBounds, Runtime};
use openapp_widgets::{column, text};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

/// SEAM #1 — Layout → Bounds.
///
/// Build a vertical Column with three Text children via the producer's
/// public API; route the entire widget through `Runtime::layout` (the
/// consumer's public API); assert each child has a `WidgetBounds`
/// entry whose `origin.y` is strictly greater than the previous
/// child's `origin.y`.
///
/// Pre-SA32 production layout placed every child at `parent.origin`
/// (all three at (0, 0)). This assertion fires on that regression
/// target — the post-SA32 layout body delegates to
/// a real flex placement law which produces real per-child rects.
#[test]
fn seam_layout_to_bounds_records_strictly_increasing_child_origin_y() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── 1. Producer's public API: column + text widgets ────
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let body = runtime.scope_run(|| {
                column()
                    .child(text("first"))
                    .child(text("second"))
                    .child(text("third"))
            });

            // ── 2. Consumer's public API: Runtime::layout(viewport) ──

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            // Layout drives the connected solve → bounds-commit walk
            // → bounds.insert for each widget id reachable from root.
            runtime.layout(Size {
                width: 800.0,
                height: 600.0,
            });

            // ── 3. Post-consumer observable: arena walk + bounds.get ─
            let mut child_ids: Vec<openapp_geo::WidgetId> = Vec::new();
            let arena = runtime.arena();
            let root_widget = arena.get(root_id).expect("root widget exists");
            root_widget.children(&mut child_ids);
            assert_eq!(
                child_ids.len(),
                3,
                "Layout→Bounds seam: column should have 3 child ids registered \
                 in the arena (post-SA32 register_children walks them)"
            );

            // Read bounds entries via `WidgetBounds::get` — the sidecar's
            // public accessor (re-exported from
            // `openapp_widget::test_support::WidgetBounds`).
            let bounds: &WidgetBounds = runtime.bounds_for_test_support();
            let r0 = bounds.get(child_ids[0]).unwrap_or_else(|| {
                panic!(
                    "Layout→Bounds seam: producer's `column().child(text(...))` \
                     ran but consumer (`bounds.insert`) has NO entry for child 0 \
                     (id = {:?}). This is a pre-SA32-shape regression — \
                     `register_children` was traversed but `layout_subtree` \
                     never reached the child's `bounds.insert`.",
                    child_ids[0]
                )
            });
            let r1 = bounds.get(child_ids[1]).expect(
                "Layout→Bounds seam: bounds entry missing for child 1 \
                 (the column's middle child)",
            );
            let r2 = bounds.get(child_ids[2]).expect(
                "Layout→Bounds seam: bounds entry missing for child 2 \
                 (the column's last child)",
            );

            // ── Load-bearing assertion: SA32 regression target ────
            assert!(
                r1.origin.y > r0.origin.y,
                "Layout→Bounds seam (SA32 regression target): \
                 vertical Column should place 2nd child below 1st. \
                 Got r0.origin.y = {}, r1.origin.y = {}. Pre-SA32 \
                 production layout pinned every child at parent.origin \
                 (all at y = 0); this assertion catches that shape.",
                r0.origin.y,
                r1.origin.y
            );
            assert!(
                r2.origin.y > r1.origin.y,
                "Layout→Bounds seam (SA32 regression target): \
                 3rd child must sit below 2nd. Got r1.origin.y = {}, \
                 r2.origin.y = {}.",
                r1.origin.y,
                r2.origin.y
            );

            // Sanity: each child has positive height (the Text widget
            // intrinsic-size pass produced a non-degenerate rect).
            assert!(
                r0.size.height > 0.0,
                "child 0 must have positive height; got {}",
                r0.size.height
            );

            // Run a paint pass so every recorded paint call drains
            // through the same MockPainter sink used by seam #2 — keeps
            // this test exercising both layout and paint sides of the
            // runtime even though only layout is the load-bearing seam
            // here.
            // p7-3-01b: release the arena guard before the `&mut runtime`
            // paint call below.
            drop(arena);
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);
            assert!(
                spy.call_count() > 0,
                "post-layout paint should produce non-zero recorded calls"
            );
        });
    })
}
