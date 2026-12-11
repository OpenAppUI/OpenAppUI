#![allow(clippy::assertions_on_constants)] // intentional compile-time precondition guards on test constants
//! Phase 6.6 AIRTIGHT — Wave 3 COVERAGE (author B, openapp-widgets).
//!
//! **Critic-named gap 2 — CustomPaint sizing-contract EDGES** the council named
//! as the non-blocking residual. The shipped
//! `behav_p66_airtight_footguns.rs` covers the SWEEP-03 happy paths (a declared
//! `.width(120)` ABOVE the intrinsic opts the axis out of the intrinsic ceiling;
//! parity with `.min/.max_width`). This file closes the UNCOVERED contradiction
//! edges of `CustomPaint::layout_style` (custom_paint.rs:197-220):
//!
//!   * **`.max_width(50)`-ONLY (no `.width()`)** — the declared max is BELOW the
//!     intrinsic `self.size.width`. Because no `.width()` is declared,
//!     `intrinsic_w == true`, so `layout_style` LEAVES the intrinsic
//!     `min_width == Px(self.size.width)` floor in place while the user's
//!     `max_width(50)` overrides the intrinsic max. That yields
//!     `min_width(80) > max_width(50)` — a contradiction MANUFACTURED by the
//!     intrinsic floor (NOT declared by the user). This witness PINS the solved
//!     geometry and DOCUMENTS whether the intrinsic-min floor is intended.
//!
//!   * **`.min_width(100).max_width(50)` (explicit min > max)** — the user
//!     declares a min ABOVE the max. Taffy's documented clamp order
//!     (`max(min, min(max, base))` — min wins) decides the resolved width. This
//!     witness confirms the solve does NOT panic and pins the resolved size.
//!
//! ## Band-aid-immune observable
//!
//! Every assertion reads the SOLVED absolute rect from the production
//! `WidgetBounds` sidecar (`Runtime::bounds_for_test_support()`) — the same map
//! paint / hit-test consume — after a real connected `Runtime::layout(viewport)`.
//! NEVER a source string, a return value, or a trace. The `EPS` window is 0.5 px
//! over even-integral fixtures so taffy's whole-pixel rounding is the identity.
//!
//! ## Reportable-bug contract (COVERAGE AUTHOR RULE)
//!
//! These witnesses pin the OBSERVED resolved size. If EITHER solve PANICS or
//! yields a NON-FINITE / NEGATIVE size, that is a real bug — the assertions FAIL
//! and the orchestrator handles the mini-fix. This file does NOT edit
//! production. (Empirically GREEN at HEAD: Taffy resolves both contradictions to
//! a finite non-negative width with min winning the clamp — the resolved width
//! equals the effective min; see the per-test pins.)
//!
//! DO NOT delete. DO NOT `#[ignore]`. DO NOT weaken/invert the assertions.
//!
//! Run (single named target only):
//! ```text
//! cargo test -p openapp-widgets --test behav_p66_cov_custompaint_sizing_contradictions
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{Runtime, Sizable};
use openapp_widgets::custom_paint;

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Tolerance for floating-point `Rect` comparisons (logical px). Fixtures are
/// even-integral; taffy's whole-pixel rounding is the identity, so a 0.5 px
/// window never admits a real regression.
const EPS: f32 = 0.5;

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// Read a widget's resolved ABSOLUTE rect from the production `WidgetBounds`
/// sidecar — the same map paint / hit-test consume.
fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "p66 cov custompaint-contradiction seam — node `{label}` (id {raw}) \
             has NO entry in the WidgetBounds sidecar after Runtime::layout(...). \
             The connected solve did not reach this widget (precondition failure, \
             not the size observable).",
            raw = id.raw().get(),
        )
    })
}

/// A standard viewport STRICTLY larger than every fixture box on both axes, so a
/// FILL artefact (the box growing to the viewport) is unmistakable.
const VIEW: Size = Size {
    width: 600.0,
    height: 400.0,
};

