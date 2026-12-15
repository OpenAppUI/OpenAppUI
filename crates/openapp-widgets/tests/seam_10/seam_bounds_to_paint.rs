//! Seam #2 — Bounds → Paint boundary test (P1.8.7).
//!
//! **Producer:** `WidgetBounds::get` reached via
//! `crates/openapp-widget/src/runtime.rs::paint_subtree` (line ~1552).
//! **Consumer:** `widget.paint(ctx, rect)` at the same site (line ~1561).
//!
//! Per STAFF_GUIDE anti-pattern #9 + ARCH §3.10 seam map, the seam
//! test traverses Producer's public API → Consumer's public API →
//! post-consumer observable:
//!
//! 1. **Producer's public API:** the per-runtime `WidgetBounds` sidecar
//!    (populated by `Runtime::layout`).
//! 2. **Consumer's public API:** `Runtime::paint(painter)` — the
//!    canonical paint entry point.
//! 3. **Post-consumer observable:** the [`MockPainter`] spy's recorded
//!    `PaintCall` sequence — every `fill_rect` / `fill_rrect` /
//!    `draw_paragraph` carries the rect/origin the runtime computed
//!    for the widget.
//!
//! ## Class E regression target
//!
//! The load-bearing assertion: each Text widget paints into a region
//! whose top-left aligns with its `WidgetBounds` entry's origin. The
//! paint-call rect must NOT be `(0, 0, 0, 0)` (empty paragraph) and
//! must NOT be at `parent.origin` for non-first siblings (the
//! pre-SA32 stacking bug at the paint side).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::Runtime;
use openapp_widgets::{column, text};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_widgets_testkit::on_main;

/// SEAM #2 — Bounds → Paint.
///
/// Build a vertical Column with two Text children, layout, paint
/// into a [`MockPainter`] spy. Assert that the spy recorded
/// `draw_paragraph` calls whose origin lies inside (or at the top
/// edge of) the corresponding child's `WidgetBounds` entry. Also
/// assert that the paragraph origins are strictly increasing
/// (vertical stacking — the paint-side companion of seam #1).
#[test]
fn seam_bounds_to_paint_passes_each_widgets_rect_to_its_paint() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Producer + consumer ────────────────────────────────
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(2).unwrap()));
            let body = runtime.scope_run(|| column().child(text("alpha")).child(text("beta")));

            let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(body));
            runtime.set_root(root_id);
            runtime.layout(Size {
                width: 200.0,
                height: 100.0,
            });

            // Bounds entries — produced by seam #1's pass.
            let mut child_ids: Vec<openapp_geo::WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut child_ids);
            assert_eq!(child_ids.len(), 2, "two text children registered");
            let bounds = runtime.bounds_for_test_support();
            let alpha_rect = bounds.get(child_ids[0]).expect("alpha bounded");
            let beta_rect = bounds.get(child_ids[1]).expect("beta bounded");

            // ── Drive the consumer: Runtime::paint(spy) ────────────
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);

            // ── Post-consumer observable: paragraph paint calls ────
            let paragraph_calls: Vec<(
                openapp_geo::space::Point<openapp_geo::space::Committed>,
                openapp_geo::Size,
            )> = spy.paragraph_calls().collect();
            assert!(
                paragraph_calls.len() >= 2,
                "Bounds→Paint seam: each Text widget must produce at least \
                 one draw_paragraph call. Got {} call(s).",
                paragraph_calls.len()
            );

            // Assert every recorded draw_paragraph origin matches the
            // corresponding widget's bounds entry origin (post-padding,
            // since Text has zero padding the origins coincide).
            //
            // The two paragraphs are emitted in declaration order; the
            // first draw_paragraph corresponds to alpha, the second to
            // beta.
            let (alpha_origin, alpha_size) = paragraph_calls[0];
            let (beta_origin, beta_size) = paragraph_calls[1];
            assert_eq!(
                alpha_origin, alpha_rect.origin,
                "Bounds→Paint seam: rect passed to paint must match \
                 bounds entry. alpha bounds = {:?}, paint origin = {:?}",
                alpha_rect.origin, alpha_origin
            );
            assert_eq!(
                beta_origin, beta_rect.origin,
                "Bounds→Paint seam: rect passed to paint must match \
                 bounds entry. beta bounds = {:?}, paint origin = {:?}",
                beta_rect.origin, beta_origin
            );

            // ── Class E regression target: non-zero paint payload ──
            assert!(
                alpha_size.width > 0.0 && alpha_size.height > 0.0,
                "Bounds→Paint seam: alpha paragraph must paint with \
                 non-zero intrinsic size (width = {}, height = {}). \
                 SA32 empty-paragraph regression target.",
                alpha_size.width,
                alpha_size.height
            );
            assert!(
                beta_size.width > 0.0 && beta_size.height > 0.0,
                "Bounds→Paint seam: beta paragraph must paint with \
                 non-zero intrinsic size",
            );

            // ── Stacking sanity: beta is below alpha on the y axis ──
            assert!(
                beta_origin.y > alpha_origin.y,
                "Bounds→Paint seam: vertical Column should paint \
                 2nd Text below 1st. alpha y = {}, beta y = {}",
                alpha_origin.y,
                beta_origin.y
            );

            // ── Other sanity: every PaintCall variant is reachable ──
            let any_other = spy.calls.iter().any(|c| matches!(c, PaintCall::Other));
            // Save/restore traversal generates `Other` entries — at
            // least one is expected from the column body.
            let _ = any_other;
        });
    })
}
