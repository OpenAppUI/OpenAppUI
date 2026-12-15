//! Seam #3 — Production-layout CSS-origin contract (proptest).
//!
//! **P4.15.14-b behavioral re-anchor.** Pre-`-a` this file pinned a
//! helper-API ↔ production-API PARITY: Producer A was the test-only
//! `Column::compute_with_child_rects_for_test` helper and Producer B was
//! the production placement path, asserted byte-equivalent. The helper
//! survives `-a` ONLY as an EPHEMERAL `compute_flex_inner` solve (ADR §(d),
//! reachable via `__bypass_sidecar`); it is no longer the production
//! persistent path, so a helper-vs-production equality now compares two
//! DIFFERENT solvers (the ephemeral inline solve vs. the connected
//! per-window tree) that legitimately diverge sub-pixel (padding rounding).
//! That equality is a deleted-mechanism proxy.
//!
//! With ONE authoritative connected solve, the SA32 anti-pattern that
//! motivated the parity test (anti-pattern #9 — "production placed all
//! children at `parent.origin` while the test-only helper positioned them;
//! both paths compiled, neither tested the other") is structurally
//! impossible: there is no second persistent path to be parity-checked.
//! The contract therefore COLLAPSES to the strictly-stronger claim
//! "production bounds are correct," asserted against an INDEPENDENT
//! closed-form CSS-origin oracle (§6.1 L1976-1983 + §6.5 L2061-2068): a
//! vertical `AlignItems::Start` column lays its children at
//! `x = left padding`, `y = top padding + Σ(prev child_h + gap)`. The
//! observable is the resolved `WidgetBounds` from `Runtime::layout` (the
//! genuine engine output) — never a helper return value.
//!
//! ## Stop conditions
//!
//! Any production origin off the CSS-stack oracle is a Class E ship-defect
//! candidate (the SA32 shape returning) and surfaces immediately on the
//! first failing case.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Insets, Size};
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{column, Column, Styled};
use proptest::prelude::*;

// ── TestBox: fixed-size leaf widget for parity proptest ───────────────
//
// Cannot reach `openapp_widgets::test_support::TestBox` because the
// existing TestBox lives in `crates/openapp-widgets/tests/common/`
// (per-crate test scope, not published). The Phase 3 hardening sweep
// may promote a canonical `openapp-widgets::test_support::TestBox`;
// for v0.1 the duplication is the smaller diff (~30 LOC) — see SA40.
//
// P4.15.14-a2 (fix3) — like the shared `inv_p413_common::TestBox`, this
// local fixture carries a FIRST-CLASS `IntrinsicLeaf` style source
// (`taffy_style_contribution`, the a0 Mechanism-A family for fixed, theme- and
// width-independent leaves) so the connected solve sizes it to its
// EXACT declared intrinsic in BOTH worlds: the still-bridged one AND
// under the P4.15.14-a deletion (where the capture-from-bridge
// `live_bounds` fallback is retired and a hook-less leaf collapses to
// `Size::ZERO`, redding the static parity leg at 0×0). Every case this
// file generates FITS the viewport (the proptest clamps the viewport
// above the needed extent; the static leg's 200×200 fits its 3-child
// stack), so `Length(w)×Length(h) + flex_grow 0 + flex_shrink 0` is
// byte-equivalent to the old `c.constrain(w,h)` capture. The
// `Renderable::layout` body is UNCHANGED (a0 discipline: add a SOURCE,
// never change the leaf's layout/paint/event behavior).

struct TestBox {
    w: f32,
    h: f32,
}

impl Renderable for TestBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TestBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TestBox"
    }

    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

fn test_box(w: f32, h: f32) -> TestBox {
    TestBox { w, h }
}

// ── Singleton worker ──────────────────────────────────────────────────

use openapp_widgets_testkit::on_main;

/// Helper to build a column with `n` `test_box` children of the given
/// per-child sizes, plus the flex knobs (`gap`, uniform `padding`).
/// Used by both Producer A and Producer B paths so the two paths receive
/// bit-identical inputs. Exercising `gap`/`padding` (absent in the
/// original helper) is what lets the closed-form CSS-origin oracle below
/// catch a shared knob→coordinate mis-mapping that pure A==B parity
/// cannot.
fn build_column_with_children(child_sizes: &[(f32, f32)], gap: f32, padding: f32) -> Column {
    let mut col = column().align(AlignItems::Start).gap(gap).padding(Insets {
        top: padding,
        right: padding,
        bottom: padding,
        left: padding,
    });
    for (w, h) in child_sizes {
        col = col.child(test_box(*w, *h));
    }
    col
}

/// Drive the production API via `Runtime::layout` + the per-window
/// `WidgetBounds` sidecar. Returns each child's rect in absolute
/// (root-relative) coordinates. With the root sitting at (0, 0),
/// absolute == content-box for the column's children. This is the SOLE
/// (connected-tree) placement path post-`-a`; the test asserts these
/// resolved bounds against the closed-form CSS-origin oracle.
fn production_rects(
    child_sizes: &[(f32, f32)],
    viewport: Size,
    gap: f32,
    padding: f32,
) -> Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(3).unwrap()));
        let col = runtime.scope_run(|| build_column_with_children(child_sizes, gap, padding));
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(col));
        runtime.set_root(root_id);
        runtime.layout(viewport);

        // Walk the column's children and read each rect from bounds.
        let mut child_ids: Vec<openapp_geo::WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root present")
            .children(&mut child_ids);
        let bounds = runtime.bounds_for_test_support();
        child_ids
            .iter()
            .map(|id| bounds.get(*id).expect("child has bounds entry"))
            .collect()
    })
}

