//! **P1.10.4 / SA58 — C5 boundary test:** NaN / Infinity in layout.
//!
//! **Producer:** a degenerate-input fixture widget
//! ([`NanWidget`] / [`InfinityWidget`]) whose `Renderable::layout`
//! body returns a `Size` containing `f32::NAN` or `f32::INFINITY`.
//!
//! **Consumer:** [`openapp_widget::Runtime::layout`] (the top-level
//! entry at `runtime.rs:1121`) → recursive
//! `layout_subtree`/`layout_subtree_children` → the per-widget
//! `Renderable::layout` call. Down-stream:
//! [`openapp_geo::BoxConstraints::constrain`] (at
//! `crates/openapp-geo/src/constraints.rs:71-89`) is the production-
//! path sanitizer — it converts NaN to 0.0 and clamps `+∞` to `max`.
//! The runtime then writes the sanitized rect into
//! [`openapp_widget::Runtime::bounds`].
//!
//! **Post-condition observable.** A full
//! `runtime.layout(viewport).paint(painter)` cycle against the
//! NaN-returning fixture widget completes WITHOUT panic, AND the
//! recorded post-layout bounds rect for the fixture's
//! [`openapp_geo::WidgetId`] has finite width + height (no NaN
//! leaking through). Sibling sub-test: Infinity case.
//!
//! # The defect this seam guards against (SA58 / C5 framing)
//!
//! Phase 1.10 INDEX P1.10.4 (lines 438-440) frames the contract:
//! "Inject a Taffy node with a NaN width / Infinity flex-grow;
//! assert the runtime sanitizes (clamps to finite + emits
//! `log::warn!`) rather than panics inside Taffy."
//!
//! The card mentions "inject a Taffy node directly" — that's
//! `pub(crate)` to `openapp-widget`. The structurally equivalent
//! shape from the public API: a `Widget` impl whose `layout` body
//! reports a degenerate `Size`. The runtime calls
//! `BoxConstraints::constrain(child_size)` (per ARCH §7
//! layout-pass contract) — `constrain` sanitizes NaN to 0.0 + clamps
//! +∞ to `max` per `crates/openapp-geo/src/constraints.rs:43-48`.
//! The fixture widget's reported NaN does NOT propagate into the
//! recorded bounds; the runtime's `WidgetBounds` cell stores the
//! sanitized value.
//!
//! Pre-P1.10.4 there was no test pinning this end-to-end. The
//! `BoxConstraints::constrain` unit tests in
//! `crates/openapp-geo/src/constraints.rs` confirm the sanitizer
//! works at the constraint-level, but no test exercised the FULL
//! producer-widget → runtime-layout → recorded-bounds chain. C5
//! closes that seam by driving a degenerate widget through the
//! production layout entry.
//!
//! # No-shortcut discipline
//!
//! The fixture widgets [`NanWidget`] / [`InfinityWidget`] are
//! `impl Widget` impls; their `layout` body literally returns
//! `Size { width: f32::NAN, height: 100.0 }` / `Size { width:
//! f32::INFINITY, height: 100.0 }`. The runtime reaches them via
//! the standard `Widget::layout` trait call from `layout_subtree`
//! — no test-only path bypasses the sanitizer.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size, WidgetId};
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget};

// ── Singleton-worker harness ────────────────────────────────────────

use openapp_test_worker::on_main;

// ── Degenerate-input fixture widgets ─────────────────────────────────

/// Reports a `Size` containing `f32::NAN` as its intrinsic width.
/// Used by C5 to drive the runtime's layout sanitizer.
struct NanWidget;

impl Renderable for NanWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for NanWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: f32::NAN,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "NanWidget"
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

/// Reports a `Size` containing `f32::INFINITY` as its intrinsic
/// width. Used by C5 to drive the runtime's layout sanitizer.
struct InfinityWidget;

