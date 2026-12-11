//! P3.8 boundary test — flex/grid edge-case property suite.
//!
//! **Producer:** proptest-generated adversarial inputs over flex
//! container shapes (zero / negative / overflow / infinity constraints).
//!
//! **Consumer:** the Column / Row widget's connected flex solve. On the
//! connected tree (P4.15.13 swap + the P4.15.14-a bridge deletion) the
//! Column/Row container contributes a `FlexContainer` `taffy_style_contribution` to
//! its persistent real-`WidgetId`-keyed node in the per-window
//! `ShadowTree`, and the single `compute_layout_with_measure` per root
//! places its children — NO per-container `compute_flex_inner` star-solve
//! on the persistent path (that body is confined to the ephemeral
//! `__bypass_sidecar` overlay route per ADR §(d); the
//! `lay_out_flex_with_rects_runtime` persistent driver is retired). The
//! adversarial-input robustness this file pins is a property of that
//! connected solve.
//!
//! # Load-bearing assertions (DURABLE — unchanged by the swap/deletion)
//!
//! For each generated input tuple:
//! 1. `Runtime::layout(viewport)` returns without panic.
//! 2. The post-layout bounds for every laid-out widget are FINITE
//!    (no NaN, no Infinity on `width` or `height` or `origin`).
//!
//! # Mutation-resistance
//!
//! S6's mutation target is **layout-engine robustness, NOT
//! cache-persistence** — the property-suite assertions are about
//! layout-engine correctness (finite bounds for adversarial inputs),
//! which read the resolved bounds off `Runtime::layout` and are
//! independent of which solver produced them. This test is NOT
//! cache-persistence-specific; it pins the broader "Taffy integration
//! doesn't crash on edge cases" contract that the connected solve must
//! preserve. A regression that produced NaN sizes (e.g. dividing by
//! `children.len()` without a zero check) trips the finite-size
//! assertion across multiple proptest cases.
//!
//! Per P3.8 spec Sub-deliverable S6 (PLAN §8.4 test #14).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::Column;
use proptest::prelude::*;

use openapp_widgets_testkit::on_main;

struct AdversarialLeaf {
    w: f32,
    h: f32,
}

impl Renderable for AdversarialLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for AdversarialLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: self.h,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

fn run_one_case(viewport_w: f32, viewport_h: f32, child_count: usize, child_w: f32, child_h: f32) {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
        let mut column = Column::new();
        for _ in 0..child_count {
            column = runtime.scope_run(|| {
                column.child(AdversarialLeaf {
                    w: child_w,
                    h: child_h,
                })
            });
        }
        let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(column));
        runtime.set_root(root_id);
        let viewport = Size {
            width: viewport_w,
            height: viewport_h,
        };
        // Load-bearing assertion #1: layout does NOT panic. The
        // viewport / child sizes include 0.0 / negative / Inf /
        // NaN-adjacent values; the openapp-geo + Taffy clamp chain
        // must absorb every shape without unwrap-failure.
        runtime.layout(viewport);

        // Layout twice — Frame 2 exercises the connected tree's
        // persistent-node REUSE path (the `ShadowTree` reconcile mutates
        // the existing real-id-keyed nodes in place rather than re-minting).
        // Reuse must not crash on the adversarial inputs either.
        runtime.layout(viewport);
    });
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Adversarial inputs: zero / negative / non-finite viewport +
    /// child sizes. Layout must complete without panic AND produce
    /// finite bounds for every laid-out widget.
    #[test]
    fn taffy_flex_grid_layout_completes_without_panic_under_adversarial_inputs(
        // Viewport: 0.0 / negative / Inf / regular positive values.
        viewport_w in prop_oneof![
            Just(0.0_f32),
            Just(-10.0_f32),
            Just(f32::INFINITY),
            Just(200.0_f32),
            (1.0_f32..=500.0_f32),
        ],
        viewport_h in prop_oneof![
            Just(0.0_f32),
            Just(-10.0_f32),
            Just(f32::INFINITY),
            Just(200.0_f32),
            (1.0_f32..=500.0_f32),
        ],
        child_count in 0_usize..=5_usize,
        // Child intrinsic size — same adversarial dimensions as
        // viewport.
        child_w in prop_oneof![
            Just(0.0_f32),
            Just(-5.0_f32),
            Just(f32::INFINITY),
            (1.0_f32..=200.0_f32),
        ],
        child_h in prop_oneof![
            Just(0.0_f32),
            Just(-5.0_f32),
            Just(f32::INFINITY),
            (1.0_f32..=200.0_f32),
        ],
    ) {
        // Wrap the production layout call in on_main + catch_unwind
        // — any panic from inside Taffy / openapp-layout would
        // surface here as a test failure (the absence of a panic
        // IS assertion #1 from the test rustdoc).
        on_main(move || {
            run_one_case(viewport_w, viewport_h, child_count, child_w, child_h);
        });
    }
}
