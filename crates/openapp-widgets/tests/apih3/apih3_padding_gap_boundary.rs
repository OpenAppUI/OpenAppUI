//! **public-widget-API airtight — Wave 3 COVERAGE (padding / gap finitize
//! FLOOR boundary values).**
//!
//! `apih_padding_finitize` and `harden_p62_flex_gap_finitize` pin the
//! non-finite / large-negative arms of the container padding + flex gap
//! finitize floor (`finitize_length`: `is_finite() ? max(0.0) : 0.0`). They
//! do NOT exercise the EXACT boundary values the floor pivots on:
//!
//! - `0.0` and `-0.0` — the floor's fixed point (`-0.0` is `< 0.0`? no — but
//!   `(-0.0).max(0.0)` must normalize to `+0.0`, never leave a signed zero
//!   that could propagate a `-0.0` origin).
//! - `f32::MIN_POSITIVE` — the smallest positive finite; passes `is_finite()`
//!   and `max(0.0)`, must survive as a (near-zero) finite inset, not get
//!   flushed to a subnormal that trips a downstream `== 0` gate.
//! - `f32::MAX` — the largest finite; passes the floor unchanged, so the
//!   connected solve subtracts a HUGE finite inset. The committed child rect
//!   must stay FINITE (no `MAX + MAX == +Inf` overflow escaping the solve as
//!   a NaN/Inf child geometry).
//!
//! Every assertion reads a GENUINE downstream observable — a child's absolute
//! rect from `runtime.bounds_for_test_support()` after a REAL
//! `Runtime::layout(viewport)` — NOT a return value, NOT source text. The
//! harness mirrors `apih_padding_finitize::child_rects` /
//! `harden_p62_flex_gap_finitize::child_rects`.
//!
//! This is a coverage witness for the floor's boundary behavior (the finitize
//! is already GREEN); it locks that a future re-write of the floor cannot
//! regress the `-0.0`/`MIN_POSITIVE`/`MAX` corners while still passing the
//! coarse NaN/Inf/negative witnesses.
#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::common;

use openapp_widgets::Styled;
use std::num::NonZeroU64;

use crate::common::{on_main, test_box};
use openapp_geo::{Insets, Size};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{Runtime, Widget, WidgetId};
use openapp_widgets::{column, container, group_box, row};

/// Lay `root` out on the production connected solve and return its direct
/// children's committed rects, in `children()` order.
fn child_rects(root: impl FnOnce() -> Box<dyn Widget>, viewport: Size) -> Vec<Rect> {
    let scope = SignalScope::new();
    scope.run(|| {
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(53).unwrap()));
        let root = runtime.scope_run(root);
        let (root_id, _h) = runtime.insert_dyn_scoped(root);
        runtime.set_root(root_id);
        runtime.layout(viewport);

        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("padded root present in arena")
            .children(&mut child_ids);

        let bounds = runtime.bounds_for_test_support();
        child_ids.iter().filter_map(|id| bounds.get(*id)).collect()
    })
}

fn assert_all_finite(rects: &[Rect], ctx: &str) {
    assert!(!rects.is_empty(), "{ctx}: expected committed child rects");
    for r in rects {
        assert!(
            r.origin.x.is_finite()
                && r.origin.y.is_finite()
                && r.size.width.is_finite()
                && r.size.height.is_finite(),
            "{ctx}: non-finite child rect leaked through the boundary-value \
             padded/gapped solve: {r:?}"
        );
    }
}

/// A signed-zero origin must be NORMALIZED to `+0.0` (or a positive value) —
/// never a `-0.0` that could poison a downstream sign test. `x.signum()` of
/// `-0.0` is `-1.0`, so we reject a negative-signed zero explicitly.
fn assert_no_negative_signed_zero(rects: &[Rect], ctx: &str) {
    for r in rects {
        for (label, v) in [
            ("origin.x", r.origin.x),
            ("origin.y", r.origin.y),
            ("size.width", r.size.width),
            ("size.height", r.size.height),
        ] {
            if v == 0.0 {
                assert!(
                    v.is_sign_positive(),
                    "{ctx}: {label} is a NEGATIVE signed zero (-0.0); the \
                     floor must normalize signed zeros to +0.0"
                );
            }
        }
    }
}

const VP: Size = Size {
    width: 300.0,
    height: 200.0,
};

fn uniform(v: f32) -> Insets {
    Insets {
        top: v,
        right: v,
        bottom: v,
        left: v,
    }
}

// ── Container padding boundary values ──────────────────────────────────