// ════════════════════════════════════════════════════════════════════════════
// EDGE 2a — `.max_width(50)`-ONLY on an intrinsic-80 CustomPaint.
//
// No `.width()` is declared, so `layout_style` keeps the intrinsic
// `min_width == Px(self.size.width) == Px(80)` floor while the user's
// `max_width(50)` overrides the intrinsic max. That manufactures
// `min_width(80) > max_width(50)`. The solve must not panic; Taffy clamps
// min-over-max so the resolved width settles at the effective MIN (80) — i.e.
// the intrinsic floor WINS and the user's narrower max is overruled. This pins
// the documented behavior of the intrinsic-min floor.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn custompaint_max_width_only_below_intrinsic_resolves_to_intrinsic_floor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const INTRINSIC: f32 = 80.0;
            const MAX_W: f32 = 50.0;

            // Precondition: the declared max is BELOW the intrinsic, so the
            // intrinsic-min floor and the user max genuinely contradict.
            assert!(
                MAX_W + EPS < INTRINSIC,
                "p66 PRECONDITION — declared max ({MAX_W}) must be below the \
                 intrinsic ({INTRINSIC}) so the intrinsic-min floor contradicts it.",
            );

            let view = custom_paint(
                Size {
                    width: INTRINSIC,
                    height: INTRINSIC,
                },
                |_p: &mut openapp_paint::LocalPaintScope<'_>, _s| {},
            )
            .max_width(Dimension::Px(MAX_W));

            let mut rt = make_runtime(0x66_C2_A1);
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            // Must NOT panic / hang — a contradictory min>max must resolve, not
            // crash the solve.
            rt.layout(VIEW);
            let rect = bounds_of(&rt, root, "custompaint-max-width-only");

            // ── NO non-finite / negative geometry (the real-bug guard).
            assert!(
                rect.size.width.is_finite() && rect.size.width >= 0.0,
                "p66 EDGE 2a — the resolved width ({w}) must be finite and \
                 non-negative; a NaN/Inf/negative width is a real bug (STOP + \
                 report). rect = {rect:?}",
                w = rect.size.width,
            );

            // ── OBSERVABLE — min-over-max clamp: the intrinsic-min floor (80)
            //    WINS over the narrower declared max (50). The resolved width is
            //    the intrinsic 80, NOT the 50 max and NOT the 600 viewport-fill.
            //    (Documents that the intrinsic-min floor is left in place when only
            //    `.max_width()` is declared — the `intrinsic_w == declared.width
            //    .is_none()` gate keeps BOTH intrinsic min AND the declared max,
            //    and Taffy's `max(min, min(max, base))` lets min dominate.)
            assert!(
                (rect.size.width - INTRINSIC).abs() <= EPS,
                "p66 EDGE 2a — `.max_width({MAX_W})`-only on an {INTRINSIC}×\
                 {INTRINSIC} CustomPaint resolves to the intrinsic-min floor \
                 ({INTRINSIC}) because no `.width()` opts the axis out, so \
                 `layout_style` keeps `min_width == Px({INTRINSIC})` while the user \
                 `max_width({MAX_W})` overrides the intrinsic max — Taffy's \
                 min-over-max clamp makes the floor win. Got {w}; expected the \
                 intrinsic {INTRINSIC} (NOT {MAX_W}, NOT the {vw} viewport). If this \
                 ever changes, the intrinsic-min-floor contract changed — re-derive \
                 the documented behavior. rect = {rect:?}",
                w = rect.size.width,
                vw = VIEW.width,
            );

            // ── Non-vacuity — the height axis (untouched) still clamps to its
            //    intrinsic 80, so a solve that nuked the box wholesale diverges.
            assert!(
                (rect.size.height - INTRINSIC).abs() <= EPS,
                "p66 EDGE 2a (non-vacuity) — the untouched HEIGHT axis must keep its \
                 intrinsic {INTRINSIC}. rect = {rect:?}",
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// EDGE 2b — explicit `.min_width(100).max_width(50)` (user-declared min > max).
//
// The user declares a min ABOVE the max. No `.width()`, so the intrinsic-min
// floor would also apply, BUT `declared.min_width` is `Some(Px(100))` so the
// `.or_else(intrinsic)` keeps the USER min (100), and `declared.max_width` is
// `Some(Px(50))` so the user max (50) is kept. The solve must NOT panic and must
// resolve to a finite non-negative size; Taffy's min-over-max clamp settles the
// width at the effective MIN (100).
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn custompaint_explicit_min_above_max_does_not_panic_and_min_wins() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const INTRINSIC: f32 = 80.0;
            const MIN_W: f32 = 100.0;
            const MAX_W: f32 = 50.0;

            // Precondition: a genuine min>max contradiction, and the min is also
            // above the intrinsic (so the resolved 100 is unambiguously the
            // user min, not the intrinsic floor).
            assert!(
                MAX_W + EPS < MIN_W && INTRINSIC + EPS < MIN_W,
                "p66 PRECONDITION — min ({MIN_W}) must exceed BOTH max ({MAX_W}) \
                 and intrinsic ({INTRINSIC}) so a resolved {MIN_W} pins the user min.",
            );

            let view = custom_paint(
                Size {
                    width: INTRINSIC,
                    height: INTRINSIC,
                },
                |_p: &mut openapp_paint::LocalPaintScope<'_>, _s| {},
            )
            .min_width(Dimension::Px(MIN_W))
            .max_width(Dimension::Px(MAX_W));

            let mut rt = make_runtime(0x66_C2_B1);
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            // Must NOT panic / hang on a contradictory min>max.
            rt.layout(VIEW);
            let rect = bounds_of(&rt, root, "custompaint-min-above-max");

            // ── NO non-finite / negative geometry (the real-bug guard).
            assert!(
                rect.size.width.is_finite() && rect.size.width >= 0.0,
                "p66 EDGE 2b — the resolved width ({w}) must be finite and \
                 non-negative on a min>max contradiction; a NaN/Inf/negative width \
                 is a real bug (STOP + report). rect = {rect:?}",
                w = rect.size.width,
            );

            // ── OBSERVABLE — min-over-max clamp: the user min (100) WINS over the
            //    smaller max (50). The resolved width is 100, NOT 50, NOT the
            //    intrinsic 80, NOT the 600 viewport-fill. This pins Taffy's
            //    documented `max(min, min(max, base))` ordering (min dominant).
            assert!(
                (rect.size.width - MIN_W).abs() <= EPS,
                "p66 EDGE 2b — explicit `.min_width({MIN_W}).max_width({MAX_W})` \
                 (min > max) must resolve to the MIN ({MIN_W}) under Taffy's \
                 min-over-max clamp `max(min, min(max, base))`, NOT the {MAX_W} max, \
                 NOT the intrinsic {INTRINSIC}, NOT the {vw} viewport. Got {w}. A \
                 different value means the clamp order changed (re-derive the \
                 documented behavior). rect = {rect:?}",
                w = rect.size.width,
                vw = VIEW.width,
            );

            // ── Non-vacuity — the untouched HEIGHT axis still clamps to intrinsic.
            assert!(
                (rect.size.height - INTRINSIC).abs() <= EPS,
                "p66 EDGE 2b (non-vacuity) — the untouched HEIGHT axis must keep its \
                 intrinsic {INTRINSIC}. rect = {rect:?}",
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// EDGE 2c (GAP 3 — the symmetric HEIGHT-axis branch) — a declared `.height()`
// opts the HEIGHT axis out of the intrinsic clamp, exercising the
// `intrinsic_h = declared.height.is_none()` gate + the `min_height`/`max_height`
// `.or_else(intrinsic)` arms of `layout_style` (custom_paint.rs:212-217). The
// footgun suite only declares `.width()`; this is the un-covered mirror.
//
// `.height(120)` ABOVE the intrinsic 80 must solve to 120 (the declared
// preferred height), while the un-declared WIDTH axis keeps its intrinsic 80 —
// proving the per-axis gate works on the HEIGHT axis too.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn custompaint_declared_height_overrides_intrinsic_clamp_per_axis() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const INTRINSIC: f32 = 80.0;
            const DECL_H: f32 = 120.0;

            assert!(
                DECL_H > INTRINSIC + EPS,
                "p66 PRECONDITION — declared height ({DECL_H}) must exceed the \
                 intrinsic ({INTRINSIC}) so the intrinsic ceiling is observable.",
            );

            let view = custom_paint(
                Size {
                    width: INTRINSIC,
                    height: INTRINSIC,
                },
                |_p: &mut openapp_paint::LocalPaintScope<'_>, _s| {},
            )
            .height(Dimension::Px(DECL_H));

            let mut rt = make_runtime(0x66_C2_C1);
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);
            let rect = bounds_of(&rt, root, "custompaint-declared-height");

            // ── OBSERVABLE — the declared HEIGHT resolves to 120, NOT the
            //    intrinsic 80 (the `intrinsic_h` gate frees the height axis).
            assert!(
                (rect.size.height - DECL_H).abs() <= EPS,
                "p66 EDGE 2c — `.height({DECL_H})` on an {INTRINSIC}×{INTRINSIC} \
                 CustomPaint must SOLVE to {DECL_H}, not be re-ceilinged to the \
                 intrinsic {INTRINSIC} by the `max_height == self.size` fallback. \
                 A measured ~{INTRINSIC} means the `intrinsic_h = declared.height\
                 .is_none()` gate did not free the height axis. rect = {rect:?}",
            );

            // ── PER-AXIS — the un-declared WIDTH axis still clamps to its
            //    intrinsic 80 (a fix that nuked the clamp wholesale would diverge).
            assert!(
                (rect.size.width - INTRINSIC).abs() <= EPS,
                "p66 EDGE 2c (per-axis) — the un-declared WIDTH axis must keep its \
                 intrinsic {INTRINSIC} clamp (only the declared HEIGHT axis is \
                 freed). rect = {rect:?}",
            );
        });
    });
}