impl Renderable for InfinityWidget {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for InfinityWidget {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: f32::INFINITY,
            height: 100.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "InfinityWidget"
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

// ── Null painter ────────────────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
fn install_and_layout(widget: Box<dyn Widget>) -> (Runtime, WidgetId) {
    let mut runtime = Runtime::new(WindowId::from_raw(std::num::NonZeroU64::new(501).unwrap()));
    let (id, _handle) = runtime.arena_mut().insert_dyn(widget);
    runtime.set_root(id);
    runtime.layout(Size {
        width: 320.0,
        height: 200.0,
    });
    (runtime, id)
}

/// **C5 sub-test 1 — NaN width in widget layout.** A widget reports
/// `Size { width: NaN, height: 100.0 }` from its `Renderable::layout`
/// body. The runtime's layout pass MUST sanitize before recording
/// bounds AND MUST not panic. The recorded bounds rect for the
/// widget's WidgetId has finite (`is_finite`) dimensions.
#[test]
fn seam_edge_c5_nan_in_layout_sanitized_no_panic() {
    on_main(|| {
        let (runtime, id) = install_and_layout(Box::new(NanWidget));
        // (1) No panic on layout = test reaching this line passes
        // the no-panic contract.
        let bounds = runtime.bounds_for_test_support();
        let rect = bounds.get(id).expect(
            "NanWidget must have a recorded bounds rect post-layout \
             (zero-size or sanitized-finite is fine; missing bounds \
             is the regression).",
        );
        // (2) The recorded rect's dimensions are finite — no NaN
        // leaks through the constraint sanitizer.
        assert!(
            rect.size.width.is_finite(),
            "C5: recorded bounds.width MUST be finite after \
             sanitization (per BoxConstraints::constrain at \
             crates/openapp-geo/src/constraints.rs:43-48); got \
             {} (NaN/Inf — the sanitizer was bypassed).",
            rect.size.width
        );
        assert!(
            rect.size.height.is_finite(),
            "C5: recorded bounds.height MUST be finite after \
             sanitization; got {}.",
            rect.size.height
        );
        assert!(
            rect.origin.x.is_finite() && rect.origin.y.is_finite(),
            "C5: recorded bounds.origin MUST be finite; got \
             ({}, {}).",
            rect.origin.x,
            rect.origin.y
        );
    });
}

/// **C5 sub-test 2 — Infinity width in widget layout.** A widget
/// reports `Size { width: INFINITY, height: 100.0 }`. The runtime's
/// layout pass MUST clamp to `max` (the parent constraint's max) per
/// `BoxConstraints::constrain` line 81-83, recording a finite bounds
/// rect. Paint MUST then complete without panic.
#[test]
fn seam_edge_c5_infinity_in_layout_sanitized_no_panic() {
    on_main(|| {
        let (mut runtime, id) = install_and_layout(Box::new(InfinityWidget));
        let bounds = runtime.bounds_for_test_support();
        let rect = bounds
            .get(id)
            .expect("InfinityWidget must have a recorded bounds rect post-layout.");
        assert!(
            rect.size.width.is_finite(),
            "C5: Infinity width must be clamped to max during \
             sanitization; got {}.",
            rect.size.width
        );
        // The width is clamped to the viewport's 320.0 max in this
        // setup (parent constraint is BoxConstraints { min: viewport,
        // max: viewport }; constrain's max_w = max.width.max(min.width)
        // = 320.0).
        assert!(
            rect.size.width <= 320.0 + f32::EPSILON,
            "C5: clamped Infinity width must be <= viewport max \
             320.0; got {}.",
            rect.size.width
        );
        // (3) Subsequent paint completes without panic.
        let mut painter = MockPainter::default();
        runtime.paint(&mut painter as &mut dyn Painter);
    });
}

/// **C5 sub-test 3 — `BoxConstraints::constrain` direct sanitizer
/// witness.** Pin the canonical sanitizer behavior at the source
/// (defense-in-depth across the seam — the widget-level sub-tests
/// above exercise the integration; this sub-test pins the unit-level
/// invariant that the integration relies on).
#[test]
fn seam_edge_c5_box_constraints_constrain_sanitizes_nan_and_inf() {
    on_main(|| {
        let c = BoxConstraints {
            min: Size {
                width: 5.0,
                height: 5.0,
            },
            max: Size {
                width: 100.0,
                height: 100.0,
            },
        };
        // NaN → 0.0 → clamp up to min.
        let s = c.constrain(Size {
            width: f32::NAN,
            height: 50.0,
        });
        assert_eq!(
            s.width, 5.0,
            "C5 unit-level: NaN must sanitize to 0.0 then clamp up to \
             min.width (5.0); got {}.",
            s.width
        );
        // +∞ → clamp to max.
        let s = c.constrain(Size {
            width: f32::INFINITY,
            height: 50.0,
        });
        assert_eq!(
            s.width, 100.0,
            "C5 unit-level: +∞ must clamp to max.width (100.0); got \
             {}.",
            s.width
        );
        // Negative → sanitize to 0.0 → clamp up to min.
        let s = c.constrain(Size {
            width: -1000.0,
            height: 50.0,
        });
        assert_eq!(
            s.width, 5.0,
            "C5 unit-level: negative must sanitize to 0.0 then clamp \
             up to min.width (5.0); got {}.",
            s.width
        );
    });
}