#[test]
fn container_padding_zero_places_child_at_origin() {
    on_main(|| {
        let rects = child_rects(
            || Box::new(container().padding(uniform(0.0)).body(test_box(40.0, 20.0))),
            VP,
        );
        assert_all_finite(&rects, "container padding=0.0");
        assert_no_negative_signed_zero(&rects, "container padding=0.0");
        assert!(
            (rects[0].origin.x - 0.0).abs() < 0.5 && (rects[0].origin.y - 0.0).abs() < 0.5,
            "zero padding must place the child at the container origin, got {:?}",
            rects[0].origin
        );
    });
}

#[test]
fn container_padding_negative_zero_normalizes_to_origin() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    container()
                        .padding(uniform(-0.0))
                        .body(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "container padding=-0.0");
        assert_no_negative_signed_zero(&rects, "container padding=-0.0");
        assert!(
            (rects[0].origin.x - 0.0).abs() < 0.5 && (rects[0].origin.y - 0.0).abs() < 0.5,
            "-0.0 padding must behave as +0.0 (child at origin), got {:?}",
            rects[0].origin
        );
    });
}

#[test]
fn container_padding_min_positive_stays_finite() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    container()
                        .padding(uniform(f32::MIN_POSITIVE))
                        .body(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "container padding=MIN_POSITIVE");
        // A subnormal-sized inset is effectively zero — the child stays at ~origin.
        assert!(
            rects[0].origin.x >= 0.0 && rects[0].origin.y >= 0.0,
            "MIN_POSITIVE padding must never push the child to a negative \
             origin, got {:?}",
            rects[0].origin
        );
    });
}

#[test]
fn container_padding_max_finite_does_not_overflow_to_inf() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    container()
                        .padding(uniform(f32::MAX))
                        .body(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        // The headline: f32::MAX on every side (so left+right and top+bottom
        // each sum toward 2·MAX == +Inf) must NOT escape the solve as a
        // non-finite child rect. The child collapses (content box floored to
        // 0) but stays finite.
        assert_all_finite(&rects, "container padding=MAX");
    });
}

// ── Column / Row / GroupBox padding = MAX (the overflow-prone corner) ───

#[test]
fn column_padding_max_finite_does_not_overflow() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column()
                        .padding(uniform(f32::MAX))
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "column padding=MAX");
    });
}

#[test]
fn row_padding_max_finite_does_not_overflow() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    row()
                        .padding(uniform(f32::MAX))
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "row padding=MAX");
    });
}

#[test]
fn group_box_padding_max_finite_does_not_overflow() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    group_box("G")
                        .padding(uniform(f32::MAX))
                        .body(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "group_box padding=MAX");
    });
}

// ── Flex GAP boundary values (Row / Column) ────────────────────────────

#[test]
fn column_gap_negative_zero_does_not_overlap_or_sign_poison() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column()
                        .gap(-0.0)
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "column gap=-0.0");
        assert_no_negative_signed_zero(&rects, "column gap=-0.0");
        assert_eq!(rects.len(), 2, "column has two children");
        // -0.0 gap == 0.0 gap: child 1 sits exactly below child 0 (no overlap,
        // no gap), so child1.y == child0.y + child0.height (20).
        assert!(
            (rects[1].origin.y - (rects[0].origin.y + 20.0)).abs() < 0.5,
            "-0.0 gap must abut child 1 directly under child 0; got child0.y={} \
             child1.y={}",
            rects[0].origin.y,
            rects[1].origin.y
        );
    });
}

#[test]
fn column_gap_min_positive_stays_finite_and_ordered() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column()
                        .gap(f32::MIN_POSITIVE)
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "column gap=MIN_POSITIVE");
        // A subnormal gap must not REORDER: child 1 still sits at/after child 0.
        assert!(
            rects[1].origin.y >= rects[0].origin.y + 20.0 - 0.5,
            "MIN_POSITIVE gap must keep the stacking order/spacing; got {:?}",
            rects.iter().map(|r| r.origin.y).collect::<Vec<_>>()
        );
    });
}

#[test]
fn row_gap_max_finite_does_not_overflow() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    row()
                        .gap(f32::MAX)
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        // A MAX gap between children must stay a finite (huge, clamped-by-
        // viewport) offset — never a non-finite child origin.
        assert_all_finite(&rects, "row gap=MAX");
    });
}

#[test]
fn column_gap_max_finite_does_not_overflow() {
    on_main(|| {
        let rects = child_rects(
            || {
                Box::new(
                    column()
                        .gap(f32::MAX)
                        .child(test_box(40.0, 20.0))
                        .child(test_box(40.0, 20.0)),
                )
            },
            VP,
        );
        assert_all_finite(&rects, "column gap=MAX");
    });
}