// ════════════════════════════════════════════════════════════════════════════
// EDGE 2d (GAP 3 — the HEIGHT-axis contradiction mirror) — `.max_height(50)`-
// ONLY on an intrinsic-80 box: no `.height()`, so the intrinsic
// `min_height == Px(80)` floor stays while the user `max_height(50)` overrides
// the intrinsic max → `min_height(80) > max_height(50)`. Must not panic; the
// floor wins (min-over-max), resolving height to the intrinsic 80.
// ════════════════════════════════════════════════════════════════════════════

#[test]
fn custompaint_max_height_only_below_intrinsic_resolves_to_intrinsic_floor() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const INTRINSIC: f32 = 80.0;
            const MAX_H: f32 = 50.0;

            assert!(
                MAX_H + EPS < INTRINSIC,
                "p66 PRECONDITION — declared max height ({MAX_H}) must be below the \
                 intrinsic ({INTRINSIC}) so the intrinsic-min floor contradicts it.",
            );

            let view = custom_paint(
                Size {
                    width: INTRINSIC,
                    height: INTRINSIC,
                },
                |_p: &mut openapp_paint::LocalPaintScope<'_>, _s| {},
            )
            .max_height(Dimension::Px(MAX_H));

            let mut rt = make_runtime(0x66_C2_D1);
            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);
            let rect = bounds_of(&rt, root, "custompaint-max-height-only");

            // ── NO non-finite / negative geometry (the real-bug guard).
            assert!(
                rect.size.height.is_finite() && rect.size.height >= 0.0,
                "p66 EDGE 2d — the resolved height ({h}) must be finite and \
                 non-negative; a NaN/Inf/negative is a real bug (STOP + report). \
                 rect = {rect:?}",
                h = rect.size.height,
            );

            // ── OBSERVABLE — the intrinsic-min floor (80) wins over the narrower
            //    declared max (50) under Taffy's min-over-max clamp — symmetric
            //    with EDGE 2a on the width axis.
            assert!(
                (rect.size.height - INTRINSIC).abs() <= EPS,
                "p66 EDGE 2d — `.max_height({MAX_H})`-only on an {INTRINSIC}×\
                 {INTRINSIC} CustomPaint resolves to the intrinsic-min floor \
                 ({INTRINSIC}); the floor wins the min-over-max clamp. Got {h} \
                 (expected {INTRINSIC}, NOT {MAX_H}). rect = {rect:?}",
                h = rect.size.height,
            );

            // ── Non-vacuity — the untouched WIDTH axis still clamps to intrinsic.
            assert!(
                (rect.size.width - INTRINSIC).abs() <= EPS,
                "p66 EDGE 2d (non-vacuity) — the untouched WIDTH axis must keep its \
                 intrinsic {INTRINSIC}. rect = {rect:?}",
            );
        });
    });
}