// SEAM #3 — proptest parity guard.
//
// Any deviation between the helper output and the production output
// fires this test on the first failing case. The default proptest
// budget (32 cases) matches PLAN §8.2 widgets #3 — Phase 3 hardening
// may bump the case count.
proptest! {
    #![proptest_config(ProptestConfig {
        // Same budget as the existing PLAN §8.2 widgets #3 proptest in
        // `crates/openapp-widgets/tests/misc_20/column_row_layout.rs` — keeps
        // CI costs aligned and proptest determinism predictable.
        cases: 32,
        ..ProptestConfig::default()
    })]

    /// SA32 regression target — every child's PRODUCTION rect (resolved
    /// `WidgetBounds` from the connected solve) must land on the closed-form
    /// CSS column-stack origin. Production once placed all children at
    /// `parent.origin`; this oracle catches that shape returning.
    #[test]
    fn seam_layout_parity_production_matches_css_origin_for_random_children(
        n in 1usize..=4,
        widths in proptest::collection::vec(10.0f32..200.0, 4),
        heights in proptest::collection::vec(10.0f32..200.0, 4),
        viewport_w in 100.0f32..800.0,
        viewport_h in 200.0f32..600.0,
        gap in 0.0f32..30.0,
        padding in 0.0f32..20.0,
    ) {
        let count = n.min(widths.len()).min(heights.len());
        let child_sizes: Vec<(f32, f32)> =
            (0..count).map(|i| (widths[i], heights[i])).collect();
        // Keep the viewport large enough that the padded + gapped stack
        // does not hit the max-height constraint (which would clamp child
        // origins and invalidate the closed-form oracle). main-axis
        // extent = top+bottom padding + Σ child_h + (count-1)·gap.
        let needed_h: f32 = 2.0 * padding
            + child_sizes.iter().map(|(_, h)| *h).sum::<f32>()
            + (count.saturating_sub(1) as f32) * gap;
        let needed_w: f32 = 2.0 * padding
            + child_sizes.iter().map(|(w, _)| *w).fold(0.0_f32, f32::max);
        let viewport = Size {
            width: viewport_w.max(needed_w + 1.0),
            height: viewport_h.max(needed_h + 1.0),
        };

        let sizes_b = child_sizes.clone();
        let production = on_main(move || production_rects(&sizes_b, viewport, gap, padding));

        // The connected solve placed every declared child (no silent drop —
        // the SA32 intent, now structurally guaranteed by the single solve +
        // the tree-completeness invariant `inv_p415_tree_completeness.rs`).
        prop_assert_eq!(production.len(), count,
            "production placed {} children, expected {} (no child silently \
             dropped by the connected solve)",
            production.len(), count);

        // Independent closed-form CSS-origin oracle (§6.1 L1976-1983 +
        // §6.5 L2061-2068) — the band-aid-immune observable: a vertical
        // (AlignItems::Start) column lays children at x = left padding,
        // y = top padding + Σ(prev child_h + gap). Asserts the genuine
        // engine output, not a second solver's agreement.
        let mut expected_y = padding;
        for (i, p) in production.iter().enumerate() {
            prop_assert!((p.origin.x - padding).abs() < 1.0,
                "child {} origin.x must equal left padding {} (CSS content-box \
                 origin), got {}", i, padding, p.origin.x);
            prop_assert!((p.origin.y - expected_y).abs() < 2.0,
                "child {} origin.y drift: expected {} (top padding + cumulative \
                 child_h + gap), got {}", i, expected_y, p.origin.y);
            // Each child's resolved SIZE is its declared intrinsic (the
            // IntrinsicLeaf the connected solve sized it to).
            prop_assert!((p.size.width - child_sizes[i].0).abs() < 1.0,
                "child {} width must equal its declared intrinsic {}, got {}",
                i, child_sizes[i].0, p.size.width);
            prop_assert!((p.size.height - child_sizes[i].1).abs() < 1.0,
                "child {} height must equal its declared intrinsic {}, got {}",
                i, child_sizes[i].1, p.size.height);
            expected_y += child_sizes[i].1 + gap;
        }
    }
}

/// Static smoke test. Even if the proptest body has a config error,
/// this confirms the production CSS-origin contract holds for a
/// deterministic 3-child case — the canonical SA32 regression-target
/// assertion any future fixer can re-execute by hand, asserted against
/// the resolved production bounds (no helper second-solver).
#[test]
fn seam_layout_parity_static_three_text_boxes() {
    let sizes = vec![(50.0_f32, 20.0_f32), (60.0, 30.0), (40.0, 25.0)];
    // Deterministic gap + uniform padding so the static case also
    // exercises the flex knobs and the closed-form CSS-origin oracle.
    let gap = 8.0_f32;
    let padding = 12.0_f32;
    let viewport = Size {
        width: 200.0,
        height: 200.0,
    };
    let sizes_b = sizes.clone();
    let production = on_main(move || production_rects(&sizes_b, viewport, gap, padding));
    assert_eq!(
        production.len(),
        sizes.len(),
        "static: the connected solve must place all 3 children"
    );

    // Closed-form CSS-origin oracle: x = left padding (12), y = top
    // padding + cumulative(child_h + gap) → 12, 12+20+8=40, 40+30+8=78.
    let expected_origins = [(12.0_f32, 12.0_f32), (12.0, 40.0), (12.0, 78.0)];
    for (i, (p, (ex, ey))) in production.iter().zip(expected_origins.iter()).enumerate() {
        assert!(
            (p.origin.x - ex).abs() < 1.0,
            "static oracle: child[{i}] origin.x expected {ex}, got {}",
            p.origin.x
        );
        assert!(
            (p.origin.y - ey).abs() < 2.0,
            "static oracle: child[{i}] origin.y expected {ey}, got {}",
            p.origin.y
        );
    }
}
